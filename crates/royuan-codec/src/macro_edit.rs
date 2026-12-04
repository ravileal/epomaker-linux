//! Macros as data: an ordered list of key presses, releases and delays that a
//! human can read, edit and write back into a 256-byte macro slot.
//!
//! This is the editable model. [`crate::macro_blob`] owns the raw *slot* and
//! its page packets; this module owns the *meaning* of those bytes, a text
//! format that round-trips that meaning, and block-level edits over the
//! 50-slot × 256-byte (12 800-byte) block that refuse to overflow a slot
//! instead of truncating silently.
//!
//! ## Slot layout (256 bytes)
//!
//! The vendor builds a slot in `convertActionsToRawData`
//! (`re/vendor/bundle.pretty.js:42174-42197`, reached from `saveMacro` at
//! 42300) and reads it back in `parseMacroActions` (`42060-42077`):
//!
//! | offset | size | field |
//! |---|---|---|
//! | 0..2 | u16 LE | repeat count — `n.push(t & 255), n.push(t >> 8 & 255)`, `42179` |
//! | 2.. | events | one record per key press/release, each carrying the delay that *follows* it |
//! | end | 2 | `00 00` terminator — `return n.push(0), n.push(0), n`, `42196` |
//! | rest | — | zero padding: `buildSetMacroBatchCommand` demands exactly 256 bytes, `42203` |
//!
//! One record (`42180-42194`):
//!
//! * byte 0 — HID usage from `keyCodeToCode` (`42244`); `0xF9` is a mouse move
//!   (`rx.COORDINATE_MOTION`, `42185`).
//! * byte 1 — press flag in bit 7, delay in bits 0..6:
//!   `a = r.attribute === tr.KEY_DOWN ? ix.KEY_DOWN_MASK : ix.KEY_UP_MASK`
//!   (`42183`), `let e = a | i & 127` (`42192`).
//! * if the delay is 0 or above 127 the seven low bits are zero and the delay
//!   follows as u16 LE (`else if (i > 127)`, `42188-42190`).
//!
//! A record carries one flag byte and no modifier byte: the board encodes a
//! held modifier as an ordinary HID usage `0xE0`..`0xE7`
//! (`re/analysis/he65v2/web/_src/PROTOCOL.md:486`, "Usages `0xE0..0xE7` set
//! modifier bits, not letter keys").
//! [`MacroEvent::Key::mods`] is the mask over those bits.
//! [`Macro::encode`] expands the mask into the modifier records the board
//! itself stores, in the order a keyboard reports them (modifiers go down
//! before the key and come up after it). [`Macro::decode`] leaves those
//! presses as separate key events, because the wire cannot distinguish them.
//! A macro with `mods == 0` therefore round-trips byte for byte.
//!
//! ## Block layout
//!
//! 50 slots × 256 bytes, slot `n` at `n * 256`
//! (`re/analysis/he65v2/web/_src/PROTOCOL.md:534`, "50 slots × 256 bytes") —
//! 12 800 bytes. Read with `GET_MACRO 0x8B [slot, page]`, four 64-byte pages per
//! slot (`PROTOCOL.md:560`).
//!
//! ## Write cadence
//!
//! One report per page, 10 ms before the first, 100 ms after each, no reply
//! expected (`saveMacro`, `42302-42304`: `sendCommand(c, !1, 0)` then
//! `await new Promise(e => setTimeout(e, 100))`).
//!
//! The gen2 page header is `[key, perfil, 0xFF, página, son, 0, 0]`: profile at
//! byte 1, `0xFF` at byte 2, page at byte 3, payload length at byte 4,
//! checksum at byte 7, then 56 payload bytes. yc500 keeps
//! `[key, slot, page, len, last, 0, 0]` (`42199`; `macro_blob.rs:196-207`).

use crate::frame::{checksum_bit7, Report, REPORT_LEN};
use crate::opcodes::Family;

/// Macro slots on a board (`re/analysis/he65v2/web/_src/PROTOCOL.md:534`).
pub const MACRO_SLOTS: usize = 50;
/// Bytes in one macro slot.
pub const SLOT_BYTES: usize = 256;
/// Bytes in the whole block: [`MACRO_SLOTS`] × [`SLOT_BYTES`].
pub const BLOCK_BYTES: usize = MACRO_SLOTS * SLOT_BYTES;
/// Slot header: the u16 LE repeat count.
pub const HEADER_BYTES: usize = 2;
/// An event record whose delay fits in the flag byte.
pub const EVENT_SHORT_BYTES: usize = 2;
/// An event record that carries its delay as u16 LE.
pub const EVENT_LONG_BYTES: usize = 4;
/// The `00 00` terminator.
pub const TERMINATOR_BYTES: usize = 2;
/// Most events a slot can hold: every record in the long form,
/// `(256 - 2) / 4 = 63`.
pub const MAX_EVENTS: usize = (SLOT_BYTES - HEADER_BYTES) / EVENT_LONG_BYTES;
/// Longest macro name the vendor's scheme dialog accepts ("方案名称最多20个字符",
/// `dist/js/681ec3d3.js:2`, `T.length>20`).
pub const MAX_NAME_CHARS: usize = 20;
/// Payload bytes per write page (`pageSize: 56`, `42218`).
pub const PAGE_PAYLOAD: usize = 56;
/// Pages per slot (`totalPages: 5`, `42219`).
pub const PAGES: usize = 5;
/// Settle time before the first page of a write, milliseconds.
pub const WRITE_LEAD_MS: u64 = 10;
/// Gap after every page of a write, milliseconds (`42304`).
pub const WRITE_GAP_MS: u64 = 100;

