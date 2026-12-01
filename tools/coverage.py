#!/usr/bin/env python3
"""Compute the project coverage report from real repository state.

Two layers of number, deliberately separated:

* **Measured** — counts derived from data in the repo: models with a codec,
  families with hardware proof, tests that actually ran, command names with
  evidence. These are facts; the script reads them, it does not estimate them.
* **Weighted estimate** — a single percentage built from `coverage-state.json`,
  where every layer carries an explicit weight and an explicit progress value
  with the evidence that justifies it. Change the weights and the number moves;
  that is the point — the model is contestable, the counts are not.

Usage: tools/coverage.py [--json]
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load(rel):
    path = os.path.join(ROOT, rel)
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def crates():
    d = os.path.join(ROOT, "crates")
    return sorted(x for x in os.listdir(d) if os.path.isdir(os.path.join(d, x)))


def codec_for(family, present):
    table = {
        "RoyuanYc500": "royuan-codec",
        "RoyuanGen2": "royuan-codec",
        "QmkVia": "via-codec",
        "Sonix": "sonix-codec",
        "Ruilianwei": "ruilianwei-codec",
        "RoyuanCh585": "ch585-codec",
        "OemSdk": "oemsdk-codec",
        "Unknown": None,
    }
    name = table.get(family)
    return name if name in present else None


def main():
    inventory = load("crates/epomaker-registry/data/inventory.json")
    state = load("tools/coverage-state.json")
    present = set(crates())

    # Optional: mapping that resolves records the family classifier could not.
    mapping: dict[tuple, str] = {}
    map_path = os.path.join(ROOT, "crates/unknown-mapping/data/mapping.json")
    if os.path.exists(map_path):
        raw = load("crates/unknown-mapping/data/mapping.json")
        rows = raw.get("records", []) if isinstance(raw, dict) else raw
        canonical = {
            "yc500": "RoyuanYc500",
            "gen2": "RoyuanGen2",
            "ch585": "RoyuanCh585",
            "qmk": "QmkVia",
            "ruilianwei": "Ruilianwei",
            "oem-sdk": "OemSdk",
        }
        for row in rows:
            fam = (row.get("resolution") or {}).get("family")
            # Keyed by model identity, not array slot: the mapping moves with
            # the record when the registry is reindexed.
            key = (row.get("vendorId"), row.get("productId"), row.get("name"))
            mapping[key] = canonical.get(fam, fam)

    sys.path.insert(0, os.path.join(ROOT, "tools"))
    # Same authority rule as epomaker_registry::Family::classify_record: a
    # config class whose opcode table is the gen2 one, or a known device id
    # (the value the board returns in the 0x8F identity reply), wins over the
    # prose description. Keep this in sync with lib.rs.
    gen2_classes = {"ze", "ry5088_mlcy_epomakerhe65pro"}
    gen2_device_ids = {2959, 3417}
    families = {}
    for rec in inventory:
        desc = rec.get("description") or ""
        fam = "Unknown"
        config_class = (rec.get("configClass") or "").lower()
        if config_class in gen2_classes or rec.get("productNum") in gen2_device_ids:
            fam = "RoyuanGen2"
        else:
            for needle, name in (
                ("QMK", "QmkVia"),
                ("VIA", "QmkVia"),
                ("睿联威", "Ruilianwei"),
                ("CH585", "RoyuanCh585"),
                ("YC500 V2", "RoyuanGen2"),
                ("YC500 磁轴 V2", "RoyuanGen2"),
                ("容园 v2", "RoyuanCh585"),
                ("真 v2", "RoyuanCh585"),
                ("容园", "RoyuanYc500"),
                ("SDK", "OemSdk"),
                ("YXT", "OemSdk"),
            ):
                if needle in desc:
                    fam = name
                    break
        # Same rule as the Rust classifier: the factory-chain mapping only
        # overrides records the description could not resolve.
        if fam == "Unknown":
            fam = mapping.get(
                (rec.get("vendorId"), rec.get("productId"), rec.get("name")),
                "Unknown",
            )
        families[fam] = families.get(fam, 0) + 1

    total = len(inventory)
    covered = sum(n for fam, n in families.items() if codec_for(fam, present))
    coverage = covered / total if total else 0.0

    print(f"registro do fornecedor : {total} modelos")
    for fam, n in sorted(families.items(), key=lambda kv: -kv[1]):
        codec = codec_for(fam, present) or "—"
        print(f"  {fam:<14} {n:>3}  codec: {codec}")
    print(f"modelos com codec      : {covered}/{total} = {coverage:.0%}")

    layers = state["layers"]
    est = 0.0
    print("\ncamada                         peso  progresso  contribuição  evidência")
    for layer in layers:
        contrib = layer["weight"] * layer["progress"]
        est += contrib
        print(
            f"  {layer['name']:<28} {layer['weight']:>4.0%}  {layer['progress']:>9.0%}  "
            f"{contrib:>11.1%}  {layer['evidence']}"
        )
    print(f"\nestimativa ponderada   : {est:.0%}")
    print(f"catálogo com codec     : {coverage:.0%} (medido)")
    print(f"famílias com prova HW  : {state['hardware']['families_proven']}/{state['hardware']['families_total']} (medido)")

    if "--json" in sys.argv:
        print(
            json.dumps(
                {
                    "models_total": total,
                    "models_with_codec": covered,
                    "catalog_coverage": round(coverage, 4),
                    "weighted_estimate": round(est, 4),
                    "families": families,
                    "hardware": state["hardware"],
                },
                ensure_ascii=False,
            )
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
