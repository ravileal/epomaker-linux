//! Deadline behaviour of the HID transport, without a board on the desk.
//!
//! The failure being pinned here is the one that froze the GUI: `hidraw`'s
//! feature-report ioctl parks forever when the control endpoint stops
//! answering, hidapi offers no timeout for it, so the job above never ends.
//! These tests drive [`epomaker_hid::Transport`] through its [`FeatureLink`]
//! seam with a board that never answers, a board that answers late, and a board
//! that answers short.

use std::thread;
use std::time::{Duration, Instant};

use epomaker_hid::{packet, Error, FeatureLink, Transport, DEFAULT_TIMEOUT_MS, REPORT_LEN};

/// A board that went deaf after a burst: every call parks inside the "kernel".
struct Deaf;

impl FeatureLink for Deaf {
    fn send_feature_report(&mut self, _buf: &[u8]) -> Result<(), hidapi::HidError> {
        loop {
            thread::sleep(Duration::from_secs(30));
        }
    }

    fn get_feature_report(&mut self, _buf: &mut [u8]) -> Result<usize, hidapi::HidError> {
        loop {
            thread::sleep(Duration::from_secs(30));
        }
    }
}

/// A healthy board: answers every call after `delay`.
struct Answering {
    delay: Duration,
    report: [u8; REPORT_LEN],
    bytes: usize,
}

impl Answering {
    fn new(delay: Duration, report: [u8; REPORT_LEN], bytes: usize) -> Self {
        Self {
            delay,
            report,
            bytes,
        }
    }
}

impl FeatureLink for Answering {
    fn send_feature_report(&mut self, _buf: &[u8]) -> Result<(), hidapi::HidError> {
        thread::sleep(self.delay);
        Ok(())
    }

    fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize, hidapi::HidError> {
        thread::sleep(self.delay);
        buf[0] = 0;
        buf[1..REPORT_LEN + 1].copy_from_slice(&self.report);
        Ok(self.bytes)
    }
}

fn timeout_of(err: Error) -> (&'static str, u64) {
    match err {
        Error::Timeout { op, elapsed_ms } => (op, elapsed_ms),
        other => panic!("expected Error::Timeout, got {other:?}"),
    }
}

#[test]
fn deaf_board_times_out_on_recv_within_the_default_deadline() {
    let transport = Transport::with_link(Box::new(Deaf), Duration::from_millis(DEFAULT_TIMEOUT_MS));

    let started = Instant::now();
    let err = transport.recv().expect_err("a deaf board must not answer");
    let waited = started.elapsed();

    let (op, elapsed_ms) = timeout_of(err);
    assert_eq!(op, "recv");
    assert!(
        waited <= Duration::from_millis(2_500),
        "recv took {waited:?}, the whole point is that it cannot outlive ~2 s"
    );
    assert!(
        (1_900..=2_500).contains(&elapsed_ms),
        "reported elapsed {elapsed_ms} ms is not the real ~2000 ms wait"
    );
    assert!(transport.is_unresponsive());
}

#[test]
fn deaf_board_times_out_on_send_and_exchange_raw() {
    let short = Duration::from_millis(120);

    let sender = Transport::with_link(Box::new(Deaf), short);
    let (op, _) = timeout_of(sender.send(&packet(0x8F, &[])).unwrap_err());
    assert_eq!(op, "send");

    let exchanger = Transport::with_link(Box::new(Deaf), short);
    let (op, _) = timeout_of(exchanger.exchange_raw(packet(0x8F, &[]), 1).unwrap_err());
    assert_eq!(op, "exchange_raw");
}

#[test]
fn a_wedged_transport_fails_fast_instead_of_queueing_again() {
    let transport = Transport::with_link(Box::new(Deaf), Duration::from_millis(150));
    let _ = transport.recv().unwrap_err();

    let started = Instant::now();
    let (op, elapsed_ms) = timeout_of(transport.recv().unwrap_err());
    assert_eq!(op, "recv");
    assert_eq!(elapsed_ms, 0, "no new I/O was attempted");
    assert!(
        started.elapsed() < Duration::from_millis(50),
        "a second call queued behind the stuck worker"
    );
}

#[test]
fn a_board_answering_in_ten_milliseconds_never_times_out() {
    let mut report = packet(0x8F, &[0x59, 0x0D]);
    report[7] = 0x00;
    let transport = Transport::with_link(
        Box::new(Answering::new(
            Duration::from_millis(10),
            report,
            REPORT_LEN + 1,
        )),
        Duration::from_millis(DEFAULT_TIMEOUT_MS),
    );

    let started = Instant::now();
    let reply = transport.recv().expect("10 ms is well inside 2 s");
    assert_eq!(reply, report);
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(!transport.is_unresponsive());

    transport.send(&packet(0x8F, &[])).expect("send answers");
}

#[test]
fn a_short_report_is_still_rejected_as_before() {
    let transport = Transport::with_link(
        Box::new(Answering::new(
            Duration::from_millis(1),
            [0u8; REPORT_LEN],
            8,
        )),
        Duration::from_millis(DEFAULT_TIMEOUT_MS),
    );

    match transport.recv() {
        Err(Error::ShortReport(8)) => {}
        other => panic!("short report must stay a ShortReport error, got {other:?}"),
    }
}

#[cfg(target_os = "linux")]
fn io_threads() -> usize {
    std::fs::read_dir("/proc/self/task")
        .expect("procfs")
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("comm")).ok())
        .filter(|name| name.trim() == "epomaker-hid-io")
        .count()
}

#[cfg(target_os = "linux")]
#[test]
fn exchanges_reuse_one_io_thread_instead_of_spawning_per_call() {
    let before = io_threads();
    let transport = Transport::with_link(
        Box::new(Answering::new(
            Duration::ZERO,
            packet(0x8F, &[]),
            REPORT_LEN + 1,
        )),
        Duration::from_millis(DEFAULT_TIMEOUT_MS),
    );

    for _ in 0..25 {
        transport
            .exchange_raw(packet(0x8F, &[]), 0)
            .expect("answer");
    }

    let after = io_threads();
    assert!(
        after <= before + 6,
        "{after} I/O threads after 25 exchanges (was {before}); a thread per call would show it"
    );
}
