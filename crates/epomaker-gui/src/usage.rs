//! Curated HID usage catalog and the labels the UI shows for a slot.
//!
//! Four kinds of value are offered for editing: a plain HID keyboard usage
//! (`0x04..=0xE7`), a 16-bit consumer usage (`0x0060..=0x02FF`) for media,
//! brightness, browser and application keys, an all-zero "transparent" slot,
//! and — since the keycode picker landed — one of the named firmware keycodes
//! of [`royuan_codec::keycodes`]. Everything else the firmware may hold
//! (macros, combos, unnamed raw values) is *decoded* for display; the editor
//! writes the 4 bytes it can name and refuses the rest instead of fabricating
//! a value the proven path never carried.
//!
//! The keyboard block is the complete standard Keyboard/Keypad page (0x07),
//! `0x04` (A) through `0xE7` (Right Shift): letters, digits, punctuation, the
//! control and navigation keys, F1–F12, arrows, the numeric keypad, the
//! international and LANG keys, the editing/system keys and the extended
//! keypad. The consumer block carries the media, brightness, browser and
//! application usages the vendor's own keycode table publishes
//! (`re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:45`, the `s0`
//! map, tag `3` values). [`UsageCode::hid`] and [`UsageCode::consumer`] are the
//! only constructors the write path uses, so a usage outside either band is
//! refused instead of encoded.

use royuan_codec::keycodes::{self, Keycode};
use rust_i18n::t;
use royuan_codec::keymap::{
    ComboError, KeyCombo, KeySlot, PlaybackMode, COMBO_MAX_KEYS,
};

/// One value the user can pick in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageCode {
    /// All zero: on the Fn layer the key falls through, on the base layer the
    /// key does nothing.
    Transparent,
    /// Keyboard/Keypad page usage, e.g. `0x04` = A.
    Hid(u8),
    /// Consumer page usage, e.g. `0x00E9` = Volume Increment.
    Consumer(u16),
    /// One of the 126 named firmware keycodes: the four bytes are the table's,
    /// byte for byte (`[0x0A, 0x01, 0x00, 0x00]` = Fn).
    Keycode(&'static Keycode),
    /// A parameterised advanced key (DKS, MT, TGL, System Key, Extended) that
    /// the "Teclas avançadas" form already validated: the four bytes, exactly.
    Advanced([u8; 4]),
    /// Um slot `0x09` que liga a tecla ao macro `index` com o modo de
    /// reprodução escolhido (Loop/Auto/Press). O byte 1 é o `PlaybackMode`.
    Macro { mode: PlaybackMode, index: u8 },
    /// Um combo de 2–3 usos HID (`[0, k1, k2, k3]`), validado por
    /// [`royuan_codec::keymap::KeyCombo`] ao ser montado pelo
    /// [`crate::combo_editor`]. `Copy` de propósito: a página guarda a escolha.
    Combo {
        keys: [u8; COMBO_MAX_KEYS],
        len: u8,
    },
}

impl UsageCode {
    /// The 4-byte slot this value encodes to.
    pub fn to_slot(self) -> KeySlot {
        match self {
            UsageCode::Transparent => KeySlot::None,
            UsageCode::Hid(usage) => KeySlot::Hid { usage },
            UsageCode::Consumer(usage) => KeySlot::Consumer { usage },
            UsageCode::Keycode(keycode) => KeySlot::Raw(keycode.bytes),
            UsageCode::Advanced(bytes) => KeySlot::Raw(bytes),
            UsageCode::Macro { mode, index } => KeySlot::Macro {
                mode: mode.macro_mode(),
                index,
            },
            UsageCode::Combo { keys, len } => KeySlot::Raw([
                0x00,
                keys[0],
                keys[1],
                if len >= 3 { keys[2] } else { 0x00 },
            ]),
        }
    }

    pub fn bytes(self) -> [u8; 4] {
        self.to_slot().encode()
    }

    /// Short label used on a key cap.
    pub fn short(self) -> String {
        match self {
            UsageCode::Transparent => t!("usage.transparent").into_owned(),
            UsageCode::Hid(usage) => hid_name(usage)
                .map(label_localized)
                .unwrap_or_else(|| format!("HID {usage:#04x}")),
            UsageCode::Consumer(usage) => consumer_name(usage)
                .map(label_localized)
                .unwrap_or_else(|| format!("cons {usage:#06x}")),
            UsageCode::Keycode(keycode) => keycode.name.to_string(),
            UsageCode::Advanced(bytes) => crate::advanced_form::short_label(bytes),
            UsageCode::Macro { mode, index } => {
                format!("macro {index} ({})", short_playback(mode))
            }
            UsageCode::Combo { keys, len } => keys[..usize::from(len)]
                .iter()
                .map(|usage| {
                    hid_name(*usage)
                        .map(label_localized)
                        .unwrap_or_else(|| format!("HID {usage:#04x}"))
                })
                .collect::<Vec<_>>()
                .join("+"),
        }
    }

