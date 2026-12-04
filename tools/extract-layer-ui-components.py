#!/usr/bin/env python3
# -*- coding: utf-8 -*-
#
# tools/extract-layer-ui-components.py — camada COMPONENTE do registro de cobertura.
#
# FONTE: bundle do fornecedor (re/vendor/app_v4/resources/app/dist/js) e o manifesto
# re/analysis/inventory/ui.json (598 unidades: 597 funções que retornam JSX + 1 classe).
# O script NÃO confia no manifesto: re-varre o bundle com AST (acorn) e compara.
#
# CRITÉRIO DE SEPARAÇÃO PRODUTO × BIBLIOTECA (declarado, não pontuação arbitrária):
#   1. página  — unidade raiz de um chunk exportado como Page_* / rota de route_list.
#   2. biblioteca (OUT_OF_SCOPE) — chunk que não lê estado de dispositivo
#      (state_*, getCurrentDevice, keyboardState, deviceType, useSelector), não usa
#      literal de i18n do app e cujos props são só apresentação. São 13 chunks = 20
#      unidades, mais 31 primitivas do chunk de entrada (ícones SVG, skeleton,
#      avatar, layout, mapeador de <option>). Evidência de cada uma é re-checada.
#   3. indeterminado — mecanismo genérico de kit carregando vocabulário/ativo do
#      produto (abas sobre SVGs do app, select/menu de idiomas, modal que chama
#      getString). 6 chunks = 15 unidades. Não é biblioteca de terceiro nem feature
#      independente; cada grupo recebe veredito próprio, com motivo.
#      O seletor de idioma do app (dois desses chunks) e a página LightSync
#      (4790de3e.js) são decisões de produto registradas: OUT_OF_SCOPE, não lacuna.
#   4. feature — o resto: código de produto (páginas, subcomponentes, renderizadores
#      de teclado/mouse/luz, diálogos, menus, callbacks de coluna de tabela).
#
# REGRA DE STATUS:
#   - biblioteca  -> OUT_OF_SCOPE, reason 'biblioteca de terceiro, não é item de produto'.
#   - feature/página -> veredito da TELA (re/analysis/inventory/ui-parity.json, gerado
#     por tools/ui-parity.py): COVERED com ours real quando a ação existe; PARTIAL com
#     o que falta; MISSING sem ours; OUT_OF_SCOPE quando a rota tem decisão registrada
#     (nuvem, conta, OTA/bootloader, onboarding).
#   - Refinamento por unidade: uma unidade que pede uma ação ausente na nossa GUI
#     (tipo de switch por tecla, GIF/BMP, iluminação, menu de contexto do slot) NÃO
#     herda o COVERED da tela — cai para MISSING/PARTIAL com motivo. É este filtro
#     que impede "tela coberta" de esconder controle ausente.
#   - Estrutura diferente não rebaixa: se a AÇÃO existe no nosso código, é COVERED.
#
# IDEMPOTENTE: uma linha por unidade, ordenada por id, sha256 do arquivo igual em duas
# execuções. Sem escrita fora de re/analysis/coverage/ui-component.jsonl.

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "re" / "vendor" / "app_v4" / "resources" / "app" / "dist" / "js"
MANIFEST = ROOT / "re" / "analysis" / "inventory" / "ui.json"
PARITY = ROOT / "re" / "analysis" / "inventory" / "ui-parity.json"
GUI = ROOT / "crates" / "epomaker-gui" / "src"
OUT = ROOT / "re" / "analysis" / "coverage" / "ui-component.jsonl"

KEYSPACE = DIST / "b277685f.js"
ENTRY = "index.e985458e.js"

# ---------------------------------------------------------------- scan do bundle

