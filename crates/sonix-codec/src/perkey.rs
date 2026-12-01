//! Per-key colour: two wire shapes plus the paged upload plan.
//!
//! **Family A** — 512-byte map, 128 LEDs × `[ledId, R, G, B]`, sent with
//! `SET_CUSTOM_LED_DATA` (36) over the 56-byte multi-chunk framing
//! (`crates/ak820-protocol/src/commands/per_key_rgb.rs:1-21`,
//! `re/vendor/bundle.pretty.js:102020-102035`).
//!
//! **Family B** — 576-byte bank, 144 slots × `[index, R, G, B]` at
//! `index * 4`, nine **raw** 64-byte feature reports under `04 23` with
//! subcommand 9, no per-block header
//! (`docs/PER-KEY-RGB.md:59-69`, `legacy_rgb.rs:167-176`).
//!
//! **96-key boards** carry a 384-byte map (96 × 4). Split at the documented
//! 56-byte payload boundary that becomes **seven pages** of 56 bytes, the last
//! one short (`docs/HANDOFF.md:171-172`: "8-byte header + 56-byte payload
//! chunk … `ceil(content_size / 56)`"). Uploads are paced: the vendor's
//! `cmd_delaytime` is 35 ms and a page written back-to-back is dropped
//! (`docs/PER-KEY-RGB.md:41-49`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{ControlFrame, Trailer, WebFrame, PAYLOAD_PER_PACKET, PACKET_LEN};
use crate::lighting::Rgb;
use crate::transport::{HidTransport, Pacing};

/// LEDs in the family-A map (512 / 4).
pub const WEB_LED_COUNT: usize = 128;

/// Bytes of the family-A map.
pub const WEB_MAP_BYTES: usize = 512;

/// Slots in the family-B bank (576 / 4).
///
/// `legacy_rgb.rs:64` — 576-byte bank; `pkg/aula/perkey.go:7` — "576 bytes:
/// 144 slots × 4 bytes".
pub const FEATURE_BANK_SLOTS: usize = 144;

/// Bytes of the family-B bank.
pub const FEATURE_BANK_BYTES: usize = 576;

/// 64-byte reports the family-B bank is sent as.
///
/// `docs/PER-KEY-RGB.md:63` — "Nine **raw** 64-byte feature payloads, without
/// packet headers or block IDs."
pub const FEATURE_BANK_BLOCKS: usize = FEATURE_BANK_BYTES / PACKET_LEN;

/// LEDs on a 96-key board.
pub const KEY_96_LEDS: usize = 96;

/// Bytes of a 96-key per-key map (96 × 4).
pub const KEY_96_MAP_BYTES: usize = KEY_96_LEDS * 4;

/// Pages needed for the 96-key map at 56 bytes each: 384 → 7.
pub const KEY_96_COLOR_PAGES: usize = KEY_96_MAP_BYTES.div_ceil(PAYLOAD_PER_PACKET);

/// Bytes per LED entry: `[index, R, G, B]`.
pub const ENTRY_BYTES: usize = 4;

/// `SET_CUSTOM_LED_DATA` on family A.
///
/// `docs/PROTOCOL.md:110`.
pub const WEB_CMD_SET_CUSTOM_LED: u8 = 36;

/// `GET_CUSTOM_LED_DATA` on family A.
///
/// `docs/PROTOCOL.md:102` — reads 512 bytes back (multi-chunk).
pub const WEB_CMD_GET_CUSTOM_LED: u8 = 20;

/// Family-B colour-bank preamble command (`04 23`).
///
/// `docs/PER-KEY-RGB.md:61-62` — "`04 23`, byte 8 = 9 (RGB bank preamble)".
pub const FEATURE_CMD_COLOR_BANK: u8 = 0x23;

/// Subcommand byte for the RGB bank session.
pub const FEATURE_BANK_SUBCOMMAND: u16 = 9;

/// Subcommand byte for the lighting mode session (byte 8 = 1).
pub const FEATURE_LIGHTING_SUBCOMMAND: u16 = 1;

/// Mode byte that selects the stored custom bank.
///
/// `docs/PER-KEY-RGB.md:55-56` — "Raw mode data: byte 0 = `80`, byte 9 =
/// brightness 0–5, bytes 14–15 = `AA 55`".
pub const FEATURE_CUSTOM_MODE: u8 = 0x80;

