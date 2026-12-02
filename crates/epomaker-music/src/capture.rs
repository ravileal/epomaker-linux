//! Monitor capture, callable as a one-shot command.
//!
//! There is deliberately **no resident service**: [`run_capture`] opens the
//! sink monitor, pushes frames to the callback and returns when the stream
//! ends (device removed, server gone, or the frame/duration limit set in
//! [`CaptureConfig`] is reached). The CLI kills the process with Ctrl-C, which
//! is the normal way to stop a stream — same lifetime model as `parec`.
//!
//! # Backends
//!
//! The reference implementation of monitor capture on this machine is
//! `parec`, which is a thin wrapper around `libpulse-simple`. This crate
//! therefore links `libpulse-simple` directly (lowest latency, no subprocess,
//! no pipe copy) and keeps the `parec` binary as a runtime fallback:
//!
//! 1. `Backend::Pulse` — native `pa_simple` stream against
//!    `$PULSE_SERVER` / `$XDG_RUNTIME_DIR/pulse/native` (this is what
//!    `pipewire-pulse` serves).
//! 2. `Backend::Parec` — spawn `parec --raw --format=float32le`, used when the
//!    native socket is missing (remote box, no libpulse at runtime, container
//!    with only the client tools installed).
//!
//! [`Backend::Auto`] (the default) probes the socket and the `parec` binary at
//! runtime: socket present → native, otherwise `parec`, and if the native open
//! fails anyway it retries with `parec` before giving up.
//!
//! `cpal` was considered and rejected for this machine: its Linux host speaks
//! ALSA, and an ALSA `default` capture is the microphone, not the sink
//! monitor; capturing the monitor through cpal needs the `pulse` ALSA plugin
//! plus `PULSE_SOURCE` set in the environment, which is just libpulse with
//! extra steps and worse latency.
//!
//! # Device names
//!
//! `device` is a Pulse source name. `"@DEFAULT_MONITOR@"` (the default) means
//! "monitor of the current default sink", resolved by the sound server.
//! Explicit names look like `alsa_output.pci-0000_09_00.4.analog-stereo.monitor`;
//! list them with `pactl list short sources`.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use crate::analysis::{downmix, AnalysisParams, Analyzer, BAND_COUNT};
use crate::error::Error;
use crate::frame::{Frame, FRAME_LEN};

/// Special Pulse source name resolved to the default sink's monitor.
pub const DEFAULT_MONITOR: &str = "@DEFAULT_MONITOR@";

/// Capture backend selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Probe at runtime: native libpulse if the socket exists, else `parec`.
    Auto,
    /// Force the native `libpulse-simple` stream.
    Pulse,
    /// Force the `parec` subprocess.
    Parec,
}

impl Backend {
    /// What [`Backend::Auto`] would choose right now, without opening a stream.
    pub fn detect() -> Backend {
        if pulse_socket().is_some() {
            Backend::Pulse
        } else if parec_binary().is_some() {
            Backend::Parec
        } else {
            Backend::Auto
        }
    }

    /// Human-readable name for logs.
    pub fn as_str(&self) -> &'static str {
        match self {
            Backend::Auto => "auto",
            Backend::Pulse => "pulse",
            Backend::Parec => "parec",
        }
    }
}

/// Where the native backend looks for the sound server.
pub fn pulse_socket() -> Option<PathBuf> {
    if let Ok(server) = std::env::var("PULSE_SERVER") {
        // unix:/path, or a plain path
        let path = server.strip_prefix("unix:").unwrap_or(&server);
        if !path.is_empty() && !path.starts_with('{') {
            if let Some(rest) = path.strip_prefix("unix:path=") {
                return Some(PathBuf::from(rest));
            }
            return Some(PathBuf::from(path));
        }
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let candidate = PathBuf::from(runtime).join("pulse/native");
    candidate.exists().then_some(candidate)
}

/// Path of the `parec` binary if it is on `PATH`.
pub fn parec_binary() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("parec"))
        .find(|candidate| candidate.is_file())
}

