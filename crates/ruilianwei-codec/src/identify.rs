//! Identificação: `0x0D` (`initProduct`) e `0x01` (`initSupport`).
//!
//! É o primeiro par de comandos que o SDK manda em qualquer sessão: sem a
//! string de produto e o bitmap de capacidades, o app não sabe qual UI montar.
//! Os dois são requisições de 63 bytes com só o byte 0 preenchido.
//!
//! Prova, toda no SDK recuperado (`re/vendor/hid-manager.pretty.js`):
//!
//! * os opcodes são constantes do módulo: `i = 1` (`:651`) e `d = 13` (`:658`);
//! * `initProduct` monta `new Uint8Array(63)`, `t[0] = d`, e repete até três
//!   vezes enquanto `r[3] != 0` (`:1314-1339`);
//! * a resposta de `0x0D` tem status em `[3]`, comprimento em `[4]` e uma
//!   string UTF-8 separada por vírgulas em `[5..5+len]`; o campo 5 é a versão
//!   de firmware, com `V` removido e `_` trocado por `.` (`:1323-1336`);
//! * `initSupport` monta `new Uint8Array(63)`, `e[0] = i`, e lê 18 bytes de
//!   flags em `[5..23]` (`:1341-1401`), mais `triMode = t[10]` e
//!   `isModeChange = t[1]` (`:1402-1410`).
//!
//! Nada aqui abre HID: os bytes saem por [`crate::Transport`], como o resto da
//! crate.

use crate::frame::{Command, Error, Packet, HEADER_LEN, PACKET_LEN};

/// Tentativas padrão de `initProduct` (o SDK usa `e = 3` —
/// `hid-manager.pretty.js:1314`).
pub const INIT_PRODUCT_ATTEMPTS: u8 = 3;

/// Bytes de flags na resposta de `initSupport` (`t.slice(5, 23)` —
/// `hid-manager.pretty.js:1349`).
pub const SUPPORT_FLAGS_LEN: usize = 18;

/// Índice do byte de status na resposta de `0x0D` (`r[3] === 0` —
/// `hid-manager.pretty.js:1323`).
pub const PRODUCT_STATUS_INDEX: usize = 3;

/// Índice do comprimento da string na resposta de `0x0D` (`r[4]` —
/// `hid-manager.pretty.js:1324`).
pub const PRODUCT_LEN_INDEX: usize = 4;

/// Campo da string de `0x0D` que carrega a versão de firmware (`i[5]` —
/// `hid-manager.pretty.js:1329`).
pub const PRODUCT_VERSION_FIELD: usize = 5;

/// Requisição de `initProduct` (`0x0D`): 63 bytes, só `[0] = 0x0D`.
///
/// `hid-manager.pretty.js:1315-1316` — `new Uint8Array(63)`, `t[0] = d`.
pub fn init_product_request() -> Packet {
    Packet::new(Command::InitProduct, 0)
}

/// Requisição de `initSupport` (`0x01`): 63 bytes, só `[0] = 0x01`.
///
/// `hid-manager.pretty.js:1342-1343` — `new Uint8Array(63)`, `e[0] = i`.
pub fn init_support_request() -> Packet {
    Packet::new(Command::InitSupport, 0)
}

/// Produto decodificado da resposta de `0x0D`.
///
/// `infos` é o resultado do `split(',')` do SDK e `raw` é a string inteira —
/// as duas coisas que o vendor guarda em `store.product` (`:1332-1335`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductInfo {
    /// Campos separados por vírgula, com o campo 5 já normalizado.
    pub infos: Vec<String>,
    /// A string original, antes do `split`.
    pub raw: String,
}

