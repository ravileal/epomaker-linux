#!/usr/bin/env python3
"""Extract the vendor i18n text layer into re/analysis/coverage/ui-string.jsonl.

Source: the 19 locale chunks of the official app
(re/vendor/app_v4/resources/app/dist/js/<hash>.js, listed in
re/analysis/inventory/ui.json -> i18n.languages). Each chunk is a minified
`const e={...}` object literal; this script parses that literal (keys may be
unquoted CJK identifiers, values may be template literals with newlines) so
every key keeps its real file:line.

One line per canonical i18n key, schema re/analysis/coverage/SCHEMA.md.
Status is decided by an explicit rule table below; each COVERED/PARTIAL rule
names a Portuguese string that must exist in our GUI source, and the script
resolves it to file:line at run time (a missing string is a hard error, never a
stale line number). The light, calibration and button-remap screens have their
own rules: a vendor label is COVERED only where the screen carries a literal for
it (`light_page.rs` COVERAGE_TEXT/EFFECTS/PRESETS, `calibration_page.rs`,
`remap_page.rs`). Anything matched by no rule is MISSING — never silently
dropped — and every unmatched key is listed in the report.

Determinism: the key set is the union of the 19 files, ids are sorted, and the
file is rewritten only from the source data, so two runs give the same sha256.
"""
import hashlib
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIST = os.path.join(ROOT, "re/vendor/app_v4/resources/app/dist/js")
MANIFEST = os.path.join(ROOT, "re/analysis/inventory/ui.json")
OUT = os.path.join(ROOT, "re/analysis/coverage/ui-string.jsonl")
GUI = os.path.join(ROOT, "crates/epomaker-gui/src")

EXPECTED_KEYS = 1589
EXPECTED_ENTRIES = 30184


# --------------------------------------------------------------------------
# JS object-literal reader (only what these chunks use: identifiers, quoted
# keys, string/template values). Line numbers come from the raw text.
# --------------------------------------------------------------------------
_ESC = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "0": "\0"}


def _read_string(text, i):
    quote = text[i]
    i += 1
    out = []
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "\\":
            i += 1
            if i >= n:
                break
            e = text[i]
            if e == "u":
                if text[i + 1] == "{":
                    end = text.index("}", i)
                    out.append(chr(int(text[i + 2:end], 16)))
                    i = end + 1
                else:
                    out.append(chr(int(text[i + 1:i + 5], 16)))
                    i += 5
                continue
            if e == "x":
                out.append(chr(int(text[i + 1:i + 3], 16)))
                i += 3
                continue
            out.append(_ESC.get(e, e))
            i += 1
            continue
        if ch == quote:
            return "".join(out), i + 1
        out.append(ch)
        i += 1
    raise ValueError("string não terminou (offset %d)" % i)


def _skip_ws(text, j):
    n = len(text)
    while j < n:
        c = text[j]
        if c in " \t\r\n":
            j += 1
        elif text.startswith("//", j):
            nl = text.find("\n", j)
            j = n if nl < 0 else nl + 1
        elif text.startswith("/*", j):
            close = text.find("*/", j + 2)
            j = n if close < 0 else close + 2
        else:
            break
    return j


def read_object(text, start):
    """Return [(key, value, line)] for the object literal at text[start]=='{'."""
    if text[start] != "{":
        raise ValueError("esperava '{' em %d" % start)
    n = len(text)
    i = start + 1
    items = []
    while True:
        i = _skip_ws(text, i)
        if i >= n:
            raise ValueError("fim do arquivo dentro do objeto")
        if text[i] == "}":
            return items
        line = text.count("\n", 0, i) + 1
        if text[i] in "\"'":
            key, i = _read_string(text, i)
        else:
            j = i
            while j < n and (text[j].isalnum() or text[j] in "_$-" or ord(text[j]) > 127):
                j += 1
            if j == i:
                raise ValueError("chave inválida na linha %d" % line)
            key = text[i:j]
            i = j
        i = _skip_ws(text, i)
        if i >= n or text[i] != ":":
            raise ValueError("esperava ':' para %r" % key)
        i = _skip_ws(text, i + 1)
        if text[i] in "\"'`":
            value, i = _read_string(text, i)
        else:
            raise ValueError("valor não-string para %r na linha %d" % (key, line))
        items.append((key, value, line))
        i = _skip_ws(text, i)
        if i < n and text[i] == ",":
            i += 1
            continue
        if i < n and text[i] == "}":
            return items
        raise ValueError("esperava ',' ou '}' na linha %d" % line)


def load_locale(path):
    text = open(path, encoding="utf-8").read()
    m = re.search(r"\{", text)
    if not m:
        raise ValueError("sem objeto literal em %s" % path)
    items = read_object(text, m.start())
    table = {}
    for key, value, line in items:
        if key in table:
            raise ValueError("chave duplicada %r em %s:%d" % (key, path, line))
        table[key] = (value, line)
    return table


# --------------------------------------------------------------------------
# Our side: a (file, needle) pair is resolved to "file:line" by searching the
# exact string now. A needle that no longer exists turns the item MISSING
# instead of leaving a dead line citation behind.
# --------------------------------------------------------------------------
def ours(file_name, needle):
    return ("gui", file_name, needle)


def ours_symbol(file_name, needle):
    """Agulha de símbolo (fn/const/chamada) — não exige literal entre quotes."""
    return ("sym", file_name, needle)


def _lines(file_name, cache):
    path = os.path.join(GUI, file_name)
    if path not in cache:
        cache[path] = open(path, encoding="utf-8").read().split("\n")
    return cache[path]


def ours_line(file_name, needle, cache={}):
    lines = _lines(file_name, cache)
    hits = []
    for number, line_text in enumerate(lines, 1):
        stripped = line_text.lstrip()
        if stripped.startswith("//"):
            continue
        if needle in line_text and '"' in line_text:
            hits.append(number)
    if not hits:
        return None, "símbolo sumiu: %r não existe mais em %s" % (needle, file_name)
    note = None
    if len(hits) > 1:
        note = (
            "agulha ambígua: %r aparece %d vezes em %s; usei a primeira (linha %d)"
            % (needle, len(hits), file_name, hits[0])
        )
    return "crates/epomaker-gui/src/%s:%d" % (file_name, hits[0]), note


CODEC = os.path.join(ROOT, "crates/royuan-codec/src")


def ours_codec(file_name, needle):
    """Âncora no crate royuan-codec (ex.: a tabela `Effect` de effects.rs)."""
    return ("codec", file_name, needle)


def codec_line(file_name, needle, cache={}):
    """Resolve um literal/linha de `crates/royuan-codec/src/<file>` para file:line."""
    path = os.path.join(CODEC, file_name)
    if path not in cache:
        cache[path] = open(path, encoding="utf-8").read().split("\n")
    hits = []
    for number, line_text in enumerate(cache[path], 1):
        if line_text.lstrip().startswith("//"):
            continue
        if needle in line_text:
            hits.append(number)
    if not hits:
        return None, "símbolo sumiu: %r não existe mais em %s" % (needle, file_name)
    text = "crates/royuan-codec/src/%s:%d" % (file_name, hits[0])
    if len(hits) > 1:
        return text, "agulha ambígua: %r aparece %d vezes em %s; usei a linha %d" % (
            needle, len(hits), file_name, hits[0])
    return text, None


def ours_repo(rel, needle):
    """Âncora fora da GUI (daemon/CLI), caminho relativo à raiz do repo."""
    return ("repo", rel, needle)


def repo_line(rel, needle, cache={}):
    path = os.path.join(ROOT, rel)
    if path not in cache:
        cache[path] = open(path, encoding="utf-8").read().split("\n")
    hits = []
    for number, line_text in enumerate(cache[path], 1):
        if line_text.lstrip().startswith("//"):
            continue
        if needle in line_text:
            hits.append(number)
    if not hits:
        return None, "símbolo sumiu: %r não existe mais em %s" % (needle, rel)
    text = "%s:%d" % (rel, hits[0])
    if len(hits) > 1:
        return text, "agulha ambígua: %r aparece %d vezes em %s; usei a linha %d" % (
            needle, len(hits), rel, hits[0])
    return text, None


def effect_variant(variant):
    """Linha da variante no `pub enum Effect` (não nas tabelas key/en/zh)."""
    return ("codec_enum", "effects.rs", variant)


def enum_variant_line(file_name, variant, cache={}):
    """Resolve `    Variant,` (linha exata) no enum — não as tabelas ALL/key/en."""
    path = os.path.join(CODEC, file_name)
    if path not in cache:
        cache[path] = open(path, encoding="utf-8").read().split("\n")
    needle = variant + ","
    hits = [n for n, text in enumerate(cache[path], 1) if text.strip() == needle]
    if not hits:
        return None, "variante sumiu: %r não existe em %s" % (variant, file_name)
    text = "crates/royuan-codec/src/%s:%d" % (file_name, hits[0])
    if len(hits) > 1:
        return text, "variante %r aparece %d vezes em %s; usei a linha %d" % (
            variant, len(hits), file_name, hits[0])
    return text, None


def symbol_line(file_name, needle, cache={}):
    """Como `ours_line`, mas aceita símbolo que não está numa linha com string."""
    lines = _lines(file_name, cache)
    hits = []
    for number, line_text in enumerate(lines, 1):
        stripped = line_text.lstrip()
        if stripped.startswith("//"):
            continue
        if needle in line_text:
            hits.append(number)
    if not hits:
        return None, "símbolo sumiu: %r não existe mais em %s" % (needle, file_name)
    note = None
    if len(hits) > 1:
        note = (
            "agulha ambígua: %r aparece %d vezes em %s; usei a primeira (linha %d)"
            % (needle, len(hits), file_name, hits[0])
        )
    return "crates/epomaker-gui/src/%s:%d" % (file_name, hits[0]), note


# --------------------------------------------------------------------------
# Rule table. First match wins; `pattern` is searched in "<key>\n<english>".
# Status vocabulary is exactly the schema's four values.
# --------------------------------------------------------------------------
OOS_AI = ("OUT_OF_SCOPE", None,
          "assistente/geração por IA do app oficial; decisão registrada: IA fora do escopo")
OOS_ACCOUNT = ("OUT_OF_SCOPE", None,
               "conta do fornecedor (login/registro): sem nuvem, decisão em about_page.rs")
OOS_COMMUNITY = ("OUT_OF_SCOPE", None,
                 "community/galeria do fornecedor: sem nuvem, decisão em about_page.rs")
OOS_OTA = ("OUT_OF_SCOPE", None,
           "OTA/bootloader fora do escopo; a decisão está em about_page.rs")
OOS_CLOUD = ("OUT_OF_SCOPE", None,
             "sincronização com servidor do fornecedor; nosso app não abre rede por decisão")
OOS_WIN = ("OUT_OF_SCOPE", None,
           "integração com o SO Windows (Dynamic Lighting/canvas do sistema), não é HID")
OOS_PROMO = ("OUT_OF_SCOPE", None,
             "conteúdo promocional/parceria embutido no app oficial, sem hardware nosso")
OOS_LEGAL = ("OUT_OF_SCOPE", None,
             "texto legal do app oficial (termos de uso), não é funcionalidade")

# Decisões de produto registradas (valem para componentes e textos, na mesma
# redação): LightSync e o seletor de idioma do app não são lacunas.
OOS_LIGHTSYNC = ("OUT_OF_SCOPE", None,
                 "LightSync (灯光协同) sincroniza a luz entre dois dispositivos — exige um "
                 "segundo teclado/mouse no mesmo PC (hardware de terceiro); "
                 "decisão registrada: fora do escopo")
OOS_APP_LANGUAGE = ("OUT_OF_SCOPE", None,
                    "decisão registrada: interface única em PT-BR — o seletor de idioma do "
                    "app não é item de produto (o idioma da tela é do dispositivo)")

# --------------------------------------------------------------------------
# (0) Correção de premissa: os rótulos de iluminação NÃO são "modos ausentes".
# O campo de modo aceita 26 identidades (0..=25; `LightUserColor` é 25 no gen2 e
# 66 no yc500) — `crates/royuan-codec/src/effects.rs::Effect::ALL`. Rótulos que
# parecem efeito mas não são id dessa tabela são de OUTRA família (o dicionário
# do fornecedor em `index.e985458e.js:386`), nomes de switch/campo, ou valores
# de `option`. Estes textos têm de ser COVERED (id real) ou OUT_OF_SCOPE (com a
# evidência), nunca MISSING como se faltasse o modo. Vêm antes de tudo para
# vencer a regra genérica "rótulo de iluminação sem par".
EFFECT_TABLE = [
    # rótulos, variante de Effect, id base no fio (effects.rs)
    (("Off", "LightOff"), "Off", 0),
    (("Always On", "LightAlwaysOn", "Steady"), "AlwaysOn", 1),
    (("Breathing", "Dynamic Breathing", "Breath", "LightBreath"), "Breathing", 2),
    (("Spectrum Cycle", "Spectrum", "Neon", "LightNeon"), "SpectrumCycle", 3),
    (("Wave", "LightWave"), "Wave", 4),
    (("Ripple", "Ripple Wave", "LightRipple"), "Ripple", 5),
    (("Starlight", "LightRaindrop"), "Starlight", 6),
    (("Stream", "Snake", "LightSnake"), "Stream", 7),
    (("Shadow", "LightPressAction"), "Shadow", 8),
    (("Mountain Wave", "LightConverage"), "MountainWave", 9),
    (("Sine Wave", "LightSineWave"), "SineWave", 10),
    (("Color Spring", "LightKaleidoscope"), "ColorSpring", 11),
    (("Flower Wave", "LightLineWave"), "FlowerWave", 12),
    (("Custom", "LightUserPicture", "LightYC3123UserPicture"), "Custom", 13),
    (("Kill Two Birds", "Laser", "LightLaser"), "KillTwoBirds", 14),
    (("Circle Wave", "LightCircleWave"), "CircleWave", 15),
    (("Colorful Cross", "LightDazzing"), "ColorfulCross", 16),
    (("Snow Fall", "Snowfall", "LightRainDown"), "SnowFall", 17),
    (("Meteor", "Shooting Star", "LightMeteor"), "Meteor", 18),
    (("Traceless Snowstep", "LightPressActionOff"), "TracelessSnowstep", 19),
    (("Music Follow 3", "LightMusicFollow3"), "MusicFollow3", 20),
    (("Light Shadow", "Light & Shadow", "LightScreenColor"), "LightShadow", 21),
    (("Music Follow", "Music Follow 2", "LightMusicFollow2"), "MusicFollow2", 22),
    (("Train", "LightTrain"), "Train", 23),
    # Fireworks é o rótulo antigo do id 24 (LightFireWorks = Endless); o mesmo
    # modo, não um efeito extra. effects.rs recusa o rótulo na decodificação,
    # mas o id que ele nomeia é 24.
    (("Endless", "Fireworks", "LightFireWorks"), "Endless", 24),
    (("Light Effect Edit", "LightUserColor"), "UserColor", 25),
]

OOS_OTHER_FAMILY = (
    "OUT_OF_SCOPE", None,
    "rótulo de efeito de outra família no dicionário do fornecedor "
    "(index.e985458e.js:386); não é id das 26 identidades de Effect::ALL "
    "(effects.rs), então não vira byte de modo")

OOS_OPTION_VALUE = (
    "OUT_OF_SCOPE", None,
    "valor de `option` do efeito 13 (Custom) / 5 (Ripple) no SET_LEDPARAM, "
    "não um modo separado; a tabela de 26 ids de effects.rs não o contém "
    "(doc em effects.rs:52-56)")

OOS_SWITCH_NAME = (
    "OUT_OF_SCOPE", None,
    "nome de switch/campo de comando do fornecedor (LightType/LightColor/…), "
    "não um modo do campo de efeito; o modo é uma das 26 identidades de "
    "effects.rs")

OOS_CYCLE_KEY = (
    "OUT_OF_SCOPE", None,
    "tecla de ciclo/direção do fornecedor (brilho, cor, efeito, sentido), "
    "não um modo; o efeito é escolhido direto no combo de 26 ids de effects.rs")

EVIDENCE_RULES = []

for _labels, _variant, _wire_id in EFFECT_TABLE:
    for _label in _labels:
        EVIDENCE_RULES.append((
            r"^%s$" % re.escape(_label),
            ("COVERED", effect_variant(_variant),
             "modo %d de Effect::ALL (%s): identidade real do campo de efeito "
             "(effects.rs), não uma lacuna de iluminação" % (_wire_id, _variant)),
        ))

EVIDENCE_RULES += [
    # ------------------------------------------- rótulos de outra família
    (r"^Snake Game$", OOS_OTHER_FAMILY),
    (r"^Waterfall$", OOS_OTHER_FAMILY),
    (r"^Ring Waterfall$", OOS_OTHER_FAMILY),
    (r"^Oblique Wave$", OOS_OTHER_FAMILY),
    (r"^(Lightning|Spiral|Shine)$", OOS_OTHER_FAMILY),
    (r"^(Color Flow|Multicolor|Dual Effect|Double Star|Star Attraction|Tap Wave)$",
     ("OUT_OF_SCOPE", None,
      "rótulo da lista de efeitos de outro modelo do fornecedor; não é um dos "
      "26 ids de Effect::ALL (effects.rs), então não vira byte de modo")),
    # valor de option, não modo
    (r"^(Pattern [1-5]|Custom [1-3])$", OOS_OPTION_VALUE),
    # Spread é o efeito de luz lateral LightFlowers (SledEffect::Flowers)
    (r"^Spread$",
     ("COVERED", ours_codec("effects.rs", "    Flowers,"),
      "LightFlowers do fornecedor é luz lateral (`SledEffect::Flowers`, "
      "SET_SLEDPARAM 0x08 em effects.rs), não modo do LEDPARAM principal")),
    # ------------------------------------------- switches e campos
    (r"^(Light Switch|Set Light Type|Set Light Color|Set Light Brightness|"
     r"Set Light Option|Set Light Speed|Toggle Light Color Type)$", OOS_SWITCH_NAME),
    (r"^(Brightness Up|Brightness Down|Brightness up|Brightness down|Brightness Loop|"
     r"Color Loop|Color Inc|Color Dec|Effect Inc|Effect Dec|Effect Loop|"
     r"Direction Left|Direction Right|Direction Loop)$", OOS_CYCLE_KEY),
    (r"^(Clockwise|Counterclockwise|Intersect|Inward|Outward|Round|Separate|Upright|Z-shape)$",
     OOS_CYCLE_KEY),
    (r"^Rainbow$",
     ("COVERED", ours_symbol("light_page.rs", "RANDOM_COLOR_FLAG"),
      "arco-íris é a flag RANDOM_COLOR_FLAG (nibble dazzle) do SET_LEDPARAM, "
      "não um modo da lista de 26")),
    # economia de energia: codec/GUI expõem leitura (gen2 0x85) e escrita (yc500 0x06)
    (r"^Power Saving Mode$",
     ("PARTIAL", ours_symbol("light_page.rs", "PowerSaveReadOnly"),
      "power save é lido no gen2 (0x85, somente leitura) e escrito no yc500 "
      "(0x06); a tela não bloqueia a edição durante o modo")),
    (r"^Power saving mode does not allow setting light effects$",
     ("PARTIAL", ours_symbol("light_page.rs", "PowerSaveReadOnly"),
      "o power save existe no codec/tela; a restrição de não editar durante o "
      "modo não é imposta pela GUI")),
    (r"^Untitled lighting effect$",
     ("COVERED", ours("screen_page.rs", "screen.work.save_button"),
      "obra sem nome é gravada com nome padrão pelo artlib (ArtDoc::save)")),
    (r"^(Please return to the light editing page for editing|"
     r"Please save after editing in the light editor page)$",
     ("PARTIAL", ours("screen_page.rs", "screen.work.save_button"),
      "o editor salva a obra (artlib); não há o aviso de navegação entre páginas "
      "do app web")),
    # ------------------------------------------- tela: fps, relógio, widget
    (r"^Frame Rate：$",
     ("COVERED", ours("screen_page.rs", ".suffix(\" fps\")"),
      "o atraso do quadro vira taxa em fps pelo controle da tela "
      "(screen.rs::fps_from_delay/fps_range/delay_from_fps)")),
    (r"^Clock$",
     ("COVERED", ours("screen.rs", "ScreenKind::Clock => \"relógio\""),
      "widget de relógio da tela (`ScreenKind::Clock`); a hora vai no frame 0x28 "
      "(SimpleCommand::Clock)")),
    (r"^Sync Screen Time$",
     ("COVERED", ours("screen_page.rs", "screen.playback.sync_button"),
      "o botão envia a hora local no frame 0x28 (SimpleCommand::Clock)")),
    (r"^CPU$",
     ("OUT_OF_SCOPE", None,
      "widget de CPU do painel do fornecedor; nosso painel expõe relógio "
      "(screen.rs ScreenKind::Clock), não o widget de uso de CPU")),
    # ------------------------------------------- desenho: pincel/borracha/obras
    (r"^Eraser$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.clear_layer_button"),
      "a ferramenta borracha existe no editor por tecla (perkey.rs::Tool, "
      "erase/apply_slots)")),
    (r"^Drawing Board$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.add_layer_button"),
      "o editor de desenho da tela tem pincel, borracha e até 5 camadas "
      "(perkey.rs::Layer/PerKeyFrame.layers)")),
    (r"^Undo$|^Redo$",
     ("PARTIAL", ours("screen_page.rs", "screen.animation.list_button"),
      "o editor pinta por camada; não há pilha de desfazer/refazer")),
    (r"^(Save Image|Save Animation|New Image|New Animation|Image Name|Animation Name)$",
     ("COVERED", ours_symbol("artlib.rs", "pub fn save"),
      "a obra é gravada em disco, create-only com hash, pelo artlib "
      "(ArtDoc::save/hash_text; botão 'Salvar obra')")),
    (r"^Light Description$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.description_hint"),
      "o editor tem o campo descrição da obra (artlib::ArtDoc.description)")),
    (r"^Light Name$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.name_hint"),
      "o editor tem o campo nome da obra (artlib::ArtDoc.name)")),
    (r"^Light Effect already exists$",
     ("COVERED", ours_symbol("artlib.rs", "pub fn save"),
      "a gravação é create-only: o mesmo nome nunca é sobrescrito "
      "(artlib::ArtDoc::save)")),
    (r"^(Light Effect Share|Dynamic Light Effect Share|Static Light Effect Share)$",
     OOS_COMMUNITY),
    (r"^(Lighting effect)$",
     ("PARTIAL", ours("light_page.rs", "SET_LEDPARAM"),
      "o efeito é editável e enviado no SET_LEDPARAM; o rótulo do fornecedor "
      "aqui é nome de obra gerada, sem par literal")),
    (r"^Light Green$",
     ("COVERED", ours("light_page.rs", "light.works.mode_custom_colour"),
      "a cor da luz é escolhida em RGB (SET_LEDPARAM), incluindo o verde")),
    # ------------------------------------------- calibração: presets e RT
    (r"^Comfort Mode$",
     ("COVERED", ours("calibration_page.rs", "name: \"Beginner\""),
      "preset Comfort de SENSITIVITY_PRESETS (calibration_page.rs)")),
    (r"^Game Mode$|^Gaming Mode$",
     ("COVERED", ours("calibration_page.rs", "name: \"Sensitive\""),
      "preset Game de SENSITIVITY_PRESETS (calibration_page.rs)")),
    (r"^Office Mode$",
     ("COVERED", ours("calibration_page.rs", "name: \"Beginner\""),
      "preset Office de SENSITIVITY_PRESETS (calibration_page.rs)")),
    (r"^Sensitive Mode$",
     ("COVERED", ours_codec("magnetism_ctl.rs", "    Sensitive,"),
      "modo Sensitive de KeyMagnetismMode (magnetism_ctl.rs), aplicado pelo preset")),
    (r"^Custom Mode$",
     ("COVERED", ours_codec("magnetism_ctl.rs", "    Custom,"),
      "modo Custom de KeyMagnetismMode (magnetism_ctl.rs)")),
    (r"^Game Configuration$",
     ("COVERED", ours("calibration_page.rs", "name: \"Sensitive\""),
      "configuração de jogo é o preset Game (SENSITIVITY_PRESETS)")),
    (r"^Beginner Configuration$",
     ("PARTIAL", ours_symbol("calibration_page.rs", "SENSITIVITY_PRESETS"),
      "temos presets Comfort/Game/Office; o 'Beginner' do fornecedor não tem par "
      "dedicado, mas o preset Comfort cobre o mesmo perfil")),
    (r"^Ultimate Configuration$",
     ("PARTIAL", ours_symbol("calibration_page.rs", "SENSITIVITY_PRESETS"),
      "temos presets Comfort/Game/Office; o 'Ultimate' do fornecedor não tem par "
      "dedicado")),
    (r"^Hunting Shark Competitive Mode$",
     ("PARTIAL", ours_codec("magnetism_ctl.rs", "    Custom,"),
      "o modo Custom de KeyMagnetismMode existe; não há preset dedicado a este "
      "perfil competitivo")),
    (r"^RT Stab$|^RTStab \(RT Stable Increase Algorithm\)$|^When RT Stab is turned on",
     ("COVERED", ours_symbol("calibration_page.rs", "MAX_RT_STAB_MS"),
      "RT Stab é o byte de estabilização (MAX_RT_STAB_MS=125, passo 25) do "
      "SET_KBOPTION; o preset grava")),
    (r"^Anti-Accidental Trigger Mode$",
     ("COVERED", ours("calibration_page.rs", "anti-toque"),
      "o anti-toque é campo do preset/KBOPTION (calibration_page.rs)")),
    (r"^Rapid Trigger will only reset",
     ("COVERED", ours("calibration_page.rs", "calibration.rt_card.stream_label"),
      "o fluxo RT contínuo existe como MagnetAction::Stream (SET_MAGNETISM_REPOR 0x1B)")),
    (r"^(Designed for players who seek the ultimate speed|Optimized for gaming)",
     ("COVERED", ours("calibration_page.rs", "name: \"Sensitive\""),
      "é a descrição do preset Game (SENSITIVITY_PRESETS)")),
    (r"^Simulates the trigger sensitivity of a mechanical keyboard",
     ("COVERED", ours("calibration_page.rs", "name: \"Beginner\""),
      "é a descrição do preset Office (SENSITIVITY_PRESETS)")),
    (r"Keystroke Calibration Operation Guide|press each key to the bottom lightly|"
     r"press each key lightly",
     ("COVERED", ours("calibration_page.rs", "calibration.phase.pressing"),
      "o assistente de calibração por tecla existe (PressAssistant/AssistantPhase, "
      "3 fases)")),
]



DECISION_RULES = [
    (r"^lightSync_|灯光协同|光影模式|律动模式|设备预览|多端协同|打破品牌壁垒|"
     r"Brand barriers|Light Sync|Light sync mode|multi-device coordination",
     OOS_LIGHTSYNC),
    (r"^切换语言$|^语言切换$|^切换语言成功$|^切换语言失败$|^Switch Language$|"
     r"^Language switched successfully$|^Chinese Simplified$|^中文简体$",
     OOS_APP_LANGUAGE),
    (r"Multi-language chat generation|Conversational generation tool powered by NLP",
     OOS_AI),
]


LIGHT_MISSING = ("MISSING", None,
                 "rótulo de iluminação sem par no catálogo da aba Iluminação "
                 "(EFFECTS/COVERAGE_TEXT de light_page.rs)")
SWITCH_MISSING = ("MISSING", None,
                  "nome de switch da biblioteca do fornecedor sem entrada nas 136 "
                  "switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 "
                  "entradas); não há nome/chave para citar como par")

M_TAB = {"MISSING": "MISSING", "PARTIAL": "PARTIAL", "COVERED": "COVERED"}

# --------------------------------------------------------------------------
# (6b) rótulos do dicionário do fornecedor sem switchType publicado.
#
# O enum `Fk` do driver (index.e985458e.js:40) publica exatamente 136 nomes de
# switchType, cada um com um id numérico; o campo `switch_types` de um registro
# de modelo carrega esses ids, nunca um nome livre. Um rótulo do dicionário que
# não é membro desse enum não tem switchType nem campo a que se ligar — ligar
# um id "parecido" seria inventar o par.
#
# A ausência é conferida a cada execução, não afirmada: se o nome entrar no
# enum (o fornecedor publicar o switchType), a regra não se aplica e o item
# volta a ser avaliado pelas tabelas normais. Um nome que seja a MESMA etiqueta
# sem o sufixo genérico (`紫焰` x `紫焰磁轴`) tem par real: fica ABERTO com o
# par nomeado, porque a decisão de ligá-lo não é desta tabela.
VENDOR_DRIVER = os.path.join(
    ROOT, "re/vendor/app_v4/resources/app/dist/js/index.e985458e.js")
VENDOR_DRIVER_LINE = 40
SWITCH_TYPE_BLOCK = "var Fk="
_SWITCH_ENUM_CACHE = []


