//! The HID transport boundary and the documented control-request constants.
//!
//! Nothing here opens a device. The caller implements [`HidTransport`] with
//! hidapi, libusb, gousb, a pcap replayer or a test double; the crate then
//! drives the sequences in [`crate::session`], [`crate::perkey`] and
//! [`crate::lcd`] over it.

use crate::error::{Error, Result};

/// `bmRequestType` for HID SET_REPORT (host→device, class, interface).
///
/// `ai-docs/hid-protocol.md:229` — table row `SET_REPORT | 0x21 | 0x09 | 0x0300 | 3 | 64`.
pub const BM_REQUEST_TYPE_SET_REPORT: u8 = 0x21;

/// `bmRequestType` for HID GET_REPORT (device→host, class, interface).
///
/// `ai-docs/hid-protocol.md:230` — `GET_REPORT | 0xA1 | 0x01 | 0x0300 | 3 | 64`.
pub const BM_REQUEST_TYPE_GET_REPORT: u8 = 0xA1;

/// `bRequest` value for SET_REPORT.
pub const B_REQUEST_SET_REPORT: u8 = 0x09;

/// `bRequest` value for GET_REPORT.
pub const B_REQUEST_GET_REPORT: u8 = 0x01;

/// `wValue` for feature report ID 0: report type `0x03` in the high byte.
///
/// `ai-docs/hid-protocol.md:235-236` — "The `wValue` is `0x0300` = feature
/// report type (`0x03`) << 8 | report ID (`0x00`)."
pub const W_VALUE_FEATURE_REPORT_ID_0: u16 = 0x0300;

/// Report type nibble carried in the high byte of `wValue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportType {
    /// `wValue` high byte `0x01`.
    Input,
    /// `wValue` high byte `0x02` (family-A TFT pages sent as control transfers
    /// — documented as **crashing the firmware**, see
    /// `ai-docs/lcd-upload-investigation.md:116-148`).
    Output,
    /// `wValue` high byte `0x03`.
    Feature,
}

impl ReportType {
    /// High byte of `wValue` for this report type.
    pub const fn w_value_high(self) -> u8 {
        match self {
            ReportType::Input => 0x01,
            ReportType::Output => 0x02,
            ReportType::Feature => 0x03,
        }
    }
}

/// `wValue` for a given report type and report ID.
pub const fn feature_w_value(report_id: u8) -> u16 {
    ((ReportType::Feature.w_value_high() as u16) << 8) | (report_id as u16)
}

/// A fully specified HID control request, so tests can compare the tuple the
/// caller is expected to issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlRequest {
    /// `bmRequestType`.
    pub bm_request_type: u8,
    /// `bRequest`.
    pub b_request: u8,
    /// `wValue`.
    pub w_value: u16,
    /// `wIndex` — the HID interface number, e.g. 3 on the F108 Pro.
    pub w_index: u16,
    /// `wLength`.
    pub w_length: u16,
}

impl ControlRequest {
    /// SET_REPORT for a 64-byte feature report on `interface`.
    ///
    /// `ai-docs/hid-protocol.md:216-219`:
    /// ```text
    /// dev.Control(0x21, 0x09, 0x0300, 3, buf[:])
    /// ```
    pub const fn set_feature(interface: u8, len: u16) -> Self {
        Self {
            bm_request_type: BM_REQUEST_TYPE_SET_REPORT,
            b_request: B_REQUEST_SET_REPORT,
            w_value: W_VALUE_FEATURE_REPORT_ID_0,
            w_index: interface as u16,
            w_length: len,
        }
    }

    /// GET_REPORT for a 64-byte feature report on `interface`.
    ///
    /// `ai-docs/hid-protocol.md:220-222`:
    /// ```text
    /// dev.Control(0xA1, 0x01, 0x0300, 3, rbuf[:])
    /// ```
    pub const fn get_feature(interface: u8, len: u16) -> Self {
        Self {
            bm_request_type: BM_REQUEST_TYPE_GET_REPORT,
            b_request: B_REQUEST_GET_REPORT,
            w_value: W_VALUE_FEATURE_REPORT_ID_0,
            w_index: interface as u16,
            w_length: len,
        }
    }
}

/// Timing rules, measured rather than invented.
///
/// Family B: 35 ms before every write (`cmd_delaytime` in the vendor's
/// `config.xml`, `ai-docs/hid-protocol.md:245`), 50 ms before the read
/// (`docs/MACOS-800A.md:57-59`, `legacy.rs:120-125`). A START answered with
/// `FF` or an empty report is retried for ~2 s (`legacy.rs:160-178`). LCD pages
/// get a 300 ms ack timeout (`ai-docs/lcd-upload-investigation.md:79`).
///
/// Family A: the web driver only paces TFT chunks, 10 ms by default
/// (`docs/PROTOCOL.md:206`, `AK820_TFT_PACE_MS`), and probes the first ack for
/// 1 s then waits 1.5 s per chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pacing {
    /// Sleep before writing a control packet.
    pub pre_write_ms: u32,
    /// Sleep between the write and the feature read.
    pub post_write_ms: u32,
    /// Delay between START retries while the device is busy.
    pub start_retry_ms: u32,
    /// Maximum START attempts, including the last one.
    pub start_attempts: u32,
    /// Timeout for one LCD page acknowledgement.
    pub page_ack_ms: u32,
    /// Optional pacing between bulk chunks (family A only).
    pub chunk_pace_ms: u32,
}

