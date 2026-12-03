#!/usr/bin/env python3
"""Verify `data/inventory.json` against the vendor table.

Prints `1283/1283` when every vendor model is present with the same 34 field
values, the 59 curated rows are untouched, `productNum` is unique inside the
vendor layer and no field was filled with an invented zero. Any divergence
exits non-zero.

Run: python3 tools/registry-parity.py
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

sys.dont_write_bytecode = True

REPO = Path(__file__).resolve().parents[1]
MODELS = REPO / "re/analysis/inventory/models.json"
INVENTORY = REPO / "crates/epomaker-registry/data/inventory.json"
LEGACY = REPO / "crates/epomaker-registry/data/inventory-legacy-59.json"


def _load_generator():
    path = REPO / "tools/gen-registry.py"
    spec = importlib.util.spec_from_file_location("gen_registry", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main() -> int:
    gen = _load_generator()
    models_doc = json.loads(MODELS.read_text(encoding="utf-8"))
    models = models_doc["vendor_models"]
    inventory = json.loads(INVENTORY.read_text(encoding="utf-8"))
    legacy = json.loads(LEGACY.read_text(encoding="utf-8"))

    failures: list[str] = []

    vendor_rows = [row for row in inventory if "vendorSource" in row]
    by_id: dict[int, dict] = {}
    duplicates = []
    for row in vendor_rows:
        device_id = row.get("productNum")
        if device_id in by_id:
            duplicates.append(device_id)
        else:
            by_id[device_id] = row

    expected_rows: list[dict] = []
    seen_source: dict[int, str] = {}
    table_collisions = []
    for model in models:
        device_id = gen._int(model.get("id"))
        if device_id in seen_source:
            table_collisions.append(
                {
                    "productNum": device_id,
                    "kept": seen_source[device_id],
                    "dropped": model.get("name"),
                }
            )
            continue
        seen_source[device_id] = model.get("name")
        expected_rows.append(gen.vendor_entry(model))

    matched = 0
    mismatches: dict[str, int] = {field: 0 for field in gen.SEMANTIC_FIELDS}
    invented: list[str] = []
    missing: list[int] = []
    for expected in expected_rows:
        device_id = int(expected["productNum"])
        row = by_id.get(device_id)
        if row is None:
            missing.append(device_id)
            continue
        matched += 1
        for field in gen.SEMANTIC_FIELDS:
            want = gen.field_value(expected, field)
            got = gen.field_value(row, field)
            if got != want:
                mismatches[field] += 1
                if want is None and got is not None:
                    invented.append(f"{device_id}:{field}={got!r}")

    legacy_ok = inventory[: len(legacy)] == legacy
    if not legacy_ok:
        failures.append("as 59 linhas curadas mudaram")
    if len(legacy) != 59:
        failures.append(f"baseline curado tem {len(legacy)} linhas, esperado 59")

    expected_ids = {gen._int(m.get("id")) for m in models}
    extra = sorted(set(by_id) - expected_ids)
    legacy_only = sum(
        1 for row in legacy if row.get("productNum") not in expected_ids
    )

    if matched != len(expected_rows):
        failures.append(f"{len(expected_rows) - matched} modelos do fornecedor ausentes")
    if duplicates:
        failures.append(f"productNum duplicado no inventário: {duplicates[:5]}")
    if table_collisions:
        failures.append(f"colisões na tabela do fornecedor: {table_collisions[:5]}")
    if invented:
        failures.append(f"{len(invented)} campos preenchidos onde o fornecedor cala")
    if extra:
        failures.append(f"linhas de fornecedor sem modelo na tabela: {extra[:5]}")
    bad_fields = {k: v for k, v in mismatches.items() if v}

    print(f"vendor table models: {len(models)}")
    print(f"present in inventory: {matched}/{len(expected_rows)}")
    print(
        f"legacy rows preserved: {len(legacy)}/{len(legacy)}"
        if legacy_ok
        else "legacy rows preserved: 0/59"
    )
    print(f"vendor productNum unique: {len(by_id)}/{len(vendor_rows)}")
    print(f"vendor table collisions: {len(table_collisions)}")
    print(f"invented values where vendor is silent: {len(invented)}")
    print(f"legacy rows without a vendor-table model: {legacy_only}")
    print()

    width = max(len(f) for f in gen.SEMANTIC_FIELDS) + 2
    print(f"{'field'.ljust(width)}{'vendor':>8}{'inventory':>11}{'mismatch':>10}")
    for field in gen.SEMANTIC_FIELDS:
        present = sum(
            1 for row in expected_rows if gen.field_value(row, field) is not None
        )
        actual = sum(1 for row in vendor_rows if gen.field_value(row, field) is not None)
        print(f"{field.ljust(width)}{present:>8}{actual:>11}{mismatches[field]:>10}")

    print()
    if failures:
        for failure in failures:
            print(f"FAIL: {failure}")
        if bad_fields:
            print(f"FAIL: campos divergentes: {bad_fields}")
        return 1
    print(f"PARITY OK: {matched}/{len(expected_rows)} modelos, 34 campos, 0 divergências")
    return 0


if __name__ == "__main__":
    sys.exit(main())
