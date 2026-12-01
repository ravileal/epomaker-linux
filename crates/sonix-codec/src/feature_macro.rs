//! Family-B onboard macros: `04 19` init, `04 15` header, N × 64-byte data.
//!
//! The macro path exists on both documented boards but was never ported to
//! this crate. `parsiya/f108-pro` decompiled the vendor sender and published
//! the buffer layout, the event encoding and the packet sequence
//! (`ai-docs/macro-protocol.md`), while stating plainly that it was **not**
//! tried on hardware ("We documented the macro protocol but never implemented
//! or tried it", `:1-3`). Everything here is therefore a wire-format
//! transcription with fixtures, not a hardware-verified write path — see
//! `REPORT.md`.
//!
//! ## Packet sequence (`ai-docs/macro-protocol.md:150-163`)
//!
//! ```text
//! 04 19            macro init
//! 04 15            data header, byte 8 = number of 64-byte data packets
//! N × 64 bytes     the buffer below, padded, trailer 55 AA
//! 04 02            apply
//! ```
//!
//! 30 ms between the header and the data and between the data and the apply
//! (`:159`).
//!
//! ## Buffer layout (`:187-298`)
//!
//! ```text
//! 0..400      100 slots × 4 bytes: data offset as LE u16 at +0..2, +2..4 = 0
//!             empty slot = FF FF FF FF
//! 400..       per-macro blocks: LE u16 event count, 6 zero bytes, then
//!             event_count × 4-byte events
//! ```
//!
//! One event is `[delay_lo, delay_hi, code, flag]` (`:220-244`): `B0` key
//! down, `30` key up, `90` mouse down, `10` mouse up, `50` delay. Mouse
//! button codes on the wire are left `01`, right `04`, middle `02`
//! (`:246-253`), which is *not* the database order.
//!
//! The whole buffer is at most 3584 bytes and the USB sender refuses anything
//! where `(macro_count + event_count) × 8 > 2700` (`:144-148`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{ControlFrame, Trailer, PACKET_LEN};

/// Macro slots in the buffer header.
///
/// `ai-docs/macro-protocol.md:190-191` — "100 macro slots, 4 bytes each.
/// Supports up to 100 macros."
pub const MACRO_SLOTS: usize = 100;

/// Bytes per header slot.
pub const MACRO_SLOT_BYTES: usize = 4;

/// Bytes of the header area: 100 × 4 = 400 = 0x190.
pub const MACRO_HEADER_BYTES: usize = MACRO_SLOTS * MACRO_SLOT_BYTES;

/// Bytes per event.
pub const MACRO_EVENT_BYTES: usize = 4;

/// Zero padding between the event count and the first event.
pub const MACRO_BLOCK_PADDING: usize = 6;

/// Largest buffer the format allows: 3584 = 0xE00 (`:188`).
pub const MACRO_MAX_BYTES: usize = 3584;

/// Largest `(macros + events) × 8` the USB sender accepts: 2700 = 0xA8C
/// (`:144-148`).
pub const MACRO_USB_LIMIT: usize = 2700;

/// Smallest delay an event may carry; shorter delays are clamped.
/// `ai-docs/macro-protocol.md:277-282`.
pub const MACRO_MIN_DELAY_MS: u16 = 10;

/// Macro init command. `ai-docs/macro-protocol.md:154`.
pub const FEATURE_CMD_MACRO_INIT: u8 = 0x19;

/// Macro data-header command. `ai-docs/macro-protocol.md:155`.
pub const FEATURE_CMD_MACRO_DATA: u8 = 0x15;

/// Delay the document specifies around the data step.
/// `ai-docs/macro-protocol.md:159` — "30ms sleep between steps 2-3 and 3-4".
pub const MACRO_STEP_GAP_MS: u32 = 30;

/// Trailer of the padded buffer.
///
/// `ai-docs/macro-protocol.md:161-163` — "padded to a multiple of 64 bytes
/// with a `0x55 0xAA` trailer at the last 2 bytes", and the worked example at
/// `:297-298` prints `55 AA`. That is the opposite order from the remap
/// table's `AA 55` ([`crate::feature_keymap::FEATURE_REMAP_TRAILER`]) in the
/// same driver family, so it is preserved as documented and flagged as
/// unverified in `REPORT.md`.
pub const MACRO_TRAILER: Trailer = Trailer::A55Aa;

