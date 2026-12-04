#!/usr/bin/env python3
# -*- coding: utf-8 -*-
#
# tools/ui-parity.py — paridade de telas: app do fornecedor × nosso GUI.
#
# REGRA DE CLASSIFICAÇÃO (uma linha por rota; agregar contagem esconde ausência):
#   COBERTA = a tela existe E é provada por símbolo no código nosso. Cada rota
#             declara uma lista de sondas — `Tab::Light` no enum/NAV, `fn
#             show_light`, `EFFECTS`, `trait RemapIo`, … — e TODAS têm de
#             resolver, no fonte, para arquivo:linha. Sem as sondas a rota não é
#             coberta, mesmo que alguém diga que é.
#   PARCIAL = a função do fornecedor só existe como SUB-ABA ou PAINEL dentro de
#             outra tela. As sondas do painel também têm de resolver; o campo
#             "onde" nomeia a tela-mãe e a sub-aba/painel.
#   AUSENTE = nenhuma sonda resolve: não existe tela própria, sub-aba nem painel.
#   FORA    = decisão registrada de não implementar: nuvem/comunidade, conta do
#             fornecedor, recuperação/bootloader e a via de OTA/instalador do
#             IOT que depende dela. Motivo é obrigatório e vai na tabela.
#
# O QUE O SCRIPT VERIFICA (qualquer falha => exit 1, e nenhuma tabela é impressa):
#   - toda rota de route_list tem veredito, e todo veredito aponta rota existente;
#   - COBERTA/PARCIAL só podem citar variante do enum Tab presente no NAV;
#   - COBERTA exige sondas e pelo menos uma sonda de FUNÇÃO de tela (`fn ...`);
#   - AUSENTE não pode ter sonda que resolva (símbolo que existe é tela que existe);
#   - a rota declarada FORA não pode ter símbolo com o nome da função (drift);
#   - PARCIAL só pode citar sub-aba/painel que o parse achou no código;
#   - as contagens têm de fechar com o route_list.
#
# As sondas são a única coisa digitada à mão neste arquivo: o resto (enum, NAV,
# sub-abas de EditorTab/CustomSub, Field do mouse) é lido por parse do fonte.

from __future__ import annotations

import json
import re
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VENDOR = ROOT / "re" / "analysis" / "inventory" / "ui.json"
GUI = ROOT / "crates" / "epomaker-gui" / "src"
APP_RS = GUI / "app.rs"
KEYBOARD_RS = GUI / "keyboard.rs"
MOUSE_RS = GUI / "mouse.rs"
MOUSE_PAGE_RS = GUI / "mouse_page.rs"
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


# --------------------------------------------------- detecção de símbolo nosso
#
# Uma sonda é (arquivo, regex, rótulo). Resolve só em código vivo: linha de
# comentário não conta, e arquivo ausente resolve para nada. O retorno é
# "caminho:linha" relativo ao repo, que é o que a tabela e o JSON publicam.

_FILE_CACHE: dict[str, list[str]] = {}


def _lines(file_name: str) -> list[str]:
    if file_name not in _FILE_CACHE:
        path = GUI / file_name
        _FILE_CACHE[file_name] = (
            path.read_text(encoding="utf-8").splitlines() if path.exists() else []
        )
    return _FILE_CACHE[file_name]


def find_symbol(probe: tuple[str, str, str]) -> str | None:
    file_name, pattern, _label = probe
    rx = re.compile(pattern)
    for number, text in enumerate(_lines(file_name), 1):
        if text.lstrip().startswith("//"):
            continue
        if rx.search(text):
            return "crates/epomaker-gui/src/%s:%d" % (file_name, number)
    return None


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
# O único juízo humano aqui é o mapa de SONDA: qual símbolo prova cada rota.
# O status não é digitado — é derivado da resolução das sondas, então tirar a
# tela do código rebaixa a rota sozinho, e pôr a tela de volta a promove.

