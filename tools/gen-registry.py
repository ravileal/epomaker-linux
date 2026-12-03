#!/usr/bin/env python3
"""Regenerate `crates/epomaker-registry/data/inventory.json`.

The registry has two layers:

* the curated catalogue (`inventory-legacy-59.json`), kept byte-identical and
  first in the output so every consumer keeps its original row;
* the vendor table (`re/analysis/inventory/models.json`), one row per model
  with the 34 fields the vendor app publishes.

Rules:

* a field the vendor table does not carry is `null`, never a zero/empty value;
* rows are deduplicated by `productNum` (the vendor device id) inside the
  vendor layer; every collision is reported, the first row in the vendor's own
  array order wins;
* integral floats coming from the bundle (e.g. `pid: 1000.0`) are written as
  integers because the registry schema types them as integers.

Run: python3 tools/gen-registry.py
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import OrderedDict
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
DEFAULT_MODELS = REPO / "re/analysis/inventory/models.json"
DEFAULT_LEGACY = REPO / "crates/epomaker-registry/data/inventory-legacy-59.json"
DEFAULT_OUT = REPO / "crates/epomaker-registry/data/inventory.json"

# The 34 per-model fields the vendor software publishes, in the order the
# census in models.json lists them.
SEMANTIC_FIELDS = [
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
]

# semantic id -> key written to inventory.json. `usb_ids` is the pair
# (`vendorId`, `productId`) and is handled explicitly below.
FIELD_KEYS = {
    "device_id": "productNum",
    "internal_name": "name",
    "display_name": "displayName",
    "brand": "vendor",
    "device_type": "deviceType",
    "proto_family": "protoFamily",
    "layout_symbol": "layoutSymbol",
    "layers": "layers",
    "fn_layer": "fnLayer",
    "fn_sys_layer": "fnSysLayer",
    "magnetic_flag": "magneticFlag",
    "rapid_trigger": "rapidTrigger",
    "deadzone": "deadzone",
    "switch_types": "switchTypes",
    "hot_swap": "hotSwap",
    "knob": "knob",
    "knob_keys": "knobKeys",
    "screen": "screen",
    "screen_geometry": "screenGeometry",
    "screen_modes": "screenModes",
    "rgb_layout": "rgbLayout",
    "side_light": "sideLight",
    "default_light_values": "defaultLightValues",
    "polling": "polling",
    "sensor": "sensor",
    "dpi": "dpi",
    "mouse_layout": "mouseLayout",
    "bluetooth": "bluetooth",
    "sleep_timers": "sleepTimers",
    "debounce": "debounce",
    "keyboard_language": "keyboardLanguage",
    "chip_flags": "chipFlags",
    "light_sync": "lightSync",
}


def _int(value):
    """Coerce an integral float to int; any other number is left untouched."""
    if isinstance(value, float) and value.is_integer():
        return int(value)
    return value


def _copy(value):
    return json.loads(json.dumps(value, ensure_ascii=False))


def _ints_deep(value):
    """Copy a nested value with integral floats turned into integers."""
    if isinstance(value, dict):
        return {k: _ints_deep(v) for k, v in value.items()}
    if isinstance(value, list):
        return [_ints_deep(v) for v in value]
    return _int(value)


def vendor_entry(model: dict) -> dict:
    """One vendor model as an inventory row, null where the table is silent."""
    screen = model.get("screen")
    screen_geometry = None
    screen_modes = None
    if isinstance(screen, dict):
        size = screen.get("size")
        if isinstance(size, dict):
            screen_geometry = {
                "w": _int(size.get("w")),
                "h": _int(size.get("h")),
            }
            if "size" in size:
                screen_geometry["size"] = _int(size["size"])
        mode = screen.get("mode")
        layers = screen.get("layer")
        if mode is not None or layers is not None:
            screen_modes = {
                "mode": mode,
                "layers": _copy(layers) if layers is not None else None,
            }

    sleep_24 = model.get("sleep24")
    sleep_bt = model.get("sleepBT")
    sleep_timers = None
    if sleep_24 is not None or sleep_bt is not None:
        sleep_timers = {
            "sleep24": _ints_deep(sleep_24) if sleep_24 is not None else None,
            "sleepBT": _ints_deep(sleep_bt) if sleep_bt is not None else None,
        }

    source = {
        "src": model.get("src"),
        "line": _int(model.get("line")),
        "byte": _int(model.get("byte")),
        "array": model.get("array"),
        "protoChunk": model.get("proto_chunk"),
        "familyChunk": model.get("family_chunk"),
    }

    return {
        "vendorId": _int(model.get("vid")),
        "productId": _int(model.get("pid")),
        "name": model.get("name"),
        "displayName": model.get("displayName"),
        "vendor": model.get("company"),
        "productNum": _int(model.get("id")),
        "deviceType": model.get("type"),
        "protoFamily": model.get("family"),
        "layoutSymbol": model.get("layout_symbol"),
        "layers": _int(model.get("layers")),
        "fnLayer": _int(model.get("fn_layer")),
        "fnSysLayer": _copy(model["fn_sys_layer"]) if "fn_sys_layer" in model else None,
        "magneticFlag": model.get("magnetism"),
        "rapidTrigger": _copy(model["rapid_trigger"]) if "rapid_trigger" in model else None,
        "deadzone": _copy(model["deadzone"]) if "deadzone" in model else None,
        "switchTypes": _copy(model["switch_types"]) if "switch_types" in model else None,
        "hotSwap": model.get("hot_swap"),
        "knob": model.get("knob"),
        "knobKeys": _copy(model["knob_keys"]) if "knob_keys" in model else None,
        "screen": _copy(screen) if screen is not None else None,
        "screenGeometry": screen_geometry,
        "screenModes": screen_modes,
        "rgbLayout": model.get("rgb_layout"),
        "sideLight": model.get("side_light_layout"),
        "defaultLightValues": _copy(model["default_light_values"])
        if "default_light_values" in model
        else None,
        "polling": _copy(model["polling"]) if "polling" in model else None,
        "sensor": model.get("sensor"),
        "dpi": _copy(model["dpi"]) if "dpi" in model else None,
        "mouseLayout": model.get("mouse_layout"),
        "bluetooth": _copy(model["bluetooth"]) if "bluetooth" in model else None,
        "sleepTimers": sleep_timers,
        "debounce": _int(model.get("debounce")),
        "keyboardLanguage": model.get("keyboard_language"),
        "chipFlags": _copy(model["chip_flags"]) if "chip_flags" in model else None,
        "lightSync": model.get("light_sync"),
        # Vendor flags outside the 34-field census, kept rather than dropped.
        "oled": model.get("oled"),
        "travelDeclared": model.get("travel_declared"),
        "noMagneticSwitch": model.get("no_magnetic_switch"),
        "specialSwitchNames": _copy(model["special_switch_names"])
        if "special_switch_names" in model
        else None,
        "knobLockedKeys": _copy(model["knob_locked_keys"])
        if "knob_locked_keys" in model
        else None,
        "disabledKeys": _copy(model["disabled_keys"]) if "disabled_keys" in model else None,
        "vendorSource": source,
    }


def field_value(row: dict, field: str):
    """Value of one semantic field in an inventory row (`None` when silent)."""
    if field == "usb_ids":
        if row.get("vendorId") is None and row.get("productId") is None:
            return None
        return {"vendorId": row.get("vendorId"), "productId": row.get("productId")}
    return row.get(FIELD_KEYS[field])


def build(legacy_rows, models):
    """Return (rows, collisions, per-field null counts for vendor rows)."""
    rows = [OrderedDict(row) for row in legacy_rows]
    seen = {}
    collisions = []
    vendor_rows = []
    for model in models:
        device_id = _int(model.get("id"))
        if device_id in seen:
            collisions.append(
                {
                    "productNum": device_id,
                    "kept": seen[device_id],
                    "dropped": model.get("name"),
                    "droppedSource": model.get("src"),
                }
            )
            continue
        seen[device_id] = model.get("name")
        vendor_rows.append(vendor_entry(model))
    rows.extend(OrderedDict(row) for row in vendor_rows)

    nulls = {field: 0 for field in SEMANTIC_FIELDS}
    for row in vendor_rows:
        for field in SEMANTIC_FIELDS:
            if field_value(row, field) is None:
                nulls[field] += 1
    return rows, collisions, nulls


def main(argv=None):
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("--models", type=Path, default=DEFAULT_MODELS)
    ap.add_argument("--legacy", type=Path, default=DEFAULT_LEGACY)
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    ap.add_argument("--quiet", action="store_true")
    args = ap.parse_args(argv)

    models_doc = json.loads(args.models.read_text(encoding="utf-8"))
    models = models_doc["vendor_models"]
    legacy_rows = json.loads(args.legacy.read_text(encoding="utf-8"))

    rows, collisions, nulls = build(legacy_rows, models)
    args.out.write_text(
        json.dumps(rows, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )

    report = {
        "legacy_rows": len(legacy_rows),
        "vendor_models": len(models),
        "vendor_rows_written": len(rows) - len(legacy_rows),
        "models_written": len(rows),
        "product_num_collisions": collisions,
        "vendor_nulls": nulls,
    }
    if not args.quiet:
        print(json.dumps(report, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
