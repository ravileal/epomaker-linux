//! The HE65 V2 impersonator: the smallest firmware that keeps a vendor app happy.
//!
//! Unlike [`crate::firmware::FakeFirmware`], this handler does not try to model
//! a keyboard. It knows only the frames a real 3151:5030 board answers and what
//! it answers them with, so the interesting output is the log: every feature
//! frame the vendor stack writes lands in the trace with its timestamp and its
//! 64 raw bytes.
//!
//! Known traffic (all report ID 0, 64-byte feature reports):
//!
//! | request                                  | answer                                    |
//! |------------------------------------------|-------------------------------------------|
//! | `8f 00 00 00 00 00 00 70`                 | `8f 59 0d 00 00 00 00 09` (fixed identity) |
//! | `8a <profile> ff <page> 00 00 00 <ck>`   | `8a <profile> ff <page> <len> <last> 00 <ck>` + page |
//! | `0a <profile> <slot> 00 00 01 00 <ck>` + 4-byte value | the same frame (status echo) |
//! | anything else                            | a neutral frame: opcode echoed, payload zero, valid checksum |
//!
//! The identity answer is reproduced byte for byte from a real capture even
//! though its last byte (`0x09`) is not `0xFF - sum(0..7)` (`0x0A`); the board
//! itself does that, so the harness does not "fix" it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use royuan_codec::frame::{checksum_bit7, checksum_bit8, seal, ChecksumSlot, Report, REPORT_LEN};
use royuan_codec::keymap::{BULK_PAYLOAD, LAYER_BYTES, SLOTS_PER_LAYER};

use crate::handler::{Handled, Handler};

/// The identity frame a real HE65 V2 (3151:5030) answers `0x8F` with.
pub const IDENTIFY_REPLY: [u8; 8] = [0x8F, 0x59, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x09];

/// Keymap profiles the wire addresses (byte 1 of a frame).
pub const PROFILES: usize = 8;

/// Pages the gen2 bulk read walks (same grid `royuan-codec` uses).
pub const PAGES: u8 = 10;

/// Counters shared with the binary so it can print a summary after shutdown.
#[derive(Debug, Default)]
pub struct Stats {
    pub frames: AtomicUsize,
    pub gets: AtomicUsize,
    pub unknown: AtomicUsize,
    pub echoed: AtomicUsize,
}

impl Stats {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            frames: self.frames.load(Ordering::Relaxed),
            gets: self.gets.load(Ordering::Relaxed),
            unknown: self.unknown.load(Ordering::Relaxed),
            echoed: self.echoed.load(Ordering::Relaxed),
        }
    }
}

/// A plain copy of [`Stats`] for reporting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub frames: usize,
    pub gets: usize,
    pub unknown: usize,
    pub echoed: usize,
}

/// The fake board.
#[derive(Debug)]
pub struct He65Firmware {
    /// 8 profiles × 512 bytes of plausible keymap, 4-byte slots.
    keymap: Vec<u8>,
    /// Report answering the next feature `GET_REPORT`, report ID excluded.
    pending: Option<Report>,
    stats: Arc<Stats>,
}

impl Default for He65Firmware {
    fn default() -> Self {
        Self::new()
    }
}

impl He65Firmware {
    pub fn new() -> Self {
        let mut keymap = vec![0u8; PROFILES * LAYER_BYTES];
        for profile in 0..PROFILES {
            for slot in 0..SLOTS_PER_LAYER {
                // Same plausible spread as the acceptance fake: letters first,
                // then digits, then modifiers — a host that draws a layout sees
                // a layout instead of 128 identical transparent keys.
                let usage = match slot {
                    0..=51 => 0x04 + slot as u8,
                    52..=61 => 0x1E + (slot as u8 - 52),
                    62 => 0x28, // Enter
                    63 => 0x2A, // Backspace
                    64 => 0x2B, // Tab
                    65 => 0x2C, // Space
                    66 => 0x29, // Escape
                    _ => 0xE0 + ((slot as u8 - 67) % 8), // modifiers, then nothing
                };
                let offset = profile * LAYER_BYTES + slot * 4;
                keymap[offset..offset + 4].copy_from_slice(&[0x00, 0x00, usage, 0x00]);
            }
        }
        Self {
            keymap,
            pending: None,
            stats: Arc::new(Stats::default()),
        }
    }

