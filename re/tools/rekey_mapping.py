#!/usr/bin/env python3
"""Re-key `crates/unknown-mapping/data/mapping.json` by model identity.

The old file addressed rows by `registryIndex`, an array slot. That slot moved
the moment `parse_registry.py` stopped emitting the receiver rows it used to
invent from a record's `wirelessForm`, and a positional mapping would then
silently attach, say, the HE75 V2 TMR resolution to the HE75 Mag.

This step keeps the evidence already collected for every real model (factory
class chain, protocol module, citations) but stores it under
`(vendorId, productId, name)`. Rows whose identity no longer exists in the
registry were parser-window phantoms and are dropped; `registryIndex` is still
written, recomputed, for readers that have not migrated yet, but nothing here
depends on it.

The result is verified in the same run: every record the description cannot
classify must have exactly one entry, and every entry must name a real
registry row.

Usage: rekey_mapping.py <inventory.json> <mapping.json> [-o mapping.json]
"""
import argparse
import json
import sys

CANONICAL_FAMILIES = {
    "yc500",
    "gen2",
    "ch585",
    "qmk",
    "ruilianwei",
    "oem-sdk",
    "huafenda",
    "sonix",
}


def classify_description(vendor_id, description):
    """Mirror of `epomaker_registry::Family::classify` (description only)."""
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


def identity(rec):
    return (rec["vendorId"], rec["productId"], rec.get("name"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("inventory")
    ap.add_argument("mapping")
    ap.add_argument("-o", "--out")
    args = ap.parse_args()

    inventory = json.load(open(args.inventory, encoding="utf-8"))
    mapping = json.load(open(args.mapping, encoding="utf-8"))

    by_identity = {identity(rec): (i, rec) for i, rec in enumerate(inventory)}
    resolved_by_description = {
        identity(rec): classify_description(rec["vendorId"], rec.get("description"))
        for rec in inventory
    }

    rows = []
    dropped = []
    for entry in mapping.get("records", []):
        key = (entry["vendorId"], entry["productId"], entry.get("name"))
        found = by_identity.get(key)
        if not found:
            dropped.append((key, entry.get("resolution", {}).get("family")))
            continue
        index, rec = found
        family = entry.get("resolution", {}).get("family")
        if family not in CANONICAL_FAMILIES:
            raise SystemExit(f"resolution sem família canônica em {key}: {family}")
        row = {
            "registryIndex": index,
            "vendorId": rec["vendorId"],
            "productId": rec["productId"],
            "name": rec.get("name"),
            "description": rec.get("description"),
            "configClass": rec.get("configClass"),
        }
        entry["resolution"].pop("registryIndex", None)
        if entry.get("configClass") and rec.get("configClass") != entry["configClass"]:
            entry["resolution"].setdefault("notes", []).append(
                f"configClass do registro corrigido de {entry['configClass']} "
                f"para {rec['configClass']} (bundle: config: {rec['configClass']})."
            )
        row["resolution"] = entry["resolution"]
        rows.append(row)

    rows.sort(key=lambda r: r["registryIndex"])

    unknown = [
        rec
        for rec in inventory
        if resolved_by_description[identity(rec)] is None
    ]
    unknown_ids = {identity(rec) for rec in unknown}
    mapped_ids = {(r["vendorId"], r["productId"], r.get("name")) for r in rows}
    if unknown_ids != mapped_ids:
        missing = sorted(unknown_ids - mapped_ids)
        extra = sorted(mapped_ids - unknown_ids)
        raise SystemExit(
            f"mapping e registry discordam: faltam {missing}, sobram {extra}"
        )

    out = dict(mapping)
    out["registry"] = "crates/epomaker-registry/data/inventory.json"
    out["registryRecords"] = len(inventory)
    out["recordsTotalUnknown"] = len(unknown)
    out["keyedBy"] = "vendorId + productId + name"
    out["records"] = rows

    target = args.out or args.mapping
    with open(target, "w", encoding="utf-8") as fh:
        json.dump(out, fh, indent=1, ensure_ascii=False)

    print(f"registry rows     : {len(inventory)}")
    print(f"description-unknown: {len(unknown)}")
    print(f"mapping rows      : {len(rows)}")
    print(f"dropped phantoms  : {len(dropped)}")
    # Nem toda entrada descartada é fantasma: o vendor sintetiza o clone do
    # receptor 2.4G a partir do wirelessForm de outra linha (ex.: 0x5052 é o
    # par do receptor do TH80 V2). Nesses casos a família continua respondida
    # pelo par do receptor da linha sobrevivente; só o resto é fantasma.
    for key, family in dropped:
        parent = next(
            (
                rec
                for rec in inventory
                if (rec.get("wirelessVid"), rec.get("wirelessPid")) == (key[0], key[1])
            ),
            None,
        )
        if parent:
            print(
                f"  receptor clone {key} ({family}) -> linha "
                f"{parent.get('name')} ({parent['vendorId']:04x}:{parent['productId']:04x})"
            )
        else:
            print(f"  phantom {key} ({family}): sem linha nem par de receptor no registry")
    families = {}
    for row in rows:
        fam = row["resolution"]["family"]
        families[fam] = families.get(fam, 0) + 1
    print("families          :", dict(sorted(families.items(), key=lambda kv: -kv[1])))
    print(f"wrote             : {target}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
