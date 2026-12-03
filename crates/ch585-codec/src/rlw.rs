//! 睿联威 (RLW) — os dois opcodes que faltavam: dead band (`0x26`) e a recusa
//! explícita do bootloader (`0x0B`).
//!
//! Fonte: `re/vendor/hid-manager.pretty.js` (SDK do vendor). O pacote RLW é de
//! 63 bytes, sem checksum, com cabeçalho de 5 bytes (`ruilianwei-codec`
//! `frame.rs:1-24`). O frame é independente da casca de 64 bytes do CH585, por
//! isso este módulo devolve `[u8; 63]` cru em vez de [`crate::Frame`].
//!
//! ```text
//! [0]     comando (0x26)
//! [1]     sub-comando (0 = leitura, 1 = escrita)
//! [2..4]  página big-endian
//! [4]     comprimento do payload (0..58)
//! [5..]   payload (topo, fundo por tecla, 2 bytes cada)
//! ```
//!
//! ## Dead band (`0x26`)
//!
//! * leitura: `[0x26, 0]` — `hid-manager.pretty.js:1799-1827`
//!   (`readDeadBand`, matcher `e[0]===38 && e[1]===0`).
//! * escrita: `[0x26, 1, página hi, página lo, len, …58 B]` —
//!   `hid-manager.pretty.js:1828-1847` (`setDeadBand`).
//!
//! A leitura devolve páginas com o mesmo header; cada byte par é o topo e o
//! ímpar o fundo de uma tecla (`deadbandTop = a[2e]`,
//! `deadbandBottom = a[2e+1]`).
//!
//! ## Bootloader (`0x0B`) — recusado
//!
//! `enterBootloader` monta `[0x0B, 0, …]` de 63 bytes
//! (`hid-manager.pretty.js:1507-1513`; a constante `u = 11` está em `:657`).
//! É entrada de bootloader: a blocklist da onda vale sem exceção, então não há
//! builder nem caminho de envio. [`BOOTLOADER_OPCODE`] e [`REFUSED_REASON`]
//! existem só para o relatório e para o teste citarem o motivo.
//!
//! Status: dead band `IMPLEMENTADO NÃO TESTADO`; bootloader `RECUSADO`.

use crate::error::Error;

/// Tamanho de um pacote RLW (`new Uint8Array(63)`).
pub const PACKET_LEN: usize = 63;
/// Cabeçalho antes do payload.
pub const HEADER_LEN: usize = 5;
/// Payload máximo por pacote.
pub const MAX_PAYLOAD: usize = PACKET_LEN - HEADER_LEN; // 58

/// Comando de dead band (38 decimal).
pub const DEAD_BAND: u8 = 0x26;
/// Sub-comando de leitura (`n[1] = 0`).
pub const DEAD_BAND_READ: u8 = 0;
/// Sub-comando de escrita (`a[1] = 1`).
pub const DEAD_BAND_WRITE: u8 = 1;

/// Opcode de entrada no bootloader — **não** implementado.
pub const BOOTLOADER_OPCODE: u8 = 0x0B;
/// Motivo da recusa, para relatório e teste.
pub const REFUSED_REASON: &str =
    "0x0B entra no bootloader (hid-manager.pretty.js:1507-1513); blocklist da onda, sem caminho de envio";

/// `readDeadBand`: pede a página 0 do dead band.
///
/// O SDK usa `n[1] = 0` e coleta páginas até `(e[2]<<8|e[3]) == 4`, isto é
/// quatro páginas com 29 teclas cada (`hid-manager.pretty.js:1808`). O builder
/// só monta o pedido; a coleta é de quem tem o transporte.
pub fn dead_band_read() -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = DEAD_BAND;
    packet[1] = DEAD_BAND_READ;
    packet
}

/// `setDeadBand`: uma página de escrita do dead band.
///
/// Cada tecla são dois bytes (topo, fundo); o SDK manda 58 bytes por página
/// (`a[4] = 58`) e a última página com o resto (`hid-manager.pretty.js:1839`).
/// Página é u16 big-endian nos bytes 2 e 3.
pub fn dead_band_write(page: u16, payload: &[u8]) -> Result<[u8; PACKET_LEN], Error> {
    if payload.len() > MAX_PAYLOAD {
        return Err(Error::PayloadOverflow {
            got: payload.len(),
            max: MAX_PAYLOAD,
        });
    }
    let mut packet = [0u8; PACKET_LEN];
    packet[0] = DEAD_BAND;
    packet[1] = DEAD_BAND_WRITE;
    packet[2] = (page >> 8) as u8;
    packet[3] = page as u8;
    packet[4] = payload.len() as u8;
    packet[HEADER_LEN..HEADER_LEN + payload.len()].copy_from_slice(payload);
    Ok(packet)
}

/// Uma página de leitura de dead band: `(topo, fundo)` por tecla.
///
/// `parse_dead_band_page` exige o eco do header (`[0]=0x26`, `[1]=0`) e lê até
/// 29 pares, como `for (let e=0; e<29; e++)` (`hid-manager.pretty.js:1817`).
pub fn parse_dead_band_page(
    packet: &[u8],
) -> Result<(u16, Vec<(u8, u8)>), Error> {
    if packet.len() < HEADER_LEN {
        return Err(Error::BodyTooShort { got: packet.len() });
    }
    if packet[0] != DEAD_BAND || packet[1] != DEAD_BAND_READ {
        return Err(Error::UnexpectedOpcode {
            expected: DEAD_BAND,
            found: packet[0],
        });
    }
    let page = u16::from_be_bytes([packet[2], packet[3]]);
    let len = packet[4] as usize;
    let end = HEADER_LEN + len.min(MAX_PAYLOAD);
    let data = packet.get(HEADER_LEN..end).unwrap_or(&[]);
    let mut keys = Vec::with_capacity(len / 2);
    for pair in data.chunks_exact(2).take(29) {
        keys.push((pair[0], pair[1]));
    }
    Ok((page, keys))
}