    /// Handle on the counters, safe to clone before the handler is moved into
    /// the server thread.
    pub fn stats(&self) -> Arc<Stats> {
        Arc::clone(&self.stats)
    }

    /// A second handler that reports into the same counters (one device pair,
    /// one summary).
    pub fn with_stats(stats: Arc<Stats>) -> Self {
        let mut firmware = Self::new();
        firmware.stats = stats;
        firmware
    }

    /// Bytes carried by `page` of `profile` (56, or 8 on the last page).
    pub fn page(&self, profile: u8, page: u8) -> Vec<u8> {
        if profile as usize >= PROFILES || page >= PAGES {
            return Vec::new();
        }
        let start = profile as usize * LAYER_BYTES + page as usize * BULK_PAYLOAD;
        let len = LAYER_BYTES.saturating_sub(page as usize * BULK_PAYLOAD).min(BULK_PAYLOAD);
        self.keymap[start..start + len].to_vec()
    }

    /// One 4-byte slot of one profile.
    pub fn slot(&self, profile: u8, slot: u8) -> [u8; 4] {
        if profile as usize >= PROFILES || slot as usize >= SLOTS_PER_LAYER {
            return [0; 4];
        }
        let offset = profile as usize * LAYER_BYTES + slot as usize * 4;
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(&self.keymap[offset..offset + 4]);
        bytes
    }

    fn store_slot(&mut self, profile: u8, slot: u8, value: [u8; 4]) {
        if profile as usize >= PROFILES || slot as usize >= SLOTS_PER_LAYER {
            return;
        }
        let offset = profile as usize * LAYER_BYTES + slot as usize * 4;
        self.keymap[offset..offset + 4].copy_from_slice(&value);
    }

    fn identify(&mut self) -> Handled {
        let mut reply = [0u8; REPORT_LEN];
        reply[..IDENTIFY_REPLY.len()].copy_from_slice(&IDENTIFY_REPLY);
        Handled::reply(
            0x8F,
            "identify",
            reply,
            "identity fixa 8f 59 0d 00 00 00 00 09 (HE65 V2 3151:5030)",
        )
    }

    fn get_page(&mut self, frame: &[u8]) -> Handled {
        let profile = frame[1];
        // Published shape `8a <profile> ff <page> ...`; the vendor shape seen
        // on the wire may carry an extra zero, so accept `ff` at byte 2 or 3.
        let page = if frame[2] == 0xFF {
            frame[3]
        } else if frame[3] == 0xFF {
            frame[4]
        } else {
            frame[3]
        };
        if profile as usize >= PROFILES || page >= PAGES {
            return Handled::refused(
                0x8A,
                "get-page",
                format!("perfil {profile} página {page} fora da grade"),
            );
        }
        let payload = self.page(profile, page);
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x8A;
        reply[1] = profile;
        reply[2] = 0xFF;
        reply[3] = page;
        reply[4] = payload.len() as u8;
        reply[5] = u8::from(page + 1 == PAGES);
        reply[8..8 + payload.len()].copy_from_slice(&payload);
        let reply = seal(reply, ChecksumSlot::Byte7);
        Handled::reply(
            0x8A,
            "get-page",
            reply,
            format!("perfil {profile} página {page}: {} bytes", payload.len()),
        )
    }

    fn set_slot(&mut self, frame: &[u8]) -> Handled {
        let profile = frame[1];
        let slot = frame[2];
        let value = [frame[8], frame[9], frame[10], frame[11]];
        self.store_slot(profile, slot, value);
        let mut reply = [0u8; REPORT_LEN];
        reply.copy_from_slice(&frame[..REPORT_LEN]);
        Handled::reply(
            0x0A,
            "set-slot",
            reply,
            format!("perfil {profile} slot {slot} := {value:02x?} (eco de status)"),
        )
    }

