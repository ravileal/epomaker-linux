//! Measures block cost and frame rate — synthetic by default, live on request.
//!
//! ```sh
//! # analysis ceiling: 10 s of synthetic 48 kHz audio, no device touched
//! cargo run -p epomaker-music --release --example measure
//!
//! # live: 3 s from the default sink monitor (native libpulse backend)
//! cargo run -p epomaker-music --release --example measure -- --live --seconds 3
//! ```
//!
//! Synthetic numbers are the compute ceiling: FFT + bands + curve + frame per
//! 1024-sample hop. Live numbers include the server's fragment buffering, so
//! they show what a command-line run actually costs.

use std::time::{Duration, Instant};

use epomaker_music::{
    realtime_frame_rate, run_capture_with, AnalysisParams, Analyzer, Backend, CaptureConfig, Frame,
    DEFAULT_MONITOR,
};

const RATE: u32 = 48_000;

fn synthetic(seconds: f32) {
    let params = AnalysisParams::default();
    let mut analyzer = Analyzer::new(params).unwrap();
    let total = (seconds * RATE as f32) as usize;
    let samples: Vec<f32> = (0..total)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let tone = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.55;
            let bass = (2.0 * std::f32::consts::PI * 110.0 * t).sin() * 0.25;
            let noise = ((i.wrapping_mul(2_654_435_761) >> 8) & 0xffff) as f32 / 65535.0 - 0.5;
            tone + bass + noise * 0.05
        })
        .collect();

    let mut timings = Vec::new();
    let mut frames = 0u64;
    let mut cursor = 0;
    // Warm up the FFT, then time one hop per measurement.
    let warmup = params.fft_size.min(total);
    let start = Instant::now();
    while cursor < warmup {
        let end = (cursor + params.hop).min(warmup);
        analyzer.push_mono(&samples[cursor..end], |a| {
            std::hint::black_box(Frame::from_levels(&a.levels));
            frames += 1;
        });
        cursor = end;
    }
    while cursor < total {
        let end = (cursor + params.hop).min(total);
        let t0 = Instant::now();
        let mut emitted = 0u64;
        analyzer.push_mono(&samples[cursor..end], |a| {
            std::hint::black_box(Frame::from_levels(&a.levels));
            emitted += 1;
        });
        let elapsed = t0.elapsed();
        if emitted > 0 {
            timings.push(elapsed);
            frames += emitted;
        }
        cursor = end;
    }
    let wall = start.elapsed();

    timings.sort_unstable();
    let sum: Duration = timings.iter().sum();
    let mean = sum / timings.len().max(1) as u32;
    let p50 = percentile(&timings, 0.50);
    let p99 = percentile(&timings, 0.99);
    let max = *timings.last().unwrap_or(&Duration::ZERO);
    let ceiling = frames as f64 / wall.as_secs_f64();
    let hop_rate = realtime_frame_rate(params.sample_rate, params.hop);
    let block_ms = params.hop as f64 * 1000.0 / params.sample_rate as f64;

    println!("mode: synthetic");
    println!("sample_rate: {}", params.sample_rate);
    println!(
        "fft_size: {}  window: hann  hop: {}",
        params.fft_size, params.hop
    );
    println!("audio_seconds: {:.3}", total as f64 / RATE as f64);
    println!(
        "frames: {frames}  wall_ms: {:.3}",
        wall.as_secs_f64() * 1000.0
    );
    println!(
        "per_block_us: mean={:.2} p50={:.2} p99={:.2} max={:.2}",
        mean.as_secs_f64() * 1e6,
        p50.as_secs_f64() * 1e6,
        p99.as_secs_f64() * 1e6,
        max.as_secs_f64() * 1e6
    );
    println!("frames_per_second_ceiling: {ceiling:.1}");
    println!("realtime_at_48k_hop_1024: {hop_rate:.2} fps (one block per {block_ms:.2} ms)");
    println!(
        "block_latency_ms: {:.2} capture + {:.3} analysis ≈ {:.2}",
        block_ms,
        mean.as_secs_f64() * 1000.0,
        block_ms + mean.as_secs_f64() * 1000.0
    );
    println!(
        "json: {{\"mode\":\"synthetic\",\"frames\":{frames},\"per_block_us_mean\":{:.3},\"per_block_us_p99\":{:.3},\"frames_per_second\":{:.1},\"realtime_fps\":{:.2}}}",
        mean.as_secs_f64() * 1e6,
        p99.as_secs_f64() * 1e6,
        ceiling,
        hop_rate
    );
}

