#!/usr/bin/env python3
"""Gera `crates/unknown-mapping/data/mapping.json` e `family-baseline.json`.

O catálogo do registry cresceu de 59 linhas curadas para 1342: 1283 linhas do
fornecedor (app v4) trazem os campos em camelCase e **nenhuma** `description`,
então o classificador por prosa do registry as deixa em `Unknown`. Este script
reconstrói o mapa de famílias a partir da evidência que o próprio fornecedor
publica:

* `protoFamily` — a família de protocolo que o app v4 declara para o modelo;
* `vendorSource.familyChunk` / `protoChunk` — o chunk que implementa a família
  e a classe concreta do modelo;
* a tabela de opcodes de cada chunk (`re/analysis/js/opcodes.json`), que é o
  que liga o chunk à nossa família de codec:
    - `1ce4de03.js`  -> gen2   (SET_RESERT 0x01, SET_REPORT 0x03, PROFILE 0x04)
    - `f756a515.js`  -> yc500  (SET_RESERT 0x02, PROFILE 0x05, DEBOUNCE 0x11)
    - `960b540a.js`  -> ch585  (CommonMSCH585, tabela de mouse)
    - `fde61d29.js`  -> pan1080 (CommonMsPan1080, tabela própria 0x50/0x53/0x54)
    - `fb90a2fd.js`  -> ch585  (CommonDongle / CommonDgCh585, receptor)

As 59 linhas curadas não são recalculadas: a entrada antiga do `mapping.json`
é copiada tal e qual (mesma família, mesma cadeia, mesma citação), só o
`registryIndex` é reancorado no catálogo novo. Nada perde a família que tinha.

Uso: python3 tools/gen-family-mapping.py [--check]
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INVENTORY = ROOT / "crates/epomaker-registry/data/inventory.json"
MAPPING = ROOT / "crates/unknown-mapping/data/mapping.json"
BASELINE = ROOT / "crates/unknown-mapping/data/family-baseline.json"
# Resoluções das 59 linhas curadas, congeladas por identidade. É a fonte da
# verdade para elas: regenerar o mapping.json a partir dele mesmo trataria as
# linhas do fornecedor como "curadas" na segunda execução.
CURATED = ROOT / "crates/unknown-mapping/data/curated-resolutions.json"

BUNDLE = "re/vendor/bundle.pretty.js"
APP = "re/vendor/app_v4/resources/app/dist/js/"
APP_INDEX = APP + "index.e985458e.js"
CH585_MOUSE_CHUNK = APP + "960b540a.js"
PAN1080_CHUNK = APP + "fde61d29.js"
DONGLE_CHUNK = APP + "fb90a2fd.js"

# protoFamily declarado pelo fornecedor -> nossa família de codec.
PROTO_FAMILY = {
    "royuan.fea.v1": "gen2",
    "royuan.fea.v1b": "yc500",
    "ch585.mouse": "ch585",
    "pan1080.mouse": "pan1080",
    "dongle.base": "ch585",
}

# Linhas sem `protoFamily` (5): o nome do modelo carrega o silício. Só entra
# aqui o que não tem protoFamily; nada é inferido por nome quando o fornecedor
# já declarou a família.
NAME_PREFIX_FAMILY = [
    ("ry5088", "gen2"),   # Ry5088 = tabela FEA gen2
    ("ry6602", "gen2"),
    ("ry6609", "gen2"),
    ("yc3121", "yc500"),  # YC3121/YC3123 = yc500 (matrix base)
    ("yc3123", "yc500"),
    ("yc500", "yc500"),
    ("yzw", "yc500"),
    ("ry6601", "ch585"),  # RY6601/RY6608 = familia CH585
    ("ry6608", "ch585"),
    ("dangle", "ch585"),
    ("common", "ch585"),
    ("pan1080", "pan1080"),
    ("pan1086", "pan1080"),
]

# Fábrica do HUB: única linha que registra todo registro do catálogo.
REGISTER_ALL_LINE = 70018
INSTANTIATION_LINE = 68997
DISPATCH_LINE = 68994

FAMILY_MODULE = {
    "gen2": {
        "class": "Cx",
        "file": BUNDLE,
        "line": 44083,
        "instantiated_at": INSTANTIATION_LINE,
        "protocol_id": "vendor-a-keymapping-v2",
        "keyboard_protocol": "v2",
    },
    "yc500": {
        "class": "qb",
        "file": BUNDLE,
        "line": 40286,
        "instantiated_at": INSTANTIATION_LINE,
        "protocol_id": "vendor-a-keymapping-v1",
        "keyboard_protocol": "v1",
    },
    "ch585-mouse": {
        "class": "CommonMSCH585",
        "file": CH585_MOUSE_CHUNK,
        "line": 1,
        "instantiated_at": 1,
        "protocol_id": "vendor-a-mouse-device-v2-real",
    },
    "ch585-dongle": {
        "class": "CommonDongle",
        "file": DONGLE_CHUNK,
        "line": 1,
        "instantiated_at": 1,
        "protocol_id": "common-dongle",
    },
    "pan1080": {
        "class": "CommonMsPan1080",
        "file": PAN1080_CHUNK,
        "line": 1,
        "instantiated_at": 1,
        "protocol_id": "pan1080.mouse",
    },
}

EVIDENCE = {
    "gen2": (
        "familyChunk `1ce4de03.js` fala a tabela FEA_CMD gen2 "
        "(SET_RESERT 0x01, SET_REPORT 0x03, SET_PROFILE 0x04, SET_DEBOUNCE 0x06)"
    ),
    "yc500": (
        "familyChunk `f756a515.js` fala a tabela FEA_CMD yc500 "
        "(SET_RESERT 0x02, SET_PROFILE 0x05, SET_DEBOUNCE 0x11, GET_REV 0x80)"
    ),
    "ch585-mouse": (
        "familyChunk `960b540a.js` é a classe `CommonMSCH585` "
        "(mouse: SET_BUTTON 0x00 ... GET_BATTERY 0x8A)"
    ),
    "ch585-dongle": (
        "familyChunk `fb90a2fd.js` é a classe `CommonDongle` "
        "(receptor; `80abe9f8.js` traz `CommonDgCh585`)"
    ),
    "pan1080": (
        "familyChunk `fde61d29.js` é a classe `CommonMsPan1080` "
        "(tabela própria: SET_PROFILE 0x05, MOUSE_SET_OPTIONPARAM 0x53/0x54)"
    ),
}

# Enum `Family` do crate unknown-mapping.
FAMILY_ORDER = [
    "yc500",
    "gen2",
    "ch585",
    "qmk",
    "ruilianwei",
    "oem-sdk",
    "huafenda",
    "sonix",
    "pan1080",
]


def classify(vendor_id: int, description: str | None) -> str | None:
    """Espelho fiel de `epomaker_registry::Family::classify`."""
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


GEN2_DEVICE_IDS = {2959, 3417}
GEN2_CONFIG_CLASSES = {"ze", "ry5088_mlcy_epomakerhe65pro"}


def gen2_identity(row: dict) -> bool:
    cc = (row.get("configClass") or "").lower()
    if cc in GEN2_CONFIG_CLASSES:
        return True
    return row.get("productNum") in GEN2_DEVICE_IDS


def proto_family_key(raw: str) -> str:
    """`royuan.fea.v1 (CommonKeyboard base)` -> `royuan.fea.v1`."""
    return re.sub(r"\s*\(.*\)\s*$", "", raw)


def family_key_for_row(row: dict, family: str) -> str:
    if family == "ch585":
        return "ch585-dongle" if row.get("deviceType") == "dongle" else "ch585-mouse"
    return family


def name_prefix_family(name: str | None) -> str | None:
    if not name:
        return None
    for prefix, family in NAME_PREFIX_FAMILY:
        if name.startswith(prefix):
            return family
    return None


def vendor_family(row: dict) -> tuple[str, str]:
    """(família, confiança) de uma linha do fornecedor."""
    raw = row.get("protoFamily")
    if raw:
        key = proto_family_key(raw)
        if key not in PROTO_FAMILY:
            raise SystemExit(f"protoFamily sem família nossa: {raw!r} ({row.get('name')})")
        return PROTO_FAMILY[key], "high"
    family = name_prefix_family(row.get("name"))
    if family is None:
        raise SystemExit(f"linha sem protoFamily e sem prefixo conhecido: {row}")
    return family, "medium"


def vendor_resolution(row: dict, family: str, confidence: str) -> dict:
    src = row.get("vendorSource") or {}
    byte = src.get("byte")
    family_chunk = src.get("familyChunk") or (src.get("protoChunk") or "")
    proto_chunk = src.get("protoChunk") or ""
    raw = row.get("protoFamily")
    key = proto_family_key(raw) if raw else "sem protoFamily"

    if family == "ch585" and row.get("deviceType") == "dongle":
        module_key = "ch585-dongle"
        path = "dongle"
        variant = "common-dongle (CommonDongle)"
    elif family == "ch585":
        module_key = "ch585-mouse"
        path = "mouse"
        variant = "vendor-a-mouse-device-v2-real (CommonMSCH585)"
    elif family == "pan1080":
        module_key = "pan1080"
        path = "mouse"
        variant = "pan1080.mouse (CommonMsPan1080)"
    else:
        module_key = family
        path = "vendor-a-keyboard"
        variant = (
            f"vendor-a-keymapping-{'v2' if family == 'gen2' else 'v1'} "
            f"({FAMILY_MODULE[family]['class']})"
        )

    module = FAMILY_MODULE[module_key]
    reason = (
        f"protoFamily `{key}` em {APP_INDEX}:365@{byte}; {EVIDENCE[module_key]}"
    )
    if raw:
        reason += (
            f"; o fornecedor declara a família e a classe concreta "
            f"({proto_chunk or family_chunk}) para este modelo"
        )
        if path == "vendor-a-keyboard":
            reason += (
                f"; a fábrica cD (:{DISPATCH_LINE}) instancia {module['class']} "
                f"(:{INSTANTIATION_LINE}) com protocolId `{module['protocol_id']}`"
            )
    else:
        reason += (
            f"; a linha não traz protoFamily e o nome do modelo carrega o silício "
            f"({row.get('name')}), que é a evidência usada"
        )

    resolution = {
        "path": path,
        "bundleRecord": {"file": APP_INDEX, "line": 365},
        "bundleProductId": row.get("productId"),
        "baseChain": [],
        "protocolModule": {
            "class": module["class"],
            "file": module["file"],
            "line": module["line"],
        },
        "instantiatedAt": {
            "file": module["file"],
            "line": module["instantiated_at"],
        },
        "protocolId": module["protocol_id"],
        "family": family,
        "variant": variant,
        "confidence": confidence,
        "reason": reason,
        "notes": [
            f"app v4: {src.get('src')}",
            f"protoChunk={proto_chunk or 'null'} familyChunk={family_chunk or 'null'}",
            f"productNum={row.get('productNum')} deviceType={row.get('deviceType')}",
            "família do fornecedor resolvida por protoFamily+familyChunk; "
            "nenhuma família nossa foi inferida por prosa (a linha não tem description)",
        ],
    }
    if module_key in ("gen2", "yc500"):
        resolution["keyboardProtocol"] = FAMILY_MODULE[module_key]["keyboard_protocol"]
    return resolution


def load_curated(rows: list[dict], old: dict) -> dict:
    """Resoluções curadas por identidade, com snapshot próprio e idempotente."""
    curated_ids = {
        (r["vendorId"], r["productId"], r.get("name"))
        for r in rows
        if "vendorSource" not in r
    }
    if CURATED.exists():
        data = json.loads(CURATED.read_text())
        by_identity = {
            (r["vendorId"], r["productId"], r.get("name")): r for r in data["records"]
        }
    else:
        by_identity = {
            ident: r
            for r in old["records"]
            for ident in [(r["vendorId"], r["productId"], r.get("name"))]
            if ident in curated_ids
        }
        snapshot = {
            "note": (
                "Resoluções das 59 linhas curadas do catálogo, congeladas por "
                "(vendorId, productId, name). Nenhuma delas pode perder a família; "
                "o generator copia estes registros tal e qual."
            ),
            "source": "crates/unknown-mapping/data/mapping.json (pré-catálogo do fornecedor)",
            "records": [
                {k: v for k, v in r.items() if k != "registryIndex"}
                for r in by_identity.values()
            ],
        }
        CURATED.write_text(json.dumps(snapshot, ensure_ascii=False, indent=1) + "\n")

    absent = {
        (r["vendorId"], r["productId"], r.get("name"))
        for r in rows
        if "vendorSource" not in r
        and classify(r["vendorId"], r.get("description")) is None
    } - set(by_identity)
    if absent:
        raise SystemExit(f"linhas curadas sem resolução congelada: {sorted(absent)}")
    return by_identity


def build_mapping(rows: list[dict], old: dict) -> tuple[dict, list[dict]]:
    unknown = [i for i, r in enumerate(rows) if classify(r["vendorId"], r.get("description")) is None]

    old_by_identity = load_curated(rows, old)
    used_old = set()
    records: list[dict] = []
    for index in unknown:
        row = rows[index]
        identity = (row["vendorId"], row["productId"], row.get("name"))
        is_vendor_row = "vendorSource" in row
        if not is_vendor_row:
            previous = old_by_identity.get(identity)
            if previous is None:
                raise SystemExit(f"linha curada sem entrada antiga: {identity}")
            used_old.add(identity)
            entry = json.loads(json.dumps(previous))  # cópia fiel
            entry["registryIndex"] = index
            records.append(entry)
            continue

        family, confidence = vendor_family(row)
        records.append(
            {
                "registryIndex": index,
                "vendorId": row["vendorId"],
                "productId": row["productId"],
                "name": row.get("name"),
                "description": None,
                "configClass": row.get("configClass"),
                "resolution": vendor_resolution(row, family, confidence),
            }
        )

    missing = {
        (rows[i]["vendorId"], rows[i]["productId"], rows[i].get("name"))
        for i in unknown
    } & set(old_by_identity) - used_old
    if missing:
        raise SystemExit(f"entradas curadas que sumiram do catálogo: {sorted(missing)}")

    records.sort(key=lambda r: r["registryIndex"])

    # Invariantes do contrato: uma entrada por Unknown, nada duplicado, nada
    # unresolved, toda entrada apontando para a linha certa.
    assert len(records) == len(unknown)
    assert {r["registryIndex"] for r in records} == set(unknown)
    for r in records:
        row = rows[r["registryIndex"]]
        assert (r["vendorId"], r["productId"], r.get("name")) == (
            row["vendorId"],
            row["productId"],
            row.get("name"),
        )
        assert r["resolution"]["family"] != "unresolved"

    mapping = {
        "generatedFrom": (
            "tools/gen-family-mapping.py — catálogo crates/epomaker-registry/data/inventory.json; "
            "fábrica re/vendor/bundle.pretty.js; família do fornecedor "
            "re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:365"
        ),
        "registry": "crates/epomaker-registry/data/inventory.json",
        "registryRecords": len(rows),
        "recordsTotalUnknown": len(unknown),
        "factory": old["factory"],
        "calibration": old["calibration"],
        "records": records,
    }
    return mapping, records


def effective_family(row: dict, mapping_family: dict) -> str | None:
    if gen2_identity(row):
        return "gen2"
    family = mapping_family.get((row["vendorId"], row["productId"], row.get("name")))
    if family:
        return family
    return classify(row["vendorId"], row.get("description"))


def build_baseline(rows: list[dict], records: list[dict], old_baseline: dict) -> dict:
    mapping_family = {
        (r["vendorId"], r["productId"], r.get("name")): r["resolution"]["family"]
        for r in records
    }
    proto_by_identity = {}
    for r in records:
        proto_by_identity[(r["vendorId"], r["productId"], r.get("name"))] = r["resolution"]["confidence"]

    out = []
    counts: dict[str, int] = {}
    for row in rows:
        family = effective_family(row, mapping_family)
        if family is None:
            raise SystemExit(f"linha sem família no baseline: {row.get('name')}")
        counts[family] = counts.get(family, 0) + 1
        identity = (row["vendorId"], row["productId"], row.get("name"))
        confidence = proto_by_identity.get(identity)
        if confidence is None:
            confidence = "description"
        out.append(
            {
                "vendorId": row["vendorId"],
                "productId": row["productId"],
                "name": row.get("name"),
                "family": family,
                "confidence": confidence,
            }
        )
    out.sort(key=lambda r: (r["vendorId"], r["productId"], r["name"] or ""))
    return {
        "generatedFrom": (
            "tools/gen-family-mapping.py — crates/epomaker-registry/data/inventory.json "
            f"({len(rows)} linhas)"
        ),
        "rule": (
            "família efetiva: device id/classe gen2 primeiro, depois a entrada do "
            "mapping.json (protoFamily+familyChunk do fornecedor), depois a description"
        ),
        "note": (
            "Snapshot do catálogo completo. Só cresce: nenhum modelo listado aqui "
            "pode desaparecer nem trocar de família."
        ),
        "counts": counts,
        "records": out,
        "receiverClones": old_baseline.get("receiverClones", []),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="só compara, não escreve")
    args = parser.parse_args()

    rows = json.loads(INVENTORY.read_text())
    old = json.loads(MAPPING.read_text())
    old_baseline = json.loads(BASELINE.read_text())

    mapping, records = build_mapping(rows, old)
    baseline = build_baseline(rows, records, old_baseline)

    text = json.dumps(mapping, ensure_ascii=False, indent=1) + "\n"
    baseline_text = json.dumps(baseline, ensure_ascii=False, indent=1) + "\n"

    if args.check:
        ok = MAPPING.read_text() == text and BASELINE.read_text() == baseline_text
        print("em dia" if ok else "desatualizado")
        return 0 if ok else 1

    MAPPING.write_text(text)
    BASELINE.write_text(baseline_text)

    split: dict[str, int] = {}
    for r in records:
        split[r["resolution"]["family"]] = split.get(r["resolution"]["family"], 0) + 1
    print(f"catálogo: {len(rows)} linhas; Unknown: {len(records)} entradas")
    print("entradas por família:", dict(sorted(split.items())))
    print("catálogo por família:", dict(sorted(baseline["counts"].items())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
