#!/usr/bin/env python3
"""Extract the model layer (the vendor's 1283-model catalogue) into
`re/analysis/coverage/model.jsonl`, with status judged by *real* support.

A row in our registry is data, not support: it says the vendor published the
model, not that the CLI can drive the board. So the per-model status is:

    registered + family with a codec of ours + USB pair resolved -> COVERED
    registered, family has no codec of ours                       -> PARTIAL
    absent from our registry                                      -> MISSING

The family is never typed by hand here. It comes from our own mapping,
`crates/unknown-mapping/data/mapping.json` (`resolution.family`, keyed by
`(vendorId, productId, name)`), whose generator reads the vendor's
`protoFamily` + family chunk; `protoFamily` is the fallback for the rare row
the mapping does not carry. The same data feeds `family-baseline.json`.

"Family with a codec" is read from the code, not from a list in this script:
a family counts only when

  * it is a variant of `epomaker_registry::Family` (parsed from
    `crates/epomaker-registry/src/lib.rs`) — a family the registry cannot name
    is a family the CLI cannot select, so a model resolved to it cannot be
    driven; and
  * the codec crate implementing it exists under `crates/`.

That pair of checks is what makes `pan1080` (pan1080/pan1076 mice and one
dongle) PARTIAL: the vendor names the family, but our `Family` enum has no
`Pan1080` variant — `epomaker backup 3151 4026` refuses with "nenhuma família
reversível no catálogo". The mapping also shows that many models whose *name*
says pan1086/ry6602/ry6609/ry5088 actually carry `royuan.fea.v1` (gen2) or
`royuan.fea.v1b` (yc500) in `protoFamily`; those are COVERED because the
protocol family, not the silicon in the label, is what the codec speaks.

"USB pair resolved" is the same condition the CLI needs to open a board: the
registry row answers with a wired `(vendorId, productId)` and a `productNum`
(the id the board returns in the `0x8F` reply), and the model id is that
`productNum`.

`source` is the vendor bundle line the model came from; `ours` is the physical
line of `productNum` in our inventory (last occurrence, since the 59 legacy
rows come first and `vendorSource` rows after them). If the row disappears the
item becomes MISSING with `ours = null` instead of silently vanishing.

Uso:
    python3 tools/extract-layer-model.py            # reescreve o JSONL
    python3 tools/extract-layer-model.py --check    # compara, não grava
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
MODELS = ROOT / "re/analysis/inventory/models.json"
INVENTORY = ROOT / "crates/epomaker-registry/data/inventory.json"
MAPPING = ROOT / "crates/unknown-mapping/data/mapping.json"
REGISTRY_LIB = ROOT / "crates/epomaker-registry/src/lib.rs"
CRATES = ROOT / "crates"
OUT = ROOT / "re/analysis/coverage/model.jsonl"
PRODUCT_LINE = re.compile(r'"productNum":\s*(\d+)')

# `protoFamily` declared by the vendor -> our protocol family key. This is the
# fallback for a row the mapping does not carry; it mirrors
# `tools/gen-family-mapping.py::PROTO_FAMILY` and is not the primary source.
PROTO_FAMILY = {
    "royuan.fea.v1": "gen2",
    "royuan.fea.v1b": "yc500",
    "ch585.mouse": "ch585",
    "pan1080.mouse": "pan1080",
    "dongle.base": "ch585",
}

# Family key -> variant of `epomaker_registry::Family`. The variant name is
# what the parser below looks for; a family without a variant is unsupported.
FAMILY_VARIANT = {
    "yc500": "royuanyc500",
    "gen2": "royuangen2",
    "ch585": "royuanch585",
    "qmk": "qmkvia",
    "ruilianwei": "ruilianwei",
    "oem-sdk": "oemsdk",
    "sonix": "sonix",
    "huafenda": "huafenda",
}

# Family key -> codec crate that implements it. `pan1080` has no crate of its
# own (the `ch585-codec` module of the same name is not selectable through the
# registry), so it is absent on purpose.
CODEC_CRATE = {
    "gen2": "royuan-codec",
    "yc500": "royuan-codec",
    "ch585": "ch585-codec",
    "qmk": "via-codec",
    "ruilianwei": "ruilianwei-codec",
    "oem-sdk": "oemsdk-codec",
    "sonix": "sonix-codec",
}


def registry_families() -> set[str]:
    """Lower-case variants of `pub enum Family` in the registry crate."""
    text = REGISTRY_LIB.read_text(encoding="utf-8")
    match = re.search(r"pub enum Family \{(.*?)\n\}", text, re.S)
    if match is None:
        raise SystemExit("enum Family não encontrado em epomaker-registry")
    return {
        name.lower()
        for name in re.findall(r"^\s{4}([A-Z][A-Za-z0-9]*),", match.group(1), re.M)
    }


def codec_families() -> set[str]:
    """Families our code can actually select *and* has a codec crate for."""
    known = registry_families()
    supported: set[str] = set()
    for family, crate in CODEC_CRATE.items():
        if FAMILY_VARIANT.get(family) not in known:
            continue
        if (CRATES / crate / "Cargo.toml").is_file():
            supported.add(family)
    return supported


def inventory_lines() -> dict[int, int]:
    """productNum -> last line where it appears (vendor rows win over legacy)."""
    found: dict[int, int] = {}
    for number, line in enumerate(INVENTORY.read_text(encoding="utf-8").splitlines(), 1):
        match = PRODUCT_LINE.search(line)
        if match:
            found[int(match.group(1))] = number
    return found


def proto_family_key(raw: str) -> str:
    return re.sub(r"\s*\(.*\)\s*$", "", raw)


def mapping_families() -> dict[tuple, str]:
    """(vendorId, productId, name) -> family, from our mapping."""
    raw = json.loads(MAPPING.read_text(encoding="utf-8"))
    out: dict[tuple, str] = {}
    for record in raw.get("records", []):
        family = (record.get("resolution") or {}).get("family")
        if not family:
            continue
        key = (record.get("vendorId"), record.get("productId"), record.get("name"))
        out.setdefault(key, family)
    return out


def family_for(row: dict, by_identity: dict[tuple, str]) -> str | None:
    identity = (row.get("vendorId"), row.get("productId"), row.get("name"))
    family = by_identity.get(identity)
    if family:
        return family
    raw = row.get("protoFamily")
    if raw:
        return PROTO_FAMILY.get(proto_family_key(raw))
    return None


def pair_resolved(row: dict, device_id: int) -> bool:
    """The model answers a wired USB pair and its own `productNum`."""
    return (
        row.get("vendorId") is not None
        and row.get("productId") is not None
        and row.get("productNum") is not None
        and int(row["productNum"]) == device_id
    )


def build() -> list[dict]:
    models = json.loads(MODELS.read_text(encoding="utf-8"))["vendor_models"]
    inventory = json.loads(INVENTORY.read_text(encoding="utf-8"))
    by_id: dict[int, dict] = {}
    vendor_by_id: dict[int, dict] = {}
    for row in inventory:
        device_id = row.get("productNum")
        if device_id is None:
            continue
        device_id = int(device_id)
        by_id.setdefault(device_id, row)
        if row.get("vendorSource") is not None:
            vendor_by_id.setdefault(device_id, row)
    lines = inventory_lines()
    by_identity = mapping_families()
    supported = codec_families()

    rows: list[dict] = []
    for model in models:
        device_id = int(model["id"])
        row = vendor_by_id.get(device_id) or by_id.get(device_id)
        ours = None
        reason = None
        if row is None:
            status = "MISSING"
            reason = "modelo do fornecedor ausente do api registry"
        else:
            ours = f"{INVENTORY.relative_to(ROOT)}:{lines[device_id]}"
            family = family_for(row, by_identity)
            if family is None:
                status = "PARTIAL"
                reason = "registrado, família não resolvida no mapeamento"
            elif not pair_resolved(row, device_id):
                status = "PARTIAL"
                reason = "registrado, sem par USB resolvido"
            elif family not in supported:
                status = "PARTIAL"
                reason = f"registrado, sem codec para a família {family}"
            else:
                status = "COVERED"

        source = model.get("src") or f"{model.get('line', 1)}"
        source = str(source).split("@")[0]
        rows.append(
            {
                "id": f"model.{device_id}",
                "layer": "model",
                "name": model.get("displayName") or model.get("name") or str(device_id),
                "source": source,
                "ours": ours,
                "status": status,
                "reason": reason,
            }
        )

    rows.sort(key=lambda r: r["id"])
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        dup = sorted({i for i in ids if ids.count(i) > 1})
        raise SystemExit(f"id duplicado no extrator model: {dup[:5]}")
    if len(rows) != len(models):
        raise SystemExit(f"{len(rows)} itens para {len(models)} modelos")
    return rows


def render(rows: list[dict]) -> str:
    return "".join(
        json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n" for r in rows
    )


def main() -> int:
    rows = build()
    payload = render(rows)
    if "--check" in sys.argv[1:]:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != payload:
            print(f"fora de sincronia: {OUT.relative_to(ROOT)}", file=sys.stderr)
            return 1
        print(f"ok: {OUT.relative_to(ROOT)} em sincronia ({len(rows)} itens)")
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(payload, encoding="utf-8")
    counts: dict[str, int] = {}
    for row in rows:
        counts[row["status"]] = counts.get(row["status"], 0) + 1
    print(f"{OUT.relative_to(ROOT)}: {len(rows)} itens; {counts}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
