//! Curated HID usage catalog and the labels the UI shows for a slot.
//!
//! Four kinds of value are offered for editing: a plain HID keyboard usage
//! (`0x04..=0xE7`), a 16-bit consumer usage for media keys, an all-zero
//! "transparent" slot, and — since the keycode picker landed — one of the 126
//! named firmware keycodes of [`royuan_codec::keycodes`]. Everything else the
//! firmware may hold (macros, combos, unnamed raw values) is *decoded* for
//! display; the editor writes the 4 bytes it can name and refuses the rest
//! instead of fabricating a value the proven path never carried.

use royuan_codec::keycodes::{self, Keycode};
use royuan_codec::keymap::KeySlot;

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
        }
    }

    pub fn bytes(self) -> [u8; 4] {
        self.to_slot().encode()
    }

    /// Short label used on a key cap.
    pub fn short(self) -> String {
        match self {
            UsageCode::Transparent => "transparente".to_string(),
            UsageCode::Hid(usage) => hid_name(usage)
                .map(str::to_string)
                .unwrap_or_else(|| format!("HID {usage:#04x}")),
            UsageCode::Consumer(usage) => consumer_name(usage)
                .map(str::to_string)
                .unwrap_or_else(|| format!("cons {usage:#06x}")),
            UsageCode::Keycode(keycode) => keycode.name.to_string(),
            UsageCode::Advanced(bytes) => crate::advanced_form::short_label(bytes),
        }
    }

    /// Label with the code, for the editor list and the detail panel.
    pub fn full(self) -> String {
        match self {
            UsageCode::Transparent => "transparente (00 00 00 00)".to_string(),
            UsageCode::Hid(usage) => format!("{} (HID {usage:#04x})", self.short()),
            UsageCode::Consumer(usage) => format!("{} (consumer {usage:#06x})", self.short()),
            UsageCode::Keycode(keycode) => format!(
                "{} (código {:02x} {:02x} {:02x} {:02x})",
                keycode.name, keycode.bytes[0], keycode.bytes[1], keycode.bytes[2], keycode.bytes[3]
            ),
            UsageCode::Advanced(bytes) => crate::advanced_form::full_label(bytes),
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
                    // DKS/MT/TGL não estão na tabela de 126 nomes: quem os
                    // reconhece é o layout de tecla avançada do codec.
                    keycodes::AdvancedKey::decode(bytes)
                        .ok()
                        .map(|_| UsageCode::Advanced(bytes))
                }),
            other => keycodes::by_bytes(other.encode()).map(UsageCode::Keycode),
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
    // ---------------------------------------------------------------- letras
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
    // --------------------------------------------------------------- dígitos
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
    // ------------------------------------------------------------- símbolos
    hid("Símbolos", "-", 0x2D),
    hid("Símbolos", "=", 0x2E),
    hid("Símbolos", "[", 0x2F),
    hid("Símbolos", "]", 0x30),
    hid("Símbolos", "\\", 0x31),
    hid("Símbolos", ";", 0x33),
    hid("Símbolos", "'", 0x34),
    hid("Símbolos", "`", 0x35),
    hid("Símbolos", ",", 0x36),
    hid("Símbolos", ".", 0x37),
    hid("Símbolos", "/", 0x38),
    // ---------------------------------------------------------- navegação
    hid("Navegação", "Esc", 0x29),
    hid("Navegação", "Enter", 0x28),
    hid("Navegação", "Backspace", 0x2A),
    hid("Navegação", "Tab", 0x2B),
    hid("Navegação", "Space", 0x2C),
    hid("Navegação", "Caps Lock", 0x39),
    hid("Navegação", "Print Screen", 0x46),
    hid("Navegação", "Scroll Lock", 0x47),
    hid("Navegação", "Pause", 0x48),
    hid("Navegação", "Menu", 0x65),
    hid("Navegação", "Insert", 0x49),
    hid("Navegação", "Home", 0x4A),
    hid("Navegação", "PgUp", 0x4B),
    hid("Navegação", "Delete", 0x4C),
    hid("Navegação", "End", 0x4D),
    hid("Navegação", "PgDn", 0x4E),
    // ---------------------------------------------------------- modificadores
    hid("Modificadores", "LCtrl", 0xE0),
    hid("Modificadores", "LShift", 0xE1),
    hid("Modificadores", "LAlt", 0xE2),
    hid("Modificadores", "LGui", 0xE3),
    hid("Modificadores", "RCtrl", 0xE4),
    hid("Modificadores", "RGui", 0xE5),
    hid("Modificadores", "RAlt", 0xE6),
    hid("Modificadores", "RShift", 0xE7),
    // ------------------------------------------------------------- função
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
    // ---------------------------------------------------------------- setas
    hid("Setas", "Direita", 0x4F),
    hid("Setas", "Esquerda", 0x50),
    hid("Setas", "Baixo", 0x51),
    hid("Setas", "Cima", 0x52),
    // ---------------------------------------------------------------- mídia
    media("Mídia", "Volume +", 0x00E9),
    media("Mídia", "Volume -", 0x00EA),
    media("Mídia", "Mudo", 0x00E2),
    media("Mídia", "Play/Pause", 0x00CD),
    media("Mídia", "Faixa seguinte", 0x00B5),
    media("Mídia", "Faixa anterior", 0x00B6),
];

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
        KeySlot::None => "transparente".to_string(),
        KeySlot::Hid { usage } => UsageCode::Hid(usage).short(),
        KeySlot::Combo { first, second } => {
            format!("{}+{}", UsageCode::Hid(first).short(), UsageCode::Hid(second).short())
        }
        KeySlot::MouseButton { button } => format!("mouse #{button}"),
        KeySlot::Consumer { usage } => UsageCode::Consumer(usage).short(),
        KeySlot::Macro { mode, index } => format!("macro {index} ({mode:?})"),
        KeySlot::Special(special) => format!("{special:?}"),
        KeySlot::Raw(bytes) => format!(
            "cru {:02x} {:02x} {:02x} {:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3]
        ),
    }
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
}
