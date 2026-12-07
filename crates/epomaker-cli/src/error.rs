//! Erros da camada de comando de escrita.
//!
//! Cada variante diz se algo chegou ao teclado: as recusas (sem backup, placa
//! diferente, uso errado) acontecem antes de qualquer frame.

#[derive(Debug)]
pub enum CliError {
    Usage(String),

    Io {
        path: String,
        reason: String,
    },

    Backup(epomaker_backup::Error),

    Ops(epomaker_ops::OpError),

    Hw(epomaker_hw::HwError),

    NoBackupForBoard {
        path: String,
    },

    IdentityMismatch {
        expected: String,
        found: String,
        fields: String,
    },

    NotRoyuan(String),

    FamilyAmbiguous {
        candidates: String,
    },

    FamilyMismatch {
        requested: String,
        detected: String,
    },
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Usage(text) => write!(f, "{text}"),
            CliError::Io { path, reason } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.io_at", a0 = path, a1 = reason)
            ),
            CliError::Backup(error) => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.invalid_backup", a0 = error)
            ),
            CliError::Ops(error) => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.operation_refused", a0 = error)
            ),
            CliError::Hw(error) => {
                write!(f, "{}", rust_i18n::t!("cli.error.hardware", a0 = error))
            }
            CliError::NoBackupForBoard { path } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.there_is_no_on_disk_backup", a0 = path)
            ),
            CliError::IdentityMismatch {
                expected,
                found,
                fields,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.error.this_backup_is_from_but_the",
                    a0 = found,
                    a1 = expected,
                    a2 = fields
                )
            ),
            CliError::NotRoyuan(text) => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.speaks_neither_royuan_yc500_nor_gen2", a0 = text)
            ),
            CliError::FamilyAmbiguous { candidates } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.the_board_resolves_to_more_than", a0 = candidates)
            ),
            CliError::FamilyMismatch {
                requested,
                detected,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.error.family_does_not_match_the_one",
                    a0 = requested,
                    a1 = detected
                )
            ),
        }
    }
}

impl std::error::Error for CliError {}

impl From<epomaker_backup::Error> for CliError {
    fn from(error: epomaker_backup::Error) -> Self {
        CliError::Backup(error)
    }
}

impl From<epomaker_ops::OpError> for CliError {
    fn from(error: epomaker_ops::OpError) -> Self {
        CliError::Ops(error)
    }
}

impl From<epomaker_hw::HwError> for CliError {
    fn from(error: epomaker_hw::HwError) -> Self {
        CliError::Hw(error)
    }
}

impl CliError {
    pub fn io(path: &std::path::Path, err: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            reason: err.to_string(),
        }
    }
}