    fn get_ledparam(&mut self) -> Handled {
        // Plausible LEDPARAM: mode 1 (fixed), speed 2, full brightness, red.
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x87;
        reply[1] = 0x01;
        reply[2] = 0x02;
        reply[3] = 0xFF;
        reply[4] = 0x00;
        reply[5] = 0x00;
        reply[6] = 0x00;
        reply[7] = 0xFF;
        reply[8] = checksum_bit8(&reply);
        Handled::reply(0x87, "get-ledparam", reply, "LEDPARAM plausível")
    }

    /// Echo any other write back as a status frame: the bytes the host sent,
    /// unchanged. That is what the board does for `0x07` and for the page
    /// writes, and it never leaks a payload the app would parse as data.
    fn echo(frame: &[u8], action: &'static str) -> Handled {
        let mut reply = [0u8; REPORT_LEN];
        let n = frame.len().min(REPORT_LEN);
        reply[..n].copy_from_slice(&frame[..n]);
        Handled::reply(frame[0], action, reply, "eco de status")
    }

    /// The neutral answer for an opcode we do not know: opcode kept, payload
    /// zeroed, checksum valid. The app sees a well-formed status frame instead
    /// of a timeout, so the session keeps going and the next frame is logged.
    fn neutral(frame: &[u8]) -> Handled {
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = frame[0];
        reply[7] = checksum_bit7(&reply);
        Handled::reply(
            frame[0],
            "unknown-neutral",
            reply,
            format!("opcode {:02x} desconhecido: quadro neutro", frame[0]),
        )
    }
}

impl Handler for He65Firmware {
    fn handle(&mut self, frame: &[u8]) -> Handled {
        if frame.len() < REPORT_LEN {
            return Handled::refused(0, "short-frame", format!("{} bytes", frame.len()));
        }
        let mut buf = [0u8; REPORT_LEN];
        buf.copy_from_slice(&frame[..REPORT_LEN]);
        self.stats.frames.fetch_add(1, Ordering::Relaxed);

        let handled = match buf[0] {
            0x8F => self.identify(),
            0x8A => self.get_page(&buf),
            0x90 => self.get_page(&buf),
            0x0A => self.set_slot(&buf),
            0x87 => self.get_ledparam(),
            0x07 | 0x08 | 0x09 | 0x10 | 0x13 | 0x15 => {
                self.stats.echoed.fetch_add(1, Ordering::Relaxed);
                Self::echo(&buf, "status-echo")
            }
            _ => {
                self.stats.unknown.fetch_add(1, Ordering::Relaxed);
                Self::neutral(&buf)
            }
        };
        if let Some(reply) = handled.reply {
            self.pending = Some(reply);
        }
        handled
    }

