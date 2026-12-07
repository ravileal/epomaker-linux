//! `probe` — a settle-aware, read-only opcode sweep.
//!
//! A burst of the 22 catalogue GETs leaves the EPOMAKER HE65 V2 deaf until a
//! physical replug (measured twice on hardware). The sweep exists so the next
//! session is productive instead of destructive:
//!
//! 1. **Liveness gate.** Nothing is probed until `0x8F` answers with a frame
//!    that is not our own echo. The board answers ~25 s after it enumerates;
//!    probed sooner it hands back the request, so the gate retries until
//!    `--wait-ms` runs out instead of spraying frames.
//! 2. **One frame at a time**, with `--gap-ms` between frames, so a slow
//!    firmware is not buried. A frame is whatever the operator asked for: an
//!    opcode from the plan, one codec candidate (`--candidate N`) or an
//!    arbitrary read frame (`--frame HEX`).
//! 3. **Three outcomes** — `answer`, `echo`, `timeout` — plus `refused` for
//!    opcodes that never leave the process.
//! 4. **A timeout stops the plan but is no longer fatal on its own.** The
//!    board went deaf; the message says to replug, nothing else is sent, and
//!    the state is recorded in the JSON (`deaf`, `deafAt`, `deafMessage`).
//!    `--resume-after-timeout` waits and only continues when the liveness
//!    frame answers again. `--stop-on-deaf` keeps the strict behaviour: the
//!    echo signature (every GET comes back as our own frame, what the HE65 V2
//!    does once deaf) aborts too.
//! 5. **Allowlist.** Only read opcodes may be sent. A write opcode is refused
//!    before the device is even opened (see [`refused_writes`]) and, as a
//!    second line of defence, per-frame inside [`sweep`].
//!
//! The result is a JSON map of what answered, written with `--out` so a failed
//! session still leaves behind evidence.

use std::time::{Duration, Instant};

use epomaker_hid::{op, packet, Transport, REPORT_LEN};

/// The cheap frame the liveness gate uses. Answered by every board seen so far.
pub const LIVENESS_OPCODE: u8 = op::IDENTIFY;

/// What the operator is told when the board stops answering, and what the JSON
/// records as `deafMessage`.
pub fn deaf_message() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.probe.deaf_message")
}

/// Hardcoded read allowlist: catalogue `GET_*` entries plus the named GETs of
/// the codec layer, including the magnetic and identity reads the family
/// documents.
///
/// The magnetic block and the identity GETs were added after the board was
/// measured answering them: `raw 0x3151 0x5030 0xe5` came back `c8 00 ...`
/// while every other probe echoed, so `0xE5` is a real read on this keyboard
/// family. `0x9B`/`0x9C`/`0x9E` are the family's `GET = SET | 0x80` reads for
/// the three magnetic registers `0x1B`/`0x1C`/`0x1E`, `0xD0` is the SKU and
/// `0xE6` the feature bitfield.
///
/// A `SET_*` opcode is deliberately absent. Adding one here is the only way the
/// sweep can send it, which is what makes "never send a write" auditable.
pub const READ_OPCODES: &[(u8, &str)] = &[
    (0x10, "GET_DEVICE_INFO"),
    (0x11, "GET_GAME_MODE"),
    (0x12, "GET_KEY"),
    (0x13, "GET_LED_EFFECT"),
    (0x14, "GET_CUSTOM_LED_DATA"),
    (0x15, "GET_MACRO"),
    (0x16, "GET_FN_KEY"),
    (0x17, "GET_MAGNETIC_AXIS_RT"),
    (0x18, "GET_MAGNETIC_AXIS_DKS_DATA"),
    (0x1B, "GET_LIGHT_BOX"),
    (0x1C, "GET_DEFAULT_FN_KEY_MATRIX"),
    (0x1D, "GET_SIDE_LIGHT"),
    (0x1E, "GET_TRIGGER_KEY"),
    (0x1F, "GET_DEFAULT_KEY_MATRIX"),
    (0x32, "GET_LED_DATA"),
    (0x33, "GET_ALL_LIGHTS_RGB"),
    (0x37, "GET_ALL_LIGHTS_RGB_24G"),
    (0x3B, "GET_ALL_LIGHTS_RGB_24G_64_BYTE"),
    (0x3D, "GET_DOT_MATRIX_CONFIG"),
    (0x60, "GET_MAGNETIC_AXIS_KEY_STATUS"),
    (0x68, "GET_MAGNETIC_AXIS_STATUS"),
    (0x80, "REVISION"),
    (0x83, "GET_REPORT"),
    (0x84, "OTA_GET_DEVICE_SN"),
    (0x85, "GET_PROFILE"),
    (0x86, "GET_KBOPTION"),
    (0x87, "GET_LEDPARAM"),
    (0x88, "GET_SLEDPARAM"),
    (0x89, "GET_KEYMATRIX"),
    (0x8A, "GET_KEYMATRIX_GEN2"),
    (0x8B, "GET_MACRO"),
    (0x8C, "LOAD_CUSTOM_LAYER"),
    (0x8F, "IDENTIFY"),
    (0x90, "GET_KEYMATRIX_FN"),
    (0x91, "GET_DEBOUNCE"),
    (0x92, "GET_SLEEP"),
    (0x9B, "GET_MAGNETISM_REPORT"),
    (0x9C, "GET_MAGNETISM_CAL"),
    (0x9E, "GET_MAGNETISM_CALMAX"),
    (0xD0, "GET_SKU"),
    (0xE5, "GET_MULTI_MAGNETISM"),
    (0xE6, "GET_FEATURE_LIST"),
];

