//! O plano de leitura do `probe-sweep`.
//!
//! O sweep nasceu com uma lista fixa de GETs do catálogo: útil numa placa
//! yc500, errada numa gen2, onde `GET_KEYMATRIX` é `0x8A` e não `0x89` (que no
//! gen2 é `GET_KBOPTION`), o debounce é `0x86`, e o plano de leitura por
//! região/página da gen2 nem existia.
//!
//! `royuan-codec` passou a publicar esse plano: [`royuan_codec::read_plan`]
//! devolve, por comando, as variantes de frame que o fornecedor usa (framing
//! clássico ou `0xAA`, página a página na matriz), na ordem de sondagem. Este
//! módulo consome esse plano quando a placa fala gen2 e, para o que o plano do
//! codec não cobre (iluminação, macros, cor por tecla, camada Fn), completa com
//! os opcodes de leitura do modelo de regiões de `epomaker-ops`. Nas duas
//! pontas o filtro é o mesmo: a allowlist de leitura de [`crate::probe`] é o
//! único conjunto de opcodes que pode sair no fio.
//!
//! Quando a família não é conhecida (par USB fora do catálogo, ou ambíguo), o
//! plano cai na lista fixa do catálogo e diz que caiu — o sweep continua
//! funcionando como antes em placa desconhecida.

use epomaker_ops::{specs_for, BoardFamily, OpDirection};
use royuan_codec::{read_plan, Target};

use crate::probe;

/// De onde saiu a lista de opcodes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PlanSource {
    /// Plano do codec (`royuan_codec::read_plan`), completado pelas regiões.
    Codec,
    /// Somente as regiões da família (yc500 e famílias não-ROYUAN).
    Regions,
    /// A lista fixa do catálogo, para quando a família não é conhecida.
    Catalogue,
}

impl PlanSource {
    pub fn label(self) -> &'static str {
        match self {
            PlanSource::Codec => "codec",
            PlanSource::Regions => "regiões",
            PlanSource::Catalogue => "catálogo",
        }
    }
}

/// Um opcode do plano, com o nome e a origem que o justifica.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
    pub opcode: u8,
    pub name: &'static str,
    pub region: &'static str,
}

impl PlanStep {
    pub fn describe(&self) -> String {
        format!("0x{:02x} {:<22} {}", self.opcode, self.name, self.region)
    }
}

/// O plano completo de uma varredura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadPlan {
    pub source: PlanSource,
    pub family: Option<BoardFamily>,
    pub steps: Vec<PlanStep>,
    /// Opcodes que o plano pediu mas a allowlist recusa (nunca enviados).
    pub dropped: Vec<u8>,
}

