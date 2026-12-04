//! Guarda contra caminho executável de brick.
//!
//! Regra do usuário: nada que possa deixar o teclado/mouse sem recuperação
//! pode existir como caminho de envio. Este teste lê os fontes de **todos os
//! crates de codec** (`crates/<codec>/src/**.rs`), encontra chamadas de
//! transporte (`.send(`, `.execute(`, `set_feature_report(` etc.) e falha se o
//! argumento referenciar um opcode/constante da blocklist abaixo.
//!
//! Ele também examina o corpo de cada função: uma função que cite um símbolo
//! da blocklist e chame o transporte no mesmo corpo é um caminho de envio,
//! mesmo que o `send` receba uma variável local.
//!
//! ## Blocklist (docs/PROTOCOL-MAP.md §6 — "fora de escopo por decisão")
//!
//! | opcode | nome | por que não pode ser enviado |
//! |---|---|---|
//! | `0x7F` | `ENTER_BOOTLOADER` USB | entra no bootloader; um byte errado deixa a placa sem resposta |
//! | `0xF8` | `ENTER_BOOTLOADER` RF | idem, pelo caminho de rádio 2,4 GHz |
//! | `0xBA` | handshake de OTA | atualização de firmware: pode brickar se interrompida |
//! | `0x30` | `SET_OLEDBOOTLOADER` | entra no bootloader da tela do receptor |
//! | `0x31` | `SET_OLEDBOOTSTART` | inicia a gravação da flash da tela |
//! | `0x32` | `SETTFTFLASHDATA` | grava a flash da tela: página errada deixa a tela morta |
//! | `0xB0` | `GET_OLEDBOOTLOADER` | confirma entrada no bootloader da tela |
//! | `0xB1` | `GET_OLEDBOOTCHECKSUM` | checksum do firmware da tela |
//! | `0xB2` | `GETTFTFLASHDATA` | prepara a gravação da flash da tela |
//! | `0xAC` | `SET_FLASHCHIPERASSE` / clear de tela | apaga a flash do receptor |
//! | `0x2C` | erase / `SET_FLASHCHIPERASSE` | apaga o bloco de configuração |
//! | `0xD6` | `SET_WANGBA_RESET` | reset de fábrica: apaga a configuração |
//! | `0x02` | reset de MCU (por família) | a placa some no meio da escrita; **não** vale para `SET_PROFILE` do CH585 |
//! | `0x0B` | `BOOTLOADER_JUMP` (VIA) / `enterBootloader` (RLW) | salto para o bootloader |
//! | `0x09` | `ClearSetting` (OEM SDK) | restaura padrões de fábrica e apaga a configuração |
//!
//! A comparação por número sozinha é ambígua — `0x02` é `SET_PROFILE` no
//! CH585, `GET_KEYBOARD_VALUE` no VIA e `COMMIT` no Sonix. Por isso os números
//! sem nome só disparam quando aparecem como byte cru de frame no argumento;
//! `0x02` exige ainda uma palavra de reset no mesmo argumento. Nomes de
//! função/constante (`enter_bootloader`, `clear_setting`, `flash_erase`…)
//! disparam sempre.

use std::fs;
use std::path::{Path, PathBuf};

/// Crates cujo `src/` é auditado. São os codecs de família; CLIs e GUI não
/// montam protocolo e têm seus próprios testes.
const CODEC_CRATES: &[&str] = &[
    "ch585-codec",
    "pan1080-codec",
    "oemsdk-codec",
    "royuan-codec",
    "ruilianwei-codec",
    "sonix-codec",
    "via-codec",
];

struct Forbidden {
    opcode: u8,
    name: &'static str,
    reason: &'static str,
}

