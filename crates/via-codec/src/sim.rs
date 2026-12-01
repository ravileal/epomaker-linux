//! An in-memory keyboard that speaks the protocol, for tests and dry runs.
//!
//! No HID, no OS, no timing: [`Simulator::handle`] takes the 32-byte request
//! report and returns the 32-byte reply, mutating the buffer in place exactly
//! like QMK's `raw_hid_receive()` (`quantum/via.c`). That makes it possible to
//! exercise the whole stack — requests, chunk plan, replies, reassembly —
//! against a deterministic device before a single byte reaches USB.
//!
//! Behavioural choices, all mirroring the reference firmware:
//!
//! * unknown command or unknown value ID → byte 0 becomes `0xFF`;
//! * reads of an out-of-range slot return `0` (`KC_NO`) instead of failing;
//! * writes past the end of a buffer are ignored, exactly like
//!   `dynamic_keymap_set_buffer()` clipping at the EEPROM boundary;
//! * every reply is the request buffer with fields overwritten, never a fresh
//!   zeroed report.

use std::collections::BTreeMap;

use crate::command::{CommandId, KeyboardValueId};
use crate::error::Error;
use crate::frame::{Report, MAX_CUSTOM_DATA, MAX_DATA};
use crate::keycode::Keycode;
use crate::plan::Geometry;
use crate::request::Request;
use crate::response::matrix_row_bytes;

/// A fake VIA keyboard.
#[derive(Debug, Clone)]
pub struct Simulator {
    /// Value answered by `GET_PROTOCOL_VERSION`.
    pub protocol_version: u16,
    /// `GET_KEYBOARD_VALUE 0x02` / `SET_KEYBOARD_VALUE 0x02`.
    pub layout_options: u32,
    /// Last value written with `SET_KEYBOARD_VALUE 0x05`.
    pub device_indication: u8,
    /// `GET_KEYBOARD_VALUE 0x01`.
    pub uptime_ms: u32,
    /// `GET_KEYBOARD_VALUE 0x04`.
    pub firmware_version: u32,
    /// `GET_KEYBOARD_VALUE 0x06`.
    pub keycodes_version: u32,
    /// Set when `BOOTLOADER_JUMP` arrives.
    pub bootloader_requested: bool,
    /// Command bytes the simulator refused, for assertions in tests.
    pub unhandled: Vec<u8>,
    /// Reports answered so far.
    pub handled: usize,

    geometry: Geometry,
    layer_count: u8,
    keymap: Vec<u8>,
    matrix: Vec<u32>,
    macros: Vec<u8>,
    macro_count: u8,
    encoders: BTreeMap<(u8, u8, bool), u16>,
    custom: BTreeMap<(u8, u8), Vec<u8>>,
}

impl Simulator {
    /// A keyboard with the given geometry, protocol version 9 and an all
    /// `KC_NO` keymap.
    pub fn new(geometry: Geometry) -> Self {
        let slots =
            geometry.layers() as usize * geometry.rows() as usize * geometry.cols() as usize;
        Self {
            protocol_version: crate::command::protocol::MIN_SUPPORTED,
            layout_options: 0,
            device_indication: 0,
            uptime_ms: 1_000,
            firmware_version: 0x0001_0000,
            keycodes_version: 0x0006_0009,
            bootloader_requested: false,
            unhandled: Vec::new(),
            handled: 0,
            geometry,
            layer_count: geometry.layers(),
            keymap: vec![0u8; slots * 2],
            matrix: vec![0u32; geometry.rows() as usize],
            macros: vec![0u8; 512],
            macro_count: 4,
            encoders: BTreeMap::new(),
            custom: BTreeMap::new(),
        }
    }

    /// Change the protocol version the simulated firmware reports.
    pub fn with_protocol_version(mut self, version: u16) -> Self {
        self.protocol_version = version;
        self
    }

    /// Resize the simulated macro buffer.
    pub fn with_macro_buffer(mut self, size: usize) -> Self {
        self.macros = vec![0u8; size];
        self
    }

    /// Set one matrix row, as seen by `GET_KEYBOARD_VALUE 0x03`.
    pub fn set_matrix_row(&mut self, row: usize, pressed: u32) {
        if let Some(slot) = self.matrix.get_mut(row) {
            *slot = pressed;
        }
    }

