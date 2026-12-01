//! Typed replies.
//!
//! QMK's `raw_hid_receive()` answers by **modifying the request buffer in
//! place** and echoing all 32 bytes back with `raw_hid_send()` (see
//! `quantum/via.c`). Consequences the decoders encode:
//!
//! * a reply always repeats the request's `layer` / `row` / `col` /
//!   `offset` / `size` bytes, which lets the host pair replies with requests
//!   without a sequence number (the protocol has none);
//! * write commands have no payload of their own — their "reply" is the
//!   unchanged buffer, represented here as [`Response::Echo`];
//! * an unknown command or value is reported by rewriting byte 0 to `0xFF`,
//!   which decodes to [`Response::Unhandled`].

use crate::command::{CommandId, KeyboardValueId, UNHANDLED_ID};
use crate::error::Error;
use crate::frame::{Report, MAX_CUSTOM_DATA, MAX_DATA};
use crate::keycode::Keycode;

/// Bytes of packed matrix data in a `GET_KEYBOARD_VALUE` reply.
const MATRIX_WINDOW: usize = MAX_DATA;

/// A decoded device answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// `GET_PROTOCOL_VERSION`.
    ProtocolVersion { version: u16 },
    /// `GET_KEYBOARD_VALUE 0x01`: milliseconds since boot.
    Uptime { ms: u32 },
    /// `GET_KEYBOARD_VALUE 0x02`: layout-option bitfield.
    LayoutOptions { bits: u32 },
    /// `GET_KEYBOARD_VALUE 0x03`: rows starting at `offset`.
    ///
    /// `rows` is always the full 28-byte page (`ceil(cols/8)` bytes per row,
    /// zero-padded); the firmware does not encode how many rows it filled.
    SwitchMatrix { offset: u8, rows: Vec<u8> },
    /// `GET_KEYBOARD_VALUE 0x04`.
    FirmwareVersion { version: u32 },
    /// `GET_KEYBOARD_VALUE 0x05` (firmware answers `UNHANDLED` to the read).
    DeviceIndication { value: u8 },
    /// `GET_KEYBOARD_VALUE 0x06`: QMK keycodes version, BCD.
    KeycodesVersion { version: u32 },
    /// `DYNAMIC_KEYMAP_GET_KEYCODE`.
    Keycode {
        layer: u8,
        row: u8,
        col: u8,
        keycode: Keycode,
    },
    /// `CUSTOM_GET`.
    ///
    /// The payload length is defined by the keyboard definition, not by the
    /// protocol, so `data` is the whole 29-byte window with firmware padding
    /// included: read the prefix the value ID promises.
    CustomValue {
        channel: u8,
        value_id: u8,
        data: Vec<u8>,
    },
    /// `DYNAMIC_KEYMAP_GET_BUFFER`, `data.len()` bytes at `offset`.
    KeymapChunk { offset: u16, data: Vec<u8> },
    /// `MACRO_GET_COUNT`.
    MacroCount { count: u8 },
    /// `MACRO_GET_BUFFER_SIZE`.
    MacroBufferSize { size: u16 },
    /// `MACRO_GET_BUFFER`.
    MacroChunk { offset: u16, data: Vec<u8> },
    /// `GET_LAYER_COUNT`.
    LayerCount { count: u8 },
    /// `DYNAMIC_KEYMAP_GET_ENCODER`.
    Encoder {
        layer: u8,
        encoder: u8,
        clockwise: bool,
        keycode: Keycode,
    },
    /// Reply to a write command: the request buffer came back untouched.
    Echo { command: CommandId, report: Report },
    /// Firmware rewrote byte 0 to `0xFF`.
    Unhandled,
}

