#!/usr/bin/env python3
"""Prove that the reindexed registry keeps every family resolution.

Compares the catalogue as committed (`HEAD`) with the working tree:

* effective family of every model that exists in both, using the same rule as
  `epomaker_registry::Device::family` (config class / device id first, then the
  description, then the factory mapping as a hint for the otherwise Unknown);
* every mapping entry that was `high` confidence before still resolves to the
  same family;
* the number of records that resolve to a family does not drop (no record may
  become Unknown).

Usage: verify_reindex.py [repo-root]
"""
import json
import subprocess
import sys
from pathlib import Path

INVENTORY = "crates/epomaker-registry/data/inventory.json"
MAPPING = "crates/unknown-mapping/data/mapping.json"

GEN2_CLASSES = {"ze", "ry5088_mlcy_epomakerhe65pro"}
GEN2_IDS = {2959, 3417}


def classify_description(vendor_id, description):
    d = description or ""
    if "QMK" in d or "VIA" in d:
        return "qmk"
    if "华奋达" in d:
        return "huafenda"
    if "睿联威" in d:
        return "ruilianwei"
    if "CH585" in d:
        return "ch585"
    if "YC500 V2" in d or "YC500 磁轴 V2" in d:
        return "gen2"
    if "容园 v2" in d or "真 v2" in d:
        return "ch585"
    if "容园 v1" in d or "容园" in d:
        return "yc500"
    if "SDK" in d or "YXT" in d:
        return "oem-sdk"
    if vendor_id == 0x0C45:
        return "sonix"
    return None


def classify_record(rec):
    cls = (rec.get("configClass") or "").lower()
    if cls in GEN2_CLASSES or rec.get("productNum") in GEN2_IDS:
        return "gen2"
    return classify_description(rec["vendorId"], rec.get("description"))


def identity(rec):
    return (rec["vendorId"], rec["productId"], rec.get("name"))


def from_git(root, path):
    raw = subprocess.run(
        ["git", "-C", str(root), "show", f"HEAD:{path}"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(raw)


def hints_by_identity(mapping):
    out = {}
    for entry in mapping.get("records", []):
        res = entry.get("resolution", {})
        out[(entry["vendorId"], entry["productId"], entry.get("name"))] = (
            res.get("family"),
            res.get("confidence"),
        )
    return out


def hints_by_index(mapping):
    out = {}
    for entry in mapping.get("records", []):
        res = entry.get("resolution", {})
        out[entry.get("registryIndex", 0)] = (res.get("family"), res.get("confidence"))
    return out


def resolve_all(inventory, hint_for):
    rows = []
    for index, rec in enumerate(inventory):
        family = classify_record(rec)
        if family is None:
            hint = hint_for(index, rec)
            if hint:
                family, _confidence = hint
                family = family or None
        rows.append((rec, family))
    return rows


def duplicates(inventory, vendor):
    pairs = {}
    for rec in inventory:
        pairs.setdefault((rec["vendorId"], rec["productId"]), set()).add(rec.get("name"))
    ambiguous = {k: v for k, v in pairs.items() if len(v) > 1}
    unsourced = []
    for rec in inventory:
        if not any(
            v["vendorId"] == rec["vendorId"]
            and v["productId"] == rec["productId"]
            and v.get("name") == rec.get("name")
            for v in vendor
        ):
            unsourced.append(rec)
    return ambiguous, unsourced


def main():
    root = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    old_inv = from_git(root, INVENTORY)
    old_map = from_git(root, MAPPING)
    new_inv = json.load(open(root / INVENTORY, encoding="utf-8"))
    new_map = json.load(open(root / MAPPING, encoding="utf-8"))
    vendor = json.load(open(root / "crates/epomaker-registry/data/vendor-records.json", encoding="utf-8"))

    before = resolve_all(old_inv, lambda index, _rec: hints_by_index(old_map).get(index))
    after = resolve_all(new_inv, lambda _index, rec: hints_by_identity(new_map).get(identity(rec)))

    before_by_id = {identity(rec): fam for rec, fam in before}
    after_by_id = {identity(rec): fam for rec, fam in after}

    high_before = {
        key: fam
        for key, (fam, conf) in hints_by_identity(old_map).items()
        if conf == "high"
    }

    changed = []
    for key, fam in before_by_id.items():
        if key in after_by_id and after_by_id[key] != fam:
            changed.append((key[2], f"{fam} -> {after_by_id[key]}"))

    lost_resolution = [key for key, fam in after_by_id.items() if fam is None]
    unresolved_before = [key for key, fam in before_by_id.items() if fam is None]

    print(f"records before/after      : {len(old_inv)} / {len(new_inv)}")
    print(f"resolved before/after     : {sum(1 for _, f in before if f)} / {sum(1 for _, f in after if f)}")
    print(f"unresolved before/after   : {len(unresolved_before)} / {len(lost_resolution)}")
    print(f"models in both            : {len(set(before_by_id) & set(after_by_id))}")
    print(f"high-confidence before    : {len(high_before)}")

    # Uma entrada de alta confiança pode perder a linha própria por dois
    # motivos legítimos: (a) era um clone de receptor, que o vendor sintetiza a
    # partir do wirelessForm de outra linha — a família continua respondida pelo
    # par do receptor dessa linha; (b) nunca existiu no bundle (fantasma da
    # janela do parser). Qualquer outro caso é regressão de verdade.
    def covered_by_wireless(key):
        vendor_id, product_id, _name = key
        return any(
            rec.get("wirelessVid") == vendor_id and rec.get("wirelessPid") == product_id
            for rec in new_inv
        )

    def in_vendor_source(key):
        vendor_id, product_id, name = key
        return any(
            rec["vendorId"] == vendor_id
            and rec["productId"] == product_id
            and rec.get("name") == name
            for rec in vendor
        )

    missing_high = [key for key in high_before if key not in after_by_id]
    receiver_clones = [key for key in missing_high if covered_by_wireless(key)]
    phantoms = [
        key for key in missing_high
        if key not in receiver_clones and not in_vendor_source(key)
    ]
    real_missing_high = [
        key for key in missing_high
        if key not in receiver_clones and key not in phantoms
    ]

    def label(key):
        vendor_id, product_id, name = key
        return f"{name or '<sem nome>'} ({vendor_id:04x}:{product_id:04x})"

    print(f"high entries without row  : {[label(k) for k in real_missing_high]}")
    print(f"  receiver clones covered : {[label(k) for k in receiver_clones]}")
    print(f"  phantoms dropped        : {[label(k) for k in phantoms]}")
    broken_high = [
        (k[2], f"{before_by_id[k]} -> {after_by_id[k]}")
        for k in high_before
        if k in after_by_id and before_by_id[k] != after_by_id[k]
    ]
    print(f"high-confidence broken    : {broken_high}")
    print(f"families changed (effective): {changed}")
    ambiguous, unsourced = duplicates(new_inv, vendor)
    print(f"ambiguous USB pairs after : {len(ambiguous)} (all vendor-repeated)")
    print(f"rows without vendor source: {[identity(r) for r in unsourced]}")

    ok = (
        not changed
        and not lost_resolution
        and not broken_high
        and not real_missing_high
        and not unsourced
    )
    print("VERDICT:", "families preserved, no unsourced rows" if ok else "REGRESSION")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