/// The opcodes that must never leave the process, named so the audit test and
/// the refusal message can both point at them. Not used for filtering — the
/// filter is "not on [`READ_OPCODES`]" — only as the documented refused set.
pub const WRITE_OPCODES: &[(u8, &str)] = &[
    (0x01, "COMMUNICATION_START"),
    (0x02, "COMMUNICATION_END"),
    (0x06, "SET_SLEEPTIME"),
    (0x07, "SET_LEDPARAM"),
    (0x09, "SET_KEYMATRIX page (yc500)"),
    (0x0A, "SET_KEYMATRIX page (gen2)"),
    (0x0B, "SET_KEYMATRIX page"),
    (0x0C, "SAVE_CUSTOM_LAYER"),
    (0x22, "SET_KEY"),
    (0x42, "pager multi-frame burst"),
    (0xF6, "receiver SELECT"),
    (0xF7, "receiver STATUS"),
];

/// Name of a read opcode, if it is on the allowlist.
pub fn read_name(opcode: u8) -> Option<&'static str> {
    READ_OPCODES
        .iter()
        .find(|(code, _)| *code == opcode)
        .map(|(_, name)| *name)
}

/// Whether `opcode` may be sent by the sweep.
pub fn is_read_opcode(opcode: u8) -> bool {
    read_name(opcode).is_some()
}

/// The default sweep: every allowed read, liveness frame first.
pub fn default_opcodes() -> Vec<u8> {
    let mut out = vec![LIVENESS_OPCODE];
    out.extend(
        READ_OPCODES
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| *code != LIVENESS_OPCODE),
    );
    out
}

/// Opcodes in `requested` that are not on the allowlist.
pub fn refused_writes(requested: &[u8]) -> Vec<u8> {
    requested
        .iter()
        .copied()
        .filter(|code| !is_read_opcode(*code))
        .collect()
}

/// The opcode a frame carries: byte 0 on the classic framing, byte 1 when the
/// `0xAA` transport prefix shifts it (`[0xAA, op, ...]`).
pub fn opcode_of(frame: &[u8; REPORT_LEN]) -> u8 {
    if frame[0] == 0xAA && frame[1] != 0 {
        frame[1]
    } else {
        frame[0]
    }
}

/// One frame the sweep may send, and the opcode the allowlist judges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The logical opcode: `0xE5` even when the wire form starts `0xAA 0xE5`.
    pub opcode: u8,
    /// The exact bytes handed to the device.
    pub frame: [u8; REPORT_LEN],
}

impl Request {
    /// A read frame with no payload, the shape the plan uses.
    pub fn read(opcode: u8) -> Self {
        Self {
            opcode,
            frame: packet(opcode, &[]),
        }
    }

    /// A read frame with a payload (candidate pages, `0xE5` sub-index…).
    pub fn new(opcode: u8, payload: &[u8]) -> Self {
        Self {
            opcode,
            frame: packet(opcode, payload),
        }
    }

    /// Wrap bytes that are already a full frame (`--frame`, codec candidates).
    ///
    /// Accepts up to [`REPORT_LEN`] bytes and zero-pads; the opcode is
    /// [`opcode_of`], so a `0xAA`-prefixed frame is judged by its real opcode
    /// and not by the prefix.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err(rust_i18n::t!("cli.probe.empty_frame").into());
        }
        if bytes.len() > REPORT_LEN {
            return Err(rust_i18n::t!(
                "cli.probe.frame_has_bytes_the_maximum_is",
                a0 = bytes.len(),
                a1 = REPORT_LEN
            )
            .to_string());
        }
        let mut frame = [0u8; REPORT_LEN];
        frame[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            opcode: opcode_of(&frame),
            frame,
        })
    }

    /// Whether the frame's byte 7 is the checksum the firmware expects.
    ///
    /// A hand-built `--frame` that stops before byte 7 sends `0` there, and the
    /// board answers it with the frame itself — indistinguishable from "the
    /// opcode is not supported". Measured on the HE65 V2: `8a 00 ff 00 00`
    /// echoes, while the same five bytes with byte 7 `0x76` answer with the
    /// keymap page. `0x90` and `0x84` behave the same way.
    pub fn is_sealed(&self) -> bool {
        self.frame[7] == epomaker_hid::checksum_bit7(&self.frame)
    }

    /// The checksum byte this frame should carry.
    pub fn expected_checksum(&self) -> u8 {
        epomaker_hid::checksum_bit7(&self.frame)
    }

    /// Whether the allowlist lets this frame out.
    pub fn is_read(&self) -> bool {
        is_read_opcode(self.opcode)
    }

    /// The bytes as sent, trailing zeros trimmed.
    pub fn hex(&self) -> String {
        hex(&self.frame)
    }
}

/// One request per opcode, payload empty: the shape the plan produces.
pub fn requests_from_opcodes(opcodes: &[u8]) -> Vec<Request> {
    opcodes.iter().copied().map(Request::read).collect()
}

