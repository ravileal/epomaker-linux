#!/usr/bin/env python3
"""Ruler: a score derived from files, not from opinions.

The number is built from three measured tiers, multiplied per codec family and
weighted by each family's share of the vendor catalogue:

* **implementation** — commands coded / commands the vendor documents. Both
  counts come from `crates/conformance-vectors/REPORT.md`, whose `lacunas`
  column is the set of documented-but-missing commands. There is no weight or
  progress constant anywhere in this file: change a source artifact and the
  number moves.
* **conformance** — vendor-derived vectors that pass (wire + semantics) /
  commands implemented. A vector that fails its wire or semantic comparison
  lowers the tier; a command with no vector is already a test failure in the
  conformance crate, and the report is generated from the same catalogue.
* **physical** — a proof file whose `device_kind` is `physical` *and* whose
  invariant block re-verifies here. `virtual` (uhid) and `simulated` proofs are
  counted, named and refused: they are never hardware evidence.

A family with zero records in the inventory does not move the score (weight 0)
but is still printed, so a codec nobody ships cannot inflate the total.

Missing inputs are not guessed: if the inventory or the conformance report is
absent, the run prints exactly what is missing and exits non-zero without a
number. An absent proofs directory is different — it is a measured zero, the
project genuinely has no physical evidence — and is reported loudly.

Usage:
    python3 tools/ruler.py
    python3 tools/ruler.py --json
    python3 tools/ruler.py --save tools/ruler-score.json
    python3 tools/ruler.py --compare tools/ruler-score.json

Exit codes: 0 ok, 1 score regressed against --compare, 2 missing/invalid input.
"""

import argparse
import json
import os
import re
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

SCHEMA = 1
DEFAULT_INVENTORY = os.path.join(ROOT, "crates/epomaker-registry/data/inventory.json")
DEFAULT_REPORT = os.path.join(ROOT, "crates/conformance-vectors/REPORT.md")
DEFAULT_PROOFS = os.path.join(ROOT, "proofs")
DEFAULT_MAPPING = os.path.join(ROOT, "crates/unknown-mapping/data/mapping.json")

# Opcodes that may never appear in a proof (mirrors epomaker-acceptance/blocklist.rs).
DESTRUCTIVE = {0x01, 0x02, 0x0B, 0x0C, 0x16}

# Codec family -> inventory families (epomaker-registry::Family) and the
# `catalog_family` labels epomaker-accept writes into a proof.
FAMILIES = [
    {
        "name": "royuan-codec",
        "catalog": {"royuan-yc500", "royuan-gen2"},
        "registry": {"RoyuanYc500", "RoyuanGen2"},
    },
    {"name": "via-codec", "catalog": {"qmk-via"}, "registry": {"QmkVia"}},
    {"name": "sonix-codec", "catalog": {"sonix"}, "registry": {"Sonix"}},
    {"name": "ruilianwei-codec", "catalog": {"ruilianwei"}, "registry": {"Ruilianwei"}},
    {"name": "ch585-codec", "catalog": {"royuan-ch585"}, "registry": {"RoyuanCh585"}},
    {"name": "oemsdk-codec", "catalog": {"oem-sdk"}, "registry": {"OemSdk"}},
]

# Inventory families with no codec crate at all. They carry catalogue weight and
# therefore drag the score down to zero for their share; ignoring them would let
# an unsupported device disappear from the denominator.
UNSUPPORTED_REGISTRY = {"Huafenda", "Unknown"}


class InputError(Exception):
    """An input artifact is missing or internally inconsistent."""


# --------------------------------------------------------------------------
# inventory
# --------------------------------------------------------------------------

GEN2_CONFIG_CLASSES = {"ze", "ry5088_mlcy_epomakerhe65pro"}
GEN2_DEVICE_IDS = {2959, 3417}


def classify_record(record):
    """Mirror of epomaker_registry::Family::classify_record (authority order).

    Config class / device id first, then the Chinese prose, then the USB vendor
    id. Keeping this in sync with lib.rs is the point: the census must use the
    same rule the driver does, not a friendlier one.
    """
    config_class = (record.get("configClass") or "").lower()
    if config_class in GEN2_CONFIG_CLASSES:
        return "RoyuanGen2"
    if record.get("productNum") in GEN2_DEVICE_IDS:
        return "RoyuanGen2"
    return classify_description(record.get("vendorId"), record.get("description") or "")