/// Mouse buttons, with the wire code each one gets.
///
/// `ai-docs/macro-protocol.md:246-253` — DB 1/2/3 → wire `01`/`04`/`02`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    /// Left button, wire code `01`.
    Left,
    /// Right button, wire code `04`.
    Right,
    /// Middle button, wire code `02`.
    Middle,
}

impl MouseButton {
    /// Wire code for this button.
    pub const fn wire_code(self) -> u8 {
        match self {
            MouseButton::Left => 0x01,
            MouseButton::Right => 0x04,
            MouseButton::Middle => 0x02,
        }
    }

    /// Decode a wire code.
    pub const fn from_wire(code: u8) -> Option<Self> {
        match code {
            0x01 => Some(MouseButton::Left),
            0x04 => Some(MouseButton::Right),
            0x02 => Some(MouseButton::Middle),
            _ => None,
        }
    }
}

/// Action flag of a key-down event. `ai-docs/macro-protocol.md:231-237`.
pub const FLAG_KEY_DOWN: u8 = 0xB0;
/// Action flag of a key-up event.
pub const FLAG_KEY_UP: u8 = 0x30;
/// Action flag of a mouse-button-down event.
pub const FLAG_MOUSE_DOWN: u8 = 0x90;
/// Action flag of a mouse-button-up event.
pub const FLAG_MOUSE_UP: u8 = 0x10;
/// Action flag of a delay event.
pub const FLAG_DELAY: u8 = 0x50;

/// One recorded step of a macro.
///
/// Key steps carry a USB HID keyboard usage code, *not* a Windows virtual-key
/// code: the vendor converts VK → HID before transmission
/// (`ai-docs/macro-protocol.md:255-270`) and that conversion is host-side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroStep {
    /// Key pressed.
    KeyDown(u8),
    /// Key released.
    KeyUp(u8),
    /// Mouse button pressed.
    MouseDown(MouseButton),
    /// Mouse button released.
    MouseUp(MouseButton),
    /// Delay before the next step, in milliseconds (clamped to ≥ 10).
    Delay(u16),
}

impl MacroStep {
    /// Four wire bytes.
    ///
    /// `ai-docs/macro-protocol.md:220-244,272-282`.
    pub fn to_bytes(self) -> [u8; MACRO_EVENT_BYTES] {
        match self {
            MacroStep::KeyDown(usage) => [0, 0, usage, FLAG_KEY_DOWN],
            MacroStep::KeyUp(usage) => [0, 0, usage, FLAG_KEY_UP],
            MacroStep::MouseDown(button) => [0, 0, button.wire_code(), FLAG_MOUSE_DOWN],
            MacroStep::MouseUp(button) => [0, 0, button.wire_code(), FLAG_MOUSE_UP],
            MacroStep::Delay(ms) => {
                let ms = ms.max(MACRO_MIN_DELAY_MS).to_le_bytes();
                [ms[0], ms[1], 0x00, FLAG_DELAY]
            }
        }
    }

    /// Parse four wire bytes.
    ///
    /// An unknown flag is an error rather than a guess: the four documented
    /// flags cover every event the vendor recorder can produce.
    pub fn from_bytes(bytes: [u8; MACRO_EVENT_BYTES]) -> Result<Self> {
        let [lo, hi, code, flag] = bytes;
        Ok(match flag {
            FLAG_KEY_DOWN => MacroStep::KeyDown(code),
            FLAG_KEY_UP => MacroStep::KeyUp(code),
            FLAG_DELAY => MacroStep::Delay(u16::from_le_bytes([lo, hi])),
            FLAG_MOUSE_DOWN | FLAG_MOUSE_UP => {
                let button = MouseButton::from_wire(code).ok_or(Error::OutOfRange {
                    field: "macro mouse button wire code",
                    value: u32::from(code),
                    max: 0x04,
                })?;
                if flag == FLAG_MOUSE_DOWN {
                    MacroStep::MouseDown(button)
                } else {
                    MacroStep::MouseUp(button)
                }
            }
            other => {
                return Err(Error::OutOfRange {
                    field: "macro event action flag",
                    value: u32::from(other),
                    max: u32::from(FLAG_KEY_DOWN),
                })
            }
        })
    }
}