/// Mouse-move record; preserved but not modelled as an event.
pub const COORDINATE_MOTION: u8 = 0xF9;
/// Press flag in an event's flag byte (`ix.KEY_DOWN_MASK`).
pub const KEY_DOWN_MASK: u8 = 0x80;
/// First HID modifier usage: bit `n` of a mask is usage `0xE0 + n`.
pub const MODIFIER_USAGE_FIRST: u8 = 0xE0;

/// Left Ctrl (`usage 0xE0`).
pub const MOD_LCTRL: u8 = 0x01;
/// Left Shift (`usage 0xE1`).
pub const MOD_LSHIFT: u8 = 0x02;
/// Left Alt (`usage 0xE2`).
pub const MOD_LALT: u8 = 0x04;
/// Left GUI (`usage 0xE3`).
pub const MOD_LGUI: u8 = 0x08;
/// Right Ctrl (`usage 0xE4`).
pub const MOD_RCTRL: u8 = 0x10;
/// Right Shift (`usage 0xE5`).
pub const MOD_RSHIFT: u8 = 0x20;
/// Right Alt (`usage 0xE6`).
pub const MOD_RALT: u8 = 0x40;
/// Right GUI (`usage 0xE7`).
pub const MOD_RGUI: u8 = 0x80;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A typed failure from a block-level edit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MacroError {
    #[error(
        "macro slot {index} is out of range: a block holds {limit} slots, that is {over} past the last"
    )]
    Slot {
        index: usize,
        limit: usize,
        over: usize,
    },

    #[error("macro needs {needed} bytes, a slot holds {limit}: {over} too many")]
    TooLarge {
        needed: usize,
        limit: usize,
        over: usize,
    },

    #[error("event {index} is a delay with no key before it to attach to")]
    DanglingDelay { index: usize },

    #[error("slot {slot} offset {offset}: mouse-move record 0x{usage:02X} is not modelled")]
    UnmodelledEvent {
        slot: usize,
        offset: usize,
        usage: u8,
    },

    #[error("slot {slot} is truncated at offset {offset}")]
    Truncated { slot: usize, offset: usize },

    #[error("block is {len} bytes, a block is exactly {BLOCK_BYTES}")]
    BlockLength { len: usize },

    #[error("slot {slot} is empty")]
    Empty { slot: usize },

    #[error(transparent)]
    Text(#[from] TextError),
}

/// Why a text document did not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextErrorKind {
    /// A literal (`macro(`, `)`, `:`, `=`) was not where the grammar wants it.
    UnexpectedToken,
    /// A key name or hex usage the crate does not know.
    UnknownKey,
    /// A number that is not one, or does not fit its field.
    BadNumber,
    /// A quoted name with no closing quote.
    UnterminatedQuote,
    /// Input left over after a complete macro.
    TrailingInput,
    /// A `macro(` index outside the block.
    SlotOutOfRange,
    /// A `mods=` list with a name that is not a modifier.
    UnknownModifier,
    /// A `name=` longer than [`MAX_NAME_CHARS`].
    NameTooLong,
}

/// A malformed macro line: the offending token, and where it sits.
///
/// [`TextError::column`] is a 1-based byte offset inside its line, so it points
/// at the first character of [`TextError::token`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}, column {column}: {reason} (at `{token}`)")]
pub struct TextError {
    /// 1-based line number in the parsed document.
    pub line: usize,
    /// 1-based byte column of the offending token.
    pub column: usize,
    /// The offending text, verbatim (empty at end of input).
    pub token: String,
    /// What the parser wanted instead.
    pub reason: &'static str,
    /// Machine-matchable category.
    pub kind: TextErrorKind,
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// One step of a macro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroEvent {
    /// A key press or release.
    Key {
        /// HID usage: `0x04`..=`0xEF` for keys, `0xE0`..=`0xE7` for modifiers.
        usage: u8,
        /// Mask of held modifier bits ([`MOD_LCTRL`] .. [`MOD_RGUI`]).
        mods: u8,
        /// `true` for a press (`KEY_DOWN_MASK`, `42183`).
        down: bool,
        /// Delay that follows this event, milliseconds — the record's delay field.
        delay_ms: u16,
    },
    /// Waiting time, folded into the delay field of the key before it.
    Delay { ms: u16 },
}