def _switch_enum():
    """{nome: id} dos 136 switchTypes, lido do enum `Fk` agora (ou None)."""
    if _SWITCH_ENUM_CACHE:
        return _SWITCH_ENUM_CACHE[0]
    try:
        text = open(VENDOR_DRIVER, encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    lines = text.split("\n")
    if len(lines) < VENDOR_DRIVER_LINE:
        return None
    line = lines[VENDOR_DRIVER_LINE - 1]
    start = line.find(SWITCH_TYPE_BLOCK)
    if start < 0:
        return None
    end = line.find("(Fk||{})", start)
    if end < 0:
        return None
    members = re.findall(r'e\[e\.([^=\]]+)=(\d+)\]="([^"]*)"', line[start:end])
    enum = {name: int(value) for name, value, _text in members}
    _SWITCH_ENUM_CACHE.append(enum)
    return enum


def _switch_core(name):
    """Nome sem o sufixo genérico (轴/磁轴/开关/switch/axis/magnetic)."""
    return re.sub(r"(磁轴|开关|轴|switch|axis|magnetic)$", "", name.strip(), flags=re.I)


# As 16 chaves do dicionário que nomeiam switch/axis sem switchType publicado.
UNPUBLISHED_SWITCH_KEYS = {
    "全POM万磁王轴", "触底磁轴", "璃晶磁轴", "翠玉", "Epomaker赤霄磁轴", "海木",
    "星际磁轴PRO", "万磁Gaming", "水星磁轴", "Mi轴", "水蜜桃静音轴", "POM万磁王",
    "紫焰", "紫星轴", "静音磁轴", "TTC兵王磁轴Pro",
}
# Os 4 rótulos soltos: não nomeiam switch nem campo (tecla 50%, fragmento,
# cor de usuário, kit).
LOOSE_DICT_KEYS = {"50", "带", "USER", "QuantumMechanicalKit"}


def _unpublished_switch(key, source):
    """(status, reason) para os 20 rótulos, ou None se o par existir.

    `source` é o arquivo:linha do dicionário onde o nome vive (calculado no
    main). Devolver None mantém o item nas tabelas normais — nenhum rótulo é
    marcado por engano.
    """
    enum = _switch_enum()
    if not enum or len(enum) != 136:
        return None
    if key in enum:  # o fornecedor publicou o switchType: não é este caso
        return None
    if key in LOOSE_DICT_KEYS:
        what = {
            "50": "chave numérica cujo valor é o fragmento ` 50 ` (rótulo de tecla 50%)",
            "带": "chave cujo valor em inglês é vazio (fragmento de string)",
            "USER": "chave da cor de usuário (valor `用户`/`User`)",
            "QuantumMechanicalKit": "nome de kit (valor `Quantum Mechanical Kit`)",
        }[key]
        return ("OUT_OF_SCOPE",
                "rótulo solto do dicionário do fornecedor (%s): %s; não é membro dos "
                "%d switchTypes do driver (enum Fk, index.e985458e.js:%d) nem campo do "
                "registro de device (switch_types só carrega id de 0 a 157), e nenhum "
                "SET/GET o nomeia — não há switchType nem campo a ligar"
                % (source, what, len(enum), VENDOR_DRIVER_LINE))
    if key not in UNPUBLISHED_SWITCH_KEYS:
        return None
    core = _switch_core(key)
    pair = sorted(
        (name, value) for name, value in enum.items() if _switch_core(name) == core
    )
    if pair:
        name, value = pair[0]
        return ("MISSING",
                "rótulo do dicionário do fornecedor (%s) tem par real no catálogo "
                "(switchType%d, %s, switch_catalog.rs); a chave só omite o sufixo "
                "genérico e a regra não liga por aproximação — fica aberto para "
                "decisão explícita" % (source, value, name))
    near = sorted(
        (name, value) for name, value in enum.items() if key in name or name in key
    )
    near_text = ""
    if near:
        name, value = near[0]
        near_text = (
            "o membro mais próximo é %s (id %d), que nomeia outro produto; " % (name, value)
        )
    return ("OUT_OF_SCOPE",
            "nome de switch do dicionário do fornecedor (%s) sem switchType publicado: "
            "não é membro dos %d switchTypes do driver (enum Fk, "
            "index.e985458e.js:%d), %snenhum registro de modelo publica switch_types "
            "com este nome e nenhum SET/GET o nomeia — não existe switchType nem campo "
            "correspondente a ligar"
            % (source, len(enum), VENDOR_DRIVER_LINE, near_text))

# Recuo por arma (弹方案): a aba Recuo (recoil_page.rs) edita os 16 slots e
# monta as páginas 0x09/0x89; o que continua fora é o keycode Gun Switch do
# fornecedor, que não existe na tabela de 126 do codec.


# --------------------------------------------------------------------------
# (2) onda "editor por tecla, GIF, munição, popup de calibração, menu do slot".
# Estas regras vêm ANTES das tabelas por tela: o que a onda implementou não
# herda o veredito velho da tela, e o que ela NÃO implementou não herda o
# COVERED da tela. Cada agulha é um literal real de screen_page.rs / screen.rs
# / remap_page.rs / keyboard.rs / calibration_page.rs, resolvido a cada
# execução — literal que sumir vira MISSING pelo `classify`.
WAVE_RULES = [
    # correção do item que estava MISSING por uma premissa errada: o "Auto Detect"
    # do fornecedor não é o languageCode "auto" (seletor de idioma) nem um
    # interruptor de auto-OS — a chave é órfã no bundle e o bloco de i18n dela é o
    # da página magnética. O que temos é detecção automática de FAMÍLIA pelo par
    # USB no catálogo (profile_presets::auto_detect_family), mostrada em Ajustes
    # como "auto-detectada no catálogo"; ela não detecta tipo de switch nem travel.
    (r"^自动识别$|^Auto Detect$",
     ("PARTIAL", ours_symbol("profile_presets.rs", "pub fn auto_detect_family"),
      "a detecção automática é de família/protocolo pelo par USB no catálogo "
      "(VID:PID -> gen2/yc500/ch585), exibida em Ajustes como \"auto-detectada no "
      "catálogo\"; não há detecção automática do tipo de switch, do travel nem do SO")),

    # ---------------------------------------- editor de imagem por tecla
    # (screen_page.rs::perkey_card, perkey.rs::PerKeyArt)
    (r"^Add Frame$", ("COVERED", ours("screen_page.rs", "screen.frame_add_button"),
                      "editor por tecla: '＋ quadro' cria um quadro apagado depois do atual "
                      "(PerKeyArt::add_frame)")),
    (r"^Remove Frame$", ("COVERED", ours("screen_page.rs", "screen.frame_remove_button"),
                         "'Remover' apaga o quadro selecionado; o último não sai "
                         "(PerKeyArt::remove_frame)")),
    (r"^Copy Previous Frame$", ("COVERED", ours("screen_page.rs", "screen.frame_duplicate_button"),
                                "'Duplicar' copia o quadro atual para o lado; copiar o anterior é "
                                "selecioná-lo e duplicar (PerKeyArt::duplicate_frame)")),
    (r"^Clear Current Frame$", ("COVERED", ours("screen_page.rs", "screen.frame_clear_button"),
                                "'Limpar quadro' apaga o traço do quadro selecionado "
                                "(PerKeyArt::clear_frame)")),
    (r"^Delete All Frames$", ("PARTIAL", ours("screen_page.rs", "screen.frame_clear_button"),
                              "não há 'apagar todos os quadros': Remover para no último e a arte "
                              "nunca fica sem quadro")),
    (r"^Brush$", ("COVERED", ours("screen_page.rs", "screen.perkey.grid_hover"),
                  "o pincel é o arrasto sobre a grade de LEDs: cada tecla sob o traço recebe a "
                  "cor (PerKeyArt::paint_slots)")),
    (r"^Frame Rate：$", ("COVERED", ours("screen_page.rs", "screen.perkey.preview_line"),
                         "a prévia mostra 'quadro N de M'; o contador é o tamanho da arte")),
    (r"^Image Interval$", ("COVERED", ours("screen_page.rs", "screen.perkey.card_subtitle"),
                           "o atraso é por quadro, de 1 a 255 ms (PerKeyArt::set_delay), como o "
                           "intervalo do fornecedor")),
    (r"^Preview Animation$", ("COVERED", ours("screen_page.rs", "screen.perkey.preview_line"),
                              "a prévia animada percorre os quadros pelo atraso de cada um "
                              "(PerKeyArt::preview_index)")),
    (r"^Hide frame rate$|^All frame rates$",
     ("COVERED", ours_symbol("screen_page.rs", "pub fn rate_toggle_label"),
      "a taxa da tela tem alternância explícita: o botão diz 'Mostrar taxa'/'Ocultar taxa' "
      "(rate_toggle_label) e com ela oculta a linha diz que o valor é derivado do atraso "
      "(rate_hidden_line); o valor em si é rate_line(delay), 0 ms nunca é inventado")),
    (r"^At least two frames are required to generate animation$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.one_frame_note"),
      "um quadro vai como imagem estática; o atraso só vale a partir do segundo")),
    (r"^Frame count exceeds maximum limit$",
     ("COVERED", ours("screen_page.rs", "screen.perkey.frame_ceiling_error"),
      "o teto é o max_frames do painel; passar dele é recusado antes de montar o plano")),
    (r"^Auto fill frame$|^Auto generate frame animation$",
     ("MISSING", None,
      "não há preenchimento/geração automática de quadros: cada quadro é pintado à mão na grade")),
    (r"^Preview failed$",
     ("PARTIAL", ours_symbol("screen_page.rs", "pub(crate) fn draw_rate_frame_preview"),
      "a prévia do quadro em envio desenha a arte do rascunho sob a legenda 'prévia do "
      "quadro atual · N de M (somente o rascunho)' (frame_preview_caption); sem painel "
      "publicado a área fica vazia e não há mensagem própria de falha")),

    # biblioteca de obras (nome, miniatura, lista, apagar) — não existe
    (r"^Image Name$|^Animation Name$|^New Image$|^New Animation$|^Save Image$|^Save Animation$|"
     r"保存图片|保存动画|新的图片|新的动画|图片名称|动画名称",
     ("MISSING", None,
      "não há biblioteca de obras: o editor por tecla monta os quadros e envia com confirmação, "
      "sem salvar, nomear, listar nem apagar obra")),

    # ---------------------------------------- GIF/BMP na tela
    # (screen.rs::is_gif/decode_gif_frames/gif_delay_ms, screen_page.rs::load_animation_file)
    (r"^Cannot recognize this GIF image\. Please upload it again\.$",
     ("COVERED", ours("screen_page.rs", "screen.animation.choose_dir_error"),
      "GIF é lido por assinatura (is_gif) e decodificado quadro a quadro com o atraso do arquivo; "
      "arquivo inválido devolve o erro do decodificador")),
    (r"^Successfully loaded to canvas\.$",
     ("PARTIAL", ours("screen_page.rs", "Imagem na tela"),
      "o arquivo carrega na lista de quadros; não há canvas livre para posicionar a imagem")),
    (r"^Please save after editing the canvas\.$",
     ("MISSING", None,
      "não há 'salvar após editar o canvas': o plano vai direto para a confirmação, sem "
      "biblioteca de obras")),

    # ------------------- assistente de clique L/R e macro por botão
    # (click_assist.rs::click_bind/macro_bind, remap_page.rs::remap_tab)
    (r"^Left Click$|^Right Click$|^鼠标左键$|^鼠标右键$",
     ("COVERED", ours_symbol("click_assist.rs", "pub fn click_bind"),
      "o assistente de clique L/R vincula ButtonFunction::Left/Right (01 00 F0 00 / "
      "01 00 F1 00) ao botão escolhido da tabela dos 16, com índice e perfil validados")),
    (r"^Mouse Functions$|^鼠标功能$",
     ("COVERED", ours_symbol("remap_page.rs", "pub fn presets"),
      "o seletor de função do remapeamento lista esquerdo/direito/meio, voltar/avançar, "
      "roda, DPI e perfil; o campo aceita também fire/macro/combo")),
    (r"^Mouse Button$|^鼠标按键$",
     ("COVERED", ours_symbol("remap_page.rs", "fn remap_tab"),
      "a tabela dos 16 botões mostra a função atual e o frame SET_BUTTON de cada um; "
      "clique L/R e macro por botão vivem nos painéis do mesmo remapeamento")),
    (r"^Macro$|^宏$",
     ("COVERED", ours_symbol("click_assist.rs", "pub fn macro_bind"),
      "macro por botão: ButtonFunction::Macro grava 09 modo idLo idHi, com id 0..=63 e modo "
      "repeat/always/release validados; a biblioteca da macro fica na aba Macro "
      "(macro_page.rs)")),

    # ---------------------------------------- munição/recuo do mouse
    # (remap_page.rs::fire_key/FireDraft e a aba Recuo: recoil_page.rs)
    (r"^Rapid-fire key$", ("COVERED", ours("remap_page.rs", "Munição e recuo (jogo)"),
                           "FireKey 0x0B com tecla alvo, intervalo e repetições, plano e "
                           "confirmação")),
    (r"^\*Fire Key: Continuously clicks based on the set interval and loop count\.$",
     ("COVERED", ours("remap_page.rs", "\"repetições\""),
      "o texto descreve o campo: intervalo (ms) e repetições são o FireKey do plano")),
    (r"^Loop Count$", ("COVERED", ours("remap_page.rs", "\"repetições\""),
                       "as repetições do FireKey (0 a 255) são a contagem de disparos")),
    # A aba Recuo é o esquema de munição de verdade: 16 slots de arma, cada tiro
    # uma tripla atraso/x/y, plano 0x09 e leitura 0x89 (recoil_page.rs).
    (r"^Ammunition plan$|^弹方案$|弹方案",
     ("COVERED", ours("recoil_page.rs", "Cada tiro é uma tripla"),
      "aba Recuo: 16 slots de arma (枪械1..16) e cada tiro é uma tripla atraso/x/y; "
      "RecoilDraft monta o plano 0x09 e a confirmação decide o envio")),
    (r"^Bullets:\s*$|^Bullet$",
     ("COVERED", ours("recoil_page.rs", "tiros · {} ms"),
      "a lista mostra N de 74 tiros por arma; '+ tiro' acrescenta um "
      "(RecoilDraft::push_default)")),
    # Troca de arma: NÃO é keycode. O fornecedor a desenha como função de botão do
    # tipo 22 ([16 01|02|03 00 00] = arma +/−/ciclo); o royuan-codec a nomeia em
    # FUNCTION_ONLY (keycodes::function_only/function_only_by_bytes) e o
    # ch585-codec a codifica como ButtonFunction::GunSwitch{GunStep}. Por isso o
    # motivo diz "função", nunca "keycode ausente".
    (r"^Gun Switch Plus$|枪械切换加|枪械切换\+",
     ("COVERED", ours_codec("keycodes.rs", 'remap: "gun+"'),
      "troca de arma para cima é função de botão, não keycode: a tabela FUNCTION_ONLY "
      "de royuan_codec::keycodes dá [16 01 00 00] (function_only/function_only_by_bytes) "
      "e o ch585_codec::buttons::ButtonFunction::GunSwitch{GunStep::Plus} é o tipo 22; "
      "'remap --set N=gun+' grava o slot e 'keycode list --functions' lista o grupo")),
    (r"^Gun Switch Minus$|枪械切换减|枪械切换-",
     ("COVERED", ours_codec("keycodes.rs", 'remap: "gun-"'),
      "troca de arma para baixo é função de botão, não keycode: FUNCTION_ONLY dá "
      "[16 02 00 00] e ButtonFunction::GunSwitch{GunStep::Minus} codifica/decodifica o "
      "tipo 22; 'remap --set N=gun-' grava o slot")),
    (r"^Gun Switch \(Loop\)$|枪械切换\(循环\)|枪械切换（循环）|枪械切换循环",
     ("COVERED", ours_codec("keycodes.rs", 'remap: "gun-loop"'),
      "troca de arma em ciclo é função de botão, não keycode: FUNCTION_ONLY dá "
      "[16 03 00 00] e ButtonFunction::GunSwitch{GunStep::Cycle} é o tipo 22; "
      "'remap --set N=gun-loop' grava o slot")),
    (r"^No gun selected$|^No Gun Selected$",
     ("PARTIAL", ours_symbol("recoil_page.rs", "\"sem vínculo\""),
      "a aba Recuo mostra os 16 slots de arma e 'sem vínculo' quando nenhum botão carrega "
      "a função 22; não há mensagem 'nenhuma arma selecionada' porque o slot ativo é "
      "sempre um dos 16 (não existe estado sem arma)")),
    (r"^Sensitive: Press the bound key to trigger the ammo scheme",
     ("COVERED", ours("recoil_page.rs", "RichText::new(\"Método\")"),
      "o seletor de método da aba Recuo tem os três modos do fornecedor: sensível, "
      "segurar (hold) e alternar (toggle)")),

    # ---------------------------------------- teclas avançadas
    # (keyboard.rs::slot_editor, seção "Teclas avançadas"; advanced_form.rs)
    (r"^DKS$|^Dynamic Key ?(?:[Ss])?troke(?: ?\(DKS\))?$",
     ("COVERED", ours("advanced_form.rs", "DKS (toque + retenção)"),
      "a seção Teclas avançadas monta DKS [0B camada alvo ms/10] com camada 0-3, alvo de "
      "1 byte e janela de 10-1000 ms; a prévia mostra os 4 bytes e o frame e a gravação "
      "passa pelo rascunho/confirmação")),
    (r"^MT$",
     ("COVERED", ours("advanced_form.rs", "MT (hold/tap)"),
      "MT [0C camada alvo ms/10], hold/tap com os mesmos campos do DKS")),
    (r"^TGL$",
     ("COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
      "TGL [08 00 04 camada] troca para a camada 0-3")),
    (r"^Fn ?[Ll]ock$",
     ("COVERED", ours("advanced_form.rs", "=> \"Fn Lock\","),
      "Fn Lock grava [0A 0D 00 00]")),
    (r"^System Key$|^系统按键$",
     ("COVERED", ours("advanced_form.rs", "=> \"System Key\","),
      "System Key aceita System Power/Sleep/Wake (código 0x81-0x83) e recusa o resto")),
    (r"^Reset Key$|^Reset$",
     ("COVERED", ours("advanced_form.rs", "=> \"Restore Key\","),
      "Restore Key grava o keycode Reset [0A 02 00 00], o mesmo que o botão Reset Key do "
      "fornecedor escreve (documentado em keycodes.rs)")),
    (r"^Advanced Key Settings$|^高级键$",
     ("COVERED", ours("keyboard.rs", "keyboard.tab.advanced"),
      "a seção Teclas avançadas do editor cobre os sete tipos parametrizados do fornecedor")),
    (r"^Adjust the time for triggering",
     ("COVERED", ours("keyboard.rs", "editor.advanced.time_label"),
      "o campo de tempo é a janela do hold em DKS/MT: 10-1000 ms em passos de 10")),
    (r"^One key implements 2 functions",
     ("COVERED", ours("advanced_form.rs", "MT (hold/tap)"),
      "MT liga duas funções numa tecla: o toque dispara o alvo e a retenção age na camada")),
    (r"^Click to toggle continuous triggering|^Hold key for continuous triggering",
     ("COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
      "TGL é a tecla de alternância contínua: [08 00 04 camada]")),

    # ---------------------------------------- seletor de keycodes
    # (keyboard.rs::slot_editor, seção "Keycodes de firmware")
    (r"^搜索$", ("PARTIAL", ours("keyboard.rs", "hint_text(\"volume, bluetooth, fn, mouse left\")"),
        "a busca existe no seletor de keycodes de firmware (nome, apelido e categoria), "
        "não na GUI inteira")),

    # ---------------------------------------- popup de calibração
    # (calibration_page.rs::CalibrationProgress/calibration_progress_ui)
    (r"^Calibrating keystroke, please do not touch the device$",
     ("COVERED", ours("calibration_page.rs", "calibration.stage.lit"),
      "o popup mostra o ciclo 1/2 (varredura ligada) e 2/2 (desligando) com barra de tempo; "
      "a placa não reporta progresso tecla a tecla")),
    (r"^Calibration Complete$",
     ("COVERED", ours("calibration_page.rs", "\"concluído\""),
      "o popup fecha no estágio 'concluído' com a nota do envio; não há contagem por tecla")),

    # ---------------------------------------- menu do slot
    # (keyboard.rs::SlotAction/apply_slot_action e o botão "⋮")
    (r"^Clear Function$|^1\. Select the key you want to clear the function from the keyboard above;|"
     r"^2\. After selecting the key, click the \"Clear Function\" button to clear;|"
     r"^3\. After clearing, the key will have no function in the Fn layer\.$",
     ("COVERED", ours("keyboard.rs", "Desabilitar a tecla"),
      "o menu ⋮ do slot tem 'Desabilitar a tecla', que grava KeySlot::None no rascunho "
      "(SlotAction::Clear); o Confirmar decide o envio")),
    (r"^Reset Key$", ("PARTIAL", ours("keyboard.rs", "Restaurar o valor lido"),
                      "'Restaurar o valor lido' volta ao byte que a placa devolveu na leitura; "
                      "não é o padrão de fábrica")),
    (r"^Current Disabled Item$", ("PARTIAL", ours("keyboard.rs", "Desabilitar a tecla"),
                                  "o slot desabilitado aparece rotulado na grade; não há lista "
                                  "'item desabilitado atual'")),
    (r"^1\. Select the key to disable on the keyboard above\.$|"
     r"^2\. After selecting the key, click the \"Disable Key\" button to disable\.$|"
     r"^3\. After disabling, the key will not be triggered\.$",
     ("COVERED", ours("keyboard.rs", "Desabilitar a tecla"),
      "selecionar a tecla e escolher 'Desabilitar a tecla' no menu ⋮ é o mesmo fluxo")),
]


# --------------------------------------------------------------------------
# (3) onda "contadores de teste, catálogo de switch, ajustes de sleep/report
# rate e esquemas locais". Vem ANTES das tabelas genéricas (teste/sleep/salvar):
# cada agulha é um literal real de keytest_page.rs, mousetest_page.rs,
# inputstats.rs, settings_page.rs, mouse_sleep.rs, localsettings_page.rs,
# localschemas.rs ou profile_presets.rs, resolvido a cada execução — literal
# que sumir vira MISSING pelo `classify`, nunca uma citação morta.
WAVE2_RULES = [
    # ---------------------------------------- teste de teclado (evdev + contadores)
    (r"^Key Test$|^按键测试$",
     ("COVERED", ours("app.rs", "nav.key_test"),
      "página de teste de teclado: eventos crus da placa (posição física, código "
      "evdev, ação, perfil, instante) lidos O_RDONLY, sem plano nem escrita")),
    (r"^Keyboard Testing$|^键盘测试$",
     ("COVERED", ours("app.rs", "nav.key_test"),
      "mesma página de teste de teclado, com aba própria (Tab::KeyTest, grupo "
      "Dispositivo) e o contador de APM/teclas testadas")),
    (r"^Online Keyboard Test$|^在线键盘测试$",
     ("COVERED", ours("app.rs", "nav.key_test"),
      "o 'online' do fornecedor é o iframe de ferramenta web; o nosso lê o nó "
      "evdev da placa (O_RDONLY) — mesma função de usuário, sem terceiro")),
    (r"^Tested Keys$|^已测试按键$",
     ("COVERED", ours("keytest_page.rs", "keytest.counters.tested_keys"),
      "contador de teclas testadas com o nome de cada tecla vista na sessão "
      "(inputstats::KeyStats::tested/tested_count)")),
    (r"^APM$",
     ("COVERED", ours("keytest_page.rs", "keytest.counters.apm_note"),
      "APM = presses na janela de 60 s que termina agora "
      "(inputstats::APM_WINDOW_MS) sobre o mesmo fluxo do teste")),
    (r"^Press any key to start testing$|^按下任意键开始测试$",
     ("COVERED", ours("rawinput.rs", "Pressione e solte uma tecla na placa"),
      "o estado vazio pede a tecla na placa em vez de inventar evento")),
    (r"^Total Actions$|^总操作数$",
     ("COVERED", ours("keytest_page.rs", "keytest.counters.total_actions"),
      "total de ações conta as pressões e solturas do fluxo evdev "
      "(inputstats::KeyStats::actions)")),
    (r"^Test Tool$|^测试工具$",
     ("COVERED", ours("app.rs", "nav.key_test"),
      "as duas ferramentas de teste existem como abas do grupo Dispositivo: "
      "teste de teclado (evdev) e teste de mouse (evdev)")),

    # ---------------------------------------- teste de mouse (contadores)
    (r"^Mouse Testing$|^鼠标测试$",
     ("COVERED", ours("app.rs", "nav.mouse_test"),
      "página de teste de mouse: eixo/botão, código evdev, valor e instante, "
      "com a grade de cliques e o rastreio")),
    (r"^Online Mouse Testing$|^在线鼠标测试$",
     ("COVERED", ours("app.rs", "nav.mouse_test"),
      "o teste online do fornecedor é DOM/iframe; o nosso lê o nó evdev do "
      "mouse (O_RDONLY), mesma função de usuário")),
    (r"^Click Statistics$|^点击统计$",
     ("COVERED", ours("mousetest_page.rs", "mousetest.clicks.heading"),
      "estatística por botão: pressões, solturas, menor intervalo e anomalias "
      "(inputstats::MouseStats/ButtonStat)")),
    (r"^Anomaly Detection$|^异常检测说明$",
     ("COVERED", ours_symbol("mousetest_page.rs", "mousetest.note"),
      "detecção = segundo clique do mesmo botão dentro de 40 ms "
      "(inputstats::DOUBLE_CLICK_WINDOW_MS), com a nota explicando a janela")),
    (r"^Abnormal Double Click$|^异常双击$",
     ("COVERED", ours("mousetest_page.rs", "mousetest.anomalies.empty"),
      "a anomalia é contada e listada com o intervalo do segundo clique "
      "(inputstats::ClickAnomaly)")),
    (r"^Normal Double Click$|^正常双击$",
     ("PARTIAL", ours("mousetest_page.rs", "mousetest.anomalies.heading"),
      "contamos só o duplo clique anômalo (dentro de 40 ms); não há contador "
      "do duplo clique normal nem controle da janela")),
    (r"^Live Coordinates$|^实时坐标$|^Coordinates$|^坐标$",
     ("PARTIAL", ours("mousetest_page.rs", "mousetest.coords.line"),
      "mostramos x/y relativos desde o primeiro evento, a distância e os "
      "eventos de eixo; não é a posição absoluta do cursor na tela")),
    (r"^Tracking & Performance$|^轨迹追踪 & 性能检测$",
     ("COVERED", ours("mousetest_page.rs", "mousetest.coords.heading"),
      "rastreio: x/y, eventos de eixo, distância acumulada e roda "
      "(inputstats::MouseStats)")),
    (r"^Click to Start$|^点击开始$",
     ("PARTIAL", ours("mousetest_page.rs", "mousetest.listen_button"),
      "o teste começa ao escutar o nó ('Escutar mouse'); não há botão "
      "iniciar separado do fluxo")),
    (r"^Stop Test$|^停止测试$",
     ("PARTIAL", ours("mousetest_page.rs", "keytest.reset_button"),
      "parar é deixar de escutar e 'Zerar contadores' limpa a sessão; não há "
      "botão 'parar' próprio")),

    # ---------------------------------------- ajustes: sleep e report rate
    (r"^Sleep Settings$|^睡眠设置$",
     ("COVERED", ours("settings_page.rs", "settings.mouse_sleep.card_title"),
      "cartão 'Temporizadores de sleep' em Ajustes: lê, edita em minutos "
      "(convertidos para segundos) e escreve com confirmação")),
    (r"^Sleep time$|^睡眠时间$",
     ("COVERED", ours("settings_page.rs", "settings.row.sleep_title"),
      "tempo de suspensão do teclado (0x11 SET_SLEEPTIME) com BT/2.4G e "
      "repouso BT/2.4G; o sleep do mouse é outro cartão (mouse_sleep.rs)")),
    (r"^2\.4G Turn off backlight time$|2\.4G 关闭背光时间|_24g关闭背光时间",
     ("COVERED", ours("settings_page.rs", "settings.row.sleep_title"),
      "o campo '2.4G' de minutes_to_seconds é o tempo até dormir no 2.4G "
      "(0x11 SET_SLEEPTIME)")),
    (r"^Bluetooth Turn off backlight time$|蓝牙关闭背光时间",
     ("COVERED", ours("settings_page.rs", "settings.row.sleep_title"),
      "o campo 'BT' de minutes_to_seconds é o tempo até dormir no Bluetooth "
      "(0x11 SET_SLEEPTIME)")),
    (r"^2\.4G Turn off backlight$|蓝牙关闭背光$",
     ("COVERED", ours("settings_page.rs", "settings.row.sleep_title"),
      "desligar a luz no repouso é o mesmo temporizador 0x11 que a tela edita")),
    (r"^2\.4G Deep sleep time$|_24g深度睡眠时间|^2\.4G 深度睡眠时间$",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.wireless"),
      "o sleep profundo do 2.4G é o timer 0x06/0x86 do mouse (mouse_sleep.rs, "
      "minutos->segundos, 0 = nunca dormir)")),
    (r"^Bluetooth Deep sleep$|^蓝牙深度睡眠$",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.bluetooth"),
      "o sleep do Bluetooth é o canal 0x07/0x87 (SleepChannel::Bluetooth)")),
    (r"^Bluetooth Deep sleep time$|^蓝牙深度睡眠时间$",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.bluetooth"),
      "timer do canal Bluetooth: minutos na tela, segundos no fio, 0 = nunca "
      "dormir (mouse_sleep::minutes_to_seconds)")),
    (r"^2\.4G Standby Time$|^待机时间$",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.wireless"),
      "standby do 2.4G é o timer que o GET 0x86 devolve e o SET 0x06 grava")),
    (r"^Bluetooth Standby Time$|^蓝牙待机时间$",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.bluetooth"),
      "standby do Bluetooth é o timer que o GET 0x87 devolve e o SET 0x07 grava")),
    (r"^\*Set to 0 to not enter standby$|^设置为0则不进入待机$",
     ("COVERED", ours("mouse_sleep.rs", "\"0 s (desligado)\""),
      "0 é o sentinela 'nunca dormir' (label_seconds) e o plano recusa fora de "
      "0..=SLEEP_MAX_SECONDS")),
    (r"^After the mouse is idle for a certain period of time.*",
     ("COVERED", ours("mouse_sleep.rs", "mouse_sleep.channel.wireless"),
      "o texto descreve o temporizador de inatividade; o plano do mouse_sleep "
      "grava segundos e 0 desliga a entrada no repouso")),
    (r"^Keyboard report rate$|^键盘回报率$",
     ("COVERED", ours("settings_page.rs", "report rate do teclado (Keyboard report rate)"),
      "linha de report rate do teclado: faixa vinda do registro "
      "(settings::rates_for_pair) e escrita por SettingKnob::ReportRate em "
      "0x03/0x83 (só gen2; o yc500 mostra a recusa)")),
    (r"^Mouse Report Rate$|^鼠标回报率$|^Report Rate$|^回报率$",
     ("COVERED", ours("mouse.rs", "polling rate"),
      "report rate do mouse é o polling rate do painel do sensor; a faixa do "
      "teclado vem de settings::rates_for_pair (0x03/0x83)")),

    # ---------------------------------------- esquemas locais nomeados
    (r"^Local Configuration$|^本地配置$",
     ("COVERED", ours("localsettings_page.rs", "localsettings.schemas.title"),
      "cartão 'Esquemas nomeados': lista, cria, renomeia, descreve e apaga "
      "esquema local, com autosave (SchemaStore)")),
    (r"^Key Scheme$|^键方案$",
     ("COVERED", ours("localsettings_page.rs", "keyboard.scheme.new"),
      "esquema nomeado local (nome + descrição + rascunho) em vez da nuvem")),
    (r"^Scheme Name$|^方案名称$|^Configuration Name$|^配置名称$",
     ("COVERED", ours("localsettings_page.rs", "macro.header.name"),
      "campo 'nome' do esquema, limitado a NAME_LIMIT caracteres")),
    (r"^Scheme Description$|^方案描述$|^Configuration Description$|^配置描述$",
     ("COVERED", ours("localsettings_page.rs", "localsettings.edit.description_label"),
      "campo 'descrição' do esquema, gravado por set_description")),
    (r"^Please enter the configuration description$|^请输入配置描述$",
     ("COVERED", ours("localsettings_page.rs", "localsettings.edit.description_hint"),
      "o placeholder do campo de descrição é o convite a preenchê-la")),
    (r"^Scheme name can contain up to 20 characters|方案名称最多20个字符",
     ("COVERED", ours("localschemas.rs", "localschemas.name.too_long"),
      "name_error recusa acima de 20 caracteres e o campo usa char_limit "
      "(NAME_LIMIT = 20)")),
    (r"^Scheme name cannot be empty|方案名称不能为空",
     ("COVERED", ours("localschemas.rs", "localschemas.name.empty"),
      "name_error recusa nome vazio antes de gravar")),
    (r"^New Scheme$|^新建方案$|^新的方案$|^New Configuration$|^新的配置$",
     ("COVERED", ours("localsettings_page.rs", "keyboard.scheme.new"),
      "o botão 'Novo esquema' cria com nome provisório, seleciona e autosalva")),
    (r"^Save Configuration$|^保存配置$|^Save Scheme$|^保存方案$",
     ("PARTIAL", ours_symbol("localsettings_page.rs", "autosave_schemas"),
      "não há botão 'salvar': o esquema é gravado por autosave a cada mudança "
      "(autosave_schemas); o cartão diz que o rascunho é salvo sozinho")),
    (r"^save scheme failed$|^保存方案失败$",
     ("PARTIAL", ours_symbol("localsettings_page.rs", "autosave_schemas"),
      "a falha de gravação aparece no status do cartão, sem toast de erro")),
    (r"^Saved successfully\. You can view it in local configuration.*",
     ("PARTIAL", ours("localsettings_page.rs", "localsettings.schemas.title"),
      "a lista de esquemas do cartão mostra o que foi salvo; não há toast de "
      "confirmação")),
]


