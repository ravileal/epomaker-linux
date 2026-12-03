//! `system.info`: as métricas locais que o painel de sistema do OLED usa.
//!
//! Equivalente local do `systeminfo.GetSystemInfo` do fornecedor (que lê
//! LibreHardwareMonitor no Windows). Aqui os números vêm do kernel
//! (`/proc`, `statvfs`, `hwmon`) pelo crate `epomaker-sensors`; o que não
//! existe vira `None`/`0` com o nome em `unavailable`, nunca um valor
//! inventado.
//!
//! O método é só leitura: devolve o relatório e o frame `0x22` em hex, sem
//! abrir HID. A janela de CPU (`interval_ms`) é limitada para uma chamada RPC
//! não prender a conexão.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::rpc::RpcError;

/// Maior janela de amostragem de CPU aceita, em milissegundos.
pub const MAX_INTERVAL_MS: u64 = 2_000;

pub fn info(params: &Value) -> Result<Value, RpcError> {
    let mount = params.get("mount").and_then(Value::as_str).unwrap_or("/");
    let metadata = std::fs::metadata(mount).map_err(|error| {
        RpcError::invalid_params(format!("mount `{mount}` inacessível: {error}"))
    })?;
    if !metadata.is_dir() {
        return Err(RpcError::invalid_params(format!(
            "mount `{mount}` não é um diretório"
        )));
    }
    let interval_ms = match params.get("interval_ms") {
        None => 250,
        Some(value) => value
            .as_u64()
            .ok_or_else(|| RpcError::invalid_params("`interval_ms` espera inteiro"))?,
    };
    if interval_ms > MAX_INTERVAL_MS {
        return Err(RpcError::invalid_params(format!(
            "interval_ms fora de 0..={MAX_INTERVAL_MS}"
        )));
    }

    let sample = epomaker_sensors::sample(Path::new(mount), Duration::from_millis(interval_ms));
    let mut report = sample.report();
    report["mount"] = json!(mount);
    report["interval_ms"] = json!(interval_ms);
    report["written"] = json!(false);
    report["note"] = json!("métricas lidas do kernel; frame montado em memória, nenhum HID aberto");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonexistent_mount_is_a_parameter_error() {
        let error = info(&json!({ "mount": "/nao/existe/xyz" })).unwrap_err();
        assert_eq!(error.code, -32602);
    }

    #[test]
    fn file_is_not_a_mount_point() {
        let error = info(&json!({ "mount": "/etc/hostname", "interval_ms": 0 })).unwrap_err();
        assert_eq!(error.code, -32602);
    }

    #[test]
    fn interval_above_the_ceiling_is_refused_before_sampling() {
        let error = info(&json!({ "mount": "/", "interval_ms": MAX_INTERVAL_MS + 1 }))
            .unwrap_err();
        assert_eq!(error.code, -32602);
    }

    #[test]
    fn reports_the_panel_frame_without_writing() {
        let value = info(&json!({ "mount": "/", "interval_ms": 0 })).expect("sample");
        assert_eq!(value["written"], json!(false));
        assert_eq!(value["interval_ms"], json!(0));
        assert!(value["frame_hex"].as_str().unwrap().starts_with("22"));
        assert!(value["panel"].is_object());
        assert!(value["metrics"].is_object());
    }
}
