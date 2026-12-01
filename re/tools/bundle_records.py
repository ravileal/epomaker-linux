#!/usr/bin/env python3
"""Read the device records embedded in the EPOMAKER HUB bundle.

The bundle is a beautified ES module. Device records are plain object literals
inside one of several arrays:

    {
     vendorId: 12625,
     productId: 20482,
     name: `EPOMAKER RT85`,
     ...
     wirelessForm: { vendorId: 12625, productId: 20486, note: `...` },
     config: new OE,
     productNum: 2895
    }

A record's `wirelessForm` is a *nested* object that starts with the same
`vendorId:`/`productId:` pair, so a flat regex over the file invents a second
record for the receiver and then reads the next record's `name` into it. This
module instead matches braces (skipping string and template literals), keeps
only the outermost object of each record, and parses its top-level fields, so
every value belongs to the record that declares it.

Public API:
    load(path) -> list[dict]   # bundle order, duplicates kept, `line` attached
"""
from __future__ import annotations

import bisect
import re
from typing import Any

REC_START = re.compile(r"\{\s*vendorId:\s*(\d+),\s*productId:\s*(\d+),")
IDENT = re.compile(r"[$A-Za-z_][\w$]*")

_STRING_KEYS = ("name", "vendor", "protocolVersion", "id", "description", "connectionMode")
_INT_KEYS = ("reportId", "usagePage", "usage")


class BundleSyntaxError(ValueError):
    """The bundle is not shaped the way this reader expects."""


def _skip_string(s: str, i: int) -> int:
    """`i` points at an opening quote; return the index just past its close."""
    quote = s[i]
    i += 1
    while i < len(s):
        c = s[i]
        if c == "\\":
            i += 2
            continue
        if quote == "`" and c == "$" and i + 1 < len(s) and s[i + 1] == "{":
            i += 2
            depth = 1
            while i < len(s) and depth:
                if s[i] in "'\"`":
                    i = _skip_string(s, i)
                    continue
                if s[i] == "{":
                    depth += 1
                elif s[i] == "}":
                    depth -= 1
                i += 1
            continue
        if c == quote:
            return i + 1
        i += 1
    raise BundleSyntaxError("unterminated string literal")


def _matching_brace(s: str, start: int) -> int:
    """Given `start` at `{`, return the index just past the matching `}`."""
    depth = 0
    i = start
    while i < len(s):
        c = s[i]
        if c in "'\"`":
            i = _skip_string(s, i)
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise BundleSyntaxError("unbalanced braces")


def _split_fields(obj: str) -> dict[str, str]:
    """Split an object literal body into top-level `key: value` pairs."""
    body = obj[1:-1]
    chunks = []
    i = 0
    last = 0
    depth = 0
    while i < len(body):
        c = body[i]
        if c in "'\"`":
            i = _skip_string(body, i)
            continue
        if c in "{([":
            depth += 1
        elif c in "})]":
            depth -= 1
        elif c == "," and depth == 0:
            chunks.append(body[last:i])
            last = i + 1
        i += 1
    chunks.append(body[last:])

    fields = {}
    for chunk in chunks:
        chunk = chunk.strip()
        if not chunk:
            continue
        hit = re.match(r"([A-Za-z_$][\w$]*)\s*:\s*(.*)$", chunk, re.S)
        if not hit:
            raise BundleSyntaxError(f"field without a name: {chunk[:60]!r}")
        fields[hit.group(1)] = hit.group(2).strip()
    return fields


def _string(raw: str) -> str | None:
    raw = raw.strip()
    if not raw:
        return None
    if raw[0] in "'\"`":
        return (
            raw[1:-1]
            .replace("\\`", "`")
            .replace("\\'", "'")
            .replace('\\"', '"')
        )
    return raw


def _int(raw: str) -> int | None:
    try:
        return int(raw.strip())
    except ValueError:
        return None


def parse_record(obj: str) -> dict:
    """Parse one record object literal into a dict (no defaults invented)."""
    fields = _split_fields(obj)
    rec: dict[str, Any] = {}
    if "vendorId" in fields:
        rec["vendorId"] = _int(fields["vendorId"])
    if "productId" in fields:
        rec["productId"] = _int(fields["productId"])
    if "productNum" in fields:
        rec["productNum"] = _int(fields["productNum"])
    for key in _STRING_KEYS:
        if key in fields:
            rec[key] = _string(fields[key])
    for key in _INT_KEYS:
        if key in fields:
            rec[key] = _int(fields[key])
    if "config" in fields:
        value = re.sub(r"^new\s+", "", fields["config"])
        hit = IDENT.match(value)
        rec["configClass"] = hit.group(0) if hit else None
    if "wirelessForm" in fields:
        nested = fields["wirelessForm"].strip()
        if nested.startswith("{"):
            wireless = parse_record(nested)
            if wireless.get("vendorId") is not None:
                rec["wirelessVid"] = wireless["vendorId"]
            if wireless.get("productId") is not None:
                rec["wirelessPid"] = wireless["productId"]
    return rec


def load(path: str) -> list[dict]:
    """Every outermost device record in the bundle, in source order.

    Duplicates are kept (the vendor really repeats some rows with different
    `productNum`); callers that need one row per model dedupe themselves.
    """
    text = open(path, encoding="utf-8", errors="replace").read()
    newlines = [i for i, c in enumerate(text) if c == "\n"]
    records = []
    current_end = -1
    for match in REC_START.finditer(text):
        start = match.start()
        if start < current_end:
            # A nested wirelessForm block, not a record of its own.
            continue
        end = _matching_brace(text, start)
        rec = parse_record(text[start:end])
        if rec.get("vendorId") is None or rec.get("productId") is None:
            raise BundleSyntaxError(f"record at offset {start} lacks a USB id")
        rec["line"] = bisect.bisect_left(newlines, start) + 1
        records.append(rec)
        current_end = end
    return records


if __name__ == "__main__":
    import sys

    path = sys.argv[1] if len(sys.argv) > 1 else "re/vendor/bundle.pretty.js"
    rows = load(path)
    print(f"records: {len(rows)}")
    print(f"named  : {sum(1 for r in rows if r.get('name'))}")
    print(f"unique : {len({(r['vendorId'], r['productId'], r.get('name')) for r in rows})}")