/// Which vendor build produced the bank, because they disagree on the
/// trailing two bytes.
///
/// `legacy_rgb.rs:88` writes `AA 55` at 574–575 for the AK820 ANSI 800A;
/// `pkg/aula/perkey.go:224-225` writes `55 AA` at the same offsets for the
/// F108 Pro. Both are hardware-confirmed on their own board, so the choice
/// belongs to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BankFlavour {
    /// `ak820pro-modder` / vespovios ANSI 800A: `AA 55` at 574–575.
    Ak820Ansi,
    /// Aula / Epomaker F108 Pro vendor driver: `55 AA` at 574–575.
    AulaF108,
}

impl BankFlavour {
    /// Delimiter bytes for this flavour.
    pub const fn trailer(self) -> Trailer {
        match self {
            BankFlavour::Ak820Ansi => Trailer::Aa55,
            BankFlavour::AulaF108 => Trailer::A55Aa,
        }
    }
}

/// One LED's colour, addressed by the firmware's `light_index`.
///
/// `docs/PER-KEY-RGB.md:66-72` — "Each mapped LED uses four bytes at
/// `light_index * 4`: `[light_index, R, G, B]`. LED indices come from the
/// vendor's ANSI layout and are one-based with row gaps."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyColor {
    /// Firmware light index (1-based on the AK820 ANSI table).
    pub light_index: u8,
    /// Colour.
    pub rgb: Rgb,
}

impl KeyColor {
    /// Build an entry.
    pub const fn new(light_index: u8, rgb: Rgb) -> Self {
        Self { light_index, rgb }
    }
}

/// Encode the family-A 512-byte map. `colors` is positional: entry `i` is LED
/// `i`, and the encoder writes the index byte itself.
///
/// `re/vendor/bundle.pretty.js:102020-102033`:
/// ```js
/// r[t] = e, r[t + 1] = i.red, r[t + 2] = i.green, r[t + 3] = i.blue
/// ```
pub fn encode_web_map(colors: &[Rgb]) -> Result<[u8; WEB_MAP_BYTES]> {
    if colors.len() != WEB_LED_COUNT {
        return Err(Error::OutOfRange {
            field: "family-A LED count",
            value: colors.len() as u32,
            max: WEB_LED_COUNT as u32,
        });
    }
    let mut out = [0u8; WEB_MAP_BYTES];
    for (i, color) in colors.iter().enumerate() {
        let off = i * ENTRY_BYTES;
        out[off] = i as u8;
        out[off + 1] = color.r;
        out[off + 2] = color.g;
        out[off + 3] = color.b;
    }
    Ok(out)
}

/// Decode the family-A map back into positional colours.
pub fn decode_web_map(map: &[u8]) -> Result<Vec<Rgb>> {
    if map.len() < WEB_MAP_BYTES {
        return Err(Error::ShortBuffer {
            needed: WEB_MAP_BYTES,
            got: map.len(),
        });
    }
    Ok(map[..WEB_MAP_BYTES]
        .chunks_exact(ENTRY_BYTES)
        .map(|e| Rgb::new(e[1], e[2], e[3]))
        .collect())
}

/// Encode a 384-byte map for a 96-key board. Entries outside 1..=96 and the
/// trailer region are ignored, matching the vendor encoder's bounds check
/// (`pkg/aula/perkey.go:212-222`).
pub fn encode_96_map(colors: &[KeyColor]) -> Result<[u8; KEY_96_MAP_BYTES]> {
    let mut out = [0u8; KEY_96_MAP_BYTES];
    for kc in colors {
        let index = usize::from(kc.light_index);
        if index == 0 || index >= KEY_96_LEDS {
            continue;
        }
        let off = index * ENTRY_BYTES;
        out[off..off + ENTRY_BYTES].copy_from_slice(&[
            kc.light_index,
            kc.rgb.r,
            kc.rgb.g,
            kc.rgb.b,
        ]);
    }
    Ok(out)
}

