//! Per-key RGB: the custom colour layer and the block/pager commands around it.
//!
//! # The path the ROYUAN adapter actually uses
//!
//! Line numbers are `re/vendor/bundle.pretty.js` (beautified hub).
//!
//! `sb.saveCustomLayer` (`38789-38879`) writes the per-key colour layer of a
//! 容园 (ROYUAN) board, and `sb.loadCustomLayer` (`38880-38909`) reads it back.
//! The opcodes come from the adapter's own table (`38554`):
//!
//! | name | value |
//! |---|---|
//! | `SAVE_CUSTOM_LAYER` | **0x0C** (12) |
//! | `LOAD_CUSTOM_LAYER` | **0x8C** (140) |
//!
//! Geometry, all from `38803-38823` and `38855`:
//!
//! * **126 keys × 3 bytes (r, g, b) = 378 bytes.** The loop is
//!   `for (let e = 0; e < 126; e++)` with `maxKeys: 126` logged right above it;
//!   key `k` owns bytes `3k..3k+3`, so the key index *is* the byte offset / 3.
//! * **7 pages of 56 payload bytes** = 392 capacity: page `p` carries
//!   `p × 56 .. min(p × 56 + 56, 378)`, zero-padded to 56 (`38816-38820`,
//!   loop `for (let e = 0; e < 7; e++)` at `38855`). The first six pages are
//!   full and the **last carries 42 bytes**.
//! * Two header shapes, chosen by `keyMappingConfig.keyboardProtocol === "v2"`
//!   (`38821-38823`):
//!   - v1: `[0x0C, layer, 0xFF, page, 56, last, 0, ck]` with `last = 1` only
//!     on page 6;
//!   - v2: `[0x0C, layer, 0x80, 0x01, page, 0, 0, ck]` — no last-page flag,
//!     the page index is byte 4.
//! * The read is the mirror image (`38885-38886`): v1
//!   `[0x8C, layer, 0xFF, page, 0, 0, 0, ck]`, v2
//!   `[0x8C, layer, page, 0, 0, 0, 0, ck]`, seven pages.
//! * Frames are 64-byte reports padded by `buildPacket` (`38531-38551`) with the
//!   checksum at **byte 7** over bytes 0..6 (`sum_complement`,
//!   `startIndex 0, endIndex 7, checksumIndex 7`, `38522-38530`) — exactly this
//!   crate's [`crate::frame::checksum_bit7`]. The 56 payload bytes follow at
//!   byte 8.
//! * The layer number is the caller's (`lightEdit.currentLayer`); this module
//!   passes it through and does not guess how many layers a board has.
//!
//! # The hub's block commands
//!
//! The shared HID client also implements a second, record-oriented view of
//! per-key colour that the 华奋达 (Huafenda) LED adapter uses
//! (`HuafendaLEDProtocol.loadCustomLayer`, `100112-100134`):
//!
//! * 128 records of `[id, r, g, b]` — 512 bytes — read with
//!   `GET_CUSTOM_LED_DATA` (0x14, `101885-101905`, `contentSize: 512`) and
//!   written with `SET_CUSTOM_LED_DATA` (0x24, `102018-102034`).
//! * Live colours come from `GET_ALL_LIGHTS_RGB` (0x33): request payload of 512
//!   `[id, 0, 0, 0]` markers (`101907-101916`), reply the same 128 records
//!   (`101918-101932`).
//! * Red, green and blue are the last three bytes of each four, so the colour
//!   part is `128 × 3 = 384` bytes — the "384 bytes" of the third-party notes.
//! * These are 0xAA-request / 0x55-reply frames with the payload at byte 8 and
//!   **no** `0xFF - sum` checksum (`SF` `101314-101319`, `CF` `101320-101326`).
//! * A logical payload is paged at `reportCount - 8` = 56 bytes (`101274`) with
//!   `addr = page × 56` (`101277`); 512 bytes → 10 pages, last 8.
//! * `GET_LED_DATA` (0x32) is that pager with an address (`102097-102116`);
//!   `SET_LED_DATA` (0x42) its write side, header
//!   `[0xAA, 0x42, pageHi, pageLo, totalHi, totalLo]` (`102338-102343`);
//!   `CLEAR_LED_DATA` (0x36) a bare frame (`102255-102262`). 384 colour bytes
//!   are 7 pages of 56, last 48.
//! * The 2.4 GHz readers pack RGB565: `GET_ALL_LIGHTS_RGB_24G` (0x37) pages by
//!   index (`101934-101973`), `GET_ALL_LIGHTS_RGB_24G_64_BYTE` (0x3B) takes the
//!   LED id list and answers in that order (`101974-102017`). Reads only.
//!
//! Both views are modelled here; the ROYUAN families' backup region uses the
//! custom layer ([`encode_layer_write`], [`decode_layers`]), which is what the
//! 容园 adapter itself writes.
//!
//! # What this module refuses to invent
//!
//! Which physical key owns which colour slot is a per-model fact, and no record
//! in `crates/epomaker-registry/data` carries it (the model config has a
//! `layoutSymbol`, not a key→LED map). [`Layout`] must therefore be supplied by
//! the caller; a key-addressed call without one fails with [`Error::NoLayout`],
//! and a key outside the layout fails with [`Error::Range`]. The layer's own
//! addressing (key index = triple index) needs no map at all, which is why the
//! region can be captured byte for byte.

