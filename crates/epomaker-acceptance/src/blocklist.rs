//! O blocklist: opcodes que **nunca** podem aparecer num proof.
//!
//! A escrita num ROYUAN não tem ACK. A única coisa que separa "provei que o
//! teclado aceita escrita" de "apaguei a configuração do usuário" é a lista do
//! que o harness não pode enviar. Ela é explícita aqui, com o motivo de cada
//! entrada, e [`crate::proof::verify`] recusa qualquer prova que contenha um
//! destes números — inclusive uma prova editada à mão.

use royuan_codec::Family;

/// Um comando que o harness não tem direito de enviar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Destructive {
    /// Nome do comando na tabela do fornecedor.
    pub name: &'static str,
    /// Byte 0 do frame.
    pub opcode: u8,
    /// Família em que este número tem este significado.
    pub family: Family,
    /// Por que ele é irreversível com o backup que o harness faz.
    pub why: &'static str,
}

/// O blocklist inteiro. Cinco números distintos: `0x0C` (userpic) é o mesmo nas
/// duas famílias, o reset e a macro não são.
pub const DESTRUCTIVE: [Destructive; 6] = [
    Destructive {
        name: "FEA_CMD_SET_RESERT",
        opcode: 0x02,
        family: Family::Yc500,
        why: "factory reset: o firmware zera keymap e macros, e o backup que o harness guarda deixa de descrever o teclado",
    },
    Destructive {
        name: "FEA_CMD_SET_USERPIC",
        opcode: 0x0C,
        family: Family::Yc500,
        why: "grava imagem no setor de userpic, região que o harness não fotografa e não sabe restaurar",
    },
    Destructive {
        name: "FEA_CMD_SET_MACRO",
        opcode: 0x16,
        family: Family::Yc500,
        why: "reescreve a tabela de macros inteira; o backup versionado desta fase cobre keymap e luz, não macros",
    },
    Destructive {
        name: "FEA_CMD_SET_RESERT",
        opcode: 0x01,
        family: Family::Gen2,
        why: "factory reset na família gen2: apaga keymap e macros sem caminho de volta",
    },
    Destructive {
        name: "FEA_CMD_SET_USERPIC",
        opcode: 0x0C,
        family: Family::Gen2,
        why: "grava imagem no setor de userpic, fora do escopo do backup",
    },
    Destructive {
        name: "FEA_CMD_SET_MACRO",
        opcode: 0x0B,
        family: Family::Gen2,
        why: "reescreve a tabela de macros; não há leitura de volta completa para provar a restauração",
    },
];

/// `true` quando o opcode está no blocklist de **qualquer** família.
///
/// A checagem é global de propósito: uma prova declara a família que usou, mas
/// um número destes não deve atravessar o harness nem por engano de resolução.
pub fn is_destructive(opcode: u8) -> bool {
    DESTRUCTIVE.iter().any(|entry| entry.opcode == opcode)
}

/// A entrada do blocklist que cobre este opcode, se houver.
pub fn lookup(opcode: u8) -> Option<&'static Destructive> {
    DESTRUCTIVE.iter().find(|entry| entry.opcode == opcode)
}

/// Recusa um opcode com a frase que explica o perigo.
pub fn check(opcode: u8) -> Result<(), String> {
    match lookup(opcode) {
        None => Ok(()),
        Some(entry) => Err(format!(
            "opcode {} ({}, família {}) é destrutivo: {}",
            hex(opcode),
            entry.name,
            entry.family.name(),
            entry.why
        )),
    }
}

/// Formata um opcode como o protocolo o escreve (`0x8f`).
pub fn hex(opcode: u8) -> String {
    format!("{opcode:#04x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocklist_covers_both_family_resets_and_macros() {
        assert!(is_destructive(Family::Yc500.reset()));
        assert!(is_destructive(Family::Gen2.reset()));
        assert!(is_destructive(Family::Yc500.macro_set()));
        assert!(is_destructive(Family::Gen2.macro_set()));
        assert!(is_destructive(Family::Yc500.userpic_set()));
    }

    #[test]
    fn keymap_opcodes_are_not_on_the_blocklist() {
        for family in [Family::Yc500, Family::Gen2] {
            assert!(!is_destructive(family.keymap_set()));
            assert!(!is_destructive(family.keymap_get()));
            assert!(!is_destructive(family.fn_set()));
            assert!(!is_destructive(family.ledparam_set()));
            if let Some(opcode) = family.single_slot_set(false) {
                assert!(!is_destructive(opcode));
            }
        }
    }

    #[test]
    fn refusal_names_the_opcode_and_the_reason() {
        let message = check(0x02).expect_err("0x02 é reset no yc500");
        assert!(message.contains("0x02"));
        assert!(message.contains("factory reset"));
    }
}
