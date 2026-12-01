//! Tipo de eixo (switch) por tecla — comando `0x25`.
//!
//! Evidência: `bundle.pretty.js` 106674-106750 (`rlw_switch_list`,
//! `rlw_switch_read`, `rlw_switch_write_page*`). Sub-comandos: `[1]=0` lista
//! de eixos suportados, `[1]=1` escrita de página, `[1]=2` leitura de página.

use crate::frame::{Command, Error, Packet, MAX_PAYLOAD};

/// `[1] = 0` — lista de eixos suportados (2 bytes de contagem + IDs).
pub const SUB_LIST: u8 = 0;
/// `[1] = 1` — escrita de página.
pub const SUB_WRITE: u8 = 1;
/// `[1] = 2` — leitura de página.
pub const SUB_READ: u8 = 2;

/// Tabela completa de eixos (`new Uint8Array(132)` em 106730).
pub const TABLE_LEN: usize = 132;
/// Bytes de dados por página (`Math.ceil(132/58) = 3` páginas).
pub const PAGE_BYTES: usize = 58;
/// Páginas necessárias para a tabela inteira.
pub const PAGES: usize = 3;

/// Pacote da lista de eixos suportados (`[1]=0`).
pub fn list_request() -> Packet {
    Packet::new(Command::Shaft, SUB_LIST)
}

/// Pacote de leitura de página (`[1]=2`).
pub fn read_request(page: u16) -> Packet {
    let mut p = Packet::new(Command::Shaft, SUB_READ);
    p.set_page(page);
    p
}

/// Pacote de escrita de página (`[1]=1`, dados em `[5..]`).
pub fn write_page(page: u16, data: &[u8]) -> Result<Packet, Error> {
    if data.len() > MAX_PAYLOAD {
        return Err(Error::PayloadTooLong {
            max: MAX_PAYLOAD,
            got: data.len(),
        });
    }
    let mut p = Packet::new(Command::Shaft, SUB_WRITE);
    p.set_page(page);
    p.write_payload(data)?;
    Ok(p)
}

/// Pacotes que escrevem a tabela de 132 bytes inteira (3 páginas de 58).
pub fn write_all(table: &[u8; TABLE_LEN]) -> Result<Vec<Packet>, Error> {
    let mut packets = Vec::with_capacity(PAGES);
    for page in 0..PAGES {
        let start = page * PAGE_BYTES;
        let end = core::cmp::min(start + PAGE_BYTES, TABLE_LEN);
        packets.push(write_page(page as u16, &table[start..end])?);
    }
    Ok(packets)
}

/// Interpreta a resposta da lista de eixos.
///
/// Reproduz 106686-106694: `r = [4]`, contagem em `[5..7]` (big-endian) e IDs
/// a partir de `[7]`, descartando zeros.
pub fn decode_list(payload: &[u8]) -> Result<Vec<u8>, Error> {
    if payload.len() < 2 {
        return Err(Error::BufferTooShort {
            need: 2,
            got: payload.len(),
        });
    }
    let declared = payload.len();
    let count = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let available = declared.saturating_sub(2);
    let usable = core::cmp::min(count, available);
    let mut ids = Vec::with_capacity(usable);
    for i in 0..usable {
        let id = payload[2 + i];
        if id > 0 {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Interpreta uma página de leitura da tabela de eixos.
///
/// Retorna os bytes já posicionados em `out` (offset `page * 58`).
pub fn decode_page(page: u16, payload: &[u8], out: &mut [u8; TABLE_LEN]) -> usize {
    let offset = page as usize * PAGE_BYTES;
    let mut written = 0;
    for (i, &byte) in payload.iter().enumerate() {
        let target = offset + i;
        if target >= TABLE_LEN {
            break;
        }
        out[target] = byte;
        written += 1;
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_e_0x25_0x00() {
        let p = list_request();
        assert_eq!(p.as_slice()[..2], [0x25, 0x00]);
    }

    #[test]
    fn leitura_de_pagina_leva_indice_em_2_3() {
        let p = read_request(2);
        assert_eq!(p.as_slice()[..4], [0x25, 0x02, 0x00, 0x02]);
    }

    #[test]
    fn escrita_de_pagina_leva_comprimento_e_dados() {
        let data = [1u8, 2, 3, 4];
        let p = write_page(0, &data).unwrap();
        assert_eq!(p.as_slice()[..9], [0x25, 0x01, 0x00, 0x00, 0x04, 1, 2, 3, 4]);
    }

    #[test]
    fn tabela_inteira_em_tres_paginas() {
        let mut table = [0u8; TABLE_LEN];
        table[0] = 3;
        table[59] = 5;
        table[131] = 2;
        let packets = write_all(&table).unwrap();
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].len(), 58);
        assert_eq!(packets[1].len(), 58);
        assert_eq!(packets[2].len(), 16); // 132 - 116
        assert_eq!(packets[0].as_slice()[5], 3);
        assert_eq!(packets[1].as_slice()[5 + 1], 5);
        assert_eq!(packets[2].as_slice()[5 + 15], 2);
    }

    #[test]
    fn lista_decodifica_contagem_big_endian() {
        // payload: contagem=3 (0x0003) e IDs 1, 0, 5
        let payload = [0u8, 3, 1, 0, 5];
        let ids = decode_list(&payload).unwrap();
        assert_eq!(ids, vec![1, 5]);
    }

    #[test]
    fn decode_page_posiciona_pelo_offset() {
        let mut table = [0u8; TABLE_LEN];
        let payload = [9u8, 8, 7];
        let written = decode_page(2, &payload, &mut table);
        assert_eq!(written, 3);
        assert_eq!(&table[116..119], &[9, 8, 7]);
    }

    #[test]
    fn round_trip_escrita_leitura() {
        let mut table = [0u8; TABLE_LEN];
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = (i % 7) as u8;
        }
        let packets = write_all(&table).unwrap();
        let mut rebuilt = [0u8; TABLE_LEN];
        for p in &packets {
            let page = p.page();
            decode_page(page, p.payload(), &mut rebuilt);
        }
        assert_eq!(rebuilt, table);
    }
}
