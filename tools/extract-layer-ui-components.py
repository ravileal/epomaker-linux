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
#   - O editor de remapeamento (改键设置) e o seletor de keycodes não herdam o
#     veredito da tela: cada unidade tem veredito declarado em REMAP_UNITS /
#     KEYCODE_UNITS, com agulha de evidência no corpo e âncora resolvida no nosso
#     código a cada extração.
#   - O editor de layout (ativos de layout, 25 unidades) não herda mais "temos um
#     layout só": cada `Keyboard_*_KeyMappings_RT` é casado por nome com a tabela
#     de layout_builtin.rs e medido nome a nome contra o mapa do fornecedor
#     (LAYOUT_UNITS cobre as 8 peças compartilhadas).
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
LAYOUT_BUILTIN = "layout_builtin.rs"

# ------------------------------------------- ativos de layout: as 25 unidades
#
# 17 componentes `Keyboard_*_KeyMappings_RT` (um por modelo) + 8 peças
# compartilhadas: o canvas genérico `KeyMappingsRtKeyboard` (8ed55dcb.js, 3) e o
# preview de iluminação `LightSettingsKeyboard` (edf718cb.js, 5). O vínculo de
# cada tabela é medido nos DOIS lados, não declarado: os nomes de tecla que o
# componente do fornecedor publica no estado `default` do seu mapa
# `id:{default:{…}}` e os caps + `absent` que layout_builtin.rs desenha. Nome do
# fornecedor sem cap e sem `absent` reprova a extração (main), em vez de virar
# COVERED por herança da vizinha. As 8 peças compartilhadas têm veredito próprio
# com agulha `ev` no corpo, como WAVE_UNITS.
LAYOUT_UNITS: dict[tuple[str, int, str, int], dict] = {
    # canvas genérico: cap por tecla, canvas que percorre a tabela, conteúdo
    ("8ed55dcb.js", 2, "ke", 1): {
        "ev": "KnobRectLeft_KeyMappings_RT",
        "status": "PARTIAL",
        "reason": "peça por tecla do canvas: o cap vem da tabela e é redesenhado "
                  "com legenda e estado (keygrid::draw_key); as três zonas de knob "
                  "do fornecedor (esquerda/meio/direita, cada uma com keycode "
                  "próprio) não existem — nosso knob é controle do firmware, sem "
                  "slot de tecla",
        "anchor": ("fn", "keygrid.rs", "draw_key"),
    },
    ("8ed55dcb.js", 2, "Te", 1): {
        "ev": "shouldSwitchBeDisplayed",
        "status": "PARTIAL",
        "reason": "canvas que percorre a tabela inteira: desenhamos cada tecla com "
                  "legenda, Fn, estados e tipo de switch no hover "
                  "(keyboard.rs::keyboard, seletor em canvas_controls); o cap do "
                  "fornecedor ainda imprime cor por tipo de switch e os números de "
                  "travel/RT por tecla, que a nossa grade não pinta no cap",
        "anchor": ("fn", "keyboard.rs", "keyboard"),
    },
    ("8ed55dcb.js", 2, "(anonymous)", 1): {
        "ev": "knobKeyCodes",
        "status": "PARTIAL",
        "reason": "conteúdo por tecla (legenda, cor do switch, travel/RT, índice do "
                  "knob): legenda e estado existem em keyboard.rs::keyboard; a cor "
                  "por tipo no cap e os números de travel/RT por tecla não são "
                  "impressos, e o knob não tem índice de tecla",
        "anchor": ("fn", "keyboard.rs", "keyboard"),
    },
    # preview de iluminação: retângulo por tecla, canvas, grupo por estado,
    # cartão por tecla, alvo de clique
    ("edf718cb.js", 1, "N", 1): {
        "ev": "lightSettingsKeyShadow",
        "status": "COVERED",
        "reason": "retângulo por tecla do preview: a grade pinta a cor do rascunho "
                  "sobre cada cap e mostra a legenda (light_page.rs::grid)",
        "anchor": ("fn", "light_page.rs", "grid"),
    },
    ("edf718cb.js", 1, "O", 1): {
        "ev": "lightSettingsKeyboardSvg",
        "status": "PARTIAL",
        "reason": "canvas do preview com o SVG publicado para o app e clique por "
                  "tecla: nossa grade pinta e aceita clique por tecla, mas sobre a "
                  "geometria fixa do HE65 V2 (keygrid::KEYS), não sobre a tabela do "
                  "modelo; sem preview ao vivo do efeito — não há mapa tecla→LED",
        "anchor": ("fn", "light_page.rs", "grid"),
    },
    ("edf718cb.js", 1, "(anonymous)", 1): {
        "ev": ".map(n=>o.jsx(N,{keyCode:n",
        "status": "OUT_OF_SCOPE",
        "reason": "editor de estados do preview (default/hover/current/current_hover): "
                  "o componente do fornecedor empilha cópias do mesmo desenho e o "
                  "extrator lê só o primeiro estado (layout_builtin.rs, regra 1); não "
                  "existe keycode nem opcode por estado, então o editor não teria o que "
                  "gravar — ausência declarada em sysmenu::PREVIEW_STATES_ABSENT, não "
                  "uma camada que falta",
        "anchor": ("sym", "sysmenu.rs", "PREVIEW_STATES_ABSENT"),
    },
    ("edf718cb.js", 1, "(anonymous)", 2): {
        "ev": "o.jsx(N,{keyCode:n,keyLayout:e[n]",
        "status": "OUT_OF_SCOPE",
        "reason": "cartão por tecla ligado ao estado visível (visibleStatus): o mesmo "
                  "caso do grupo por estado — não há dado por estado para gravar (nem "
                  "keycode nem opcode), e a grade pinta a tecla direto; a ausência é a "
                  "decisão registrada em sysmenu::PREVIEW_STATES_ABSENT",
        "anchor": ("sym", "sysmenu.rs", "PREVIEW_STATES_ABSENT"),
    },
    ("edf718cb.js", 1, "(anonymous)", 3): {
        "ev": "onMouseEnter",
        "status": "COVERED",
        "reason": "alvo de clique invisível sobre cada tecla (hover e seleção): a "
                  "grade responde por tecla, com clique e seleção múltipla",
        "anchor": ("fn", "light_page.rs", "grid"),
    },
}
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
# passaram a ser funções emitidas pelo remapeamento. O esquema por arma
# (弹方案) deixou de ser lacuna: tem aba própria (aba Recuo) e as unidades do
# chunk do remapeamento são medidas uma a uma em REMAP_UNITS; este regex só
# alcança unidade de outro chunk que peça o controle dentro do remapeamento.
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

