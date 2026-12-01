//! # epomaker-acceptance
//!
//! Harness de aceitação de hardware: pega "achamos que funciona" e produz um
//! arquivo que diz exatamente o que foi lido, o que foi escrito, o que voltou e
//! quanto tempo levou — e que outra pessoa pode conferir sem acreditar em quem
//! o gerou.
//!
//! ```text
//! probe   enumera HID, resolve no catálogo, pergunta 0x8F (direto ou relay)
//! run     snapshot → backup → UMA escrita reversível → leitura de volta →
//!         restore → snapshot final → proof JSON   (sem --yes: plano e exit 2)
//! verify  relê um proof e confere a invariante (exit 0/1)
//! ```
//!
//! ## O que torna a prova uma prova
//!
//! * [`snapshot`] conta os GETs que **não** responderam; acima do limite, nada é
//!   escrito.
//! * [`audit::Audited`] registra cada frame que passa, então a lista de opcodes do
//!   proof é observada no fio, não digitada à mão.
//! * [`blocklist`] é explícita: reset, userpic e macro nunca aparecem, e
//!   [`proof::verify`] recusa prova que os contenha.
//! * [`run`] escreve **um** slot, com um valor derivado do que leu, e exige que o
//!   antes e o depois da imagem inteira sejam o mesmo SHA-256.
//!
//! ## Sem hardware
//!
//! Nada aqui depende de uma placa estar ligada: `--simulate` roda a sequência
//! completa contra [`epomaker_ops::SimulatedKeyboard`] e emite o mesmo formato de
//! proof com `"simulated": true`. O caminho de HID real fica em [`hidkey`], é
//! testado por frames (cabeçalho e checksum) e nunca é exercitado pelos testes.

pub mod audit;
pub mod blocklist;
pub mod board;
pub mod cli;
pub mod device;
pub mod hidkey;
pub mod identify;
pub mod probe;
pub mod proof;
pub mod run;
pub mod slot;
pub mod snapshot;

/// Versão do pacote, gravada em todo proof.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Deu certo.
pub const EXIT_OK: i32 = 0;
/// Falhou: sem hardware, identify mudo, proof inválido.
pub const EXIT_FAILED: i32 = 1;
/// Recusado: falta `--yes`.
pub const EXIT_REFUSED: i32 = 2;
/// Identidade ou variante de protocolo não resolvida.
pub const EXIT_UNRESOLVED: i32 = 3;
/// Gate de snapshot ou slot não endereçável.
pub const EXIT_GATE: i32 = 4;
/// Linha de comando inválida.
pub const EXIT_USAGE: i32 = 64;