/// One macro: an ordered list of steps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    /// Steps in playback order.
    pub steps: Vec<MacroStep>,
}

impl Macro {
    /// Build from steps.
    pub fn new(steps: Vec<MacroStep>) -> Self {
        Self { steps }
    }

    /// Bytes this macro occupies in the data area (8 + 4 × steps).
    pub fn block_bytes(&self) -> usize {
        2 + MACRO_BLOCK_PADDING + self.steps.len() * MACRO_EVENT_BYTES
    }
}

/// The 64-byte init packet (`04 19`, all other bytes zero).
///
/// `ai-docs/macro-protocol.md:152-156`.
pub fn macro_init_packet() -> [u8; PACKET_LEN] {
    ControlFrame::new(FEATURE_CMD_MACRO_INIT, 0, 0).into_bytes()
}

/// The 64-byte data header (`04 15`, packet count at byte 8).
///
/// `ai-docs/macro-protocol.md:155,161-163` — "The `04 15` header packet has
/// the data packet count at byte 8."
pub fn macro_data_header(packet_count: u8) -> [u8; PACKET_LEN] {
    ControlFrame::new(FEATURE_CMD_MACRO_DATA, 0, u16::from(packet_count)).into_bytes()
}

/// Serialize a macro list into the wire buffer, padded and trailer-ed.
///
/// The returned buffer is always a multiple of 64 bytes so
/// [`macro_packets`] can split it without a short final report.
pub fn encode_macros(macros: &[Macro]) -> Result<Vec<u8>> {
    if macros.len() > MACRO_SLOTS {
        return Err(Error::OutOfRange {
            field: "macro count",
            value: macros.len() as u32,
            max: MACRO_SLOTS as u32,
        });
    }
    let events: usize = macros.iter().map(|m| m.steps.len()).sum();
    let budget = (macros.len() + events) * 8;
    if budget > MACRO_USB_LIMIT {
        return Err(Error::OutOfRange {
            field: "macro wire budget (macros + events) * 8",
            value: budget as u32,
            max: MACRO_USB_LIMIT as u32,
        });
    }

    let mut buf = vec![0xFFu8; MACRO_HEADER_BYTES];
    let mut cursor = MACRO_HEADER_BYTES;
    for (i, mac) in macros.iter().enumerate() {
        if mac.steps.is_empty() {
            continue; // stays FF FF FF FF: "no recorded events"
        }
        if cursor > u16::MAX as usize {
            return Err(Error::OutOfRange {
                field: "macro data offset",
                value: cursor as u32,
                max: u32::from(u16::MAX),
            });
        }
        let at = i * MACRO_SLOT_BYTES;
        let offset = (cursor as u16).to_le_bytes();
        buf[at] = offset[0];
        buf[at + 1] = offset[1];
        buf[at + 2] = 0;
        buf[at + 3] = 0;

        let count = (mac.steps.len() as u16).to_le_bytes();
        buf.extend_from_slice(&count);
        buf.extend_from_slice(&[0u8; MACRO_BLOCK_PADDING]);
        for step in &mac.steps {
            buf.extend_from_slice(&step.to_bytes());
        }
        cursor = buf.len();
    }
    if buf.len() > MACRO_MAX_BYTES {
        return Err(Error::FrameTooLong {
            len: buf.len(),
            max: MACRO_MAX_BYTES,
        });
    }
    // Round up to a whole number of reports, then stamp the trailer.
    let padded = buf.len().div_ceil(PACKET_LEN) * PACKET_LEN;
    buf.resize(padded, 0x00);
    MACRO_TRAILER.write_at(&mut buf, padded - 2)?;
    Ok(buf)
}