use crate::error::Error;
use crate::frame::{Report, REPORT_LEN};
use crate::led::Rgb;
use crate::opcodes::Family;

/// LED slots the vendor loops over: `for (let e = 0; e < 128; e++)`
/// (`bundle.pretty.js:101892`, `101908`, `101920`).
pub const LED_SLOTS: usize = 128;
/// Bytes per record: `[id, r, g, b]`.
pub const RECORD_LEN: usize = 4;
/// Whole stored block: 128 × 4 = 512, the vendor's `contentSize`.
pub const RECORD_BYTES: usize = LED_SLOTS * RECORD_LEN;
/// Colour-only view of the block: 128 × 3 = 384.
pub const COLOUR_BYTES: usize = LED_SLOTS * 3;
/// Payload starts at byte 8 of the report (`SF`, `101319`).
pub const BLOCK_OFFSET: usize = 8;
/// Payload bytes per page: `reportCount - 8` = 56 on a 64-byte report.
pub const PAGE_BYTES: usize = REPORT_LEN - BLOCK_OFFSET;
/// 512 bytes at 56 per page = 10 pages.
pub const RECORD_PAGES: usize = 10;
/// Bytes on the last record page: 512 - 9 × 56 = 8.
pub const RECORD_LAST: usize = RECORD_BYTES - (RECORD_PAGES - 1) * PAGE_BYTES;
/// 384 colour bytes at 56 per page = 7 pages.
pub const FLASH_PAGES: usize = 7;
/// Bytes on the last flash page of a full block: 384 - 6 × 56 = 48.
pub const FLASH_LAST: usize = COLOUR_BYTES - (FLASH_PAGES - 1) * PAGE_BYTES;
/// Request header byte (`SF`: `c[0] = 170`).
pub const REQUEST_HEADER: u8 = 0xAA;
/// Reply header byte (`CF`: `e[0] === 85`).
pub const REPLY_HEADER: u8 = 0x55;

/// Keys in a custom colour layer: `for (let e = 0; e < 126; e++)` (`38803`).
pub const LAYER_KEYS: usize = 126;
/// Bytes per key in the layer: r, g, b, at `3k..3k+3`.
pub const KEY_BYTES: usize = 3;
/// Whole layer payload: 126 × 3 = 378.
pub const LAYER_BYTES: usize = LAYER_KEYS * KEY_BYTES;
/// Pages in a layer transfer: `for (let e = 0; e < 7; e++)` (`38855`).
pub const LAYER_PAGES: usize = 7;
/// Bytes on the last layer page: 378 - 6 × 56 = 42.
pub const LAYER_LAST: usize = LAYER_BYTES - (LAYER_PAGES - 1) * PAGE_BYTES;

/// Which custom-layer header shape a board speaks.
///
/// The vendor picks it with `keyMappingConfig.keyboardProtocol === "v2"`
/// (`38821`). The registry's model records do not carry that field, so the
/// mapping to a [`Family`] is the one the rest of this repo uses (the
/// "YC500 V2 protocol" boards are gen2), kept in [`LayerHeader::for_family`]
/// so it can be corrected in one place.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LayerHeader {
    /// `[op, layer, 0xFF, page, 56, last, 0, ck]`
    V1,
    /// `[op, layer, 0x80, 0x01, page, 0, 0, ck]`
    V2,
}

impl LayerHeader {
    pub fn for_family(family: Family) -> Self {
        match family {
            Family::Yc500 => LayerHeader::V1,
            Family::Gen2 => LayerHeader::V2,
        }
    }
}

/// One custom-layer page: 56 payload bytes, or fewer with zero padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerPage {
    pub page: u8,
    pub len: u8,
    pub payload: Vec<u8>,
    pub last: bool,
}