    /// Label with the code, for the editor list and the detail panel.
    pub fn full(self) -> String {
        match self {
            UsageCode::Transparent => t!("usage.full_transparent").into_owned(),
            UsageCode::Hid(usage) => t!(
                "usage.full_hid",
                short = self.short(),
                usage = format!("{usage:#04x}")
            )
            .into_owned(),
            UsageCode::Consumer(usage) => t!(
                "usage.full_consumer",
                short = self.short(),
                usage = format!("{usage:#06x}")
            )
            .into_owned(),
            UsageCode::Keycode(keycode) => t!(
                "usage.full_keycode",
                name = keycode.name,
                b0 = format!("{:02x}", keycode.bytes[0]),
                b1 = format!("{:02x}", keycode.bytes[1]),
                b2 = format!("{:02x}", keycode.bytes[2]),
                b3 = format!("{:02x}", keycode.bytes[3])
            )
            .into_owned(),
            UsageCode::Advanced(bytes) => crate::advanced_form::full_label(bytes),
            UsageCode::Macro { mode, index } => {
                let [tag, byte1, byte2, byte3] = KeySlot::Macro {
                    mode: mode.macro_mode(),
                    index,
                }
                .encode();
                t!(
                    "usage.full_macro",
                    index = index,
                    mode = mode.label(),
                    tag = format!("{tag:02x}"),
                    byte1 = format!("{byte1:02x}"),
                    byte2 = format!("{byte2:02x}"),
                    byte3 = format!("{byte3:02x}")
                )
                .into_owned()
            }
            UsageCode::Combo { len, .. } => {
                let bytes = self.bytes();
                t!(
                    "usage.full_combo",
                    len = len,
                    short = self.short(),
                    b1 = format!("{:02x}", bytes[1]),
                    b2 = format!("{:02x}", bytes[2]),
                    b3 = format!("{:02x}", bytes[3])
                )
                .into_owned()
            }
        }
    }

    /// What a slot read back from the board maps to in the editor, when the
    /// editor can express it.
    pub fn from_slot(slot: KeySlot) -> Option<Self> {
        match slot {
            KeySlot::None => Some(UsageCode::Transparent),
            KeySlot::Hid { usage } => Some(UsageCode::Hid(usage)),
            KeySlot::Consumer { usage } => Some(UsageCode::Consumer(usage)),
            // O decode genérico chama `0A 01 00 00` de `Special(Fn)`; o editor
            // usa o nome da tabela, que é o que o operador escolheu no seletor.
            KeySlot::Raw(bytes) => keycodes::by_bytes(bytes)
                .map(UsageCode::Keycode)
                .or_else(|| {
                    // O combo de 3 teclas também é um slot cru `0x00`: o codec
                    // é quem diz se os usos formam um combo válido.
                    KeyCombo::decode(bytes)
                        .and_then(Result::ok)
                        .map(UsageCode::combo)
                })
                .or_else(|| {
                    // DKS/MT/TGL não estão na tabela de 126 nomes: quem os
                    // reconhece é o layout de tecla avançada do codec.
                    keycodes::AdvancedKey::decode(bytes)
                        .ok()
                        .map(|_| UsageCode::Advanced(bytes))
                }),
            KeySlot::Macro { mode, index } => PlaybackMode::try_from_wire(mode.code())
                .ok()
                .map(|mode| UsageCode::Macro { mode, index }),
            other => keycodes::by_bytes(other.encode()).map(UsageCode::Keycode),
        }
    }
}

/// Rótulo curto do modo de reprodução, para o keycap.
fn short_playback(mode: PlaybackMode) -> &'static str {
    match mode.wire() {
        0 => "loop",
        1 => "auto",
        _ => "press",
    }
}

/// Keyboard/Keypad page (0x07) usages the editor may write: the standard
/// range `0x04..=0xE7`, from the first letter to the eight modifiers. A value
/// outside it is refused instead of encoded into a slot the firmware cannot
/// read back.
pub const HID_USAGE_MIN: u8 = 0x04;
pub const HID_USAGE_MAX: u8 = 0xE7;

/// Consumer page (0x0C) band the catalogue covers: media, brightness, browser
/// and application controls, `0x0060..=0x02FF`.
pub const CONSUMER_USAGE_MIN: u16 = 0x0060;
pub const CONSUMER_USAGE_MAX: u16 = 0x02FF;

impl UsageCode {
    /// A keyboard-page value, or `None` when the usage is outside the page.
    pub fn hid(usage: u8) -> Option<Self> {
        (HID_USAGE_MIN..=HID_USAGE_MAX)
            .contains(&usage)
            .then_some(UsageCode::Hid(usage))
    }

    /// A consumer-page value, or `None` when the usage is outside the band.
    pub fn consumer(usage: u16) -> Option<Self> {
        (CONSUMER_USAGE_MIN..=CONSUMER_USAGE_MAX)
            .contains(&usage)
            .then_some(UsageCode::Consumer(usage))
    }

    /// Um combo já validado pelo codec vira a escolha do editor.
    pub fn combo(combo: KeyCombo) -> Self {
        let mut keys = [0u8; COMBO_MAX_KEYS];
        keys[..combo.len()].copy_from_slice(combo.keys());
        UsageCode::Combo {
            keys,
            len: combo.len() as u8,
        }
    }

    /// O combo do codec por trás desta escolha, ou a recusa tipada quando o
    /// valor não é um combo de 2–3 usos HID.
    pub fn combo_draft(self) -> Result<KeyCombo, ComboError> {
        match self {
            UsageCode::Combo { keys, len } => KeyCombo::new(&keys[..usize::from(len)]),
            _ => Err(ComboError::TooFew { got: 0 }),
        }
    }
}

/// Grouping used to keep the picker navigable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageOption {
    pub group: &'static str,
    pub label: &'static str,
    pub code: UsageCode,
}

