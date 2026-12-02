//! Replays a real capture from this machine through the packing path.
//!
//! `data/capture-2026-12-02.json` is the verbatim `--json` output of one run
//! (AMD k10temp, RTX 5070 Ti, 32 GiB RAM, 299 GiB root). The test does not
//! re-read the kernel: it checks that the raw byte counts in that capture turn
//! into exactly the frame the panel received, which pins the GiB rounding and
//! the field offsets against numbers that were not chosen to fit.

use std::path::PathBuf;

use epomaker_sensors::frame::Panel;
use serde_json::Value;

fn capture() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/capture-2026-12-02.json");
    let text = std::fs::read_to_string(&path).expect("capture fixture");
    serde_json::from_str(&text).expect("capture fixture is JSON")
}

fn bytes(metrics: &Value, pointer: &str) -> u64 {
    metrics
        .pointer(pointer)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("{pointer} must be an integer byte count"))
}

#[test]
fn the_capture_repacks_into_the_same_frame() {
    let doc = capture();
    let metrics = &doc["metrics"];

    let packed = Panel {
        disk_available_gb: epomaker_sensors::gib(bytes(metrics, "/disk/available_bytes")),
        disk_total_gb: epomaker_sensors::gib(bytes(metrics, "/disk/total_bytes")),
        mem_used_gb: epomaker_sensors::gib(bytes(metrics, "/memory/used_bytes")),
        mem_total_gb: epomaker_sensors::gib(bytes(metrics, "/memory/total_bytes")),
        cpu_usage_percent: epomaker_sensors::percent(
            metrics["cpu_usage_percent"].as_f64().unwrap() as f32,
        ),
        cpu_temperature_c: epomaker_sensors::celsius(
            metrics["cpu_temperature_c"].as_f64().unwrap() as f32,
        ),
        net_up_gb: epomaker_sensors::gib(bytes(metrics, "/net/tx_bytes")),
        net_down_gb: epomaker_sensors::gib(bytes(metrics, "/net/rx_bytes")),
    };

    let stored: Panel = serde_json::from_value(doc["panel"].clone()).expect("panel fixture");
    assert_eq!(packed, stored, "rounding drifted from the recorded capture");
    assert_eq!(packed.encode_hex(), doc["frame_hex"].as_str().unwrap());
    assert_eq!(Panel::decode(&packed.encode()).unwrap(), packed);
}

#[test]
fn nothing_was_unavailable_in_that_capture() {
    let doc = capture();
    assert!(doc["unavailable"].as_array().unwrap().is_empty());
    // The GPU was read, but it has no byte in the vendor layout: it must not
    // appear in the panel object at all.
    assert!(doc["metrics"]["gpu"]["temperature_c"].is_u64());
    assert_eq!(doc["panel"].get("gpu"), None);
}
