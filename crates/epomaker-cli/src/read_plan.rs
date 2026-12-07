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

use epomaker_hid::REPORT_LEN;
use epomaker_ops::{specs_for, BoardFamily, OpDirection};
use royuan_codec::{read_plan, Target};

use crate::probe;

// ---------------------------------------------------------------- veredito

/// Veredito de uma resposta comparada ao pedido que a gerou.
///
/// A regra antiga era binária: "frame idêntico ao pedido = não suportado". A
/// medição na HE65 V2 (`3151:5030`, 2026-12-02) mostrou que ela erra nos dois
/// sentidos: `0x84`/`0x86`/`0x89`/`0x91` **respondem**, e a resposta de valor
/// zero tem os mesmos bytes do pedido num GET sem payload. O pedido
/// `89 01 00 00 00 00 00 75` volta `89 00 00 00 00 00 00 75` — payload `01`
/// virou `00`, o checksum ficou igual porque a placa copia o frame e só
/// sobrescreve o payload. As três leituras possíveis:
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReplyClass {
    /// O payload difere do pedido: a placa respondeu o valor.
    Answer,
    /// Payload todo zero com o mesmo checksum do pedido: resposta legítima
    /// de valor 0 — não é silêncio e não é "não suportado".
    EmptyAnswer,
    /// Frame idêntico ao pedido, byte a byte: a placa devolveu o próprio
    /// pedido e o opcode não é respondido.
    Echo,
}

impl ReplyClass {
    /// O rótulo que relatórios e tabelas usam.
    pub fn label(self) -> &'static str {
        match self {
            ReplyClass::Answer => "RESPOSTA",
            ReplyClass::EmptyAnswer => "RESPOSTA_VAZIA",
            ReplyClass::Echo => "ECO",
        }
    }

    /// `true` para tudo que a placa respondeu (inclusive o valor 0).
    pub fn is_answer(self) -> bool {
        !matches!(self, ReplyClass::Echo)
    }
}

/// Classifica `reply` contra o `request` que o produziu.
///
/// A ordem importa: um frame idêntico é eco; só quando o payload veio zerado
/// **e** o checksum do pedido foi preservado é que ele é resposta de valor 0.
/// Um GET com payload zero não tem como distinguir as duas coisas no fio —
/// por isso os GETs de configuração levam um nonce no byte 1
/// ([`crate::royuan_region::SETTINGS_NONCE`]).
pub fn classify_reply(request: &[u8; REPORT_LEN], reply: &[u8; REPORT_LEN]) -> ReplyClass {
    if reply == request {
        return ReplyClass::Echo;
    }
    let zero_payload = reply[1..7].iter().all(|byte| *byte == 0);
    if zero_payload && reply[7] == request[7] {
        ReplyClass::EmptyAnswer
    } else {
        ReplyClass::Answer
    }
}

/// GETs de configuração do gen2 que a HE65 V2 respondeu, na ordem de sondagem.
///
/// O `read_plan` do codec cobre keymap, luz, macro e per-key; estes quatro
/// ficavam de fora e o sweep os reportava como "não suportados" por causa da
/// resposta de valor 0. Medição de 2026-12-02 (`3151:5030`):
/// `0x84` `GET_PROFILE`, `0x86` `GET_DEBOUNCE`, `0x89` `GET_KBOPTION` e
/// `0x91` `GET_SLEEPTIME` respondem com payload próprio; só `0x8C` e `0x97`
/// continuam devolvendo o pedido inteiro.
pub const GEN2_SETTINGS_GETS: &[(u8, &str)] = &[
    (0x84, "GET_PROFILE"),
    (0x86, "GET_DEBOUNCE"),
    (0x89, "GET_KBOPTION"),
    (0x91, "GET_SLEEPTIME"),
];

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
                plan.push(
                    probe::opcode_of(frame),
                    step.command.name(),
                    "gen2/read_plan",
                );
            }
            // O plano do codec não lê a configuração; estes quatro foram
            // medidos respondendo na HE65 V2 e entram com o nome do gen2.
            for (opcode, fallback) in GEN2_SETTINGS_GETS {
                plan.push(*opcode, fallback, "gen2/settings");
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
            (PlanSource::Codec, Some(family)) => rust_i18n::t!(
                "cli.read_plan.read_plan_codec_read_plan_regions",
                a0 = self.source.label(),
                a1 = family.label(),
                a2 = self.steps.len()
            )
            .to_string(),
            (PlanSource::Regions, Some(family)) => rust_i18n::t!(
                "cli.read_plan.read_plan_regions_of_opcode_s",
                a0 = self.source.label(),
                a1 = family.label(),
                a2 = self.steps.len()
            )
            .to_string(),
            _ => rust_i18n::t!(
                "cli.read_plan.read_plan_fixed_list_opcode_s",
                a0 = self.source.label(),
                a1 = self.steps.len()
            )
            .to_string(),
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
            out.push(
                rust_i18n::t!(
                    "cli.read_plan.outside_the_read_allowlist_will_not",
                    a0 = listed.join(", ")
                )
                .to_string(),
            );
        }
        out.join("\n")
    }
}

