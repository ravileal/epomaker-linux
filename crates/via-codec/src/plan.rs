//! Bulk keymap transfers: geometry, chunk planning and reassembly.
//!
//! The dynamic keymap is one flat byte array on the device, addressed by a
//! 16-bit offset, and the protocol only lets you move **28 bytes per report**
//! (`DYNAMIC_KEYMAP_GET_BUFFER` / `SET_BUFFER`). There is no "read the whole
//! keymap" command, and no "how big is it" command either: the host derives the
//! size from the keyboard definition — `layers × rows × cols × 2` — and reads
//! the layer count from the device with `GET_LAYER_COUNT`.
//!
//! This module owns that arithmetic. It is pure: no I/O, no HID, no timing. A
//! caller loops over [`Plan::read_requests`], feeds the replies back into
//! [`Plan::assemble`], and gets the exact bytes it asked for or a precise error.

use crate::error::Error;
use crate::frame::{Report, MAX_DATA};
use crate::keycode::Keycode;
use crate::request::Request;
use crate::response::Response;

/// QMK's `DYNAMIC_KEYMAP_LAYER_COUNT` ceiling.
pub const MAX_LAYERS: u8 = 32;
/// Largest matrix height accepted here (QMK caps `MATRIX_ROWS` at 16).
pub const MAX_ROWS: u8 = 16;
/// Largest matrix width accepted here (QMK caps `MATRIX_COLS` at 32).
pub const MAX_COLS: u8 = 32;
/// Bytes a single keycode occupies in the dynamic keymap.
pub const BYTES_PER_KEYCODE: usize = 2;
/// Highest address the 16-bit offset field can name.
pub const MAX_BUFFER_BYTES: usize = u16::MAX as usize;

/// Which flat buffer a [`Plan`] moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BufferKind {
    /// `DYNAMIC_KEYMAP_GET_BUFFER` / `SET_BUFFER` (`0x12` / `0x13`).
    Keymap,
    /// `MACRO_GET_BUFFER` / `SET_BUFFER` (`0x0E` / `0x0F`).
    Macro,
}

impl BufferKind {
    pub const fn name(self) -> &'static str {
        match self {
            BufferKind::Keymap => "keymap",
            BufferKind::Macro => "macro",
        }
    }

    fn read_command(self) -> u8 {
        match self {
            BufferKind::Keymap => crate::command::CommandId::GetBuffer.as_u8(),
            BufferKind::Macro => crate::command::CommandId::MacroGetBuffer.as_u8(),
        }
    }
}

/// Matrix dimensions plus layer count, as declared by the keyboard definition.
///
/// `layers == 0` is legal and means "nothing to transfer" — a keyboard that
/// reports `GET_LAYER_COUNT = 0` (or a definition still being filled in) must
/// not produce a single bogus request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Geometry {
    layers: u8,
    rows: u8,
    cols: u8,
}

impl Geometry {
    /// Validate dimensions before any request is built.
    pub fn new(layers: u8, rows: u8, cols: u8) -> Result<Self, Error> {
        if layers > MAX_LAYERS || rows == 0 || rows > MAX_ROWS || cols == 0 || cols > MAX_COLS {
            return Err(Error::InvalidGeometry {
                layers,
                rows,
                cols,
                max_layers: MAX_LAYERS,
                max_rows: MAX_ROWS,
                max_cols: MAX_COLS,
            });
        }
        Ok(Self { layers, rows, cols })
    }

    /// Geometry for a layer count reported by the device.
    pub fn from_device(layer_count: u8, rows: u8, cols: u8) -> Result<Self, Error> {
        Self::new(layer_count, rows, cols)
    }

    pub const fn layers(&self) -> u8 {
        self.layers
    }

    pub const fn rows(&self) -> u8 {
        self.rows
    }

    pub const fn cols(&self) -> u8 {
        self.cols
    }

    /// Keycodes in one layer.
    pub fn keycodes_per_layer(&self) -> usize {
        self.rows as usize * self.cols as usize
    }

    /// Keycodes across every layer.
    pub fn total_keycodes(&self) -> usize {
        self.keycodes_per_layer() * self.layers as usize
    }

    /// Size of the flat keymap buffer in bytes.
    pub fn bytes(&self) -> usize {
        self.total_keycodes() * BYTES_PER_KEYCODE
    }

    pub fn is_empty(&self) -> bool {
        self.layers == 0
    }

