//! Prova de que cada linha do mapa existe no vendor, no byte citado.
//!
//! O `docs/PROTOCOL-MAP.md` cita `arquivo:linha@offset`; os chunks são
//! minificados numa linha só, então o offset é o localizador. Este teste abre
//! os arquivos do vendor e confere que o offset cai no começo do método. Um
//! offset que ande alguns bytes reprova: a evidência deixou de ser evidência.

use std::path::{Path, PathBuf};

fn vendor(name: &str) -> Vec<u8> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../re/vendor/app_v4/resources/app/dist/js")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn assert_at(file: &str, offset: usize, needle: &str) {
    let bytes = vendor(file);
    let end = offset + needle.len();
    assert!(
        end <= bytes.len(),
        "{file}: offset {offset} passa do fim ({} bytes)",
        bytes.len()
    );
    let found = std::str::from_utf8(&bytes[offset..end]).expect("trecho UTF-8");
    assert_eq!(
        found, needle,
        "{file}@{offset}: esperado {needle:?}, achei {found:?}"
    );
}

#[test]
fn the_base_chunk_offsets_are_the_ones_the_map_cites() {
    // SET/GET da classe CommonMsPan1080 (fde61d29.js, uma linha).
    assert_at("fde61d29.js", 11838, "reset=async(t=!0)=>{");
    assert_at("fde61d29.js", 7563, "setReportRate=async");
    assert_at("fde61d29.js", 7844, "setCurrentProfile=async");
    assert_at(
        "fde61d29.js",
        8910,
        "this.FEA_CMD_SET_KEYMATRIX,s[1]=e,s[2]=64",
    );
    assert_at("fde61d29.js", 9461, "_setMacro=async");
    assert_at(
        "fde61d29.js",
        8368,
        "this.FEA_CMD_MOUSE_SET_KEYMATRIX,o[1]=e",
    );
    assert_at("fde61d29.js", 5045, "setMouseOption0=async");
    assert_at("fde61d29.js", 7159, "setMouseOption1=async");
    assert_at("fde61d29.js", 11988, "setCountDown=async");
    assert_at("fde61d29.js", 10420, "_setGun=async");
    assert_at("fde61d29.js", 11446, "getUSBVersion=async");
    assert_at("fde61d29.js", 9175, "_getKeyMatrix=async");
    assert_at("fde61d29.js", 6006, "getMouseOption0=async");
    assert_at("fde61d29.js", 6821, "getMouseOption1=async");
    assert_at("fde61d29.js", 11186, "getGun=async");
    assert_at("fde61d29.js", 12152, "getDeviceIsBoot=async");
}

#[test]
fn the_variant_and_checksum_offsets_are_the_ones_the_docs_cite() {
    assert_at("700c063d.js", 184, "new Uint8Array([173])");
    assert_at("210f50c8.js", 169, "new Uint8Array(1)");
    assert_at("bf925499.js", 279, "(e.debounce===void 0?1:e.debounce)*2");
    let index = vendor("index.e985458e.js");
    // Offset de **byte**: este chunk não é ASCII, o índice de caractere difere.
    let offset = 1_782_402;
    let tail = std::str::from_utf8(&index[offset..offset + 200]).expect("UTF-8");
    assert!(
        tail.starts_with("___encodeCmd="),
        "___encodeCmd não está em index.e985458e.js@1782402: {tail:?}"
    );
    assert!(
        tail.contains("255-(n&255)"),
        "a regra Bit7 não está na janela do ___encodeCmd: {tail:?}"
    );
}
