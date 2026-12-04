#!/usr/bin/env python3
"""Extract the wire layer (every frame the vendor bundle sends) into
`re/analysis/coverage/wire.jsonl`.

Source of truth for *where* frames are sent is the meter
`re/analysis/inventory/coverage.json` (produced by `tools/send-coverage.py`,
285 send sites). Source of truth for *what we did with each opcode* is the
per-family table in `docs/PROTOCOL-MAP.md`.

Status mapping (the table's status is about physical proof, the schema is about
our coverage):

    PROVADO EM HARDWARE          -> COVERED        (ours = codec path)
    IMPLEMENTADO NÃO TESTADO     -> PARTIAL        (reason 'sem prova em hardware')
    RECUSADO COM MOTIVO          -> OUT_OF_SCOPE   (registered refusal, reason set)
    SEMÂNTICA NÃO DETERMINADA    -> MISSING        (reason 'semântica não determinada —
                                                    falta captura do fornecedor')
    NÃO IMPLEMENTADO             -> MISSING        (lacuna de código, nosso lado)
    NÃO EXISTE NESTE MODELO      -> OUT_OF_SCOPE   (firmware lacks it)

MISSING tem duas origens que o relatório precisa separar: opcode cujo efeito o
fornecedor não documenta (não é falta de código nosso, é falta de captura) e
opcode cujo efeito é conhecido mas não implementamos. O `reason` carrega a
distinção.

`id` is `wire.<family>.<opcode>.<chunk-line-col>`, stable while the vendor
bundle is unchanged and unique per send site (two sites may share an opcode).

Uso:
    python3 tools/extract-layer-wire.py            # reescreve o JSONL
    python3 tools/extract-layer-wire.py --check    # compara, não grava
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
COVERAGE = ROOT / "re/analysis/inventory/coverage.json"
PROTOCOL_MAP = ROOT / "docs/PROTOCOL-MAP.md"
OUT = ROOT / "re/analysis/coverage/wire.jsonl"
STATUSES = {"COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"}
MAP_STATUS = {
    "PROVADO EM HARDWARE": "COVERED",
    "IMPLEMENTADO NÃO TESTADO": "PARTIAL",
    "RECUSADO COM MOTIVO": "OUT_OF_SCOPE",
    "SEMÂNTICA NÃO DETERMINADA": "MISSING",
    "NÃO IMPLEMENTADO": "MISSING",
    "NÃO EXISTE NESTE MODELO": "OUT_OF_SCOPE",
}

PATH_RE = re.compile(r"`?([\w][\w./-]*\.(?:rs|toml|sh|py|json|md))(?::(\d+)(?:-\d+)?)?`?")
BUNDLE_REL = "re/vendor/app_v4/resources/app/dist/js"


def opnum(text: str) -> int | None:
    m = re.search(r"0x([0-9A-Fa-f]{2})", str(text))
    if m:
        return int(m.group(1), 16)
    m = re.search(r"(\d+)", str(text))
    return int(m.group(1)) if m else None


def load_map() -> dict[tuple[str, object], dict]:
    text = PROTOCOL_MAP.read_text(encoding="utf-8")
    seg = text.split("<!-- BEGIN main-table -->")[1].split("<!-- END main-table -->")[0]
    rows: dict[tuple[str, object], dict] = {}
    for line in seg.strip().split("\n"):
        line = line.strip()
        if not line.startswith("|"):
            continue
        if re.fullmatch(r"\|[\s\-:|]+\|", line):
            continue
        cells = [c.strip() for c in line.strip("|").split("|")]
        if len(cells) != 7 or cells[0] == "família":
            continue
        fam, cmd, op, _direction, effect, status, evidence = cells
        key = (fam, "payload" if "payload" in op.lower() else opnum(op))
        if key in rows:
            continue
        rows[key] = {
            "fam": fam,
            "cmd": cmd.strip("`"),
            "effect": effect,
            "status": status,
            "evidence": evidence,
        }
    return rows


def family_slug(fam: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", fam.lower()).strip("-")
    return slug or "unknown"


def slug(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-") or "item"


def resolve_ours(evidence: str) -> str | None:
    """First repo file quoted in the evidence column, with its line."""
    candidates: list[tuple[str, str]] = []
    for match in PATH_RE.finditer(evidence):
        rel, line = match.group(1).strip("./"), match.group(2)
        for cand in (rel, f"crates/{rel}"):
            path = ROOT / cand
            if path.is_file():
                if line and int(line) <= len(path.read_text(errors="replace").splitlines()):
                    candidates.append((cand, line))
                elif not line:
                    candidates.append((cand, ""))
                break
    # prefer actual source over tests/vectors/docs
    def rank(item: tuple[str, str]) -> int:
        path = item[0]
        if path.endswith(".rs") and "/tests/" not in path and not path.endswith("_test.rs"):
            return 0
        if path.endswith(".rs"):
            return 1
        if path.endswith((".sh", ".toml")):
            return 2
        return 3

    for cand, line in sorted(candidates, key=rank):
        return f"{cand}:{line}" if line else cand
    return None


def short(text: str, limit: int = 140) -> str:
    text = re.sub(r"\s+", " ", text).strip()
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "…"


def build() -> list[dict]:
    coverage = json.loads(COVERAGE.read_text(encoding="utf-8"))
    sites = coverage["sites"]
    table = load_map()
    rows: list[dict] = []
    missing_map: list[str] = []

    for site in sites:
        loc = site["loc"]
        file_name, line_no, col = loc.split(":")
        key = (site["fam"], "payload" if site.get("op") is None else site["op"])
        row = table.get(key)
        if row is None:
            missing_map.append(loc)
            continue
        status = MAP_STATUS.get(row["status"])
        if status is None:
            missing_map.append(f"{loc}: status {row['status']!r}")
            continue
        ours = None
        resolution_note = None
        if status in ("COVERED", "PARTIAL"):
            ours = resolve_ours(row["evidence"])
            if ours is None:
                # a evidência do mapa não aponta mais código nosso: MISSING honesto
                resolution_note = (
                    "símbolo sumiu: a evidência do mapa de protocolo não resolve "
                    f"arquivo:linha nosso ({short(row['evidence'])})"
                )
                status = "MISSING"
        op_tag = "payload" if key[1] == "payload" else f"{key[1]:02x}"
        item_id = (
            f"wire.{family_slug(site['fam'])}.{op_tag}."
            f"{Path(file_name).stem}.{line_no}.{col}"
        )

        reason = None
        if resolution_note:
            reason = resolution_note
        elif status == "PARTIAL":
            reason = "sem prova em hardware"
        elif status == "MISSING":
            if row["status"] == "SEMÂNTICA NÃO DETERMINADA":
                reason = (
                    "semântica não determinada — falta captura do fornecedor"
                )
            else:
                reason = (
                    "não implementado no nosso código; efeito conhecido: "
                    f"{short(row['effect'])}"
                )
        elif status == "OUT_OF_SCOPE":
            reason = (
                "decisão registrada no mapa de protocolo (RECUSADO COM MOTIVO): "
                f"{short(row['effect'])}"
            )

        rows.append(
            {
                "id": item_id,
                "layer": "wire",
                "name": row["cmd"],
                "source": f"{BUNDLE_REL}/{file_name}:{line_no}",
                "ours": ours,
                "status": status,
                "reason": reason,
            }
        )

    if missing_map:
        raise SystemExit(f"pontos de envio sem linha no mapa: {missing_map[:5]}")

    rows.sort(key=lambda r: r["id"])
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        dup = sorted({i for i in ids if ids.count(i) > 1})
        raise SystemExit(f"id duplicado no extrator wire: {dup[:5]}")
    if len(rows) != len(sites):
        raise SystemExit(f"{len(rows)} itens para {len(sites)} pontos de envio")
    return rows


def render(rows: list[dict]) -> str:
    return "".join(
        json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n" for r in rows
    )


def summary(rows: list[dict]) -> str:
    counts = {s: 0 for s in ("COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE")}
    for row in rows:
        counts[row["status"]] += 1
    return ", ".join(f"{k}={v}" for k, v in counts.items())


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
    print(f"{OUT.relative_to(ROOT)}: {len(rows)} itens; {summary(rows)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