const fn hid(group: &'static str, label: &'static str, usage: u8) -> UsageOption {
    UsageOption {
        group,
        label,
        code: UsageCode::Hid(usage),
    }
}

const fn media(group: &'static str, label: &'static str, usage: u16) -> UsageOption {
    UsageOption {
        group,
        label,
        code: UsageCode::Consumer(usage),
    }
}

/// Everything the editor offers, grouped. Order is presentation order.
pub static CATALOG: &[UsageOption] = &[
    UsageOption {
        group: "Especial",
        label: "transparente",
        code: UsageCode::Transparent,
    },
    // ---------------------------------------------------------- Letras
    hid("Letras", "A", 0x04),
    hid("Letras", "B", 0x05),
    hid("Letras", "C", 0x06),
    hid("Letras", "D", 0x07),
    hid("Letras", "E", 0x08),
    hid("Letras", "F", 0x09),
    hid("Letras", "G", 0x0A),
    hid("Letras", "H", 0x0B),
    hid("Letras", "I", 0x0C),
    hid("Letras", "J", 0x0D),
    hid("Letras", "K", 0x0E),
    hid("Letras", "L", 0x0F),
    hid("Letras", "M", 0x10),
    hid("Letras", "N", 0x11),
    hid("Letras", "O", 0x12),
    hid("Letras", "P", 0x13),
    hid("Letras", "Q", 0x14),
    hid("Letras", "R", 0x15),
    hid("Letras", "S", 0x16),
    hid("Letras", "T", 0x17),
    hid("Letras", "U", 0x18),
    hid("Letras", "V", 0x19),
    hid("Letras", "W", 0x1A),
    hid("Letras", "X", 0x1B),
    hid("Letras", "Y", 0x1C),
    hid("Letras", "Z", 0x1D),
    // --------------------------------------------------------- Dígitos
    hid("Dígitos", "1", 0x1E),
    hid("Dígitos", "2", 0x1F),
    hid("Dígitos", "3", 0x20),
    hid("Dígitos", "4", 0x21),
    hid("Dígitos", "5", 0x22),
    hid("Dígitos", "6", 0x23),
    hid("Dígitos", "7", 0x24),
    hid("Dígitos", "8", 0x25),
    hid("Dígitos", "9", 0x26),
    hid("Dígitos", "0", 0x27),
    // -------------------------------------------------------- Símbolos
    hid("Símbolos", "-", 0x2D),
    hid("Símbolos", "=", 0x2E),
    hid("Símbolos", "[", 0x2F),
    hid("Símbolos", "]", 0x30),
    hid("Símbolos", "\\", 0x31),
    hid("Símbolos", "Non-US # and ~", 0x32),
    hid("Símbolos", ";", 0x33),
    hid("Símbolos", "'", 0x34),
    hid("Símbolos", "`", 0x35),
    hid("Símbolos", ",", 0x36),
    hid("Símbolos", ".", 0x37),
    hid("Símbolos", "/", 0x38),
    // ------------------------------------------------------- Navegação
    hid("Navegação", "Enter", 0x28),
    hid("Navegação", "Esc", 0x29),
    hid("Navegação", "Backspace", 0x2A),
    hid("Navegação", "Tab", 0x2B),
    hid("Navegação", "Space", 0x2C),
    hid("Navegação", "Caps Lock", 0x39),
    hid("Navegação", "Print Screen", 0x46),
    hid("Navegação", "Scroll Lock", 0x47),
    hid("Navegação", "Pause", 0x48),
    hid("Navegação", "Insert", 0x49),
    hid("Navegação", "Home", 0x4A),
    hid("Navegação", "PgUp", 0x4B),
    hid("Navegação", "Delete", 0x4C),
    hid("Navegação", "End", 0x4D),
    hid("Navegação", "PgDn", 0x4E),
    hid("Navegação", "Menu", 0x65),
    // ---------------------------------------------------------- Edição
    hid("Edição", "Again", 0x79),
    hid("Edição", "Undo", 0x7A),
    hid("Edição", "Cut", 0x7B),
    hid("Edição", "Copy", 0x7C),
    hid("Edição", "Paste", 0x7D),
    hid("Edição", "Find", 0x7E),
    // --------------------------------------------------------- Sistema
    hid("Sistema", "Power", 0x66),
    hid("Sistema", "Execute", 0x74),
    hid("Sistema", "Help", 0x75),
    hid("Sistema", "Keyboard Menu", 0x76),
    hid("Sistema", "Select", 0x77),
    hid("Sistema", "Stop (keyboard page)", 0x78),
    hid("Sistema", "Alternate Erase", 0x99),
    hid("Sistema", "SysReq/Attention", 0x9A),
    hid("Sistema", "Cancel", 0x9B),
    hid("Sistema", "Clear", 0x9C),
    hid("Sistema", "Prior", 0x9D),
    hid("Sistema", "Return", 0x9E),
    hid("Sistema", "Separator", 0x9F),
    hid("Sistema", "Out", 0xA0),
    hid("Sistema", "Oper", 0xA1),
    hid("Sistema", "Clear/Again", 0xA2),
    hid("Sistema", "CrSel/Props", 0xA3),
    hid("Sistema", "ExSel", 0xA4),
    // --------------------------------------------------- Modificadores
    hid("Modificadores", "LCtrl", 0xE0),
    hid("Modificadores", "LShift", 0xE1),
    hid("Modificadores", "LAlt", 0xE2),
    hid("Modificadores", "LGui", 0xE3),
    // HID 1.11 §B.1: 0xE5 is Right Shift and 0xE7 is Right GUI. The two were
    // swapped here once, which made the keymap read a real Right Shift as
    // "RGui" (layout.rs slot 76) while keygrid.rs called it ShiftRight.
    hid("Modificadores", "RCtrl", 0xE4),
    hid("Modificadores", "RShift", 0xE5),
    hid("Modificadores", "RAlt", 0xE6),
    hid("Modificadores", "RGui", 0xE7),
    // ---------------------------------------------------------- Função
    hid("Função", "F1", 0x3A),
    hid("Função", "F2", 0x3B),
    hid("Função", "F3", 0x3C),
    hid("Função", "F4", 0x3D),
    hid("Função", "F5", 0x3E),
    hid("Função", "F6", 0x3F),
    hid("Função", "F7", 0x40),
    hid("Função", "F8", 0x41),
    hid("Função", "F9", 0x42),
    hid("Função", "F10", 0x43),
    hid("Função", "F11", 0x44),
    hid("Função", "F12", 0x45),
    hid("Função", "F13", 0x68),
    hid("Função", "F14", 0x69),
    hid("Função", "F15", 0x6A),
    hid("Função", "F16", 0x6B),
    hid("Função", "F17", 0x6C),
    hid("Função", "F18", 0x6D),
    hid("Função", "F19", 0x6E),
    hid("Função", "F20", 0x6F),
    hid("Função", "F21", 0x70),
    hid("Função", "F22", 0x71),
    hid("Função", "F23", 0x72),
    hid("Função", "F24", 0x73),
    // ----------------------------------------------------------- Setas
    hid("Setas", "Direita", 0x4F),
    hid("Setas", "Esquerda", 0x50),
    hid("Setas", "Baixo", 0x51),
    hid("Setas", "Cima", 0x52),
    // ------------------------------------------------ Teclado numérico
    hid("Teclado numérico", "Num Lock", 0x53),
    hid("Teclado numérico", "Teclado /", 0x54),
    hid("Teclado numérico", "Teclado *", 0x55),
    hid("Teclado numérico", "Teclado -", 0x56),
    hid("Teclado numérico", "Teclado +", 0x57),
    hid("Teclado numérico", "Teclado Enter", 0x58),
    hid("Teclado numérico", "Teclado 1", 0x59),
    hid("Teclado numérico", "Teclado 2", 0x5A),
    hid("Teclado numérico", "Teclado 3", 0x5B),
    hid("Teclado numérico", "Teclado 4", 0x5C),
    hid("Teclado numérico", "Teclado 5", 0x5D),
    hid("Teclado numérico", "Teclado 6", 0x5E),
    hid("Teclado numérico", "Teclado 7", 0x5F),
    hid("Teclado numérico", "Teclado 8", 0x60),
    hid("Teclado numérico", "Teclado 9", 0x61),
    hid("Teclado numérico", "Teclado 0", 0x62),
    hid("Teclado numérico", "Teclado .", 0x63),
    hid("Teclado numérico", "Teclado =", 0x67),
    hid("Teclado numérico", "Teclado ,", 0x85),
    hid("Teclado numérico", "Teclado = (AS/400)", 0x86),
    // -------------------------------------- Teclado numérico estendido
    hid("Teclado numérico estendido", "Teclado 00", 0xB0),
    hid("Teclado numérico estendido", "Teclado 000", 0xB1),
    hid("Teclado numérico estendido", "Thousands Separator", 0xB2),
    hid("Teclado numérico estendido", "Decimal Separator", 0xB3),
    hid("Teclado numérico estendido", "Currency Unit", 0xB4),
    hid("Teclado numérico estendido", "Currency Sub-unit", 0xB5),
    hid("Teclado numérico estendido", "Teclado (", 0xB6),
    hid("Teclado numérico estendido", "Teclado )", 0xB7),
    hid("Teclado numérico estendido", "Teclado {", 0xB8),
    hid("Teclado numérico estendido", "Teclado }", 0xB9),
    hid("Teclado numérico estendido", "Teclado Tab", 0xBA),
    hid("Teclado numérico estendido", "Teclado Backspace", 0xBB),
    hid("Teclado numérico estendido", "Teclado A", 0xBC),
    hid("Teclado numérico estendido", "Teclado B", 0xBD),
    hid("Teclado numérico estendido", "Teclado C", 0xBE),
    hid("Teclado numérico estendido", "Teclado D", 0xBF),
    hid("Teclado numérico estendido", "Teclado E", 0xC0),
    hid("Teclado numérico estendido", "Teclado F", 0xC1),
    hid("Teclado numérico estendido", "Teclado XOR", 0xC2),
    hid("Teclado numérico estendido", "Teclado ^", 0xC3),
    hid("Teclado numérico estendido", "Teclado %", 0xC4),
    hid("Teclado numérico estendido", "Teclado <", 0xC5),
    hid("Teclado numérico estendido", "Teclado >", 0xC6),
    hid("Teclado numérico estendido", "Teclado &", 0xC7),
    hid("Teclado numérico estendido", "Teclado &&", 0xC8),
    hid("Teclado numérico estendido", "Teclado |", 0xC9),
    hid("Teclado numérico estendido", "Teclado ||", 0xCA),
    hid("Teclado numérico estendido", "Teclado :", 0xCB),
    hid("Teclado numérico estendido", "Teclado #", 0xCC),
    hid("Teclado numérico estendido", "Teclado Space", 0xCD),
    hid("Teclado numérico estendido", "Teclado @", 0xCE),
    hid("Teclado numérico estendido", "Teclado !", 0xCF),
    hid("Teclado numérico estendido", "Teclado Memory Store", 0xD0),
    hid("Teclado numérico estendido", "Teclado Memory Recall", 0xD1),
    hid("Teclado numérico estendido", "Teclado Memory Clear", 0xD2),
    hid("Teclado numérico estendido", "Teclado Memory Add", 0xD3),
    hid("Teclado numérico estendido", "Teclado Memory Subtract", 0xD4),
    hid("Teclado numérico estendido", "Teclado Memory Multiply", 0xD5),
    hid("Teclado numérico estendido", "Teclado Memory Divide", 0xD6),
    hid("Teclado numérico estendido", "Teclado +/-", 0xD7),
    hid("Teclado numérico estendido", "Teclado Clear", 0xD8),
    hid("Teclado numérico estendido", "Teclado Clear Entry", 0xD9),
    hid("Teclado numérico estendido", "Teclado Binary", 0xDA),
    hid("Teclado numérico estendido", "Teclado Octal", 0xDB),
    hid("Teclado numérico estendido", "Teclado Decimal", 0xDC),
    hid("Teclado numérico estendido", "Teclado Hexadecimal", 0xDD),
    // ------------------------------------------- Teclado internacional
    hid("Teclado internacional", "Non-US \\ and |", 0x64),
    hid("Teclado internacional", "International1", 0x87),
    hid("Teclado internacional", "International2", 0x88),
    hid("Teclado internacional", "International3", 0x89),
    hid("Teclado internacional", "International4", 0x8A),
    hid("Teclado internacional", "International5", 0x8B),
    hid("Teclado internacional", "International6", 0x8C),
    hid("Teclado internacional", "International7", 0x8D),
    hid("Teclado internacional", "International8", 0x8E),
    hid("Teclado internacional", "International9", 0x8F),
    hid("Teclado internacional", "LANG1", 0x90),
    hid("Teclado internacional", "LANG2", 0x91),
    hid("Teclado internacional", "LANG3", 0x92),
    hid("Teclado internacional", "LANG4", 0x93),
    hid("Teclado internacional", "LANG5", 0x94),
    hid("Teclado internacional", "LANG6", 0x95),
    hid("Teclado internacional", "LANG7", 0x96),
    hid("Teclado internacional", "LANG8", 0x97),
    hid("Teclado internacional", "LANG9", 0x98),
    // ------------------------------------------------------- Bloqueios
    hid("Bloqueios", "Locking Caps Lock", 0x82),
    hid("Bloqueios", "Locking Num Lock", 0x83),
    hid("Bloqueios", "Locking Scroll Lock", 0x84),
    // ----------------------------------------------------------- Mídia
    hid("Mídia", "Mute (keyboard page)", 0x7F),
    hid("Mídia", "Volume Up", 0x80),
    hid("Mídia", "Volume Down", 0x81),
    // ------------------------------------------------------- Mídia
    media("Mídia", "Volume +", 0x00E9),
    media("Mídia", "Volume -", 0x00EA),
    media("Mídia", "Mudo", 0x00E2),
    media("Mídia", "Play/Pause", 0x00CD),
    media("Mídia", "Faixa seguinte", 0x00B5),
    media("Mídia", "Faixa anterior", 0x00B6),
    media("Mídia", "Stop", 0x00B7),
    media("Mídia", "Brightness +", 0x006F),
    media("Mídia", "Brightness -", 0x0070),
    media("Mídia", "Media Select", 0x0283),
    // --------------------------------------------------- Navegador
    media("Navegador", "Browser Search", 0x0221),
    media("Navegador", "Browser Home", 0x0223),
    media("Navegador", "Browser Back", 0x0224),
    media("Navegador", "Browser Forward", 0x0225),
    media("Navegador", "Browser Stop", 0x0226),
    media("Navegador", "Browser Refresh", 0x0227),
    media("Navegador", "Browser Favorites", 0x022A),
    // ------------------------------------------------- Aplicativos
    media("Aplicativos", "Mail", 0x018A),
    media("Aplicativos", "Calculator", 0x0192),
    media("Aplicativos", "My Computer", 0x0194),
    media("Aplicativos", "Launchpad", 0x02A0),
    media("Aplicativos", "Task View", 0x029F),
];

