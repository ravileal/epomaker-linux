#!/usr/bin/env python3
"""Map every device record in the EPOMAKER HUB bundle to the opcodes its own
config class actually sends.

The bundle is a beautified ES module. Device records end with `config: new PE`,
and each `class PE extends XE { ... }` carries the command vocabulary for that
model: calls like `sendCommand([...ND([143, 0, ...])])` build a 64-byte packet
whose first byte is the opcode.

Output: model-capabilities.json — one record per device with family, config
class, opcodes used and method names, so a driver can be data-driven instead of
per-model.

Usage: extract_classes.py <bundle.pretty.js> <inventory.json> [-o out.json]
"""
import argparse
import json
import re
import sys

CLASS_DEF = re.compile(
    r"(?:\bclass\s+([A-Za-z_$][\w$]*)\s+extends\s+([A-Za-z_$][\w$]*)|"
    r"\b([A-Za-z_$][\w$]*)\s*=\s*class\s+extends\s+([A-Za-z_$][\w$]*))\s*\{"
)
CLASS_DEF_NO_EXT = re.compile(
    r"(?:\bclass\s+([A-Za-z_$][\w$]*)|"
    r"\b([A-Za-z_$][\w$]*)\s*=\s*class)\s*\{"
)
SEND_CMD = re.compile(r"sendCommand\(\s*\[\s*\.\.\.\s*([A-Za-z_$][\w$]*)\(\s*\[([^\]]{0,120})\]")
METHOD = re.compile(r"\n\s{0,6}(?:async\s+)?([a-zA-Z_$][\w$]{2,40})\s*\([^)]*\)\s*\{")


def _groups(m):
    """Return (name, base) from either alternative of the combined regexes."""
    if len(m.groups()) == 4:
        if m.group(1):
            return m.group(1), m.group(2)
        return m.group(3), m.group(4)
    return (m.group(1) or m.group(2), "")


def class_bodies(text):
    """Name -> (base, body) for every class definition in the bundle."""
    out = {}
    for m in CLASS_DEF.finditer(text):
        name, base = _groups(m)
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
    for m in CLASS_DEF_NO_EXT.finditer(text):
        name, _ = _groups(m)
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
        out[name] = ("", text[start:i + 1])
    return out


def opcodes_of(body):
    ops = set()
    for m in SEND_CMD.finditer(body):
        nums = re.findall(r"\d+", m.group(2))
        if nums:
            ops.add(int(nums[0]))
    return sorted(ops)


def methods_of(body):
    names = []
    for m in METHOD.finditer(body):
        n = m.group(1)
        if n not in ("if", "for", "while", "switch", "catch", "return"):
            names.append(n)
    return sorted(set(names))


def resolve(name, classes, seen=None):
    """Union of opcodes/methods up the inheritance chain."""
    if seen is None:
        seen = set()
    if name in seen or name not in classes:
        return set(), set()
    seen.add(name)
    base, body = classes[name]
    ops = set(opcodes_of(body))
    meths = set(methods_of(body))
    if base:
        b_ops, b_meths = resolve(base, classes, seen)
        ops |= b_ops
        meths |= b_meths
    return ops, meths


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bundle")
    ap.add_argument("inventory")
    ap.add_argument("-o", "--out", default="model-capabilities.json")
    args = ap.parse_args()

    text = open(args.bundle, encoding="utf-8", errors="replace").read()
    classes = class_bodies(text)
    devices = json.load(open(args.inventory, encoding="utf-8"))

    rows = []
    unresolved = 0
    for d in devices:
        cls = d.get("configClass")
        ops, meths = (set(), set())
        if cls and cls in classes:
            ops, meths = resolve(cls, classes)
        elif cls:
            unresolved += 1
        rows.append(
            {
                "vendorId": d["vendorId"],
                "productId": d["productId"],
                "name": d.get("name"),
                "usagePage": d.get("usagePage"),
                "usage": d.get("usage"),
                "configClass": cls,
                "baseClass": classes.get(cls, ("", ""))[0] if cls else None,
                "opcodes": sorted(ops),
                "methods": sorted(meths)[:40],
                "description": d.get("description"),
            }
        )

    json.dump(rows, open(args.out, "w", encoding="utf-8"), indent=1, ensure_ascii=False)

    all_ops = sorted({op for r in rows for op in r["opcodes"]})
    print(f"classes parsed     : {len(classes)}")
    print(f"devices exported   : {len(rows)}")
    print(f"config classes     : {len({r['configClass'] for r in rows if r['configClass']})}")
    print(f"classes unresolved : {unresolved}")
    print(f"distinct opcodes   : {len(all_ops)} -> {all_ops}")
    with_ops = sum(1 for r in rows if r["opcodes"])
    print(f"devices with ops   : {with_ops}/{len(rows)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
