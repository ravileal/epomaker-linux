//! Transporte 24G: os dois frames crus que faltavam (`0x77` e `0xFE`).
//!
//! Diferente de `F6`/`F7`/`FC` (que passam por [`crate::dongle::Dongle`] em
//! frames de 64 bytes com checksum), estes dois **não** usam a casca nem o
//! checksum: o vendor chama o transporte direto.
//!
//! | opcode | chamada do vendor | frame | evidência |
//! |---|---|---|---|
//! | `0x77` | `___write(new Uint8Array([119]))` | 1 byte, output report | `index.e985458e.js` `checkStatus` |
//! | `0xFE` | `___sendFeature(new Uint8Array([254, t]))` | 2 bytes, feature report | `index.e985458e.js` `___dongleNoticeSendLenByFe` |
//!
//! `0x77` acorda/polla o status no transporte Bluetooth (`CONNECT === "bt"`);
//! a resposta vem pelo caminho normal de leitura. `0xFE` anuncia ao dongle o
//! tamanho do bloco que vem logo depois.
//!
//! Nenhum dos dois é embrulhado em `___encodeCmd`, então **não** há checksum
//! `Bit7` e **não** há padding para 64: os arrays do vendor têm 1 e 2 bytes.
//!
//! Status: `IMPLEMENTADO NÃO TESTADO`.

/// Poll de status no transporte Bluetooth.
pub const STATUS_POLL_BT: u8 = 0x77;
/// Aviso de tamanho do bloco ao dongle.
pub const NOTICE_SEND_LEN: u8 = 0xFE;

/// `checkStatus` no modo BT: escrita crua de um byte.
pub fn status_poll_bt() -> [u8; 1] {
    [STATUS_POLL_BT]
}

/// `___dongleNoticeSendLenByFe(t)`: `[0xFE, tamanho]`, sem checksum.
pub fn notice_send_len(len: u8) -> [u8; 2] {
    [NOTICE_SEND_LEN, len]
}