# --------------------------------------------------------------------------
# (4) wireless: o levantamento do `royuan_codec::wireless` mostra que escolher
# link/parear/trocar de canal NÃO é comando próprio — é função de tecla da
# tabela 0x0E (`wireless::table`), e `SET_CONNECTION_CHANNEL`/`SET_24G_TRUE_8K`
# são recusados pelo codec. Depois do levantamento, these keys are UI text with
# no protocol byte of their own. A regra é de SÍMBOLO: se a GUI passar a expor a
# tabela (wireless_page no lib.rs), os mesmos textos viram COVERED; enquanto
# não, ficam OUT_OF_SCOPE com o motivo do levantamento — nunca MISSING, porque
# não falta byte nenhum para implementar.
def _wireless_wired():
    """A página só conta como ligada quando o módulo é declarado E alguém o usa."""
    lib = os.path.join(GUI, "lib.rs")
    page = os.path.join(GUI, "wireless_page.rs")
    try:
        declared = "mod wireless_page" in open(lib, encoding="utf-8").read()
        body = open(page, encoding="utf-8").read() if os.path.exists(page) else ""
    except OSError:
        return False
    if not declared or "royuan_codec::wireless" not in body:
        return False
    for name in os.listdir(GUI):
        if not name.endswith(".rs") or name == "wireless_page.rs":
            continue
        try:
            text = open(os.path.join(GUI, name), encoding="utf-8").read()
        except OSError:
            continue
        if "wireless_page::" in text:
            return True
    return False


WIRELESS_OS = (
    "OUT_OF_SCOPE", None,
    "levantamento do royuan_codec::wireless: parear e trocar de canal não é comando "
    "próprio (é a função de tecla da tabela 0x0E, `wireless::table`), "
    "`SET_CONNECTION_CHANNEL` e `SET_24G_TRUE_8K` são recusados pelo codec, o estado de "
    "transporte é o byte cru do GET 0x8F e os avisos de OTA são decisão registrada — a "
    "chave é texto de UI sem byte de protocolo para implementar"
)
WIRELESS_8K = (
    "OUT_OF_SCOPE", None,
    "8K sem fio não tem byte: o levantamento do royuan_codec::wireless mostra que "
    "`SET_24G_TRUE_8K` não existe no gen2/yc500 e é recusado pelo codec — o texto é "
    "opção de UI do fornecedor, não uma lacuna de protocolo (o cartão de conexão "
    "mostra a recusa do codec em vez de inventar o comando)"
)
WIRELESS_COVERED = (
    "COVERED", ours_symbol("wireless_page.rs", "wireless.card.title"),
    "cartão de conexão: escolhe a função 0x0E (wireless::table) e monta o slot write do "
    "link; o estado de transporte é o byte do GET 0x8F, mostrado cru"
)
WIRELESS_STATE = (
    "PARTIAL", ours_symbol("wireless_page.rs", "wireless.card.title"),
    "o cartão mostra o status do 0x8F e o slot do link, mas não tem mensagem própria "
    "de 'receptor não detectou o pareado'"
)
_WIRED = _wireless_wired()
_WIRELESS = WIRELESS_COVERED if _WIRED else WIRELESS_OS
_WIRELESS_STATE = WIRELESS_STATE if _WIRED else WIRELESS_OS

WIRELESS_RULES = [
    # aviso de pareamento ausente: com o cartão no ar é PARTIAL (status cru, sem a
    # mensagem); sem ele, o motivo é o levantamento do codec.
    (r"^2\.4G device is not connected$|^Bluetooth device is not connected$|"
     r"^The selected receiver has not detected.*|"
     r"^The selected Bluetooth device has not detected.*",
     _WIRELESS_STATE),
    # ação de tecla 0x0E: escolher link/parear/canal e os estados de transporte
    (r"^2\.4G$|^Wired$|^Device \(wired.*|^2\.4G pairing$|^Bluetooth pairing$|"
     r"^Bluetooth [0-9]$|^2\.4G 配对$|^蓝牙配对$",
     _WIRELESS),
    (r"8K|8k", WIRELESS_8K),
    (r"You are currently in wireless mode|Reading device configuration, please wait\. "
     r"Wireless|Reading device configuration will synchronize|"
     r"To ensure the effective use of the keyboard, please.*wireless",
     _WIRELESS),
]


# --------------------------------------------------------------------------
# (5) catálogo de switch: o navegador da aba Teclado lista TODAS as entradas de
# `switch_catalog::SWITCHES` (as 20 de `shaftTypes` + os 126 membros da
# biblioteca de switchType do fornecedor), com busca por nome/código/fabricante
# e grupos por fabricante. Cada entrada é lida do fonte nesta execução — nome
# inglês, nome chinês e linha do literal — e o rótulo correspondente do app
# oficial vira COVERED citando essa linha. Acrescentar entrada ao catálogo move
# a régua sozinho; nenhuma lista de nomes é duplicada à mão aqui.

def _split_call_args(body):
    """Divide os argumentos de `shaft(...)`/`library(...)` no nível zero."""
    out, depth, cur = [], 0, ""
    for ch in body:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def _switch_entries():
    """[(key, name_en, name_cn, line)] lido de switch_catalog.rs agora."""
    path = os.path.join(GUI, "switch_catalog.rs")
    try:
        text = open(path, encoding="utf-8").read()
    except OSError:
        return []
    entries = []
    for match in re.finditer(r"(?ms)^    (shaft|library)\((.*?)^    \),", text):
        args = _split_call_args(match.group(2))
        if len(args) < 3:
            continue
        key = re.search(r'"([^"]*)"', args[0])
        name_en = re.search(r'"([^"]*)"', args[1])
        name_cn = re.search(r'"([^"]*)"', args[2])
        if not key or not name_en:
            continue
        line = text[: match.start()].count("\n") + 2
        entries.append((key.group(1), name_en.group(1),
                        name_cn.group(1) if name_cn else None, line))
    return entries


def _flex_pattern(name):
    """Regex de linha inteira com separadores flexíveis (espaço, _, -, /, ., …).

    Tokens alfanuméricos/CJK são separados por qualquer pontuação; a pontuação
    final (`Profile-`, `Profile+`) e os parênteses de `Mission Control (Mac)`
    continuam exigidos. O `轴` chinês é opcional dos dois lados: a biblioteca
    publica `精灵王轴` e o dicionário do app usa `精灵王` para a mesma entrada.
    """
    tokens = re.findall(r"[\u4e00-\u9fff]+|[A-Z]+(?![a-z])|[A-Z][a-z]+|[a-z]+|[0-9]+|.", name.strip())
    parts = []
    for token in tokens:
        if token.isspace():
            continue
        if re.fullmatch(r"[\u4e00-\u9fff]+|[A-Z]+|[A-Z][a-z]+|[a-z]+|[0-9]+", token):
            parts.append(re.escape(token).replace("轴", "轴?"))
        else:
            parts.append(re.escape(token))
    if not parts:
        return None
    return r"^%s$" % r"[ \t_'\-/()&.]*".join(parts)


def _catalog_switch_rules():
    entries = _switch_entries()
    total = len(entries)
    rules, seen = [], set()
    for key, name_en, name_cn, _line in entries:
        for name in (name_en, name_cn):
            if not name:
                continue
            pattern = _flex_pattern(name)
            if not pattern or pattern in seen:
                continue
            seen.add(pattern)
            rules.append((
                "(?i)" + pattern,
                ("COVERED", ("switch_cat", key, name_en),
                 "entrada do catálogo de switch do fornecedor (%s; chave %s) no "
                 "navegador da aba Teclado (switch_catalog::SWITCHES, %d entradas, "
                 "com busca por nome/chave/fabricante)" % (name_en, key, total)),
            ))
    return rules


CATALOG_RULES = _catalog_switch_rules()


# --------------------------------------------------------------------------
# (6) keycodes do editor: `usage.rs` publica o bloco HID/consumer (mouse,
# navegador, aplicativos, mídia) e `royuan-codec/src/keycodes.rs` publica a
# tabela do firmware. Um rótulo de tecla do fornecedor que tem entrada nomeada
# ali deixa de ser MISSING: a regra resolve o literal na linha real e cita o
# arquivo correspondente. Os nomes/aliases são lidos do fonte nesta execução.
def _usage_rules():
    """Rótulos do dicionário do fornecedor → opção nomeada em usage.rs."""
    pairs = [
        ("Back", "Browser Back"), ("Forward", "Browser Forward"),
        ("Favorites", "Browser Favorites"), ("Refresh", "Browser Refresh"),
        ("Search", "Browser Search"), ("Home", "Browser Home"),
        ("Email", "Mail"), ("Mail", "Mail"),
        ("Media Player", "Media Select"), ("My Computer", "My Computer"),
        ("Calculator", "Calculator"), ("Launchpad", "Launchpad"),
        ("Stop", "Stop"),
    ]
    rules = []
    for vendor, label in pairs:
        rules.append((r"(?i)^%s$" % re.escape(vendor),
                      ("COVERED", ("usage_cat", label),
                       "tecla do catálogo HID/consumer do editor (usage.rs, opção "
                       "\"%s\")" % label)))
    return rules


def _usage_mouse_rules():
    """Rótulos de roda/botão do mouse → entrada de keycodes.rs (Category::Mouse)."""
    pairs = [
        ("Wheel Up", "Mouse Scroll Up"), ("Wheel Down", "Mouse Scroll Down"),
        ("Wheel Forward", "Mouse Forward"), ("Wheel Backward", "Mouse Back"),
        ("Wheel Click", "Mouse Middle"),
        ("Left tilt scroll", "L-Tilt Scroll"),
        ("Right tilt scroll", "R-Tilt Scroll"),
        ("Scroll up", "Scroll Up"), ("Scroll down", "Scroll Down"),
    ]
    rules = []
    for vendor, canonical in pairs:
        rules.append((r"(?i)^%s$" % re.escape(vendor),
                      ("COVERED", ("keycode_cat", canonical),
                       "tecla de mouse do fornecedor com entrada nomeada na tabela "
                       "de keycodes do editor (keycodes.rs::KEYCODES, \"%s\")" % canonical)))
    return rules


def _keycode_entries():
    """[(name, [aliases], category, line)] da tabela KEYCODES de keycodes.rs."""
    path = os.path.join(CODEC, "keycodes.rs")
    try:
        lines = open(path, encoding="utf-8").read().split("\n")
    except OSError:
        return []
    entries = []
    for number, line in enumerate(lines, 1):
        match = re.search(r'Keycode \{ name: "([^"]*)", aliases: &\[([^\]]*)\]', line)
        if not match:
            continue
        aliases = re.findall(r'"([^"]*)"', match.group(2))
        category = re.search(r"category: Category::(\w+)", line)
        entries.append((match.group(1), aliases,
                        category.group(1) if category else "", number))
    return entries


# Apelidos de uma palavra que o dicionário do fornecedor também usa para outra
# coisa (aba/plataforma/campo): não viram regra de keycode para não roubar um
# PARTIAL/OUT_OF_SCOPE mais específico.
_KEYCODE_AMBIGUOUS = {"Windows", "Mac", "Android", "Next track", "Color",
                      "Direction", "Brightness", "AI"}


def _keycode_rules():
    rules, seen = [], set()
    for name, aliases, category, _line in _keycode_entries():
        if category == "Hid" and name != "Mission Control (Mac)":
            continue
        for label in [name] + aliases:
            if label in _KEYCODE_AMBIGUOUS:
                continue
            pattern = _flex_pattern(label)
            if not pattern or pattern in seen:
                continue
            seen.add(pattern)
            rules.append((
                "(?i)" + pattern,
                ("COVERED", ("keycode_cat", name),
                 "código de firmware com entrada nomeada na tabela de 183 keycodes "
                 "do fornecedor (keycodes.rs::KEYCODES, \"%s\")" % name),
            ))
    return rules


USAGE_RULES = _usage_rules() + _usage_mouse_rules()
KEYCODE_RULES = _keycode_rules()

# Rótulos que o catálogo HID/consumer e a tabela do firmware soletram com textos
# que só diferem por caixa. "Media Player" (0x0183) e "Media Select" (0x0283) são
# keycodes distintos: o dicionário do fornecedor usa `播放器` para o primeiro e a
# chave "Media Select" para o segundo, que o nosso locale traduz como "Media
# player". A regra exata (sensível à caixa) fica antes de USAGE_RULES para o
# primeiro apontar para a entrada certa de keycodes.rs.
KEYCODE_EXACT = [
    (r"^Media Player$",
     ("COVERED", ("keycode_cat", "Media Player"),
      "tecla de mídia do firmware: 0x0183 (Media Player), entrada própria da tabela "
      "KEYCODES; a 0x0283 é a 'Media Select', outra tecla")),
    # `Zoom +`/`Zoom -` são Category::Hid (combo L-Win +/-), e a varredura
    # automática de KEYCODES pula HID para não roubar o catálogo de usage.rs.
    # Estas duas não estão em usage.rs: são teclas do firmware com combo de
    # modificador próprio, então entram por regra explícita.
    (r"(?i)^zoom in$",
     ("COVERED", ("keycode_cat", "Zoom +"),
      "tecla Zoom In do firmware: combo L-Win + '+', entrada 'Zoom +' da tabela "
      "KEYCODES (0xE3 0x2E); não é o zoom de página do renderer web")),
    (r"(?i)^zoom out$",
     ("COVERED", ("keycode_cat", "Zoom -"),
      "tecla Zoom Out do firmware: combo L-Win + '-', entrada 'Zoom -' da tabela "
      "KEYCODES (0xE3 0x2D); não é o zoom de página do renderer web")),
]


# --------------------------------------------------------------------------
# (2) aba Iluminação: cada rótulo do fornecedor só é COVERED onde light_page.rs
# carrega o literal par (COVERAGE_TEXT, EFFECTS ou PRESETS). A agulha é o par
# exato, então o script publica arquivo:linha do literal real; se o par sumir do
# fonte, a regra não casa e o item volta a MISSING com o motivo da sonda morta.
def _light(pair):
    return ours("light_page.rs", pair)


LIGHT_RULES = [
    # títulos e campos da tela
    (r"^灯光设置$|^灯光$", ("COVERED", _light('("灯光设置", "Iluminação")'),
                            "aba Iluminação: efeito, velocidade, brilho, cor e presets num SET_LEDPARAM 0x07")),
    (r"^灯效设置$|^灯效$", ("COVERED", _light('("灯效设置", "Efeito")'), None)),
    (r"^灯光播放模式$", ("COVERED", _light('("灯光播放模式", "Efeito")'), None)),
    (r"^灯光亮度$", ("COVERED", _light('("灯光亮度", "Brilho")'), None)),
    (r"^灯光速度$", ("COVERED", _light('("灯光速度", "Velocidade")'), None)),
    # efeitos: os que a aba nomeia em PT-BR
    (r"^常亮$", ("COVERED", _light('("常亮", "Estático")'), None)),
    (r"^呼吸$", ("COVERED", _light('("呼吸", "Respiração")'), None)),
    (r"^波浪$", ("COVERED", _light('("波浪", "Onda")'), None)),
    (r"^普波涟漪$", ("COVERED", _light('("Ripple", "Ondulação")'), None)),
    (r"^繁星点点$", ("COVERED", _light('("繁星点点", "Pontos estelares")'), None)),
    (r"^川流不息$", ("COVERED", _light('("川流不息", "Fluxo")'), None)),
    (r"^正弦波$", ("COVERED", _light('("正弦波", "Senoide")'), None)),
    (r"^多彩纵横$", ("COVERED", _light('("多彩纵横", "Grade de cores")'), None)),
    (r"^漫天飞雪$", ("COVERED", _light('("漫天飞雪", "Neve")'), None)),
    (r"^流星$", ("COVERED", _light('("流星", "Meteoro")'), None)),
    (r"^霓虹无尽$", ("COVERED", _light('("霓虹无尽", "Néon")'), None)),
    (r"^自定义色彩$", ("COVERED", _light('("自定义色彩", "Cor do usuário")'), None)),
    (r"^音乐律动1$", ("COVERED", _light('("音乐律动1", "Segue música")'), None)),
    (r"^音乐律动2$", ("COVERED", _light('("音乐律动2", "Segue música 2")'), None)),
    (r"^炫彩$", ("COVERED", _light('("炫彩", "Arco-íris")'),
                 "arco-íris é uma flag do SET_LEDPARAM, não um modo da lista")),
    # nomes dos comandos de firmware que a aba usa como vocabulário de efeito
    (r"^LightOff$", ("COVERED", _light('("Off", "Desligado")'), None)),
    (r"^LightAlwaysOn$", ("COVERED", _light('("Always On", "Estático")'), None)),
    (r"^LightBreath$", ("COVERED", _light('("Breath", "Respiração")'), None)),
    (r"^LightWave$", ("COVERED", _light('("Wave", "Onda")'), None)),
    (r"^LightSineWave$", ("COVERED", _light('("Sine Wave", "Senoide")'), None)),
    (r"^LightMusicFollow$|^LightMusicFollow2$", ("COVERED", _light('("Music Follow", "Segue música")'), None)),
    (r"^LightRaindrop$", ("COVERED", _light('("繁星点点", "Pontos estelares")'), None)),
    (r"^LightSnake$", ("COVERED", _light('("川流不息", "Fluxo")'), None)),
    (r"^LightRainDown$", ("COVERED", _light('("漫天飞雪", "Neve")'), None)),
    # cor, seletor de cor e "pen color" da camada por tecla
    (r"^颜色$", ("COVERED", ours("light_page.rs", "light.works.mode_custom_colour"), None)),
    (r"^灯光编辑$", ("COVERED", _light('("Light Edit", "Avançado")'), None)),
    (r"^画笔颜色$", ("COVERED", _light('("Pen Color", "Cor por tecla")'), None)),
    (r"^取色器$", ("COVERED", _light('("Color Picker", "Cor por tecla")'), None)),
    (r"^灯效名称$", ("COVERED", _light('("Effect name", "Efeito")'), None)),
    # presets nomeados
    (r"^彩虹波浪$", ("COVERED", ours_symbol("light_page.rs", "RANDOM_COLOR_FLAG"),
                     "arco-íris/aleatório é a flag RANDOM_COLOR_FLAG do SET_LEDPARAM "
                     "(efeito 4 + flag), não um modo")),
    (r"^Color white$", ("COVERED", _light('"Branco fixo"'),
                        "o preset Branco fixo copia a cor branca para o formulário")),
    # modos do fornecedor que o seletor cobre, mas sem rótulo par no catálogo
    (r"^LightStarry$|^LightConverage$|^LightCircleWave$|^LightObliqueWave$|^LightLineWave$",
     ("PARTIAL", _light('("灯效", "Efeito")'),
      "o seletor cobre os 26 modos do fio; este rótulo do fornecedor não tem par no nosso EFFECTS")),
    (r"^静态灯效$|^动态灯效$", ("PARTIAL", _light('("Pen Color", "Cor por tecla")'),
                                "temos efeito e cor por tecla; não há editor de imagem estática nem de animação")),
    (r"^灯光开关$|^Light Switch$", ("PARTIAL", _light('("Off", "Desligado")'),
                                    "desligar é o modo Desligado no seletor; não há interruptor separado")),
    (r"^切换灯光模式$|^Effect Inc$|^Effect Dec$|^Direction Loop$|^Direction (Left|Right)$",
     ("PARTIAL", _light('("灯光播放模式", "Efeito")'),
      "o efeito é escolhido no combo; não há tecla de próximo/anterior nem ciclo pelo teclado")),
    (r"^Brightness Loop$", ("PARTIAL", _light('"Brilho (0–255)"'),
                            "brilho é slider de 0 a 255; sem tecla de ciclo")),
    (r"^Color Loop$|^Color Inc$|^Color Dec$", ("PARTIAL", _light('"R, G, B do pacote'),
                                               "a cor é escolhida no seletor RGB; sem tecla de próximo/anterior")),
    # sem tela: luz lateral, LED do receptor, editor de efeito salvo
    (r"灯带|sideLight|Side light", ("MISSING", None,
                                    "luz lateral (灯带) do fornecedor não existe nesta GUI: a aba Iluminação é só o LEDPARAM do teclado")),
    (r"^SLED |SLED", ("MISSING", None,
                      "SLED (luz lateral por tecla) não existe nesta GUI")),
    (r"^重置灯效$|^Reset Lighting$", ("MISSING", None,
                                      "não há reset de iluminação; os presets só copiam valores para o formulário")),
    (r"^随机颜色$|^Random Color$", ("MISSING", None,
                                    "não há cor aleatória; o seletor RGB é manual")),
    (r"^新的灯效$|^New Light Effect$|Save (Static|Dynamic) Light Effect|新的灯效|保存静态灯效|保存动态灯效",
     ("MISSING", None,
      "não há editor de efeito salvo: a aba monta um SET_LEDPARAM a partir do formulário, sem biblioteca de efeitos")),
]


