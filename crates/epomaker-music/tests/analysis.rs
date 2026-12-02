//! Deterministic analysis tests. Every input is synthesised in-process; no
//! audio device, no sound server, no timing assumptions.

use std::f32::consts::TAU;

use epomaker_music::analysis::{curve, levels_from_values, Analyzer};
use epomaker_music::{AnalysisParams, Frame, BAND_COUNT};

const RATE: u32 = 48_000;

fn sine(freq: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
    let n = (seconds * RATE as f32) as usize;
    (0..n)
        .map(|i| amplitude * (TAU * freq * i as f32 / RATE as f32).sin())
        .collect()
}

fn last_analysis(analyzer: &mut Analyzer, samples: &[f32]) -> epomaker_music::Analysis {
    analyzer
        .analyse_all(samples)
        .pop()
        .expect("signal long enough for at least one block")
}

#[test]
fn silence_produces_zero_levels_and_zero_frame() {
    let mut analyzer = Analyzer::default();
    let analyses = analyzer.analyse_all(&vec![0.0f32; RATE as usize]);
    assert!(!analyses.is_empty());
    for analysis in &analyses {
        assert_eq!(analysis.levels, [0u8; BAND_COUNT]);
        assert_eq!(analysis.values, [0.0f32; BAND_COUNT]);
    }
    let frame = Frame::from_levels(&analyses.last().unwrap().levels);
    assert_eq!(&frame[0..4], &[0x52, 0x59, 0x0d, 0x00]);
    assert!(frame[4..].iter().all(|&b| b == 0));
}

#[test]
fn low_level_noise_stays_dark() {
    // -66 dBFS: well under the 0.012 noise floor once spread over 21 bands.
    let mut analyzer = Analyzer::default();
    let samples = sine(1000.0, 0.001, 1.0);
    let analysis = last_analysis(&mut analyzer, &samples);
    assert_eq!(analysis.levels, [0u8; BAND_COUNT]);
}

#[test]
fn one_khz_sine_lights_the_expected_band_and_saturates() {
    let mut analyzer = Analyzer::default();
    let expected = analyzer.band_for_hz(1000.0);
    let analysis = last_analysis(&mut analyzer, &sine(1000.0, 0.5, 1.0));

    assert_eq!(
        analysis.levels[expected], 6,
        "band {expected} must saturate"
    );
    assert!(
        analysis.values[expected] > 0.3,
        "1 kHz should dominate band {expected}, got {}",
        analysis.values[expected]
    );

    // Two bands away in either direction there is nothing left.
    for offset in 2..=4 {
        for band in [expected.saturating_sub(offset), expected + offset] {
            if band < BAND_COUNT {
                assert_eq!(analysis.levels[band], 0, "band {band} should stay dark");
            }
        }
    }
}

#[test]
fn bands_are_log_spaced_and_ordered() {
    let analyzer = Analyzer::default();
    let edges = analyzer.band_edges();
    assert_eq!(edges.len(), 21);
    assert!((edges[0].0 - 40.0).abs() < 0.01);
    assert!((edges[20].1 - 16_000.0).abs() < 1.0);
    for pair in edges.windows(2) {
        assert!(
            (pair[0].1 - pair[1].0).abs() < 0.01,
            "bands must be contiguous"
        );
        assert!(pair[1].0 > pair[0].0, "bands must ascend");
    }
    // Roughly 1/3 octave per band: 21 bands over 400× is 1.33× per band.
    let ratio = edges[1].0 / edges[0].0;
    assert!(ratio > 1.2 && ratio < 1.45, "unexpected band ratio {ratio}");
}

#[test]
fn low_sine_lights_low_bands_only() {
    let mut analyzer = Analyzer::default();
    let expected = analyzer.band_for_hz(100.0);
    assert!(expected < 6, "100 Hz belongs to a low band, got {expected}");
    let analysis = last_analysis(&mut analyzer, &sine(100.0, 0.5, 1.0));
    assert_eq!(analysis.levels[expected], 6);
    for band in 12..BAND_COUNT {
        assert_eq!(analysis.levels[band], 0, "band {band} should stay dark");
    }
}

#[test]
fn high_sine_lights_high_bands_only() {
    let mut analyzer = Analyzer::default();
    let expected = analyzer.band_for_hz(8000.0);
    assert!(
        expected > 14,
        "8 kHz belongs to a high band, got {expected}"
    );
    let analysis = last_analysis(&mut analyzer, &sine(8000.0, 0.5, 1.0));
    assert_eq!(analysis.levels[expected], 6);
    for band in 0..8 {
        assert_eq!(analysis.levels[band], 0, "band {band} should stay dark");
    }
}

