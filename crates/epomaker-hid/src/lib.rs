//! Transport for the ROYUAN ("容园") family used by current EPOMAKER gear.
//!
//! Wire facts, all taken from the vendor bundle and from hardware captures
//! documented in `docs/RE-MAP.md`:
//!
//! * 64-byte HID **feature** reports, report ID 0, on the vendor collection
//!   (usage page `0xFFFF`, usage `2`).
//! * A GET echoes the opcode in byte 0; a SET leaves no reply.
//! * Checksum is `0xFF - (sum & 0xFF)`, stored at byte 7 for app-mode commands
//!   and byte 8 for `SET_LEDPARAM`/`SET_SLEDPARAM`.
//! * A 2.4 GHz receiver answers its own Bit7 opcodes and relays anything else
//!   once you select a target and release the reply explicitly.
//!
//! Every control transfer runs on a single I/O thread owned by the transport,
//! and the caller waits for it with a deadline ([`DEFAULT_TIMEOUT_MS`], two
//! seconds unless [`TIMEOUT_ENV`] says otherwise). On Linux a feature report is
//! an `ioctl(HIDIOCSFEATURE/HIDIOCGFEATURE)` that parks inside the kernel when
//! the control endpoint stops answering; without a deadline the call never
//! returns and every caller above it hangs forever. hidapi exposes no timeout
//! for feature reports and `set_blocking_mode` does not affect the ioctl, so the
//! deadline is enforced by the thread boundary rather than by the driver.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub mod discovery;

pub use discovery::Interface;

/// Report payload size on the wire, report ID excluded.
pub const REPORT_LEN: usize = 64;
/// Vendor collection the configurator binds to.
pub const VENDOR_USAGE_PAGE: u16 = 0xFFFF;
pub const VENDOR_USAGE: u16 = 2;

/// Ceiling for one control transfer, in milliseconds, when nothing else says
/// otherwise. Two seconds is far above the ~20 ms a healthy board needs and far
/// below "the GUI looks frozen"; a wedged board is reported as
/// [`Error::Timeout`] instead of hanging the caller.
pub const DEFAULT_TIMEOUT_MS: u64 = 2_000;

/// Optional environment override for [`DEFAULT_TIMEOUT_MS`], in milliseconds.
/// Read once per [`Transport::open`]; `0` and unparsable values fall back to the
/// default, so there is no way to configure "wait forever" by accident.
pub const TIMEOUT_ENV: &str = "EPOMAKER_HID_TIMEOUT_MS";

/// Receiver opcodes (Bit7 set, answered by the dongle itself).
pub mod receiver {
    /// Link status: `[0]` reply waiting, `[1]` keyboard battery, `[3]` keyboard
    /// online when 0, `[5]` accepts a relay, `[6]` selected target.
    pub const STATUS: u8 = 0xF7;
    /// Select a relay target: payload `[10]` keyboard, `5` mouse, `13` both.
    pub const SELECT: u8 = 0xF6;
    /// Release the relayed reply so it can be read.
    pub const RELEASE: u8 = 0xFC;
}

/// Keyboard opcodes shared by both ROYUAN command families.
pub mod op {
    /// Opens a vendor session; the Windows app sends it before the first
    /// command of a batch (`COMMUNICATION_START` in the hub bundle vocabulary).
    pub const COMMUNICATION_START: u8 = 0x01;
    /// Closes the vendor session (`COMMUNICATION_END` in the same vocabulary).
    pub const COMMUNICATION_END: u8 = 0x02;
    pub const IDENTIFY: u8 = 0x8F;
    pub const REVISION: u8 = 0x80;
    pub const LEDPARAM_GET: u8 = 0x87;
    pub const LEDPARAM_SET: u8 = 0x07;
    pub const SLEDPARAM_GET: u8 = 0x88;
    pub const PROFILE_GET: u8 = 0x85;
    pub const DEBOUNCE_GET: u8 = 0x91;
    pub const SLEEP_GET: u8 = 0x92;
    pub const BATTERY: u8 = 0x91;
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("hid error: {0}")]
    Hid(#[from] hidapi::HidError),
    #[error("no HID interface matching {vendor_id:04x}:{product_id:04x} usage page {usage_page:04x}/{usage}")]
    NotFound {
        vendor_id: u16,
        product_id: u16,
        usage_page: u16,
        usage: u16,
    },
    #[error("short feature report: expected {REPORT_LEN} bytes, got {0}")]
    ShortReport(usize),
    #[error("device did not answer opcode {opcode:#04x}")]
    NoReply { opcode: u8 },
    #[error("relay refused the command (receiver never accepted it)")]
    RelayRefused,
    /// The transfer did not finish inside the transport's deadline.
    ///
    /// `op` names the transport operation (`send`, `recv`, `exchange_raw`, …).
    /// No buffer is returned: the caller sees a clean failure, never a partial
    /// report. `elapsed_ms` is `0` when the transport was already known to be
    /// wedged and no new I/O was attempted.
    #[error("HID {op} timed out after {elapsed_ms} ms (device stopped answering)")]
    Timeout { op: &'static str, elapsed_ms: u64 },
}

/// One blocking feature-report channel: the seam between [`Transport`] and the
/// driver.
///
/// Implemented for `hidapi::HidDevice`; a test or simulator can implement it to
/// stand in for a board that answers, answers short, or never answers at all.
pub trait FeatureLink: Send + 'static {
    /// Send one feature report whose byte 0 is the report ID.
    fn send_feature_report(&mut self, buf: &[u8]) -> Result<(), hidapi::HidError>;
    /// Read one feature report into `buf`, returning bytes filled (report ID
    /// included), exactly like `hidapi::HidDevice::get_feature_report`.
    fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize, hidapi::HidError>;
}

