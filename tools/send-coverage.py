#!/usr/bin/env python3
"""send-coverage.py — prova (ou refuta) a exaustividade do mapa por PONTOS DE ENVIO.

Varre o bundle do app oficial (`re/vendor/app_v4/resources/app/dist/js/*.js`) atrás de
todo ponto que entrega um frame ao transporte do dispositivo e classifica o primeiro
byte de cada frame contra `docs/PROTOCOL-MAP.md`:

  named         primeiro byte é uma constante FEA_CMD_* (ou alias de classe) cujo
                (família, opcode) existe no mapa;
  literal       primeiro byte é um literal numérico que existe como opcode da família;
  indirect      primeiro byte é computado/alias e foi resolvido até um opcode do mapa;
  payload       bloco de dados que não tem opcode por desenho (chunk de firmware do
                OTA): a família tem uma linha com opcode `payload`;
  gap           o frame sai, mas o opcode não tem linha no mapa (a acrescentar);
  indeterminate não foi possível resolver o primeiro byte (o script FALHA).

Saída: resumo em texto + JSON com as listas. Exit != 0 se houver ponto não
classificado (indeterminate) ou fresta (gap); `--allow-gaps` tolera frestas e só
falha em indeterminate.

Uso:
    python3 tools/send-coverage.py                # relatório em texto
    python3 tools/send-coverage.py --json out.json
    python3 tools/send-coverage.py --md out.md
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
BUNDLE = REPO / "re/vendor/app_v4/resources/app/dist/js"
MAP_MD = REPO / "docs/PROTOCOL-MAP.md"

# ---------------------------------------------------------------------------
# Famílias: arquivo do chunk -> família do mapa. `None` = família sem mapa.
# ---------------------------------------------------------------------------
GEN2 = "royuan · gen2"
YC500 = "royuan · yc500"
CH585_MOUSE = "CH585 · mouse"
CH585_RX = "CH585 · receptor"
PAN1080 = "Pan1080 · mouse"               # pilha mousePan1080 (CommonMsPan1080)
NORDIC = "Nordic (fora do mapa)"          # boot Nordic / NRF54L
AUDIO = "áudio · A5 5A"                   # protocolo A5 5A (commonAudio)
BASE = "transporte · 24G/dongle"          # classe base: frames crus de 24G/OTA

FAMILY = {
    "1ce4de03.js": GEN2, "c04a6d60.js": GEN2, "9fc7ce46.js": GEN2,
    "b50099e8.js": GEN2, "6080d9db.js": GEN2, "edab02aa.js": GEN2,
    "b820d8bf.js": GEN2, "0371648a.js": GEN2, "058351f0.js": GEN2,
    "7e259732.js": GEN2, "8370f87c.js": GEN2, "fa4a56e0.js": GEN2,
    "7794122e.js": GEN2,
    "a44a7b2b.js": YC500, "f756a515.js": YC500, "9444a0a4.js": YC500,
    "64cb1bcf.js": YC500,
    "960b540a.js": CH585_MOUSE, "04cb6664.js": CH585_MOUSE, "45d53ea9.js": CH585_MOUSE,
    "80abe9f8.js": CH585_RX, "fb90a2fd.js": CH585_RX, "020f657e.js": CH585_RX,
    "fde61d29.js": PAN1080, "bf925499.js": PAN1080, "700c063d.js": PAN1080,
    "210f50c8.js": PAN1080,
    "82819faf.js": CH585_MOUSE, "273a9235.js": CH585_MOUSE, "576b698c.js": GEN2,
    "51139f2c.js": AUDIO,
    "index.e985458e.js": BASE,
}
# subclasses de iluminação herdadas
for _f in ("09a08c41.js", "6db26f11.js", "79373af0.js", "b51eb1ff.js",
           "c3cf40cb.js", "e03e317b.js", "f418b133.js"):
    FAMILY[_f] = GEN2
for _f in ("487e3bfe.js", "b8f1d851.js", "bc614bc6.js", "7b4dc5b5.js"):
    FAMILY[_f] = GEN2
for _f in ("922824a5.js", "a5fc7ade.js", "bc2834ab.js", "04a6ae24.js",
           "93a79be3.js"):
    FAMILY[_f] = GEN2
for _f in ("43853fdd.js", "ae1e47c4.js"):
    FAMILY[_f] = YC500

# Herança usada para resolver constantes de classe (alias -> número).
PARENT = {
    "c04a6d60.js": "1ce4de03.js", "9fc7ce46.js": "1ce4de03.js",
    "09a08c41.js": "1ce4de03.js", "6db26f11.js": "1ce4de03.js",
    "79373af0.js": "1ce4de03.js", "b51eb1ff.js": "1ce4de03.js",
    "c3cf40cb.js": "1ce4de03.js", "e03e317b.js": "1ce4de03.js",
    "f418b133.js": "1ce4de03.js", "b820d8bf.js": "1ce4de03.js",
    "0371648a.js": "1ce4de03.js", "058351f0.js": "1ce4de03.js",
    "7e259732.js": "1ce4de03.js", "8370f87c.js": "7794122e.js",
    "fa4a56e0.js": "7794122e.js", "b50099e8.js": "1ce4de03.js",
    "6080d9db.js": "b50099e8.js", "edab02aa.js": "b50099e8.js",
    "576b698c.js": "1ce4de03.js",
    "487e3bfe.js": "c04a6d60.js", "b8f1d851.js": "c04a6d60.js",
    "bc614bc6.js": "c04a6d60.js", "7b4dc5b5.js": "c04a6d60.js",
    "922824a5.js": "9fc7ce46.js", "a5fc7ade.js": "9fc7ce46.js",
    "bc2834ab.js": "9fc7ce46.js", "04a6ae24.js": "9fc7ce46.js",
    "93a79be3.js": "1ce4de03.js", "7794122e.js": "1ce4de03.js",
    "a44a7b2b.js": "f756a515.js", "9444a0a4.js": "f756a515.js",
    "43853fdd.js": "a44a7b2b.js", "ae1e47c4.js": "a44a7b2b.js",
    "64cb1bcf.js": "a44a7b2b.js",
    "82819faf.js": "960b540a.js", "04cb6664.js": "960b540a.js",
    "45d53ea9.js": "960b540a.js", "273a9235.js": "82819faf.js",
    "bf925499.js": "fde61d29.js", "700c063d.js": "fde61d29.js",
    "210f50c8.js": "fde61d29.js",
    "80abe9f8.js": "fb90a2fd.js",
}

# Overrides manuais (vazio: a resolução genérica cobre todos os 285 pontos).
OVERRIDES = {}

CALL_RE = re.compile(
    r"(?<![\w$])(sendMsg|commonMsg|___commonMsg|sendFeature|sendReport|"
    r"sendFeatureReport|sendData)\s*\("
)
# frames crus que não passam por sendMsg/commonMsg
RAW_RE = re.compile(r"__(?:sendFeature|write)\s*\(\s*new Uint8Array\(\[([^\]]*)\]\)")


# ---------------------------------------------------------------------------
# utilidades de parsing
# ---------------------------------------------------------------------------
def balanced(s: str, i: int) -> str:
    """Conteúdo de s[i] == '(' até o ')' correspondente."""
    depth, j, instr = 0, i, None
    while j < len(s):
        c = s[j]
        if instr:
            if c == "\\":
                j += 2
                continue
            if c == instr:
                instr = None
        else:
            if c in "\"'`":
                instr = c
            elif c == "(":
                depth += 1
            elif c == ")":
                depth -= 1
                if depth == 0:
                    return s[i + 1:j]
        j += 1
    return s[i + 1:i + 600]


def split_args(arg: str, maxn: int = 3) -> list[str]:
    out, depth, instr, start = [], 0, None, 0
    for k, c in enumerate(arg):
        if instr:
            if c == instr:
                instr = None
            continue
        if c in "\"'`":
            instr = c
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            out.append(arg[start:k])
            start = k + 1
            if len(out) >= maxn:
                break
    out.append(arg[start:])
    return [a.strip() for a in out]


def first_elem(arr: str) -> str | None:
    i = arr.find("[")
    if i < 0:
        return None
    depth, instr = 0, None
    for k in range(i + 1, len(arr)):
        c = arr[k]
        if instr:
            if c == instr:
                instr = None
            continue
        if c in "\"'`":
            instr = c
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            return arr[i + 1:k].strip()
    return arr[i + 1:].rstrip("]").strip()


def bracket_content(s: str, br: int) -> str | None:
    depth, instr = 0, None
    for k in range(br, len(s)):
        c = s[k]
        if instr:
            if c == instr:
                instr = None
            continue
        if c in "\"'`":
            instr = c
        elif c == "[":
            depth += 1
        elif c == "]":
            depth -= 1
            if depth == 0:
                return s[br + 1:k]
    return None


IDENT = r"[\w$.\u4e00-\u9fff]+"


def find_head(s: str, off: int, ident: str, depth: int = 0, window: int = 1200):
    """Resolve o primeiro byte do buffer `ident` usado em `off`."""
    if depth > 5 or not ident:
        return None
    ident = ident.strip()
    if ident.startswith("..."):
        ident = ident[3:]
    if not re.fullmatch(IDENT, ident or ""):
        return None
    start = max(0, off - window)
    pre = s[start:off]

    def findall(pat):
        return list(re.finditer(pat, pre))

    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*\[0\]\s*=")
    if ms:
        m = ms[-1]
        return re.split(r"[;,]", pre[m.end():], maxsplit=1)[0].strip()

    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*=\s*(?:new Uint8Array\s*\(\s*)?\[")
    if ms:
        m = ms[-1]
        br = pre.find("[", m.start())
        return first_elem("[" + bracket_content(pre, br) + "]")

    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\.setUint8\s*\(\s*0\s*,")
    if ms:
        m = ms[-1]
        br = pre.find("(", m.start())
        return split_args(balanced(pre, br))[1]

    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\.set\s*\(\s*\[")
    if ms:
        m = ms[-1]
        br = pre.find("[", m.start())
        return first_elem("[" + bracket_content(pre, br) + "]")

    # l = new Uint8Array(i.concat(r))  /  a = i.concat(r)
    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*=\s*(?:new Uint8Array\s*\(\s*)?(" + IDENT + r")\.concat\(")
    if ms:
        return find_head(s, start + ms[-1].start(), ms[-1].group(1), depth + 1, window)

    # l = new Uint8Array(a)  ->  seguir a
    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*=\s*new Uint8Array\(\s*([A-Za-z_$][\w$]*)\s*\)")
    if ms:
        return find_head(s, start + ms[-1].start(), ms[-1].group(1), depth + 1, window)

    # DataView: e = new DataView(t.buffer,...); e.setUint8(0,X)
    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*=\s*new DataView")
    if ms:
        dm_all = list(re.finditer(r"\.setUint8\s*\(\s*0\s*,\s*([^)]+)\)", pre[ms[-1].start():]))
        if dm_all:
            return dm_all[-1].group(1).strip()
    # ident é o Uint8Array e o byte 0 é escrito por um DataView sobre ele
    ms = findall(r"(?<![\w$.])(\w+)\s*=\s*new DataView\(\s*" + re.escape(ident) + r"\.buffer")
    if ms:
        dv = ms[-1].group(1)
        dm_all = list(re.finditer(r"(?<![\w$.])" + re.escape(dv) + r"\.setUint8\s*\(\s*0\s*,\s*([^)]+)\)",
                                  s[start:off]))
        if dm_all:
            return dm_all[-1].group(1).strip()

    ms = findall(r"(?<![\w$.])" + re.escape(ident) + r"\s*=\s*(" + IDENT + r")\s*(?:\.slice\([^)]*\))?\s*[,;]")
    if ms:
        return find_head(s, start + ms[-1].start(), ms[-1].group(1), depth + 1, window)
    return None


NUM_RE = re.compile(r"\d+")
FEA_RE = re.compile(r"this\.(FEA_CMD_[A-Za-z0-9_]+)")
ALIAS_RE = re.compile(r"this\.([\w\u4e00-\u9fff]+)")


def resolve_alias(fname: str, name: str, seen=None):
    seen = seen or set()
    if fname in seen:
        return None
    seen.add(fname)
    path = BUNDLE / fname
    if not path.exists():
        return None
    s = path.read_text(errors="replace")
    m = re.search(r"(?<![\w$.])" + re.escape(name) + r"\s*=\s*(\d+)\b", s)
    if m:
        return int(m.group(1))
    return resolve_alias(PARENT[fname], name, seen) if fname in PARENT else None


def parse_map():
    text = MAP_MD.read_text()
    seg = text.split("<!-- BEGIN main-table -->")[1].split("<!-- END main-table -->")[0]
    rows = []
    for line in seg.strip().split("\n"):
        line = line.strip()
        if not line.startswith("|"):
            continue
        if re.fullmatch(r"\|[\s\-:|]+\|", line):
            continue
        cells = [c.strip() for c in line.strip("|").split("|")]
        if len(cells) != 7 or cells[0] == "família":
            continue
        fam, cmd, op, direction, effect, status, ev = cells
        rows.append(dict(fam=fam, cmd=cmd.strip("`"), op=op, status=status, ev=ev))
    return rows


def opnum(text: str):
    m = re.search(r"0x([0-9A-Fa-f]{2})", str(text))
    if m:
        return int(m.group(1), 16)
    m = re.search(r"(\d+)", str(text))
    return int(m.group(1)) if m else None


# Marca da coluna de opcode para a linha que documenta um bloco de dados sem
# opcode (chunk de firmware do OTA). Ver `docs/PROTOCOL-MAP.md`, família de
# transporte.
PAYLOAD_MARK = "payload"


def map_index(rows):
    by_fam: dict[str, dict[int, list[str]]] = {}
    payload_fams: set[str] = set()
    for r in rows:
        op = opnum(r["op"])
        if op is None:
            if PAYLOAD_MARK in str(r["op"]).lower():
                payload_fams.add(r["fam"])
            continue
        by_fam.setdefault(r["fam"], {}).setdefault(op, []).append(r["cmd"])
    return by_fam, payload_fams


# ---------------------------------------------------------------------------
# varredura
# ---------------------------------------------------------------------------
def candidate_sites():
    for path in sorted(BUNDLE.glob("*.js")):
        fname = path.name
        s = path.read_text(errors="replace")
        for m in CALL_RE.finditer(s):
            if m.start() > 0 and s[m.start() - 1] in "=:":
                continue
            if re.search(r"(?:async\s+|function\s+)$", s[max(0, m.start() - 40):m.start()]):
                continue
            if fname == "index.e985458e.js" and m.group(1) == "commonMsg":
                continue  # wrappers internos de transporte
            args = split_args(balanced(s, m.end() - 1))
            a0 = args[0] if args else ""
            if fname == "index.e985458e.js":
                # no index só interessam frames com opcode literal; o resto é
                # conduíte (sendFeatureReport/sendReport/repasse para o dongle)
                inner = balanced(a0, a0.find("(")).strip() if a0.startswith("new Uint8Array") else ""
                first = first_elem(inner) if inner.startswith("[") else None
                if first is None or not NUM_RE.fullmatch(first.strip()):
                    if "SEND_DATA_FAILED" in s[m.start():m.start() + 400]:
                        yield dict(file=fname, kind="call", call=m.group(1), off=m.start(),
                                   arg=a0[:120], head="__OTA_CHUNK__", src=s)
                    continue
            yield dict(file=fname, kind="call", call=m.group(1), off=m.start(),
                       arg=a0[:120], src=s)
        for m in RAW_RE.finditer(s):
            if fname != "index.e985458e.js":
                continue
            first = first_elem("[" + m.group(1) + "]")
            if first is None:
                continue
            yield dict(file=fname, kind="raw", call="__raw", off=m.start(),
                       arg="new Uint8Array([" + m.group(1) + "])", head=first, src=s)


def classify(site, by_fam, payload_fams=()):
    fname = site["file"]
    s = site["src"]
    fam = FAMILY.get(fname, "?")
    buf = site.get("arg", "")
    head = site.get("head")

    if head is None:
        if buf.startswith("new Uint8Array"):
            inner = balanced(buf, buf.find("(")).strip()
            if inner.startswith("["):
                head = first_elem(inner)
            elif re.fullmatch(IDENT, inner):
                head = find_head(s, site["off"], inner)
                if head is None:
                    head = inner  # ident direto, resolvido abaixo
        elif re.fullmatch(IDENT, buf):
            head = find_head(s, site["off"], buf) or buf

    # overrides por nome de função envolvente (fonte curta, coluna frágil)
    for (of, tag), (expr, forced, why) in OVERRIDES.items():
        if of != fname:
            continue
        if tag == "16bit?" and re.search(r"==\s*\"16\"", head or ""):
            head, forced_op, reason = expr, None, why
            break
    else:
        forced_op, reason = None, ""

    if buf.startswith("this.___encodeData"):
        head = "__A5_5A__"
    if head == "__OTA_CHUNK__":
        if fam in payload_fams:
            return dict(site=site, fam=fam, head="firmware (64 B por chunk)", op=None, ops=[],
                        cls="payload", note=f"linha `{PAYLOAD_MARK}` na família {fam}: "
                        "primeiro byte é dado do firmware, não opcode")
        return dict(site=site, fam=fam, head="payload de firmware", op=None, ops=[], cls="gap",
                    note="bloco de firmware do upgrade sem linha `payload` na família")

    ops: list[int] = []
    kind = None
    if head:
        h = head.strip().lstrip(".").lstrip(".")
        if h.startswith("..."):
            h = h[3:]
        if h == "__A5_5A__":
            h = "165"  # 0xA5: primeiro byte do header A5 5A (control/paramCode)
        if "?" in h and ":" in h and FEA_RE.search(h):
            parts = FEA_RE.findall(h)
            ops = [resolve_alias(fname, n) for n in parts]
            kind = "indirect"
        elif "|" in h:
            parts = [p.strip() for p in h.split("|")]
            for p in parts:
                if p.startswith("this.FEA_CMD"):
                    ops.append(resolve_alias(fname, p[5:]))
                else:
                    ops.append(opnum(p))
            kind = "named" if all(p.startswith("this.FEA_CMD") for p in parts) else "indirect"
        elif NUM_RE.fullmatch(h):
            ops = [int(h)]
            kind = "literal"
        elif h.startswith("this."):
            name = h[5:]
            op = resolve_alias(fname, name)
            if op is None:
                return dict(site=site, fam=fam, head=head, op=None, cls="indeterminate",
                            note=f"alias {name} sem definição numérica")
            ops = [op]
            kind = "named" if name.startswith("FEA_CMD") else "alias"
        elif re.fullmatch(r"[\w$]+\." + IDENT, h):
            name = h.split(".", 1)[1]
            op = resolve_alias(fname, name)
            if op is None:
                return dict(site=site, fam=fam, head=head, op=None, cls="indeterminate",
                            note=f"constante estática {name} sem definição numérica")
            ops = [op]
            kind = "alias"
        elif re.fullmatch(IDENT, h):
            hh = find_head(s, site["off"], h)
            if hh and hh != h:
                return classify({**site, "arg": hh, "head": hh}, by_fam) | dict(head=f"{h}->{hh}")
            return dict(site=site, fam=fam, head=head, op=None, cls="indeterminate",
                        note=f"buffer {h} sem atribuição de byte 0")
        else:
            # expressão composta (ternário, etc.)
            fea = FEA_RE.findall(h)
            if fea:
                ops = [resolve_alias(fname, n) for n in fea]
                kind = "indirect"
            else:
                return dict(site=site, fam=fam, head=head, op=None, cls="indeterminate",
                            note="expressão de byte 0 não resolvida")
    if forced_op is not None:
        ops, kind = [forced_op], "named"

    ops = [o for o in ops if o is not None]
    if not ops:
        return dict(site=site, fam=fam, head=head, op=None, cls="indeterminate",
                    note="sem opcode")
    if fam is None:
        return dict(site=site, fam=fam, head=head, op=ops[0], ops=ops, cls="gap",
                    note="família fora do mapa (exclusão registrada em §1/§6)")
    if fam not in by_fam:
        return dict(site=site, fam=fam, head=head, op=ops[0], ops=ops, cls="gap",
                    note=f"família {fam}: nenhuma linha no mapa")

    fam_ops = by_fam.get(fam, {})
    missing = [o for o in ops if o not in fam_ops]
    if missing:
        return dict(site=site, fam=fam, head=head, op=ops[0], ops=ops, cls="gap",
                    note=f"opcode 0x{missing[0]:02x} sem linha em {fam}")
    if kind == "named":
        cls = "named"
    elif kind in ("alias", "indirect"):
        cls = "indirect"
    else:
        cls = "literal"
    return dict(site=site, fam=fam, head=head, op=ops[0], ops=ops, cls=cls, note=reason)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", help="grava o resultado completo em JSON")
    ap.add_argument("--md", help="grava a tabela em Markdown")
    ap.add_argument("--allow-gaps", action="store_true",
                    help="exit 0 mesmo com frestas (só falha em indeterminate)")
    ap.add_argument("--verbose", action="store_true",
                    help="lista cada fresta com arquivo:linha:coluna")
    args = ap.parse_args()
    verbose = args.verbose

    rows = parse_map()
    by_fam, payload_fams = map_index(rows)
    results = []
    for site in candidate_sites():
        results.append(classify(site, by_fam, payload_fams))

    # linha/coluna reais + método envolvente (para leitura humana)
    for r in results:
        s = r["site"]["src"]
        off = r["site"]["off"]
        r["file"] = r["site"]["file"]
        r["line"] = s.count("\n", 0, off) + 1
        r["col"] = off - s.rfind("\n", 0, off)
        pre = s[max(0, off - 1800):off]
        names = re.findall(
            r"([\w\u4e00-\u9fff$]+)\s*=\s*(?:async\s*)?(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*=>\s*\{", pre)
        shorts = re.findall(
            r"(?:[;}]|^)\s*(?:async\s+)?([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*\{", pre)
        kw = {"for", "if", "while", "switch", "catch", "function", "return", "do"}
        cand = names + [x for x in shorts if x not in kw]
        r["method"] = cand[-1] if cand else "?"

    counts = {k: 0 for k in ("named", "literal", "indirect", "payload", "gap", "indeterminate")}
    for r in results:
        counts[r["cls"]] += 1

    gaps = [r for r in results if r["cls"] == "gap"]
    indet = [r for r in results if r["cls"] == "indeterminate"]
    covered = len(results) - len(gaps) - len(indet)
    pct = (100.0 * covered / len(results)) if results else 0.0

    def loc(r):
        return f"{r['file']}:{r['line']}:{r['col']}"

    print(f"bundle: {BUNDLE}")
    print(f"pontos de envio: {len(results)}")
    print(f"  named {counts['named']} · literal {counts['literal']} · "
          f"indirect {counts['indirect']} · payload {counts['payload']} · "
          f"gap {counts['gap']} · indeterminate {counts['indeterminate']}")
    print(f"cobertura: {covered}/{len(results)} ({pct:.1f}%)")
    print(f"mapa: {len(rows)} linhas, {len({r['fam'] for r in rows})} famílias")
    print()
    print("FRESTAS (pontos de envio sem linha no mapa), por família:")
    order = sorted({r["fam"] for r in gaps}, key=lambda f: -sum(1 for r in gaps if r["fam"] == f))
    for fam in order:
        group = [r for r in gaps if r["fam"] == fam]
        ops = sorted({r.get("op") or 0 for r in group})
        opstr = " ".join(f"0x{o:02x}" for o in ops)
        print(f"  {fam}: {len(group)} site{'s' if len(group)!=1 else ''}, "
                  f"{len(ops)} opcode{'s' if len(ops)!=1 else ''}: {opstr}")
    if verbose:
        print()
        for r in gaps:
            print(f"  {loc(r)}  fam={r['fam']}  byte0={r['head']}  "
                  f"op=0x{(r.get('op') or 0):02x}  {r['note']}")
    if not gaps:
        print("  (nenhuma)")
    if indet:
        print()
        print("INDETERMINADOS (o script falha):")
        for r in indet:
            print(f"  {loc(r)}  fam={r['fam'] or '-'}  head={r['head']}  {r['note']}")

    payload = dict(
        send_sites=len(results),
        named=counts["named"],
        literal_matched=counts["literal"],
        indirect_resolved=counts["indirect"],
        payload=counts["payload"],
        indeterminate=counts["indeterminate"],
        gaps=counts["gap"],
        coverage_covered=covered,
        coverage_percent=round(pct, 1),
        gap_list=[dict(loc=loc(r), fam=r["fam"], byte0=r["head"], op=r.get("op"),
                       method=r.get("method", "?"), note=r["note"]) for r in gaps],
        indeterminate_list=[dict(loc=loc(r), fam=r["fam"], head=r["head"], note=r["note"])
                            for r in indet],
        sites=[dict(loc=loc(r), fam=r["fam"], call=r["site"]["call"], byte0=r["head"],
                    op=r.get("op"), cls=r["cls"], method=r.get("method", "?"),
                    note=r["note"]) for r in results],
        map_rows=len(rows),
    )
    if args.json:
        Path(args.json).write_text(json.dumps(payload, ensure_ascii=False, indent=1))
        print(f"\njson: {args.json}")
    if args.md:
        lines = ["| local | família | byte 0 | classe |", "|---|---|---|---|"]
        for r in results:
            lines.append(f"| `{loc(r)}` | {r['fam'] or '—'} | `{r['head']}` | {r['cls']} |")
        Path(args.md).write_text("\n".join(lines) + "\n")
        print(f"md: {args.md}")

    if indet or (gaps and not args.allow_gaps):
        print("\nFALHA: cobertura incompleta")
        return 1
    print("\nOK: todo ponto de envio classificado")
    return 0


if __name__ == "__main__":
    sys.exit(main())