    pub fn geometry(&self) -> Geometry {
        self.geometry
    }

    pub fn layer_count(&self) -> u8 {
        self.layer_count
    }

    /// Pretend the device exposes a different layer count than the geometry.
    pub fn set_layer_count(&mut self, layers: u8) {
        self.layer_count = layers;
    }

    pub fn keymap(&self) -> &[u8] {
        &self.keymap
    }

    pub fn set_keymap(&mut self, blob: &[u8]) {
        let n = blob.len().min(self.keymap.len());
        self.keymap[..n].copy_from_slice(&blob[..n]);
        self.keymap[n..].fill(0);
    }

    pub fn macros(&self) -> &[u8] {
        &self.macros
    }

    pub fn set_macros(&mut self, blob: &[u8]) {
        let n = blob.len().min(self.macros.len());
        self.macros[..n].copy_from_slice(&blob[..n]);
        self.macros[n..].fill(0);
    }

    /// Encode a typed request and run it through [`Simulator::handle`].
    pub fn handle_request(&mut self, request: &Request) -> Result<Report, Error> {
        let report = request.encode()?;
        Ok(self.handle(&report))
    }

    /// Answer one 32-byte report.
    pub fn handle(&mut self, request: &Report) -> Report {
        self.handled += 1;
        let mut reply = *request;
        let command = match CommandId::try_from(request.command_byte()) {
            Ok(command) => command,
            Err(_) => return self.unknown(reply),
        };
        match command {
            CommandId::GetProtocolVersion => reply.set_u16_be(1, self.protocol_version),
            CommandId::GetKeyboardValue => return self.get_keyboard_value(reply),
            CommandId::SetKeyboardValue => match KeyboardValueId::try_from(reply.byte(1)) {
                Ok(KeyboardValueId::LayoutOptions) => {
                    self.layout_options = reply.u32_be(2);
                }
                Ok(KeyboardValueId::DeviceIndication) => {
                    self.device_indication = reply.byte(2);
                }
                _ => return self.unknown(reply),
            },
            CommandId::GetKeycode => {
                let keycode = self.keycode_at(reply.byte(1), reply.byte(2), reply.byte(3));
                reply.set_u16_be(4, keycode.raw());
            }
            CommandId::SetKeycode => {
                let keycode = Keycode(reply.u16_be(4));
                self.set_keycode(reply.byte(1), reply.byte(2), reply.byte(3), keycode);
            }
            CommandId::ResetKeymap => self.keymap.fill(0),
            CommandId::CustomSet => {
                let key = (reply.byte(1), reply.byte(2));
                self.custom
                    .insert(key, reply.as_array()[3..3 + MAX_CUSTOM_DATA].to_vec());
            }
            CommandId::CustomGet => {
                let key = (reply.byte(1), reply.byte(2));
                if let Some(data) = self.custom.get(&key) {
                    let n = data.len().min(MAX_CUSTOM_DATA);
                    let _ = reply.write_at(3, &data[..n]);
                }
            }
            CommandId::CustomSave => {}
            CommandId::EepromReset => {
                self.keymap.fill(0);
                self.layout_options = 0;
                self.custom.clear();
            }
            CommandId::BootloaderJump => self.bootloader_requested = true,
            CommandId::MacroGetCount => reply.set_byte(1, self.macro_count),
            CommandId::MacroGetBufferSize => {
                reply.set_u16_be(1, self.macros.len().min(u16::MAX as usize) as u16)
            }
            CommandId::MacroGetBuffer => return self.copy_out(reply, true),
            CommandId::MacroSetBuffer => self.copy_in(reply, true),
            CommandId::MacroReset => self.macros.fill(0),
            CommandId::GetLayerCount => reply.set_byte(1, self.layer_count),
            CommandId::GetBuffer => return self.copy_out(reply, false),
            CommandId::SetBuffer => self.copy_in(reply, false),
            CommandId::GetEncoder => {
                let key = (reply.byte(1), reply.byte(2), reply.byte(3) != 0);
                let keycode = self.encoders.get(&key).copied().unwrap_or(0);
                reply.set_u16_be(4, keycode);
            }
            CommandId::SetEncoder => {
                let key = (reply.byte(1), reply.byte(2), reply.byte(3) != 0);
                self.encoders.insert(key, reply.u16_be(4));
            }
        }
        reply
    }