def classify_description(vendor_id, description):
    d = description
    if "QMK" in d or "VIA" in d:
        return "QmkVia"
    if "华奋达" in d:
        return "Huafenda"
    if "睿联威" in d:
        return "Ruilianwei"
    if "CH585" in d:
        return "RoyuanCh585"
    if "YC500 V2" in d or "YC500 磁轴 V2" in d:
        return "RoyuanGen2"
    if "容园 v2" in d or "真 v2" in d:
        return "RoyuanCh585"
    if "容园 v1" in d or "容园" in d:
        return "RoyuanYc500"
    if "SDK" in d or "YXT" in d:
        return "OemSdk"
    if vendor_id == 0x0C45:
        return "Sonix"
    return "Unknown"


def load_inventory(path, mapping_path):
    records = read_json(path, "inventory")
    if not isinstance(records, list) or not records:
        raise InputError(f"{path}: inventário vazio ou não é uma lista")

    # The factory-chain mapping only resolves records the description could not.
    # It is keyed by vendorId+productId+name, never by array slot: the inventory
    # is rebuilt from the bundle and its indexes move.
    mapping = {}
    if os.path.exists(mapping_path):
        raw = read_json(mapping_path, "mapping")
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
            family = (row.get("resolution") or {}).get("family")
            if not isinstance(family, str):
                continue
            key = (row.get("vendorId"), row.get("productId"), row.get("name"))
            mapping[key] = canonical.get(family, family)

    counts = {}
    for record in records:
        family = classify_record(record)
        if family == "Unknown":
            key = (record.get("vendorId"), record.get("productId"), record.get("name"))
            family = mapping.get(key, family)
        counts[family] = counts.get(family, 0) + 1
    return counts


# --------------------------------------------------------------------------
# conformance report
# --------------------------------------------------------------------------

SECTION_RE = re.compile(r"^### `(?P<family>[^`]+)`\s*$")
SUMMARY_RE = re.compile(
    r"^(?P<vectors>\d+) vetores, (?P<implemented>\d+) comandos implementados, "
    r"(?P<gaps>\d+) lacunas declaradas\.\s*$"
)
VECTOR_ROW_RE = re.compile(
    r"^\|\s*`(?P<command>[^`]+)`\s*\|\s*(?P<wire>\S+)\s*\|\s*(?P<semantic>\S+)\s*\|"
)


def load_conformance(path):
    """Parse REPORT.md into per-family counts and per-vector pass/fail rows.

    The file is machine-generated by render_report(), so a count that disagrees
    with the rows it printed is a corrupt artifact: refuse instead of picking one.
    """
    with open(path, encoding="utf-8") as handle:
        text = handle.read()

    families = {}
    current = None
    in_details = False
    for line in text.splitlines():
        if line.startswith("## Vetores por família"):
            in_details = True
            continue
        header = SECTION_RE.match(line)
        if header and in_details:
            current = header.group("family")
            families[current] = {"vectors": [], "implemented": None, "gaps": None}
            continue
        if current is None:
            continue
        summary = SUMMARY_RE.match(line)
        if summary:
            families[current]["implemented"] = int(summary.group("implemented"))
            families[current]["gaps"] = int(summary.group("gaps"))
            families[current]["declared_vectors"] = int(summary.group("vectors"))
            continue
        row = VECTOR_ROW_RE.match(line)
        if row and families[current]["implemented"] is not None:
            families[current]["vectors"].append(
                {
                    "command": row.group("command"),
                    "passed": row.group("wire") == "ok" and row.group("semantic") == "ok",
                }
            )

    if not families:
        raise InputError(f"{path}: nenhuma família encontrada no relatório")

    for name, data in families.items():
        if data["implemented"] is None:
            raise InputError(f"{path}: família {name} sem linha de resumo")
        if data["declared_vectors"] != len(data["vectors"]):
            raise InputError(
                f"{path}: {name} declara {data['declared_vectors']} vetores mas lista "
                f"{len(data['vectors'])} linhas"
            )
    return families


# --------------------------------------------------------------------------
# proofs
# --------------------------------------------------------------------------

def _same(a, b):
    return a == b


