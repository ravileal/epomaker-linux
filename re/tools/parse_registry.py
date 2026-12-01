#!/usr/bin/env python3
"""Extract the device registry embedded in the EPOMAKER HUB bundle.

The bundle is a beautified Vite/rolldown ES module. Device records look like:

    {
      vendorId: 12625,
      productId: 20482,
      name: `EPOMAKER RT85`,
      vendor: `Vendor A`,
      reportId: 0,
      protocolVersion: `1.0.0`,
      usagePage: 65535,
      usage: 2,
      id: `...`,
      wirelessForm: { ... },
      description: `...`,
      config: new PE
    }

Usage: parse_registry.py <bundle.pretty.js> [-o inventory.json]
"""
import argparse
import json
import re
import sys

REC_START = re.compile(r"\{\s*vendorId:\s*(\d+),\s*productId:\s*(\d+),")
FIELD = {
    "name": re.compile(r"\n\s*name:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "vendor": re.compile(r"\n\s*vendor:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "reportId": re.compile(r"\n\s*reportId:\s*(\d+)"),
    "protocolVersion": re.compile(r"\n\s*protocolVersion:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "usagePage": re.compile(r"\n\s*usagePage:\s*(\d+)"),
    "usage": re.compile(r"\n\s*usage:\s*(\d+)"),
    "id": re.compile(r"\n\s*id:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "description": re.compile(r"\n\s*description:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "configClass": re.compile(r"\n\s*config:\s*new\s+([A-Za-z_$][\w$]*)"),
    "connectionMode": re.compile(r"\n\s*connectionMode:\s*[`'\"]([^`'\"]*)[`'\"]"),
    "wirelessVid": re.compile(r"wirelessForm:\s*\{\s*\nvendorId:\s*(\d+),\s*\n\s*productId:\s*(\d+)"),
}


def parse(path):
    text = open(path, encoding="utf-8", errors="replace").read()
    out = []
    seen = set()
    for m in REC_START.finditer(text):
        vid, pid = int(m.group(1)), int(m.group(2))
        window = text[m.start():m.start() + 4000]
        rec = {"vendorId": vid, "productId": pid}
        for key, rx in FIELD.items():
            hit = rx.search(window)
            if not hit:
                continue
            if key == "wirelessVid":
                rec["wirelessVid"], rec["wirelessPid"] = int(hit.group(1)), int(hit.group(2))
            elif key in ("reportId", "usagePage", "usage"):
                rec[key] = int(hit.group(1))
            else:
                rec[key] = hit.group(1)
        key = (vid, pid, rec.get("name"))
        if key in seen:
            continue
        seen.add(key)
        out.append(rec)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bundle")
    ap.add_argument("-o", "--out", default="inventory.json")
    args = ap.parse_args()

    recs = parse(args.bundle)
    if not recs:
        print("no records found", file=sys.stderr)
        return 1
    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(recs, fh, indent=1, ensure_ascii=False)
    print(f"records: {len(recs)} -> {args.out}")

    vids = {}
    for r in recs:
        vids[r["vendorId"]] = vids.get(r["vendorId"], 0) + 1
    print("top vendorIds:", sorted(vids.items(), key=lambda kv: -kv[1])[:8])
    vendors = {}
    for r in recs:
        vendors[r.get("vendor", "?")] = vendors.get(r.get("vendor", "?"), 0) + 1
    print("vendor fields:", sorted(vendors.items(), key=lambda kv: -kv[1])[:10])
    classes = {}
    for r in recs:
        classes[r.get("configClass", "?")] = classes.get(r.get("configClass", "?"), 0) + 1
    print("config classes:", sorted(classes.items(), key=lambda kv: -kv[1]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
