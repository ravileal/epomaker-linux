#!/usr/bin/env python3
"""Consolidate the eight per-layer JSONL files into one registry and generate
`docs/COVERAGE.md`.

Responsibilities
----------------
1. read `re/analysis/coverage/<layer>.jsonl` for the eight layers:
   ui-string, ui-component, service, format, field, wire, route, model;
2. validate each row (`id`, `layer`, `name`, `source`, `status`; `ours` onde
   COVERED/PARTIAL; `reason` onde PARTIAL/OUT_OF_SCOPE; enum fechado; prefixo de
   `id` conhecido);
3. deduplicate by `id` (linhas idênticas colapsam; ids iguais com conteúdo
   diferente reprovam), sort by `id`, write `coverage/items.jsonl`;
4. write `coverage/summary.json` (contagens por camada e por status, lacuna);
5. render `docs/COVERAGE.md` from the consolidated registry — the report is
   generated, never hand-written.

`--verified` é passado por `tools/coverage-all.py` depois de o verificador
comparar fonte x consolidado: só então a frase de veredito entra no documento.

Uso:
    python3 tools/merge-coverage.py             # consolida + resumo + doc
    python3 tools/merge-coverage.py --verified  # idem, com a frase de veredito
"""

from __future__ import annotations

import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
COVERAGE_DIR = ROOT / "re/analysis/coverage"
ITEMS = COVERAGE_DIR / "items.jsonl"
SUMMARY = COVERAGE_DIR / "summary.json"
DOC = ROOT / "docs/COVERAGE.md"

STATUSES = ("COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE")
LAYERS = (
    "ui-string",
    "ui-component",
    "service",
    "format",
    "field",
    "wire",
    "route",
    "model",
)
PREFIXES = {
    "wire",
    "route",
    "component",
    "string",
    "service",
    "port",
    "url",
    "exec",
    "format",
    "persist",
    "iede",
    "default",
    "serialvalid",
    "field",
    "interaction",
    "validation",
    "model",
}
# `layer` é a camada de origem declarada na linha (SCHEMA.md); um arquivo pode
# conter mais de uma (format.jsonl traz default/format/iede/persist/serialvalid,
# field.jsonl traz field/interaction/validation).
LAYER_NAMES = {
    "wire",
    "route",
    "component",
    "string",
    "service",
    "port",
    "url",
    "exec",
    "format",
    "persist",
    "iede",
    "default",
    "serialvalid",
    "field",
    "interaction",
    "validation",
    "model",
    "ui-string",
    "ui-component",
}
REQUIRED = ("id", "layer", "name", "source", "ours", "status", "reason")


def layer_path(layer: str) -> Path:
    return COVERAGE_DIR / f"{layer}.jsonl"


def read_layer(layer: str) -> list[dict]:
    path = layer_path(layer)
    if not path.exists():
        raise FileNotFoundError(f"JSONL da camada ausente: {path}")
    rows: list[dict] = []
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        try:
            rows.append(json.loads(line))
        except json.JSONDecodeError as exc:
            raise ValueError(f"{path.name}:{number}: JSON inválido ({exc})") from exc
    return rows


def row_issues(row: dict) -> list[str]:
    issues: list[str] = []
    missing = [field for field in REQUIRED if field not in row]
    if missing:
        return [f"campos obrigatórios ausentes: {', '.join(missing)}"]
    for field in ("id", "layer", "name", "source"):
        if not str(row[field]).strip():
            issues.append(f"`{field}` vazio")
    status = row["status"]
    if status not in STATUSES:
        issues.append(f"status fora do enum: {status!r}")
    item_id = str(row["id"])
    if "." not in item_id or item_id.split(".", 1)[0] not in PREFIXES:
        issues.append(f"id sem prefixo conhecido: {item_id!r}")
    if status in ("COVERED", "PARTIAL") and not row.get("ours"):
        issues.append("COVERED/PARTIAL sem `ours`")
    if status in ("PARTIAL", "OUT_OF_SCOPE") and not str(row.get("reason") or "").strip():
        issues.append(f"{status} sem `reason`")
    return issues


