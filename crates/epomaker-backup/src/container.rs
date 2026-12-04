//! O arquivo em si: enquadramento em texto, hash global e despacho por schema.
//!
//! Um backup é **texto puro**, sem nada específico de plataforma:
//!
//! ```text
//! EPOMAKER-BACKUP 1
//! {
//!   "schema_version": 1,
//!   ...
//! }
//! SHA256 3f7c…(64 dígitos)
//! ```
//!
//! Três decisões e o motivo de cada uma:
//!
//! * **Texto, não binário.** Um backup precisa ser revisável: `git diff` entre
//!   dois arquivos mostra qual slot mudou, e o revisor vê `"04000000"` no lugar
//!   de um deslocamento opaco. O rodapé com hash é o que compensa perder
//!   compactação.
//! * **Rodapé, não cabeçalho com tamanho.** O hash cobre o corpo exatamente, e
//!   qualquer corte — no meio do JSON, no meio do hash — deixa a última linha
//!   sem `SHA256 ` ou com menos de 64 dígitos. É o que permite separar
//!   "truncado" de "corrompido".
//! * **Versão na primeira linha *e* no corpo.** A linha é o que o leitor vê
//!   antes de parsear nada; o campo `schema_version` é o que sobrevive a um
//!   copiar/colar de trecho. Divergência entre os dois é corrupção, não
//!   migração.
//!
//! A migração só avança: um arquivo v0 é lido e convertido em memória para v1;
//! um arquivo de versão maior que [`SCHEMA_VERSION`] é recusado, nunca
//! "interpretado por aproximação".

use crate::error::{Error, Result};
use crate::hash::sha256_hex;
use crate::migrate;
use crate::model::{BackupFile, SCHEMA_VERSION};

/// Primeira palavra da primeira linha.
pub const MAGIC: &str = "EPOMAKER-BACKUP";
/// Prefixo da última linha.
pub const HASH_PREFIX: &str = "SHA256 ";

/// Enquadra um corpo já serializado com a versão e o hash corretos.
///
/// Público porque é o que os geradores de fixture usam para montar arquivos de
/// versões antigas, que este crate lê mas não escreve.
pub fn frame(version: u16, body: &str) -> String {
    let hash = sha256_hex(body.as_bytes());
    format!("{MAGIC} {version}\n{body}\n{HASH_PREFIX}{hash}\n")
}

/// Serializa e sela um backup: recalcula os hashes de seção e o do arquivo.
pub fn encode(file: &BackupFile) -> Result<String> {
    let sealed = file.clone().normalized().sealed()?;
    let body = serde_json::to_string_pretty(&sealed)?;
    Ok(frame(SCHEMA_VERSION, &body))
}

/// O que a leitura encontrou além do conteúdo: versão de origem e seções
/// opcionais que o arquivo não capturava.
///
/// Ausência de uma seção opcional **não é erro**: é o arquivo da geração
/// anterior. O relatório existe para o chamador poder dizer "este backup não
/// tem ajuste magnético capturado" em vez de exibir um vazio que parece zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeReport {
    /// Schema do arquivo lido (o de origem, antes da migração).
    pub schema: u16,
    /// `Some(origem)` quando a leitura migrou um arquivo anterior.
    pub migrated_from: Option<u16>,
    /// Seções opcionais ausentes no arquivo, na ordem de
    /// [`crate::model::OPTIONAL_SECTIONS`].
    pub absent_optional_sections: Vec<&'static str>,
}

impl DecodeReport {
    /// `true` quando o arquivo é da geração que não gravava nenhuma seção
    /// opcional (todo `.epbak` anterior a elas).
    pub fn is_legacy_generation(&self) -> bool {
        self.absent_optional_sections.len() == crate::model::OPTIONAL_SECTIONS.len()
    }
}

/// Lê um backup de texto, aplicando a migração que o schema exigir.
pub fn decode(text: &str) -> Result<BackupFile> {
    decode_with_report(text).map(|(file, _)| file)
}

/// Igual a [`decode`], devolvendo também o diagnóstico da leitura.
pub fn decode_with_report(text: &str) -> Result<(BackupFile, DecodeReport)> {
    let (version, body) = split(text)?;
    if version > SCHEMA_VERSION {
        return Err(Error::UnsupportedSchema {
            found: version,
            current: SCHEMA_VERSION,
        });
    }
    match version {
        0 => {
            let (file, _migration) = migrate::decode_v0(body)?;
            let report = DecodeReport {
                schema: version,
                migrated_from: Some(version),
                absent_optional_sections: file.missing_optional_sections(),
            };
            Ok((file, report))
        }
        1 => {
            let file: BackupFile = serde_json::from_str(body)?;
            if file.schema_version != version {
                return Err(Error::Corrupt {
                    what: "schema_version",
                    detail: format!("cabeçalho diz {version}, corpo diz {}", file.schema_version),
                });
            }
            file.verify_integrity()?;
            file.validate()?;
            let report = DecodeReport {
                schema: version,
                migrated_from: None,
                absent_optional_sections: file.missing_optional_sections(),
            };
            Ok((file, report))
        }
        other => Err(Error::Corrupt {
            what: "schema",
            detail: format!("schema {other} reconhecido mas sem leitor"),
        }),
    }
}