/// Parse `e5 07 00`, `e5,07,00` or `e50700` (`0x` prefixes accepted) into a
/// request. The first byte is the opcode; the rest is the payload.
pub fn parse_frame(text: &str) -> Result<Request, String> {
    let mut bytes = Vec::new();
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let clean = token.trim_start_matches("0x").trim_start_matches("0X");
        if clean.is_empty() || clean.len() % 2 != 0 || !clean.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(rust_i18n::t!(
                "cli.probe.invalid_byte_two_digit_hex_e",
                a0 = format!("{:?}", token)
            )
            .to_string());
        }
        for chunk in clean.as_bytes().chunks(2) {
            let pair = std::str::from_utf8(chunk).expect("hex ascii");
            let value = u8::from_str_radix(pair, 16).map_err(|_| {
                rust_i18n::t!("cli.probe.invalid_byte", a0 = format!("{:?}", token)).to_string()
            })?;
            bytes.push(value);
        }
    }
    if bytes.is_empty() {
        return Err(rust_i18n::t!("cli.probe.empty_frame").into());
    }
    Request::from_bytes(&bytes)
}

/// What one frame did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// A frame came back that is not ours: the board answered.
    Answer,
    /// Our own frame came back byte for byte: the device ignored the opcode.
    Echo,
    /// No frame at all (hidapi error or short report).
    Timeout,
    /// Never sent: the opcode is not on the read allowlist.
    Refused,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Answer => "answer",
            Outcome::Echo => "echo",
            Outcome::Timeout => "timeout",
            Outcome::Refused => "refused",
        }
    }
}

/// One probed frame and what came back.
#[derive(Debug, Clone)]
pub struct Frame {
    pub opcode: u8,
    pub name: Option<&'static str>,
    pub outcome: Outcome,
    pub reply: Option<[u8; REPORT_LEN]>,
    pub detail: Option<String>,
    /// The exact bytes sent; `None` for frames the gate or the allowlist built
    /// on the sweep's behalf (they are still reported).
    pub request: Option<[u8; REPORT_LEN]>,
}

impl Frame {
    fn new(
        opcode: u8,
        outcome: Outcome,
        reply: Option<[u8; REPORT_LEN]>,
        detail: Option<String>,
    ) -> Self {
        Self {
            opcode,
            name: read_name(opcode),
            outcome,
            reply,
            detail,
            request: None,
        }
    }

    fn with_request(mut self, request: &[u8; REPORT_LEN]) -> Self {
        self.request = Some(*request);
        self
    }
}

/// A byte channel the sweep can drive. Implemented for the real HID transport
/// and, in tests, by a scripted firmware — that is what makes the abort logic
/// testable without hardware.
pub trait Channel {
    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String>;
}

/// The real transport, without the opcode-echo requirement (the HE65 V2 does
/// not echo; an echo here is a data point, not an error).
pub struct TransportChannel {
    transport: Transport,
}

impl TransportChannel {
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, epomaker_hid::Error> {
        Ok(Self {
            transport: Transport::open(vendor_id, product_id)?,
        })
    }

    pub fn set_report_id(&mut self, report_id: u8) {
        self.transport.set_report_id(report_id);
    }
}

impl Channel for TransportChannel {
    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(*frame, settle_ms)
            .map_err(|error| error.to_string())
    }
}

/// Knobs of one sweep.
#[derive(Debug, Clone)]
pub struct Options {
    /// Frames to probe, in order. Must already be allowlist-checked by the
    /// caller; [`sweep`] refuses anything else without sending it.
    pub requests: Vec<Request>,
    /// How long to wait before reading each reply.
    pub settle_ms: u64,
    /// Quiet time between two frames.
    pub gap_ms: u64,
    /// How long the liveness gate may keep retrying.
    pub wait_ms: u64,
    /// Abort on the echo signature as well as on a timeout.
    pub stop_on_deaf: bool,
    /// After a timeout, wait and continue only if the liveness frame answers.
    pub resume_after_timeout: bool,
    /// How long to wait for that answer.
    pub resume_wait_ms: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            requests: requests_from_opcodes(&default_opcodes()),
            settle_ms: 40,
            gap_ms: 120,
            wait_ms: 30_000,
            stop_on_deaf: false,
            resume_after_timeout: false,
            resume_wait_ms: 5_000,
        }
    }
}

impl Options {
    /// Options over an explicit request list, everything else at its default.
    pub fn with_requests(requests: Vec<Request>) -> Self {
        Self {
            requests,
            ..Self::default()
        }
    }
}

/// Result of a sweep.
#[derive(Debug, Clone)]
pub struct Sweep {
    pub liveness: Frame,
    pub liveness_attempts: usize,
    /// Frames actually sent (one per probed request; refused ones excluded).
    pub frames: Vec<Frame>,
    /// `None` when the sweep reached the end of the list.
    pub aborted: Option<String>,
    /// The board stopped answering mid-plan: a timeout, or the echo signature
    /// with `stop_on_deaf`. Always implies `aborted.is_some()`.
    pub deaf: bool,
    /// The opcode that triggered the deaf state.
    pub deaf_at: Option<u8>,
    /// How many frames timed out (a resumed sweep can have more than one).
    pub deaf_events: usize,
    /// How many times the liveness frame answered again after a timeout.
    pub resumes: usize,
}

impl Sweep {
    pub fn answered(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| frame.outcome == Outcome::Answer)
            .count()
    }

    pub fn echoes(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| frame.outcome == Outcome::Echo)
            .count()
    }

    pub fn timeouts(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| frame.outcome == Outcome::Timeout)
            .count()
    }

    pub fn refused(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| frame.outcome == Outcome::Refused)
            .count()
    }
}