/// A blocklist, com o motivo de cada entrada. `0x02` é tratado à parte porque
/// o mesmo número é comando normal em três famílias (ver cabeçalho).
const FORBIDDEN: &[Forbidden] = &[
    Forbidden {
        opcode: 0x7F,
        name: "ENTER_BOOTLOADER_USB",
        reason: "bootloader USB: um byte errado deixa a placa sem resposta",
    },
    Forbidden {
        opcode: 0xF8,
        name: "ENTER_BOOTLOADER_RF",
        reason: "bootloader de RF: mesmo risco pelo rádio 2,4 GHz",
    },
    Forbidden {
        opcode: 0xBA,
        name: "OTA_0xBA",
        reason: "handshake de OTA: firmware interrompido pode brickar",
    },
    Forbidden {
        opcode: 0x30,
        name: "SET_OLEDBOOTLOADER",
        reason: "entra no bootloader da tela do receptor",
    },
    Forbidden {
        opcode: 0x31,
        name: "SET_OLEDBOOTSTART",
        reason: "inicia a gravação da flash da tela",
    },
    Forbidden {
        opcode: 0x32,
        name: "SETTFTFLASHDATA",
        reason: "grava a flash da tela: página errada deixa a tela morta",
    },
    Forbidden {
        opcode: 0xB0,
        name: "GET_OLEDBOOTLOADER",
        reason: "confirma entrada no bootloader da tela",
    },
    Forbidden {
        opcode: 0xB1,
        name: "GET_OLEDBOOTCHECKSUM",
        reason: "checksum do firmware da tela",
    },
    Forbidden {
        opcode: 0xB2,
        name: "GETTFTFLASHDATA",
        reason: "prepara a gravação da flash da tela",
    },
    Forbidden {
        opcode: 0xAC,
        name: "SET_FLASHCHIPERASSE",
        reason: "erase do flash do receptor / clear de tela",
    },
    Forbidden {
        opcode: 0x2C,
        name: "FLASH_ERASE_0x2C",
        reason: "erase do bloco de configuração",
    },
    Forbidden {
        opcode: 0xD6,
        name: "SET_WANGBA_RESET",
        reason: "reset de fábrica: apaga a configuração",
    },
    Forbidden {
        opcode: 0x02,
        name: "MCU_RESET_0x02",
        reason: "reset de MCU (por família): a placa some no meio da escrita",
    },
    Forbidden {
        opcode: 0x0B,
        name: "BOOTLOADER_JUMP_0x0B",
        reason: "salto para o bootloader (VIA/RLW)",
    },
    Forbidden {
        opcode: 0x09,
        name: "CLEAR_SETTING_0x09",
        reason: "ClearSetting do OEM SDK: restaura padrões de fábrica",
    },
];

/// Nomes que, dentro do argumento de um envio, já são a própria blocklist.
const FORBIDDEN_TOKENS: &[&str] = &[
    "enter_bootloader",
    "bootloader", // pega BOOTLOADER_OPCODE, BootloaderJump e o builder do CH585
    "boot_usb",
    "boot_rf",
    "flash_chip_erase",
    "chip_erase",
    "flash_erase",
    "erase_flash",
    "factory_reset",
    "wangba_reset",
    "set_resert",
    "clear_setting",
    "clearsetting",
    "ota_0xba",
    "mcu_reset",
];

const CALLS: &[&str] = &[
    "send",
    "execute",
    "set_feature_report",
    "send_feature_report",
    "write_output_report",
];

#[test]
fn nenhum_crate_de_codec_envia_opcode_da_blocklist() {
    let files = codec_sources();
    assert!(
        files.len() >= 20,
        "esperava dezenas de fontes de codec, achei {} — o walker está quebrado",
        files.len()
    );

    let mut violations = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).expect("ler fonte");
        let code = sanitize(&source);
        let relative = display(file);

        for (at, call) in call_sites(&code) {
            let Some(args) = call_args(&code, at, call.len()) else {
                continue;
            };
            let refs = forbidden_refs(args);
            if !refs.is_empty() {
                violations.push(format!(
                    "{}:{}: `{}` referencia {} — {}",
                    relative,
                    line_of(&code, at),
                    squeeze(args),
                    refs.join(", "),
                    reason_for(&refs),
                ));
            }
        }

        for body in function_bodies(&code) {
            if call_sites(&body.body).is_empty() {
                continue;
            }
            let refs = forbidden_refs(&body.body);
            if !refs.is_empty() {
                violations.push(format!(
                    "{}:{}: a função `{}` chama transporte e cita {} — {}",
                    relative,
                    body.line,
                    body.name,
                    refs.join(", "),
                    reason_for(&refs),
                ));
            }
        }
    }

    violations.sort();
    violations.dedup();
    assert!(
        violations.is_empty(),
        "caminho de envio para a blocklist encontrado:\n{}",
        violations.join("\n")
    );

    println!(
        "protocol-guard: {} fontes de codec auditadas, 0 envios para a blocklist ({} opcodes)",
        files.len(),
        FORBIDDEN.len()
    );
}

#[test]
fn a_blocklist_tem_motivo_e_cobre_os_opcodes_conhecidos() {
    for entry in FORBIDDEN {
        assert!(
            !entry.reason.is_empty(),
            "{} está sem motivo escrito",
            entry.name
        );
    }
    for opcode in [0x7F, 0xF8, 0xBA, 0x30, 0xB0, 0xAC, 0x2C, 0xD6, 0x02, 0x0B, 0x09] {
        assert!(
            FORBIDDEN.iter().any(|entry| entry.opcode == opcode),
            "opcode {opcode:#04x} sumiu da blocklist"
        );
    }
}