impl FeatureLink for hidapi::HidDevice {
    fn send_feature_report(&mut self, buf: &[u8]) -> Result<(), hidapi::HidError> {
        hidapi::HidDevice::send_feature_report(self, buf)
    }

    fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize, hidapi::HidError> {
        hidapi::HidDevice::get_feature_report(self, buf)
    }
}

/// One blocking call handed to the transport's I/O thread.
enum Request {
    Send {
        buf: [u8; REPORT_LEN + 1],
        reply: Sender<Result<(), hidapi::HidError>>,
    },
    Get {
        reply: Sender<Result<(usize, [u8; REPORT_LEN + 1]), hidapi::HidError>>,
    },
    /// Drop the device and leave the thread. Queued, never forced: a thread
    /// parked inside an ioctl cannot be cancelled from Rust, so this is only
    /// observed once that call returns.
    Close,
}

/// Body of the I/O thread: pull one request, make the blocking call, hand the
/// result back. A caller that gave up drops its receiver; the send fails and is
/// ignored.
fn run_io(mut link: Box<dyn FeatureLink>, requests: Receiver<Request>) {
    while let Ok(request) = requests.recv() {
        match request {
            Request::Send { buf, reply } => {
                let _ = reply.send(link.send_feature_report(&buf));
            }
            Request::Get { reply } => {
                let mut buf = [0u8; REPORT_LEN + 1];
                let result = link.get_feature_report(&mut buf).map(|n| (n, buf));
                let _ = reply.send(result);
            }
            Request::Close => break,
        }
    }
}

/// A live feature-report channel to one HID collection.
pub struct Transport {
    io: IoThread,
    report_id: u8,
    timeout: Duration,
}

impl Transport {
    /// Open the vendor collection of a device. `usage_page`/`usage` default to
    /// the configurator's own filter (`0xFFFF`/`2`).
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, Error> {
        Self::open_collection(vendor_id, product_id, VENDOR_USAGE_PAGE, VENDOR_USAGE)
    }

    pub fn open_collection(
        vendor_id: u16,
        product_id: u16,
        usage_page: u16,
        usage: u16,
    ) -> Result<Self, Error> {
        Self::open_collection_with_timeout(
            vendor_id,
            product_id,
            usage_page,
            usage,
            timeout_from_env(),
        )
    }