def merge() -> tuple[list[dict], dict, list[str]]:
    by_id: dict[str, dict] = {}
    issues: list[str] = []
    layer_rows: dict[str, list[dict]] = {}

    for layer in LAYERS:
        rows = read_layer(layer)
        layer_rows[layer] = rows
        for index, row in enumerate(rows, 1):
            where = f"{layer}.jsonl:{index}"
            problems = row_issues(row)
            if row.get("layer") not in LAYER_NAMES:
                problems.append(f"`layer` desconhecida: {row.get('layer')!r}")
            if problems:
                issues.extend(f"{where} {row.get('id', '?')}: {p}" for p in problems)
                continue
            item_id = row["id"]
            previous = by_id.get(item_id)
            if previous is None:
                by_id[item_id] = row
            elif previous != row:
                issues.append(
                    f"id duplicado com conteúdo diferente: {item_id} "
                    f"({previous.get('layer')} x {layer})"
                )

    items = sorted(by_id.values(), key=lambda r: r["id"])
    summary = build_summary(items, layer_rows)
    return items, summary, issues


def build_summary(items: list[dict], layer_rows: dict[str, list[dict]]) -> dict:
    by_status = Counter(row["status"] for row in items)
    by_file: dict[str, dict] = {}
    for layer in LAYERS:
        counts = Counter(row["status"] for row in layer_rows[layer])
        by_file[layer] = {
            "total": len(layer_rows[layer]),
            **{status: counts.get(status, 0) for status in STATUSES},
        }
    by_layer: dict[str, dict] = {}
    for layer in sorted({row["layer"] for row in items}):
        counts = Counter(row["status"] for row in items if row["layer"] == layer)
        by_layer[layer] = {
            "total": sum(counts.values()),
            **{status: counts.get(status, 0) for status in STATUSES},
        }
    out_of_scope = by_status.get("OUT_OF_SCOPE", 0)
    partial = by_status.get("PARTIAL", 0)
    missing = by_status.get("MISSING", 0)
    denominator = len(items) - out_of_scope
    gap = partial + missing
    return {
        "total": len(items),
        "by_status": {status: by_status.get(status, 0) for status in STATUSES},
        "by_file": by_file,
        "by_layer": by_layer,
        "gap": {
            "partial": partial,
            "missing": missing,
            "items": gap,
            "denominator": denominator,
            "percent": round(gap * 100 / denominator, 2) if denominator else 0.0,
        },
    }


def write_items(items: list[dict]) -> None:
    payload = "".join(
        json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n" for row in items
    )
    ITEMS.write_text(payload, encoding="utf-8")


def write_summary(summary: dict) -> None:
    SUMMARY.write_text(
        json.dumps(summary, ensure_ascii=False, indent=1, sort_keys=True) + "\n",
        encoding="utf-8",
    )


def area_of(row: dict) -> str:
    layer = row["layer"]
    source = Path(row["source"].split(":", 1)[0]).name
    if layer in ("ui-string", "ui-component"):
        return f"chunk `{source}`"
    if layer == "wire":
        parts = row["id"].split(".")
        return f"família `{parts[1]}`"
    if layer == "route":
        return row["name"]
    if layer in ("service", "format", "persist", "iede", "default", "serialvalid"):
        return f"prefixo `{row['id'].split('.', 1)[0]}`"
    if layer == "field":
        return "campos do catálogo (`models.json`)"
    if layer == "interaction":
        return "interações de tela (`ui.json`)"
    if layer == "validation":
        return "validações de campo (`ui.json`)"
    if layer == "model":
        return "catálogo de modelos"
    return layer


