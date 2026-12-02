//! JSON-RPC 2.0 sobre uma requisição por linha.
//!
//! Este módulo não sabe o que é um teclado: ele só enquadra e desenquadra
//! mensagens. A decisão de projeto que importa é o **limite de linha**: uma
//! linha maior que [`MAX_LINE`] é recusada com erro e a conexão é encerrada,
//! porque drenar um fluxo ilimitado só para achar o `\n` seguinte é
//! exatamente o tipo de coisa que deixa um processo local sem memória.
//!
//! Os códigos de erro são os da especificação (`-327xx`) para o que a
//! especificação cobre, e a faixa `-320xx` para as recusas deste serviço
//! (falta de confirmação, backup ausente, dispositivo ocupado, identidade
//! trocada), com um `data.kind` estável para o cliente programar em cima.

use serde_json::{json, Value};
use std::io::{self, BufRead};

/// Maior linha aceita. Um `keymap.read` de todas as páginas de todos os
/// perfis não chega perto de 1 MiB, e nenhuma requisição legítima é maior.
pub const MAX_LINE: usize = 1024 * 1024;

/// Erro no formato JSON-RPC, com código e mensagem obrigatórios.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, kind: &str, extra: Value) -> Self {
        let mut data = json!({ "kind": kind });
        if let (Some(map), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        self.data = Some(data);
        self
    }

    pub fn to_value(&self) -> Value {
        let mut object = json!({ "code": self.code, "message": self.message });
        if let Some(data) = &self.data {
            object["data"] = data.clone();
        }
        object
    }

    // ------------------------------------------------------------ protocolo
    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(-32700, message)
    }
    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(-32600, message)
    }
    pub fn method_not_found(method: &str) -> Self {
        Self::new(-32601, format!("método desconhecido: {method}"))
    }
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(-32603, message)
    }

    // ---------------------------------------------------------- do serviço
    /// Escrita recusada porque o pedido não trouxe `confirm: "yes"`.
    pub fn confirm_required(method: &str, plan: Value) -> Self {
        Self::new(
            -32001,
            format!("{method} escreve no teclado e exige confirm: \"yes\"; nada foi escrito"),
        )
        .with_data("confirm-required", json!({ "plan": plan }))
    }

    /// Escrita recusada sem confirmação, já com o token do plano.
    ///
    /// O cliente confirma com `"confirm": "yes"` **e** o `token` devolvido, ou
    /// com `"confirm": "<token>"`. O token amarra a confirmação aos parâmetros:
    /// mudar qualquer campo invalida o token.
    pub fn confirm_required_with_token(method: &str, plan: Value, token: String) -> Self {
        Self::new(
            -32001,
            format!(
                "{method} escreve na placa e exige confirmação; nada foi escrito. \
                 Repita com confirm: \"yes\" e token: \"{token}\""
            ),
        )
        .with_data(
            "confirm-required",
            json!({ "plan": plan, "token": token, "confirm": "yes" }),
        )
    }

    /// Escrita recusada porque a placa não tem backup em disco.
    pub fn backup_required(path: &str) -> Self {
        Self::new(
            -32002,
            format!(
                "a placa não tem backup em disco em {path}; rode backup.create antes de escrever"
            ),
        )
        .with_data("backup-required", json!({ "path": path }))
    }

    /// `backup.restore`/`keymap.apply` recusaram um arquivo de outra placa.
    pub fn identity_mismatch(expected: String, found: String, fields: String) -> Self {
        Self::new(
            -32003,
            format!("o backup é de {found} e a placa conectada é {expected}; campos: {fields}"),
        )
        .with_data(
            "identity-mismatch",
            json!({ "expected": expected, "found": found, "fields": fields }),
        )
    }

    /// Já existe uma sessão de escrita em andamento.
    pub fn busy(holder: &str) -> Self {
        Self::new(
            -32004,
            format!("outra escrita está em andamento ({holder}); tente de novo"),
        )
        .with_data("busy", json!({ "holder": holder }))
    }

    /// O dispositivo respondeu com erro (abertura, frame, divergência).
    pub fn device(message: impl Into<String>) -> Self {
        Self::new(-32005, message).with_data("device-error", json!({}))
    }

    /// Disco: backup ilegível, gravação recusada.
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(-32006, message).with_data("io", json!({}))
    }

    /// A placa pedida não está anexada (ou não é dirigível).
    pub fn no_device(message: impl Into<String>) -> Self {
        Self::new(-32007, message).with_data("no-device", json!({}))
    }

    /// A linha passou de [`MAX_LINE`]; a conexão será fechada.
    pub fn line_too_long(limit: usize) -> Self {
        Self::new(
            -32008,
            format!("linha maior que {limit} bytes; a conexão foi encerrada"),
        )
        .with_data("line-too-long", json!({ "limit": limit }))
    }

    /// O método existe mas não se aplica a esta placa/família.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(-32009, message).with_data("unsupported", json!({}))
    }

    /// A escrita trouxe `confirm`, mas o token não é o do plano.
    pub fn token_mismatch(method: &str, plan: Value) -> Self {
        Self::new(
            -32010,
            format!(
                "{method}: token de confirmação inválido; nada foi escrito. \
                 Peça o plano de novo e use o `token` devolvido"
            ),
        )
        .with_data("token-mismatch", json!({ "plan": plan }))
    }

    /// A placa aceitou o frame e o valor relido não é o escrito.
    pub fn verification_failed(
        method: &str,
        expected: impl Into<String>,
        found: impl Into<String>,
        extra: Value,
    ) -> Self {
        let expected = expected.into();
        let found = found.into();
        let mut data = json!({
            "method": method,
            "expected": expected,
            "found": found,
        });
        if let (Some(map), Some(extra)) = (data.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        Self::new(
            -32011,
            format!(
                "leitura de volta não confere em {method}: esperado {expected}, \
                 lido {found}; nada foi reenviado"
            ),
        )
        .with_data("verification-failed", data)
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

impl From<epomaker_ops::OpError> for RpcError {
    fn from(err: epomaker_ops::OpError) -> Self {
        match err {
            epomaker_ops::OpError::BackupMissing { path } => RpcError::backup_required(&path),
            // Endereço fora da grade é erro do pedido, não do dispositivo.
            epomaker_ops::OpError::Unaddressable { .. } => {
                RpcError::invalid_params(err.to_string())
            }
            other => RpcError::device(other.to_string()),
        }
    }
}

impl From<epomaker_backup::Error> for RpcError {
    fn from(err: epomaker_backup::Error) -> Self {
        RpcError::io(format!("backup: {err}"))
    }
}

/// Uma mensagem já enquadrada.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Value,
}

impl Request {
    /// `true` quando veio sem `id` (notificação): não se responde.
    pub fn is_notification(&self) -> bool {
        self.id.is_null()
    }
}

/// Resultado de se ler uma linha.
pub enum Frame {
    Request(Request),
    /// Linha vazia: ignore, não é erro.
    Blank,
    /// A linha não é JSON-RPC válida. `id` é o que deu para salvar.
    Invalid {
        id: Value,
        error: RpcError,
    },
    /// Passou do limite; o chamador deve responder e fechar.
    Oversized(RpcError),
    Eof,
}

/// Lê uma linha com teto de tamanho, drenando o resto até o `\n` quando
/// estoura (senão o excedente seria interpretado como a próxima requisição).
pub fn read_line_limited<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let mut overflow = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() && !overflow {
                return Ok(None);
            }
            break;
        }
        let newline = available.iter().position(|b| *b == b'\n');
        let take = newline.unwrap_or(available.len());
        if !overflow {
            if buf.len() + take > limit {
                overflow = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&available[..take]);
            }
        }
        let consumed = take + usize::from(newline.is_some());
        reader.consume(consumed);
        if newline.is_some() {
            break;
        }
    }
    if overflow {
        return Ok(Some(LINE_OVERFLOW.to_string()));
    }
    // `read_line` já validou UTF-8? Não: bytes crus. Uma linha binária é
    // recusada como parse error em vez de panicar.
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