# --------------------------------------- editor de remapeamento: unidade a unidade
#
# 改键设置 (chunk 57ab9305.js, export `Mouse_改键设置`) é uma página com cinco abas:
# 组合键 (qe) · 键方案 (Je) · 弹方案 (Te) · 功能 (Ze) · 其他 (Ee). Cada unidade é
# medida pelo que ela PEDE, com três dados declarados:
#
#   ev     — agulha que tem de existir no corpo da unidade. Se o bundle mudar e a
#            unidade sumir/for outra, a extração reprova (main confere a tabela
#            contra a varredura) em vez de herdar o veredito da vizinha.
#   anchor — (fn|sym, arquivo, símbolo) do NOSSO lado, resolvido a cada execução:
#            a linha publicada é a do código de hoje, nunca uma digitada.
#   reason — o que o fornecedor tem e nós não (PARTIAL) ou como a ação existe.
#
# As três frentes desta medição: 弹方案 → recoil_page.rs (aba Recuo: 16 armas,
# métodos 4/6/7, 74 tiros, páginas 0x09/0x89, função 22); 键方案 → macro por
# botão (click_assist::macro_bind, editor na aba Macro); seletor de keycodes →
# keycode_picker.rs (catálogo completo no editor de teclas) e, onde a grade do
# fornecedor serve ao alvo da munição/do combo, PARTIAL com o que falta.
REMAP_CHUNK = "57ab9305.js"
REMAP_UNITS: dict[tuple[int, str, int], dict] = {
    # ------------------------------------------------ moldura da página
    (1, "ie", 1): {
        "ev": "children:t.children",
        "status": "COVERED",
        "reason": "moldura de duas colunas: tabela de botões à esquerda, painel do botão escolhido à direita",
        "anchor": ("fn", "remap_page.rs", "remap_tab"),
    },
    # ------------------------------------------------ 其他 (Ee): munição
    (1, "Ee", 1): {
        "ev": "火力键.选中的按键",
        "status": "COVERED",
        "reason": "munição (火力键): intervalo, repetições e tecla alvo, com função 0x0B, plano e confirmação",
        "anchor": ("fn", "remap_page.rs", "fire_key"),
    },
    (1, "De", 1): {
        "ev": "鼠标左键",
        "status": "COVERED",
        "reason": "o alvo da munição aceita tecla E botão do mouse: FIRE_PRESETS (12 teclas) + FIRE_MOUSE_PRESETS (esquerdo 0xF0, direito 0xF1, meio 0xF2), com o nome resolvido por fire_target_name e a faixa 0x04..=0xF5 do codec",
        "anchor": ("sym", "remap_page.rs", "FIRE_MOUSE_PRESETS"),
    },
    (1, "(anonymous)", 1): {
        "ev": "火力键.选中的鼠标按键===r.value",
        "status": "COVERED",
        "reason": "alvo por botão do mouse na munição existe: os três presets de mouse (FIRE_MOUSE_PRESETS) gravam 0xF0/0xF1/0xF2 no alvo, o mesmo bytes[2] da tabela do fornecedor (FIRE_MOUSE_EVIDENCE)",
        "anchor": ("sym", "remap_page.rs", "FIRE_MOUSE_PRESETS"),
    },
    (1, "(anonymous)", 2): {
        "ev": "keyCode:r,text:z[r]",
        "status": "COVERED",
        "reason": "grade de keycodes do alvo: keycode_buttons percorre as 191 entradas do catálogo e function_for_keycode devolve a função de botão de cada uma, pintada na aba Função do mesmo painel; o alvo da munição usa os presets de tecla/mouse",
        "anchor": ("fn", "remap_page.rs", "keycode_buttons"),
    },
    (1, "(anonymous)", 3): {
        "ev": "keyCode:r,text:N[r]",
        "status": "COVERED",
        "reason": "segunda página da grade: o catálogo nome↔bytes completo está em keycode_buttons/function_for_keycode (aba Função), com a mesma faixa de categorias do fornecedor",
        "anchor": ("fn", "remap_page.rs", "keycode_buttons"),
    },
    # ------------------------------------------------ 弹方案 (Te): recuo
    (1, "Te", 1): {
        "ev": "枪械信息",
        "status": "COVERED",
        "reason": "aba Recuo: 16 armas (枪械1..16), métodos 4/6/7, até 74 tiros (limite da leitura de 0x89), grade atraso/x/y com curva, páginas 0x09/0x89 e função 22 com releitura",
        "anchor": ("fn", "recoil_page.rs", "show_recoil"),
    },
    (4, "(anonymous)", 1): {
        "ev": "gunName:t.方案",
        "status": "COVERED",
        "reason": "seletor das 16 armas: escolher a arma carrega a tabela dela e a leitura só vale para a arma que voltou da placa",
        "anchor": ("fn", "recoil_page.rs", "show_recoil"),
    },
    (4, "(anonymous)", 2): {
        "ev": "min:1,max:255",
        "status": "COVERED",
        "reason": "linha de tiro: atraso 1..=255 ms e x/y em -127..=127, com arrastar para reordenar e remover",
        "anchor": ("sym", "recoil_page.rs", "recoil-tiros"),
    },
    (4, "te", 1): {
        "ev": "t.text||t.img?.text",
        "status": "COVERED",
        "reason": "cartão de arma com imagem e rótulo: a escolha da arma existe no seletor das 16; a arte do fuzil não é reproduzida",
        "anchor": ("fn", "recoil_page.rs", "gun_label"),
    },
    (39, "He", 1): {
        "ev": "gunName",
        "status": "COVERED",
        "reason": "cartão da arma com menu de edição: selecionar a arma carrega a tabela, e a edição é a grade de tiros sempre visível",
        "anchor": ("fn", "recoil_page.rs", "show_recoil"),
    },
    (39, "Ne", 1): {
        "ev": "t.range.min",
        "status": "COVERED",
        "reason": "campo numérico com faixa presa: atraso 1..=255 e x/y -127..=127 na grade de tiros, sem valor fora da faixa",
        "anchor": ("sym", "recoil_page.rs", ".range(1..=255)"),
    },
    (92, "Ve", 1): {
        "ev": "onCancel",
        "status": "COVERED",
        "reason": "diálogo de confirmação com cancelar/confirmar antes de qualquer escrita",
        "anchor": ("fn", "recoil_page.rs", "confirm_view_recoil"),
    },
    # ------------------------------------------------ 组合键 (qe)
    (92, "qe", 1): {
        "ev": "组合键列表_全局",
        "status": "PARTIAL",
        "reason": "combo de até 3 teclas: o frame sai por texto no campo de função (shortcut:b1,b2,b3); não há seletor de 3 teclas com grade, nem destaque do que já está no combo",
        "anchor": ("sym", "remap_page.rs", "shortcut:0xE0,0x04"),
    },
    (92, "(anonymous)", 1): {
        "ev": "keyCode:c,text:z[c]",
        "status": "PARTIAL",
        "reason": "tecla do combo: o catálogo resolve nome→bytes, mas o combo não tem grade de escolha nem limite de 3 visual",
        "anchor": ("fn", "keycode_picker.rs", "pick_name"),
    },
    (92, "(anonymous)", 2): {
        "ev": "keyCode:c,text:N[c]",
        "status": "PARTIAL",
        "reason": "segunda página da grade do combo: o catálogo de bytes existe no editor de teclas, o combo entra como texto",
        "anchor": ("fn", "keycode_picker.rs", "pick_bytes"),
    },
    # ------------------------------------------------ 键方案 (Je): macro por botão
    (92, "Je", 1): {
        "ev": "currentSelectedMacro_键盘设置_宏设置",
        "status": "COVERED",
        "reason": "macro por botão: frame 09 modo id, id limitado ao bloco de macros e modo 0..=2; o editor da macro (passos, atraso, repetição) fica na aba Macro",
        "anchor": ("fn", "click_assist.rs", "macro_bind"),
    },
    (92, "(anonymous)", 3): {
        "ev": "d.name",
        "status": "COVERED",
        "reason": "item da lista de macros (nome e seleção): nosso editor lista as macros da sessão na aba Macro",
        "anchor": ("fn", "macro_page.rs", "macro_tab"),
    },
    # ------------------------------------------------ 功能 (Ze): funções prontas
    (92, "Ze", 1): {
        "ev": "枪械切换加",
        "status": "COVERED",
        "reason": "funções prontas completas: mouse/DPI/perfil/desabilitar/troca de arma nos presets e os quatro grupos rápidos do fornecedor (QuickPreset: mídia, brilho, calculadora, correio), cada nome resolvido no catálogo pelo mesmo function_for_keycode",
        "anchor": ("fn", "remap_page.rs", "presets"),
    },
    (92, "(anonymous)", 4): {
        "ev": "枪械切换循环",
        "status": "COVERED",
        "reason": "枪械切换加/减/循环 são função de botão do tipo 22, não keycode: as três estão no seletor de funções prontas (remap_page::presets → ButtonFunction::GunSwitch{GunStep}), com o label do codec e o mesmo caminho de escrita do CLI (remap --set N=gun+/gun-/gun-loop)",
        "anchor": ("fn", "remap_page.rs", "presets"),
    },
    (92, "(anonymous)", 5): {
        "ev": "改键_选中的特殊按键===u",
        "status": "COVERED",
        "reason": "grade de funções: os presets de função cobrem mouse, DPI e perfil por botão",
        "anchor": ("fn", "remap_page.rs", "presets"),
    },
    (92, "(anonymous)", 6): {
        "ev": "page:ee.键盘设置页",
        "status": "COVERED",
        "reason": "botão do mouse como função de outro botão (esquerdo, direito, meio, voltar, avançar, roda) nos presets",
        "anchor": ("fn", "remap_page.rs", "presets"),
    },
    # ------------------------------------------------ abas e página
    (112, "tt", 1): {
        "ev": "弹方案",
        "status": "PARTIAL",
        "reason": "as cinco abas (组合键/键方案/弹方案/功能/其他) viram um painel único na aba Remapeamento mais a aba Recuo; 组合键 só por texto",
        "anchor": ("fn", "remap_page.rs", "remap_tab"),
    },
    (112, "(anonymous)", 1): {
        "ev": "l.enabled&&!c",
        "status": "COVERED",
        "reason": "botão de aba: as abas do fornecedor existem como abas do app (Remapeamento e Recuo)",
        "anchor": ("fn", "app.rs", "nav_panel"),
    },
    (120, "st", 1): {
        "ev": "mouselayout",
        "status": "COVERED",
        "reason": "escolha do botão: nossa tabela lista os 16 botões com a função de cada um; o desenho do mouse com zonas clicáveis não é reproduzido",
        "anchor": ("fn", "remap_page.rs", "remap_tab"),
    },
    (120, "(anonymous)", 1): {
        "ev": "disableBk",
        "status": "COVERED",
        "reason": "zona clicável do desenho: a escolha do botão é a linha da tabela dos 16",
        "anchor": ("fn", "remap_page.rs", "remap_tab"),
    },
    (120, "bt", 1): {
        "ev": "state_鼠标改键",
        "status": "COVERED",
        "reason": "página de remapeamento: tabela dos 16 botões com função e frame SET_BUTTON, macro por botão e clique L/R; a tabela de recuo por arma fica na aba Recuo",
        "anchor": ("fn", "remap_page.rs", "remap_tab"),
    },
    (120, "ot", 1): {
        "ev": "KB改键设置",
        "status": "COVERED",
        "reason": "seletor de perfil onboard: o perfil vem do painel do mouse e é o mesmo que a escrita usa",
        "anchor": ("sym", "mouse_page.rs", "onboard_profile"),
    },
    (120, "(anonymous)", 2): {
        "ev": "板载",
        "status": "COVERED",
        "reason": "item do seletor de perfil: o perfil onboard é escolhido no painel do mouse",
        "anchor": ("sym", "mouse_page.rs", "onboard_profile"),
    },
}


