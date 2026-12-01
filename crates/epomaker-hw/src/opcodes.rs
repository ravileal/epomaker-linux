//! Os seis opcodes que o caminho reversível usa, resolvidos por
//! `protocol_variants` — nunca por USB ID.
//!
//! A tabela do fornecedor colide entre variantes (`0x09` é `SET_KEYMATRIX` no
//! yc500 e `SET_KBOPTION` no gen2). Aqui a família é a única entrada: o escopo
//! de protocolo vem dela, e `resolve` recusa (`Ambiguous`) quando o escopo não
//! fixa o número. Nenhum default silencioso.

use protocol_variants::{resolve, ResolveError};
use royuan_codec::Family;

use crate::error::HwError;

/// Os comandos que o backup/apply exigem que a variante defina.
pub const REQUIRED: [&str; 6] = [
    "FEA_CMD_SET_KEYMATRIX",
    "FEA_CMD_GET_KEYMATRIX",
    "FEA_CMD_SET_FN",
    "FEA_CMD_GET_FN",
    "FEA_CMD_SET_LEDPARAM",
    "FEA_CMD_GET_LEDPARAM",
];

/// Os números que o adaptador vai pôr no fio.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HidOpcodes {
    pub set_keymap: u8,
    pub get_keymap: u8,
    pub set_fn: u8,
    pub get_fn: u8,
    pub set_ledparam: u8,
    pub get_ledparam: u8,
}

impl HidOpcodes {
    /// Resolve os seis comandos no escopo dado.
    pub fn resolve(scope: &str) -> Result<Self, HwError> {
        Self::resolve_with_extra(scope, &[]).map(|(opcodes, _)| opcodes)
    }

    /// Igual a [`HidOpcodes::resolve`], resolvendo comandos extras junto.
    ///
    /// Existe para provar a recusa: um comando ambíguo em qualquer posição
    /// aborta a resolução inteira, em vez de escolher um número.
    pub fn resolve_with_extra(
        scope: &str,
        extra: &[&str],
    ) -> Result<(Self, Vec<(String, u8)>), HwError> {
        let mut values: Vec<(String, u8, String)> = Vec::new();
        for name in REQUIRED.iter().copied().chain(extra.iter().copied()) {
            let value = resolve(scope, name).map_err(|err| match err {
                ResolveError::UnknownProtocol(protocol) => HwError::UnknownVariant(protocol),
                ResolveError::UnknownCommand {
                    protocol_id,
                    command,
                } => HwError::UnknownCommand {
                    scope: protocol_id,
                    command,
                },
                ResolveError::Ambiguous {
                    command,
                    candidates,
                } => HwError::AmbiguousVariant {
                    scope: scope.to_string(),
                    command,
                    candidates: candidates
                        .iter()
                        .map(|c| format!("{}={}", c.variant, c.opcode))
                        .collect::<Vec<_>>()
                        .join(", "),
                },
            })?;
            if value.opcode > u8::MAX as u16 {
                return Err(HwError::OpcodeDivergence {
                    scope: scope.to_string(),
                    command: name.to_string(),
                    opcode: u8::MAX,
                    family: "raw".to_string(),
                    expected: 0,
                });
            }
            values.push((
                name.to_string(),
                value.opcode as u8,
                value.variant.id.to_string(),
            ));
        }
        let get = |name: &str| {
            values
                .iter()
                .find(|(n, _, _)| n == name)
                .map(|(_, op, _)| *op)
                .expect("todos os comandos obrigatórios foram resolvidos")
        };
        let opcodes = Self {
            set_keymap: get("FEA_CMD_SET_KEYMATRIX"),
            get_keymap: get("FEA_CMD_GET_KEYMATRIX"),
            set_fn: get("FEA_CMD_SET_FN"),
            get_fn: get("FEA_CMD_GET_FN"),
            set_ledparam: get("FEA_CMD_SET_LEDPARAM"),
            get_ledparam: get("FEA_CMD_GET_LEDPARAM"),
        };
        let resolved = values
            .into_iter()
            .map(|(name, op, _)| (name, op))
            .collect::<Vec<_>>();
        Ok((opcodes, resolved))
    }