/// Parse a wire buffer back into macros.
///
/// Slots flagged `FF FF FF FF` decode as empty macros, which keeps the list
/// length stable across a round trip.
pub fn decode_macros(buf: &[u8]) -> Result<Vec<Macro>> {
    if buf.len() < MACRO_HEADER_BYTES {
        return Err(Error::ShortBuffer {
            needed: MACRO_HEADER_BYTES,
            got: buf.len(),
        });
    }
    let mut out = Vec::new();
    for i in 0..MACRO_SLOTS {
        let at = i * MACRO_SLOT_BYTES;
        let slot = &buf[at..at + MACRO_SLOT_BYTES];
        if slot == [0xFF, 0xFF, 0xFF, 0xFF] {
            out.push(Macro::default());
            continue;
        }
        let offset = usize::from(u16::from_le_bytes([slot[0], slot[1]]));
        if offset < MACRO_HEADER_BYTES || offset + 2 > buf.len() {
            return Err(Error::OutOfRange {
                field: "macro data offset",
                value: offset as u32,
                max: buf.len() as u32,
            });
        }
        let count = usize::from(u16::from_le_bytes([buf[offset], buf[offset + 1]]));
        let start = offset + 2 + MACRO_BLOCK_PADDING;
        let end = start + count * MACRO_EVENT_BYTES;
        if end > buf.len() {
            return Err(Error::ShortBuffer {
                needed: end,
                got: buf.len(),
            });
        }
        let mut steps = Vec::with_capacity(count);
        for chunk in buf[start..end].chunks_exact(MACRO_EVENT_BYTES) {
            steps.push(MacroStep::from_bytes(
                chunk.try_into().expect("4-byte event"),
            )?);
        }
        out.push(Macro::new(steps));
        if i + 1 == MACRO_SLOTS {
            break;
        }
    }
    Ok(out)
}

