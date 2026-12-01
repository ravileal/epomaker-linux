//! A fake ROYUAN firmware: the state machine behind the virtual HID node.
//!
//! Every 64-byte feature report the kernel hands over is parsed here with
//! `royuan-codec`'s own framing rules, applied to an in-memory keyboard, and —
//! when the frame is a GET — answered with a frame built by the same codec.
//! Nothing is stubbed at the `epomaker-hid`/`epomaker-ops` layer: the harness
//! talks HID to the kernel, the kernel talks UHID to this file, and this file
//! is the only place that knows the wire protocol.
//!
//! Replies are one report late, which is how HID feature reports work: the
//! host writes the request with a `SET_REPORT`, then reads the answer with a
//! `GET_REPORT` (a `GET_REPORT` carries no payload in the UHID ABI on this
//! kernel). [`FakeFirmware::pending`] keeps that answer.

use std::time::{Duration, Instant};

use royuan_codec::frame::{
    checksum_bit8, frame_with, place_payload, seal, verify, ChecksumSlot, Report, REPORT_LEN,
};
use royuan_codec::keymap::{
    BULK_PAYLOAD, GEN2_BULK_PAGES, LAYER_BYTES, SLOTS_PER_LAYER, YC500_BULK_PAGES,
};
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};

/// Keymap profiles the wire addresses (byte 1 of a frame, 0..=7).
pub const PROFILES: usize = 8;

/// The three opcodes the receiver answers itself, without a checksum.
const RECEIVER_OPCODES: [u8; 3] = [0xF7, 0xF6, 0xFC];

/// What the firmware did with one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handled {
    /// Opcode as it arrived.
    pub opcode: u8,
    /// Short verb for the JSON log (`identify`, `get-page`, `set-slot`, …).
    pub action: &'static str,
    pub ok: bool,
    /// The 64-byte feature frame to answer the next `GET_REPORT` with.
    pub reply: Option<Report>,
    /// Human-readable detail for the log.
    pub detail: String,
}

impl Handled {
    fn reply(opcode: u8, action: &'static str, reply: Report, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: true,
            reply: Some(reply),
            detail: detail.into(),
        }
    }

    fn applied(opcode: u8, action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: true,
            reply: None,
            detail: detail.into(),
        }
    }

    fn refused(opcode: u8, action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            opcode,
            action,
            ok: false,
            reply: None,
            detail: detail.into(),
        }
    }
}

/// Timing pathologies of the real board, reproduced for the sweep tests.
///
/// * `settle_ms` — the HE65 V2 only answers ~25 s after it enumerates; probed
///   sooner it hands back the frame it was just sent. For the length of this
///   window the firmware echoes every frame instead of answering.
/// * `deaf_after` — after a burst of GETs the same board goes deaf until a
///   physical replug: every GET comes back as our own frame. With `N` frames
///   answered, frame `N + 1` and every one after it is echoed and ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Behaviour {
    pub settle_ms: u64,
    pub deaf_after: Option<usize>,
}

impl Behaviour {
    /// Never answers: the strictest deaf board.
    pub fn deaf() -> Self {
        Self {
            settle_ms: 0,
            deaf_after: Some(0),
        }
    }
}

/// The fake board.
#[derive(Clone, Debug)]
pub struct FakeFirmware {
    family: Family,
    vendor_id: u16,
    product_id: u16,
    /// 8 profiles × 2 layers × 512 bytes, raw keymap bytes.
    keymap: Vec<u8>,
    lighting: LedParam,
    /// Report to answer the next feature `GET_REPORT` with, report ID
    /// excluded.
    pending: Option<Report>,
    behaviour: Behaviour,
    born: Instant,
    frames: usize,
    echoes: usize,
    handled: usize,
    refused: usize,
}

impl FakeFirmware {
    /// A board with a deterministic, plausible keymap.
    pub fn new(family: Family, vendor_id: u16, product_id: u16) -> Self {
        Self::with_behaviour(family, vendor_id, product_id, Behaviour::default())
    }