/// Um frame candidato do plano do codec, numerado a partir de 1 para
/// `--candidate N`.
///
/// O plano de [`ReadPlan`] colapsa cada comando na primeira variante (a do
/// fornecedor); o probe precisa do contrário: ver **cada** frame que o codec
/// sabe montar, com o framing e a página, para o operador escolher um.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateFrame {
    /// Posição na lista, 1-based — o número que `--candidate N` recebe.
    pub index: usize,
    pub opcode: u8,
    pub command: &'static str,
    pub framing: &'static str,
    pub page: Option<u8>,
    pub frame: [u8; REPORT_LEN],
}

impl CandidateFrame {
    /// O frame como pedido de leitura, para o sweep.
    pub fn request(&self) -> probe::Request {
        probe::Request::from_bytes(&self.frame).expect("candidato tem 64 bytes")
    }

    pub fn describe(&self) -> String {
        let page = match self.page {
            Some(page) => rust_i18n::t!("cli.read_plan.page", a0 = page).to_string(),
            None => "-".to_string(),
        };
        format!(
            "#{:<3} 0x{:02x} {:<22} {:<8} {:<6} {}",
            self.index,
            self.opcode,
            self.command,
            self.framing,
            page,
            probe::hex(&self.frame)
        )
    }
}

/// Todo frame candidato do plano do codec, na ordem de sondagem.
///
/// A variante "mirror" da tríade magnética é o frame de **escrita** do
/// fornecedor (`0x1B`/`0x1C`/`0x1E`) com o argumento zerado — o próprio codec
/// avisa que ela pode mudar o estado da placa. Esses frames ficam de fora: o
/// número é leitura só em outra família, e um `--candidate N` não pode mandar
/// escrita para o fio.
pub fn candidates() -> Vec<CandidateFrame> {
    let mut out: Vec<CandidateFrame> = Vec::new();
    for step in read_plan(Target::default()) {
        let write_opcode = step.command.vendor_write_opcode();
        for variant in &step.variants {
            for (frame, page) in variant.frames.iter().zip(variant.pages.iter()) {
                let opcode = probe::opcode_of(frame);
                if write_opcode == Some(opcode) {
                    continue;
                }
                out.push(CandidateFrame {
                    index: out.len() + 1,
                    opcode,
                    command: step.command.name(),
                    framing: variant.framing.name(),
                    page: *page,
                    frame: *frame,
                });
            }
        }
    }
    out
}