/// Sentinela interna: linha estourou o teto. Nunca aparece numa resposta.
const LINE_OVERFLOW: &str = "\u{0}overflow";

pub fn line_overflowed(line: &str) -> bool {
    line == LINE_OVERFLOW
}

/// Transforma uma linha em [`Frame`].
pub fn parse_line(line: &str, limit: usize) -> Frame {
    let trimmed = line.trim();
    if line_overflowed(line) {
        return Frame::Oversized(RpcError::line_too_long(limit));
    }
    if trimmed.is_empty() {
        return Frame::Blank;
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(err) => {
            return Frame::Invalid {
                id: Value::Null,
                error: RpcError::parse(format!("JSON inválido: {err}")),
            }
        }
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    if !value.is_object() {
        return Frame::Invalid {
            id,
            error: RpcError::invalid_request("a mensagem tem de ser um objeto JSON"),
        };
    }
    if let Some(version) = value.get("jsonrpc") {
        if version != "2.0" {
            return Frame::Invalid {
                id,
                error: RpcError::invalid_request("jsonrpc tem de ser \"2.0\""),
            };
        }
    }
    let method = match value.get("method").and_then(Value::as_str) {
        Some(method) if !method.is_empty() => method.to_string(),
        _ => {
            return Frame::Invalid {
                id,
                error: RpcError::invalid_request("campo `method` ausente ou não textual"),
            }
        }
    };
    Frame::Request(Request {
        id,
        method,
        params: value.get("params").cloned().unwrap_or(Value::Null),
    })
}

/// Resposta JSON-RPC de sucesso.
pub fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Resposta JSON-RPC de erro.
pub fn failure(id: Value, error: &RpcError) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": error.to_value() })
}