    /// Same as [`Transport::open_collection`] with an explicit deadline.
    pub fn open_collection_with_timeout(
        vendor_id: u16,
        product_id: u16,
        usage_page: u16,
        usage: u16,
        timeout: Duration,
    ) -> Result<Self, Error> {
        let api = hidapi::HidApi::new()?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == vendor_id
                    && d.product_id() == product_id
                    && d.usage_page() == usage_page
                    && d.usage() == usage
            })
            .ok_or(Error::NotFound {
                vendor_id,
                product_id,
                usage_page,
                usage,
            })?;
        let device = info.open_device(&api)?;
        Ok(Self::with_timed_link(Box::new(device), timeout))
    }

    /// Wrap any [`FeatureLink`] behind the timed I/O thread. Used by tests and
    /// simulators; a real board goes through [`Transport::open`].
    pub fn with_link(link: Box<dyn FeatureLink>, timeout: Duration) -> Self {
        Self::with_timed_link(link, timeout)
    }

    fn with_timed_link(link: Box<dyn FeatureLink>, timeout: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        // One thread per transport, never one per call. If the board wedges, the
        // thread stays parked in the ioctl and is reclaimed when the kernel
        // finally returns it; the caller is already free.
        let _ = std::thread::Builder::new()
            .name("epomaker-hid-io".to_string())
            .spawn(move || run_io(link, rx));
        Self {
            io: IoThread {
                tx,
                stuck: Arc::new(AtomicBool::new(false)),
            },
            report_id: 0,
            timeout: normalize_timeout(timeout),
        }
    }

    pub fn set_report_id(&mut self, report_id: u8) {
        self.report_id = report_id;
    }

    /// Deadline applied to each individual control transfer.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Change the deadline without reopening the device.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = normalize_timeout(timeout);
    }

    /// Builder form of [`Transport::set_timeout`].
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = normalize_timeout(timeout);
        self
    }

    /// True once a transfer blew its deadline. Every later operation then fails
    /// immediately with [`Error::Timeout`] instead of queueing behind a call the
    /// kernel never returns: the device has to be reopened to be spoken to
    /// again, which is also the only way to know the report state is clean.
    pub fn is_unresponsive(&self) -> bool {
        self.io.stuck.load(Ordering::SeqCst)
    }

    /// Send one 64-byte payload as a feature report. The buffer handed to
    /// hidapi carries the report ID in byte 0, which is why it is 65 bytes.
    pub fn send(&self, payload: &[u8; REPORT_LEN]) -> Result<(), Error> {
        self.send_as("send", payload)
    }

    /// Read one 64-byte feature report, dropping the report ID byte.
    pub fn recv(&self) -> Result<[u8; REPORT_LEN], Error> {
        self.recv_as("recv")
    }

    fn send_as(&self, op: &'static str, payload: &[u8; REPORT_LEN]) -> Result<(), Error> {
        let mut buf = [0u8; REPORT_LEN + 1];
        buf[0] = self.report_id;
        buf[1..].copy_from_slice(payload);
        let (tx, rx) = mpsc::channel();
        self.wait_for(op, Request::Send { buf, reply: tx }, rx)
    }

    fn recv_as(&self, op: &'static str) -> Result<[u8; REPORT_LEN], Error> {
        let (tx, rx) = mpsc::channel();
        let (n, buf) = self.wait_for(op, Request::Get { reply: tx }, rx)?;
        if n < REPORT_LEN {
            return Err(Error::ShortReport(n));
        }
        let mut out = [0u8; REPORT_LEN];
        out.copy_from_slice(&buf[1..REPORT_LEN + 1]);
        Ok(out)
    }

    /// Hand `request` to the I/O thread and wait at most `self.timeout` for the
    /// reply. A timeout poisons the transport and returns `Error::Timeout`; no
    /// partially filled buffer ever reaches the caller.
    fn wait_for<T>(
        &self,
        op: &'static str,
        request: Request,
        reply: Receiver<Result<T, hidapi::HidError>>,
    ) -> Result<T, Error> {
        if self.io.stuck.load(Ordering::SeqCst) {
            return Err(Error::Timeout { op, elapsed_ms: 0 });
        }
        let started = Instant::now();
        if self.io.tx.send(request).is_err() {
            return Err(worker_gone());
        }
        match reply.recv_timeout(self.timeout) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(hid)) => Err(Error::Hid(hid)),
            Err(RecvTimeoutError::Timeout) => {
                self.io.stuck.store(true, Ordering::SeqCst);
                Err(Error::Timeout {
                    op,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                })
            }
            Err(RecvTimeoutError::Disconnected) => Err(worker_gone()),
        }
    }

    /// Send a command and, when `read` is set, return the reply after `settle`.
    pub fn command(
        &self,
        packet: [u8; REPORT_LEN],
        read: bool,
        settle_ms: u64,
    ) -> Result<Option<[u8; REPORT_LEN]>, Error> {
        self.send(&packet)?;
        if !read {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(settle_ms));
        Ok(Some(self.recv()?))
    }

    /// Send a command and return whatever reply comes back, without demanding
    /// that the opcode be echoed. Receiver opcodes answer this way.
    ///
    /// Both halves are bounded: a board that stops answering returns
    /// [`Error::Timeout`] (named `exchange_raw`) instead of blocking the caller
    /// and the GUI job above it.
    pub fn exchange_raw(
        &self,
        packet: [u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], Error> {
        self.send_as("exchange_raw", &packet)?;
        std::thread::sleep(Duration::from_millis(settle_ms));
        self.recv_as("exchange_raw")
    }

    /// `GET` convenience: send the opcode and require the opcode echoed back.
    ///
    /// A feature-report read after a write the device ignored hands back the
    /// frame we just sent, so an identical frame is treated as no answer —
    /// otherwise every unsupported GET looks like a successful read.
    pub fn get(&self, opcode: u8, payload: &[u8]) -> Result<[u8; REPORT_LEN], Error> {
        let request = packet(opcode, payload);
        let reply = self
            .command(request, true, 20)?
            .ok_or(Error::NoReply { opcode })?;
        if reply[0] != opcode || is_echo(&reply, &request) {
            return Err(Error::NoReply { opcode });
        }
        Ok(reply)
    }

    /// `GET` that only rejects the echo.
    ///
    /// Some boards (EPOMAKER HE65 V2, measured on hardware) answer a GET with a
    /// frame whose first byte is *not* the opcode — `0x8F` comes back starting
    /// `0x59`. Requiring the echo there loses a real answer, so this variant
    /// accepts any reply that is not byte-for-byte our own frame. The caller
    /// decides what the fields mean.
    pub fn get_any(
        &self,
        opcode: u8,
        payload: &[u8],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], Error> {
        let request = packet(opcode, payload);
        let reply = self
            .command(request, true, settle_ms)?
            .ok_or(Error::NoReply { opcode })?;
        if is_echo(&reply, &request) {
            return Err(Error::NoReply { opcode });
        }
        Ok(reply)
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        // Queued, not joined: joining would reintroduce the very hang this
        // module exists to remove. The I/O thread exits on its own if it is not
        // parked in a driver call.
        let _ = self.io.tx.send(Request::Close);
    }
}

