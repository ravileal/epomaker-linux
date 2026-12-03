//! Áudio A5 5A — a classe `commonAudio` do app (`51139f2c.js`).
//!
//! O frame **não** é o de 64 bytes com checksum do CH585: é um vetor do
//! tamanho do report (`deviceInfo.reportCount ?? 64`), sem checksum, com
//! header de dois bytes e terminador `0x16`.
//!
//! ```text
//! [0]      0xA5
//! [1]      0x5A
//! [2]      control
//! [3]      len  — 1 quando não há dado; senão data.length + 1
//! [4]      paramCode
//! [5..]    data
//! [5+len]  0x16
//! ```
//!
//! Fonte: `___encodeData` (`51139f2c.js`), decodificador `___decodeData` no
//! mesmo chunk, `whoAmI` (`control 17`, `param 255`) e `setVolume`
//! (`control 18`, `param 2`, 0..100).
//!
//! O `whoAmI` devolve o ID como u16 little-endian no offset **50** do buffer de
//! dados (`new DataView(r.buffer, …).getUint16(50, !0)`); [`id_u16`] reproduz
//! essa leitura sem inventar um leiaute de resposta.
//!
//! Status: `IMPLEMENTADO NÃO TESTADO`.

use crate::error::Error;

/// Header do frame de áudio.
pub const HEADER: [u8; 2] = [0xA5, 0x5A];
/// Terminador obrigatório.
pub const TERMINATOR: u8 = 0x16;
/// Tamanho do report (`deviceInfo.reportCount ?? 64`).
pub const FRAME_LEN: usize = 64;
/// Dados máximos: terminador em `5 + data.len()`, logo `data.len() <= 58`.
pub const MAX_DATA: usize = FRAME_LEN - 6;

/// `control` do `whoAmI` (17 decimal).
pub const CONTROL_WHO_AM_I: u8 = 17;
/// `paramCode` do `whoAmI` (255).
pub const PARAM_WHO_AM_I: u8 = 255;
/// `control` do `setVolume` (18 decimal).
pub const CONTROL_VOLUME: u8 = 18;
/// `paramCode` do `setVolume` (2).
pub const PARAM_VOLUME: u8 = 2;
/// Volume máximo que o vendor aceita (`Math.min(100, …)`).
pub const MAX_VOLUME: u8 = 100;

/// Um frame de áudio decodificado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioFrame {
    /// Byte 2.
    pub control: u8,
    /// Primeiro byte do bloco de dados (byte 4).
    pub param_code: u8,
    /// Bytes depois do `paramCode`.
    pub data: Vec<u8>,
}

/// Monta o frame cru de 64 bytes.
///
/// `len` é `data.len() + 1`, ou `1` quando `data` está vazio — exatamente a
/// conta do vendor (`a !== void 0 ? a : n === void 0 ? 1 : n.length + 1`).
/// O terminador vai em `5 + len`, então `data.len() <= 57`; o limite de
/// [`MAX_DATA`] é a folga até o byte 63.
pub fn encode(control: u8, param_code: u8, data: &[u8]) -> Result<[u8; FRAME_LEN], Error> {
    if data.len() > MAX_DATA {
        return Err(Error::PayloadOverflow {
            got: data.len(),
            max: MAX_DATA,
        });
    }
    let len = data.len() + 1;
    let mut frame = [0u8; FRAME_LEN];
    frame[0] = HEADER[0];
    frame[1] = HEADER[1];
    frame[2] = control;
    frame[3] = len as u8;
    frame[4] = param_code;
    frame[5..5 + data.len()].copy_from_slice(data);
    frame[4 + len] = TERMINATOR;
    Ok(frame)
}

/// `whoAmI`: `control 17`, `paramCode 255`, sem dado (`51139f2c.js`).
pub fn who_am_i() -> Result<[u8; FRAME_LEN], Error> {
    encode(CONTROL_WHO_AM_I, PARAM_WHO_AM_I, &[])
}

/// `setVolume`: `control 18`, `paramCode 2`, um byte 0..=100.
///
/// O vendor satura com `Math.max(0, Math.min(100, Math.round(t)))`; aqui
/// volume fora de 0..=100 é erro tipado, porque um clamp silencioso esconde o
/// valor que o chamador pediu.
pub fn set_volume(volume: u8) -> Result<[u8; FRAME_LEN], Error> {
    if volume > MAX_VOLUME {
        return Err(Error::ValueOutOfRange {
            field: "volume",
            value: i32::from(volume),
            min: 0,
            max: i32::from(MAX_VOLUME),
        });
    }
    encode(CONTROL_VOLUME, PARAM_VOLUME, &[volume])
}

/// Decodifica uma resposta de áudio.
///
/// Exige header, `len` coerente (`packet.len() >= len + 5`) e terminador em
/// `4 + len`, como `___decodeData` (`51139f2c.js`). O bloco de dados inclui o
/// `paramCode` no primeiro byte, por isso `data` é o resto.
pub fn decode(packet: &[u8]) -> Result<AudioFrame, Error> {
    if packet.len() < 5 || packet[0] != HEADER[0] || packet[1] != HEADER[1] {
        return Err(Error::Malformed("header A5 5A ausente"));
    }
    let len = packet[3] as usize;
    if len == 0 {
        return Err(Error::Malformed("len zero: o paramCode é obrigatório"));
    }
    if packet.len() < len + 5 {
        return Err(Error::BodyTooShort {
            got: packet.len(),
        });
    }
    let at = 4 + len;
    let found = packet[at];
    if found != TERMINATOR {
        return Err(Error::MissingTerminator {
            expected: TERMINATOR,
            at,
            found,
        });
    }
    let block = &packet[4..4 + len];
    let param_code = block[0];
    Ok(AudioFrame {
        control: packet[2],
        param_code,
        data: block[1..].to_vec(),
    })
}

/// ID do `whoAmI`: u16 little-endian no offset 50 do bloco de dados.
pub fn id_u16(data: &[u8]) -> Option<u16> {
    data.get(50..52)
        .map(|slice| u16::from_le_bytes([slice[0], slice[1]]))
}