/// Capture geometry and stream options.
#[derive(Clone, Debug)]
pub struct CaptureConfig {
    /// Pulse source name; use [`DEFAULT_MONITOR`] for the default sink monitor.
    pub device: String,
    /// Backend preference.
    pub backend: Backend,
    /// Sample rate requested from the server (the server resamples).
    pub sample_rate: u32,
    /// Channels requested; the analyser averages them down to mono.
    pub channels: usize,
    /// Samples between frames. 1024 at 48 kHz = 21.3 ms = 46.9 fps.
    pub hop: usize,
    /// FFT length. 2048 with hop 1024 gives 50 % overlap.
    pub fft_size: usize,
    /// First band edge in Hz.
    pub band_low_hz: u32,
    /// Last band edge in Hz.
    pub band_high_hz: u32,
    /// Stop after this many frames (None = run until the stream ends).
    pub max_frames: Option<u64>,
    /// Stop after this much wall time (None = no limit).
    pub max_duration: Option<Duration>,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        let params = AnalysisParams::default();
        Self {
            device: DEFAULT_MONITOR.to_string(),
            backend: Backend::Auto,
            sample_rate: params.sample_rate,
            channels: 1,
            hop: params.hop,
            fft_size: params.fft_size,
            band_low_hz: params.band_low_hz,
            band_high_hz: params.band_high_hz,
            max_frames: None,
            max_duration: None,
        }
    }
}

impl CaptureConfig {
    /// Config for one device with the default geometry.
    pub fn for_device(device: impl Into<String>) -> Self {
        Self {
            device: device.into(),
            ..Self::default()
        }
    }

    /// Analyse geometry implied by this config.
    pub fn analysis_params(&self) -> AnalysisParams {
        AnalysisParams {
            sample_rate: self.sample_rate,
            fft_size: self.fft_size,
            hop: self.hop,
            band_low_hz: self.band_low_hz,
            band_high_hz: self.band_high_hz,
        }
    }
}

/// What a capture run actually did.
#[derive(Clone, Debug, Default)]
pub struct CaptureStats {
    /// Frames handed to the callback.
    pub frames: u64,
    /// Blocks read from the server (≥ frames once the FFT has warmed up).
    pub blocks_read: u64,
    /// Backend that was actually opened (`"pulse"` or `"parec"`).
    pub backend: String,
    /// Source name used.
    pub device: String,
    /// Sample rate of the stream.
    pub sample_rate: u32,
    /// Hop in samples.
    pub hop: usize,
    /// Wall-clock time of the run.
    pub elapsed: Duration,
    /// Audio time processed (`blocks * hop / rate`).
    pub audio_seconds: f64,
    /// Emitted frames divided by wall time.
    pub frames_per_second: f64,
    /// Mean time blocked in `read` per block.
    pub mean_read: Duration,
    /// Mean time spent analysing a block and calling back.
    pub mean_process: Duration,
    /// 99th percentile of the per-block processing time.
    pub p99_process: Duration,
    /// Slowest single block (analysis + callback).
    pub max_process: Duration,
}

/// Run capture with the default config, emitting one 64-byte frame per hop.
///
/// Returns when the stream ends or fails. This is the whole "command" API:
/// open, feed the callback, exit — nothing stays resident.
pub fn run_capture(
    device: &str,
    callback: impl FnMut(&[u8; FRAME_LEN]),
) -> Result<CaptureStats, Error> {
    run_capture_with(&CaptureConfig::for_device(device), callback)
}

