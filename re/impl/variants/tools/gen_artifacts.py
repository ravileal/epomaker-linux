#!/usr/bin/env python3
"""Generate variants.json, models.json and the crate's data.rs from _scan.json.

Inputs (all already on disk, none in re/vendor are modified):
  _scan.json            - output of tools/scan_tables.py (per-chunk constants)
  the 1681 dist/js chunks - for importer counts and registry model lists
  re/vendor/bundle.pretty.js - for the hub build's protocolId strings

Outputs:
  variants.json
  models.json
  protocol-variants/src/data.rs
"""

import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
DIST = os.path.join(ROOT, "re/vendor/app_v4/resources/app/dist/js")
HUB = os.path.join(ROOT, "re/vendor/bundle.pretty.js")
OUT = os.path.abspath(os.path.join(HERE, ".."))

DIST_REL = "re/vendor/app_v4/resources/app/dist/js"

# ---------------------------------------------------------------- metadata --
# id / protocol_id / dialect are OUR identifiers: the v4 renderer contains no
# `protocolId` literal (0 hits in 1681 chunks).  Identity comes from the module
# export name, the model registry keys that load it and, for the rongyuan
# family, from the hub build's 容园 v1 command enum (exact 7/7 numeric match).
META = {
    "1ce4de03.js": dict(
        id="rongyuan-v1",
        protocol_id="rongyuan-v1",
        dialect="rongyuan",
        family="RongYuan / Ry5088-Ry1086-Ry6609 keyboard",
        label="base da família RongYuan (容园 v1)",
        protocol_id_evidence={
            "hub_enum_line": 43768,
            "hub_branch_line": 76011,
            "match": "7/7 comandos numéricos idênticos ao enum `vx` do hub",
        },
        notes=(
            "Base de 886 chunks de modelo (Ry5088_*, Ry1086_*, Ry6609_*, Pan1086_*). "
            "É a única família cujo protocolId pode ser amarrado a uma string do vendor: "
            "o enum `vx` do bundle do hub (容园 v1) repete exatamente estes 7 pares."
        ),
    ),
    "576b698c.js": dict(
        id="rongyuan-v1-nordic",
        protocol_id="rongyuan-v1",
        dialect="rongyuan",
        family="Pan1086 / Ry1086 com bootloader Nordic",
        label="RongYuan + boot Nordic (0x43/0xC5)",
        notes=(
            "Estende 1ce4de03 e sobrescreve FEA_CMD_GET_RF_VERSION para 197 (a base usa 128), "
            "além de acrescentar SET/GET_NORDIC_BOOT 67/195 e BOOTSTART 68/196."
        ),
    ),
    "9fc7ce46.js": dict(
        id="rongyuan-v1-led",
        protocol_id="rongyuan-v1",
        dialect="rongyuan",
        family="Ry6609 (54 modelos)",
        label="RongYuan + chave LED on/off (5/133)",
        notes=(
            "Estende 1ce4de03 e acrescenta FEA_CMD_SET_LEDONOFF=5 (nome novo, não colide); "
            "GET_LEDONOFF=133 já vinha da base. Nenhum número da base é sobrescrito."
        ),
    ),
    "fde61d29.js": dict(
        id="ms-pan1080",
        protocol_id="pan1080-ms",
        dialect="pan1080",
        family="mouse MS/PAN1080 (66 modelos Mouse_pan10xx)",
        label="mouse PAN1080 — dialeto próprio, 85 comandos",
        notes=(
            "Não herda de nenhum chunk: classe base independente. Usa a numeração "
            "'pan1080' (SET_RESERT=2, SET_REPORT=4, SET_KBOPTION=6, SET_KEYMATRIX=9, "
            "SET_DEBOUNCE=17), o oposto do dialeto RongYuan em quase todos os pares."
        ),
    ),
    "210f50c8.js": dict(
        id="pan1080-g62-3395",
        protocol_id="pan1080-ms",
        dialect="pan1080",
        family="Mouse_pan1080_g62_3395_1k_8k",
        label="PAN1080 + reset WangBa (214)",
        notes=(
            "Estende fde61d29; única diferença numérica é FEA_CMD_SET_WANGBA_RESET=214. "
            "Tabela efetiva = 85 + 1."
        ),
    ),
    "f756a515.js": dict(
        id="kb-yc-base",
        protocol_id="yc-kb",
        dialect="pan1080",
        family="teclados YC3121 (122 chunks importam)",
        label="base de teclado YC (17 comandos, dialeto pan1080)",
        notes=(
            "Classe base `type=\"keyboard\"`. Já usa a numeração pan1080 "
            "(SET_RESERT=2, SET_KEYMATRIX=9, SET_DEBOUNCE=17, GET_KBOPTION=134). "
            "É a base de a44a7b2b e de 9444a0a4."
        ),
    ),
    "a44a7b2b.js": dict(
        id="yc500",
        protocol_id="yc-kb",
        dialect="pan1080",
        family="CommonKbYc500 (118 chunks importam)",
        label="CommonKbYc500 — teclado completo (48 comandos)",
        notes=(
            "Estende f756a515 e acrescenta 36 constantes (sleep time, magnetismo, "
            "USERGIF=25, MACRO=22, SLEDPARAM, OLED...). Base da maioria dos modelos YC3121."
        ),
    ),
    "ae1e47c4.js": dict(
        id="yc3121-mk908b",
        protocol_id="yc-kb",
        dialect="pan1080",
        family="Yc3121_mk908b_soc",
        label="MK908B — mesma tabela do YC500",
        notes=(
            "Estende a44a7b2b e redefine FEA_CMD_SET_SLEDPARAM=8 (valor já igual ao da base): "
            "nenhuma diferença numérica, só comportamento."
        ),
    ),
    "9444a0a4.js": dict(
        id="yzw-hf68",
        protocol_id="yc-kb",
        dialect="pan1080",
        family="Yzw_hf68_lunaswift68_soc",
        label="HF68 LunaSwift — tabela idêntica à base de teclado",
        notes=(
            "Estende f756a515 e redefine SET_RESERT=2 (igual à base). Tabela efetiva de 17 "
            "comandos idêntica à de f756a515."
        ),
    ),
    "64cb1bcf.js": dict(
        id="yc3121-mk825",
        protocol_id="yc-kb",
        dialect="pan1080",
        family="Yc3121_mk825_dm_hall_8k",
        label="MK825 hall 8K — GET_REV=240",
        notes=(
            "Estende CommonKbYc500 e sobrescreve FEA_CMD_GET_REV de 128 para 240. "
            "Único chunk do build com GET_REV=240."
        ),
    ),
    "fb90a2fd.js": dict(
        id="dongle-common",
        protocol_id="dongle",
        dialect="dongle",
        family="dongles (5 chunks importam: Donglehelp, DongleCh585help...)",
        label="dongle base (9 comandos, sem reset/keymatrix)",
        notes=(
            "Não herda de chunk. Só fala OLED/TFT/menu/reset de flash; não tem "
            "SET_KEYMATRIX nem SET_RESERT — repare que SET_RESERT=26 aparece só no filho."
        ),
    ),
    "80abe9f8.js": dict(
        id="dongle-ch585",
        protocol_id="dongle",
        dialect="dongle",
        family="CommonDgCh585",
        label="dongle CH585 — LEDPARAM=25 e RESERT=26",
        notes=(
            "Estende fb90a2fd e desloca dois comandos: SET_LEDPARAM 7→25 e GET_LEDPARAM 135→153, "
            "além de SET_RESERT=26 e SET_MENU=47."
        ),
    ),
    "020f657e.js": dict(
        id="oled-boot",
        protocol_id="oled-boot",
        dialect="boot",
        family="bootloader OLED/TFT (1002 chunks importam)",
        label="bootloader OLED/TFT — 48/176, 49/177, 50/178",
        notes=(
            "Módulo utilitário de flashing importado por quase todos os modelos. "
            "Não é variante de teclado: é o canal de boot usado durante atualização."
        ),
    ),
}

