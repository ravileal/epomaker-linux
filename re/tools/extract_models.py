#!/usr/bin/env python3
"""Extract per-model configuration from the EPOMAKER HUB bundle.

The vendor app is not per-model code: each device record points to a config
class whose constructor only sets data — `protocolId`, `supportedModels`,
layout symbol, feature flags, macro strategy — while the command vocabulary
lives in shared protocol modules. Mirroring that split is what makes a Linux
driver work for every model.

Output: model-config.json — one record per device with protocolId, layout and
feature flags, plus the base chain it inherits from.

Usage: extract_models.py <bundle.pretty.js> <inventory.json> [-o out.json]
                         [--overrides record-overrides.json]
"""
import argparse
import json
import re
import sys

# `class X extends Y {`, `X = class extends Y {`, `class X {`, `X = class {`
CLASS_DEF = re.compile(
    r"(?:\bclass\s+([A-Za-z_$][\w$]*)\s+extends\s+([A-Za-z_$][\w$]*)|"
    r"(?<![\w$])([A-Za-z_$][\w$]*)\s*=\s*class\s+extends\s+([A-Za-z_$][\w$]*))\s*\{"
)
CLASS_DEF_NO_EXT = re.compile(
    r"(?:\bclass\s+([A-Za-z_$][\w$]*)|"
    r"(?<![\w$])([A-Za-z_$][\w$]*)\s*=\s*class)\s*\{"
)
# Some device configs are not classes: `var kD = Object.assign(new NE, {...})`.
# They inherit the same way and tweak data fields in the object literal.
ASSIGN_DEF = re.compile(
    r"(?:\bvar\s+)?([A-Za-z_$][\w$]*)\s*=\s*Object\.assign\(\s*new\s+([A-Za-z_$][\w$]*)\s*,\s*\{"
)
STR = r"[`'\"]([^`'\"]*)[`'\"]"

FIELDS = {
    "protocolId": re.compile(r"(?:this\.)?protocolId\s*[:=]\s*" + STR),
    "keyboardLayout": re.compile(r"(?:this\.)?keyboardLayout\s*[:=]\s*([A-Za-z_$][\w$]*)"),
    "defaultLayerKeycodes": re.compile(r"(?:this\.)?defaultLayerKeycodes\s*[:=]\s*([A-Za-z_$][\w$]*)"),
    "fnDefaultMappings": re.compile(r"(?:this\.)?fnDefaultMappings\s*[:=]\s*([A-Za-z_$][\w$]*)"),
    "macroUpdateStrategy": re.compile(r"(?:this\.)?macroUpdateStrategy\s*[:=]\s*([\w$.]+)"),
    "profileCount": re.compile(r"profileCount\s*[:=]\s*(\d+)"),
    "maxDKSKeys": re.compile(r"maxDKSKeys\s*[:=]\s*(\d+)"),
    "supportedSystems": re.compile(r"supportedSystems\s*[:=]\s*\[([0-9,\s]*)\]"),
}
FLAGS = {
    "magneticAxis": re.compile(r"isSupportMagneticAxis\s*[:=]\s*(!0|!1|true|false)"),
    "oled": re.compile(r"isSupportOLED\s*[:=]\s*(!0|!1|true|false)"),
    "sled": re.compile(r"isSupportSLED\s*[:=]\s*(!0|!1|true|false)"),
    "wireless": re.compile(r"isSupportWireless(?:Reading|Config)?\s*[:=]\s*(!0|!1|true|false)"),
    "knob": re.compile(r"isSupportKnob\s*[:=]\s*(!0|!1|true|false)"),
}
SUPPORTED_MODELS = re.compile(r"this\.supportedModels\s*=\s*\[([^\]]*)\]")


def _groups(m):
    if len(m.groups()) == 4:
        if m.group(1):
            return m.group(1), m.group(2)
        return m.group(3), m.group(4)
    return (m.group(1) or m.group(2), "")


def bodies(text):
    out = {}
    for rx in (CLASS_DEF, CLASS_DEF_NO_EXT, ASSIGN_DEF):
        for m in rx.finditer(text):
            if rx is ASSIGN_DEF:
                name, base = m.group(1), m.group(2)
            else:
                name, base = _groups(m)
            if name in out:
                continue
            start = m.end() - 1
            depth = 0
            i = start
            while i < len(text):
                c = text[i]
                if c == "{":
                    depth += 1
                elif c == "}":
                    depth -= 1
                    if depth == 0:
                        break
                i += 1
            out[name] = (base, text[start:i + 1])
    return out