    fn unknown(&mut self, mut reply: Report) -> Report {
        self.unhandled.push(reply.command_byte());
        reply.set_byte(0, crate::command::UNHANDLED_ID);
        reply
    }

    fn get_keyboard_value(&mut self, mut reply: Report) -> Report {
        match KeyboardValueId::try_from(reply.byte(1)) {
            Ok(KeyboardValueId::Uptime) => reply.put_u32_be(2, self.uptime_ms),
            Ok(KeyboardValueId::LayoutOptions) => reply.put_u32_be(2, self.layout_options),
            Ok(KeyboardValueId::SwitchMatrixState) => self.pack_matrix(&mut reply),
            Ok(KeyboardValueId::FirmwareVersion) => reply.put_u32_be(2, self.firmware_version),
            Ok(KeyboardValueId::KeycodesVersion) => reply.put_u32_be(2, self.keycodes_version),
            // QMK has no GET case for device_indication.
            Ok(KeyboardValueId::DeviceIndication) | Err(_) => {
                return self.unknown(reply);
            }
        }
        reply
    }

    /// Pack matrix rows into the 28-byte window starting at the requested row.
    fn pack_matrix(&self, reply: &mut Report) {
        let row_bytes = matrix_row_bytes(self.geometry.cols());
        let first_row = reply.byte(2) as usize;
        let rows_per_report = MAX_DATA / row_bytes;
        let mut cursor = 3;
        for index in 0..rows_per_report {
            let row = first_row + index;
            let value = self.matrix.get(row).copied().unwrap_or(0);
            let packed = value.to_be_bytes();
            let bytes = &packed[4 - row_bytes..];
            let _ = reply.write_at(cursor, bytes);
            cursor += row_bytes;
        }
    }

    fn keycode_at(&self, layer: u8, row: u8, col: u8) -> Keycode {
        let offset = match self.geometry.offset_of(layer, row, col) {
            Ok(offset) => offset,
            Err(_) => return Keycode::NO,
        };
        match self.keymap.get(offset..offset + 2) {
            Some(pair) => Keycode::from_buffer([pair[0], pair[1]]),
            None => Keycode::NO,
        }
    }

    fn set_keycode(&mut self, layer: u8, row: u8, col: u8, keycode: Keycode) {
        let offset = match self.geometry.offset_of(layer, row, col) {
            Ok(offset) => offset,
            Err(_) => return,
        };
        if let Some(slot) = self.keymap.get_mut(offset..offset + 2) {
            slot.copy_from_slice(&keycode.to_buffer());
        }
    }

    /// Copy `size` bytes out of the selected buffer at the requested offset.
    fn copy_out(&mut self, mut reply: Report, macro_buffer: bool) -> Report {
        let offset = reply.u16_be(1) as usize;
        let size = (reply.byte(3) as usize).min(MAX_DATA);
        let source = if macro_buffer {
            &self.macros
        } else {
            &self.keymap
        };
        let end = (offset + size).min(source.len());
        if offset < end {
            let _ = reply.write_at(4, &source[offset..end]);
        }
        reply
    }

