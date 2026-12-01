//! Typed requests: one variant per command, encoded to a 32-byte [`Report`].
//!
//! Byte layouts follow QMK `quantum/via.c` (`raw_hid_receive`, the reference
//! implementation every VIA firmware is built from) and
//! <https://www.caniusevia.com/docs/specification>. The VIA app
//! (<https://github.com/the-via/app>) is the host-side peer and uses the same
//! layouts; the vendor bundle of the ten QMK/VIA EPOMAKER boards matches it.
//!
//! Every `GET_*` reply is the request buffer echoed back with the answer
//! written into it, which is why the decoders in [`crate::response`] can
//! re-read layer/row/column from a reply.

use crate::command::{ChannelId, CommandId, KeyboardValueId};
use crate::error::Error;
use crate::frame::{Report, MAX_DATA};
use crate::keycode::Keycode;

/// Longest data blob a `CUSTOM_SET` can carry: 32 − command − channel − value id.
pub use crate::frame::MAX_CUSTOM_DATA;

/// A request the host can put on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Ask for the protocol version (`0x01`).
    GetProtocolVersion,
    /// Ask for one keyboard value (`0x02`). `index` is the first matrix *row*
    /// to report for [`KeyboardValueId::SwitchMatrixState`], and 0 otherwise.
    GetKeyboardValue { value: KeyboardValueId, index: u8 },
    /// Write one keyboard value (`0x03`); `data` is the value's raw bytes.
    SetKeyboardValue {
        value: KeyboardValueId,
        data: Vec<u8>,
    },
    /// Read one dynamic-keymap slot (`0x04`).
    GetKeycode { layer: u8, row: u8, col: u8 },
    /// Write one dynamic-keymap slot (`0x05`).
    SetKeycode {
        layer: u8,
        row: u8,
        col: u8,
        keycode: Keycode,
    },
    /// Restore the compiled keymap (`0x06`).
    ResetKeymap,
    /// Write a channel-scoped custom value (`0x07`).
    CustomSet {
        channel: u8,
        value_id: u8,
        data: Vec<u8>,
    },
    /// Read a channel-scoped custom value (`0x08`).
    CustomGet { channel: u8, value_id: u8 },
    /// Persist the current custom-value state (`0x09`).
    CustomSave { channel: u8 },
    /// Invalidate EEPROM and reload defaults (`0x0A`).
    EepromReset,
    /// Reboot into the bootloader (`0x0B`).
    BootloaderJump,
    /// Number of macros (`0x0C`).
    MacroGetCount,
    /// Size of the macro buffer in bytes (`0x0D`).
    MacroGetBufferSize,
    /// Read `size` bytes of the macro buffer at `offset` (`0x0E`).
    MacroGetBuffer { offset: u16, size: u8 },
    /// Write a blob into the macro buffer at `offset` (`0x0F`).
    MacroSetBuffer { offset: u16, data: Vec<u8> },
    /// Clear all macros (`0x10`).
    MacroReset,
    /// Number of dynamic-keymap layers (`0x11`).
    GetLayerCount,
    /// Read `size` bytes of the keymap buffer at `offset` (`0x12`).
    GetBuffer { offset: u16, size: u8 },
    /// Write a blob into the keymap buffer at `offset` (`0x13`).
    SetBuffer { offset: u16, data: Vec<u8> },
    /// Read one encoder slot (`0x14`).
    GetEncoder {
        layer: u8,
        encoder: u8,
        clockwise: bool,
    },
    /// Write one encoder slot (`0x15`).
    SetEncoder {
        layer: u8,
        encoder: u8,
        clockwise: bool,
        keycode: Keycode,
    },
}

impl Request {
    // ---- constructors -------------------------------------------------

    /// `GET_PROTOCOL_VERSION`.
    pub const fn get_protocol_version() -> Self {
        Request::GetProtocolVersion
    }

    /// `GET_KEYBOARD_VALUE` for a value with no index byte.
    pub const fn get_keyboard_value(value: KeyboardValueId) -> Self {
        Request::GetKeyboardValue { value, index: 0 }
    }

    /// `GET_KEYBOARD_VALUE` for the packed switch matrix.
    pub const fn get_switch_matrix(offset: u8) -> Self {
        Request::GetKeyboardValue {
            value: KeyboardValueId::SwitchMatrixState,
            index: offset,
        }
    }