# --------------------------------------------- onda atual: veredito por id
#
# Cada unidade abaixo existe no bundle de hoje e o controle que ela pede passou
# a existir no nosso código: prancheta de pixels da tela (ScreenCanvas/Tool/
# ClearAllGuard), biblioteca de obras da tela (ScreenArtDoc, rename/delete),
# biblioteca de efeitos salvos (effectlib), combo de 3 teclas (ComboDraft/
# combo_picker), DKS de 4 funções (DksDraft/dks_card), travel do mouse
# magnético (travel_setting), janela de ângulo (angle_window/clamp_angle),
# diagrama L/R com assistente (mouse_diagram::show/PressWizard), esquema nomeado
# gravado na placa (apply_named_schema_to_board), menu do slot/selecionar todas
# (KeyMenu/selection::select_all), zonas do knob (KnobZone/draw_knob_zones) e
# desfazer/refazer da tela (undo_screen/redo_screen). A âncora é resolvida a
# cada extração; id que sumir da varredura reprova a extração (main confere).
OVERRIDES: dict[str, dict] = {}


def _cov(ident: str, file: str, needle: str, reason: str, kind: str = "fn") -> None:
    OVERRIDES[ident] = {"status": "COVERED", "reason": reason, "anchor": (kind, file, needle)}


def _part(ident: str, file: str, needle: str, reason: str, kind: str = "fn") -> None:
    OVERRIDES[ident] = {"status": "PARTIAL", "reason": reason, "anchor": (kind, file, needle)}


def _oos(ident: str, file: str, needle: str, reason: str, kind: str = "sym") -> None:
    OVERRIDES[ident] = {"status": "OUT_OF_SCOPE", "reason": reason, "anchor": (kind, file, needle)}


# --- tela: prancheta de pixels (chunk da página 屏幕设置)
for _id in ("component.0ef7facd.1.xs", "component.0ef7facd.27.f",
            "component.0ef7facd.27.g", "component.0ef7facd.28.v",
            "component.0ef7facd.29.Ii", "component.0ef7facd.29.render.4",
            "component.0ef7facd.29.x", "component.0ef7facd.29.y"):
    _cov(_id, "screen_page.rs", "canvas_card",
         "prancheta de pixels da TELA na resolução que o painel publica: pincel, "
         "borracha e balde (screen_canvas::Tool), quadros e 'limpar tela' só depois "
         "de armado (ClearAllGuard); nada vai ao fio sem o Confirmar")
# --- tela: biblioteca de obras da prancheta
for _id in ("component.0ef7facd.29.render.2", "component.0ef7facd.30.render"):
    _cov(_id, "screen_page.rs", "save_canvas_work",
         "biblioteca de obras da prancheta: grava com nome/descrição validados "
         "(screen_artlib::validate_name), lista com miniatura, renomeia e apaga "
         "(ScreenArtDoc/save/rename/delete), create-only com hash")