/// Poll the liveness frame until it is answered or `wait_ms` runs out.
fn wait_for_answer(channel: &mut dyn Channel, options: &Options, wait_ms: u64) -> (Frame, usize) {
    let request = packet(LIVENESS_OPCODE, &[]);
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let mut attempts = 0usize;
    loop {
        attempts += 1;
        let frame = match channel.exchange(&request, options.settle_ms) {
            Ok(reply) if reply == request => Frame::new(
                LIVENESS_OPCODE,
                Outcome::Echo,
                Some(reply),
                Some(rust_i18n::t!("cli.probe.echo_of_the_request_itself").into()),
            ),
            Ok(reply) => Frame::new(LIVENESS_OPCODE, Outcome::Answer, Some(reply), None),
            Err(error) => Frame::new(LIVENESS_OPCODE, Outcome::Timeout, None, Some(error)),
        }
        .with_request(&request);
        if frame.outcome == Outcome::Answer || Instant::now() >= deadline {
            return (frame, attempts);
        }
        if options.gap_ms > 0 {
            std::thread::sleep(Duration::from_millis(options.gap_ms.max(1)));
        }
    }
}

/// Wait for a real answer to the liveness frame, then probe the list.
pub fn sweep(channel: &mut dyn Channel, options: &Options) -> Sweep {
    let (liveness, attempts) = wait_for_answer(channel, options, options.wait_ms);

    if liveness.outcome != Outcome::Answer {
        return Sweep {
            liveness,
            liveness_attempts: attempts,
            frames: Vec::new(),
            aborted: Some(rust_i18n::t!("cli.probe.the_board_did_not_answer_0x8f").to_string()),
            deaf: false,
            deaf_at: None,
            deaf_events: 0,
            resumes: 0,
        };
    }

    let mut frames: Vec<Frame> = Vec::new();
    let mut aborted = None;
    let mut deaf = false;
    let mut deaf_at: Option<u8> = None;
    let mut deaf_events = 0usize;
    let mut resumes = 0usize;
    let mut consumed_liveness = false;

    for (index, request) in options.requests.iter().enumerate() {
        if index > 0 || consumed_liveness {
            if options.gap_ms > 0 {
                std::thread::sleep(Duration::from_millis(options.gap_ms));
            }
        }

        if !request.is_read() {
            frames.push(Frame::new(
                request.opcode,
                Outcome::Refused,
                None,
                Some(rust_i18n::t!("cli.probe.not_on_the_read_allowlist_nothing").into()),
            ));
            continue;
        }

        // The liveness gate already sent (and got an answer to) 0x8F.
        if request.opcode == LIVENESS_OPCODE
            && request.frame == packet(LIVENESS_OPCODE, &[])
            && !consumed_liveness
        {
            consumed_liveness = true;
            frames.push(Frame {
                name: read_name(request.opcode),
                detail: Some(
                    rust_i18n::t!(
                        "cli.probe.initial_liveness_check_reply_attempt_s",
                        a0 = attempts
                    )
                    .to_string(),
                ),
                ..liveness.clone()
            });
            continue;
        }

        let sent = request.frame;
        let frame = match channel.exchange(&sent, options.settle_ms) {
            Ok(reply) if reply == sent => Frame::new(
                request.opcode,
                Outcome::Echo,
                Some(reply),
                Some(rust_i18n::t!("cli.probe.echo_of_the_request_itself").into()),
            ),
            Ok(reply) => Frame::new(request.opcode, Outcome::Answer, Some(reply), None),
            Err(error) => Frame::new(request.opcode, Outcome::Timeout, None, Some(error)),
        }
        .with_request(&sent);
        let outcome = frame.outcome;
        frames.push(frame);

        if outcome == Outcome::Timeout {
            deaf_events += 1;
            deaf_at = Some(request.opcode);

            if options.resume_after_timeout && !options.stop_on_deaf {
                let (check, check_attempts) =
                    wait_for_answer(channel, options, options.resume_wait_ms);
                let back = check.outcome == Outcome::Answer;
                frames.push(Frame {
                    detail: Some(
                        rust_i18n::t!(
                            "cli.probe.liveness_check_after_the_0x_timeout",
                            a0 = format!("{:02x}", request.opcode),
                            a1 = check_attempts,
                            a2 = if back {
                                rust_i18n::t!("cli.probe.the_board_came_back")
                            } else {
                                rust_i18n::t!("cli.probe.still_silent")
                            }
                        )
                        .to_string(),
                    ),
                    ..check
                });
                if back {
                    resumes += 1;
                    continue;
                }
                aborted = Some(
                    rust_i18n::t!(
                        "cli.probe.0x_did_not_answer_and_0x8f",
                        a0 = format!("{:02x}", request.opcode),
                        a1 = options.resume_wait_ms,
                        a2 = deaf_message()
                    )
                    .to_string(),
                );
                deaf = true;
                break;
            }

            aborted = Some(
                rust_i18n::t!(
                    "cli.probe.0x_did_not_answer",
                    a0 = format!("{:02x}", request.opcode),
                    a1 = deaf_message()
                )
                .to_string(),
            );
            deaf = true;
            break;
        }

        if outcome == Outcome::Echo && options.stop_on_deaf {
            deaf_events += 1;
            deaf_at = Some(request.opcode);
            aborted = Some(
                rust_i18n::t!(
                    "cli.probe.0x_came_back_as_echo_deafness",
                    a0 = format!("{:02x}", request.opcode),
                    a1 = deaf_message()
                )
                .to_string(),
            );
            deaf = true;
            break;
        }
    }

    Sweep {
        liveness,
        liveness_attempts: attempts,
        frames,
        aborted,
        deaf,
        deaf_at,
        deaf_events,
        resumes,
    }
}

