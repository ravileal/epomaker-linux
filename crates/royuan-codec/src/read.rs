//! The gen2 **read** surface: request shapes, the two framings, and a probe order.
//!
//! Until now this crate only knew how to *write* gen2 (bulk keymap pages,
//! LEDPARAM, macro, per-key RGB); every `GET_*` was either absent or inherited
//! from the yc500 numbering. The read side needs three things this module
//! supplies:
//!
//! 1. the request bytes the vendor's own JS sends, per command;
//! 2. a second framing (a `0xAA` prefix) that the same vendor uses elsewhere in
//!    the same firmware family, so a probe can try both;
//! 3. an ordered candidate list per command, so a probe stops at the first
//!    answer that is not an echo of its own request.
//!
//! # Measured on the HE65 V2 (3151:5030, gen2)
//!
//! The old blanket statement "answers `0x8F` and echoes everything else" is
//! wrong, and the mistake was ours: a hand-built frame that stops before byte 7
//! carries `0` there, the checksum fails, and the board hands the frame back —
//! exactly the shape of "not understood". With byte 7 = `0xFF - sum(0..=6)` the
//! same board answers `0x8A`, `0x84` and `0x90`:
//!
//! | request (sealed) | reply |
//! |---|---|
//! | `84 01 00 00 00 00 00 7A` | `84 00 … 7A` — current profile in byte 1 |
//! | `90 00 00 FF 00 00 00 70` | the Fn layer page 0 (`00 00 00 00 0A 02 …`) |
//! | `8A 00 FF 00 00 00 00 76` | the keymap page 0 |
//!
//! `0x84` has one trap: byte 1 of the reply is the *current profile*, so for
//! profile 0 the answer is byte-identical to a bare request and any echo test
//! calls it an echo. Send it with a non-zero byte 1 to see the difference.

//!
//! # Where the shapes come from
//!
//! Line numbers are `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`, the
//! beautified `rongyuan-v1` base class (the table the JS report proves the
//! HE65 V2 inherits: `re/analysis/he65v2/js/REPORT.md` §3). The vendor builds a
//! 64-byte `Uint8Array`, writes the opcode at byte 0, a few fields after it, and
//! hands the array to `commonMsg(t, Bit7)`, which pads to 64 and seals the
//! checksum at byte 7. So the "request shape" below is the *pre-seal* array.
//!
//! | command | opcode | vendor request (bytes after the opcode) | source |
//! |---|---|---|---|
//! | `GET_DEVICE_INFO` (`GET_USB_VERSION`) | `0x8F` | — (bare, 1-byte array) | `128-135` |
//! | `GET_PROFILE` | `0x84` | — | `171-176` |
//! | `GET_DEBOUNCE` | `0x86` | — | `181-186` |
//! | `GET_KBOPTION` | `0x89` | — | `1234-1237` |
//! | `GET_KEYMATRIX` | `0x8A` | `[profile, 0xFF, page, son]`, 8 pages | `643-653` |
//! | `GET_SLEEPTIME` | `0x91` | — | `199-202` |
//! | `GET_REPORT` | `0x83` | — | `1410-1413` |
//! | `GET_SKU` | `0xD0` | — (TITANHUB only) | `1446-1451` |
//! | `GET_FEATURE_LIST` | `0xE6` | — (magic `0xAA` at byte 1) | `1517-1531` |
//! | `GET_MULTI_MAGNETISM` | `0xE5` | `[sub, 1, page]` | `831-841` |
//! | `SET_MAGNETISM_REPOR` | `0x1B` | `[0|1]` (write; read by stream) | `1270-1275` |
//! | `SET_MAGNETISM_CAL` | `0x1C` | `[0|1]` (write) | `1276-1281` |
//! | `SET_MAGNETISM_MAXIMUM_CALIBRATION` | `0x1E` | `[0|1]` (write) | `1282-1287` |
//!
//! The three `0x1B/0x1C/0x1E` commands are **writes** in the vendor — they toggle
//! a calibration or a live stream. There is no gen2 `GET_` for them, so the
//! read-side opcodes in this module (`0x9B/0x9C/0x9E`) are **guesses** derived
//! from the family's own `GET = SET | 0x80` rule, and each is marked
//! [`Confidence::Guess`]. That rule is not folklore: it holds for every pair in
//! both tables (`0x04→0x84`, `0x06→0x86`, `0x09→0x89`, `0x0A→0x8A`, `0x50→0xD0`,
//! `0x65→0xE5` …), and for `0x1C`/`0x1E` it lands exactly on the yc500 table's
//! `GET_MAGNETISM_CAL = 0x9C` / `GET_MAGNETISM_CALMAX = 0x9E`
//! (`yc500_a44a7b2b.pretty.js:473-491`), which is why `0x9B` for `0x1B` is the
//! one genuinely unconfirmed member of the trio.
//!
//! # The `0xAA` framing
//!
//! A second transport in the same vendor bundle builds every packet as
//! `[0xAA, cmd, len, addrLo, addrHi, h5, last, 0, payload…]` (`SF`,
//! `re/vendor/bundle.pretty.js:101314-101319`), with the opcode **at byte 1**
//! and no `0xFF - sum` checksum. Two calls use it directly:
//!
//! * the 2.4 GHz colour read, header `[0xAA, 0x37, page, 0]` (`101943-101951`);
//! * the LED pager write, header `[0xAA, 0x42, pageHi, pageLo, totalHi, totalLo]`
//!   (`102337-102343`).
//!
//! [`Framing::Prefixed`] is that layout reduced to its defining property for a
//! GET: one `0xAA` in front, everything else shifted one byte right, no
//! checksum, payload still at byte 8. That is a *derivation*, not a capture —
//! the vendor never sends a prefixed gen2 GET — so every prefixed candidate is
//! tagged [`Shape::Prefixed`] and is only ever second in the probe order.
//!
//! # Reply layouts
//!
//! The vendor is inconsistent about echoing the opcode, and
//! [`ReplyLayout`] admits all three observed conventions:
//!
//! * `Echo` — byte 0 is the opcode, fields start at 1: `0x8F` (`130-132`),
//!   `0x84` (`174-175`), `0x86` (`184-185`), `0x83` (`1413-1415`), `0x91`
//!   (`202-214`, fields at 8..16 — that is offset 1 + 7).
//! * `Bare` — no echo, fields start at 0. `0xE5` is the proved case: the vendor
//!   *detects* an echo by comparing `o[0..4]` with the request (`838`), which
//!   only makes sense if a real answer carries data at byte 0.
//! * `Prefixed` — `0xAA`/`0x55` at byte 0 and the opcode at byte 1.
//!
//! `0x8F` is exactly the opcode the hub exempts from its echo check
//! (`echoExemptOpcodes`, `re/vendor/bundle.pretty.js:69136`), and the measured
//! capture `8f 59 0d 00 00 00 00 09 04` reads as `Echo` with device ID `0x0D59`
//! at bytes 1..4 — see [`DeviceInfo::decode`].
//!
//! # The keymap read is closed: one shape, no session frame
//!
//! `GET_KEYMATRIX` is the command a backup lives or dies on, so its request is
//! pinned harder than the others: the same bytes appear in the app
//! (`1ce4de03.js`, `_getKeyMatrix`, `643-653`) and twice in the hub
//! (`bundle.pretty.js:40406` and `40441-40460`, through a checksum
//! implementation that is `~sum & 0xFF` over bytes 0..7 — `38522-38533`).
//!
//! * **Page 0, profile 0, son 0** is `8a 00 ff 00 00 00 00 76` + 56 zeros:
//!   opcode, profile, the constant `0xFF`, page, son, two zero bytes that the
//!   *write* side uses for `len`/`last` and this side leaves alone, checksum.
//! * **Page `n`** moves byte 3 and byte 7 only; there are exactly 8 pages of 64
//!   bytes (512 = 128 slots × 4), unlike the 10×56 byte *write*.
//! * **No `0xAA`**, no length fields, report id 0. The `0xAA` pager is the
//!   hub's LED/colour transport, never a gen2 `GET_*`; a prefixed matrix frame
//!   is a different family's bytes and wedges a gen2 feature endpoint.
//! * **No open/session frame.** The only frame before a keymap read is the
//!   `0x8F` identify, which this board answers. `0x01` (`SET_RESERT`) exists but
//!   the UI sends it only from "restore defaults"
//!   (`index.e985458e.js:1`, char 1902387) — see [`KeymapReadSequence::session`].
//!
//! Because an echo is a *definitive* "not understood" on this board, the plan
//! no longer offers alternative matrix shapes: after eight vendor-exact pages
//! that all echo, the next thing to send is nothing, not a guess. The derived
//! shapes survive in [`keymatrix_probe_candidates`] for deliberate probing.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, Report, REPORT_LEN};
use crate::opcodes::{Family, Os};