impl Pacing {
    /// Family B, as measured on `0C45:800A` (`docs/MACOS-800A.md:57-59`).
    pub const FEATURE_VENDOR: Self = Self {
        pre_write_ms: 35,
        post_write_ms: 50,
        start_retry_ms: 300,
        start_attempts: 10,
        page_ack_ms: 300,
        chunk_pace_ms: 0,
    };

    /// Family A web driver defaults (`docs/PROTOCOL.md:203-206`).
    pub const WEB: Self = Self {
        pre_write_ms: 0,
        post_write_ms: 0,
        start_retry_ms: 0,
        start_attempts: 1,
        page_ack_ms: 1500,
        chunk_pace_ms: 10,
    };

    /// The pacing a profile should use.
    pub const fn for_profile(profile: crate::profile::Profile) -> Self {
        match profile {
            crate::profile::Profile::FeatureFf13 => Self::FEATURE_VENDOR,
            crate::profile::Profile::WebAa55 => Self::WEB,
        }
    }
}

/// The caller's HID layer.
///
/// Every method is a single USB operation; sequencing, retries and validation
/// belong to this crate. `sleep_ms` has a real implementation by default so a
/// production transport only needs the four I/O methods, while a test double
/// overrides it to record requested delays instead of waiting.
pub trait HidTransport {
    /// Send one 64-byte feature report (no report ID in the buffer).
    fn set_feature_report(&mut self, report: &[u8]) -> Result<()>;

    /// Read one feature report into `buf`; return the number of bytes read.
    fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize>;

    /// Send an output report on the vendor interrupt OUT endpoint (family A
    /// TFT chunks). Transports without interrupt endpoints may refuse.
    fn write_output_report(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::Transport(
            "this transport has no vendor output endpoint".into(),
        ))
    }

    /// Write one 4096-byte LCD page on interrupt EP OUT.
    fn write_interrupt_page(&mut self, _page: &[u8]) -> Result<()> {
        Err(Error::Transport(
            "this transport has no LCD interrupt OUT endpoint".into(),
        ))
    }

    /// Read the 64-byte page acknowledgement from interrupt EP IN, waiting at
    /// most `timeout_ms`. The documented value is 300 ms
    /// (`ai-docs/lcd-upload-investigation.md:79`,
    /// `pkg/aula/lcd.go:76-86` uses a 300 ms context).
    fn read_interrupt_ack(&mut self, _buf: &mut [u8], _timeout_ms: u32) -> Result<usize> {
        Err(Error::Transport(
            "this transport has no LCD interrupt IN endpoint".into(),
        ))
    }

    /// Wait. Override in tests to record rather than sleep.
    fn sleep_ms(&mut self, ms: u32) {
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(u64::from(ms)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;

    #[test]
    fn set_and_get_feature_requests_match_the_documented_tuples() {
        let set = ControlRequest::set_feature(3, 64);
        assert_eq!(set.bm_request_type, 0x21);
        assert_eq!(set.b_request, 0x09);
        assert_eq!(set.w_value, 0x0300);
        assert_eq!(set.w_index, 3);
        assert_eq!(set.w_length, 64);

        let get = ControlRequest::get_feature(3, 64);
        assert_eq!(get.bm_request_type, 0xA1);
        assert_eq!(get.b_request, 0x01);
        assert_eq!(get.w_value, 0x0300);
        assert_eq!(get.w_index, 3);
    }

    #[test]
    fn w_value_encodes_the_feature_report_type() {
        assert_eq!(feature_w_value(0), 0x0300);
        assert_eq!(feature_w_value(1), 0x0301);
        assert_eq!(ReportType::Output.w_value_high(), 0x02);
        assert_eq!(ReportType::Input.w_value_high(), 0x01);
        assert_eq!(ReportType::Feature.w_value_high(), 0x03);
    }

    #[test]
    fn pacing_matches_the_measured_values() {
        let f = Pacing::for_profile(Profile::FeatureFf13);
        assert_eq!(f.pre_write_ms, 35);
        assert_eq!(f.post_write_ms, 50);
        assert_eq!(f.start_retry_ms, 300);
        assert_eq!(f.start_attempts, 10);
        assert_eq!(f.page_ack_ms, 300);

        let w = Pacing::for_profile(Profile::WebAa55);
        assert_eq!(w.chunk_pace_ms, 10);
        assert_eq!(w.page_ack_ms, 1500);
    }

    #[test]
    fn default_sleep_does_not_panic_on_zero() {
        struct T;
        impl HidTransport for T {
            fn set_feature_report(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn get_feature_report(&mut self, _: &mut [u8]) -> Result<usize> {
                Ok(64)
            }
        }
        T.sleep_ms(0);
    }
}
