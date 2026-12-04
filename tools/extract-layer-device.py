#!/usr/bin/env python3
"""Extrator da camada de campo do dispositivo: field + interaction + validation.

Regenera `re/analysis/coverage/field.jsonl` a partir das fontes do fornecedor e
do nosso lado:

* `re/analysis/inventory/models.json` — os 34 campos semanticos por modelo;
* `re/analysis/inventory/ui.json` — as 15 interacoes e as 17 validacoes de UI;
* `crates/epomaker-registry/src/lib.rs` e `crates/epomaker-registry/data/` —
  presenca do campo no struct, tipo (Option ou obrigatorio) e valor na HE65 V2
  (`productNum` 3417);
* `crates/epomaker-gui/src` — a evidencia de cada interacao e de cada regra.

Tres camadas, um arquivo, um item por linha, ordenado por `id`. O extrator e
idempotente: rodar duas vezes escreve os mesmos bytes.

Uso:
    python3 tools/extract-layer-device.py           # reescreve o JSONL
    python3 tools/extract-layer-device.py --check   # compara, nao escreve
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
MODELS = ROOT / "re/analysis/inventory/models.json"
UI = ROOT / "re/analysis/inventory/ui.json"
LIB_RS = ROOT / "crates/epomaker-registry/src/lib.rs"
INVENTORY = ROOT / "crates/epomaker-registry/data/inventory.json"
CAPABILITIES = ROOT / "crates/epomaker-registry/data/capabilities.json"
MODEL_CONFIG = ROOT / "crates/epomaker-registry/data/model-config.json"
OUT = ROOT / "re/analysis/coverage/field.jsonl"

BUNDLE = "re/vendor/app_v4/resources/app/dist/js"
RECORD_SOURCE = f"{BUNDLE}/index.e985458e.js:365"
HE65_PRODUCT_NUM = 3417
HE65_INTERNAL = "ry5088_MLCY_EPOMAKERHE65Pro"
HE65_CAPS_NAME = "EPOMAKER HE65 V2 TMR"
HE65_CLASS = "ZE"

STATUSES = {"COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"}
PREFIXES = {"field", "interaction", "validation"}


# --------------------------------------------------------------------------
# fontes do nosso lado
# --------------------------------------------------------------------------
def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def find_inventory_record() -> dict:
    rows = [
        row
        for row in load_json(INVENTORY)
        if row.get("productNum") == HE65_PRODUCT_NUM
        and row.get("name") == HE65_INTERNAL
    ]
    if len(rows) != 1:
        raise SystemExit(
            f"HE65 V2: esperava 1 linha em inventory.json, achei {len(rows)}"
        )
    return rows[0]


def find_capabilities_record() -> dict:
    rows = [
        row
        for row in load_json(CAPABILITIES)["records"]
        if row.get("name") == HE65_CAPS_NAME
    ]
    if len(rows) != 1:
        raise SystemExit(
            f"HE65 V2: esperava 1 registro de capabilities, achei {len(rows)}"
        )
    return rows[0]


def find_model_config() -> dict:
    rows = [
        row for row in load_json(MODEL_CONFIG) if row.get("configClass") == HE65_CLASS
    ]
    if len(rows) != 1:
        raise SystemExit(
            f"HE65 V2: esperava 1 model-config {HE65_CLASS}, achei {len(rows)}"
        )
    return rows[0]


INV = find_inventory_record()
CAPS = find_capabilities_record()
MC = find_model_config()


def cap(key: str) -> Any:
    """Valor de uma capacidade, ou None quando o registro nao tem fonte."""
    entry = CAPS.get(key) or {}
    return entry.get("value")


# --------------------------------------------------------------------------
# lib.rs: onde cada campo mora e de que tipo
# --------------------------------------------------------------------------
LIB_LINES = LIB_RS.read_text(encoding="utf-8").splitlines()


def struct_field(struct: str, field: str) -> tuple[int, str] | None:
    """Linha 1-based e tipo declarado do campo dentro de `pub struct <struct>`."""
    start = None
    for index, line in enumerate(LIB_LINES):
        if line.strip() == f"pub struct {struct} {{":
            start = index
            break
    if start is None:
        return None
    for index in range(start + 1, len(LIB_LINES)):
        line = LIB_LINES[index]
        if line.startswith("}"):
            break
        stripped = line.strip()
        if stripped.startswith(f"pub {field}:"):
            declared = stripped[len(f"pub {field}:") :].strip().rstrip(",")
            return index + 1, declared
    return None


# --------------------------------------------------------------------------
# probes do valor na HE65 V2 (None = ausente/null na nossa placa)
# --------------------------------------------------------------------------
def _inv(key: str) -> Any:
    return INV.get(key)


def _mc(key: str) -> Any:
    return MC.get(key)


def _caps(key: str) -> Any:
    return cap(key)


def _screen_geometry() -> Any:
    screen = cap("screen")
    if not screen:
        return None
    if screen.get("width") is None or screen.get("height") is None:
        return None
    return f"{screen['width']}x{screen['height']}"


def _switch_types() -> Any:
    swap = cap("hot_swap")
    if not swap:
        return None
    types = swap.get("switch_types") or []
    return types or None


# --------------------------------------------------------------------------
# 34 campos do fornecedor -> nosso struct
# --------------------------------------------------------------------------
FIELD_ROWS: list[dict] = [
    # id, nome do campo no bundle, struct nosso, campo rust, probe do valor
    dict(
        id="field.device_id",
        name="id",
        struct="Device",
        rust="product_num",
        probe=lambda: _inv("productNum"),
    ),
    dict(
        id="field.usb_ids",
        name="vid/pid",
        struct="Device",
        rust="vendor_id",
        probe=lambda: (
            f"0x{INV['vendorId']:04x}:0x{INV['productId']:04x}"
            if INV.get("vendorId") is not None and INV.get("productId") is not None
            else None
        ),
    ),
    dict(
        id="field.internal_name",
        name="name",
        struct="Device",
        rust="name",
        probe=lambda: _inv("name"),
    ),
    dict(
        id="field.display_name",
        name="displayName",
        struct="Device",
        rust="display_name",
        probe=lambda: _inv("displayName"),
    ),
    dict(
        id="field.brand",
        name="company",
        struct="Device",
        rust="vendor",
        probe=lambda: _inv("vendor"),
    ),
    dict(
        id="field.device_type",
        name="type",
        struct="Device",
        rust="device_type",
        probe=lambda: _inv("deviceType"),
    ),
    dict(
        id="field.proto_family",
        name="proto_chunk/family_chunk",
        struct="Device",
        rust="description",
        probe=lambda: _inv("protoFamily"),
        ours=("crates/epomaker-registry/src/lib.rs", "pub fn family"),
        declared="derivado: Family::classify",
    ),
    dict(
        id="field.layout_symbol",
        name="keyLayout",
        struct="ModelConfig",
        rust="layout_symbol",
        probe=lambda: _mc("layoutSymbol"),
        note="handle nosso; o bundle usa u.Common67_beat65",
    ),
    dict(
        id="field.layers",
        name="layer",
        struct="ModelCapabilities",
        rust="layers",
        probe=lambda: _caps("layers"),
    ),
    dict(
        id="field.fn_layer",
        name="fnLayer",
        struct="Device",
        rust="fn_layer",
        probe=lambda: _inv("fnLayer"),
    ),
    dict(
        id="field.fn_sys_layer",
        name="fnSysLayer",
        struct="Device",
        rust="fn_sys_layer",
        probe=lambda: _inv("fnSysLayer"),
    ),
    dict(
        id="field.magnetic_flag",
        name="magnetism",
        struct="ModelConfig",
        rust="magnetic_axis",
        probe=lambda: _mc("magneticAxis"),
    ),
    dict(
        id="field.rapid_trigger",
        name="travel/liftTravel (RT)",
        struct="ModelCapabilities",
        rust="rapid_trigger",
        probe=lambda: _caps("rapid_trigger"),
    ),
    dict(
        id="field.deadzone",
        name="deadzone",
        struct="Device",
        rust="deadzone",
        probe=lambda: _inv("deadzone"),
    ),
    dict(
        id="field.switch_types",
        name="supportedSwitchTypes",
        struct="HotSwap",
        rust="switch_types",
        probe=_switch_types,
    ),
    dict(
        id="field.hot_swap",
        name="isSwitchReplaceable",
        struct="ModelCapabilities",
        rust="hot_swap",
        probe=lambda: _caps("hot_swap"),
    ),
    dict(
        id="field.knob",
        name="knobKeyCodes",
        struct="ModelCapabilities",
        rust="knob",
        probe=lambda: _caps("knob"),
    ),
    dict(
        id="field.knob_keys",
        name="knobKeyCodes",
        struct="Device",
        rust="knob_keys",
        probe=lambda: _inv("knobKeys"),
    ),
    dict(
        id="field.screen",
        name="screen",
        struct="ModelCapabilities",
        rust="screen",
        probe=lambda: _caps("screen"),
    ),
    dict(
        id="field.screen_geometry",
        name="screen.size{w,h}",
        struct="Screen",
        rust="width",
        probe=_screen_geometry,
    ),
    dict(
        id="field.screen_modes",
        name="screen.mode",
        struct="Device",
        rust="screen_modes",
        probe=lambda: _inv("screenModes"),
    ),
    dict(
        id="field.rgb_layout",
        name="lightLayout",
        struct="Device",
        rust="rgb_layout",
        probe=lambda: _inv("rgbLayout"),
    ),
    dict(
        id="field.side_light",
        name="sideLightLayout",
        struct="ModelConfig",
        rust="sled",
        probe=lambda: _mc("sled"),
        note="ZE desliga o SLED; sem luz lateral",
    ),
    dict(
        id="field.default_light_values",
        name="defaultLightValues",
        struct="Device",
        rust="default_light_values",
        probe=lambda: _inv("defaultLightValues"),
    ),
    dict(
        id="field.polling",
        name="reportRate",
        struct="ModelCapabilities",
        rust="polling_hz",
        probe=lambda: _caps("polling_hz"),
    ),
    dict(
        id="field.sensor",
        name="sensor",
        struct="ModelCapabilities",
        rust="sensor",
        probe=lambda: _caps("sensor"),
    ),
    dict(
        id="field.dpi",
        name="dpi",
        struct="Device",
        rust="dpi",
        probe=lambda: _inv("dpi"),
    ),
    dict(
        id="field.mouse_layout",
        name="mouseLayout",
        struct="Device",
        rust="mouse_layout",
        probe=lambda: _inv("mouseLayout"),
    ),
    dict(
        id="field.bluetooth",
        name="sleepBT/no_show_bt",
        struct="ModelCapabilities",
        rust="bluetooth",
        probe=lambda: _caps("bluetooth"),
    ),
    dict(
        id="field.sleep_timers",
        name="sleep24/sleepBT",
        struct="Device",
        rust="sleep_timers",
        probe=lambda: _inv("sleepTimers"),
    ),
    dict(
        id="field.debounce",
        name="deBounce",
        struct="Device",
        rust="debounce",
        probe=lambda: _inv("debounce"),
    ),
    dict(
        id="field.keyboard_language",
        name="keyboardLanguageType",
        struct="Device",
        rust="keyboard_language",
        probe=lambda: _inv("keyboardLanguage"),
    ),
    dict(
        id="field.chip_flags",
        name="isYC3123/isRY6602",
        struct="Device",
        rust="chip_flags",
        probe=lambda: _inv("chipFlags"),
    ),
    dict(
        id="field.light_sync",
        name="lightSync",
        struct="Device",
        rust="light_sync",
        probe=lambda: _inv("lightSync"),
    ),
]


def short(value: Any) -> str:
    text = json.dumps(value, ensure_ascii=False, sort_keys=True)
    return text if len(text) <= 60 else text[:57] + "..."


def resolve(rel: str, needle: str) -> tuple[str | None, str | None]:
    """Resolve `agulha` para `arquivo:linha` lendo o arquivo agora.

    Devolve (citação, nota). Sem a agulha, a citação é None e a nota diz que o
    símbolo sumiu — o item vira MISSING em vez de apontar linha morta. Agulha
    repetida usa a primeira ocorrência, e a nota registra a ambiguidade.
    """
    path = ROOT / rel
    if not path.is_file():
        return None, f"símbolo sumiu: {rel} não existe mais"
    hits = [
        number
        for number, line_text in enumerate(
            path.read_text(encoding="utf-8", errors="replace").splitlines(), 1
        )
        if needle in line_text and not line_text.lstrip().startswith("//")
    ]
    if not hits:
        return None, f"símbolo sumiu: {needle!r} não existe mais em {rel}"
    note = None
    if len(hits) > 1:
        note = (
            f"agulha ambígua: {needle!r} aparece {len(hits)} vezes em {rel}; "
            f"usei a primeira (linha {hits[0]})"
        )
    return f"{rel}:{hits[0]}", note


def with_note(reason: str | None, note: str | None) -> str | None:
    if not note:
        return reason
    return f"{reason}; {note}" if reason else note


def field_rows() -> list[dict]:
    rows = []
    for spec in FIELD_ROWS:
        override = spec.get("ours")
        note = None
        if override:
            ours, note = resolve(*override)
            if ours is None:
                rows.append(
                    dict(
                        id=spec["id"],
                        layer="field",
                        name=spec["name"],
                        source=RECORD_SOURCE,
                        ours=None,
                        status="MISSING",
                        reason=note,
                    )
                )
                continue
            declared = "Option<"
        else:
            found = struct_field(spec["struct"], spec["rust"])
            if found is None:
                rows.append(
                    dict(
                        id=spec["id"],
                        layer="field",
                        name=spec["name"],
                        source=RECORD_SOURCE,
                        ours=None,
                        status="MISSING",
                        reason=f"o struct {spec['struct']} não declara {spec['rust']}",
                    )
                )
                continue
            line, declared = found
            ours = f"crates/epomaker-registry/src/lib.rs:{line}"
        label = spec.get("declared") or (
            "Option" if "Option<" in declared else "obrigatório"
        )
        value = spec["probe"]()
        if value is None:
            rows.append(
                dict(
                    id=spec["id"],
                    layer="field",
                    name=spec["name"],
                    source=RECORD_SOURCE,
                    ours=ours,
                    status="PARTIAL",
                    reason=with_note(
                        f"campo presente ({label}), "
                        f"mas {spec['name']} vem null na HE65 V2 (productNum "
                        f"{HE65_PRODUCT_NUM})",
                        note,
                    ),
                )
            )
            continue
        rows.append(
            dict(
                id=spec["id"],
                layer="field",
                name=spec["name"],
                source=RECORD_SOURCE,
                ours=ours,
                status="COVERED",
                reason=with_note(
                    f"campo presente ({label}); "
                    f"valor na HE65 V2: {short(value)}"
                    + (f" ({spec['note']})" if spec.get("note") else ""),
                    note,
                ),
            )
        )
    return rows


# --------------------------------------------------------------------------
# 15 interacoes do fornecedor -> evidencia no nosso codigo
# --------------------------------------------------------------------------
INTERACTIONS: dict[int, dict] = {
    1: dict(
        slug="click_key_to_remap",
        status="COVERED",
        ours=("crates/epomaker-gui/src/keyboard.rs", "response.clicked()"),
        reason="clique na tecla seleciona o slot e o editor troca o uso pela paleta",
    ),
    2: dict(
        slug="drag_dks_point",
        status="COVERED",
        ours=("crates/epomaker-gui/src/magnetic_page.rs", "canvas::dks_strip("),
        reason="faixa de DKS com ponto arrastável: o ponteiro vira estágio com snap "
        "no passo do fio e press/release ordenados",
    ),
    3: dict(
        slug="wheel_canvas_zoom",
        status="COVERED",
        ours=("crates/epomaker-gui/src/keyboard.rs", "canvas_zoom.wheel(wheel)"),
        reason="a roda sobre a placa anda o zoom em cinco degraus (escala 1..5), "
        "igual ao controle do fornecedor",
    ),
    4: dict(
        slug="space_drag_pan",
        status="COVERED",
        ours=("crates/epomaker-gui/src/keyboard.rs", ".drag(space_held"),
        reason="Space segurado transforma o arrasto em pan do canvas; sem Space o "
        "arrasto continua clique na tecla",
    ),
    5: dict(
        slug="freehand_draw",
        status="COVERED",
        ours=("crates/epomaker-gui/src/light_page.rs", "self.ink.begin("),
        reason="traço à mão livre começa no botão pressionado e pinta toda tecla que "
        "o ponteiro cruza",
    ),
    6: dict(
        slug="color_picker",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/picker.rs", "pub fn color_picker(ui"),
        reason="seletor próprio de matiz/saturação com rampa de matiz e swatch na aba "
        "Iluminação",
    ),
    7: dict(
        slug="undo_redo_shortcut",
        status="COVERED",
        ours=("crates/epomaker-gui/src/keyboard.rs", "consume_key(egui::Modifiers::CTRL, egui::Key::Z)"),
        reason="Ctrl+Z e Ctrl+Y (e Ctrl+Shift+Z) andam a pilha de 32 edições antes de "
        "qualquer campo de texto consumir a tecla",
    ),
    8: dict(
        slug="arrow_increment_numeric",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/numeric.rs", "pub fn arrow(&mut self"),
        reason="↑/↓ somam um passo ao campo numérico; Shift dá dez passos",
    ),
    9: dict(
        slug="enter_escape_inline_edit",
        status="COVERED",
        ours=("crates/epomaker-gui/src/keyboard.rs", "pub(crate) fn inline_key("),
        reason="o campo inline do slot tem a decisão pura InlineKey::Confirm/Cancel "
        "(keyboard::inline_key): Enter confirma como o botão Confirmar e Escape joga o "
        "valor digitado fora, com teste que cobre foco e perda de foco",
    ),
    10: dict(
        slug="wheel_numeric_field",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/numeric.rs", "pub fn wheel(&mut self, delta_y"),
        reason="a roda sobre a caixa soma um passo (Shift dez) sem roubar o foco",
    ),
    11: dict(
        slug="macro_key_recorder",
        status="OUT_OF_SCOPE",
        ours=("crates/epomaker-gui/src/macro_page.rs", "canvas::recorder::capture"),
        reason="decisão de produto: capturar keydown/keyup/mousedown/mouseup de QUALQUER app "
        "exige hook global (grab de evdev/root ou grab X11), privilégio que a GUI não instala; "
        "a captura in-app existe (canvas::recorder::capture) e é ela que grava a macro",
    ),
    12: dict(
        slug="canvas_context_menu",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/mod.rs", "pub fn suppress_context_menu"),
        reason="o botão direito sobre a placa é consumido antes de qualquer widget abrir menu "
        "(widgets::canvas::suppress_context_menu, chamado no canvas)",
    ),
    13: dict(
        slug="touch_drag_color_slider",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/picker.rs", "pub fn slider(&mut self"),
        reason="arrastar o ponteiro na área e na barra de valor atualiza matiz, "
        "saturação e brilho",
    ),
    14: dict(
        slug="pagination_input",
        status="COVERED",
        ours=("crates/epomaker-gui/src/widgets/canvas/pager.rs", "pub fn typed(&mut self"),
        reason="paginação com input de página limitado a 1..N, elipses e anterior/próxima",
    ),
    15: dict(
        slug="language_dropdown",
        status="OUT_OF_SCOPE",
        ours=("crates/epomaker-gui/src/screen_page.rs", "ComboBox::from_id_salt"),
        reason="i18n fixa por decisão: a interface é PT-BR única (não há seletor de idioma do "
        "app); o único dropdown é o idioma do painel OLED, que é um campo do DISPOSITIVO "
        "(screen_page), não do app",
    ),
}

def source_of(evidence: str) -> str:
    """Primeiro `arquivo.js:linha` da evidencia, com o caminho do repositorio."""
    for token in evidence.replace("(", " ").replace(")", " ").split():
        if ".js:" in token:
            name, line = token.split(":", 1)
            name = name.split("/")[-1]
            return f"{BUNDLE}/{name}:{line}"
    raise SystemExit(f"evidencia sem arquivo:linha: {evidence!r}")


def interaction_rows() -> list[dict]:
    items = load_json(UI)["interaction_list"]
    rows = []
    for item in items:
        spec = INTERACTIONS[item["n"]]
        ours = None
        reason = spec["reason"]
        status = spec["status"]
        if spec["ours"]:
            ours, note = resolve(*spec["ours"])
            if ours is None:
                status, reason = "MISSING", note
            else:
                reason = with_note(reason, note)
        rows.append(
            dict(
                id=f"interaction.{spec['slug']}",
                layer="interaction",
                name=item["name"],
                source=source_of(item["evidence"]),
                ours=ours,
                status=status,
                reason=reason,
            )
        )
    return rows


# --------------------------------------------------------------------------
# 17 validacoes de UI -> regra nossa, valor e limite
# --------------------------------------------------------------------------
VALIDATIONS: dict[int, dict] = {
    1: dict(
        slug="macro_budget",
        status="COVERED",
        ours=("crates/epomaker-gui/src/macros.rs", "pub const MACRO_BUDGET_UNITS"),
        reason="o orçamento de 248 unidades do fornecedor é aplicado antes de gravar "
        "(MacroBudget/check_budget: tecla 1, posição 3, delay 1 ou 3); MAX_EVENTS "
        "continua como teto de armazenamento do slot, não como orçamento",
    ),
    2: dict(
        slug="macro_loop_range",
        status="COVERED",
        ours=("crates/epomaker-gui/src/macros.rs", "repeat == 0"),
        reason="repeat é u16 e zero é recusado: 1..=65535, igual ao fornecedor",
    ),
    3: dict(
        slug="macro_event_delay_max",
        status="COVERED",
        ours=("crates/royuan-codec/src/macro_edit.rs", "delay_ms: u16"),
        reason="delay do evento é u16 no registro: teto 65535 ms",
    ),
    4: dict(
        slug="combo_max_keys",
        status="COVERED",
        ours=("crates/royuan-codec/src/keymap.rs", "pub struct KeyCombo"),
        reason="KeyCombo carrega dois ou três usages contíguos [00 k1 k2 k3] com "
        "recusa tipada (ComboError); a GUI edita na grade com COMBO_LIMIT = 3",
    ),
    5: dict(
        slug="text_macro_char_limit",
        status="COVERED",
        ours=("crates/epomaker-gui/src/macros.rs", "pub struct TextStep"),
        reason="TextStep aceita 1..=3 caracteres ASCII e expande em press/release; "
        "não-ASCII é recusado, e o texto cabe também no orçamento de 248 unidades",
    ),
    6: dict(
        slug="scheme_name_length",
        status="COVERED",
        ours=("crates/royuan-codec/src/macro_edit.rs", "name.chars().count() > MAX_NAME_CHARS"),
        reason="o parser de texto do macro recusa name= acima de 20 caracteres "
        "(MAX_NAME_CHARS), o mesmo corte do fornecedor (T.length>20)",
    ),
    7: dict(
        slug="dpi_stage_max",
        status="COVERED",
        ours=("crates/epomaker-gui/src/mouse.rs", "SLOT_COUNT"),
        reason="dpi::SLOT_COUNT = 8 estágios, igual ao máximo do fornecedor",
    ),
    8: dict(
        slug="dpi_range_per_device",
        status="COVERED",
        ours=("crates/epomaker-gui/src/mouse.rs", "DpiRange"),
        reason="DpiRange com min 50, step 50 e max vindo do sensor do modelo "
        "(exemplo do fornecedor: 50..24000/50)",
    ),
    9: dict(
        slug="travel_range_step",
        status="COVERED",
        ours=("crates/epomaker-gui/src/magnetic_page.rs", "fn range_gate"),
        reason="range_gate aplica 0,10..=3,30 mm e o passo 0,005 (ou o passo que o "
        "modelo declara) ao travel, com erro tipado; o CLI 'advanced travel' usa o "
        "mesmo teto de 3,3 mm",
    ),
    10: dict(
        slug="animation_frame_delay",
        status="COVERED",
        ours=("crates/royuan-codec/src/user_gif.rs", "if frame.delay_ms > MAX_FRAME_DELAY_MS"),
        reason="0..=255 ms aceito nas duas famílias; acima de 255 é recusado "
        "(MAX_FRAME_DELAY_MS), o mesmo teto que o fornecedor satura",
    ),
    11: dict(
        slug="animation_frame_max",
        status="COVERED",
        ours=("crates/epomaker-gui/src/screen.rs", "max_frames"),
        reason="o painel aplica max_frames: 50 no 320x172 e teto 255 nos demais",
    ),
    12: dict(
        slug="gif_min_frames",
        status="COVERED",
        ours=("crates/royuan-codec/src/user_gif.rs", "if frame.frame_num < MIN_FRAMES"),
        reason="encode_page recusa frame_num < 2 (MIN_FRAMES) nas duas famílias, "
        "o mesmo piso do gerador do fornecedor",
    ),
    13: dict(
        slug="image_import_formats",
        status="COVERED",
        ours=("crates/epomaker-gui/src/screen.rs", "IMAGE_EXTENSIONS"),
        reason="a validação aceita png/jpg/jpeg/bmp/gif (IMAGE_EXTENSIONS) e decodifica "
        "PNG/JPEG/BMP/GIF — conjunto igual ou maior que o image/* do fornecedor; o filtro é "
        "por extensão, não por MIME, e a diferença não tira nenhum formato",
    ),
    14: dict(
        slug="rgb_channel_range",
        status="COVERED",
        ours=("crates/epomaker-gui/src/mouse.rs", "DPI_PALETTE"),
        reason="canais são u8 (0..=255) na paleta e nos pixels da tela",
    ),
    15: dict(
        slug="window_min_size_warning",
        status="COVERED",
        ours=("crates/epomaker-gui/src/app.rs", "pub fn window_warning"),
        reason="abaixo de 1280×720 a janela mostra o aviso advisory do fornecedor "
        "(MIN_WINDOW/window_warning), com o tamanho atual e sem bloquear nada; o "
        "mínimo arrastável continua 1024×680",
    ),
    16: dict(
        slug="fn_key_not_remappable",
        status="COVERED",
        ours=("crates/epomaker-cli/src/region_path.rs", "if !royuan_codec::KeySlot::decode(current).is_fn()"),
        reason="o apply por região (dry-run e escrita) recusa reescrever um slot "
        "da camada base que decodifica como Fn ([0x0A,0x01,0,0]); o restore não "
        "passa pelo portão de propósito",
    ),
    17: dict(
        slug="onboard_layers_per_device",
        status="COVERED",
        ours=("crates/epomaker-gui/src/profile_presets.rs", "pub fn profile_count_for_usb"),
        reason="o número de perfis onboard vem do profileCount do modelo "
        "(ProfileCount/profile_count_for_usb): 2, 4 ou 8 conforme o registro; par "
        "ambíguo mostra o maior e diz o motivo, sem fixar 4",
    ),
}


def validation_rows() -> list[dict]:
    items = load_json(UI)["validation_list"]
    rows = []
    for item in items:
        spec = VALIDATIONS[item["n"]]
        ours = None
        reason = spec["reason"]
        status = spec["status"]
        if spec["ours"]:
            ours, note = resolve(*spec["ours"])
            if ours is None:
                status, reason = "MISSING", note
            else:
                reason = with_note(reason, note)
        rows.append(
            dict(
                id=f"validation.{spec['slug']}",
                layer="validation",
                name=item["rule"],
                source=source_of(item["evidence"]),
                ours=ours,
                status=status,
                reason=reason,
            )
        )
    return rows


# --------------------------------------------------------------------------
# verificacao (o extrator se reprova antes de escrever)
# --------------------------------------------------------------------------
def check_ours(rows: list[dict]) -> None:
    """Sanidade da citação já resolvida: o caminho existe e a linha existe.

    A linha foi calculada agora por `resolve`, procurando a agulha; aqui só se
    confere que ela cai dentro do arquivo (defesa contra citação vazia).
    """
    for row in rows:
        ours = row["ours"]
        if ours is None:
            continue
        path_text, line_text = ours.rsplit(":", 1)
        path = ROOT / path_text
        if not path.is_file():
            raise SystemExit(f"{row['id']}: ours nao existe: {path_text}")
        total = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        line = int(line_text)
        if not 1 <= line <= total:
            raise SystemExit(f"{row['id']}: linha {line} fora de {path_text} ({total})")


def check_rows(rows: list[dict]) -> None:
    ids = [row["id"] for row in rows]
    if len(ids) != len(set(ids)):
        dupes = sorted({i for i in ids if ids.count(i) > 1})
        raise SystemExit(f"id duplicado: {dupes}")
    if ids != sorted(ids):
        raise SystemExit("linhas fora de ordem por id")
    for row in rows:
        if row["status"] not in STATUSES:
            raise SystemExit(f"{row['id']}: status invalido {row['status']}")
        if row["id"].split(".", 1)[0] not in PREFIXES:
            raise SystemExit(f"{row['id']}: prefixo fora do contrato")
        if not row["source"]:
            raise SystemExit(f"{row['id']}: source vazio")
        if row["status"] in {"COVERED", "PARTIAL"} and not row["ours"]:
            raise SystemExit(f"{row['id']}: {row['status']} sem ours")
        if row["status"] == "MISSING" and row["ours"] is not None:
            raise SystemExit(f"{row['id']}: MISSING com ours")
        if row["status"] in {"PARTIAL", "OUT_OF_SCOPE"} and not row["reason"]:
            raise SystemExit(f"{row['id']}: {row['status']} sem reason")


def build() -> list[dict]:
    fields = load_json(MODELS)["fields_vendor"]
    expected = [row["id"].split(".", 1)[1] for row in FIELD_ROWS]
    if len(fields) != 34 or sorted(fields) != sorted(expected):
        missing = sorted(set(fields) - set(expected))
        extra = sorted(set(expected) - set(fields))
        raise SystemExit(f"campos divergem da fonte: faltam {missing}, sobram {extra}")
    items = load_json(UI)
    if len(items["interaction_list"]) != 15 or len(items["validation_list"]) != 17:
        raise SystemExit("ui.json: interacoes/validacoes fora de 15/17")
    if sorted(INTERACTIONS) != list(range(1, 16)):
        raise SystemExit("mapa de interacoes nao cobre 1..15")
    if sorted(VALIDATIONS) != list(range(1, 18)):
        raise SystemExit("mapa de validacoes nao cobre 1..17")

    rows = field_rows() + interaction_rows() + validation_rows()
    if len(rows) != 34 + 15 + 17:
        raise SystemExit(f"esperava 66 itens, montei {len(rows)}")
    rows.sort(key=lambda row: row["id"])
    check_rows(rows)
    check_ours(rows)
    return rows


def render(rows: list[dict]) -> str:
    return "".join(
        json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n" for row in rows
    )


def summary(rows: list[dict]) -> str:
    by_status: dict[str, int] = {}
    by_group: dict[str, dict[str, int]] = {}
    for row in rows:
        by_status[row["status"]] = by_status.get(row["status"], 0) + 1
        group = row["layer"]
        by_group.setdefault(group, {})
        by_group[group][row["status"]] = by_group[group].get(row["status"], 0) + 1
    lines = [f"{len(rows)} itens"]
    lines.append(
        "status: " + ", ".join(f"{k}={v}" for k, v in sorted(by_status.items()))
    )
    for group in sorted(by_group):
        counts = ", ".join(f"{k}={v}" for k, v in sorted(by_group[group].items()))
        lines.append(f"{group}: {counts}")
    return "; ".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="nao escreve, so compara")
    args = parser.parse_args()

    rows = build()
    text = render(rows)
    if args.check:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != text:
            print(f"fora de sincronia: {OUT}", file=sys.stderr)
            return 1
        print(f"ok: {OUT} em sincronia ({summary(rows)})")
        return 0

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8")
    print(f"{OUT.relative_to(ROOT)}: {summary(rows)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