    /// A board with a settle window and/or a deaf threshold.
    pub fn with_behaviour(
        family: Family,
        vendor_id: u16,
        product_id: u16,
        behaviour: Behaviour,
    ) -> Self {
        let mut keymap = vec![0u8; PROFILES * 2 * LAYER_BYTES];
        for profile in 0..PROFILES {
            for slot in 0..SLOTS_PER_LAYER {
                let usage = 0x04 + (slot % 0x60) as u8;
                let offset = Self::base(profile, LayerKind::Base) + slot * 4;
                keymap[offset..offset + 4].copy_from_slice(&KeySlot::Hid { usage }.encode());
            }
        }
        Self {
            family,
            vendor_id,
            product_id,
            keymap,
            lighting: LedParam::new(
                1,
                Speed::SLOWEST,
                128,
                0,
                LedFlags::Fixed,
                Rgb::new(0x00, 0x00, 0xFF),
            ),
            pending: None,
            behaviour,
            born: Instant::now(),
            frames: 0,
            echoes: 0,
            handled: 0,
            refused: 0,
        }
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn lighting(&self) -> LedParam {
        self.lighting
    }

    /// Frames accepted so far.
    pub fn handled(&self) -> usize {
        self.handled
    }

    /// Frames refused so far (bad checksum, bad header, out of range).
    pub fn refused(&self) -> usize {
        self.refused
    }

    /// Frames that were echoed back instead of answered (settle window or a
    /// deaf board).
    pub fn echoes(&self) -> usize {
        self.echoes
    }

    /// Frames seen, answered or echoed.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// True while the emulated post-enumeration window is open.
    pub fn in_settle_window(&self) -> bool {
        self.behaviour.settle_ms > 0
            && self.born.elapsed() < Duration::from_millis(self.behaviour.settle_ms)
    }

    /// True once `deaf_after` frames have been seen.
    pub fn is_deaf(&self) -> bool {
        matches!(self.behaviour.deaf_after, Some(limit) if self.frames > limit)
    }

    fn layer_index(layer: LayerKind) -> usize {
        match layer {
            LayerKind::Base => 0,
            LayerKind::Fn => 1,
        }
    }

    fn base(profile: usize, layer: LayerKind) -> usize {
        (profile * 2 + Self::layer_index(layer)) * LAYER_BYTES
    }

    /// Bytes carried by a page in this family (56, or 8 on gen2's last page).
    pub fn page_len(&self, page: u8) -> usize {
        match self.family {
            Family::Yc500 => BULK_PAYLOAD,
            Family::Gen2 => {
                let start = page as usize * BULK_PAYLOAD;
                LAYER_BYTES.saturating_sub(start).min(BULK_PAYLOAD)
            }
        }
    }

    pub fn page_count(&self) -> u8 {
        match self.family {
            Family::Yc500 => YC500_BULK_PAGES,
            Family::Gen2 => GEN2_BULK_PAGES,
        }
    }

    /// One page of one layer, as the wire would carry it.
    pub fn page(&self, layer: LayerKind, profile: u8, page: u8) -> Vec<u8> {
        if profile as usize >= PROFILES || page >= self.page_count() {
            return Vec::new();
        }
        let start = Self::base(profile as usize, layer) + page as usize * BULK_PAYLOAD;
        let len = self.page_len(page);
        self.keymap[start..start + len].to_vec()
    }

    /// One 4-byte slot.
    pub fn slot(&self, profile: u8, layer: LayerKind, slot: u8) -> KeySlot {
        if profile as usize >= PROFILES || slot as usize >= SLOTS_PER_LAYER {
            return KeySlot::None;
        }
        let offset = Self::base(profile as usize, layer) + slot as usize * 4;
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(&self.keymap[offset..offset + 4]);
        KeySlot::decode(bytes)
    }

    fn store_slot(&mut self, profile: u8, layer: LayerKind, slot: u8, value: KeySlot) {
        let offset = Self::base(profile as usize, layer) + slot as usize * 4;
        self.keymap[offset..offset + 4].copy_from_slice(&value.encode());
    }

    fn store_page(&mut self, layer: LayerKind, profile: u8, page: u8, payload: &[u8]) {
        let start = Self::base(profile as usize, layer) + page as usize * BULK_PAYLOAD;
        let len = payload.len().min(self.page_len(page));
        self.keymap[start..start + len].copy_from_slice(&payload[..len]);
    }

    /// The 65 bytes a feature `GET_REPORT` must answer: report ID `0` followed
    /// by the 64-byte frame.
    ///
    /// A `GET_REPORT` with nothing pending answers zeros; the host always
    /// writes the request (`SET_REPORT`) first, so this only happens when the
    /// kernel probes the feature report on its own.
    pub fn answer_get(&mut self, report_number: u8, report_type: u8) -> [u8; REPORT_LEN + 1] {
        let mut out = [0u8; REPORT_LEN + 1];
        out[0] = report_number;
        if report_type != 0 {
            // UHID_FEATURE_REPORT == 0; anything else is not a feature read.
            return out;
        }
        if let Some(pending) = self.pending {
            out[1..].copy_from_slice(&pending);
        }
        out
    }

    /// Handle one 64-byte feature frame written by the host.
    pub fn handle(&mut self, frame: &[u8]) -> Handled {
        if frame.len() < REPORT_LEN {
            self.refused += 1;
            return Handled::refused(0, "short-frame", format!("{} bytes", frame.len()));
        }
        let mut buf = [0u8; REPORT_LEN];
        buf.copy_from_slice(&frame[..REPORT_LEN]);
        let opcode = buf[0];

        // Real-board pathologies come first: during the settle window, and once
        // the frame budget is spent, the firmware hands our own frame back and
        // changes nothing. That is exactly what makes the sweep's echo/abort
        // logic testable without hardware.
        self.frames += 1;
        let deaf = self.is_deaf();
        if deaf || self.in_settle_window() {
            self.echoes += 1;
            self.pending = Some(buf);
            return Handled {
                opcode,
                action: if deaf { "deaf-echo" } else { "settle-echo" },
                ok: false,
                reply: Some(buf),
                detail: if deaf {
                    format!("placa surda após {} quadro(s): eco do pedido", self.frames - 1)
                } else {
                    "janela de estabilização: eco do pedido".to_string()
                },
            };
        }

        if !RECEIVER_OPCODES.contains(&opcode) {
            let slot = if opcode == 0x07 || opcode == 0x08 {
                ChecksumSlot::Byte8
            } else {
                ChecksumSlot::Byte7
            };
            if let Err(error) = verify(&buf, slot) {
                self.refused += 1;
                self.pending = Some(self.error_frame(opcode));
                return Handled::refused(opcode, "bad-checksum", error.to_string());
            }
        }

        let handled = match (self.family, opcode) {
            (_, 0x8F) => self.identify(),
            (Family::Yc500, 0x89) => self.get_page(&buf, LayerKind::Base),
            (Family::Gen2, 0x8A) => self.get_page(&buf, LayerKind::Base),
            (_, 0x90) => self.get_page(&buf, LayerKind::Fn),
            (_, 0x87) => self.get_ledparam(),
            (Family::Yc500, 0x13) => self.set_slot(&buf, LayerKind::Base),
            (Family::Yc500, 0x15) => self.set_slot(&buf, LayerKind::Fn),
            (Family::Yc500, 0x09) => self.set_yc500_page(&buf, LayerKind::Base),
            (Family::Yc500, 0x10) => self.set_yc500_page(&buf, LayerKind::Fn),
            (Family::Gen2, 0x0A) => self.set_gen2_0a(&buf),
            (Family::Gen2, 0x10) => self.set_gen2_fn_page(&buf),
            (_, 0x07) => self.set_ledparam(&buf),
            (_, 0xF7) => self.receiver_status(),
            (_, 0xF6) => Handled::applied(opcode, "select-target", "alvo de relay selecionado"),
            (_, 0xFC) => self.release(),
            _ => {
                self.refused += 1;
                Handled::refused(opcode, "unsupported", format!("opcode {opcode:#04x}"))
            }
        };

        if handled.ok {
            self.handled += 1;
        } else {
            self.refused += 1;
        }
        if let Some(reply) = handled.reply {
            self.pending = Some(reply);
        } else if !handled.ok {
            self.pending = Some(self.error_frame(opcode));
        }
        handled
    }

    fn error_frame(&self, opcode: u8) -> Report {
        let mut frame = frame_with(opcode, &[]);
        frame[7] = 0xFFu8.wrapping_sub(
            frame[..7]
                .iter()
                .fold(0u8, |acc, byte| acc.wrapping_add(*byte)),
        );
        frame
    }

    fn identify(&self) -> Handled {
        let mut frame = frame_with(
            0x8F,
            &[
                (self.vendor_id >> 8) as u8,
                self.vendor_id as u8,
                (self.product_id >> 8) as u8,
                self.product_id as u8,
                0x01,
                0x00,
            ],
        );
        frame = seal(frame, ChecksumSlot::Byte7);
        Handled::reply(
            0x8F,
            "identify",
            frame,
            format!("vid {:04x} pid {:04x}", self.vendor_id, self.product_id),
        )
    }

    fn get_page(&self, frame: &[u8], layer: LayerKind) -> Handled {
        let opcode = frame[0];
        let (profile, page) = match self.family {
            Family::Yc500 => {
                if frame[2] != 0xF8 || frame[3] != 0x01 {
                    return Handled::refused(opcode, "get-page", "cabeçalho yc500 inválido");
                }
                (frame[1], frame[4])
            }
            Family::Gen2 => {
                if frame[2] != 0xFF {
                    return Handled::refused(opcode, "get-page", "cabeçalho gen2 inválido");
                }
                (frame[1], frame[3])
            }
        };
        if profile as usize >= PROFILES || page >= self.page_count() {
            return Handled::refused(
                opcode,
                "get-page",
                format!("perfil {profile} página {page} fora da grade"),
            );
        }
        let payload = self.page(layer, profile, page);
        let mut reply = match self.family {
            Family::Yc500 => frame_with(opcode, &[profile, 0xF8, 0x01, page]),
            Family::Gen2 => frame_with(
                opcode,
                &[
                    profile,
                    0xFF,
                    page,
                    payload.len() as u8,
                    u8::from(page + 1 == self.page_count()),
                    0,
                ],
            ),
        };
        if place_payload(&mut reply, 8, &payload).is_err() {
            return Handled::refused(opcode, "get-page", "payload não cabe no report");
        }
        let reply = seal(reply, ChecksumSlot::Byte7);
        Handled::reply(
            opcode,
            "get-page",
            reply,
            format!(
                "{} perfil {profile} página {page}: {} bytes",
                layer_name(layer),
                payload.len()
            ),
        )
    }

    fn set_slot(&mut self, frame: &[u8], layer: LayerKind) -> Handled {
        let opcode = frame[0];
        let profile = frame[1];
        let slot = frame[2];
        if profile as usize >= PROFILES || slot as usize >= SLOTS_PER_LAYER {
            return Handled::refused(
                opcode,
                "set-slot",
                format!("perfil {profile} slot {slot} fora da grade"),
            );
        }
        let value = KeySlot::decode([frame[8], frame[9], frame[10], frame[11]]);
        self.store_slot(profile, layer, slot, value);
        Handled::applied(
            opcode,
            "set-slot",
            format!(
                "{} perfil {profile} slot {slot} := {:02x?}",
                layer_name(layer),
                value.encode()
            ),
        )
    }

    fn set_yc500_page(&mut self, frame: &[u8], layer: LayerKind) -> Handled {
        let opcode = frame[0];
        if frame[2] != 0xF8 || frame[3] != 0x01 {
            return Handled::refused(opcode, "set-page", "cabeçalho yc500 inválido");
        }
        let profile = frame[1];
        let page = frame[4];
        if profile as usize >= PROFILES || page >= self.page_count() {
            return Handled::refused(
                opcode,
                "set-page",
                format!("perfil {profile} página {page} fora da grade"),
            );
        }
        self.store_page(layer, profile, page, &frame[8..]);
        Handled::applied(
            opcode,
            "set-page",
            format!(
                "{} perfil {profile} página {page} := 56 bytes",
                layer_name(layer)
            ),
        )
    }

    fn set_gen2_0a(&mut self, frame: &[u8]) -> Handled {
        let opcode = frame[0];
        if frame[2] == 0xFF {
            let profile = frame[1];
            let page = frame[3];
            let len = (frame[4] as usize).min(BULK_PAYLOAD);
            if profile as usize >= PROFILES || page >= self.page_count() {
                return Handled::refused(
                    opcode,
                    "set-page",
                    format!("perfil {profile} página {page} fora da grade"),
                );
            }
            self.store_page(LayerKind::Base, profile, page, &frame[8..8 + len]);
            return Handled::applied(
                opcode,
                "set-page",
                format!("base perfil {profile} página {page} := {len} bytes"),
            );
        }
        // A single-slot write reuses 0x0A with the slot in byte 2.
        let profile = frame[1];
        let slot = frame[2];
        if profile as usize >= PROFILES || slot as usize >= SLOTS_PER_LAYER {
            return Handled::refused(
                opcode,
                "set-slot",
                format!("perfil {profile} slot {slot} fora da grade"),
            );
        }
        let value = KeySlot::decode([frame[8], frame[9], frame[10], frame[11]]);
        self.store_slot(profile, LayerKind::Base, slot, value);
        Handled::applied(
            opcode,
            "set-slot",
            format!(
                "base perfil {profile} slot {slot} := {:02x?}",
                value.encode()
            ),
        )
    }

    fn set_gen2_fn_page(&mut self, frame: &[u8]) -> Handled {
        let opcode = frame[0];
        // Published shape: [profile, 0xFF, page, len, last, os].
        // Vendor shape:    [profile, 0x00, 0xFF, page, len, last].
        let (profile, page, len) = if frame[2] == 0xFF {
            (frame[1], frame[3], frame[4] as usize)
        } else if frame[3] == 0xFF {
            (frame[1], frame[4], frame[5] as usize)
        } else {
            return Handled::refused(opcode, "set-page", "cabeçalho gen2 Fn inválido");
        };
        let len = len.min(BULK_PAYLOAD);
        if profile as usize >= PROFILES || page >= self.page_count() {
            return Handled::refused(
                opcode,
                "set-page",
                format!("perfil {profile} página {page} fora da grade"),
            );
        }
        self.store_page(LayerKind::Fn, profile, page, &frame[8..8 + len]);
        Handled::applied(
            opcode,
            "set-page",
            format!("Fn perfil {profile} página {page} := {len} bytes"),
        )
    }

    fn get_ledparam(&self) -> Handled {
        let mut frame = frame_with(
            0x87,
            &[
                self.lighting.mode,
                self.lighting.speed.wire(self.family),
                self.lighting.brightness,
                (self.lighting.option << 4) | self.lighting.flags.code(),
                self.lighting.rgb.wire_bytes()[0],
                self.lighting.rgb.wire_bytes()[1],
                self.lighting.rgb.wire_bytes()[2],
                0,
            ],
        );
        frame[8] = checksum_bit8(&frame);
        Handled::reply(
            0x87,
            "get-ledparam",
            frame,
            format!(
                "modo {} brilho {}",
                self.lighting.mode, self.lighting.brightness
            ),
        )
    }

    fn set_ledparam(&mut self, frame: &[u8]) -> Handled {
        match LedParam::decode(self.family, frame) {
            Ok(value) => {
                self.lighting = value;
                Handled::applied(
                    0x07,
                    "set-ledparam",
                    format!("modo {} brilho {}", value.mode, value.brightness),
                )
            }
            Err(error) => Handled::refused(0x07, "set-ledparam", error.to_string()),
        }
    }

    fn receiver_status(&self) -> Handled {
        // Not a dongle: nothing is relayed. The frame still has the shape the
        // relay code parses, so a mistaken `open_relay` fails on the missing
        // reply instead of reading garbage.
        let mut frame = [0u8; REPORT_LEN];
        frame[0] = 0;
        frame[1] = 92;
        frame[3] = 0;
        frame[4] = 1;
        frame[5] = 0;
        frame[6] = 1;
        Handled::reply(0xF7, "receiver-status", frame, "sem relay: teclado direto")
    }

    fn release(&mut self) -> Handled {
        match self.pending {
            Some(frame) => Handled::reply(0xFC, "release", frame, "resposta liberada"),
            None => Handled::refused(0xFC, "release", "nada pendente"),
        }
    }
}

fn layer_name(layer: LayerKind) -> &'static str {
    match layer {
        LayerKind::Base => "base",
        LayerKind::Fn => "Fn",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(opcode: u8, fields: &[u8]) -> [u8; REPORT_LEN] {
        let mut frame = frame_with(opcode, fields);
        seal(frame, ChecksumSlot::Byte7)
    }

    fn yc500_page_request(profile: u8, page: u8) -> [u8; REPORT_LEN] {
        packet(0x89, &[profile, 0xF8, 0x01, page])
    }

    fn gen2_page_request(profile: u8, page: u8, len: u8) -> [u8; REPORT_LEN] {
        packet(0x8A, &[profile, 0xFF, page, len, 0, 0])
    }

    #[test]
    fn identify_echoes_the_registry_ids() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let handled = firmware.handle(&packet(0x8F, &[]));
        assert!(handled.ok);
        assert_eq!(handled.action, "identify");
        let reply = handled.reply.expect("resposta");
        assert_eq!(reply[0], 0x8F);
        assert_eq!(&reply[1..5], &[0x31, 0x51, 0x50, 0x54]);
        verify(&reply, ChecksumSlot::Byte7).expect("checksum");
    }