/// First byte of the `0xAA` transport's requests (`SF`: `c[0] = 170`).
pub const PREFIX: u8 = 0xAA;
/// First byte of that transport's replies (`CF`: `e[0] === 85`).
pub const REPLY_PREFIX: u8 = 0x55;
/// Bytes a classic frame may carry between the opcode and the checksum.
pub const MAX_FIELDS: usize = 6;
/// Pages of `GET_KEYMATRIX`: `for (let n = 0; n < 8; n++)` (`643-651`).
pub const MATRIX_PAGES: u8 = 8;
/// Magnetic sub-profiles per layer: the app loops `getKeyConfig(layer, son)`
/// with `const s = this.支持磁轴设置标志 ? 4 : 1` (`index.e985458e.js:1`,
/// char 1879328), so byte 4 of the request is `0..=3` on this board — the hub
/// always sends `0` (`bundle.pretty.js:40406`).
pub const KEYMAP_SON_PROFILES: u8 = 4;
/// Profiles (layers) the HE65 V2 declares: `layer: 4` in its device record
/// (`index.e985458e.js:1`) and `for (let l = 0; l < deviceType.layer; l++)`.
pub const KEYMAP_PROFILE_LAYERS: u8 = 4;
/// Settle before a keymap read: the hub waits `readKeyMappingDelay || 100`
/// (`bundle.pretty.js:24637`, default `100` at `68091`); the app's
/// `commonMsg(frame, Bit7)` waits 10 ms out and 10 ms back
/// (`index.e985458e.js:1`, char 1713197). 100 ms is the safe end.
pub const KEYMAP_SETTLE_MS: u64 = 100;
/// Retries the hub allows when a `0x8A` answer comes back as the request
/// (`echoRetries: s ? 0 : 3`, `bundle.pretty.js:69322`): `138` is *not* in
/// `echoExemptOpcodes`, unlike `0x8F`/`0x87`/`0x8B`. An echo after these is
/// read as "this model does not know the command", not as a transport fault.
pub const KEYMAP_ECHO_RETRIES: u8 = 3;
/// Bytes per matrix page: the vendor concatenates whole 64-byte replies
/// (`650`), and `matrixToConfigValues` demands exactly `defaultMatrix.length`
/// bytes — 8 × 64 = 512 = 128 slots × 4 (`547-549`).
pub const MATRIX_PAGE_BYTES: usize = REPORT_LEN;
/// Whole key matrix: 128 keys × 4 bytes.
pub const MATRIX_BYTES: usize = MATRIX_PAGE_BYTES * MATRIX_PAGES as usize;

// ---------------------------------------------------------------------------
// Framing
// ---------------------------------------------------------------------------

/// How a request puts its opcode on the wire.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Framing {
    /// `[op, fields…, ck, 0…]`, checksum `0xFF - sum(0..=6)` at byte 7 — the
    /// vendor's `commonMsg(t, Bit7)` path, and this crate's existing default.
    Classic,
    /// `[0xAA, op, fields…, 0…]`, no checksum — the `SF` header
    /// (`bundle.pretty.js:101317`) with the opcode shifted to byte 1.
    Prefixed,
}

impl Framing {
    /// The byte inserted in front, if any.
    pub fn prefix(self) -> Option<u8> {
        match self {
            Framing::Classic => None,
            Framing::Prefixed => Some(PREFIX),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Framing::Classic => "classic",
            Framing::Prefixed => "prefixed",
        }
    }
}

