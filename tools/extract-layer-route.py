#!/usr/bin/env python3
"""Extract the route layer (the 19 vendor screens) into
`re/analysis/coverage/route.jsonl`.

Reads the meter `re/analysis/inventory/ui-parity.json` (produced by
`tools/ui-parity.py`): one entry per vendor route, already classified as
covered/partial/missing/out_of_scope with the `where`/`note` that justifies it.
This extractor only turns that into schema rows: stable id, source (the chunk
declaring the vendor page), `ours` pointing at the real symbol that draws the
route, and a reason.

`ours` is resolved against the GUI crate: covered routes point at `Tab::<X>` in
`app.rs`; the three partial routes point at the `EditorTab`/`Field` variant that
holds the feature inside another screen. Missing routes have `ours = null`.

Uso:
    python3 tools/extract-layer-route.py            # reescreve o JSONL
    python3 tools/extract-layer-route.py --check    # compara, não grava
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PARITY = ROOT / "re/analysis/inventory/ui-parity.json"
UI = ROOT / "re/analysis/inventory/ui.json"
OUT = ROOT / "re/analysis/coverage/route.jsonl"
APP_RS = ROOT / "crates/epomaker-gui/src/app.rs"
KEYBOARD_RS = ROOT / "crates/epomaker-gui/src/keyboard.rs"
MOUSE_RS = ROOT / "crates/epomaker-gui/src/mouse.rs"
GUI = ROOT / "crates/epomaker-gui/src"
BUNDLE_REL = "re/vendor/app_v4/resources/app/dist/js"

SLUG = {
    "键盘设置": "keymap",
    "Fn层设置": "fn-layer",
    "键方案库": "macro-library",
    "屏幕设置": "screen",
    "灯光设置": "lighting",
    "灯光协同": "light-sync",
    "本地配置": "local-config",
    "社区分享": "community-share",
    "个人中心": "account",
    "更多": "more",
    "改键设置": "mouse-remap",
    "指针设置": "pointer",
    "行程设置": "travel",
    "行程校准": "travel-calibration",
    "性能设置": "performance",
    "欢迎页": "welcome",
    "救援模式": "recovery",
    "#/keyboard-testing": "keyboard-testing",
    "#/mouse-testing": "mouse-testing",
}

# Rotas parciais: o medidor diz "dentro de outra tela" mas não dá o símbolo;
# aqui fica o símbolo único que hospeda o recurso. Conferido linha a linha.
PARTIAL_SYMBOL = {
    "指针设置": (MOUSE_RS, "Field::Dpi"),
    "行程设置": (KEYBOARD_RS, "EditorTab::Magnetic"),
    "性能设置": (MOUSE_RS, "Field::LiftOff"),
}

# Decisão por rota que o medidor do fornecedor não consegue expressar. A
# sincronia de luz (灯光协同) precisa de DOIS aparelhos no mesmo PC: não é código
# que falte, é hardware que não existe na bancada — fica OUT_OF_SCOPE com a razão,
# não MISSING fingindo ser trabalho pendente.
ROUTE_DECISIONS = {
    "灯光协同": (
        "OUT_OF_SCOPE",
        None,
        "sincronia de luz entre dois dispositivos exige um segundo teclado/mouse no mesmo "
        "PC — impossível de implementar ou testar com um aparelho só; decisão registrada "
        "(o cartão do Sobre declara a ausência), não é lacuna de código",
    ),
}

STATUS = {
    "covered": "COVERED",
    "partial": "PARTIAL",
    "missing": "MISSING",
    "out_of_scope": "OUT_OF_SCOPE",
}

# Rotas que o medidor ainda marca "parcial" porque não há aba separada, mas que
# o código resolveu: o alvo por símbolo mora em outro arquivo da GUI. A rota
# existe e nomeia o cartão real, então vira COVERED com a âncora viva.
ROUTE_CLOSED = {
    "指针设置": (
        ("mouse_guide.rs", "RouteTarget"),
        "a rota do fornecedor abre a MESMA tela do mouse: route_target resolve "
        "'pointer'/指针设置 para Tab::Mouse + MouseCard::Pointer e a tela nomeia o cartão "
        "real (DPI, polling, motion sync, LOD, debounce, roda e correção) — não existe aba "
        "separada, por desenho",
    ),
    "性能设置": (
        ("mouse_guide.rs", "MouseCard::Performance"),
        "route_target resolve 'performance'/性能设置 para Tab::Mouse + MouseCard::Performance, "
        "que abre o Painel de desempenho (resposta da tecla, ângulo, tiro contínuo, roda, kill "
        "mode e perfil onboard) na mesma tela; a rota não pede aba própria",
    ),
    "行程设置": (
        ("keyboard.rs", "EditorTab::Travel"),
        "a rota 行程设置 abre a aba 行程 (EditorTab::Travel) do editor de teclas, com o motor "
        "de campos já provado e o rótulo do que falta; o teste ao vivo do percurso é "
        "mag_live::TravelLive — a rota existe dentro da tela de teclado, como no fornecedor",
    ),
}


def symbol_line(path: Path, symbol: str) -> tuple[str | None, str | None]:
    """Resolve o símbolo para `arquivo:linha` lendo o arquivo agora."""
    needle = symbol.split("::")[-1]
    pattern = re.compile(rf"\b{re.escape(needle)}\b")
    hits = [
        number
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if pattern.search(line)
    ]
    if not hits:
        return None, f"símbolo sumiu: {symbol} não existe mais em {path.name}"
    note = None
    if len(hits) > 1:
        note = (
            f"agulha ambígua: {symbol} aparece {len(hits)} vezes em {path.name}; "
            f"usei a primeira (linha {hits[0]})"
        )
    return f"{path.relative_to(ROOT)}:{hits[0]}", note


def bundle_source(component_file: str) -> str:
    return f"{BUNDLE_REL}/{component_file.strip().lstrip('/')}"


def build() -> list[dict]:
    parity = json.loads(PARITY.read_text(encoding="utf-8"))
    ui = json.loads(UI.read_text(encoding="utf-8"))
    by_name = {route["name"]: route for route in ui["route_list"]}
    entries: list[tuple[str, dict, str]] = []
    for status_key in ("covered", "partial", "missing", "out_of_scope"):
        for entry in parity["by_status"][status_key]:
            entries.append((entry["route"], entry, STATUS[status_key]))

    rows: list[dict] = []
    for name, entry, status in entries:
        source_row = by_name.get(name)
        if source_row is None:
            raise SystemExit(f"rota classificada que o fornecedor não tem: {name!r}")
        slug = SLUG.get(name) or "r%s-%s" % (
            source_row["n"],
            hashlib.sha1(name.encode("utf-8")).hexdigest()[:8],
        )
        ours = None
        reason = entry.get("note")
        if status == "COVERED":
            match = re.search(r"Tab::(\w+)", entry.get("where", ""))
            if not match:
                raise SystemExit(f"rota coberta sem Tab:: no destino: {name!r}")
            ours, note = symbol_line(APP_RS, f"Tab::{match.group(1)}")
            if ours is None:
                status, reason = "MISSING", note
            elif note:
                reason = f"{reason}; {note}" if reason else note
        elif status == "PARTIAL":
            path, symbol = PARTIAL_SYMBOL[name]
            ours, note = symbol_line(path, symbol)
            if ours is None:
                status, reason = "MISSING", note
            elif note:
                reason = f"{reason}; {note}" if reason else note

        if name in ROUTE_DECISIONS:
            status, decision_ours, reason = ROUTE_DECISIONS[name]
            ours = decision_ours

        if name in ROUTE_CLOSED:
            file_name, symbol = ROUTE_CLOSED[name][0]
            closed_reason = ROUTE_CLOSED[name][1]
            ours, note = symbol_line(GUI / file_name, symbol)
            if ours is None:
                status, reason = "MISSING", note
            else:
                status, reason = "COVERED", closed_reason
                if note:
                    reason = f"{reason}; {note}"

        rows.append(
            {
                "id": f"route.{slug}",
                "layer": "route",
                "name": name,
                "source": bundle_source(source_row["component_file"]),
                "ours": ours,
                "status": status,
                "reason": reason,
            }
        )

    rows.sort(key=lambda r: r["id"])
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        raise SystemExit(f"id duplicado no extrator route: {ids}")
    if len(rows) != parity["vendor_routes"]:
        raise SystemExit(f"{len(rows)} itens para {parity['vendor_routes']} rotas")
    return rows


def render(rows: list[dict]) -> str:
    return "".join(
        json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n" for r in rows
    )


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
    print(f"{OUT.relative_to(ROOT)}: {len(rows)} itens")
    return 0


if __name__ == "__main__":
    sys.exit(main())
