//! Cliente de `watch.subscribe` — o consumidor do fluxo de eventos.
//!
//! O daemon já empurra `watch.event` por qualquer conexão que peça
//! `watch.subscribe`, mas até agora o único consumidor era o teste de
//! integração. Este módulo é o cliente de verdade: manda a assinatura, imprime
//! o snapshot inicial e cada evento até o processo morrer (`Ctrl-C`) ou até
//! `--count N` eventos.
//!
//! A lógica é separada do socket para que o parser do fluxo seja testável com
//! um `BufRead` em memória: [`follow`] lê linhas, decide o que é resposta, o que
//! é evento e o que é ruído, e devolve quantos eventos passaram.

use std::io::{self, BufRead, Write};

use serde_json::Value;

use crate::probe::hex;

/// Uma notificação `watch.event`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Nome do evento (`device-added`, `backup-created`, `write-applied`, …).
    pub name: String,
    /// Payload do evento.
    pub data: Value,
}

impl Event {
    /// `backup-created [3151:5041] path=…`
    pub fn render(&self) -> String {
        let data = match &self.data {
            Value::Object(map) if !map.is_empty() => {
                let mut fields: Vec<String> = map
                    .iter()
                    .map(|(key, value)| format!("{key}={}", display(value)))
                    .collect();
                fields.sort();
                format!(" {}", fields.join(" "))
            }
            Value::Null => String::new(),
            other => format!(" {}", other),
        };
        format!("{}:{data}", self.name)
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// O que uma linha do socket era.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Resposta com `result` (o snapshot da assinatura, ou um erro).
    Reply(Value),
    /// Notificação `watch.event`.
    Event(Event),
    /// Linha válida que não interessa (evento de outro método, aviso).
    Ignored,
}

/// Classifica uma linha JSON-RPC do fluxo.
pub fn parse_line(line: &str) -> LineKind {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return LineKind::Ignored;
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(_) => return LineKind::Ignored,
    };
    if value.get("method").and_then(Value::as_str) == Some("watch.event") {
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let name = params
            .get("event")
            .and_then(Value::as_str)
            .unwrap_or("watch.event")
            .to_string();
        let data = params.get("data").cloned().unwrap_or(Value::Null);
        return LineKind::Event(Event { name, data });
    }
    if value.get("id").is_some() {
        return LineKind::Reply(value);
    }
    LineKind::Ignored
}

/// Linha que pede a assinatura.
pub fn subscribe_request(id: u64) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"watch.subscribe","params":{{}}}}"#)
}

/// Texto de uma resposta de assinatura, a partir do `result`.
pub fn describe_subscription(value: &Value) -> Option<String> {
    let result = value.get("result")?;
    if let Some(error) = value.get("error") {
        return Some(rust_i18n::t!("cli.watch.subscription_refused", a0 = error).to_string());
    }
    let devices: Vec<String> = result
        .get("devices")
        .and_then(Value::as_array)
        .map(|devices| {
            devices
                .iter()
                .map(|device| {
                    let usb = device.get("usb").and_then(Value::as_str).unwrap_or("?");
                    let model = device.get("model").and_then(Value::as_str).unwrap_or("?");
                    format!("{usb} {model}")
                })
                .collect()
        })
        .unwrap_or_default();
    let events: Vec<String> = result
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(
        rust_i18n::t!(
            "cli.watch.subscribed_event_s_board_s",
            a0 = events.len(),
            a1 = events.join(", "),
            a2 = devices.len(),
            a3 = if devices.is_empty() {
                String::new()
            } else {
                format!(": {}", devices.join(", "))
            }
        )
        .to_string(),
    )
}

/// Lê o fluxo até `max_events` eventos (ou EOF) e escreve cada linha.
///
/// Devolve quantos eventos passaram. Uma resposta a `id` é impressa como
/// cabeçalho da assinatura; linhas inválidas são ignoradas, como o daemon as
/// ignora.
pub fn follow<R: BufRead, W: Write>(
    reader: &mut R,
    out: &mut W,
    json: bool,
    max_events: Option<usize>,
) -> io::Result<usize> {
    let mut events = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        match parse_line(&line) {
            LineKind::Reply(value) => {
                if let Some(summary) = describe_subscription(&value) {
                    if json {
                        writeln!(out, "{}", line.trim_end())?;
                    } else {
                        writeln!(out, "{summary}")?;
                    }
                }
                out.flush()?;
            }
            LineKind::Event(event) => {
                if json {
                    writeln!(out, "{}", line.trim_end())?;
                } else {
                    writeln!(out, "{}", event.render())?;
                }
                out.flush()?;
                events += 1;
                if matches!(max_events, Some(limit) if events >= limit) {
                    break;
                }
            }
            LineKind::Ignored => {}
        }
    }
    Ok(events)
}

/// Uma linha de evento do daemon, no formato que o teste usa.
pub fn synthetic_event(name: &str, data: Value) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"watch.event","params":{{"event":"{name}","data":{data}}}}}"#
    )
}

/// Hex de um payload, para quem quiser `--json` sem o embelezamento.
pub fn hex_payload(value: &Value) -> Option<String> {
    value
        .get("reply")
        .and_then(Value::as_str)
        .map(|text| hex(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_subscription_reply_and_events_are_rendered_in_order() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let transcript = format!(
            "{}\n{}\n{}\n",
            r#"{"jsonrpc":"2.0","id":1,"result":{"subscribed":true,"events":["backup-created","write-applied"],"devices":[{"usb":"3151:5041","model":"HE108"}]}}"#,
            synthetic_event(
                "backup-created",
                serde_json::json!({"usb":"3151:5041","path":"/tmp/a.epbk"})
            ),
            synthetic_event(
                "write-applied",
                serde_json::json!({"usb":"3151:5041","writes":1})
            ),
        );
        let mut reader = Cursor::new(transcript);
        let mut out = Vec::new();
        let events = follow(&mut reader, &mut out, false, None).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(events, 2);
        assert!(text.contains("assinado: 2 evento(s)"), "{text}");
        assert!(text.contains("backup-created:"), "{text}");
        assert!(text.contains("path=/tmp/a.epbk"), "{text}");
        assert!(text.contains("write-applied:"), "{text}");
        assert!(text.find("assinado").unwrap() < text.find("backup-created").unwrap());
    }

    #[test]
    fn count_stops_the_stream_after_n_events() {
        let transcript = format!(
            "{}\n{}\n",
            synthetic_event("device-added", serde_json::json!({"usb":"3151:5041"})),
            synthetic_event("backup-created", serde_json::json!({"usb":"3151:5041"})),
        );
        let mut reader = Cursor::new(transcript);
        let mut out = Vec::new();
        let events = follow(&mut reader, &mut out, true, Some(1)).unwrap();
        assert_eq!(events, 1);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("device-added"), "{text}");
        assert!(!text.contains("backup-created"), "{text}");
    }

    #[test]
    fn broken_lines_and_foreign_methods_are_ignored() {
        assert_eq!(parse_line("not json"), LineKind::Ignored);
        assert_eq!(parse_line(""), LineKind::Ignored);
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","method":"other.event","params":{}}"#),
            LineKind::Ignored
        );
    }

    #[test]
    fn the_request_asks_for_the_documented_method() {
        let line = subscribe_request(7);
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["method"], "watch.subscribe");
        assert_eq!(value["id"], 7);
    }
}