TABLE_CHUNKS = list(META.keys())


def p(*a):
    return os.path.join(*a)


def load_scan():
    with open(p(HERE, "..", "_scan.json")) as fh:
        return json.load(fh)


def importer_stats():
    files = [f for f in os.listdir(DIST) if f.endswith(".js")]
    stats = {}
    for t in TABLE_CHUNKS:
        imports = []
        for f in files:
            if f == t:
                continue
            s = open(p(DIST, f), encoding="utf8", errors="replace").read()
            if f"./{t}" in s:
                m = re.search(r"export\{([^}]*)\}", s)
                imports.append({"chunk": f, "exports": m.group(1)[:200] if m else ""})
        stats[t] = imports
    return stats


def registry_models():
    regs = ["0c43ecae.js", "e6faa065.js", "901ef1f0.js", "f28e2f6b.js", "f7996f8c.js"]
    by_chunk = {t: set() for t in TABLE_CHUNKS}
    for r in regs:
        s = open(p(DIST, r), encoding="utf8", errors="replace").read()
        for key, _chunk, deps in re.findall(
            r'([A-Za-z0-9_]+):\(\)=>t\(\(\)=>import\("\./([0-9a-f]+\.js)"\),\[(.*?)\]', s
        ):
            for t in re.findall(r'"\./([0-9a-f]+\.js)"', deps):
                if t in by_chunk:
                    by_chunk[t].add(key)
    return {k: sorted(v) for k, v in by_chunk.items()}