    fn answer_get(&mut self, report_number: u8, report_type: u8) -> [u8; REPORT_LEN + 1] {
        self.stats.gets.fetch_add(1, Ordering::Relaxed);
        let mut out = [0u8; REPORT_LEN + 1];
        out[0] = report_number;
        if report_type != 0 {
            return out;
        }
        if let Some(pending) = self.pending {
            out[1..].copy_from_slice(&pending);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(bytes: &[u8]) -> [u8; REPORT_LEN] {
        let mut frame = [0u8; REPORT_LEN];
        frame[..bytes.len()].copy_from_slice(bytes);
        frame
    }

    /// `8f 00 00 00 00 00 00 70`: checksum = 0xFF - sum(bytes 0..7).
    fn sealed_request(opcode: u8, fields: &[u8]) -> [u8; REPORT_LEN] {
        let mut frame = [0u8; REPORT_LEN];
        frame[0] = opcode;
        frame[1..1 + fields.len()].copy_from_slice(fields);
        frame[7] = checksum_bit7(&frame);
        frame
    }

    #[test]
    fn identify_answers_the_exact_real_board_bytes() {
        let mut firmware = He65Firmware::new();
        let handled = firmware.handle(&sealed_request(0x8F, &[]));
        assert!(handled.ok);
        assert_eq!(handled.action, "identify");
        let reply = handled.reply.expect("identidade");
        assert_eq!(&reply[..8], &[0x8F, 0x59, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x09]);
        assert_eq!(&reply[8..], &[0u8; 56]);
        // And it is what a GET_REPORT returns, with report id 0 in front.
        let answer = firmware.answer_get(0, 0);
        assert_eq!(answer[0], 0);
        assert_eq!(&answer[1..9], &IDENTIFY_REPLY);
    }

    #[test]
    fn a_page_read_answers_56_bytes_and_marks_the_last_page() {
        let mut firmware = He65Firmware::new();
        let handled = firmware.handle(&sealed_request(0x8A, &[0, 0xFF, 0, 0, 0, 0]));
        let reply = handled.reply.expect("página");
        assert_eq!(&reply[..8], &[0x8A, 0, 0xFF, 0, 56, 0, 0, reply[7]]);
        assert_eq!(reply[7], checksum_bit7(&reply), "checksum em byte 7");
        // Slot 0 of profile 0 is HID usage 0x04 (letter 'a').
        assert_eq!(&reply[8..12], &[0x00, 0x00, 0x04, 0x00]);

        let last = firmware
            .handle(&sealed_request(0x8A, &[0, 0xFF, 9, 0, 0, 0]))
            .reply
            .expect("última página");
        assert_eq!((last[3], last[4], last[5]), (9, 8, 1));
    }

    #[test]
    fn a_page_read_of_another_profile_returns_that_profiles_bytes() {
        let mut firmware = He65Firmware::new();
        let reply = firmware
            .handle(&sealed_request(0x8A, &[3, 0xFF, 1, 0, 0, 0]))
            .reply
            .expect("perfil 3");
        assert_eq!(reply[1], 3);
        assert_eq!(reply[3], 1);
    }

    #[test]
    fn a_slot_write_is_stored_and_echoed_back_unchanged() {
        let mut firmware = He65Firmware::new();
        let mut frame = sealed_request(0x0A, &[0, 12, 0, 0, 1, 0, 0]);
        frame[8..12].copy_from_slice(&[0x00, 0x00, 0x3A, 0x00]);
        frame[7] = checksum_bit7(&frame);
        let handled = firmware.handle(&frame);
        assert!(handled.ok);
        assert_eq!(handled.action, "set-slot");
        assert_eq!(handled.reply.expect("eco"), frame);
        assert_eq!(firmware.slot(0, 12), [0x00, 0x00, 0x3A, 0x00]);
    }

    #[test]
    fn an_unknown_opcode_is_logged_and_answered_neutrally() {
        let mut firmware = He65Firmware::new();
        let handled = firmware.handle(&sealed_request(0x9B, &[1, 2, 3]));
        assert!(handled.ok, "desconhecido não pode travar o host");
        assert_eq!(handled.action, "unknown-neutral");
        let reply = handled.reply.expect("neutro");
        assert_eq!(reply[0], 0x9B);
        assert_eq!(&reply[1..7], &[0u8; 6]);
        assert_eq!(reply[7], checksum_bit7(&reply));
        assert_eq!(firmware.stats().snapshot().unknown, 1);
    }

    #[test]
    fn counts_track_frames_and_reads() {
        let mut firmware = He65Firmware::new();
        firmware.handle(&sealed_request(0x8F, &[]));
        firmware.handle(&sealed_request(0x8A, &[0, 0xFF, 0, 0, 0, 0]));
        firmware.answer_get(0, 0);
        let stats = firmware.stats();
        let snapshot = stats.snapshot();
        assert_eq!(snapshot.frames, 2);
        assert_eq!(snapshot.gets, 1);
        assert_eq!(snapshot.unknown, 0);
    }

    #[test]
    fn a_get_with_nothing_pending_answers_zeros() {
        let mut firmware = He65Firmware::new();
        assert_eq!(firmware.answer_get(0, 0), [0u8; REPORT_LEN + 1]);
    }

    #[test]
    fn a_non_feature_get_answers_no_payload() {
        let mut firmware = He65Firmware::new();
        firmware.handle(&sealed_request(0x8F, &[]));
        let answer = firmware.answer_get(0, 1);
        assert_eq!(answer, [0u8; REPORT_LEN + 1]);
    }

    #[test]
    fn the_request_buffer_is_not_read_past_64_bytes() {
        let mut firmware = He65Firmware::new();
        let long = request(&[0x8F]);
        let handled = firmware.handle(&long);
        assert!(handled.ok);
    }
}