impl LayerPage {
    pub fn content(&self) -> &[u8] {
        &self.payload[..self.len as usize]
    }
}

/// Split the 378-byte layer into its 7 pages of 56 (`38816-38820`).
pub fn layer_pages(colours: &[u8]) -> Result<Vec<LayerPage>, Error> {
    if colours.len() != LAYER_BYTES {
        return Err(Error::Layout(format!(
            "camada de cor de {} bytes, esperado {LAYER_BYTES}",
            colours.len()
        )));
    }
    let mut pages = Vec::with_capacity(LAYER_PAGES);
    for index in 0..LAYER_PAGES {
        let start = index * PAGE_BYTES;
        let len = (LAYER_BYTES - start).min(PAGE_BYTES);
        let mut payload = vec![0u8; PAGE_BYTES];
        payload[..len].copy_from_slice(&colours[start..start + len]);
        pages.push(LayerPage {
            page: index as u8,
            len: len as u8,
            payload,
            last: index == LAYER_PAGES - 1,
        });
    }
    Ok(pages)
}

fn layer_frame(fields: &[u8], payload: &[u8]) -> Result<Report, Error> {
    let mut report = [0u8; REPORT_LEN];
    report[..fields.len()].copy_from_slice(fields);
    crate::frame::place_payload(&mut report, BLOCK_OFFSET, payload)?;
    Ok(crate::frame::seal(report, crate::frame::ChecksumSlot::Byte7))
}

/// Read pages for a custom layer: `LOAD_CUSTOM_LAYER` (0x8C), 7 requests
/// (`38880-38909`).
pub fn encode_layer_read(
    family: Family,
    header: LayerHeader,
    layer: u8,
) -> Result<Vec<Report>, Error> {
    let op = family.custom_layer_get();
    let mut out = Vec::with_capacity(LAYER_PAGES);
    for page in 0..LAYER_PAGES {
        let fields = match header {
            LayerHeader::V1 => [op, layer, 0xFF, page as u8, 0, 0, 0, 0],
            LayerHeader::V2 => [op, layer, page as u8, 0, 0, 0, 0, 0],
        };
        out.push(layer_frame(&fields, &[])?);
    }
    Ok(out)
}

/// Write pages for a custom layer: `SAVE_CUSTOM_LAYER` (0x0C), 7 pages of 56,
/// the last carrying 42 (`38789-38858`).
pub fn encode_layer_write(
    family: Family,
    header: LayerHeader,
    layer: u8,
    colours: &[u8],
) -> Result<Vec<Report>, Error> {
    let op = family.custom_layer_set();
    let mut out = Vec::with_capacity(LAYER_PAGES);
    for page in layer_pages(colours)? {
        let last = u8::from(page.last && matches!(header, LayerHeader::V1));
        let fields = match header {
            LayerHeader::V1 => [op, layer, 0xFF, page.page, PAGE_BYTES as u8, last, 0, 0],
            LayerHeader::V2 => [op, layer, 0x80, 0x01, page.page, 0, 0, 0],
        };
        out.push(layer_frame(&fields, &page.payload)?);
    }
    Ok(out)
}

/// Key-ordered colours through a board layout: `colours[key]` lands on
/// `3 × layout.wire_id(key)`.
pub fn encode_layer_keys(
    family: Family,
    header: LayerHeader,
    layer: u8,
    layout: &Layout,
    colours: &[Rgb],
) -> Result<Vec<Report>, Error> {
    if colours.len() != layout.key_count() {
        return Err(Error::Layout(format!(
            "{} cores para {} teclas",
            colours.len(),
            layout.key_count()
        )));
    }
    if layout.key_count() > LAYER_KEYS {
        return Err(Error::Range {
            what: "keys in a colour layer",
            value: layout.key_count() as u16,
            max: LAYER_KEYS as u16,
        });
    }
    let mut flat = vec![0u8; LAYER_BYTES];
    for (key, rgb) in colours.iter().enumerate() {
        let at = layout.colour_offset(key)?;
        flat[at] = rgb.r;
        flat[at + 1] = rgb.g;
        flat[at + 2] = rgb.b;
    }
    encode_layer_write(family, header, layer, &flat)
}