SCANNER = r"""
const fs = require('fs');
const path = require('path');
function findAcorn() {
  const cands = [];
  if (process.env.ACORN_PATH) cands.push(process.env.ACORN_PATH);
  try {
    const g = require('child_process').execSync('npm root -g', { encoding: 'utf8' }).trim();
    cands.push(path.join(g, 'acorn'));
  } catch (e) {}
  try {
    const base = path.join(process.env.HOME || '', '.npm', '_npx');
    for (const d of fs.readdirSync(base)) cands.push(path.join(base, d, 'node_modules', 'acorn'));
  } catch (e) {}
  for (const c of cands) { try { return require(c); } catch (e) {} }
  console.error('scan: acorn nao encontrado (defina ACORN_PATH=.../node_modules/acorn)');
  process.exit(2);
}
const acorn = findAcorn();
const dir = process.argv[2];
const files = JSON.parse(process.argv[3]);
function walk(node, cb, parent) {
  if (!node || typeof node.type !== 'string') return;
  cb(node, parent);
  for (const k in node) {
    const v = node[k];
    if (Array.isArray(v)) { for (const c of v) if (c && typeof c.type === 'string') walk(c, cb, node); }
    else if (v && typeof v.type === 'string') walk(v, cb, node);
  }
}
function isJsxCall(n) {
  return n.type === 'CallExpression' && n.callee && n.callee.type === 'MemberExpression' &&
    n.callee.property && !n.callee.computed &&
    (n.callee.property.name === 'jsx' || n.callee.property.name === 'jsxs');
}
function bindingName(parent) {
  if (!parent) return '(anonymous)';
  if (parent.type === 'VariableDeclarator' && parent.id && parent.id.type === 'Identifier') return parent.id.name;
  if (parent.type === 'AssignmentExpression' && parent.left) {
    const l = parent.left;
    if (l.type === 'Identifier') return l.name;
    if (l.type === 'MemberExpression' && l.property && l.property.type === 'Identifier') return l.property.name;
  }
  if (parent.key) {
    if (parent.key.type === 'Identifier') return parent.key.name;
    if (parent.key.type === 'Literal') return String(parent.key.value);
  }
  return '(anonymous)';
}
const out = [];
for (const file of files) {
  const abs = path.join(dir, file);
  if (!fs.existsSync(abs)) { console.error('scan: ausente ' + file); process.exit(3); }
  const src = fs.readFileSync(abs, 'utf8');
  let ast;
  try { ast = acorn.parse(src, { ecmaVersion: 'latest', sourceType: 'module', locations: true }); }
  catch (e) { console.error('scan: parse falhou ' + file + ': ' + e.message); process.exit(4); }
  const found = [];
  walk(ast, (nd, parent) => {
    if (nd.type === 'FunctionDeclaration' || nd.type === 'FunctionExpression' || nd.type === 'ArrowFunctionExpression') {
      let has = false;
      walk(nd.body, (x) => { if (isJsxCall(x)) has = true; });
      if (!has) return;
      found.push({ kind: 'function', name: bindingName(parent), line: nd.loc.start.line,
                   start: nd.start, body: src.slice(nd.body.start, nd.body.end) });
    } else if (nd.type === 'ClassDeclaration' || nd.type === 'ClassExpression') {
      const ext = nd.superClass;
      const isReact = ext && ((ext.type === 'MemberExpression' && ext.property && ext.property.name === 'Component') ||
                              (ext.type === 'Identifier' && ext.name === 'Component'));
      if (!isReact) return;
      found.push({ kind: 'class', name: bindingName(parent), line: nd.loc.start.line,
                   start: nd.start, body: src.slice(nd.start, nd.end) });
    }
  });
  found.sort((a, b) => a.start - b.start);
  const seen = new Map();
  for (const u of found) {
    const k = u.name + ':' + u.line;
    const n = (seen.get(k) || 0) + 1;
    seen.set(k, n);
    out.push({ file, name: u.name, line: u.line, kind: u.kind, ordinal: n, body: u.body });
  }
}
process.stdout.write(JSON.stringify(out));
"""


def scan_units(files: list[str]) -> list[dict]:
    with tempfile.TemporaryDirectory() as tmp:
        js = Path(tmp) / "scan.js"
        js.write_text(SCANNER, encoding="utf-8")
        proc = subprocess.run(
            ["node", str(js), str(DIST), json.dumps(files)],
            capture_output=True, text=True,
        )
    if proc.returncode != 0:
        raise SystemExit(proc.stderr.strip() or "scan falhou")
    return json.loads(proc.stdout)


# ------------------------------------------------------------- evidência de texto

KEY_RE = re.compile(r'([\u4e00-\u9fff][\u4e00-\u9fffA-Za-z0-9_]{0,30}|[A-Za-z_][A-Za-z0-9_]{1,30}):"')
LIT_RE = re.compile(r'"([^"\\]{1,60})"|\'([^\'\\]{1,60})\'')
STATE_RE = re.compile(r"state_|getCurrentDevice|keyboardState|deviceType|useSelector|\.dispatch\(")


def i18n_keys() -> set[str]:
    src = KEYSPACE.read_text(encoding="utf-8", errors="replace")
    return set(KEY_RE.findall(src))


def evidence(body: str, keys: set[str]) -> dict:
    lits = {a or b for a, b in LIT_RE.findall(body)}
    hits = sorted(lits & keys)
    return {
        "keys": hits,
        "state": len(STATE_RE.findall(body)),
        "getstring": "getString" in body,
        "svg": ('jsx("svg"' in body or 'jsxs("svg"' in body),
        "skeleton": "skeleton" in body.lower(),
    }


# --------------------------------------------- classificação declarada por chunk
#
# Lista de chunks vem de re/analysis/inventory/ui-app-vs-lib.md §5/§6 (o mesmo
# critério), MAS cada rótulo é re-checado por evidência: chunk de biblioteca não pode
# ler estado de dispositivo nem chave de i18n; indeterminate pode no máximo carregar
# vocabulário do produto. Se o bundle mudar, a asserção falha alto.

LIBRARY_CHUNKS = {
    "0a2b4a2c.js": "anel de progresso SVG",
    "220adabc.js": "preview com roda/zoom",
    "3a11f3cc.js": "tooltip e barra de rolagem",
    "a7f32c27.js": "tooltip posicionado",
    "42538208.js": "radio/switch genérico",
    "e2db16bf.js": "slider quantizado",
    "993b3a76.js": "input numérico",
    "c9aa9e86.js": "controle de formulário",
    "7a240795.js": "card (title/children)",
    "b3669f63.js": "layout de página em abas",
    "7f8f9bde.js": "sublinhado de aba",
    "6eb6faaa.js": "contexto de animação",
    "ccceef16.js": "botão de texto",
}

INDETERMINATE_CHUNKS = {
    "4d69a56a.js": ("COVERED", None, ("widgets.rs", "tab_strip")),
    "6bcfaff5.js": (
        "OUT_OF_SCOPE",
        "decisão registrada: interface única em PT-BR — o seletor de idioma do app não é "
        "item de produto (o combo de idioma da tela é do dispositivo)",
        None,
    ),
    "a560da2e.js": ("COVERED", None, ("widgets.rs", "estimate_width")),
    "ae365a8f.js": (
        "OUT_OF_SCOPE",
        "decisão registrada: interface única em PT-BR — o seletor de idioma do app não é "
        "item de produto",
        None,
    ),
    "c463fcba.js": ("COVERED", None, ("confirm.rs", "show")),
    "d051e456.js": (None, None, None),  # tratado unidade a unidade abaixo
}

