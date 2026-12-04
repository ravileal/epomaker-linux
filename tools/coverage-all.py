#!/usr/bin/env python3
"""Total-coverage verifier: re-extract all eight layers in a sandbox and
compare them with the consolidated registry.

What it does
------------
1. builds a throw-away sandbox (the repo's inputs symlinked, a real
   `re/analysis/coverage/` inside it) and runs the eight
   `tools/extract-layer-*.py` there — the repo's JSONL are never touched;
2. compares id sets per layer with `re/analysis/coverage/items.jsonl`;
3. validates every consolidated line:
   - `id` duplicado;
   - status fora do enum;
   - `OUT_OF_SCOPE`/`PARTIAL` sem `reason`;
   - `ours` de COVERED/PARTIAL que não existe no repositório (caminho ou símbolo);
   - campos obrigatórios.
4. falha (exit != 0) nomeando a regra e a contagem; em caso de sucesso, emite a
   frase de veredito em `docs/COVERAGE.md`.

Uso:
    python3 tools/coverage-all.py            # verifica
    python3 tools/coverage-all.py --keep     # mantém o sandbox para inspeção
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
COVERAGE_DIR = ROOT / "re/analysis/coverage"
ITEMS = COVERAGE_DIR / "items.jsonl"

LAYERS = (
    ("ui-string", "extract-layer-ui-strings.py"),
    ("ui-component", "extract-layer-ui-components.py"),
    ("service", "extract-layer-services.py"),
    ("format", "extract-layer-formats.py"),
    ("field", "extract-layer-device.py"),
    ("wire", "extract-layer-wire.py"),
    ("route", "extract-layer-route.py"),
    ("model", "extract-layer-model.py"),
)
STATUSES = {"COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"}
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
PREFIX_FILE = {
    "string": "ui-string",
    "component": "ui-component",
    "service": "service",
    "exec": "service",
    "port": "service",
    "url": "service",
    "default": "format",
    "format": "format",
    "persist": "format",
    "iede": "format",
    "serialvalid": "format",
    "field": "field",
    "interaction": "field",
    "validation": "field",
    "wire": "wire",
    "route": "route",
    "model": "model",
}
REQUIRED = ("id", "layer", "name", "source", "ours", "status", "reason")


def load_merge():
    spec = importlib.util.spec_from_file_location(
        "merge_coverage", ROOT / "tools/merge-coverage.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def file_of(row: dict) -> str:
    prefix = str(row.get("id", "")).split(".", 1)[0]
    if prefix in PREFIX_FILE:
        return PREFIX_FILE[prefix]
    fallback = {"ui-string": "ui-string", "ui-component": "ui-component"}
    layer = str(row.get("layer") or "")
    return fallback.get(layer, layer)


def build_sandbox(keep: bool) -> Path:
    sandbox = Path(tempfile.mkdtemp(prefix="coverage-all-"))
    (sandbox / "tools").mkdir()
    (sandbox / "re/analysis/coverage").mkdir(parents=True)
    # entradas: tudo do repo é leitura, exceto tools/ e re/analysis/coverage/
    for entry in ROOT.iterdir():
        if entry.name in {"tools", "re", "target", ".git", ".ruff_cache"}:
            continue
        os.symlink(entry.resolve(), sandbox / entry.name)
    os.symlink((ROOT / "re/vendor").resolve(), sandbox / "re/vendor")
    for entry in (ROOT / "re/analysis").iterdir():
        if entry.name == "coverage":
            continue
        os.symlink(entry.resolve(), sandbox / "re/analysis" / entry.name)
    for _layer, script in LAYERS:
        shutil.copy(ROOT / "tools" / script, sandbox / "tools" / script)
    shutil.copy(ROOT / "tools/gen-registry.py", sandbox / "tools/gen-registry.py")
    return sandbox


def run_extractors(sandbox: Path) -> tuple[dict[str, list[dict]], list[str]]:
    outputs: dict[str, list[dict]] = {}
    errors: list[str] = []
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    for layer, script in LAYERS:
        proc = subprocess.run(
            [sys.executable, str(sandbox / "tools" / script)],
            cwd=sandbox,
            capture_output=True,
            text=True,
            env=env,
            timeout=300,
        )
        if proc.returncode != 0:
            tail = (proc.stderr or proc.stdout).strip().splitlines()[-3:]
            errors.append(f"{layer}: {script} rc={proc.returncode}: {' | '.join(tail)}")
            continue
        path = sandbox / "re/analysis/coverage" / f"{layer}.jsonl"
        if not path.exists():
            errors.append(f"{layer}: extrator não escreveu {path.name}")
            continue
        rows: list[dict] = []
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if not line.strip():
                continue
            try:
                rows.append(json.loads(line))
            except json.JSONDecodeError as exc:
                errors.append(f"{layer}:{number}: JSON inválido ({exc})")
        outputs[layer] = rows
    return outputs, errors


def ours_problem(ours: str, line_cache: dict[str, int]) -> str | None:
    text = str(ours).strip()
    path_text, line_spec = text, None
    head, sep, tail = text.rpartition(":")
    if sep and re.fullmatch(r"\d+(?:-\d+)?", tail):
        path_text, line_spec = head, tail
    candidate = Path(path_text)
    if not candidate.is_absolute():
        candidate = ROOT / path_text
    if candidate.is_file():
        if line_spec:
            start = int(line_spec.split("-")[0])
            if path_text not in line_cache:
                line_cache[path_text] = len(
                    candidate.read_text(errors="replace").splitlines()
                )
            if start > line_cache[path_text]:
                return f"linha {start} além do fim de {path_text}"
        return None
    # símbolo: tem de existir em código nosso
    found = subprocess.run(
        ["rg", "-F", "-l", "-m", "1", "--", text, "crates", "packaging"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if found.returncode == 0 and found.stdout.strip():
        return None
    return "caminho/símbolo inexistente"


def main() -> int:
    keep = "--keep" in sys.argv[1:]
    sandbox = build_sandbox(keep)
    line_cache: dict[str, int] = {}
    try:
        fresh, errors = run_extractors(sandbox)
        if errors:
            for error in errors:
                print(f"FAIL  extração  {error}")
            return 1

        if not ITEMS.exists():
            print(f"FAIL  consolidado ausente: {ITEMS.relative_to(ROOT)} (rode merge-coverage.py)")
            return 1
        consolidated = [
            json.loads(line)
            for line in ITEMS.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

        print("coverage-all: 8 camadas re-extraídas em sandbox")
        heap = Counter(file_of(row) for row in consolidated)
        for layer, _script in LAYERS:
            print(f"  {layer:<12} fonte={len(fresh[layer]):>5}  consolidado={heap.get(layer, 0):>5}")

        by_file_fresh = defaultdict(set)
        for layer, rows in fresh.items():
            by_file_fresh[layer].update(row["id"] for row in rows)
        by_file_consolidated = defaultdict(set)
        for row in consolidated:
            by_file_consolidated[file_of(row)].add(row["id"])

        failures: list[str] = []

        # regra 1 — item na fonte sem linha
        source_extra = {}
        for layer, _script in LAYERS:
            extra = by_file_fresh[layer] - by_file_consolidated.get(layer, set())
            if extra:
                source_extra[layer] = sorted(extra)
        total_extra = sum(len(v) for v in source_extra.values())
        print(f"regra 1 (item na fonte sem linha): {total_extra}")
        for layer, ids in source_extra.items():
            failures.append(f"regra 1: {layer} tem {len(ids)} ids sem linha")
            for item in ids[:5]:
                print(f"   {layer}: {item}")

        # regra 2 — linha sem item
        orphan = {}
        for layer, _script in LAYERS:
            extra = by_file_consolidated.get(layer, set()) - by_file_fresh[layer]
            if extra:
                orphan[layer] = sorted(extra)
        total_orphan = sum(len(v) for v in orphan.values())
        print(f"regra 2 (linha sem item): {total_orphan}")
        for layer, ids in orphan.items():
            failures.append(f"regra 2: {layer} tem {len(ids)} linhas sem fonte")
            for item in ids[:5]:
                print(f"   {layer}: {item}")

        # regra 3 — id duplicado (consolidado e fonte)
        dup_counter = Counter(row.get("id") for row in consolidated)
        duplicates = sorted(item for item, count in dup_counter.items() if count > 1)
        for layer, rows in fresh.items():
            counter = Counter(row.get("id") for row in rows)
            duplicates.extend(
                f"{layer}:{item}" for item, count in counter.items() if count > 1
            )
        print(f"regra 3 (id duplicado): {len(duplicates)}")
        for item in duplicates[:5]:
            print(f"   {item}")
        if duplicates:
            failures.append(f"regra 3: {len(duplicates)} ids duplicados")

        # regra 4 — status fora do enum / campos obrigatórios
        bad_status = []
        bad_fields = []
        for row in consolidated:
            missing = [field for field in REQUIRED if field not in row]
            if missing:
                bad_fields.append(f"{row.get('id', '?')}: falta {','.join(missing)}")
            if row.get("status") not in STATUSES:
                bad_status.append(f"{row.get('id', '?')}: {row.get('status')!r}")
            if row.get("layer") not in LAYER_NAMES:
                bad_status.append(f"{row.get('id', '?')}: layer {row.get('layer')!r}")
            if not str(row.get("source") or "").strip():
                bad_fields.append(f"{row.get('id', '?')}: source vazio")
        print(f"regra 4 (status fora do enum): {len(bad_status)}")
        print(f"       (campos obrigatórios ausentes): {len(bad_fields)}")
        for item in (bad_status + bad_fields)[:5]:
            print(f"   {item}")
        if bad_status:
            failures.append(f"regra 4: {len(bad_status)} status/layer inválidos")
        if bad_fields:
            failures.append(f"campos obrigatórios: {len(bad_fields)} linhas")

        # regra 5 — reason obrigatório
        oos_no_reason = [
            row["id"]
            for row in consolidated
            if row.get("status") == "OUT_OF_SCOPE"
            and not str(row.get("reason") or "").strip()
        ]
        partial_no_reason = [
            row["id"]
            for row in consolidated
            if row.get("status") == "PARTIAL"
            and not str(row.get("reason") or "").strip()
        ]
        print(f"regra 5 (OUT_OF_SCOPE sem reason): {len(oos_no_reason)}")
        print(f"       (PARTIAL sem reason): {len(partial_no_reason)}")
        for item in (oos_no_reason + partial_no_reason)[:5]:
            print(f"   {item}")
        if oos_no_reason:
            failures.append(f"regra 5: {len(oos_no_reason)} OUT_OF_SCOPE sem reason")
        if partial_no_reason:
            failures.append(f"regra 5: {len(partial_no_reason)} PARTIAL sem reason")

        # regra 6 — ours inexistente
        bad_ours = []
        checked = 0
        for row in consolidated:
            if row.get("status") not in ("COVERED", "PARTIAL"):
                continue
            checked += 1
            problem = ours_problem(row.get("ours"), line_cache)
            if problem:
                bad_ours.append(f"{row['id']}: {row.get('ours')!r} ({problem})")
        print(f"regra 6 (ours inexistente): {len(bad_ours)}  [de {checked} COVERED/PARTIAL]")
        for item in bad_ours[:5]:
            print(f"   {item}")
        if bad_ours:
            failures.append(f"regra 6: {len(bad_ours)} ours inexistentes")

        if failures:
            print()
            print(f"FAIL: {len(failures)} regra(s) violada(s), consolidado não verificado")
            for failure in failures:
                print(f"  - {failure}")
            return 1

        # veredito: só agora o documento recebe a frase
        merge = load_merge()
        layer_rows = defaultdict(list)
        for row in consolidated:
            layer_rows[file_of(row)].append(row)
        summary = merge.build_summary(consolidated, dict(layer_rows))
        merge.write_docs(consolidated, summary, verified=True)
        gap = summary["gap"]
        print()
        print(
            f"PASS: {summary['total']} itens, 8 camadas, nenhuma lacuna não mapeada "
            f"({gap['items']} MISSING+PARTIAL = {gap['percent']:.2f}% sem OUT_OF_SCOPE)"
        )
        print(f"veredito emitido em {merge.DOC.relative_to(ROOT)}")
        return 0
    finally:
        if keep:
            print(f"sandbox preservado: {sandbox}")
        else:
            shutil.rmtree(sandbox, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
