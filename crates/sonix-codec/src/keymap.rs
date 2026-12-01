//! Keymap writes.
//!
//! Family A carries a 512-byte keymap (128 slots × 4 bytes) over the generic
//! multi-chunk frame: 8-byte header + 56-byte payload, address increments by
//! 56 per frame and only the last frame sets the last-packet flag
//! (`docs/HANDOFF.md:169-176`, `device.rs:541-580`).
//!
//! Family B has a 576-byte table (144 slots × 4 bytes) sent as raw 64-byte
//! reports under `04 11` / `04 27` (`docs/MACOS-800A.md:233-238`). The encoder
//! is provided for completeness, but
//! [`Profile::FeatureFf13`](crate::profile::Profile::FeatureFf13) reports
//! `keymap: false`: upstream never reconstructed the logical slot order and
//! explicitly refuses to treat the vendor table as permission to write
//! (`docs/MACOS-800A.md:238-245`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{WebFrame, PAYLOAD_PER_PACKET, PACKET_LEN};

/// Family-A keymap payload size.
///
/// `crates/ak820-protocol/src/commands/per_key_rgb.rs:15-21` and
/// `docs/HANDOFF.md:169` — 512 bytes, 128 slots × 4.
pub const WEB_KEYMAP_BYTES: usize = 512;

/// Bytes per keymap slot: 4.
pub const SLOT_BYTES: usize = 4;

/// Slots in the family-A keymap.
pub const WEB_KEYMAP_SLOTS: usize = WEB_KEYMAP_BYTES / SLOT_BYTES;

/// Family-B keymap / remap table size.
///
/// `docs/MACOS-800A.md:237` — "Its full key-table path uses 04 11 / 04 27 and
/// a 576-byte table, not the web firmware's 512-byte mapping."
pub const FEATURE_KEYMAP_BYTES: usize = 576;

/// Slots in the family-B table.
pub const FEATURE_KEYMAP_SLOTS: usize = FEATURE_KEYMAP_BYTES / SLOT_BYTES;

/// `GET_KEY` — read the base layer (family A).
///
/// `docs/PROTOCOL.md:100`.
pub const CMD_GET_KEY: u8 = 18;

/// `SET_KEY` — write the base layer (family A).
///
/// `docs/PROTOCOL.md:108`.
pub const CMD_SET_KEY: u8 = 34;

/// `GET_FN_KEY` — read the Fn layer (family A).
///
/// `docs/PROTOCOL.md:103`.
pub const CMD_GET_FN_KEY: u8 = 22;

/// `SET_FN_KEY` — write the Fn layer (family A).
///
/// `docs/PROTOCOL.md:112`.
pub const CMD_SET_FN_KEY: u8 = 38;

/// Family-B base-layer remap data command (`04 11`).
///
/// `ai-docs/hid-protocol.md:284` — "`04 11` | Key remap data (normal) |
/// Byte 2 = `0x09`".
pub const FEATURE_CMD_REMAP: u8 = 0x11;

/// Family-B Fn-layer remap data command (`04 27`).
///
/// `ai-docs/hid-protocol.md:285`.
pub const FEATURE_CMD_REMAP_FN: u8 = 0x27;

/// Subcommand byte the remap preamble carries in byte 2.
///
/// `ai-docs/hid-protocol.md:284` — "Byte 2 = `0x09`".
pub const FEATURE_REMAP_SUBCOMMAND: u8 = 0x09;

/// Action page types, `O` enum in the official driver.
///
/// `docs/PROTOCOL.md:302-311`:
/// ```text
/// 0 DEFAULT  4 SYSTEM_KEY  8 DKS   12 RS
/// 1 MOUSE    5 EXTRA_FUNC  9 MT    13 FUNC
/// 2 KEYBOARD 6 MACRO      10 TGL   14 END
/// 3 CONSUMER 7 CB         11 SOCD  15 MPT
/// ```
/// The document records a real failure caused by using `4` for MACRO: "Byte 4
/// is `SYSTEM_KEY`, so the firmware accepted the slot but interpreted
/// `macroId` as a system-key code (= 0 = no-op)" (`docs/PROTOCOL.md:311`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PageType {
    /// 0 — reset to default.
    Default = 0,
    /// 1 — mouse action.
    Mouse = 1,
    /// 2 — keyboard usage code.
    Keyboard = 2,
    /// 3 — consumer key.
    ConsumerKey = 3,
    /// 4 — system key.
    SystemKey = 4,
    /// 5 — extra function.
    ExtraFunction = 5,
    /// 6 — macro slot. **Six, not four.**
    Macro = 6,
    /// 7 — CB.
    Cb = 7,
    /// 8 — DKS.
    Dks = 8,
    /// 9 — MT.
    Mt = 9,
    /// 10 — toggle layer.
    Tgl = 10,
    /// 11 — SOCD.
    Socd = 11,
    /// 12 — RS.
    Rs = 12,
    /// 13 — function (24-bit big-endian parameter).
    Func = 13,
    /// 14 — end of sequence.
    End = 14,
    /// 15 — MPT.
    Mpt = 15,
}