/// Controle negativo: o detector precisa pegar o caso que motivou a guarda e
/// precisa deixar passar um envio normal (`SET_PROFILE`, `0x02` no CH585).
#[test]
fn o_detector_pega_o_caso_conhecido_e_ignora_comando_normal() {
    let dangerous = sanitize("fn boot(mut self) { self.transport.send(&info::enter_bootloader()) }");
    let hits: Vec<String> = call_sites(&dangerous)
        .into_iter()
        .filter_map(|(at, call)| call_args(&dangerous, at, call.len()))
        .flat_map(forbidden_refs)
        .collect();
    assert!(
        hits.iter().any(|hit| hit.contains("enter_bootloader")),
        "o detector não viu `send(&info::enter_bootloader())`: {hits:?}"
    );

    let benign = sanitize(
        "fn profile(mut self, p: u8) { self.transport.send(&info::set_profile(p).unwrap()) }",
    );
    let benign_hits: Vec<String> = call_sites(&benign)
        .into_iter()
        .filter_map(|(at, call)| call_args(&benign, at, call.len()))
        .flat_map(forbidden_refs)
        .collect();
    assert!(
        benign_hits.is_empty(),
        "SET_PROFILE foi confundido com reset: {benign_hits:?}"
    );
}

// ---------------------------------------------------------------------------
// Coleta e leitura dos fontes
// ---------------------------------------------------------------------------

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/protocol-guard tem dois níveis até a raiz")
        .to_path_buf()
}

fn display(path: &Path) -> String {
    path.strip_prefix(workspace_root())
        .unwrap_or(path)
        .display()
        .to_string()
}

fn codec_sources() -> Vec<PathBuf> {
    let crates = workspace_root().join("crates");
    let mut files = Vec::new();
    for name in CODEC_CRATES {
        let src = crates.join(name).join("src");
        assert!(src.is_dir(), "crate de codec ausente: {}", src.display());
        walk(&src, &mut files);
    }
    files
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|_| panic!("ler {}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Apaga comentários e o conteúdo de strings, preservando offsets e quebras de
/// linha — assim o número da linha no relatório é o do arquivo real.
fn sanitize(source: &str) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Normal,
        Line,
        Block,
        Str,
    }

    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut state = State::Normal;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        match state {
            State::Normal => {
                if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    state = State::Line;
                    i += 2;
                } else if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    state = State::Block;
                    i += 2;
                } else if byte == b'"' {
                    state = State::Str;
                    i += 1;
                } else {
                    i += 1;
                }
            }
            State::Line => {
                if byte == b'\n' {
                    state = State::Normal;
                } else {
                    out[i] = b' ';
                }
                i += 1;
            }
            State::Block => {
                if byte == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    state = State::Normal;
                    i += 2;
                } else {
                    if byte != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
            }
            State::Str => {
                if byte == b'\\' && i + 1 < bytes.len() {
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                } else if byte == b'"' {
                    state = State::Normal;
                    i += 1;
                } else {
                    if byte != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
            }
        }
    }
    String::from_utf8(out).expect("fonte Rust é UTF-8")
}

fn line_of(code: &str, at: usize) -> usize {
    code[..at].bytes().filter(|byte| *byte == b'\n').count() + 1
}