ROUTE_MAP: dict[str, dict] = {
    "键盘设置": {
        "kind": "screen",
        "tab": "Keymap",
        "probe": [
            ("app.rs", r"\bTab::Keymap\b", "Tab::Keymap"),
            ("keyboard.rs", r"\bfn keymap_page\b", "fn keymap_page"),
        ],
        "note": "grade de teclas, editor de slot, escrita de camada",
    },
    "Fn层设置": {
        "kind": "screen",
        "tab": "Fn",
        "probe": [
            ("app.rs", r"\bTab::Fn\b", "Tab::Fn"),
            ("fn_page.rs", r"\bfn fn_tab\b", "fn fn_tab"),
        ],
        "note": "camada Fn própria (leitura, edição, escrita)",
    },
    "键方案库": {
        "kind": "screen",
        "tab": "Macro",
        "probe": [
            ("app.rs", r"\bTab::Macro\b", "Tab::Macro"),
            ("macro_page.rs", r"\bfn macro_tab\b", "fn macro_tab"),
        ],
        "note": "aba Macro é a biblioteca por slot; 'layouts prontos' vive em Teclado > Esquema de Teclas, ainda declarativo",
    },
    "屏幕设置": {
        "kind": "screen",
        "tab": "Screen",
        "probe": [
            ("app.rs", r"\bTab::Screen\b", "Tab::Screen"),
            ("screen_page.rs", r"\bfn screen_tab\b", "fn screen_tab"),
        ],
        "note": "imagem, animação, brilho e comandos simples do painel",
    },
    "灯光设置": {
        "kind": "screen",
        "tab": "Light",
        "probe": [
            ("app.rs", r"\bTab::Light\b", "Tab::Light"),
            ("light_page.rs", r"\bfn show_light\b", "fn show_light"),
            ("light_page.rs", r"\bpub const EFFECTS\b", "EFFECTS"),
            ("light_page.rs", r"\bfn prepare\b", "LightPlan::prepare"),
        ],
        "note": "efeito, velocidade, brilho, cor, presets e cor por tecla num SET_LEDPARAM 0x07; 26 modos, confirmação e dry-run",
    },
    "灯光协同": {
        "kind": "screen",
        "tab": "LightSync",
        "probe": [
            ("app.rs", r"\bTab::LightSync\b", "Tab::LightSync"),
            ("app.rs", r"\bfn light_sync\b|\bfn show_light_sync\b", "fn light_sync"),
        ],
        "note": "sincronia de luz entre dispositivos não existe em lugar nenhum",
    },
    "本地配置": {
        "kind": "screen",
        "tab": "LocalSettings",
        "probe": [
            ("app.rs", r"\bTab::LocalSettings\b", "Tab::LocalSettings"),
            ("localsettings_page.rs", r"\bfn localsettings_tab\b", "fn localsettings_tab"),
        ],
        "note": "arquivos de configuração locais, sem nuvem",
    },
    "社区分享": {
        "kind": "out_of_scope",
        "reason": "nuvem/comunidade: sem servidor, sem upload nem download de perfis (decisão registrada na tela Sobre)",
        "watch": ("app.rs", r"\bfn community\b|\bfn share_page\b", "fn community|fn share_page"),
    },
    "个人中心": {
        "kind": "out_of_scope",
        "reason": "conta do fornecedor: sem login, sem sessão remota (decisão registrada na tela Sobre)",
        "watch": ("app.rs", r"\bfn account_page\b|\bfn user_center\b", "fn account_page|fn user_center"),
    },
    "更多": {
        "kind": "out_of_scope",
        "reason": "atualização de firmware/driver e instalador do IOT pela via de OTA/bootloader, declarada fora de escopo na tela Sobre",
        "watch": ("app.rs", r"\bfn ota_page\b|\bfn firmware_page\b", "fn ota_page|fn firmware_page"),
    },
    "改键设置": {
        "kind": "screen",
        "tab": "Remap",
        "probe": [
            ("app.rs", r"\bTab::Remap\b", "Tab::Remap"),
            ("remap_page.rs", r"\bfn remap_tab\b", "fn remap_tab"),
            ("remap_page.rs", r"\bfn set_frame\b", "fn set_frame"),
            ("remap_page.rs", r"\btrait RemapIo\b", "trait RemapIo"),
        ],
        "note": "16 botões do mouse, seletor de função e frame SET_BUTTON com leitura, escrita e comparação",
    },
    "指针设置": {
        "kind": "panel",
        "tab": "Mouse",
        "panel": ["Dpi", "Polling", "MotionSync"],
        "where": "Mouse · painel do sensor (DPI, polling, motion sync)",
        "probe": [
            ("app.rs", r"\bTab::Mouse\b", "Tab::Mouse"),
            ("mouse_page.rs", r"\bfn mouse_tab\b", "fn mouse_tab"),
        ],
        "note": "mesma tela do mouse, sem aba própria",
    },
    "行程设置": {
        "kind": "panel",
        "tab": "Keymap",
        "sub": "Chaves Magnéticas",
        "where": "Teclado > Chaves Magnéticas (travel, lift, RT, zona morta)",
        "probe": [
            ("app.rs", r"\bTab::Keymap\b", "Tab::Keymap"),
            ("magnetic_page.rs", r"\bfn magnetic_editor\b", "fn magnetic_editor"),
        ],
        "note": "o ajuste por tecla existe, mas só dentro da sub-aba",
    },
    "行程校准": {
        "kind": "screen",
        "tab": "Calibration",
        "probe": [
            ("app.rs", r"\bTab::Calibration\b", "Tab::Calibration"),
            ("calibration_page.rs", r"\bfn calibration_tab\b", "fn calibration_tab"),
            ("calibration_page.rs", r"\bfn build_plan\b", "fn build_plan"),
            ("calibration_page.rs", r"\bfn key_travels\b", "fn key_travels"),
            ("calibration_page.rs", r"\bfn out_of_range\b", "fn out_of_range"),
        ],
        "note": "tabela de travel/lift/RT por tecla e varredura 0x1C/0x1E com confirmação; a do fornecedor é a variante do mouse L/R, mesma varredura",
    },
    "性能设置": {
        "kind": "panel",
        "tab": "Mouse",
        "panel": ["LiftOff", "Debounce", "Ripple", "LineCorrection"],
        "where": "Mouse · painel de desempenho (lift-off, debounce, ripple, correção de linha)",
        "probe": [
            ("app.rs", r"\bTab::Mouse\b", "Tab::Mouse"),
            ("mouse_page.rs", r"\bfn mouse_tab\b", "fn mouse_tab"),
        ],
        "note": "mesma tela do mouse, sem aba própria",
    },
    "欢迎页": {
        "kind": "out_of_scope",
        "reason": "onboarding/instalação do IOT: conteúdo web de primeira execução, nenhuma escrita na placa",
        "watch": ("app.rs", r"\bfn welcome_page\b|\bfn onboarding\b", "fn welcome_page|fn onboarding"),
    },
    "救援模式": {
        "kind": "out_of_scope",
        "reason": "recuperação/bootloader: risco de brick, declarada fora de escopo na tela Sobre",
        "watch": ("app.rs", r"\bfn recovery_page\b|\bfn rescue_mode\b", "fn recovery_page|fn rescue_mode"),
    },
    "#/keyboard-testing": {
        "kind": "screen",
        "tab": "KeyTest",
        "probe": [
            ("app.rs", r"\bTab::KeyTest\b", "Tab::KeyTest"),
            ("keytest_page.rs", r"\bfn ui\b", "fn ui (keytest_page)"),
        ],
        "note": "teste de teclado pela rota hash do fornecedor",
    },
    "#/mouse-testing": {
        "kind": "screen",
        "tab": "MouseTest",
        "probe": [
            ("app.rs", r"\bTab::MouseTest\b", "Tab::MouseTest"),
            ("mousetest_page.rs", r"\bfn ui\b", "fn ui (mousetest_page)"),
        ],
        "note": "teste de mouse pela rota hash do fornecedor",
    },
}