/// JSON of the sweep: a map of what answered, plus every outcome in order.
pub fn to_json(vendor_id: u16, product_id: u16, sweep: &Sweep, options: &Options) -> String {
    let answered: serde_json::Map<String, serde_json::Value> = sweep
        .frames
        .iter()
        .filter(|frame| frame.outcome == Outcome::Answer)
        .filter_map(|frame| {
            frame.reply.map(|reply| {
                (
                    format!("{:02x}", frame.opcode),
                    serde_json::Value::String(hex(&reply)),
                )
            })
        })
        .collect();

    let frames: Vec<serde_json::Value> = sweep
        .frames
        .iter()
        .map(|frame| {
            let mut value = serde_json::json!({
                "opcode": frame.opcode,
                "hex": format!("{:02x}", frame.opcode),
                "name": frame.name,
                "outcome": frame.outcome.label(),
                "request": frame.request.map(|request| hex(&request)),
                "reply": frame.reply.map(|reply| hex(&reply)),
            });
            if let Some(detail) = &frame.detail {
                value["detail"] = serde_json::Value::String(detail.clone());
            }
            value
        })
        .collect();

    let value = serde_json::json!({
        "vendorId": vendor_id,
        "productId": product_id,
        "liveness": {
            "opcode": sweep.liveness.opcode,
            "outcome": sweep.liveness.outcome.label(),
            "attempts": sweep.liveness_attempts,
            "reply": sweep.liveness.reply.map(|reply| hex(&reply)),
        },
        "settleMs": options.settle_ms,
        "gapMs": options.gap_ms,
        "waitMs": options.wait_ms,
        "stopOnDeaf": options.stop_on_deaf,
        "resumeAfterTimeout": options.resume_after_timeout,
        "resumeWaitMs": options.resume_wait_ms,
        "deaf": sweep.deaf,
        "deafAt": sweep.deaf_at.map(|code| format!("{code:02x}")),
        "deafEvents": sweep.deaf_events,
        "deafMessage": if sweep.deaf { Some(deaf_message().into_owned()) } else { None },
        "resumes": sweep.resumes,
        "aborted": sweep.aborted.is_some(),
        "abortReason": sweep.aborted,
        "probed": sweep.frames.len(),
        "answeredCount": sweep.answered(),
        "echoes": sweep.echoes(),
        "timeouts": sweep.timeouts(),
        "refused": sweep.refused(),
        "answered": answered,
        "frames": frames,
    });

    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}

/// Space-separated hex of a frame, trailing zeros trimmed.
pub fn hex(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|index| index + 1)
        .unwrap_or(0);
    bytes[..end]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `01,8f,80` (commas, spaces or both) into opcodes.
