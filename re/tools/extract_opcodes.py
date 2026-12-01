#!/usr/bin/env python3
"""Extract named command tables from the EPOMAKER bundles.

The vendor code keeps command vocabularies as constant objects, e.g.

    kF = { COMMUNICATION_START: 1, GET_DEVICE_INFO: 16, GET_KEY: 18, ... }

Those tables are the protocol, independent of any single model. This tool finds
every enum-like object with SCREAMING_CASE numeric keys and keeps the ones whose
names look like commands or protocol constants.

Usage: extract_opcodes.py <bundle.pretty.js> [more.js ...] -o opcodes.json
"""
import argparse
import json
import re
import sys

OBJ_START = re.compile(r"([A-Za-z_$][\w$]*)\s*=\s*\{")
KEY = re.compile(r"([A-Z][A-Z0-9_]{2,40})\s*:\s*(\d+)")

# A table is a command vocabulary when its keys talk about transport, not about
# keycodes (the 755-entry keycode map is a translation table, not a command set).
SIGNALS = (
    "GET_", "SET_", "READ_", "WRITE_", "COMMUNICATION_", "FLASH_", "INIT_",
    "LED", "MATRIX", "MACRO", "DEVICE_INFO", "PROTOCOL", "REPORT", "USAGE",
    "OTA", "FIRMWARE", "PROFILE", "SLEEP", "DEBOUNCE", "MAGNETIC", "OLED",
    "HZ_", "FUNC_",
)
EXCLUDE = ("KC_", "XXXXXX")


def scan(text):
    out = []
    for m in OBJ_START.finditer(text):
        name = m.group(1)
        i = m.end() - 1
        depth = 0
        while i < len(text):
            c = text[i]
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    break
            i += 1
        body = text[m.end():i]
        keys = KEY.findall(body)
        if len(keys) < 3:
            continue
        joined = " ".join(k for k, _ in keys)
        if any(k.startswith(EXCLUDE) for k, _ in keys[:3]):
            continue
        if not any(s in joined for s in SIGNALS):
            continue
        line = text.count("\n", 0, m.start()) + 1
        out.append(
            {
                "object": name,
                "line": line,
                "entries": {k: int(v) for k, v in keys},
            }
        )
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bundles", nargs="+")
    ap.add_argument("-o", "--out", default="opcodes.json")
    args = ap.parse_args()

    tables = []
    for path in args.bundles:
        text = open(path, encoding="utf-8", errors="replace").read()
        for t in scan(text):
            t["source"] = path.rsplit("/", 1)[-1]
            tables.append(t)

    tables.sort(key=lambda t: -len(t["entries"]))
    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(tables, fh, indent=1, ensure_ascii=False)

    print(f"command tables found: {len(tables)}")
    for t in tables[:12]:
        names = list(t["entries"])[:8]
        print(f"  {t['source']}:{t['line']} {t['object']} ({len(t['entries'])}) -> {', '.join(names)}")
    total = sum(len(t["entries"]) for t in tables)
    print(f"total named entries : {total}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