def resolve(spec: dict) -> tuple[str, list[str], list[str]]:
    """(status, evidências resolvidas, sondas que faltaram) — status derivado."""
    if spec["kind"] == "out_of_scope":
        return "out_of_scope", [], []
    evidence: list[str] = []
    gaps: list[str] = []
    for probe in spec.get("probe") or []:
        hit = find_symbol(probe)
        if hit:
            evidence.append("%s (%s)" % (hit, probe[2]))
        else:
            gaps.append("%s em %s" % (probe[2], probe[0]))
    ok = bool(spec.get("probe")) and not gaps
    if spec["kind"] == "screen":
        return ("covered" if ok else "missing"), evidence, gaps
    return ("partial" if ok else "missing"), evidence, gaps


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
        kind = spec.get("kind")
        if kind not in ("screen", "panel", "out_of_scope"):
            errs.append(f"{name}: kind inválido {kind!r}")
            continue
        status, evidence, gaps = resolve(spec)

        if status in ("covered", "partial"):
            tab = spec.get("tab")
            if tab not in tab_set:
                errs.append(f"{name}: {status} cita Tab::{tab} que não existe no enum")
            elif tab not in ours["nav"]:
                errs.append(f"{name}: {status} cita Tab::{tab} que não está no NAV")
        if kind == "screen" and status == "missing":
            if evidence:
                errs.append(f"{name}: ausente mas sonda resolveu ({evidence})")
        if status == "covered":
            probes = spec.get("probe") or []
            if not probes:
                errs.append(f"{name}: coberta sem sonda (não prova a tela)")
            elif not any(p[2].startswith("fn ") for p in probes):
                errs.append(f"{name}: coberta sem sonda de função de tela (`fn ...`)")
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
        if kind == "out_of_scope":
            watch = spec.get("watch")
            if watch and find_symbol(watch):
                errs.append(
                    f"{name}: declarada fora de escopo mas {watch[2]} existe no código "
                    f"({find_symbol(watch)}) — reclassifique antes de publicar"
                )

    total = len(ROUTE_MAP)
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
        status, evidence, gaps = resolve(spec)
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
                "evidence": evidence,
                "gaps": gaps,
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


