//! A tabela de 12 teclas: 4 bytes por tecla, começando em 96.
//!
//! `nex-button-v1` lê e grava 4 bytes por tecla (`QA.KeyFunctionBase + t * 4`
//! — `re/vendor/bundle.pretty.js:79171`, `:79183`), com o formato
//! `[tipo, parâmetro alto, parâmetro baixo, checksum]`, e o checksum é
//! `function yj(e, t, n) { return 85 - e - t - n & 255 }` (`:77103`).
//!
//! A tecla desligada é literalmente `[0, 0, 0, 85]` no código do vendor — é o
//! `defaultKeymap` de reserva (`Array.from({length: 12}, () => [0, 0, 0, 85])`,
//! `:79781`) e o valor de `resetButton` (`:79214`).

use crate::error::Error;
use crate::frame::struct_crc;
use crate::regs;

/// Tipo de função de uma tecla (`ej`, `re/vendor/bundle.pretty.js:76693`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// 0 — desligada.
    Disable = 0,
    /// 1 — tecla do mouse.
    MouseKey = 1,
    /// 2 — troca de DPI.
    DpiSwitch = 2,
    /// 3 — rolagem horizontal.
    LeftRightRoll = 3,
    /// 4 — fire key.
    FireKey = 4,
    /// 5 — atalho.
    ShortcutKey = 5,
    /// 6 — macro.
    Macro = 6,
    /// 7 — troca de report rate.
    ReportRateSwitch = 7,
    /// 8 — chave de luz.
    LightSwitch = 8,
    /// 9 — troca de perfil.
    ProfileSwitch = 9,
    /// 10 — trava de DPI.
    DpiLock = 10,
    /// 11 — rolagem vertical.
    UpDownRoll = 11,
}

impl Kind {
    /// Byte do registrador.
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// Byte → tipo, se conhecido.
    pub fn from_u8(byte: u8) -> Option<Kind> {
        Some(match byte {
            0 => Kind::Disable,
            1 => Kind::MouseKey,
            2 => Kind::DpiSwitch,
            3 => Kind::LeftRightRoll,
            4 => Kind::FireKey,
            5 => Kind::ShortcutKey,
            6 => Kind::Macro,
            7 => Kind::ReportRateSwitch,
            8 => Kind::LightSwitch,
            9 => Kind::ProfileSwitch,
            10 => Kind::DpiLock,
            11 => Kind::UpDownRoll,
            _ => return None,
        })
    }
}

/// Registro de uma tecla, com o checksum calculado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Button {
    /// Tipo da função.
    pub kind: u8,
    /// Parâmetro alto (para `Macro` é o id; para `MouseKey` é o bit do botão).
    pub param_hi: u8,
    /// Parâmetro baixo (para `Macro` é a contagem de loop; para `FireKey` é a
    /// repetição).
    pub param_lo: u8,
}

impl Button {
    /// Tecla desligada, literal do vendor: `[0, 0, 0, 85]`.
    pub const DISABLED: Button = Button {
        kind: 0,
        param_hi: 0,
        param_lo: 0,
    };

    /// Botão de macro (`n === 6` → `{macroId: r, loopCount: i}` — `:79252`).
    pub fn macro_slot(id: u8, loop_count: u8) -> Button {
        Button {
            kind: Kind::Macro.as_u8(),
            param_hi: id,
            param_lo: loop_count,
        }
    }

    /// Botão de fire key (`n === 4` → `{delayMs: r, repeat: i}` — `:79252`).
    pub fn fire_key(delay_ms: u8, repeat: u8) -> Button {
        Button {
            kind: Kind::FireKey.as_u8(),
            param_hi: delay_ms,
            param_lo: repeat,
        }
    }

    /// Os 4 bytes, com `crc = 85 - tipo - alto - baixo`.
    pub fn encode(&self) -> [u8; 4] {
        let head = [self.kind, self.param_hi, self.param_lo];
        [self.kind, self.param_hi, self.param_lo, struct_crc(&head)]
    }

    /// Lê os 4 bytes do registrador conferindo o checksum. O vendor recalcula o
    /// checksum na escrita e ignora o que veio (`s !== o && … 使用重算值`,
    /// `:79200`), mas na leitura nunca confere — aqui conferimos.
    pub fn decode(bytes: &[u8]) -> Result<Button, Error> {
        if bytes.len() < 4 {
            return Err(Error::ShortResponse {
                got: bytes.len(),
                need: 4,
            });
        }
        let expected = struct_crc(&bytes[0..3]);
        if bytes[3] != expected {
            return Err(Error::Checksum {
                expected,
                found: bytes[3],
            });
        }
        Ok(Button {
            kind: bytes[0],
            param_hi: bytes[1],
            param_lo: bytes[2],
        })
    }

    /// `true` quando os três bytes de função são zero (o vendor chama isso de
    /// `isDisabled` — `:79259`).
    pub fn is_disabled(&self) -> bool {
        self.kind == 0 && self.param_hi == 0 && self.param_lo == 0
    }

    /// Offset do registro desta tecla.
    pub fn offset(index: u8) -> Result<u16, Error> {
        if index >= regs::BUTTONS {
            return Err(Error::ButtonOutOfRange(index));
        }
        Ok(regs::button_offset(index))
    }
}
