#!/usr/bin/env python3
# -*- coding: utf-8 -*-
#
# tools/ui-parity.py — paridade de telas: app do fornecedor × nosso GUI.
#
# REGRA DE CLASSIFICAÇÃO (uma linha por rota; agregar contagem esconde ausência):
#   COBERTA = existe TELA PRÓPRIA equivalente: variante do enum Tab
#             (crates/epomaker-gui/src/app.rs) que também está no NAV. Mede-se a
#             existência da tela, não a fidelidade de cada controle dela.
#   PARCIAL = a função do fornecedor só existe como SUB-ABA ou PAINEL dentro de
#             outra tela. O campo "onde" nomeia a tela-mãe e a sub-aba/painel.
#   AUSENTE = não existe em lugar nenhum do GUI, nem como sub-aba.
#   FORA    = decisão registrada de não implementar: nuvem/comunidade, conta do
#             fornecedor, recuperação/bootloader e a via de OTA/instalador do
#             IOT que depende dela. Motivo é obrigatório e vai na tabela.
#
# O QUE O SCRIPT VERIFICA (qualquer falha => exit 1, e nenhuma tabela é impressa):
#   - toda rota de route_list tem veredito, e todo veredito aponta rota existente;
#   - COBERTA/PARCIAL só podem citar variante do enum Tab presente no NAV;
#   - PARCIAL só pode citar sub-aba/painel que o parse achou no código;
#   - FORA exige motivo, e as contagens têm de fechar com o route_list.
#
# As sub-abas não são digitadas à mão: vêm de EditorTab e CustomSub
# (keyboard.rs) e dos Field do mouse (mouse.rs), todos lidos por parse do fonte.

from __future__ import annotations

import json
import re
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VENDOR = ROOT / "re" / "analysis" / "inventory" / "ui.json"
APP_RS = ROOT / "crates" / "epomaker-gui" / "src" / "app.rs"
KEYBOARD_RS = ROOT / "crates" / "epomaker-gui" / "src" / "keyboard.rs"
MOUSE_RS = ROOT / "crates" / "epomaker-gui" / "src" / "mouse.rs"
MOUSE_PAGE_RS = ROOT / "crates" / "epomaker-gui" / "src" / "mouse_page.rs"
OUT_JSON = ROOT / "re" / "analysis" / "inventory" / "ui-parity.json"
OUT_MD = ROOT / "re" / "analysis" / "inventory" / "ui-parity.md"

STATUS_ORDER = ["covered", "partial", "missing", "out_of_scope"]
STATUS_PT = {
    "covered": "COBERTA",
    "partial": "PARCIAL",
    "missing": "AUSENTE",
    "out_of_scope": "FORA DE ESCOPO",
}


# ---------------------------------------------------------------- parse: rust

def enum_variants(src: str, name: str) -> list[str]:
    m = re.search(r"enum %s \{(.*?)\n\}" % re.escape(name), src, re.S)
    if not m:
        raise SystemExit(f"parse: enum {name} não encontrado")
    out = [
        line.strip().rstrip(",")
        for line in m.group(1).splitlines()
        if re.fullmatch(r"\s*[A-Z][A-Za-z0-9]*,\s*", line)
    ]
    if not out:
        raise SystemExit(f"parse: enum {name} sem variantes")
    return out


def const_array(src: str, const_name: str, ty: str) -> list[str]:
    pat = r"const %s: \[%s; (\d+)\] = \[(.*?)\];" % (
        re.escape(const_name),
        re.escape(ty),
    )
    m = re.search(pat, src, re.S)
    if not m:
        raise SystemExit(f"parse: {const_name}: [{ty}; N] não encontrado")
    declared = int(m.group(1))
    items = re.findall(r"%s::(\w+)" % re.escape(ty), m.group(2))
    if len(items) != declared:
        raise SystemExit(
            f"parse: {const_name} declara {declared} itens mas lista {len(items)}"
        )
    return items