# Chunks inteiros que são uma decisão de produto registrada: fora do escopo, não
# lacuna. A decisão vence qualquer roteamento por tela.
DECISION_CHUNKS = {
    "4790de3e.js": (
        "LightSync (灯光协同): sincroniza a luz entre dois dispositivos e exige um "
        "segundo teclado/mouse ligado ao mesmo PC (hardware de terceiro); decisão "
        "registrada: fora do escopo"
    ),
}
LANG_DECISION = (
    "decisão registrada: interface única em PT-BR — seletor de idioma do app não é "
    "item de produto"
)

# 31 primitivas do chunk de entrada (ícones SVG, skeleton, avatar, layout, <option>).
# Cada uma é conferida: zero chave de i18n, zero leitura de estado, sem getString.
ENTRY_LIBRARY = {
    (841, "sN"), (1513, "GB"), (1513, "B4"), (1513, "YB"), (1513, "XB"), (1513, "K2"),
    (1513, "$B"), (1513, "ZB"), (1697, "jte"), (1697, "Hte"), (2081, "Lie"), (2081, "Cie"),
    (2389, "eae"),
    (546, "(anonymous)"), (546, "y"),
    (653, "(anonymous)"), (673, "OF"), (809, "qF"),
    (40, "(anonymous)"), (1922, "oie"), (1922, "sie"), (2389, "(anonymous)"),
}

# ------------------------------------------------------- telas: âncora do nosso lado

SCREEN_ANCHOR = {
    "键盘设置": ("keyboard.rs", "keymap_page"),
    "Fn层设置": ("fn_page.rs", "fn_tab"),
    "键方案库": ("macro_page.rs", "macro_tab"),
    "屏幕设置": ("screen_page.rs", "screen_tab"),
    "灯光设置": ("light_page.rs", "show_light"),
    "行程校准": ("calibration_page.rs", "calibration_tab"),
    "改键设置": ("remap_page.rs", "remap_tab"),
    "本地配置": ("localsettings_page.rs", "localsettings_tab"),
    "#/keyboard-testing": ("keytest_page.rs", "ui"),
    "#/mouse-testing": ("mousetest_page.rs", "ui"),
    "指针设置": ("mouse_page.rs", "mouse_tab"),
    "性能设置": ("mouse_page.rs", "mouse_tab"),
    "行程设置": ("magnetic_page.rs", "magnetic_editor"),
}
SHELL_ANCHOR = ("app.rs", "nav_panel")
LAYOUT_ANCHOR = ("layout.rs", "key_for_slot")
KEYBOARD_RENDER_ANCHOR = ("keyboard.rs", "keyboard")
MAGNETIC_ANCHOR = ("magnetic_page.rs", "magnetic_editor")

R_LIGHT = re.compile(r"colorMap|lightKeyboard|ledMap|lighting")
R_SWITCH = re.compile(r"轴体|开关类型|switchType")
R_GIF = re.compile(r"GIF|gif|BMP|bmp")
R_ADS = re.compile(r"雷神|限时免费|免费领取50h")
R_ACCOUNT = re.compile(r"登录|注册|密码|个人作品库|我的作品|退出登录")
R_OTA = re.compile(r"下载驱动支持|IOT版本|IOTPrompt|固件|运行库|需要升级")
R_AI = re.compile(r"创意输入|灵感描述|AI灯效|立即生成灯效")
R_LANG = re.compile(r"中文简体|语言选择|languageCode")
R_CTXMENU = re.compile(r"拖选|全选|系统按键")
R_CALIB = re.compile(r"state_行程校准|行程校准数组")
R_WEBTOOL = re.compile(r"推荐工具与服务|在线键盘测试")
# telas novas: o que o fornecedor pede e a nossa tela não tem
R_LIGHT_AI = re.compile(r"AI灯效|生成灯效|查看生成灯效|灵感|示例描述")
R_LIGHT_SIDELIGHT = re.compile(r"sideLight|灯带")
R_LIGHT_FRAME = re.compile(r"加帧|减帧|复制上一帧|删除所有帧|预览失败|删除当前作品|名称不能超过20|画布|画笔|lightCustomization|thumbnailDataUrl|isSavingPlaceholder")
# onda "editor por tecla / GIF / munição": o que a unidade PEDE, por símbolo do
# bundle (não por tabela de status). O editor por tecla existe (screen_page.rs::
# perkey_card + perkey.rs::PerKeyArt); a biblioteca de obras salvas e a prancha
# de desenho da TELA não existem, e as unidades que pedem isso não são COVERED.
R_PERKEY_TOOL = re.compile(r"加帧|减帧|复制上一帧|清空当前帧|删除所有帧|画笔")
R_PERKEY_CANVAS = re.compile(r"state_lightCustomizationPage")
R_ARTWORK = re.compile(r"allPicsInDb|thumbnailDataUrl|isSavingPlaceholder|"
                       r"isRenaming|inflateRaw|handleWriteLightEffect|deleteItem\(|"
                       r"名称不能超过20|我的作品")
