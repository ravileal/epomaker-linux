//! Bloco de atalho de 32 bytes: o que um botão do Nex guarda quando a ação é
//! combinação de teclas.
//!
//! O botão em si só tem quatro bytes e o tipo 5 (`Kind::ShortcutKey`) aponta
//! para este bloco, gravado em `$A.ShortcutBase + keyNo * 32`
//! (`re/vendor/bundle.pretty.js:79272`, `:79425`).
//!
//! ## Layout
//!
//! `$j` (`:78938-78953`) monta e `eM` (`:78954-78982`) lê:
//!
//! ```text
//! byte 0        quantidade de eventos (1..=10; 30 bytes / 3)
//! byte 1+3i     tipo (0..=3) | 0x80 (down) | 0x40 (up)
//! byte 2+3i     valor, 8 bits baixos
//! byte 3+3i     valor, 8 bits altos
//! último byte   85 - (quantidade + soma de todos os bytes dos eventos)
//! ```
//!
//! O tipo é o de `Yj` (`:78928-78932`): 0 modificador, 1 teclado, 2 consumer,
//! 3 sistema. O checksum é `85 - i` em `u8`, com `i` começando na contagem
//! (`:78945-78952`), o mesmo `85 - soma` do resto da família.
//!
//! ## A ordem dos eventos de uma combinação
//!
//! `setCombinationBinding` (`:79392-79410`) manda, nesta ordem: modificador
//! down (se houver), cada tecla down, cada tecla up na ordem inversa,
//! modificador up. Mais de três entradas no total é recusado pela UI; o bloco
//! em si cabe 10 eventos (5 teclas com down e up, sem modificador).
//!
//! A máscara do modificador é `tM` (`:78984-78993`): lctrl 1, lshift 2, lalt 4,
//! lwin 8, rctrl 16, rshift 32, ralt 64, rwin 128.

use crate::error::Error;

/// Tamanho do bloco (`ShortcutBase + keyNo * 32`).
pub const BLOCK_LEN: usize = 32;

/// Bytes por evento.
pub const EVENT_LEN: usize = 3;

/// Eventos máximos: `Math.floor(30 / 3)` — `re/vendor/bundle.pretty.js:78939`.
pub const MAX_EVENTS: usize = 10;

/// Bit de "pressionou" (`Zj = 128` — `:78929`).
pub const PHASE_DOWN: u8 = 0x80;

/// Bit de "soltou" (`Qj = 64` — `:78930`).
pub const PHASE_UP: u8 = 0x40;

/// Máscara do tipo (`& 63` — `:78945`).
pub const KIND_MASK: u8 = 0x3F;

/// Tipos de evento (`Yj`, `:78928-78932`).
pub mod kind {
    /// 0 — modificador, valor é a máscara de `tM`.
    pub const MODIFIER: u8 = 0;
    /// 1 — tecla de teclado, valor é o código HID.
    pub const KEYBOARD: u8 = 1;
    /// 2 — consumer (mídia).
    pub const CONSUMER: u8 = 2;
    /// 3 — system.
    pub const SYSTEM: u8 = 3;
}

/// Máscaras de modificador (`tM`, `re/vendor/bundle.pretty.js:78984-78993`).
pub mod modifier {
    /// Left Ctrl.
    pub const LCTRL: u8 = 1;
    /// Left Shift.
    pub const LSHIFT: u8 = 2;
    /// Left Alt.
    pub const LALT: u8 = 4;
    /// Left GUI.
    pub const LWIN: u8 = 8;
    /// Right Ctrl.
    pub const RCTRL: u8 = 16;
    /// Right Shift.
    pub const RSHIFT: u8 = 32;
    /// Right Alt.
    pub const RALT: u8 = 64;
    /// Right GUI.
    pub const RWIN: u8 = 128;
}

/// Um evento do bloco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// Tipo (`kind::*`).
    pub kind: u8,
    /// `true` = down (`0x80`), `false` = up (`0x40`).
    pub down: bool,
    /// Valor de 16 bits: código HID, máscara de modificador ou código consumer.
    pub value: u16,
}

