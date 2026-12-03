//! `input.test`: relatórios de entrada crus, **somente leitura**.
//!
//! O equivalente local dos streams `ListenToReports`, `ListenManyReports` e
//! `SubscribeKeyEvents` do fornecedor. Abre o nó `/dev/hidrawN` do par USB com
//! `O_RDONLY | O_NONBLOCK`, espera até `duration_ms` e devolve o que o kernel
//! entregou. Nenhum `write`, nenhum `send_feature_report`: o descritor é
//! aberto só para leitura e fechado no fim.
//!
//! O nó é descoberto por `/sys/class/hidraw/*/device/uevent` (`HID_ID`), não
//! pelo número fixo que o fornecedor usa: o `hidrawN` muda entre boots.
//!
//! No modo simulado não há hardware e a resposta diz isso: zero relatórios,
//! `simulated: true` e a nota de que nada foi lido — em vez de inventar uma
//! sequência de teclas.

use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::rpc::RpcError;

/// Janela máxima de captura, em milissegundos.
pub const MAX_DURATION_MS: u64 = 5_000;
/// Teto de relatórios devolvidos numa chamada.
pub const MAX_REPORTS: usize = 512;
/// Tamanho de um relatório de entrada (report ID + payload de 63 bytes).
const REPORT_BUFFER: usize = 64;

/// O que o cliente quer testar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Any,
    Keyboard,
    Mouse,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Any => "any",
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
        }
    }
}

/// Pedido validado de `input.test`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub duration_ms: u64,
    pub max_reports: usize,
    pub kind: Kind,
}

pub fn parse(params: &Value) -> Result<Request, RpcError> {
    let duration_ms = params
        .get("duration_ms")
        .map(|value| {
            value
                .as_u64()
                .ok_or_else(|| RpcError::invalid_params("`duration_ms` espera inteiro"))
        })
        .transpose()?
        .unwrap_or(1_000);
    if duration_ms == 0 || duration_ms > MAX_DURATION_MS {
        return Err(RpcError::invalid_params(format!(
            "duration_ms fora de 1..={MAX_DURATION_MS}"
        )));
    }
    let max_reports = params
        .get("max_reports")
        .map(|value| {
            value
                .as_u64()
                .ok_or_else(|| RpcError::invalid_params("`max_reports` espera inteiro"))
        })
        .transpose()?
        .unwrap_or(64);
    if max_reports == 0 || max_reports > MAX_REPORTS as u64 {
        return Err(RpcError::invalid_params(format!(
            "max_reports fora de 1..={MAX_REPORTS}"
        )));
    }
    let kind = match params.get("kind").and_then(Value::as_str) {
        None | Some("any") | Some("hid") => Kind::Any,
        Some("keyboard") => Kind::Keyboard,
        Some("mouse") => Kind::Mouse,
        Some(other) => {
            return Err(RpcError::invalid_params(format!(
                "kind `{other}` desconhecido; use any, keyboard ou mouse"
            )))
        }
    };
    Ok(Request {
        duration_ms,
        max_reports: max_reports as usize,
        kind,
    })
}

/// Executa a captura. `simulated` vem da fonte do serviço, não do pedido.
pub fn run(
    vendor_id: u16,
    product_id: u16,
    family: &str,
    request: &Request,
    simulated: bool,
) -> Result<Value, RpcError> {
    let usb = format!("{vendor_id:04x}:{product_id:04x}");
    if simulated {
        return Ok(json!({
            "usb": usb,
            "family": family,
            "kind": request.kind.as_str(),
            "duration_ms": request.duration_ms,
            "max_reports": request.max_reports,
            "simulated": true,
            "read_only": true,
            "nodes": [],
            "count": 0,
            "reports": [],
            "note": "simulador: nenhum relatório de entrada é gerado; nenhum byte foi lido",
        }));
    }

    let nodes = hidraw_nodes(vendor_id, product_id)?;
    if nodes.is_empty() {
        return Err(RpcError::no_device(format!(
            "{usb} não tem nó hidraw de entrada em /sys/class/hidraw"
        )));
    }

    let deadline = Instant::now() + Duration::from_millis(request.duration_ms);
    let started = Instant::now();
    let mut reports: Vec<Value> = Vec::new();
    let mut used_nodes: Vec<String> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();

    'nodes: for node in &nodes {
        let mut file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(node)
        {
            Ok(file) => file,
            Err(error) => {
                errors.push(json!({
                    "node": node.display().to_string(),
                    "error": error.to_string(),
                }));
                continue;
            }
        };
        used_nodes.push(node.display().to_string());
        loop {
            if Instant::now() >= deadline || reports.len() >= request.max_reports {
                break 'nodes;
            }
            if !wait_readable(&file, 20) {
                continue;
            }
            let mut buffer = [0u8; REPORT_BUFFER];
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    reports.push(json!({
                        "at_ms": started.elapsed().as_millis() as u64,
                        "node": node.display().to_string(),
                        "report_id": buffer[0],
                        "length": count,
                        "bytes": hex(&buffer[..count]),
                    }));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    errors.push(json!({
                        "node": node.display().to_string(),
                        "error": error.to_string(),
                    }));
                    break;
                }
            }
        }
    }

    // Sem nenhum descritor aberto, o erro mais útil é o do primeiro nó: quase
    // sempre é permissão (`/dev/hidraw` é do grupo input) ou o nó desapareceu.
    if used_nodes.is_empty() {
        let detail = errors
            .first()
            .and_then(|entry| entry["error"].as_str())
            .unwrap_or("nenhum nó pôde ser aberto");
        return Err(RpcError::device(format!(
            "{usb}: não consigo abrir /dev/hidraw para leitura: {detail}"
        )));
    }

    let count = reports.len();
    Ok(json!({
        "usb": usb,
        "family": family,
        "kind": request.kind.as_str(),
        "duration_ms": request.duration_ms,
        "max_reports": request.max_reports,
        "simulated": false,
        "read_only": true,
        "nodes": used_nodes,
        "count": count,
        "reports": reports,
        "errors": errors,
        "note": "descritor aberto com O_RDONLY|O_NONBLOCK; nenhum frame foi enviado",
    }))
}

