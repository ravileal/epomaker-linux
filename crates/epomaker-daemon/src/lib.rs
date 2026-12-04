//! # epomaker-daemon
//!
//! O serviço local do EPOMAKER: um socket Unix, JSON-RPC 2.0 por linha, e a
//! invariante de escrita reversível do `epomaker-ops` por trás de cada método
//! que toca o teclado.
//!
//! Sem listener de rede, sem TLS, sem autenticação e sem interface web: o
//! transporte é o socket `0600` em `$XDG_RUNTIME_DIR/epomaker/`, e quem pode
//! abri-lo é quem já poderia abrir `/dev/hidraw`.
//!
//! A separação de camadas é deliberada:
//!
//! * [`rpc`] — enquadramento, códigos de erro, limite de linha;
//! * [`socket`] — vida do socket (instância viva, órfão, `0600`, pid);
//! * [`service`] — métodos, mutex de escrita, barramento de eventos;
//! * [`source`] — de onde vêm os teclados (HID real ou simulador de teste);
//! * [`backup_store`] — arquivo versionado, diff semântico, plano de escrita.
//!
//! Qualquer camada roda em teste sem hardware: o simulador é injetado por
//! trait, não por `cfg`.

pub mod backup_store;
pub mod board;
pub mod input;
pub mod mouse;
pub mod music;
pub mod royuan_api;
pub mod rpc;
pub mod screen;
pub mod service;
pub mod simwire;
pub mod socket;
pub mod source;
pub mod system;
pub mod wire;

pub use board::Board;
pub use rpc::RpcError;
pub use service::{Config, Daemon, METHODS};
pub use socket::{Socket, StartupError};
pub use source::{RealSource, SimSource, Source};

/// Versão do binário, a mesma que `version` informa.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Log do servidor vai para stderr; stdout nunca é usado, para o processo
/// poder ser embutido por quem o lançou.
pub fn log(message: &str) {
    eprintln!("epomakerd: {message}");
}

/// Todos os métodos, incluindo o de assinatura, na ordem do README.
pub fn method_list() -> Vec<&'static str> {
    let mut methods: Vec<&'static str> = METHODS.to_vec();
    methods.push(service::WATCH_METHOD);
    methods
}
