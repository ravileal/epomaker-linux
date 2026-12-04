//! DPI range from the registry, step from the sensor, override from
//! `dpiStepRanges`.
//!
//! Golden: `is_DPIStep` at `re/analysis/js/index.beauty.js:97813`; the sensor
//! table `nC` at `re/vendor/bundle.pretty.js:48629`; a PAW3955 record with
//! `dpi.max: 40000` at `index.beauty.js:22256`; an EM3 `dpiStepRanges` triple
//! at `:21298`.

use royuan_codec::dpi::{DpiError, DpiSetting, DpiStepRange, Sensor};

fn setting(sensor: Sensor, max: u32) -> DpiSetting {
    DpiSetting::new(sensor, 50, max, 50).unwrap()
}

#[test]
fn paw3311_steps_are_fifty_one_hundred_two_hundred() {
    let dpi = setting(Sensor::Paw3311, 32_000);
    assert_eq!(dpi.step_for(9_999), 50);
    assert_eq!(dpi.step_for(10_000), 100);
    assert_eq!(dpi.step_for(11_999), 100);
    assert_eq!(dpi.step_for(12_000), 200);
    assert_eq!(dpi.step_for(24_000), 200);
}

#[test]
fn paw3955_steps_double_at_forty_thousand() {
    let dpi = setting(Sensor::Paw3955, 40_000);
    assert_eq!(dpi.step_for(39_999), 50);
    assert_eq!(dpi.step_for(40_000), 100);
}

#[test]
fn paw3395_and_paw3399_double_at_their_own_marks() {
    assert_eq!(setting(Sensor::Paw3395, 42_000).step_for(25_999), 50);
    assert_eq!(setting(Sensor::Paw3395, 42_000).step_for(26_000), 100);
    assert_eq!(setting(Sensor::Paw3399, 20_000).step_for(19_999), 50);
    assert_eq!(setting(Sensor::Paw3399, 20_000).step_for(20_000), 100);
}

#[test]
fn the_registry_range_beats_the_old_fixed_ceiling() {
    // 50..=52000 is the wire fallback; a record can publish more than 12000.
    let dpi = setting(Sensor::Paw3955, 40_000);
    assert!(dpi.validate(32_000).is_ok());
    assert!(matches!(
        dpi.validate(40_001),
        Err(DpiError::OutOfRange { .. })
    ));
    let full = setting(Sensor::Paw3395, 52_000);
    assert!(full.validate(52_000).is_ok());
    assert!(matches!(
        full.validate(52_001),
        Err(DpiError::OutOfRange { .. })
    ));
}

#[test]
fn a_value_below_the_registry_floor_is_refused() {
    let dpi = setting(Sensor::Paw3311, 24_000);
    assert!(matches!(
        dpi.validate(49),
        Err(DpiError::OutOfRange { min: 50, .. })
    ));
}

#[test]
fn dpi_step_ranges_override_the_sensor_step() {
    // The EM3 buckets: 50..10000 step 50, 10000..16000 step 100,
    // 16000..32000 step 200 (half-open, last inclusive).
    let ranges = vec![
        DpiStepRange {
            min: 50,
            max: 10_000,
            step: 50,
        },
        DpiStepRange {
            min: 10_000,
            max: 16_000,
            step: 100,
        },
        DpiStepRange {
            min: 16_000,
            max: 32_000,
            step: 200,
        },
    ];
    let dpi = setting(Sensor::Paw3315, 32_000).with_ranges(ranges).unwrap();
    assert_eq!(dpi.step_for(9_999), 50);
    // 10000 belongs to the second bucket, exactly like the vendor's `< max`.
    assert_eq!(dpi.step_for(10_000), 100);
    assert_eq!(dpi.step_for(16_000), 200);
    assert_eq!(dpi.step_for(32_000), 200, "last bucket is inclusive");
    assert!(dpi.validate(32_000).is_ok());
    assert!(matches!(
        dpi.validate(31_900),
        Err(DpiError::OffStep { step: 200, .. })
    ));
}

#[test]
fn overlapping_buckets_are_refused() {
    let ranges = vec![
        DpiStepRange {
            min: 50,
            max: 10_001,
            step: 50,
        },
        DpiStepRange {
            min: 10_000,
            max: 16_000,
            step: 100,
        },
    ];
    assert!(matches!(
        setting(Sensor::Paw3315, 32_000).with_ranges(ranges),
        Err(DpiError::OverlappingRanges { .. })
    ));
}

#[test]
fn a_step_range_above_the_global_ceiling_is_refused() {
    assert!(matches!(
        DpiSetting::new(Sensor::Paw3955, 50, 52_001, 50),
        Err(DpiError::RangeOutsideWire { .. })
    ));
}

#[test]
fn the_vendor_default_is_50_to_52000_step_50() {
    let dpi = DpiSetting::vendor_default(Sensor::Other);
    assert_eq!((dpi.min, dpi.max, dpi.base_step), (50, 52_000, 50));
    assert_eq!(dpi.step_for(10_000), 50);
    assert_eq!(dpi.step_for(26_000), 100, "default split = max / 2");
}
