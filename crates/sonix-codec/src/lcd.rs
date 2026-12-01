//! LCD / TFT upload: stream format plus page plan for both families.
//!
//! Family B (AK820 ANSI 800A, Aula F108 Pro) — 240 × 135 RGB565, 4096-byte
//! pages on interface `0xFF68` interrupt EP 3 OUT, ack on EP 4 IN:
//!
//! ```text
//! 04 18                      START            (feature, 0xFF13)
//! 04 72 <slot> pages@8..9    image header     (feature)
//! <4096-byte page>           x page_count     (interrupt OUT)
//! 01 5a 02 00 ...            per-page ack     (interrupt IN, 300 ms)
//! 04 02                      apply            (feature)
//! ```
//!
//! `ai-docs/hid-protocol.md:552-584`, `ai-docs/lcd-upload-investigation.md:298-343`.
//!
//! Family A (web firmware) — 128 × 128 RGB565, 4096-byte chunks over a
//! 4104-byte output report with a bespoke 8-byte header `AA 50 idx total 50 06`
//! (`docs/PROTOCOL.md:161-207`).
//!
//! Sending the 4096-byte pages as control transfers instead of interrupt
//! transfers **crashes the firmware** (`ai-docs/lcd-upload-investigation.md:137-148`);
//! this module only ever asks the transport for interrupt page writes.

use serde::{Deserialize, Serialize};

use crate::ack::{ControlAck, PageAck, WebResponse, TFT_CHUNK_ACK_CMD};
use crate::error::{Error, Result};
use crate::frame::{ControlFrame, PACKET_LEN};
use crate::session::FeatureSession;
use crate::transport::{HidTransport, Pacing};

pub use crate::session::{CMD_COMMIT, CMD_START};

/// Session finish. Not used by the image sequence: the vendor driver sends
/// START, the image header, the pages and `04 02`, with no `04 F0`
/// (`ai-docs/hid-protocol.md:552-559`).
pub use crate::session::CMD_FINISH;

/// Image header command (`04 72`).
///
/// `ai-docs/hid-protocol.md:555` — "`04 72` header … byte[2]=image_number,
/// byte[8-9]=page_count (uint16 LE)".
pub const CMD_IMAGE_HEADER: u8 = 0x72;

/// Size of the frame-delay header that prefixes the pixel stream.
///
/// `ai-docs/hid-protocol.md:528` — "Header (256 bytes): byte[0] = frame count,
/// byte[1..N] = per-frame delay …, rest 0xFF".
pub const LCD_HEADER_BYTES: usize = 256;

/// Page size of the LCD data transport.
///
/// `ai-docs/hid-protocol.md:518` — "Output | 4096 B | Image data pages".
pub const LCD_PAGE_BYTES: usize = 4096;

/// Timeout for one page acknowledgement.
///
/// `ai-docs/lcd-upload-investigation.md:79` — "ReadFile has a **300ms
/// timeout**".
pub const LCD_PAGE_ACK_TIMEOUT_MS: u32 = 300;

/// F108 Pro panel width.
pub const FEATURE_PANEL_WIDTH: u16 = 240;

/// F108 Pro panel height.
pub const FEATURE_PANEL_HEIGHT: u16 = 135;

/// RGB565 bytes per F108 Pro frame: 240 × 135 × 2 = 64 800.
///
/// `ai-docs/hid-protocol.md:530` — "Pixel data (64800 bytes per frame): 240x135
/// RGB565, little-endian".
pub const FEATURE_FRAME_BYTES: usize =
    FEATURE_PANEL_WIDTH as usize * FEATURE_PANEL_HEIGHT as usize * 2;

/// Per-frame delay unit on family B: centiseconds, so `delay_ms / 2`.
///
/// `ai-docs/hid-protocol.md:529` — "per-frame delay (frame_duration_centiseconds
/// / 2, min 1)".
pub const FEATURE_DELAY_UNIT_MS: u16 = 2;

/// `gif_maxframes` from the F108 Pro `config.xml`: 141.
///
/// `ai-docs/lcd-upload-investigation.md:391-397` — "The max safe upload is
/// **141 frames** … a hard limit on the SPI flash layout". Exceeding it
/// overwrote the built-in menu graphics on real hardware.
pub const FEATURE_MAX_FRAMES: usize = 141;

/// AK820 Pro panel width (web firmware).
pub const WEB_TFT_WIDTH: usize = 128;

/// AK820 Pro panel height (web firmware).
pub const WEB_TFT_HEIGHT: usize = 128;

