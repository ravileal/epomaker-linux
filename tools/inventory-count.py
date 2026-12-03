#!/usr/bin/env python3
"""Conferência do inventário consolidado (docs/INVENTORY.md).

Lê os quatro manifestos de re/analysis/inventory (ui, services, models, formats)
e a tabela principal de docs/PROTOCOL-MAP.md, recalcula cada contagem a partir
das listas e imprime a tabela consolidada.

Falha (código 1) quando:
  * falta um manifesto, o PROTOCOL-MAP ou o próprio docs/INVENTORY.md;
  * um campo de contagem do manifesto diverge do tamanho da lista que ele
    deveria resumir (rotas, listas de menus, serviços, campos, entradas...);
  * a soma por status do PROTOCOL-MAP não fecha com as linhas da tabela;
  * o cabeçalho do PROTOCOL-MAP declara um total diferente das linhas;
  * o parágrafo de cobertura do corpus não fecha (pares, sem linha, recortes);
  * docs/INVENTORY.md cita um número diferente do calculado — tanto na tabela
    de contagens entre os marcadores BEGIN/END quanto em qualquer frase com a
    unidade de medida reconhecida (19 rotas, 265 comandos, 57 pares sem linha).

Uso: python3 tools/inventory-count.py
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INV = ROOT / "re" / "analysis" / "inventory"
DOC = ROOT / "docs" / "INVENTORY.md"
PROTOCOL_DOC = ROOT / "docs" / "PROTOCOL-MAP.md"
RAW_COMMANDS = ROOT / "re" / "analysis" / "protocol-map" / "raw-commands.json"
GUI_SRC = ROOT / "crates" / "epomaker-gui" / "src"
DAEMON_SERVICE = ROOT / "crates" / "epomaker-daemon" / "src" / "service.rs"
CRATES = ROOT / "crates"

BEGIN = "<!-- BEGIN contagens -->"
END = "<!-- END contagens -->"


class Failure(Exception):
    pass


def load_json(name: str):
    path = INV / name
    if not path.exists():
        raise Failure(f"manifesto ausente: {path.relative_to(ROOT)}")
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise Failure(f"{path.relative_to(ROOT)} não é JSON válido: {exc}")


def need(condition: bool, message: str, errors: list) -> None:
    if not condition:
        errors.append(message)


def list_or_fail(obj, key, where):
    value = obj.get(key) if isinstance(obj, dict) else None
    if not isinstance(value, list):
        raise Failure(f"{where}: campo {key!r} ausente ou não é lista")
    return value


def count_field(manifest, key, size, where, errors):
    declared = manifest.get(key)
    if not isinstance(declared, int):
        errors.append(f"{where}: contagem {key!r} ausente")
        return size
    need(declared == size, f"{where}: {key}={declared} diverge da lista ({size})", errors)
    return declared


# ---------------------------------------------------------------- UI
def read_ui(errors):
    ui = load_json("ui.json")
    routes = list_or_fail(ui, "route_list", "ui.json")

    comp = ui.get("components") or {}
    jsx = list_or_fail(comp, "list", "ui.json/components")
    jsx_n = count_field(comp, "jsx_functions", len(jsx), "ui.json/components", errors)
    need(comp.get("list_count") == len(jsx),
         f"ui.json/components: list_count={comp.get('list_count')} diverge de list ({len(jsx)})", errors)
    need(comp.get("total") == jsx_n + int(comp.get("class_components") or 0),
         "ui.json/components: total != jsx_functions + class_components", errors)
    by_file = list_or_fail(comp, "by_file", "ui.json/components")
    chunks_n = len(by_file)
    need(sum(f["count"] for f in by_file) == jsx_n,
         f"ui.json/components: soma de by_file ({sum(f['count'] for f in by_file)}) != jsx_functions ({jsx_n})",
         errors)

    i18n = ui.get("i18n") or {}
    langs = i18n.get("languages") or {}
    keys_n = ui.get("i18n_keys")
    entries = sum(v["keys"] for v in langs.values())
    need(isinstance(keys_n, int), "ui.json: i18n_keys ausente", errors)
    need(max((v["keys"] for v in langs.values()), default=0) == keys_n,
         "ui.json: i18n_keys diverge do maior arquivo de idioma", errors)
    need(entries == i18n.get("total_entries"),
         f"ui.json: soma de keys por idioma ({entries}) != total_entries ({i18n.get('total_entries')})",
         errors)

    menus = list_or_fail(ui, "menu_list", "ui.json")
    interactions = list_or_fail(ui, "interaction_list", "ui.json")
    validations = list_or_fail(ui, "validation_list", "ui.json")

    metrics = {
        "ui.routes": count_field(ui, "routes", len(routes), "ui.json", errors),
        "ui.components": comp.get("total"),
        "ui.jsx": jsx_n,
        "ui.chunks": chunks_n,
        "ui.i18n_keys": keys_n,
        "ui.i18n_entries": entries,
        "ui.languages": len(langs),
        "ui.menus": count_field(ui, "menus", len(menus), "ui.json", errors),
        "ui.interactions": count_field(ui, "interactions", len(interactions), "ui.json", errors),
        "ui.validations": count_field(ui, "validations", len(validations), "ui.json", errors),
    }
    return metrics


# ---------------------------------------------------------------- serviços
def read_services(errors):
    svc = load_json("services.json")
    lists = svc.get("lists") or {}
    executables = list_or_fail(lists, "executables", "services.json/lists")
    services = list_or_fail(lists, "services", "services.json/lists")
    ports = list_or_fail(lists, "ports", "services.json/lists")
    urls = list_or_fail(lists, "external_urls", "services.json/lists")
    http = list_or_fail(lists, "http_endpoints", "services.json/lists")

    methods_n = 0
    for entry in services:
        methods = entry.get("methods")
        if not isinstance(methods, list) or not methods:
            errors.append(f"services.json: serviço {entry.get('name')!r} sem lista de métodos")
            continue
        methods_n += len(methods)

    metrics = {
        "svc.executables": count_field(svc, "executables", len(executables), "services.json", errors),
        "svc.services": count_field(svc, "services", len(services), "services.json", errors),
        "svc.methods": count_field(svc, "methods", methods_n, "services.json", errors),
        "svc.http": count_field(svc, "http_endpoints", len(http), "services.json", errors),
        "svc.ports": count_field(svc, "ports", len(ports), "services.json", errors),
        "svc.urls": count_field(svc, "external_urls", len(urls), "services.json", errors),
    }
    return metrics


# ---------------------------------------------------------------- modelos
def read_models(errors):
    mdl = load_json("models.json")
    manifest = mdl.get("manifest") or {}
    vendor = list_or_fail(mdl, "vendor_models", "models.json")
    ours = list_or_fail(mdl, "our_models", "models.json")
    fields = list_or_fail(mdl, "fields", "models.json")
    fields_vendor = list_or_fail(mdl, "fields_vendor", "models.json")
    fields_ours = list_or_fail(mdl, "fields_ours", "models.json")

    # Regra do manifesto: magnético = magnetism && !no_magnetic_switch.
    # RT declarado = magnético com objeto rapid_trigger (faixa de atuação).
    magnetic = sum(1 for m in vendor if m.get("magnetism") and not m.get("no_magnetic_switch"))
    rt = sum(1 for m in vendor
             if m.get("magnetism") and not m.get("no_magnetic_switch")
             and isinstance(m.get("rapid_trigger"), dict))

    need([f["id"] for f in fields if (f.get("vendor") or {}).get("present")] == fields_vendor,
         "models.json: fields_vendor diverge dos campos marcados vendor.present", errors)
    need([f["id"] for f in fields if (f.get("ours") or {}).get("present")] == fields_ours,
         "models.json: fields_ours diverge dos campos marcados ours.present", errors)
    ids = [f["id"] for f in fields]
    need(len(ids) == len(set(ids)), "models.json: campo semântico repetido em fields", errors)
    only_vendor = mdl.get("only_vendor") or []
    only_ours = mdl.get("only_ours") or []
    need(set(only_vendor) <= set(fields_vendor) and set(only_vendor).isdisjoint(fields_ours),
         "models.json: only_vendor não é subconjunto exclusivo de fields_vendor", errors)
    need(set(only_ours) <= set(fields_ours) and set(only_ours).isdisjoint(fields_vendor),
         "models.json: only_ours não é subconjunto exclusivo de fields_ours", errors)
    need(set(fields_vendor) <= set(ids) and set(fields_ours) <= set(ids),
         "models.json: fields não contém todos os campos das duas listas", errors)

    counts = mdl.get("counts") or {}
    declared_magnetic = manifest.get("magnetic_models")
    declared_rt = manifest.get("rapid_trigger_models")
    need(declared_magnetic == magnetic,
         f"models.json: magnetic_models={declared_magnetic} diverge da regra ({magnetic})", errors)
    need(declared_rt == rt,
         f"models.json: rapid_trigger_models={declared_rt} diverge da regra ({rt})", errors)
    need(counts.get("pseudo_models") == len(mdl.get("pseudo_models") or []),
         "models.json: counts.pseudo_models diverge da lista", errors)

    match = mdl.get("match") or {}
    matched = match.get("rows")
    if isinstance(matched, list):
        matched = len(matched)
    need(matched == match.get("by_product_num"),
         "models.json: match.rows diverge de by_product_num", errors)
    unmatched = len(match.get("unmatched") or [])

    # `our_models` são as 59 linhas curadas; `registry_total` é o registro inteiro,
    # que desde a onda A soma o catálogo do fornecedor (1283) mais as curadas.
    registry_total = manifest.get("registry_total")
    need(isinstance(registry_total, int),
         "models.json: manifest.registry_total ausente", errors)
    if isinstance(registry_total, int):
        need(registry_total == len(vendor) + len(ours),
             f"models.json: registry_total={registry_total} != vendor ({len(vendor)}) + curados ({len(ours)})",
             errors)

    metrics = {
        "mdl.vendor": count_field(manifest, "vendor_models", len(vendor), "models.json/manifest", errors),
        "mdl.ours": registry_total,
        "mdl.fields_vendor": count_field(manifest, "fields_vendor", len(fields_vendor), "models.json/manifest", errors),
        "mdl.fields_ours": count_field(manifest, "fields_ours", len(fields_ours), "models.json/manifest", errors),
        "mdl.magnetic": declared_magnetic,
        "mdl.rt": declared_rt,
        "mdl.matched": matched,
        "mdl.unmatched": unmatched,
    }
    return metrics, counts.get("our_families") or {}


# ---------------------------------------------------------------- formatos
def read_formats(errors):
    fmt = load_json("formats.json")
    types = list_or_fail(fmt, "file_type_entries", "formats.json")
    persistence = list_or_fail(fmt, "persistence_entries", "formats.json")
    import_export = list_or_fail(fmt, "import_export_entries", "formats.json")
    defaults = list_or_fail(fmt, "default_entries", "formats.json")
    validations = list_or_fail(fmt, "validation_entries", "formats.json")

    exts = [e["ext"] for e in types]
    need(len(exts) == len(set(exts)), "formats.json: extensões duplicadas", errors)

    metrics = {
        "fmt.file_types": count_field(fmt, "file_types", len(types), "formats.json", errors),
        "fmt.persistence": count_field(fmt, "persistence", len(persistence), "formats.json", errors),
        "fmt.import_export": count_field(fmt, "import_export", len(import_export), "formats.json", errors),
        "fmt.defaults": count_field(fmt, "defaults", len(defaults), "formats.json", errors),
        "fmt.validations": count_field(fmt, "validations", len(validations), "formats.json", errors),
    }
    return metrics


# ---------------------------------------------------------------- protocolo
STATUSES = [
    "PROVADO EM HARDWARE",
    "IMPLEMENTADO NÃO TESTADO",
    "NÃO IMPLEMENTADO",
    "RECUSADO COM MOTIVO",
    "NÃO EXISTE NESTE MODELO",
    "SEMÂNTICA NÃO DETERMINADA",
]


def read_protocol(errors):
    if not PROTOCOL_DOC.exists():
        raise Failure("docs/PROTOCOL-MAP.md ausente")
    text = PROTOCOL_DOC.read_text(encoding="utf-8")
    if "<!-- BEGIN main-table -->" not in text or "<!-- END main-table -->" not in text:
        raise Failure("PROTOCOL-MAP: marcadores da tabela principal ausentes")
    block = text.split("<!-- BEGIN main-table -->", 1)[1].split("<!-- END main-table -->", 1)[0]

    rows = []
    seen = set()
    for line in block.splitlines():
        if not line.startswith("| "):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) != 7 or cells[0] == "família":
            continue
        family, name, opcode, _direction, _effect, status, evidence = cells
        match = re.search(r"0x([0-9a-fA-F]+)", opcode)
        if status not in STATUSES:
            errors.append(f"PROTOCOL-MAP: status fora do enum {status!r}")
        if not evidence:
            errors.append(f"PROTOCOL-MAP: linha {family}/{name} sem evidência")
        key = (family, name, opcode)
        if key in seen:
            errors.append(f"PROTOCOL-MAP: linha duplicada {family}/{name}/{opcode}")
        seen.add(key)
        rows.append((status, match.group(1).lower() if match else opcode))

    by_status = {s: sum(1 for r in rows if r[0] == s) for s in STATUSES}

    declared_total = re.search(r"\*\*(\d+) linhas\*\* de comando", text)
    if not declared_total:
        errors.append("PROTOCOL-MAP: cabeçalho sem '**N linhas** de comando'")
    else:
        need(int(declared_total.group(1)) == len(rows),
             f"PROTOCOL-MAP: cabeçalho declara {declared_total.group(1)}, tabela tem {len(rows)}", errors)

    for status in STATUSES:
        found = re.findall(rf"\*\*{re.escape(status)}\*\* (\d+)", text)
        if not found:
            errors.append(f"PROTOCOL-MAP: resumo sem a contagem de {status}")
        for value in found:
            need(int(value) == by_status[status],
                 f"PROTOCOL-MAP: resumo diz {value} {status}, tabela tem {by_status[status]}", errors)

    flat = re.sub(r"\s+", " ", text)
    corpus = re.search(r"Dos (\d+) pares do bundle, (\d+) não têm linha", flat)
    if not corpus:
        raise Failure("PROTOCOL-MAP: parágrafo de cobertura do corpus ausente/alterado")
    pairs, missing = int(corpus.group(1)), int(corpus.group(2))
    parts = [
        r"(\d+) são do chunk `fde61d29\.js`",
        r"(\d+) do boot Nordic \(`576b698c\.js`\)",
        r"(\d+) do boot OLED \(`020f657e\.js`",
        r"(\d+) do `9fc7ce46\.js`",
        r"(\d+) do `210f50c8\.js`",
    ]
    breakdown = []
    for pattern in parts:
        found = re.search(pattern, flat)
        if not found:
            raise Failure(f"PROTOCOL-MAP: recorte de cobertura ausente: {pattern}")
        breakdown.append(int(found.group(1)))
    need(sum(breakdown) == missing,
         f"PROTOCOL-MAP: recortes somam {sum(breakdown)}, texto diz {missing} sem linha", errors)
    need(missing <= pairs, "PROTOCOL-MAP: sem linha maior que o total de pares", errors)

    if RAW_COMMANDS.exists():
        raw = json.loads(RAW_COMMANDS.read_text(encoding="utf-8"))
        commands = raw.get("commands") or []
        counts = raw.get("_counts") or {}
        need(counts.get("pairs") == len(commands),
             f"raw-commands: _counts.pairs={counts.get('pairs')} != lista ({len(commands)})", errors)
        need(counts.get("names") == len({c["name"] for c in commands}),
             "raw-commands: _counts.names diverge dos nomes distintos", errors)
        need(counts.get("opcodes") == len({c["opcode"] for c in commands}),
             "raw-commands: _counts.opcodes diverge dos opcodes distintos", errors)
        need(pairs == len(commands),
             f"PROTOCOL-MAP: {pairs} pares != raw-commands ({len(commands)})", errors)

    metrics = {
        "proto.commands": len(rows),
        "proto.proved": by_status["PROVADO EM HARDWARE"],
        "proto.testing": by_status["IMPLEMENTADO NÃO TESTADO"],
        "proto.unimplemented": by_status["NÃO IMPLEMENTADO"],
        "proto.refused": by_status["RECUSADO COM MOTIVO"],
        "proto.nonexistent": by_status["NÃO EXISTE NESTE MODELO"],
        "proto.unknown": by_status["SEMÂNTICA NÃO DETERMINADA"],
        "proto.bundle_pairs": pairs,
        "proto.missing": missing,
        "proto.with_frame": by_status["PROVADO EM HARDWARE"] + by_status["IMPLEMENTADO NÃO TESTADO"],
    }
    return metrics


# ---------------------------------------------------------------- nosso código
def read_ours(families):
    if not CRATES.exists():
        raise Failure("diretório crates/ ausente")
    crates = [d for d in CRATES.iterdir() if d.is_dir() and (d / "Cargo.toml").exists()]
    codecs = [d for d in crates if d.name.endswith("-codec")]
    pages = [p for p in GUI_SRC.glob("*_page.rs")
             if p.name != "rawtest_page.rs"] if GUI_SRC.exists() else []
    methods = 0
    if DAEMON_SERVICE.exists():
        text = DAEMON_SERVICE.read_text(encoding="utf-8")
        table = re.search(r"pub const METHODS: \[&str; (\d+)\] = \[(.*?)\];", text, re.S)
        if not table:
            raise Failure("service.rs: const METHODS não encontrada")
        declared = int(table.group(1))
        methods = len(re.findall(r'"[^"]+"', table.group(2)))
        if declared != methods:
            raise Failure(f"service.rs: METHODS declara {declared} e lista {methods}")
        methods += 1  # watch.subscribe é tratado pela conexão, fora do array
    return {
        "us.crates": len(crates),
        "us.codecs": len(codecs),
        "us.families": len(families),
        "us.daemon_methods": methods,
        "us.gui_pages": len(pages),
    }


# ---------------------------------------------------------------- documento
LABELS = [
    ("UI", "rotas do app", "ui.routes"),
    ("UI", "componentes", "ui.components"),
    ("UI", "funções JSX", "ui.jsx"),
    ("UI", "chunks JS varridos", "ui.chunks"),
    ("UI", "chaves i18n canônicas", "ui.i18n_keys"),
    ("UI", "entradas i18n", "ui.i18n_entries"),
    ("UI", "arquivos de idioma", "ui.languages"),
    ("UI", "menus", "ui.menus"),
    ("UI", "interações", "ui.interactions"),
    ("UI", "validações de interface", "ui.validations"),
    ("SERVIÇOS", "executáveis do vendor", "svc.executables"),
    ("SERVIÇOS", "serviços gRPC", "svc.services"),
    ("SERVIÇOS", "métodos gRPC", "svc.methods"),
    ("SERVIÇOS", "endpoints HTTP", "svc.http"),
    ("SERVIÇOS", "portas TCP", "svc.ports"),
    ("SERVIÇOS", "URLs externas", "svc.urls"),
    ("MODELOS", "modelos do fornecedor", "mdl.vendor"),
    ("MODELOS", "modelos no nosso registro", "mdl.ours"),
    ("MODELOS", "campos no fornecedor", "mdl.fields_vendor"),
    ("MODELOS", "campos nossos", "mdl.fields_ours"),
    ("MODELOS", "com eixo magnético", "mdl.magnetic"),
    ("MODELOS", "com RT declarado", "mdl.rt"),
    ("MODELOS", "pareados por productNum", "mdl.matched"),
    ("MODELOS", "sem par no fornecedor", "mdl.unmatched"),
    ("FORMATOS", "tipos de arquivo", "fmt.file_types"),
    ("FORMATOS", "locais de persistência", "fmt.persistence"),
    ("FORMATOS", "canais import/export", "fmt.import_export"),
    ("FORMATOS", "conjuntos de defaults", "fmt.defaults"),
    ("FORMATOS", "validações de serializador", "fmt.validations"),
    ("PROTOCOLO", "linhas de comando", "proto.commands"),
    ("PROTOCOLO", "provados em hardware", "proto.proved"),
    ("PROTOCOLO", "implementados não testados", "proto.testing"),
    ("PROTOCOLO", "não implementados", "proto.unimplemented"),
    ("PROTOCOLO", "recusados com motivo", "proto.refused"),
    ("PROTOCOLO", "não existe neste modelo", "proto.nonexistent"),
    ("PROTOCOLO", "semântica não determinada", "proto.unknown"),
    ("PROTOCOLO", "pares no bundle", "proto.bundle_pairs"),
    ("PROTOCOLO", "pares sem linha no mapa", "proto.missing"),
    ("PROTOCOLO", "com frame no nosso código", "proto.with_frame"),
    ("NOSSO LADO", "crates no workspace", "us.crates"),
    ("NOSSO LADO", "codecs de família", "us.codecs"),
    ("NOSSO LADO", "famílias no nosso registro", "us.families"),
    ("NOSSO LADO", "métodos JSON-RPC no daemon", "us.daemon_methods"),
    ("NOSSO LADO", "páginas de função no GUI", "us.gui_pages"),
]
LABEL_BY_KEY = {key: label for _layer, label, key in LABELS}
KEY_BY_LABEL = {label: key for _layer, label, key in LABELS}

ALIASES = [
    (r"(\d+)\s+rotas", "ui.routes"),
    (r"(\d+)\s+componentes", "ui.components"),
    (r"(\d+)\s+funções JSX", "ui.jsx"),
    (r"(\d+)\s+chunks", "ui.chunks"),
    (r"(\d+)\s+chaves i18n", "ui.i18n_keys"),
    (r"(\d+)\s+entradas i18n", "ui.i18n_entries"),
    (r"(\d+)\s+arquivos de idioma", "ui.languages"),
    (r"(\d+)\s+menus", "ui.menus"),
    (r"(\d+)\s+interações", "ui.interactions"),
    (r"(\d+)\s+validações de (?:interface|UI)", "ui.validations"),
    (r"(\d+)\s+executáveis", "svc.executables"),
    (r"(\d+)\s+serviços gRPC", "svc.services"),
    (r"(\d+)\s+métodos gRPC", "svc.methods"),
    (r"(\d+)\s+endpoints HTTP", "svc.http"),
    (r"(\d+)\s+portas", "svc.ports"),
    (r"(\d+)\s+URLs externas", "svc.urls"),
    (r"(\d+)\s+modelos do fornecedor", "mdl.vendor"),
    (r"(\d+)\s+modelos no nosso registro", "mdl.ours"),
    (r"(\d+)\s+campos no fornecedor", "mdl.fields_vendor"),
    (r"(\d+)\s+campos nossos", "mdl.fields_ours"),
    (r"(\d+)\s+com eixo magnético", "mdl.magnetic"),
    (r"(\d+)\s+com RT declarado", "mdl.rt"),
    (r"(\d+)\s+pareados por productNum", "mdl.matched"),
    (r"(\d+)\s+sem par no fornecedor", "mdl.unmatched"),
    (r"(\d+)\s+tipos de arquivo", "fmt.file_types"),
    (r"(\d+)\s+locais de persistência", "fmt.persistence"),
    (r"(\d+)\s+canais import/export", "fmt.import_export"),
    (r"(\d+)\s+conjuntos de defaults", "fmt.defaults"),
    (r"(\d+)\s+validações de serializador", "fmt.validations"),
    (r"(\d+)\s+linhas de comando", "proto.commands"),
    (r"(\d+)\s+provados em hardware", "proto.proved"),
    (r"(\d+)\s+implementados não testados", "proto.testing"),
    (r"(\d+)\s+não implementados", "proto.unimplemented"),
    (r"(\d+)\s+recusados com motivo", "proto.refused"),
    (r"(\d+)\s+não existe neste modelo", "proto.nonexistent"),
    (r"(\d+)\s+semânticas? não determinadas?", "proto.unknown"),
    (r"(\d+)\s+pares no bundle", "proto.bundle_pairs"),
    (r"(\d+)\s+pares sem linha", "proto.missing"),
    (r"(\d+)\s+com frame no nosso código", "proto.with_frame"),
    (r"(\d+)\s+crates", "us.crates"),
    (r"(\d+)\s+codecs de família", "us.codecs"),
    (r"(\d+)\s+famílias no nosso registro", "us.families"),
    (r"(\d+)\s+métodos JSON-RPC", "us.daemon_methods"),
    (r"(\d+)\s+páginas de função", "us.gui_pages"),
]


def check_doc(metrics, errors):
    if not DOC.exists():
        raise Failure("docs/INVENTORY.md ausente")
    text = DOC.read_text(encoding="utf-8")
    if BEGIN not in text or END not in text:
        raise Failure("docs/INVENTORY.md: marcadores BEGIN/END contagens ausentes")
    block = text.split(BEGIN, 1)[1].split(END, 1)[0]

    declared = {}
    for line in block.splitlines():
        if not line.startswith("| "):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) != 3 or cells[0] in ("camada",) or set(cells[0]) <= {"-", ":"}:
            continue
        _layer, label, value = cells
        key = KEY_BY_LABEL.get(label)
        if key is None:
            errors.append(f"INVENTORY.md: métrica desconhecida na tabela de contagens: {label!r}")
            continue
        if key in declared:
            errors.append(f"INVENTORY.md: métrica repetida na tabela: {label!r}")
            continue
        try:
            number = int(value)
        except ValueError:
            errors.append(f"INVENTORY.md: valor não numérico para {label!r}: {value!r}")
            continue
        declared[key] = number
        need(number == metrics[key],
             f"INVENTORY.md: {label} citado como {number}, calculado {metrics[key]}", errors)

    for key in metrics:
        if key not in declared:
            errors.append(f"INVENTORY.md: tabela de contagens não cita {LABEL_BY_KEY[key]!r}")

    for pattern, key in ALIASES:
        for match in re.finditer(pattern, text, re.IGNORECASE):
            number = int(match.group(1))
            need(number == metrics[key],
                 f"INVENTORY.md: frase cita {number} em {match.group(0)!r}; calculado {metrics[key]}",
                 errors)


def main() -> int:
    errors = []
    try:
        ui = read_ui(errors)
        svc = read_services(errors)
        mdl, families = read_models(errors)
        fmt = read_formats(errors)
        proto = read_protocol(errors)
        ours = read_ours(families)
    except Failure as exc:
        print(f"FALHA: {exc}")
        return 1

    metrics = {}
    for part in (ui, svc, mdl, fmt, proto, ours):
        metrics.update(part)

    check_doc(metrics, errors)
    if errors:
        for error in errors[:40]:
            print(f"FALHA: {error}")
        if len(errors) > 40:
            print(f"FALHA: ... e mais {len(errors) - 40} divergências")
        return 1

    print("INVENTÁRIO CONSOLIDADO — EPOMAKER Driver v4 3.2.31 (dados de 2026-12-03)")
    print()
    width_layer = max(len(layer) for layer, _label, _key in LABELS)
    width_label = max(len(label) for _layer, label, _key in LABELS)
    current = None
    total = 0
    for layer, label, key in LABELS:
        if layer != current:
            if current is not None:
                print()
            print(f"{layer:<{width_layer}}  {'métrica':<{width_label}}  valor")
            print(f"{'-' * width_layer}  {'-' * width_label}  {'-' * 5}")
            current = layer
        print(f"{layer:<{width_layer}}  {label:<{width_label}}  {metrics[key]:>5}")
        total += 1

    print()
    print(f"conferido: {total} métricas contra 4 manifestos + PROTOCOL-MAP; "
          f"docs/INVENTORY.md cita os mesmos {total} valores")
    print(f"linhas: {total}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