impl PageType {
    /// Raw byte.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Decode, rejecting 16 and above.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Default),
            1 => Some(Self::Mouse),
            2 => Some(Self::Keyboard),
            3 => Some(Self::ConsumerKey),
            4 => Some(Self::SystemKey),
            5 => Some(Self::ExtraFunction),
            6 => Some(Self::Macro),
            7 => Some(Self::Cb),
            8 => Some(Self::Dks),
            9 => Some(Self::Mt),
            10 => Some(Self::Tgl),
            11 => Some(Self::Socd),
            12 => Some(Self::Rs),
            13 => Some(Self::Func),
            14 => Some(Self::End),
            15 => Some(Self::Mpt),
            _ => None,
        }
    }
}

/// One 4-byte keymap slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySlot {
    /// Action page type.
    pub page: PageType,
    /// First parameter (`param1`, e.g. the usage code or macro id).
    pub param1: u8,
    /// Second parameter.
    pub param2: u8,
    /// Third parameter (e.g. repeat count).
    pub param3: u8,
}

impl KeySlot {
    /// Build a slot.
    pub const fn new(page: PageType, param1: u8, param2: u8, param3: u8) -> Self {
        Self {
            page,
            param1,
            param2,
            param3,
        }
    }

    /// The four wire bytes, in order.
    pub const fn to_bytes(self) -> [u8; SLOT_BYTES] {
        [self.page.as_u8(), self.param1, self.param2, self.param3]
    }

    /// Parse four wire bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < SLOT_BYTES {
            return Err(Error::ShortBuffer {
                needed: SLOT_BYTES,
                got: bytes.len(),
            });
        }
        let page = PageType::from_u8(bytes[0]).ok_or(Error::OutOfRange {
            field: "page type",
            value: u32::from(bytes[0]),
            max: 15,
        })?;
        Ok(Self::new(page, bytes[1], bytes[2], bytes[3]))
    }

    /// Convenience: a macro binding, the shape the official driver emits
    /// (`docs/PROTOCOL.md:286-291`).
    pub const fn macro_binding(macro_id: u8, trigger_mode: u8, repeat: u8) -> Self {
        Self::new(PageType::Macro, macro_id, trigger_mode, repeat)
    }
}

/// Split a family-A keymap into frames.
///
/// Address is `i * 56`, length is the size of this chunk, and `last_packet` is
/// set only on the final frame — mirroring `device.rs:565-580` (`set_many_at`)
/// and the driver's `C()` loop. A 512-byte map therefore becomes ten frames:
/// nine of 56 bytes and one of 8.
pub fn web_keymap_frames(cmd: u8, map: &[u8]) -> Result<Vec<WebFrame>> {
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
    let chunks: Vec<&[u8]> = map.chunks(PAYLOAD_PER_PACKET).collect();
    let n = chunks.len();
    let mut frames = Vec::with_capacity(n);
    for (i, chunk) in chunks.into_iter().enumerate() {
        let addr = (i * PAYLOAD_PER_PACKET) as u16;
        frames.push(WebFrame::new(
            cmd,
            chunk.len() as u8,
            addr,
            chunk,
            i + 1 == n,
        )?);
    }
    Ok(frames)
}

/// Reassemble a multi-chunk read from the payloads of its responses, in order.
pub fn reassemble(content_size: usize, payloads: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(content_size);
    for payload in payloads {
        out.extend_from_slice(payload);
        if out.len() >= content_size {
            break;
        }
    }
    if out.len() < content_size {
        return Err(Error::ShortBuffer {
            needed: content_size,
            got: out.len(),
        });
    }
    out.truncate(content_size);
    Ok(out)
}