impl Response {
    /// Command this reply belongs to, when it has one.
    pub const fn command(&self) -> Option<CommandId> {
        Some(match self {
            Response::ProtocolVersion { .. } => CommandId::GetProtocolVersion,
            Response::Uptime { .. }
            | Response::LayoutOptions { .. }
            | Response::SwitchMatrix { .. }
            | Response::FirmwareVersion { .. }
            | Response::DeviceIndication { .. }
            | Response::KeycodesVersion { .. } => CommandId::GetKeyboardValue,
            Response::Keycode { .. } => CommandId::GetKeycode,
            Response::CustomValue { .. } => CommandId::CustomGet,
            Response::KeymapChunk { .. } => CommandId::GetBuffer,
            Response::MacroCount { .. } => CommandId::MacroGetCount,
            Response::MacroBufferSize { .. } => CommandId::MacroGetBufferSize,
            Response::MacroChunk { .. } => CommandId::MacroGetBuffer,
            Response::LayerCount { .. } => CommandId::GetLayerCount,
            Response::Encoder { .. } => CommandId::GetEncoder,
            Response::Echo { command, .. } => *command,
            Response::Unhandled => return None,
        })
    }

    /// Firmware could not handle the request.
    pub const fn is_unhandled(&self) -> bool {
        matches!(self, Response::Unhandled)
    }

    /// The keycode carried by a slot read, if any.
    pub const fn keycode(&self) -> Option<Keycode> {
        match self {
            Response::Keycode { keycode, .. } | Response::Encoder { keycode, .. } => Some(*keycode),
            _ => None,
        }
    }

    /// `(offset, data)` for the two chunked-buffer replies.
    pub fn chunk(&self) -> Option<(u16, &[u8])> {
        match self {
            Response::KeymapChunk { offset, data } | Response::MacroChunk { offset, data } => {
                Some((*offset, data))
            }
            _ => None,
        }
    }

    /// Split a switch-matrix page into one integer per row.
    ///
    /// QMK packs each row into `ceil(cols / 8)` bytes, most significant byte
    /// first, and fills only whole rows in the 28-byte window (17 columns →
    /// 9 rows, 27 bytes). The width is not on the wire, so the caller supplies
    /// it from the keyboard definition; a trailing partial row is dropped.
    pub fn matrix_rows(&self, cols: u8) -> Vec<u32> {
        let Response::SwitchMatrix { rows, .. } = self else {
            return Vec::new();
        };
        let row_bytes = matrix_row_bytes(cols);
        // `cols == 0` is not a matrix; `chunks_exact(0)` would panic instead of
        // answering "no rows", which is the correct reading of a broken
        // keyboard definition.
        if row_bytes == 0 {
            return Vec::new();
        }
        rows.chunks_exact(row_bytes)
            .map(|chunk| {
                chunk
                    .iter()
                    .fold(0u32, |acc, byte| (acc << 8) | u32::from(*byte))
            })
            .collect()
    }

    /// Check that a write reply is the request echoed unchanged.
    ///
    /// Firmware echoes even writes, so this is the only affordable "did it
    /// land" check before reading the value back.
    pub fn verify_echo(&self, sent: &Report) -> Result<(), Error> {
        match self {
            Response::Echo { report, .. } if report == sent => Ok(()),
            Response::Unhandled => Err(Error::UnknownCommand(sent.command_byte())),
            _ => Err(Error::EchoMismatch {
                command: sent.command_byte(),
            }),
        }
    }