def evidence_block(rows: list[dict]) -> str:
    lines = []
    for r in rows:
        if r["status"] in ("covered", "partial") and r["evidence"]:
            lines.append(f"  {r['route']}: " + " · ".join(r["evidence"]))
        elif r["status"] != "out_of_scope":
            lines.append(
                f"  {r['route']}: sem símbolo — " + (", ".join(r["gaps"]) or "nenhuma sonda declarada")
            )
    return "\n".join(lines)


def markdown(data: dict, ours: dict) -> str:
    c = data
    out = [
        "# Paridade de telas — fornecedor × epomaker-gui",
        "",
        (
            f"**{c['vendor_routes']} rotas do fornecedor · {c['covered']} cobertas · "
            f"{c['partial']} {'parcial' if c['partial'] == 1 else 'parciais'} · "
            f"{c['missing']} {'ausente' if c['missing'] == 1 else 'ausentes'} · "
            f"{c['out_of_scope']} fora de escopo**"
        ),
        "",
        "Regra: **coberta** = tela própria provada por símbolo no código nosso (toda sonda da rota "
        "resolve para arquivo:linha, e ao menos uma é a `fn` que desenha a tela, com a variante do "
        "`enum Tab` presente no `NAV`); **parcial** = só existe como sub-aba ou painel de outra tela; "
        "**ausente** = nenhuma sonda resolve; **fora de escopo** = decisão registrada "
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

    out += ["", "## Sondas (o que prova cada rota)", ""]
    for r in c["rows"]:
        if r["status"] in ("covered", "partial") and r["evidence"]:
            out.append(f"- **{r['route']}** ({STATUS_PT[r['status']]}): " + "; ".join(r["evidence"]))
        elif r["status"] != "out_of_scope":
            out.append(f"- **{r['route']}** ({STATUS_PT[r['status']]}): sem símbolo — " + (", ".join(r["gaps"]) or "nenhuma sonda"))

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

    lead = (
        f"Falta **{c['missing']} tela** de fato"
        if c["missing"] == 1
        else f"Faltam **{c['missing']} telas** de fato"
    )
    out += [
        "",
        "## Veredito",
        "",
        (
            lead
            + " — "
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
    print("sondas por rota (arquivo:linha = símbolo encontrado):")
    print(evidence_block(data["rows"]))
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
