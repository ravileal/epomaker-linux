//! SHA-256 em hexadecimal e a serialização canônica usada pelos hashes.
//!
//! Todo hash deste formato cobre os **bytes JSON compactos** de uma seção
//! (`serde_json::to_vec`, sem espaços, chaves de mapa em ordem alfabética). A
//! escolha importa: o corpo do arquivo é JSON *pretty* para ser legível e
//! revisável em diff de git, mas o hash nunca depende da indentação — reindentar
//! um backup à mão não invalida a integridade, mudar um valor invalida.

use sha2::{Digest, Sha256};

/// SHA-256 dos bytes, em hexadecimal minúsculo de 64 dígitos.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0x0F));
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        _ => (b'a' + nibble - 10) as char,
    }
}

/// Bytes para hexadecimal maiúsculo (slots e blobs de macro).
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(byte >> 4).to_ascii_uppercase());
        out.push(hex_digit(byte & 0x0F).to_ascii_uppercase());
    }
    out
}

/// Hexadecimal (qualquer caixa) para bytes.
pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_value(pair[0])?;
        let lo = hex_value(pair[1])?;
        out.push(hi << 4 | lo);
    }
    Some(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// JSON compacto e determinístico de um valor — a entrada de todo hash.
pub(crate) fn canonical<T: serde::Serialize>(value: &T) -> crate::Result<Vec<u8>> {
    Ok(serde_json::to_vec(value)?)
}

/// Hash de uma seção: SHA-256 do JSON canônico.
pub(crate) fn section_hash<T: serde::Serialize>(value: &T) -> crate::Result<String> {
    Ok(sha256_hex(&canonical(value)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_published_vectors() {
        // FIPS 180-2, Apêndice B.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn hex_round_trips_and_rejects_odd_input() {
        assert_eq!(hex_encode(&[0x00, 0x0A, 0xFF]), "000AFF");
        assert_eq!(hex_decode("000aff"), Some(vec![0x00, 0x0A, 0xFF]));
        assert_eq!(hex_decode("000AF"), None);
        assert_eq!(hex_decode("00ZZ"), None);
    }

    #[test]
    fn canonical_json_ignores_key_order_and_whitespace() {
        let a: serde_json::Value = serde_json::from_str(r#"{"b": 1, "a": [2]}"#).unwrap();
        let b: serde_json::Value = serde_json::from_str("{\n  \"a\": [2],\n  \"b\": 1\n}").unwrap();
        assert_eq!(canonical(&a).unwrap(), canonical(&b).unwrap());
        assert_eq!(
            sha256_hex(&canonical(&a).unwrap()),
            sha256_hex(&canonical(&b).unwrap())
        );
    }
}