    /// Byte offset of one slot inside the flat buffer.
    pub fn offset_of(&self, layer: u8, row: u8, col: u8) -> Result<usize, Error> {
        if layer >= self.layers || row >= self.rows || col >= self.cols {
            return Err(Error::SlotOutOfRange { layer, row, col });
        }
        let index = layer as usize * self.keycodes_per_layer()
            + row as usize * self.cols as usize
            + col as usize;
        Ok(index * BYTES_PER_KEYCODE)
    }

    /// Read one slot out of a flat buffer (little-endian pairs, as stored).
    pub fn keycode_at(&self, blob: &[u8], layer: u8, row: u8, col: u8) -> Result<Keycode, Error> {
        let offset = self.offset_of(layer, row, col)?;
        let pair = blob.get(offset..offset + 2).ok_or(Error::LengthMismatch {
            len: blob.len(),
            expected: offset + 2,
        })?;
        Ok(Keycode::from_buffer([pair[0], pair[1]]))
    }

    /// Split a flat keymap buffer into keycodes, little-endian in pairs.
    pub fn decode_keymap(&self, blob: &[u8]) -> Result<Vec<Keycode>, Error> {
        if blob.len() != self.bytes() {
            return Err(Error::LengthMismatch {
                len: blob.len(),
                expected: self.bytes(),
            });
        }
        Ok(blob
            .as_chunks::<BYTES_PER_KEYCODE>()
            .0
            .iter()
            .map(|pair| Keycode::from_buffer(*pair))
            .collect())
    }

    /// Flatten keycodes into a keymap buffer.
    pub fn encode_keymap(&self, keycodes: &[Keycode]) -> Result<Vec<u8>, Error> {
        if keycodes.len() != self.total_keycodes() {
            return Err(Error::LengthMismatch {
                len: keycodes.len() * BYTES_PER_KEYCODE,
                expected: self.bytes(),
            });
        }
        Ok(keycodes
            .iter()
            .flat_map(|keycode| keycode.to_buffer())
            .collect())
    }
}

/// One `GET_BUFFER` / `SET_BUFFER` transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Chunk {
    /// Byte offset of the first data byte inside the flat buffer.
    pub offset: u16,
    /// Number of data bytes this chunk moves, 1..=28.
    pub len: u8,
}

/// A chunked transfer over a flat device buffer.
///
/// `Plan::macro(size)` is the same machinery applied to the macro buffer,
/// whose size *can* be queried (`0x0D` → [`Response::MacroBufferSize`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    kind: BufferKind,
    total: usize,
    chunks: Vec<Chunk>,
}

impl Plan {
    /// Plan a transfer of `total` bytes of `kind`.
    pub fn new(kind: BufferKind, total: usize) -> Result<Self, Error> {
        if total > MAX_BUFFER_BYTES {
            return Err(Error::BufferTooLarge {
                total,
                max: MAX_BUFFER_BYTES,
            });
        }
        let mut chunks = Vec::with_capacity(total.div_ceil(MAX_DATA));
        let mut offset = 0usize;
        while offset < total {
            let len = (total - offset).min(MAX_DATA) as u8;
            chunks.push(Chunk {
                offset: offset as u16,
                len,
            });
            offset += len as usize;
        }
        Ok(Self {
            kind,
            total,
            chunks,
        })
    }

    /// Plan a full keymap read/write from the definition geometry.
    pub fn keymap(geometry: &Geometry) -> Result<Self, Error> {
        Self::new(BufferKind::Keymap, geometry.bytes())
    }

    /// Plan a macro-buffer transfer from the size reported by `0x0D`.
    pub fn macro_buffer(size: u16) -> Result<Self, Error> {
        Self::new(BufferKind::Macro, size as usize)
    }

    pub const fn kind(&self) -> BufferKind {
        self.kind
    }

    /// Total bytes moved.
    pub const fn total(&self) -> usize {
        self.total
    }

    /// Number of reports needed.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// `GET_BUFFER` / `MACRO_GET_BUFFER` requests, in offset order.
    pub fn read_requests(&self) -> Vec<Request> {
        match self.kind {
            BufferKind::Keymap => self
                .chunks
                .iter()
                .map(|chunk| Request::get_buffer(chunk.offset, chunk.len))
                .collect(),
            BufferKind::Macro => self
                .chunks
                .iter()
                .map(|chunk| Request::macro_get_buffer(chunk.offset, chunk.len))
                .collect(),
        }
    }