/// Build one request report: opcode plus at most [`MAX_FIELDS`] field bytes.
///
/// `Classic` seals byte 7; `Prefixed` leaves it zero, because the `0xAA`
/// transport carries no checksum (`SF` sets bytes 2..7 from length/address and
/// never sums).
pub fn build(op: u8, fields: &[u8], framing: Framing) -> Result<Report, Error> {
    if fields.len() > MAX_FIELDS {
        return Err(Error::Payload(fields.len()));
    }
    match framing {
        Framing::Classic => Ok(crate::frame::seal(
            frame_with(op, fields),
            crate::frame::ChecksumSlot::Byte7,
        )),
        Framing::Prefixed => {
            let mut report = frame_with(PREFIX, &[]);
            report[1] = op;
            report[2..2 + fields.len()].copy_from_slice(fields);
            Ok(report)
        }
    }
}

/// Which of the three observed reply conventions a frame uses.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyLayout {
    /// No echo: byte 0 is already data (`0xE5`).
    Bare,
    /// Byte 0 is the opcode, fields start at 1 (`0x8F`, `0x84`, `0x83` …).
    Echo,
    /// Byte 0 is `0xAA` or `0x55`, the opcode is at byte 1, fields start at 2.
    Prefixed,
}

impl ReplyLayout {
    /// Index of the first field byte.
    pub fn base(self) -> usize {
        match self {
            ReplyLayout::Bare => 0,
            ReplyLayout::Echo => 1,
            ReplyLayout::Prefixed => 2,
        }
    }
}

/// Classify a reply, accepting either framing and the bare form.
///
/// Lenient on purpose: a reply whose first byte matches neither the opcode nor a
/// prefix is read as [`ReplyLayout::Bare`], which is what `0xE5` needs. Use
/// [`classify_echo`] for the commands the vendor proves do echo.
pub fn classify(reply: &[u8], op: u8) -> Result<(ReplyLayout, usize), Error> {
    if reply.len() < 2 {
        return Err(Error::ReportLength(reply.len()));
    }
    let layout = if reply[0] == PREFIX || reply[0] == REPLY_PREFIX {
        if reply[1] != op {
            return Err(Error::Opcode {
                got: reply[1],
                expected: op,
            });
        }
        ReplyLayout::Prefixed
    } else if reply[0] == op {
        ReplyLayout::Echo
    } else {
        ReplyLayout::Bare
    };
    Ok((layout, layout.base()))
}

/// Classify a reply that must echo its opcode; a bare frame is an error.
pub fn classify_echo(reply: &[u8], op: u8) -> Result<(ReplyLayout, usize), Error> {
    let (layout, base) = classify(reply, op)?;
    if layout == ReplyLayout::Bare {
        return Err(Error::Opcode {
            got: reply[0],
            expected: op,
        });
    }
    Ok((layout, base))
}

/// True when `reply` is byte-for-byte the request we just sent — the HE65 V2's
/// answer to every unhandled opcode, and the signal a probe must not count as
/// data.
pub fn is_echo(frame: &Report, reply: &[u8]) -> bool {
    let n = reply.len().min(REPORT_LEN);
    frame[..n] == reply[..n]
}

/// Read `n` bytes at `at`, refusing to read past the end.
fn at(reply: &[u8], at: usize, n: usize) -> Result<&[u8], Error> {
    if at + n > reply.len() {
        return Err(Error::ReportLength(reply.len()));
    }
    Ok(&reply[at..at + n])
}

/// Public face of [`at`] for the sibling modules that decode replies
/// (`config`, `macro_blob`, `fn_layer`); same bounds check, no duplication.
pub(crate) fn field(reply: &[u8], offset: usize, n: usize) -> Result<&[u8], Error> {
    at(reply, offset, n)
}

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

/// Every gen2 read this module can build.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadCommand {
    /// `0x8F`, `GET_DEVICE_INFO` / `GET_USB_VERSION`.
    DeviceInfo,
    /// `0x84`, current profile.
    Profile,
    /// `0x86`, debounce.
    Debounce,
    /// `0x89`, the option record (OS, Fn index, anti-mistouch, RT stability).
    KbOption,
    /// `0x8A`, the key matrix, 8 pages of 64 bytes.
    KeyMatrix,
    /// `0x91`, the four sleep timers.
    SleepTime,
    /// `0x83`, report rate.
    ReportRate,
    /// `0xD0`, SKU (the vendor gates it to TITANHUB boards).
    Sku,
    /// `0xE6`, feature bitfield; byte 1 must be `0xAA` or the board has none.
    FeatureList,
    /// `0xE5`, the magnetic block, read by sub-index and page.
    MultiMagnetism,
    /// `0x9C` (guess) — minimum-travel calibration on/off, `0x1C` on the write side.
    MagnetismCal,
    /// `0x9E` (guess) — maximum-travel calibration on/off, `0x1E` on the write side.
    MagnetismCalMax,
    /// `0x9B` (guess) — live travel stream state, `0x1B` on the write side.
    MagnetismReport,
}

impl ReadCommand {
    /// The opcode this module puts in the frame (for the magnetic trio, the
    /// guessed read opcode, not the vendor's write opcode).
    pub fn opcode(self) -> u8 {
        match self {
            ReadCommand::DeviceInfo => 0x8F,
            ReadCommand::Profile => 0x84,
            ReadCommand::Debounce => 0x86,
            ReadCommand::KbOption => 0x89,
            ReadCommand::KeyMatrix => 0x8A,
            ReadCommand::SleepTime => 0x91,
            ReadCommand::ReportRate => 0x83,
            ReadCommand::Sku => 0xD0,
            ReadCommand::FeatureList => 0xE6,
            ReadCommand::MultiMagnetism => 0xE5,
            ReadCommand::MagnetismCal => 0x9C,
            ReadCommand::MagnetismCalMax => 0x9E,
            ReadCommand::MagnetismReport => 0x9B,
        }
    }

    /// The vendor's own write opcode, for the three magnetic commands whose
    /// read opcode is a guess.
    pub fn vendor_write_opcode(self) -> Option<u8> {
        match self {
            ReadCommand::MagnetismCal => Some(0x1C),
            ReadCommand::MagnetismCalMax => Some(0x1E),
            ReadCommand::MagnetismReport => Some(0x1B),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ReadCommand::DeviceInfo => "GET_DEVICE_INFO",
            ReadCommand::Profile => "GET_PROFILE",
            ReadCommand::Debounce => "GET_DEBOUNCE",
            ReadCommand::KbOption => "GET_KBOPTION",
            ReadCommand::KeyMatrix => "GET_KEYMATRIX",
            ReadCommand::SleepTime => "GET_SLEEPTIME",
            ReadCommand::ReportRate => "GET_REPORT",
            ReadCommand::Sku => "GET_SKU",
            ReadCommand::FeatureList => "GET_FEATURE_LIST",
            ReadCommand::MultiMagnetism => "GET_MULTI_MAGNETISM",
            ReadCommand::MagnetismCal => "GET_MAGNETISM_CAL*",
            ReadCommand::MagnetismCalMax => "GET_MAGNETISM_CALMAX*",
            ReadCommand::MagnetismReport => "GET_MAGNETISM_REPORT*",
        }
    }

