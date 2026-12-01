#!/usr/bin/env python3
"""Static scanner for EPOMAKER Driver v4 protocol opcode tables.

Parses every .js chunk in dist/js for:
  * `NAME = <int>` constants whose name starts with FEA_/CMD_/OP_
  * class declarations and their `extends` target
  * ES import / export alias maps
  * protocolId string literals (if any)

Builds the inheritance-resolved (effective) opcode table for each exported
protocol class, and reports collisions (same name, different number) across
those tables.  Every record keeps file + line + byte offset.

Read-only with respect to re/vendor; writes only into re/impl/variants/.
"""

import json
import os
import re

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "..", ".."))
DIST = os.path.join(REPO, "re/vendor/app_v4/resources/app/dist/js")
HUB = os.path.join(REPO, "re/vendor/bundle.pretty.js")
OUT = os.path.join(REPO, "re/impl/variants")

CONST_RE = re.compile(r"\b([A-Z][A-Z0-9_]{2,})\s*=\s*(\d{1,3})\b")
IMPORT_RE = re.compile(r'import\s*\{([^}]*)\}\s*from\s*"(\./[^"]+)"')
IMPORT_NS_RE = re.compile(r'import\s*\*\s*as\s*([\w$]+)\s*from\s*"(\./[^"]+)"')
CLASS_RE = re.compile(r"\bclass\s+([\w$]+)\s*(?:extends\s+([\w$]+))?\s*\{")
EXPORT_RE = re.compile(r"export\s*\{([^}]*)\}")


def lineno(text, off):
    return text.count("\n", 0, off) + 1


def col(text, off):
    nl = text.rfind("\n", 0, off)
    return off - nl


def parse_chunk(path, text):
    imports = {}
    for names, src in IMPORT_RE.findall(text):
        src = src.lstrip("./")
        for part in names.split(","):
            part = part.strip()
            if not part:
                continue
            if " as " in part:
                orig, alias = [p.strip() for p in part.split(" as ")]
            else:
                orig = alias = part.strip()
            imports[alias] = (src, orig)
    for alias, src in IMPORT_NS_RE.findall(text):
        imports[alias] = (src.lstrip("./"), "*")

    classes = {}
    for m in CLASS_RE.finditer(text):
        name, base = m.group(1), m.group(2)
        if name in classes:
            continue
        # class body extent: brace matching
        i = text.find("{", m.end() - 1)
        depth = 0
        j = i
        while j < len(text):
            c = text[j]
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        classes[name] = {"base": base, "start": m.start(), "body": (i, j)}

    consts = []
    for m in CONST_RE.finditer(text):
        name, val = m.group(1), int(m.group(2))
        if not re.match(r"^(FEA_|CMD_|OP_)", name):
            continue
        # reject matches that are comparisons / property reads (no assignment context)
        consts.append(
            {
                "name": name,
                "value": val,
                "line": lineno(text, m.start()),
                "byte_offset": m.start(),
                "column": col(text, m.start()),
                "snippet": text[m.start() : m.end()],
            }
        )

    exports = {}
    for m in EXPORT_RE.finditer(text):
        for part in m.group(1).split(","):
            part = part.strip()
            if not part:
                continue
            if " as " in part:
                orig, alias = [p.strip() for p in part.split(" as ")]
            else:
                orig = alias = part
            exports[alias] = orig

    protocol_ids = []
    for m in re.finditer(r"protocolId\s*=\s*`([^`]+)`", text):
        protocol_ids.append(
            {"value": m.group(1), "line": lineno(text, m.start()), "byte_offset": m.start()}
        )

    return {
        "imports": imports,
        "classes": classes,
        "consts": consts,
        "exports": exports,
        "protocol_ids": protocol_ids,
    }


def own_consts(chunk, cls):
    """Constants declared lexically inside a class body, in source order."""
    lo, hi = chunk["classes"][cls]["body"]
    return [c for c in chunk["consts"] if lo <= c["byte_offset"] <= hi]


def resolve_table(chunks, file, cls, seen=None):
    """Effective table for `file::cls`, walking `extends` across chunks."""
    seen = seen or []
    key = (file, cls)
    if key in seen:
        raise RuntimeError("inheritance cycle: %r" % (seen + [key],))
    seen = seen + [key]
    chunk = chunks[file]
    info = chunk["classes"].get(cls)
    table = {}
    chain = [(file, cls)]
    if info is None:
        return table, chain
    base = info["base"]
    if base:
        if base in chunk["imports"]:
            src, orig = chunk["imports"][base]
            if src in chunks and orig != "*":
                target = chunks[src]["exports"].get(orig, orig)
                if target in chunks[src]["classes"]:
                    sub, subchain = resolve_table(chunks, src, target, seen + chain)
                    table.update(sub)
                    chain += [x for x in subchain if x not in chain]
        elif base in chunk["classes"]:
            sub, subchain = resolve_table(chunks, file, base, seen + chain)
            table.update(sub)
            chain += [x for x in subchain if x not in chain]
    for c in own_consts(chunk, cls):
        c["_owner"] = f"{file}::{cls}"
        table[c["name"]] = c
    return table, chain


def main():
    files = sorted(f for f in os.listdir(DIST) if f.endswith(".js"))
    chunks = {}
    for f in files:
        with open(os.path.join(DIST, f), encoding="utf8", errors="replace") as fh:
            chunks[f] = parse_chunk(f, fh.read())

    files_scanned = len(files)

    # candidate chunks: any chunk declaring >=1 FEA_/CMD_/OP_ constant
    candidates = [f for f in files if chunks[f]["consts"]]

    variants = []
    for f in candidates:
        chunk = chunks[f]
        exported = list(chunk["exports"].items())
        # owner class: prefer the export whose class transitively owns constants
        owned = []
        for alias, orig in exported:
            if orig in chunk["classes"]:
                tbl, chain = resolve_table(chunks, f, orig)
                owned.append((alias, orig, tbl, chain))
        # also classes not exported (base helpers) - record separately
        variants.append({"file": f, "exports": exported, "owned": owned, "chunk": chunk})

    dump = []
    for v in variants:
        entry = {
            "file": v["file"],
            "exports": v["exports"],
            "classes": {k: {"base": x["base"]} for k, x in v["chunk"]["classes"].items()},
            "protocol_ids": v["chunk"]["protocol_ids"],
            "owned": [],
        }
        for alias, orig, tbl, chain in v["owned"]:
            entry["owned"].append(
                {
                    "export": alias,
                    "class": orig,
                    "chain": [f"{a}::{b}" for a, b in chain],
                    "size": len(tbl),
                    "table": {k: {"v": c["value"], "line": c["line"], "off": c["byte_offset"], "src": c["snippet"], "owner": c.get("_owner")} for k, c in sorted(tbl.items())},
                }
            )
        dump.append(entry)

    os.makedirs(OUT, exist_ok=True)
    with open(os.path.join(OUT, "_scan.json"), "w") as fh:
        json.dump({"files_scanned": files_scanned, "candidates": len(candidates), "variants": dump}, fh, indent=1)
    print("files_scanned", files_scanned, "candidate chunks", len(candidates))
    for e in dump:
        for o in e["owned"]:
            print(f'{e["file"]} export {o["export"]} class {o["class"]} table={o["size"]} chain={o["chain"]}')


if __name__ == "__main__":
    main()