/// O candidato `index` (1-based), se existir.
pub fn candidate(index: usize) -> Option<CandidateFrame> {
    candidates().into_iter().find(|item| item.index == index)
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
        // 0x90 (GET_FN) volta eco na HE65 V2 e deixa a placa surda: fora do plano.
        assert!(
            !opcodes.contains(&0x90),
            "0x90 não pode ir ao ar sem resposta medida"
        );
        // As leituras magnéticas e de identidade que a família documenta
        // entraram na allowlist (0xE5 foi medida respondendo na placa), então
        // o plano do codec as carrega em vez de descartá-las.
        for magnetic in [0xE5, 0x9C, 0x9E, 0x9B, 0xD0, 0xE6] {
            assert!(
                opcodes.contains(&magnetic),
                "0x{magnetic:02x} tem de estar no plano: {opcodes:02x?}"
            );
            assert!(!plan.dropped.contains(&magnetic));
        }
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

    /// A tabela que a medição de 2026-12-02 produz, byte a byte.
    ///
    /// `--nocapture` imprime as linhas; os asserts provam o veredito de cada
    /// uma e impedem que a classificação volte a ser binária.
    #[test]
    fn the_measured_settings_gets_classify_three_ways() {
        use epomaker_hid::packet;

        let zero_reply = |request: &[u8; REPORT_LEN]| {
            let mut reply = *request;
            reply[1..7].fill(0);
            reply
        };
        let answer = |request: &[u8; REPORT_LEN], payload: &[u8]| {
            let mut reply = packet(request[0], payload);
            reply[7] = request[7];
            reply
        };
        let hex = |frame: &[u8; REPORT_LEN]| {
            frame[..8]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        };

        let mut rows: Vec<(
            u8,
            &'static str,
            [u8; REPORT_LEN],
            [u8; REPORT_LEN],
            ReplyClass,
        )> = Vec::new();
        // 0x84/0x86/0x89/0x91 com valor 0: payload zerado e checksum preservado.
        for (opcode, name) in GEN2_SETTINGS_GETS {
            let request = packet(*opcode, &[0x01]);
            let reply = zero_reply(&request);
            rows.push((*opcode, name, request, reply, ReplyClass::EmptyAnswer));
        }
        // 0x84 com perfil 2: o payload difere do pedido.
        let profile_request = packet(0x84, &[0x01]);
        rows.push((
            0x84,
            "GET_PROFILE",
            profile_request,
            answer(&profile_request, &[0x02]),
            ReplyClass::Answer,
        ));
        // 0x8C e 0x97 continuam devolvendo o pedido inteiro.
        for (opcode, name) in [(0x8C, "LOAD_CUSTOM_LAYER"), (0x97, "GET_AUTOOS")] {
            let request = packet(opcode, &[0x00]);
            rows.push((opcode, name, request, request, ReplyClass::Echo));
        }

        println!("pedido                      resposta                    veredito");
        for (_, _, request, reply, verdict) in &rows {
            println!(
                "{:<27} {:<27} {}",
                hex(request),
                hex(reply),
                verdict.label()
            );
        }

        for (opcode, name, request, reply, expected) in &rows {
            assert_eq!(
                classify_reply(request, reply),
                *expected,
                "0x{opcode:02x} {name}"
            );
        }
        assert!(
            !rows[5].4.is_answer() && !rows[6].4.is_answer(),
            "ECO não é resposta"
        );
        assert!(
            rows[1].4.is_answer(),
            "RESPOSTA_VAZIA é resposta de valor 0"
        );
    }

    #[test]
    fn the_gen2_plan_carries_the_measured_configuration_gets() {
        let plan = ReadPlan::for_family(BoardFamily::RoyuanGen2);
        let opcodes = plan.opcodes();
        for (opcode, _) in GEN2_SETTINGS_GETS {
            assert!(
                opcodes.contains(opcode),
                "0x{opcode:02x} responde na HE65 V2 e tem de estar no plano: {opcodes:02x?}"
            );
        }
        let profile = plan
            .steps
            .iter()
            .find(|step| step.opcode == 0x84)
            .expect("0x84 no plano do gen2");
        assert_eq!(profile.name, "GET_PROFILE");
        assert!(
            profile.region == "gen2/read_plan" || profile.region == "gen2/settings",
            "o 0x84 vem do plano do codec ou da lista de configuração: {}",
            profile.region
        );
        // O 0x85 (nome de GET_PROFILE no catálogo neutro) não entra no gen2.
        assert!(!opcodes.contains(&0x85));
    }

    #[test]
    fn the_candidate_list_numbers_every_codec_frame_with_a_read_opcode() {
        let list = candidates();
        assert!(list.len() > 1, "o codec publica mais de um frame");
        assert_eq!(list[0].index, 1);
        assert_eq!(list[0].opcode, 0x8F, "o identify vem primeiro");
        assert!(
            list.iter().enumerate().all(|(i, item)| item.index == i + 1),
            "os índices são 1-based e contínuos"
        );
        assert!(
            list.iter().any(|item| item.opcode == 0xE5),
            "0xE5 tem candidatos (sub/página)"
        );
        assert!(
            list.iter().any(|item| item.framing == "prefixed"),
            "o framing 0xAA também é sondável"
        );
        // A lista inteira passa pela allowlist: nenhum candidato é escrita.
        for item in &list {
            assert!(
                probe::is_read_opcode(item.opcode),
                "candidato {} (0x{:02x}) fora da allowlist",
                item.index,
                item.opcode
            );
            // O espelho da tríade magnética é o frame de escrita do
            // fornecedor (0x1B/0x1C/0x1E): nunca pode virar candidato.
            assert!(
                !matches!(item.opcode, 0x1B | 0x1C | 0x1E),
                "candidato {} é o frame de escrita 0x{:02x}",
                item.index,
                item.opcode
            );
        }
        assert!(
            list.iter().any(|item| item.opcode == 0x9B),
            "a leitura 0x9B continua ofertada"
        );
        let first = candidate(1).expect("candidato 1 existe");
        assert_eq!(first.opcode, 0x8F);
        assert_eq!(first.request().opcode, 0x8F);
        assert!(candidate(0).is_none(), "a numeração começa em 1");
        assert!(candidate(list.len() + 1).is_none());
        assert!(candidate(1).unwrap().describe().starts_with("#1 "));
    }

    #[test]
    fn the_catalogue_fallback_still_refuses_writes() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let plan = ReadPlan::catalogue();
        assert_eq!(plan.source, PlanSource::Catalogue);
        assert_eq!(plan.opcodes(), probe::default_opcodes());
        assert!(plan.describe().contains("lista fixa"));
    }
}