/// Parse one custom-layer reply: `(page hint, payload)`.
///
/// The reply carries the same 8-byte header; a `0x55` first byte shifts the
/// opcode to byte 1 (`CF`, `101320-101326`). The payload is bytes 8..64. The
/// page number is only trusted for [`LayerHeader::V1`], where the request puts
/// it at byte 3; v2 replies are joined in arrival order, like the vendor does.
pub fn decode_layer_page(
    header: LayerHeader,
    report: &[u8],
) -> Result<(Option<u8>, Vec<u8>), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    let op = if report[0] == REPLY_HEADER {
        report[1]
    } else {
        report[0]
    };
    if op != Family::Yc500.custom_layer_set() && op != Family::Yc500.custom_layer_get() {
        return Err(Error::Opcode {
            got: op,
            expected: Family::Yc500.custom_layer_get(),
        });
    }
    let page = match header {
        LayerHeader::V1 => Some(report[3]),
        LayerHeader::V2 => None,
    };
    Ok((page, report[BLOCK_OFFSET..].to_vec()))
}

/// Join seven layer replies into the 378-byte payload, in arrival order.
pub fn decode_layers(header: LayerHeader, replies: &[Report]) -> Result<Vec<u8>, Error> {
    if replies.len() != LAYER_PAGES {
        return Err(Error::Layout(format!(
            "{} páginas de camada, esperado {LAYER_PAGES}",
            replies.len()
        )));
    }
    let mut out = Vec::with_capacity(LAYER_PAGES * PAGE_BYTES);
    for report in replies {
        let (_, payload) = decode_layer_page(header, report)?;
        out.extend_from_slice(&payload);
    }
    out.truncate(LAYER_BYTES);
    Ok(out)
}

/// One paged transfer unit.
///
/// `payload` is always [`PAGE_BYTES`] long (the vendor zero-fills the page),
/// `len` is the content size that goes into byte 2, `addr` the little-endian
/// address in bytes 3..=4, and `last` the commit flag in byte 6.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedPage {
    pub index: u8,
    pub addr: u16,
    pub len: u8,
    pub payload: Vec<u8>,
    pub last: bool,
}

impl LedPage {
    /// The bytes of this page that carry data, without the zero fill.
    pub fn content(&self) -> &[u8] {
        &self.payload[..self.len as usize]
    }
}

/// Split `total` bytes into pages of [`PAGE_BYTES`], first to last, the last
/// page short. `payload` is required for writes and `None` for reads.
pub fn paginate(total: usize, payload: Option<&[u8]>) -> Result<Vec<LedPage>, Error> {
    if total == 0 {
        return Err(Error::Payload(0));
    }
    if total > u16::MAX as usize {
        return Err(Error::Range {
            what: "paged block length",
            value: total.min(u16::MAX as usize) as u16,
            max: u16::MAX,
        });
    }
    if let Some(bytes) = payload {
        if bytes.len() != total {
            return Err(Error::Payload(bytes.len()));
        }
    }
    let count = (total + PAGE_BYTES - 1) / PAGE_BYTES;
    let mut pages = Vec::with_capacity(count);
    for index in 0..count {
        let start = index * PAGE_BYTES;
        let len = (total - start).min(PAGE_BYTES);
        let mut page = vec![0u8; PAGE_BYTES];
        if let Some(bytes) = payload {
            page[..len].copy_from_slice(&bytes[start..start + len]);
        }
        pages.push(LedPage {
            index: index as u8,
            addr: start as u16,
            len: len as u8,
            payload: page,
            last: index + 1 == count,
        });
    }
    Ok(pages)
}

/// Build one request report: `[0xAA, op, len, addrLo, addrHi, extra0, extra1,
/// 0, payload…]` (`SF`, `101314-101319`).
///
/// The vendor reaches byte 6 by two routes — an extra header of two bytes
/// (`[r, 0]`, byte 6 forced to 0) or of one (`[r]`, byte 6 becomes the
/// last-page flag). Both produce this layout, so the flag is passed explicitly.
pub fn encode_page(op: u8, page: &LedPage) -> Result<Report, Error> {
    if page.payload.len() != PAGE_BYTES {
        return Err(Error::Payload(page.payload.len()));
    }
    let mut report = [0u8; REPORT_LEN];
    report[0] = REQUEST_HEADER;
    report[1] = op;
    report[2] = page.len;
    report[3] = page.addr as u8;
    report[4] = (page.addr >> 8) as u8;
    report[5] = 0;
    report[6] = u8::from(page.last);
    report[7] = 0;
    report[BLOCK_OFFSET..].copy_from_slice(&page.payload);
    Ok(report)
}