fn squeeze(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            out.push(ch);
            space = false;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Chamadas de transporte
// ---------------------------------------------------------------------------

fn call_sites(code: &str) -> Vec<(usize, &'static str)> {
    let mut found: Vec<(usize, &'static str)> = Vec::new();
    for name in CALLS {
        let pattern = format!(".{name}");
        let mut from = 0;
        while let Some(relative) = code[from..].find(&pattern) {
            let at = from + relative;
            let after = at + pattern.len();
            let next = code[after..].chars().next();
            let is_longer_ident = next.is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
            if is_longer_ident {
                from = after;
                continue;
            }
            let rest = &code[after..];
            let trimmed = rest.trim_start();
            if trimmed.starts_with('(') {
                found.push((at, name));
            }
            from = after;
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found.dedup_by(|left, right| left.0 == right.0);
    found
}

fn call_args<'a>(code: &'a str, at: usize, name_len: usize) -> Option<&'a str> {
    let after_name = at + 1 + name_len;
    let open = after_name + code[after_name..].find('(')?;
    let mut depth = 0i32;
    for (offset, ch) in code[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&code[open..open + offset + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Corpo de função (para o caso em que o argumento é uma variável local)
// ---------------------------------------------------------------------------

struct Body {
    name: String,
    line: usize,
    body: String,
}

fn function_bodies(code: &str) -> Vec<Body> {
    let bytes = code.as_bytes();
    let mut bodies = Vec::new();
    let mut from = 0;
    while let Some(relative) = code[from..].find("fn ") {
        let at = from + relative;
        let previous = code[..at].chars().next_back();
        if previous.is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
            from = at + 3;
            continue;
        }
        let name_start = at + 3;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && (bytes[name_end].is_ascii_alphanumeric() || bytes[name_end] == b'_')
        {
            name_end += 1;
        }
        if name_end == name_start {
            from = at + 3;
            continue;
        }
        let name = &code[name_start..name_end];
        let Some(paren_rel) = code[name_end..].find('(') else {
            from = name_end;
            continue;
        };
        let paren = name_end + paren_rel;
        let mut depth = 0i32;
        let mut close = None;
        for (offset, ch) in code[paren..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(paren + offset);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            from = paren;
            continue;
        };
        // Depois da assinatura: ou abre corpo (`{`) ou é declaração de trait (`;`).
        let mut cursor = close + 1;
        let mut open_brace = None;
        while cursor < bytes.len() {
            match bytes[cursor] {
                b'{' => {
                    open_brace = Some(cursor);
                    break;
                }
                b';' => break,
                _ => cursor += 1,
            }
        }
        let Some(open_brace) = open_brace else {
            from = close + 1;
            continue;
        };
        let mut brace_depth = 0i32;
        let mut end = None;
        for (offset, ch) in code[open_brace..].char_indices() {
            match ch {
                '{' => brace_depth += 1,
                '}' => {
                    brace_depth -= 1;
                    if brace_depth == 0 {
                        end = Some(open_brace + offset);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else {
            from = open_brace + 1;
            continue;
        };
        bodies.push(Body {
            name: name.to_string(),
            line: line_of(code, at),
            body: code[open_brace..=end].to_string(),
        });
        from = end + 1;
    }
    bodies
}

// ---------------------------------------------------------------------------
// Comparação com a blocklist
// ---------------------------------------------------------------------------

fn forbidden_refs(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut hits: Vec<String> = Vec::new();

    for token in FORBIDDEN_TOKENS {
        if lower.contains(token) {
            match token_entry(token) {
                Some(entry) => hits.push(format!("{token} ({})", entry.name)),
                None => hits.push((*token).to_string()),
            }
        }
    }

    for value in hex_values(text) {
        if value == 0x02 {
            // `0x02` é comando normal em CH585/VIA/Sonix; só é reset quando o
            // contexto fala de reset.
            if lower.contains("reset") || lower.contains("restart") {
                hits.push("0x02 MCU_RESET".to_string());
            }
            continue;
        }
        if let Some(entry) = FORBIDDEN.iter().find(|entry| entry.opcode == value) {
            hits.push(format!("{:#04x} {}", entry.opcode, entry.name));
        }
    }

    hits.sort();
    hits.dedup();
    hits
}

fn hex_values(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut values = Vec::new();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'0' && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            let mut end = i + 2;
            while end < bytes.len()
                && end < i + 4
                && (bytes[end] as char).is_ascii_hexdigit()
            {
                end += 1;
            }
            if end > i + 2 {
                let digits = std::str::from_utf8(&bytes[i + 2..end]).expect("hex ASCII");
                if let Ok(value) = u8::from_str_radix(digits, 16) {
                    values.push(value);
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    values
}

fn token_entry(token: &str) -> Option<&'static Forbidden> {
    let opcode = match token {
        "enter_bootloader" | "bootloader" | "boot_usb" => 0x7F,
        "boot_rf" => 0xF8,
        "ota_0xba" => 0xBA,
        "flash_chip_erase" | "chip_erase" | "flash_erase" | "erase_flash" => 0xAC,
        "factory_reset" | "wangba_reset" => 0xD6,
        "set_resert" | "mcu_reset" => 0x02,
        "clear_setting" | "clearsetting" => 0x09,
        _ => return None,
    };
    FORBIDDEN.iter().find(|entry| entry.opcode == opcode)
}

fn reason_for(refs: &[String]) -> String {
    let mut reasons = Vec::new();
    for reference in refs {
        if let Some(entry) = FORBIDDEN
            .iter()
            .find(|entry| reference.contains(entry.name))
        {
            reasons.push(entry.reason);
        }
    }
    reasons.sort();
    reasons.dedup();
    if reasons.is_empty() {
        "blocklist sem motivo registrado".to_string()
    } else {
        reasons.join("; ")
    }
}
