//! Bootloader/DFU é **recusa**, não pendência: este teste prova que nenhum
//! caminho de envio existe no crate.
//!
//! A decisão está em `docs/PROTOCOL-MAP.md` §6 (OTA / firmware / bootloader /
//! erase fora de escopo por decisão do usuário) e aparece tipada em
//! [`sonix_codec::BOOTLOADER_DFU`] e [`sonix_codec::bootloader_entry`]. O que
//! este arquivo acrescenta é a varredura: qualquer builder que aparecesse com
//! um byte de OTA (`0x80..=0x86` da tabela da família A,
//! `re/vendor/bundle.pretty.js:101427-101433`) quebraria o teste.
//!
//! A varredura é textual e conservadora: ela lê o primeiro argumento literal de
//! todo `WebFrame::new(`/`ControlFrame::new(` do crate. Argumento que é
//! constante nomeada não é julgado aqui (o valor dessas constantes é conferido
//! pelos goldens dos outros testes).

use std::path::{Path, PathBuf};

use sonix_codec::{
    bootloader_entry, InterfaceDescriptor, Profile, WebFrame, BOOTLOADER_DFU, OTA_COMMAND_BYTES,
    UNSUPPORTED,
};

fn src_files() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("ler {}: {e}", dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    out.sort();
    assert!(out.len() > 10, "varredura vazia: {}", out.len());
    out
}

fn sources() -> Vec<(PathBuf, String)> {
    src_files()
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("ler {}: {e}", path.display()));
            // Só o código de produção conta: fixtures de `#[cfg(test)]` montam
            // frames de mentira e não são caminho de envio.
            (path, production_part(&text))
        })
        .collect()
}

/// Everything before the first `#[cfg(test)]` module.
fn production_part(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(at) = out.find("#[cfg(test)]") {
        out.truncate(at);
    }
    out
}

/// Primeiro argumento literal de todo `Frame::new(` do texto, se ele for um
/// número (decimal ou `0x…`), junto com a contagem de chamadas vistas.
fn literal_frame_commands(text: &str) -> (usize, Vec<(String, u8)>) {
    let mut out = Vec::new();
    let mut calls = 0usize;
    for needle in ["WebFrame::new(", "ControlFrame::new("] {
        let mut from = 0;
        while let Some(rel) = text[from..].find(needle) {
            let start = from + rel + needle.len();
            calls += 1;
            let mut depth = 1i32;
            let mut end = start;
            for (i, ch) in text[start..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = start + i;
                            break;
                        }
                    }
                    ',' if depth == 1 => {
                        end = start + i;
                        break;
                    }
                    _ => {}
                }
            }
            let arg = text[start..end].trim();
            let value = if let Some(hex) = arg.strip_prefix("0x") {
                u8::from_str_radix(hex, 16).ok()
            } else {
                arg.parse::<u8>().ok()
            };
            if let Some(value) = value {
                out.push((arg.to_string(), value));
            }
            from = start;
        }
    }
    (calls, out)
}

#[test]
fn no_builder_mounts_an_ota_or_bootloader_command_byte() {
    let mut calls = 0usize;
    let mut literals = 0usize;
    for (path, text) in sources() {
        let (file_calls, file_literals) = literal_frame_commands(&text);
        calls += file_calls;
        literals += file_literals.len();
        for (arg, value) in file_literals {
            assert!(
                !OTA_COMMAND_BYTES.contains(&value),
                "{} monta um frame com o byte de OTA {arg} ({value}) — bootloader é blocklist",
                path.display()
            );
        }
    }
    assert!(calls >= 5, "poucas chamadas de builder vistas: {calls}");
    // Builders de produção usam constantes nomeadas; literais são poucos.
    let _ = literals;
}

#[test]
fn no_function_in_the_crate_pretends_to_send_a_bootloader_frame() {
    // Só `bootloader_entry` pode ter "boot" no nome, e ele devolve erro.
    let mut seen = 0usize;
    for (path, text) in sources() {
        for line in text.lines() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with("pub fn ") {
                continue;
            }
            let lowered = line.to_ascii_lowercase();
            if lowered.contains("boot")
                || lowered.contains("dfu")
                || lowered.contains("ota_")
                || lowered.contains(" ota")
            {
                seen += 1;
                assert!(
                    lowered.contains("bootloader_entry"),
                    "{} declara {trimmed} — só bootloader_entry pode existir",
                    path.display()
                );
            }
        }
    }
    assert_eq!(seen, 1, "bootloader_entry é o único símbolo de bootloader");
}

#[test]
fn bootloader_is_refused_typed_and_points_at_the_map() {
    match bootloader_entry() {
        Err(sonix_codec::Error::Unsupported(why)) => {
            assert!(why.contains("PROTOCOL-MAP"), "motivo sem o mapa: {why}");
            assert!(why.contains("§6"), "motivo sem a seção: {why}");
        }
        other => panic!("esperado Unsupported, veio {other:?}"),
    }

    let entry = UNSUPPORTED
        .iter()
        .find(|entry| entry.command == BOOTLOADER_DFU.command)
        .expect("BOOTLOADER_DFU precisa estar em UNSUPPORTED");
    assert!(
        entry.evidence.iter().any(|source| source
            .contains("PROTOCOL-MAP.md §6 (\"Fora de escopo — decisão do usuário\")")),
        "evidência sem a seção §6 pelo título: {:?}",
        entry.evidence
    );
}

#[test]
fn both_profiles_declare_bootloader_unsupported() {
    assert!(!Profile::FeatureFf13.capabilities().bootloader);
    assert!(!Profile::WebAa55.capabilities().bootloader);
    // E a decisão não depende de PID: o resolve nem recebe um.
    let ff13 = sonix_codec::resolve(&[InterfaceDescriptor::new(3, 0xFF13, Some(64), Some(64), false)])
        .expect("resolve");
    assert!(!ff13.capabilities().bootloader);
    let web = sonix_codec::resolve(&[
        InterfaceDescriptor::new(2, 0xFF68, Some(64), Some(64), false),
        InterfaceDescriptor::new(3, 0xFF67, Some(64), Some(4104), true),
    ])
    .expect("resolve");
    assert!(!web.capabilities().bootloader);
}

#[test]
fn ota_bytes_are_documented_but_not_mounted() {
    assert_eq!(OTA_COMMAND_BYTES, [128, 129, 130, 131, 132, 133, 134]);
    // Um `WebFrame` manual com o byte de OTA nem chega a existir no crate: o
    // tipo é público, então o que se garante aqui é o contrário — nenhum
    // helper o monta. Sanidade do próprio scanner:
    let probe = "let f = WebFrame::new(130, 0, 0, &[], true);";
    assert_eq!(
        literal_frame_commands(probe),
        (1, vec![("130".to_string(), 130)])
    );
    assert!(OTA_COMMAND_BYTES.contains(&130));
    let clean = "let f = WebFrame::new(WEB_CMD_CLOCK, 0, 0, &[], true);";
    assert_eq!(literal_frame_commands(clean), (1, vec![]));
    let _ = WebFrame::new(0x23, 1, 0, &[], true).expect("frame de LED é permitido");
}
