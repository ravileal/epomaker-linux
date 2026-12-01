//! `uhid-sim` — a virtual ROYUAN keyboard behind `/dev/uhid`.
//!
//! The point is to exercise the **real** code path (`hidapi` → `/dev/hidraw` →
//! kernel HID → `uhid` → this crate) without a physical board. Nothing here
//! implements the harness's `Keyboard` trait or its transport: the harness opens
//! a normal hidraw node, and the kernel forwards the 64-byte feature reports to
//! [`firmware::FakeFirmware`], which applies them to an in-memory keymap with
//! `royuan-codec`'s own framing rules.
//!
//! * [`descriptor`] — the report descriptor (vendor collection `0xFFFF/2` with
//!   64-byte feature + output reports, plus a boot keyboard collection).
//! * [`firmware`] — the state machine: identify `0x8F`, keymap pages for yc500
//!   and gen2, single-slot writes, `LEDPARAM`, the Fn layer.
//! * [`uhid`] — the `UHID_*` ABI and the server loop.
//! * [`sysfs`] — how a node is recognised as UHID-backed.
//! * [`log`] — JSON-lines frame log.

pub mod descriptor;
pub mod firmware;
pub mod log;
pub mod sysfs;
pub mod uhid;

pub use firmware::{Behaviour, FakeFirmware};
pub use uhid::{Server, UhidDevice};

/// Version written into the startup log line.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