/// RGB565 bytes per web frame: 128 × 128 × 2 = 32 768.
///
/// `docs/PROTOCOL.md:165` — "128 × 128 pixels @ **RGB565 little-endian** = 32
/// 768 bytes/frame".
pub const WEB_TFT_FRAME_BYTES: usize = WEB_TFT_WIDTH * WEB_TFT_HEIGHT * 2;

/// Per-frame delay unit on family A: 5 ms.
///
/// `docs/PROTOCOL.md:220` — "`delay[i] * 5` means the source supplies an integer
/// in 5-ms units".
pub const WEB_TFT_DELAY_UNIT_MS: u16 = 5;

/// `SET_TFT_USER_ANIMATION`.
///
/// `docs/PROTOCOL.md:114` — value 80.
pub const WEB_TFT_CMD: u8 = 80;

/// Per-chunk header size of the web TFT transfer.
///
/// `docs/PROTOCOL.md:185-201` — "Each chunk uses a **bespoke 8-byte header**".
pub const WEB_TFT_CHUNK_HEADER_BYTES: usize = 8;

/// Constant payload-class magic, little-endian `0x0650` at header bytes 6–7.
///
/// `docs/PROTOCOL.md:194-200` — "byte 6 = 0x50 … byte 7 = 0x06 … i.e. constant
/// 0x0650 = 1616 LE u16. **0.7.0-beta shipped 0x064F by mistake**".
pub const WEB_TFT_CHUNK_MAGIC: u16 = 0x0650;

/// Output-report size of the `0xFF67` interface.
///
/// `docs/PROTOCOL.md:203` — "payload = 4104 − 8 (header) = **4096 bytes** per
/// chunk".
pub const WEB_TFT_REPORT_BYTES: u16 = 4104;

/// Command byte the firmware uses to acknowledge each chunk.
///
/// `docs/PROTOCOL.md:205` — "The firmware acks each chunk with cmd 65
/// (`SET_LED_USER_ANIMATION`), not 80."
pub const WEB_TFT_ACK_CMD: u8 = TFT_CHUNK_ACK_CMD;

/// First-chunk ack probe window.
///
/// `docs/PROTOCOL.md:206` — "probes for that ack on the TFT handle after the
/// first chunk (1 s)".
pub const WEB_TFT_ACK_PROBE_MS: u32 = 1000;

/// Per-chunk ack timeout once acks are known to arrive.
pub const WEB_TFT_CHUNK_ACK_MS: u32 = 1500;

/// Fallback pacing between chunks when the device never acks.
///
/// `docs/PROTOCOL.md:206` — "`AK820_TFT_PACE_MS` (default 10 ms)".
pub const WEB_TFT_PACE_MS: u32 = 10;

/// Default destination slot for the family-B image header.
///
/// `docs/MACOS-800A.md:124-127` — "the slot is a parameter: default 1, the CLI
/// takes `--slot 1|2|3`, other values are refused before anything is sent".
pub const DEFAULT_IMAGE_SLOT: u8 = 1;

/// Slots the firmware accepts.
pub const KNOWN_IMAGE_SLOTS: core::ops::RangeInclusive<u8> = 1..=3;

/// One frame: raw RGB565 LE pixels plus the intended display time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdFrame {
    /// `w * h * 2` bytes, RGB565 little-endian, row-major.
    pub pixels: Vec<u8>,
    /// Display time in milliseconds.
    pub delay_ms: u16,
}

impl LcdFrame {
    /// Build a frame.
    pub fn new(pixels: Vec<u8>, delay_ms: u16) -> Self {
        Self { pixels, delay_ms }
    }
}

/// A whole animation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdAnimation {
    /// Frames in playback order.
    pub frames: Vec<LcdFrame>,
}

impl LcdAnimation {
    /// Build, rejecting an empty animation.
    pub fn new(frames: Vec<LcdFrame>) -> Result<Self> {
        if frames.is_empty() {
            return Err(Error::OutOfRange {
                field: "frame count",
                value: 0,
                max: FEATURE_MAX_FRAMES as u32,
            });
        }
        Ok(Self { frames })
    }