def model_config(name, classes, seen=None):
    """Merge a class with its ancestors; the subclass wins."""
    if seen is None:
        seen = set()
    if name in seen or name not in classes:
        return {}
    seen.add(name)
    base, body = classes[name]
    cfg = model_config(base, classes, seen) if base else {}
    cfg["_chain"] = cfg.get("_chain", []) + [name]
    for key, rx in FIELDS.items():
        hit = rx.search(body)
        if hit:
            cfg[key] = int(hit.group(1)) if key in ("profileCount", "maxDKSKeys") else hit.group(1)
    for key, rx in FLAGS.items():
        # Later assignments win: a subclass can switch a flag off again
        # (`sledConfig.isSupportSLED = !1` in ZE over NE's `!0`), which an
        # OR of truthy hits would lose.
        hits = rx.findall(body)
        if hits:
            cfg[key] = hits[-1] not in ("!1", "false")
    hit = SUPPORTED_MODELS.search(body)
    if hit:
        cfg["supportedModels"] = re.findall(r"[`'\"]([^`'\"]+)[`'\"]", hit.group(1))
    return cfg


def load_model_overrides(path):
    """Per-model fields recovered outside the bundle, keyed by USB pair + name."""
    if not path:
        return {}
    try:
        raw = json.load(open(path, encoding="utf-8"))
    except FileNotFoundError:
        return {}
    return {
        (e["vendorId"], e["productId"], e.get("name")): e.get("fields", {})
        for e in raw.get("modelConfig", [])
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bundle")
    ap.add_argument("inventory")
    ap.add_argument("-o", "--out", default="model-config.json")
    ap.add_argument(
        "--overrides",
        help="JSON of per-model fields the bundle does not carry (app v4 names, LED layout)",
    )
    args = ap.parse_args()

    overrides = load_model_overrides(args.overrides)
    text = open(args.bundle, encoding="utf-8", errors="replace").read()
    classes = bodies(text)
    devices = json.load(open(args.inventory, encoding="utf-8"))

    rows = []
    missing = 0
    for d in devices:
        cls = d.get("configClass")
        cfg = model_config(cls, classes) if cls else {}
        if cls and not cfg:
            missing += 1
        row = {
            "vendorId": d["vendorId"],
            "productId": d["productId"],
            "name": d.get("name"),
            "configClass": cls,
            "protocolId": cfg.get("protocolId"),
            "supportedModels": cfg.get("supportedModels"),
            "chain": cfg.get("_chain"),
            "magneticAxis": cfg.get("magneticAxis", False),
            "oled": cfg.get("oled", False),
            "sled": cfg.get("sled", False),
            "knob": cfg.get("knob", False),
            "profileCount": cfg.get("profileCount"),
            "maxDKSKeys": cfg.get("maxDKSKeys"),
            "macroUpdateStrategy": cfg.get("macroUpdateStrategy"),
            "layoutSymbol": cfg.get("keyboardLayout"),
            "description": d.get("description"),
        }
        key = (d["vendorId"], d["productId"], d.get("name"))
        row.update(overrides.get(key, {}))
        rows.append(row)

    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(rows, fh, indent=1, ensure_ascii=False)

    protos = {}
    for r in rows:
        protos[r["protocolId"] or "<none>"] = protos.get(r["protocolId"] or "<none>", 0) + 1
    print(f"devices            : {len(rows)}")
    print(f"config classes     : {len({r['configClass'] for r in rows if r['configClass']})}")
    print(f"classes unresolved : {missing}")
    print(f"distinct protocolId: {len(protos)}")
    for k, v in sorted(protos.items(), key=lambda kv: -kv[1]):
        print(f"   {v:3}  {k}")
    feats = {
        "magneticAxis": sum(1 for r in rows if r["magneticAxis"]),
        "oled": sum(1 for r in rows if r["oled"]),
        "sled": sum(1 for r in rows if r["sled"]),
        "knob": sum(1 for r in rows if r["knob"]),
    }
    print("feature flags:", feats)
    return 0


if __name__ == "__main__":
    sys.exit(main())
