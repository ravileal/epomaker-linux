//! Balanço press/release de um slot de macro — o par que o fornecedor exige
//! antes de gravar (`checkAreAllKeysReleased`,
//! `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:487`, coluna
//! 251053).
//!
//! Uma macro é uma sequência de registros; cada registro é *uma* transição,
//! não um par. Se o autor abre uma tecla e não a fecha, o firmware recebe um
//! `KEY_DOWN` sem `KEY_UP`: a tecla fica **presa** no host até alguém soltá-la
//! (ou até a placa reiniciar). O app do fornecedor recusa esse macro na
//! gravação; este módulo faz a mesma checagem sobre os bytes do slot, sem
//! hardware.
//!
//! ## Layout que este módulo lê (`royuan_codec::macro_edit`)
//!
//! ```text
//! 0..2   u16 LE  repeat
//! 2..    registros: [usage, flag+delay] (+ u16 LE quando o delay não cabe)
//! fim    00 00 terminator (o resto é padding zero)
//! ```
//!
//! `flag` bit 7 = press (`KEY_DOWN_MASK`, 42183); bits 0..7 = delay seguinte
//! em dezenas de ms, e **zero** nesses bits significa que o delay vem como u16
//! LE logo depois (42188–42190). É essa regra que permite pular os registros
//! sem interpretar o tempo.
//!
//! ## O que fica de fora, e por quê
//!
//! * `0xF9` (`COORDINATE_MOTION`, 42185) é movimento de mouse, não tecla: não
//!   tem release e por isso não entra no balanço.
//! * Um `release` sem `press` **é** recusado, mesmo sendo "solto": ele só
//!   aparece quando o par anterior foi cortado (índice de slot trocado, blob
//!   truncado), e gravar isso ensina o firmware a soltar tecla que não apertou.
//! * O balanço é verificado na **gravação** (`BackupFile::sealed`), não na
//!   leitura: arquivos gerados antes desta regra continuam abrindo, e o
//!   chamador que quiser auditar um backup antigo chama
//!   [`crate::model::BackupFile::check_macro_balance`] explicitamente.

use std::fmt;

use crate::model::MacroSlot;

/// Bit 7 do byte de flag: o registro é um press.
pub const PRESS_FLAG: u8 = 0x80;

/// Bits 0..=6 do byte de flag: o delay que segue o registro, em dezenas de ms.
pub const DELAY_MASK: u8 = 0x7F;

/// Dois bytes de cabeçalho (repeat u16 LE) antes do primeiro registro.
pub const HEADER_BYTES: usize = 2;

/// Usage de movimento de mouse (`COORDINATE_MOTION`): não é tecla, não tem par.
pub const MOUSE_MOVE_USAGE: u8 = 0xF9;

/// O que está errado com o balanço de um slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroBalanceKind {
    /// `press` sem `release` correspondente: a tecla ficaria presa.
    Unreleased { usage: u8 },
    /// `release` sem `press` correspondente: par cortado.
    Unpressed { usage: u8 },
    /// O último registro não cabe inteiro nos bytes do slot.
    Truncated { offset: usize },
}

/// Falha de balanço, com o slot que a produziu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroBalanceError {
    /// Índice do slot (`MacroSlot::index`).
    pub index: u8,
    /// O que não fecha.
    pub kind: MacroBalanceKind,
}

impl fmt::Display for MacroBalanceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MacroBalanceKind::Unreleased { usage } => write!(
                f,
                "tecla 0x{usage:02X} pressionada sem release (ficaria presa no host)"
            ),
            MacroBalanceKind::Unpressed { usage } => write!(
                f,
                "release da tecla 0x{usage:02X} sem press correspondente (par cortado)"
            ),
            MacroBalanceKind::Truncated { offset } => {
                write!(f, "registro truncado no byte {offset} do slot")
            }
        }
    }
}

impl fmt::Display for MacroBalanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "macro {}: {}", self.index, self.kind)
    }
}

impl std::error::Error for MacroBalanceError {}

impl MacroBalanceError {
    /// Erro do slot `index` com a causa `kind`.
    pub fn new(index: u8, kind: MacroBalanceKind) -> Self {
        Self { index, kind }
    }
}