/// Encode the family-B 576-byte bank and its trailing delimiter.
///
/// Indices 0 and ≥ 144, and any entry that would overwrite bytes 574–575, are
/// skipped: the bank is 574 bytes of colour data plus a two-byte delimiter.
pub fn encode_feature_bank(
    colors: &[KeyColor],
    flavour: BankFlavour,
) -> Result<[u8; FEATURE_BANK_BYTES]> {
    let mut out = [0u8; FEATURE_BANK_BYTES];
    let payload_end = FEATURE_BANK_BYTES - 2;
    for kc in colors {
        let index = usize::from(kc.light_index);
        if index == 0 || index >= FEATURE_BANK_SLOTS {
            continue;
        }
        let off = index * ENTRY_BYTES;
        if off + ENTRY_BYTES > payload_end {
            continue;
        }
        out[off..off + ENTRY_BYTES].copy_from_slice(&[
            kc.light_index,
            kc.rgb.r,
            kc.rgb.g,
            kc.rgb.b,
        ]);
    }
    flavour.trailer().write_at(&mut out, payload_end)?;
    Ok(out)
}

/// Decode the family-B bank, ignoring the delimiter.
///
/// Entry `i` is LED `i`; the first byte of the entry repeats that index on the
/// wire (`[light_index, R, G, B]` at `light_index * 4`). Indices are
/// **one-based** with row gaps (`docs/PER-KEY-RGB.md:66-72`;
/// `feature_keymap.rs:188` — "same as `key_index` on this board"), so slot 0 is
/// reserved and carries no LED — the vendor's 576-byte key table says the same
/// (`ai-docs/key-remap-protocol.md:58` — "slot 0 — não usado, sempre zero").
/// Emitting a `KeyColor` with `light_index: 0` there would make the encoder
/// drop it again (it skips index 0), silently losing the entry on a
/// decode-then-encode round-trip; slot 0 is skipped instead.
pub fn decode_feature_bank(bank: &[u8]) -> Result<Vec<KeyColor>> {
    if bank.len() < FEATURE_BANK_BYTES {
        return Err(Error::ShortBuffer {
            needed: FEATURE_BANK_BYTES,
            got: bank.len(),
        });
    }
    let mut out = Vec::new();
    for (i, entry) in bank[..FEATURE_BANK_BYTES - 2]
        .chunks_exact(ENTRY_BYTES)
        .enumerate()
    {
        if i == 0 {
            continue;
        }
        if entry[0] == 0 && entry[1..] == [0, 0, 0] {
            continue;
        }
        out.push(KeyColor::new(
            i as u8,
            Rgb::new(entry[1], entry[2], entry[3]),
        ));
    }
    Ok(out)
}

/// The mode data packet that selects the stored bank (`80`, brightness 0–5).
///
/// `docs/PER-KEY-RGB.md:55-57`; `legacy_rgb.rs:120-134`.
pub fn custom_mode_packet(brightness: u8) -> Result<[u8; PACKET_LEN]> {
    if brightness > crate::lighting::MAX_BRIGHTNESS {
        return Err(Error::OutOfRange {
            field: "custom RGB brightness",
            value: u32::from(brightness),
            max: u32::from(crate::lighting::MAX_BRIGHTNESS),
        });
    }
    let mut p = ControlFrame::zeroed();
    p.set(0, FEATURE_CUSTOM_MODE)?;
    p.set(9, brightness)?;
    Trailer::feature_lighting().write_at(&mut p.0, 14)?;
    Ok(p.into_bytes())
}

/// One 56-byte page of a colour map, as it goes into an `AA` frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorPage {
    /// Page number, 0-based.
    pub index: u16,
    /// Byte address inside the map (`index * 56`).
    pub address: u16,
    /// 1–56 bytes of map data.
    pub bytes: Vec<u8>,
    /// Whether this is the final page (sets the last-packet flag).
    pub last: bool,
}

/// The page sequence for one map upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorPagePlan {
    /// Pages in send order.
    pub pages: Vec<ColorPage>,
    /// Total map length the plan covers.
    pub total_bytes: usize,
}

impl ColorPagePlan {
    /// Number of pages.
    pub fn count(&self) -> usize {
        self.pages.len()
    }

    /// Build the `AA` frames for these pages.
    pub fn frames(&self, cmd: u8) -> Result<Vec<WebFrame>> {
        self.pages
            .iter()
            .map(|p| WebFrame::new(cmd, p.bytes.len() as u8, p.address, &p.bytes, p.last))
            .collect()
    }
}