    /// Encode the family-B stream: 256-byte header with `/2` delays, then the
    /// pixels, padded with `0xFF` to a whole number of 4096-byte pages.
    ///
    /// `docs/MACOS-800A.md:109-110` — "The byte stream has a 256-byte header,
    /// frame count, all per-frame delays in 2 ms units, RGB565 LE pixels and FF
    /// padding. It has no AA 50 chunk header."
    pub fn encode_feature(&self) -> Result<Vec<u8>> {
        if self.frames.len() > FEATURE_MAX_FRAMES {
            return Err(Error::OutOfRange {
                field: "frame count",
                value: self.frames.len() as u32,
                max: FEATURE_MAX_FRAMES as u32,
            });
        }
        for (i, frame) in self.frames.iter().enumerate() {
            if frame.pixels.len() != FEATURE_FRAME_BYTES {
                return Err(Error::OutOfRange {
                    field: "frame pixel bytes",
                    value: frame.pixels.len() as u32,
                    max: FEATURE_FRAME_BYTES as u32,
                });
            }
            let _ = i;
        }
        let mut out = vec![0xFFu8; LCD_HEADER_BYTES];
        out[0] = self.frames.len() as u8;
        if self.frames.len() == 1 {
            out[1] = 0;
        } else {
            for (i, frame) in self.frames.iter().enumerate() {
                out[i + 1] = (frame.delay_ms / FEATURE_DELAY_UNIT_MS).clamp(1, 255) as u8;
            }
        }
        for frame in &self.frames {
            out.extend_from_slice(&frame.pixels);
        }
        let padded = out.len().div_ceil(LCD_PAGE_BYTES) * LCD_PAGE_BYTES;
        out.resize(padded, 0xFF);
        Ok(out)
    }

    /// Encode the family-A stream: 256-byte header where byte 0 is the frame
    /// count, bytes 1..N are delays in 5 ms units and byte N is the `0x00`
    /// terminator (`docs/PROTOCOL.md:170-182`).
    pub fn encode_web(&self) -> Result<Vec<u8>> {
        if self.frames.len() > u8::MAX as usize {
            return Err(Error::OutOfRange {
                field: "frame count",
                value: self.frames.len() as u32,
                max: u8::MAX as u32,
            });
        }
        for frame in &self.frames {
            if frame.pixels.len() != WEB_TFT_FRAME_BYTES {
                return Err(Error::OutOfRange {
                    field: "frame pixel bytes",
                    value: frame.pixels.len() as u32,
                    max: WEB_TFT_FRAME_BYTES as u32,
                });
            }
        }
        let n = self.frames.len();
        let mut out = vec![0xFFu8; LCD_HEADER_BYTES];
        out[0] = n as u8;
        // Only N-1 transitions carry a delay; the Nth slot is the terminator.
        for i in 0..n.saturating_sub(1) {
            out[i + 1] = (self.frames[i].delay_ms / WEB_TFT_DELAY_UNIT_MS).clamp(1, 255) as u8;
        }
        if n < LCD_HEADER_BYTES {
            out[n] = 0x00;
        }
        for frame in &self.frames {
            out.extend_from_slice(&frame.pixels);
        }
        Ok(out)
    }
}

/// Build the family-B image header (`04 72 <slot>`, page count LE at 8–9).
pub fn image_header_packet(slot: u8, pages: u16) -> Result<ControlFrame> {
    if !KNOWN_IMAGE_SLOTS.contains(&slot) {
        return Err(Error::OutOfRange {
            field: "LCD image slot",
            value: u32::from(slot),
            max: u32::from(*KNOWN_IMAGE_SLOTS.end()),
        });
    }
    Ok(ControlFrame::new(CMD_IMAGE_HEADER, slot, pages))
}

/// One step of a family-B upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LcdStep {
    /// Send a feature packet; `expect_ack` marks the control steps whose reply
    /// must echo the command with status 1.
    Feature {
        /// The 64-byte packet.
        packet: [u8; PACKET_LEN],
        /// Whether to validate the reply.
        expect_ack: bool,
    },
    /// Write one 4096-byte page and wait for its ack.
    Page {
        /// Page index inside the buffer.
        index: u16,
        /// Bytes to write from that page (always 4096 today).
        len: usize,
    },
}

/// A complete family-B upload plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LcdPlan {
    /// Steps in order.
    pub steps: Vec<LcdStep>,
    /// Page count advertised in the image header.
    pub page_count: u16,
    /// Buffer length the plan expects.
    pub buffer_len: usize,
}

impl LcdPlan {
    /// Control packets only, for a dry-run diff against a pcap.
    pub fn feature_packets(&self) -> Vec<[u8; PACKET_LEN]> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                LcdStep::Feature { packet, .. } => Some(*packet),
                LcdStep::Page { .. } => None,
            })
            .collect()
    }

    /// Page steps only.
    pub fn pages(&self) -> Vec<(u16, usize)> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                LcdStep::Page { index, len } => Some((*index, *len)),
                LcdStep::Feature { .. } => None,
            })
            .collect()
    }
}