    /// Every command, in probe order: identity first (it is the only opcode the
    /// HE65 V2 is known to answer), then the cheap scalars, then the paged
    /// matrix, then the magnetic block.
    pub fn all() -> [ReadCommand; 13] {
        [
            ReadCommand::DeviceInfo,
            ReadCommand::Profile,
            ReadCommand::Debounce,
            ReadCommand::KbOption,
            ReadCommand::SleepTime,
            ReadCommand::ReportRate,
            ReadCommand::Sku,
            ReadCommand::FeatureList,
            ReadCommand::KeyMatrix,
            ReadCommand::MultiMagnetism,
            ReadCommand::MagnetismCal,
            ReadCommand::MagnetismCalMax,
            ReadCommand::MagnetismReport,
        ]
    }
}

/// How much the vendor backs a shape.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    /// The bytes are the vendor's own request, cited line by line.
    Vendor,
    /// Derived, never sent by the vendor: documented as a guess in
    /// [`crate::read`]'s module docs.
    Guess,
}

/// Whether a frame is the vendor shape or the write-header mirror.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    /// Built from the vendor's own `GET_*` body.
    Vendor,
    /// Built from the gen2 **write** header `[op, profile, 0xFF, page, len,
    /// last, os]` with the write-only fields zeroed — hypothesis (1) of the
    /// HE65 V2 session: the read side may want the same envelope.
    Mirror,
    /// The `0xAA` form of another shape.
    Prefixed,
}

/// One request frame plus the provenance a probe report should print.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub framing: Framing,
    pub shape: Shape,
    pub confidence: Confidence,
    /// Page index for the paged commands, `None` for single-frame reads.
    pub page: Option<u8>,
    pub frame: Report,
}

/// One way to ask one command: all of its frames (1, or 8 matrix pages).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub framing: Framing,
    pub shape: Shape,
    pub confidence: Confidence,
    pub frames: Vec<Report>,
    pub pages: Vec<Option<u8>>,
}

impl Variant {
    fn single(c: Candidate) -> Self {
        Self {
            framing: c.framing,
            shape: c.shape,
            confidence: c.confidence,
            frames: vec![c.frame],
            pages: vec![c.page],
        }
    }

    /// Print a one-line provenance tag.
    pub fn label(&self) -> String {
        format!(
            "{}/{}/{:?}",
            self.framing.name(),
            match self.shape {
                Shape::Vendor => "vendor",
                Shape::Mirror => "mirror",
                Shape::Prefixed => "prefixed",
            },
            self.confidence
        )
    }
}

/// One command and the ordered ways to ask it, most likely first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadStep {
    pub command: ReadCommand,
    pub variants: Vec<Variant>,
}

/// What a matrix read must be parameterised with.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// Profile / layer index, byte 1 of the `0x8A` request (`645`). The HE65 V2
    /// declares `layer: 4`, so `0..KEYMAP_PROFILE_LAYERS`.
    pub profile: u8,
    /// Byte 4 of the `0x8A` request — the app's *second* argument to
    /// `getKeyConfig(t, e)` (`645`: `i[4] = e ?? 0`) and the only other byte
    /// that varies between two matrices of the same page.
    ///
    /// The app walks it `0..4` on a magnetic board
    /// (`const s = this.支持磁轴设置标志 ? 4 : 1`, `index.e985458e.js:1`, char
    /// 1879328); the hub never sends anything but `0`
    /// (`bundle.pretty.js:40406`). It is **not** an OS selector and **not** a
    /// length: bytes 5 and 6 are the ones the *write* uses for `len`/`last`, and
    /// the read leaves both zero.
    ///
    /// Field kept under its historical name for API compatibility; prefer
    /// [`Target::for_son_profile`] and [`Target::son_profile`].
    pub selector: u8,
}

impl Target {
    pub fn new(profile: u8, selector: u8) -> Self {
        Self { profile, selector }
    }

    /// A matrix request for one `(layer, son)` pair, the way the app asks.
    pub fn for_son_profile(profile: u8, son_profile: u8) -> Self {
        Self {
            profile,
            selector: son_profile,
        }
    }

    /// Byte 4 under the name the vendor's second argument deserves.
    pub fn son_profile(self) -> u8 {
        self.selector
    }
}

/// Fields of the gen2 write header with the write-only bytes zeroed:
/// `[profile, 0xFF, page, len, last, os]` → `[profile, 0xFF, 0, 0, 0, 0]`
/// (`keymap.rs` and `bundle.pretty.js:38821-38823` for the header itself).
fn mirror_fields(profile: u8) -> [u8; 6] {
    [profile, 0xFF, 0, 0, 0, 0]
}

/// The vendor's `GET_KEYMATRIX` fields: `[profile, 0xFF, page, son]`
/// (`645`: `i[1] = t, i[2] = 255, i[4] = e ?? 0`; `648`: `i[3] = n`).
fn matrix_fields(target: Target, page: u8) -> [u8; 4] {
    [target.profile, 0xFF, page, target.selector]
}

/// `GET_MULTI_MAGNETISM` fields: `[sub, 1, page]` (`833`: `n[1] = t, n[2] = 1`,
/// `836`: `n[3] = a`).
fn magnetism_fields(sub: u8, page: u8) -> [u8; 3] {
    [sub, 1, page]
}

// ---------------------------------------------------------------------------
// Per-command encoders
// ---------------------------------------------------------------------------

/// `GET_DEVICE_INFO` (`0x8F`), bare request. The reply is measured: see
/// [`DeviceInfo`].
pub fn encode_device_info(framing: Framing) -> Result<Report, Error> {
    build(0x8F, &[], framing)
}

/// `GET_PROFILE` (`0x84`), bare (`171-176`).
pub fn encode_profile(framing: Framing) -> Result<Report, Error> {
    build(0x84, &[], framing)
}

