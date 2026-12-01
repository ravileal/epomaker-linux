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
//! 2. **One opcode at a time**, with `--gap-ms` between frames, so a slow
//!    firmware is not buried.
//! 3. **Three outcomes** — `answer`, `echo`, `timeout` — plus `refused` for
//!    opcodes that never leave the process.
//! 4. **Abort.** A timeout aborts unconditionally; `--stop-on-deaf` also aborts
//!    on the echo signature (that is what the HE65 V2 does once deaf: every GET
//!    comes back as our own frame).
//! 5. **Allowlist.** Only read opcodes may be sent. A write opcode is refused
//!    before the device is even opened (see [`refused_writes`]) and, as a
//!    second line of defence, per-opcode inside [`sweep`].
//!
//! The result is a JSON map of what answered, written with `--out` so a failed
//! session still leaves behind evidence.

use std::time::{Duration, Instant};

use epomaker_hid::{op, packet, Transport, REPORT_LEN};

/// The cheap frame the liveness gate uses. Answered by every board seen so far.
pub const LIVENESS_OPCODE: u8 = op::IDENTIFY;

/// Hardcoded read allowlist: catalogue `GET_*` entries below `0xF0` (the
/// receiver owns `0xF0..=0xFF`) plus the named GETs of the codec layer.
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

/// One probed opcode and what came back.
#[derive(Debug, Clone)]
pub struct Frame {
    pub opcode: u8,
    pub name: Option<&'static str>,
    pub outcome: Outcome,
    pub reply: Option<[u8; REPORT_LEN]>,
    pub detail: Option<String>,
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
        }
    }
}

/// A byte channel the sweep can drive. Implemented for the real HID transport
/// and, in tests, by a scripted firmware — that is what makes the abort logic
/// testable without hardware.
pub trait Channel {
    fn exchange(
        &mut self,
        opcode: u8,
        payload: &[u8],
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
        opcode: u8,
        payload: &[u8],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(packet(opcode, payload), settle_ms)
            .map_err(|error| error.to_string())
    }
}

/// Knobs of one sweep.
#[derive(Debug, Clone)]
pub struct Options {
    /// Opcodes to probe, in order. Must already be allowlist-checked by the
    /// caller; [`sweep`] refuses anything else without sending it.
    pub opcodes: Vec<u8>,
    /// How long to wait before reading each reply.
    pub settle_ms: u64,
    /// Quiet time between two frames.
    pub gap_ms: u64,
    /// How long the liveness gate may keep retrying.
    pub wait_ms: u64,
    /// Abort on the echo signature as well as on a timeout.
    pub stop_on_deaf: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            opcodes: default_opcodes(),
            settle_ms: 40,
            gap_ms: 120,
            wait_ms: 30_000,
            stop_on_deaf: false,
        }
    }
}