/// Confere o balanço press/release dos bytes de **um** slot.
///
/// Devolve o conjunto de teclas que ficaram abertas como erro — a primeira,
/// que é a que o usuário precisa ver para corrigir o macro.
pub fn check_blob(blob: &[u8]) -> Result<(), MacroBalanceKind> {
    if blob.is_empty() {
        // Slot vazio é macro ausente, não macro inválido.
        return Ok(());
    }
    if blob.len() < HEADER_BYTES {
        return Err(MacroBalanceKind::Truncated { offset: 0 });
    }

    let mut offset = HEADER_BYTES;
    let mut held: Vec<u8> = Vec::new();

    while offset + 2 <= blob.len() {
        let usage = blob[offset];
        let flags = blob[offset + 1];
        // `00 00` é o terminator; o que vem depois é padding zero do slot.
        if usage == 0 && flags == 0 {
            return finish(&held);
        }
        let mut next = offset + 2;
        if flags & DELAY_MASK == 0 {
            // Delay fora dos 7 bits: u16 LE logo depois do registro.
            if next + 2 > blob.len() {
                return Err(MacroBalanceKind::Truncated { offset });
            }
            next += 2;
        }
        if usage != MOUSE_MOVE_USAGE {
            if flags & PRESS_FLAG != 0 {
                if !held.contains(&usage) {
                    held.push(usage);
                }
            } else if let Some(position) = held.iter().position(|key| *key == usage) {
                held.remove(position);
            } else {
                return Err(MacroBalanceKind::Unpressed { usage });
            }
        }
        offset = next;
    }

    // Sem terminator explícito: só é aceitável se o resto do slot for padding.
    if blob[offset..].iter().all(|byte| *byte == 0) {
        return finish(&held);
    }
    Err(MacroBalanceKind::Truncated { offset })
}

fn finish(held: &[u8]) -> Result<(), MacroBalanceKind> {
    match held.first() {
        Some(usage) => Err(MacroBalanceKind::Unreleased { usage: *usage }),
        None => Ok(()),
    }
}

/// Confere um slot do backup, citando o índice no erro.
pub fn check_slot(slot: &MacroSlot) -> Result<(), MacroBalanceError> {
    // Hexadecimal inválido já é recusado por `MacroSlot::bytes`; aqui só o
    // balanço, e um blob ilegível conta como truncado.
    match slot.bytes() {
        Ok(blob) => check_blob(&blob).map_err(|kind| MacroBalanceError::new(slot.index, kind)),
        Err(_) => Err(MacroBalanceError::new(
            slot.index,
            MacroBalanceKind::Truncated { offset: 0 },
        )),
    }
}

/// Confere todos os slots de um backup, na ordem em que aparecem.
pub fn check_all(macros: &[MacroSlot]) -> Result<(), MacroBalanceError> {
    for slot in macros {
        check_slot(slot)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// press(0x04) delay 1; release(0x04) delay 40; terminator.
    const PAIR: [u8; 8] = [0x01, 0x00, 0x04, 0x81, 0x04, 0x28, 0x00, 0x00];

    #[test]
    fn a_press_release_pair_balances() {
        check_blob(&PAIR).unwrap();
    }

    #[test]
    fn a_press_without_release_is_refused() {
        let stuck = [0x01, 0x00, 0x04, 0x81, 0x00, 0x00];
        assert_eq!(
            check_blob(&stuck).unwrap_err(),
            MacroBalanceKind::Unreleased { usage: 0x04 }
        );
    }

    #[test]
    fn a_release_without_press_is_refused() {
        let orphan = [0x01, 0x00, 0x04, 0x01, 0x00, 0x00];
        assert_eq!(
            check_blob(&orphan).unwrap_err(),
            MacroBalanceKind::Unpressed { usage: 0x04 }
        );
    }

    #[test]
    fn the_long_delay_form_is_skipped() {
        // press(0x04) com delay 0 nos 7 bits: o u16 LE seguinte faz parte do
        // registro; release(0x04); terminator.
        let long = [0x01, 0x00, 0x04, 0x80, 0xE8, 0x03, 0x04, 0x00, 0x00, 0x00];
        check_blob(&long).unwrap();
    }

    #[test]
    fn mouse_motion_has_no_pair_to_close() {
        let motion = [0x01, 0x00, 0x04, 0x81, 0xF9, 0x05, 0x04, 0x00, 0x00, 0x00];
        check_blob(&motion).unwrap();
    }

    #[test]
    fn an_empty_slot_is_not_a_macro() {
        check_blob(&[]).unwrap();
        check_blob(&[0x00, 0x00]).unwrap();
        check_blob(&[0x00; 16]).unwrap();
    }

    #[test]
    fn a_cut_record_is_named_at_its_offset() {
        assert_eq!(
            check_blob(&[0x01, 0x00, 0x04]).unwrap_err(),
            MacroBalanceKind::Truncated { offset: 2 }
        );
        assert_eq!(
            check_blob(&[0x01, 0x00, 0x04, 0x80, 0x01]).unwrap_err(),
            MacroBalanceKind::Truncated { offset: 2 }
        );
    }
}