/// Parse one reply page back into `(addr, content)`.
pub fn decode_page(report: &[u8], op: u8) -> Result<(u16, Vec<u8>), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    if report[0] != REPLY_HEADER && report[0] != REQUEST_HEADER {
        return Err(Error::Header {
            index: 0,
            got: report[0],
            expected: REPLY_HEADER,
        });
    }
    if report[1] != op {
        return Err(Error::Opcode {
            got: report[1],
            expected: op,
        });
    }
    let len = report[2] as usize;
    if len > PAGE_BYTES {
        return Err(Error::Range {
            what: "page content size",
            value: len as u16,
            max: PAGE_BYTES as u16,
        });
    }
    let addr = u16::from_le_bytes([report[3], report[4]]);
    Ok((addr, report[BLOCK_OFFSET..BLOCK_OFFSET + len].to_vec()))
}

/// Concatenate reply pages into the `total`-byte block they describe.
///
/// Pages may arrive in any order; a gap or an overlap is an error, never a
/// silently short block.
pub fn join_pages(replies: &[Vec<u8>], op: u8, total: usize) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; total];
    let mut filled = vec![false; total];
    for reply in replies {
        let (addr, content) = decode_page(reply, op)?;
        let start = addr as usize;
        if start + content.len() > total {
            return Err(Error::Range {
                what: "page address",
                value: start.min(u16::MAX as usize) as u16,
                max: total as u16,
            });
        }
        out[start..start + content.len()].copy_from_slice(&content);
        for slot in filled.iter_mut().skip(start).take(content.len()) {
            *slot = true;
        }
    }
    if let Some(missing) = filled.iter().position(|seen| !seen) {
        return Err(Error::Layout(format!(
            "resposta incompleta: o byte {missing} de {total} não veio em página nenhuma"
        )));
    }
    Ok(out)
}

// ------------------------------------------------------------------- block

/// The 128-record stored block, wire-slot ordered.
///
/// Record `i` holds `[id, r, g, b]`; the vendor writes `id == i` and reads back
/// whatever the firmware stored, so the id byte is preserved verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    records: Vec<[u8; RECORD_LEN]>,
}

impl Default for Block {
    fn default() -> Self {
        Self::blank()
    }
}

impl Block {
    /// All 128 records present, id = slot, colour black. This is what a write
    /// sends when only some keys are repainted.
    pub fn blank() -> Self {
        let records = (0..LED_SLOTS)
            .map(|slot| [slot as u8, 0, 0, 0])
            .collect();
        Self { records }
    }

    /// Parse the 512-byte `GET_CUSTOM_LED_DATA` / `GET_ALL_LIGHTS_RGB` payload.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != RECORD_BYTES {
            return Err(Error::Layout(format!(
                "bloco por tecla de {} bytes, esperado {RECORD_BYTES}",
                bytes.len()
            )));
        }
        let records = bytes
            .chunks_exact(RECORD_LEN)
            .map(|chunk| [chunk[0], chunk[1], chunk[2], chunk[3]])
            .collect();
        Ok(Self { records })
    }

    /// Parse the 384-byte colour-only view, as ids 0..127.
    pub fn from_colours(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != COLOUR_BYTES {
            return Err(Error::Layout(format!(
                "bloco de cor de {} bytes, esperado {COLOUR_BYTES}",
                bytes.len()
            )));
        }
        let mut block = Self::blank();
        for (slot, rgb) in bytes.chunks_exact(3).enumerate() {
            block.records[slot][1] = rgb[0];
            block.records[slot][2] = rgb[1];
            block.records[slot][3] = rgb[2];
        }
        Ok(block)
    }

    /// The 512 bytes a write sends and a read returns.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.records.iter().flat_map(|record| record.iter().copied()).collect()
    }

    /// The 384 colour bytes, ids dropped.
    pub fn to_colours(&self) -> Vec<u8> {
        self.records
            .iter()
            .flat_map(|record| [record[1], record[2], record[3]])
            .collect()
    }

    pub fn slot_count(&self) -> usize {
        self.records.len()
    }

    /// Wire id the firmware stored for a slot, read back verbatim.
    pub fn id(&self, slot: usize) -> Result<u8, Error> {
        self.records
            .get(slot)
            .map(|record| record[0])
            .ok_or(Error::Range {
                what: "LED slot",
                value: slot.min(u16::MAX as usize) as u16,
                max: (LED_SLOTS - 1) as u16,
            })
    }

    pub fn colour(&self, slot: usize) -> Result<Rgb, Error> {
        let record = self.records.get(slot).ok_or(Error::Range {
            what: "LED slot",
            value: slot.min(u16::MAX as usize) as u16,
            max: (LED_SLOTS - 1) as u16,
        })?;
        Ok(Rgb::new(record[1], record[2], record[3]))
    }

    pub fn set_colour(&mut self, slot: usize, rgb: Rgb) -> Result<(), Error> {
        let record = self.records.get_mut(slot).ok_or(Error::Range {
            what: "LED slot",
            value: slot.min(u16::MAX as usize) as u16,
            max: (LED_SLOTS - 1) as u16,
        })?;
        record[1] = rgb.r;
        record[2] = rgb.g;
        record[3] = rgb.b;
        Ok(())
    }

    /// Colour of a key, through a board layout.
    pub fn colour_of_key(&self, layout: &Layout, key: usize) -> Result<Rgb, Error> {
        self.colour(layout.wire_id(key)? as usize)
    }

    /// Paint a key, through a board layout.
    pub fn set_key_colour(
        &mut self,
        layout: &Layout,
        key: usize,
        rgb: Rgb,
    ) -> Result<(), Error> {
        self.set_colour(layout.wire_id(key)? as usize, rgb)
    }
}