/// Plan a family-B upload from an already encoded buffer.
///
/// The buffer must be a whole number of pages: [`LcdAnimation::encode_feature`]
/// guarantees that by padding with `0xFF`.
pub fn plan_feature(buffer: &[u8], slot: u8) -> Result<LcdPlan> {
    if buffer.is_empty() || buffer.len() % LCD_PAGE_BYTES != 0 {
        return Err(Error::OutOfRange {
            field: "LCD buffer length (must be a multiple of 4096)",
            value: buffer.len() as u32,
            max: u32::MAX,
        });
    }
    if buffer.len() / LCD_PAGE_BYTES > u16::MAX as usize {
        return Err(Error::OutOfRange {
            field: "LCD page count",
            value: (buffer.len() / LCD_PAGE_BYTES) as u32,
            max: u16::MAX as u32,
        });
    }
    let page_count = (buffer.len() / LCD_PAGE_BYTES) as u16;
    let mut steps = vec![
        LcdStep::Feature {
            packet: ControlFrame::new(CMD_START, 0, 0).into_bytes(),
            expect_ack: true,
        },
        LcdStep::Feature {
            packet: image_header_packet(slot, page_count)?.into_bytes(),
            expect_ack: true,
        },
    ];
    for index in 0..page_count {
        steps.push(LcdStep::Page {
            index,
            len: LCD_PAGE_BYTES,
        });
    }
    steps.push(LcdStep::Feature {
        packet: ControlFrame::new(CMD_COMMIT, 0, 0).into_bytes(),
        expect_ack: true,
    });
    Ok(LcdPlan {
        steps,
        page_count,
        buffer_len: buffer.len(),
    })
}

/// How to treat a missing page acknowledgement.
///
/// The two upstreams disagree: `docs/MACOS-800A.md:106-108` stops the transfer
/// without SAVE, while `pkg/aula/lcd.go:76-78` only warns and continues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckPolicy {
    /// Missing or malformed ack aborts; COMMIT is never sent.
    Strict,
    /// Count the failure and keep going.
    Lenient,
}

/// Outcome of a family-B upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LcdUploadReport {
    /// Pages written.
    pub pages_sent: u16,
    /// Acks accepted.
    pub acks_ok: u16,
    /// Acks missing or malformed (only possible under [`AckPolicy::Lenient`]).
    pub ack_failures: u16,
    /// Control packets written.
    pub feature_packets: usize,
}

/// Run a family-B plan: control packets on the feature endpoint, pages on the
/// interrupt endpoint, ack after every page.
///
/// A page failure under [`AckPolicy::Strict`] returns immediately, which means
/// COMMIT is **not** sent — the image slot is left as it was, and the caller
/// must surface that the animation on screen may be the previous one.
pub fn execute_feature<T: HidTransport>(
    session: &mut FeatureSession<'_, T>,
    plan: &LcdPlan,
    buffer: &[u8],
    policy: AckPolicy,
) -> Result<LcdUploadReport> {
    if buffer.len() < plan.buffer_len {
        return Err(Error::ShortBuffer {
            needed: plan.buffer_len,
            got: buffer.len(),
        });
    }
    let mut report = LcdUploadReport {
        pages_sent: 0,
        acks_ok: 0,
        ack_failures: 0,
        feature_packets: 0,
    };
    let ack_timeout = session.pacing().page_ack_ms;

    for step in &plan.steps {
        match step {
            LcdStep::Feature { packet, expect_ack } => {
                let reply = session.exchange(packet)?;
                report.feature_packets += 1;
                if *expect_ack {
                    ControlAck::parse(&reply)?.require(packet[1])?;
                }
            }
            LcdStep::Page { index, len } => {
                let start = usize::from(*index) * LCD_PAGE_BYTES;
                let end = start + len;
                if end > buffer.len() {
                    return Err(Error::ShortBuffer {
                        needed: end,
                        got: buffer.len(),
                    });
                }
                session.transport_mut().write_interrupt_page(&buffer[start..end])?;
                let mut raw = [0u8; PACKET_LEN];
                let n = session
                    .transport_mut()
                    .read_interrupt_ack(&mut raw, ack_timeout)?;
                match PageAck::parse(&raw[..n.min(PACKET_LEN)]) {
                    Ok(ack) if ack.is_ok() => {
                        report.pages_sent += 1;
                        report.acks_ok += 1;
                    }
                    _ => {
                        report.ack_failures += 1;
                        if policy == AckPolicy::Strict {
                            return Err(Error::BadAck(format!(
                                "no valid acknowledgement for page {}",
                                *index + 1
                            )));
                        }
                        report.pages_sent += 1;
                    }
                }
            }
        }
    }
    Ok(report)
}