impl ProductInfo {
    /// Decodifica a resposta de `initProduct`.
    ///
    /// Recusa status diferente de zero com [`Error::DeviceStatus`]. O SDK, no
    /// mesmo caso, tenta de novo e depois levanta exceção
    /// (`hid-manager.pretty.js:1323-1339`); aqui a decisão de repetir é de quem
    /// chama, que vê o erro.
    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < HEADER_LEN {
            return Err(Error::BufferTooShort {
                need: HEADER_LEN,
                got: buf.len(),
            });
        }
        let status = buf[PRODUCT_STATUS_INDEX];
        if status != 0 {
            return Err(Error::DeviceStatus(status));
        }
        let len = buf[PRODUCT_LEN_INDEX] as usize;
        let end = PRODUCT_STATUS_INDEX + 2 + len; // 5 + len
        if buf.len() < end {
            return Err(Error::BufferTooShort {
                need: end,
                got: buf.len(),
            });
        }
        let bytes = &buf[HEADER_LEN..HEADER_LEN + len];
        let raw = String::from_utf8_lossy(bytes).into_owned();
        let mut infos: Vec<String> = raw.split(',').map(|s| s.to_string()).collect();
        if infos.len() > PRODUCT_VERSION_FIELD {
            let field = &infos[PRODUCT_VERSION_FIELD];
            let cleaned: String = field
                .chars()
                .filter(|c| !matches!(c, '\u{0}'..='\u{8}' | '\u{e}'..='\u{1f}'))
                .filter(|c| *c != 'V')
                .map(|c| if c == '_' { '.' } else { c })
                .collect();
            infos[PRODUCT_VERSION_FIELD] = cleaned;
        }
        Ok(ProductInfo { infos, raw })
    }

    /// Versão de firmware (campo 5), se a string tiver esse campo.
    ///
    /// `hid-manager.pretty.js:1328-1331` — só normaliza quando `i.length > 5`.
    pub fn firmware_version(&self) -> Option<&str> {
        self.infos.get(PRODUCT_VERSION_FIELD).map(String::as_str)
    }
}

/// Bitmap de capacidades devolvido por `initSupport`.
///
/// Os campos seguem, um a um, o objeto `store.support` do SDK
/// (`hid-manager.pretty.js:1375-1401`). Todos os bytes fora de `flags` são
/// copiados também para `tri_mode`/`mode_change`, que o SDK lê do pacote
/// inteiro, não do bloco de flags (`:1402-1410`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SupportMap {
    flags: [u8; SUPPORT_FLAGS_LEN],
    tri_mode: u8,
    mode_change: u8,
}