def verify_proof(proof):
    """Re-check the seven invariants of epomaker-acceptance::proof::verify.

    Returns (is_valid, problems). The declared `result` and `invariant` block are
    compared against the data, never trusted on their own.
    """
    problems = []

    def bad(code, detail):
        problems.append(f"[{code}] {detail}")

    if proof.get("schema") != 1:
        bad("schema", f"schema {proof.get('schema')!r} não é o suportado (1)")
    if proof.get("tool") != "epomaker-accept":
        bad("tool", f"tool {proof.get('tool')!r} não é 'epomaker-accept'")

    kind = proof.get("device_kind")
    device = proof.get("device") or {}
    if kind != device.get("kind"):
        bad("device-kind-mismatch", f"device_kind={kind!r} mas device.kind={device.get('kind')!r}")
    if bool(proof.get("simulated")) != (kind == "simulated"):
        bad("device-kind-simulated", f"simulated={proof.get('simulated')!r} com device_kind={kind!r}")

    node = device.get("node")
    sysfs = device.get("sysfs") or ""
    via = ((proof.get("board") or {}).get("identify") or {}).get("via")

    if kind == "simulated":
        if via != "simulated":
            bad("device-kind-evidence", "prova simulada com identify.via diferente de 'simulated'")
        if node is not None:
            bad("device-kind-evidence", "prova simulada declara nó hidraw aberto")
    elif kind == "virtual":
        if "/uhid/" not in sysfs:
            bad("device-kind-evidence", "prova virtual sem sysfs sob /virtual/misc/uhid")
        if node is None:
            bad("device-kind-evidence", "prova virtual sem o nó hidraw que a sustenta")
        if via == "simulated":
            bad("device-kind-evidence", "prova virtual com identify.via='simulated'")
    elif kind == "physical":
        if node is None:
            bad("device-kind-evidence", "prova física sem o nó hidraw que a sustenta")
        if "/uhid/" in sysfs:
            bad("device-kind-evidence", "prova dita física com sysfs de UHID: hardware falso")
    else:
        bad("device-kind", f"device_kind {kind!r} não é physical, virtual ou simulated")

    initial = proof.get("initial_image") or {}
    final = proof.get("final_image") or {}
    if not initial.get("sha256") or not final.get("sha256"):
        bad("empty-image", "snapshot inicial ou final sem digest")
    else:
        if initial.get("sha256") != final.get("sha256"):
            bad("initial-final", "a imagem final difere da inicial")
        if initial.get("bytes") != final.get("bytes"):
            bad("initial-final-size", "tamanhos inicial e final diferentes")
    if not (proof.get("invariant") or {}).get("initial_equals_final"):
        bad("invariant-flag", "invariant.initial_equals_final diz false")

    snapshot = proof.get("snapshot") or {}
    if snapshot.get("image_sha256") and snapshot.get("image_sha256") != initial.get("sha256"):
        bad("snapshot-digest", "snapshot.image_sha256 não é o initial_image.sha256")
    if snapshot.get("answered") != snapshot.get("gets") or (snapshot.get("unanswered") or []):
        bad(
            "snapshot-holes",
            f"snapshot {snapshot.get('answered')}/{snapshot.get('gets')} GETs, "
            f"{len(snapshot.get('unanswered') or [])} buraco(s)",
        )

    writes = proof.get("writes") or []
    invariant = proof.get("invariant") or {}
    if not writes:
        bad("no-writes", "o proof não contém escrita nenhuma")
    if len(writes) > 1:
        bad("too-many-writes", f"{len(writes)} escritas; o máximo é 1")
    if invariant.get("writes") != len(writes):
        bad("write-count", f"invariant.writes={invariant.get('writes')} contra {len(writes)}")

    for write in writes:
        region = write.get("region", "?")
        if write.get("read_back_status") != "match" or write.get("read_back") != write.get("probe"):
            bad("write-read-back", f"{region}: leitura de volta não bate com a escrita")
        if write.get("restore_status") != "match" or write.get("restored") != write.get("before"):
            bad("write-restore", f"{region}: restore não voltou ao valor inicial")
        if not write.get("byte_delta"):
            bad("write-delta", f"{region}: nenhum byte mudou")
        if write.get("before") == write.get("probe"):
            bad("write-noop", f"{region}: valor escrito é igual ao lido")
    if invariant.get("writes_read_back") != len(writes):
        bad("write-read-back-count", "invariant.writes_read_back não bate com as escritas")
    if invariant.get("single_write") != (len(writes) == 1):
        bad("invariant-single-write", "invariant.single_write não bate com a contagem")

    seen = []
    for write in writes:
        if write.get("opcode") in DESTRUCTIVE:
            seen.append(write.get("opcode"))
    for step in proof.get("steps") or []:
        seen.extend(op for op in (step.get("opcodes") or []) if op in DESTRUCTIVE)
    seen.extend(op for op in (proof.get("opcodes_used") or []) if op in DESTRUCTIVE)
    if seen:
        bad("destructive-opcode", f"opcode(s) destrutivo(s) no proof: {sorted(set(seen))}")
    if invariant.get("destructive_opcodes"):
        bad("destructive-declared", "o próprio arquivo declara opcodes destrutivos")

    backup = proof.get("backup") or {}
    if not backup.get("sha256"):
        bad("backup-digest", "backup sem SHA-256")
    if not backup.get("portable_sha256"):
        bad("backup-digest", "backup portátil sem SHA-256")

    for step in proof.get("steps") or []:
        if not step.get("ok"):
            bad("step-failed", f"passo {step.get('name')!r} falhou")
    if proof.get("result") != "pass":
        bad("result", f"resultado declarado: {proof.get('result')!r}")

    return (not problems), problems