/// `GET_DEBOUNCE` (`0x86`), bare (`181-186`).
pub fn encode_debounce(framing: Framing) -> Result<Report, Error> {
    build(0x86, &[], framing)
}

/// `GET_KBOPTION` (`0x89`), bare (`1234-1237`).
pub fn encode_kboption(framing: Framing) -> Result<Report, Error> {
    build(0x89, &[], framing)
}

/// `GET_SLEEPTIME` (`0x91`), bare (`199-202`).
pub fn encode_sleeptime(framing: Framing) -> Result<Report, Error> {
    build(0x91, &[], framing)
}

/// `GET_REPORT` (`0x83`), bare (`1410-1413`).
pub fn encode_report_rate(framing: Framing) -> Result<Report, Error> {
    build(0x83, &[], framing)
}

/// `GET_SKU` (`0xD0`), bare (`1446-1451`). The vendor returns early unless the
/// board's company is `TITANHUB`; a HE65 V2 will most likely ignore it.
pub fn encode_sku(framing: Framing) -> Result<Report, Error> {
    build(0xD0, &[], framing)
}

/// `GET_FEATURE_LIST` (`0xE6`), bare (`1517-1531`).
pub fn encode_feature_list(framing: Framing) -> Result<Report, Error> {
    build(0xE6, &[], framing)
}

/// `GET_KEYMATRIX` (`0x8A`) for one page (`643-653`).
///
/// This is the raw shape the app and the hub both build. Prefer
/// [`keymap_page_frame`], which is this with `Framing::Classic` fixed and the
/// reason written down.
pub fn encode_keymatrix(target: Target, page: u8, framing: Framing) -> Result<Report, Error> {
    if page >= MATRIX_PAGES {
        return Err(Error::Range {
            what: "matrix page",
            value: page as u16,
            max: (MATRIX_PAGES - 1) as u16,
        });
    }
    build(0x8A, &matrix_fields(target, page), framing)
}

/// **The** vendor-exact keymap request for one page.
///
/// `8a <profile> ff <page> <son> 00 00 <ck>` + 56 zeros, report id 0, no
/// `0xAA`, no length fields. Page 0 of profile 0 / son 0 is
/// `8a 00 ff 00 00 00 00 76`; page `n` moves byte 3 and byte 7
/// (`0x76 - n` while the sum stays under 256) — `643-653`, confirmed by
/// `bundle.pretty.js:40406` and `40441-40460`.
pub fn keymap_page_frame(target: Target, page: u8) -> Result<Report, Error> {
    encode_keymatrix(target, page, Framing::Classic)
}

/// All [`MATRIX_PAGES`] vendor-exact requests for one matrix, in page order.
pub fn keymap_read_frames(target: Target) -> Result<[Report; MATRIX_PAGES as usize], Error> {
    let mut frames = [[0u8; REPORT_LEN]; MATRIX_PAGES as usize];
    for (page, slot) in frames.iter_mut().enumerate() {
        *slot = keymap_page_frame(target, page as u8)?;
    }
    Ok(frames)
}

/// One whole keymap read, as the app performs it: the bytes, the pause before
/// the first page, the retry budget, and the (absent) session step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapReadSequence {
    /// The layer (`0..KEYMAP_PROFILE_LAYERS`), byte 1 of every frame.
    pub profile: u8,
    /// The magnetic sub-profile (`0..KEYMAP_SON_PROFILES`), byte 4.
    pub son_profile: u8,
    /// Eight frames, page 0 first.
    pub frames: [Report; MATRIX_PAGES as usize],
    /// Pause before the first frame — [`KEYMAP_SETTLE_MS`].
    pub settle_ms: u64,
    /// Re-reads allowed when a page comes back as the request itself.
    pub echo_retries: u8,
    /// Frames that must be sent *before* the first page to open a session.
    ///
    /// Always `None` for this family: the vendor's only pre-read frame is the
    /// `0x8F` identify (which a live board answers, so it is not part of a
    /// keymap read), and the only 64-byte "reset" frame, `0x01`
    /// (`SET_RESERT`, `121-126`), is sent from the UI's restore-defaults action
    /// only. A caller that adds an invented handshake here is the exact mistake
    /// that deafened this board; the field exists so that "nothing" is explicit
    /// rather than forgotten.
    pub session: Option<Report>,
}

/// Build the read the app performs for one `(layer, son)` pair.
pub fn keymap_read_sequence(target: Target) -> Result<KeymapReadSequence, Error> {
    Ok(KeymapReadSequence {
        profile: target.profile,
        son_profile: target.son_profile(),
        frames: keymap_read_frames(target)?,
        settle_ms: KEYMAP_SETTLE_MS,
        echo_retries: KEYMAP_ECHO_RETRIES,
        session: None,
    })
}

/// `GET_MULTI_MAGNETISM` (`0xE5`) for one sub-index and page (`831-841`).
pub fn encode_multi_magnetism(sub: u8, page: u8, framing: Framing) -> Result<Report, Error> {
    build(0xE5, &magnetism_fields(sub, page), framing)
}

/// The magnetic trio's read request.
///
/// `0x9C`, `0x9E`, `0x9B` are **guesses**: the vendor only writes these
/// registers (`0x1C`, `0x1E`, `0x1B`, `1276-1287`, `1270-1275`). The guess is
/// the family's `GET = SET | 0x80` rule, which the yc500 table confirms for
/// `0x1C` and `0x1E` (`yc500_a44a7b2b.pretty.js:473-491`) but never exercises
/// for `0x1B`. `sub` is the quarter index the yc500 getter pages over
/// (`480-484`: `i[1] = r`, four pages of 32 `u16`).
pub fn encode_magnetism_read(
    command: ReadCommand,
    sub: u8,
    framing: Framing,
) -> Result<Report, Error> {
    match command {
        ReadCommand::MagnetismCal | ReadCommand::MagnetismCalMax | ReadCommand::MagnetismReport => {
            build(command.opcode(), &[sub], framing)
        }
        _ => Err(Error::Opcode {
            got: command.opcode(),
            expected: 0x9C,
        }),
    }
}

// ---------------------------------------------------------------------------
// The probe plan
// ---------------------------------------------------------------------------