CORRECTIONS = [
    # (1) calibration: the screen exists (per-key travel table + 0x1C/0x1E
    #     sweep); the vendor's press-each-key wizard and the sensitivity presets
    #     do not.
    (r"鼠标行程校准|Mouse.*calibrat|calibrat.*mouse", ("MISSING", None,
                                                      "a calibração do fornecedor aqui é a do mouse (L/R magnético, pressionar até o fim); nossa tela calibra o teclado por varredura 0x1C/0x1E")),
    (r"^行程校准$|^Travel Calibration$", ("COVERED", ours("calibration_page.rs", "calibration.tab.intro_clean"),
        "aba Calibração: tabela de travel/lift/RT por tecla e varredura 0x1C/0x1E com confirmação")),
    (r"^开始校准$|^Start Calibration$|^正在启动行程校准$|^Starting calibration$", ("COVERED", ours("calibration_page.rs", "calibration.action.button"),
        "a ação de calibrar existe como botão que monta o plano e abre a confirmação")),
    (r"^取消校准$|^Cancel Calibration$", ("COVERED", ours("confirm.rs", "common.cancel"), None)),
    (r"^正在进行行程校准$|^Calibrating", ("PARTIAL", ours("calibration_page.rs", "calibration.plan.sending_status"),
        "o estado aparece na barra de trabalho; sem progresso tecla a tecla")),
    (r"^完成校准$|^Calibration Complete$", ("PARTIAL", ours("calibration_page.rs", "calibration.action.last_line"),
        "o resultado vira nota da barra e linha 'última calibração'; sem diálogo de conclusão")),
    (r"行程校准提示文本|行程校准弹窗|弹窗_行程校准|Keystroke Calibration Operation Guide|press each key lightly",
     ("MISSING", None,
      "nosso método é a varredura 0x1C/0x1E, não o assistente de pressionar tecla por tecla")),
    (r"RT ?Stab|RTStab|增稳|新手配置|游戏配置|极限配置|舒适模式|灵敏模式|游戏模式|自定义模式|Comfort Mode|Sensitive Mode|"
     r"Game Mode|Custom Mode|Beginner|Game Configuration|Ultimate Configuration|Office Mode|"
     r"Gaming Mode|Simulates the trigger|Optimized for gaming|Designed for players|"
     r"Hunting Shark Competitive", ("MISSING", None,
                                    "sem RT Stab nem presets de sensibilidade nesta GUI (só valores por campo)")),
    (r"弹窗_动态键程|Single key implements 4 functions|动态键程", ("MISSING", None,
                                                                "DKS de quatro níveis por curso (uma função por faixa de acionamento) "
                                                                "não é produzido: a seção Teclas avançadas grava DKS de um alvo com janela")),
    (r"当前按键已设置为高级键|current key is set to an advanced key", ("COVERED", ours_symbol(
        "keyguard.rs", "pub fn guard("),
      "a guarda lê a camada carregada e recusa editar o curso de uma tecla DKS/MT/TGL/SnapKey/"
      "MDS, nomeando a função; o botão 'Restaurar a tecla' grava o valor do fornecedor "
      "[0x0A 0x02 0x00 0x00] no rascunho (keyguard::guard/RESTORE_LABEL/restore_slot)")),
    (r"当前按键已绑定SnapKey|current key is already bound|请先恢复已绑定的SnapKey|请先恢复按键",
     ("COVERED", ours("snapkey_page.rs", "Restaure-a antes de montar outro grupo"),
      "o cartão SnapKey/MDS marca a tecla que já está num grupo ('já é do grupo …: restaure "
      "antes') e oferece Preparar Restore Key, que põe [0a 02 00 00] no rascunho da tecla")),
    (r"恢复出厂设置|恢复出厂提示文本|Restoring factory settings|Restore Factory", ("MISSING", None,
                                                                                   "a guarda restaura só a tecla (Restore Key, [0x0A 0x02]); reset de fábrica do mapa/iluminação inteiro não existe nesta GUI")),
    (r"禁用按键说明文本|禁用鼠标说明文本|Select the key to disable|After selecting the key, click the \"Disable",
     ("PARTIAL", ours("keyboard.rs", "keyboard.slot.disabled_draft"),
      "o estado 'desabilitada' aparece na legenda; não há fluxo de desabilitar com instruções")),
    # (2) light effect names by their Chinese key (unambiguous)
    (r"^(常亮|呼吸|波浪|随波荡漾|普波涟漪|繁星点点|扩散|川流不息|如影随形|重击叠峰|正弦波|彩景流动|"
     r"百花争艳|一石二鸟|峰回路转|多彩纵横|漫天飞雪|流星|霓虹无尽|自定义一|自定义二|自定义三|"
     r"音乐律动1|音乐律动2|光影|灯效|炫彩|自定义色彩|灯光|灯光亮度|灯光速度|灯光播放模式|"
     r"静态灯效|动态灯效|灯带|音乐律动|省电模式|氛围|星空|极光|星耀|星引力|炫光|闪电)$|"
     r"^(Steady|Breathing|Starlight|Spread|Stream|Shadow|Tap Wave|Sine Wave|Color Flow|Rainbow|"
     r"Dual Effect|Spiral|Multicolor|Snowfall|Shooting Star|Neon|Light & Shadow|Shining|"
     r"Effect name|Light Effect|Light Brightness|Light Speed|Light Play Mode)$|"
     r"^(Ripple|Ripple Wave|Fireworks|Laser|Kill Two Birds|Double Star|Star Attraction|Shine)$|"
     r"亮度加|亮度减|(?i:brightness (up|down))|Cycle lighting modes|Light Speed|灯光亮度",
     ("MISSING", None, "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),
    # (3) keycodes that our catalog does NOT spell
    (r"^(Media Player|Media player|播放器|我的电脑|My Computer|My computer|计算器|Calculator|邮件|Email|Mail|"
     r"主页|Home|^Stop$|^Search$|^Favorites$|^Refresh$|^Launchpad$|^WWW |WWW Home|WWW Back|WWW Forward|"
     r"WWW Stop|WWW Refresh|WWW Favorites|Wheel Up|Wheel Down|Wheel Forward|Wheel Backward|Wheel Click|"
     r"Left Click|Right Click|Scroll up|Scroll down|Left tilt scroll|Right tilt scroll|"
     r"鼠标滚轮向上|鼠标滚轮向下|鼠标滚轮前进|鼠标滚轮后退|鼠标滚轮点击|滚轮向上|滚轮向下|"
     r"鼠标前进|鼠标后退|鼠标左键|鼠标右键|鼠标功能|Active App|Refresh page)$", ("MISSING", None,
                                                                              "sem equivalente no catálogo HID desta GUI (usage.rs)")),
    (r"Scroll Emulation|滚轮模拟|按键响应|Key response", ("PARTIAL", ours("mouse.rs", "resposta da tecla"),
                                                           "o campo de resposta existe; 'scroll emulation' não")),
    (r"^System Key$|^系统按键$", ("PARTIAL", ours("usage.rs", "Print Screen"),
                                  "o catálogo cobre teclas de sistema HID padrão; sem o conjunto 'System Key' do fornecedor")),
    (r"^Reset All DPI$|^重置所有DPI$", ("PARTIAL", ours("mouse.rs", "DPI (estágios)"),
                                        "escrevemos o bloco de DPI inteiro; não há botão 'reset all'")),
    (r"^Combination key: 1 character max$|组合键最多可选择1个字符", ("PARTIAL", ours("keyboard.rs", "keyboard.header.hint"), "nosso limite é 3 caracteres, não 1")),
    (r"^Keyboard report rate$|^键盘回报率$", ("PARTIAL", ours("settings_page.rs", "KB option"),
                                              "o bloco KB option é lido/escrito; sem report rate do teclado")),
    (r"^Current device VID/PID|当前设备VIDPID", ("PARTIAL", ours("about_page.rs", "about.row.interface"),
                                                 "a página Sobre mostra USB/modelo; sem linha VID/PID dedicada")),
    # (4) image/animation editor + gallery save
    (r"保存图片|保存动画|新的图片|新的动画|图片名称|动画名称|^Image Name$|^Animation Name$|"
     r"^New Image$|^New Animation$|^Save Image$|^Save Animation$|保存静态灯效|保存动态灯效|"
     r"生成静态灯效|生成动态灯效|No frame data", ("MISSING", None,
                                                 "não há biblioteca de obras: o editor por tecla monta os quadros e envia "
                                                 "com confirmação, sem salvar/nomear uma obra nem listar as salvas")),
    (r"Image saving|Animation saving|图片已存在|没有找到图片|Image already exists|Image not found", OOS_COMMUNITY),
    (r"^Select Photo$|选择照片|Scroll wheel to adjust image size|滚动滚轮调整图片大小", ("PARTIAL", ours("screen_page.rs", "screen.perkey.import_button"),
      "a foto entra por 'Escolher arquivo…' na tela e 'Importar para a prancheta' lê PNG/BMP/GIF "
      "no rascunho por tecla; continua sem canvas para posicionar ou redimensionar a foto")),
    (r"^File Name$|^File Description$|文件名称|文件描述", ("PARTIAL", ours("localsettings_page.rs", "localsettings.export.no_file"),
                                                          "temos nome de arquivo local; sem metadados de publicação")),
    (r"Please save after editing in the light|light editing page|light editor|灯光编辑页|"
     r"Please return to the light", ("MISSING", None,
                                     "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),
    (r"^Disabled$|^已禁用$", ("COVERED", ours("keyboard.rs", "keyboard.slot.disabled_draft"), None)),


    (r"^Fn KeyMatrix change$|^Fn key matrix$|^Fn Key Swap$", ("MISSING", None,
                                                              "sem tecla Fn especial no editor; só HID/consumer")),
    (r"rhythmPlayMode|^Square$|^Circle$|^Tricicle$|^Mountain$|^Spectrum$", OOS_WIN),
    (r"^LightFireWorks$|^Endless$|^LightTrain$|^LightMusicFollow", ("MISSING", None,
                                                                   "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),
    (r"(?i)red heart|heart at the|crystal[s]? spread|laser|snake animation|pixel aliens|"
     r"matrix|meteor|aurora|firefl(y|ies)|space invaders|ECG|lightning|neon beams|stardust|"
     r"concentric rings|fireworks|flames|lavender|glow", ("OUT_OF_SCOPE", None,
                                                          "amostra/descrição do gerador de efeitos por IA; IA fora do escopo")),
    (r"Help users generate|marketing copy|blog post|SEO-optimized|summary generation", OOS_AI),
    (r"^Cannot recognize this GIF", ("PARTIAL", ours("screen_page.rs", "screen.image.choose_button"),
                                          "aceitamos PNG/JPEG; GIF é recusado, sem mensagem equivalente")),
    (r"Dynamic Key ?troke|^DKS$|动态键程", ("MISSING", None,
                                          "DKS de quatro níveis (magnético) não é produzido; a seção Teclas avançadas "
                                          "grava DKS de um alvo com janela de tempo")),
    (r"全程连续快速触发|Full Travel Continuous|防误触|Anti-Accidental|Rapid Trigger will only reset",
     ("MISSING", None, "sem RT contínuo nem modo anti-toque nesta GUI")),
    (r"^Key [12]$|^按键[12]$", ("PARTIAL", ours("keyboard.rs", "keyboard.advanced.intro"),
                                "o editor grava um valor por slot; bind de duas teclas não existe")),
    (r"^Super Mode$|^超频模式$|超频模式说明|wider angle range", ("PARTIAL", ours("mouse.rs", "kill mode (20K FPS)"),
                                  "'kill mode' existe; o 'super mode' de ângulo é outro campo do fornecedor")),
    (r"Scroll Displacement|Scroll the wheel to move the icon|Mouse wheel up down forbidden",
     ("PARTIAL", ours("mousetest_page.rs", "mousetest.listen_button"),
      "a roda aparece nos eventos evdev; sem métrica de deslocamento nem trava de configuração")),
    (r"^Local Configuration$|^本地配置$", ("PARTIAL", ours("localsettings_page.rs", "Exportar cópia"),
                                           "temos arquivos locais; não há lista de configurações locais nomeadas")),
]

# --------------------------------------------------------------------------
# (0b) Onda atual: controles que entraram desde a última régua. Vem ANTES de
# todas as tabelas para que um motivo vencido ("não há editor", "sem estatística",
# "sem desenho") não vença um controle que hoje existe. Cada âncora é resolvida
# na extração: literal/símbolo que sumir vira MISSING (lost), nunca linha morta.
CURRENT_RULES = [
    # ---- onda final: aviso de janela, timing da tela, contador de slots,
    # parâmetros genéricos, cabeçalho da imagem, rótulo de efeito e salvar
    # global. Vem ANTES de todas as tabelas: motivo vencido ("não há aviso",
    # "sem contador", "sem parâmetros") não pode vencer controle que já existe.
    (r"(?i)^(?:⚠️ )?(window size is too small.*|the current window size is too small.*|"
     r"the window size may continue to shrink.*|switch to a larger display.*|current size)$",
     ("COVERED", ours_symbol("app.rs", "pub fn window_warning"),
      "banner de janela abaixo de 1280×720 (app::MIN_WINDOW/window_warning): mostra o "
      "tamanho atual e avisa que os painéis ficam cortados ou rolam, como o fornecedor, "
      "sem bloquear nada")),
    (r"(?i)^(check window|still continue)$",
     ("PARTIAL", ours_symbol("app.rs", "pub fn window_warning"),
      "o aviso é um banner que não bloqueia e informa o tamanho (window_warning); não há "
      "diálogo com os botões 'Check Window'/'Still continue' para clicar")),
    (r"(?i)^(reload|retry|something went wrong on this page|press ctrl \+ .*)$",
     ("OUT_OF_SCOPE", None,
      "chrome do renderer web do app oficial: 'recarregar', 'repetir' e o zoom de "
      "página (Ctrl +/-) só existem porque a tela é uma página Electron; esta GUI é "
      "nativa (egui/eframe), não tem página para recarregar nem escala de página, e o "
      "tamanho da janela tem aviso próprio (app::window_warning); Zoom In/Zoom Out "
      "como tecla continuam sendo keycode (KEYCODES)")),
    # ---- menu Mais: o grupo de ações e o que ele faz com a sessão do desktop
    # (sysmenu). Vem antes das tabelas para que o motivo vencido ("não há
    # integração de bandeja/auto-start/notificações") não vença o controle atual.
    (r"(?i)^more$",
     ("COVERED", ours_symbol("sysmenu.rs", "sysmenu.more"),
      "menu 'Mais' no topo reúne o que estava espalhado pelas abas — salvar esquema "
      "completo, importar/exportar, descoberta HID, Sobre, Sistema e sair — e devolve "
      "pedidos por MenuSignals sem tocar na sidebar (sysmenu::draw)")),
    (r"(?i)^startup options$",
     ("COVERED", ours_symbol("sysmenu.rs", "sysmenu.system"),
      "as opções de sistema ficam no submenu 'Sistema' do menu Mais: minimizar ao "
      "fechar, iniciar com a sessão, notificações e reset de fábrica recusado "
      "(sysmenu::draw/SystemMenu)")),
    (r"(?i)^start on boot$",
     ("COVERED", ours_symbol("sysmenu.rs", "sysmenu.autostart"),
      "o switch 'iniciar com a sessão' grava e remove o XDG autostart "
      "(sysmenu::set_autostart/write_autostart/autostart_path, arquivo "
      "epomaker-gui.desktop) — sem registro do Windows e sem crate nova")),
    (r"(?i)^notification settings$",
     ("COVERED", ours_symbol("sysmenu.rs", "sysmenu.notifications"),
      "o switch 'notificações do desktop' só liga se probe_notifier achar o "
      "notify-send; sem ele a linha mostra NOTIFY_ABSENT em vez de fingir o envio "
      "(sysmenu::set_notifications/notify)")),
    (r"(?i)^minimize to tray when closed.*$",
     ("PARTIAL", ours_symbol("sysmenu.rs", "minimizar ao fechar"),
      "o switch 'minimizar ao fechar' existe e o X esconde a janela em vez de "
      "encerrar (CloseAction::Minimize/request_quit); a bandeja em si é ausente por "
      "decisão (TRAY_ABSENT: o eframe 0.31 não expõe StatusNotifier/AppIndicator e "
      "uma bandeja exigiria crate nova), então a janela vai para a barra de tarefas, "
      "não para um ícone de bandeja")),
    # ---- reset de fábrica do mapa/iluminação: recusado com motivo medido
    (r"(?i)^(reset lighting|restore factory settings|restoring factory settings.*)$",
     ("OUT_OF_SCOPE", ours_symbol("sysmenu.rs", "sysmenu.factory_reset_refused"),
      "reset de fábrica com escrita: recusado, não escondido — não existe blob de "
      "padrões para layouts e camadas arbitrários (o próprio app responde "
      "noDefaultKeycodeForLayer e só oferece 'resetar tudo'); regravar a região "
      "inteira é o caminho de brick que esta GUI nunca provou, e uma interrupção no "
      "meio deixaria a camada pela metade. O caminho seguro é por tecla e por preset "
      "(SAFE_RESET_PATH: Restore Key com releitura comparada)")),
    # ---- contagem regressiva na tela: não há opcode, a ausência é medida
    (r"(?i)^(\*can set any screen countdown|screen countdown)$",
     ("OUT_OF_SCOPE", ours_symbol("screen.rs", "ABSENT_FEATURES"),
      "sem opcode de tela: o '倒计时' do fornecedor é o keycode 10 24 00 00, não um "
      "comando de painel, e nenhuma das famílias tem byte de contagem regressiva; a "
      "ausência é medida e declarada na aba Tela e na tela Sobre "
      "(screen::ABSENT_FEATURES)")),
    (r"(?i)^(key has been modified|key modified\. please click the save button|"
     r"key deleted\. please click the save button|key is full)$",
     ("COVERED", ours_symbol("perkey.rs", "pub fn slot_counter_line"),
      "o estado 'alterações pendentes' fica na barra até o Confirmar e o editor mostra o "
      "contador de slots por camada, 'camada N · X de Y slots' "
      "(perkey::slot_counter_line/filled_in_layer/slot_total); a macro mostra o orçamento "
      "usado/limite (MacroBudget) e recusa o slot cheio antes de gravar")),
    # Saída com rascunho: o diálogo de saída existe (app::has_pending_draft →
    # request_close/CloseOutcome → exit_dialog, com 'Descartar e sair' e
    # 'Continuar editando'). O que ele NÃO cobre é o aviso ao sair da página de
    # esquema do fornecedor — daí o veredito continuar PARTIAL.
    (r"(?i)^(unsaved modifications detected.*|please save the keys.*)$",
     ("COVERED", ours_symbol("app.rs", "pub(crate) fn request_close"),
      "o aviso de modificações não salvas é o diálogo de saída 'Sair sem gravar?' "
      "(has_pending_draft decide, request_close devolve CloseOutcome::ConfirmDiscard e "
      "exit_dialog oferece 'Descartar e sair'/'Continuar editando'); o gatilho é fechar a "
      "janela, não voltar à home, mas a pergunta e as duas respostas são as mesmas")),
    (r"(?i)^(the current scheme is unsaved.*)$",
     ("PARTIAL", ours_symbol("app.rs", "pub(crate) fn request_close"),
      "o fornecedor pede 'sincronizar ou cancelar' antes de editar a tecla; os nossos "
      "esquemas são locais com autosave e o diálogo de saída cobre fechar a janela com "
      "rascunho (request_close/exit_dialog) — não há 'sincronizar' porque não há nuvem "
      "(decisão registrada na tela Sobre)")),
    (r"(?i)^(advanced options|advanced setting|parameter settings|performance setting|settings|"
     r"increasing the key debouncing time.*)$",
     ("COVERED", ours_symbol("settings_page.rs", "pub(crate) const SETTING_FIELDS"),
      "a aba Ajustes tem a tabela 'Parâmetros genéricos': os seis campos que o modelo já lê "
      "e escreve, com faixa, GET/SET, estado lido e filtro por nome/faixa "
      "(SettingFieldSpec/SETTING_FIELDS/setting_fields) — nenhum campo inventado")),
    (r"(?i)^(screen playback mode|click to switch|loop playback|playback method|switch playback)$",
     ("PARTIAL", ours_symbol("screen.rs", "pub const IMAGE_HEADER"),
      "o cabeçalho de imagem tem 7 campos (IMAGE_HEADER: cmd, quadro, total, atraso, "
      "página LE16, len, ck) e nenhum byte de modo ou laço (header_has_mode_byte=false); "
      "a aba mostra a tabela e declara a ausência, e taxa/ciclo vêm de set_timing")),
    (r"(?i)^rainbow wave sweeps all keys.*$",
     ("PARTIAL", ours_symbol("light_page.rs", "pub fn pair_label"),
      "descrição do efeito arco-íris (Onda + RANDOM_COLOR_FLAG): o seletor lista o efeito "
      "com nome do fornecedor, chave do codec e id (EffectOption::pair_label), mas não "
      "reproduz a descrição longa como texto da tela")),
    (r"(?i)^lighting effect$",
     ("COVERED", ours_symbol("light_page.rs", "pub fn pair_label"),
      "todo efeito é rotulado com nome do fornecedor + chave do codec + id "
      "(EffectOption::pair_label) e a obra salva leva a mesma identidade "
      "(effectlib::EffectEntry::identity_label), nunca 'id N'")),
    (r"(?i)^(\*?\s*please click the save button to save the scheme after setting is complete|"
     r"save|save failed|saved successfully|save configuration)$",
     ("COVERED", ours_symbol("localsettings_page.rs", "global_save_card"),
      "o cartão 'Salvar esquema completo' grava as seis áreas do modelo no mesmo "
      "SchemaStore em dois gestos (global_save_card/global_save_step), com estado de "
      "sucesso e de falha no próprio cartão")),
    (r"(?i)^save fn configuration$",
     ("PARTIAL", ours_symbol("localsettings_page.rs", "global_save_card"),
      "o salvar global cobre as seis áreas de Ajustes; a configuração Fn vai à placa pelo "
      "fluxo da aba Fn, sem esquema nomeado próprio")),
    (r"(?i)^save method.*auto save$",
     ("PARTIAL", ours_symbol("localschemas.rs", "pub fn autosave"),
      "o esquema nomeado grava por autosave a cada mudança (SchemaStore::autosave) e o "
      "salvar completo é manual em dois gestos; não há seletor 'método de salvamento'")),
    (r"(?i)^(count|delay|interval|ms|time|frame rate|image interval)$|^(帧数|图片间隔)$",
     ("COVERED", ours_symbol("screen.rs", "pub fn set_timing"),
      "o cartão de reprodução mostra N quadros, atraso por quadro em ms, taxa derivada e "
      "duração de um ciclo (SetTiming/set_timing), tudo derivado do cabeçalho real")),
    (r"(?i)^(minutes|分钟)$",
     ("COVERED", ours("settings.rs", "settings.knob_label.sleeptime"),
      "a unidade em minutos é a do sleeptime: quatro temporizadores em min em Ajustes "
      "(SettingKnob::SleepTime)")),
    (r"(?i)^(loop time|循环时间)$",
     ("PARTIAL", ours_symbol("screen.rs", "pub fn set_timing"),
      "não há byte de laço no cabeçalho (header_has_mode_byte=false); a tela mostra a "
      "duração de um ciclo derivada do atraso (set_timing) e declara a ausência da contagem")),
    (r"(?i)^(page|页)$",
     ("PARTIAL", ours_symbol("screen.rs", "pub const IMAGE_HEADER"),
      "a página do cabeçalho (LE16) é calculada e aparece na tabela de bytes; não há "
      "controle de paginação na tela")),
    (r"(?i)^(size|尺寸)$",
     ("PARTIAL", ours_symbol("screen.rs", "pub fn panel_for"),
      "a geometria publicada (320×172, 240×240, 394×142) é validada na importação "
      "(panel_for); não há editor de tamanho — a imagem manda")),
    (r"(?i)^(seconds|秒)$",
     ("PARTIAL", ours("settings_page.rs", "settings.mouse_sleep.intro_line"),
      "o sleeptime edita minutos e o frame leva segundos; não há campo de segundos na UI")),
    (r"(?i)^(name|rename|rename successful|name cannot be empty|"
     r"the name cannot exceed 20 characters)$",
     ("COVERED", ours_symbol("localschemas.rs", "pub fn rename"),
      "o esquema nomeado cria e renomeia com validação: vazio recusado e teto de 20 "
      "caracteres (localschemas::name_error/rename; cartão 'Esquemas nomeados')")),
    (r"(?i)^new$",
     ("COVERED", ours_symbol("localschemas.rs", "pub fn create(&mut self, name: &str)"),
      "o cartão 'Esquemas nomeados' cria um esquema com nome provisório "
      "(SchemaStore::create), edita nome/descrição e grava por autosave")),
    (r"(?i)^new fn config$",
     ("PARTIAL", ours_symbol("localschemas.rs", "pub fn create(&mut self, name: &str)"),
      "o SchemaStore cria esquema nomeado das seis áreas de Ajustes; uma configuração Fn "
      "nomeada própria não existe — a camada Fn vai à placa pela aba Fn")),
    (r"(?i)^(static layer|dynamic layer)$|^(静态图层|动态图层)$",
     ("PARTIAL", ours_symbol("screen_canvas.rs", "pub struct ScreenCanvas"),
      "a prancheta de pixels da TELA existe (ScreenCanvas/CanvasFrame: pincel, borracha, "
      "balde, quadros e ClearAllGuard); ela pinta um plano só, sem as camadas estática e "
      "dinâmica que o editor do fornecedor separa")),
    (r"(?i)^please switch to custom mode first$",
     ("PARTIAL", ours_symbol("calibration_page.rs", "SENSITIVITY_PRESETS"),
      "o modo Custom de KeyMagnetismMode existe (código 3) e os três presets gravam o "
      "modo; a tela não exige trocar para Custom antes de editar, porque edita campo a campo")),
    (r"(?i)^sensitive$",
     ("MISSING", None,
      "preset 'Sensitive' do fornecedor: nossos três presets são Comfort/Game/Office "
      "(SENSITIVITY_PRESETS) e o modo Sensitive do codec é o do preset Office — não há "
      "entrada com esse nome")),
    (r"(?i)^ultimate lighting atmosphere$",
     ("MISSING", None,
      "efeito de atmosfera do fornecedor sem par entre as 26 identidades do codec "
      "(royuan_codec::effects::Effect); a aba não inventa modo")),
    (r"(?i)^when turned on, the sensor.*$",
     ("PARTIAL", ours_symbol("mouse_page.rs", "Painel de desempenho"),
      "o painel de desempenho tem seis campos (resposta, ângulo, tiro contínuo, roda, "
      "kill mode, perfil), mas não o toggle de desempenho máximo do sensor (menos "
      "latência, mais consumo)")),
    (r"(?i)^restore board$|^恢复画板$",
     ("PARTIAL", ours_symbol("screen_canvas.rs", "pub struct ClearAllGuard"),
      "a prancheta tem ClearAllGuard: limpar exige armar; não há 'Restaurar quadro' "
      "depois de limpar (a limpeza devolve preto e não guarda o anterior)")),
    # ---- luz lateral (SET_SLEDPARAM 0x08 / leitura 0x88)
    (r"(?i)^(sled[ _]|side light$)", ("COVERED", ours_symbol("light_page.rs", "pub struct SledDraft"),
                 "cartão de luz lateral da sub-aba Light Edit (SledDraft/SledPlan): "
                 "efeito da tabela da família, velocidade, brilho, opção e cor montam "
                 "SET_SLEDPARAM 0x08; GET_SLEDPARAM 0x88 lê o estado")),
    # ---- mouse magnético: dois lados, RT e háptico
    (r"(?i)^(both \(l\+r\)|haptic feedback|rapid trigger|read current config|"
     r"strong|left and right buttons have different)",
     ("COVERED", ours_symbol("mouse_magnetic.rs", "Side::Both"),
      "cartão do mouse magnético: travel/RT/háptico por lado, com 'os dois lados' "
      "(Side::Both) editando L e R juntos; 0x9F lê e 0x42..0x48 escreve por lado")),
    (r"(?i)^(travel setting & test|after enabling, pressing a key)",
     ("PARTIAL", ours_symbol("magnetic_page.rs", "travel_setting"),
      "o editor cobre travel/RT/háptico por lado; o teste de percurso ao vivo "
      "(simulated displacement test) não existe na tela")),
    # ---- efeitos salvos em disco (My Works)
    (r"(?i)^(new light effect|save (static|dynamic) light effect|"
     r"(dynamic|static) light effect saved successfully|"
     r"failed to save (static|dynamic) light effect)$",
     ("COVERED", ours_symbol("effectlib.rs", "pub fn save"),
      "sub-aba My Works: grava, lista, renomeia e apaga efeitos em disco "
      "(effectlib::EffectDoc/rename/delete, create-only com hash); a falha de "
      "gravação é recusada com o motivo, não truncada")),
    # ---- macro: balanço press/release antes de salvar
    (r"(?i)^(press event|unreleased keys|the last key must be released|"
     r"do\(es\) not have corresponding release event|"
     r"it is recommended to delete the press event of this key|"
     r"warning! the recorded scheme has unreleased keys)",
     ("COVERED", ours_symbol("macro_page.rs", "pub fn unreleased_warning"),
      "o editor de macro mostra 'teclas não soltas' pelo balanço press/release do "
      "backup e pede confirmação antes de salvar (macro_page::unreleased_warning)")),
    # ---- seleção múltipla: menu do canvas
    (r"(?i)^(all keys|select all|cancel all selection|cancel selection)$",
     ("COVERED", ours_symbol("selection.rs", "pub fn select_all"),
      "menu do canvas tem 'Selecionar todas' e 'Cancelar seleção' "
      "(selection::select_all; KeyMenu::SelectAll/ClearSelection)")),
    # ---- DKS de quatro funções (magnético)
    (r"(?i)^(one key implements four functions|single key implements 4 functions)",
     ("COVERED", ours_symbol("dks_editor.rs", "pub struct DksDraft"),
      "DKS de quatro funções na aba magnética: quatro limiares make/break em "
      "0,1..=3,3 mm e quatro ações de um byte (dks_editor::DksDraft/dks_card)")),
    # ---- RT contínuo
    (r"(?i)^(full travel continuous rapid trigger|this feature prevents accidental triggering|"
     r"when enabled, rapid trigger will only reset)",
     ("COVERED", ours_symbol("calibration_page.rs", "MagnetAction::Stream"),
      "'RT contínuo' é o SET_MAGNETISM_REPOR 0x1B (MagnetAction::Stream), "
      "ligado/desligado na aba Calibração, e o anti-toque é campo do preset")),
    # ---- teste de mouse: contadores por botão/anomalia
    (r"(?i)^(button [45]|left button|middle button|right button|press/release|"
     r"move the mouse quickly in circles)$",
     ("COVERED", ours_symbol("inputstats.rs", "pub struct MouseStats"),
      "contadores do teste de mouse lidos do fluxo evdev (inputstats::MouseStats/"
      "ButtonStat): pressões, solturas, menor intervalo, anomalia e duplo clique "
      "normal; a janela é editável (DoubleClickWindow)")),
    (r"(?i)^abnormal jitter$",
     ("PARTIAL", ours_symbol("inputstats.rs", "pub struct MouseStats"),
      "os contadores cobrem pressão/soltura, intervalo, anomalia e duplo clique; "
      "'jitter' (variação do movimento) não é medido")),
    # ---- teste de teclado: fluxo cru e contadores
    (r"(?i)^(current mode|input value|keydown|keyup|live event stream)$",
     ("COVERED", ours_symbol("rawinput.rs", "pub struct RawEvent"),
      "a página de teste mostra o evento cru do kernel (código, valor e instante) "
      "no fluxo ao vivo, com KeyDown/KeyUp e o perfil; os contadores derivam do "
      "mesmo log (inputstats)")),
    # ---- tela: prancheta, obras, limpar e cabeçalho
    (r"(?i)^(clear screen|one-click clear screen|screen clearing (successful|failed))$",
     ("COVERED", ours("screen_page.rs", "screen.simple.send_clear_button"),
      "o botão 'Limpar tela…' manda SimpleCommand::Clear (0xAC) com confirmação e "
      "Notice do ack; a prancheta tem ClearAllGuard para não limpar sem armar")),
    (r"(?i)^(screen description|screen name)$",
     ("COVERED", ours("screen_page.rs", "screen.canvas.description_hint"),
      "a obra da prancheta tem nome e descrição validados por "
      "screen_artlib::validate_name (vazio, limite de 48 e caracteres de controle "
      "são recusados)")),
    (r"(?i)^(image saving (successful|failed)|animation saving (successful|failed)|"
     r"please save after editing the canvas\.?)$",
     ("COVERED", ours_symbol("screen_artlib.rs", "pub fn save"),
      "a prancheta grava a obra em disco create-only com hash "
      "(screen_artlib::ScreenArtDoc::save); gravar depois de editar é o mesmo "
      "'Salvar obra', e a falha vira mensagem da tela")),
    (r"(?i)^no frame data to save$",
     ("PARTIAL", ours_symbol("screen_canvas.rs", "pub struct ScreenCanvas"),
      "a prancheta nunca fica sem quadro (limpar devolve preto) e a arte nunca "
      "fica vazia; não há recusa própria de 'sem dados de quadro'")),
    (r"(?i)^screen$",
     ("COVERED", ours("screen_page.rs", "screen.tab.title"),
      "aba Tela do dispositivo: imagem/animação, relógio, idioma, brilho, efeito "
      "e prancheta de pixels na resolução do painel")),
    (r"(?i)^(can set any screen countdown|screen countdown)$",
     ("MISSING", None,
      "contagem regressiva na tela não existe: o painel simples não tem campo de "
      "countdown nem widget de contagem")),
    (r"(?i)^print screen$",
     ("PARTIAL", ours("screen_page.rs", "screen.tab.title"),
      "o teste de tela mostra os comandos simples; não há captura de tela do "
      "sistema ('Print Screen' do app web)")),
    (r"(?i)^note: this operation will clear the screen animation",
     ("PARTIAL", ours_symbol("screen_page.rs", "fn undo_screen"),
      "o aviso do fornecedor é sobre limpar a tela na placa (0xAC), que não pode "
      "ser desfeito; o rascunho da prancheta tem desfazer/refazer (undo_screen)")),
    (r"(?i)^(screen playback mode|click to switch|loop playback|playback method|"
     r"switch playback|rainbow wave sweeps all keys)",
     ("PARTIAL", ours_symbol("screen_page.rs", "sem seletor de modo"),
      "o cabeçalho da imagem leva quadro, total e atraso; não há byte de modo, "
      "laço ou 'tocar uma vez' — a tela declara a ausência (screen::absent_feature)")),
    # ---- rótulos de iluminação: efeito real ou amostra do gerador por IA
    (r"(?i)^music beat$",
     ("COVERED", ours_codec("effects.rs", "    MusicFollow2,"),
      "é o efeito Music Follow 2 (id 22 de Effect::ALL), escolhido no seletor da "
      "aba Iluminação")),
    (r"(?i)^(cyberpunk neon|dark blue base|deep-sea bioluminescence|frost crystals|"
     r"galaxy swirl|lava cracks|on dark red|purple, pink, and gold particles|"
     r"snake effect: red elongated snake|failed to generate (dynamic|static) light effect|"
     r"the keyboard only supports static lighting)",
     OOS_AI),
    (r"(?i)^paste the canvas lighting javascript code first$",
     OOS_WIN),
    # ---- editar: o editor de tela tem desfazer; o do keymap não
    (r"(?i)^(edit|modify)$",
     ("PARTIAL", ours("keyboard.rs", "keyboard.slot.new_key"),
      "editar é escolher outro valor no slot; a tela tem desfazer/refazer do "
      "rascunho (undo_screen/redo_screen), o keymap não")),
]
# --------------------------------------------------------------------------
# (7) regras por símbolo da onda nova: descoberta (fases/overlay/estado vazio),
# nota de pareamento, escala de brilho/velocidade, bloqueio do power save, som
# de clique e simulação do teste cru. Vêm ANTES de todas as tabelas: cada uma
# cita o símbolo que existe hoje, e o veredito velho da tela ("sem overlay",
# "sem som", "a simulação não existe") não pode vencer o controle que já existe.
SYMBOL_RULES = [
    # ---- descoberta: fases, overlay e estado vazio
    (r"^Device is not connected$",
     ("COVERED", ours_symbol("discovery.rs", "pub fn empty_state"),
      "o painel de descoberta tem estado vazio próprio (discovery::DiscoveryPhase/"
      "EmptyState::EMPTY e empty_card: 'Nenhum dispositivo compatível no HID' com o "
      "que fazer); a fase DiscoveryPhase::Failed mostra o motivo da enumeração "
      "recusada e o overlay_text/covers_list cobre a lista")),
    (r"^Connecting device, please wait$",
     ("COVERED", ours_symbol("discovery.rs", "welcome.searching"),
      "DiscoveryPhase::Scanning cobre a lista com o overlay 'Conectando…' "
      "(overlay_text/covers_list) enquanto a enumeração do HID roda")),
    (r"^Detected device, auto connecting, please wait",
     ("PARTIAL", ours_symbol("discovery.rs", "welcome.searching"),
      "o overlay de enumeração existe (DiscoveryPhase::Scanning, 'Conectando…'), mas "
      "nada conecta sozinho: a varredura só lê interfaces e ler/gravar vira job na "
      "barra")),
    # ---- pareamento: tom do link e nota do cartão
    (r"^2\.4G device is not connected$|^Bluetooth device is not connected$|"
     r"^The selected receiver has not detected.*|"
     r"^The selected Bluetooth device has not detected.*",
     ("COVERED", ours_symbol("wireless_page.rs", "pub fn pairing_note"),
      "wireless_page::pairing_note monta a nota do cartão a partir do slot lido: "
      "LinkTone::Missing diz que o receptor 2.4G/Bluetooth não detectou o pareado e o "
      "detalhe mostra os bytes esperados; o byte do 0x8F continua cru, nunca vira "
      "'pareado'")),
    # ---- escala qualitativa de brilho e velocidade
    (r"^(Dark|Bright)$",
     ("COVERED", ours_symbol("qualitative.rs", "pub fn brightness_scale"),
      "brilho é o campo 0..=4 da aba Iluminação e qualitative::brightness_scale "
      "oferece Baixa/Média/Alta apontando para 0/2/4, com o nível numérico ao lado")),
    (r"^(Slow|Fast)$",
     ("COVERED", ours_symbol("qualitative.rs", "pub fn speed_scale"),
      "velocidade é o mesmo campo 0..=4 e qualitative::speed_scale oferece "
      "Baixa/Média/Alta apontando para 0/2/4, com o nível numérico ao lado")),
    # ---- power save bloqueia a edição de luz
    (r"^Power Saving Mode$",
     ("COVERED", ours_symbol("light_page.rs", "pub fn power_save_lock"),
      "o power save é lido (0x85 no gen2) e escrito no yc500 (0x06, PowerSavePlan); "
      "quando a leitura diz ligado, power_save_lock bloqueia a escrita de luz")),
    (r"^Power saving mode does not allow setting light effects$",
     ("COVERED", ours_symbol("light_page.rs", "light.power_save.lock"),
      "o bloqueio é o literal POWER_SAVE_EDIT_LOCK, aplicado por power_save_lock em "
      "todos os caminhos de escrita de luz (opções, efeito, cor por tecla)")),
    # ---- som de clique do teste
    (r"^(Turn on sound effects|Turn off sound effects)$",
     ("COVERED", ours_symbol("clicksound.rs", "pub fn controls"),
      "a página de teste tem o switch 'som de clique' (rawtest_page::sound → "
      "clicksound::ClickSound/controls): ClickSound::probe escolhe Player "
      "(canberra-gtk-play ou paplay/pw-play com SYSTEM_BELL), o beep é limitado por "
      "MIN_GAP_MS e a ausência de player vira ABSENT; a escolha persiste em "
      "prefs_path()")),
    # ---- simulação do teste cru
    (r"^(Simulation Settings|Simulation Test)$",
     ("COVERED", ours_symbol("rawtest_page.rs", "pub simulate"),
      "o teste de teclado/mouse tem o modo 'simulação' (rawtest_page::simulate) que "
      "injeta linhas de simulation::SimStep/script/inject/presses, marcadas como "
      "sintéticas na coluna Origem (rawinput::RawEvent.synthetic)")),
    (r"^Stop Test$",
     ("COVERED", ours_symbol("rawtest_page.rs", "mouse.mag_live_stop"),
      "o cartão do teste tem 'Parar' (para de escutar) e 'Limpar' (zera o log); o "
      "mesmo painel serve teclado e mouse")),
]

# --------------------------------------------------------------------------
# (0) Fechamento dos overlays, do limpar/apagar, do fluxo de desabilitar e dos
# controles do mouse que entraram nos dois últimos commits. A régua anterior
# lia estes itens como PARTIAL/MISSING com um motivo que deixou de valer quando
# o controle entrou no código. Cada regra cita o símbolo que existe hoje — e o
# bloco vem antes de todas as tabelas para que o motivo vencido não vença o
# controle atual. O que continua aberto aqui tem motivo medido: defaultDPI não
# publicado, campo do fornecedor sem comando no codec, trava que não existe.
CLOSURE_RULES = [
    # ---- overlay estático de espera: cada frase do fornecedor é uma etapa
    (r"(?i)^detected device, auto connecting, please wait\.\.\.$",
     ("COVERED", ours_symbol("notice.rs", "notice.wait.connecting"),
      "a frase é a etapa Connecting do overlay de espera (WaitStep::Connecting/title, "
      "overlay::wait_notice/draw_wait), desenhada enquanto o Job de varredura HID roda")),
    (r"(?i)^initializing device, please wait\.\.\.$",
     ("COVERED", ours_symbol("notice.rs", "notice.wait.initializing"),
      "a frase é a etapa Initializing do overlay (WaitStep::Initializing/title), com o "
      "detalhe 'abrindo o transporte e pedindo a primeira página'")),
    (r"(?i)^reading device configuration, please wait\.\.\.$",
     ("COVERED", ours_symbol("notice.rs", "notice.wait.reading_config"),
      "a frase é a etapa ReadingConfig do overlay (WaitStep::ReadingConfig/title), usada "
      "enquanto os GETs de configuração rodam sem escrita")),
    (r"(?i)^initialization complete, transferring\.\.\.$",
     ("COVERED", ours_symbol("notice.rs", "notice.wait.transferring"),
      "a frase é a etapa Transferring do overlay (WaitStep::Transferring/title), com a "
      "barra de progresso dos frames que saem um a um")),
    (r"(?i)^please wait\.\.\.$",
     ("COVERED", ours_symbol("notice.rs", "notice.wait.loading"),
      "a frase é a etapa Loading do overlay (WaitStep::Loading/title), para leitura e "
      "decodificação de arquivo")),
    (r"(?i)^load failed$",
     ("COVERED", ours_symbol("overlay.rs", "pub fn draw_error"),
      "o painel curto de erro (overlay::draw_error) pinta a linha de falha devolvida por "
      "Notice::line, inclusive IoFailed/FileFailed; a barra continua com o mesmo texto")),
    # ---- limpar: função do slot e escopo do gesto
    (r"(?i)^clear$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) fn clear_scope_line"),
      "o gesto 'Desabilitar a tecla' limpa a função do slot (SlotAction::Clear) e mostra "
      "o escopo exato antes de confirmar (clear_scope_line)")),
    (r"(?i)^current clear item$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) fn clear_scope_line"),
      "a linha 'Limpar a função de N tecla(s): …' (clear_scope_line) é o item atual do "
      "gesto de limpar, com o mesmo seletor de grupo do fornecedor")),
    # ---- apagar: macro, obra, efeito e esquema local, sempre em dois passos
    (r"(?i)^(delete|delete failed|delete success)$",
     ("COVERED", ours_symbol("localsettings_page.rs", "pub(crate) fn delete_confirmed"),
      "apagar existe por superfície (macro, obra, efeito, esquema local) com confirmação "
      "em dois passos (localsettings_page::delete_confirmed) e a linha de resultado vem "
      "de Notice::deleted/Notice::file_failed")),
    (r"(?i)^delete all frames$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub fn delete_all_frames"),
      "'apagar todos os quadros' é gesto próprio com guarda (DeleteAllGuard); a obra pode "
      "ficar vazia e a camada recusa com LayerError::NoFrames em vez de inventar quadro")),
    (r"(?i)^restore board$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub fn restore_cleared"),
      "'Restaurar quadro' devolve o retrato guardado antes de limpar/apagar todos "
      "(restore_cleared/can_restore_cleared, retrato consumido no uso)")),
    (r"(?i)^no frame data to save$",
     ("COVERED", ours_symbol("screen_canvas.rs", "NoFrames"),
      "a camada sem quadro recusa gravar com LayerError::NoFrames ('camada … sem dados de "
      "quadro: a obra está vazia e a prancheta não inventa um quadro')")),
    (r"(?i)^note: this operation will clear the screen animation.*$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub fn restore_cleared"),
      "a limpeza da prancheta é armada (ClearAllGuard) e reversível (restore_cleared): o "
      "aviso 'não pode ser desfeito' do fornecedor é mais forte que o nosso gesto, que "
      "guarda o retrato antes de apagar")),
    # ---- fluxo guiado de desabilitar: as três instruções e o item atual
    (r"(?i)^1\. select the key to disable on the left mouse\.$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) const DISABLE_STEPS"),
      "as três instruções do fornecedor são DISABLE_STEPS na página, numeradas e "
      "apontando para a grade/losango desta janela")),
    (r"(?i)^2\. after selecting the key, click the \"disable mouse\" button to disable\.$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) const DISABLE_STEPS"),
      "o passo 2 é a instrução de DISABLE_STEPS e o botão existe ('Desabilitar a tecla', "
      "SlotAction::Clear), com confirmação antes de tocar o rascunho")),
    (r"(?i)^3\. after disabling, the mouse button will not be triggered, and disabling can be restored to default\.$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) const DISABLE_STEPS"),
      "o passo 3 é a instrução de DISABLE_STEPS: a tecla desabilitada não dispara e "
      "'Restaurar o valor lido' devolve o valor que a placa devolveu (SlotAction::Restore)")),
    (r"(?i)^current disabled item$",
     ("COVERED", ours_symbol("keyboard.rs", "pub(crate) fn disabled_item_line"),
      "'Item desabilitado atual: tecla N (…) ou nenhum' é disabled_item_line, calculado "
      "comparando o rascunho com a leitura original (disabled_by_draft)")),
    # ---- identificação da placa
    (r"(?i)^current device vid/pid:\s*$",
     ("COVERED", ours_symbol("app.rs", "pub(crate) fn selected_vid_pid"),
      "a página Sobre tem a linha dedicada 'VID/PID (par selecionado)' alimentada por "
      "GuiApp::selected_vid_pid (o par da sessão, não constante de catálogo)")),
    # ---- teste do mouse: APM, jitter e deslocamento da roda
    (r"(?i)^abnormal jitter$",
     ("COVERED", ours_symbol("inputstats.rs", "pub fn jitter_label"),
      "o jitter é medido por eixo (média de |delta_n - delta_{n-1}|, MouseStats::jitter) e "
      "rotulado por jitter_label; sem dois eventos no eixo, o rótulo diz '—'")),
    (r"(?i)^scroll displacement$",
     ("COVERED", ours_symbol("inputstats.rs", "pub wheel_travel"),
      "o deslocamento da roda é a soma de |valor| por evento (MouseStats::wheel_travel/"
      "wheel_events) e aparece no cartão do teste de mouse")),
    (r"(?i)^scroll the wheel to move the icon$",
     ("COVERED", ours_symbol("mousetest_page.rs", "Scroll Displacement"),
      "girar a roda entra no deslocamento acumulado do teste (wheel_travel, com o líquido "
      "e o horizontal ao lado), exatamente o gesto que a frase pede")),
    # ---- prancheta: geração automática de quadros
    (r"(?i)^auto fill frame$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub fn auto_fill_frame"),
      "'preencher automaticamente' insere o quadro intermediário entre o atual e o "
      "seguinte (auto_fill_frame), com erro tipado quando não há o que interpolar")),
    (r"(?i)^auto generate frame animation$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub fn auto_generate_frames"),
      "'gerar animação' espaça N quadros entre o primeiro e o último (auto_generate_frames) "
      "respeitando MAX_FRAMES e recusando zero/obra cheia com AutoFrameError")),
    # ---- mouse: janela Super do ângulo e os dois modos de resposta
    (r"(?i)^super mode$",
     ("COVERED", ours_symbol("mouse.rs", "pub fn super_mode_note"),
      "a janela Super amplia o mostrador de ângulo para ±90° (AngleRange::Super/"
      "clamp_angle) e o texto diz que o frame 0x18 não muda — não há byte de super mode")),
    (r"(?i)^after enabling, a wider angle range can be adjusted.*$",
     ("COVERED", ours_symbol("mouse_page.rs", "pub(crate) fn angle_window_label"),
      "o seletor Standard/Super (angle_window_label) é o que muda a faixa: ±45° ou ±90°, "
      "com o valor grampeado antes de gravar o mesmo 0x18")),
    (r"(?i)^key response$",
     ("COVERED", ours_symbol("mouse.rs", "pub const RESPONSE_MODES"),
      "os dois modos do registro (Estável 0 / Extremo 1) estão no seletor do painel de "
      "desempenho e vão no byte do SET_KEY_RESPONSE 0x0C, como o fornecedor")),
    (r"(?i)^extreme mode: unlock all hardware potential.*$",
     ("COVERED", ours_symbol("mouse.rs", "pub const RESPONSE_MODES"),
      "a descrição é a do modo Extremo (ResponseMode::help_pt: resposta mais rápida, "
      "menor latência, mais sensível a toque acidental); o modo Estável é o par")),
    (r"(?i)^scroll emulation$",
     ("PARTIAL", ours_symbol("mouse.rs", "pub const RESPONSE_MODES"),
      "os modos de resposta do registro existem (RESPONSE_MODES, 0x0C); 'scroll emulation' "
      "é outro campo do fornecedor (não é o wheel release do 0x55) e não tem comando no codec")),
    # ---- iluminação: as duas teclas de próximo/anterior de efeito
    (r"(?i)^cycle lighting modes$",
     ("COVERED", ours_symbol("light_page.rs", "pub fn effect_cycle_keys"),
      "as duas direções são keycodes de firmware resolvidos por nome (EffectDirection/"
      "EffectCycleKey, 'Effect Inc' 0D 01 01 e 'Effect Dec' 0D 01 02); a tela nomeia e "
      "manda atribuir no keymap, sem inventar escrita")),
    # ---- prancheta: camada estática e dinâmica
    (r"(?i)^(dynamic layer|static layer)$",
     ("COVERED", ours_symbol("screen_canvas.rs", "pub enum CanvasLayer"),
      "CanvasLayer::Static/Dynamic separa o quadro único (imagem) da animação; "
      "frames_for_layer/plan_for_layer montam o plano por camada")),
    # ---- detecção do modelo no catálogo
    (r"(?i)^auto detect$",
     ("COVERED", ours_symbol("profile_presets.rs", "pub fn auto_detect_profile"),
      "a aba Ajustes mostra 'Detecção do modelo' com família, tipo de switch, curso e SO "
      "(auto_detect_profile/DetectedProfile); o que o catálogo não declara aparece com o "
      "motivo, nunca inferido de outro modelo")),
    # ---- par de teclas (combo de dois): cada campo aceita uma tecla
    (r"(?i)^key [12]$",
     ("COVERED", ours_symbol("snapkey_page.rs", "pub struct SnapKeyForm"),
      "as duas posições do par são escolhidas no SnapKeyForm (set_first/set_second) e o "
      "grupo exige duas teclas diferentes na mesma camada, com recusa tipada")),
    (r"(?i)^combination key: 1 character max$",
     ("COVERED", ours_symbol("snapkey_page.rs", "pub struct SnapKeyForm"),
      "cada posição do par guarda uma única tecla (SnapKeyForm::set_first/set_second) e um "
      "combo de uma tecla no editor grava a tecla simples (ComboChoice::Single)")),
    # ---- trava do botão esquerdo: o editor existe, a trava não
    (r"(?i)^please keep at least one mouse left button function.*$",
     ("PARTIAL", ours_symbol("remap_page.rs", "pub fn presets"),
      "o editor dos 16 botões existe (remap_page::presets/remap_tab), mas não há trava que "
      "exija manter uma função no botão esquerdo antes de editar")),
    # ---- duplo clique normal: contador e janela existem no teste do mouse
    (r"(?i)^normal double click$",
     ("COVERED", ours_symbol("mousetest_page.rs", "normal_double_clicks"),
      "o teste conta o duplo clique normal por botão (MouseStats::normal_double_clicks, "
      "janela 5..=500 ms) e o controle de janela está na tela; abaixo da janela é anomalia")),
    # ---- roda como alvo de esquema: a métrica existe, a trava não
    (r"(?i)^mouse wheel up down forbidden to set \"touch_repeat\" type scheme$",
     ("PARTIAL", ours_symbol("mousetest_page.rs", "Scroll Displacement"),
      "o deslocamento da roda é medido no teste (wheel_travel/wheel_events); a trava que "
      "proíbe atribuir a roda ao esquema 'touch_repeat' não existe no remapeamento — os 16 "
      "botões, roda inclusive, aceitam função")),
    # ---- reset de DPI: o botão existe, o default não é publicado
    (r"(?i)^reset all dpi$",
     ("PARTIAL", ours_symbol("dpi_editor.rs", "pub fn reset_dpi"),
      "o reset existe e grava o bloco quando o registro publica os padrões (reset_dpi/"
      "DpiReset); como o fornecedor não publica defaultDPI (DPI_DEFAULT_NOT_PUBLISHED), a "
      "tela hoje recusa e declara a ausência — falta dado do fornecedor, não código")),
]

