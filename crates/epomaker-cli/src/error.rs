//! Erros da camada de comando de escrita.
//!
//! Cada variante diz se algo chegou ao teclado: as recusas (sem backup, placa
//! diferente, uso errado) acontecem antes de qualquer frame.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),

    #[error("io em {path}: {reason}")]
    Io { path: String, reason: String },

    #[error("backup inválido: {0}")]
    Backup(#[from] epomaker_backup::Error),

    #[error("operação recusada: {0}")]
    Ops(#[from] epomaker_ops::OpError),

    #[error("hardware: {0}")]
    Hw(#[from] epomaker_hw::HwError),

    #[error(
        "não há backup em disco para esta placa em {path}; rode `epomaker backup` antes de escrever"
    )]
    NoBackupForBoard { path: String },

    #[error(
        "este backup é de {found}, mas a placa conectada é {expected} (diferença em {fields}); restore recusado, nada foi escrito"
    )]
    IdentityMismatch {
        expected: String,
        found: String,
        fields: String,
    },

    #[error("{0} não fala ROYUAN yc500/gen2; este caminho de escrita não a dirige")]
    NotRoyuan(String),
}

impl CliError {
    pub fn io(path: &std::path::Path, err: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            reason: err.to_string(),
        }
    }
}