def labels(src: str, enum_name: str) -> dict[str, str]:
    m = re.search(r"impl %s \{(.*?)\n\}" % re.escape(enum_name), src, re.S)
    if not m:
        raise SystemExit(f"parse: impl {enum_name} não encontrado")
    return {
        var: text
        for var, text in re.findall(
            r"%s::(\w+) => \"([^\"]*)\"" % re.escape(enum_name), m.group(1)
        )
    }


def stdin_blocks(src: str) -> dict[str, str]:
    """Corpo aproximado de cada função: do 'fn nome' até o próximo 'fn'."""
    marks = list(re.finditer(r"\n\s{0,8}(?:pub\(crate\) )?fn (\w+)", src))
    out: dict[str, str] = {}
    for i, m in enumerate(marks):
        end = marks[i + 1].start() if i + 1 < len(marks) else len(src)
        out[m.group(1)] = src[m.end():end]
    return out


def honest_titles(src: str) -> dict[str, str]:
    """Funções que renderizam a página declarativa ('não existe') e seu título."""
    out: dict[str, str] = {}
    for fn, body in stdin_blocks(src).items():
        if "honest_page(" not in body:
            continue
        m = re.search(r"honest_page\(\s*ui,\s*\"([^\"]+)\"", body, re.S)
        if m:
            out[fn] = m.group(1)
    return out


# ------------------------------------------------------------------ dados nossos

def load_ours() -> dict:
    app = APP_RS.read_text(encoding="utf-8")
    kbd = KEYBOARD_RS.read_text(encoding="utf-8")
    mouse = MOUSE_RS.read_text(encoding="utf-8")
    mouse_page = MOUSE_PAGE_RS.read_text(encoding="utf-8")

    tabs = enum_variants(app, "Tab")
    nav = const_array(app, "NAV", "Tab")
    tab_labels = labels(app, "Tab")

    editor_tabs = enum_variants(kbd, "EditorTab")
    editor_all = const_array(kbd, "ALL", "EditorTab")
    editor_labels = labels(kbd, "EditorTab")

    subs = enum_variants(kbd, "CustomSub")
    subs_all = const_array(kbd, "ALL", "CustomSub")
    sub_labels = labels(kbd, "CustomSub")

    # sub-aba -> função que a desenha (match no dispatch do keyboard.rs)
    dispatch = dict(re.findall(r"CustomSub::(\w+) => self\.(\w+)\(ui\)", kbd))
    honest = honest_titles(kbd)

    mouse_fields = enum_variants(mouse, "Field")
    mouse_all = const_array(mouse, "ALL", "Field")
    mouse_tab_body = stdin_blocks(mouse_page).get("mouse_tab", "")

    return {
        "tabs": tabs,
        "nav": nav,
        "tab_labels": tab_labels,
        "editor_tabs": editor_tabs,
        "editor_all": editor_all,
        "editor_labels": editor_labels,
        "subs": subs,
        "subs_all": subs_all,
        "sub_labels": sub_labels,
        "sub_stub": {
            sub_labels[s]: honest.get(dispatch.get(s, ""), "")
            for s in subs_all
            if honest.get(dispatch.get(s, ""), "")
        },
        "mouse_fields": mouse_fields,
        "mouse_all": mouse_all,
        "mouse_rendered": {
            f for f in mouse_fields if re.search(r"Field::%s\b" % f, mouse_tab_body)
        },
    }


# --------------------------------------------------------- veredito por rota
#
# Só existe UM lugar com juízo humano: este mapa. O que ele afirma é conferido
# contra o parse acima antes de qualquer linha ser impressa.