impl SupportMap {
    /// Decodifica a resposta de `initSupport` (18 bytes em `[5..23]`).
    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        let need = HEADER_LEN + SUPPORT_FLAGS_LEN;
        if buf.len() < need {
            return Err(Error::BufferTooShort {
                need,
                got: buf.len(),
            });
        }
        let mut flags = [0u8; SUPPORT_FLAGS_LEN];
        flags.copy_from_slice(&buf[HEADER_LEN..need]);
        Ok(SupportMap {
            flags,
            tri_mode: buf[10],
            mode_change: buf[1],
        })
    }

    /// Byte bruto do bloco de flags, `0..18`.
    pub fn flag(&self, index: usize) -> u8 {
        self.flags.get(index).copied().unwrap_or(0)
    }

    /// `n[0] == 1` — trava de teclas (`lockKeyEnable`).
    pub fn lock_key_enable(&self) -> bool {
        self.flag(0) == 1
    }

    /// `n[9] == 1` — SOCD (`isSocd`).
    pub fn is_socd(&self) -> bool {
        self.flag(9) == 1
    }

    /// `n[10] == 1` — super performance (`isSupportSuperPerformance`).
    pub fn supports_super_performance(&self) -> bool {
        self.flag(10) == 1
    }

    /// `n[11] == 1` — modo super performance (`isSuperPerformanceMode`).
    pub fn super_performance_mode(&self) -> bool {
        self.flag(11) == 1
    }

    /// `n[12]` bit 7 — troca 6 teclas / all-keys (`isAllAnd6KeySwitch`).
    pub fn all_and_6_key_switch(&self) -> bool {
        self.flag(12) & 0x80 != 0
    }

    /// `n[12]` bit 6 — configuração de report das teclas (`isReportKeySettings`).
    pub fn report_key_settings(&self) -> bool {
        self.flag(12) & 0x40 != 0
    }

    /// `n[12]` bit 5 — ritmo de música (`isMusicRhythm`).
    pub fn music_rhythm(&self) -> bool {
        self.flag(12) & 0x20 != 0
    }

    /// `n[12]` bit 4 — dead band (`isDeadBand`).
    pub fn dead_band(&self) -> bool {
        self.flag(12) & 0x10 != 0
    }

    /// `n[12]` bit 3 — poll rate (`isPollRate`).
    pub fn poll_rate(&self) -> bool {
        self.flag(12) & 0x08 != 0
    }

    /// `n[12]` bit 2 — mais switches (`isMoreSwitch`).
    pub fn more_switch(&self) -> bool {
        self.flag(12) & 0x04 != 0
    }

    /// `n[12]` bit 1 — DKS com mouse (`isDKSMouse`).
    pub fn dks_mouse(&self) -> bool {
        self.flag(12) & 0x02 != 0
    }

    /// `n[12]` bit 0 — luz custom por tecla (`isCustomLight`).
    pub fn custom_light(&self) -> bool {
        self.flag(12) & 0x01 != 0
    }

    /// `n[13]` bit 5 — calibração por tecla (`isAnyKeyCalibration`).
    pub fn any_key_calibration(&self) -> bool {
        self.flag(13) & 0x20 != 0
    }

    /// `n[13]` bit 4 — RKRT (`isRKRT`).
    pub fn rkrt(&self) -> bool {
        self.flag(13) & 0x10 != 0
    }

    /// `n[13]` bit 3 — RS (`isRS`).
    pub fn rs(&self) -> bool {
        self.flag(13) & 0x08 != 0
    }

    /// `n[13]` bit 2 — gamepad (`isGamePad`).
    pub fn game_pad(&self) -> bool {
        self.flag(13) & 0x04 != 0
    }

    /// `n[13]` bit 1 — troca de posição da luz (`isLightPositionSwitch`).
    pub fn light_position_switch(&self) -> bool {
        self.flag(13) & 0x02 != 0
    }

    /// `n[13]` bit 0 — alta precisão (`isHighPrecision`).
    pub fn high_precision(&self) -> bool {
        self.flag(13) & 0x01 != 0
    }

    /// `n[14] == 1` — calibrado (`isCalibrated`).
    pub fn calibrated(&self) -> bool {
        self.flag(14) == 1
    }

    /// `n[15]` bit 3 — trava Alt+Tab (`lockAltTab`).
    pub fn lock_alt_tab(&self) -> bool {
        self.flag(15) & 0x08 != 0
    }

    /// `n[15]` bit 2 — trava Alt+F4 (`lockAltF4`).
    pub fn lock_alt_f4(&self) -> bool {
        self.flag(15) & 0x04 != 0
    }

    /// `n[15]` bit 1 — trava Shift+Tab (`lockShiftTab`).
    pub fn lock_shift_tab(&self) -> bool {
        self.flag(15) & 0x02 != 0
    }

    /// `n[15]` bit 0 — trava Win (`lockWin`).
    pub fn lock_win(&self) -> bool {
        self.flag(15) & 0x01 != 0
    }

    /// `n[16] == 1` — ritmo de música ligado (`isMusicRhythmOn`).
    pub fn music_rhythm_on(&self) -> bool {
        self.flag(16) == 1
    }

    /// `n[17]` bit 0 — modo 6 teclas (`is6KeyMode`).
    pub fn six_key_mode(&self) -> bool {
        self.flag(17) & 0x01 != 0
    }

    /// `performanceValue` — o byte 15 inteiro (`hid-manager.pretty.js:1402`).
    pub fn performance_value(&self) -> u8 {
        self.flag(15)
    }

    /// `triMode` — byte 10 do pacote inteiro (`:1403`).
    pub fn tri_mode(&self) -> u8 {
        self.tri_mode
    }

    /// `isModeChange` — byte 1 do pacote inteiro (`:1404`).
    pub fn mode_change(&self) -> u8 {
        self.mode_change
    }
}