def hub_protocol_ids():
    seen = {}
    order = []
    for i, line in enumerate(open(HUB, encoding="utf8", errors="replace"), 1):
        for m in re.finditer(r"protocolId\s*=\s*`([^`]+)`", line):
            pid = m.group(1)
            if pid not in seen:
                seen[pid] = {
                    "protocol_id": pid,
                    "file": "re/vendor/bundle.pretty.js",
                    "lines": [],
                    "context": line.strip()[:180],
                }
                order.append(pid)
            seen[pid]["lines"].append(i)
    return [seen[k] for k in order]


def hub_enum():
    line_no = 43768
    line = open(HUB, encoding="utf8", errors="replace").read().split("\n")[line_no - 1]
    pairs = re.findall(r"FEA_[A-Z0-9_]+ = (\d+)", line)
    names = re.findall(r"e\[e\.(FEA_[A-Z0-9_]+) = (\d+)\]", line)
    return {
        "file": "re/vendor/bundle.pretty.js",
        "line": line_no,
        "owner": "enum `vx`, usado por `yx` (device-config do ramo 容园 v1)",
        "commands": [{"name": n, "opcode": int(v)} for n, v in names],
        "raw_pairs": len(pairs),
    }


def main():
    scan = load_scan()
    variants_scan = {v["file"]: v for v in scan["variants"]}
    imports = importer_stats()
    models = registry_models()

    variants = []
    for chunk in TABLE_CHUNKS:
        v = variants_scan[chunk]
        assert len(v["owned"]) == 1, chunk
        o = v["owned"][0]
        meta = META[chunk]
        table = {}
        for name, e in sorted(o["table"].items()):
            decl_chunk, decl_class = e["owner"].split("::")
            table[name] = {
                "opcode": e["v"],
                "evidence": {
                    "file": f"{DIST_REL}/{decl_chunk}",
                    "line": e["line"],
                    "byte_offset": e["off"],
                    "column": e["off"],
                    "snippet": e["src"] + ";",
                    "declared_in": e["owner"],
                },
            }
        entry = {
            "id": meta["id"],
            "protocol_id": meta["protocol_id"],
            "dialect": meta["dialect"],
            "family": meta["family"],
            "label": meta["label"],
            "module": f"{DIST_REL}/{chunk}",
            "chunk": chunk,
            "export_name": next(
                (a for a, o2 in v["exports"] if o2 == o["class"]), v["exports"][0][0]
            ),
            "owner_class": o["class"],
            "inheritance": o["chain"],
            "declared_here": sum(
                1
                for e in table.values()
                if e["evidence"]["declared_in"].split("::")[0] == chunk
            ),
            "table_size": len(table),
            "table": table,
            "consumers": {
                "direct_importers": len(imports[chunk]),
                "importers_sample": [i["chunk"] for i in imports[chunk][:5]],
                "registry_models": len(models[chunk]),
                "registry_models_sample": models[chunk][:5],
            },
            "notes": meta["notes"],
        }
        if meta.get("protocol_id_evidence"):
            entry["protocol_id_evidence"] = meta["protocol_id_evidence"]
        variants.append(entry)

    # collisions across the 13 effective tables
    per_name = {}
    for v in variants:
        for name, e in v["table"].items():
            per_name.setdefault(name, []).append(
                {
                    "variant": v["id"],
                    "chunk": v["chunk"],
                    "opcode": e["opcode"],
                    "evidence": e["evidence"],
                }
            )
    collisions = []
    for name in sorted(per_name):
        rows = per_name[name]
        if len({r["opcode"] for r in rows}) > 1:
            grouped = {}
            for r in rows:
                grouped.setdefault(r["opcode"], []).append(r["variant"])
            collisions.append(
                {
                    "command": name,
                    "opcodes": sorted(grouped),
                    "variants_by_opcode": {str(k): sorted(set(x)) for k, x in sorted(grouped.items())},
                    "sources": sorted(rows, key=lambda r: (r["opcode"], r["variant"])),
                }
            )

    # value collisions: same byte, different meaning depending on variant
    per_value = {}
    for v in variants:
        for name, e in v["table"].items():
            per_value.setdefault(e["opcode"], {}).setdefault(name, []).append(v["id"])
    value_collisions = []
    for op in sorted(per_value):
        names = per_value[op]
        if len(names) > 1:
            sets = [set(ids) for ids in names.values()]
            disjoint = all(not (a & b) for i, a in enumerate(sets) for b in sets[i + 1 :])
            value_collisions.append(
                {
                    "opcode": op,
                    "cross_variant": disjoint,
                    "meanings": {
                        n: sorted(set(ids)) for n, ids in sorted(names.items())
                    },
                }
            )

    maps = {}
    for v in variants:
        key = tuple(sorted((n, e["opcode"]) for n, e in v["table"].items()))
        maps.setdefault(key, []).append(v["id"])
    identical_pairs = [ids for ids in maps.values() if len(ids) > 1]

    doc = {
        "schema_version": 1,
        "generated_from": {
            "dist": DIST_REL,
            "files_scanned": scan["files_scanned"],
            "chunks_with_named_tables": len(TABLE_CHUNKS),
            "named_declarations": sum(v["declared_here"] for v in variants),
            "note": (
                "Todos os chunks são minificados em uma única linha (line=1); "
                "byte_offset é o localizador exato e column==byte_offset. "
                "`line` acompanha o formato pedido e o offset permite conferir com "
                "`dd`/`cut`."
            ),
        },
        "identifiers": {
            "protocol_id": (
                "Identificador nosso, derivado do módulo/família. O renderer v4 NÃO contém "
                "literal `protocolId` (0 ocorrências nos 1681 chunks): grep -l protocolId "
                "retorna vazio. As strings protocolId do vendor existem só no bundle do hub "
                "(v5) e são de camada de capacidade, não de placa — ver hub_protocol_ids."
            ),
            "variant_id": "slug estável usado pela crate (opcode()/resolve()).",
        },
        "variants": variants,
        "collisions": {
            "count": len(collisions),
            "commands": collisions,
        },
        "value_collisions": {
            "note": (
                "Perigo complementar: o MESMO byte com nomes diferentes. Não aparece "
                "em `collisions` (que agrupa por nome), mas é o que efetivamente "
                "corrompe estado quando o número vem da variante errada."
            ),
            "count": len(value_collisions),
            "opcodes": value_collisions,
        },
        "hub_protocol_ids": hub_protocol_ids(),
        "hub_rongyuan_v1_enum": hub_enum(),
        "counts": {
            "variants": len(variants),
            "distinct_tables": len(maps),
            "identical_table_groups": identical_pairs,
            "distinct_command_names": len(per_name),
            "named_declarations": sum(v["declared_here"] for v in variants),
            "collisions": len(collisions),
            "value_collisions": len(value_collisions),
            "table_rows": sum(v["table_size"] for v in variants),
        },
    }

    with open(p(OUT, "variants.json"), "w") as fh:
        json.dump(doc, fh, indent=1, ensure_ascii=False)
        fh.write("\n")

    with open(p(OUT, "models.json"), "w") as fh:
        json.dump({"source": "model registries 0c43ecae/e6faa065/901ef1f0/f28e2f6b/f7996f8c",
                   "by_variant": models}, fh, indent=1)
        fh.write("\n")

    gen_data_rs(variants)
    print("variants", len(variants), "names", len(per_name), "collisions", len(collisions),
          "rows", doc["counts"]["table_rows"])