def load_proofs(directory, families):
    """Scan a directory for proof files and split them by what they actually prove."""
    proofs = []
    refused = []
    invalid = []

    if not os.path.isdir(directory):
        return proofs, refused, invalid, False

    for name in sorted(os.listdir(directory)):
        if not name.endswith(".json"):
            continue
        path = os.path.join(directory, name)
        try:
            with open(path, encoding="utf-8") as handle:
                proof = json.load(handle)
        except (OSError, json.JSONDecodeError) as error:
            invalid.append({"file": path, "kind": None, "problems": [f"[unreadable] {error}"]})
            continue
        if not isinstance(proof, dict) or "device_kind" not in proof:
            continue  # not an epomaker-accept proof (e.g. a backup file)

        kind = proof.get("device_kind")
        catalog_family = (proof.get("board") or {}).get("catalog_family")
        if kind != "physical":
            if kind == "virtual":
                label = "VIRTUAL (uhid) — não é hardware"
            elif kind == "simulated":
                label = "simulado — não é hardware"
            else:
                label = f"tipo desconhecido {kind!r}"
            refused.append(
                {"file": path, "kind": kind, "family": catalog_family, "label": label}
            )
            continue

        ok, problems = verify_proof(proof)
        if not ok:
            invalid.append({"file": path, "kind": kind, "problems": problems})
            continue
        proofs.append(
            {
                "file": path,
                "family": catalog_family,
                "generated_unix": proof.get("generated_unix"),
            }
        )
    return proofs, refused, invalid, True


# --------------------------------------------------------------------------
# score
# --------------------------------------------------------------------------

def _codec_for_registry_family(name):
    for family in FAMILIES:
        if name in family["registry"]:
            return family["name"]
    return None


def compute(inventory_path, report_path, proofs_dir, mapping_path=DEFAULT_MAPPING):
    inventory = load_inventory(inventory_path, mapping_path)
    report = load_conformance(report_path)
    proofs, refused, invalid, proofs_dir_present = load_proofs(proofs_dir, FAMILIES)

    total_records = sum(inventory.values())
    if total_records == 0:
        raise InputError(f"{inventory_path}: nenhum registro")

    weights = {}
    for registry_family, count in inventory.items():
        codec = _codec_for_registry_family(registry_family)
        key = codec or f"unsupported:{registry_family}"
        weights[key] = weights.get(key, 0) + count

    physical_by_family = {}
    for proof in proofs:
        label = proof.get("family")
        for family in FAMILIES:
            if label in family["catalog"]:
                physical_by_family[family["name"]] = physical_by_family.get(family["name"], 0) + 1
                proof["codec_family"] = family["name"]
                break
        else:
            proof["codec_family"] = None

    rows = []
    for family in FAMILIES:
        name = family["name"]
        data = report.get(name)
        if data is None:
            raise InputError(f"{report_path}: família {name} ausente do relatório")
        implemented = data["implemented"]
        gaps = data["gaps"]
        documented = implemented + gaps
        vectors = data["vectors"]
        passing = sum(1 for vector in vectors if vector["passed"])
        # Coverage cannot exceed 100%: some families emit one vector per wire
        # variant while the implemented list groups them under one command.
        conformance = min(1.0, passing / implemented) if implemented else 0.0
        rows.append(
            {
                "family": name,
                "records": weights.get(name, 0),
                "weight": 0.0,
                "implemented": implemented,
                "gaps": gaps,
                "documented": documented,
                "implementation": implemented / documented if documented else 0.0,
                "vectors": len(vectors),
                "passing": passing,
                "vector_ratio": passing / implemented if implemented else 0.0,
                "conformance": conformance,
                "physical": 1.0 if physical_by_family.get(name) else 0.0,
                "proofs": physical_by_family.get(name, 0),
            }
        )

    for row in rows:
        row["weight"] = row["records"] / total_records
        row["score"] = row["implementation"] * row["conformance"] * row["physical"]

    unsupported = {
        key[len("unsupported:"):]: count
        for key, count in weights.items()
        if key.startswith("unsupported:")
    }

    implementation_total = sum(row["weight"] * row["implementation"] for row in rows)
    conformance_total = sum(row["weight"] * row["conformance"] for row in rows)
    physical_total = sum(row["weight"] * row["physical"] for row in rows)
    overall = sum(row["weight"] * row["score"] for row in rows)

    return {
        "schema": SCHEMA,
        "generated_unix": int(time.time()),
        "inputs": {
            "inventory": inventory_path,
            "report": report_path,
            "proofs": proofs_dir,
            "proofs_dir_present": proofs_dir_present,
        },
        "records_total": total_records,
        "families": rows,
        "unsupported": unsupported,
        "totals": {
            "implementation": implementation_total,
            "conformance": conformance_total,
            "physical": physical_total,
            "overall": overall,
        },
        "proofs": {
            "verified_physical": proofs,
            "refused_not_hardware": refused,
            "invalid": invalid,
        },
    }