# --- mouse: janela de ângulo Standard/Super
for _id in ("component.15444890.20.We", "component.15444890.20.anonymous"):
    _cov(_id, "mouse_page.rs", "angle_window_label",
         "ajuste de ângulo preso à janela do fornecedor: Standard ±45° e Super "
         "±90° (angle_window/clamp_angle), o valor é grampeado antes de gravar 0x18")
# --- luz: luz lateral e biblioteca de efeitos (chunk 3790fc64)
for _id in ("component.3790fc64.1.Je", "component.3790fc64.1.anonymous.2",
            "component.3790fc64.1.n"):
    _cov(_id, "light_page.rs", "pub struct SledDraft",
         "luz lateral (灯带) na sub-aba Light Edit: efeito da tabela da família, "
         "velocidade, brilho, opção e cor montam SET_SLEDPARAM 0x08 com leitura 0x88",
         kind="sym")
for _id in ("component.3790fc64.1.Ve", "component.3790fc64.1.Ye",
            "component.3790fc64.1.render", "component.3790fc64.1.render.2",
            "component.3790fc64.1.render.3", "component.3790fc64.1.render.4"):
    _cov(_id, "light_page.rs", "works_tab",
         "biblioteca de efeitos salvos (sub-aba My Works): miniatura, renomear e "
         "apagar em dois passos (effectlib::EffectEntry/rename/delete), gravação "
         "create-only com hash")
for _id in ("component.3790fc64.1.e", "component.3790fc64.1.he",
            "component.3790fc64.1.qe"):
    _cov(_id, "screen_page.rs", "undo_screen",
         "barra/editor de quadros: desfazer e refazer por gesto (track_edit/"
         "undo_screen/redo_screen) e zoom/pan/recentrar do canvas "
         "(widgets::canvas::CanvasCommand), tudo no rascunho")
# --- combo de 3 teclas (picker compartilhado e editor)
for _id in ("component.40295a83.1.Ie", "component.40295a83.1.anonymous",
            "component.40295a83.1.anonymous.2"):
    _cov(_id, "combo_editor.rs", "combo_picker",
         "picker de 单键/组合键: grade do layout com destaque do que já está no "
         "combo e bloqueio na terceira tecla (ComboDraft/combo_picker, COMBO_LIMIT)")
for _id in ("component.57ab9305.92.qe", "component.57ab9305.92.anonymous",
            "component.57ab9305.92.anonymous.2"):
    _cov(_id, "combo_editor.rs", "combo_picker",
         "combo de até 3 teclas editável na grade do layout (combo_editor::"
         "combo_picker, COMBO_LIMIT), com recusa tipada do codec e destaque")
# --- popup de progresso da calibração
for _id in ("component.40295a83.1.Ke", "component.40295a83.1.Xe",
            "component.456e4c87.1.q", "component.456e4c87.1.anonymous"):
    _cov(_id, "calibration_page.rs", "calibration_progress_ui",
         "popup de calibração com os estágios 1/2 (varredura ligada) e 2/2 "
         "(desligando) e barra de tempo (CalibrationProgress)")
# --- travel do mouse magnético
for _id in ("component.6c51ee67.4.H", "component.6c51ee67.4.anonymous"):
    _cov(_id, "magnetic_page.rs", "travel_setting",
         "editor de travel do mouse magnético: 0,1..=3,3 mm no passo de 0,005 "
         "(ou o passo que o modelo declara) por lado, com gate de faixa e passo")
# --- zonas do knob: três funções do registro
_cov("component.8ed55dcb.2.ke", "keygrid.rs", "draw_knob_zones",
     "as três zonas do knob do fornecedor existem: girar ←/apertar/girar → "
     "(KnobZone, HE65_KNOB_ZONES), desenhadas por draw_knob_zones e clicáveis "
     "para preencher o rascunho com o uso consumer")
_cov("component.8ed55dcb.2.Te", "keygrid.rs", "cap_settings_labels",
     "canvas que percorre a tabela: cada tecla sai com legenda, Fn e estado, o knob tem as três "
     "zonas (draw_knob_zones), o cap mostra travel e RT em três decimais no passo de 0,005 mm "
     "(cap_settings_labels) e a cor por tipo de switch é a faixa switch_strip")
_cov("component.8ed55dcb.2.anonymous", "keygrid.rs", "cap_settings_labels",
     "conteúdo por tecla: legenda, estado e Fn existem; o cap recebe os números de travel/RT "
     "(travel_rt_for/cap_settings_labels) e a faixa de cor do tipo (switch_strip), e o knob tem "
     "as três zonas (KnobZone)")
# --- diagrama do mouse e assistente de pressionar botão
for _id in ("component.d6f04cb4.1.A", "component.d6f04cb4.1.B",
            "component.d6f04cb4.1.E", "component.d6f04cb4.1.L",
            "component.d6f04cb4.1.S", "component.d6f04cb4.1.b",
            "component.d6f04cb4.1.m", "component.d6f04cb4.2.F",
            "component.d6f04cb4.3.anonymous"):
    _cov(_id, "mouse_diagram.rs", "show",
         "diagrama L/R do mouse com os botões que o modelo declara e assistente "
         "de pressionar botão (PressWizard) sobre o evdev somente-leitura; cada "
         "zona leva ao campo que a edita")
_cov("component.index.e985458e.1697.pV", "calibration_page.rs", "calibration_progress_ui",
     "popup de calibração com os estágios 1/2 e 2/2 e barra de tempo "
     "(CalibrationProgress), aberto pelo diálogo da tela")
# --- esquema nomeado gravado na placa
for _id in ("component.db54e144.1.ne", "component.db54e144.1.render.2"):
    _cov(_id, "settings_page.rs", "apply_named_schema_to_board",
         "o esquema nomeado pode ser gravado na placa: apply_named_schema_to_board "
         "monta só os campos que mudaram, com o antes lido, plano e confirmação")
# --- preview da iluminação: a faixa do efeito existe; o editor de ESTADOS não
# (não há dado por estado). O canvas genérico segue PARTIAL: nossa grade pinta e
# aceita clique, mas sobre a geometria fixa, não sobre a tabela do modelo.
_cov("component.edf718cb.1.O", "light_page.rs", "preview_layout",
     "canvas do preview: a grade pinta e aceita clique por tecla (light_page::grid) sobre a "
     "geometria que o modelo publica (preview_layout/layouts::LAYOUTS, com preview_geometry_note "
     "dizendo o canvas e o modelo); sem geometria extraída, cai na grade fixa e declara")
for _id in ("component.edf718cb.1.anonymous", "component.edf718cb.1.anonymous.2"):
    _oos(_id, "sysmenu.rs", "PREVIEW_STATES_ABSENT",
         "editor de estados do preview (default/hover/current/current_hover): o "
         "componente do fornecedor empilha cópias do mesmo desenho e o extrator lê só o "
         "primeiro estado (layout_builtin.rs, regra 1); não existe keycode nem opcode "
         "por estado, então o editor não teria o que gravar — a ausência é a decisão "
         "registrada em sysmenu::PREVIEW_STATES_ABSENT")