ROUTE_MAP: dict[str, dict] = {
    "键盘设置": {
        "status": "covered",
        "tab": "Keymap",
        "note": "grade de teclas, editor de slot, escrita de camada",
    },
    "Fn层设置": {
        "status": "covered",
        "tab": "Fn",
        "note": "camada Fn própria (leitura, edição, escrita)",
    },
    "键方案库": {
        "status": "covered",
        "tab": "Macro",
        "note": "aba Macro é a biblioteca por slot; 'layouts prontos' vive em Teclado > Esquema de Teclas, ainda declarativo",
    },
    "屏幕设置": {
        "status": "covered",
        "tab": "Screen",
        "note": "imagem, animação, brilho e comandos simples do painel",
    },
    "灯光设置": {
        "status": "missing",
        "note": "nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação",
    },
    "灯光协同": {
        "status": "missing",
        "note": "sincronia de luz entre dispositivos não existe em lugar nenhum",
    },
    "本地配置": {
        "status": "covered",
        "tab": "LocalSettings",
        "note": "arquivos de configuração locais, sem nuvem",
    },
    "社区分享": {
        "status": "out_of_scope",
        "reason": "nuvem/comunidade: sem servidor, sem upload nem download de perfis (decisão registrada na tela Sobre)",
    },
    "个人中心": {
        "status": "out_of_scope",
        "reason": "conta do fornecedor: sem login, sem sessão remota (decisão registrada na tela Sobre)",
    },
    "更多": {
        "status": "out_of_scope",
        "reason": "atualização de firmware/driver e instalador do IOT pela via de OTA/bootloader, declarada fora de escopo na tela Sobre",
    },
    "改键设置": {
        "status": "missing",
        "note": "a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse",
    },
    "指针设置": {
        "status": "partial",
        "tab": "Mouse",
        "panel": ["Dpi", "Polling", "MotionSync"],
        "where": "Mouse · painel do sensor (DPI, polling, motion sync)",
        "note": "mesma tela do mouse, sem aba própria",
    },
    "行程设置": {
        "status": "partial",
        "tab": "Keymap",
        "sub": "Chaves Magnéticas",
        "where": "Teclado > Chaves Magnéticas (travel, lift, RT, zona morta)",
        "note": "o ajuste por tecla existe, mas só dentro da sub-aba",
    },
    "行程校准": {
        "status": "missing",
        "note": "calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI",
    },
    "性能设置": {
        "status": "partial",
        "tab": "Mouse",
        "panel": ["LiftOff", "Debounce", "Ripple", "LineCorrection"],
        "where": "Mouse · painel de desempenho (lift-off, debounce, ripple, correção de linha)",
        "note": "mesma tela do mouse, sem aba própria",
    },
    "欢迎页": {
        "status": "out_of_scope",
        "reason": "onboarding/instalação do IOT: conteúdo web de primeira execução, nenhuma escrita na placa",
    },
    "救援模式": {
        "status": "out_of_scope",
        "reason": "recuperação/bootloader: risco de brick, declarada fora de escopo na tela Sobre",
    },
    "#/keyboard-testing": {
        "status": "covered",
        "tab": "KeyTest",
        "note": "teste de teclado pela rota hash do fornecedor",
    },
    "#/mouse-testing": {
        "status": "covered",
        "tab": "MouseTest",
        "note": "teste de mouse pela rota hash do fornecedor",
    },
}


# --------------------------------------------------------------------- checks