/// Build one candidate, tagging it.
fn cand(
    command: ReadCommand,
    framing: Framing,
    shape: Shape,
    confidence: Confidence,
    page: Option<u8>,
    fields: &[u8],
) -> Result<Candidate, Error> {
    Ok(Candidate {
        framing,
        shape,
        confidence,
        page,
        frame: build(command.opcode(), fields, framing)?,
    })
}

/// Deduplicate candidates that produce the same bytes (the `0x8A` vendor shape
/// and its mirror-envelope form are identical once the page is fixed).
fn dedup(list: Vec<Candidate>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::with_capacity(list.len());
    for c in list {
        if !out.iter().any(|o| o.frame == c.frame) {
            out.push(c);
        }
    }
    out
}

/// Ordered candidates for one command, most likely first.
///
/// The order is the same everywhere, so a probe's log is comparable:
///
/// 1. `classic` + vendor shape — the vendor's own bytes, [`Confidence::Vendor`];
/// 2. `classic` + mirror header — hypothesis (1): the read side wants the write
///    envelope. For `0x8A` and `0xE5` the vendor shape already *is* that
///    envelope, so this candidate collapses into (1) and is deduplicated away;
///    for the magnetic trio the mirror is the vendor's own write frame with a
///    `0` argument, kept last because it can change device state;
/// 3. `prefixed` + vendor shape — hypothesis (2): the `0xAA` transport;
/// 4. `prefixed` + mirror.
pub fn candidates(command: ReadCommand, target: Target) -> Result<Vec<Candidate>, Error> {
    let mut out = Vec::new();
    match command {
        ReadCommand::KeyMatrix => {
            // Pages are a variant's inner loop, not its outer one: all 8 pages
            // of one shape must come from the same framing.
            return Ok(vec![]);
        }
        ReadCommand::MultiMagnetism => {
            for framing in [Framing::Classic, Framing::Prefixed] {
                for (sub, page) in [(7u8, 0u8), (0, 0)] {
                    out.push(Candidate {
                        framing,
                        shape: Shape::Vendor,
                        confidence: if framing == Framing::Classic {
                            Confidence::Vendor
                        } else {
                            Confidence::Guess
                        },
                        page: Some(page),
                        frame: encode_multi_magnetism(sub, page, framing)?,
                    });
                }
            }
        }
        ReadCommand::MagnetismCal | ReadCommand::MagnetismCalMax | ReadCommand::MagnetismReport => {
            let write = command.vendor_write_opcode().expect("magnetic trio");
            out.push(cand(
                command,
                Framing::Classic,
                Shape::Vendor,
                Confidence::Guess,
                Some(0),
                &[0],
            )?);
            out.push(cand(
                command,
                Framing::Prefixed,
                Shape::Prefixed,
                Confidence::Guess,
                Some(0),
                &[0],
            )?);
            // Last: the vendor's write frame with a zero argument, byte-exact
            // from 1270-1287. Only a probe wants this; it may toggle state.
            out.push(Candidate {
                framing: Framing::Classic,
                shape: Shape::Mirror,
                confidence: Confidence::Vendor,
                page: Some(0),
                frame: build(write, &[0], Framing::Classic)?,
            });
        }
        _ => {
            // Explicit order, matching the docs above: the vendor's own bytes
            // first, then the write-envelope mirror, then each again prefixed.
            for (framing, shape) in [
                (Framing::Classic, Shape::Vendor),
                (Framing::Classic, Shape::Mirror),
                (Framing::Prefixed, Shape::Vendor),
                (Framing::Prefixed, Shape::Mirror),
            ] {
                let fields: &[u8] = match shape {
                    Shape::Vendor => &[],
                    _ => &mirror_fields(target.profile),
                };
                let confidence = if shape == Shape::Vendor && framing == Framing::Classic {
                    Confidence::Vendor
                } else {
                    Confidence::Guess
                };
                out.push(cand(command, framing, shape, confidence, None, fields)?);
            }
        }
    }
    Ok(dedup(out))
}

/// All 8 pages of one matrix shape, in page order.
///
/// `Framing::Classic` + `Shape::Vendor` is the vendor's own read and the only
/// shape in [`read_plan`]. The other three combinations exist for probes and
/// are listed by [`keymatrix_probe_candidates`]: none of them is a gen2 `GET`.
pub fn keymatrix_pages(target: Target, framing: Framing, shape: Shape) -> Result<Variant, Error> {
    let mut frames = Vec::with_capacity(MATRIX_PAGES as usize);
    let mut pages = Vec::with_capacity(MATRIX_PAGES as usize);
    for page in 0..MATRIX_PAGES {
        let fields: &[u8] = match shape {
            Shape::Vendor => &matrix_fields(target, page),
            _ => &mirror_fields(target.profile),
        };
        frames.push(build(0x8A, fields, framing)?);
        pages.push(Some(page));
    }
    Ok(Variant {
        framing,
        shape,
        confidence: match (framing, shape) {
            (Framing::Classic, Shape::Vendor) => Confidence::Vendor,
            _ => Confidence::Guess,
        },
        frames,
        pages,
    })
}

/// The matrix shapes that are **not** the vendor's read, kept for probing only.
///
/// Why they are not in [`read_plan`] any more: on this board an echo is a
/// definitive "command not understood" (the hub's own words:
/// `每次都拿回命令帧本身，说明该型号很可能不认这个命令码`,
/// `bundle.pretty.js:69263`). Sending the `0xAA` pager next — a different
/// transport family, used by the hub for LED/colour — is what wedged the
/// feature endpoint and aborted the first backup attempt. The mirror shape is
/// the *write* header (`len`/`last`/`os` at bytes 4..6) wearing a GET opcode,
/// which the board answers with an all-zero page.
pub fn keymatrix_probe_candidates(target: Target) -> Vec<Variant> {
    let mut out = Vec::new();
    for (framing, shape) in [
        (Framing::Prefixed, Shape::Vendor),
        (Framing::Classic, Shape::Mirror),
        (Framing::Prefixed, Shape::Mirror),
    ] {
        if let Ok(variant) = keymatrix_pages(target, framing, shape) {
            out.push(variant);
        }
    }
    out
}