fn percentile(sorted: &[Duration], q: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let idx = ((sorted.len() as f64 * q).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[idx]
}

fn live(device: &str, seconds: f32, frames: Option<u64>, backend: Backend) {
    let mut config = CaptureConfig::for_device(device);
    config.backend = backend;
    config.max_frames = frames;
    if frames.is_none() {
        config.max_duration = Some(Duration::from_secs_f32(seconds));
    }
    let started = Instant::now();
    let mut count = 0u64;
    let mut last = [0u8; 64];
    let result = run_capture_with(&config, |bytes| {
        count += 1;
        last = *bytes;
    });
    match result {
        Ok(stats) => {
            println!("mode: live");
            println!("backend: {}  device: {}", stats.backend, stats.device);
            println!(
                "sample_rate: {}  hop: {}  fft: {}",
                stats.sample_rate, config.hop, config.fft_size
            );
            println!(
                "frames: {}  elapsed_ms: {:.1}  fps: {:.2}",
                stats.frames,
                stats.elapsed.as_secs_f64() * 1000.0,
                stats.frames_per_second
            );
            println!(
                "read_ms_mean: {:.3}  process_ms_mean: {:.3}  process_ms_p99: {:.3}  process_ms_max: {:.3}",
                stats.mean_read.as_secs_f64() * 1000.0,
                stats.mean_process.as_secs_f64() * 1000.0,
                stats.p99_process.as_secs_f64() * 1000.0,
                stats.max_process.as_secs_f64() * 1000.0
            );
            println!("frames_seen_by_caller: {count}");
            println!("last_frame_hex: {}", Frame::from_bytes(last).to_hex());
            println!(
                "json: {{\"mode\":\"live\",\"backend\":\"{}\",\"frames\":{},\"fps\":{:.2},\"process_us_mean\":{:.1},\"process_us_p99\":{:.1}}}",
                stats.backend,
                stats.frames,
                stats.frames_per_second,
                stats.mean_process.as_secs_f64() * 1e6,
                stats.p99_process.as_secs_f64() * 1e6
            );
        }
        Err(err) => {
            println!("live capture failed after {:?}: {err}", started.elapsed());
            std::process::exit(1);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut device = DEFAULT_MONITOR.to_string();
    let mut seconds = 3.0f32;
    let mut frames = None;
    let mut backend = Backend::Auto;
    let mut is_live = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--live" => {
                is_live = true;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with("--") {
                        device = next.clone();
                        i += 1;
                    }
                }
            }
            "--seconds" => {
                if let Some(next) = args.get(i + 1) {
                    seconds = next.parse().unwrap_or(seconds);
                    i += 1;
                }
            }
            "--frames" => {
                if let Some(next) = args.get(i + 1) {
                    frames = next.parse().ok();
                    i += 1;
                }
            }
            "--backend" => {
                if let Some(next) = args.get(i + 1) {
                    backend = match next.as_str() {
                        "pulse" => Backend::Pulse,
                        "parec" => Backend::Parec,
                        _ => Backend::Auto,
                    };
                    i += 1;
                }
            }
            "--help" | "-h" => {
                println!("usage: measure [--live [device]] [--seconds N] [--frames N] [--backend auto|pulse|parec]");
                return;
            }
            other => eprintln!("ignoring unknown argument {other}"),
        }
        i += 1;
    }
    if is_live {
        live(&device, seconds, frames, backend);
    } else {
        synthetic(if seconds == 3.0 { 10.0 } else { seconds });
    }
}