impl MacroEvent {
    /// A press with no modifiers and no trailing delay.
    pub fn press(usage: u8) -> Self {
        MacroEvent::Key {
            usage,
            mods: 0,
            down: true,
            delay_ms: 0,
        }
    }

    /// A release with no modifiers and no trailing delay.
    pub fn release(usage: u8) -> Self {
        MacroEvent::Key {
            usage,
            mods: 0,
            down: false,
            delay_ms: 0,
        }
    }

    /// A delay, in milliseconds.
    pub fn delay(ms: u16) -> Self {
        MacroEvent::Delay { ms }
    }

    /// The usage of a key event.
    pub fn usage(&self) -> Option<u8> {
        match *self {
            MacroEvent::Key { usage, .. } => Some(usage),
            MacroEvent::Delay { .. } => None,
        }
    }

    fn is_key(&self) -> bool {
        matches!(self, MacroEvent::Key { .. })
    }
}

// ---------------------------------------------------------------------------
// The macro
// ---------------------------------------------------------------------------

/// A macro: a name for humans, a repeat count, an ordered event list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Macro {
    /// Display name. Not stored on the wire: the vendor synthesises `Macro N`
    /// on read (`hid-manager.pretty.js:2651`, `bundle.pretty.js:42383`).
    pub name: String,
    /// Repeat count, slot offset 0 (`42179`).
    pub repeat: u16,
    /// Steps in order.
    pub events: Vec<MacroEvent>,
}

/// One record as it will land in the slot.
#[derive(Clone, Copy, Debug)]
struct Record {
    usage: u8,
    down: bool,
    delay: u16,
}

impl Record {
    fn size(&self) -> usize {
        if self.delay == 0 || self.delay > 127 {
            EVENT_LONG_BYTES
        } else {
            EVENT_SHORT_BYTES
        }
    }
}

impl Macro {
    /// A macro with no events.
    pub fn new(name: impl Into<String>, repeat: u16) -> Self {
        Self {
            name: name.into(),
            repeat,
            events: Vec::new(),
        }
    }

    /// True when the macro has no key to play.
    pub fn is_empty(&self) -> bool {
        !self.events.iter().any(MacroEvent::is_key)
    }

    /// Key records the macro expands to, modifier prefixes included.
    pub fn record_count(&self) -> usize {
        self.expand().map(|records| records.len()).unwrap_or(0)
    }

    /// Wire size in bytes, terminator included.
    pub fn wire_len(&self) -> Result<usize, MacroError> {
        Ok(HEADER_BYTES
            + self.expand()?.iter().map(Record::size).sum::<usize>()
            + TERMINATOR_BYTES)
    }

    /// Expand events into records, attaching each delay to the key it follows.
    fn expand(&self) -> Result<Vec<Record>, MacroError> {
        let mut records: Vec<Record> = Vec::new();
        // Record a delay belongs to: the last non-modifier key.
        let mut last_key: Option<usize> = None;
        for (index, event) in self.events.iter().enumerate() {
            match *event {
                MacroEvent::Key {
                    usage,
                    mods,
                    down,
                    delay_ms,
                } => {
                    if mods != 0 {
                        let mut bits = mods;
                        let mut held = Vec::new();
                        while bits != 0 {
                            let bit = bits.trailing_zeros() as u8;
                            bits &= !(1u8 << bit);
                            held.push(MODIFIER_USAGE_FIRST + bit);
                        }
                        if down {
                            // Modifiers first, then the key itself.
                            for modifier in held {
                                records.push(Record {
                                    usage: modifier,
                                    down: true,
                                    delay: 0,
                                });
                            }
                            records.push(Record {
                                usage,
                                down,
                                delay: delay_ms,
                            });
                            last_key = Some(records.len() - 1);
                        } else {
                            // The key comes up, then the modifiers.
                            records.push(Record {
                                usage,
                                down: false,
                                delay: delay_ms,
                            });
                            last_key = Some(records.len() - 1);
                            for modifier in held {
                                records.push(Record {
                                    usage: modifier,
                                    down: false,
                                    delay: 0,
                                });
                            }
                        }
                        continue;
                    }
                    records.push(Record {
                        usage,
                        down,
                        delay: delay_ms,
                    });
                    last_key = Some(records.len() - 1);
                }
                MacroEvent::Delay { ms } => match last_key {
                    Some(at) => {
                        records[at].delay = records[at].delay.saturating_add(ms);
                    }
                    None => return Err(MacroError::DanglingDelay { index }),
                },
            }
        }
        Ok(records)
    }