#[test]
fn full_scale_sine_saturates_every_channel_it_hits() {
    for freq in [60.0, 440.0, 3000.0, 12000.0] {
        let mut analyzer = Analyzer::default();
        let band = analyzer.band_for_hz(freq);
        let analysis = last_analysis(&mut analyzer, &sine(freq, 1.0, 0.5));
        assert_eq!(
            analysis.levels[band], 6,
            "{freq} Hz must saturate band {band}"
        );
        assert!(
            analysis.levels.iter().all(|&l| l <= 6),
            "levels are 0..=6 by construction"
        );
    }
}

#[test]
fn analysis_is_deterministic() {
    let samples = sine(523.25, 0.4, 0.5);
    let mut a = Analyzer::default();
    let mut b = Analyzer::default();
    let first = a.analyse_all(&samples);
    let second = b.analyse_all(&samples);
    assert_eq!(first, second);
    assert!(first.len() > 10);

    // Frames derived from the analyses are identical too.
    for (x, y) in first.iter().zip(second.iter()) {
        assert_eq!(Frame::from_levels(&x.levels), Frame::from_levels(&y.levels));
    }
}

#[test]
fn frame_count_matches_hop_arithmetic() {
    let params = AnalysisParams::default();
    let mut analyzer = Analyzer::new(params).unwrap();
    let analyses = analyzer.analyse_all(&vec![0.0f32; RATE as usize]);
    // First frame after fft_size samples, then one per hop.
    let expected = 1 + (RATE as usize - params.fft_size) / params.hop;
    assert_eq!(analyses.len(), expected);
    assert_eq!(analyses[0].index, 1);
    assert_eq!(analyses.last().unwrap().index, expected as u64);
}

#[test]
fn curve_matches_the_measured_formula_on_a_graded_vector() {
    // Step 0.1 ramp from 0.0 to 2.0: avg = 1.0 → floor = 0.18,
    // peak = 2.0 → head = min(1.3, 1.18) = 1.18, span = 1.0.
    // level_i = round((0.1*i - 0.18)^1.22 * 6) with x clamped to 0..1.
    let mut values = [0.0f32; BAND_COUNT];
    for (i, v) in values.iter_mut().enumerate() {
        *v = i as f32 * 0.1;
    }
    assert_eq!(
        levels_from_values(&values),
        [0, 0, 0, 0, 1, 1, 2, 3, 3, 4, 5, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6]
    );

    let (floor, head, normalised) = curve(&values);
    assert!((floor - 0.18).abs() < 1e-6, "floor was {floor}");
    assert!((head - 1.18).abs() < 1e-6, "head was {head}");
    assert_eq!(normalised[0], 0.0);
    assert!((normalised[12] - 1.0).abs() < 1e-6);
}

#[test]
fn curve_uses_floor_plus_one_when_the_peak_is_loud() {
    // Single huge band: floor = 0.04, head = min(1.3, 1.04) = 1.04.
    let mut values = [0.0f32; BAND_COUNT];
    values[0] = 2.0;
    let (floor, head, _) = curve(&values);
    assert!((floor - 0.04).abs() < 1e-6);
    assert!((head - 1.04).abs() < 1e-6);
    let levels = levels_from_values(&values);
    assert_eq!(levels[0], 6);
    assert!(levels[1..].iter().all(|&l| l == 0));
}

#[test]
fn silence_does_not_divide_by_a_degenerate_span() {
    // head = 0, floor = 0.012: the raw formula would yield x = 1 for v = 0.
    let values = [0.0f32; BAND_COUNT];
    let (floor, head, normalised) = curve(&values);
    assert!(head < floor);
    assert_eq!(normalised, [0.0f32; BAND_COUNT]);
    assert_eq!(levels_from_values(&values), [0u8; BAND_COUNT]);
}

#[test]
fn downmix_averages_channels() {
    let stereo = [0.5, -0.5, 0.25, 0.75];
    assert_eq!(
        epomaker_music::analysis::downmix(&stereo, 2),
        vec![0.0, 0.5]
    );
    assert_eq!(
        epomaker_music::analysis::downmix(&stereo, 1),
        vec![0.5, -0.5, 0.25, 0.75]
    );
}

#[test]
fn analysis_params_reject_impossible_geometry() {
    let bad = AnalysisParams {
        fft_size: 1000,
        ..AnalysisParams::default()
    };
    assert!(Analyzer::new(bad).is_err());
    let bad_hop = AnalysisParams {
        hop: 0,
        ..AnalysisParams::default()
    };
    assert!(Analyzer::new(bad_hop).is_err());
}