/// Split a map into 56-byte pages without padding: the last page is short and
/// carries the exact remaining length, because the frame's byte 2 is the
/// payload byte count (`docs/PROTOCOL.md:68-69`).
pub fn color_page_plan(map: &[u8]) -> Result<ColorPagePlan> {
    if map.is_empty() {
        return Err(Error::FrameTooLong {
            len: 0,
            max: PAYLOAD_PER_PACKET,
        });
    }
    if map.len() > u16::MAX as usize {
        return Err(Error::FrameTooLong {
            len: map.len(),
            max: u16::MAX as usize,
        });
    }
    let total = map.len().div_ceil(PAYLOAD_PER_PACKET);
    let pages = map
        .chunks(PAYLOAD_PER_PACKET)
        .enumerate()
        .map(|(i, chunk)| ColorPage {
            index: i as u16,
            address: (i * PAYLOAD_PER_PACKET) as u16,
            bytes: chunk.to_vec(),
            last: i + 1 == total,
        })
        .collect();
    Ok(ColorPagePlan {
        pages,
        total_bytes: map.len(),
    })
}

/// Report from [`upload_color_pages`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorUploadReport {
    /// Pages written and drained.
    pub pages_sent: usize,
}

/// Write a paged colour map through the transport, pacing every page.
///
/// Pacing is not optional: `docs/PER-KEY-RGB.md:44-49` records a SAVE being
/// rejected when only the read-side delay was applied, and
/// `docs/MACOS-800A.md:57-59` records the final `04 02` being refused without
/// the 35 ms pre-write delay. Set-replies are drained and their content
/// ignored, as `device.rs:534-539` does ("Ignore errors: some firmwares don't
/// respond to SET ops").
pub fn upload_color_pages<T: HidTransport>(
    transport: &mut T,
    cmd: u8,
    plan: &ColorPagePlan,
    pacing: &Pacing,
) -> Result<ColorUploadReport> {
    let frames = plan.frames(cmd)?;
    let mut drained = [0u8; PACKET_LEN];
    for frame in &frames {
        transport.sleep_ms(pacing.pre_write_ms);
        transport.set_feature_report(frame.as_bytes())?;
        transport.sleep_ms(pacing.post_write_ms);
        let _ = transport.get_feature_report(&mut drained);
    }
    Ok(ColorUploadReport {
        pages_sent: frames.len(),
    })
}