impl Event {
    /// Evento de pressionar.
    pub fn down(kind: u8, value: u16) -> Event {
        Event {
            kind,
            down: true,
            value,
        }
    }

    /// Evento de soltar.
    pub fn up(kind: u8, value: u16) -> Event {
        Event {
            kind,
            down: false,
            value,
        }
    }

    fn type_byte(&self) -> u8 {
        (self.kind & KIND_MASK) | if self.down { PHASE_DOWN } else { PHASE_UP }
    }
}

/// `$j`: eventos → 32 bytes.
pub fn encode_block(events: &[Event]) -> Result<[u8; BLOCK_LEN], Error> {
    if events.is_empty() || events.len() > MAX_EVENTS {
        return Err(Error::Level {
            field: "shortcut events",
            value: events.len() as u8,
            min: 1,
            max: MAX_EVENTS as u8,
        });
    }
    let mut out = [0u8; BLOCK_LEN];
    out[0] = events.len() as u8;
    let mut sum = events.len() as u8;
    let mut at = 1;
    for event in events {
        let type_byte = event.type_byte();
        let lo = event.value as u8;
        let hi = (event.value >> 8) as u8;
        out[at] = type_byte;
        out[at + 1] = lo;
        out[at + 2] = hi;
        sum = sum
            .wrapping_add(type_byte)
            .wrapping_add(lo)
            .wrapping_add(hi);
        at += EVENT_LEN;
    }
    out[at] = 85u8.wrapping_sub(sum);
    Ok(out)
}

/// `eM`: 32 bytes → eventos, com o checksum conferido.
pub fn decode_block(bytes: &[u8; BLOCK_LEN]) -> Result<Vec<Event>, Error> {
    let count = bytes[0];
    if count == 0 || count as usize > MAX_EVENTS {
        return Err(Error::Level {
            field: "shortcut events",
            value: count,
            min: 1,
            max: MAX_EVENTS as u8,
        });
    }
    let mut sum = count;
    let mut events = Vec::with_capacity(count as usize);
    let mut at = 1;
    for _ in 0..count {
        let type_byte = bytes[at];
        let lo = bytes[at + 1];
        let hi = bytes[at + 2];
        sum = sum
            .wrapping_add(type_byte)
            .wrapping_add(lo)
            .wrapping_add(hi);
        events.push(Event {
            kind: type_byte & KIND_MASK,
            down: type_byte & PHASE_DOWN != 0,
            value: u16::from_le_bytes([lo, hi]),
        });
        at += EVENT_LEN;
    }
    let expected = 85u8.wrapping_sub(sum);
    if bytes[at] != expected {
        return Err(Error::Checksum {
            expected,
            found: bytes[at],
        });
    }
    Ok(events)
}

/// Bloco de uma combinação, na ordem exata do vendor
/// (`setCombinationBinding`, `:79315-79330`).
///
/// `keys` são pares `(tipo, código)`; `modifier_mask` é a soma das máscaras de
/// [`modifier`]. Zero = sem modificador.
pub fn combination(keys: &[(u8, u16)], modifier_mask: u8) -> Result<[u8; BLOCK_LEN], Error> {
    if keys.is_empty() && modifier_mask == 0 {
        return Err(Error::Level {
            field: "shortcut events",
            value: 0,
            min: 1,
            max: MAX_EVENTS as u8,
        });
    }
    let mut events = Vec::with_capacity(keys.len() * 2 + 2);
    if modifier_mask != 0 {
        events.push(Event::down(kind::MODIFIER, u16::from(modifier_mask)));
    }
    for (kind, code) in keys {
        events.push(Event::down(*kind, *code));
    }
    for (kind, code) in keys.iter().rev() {
        events.push(Event::up(*kind, *code));
    }
    if modifier_mask != 0 {
        events.push(Event::up(kind::MODIFIER, u16::from(modifier_mask)));
    }
    encode_block(&events)
}