// ------------------------------------------------------------------ layout

/// A board's key→LED map.
///
/// `ids[key]` is the wire slot that key owns. The protocol frame is
/// index-addressable, so a board whose map is unknown can still be backed up
/// byte-for-byte; only key-addressed calls need this type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    ids: Vec<u8>,
}

impl Layout {
    /// Build a layout from a key→wire-id map.
    ///
    /// Refuses an empty map, more than [`LED_SLOTS`] keys, an id past the last
    /// slot, and an id listed twice (two keys cannot own one LED).
    pub fn new(ids: &[u8]) -> Result<Self, Error> {
        if ids.is_empty() {
            return Err(Error::Layout("mapa de LEDs vazio".to_string()));
        }
        if ids.len() > LED_SLOTS {
            return Err(Error::Range {
                what: "LED count",
                value: ids.len().min(u16::MAX as usize) as u16,
                max: LED_SLOTS as u16,
            });
        }
        let mut seen = [false; LED_SLOTS];
        for &id in ids {
            if id as usize >= LED_SLOTS {
                return Err(Error::Range {
                    what: "LED id",
                    value: id as u16,
                    max: (LED_SLOTS - 1) as u16,
                });
            }
            if seen[id as usize] {
                return Err(Error::Layout(format!("o LED {id} aparece duas vezes")));
            }
            seen[id as usize] = true;
        }
        Ok(Self { ids: ids.to_vec() })
    }

    /// The wire's full index space, 0..=127 — protocol capacity, **not** a
    /// board layout. Only for a caller that verified the board fills all 128.
    pub fn wire_capacity() -> Self {
        Self {
            ids: (0..LED_SLOTS as u8).collect(),
        }
    }

    pub fn key_count(&self) -> usize {
        self.ids.len()
    }

    /// Wire slot of a key; out-of-range keys are refused, not clamped.
    pub fn wire_id(&self, key: usize) -> Result<u8, Error> {
        self.ids.get(key).copied().ok_or(Error::Range {
            what: "key index",
            value: key.min(u16::MAX as usize) as u16,
            max: (self.ids.len().saturating_sub(1)) as u16,
        })
    }

    /// Byte offset of a key's colour in the 384-byte packed block.
    pub fn colour_offset(&self, key: usize) -> Result<usize, Error> {
        Ok(self.wire_id(key)? as usize * 3)
    }

    /// Byte offset of a key's record in the 512-byte record block.
    pub fn record_offset(&self, key: usize) -> Result<usize, Error> {
        Ok(self.wire_id(key)? as usize * RECORD_LEN)
    }
}

// ------------------------------------------------------------- read / write

/// Request pages for the stored block: `GET_CUSTOM_LED_DATA`, 512 bytes as 10
/// pages of 56 (the last 8). `bundle.pretty.js:101885-101889`.
pub fn encode_block_read(family: Family) -> Result<Vec<Report>, Error> {
    let op = family.custom_led_get();
    paginate(RECORD_BYTES, None)?
        .iter()
        .map(|page| encode_page(op, page))
        .collect()
}

/// Request pages for the live colours: `GET_ALL_LIGHTS_RGB` with the 512-byte
/// `[id, 0, 0, 0]` marker payload (`101907-101916`).
pub fn encode_live_read(family: Family) -> Result<Vec<Report>, Error> {
    let markers: Vec<u8> = (0..LED_SLOTS)
        .flat_map(|slot| [slot as u8, 0, 0, 0])
        .collect();
    let op = family.all_lights_rgb();
    paginate(RECORD_BYTES, Some(&markers))?
        .iter()
        .map(|page| encode_page(op, page))
        .collect()
}

