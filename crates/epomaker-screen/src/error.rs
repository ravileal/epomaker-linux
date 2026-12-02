//! Erros da captura de tela.

use std::time::Duration;

/// Falhas possíveis ao capturar a tela ou montar um frame.
#[derive(Debug, thiserror::Error)]
pub enum ScreenError {
    /// O portal XDG não respondeu, recusou a sessão ou não entregou stream.
    #[error("xdg-desktop-portal ScreenCast: {0}")]
    Portal(String),

    /// A conexão X11 ou a requisição de imagem falhou.
    #[error("X11: {0}")]
    X11(String),

    /// O portal existia mas falhou e o X11 também não conseguiu capturar.
    #[error("nenhum backend funcionou (portal: {portal}; X11: {x11})")]
    AllBackends {
        /// Motivo da falha do portal.
        portal: String,
        /// Motivo da falha do X11.
        x11: String,
    },

    /// O índice de monitor pedido não existe na sessão atual.
    #[error("monitor {requested} não existe (captura viu {available} monitor(es))")]
    MonitorOutOfRange {
        /// Índice pedido.
        requested: usize,
        /// Quantidade disponível.
        available: usize,
    },

    /// O buffer devolvido pelo backend não forma uma imagem coerente.
    #[error("frame inválido: {0}")]
    InvalidFrame(String),

    /// Nenhum frame chegou dentro do prazo (portal sem damage, por exemplo).
    #[error("nenhum frame recebido em {0:?}")]
    Timeout(Duration),
}