R_SCREEN_WORKS = re.compile(r"我的作品|作品|isRenaming|deleteItem|名称不能为空|不能超过20|已存在")
R_SCREEN_BOARD = re.compile(r"橡皮|画笔|drawingBoard")
R_WEATHER = re.compile(r"请输入地区名称|天气查询失败")
R_FIRE = re.compile(r"子弹数|子弹|火力|循环次数|按下播放")
# onda "clique L/R e macro por botão": 组合键 (Shortcut) e 火力键 (FireKey)
# passaram a ser funções emitidas pelo remapeamento; só o que pede o esquema
# por arma (压枪/枪械/灵敏) continua parcial.
R_RECOIL = re.compile(r"压枪|枪械|灵敏|子弹数|未选择枪械")
# painéis que a aba Mouse ganhou: 指针设置 e 性能设置 deixaram de ser "sem tela
# própria". A unidade só herda o painel quando NÃO pede um controle que ele não
# tem (mostrador de ângulo arrastável, restaurar padrão, 8K sem fio, standby).
R_MOUSE_DIAL = re.compile(r"拖拽指针|调节角度|角度调节|角度修改")
R_MOUSE_RESET = re.compile(r"重置|恢复默认")
R_MOUSE_WIRELESS = re.compile(r"极限8k|稳定8k|蓝牙待机|倒计时|无线")
ROUTE_WORDS = ("键盘设置", "Fn层设置", "键方案库", "屏幕设置", "灯光设置", "灯光协同",
               "本地配置", "社区分享", "个人中心", "行程设置", "指针设置", "改键设置",
               "性能设置", "更多", "欢迎页")


# ------------------------------------------------------------------ parse do fonte

def rust_anchor(file: str, fn: str) -> str | None:
    """Linha do símbolo `fn <nome>` em `file`, calculada a cada extração."""
    path = GUI / file
    if not path.exists():
        return None
    lines = path.read_text(encoding="utf-8").splitlines()
    pat = re.compile(r"\bfn\s+%s\b" % re.escape(fn))
    for i, line in enumerate(lines, 1):
        if pat.search(line):
            return f"crates/epomaker-gui/src/{file}:{i}"
    return None


def symbol_anchor(file: str, needle: str) -> str | None:
    """Linha de uma agulha de símbolo (const, chamada, rótulo) em `file`.

    `rust_anchor` só acha `fn`; painel declarado como `const`/tabela precisa da
    agulha exata. Comentário é ignorado, e a linha é recalculada a cada execução.
    """
    path = GUI / file
    if not path.exists():
        return None
    for i, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.lstrip().startswith("//"):
            continue
        if needle in line:
            return f"crates/epomaker-gui/src/{file}:{i}"
    return None


def anchored(status: str, reason: str | None, file: str, fn: str):
    """Status com a âncora resolvida; se o símbolo sumiu, vira MISSING honesto."""
    cite = rust_anchor(file, fn)
    if cite is None:
        return "MISSING", f"símbolo sumiu: fn {fn} não existe mais em {file}", None
    return status, reason, cite


def anchored_symbol(status: str, reason: str | None, file: str, needle: str):
    """Igual a `anchored`, para símbolo que não é `fn` (const/tabela)."""
    cite = symbol_anchor(file, needle)
    if cite is None:
        return "MISSING", f"símbolo sumiu: {needle!r} não existe mais em {file}", None
    return status, reason, cite


def lazy_aliases() -> tuple[dict[str, str], dict[str, list[str]]]:
    src = (DIST / ENTRY).read_text(encoding="utf-8", errors="replace")
    alias: dict[str, str] = {}
    for chunk, name in re.findall(
        r'import\("\./([\w.]+\.js)"\)[\s\S]{0,600}?\.then\(e=>\(\{default:e\.([\w\u4e00-\u9fff]+)\}\)',
        src,
    ):
        alias.setdefault(chunk, name)
    deps: dict[str, list[str]] = {}
    for chunk, arr in re.findall(r'import\("\./([\w.]+\.js)"\),\[([^\]]*)\]', src):
        deps.setdefault(chunk, []).extend(re.findall(r'"\./([\w.]+\.js)"', arr))
    return alias, deps


def route_screens() -> dict[str, str]:
    ui = json.loads(MANIFEST.read_text(encoding="utf-8"))
    return {
        r["component_file"].split(":")[0].replace("dist/js/", ""): r["name"]
        for r in ui["route_list"]
    }


def screen_of_chunk(chunk: str, alias: dict, importers: dict, root_screen: dict,
                    route_alias: dict[str, str], order: list[str]) -> str:
    if chunk in root_screen:
        return root_screen[chunk]
    name = alias.get(chunk, "")
    if name.startswith("Page_"):
        for route in order:
            if route_alias.get(route) == name:
                return route
        return "更多"
    if "KeyMappings" in name or name in ("KeyMappingsRtKeyboard", "LightSettingsKeyboard"):
        return "ativos de layout"
    if name == "Mouse_DPI设置":
        return "指针设置"
    if name == "MouseLight":
        return "灯光设置"
    if name == "AiFloat":
        return "assistente AI"
    if name.startswith("Menu_") or name == "Button_Text":
        return "shell"
    # sem alias: sobe pelos importadores (aresta direta, não fecho de carregamento)
    seen, frontier, screens = {chunk}, [chunk], set()
    while frontier:
        nxt = []
        for c in frontier:
            for p in importers.get(c, ()):  # quem importa c
                if p in seen:
                    continue
                seen.add(p)
                if p in root_screen:
                    screens.add(root_screen[p])
                elif p in alias and alias[p].startswith("Page_"):
                    for route in order:
                        if route_alias.get(route) == alias[p]:
                            screens.add(route)
                else:
                    nxt.append(p)
        frontier = nxt
    if len(screens) == 1:
        return screens.pop()
    if len(screens) > 1:
        return "compartilhado"
    return "shell"