fn reply_bytes(reports: &[Report]) -> Vec<Vec<u8>> {
    reports.iter().map(|report| report.to_vec()).collect()
}

/// Decode the stored block from its reply pages.
pub fn decode_block(family: Family, replies: &[Report]) -> Result<Block, Error> {
    let bytes = join_pages(&reply_bytes(replies), family.custom_led_get(), RECORD_BYTES)?;
    Block::from_bytes(&bytes)
}

/// Decode the live colours from `GET_ALL_LIGHTS_RGB` reply pages.
pub fn decode_live(family: Family, replies: &[Report]) -> Result<Block, Error> {
    let bytes = join_pages(&reply_bytes(replies), family.all_lights_rgb(), RECORD_BYTES)?;
    Block::from_bytes(&bytes)
}

/// Write pages for the stored block: `SET_CUSTOM_LED_DATA`, 512 bytes as 10
/// pages of 56, commit flag on the last (`102022-102031`).
pub fn encode_block_write(family: Family, block: &Block) -> Result<Vec<Report>, Error> {
    let bytes = block.to_bytes();
    let op = family.custom_led_set();
    paginate(RECORD_BYTES, Some(&bytes))?
        .iter()
        .map(|page| encode_page(op, page))
        .collect()
}

/// Write pages for key-ordered colours, validated against a board layout.
///
/// Slots the layout does not name keep their blank record (id = slot, black),
/// exactly like the vendor's zero-filled buffer.
pub fn encode_keys_write(
    family: Family,
    layout: &Layout,
    colours: &[Rgb],
) -> Result<Vec<Report>, Error> {
    if colours.len() != layout.key_count() {
        return Err(Error::Layout(format!(
            "{} cores para {} teclas",
            colours.len(),
            layout.key_count()
        )));
    }
    let mut block = Block::blank();
    for (key, rgb) in colours.iter().enumerate() {
        block.set_key_colour(layout, key, *rgb)?;
    }
    encode_block_write(family, &block)
}

/// `CLEAR_LED_DATA`: a bare frame with no payload (`102255-102262`).
///
/// The vendor goes through the generic sender, so the frame carries the
/// sender's defaults — content size 24 (`101260`) and the last-packet flag set
/// (`101271`) — and zero payload. Both bytes are reproduced here for byte
/// fidelity; the firmware ignores the size on a clear.
pub fn encode_clear(family: Family) -> Report {
    let mut report = [0u8; REPORT_LEN];
    report[0] = REQUEST_HEADER;
    report[1] = family.clear_led_data();
    report[2] = 24;
    report[6] = 1;
    report
}

/// The 384-byte colour block as flash pages: `GET_LED_DATA`'s pager, 7 pages of
/// 56, the last 48, address = page × 56 (`102097-102116`).
pub fn encode_flash_pages(family: Family, colours: &[u8]) -> Result<Vec<Report>, Error> {
    let op = family.led_data();
    paginate(COLOUR_BYTES, Some(colours))?
        .iter()
        .map(|page| encode_page(op, page))
        .collect()
}

/// Read back the 384-byte colour block from `GET_LED_DATA` pages.
pub fn decode_flash_pages(family: Family, replies: &[Report]) -> Result<Vec<u8>, Error> {
    join_pages(&reply_bytes(replies), family.led_data(), COLOUR_BYTES)
}

/// `SET_LED_DATA` write pages for the 384-byte block.
///
/// Header `[0xAA, 0x42, pageHi, pageLo, totalHi, totalLo]` (`102337-102343`).
/// The vendor's total is `len / 56 + 1`, which equals the page count for 384
/// (7) but overshoots by one when the length is an exact multiple of 56; this
/// module reproduces the vendor expression and leaves that edge case open.
pub fn encode_led_data_pages(family: Family, colours: &[u8]) -> Result<Vec<Report>, Error> {
    if colours.len() != COLOUR_BYTES {
        return Err(Error::Payload(colours.len()));
    }
    let op = family.led_data_set();
    let total = (colours.len() / PAGE_BYTES + 1) as u16;
    let mut out = Vec::new();
    for page in paginate(COLOUR_BYTES, Some(colours))? {
        let mut report = [0u8; REPORT_LEN];
        report[0] = REQUEST_HEADER;
        report[1] = op;
        report[2] = (page.index as u16 >> 8) as u8;
        report[3] = page.index;
        report[4] = (total >> 8) as u8;
        report[5] = total as u8;
        report[BLOCK_OFFSET..].copy_from_slice(&page.payload);
        out.push(report);
    }
    Ok(out)
}