    /// Confere a tabela resolvida contra o que `royuan-codec` transmite.
    ///
    /// Uma variante que resolva `SET_KEYMATRIX` para o número de outra família
    /// não abre o dispositivo: é exatamente o caso `0x09`/`0x0A`.
    pub fn verify_family(&self, scope: &str, family: Family) -> Result<(), HwError> {
        let expected = [
            (
                "FEA_CMD_SET_KEYMATRIX",
                self.set_keymap,
                family.keymap_set(),
            ),
            (
                "FEA_CMD_GET_KEYMATRIX",
                self.get_keymap,
                family.keymap_get(),
            ),
            ("FEA_CMD_SET_FN", self.set_fn, family.fn_set()),
            ("FEA_CMD_GET_FN", self.get_fn, family.fn_get()),
            (
                "FEA_CMD_SET_LEDPARAM",
                self.set_ledparam,
                family.ledparam_set(),
            ),
            (
                "FEA_CMD_GET_LEDPARAM",
                self.get_ledparam,
                family.ledparam_get(),
            ),
        ];
        for (command, got, want) in expected {
            if got != want {
                return Err(HwError::OpcodeDivergence {
                    scope: scope.to_string(),
                    command: command.to_string(),
                    opcode: got,
                    family: family.name().to_string(),
                    expected: want,
                });
            }
        }
        Ok(())
    }
}

/// Escopo de protocolo que fixa os opcodes de uma família.
///
/// `yc500` é o id da variante CommonKbYc500 (tabela `yc-kb`); `rongyuan-v1` é o
/// `protocol_id` das três variantes gen2, que concordam nos seis comandos.
pub fn scope_for(family: Family) -> &'static str {
    match family {
        Family::Yc500 => "yc500",
        Family::Gen2 => "rongyuan-v1",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yc500_and_gen2_resolve_the_documented_numbers() {
        let yc = HidOpcodes::resolve("yc500").unwrap();
        assert_eq!((yc.set_keymap, yc.get_keymap), (0x09, 0x89));
        assert_eq!((yc.set_fn, yc.get_fn), (0x10, 0x90));
        assert_eq!((yc.set_ledparam, yc.get_ledparam), (0x07, 0x87));

        let gen2 = HidOpcodes::resolve("rongyuan-v1").unwrap();
        assert_eq!((gen2.set_keymap, gen2.get_keymap), (0x0A, 0x8A));
        assert_eq!((gen2.set_fn, gen2.get_fn), (0x10, 0x90));
        yc.verify_family("yc500", Family::Yc500).unwrap();
        gen2.verify_family("rongyuan-v1", Family::Gen2).unwrap();
    }

    #[test]
    fn ambiguous_command_is_refused_instead_of_defaulted() {
        // Três variantes gen2 discordam de GET_RF_VERSION (128 contra 197).
        let err =
            HidOpcodes::resolve_with_extra("rongyuan-v1", &["FEA_CMD_GET_RF_VERSION"]).unwrap_err();
        match err {
            HwError::AmbiguousVariant {
                command,
                candidates,
                ..
            } => {
                assert_eq!(command, "FEA_CMD_GET_RF_VERSION");
                assert!(
                    candidates.contains("=128") && candidates.contains("=197"),
                    "{candidates}"
                );
            }
            other => panic!("esperava AmbiguousVariant, veio {other:?}"),
        }
    }

    #[test]
    fn scope_without_keymap_is_refused() {
        let err = HidOpcodes::resolve("dongle").unwrap_err();
        assert!(matches!(err, HwError::UnknownCommand { .. }), "{err:?}");
        let err = HidOpcodes::resolve("nao-existe").unwrap_err();
        assert!(matches!(err, HwError::UnknownVariant(_)), "{err:?}");
    }

    #[test]
    fn wrong_family_table_is_refused() {
        let yc = HidOpcodes::resolve("yc500").unwrap();
        let err = yc.verify_family("yc500", Family::Gen2).unwrap_err();
        assert!(matches!(err, HwError::OpcodeDivergence { .. }), "{err:?}");
    }
}