def write_docs(items: list[dict], summary: dict, verified: bool) -> None:
    lines: list[str] = []
    add = lines.append
    add("# Cobertura total")
    add("")
    add(
        "Documento gerado por `tools/merge-coverage.py` a partir dos oito JSONL de "
        "`re/analysis/coverage/`. Não editar à mão: qualquer número abaixo sai do "
        "registro consolidado `items.jsonl`."
    )
    add("")
    add("## Números")
    add("")
    add(f"- total de itens: **{summary['total']}**")
    add("")
    add("| status | itens |")
    add("|---|---:|")
    for status in STATUSES:
        add(f"| {status} | {summary['by_status'][status]} |")
    gap = summary["gap"]
    add("")
    add(
        f"Lacuna real (**MISSING + PARTIAL**): **{gap['items']}** itens "
        f"({gap['missing']} MISSING + {gap['partial']} PARTIAL), "
        f"**{gap['percent']:.1f}%** do total sem os OUT_OF_SCOPE "
        f"({gap['items']}/{gap['denominator']})."
    )
    add("")
    add("## Por arquivo (8 camadas)")
    add("")
    add("| arquivo | JSONL | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |")
    add("|---|---|---:|---:|---:|---:|---:|")
    for layer in LAYERS:
        stats = summary["by_file"][layer]
        link = f"[{layer}.jsonl](../re/analysis/coverage/{layer}.jsonl)"
        add(
            f"| {layer} | {link} | {stats['total']} | {stats['COVERED']} | "
            f"{stats['PARTIAL']} | {stats['MISSING']} | {stats['OUT_OF_SCOPE']} |"
        )
    add("")
    add("## Por camada declarada na linha")
    add("")
    add("| camada | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |")
    add("|---|---:|---:|---:|---:|---:|")
    for layer, stats in summary["by_layer"].items():
        add(
            f"| {layer} | {stats['total']} | {stats['COVERED']} | "
            f"{stats['PARTIAL']} | {stats['MISSING']} | {stats['OUT_OF_SCOPE']} |"
        )
    add("")
    add("## MISSING, por área e por quê")
    add("")
    missing_rows = [row for row in items if row["status"] == "MISSING"]
    if not missing_rows:
        add("Nenhum item MISSING no registro.")
    else:
        groups: dict[tuple[str, str], list[dict]] = defaultdict(list)
        for row in missing_rows:
            groups[(row["layer"], area_of(row))].append(row)
        rendered = 0
        for layer, layer_stats in summary["by_layer"].items():
            if not layer_stats["MISSING"]:
                continue
            layer_groups = sorted(
                ((area, rows) for (group_layer, area), rows in groups.items() if group_layer == layer),
                key=lambda pair: pair[0],
            )
            add(f"### {layer}")
            add("")
            for area, rows in layer_groups:
                unit = "item" if len(rows) == 1 else "itens"
                add(f"**{area}** — {len(rows)} {unit}")
                add("")
                for row in rows:
                    reason = (row.get("reason") or "").strip() or "sem motivo registrado"
                    name = " ".join(str(row.get("name") or "").split())
                    label = f"`{row['id']}`"
                    if name:
                        label += f" ({name})"
                    add(f"- {label} — {reason}")
                add("")
                rendered += len(rows)
        if rendered != len(missing_rows):
            raise SystemExit(
                f"doc: {rendered} MISSING renderizados de {len(missing_rows)}"
            )
    add("## Veredito")
    add("")
    if verified:
        add(
            "**Nenhum item sem linha.** Os oito extratores regeneram o consolidado "
            f"item a item ({summary['total']} itens), todo `ours` de COVERED/PARTIAL "
            "aponta para caminho ou símbolo existente no repositório, todo "
            "OUT_OF_SCOPE tem motivo e nenhum `id` se repete."
        )
    else:
        add(
            "Veredito não emitido: rode `python3 tools/coverage-all.py`. A frase "
            "\"nenhum item sem linha\" só entra quando a re-extração bate com o "
            "consolidado."
        )
    add("")
    DOC.write_text("\n".join(lines), encoding="utf-8")


def print_summary(summary: dict, issues: list[str]) -> None:
    print(f"itens: {summary['total']}")
    print("por arquivo:")
    for layer in LAYERS:
        stats = summary["by_file"][layer]
        print(
            f"  {layer:<12} {stats['total']:>5}  "
            f"COVERED={stats['COVERED']} PARTIAL={stats['PARTIAL']} "
            f"MISSING={stats['MISSING']} OUT_OF_SCOPE={stats['OUT_OF_SCOPE']}"
        )
    print("por status:")
    for status in STATUSES:
        print(f"  {status:<12} {summary['by_status'][status]:>5}")
    gap = summary["gap"]
    print(
        f"lacuna (MISSING+PARTIAL): {gap['items']}/{gap['denominator']} "
        f"= {gap['percent']:.2f}% sem OUT_OF_SCOPE"
    )
    if issues:
        print(f"PROBLEMAS: {len(issues)}")
        for issue in issues[:20]:
            print(f"  - {issue}")
    else:
        print("registro válido")


def main() -> int:
    verified = "--verified" in sys.argv[1:]
    try:
        items, summary, issues = merge()
    except (FileNotFoundError, ValueError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        return 1
    if issues:
        print_summary(summary, issues)
        print("FAIL: consolidado não escrito; corrija as linhas acima", file=sys.stderr)
        return 1
    write_items(items)
    write_summary(summary)
    write_docs(items, summary, verified)
    print_summary(summary, issues)
    print(
        f"escrito: {ITEMS.relative_to(ROOT)}, {SUMMARY.relative_to(ROOT)}, "
        f"{DOC.relative_to(ROOT)}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
