//! Macros: 256 bytes por macro, enviados em 5 páginas de 56 bytes.
//!
//! Leiaute de `buildMacroCommand` (`re/vendor/bundle.pretty.js:42198`):
//!
//! ```text
//! [setMacroCmd, macroId, page, len, last ? 1 : 0, 0, 0, 0, ...len bytes]
//! ```
//!
//! `setMacroCmd`/`getMacroCmd` são passados pelo gerenciador do mouse: para
//! `ch585-v2` são `{ setMacro: 3, getMacro: 131 }`
//! (`re/vendor/bundle.pretty.js:76017`), os mesmos `Gk.SET_MACRO`/`Kk.GET_MACRO`.
//! O comando de leitura é `[getMacroCmd, id, page, 0, 0, 0, 0]`
//! (`:42488`).
//!
//! Constantes de `sx` (`re/vendor/bundle.pretty.js:41896`): `END_MARKER = 1`,
//! `EMPTY_DATA = 0`, `MACRO_DATA_LENGTH = 256`, `MACRO_ID_MAX = 63`.

use crate::error::Error;
use crate::frame::Frame;
use crate::opcodes::Opcode;

/// Bytes úteis por página: `Math.ceil(t.length / 56)`
/// (`re/vendor/bundle.pretty.js:42302`).
pub const PAGE_PAYLOAD: usize = 56;

/// Tamanho de uma macro: `totalBytes: 256` (`:42220`).
pub const MACRO_BYTES: usize = 256;

/// Páginas por macro: `totalPages: 5` (`:42219`).
pub const PAGE_COUNT: u8 = 5;

/// Maior id de macro: `MACRO_ID_MAX = 63` (`:41896`).
pub const MACRO_ID_MAX: u8 = 63;

/// Marcador de última página: `END_MARKER = 1` (`:41896`).
pub const END_MARKER: u8 = 1;

fn check(id: u8, page: u8) -> Result<(), Error> {
    if id > MACRO_ID_MAX {
        return Err(Error::MacroIdOutOfRange(id));
    }
    if page >= PAGE_COUNT {
        return Err(Error::MacroPageOutOfRange(page));
    }
    Ok(())
}

/// Uma página de macro.
///
/// `[0x03, id, page, len, last, 0, 0, ck, ...até 56 bytes]` — o byte 7 é o
/// checksum, como em todo comando.
pub fn set_page(id: u8, page: u8, chunk: &[u8], last: bool) -> Result<Frame, Error> {
    check(id, page)?;
    if chunk.len() > PAGE_PAYLOAD {
        return Err(Error::BodyTooLong { got: chunk.len() });
    }
    // O vendor grava `o.length` em `r`, então `len` é o tamanho real do
    // pedaço, não 56 (última página costuma ser menor).
    let header = [
        id,
        page,
        chunk.len() as u8,
        if last { END_MARKER } else { 0 },
    ];
    Frame::with_body(Opcode::SetMacro, &header, chunk)
}

/// Todas as páginas de um blob de 256 bytes, na ordem em que o vendor envia
/// (`for (let r = 0; r < n; r++)`, `re/vendor/bundle.pretty.js:42300`).
pub fn set_blob(id: u8, blob: &[u8; MACRO_BYTES]) -> Result<Vec<Frame>, Error> {
    let mut out = Vec::with_capacity(PAGE_COUNT as usize);
    for page in 0..PAGE_COUNT {
        let start = page as usize * PAGE_PAYLOAD;
        let end = (start + PAGE_PAYLOAD).min(MACRO_BYTES);
        let last = page == PAGE_COUNT - 1;
        out.push(set_page(id, page, &blob[start..end], last)?);
    }
    Ok(out)
}

/// Leitura de uma página: `[0x83, id, page, 0, 0, 0, 0]` —
/// `re/vendor/bundle.pretty.js:42488`.
pub fn get_page(id: u8, page: u8) -> Result<Frame, Error> {
    check(id, page)?;
    Frame::command(Opcode::GetMacro, &[id, page])
}