def check(ours: dict, routes: list[dict], vendor_routes: int) -> list[str]:
    errs: list[str] = []
    names = [r["name"] for r in routes]

    if vendor_routes != len(routes):
        errs.append(
            f"ui.json declara routes={vendor_routes} mas route_list tem {len(routes)}"
        )
    if len(set(names)) != len(names):
        dup = sorted({n for n in names if names.count(n) > 1})
        errs.append(f"route_list com nomes repetidos: {dup}")

    for name in names:
        if name not in ROUTE_MAP:
            errs.append(f"rota do fornecedor SEM classificação: {name}")
    for name in ROUTE_MAP:
        if name not in names:
            errs.append(f"classificação aponta rota que o fornecedor não tem: {name}")

    if sorted(ours["tabs"]) != sorted(ours["nav"]):
        errs.append(
            "enum Tab e NAV divergem: "
            f"fora do NAV={sorted(set(ours['tabs']) - set(ours['nav']))}, "
            f"no NAV sem enum={sorted(set(ours['nav']) - set(ours['tabs']))}"
        )
    if len(ours["nav"]) != len(set(ours["nav"])):
        errs.append("NAV com variante repetida")

    tab_set = set(ours["tabs"])
    # sub-abas do Teclado: as quatro de EditorTab e as quatro de CustomSub
    sub_set = set(ours["sub_labels"].values()) | set(ours["editor_labels"].values())

    for name, spec in ROUTE_MAP.items():
        status = spec.get("status")
        if status not in STATUS_ORDER:
            errs.append(f"{name}: status inválido {status!r}")
            continue
        if status in ("covered", "partial"):
            tab = spec.get("tab")
            if tab not in tab_set:
                errs.append(f"{name}: {status} cita Tab::{tab} que não existe no enum")
            elif tab not in ours["nav"]:
                errs.append(f"{name}: {status} cita Tab::{tab} que não está no NAV")
        if status == "partial":
            sub = spec.get("sub")
            panel = spec.get("panel") or []
            if not sub and not panel:
                errs.append(f"{name}: parcial sem sub-aba nem painel (não diz onde vive)")
            if sub and sub not in sub_set:
                errs.append(f"{name}: parcial cita sub-aba inexistente {sub!r}")
            for field in panel:
                if field not in ours["mouse_fields"]:
                    errs.append(f"{name}: painel cita Field::{field} inexistente")
                elif field not in ours["mouse_rendered"]:
                    errs.append(
                        f"{name}: Field::{field} existe no codec mas não é desenhado no mouse_tab"
                    )
        if status == "out_of_scope" and not spec.get("reason", "").strip():
            errs.append(f"{name}: fora de escopo sem motivo registrado")

    total = sum(
        1 for spec in ROUTE_MAP.values() if spec.get("status") in STATUS_ORDER
    )
    if total != len(routes):
        errs.append(f"contagens somam {total}, route_list tem {len(routes)}")
    return errs


# --------------------------------------------------------------------- saída

def dw(text: str) -> int:
    return sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in text)


def pad(text: str, width: int) -> str:
    return text + " " * max(0, width - dw(text))


def build(ours: dict, routes: list[dict]) -> dict:
    rows = []
    for route in routes:
        spec = ROUTE_MAP[route["name"]]
        status = spec["status"]
        if status == "covered":
            where = f"Tab::{spec['tab']} ({ours['tab_labels'].get(spec['tab'], '?')})"
        elif status == "partial":
            where = spec["where"]
        else:
            where = "—"
        note = spec.get("reason") if status == "out_of_scope" else spec.get("note", "")
        if status == "partial":
            stub = ours["sub_stub"].get(spec.get("sub", ""))
            if stub:
                note = f"{note}; sub-aba é página declarativa ('{stub}')" if note else note
        rows.append(
            {
                "n": route["n"],
                "route": route["name"],
                "id": route.get("id", ""),
                "status": status,
                "where": where,
                "note": note or "",
            }
        )

    counts = {s: sum(1 for r in rows if r["status"] == s) for s in STATUS_ORDER}
    return {
        "vendor_routes": len(rows),
        **counts,
        "by_status": {
            s: [{"route": r["route"], "where": r["where"], "note": r["note"]} for r in rows if r["status"] == s]
            for s in STATUS_ORDER
        },
        "rows": rows,
    }


def table(rows: list[dict]) -> str:
    head = ("#", "rota (fornecedor)", "id", "status", "onde no nosso app", "nota")
    body = [
        (
            str(r["n"]),
            r["route"],
            r["id"],
            STATUS_PT[r["status"]],
            r["where"],
            r["note"],
        )
        for r in rows
    ]
    widths = [
        max(dw(line[i]) for line in [head, *body])
        for i in range(len(head))
    ]
    lines = []
    lines.append("  ".join(pad(h, w) for h, w in zip(head, widths)).rstrip())
    lines.append("  ".join("-" * w for w in widths))
    for line in body:
        lines.append("  ".join(pad(cell, w) for cell, w in zip(line, widths)).rstrip())
    return "\n".join(lines)