/// Lê um backup de bytes UTF-8.
pub fn decode_bytes(bytes: &[u8]) -> Result<BackupFile> {
    let text = std::str::from_utf8(bytes).map_err(|err| Error::Corrupt {
        what: "codificação",
        detail: format!("o arquivo não é UTF-8: {err}"),
    })?;
    decode(text)
}

/// Serializa um backup para bytes UTF-8 (o que se grava em disco).
pub fn encode_bytes(file: &BackupFile) -> Result<Vec<u8>> {
    Ok(encode(file)?.into_bytes())
}

/// Separa cabeçalho, corpo e rodapé, e confere o hash global.
fn split(text: &str) -> Result<(u16, &str)> {
    let header_end = text.find('\n').ok_or(Error::Truncated {
        stage: "cabeçalho",
        detail: "o arquivo tem uma linha só".to_string(),
    })?;
    let header = text[..header_end].trim_end_matches('\r');
    let mut parts = header.split_ascii_whitespace();
    if parts.next() != Some(MAGIC) {
        return Err(Error::NotBackup);
    }
    let version_text = parts.next().ok_or(Error::Truncated {
        stage: "cabeçalho",
        detail: format!("`{MAGIC}` sem número de schema"),
    })?;
    let version: u16 = version_text.parse().map_err(|_| Error::Corrupt {
        what: "cabeçalho",
        detail: format!("`{version_text}` não é um número de schema"),
    })?;
    if parts.next().is_some() {
        return Err(Error::Corrupt {
            what: "cabeçalho",
            detail: format!("campos sobrando na linha `{header}`"),
        });
    }

    let rest = &text[header_end + 1..];
    let without_final_newline = rest.strip_suffix('\n').ok_or(Error::Truncated {
        stage: "rodapé",
        detail: "o arquivo não termina em quebra de linha (corte no meio do hash?)".to_string(),
    })?;
    let trailer_start = without_final_newline.rfind('\n').ok_or(Error::Truncated {
        stage: "corpo",
        detail: "não há corpo entre cabeçalho e rodapé".to_string(),
    })?;
    let trailer = without_final_newline[trailer_start + 1..].trim_end_matches('\r');
    let body = &without_final_newline[..trailer_start];

    let stored = trailer.strip_prefix(HASH_PREFIX).ok_or(Error::Truncated {
        stage: "rodapé",
        detail: format!("última linha não é `{HASH_PREFIX}<64 hex>`: `{trailer}`"),
    })?;
    if stored.len() != 64 || !stored.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Truncated {
            stage: "rodapé",
            detail: format!("hash com {} dígitos, esperados 64", stored.len()),
        });
    }
    let computed = sha256_hex(body.as_bytes());
    if !computed.eq_ignore_ascii_case(stored) {
        return Err(Error::FileHashMismatch {
            expected: stored.to_ascii_lowercase(),
            found: computed,
        });
    }
    if body.trim().is_empty() {
        return Err(Error::Truncated {
            stage: "corpo",
            detail: "corpo vazio".to_string(),
        });
    }
    Ok((version, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceIdentity, ProtocolVariant};
    use crate::slot::Slot;

    fn tiny() -> BackupFile {
        let mut file = BackupFile::new(DeviceIdentity::new(
            0x3151,
            0x5038,
            "EPOMAKER HE108",
            ProtocolVariant::RoyuanYc500,
        ))
        .with_timestamp(1_700_000_000);
        file.set_slot(0, crate::model::LayerKind::Base, 0, Slot::from_hid(0x04))
            .unwrap();
        file
    }

    #[test]
    fn encode_then_decode_keeps_content_and_hashes() {
        let text = encode(&tiny()).unwrap();
        let back = decode(&text).unwrap();
        assert!(back.same_content(&tiny()));
        back.verify_integrity().unwrap();
        assert_eq!(encode(&back).unwrap(), text);
    }

    #[test]
    fn frame_is_hash_over_exact_body_bytes() {
        let text = frame(1, "{}");
        let expected = sha256_hex(b"{}");
        assert_eq!(
            text,
            format!("EPOMAKER-BACKUP 1\n{{}}\nSHA256 {expected}\n")
        );
    }

    #[test]
    fn header_without_magic_is_not_a_backup() {
        assert!(matches!(
            decode("hello\n{}\nSHA256 x\n"),
            Err(Error::NotBackup)
        ));
    }
}