/// Resposta crua de 63 bytes, do jeito que o transporte entrega.
pub fn response_from_bytes(bytes: &[u8]) -> Result<&[u8], Error> {
    if bytes.len() < PACKET_LEN {
        return Err(Error::BufferTooShort {
            need: PACKET_LEN,
            got: bytes.len(),
        });
    }
    Ok(&bytes[..PACKET_LEN])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requisicao_de_init_product_e_so_o_opcode() {
        let p = init_product_request();
        assert_eq!(p.as_slice()[0], 0x0D);
        assert!(p.as_slice()[1..].iter().all(|&b| b == 0));
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn requisicao_de_init_support_e_so_o_opcode() {
        let p = init_support_request();
        assert_eq!(p.as_slice()[0], 0x01);
        assert!(p.as_slice()[1..].iter().all(|&b| b == 0));
    }

    #[test]
    fn produto_decodifica_csv_e_normaliza_a_versao() {
        // "RLW,HE60,1,x,y,V1_1_6" — o campo 5 é "V1_1_6" e vira "1.1.6".
        let text = b"RLW,HE60,1,x,y,V1_1_6";
        let mut buf = [0u8; PACKET_LEN];
        buf[PRODUCT_STATUS_INDEX] = 0;
        buf[PRODUCT_LEN_INDEX] = text.len() as u8;
        buf[HEADER_LEN..HEADER_LEN + text.len()].copy_from_slice(text);
        let info = ProductInfo::decode(&buf).unwrap();
        assert_eq!(info.raw, "RLW,HE60,1,x,y,V1_1_6");
        assert_eq!(info.infos.len(), 6);
        assert_eq!(info.firmware_version(), Some("1.1.6"));
    }

    #[test]
    fn produto_recusa_status_diferente_de_zero() {
        let mut buf = [0u8; PACKET_LEN];
        buf[PRODUCT_STATUS_INDEX] = 0x05;
        assert_eq!(ProductInfo::decode(&buf), Err(Error::DeviceStatus(5)));
    }

    #[test]
    fn produto_sem_campo_5_devolve_a_string_crua() {
        let text = b"a,b";
        let mut buf = [0u8; PACKET_LEN];
        buf[PRODUCT_LEN_INDEX] = text.len() as u8;
        buf[HEADER_LEN..HEADER_LEN + text.len()].copy_from_slice(text);
        let info = ProductInfo::decode(&buf).unwrap();
        assert_eq!(info.infos, vec!["a".to_string(), "b".to_string()]);
        assert!(info.firmware_version().is_none());
    }

    #[test]
    fn support_mapeia_os_bytes_do_sdk() {
        let mut buf = [0u8; PACKET_LEN];
        buf[1] = 3; // isModeChange
        buf[10] = 7; // triMode
        buf[HEADER_LEN] = 1; // lockKeyEnable
        buf[HEADER_LEN + 9] = 1; // isSocd
        buf[HEADER_LEN + 10] = 1; // isSupportSuperPerformance
        buf[HEADER_LEN + 11] = 1; // isSuperPerformanceMode
        buf[HEADER_LEN + 12] = 0b1010_0101; // 6-key, music, moreSwitch, customLight
        buf[HEADER_LEN + 13] = 0b0010_0011; // anyKeyCal, lightPos, highPrecision
        buf[HEADER_LEN + 14] = 1; // calibrated
        buf[HEADER_LEN + 15] = 0b0000_1010; // performanceValue=10, lockAltTab, lockShiftTab
        buf[HEADER_LEN + 16] = 1; // music rhythm on
        buf[HEADER_LEN + 17] = 1; // 6-key mode

        let s = SupportMap::decode(&buf).unwrap();
        assert!(s.lock_key_enable());
        assert!(s.is_socd());
        assert!(s.supports_super_performance());
        assert!(s.super_performance_mode());
        assert!(s.all_and_6_key_switch());
        assert!(!s.report_key_settings());
        assert!(s.music_rhythm());
        assert!(!s.dead_band());
        assert!(!s.poll_rate());
        assert!(s.more_switch());
        assert!(!s.dks_mouse());
        assert!(s.custom_light());
        assert!(s.any_key_calibration());
        assert!(!s.rkrt());
        assert!(!s.rs());
        assert!(!s.game_pad());
        assert!(s.light_position_switch());
        assert!(s.high_precision());
        assert!(s.calibrated());
        assert!(s.lock_alt_tab());
        assert!(!s.lock_alt_f4());
        assert!(s.lock_shift_tab());
        assert!(!s.lock_win());
        assert!(s.music_rhythm_on());
        assert!(s.six_key_mode());
        assert_eq!(s.performance_value(), 0b0000_1010);
        assert_eq!(s.tri_mode(), 7);
        assert_eq!(s.mode_change(), 3);
    }

    #[test]
    fn support_curto_e_recusado() {
        let buf = [0u8; HEADER_LEN + SUPPORT_FLAGS_LEN - 1];
        assert!(matches!(
            SupportMap::decode(&buf),
            Err(Error::BufferTooShort { .. })
        ));
    }
}