    /// Decode a 32-byte reply.
    pub fn decode(report: &Report) -> Result<Response, Error> {
        if report.command_byte() == UNHANDLED_ID {
            return Ok(Response::Unhandled);
        }
        let command = report.command()?;
        Ok(match command {
            CommandId::GetProtocolVersion => Response::ProtocolVersion {
                version: report.u16_be(1),
            },
            CommandId::GetKeyboardValue => match report.byte(1) {
                0x01 => Response::Uptime {
                    ms: report.u32_be(2),
                },
                0x02 => Response::LayoutOptions {
                    bits: report.u32_be(2),
                },
                0x03 => Response::SwitchMatrix {
                    offset: report.byte(2),
                    rows: report.as_array()[3..3 + MATRIX_WINDOW].to_vec(),
                },
                0x04 => Response::FirmwareVersion {
                    version: report.u32_be(2),
                },
                0x05 => Response::DeviceIndication {
                    value: report.byte(2),
                },
                0x06 => Response::KeycodesVersion {
                    version: report.u32_be(2),
                },
                other => return Err(Error::UnknownKeyboardValue(other)),
            },
            CommandId::GetKeycode => Response::Keycode {
                layer: report.byte(1),
                row: report.byte(2),
                col: report.byte(3),
                keycode: Keycode(report.u16_be(4)),
            },
            CommandId::CustomGet => Response::CustomValue {
                channel: report.byte(1),
                value_id: report.byte(2),
                data: report.as_array()[3..3 + MAX_CUSTOM_DATA].to_vec(),
            },
            CommandId::GetBuffer => {
                let data = chunk_data(report)?;
                Response::KeymapChunk {
                    offset: report.u16_be(1),
                    data,
                }
            }
            CommandId::MacroGetCount => Response::MacroCount {
                count: report.byte(1),
            },
            CommandId::MacroGetBufferSize => Response::MacroBufferSize {
                size: report.u16_be(1),
            },
            CommandId::MacroGetBuffer => {
                let data = chunk_data(report)?;
                Response::MacroChunk {
                    offset: report.u16_be(1),
                    data,
                }
            }
            CommandId::GetLayerCount => Response::LayerCount {
                count: report.byte(1),
            },
            CommandId::GetEncoder => Response::Encoder {
                layer: report.byte(1),
                encoder: report.byte(2),
                clockwise: report.byte(3) != 0,
                keycode: Keycode(report.u16_be(4)),
            },
            write => Response::Echo {
                command: write,
                report: *report,
            },
        })
    }

    /// Encode a reply, for fixtures and for a simulated keyboard.
    ///
    /// Mirrors [`Response::decode`] exactly; the round-trip is covered by tests.
    pub fn encode(&self) -> Result<Report, Error> {
        if let Response::Unhandled = self {
            let mut report = Report::empty();
            report.set_byte(0, UNHANDLED_ID);
            return Ok(report);
        }
        let command = match self.command() {
            Some(command) => command,
            None => return Err(Error::UnknownCommand(UNHANDLED_ID)),
        };
        let mut report = Report::for_command(command);
        match self {
            Response::ProtocolVersion { version } => report.set_u16_be(1, *version),
            Response::Uptime { ms } => {
                report.set_byte(1, KeyboardValueId::Uptime.as_u8());
                report.put_u32_be(2, *ms);
            }
            Response::LayoutOptions { bits } => {
                report.set_byte(1, KeyboardValueId::LayoutOptions.as_u8());
                report.put_u32_be(2, *bits);
            }
            Response::SwitchMatrix { offset, rows } => {
                if rows.len() > MATRIX_WINDOW {
                    return Err(Error::PayloadTooLong {
                        len: rows.len(),
                        max: MATRIX_WINDOW,
                    });
                }
                report.set_byte(1, KeyboardValueId::SwitchMatrixState.as_u8());
                report.set_byte(2, *offset);
                report.write_at(3, rows)?;
            }
            Response::FirmwareVersion { version } => {
                report.set_byte(1, KeyboardValueId::FirmwareVersion.as_u8());
                report.put_u32_be(2, *version);
            }
            Response::DeviceIndication { value } => {
                report.set_byte(1, KeyboardValueId::DeviceIndication.as_u8());
                report.set_byte(2, *value);
            }
            Response::KeycodesVersion { version } => {
                report.set_byte(1, KeyboardValueId::KeycodesVersion.as_u8());
                report.put_u32_be(2, *version);
            }
            Response::Keycode {
                layer,
                row,
                col,
                keycode,
            } => {
                report.set_byte(1, *layer);
                report.set_byte(2, *row);
                report.set_byte(3, *col);
                report.set_u16_be(4, keycode.raw());
            }
            Response::CustomValue {
                channel,
                value_id,
                data,
            } => {
                if data.len() > MAX_CUSTOM_DATA {
                    return Err(Error::PayloadTooLong {
                        len: data.len(),
                        max: MAX_CUSTOM_DATA,
                    });
                }
                report.set_byte(1, *channel);
                report.set_byte(2, *value_id);
                report.write_at(3, data)?;
            }
            Response::KeymapChunk { offset, data } | Response::MacroChunk { offset, data } => {
                if data.len() > MAX_DATA {
                    return Err(Error::PayloadTooLong {
                        len: data.len(),
                        max: MAX_DATA,
                    });
                }
                report.set_u16_be(1, *offset);
                report.set_byte(3, data.len() as u8);
                report.write_at(4, data)?;
            }
            Response::MacroCount { count } => report.set_byte(1, *count),
            Response::MacroBufferSize { size } => report.set_u16_be(1, *size),
            Response::LayerCount { count } => report.set_byte(1, *count),
            Response::Encoder {
                layer,
                encoder,
                clockwise,
                keycode,
            } => {
                report.set_byte(1, *layer);
                report.set_byte(2, *encoder);
                report.set_byte(3, u8::from(*clockwise));
                report.set_u16_be(4, keycode.raw());
            }
            Response::Echo { report: echoed, .. } => report = *echoed,
            Response::Unhandled => unreachable!("handled above"),
        }
        Ok(report)
    }
}