    /// Serialise to a slot blob: header, records, `00 00`. Unpadded, and it
    /// refuses to exceed [`SLOT_BYTES`] rather than truncate.
    pub fn encode(&self) -> Result<Vec<u8>, MacroError> {
        let records = self.expand()?;
        let needed =
            HEADER_BYTES + records.iter().map(Record::size).sum::<usize>() + TERMINATOR_BYTES;
        if needed > SLOT_BYTES {
            return Err(MacroError::TooLarge {
                needed,
                limit: SLOT_BYTES,
                over: needed - SLOT_BYTES,
            });
        }
        let mut out = Vec::with_capacity(needed);
        out.extend_from_slice(&self.repeat.to_le_bytes());
        for record in &records {
            out.push(record.usage);
            let flag = if record.down { KEY_DOWN_MASK } else { 0 };
            if record.delay == 0 || record.delay > 127 {
                out.push(flag);
                out.extend_from_slice(&record.delay.to_le_bytes());
            } else {
                out.push(flag | record.delay as u8);
            }
        }
        out.push(0);
        out.push(0);
        Ok(out)
    }

    /// Serialise and zero-pad to exactly [`SLOT_BYTES`].
    pub fn encode_slot(&self) -> Result<[u8; SLOT_BYTES], MacroError> {
        let blob = self.encode()?;
        let mut slot = [0u8; SLOT_BYTES];
        slot[..blob.len()].copy_from_slice(&blob);
        Ok(slot)
    }

    /// Parse a slot, or the used prefix of one, back into the model.
    ///
    /// `name` is kept as given: the wire has no names. Modifier prefixes come
    /// back as separate key events.
    pub fn decode(slot: &[u8], name: impl Into<String>) -> Result<Self, MacroError> {
        Self::decode_at(slot, name, 0)
    }

    fn decode_at(
        slot: &[u8],
        name: impl Into<String>,
        slot_index: usize,
    ) -> Result<Self, MacroError> {
        if slot.len() < HEADER_BYTES {
            return Err(MacroError::Truncated {
                slot: slot_index,
                offset: slot.len(),
            });
        }
        let repeat = u16::from_le_bytes([slot[0], slot[1]]);
        let mut events = Vec::new();
        let mut pos = HEADER_BYTES;
        while pos + 1 < slot.len() {
            let usage = slot[pos];
            let flags = slot[pos + 1];
            if usage == 0 && flags == 0 {
                break;
            }
            if usage == COORDINATE_MOTION {
                return Err(MacroError::UnmodelledEvent {
                    slot: slot_index,
                    offset: pos,
                    usage,
                });
            }
            let down = flags & KEY_DOWN_MASK != 0;
            let inline = flags & 0x7F;
            if inline != 0 {
                events.push(MacroEvent::Key {
                    usage,
                    mods: 0,
                    down,
                    delay_ms: inline as u16,
                });
                pos += EVENT_SHORT_BYTES;
                continue;
            }
            if pos + 3 >= slot.len() {
                return Err(MacroError::Truncated {
                    slot: slot_index,
                    offset: pos,
                });
            }
            events.push(MacroEvent::Key {
                usage,
                mods: 0,
                down,
                delay_ms: u16::from_le_bytes([slot[pos + 2], slot[pos + 3]]),
            });
            pos += EVENT_LONG_BYTES;
        }
        Ok(Self {
            name: name.into(),
            repeat,
            events,
        })
    }

    // -- text ---------------------------------------------------------------

    /// Render one macro as a single editable line.
    ///
    /// `macro(1) name="Combo" repeat=2: press(A) delay(50) press(B) release(B)`
    pub fn to_text(&self, index: usize) -> String {
        let mut out = format!("macro({}) name=\"{}\"", index, escape_name(&self.name));
        if self.repeat != 1 {
            out.push_str(&format!(" repeat={}", self.repeat));
        }
        out.push(':');
        if self.events.is_empty() {
            out.push_str(" empty");
        }
        for event in &self.events {
            out.push(' ');
            match *event {
                MacroEvent::Key {
                    usage,
                    mods,
                    down,
                    delay_ms,
                } => {
                    out.push_str(if down { "press(" } else { "release(" });
                    out.push_str(&key_name(usage));
                    if mods != 0 {
                        out.push_str(", mods=");
                        out.push_str(&mods_text(mods));
                    }
                    out.push(')');
                    if delay_ms != 0 {
                        out.push_str(&format!(" delay({delay_ms})"));
                    }
                }
                MacroEvent::Delay { ms } => out.push_str(&format!("delay({ms})")),
            }
        }
        out
    }

    /// Parse one macro line, returning the slot index it names.
    pub fn parse_text(line: &str) -> Result<(usize, Macro), TextError> {
        let mut parser = Parser::new(line, 1);
        parser.skip_space();
        if parser.done() {
            return Err(parser.error(1, "", "expected `macro(`", TextErrorKind::UnexpectedToken));
        }
        let (index, mac) = parser.macro_line()?;
        parser.skip_space();
        if !parser.done() {
            let (column, token) = parser.token_here();
            return Err(parser.error(
                column,
                &token,
                "expected end of line",
                TextErrorKind::TrailingInput,
            ));
        }
        Ok((index, mac))
    }
}

fn escape_name(name: &str) -> String {
    name.replace('\\', "\\\\").replace('"', "\\\"")
}

