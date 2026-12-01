//! Device-info and battery decoders.
//!
//! Family A answers `GET_DEVICE_INFO` (16) with 48 bytes
//! (`docs/HANDOFF.md:117-128`, `commands/system.rs:37-64`). Family B has no
//! decoded info response — only the `20 01` battery query, which echoes
//! `20 01` and puts the level in byte 4 (`legacy.rs:287-306`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// `GET_DEVICE_INFO`, family A.
///
/// `docs/PROTOCOL.md:98`.
pub const CMD_GET_DEVICE_INFO: u8 = 16;

/// Decoded length of the family-A response.
///
/// `docs/HANDOFF.md:81` — "`GET_DEVICE_INFO` | **16 (0x10)** | 48-byte response".
pub const DEVICE_INFO_BYTES: usize = 48;

/// Battery query on family B, sent without the `04` prefix.
///
/// `legacy.rs:299-303` — "This query has no 04 control prefix: report ID 0,
/// then 20 01."
pub const BATTERY_QUERY: [u8; 2] = [0x20, 0x01];

/// `0xFF` battery reading: wired or full, never a percentage.
///
/// `docs/MACOS-800A.md:41` — "Battery | Query 20 01; FF preserved as
/// wired/full sentinel".
pub const BATTERY_WIRED_FULL: u8 = 0xFF;

/// Family-A device information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDeviceInfo {
    /// Byte 0: flash size class.
    pub rom_size: u8,
    /// Bytes 2–3: macro storage budget.
    pub macro_space_size: u16,
    /// Bytes 4–5: vendor id echoed by the device.
    pub vid: u16,
    /// Bytes 6–7: product id echoed by the device.
    pub pid: u16,
    /// Bytes 8–9 decoded: firmware version × 100 (1.07 → 107).
    pub firmware_hundredths: u16,
    /// Bytes 10–11.
    pub sensor: u16,
    /// Bytes 12–13.
    pub manufacturer_id: u16,
    /// Bytes 14–15.
    pub product_id: u16,
    /// Byte 16.
    pub work_mode: u8,
    /// Byte 17.
    pub battery_level: u8,
    /// Byte 18: 1 = charging.
    pub charge_status: u8,
    /// Byte 19: active onboard profile, 0-based.
    pub current_profile: u8,
    /// Bytes 20–21.
    pub axis_info: u16,
    /// Bytes 22–23.
    pub tft_max_frames: u16,
    /// Bytes 24–25.
    pub gif_max_frames: u16,
    /// Bytes 26–27.
    pub led_max_frames: u16,
    /// Byte 28: `0xFF` means "no screen" (`docs/research/2026-10-25-board-scan.md:85`).
    pub tft_direction: u8,
    /// Byte 29.
    pub rt_precision: u8,
    /// Byte 30.
    pub frame_version: u8,
    /// Byte 31.
    pub lighting_version: u8,
}

impl WebDeviceInfo {
    /// Parse a response payload. Fields past the end of a short reply read as
    /// zero, which is what the vendor JS does.
    ///
    /// Version decoding, `commands/system.rs:42-47`:
    /// `v = ((e[8] & 0x0F) + ((e[8] & 0xF0) >> 4) * 10 + e[9] * 100) / 100`.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 32 {
            return Err(Error::ShortBuffer {
                needed: 32,
                got: bytes.len(),
            });
        }
        let g = |i: usize| bytes.get(i).copied().unwrap_or(0);
        let w = |lo: usize, hi: usize| u16::from(g(lo)) | (u16::from(g(hi)) << 8);
        let v8 = u16::from(g(8));
        let v9 = u16::from(g(9));
        let firmware_hundredths = (v8 & 0x0F) + ((v8 & 0xF0) >> 4) * 10 + v9 * 100;
        Ok(Self {
            rom_size: g(0),
            macro_space_size: w(2, 3),
            vid: w(4, 5),
            pid: w(6, 7),
            firmware_hundredths,
            sensor: w(10, 11),
            manufacturer_id: w(12, 13),
            product_id: w(14, 15),
            work_mode: g(16),
            battery_level: g(17),
            charge_status: g(18),
            current_profile: g(19),
            axis_info: w(20, 21),
            tft_max_frames: w(22, 23),
            gif_max_frames: w(24, 25),
            led_max_frames: w(26, 27),
            tft_direction: g(28),
            rt_precision: g(29),
            frame_version: g(30),
            lighting_version: g(31),
        })
    }

    /// Firmware version as `(major, minor)`.
    pub const fn firmware_version(&self) -> (u8, u8) {
        (
            (self.firmware_hundredths / 100) as u8,
            (self.firmware_hundredths % 100) as u8,
        )
    }

    /// Whether the board has a screen at all.
    pub const fn has_screen(&self) -> bool {
        self.tft_direction != 0xFF
    }

    /// Whether the device reports itself charging.
    pub const fn is_charging(&self) -> bool {
        self.charge_status == 1
    }
}

