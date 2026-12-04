//! O slot de 4 bytes, comum às três famílias de protocolo.
//!
//! O backup guarda slots **crus**: quatro bytes, em hexadecimal, sem interpretar
//! o significado. Isso é o que torna o formato independente de família — VIA
//! cabe dois bytes e o resto fica zero, Sonix usa os quatro sem que ninguém
//! tenha reconstruído a ordem lógica, ROYUAN usa o primeiro byte como tag. A
//! interpretação é uma função do `ProtocolVariant` gravado no arquivo
//! ([`Slot::describe`]), nunca uma suposição.
//!
//! No ROYUAN a conversão para o tipo do codec é exata nos dois sentidos:
//! `KeySlot::decode`/`encode` preservam os quatro bytes inclusive nos valores
//! que o codec não nomeia (`KeySlot::Raw`), então o backup nunca "conserta" um
//! byte que não entende.

use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};
use crate::hash::{hex_decode, hex_encode};
use crate::model::ProtocolVariant;

/// Bytes de um slot.
pub const SLOT_LEN: usize = 4;

/// Os 4 bytes de um slot, como o firmware os guarda.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Slot([u8; SLOT_LEN]);

impl Slot {
    /// Slot tudo-zero: `none` no ROYUAN, `KC_NO` no VIA.
    pub const NONE: Slot = Slot([0; SLOT_LEN]);