/// Pack keymap slots into a fixed-size buffer, leaving unused slots zero.
pub fn pack_slots(slots: &[(usize, KeySlot)], total_bytes: usize) -> Result<Vec<u8>> {
    if total_bytes % SLOT_BYTES != 0 {
        return Err(Error::OutOfRange {
            field: "keymap size",
            value: total_bytes as u32,
            max: (total_bytes / SLOT_BYTES * SLOT_BYTES) as u32,
        });
    }
    let mut out = vec![0u8; total_bytes];
    for (index, slot) in slots {
        let off = index * SLOT_BYTES;
        if off + SLOT_BYTES > total_bytes {
            return Err(Error::OutOfRange {
                field: "keymap slot index",
                value: *index as u32,
                max: (total_bytes / SLOT_BYTES - 1) as u32,
            });
        }
        out[off..off + SLOT_BYTES].copy_from_slice(&slot.to_bytes());
    }
    Ok(out)
}

/// Unpack a keymap buffer into `(index, slot)` pairs, skipping all-zero slots.
pub fn unpack_slots(map: &[u8]) -> Result<Vec<(usize, KeySlot)>> {
    if map.len() % SLOT_BYTES != 0 {
        return Err(Error::ShortBuffer {
            needed: map.len().div_ceil(SLOT_BYTES) * SLOT_BYTES,
            got: map.len(),
        });
    }
    let mut out = Vec::new();
    for (i, chunk) in map.chunks_exact(SLOT_BYTES).enumerate() {
        if chunk == [0, 0, 0, 0] {
            continue;
        }
        out.push((i, KeySlot::from_bytes(chunk)?));
    }
    Ok(out)
}