# --- cartão de efeito salvo e menu do slot/selecionar todas
_cov("component.index.e985458e.2081.Kie", "light_page.rs", "works_tab",
     "cartão de efeito salvo com miniatura: a sub-aba My Works lista as obras do "
     "disco, aplica ao formulário e permite renomear/apagar (effectlib)")
for _id in ("component.index.e985458e.487.HI",
            "component.index.e985458e.487.anonymous.2"):
    _cov(_id, "keyboard.rs", "pub(crate) enum KeyMenu",
         "menu de contexto do slot no cap (KeyMenu: aplicar, desabilitar, "
         "restaurar, colar, selecionar todas, limpar seleção) e atalhos de canvas "
         "(widgets::canvas::CanvasCommand)", kind="sym")
# --- cinco abas do remapeamento: a moldura existe e cada aba aponta para a
# superfície real (RemapSection/RemapSurface); nenhuma aba nova de escrita.
_cov("component.57ab9305.112.tt", "remap_page.rs", "remap_section_strip",
     "as cinco abas do fornecedor (组合键/键方案/弹方案/功能/其他) existem como "
     "RemapSection::ALL com o rótulo do fornecedor (vendor_label) e a faixa "
     "remap_section_strip; cada aba navega para a superfície que já existe "
     "(nav_target/RemapSurface) e a escrita continua no RemapPlan")
# --- painel do ponteiro: restaurar padrão do sensor (só o que é publicado)
_part("component.15444890.20.Je", "mouse_page.rs", "restore_sensor_defaults",
      "todos os campos do painel do ponteiro existem (DPI, polling, motion sync, LOD pela tabela "
      "do sensor, debounce, roda e correção); o que falta é DADO do fornecedor, não código: o "
      "registro não publica defaultDPI, então o reset de DPI só aplica quando a lista existe e "
      "'restaurar padrão do sensor' devolve ângulo 0° no mesmo 0x18 — a ausência está declarada "
      "em dpi_editor::DPI_DEFAULT_NOT_PUBLISHED e mouse_guide::POINTER_DEFAULTS_UNPUBLISHED")

# --- auditoria 2026-12: dois itens que o código já cobre, um motivo corrigido ---
# O som de clique do teste do fornecedor existe: rawtest_page (as duas telas de
# teste) liga um ClickSound com interruptor persistido e throttling, tocando o
# tema do sistema. O que ele NÃO faz é embarcar o .mp3 do fornecedor — isso é
# decisão registrada, não lacuna de controle.
_cov("component.index.e985458e.2990.at", "rawtest_page.rs", "som de clique",
     "o teste de teclado/mouse tem o interruptor 'som de clique' (clicksound::ClickSound: "
     "canberra-gtk-play ou paplay com o bell.oga do tema, persistido e limitado a 40 ms entre "
     "bipes); o áudio do fornecedor não é embarcado por decisão", kind="sym")
# A página KeyboardTesting do fornecedor é evento cru + contadores + som. Os três
# existem; o bloco '推荐工具与服务' que sobra é propaganda de terceiro (fora de escopo).
_cov("component.a49e14af.3.it", "keytest_page.rs", "Teste de teclado",
     "eventos crus, posição, código, ação e os contadores (APM, total, teclas testadas, "
     "perfil, último valor) existem em keytest_page sobre rawtest_page, com o som de clique "
     "do cartão; o que não é reproduzido é o bloco '推荐工具与服务' (ferramentas de terceiro), "
     "fora de escopo", kind="sym")
for _id in ("component.3beeb5bd.1.is", "component.3beeb5bd.1.ws"):
    _part(_id, "mag_live.rs", "pub struct BottomWizard",
          "o editor por lado existe (press 1..=10, release 0..=9 com release <= press-1, RT 1..=5, "
          "háptico e RT on/off; 0x9F lê, 0x42..0x48 escreve, com plano e confirmação), o teste de "
          "percurso ao vivo existe (mag_live::TravelLive) e o assistente de fundo também "
          "(BottomWizard/WizardStep); o que resta é ausência declarada com evidência: o bloco "
          "magnético do mouse (0x9F) não carrega zona morta superior (TOP_DEAD_ZONE_ABSENT) — o "
          "slider do fornecedor não tem byte para gravar", kind="sym")


def anchor_status(status: str, reason: str | None, anchor: tuple[str, str, str]):
    """Status com a âncora declarada resolvida (fn ou agulha de símbolo)."""
    kind, file, needle = anchor
    cite = rust_anchor(file, needle) if kind == "fn" else symbol_anchor(file, needle)
    if cite is None:
        return "MISSING", f"símbolo sumiu: {needle!r} não existe mais em {file}", None
    return status, reason, cite


# ----------------------------------- seletores de keycode do editor de teclas
#
# O editor do fornecedor escolhe a tecla de um slot em duas grades: a do editor
# (Page_键盘设置页, df3ca5f3.js) e a do picker compartilhado de 单键/组合键
# (40295a83.js). Do nosso lado o equivalente é o seletor de keycodes da aba
# Teclado — keycode_picker.rs: o catálogo do firmware com faixas e busca, que
# grava a tecla no slot como `UsageCode::Keycode`. O combo de até 3 teclas não
# é editável aqui: o codec só decodifica um `Combo` de 2 para exibir, e a
# montagem por texto (`shortcut:`) existe no remapeamento, não no editor.
KEYCODE_UNITS: dict[tuple[str, int, str, int], dict] = {
    ("df3ca5f3.js", 4, "Tt", 1): {
        "ev": "multilingualKeyCodeCellText",
        "status": "COVERED",
        "reason": "grade de keycodes do editor: o catálogo inteiro do firmware (todas as entradas, com faixa por categoria) no seletor da nossa tecla, desabilitada até escolher o slot",
        "anchor": ("fn", "keycode_picker.rs", "search"),
    },
    ("df3ca5f3.js", 4, "(anonymous)", 5): {
        "ev": "keyCode:c,text:u.all[c]",
        "status": "COVERED",
        "reason": "célula de keycode: clicar na entrada grava os 4 bytes da tabela no slot selecionado (UsageCode::Keycode)",
        "anchor": ("fn", "keycode_picker.rs", "pick_name"),
    },
    ("40295a83.js", 1, "Ie", 1): {
        "ev": "组合键最多可选择3个字符",
        "status": "PARTIAL",
        "reason": "picker de 单键/组合键: o nosso editor escolhe uma tecla do catálogo e grava no slot; o combo de até 3 teclas não é editável (o codec só decodifica Combo de 2 para exibir)",
        "anchor": ("fn", "keycode_picker.rs", "search"),
    },
    ("40295a83.js", 1, "(anonymous)", 1): {
        "ev": "text:o.basic[d]",
        "status": "PARTIAL",
        "reason": "célula do picker de combo (teclas básicas): a tecla do catálogo existe, o combo não é editável",
        "anchor": ("fn", "keycode_picker.rs", "pick_name"),
    },
    ("40295a83.js", 1, "(anonymous)", 2): {
        "ev": "text:o.extended[d]",
        "status": "PARTIAL",
        "reason": "célula do picker de combo (teclas estendidas): a tecla do catálogo existe, o combo não é editável",
        "anchor": ("fn", "keycode_picker.rs", "pick_bytes"),
    },
}


