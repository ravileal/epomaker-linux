//! Travel: `0.1..=3.3 mm`, step `0.005`, global cap 3.3, per-model step.
//!
//! Golden: the supplier defaults at `re/analysis/js/index.beauty.js:25239`;
//! a model with `step: .01` at `:25547`; a model with `min: 0` at `:30993`;
//! the global cap `Vd = 3.3` at `:92696`.

use royuan_codec::travel_setting::{
    TravelError, TravelSetting, TRAVEL_MAX_MM, TRAVEL_MIN_MM, TRAVEL_STEP_MM,
};

#[test]
fn the_supplier_default_is_one_tenth_to_three_point_three() {
    let setting = TravelSetting::vendor_default();
    assert_eq!((setting.min, setting.max, setting.step), (0.1, 3.3, 0.005));
    assert_eq!(TRAVEL_MIN_MM, 0.1);
    assert_eq!(TRAVEL_MAX_MM, 3.3);
    assert_eq!(TRAVEL_STEP_MM, 0.005);
}

#[test]
fn values_on_the_grid_become_counts() {
    let setting = TravelSetting::vendor_default();
    assert_eq!(setting.check(0.1).unwrap(), 20);
    assert_eq!(setting.check(1.6).unwrap(), 320);
    assert_eq!(setting.check(3.3).unwrap(), 660);
}

#[test]
fn the_global_cap_refuses_three_point_three_one() {
    let setting = TravelSetting::vendor_default();
    assert!(matches!(
        setting.check(3.301),
        Err(TravelError::OutOfRange { .. })
    ));
    assert!(matches!(
        setting.check(0.099),
        Err(TravelError::OutOfRange { .. })
    ));
}

#[test]
fn a_value_off_the_step_grid_is_refused() {
    let setting = TravelSetting::vendor_default();
    assert!(matches!(
        setting.check(1.6005),
        Err(TravelError::OffStep { .. })
    ));
}

#[test]
fn a_model_that_declares_step_001_uses_it() {
    let setting = TravelSetting::from_model(0.1, 3.3, Some(0.01), None, Some(2.0)).unwrap();
    assert_eq!(setting.step, 0.01);
    assert_eq!(setting.check(1.61).unwrap(), 161);
    assert!(matches!(
        setting.check(1.605),
        Err(TravelError::OffStep { .. })
    ));
}

#[test]
fn a_model_min_of_zero_is_clamped_to_the_global_floor() {
    // `:30993` declares min: 0; the supplier floor is still 0.1.
    let setting = TravelSetting::from_model(0.0, 3.3, None, None, Some(2.0)).unwrap();
    assert_eq!(setting.min, 0.1);
    assert_eq!(setting.step, 0.005);
}

#[test]
fn a_model_max_above_three_point_three_is_capped() {
    let setting = TravelSetting::from_model(0.1, 4.0, Some(0.005), None, None).unwrap();
    assert_eq!(setting.max, 3.3);
    assert!(setting.check(3.3).is_ok());
    assert!(setting.check(3.4).is_err());
}

#[test]
fn a_default_outside_the_interval_is_refused() {
    assert!(matches!(
        TravelSetting::from_model(0.1, 3.3, Some(0.005), None, Some(3.5)),
        Err(TravelError::DefaultOutside { .. })
    ));
}

#[test]
fn a_non_positive_step_is_refused() {
    assert!(matches!(
        TravelSetting::from_model(0.1, 3.3, Some(0.0), None, None),
        Err(TravelError::BadStep { .. })
    ));
    assert!(matches!(
        TravelSetting::from_model(0.1, 3.3, Some(-0.005), None, None),
        Err(TravelError::BadStep { .. })
    ));
}
