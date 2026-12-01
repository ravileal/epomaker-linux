#!/usr/bin/env python3
"""Confere que toda linha de variants.json existe de fato no byte indicado.

Para cada (nome, evidence) das 13 tabelas: lê o chunk citado no byte_offset e
compara com o `snippet`. Também checa que o valor da tabela aparece no snippet.
Sai com código 1 se algo divergir.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))


def main():
    with open(os.path.join(HERE, "..", "variants.json")) as fh:
        doc = json.load(fh)

    cache = {}
    rows = 0
    bad = 0
    for variant in doc["variants"]:
        for name, entry in variant["table"].items():
            ev = entry["evidence"]
            path = os.path.join(ROOT, ev["file"])
            if path not in cache:
                with open(path, encoding="utf8", errors="replace") as fh:
                    cache[path] = fh.read()
            text = cache[path]
            got = text[ev["byte_offset"] : ev["byte_offset"] + len(ev["snippet"])]
            rows += 1
            if got != ev["snippet"]:
                bad += 1
                print(f"DIVERGE {ev['file']}@{ev['byte_offset']}: {got!r} != {ev['snippet']!r}")
            if f"={entry['opcode']};" not in ev["snippet"]:
                bad += 1
                print(f"VALOR {variant['id']}/{name}: snippet não contém ={entry['opcode']};")

    print(f"{rows} linhas conferidas, {bad} divergências")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