# ----------------------------------------- contadores, ajustes e esquemas locais
# Unidades das páginas que a onda "contadores de teste / catálogo de switch /
# ajustes / esquemas nomeados" entregou. Cada veredito é medido pelo que a
# unidade PEDE (agulha `ev` no corpo) e aponta para o símbolo nosso de hoje
# (fn|sym), resolvido a cada extração. O que a unidade pede e não existe NÃO
# herda o COVERED da tela.
WAVE_UNITS: dict[tuple[str, int, str, int], dict] = {
    # ------------------------------------------------ teste de teclado (a49e14af)
    # A página do fornecedor mistura três coisas: o teste em si (keydown, APM,
    # ação por tecla), o som de clique (Audio) e um bloco de ferramentas web
    # ('推荐工具与服务'). O nosso teste evdev cobre as duas primeiras colunas de
    # dados; o som e o quiosque de links ficam declarados como ausentes.
    ("a49e14af.js", 3, "it", 1): {
        "ev": "actionTimes",
        "status": "PARTIAL",
        "reason": "página de teste de teclado: eventos crus e os contadores (APM, total "
                  "de ações, teclas testadas, perfil, último valor) existem no teste "
                  "evdev; o som de clique e o bloco '推荐工具与服务' (ferramentas web de "
                  "terceiro embutidas) não são reproduzidos",
        "anchor": ("fn", "keytest_page.rs", "counters"),
    },
    # ------------------------------------------------ teste de mouse (index:2990)
    ("index.e985458e.js", 2990, "(anonymous)", 1): {
        "ev": "abnormalDoubleClick",
        "status": "COVERED",
        "reason": "cartão de botão do teste: pressões, solturas, menor intervalo, "
                  "estado pressionado e anomalia de duplo clique, todos derivados do "
                  "fluxo evdev (inputstats::ButtonStat)",
        "anchor": ("fn", "mousetest_page.rs", "clicks"),
    },
    ("index.e985458e.js", 2990, "at", 1): {
        "ev": "按键音效",
        "status": "MISSING",
        "reason": "som de clique do teste (liga/desliga efeito sonoro): nossa página de "
                  "teste é silenciosa — não abre áudio nem tem o botão de som",
        "anchor": None,
    },
    # ------------------------------------------------ ajustes (df3ca5f3 其他设置)
    # Ht = painel '其他设置': debounce, keyboard report rate, baixo consumo e os
    # quatro temporizadores de sleep (2.4G/BT, fechar luz e sleep profundo).
    ("df3ca5f3.js", 6, "Ht", 1): {
        "ev": "isSupportReportRate",
        "status": "COVERED",
        "reason": "aba Ajustes: debounce, report rate do teclado (faixa do registro, "
                  "0x03/0x83) e os quatro temporizadores de sleep (0x11); o toggle de "
                  "baixo consumo é o power save da aba Iluminação (leitura 0x85 no gen2, "
                  "escrita 0x06 no yc500)",
        "anchor": ("fn", "settings_page.rs", "settings_tab"),
    },
    ("df3ca5f3.js", 4, "vt", 1): {
        "ev": "supportedSwitchTypes",
        "status": "COVERED",
        "reason": "tipo de switch por tecla: a faixa sai de switchTypes do registro "
                  "(switch_type::catalog_for_pair/classify, keygrid::switch_strip) e o "
                  "catálogo do fornecedor tem navegador próprio (switch_catalog::SWITCHES, "
                  "146 entradas: as 20 de shaftTypes e a biblioteca de 136 nomes, com "
                  "busca e grupos de fabricante)",
        "anchor": ("fn", "switch_type.rs", "catalog_for_pair"),
    },
    # ------------------------------------------------ esquemas locais (db54e144)
    # A página '本地配置' lista os esquemas salvos: renomear, descrever, apagar,
    # gravar na placa. O nosso cartão 'Esquemas nomeados' cobre a lista e o
    # rascunho local com autosave; a gravação na placa continua na aba Ajustes.
    ("db54e144.js", 1, "ne", 1): {
        "ev": "allConfigsInDb",
        "status": "PARTIAL",
        "reason": "lista de esquemas nomeados (SchemaStore): cria, seleciona, renomeia "
                  "até 20 caracteres, descreve e apaga com autosave; o esquema é rascunho "
                  "local e não tem a ação 'gravar na placa' que o ícone do fornecedor tem",
        "anchor": ("fn", "localsettings_page.rs", "schemas_card"),
    },
    ("db54e144.js", 1, "render", 1): {
        "ev": "state_localConfigPage",
        "status": "COVERED",
        "reason": "renomear no lugar: o campo 'nome' do esquema grava ao sair do campo, "
                  "limitado a NAME_LIMIT (localschemas::name_error/truncate_name)",
        "anchor": ("fn", "localsettings_page.rs", "schemas_card"),
    },
    ("db54e144.js", 1, "render", 2): {
        "ev": "handleWriteConfig",
        "status": "PARTIAL",
        "reason": "gravar o esquema na placa: a escrita por campo existe na aba Ajustes "
                  "(um frame por knob, com confirmação e dry-run) e na importação de "
                  "arquivo; não há botão que aplique o esquema nomeado de uma vez",
        "anchor": ("fn", "settings_page.rs", "execute_setting_batch"),
    },
    ("db54e144.js", 1, "render", 3): {
        "ev": "CONFIG_NEW_BUFFER",
        "status": "COVERED",
        "reason": "apagar esquema: o botão 'remover' da linha apaga e autosalva "
                  "(SchemaStore::remove + autosave_schemas)",
        "anchor": ("fn", "localsettings_page.rs", "schemas_card"),
    },
    ("db54e144.js", 1, "render", 4): {
        "ev": "isOpen",
        "status": "COVERED",
        "reason": "menu de ações do item: as ações são botões da própria linha "
                  "(selecionar e remover), sem menu flutuante",
        "anchor": ("fn", "localsettings_page.rs", "schemas_card"),
    },
}


# ---------------------------------------------------------------------- parse do fonte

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


# ------------------------------------------------ tabelas de layout medidas
# `component` -> caps/absent/knobs/linha, preenchido uma vez em main a partir de
# layout_builtin.rs. Vazio = o arquivo sumiu, e toda tabela cai para PARTIAL.
TABLES: dict[str, dict] = {}

LAYOUT_COMPONENT_RX = re.compile(r'component: "([A-Za-z0-9_]+)",')
VENDOR_LAYOUT_RX = re.compile(r"id:\{default:\{(.*?)\},hover:", re.S)


def layout_tables() -> dict[str, dict]:
    """As tabelas extraídas, lidas do nosso código: caps, absent, knobs, linha."""
    path = GUI / LAYOUT_BUILTIN
    if not path.exists():
        return {}
    text = path.read_text(encoding="utf-8")
    tables: dict[str, dict] = {}
    for match in LAYOUT_COMPONENT_RX.finditer(text):
        start = text.rfind("Layout {", 0, match.start())
        end = text.find("\n    },", match.end())
        if start < 0 or end < 0:
            continue
        block = text[start:end]
        keys_start = block.find("keys: &[")
        keys_end = block.find("],", keys_start)
        caps = re.findall(r'Cap \{ name: "([^"]+)"', block[keys_start:keys_end])
        absent: list[str] = []
        absent_start = block.find("absent: &[")
        if absent_start >= 0:
            absent_end = block.find("]", absent_start)
            absent = re.findall(r'"([^"]+)"', block[absent_start:absent_end])
        tables[match.group(1)] = {
            "caps": caps,
            "absent": absent,
            "knobs": len(re.findall(r"Knob \{", block)),
            "line": text.count("\n", 0, match.start()) + 1,
        }
    return tables