    /// `SET_KEYBOARD_VALUE` for the layout-option bitfield.
    pub fn set_layout_options(bits: u32) -> Self {
        Request::SetKeyboardValue {
            value: KeyboardValueId::LayoutOptions,
            data: bits.to_be_bytes().to_vec(),
        }
    }

    /// `SET_KEYBOARD_VALUE` for the LED indication value.
    pub fn set_device_indication(value: u8) -> Self {
        Request::SetKeyboardValue {
            value: KeyboardValueId::DeviceIndication,
            data: vec![value],
        }
    }

    /// `DYNAMIC_KEYMAP_GET_KEYCODE`.
    pub const fn get_keycode(layer: u8, row: u8, col: u8) -> Self {
        Request::GetKeycode { layer, row, col }
    }

    /// `DYNAMIC_KEYMAP_SET_KEYCODE`.
    pub const fn set_keycode(layer: u8, row: u8, col: u8, keycode: Keycode) -> Self {
        Request::SetKeycode {
            layer,
            row,
            col,
            keycode,
        }
    }

    /// `CUSTOM_SET` on a named channel.
    pub fn custom_set(channel: ChannelId, value_id: u8, data: impl Into<Vec<u8>>) -> Self {
        Request::CustomSet {
            channel: channel.as_u8(),
            value_id,
            data: data.into(),
        }
    }

    /// `CUSTOM_GET` on a named channel.
    pub const fn custom_get(channel: ChannelId, value_id: u8) -> Self {
        Request::CustomGet {
            channel: channel.as_u8(),
            value_id,
        }
    }

    /// `CUSTOM_SAVE` on a named channel.
    pub const fn custom_save(channel: ChannelId) -> Self {
        Request::CustomSave {
            channel: channel.as_u8(),
        }
    }

    /// `DYNAMIC_KEYMAP_GET_BUFFER`.
    pub const fn get_buffer(offset: u16, size: u8) -> Self {
        Request::GetBuffer { offset, size }
    }

    /// `DYNAMIC_KEYMAP_SET_BUFFER`.
    pub fn set_buffer(offset: u16, data: impl Into<Vec<u8>>) -> Self {
        Request::SetBuffer {
            offset,
            data: data.into(),
        }
    }

    /// `DYNAMIC_KEYMAP_GET_ENCODER`.
    pub const fn get_encoder(layer: u8, encoder: u8, clockwise: bool) -> Self {
        Request::GetEncoder {
            layer,
            encoder,
            clockwise,
        }
    }

    /// `DYNAMIC_KEYMAP_SET_ENCODER`.
    pub const fn set_encoder(layer: u8, encoder: u8, clockwise: bool, keycode: Keycode) -> Self {
        Request::SetEncoder {
            layer,
            encoder,
            clockwise,
            keycode,
        }
    }

    /// `DYNAMIC_KEYMAP_MACRO_GET_BUFFER`.
    pub const fn macro_get_buffer(offset: u16, size: u8) -> Self {
        Request::MacroGetBuffer { offset, size }
    }

    /// `DYNAMIC_KEYMAP_MACRO_SET_BUFFER`.
    pub fn macro_set_buffer(offset: u16, data: impl Into<Vec<u8>>) -> Self {
        Request::MacroSetBuffer {
            offset,
            data: data.into(),
        }
    }

    // ---- small helpers -------------------------------------------------

    /// Command ID of this request.
    pub const fn command(&self) -> CommandId {
        match self {
            Request::GetProtocolVersion => CommandId::GetProtocolVersion,
            Request::GetKeyboardValue { .. } => CommandId::GetKeyboardValue,
            Request::SetKeyboardValue { .. } => CommandId::SetKeyboardValue,
            Request::GetKeycode { .. } => CommandId::GetKeycode,
            Request::SetKeycode { .. } => CommandId::SetKeycode,
            Request::ResetKeymap => CommandId::ResetKeymap,
            Request::CustomSet { .. } => CommandId::CustomSet,
            Request::CustomGet { .. } => CommandId::CustomGet,
            Request::CustomSave { .. } => CommandId::CustomSave,
            Request::EepromReset => CommandId::EepromReset,
            Request::BootloaderJump => CommandId::BootloaderJump,
            Request::MacroGetCount => CommandId::MacroGetCount,
            Request::MacroGetBufferSize => CommandId::MacroGetBufferSize,
            Request::MacroGetBuffer { .. } => CommandId::MacroGetBuffer,
            Request::MacroSetBuffer { .. } => CommandId::MacroSetBuffer,
            Request::MacroReset => CommandId::MacroReset,
            Request::GetLayerCount => CommandId::GetLayerCount,
            Request::GetBuffer { .. } => CommandId::GetBuffer,
            Request::SetBuffer { .. } => CommandId::SetBuffer,
            Request::GetEncoder { .. } => CommandId::GetEncoder,
            Request::SetEncoder { .. } => CommandId::SetEncoder,
        }
    }