impl ReadPlan {
    /// Nome do opcode na família; no gen2 os números colidem com os do yc500
    /// (`0x86` é debounce no gen2 e KBOPTION no yc500), então a tabela do gen2
    /// vence a tradução neutra da allowlist.
    fn name_for(family: Option<BoardFamily>, opcode: u8, fallback: &'static str) -> &'static str {
        if family == Some(BoardFamily::RoyuanGen2) {
            if let Some(name) = gen2_name(opcode) {
                return name;
            }
        }
        probe::read_name(opcode).unwrap_or(fallback)
    }

    /// Plano da família, filtrado pela allowlist de leitura.
    ///
    /// Gen2: passos do codec (primeira variante de cada comando) e depois as
    /// regiões que o codec não lê. Demais famílias: só as regiões.
    pub fn for_family(family: BoardFamily) -> Self {
        let source = match family {
            BoardFamily::RoyuanGen2 => PlanSource::Codec,
            _ => PlanSource::Regions,
        };
        let mut plan = Self {
            source,
            family: Some(family),
            steps: Vec::new(),
            dropped: Vec::new(),
        };
        if family == BoardFamily::RoyuanGen2 {
            for step in read_plan(Target::default()) {
                let Some(variant) = step.variants.first() else {
                    continue;
                };
                let Some(frame) = variant.frames.first() else {
                    continue;
                };
                plan.push(frame[0], step.command.name(), "gen2/read_plan");
            }
        }
        for spec in specs_for(family) {
            if !spec.is_supported() {
                continue;
            }
            for op in spec
                .opcodes
                .iter()
                .filter(|op| op.direction == OpDirection::Read)
            {
                plan.push(
                    op.code,
                    probe::read_name(op.code).unwrap_or(op.name),
                    spec.kind.name(),
                );
            }
        }
        plan
    }

    /// A lista fixa do catálogo (o comportamento antigo).
    pub fn catalogue() -> Self {
        let mut plan = Self {
            source: PlanSource::Catalogue,
            family: None,
            steps: Vec::new(),
            dropped: Vec::new(),
        };
        for opcode in probe::default_opcodes() {
            match probe::read_name(opcode) {
                Some(name) => plan.push(opcode, name, "catálogo"),
                None => {
                    if !plan.dropped.contains(&opcode) {
                        plan.dropped.push(opcode);
                    }
                }
            }
        }
        plan
    }

    /// Registra um opcode se ele for leitura, ainda não estiver no plano e
    /// passar na allowlist; senão, anota como descartado.
    fn push(&mut self, opcode: u8, name: &'static str, region: &'static str) {
        if self.steps.iter().any(|step| step.opcode == opcode) {
            return;
        }
        if !probe::is_read_opcode(opcode) {
            if !self.dropped.contains(&opcode) {
                self.dropped.push(opcode);
            }
            return;
        }
        self.steps.push(PlanStep {
            opcode,
            name: Self::name_for(self.family, opcode, name),
            region,
        });
    }

    /// Opcodes na ordem de envio: a verificação de vida (`0x8F`) primeiro.
    pub fn opcodes(&self) -> Vec<u8> {
        let mut out = vec![probe::LIVENESS_OPCODE];
        for step in &self.steps {
            if !out.contains(&step.opcode) {
                out.push(step.opcode);
            }
        }
        out
    }

    /// Linha única dizendo qual caminho foi usado.
    pub fn describe(&self) -> String {
        match (self.source, self.family) {
            (PlanSource::Codec, Some(family)) => format!(
                "plano de leitura: {} (read_plan do codec + regiões, {}, {} opcode(s))",
                self.source.label(),
                family.label(),
                self.steps.len()
            ),
            (PlanSource::Regions, Some(family)) => format!(
                "plano de leitura: {} (regiões de {}, {} opcode(s))",
                self.source.label(),
                family.label(),
                self.steps.len()
            ),
            _ => format!(
                "plano de leitura: {} (lista fixa, {} opcode(s))",
                self.source.label(),
                self.steps.len()
            ),
        }
    }

    /// Uma linha por opcode, para `--plan-only`.
    pub fn render(&self) -> String {
        let mut out = vec![self.describe()];
        for step in &self.steps {
            out.push(format!("  {}", step.describe()));
        }
        if !self.dropped.is_empty() {
            let listed: Vec<String> = self
                .dropped
                .iter()
                .map(|code| format!("0x{code:02x}"))
                .collect();
            out.push(format!(
                "  fora da allowlist de leitura (não serão enviados): {}",
                listed.join(", ")
            ));
        }
        out.join("\n")
    }
}

/// Nomes dos GETs do gen2, onde os números divergem dos do yc500.
fn gen2_name(opcode: u8) -> Option<&'static str> {
    Some(match opcode {
        0x80 => "REVISION",
        0x83 => "GET_REPORT",
        0x84 => "GET_PROFILE",
        0x86 => "GET_DEBOUNCE",
        0x87 => "GET_LEDPARAM",
        0x89 => "GET_KBOPTION",
        0x8A => "GET_KEYMATRIX",
        0x8B => "GET_MACRO",
        0x8C => "LOAD_CUSTOM_LAYER",
        0x8F => "GET_DEVICE_INFO",
        0x90 => "GET_FN",
        0x91 => "GET_SLEEPTIME",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_gen2_plan_consumes_the_codec_read_plan() {
        let plan = ReadPlan::for_family(BoardFamily::RoyuanGen2);
        assert_eq!(plan.source, PlanSource::Codec);
        let opcodes = plan.opcodes();
        assert_eq!(opcodes[0], 0x8F, "a verificação de vida vem primeiro");
        assert!(
            opcodes.contains(&0x8A),
            "GET_KEYMATRIX do gen2 é 0x8A: {opcodes:02x?}"
        );
        assert!(opcodes.contains(&0x86), "GET_DEBOUNCE do gen2 é 0x86");
        assert!(opcodes.contains(&0x83), "GET_REPORT do gen2 é 0x83");
        // As regiões completam o que o plano do codec não lê.
        assert!(opcodes.contains(&0x8C), "LOAD_CUSTOM_LAYER vem das regiões");
        assert!(opcodes.contains(&0x8B), "GET_MACRO vem das regiões");
        assert!(opcodes.contains(&0x90), "GET_FN vem das regiões");
        // O plano do codec cita opcodes de calibração magnética que são
        // palpite e não estão na allowlist: ficam de fora, registrados.
        assert!(!opcodes.contains(&0x9C));
        assert!(plan.dropped.contains(&0x9C) || plan.dropped.contains(&0xD0));
        // Nenhuma escrita do gen2 pode aparecer.
        for write in [0x0A, 0x0B, 0x0C, 0x09, 0x06, 0x07, 0x11] {
            assert!(!opcodes.contains(&write), "0x{write:02x} é escrita no gen2");
        }
    }

    #[test]
    fn the_yc500_plan_comes_from_the_regions() {
        let plan = ReadPlan::for_family(BoardFamily::RoyuanYc500);
        assert_eq!(plan.source, PlanSource::Regions);
        let regions: Vec<&str> = plan.steps.iter().map(|step| step.region).collect();
        assert_eq!(regions.first().copied(), Some("identity"));
        assert_eq!(regions.get(1).copied(), Some("keymap_layers"));
        assert!(regions.contains(&"per_key_lighting"));
        assert!(plan.opcodes().contains(&0x89));
        assert!(!plan.opcodes().contains(&0x09));
    }

    #[test]
    fn every_planned_opcode_is_on_the_read_allowlist() {
        for family in [
            BoardFamily::RoyuanYc500,
            BoardFamily::RoyuanGen2,
            BoardFamily::Via,
            BoardFamily::Ruilianwei,
        ] {
            let plan = ReadPlan::for_family(family);
            assert!(
                probe::refused_writes(&plan.opcodes()).is_empty(),
                "{}",
                family.name()
            );
            assert!(!plan.opcodes().is_empty());
        }
    }

    #[test]
    fn gen2_opcodes_are_named_by_the_gen2_table_not_the_catalogue() {
        let plan = ReadPlan::for_family(BoardFamily::RoyuanGen2);
        let name = |opcode: u8| {
            plan.steps
                .iter()
                .find(|step| step.opcode == opcode)
                .map(|step| step.name)
                .unwrap_or("")
        };
        assert_eq!(name(0x86), "GET_DEBOUNCE");
        assert_eq!(name(0x89), "GET_KBOPTION");
        assert_eq!(name(0x8A), "GET_KEYMATRIX");
        assert_eq!(name(0x91), "GET_SLEEPTIME");
    }

    #[test]
    fn the_catalogue_fallback_still_refuses_writes() {
        let plan = ReadPlan::catalogue();
        assert_eq!(plan.source, PlanSource::Catalogue);
        assert_eq!(plan.opcodes(), probe::default_opcodes());
        assert!(plan.describe().contains("lista fixa"));
    }
}