pub fn parse_opcodes(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        if token.is_empty() {
            continue;
        }
        let clean = token
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X");
        let value = u8::from_str_radix(clean, 16).map_err(|_| {
            rust_i18n::t!(
                "cli.probe.invalid_opcode_hex_from_0_to",
                a0 = format!("{:?}", token)
            )
            .to_string()
        })?;
        out.push(value);
    }
    if out.is_empty() {
        return Err(rust_i18n::t!("cli.probe.empty_opcode_list").into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A firmware that answers from a script: `(opcode, behaviour)`, plus an
    /// optional sequence of outcomes consumed before the script repeats.
    #[derive(Default)]
    struct Scripted {
        answers: Vec<(u8, ScriptedOutcome)>,
        sequence: Vec<(u8, Vec<ScriptedOutcome>)>,
        sent: Vec<[u8; REPORT_LEN]>,
    }

    #[derive(Clone)]
    enum ScriptedOutcome {
        Answer([u8; REPORT_LEN]),
        Echo,
        Timeout,
    }

    impl Scripted {
        fn new(answers: Vec<(u8, ScriptedOutcome)>) -> Self {
            Self {
                answers,
                sequence: Vec::new(),
                sent: Vec::new(),
            }
        }

        /// Outcomes for one opcode, in order; the last one repeats.
        fn with_sequence(mut self, opcode: u8, outcomes: Vec<ScriptedOutcome>) -> Self {
            self.sequence.push((opcode, outcomes));
            self
        }

        fn opcodes(&self) -> Vec<u8> {
            self.sent.iter().map(opcode_of).collect()
        }
    }

    impl Channel for Scripted {
        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.sent.push(*frame);
            let opcode = opcode_of(frame);
            if let Some((_, outcomes)) = self
                .sequence
                .iter_mut()
                .find(|(code, outcomes)| *code == opcode && !outcomes.is_empty())
            {
                let outcome = if outcomes.len() > 1 {
                    outcomes.remove(0)
                } else {
                    outcomes[0].clone()
                };
                return match outcome {
                    ScriptedOutcome::Answer(reply) => Ok(reply),
                    ScriptedOutcome::Echo => Ok(*frame),
                    ScriptedOutcome::Timeout => Err("timeout".into()),
                };
            }
            match self
                .answers
                .iter()
                .find(|(code, _)| *code == opcode)
                .map(|(_, outcome)| outcome)
            {
                Some(ScriptedOutcome::Answer(reply)) => Ok(*reply),
                Some(ScriptedOutcome::Echo) => Ok(*frame),
                Some(ScriptedOutcome::Timeout) | None => Err("timeout".into()),
            }
        }
    }

    fn answer(opcode: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
        // Deliberately not an echo: the payload makes it differ.
        packet(opcode, payload)
    }

    /// `0x8F` as the HE65 V2 really answers it: first byte `0x59`.
    fn he65_identify() -> [u8; REPORT_LEN] {
        let mut frame = packet(0x8F, &[]);
        frame[0] = 0x59;
        frame[1] = 0x0D;
        frame[7] = 0x00;
        frame
    }

    fn options(opcodes: &[u8]) -> Options {
        Options {
            requests: requests_from_opcodes(opcodes),
            settle_ms: 0,
            gap_ms: 0,
            wait_ms: 50,
            stop_on_deaf: false,
            resume_after_timeout: false,
            resume_wait_ms: 0,
        }
    }

    #[test]
    fn the_allowlist_admits_the_magnetic_reads_and_still_refuses_every_write() {
        // Measured on the board: 0xE5 answers, so the family's magnetic and
        // identity reads are reads.
        for opcode in [0xE5, 0x9C, 0x9E, 0x9B, 0xD0, 0xE6] {
            assert!(
                is_read_opcode(opcode),
                "0x{opcode:02x} tem de estar na allowlist"
            );
            assert!(read_name(opcode).is_some());
        }
        // The refused set the operator relies on: session frames, every
        // SET_* the family documents, the macro/backup writes and the
        // multi-frame pager burst.
        for opcode in [0x01, 0x02, 0x07, 0x09, 0x0C, 0x42] {
            assert!(
                !is_read_opcode(opcode),
                "0x{opcode:02x} é escrita e não pode ser enviada"
            );
        }
        for (opcode, _) in WRITE_OPCODES {
            assert!(!is_read_opcode(*opcode), "0x{opcode:02x} na allowlist");
        }
        assert_eq!(
            refused_writes(&[0xE5, 0x01, 0x9C, 0x07, 0xE6]),
            vec![0x01, 0x07]
        );
        // The default plan carries the new reads, liveness first.
        let default = default_opcodes();
        assert_eq!(default[0], LIVENESS_OPCODE);
        for opcode in [0xE5, 0x9C, 0x9E, 0x9B, 0xD0, 0xE6] {
            assert!(default.contains(&opcode));
        }
    }

    #[test]
    fn an_echo_is_detected_even_though_it_is_not_an_error() {
        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x80, ScriptedOutcome::Echo),
        ]);
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80]));
        assert_eq!(sweep.liveness.outcome, Outcome::Answer);
        assert_eq!(
            sweep.frames[0].outcome,
            Outcome::Answer,
            "0x8F vem da verificação"
        );
        assert_eq!(sweep.frames[1].outcome, Outcome::Echo);
        assert_eq!(sweep.echoes(), 1);
        assert_eq!(sweep.answered(), 1);
        assert!(!sweep.deaf, "um eco isolado não é surdez por omissão");
    }

    #[test]
    fn the_liveness_gate_never_sends_anything_else_when_the_board_is_silent() {
        let mut channel = Scripted::default();
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80, 0x87]));
        assert!(sweep.aborted.is_some());
        assert!(sweep.frames.is_empty());
        assert!(
            channel.sent.iter().all(|frame| opcode_of(frame) == 0x8F),
            "só a verificação foi enviada"
        );
        assert_eq!(sweep.liveness.outcome, Outcome::Timeout);
        assert!(!sweep.deaf, "a porta de vida é outra condição");
    }

    #[test]
    fn a_timeout_records_the_deaf_state_and_stops_sending() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x80, ScriptedOutcome::Answer(answer(0x80, &[0x01]))),
            (0x87, ScriptedOutcome::Timeout),
        ]);
        let opts = options(&[0x8F, 0x80, 0x87, 0x88]);
        let sweep = sweep(&mut channel, &opts);

        assert!(sweep.deaf, "o timeout marca a placa como surda");
        assert_eq!(sweep.deaf_at, Some(0x87));
        assert_eq!(sweep.deaf_events, 1);
        assert_eq!(sweep.resumes, 0);
        let reason = sweep.aborted.as_deref().expect("motivo registrado");
        assert!(reason.contains("0x87"), "motivo: {reason}");
        assert!(reason.contains("replug"), "motivo: {reason}");
        assert!(sweep.frames[2].detail.is_some());
        assert_eq!(sweep.frames.len(), 3, "0x88 nunca é enviado");
        assert_eq!(sweep.timeouts(), 1);
        assert_eq!(sweep.answered(), 2);
        assert!(!channel.opcodes().contains(&0x88));

        let value: serde_json::Value =
            serde_json::from_str(&to_json(0x3151, 0x5030, &sweep, &opts)).expect("JSON válido");
        assert_eq!(value["deaf"], true);
        assert_eq!(value["deafAt"], "87");
        assert_eq!(value["deafEvents"], 1);
        assert!(value["deafMessage"].as_str().unwrap().contains("replug"));
        assert_eq!(value["aborted"], true);
        assert!(value["abortReason"].as_str().unwrap().contains("0x87"));
        assert_eq!(value["frames"][2]["outcome"], "timeout");
        assert!(
            value["frames"][2]["request"]
                .as_str()
                .unwrap()
                .starts_with("87"),
            "o pedido enviado fica registrado: {:?}",
            value["frames"][2]["request"]
        );
    }

    #[test]
    fn resume_after_timeout_continues_when_the_liveness_frame_answers_again() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x88, ScriptedOutcome::Answer(answer(0x88, &[9]))),
        ])
        .with_sequence(0x87, vec![ScriptedOutcome::Timeout, ScriptedOutcome::Echo]);
        let mut opts = options(&[0x8F, 0x87, 0x88]);
        opts.resume_after_timeout = true;
        let sweep = sweep(&mut channel, &opts);

        assert!(!sweep.deaf, "a placa voltou: não termina surda");
        assert_eq!(sweep.resumes, 1);
        assert_eq!(sweep.deaf_events, 1);
        assert_eq!(sweep.deaf_at, Some(0x87));
        assert!(sweep.aborted.is_none());
        // 0x8F (porta), 0x87 (timeout), 0x8F (retomada), 0x88: o plano segue do
        // próximo frame, sem reenviar o que estourou.
        assert_eq!(sweep.frames.len(), 4);
        assert_eq!(channel.opcodes(), vec![0x8F, 0x87, 0x8F, 0x88]);
        assert_eq!(sweep.answered(), 3);
        assert_eq!(sweep.frames[2].opcode, 0x8F, "a sonda de vida foi refeita");
        assert_eq!(sweep.frames[2].outcome, Outcome::Answer);
        assert!(
            sweep.frames[2]
                .detail
                .as_deref()
                .unwrap()
                .contains("voltou"),
            "detalhe: {:?}",
            sweep.frames[2].detail
        );
        assert!(channel.opcodes().contains(&0x88), "o plano continuou");

        let value: serde_json::Value =
            serde_json::from_str(&to_json(0x3151, 0x5030, &sweep, &opts)).expect("JSON válido");
        assert_eq!(value["deaf"], false);
        assert_eq!(value["resumes"], 1);
        assert_eq!(value["deafEvents"], 1);
        assert!(value["deafMessage"].is_null());
        assert_eq!(value["resumeAfterTimeout"], true);
    }

    #[test]
    fn resume_that_never_sees_the_liveness_frame_again_stays_deaf() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut channel = Scripted::new(vec![(
            LIVENESS_OPCODE,
            ScriptedOutcome::Answer(he65_identify()),
        )])
        .with_sequence(
            LIVENESS_OPCODE,
            vec![
                ScriptedOutcome::Answer(he65_identify()),
                ScriptedOutcome::Timeout,
            ],
        )
        .with_sequence(0x87, vec![ScriptedOutcome::Timeout]);
        let mut opts = options(&[0x8F, 0x87, 0x88]);
        opts.resume_after_timeout = true;
        let sweep = sweep(&mut channel, &opts);

        assert!(sweep.deaf);
        assert_eq!(sweep.resumes, 0);
        let reason = sweep.aborted.as_deref().expect("motivo");
        assert!(
            reason.contains("0x87") && reason.contains("0x8F"),
            "{reason}"
        );
        assert!(reason.contains("replug"), "{reason}");
        assert!(!channel.opcodes().contains(&0x88), "nada mais é enviado");
    }

    #[test]
    fn a_frame_with_payload_goes_out_verbatim_and_the_echo_matches_it() {
        let request = parse_frame("e5 07 00").expect("frame válido");
        assert_eq!(request.opcode, 0xE5);
        assert_eq!(&request.frame[..3], &[0xE5, 0x07, 0x00]);

        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0xE5, ScriptedOutcome::Answer(packet(0xE5, &[0xC8, 0x00]))),
            (0x87, ScriptedOutcome::Echo),
        ]);
        let opts = Options::with_requests(vec![
            Request::read(0x8F),
            request.clone(),
            Request::read(0x87),
        ]);
        let sweep = sweep(&mut channel, &opts);

        let sent = sweep.frames[1].request.expect("o pedido foi registrado");
        assert_eq!(&sent[..3], &[0xE5, 0x07, 0x00], "payload enviado como veio");
        assert_eq!(sweep.frames[1].outcome, Outcome::Answer);
        assert_eq!(sweep.frames[2].outcome, Outcome::Echo);
        assert_eq!(sweep.answered(), 2);
    }

    #[test]
    fn a_write_frame_is_refused_without_being_sent() {
        let write = parse_frame("07 01 00").expect("frame válido");
        assert_eq!(write.opcode, 0x07);
        assert!(!write.is_read());

        let mut channel = Scripted::new(vec![(
            LIVENESS_OPCODE,
            ScriptedOutcome::Answer(he65_identify()),
        )]);
        let opts = Options::with_requests(vec![Request::read(0x8F), write]);
        let sweep = sweep(&mut channel, &opts);

        assert_eq!(sweep.frames[1].outcome, Outcome::Refused);
        assert_eq!(sweep.refused(), 1);
        assert_eq!(channel.opcodes(), vec![0x8F], "0x07 nunca saiu");
    }

    #[test]
    fn a_prefixed_frame_is_judged_by_the_opcode_behind_the_aa_header() {
        let read = parse_frame("aa 07 00").expect("frame válido");
        assert_eq!(read.opcode, 0x07, "0xAA é transporte, não o opcode");
        assert!(!read.is_read());

        let magnetic = parse_frame("aa e5 07 00").expect("frame válido");
        assert_eq!(magnetic.opcode, 0xE5);
        assert!(magnetic.is_read());
        assert_eq!(&magnetic.frame[..4], &[0xAA, 0xE5, 0x07, 0x00]);
    }

    #[test]
    fn an_echo_aborts_only_with_stop_on_deaf() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let answers = vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x80, ScriptedOutcome::Echo),
            (0x87, ScriptedOutcome::Answer(answer(0x87, &[1, 2]))),
        ];
        let mut channel = Scripted::new(answers.clone());
        let mut opts = options(&[0x8F, 0x80, 0x87]);
        let continuous = sweep(&mut channel, &opts);
        assert!(continuous.aborted.is_none());
        assert!(!continuous.deaf);
        assert_eq!(continuous.frames.len(), 3);
        assert_eq!(continuous.echoes(), 1);
        assert_eq!(continuous.answered(), 2);

        let mut channel = Scripted::new(answers);
        opts.stop_on_deaf = true;
        let stopped = sweep(&mut channel, &opts);
        let reason = stopped.aborted.as_deref().expect("motivo");
        assert!(reason.contains("0x80"), "{reason}");
        assert!(reason.contains("replug"), "{reason}");
        assert!(
            stopped.deaf,
            "com --stop-on-deaf o eco é a assinatura de surdez"
        );
        assert_eq!(stopped.deaf_at, Some(0x80));
        assert_eq!(stopped.frames.len(), 2);
        assert_eq!(stopped.echoes(), 1);
        assert!(!channel.opcodes().contains(&0x87));
    }

    #[test]
    fn stop_on_deaf_wins_over_resume_after_timeout() {
        // The CLI refuses the pair; the sweep must still never resume under
        // --stop-on-deaf if a caller builds the options directly.
        let mut channel = Scripted::new(vec![(
            LIVENESS_OPCODE,
            ScriptedOutcome::Answer(he65_identify()),
        )])
        .with_sequence(0x87, vec![ScriptedOutcome::Timeout]);
        let mut opts = options(&[0x8F, 0x87, 0x88]);
        opts.stop_on_deaf = true;
        opts.resume_after_timeout = true;
        let sweep = sweep(&mut channel, &opts);
        assert!(sweep.deaf);
        assert_eq!(sweep.resumes, 0);
        assert!(!channel.opcodes().contains(&0x88));
    }

    #[test]
    fn write_opcodes_are_never_sent() {
        assert!(!is_read_opcode(0x07), "SET_LEDPARAM");
        assert!(!is_read_opcode(0x09), "SET page yc500");
        assert!(!is_read_opcode(0x0A), "SET page gen2");
        assert!(!is_read_opcode(0x22), "SET_KEY");
        assert!(!is_read_opcode(0x01), "COMMUNICATION_START");
        assert!(!is_read_opcode(0x02), "COMMUNICATION_END");
        assert!(!is_read_opcode(0xF7), "receiver STATUS");
        assert_eq!(refused_writes(&[0x8F, 0x07, 0x09]), vec![0x07, 0x09]);

        let mut channel = Scripted::new(vec![(
            LIVENESS_OPCODE,
            ScriptedOutcome::Answer(he65_identify()),
        )]);
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x07]));
        assert_eq!(sweep.frames[1].outcome, Outcome::Refused);
        assert_eq!(channel.opcodes(), vec![0x8F], "o 0x07 não foi enviado");
    }

    #[test]
    fn the_liveness_frame_is_not_sent_twice() {
        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x80, ScriptedOutcome::Answer(answer(0x80, &[1]))),
        ]);
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80]));
        assert_eq!(channel.opcodes(), vec![0x8F, 0x80]);
        assert_eq!(sweep.frames[0].opcode, 0x8F);
        assert_eq!(sweep.frames[0].outcome, Outcome::Answer);
    }

    #[test]
    fn the_json_maps_the_opcode_to_its_answer() {
        let mut channel = Scripted::new(vec![
            (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
            (0x80, ScriptedOutcome::Answer(answer(0x80, &[0xAA]))),
            (0x87, ScriptedOutcome::Echo),
        ]);
        let opts = options(&[0x8F, 0x80, 0x87]);
        let sweep = sweep(&mut channel, &opts);
        let text = to_json(0x3151, 0x5030, &sweep, &opts);
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON válido");
        assert_eq!(value["answeredCount"], 2);
        assert_eq!(value["echoes"], 1);
        assert_eq!(value["aborted"], false);
        assert_eq!(value["deaf"], false);
        assert!(value["answered"]["8f"].is_string());
        assert!(value["answered"]["87"].is_null(), "echo não entra no mapa");
        assert_eq!(value["frames"][2]["outcome"], "echo");
        assert!(value["frames"][1]["request"]
            .as_str()
            .unwrap()
            .starts_with("80"));
    }

    #[test]
    fn opcode_lists_accept_commas_and_spaces() {
        assert_eq!(parse_opcodes("01,8f,80").unwrap(), vec![0x01, 0x8F, 0x80]);
        assert_eq!(parse_opcodes("0x8f 0x87").unwrap(), vec![0x8F, 0x87]);
        assert!(parse_opcodes("zz").is_err());
        assert!(parse_opcodes("").is_err());
    }

    #[test]
    fn frames_parse_from_spaced_compact_and_prefixed_hex() {
        assert_eq!(
            parse_frame("e5 07 00").unwrap().frame[..3],
            [0xE5, 0x07, 0x00]
        );
        assert_eq!(parse_frame("e50700").unwrap().opcode, 0xE5);
        assert_eq!(parse_frame("0xe5,0x07").unwrap().opcode, 0xE5);
        assert!(parse_frame("").is_err(), "frame vazio é erro");
        assert!(parse_frame("e").is_err(), "nibble solto é erro");
        assert!(parse_frame("zz").is_err());
        assert!(
            parse_frame(&"00 ".repeat(REPORT_LEN + 1)).is_err(),
            "mais de 64 bytes é erro"
        );
    }
}
