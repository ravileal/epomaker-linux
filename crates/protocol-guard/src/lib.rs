//! Guarda de fonte: nenhum crate de codec pode expor caminho de envio para um
//! opcode da blocklist. O teste real vive em `tests/no_brick_paths.rs`.
//!
//! Este crate não tem código de produção de propósito: ele só existe para que
//! `cargo test -p protocol-guard` leia os fontes dos codecs e falhe se uma
//! chamada de transporte voltar a referenciar bootloader, erase, flash, reset
//! de fábrica ou reset de MCU.

#![forbid(unsafe_code)]