# --------------------------------------------------------------------------
# Onda atual: as frases que os módulos novos respondem. Cada item aponta para o
# símbolo que EXISTE hoje no código; o que ficou é declaração de ausência com a
# evidência (contagem regressiva sem opcode, atmosfera que não é identidade de
# efeito, camada Custom que o transporte não devolve, defaultDPI não publicado).
# --------------------------------------------------------------------------
WAVE3_RULES = [
    # ---- presets de sensibilidade: o conjunto do fornecedor agora é o nosso
    (r"^Comfort Mode$",
     ("COVERED", ours_codec("magnetism_ctl.rs", "    Comfort,"),
      "modo Comfort (código 0) de KeyMagnetismMode; o preset Beginner de "
      "SENSITIVITY_PRESETS é quem o grava")),
    (r"^Office Mode$",
     ("COVERED", ours_codec("magnetism_ctl.rs", "    Comfort,"),
      "'Office Mode' é o rótulo de escritório do mesmo perfil do modo Comfort (código 0): "
      "o fio só tem quatro modos (0..=3) e o texto do fornecedor descreve 1,5 mm com RT "
      "desligado — o preset Beginner grava exatamente isso")),
    (r"^(Game Mode|Gaming Mode)$",
     ("COVERED", ours_codec("magnetism_ctl.rs", "    Gaming,"),
      "modo Gaming (código 2) de KeyMagnetismMode; o preset Sensitive (Game Configuration) "
      "manda esse modo")),
    (r"^Game Configuration$",
     ("COVERED", ours("calibration_page.rs", 'name: "Sensitive"'),
      "o 'Game Configuration' do fornecedor é o preset Sensitive de SENSITIVITY_PRESETS "
      "(WASD em 0,1 mm com RT, demais 1,5 mm, modo Gaming)")),
    (r"^(Simulates the trigger sensitivity of a mechanical keyboard|"
     r"Optimized for gaming|Designed for players who seek the ultimate speed)",
     ("COVERED", ours_symbol("calibration_page.rs", "pub fn documented_hint"),
      "as três descrições do fornecedor são o documented_hint de SENSITIVITY_PRESETS "
      "(Beginner 1,5 mm/RT off, Sensitive WASD 0,1 mm com RT, Ultimate RT 0,04 mm): o "
      "texto virou consequência do preset, não promessa solta")),
    (r"(?i)^1\. You can scroll the mouse wheel in the board to zoom",
     ("COVERED", ours_symbol("screen_page.rs", "pub fn wheel"),
      "a prancheta: roda amplia/reduz a imagem (±10% por entalhe, proporção mantida, "
      "presa a 3× o painel — ImagePlacement::wheel), Espaço+arrastar move "
      "(ImagePlacement::drag) e Ctrl+Z/Ctrl+Y desfazem/refazem por gesto "
      "(undo_screen/redo_screen); o envio de GIF/imagem continua só no modo com fio")),
    (r"(?i)^After enabling, pressing a key will show a simulated displacement test",
     ("COVERED", ours_symbol("mag_live.rs", "pub struct TravelLive"),
      "o teste de deslocamento simulado da tecla existe ao vivo sobre o evdev somente-leitura "
      "(mag_live::TravelLive: amostras de press/release por lado, holds, resumo e linha) e a "
      "resposta da tecla continua no SET_KEY_RESPONSE 0x0C")),
    (r"(?i)^After replacing a switch, select the corresponding key and assign",
     ("COVERED", ours_symbol("keyboard.rs", "fn assign_switch"),
      "o tipo de switch é atribuído POR TECLA (assign_switch/per_key_switch/per_key_switch_name) "
      "e a grade pinta a faixa de cor do tipo (keygrid::switch_strip) — exatamente o passo que a "
      "frase pede, depois de trocar o switch")),
    (r"(?i)^Beginner Configuration$",
     ("COVERED", ours("calibration_page.rs", 'name: "Beginner"'),
      "preset Beginner de SENSITIVITY_PRESETS (1,5 mm nos dois cursos, RT desligado, modo "
      "Comfort de KeyMagnetismMode) — o texto do fornecedor é o nome do preset")),
    (r"(?i)^Check Window$",
     ("COVERED", ours_symbol("app.rs", "WindowSizeChoice::CheckWindow"),
      "o aviso de tamanho virou diálogo bloqueante: 'Check Window' mede e mostra o tamanho real "
      "(window_size_action/window_size_check) e 'Still continue' grava assim mesmo")),
    (r"(?i)^Countdown$",
     ("PARTIAL", ours_symbol("screen_page.rs", "pub fn countdown_declaration"),
      "ausência declarada com evidência: o fornecedor oferece contagem regressiva como widget, "
      "mas nenhum opcode do caminho de tela (0x22/0x25/0x27/0x28/0x29/0x2B/0x2E/0xAC/0xAD) leva "
      "alvo de contagem (COUNTDOWN_DECLARATION); a aba declara em vez de inventar o byte")),
    (r"(?i)^Device initialization failed\. Please check if the USB interface",
     ("COVERED", ours_symbol("discovery.rs", "pub const INIT_FAILURE_ACTION"),
      "a falha de inicialização vira uma linha acionável com a recuperação "
      "(discovery::init_failure_line/INIT_FAILURE_ACTION: reconectar cabo/receptor 2.4G e escolher "
      "o par de novo na mesma lista), sem sair da tela de falha")),
    (r"(?i)^Extended Characters$",
     ("COVERED", ours_symbol("usage.rs", "pub const EXTENDED_GROUPS"),
      "o painel 'Caracteres estendidos' existe como EXTENDED_GROUPS (Navegação, Função, Setas, "
      "Teclado numérico, Modificadores) sobre o catálogo HID/consumer (usage::extended_options), "
      "separado da grade básica de letras/dígitos/símbolos")),
    (r"(?i)^Fully press each left and right button to the bottom",
     ("COVERED", ours_symbol("mag_live.rs", "pub struct BottomWizard"),
      "o assistente existe: mag_live::BottomWizard/WizardStep percorre esquerdo→direito, exige "
      "segurar até o ponto acender (dot_lit/WIZARD_MIN_HOLD_MS), aceita repetição e não deixa "
      "pular botão; o resultado da calibração 0x40/0x41 vem da leitura")),
    (r"(?i)^Hunting Shark Competitive Mode$",
     ("COVERED", ours_symbol("mouse_guide.rs", "pub const MAX_PERFORMANCE_HELP"),
      "击鲨竞技模式 é o toggle de desempenho máximo: Field::True8k grava o SET_24G_TRUE_8K (0x0D) "
      "via max_performance_edit, com recusa declarada em link com fio (o 8K real é do 2.4 GHz)")),
    (r"(?i)^Keyboard Button$",
     ("COVERED", ours_symbol("remap_page.rs", "pub fn function_for_keycode"),
      "'Keyboard Button' é o keycode do catálogo virando função de botão: function_for_keycode "
      "cobre HID/combo/consumer/mouse/sistema e keycode_buttons percorre as 191 entradas; o teste "
      "exige encode() == bytes do keycode")),
    (r"(?i)^Knobs cannot be set to .*Press to Play.* type schemes$",
     ("COVERED", ours_symbol("keyscheme.rs", "pub fn assign_rule"),
      "a regra é uma só função: assign_rule recusa PlaybackMode::PRESS (touch_repeat) para "
      "SchemeTarget::Knob antes de montar o slot — o knob não tem slot de keymap, então não há "
      "frame que grave um esquema nele")),
    (r"(?i)^Mouse wheel up down forbidden to set",
     ("COVERED", ours_symbol("keyscheme.rs", "pub fn assign_rule"),
      "a mesma regra para SchemeTarget::WheelUp/WheelDown: assign_rule recusa o modo touch_repeat "
      "antes de montar o slot 0x09, nas duas direções da roda")),
    (r"(?i)^New Fn Config$",
     ("COVERED", ours_symbol("fn_page.rs", "pub struct FnSchemeStore"),
      "a configuração Fn nomeada existe: FnScheme (nome + imagem de uma camada com FN_IMAGE_BYTES) "
      "e FnSchemeStore (create/rename/remove/save em disco, create-only), listada e editável na "
      "aba Fn")),
    (r"(?i)^Note: This configuration cannot adjust the trigger settings$",
     ("COVERED", ours_symbol("calibration_page.rs", "pub const TRIGGER_LOCK_NOTICE"),
      "o aviso é TRIGGER_LOCK_NOTICE: o preset não grava travel/RT por tecla e a tela diz que os "
      "valores documentados são referência — o texto do fornecedor virou consequência escrita")),
    (r"(?i)^Please keep at least one mouse left button function",
     ("COVERED", ours_symbol("remap_page.rs", "pub const LEFT_LOCK_MESSAGE"),
      "a trava existe: check_left_button_lock recusa a troca que deixaria o mapa sem nenhum botão "
      "esquerdo (LEFT_LOCK_MESSAGE, bundle.pretty.js:4871) e libera depois de vincular outro botão "
      "ao esquerdo")),
    (r"(?i)^Please select the function or button to configure$",
     ("COVERED", ours_symbol("remap_page.rs", "pub const PICK_HINT"),
      "as duas entradas do fornecedor existem: PickMode (botão→função ou função→botão) leva ao "
      "mesmo rascunho/Confirmar, com a linha 'selecione a função ou o botão a configurar' "
      "(PICK_HINT) e buttons_using para achar quem já usa a função")),
    (r"(?i)^Please switch to custom mode first$",
     ("COVERED", ours_symbol("calibration_page.rs", "calibration.presets_card.custom_button"),
      "a edição por tecla exige o modo Custom e a tela oferece 'Mudar para Custom…' "
      "(custom_mode_gate; 0x1D no yc500, declarado impossível no gen2); sem Custom o ajuste fino "
      "fica travado com o motivo")),
    (r"(?i)^Preview failed$",
     ("COVERED", ours_symbol("screen_page.rs", "pub fn preview_failed_line"),
      "a falha de prévia tem linha própria com o motivo real do decoder e o aviso de que nada foi "
      "enviado (preview_failed_line), separada do erro de envio")),
    (r"(?i)^Read from Custom Layer$",
     ("PARTIAL", ours_symbol("keyboard.rs", "pub const CUSTOM_LAYER_DECLARATION"),
      "ausência declarada com evidência: o transporte devolve só o bloco do keymap (0x80, 128 "
      "slots de 4 bytes); não há comando de camada Custom devolvendo outro mapa "
      "(CUSTOM_LAYER_DECLARATION), e a leitura é a mesma do keymap")),
    (r"(?i)^Read successfully$",
     ("PARTIAL", ours_symbol("keyboard.rs", "pub const CUSTOM_LAYER_DECLARATION"),
      "o resultado da leitura da camada Custom é a mesma do keymap (CUSTOM_LAYER_DECLARATION): o "
      "transporte só tem o bloco 0x80; a linha de sucesso não promete uma camada que não voltou")),
    (r"(?i)^Reset All DPI$",
     ("PARTIAL", ours_symbol("dpi_editor.rs", "pub fn reset_dpi"),
      "o reset existe e grava o bloco quando o registro publica os padrões (reset_dpi/DpiReset); "
      "defaultDPI não é publicado (DPI_DEFAULT_NOT_PUBLISHED, declarado em "
      "mouse_guide::POINTER_DEFAULTS_UNPUBLISHED), então a tela declara a ausência em vez de "
      "inventar estágios")),
    (r"(?i)^Save Fn Configuration$",
     ("COVERED", ours_symbol("fn_page.rs", "pub fn save"),
      "o esquema Fn nomeado é gravado em disco (FnSchemeStore::save, create/rename/remove) e vai à "
      "placa pelo fluxo da aba Fn, com o plano e o Confirmar de sempre")),
    (r"(?i)^Save Method: Auto Save$",
     ("COVERED", ours_symbol("local_save.rs", "pub enum SaveMethod"),
      "as duas opções do fornecedor existem: SaveMethod::Auto grava o esquema a cada mudança "
      "(SchemaStore::autosave) e Manual guarda até o botão salvar (autosaves())")),
    (r"(?i)^save scheme failed$",
     ("COVERED", ours_symbol("local_save.rs", "pub fn save_failed_line"),
      "a falha de gravação aparece em toast com o erro (save_failed_line + Toasts, TTL de 4 s), "
      "além do status do cartão — não fica só no campo")),
    (r"(?i)^Saved successfully\. You can view it in local configurations$",
     ("COVERED", ours_symbol("local_save.rs", "pub fn saved_line"),
      "o salvamento confirma em toast (saved_line + Toasts) e a lista de esquemas locais mostra o "
      "que foi salvo, com nome único (unique_name)")),
    (r"(?i)^Scroll wheel to adjust image size$",
     ("COVERED", ours_symbol("screen_page.rs", "pub fn wheel"),
      "a roda ajusta o tamanho da imagem mantendo a proporção (ImagePlacement::wheel: ±10% por "
      "entalhe, presa entre IMAGE_MIN_SIDE e 3× o painel)")),
    (r"(?i)^seconds$",
     ("COVERED", ours_symbol("device.rs", "pub struct SleepBounds"),
      "o sleep é editado em SEGUNDOS com a faixa do modelo (SleepBounds min/max/default_seconds lidos "
      "de sleepTimers; SleepEditor::for_model), e o protocolo converte para o byte do 0x06/0x07")),
    (r"(?i)^Sensitive$",
     ("COVERED", ours("calibration_page.rs", 'name: "Sensitive"'),
      "preset Sensitive de SENSITIVITY_PRESETS (WASD em 0,1 mm com RT, demais teclas 1,5 mm, modo "
      "Gaming de KeyMagnetismMode)")),
    (r"(?i)^Silent Height$",
     ("COVERED", ours_symbol("mouse_guide.rs", "pub fn lod_choices"),
      "o LOD vem da tabela do sensor (lod_choices/LodChoice::Levels: índice e mm publicados) e o "
      "sensor que não declara lift-off diz isso (lod_line), em vez de inventar altura")),
    (r"(?i)^Size$",
     ("COVERED", ours_symbol("screen_page.rs", "pub fn set_size"),
      "tamanho e posição da imagem são editáveis no canvas livre (ImagePlacement::set_size/drag, "
      "presos ao painel para ao menos um pixel ficar visível) e render() monta o quadro do painel")),
    (r"(?i)^Still continue$",
     ("COVERED", ours_symbol("app.rs", "WindowSizeChoice::StillContinue"),
      "o botão existe no mesmo diálogo bloqueante: 'Still continue' segue com o tamanho atual "
      "(window_size_action) depois de 'Check Window' medir a janela")),
    (r"(?i)^Successfully loaded to canvas\.$",
     ("COVERED", ours_symbol("screen_page.rs", "pub struct ImagePlacement"),
      "a imagem carregada entra no canvas da prancheta com posição e tamanho próprios "
      "(image_placement/ImagePlacement::fit/render) e a linha de status diz o tamanho em pixels")),
    (r"(?i)^The current scheme is unsaved\. Please sync or cancel",
     ("COVERED", ours_symbol("local_save.rs", "pub const UNSAVED_PROMPT"),
      "o prompt existe: UNSAVED_PROMPT + resolve_unsaved(dirty, choice) devolve Sync/Cancel/"
      "Discard antes de editar a tecla, em vez de descartar em silêncio")),
    (r"(?i)^The device is asleep, please wake it up first$",
     ("COVERED", ours_symbol("discovery.rs", "pub fn asleep_prompt"),
      "o aviso é derivado de evidência: asleep_prompt/SleepEvidence só chama a placa de dormindo "
      "quando todas as páginas voltaram como eco, a placa já respondeu e o timer de sleep venceu; "
      "o texto pede tecla/movimento para acordar")),
    (r"(?i)^The height at which the mouse cursor completely loses response",
     ("COVERED", ours_symbol("mouse_guide.rs", "pub fn lod_choices"),
      "o campo LOD existe e as alturas vêm da tabela do sensor (lod_choices); quando o sensor não "
      "publica lift-off a célula declara a ausência (lod_line) — nenhum milímetro inventado")),
    (r"(?i)^Travel Setting & Test$",
     ("COVERED", ours_symbol("keyboard.rs", "EditorTab::Travel"),
      "a aba 行程 (EditorTab::Travel) edita o travel com o motor de campos já provado e rotula o "
      "que falta; o teste ao vivo é mag_live::TravelLive (deslocamento simulado por tecla)")),
    (r"(?i)^Ultimate Configuration$",
     ("COVERED", ours("calibration_page.rs", 'name: "Ultimate"'),
      "preset Ultimate de SENSITIVITY_PRESETS (WASD em 0,1 mm, RT em 0,04 mm, modo Sensitive de "
      "KeyMagnetismMode) — o nome do fornecedor é o do preset")),
    (r"(?i)^Ultimate Lighting Atmosphere$",
     ("PARTIAL", ours_symbol("light_page.rs", "pub fn atmosphere_effect"),
      "ausência declarada com evidência: atmosphere_effect procura 'atmos' nas 26 identidades de "
      "Effect::ALL e devolve None — '极致光效氛围' é texto de marketing, não um modo de "
      "SET_LEDPARAM; a tela imprime a declaração em vez de inventar o byte")),
    (r"(?i)^Wakeup Settings$",
     ("COVERED", ours_symbol("wakeup_page.rs", "pub fn window"),
      "a tela de wakeup existe (wakeup_page::window/WakeupView): mostra os temporizadores do "
      "registro (timers_line), a instrução para acordar (wake_instruction) e o tempo quieto "
      "(quiet_line), com o sleep escrito em segundos")),
    (r"(?i)^When enabled, all settings will be applied immediately",
     ("COVERED", ours_symbol("local_save.rs", "pub enum ApplyMode"),
      "ApplyMode::Immediate envia assim que o plano valida — atrás de dry-run, switch avançado e "
      "job livre (apply_decision); ApplyMode::Confirm mantém o botão Confirmar como único remetente")),
    (r"(?i)^When turned on, the sensor.s maximum performance",
     ("COVERED", ours_symbol("mouse_guide.rs", "pub const MAX_PERFORMANCE_HELP"),
      "o texto é o help do toggle de 8K real (MAX_PERFORMANCE_HELP) ligado ao SET_24G_TRUE_8K "
      "(0x0D/0x8D) por Field::True8k; o mesmo toggle que o fornecedor chama de 击鲨竞技模式")),
]


