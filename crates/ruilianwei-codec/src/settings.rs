//! Opções gerais — comando `0x14`.
//!
//! Evidência: `bundle.pretty.js` 108561-108584 (`rlw_factory_reset`) e
//! 108636-108676 (`rlw_set_win_lock`). O bloco de opções mora em `[4] = 1`;
//! `[5] = 1` dispara o reset de fábrica.

use crate::frame::{Command, Packet};

/// `[4] = 1` — página de opções gerais.
pub const SUB_OPTIONS: u8 = 1;
/// `[5] = 1` — restauração de fábrica.
pub const SUB_FACTORY_RESET: u8 = 1;

/// Estado das travas de tecla (Win Lock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WinLock {
    /// Bloqueia a tecla Windows.
    pub lock_win: bool,
    /// Bloqueia Shift+Tab.
    pub lock_shift_tab: bool,
    /// Bloqueia Alt+Tab.
    pub lock_alt_tab: bool,
    /// Bloqueia Alt+F4.
    pub lock_alt_f4: bool,
    /// Modo de 6 teclas (NKRO/6KRO) em `[18]`.
    pub is_6key_mode: bool,
}

/// Pacote de restauração de fábrica (`0x14 0x04=1 0x05=1`).
pub fn factory_reset_request() -> Packet {
    let mut p = Packet::new(Command::Settings, 0);
    p.bytes_mut()[4] = SUB_OPTIONS;
    p.bytes_mut()[5] = SUB_FACTORY_RESET;
    p
}

/// Pacote de gravação do Win Lock.
///
/// Reproduz 108655-108656: `[4]=1`, `[12]=lockWin`, `[13]=lockShiftTab`,
/// `[14]=lockAltTab`, `[15]=lockAltF4`, `[18]=is6KeyMode`.
pub fn win_lock_request(state: &WinLock) -> Packet {
    let mut p = Packet::new(Command::Settings, 0);
    p.bytes_mut()[4] = SUB_OPTIONS;
    p.bytes_mut()[12] = state.lock_win as u8;
    p.bytes_mut()[13] = state.lock_shift_tab as u8;
    p.bytes_mut()[14] = state.lock_alt_tab as u8;
    p.bytes_mut()[15] = state.lock_alt_f4 as u8;
    p.bytes_mut()[18] = state.is_6key_mode as u8;
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_de_fabrica_e_0x14_0x04_1_0x05_1() {
        let p = factory_reset_request();
        assert_eq!(p.as_slice()[..6], [0x14, 0x00, 0x00, 0x00, 0x01, 0x01]);
        assert!(p.as_slice()[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn win_lock_escreve_nas_posicoes_12_a_15_e_18() {
        let state = WinLock {
            lock_win: true,
            lock_shift_tab: false,
            lock_alt_tab: true,
            lock_alt_f4: true,
            is_6key_mode: false,
        };
        let p = win_lock_request(&state);
        assert_eq!(p.as_slice()[4], 0x01);
        assert_eq!(p.as_slice()[5], 0x00);
        assert_eq!(
            &p.as_slice()[12..16],
            &[1, 0, 1, 1],
            "ordem: win, shift+tab, alt+tab, alt+f4"
        );
        assert_eq!(p.as_slice()[18], 0);
    }

    #[test]
    fn win_lock_tudo_desligado_gera_zeros() {
        let p = win_lock_request(&WinLock::default());
        assert_eq!(p.as_slice()[12..16], [0, 0, 0, 0]);
        assert_eq!(p.as_slice()[18], 0);
    }
}
