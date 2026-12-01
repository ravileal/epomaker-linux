//! Falhas do orquestrador.
//!
//! Toda variante diz *o que* foi tocado e *quanto* já tinha acontecido no
//! dispositivo, porque o chamador precisa saber se pode simplesmente repetir a
//! operação ou se o teclado ficou num estado intermediário.

use thiserror::Error;

/// Tudo que pode dar errado antes, durante ou depois de uma escrita.
#[derive(Debug, Error)]
pub enum OpError {
    // ---------------------------------------------------------------- variante
    #[error(
        "variante ambígua para {command}: {candidates} — fixe a placa antes de escrever; nada foi escrito"
    )]
    AmbiguousVariant {
        command: String,
        candidates: String,
    },

    #[error("escopo de protocolo desconhecido: {0}; nada foi escrito")]
    UnknownVariant(String),

    #[error("{command} não existe no escopo {scope}; nada foi escrito")]
    UnknownCommand { scope: String, command: String },

    #[error("as tabelas de {scope} não batem com royuan-codec em {detail}; nada foi escrito")]
    OpcodeDivergence { scope: String, detail: String },

    #[error(
        "perfil fala {profile} mas o teclado fala {device} em {op} \
         (opcode {profile_op:#04x} contra {device_op:#04x}); nada foi escrito"
    )]
    WrongFamily {
        op: &'static str,
        profile: String,
        profile_op: u8,
        device: String,
        device_op: u8,
    },

    // ------------------------------------------------------------------ backup
    #[error("backup obrigatório ausente: {path} não existe; nada foi escrito")]
    BackupMissing { path: String },

    #[error("backup ilegível em {path}: {reason}; nada foi escrito")]
    BackupUnreadable { path: String, reason: String },

    #[error(
        "o arquivo {path} não é o backup em memória (digest {on_disk:#018x} contra {in_memory:#018x}); nada foi escrito"
    )]
    BackupDiffers {
        path: String,
        on_disk: u64,
        in_memory: u64,
    },

    #[error(
        "backup desatualizado: o teclado já difere do backup e do alvo em {region}; recapture antes de escrever"
    )]
    BackupStale { region: String },

    // ------------------------------------------------------------------ leitura
    #[error("leitura curta em {region}: {got} bytes, esperado {expected}")]
    ShortRead {
        region: String,
        got: usize,
        expected: usize,
    },

    #[error("leitura falhou em {region}: {reason}")]
    ReadFailed { region: String, reason: String },

    #[error("escrita falhou em {region}: {reason}")]
    WriteFailed { region: String, reason: String },

    #[error("{region} não é endereçável nesta família: {reason}")]
    Unaddressable { region: String, reason: String },

    // --------------------------------------------------------------- resultado
    #[error(
        "leitura de volta divergiu em {divergences}; restore automático \
         (desfez {writes_undone} escrita(s), restaurado={restored})"
    )]
    Diverged {
        divergences: String,
        restored: bool,
        writes_undone: usize,
        restore_error: Option<String>,
    },

    #[error("restauração falhou em {region}: {reason}")]
    RestoreFailed { region: String, reason: String },

    #[error("{0}")]
    Transport(String),

    #[error("io em {path}: {reason}")]
    Io { path: String, reason: String },

    #[error("json: {0}")]
    Json(String),

    // --------------------------------------------------------------- regiões
    #[error("a região {region} não é suportada nesta família: {reason}")]
    UnsupportedRegion { region: String, reason: String },

    #[error(
        "o backup cobre [{backup}] mas a placa {board} expõe outra grade: {detail}; \
         nada foi escrito"
    )]
    RegionSetMismatch {
        backup: String,
        board: String,
        detail: String,
    },
}