// --------------------------------------------------------------- 2.4 GHz

/// RGB565 to 8-bit channels: `r = (n >> 11 & 31) << 3`, `g = (n >> 5 & 63) << 2`,
/// `b = (n & 31) << 3` (`101961-101963`).
pub fn rgb565(value: u16) -> Rgb {
    Rgb::new(
        ((value >> 11 & 31) << 3) as u8,
        ((value >> 5 & 63) << 2) as u8,
        ((value & 31) << 3) as u8,
    )
}

/// `GET_ALL_LIGHTS_RGB_24G` request for one page index: 4-byte header
/// `[0xAA, 0x37, page, 0]` (`101942-101951`).
pub fn encode_24g_page(family: Family, page: u8) -> Report {
    let mut report = [0u8; REPORT_LEN];
    report[0] = REQUEST_HEADER;
    report[1] = family.all_lights_rgb_24g();
    report[2] = page;
    report[3] = 0;
    report
}

/// Decode one `0x37` reply: colours in LED order plus the battery byte the
/// vendor reads from byte 3 of the first reply (`101955-101968`).
pub fn decode_24g_page(family: Family, reply: &[u8], leds: usize) -> Result<(Vec<Rgb>, u8), Error> {
    if reply.len() != REPORT_LEN {
        return Err(Error::ReportLength(reply.len()));
    }
    if reply[0] != REPLY_HEADER && reply[0] != REQUEST_HEADER {
        return Err(Error::Header {
            index: 0,
            got: reply[0],
            expected: REPLY_HEADER,
        });
    }
    if reply[1] != family.all_lights_rgb_24g() {
        return Err(Error::Opcode {
            got: reply[1],
            expected: family.all_lights_rgb_24g(),
        });
    }
    let body = &reply[4..];
    if leds * 2 > body.len() {
        return Err(Error::Range {
            what: "LEDs on a 0x37 page",
            value: (leds * 2).min(u16::MAX as usize) as u16,
            max: body.len() as u16,
        });
    }
    let mut colours = Vec::with_capacity(leds);
    for index in 0..leds {
        let at = index * 2;
        colours.push(rgb565(u16::from_be_bytes([body[at], body[at + 1]])));
    }
    Ok((colours, reply[3]))
}

/// `GET_ALL_LIGHTS_RGB_24G_64_BYTE` request: the LED id list, two bytes each,
/// `contentSize = ids × 2` (`101984-101996`).
pub fn encode_24g_64(family: Family, ids: &[u8]) -> Result<Report, Error> {
    if ids.is_empty() {
        return Err(Error::Payload(0));
    }
    let mut report = [0u8; REPORT_LEN];
    report[0] = REQUEST_HEADER;
    report[1] = family.all_lights_rgb_24g_64();
    report[2] = (ids.len() * 2).min(u8::MAX as usize) as u8;
    if BLOCK_OFFSET + ids.len() * 2 > REPORT_LEN {
        return Err(Error::Payload(ids.len() * 2));
    }
    for (index, id) in ids.iter().enumerate() {
        report[BLOCK_OFFSET + index * 2] = *id;
        report[BLOCK_OFFSET + index * 2 + 1] = 0;
    }
    Ok(report)
}

/// Decode a `0x3B` reply: colours in the order of the ids that were asked for,
/// battery at byte 5 (`101997-102013`).
pub fn decode_24g_64(
    family: Family,
    reply: &[u8],
    ids: &[u8],
) -> Result<(Vec<(u8, Rgb)>, u8), Error> {
    if reply.len() != REPORT_LEN {
        return Err(Error::ReportLength(reply.len()));
    }
    if reply[0] != REPLY_HEADER && reply[0] != REQUEST_HEADER {
        return Err(Error::Header {
            index: 0,
            got: reply[0],
            expected: REPLY_HEADER,
        });
    }
    if reply[1] != family.all_lights_rgb_24g_64() {
        return Err(Error::Opcode {
            got: reply[1],
            expected: family.all_lights_rgb_24g_64(),
        });
    }
    let body = &reply[BLOCK_OFFSET..];
    if ids.len() * 2 > body.len() {
        return Err(Error::Range {
            what: "LEDs on a 0x3B reply",
            value: (ids.len() * 2).min(u16::MAX as usize) as u16,
            max: body.len() as u16,
        });
    }
    let mut colours = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let at = index * 2;
        colours.push((*id, rgb565(u16::from_be_bytes([body[at], body[at + 1]]))));
    }
    Ok((colours, reply[5]))
}