/// The whole read plan: one [`ReadStep`] per command, in probe order, each with
/// its variants most likely first.
///
/// A probe walks the steps; inside a step it tries variants in order and stops
/// at the first that answers anything that is not [`is_echo`]; inside a variant
/// it sends every frame, because a matrix needs all 8 pages from one framing.
///
/// The `GET_KEYMATRIX` step is deliberately **single-variant**: the eight
/// vendor-exact pages, nothing after them. Eight echoes are an answer — the
/// command is not understood — and the next thing to send is nothing.
pub fn read_plan(target: Target) -> Vec<ReadStep> {
    let mut steps = Vec::with_capacity(ReadCommand::all().len());
    for command in ReadCommand::all() {
        let variants = if command == ReadCommand::KeyMatrix {
            vec![keymatrix_pages(target, Framing::Classic, Shape::Vendor)
                .expect("matrix pages always build")]
        } else {
            candidates(command, target)
                .expect("static requests always build")
                .into_iter()
                .map(Variant::single)
                .collect()
        };
        steps.push(ReadStep { command, variants });
    }
    steps
}

// ---------------------------------------------------------------------------
// Reply decoders
// ---------------------------------------------------------------------------

/// The `0x8F` reply, decoded exactly as the hub does
/// (`re/vendor/bundle.pretty.js:41504-41520`).
///
/// Measured on the desk: `8f 59 0d 00 00 00 00 09 04` — echo `0x8F`, device ID
/// `0x0D59` = 3417 = the HE65 V2's `productNum`, connection mode `0`, device
/// type `0`, firmware `4.9`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// LE32 at bytes 1..5 (`bundle.pretty.js:41505-41506`).
    pub device_id: u32,
    /// Byte 5: `connectionMode` (`41509`, `41514`).
    pub connection_mode: u8,
    /// Byte 6: `deviceType` (`41508`, `41515`).
    pub device_type: u8,
    /// Byte 7: `firmwareMinorVersion` (`41511`, `41518`).
    pub firmware_minor: u8,
    /// Byte 8: `firmwareMajorVersion` (`41510`, `41517`).
    pub firmware_major: u8,
    /// Bytes 1..9 exactly as received, echo included when present.
    pub raw: [u8; 8],
}

impl DeviceInfo {
    /// Minimum bytes needed: echo + 8 payload bytes.
    pub const LEN: usize = 9;

    pub fn decode(reply: &[u8]) -> Result<Self, Error> {
        let (_, base) = classify_echo(reply, 0x8F)?;
        let body = at(reply, base, 8)?;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(body);
        Ok(Self {
            device_id: u32::from_le_bytes([body[0], body[1], body[2], body[3]]),
            connection_mode: body[4],
            device_type: body[5],
            firmware_minor: body[6],
            firmware_major: body[7],
            raw,
        })
    }

    /// `e[8] << 8 | e[7]` — what `getUSBVersion` returns (`128-135`).
    pub fn firmware_code(&self) -> u16 {
        u16::from(self.firmware_major) << 8 | u16::from(self.firmware_minor)
    }

    /// The hub's `Jb(major, minor)` string: major nibble, minor two hex digits
    /// (`bundle.pretty.js:41480-41483`). `4.9` → `"409"`.
    pub fn firmware_string(&self) -> String {
        format!("{:x}{:02x}", self.firmware_major, self.firmware_minor)
    }
}

/// `0x84` reply: profile byte at offset 1 (`174-175`).
pub fn decode_profile(reply: &[u8]) -> Result<u8, Error> {
    let (_, base) = classify_echo(reply, 0x84)?;
    Ok(at(reply, base, 1)?[0])
}

/// `0x86` (gen2) / `0x91` (yc500) reply — the value's byte differs by family.
///
/// gen2 reads `e[1]` (`base_1ce4de03.pretty.js:184-185`); yc500 reads `t[2]`
/// (`ycbase_f756a515.pretty.js:171-174`), which is why this takes the family
/// instead of assuming offset 1.
pub fn decode_debounce(family: Family, reply: &[u8]) -> Result<u8, Error> {
    let (_, base) = classify_echo(reply, family.debounce_get())?;
    let offset = match family {
        Family::Gen2 => base,
        Family::Yc500 => base + 1,
    };
    Ok(at(reply, offset, 1)?[0])
}

/// `0x89` reply, decoded as `getKBOption` does (`1238-1263`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbOption {
    /// Byte 1: `0` Win, `1` Mac, `2` iOS, `3` Android (`1242-1255`).
    pub system: Os,
    /// Byte 2, the Fn-layer index (`1256`).
    pub fn_index: u8,
    /// Byte 3, the anti-mistouch switch (`1258`).
    pub anti_mistouch: bool,
    /// Byte 4 × 25 ms, clamped to `0` when the byte is above 5 (`1239`).
    pub rt_stab: u8,
    /// Byte 5 == 1 (`1240`).
    pub wasd_swap: bool,
}

impl KbOption {
    pub fn decode(reply: &[u8]) -> Result<Self, Error> {
        let (_, base) = classify_echo(reply, 0x89)?;
        let f = at(reply, base, 5)?;
        Ok(Self {
            system: Os::from_code(f[0]).unwrap_or(Os::Win),
            fn_index: f[1],
            anti_mistouch: f[2] != 0,
            rt_stab: if f[3] > 5 { 0 } else { f[3] * 25 },
            wasd_swap: f[4] == 1,
        })
    }
}

/// `0x91` reply: four LE16 at bytes 8..16 (`202-214`), which is offset 1 + 7
/// for the echo layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepTime {
    /// `time_bt`, minutes.
    pub time_bt: u16,
    /// `time_24`, minutes.
    pub time_24: u16,
    /// `deepTime_bt`, minutes.
    pub deep_bt: u16,
    /// `deepTime_24`, minutes.
    pub deep_24: u16,
}

impl SleepTime {
    /// The vendor's fallback when a board answers nothing (`203-208`):
    /// 120 / 120 minutes, 28 h deep sleep.
    pub fn vendor_default() -> Self {
        Self {
            time_bt: 120,
            time_24: 120,
            deep_bt: 28 * 60,
            deep_24: 28 * 60,
        }
    }

    pub fn decode(reply: &[u8]) -> Result<Self, Error> {
        let (_, base) = classify_echo(reply, 0x91)?;
        let f = at(reply, base + 7, 8)?;
        let word = |i: usize| u16::from_le_bytes([f[i], f[i + 1]]);
        Ok(Self {
            time_bt: word(0),
            time_24: word(2),
            deep_bt: word(4),
            deep_24: word(6),
        })
    }
}