/// Family-B bank upload: nine raw reports, no header, paced.
///
/// `docs/PER-KEY-RGB.md:59-64` and `legacy_rgb.rs:167-176`. The caller still
/// owns the `04 18` / `04 23` / `04 02` / `04 F0` session framing, because
/// [`crate::session::FeatureSession`] validates those replies.
pub fn feature_bank_blocks(bank: &[u8; FEATURE_BANK_BYTES]) -> [&[u8]; FEATURE_BANK_BLOCKS] {
    let mut blocks: [&[u8]; FEATURE_BANK_BLOCKS] = [&bank[..PACKET_LEN]; FEATURE_BANK_BLOCKS];
    for (i, block) in blocks.iter_mut().enumerate() {
        let start = i * PACKET_LEN;
        *block = &bank[start..start + PACKET_LEN];
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_map_writes_the_index_byte_itself() {
        let mut colors = vec![Rgb::BLACK; WEB_LED_COUNT];
        colors[39] = Rgb::new(255, 0, 0); // W on the ANSI table
        colors[56] = Rgb::new(0, 255, 0); // A
        let map = encode_web_map(&colors).unwrap();
        assert_eq!(&map[39 * 4..39 * 4 + 4], &[39, 255, 0, 0]);
        assert_eq!(&map[56 * 4..56 * 4 + 4], &[56, 0, 255, 0]);
        assert_eq!(decode_web_map(&map).unwrap()[39], Rgb::new(255, 0, 0));
    }

    #[test]
    fn web_map_requires_exactly_128_entries() {
        assert!(encode_web_map(&vec![Rgb::BLACK; 127]).is_err());
        assert!(encode_web_map(&vec![Rgb::BLACK; 129]).is_err());
    }

    #[test]
    fn ninety_six_map_is_384_bytes_and_seven_pages() {
        let colors = [KeyColor::new(96 - 1, Rgb::new(1, 2, 3))];
        let map = encode_96_map(&colors).unwrap();
        assert_eq!(map.len(), 384);
        assert_eq!(&map[95 * 4..95 * 4 + 4], &[95, 1, 2, 3]);

        let plan = color_page_plan(&map).unwrap();
        assert_eq!(plan.count(), 7);
        assert_eq!(KEY_96_COLOR_PAGES, 7);
        let lens: Vec<usize> = plan.pages.iter().map(|p| p.bytes.len()).collect();
        assert_eq!(lens, vec![56, 56, 56, 56, 56, 56, 48]);
        let addrs: Vec<u16> = plan.pages.iter().map(|p| p.address).collect();
        assert_eq!(addrs, vec![0, 56, 112, 168, 224, 280, 336]);
        assert_eq!(
            plan.pages.iter().filter(|p| p.last).count(),
            1,
            "only the last page commits"
        );
        assert!(plan.pages[6].last);
    }

    #[test]
    fn ninety_six_map_ignores_index_zero_and_out_of_range() {
        let colors = [
            KeyColor::new(0, Rgb::new(9, 9, 9)),
            KeyColor::new(96, Rgb::new(9, 9, 9)),
            KeyColor::new(1, Rgb::new(4, 5, 6)),
        ];
        let map = encode_96_map(&colors).unwrap();
        assert_eq!(&map[..8], &[0, 0, 0, 0, 1, 4, 5, 6]);
    }

    #[test]
    fn feature_bank_uses_index_times_four_and_keeps_reserved_space_zero() {
        let colors = [
            KeyColor::new(39, Rgb::new(255, 0, 0)), // W
            KeyColor::new(56, Rgb::new(0, 255, 0)), // A
            KeyColor::new(57, Rgb::new(0, 0, 255)), // S
            KeyColor::new(58, Rgb::new(255, 255, 0)), // D
        ];
        let bank = encode_feature_bank(&colors, BankFlavour::Ak820Ansi).unwrap();
        assert_eq!(&bank[39 * 4..39 * 4 + 4], &[39, 255, 0, 0]);
        assert_eq!(&bank[58 * 4..58 * 4 + 4], &[58, 255, 255, 0]);
        assert_eq!(&bank[512..574], &[0u8; 62]);
        assert_eq!(&bank[574..], &[0xAA, 0x55]);
    }

    #[test]
    fn bank_flavours_disagree_only_on_the_delimiter() {
        let a = encode_feature_bank(&[], BankFlavour::Ak820Ansi).unwrap();
        let b = encode_feature_bank(&[], BankFlavour::AulaF108).unwrap();
        assert_eq!(&a[574..], &[0xAA, 0x55]);
        assert_eq!(&b[574..], &[0x55, 0xAA]);
        assert_eq!(&a[..574], &b[..574]);
    }

    #[test]
    fn bank_decodes_back_to_the_entries_written() {
        let colors = [KeyColor::new(39, Rgb::new(1, 2, 3))];
        let bank = encode_feature_bank(&colors, BankFlavour::Ak820Ansi).unwrap();
        assert_eq!(decode_feature_bank(&bank).unwrap(), colors.to_vec());
    }

    #[test]
    fn slot_zero_is_reserved_and_never_becomes_led_zero() {
        // Indices are one-based (PER-KEY-RGB.md:66-72); slot 0 carries no LED.
        // A bank with data in slot 0 must not decode to a KeyColor{0}, because
        // the encoder would then drop it and lose the entry.
        let mut bank = [0u8; FEATURE_BANK_BYTES];
        bank[0..4].copy_from_slice(&[0x00, 0x10, 0x20, 0x30]);
        bank[4..8].copy_from_slice(&[0x01, 0x04, 0x05, 0x06]);
        bank[574..].copy_from_slice(&[0xAA, 0x55]);

        let decoded = decode_feature_bank(&bank).unwrap();
        assert_eq!(decoded, vec![KeyColor::new(1, Rgb::new(4, 5, 6))]);
        assert!(decoded.iter().all(|kc| kc.light_index != 0));

        // Round-trip is stable: the bogus slot 0 is not re-created.
        let again = encode_feature_bank(&decoded, BankFlavour::Ak820Ansi).unwrap();
        assert_eq!(&again[0..4], &[0, 0, 0, 0]);
        assert_eq!(&again[4..8], &[0x01, 0x04, 0x05, 0x06]);
    }

    #[test]
    fn decode_keeps_the_slot_position_as_the_led_index() {
        // The public contract is "entry i is LED i"; the repeated index byte is
        // not used to relocate the entry.
        let mut bank = [0u8; FEATURE_BANK_BYTES];
        bank[8..12].copy_from_slice(&[0x27, 0x01, 0x02, 0x03]);
        let decoded = decode_feature_bank(&bank).unwrap();
        assert_eq!(decoded, vec![KeyColor::new(2, Rgb::new(1, 2, 3))]);
        assert_eq!(
            &encode_feature_bank(&decoded, BankFlavour::Ak820Ansi).unwrap()[8..12],
            &[2, 1, 2, 3]
        );
    }

    #[test]
    fn bank_refuses_to_let_an_entry_overwrite_the_delimiter() {
        // 143 * 4 = 572, so slots 143 would span 572..576 and must be skipped.
        let bank = encode_feature_bank(
            &[KeyColor::new(143, Rgb::WHITE)],
            BankFlavour::Ak820Ansi,
        )
        .unwrap();
        assert_eq!(&bank[574..], &[0xAA, 0x55]);
        assert_eq!(&bank[572..574], &[0, 0]);
    }

    #[test]
    fn feature_bank_blocks_are_nine_and_contiguous() {
        let mut bank = [0u8; FEATURE_BANK_BYTES];
        for (i, b) in bank.iter_mut().enumerate() {
            *b = i as u8;
        }
        let blocks = feature_bank_blocks(&bank);
        assert_eq!(blocks.len(), 9);
        assert_eq!(blocks[0][0], 0);
        assert_eq!(blocks[1][0], 64);
        assert_eq!(blocks[8][63], 575u16 as u8);
    }

    #[test]
    fn custom_mode_packet_is_80_with_brightness_at_nine() {
        let p = custom_mode_packet(5).unwrap();
        assert_eq!(p[0], 0x80);
        assert_eq!(p[9], 5);
        assert_eq!(&p[14..16], &[0x55, 0xAA]);
        assert!(custom_mode_packet(6).is_err());
    }

    #[test]
    fn page_plan_handles_exact_boundaries() {
        assert_eq!(color_page_plan(&[0u8; 56]).unwrap().count(), 1);
        assert_eq!(color_page_plan(&[0u8; 57]).unwrap().count(), 2);
        assert_eq!(color_page_plan(&[0u8; 512]).unwrap().count(), 10);
        assert_eq!(color_page_plan(&[0u8; 576]).unwrap().count(), 11);
        assert!(color_page_plan(&[]).is_err());
    }

    #[test]
    fn frames_carry_the_page_address_and_last_flag() {
        let map = vec![0x11u8; 384];
        let plan = color_page_plan(&map).unwrap();
        let frames = plan.frames(FEATURE_CMD_COLOR_BANK).unwrap();
        assert_eq!(frames.len(), 7);
        assert_eq!(frames[0].as_bytes()[1], 0x23);
        assert_eq!(frames[6].as_bytes()[6], 1);
        assert_eq!(frames[5].as_bytes()[6], 0);
        let last_frame = frames[6].as_bytes();
        assert_eq!(&last_frame[3..5], &[0x50, 0x01]); // 336 LE
        assert_eq!(last_frame[2], 48);
    }

    #[test]
    fn upload_paces_every_page_and_drains_each_reply() {
        use crate::error::Result as R;
        use crate::transport::HidTransport;

        #[derive(Default)]
        struct Recorder {
            writes: usize,
            reads: usize,
            delays: Vec<u32>,
        }
        impl HidTransport for Recorder {
            fn set_feature_report(&mut self, report: &[u8]) -> R<()> {
                assert_eq!(report.len(), PACKET_LEN);
                self.writes += 1;
                Ok(())
            }
            fn get_feature_report(&mut self, buf: &mut [u8]) -> R<usize> {
                self.reads += 1;
                buf[..PACKET_LEN].fill(0);
                Ok(PACKET_LEN)
            }
            fn sleep_ms(&mut self, ms: u32) {
                self.delays.push(ms);
            }
        }

        let map = vec![0x22u8; 384];
        let plan = color_page_plan(&map).unwrap();
        let pacing = Pacing {
            pre_write_ms: 35,
            post_write_ms: 5,
            ..Pacing::FEATURE_VENDOR
        };
        let mut rec = Recorder::default();
        let report = upload_color_pages(&mut rec, FEATURE_CMD_COLOR_BANK, &plan, &pacing).unwrap();
        assert_eq!(report.pages_sent, 7);
        assert_eq!(rec.writes, 7);
        assert_eq!(rec.reads, 7);
        assert_eq!(rec.delays.len(), 14);
        assert_eq!(&rec.delays[..4], &[35, 5, 35, 5]);
    }
}