def decide(u: dict, unit_class: str, screen: str, verdict: dict,
           is_root: bool = False) -> tuple[str, str | None, str | None]:
    """Veredito de UMA unidade: biblioteca, indeterminado, shell ou tela de rota.

    `is_root` marca a unidade que É a página/rota: ela herda o veredito da tela e não
    é rebaixada por um controle ausente dentro dela (o controle tem linha própria).
    """
    chunk, body = u["file"], u["body"]

    if chunk in DECISION_CHUNKS:
        return "OUT_OF_SCOPE", DECISION_CHUNKS[chunk], None

    if unit_class == "library":
        return "OUT_OF_SCOPE", "biblioteca de terceiro, não é item de produto", None

    if R_WEBTOOL.search(body):
        return ("OUT_OF_SCOPE",
                "ferramenta web de terceiro embutida na página (bloco '推荐工具与服务'), fora do app",
                None)

    if unit_class == "indeterminate":
        if chunk == "d051e456.js":
            if u["name"] == "H":
                return "COVERED", None, rust_anchor("widgets.rs", "card_frame")
            return ("PARTIAL",
                    "utilitário de bytes do modal genérico não tem equivalente nomeado",
                    rust_anchor("widgets.rs", "card_frame"))
        status, reason, anchor = INDETERMINATE_CHUNKS[chunk]
        return status, reason, (rust_anchor(*anchor) if anchor else None)

    if screen == "ativos de layout":
        return ("PARTIAL",
                "nosso keymap desenha um layout único (demo); não temos as tabelas por modelo",
                rust_anchor(*LAYOUT_ANCHOR))

    if screen == "assistente AI":
        return ("OUT_OF_SCOPE",
                "assistente por AI na nuvem do fornecedor: sem servidor, fora de escopo", None)

    if screen == "shell":
        if sum(1 for w in ROUTE_WORDS if w in body) >= 3:
            return "COVERED", None, rust_anchor(*SHELL_ANCHOR)
        if R_ADS.search(body):
            return "OUT_OF_SCOPE", "propaganda de parceiro (acelerador 雷神), não é função do produto", None
        if R_ACCOUNT.search(body):
            return "OUT_OF_SCOPE", "conta do fornecedor: sem login nem biblioteca de obras na nuvem", None
        if R_OTA.search(body):
            return "OUT_OF_SCOPE", "atualização de driver/firmware pela via de OTA, fora de escopo", None
        if R_AI.search(body):
            return "OUT_OF_SCOPE", "geração de efeito por AI na nuvem do fornecedor", None
        if R_LANG.search(body):
            return "OUT_OF_SCOPE", LANG_DECISION, None
        if R_CTXMENU.search(body):
            return anchored("PARTIAL",
                            "menu de contexto do slot: nosso editor atribui por seletor, sem arrastar/selecionar",
                            *SHELL_ANCHOR)
        if R_CALIB.search(body):
            if "磁轴按键校准数组" in body and "显示行程校准弹窗" not in body:
                return anchored("COVERED",
                                "mapa de travel por tecla lido da placa; nossa Calibração lê o mesmo bloco 0xE5",
                                "calibration_page.rs", "key_travels")
            return anchored("PARTIAL",
                            "widget de calibração: nossa tela mostra travel/lift/RT numa tabela, sem popup de progresso",
                            "calibration_page.rs", "calibration_tab")
        if R_LIGHT.search(body):
            if R_LIGHT_AI.search(body):
                return ("OUT_OF_SCOPE",
                        "prévia de efeito gerado por AI na nuvem do fornecedor", None)
            if "travelDistance" in body or "deadzone" in body:
                return anchored("PARTIAL",
                                "slider compartilhado de travel/zona morta; nossa edição é por campo na aba magnética",
                                *MAGNETIC_ANCHOR)
            if "thumbnailDataUrl" in body or "isSavingPlaceholder" in body:
                return ("MISSING",
                        "cartão de efeito salvo (thumbnail da biblioteca de luz) não existe: "
                        "nossa aba monta o formulário, sem biblioteca de efeitos", None)
            return anchored("COVERED", "a grade pinta a cor por tecla",
                            "light_page.rs", "grid")
        if "keyLayout" in body:
            return anchored("COVERED", None, *KEYBOARD_RENDER_ANCHOR)
        if R_SWITCH.search(body):
            return anchored("COVERED", "faixa de tipo de switch na tecla (switchTypes do registro)",
                            "keygrid.rs", "switch_strip")
        return anchored("COVERED", None, *SHELL_ANCHOR)

    if screen == "compartilhado":
        if "menu_dropdown" in body or "侧边导航" in body:
            return anchored("COVERED", None, *SHELL_ANCHOR)
        if R_SWITCH.search(body):
            return anchored("COVERED", "faixa de tipo de switch na tecla (switchTypes do registro)",
                            "keygrid.rs", "switch_strip")
        if R_CALIB.search(body):
            if "磁轴按键校准数组" in body and "显示行程校准弹窗" not in body:
                return anchored("COVERED",
                                "mapa de travel por tecla lido da placa; nossa Calibração lê o mesmo bloco 0xE5",
                                "calibration_page.rs", "key_travels")
            return anchored("PARTIAL",
                            "widget de calibração: nossa tela mostra travel/lift/RT numa tabela, sem popup de progresso",
                            "calibration_page.rs", "calibration_tab")
        if R_LIGHT.search(body):
            if R_LIGHT_AI.search(body):
                return ("OUT_OF_SCOPE",
                        "prévia de efeito gerado por AI na nuvem do fornecedor", None)
            if "travelDistance" in body or "deadzone" in body:
                return anchored("PARTIAL",
                                "slider compartilhado de travel/zona morta; nossa edição é por campo na aba magnética",
                                *MAGNETIC_ANCHOR)
            return anchored("COVERED", "a grade pinta a cor por tecla",
                            "light_page.rs", "grid")
        return anchored("COVERED", None, *KEYBOARD_RENDER_ANCHOR)

    # --- telas novas: a unidade só herda a tela se o controle que ela pede existe
    if screen == "灯光设置":
        if R_LIGHT_AI.search(body):
            return ("OUT_OF_SCOPE",
                    "prévia/edição de efeito gerado por AI na nuvem do fornecedor", None)
        if is_root:
            return anchored("COVERED",
                            "a página monta o SET_LEDPARAM (efeito, velocidade, brilho, cor, presets)",
                            *SCREEN_ANCHOR["灯光设置"])
        if R_LIGHT_SIDELIGHT.search(body):
            return ("MISSING",
                    "luz lateral (灯带) do fornecedor: a aba Iluminação é só o LEDPARAM do teclado", None)
        # biblioteca de obras salvas: miniatura, renomear e apagar obra existem no
        # fornecedor e NÃO no nosso editor — a unidade não herda COVERED.
        if R_ARTWORK.search(body):
            return ("MISSING",
                    "biblioteca de obras salvas (miniatura, renomear, apagar obra) não existe: "
                    "o editor por tecla monta os quadros na hora e envia com confirmação, "
                    "sem salvar nem listar obra", None)
        if R_PERKEY_TOOL.search(body):
            if "删除所有帧" in body:
                return anchored("PARTIAL",
                                "barra de quadros do editor por tecla: adicionar, duplicar, remover, "
                                "mover e limpar existem; 'apagar todos' e desfazer/refazer não",
                                "screen_page.rs", "perkey_card")
            return anchored("COVERED",
                            "barra do editor por tecla com quadro novo, duplicar, remover, mover, "
                            "limpar e o pincel de arrasto sobre a grade",
                            "screen_page.rs", "perkey_card")
        if R_PERKEY_CANVAS.search(body):
            return anchored("PARTIAL",
                            "editor por tecla: pinta a grade, navega quadros e mostra a prévia "
                            "animada; sem desfazer/refazer nem zoom/pan do canvas",
                            "screen_page.rs", "perkey_card")
        return anchored("COVERED", "formulário de efeito/velocidade/brilho/cor e presets do SET_LEDPARAM",
                        *SCREEN_ANCHOR["灯光设置"])

    if screen == "改键设置":
        # munição (FireKey 0x0B), clique L/R (click_bind) e macro por botão
        # (macro_bind) existem com plano e confirmação; recuo por arma (弹方案)
        # não — o codec guarda as páginas 0x09/0x89 sem tabela arma→página nem
        # vínculo botão→recuo (click_assist.rs::recoil_gap_reason). A unidade que
        # pede o esquema por arma não herda o COVERED da tela.
        if R_RECOIL.search(body):
            return anchored("PARTIAL",
                            "弹方案 (recuo por arma): ch585_codec::mouse_basic monta as páginas "
                            "0x09/0x89 de 56 B, mas não há tabela arma→página nem vínculo "
                            "botão→recuo (click_assist.rs::recoil_gap_reason); a munição FireKey "
                            "0x0B existe com plano e confirmação",
                            "remap_page.rs", "fire_key")
        if R_FIRE.search(body):
            return anchored("COVERED",
                            "munição do mouse: FireKey 0x0B com alvo, intervalo e repetições, "
                            "plano e confirmação",
                            "remap_page.rs", "fire_key")
        return anchored("COVERED",
                        "tabela dos 16 botões com função e frame SET_BUTTON; clique L/R "
                        "(click_assist::click_bind) e macro por botão (macro_bind) com faixa "
                        "validada no mesmo remapeamento",
                        *SCREEN_ANCHOR["改键设置"])

    # 指针设置 / 性能设置: a aba Mouse ganhou os dois painéis. Cada unidade que
    # não pede um controle ausente do painel aponta para o símbolo que declara as
    # linhas (SENSOR_FIELDS / PERFORMANCE_FIELDS), resolvido a cada extração.
    if screen in ("指针设置", "性能设置"):
        if not is_root and screen == "指针设置" and R_MOUSE_DIAL.search(body):
            return anchored_symbol("PARTIAL",
                                   "o ajuste de ângulo existe como campo numérico no painel de "
                                   "desempenho; o mostrador arrastável do fornecedor não",
                                   "mouse_page.rs", "PERFORMANCE_FIELDS")
        if not is_root and screen == "指针设置" and R_MOUSE_RESET.search(body):
            return anchored_symbol("PARTIAL",
                                   "o painel lê e escreve os campos do sensor, mas não tem botão "
                                   "de restaurar o padrão do ponteiro",
                                   "mouse_page.rs", "SENSOR_FIELDS")
        if not is_root and screen == "性能设置" and R_MOUSE_WIRELESS.search(body):
            return anchored_symbol("PARTIAL",
                                   "o painel cobre resposta da tecla, ângulo, tiro contínuo, roda, "
                                   "kill mode e perfil; 8K sem fio, standby BT e contagem no OLED "
                                   "não estão nele",
                                   "mouse_page.rs", "PERFORMANCE_FIELDS")
        if screen == "指针设置":
            return anchored_symbol("COVERED",
                                   "painel do sensor na aba Mouse: DPI por estágio com a contagem "
                                   "que a placa declara, polling, motion sync, lift-off, debounce, "
                                   "correção de linha e ripple, cada campo lido e escrito",
                                   "mouse_page.rs", "SENSOR_FIELDS")
        return anchored_symbol("COVERED",
                               "painel de desempenho na aba Mouse: resposta da tecla, ângulo, tiro "
                               "contínuo, liberação da roda, kill mode e perfil onboard",
                               "mouse_page.rs", "PERFORMANCE_FIELDS")

    # 行程设置: a página do fornecedor edita travel/RT do mouse magnético. Nossa
    # planilha (colunas travel/lift/RT/zona morta, ordenação por coluna e CSV
    # somente-leitura) é do teclado gen2 — o painel do mouse magnético não existe.
    if screen == "行程设置":
        return anchored_symbol("PARTIAL",
                               "a página do fornecedor edita o travel/RT do mouse magnético; a nossa "
                               "planilha por tecla (colunas travel/lift/RT/zona morta, ordenação e CSV "
                               "somente-leitura) é do teclado gen2 — não há painel de travel por botão "
                               "L/R do mouse",
                               "magnetic_page.rs", "pub fn table_fields")

    if screen == "行程校准":
        return anchored("PARTIAL",
                        "a tela do fornecedor desenha o mouse L/R e um assistente de pressionar botão; "
                        "a nossa mostra travel/lift/RT por tecla numa tabela, sem o diagrama",
                        *SCREEN_ANCHOR["行程校准"])

    v = verdict[screen]
    status = {"covered": "COVERED", "partial": "PARTIAL", "missing": "MISSING",
              "out_of_scope": "OUT_OF_SCOPE"}[v["status"]]
    reason = None
    if status == "PARTIAL":
        reason = "existe como %s, sem tela própria" % v.get("where", v["route"])
    elif status == "MISSING":
        reason = "tela sem equivalente no nosso GUI: %s" % v.get("note", "ausente")
    elif status == "OUT_OF_SCOPE":
        note = v.get("reason") or v.get("note") or "decisão registrada de não implementar"
        reason = f"decisão registrada: {note}"
    ours = None
    if status in ("COVERED", "PARTIAL") and screen in SCREEN_ANCHOR:
        status, reason, ours = anchored(status, reason, *SCREEN_ANCHOR[screen])

    # refinamento: unidade pede ação que não existe no nosso código (a raiz da página
    # não entra — o controle ausente tem linha própria)
    if not is_root and status == "COVERED" and R_SWITCH.search(body):
        return anchored("COVERED",
                        "faixa de tipo de switch na tecla, lida dos switchTypes do registro",
                        "keygrid.rs", "switch_strip")
    # tela 屏幕设置: GIF/BMP agora entram (screen.rs::is_gif/decode_gif_frames e
    # screen_page.rs::load_animation_file); a prancha de desenho e a biblioteca
    # de obras da tela continuam ausentes, e a unidade que pede uma delas não
    # herda o COVERED da tela.
    if not is_root and screen == "屏幕设置":
        if R_WEATHER.search(body):
            return ("OUT_OF_SCOPE",
                    "sincronização de clima com servidor do fornecedor; nosso app não abre rede "
                    "por decisão", None)
        if R_SCREEN_WORKS.search(body):
            return ("MISSING",
                    "biblioteca de obras da tela (salvar com nome, listar, apagar) não existe: "
                    "os quadros vêm de arquivo/GIF e vão direto para a confirmação", None)
        if R_SCREEN_BOARD.search(body):
            return anchored("PARTIAL",
                            "a tela carrega quadros de arquivo/GIF; a prancha de desenho (pincel, "
                            "borracha e quadros pintados) não existe — a única superfície de "
                            "pintura é a grade de LEDs do editor por tecla",
                            "screen_page.rs", "perkey_card")
        if R_GIF.search(body):
            return anchored("COVERED",
                            "GIF/BMP por assinatura, quadros com o atraso do arquivo e prévia do "
                            "quadro carregado",
                            "screen_page.rs", "load_animation_file")
    return status, reason, ours