/// One chunk of a family-A TFT upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebTftChunk {
    /// Chunk index, 0-based.
    pub index: u16,
    /// Payload length (last chunk is short).
    pub len: usize,
    /// The bespoke 8-byte header.
    pub header: [u8; WEB_TFT_CHUNK_HEADER_BYTES],
}

/// A family-A TFT upload plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebTftPlan {
    /// Chunks in order.
    pub chunks: Vec<WebTftChunk>,
    /// Total encoded stream length.
    pub total_bytes: usize,
}

/// Build the bespoke 8-byte chunk header.
///
/// `docs/PROTOCOL.md:187-200`:
/// ```text
/// 0 = 0xAA, 1 = 0x50, 2..4 = chunkIndex LE, 4..6 = totalChunks LE,
/// 6 = 0x50, 7 = 0x06
/// ```
pub fn web_chunk_header(index: u16, total: u16) -> [u8; WEB_TFT_CHUNK_HEADER_BYTES] {
    let idx = index.to_le_bytes();
    let tot = total.to_le_bytes();
    let magic = WEB_TFT_CHUNK_MAGIC.to_le_bytes();
    [
        0xAA,
        WEB_TFT_CMD,
        idx[0],
        idx[1],
        tot[0],
        tot[1],
        magic[0],
        magic[1],
    ]
}

/// Plan a family-A upload. The stream must already be encoded
/// ([`LcdAnimation::encode_web`]); chunks are 4096 bytes because the 4104-byte
/// output report spends 8 on the header.
pub fn plan_web(stream: &[u8]) -> Result<WebTftPlan> {
    if stream.is_empty() {
        return Err(Error::OutOfRange {
            field: "TFT stream length",
            value: 0,
            max: u16::MAX as u32,
        });
    }
    let payload_per_chunk = usize::from(WEB_TFT_REPORT_BYTES) - WEB_TFT_CHUNK_HEADER_BYTES;
    let total = stream.len().div_ceil(payload_per_chunk);
    if total > u16::MAX as usize {
        return Err(Error::OutOfRange {
            field: "TFT chunk count",
            value: total as u32,
            max: u16::MAX as u32,
        });
    }
    let chunks = stream
        .chunks(payload_per_chunk)
        .enumerate()
        .map(|(i, chunk)| WebTftChunk {
            index: i as u16,
            len: chunk.len(),
            header: web_chunk_header(i as u16, total as u16),
        })
        .collect();
    Ok(WebTftPlan {
        chunks,
        total_bytes: stream.len(),
    })
}

/// Outcome of a family-A upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebTftReport {
    /// Chunks written.
    pub chunks_sent: u16,
    /// Acks recognised as a `cmd 65` response.
    pub acks_ok: u16,
}

