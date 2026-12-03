//! Parity between `data/inventory.json` and the vendor table.
//!
//! The registry must carry the 59 curated rows unchanged plus every one of the
//! 1283 models the official app knows, with the same values for the 34 fields
//! the vendor publishes. A field the vendor is silent about stays `null`; a
//! zero means the vendor really declared zero.

use epomaker_registry::Device;
use serde_json::{json, Map, Value};
use std::fs;

fn vendor_models() -> Vec<Value> {
    let path = format!(
        "{}/../../re/analysis/inventory/models.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let doc: Value = serde_json::from_str(&fs::read_to_string(&path).expect("vendor table"))
        .expect("vendor table json");
    doc.get("vendor_models")
        .and_then(Value::as_array)
        .expect("vendor_models array")
        .clone()
}

fn inventory() -> Vec<Value> {
    serde_json::from_str(include_str!("../data/inventory.json")).expect("inventory json")
}

fn legacy() -> Vec<Value> {
    serde_json::from_str(include_str!("../data/inventory-legacy-59.json")).expect("legacy json")
}

fn is_vendor_row(row: &Value) -> bool {
    row.get("vendorSource").is_some()
}

fn get(row: &Value, key: &str) -> Value {
    row.get(key).cloned().unwrap_or(Value::Null)
}

fn as_int(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 {
                    return json!(f as i64);
                }
            }
            value.clone()
        }
        other => other.clone(),
    }
}

/// Whether two JSON values carry the same data, treating `1000` and `1000.0`
/// as equal (the bundle publishes the odd integral float).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| x == y)
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn field_value<'a>(model: &'a Value, field: &str) -> Value {
    let raw = |key: &str| model.get(key).cloned().unwrap_or(Value::Null);
    match field {
        "device_id" => raw("id"),
        "usb_ids" => json!({
            "vendorId": as_int(&raw("vid")),
            "productId": as_int(&raw("pid")),
        }),
        "internal_name" => raw("name"),
        "display_name" => raw("displayName"),
        "brand" => raw("company"),
        "device_type" => raw("type"),
        "proto_family" => raw("family"),
        "layout_symbol" => raw("layout_symbol"),
        "layers" => raw("layers"),
        "fn_layer" => raw("fn_layer"),
        "fn_sys_layer" => raw("fn_sys_layer"),
        "magnetic_flag" => raw("magnetism"),
        "rapid_trigger" => raw("rapid_trigger"),
        "deadzone" => raw("deadzone"),
        "switch_types" => raw("switch_types"),
        "hot_swap" => raw("hot_swap"),
        "knob" => raw("knob"),
        "knob_keys" => raw("knob_keys"),
        "screen" => raw("screen"),
        "screen_geometry" => screen_geometry(model),
        "screen_modes" => screen_modes(model),
        "rgb_layout" => raw("rgb_layout"),
        "side_light" => raw("side_light_layout"),
        "default_light_values" => raw("default_light_values"),
        "polling" => raw("polling"),
        "sensor" => raw("sensor"),
        "dpi" => raw("dpi"),
        "mouse_layout" => raw("mouse_layout"),
        "bluetooth" => raw("bluetooth"),
        "sleep_timers" => sleep_timers(model),
        "debounce" => raw("debounce"),
        "keyboard_language" => raw("keyboard_language"),
        "chip_flags" => raw("chip_flags"),
        "light_sync" => raw("light_sync"),
        other => panic!("unknown field {other}"),
    }
}

fn screen_geometry(model: &Value) -> Value {
    let Some(size) = model.get("screen").and_then(|s| s.get("size")) else {
        return Value::Null;
    };
    let mut out = Map::new();
    for key in ["w", "h", "size"] {
        if let Some(value) = size.get(key) {
            out.insert(key.to_string(), as_int(value));
        }
    }
    Value::Object(out)
}

