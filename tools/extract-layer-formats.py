#!/usr/bin/env python3
"""Extrator da camada FORMATO + PERSISTÊNCIA (63 itens, sem agregar).

Uma linha por item de `re/analysis/inventory/formats.json` §1–§6:

    format.<ext>         15 tipos de arquivo
    persist.p01..p13     13 locais de persistência
    iede.ie1..ie9         9 canais de import/export
    default.d01..d10     10 conjuntos de defaults de fábrica
    serialvalid.v01..v16 16 validações de serializador

Regras que este script impõe (e que fazem ele falhar em vez de mentir):

1. Todo item da fonte entra, com `source` = arquivo:linha real do bundle do
   fornecedor (o arquivo precisa existir e a linha precisa existir).
2. `ours` guarda só a agulha (o texto exato procurado no nosso código); a linha
   é calculada a cada extração. Agulha que sumiu vira MISSING com reason
   "símbolo sumiu", nunca uma linha morta.
3. Os 10 conjuntos de defaults são conferidos campo a campo: cada campo que o
   fornecedor declara tem de estar (a) listado em `DEFAULT_FIELDS`, (b) existir
   como campo de struct em `defaults.rs`, (c) ser atribuído no bloco do conjunto
   dentro de `FactoryDefaults::vendor()`, com valor quando o fornecedor declara
   valor. Campo ausente vira PARTIAL com o nome do campo no `reason`.
4. Status só do enum; PARTIAL e OUT_OF_SCOPE sempre com `reason`.
5. Idempotente: sem data, ordem por `id`, duas execuções dão o mesmo arquivo.

Uso:  python3 tools/extract-layer-formats.py [--check]
       --check  compara o que seria escrito com o JSONL em disco (não grava).
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "re" / "analysis" / "inventory" / "formats.json"
VENDOR = ROOT / "re" / "vendor" / "app_v4" / "resources" / "app"
OUT = ROOT / "re" / "analysis" / "coverage" / "format.jsonl"
DEFAULTS_RS = ROOT / "crates" / "epomaker-backup" / "src" / "defaults.rs"

STATUSES = ("COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE")

# ---------------------------------------------------------------------------
# Citações do nosso lado: (arquivo, agulha exata procurada no arquivo).
#
# A linha NÃO fica gravada na tabela: ela é resolvida na hora da extração,
# procurando a agulha. Código que cresce ou encolhe não invalida a citação.
# ---------------------------------------------------------------------------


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


# ---------------------------------------------------------------------------
# Veredito por item. `ours` só existe para COVERED/PARTIAL.
# ---------------------------------------------------------------------------

FORMAT_VERDICT = {
    ".bin": (
        "OUT_OF_SCOPE",
        None,
        "imagem de firmware gravada pelo bootloader/DFU; gravação de flash está recusada por decisão",
    ),
    ".json": (
        "OUT_OF_SCOPE",
        None,
        "os .json do fornecedor são manifesto do próprio app Electron (package.json, "
        "APPVersion.json, CurrentCompany.json, CONFIG.json, main-language.json): dado de "
        "empacotamento, não formato de produto; o JSON de PRODUTO (definição VIA, keymap e "
        "backup por região) nós lemos e escrevemos (via_json)",
    ),
    ".zip": (
        "OUT_OF_SCOPE",
        None,
        "pacote de atualização do próprio app e contêiner de firmware multi-parte (OTA + DFU); não descompactamos",
    ),
    ".png": (
        "COVERED",
        ("crates/epomaker-gui/src/screen_canvas.rs", "pub fn export_png"),
        "lemos PNG (decoder da GUI e do CLI) e agora exportamos: ScreenCanvas::export_png grava o "
        "quadro selecionado e export_frames_png numera todos os quadros da animação, create-only "
        "com segundo gesto para sobrescrever",
    ),
    ".gif": (
        "COVERED",
        ("crates/epomaker-gui/src/screen.rs", "pub fn decode_gif_frames"),
        "o importador divide GIF animado em QUADROS com o atraso do arquivo "
        "(screen::decode_gif_frames, usado por screen_page::load_animation_file e pela "
        "prancheta); não escrevemos GIF de saída, e a arte da tela é salva no formato da obra",
    ),
    ".jpg": (
        "COVERED",
        ("crates/epomaker-gui/src/screen.rs", "IMAGE_EXTENSIONS"),
        None,
    ),
    ".jpeg": (
        "COVERED",
        ("crates/epomaker-gui/src/app.rs", "*.jpeg"),
        None,
    ),
    ".bmp": (
        "COVERED",
        ("crates/epomaker-cli/src/screen_cmd.rs", '"bmp"'),
        None,
    ),
    ".exe": (
        "OUT_OF_SCOPE",
        None,
        "binários companheiros do fornecedor (daemon gRPC e serviços Windows/macOS); não é dado de app nem formato nosso",
    ),
    ".dll": (
        "OUT_OF_SCOPE",
        None,
        "dependências gerenciadas do daemon Windows (HidSharp, LibreHardwareMonitor, Newtonsoft); plataforma do fornecedor",
    ),
    ".sys": (
        "OUT_OF_SCOPE",
        None,
        "driver de kernel do system_info_hid_rs do fornecedor; plataforma do fornecedor",
    ),
    ".dmg": (
        "OUT_OF_SCOPE",
        None,
        "instalador macOS do IOT manager, aberto pelo usuário; instalação/OTA fora do escopo",
    ),
    ".ttf": (
        "COVERED",
        ("crates/epomaker-gui/src/theme.rs", "FONT_MONO_BYTES"),
        None,
    ),
    ".otf": (
        "COVERED",
        ("crates/epomaker-gui/src/theme.rs", "FONT_UI_BYTES"),
        None,
    ),
    ".mp3": (
        "OUT_OF_SCOPE",
        None,
        "som de clique do teclado virtual: o app não embarca áudio; toca o som do TEMA do "
        "sistema (clicksound::ClickSound via canberra-gtk-play/paplay) — decisão registrada, "
        "não lacuna",
    ),
}

PERSIST_VERDICT = {
    "P01": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub struct DeviceLocalConfig"),
        "equivalente: cada dispositivo ganha `devices/<deviceType.id>.json` (DeviceLocalConfig, "
        "gravado por save_device_config) e os ajustes do eixo magnético entram na seção opcional "
        "`magnetic` do .epbak — a chave por device que o fornecedor guarda no localStorage existe "
        "como arquivo tipado, sem depender de um blob solto",
    ),
    "P02": (
        "COVERED",
        ("crates/epomaker-backup/src/model.rs", "pub struct MacroName"),
        "equivalente: o índice nome→slot mora na seção opcional `macro_names` (MacroName), com "
        "macro_slot_by_name/macro_name_for para ler e name_macro para gravar; o nome continua fora "
        "do blob, como no ALL_MACROS do fornecedor, e o slot precisa existir antes de ser nomeado",
    ),
    "P03": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn save_device_rt_stab"),
        "equivalente: `devices/<deviceType.id>.json` carrega `rt_stab: Option<RtStab>` — o valor e a "
        "presença (None = desligado) são a chave e a flag on/off do fornecedor; save_device_rt_stab/"
        "load_device_rt_stab validam a faixa (MAX_RT_STAB_MS) antes de qualquer I/O",
    ),
    "P04": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn save_gun_table"),
        "equivalente: `DeviceGun_<id>` vira `DeviceGun_<id>.json` (save_gun_table) com top_dead e a "
        "lista de recuo, validada por device e limitada a MAX_GUN_BULLETS",
    ),
    "P05": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn save_preferences"),
        "equivalente: as chaves soltas viram `preferences.json` tipado (save_preferences); as chaves "
        "que o app não interpreta ficam em `Preferences::extra` e sobrevivem à regravação",
    ),
    "P06": (
        "OUT_OF_SCOPE",
        None,
        "appUpPath é do autoatualizador (OTA) e a outra chave é o histórico do chat de IA (nuvem)",
    ),
    "P07": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn save_language"),
        "equivalente: `main-language.json` com `{languageCode, updatedAt}` (save_language), código "
        "restrito a LANGUAGE_CODES; muda só o diretório, XDG no lugar de %APPDATA%",
    ),
    "P08": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn mark_language_chosen"),
        "equivalente: marcador vazio `clickLanguage` criado só na primeira escolha "
        "(mark_language_chosen, create_new) e lido por language_was_chosen",
    ),
    "P09": (
        "COVERED",
        ("crates/epomaker-backup/src/image_store.rs", "pub fn snapshot"),
        "equivalente: as árvores do sled (`screen_image_buffer`, `db_img_share`) viram a seção "
        "opcional `screen` do .epbak — ScreenArtifacts com ScreenTree/ScreenAsset por hash SHA-256, "
        "e ImageStore::snapshot monta o conjunto a partir do diretório de imagens; as imagens ficam "
        "no store por hash, não dentro do JSON",
    ),
    "P10": (
        "OUT_OF_SCOPE",
        None,
        "APPVersion.json é reescrito pelo atualizador do driver IOT (OTA)",
    ),
    "P11": (
        "OUT_OF_SCOPE",
        None,
        "cópia do diretório iot_manager com exes/dlls do daemon Windows/macOS; plataforma do fornecedor",
    ),
    "P12": (
        "COVERED",
        ("crates/epomaker-backup/src/localstate.rs", "pub fn set_autostart"),
        "equivalente: `setLoginItemSettings` vira entrada XDG `autostart/epomaker.desktop` "
        "(set_autostart), criada ao ligar e removida ao desligar",
    ),
    "P13": (
        "OUT_OF_SCOPE",
        None,
        "arquivos internos do perfil Chromium/leveldb do Electron; não é dado de app nem formato nosso",
    ),
}

IEDE_VERDICT = {
    "IE1": ("OUT_OF_SCOPE", None, "upload de perfil para a nuvem do fornecedor (share_bit_image)"),
    "IE2": ("OUT_OF_SCOPE", None, "download de perfil da nuvem do fornecedor (get_image_by_md5)"),
    "IE3": ("OUT_OF_SCOPE", None, "upload de macro para a nuvem do fornecedor (share_bit_image)"),
    "IE4": ("OUT_OF_SCOPE", None, "download de macro da nuvem do fornecedor (get_image_by_md5)"),
    "IE5": ("OUT_OF_SCOPE", None, "upload de efeito de luz para a nuvem do fornecedor"),
    "IE6": ("OUT_OF_SCOPE", None, "download de efeito de luz da nuvem do fornecedor"),
    "IE7": (
        "COVERED",
        ("crates/epomaker-gui/src/screen_canvas.rs", "pub fn import_file_named"),
        "importamos imagem do disco por dois caminhos: 'Escolher arquivo…' na tela "
        "(screen_page::load_animation_file, GIF animado dividido em quadros com atraso) e "
        "'Importar para a prancheta' (prancheta_import::import_file_named, PNG/BMP/GIF com "
        "nome validado e recusa tipada de formato/índice)",
    ),
    "IE8": ("OUT_OF_SCOPE", None, "geração de efeito por IA na nuvem (aidshk.qmk.top); não temos sandbox de código"),
    "IE9": ("OUT_OF_SCOPE", None, "galeria da comunidade do fornecedor (api3.rongyuan.tech)"),
}

# ---------------------------------------------------------------------------
# Defaults: o que o fornecedor declara em §5, campo a campo.
#
# `value=False` marca campo que o fornecedor declara a existência mas não o
# valor (a velocidade/brilho da luz lateral vêm de sideLight*, o default de
# deep-sleep só aparece em alguns registros).
# ---------------------------------------------------------------------------

DEFAULT_SET_TYPE = {
    "D01": "catalogue",
    "D02": "mouse_dpi",
    "D03": "keyboard_light",
    "D04": "side_light",
    "D05": "magnetic",
    "D06": "sleep",
    "D07": "screen",
    "D08": "macro_defaults",
    "D09": "settings",
    "D10": "brand",
}

DEFAULT_EXPECTED = {
    "D01": [
        "arrays", "records", "keyboard", "mouse", "dongle",
        "record.id", "record.vid", "record.pid", "record.name", "record.display_name",
        "record.company", "record.type", "record.layers",
        "record.fn_sys_layer.win", "record.fn_sys_layer.mac", "record.magnetism",
    ],
    "D02": ["count", "min", "max", "delt", "default_dpi", "default_current_index", "dpi_double_start"],
    "D03": ["color", "speed", "brightness", "speed_rule", "brightness_rule", "color_mode", "initial_effect"],
    "D04": ["color", "speed", "brightness", "side_speed", "side_bright"],
    "D05": [
        "travel.min", "travel.max", "travel.step", "travel.default",
        "fire_press.min", "fire_press.max", "fire_press.step",
        "fire_lift.min", "fire_lift.max", "fire_lift.step",
        "deadzone.min", "deadzone.max", "deadzone.step", "deadzone.default",
        "global_max_mm",
    ],
    "D06": [
        "sleep24.sleep.min", "sleep24.sleep.max", "sleep24.deep.min", "sleep24.deep.max",
        "sleep_bt.sleep.min", "sleep_bt.sleep.max", "sleep_bt.deep.min", "sleep_bt.deep.max",
        "sleep_bt.deep.default",
    ],
    "D07": ["width", "height", "rgb_bits", "memory_mib", "max_layers", "modes"],
    "D08": ["delay", "loop_time", "type", "name_prefix", "id_kind", "events", "loop_max"],
    "D09": [
        "report_rate", "report_rate_8k", "debounce", "count_down",
        "x_sensitivity", "y_sensitivity", "angle", "silent_height_index",
        "leds_on", "system", "sleep_time",
    ],
    "D10": [
        "company", "display_name", "languages", "current_language",
        "append_v4_to_driver_name", "app_version", "iot_version", "iot_manager_version",
    ],
}

# Campo cujo valor o fornecedor não fixa no conjunto (null é a resposta certa).
DEFAULT_NO_VALUE = {
    "D04.speed",
    "D04.brightness",
    "D06.sleep24.deep.default",
}

SERIALVALID_VERDICT = {
    "V01": (
        "COVERED",
        ("crates/epomaker-cli/src/lighting_cmd.rs", '"r" | "g" | "b"'),
        "equivalente: hex_byte + Rgb::new (epomaker-cli/src/lighting_cmd.rs) prendem cada canal em 0..=255, "
        "o mesmo domínio de 0..0xFFFFFF",
    ),
    "V02": (
        "COVERED",
        ("crates/epomaker-backup/src/screen_image.rs", "check_frame_delay"),
        "equivalente: check_frame_delay recusa atraso fora de MIN_FRAME_DELAY_CS..=MAX_FRAME_DELAY_CS (1..=255 cs)",
    ),
    "V03": (
        "COVERED",
        ("crates/epomaker-backup/src/screen_image.rs", "check_frames"),
        "equivalente: check_frames usa MAX_FRAMES = 255",
    ),
    "V04": (
        "COVERED",
        ("crates/epomaker-gui/src/macros.rs", "repeat == 0"),
        "equivalente: o tipo Macro carrega repeat como u16 (teto 65535) e o editor recusa repeat=0",
    ),
    "V05": (
        "COVERED",
        ("crates/epomaker-backup/src/macro_balance.rs", "pub fn check_blob"),
        "equivalente: check_blob/check_all conferem cada press com seu release e a gravação recusa o "
        "backup com tecla presa (BackupFile::sealed chama check_macro_balance, model.rs)",
    ),
    "V06": (
        "COVERED",
        ("crates/epomaker-backup/src/screen_import.rs", "pub fn check_name"),
        "equivalente: check_name recusa nome vazio ou acima de MAX_NAME_CHARS = 20, contando "
        "caracteres (não bytes)",
    ),
    "V07": (
        "COVERED",
        ("crates/royuan-codec/src/dpi.rs", "pub fn step_for"),
        "o passo vem do sensor e das dpiStepRanges do modelo (DpiSetting::step_for), com "
        "override por --range no 'advanced dpi'; o --dpi-step do comando mouse continua "
        "como ajuste manual",
    ),
    "V08": (
        "COVERED",
        ("crates/epomaker-cli/src/mouse_cmd.rs", "pub struct DpiSpec"),
        "equivalente: a faixa de DPI é validada antes de qualquer escrita de fio — DpiSpec::validate "
        "recusa mínimo zero, passo zero e min>max; check_value/check_changes recusam estágio abaixo "
        "do mínimo, acima do máximo ou fora do passo, tudo em DpiSpecError tipado (AboveWire cobre "
        "os 16 bits do fio, que o `as u16` antigo truncava); o teto do registro entra no 'advanced dpi'",
    ),
    "V09": (
        "COVERED",
        ("crates/epomaker-gui/src/device.rs", "pub struct SleepBounds"),
        "a faixa vem do modelo: SleepBounds (min/max/default em segundos, lidos de sleepTimers) e "
        "SleepEditor::for_model grampeia o valor antes de gravar 0x06/0x07; o modelo que não "
        "publica a faixa cai no 0..=65535 do fornecedor, declarado na tela",
    ),
    "V10": (
        "COVERED",
        ("crates/epomaker-cli/src/advanced_cmd.rs", "TravelSetting::vendor_default()"),
        "o 'advanced travel' usa a faixa 0.10..=3.30 mm com passo 0.005 e aceita o passo do "
        "modelo (--model-step); o comando magnético converte com a precisão do modelo "
        "(mm_to_counts/model.precision)",
    ),
    "V11": ("OUT_OF_SCOPE", None, "só existe no caminho de upgrade de firmware (DFU), que é recusado"),
    "V12": ("OUT_OF_SCOPE", None, "parser de version_str do upgrade de firmware (DFU), que é recusado"),
    "V13": (
        "COVERED",
        ("crates/epomaker-backup/src/model.rs", "pub fn validate_with"),
        "equivalente: validate_with(Strict) recusa id duplicado, perfil fora de faixa e contagem de "
        "slots errada; validate_with(PreserveAndSkip) mantém o que é válido, descarta a entrada e "
        "devolve ValidationReport.skipped com cada descarte (sanitized devolve o arquivo depurado); "
        "o encode continua estrito para arquivo depurado não ser gravado sem o relatório",
    ),
    "V14": ("OUT_OF_SCOPE", None, "gerador de efeito por IA na nuvem (aidshk.qmk.top); não temos sandbox de código"),
    "V15": (
        "OUT_OF_SCOPE",
        None,
        "só os blobs da nuvem chegam comprimidos sem tag; nosso contêiner é texto com magic e hash",
    ),
    "V16": (
        "COVERED",
        ("crates/epomaker-gui/src/local_save.rs", "pub fn unique_name"),
        "nome em colisão recebe sufixo (n+1) por unique_name, usado ao salvar e ao exportar o "
        "esquema; a cópia em disco continua create-only (localstore), então nada é sobrescrito",
    ),
}


# ---------------------------------------------------------------------------
# Leitura do nosso defaults.rs
# ---------------------------------------------------------------------------


def defaults_source() -> str:
    return DEFAULTS_RS.read_text(encoding="utf-8")


def listed_fields(source: str) -> dict[str, list[str]]:
    """`DEFAULT_FIELDS` como está no código, por id."""
    block_start = source.index("pub const DEFAULT_FIELDS")
    block = source[block_start:]
    out: dict[str, list[str]] = {}
    for set_id in DEFAULT_SET_TYPE:
        match = re.search(
            r'\(\s*"' + set_id + r'",\s*&\[(.*?)\],\s*\)',
            block,
            re.S,
        )
        if not match:
            out[set_id] = []
            continue
        out[set_id] = re.findall(r'"([^"]+)"', match.group(1))
    return out


def struct_fields(source: str) -> tuple[set[str], dict[str, set[str]]]:
    """Campos `pub x:` de qualquer struct, mais os apelidos de `serde(rename)`.

    `record.type` é `device_type` com `#[serde(rename = "type")]`: o nome do
    fornecedor tem de resolver para o campo Rust, não o contrário.
    """
    names: set[str] = set()
    aliases: dict[str, set[str]] = {}
    for block in re.findall(r"pub struct \w+ \{(.*?)\n\}", source, re.S):
        pending: str | None = None
        for line in block.splitlines():
            rename = re.search(r'rename\s*=\s*"([^"]+)"', line)
            if rename:
                pending = rename.group(1)
                continue
            field = re.search(r"pub (\w+):", line)
            if field:
                names.add(field.group(1))
                if pending:
                    aliases.setdefault(pending, set()).add(field.group(1))
                    pending = None
    return names, aliases


def block_of(source: str, key: str) -> str:
    """Bloco `key: Tipo { ... }` dentro de `FactoryDefaults::vendor()`."""
    start = source.index("pub fn vendor() -> Self {")
    body = source[start:]
    anchor = re.search(r"\n\s*" + re.escape(key) + r":\s*\w+\s*\{", body)
    if not anchor:
        return ""
    begin = anchor.end() - 1
    depth = 0
    for index in range(begin, len(body)):
        char = body[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return body[begin : index + 1]
    return ""


def defaults_verdicts() -> dict[str, tuple]:
    """Status de D01..D10 conferido contra defaults.rs."""
    source = defaults_source()
    listed = listed_fields(source)
    fields, aliases = struct_fields(source)
    verdicts: dict[str, tuple] = {}

    for set_id, expected in DEFAULT_EXPECTED.items():
        missing: list[str] = []
        block = block_of(source, DEFAULT_SET_TYPE[set_id])
        for path in expected:
            terminal = path.split(".")[-1]
            rust_names = {terminal} | aliases.get(terminal, set())
            if path not in listed.get(set_id, []):
                missing.append(path)
                continue
            if not (rust_names & fields):
                missing.append(path)
                continue
            # O terminal pode repetir dentro do conjunto (D06 tem três
            # `default:`); basta uma atribuição, e "com valor" exige que
            # alguma delas não seja `None` quando o fornecedor fixa o valor.
            assignments = re.findall(
                r"\b(?:" + "|".join(re.escape(name) for name in sorted(rust_names)) + r"):\s*([^,\n]+)",
                block,
            )
            if not assignments:
                missing.append(path)
                continue
            if f"{set_id}.{path}" not in DEFAULT_NO_VALUE and all(
                value.strip().startswith("None") for value in assignments
            ):
                missing.append(path)

        ours = ("crates/epomaker-backup/src/defaults.rs", "pub fn vendor")
        if missing:
            verdicts[set_id] = (
                "PARTIAL",
                ours,
                "campo(s) ausente(s) em defaults.rs: " + ", ".join(missing),
            )
        elif set_id == "D01":
            verdicts[set_id] = (
                "COVERED",
                ours,
                "campos conferidos em defaults.rs (contagem e forma do registro, exemplo HE108); "
                "as 1.288 linhas do catálogo vivem em epomaker-registry/data/inventory.json",
            )
        else:
            verdicts[set_id] = ("COVERED", ours, None)
    return verdicts


# ---------------------------------------------------------------------------
# Fonte + montagem das linhas
# ---------------------------------------------------------------------------


def vendor_source(entry: dict) -> str:
    evidence = entry.get("evidence") or []
    if not evidence:
        raise SystemExit(f"item sem evidência: {entry}")
    first = evidence[0]
    rel = f"re/vendor/app_v4/resources/app/{first['file']}"
    path = ROOT / rel
    if not path.is_file():
        raise SystemExit(f"fonte inexistente: {rel}")
    line = int(first["line"])
    total = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
    if line > total:
        raise SystemExit(f"fonte sem a linha {line}: {rel} tem {total}")
    return f"{rel}:{line}"


def row(item_id: str, layer: str, name: str, source: str, verdict) -> dict:
    status, ours_spec, reason = verdict
    ours = None
    if ours_spec is not None:
        ours, note = resolve(*ours_spec)
        if ours is None:
            # A agulha sumiu do nosso código: MISSING honesto, sem linha morta.
            status, reason = "MISSING", note
        elif note:
            reason = f"{reason}; {note}" if reason else note
    if status not in STATUSES:
        raise SystemExit(f"{item_id}: status fora do enum: {status}")
    if status in ("COVERED", "PARTIAL") and ours is None:
        raise SystemExit(f"{item_id}: {status} sem ours")
    if status in ("PARTIAL", "OUT_OF_SCOPE") and not reason:
        raise SystemExit(f"{item_id}: {status} sem reason")
    if status in ("MISSING", "OUT_OF_SCOPE") and ours is not None:
        raise SystemExit(f"{item_id}: {status} não deveria apontar código nosso")
    return {
        "id": item_id,
        "layer": layer,
        "name": name,
        "source": source,
        "ours": ours,
        "status": status,
        "reason": reason,
    }


def build() -> list[dict]:
    data = json.loads(INVENTORY.read_text(encoding="utf-8"))
    rows: list[dict] = []

    for entry in data["file_type_entries"]:
        ext = entry["ext"]
        verdict = FORMAT_VERDICT.get(ext)
        if verdict is None:
            raise SystemExit(f"tipo de arquivo sem veredito: {ext}")
        rows.append(row(f"format.{ext.lstrip('.')}", "format", ext, vendor_source(entry), verdict))

    for entry in data["persistence_entries"]:
        set_id = entry["id"]
        verdict = PERSIST_VERDICT.get(set_id)
        if verdict is None:
            raise SystemExit(f"persistência sem veredito: {set_id}")
        rows.append(
            row(
                f"persist.{set_id.lower()}",
                "persist",
                f"{entry['kind']}: {entry['location']}",
                vendor_source(entry),
                verdict,
            )
        )

    for entry in data["import_export_entries"]:
        set_id = entry["id"]
        verdict = IEDE_VERDICT.get(set_id)
        if verdict is None:
            raise SystemExit(f"canal sem veredito: {set_id}")
        rows.append(row(f"iede.{set_id.lower()}", "iede", entry["name"], vendor_source(entry), verdict))

    defaults = defaults_verdicts()
    for entry in data["default_entries"]:
        set_id = entry["id"]
        rows.append(
            row(
                f"default.{set_id.lower()}",
                "default",
                entry["area"],
                vendor_source(entry),
                defaults[set_id],
            )
        )

    for entry in data["validation_entries"]:
        set_id = entry["id"]
        verdict = SERIALVALID_VERDICT.get(set_id)
        if verdict is None:
            raise SystemExit(f"validação sem veredito: {set_id}")
        rows.append(row(f"serialvalid.{set_id.lower()}", "serialvalid", entry["rule"], vendor_source(entry), verdict))

    rows.sort(key=lambda item: item["id"])

    if len(rows) != 63:
        raise SystemExit(f"esperava 63 itens, montei {len(rows)}")
    ids = [item["id"] for item in rows]
    if len(set(ids)) != len(ids):
        raise SystemExit("id duplicado")
    return rows


def render(rows: list[dict]) -> str:
    return "".join(json.dumps(item, ensure_ascii=False) + "\n" for item in rows)


def main() -> int:
    rows = build()
    text = render(rows)
    if "--check" in sys.argv:
        on_disk = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if on_disk != text:
            print(f"DIVERGE: {OUT} não está regenerado", file=sys.stderr)
            return 1
        print(f"OK: {OUT} é o que o extrator gera ({len(rows)} linhas)")
        return 0

    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8")

    by_status: dict[str, int] = {}
    by_group: dict[str, dict[str, int]] = {}
    for item in rows:
        by_status[item["status"]] = by_status.get(item["status"], 0) + 1
        group = by_group.setdefault(item["layer"], {})
        group[item["status"]] = group.get(item["status"], 0) + 1
    print(f"{len(rows)} itens -> {OUT.relative_to(ROOT)}")
    print("por status:", ", ".join(f"{k} {by_status.get(k, 0)}" for k in STATUSES))
    for group, counts in by_group.items():
        parts = ", ".join(f"{k} {counts.get(k, 0)}" for k in STATUSES if counts.get(k))
        print(f"  {group:12} {sum(counts.values()):>2}  ({parts})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
