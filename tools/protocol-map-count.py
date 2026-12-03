#!/usr/bin/env python3
"""Conferência de docs/PROTOCOL-MAP.md.

Lê a tabela principal do mapa de protocolo, valida o vocabulário de status e o
campo de evidência de cada linha, e conta as linhas por status e por família.
Falha (código 1) se alguma linha tiver status fora do enum, se faltar o campo de
evidência/citação, ou se a soma por status não fechar com o total de linhas.

Uso: python3 tools/protocol-map-count.py
"""
import re
import sys
from collections import Counter, OrderedDict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs" / "PROTOCOL-MAP.md"

STATUSES = [
    "PROVADO EM HARDWARE",
    "IMPLEMENTADO NÃO TESTADO",
    "NÃO IMPLEMENTADO",
    "RECUSADO COM MOTIVO",
    "NÃO EXISTE NESTE MODELO",
    "SEMÂNTICA NÃO DETERMINADA",
]

FAMILIES = [
    "royuan · gen2",
    "royuan · yc500",
    "CH585 · mouse",
    "CH585 · receptor",
    "SONIX · B (0xFF13)",
    "SONIX · A (AA 55)",
    "OEM SDK · Nex Pro",
    "OEM SDK · Nex LITE",
    "VIA · QMK",
    "睿联威 · RLW",
    "Pan1080 · mouse",
    "transporte · 24G/dongle",
    "áudio · A5 5A",
]

# arquivo:linha (rs/js/json/md), arquivo@offset do chunk, ou artefato em proofs/
CITE = re.compile(
    r"(?:[\w./-]+\.(?:rs|js|json|md|epbk|bin)(?::\d+|@\d+)?|proofs/[\w./-]+)"
)

BEGIN = "<!-- BEGIN main-table -->"
END = "<!-- END main-table -->"

# Contrato desta versão do mapa: 102 Royuan + 120 CH585/SONIX + 68 OEM/VIA/RLW
# + 26 das três famílias de transporte/mouse/áudio abertas para fechar a cobertura
# de pontos de envio (18 Pan1080 + 7 transporte + 1 áudio). O SONIX · A ganhou uma
# linha própria de SLEEP quando o CLOCK foi implementado: 16 linhas no perfil A.
CONTRACT_TOTAL = 316


def fail(msg):
    print(f"FALHA: {msg}")
    return 1


def main() -> int:
    if not DOC.exists():
        return fail(f"{DOC} não existe")
    text = DOC.read_text(encoding="utf-8")

    if BEGIN not in text or END not in text:
        return fail("marcadores da tabela principal ausentes")

    block = text.split(BEGIN, 1)[1].split(END, 1)[0]
    rows = []
    errors = []
    for n, line in enumerate(block.splitlines(), 1):
        if not line.startswith("| "):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if cells[0] in ("família",) or set(cells[0]) <= {"-", ":"}:
            continue
        if len(cells) != 7:
            errors.append(f"linha {n}: {len(cells)} colunas, esperado 7")
            continue
        family, name, opcode, direction, effect, status, evidence = cells
        if family not in FAMILIES:
            errors.append(f"linha {n}: família desconhecida {family!r}")
        if status not in STATUSES:
            errors.append(f"linha {n}: status fora do enum {status!r}")
        if not evidence:
            errors.append(f"linha {n}: campo de evidência vazio")
        elif not CITE.search(evidence):
            errors.append(f"linha {n}: evidência sem arquivo:linha ({evidence[:60]!r})")
        rows.append((family, name, opcode, status))

    if errors:
        for e in errors[:20]:
            print(f"FALHA: {e}")
        return 1

    by_status = Counter(r[3] for r in rows)
    by_family = OrderedDict((f, Counter()) for f in FAMILIES)
    for family, _name, _opcode, status in rows:
        by_family[family][status] += 1

    declared = re.search(r"\*\*(\d+) linhas\*\* de comando", text)
    declared_total = int(declared.group(1)) if declared else None

    print(f"docs/PROTOCOL-MAP.md — {len(rows)} linhas de comando")
    print("status: " + " · ".join(f"{s} {by_status[s]}" for s in STATUSES))
    print(f"soma por status: {sum(by_status.values())} | linhas na tabela: {len(rows)}")
    print("por família:")
    for family, counts in by_family.items():
        if not counts:
            continue
        detail = " · ".join(f"{s} {counts[s]}" for s in STATUSES if counts[s])
        print(f"  {family}: {sum(counts.values())} = {detail}")

    if sum(by_status.values()) != len(rows):
        return fail("soma por status não fecha com as linhas da tabela")
    if declared_total is not None and declared_total != len(rows):
        return fail(f"cabeçalho declara {declared_total}, tabela tem {len(rows)}")
    if len(rows) != CONTRACT_TOTAL:
        return fail(f"total {len(rows)} diverge do contrato de {CONTRACT_TOTAL} linhas")
    print("OK: status no enum, evidência em toda linha, soma fecha")
    return 0


if __name__ == "__main__":
    sys.exit(main())