fn screen_modes(model: &Value) -> Value {
    let Some(screen) = model.get("screen") else {
        return Value::Null;
    };
    let mode = screen.get("mode").cloned();
    let layers = screen.get("layer").cloned();
    if mode.is_none() && layers.is_none() {
        return Value::Null;
    }
    json!({
        "mode": mode.unwrap_or(Value::Null),
        "layers": layers.unwrap_or(Value::Null),
    })
}

fn sleep_timers(model: &Value) -> Value {
    let sleep_24 = model.get("sleep24").cloned();
    let sleep_bt = model.get("sleepBT").cloned();
    if sleep_24.is_none() && sleep_bt.is_none() {
        return Value::Null;
    }
    json!({
        "sleep24": sleep_24.unwrap_or(Value::Null),
        "sleepBT": sleep_bt.unwrap_or(Value::Null),
    })
}

const FIELDS: [&str; 34] = [
    "device_id",
    "usb_ids",
    "internal_name",
    "display_name",
    "brand",
    "device_type",
    "proto_family",
    "layout_symbol",
    "layers",
    "fn_layer",
    "fn_sys_layer",
    "magnetic_flag",
    "rapid_trigger",
    "deadzone",
    "switch_types",
    "hot_swap",
    "knob",
    "knob_keys",
    "screen",
    "screen_geometry",
    "screen_modes",
    "rgb_layout",
    "side_light",
    "default_light_values",
    "polling",
    "sensor",
    "dpi",
    "mouse_layout",
    "bluetooth",
    "sleep_timers",
    "debounce",
    "keyboard_language",
    "chip_flags",
    "light_sync",
];

/// Inventory key written for each semantic field.
fn inventory_key(field: &str) -> &str {
    match field {
        "device_id" => "productNum",
        "internal_name" => "name",
        "display_name" => "displayName",
        "brand" => "vendor",
        "device_type" => "deviceType",
        "proto_family" => "protoFamily",
        "layout_symbol" => "layoutSymbol",
        "fn_layer" => "fnLayer",
        "fn_sys_layer" => "fnSysLayer",
        "magnetic_flag" => "magneticFlag",
        "rapid_trigger" => "rapidTrigger",
        "switch_types" => "switchTypes",
        "hot_swap" => "hotSwap",
        "knob_keys" => "knobKeys",
        "screen_geometry" => "screenGeometry",
        "screen_modes" => "screenModes",
        "rgb_layout" => "rgbLayout",
        "side_light" => "sideLight",
        "default_light_values" => "defaultLightValues",
        "mouse_layout" => "mouseLayout",
        "sleep_timers" => "sleepTimers",
        "keyboard_language" => "keyboardLanguage",
        "chip_flags" => "chipFlags",
        "light_sync" => "lightSync",
        other => other,
    }
}

fn actual(row: &Value, field: &str) -> Value {
    if field == "usb_ids" {
        return json!({
            "vendorId": get(row, "vendorId"),
            "productId": get(row, "productId"),
        });
    }
    get(row, inventory_key(field))
}

#[test]
fn every_vendor_model_is_in_the_catalogue() {
    let models = vendor_models();
    let inventory = inventory();
    let vendor_rows: Vec<&Value> = inventory.iter().filter(|r| is_vendor_row(r)).collect();
    assert_eq!(models.len(), 1283, "tabela do fornecedor");
    assert_eq!(
        vendor_rows.len(),
        1283,
        "linhas de fornecedor no inventário"
    );

    let mut ids: Vec<u32> = vendor_rows
        .iter()
        .map(|r| get(r, "productNum").as_u64().expect("productNum") as u32)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        ids.len(),
        1283,
        "productNum repetido entre linhas do fornecedor"
    );

    for model in &models {
        let id = model.get("id").and_then(Value::as_u64).expect("model id") as u32;
        let hits: Vec<&&Value> = vendor_rows
            .iter()
            .filter(|r| get(r, "productNum").as_u64() == Some(id as u64))
            .collect();
        assert_eq!(
            hits.len(),
            1,
            "modelo {id} deve aparecer exatamente uma vez"
        );
    }
}