    pub const fn from_bytes(bytes: [u8; SLOT_LEN]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(self) -> [u8; SLOT_LEN] {
        self.0
    }

    /// `true` quando os quatro bytes são zero.
    pub fn is_empty(self) -> bool {
        self.0 == [0; SLOT_LEN]
    }

    /// Lê o slot do ROYUAN preservando bytes desconhecidos.
    pub fn from_royuan(slot: royuan_codec::KeySlot) -> Self {
        Self(slot.encode())
    }

    /// Devolve o slot ao tipo do codec ROYUAN (nunca perde informação).
    pub fn to_royuan(self) -> royuan_codec::KeySlot {
        royuan_codec::KeySlot::decode(self.0)
    }

    /// Slot VIA: keycode de 16 bits little-endian nos bytes 0..2, resto zero.
    pub fn from_via(keycode: via_codec::Keycode) -> Self {
        let [lo, hi] = keycode.to_buffer();
        Self([lo, hi, 0, 0])
    }

    /// Keycode VIA contido nos bytes 0..2.
    pub fn to_via(self) -> via_codec::Keycode {
        via_codec::Keycode::from_buffer([self.0[0], self.0[1]])
    }

    /// Atalho para o slot `Hid { usage }` do ROYUAN.
    pub fn from_hid(usage: u8) -> Self {
        Self::from_royuan(royuan_codec::KeySlot::Hid { usage })
    }

    /// Hexadecimal de 8 dígitos maiúsculos, como aparece no arquivo.
    pub fn to_hex(self) -> String {
        hex_encode(&self.0)
    }

    /// Lê hexadecimal de 8 dígitos (qualquer caixa).
    pub fn from_hex(text: &str) -> Result<Self> {
        let bytes = hex_decode(text).filter(|b| b.len() == SLOT_LEN);
        match bytes {
            Some(bytes) => {
                let mut out = [0u8; SLOT_LEN];
                out.copy_from_slice(&bytes);
                Ok(Self(out))
            }
            None => Err(Error::InvalidHex {
                field: "slot",
                value: text.to_string(),
                expected: SLOT_LEN * 2,
            }),
        }
    }

    /// Nome legível do que o slot faz **na família declarada no backup**.
    ///
    /// Não adivinha: um slot `09010000` é `macro Repeat #1` no ROYUAN e um
    /// keycode `0x0109` no VIA, então o variant entra como argumento.
    pub fn describe(self, variant: ProtocolVariant) -> String {
        if self.is_empty() {
            return "none".to_string();
        }
        match variant {
            ProtocolVariant::RoyuanYc500 | ProtocolVariant::RoyuanGen2 => match self.to_royuan() {
                royuan_codec::KeySlot::None => "none".to_string(),
                royuan_codec::KeySlot::Hid { usage } => format!("hid 0x{usage:02X}"),
                royuan_codec::KeySlot::Combo { first, second } => {
                    format!("combo 0x{first:02X}+0x{second:02X}")
                }
                royuan_codec::KeySlot::MouseButton { button } => format!("mouse {button}"),
                royuan_codec::KeySlot::Consumer { usage } => {
                    format!("consumer 0x{usage:04X}")
                }
                royuan_codec::KeySlot::Macro { mode, index } => {
                    format!("macro {mode:?} #{index}")
                }
                royuan_codec::KeySlot::Special(special) => format!("special {special:?}"),
                royuan_codec::KeySlot::SnapKey { number, keycode } => {
                    format!("snapkey group {number} key 0x{keycode:02X}")
                }
                royuan_codec::KeySlot::Mds { number, keycode } => {
                    format!("mds group {number} key 0x{keycode:02X}")
                }
                royuan_codec::KeySlot::Raw(_) => format!("raw {}", self.to_hex()),
            },
            ProtocolVariant::Via => format!("via {}", self.to_via()),
            ProtocolVariant::Ruilianwei => format!("rlw slot {}", self.to_hex()),
            // A ordem lógica da tabela de 4 bytes do Sonix nunca foi
            // reconstruída upstream: nomear seria inventar.
            ProtocolVariant::Sonix => format!("sonix slot {}", self.to_hex()),
        }
    }
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slot({})", self.to_hex())
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Slot {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

struct SlotVisitor;

impl Visitor<'_> for SlotVisitor {
    type Value = Slot;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("8 dígitos hexadecimais (4 bytes)")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Slot, E> {
        Slot::from_hex(value).map_err(E::custom)
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Slot, D::Error> {
        deserializer.deserialize_str(SlotVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip_is_exact_for_every_byte_pattern() {
        let mut seed: u32 = 0x1234_5678;
        for _ in 0..4096 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let bytes = seed.to_le_bytes();
            let slot = Slot::from_bytes(bytes);
            assert_eq!(slot.to_hex().len(), 8);
            assert_eq!(Slot::from_hex(&slot.to_hex()).unwrap(), slot);
            assert_eq!(Slot::from_hex(&slot.to_hex().to_lowercase()).unwrap(), slot);
        }
    }

    #[test]
    fn royuan_conversion_never_loses_a_byte() {
        // Inclui valores que o codec não nomeia (Raw), combos e tags altas.
        let cases = [
            [0x00, 0x00, 0x00, 0x00],
            [0x00, 0x00, 0x04, 0x00],
            [0x00, 0x02, 0x00, 0x03],
            [0x09, 0x01, 0x07, 0x00],
            [0x0A, 0x11, 0x00, 0x00],
            [0xDE, 0xAD, 0xBE, 0xEF],
            [0x03, 0x01, 0x02, 0x03],
        ];
        for bytes in cases {
            let slot = Slot::from_bytes(bytes);
            assert_eq!(Slot::from_royuan(slot.to_royuan()), slot, "{bytes:02X?}");
        }
    }

    #[test]
    fn via_slot_keeps_keycode_and_pads_with_zero() {
        let slot = Slot::from_via(via_codec::Keycode::new(0x04A1));
        assert_eq!(slot.bytes(), [0xA1, 0x04, 0x00, 0x00]);
        assert_eq!(slot.to_via().raw(), 0x04A1);
        assert!(Slot::from_via(via_codec::Keycode::NO).is_empty());
    }

    #[test]
    fn describe_depends_on_the_declared_family() {
        let slot = Slot::from_bytes([0x09, 0x01, 0x07, 0x00]);
        assert_eq!(
            slot.describe(ProtocolVariant::RoyuanGen2),
            "macro Toggle #7"
        );
        assert_eq!(slot.describe(ProtocolVariant::Via), "via 0x0109");
        assert_eq!(slot.describe(ProtocolVariant::Sonix), "sonix slot 09010700");
        assert_eq!(Slot::NONE.describe(ProtocolVariant::Via), "none");
        assert_eq!(
            Slot::from_hid(0x29).describe(ProtocolVariant::RoyuanYc500),
            "hid 0x29"
        );
    }

    #[test]
    fn malformed_hex_is_rejected_with_the_field_name() {
        for bad in ["", "00", "0004000", "00040G00", "0004000000"] {
            match Slot::from_hex(bad) {
                Err(Error::InvalidHex {
                    field, expected, ..
                }) => {
                    assert_eq!(field, "slot");
                    assert_eq!(expected, 8);
                }
                other => panic!("{bad:?} deveria falhar, veio {other:?}"),
            }
        }
    }
}