def vendor_layout_tables(chunk: str) -> list[set[str]]:
    """Nomes de tecla de cada variante `id:{default:{…}}` que o chunk declara.

    O fornecedor guarda a tabela de um modelo e a variante `_RT_On` no mesmo
    chunk; as duas têm de concordar com o que desenhamos.
    """
    src = (DIST / chunk).read_text(encoding="utf-8", errors="replace")
    return [set(re.findall(r'([A-Za-z0-9]+):"g"', body))
            for body in VENDOR_LAYOUT_RX.findall(src)]


def layout_verdict(u: dict, component: str):
    """Veredito de uma peça do editor de layout.

    Tabela de modelo: COVERED só quando todo nome de tecla do fornecedor é cap
    desenhado ou `absent` declarado, e nenhum cap é inventado; senão PARTIAL com
    a contagem do que sobrou. Peça compartilhada: LAYOUT_UNITS, com a agulha `ev`
    presa ao corpo.
    """
    chunk, body = u["file"], u["body"]
    table = TABLES.get(component)
    if table is not None and component.endswith("_KeyMappings_RT"):
        variants = vendor_layout_tables(chunk)
        vendor = variants[0] if variants else set()
        caps, absent = set(table["caps"]), set(table["absent"])
        drawn = len(table["caps"])
        cite = f"crates/epomaker-gui/src/{LAYOUT_BUILTIN}:{table['line']}"
        knob = ("" if not table["knobs"] else
                f" e {table['knobs']} knob" if table["knobs"] == 1 else
                f" e {table['knobs']} knobs")
        if not vendor:
            return ("PARTIAL",
                    f"{component}: a tabela desenha {drawn} teclas{knob}, mas o chunk "
                    f"não declara mapa id.default para conferir nome a nome", cite)
        loose = vendor - caps - absent
        if loose:
            return ("PARTIAL",
                    f"{component}: {len(loose)} teclas do mapa do fornecedor ficaram "
                    f"sem cap e sem absent na tabela ({', '.join(sorted(loose)[:3])})",
                    cite)
        extra = caps - vendor
        if extra:
            return ("PARTIAL",
                    f"{component}: a tabela desenha {len(extra)} caps que o mapa do "
                    f"fornecedor não declara ({', '.join(sorted(extra)[:3])})", cite)
        tail = ("; as zonas do knob que o mapa declara não ganham posição inventada: "
                f"{len(absent)} nomes ficam em absent") if absent else ""
        return ("COVERED",
                f"{component}: a tabela desenha {drawn} teclas{knob}, casando nome a "
                f"nome com as {len(vendor)} do mapa do fornecedor{tail}", cite)

    entry = LAYOUT_UNITS.get((chunk, u["line"], u["name"], u["ordinal"]))
    if entry is None:
        return ("PARTIAL",
                "peça do editor de layout sem veredito declarado para esta unidade",
                rust_anchor(*LAYOUT_ANCHOR))
    if entry["ev"] not in body:
        return ("MISSING",
                f"a unidade não contém mais {entry['ev']!r}: o bundle mudou de forma",
                None)
    return anchor_status(entry["status"], entry["reason"], entry["anchor"])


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
           is_root: bool = False, component: str = "") -> tuple[str, str | None, str | None]:
    """Veredito de UMA unidade: biblioteca, indeterminado, shell ou tela de rota.

    `is_root` marca a unidade que É a página/rota: ela herda o veredito da tela e não
    é rebaixada por um controle ausente dentro dela (o controle tem linha própria).
    `component` é o nome exportado do chunk (o símbolo que layouts.rs cita para as
    tabelas de teclado).
    """
    chunk, body = u["file"], u["body"]

    if (entry := KEYCODE_UNITS.get((chunk, u["line"], u["name"], u["ordinal"]))) is not None:
        return anchor_status(entry["status"], entry["reason"], entry["anchor"])

    if (entry := WAVE_UNITS.get((chunk, u["line"], u["name"], u["ordinal"]))) is not None:
        # A agulha `ev` prende o veredito à unidade certa: se o bundle mudar e
        # esta linha/nome passar a ser outra função, a linha cai para MISSING em
        # vez de carregar um veredito alheio.
        if entry["ev"] not in body:
            return ("MISSING",
                    f"a unidade não contém mais {entry['ev']!r}: o bundle mudou de forma",
                    None)
        if entry["anchor"] is None:
            return entry["status"], entry["reason"], None
        return anchor_status(entry["status"], entry["reason"], entry["anchor"])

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
            if u["name"] == "Q":
                return ("OUT_OF_SCOPE",
                        "o componente 'S' (Q) é o diálogo de COMPARTILHAR (分享配置/键方案/灯光/屏幕): "
                        "escolhe título, nome (limite de 20) e descrição e entrega ao botão de "
                        "publicação. O diálogo de nome/descrição existe no app (card_frame, "
                        "screen_artlib::validate_name, effectlib/localschemas), mas a publicação "
                        "é nuvem/comunidade do fornecedor — sem servidor, sem upload nem perfil "
                        "remoto (decisão registrada em about_page.rs)", None)
            return ("PARTIAL",
                    "moldura do diálogo genérico do fornecedor (título, rodapé e botões): o "
                    "nosso card_frame cobre a moldura; a ação própria desta unidade não é de produto",
                    rust_anchor("widgets.rs", "card_frame"))
        status, reason, anchor = INDETERMINATE_CHUNKS[chunk]
        return status, reason, (rust_anchor(*anchor) if anchor else None)

    if screen == "ativos de layout":
        return layout_verdict(u, component)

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
                            "menu de contexto do slot: a grade seleciona por clique, Shift+clique "
                            "e retângulo (selection::Selection/keys_in_rect) e o menu ⋮ aplica a "
                            "ação ao grupo; não há menu flutuante no canvas nem 'selecionar todas'",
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
        # editor de remapeamento: cada unidade é medida pela tabela declarada
        # (evidência no corpo + âncora no nosso código). 弹方案 tem aba própria
        # (Recuo), 键方案 é o macro por botão e o seletor de keycodes está no
        # editor de teclas; o que a unidade pede e não existe fica PARTIAL.
        if chunk == REMAP_CHUNK:
            entry = REMAP_UNITS[(u["line"], u["name"], u["ordinal"])]
            return anchor_status(entry["status"], entry["reason"], entry["anchor"])
        # munição (FireKey 0x0B), clique L/R (click_bind) e macro por botão
        # (macro_bind) existem com plano e confirmação; unidade de outro chunk
        # que peça o recuo dentro do remapeamento não herda o COVERED da tela.
        if R_RECOIL.search(body):
            return anchored("PARTIAL",
                            "recuo por arma (弹方案) tem tela própria na aba Recuo "
                            "(16 armas, métodos 4/6/7, 74 tiros, função 22); este "
                            "controle pede a tabela dentro do remapeamento, que não a tem",
                            "recoil_page.rs", "show_recoil")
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

    # 行程设置: a página do fornecedor edita travel/RT do mouse magnético, por lado,
    # em níveis. O cartão `mouse_magnetic_card` cobre press/release/RT/háptico com
    # 0x9F de leitura e 0x42..0x48 de escrita. O que ele NÃO tem é o campo
    # `顶部死区挡位` (top deadzone): o fornecedor o guarda só em localStorage, sem
    # opcode (`ch585-codec/src/magnetic.rs`), e o bloco `is` pede ainda o teste de
    # percurso ao vivo. As unidades que citam a zona morta não herdam o COVERED.
    if screen == "行程设置":
        if "顶部死区" in body:
            extra = " e o teste de percurso ao vivo (行程测试) do bloco" if "行程测试" in body else ""
            return anchored_symbol("PARTIAL",
                                   "o travel do mouse magnético existe por lado, em níveis: press "
                                   "1..=10, release 0..=9 com release <= press-1, RT 1..=5, "
                                   "háptico 0..=5 e RT ligado/desligado (0x9F lê, 0x42..0x48 "
                                   "escreve, com plano e confirmação); falta o campo 'top "
                                   "deadzone', que o fornecedor guarda só em localStorage sem "
                                   "opcode, e sem ele o press não respeita o piso do fornecedor"
                                   + extra,
                                   "mouse_magnetic.rs", "pub(crate) fn mouse_magnetic_card")
        return anchored_symbol("COVERED",
                               "travel/RT do mouse magnético por lado, em níveis: press 1..=10, "
                               "release 0..=9 com release <= press-1, RT 1..=5, háptico 0..=5 e "
                               "RT ligado/desligado; o 0x9F lê o bloco e o 0x42..0x48 escreve cada "
                               "campo por lado, com plano, confirmação e releitura",
                               "mouse_magnetic.rs", "pub(crate) fn mouse_magnetic_card")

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
                            "a tela carrega quadros de arquivo/GIF e a prancheta por tecla importa "
                            "PNG/BMP/GIF para o rascunho (prancheta_import); a prancha de desenho "
                            "da TELA (pincel, borracha e quadros pintados) não existe — a única "
                            "superfície de pintura é a grade de LEDs do editor por tecla",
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

    # As tabelas declaradas têm de casar com a varredura: unidade nova na fonte,
    # veredito órfão ou agulha que sumiu do corpo reprovam a extração — é o que
    # impede uma unidade de herdar o veredito da vizinha.
    remap_errors: list[str] = []
    bykey = {(u["file"], u["line"], u["name"], u["ordinal"]): u for u in units}
    remap_seen: set[tuple[int, str, int]] = set()
    for u in units:
        if u["file"] != REMAP_CHUNK:
            continue
        key = (u["line"], u["name"], u["ordinal"])
        remap_seen.add(key)
        entry = REMAP_UNITS.get(key)
        if entry is None:
            remap_errors.append(
                f"unidade sem veredito: {REMAP_CHUNK}:{u['line']} {u['name']}#{u['ordinal']}")
        elif entry["ev"] not in u["body"]:
            remap_errors.append(
                f"evidência sumiu: {REMAP_CHUNK}:{u['line']} {u['name']}#{u['ordinal']} "
                f"não contém {entry['ev']!r}")
    for key in sorted(set(REMAP_UNITS) - remap_seen):
        remap_errors.append(f"veredito órfão (unidade não existe mais): {key}")
    for key, entry in KEYCODE_UNITS.items():
        unit = bykey.get(key)
        if unit is None:
            remap_errors.append(f"veredito órfão de keycode: {key}")
        elif entry["ev"] not in unit["body"]:
            remap_errors.append(f"evidência sumiu: {key} não contém {entry['ev']!r}")
    for key, entry in WAVE_UNITS.items():
        unit = bykey.get(key)
        if unit is None:
            remap_errors.append(f"veredito órfão da onda: {key}")
        elif entry["ev"] not in unit["body"]:
            remap_errors.append(f"evidência sumiu: {key} não contém {entry['ev']!r}")
    if remap_errors:
        print("REPROVADO (tabela do remapeamento):")
        for e in remap_errors[:20]:
            print("  " + e)
        return 1

    alias, _deps = lazy_aliases()

    # As tabelas de layout são medidas nos dois lados antes de qualquer veredito:
    # todo componente `Keyboard_*_KeyMappings_RT` tem de existir em
    # layout_builtin.rs e todo nome de tecla do mapa do fornecedor tem de ser cap
    # desenhado ou `absent` declarado. Tabela sem componente no bundle também
    # reprova (tabela órfã nunca seria citada). É o que separa "17 tabelas
    # extraídas" de "17 layouts iguais ao fornecedor".
    TABLES.update(layout_tables())
    layout_errors: list[str] = []
    matched: set[str] = set()
    for chunk in sorted(alias):
        comp = alias[chunk]
        if not comp.endswith("_KeyMappings_RT") or chunk == ENTRY:
            continue
        matched.add(comp)
        table = TABLES.get(comp)
        if table is None:
            layout_errors.append(f"{comp}: componente sem tabela em {LAYOUT_BUILTIN}")
            continue
        variants = vendor_layout_tables(chunk)
        if not variants:
            layout_errors.append(f"{chunk} ({comp}): sem mapa id.default no bundle")
            continue
        for names in variants:
            loose = sorted(names - set(table["caps"]) - set(table["absent"]))
            extra = sorted(set(table["caps"]) - names)
            if loose:
                layout_errors.append(
                    f"{comp}: {len(loose)} teclas do fornecedor sem cap/absent ({loose[:4]})")
            if extra:
                layout_errors.append(
                    f"{comp}: {len(extra)} caps fora do mapa do fornecedor ({extra[:4]})")
    for comp in sorted(set(TABLES) - matched):
        layout_errors.append(f"{comp}: tabela sem componente no bundle")
    if layout_errors:
        print("REPROVADO (tabelas de layout):")
        for e in layout_errors[:20]:
            print("  " + e)
        return 1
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
    overrides_seen: set[str] = set()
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
                                      is_root=is_root,
                                      component=alias.get(chunk, ""))

        exported = exports.get(chunk, {}).get(u["name"], "")
        if not exported and is_root:
            exported = alias.get(chunk, "")
        name = f"{exported} ({u['name']})" if exported else u["name"]
        status_slug = slug(u["name"]) or "anon"
        ident = f"component.{Path(chunk).stem}.{u['line']}.{status_slug}"
        if u["ordinal"] > 1:
            ident += f".{u['ordinal']}"
        overridden = OVERRIDES.get(ident)
        if overridden is not None:
            overrides_seen.add(ident)
            status, reason, ours = anchor_status(
                overridden["status"], overridden["reason"], overridden["anchor"])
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

    orphan_overrides = sorted(set(OVERRIDES) - overrides_seen)
    if orphan_overrides:
        print("REPROVADO (veredito por id sem unidade no bundle):")
        for item in orphan_overrides[:20]:
            print("  " + item)
        return 1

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
