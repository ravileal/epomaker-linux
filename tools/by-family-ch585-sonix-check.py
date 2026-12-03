#!/usr/bin/env python3
"""Conferência de re/analysis/protocol-map/by-family/ch585-sonix.md.

Lê o documento, valida o vocabulário de status e a citação arquivo:linha de cada
linha, conta por família e cruza a atribuição com raw-commands.json.

Uso: python3 tools/by-family-ch585-sonix-check.py
Sai com código 1 se alguma linha não tiver status válido ou citação.
"""
import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "re/analysis/protocol-map/by-family/ch585-sonix.md"
RAW = ROOT / "re/analysis/protocol-map/raw-commands.json"

STATUSES = [
    "PROVADO EM HARDWARE",
    "IMPLEMENTADO NÃO TESTADO",
    "NÃO IMPLEMENTADO",
    "RECUSADO COM MOTIVO",
    "NÃO EXISTE NESTE MODELO",
]
SHORT = {
    "PROVADO EM HARDWARE": "provados",
    "IMPLEMENTADO NÃO TESTADO": "impl.",
    "NÃO IMPLEMENTADO": "faltando",
    "RECUSADO COM MOTIVO": "recusados",
    "NÃO EXISTE NESTE MODELO": "não existe",
}
CITE = re.compile(r"(?:[\w./-]+\.(?:rs|js|json|md)):\d+")


def family_of(line: str):
    if line.startswith("## 1."):
        return "CH585"
    if line.startswith("## 2."):
        return "SONIX"
    if line.startswith("# 2.") or line.startswith("## 2.1"):
        return "SONIX"
    return None


def main() -> int:
    text = DOC.read_text(encoding="utf-8")
    rows = []
    family = None
    errors = []
    in_command_table = False
    for n, line in enumerate(text.splitlines(), 1):
        fam = family_of(line)
        if fam:
            family = fam
        if line.startswith("#"):
            in_command_table = False
        if "Status no nosso código" in line:
            in_command_table = True
            continue
        if not line.startswith("|"):
            in_command_table = False
            continue
        if not in_command_table:
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if all(set(c) <= {"-", ":"} and c for c in cells):
            continue
        if len(cells) != 9:
            errors.append(f"linha {n}: {len(cells)} colunas (esperado 9)")
            continue
        status = cells[6]
        base = next((s for s in STATUSES if status.startswith(s)), None)
        if base is None:
            errors.append(f"linha {n}: status inválido: {status!r}")
            continue
        evidence = cells[7]
        if not CITE.search(evidence):
            errors.append(f"linha {n}: sem citação arquivo:linha em {evidence!r}")
            continue
        rows.append(
            {
                "line": n,
                "family": family,
                "name": cells[0],
                "opcode": cells[1],
                "status": base,
                "undetermined": cells[8].startswith("não determinada"),
            }
        )

    if not rows:
        print("ERRO: nenhuma linha de tabela encontrada", file=sys.stderr)
        return 1

    print(f"arquivo: {DOC.relative_to(ROOT)} ({len(rows)} linhas de comando)")
    totals = 0
    for fam in ("CH585", "SONIX"):
        fr = [r for r in rows if r["family"] == fam]
        c = Counter(r["status"] for r in fr)
        und = sum(1 for r in fr if r["undetermined"])
        totals += len(fr)
        print(
            f"{fam}: total {len(fr)} = "
            + " · ".join(f"{c[s]} {SHORT[s]}" for s in STATUSES)
            + f" · não determinadas {und} · inalcançáveis sem hardware {len(fr)}"
        )
    print(f"soma das famílias: {totals}")

    raw = json.loads(RAW.read_text(encoding="utf-8"))
    pairs = raw["commands"]
    ch585_chunks = {"80abe9f8.js", "fb90a2fd.js", "020f657e.js"}
    only_dongle = [c for c in pairs if set(c["files"]) <= ch585_chunks]
    touches_dongle = [c for c in pairs if any(f in ch585_chunks for f in c["files"])]
    mouse_chunk = [c for c in pairs if "960b540a.js" in c["files"]]
    print(
        "raw-commands.json: "
        f"{len(pairs)} pares · mouse CH585 {len(mouse_chunk)} · "
        f"dongle CH585 {len(only_dongle)} exclusivos ({len(touches_dongle)} tocam os chunks) · "
        "SONIX 0"
    )

    opcodes = {c["opcode"] for c in touches_dongle}
    names = {}
    for c in pairs:
        if c["opcode"] in opcodes:
            names.setdefault(c["opcode"], set()).add(c["name"])
    col = {k: v for k, v in names.items() if len(v) > 1}
    print(
        "colisões de nome nos opcodes do dongle CH585: "
        + ", ".join(f"0x{k:02X}→{len(v)} nomes" for k, v in sorted(col.items()))
    )

    if errors:
        print("\nFALHAS:")
        for e in errors[:20]:
            print(" -", e)
        return 1
    print("vocabulário e citações: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