/// Nós `/dev/hidrawN` cujo `HID_ID` casa com o par USB.
fn hidraw_nodes(vendor_id: u16, product_id: u16) -> Result<Vec<PathBuf>, RpcError> {
    let root = "/sys/class/hidraw";
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(RpcError::device(format!(
                "não consigo ler {root}: {error}"
            )))
        }
    };
    let mut nodes = Vec::new();
    for entry in entries.flatten() {
        let uevent = entry.path().join("device/uevent");
        let Ok(text) = std::fs::read_to_string(&uevent) else {
            continue;
        };
        let Some(id) = text
            .lines()
            .find_map(|line| line.strip_prefix("HID_ID="))
        else {
            continue;
        };
        if !hid_id_matches(id, vendor_id, product_id) {
            continue;
        }
        nodes.push(PathBuf::from("/dev").join(entry.file_name()));
    }
    nodes.sort();
    nodes.dedup();
    Ok(nodes)
}

/// `HID_ID=0003:00003151:00005041` (bus, vendor, product em hex).
fn hid_id_matches(id: &str, vendor_id: u16, product_id: u16) -> bool {
    let parts: Vec<&str> = id.trim().split(':').collect();
    if parts.len() != 3 {
        return false;
    }
    let parse = |text: &str| u32::from_str_radix(text.trim_start_matches("0x"), 16).ok();
    parse(parts[1]) == Some(u32::from(vendor_id)) && parse(parts[2]) == Some(u32::from(product_id))
}

fn wait_readable(file: &std::fs::File, timeout_ms: i32) -> bool {
    let mut pollfd = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pollfd` aponta para uma variável local válida durante a chamada
    // e o fd pertence a `file`, que vive até o fim do escopo.
    let ready = unsafe { libc::poll(&mut pollfd, 1, timeout_ms) };
    ready > 0 && pollfd.revents & libc::POLLIN != 0
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_short_and_bounded() {
        let request = parse(&json!({})).expect("defaults");
        assert_eq!(request.duration_ms, 1_000);
        assert_eq!(request.max_reports, 64);
        assert_eq!(request.kind, Kind::Any);
    }

    #[test]
    fn duration_zero_and_above_the_ceiling_are_refused() {
        for value in [json!(0), json!(MAX_DURATION_MS + 1)] {
            let error = parse(&json!({ "duration_ms": value })).unwrap_err();
            assert_eq!(error.code, -32602);
        }
        assert!(parse(&json!({ "duration_ms": MAX_DURATION_MS })).is_ok());
    }

    #[test]
    fn report_cap_is_enforced() {
        assert_eq!(
            parse(&json!({ "max_reports": 0 })).unwrap_err().code,
            -32602
        );
        assert_eq!(
            parse(&json!({ "max_reports": MAX_REPORTS + 1 }))
                .unwrap_err()
                .code,
            -32602
        );
    }

    #[test]
    fn kind_is_typed() {
        assert_eq!(parse(&json!({ "kind": "mouse" })).unwrap().kind, Kind::Mouse);
        assert_eq!(parse(&json!({ "kind": "hid" })).unwrap().kind, Kind::Any);
        assert_eq!(parse(&json!({ "kind": "gamepad" })).unwrap_err().code, -32602);
    }

    #[test]
    fn hid_id_parses_the_kernel_uevent() {
        assert!(hid_id_matches("0003:00003151:00005041", 0x3151, 0x5041));
        assert!(!hid_id_matches("0003:00003151:00005043", 0x3151, 0x5041));
        assert!(!hid_id_matches("lixo", 0x3151, 0x5041));
    }

    #[test]
    fn simulated_run_reads_nothing_and_says_so() {
        let request = parse(&json!({ "kind": "keyboard", "duration_ms": 5 })).unwrap();
        let value = run(0x3151, 0x5041, "yc500", &request, true).expect("simulado");
        assert_eq!(value["simulated"], json!(true));
        assert_eq!(value["count"], json!(0));
        assert_eq!(value["read_only"], json!(true));
        assert_eq!(value["reports"], json!([]));
        assert!(value["note"].as_str().unwrap().contains("nenhum byte foi lido"));
    }
}