/// Split a padded buffer into 64-byte data packets.
pub fn macro_packets(buf: &[u8]) -> Result<Vec<[u8; PACKET_LEN]>> {
    if buf.is_empty() || buf.len() % PACKET_LEN != 0 {
        return Err(Error::FrameTooLong {
            len: buf.len(),
            max: buf.len().div_ceil(PACKET_LEN) * PACKET_LEN,
        });
    }
    if buf.len() > MACRO_MAX_BYTES {
        return Err(Error::FrameTooLong {
            len: buf.len(),
            max: MACRO_MAX_BYTES,
        });
    }
    Ok(buf
        .chunks_exact(PACKET_LEN)
        .map(|c| c.try_into().expect("64-byte chunk"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_the_document() {
        assert_eq!(MACRO_HEADER_BYTES, 400, "0x190");
        assert_eq!(MACRO_SLOTS, 100);
        assert_eq!(MACRO_MAX_BYTES, 3584);
        assert_eq!(MACRO_USB_LIMIT, 2700);
        assert_eq!(MACRO_MIN_DELAY_MS, 10);
        assert_eq!(
            (FEATURE_CMD_MACRO_INIT, FEATURE_CMD_MACRO_DATA),
            (0x19, 0x15)
        );
    }

    #[test]
    fn the_documented_worked_example_is_reproduced_byte_for_byte() {
        // Two macros: macro 0 has A down / A up, macro 1 is empty
        // (ai-docs/macro-protocol.md:284-298).
        let macros = [
            Macro::new(vec![MacroStep::KeyDown(0x04), MacroStep::KeyUp(0x04)]),
            Macro::default(),
        ];
        let buf = encode_macros(&macros).unwrap();

        // Header: "00: 90 01 00 00    Macro 0: data at offset 0x0190 (400)"
        assert_eq!(&buf[..4], &[0x90, 0x01, 0x00, 0x00]);
        // "04: FF FF FF FF    Macro 1: no data"
        assert_eq!(&buf[4..8], &[0xFF, 0xFF, 0xFF, 0xFF]);
        // "190: 02 00 00 00 00 00 00 00    event_count = 2, padding"
        assert_eq!(
            &buf[400..408],
            &[0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
        );
        // "198: 00 00 04 B0                event 0: key down, HID 0x04 (A)"
        assert_eq!(&buf[408..412], &[0x00, 0x00, 0x04, 0xB0]);
        // "19C: 00 00 04 30                event 1: key up, HID 0x04 (A)"
        assert_eq!(&buf[412..416], &[0x00, 0x00, 0x04, 0x30]);
        // 408 bytes of content -> 7 reports -> trailer at 446..448.
        assert_eq!(buf.len(), 448);
        assert_eq!(&buf[446..], &[0x55, 0xAA]);
        assert!(buf[416..446].iter().all(|b| *b == 0));
    }

    #[test]
    fn the_documented_example_decodes_back() {
        let macros = [
            Macro::new(vec![MacroStep::KeyDown(0x04), MacroStep::KeyUp(0x04)]),
            Macro::default(),
        ];
        let buf = encode_macros(&macros).unwrap();
        let decoded = decode_macros(&buf).unwrap();
        assert_eq!(&decoded[..2], &macros[..]);
        // The remaining 98 slots are empty macros.
        assert_eq!(decoded.len(), MACRO_SLOTS);
        assert!(decoded[2..].iter().all(|m| m.steps.is_empty()));
    }

    #[test]
    fn full_round_trip_with_every_step_kind() {
        let macros = [
            Macro::new(vec![
                MacroStep::Delay(250),
                MacroStep::KeyDown(0x06),
                MacroStep::KeyDown(0xE0),
                MacroStep::KeyUp(0xE0),
                MacroStep::KeyUp(0x06),
                MacroStep::MouseDown(MouseButton::Right),
                MacroStep::MouseUp(MouseButton::Right),
                MacroStep::Delay(10),
            ]),
            Macro::new(vec![MacroStep::KeyDown(0x29)]),
            Macro::default(),
            Macro::new(vec![MacroStep::MouseDown(MouseButton::Middle)]),
        ];
        let buf = encode_macros(&macros).unwrap();
        let decoded = decode_macros(&buf).unwrap();
        assert_eq!(&decoded[..4], &macros[..]);
    }

    #[test]
    fn event_bytes_match_the_documented_flags() {
        assert_eq!(MacroStep::KeyDown(0x04).to_bytes(), [0, 0, 0x04, 0xB0]);
        assert_eq!(MacroStep::KeyUp(0x04).to_bytes(), [0, 0, 0x04, 0x30]);
        assert_eq!(
            MacroStep::MouseDown(MouseButton::Left).to_bytes(),
            [0, 0, 0x01, 0x90]
        );
        assert_eq!(
            MacroStep::MouseUp(MouseButton::Left).to_bytes(),
            [0, 0, 0x01, 0x10]
        );
        // "Byte 0: delay_ms low byte, Byte 1: high byte, Byte 2: 0x00,
        //  Byte 3: 0x50" (:275-280).
        assert_eq!(MacroStep::Delay(1000).to_bytes(), [0xE8, 0x03, 0x00, 0x50]);
    }

    #[test]
    fn mouse_wire_codes_are_not_the_database_order() {
        assert_eq!(MouseButton::Left.wire_code(), 0x01);
        assert_eq!(MouseButton::Right.wire_code(), 0x04);
        assert_eq!(MouseButton::Middle.wire_code(), 0x02);
        assert_eq!(MouseButton::from_wire(0x02), Some(MouseButton::Middle));
        assert_eq!(MouseButton::from_wire(0x03), None);
    }

    #[test]
    fn short_delays_are_clamped_to_ten_milliseconds() {
        assert_eq!(MacroStep::Delay(0).to_bytes(), [10, 0, 0x00, 0x50]);
        assert_eq!(MacroStep::Delay(9).to_bytes(), [10, 0, 0x00, 0x50]);
        assert_eq!(MacroStep::Delay(10).to_bytes(), [10, 0, 0x00, 0x50]);
        assert_eq!(MacroStep::Delay(11).to_bytes(), [11, 0, 0x00, 0x50]);
        // Clamping is deliberate, so a round trip of Delay(1) yields Delay(10).
        let step = MacroStep::from_bytes(MacroStep::Delay(1).to_bytes()).unwrap();
        assert_eq!(step, MacroStep::Delay(10));
    }

    #[test]
    fn unknown_event_flags_are_refused() {
        assert!(matches!(
            MacroStep::from_bytes([0, 0, 0x04, 0x70]),
            Err(Error::OutOfRange {
                field: "macro event action flag",
                ..
            })
        ));
        assert!(matches!(
            MacroStep::from_bytes([0, 0, 0x03, 0x90]),
            Err(Error::OutOfRange {
                field: "macro mouse button wire code",
                ..
            })
        ));
    }

    #[test]
    fn packet_sequence_matches_the_documented_shape() {
        let macros = [Macro::new(vec![
            MacroStep::KeyDown(0x04),
            MacroStep::KeyUp(0x04),
        ])];
        let buf = encode_macros(&macros).unwrap();
        let packets = macro_packets(&buf).unwrap();
        assert_eq!(packets.len(), 7);

        let init = macro_init_packet();
        assert_eq!(&init[..3], &[0x04, 0x19, 0x00]);
        assert!(init[3..].iter().all(|b| *b == 0));

        let header = macro_data_header(packets.len() as u8);
        assert_eq!(&header[..2], &[0x04, 0x15]);
        assert_eq!(header[8], 7, "packet count lives at byte 8");
        assert_eq!(header[9], 0);
        // The data packets are the buffer verbatim.
        assert_eq!(packets[0][0], 0x90);
        assert_eq!(packets[0][1], 0x01);
        assert_eq!(&packets[6][62..], &[0x55, 0xAA]);
    }

    #[test]
    fn more_than_hundred_macros_is_refused() {
        let many = vec![Macro::default(); MACRO_SLOTS + 1];
        assert!(matches!(
            encode_macros(&many),
            Err(Error::OutOfRange {
                field: "macro count",
                ..
            })
        ));
        assert!(encode_macros(&vec![Macro::default(); MACRO_SLOTS]).is_ok());
    }

    #[test]
    fn the_usb_size_budget_is_enforced() {
        // 100 macros x 8 = 800, so the room left is 2700 - 800 = 1900 bytes
        // of budget, i.e. 237 events (237 * 8 = 1896).
        let mut macros = vec![Macro::default(); MACRO_SLOTS];
        macros[0] = Macro::new(vec![MacroStep::KeyDown(0x04); 237]);
        assert_eq!(encode_macros(&macros).unwrap().len() % 64, 0);
        macros[0] = Macro::new(vec![MacroStep::KeyDown(0x04); 238]);
        assert!(matches!(
            encode_macros(&macros),
            Err(Error::OutOfRange {
                field: "macro wire budget (macros + events) * 8",
                ..
            })
        ));
    }

    #[test]
    fn the_usb_budget_binds_before_the_3584_byte_format_ceiling() {
        // The two limits are not independent: the budget allows at most
        // (2700 / 8) = 337 macros+events, i.e. 400 + 8 + 336 × 4 = 1752
        // bytes with a single macro. So a table that passes the budget can
        // never reach the 3584-byte format ceiling, and the ceiling is a
        // guard rather than a reachable branch of `encode_macros`.
        let biggest = [Macro::new(vec![MacroStep::KeyDown(0x04); 336])];
        let buf = encode_macros(&biggest).unwrap();
        assert_eq!(
            buf.len(),
            1792,
            "1752 bytes of content, rounded to 28 reports"
        );
        assert!(buf.len() < MACRO_MAX_BYTES);

        let over_budget = [Macro::new(vec![MacroStep::KeyDown(0x04); 800])];
        assert!(matches!(
            encode_macros(&over_budget),
            Err(Error::OutOfRange {
                field: "macro wire budget (macros + events) * 8",
                ..
            })
        ));
    }

    #[test]
    fn the_3584_byte_ceiling_is_still_checked_on_packet_split() {
        let oversized = vec![0u8; MACRO_MAX_BYTES + 64];
        assert_eq!(
            macro_packets(&oversized),
            Err(Error::FrameTooLong {
                len: MACRO_MAX_BYTES + 64,
                max: MACRO_MAX_BYTES
            })
        );
        assert_eq!(
            macro_packets(&vec![0u8; MACRO_MAX_BYTES]).unwrap().len(),
            56
        );
    }

    #[test]
    fn decode_refuses_a_truncated_buffer_and_a_bad_offset() {
        assert!(matches!(
            decode_macros(&[0u8; 399]),
            Err(Error::ShortBuffer {
                needed: 400,
                got: 399
            })
        ));
        let mut buf = vec![0u8; 512];
        // Slot 0 points at offset 0, which is inside the header.
        buf[0] = 0x00;
        buf[1] = 0x00;
        assert!(matches!(
            decode_macros(&buf),
            Err(Error::OutOfRange {
                field: "macro data offset",
                ..
            })
        ));
    }

    #[test]
    fn macro_packets_refuses_a_non_multiple_of_64() {
        assert!(macro_packets(&[]).is_err());
        assert!(macro_packets(&[0u8; 65]).is_err());
        assert_eq!(macro_packets(&[0u8; 64]).unwrap().len(), 1);
    }

    #[test]
    fn block_bytes_matches_the_formula() {
        let m = Macro::new(vec![MacroStep::KeyDown(0x04); 3]);
        assert_eq!(m.block_bytes(), 8 + 12);
    }
}