/// Family-B battery reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Battery {
    /// Measured percentage, 0–100.
    Percent(u8),
    /// `FF`: wired or full. Deliberately not a percentage.
    WiredFull,
    /// No usable reading (echo mismatch, absent field, out-of-range value).
    Unknown,
}

/// Decode the family-B battery reply.
///
/// `legacy.rs:287-292`:
/// ```text
/// let raw = (response.len() >= 5 && response[1..3] == [0x20, 1])
///     .then(|| response[4]);
/// percent: raw.filter(|&v| v <= 100),
/// wired_full: raw == Some(255),
/// ```
pub fn decode_feature_battery(reply: &[u8]) -> Battery {
    if reply.len() < 5 || reply[1..3] != BATTERY_QUERY {
        return Battery::Unknown;
    }
    match reply[4] {
        BATTERY_WIRED_FULL => Battery::WiredFull,
        p if p <= 100 => Battery::Percent(p),
        _ => Battery::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [u8; DEVICE_INFO_BYTES] {
        let mut b = [0u8; DEVICE_INFO_BYTES];
        b[0] = 0x0F;
        b[2..4].copy_from_slice(&3072u16.to_le_bytes());
        b[4..6].copy_from_slice(&0x0C45u16.to_le_bytes());
        b[6..8].copy_from_slice(&0x800Au16.to_le_bytes());
        b[8] = 0x07; // 0.7
        b[9] = 0x01; // + 1.00 → 1.07
        b[17] = 85;
        b[18] = 1;
        b[19] = 2;
        b[22..24].copy_from_slice(&255u16.to_le_bytes());
        b[24..26].copy_from_slice(&30u16.to_le_bytes());
        b[26..28].copy_from_slice(&12u16.to_le_bytes());
        b[28] = 0x00;
        b[30] = 4;
        b
    }

    #[test]
    fn parses_the_documented_device_info_layout() {
        let info = WebDeviceInfo::parse(&fixture()).unwrap();
        assert_eq!(info.vid, 0x0C45);
        assert_eq!(info.pid, 0x800A);
        assert_eq!(info.macro_space_size, 3072);
        assert_eq!(info.firmware_hundredths, 107);
        assert_eq!(info.firmware_version(), (1, 7));
        assert_eq!(info.battery_level, 85);
        assert!(info.is_charging());
        assert_eq!(info.current_profile, 2);
        assert_eq!(info.tft_max_frames, 255);
        assert_eq!(info.gif_max_frames, 30);
        assert_eq!(info.led_max_frames, 12);
        assert!(info.has_screen());
        assert_eq!(info.frame_version, 4);
    }

    #[test]
    fn firmware_encoding_matches_the_bcd_formula() {
        for (b8, b9, expected) in [(0x07u8, 0x01u8, 107u16), (0x10, 0x00, 10), (0x23, 0x02, 223)] {
            let mut raw = fixture();
            raw[8] = b8;
            raw[9] = b9;
            assert_eq!(
                WebDeviceInfo::parse(&raw).unwrap().firmware_hundredths,
                expected
            );
        }
    }

    #[test]
    fn screen_absence_is_the_ff_sentinel() {
        let mut raw = fixture();
        raw[28] = 0xFF;
        assert!(!WebDeviceInfo::parse(&raw).unwrap().has_screen());
    }

    #[test]
    fn truncated_replies_are_refused_below_the_last_known_field() {
        assert_eq!(
            WebDeviceInfo::parse(&[0u8; 31]),
            Err(Error::ShortBuffer {
                needed: 32,
                got: 31
            })
        );
    }

    #[test]
    fn battery_reads_a_percentage_only_when_it_is_one() {
        // 00 20 01 01 55 ... → the query echoed, 85 % in byte 4.
        let mut reply = [0u8; 64];
        reply[1] = 0x20;
        reply[2] = 0x01;
        reply[3] = 0x01;
        reply[4] = 85;
        assert_eq!(decode_feature_battery(&reply), Battery::Percent(85));
    }

    #[test]
    fn battery_ff_is_wired_or_full_not_a_percentage() {
        let mut reply = [0u8; 64];
        reply[1] = 0x20;
        reply[2] = 0x01;
        reply[4] = 0xFF;
        assert_eq!(decode_feature_battery(&reply), Battery::WiredFull);
    }

    #[test]
    fn battery_rejects_echo_mismatch_and_out_of_range() {
        let mut wrong = [0u8; 64];
        wrong[1] = 0x04;
        wrong[2] = 0x02;
        wrong[4] = 85;
        assert_eq!(decode_feature_battery(&wrong), Battery::Unknown);

        let mut absurd = [0u8; 64];
        absurd[1] = 0x20;
        absurd[2] = 0x01;
        absurd[4] = 101;
        assert_eq!(decode_feature_battery(&absurd), Battery::Unknown);
        assert_eq!(decode_feature_battery(&[0x20, 0x01]), Battery::Unknown);
    }

    #[test]
    fn query_bytes_have_no_control_prefix() {
        assert_eq!(BATTERY_QUERY, [0x20, 0x01]);
    }
}