/// Run capture with an explicit config (limits, geometry, backend).
pub fn run_capture_with(
    config: &CaptureConfig,
    mut callback: impl FnMut(&[u8; FRAME_LEN]),
) -> Result<CaptureStats, Error> {
    let mut source = open_source(config)?;
    let mut analyzer = Analyzer::new(config.analysis_params())?;

    let mut stats = CaptureStats {
        backend: source.label(),
        device: config.device.clone(),
        sample_rate: config.sample_rate,
        hop: config.hop,
        ..CaptureStats::default()
    };

    let block_samples = config.hop * config.channels;
    let mut raw = vec![0.0f32; block_samples];
    let mut process_times: Vec<u32> = Vec::new();
    let started = Instant::now();
    let mut read_total = Duration::ZERO;
    let mut process_total = Duration::ZERO;
    let mut frames_out = 0u64;

    loop {
        if let Some(limit) = config.max_frames {
            if frames_out >= limit {
                break;
            }
        }
        if let Some(limit) = config.max_duration {
            if started.elapsed() >= limit {
                break;
            }
        }

        let read_start = Instant::now();
        source.read_block(&mut raw)?;
        let read_time = read_start.elapsed();
        stats.blocks_read += 1;
        read_total += read_time;

        let mono = downmix(&raw, config.channels);
        let process_start = Instant::now();
        let mut emitted = 0u64;
        analyzer.push_mono(&mono, |analysis| {
            let bytes = Frame::from_levels(&analysis.levels);
            callback(&bytes);
            emitted += 1;
        });
        let process_time = process_start.elapsed();
        process_total += process_time;
        process_times.push(process_time.as_micros().min(u128::from(u32::MAX)) as u32);
        frames_out += emitted;
    }

    stats.frames = frames_out;
    stats.elapsed = started.elapsed();
    stats.audio_seconds = stats.blocks_read as f64 * config.hop as f64 / config.sample_rate as f64;
    stats.frames_per_second = if stats.elapsed.as_secs_f64() > 0.0 {
        frames_out as f64 / stats.elapsed.as_secs_f64()
    } else {
        0.0
    };
    if stats.blocks_read > 0 {
        stats.mean_read = read_total / stats.blocks_read as u32;
        stats.mean_process = process_total / stats.blocks_read as u32;
    }
    if !process_times.is_empty() {
        process_times.sort_unstable();
        let idx = ((process_times.len() as f64 * 0.99).ceil() as usize)
            .saturating_sub(1)
            .min(process_times.len() - 1);
        stats.p99_process = Duration::from_micros(process_times[idx] as u64);
        stats.max_process = Duration::from_micros(*process_times.last().unwrap() as u64);
    }
    Ok(stats)
}

/// One block of interleaved f32 samples.
trait BlockSource {
    fn label(&self) -> String;
    fn read_block(&mut self, out: &mut [f32]) -> Result<(), Error>;
}

fn open_source(config: &CaptureConfig) -> Result<Box<dyn BlockSource>, Error> {
    let device = if config.device.trim().is_empty() {
        DEFAULT_MONITOR
    } else {
        config.device.as_str()
    };
    match config.backend {
        Backend::Pulse => open_pulse(config, device),
        Backend::Parec => open_parec(config, device),
        Backend::Auto => match open_pulse(config, device) {
            Ok(source) => Ok(source),
            Err(pulse_err) => open_parec(config, device).map_err(|parec_err| Error::NoBackend {
                native_note: if cfg!(feature = "pulse") {
                    ""
                } else {
                    " (não compilado)"
                },
                detail: format!("pulse: {pulse_err}; parec: {parec_err}"),
            }),
        },
    }
}