    /// `SET_BUFFER` / `MACRO_SET_BUFFER` requests for a complete blob.
    ///
    /// The blob must be exactly [`Plan::total`] bytes: a short buffer would
    /// leave a half-written keymap on the device, which is worse than failing.
    pub fn write_requests(&self, blob: &[u8]) -> Result<Vec<Request>, Error> {
        if blob.len() != self.total {
            return Err(Error::LengthMismatch {
                len: blob.len(),
                expected: self.total,
            });
        }
        Ok(self
            .chunks
            .iter()
            .map(|chunk| {
                let start = chunk.offset as usize;
                let end = start + chunk.len as usize;
                match self.kind {
                    BufferKind::Keymap => {
                        Request::set_buffer(chunk.offset, blob[start..end].to_vec())
                    }
                    BufferKind::Macro => {
                        Request::macro_set_buffer(chunk.offset, blob[start..end].to_vec())
                    }
                }
            })
            .collect())
    }

    /// Reassemble the flat buffer from device replies.
    ///
    /// Every reply is checked against its chunk: the echoed offset and the
    /// echoed size must match, so a dropped or reordered report is detected
    /// instead of silently splicing two different regions together.
    pub fn assemble(&self, replies: &[Report]) -> Result<Vec<u8>, Error> {
        if replies.len() != self.chunks.len() {
            return Err(Error::ReplyCount {
                expected: self.chunks.len(),
                got: replies.len(),
            });
        }
        let mut out = Vec::with_capacity(self.total);
        for (index, (chunk, reply)) in self.chunks.iter().zip(replies).enumerate() {
            let response = Response::decode(reply)?;
            let (offset, data) = match (&self.kind, &response) {
                (BufferKind::Keymap, Response::KeymapChunk { offset, data }) => (*offset, data),
                (BufferKind::Macro, Response::MacroChunk { offset, data }) => (*offset, data),
                _ => {
                    return Err(Error::ReplyMismatch {
                        index,
                        expected_offset: chunk.offset,
                        expected_len: chunk.len,
                        got: format!("{response:?}"),
                    })
                }
            };
            if offset != chunk.offset || data.len() != chunk.len as usize {
                return Err(Error::ReplyMismatch {
                    index,
                    expected_offset: chunk.offset,
                    expected_len: chunk.len,
                    got: format!("offset {offset} with {} data bytes", data.len()),
                });
            }
            out.extend_from_slice(data);
        }
        Ok(out)
    }