fn mods_text(mods: u8) -> String {
    const NAMES: [(u8, &str); 8] = [
        (MOD_LCTRL, "lctrl"),
        (MOD_LSHIFT, "lshift"),
        (MOD_LALT, "lalt"),
        (MOD_LGUI, "lgui"),
        (MOD_RCTRL, "rctrl"),
        (MOD_RSHIFT, "rshift"),
        (MOD_RALT, "ralt"),
        (MOD_RGUI, "rgui"),
    ];
    NAMES
        .iter()
        .filter(|(bit, _)| mods & bit != 0)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join("+")
}

// ---------------------------------------------------------------------------
// Key names
// ---------------------------------------------------------------------------

const NAMED_KEYS: &[(u8, &str)] = &[
    (0x28, "Enter"),
    (0x29, "Esc"),
    (0x2A, "Backspace"),
    (0x2B, "Tab"),
    (0x2C, "Space"),
    (0x2D, "Minus"),
    (0x2E, "Equal"),
    (0x2F, "LeftBracket"),
    (0x30, "RightBracket"),
    (0x31, "Backslash"),
    (0x33, "Semicolon"),
    (0x34, "Quote"),
    (0x35, "Grave"),
    (0x36, "Comma"),
    (0x37, "Period"),
    (0x38, "Slash"),
    (0x39, "CapsLock"),
    (0x46, "PrintScreen"),
    (0x48, "Pause"),
    (0x49, "Insert"),
    (0x4A, "Home"),
    (0x4B, "PageUp"),
    (0x4C, "Delete"),
    (0x4D, "End"),
    (0x4E, "PageDown"),
    (0x4F, "Right"),
    (0x50, "Left"),
    (0x51, "Down"),
    (0x52, "Up"),
    (0xE0, "LCtrl"),
    (0xE1, "LShift"),
    (0xE2, "LAlt"),
    (0xE3, "LGui"),
    (0xE4, "RCtrl"),
    (0xE5, "RShift"),
    (0xE6, "RAlt"),
    (0xE7, "RGui"),
];

const MOUSE_KEYS: [(u8, &str); 5] = [
    (0xF0, "MouseLeft"),
    (0xF1, "MouseRight"),
    (0xF2, "MouseMiddle"),
    (0xF3, "MouseBack"),
    (0xF4, "MouseForward"),
];

/// Readable name for a usage: `A`..`Z`, `1`..`0`, a table entry, else `0xNN`.
pub fn key_name(usage: u8) -> String {
    if (0x04..=0x1D).contains(&usage) {
        return ((b'A' + (usage - 0x04)) as char).to_string();
    }
    if (0x1E..=0x26).contains(&usage) {
        return ((b'1' + (usage - 0x1E)) as char).to_string();
    }
    if usage == 0x27 {
        return "0".to_string();
    }
    for (code, name) in MOUSE_KEYS {
        if code == usage {
            return name.to_string();
        }
    }
    for (code, name) in NAMED_KEYS {
        if *code == usage {
            return (*name).to_string();
        }
    }
    format!("0x{usage:02X}")
}

/// Inverse of [`key_name`]: a name, or a `0xNN` literal.
pub fn parse_key(name: &str) -> Option<u8> {
    if let Some(hex) = name.strip_prefix("0x").or_else(|| name.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok();
    }
    if name.len() == 1 {
        let ch = name.chars().next()?;
        if ch.is_ascii_uppercase() {
            return Some(0x04 + (ch as u8 - b'A'));
        }
        if ch.is_ascii_digit() {
            return Some(if ch == '0' {
                0x27
            } else {
                0x1E + (ch as u8 - b'1')
            });
        }
    }
    for (code, named) in NAMED_KEYS {
        if named.eq_ignore_ascii_case(name) {
            return Some(*code);
        }
    }
    for (code, named) in MOUSE_KEYS {
        if named.eq_ignore_ascii_case(name) {
            return Some(code);
        }
    }
    None
}

fn parse_mods(text: &str) -> Option<u8> {
    let mut mask = 0u8;
    for part in text.split('+') {
        let bit = match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "lctrl" => MOD_LCTRL,
            "shift" | "lshift" => MOD_LSHIFT,
            "alt" | "lalt" => MOD_LALT,
            "gui" | "win" | "super" | "meta" | "lgui" => MOD_LGUI,
            "rctrl" => MOD_RCTRL,
            "rshift" => MOD_RSHIFT,
            "ralt" => MOD_RALT,
            "rgui" => MOD_RGUI,
            _ => return None,
        };
        mask |= bit;
    }
    Some(mask)
}