#[cfg(feature = "pulse")]
fn open_pulse(config: &CaptureConfig, device: &str) -> Result<Box<dyn BlockSource>, Error> {
    use libpulse_binding::def::BufferAttr;
    use libpulse_binding::sample::{Format, Spec};
    use libpulse_binding::stream::Direction;
    use libpulse_simple_binding::Simple;

    if device != DEFAULT_MONITOR && device.starts_with('@') {
        return Err(Error::Pulse(format!("unsupported special source {device}")));
    }
    let spec = Spec {
        format: Format::F32le,
        channels: config.channels as u8,
        rate: config.sample_rate,
    };
    if !spec.is_valid() {
        return Err(Error::Pulse("invalid sample spec".into()));
    }
    // Ask for one hop per fragment: pa_simple_read then returns exactly the
    // samples of one frame, keeping the buffering at ~21 ms.
    let fragsize = (config.hop * config.channels * std::mem::size_of::<f32>()) as u32;
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize,
    };
    let simple = Simple::new(
        None,
        "epomaker-music",
        Direction::Record,
        Some(device),
        "epomaker rhythm frames",
        &spec,
        None,
        Some(&attr),
    )
    .map_err(|e| Error::Pulse(format!("{e:?}")))?;

    Ok(Box::new(PulseSource {
        simple,
        bytes: vec![0u8; fragsize as usize],
    }))
}

#[cfg(not(feature = "pulse"))]
fn open_pulse(_config: &CaptureConfig, _device: &str) -> Result<Box<dyn BlockSource>, Error> {
    Err(Error::Pulse(
        "built without the `pulse` feature".to_string(),
    ))
}

#[cfg(feature = "pulse")]
struct PulseSource {
    simple: libpulse_simple_binding::Simple,
    bytes: Vec<u8>,
}

#[cfg(feature = "pulse")]
impl BlockSource for PulseSource {
    fn label(&self) -> String {
        "pulse".to_string()
    }

    fn read_block(&mut self, out: &mut [f32]) -> Result<(), Error> {
        self.simple
            .read(&mut self.bytes)
            .map_err(|e| Error::Pulse(format!("{e:?}")))?;
        decode_f32le(&self.bytes, out);
        Ok(())
    }
}

/// Decode little-endian f32 samples without any intermediate allocation.
fn decode_f32le(bytes: &[u8], out: &mut [f32]) {
    let (chunks, _) = bytes.as_chunks::<4>();
    for (dst, chunk) in out.iter_mut().zip(chunks) {
        *dst = f32::from_le_bytes(*chunk);
    }
}

fn open_parec(config: &CaptureConfig, device: &str) -> Result<Box<dyn BlockSource>, Error> {
    let binary = parec_binary().ok_or_else(|| Error::Parec("parec not found in PATH".into()))?;
    let byte_count = config.hop * config.channels * std::mem::size_of::<f32>();
    let mut child = Command::new(binary)
        .arg(format!("--device={device}"))
        .arg("--format=float32le")
        .arg(format!("--rate={}", config.sample_rate))
        .arg(format!("--channels={}", config.channels))
        // 30 ms of server-side latency: enough to avoid underruns, small
        // enough not to smear the 21 ms hop.
        .arg("--latency-msec=30")
        .arg("--raw")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Parec(format!("spawn failed: {e}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::Parec("no stdout pipe".into()))?;
    Ok(Box::new(ParecSource {
        child,
        stdout,
        bytes: vec![0u8; byte_count],
    }))
}

struct ParecSource {
    child: Child,
    stdout: ChildStdout,
    bytes: Vec<u8>,
}

impl BlockSource for ParecSource {
    fn label(&self) -> String {
        "parec".to_string()
    }

    fn read_block(&mut self, out: &mut [f32]) -> Result<(), Error> {
        self.stdout.read_exact(&mut self.bytes)?;
        decode_f32le(&self.bytes, out);
        Ok(())
    }
}

impl Drop for ParecSource {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Frames per second the capture path can carry at a given rate and hop.
pub fn realtime_frame_rate(sample_rate: u32, hop: usize) -> f64 {
    sample_rate as f64 / hop as f64
}

/// Convenience: empty level vector (silence) as a frame.
pub fn silent_frame() -> [u8; FRAME_LEN] {
    Frame::from_levels(&[0u8; BAND_COUNT])
}