/// Run a family-A plan: one output report per chunk (header + payload) on the
/// `0xFF67` interface, optionally waiting for the `cmd 65` ack after each.
pub fn execute_web<T: HidTransport>(
    transport: &mut T,
    plan: &WebTftPlan,
    stream: &[u8],
    pacing: &Pacing,
    expect_ack: bool,
) -> Result<WebTftReport> {
    let mut report = WebTftReport {
        chunks_sent: 0,
        acks_ok: 0,
    };
    let mut offset = 0usize;
    for chunk in &plan.chunks {
        let payload = &stream[offset..offset + chunk.len];
        let mut report_bytes = vec![0u8; WEB_TFT_REPORT_BYTES as usize];
        report_bytes[..WEB_TFT_CHUNK_HEADER_BYTES].copy_from_slice(&chunk.header);
        report_bytes[WEB_TFT_CHUNK_HEADER_BYTES..WEB_TFT_CHUNK_HEADER_BYTES + chunk.len]
            .copy_from_slice(payload);
        transport.write_output_report(&report_bytes)?;
        report.chunks_sent += 1;
        offset += chunk.len;

        if expect_ack {
            let mut raw = [0u8; PACKET_LEN];
            let timeout = if chunk.index == 0 {
                WEB_TFT_ACK_PROBE_MS
            } else {
                WEB_TFT_CHUNK_ACK_MS
            };
            let n = transport.read_interrupt_ack(&mut raw, timeout)?;
            let response = WebResponse::parse(&raw[..n.min(PACKET_LEN)])?;
            if response.command != WEB_TFT_ACK_CMD {
                return Err(Error::BadAck(format!(
                    "expected cmd {WEB_TFT_ACK_CMD} for TFT chunk {}, got {}",
                    chunk.index, response.command
                )));
            }
            report.acks_ok += 1;
        } else if pacing.chunk_pace_ms > 0 {
            transport.sleep_ms(pacing.chunk_pace_ms);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::HidTransport;
    use std::collections::VecDeque;

    fn ack(command: u8) -> [u8; PACKET_LEN] {
        let mut r = [0u8; PACKET_LEN];
        r[0] = 0x04;
        r[1] = command;
        r[3] = 0x01;
        r
    }

    #[derive(Default)]
    struct LcdMock {
        written: Vec<[u8; PACKET_LEN]>,
        pages: Vec<Vec<u8>>,
        acks: VecDeque<Vec<u8>>,
        page_ack_timeout: Option<u32>,
        fail_pages: Vec<usize>,
        delays: Vec<u32>,
    }

    impl HidTransport for LcdMock {
        fn set_feature_report(&mut self, report: &[u8]) -> Result<()> {
            let mut p = [0u8; PACKET_LEN];
            p.copy_from_slice(&report[..PACKET_LEN]);
            self.written.push(p);
            Ok(())
        }
        fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize> {
            let last = *self.written.last().unwrap();
            let reply = ack(last[1]);
            buf[..PACKET_LEN].copy_from_slice(&reply);
            Ok(PACKET_LEN)
        }
        fn write_interrupt_page(&mut self, page: &[u8]) -> Result<()> {
            self.pages.push(page.to_vec());
            Ok(())
        }
        fn read_interrupt_ack(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize> {
            self.page_ack_timeout = Some(timeout_ms);
            let index = self.pages.len() - 1;
            let reply = if self.fail_pages.contains(&index) {
                vec![0u8; PACKET_LEN]
            } else {
                self.acks
                    .pop_front()
                    .unwrap_or_else(|| vec![0x01, 0x5A, 0x02, 0x00])
            };
            let n = reply.len().min(PACKET_LEN);
            buf[..n].copy_from_slice(&reply[..n]);
            Ok(n)
        }
        fn sleep_ms(&mut self, ms: u32) {
            self.delays.push(ms);
        }
    }

    fn frame_240x135(delay_ms: u16) -> LcdFrame {
        LcdFrame::new(vec![0xAB; FEATURE_FRAME_BYTES], delay_ms)
    }

    fn frame_128x128(delay_ms: u16) -> LcdFrame {
        LcdFrame::new(vec![0xCD; WEB_TFT_FRAME_BYTES], delay_ms)
    }

    #[test]
    fn one_feature_frame_is_sixteen_pages() {
        let anim = LcdAnimation::new(vec![frame_240x135(100)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        assert_eq!(stream.len(), 65536);
        assert_eq!(stream.len() / LCD_PAGE_BYTES, 16);
        assert_eq!(stream[0], 1, "frame count");
        assert_eq!(stream[1], 0, "single frame carries no delay");
        assert!(stream[2..LCD_HEADER_BYTES].iter().all(|&b| b == 0xFF));
        assert_eq!(stream[LCD_HEADER_BYTES], 0xAB);
        assert!(stream[256 + FEATURE_FRAME_BYTES..].iter().all(|&b| b == 0xFF));
    }

    #[test]
    fn two_feature_frames_encode_centisecond_delays() {
        let anim =
            LcdAnimation::new(vec![frame_240x135(100), frame_240x135(40)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        assert_eq!(stream[0], 2);
        assert_eq!(stream[1], 50, "100 ms / 2");
        assert_eq!(stream[2], 20, "40 ms / 2");
        assert_eq!(stream[3], 0xFF);
        assert_eq!(stream.len(), 131072);
    }

    #[test]
    fn feature_frame_count_is_capped_at_the_flash_limit() {
        let frames = (0..142).map(|_| frame_240x135(10)).collect();
        let anim = LcdAnimation::new(frames).unwrap();
        assert_eq!(
            anim.encode_feature(),
            Err(Error::OutOfRange {
                field: "frame count",
                value: 142,
                max: 141
            })
        );
    }

    #[test]
    fn wrong_pixel_size_is_refused_for_both_panels() {
        let anim = LcdAnimation::new(vec![LcdFrame::new(vec![0; 100], 10)]).unwrap();
        assert!(anim.encode_feature().is_err());
        assert!(anim.encode_web().is_err());
    }

    #[test]
    fn feature_plan_orders_start_header_pages_commit() {
        let anim = LcdAnimation::new(vec![frame_240x135(100)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        let plan = plan_feature(&stream, 1).unwrap();
        assert_eq!(plan.page_count, 16);
        let packets = plan.feature_packets();
        assert_eq!(packets.len(), 3);
        assert_eq!(&packets[0][..3], &[0x04, 0x18, 0x00]);
        assert_eq!(&packets[1][..3], &[0x04, 0x72, 0x01], "slot 1");
        assert_eq!(&packets[1][8..10], &[0x10, 0x00], "16 pages LE");
        assert_eq!(&packets[2][..3], &[0x04, 0x02, 0x00]);
        assert_eq!(plan.pages().len(), 16);
        assert_eq!(plan.pages()[0], (0, LCD_PAGE_BYTES));
    }

    #[test]
    fn plan_refuses_unaligned_buffers_and_unknown_slots() {
        assert!(plan_feature(&[0u8; 100], 1).is_err());
        assert!(plan_feature(&[], 1).is_err());
        let ok = vec![0u8; LCD_PAGE_BYTES];
        assert_eq!(
            plan_feature(&ok, 0),
            Err(Error::OutOfRange {
                field: "LCD image slot",
                value: 0,
                max: 3
            })
        );
        assert!(plan_feature(&ok, 3).is_ok());
    }

    #[test]
    fn execute_writes_three_feature_packets_sixteen_pages_and_acks() {
        let anim = LcdAnimation::new(vec![frame_240x135(100)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        let plan = plan_feature(&stream, 1).unwrap();
        let mut mock = LcdMock::default();
        let mut session = FeatureSession::new(&mut mock, Pacing::FEATURE_VENDOR);
        let report = execute_feature(&mut session, &plan, &stream, AckPolicy::Strict).unwrap();
        assert_eq!(report.pages_sent, 16);
        assert_eq!(report.acks_ok, 16);
        assert_eq!(report.feature_packets, 3);
        assert_eq!(session.transport_mut().pages.len(), 16);
        assert_eq!(session.transport_mut().pages[0].len(), 4096);
        assert_eq!(session.transport_mut().page_ack_timeout, Some(300));
        assert_eq!(session.transport_mut().written.len(), 3);
    }

    #[test]
    fn missing_ack_aborts_before_commit_under_strict_policy() {
        let anim = LcdAnimation::new(vec![frame_240x135(100)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        let plan = plan_feature(&stream, 1).unwrap();
        let mut mock = LcdMock {
            fail_pages: vec![2],
            ..LcdMock::default()
        };
        let mut session = FeatureSession::new(&mut mock, Pacing::FEATURE_VENDOR);
        let err = execute_feature(&mut session, &plan, &stream, AckPolicy::Strict).unwrap_err();
        assert!(matches!(err, Error::BadAck(_)));
        let written = &session.transport_mut().written;
        let last = written.last().unwrap();
        assert_eq!(last[1], CMD_IMAGE_HEADER, "COMMIT must not be sent");
        assert_eq!(session.transport_mut().pages.len(), 3);
    }

    #[test]
    fn missing_ack_is_only_counted_under_lenient_policy() {
        let anim = LcdAnimation::new(vec![frame_240x135(100)]).unwrap();
        let stream = anim.encode_feature().unwrap();
        let plan = plan_feature(&stream, 1).unwrap();
        let mut mock = LcdMock {
            fail_pages: vec![1],
            ..LcdMock::default()
        };
        let mut session = FeatureSession::new(&mut mock, Pacing::FEATURE_VENDOR);
        let report = execute_feature(&mut session, &plan, &stream, AckPolicy::Lenient).unwrap();
        assert_eq!(report.acks_ok, 15);
        assert_eq!(report.ack_failures, 1);
        assert_eq!(report.pages_sent, 16);
    }

    #[test]
    fn web_stream_header_uses_five_ms_units_and_a_terminator() {
        let anim = LcdAnimation::new(vec![frame_128x128(100), frame_128x128(250)]).unwrap();
        let stream = anim.encode_web().unwrap();
        assert_eq!(stream.len(), LCD_HEADER_BYTES + 2 * WEB_TFT_FRAME_BYTES);
        assert_eq!(stream[0], 2);
        assert_eq!(stream[1], 20, "100 ms / 5");
        assert_eq!(stream[2], 0, "Nth slot is the terminator");
        assert_eq!(stream[3], 0xFF);
        assert_eq!(stream[LCD_HEADER_BYTES], 0xCD);
    }

    #[test]
    fn web_chunk_header_matches_the_documented_bytes() {
        assert_eq!(
            web_chunk_header(0, 17),
            [0xAA, 0x50, 0x00, 0x00, 0x11, 0x00, 0x50, 0x06]
        );
        assert_eq!(
            web_chunk_header(5, 17),
            [0xAA, 0x50, 0x05, 0x00, 0x11, 0x00, 0x50, 0x06]
        );
        // 0x0650 little-endian at bytes 6-7; the 0.7.0-beta bug shipped 0x064F.
        assert_eq!(&web_chunk_header(0, 1)[6..8], &[0x50, 0x06]);
    }

    #[test]
    fn web_plan_chunks_at_4096_and_page_boundary_holds() {
        let one = vec![0u8; 4096];
        assert_eq!(plan_web(&one).unwrap().chunks.len(), 1);
        let over = vec![0u8; 4097];
        assert_eq!(plan_web(&over).unwrap().chunks.len(), 2);
        let anim = LcdAnimation::new(vec![frame_128x128(100)]).unwrap();
        let stream = anim.encode_web().unwrap();
        assert_eq!(stream.len(), 33024);
        let plan = plan_web(&stream).unwrap();
        assert_eq!(plan.chunks.len(), 9);
        assert_eq!(plan.chunks[8].len, 33024 - 8 * 4096);
    }

    #[test]
    fn execute_web_sends_header_and_payload_then_reads_cmd_65() {
        #[derive(Default)]
        struct Out(Vec<Vec<u8>>, Vec<u32>);
        impl HidTransport for Out {
            fn set_feature_report(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn get_feature_report(&mut self, _: &mut [u8]) -> Result<usize> {
                Ok(PACKET_LEN)
            }
            fn write_output_report(&mut self, report: &[u8]) -> Result<()> {
                assert_eq!(report.len(), 4104);
                self.0.push(report.to_vec());
                Ok(())
            }
            fn read_interrupt_ack(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize> {
                self.1.push(timeout_ms);
                let mut r = [0u8; PACKET_LEN];
                r[0] = 0x55;
                r[1] = 65;
                buf[..PACKET_LEN].copy_from_slice(&r);
                Ok(PACKET_LEN)
            }
            fn sleep_ms(&mut self, _: u32) {}
        }

        let anim = LcdAnimation::new(vec![frame_128x128(100)]).unwrap();
        let stream = anim.encode_web().unwrap();
        let plan = plan_web(&stream).unwrap();
        let mut out = Out::default();
        let report = execute_web(&mut out, &plan, &stream, &Pacing::WEB, true).unwrap();
        assert_eq!(report.chunks_sent, 9);
        assert_eq!(report.acks_ok, 9);
        assert_eq!(out.0.len(), 9);
        assert_eq!(&out.0[0][..8], &[0xAA, 0x50, 0, 0, 9, 0, 0x50, 0x06]);
        assert_eq!(out.1[0], WEB_TFT_ACK_PROBE_MS);
        assert_eq!(out.1[1], WEB_TFT_CHUNK_ACK_MS);
    }

    #[test]
    fn execute_web_refuses_a_wrong_ack_command() {
        #[derive(Default)]
        struct Wrong;
        impl HidTransport for Wrong {
            fn set_feature_report(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn get_feature_report(&mut self, _: &mut [u8]) -> Result<usize> {
                Ok(PACKET_LEN)
            }
            fn write_output_report(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn read_interrupt_ack(&mut self, buf: &mut [u8], _: u32) -> Result<usize> {
                let mut r = [0u8; PACKET_LEN];
                r[0] = 0x55;
                r[1] = 80;
                buf[..PACKET_LEN].copy_from_slice(&r);
                Ok(PACKET_LEN)
            }
            fn sleep_ms(&mut self, _: u32) {}
        }
        let stream = vec![0u8; 4096];
        let plan = plan_web(&stream).unwrap();
        let mut t = Wrong;
        assert!(matches!(
            execute_web(&mut t, &plan, &stream, &Pacing::WEB, true),
            Err(Error::BadAck(_))
        ));
    }

    #[test]
    fn panel_constants_match_the_two_upstreams() {
        assert_eq!(FEATURE_FRAME_BYTES, 64800);
        assert_eq!(WEB_TFT_FRAME_BYTES, 32768);
        assert_eq!(LCD_PAGE_BYTES, 4096);
        assert_eq!(WEB_TFT_REPORT_BYTES - WEB_TFT_CHUNK_HEADER_BYTES as u16, 4096);
        assert_eq!(WEB_TFT_ACK_CMD, 65);
        assert_eq!(FEATURE_MAX_FRAMES, 141);
        assert_eq!(DEFAULT_IMAGE_SLOT, 1);
    }
}
