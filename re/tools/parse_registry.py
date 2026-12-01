#!/usr/bin/env python3
"""Extract the device registry embedded in the EPOMAKER HUB bundle.

Device records look like:

    {
     vendorId: 12625,
     productId: 20482,
     name: `EPOMAKER RT85`,
     vendor: `Vendor A`,
     reportId: 0,
     protocolVersion: `1.0.0`,
     usagePage: 65535,
     usage: 2,
     id: `3151-5002-RT85-2895`,
     wirelessForm: {
      vendorId: 12625,
      productId: 20486,
      note: `RT85 2.4G receiver`
     },
     description: `...`,
     config: new OE,
     productNum: 2895
    }

The records are read brace-first by `bundle_records.py`, not by a sliding
text window: `productId`, `name`, `config` and `productNum` are taken from the
object that declares them, and a record's nested `wirelessForm` becomes that
record's `wirelessPid` instead of a second catalogue row. Records that the
vendor really repeats (same USB pair and name, different `productNum`) are
collapsed to their first occurrence, one row per model identity.

`--vendor-index` dumps every outermost record the bundle publishes (including
repeated rows and their source line) so the registry tests can prove that a
(USB pair, name) row really exists in the vendor source.

Usage: parse_registry.py <bundle.pretty.js> [-o inventory.json]
                         [--vendor-index vendor-records.json]
                         [--overrides record-overrides.json]
"""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import bundle_records  # noqa: E402

# Fields emitted in this order; only the ones the bundle actually declares.
FIELD_ORDER = (
    "vendorId",
    "productId",
    "name",
    "vendor",
    "reportId",
    "protocolVersion",
    "usagePage",
    "usage",
    "id",
    "description",
    "configClass",
    "productNum",
    "wirelessVid",
    "wirelessPid",
    "connectionMode",
)


def identity(rec):
    return (rec["vendorId"], rec["productId"], rec.get("name"))


def load_overrides(path):
    """Optional vendored corrections, keyed by (vendorId, productId, name)."""
    if not path:
        return {}
    try:
        raw = json.load(open(path, encoding="utf-8"))
    except FileNotFoundError:
        return {}
    out = {}
    for entry in raw.get("records", []):
        key = (entry["vendorId"], entry["productId"], entry.get("name"))
        out[key] = entry.get("fields", {})
    return out


def build(records, overrides):
    seen = set()
    rows = []
    for rec in records:
        key = identity(rec)
        if key in seen:
            continue
        seen.add(key)
        row = {field: rec[field] for field in FIELD_ORDER if rec.get(field) is not None}
        # `productNum: 0` is the bundle's "no device id"; the old catalogue
        # omitted it and no resolver may match on 0.
        if row.get("productNum") == 0:
            del row["productNum"]
        row.update(overrides.get(key, {}))
        rows.append(row)
    return rows


def vendor_index(records):
    """Every outermost record, source order, with the line it starts on."""
    out = []
    for rec in records:
        out.append(
            {
                "vendorId": rec["vendorId"],
                "productId": rec["productId"],
                "name": rec.get("name"),
                "configClass": rec.get("configClass"),
                "productNum": rec.get("productNum") or None,
                "wirelessVid": rec.get("wirelessVid"),
                "wirelessPid": rec.get("wirelessPid"),
                "line": rec["line"],
            }
        )
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bundle")
    ap.add_argument("-o", "--out", default="inventory.json")
    ap.add_argument(
        "--vendor-index",
        help="write every vendor record (with source line) to this JSON file",
    )
    ap.add_argument(
        "--overrides",
        help="JSON of record fields the HUB bundle omits (app v4 displayName etc.)",
    )
    args = ap.parse_args()

    records = bundle_records.load(args.bundle)
    if not records:
        print("no records found", file=sys.stderr)
        return 1

    rows = build(records, load_overrides(args.overrides))
    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(rows, fh, indent=1, ensure_ascii=False)

    if args.vendor_index:
        with open(args.vendor_index, "w", encoding="utf-8") as fh:
            json.dump(vendor_index(records), fh, indent=1, ensure_ascii=False)

    print(f"vendor records : {len(records)} ({sum(1 for r in records if r.get('name'))} named)")
    print(f"catalogue rows : {len(rows)} -> {args.out}")
    if args.vendor_index:
        print(f"vendor index   : {len(records)} -> {args.vendor_index}")
    wireless = sum(1 for r in rows if "wirelessPid" in r)
    print(f"wireless pairs : {wireless}")
    duplicates = sum(1 for i, r in enumerate(rows) if any(
        identity(other) == identity(r) for other in rows[:i]
    ))
    print(f"duplicate rows : {duplicates}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