    /// Whether the host should wait for a reply.
    pub const fn expects_reply(&self) -> bool {
        self.command().expects_reply()
    }

    // ---- encoding ------------------------------------------------------

    /// Encode to a padded 32-byte report.
    ///
    /// Fails instead of truncating when a blob does not fit, and for value
    /// writes the firmware does not implement.
    pub fn encode(&self) -> Result<Report, Error> {
        let mut report = Report::for_command(self.command());
        match self {
            Request::GetProtocolVersion
            | Request::ResetKeymap
            | Request::EepromReset
            | Request::BootloaderJump
            | Request::MacroGetCount
            | Request::MacroGetBufferSize
            | Request::MacroReset
            | Request::GetLayerCount => {}

            Request::GetKeyboardValue { value, index } => {
                report.set_byte(1, value.as_u8());
                report.set_byte(2, *index);
            }
            Request::SetKeyboardValue { value, data } => {
                let want = match value {
                    KeyboardValueId::LayoutOptions => 4,
                    KeyboardValueId::DeviceIndication => 1,
                    other => {
                        return Err(Error::ValueNotWritable {
                            value: other.as_u8(),
                        })
                    }
                };
                if data.len() != want {
                    return Err(Error::PayloadTooShort {
                        len: data.len(),
                        need: want,
                    });
                }
                report.set_byte(1, value.as_u8());
                report.write_at(2, data)?;
            }
            Request::GetKeycode { layer, row, col } => {
                report.set_byte(1, *layer);
                report.set_byte(2, *row);
                report.set_byte(3, *col);
            }
            Request::SetKeycode {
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
            Request::CustomSet {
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
            Request::CustomGet { channel, value_id } => {
                report.set_byte(1, *channel);
                report.set_byte(2, *value_id);
            }
            Request::CustomSave { channel } => {
                report.set_byte(1, *channel);
            }
            Request::MacroGetBuffer { offset, size } => {
                check_chunk_size(*size)?;
                report.set_u16_be(1, *offset);
                report.set_byte(3, *size);
            }
            Request::MacroSetBuffer { offset, data } => {
                encode_chunk(&mut report, *offset, data)?;
            }
            Request::GetBuffer { offset, size } => {
                check_chunk_size(*size)?;
                report.set_u16_be(1, *offset);
                report.set_byte(3, *size);
            }
            Request::SetBuffer { offset, data } => {
                encode_chunk(&mut report, *offset, data)?;
            }
            Request::GetEncoder {
                layer,
                encoder,
                clockwise,
            } => {
                report.set_byte(1, *layer);
                report.set_byte(2, *encoder);
                report.set_byte(3, u8::from(*clockwise));
            }
            Request::SetEncoder {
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
        }
        Ok(report)
    }

    /// Decode a report back into a typed request.
    ///
    /// `CUSTOM_SET` and `MACRO_SET_BUFFER` / `SET_BUFFER` obviously cannot
    /// recover how many of their trailing bytes were real data; their decoders
    /// return the whole data window (29 and 28 bytes) with firmware padding
    /// included.
    pub fn decode(report: &Report) -> Result<Request, Error> {
        let command = report.command()?;
        Ok(match command {
            CommandId::GetProtocolVersion => Request::GetProtocolVersion,
            CommandId::GetKeyboardValue => {
                let value = KeyboardValueId::try_from(report.byte(1))?;
                Request::GetKeyboardValue {
                    value,
                    index: report.byte(2),
                }
            }
            CommandId::SetKeyboardValue => {
                let value = KeyboardValueId::try_from(report.byte(1))?;
                let data = match value {
                    KeyboardValueId::LayoutOptions => report.as_array()[2..6].to_vec(),
                    KeyboardValueId::DeviceIndication => vec![report.byte(2)],
                    other => {
                        return Err(Error::ValueNotWritable {
                            value: other.as_u8(),
                        })
                    }
                };
                Request::SetKeyboardValue { value, data }
            }
            CommandId::GetKeycode => Request::GetKeycode {
                layer: report.byte(1),
                row: report.byte(2),
                col: report.byte(3),
            },
            CommandId::SetKeycode => Request::SetKeycode {
                layer: report.byte(1),
                row: report.byte(2),
                col: report.byte(3),
                keycode: Keycode(report.u16_be(4)),
            },
            CommandId::ResetKeymap => Request::ResetKeymap,
            CommandId::CustomSet => Request::CustomSet {
                channel: report.byte(1),
                value_id: report.byte(2),
                data: report.as_array()[3..3 + MAX_CUSTOM_DATA].to_vec(),
            },
            CommandId::CustomGet => Request::CustomGet {
                channel: report.byte(1),
                value_id: report.byte(2),
            },
            CommandId::CustomSave => Request::CustomSave {
                channel: report.byte(1),
            },
            CommandId::EepromReset => Request::EepromReset,
            CommandId::BootloaderJump => Request::BootloaderJump,
            CommandId::MacroGetCount => Request::MacroGetCount,
            CommandId::MacroGetBufferSize => Request::MacroGetBufferSize,
            CommandId::MacroGetBuffer => {
                let size = report.byte(3);
                check_chunk_size(size)?;
                Request::MacroGetBuffer {
                    offset: report.u16_be(1),
                    size,
                }
            }
            CommandId::MacroSetBuffer => {
                let size = report.byte(3);
                check_chunk_size(size)?;
                Request::MacroSetBuffer {
                    offset: report.u16_be(1),
                    data: report.as_array()[4..4 + size as usize].to_vec(),
                }
            }
            CommandId::MacroReset => Request::MacroReset,
            CommandId::GetLayerCount => Request::GetLayerCount,
            CommandId::GetBuffer => {
                let size = report.byte(3);
                check_chunk_size(size)?;
                Request::GetBuffer {
                    offset: report.u16_be(1),
                    size,
                }
            }
            CommandId::SetBuffer => {
                let size = report.byte(3);
                check_chunk_size(size)?;
                Request::SetBuffer {
                    offset: report.u16_be(1),
                    data: report.as_array()[4..4 + size as usize].to_vec(),
                }
            }
            CommandId::GetEncoder => Request::GetEncoder {
                layer: report.byte(1),
                encoder: report.byte(2),
                clockwise: report.byte(3) != 0,
            },
            CommandId::SetEncoder => Request::SetEncoder {
                layer: report.byte(1),
                encoder: report.byte(2),
                clockwise: report.byte(3) != 0,
                keycode: Keycode(report.u16_be(4)),
            },
        })
    }
}

/// Chunked buffer commands carry at most 28 data bytes.
fn check_chunk_size(size: u8) -> Result<(), Error> {
    if size as usize > MAX_DATA {
        return Err(Error::ChunkTooLarge {
            size: size as usize,
            max: MAX_DATA,
        });
    }
    Ok(())
}

/// `[off_hi, off_lo, len, data...]` for the buffer write commands.
fn encode_chunk(report: &mut Report, offset: u16, data: &[u8]) -> Result<(), Error> {
    if data.len() > MAX_DATA {
        return Err(Error::PayloadTooLong {
            len: data.len(),
            max: MAX_DATA,
        });
    }
    report.set_u16_be(1, offset);
    report.set_byte(3, data.len() as u8);
    report.write_at(4, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(request: &Request) -> [u8; 32] {
        *request.encode().expect("request must encode").as_array()
    }

    #[test]
    fn protocol_version_request_is_one_byte_then_zero_padding() {
        let bytes = encode(&Request::get_protocol_version());
        assert_eq!(bytes[0], 0x01);
        assert!(bytes[1..].iter().all(|b| *b == 0));
    }

    #[test]
    fn keyboard_value_requests_carry_value_id_and_index() {
        let bytes = encode(&Request::get_keyboard_value(KeyboardValueId::Uptime));
        assert_eq!(&bytes[..3], &[0x02, 0x01, 0x00]);

        let bytes = encode(&Request::get_switch_matrix(13));
        assert_eq!(&bytes[..3], &[0x02, 0x03, 13]);

        let bytes = encode(&Request::get_keyboard_value(
            KeyboardValueId::FirmwareVersion,
        ));
        assert_eq!(&bytes[..3], &[0x02, 0x04, 0x00]);
    }

    #[test]
    fn layout_options_are_four_big_endian_bytes() {
        let bytes = encode(&Request::set_layout_options(0x0102_0304));
        assert_eq!(&bytes[..6], &[0x03, 0x02, 0x01, 0x02, 0x03, 0x04]);
        assert!(bytes[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn device_indication_is_one_byte() {
        let bytes = encode(&Request::set_device_indication(0x7F));
        assert_eq!(&bytes[..3], &[0x03, 0x05, 0x7F]);
        assert_eq!(bytes[3], 0x00);
    }

    #[test]
    fn read_only_values_cannot_be_written() {
        let request = Request::SetKeyboardValue {
            value: KeyboardValueId::Uptime,
            data: vec![0, 0, 0, 0],
        };
        assert_eq!(
            request.encode(),
            Err(Error::ValueNotWritable { value: 0x01 })
        );
    }

    #[test]
    fn layout_options_with_wrong_length_is_rejected() {
        let request = Request::SetKeyboardValue {
            value: KeyboardValueId::LayoutOptions,
            data: vec![0, 0, 0],
        };
        assert_eq!(
            request.encode(),
            Err(Error::PayloadTooShort { len: 3, need: 4 })
        );
    }

    #[test]
    fn keycode_requests_use_big_endian_on_the_wire() {
        let bytes = encode(&Request::get_keycode(1, 2, 3));
        assert_eq!(&bytes[..5], &[0x04, 0x01, 0x02, 0x03, 0x00]);

        let bytes = encode(&Request::set_keycode(0, 5, 6, Keycode(0x04A1)));
        assert_eq!(&bytes[..6], &[0x05, 0x00, 0x05, 0x06, 0x04, 0xA1]);

        // KC_TRNS (0x0001) must reach the wire as 00 01, not 01 00.
        let bytes = encode(&Request::set_keycode(0, 0, 0, Keycode::TRANSPARENT));
        assert_eq!(&bytes[4..6], &[0x00, 0x01]);
    }

    #[test]
    fn bare_commands_have_no_payload() {
        for request in [
            Request::ResetKeymap,
            Request::EepromReset,
            Request::BootloaderJump,
            Request::MacroReset,
            Request::MacroGetCount,
            Request::MacroGetBufferSize,
            Request::GetLayerCount,
        ] {
            let bytes = encode(&request);
            assert_eq!(bytes[0], request.command().as_u8());
            assert!(
                bytes[1..].iter().all(|b| *b == 0),
                "{:?} must not carry payload",
                request.command()
            );
        }
    }

    #[test]
    fn custom_requests_have_channel_and_value_id() {
        let bytes = encode(&Request::custom_get(ChannelId::Rgblight, 4));
        assert_eq!(&bytes[..3], &[0x08, 0x02, 0x04]);

        let bytes = encode(&Request::custom_save(ChannelId::Custom));
        assert_eq!(&bytes[..2], &[0x09, 0x00]);

        let bytes = encode(&Request::custom_set(ChannelId::Custom, 3, [7u8, 8, 9]));
        assert_eq!(&bytes[..6], &[0x07, 0x00, 0x03, 7, 8, 9]);
    }

    #[test]
    fn custom_set_data_limit_is_29_bytes() {
        let ok = Request::custom_set(ChannelId::Custom, 1, [0xAA; 29]);
        assert!(ok.encode().is_ok());

        let too_big = Request::custom_set(ChannelId::Custom, 1, [0xAA; 30]);
        assert_eq!(
            too_big.encode(),
            Err(Error::PayloadTooLong { len: 30, max: 29 })
        );
    }

    #[test]
    fn buffer_chunks_write_offset_and_length() {
        let bytes = encode(&Request::get_buffer(0x1234, 28));
        assert_eq!(&bytes[..4], &[0x12, 0x12, 0x34, 28]);

        let bytes = encode(&Request::set_buffer(0x0102, [0xAB, 0xCD]));
        assert_eq!(&bytes[..6], &[0x13, 0x01, 0x02, 0x02, 0xAB, 0xCD]);
        assert!(bytes[6..].iter().all(|b| *b == 0));
    }

    #[test]
    fn chunk_size_cannot_exceed_28() {
        assert_eq!(
            Request::get_buffer(0, 29).encode(),
            Err(Error::ChunkTooLarge { size: 29, max: 28 })
        );
        assert_eq!(
            Request::macro_get_buffer(0, 29).encode(),
            Err(Error::ChunkTooLarge { size: 29, max: 28 })
        );
        // 28 is fine, 0 is fine (a no-op read).
        assert!(Request::get_buffer(0, 28).encode().is_ok());
        assert!(Request::get_buffer(0, 0).encode().is_ok());
    }

    #[test]
    fn oversized_buffer_write_is_rejected() {
        assert_eq!(
            Request::set_buffer(0, [0u8; 29]).encode(),
            Err(Error::PayloadTooLong { len: 29, max: 28 })
        );
        assert_eq!(
            Request::macro_set_buffer(0, vec![0u8; 29]).encode(),
            Err(Error::PayloadTooLong { len: 29, max: 28 })
        );
    }

    #[test]
    fn encoder_requests_carry_direction() {
        let bytes = encode(&Request::get_encoder(3, 1, true));
        assert_eq!(&bytes[..4], &[0x14, 0x03, 0x01, 0x01]);

        let bytes = encode(&Request::set_encoder(0, 0, false, Keycode(0x00E9)));
        assert_eq!(&bytes[..6], &[0x15, 0x00, 0x00, 0x00, 0x00, 0xE9]);
    }

    #[test]
    fn encode_decode_round_trip_for_every_variant() {
        let requests = vec![
            Request::GetProtocolVersion,
            Request::get_keyboard_value(KeyboardValueId::Uptime),
            Request::get_switch_matrix(9),
            Request::set_layout_options(0x00AB_CDEF),
            Request::set_device_indication(2),
            Request::get_keycode(1, 2, 3),
            Request::set_keycode(4, 5, 6, Keycode(0x1234)),
            Request::ResetKeymap,
            // A full 29-byte window round-trips byte for byte; shorter blobs
            // come back padded (the wire carries no length for this command).
            Request::custom_set(ChannelId::Custom, 9, [1u8; 29]),
            Request::custom_get(ChannelId::Audio, 2),
            Request::custom_save(ChannelId::RgbMatrix),
            Request::EepromReset,
            Request::BootloaderJump,
            Request::MacroGetCount,
            Request::MacroGetBufferSize,
            Request::macro_get_buffer(64, 28),
            Request::macro_set_buffer(64, [7u8; 20]),
            Request::MacroReset,
            Request::GetLayerCount,
            Request::get_buffer(0x0100, 28),
            Request::set_buffer(0x0100, [9u8; 12]),
            Request::get_encoder(1, 2, true),
            Request::set_encoder(1, 2, false, Keycode::NO),
        ];
        for request in requests {
            let report = request.encode().unwrap();
            assert_eq!(
                Request::decode(&report).unwrap(),
                request,
                "round trip failed for {request:?}"
            );
        }
    }

    #[test]
    fn short_custom_set_decodes_as_a_padded_window() {
        let report = Request::custom_set(ChannelId::Custom, 9, [1u8, 2, 3])
            .encode()
            .unwrap();
        match Request::decode(&report).unwrap() {
            Request::CustomSet {
                channel,
                value_id,
                data,
            } => {
                assert_eq!((channel, value_id), (0, 9));
                assert_eq!(data.len(), MAX_CUSTOM_DATA);
                assert_eq!(&data[..3], &[1, 2, 3]);
                assert!(data[3..].iter().all(|b| *b == 0));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn decode_reports_unknown_ids() {
        let mut report = Report::empty();
        report.set_byte(0, 0x42);
        assert_eq!(Request::decode(&report), Err(Error::UnknownCommand(0x42)));

        report.set_byte(0, 0x02);
        report.set_byte(1, 0x7F);
        assert_eq!(
            Request::decode(&report),
            Err(Error::UnknownKeyboardValue(0x7F))
        );
    }

    #[test]
    fn decode_rejects_oversized_chunk_lengths() {
        let mut report = Report::for_command(CommandId::GetBuffer);
        report.set_byte(3, 200);
        assert_eq!(
            Request::decode(&report),
            Err(Error::ChunkTooLarge { size: 200, max: 28 })
        );
    }

    #[test]
    fn expects_reply_matches_command_table() {
        assert!(Request::get_protocol_version().expects_reply());
        assert!(Request::get_buffer(0, 28).expects_reply());
        assert!(Request::get_encoder(0, 0, true).expects_reply());
        assert!(!Request::ResetKeymap.expects_reply());
        assert!(!Request::set_keycode(0, 0, 0, Keycode::NO).expects_reply());
        assert!(!Request::custom_set(ChannelId::Custom, 1, []).expects_reply());
        assert!(!Request::macro_set_buffer(0, [0u8; 4]).expects_reply());
    }
}
