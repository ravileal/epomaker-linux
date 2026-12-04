#!/usr/bin/env python3
"""Extrai a camada de serviço/rede do manifesto do fornecedor.

Lê `re/analysis/inventory/services.json` e escreve uma linha JSONL por item:
cada método gRPC (40), cada endpoint HTTP (21), cada porta (9), cada URL
externa (17) e cada executável (9) — 96 itens no total. O status de cada item
sai da tabela de decisão abaixo, apurada contra o nosso código; item sem
decisão aborta a extração em vez de sumir do registro.

Uso: python3 tools/extract-layer-services.py [--check]
  --check  não escreve; só compara com o arquivo e falha se divergir.

Saída: re/analysis/coverage/service.jsonl, ordenado por `id`, idempotente.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "re/analysis/inventory/services.json"
OUT = ROOT / "re/analysis/coverage/service.jsonl"

STATUSES = {"COVERED", "PARTIAL", "MISSING", "OUT_OF_SCOPE"}

# ---------------------------------------------------------------------------
# Tabela de decisão: (serviço, método) -> (status, ours, reason)
# `ours` é obrigatório em COVERED/PARTIAL e precisa existir no repositório.
# ---------------------------------------------------------------------------

DAEMON = "crates/epomaker-daemon/src"
SERVICE_RS = f"{DAEMON}/service.rs"
SOCKET_RS = f"{DAEMON}/socket.rs"
INPUT_RS = f"{DAEMON}/input.rs"
SCREEN_RS = f"{DAEMON}/screen.rs"
SYSTEM_RS = f"{DAEMON}/system.rs"
CAPTURE_RS = "crates/epomaker-music/src/capture.rs"
ANALYSIS_RS = "crates/epomaker-music/src/analysis.rs"
STREAM_CMD = "crates/epomaker-cli/src/stream_cmd.rs"
UNIT = "crates/epomaker-daemon/units/epomakerd.service:1"

OOS = "OUT_OF_SCOPE"

DECISIONS = {
    # -- iot_manager.IotManager (18) -------------------------------------
    ("iot_manager", "ControlService"): (OOS, None,
        "supervisiona os seis .exe do fornecedor; não distribuímos esses binários, "
        "nosso processo único sobe por systemd"),
    ("iot_manager", "SetAutostart"): ("COVERED", UNIT,
        "autostart pela unidade systemd (WantedBy=default.target), em vez do registro do Windows"),
    ("iot_manager", "GetAutostart"): ("COVERED", UNIT,
        "estado de autostart vem do systemd (systemctl is-enabled); arquitetura systemd, não registro"),
    ("iot_manager", "InsertDb"): (OOS, None,
        "KV sled interno da UI do fornecedor (iot_db); não é estado do dispositivo"),
    ("iot_manager", "DeleteItemFromDb"): (OOS, None,
        "KV interno da UI do fornecedor (iot_db); não é estado do dispositivo"),
    ("iot_manager", "GetItemFromDb"): (OOS, None,
        "KV interno da UI do fornecedor (iot_db); não é estado do dispositivo"),
    ("iot_manager", "GetAllKeysFromDb"): (OOS, None,
        "KV interno da UI do fornecedor (iot_db); não é estado do dispositivo"),
    ("iot_manager", "GetAllValuesFromDb"): (OOS, None,
        "KV interno da UI do fornecedor (iot_db); não é estado do dispositivo"),
    ("iot_manager", "ControlFeature"): (OOS, None,
        "liga/desliga os serviços do fornecedor (ritmo, tela, sensores, teclado, HID)"),
    ("iot_manager", "IsRunning"): ("COVERED", (SERVICE_RS, '"ping" => Ok(json!({ "pong": true'), None),
    ("iot_manager", "ControlDeviceLoopCheckStatus"): ("COVERED", (SERVICE_RS, '"device.state" => self.device_state(params)'),
        "sonda sempre ligada; estado e intervalo aparecem em device.state/monitor"),
    ("iot_manager", "ControlAllDeviceLoopCheckStatus"): ("COVERED", (SERVICE_RS, '"device.state" => self.device_state(params)'),
        "idem, sem vid/pid quando há uma placa só"),
    ("iot_manager", "ControlDeviceLight"): ("COVERED", (SERVICE_RS, '"profile.read" => self.profile_read(params)'),
        "lighting.read/lighting.apply, com confirmação"),
    ("iot_manager", "StartClientMonitoring"): ("COVERED", (SOCKET_RS, "fn subscribe(mut stream: UnixStream"),
        "watch.subscribe: snapshot + eventos"),
    ("iot_manager", "GetVersion"): ("COVERED", (SERVICE_RS, '"version" => Ok(self.version())'), None),
    ("iot_manager", "KillProcessOnPort"): (OOS, None,
        "mata processo por porta TCP no Windows; não temos listener de rede"),
    ("iot_manager", "AddDeviceFilter"): ("COVERED", (SERVICE_RS, '"devices.list" => self.devices_list()'),
        "catálogo embutido por VID/PID faz o papel de filtro, fixo"),
    ("iot_manager", "Shutdown"): (OOS, None,
        "encerrar é SIGTERM/systemd stop; um RPC que mata o próprio serviço não tem uso local"),

    # -- hid.HidService (11) ---------------------------------------------
    ("hid", "StartDeviceMonitoring"): ("COVERED", (SOCKET_RS, "fn subscribe(mut stream: UnixStream"),
        "watch.subscribe: snapshot + eventos"),
    ("hid", "Write"): (OOS, None,
        "escrita HID crua sem semântica; nossa escrita é operação tipada com confirmação e gate"),
    ("hid", "GetFeatureReport"): ("COVERED", (SERVICE_RS, '"devices.probe" => self.devices_probe(params)'),
        "devices.probe por feature report (identify 0x8F)"),
    ("hid", "SendFeatureReport"): (OOS, None,
        "frame arbitrário não passa pelo gate de escrita; só operações tipadas"),
    ("hid", "ListenToReports"): ("COVERED", (INPUT_RS, "pub fn run("),
        "input.test: janela de relatórios crus, somente leitura"),
    ("hid", "ListenManyReports"): ("COVERED", (INPUT_RS, "pub fn run("),
        "input.test lê os nós hidraw do par USB juntos"),
    ("hid", "LockDevice"): ("COVERED", (SERVICE_RS, "fn claim_write(&self"),
        "sessão de escrita única; o segundo escritor recebe busy (-32004)"),
    ("hid", "UnlockDevice"): ("COVERED", (SERVICE_RS, "impl Drop for WriteGuard"),
        "Drop do WriteGuard libera ao fim do pedido"),
    ("hid", "GetVersion"): ("COVERED", (SERVICE_RS, '"version" => Ok(self.version())'), None),
    ("hid", "Shutdown"): (OOS, None, "idem IotManager.Shutdown"),
    ("hid", "KillProcessOnPort"): (OOS, None, "idem: não temos listener TCP"),

    # -- rhythm_analysis.RhythmAnalysisService (4) -----------------------
    ("rhythm_analysis", "ListAudioDevices"): ("COVERED", (STREAM_CMD, '"--list-devices"'),
        "epomaker music --list-devices enumera as fontes que o servidor de som expõe (pactl/PipeWire) "
        "e --json devolve a lista; --device escolhe por nome e a mensagem de erro cita a lista"),
    ("rhythm_analysis", "GetConfiguration"): ("COVERED", (ANALYSIS_RS, "pub struct AnalysisParams"),
        "AnalysisParams::default expõe a geometria FFT em uso"),
    ("rhythm_analysis", "Configure"): ("COVERED", ("crates/epomaker-daemon/src/music.rs", "pub const SPECS"),
        "os oito parâmetros do fornecedor viram music.configure/music.read com contrato tipado: "
        "SPECS (ganho, tilt, contraste, release, min/max dB, attack) com faixa, default e tipo "
        "int/float do registro, e a CLI espelha em MUSIC_PARAMS (--gain/--tilt/...)"),
    ("rhythm_analysis", "StreamData"): ("COVERED", (CAPTURE_RS, "pub fn run_capture("),
        "epomaker music captura o monitor do sink e envia frames 0x59 continuamente"),

    # -- screen.ScreenService (2) ----------------------------------------
    ("screen", "StreamScreenThumbnails"): ("COVERED", (SCREEN_RS, "pub fn render(params: &Value)"),
        "screen.render reduz a cor média/mosaico; epomaker screen-sync captura e envia"),
    ("screen", "ListScreens"): ("COVERED", (SCREEN_RS, "pub fn list_monitors()"),
        "conectores DRM conectados lidos de /sys/class/drm"),

    # -- systeminfo.SystemInfoService (1) --------------------------------
    ("systeminfo", "GetSystemInfo"): ("COVERED", (SYSTEM_RS, "pub fn info(params: &Value)"),
        "system.info: CPU, memória, disco, rede e temperatura; frame 0x22 em hex"),

    # -- keyboard.KeyboardService (1) ------------------------------------
    # Hook global é decisão de produto: capturar keydown/keyup de QUALQUER app
    # exige grab de evdev (root) ou grab X11, que a GUI não instala. O que existe
    # é leitura de relatório HID da própria placa numa janela limitada, e isso não
    # é o mesmo contrato do serviço residente do fornecedor.
    ("keyboard", "SubscribeKeyEvents"): (OOS, (INPUT_RS, "pub fn run("),
        "hook global de teclado/mouse exigiria privilégio de SO (grab de evdev/root ou grab "
        "X11), decisão registrada; o daemon só lê relatórios HID da placa em janela limitada, "
        "que não é o canal do serviço residente"),

    # -- aimsg.AiService (3, remoto) -------------------------------------
    ("aimsg", "SendMsg"): (OOS, None, "assistente de IA na nuvem (aidshk.qmk.top)"),
    ("aimsg", "SendMsgV2"): (OOS, None, "assistente de IA na nuvem, com histórico e ferramentas"),
    ("aimsg", "GenerateKeyboardEffect"): (OOS, None, "geração de efeito por IA na nuvem"),
}

# Endpoint HTTP -> (status, ours, reason)
HTTP_DECISIONS = {
    "/register": (OOS, None, "conta na nuvem: registro"),
    "/login": (OOS, None, "conta na nuvem: login"),
    "/get_web_sess": (OOS, None, "conta na nuvem: sessão"),
    "/logout": (OOS, None, "conta na nuvem: logout"),
    "/req_find_password_verify_code": (OOS, None, "conta na nuvem: recuperação de senha por e-mail"),
    "/find_password": (OOS, None, "conta na nuvem: troca de senha por código"),
    "/change_password": (OOS, None, "conta na nuvem: troca de senha"),
    "/list": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/list_v2": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/user_likes": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/user_bit_image_list": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/search/search_list": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/like": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/report_bit_image": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/delete_bit_image": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/add_bit_image_download_count": (OOS, None, "comunidade de bit images na nuvem do fornecedor"),
    "/get_image_by_md5": (OOS, None, "comunidade: download de imagem por MD5"),
    "/share_bit_image": (OOS, None, "comunidade: envio de bit image (multipart)"),
    "/get_app_version": (OOS, None, "versão/publicação na nuvem (OTA)"),
    "/get_fw_version": (OOS, None, "firmware na nuvem (OTA)"),
    "/get_iot_version": (OOS, None, "versão do daemon na nuvem (OTA)"),
}

PORT_DECISIONS = {
    6015: ("COVERED", (SOCKET_RS, "pub fn bind(path: PathBuf)"),
           "nosso plano de controle é socket Unix (AF_UNIX), sem porta TCP; arquitetura diferente da gRPC-Web"),
    3838: ("COVERED", (SERVICE_RS, '"devices.probe" => self.devices_probe(params)'),
           "acesso HID no próprio daemon, sem broker TCP"),
    3839: ("COVERED", (CAPTURE_RS, "pub fn run_capture("),
           "sem listener TCP; captura de áudio no crate/CLI"),
    3840: ("COVERED", (SCREEN_RS, "pub fn list_monitors()"),
           "sem listener TCP; leitura DRM no daemon"),
    3850: ("COVERED", (SYSTEM_RS, "pub fn info(params: &Value)"),
           "sem listener TCP; sensores lidos do kernel"),
    3834: (OOS, (INPUT_RS, "pub fn run("),
           "porta do hook global do fornecedor; capturar teclas de qualquer app exige privilégio "
           "de SO (grab evdev/X11) — decisão registrada, e não há listener TCP no nosso daemon"),
    3814: (OOS, None,
           "porta do driver legado do fornecedor que o app monitora e mata; não temos driver legado"),
    3816: (OOS, None,
           "porta das APIs de conta/comunidade/OTA na nuvem"),
    4443: (OOS, None,
           "servidor AI de desenvolvimento (useProductionServer=false)"),
}

URL_DECISIONS = {
    "https://api.rongyuan.tech:3814/v1":
        (OOS, None, "conta na nuvem: registro/login/sessão/senha"),
    "https://api2.qmk.top:3814/v1":
        (OOS, None, "conta na nuvem (build web/qmk)"),
    "https://api2.rongyuan.tech:3816/api/v2":
        (OOS, None, "comunidade de bit images e versões na nuvem"),
    "https://api3.rongyuan.tech:3816/api/v2":
        (OOS, None, "comunidade na nuvem (build Electron/empresa)"),
    "https://api2.qmk.top:3816/api/v2":
        (OOS, None, "comunidade na nuvem (build web/qmk)"),
    "https://api2.rongyuan.tech:3816/download":
        (OOS, None, "download de firmware/pacote de upgrade (OTA)"),
    "https://api3.rongyuan.tech:3816/download/bit_image_file":
        (OOS, None, "download de imagem da comunidade (OTA de conteúdo)"),
    "https://api2.qmk.top:3816/download/bit_image_file":
        (OOS, None, "download de imagem da comunidade (build web/qmk)"),
    "https://aidshk.qmk.top":
        (OOS, None, "assistente de IA na nuvem (aimsg.AiService)"),
    "https://news.rongyuan.tech/iot_driver/{platform}/iot_manager_setup_v{ver}.{exe|dmg}":
        (OOS, None, "download do driver/updater do fornecedor (OTA)"),
    "https://news.rongyuan.tech/dynamic-rgb/download":
        (OOS, None, "download do utilitário Dynamic RGB do fornecedor"),
    "https://iotdriver.qmk.top/":
        (OOS, None, "link do driver antigo do fornecedor (navegação)"),
    "https://iotdriver.gearhub.top/":
        (OOS, None, "link do driver antigo, marca GearHub (navegação)"),
    "https://update.leigod.com/soft/leigod/channel/LeiGodSetup_ry.exe":
        (OOS, None, "instalador do acelerador LeiGod, oferta de terceiro"),
    "https://aka.ms/vs/17/release/vc_redist.{x86|x64}.exe":
        (OOS, None, "download do VC++ Redistributable, runtime Windows (instalação)"),
    "http://w2.yiketianqi.com/":
        (OOS, None, "widget de clima de serviço externo de terceiros"),
    "http://192.168.6.155:4443":
        (OOS, None, "servidor AI de desenvolvimento em rede local (useProductionServer=false)"),
}

# path do manifesto -> (status, ours, reason)
EXEC_DECISIONS = {
    "re/vendor/epomaker_win/EPOMAKER_v4_setup_3.2.31_WIN2026109.exe":
        ("COVERED", "packaging/install.sh:1",
         "instalação por packaging/install.sh; o NSIS é o instalador do app Windows"),
    "re/vendor/epomaker_win/app-32.7z::EPOMAKER Driver v4.exe":
        ("OUT_OF_SCOPE", ("crates/epomaker-gui/src/app.rs", "pub(crate) fn nav_panel"),
         "o binário do fornecedor é janela + páginas + bandeja + seletor de idioma; "
         "janela e páginas existem no GUI egui (nav_panel), e os dois resíduos são "
         "decisões, não trabalho pendente: a bandeja é ausente porque o eframe 0.31 não "
         "expõe StatusNotifier/AppIndicator e exigiria crate nova (sysmenu::TRAY_ABSENT), "
         "e o idioma do app é único em PT-BR (o idioma da tela é do dispositivo)"),
    "re/vendor/epomaker_win/app-32.7z::resources/elevate.exe":
        ("COVERED", "packaging/70-epomaker.rules:1",
         "acesso a hidraw por regra udev, sem UAC/elevação"),
    "re/vendor/app_v4/resources/app/iot_manager/iot_manager_rs.exe":
        ("COVERED", (SOCKET_RS, "pub fn bind(path: PathBuf)"),
         "nosso daemon único faz o plano de controle; sem supervisor de filhos"),
    "re/vendor/app_v4/resources/app/iot_manager/common_hid_rs.exe":
        ("COVERED", (SERVICE_RS, '"devices.probe" => self.devices_probe(params)'),
         "acesso HID no próprio daemon"),
    "re/vendor/app_v4/resources/app/iot_manager/rhythm_service.exe":
        ("COVERED", (CAPTURE_RS, "pub fn run_capture("),
         "captura + FFT no epomaker-music/CLI; sem serviço residente"),
    "re/vendor/app_v4/resources/app/iot_manager/screen_capture_service.exe":
        ("COVERED", (SCREEN_RS, "pub fn list_monitors()"),
         "screen.list/screen.render no daemon e screen-sync no CLI"),
    "re/vendor/app_v4/resources/app/iot_manager/system_info_hid_rs.exe":
        ("COVERED", (SYSTEM_RS, "pub fn info(params: &Value)"),
         "system.info no daemon e oled-panel no CLI"),
    "re/vendor/app_v4/resources/app/iot_manager/keyboard_monitor_service.exe":
        (OOS, None,
         "serviço residente de hook global (rdev) do fornecedor: exige privilégio de SO e um "
         "processo sempre ligado — decisão registrada; o nosso caminho é leitura de HID da "
         "própria placa sob demanda"),
}


def slug(name: str) -> str:
    """CamelCase de método -> slug: GetVersion -> get_version."""
    text = re.sub(r"(?<!^)(?=[A-Z])", "_", name)
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")


def plain_slug(text: str) -> str:
    """host/path ou nome de binário -> slug, sem quebrar maiúsculas."""
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")


def url_slug(url: str) -> str:
    return plain_slug(re.sub(r"^[a-z]+://", "", url))


def manifest_line(text: str, token: str) -> str:
    idx = text.find(token)
    if idx < 0:
        raise SystemExit(f"token não encontrado no manifesto: {token}")
    return f"re/analysis/inventory/services.json:{text.count(chr(10), 0, idx) + 1}"


def evidence_source(evidence: str) -> str | None:
    m = re.search(r"([\w./-]+\.js):(\d+)", evidence)
    return f"{m.group(1)}:{m.group(2)}" if m else None


def build() -> list[dict]:
    raw = MANIFEST.read_text(encoding="utf-8")
    data = json.loads(raw)
    lists = data["lists"]

    # Contagens declaradas têm de bater com as listas antes de extrair.
    methods = sum(len(s["methods"]) for s in lists["services"])
    expected = {
        "executables": (len(lists["executables"]), data["executables"]),
        "services": (len(lists["services"]), data["services"]),
        "methods": (methods, data["methods"]),
        "ports": (len(lists["ports"]), data["ports"]),
        "external_urls": (len(lists["external_urls"]), data["external_urls"]),
        "http_endpoints": (len(lists["http_endpoints"]), data["http_endpoints"]),
    }
    for key, (got, want) in expected.items():
        if got != want:
            raise SystemExit(f"manifesto inconsistente em {key}: {got} != {want}")

    items: list[dict] = []
    used: set[str] = set()

    def emit(item_id: str, name: str, source: str, status, ours, reason):
        if item_id in used:
            raise SystemExit(f"id duplicado: {item_id}")
        used.add(item_id)
        # `ours` pode ser (arquivo, agulha): a linha é calculada agora.
        if isinstance(ours, tuple):
            ours, note = resolve(*ours)
            if ours is None:
                status, reason = "MISSING", note
            elif note:
                reason = f"{reason}; {note}" if reason else note
        if status not in STATUSES:
            raise SystemExit(f"status inválido em {item_id}: {status}")
        if status in {"COVERED", "PARTIAL"}:
            if not ours:
                raise SystemExit(f"{item_id} {status} sem ours")
            check_ours(item_id, ours)
        if status in {"OUT_OF_SCOPE", "PARTIAL"} and not reason:
            raise SystemExit(f"{item_id} {status} sem reason")
        items.append({
            "id": item_id,
            "layer": "service",
            "name": name,
            "source": source,
            "ours": ours,
            "status": status,
            "reason": reason,
        })

    # -- métodos gRPC ----------------------------------------------------
    for service in lists["services"]:
        svc = service["name"].split(".")[0]
        svc_raw = service["name"]
        svc_line = manifest_line(raw, f'"name": {json.dumps(svc_raw)}')
        for method in service["methods"]:
            key = (svc, method["name"])
            if key not in DECISIONS:
                raise SystemExit(f"método sem decisão: {svc}.{method['name']}")
            status, ours, reason = DECISIONS[key]
            source = evidence_source(method.get("evidence", "")) or svc_line
            emit(f"service.{slug(svc)}.{slug(method['name'])}",
                 method["name"], source, status, ours, reason)

    # -- endpoints HTTP ---------------------------------------------------
    for endpoint in lists["http_endpoints"]:
        path = endpoint["call"].split(" ", 1)[1]
        if path not in HTTP_DECISIONS:
            raise SystemExit(f"endpoint sem decisão: {path}")
        status, ours, reason = HTTP_DECISIONS[path]
        source = evidence_source(endpoint["evidence"]) or manifest_line(
            raw, f'"call": {json.dumps(endpoint["call"])}')
        emit(f"service.http.{slug(path)}", endpoint["call"], source, status, ours, reason)

    # -- portas -----------------------------------------------------------
    for entry in lists["ports"]:
        port = entry["port"]
        if port not in PORT_DECISIONS:
            raise SystemExit(f"porta sem decisão: {port}")
        status, ours, reason = PORT_DECISIONS[port]
        emit(f"port.{port}", f"{port} ({entry['who']})",
             manifest_line(raw, f'"who": {json.dumps(entry["who"])}'),
             status, ours, reason)

    # -- URLs externas ----------------------------------------------------
    for entry in lists["external_urls"]:
        url = entry["url"]
        if url not in URL_DECISIONS:
            raise SystemExit(f"URL sem decisão: {url}")
        status, ours, reason = URL_DECISIONS[url]
        emit(f"url.{url_slug(url)}", url,
             manifest_line(raw, f'"url": {json.dumps(url)}'),
             status, ours, reason)

    # -- executáveis ------------------------------------------------------
    for entry in lists["executables"]:
        path = entry["path"]
        if path not in EXEC_DECISIONS:
            raise SystemExit(f"executável sem decisão: {path}")
        status, ours, reason = EXEC_DECISIONS[path]
        base = path.split("::")[-1].rsplit("/", 1)[-1]
        emit(f"exec.{plain_slug(base.removesuffix('.exe'))}", path,
             manifest_line(raw, f'"path": {json.dumps(path)}'),
             status, ours, reason)

    items.sort(key=lambda row: row["id"])
    return items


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


def check_ours(item_id: str, ours: str) -> None:
    path_text, _, line_text = ours.rpartition(":")
    path = ROOT / path_text
    if not path.exists():
        raise SystemExit(f"{item_id}: ours não existe: {path_text}")
    try:
        line = int(line_text)
    except ValueError:
        raise SystemExit(f"{item_id}: ours sem linha: {ours}")
    total = sum(1 for _ in path.open(encoding="utf-8", errors="replace"))
    if line < 1 or line > total:
        raise SystemExit(f"{item_id}: ours fora do arquivo: {ours} ({total} linhas)")


def render(items: list[dict]) -> str:
    return "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in items)


def summary(items: list[dict]) -> None:
    by_status: dict[str, int] = {}
    by_type: dict[str, int] = {}
    for row in items:
        by_status[row["status"]] = by_status.get(row["status"], 0) + 1
        kind = row["id"].split(".", 1)[0]
        by_type[kind] = by_type.get(kind, 0) + 1
    print(f"itens: {len(items)}")
    print("por status:", ", ".join(f"{k}={v}" for k, v in sorted(by_status.items())))
    print("por tipo:  ", ", ".join(f"{k}={v}" for k, v in sorted(by_type.items())))
    http = sum(1 for r in items if r["id"].startswith("service.http."))
    grpc = by_type.get("service", 0) - http
    print(f"service: {grpc} gRPC + {http} HTTP = {grpc + http}")
    print("amostra:")
    for row in items[:5]:
        print(" ", json.dumps(row, ensure_ascii=False))


def main() -> int:
    items = build()
    expected_total = 40 + 21 + 9 + 17 + 9
    if len(items) != expected_total:
        raise SystemExit(f"total {len(items)} != {expected_total}")
    payload = render(items)
    check = "--check" in sys.argv[1:]
    if check:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current != payload:
            print("service.jsonl divergente do manifesto", file=sys.stderr)
            return 1
        print("service.jsonl em dia")
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(payload, encoding="utf-8")
    summary(items)
    return 0


if __name__ == "__main__":
    sys.exit(main())