# --------------------------------------------------------------------------
# rendering
# --------------------------------------------------------------------------

def pct(value):
    return f"{value * 100:5.1f}%"


def render_table(result):
    lines = []
    lines.append("régua — número derivado dos artefatos, sem peso escrito à mão")
    lines.append(f"catálogo: {result['records_total']} registros · inventário "
                 f"{os.path.relpath(result['inputs']['inventory'], ROOT)}")
    lines.append("")
    header = (
        f"{'família':<18} {'disp.':>5} {'peso':>6} {'implement.':>11} "
        f"{'conform.':>9} {'física':>7} {'produto':>8}"
    )
    lines.append(header)
    lines.append("-" * len(header))
    for row in result["families"]:
        lines.append(
            f"{row['family']:<18} {row['records']:>5} {pct(row['weight']):>6} "
            f"{row['implemented']:>3}/{row['documented']:<3} {pct(row['implementation']):>4} "
            f"{row['passing']:>2}/{row['implemented']:<2} {pct(row['conformance']):>4} "
            f"{'sim' if row['physical'] else 'não':>4} {pct(row['score']):>8}"
        )
    for name, count in sorted(result["unsupported"].items()):
        weight = count / result["records_total"]
        lines.append(
            f"{name:<18} {count:>5} {pct(weight):>6} {'0/0':>9} {'—':>9} {'—':>7} {pct(0.0):>8}  sem codec"
        )

    totals = result["totals"]
    lines.append("")
    lines.append(f"implementação (ponderada) : {pct(totals['implementation'])}")
    lines.append(f"conformidade (ponderada)  : {pct(totals['conformance'])}")
    lines.append(f"prova física (ponderada)  : {pct(totals['physical'])}")
    if totals["physical"] > 0:
        lines.append(f"NÚMERO GERAL              : {pct(totals['overall'])}  "
                     f"(média ponderada de implementação × conformidade × prova física)")
    else:
        # Multiplying by zero hides two real numbers. Say what is measured and
        # what is missing instead of printing a 0% that reads like "nothing works".
        lines.append("NÚMERO GERAL              : não aplicável — nenhuma família tem prova "
                     "física verificável, então o produto das três camadas é zero por construção")
        lines.append(f"                            implementação {pct(totals['implementation'])} · "
                     f"conformidade {pct(totals['conformance'])} · prova física 0 de "
                     f"{totals.get('families_total', len(result['families']))} famílias")

    refused = result["proofs"]["refused_not_hardware"]
    if refused:
        counters = {}
        for item in refused:
            counters[item["kind"]] = counters.get(item["kind"], 0) + 1
        loud = ", ".join(f"{count} {kind}" for kind, count in sorted(counters.items()))
        lines.append("")
        lines.append(f"RECUSADO: {len(refused)} prova(s) NÃO contam como evidência física ({loud}).")
        lines.append("  uhid e dublê em memória exercitam caminho de software; não são placa.")
        for item in refused:
            lines.append(f"  - {os.path.basename(item['file'])}: {item['label']}")
    if not result["inputs"]["proofs_dir_present"]:
        lines.append("")
        lines.append(f"SEM PROVA FÍSICA: diretório {result['inputs']['proofs']} não existe "
                     "— zero proofs, não um chute.")
    for item in result["proofs"]["invalid"]:
        lines.append("")
        lines.append(f"PROVA INVÁLIDA recusada: {os.path.basename(item['file'])}")
        for problem in item["problems"][:6]:
            lines.append(f"  - {problem}")
    for proof in result["proofs"]["verified_physical"]:
        family = proof.get("codec_family") or "família não mapeada"
        lines.append(f"PROVA FÍSICA verificada: {os.path.basename(proof['file'])} → {family}")
    return "\n".join(lines)