// ---------------------------------------------------------------------------
// Text parser
// ---------------------------------------------------------------------------

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    line: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, line: usize) -> Self {
        Self { src, pos: 0, line }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn done(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn column(&self) -> usize {
        self.pos + 1
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        let trimmed = rest.trim_start();
        self.pos += rest.len() - trimmed.len();
    }

    fn error(&self, column: usize, token: &str, reason: &'static str, kind: TextErrorKind) -> TextError {
        TextError {
            line: self.line,
            column,
            token: token.to_string(),
            reason,
            kind,
        }
    }

    fn token_here(&self) -> (usize, String) {
        let token = self
            .rest()
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        (self.column(), token)
    }

    fn expect(&mut self, literal: &str) -> Result<(), TextError> {
        let column = self.column();
        if self.rest().starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            let token: String = self.rest().chars().take(literal.len().max(1)).collect();
            Err(self.error(
                column,
                &token,
                "expected a literal from the macro grammar",
                TextErrorKind::UnexpectedToken,
            ))
        }
    }

    fn number(&mut self) -> Result<u32, TextError> {
        let column = self.column();
        let rest = self.rest();
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            let token: String = rest.chars().take(8).collect();
            return Err(self.error(column, &token, "expected a number", TextErrorKind::BadNumber));
        }
        let head = &rest[..digits];
        let value: u32 = head.parse().map_err(|_| {
            self.error(column, head, "number does not fit 32 bits", TextErrorKind::BadNumber)
        })?;
        self.pos += digits;
        Ok(value)
    }

    fn quoted(&mut self) -> Result<String, TextError> {
        let start = self.column();
        let rest = self.rest();
        let Some(body) = rest.strip_prefix('"') else {
            let token: String = rest.chars().take(12).collect();
            return Err(self.error(
                start,
                &token,
                "expected a quoted name",
                TextErrorKind::UnexpectedToken,
            ));
        };
        let mut out = String::new();
        let mut end = None;
        let mut chars = body.char_indices();
        while let Some((i, ch)) = chars.next() {
            match ch {
                '"' => {
                    end = Some(i + 2);
                    break;
                }
                '\\' => match chars.next() {
                    Some((_, escaped)) => out.push(escaped),
                    None => break,
                },
                other => out.push(other),
            }
        }
        match end {
            Some(at) => {
                self.pos += at;
                Ok(out)
            }
            None => {
                let token: String = rest.chars().take(12).collect();
                Err(self.error(
                    start,
                    &token,
                    "unterminated quoted name",
                    TextErrorKind::UnterminatedQuote,
                ))
            }
        }
    }

    fn macro_line(&mut self) -> Result<(usize, Macro), TextError> {
        self.expect("macro(")?;
        let index_column = self.column();
        let index = self.number()? as usize;
        if index >= MACRO_SLOTS {
            let column = index_column;
            return Err(self.error(
                column,
                &index.to_string(),
                "macro index is outside the 50-slot block",
                TextErrorKind::SlotOutOfRange,
            ));
        }
        self.expect(")")?;
        let mut name = format!("Macro {}", index + 1);
        let mut repeat: u16 = 1;
        loop {
            self.skip_space();
            if self.rest().starts_with("name=") {
                self.pos += "name=".len();
                self.skip_space();
                let column = self.column();
                name = self.quoted()?;
                if name.chars().count() > MAX_NAME_CHARS {
                    return Err(self.error(
                        column,
                        &name,
                        "macro name is longer than 20 characters",
                        TextErrorKind::NameTooLong,
                    ));
                }
            } else if self.rest().starts_with("repeat=") {
                self.pos += "repeat=".len();
                let column = self.column();
                let value = self.number()?;
                repeat = u16::try_from(value).map_err(|_| {
                    self.error(
                        column,
                        &value.to_string(),
                        "repeat does not fit 16 bits",
                        TextErrorKind::BadNumber,
                    )
                })?;
            } else {
                break;
            }
        }
        self.skip_space();
        self.expect(":")?;
        let mut events = Vec::new();
        loop {
            self.skip_space();
            if self.done() {
                break;
            }
            let column = self.column();
            if self.rest().starts_with("empty") && self.rest()["empty".len()..].trim().is_empty() {
                self.pos += "empty".len();
                continue;
            }
            let (down, prefix) = if self.rest().starts_with("press(") {
                (true, "press(")
            } else if self.rest().starts_with("release(") {
                (false, "release(")
            } else if self.rest().starts_with("delay(") {
                self.pos += "delay(".len();
                let ms_column = self.column();
                let value = self.number()?;
                let ms = u16::try_from(value).map_err(|_| {
                    self.error(
                        ms_column,
                        &value.to_string(),
                        "delay does not fit 16 bits",
                        TextErrorKind::BadNumber,
                    )
                })?;
                self.expect(")")?;
                events.push(MacroEvent::Delay { ms });
                continue;
            } else {
                let (_, token) = self.token_here();
                return Err(self.error(
                    column,
                    &token,
                    "expected `press(`, `release(` or `delay(`",
                    TextErrorKind::UnexpectedToken,
                ));
            };
            self.pos += prefix.len();
            let (usage, mods) = self.key_and_mods()?;
            events.push(MacroEvent::Key {
                usage,
                mods,
                down,
                delay_ms: 0,
            });
        }
        Ok((
            index,
            Macro {
                name,
                repeat,
                events,
            },
        ))
    }

    /// Parses `KEY)` or `KEY, mods=a+b)`.
    fn key_and_mods(&mut self) -> Result<(u8, u8), TextError> {
        let (key_column, key_text) = self.token_here();
        let close = self.rest().find(')').ok_or_else(|| {
            let token: String = self.rest().chars().take(12).collect();
            self.error(
                key_column,
                &token,
                "expected `)` after the key",
                TextErrorKind::UnexpectedToken,
            )
        })?;
        let inside = &self.rest()[..close];
        let mut parts = inside.split(',');
        let key_name = parts.next().unwrap_or("").trim();
        let usage = parse_key(key_name).ok_or_else(|| {
            self.error(
                key_column,
                key_name,
                "unknown key name",
                TextErrorKind::UnknownKey,
            )
        })?;
        let mut mods = 0u8;
        for part in parts {
            let part = part.trim();
            let value = part.strip_prefix("mods=").or_else(|| part.strip_prefix("mods ="));
            let Some(value) = value else {
                return Err(self.error(
                    key_column,
                    part,
                    "expected `mods=` as the second argument",
                    TextErrorKind::UnexpectedToken,
                ));
            };
            let column = key_column + inside.find(part).unwrap_or(0);
            mods |= parse_mods(value).ok_or_else(|| {
                self.error(
                    column,
                    value,
                    "unknown modifier name",
                    TextErrorKind::UnknownModifier,
                )
            })?;
        }
        let _ = key_text;
        self.pos += close + 1;
        Ok((usage, mods))
    }
}