/// Bytes per packed matrix row for a given column count.
pub const fn matrix_row_bytes(cols: u8) -> usize {
    (cols as usize).div_ceil(8)
}

/// Read `[size, data...]` at bytes 3 and 4 of a chunked-buffer reply.
fn chunk_data(report: &Report) -> Result<Vec<u8>, Error> {
    let size = report.byte(3) as usize;
    if size > MAX_DATA {
        return Err(Error::ChunkTooLarge {
            size,
            max: MAX_DATA,
        });
    }
    Ok(report.as_array()[4..4 + size].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::check_protocol;

    #[test]
    fn protocol_version_is_big_endian() {
        let mut report = Report::for_command(CommandId::GetProtocolVersion);
        report.set_u16_be(1, 0x0009);
        let response = Response::decode(&report).unwrap();
        assert_eq!(response, Response::ProtocolVersion { version: 9 });
        assert_eq!(
            Response::decode(&report).unwrap().command(),
            Some(CommandId::GetProtocolVersion)
        );

        // Version 8 is below what the vendor bundle accepts.
        let mut old = Report::for_command(CommandId::GetProtocolVersion);
        old.set_u16_be(1, 0x0008);
        assert_eq!(
            check_protocol(8),
            Err(Error::ProtocolTooOld {
                version: 8,
                minimum: 9
            })
        );
    }

    #[test]
    fn uptime_and_counters_decode_as_u32() {
        let mut report = Report::for_command(CommandId::GetKeyboardValue);
        report.set_byte(1, 0x01);
        report.put_u32_be(2, 0x0102_0304);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::Uptime { ms: 0x0102_0304 }
        );

        report.set_byte(1, 0x04);
        report.put_u32_be(2, 0x0001_0000);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::FirmwareVersion { version: 0x1_0000 }
        );

        report.set_byte(1, 0x06);
        report.put_u32_be(2, 0x0006_0009);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::KeycodesVersion {
                version: 0x0006_0009
            }
        );
    }

    #[test]
    fn layout_options_decode_as_bitfield() {
        let mut report = Report::for_command(CommandId::GetKeyboardValue);
        report.set_byte(1, 0x02);
        report.put_u32_be(2, 0x0000_0006);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::LayoutOptions { bits: 0b110 }
        );
    }

    #[test]
    fn switch_matrix_carries_offset_and_28_bytes() {
        let mut report = Report::for_command(CommandId::GetKeyboardValue);
        report.set_byte(1, 0x03);
        report.set_byte(2, 4);
        report.set_byte(3, 0x01);
        report.set_byte(4, 0x80);
        let response = Response::decode(&report).unwrap();
        match &response {
            Response::SwitchMatrix { offset, rows } => {
                assert_eq!(*offset, 4);
                assert_eq!(rows.len(), 28);
                assert_eq!(&rows[..2], &[0x01, 0x80]);
            }
            other => panic!("unexpected {other:?}"),
        }

        // 4 columns fit one byte per row: the page holds 28 rows.
        let rows = response.matrix_rows(4);
        assert_eq!(rows.len(), 28);
        assert_eq!(&rows[..2], &[0x01, 0x80]);
        assert!(rows[2..].iter().all(|row| *row == 0));

        // 12 columns need two bytes per row, big-endian within the row.
        let mut wide = Report::for_command(CommandId::GetKeyboardValue);
        wide.set_byte(1, 0x03);
        wide.set_byte(3, 0x12);
        wide.set_byte(4, 0x34);
        let wide_rows = Response::decode(&wide).unwrap().matrix_rows(12);
        assert_eq!(wide_rows.len(), 14); // 28 bytes / 2 bytes per row
        assert_eq!(wide_rows[0], 0x1234);
        assert_eq!(&wide_rows[1..], &[0u32; 13]);
        assert_eq!(matrix_row_bytes(1), 1);
        assert_eq!(matrix_row_bytes(8), 1);
        assert_eq!(matrix_row_bytes(9), 2);
        assert_eq!(matrix_row_bytes(17), 3);
        assert_eq!(matrix_row_bytes(32), 4);
    }

    #[test]
    fn keycode_reply_repeats_slot_address() {
        let mut report = Report::for_command(CommandId::GetKeycode);
        report.set_byte(1, 2);
        report.set_byte(2, 3);
        report.set_byte(3, 4);
        report.set_u16_be(4, 0x0052);
        let response = Response::decode(&report).unwrap();
        assert_eq!(
            response,
            Response::Keycode {
                layer: 2,
                row: 3,
                col: 4,
                keycode: Keycode(0x0052)
            }
        );
        assert_eq!(response.keycode(), Some(Keycode(0x0052)));
    }

    #[test]
    fn custom_value_returns_channel_and_slot() {
        let mut report = Report::for_command(CommandId::CustomGet);
        report.set_byte(1, 3);
        report.set_byte(2, 2);
        report.set_byte(3, 100);
        report.set_byte(4, 200);
        match Response::decode(&report).unwrap() {
            Response::CustomValue {
                channel,
                value_id,
                data,
            } => {
                assert_eq!((channel, value_id), (3, 2));
                assert_eq!(data.len(), MAX_CUSTOM_DATA);
                assert_eq!(&data[..2], &[100, 200]);
                assert!(data[2..].iter().all(|b| *b == 0));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn buffer_reply_slices_exactly_size_bytes() {
        let mut report = Report::for_command(CommandId::GetBuffer);
        report.set_u16_be(1, 280);
        report.set_byte(3, 8);
        for (i, byte) in report.as_mut_array()[4..12].iter_mut().enumerate() {
            *byte = 0xA0 + i as u8;
        }
        report.set_byte(12, 0xFF); // padding must not leak into the chunk
        let response = Response::decode(&report).unwrap();
        assert_eq!(
            response,
            Response::KeymapChunk {
                offset: 280,
                data: vec![0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7]
            }
        );
        assert_eq!(
            response.chunk(),
            Some((280, &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7][..]))
        );
    }

    #[test]
    fn buffer_reply_rejects_oversized_length() {
        let mut report = Report::for_command(CommandId::GetBuffer);
        report.set_byte(3, 40);
        assert_eq!(
            Response::decode(&report),
            Err(Error::ChunkTooLarge { size: 40, max: 28 })
        );
    }

    #[test]
    fn layer_count_accepts_zero_and_maximum() {
        for count in [0u8, 1, 32] {
            let mut report = Report::for_command(CommandId::GetLayerCount);
            report.set_byte(1, count);
            assert_eq!(
                Response::decode(&report).unwrap(),
                Response::LayerCount { count }
            );
        }
    }

    #[test]
    fn macro_metadata_decode() {
        let mut report = Report::for_command(CommandId::MacroGetCount);
        report.set_byte(1, 8);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::MacroCount { count: 8 }
        );

        let mut report = Report::for_command(CommandId::MacroGetBufferSize);
        report.set_u16_be(1, 4000);
        assert_eq!(
            Response::decode(&report).unwrap(),
            Response::MacroBufferSize { size: 4000 }
        );
    }

    #[test]
    fn encoder_reply_has_direction() {
        for clockwise in [false, true] {
            let mut report = Report::for_command(CommandId::GetEncoder);
            report.set_byte(1, 1);
            report.set_byte(2, 0);
            report.set_byte(3, u8::from(clockwise));
            report.set_u16_be(4, 0x00E9);
            assert_eq!(
                Response::decode(&report).unwrap(),
                Response::Encoder {
                    layer: 1,
                    encoder: 0,
                    clockwise,
                    keycode: Keycode(0x00E9)
                }
            );
        }
    }

    #[test]
    fn write_replies_are_echoes() {
        let sent = crate::Request::set_keycode(0, 1, 2, Keycode(0x0004))
            .encode()
            .unwrap();
        let response = Response::decode(&sent).unwrap();
        assert_eq!(
            response,
            Response::Echo {
                command: CommandId::SetKeycode,
                report: sent
            }
        );
        assert_eq!(response.verify_echo(&sent), Ok(()));

        // A firmware that changed a byte did not accept the write verbatim.
        let mut altered = sent;
        altered.set_byte(6, 0xFF);
        assert_eq!(
            Response::decode(&altered).unwrap().verify_echo(&sent),
            Err(Error::EchoMismatch { command: 0x05 })
        );
    }

    #[test]
    fn unhandled_wins_over_unknown_command() {
        let mut report = Report::for_command(CommandId::GetLayerCount);
        report.set_byte(0, 0xFF);
        report.set_byte(1, 0xAA);
        let response = Response::decode(&report).unwrap();
        assert!(response.is_unhandled());
        assert_eq!(response.command(), None);
        assert_eq!(
            response.verify_echo(&report),
            Err(Error::UnknownCommand(0xFF))
        );
    }

    #[test]
    fn unknown_command_and_value_are_errors() {
        let mut report = Report::empty();
        report.set_byte(0, 0x33);
        assert_eq!(Response::decode(&report), Err(Error::UnknownCommand(0x33)));

        let mut report = Report::for_command(CommandId::GetKeyboardValue);
        report.set_byte(1, 0x09);
        assert_eq!(
            Response::decode(&report),
            Err(Error::UnknownKeyboardValue(0x09))
        );
    }

    #[test]
    fn every_response_variant_round_trips() {
        let variants = vec![
            Response::ProtocolVersion { version: 0x000D },
            Response::Uptime { ms: 12_345 },
            Response::LayoutOptions { bits: 0xDEAD_BEEF },
            Response::SwitchMatrix {
                offset: 7,
                rows: {
                    let mut rows = vec![0u8; MAX_DATA];
                    rows[..3].copy_from_slice(&[1, 2, 3]);
                    rows
                },
            },
            Response::FirmwareVersion {
                version: 0x0102_0304,
            },
            Response::DeviceIndication { value: 5 },
            Response::KeycodesVersion {
                version: 0x0006_0009,
            },
            Response::Keycode {
                layer: 1,
                row: 2,
                col: 3,
                keycode: Keycode(0x00E9),
            },
            Response::CustomValue {
                channel: 0,
                value_id: 9,
                data: {
                    let mut data = vec![0u8; MAX_CUSTOM_DATA];
                    data[..2].copy_from_slice(&[0xAA, 0xBB]);
                    data
                },
            },
            Response::KeymapChunk {
                offset: 512,
                data: vec![0; 28],
            },
            Response::MacroCount { count: 4 },
            Response::MacroBufferSize { size: 1024 },
            Response::MacroChunk {
                offset: 0,
                data: vec![1, 2, 3],
            },
            Response::LayerCount { count: 32 },
            Response::Encoder {
                layer: 0,
                encoder: 3,
                clockwise: true,
                keycode: Keycode::NO,
            },
            Response::Echo {
                command: CommandId::ResetKeymap,
                report: Report::for_command(CommandId::ResetKeymap),
            },
            Response::Unhandled,
        ];
        for response in variants {
            let report = response.encode().unwrap();
            assert_eq!(
                Response::decode(&report).unwrap(),
                response,
                "round trip failed for {response:?}"
            );
        }
    }

    #[test]
    fn encode_rejects_oversized_chunks_and_custom_data() {
        assert_eq!(
            Response::KeymapChunk {
                offset: 0,
                data: vec![0; 29]
            }
            .encode(),
            Err(Error::PayloadTooLong { len: 29, max: 28 })
        );
        assert_eq!(
            Response::CustomValue {
                channel: 0,
                value_id: 0,
                data: vec![0; 30]
            }
            .encode(),
            Err(Error::PayloadTooLong { len: 30, max: 29 })
        );
    }
}