def markdown(data: dict, ours: dict) -> str:
    c = data
    out = [
        "# Paridade de telas — fornecedor × epomaker-gui",
        "",
        (
            f"**{c['vendor_routes']} rotas do fornecedor · {c['covered']} cobertas · "
            f"{c['partial']} parciais · {c['missing']} ausentes · "
            f"{c['out_of_scope']} fora de escopo**"
        ),
        "",
        "Regra: **coberta** = tela própria equivalente (variante do `enum Tab`, presente no `NAV`); "
        "**parcial** = só existe como sub-aba ou painel de outra tela; "
        "**ausente** = não existe; **fora de escopo** = decisão registrada "
        "(nuvem/comunidade, conta, recuperação/bootloader e a via de OTA/IOT).",
        "",
        "| # | rota (fornecedor) | id | status | onde no nosso app | nota |",
        "|---|---|---|---|---|---|",
    ]
    for r in c["rows"]:
        cells = [
            str(r["n"]),
            r["route"],
            f"`{r['id']}`",
            f"**{STATUS_PT[r['status']]}**",
            r["where"],
            r["note"],
        ]
        out.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")

    out += [
        "",
        "## Sub-abas lidas do código",
        "",
        f"- Teclado: `EditorTab` = {', '.join(ours['editor_all'])}",
        f"- Dentro de Teclas: `CustomSub` = {', '.join(ours['subs_all'])}",
        f"- Mouse: `Field` = {', '.join(ours['mouse_all'])} (todos desenhados em `mouse_tab`)",
    ]
    if ours["sub_stub"]:
        out.append(
            "- Ainda declarativas (dizem o que falta, não escrevem): "
            + ", ".join(ours["sub_stub"])
        )

    out += [
        "",
        "## Veredito",
        "",
        (
            f"Faltam **{c['missing']} telas** de fato — "
            + ", ".join(x["route"] for x in c["by_status"]["missing"])
            + f" — e {c['partial']} das {c['vendor_routes']} só existem embutidas em outra tela."
        ),
    ]
    return "\n".join(out) + "\n"


def main() -> int:
    vendor = json.loads(VENDOR.read_text(encoding="utf-8"))
    routes = vendor.get("route_list") or []
    if not routes:
        print("erro: ui.json sem route_list", file=sys.stderr)
        return 1

    ours = load_ours()
    errs = check(ours, routes, int(vendor.get("routes", -1)))
    if errs:
        print("PARIDADE NÃO CLASSIFICADA — corrija antes de publicar:", file=sys.stderr)
        for e in errs:
            print(f"  - {e}", file=sys.stderr)
        return 1

    data = build(ours, routes)
    print(f"fornecedor: {VENDOR.relative_to(ROOT)} (route_list, {data['vendor_routes']} rotas)")
    print(f"nosso:      {APP_RS.relative_to(ROOT)} (enum Tab + NAV), keyboard.rs (sub-abas), mouse.rs (painéis)")
    print()
    print(table(data["rows"]))
    print()
    print(
        f"contagem: {data['vendor_routes']} rotas = "
        f"{data['covered']} cobertas + {data['partial']} parciais + "
        f"{data['missing']} ausentes + {data['out_of_scope']} fora de escopo"
    )
    for status in ("missing", "partial", "out_of_scope"):
        names = ", ".join(x["route"] for x in data["by_status"][status])
        if names:
            print(f"{STATUS_PT[status]}: {names}")
    print()
    print(
        f"veredito: faltam {data['missing']} telas de fato; "
        f"{data['partial']} rotas existem só dentro de outra tela."
    )

    OUT_JSON.write_text(
        json.dumps(
            {k: v for k, v in data.items() if k != "rows"},
            ensure_ascii=False,
            indent=1,
        )
        + "\n",
        encoding="utf-8",
    )
    OUT_MD.write_text(markdown(data, ours), encoding="utf-8")
    print()
    print(f"escrito: {OUT_JSON.relative_to(ROOT)}, {OUT_MD.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