    #[test]
    fn a_yc500_page_read_answers_56_bytes_of_the_initial_keymap() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let handled = firmware.handle(&yc500_page_request(0, 0));
        let reply = handled.reply.expect("resposta");
        assert_eq!(reply[0], 0x89);
        assert_eq!(&reply[1..5], &[0, 0xF8, 1, 0]);
        // Slot 1 is Hid{usage: 0x05} → [0, 0, 5, 0] at offset 8 + 4.
        assert_eq!(&reply[8 + 4..8 + 8], &[0x00, 0x00, 0x05, 0x00]);
        verify(&reply, ChecksumSlot::Byte7).expect("checksum");
    }

    #[test]
    fn a_single_slot_write_reads_back_changed_and_restores() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let before = firmware.slot(0, LayerKind::Base, 12);
        assert_eq!(before, KeySlot::Hid { usage: 0x10 });

        let mut write = frame_with(0x13, &[0, 12, 0, 0, 0, 0, 0]);
        write[8..12].copy_from_slice(&KeySlot::Hid { usage: 0x04 }.encode());
        let write = seal(write, ChecksumSlot::Byte7);
        assert!(firmware.handle(&write).ok);
        assert_eq!(
            firmware.slot(0, LayerKind::Base, 12),
            KeySlot::Hid { usage: 0x04 }
        );

        // The wire sees it too, not just the private state.
        let reply = firmware
            .handle(&yc500_page_request(0, 0))
            .reply
            .expect("página");
        assert_eq!(&reply[8 + 48..8 + 52], &[0x00, 0x00, 0x04, 0x00]);

        let mut restore = frame_with(0x13, &[0, 12, 0, 0, 0, 0, 0]);
        restore[8..12].copy_from_slice(&before.encode());
        let restore = seal(restore, ChecksumSlot::Byte7);
        assert!(firmware.handle(&restore).ok);
        let reply = firmware
            .handle(&yc500_page_request(0, 0))
            .reply
            .expect("página");
        assert_eq!(&reply[8 + 48..8 + 52], &[0x00, 0x00, 0x10, 0x00]);
    }

    #[test]
    fn a_yc500_page_write_is_stored_byte_for_byte() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let mut payload = [0u8; 56];
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(3);
        }
        let mut frame = frame_with(0x09, &[0, 0xF8, 1, 2]);
        frame[8..].copy_from_slice(&payload);
        let frame = seal(frame, ChecksumSlot::Byte7);
        assert!(firmware.handle(&frame).ok);
        assert_eq!(firmware.page(LayerKind::Base, 0, 2), payload);
    }

    #[test]
    fn the_fn_layer_has_its_own_page_and_slot_path() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        assert_eq!(
            firmware.page(LayerKind::Fn, 0, 0),
            vec![0u8; BULK_PAYLOAD],
            "a camada Fn começa transparente"
        );
        let mut frame = frame_with(0x15, &[0, 3, 0, 0, 0, 0, 0]);
        frame[8..12].copy_from_slice(&KeySlot::Hid { usage: 0x3A }.encode());
        let frame = seal(frame, ChecksumSlot::Byte7);
        assert!(firmware.handle(&frame).ok);
        assert_eq!(
            firmware.slot(0, LayerKind::Fn, 3),
            KeySlot::Hid { usage: 0x3A }
        );
        // A GET_FN page request carries the same header as yc500 keymap.
        let reply = firmware
            .handle(&packet(0x90, &[0, 0xF8, 1, 0]))
            .reply
            .expect("Fn");
        assert_eq!(reply[0], 0x90);
        assert_eq!(&reply[8 + 12..8 + 16], &[0x00, 0x00, 0x3A, 0x00]);
    }

    #[test]
    fn the_ledparam_round_trips_through_the_codec() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let get = firmware.handle(&packet(0x87, &[])).reply.expect("LEDPARAM");
        let decoded = LedParam::decode(Family::Yc500, &get).expect("decodifica");
        assert_eq!(decoded, firmware.lighting());

        let value = LedParam::new(
            2,
            Speed::from_host(3).expect("velocidade"),
            200,
            0,
            LedFlags::Rainbow,
            Rgb::WHITE,
        );
        let frame = value.encode_set(Family::Yc500).expect("SET_LEDPARAM");
        assert!(firmware.handle(&frame).ok);
        assert_eq!(firmware.lighting(), value);
        let get = firmware.handle(&packet(0x87, &[])).reply.expect("LEDPARAM");
        assert_eq!(
            LedParam::decode(Family::Yc500, &get).expect("decodifica"),
            value
        );
        // White travels as FA FA FA, as the vendor protocol requires.
        assert_eq!(&get[5..8], &[0xFA, 0xFA, 0xFA]);
    }

    #[test]
    fn gen2_pages_carry_len_and_the_last_page_is_8_bytes() {
        let mut firmware = FakeFirmware::new(Family::Gen2, 0x3151, 0x4015);
        let reply = firmware
            .handle(&gen2_page_request(0, 0, 56))
            .reply
            .expect("página");
        assert_eq!(reply[0], 0x8A);
        assert_eq!(&reply[1..3], &[0, 0xFF]);
        assert_eq!(reply[3], 0);
        assert_eq!(reply[4], 56);
        assert_eq!(reply[5], 0, "página 0 não é a última");

        let last = firmware
            .handle(&gen2_page_request(0, 9, 8))
            .reply
            .expect("última");
        assert_eq!(last[3], 9);
        assert_eq!(last[4], 8);
        assert_eq!(last[5], 1, "a página 9 é a última do gen2");
    }

    #[test]
    fn a_gen2_single_slot_write_is_recognised_by_the_shorter_header() {
        let mut firmware = FakeFirmware::new(Family::Gen2, 0x3151, 0x4015);
        let mut frame = frame_with(0x0A, &[0, 12, 0, 0, 1, 0, 0]);
        frame[8..12].copy_from_slice(&KeySlot::Hid { usage: 0x04 }.encode());
        let frame = seal(frame, ChecksumSlot::Byte7);
        assert!(firmware.handle(&frame).ok);
        assert_eq!(
            firmware.slot(0, LayerKind::Base, 12),
            KeySlot::Hid { usage: 0x04 }
        );
    }

    #[test]
    fn a_bad_checksum_changes_nothing_and_is_counted() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let before = firmware.slot(0, LayerKind::Base, 12);
        let mut frame = frame_with(0x13, &[0, 12, 0, 0, 0, 0, 0]);
        frame[8..12].copy_from_slice(&KeySlot::Hid { usage: 0x04 }.encode());
        let frame = seal(frame, ChecksumSlot::Byte7);
        let mut corrupted = frame;
        corrupted[7] ^= 0x01;
        let handled = firmware.handle(&corrupted);
        assert!(!handled.ok);
        assert_eq!(handled.action, "bad-checksum");
        assert_eq!(firmware.slot(0, LayerKind::Base, 12), before);
        assert_eq!(firmware.refused(), 1);
    }

    #[test]
    fn an_out_of_range_slot_is_refused_without_touching_state() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let frame = packet(0x13, &[0, 200, 0, 0, 0, 0, 0]);
        let handled = firmware.handle(&frame);
        assert!(!handled.ok);
        assert_eq!(handled.action, "set-slot");
        assert_eq!(firmware.refused(), 1);
    }

    #[test]
    fn the_receiver_status_frame_says_there_is_no_relay() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        let handled = firmware.handle(&packet(0xF7, &[]));
        assert!(handled.ok);
        assert_eq!(handled.action, "receiver-status");
        let reply = handled.reply.expect("status");
        assert_eq!(reply[0], 0, "o status não repete o opcode");
        assert_eq!(reply[1], 92, "bateria");
        assert_eq!(reply[3], 0, "aceitação");
        assert_eq!(reply[4], 1, "alvo: teclado");
    }

    #[test]
    fn a_gen2_fn_page_written_through_0x10_reads_back_through_0x90() {
        let mut firmware = FakeFirmware::new(Family::Gen2, 0x3151, 0x4015);
        let mut payload = [0u8; BULK_PAYLOAD];
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte = 0x40u8.wrapping_add(index as u8);
        }
        let mut frame = frame_with(0x10, &[0, 0xFF, 3, BULK_PAYLOAD as u8, 0, 0]);
        frame[8..8 + BULK_PAYLOAD].copy_from_slice(&payload);
        let frame = seal(frame, ChecksumSlot::Byte7);
        assert!(firmware.handle(&frame).ok);
        assert_eq!(firmware.page(LayerKind::Fn, 0, 3), payload.to_vec());

        let reply = firmware
            .handle(&packet(0x90, &[0, 0xFF, 3, BULK_PAYLOAD as u8, 0, 0]))
            .reply
            .expect("leitura Fn gen2");
        assert_eq!(&reply[8..8 + BULK_PAYLOAD], &payload[..]);
        verify(&reply, ChecksumSlot::Byte7).expect("checksum");
    }

    #[test]
    fn the_settle_window_echoes_instead_of_answering() {
        let mut firmware = FakeFirmware::with_behaviour(
            Family::Yc500,
            0x3151,
            0x5054,
            Behaviour {
                settle_ms: 120,
                deaf_after: None,
            },
        );
        let request = packet(0x8F, &[]);
        let handled = firmware.handle(&request);
        assert_eq!(handled.action, "settle-echo");
        assert!(!handled.ok);
        assert_eq!(handled.reply.expect("eco"), request);
        assert_eq!(firmware.echoes(), 1);
        assert_eq!(firmware.handled(), 0, "nada foi aceito na janela");
        assert_eq!(&firmware.answer_get(0, 0)[1..], &request[..]);

        std::thread::sleep(Duration::from_millis(180));
        let handled = firmware.handle(&request);
        assert_eq!(handled.action, "identify", "depois da janela responde");
        assert_eq!(firmware.echoes(), 1);
    }

    #[test]
    fn deaf_after_n_frames_echoes_and_stops_answering() {
        let mut firmware = FakeFirmware::with_behaviour(
            Family::Yc500,
            0x3151,
            0x5054,
            Behaviour {
                settle_ms: 0,
                deaf_after: Some(1),
            },
        );
        assert_eq!(firmware.handle(&packet(0x8F, &[])).action, "identify");
        let second = firmware.handle(&packet(0x87, &[]));
        assert_eq!(second.action, "deaf-echo");
        assert_eq!(second.reply.expect("eco")[0], 0x87);
        assert_eq!(firmware.handle(&packet(0x80, &[])).action, "deaf-echo");
        assert_eq!(firmware.echoes(), 2);
        assert_eq!(firmware.handled(), 1, "só o primeiro quadro foi aceito");
        assert_eq!(&firmware.answer_get(0, 0)[1..], &packet(0x80, &[])[..]);
    }

    #[test]
    fn a_board_deaf_from_the_start_never_answers() {
        let mut firmware = FakeFirmware::with_behaviour(
            Family::Yc500,
            0x3151,
            0x5054,
            Behaviour::deaf(),
        );
        let handled = firmware.handle(&packet(0x8F, &[]));
        assert_eq!(handled.action, "deaf-echo");
        assert!(firmware.is_deaf());
        assert_eq!(firmware.handled(), 0);
    }

    #[test]
    fn a_get_report_answers_report_id_zero_plus_the_last_reply() {
        let mut firmware = FakeFirmware::new(Family::Yc500, 0x3151, 0x5054);
        assert_eq!(firmware.answer_get(0, 0), [0u8; 65], "nada pendente");
        let handled = firmware.handle(&packet(0x8F, &[]));
        assert!(handled.ok);
        let answer = firmware.answer_get(0, 0);
        assert_eq!(answer[0], 0);
        assert_eq!(answer[1], 0x8F);
        assert_eq!(&answer[2..6], &[0x31, 0x51, 0x50, 0x54]);
    }
}