// ---------------------------------------------------------------------------
// The block
// ---------------------------------------------------------------------------

/// One line of [`MacroBlock::list`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroSummary {
    /// Slot index, 0-based.
    pub index: usize,
    /// Name as stored.
    pub name: String,
    /// Number of authored events (delays included, modifier prefixes not).
    pub events: usize,
    /// Bytes the slot will carry in the block.
    pub wire_bytes: usize,
}

/// The whole 50-slot block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacroBlock {
    slots: Vec<Option<Macro>>,
}

impl Default for MacroBlock {
    fn default() -> Self {
        Self::new()
    }
}

impl MacroBlock {
    /// An empty block: 50 free slots.
    pub fn new() -> Self {
        Self {
            slots: vec![None; MACRO_SLOTS],
        }
    }

    /// Every occupied slot, in index order, with name and event count.
    pub fn list(&self) -> Vec<MacroSummary> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                slot.as_ref().map(|mac| MacroSummary {
                    index,
                    name: mac.name.clone(),
                    events: mac.events.len(),
                    wire_bytes: mac.wire_len().unwrap_or(0),
                })
            })
            .collect()
    }

    /// The macro in a slot, if any.
    pub fn get(&self, index: usize) -> Option<&Macro> {
        self.slots.get(index).and_then(Option::as_ref)
    }

    /// Number of occupied slots.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    /// True when no slot is occupied.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Bytes of the slot as it will be written, zero-padded to 256.
    pub fn slot_bytes(&self, index: usize) -> Result<[u8; SLOT_BYTES], MacroError> {
        let mac = self.get(index).ok_or(MacroError::Empty { slot: index })?;
        mac.encode_slot()
    }

    /// Put a macro in a slot.
    ///
    /// The macro is encoded *first*: an oversized one returns
    /// [`MacroError::TooLarge`] and the block keeps whatever it held.
    pub fn replace(&mut self, index: usize, mac: Macro) -> Result<(), MacroError> {
        if index >= MACRO_SLOTS {
            return Err(MacroError::Slot {
                index,
                limit: MACRO_SLOTS,
                over: index + 1 - MACRO_SLOTS,
            });
        }
        mac.encode_slot()?;
        self.slots[index] = Some(mac);
        Ok(())
    }

    /// Free a slot. Returns whether it held anything.
    pub fn clear(&mut self, index: usize) -> Result<bool, MacroError> {
        if index >= MACRO_SLOTS {
            return Err(MacroError::Slot {
                index,
                limit: MACRO_SLOTS,
                over: index + 1 - MACRO_SLOTS,
            });
        }
        Ok(self.slots[index].take().is_some())
    }

    /// The whole 12 800-byte block, slot `n` at `n * 256`.
    pub fn to_block(&self) -> [u8; BLOCK_BYTES] {
        let mut block = [0u8; BLOCK_BYTES];
        for (index, slot) in self.slots.iter().enumerate() {
            let Some(mac) = slot else { continue };
            let bytes = mac.encode_slot().expect("validated on insert");
            let at = index * SLOT_BYTES;
            block[at..at + SLOT_BYTES].copy_from_slice(&bytes);
        }
        block
    }

    /// Read a block back. Empty slots decode to `None`: a slot whose repeat
    /// count is zero and whose first record is the terminator carries no macro.
    pub fn from_block(block: &[u8]) -> Result<Self, MacroError> {
        if block.len() != BLOCK_BYTES {
            return Err(MacroError::BlockLength { len: block.len() });
        }
        let mut out = Self::new();
        for index in 0..MACRO_SLOTS {
            let at = index * SLOT_BYTES;
            let slot = &block[at..at + SLOT_BYTES];
            let mac = Macro::decode_at(slot, format!("Macro {}", index + 1), index)?;
            if !mac.is_empty() {
                out.slots[index] = Some(mac);
            }
        }
        Ok(out)
    }

    /// One line per occupied slot, index order.
    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(mac) = slot {
                lines.push(mac.to_text(index));
            }
        }
        if lines.is_empty() {
            String::new()
        } else {
            let mut text = lines.join("\n");
            text.push('\n');
            text
        }
    }

    /// Parse a document of macro lines; blank lines and `#` comments are skipped.
    pub fn from_text(text: &str) -> Result<Self, MacroError> {
        let mut block = Self::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parser = Parser::new(line, number + 1);
            let (index, mac) = parser.macro_line()?;
            parser.skip_space();
            if !parser.done() {
                let (column, token) = parser.token_here();
                return Err(MacroError::Text(parser.error(
                    column,
                    &token,
                    "expected end of line",
                    TextErrorKind::TrailingInput,
                )));
            }
            block.replace(index, mac)?;
        }
        Ok(block)
    }

    /// The page reports that write slot `index`, ready to be sent one at a
    /// time: 10 ms before the first, 100 ms after each, no reply expected.
    ///
    /// Both family headers come from the vendor's own `_setMacro`, byte for
    /// byte; the earlier shape here had them swapped (it sent the gen2 header
    /// with `0xFF`/length and the yc500 header with a last-page flag), which
    /// neither vendor writes.
    ///
    /// * gen2 — `base_1ce4de03.pretty.js:718-731`:
    ///   `[0x0B, slot, page, 56, last, 0, 0, ck]`, and only the pages that
    ///   carry a non-zero byte are sent (`t.slice(…).some(a => a !== 0)`).
    /// * yc500 — `ycbase_f756a515.pretty.js:44-55`:
    ///   `[0x0B, slot, 0, 1, page, 0, 0, ck]`, **always five pages**, zeros
    ///   included, and no last-page flag.
    ///
    /// `profile` is not part of either macro header; the slot comes first.
    pub fn page_frames(
        &self,
        family: Family,
        _profile: u8,
        index: usize,
    ) -> Result<Vec<Report>, MacroError> {
        let slot = self.slot_bytes(index)?;
        let used_pages = match family {
            Family::Gen2 => (0..PAGES)
                .rev()
                .find(|page| {
                    let start = page * PAGE_PAYLOAD;
                    let end = (start + PAGE_PAYLOAD).min(SLOT_BYTES);
                    slot[start..end].iter().any(|byte| *byte != 0)
                })
                .map(|page| page + 1)
                .unwrap_or(1),
            Family::Yc500 => PAGES,
        };
        let mut frames = Vec::with_capacity(used_pages);
        for page in 0..used_pages {
            let start = page * PAGE_PAYLOAD;
            let end = (start + PAGE_PAYLOAD).min(SLOT_BYTES);
            let payload = &slot[start..end];
            let last = page + 1 == used_pages;
            let mut report = [0u8; REPORT_LEN];
            report[0] = family.macro_set();
            report[1] = index as u8;
            match family {
                Family::Gen2 => {
                    report[2] = page as u8;
                    report[3] = payload.len() as u8;
                    report[4] = u8::from(last);
                }
                Family::Yc500 => {
                    report[2] = 0;
                    report[3] = 1;
                    report[4] = page as u8;
                }
            }
            report[7] = checksum_bit7(&report);
            report[8..8 + payload.len()].copy_from_slice(payload);
            frames.push(report);
        }
        Ok(frames)
    }

    /// Frames that delete macro slot `index`: **none**.
    ///
    /// Deleting a macro is not a wire operation in this family. The vendor app
    /// deletes from local storage (or the IoT DB) and never calls the board —
    /// `index.e985458e.js:1591525` (`deleteMacro` → `s.removeLocal`/`s.remove`,
    /// with no `sendMsg`), and the only writer it has, `_setMacro`
    /// (`base_1ce4de03.pretty.js:718-731`), sends *nothing* for an all-zero
    /// slot: it counts non-zero 56-byte pages and loops that many times, so an
    /// empty macro yields zero frames. The hub goes further and refuses the
    /// operation outright (`bundle.pretty.js:850054`:
    /// `async deleteMacro(e) { R.info(z('macro.macroDeleteFixed')) }`).
    ///
    /// This method therefore drops the slot from the editable model and returns
    /// an empty vector, so a caller can never believe it erased flash. What the
    /// device still holds stays until a later write overwrites the pages, and
    /// that is recorded as **not supported on this board** rather than guessed
    /// at with a zero-page write.
    pub fn delete(&mut self, index: usize) -> Result<Vec<Report>, MacroError> {
        if index >= MACRO_SLOTS {
            return Err(MacroError::Slot {
                index,
                limit: MACRO_SLOTS,
                over: index + 1 - MACRO_SLOTS,
            });
        }
        self.slots[index] = None;
        Ok(Vec::new())
    }
}