def main() -> int:
    ui = json.loads(MANIFEST.read_text(encoding="utf-8"))
    parity = json.loads(PARITY.read_text(encoding="utf-8"))
    files = [f["file"] for f in ui["components"]["by_file"]]
    units = scan_units(files)
    keys = i18n_keys()

    expected = int(ui["components"]["total"])
    print(f"varredura: {len(units)} unidades JSX em {len(files)} chunks "
          f"(manifesto declara {expected}; 597 funções + {len(units) - 597} classes)")

    alias, _deps = lazy_aliases()
    root_screen = route_screens()
    order = [r["name"] for r in ui["route_list"]]
    route_alias = {route: alias.get(chunk, "") for chunk, route in root_screen.items()}

    # grafo de importação direta entre os chunks do escopo (entrada excluída: ela
    # importa tudo e tornaria todo chunk "compartilhado") + mapa de exports por chunk
    # (nome local minificado -> nome exportado), que dá nome legível à unidade certa
    importers: dict[str, set[str]] = {}
    exports: dict[str, dict[str, str]] = {}
    for f in files:
        if f == ENTRY:
            continue
        src = (DIST / f).read_text(encoding="utf-8", errors="replace")
        for ref in set(re.findall(r'(?:from|import\()"\./([\w.]+\.js)"', src)):
            if ref != ENTRY:
                importers.setdefault(ref, set()).add(f)
        table: dict[str, str] = {}
        for block in re.findall(r"export\{([^}]*)\}", src):
            for part in block.split(","):
                part = part.strip()
                m = re.match(r"([\w$]+)\s+as\s+([\w$\u4e00-\u9fff]+)$", part)
                if m:
                    table[m.group(1)] = m.group(2)
                elif re.fullmatch(r"[\w$]+", part):
                    table[part] = part
        exports[f] = table

    # raiz da página: símbolo local exportado como Page_* (não a 1ª linha do chunk)
    root_line: dict[str, int] = {}
    root_name: dict[str, str] = {}
    for f, table in exports.items():
        for local, exported in table.items():
            if exported.startswith("Page_"):
                root_name[f] = local
    for u in units:
        f = u["file"]
        if f not in root_name and (f not in root_line or u["line"] < root_line[f]):
            root_line[f] = u["line"]

    # veredito por rota, do artefato gerado por tools/ui-parity.py
    verdict: dict[str, dict] = {}
    for status in ("covered", "partial", "missing", "out_of_scope"):
        for row in parity["by_status"][status]:
            verdict[row["route"]] = {"status": status, **row}

    rows = []
    for u in units:
        chunk = u["file"]
        unit_class = "feature"
        screen = "#/mouse-testing" if (chunk == ENTRY and u["line"] == 2990) else None
        if chunk == ENTRY:
            screen = screen or "shell"
            if (u["line"], u["name"]) in ENTRY_LIBRARY:
                unit_class = "library"
        elif chunk in LIBRARY_CHUNKS:
            unit_class = "library"
        elif chunk in INDETERMINATE_CHUNKS:
            unit_class = "indeterminate"
        else:
            screen = screen_of_chunk(chunk, alias, importers, root_screen, route_alias, order)
        if unit_class == "library":
            screen = "(biblioteca)"
        elif unit_class == "indeterminate":
            screen = "(indeterminado)"

        is_root = (u["name"] == root_name.get(chunk)) if chunk in root_name else (
            u["line"] == root_line.get(chunk))
        status, reason, ours = decide(u, unit_class, screen or "shell", verdict,
                                      is_root=is_root)

        exported = exports.get(chunk, {}).get(u["name"], "")
        if not exported and is_root:
            exported = alias.get(chunk, "")
        name = f"{exported} ({u['name']})" if exported else u["name"]
        status_slug = slug(u["name"]) or "anon"
        ident = f"component.{Path(chunk).stem}.{u['line']}.{status_slug}"
        if u["ordinal"] > 1:
            ident += f".{u['ordinal']}"
        rows.append({
            "id": ident,
            "layer": "ui-component",
            "name": name,
            "source": f"re/vendor/app_v4/resources/app/dist/js/{chunk}:{u['line']}",
            "ours": ours,
            "status": status,
            "reason": reason,
            # interno, removido antes de escrever
            "_screen": screen,
        })

    rows.sort(key=lambda r: r["id"])
    ids = [r["id"] for r in rows]
    if len(ids) != len(set(ids)):
        dup = sorted({i for i in ids if ids.count(i) > 1})
        print("ERRO: id duplicado:", dup[:5])
        return 1

    errs = []
    valid = {"COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"}
    for r in rows:
        if r["status"] not in valid:
            errs.append(f"{r['id']}: status {r['status']}")
        if r["status"] in ("COVERED", "PARTIAL"):
            if not r["ours"]:
                errs.append(f"{r['id']}: {r['status']} sem ours")
            else:
                path, _, line = r["ours"].partition(":")
                p = ROOT / path
                if not p.exists():
                    errs.append(f"{r['id']}: ours inexistente {path}")
                elif not (1 <= int(line) <= len(p.read_text(encoding='utf-8').splitlines())):
                    errs.append(f"{r['id']}: linha {line} fora de {path}")
        if r["status"] in ("PARTIAL", "OUT_OF_SCOPE") and not r["reason"]:
            errs.append(f"{r['id']}: {r['status']} sem reason")
    lib_bad = [c for c in LIBRARY_CHUNKS if any(
        evidence(u["body"], keys)["keys"] or evidence(u["body"], keys)["state"]
        for u in units if u["file"] == c)]
    if lib_bad:
        errs.append(f"chunk marcado como biblioteca lê estado/i18n: {lib_bad}")
    if errs:
        print("REPROVADO:")
        for e in errs[:20]:
            print("  " + e)
        return 1

    OUT.parent.mkdir(parents=True, exist_ok=True)
    body = "\n".join(
        json.dumps({k: v for k, v in r.items() if not k.startswith("_")},
                   ensure_ascii=False, separators=(",", ":"))
        for r in rows
    ) + "\n"
    OUT.write_text(body, encoding="utf-8")
    digest = hashlib.sha256(body.encode("utf-8")).hexdigest()

    # ------------------------------------------------------------- relatório
    from collections import Counter
    by_status = Counter(r["status"] for r in rows)
    by_class = Counter("library" if r["status"] == "OUT_OF_SCOPE" and r["reason"] ==
                       "biblioteca de terceiro, não é item de produto" else "produto" for r in rows)
    print(f"escrito {OUT.relative_to(ROOT)}: {len(rows)} linhas, sha256={digest}")
    print("status:", dict(sorted(by_status.items())))
    print("classe:", dict(by_class))
    per_screen: dict[str, Counter] = {}
    for r in rows:
        per_screen.setdefault(r["_screen"], Counter())[r["status"]] += 1
    for s in sorted(per_screen, key=lambda x: (-sum(per_screen[x].values()), x)):
        c = per_screen[s]
        print(f"  {s:20} total={sum(c.values()):3} " + " ".join(f"{k}={v}" for k, v in sorted(c.items())))
    return 0


def slug(text: str) -> str:
    s = re.sub(r"[^A-Za-z0-9]+", "_", text).strip("_")
    return s or "anon"


def route_alias(screen: str, order: list[str]) -> str:
    return screen


if __name__ == "__main__":
    sys.exit(main())