/// Localized display label for a catalog entry. The canonical catalog
/// label (used for typed-name lookup and pinned by tests) stays in
/// `CATALOG`; the picker and the cap draw this. Labels that are already
/// the standard HID/vendor noun pass through unchanged.
pub fn label_localized(label: &str) -> String {
    match label {
        "transparente" => t!("usage.transparent").into_owned(),
        "Direita" => t!("usage.arrow_right").into_owned(),
        "Esquerda" => t!("usage.arrow_left").into_owned(),
        "Baixo" => t!("usage.arrow_down").into_owned(),
        "Cima" => t!("usage.arrow_up").into_owned(),
        "Mudo" => t!("usage.mute").into_owned(),
        "Faixa seguinte" => t!("usage.next_track").into_owned(),
        "Faixa anterior" => t!("usage.prev_track").into_owned(),
        _ => match label.strip_prefix("Teclado ") {
            Some(suffix) => t!("usage.keypad_label", label = suffix).into_owned(),
            None => label.to_string(),
        },
    }
}

/// Localized display name of a picker group; the canonical group string
/// stays the filtering key inside `CATALOG`.
pub fn group_localized(group: &str) -> String {
    let key = match group {
        "Especial" => "usage.group.special",
        "Letras" => "usage.group.letters",
        "Dígitos" => "usage.group.digits",
        "Símbolos" => "usage.group.symbols",
        "Navegação" => "usage.group.navigation",
        "Edição" => "usage.group.editing",
        "Sistema" => "usage.group.system",
        "Modificadores" => "usage.group.modifiers",
        "Função" => "usage.group.function",
        "Setas" => "usage.group.arrows",
        "Teclado numérico" => "usage.group.keypad",
        "Teclado numérico estendido" => "usage.group.keypad_extended",
        "Teclado internacional" => "usage.group.international",
        "Bloqueios" => "usage.group.locks",
        "Mídia" => "usage.group.media",
        "Navegador" => "usage.group.browser",
        "Aplicativos" => "usage.group.applications",
        _ => return group.to_string(),
    };
    t!(key).into_owned()
}