#[test]
fn vendor_product_num_is_unique() {
    let inventory = inventory();
    let mut seen = std::collections::BTreeSet::new();
    for row in inventory.iter().filter(|r| is_vendor_row(r)) {
        let id = get(row, "productNum").as_u64().expect("vendor productNum");
        assert!(seen.insert(id), "productNum {id} duplicado");
    }
    assert_eq!(seen.len(), 1283);
}

#[test]
fn the_59_curated_rows_are_preserved_field_by_field() {
    let legacy = legacy();
    let inventory = inventory();
    assert_eq!(legacy.len(), 59);
    assert_eq!(
        &inventory[..59],
        legacy.as_slice(),
        "as 59 linhas curadas têm de continuar idênticas e na mesma ordem"
    );
}

#[test]
fn vendor_rows_carry_the_same_34_fields_as_the_table() {
    let models = vendor_models();
    let inventory = inventory();
    for model in &models {
        let id = model.get("id").and_then(Value::as_u64).expect("model id");
        let row = inventory
            .iter()
            .find(|r| is_vendor_row(r) && get(r, "productNum").as_u64() == Some(id))
            .unwrap_or_else(|| panic!("modelo {id} ausente"));
        for field in FIELDS {
            let expected = field_value(model, field);
            let got = actual(row, field);
            assert!(
                same(&got, &expected),
                "modelo {id} campo {field}: inventário {got} != fornecedor {expected}"
            );
        }
        // Provenance travels with the row.
        let source = row.get("vendorSource").expect("vendorSource");
        assert_eq!(source.get("src"), model.get("src"), "modelo {id} src");
        assert!(
            same(
                &source.get("byte").cloned().unwrap_or(Value::Null),
                &model.get("byte").cloned().unwrap_or(Value::Null)
            ),
            "modelo {id} byte"
        );
    }
}

#[test]
fn a_field_the_vendor_omits_is_null_not_zero() {
    let models = vendor_models();
    let inventory = inventory();
    let mut checked = 0;
    for model in &models {
        let id = model.get("id").and_then(Value::as_u64).expect("model id");
        let row = inventory
            .iter()
            .find(|r| is_vendor_row(r) && get(r, "productNum").as_u64() == Some(id))
            .unwrap_or_else(|| panic!("modelo {id} ausente"));
        for field in FIELDS {
            if field_value(model, field) == Value::Null {
                assert_eq!(
                    actual(row, field),
                    Value::Null,
                    "modelo {id} campo {field}: fornecedor omite, inventário não pode preencher"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000, "poucas ausências conferidas: {checked}");
}

#[test]
fn the_device_struct_reads_both_shapes_and_defaults_to_none() {
    let inventory = inventory();
    let mut old_rows = 0;
    let mut vendor_rows = 0;
    for row in &inventory {
        let device: Device = serde_json::from_value(row.clone())
            .unwrap_or_else(|e| panic!("linha não desserializa: {e}: {row}"));
        if device.vendor_source.is_some() {
            vendor_rows += 1;
            assert!(
                device.device_type.is_some(),
                "{} sem deviceType",
                device.label()
            );
        } else {
            old_rows += 1;
            // The old JSON has none of the 15 vendor-only fields.
            assert!(device.device_type.is_none());
            assert!(device.fn_layer.is_none());
            assert!(device.fn_sys_layer.is_none());
            assert!(device.deadzone.is_none());
            assert!(device.knob_keys.is_none());
            assert!(device.screen_modes.is_none());
            assert!(device.rgb_layout.is_none());
            assert!(device.default_light_values.is_none());
            assert!(device.dpi.is_none());
            assert!(device.mouse_layout.is_none());
            assert!(device.sleep_timers.is_none());
            assert!(device.debounce.is_none());
            assert!(device.keyboard_language.is_none());
            assert!(device.chip_flags.is_none());
            assert!(device.light_sync.is_none());
        }
    }
    assert_eq!(old_rows, 59);
    assert_eq!(vendor_rows, 1283);
}