    /// Copy the reported blob back into the selected buffer, clipping at the end.
    fn copy_in(&mut self, reply: Report, macro_buffer: bool) {
        let offset = reply.u16_be(1) as usize;
        let size = (reply.byte(3) as usize).min(MAX_DATA);
        let data = reply.as_array()[4..4 + size].to_vec();
        let target = if macro_buffer {
            &mut self.macros
        } else {
            &mut self.keymap
        };
        let end = (offset + size).min(target.len());
        if offset < end {
            target[offset..end].copy_from_slice(&data[..end - offset]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::ChannelId;
    use crate::plan::Plan;
    use crate::response::Response;

    fn geometry() -> Geometry {
        Geometry::new(3, 4, 12).unwrap()
    }

    fn ask(sim: &mut Simulator, request: Request) -> Response {
        let reply = sim.handle_request(&request).unwrap();
        Response::decode(&reply).unwrap()
    }

    #[test]
    fn handshake_reports_version_layer_count_and_uptime() {
        let mut sim = Simulator::new(geometry()).with_protocol_version(0x000D);
        assert_eq!(
            ask(&mut sim, Request::get_protocol_version()),
            Response::ProtocolVersion { version: 0x000D }
        );
        assert_eq!(
            ask(&mut sim, Request::GetLayerCount),
            Response::LayerCount { count: 3 }
        );
        assert_eq!(
            ask(
                &mut sim,
                Request::get_keyboard_value(KeyboardValueId::Uptime)
            ),
            Response::Uptime { ms: 1_000 }
        );
        assert_eq!(sim.handled, 3);
    }

    #[test]
    fn layout_options_round_trip_and_survive_reads() {
        let mut sim = Simulator::new(geometry());
        let reply = sim
            .handle_request(&Request::set_layout_options(0b1011))
            .unwrap();
        assert_eq!(
            Response::decode(&reply)
                .unwrap()
                .verify_echo(&Request::set_layout_options(0b1011).encode().unwrap()),
            Ok(())
        );
        assert_eq!(
            ask(
                &mut sim,
                Request::get_keyboard_value(KeyboardValueId::LayoutOptions)
            ),
            Response::LayoutOptions { bits: 0b1011 }
        );
    }

    #[test]
    fn keycode_reads_and_writes_use_little_endian_storage() {
        let mut sim = Simulator::new(geometry());
        ask(&mut sim, Request::set_keycode(1, 2, 3, Keycode(0x04A1)));
        assert_eq!(
            ask(&mut sim, Request::get_keycode(1, 2, 3)),
            Response::Keycode {
                layer: 1,
                row: 2,
                col: 3,
                keycode: Keycode(0x04A1)
            }
        );
        // Offset of layer 1, row 2, col 3 is ((1*48)+(2*12)+3)*2 = 150.
        assert_eq!(&sim.keymap()[150..152], &[0xA1, 0x04]);
    }

    #[test]
    fn out_of_range_slots_read_as_kc_no() {
        let mut sim = Simulator::new(geometry());
        assert_eq!(
            ask(&mut sim, Request::get_keycode(9, 9, 9)),
            Response::Keycode {
                layer: 9,
                row: 9,
                col: 9,
                keycode: Keycode::NO
            }
        );
        // The write is ignored rather than panicking.
        let _ = sim.handle_request(&Request::set_keycode(9, 9, 9, Keycode(0x0004)));
        assert!(sim.keymap().iter().all(|b| *b == 0));
    }

    #[test]
    fn keymap_reads_and_writes_survive_the_full_plan() {
        let geometry = geometry();
        let mut sim = Simulator::new(geometry);
        let blob: Vec<u8> = (0..geometry.bytes())
            .map(|i| (i * 13 % 256) as u8)
            .collect();
        sim.set_keymap(&blob);

        let plan = Plan::keymap(&geometry).unwrap();
        let replies: Vec<Report> = plan
            .read_requests()
            .iter()
            .map(|request| sim.handle_request(request).unwrap())
            .collect();
        assert_eq!(plan.assemble(&replies).unwrap(), blob);

        // Now write a different keymap and read it back.
        let updated: Vec<u8> = (0..geometry.bytes())
            .map(|i| (255 - (i * 3 % 256)) as u8)
            .collect();
        let write_plan = Plan::keymap(&geometry).unwrap();
        for request in write_plan.write_requests(&updated).unwrap() {
            let echo = sim.handle_request(&request).unwrap();
            assert_eq!(
                Response::decode(&echo)
                    .unwrap()
                    .verify_echo(&request.encode().unwrap()),
                Ok(())
            );
        }
        let replies: Vec<Report> = write_plan
            .read_requests()
            .iter()
            .map(|request| sim.handle_request(request).unwrap())
            .collect();
        assert_eq!(write_plan.assemble(&replies).unwrap(), updated);
    }

    #[test]
    fn macro_buffer_plan_round_trips() {
        let mut sim = Simulator::new(geometry()).with_macro_buffer(100);
        assert_eq!(
            ask(&mut sim, Request::MacroGetBufferSize),
            Response::MacroBufferSize { size: 100 }
        );
        assert_eq!(
            ask(&mut sim, Request::MacroGetCount),
            Response::MacroCount { count: 4 }
        );

        let blob: Vec<u8> = (0..100u8).collect();
        let plan = Plan::macro_buffer(100).unwrap();
        for request in plan.write_requests(&blob).unwrap() {
            sim.handle_request(&request).unwrap();
        }
        let replies: Vec<Report> = plan
            .read_requests()
            .iter()
            .map(|request| sim.handle_request(request).unwrap())
            .collect();
        assert_eq!(plan.assemble(&replies).unwrap(), blob);
        assert_eq!(sim.macros(), &blob[..]);
    }

    #[test]
    fn encoder_get_set() {
        let mut sim = Simulator::new(geometry());
        sim.handle_request(&Request::set_encoder(0, 1, true, Keycode(0x00E9)))
            .unwrap();
        assert_eq!(
            ask(&mut sim, Request::get_encoder(0, 1, true)),
            Response::Encoder {
                layer: 0,
                encoder: 1,
                clockwise: true,
                keycode: Keycode(0x00E9)
            }
        );
        assert_eq!(
            ask(&mut sim, Request::get_encoder(0, 1, false)),
            Response::Encoder {
                layer: 0,
                encoder: 1,
                clockwise: false,
                keycode: Keycode::NO
            }
        );
    }

    #[test]
    fn custom_values_round_trip_through_a_channel() {
        let mut sim = Simulator::new(geometry());
        sim.handle_request(&Request::custom_set(ChannelId::Custom, 7, [1u8, 2, 3]))
            .unwrap();
        match ask(&mut sim, Request::custom_get(ChannelId::Custom, 7)) {
            Response::CustomValue {
                channel,
                value_id,
                data,
            } => {
                assert_eq!((channel, value_id), (0, 7));
                assert_eq!(&data[..3], &[1, 2, 3]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn switch_matrix_pages_start_at_the_requested_row() {
        let mut sim = Simulator::new(geometry());
        sim.set_matrix_row(0, 0b1010);
        sim.set_matrix_row(1, 0b0101);

        match ask(&mut sim, Request::get_switch_matrix(0)) {
            Response::SwitchMatrix { offset, rows } => {
                assert_eq!(offset, 0);
                // 12 columns → two bytes per row, big-endian within a row.
                assert_eq!(&rows[..4], &[0x00, 0x0A, 0x00, 0x05]);
            }
            other => panic!("unexpected {other:?}"),
        }

        match ask(&mut sim, Request::get_switch_matrix(1)) {
            Response::SwitchMatrix { offset, rows } => {
                assert_eq!(offset, 1);
                assert_eq!(&rows[..2], &[0x00, 0x05]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn resets_and_bootloader_flag() {
        let mut sim = Simulator::new(geometry());
        sim.handle_request(&Request::set_layout_options(5)).unwrap();
        sim.handle_request(&Request::set_keycode(0, 0, 0, Keycode(0x0004)))
            .unwrap();

        sim.handle_request(&Request::ResetKeymap).unwrap();
        assert!(sim.keymap().iter().all(|b| *b == 0));
        assert_eq!(sim.layout_options, 5, "RESET_KEYMAP keeps layout options");

        sim.handle_request(&Request::EepromReset).unwrap();
        assert_eq!(sim.layout_options, 0);

        assert!(!sim.bootloader_requested);
        sim.handle_request(&Request::BootloaderJump).unwrap();
        assert!(sim.bootloader_requested);
    }

    #[test]
    fn unknown_commands_and_values_are_flagged_unhandled() {
        let mut sim = Simulator::new(geometry());
        let mut unknown = Report::empty();
        unknown.set_byte(0, 0x42);
        let reply = sim.handle(&unknown);
        assert!(reply.is_unhandled());
        assert_eq!(sim.unhandled, vec![0x42]);

        // Reading device indication is not a valid GET.
        let reply = sim
            .handle_request(&Request::get_keyboard_value(
                KeyboardValueId::DeviceIndication,
            ))
            .unwrap();
        assert!(reply.is_unhandled());
        assert_eq!(Response::decode(&reply).unwrap(), Response::Unhandled);
    }
}