/// Family-B keymap: nine raw 64-byte reports driven by `04 11` / `04 27`.
///
/// Unlike the family-A path there is no per-frame header, no address and no
/// chunk length: `docs/PER-KEY-RGB.md:63-64` describes the same "raw reports"
/// shape for the colour bank, and the vendor's 576-byte remap table is written
/// the same way.
pub fn feature_keymap_blocks(table: &[u8]) -> Result<Vec<[u8; PACKET_LEN]>> {
    if table.len() != FEATURE_KEYMAP_BYTES {
        return Err(Error::OutOfRange {
            field: "family-B keymap size",
            value: table.len() as u32,
            max: FEATURE_KEYMAP_BYTES as u32,
        });
    }
    Ok(table
        .chunks_exact(PACKET_LEN)
        .map(|chunk| {
            let mut block = [0u8; PACKET_LEN];
            block.copy_from_slice(chunk);
            block
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_hundred_and_twelve_bytes_become_ten_frames() {
        let map = vec![0x5Au8; WEB_KEYMAP_BYTES];
        let frames = web_keymap_frames(CMD_SET_KEY, &map).unwrap();
        assert_eq!(frames.len(), 10);
        let lens: Vec<u8> = frames.iter().map(|f| f.as_bytes()[2]).collect();
        assert_eq!(lens, vec![56, 56, 56, 56, 56, 56, 56, 56, 56, 8]);
        let addrs: Vec<u16> = frames
            .iter()
            .map(|f| u16::from_le_bytes([f.as_bytes()[3], f.as_bytes()[4]]))
            .collect();
        assert_eq!(addrs, vec![0, 56, 112, 168, 224, 280, 336, 392, 448, 504]);
        let lasts: Vec<u8> = frames.iter().map(|f| f.as_bytes()[6]).collect();
        assert_eq!(lasts, vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn every_frame_carries_the_command_byte_and_payload_slice() {
        let mut map = vec![0u8; WEB_KEYMAP_BYTES];
        map[0] = 0xDE;
        map[56] = 0xAD;
        map[511] = 0xBE;
        let frames = web_keymap_frames(CMD_SET_KEY, &map).unwrap();
        assert!(frames.iter().all(|f| f.as_bytes()[1] == CMD_SET_KEY));
        assert!(frames.iter().all(|f| f.as_bytes()[0] == 0xAA));
        assert_eq!(frames[0].as_bytes()[8], 0xDE);
        assert_eq!(frames[1].as_bytes()[8], 0xAD);
        assert_eq!(frames[9].as_bytes()[8 + 7], 0xBE);
    }

    #[test]
    fn page_boundary_sizes() {
        assert_eq!(web_keymap_frames(CMD_SET_KEY, &[0u8; 56]).unwrap().len(), 1);
        assert_eq!(web_keymap_frames(CMD_SET_KEY, &[0u8; 57]).unwrap().len(), 2);
        assert_eq!(
            web_keymap_frames(CMD_SET_KEY, &[0u8; WEB_KEYMAP_BYTES])
                .unwrap()
                .len(),
            10
        );
    }

    #[test]
    fn empty_map_is_refused() {
        assert!(web_keymap_frames(CMD_SET_KEY, &[]).is_err());
    }

    #[test]
    fn round_trip_through_frames_and_responses() {
        let slots: Vec<(usize, KeySlot)> = vec![
            (0, KeySlot::new(PageType::Keyboard, 0x29, 0, 0)), // Esc
            (56, KeySlot::macro_binding(7, 1, 3)),
            (127, KeySlot::new(PageType::ConsumerKey, 0xE9, 0, 0)),
        ];
        let map = pack_slots(&slots, WEB_KEYMAP_BYTES).unwrap();
        let frames = web_keymap_frames(CMD_SET_KEY, &map).unwrap();

        // Pretend the device echoed each frame's payload back.
        let payloads: Vec<Vec<u8>> = frames
            .iter()
            .map(|f| {
                let len = f.as_bytes()[2] as usize;
                f.payload()[..len].to_vec()
            })
            .collect();
        let rebuilt = reassemble(WEB_KEYMAP_BYTES, &payloads).unwrap();
        assert_eq!(rebuilt, map);
        assert_eq!(unpack_slots(&rebuilt).unwrap(), slots);
    }

    #[test]
    fn macro_page_type_is_six_not_four() {
        assert_eq!(PageType::Macro.as_u8(), 6);
        assert_eq!(PageType::SystemKey.as_u8(), 4);
        let slot = KeySlot::macro_binding(9, 0, 0);
        assert_eq!(slot.to_bytes(), [6, 9, 0, 0]);
    }

    #[test]
    fn page_types_decode_exhaustively() {
        for v in 0u8..=15 {
            let p = PageType::from_u8(v).unwrap();
            assert_eq!(p.as_u8(), v);
        }
        assert!(PageType::from_u8(16).is_none());
        assert!(matches!(
            KeySlot::from_bytes(&[16, 0, 0, 0]),
            Err(Error::OutOfRange { field: "page type", .. })
        ));
    }

    #[test]
    fn packing_refuses_an_out_of_range_slot() {
        let err = pack_slots(&[(128, KeySlot::new(PageType::Keyboard, 1, 0, 0))], WEB_KEYMAP_BYTES)
            .unwrap_err();
        assert!(matches!(
            err,
            Error::OutOfRange {
                field: "keymap slot index",
                value: 128,
                ..
            }
        ));
    }

    #[test]
    fn feature_table_is_nine_raw_blocks() {
        let mut table = vec![0u8; FEATURE_KEYMAP_BYTES];
        table[0] = 0xAA;
        table[575] = 0x55;
        let blocks = feature_keymap_blocks(&table).unwrap();
        assert_eq!(blocks.len(), 9);
        assert!(blocks.iter().all(|b| b.len() == 64));
        assert_eq!(blocks[0][0], 0xAA);
        assert_eq!(blocks[8][63], 0x55);
        assert!(feature_keymap_blocks(&table[..512]).is_err());
    }

    #[test]
    fn constants_match_the_upstream_sizes() {
        assert_eq!(WEB_KEYMAP_BYTES, 512);
        assert_eq!(WEB_KEYMAP_SLOTS, 128);
        assert_eq!(FEATURE_KEYMAP_BYTES, 576);
        assert_eq!(FEATURE_KEYMAP_SLOTS, 144);
        assert_eq!(CMD_GET_KEY, 18);
        assert_eq!(CMD_SET_KEY, 34);
        assert_eq!((FEATURE_CMD_REMAP, FEATURE_CMD_REMAP_FN), (0x11, 0x27));
    }
}