/// Result of a sweep.
#[derive(Debug, Clone)]
pub struct Sweep {
    pub liveness: Frame,
    pub liveness_attempts: usize,
    /// Frames actually sent (one per probed opcode; refused ones excluded).
    pub frames: Vec<Frame>,
    /// `None` when the sweep reached the end of the list.
    pub aborted: Option<String>,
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

/// Wait for a real answer to the liveness frame, then probe the list.
pub fn sweep(channel: &mut dyn Channel, options: &Options) -> Sweep {
    let request = packet(LIVENESS_OPCODE, &[]);
    let deadline = Instant::now() + Duration::from_millis(options.wait_ms);
    let mut attempts = 0usize;

    let liveness = loop {
        attempts += 1;
        let frame = match channel.exchange(LIVENESS_OPCODE, &[], options.settle_ms) {
            Ok(reply) if reply == request => Frame::new(
                LIVENESS_OPCODE,
                Outcome::Echo,
                Some(reply),
                Some("eco do próprio pedido".into()),
            ),
            Ok(reply) => Frame::new(LIVENESS_OPCODE, Outcome::Answer, Some(reply), None),
            Err(error) => Frame::new(LIVENESS_OPCODE, Outcome::Timeout, None, Some(error)),
        };
        if frame.outcome == Outcome::Answer || Instant::now() >= deadline {
            break frame;
        }
        std::thread::sleep(Duration::from_millis(options.gap_ms.max(1)));
    };

    if liveness.outcome != Outcome::Answer {
        return Sweep {
            liveness,
            liveness_attempts: attempts,
            frames: Vec::new(),
            aborted: Some(
                "a placa não respondeu 0x8F a tempo; nenhum outro opcode foi enviado".to_string(),
            ),
        };
    }

    let mut frames: Vec<Frame> = Vec::new();
    let mut aborted = None;
    let mut consumed_liveness = false;

    for (index, opcode) in options.opcodes.iter().copied().enumerate() {
        if index > 0 || consumed_liveness {
            if options.gap_ms > 0 {
                std::thread::sleep(Duration::from_millis(options.gap_ms));
            }
        }

        if !is_read_opcode(opcode) {
            frames.push(Frame::new(
                opcode,
                Outcome::Refused,
                None,
                Some("não está na allowlist de leitura; nada foi enviado".into()),
            ));
            continue;
        }

        // The liveness gate already sent (and got an answer to) 0x8F.
        if opcode == LIVENESS_OPCODE && !consumed_liveness {
            consumed_liveness = true;
            frames.push(Frame {
                name: read_name(opcode),
                detail: Some(format!(
                    "resposta da verificação inicial ({attempts} tentativa(s))"
                )),
                ..liveness.clone()
            });
            continue;
        }

        let request = packet(opcode, &[]);
        let frame = match channel.exchange(opcode, &[], options.settle_ms) {
            Ok(reply) if reply == request => Frame::new(
                opcode,
                Outcome::Echo,
                Some(reply),
                Some("eco do próprio pedido".into()),
            ),
            Ok(reply) => Frame::new(opcode, Outcome::Answer, Some(reply), None),
            Err(error) => Frame::new(opcode, Outcome::Timeout, None, Some(error)),
        };
        let outcome = frame.outcome;
        frames.push(frame);

        if outcome == Outcome::Timeout {
            aborted = Some(format!(
                "0x{opcode:02x} não respondeu: assinatura de surdez, varredura interrompida"
            ));
            break;
        }
        if outcome == Outcome::Echo && options.stop_on_deaf {
            aborted = Some(format!(
                "0x{opcode:02x} voltou como eco: assinatura de surdez, varredura interrompida"
            ));
            break;
        }
    }

    Sweep {
        liveness,
        liveness_attempts: attempts,
        frames,
        aborted,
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
        let value = u8::from_str_radix(clean, 16)
            .map_err(|_| format!("opcode inválido: {token:?} (hex de 0 a ff)"))?;
        out.push(value);
    }
    if out.is_empty() {
        return Err("lista de opcodes vazia".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A firmware that answers from a script: `(opcode, behaviour)`.
    #[derive(Default)]
    struct Scripted {
        answers: Vec<(u8, ScriptedOutcome)>,
        sent: Vec<u8>,
    }

    enum ScriptedOutcome {
        Answer([u8; REPORT_LEN]),
        Echo,
        Timeout,
    }

    impl Channel for Scripted {
        fn exchange(
            &mut self,
            opcode: u8,
            _payload: &[u8],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.sent.push(opcode);
            match self
                .answers
                .iter()
                .find(|(code, _)| *code == opcode)
                .map(|(_, outcome)| outcome)
            {
                Some(ScriptedOutcome::Answer(reply)) => Ok(*reply),
                Some(ScriptedOutcome::Echo) => Ok(packet(opcode, &[])),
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
            opcodes: opcodes.to_vec(),
            settle_ms: 0,
            gap_ms: 0,
            wait_ms: 50,
            stop_on_deaf: false,
        }
    }

    #[test]
    fn an_echo_is_detected_even_though_it_is_not_an_error() {
        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Echo),
            ],
            sent: Vec::new(),
        };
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
    }

    #[test]
    fn the_liveness_gate_never_sends_anything_else_when_the_board_is_silent() {
        let mut channel = Scripted::default();
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80, 0x87]));
        assert!(sweep.aborted.is_some());
        assert!(sweep.frames.is_empty());
        assert!(
            channel.sent.iter().all(|opcode| *opcode == 0x8F),
            "só a verificação foi enviada"
        );
        assert_eq!(sweep.liveness.outcome, Outcome::Timeout);
    }

    #[test]
    fn a_timeout_aborts_the_sweep_without_stop_on_deaf() {
        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Answer(answer(0x80, &[0x01]))),
                (0x87, ScriptedOutcome::Timeout),
            ],
            sent: Vec::new(),
        };
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80, 0x87, 0x88]));
        assert!(sweep.aborted.as_deref().unwrap().contains("0x87"));
        assert_eq!(sweep.frames.len(), 3, "0x88 nunca é enviado");
        assert_eq!(sweep.timeouts(), 1);
        assert_eq!(sweep.answered(), 2);
        assert!(!channel.sent.contains(&0x88));
    }

    #[test]
    fn an_echo_aborts_only_with_stop_on_deaf() {
        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Echo),
                (0x87, ScriptedOutcome::Answer(answer(0x87, &[1, 2]))),
            ],
            sent: Vec::new(),
        };
        let mut opts = options(&[0x8F, 0x80, 0x87]);
        let continuous = sweep(&mut channel, &opts);
        assert!(continuous.aborted.is_none());
        assert_eq!(continuous.frames.len(), 3);
        assert_eq!(continuous.echoes(), 1);
        assert_eq!(continuous.answered(), 2);

        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Echo),
                (0x87, ScriptedOutcome::Answer(answer(0x87, &[1, 2]))),
            ],
            sent: Vec::new(),
        };
        opts.stop_on_deaf = true;
        let stopped = sweep(&mut channel, &opts);
        assert!(stopped.aborted.as_deref().unwrap().contains("0x80"));
        assert_eq!(stopped.frames.len(), 2);
        assert_eq!(stopped.echoes(), 1);
        assert!(!channel.sent.contains(&0x87));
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

        let mut channel = Scripted {
            answers: vec![(LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify()))],
            sent: Vec::new(),
        };
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x07]));
        assert_eq!(sweep.frames[1].outcome, Outcome::Refused);
        assert_eq!(channel.sent, vec![0x8F], "o 0x07 não foi enviado");
    }

    #[test]
    fn the_liveness_frame_is_not_sent_twice() {
        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Answer(answer(0x80, &[1]))),
            ],
            sent: Vec::new(),
        };
        let sweep = sweep(&mut channel, &options(&[0x8F, 0x80]));
        assert_eq!(channel.sent, vec![0x8F, 0x80]);
        assert_eq!(sweep.frames[0].opcode, 0x8F);
        assert_eq!(sweep.frames[0].outcome, Outcome::Answer);
    }

    #[test]
    fn the_json_maps_the_opcode_to_its_answer() {
        let mut channel = Scripted {
            answers: vec![
                (LIVENESS_OPCODE, ScriptedOutcome::Answer(he65_identify())),
                (0x80, ScriptedOutcome::Answer(answer(0x80, &[0xAA]))),
                (0x87, ScriptedOutcome::Echo),
            ],
            sent: Vec::new(),
        };
        let opts = options(&[0x8F, 0x80, 0x87]);
        let sweep = sweep(&mut channel, &opts);
        let text = to_json(0x3151, 0x5030, &sweep, &opts);
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON válido");
        assert_eq!(value["answeredCount"], 2);
        assert_eq!(value["echoes"], 1);
        assert_eq!(value["aborted"], false);
        assert!(value["answered"]["8f"].is_string());
        assert!(value["answered"]["87"].is_null(), "echo não entra no mapa");
        assert_eq!(value["frames"][2]["outcome"], "echo");
    }

    #[test]
    fn opcode_lists_accept_commas_and_spaces() {
        assert_eq!(parse_opcodes("01,8f,80").unwrap(), vec![0x01, 0x8F, 0x80]);
        assert_eq!(parse_opcodes("0x8f 0x87").unwrap(), vec![0x8F, 0x87]);
        assert!(parse_opcodes("zz").is_err());
        assert!(parse_opcodes("").is_err());
    }
}
