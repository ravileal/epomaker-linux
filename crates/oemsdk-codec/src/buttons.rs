//! A tabela de 12 teclas: 4 bytes por tecla, começando em 96.
//!
//! `nex-button-v1` lê e grava 4 bytes por tecla (`QA.KeyFunctionBase + t * 4`
//! — `re/vendor/bundle.pretty.js:79171`, `:79183`), com o formato
//! `[tipo, parâmetro alto, parâmetro baixo, checksum]`, e o checksum é
//! `function yj(e, t, n) { return 85 - e - t - n & 255 }` (`:77103`).
//!
//! A tecla desligada é literalmente `[0, 0, 0, 85]` no código do vendor — é o
//! `defaultKeymap` de reserva (`Array.from({length: 12}, () => [0, 0, 0, 85])`,
//! `:79783`) e o valor de `resetButton` (`:79214`, com o fallback `[0, 0, 0, 85]` em `:79217`).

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

    /// Botão de fire key: tipo 4, `param_hi = intervalMs`, `param_lo = clicks`
    /// (`bj`, `:77120-77121`: intervalo saturado em **10..=255** e repetições
    /// em 0..=3 — não 1..=255).
    pub fn fire_key(delay_ms: u8, repeat: u8) -> Button {
        Button {
            kind: Kind::FireKey.as_u8(),
            param_hi: delay_ms,
            param_lo: repeat,
        }
    }

    /// Botão de atalho: tipo 5 e **os dois parâmetros zero**.
    ///
    /// `bj` não põe o índice no botão — `shortcutKey` só grava
    /// `n = ej.ShortcutKey, r = 0, i = 0` e avisa em console se
    /// `shortcutIndex !== keyNo` (`:77122-77124`). O bloco mora em
    /// `$A.ShortcutBase + keyNo * 32` (`:79425`), por isso o índice é o próprio
    /// número da tecla: ver [`crate::shortcut`].
    pub fn shortcut() -> Button {
        Button {
            kind: Kind::ShortcutKey.as_u8(),
            param_hi: 0,
            param_lo: 0,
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

/// O que o vendor decodifica de um botão, e só isso.
///
/// `buildButtonState` (`re/vendor/bundle.pretty.js:79236-79266`) só dá `action`
/// para três casos: todos os três bytes zero (`disabled`), tipo 4
/// (`fireKey`, com `delayMs = byte[1]` e `repeat = byte[2]`) e tipo 6
/// (`macro`, com `macroId = byte[1]` e `loopCount = byte[2]`). Tipo 5 é atalho
/// e o conteúdo mora no bloco de 32 bytes em `$A.ShortcutBase` (`:79264`), não
/// nos 4 bytes; qualquer outro tipo o vendor devolve sem ação — aqui vira
/// [`Action::Raw`], com os bytes, nunca um significado inventado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// `[0, 0, 0]` — tecla desligada (`isDisabled`, `:79250`).
    Disabled,
    /// Tipo 4: fire key.
    FireKey {
        /// Intervalo em ms (`delayMs`).
        delay_ms: u8,
        /// Repetições (`repeat`).
        repeat: u8,
    },
    /// Tipo 6: macro do slot `id`, com contagem de loop.
    Macro {
        /// Id da macro (`macroId`).
        id: u8,
        /// Repetições (`loopCount`).
        loop_count: u8,
    },
    /// Tipo 5: atalho, cujo conteúdo está no bloco de 32 bytes — fora dos 4
    /// bytes do botão (`loadAllShortcuts`, `$A.ShortcutBase`, `:79264-79272`).
    Shortcut,
    /// Tipo que o vendor não decodifica: os três bytes, sem semântica.
    Raw {
        /// Byte de tipo.
        kind: u8,
        /// Byte 1.
        param_hi: u8,
        /// Byte 2.
        param_lo: u8,
    },
}

impl Action {
    /// Ação a partir dos três bytes de função (sem o checksum).
    pub fn decode(bytes: &[u8]) -> Result<Action, Error> {
        if bytes.len() < 3 {
            return Err(Error::ShortResponse {
                got: bytes.len(),
                need: 3,
            });
        }
        let (kind, hi, lo) = (bytes[0], bytes[1], bytes[2]);
        Ok(match kind {
            0 if hi == 0 && lo == 0 => Action::Disabled,
            k if k == Kind::FireKey as u8 => Action::FireKey {
                delay_ms: hi,
                repeat: lo,
            },
            k if k == Kind::Macro as u8 => Action::Macro {
                id: hi,
                loop_count: lo,
            },
            k if k == Kind::ShortcutKey as u8 => Action::Shortcut,
            other => Action::Raw {
                kind: other,
                param_hi: hi,
                param_lo: lo,
            },
        })
    }

    /// Ação de um [`Button`] já lido do registrador.
    pub fn of(button: &Button) -> Action {
        Action::decode(&[button.kind, button.param_hi, button.param_lo]).unwrap_or(Action::Raw {
            kind: button.kind,
            param_hi: button.param_hi,
            param_lo: button.param_lo,
        })
    }
}

/// "Reset All Keys" / "Reset Key" como o vendor os faz: **não** há comando de
/// reset de botões.
///
/// `resetButton` reescreve o padrão daquela tecla (`:79214`, com o fallback `[0, 0, 0, 85]` em `:79217`) e `resetAllButtons`
/// percorre as 12 chamando isso (`:79354-79375`); o `write_page` de cada uma é
/// o que o transporte faz. [`reset_plan`] devolve `(offset, 4 bytes)` para cada
/// tecla, pronto para `write_page(offset, bytes)`.
pub fn reset_plan(defaults: &[Button; regs::BUTTONS as usize]) -> Vec<(u16, [u8; 4])> {
    defaults
        .iter()
        .enumerate()
        .map(|(i, button)| {
            let offset = regs::button_offset(i as u8);
            (offset, button.encode())
        })
        .collect()
}