/// Notificação de evento (mesmo formato de `method`/`params`, sem `id`).
pub fn event_notification(event: &str, data: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "watch.event",
        "params": { "event": event, "data": data },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_a_valid_request() {
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"ping","params":{}}"#;
        match parse_line(line, MAX_LINE) {
            Frame::Request(request) => {
                assert_eq!(request.id, json!(7));
                assert_eq!(request.method, "ping");
            }
            _ => panic!("deveria ser requisição"),
        }
    }

    #[test]
    fn rejects_broken_json_with_parse_error() {
        match parse_line("{nao é json", MAX_LINE) {
            Frame::Invalid { error, .. } => assert_eq!(error.code, -32700),
            _ => panic!("deveria ser parse error"),
        }
    }

    #[test]
    fn rejects_object_without_method() {
        match parse_line(r#"{"jsonrpc":"2.0","id":1}"#, MAX_LINE) {
            Frame::Invalid { error, .. } => assert_eq!(error.code, -32600),
            _ => panic!("deveria ser invalid request"),
        }
    }

    #[test]
    fn rejects_wrong_version() {
        match parse_line(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#, MAX_LINE) {
            Frame::Invalid { error, .. } => assert_eq!(error.code, -32600),
            _ => panic!("deveria ser invalid request"),
        }
    }

    #[test]
    fn notification_has_null_id() {
        match parse_line(r#"{"jsonrpc":"2.0","method":"ping"}"#, MAX_LINE) {
            Frame::Request(request) => assert!(request.is_notification()),
            _ => panic!("deveria ser requisição"),
        }
    }

    #[test]
    fn reads_one_line_and_stops_at_newline() {
        let mut cursor = Cursor::new(b"abc\ndef\n".to_vec());
        assert_eq!(read_line_limited(&mut cursor, 16).unwrap().unwrap(), "abc");
        assert_eq!(read_line_limited(&mut cursor, 16).unwrap().unwrap(), "def");
        assert!(read_line_limited(&mut cursor, 16).unwrap().is_none());
    }

    #[test]
    fn oversized_line_is_drained_not_reinterpreted() {
        let mut cursor = Cursor::new(b"aaaaaaaaaaaaaaaa\nnext\n".to_vec());
        let line = read_line_limited(&mut cursor, 8).unwrap().unwrap();
        assert!(line_overflowed(&line));
        let next = read_line_limited(&mut cursor, 8).unwrap().unwrap();
        assert_eq!(next, "next");
    }

    #[test]
    fn error_carries_kind_and_extra_data() {
        let error = RpcError::confirm_required("keymap.apply", json!({ "opcodes": ["0x13"] }));
        let value = error.to_value();
        assert_eq!(value["code"], json!(-32001));
        assert_eq!(value["data"]["kind"], json!("confirm-required"));
        assert_eq!(value["data"]["plan"]["opcodes"][0], json!("0x13"));
    }
}