def gen_data_rs(variants):
    lines = []
    lines.append("// @generated by tools/gen_artifacts.py — do not edit by hand.")
    lines.append("// Fonte: re/impl/variants/variants.json (varredura dos 1681 chunks).")
    lines.append("use crate::Variant;")
    lines.append("")
    lines.append("pub static VARIANTS: &[Variant] = &[")
    for v in variants:
        rows = ",\n            ".join(
            f'("{n}", {e["opcode"]}, "{e["evidence"]["declared_in"]}")'
            for n, e in sorted(v["table"].items())
        )
        lines.append("    Variant {")
        lines.append(f'        id: "{v["id"]}",')
        lines.append(f'        protocol_id: "{v["protocol_id"]}",')
        lines.append(f'        dialect: "{v["dialect"]}",')
        lines.append(f'        family: "{v["family"]}",')
        lines.append(f'        module: "{v["chunk"]}",')
        lines.append(f'        export_name: "{v["export_name"]}",')
        lines.append(f'        owner_class: "{v["owner_class"]}",')
        lines.append("        table: &[")
        lines.append(f"            {rows},")
        lines.append("        ],")
        lines.append("    },")
    lines.append("];")
    with open(p(OUT, "protocol-variants/src/data.rs"), "w") as fh:
        fh.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
