//! O perfil de placa: a única fonte de opcode da crate.
//!
//! Um [`BoardProfile`] só existe depois de a variante de protocolo ter sido
//! resolvida em `protocol-variants`. Nunca há default, nunca há "chute pelo USB
//! ID": se a tabela da família não fecha um número, o perfil não abre.

use royuan_codec::{Family, LayerKind};

use crate::error::OpError;
use crate::keyboard::{page_count, page_len, wire_shape, Op, Opcodes, Shape};

/// Comandos que o fluxo de backup/apply precisa que a variante defina.
pub const REQUIRED: [&str; 6] = [
    "FEA_CMD_SET_KEYMATRIX",
    "FEA_CMD_GET_KEYMATRIX",
    "FEA_CMD_SET_FN",
    "FEA_CMD_GET_FN",
    "FEA_CMD_SET_LEDPARAM",
    "FEA_CMD_GET_LEDPARAM",
];

/// Uma placa resolvida: escopo, variante representativa, família e tabela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardProfile {
    scope: String,
    variant: String,
    confirmed_by: usize,
    family: Family,
    extra: Vec<String>,
}

impl BoardProfile {
    /// Abre o perfil para um escopo (`"yc500"`, `"yc-kb"`, `"rongyuan-v1"` …).
    ///
    /// Recusa quando a resolução é ambígua, quando um dos seis comandos não
    /// existe no escopo, e quando os números resolvidos não fecham com nenhuma
    /// família de `royuan-codec`.
    pub fn open(scope: &str) -> Result<Self, OpError> {
        Self::open_requiring(scope, &[])
    }

    /// Igual a [`BoardProfile::open`], exigindo comandos extras.
    ///
    /// Serve para fluxos que precisam de mais do que keymap e luz — por exemplo
    /// um handshake que consulte `FEA_CMD_GET_RF_VERSION`. Se o escopo for
    /// ambíguo nesse comando, o perfil não abre: é melhor não escrever do que
    /// escolher um número.
    pub fn open_requiring(scope: &str, extra: &[&str]) -> Result<Self, OpError> {
        let mut numbers = Vec::new();
        for name in REQUIRED.iter().copied().chain(extra.iter().copied()) {
            let resolved = protocol_variants::resolve(scope, name).map_err(|e| match e {
                protocol_variants::ResolveError::UnknownProtocol(p) => {
                    OpError::UnknownVariant(p)
                }
                protocol_variants::ResolveError::UnknownCommand { protocol_id, command } => {
                    OpError::UnknownCommand {
                        scope: protocol_id,
                        command,
                    }
                }
                protocol_variants::ResolveError::Ambiguous {
                    command,
                    candidates,
                } => OpError::AmbiguousVariant {
                    command,
                    candidates: candidates
                        .iter()
                        .map(|c| format!("{}={}", c.variant, c.opcode))
                        .collect::<Vec<_>>()
                        .join(", "),
                },
            })?;
            numbers.push((name, resolved.opcode as u8, resolved.variant.id, resolved.confirmed_by));
        }

        let family = infer_family(&numbers, scope)?;
        let first = &numbers[0];

        Ok(Self {
            scope: scope.to_string(),
            variant: first.2.to_string(),
            confirmed_by: first.3,
            family,
            extra: extra.iter().map(|s| s.to_string()).collect(),
        })
    }

    /// Reconfere a resolução no momento do uso (a tabela é estática, mas a
    /// chamada é barata e mantém a invariante explícita em `apply`).
    pub fn recheck(&self) -> Result<(), OpError> {
        let extra: Vec<&str> = self.extra.iter().map(String::as_str).collect();
        let again = Self::open_requiring(&self.scope, &extra)?;
        if again.family != self.family || again.variant != self.variant {
            return Err(OpError::OpcodeDivergence {
                scope: self.scope.clone(),
                detail: format!(
                    "resolução mudou entre abertura e escrita ({} / {} → {} / {})",
                    self.variant,
                    self.family.name(),
                    again.variant,
                    again.family.name()
                ),
            });
        }
        Ok(())
    }

    /// Família de opcodes que o perfil fala.
    pub fn family(&self) -> Family {
        self.family
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Variante representativa que definiu os números.
    pub fn variant(&self) -> &str {
        &self.variant
    }

    /// Quantas variantes do escopo concordaram com todos os números.
    pub fn confirmed_by(&self) -> usize {
        self.confirmed_by
    }

    pub fn extra_commands(&self) -> &[String] {
        &self.extra
    }

    pub fn pages(&self) -> u8 {
        page_count(self.family)
    }

    pub fn page_bytes(&self, page: u8) -> usize {
        page_len(self.family, page)
    }

    /// Bytes de uma camada como o fio a transmite (504 no yc500, 512 no gen2).
    pub fn layer_bytes(&self) -> usize {
        (0..self.pages()).map(|p| self.page_bytes(p)).sum()
    }
}

impl Opcodes for BoardProfile {
    fn family(&self) -> Family {
        self.family
    }

    fn shape(&self, op: Op, layer: LayerKind) -> Shape {
        wire_shape(self.family, op, layer)
    }
}

/// Deduz a família comparando os números resolvidos com as duas tabelas do
/// `royuan-codec`. Zero ou duas famílias casando é divergência, não empate.
fn infer_family(numbers: &[(&str, u8, &'static str, usize)], scope: &str) -> Result<Family, OpError> {
    let get = |name: &str| {
        numbers
            .iter()
            .find(|(n, _, _, _)| *n == name)
            .map(|(_, op, _, _)| *op)
    };

    let mut matches = Vec::new();
    let mut detail = Vec::new();
    for family in [Family::Yc500, Family::Gen2] {
        let expected: Vec<(&str, u8)> = vec![
            ("FEA_CMD_SET_KEYMATRIX", family.keymap_set()),
            ("FEA_CMD_GET_KEYMATRIX", family.keymap_get()),
            ("FEA_CMD_SET_FN", family.fn_set()),
            ("FEA_CMD_GET_FN", family.fn_get()),
            ("FEA_CMD_SET_LEDPARAM", family.ledparam_set()),
            ("FEA_CMD_GET_LEDPARAM", family.ledparam_get()),
        ];
        let ok = expected
            .iter()
            .all(|(name, op)| get(name) == Some(*op));
        if ok {
            matches.push(family);
        } else {
            let diffs: Vec<String> = expected
                .iter()
                .filter(|(name, op)| get(name) != Some(*op))
                .map(|(name, op)| format!("{name}={op:#04x}"))
                .collect();
            detail.push(format!("{}: {}", family.name(), diffs.join(" ")));
        }
    }

    match matches.as_slice() {
        [one] => Ok(*one),
        [] => Err(OpError::OpcodeDivergence {
            scope: scope.to_string(),
            detail: format!("nenhuma família casa ({})", detail.join("; ")),
        }),
        _ => Err(OpError::OpcodeDivergence {
            scope: scope.to_string(),
            detail: "as duas famílias casam — tabela incoerente".to_string(),
        }),
    }
}