RULES = (WAVE3_RULES + CLOSURE_RULES + SYMBOL_RULES + CURRENT_RULES + EVIDENCE_RULES + DECISION_RULES + WAVE_RULES + WAVE2_RULES + WIRELESS_RULES
         + CATALOG_RULES + KEYCODE_EXACT + USAGE_RULES + LIGHT_RULES + CORRECTIONS + KEYCODE_RULES + [
    # ---- keycodes whose English name collides with an out-of-scope word ----
    (r"^Email$|^Mail$|^Switch to Windows$|^Switch to macOS$|^Switch to Android$|^System switch$|"
     r"^Mission Control \(Mac\)$|^Siri \(Mac\)$|^Launchpad$|^Task View$|^Favorites$|"
     r"^Power down$|^Check battery$|^Keyboard lock$|^Mic Switch$|^App Ctrl$|^User image$|"
     r"^LED on/off$|^LED ON/OFF$|^Office / Gaming$|^WASD Change$|^Fn key matrix$|^Fn lock$|"
     r"^Fn Key Swap$|^Wheel swap$|^Caps swap$|^Caps LED$|^Input language$|^Charge LED|"
     r"^Sleep toggle$|^Sleep timer$|^Power save|^Win lock$|^WINLOCK$|^KB Lock$|"
     r"^Reset$|^System power$|^System sleep$|^System wake$|^Profile\+$|^Profile-$|"
     r"^Profile \+$|^Profile -$|^Profile\+ loop$|^Profile \+ \(cycle\)$|^Profile Loop$|"
     r"^Report rate|^Effect (Loop|Inc|Dec)|^Brightness( Loop| Inc| Dec)?$|^Speed( Loop| Inc| Dec)?$|"
     r"^Direction |^Color |^SLED |^2\.4G$|^2\.4G pairing$|^Bluetooth pairing$|^Bluetooth [0-9]$|"
     r"^Wired$|^Device \(wired|^Main class|^Loop class|^OLED switch$|^OLED wheel$|^DPI\+$|^DPI-$|"
     r"^Mouse Dpi$|^Light (Type|Effect|effect)|^Set Light|^Toggle Light",
     ("MISSING", None,
      "código de tecla/firmware do fornecedor sem entrada nomeada na tabela de 183 "
      "keycodes (keycodes.rs::KEYCODES) nem no catálogo HID/consumer (usage.rs)")),

    # ---------------- out of scope: AI ----------------
    (r"(?im)^ai$|^AI |AI助手|AI工具|AI实用|AI聊天|AI写作|AI图片|AI视频|AI音频|AI灯效|AI Assistant|"
     r"AI Chat|AI image|AI video|AI audio|AI Writing|ChatGPT|GPT|Bing|ByteDance|AI创作|"
     r"灵感|构思|创意输入|示例描述|灯效描述|生成灯效|提示词|小恐龙|T[‑-]Rex|"
     r"内容由AI生成|AI\b|text-to-image|text-to-video|image generation|video generation|"
     r"music creation|Text-to-speech|voice synthesis|writing assistant|chatbot|smart assistant|"
     r"SEO|DeepDream|style transfer|AI-driven|AI-generated|AI-based|AI-assisted|AI-powered|"
     r"总共生成|每帧 ?\d|动画持续|硬性约束|生成要求", OOS_AI),
    # ---------------- out of scope: marketing ----------------
    (r"雷神|加速器|免费领取|推荐工具|限时免费|立即体验|立即下载|CDK|口令|领取|跨境|acceleration time|"
     r"Recommended Tools|Try Now|Download Now|Limited-Time|Redeem|Esports-grade", OOS_PROMO),
    # ---------------- out of scope: legal ----------------
    (r"用户协议内容|用户协议|Terms of Use|Agree to User Agreement|同意用户协议|For testing purposes only|"
     r"new feature test platform|only provides new feature|new feature experience", OOS_LEGAL),
    # ---------------- out of scope: account/login ----------------
    (r"登录|登出|注册|密码|验证码|邮箱|账户|个人中心|个人信息|昵称|用户名|用户名称|"
     r"session|Session|session错误|the user name|the mailbox|user already|user not found|"
     r"invalid request|request body|request origin|too many|system is busy|"
     r"Login|Logout|Register|Password|Forgot Password|Recover Password|Verify Email|Verif Code|"
     r"Username|Email address|Account|Not logged in|Please login|Personal Information|"
     r"Please enter email|Please enter password|Please enter username|verification failed|"
     r"两次密码|密码不一致|修改密码|退出登录|请先登录|暂未登录|device ID|"
     r"characters, including letters|Password length|re-enter the new password|"
     r"old password is incorrect|logged in", OOS_ACCOUNT),
    # ---------------- out of scope: community/gallery ----------------
    (r"社区|分享|点赞|举报|下载量|下载成功|下载失败|我的作品|我的分享|我的点赞|作品|作者|"
     r"热门|最热|最新|收藏|赞|踩|评论|Community|Share|Downloads|Author|My Likes|My Shares|"
     r"My Works|Popular|Report(?! [Rr]ate)|Like|Dislike|download|share|report(?! [Rr]ate)|rename|Gallery|"
     r"键方案库|方案已|配置已存在|内容已存在|没有找到图片|图片已存在|下载|已复制|去领取|"
     r"Pornographic|Politically sensitive|Involves illegal|dislike this content|"
     r"report reason|specific reason", OOS_COMMUNITY),
    # ---------------- out of scope: OTA / firmware / IOT bridge ----------------
    (r"固件|升级|IOT|iot|驱动|救援|Recovery Mode|Firmware|firmware|Upgrade|update|Update|"
     r"bootloader|DFU|OTA|VC_redist|VCRUNTIME|Install|Next|Finish|error code|Error Code|"
     r"当前设备暂未加入|设备列表中|跳转至IOT|检查更新|获取设备|安装说明|Download Driver|"
     r"下载驱动|IOTPrompt|兼容win10|兼容多浏览器|驱动已经|当前驱动|当前IOT|"
     r"未检测到IOT|插件异常|尝试自动重连|IOT 连接意外断开|请重启驱动", OOS_OTA),
    # ---------------- out of scope: Windows / OS integration ----------------
    (r"lightSync|Win11|Dynamic Lighting|Dynamic Light|动态光效|动态RGB|Dynamic RGB|"
     r"个性化>|Background Lighting|Rongyuan Dynamic|灯光协同|Light Sync|"
     r"屏幕宽高比|Aspect Ratio|Standard Screen|Academy Flat|Anamorphic|"
     r"16:9|16:10|4:3|1:1|1\.37:1|1\.85:1|2\.35:1|Rhythm Mode|Screen Mode|"
     r"Screen Light|rhythmPlayMode|Gain$|Tilt Factor|Contrast Factor|Release Factor|"
     r"Minimum dB|Maximum dB|Attack Frames|Turn On Switches|Adjust Priority|top of the list|"
     r"Got it|Don't remind|Do not show for 30 days|Device compatibility|compatibility prompt|"
     r"^R$|^G$|^B$", OOS_WIN),
    # ---------------- out of scope: cloud / weather ----------------
    (r"同步天气|天气|System information|系统信息|system information|Sync Weather|Sync Data|Sync System|"
     r"云\b|云计算|服务器|Weather|weather|Temperature Unit|Celsius|Fahrenheit|"
     r"Location Name|location name|Querying|^Sync$", OOS_CLOUD),

    # ---------------- our tabs / top level ----------------
    (r"^键盘设置$", ("COVERED", ours("app.rs", "nav.eyebrow.keyboard"), None)),
    (r"^自定义按键$", ("COVERED", ours("keyboard.rs", "Teclas"), None)),
    (r"^特殊按键$", ("PARTIAL", ours("keyboard.rs", "Keycodes de firmware ({} entradas do fornecedor)"),
                    "o seletor lista as 126 entradas do codec em 5 categorias (HID, sistema, "
                    "consumer, mouse, firmware); não há aba 'Special Keys' separada porque a escolha "
                    "é por categoria dentro do editor")),
    (r"^功能$|^Functions$", ("PARTIAL", ours("keyboard.rs", "Funções"),
                             "a página existe e declara o que falta: atalho por função ainda não há")),
    (r"^鼠标功能$|Mouse Functions", ("PARTIAL", ours("keyboard.rs", "keycode"),
                                     "códigos de mouse não entram no editor de slot (só HID/consumer)")),
    (r"^Fn层设置$|^Fn Layer Settings$", ("COVERED", ours("fn_page.rs", "fn.read_button_debug"), None)),
    (r"^屏幕设置$|^Display Settings$", ("COVERED", ours("screen_page.rs", "screen.tab.title"), None)),
    (r"^灯光设置$|^Light Settings$|^Light Effect Settings$|灯效设置", ("MISSING", None,
     "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),
    (r"^磁轴设置$|^Magnetic Switch Settings$", ("COVERED", ours("magnetic_page.rs", "magnetic.title.actuation_per_key"), None)),
    (r"^高级键$|Advanced Key Settings", ("COVERED", ours("keyboard.rs", "keyboard.tab.advanced"),
                                                 "a seção Teclas avançadas cobre os sete tipos parametrizados: DKS, MT, "
                                                 "TGL, Fn Lock, Restore Key, System Key e Extended")),
    (r"^其他设置$|^Other Settings$", ("COVERED", ours("keyboard.rs", "keyboard.tab.other"), None)),
    (r"^组合键$|^Combo Keys$|组合键", ("COVERED", ours("keyboard.rs", "keyboard.header.hint"), None)),
    (r"^动态键程$|Dynamic Key Stroke|动态键程说明", ("COVERED", ours("advanced_form.rs", "DKS (toque + retenção)"),
                                                     "a seção Teclas avançadas grava DKS [0B camada alvo ms/10]")),
    (r"^板载$|^Profile$|^Profile \d$", ("COVERED", ours("settings_page.rs", "perfil ativo"), None)),
    (r"^fn板载$|^Fn Profile$|Fn板载", ("COVERED", ours("fn_page.rs", "fn.read_button_debug"), None)),
    (r"^轴体设置$|^Switch Settings$|轴体类型|Switch Type", ("COVERED", ours("keyboard.rs", "keyboard.legend.switch_type"),
        "o seletor de tipo existe: a legenda lê os switchTypes do registro do modelo, pinta a "
        "faixa por tipo e o operador escolhe quando o registro declara mais de um (switch_type.rs); "
        "o firmware não informa tipo por tecla")),
    (r"^模拟测试$|Simulation Test|^行程测试$|Simulation Settings", ("PARTIAL", ours("app.rs", "nav.key_test"),
        "nosso teste é a leitura evdev ao vivo; a simulação dentro do editor não existe")),
    (r"^唤醒设置$|Wakeup Settings", ("PARTIAL", ours("settings_page.rs", "wakeup.label.rest_24g"),
                                     "temos os temporizadores de sleep/wake; sem tela de wakeup dedicada")),
    (r"^行程设置$|Travel Settings", ("COVERED", ours("magnetic_page.rs", "magnetic.title.actuation_per_key"), None)),
    (r"^添加设备$|Add Device", ("PARTIAL", ours_symbol("discovery.rs", "pub fn panel"),
                                "o painel de descoberta lista os pares compatíveis do HID, cada linha com 'Selecionar'; não há um fluxo separado de 'adicionar dispositivo'")),
    (r"^读取设备配置$|Read Device Configuration", ("COVERED", ours("keyboard.rs", "magnetic.read.button"), None)),
    # Tela de boas-vindas: a primeira tela do nosso app é a de descoberta
    # (app::GuiApp::open_welcome/welcome_screen sobre discovery::welcome_panel:
    # WELCOME_TITLE, WELCOME_LEAD, welcome_line e a lista de placas com
    # Selecionar → welcome_pick). O texto "Welcome"/"Welcome To" tem par real.
    (r"^Welcome$|^Welcome To$|^Welcome to use$|^欢迎使用$",
     ("COVERED", ours_symbol("discovery.rs", "pub fn welcome_title"),
      "a primeira tela é a de boas-vindas: título 'Bem-vindo ao EPOMAKER Driver' "
      "(WELCOME_TITLE), uma linha do que a busca faz (WELCOME_LEAD/welcome_line) e a lista "
      "de placas do HID com 'Selecionar'; escolher a linha seleciona a placa e cai na aba "
      "Teclado (app::welcome_pick/dismiss_welcome)")),
    (r"^Device$|^设备$|^设备未连接$|^Device is not connected$",
     ("PARTIAL", ours_symbol("discovery.rs", "pub fn panel"),
      "a tela de boas-vindas e o painel de descoberta listam 'N dispositivo(s) "
      "compatível(is) encontrados no HID', com o estado vazio 'nenhum dispositivo "
      "compatível encontrado'; não há tela 'Device' separada nem 'dispositivo não "
      "conectado' como estado próprio (o vazio é o EmptyState)")),
    (r"无线模式欢迎页提示文本",
     ("OUT_OF_SCOPE", None,
      "aviso do driver do fornecedor sobre a primeira carga em modo sem fio; o nosso app "
      "abre o HID direto e não tem modo sem fio do driver, então não há 'primeira carga' "
      "para avisar — o texto não descreve byte nem controle nosso")),
    (r"2\.4G|蓝牙|Bluetooth|无线|Wireless|pairing|接收器|Standby|待机|8K|8k", ("MISSING", None,
     "nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio")),
    (r"个人作品库|暂无作品|跳转页码", ("OUT_OF_SCOPE", None,
     "galeria/works do fornecedor (community)")),
    # "Preview" sozinho é a prévia do efeito (faixa do rascunho), não a galeria:
    # light_page::effect_preview_card desenha a faixa sobre effect_preview_strip.
    (r"^预览$|^Preview$", ("COVERED", ours_symbol("light_page.rs", "pub fn effect_preview_strip"),
     "a aba Iluminação tem o cartão 'Prévia do efeito' (effect_preview_card): faixa de 32 "
     "amostras do rascunho (EFFECT_PREVIEW_SAMPLES/effect_preview_strip), rótulo com "
     "efeito/velocidade/brilho (effect_preview_label) e a nota de que a prévia por tecla "
     "depende do mapa tecla→LED (effect_preview_note)")),

    # ---------------- keymap editor ----------------
    (r"基本字符|Basic Characters", ("COVERED", ours("keyboard.rs", "keyboard.chars.basic_title"), None)),
    (r"拓展字符|Extended Characters", ("PARTIAL", ours("usage.rs", "Símbolos"),
                                       "nosso catálogo tem letras/dígitos/símbolos ASCII; sem conjunto estendido")),
    (r"^按键$|^Key$|^按键\d$|^Key \d$", ("COVERED", ours("keyboard.rs", "keyboard.slot.title_one"), None)),
    (r"^已选择按键$|Selected Key", ("PARTIAL", ours("keyboard.rs", "keyboard.slot.title_none"),
        "a tecla do cursor aparece com slot e nome e, com grupo, a barra mostra 'N teclas "
        "selecionadas · cursor na tecla X'; não há painel 'selected' separado")),
    (r"^已选择$|^Selected$", ("COVERED", ours("keyboard.rs", "keyboard.selection.selected_count_note"),
        "a legenda marca 'selecionada' e a barra mostra 'N teclas selecionadas · cursor na "
        "tecla X'; o conjunto inteiro é pintado com a cor de seleção")),
    (r"禁用按键|Disable Key|禁用鼠标|Disable Mouse|按键已禁用|this key is disabled|"
     r"default function has been modified|该按键的默认功能已被修改|Highlighting indicates",
     ("COVERED", ours("keyboard.rs", "keyboard.slot.disabled_draft"),
      None)),
    (r"恢复按键|Reset Key|恢复出厂设置|Restore Factory|Factory Settings", ("MISSING", None,
     "não há comando de reset de tecla nem de fábrica provado nesta GUI")),
    (r"清空功能|Clear Function|current_clear_item|Current Clear Item|^清空$|^Clear$",
     ("PARTIAL", ours("keyboard.rs", "Desabilitar a tecla"),
      "não há 'limpar' genérico: a função do slot é limpa por 'Desabilitar a tecla' no menu ⋮ "
      "(KeySlot::None), e o Confirmar decide o envio")),
    # Teclas avançadas: o cartão SnapKey/MDS cobre o vínculo de duas teclas (0x0A no
    # keymap, 0x65 no magnético). O que continua fora é a aba 'Quick Remap' com esse
    # nome e o modo 'Switch (Hold)' do TGL, que não tem forma de fio no codec.
    (r"快捷改键|Quick Remap", ("PARTIAL", ours("keyboard.rs", "keyboard.tab.advanced"),
      "não há aba 'Quick Remap' com esse nome: o rebind é por slot na aba Teclado (e a seleção "
      "múltipla aplica a escolha ao grupo no rascunho), e o grupo de duas teclas mora no cartão "
      "SnapKey/MDS de Teclas avançadas")),
    (r"请选择不同的按键|Please select different keys", ("COVERED", ours(
        "snapkey_page.rs", "um grupo precisa de duas teclas diferentes"),
      "duas posições iguais são recusadas antes do frame (SnapKeyError::SameKey) e o motivo "
      "aparece no cartão: 'um grupo precisa de duas teclas diferentes'")),
    (r"请选择按键1|请选择按键2|^Please select key 1$|^Please select key 2$", ("COVERED", ours(
        "snapkey_page.rs", "nenhuma tecla escolhida"),
      "cada linha do cartão mostra 'nenhuma tecla escolhida' até a escolha; 'usar selecionada' "
      "fica desabilitado com 'selecione a tecla no teclado acima' e o build recusa com "
      "SnapKeyError::Incomplete")),
    (r"选择任意键进行绑定|Select any key to bind", ("COVERED", ours(
        "snapkey_page.rs", "usar selecionada"),
      "o fluxo é escolher a tecla na grade e apertar 'usar selecionada' em cada uma das duas "
      "linhas do cartão SnapKey/MDS")),
    (r"当前绑定项|Current Binding Item", ("COVERED", ours("snapkey_page.rs", "1ª tecla"),
      "o cartão mostra a ligação em curso nas linhas '1ª tecla' e '2ª tecla', cada uma com "
      "picked_label (posição e valor do slot)")),
    (r"SnapKey|SNapKey|绑定2个选定的按键|bind two keys|Bind two selected keys|"
     r"two keys\. When both|Please select key",
     ("COVERED", ours("snapkey_page.rs", "SnapKey / MDS — grupo de duas teclas"),
      "cartão SnapKey/MDS: escolhe grupo (SnapKey alterna; MDS deixa a última pressionada "
      "vencer), número e as duas teclas, monta o plano por 0x0A ou 0x65 (session::write_snapkey), "
      "mostra frames/caminho e exige Restore Key para quem já está num grupo")),
    (r"开关（持续）|Switch \(Hold\)",
     ("PARTIAL", ours("advanced_form.rs", "TGL (troca de camada)"),
      "o codec só tem AdvancedKey::Tgl [08 00 04 layer] — troca presa, o 'Switch (Toggle)' do "
      "fornecedor; o 'Switch (Hold)', que troca só enquanto a tecla está pressionada, não tem "
      "forma de fio e não existe no formulário")),
    (r"调整按键时间|Adjust Key Time",
     ("COVERED", ours("keyboard.rs", "editor.advanced.time_label"), None)),
    (r"^MT$|^DKS$|按住_单击|快速点按|^Hold$|^Click$|^Long Press$|^Short Press$|"
     r"^Rapid Fire$|^Continuous$|连点|two playback modes|单个按键实现2种功能|按住按键则",
     ("COVERED", ours("advanced_form.rs", "MT (hold/tap)"),
      "o formulário grava DKS e MT com alvo e janela de tempo: o toque dispara o alvo e a "
      "retenção age na camada (MT) ou segue disparando (DKS)")),
    (r"^TGL$|切换开关|^Toggle$|^Toggle Switch$|Switch \(Toggle\)",
     ("COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
      "o TGL grava a troca de camada nos quatro níveis do fornecedor")),
    (r"^Loop$|^Fixed$|^Fixed Interval$|^Auto$|^Press$|^Press to Play$|"
     r"^循环$|^固定$|^固定间隔$|^自动$|^按下$|^按下播放$",
     ("COVERED", ours_symbol("light_page.rs", "pub fn light_playback_options"),
      "seletor 'Modo de reprodução da luz' no cartão de efeito: os 16 nibbles de opção do "
      "SET_LEDPARAM, gravados por set_light_playback_option (16+ recusado); o registro não "
      "exporta o nome do fornecedor, então cada entrada é família+índice, nunca efeito inventado")),
    (r"双星追逐|Twin-star chase",
     ("OUT_OF_SCOPE", None,
      "descrição de efeito de luz gerado por IA na nuvem do fornecedor; IA fora do escopo")),
    (r"^Fn$|fn锁定|Fn Lock|Fn按键无法修改|Fn key cannot be modified|需要保留至少一个带有Fn|"
     r"harps a", ("MISSING", None, "não há trava/edição de Fn como tecla especial nesta GUI")),
    (r"按键已修改|Key has been modified|按键已删除|按键已录满|Key is full|Please save the keys|"
     r"Unsaved modifications|未保存的修改|未保存请同步", ("PARTIAL", ours("keyboard.rs", "keyboard.other.pending_changes"),
         "mostramos o estado 'alterações pendentes'; sem contador de slots cheios")),
    # Seleção múltipla/arraste: o conjunto vive em selection.rs; a grade só
    # aplica a escolha ao grupo no rascunho, nada aqui escreve na placa.
    (r"^拖选$|Drag Select|^按键选择方式$|Key Selection Method", ("COVERED", ours_symbol(
        "selection.rs", "pub fn keys_in_rect"),
      "arrastar um retângulo seleciona toda tecla que ele toca (keys_in_rect) e Shift+clique "
      "alterna uma tecla; 'Aplicar às N selecionadas' grava a escolha no rascunho do grupo "
      "(keyboard.rs::select_rect/apply_choice_to_selection)")),
    (r"^未选择按键$|No Key Selected|^个按键$|^keys$", ("COVERED", ours("keyboard.rs", "keyboard.slot.title_group"),
      "a barra mostra '{N} teclas selecionadas · cursor na tecla X' com o grupo e "
      "'Nenhuma tecla selecionada' quando o conjunto está vazio")),
    (r"^所有按键$|^All Keys$|^全选$|^Select All$|^取消全选$|Cancel All Selection|^取消选择$|Cancel Selection",
     ("PARTIAL", ours("keyboard.rs", "keyboard.selection.apply_to_counted"),
      "não há item 'All Keys'/'selecionar todas' nem 'cancelar seleção': o conjunto cresce por "
      "Shift+clique ou retângulo, um clique simples substitui e a troca de perfil limpa")),
    (r"^确认$|^确定$|^Confirm$|Confirm changes", ("COVERED", ours("keyboard.rs", "common.confirm"), None)),
    (r"^取消$|^Cancel$", ("COVERED", ours("confirm.rs", "common.cancel"), None)),
    (r"^继续$|^Continue$", ("MISSING", None, "não há diálogo em etapas que precise de 'continuar'")),
    (r"^保存$|^Save$|保存配置|Save Configuration|保存方案|保存Fn配置|保存成功|Saved successfully|"
     r"保存失败|Save failed|保存静态灯效|保存动态灯效|Save Method|Auto Save", ("PARTIAL", ours("macro_page.rs", "macro.save_button"),
         "salvar existe por área (macro, backup); sem 'salvar' global de esquema")),
    (r"^删除$|^Delete$|删除成功|Delete Success|删除失败|Delete Failed|删除所有帧|Delete All Frames",
     ("PARTIAL", ours("macro_page.rs", "macro.delete_button"), "apagar existe para macro/arquivo; sem apagar genérico")),
    (r"^添加$|^Add$|添加编辑|Add/Edit|^Add Frame$|^Remove Frame$|^Copy Previous Frame$", ("PARTIAL", ours("screen_page.rs", "screen.perkey.import_button"),
        "adicionar existe como '＋ quadro' e 'Importar para a prancheta' (PNG/BMP/GIF no "
        "rascunho por tecla); sem 'add' genérico")),
    (r"^修改$|^Modify$|^编辑$|^Edit$|^撤回$|^Undo$|^恢复$|^Redo$", ("PARTIAL", ours("keyboard.rs", "keyboard.slot.new_key"), "editar = escolher outro valor no slot; sem desfazer/refazer de edição")),
    (r"^重命名$|Rename|^名称$|^Name$|^名称不能为空$|Name cannot be empty|^系统名称$", ("PARTIAL", ours("localsettings_page.rs", "localsettings.export.no_file"),
        "nomes existem em arquivos locais; não há renomear/validar nome de esquema")),
    (r"^描述$|^Description$|^作者$|^Author$|^描述长度|Description length", ("OUT_OF_SCOPE", None,
                                                                        "metadados de publicação na community")),
    (r"^操作$|^Actions$|^更多$|^More$|^其他$|^Other$", ("MISSING", None,
     "rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'")),
    (r"方案名称|Scheme name|Scheme Name|Configuration Name|Configuration Description|"
     r"Scheme Description|^New Scheme$|^New Configuration$|^New Fn Config$|^新的方案$|"
     r"^新的配置$|^新的Fn配置$|^New$|^new$|^Key Scheme$|^方案$|^配置名称$|^配置描述$|"
     r"please enter the configuration", ("PARTIAL", ours("localsettings_page.rs", "Exportar cópia"),
                                         "temos arquivos locais de configuração; sem esquemas nomeados/descritos")),
    (r"刷新|Reload|重试|Retry|页面运行出错|Something went wrong", ("MISSING", None,
     "não há recarga de página: o app é nativo, não web")),
    (r"缩放|Ctrl \+|Window size|窗口|Current size|当前尺寸|"
     r"larger display|仍然继续|Still continue", ("MISSING", None,
                                                "aviso de janela/zoom do app web; o egui redimensiona sem aviso")),
    (r"^显示$|^Display$|^隐藏$|^Hide$|展开|Expand|收起|Collapse", ("COVERED", ours("fn_page.rs", "fn.grid.header"),
        "mostrar/ocultar e expandir/recolher uma seção existem como seção colapsável "
        "(CollapsingHeader) da grade Fn")),
    # Saída: fechar a janela pergunta antes de perder rascunho
    # (app::request_close → CloseOutcome, exit_dialog 'Sair sem gravar?' com
    # 'Descartar e sair'/'Continuar editando'; has_pending_draft decide).
    (r"^Close$|^Exit$|^关闭$|^退出$",
     ("COVERED", ours_symbol("app.rs", "pub(crate) fn exit_dialog"),
      "fechar a janela pede confirmação quando há rascunho: request_close devolve "
      "CloseOutcome::ConfirmDiscard e o diálogo 'Sair sem gravar?' oferece 'Descartar e "
      "sair' (discard_and_exit) e 'Continuar editando' (keep_editing); sem rascunho fecha "
      "direto (CloseNow)")),
    (r"^Confirm close$|^确认关闭$",
     ("COVERED", ours_symbol("app.rs", "pub(crate) fn request_close"),
      "a confirmação de fechar é o segundo passo do diálogo de saída: request_close "
      "decide entre CloseNow e ConfirmDiscard antes de qualquer perda de rascunho "
      "(has_pending_draft cobre keymap, tela e plano pendente)")),
    (r"^Temporarily unavailable$|^暂不可操作$",
     ("OUT_OF_SCOPE", None,
      "aviso do prompt de compatibilidade de dispositivo do fornecedor (跳转 ao driver web "
      "IOT, 关闭设备兼容性提示); decisão registrada: sem web/IOT no nosso app, então o "
      "aviso não tem par — não é lacuna de código")),
    # Escala qualitativa: os três degraus são atalhos para o MESMO valor numérico
    # do controle ao lado (qualitative.rs); brilho/velocidade seguem numéricos.
    (r"^高$|^High$|^低$|^Low$|^中$|^Medium$", ("COVERED", ours_symbol(
        "qualitative.rs", "pub enum Level"),
      "Baixa/Média/Alta marcam o ponto de perfil, debounce, report rate, RT e háptico, sempre "
      "com o número ao lado; NOTE diz que é atalho para o mesmo valor, não tabela do fornecedor")),
    (r"^暗$|^Dark$|^亮$|^Bright$|^慢$|^Slow$|^快$|^Fast$", ("PARTIAL", ours_symbol(
        "light_page.rs", "pub enum LightField"),
      "brilho e velocidade continuam campos numéricos da aba Iluminação (LightField); a escala "
      "Baixa/Média/Alta cobre perfil, debounce, report rate, RT e háptico, não esses dois")),
    (r"^无$|^None$", ("COVERED", ours("i18n.rs", "magnetic.bulk.none_button"),
        "a opção 'nenhuma' existe como botão 'Nenhuma' que limpa a cor por tecla na aba Iluminação")),
    (r"^No data$|暂无数据|没有找到数据|No data found", ("COVERED", ours("rawtest_page.rs", "rawtest.empty_card.title"),
        "lista/painel vazio é o mesmo widget com outro rótulo ('Nada para mostrar ainda')")),
    (r"^秒$|^seconds$|^分钟$|^minutes$|^毫秒$|^ms$|^page$|^页$|^次$|^Count$|^Time$|^Interval$|"
     r"^Delay$|^Coordinates$|^Size$|^帧数$|Frame Rate|图片间隔|Image Interval|循环次数|Loop Count|"
     r"循环时间|Loop Time|^time$|数量", ("PARTIAL", ours("screen_page.rs", "screen.animation.per_frame_delay_label"),
                                       "unidades e intervalos existem no envio de tela/animação; sem os mesmos campos")),
    (r"^Prompt$|^提示$|^注意提示$|^Warning$|^警告$", ("PARTIAL", ours("magnetic_page.rs", "magnetic.confirm.dry_note"), "avisos existem por tela; sem componente 'prompt' genérico")),
    (r"^Reason$|^原因$", ("COVERED", ours("magnetic_page.rs", "magnetic.backup.reason_unknown"), None)),
    (r"^Getting|获取中|正在执行|Executing", ("COVERED", ours_symbol(
        "app.rs", "pub(crate) struct Job"),
      "o trabalho em curso é um Job na barra de trabalho, com rótulo e (done/total) enquanto as "
      "páginas saem; 'Executing'/'Getting' termina numa linha de Notice")),
    (r"执行完成|Execution Complete|执行成功|Execution successful|执行失败|Execution failed|"
     r"Invalid parameter|Invalid function|Unknown error|未知错误|无效的参数|错误类型|Error type|"
     r"不支持的灯效类型", ("COVERED", ours_symbol("notice.rs", "pub enum NoticeCode"),
      "toda execução publica uma linha de Notice (Landed com ack/leitura de volta, Diverged, "
      "Refused, IoFailed) e cada recusa carrega um NoticeCode do catálogo (E-ADV-01..E-CAN-11); "
      "não existe código 'desconhecido', toda falha é classificada")),
    (r"写入中|Writing, please wait", ("COVERED", ours("screen_page.rs", "screen.send.sending_status"),
      "o envio vira um Job cancelável ('enviando N página(s) de tela') com progresso (done/total) "
      "na barra de trabalho até o Notice final")),
    (r"写入成功|Write successful|写入失败|Write failed|写入完成|Writing Complete|"
     r"^Write$|^写入$|写入图片|Write Image|写入动画|Write Animation|Write to Device|^写入设备$|"
     r"写入自定义层|Write to Custom Layer", ("COVERED", ours_symbol(
         "notice.rs", "pub struct Notice {"),
      "a escrita termina numa linha só: Notice::landed quando o painel/leitura de volta confirma, "
      "Notice::refused/io_failed/diverged com o NoticeCode quando não; a área vem de Domain")),
    (r"读取成功|Read successfully|读取自定义层|Read from Custom Layer", ("PARTIAL", ours("keyboard.rs", "magnetic.read.button"),
      "a camada custom do painel não é lida: 'Ler da placa' é só o keymap, que mostra o "
      "resultado na grade; o import da aba Tela pinta o rascunho por tecla, não faz leitura")),
    (r"请稍候|Please wait|加载失败|Load Failed|保存失败|Please save after editing", ("PARTIAL", ours("app.rs", "app.boards_found_keymap_not_read"), "status de espera/erro existe na barra; sem overlay de carregamento")),
    (r"^Fixed$|^固定$", ("PARTIAL", ours("keyboard.rs", "keyboard.advanced.intro"), "modo 'fixed' só é decodificado")),
    (r"bullet|Bullet|弹药|Ammunition|Gun Switch|枪械|压枪|No gun selected|火力键|Rapid-fire",
     ("MISSING", None,
      "rótulo de jogo sem par nomeado nesta tela: munição e recuo têm aba própria "
      "(recoil_page.rs, planos 0x09/0x89) e a troca de arma é a função 22, mas um rótulo "
      "solto de 'bullet/fogo rápido' não vira controle nem byte")),

    # ---------------- mouse ----------------
    (r"DPI|dpi", ("COVERED", ours("mouse.rs", "DPI (estágios)"), None)),
    (r"回报率|Report Rate|report rate|polling", ("COVERED", ours("mouse.rs", "polling rate"), None)),
    (r"按键响应|Key response|极限模式|Extreme mode|稳定模式|Stable mode", ("COVERED", ours(
        "mouse.rs", "resposta da tecla"), None)),
    (r"运动同步|Motion Sync|motion sync|轴同步|Axis Synchronization|^[XY]-axis$", ("COVERED", ours(
        "mouse.rs", "motion sync"), None)),
    (r"角度|Angle|angle tune|指针设置|Pointer", ("COVERED", ours("mouse.rs", "angle tune"), None)),
    (r"火力|Always Fire|always fire|持续点击", ("COVERED", ours("mouse.rs", "always fire"), None)),
    (r"静默高度|lift.?off|Lift", ("PARTIAL", ours("mouse.rs", "lift-off"),
                                   "o campo existe; parte dos sensores recusa LOD (declarado no código)")),
    (r"消抖|Debounce|debounce|防抖", ("COVERED", ours("mouse.rs", "debounce"), None)),
    (r"滚轮|Wheel|wheel|Scroll", ("COVERED", ours("mouse.rs", "liberação da roda"), None)),
    (r"直线修正|Straight Correction|移动修正|Move Correction|correção de linha", ("COVERED", ours(
        "mouse.rs", "correção de linha"), None)),
    (r"波纹修正|Ripple|ripple", ("COVERED", ours("mouse.rs", "ripple control"), None)),
    (r"击杀|Kill|kill mode|超频", ("COVERED", ours("mouse.rs", "kill mode (20K FPS)"), None)),
    (r"LED do receptor|Receiver LED", ("COVERED", ours("mouse.rs", "LED do receptor"), None)),
    (r"perfil onboard|Onboard|板载配置|perfil", ("COVERED", ours("mouse.rs", "perfil onboard"), None)),
    (r"鼠标测试|Mouse Testing|在线鼠标测试|Online Mouse|点击统计|Click Statistics|轨迹|Tracking|"
     r"实时坐标|Live Coordinates|异常检测|Anomaly|滚轮位移|Scroll Displacement|正常双击|异常双击|异常抖动|"
     r"点击开始|Click to Start|停止测试|Stop Test|快速移动鼠标|Press/Release|^左键$|^Left Button$|"
     r"^中键$|^Middle Button$|^右键$|^Right Button$|^四号键$|^Button 4$|^五号键$|^Button 5$",
     ("PARTIAL", ours("mousetest_page.rs", "mousetest.listen_button"),
      "temos o teste evdev (movimento/cliques ao vivo); sem estatísticas, trajetória ou detecção de anomalia")),
    (r"鼠标行程校准|鼠标磁轴|触觉反馈|Haptic|左右键行程|左右键快速|^Strong$|^Rapid Trigger$", ("MISSING", None,
     "recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos")),
    (r"鼠标按键|Mouse Button|键盘按键|Keyboard Button", ("PARTIAL", ours("keyboard.rs", "keycode"),
                                                         "o catálogo de slot cobre teclas de teclado; botões de mouse não entram")),
    (r"睡眠|Sleep|待机", ("PARTIAL", ours("settings_page.rs", "settings.row.sleep_title"),
                          "sleep do teclado existe em Ajustes; sleep/standby do mouse não")),
    (r"^鼠标$|^Mouse$", ("COVERED", ours("app.rs", "Mouse"), None)),

    # ---------------- screen / OLED ----------------
    (r"屏幕|Screen|display|OLED|Display", ("PARTIAL", ours("screen_page.rs", "screen.tab.title"),
                                            "temos imagem, animação, relógio, idioma, brilho e efeito; sem widgets nem editor de desenho")),
    (r"图片|Image|picture|PNG|JPEG|GIF|^Size$|尺寸", ("COVERED", ours("screen_page.rs", "screen.image.choose_button"), None)),
    (r"动画|Animation|animat|^帧|Frame Rate|Add Frame|Remove Frame|Copy Previous|Undo|Redo|Brush|Eraser|"
     r"画笔|橡皮擦|画板|Drawing Board|清空当前帧|删除所有帧|自动补帧|自动生成帧|Save Image|Save Animation|"
     r"Image Name|Animation Name|New Image|New Animation|静态图层|动态图层|Static Layer|Dynamic Layer",
     ("PARTIAL", ours_symbol("screen_canvas.rs", "pub struct ScreenCanvas"),
      "a prancheta de pixels da TELA existe (screen_canvas::ScreenCanvas/CanvasFrame: "
      "pincel, borracha, balde, quadros e ClearAllGuard); a unidade pede um recurso que "
      "ela ainda não tem (camada estática/dinâmica, restaurar quadro ou taxa por quadro)")),
    (r"循环播放|Loop Playback|^Loop$|播放方式|Playback Method|切换播放|Switch Playback|"
     r"屏幕播放方式|Screen Playback Mode|Click to Switch", ("PARTIAL", ours("screen_page.rs", "screen.animation.per_frame_delay_label"), "a animação sai com delay por quadro; sem modos de reprodução no painel")),
    (r"清除屏幕|清屏|One-Click Clear|Clear Screen|清除屏幕成功|清除屏幕失败|^Clear successfully|"
     r"Clear Successfully", ("COVERED", ours("screen_page.rs", "screen.simple.send_clear_button"), None)),
    (r"同步屏幕时间|Sync Screen Time|屏幕倒计时|Screen Countdown|倒计时|Countdown", ("PARTIAL", ours("screen_page.rs", "screen.simple.send_clock_button"), "mandamos o relógio do sistema; sem contagem regressiva no painel")),
    (r"亮度|Brightness", ("COVERED", ours("screen_page.rs", "screen.simple.send_brightness_button"), None)),
    (r"^灯光$|^Light$|灯带|Side light|灯效名称|Effect name|静态灯效|Dynamic Light Effect|Static Light Effect|"
     r"新的灯效|New Light Effect|灯光编辑|Light Edit|Pen Color|Color Picker|取色器|随机颜色|Random Color|"
     r"音乐律动", ("MISSING", None, "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),

    # ---------------- light effects ----------------
    (r"^(Light|sideLight|Led|SetLight|setLight|toggleLight)|灯效|灯带|呼吸|波浪|涟漪|繁星|扩散|川流|如影|"
     r"重击|正弦|彩景|百花|一石二鸟|峰回路转|多彩|飞雪|流星|霓虹|光影|炫彩|常亮|自定义色彩|图案[1-5]|"
     r"顺时针|逆时针|向内|向外|Z字形|^回形$|^upright$|^separate$|^intersect$|^Pattern \d$|"
     r"Music Mode|Breathing|Ripple|Wave|Starlight|Rainbow|Neon|Spectrum|Fireworks|Waterfall|Meteor|"
     r"Snow|Laser|Train|Snake|Flower|Kaleidoscope|Aurora|Matrix|Firefly|Space invaders|Pixel fireworks|"
     r"ECG|心跳|心电图|音乐节拍|北极光|彩虹|深海|火焰|银河|冰霜|熔岩|矩阵|太空|萤火虫|双星|像素烟花|"
     r"^Wave$|^Steady$|^Breathing$|^Custom \d$|^Off$|^Always On$",
     ("MISSING", None, "rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)")),
    (r"省电|Power Saving|低功耗|Low Power", ("PARTIAL", ours_symbol("light_page.rs", "PowerSaveReadOnly"),
                                             "power save existe (leitura 0x85 no gen2, escrita "
                                             "0x06 no yc500), mas a aba não tem botão de modo "
                                             "nem bloqueia a edição durante ele")),

    # ---------------- magnetic switches ----------------
    (r"行程|travel|Travel|触发点|Trigger point|Trigger Stroke|^RT |RT行程|Rapid Trigger|死区|Dead ?[Zz]one|"
     r"顶部死区|底部死区|Top Deadzone|Bottom Deadzone|actuation|TRIGGER", ("COVERED", ours("magnetic_page.rs", "magnetic.title.actuation_per_key"), None)),
    (r"校准|Calibration|Calibrat|开始校准|取消校准|Calibrating", ("MISSING", None,
     "não há assistente de calibração de curso; só edição numérica de travel/RT/deadzone")),
    (r"舒适模式|Comfort Mode|灵敏模式|Sensitive Mode|游戏模式|Game Mode|自定义模式|Custom Mode|"
     r"新手配置|Beginner|游戏配置|Game Configuration|极限配置|Ultimate|办公模式|Office Mode|"
     r"电竞模式|Gaming Mode|一键|预设|Preset|Hunting Shark|击鲨|^Sensitive$", ("MISSING", None,
                                                                             "não há presets de sensibilidade (só valores por campo)")),
    (r"防误触|Anti-Accidental|RT ?Stab|RTStab|增稳", ("MISSING", None,
                                                     "sem algoritmo RT Stab nem modo anti-toque nesta GUI")),

    # ---------------- settings ----------------
    (r"切换WASD|Toggle WASD|WASD", ("COVERED", ours("settings_page.rs", "WASD swap"), None)),
    (r"auto.?OS|自动识别操作系统", ("COVERED", ours("settings_page.rs", "auto-OS"),
                                   "o auto-OS do dispositivo é o 自动识别操作系统 da placa: checkbox 'auto-OS' em Ajustes lê e grava o bloco AUTOOSEN")),
    (r"KB option|键盘回报率|Keyboard report rate|回报率|Report rate", ("PARTIAL", ours(
        "settings_page.rs", "KB option"),
        "o bloco KB option é lido/escrito; sem controle de report rate do teclado")),
    (r"睡眠|Sleep|深睡|sleeptime", ("COVERED", ours("settings_page.rs", "settings.row.sleep_title"), None)),
    (r"参数设置|Parameter Settings|^设置$|^Settings$|高级设置|Advanced Setting|高级选项|Advanced Options|"
     r"^性能设置$|Performance Setting", ("PARTIAL", ours("app.rs", "Ajustes"),
                                        "há a aba Ajustes com os blocos reais; sem parâmetros genéricos")),
    (r"主题|外观|Appearance|^颜色$|^Color$|Theme|浅色|深色", ("PARTIAL", ours("about_page.rs", "tema claro"),
                                                           "temos um tema (claro, do app oficial); sem seletor de aparência")),
    (r"语言|Language|中文简体|Chinese Simplified|切换语言", ("PARTIAL", ours("screen_page.rs", "idioma"),
                                                            "idioma existe para o painel OLED; a UI do app é PT-BR fixa")),
    (r"开机启动|Start on boot|启动选项|Startup Options|最小化到托盘|Minimize to tray|Tray|托盘|"
     r"Notification settings|通知设置", ("MISSING", None,
                                         "não há integração de bandeja/auto-start/notificações nesta GUI")),
    (r"警告_方案存在未松开的按键|Unreleased keys|未抬起的按键|最后一个按键必须为抬起|"
     r"没有对应的抬起事件|建议删除该按键的按下事件|Press event|release event", ("PARTIAL", ours("macro_page.rs", "macro.invalid_text"), "o validador de macro recusa texto inválido; sem checagem de eventos soltos")),
    (r"^请稍候|Please wait", ("PARTIAL", ours("app.rs", "app.boards_found_keymap_not_read"), "status na barra; sem overlay")),

    # ---------------- macro ----------------
    (r"宏|Macro|macro|录制|Record|key recording|开始录制|停止录制|结束录制|录制已停止|Key is full",
     ("COVERED", ours("macro_page.rs", "macro.save_button"), None)),

    # ---------------- key test ----------------
    (r"按键测试|Key Test|键盘测试|Keyboard Testing|在线键盘测试|Online Keyboard|按下任意键开始测试|"
     r"Press any key|按键按下|KeyDown|按键抬起|KeyUp|已测试按键|Tested Keys|总操作次数|Total Actions|"
     r"APM|每分钟操作数|实时事件流|Live Event Stream|^Input Value$|输入值|Current Mode|当前所在模式",
     ("PARTIAL", ours("rawtest_page.rs", "rawtest.table.title"),
      "temos teste evdev ao vivo com eventos crus; sem APM/contadores")),
    (r"按键音效|sound effects", ("MISSING", None, "não há som na GUI")),

    # ---------------- keycodes that our usage catalog spells ----
    (r"(?i)^play ?/ ?pause$|播放暂停", ("COVERED", ours("usage.rs", "Play/Pause"), None)),
    (r"(?i)^volume up$|音量加", ("COVERED", ours("usage.rs", "Volume +"), None)),
    (r"(?i)^volume down$|音量减", ("COVERED", ours("usage.rs", "Volume -"), None)),
    (r"(?i)^mute$|^静音$", ("COVERED", ours("usage.rs", "Mudo"), None)),
    (r"(?i)^next track$|下一曲|^Scan Next Track$", ("COVERED", ours("usage.rs", "Faixa seguinte"), None)),
    (r"(?i)^previous track$|上一曲|^Scan Previous Track$", ("COVERED", ours("usage.rs", "Faixa anterior"), None)),
    (r"^Print Screen$|^PageUp$|^PageDown$|^PgUp$|^PgDn$|^Home$|^End$|^Insert$|^Delete$|^Pause$|^Stop$|"
     r"^WWW Home$|^Mail$|^Email$|^Calculator$|^My Computer$|^My computer$|^Media Select$|"
     r"^Media Player$|^播放器$|^计算器$|^邮件$|^我的电脑$|^系统按键$|^System Key$|^Media|^媒体|^Calculator",
     ("COVERED", ours("usage.rs", "Print Screen"), None)),
    (r"^Esc$|^Esc |^Enter$|^Backspace$|^Tab$|^Space$|^Caps Lock$|^Menu$|^Back$|^Forward$",
     ("COVERED", ours("usage.rs", "Caps Lock"), None)),
    (r"^Left$|^Right$|^Up$|^Down$|^向左$|^向右$|^向上$|^向下$|^LShift$|^RShift$|^LCtrl$|^RCtrl$|^LAlt$|^RAlt$|"
     r"^Shift|^Ctrl|^Alt|^WIN|^WIN_D|^LGui$|^RGui$|^Alt\+Tab$|ALT TAB", ("COVERED", ours("usage.rs", "LCtrl"), None)),
    (r"^F1$|^F2$|^F3$|^F4$|^F5$|^F6$|^F7$|^F8$|^F9$|^F10$|^F11$|^F12$", ("COVERED", ours("usage.rs", "F1"), None)),

    # ---------------- our own features the vendor also names ----
    (r"备份|Backup|backup|恢复|Restore|restaurar", ("COVERED", ours("backup_page.rs", "Fazer backup"), None)),
    (r"导入|Import|导出|Export|本地配置|Local Configuration|^Diretório$|Directory|^Arquivo|^File|"
     r"File Name|File Description|Select Photo|^路径", ("COVERED", ours("localsettings_page.rs", "Exportar cópia"), None)),
    (r"^关于$|About|^版本$|^Version$|App Version|Driver Version|APP版本|驱动版本|FPGA|固件版本",
     ("PARTIAL", ours("about_page.rs", "about.card.version_subtitle"), "a página Sobre mostra versão/stack; sem versões de app/driver")),
    (r"Searching for Devices|设备搜索中", ("COVERED", ours("app.rs", "app.job_searching_boards"),
      "a busca é um Job na barra ('procurando placas HID') e termina no painel de descoberta, "
      "que conta os pares compatíveis (discovery::summary); nenhum transporte é aberto")),
    (r"设置完成之后|Please click the save button|读取设备配置加载|Reading device configuration|"
     r"初始化|Initializing|连接设备|Connecting device|自动连接|auto connecting|"
     r"Detected device|欢迎使用", ("PARTIAL", ours_symbol("discovery.rs", "pub fn panel"),
                                          "o painel de descoberta só enumera o HID; a leitura e a escrita viram Job na barra, sem overlay de conexão/inicialização (nada conecta sozinho)")),
    (r"^主页$|^Home$", ("COVERED", ours("app.rs", "nav.eyebrow.keyboard"), None)),

    # ---------------- leftovers: explicit, read one by one ----------------
    (r"heart|Heart|laser|Laser|lightning|Lightning|ice crystals|star(chase)?|Firefly|Galaxy|"
     r"Frost|Lava|Meteor|Aurora|Rainbow|Matrix rain|ECG|Cyberpunk|Pixel fireworks|Space invaders|"
     r"Silicon|Fade|Failed to generate the light effect|failed to generate the light|"
     r"lighting effect|Start New Conversation|Sending Message|Error sending message|^To$",
     ("OUT_OF_SCOPE", None,
      "gerador/amostras de efeito por IA e chat do app oficial; IA fora do escopo")),
    (r"^(Agree|Submit|Please fill in all information|Copy|Go to|Previous page|Next page)$",
     ("OUT_OF_SCOPE", None,
      "fluxo de conta/community do app oficial (formulário, paginação, código de share)")),
    (r"^(Mode|Select Mode|Select Profile)$", ("COVERED", ours(
        "settings_page.rs", "perfil ativo"),
        "o perfil do dispositivo é escolhido no campo numérico 'perfil ativo' (1–8) em Ajustes")),
    (r"^Switch to Profile \d$", ("PARTIAL", ours(
        "settings_page.rs", "perfil ativo"),
        "o perfil é escolhido em Ajustes; o editor não emite a tecla de troca de perfil no keymap")),
    (r"^(Modified|已修改)$", ("COVERED", ours("keyboard.rs", "alterada"), None)),
    (r"^(Test Tool|测试工具)$", ("PARTIAL", ours("rawtest_page.rs", "rawtest.table.title"),
                                  "as páginas de teste são as nossas; 'test tool' do fornecedor é outra tela")),
    (r"Command JSON format error|JSON", ("MISSING", None,
     "execução de comando JSON do fornecedor; nosso app não expõe essa API")),
    (r"Microphone operation is not supported|麦克风", ("MISSING", None,
     "não há tecla de microfone no catálogo HID desta GUI")),
    (r"Please keep at least one mouse left button|鼠标左键功能", ("MISSING", None,
     "não há editor de botões de mouse (só campos de sensor)")),
    (r"Unable to get version|Failed to read device version|设备版本读取异常|获取不到版本", OOS_OTA),
    (r"^(Time synchronization successful|Time synchronization failed|同步时间成功|同步时间失败)$",
     ("COVERED", ours_symbol("screen_page.rs", "pub const SYNC_SECTION_NAME"),
      "a seção de envio tem nome próprio, 'Sincronização de hora · frame 0x28' "
      "(SYNC_SECTION_NAME), com o botão 'Sincronizar hora da tela…' que escreve os seis "
      "campos no mesmo frame do relógio; o resultado sai como Notice (landed/refused), "
      "o mesmo caminho de toda escrita")),
    (r"^Saving\.\.\.$|^正在保存$", ("COVERED", ours("screen_page.rs", "screen.send.sending_status"),
         "o envio vira o job 'enviando N página(s) de tela' com progresso e termina na "
         "linha 'Último envio' (simulado ou confirmado pelo ack)")),
    (r"^Knobs cannot be set.*$|旋钮不允许设置", ("PARTIAL", ours_symbol(
         "keygrid.rs", "pub enum KnobZone"),
         "o knob é uma zona clicável do layout (keygrid::KnobZone, três setores); não há "
         "tipos de esquema ('tocar ao pressionar') para a regra de recusa do fornecedor "
         "valer aqui")),
    (r"^(No frame data to save|Toggle Playback with Assigned Key|Time synchronization)$",
     ("PARTIAL", ours("screen_page.rs", "screen.last_send.title"),
      "o envio de tela relata simulado/confirmado na linha 'Último envio'; o 'tocar com a "
      "tecla atribuída' e um comando de sincronização genérico não existem — a hora tem "
      "seção própria (SYNC_SECTION_NAME) e não há tecla atribuída de reprodução")),
    (r"^(Change Key Setting|改键设置)$", ("COVERED", ours(
        "remap_page.rs", "Remapeamento de botões: os 16 botões do mouse"), None)),
    (r"Please Select a Key|Please select the key above|请选择按键|请先到上方键盘选择按键后设置",
     ("COVERED", ours("keyboard.rs", "keyboard.header.hint"), None)),
    (r"Please select the function or button to configure|请选择需要设置的功能或按键", ("PARTIAL", ours("mouse_page.rs", "mouse.read_button"), "o fluxo do mouse é campo a campo; sem seletor função/botão")),
    (r"After replacing a switch|更换键盘轴体之后",
     ("PARTIAL", ours("keyboard.rs", "keyboard.legend.switch_type"),
      "o tipo é escolhido na legenda a partir dos modelos que o registro declara; atribuir "
      "tipo por tecla não existe, porque o firmware não informa o tipo de cada uma")),
    (r"Adjust the time for triggering|^Release$|^抬起$|^调整触发时间$",
     ("COVERED", ours_symbol("dks_editor.rs", "pub struct DksDraft"),
      "os limiares make/break do DKS são editáveis em mm com validação de sobreposição "
      "e cobertura (dks_editor::DksDraft/dks_card), e o MT tem alvo e janela em "
      "advanced_form")),
    (r"Click to toggle continuous|Hold key for continuous|^Disabled$|"
     r"切换开关文本|按住按键则按键持续触发",
     ("PARTIAL", ours("keyboard.rs", "keyboard.advanced.intro"),
      "DKS e MT têm formulário (dks_editor/advanced_form); a alternância 'click to "
      "toggle continuous' e o texto de troca não têm campo próprio")),
    (r"Don't switch|Skip Tutorial|Need help|Open Settings|Go to Windows settings|"
     r"To ensure this feature|Reset All Layouts|Compatible apps|Adjust Priority|Don't remind",
     OOS_WIN),
    (r"Please enter the configuration description|name cannot exceed 20 characters|"
     r"^Configuration (Name|Description)$", ("PARTIAL", ours("localsettings_page.rs", "Exportar cópia"),
                                             "salvamos arquivo local; sem formulário nome/descrição com limite")),
    (r"^(Apply|启用)$", ("PARTIAL", ours("keyboard.rs", "keyboard.inventory.apply_backup"),
                         "aplicar existe para o keymap de um backup; não há 'apply' genérico")),
    (r"^(50|带|USER|User|QuantumMechanicalKit)$", ("MISSING", None,
     "rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa")),

    (r"(?i)Automated text input|Convert text into natural speech|Deep learning-based|"
     r"Generate high-quality images|Generate videos|Intelligent video editing|Mainly used for text|"
     r"Quickly removes image|Top domestic large model|natural speech|text creation|"
     r"content marketing|video editing|voice synthesis|writing tool|image editing|"
     r"总共生成|每帧|伴随短暂高亮|节奏有快有慢", OOS_AI),
    (r"^Left Click$|^Right Click$|鼠标左键$|鼠标右键$|鼠标滚轮|滚轮向上$|滚轮向下$|滚轮前进$|滚轮后退$|"
     r"鼠标前进$|鼠标后退$|^Wheel (Up|Down|Forward|Backward)$|^Left Click$|^Right Click$|"
     r"^Forward$|^Back$|^Left Button$|^Right Button$|^Both \(L\+R\)$", ("MISSING", None,
                                                                       "tecla de mouse no keymap; nosso catálogo de slot só tem HID/consumer (usage.rs)")),
    (r"^Cycle lighting modes$|^Custom$|^自定义$|^Color$", ("MISSING", None,
                                                          "editor de efeito personalizado/ciclo pelo teclado não existe; a aba Iluminação monta só o formulário padrão")),
    (r"（Recommended）|\(Recommended\)", OOS_OTA),
    (r"Successfully loaded to canvas|loaded to canvas|Please save after editing the canvas",
     ("PARTIAL", ours("screen_page.rs", "Imagem na tela"), "carregamos a imagem para preview, sem canvas de desenho")),
    (r"When enabled, all settings will be applied|applied immediately", ("PARTIAL", ours(
        "localsettings_page.rs", "Exportar cópia"),
        "as escritas na placa sempre passam pelo Confirmar (writeflow), sem o modo "
        "'aplicar imediatamente'; o rascunho do esquema nomeado tem autosave "
        "(SchemaStore::autosave), que não é o mesmo toggle")),
    (r"Compatible with multiple platforms|smooth cross-server", OOS_PROMO),

    # ---------------- switch catalog (last: everything else wins) ----------------
    (r"(?i)(switch|axis|magnetism|shaft|kit)$|^(CuiYu|Outemu|Hejin|Freya|Haimu|Hailan|Xuhua|Qinghua|"
     r"Thanos|Newcomer|Soldier King|Aquarius|Mercury|Night Blue|Light Green|Blue Jade|Crystal White|"
     r"Crystal Blue|Magneto.*|Jade MAX|WS Flux|RX120-MX|UFO Purple|POM Magnet King|TTC Magnet King.*|"
     r"Gute Silent|Heavenly King.*|Star Attraction|Shine|King of Elves|Ice Ultra R2|Magnetic Rice|"
     r"Magnetic Powder|Magnetic Pole|Silent magnetic|Bottom-out magnetic|Purple Flame|Orange Magnet|"
     r"Ice Mint|White Jade Magnet|Magnetic Jade.*|Ice Jade( Pro)?|Purple Star|White Star|Double Jade|"
     r"High-Tech Red|Extreme magnetic pro|Tianqing Pro|Crystal Jade Mag|OWlab Ti|Kailh Pink|"
     r"Kaihua D30D32|Seawood Silent|Xuhua Ice Shine|Epomaker Duskrise|Interstellar|Kingdom Axis|"
     r"Magnetic Switch V2|Moonlight|Outemu Silent Peach|Purple Nine Scepter|高特冰玉|天王轴电竞|"
     r"星际磁轴PRO|Epomaker赤霄磁轴|月光磁轴.*)$", SWITCH_MISSING),
])

# Any key no rule touched is MISSING with this reason, and counted as
# "not established by rule" in the report instead of being hidden.
DEFAULT_REASON = "nenhuma regra casou: rótulo do app oficial sem equivalente localizado nesta GUI"

# Chaves duplicadas do dicionário do fornecedor cujo TEXTO colide com o de outra
# tela: a decisão registrada vale para a CHAVE, não para o texto. Sem esta
# tabela, `rename` (galeria da community) herdaria o rename do esquema local,
# `lightSync_label_size` (LightSync) herdaria a geometria da tela e `Effect Loop`
# (tecla de ciclo) herdaria o rótulo do efeito. São as únicas chaves que colidem
# com regras desta onda; o texto delas é o mesmo das canônicas.
KEY_DECISIONS = {
    "rename": (
        "OUT_OF_SCOPE",
        None,
        "community/galeria do fornecedor: sem nuvem, decisão em about_page.rs",
    ),
    "lightSync_label_size": (
        "OUT_OF_SCOPE",
        None,
        "LightSync (灯光协同) sincroniza a luz entre dois dispositivos — exige um "
        "segundo teclado/mouse no mesmo PC (hardware de terceiro); decisão registrada: "
        "fora do escopo",
    ),
    "Effect Loop": (
        "OUT_OF_SCOPE",
        None,
        "tecla de ciclo/direção do fornecedor (brilho, cor, efeito, sentido), não um "
        "modo; o efeito é escolhido direto no combo de 26 ids de effects.rs",
    ),
}

# Decisões por chave que citam um símbolo nosso (KEY_DECISIONS não resolve
# âncora). O rótulo "AI Assistant" aparece duas vezes no dicionário: a tecla AI
# do firmware e o assistente de IA do app. A chave do assistente é `AI助手`;
# a chave em inglês literal está no bloco de nomes de tecla (junto de "Print
# Screen"/"WIN_D") e é o keycode.
KEY_DECISIONS_OURS = {
    "AI Assistant": (
        "COVERED",
        ("keycode_cat", "AI"),
        "tecla AI do firmware: o dicionário lista 'AI Assistant' no bloco de nomes "
        "de tecla (com 'Print Screen'/'WIN_D'), e a tabela KEYCODES publica o mesmo "
        "código 0x0A 0x18 como 'AI', com wire_note dizendo quando o corpo é "
        "SET_BUTTON e não slot de keymap",
    ),
}


# ---------------------------------------------------------------------------
# Auditoria item a item dos abertos FORA do fio (2026-12).
#
# Cada chave abaixo foi conferida no nosso código, não no rótulo do fornecedor:
#   COVERED      -> o controle existe e a agulha abaixo executa a MESMA ação;
#   OUT_OF_SCOPE -> decisão de produto já tomada (tema único, app nativo sem
#                   página, sem hook global por privilégio, sem publicação) ou
#                   impossibilidade técnica (posição absoluta num nó evdev
#                   relativo; campo que o fio não tem);
#   PARTIAL      -> só onde falta código, com o motivo específico do que falta.
# A tabela tem precedência sobre as regras de regex: ela corrige motivo vencido
# sem apagar a regra que o produziu.
# ---------------------------------------------------------------------------
AUDIT = {}


def _aud(key, status, ref, reason):
    if key in AUDIT:
        raise AssertionError("chave auditada duas vezes: %r" % key)
    AUDIT[key] = (status, ref, reason)


# -- menu, dispositivo e ações genéricas: o controle existe ------------------
_aud("操作", "COVERED", ours_symbol("app.rs", "pub(crate) fn more_menu"),
     "o menu 'Mais' da barra abre as ações do app (app::more_menu → sysmenu::SystemMenu); "
     "'操作' é o rótulo da seção de menu do fornecedor")
_aud("其他", "COVERED", ours_symbol("app.rs", "pub(crate) fn more_menu"),
     "mesmo menu 'Mais' da barra (app::more_menu); 'outros' não é tela nova")
_aud("添加", "COVERED", ours("screen_page.rs", "screen.frame_add_button"),
     "o 'Add' da tela de imagem é o botão '＋ quadro': acrescenta um quadro ao rascunho, "
     "e nada vai ao fio sem o Confirmar")
_aud("添加编辑", "COVERED", ours("screen_page.rs", "screen.frame_add_button"),
     "o 'Add/Edit' do fornecedor é o mesmo par: '＋ quadro' acrescenta e a lista de quadros "
     "abre o quadro para editar")
_aud("添加设备", "COVERED", ours("discovery.rs", "discovery.summary_count"),
     "o painel de descoberta lista os pares HID e cada linha tem 'Selecionar': selecionar "
     "é o 'add device', sem passo separado")
_aud("设备", "COVERED", ours("discovery.rs", "discovery.summary_count"),
     "o painel de descoberta é o cadastro de dispositivo do fornecedor (par, modelo e estado)")
_aud("APP版本", "COVERED", ours("about_page.rs", "about.row.app_version"),
     "a página Sobre mostra 'versão do app' (CARGO_PKG_VERSION) na faixa de título e na tabela; "
     "o fornecedor tem o mesmo rótulo, sem versão de driver à parte")
_aud("启用", "COVERED", ours("keyboard.rs", "common.confirm"),
     "gravar na placa é o diálogo único com 'Confirmar' (writeflow); é o 'aplicar' do fornecedor")
_aud("继续", "OUT_OF_SCOPE", None,
     "não há fluxo em etapas no app nativo: cada operação é um cartão com Confirmar, então "
     "'continuar' não tem objeto — decisão registrada, não lacuna")
_aud("点击开始", "COVERED", ours("mousetest_page.rs", "mousetest.listen_button"),
     "o teste começa no botão 'Escutar mouse/teclado'; não há um 'click to start' separado do fluxo")
_aud("执行命令JSON格式错误", "COVERED",
     ours_repo("crates/epomaker-daemon/src/rpc.rs", "-32700"),
     "o daemon responde -32700 (parse error do JSON-RPC) a comando JSON quebrado "
     "(rpc.rs, com teste negativo que prova a recusa); o texto é nosso, o comportamento é o mesmo")

# -- conexão 2.4G/BT: o cartão existe (era o motivo vencido mais repetido) ----
_aud("兼容24g设备", "COVERED", ours("wireless_page.rs", "wireless.card.title"),
     "o cartão 'Conexão (2.4G / Bluetooth)' nas Ajustes grava as funções 0x0E (canal 1-5, "
     "2.4G, wired, ciclo, pareamento 24G/BT) e lê o status cru do 0x8F")
_aud("设备初始化失败, 请查看USB接口是否连接稳定以及设备是否能正常使用后插拔设备重新选择设备配对重试",
     "COVERED", ours_symbol("discovery.rs", "pub const INIT_FAILURE_ACTION"),
     "a falha de inicialização virou uma linha acionável com a recuperação inteira: "
     "init_failure_line diz o motivo e INIT_FAILURE_ACTION pede reconectar cabo/receptor e "
     "escolher o par de novo na mesma lista, onde a releitura/ reparo começam")
_aud("设备初始化失败, 请查看USB接口是否连接稳定以及设备是否能正常使用后插拔设备重试",
     "OUT_OF_SCOPE", None,
     "instrução do renderer web ('recarregue/reconecte'): o app nativo não tem página para "
     "recarregar; o painel de descoberta relista o HID quando o dispositivo volta")

# -- perfil, Fn, teclas especiais -------------------------------------------
_aud("profile_exchange", "COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
     "o dicionário do fornecedor liga profile_exchange/profile_exchange2..4 a [08 00 04 0..3]; "
     "o editor grava exatamente esses bytes como AdvancedKey::Tgl ('TGL (troca de camada)') e "
     "o botão 'Troca de perfil no keymap' cobre Profile+/−/ciclo (keycode_picker::ProfileSwitch)")
_aud("profile_exchange2", "COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
     "profile_exchange2 = [08 00 04 01] = 'Switch to Profile 2': AdvancedKey::Tgl com camada 1")
_aud("profile_exchange3", "COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
     "profile_exchange3 = [08 00 04 02] = 'Switch to Profile 3': AdvancedKey::Tgl com camada 2")
_aud("profile_exchange4", "COVERED", ours("advanced_form.rs", "TGL (troca de camada)"),
     "profile_exchange4 = [08 00 04 03] = 'Switch to Profile 4': AdvancedKey::Tgl com camada 3")
_aud("Fn按键无法修改", "COVERED", ours("keyboard.rs", "keyboard.fn_not_remappable"),
     "a tecla Fn da placa é recusada no caminho de gravação com a regra do fornecedor "
     "(Fn按键无法修改) e a razão vai para a tela; não é lacuna")
_aud("需要保留至少一个带有Fn功能的按键", "COVERED", ours("keyboard.rs", "keyboard.fn_not_remappable"),
     "a Fn da placa não é remapeável, então o keymap nunca fica sem Fn — a validação é "
     "estrutural (recusa no slot) em vez de um aviso na saída")
_aud("Fn KeyMatrix change", "COVERED", ("keycode_cat", "Fn KeyMatrix change"),
     "keycode de firmware 0x0A 0x0B no catálogo de 191 entradas, escolhível no seletor")
_aud("Fn Key Swap", "COVERED", ("keycode_cat", "Fn Key Swap"),
     "keycode de firmware 0x0A 0x13 no catálogo, escolhível no seletor")
_aud("功能", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn functions_page"),
     "a sub-aba 'Funções' (keyboard::functions_page) aponta os códigos de mídia/brilho/camada/"
     "macro para o catálogo de Teclas, onde são escolhíveis e graváveis")
_aud("特殊按键", "COVERED", ours_symbol("keycode_picker.rs", "pub fn category_label"),
     "o seletor de teclas é por categoria (HID, sistema, consumer, mouse, firmware): "
     "'especiais' é a categoria do fornecedor, não uma tela à parte")
_aud("Print Screen", "COVERED", ("keycode_cat", "Print"),
     "keycode HID 0x00 0x00 0x46 0x00 com aliases 'Print Screen'/'PrtSc' no catálogo")
_aud("搜索", "COVERED", ours_symbol("keycode_picker.rs", "pub fn search"),
     "busca por nome, apelido chinês e categoria no seletor de teclas (keycode_picker::search)")

# -- status do fornecedor (Prompt/Warning são pesos de mensagem) -------------
_aud("提示", "COVERED", ours("magnetic_status.rs", 'vendor: "Prompt"'),
     "o catálogo de status do fornecedor traduz 'Prompt' como mensagem informativa "
     "(magnetic_status::Tone::Info), sem código de fio")
_aud("警告", "COVERED", ours("magnetic_status.rs", 'vendor: "Warning"'),
     "'Warning' é aviso com confirmação (magnetic_status::Tone::Warning), não erro")
_aud("关闭时最小化到托盘不退出程序", "OUT_OF_SCOPE",
     ours_symbol("sysmenu.rs", "pub const TRAY_ABSENT"),
     "o interruptor 'minimizar ao fechar' existe e o X esconde a janela (CloseAction::Minimize); "
     "a BANDEJA em si é ausência declarada: o eframe 0.31 não expõe StatusNotifier/AppIndicator "
     "e exigiria crate nova (sysmenu::TRAY_ABSENT) — decisão registrada, não lacuna de controle")
_aud("设备睡眠中请先唤醒设备", "COVERED",
     ours_symbol("discovery.rs", "pub fn asleep_prompt"),
     "a placa dormindo agora é DETECTADA com evidência (SleepEvidence: todas as páginas "
     "voltaram como eco, a placa já respondeu e o timer de sleep venceu) e o aviso de "
     "asleep_prompt pede tecla/movimento para acordar antes de ler de novo")
_aud("不支持麦克风操作", "OUT_OF_SCOPE", None,
     "nome de status do fornecedor para uma operação de microfone que o app não executa: "
     "a tecla Mic existe como keycode 0x06 0x80 e não há operação de app a recusar")

# -- iluminação: efeito, cor aleatória, pintura por tecla --------------------
_aud("随机颜色", "COVERED", ours("light_page.rs", "Shining"),
     "'Shining' é o nibble de flag 8 (RANDOM_COLOR_FLAG) no draft: liga a cor aleatória que "
     "o fornecedor chama de 'Random Color'")
_aud("静态灯效", "COVERED", ours_symbol("light_page.rs", "pub fn paint_selected"),
     "o editor pinta cor por tecla no rascunho sobre a grade (paint_selected) — é o "
     "'static light effect' do fornecedor, com flag fixa 7")
_aud("彩虹波浪：从左到右依次点亮的彩虹色波浪扫过全键，循环播放，过渡平滑", "COVERED",
     ours("light_page.rs", "Arco-íris"),
     "o efeito 'Arco-íris' está na grade de 20 com o nome do fornecedor e manda Onda + flag 8 "
     "(RANDOM_COLOR_FLAG); a descrição longa do fornecedor não é impressa")
_aud("低功耗模式", "COVERED", ours("light_page.rs", "Power save"),
     "a aba de luz tem o interruptor 'Power save' (leitura 0x85 no gen2, escrita 0x06 no yc500)")
_aud("低功耗模式提示文本", "COVERED", ours("light_page.rs", "power save ativo"),
     "o aviso medido está na tela e a edição de luz é travada enquanto o power save lê ligado "
     "(light_page::POWER_SAVE_EDIT_LOCK)")

# -- mouse: roda, mira, calibração, recuo ------------------------------------
_aud("滚轮模拟", "COVERED", ours("mouse_page.rs", "mouse.field.wheel_release"),
     "'滚轮模拟' é o tempo de emulação da roda: o campo grava SET_WHEEL_RELEASE_TIME 0x05 em ms "
     "(mouse_page::Field::WheelRelease, leitura 0x85)")
_aud("未选择枪械", "COVERED", ours("recoil_page.rs", "sem vínculo"),
     "a aba Recuo mostra os 16 slots de arma e 'sem vínculo' quando nenhum botão carrega a função 22")
_aud("开关（持续）", "COVERED", ours("recoil_page.rs", '"segurar"'),
     "'开关（持续）' é o método 6 do RECUO (função 22), não um keycode avançado: "
     "recoil_page tem sensível/segurar/alternar (4/6/7) e o rótulo 'segurar'")
_aud("鼠标行程校准_无线提示", "OUT_OF_SCOPE", None,
     "aviso de limitação do modo sem fio (os indicadores de calibração não funcionam sem fio); "
     "o nosso caminho é HID com fio, então não há modo sem fio para avisar")
_aud("鼠标行程校准_操作步骤", "COVERED", ours_symbol("mag_live.rs", "pub struct BottomWizard"),
     "o assistente 'pressione cada botão até o fundo e segure até o ponto acender' existe: "
     "mag_live::BottomWizard/WizardStep percorre esquerdo→direito, exige a espera mínima "
     "(WIZARD_MIN_HOLD_MS), aceita repetição e não deixa pular botão; a calibração 0x40/0x41 "
     "grava o que a leitura devolveu")
_aud("鼠标磁轴_行程测试说明", "COVERED", ours_symbol("mag_live.rs", "pub struct TravelLive"),
     "o editor por lado existe (press 1..=10, release 0..=9 com release <= press-1, RT 1..=5, "
     "háptico; 0x9F lê e 0x42..0x48 escreve) e o teste de percurso ao vivo também: "
     "mag_live::TravelLive mede press/release por lado sobre o evdev somente-leitura; a zona "
     "morta superior não existe neste fio (TOP_DEAD_ZONE_ABSENT)")
_aud("鼠标磁轴_行程与测试区块", "COVERED", ours_symbol("mag_live.rs", "pub struct TravelLive"),
     "os campos por lado existem e o bloco de teste ao vivo também: mag_live::TravelLive "
     "acompanha press/release por lado na janela do evdev e mostra a linha do deslocamento "
     "simulado; o top deadzone é ausência declarada (0x9F não carrega)")

# -- tela: canvas, quadro, imagem -------------------------------------------
_aud("页", "COVERED", ours("screen_page.rs", "screen.preview.frame_caption"),
     "a prévia mostra 'quadro N de M' e o cabeçalho calcula a página LE16; '页' é esse contador")
_aud("选择照片", "COVERED", ours("screen_page.rs", "screen.image.choose_button"),
     "a foto entra por 'Escolher arquivo…' na tela e por 'Importar para a prancheta'")
_aud("文件名称", "COVERED", ours_symbol("screen_artlib.rs", "pub fn validate_name"),
     "a obra da prancheta tem nome de arquivo validado (validate_name, até 48 caracteres), "
     "com renomear e apagar")
_aud("弹窗_屏幕设置提示文本", "COVERED", ours_symbol("screen_page.rs", "pub fn wheel"),
     "a prancheta desenha, apaga e desfaz por gesto (undo_screen/redo_screen) e agora tem "
     "zoom por roda (ImagePlacement::wheel) e pan com Espaço (ImagePlacement::drag), com a "
     "dica 'roda = zoom · Espaço + arrastar = mover' na própria tela")
_aud("弹窗_屏幕设置画板提示文本", "COVERED", ours_symbol("screen_page.rs", "pub fn wheel"),
     "mesmo gesto medido: roda = zoom (±10% por entalhe, proporção mantida) e Espaço + arrastar "
     "= mover (ImagePlacement::drag, preso ao painel), além do desfazer/refazer por gesto")

# -- editor de teclas: edição com desfazer/refazer (motivo vencido) ----------
_aud("编辑", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn undo_edit"),
     "editar é escolher outro valor no slot e a edição tem desfazer/refazer do rascunho "
     "(keyboard::undo_edit/redo_edit, com teste que restaura a escolha e a camada descartada)")
_aud("edit", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn undo_edit"),
     "mesma dupla de edição do slot, com undo_edit/redo_edit no keymap")
_aud("修改", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn undo_edit"),
     "'Modify' é o mesmo caminho de edição do slot, com desfazer/refazer")
_aud("撤回", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn undo_edit"),
     "desfazer do keymap por tecla (undo_edit); a tela tem a sua pilha própria (undo_screen) "
     "e a macro tem a dela (undo_macro_step)")
_aud("恢复", "COVERED", ours_symbol("keyboard.rs", "pub(crate) fn redo_edit"),
     "refazer do keymap por tecla (redo_edit), simétrico ao undo_edit")
_aud("快捷改键", "COVERED", ours("keyboard.rs", "keyboard.slot.title_group"),
     "o rebind é por slot na grade: clicar a tecla e escolher grava no rascunho, e a seleção "
     "múltipla aplica a escolha ao grupo (barra 'N teclas selecionadas')")
_aud("已选择按键", "COVERED", ours("keyboard.rs", "keyboard.slot.title_group"),
     "a barra do slot mostra 'Tecla N' e, com grupo, 'N teclas selecionadas · cursor na tecla X'")
_aud("键盘按键", "COVERED", ours_symbol("remap_page.rs", "pub fn function_for_keycode"),
     "o seletor da GUI existe: function_for_keycode/keycode_buttons viram as 191 entradas do "
     "catálogo em função de botão (Key/Shortcut/Media/Mouse/Raw) e o encode devolve os mesmos "
     "quatro bytes; a grade é pintada na aba Função do remapeamento")
_aud("更换键盘轴体之后", "COVERED", ours_symbol("keyboard.rs", "fn assign_switch"),
     "o tipo vem do registro do modelo e pinta a grade (switch_type::catalog_for_pair/classify) "
     "e o tipo POR TECLA é atribuído depois da troca (assign_switch/per_key_switch), com a faixa "
     "de cor do tipo no cap (keygrid::switch_strip)")
_aud("请先选择鼠标按键后设置", "COVERED", ours_symbol("remap_page.rs", "pub selected: usize"),
     "o painel começa pelo botão SELECIONADO (remap_page::selected, faixa de botões 0..=N) e a "
     "função escolhida aplica-se a ele — selecionar antes de definir é o próprio fluxo")
_aud("紫焰", "COVERED", ("switch_cat", "switchType68"),
     "o catálogo de switch tem switchType68 (紫焰磁轴) e o dicionário do fornecedor liga "
     "'Purple Flame' a ele; exibimos o nome ZH porque o catálogo não publica EN para esta entrada")
_aud("旋钮不允许设置 “按下播放” 类型的方案", "COVERED",
     ours_symbol("keyscheme.rs", "pub fn assign_rule"),
     "a biblioteca de esquemas existe (keyscheme::KeySchemeStore + assign_rule): SchemeTarget::Knob "
     "não tem slot de keymap e assign_rule recusa PlaybackMode::PRESS/touch_repeat antes de montar "
     "o slot, que é exatamente a regra do fornecedor")
_aud("鼠标滚轮向上滚轮向下禁止设置按下播放方式的方案", "COVERED",
     ours_symbol("keyscheme.rs", "pub fn assign_rule"),
     "a mesma assign_rule vale para SchemeTarget::WheelUp/WheelDown: o modo touch_repeat é recusado "
     "antes de montar o slot 0x09, nas duas direções da roda")
_aud("弹窗_行程校准提示文本", "COVERED",
     ours_repo("crates/epomaker-cli/src/extras_cmd.rs", "cli.extras.set_magnetism_cal_0x1c"),
     "a calibração de curso existe de verdade (0x1C mínimo / 0x1E máximo, extras_cmd) e o "
     "ajuste por tecla está na aba magnética; o popup de recomendação do fornecedor não é impresso")

# -- fora de escopo: decisão de produto, web-only ou impossível --------------
_aud("外观", "OUT_OF_SCOPE", None,
     "decisão de produto: um tema claro único, o do app oficial (theme.rs); não há seletor de "
     "aparência e o app não promete tema escuro")
_aud("外观设置", "OUT_OF_SCOPE", None,
     "mesma decisão: tema claro único do app oficial, sem tela de aparência")
_aud("文件描述", "OUT_OF_SCOPE", None,
     "metadado de PUBLICAÇÃO da galeria/community do fornecedor; não publicamos (decisão "
     "registrada: sem nuvem/community), o nome local do arquivo existe")
_aud("坐标", "OUT_OF_SCOPE", None,
     "impossível por natureza: o nó evdev da placa é RELATIVO (REL_X/REL_Y são deslocamentos "
     "desde o último evento), então não existe posição absoluta do cursor; mostramos Δx/Δy, "
     "distância e eventos de eixo")
_aud("实时坐标", "OUT_OF_SCOPE", None,
     "mesma razão técnica: coordenada absoluta não existe num nó evdev relativo; o painel "
     "mostra o deslocamento por evento, que é o que o kernel entrega")
_aud("循环播放", "OUT_OF_SCOPE", None,
     "o cabeçalho de imagem medido tem 7 campos (cmd, quadro, total, atraso, página LE16, len, "
     "ck) e nenhum byte de modo/laço (screen::header_has_mode_byte() == false): 'loop' é "
     "reprodução do app, não campo do fio — a tela declara a ausência")
_aud("循环时间", "OUT_OF_SCOPE", None,
     "não há byte de laço no cabeçalho medido; a tela mostra a duração de um ciclo derivada do "
     "atraso dos quadros, que é o que o fio carrega")
_aud("播放方式", "OUT_OF_SCOPE", None,
     "modo de reprodução não existe no fio (7 campos medidos, sem byte de modo); é reprodução "
     "do app e a tela declara a ausência em vez de inventar byte")
_aud("屏幕播放方式", "OUT_OF_SCOPE", None,
     "idem: o cabeçalho da imagem não tem byte de modo de reprodução; declarado na tela")
_aud("切换播放", "OUT_OF_SCOPE", None,
     "idem: 'switch playback' é reprodução do app, sem campo no cabeçalho de imagem")
_aud("点击切换", "OUT_OF_SCOPE", None,
     "idem: trocar de imagem por clique é comportamento do app; o fio leva só quadro/total/atraso")
_aud("请先粘贴 Canvas 灯效 JavaScript 代码", "OUT_OF_SCOPE", None,
     "sandbox de JavaScript de efeito gerado por IA; não executamos código do fornecedor nem "
     "temos o gerador (AI fora de escopo)")
_aud("请返回灯光编辑页进行编辑", "OUT_OF_SCOPE", None,
     "aviso de navegação entre páginas do app web; o app nativo não tem páginas — o editor de "
     "luz é uma sub-aba da mesma tela")
_aud("请在灯光编辑页编辑后保存", "OUT_OF_SCOPE", None,
     "mesmo aviso de navegação web; aqui a obra é salva pela própria sub-aba (artlib)")
_aud("生成虚拟人物视频用户输入文本后虚拟人物可流畅地朗读内容适用于广告产品展示等",
     "OUT_OF_SCOPE", None,
     "gerador de vídeo de personagem virtual por IA (nuvem): fora de escopo, registrado")


def _resolve(status, our_ref, reason):
    """Resolve a rule's `ours` reference to file:line.

    Returns (status, cite, reason, lost). `lost` marks a rule that matched but
    whose literal/symbol is gone from our source: the item becomes MISSING, never
    a dead line. `our_ref` may be None (OUT_OF_SCOPE/MISSING without anchor).
    """
    if our_ref is None:
        return status, None, reason, False
    if our_ref[0] == "sym":
        cite, note = symbol_line(our_ref[1], our_ref[2])
    elif our_ref[0] == "repo":
        cite, note = repo_line(our_ref[1], our_ref[2])
    elif our_ref[0] == "switch":
        cite, note = ours_line("switch_catalog.rs", 'name_en: "%s"' % our_ref[1])
    elif our_ref[0] == "switch_cat":
        cite, note = ours_line("switch_catalog.rs", '"%s"' % our_ref[1])
    elif our_ref[0] == "usage_cat":
        cite, note = ours_line("usage.rs", '"%s", 0x' % our_ref[1])
    elif our_ref[0] == "keycode_cat":
        cite, note = codec_line("keycodes.rs", 'name: "%s"' % our_ref[1])
    elif our_ref[0] == "codec":
        cite, note = codec_line(our_ref[1], our_ref[2])
    elif our_ref[0] == "codec_enum":
        cite, note = enum_variant_line(our_ref[1], our_ref[2])
    else:
        cite, note = ours_line(our_ref[1], our_ref[2])
    if cite is None:
        return "MISSING", None, note, True
    if note:
        reason = "%s; %s" % (reason, note) if reason else note
    return status, cite, reason, False


def classify(key, english, source):
    """(status, ours, reason, matched, lost).

    `lost` marca a regra que casou a chave mas cujo literal desapareceu do nosso
    fonte: o item fica MISSING (nunca uma linha morta) e a chave vai para a lista
    de sondas mortas do relatório.
    """
    unpublished = _unpublished_switch(key, source)
    if key in AUDIT:
        # A auditoria é veredito humano conferido no nosso código: tem
        # precedência sobre a heurística do dicionário de switch.
        status, our_ref, reason = AUDIT[key]
        status, cite, reason, lost = _resolve(status, our_ref, reason)
        return status, cite, reason, True, lost
    if unpublished is not None:
        status, reason = unpublished
        return status, None, reason, True, False
    haystack = key + "\n" + english
    if key in KEY_DECISIONS_OURS:
        status, our_ref, reason = KEY_DECISIONS_OURS[key]
        status, cite, reason, lost = _resolve(status, our_ref, reason)
        return status, cite, reason, True, lost
    if key in KEY_DECISIONS:
        status, _our_ref, reason = KEY_DECISIONS[key]
        return status, None, reason, True, False
    for pattern, rule in RULES:
        if re.search(pattern, haystack, re.M):
            status, our_ref, reason = rule
            status, cite, reason, lost = _resolve(status, our_ref, reason)
            return status, cite, reason, True, lost
    return "MISSING", None, DEFAULT_REASON, False, False


# --------------------------------------------------------------------------
def slugify(text):
    text = text.lower()
    text = re.sub(r"[^a-z0-9]+", "_", text)
    return text.strip("_")


def main():
    manifest = json.load(open(MANIFEST, encoding="utf-8"))
    languages = manifest["i18n"]["languages"]

    tables = {}
    entries = 0
    for lang, info in sorted(languages.items()):
        path = os.path.join(DIST, info["file"])
        tables[lang] = load_locale(path)
        entries += len(tables[lang])
        if len(tables[lang]) != info["keys"]:
            print("AVISO: %s (%s) tem %d chaves, manifesto diz %d"
                  % (lang, info["file"], len(tables[lang]), info["keys"]), file=sys.stderr)

    canonical = list(tables["cn"].keys())
    union = []
    seen = set()
    for lang in sorted(tables):
        for key in tables[lang]:
            if key not in seen:
                seen.add(key)
                union.append(key)
    for key in canonical:  # canonical order first, then extras from other files
        if key not in seen:
            raise AssertionError(key)

    if len(union) != EXPECTED_KEYS:
        print("ATENÇÃO: o conjunto tem %d chaves, não %d. Diferença: %d chave(s) "
              "existem em outro locale e não no cn, ou o cn mudou."
              % (len(union), EXPECTED_KEYS, len(union) - EXPECTED_KEYS), file=sys.stderr)
    if entries != EXPECTED_ENTRIES:
        print("ATENÇÃO: %d entradas traduzidas no total, esperado %d."
              % (entries, EXPECTED_ENTRIES), file=sys.stderr)

    cn_file = "re/vendor/app_v4/resources/app/dist/js/" + languages["cn"]["file"]
    en = tables["en"]
    zh = tables["cn"]

    rows = []
    unmatched = []
    dead_probes = []
    used_ids = {}
    for key in union:
        english = en.get(key, ("", 0))[0]
        chinese = zh.get(key, ("", 0))[0]
        name = english.strip() or chinese.strip() or key
        source = ""
        if key in zh:
            source = "%s:%d" % (cn_file, zh[key][1])
        else:
            for lang in sorted(tables):
                if key in tables[lang]:
                    source = "re/vendor/app_v4/resources/app/dist/js/%s:%d" % (
                        languages[lang]["file"], tables[lang][key][1])
                    break
        if not source:
            raise SystemExit("chave sem arquivo de origem: %r" % key)
        status, our, reason, matched, lost = classify(key, english, source)

        base = slugify(english) or slugify(key) or ("k" + hashlib.sha1(key.encode()).hexdigest()[:8])
        item_id = "string." + base
        if item_id in used_ids and used_ids[item_id] != key:
            item_id = "string.%s-%s" % (base, hashlib.sha1(key.encode()).hexdigest()[:6])
            if item_id in used_ids:
                raise SystemExit("id repetido: " + item_id)
        used_ids[item_id] = key

        row = {
            "id": item_id,
            "layer": "ui-string",
            "name": name,
            "source": source,
            "ours": our,
            "status": status,
            "reason": reason,
        }
        rows.append(row)
        if not matched:
            unmatched.append(key)
        if lost:
            dead_probes.append((key, reason))

    rows.sort(key=lambda r: r["id"])
    if len({r["id"] for r in rows}) != len(rows):
        raise SystemExit("id duplicado no resultado")

    payload = "".join(json.dumps(r, ensure_ascii=False, sort_keys=False) + "\n" for r in rows)
    with open(OUT, "w", encoding="utf-8") as handle:
        handle.write(payload)

    # ---------------------------------------------------------------- report
    by_status = {}
    for row in rows:
        by_status[row["status"]] = by_status.get(row["status"], 0) + 1

    print("chaves canônicas: %d (esperado %d) · entradas traduzidas: %d (esperado %d)"
          % (len(union), EXPECTED_KEYS, entries, EXPECTED_ENTRIES))
    print("\npor status:")
    for status in ("COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"):
        print("  %-12s %5d" % (status, by_status.get(status, 0)))

    print("\npor arquivo de locale (chaves lidas / que o manifesto declara):")
    for lang, info in sorted(languages.items()):
        print("  %-3s %-14s %5d / %d" % (lang, info["file"], len(tables[lang]), info["keys"]))

    print("\nsem regra (heurística não apurou): %d" % len(unmatched))
    for key in unmatched[:20]:
        print("   - %s" % key)

    print("regra casou mas o literal sumiu do nosso fonte (ficou MISSING): %d"
          % len(dead_probes))
    for key, why in dead_probes[:20]:
        print("   - %s: %s" % (key, why))

    print("\nprimeiras 5 linhas:")
    for line in payload.splitlines()[:5]:
        print("  " + line)

    print("\nsha256: " + hashlib.sha256(payload.encode("utf-8")).hexdigest())
    print("linhas: %d" % len(rows))


if __name__ == "__main__":
    main()