/// The transport's link to its I/O thread.
struct IoThread {
    tx: Sender<Request>,
    stuck: Arc<AtomicBool>,
}

/// hidapi has no timeout for feature reports; the only handle we get on a wedged
/// worker is a closed channel. Report that as a HID error rather than inventing
/// a new failure mode for a case the caller cannot act on.
fn worker_gone() -> Error {
    Error::Hid(hidapi::HidError::HidApiError {
        message: "HID I/O thread exited".to_string(),
    })
}

/// Zero would mean "give up before trying", which is never what a caller wants;
/// treat it (and anything absurd) as the default.
fn normalize_timeout(timeout: Duration) -> Duration {
    if timeout.is_zero() {
        Duration::from_millis(DEFAULT_TIMEOUT_MS)
    } else {
        timeout
    }
}

fn timeout_from_env() -> Duration {
    std::env::var(TIMEOUT_ENV)
        .ok()
        .as_deref()
        .and_then(parse_timeout_ms)
        .unwrap_or(Duration::from_millis(DEFAULT_TIMEOUT_MS))
}

/// `0`, blanks and garbage all fall back to `None` so the default wins.
fn parse_timeout_ms(raw: &str) -> Option<Duration> {
    let ms: u64 = raw.trim().parse().ok()?;
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// True when `reply` is byte-for-byte the frame we just sent.
///
/// A feature-report read on hidraw hands back the last written buffer when the
/// device did not refresh it, so an identical frame is not an answer.
pub fn is_echo(reply: &[u8; REPORT_LEN], request: &[u8; REPORT_LEN]) -> bool {
    reply == request
}

/// Build a packet with the Bit7 checksum, padding the payload with zeros.
pub fn packet(opcode: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
    let mut p = [0u8; REPORT_LEN];
    p[0] = opcode;
    let n = payload.len().min(REPORT_LEN - 1);
    p[1..1 + n].copy_from_slice(&payload[..n]);
    p[7] = checksum_bit7(&p);
    p
}

/// `0xFF - (sum of bytes 0..=6)`, the app-mode checksum used by most commands.
pub fn checksum_bit7(packet: &[u8; REPORT_LEN]) -> u8 {
    let sum: u8 = packet[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// `0xFF - (sum of bytes 0..=7)`, used by `SET_LEDPARAM` and `SET_SLEDPARAM`.
pub fn checksum_bit8(packet: &[u8; REPORT_LEN]) -> u8 {
    let sum: u8 = packet[..8].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    0xFFu8.wrapping_sub(sum)
}

/// A 2.4 GHz receiver that relays keyboard packets over its own link.
pub struct Relay {
    transport: Transport,
}

impl Relay {
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, Error> {
        Ok(Self {
            transport: Transport::open(vendor_id, product_id)?,
        })
    }

    /// Receiver status frame. Receiver replies do not echo the opcode, so this
    /// must not go through [`Transport::get`].
    pub fn status(&self) -> Result<[u8; REPORT_LEN], Error> {
        self.transport
            .exchange_raw(packet_short(receiver::STATUS, &[]), 20)
    }

    /// Send `packet` to the keyboard behind the receiver and return its reply.
    pub fn exchange(
        &self,
        packet: [u8; REPORT_LEN],
        opcode: u8,
    ) -> Result<[u8; REPORT_LEN], Error> {
        let mut accepted = false;
        for _ in 0..10 {
            let st = self.status()?;
            if st[5] == 1 {
                accepted = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if !accepted {
            return Err(Error::RelayRefused);
        }
        self.transport
            .send(&packet_short(receiver::SELECT, &[10]))?;
        std::thread::sleep(Duration::from_millis(70));
        self.transport.send(&packet)?;
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..10 {
            let st = self.status()?;
            if st[0] == 1 {
                self.transport.send(&packet_short(receiver::RELEASE, &[]))?;
                std::thread::sleep(Duration::from_millis(50));
                let reply = self.transport.recv()?;
                if reply[0] != opcode {
                    return Err(Error::NoReply { opcode });
                }
                return Ok(reply);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(Error::NoReply { opcode })
    }

    /// `GET` through the relay.
    pub fn get(&self, opcode: u8, payload: &[u8]) -> Result<[u8; REPORT_LEN], Error> {
        self.exchange(packet(opcode, payload), opcode)
    }
}

/// Receiver opcodes are not checksummed the same way; they go out bare.
fn packet_short(opcode: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
    let mut p = [0u8; REPORT_LEN];
    p[0] = opcode;
    let n = payload.len().min(REPORT_LEN - 1);
    p[1..1 + n].copy_from_slice(&payload[..n]);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identify_packet_matches_documented_checksum() {
        let p = packet(op::IDENTIFY, &[]);
        assert_eq!(p[0], 0x8F);
        let sum: u8 = p[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(p[7]), 0xFF);
    }

    #[test]
    fn checksum_bit8_covers_eight_bytes() {
        let mut p = packet(op::LEDPARAM_SET, &[1, 3, 4, 0x78, 0xFF, 0xFF, 0xFF]);
        p[8] = checksum_bit8(&p);
        let sum: u8 = p[..8].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(p[8]), 0xFF);
    }

    #[test]
    fn payload_is_padded_and_truncated() {
        assert_eq!(packet(0x10, &[1, 2])[2], 2);
        let big = [0xAAu8; 100];
        assert_eq!(packet(0x10, &big)[REPORT_LEN - 1], 0xAA);
    }

    #[test]
    fn an_identical_frame_is_an_echo_and_anything_else_is_not() {
        let request = packet(op::IDENTIFY, &[]);
        assert!(is_echo(&request, &request));
        // The HE65 V2 answers 0x8F starting 0x59: different frame, not an echo.
        let mut foreign = request;
        foreign[0] = 0x59;
        foreign[1] = 0x0D;
        foreign[7] = 0x00;
        assert!(!is_echo(&foreign, &request));
        // One flipped payload byte is enough to be a real answer.
        let mut moved = request;
        moved[9] = 0x01;
        assert!(!is_echo(&moved, &request));
    }

    #[test]
    fn zero_and_garbage_timeouts_fall_back_to_the_default() {
        assert_eq!(DEFAULT_TIMEOUT_MS, 2_000);
        assert_eq!(parse_timeout_ms("2500"), Some(Duration::from_millis(2_500)));
        assert_eq!(parse_timeout_ms(" 40 "), Some(Duration::from_millis(40)));
        assert_eq!(parse_timeout_ms("0"), None);
        assert_eq!(parse_timeout_ms("-5"), None);
        assert_eq!(parse_timeout_ms("soon"), None);
        assert_eq!(parse_timeout_ms(""), None);
        assert_eq!(
            normalize_timeout(Duration::ZERO),
            Duration::from_millis(2_000)
        );
        assert_eq!(
            normalize_timeout(Duration::from_millis(150)),
            Duration::from_millis(150)
        );
    }
}