    /// Command byte a reply to this plan must carry.
    pub fn reply_command(&self) -> u8 {
        self.kind.read_command()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_replies(plan: &Plan, blob: &[u8]) -> Vec<Report> {
        plan.chunks()
            .iter()
            .map(|chunk| {
                let start = chunk.offset as usize;
                let data = &blob[start..start + chunk.len as usize];
                match plan.kind() {
                    BufferKind::Keymap => Response::KeymapChunk {
                        offset: chunk.offset,
                        data: data.to_vec(),
                    },
                    BufferKind::Macro => Response::MacroChunk {
                        offset: chunk.offset,
                        data: data.to_vec(),
                    },
                }
                .encode()
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn geometry_rejects_impossible_dimensions() {
        assert!(Geometry::new(0, 4, 12).is_ok(), "zero layers is legal");
        assert!(Geometry::new(32, 16, 32).is_ok(), "max is legal");

        for (layers, rows, cols) in [(33, 4, 12), (1, 0, 12), (1, 17, 12), (1, 4, 0), (1, 4, 33)] {
            assert_eq!(
                Geometry::new(layers, rows, cols),
                Err(Error::InvalidGeometry {
                    layers,
                    rows,
                    cols,
                    max_layers: MAX_LAYERS,
                    max_rows: MAX_ROWS,
                    max_cols: MAX_COLS,
                })
            );
        }
    }

    #[test]
    fn geometry_sizes_and_offsets() {
        let geometry = Geometry::new(3, 4, 12).unwrap();
        assert_eq!(geometry.keycodes_per_layer(), 48);
        assert_eq!(geometry.total_keycodes(), 144);
        assert_eq!(geometry.bytes(), 288);
        assert!(!geometry.is_empty());

        assert_eq!(geometry.offset_of(0, 0, 0), Ok(0));
        assert_eq!(geometry.offset_of(0, 0, 11), Ok(22));
        assert_eq!(geometry.offset_of(0, 1, 0), Ok(24));
        assert_eq!(geometry.offset_of(1, 0, 0), Ok(96));
        assert_eq!(geometry.offset_of(2, 3, 11), Ok(286));

        assert_eq!(
            geometry.offset_of(3, 0, 0),
            Err(Error::SlotOutOfRange {
                layer: 3,
                row: 0,
                col: 0
            })
        );
        assert_eq!(
            geometry.offset_of(0, 4, 0),
            Err(Error::SlotOutOfRange {
                layer: 0,
                row: 4,
                col: 0
            })
        );
        assert_eq!(
            geometry.offset_of(0, 0, 12),
            Err(Error::SlotOutOfRange {
                layer: 0,
                row: 0,
                col: 12
            })
        );
    }

    #[test]
    fn keymap_bytes_are_keycode_pairs() {
        let geometry = Geometry::new(1, 1, 3).unwrap();
        let blob = [0x04, 0x00, 0x01, 0x00, 0xE9, 0x00];
        assert_eq!(
            geometry.decode_keymap(&blob).unwrap(),
            vec![Keycode(0x0004), Keycode::TRANSPARENT, Keycode(0x00E9)]
        );
        assert_eq!(
            geometry.keycode_at(&blob, 0, 0, 2).unwrap(),
            Keycode(0x00E9)
        );
        assert_eq!(
            geometry
                .encode_keymap(&geometry.decode_keymap(&blob).unwrap())
                .unwrap(),
            blob
        );
        assert_eq!(
            geometry.decode_keymap(&blob[..4]),
            Err(Error::LengthMismatch {
                len: 4,
                expected: 6
            })
        );
        assert_eq!(
            geometry.encode_keymap(&[Keycode::NO]),
            Err(Error::LengthMismatch {
                len: 2,
                expected: 6
            })
        );
    }

    #[test]
    fn chunking_matches_the_28_byte_window() {
        let plan = Plan::new(BufferKind::Keymap, 288).unwrap();
        assert_eq!(plan.chunk_count(), 11); // 10 * 28 + 8
        assert_eq!(plan.chunks()[0], Chunk { offset: 0, len: 28 });
        assert_eq!(
            plan.chunks()[9],
            Chunk {
                offset: 252,
                len: 28
            }
        );
        assert_eq!(
            plan.chunks()[10],
            Chunk {
                offset: 280,
                len: 8
            }
        );
        assert_eq!(
            plan.chunks().iter().map(|c| c.len as usize).sum::<usize>(),
            288
        );

        // Exact multiples produce no empty tail chunk.
        let plan = Plan::new(BufferKind::Keymap, 56).unwrap();
        assert_eq!(plan.chunk_count(), 2);
        assert_eq!(
            plan.chunks()[1],
            Chunk {
                offset: 28,
                len: 28
            }
        );

        // One byte still needs one report.
        let plan = Plan::new(BufferKind::Keymap, 1).unwrap();
        assert_eq!(plan.chunks(), &[Chunk { offset: 0, len: 1 }]);
    }

    #[test]
    fn zero_layers_needs_no_reports() {
        let geometry = Geometry::new(0, 6, 17).unwrap();
        let plan = Plan::keymap(&geometry).unwrap();
        assert_eq!(plan.total(), 0);
        assert!(plan.is_empty());
        assert!(plan.read_requests().is_empty());
        assert!(plan.write_requests(&[]).unwrap().is_empty());
        assert_eq!(plan.assemble(&[]).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn max_layer_count_is_planned_exactly() {
        // 32 layers × 8 rows × 16 cols = 4096 keycodes = 8192 bytes.
        let geometry = Geometry::new(MAX_LAYERS, 8, 16).unwrap();
        let plan = Plan::keymap(&geometry).unwrap();
        assert_eq!(plan.total(), 8192);
        assert_eq!(plan.chunk_count(), 293); // 292 * 28 = 8176, remainder 16
        let last = plan.chunks().last().unwrap();
        assert_eq!(
            *last,
            Chunk {
                offset: 8176,
                len: 16
            }
        );
        assert_eq!(plan.chunks()[0].offset, 0);
        // Every offset fits the 16-bit field.
        assert!(plan.chunks().iter().all(|c| c.offset < u16::MAX));
    }

    #[test]
    fn buffer_larger_than_16_bit_offsets_is_rejected() {
        assert!(Plan::new(BufferKind::Keymap, u16::MAX as usize).is_ok());
        assert_eq!(
            Plan::new(BufferKind::Keymap, 65_536),
            Err(Error::BufferTooLarge {
                total: 65_536,
                max: 65_535
            })
        );
    }

    #[test]
    fn read_requests_carry_ascending_offsets() {
        let geometry = Geometry::new(2, 3, 5).unwrap(); // 30 keycodes = 60 bytes
        let plan = Plan::keymap(&geometry).unwrap();
        let requests = plan.read_requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0], Request::get_buffer(0, 28));
        assert_eq!(requests[1], Request::get_buffer(28, 28));
        assert_eq!(requests[2], Request::get_buffer(56, 4));

        // The same plan for macros uses 0x0E.
        let macro_plan = Plan::macro_buffer(60).unwrap();
        let requests = macro_plan.read_requests();
        assert_eq!(requests[2], Request::macro_get_buffer(56, 4));
    }

    #[test]
    fn write_requests_split_the_blob() {
        let geometry = Geometry::new(1, 2, 8).unwrap(); // 16 keycodes = 32 bytes
        let plan = Plan::keymap(&geometry).unwrap();
        let blob: Vec<u8> = (0..32).collect();
        let requests = plan.write_requests(&blob).unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0], Request::set_buffer(0, blob[..28].to_vec()));
        assert_eq!(requests[1], Request::set_buffer(28, blob[28..].to_vec()));

        assert_eq!(
            plan.write_requests(&blob[..31]),
            Err(Error::LengthMismatch {
                len: 31,
                expected: 32
            })
        );
    }

    #[test]
    fn read_plan_round_trips_through_synthetic_replies() {
        let geometry = Geometry::new(3, 4, 12).unwrap();
        let plan = Plan::keymap(&geometry).unwrap();
        let blob: Vec<u8> = (0..plan.total()).map(|i| (i * 7 % 251) as u8).collect();

        let replies = synthetic_replies(&plan, &blob);
        assert_eq!(plan.assemble(&replies).unwrap(), blob);

        // Decoding the same bytes as keycodes keeps the little-endian pairs.
        let keycodes = geometry.decode_keymap(&blob).unwrap();
        assert_eq!(keycodes.len(), 144);
        assert_eq!(keycodes[0].to_buffer(), [blob[0], blob[1]]);
    }

    #[test]
    fn macro_plan_assembles_macro_replies() {
        let plan = Plan::macro_buffer(30).unwrap();
        let blob: Vec<u8> = (0..30).collect();
        let replies = synthetic_replies(&plan, &blob);
        assert_eq!(plan.assemble(&replies).unwrap(), blob);
    }

    #[test]
    fn assemble_rejects_wrong_count_offset_and_kind() {
        let geometry = Geometry::new(1, 2, 8).unwrap();
        let plan = Plan::keymap(&geometry).unwrap();
        let blob = vec![0u8; 32];
        let replies = synthetic_replies(&plan, &blob);

        assert_eq!(
            plan.assemble(&replies[..1]),
            Err(Error::ReplyCount {
                expected: 2,
                got: 1
            })
        );

        // Right shape, wrong offset: the reply describes a different region.
        let mut shifted = replies.clone();
        shifted[1] = Response::KeymapChunk {
            offset: 0,
            data: vec![0; 4],
        }
        .encode()
        .unwrap();
        match plan.assemble(&shifted) {
            Err(Error::ReplyMismatch {
                index,
                expected_offset,
                expected_len,
                ..
            }) => {
                assert_eq!(index, 1);
                assert_eq!(expected_offset, 28);
                assert_eq!(expected_len, 4);
            }
            other => panic!("expected ReplyMismatch, got {other:?}"),
        }

        // Macro replies do not satisfy a keymap plan.
        let mut wrong_kind = replies;
        wrong_kind[0] = Response::MacroChunk {
            offset: 0,
            data: vec![0; 28],
        }
        .encode()
        .unwrap();
        assert!(matches!(
            plan.assemble(&wrong_kind),
            Err(Error::ReplyMismatch { index: 0, .. })
        ));

        // An unhandled reply is an error, not silent data loss.
        let mut unhandled = vec![Report::empty(); 1];
        unhandled[0].set_byte(0, 0xFF);
        assert_eq!(
            plan.assemble(&unhandled),
            Err(Error::ReplyCount {
                expected: 2,
                got: 1
            })
        );
    }

    #[test]
    fn reply_command_matches_buffer_kind() {
        assert_eq!(
            Plan::new(BufferKind::Keymap, 1).unwrap().reply_command(),
            0x12
        );
        assert_eq!(
            Plan::new(BufferKind::Macro, 1).unwrap().reply_command(),
            0x0E
        );
    }
}