fn hid_name(usage: u8) -> Option<&'static str> {
    CATALOG.iter().find_map(|option| match option.code {
        UsageCode::Hid(code) if code == usage => Some(option.label),
        _ => None,
    })
}

fn consumer_name(usage: u16) -> Option<&'static str> {
    CATALOG.iter().find_map(|option| match option.code {
        UsageCode::Consumer(code) if code == usage => Some(option.label),
        _ => None,
    })
}

/// Human reading of any slot, including the shapes the editor cannot produce.
pub fn slot_label(slot: KeySlot) -> String {
    match slot {
        KeySlot::None => t!("usage.transparent").into_owned(),
        KeySlot::Hid { usage } => UsageCode::Hid(usage).short(),
        KeySlot::Combo { first, second } => {
            format!("{}+{}", UsageCode::Hid(first).short(), UsageCode::Hid(second).short())
        }
        KeySlot::MouseButton { button } => t!("usage.mouse_button", button = button).into_owned(),
        KeySlot::Consumer { usage } => UsageCode::Consumer(usage).short(),
        KeySlot::Macro { mode, index } => t!(
            "usage.slot_macro",
            index = index,
            mode = format!("{mode:?}")
        )
        .into_owned(),
        KeySlot::Special(special) => format!("{special:?}"),
        KeySlot::SnapKey { number, keycode } => t!(
            "usage.slot_snapkey",
            number = number,
            keycode = keycode
        )
        .into_owned(),
        KeySlot::Mds { number, keycode } => t!(
            "usage.slot_mds",
            number = number,
            keycode = keycode
        )
        .into_owned(),
        KeySlot::Raw(bytes) => t!(
            "usage.slot_raw",
            b0 = format!("{:02x}", bytes[0]),
            b1 = format!("{:02x}", bytes[1]),
            b2 = format!("{:02x}", bytes[2]),
            b3 = format!("{:02x}", bytes[3])
        )
        .into_owned(),
    }
}