# --------------------------------------------------------------------------
# persistence / regression
# --------------------------------------------------------------------------

def snapshot_of(result):
    return {
        "schema": SCHEMA,
        "score": result["totals"]["overall"],
        "implementation": result["totals"]["implementation"],
        "conformance": result["totals"]["conformance"],
        "physical": result["totals"]["physical"],
        "generated_unix": result["generated_unix"],
        "families": {row["family"]: row["score"] for row in result["families"]},
    }


def load_snapshot(path):
    if not os.path.exists(path):
        raise InputError(f"{path}: snapshot para --compare não existe")
    try:
        data = read_json(path, "snapshot")
    except InputError:
        raise
    if "score" not in data:
        raise InputError(f"{path}: snapshot sem campo 'score'")
    return data


def report_regression(previous, current):
    lines = []
    delta = current["totals"]["overall"] - previous["score"]
    lines.append(
        f"snapshot anterior: {pct(previous['score'])} · agora: "
        f"{pct(current['totals']['overall'])} · delta {delta * 100:+.1f} p.p."
    )
    for row in current["families"]:
        old = (previous.get("families") or {}).get(row["family"])
        if old is None:
            continue
        if row["score"] < old - 1e-9:
            lines.append(f"  caiu: {row['family']} {pct(old)} → {pct(row['score'])}")
    return "\n".join(lines)


# --------------------------------------------------------------------------
# entry point
# --------------------------------------------------------------------------

def read_json(path, what):
    if not os.path.exists(path):
        raise InputError(f"MISSING INPUT ({what}): {path}")
    try:
        with open(path, encoding="utf-8") as handle:
            return json.load(handle)
    except (OSError, json.JSONDecodeError) as error:
        raise InputError(f"UNREADABLE INPUT ({what}): {path}: {error}")


def build_parser():
    parser = argparse.ArgumentParser(description="Score derived from repo artifacts.")
    parser.add_argument("--inventory", default=DEFAULT_INVENTORY)
    parser.add_argument("--report", default=DEFAULT_REPORT)
    parser.add_argument("--proofs", default=DEFAULT_PROOFS)
    parser.add_argument("--mapping", default=DEFAULT_MAPPING)
    parser.add_argument("--json", action="store_true", help="emit only JSON on stdout")
    parser.add_argument("--save", metavar="PATH", help="write a score snapshot")
    parser.add_argument("--compare", metavar="PATH", help="fail if the score regressed")
    return parser


def main(argv=None):
    args = build_parser().parse_args(argv)
    try:
        if args.report and not os.path.exists(args.report):
            raise InputError(f"MISSING INPUT (report): {args.report}")
        result = compute(args.inventory, args.report, args.proofs, args.mapping)
        previous = load_snapshot(args.compare) if args.compare else None
    except InputError as error:
        print(str(error), file=sys.stderr)
        print("sem número: um artefato de entrada falta ou está inconsistente.", file=sys.stderr)
        return 2

    regressed = previous is not None and result["totals"]["overall"] < previous["score"] - 1e-9

    if args.save:
        with open(args.save, "w", encoding="utf-8") as handle:
            json.dump(snapshot_of(result), handle, indent=2, ensure_ascii=False)
            handle.write("\n")

    if args.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
    else:
        print(render_table(result))

    if previous is not None:
        print(report_regression(previous, result), file=sys.stderr if args.json else sys.stdout)
    if regressed:
        print("REGRESSÃO: o número caiu contra o snapshot salvo.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