/// `0x83` reply: the rate index at byte 2 (`1415-1431`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReportRate {
    Hz8000,
    Hz4000,
    Hz2000,
    Hz1000,
    Hz500,
    Hz250,
    Hz125,
}

impl ReportRate {
    pub fn from_index(index: u8) -> Option<Self> {
        Some(match index {
            0 => ReportRate::Hz8000,
            1 => ReportRate::Hz4000,
            2 => ReportRate::Hz2000,
            3 => ReportRate::Hz1000,
            4 => ReportRate::Hz500,
            5 => ReportRate::Hz250,
            6 => ReportRate::Hz125,
            _ => return None,
        })
    }

    pub fn index(self) -> u8 {
        match self {
            ReportRate::Hz8000 => 0,
            ReportRate::Hz4000 => 1,
            ReportRate::Hz2000 => 2,
            ReportRate::Hz1000 => 3,
            ReportRate::Hz500 => 4,
            ReportRate::Hz250 => 5,
            ReportRate::Hz125 => 6,
        }
    }

    pub fn hz(self) -> u32 {
        match self {
            ReportRate::Hz8000 => 8000,
            ReportRate::Hz4000 => 4000,
            ReportRate::Hz2000 => 2000,
            ReportRate::Hz1000 => 1000,
            ReportRate::Hz500 => 500,
            ReportRate::Hz250 => 250,
            ReportRate::Hz125 => 125,
        }
    }
}

impl std::fmt::Display for ReportRate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} Hz", self.hz())
    }
}

/// `0x83` reply → rate. `None` when the board answers an index the vendor does
/// not know (`1430-1431`).
pub fn decode_report_rate(reply: &[u8]) -> Result<Option<ReportRate>, Error> {
    let (_, base) = classify_echo(reply, 0x83)?;
    Ok(ReportRate::from_index(at(reply, base + 1, 1)?[0]))
}

/// `0xD0` reply: the SKU index at byte 1 (`1451`).
pub fn decode_sku(reply: &[u8]) -> Result<u8, Error> {
    let (_, base) = classify_echo(reply, 0xD0)?;
    Ok(at(reply, base, 1)?[0])
}

/// `0xE6` reply. The vendor treats byte 1 `!= 0xAA` as "this board has no
/// feature list" and stops asking (`1527-1530`).
pub fn decode_feature_list(reply: &[u8]) -> Result<Vec<u8>, Error> {
    let (_, base) = classify_echo(reply, 0xE6)?;
    let marker = at(reply, base, 1)?[0];
    if marker != PREFIX {
        return Err(Error::Header {
            index: base,
            got: marker,
            expected: PREFIX,
        });
    }
    Ok(reply[base..].to_vec())
}

/// One `0x8A` page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixPage {
    pub page: u8,
    /// All 64 bytes, exactly as the vendor concatenates them (`650`).
    pub bytes: [u8; MATRIX_PAGE_BYTES],
    /// True when byte 0 is the opcode, i.e. the reply carries an echo the
    /// vendor's 512-byte concatenation would swallow as data.
    pub echoed: bool,
}

impl MatrixPage {
    pub fn decode(page: u8, reply: &[u8]) -> Result<Self, Error> {
        if page >= MATRIX_PAGES {
            return Err(Error::Range {
                what: "matrix page",
                value: page as u16,
                max: (MATRIX_PAGES - 1) as u16,
            });
        }
        if reply.len() < MATRIX_PAGE_BYTES {
            return Err(Error::ReportLength(reply.len()));
        }
        let mut bytes = [0u8; MATRIX_PAGE_BYTES];
        bytes.copy_from_slice(&reply[..MATRIX_PAGE_BYTES]);
        Ok(Self {
            page,
            echoed: bytes[0] == 0x8A,
            bytes,
        })
    }
}

/// Join 8 validated pages into the 512-byte layer image.
///
/// The vendor does not strip any header: `matrixToConfigValues` is fed exactly
/// `8 × 64` bytes (`547-549`). A page that echoes would therefore corrupt the
/// image, which is why [`MatrixPage::echoed`] exists and why this function
/// refuses an incomplete set instead of padding.
pub fn join_matrix(pages: &[MatrixPage]) -> Result<Vec<u8>, Error> {
    if pages.len() != MATRIX_PAGES as usize {
        return Err(Error::Range {
            what: "matrix pages supplied",
            value: pages.len() as u16,
            max: MATRIX_PAGES as u16,
        });
    }
    let mut out = vec![0u8; MATRIX_BYTES];
    for page in pages {
        let start = page.page as usize * MATRIX_PAGE_BYTES;
        out[start..start + MATRIX_PAGE_BYTES].copy_from_slice(&page.bytes);
    }
    Ok(out)
}

/// `0xE5` reply → the LE16 pairs the vendor builds
/// (`_decodeMultiMagnetismTwoByteList`, `842-848`).
pub fn decode_magnetism_pairs(reply: &[u8]) -> Result<Vec<u16>, Error> {
    let (_, base) = classify(reply, 0xE5)?;
    let body = &reply[base..];
    Ok(body
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect())
}

/// Sub-indices the vendor's `getMultiMagnetismInfo` reads, with its page counts
/// (`850-868`). Only the mode page is needed to know which keys are magnetic.
///
/// | sub | meaning | pages |
/// |---|---|---|
/// | 7 | key modes (RT / DKS / MT / snap / fire) | 2 |
/// | 0 | minimum travel | 4 |
/// | 1 | maximum travel | 4 |
/// | 2, 3 | fire pressure down / up | 4 each |
/// | 4, 10 | DKS travel and timings | 4, 8 |
/// | 5 | MT time | 2 |
/// | 9 | snap position | 2 |
/// | 252 | switch type (`轴体`) | 2 |
/// | 251 | top dead zone | 2 |
pub const MAGNETISM_SUBS: [(u8, u8); 11] = [
    (7, 2),
    (0, 4),
    (1, 4),
    (2, 4),
    (3, 4),
    (4, 4),
    (10, 8),
    (5, 2),
    (9, 2),
    (252, 2),
    (251, 2),
];

/// Every page of one sub-index, in page order.
pub fn magnetism_pages(sub: u8, pages: u8, framing: Framing) -> Result<Vec<Report>, Error> {
    (0..pages)
        .map(|page| encode_multi_magnetism(sub, page, framing))
        .collect()
}