/// The groups the vendor's **Extended Characters** panel shows
/// (`ff33264d.js`: Escape/Tab/Backspace/Enter/Space, the modifiers, arrows,
/// navigation, F1–F12 and the numpad). The basic character grid keeps letters,
/// digits and symbols; this set is the second panel, not a longer ASCII list.
pub const EXTENDED_GROUPS: [&str; 5] = [
    "Navegação",
    "Função",
    "Setas",
    "Teclado numérico",
    "Modificadores",
];

/// Catalog entries of the extended panel, in catalog order.
pub fn extended_options() -> impl Iterator<Item = &'static UsageOption> {
    CATALOG
        .iter()
        .filter(|option| EXTENDED_GROUPS.contains(&option.group))
}

/// The groups in catalog order, for the picker.
pub fn groups() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for option in CATALOG {
        if !out.contains(&option.group) {
            out.push(option.group);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_round_trip_through_the_four_bytes() {
        let code = UsageCode::Hid(0x04);
        assert_eq!(code.bytes(), [0x00, 0x00, 0x04, 0x00]);
        assert_eq!(KeySlot::decode(code.bytes()), KeySlot::Hid { usage: 0x04 });
        assert_eq!(UsageCode::from_slot(KeySlot::decode(code.bytes())), Some(code));
    }

    #[test]
    fn consumer_usage_is_tag_03_little_endian() {
        let code = UsageCode::Consumer(0x00E9);
        assert_eq!(code.bytes(), [0x03, 0x00, 0xE9, 0x00]);
        assert_eq!(
            KeySlot::decode(code.bytes()),
            KeySlot::Consumer { usage: 0x00E9 }
        );
        assert_eq!(code.short(), "Volume +");
    }

    #[test]
    fn transparent_is_all_zero() {
        assert_eq!(UsageCode::Transparent.bytes(), [0, 0, 0, 0]);
        assert_eq!(usage_label(), "transparente");
    }

    #[test]
    fn a_combo_round_trips_through_the_slot_and_the_two_forms() {
        let combo = KeyCombo::new(&[0x06, 0x04, 0x05]).unwrap();
        let code = UsageCode::combo(combo);
        assert_eq!(code.bytes(), [0x00, 0x06, 0x04, 0x05]);
        assert_eq!(code.short(), "C+A+B");
        assert!(code.full().contains("combo de 3 teclas"));
        assert!(code.full().contains("00 06 04 05"));
        assert_eq!(UsageCode::from_slot(KeySlot::Raw(code.bytes())), Some(code));
        assert_eq!(code.combo_draft().unwrap(), combo);

        // O combo de duas teclas contíguo (`[0, k1, k2, 0]`) volta do slot cru.
        let two = KeyCombo::new(&[0x04, 0x05]).unwrap();
        let code = UsageCode::combo(two);
        assert_eq!(code.bytes(), [0x00, 0x04, 0x05, 0x00]);
        assert_eq!(UsageCode::from_slot(KeySlot::Raw(code.bytes())), Some(code));
        assert_eq!(code.combo_draft().unwrap(), two);
        // Uma tecla só não é combo: o slot volta como HID comum.
        assert_eq!(
            UsageCode::from_slot(KeySlot::Hid { usage: 0x04 }),
            Some(UsageCode::Hid(0x04))
        );
        assert_eq!(
            UsageCode::Hid(0x04).combo_draft(),
            Err(ComboError::TooFew { got: 0 })
        );
    }

    #[test]
    fn an_advanced_key_keeps_its_four_bytes_through_the_draft() {
        let bytes = [0x0B, 0x02, 0x04, 20];
        let code = UsageCode::Advanced(bytes);
        assert_eq!(code.bytes(), bytes);
        assert_eq!(code.to_slot(), KeySlot::Raw(bytes));
        assert_eq!(code.short(), "DKS camada 2, alvo 0x04, 200 ms");
        assert!(code.full().contains("0b 02 04 14"), "{}", code.full());
        // O valor volta da placa para o mesmo rascunho, sem virar "cru".
        assert_eq!(UsageCode::from_slot(KeySlot::decode(bytes)), Some(code));
    }

    #[test]
    fn a_macro_binding_round_trips_and_keeps_its_playback_byte() {
        let code = UsageCode::Macro {
            mode: PlaybackMode::PRESS,
            index: 5,
        };
        assert_eq!(code.bytes(), [0x09, 0x02, 0x05, 0x00]);
        assert_eq!(code.to_slot(), KeySlot::Macro {
            mode: royuan_codec::keymap::MacroMode::Hold,
            index: 5,
        });
        assert_eq!(UsageCode::from_slot(KeySlot::decode(code.bytes())), Some(code));
        assert!(code.short().contains("press"), "{}", code.short());
    }

    fn usage_label() -> String {
        slot_label(KeySlot::decode([0, 0, 0, 0]))
    }

    #[test]
    fn decoding_names_the_shapes_the_editor_cannot_write() {
        assert_eq!(slot_label(KeySlot::decode([0x01, 0x01, 0, 0])), "mouse #1");
        assert_eq!(slot_label(KeySlot::decode([0x0A, 0x01, 0, 0])), "Fn");
        assert!(slot_label(KeySlot::decode([0x09, 0x00, 0x02, 0x00])).starts_with("macro 2"));
        assert!(slot_label(KeySlot::decode([0x77, 0x01, 0x02, 0x03])).starts_with("cru"));
        assert_eq!(
            slot_label(KeySlot::decode([0x00, 0x04, 0x00, 0x05])),
            "A+B"
        );
    }

    #[test]
    fn catalog_covers_every_group_the_task_asks_for() {
        let need = [
            "Letras", "Dígitos", "Modificadores", "Função", "Setas", "Mídia", "Navegação",
        ];
        for group in need {
            assert!(
                CATALOG.iter().any(|option| option.group == group),
                "grupo {group} ausente"
            );
        }
        assert!(CATALOG.len() >= 85, "catálogo curto: {}", CATALOG.len());
        // Every letter, digit, F-key, arrow and modifier is present exactly once.
        for usage in (0x04..=0x1Du8).chain(0x1E..=0x27).chain(0x3A..=0x45).chain(0x4F..=0x52).chain(0xE0..=0xE7) {
            let hits = CATALOG
                .iter()
                .filter(|option| option.code == UsageCode::Hid(usage))
                .count();
            assert_eq!(hits, 1, "usage {usage:#04x} aparece {hits} vez(es)");
        }
    }

    #[test]
    fn every_catalog_entry_encodes_and_decodes_to_itself() {
        for option in CATALOG {
            let back = KeySlot::decode(option.code.bytes());
            assert_eq!(
                UsageCode::from_slot(back),
                Some(option.code),
                "{} não sobreviveu ao encode/decode",
                option.label
            );
        }
    }

    #[test]
    fn the_keyboard_block_is_the_whole_standard_page() {
        let mut expected: Vec<u8> = Vec::new();
        expected.extend(0x04..=0xA4u8);
        expected.extend(0xB0..=0xDDu8);
        expected.extend(0xE0..=0xE7u8);
        let mut have: Vec<u8> = CATALOG
            .iter()
            .filter_map(|option| match option.code {
                UsageCode::Hid(usage) => Some(usage),
                _ => None,
            })
            .collect();
        have.sort_unstable();
        assert_eq!(have, expected, "página 0x07 completa e sem repetição");
        for usage in &have {
            assert!(
                (HID_USAGE_MIN..=HID_USAGE_MAX).contains(usage),
                "usage {usage:#04x} fora da faixa"
            );
            let back = KeySlot::decode(UsageCode::Hid(*usage).bytes());
            assert_eq!(UsageCode::from_slot(back), Some(UsageCode::Hid(*usage)));
        }
    }

    #[test]
    fn the_consumer_block_covers_the_vendor_keycodes() {
        // `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:45`, the
        // tag-3 entries of the vendor's `s0` keycode map.
        for (usage, label) in [
            (0x00B7u16, "Stop"),
            (0x018A, "Mail"),
            (0x0192, "Calculator"),
            (0x0194, "My Computer"),
            (0x0221, "Browser Search"),
            (0x0223, "Browser Home"),
            (0x0224, "Browser Back"),
            (0x0225, "Browser Forward"),
            (0x0226, "Browser Stop"),
            (0x0227, "Browser Refresh"),
            (0x022A, "Browser Favorites"),
            (0x0283, "Media Select"),
            (0x02A0, "Launchpad"),
            (0x029F, "Task View"),
            (0x006F, "Brightness +"),
            (0x0070, "Brightness -"),
        ] {
            let option = CATALOG
                .iter()
                .find(|option| option.code == UsageCode::Consumer(usage))
                .unwrap_or_else(|| panic!("consumer {usage:#06x} ({label}) ausente"));
            assert_eq!(option.code.short(), label);
            assert!((CONSUMER_USAGE_MIN..=CONSUMER_USAGE_MAX).contains(&usage));
            let back = KeySlot::decode(option.code.bytes());
            assert_eq!(UsageCode::from_slot(back), Some(option.code));
        }
    }

    #[test]
    fn a_usage_outside_its_page_is_refused() {
        assert_eq!(UsageCode::hid(0x04), Some(UsageCode::Hid(0x04)));
        assert_eq!(UsageCode::hid(0xE7), Some(UsageCode::Hid(0xE7)));
        assert_eq!(UsageCode::hid(0x03), None);
        assert_eq!(UsageCode::hid(0xE8), None);
        assert_eq!(UsageCode::consumer(0x006F), Some(UsageCode::Consumer(0x006F)));
        assert_eq!(UsageCode::consumer(0x005F), None);
        assert_eq!(UsageCode::consumer(0x0300), None);
        // O caminho de escrita da GUI usa os mesmos validadores.
        assert_eq!(crate::keyboard::parse_keycode("01"), None);
        assert_eq!(crate::keyboard::parse_keycode("e8"), None);
        assert_eq!(crate::keyboard::parse_keycode("32"), Some(UsageCode::Hid(0x32)));
        assert_eq!(
            crate::keyboard::parse_keycode("221"),
            Some(UsageCode::Consumer(0x0221))
        );
        assert_eq!(
            crate::keyboard::parse_keycode("0"),
            Some(UsageCode::Transparent)
        );
    }

    #[test]
    fn a_named_firmware_keycode_keeps_its_four_bytes_and_its_name() {
        let fn_key = keycodes::lookup("Fn").expect("Fn na tabela");
        let code = UsageCode::Keycode(fn_key);
        assert_eq!(code.bytes(), [0x0A, 0x01, 0x00, 0x00]);
        assert_eq!(code.to_slot(), KeySlot::Raw([0x0A, 0x01, 0x00, 0x00]));
        assert_eq!(code.short(), "Fn");
        assert_eq!(code.full(), "Fn (código 0a 01 00 00)");
        // O decode genérico chama isto de Special(Fn); o editor mantém o nome
        // da tabela, que é o que o operador escolheu.
        assert_eq!(
            UsageCode::from_slot(KeySlot::decode(code.bytes())),
            Some(code)
        );
        // Um valor cru que a tabela não nomeia continua sem expressão.
        assert_eq!(
            UsageCode::from_slot(KeySlot::Raw([0x0A, 0x19, 0x00, 0x00])),
            None
        );
    }

    #[test]
    fn the_extended_character_set_is_the_vendors_second_panel() {
        let options: Vec<&UsageOption> = extended_options().collect();
        assert!(options.len() > 60, "{} entradas", options.len());
        for wanted in ["Esc", "Backspace", "F1", "F12", "Direita", "Teclado 1", "LCtrl"] {
            assert!(
                options.iter().any(|option| option.label == wanted),
                "{wanted} falta no conjunto estendido"
            );
        }
        // Nenhuma letra, dígito ou símbolo: esses ficam nos caracteres básicos.
        assert!(!options.iter().any(|option| option.group == "Letras"));
        assert!(!options.iter().any(|option| option.group == "Símbolos"));
        assert_eq!(extended_options().count(), options.len());
    }
}

/// The modifier block of the HID usage page, in spec order. `0xE5` and `0xE7`
/// were swapped here, which is what made the keymap label a real Right Shift
/// as "RGui" while `keygrid.rs` called the same key Right Shift.
#[cfg(test)]
mod modifier_tests {
    use super::*;

    #[test]
    fn the_modifier_block_follows_hid_1_11() {
        for (usage, name) in [
            (0xE0u8, "LCtrl"),
            (0xE1, "LShift"),
            (0xE2, "LAlt"),
            (0xE3, "LGui"),
            (0xE4, "RCtrl"),
            (0xE5, "RShift"),
            (0xE6, "RAlt"),
            (0xE7, "RGui"),
        ] {
            assert_eq!(
                UsageCode::hid(usage).map(|code| code.short()).as_deref(),
                Some(name),
                "0x{usage:02X} não é {name}"
            );
        }
    }
}

