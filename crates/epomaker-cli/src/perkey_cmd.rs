//! `light perkey` — a camada de cor por tecla, com leitura mínima e prova de
//! volta.
//!
//! A camada são 126 triplas RGB (378 bytes) gravadas por
//! `SAVE_CUSTOM_LAYER` (`0x0C`) e lidas por `LOAD_CUSTOM_LAYER` (`0x8C`), sete
//! páginas de 56 bytes com a última declarando 42. O `royuan_codec::per_key` já
//! codificava os frames e o `royuan_region` já sabia ler e escrever a região
//! `per_key_lighting`; o que faltava era a superfície de comando.
//!
//! # Disciplina de bancada
//!
//! Esta placa fica surda a rajadas de GET — o próprio `probe-sweep` avisa que os
//! frames voltam como eco depois de um burst. Por isso:
//!
//! * toda leitura é **uma** passada de sete páginas, nada além;
//! * toda escrita é precedida da leitura da camada inteira, que vira o snapshot
//!   de restauração em memória;
//! * `--verify` relê depois de escrever e, se divergir, devolve o snapshot e
//!   relê de novo, dizendo o veredito final (`ok`, `restaurado`, `falhou`);
//! * `--one-key-probe` faz tudo numa execução só: lê, troca uma tripla,
//!   escreve, relê, confere e restaura — sem um segundo comando manual;
//! * nada é escrito sem `--yes`; sem ele o comando imprime o plano e sai 0.
//!
//! # O que este módulo não faz
//!
//! Não inventa camada: leitura que falha (transporte ou eco) é erro, nunca 378
//! zeros. Não adivinha slot: o número ou nome precisa existir na tabela medida
//! [`HE65_V2_SLOTS`]. E não mexe em perfil, erase nem bootloader.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use epomaker_hid::Transport;
use epomaker_ops::{RegionBackend, RegionKind};
use royuan_codec::led_map::{slot_for_label, HE65_V2_SLOTS};
use royuan_codec::per_key::{
    encode_layer_write, LayerHeader, KEY_BYTES, LAYER_BYTES, LAYER_KEYS, LAYER_LAST, LAYER_PAGES,
    PAGE_BYTES,
};
use royuan_codec::{Family, Rgb};

use crate::royuan_region::RoyuanRegion;

/// Primeira linha de um arquivo de `--out`; a segunda versão quebra o parse.
pub const LAYER_MAGIC: &str = "EPOMAKER-PERKEY 1";
/// Separador entre o cabeçalho de texto e os 378 bytes crus.
const FILE_SEPARATOR: &[u8] = b"---\n";

pub const HELP: &str = "\
epomaker light perkey — camada de cor por tecla (0x8C lê, 0x0C grava, 126×3)

USAGE:
    epomaker light perkey VID PID --get [--out FILE] [--json] [--family F]
    epomaker light perkey VID PID --set SLOT|KEY=RRGGBB [--verify] [--yes] [--family F]
    epomaker light perkey VID PID --restore FILE [--verify] [--yes] [--family F]
    epomaker light perkey VID PID --one-key-probe SLOT|KEY=RRGGBB --yes [--family F]

--get lê exatamente as sete páginas de LOAD_CUSTOM_LAYER (0x8C) e imprime as 126
triplas; o slot que existe na tabela medida da HE65 V2 sai com o nome da tecla.
--out grava um arquivo com os 378 bytes e a origem (vid:pid, família, data);
--json imprime a mesma informação em JSON.

--set monta o frame de SAVE_CUSTOM_LAYER (0x0C) e imprime opcode, páginas,
checksum e o diff byte a byte contra a camada lida. Sem --yes nada é enviado.
A escrita lê a camada inteira antes (snapshot), envia sete páginas e, com
--verify, relê as sete e compara byte a byte; divergência restaura o snapshot em
memória, relê e diz o veredito final (ok / restaurado / falhou).

--restore FILE reescreve a camada com os bytes de um arquivo de --out, valida o
tamanho (378) e a família, e sempre confere por releitura das sete páginas.

--one-key-probe faz o teste de bancada numa execução só: lê, altera apenas
aquela tripla, escreve, relê, compara e restaura os bytes originais. Se qualquer
etapa falhar, tenta a restauração e reporta — não existe segundo comando manual.
Exige --yes.

SLOT é o índice 0..125 da camada (também aceita 0x..), mas só passa se estiver
na tabela medida; KEY é o nome da tecla (Q, ShiftLeft, Space, ArrowUp …),
resolvido pelo led_map. RRGGBB são seis dígitos hex.

Recusas tipadas: arquivo com tamanho errado (ou sem cabeçalho), slot/tecla fora
da tabela, cor fora de faixa e leitura que falhou (a camada nunca é inventada).
Nenhuma escrita sem --yes; --one-key-probe sem --yes é recusado antes de abrir a
placa. Escrita marcada NÃO VERIFICADO EM HARDWARE: os frames vêm do codec.

Leitura que não responde: o comando diz qual falha foi — eco (o frame 0x8C volta
idêntico ao pedido, medido na HE65 V2 real em 2026-12-05) ou divergência de
opcode (a resposta veio com outro opcode) — e nunca escreve. Com --get --json a
falha sai como {\"error\": {\"kind\": \"echo\" | \"opcode_mismatch\", ...}, \"sent\":
false}; o próximo passo é repetir a leitura numa sessão nova, sem replug
automático. Nesta firmware o canal de cor por tecla não respondeu, então não há
plano nem escrita a oferecer.
";

/// O mínimo que o comando precisa do fio; `RoyuanRegion` implementa sobre HID e
/// os testes usam um firmware falso que registra as escritas.
pub trait LayerBackend {
    fn read_layer(&mut self) -> Result<Vec<u8>, String>;
    fn write_layer(&mut self, bytes: &[u8]) -> Result<(), String>;
}

impl LayerBackend for RoyuanRegion<Transport> {
    fn read_layer(&mut self) -> Result<Vec<u8>, String> {
        RegionBackend::read_region(self, RegionKind::PerKeyLighting)
            .map_err(|error| error.to_string())
    }

    fn write_layer(&mut self, bytes: &[u8]) -> Result<(), String> {
        RegionBackend::write_region(self, RegionKind::PerKeyLighting, bytes)
            .map_err(|error| error.to_string())
    }
}

/// Como a leitura da camada por tecla falhou. As duas falhas que a bancada
/// distingue — **eco** e **divergência de opcode** — mais o transporte; a
/// mensagem e o JSON nunca as confundem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFailureKind {
    /// O frame `0x8C` voltou idêntico ao pedido, byte a byte: a firmware não
    /// responde a este opcode.
    Echo,
    /// A resposta veio com outro opcode: a placa respondeu outra coisa, o que
    /// não é silêncio nem a camada.
    OpcodeMismatch,
    /// Transporte, tamanho de resposta ou recusa do codec.
    Transport,
}

impl ReadFailureKind {
    /// O rótulo humano, na mensagem e no JSON.
    pub fn label(self) -> &'static str {
        match self {
            ReadFailureKind::Echo => "eco",
            ReadFailureKind::OpcodeMismatch => "divergência de opcode",
            ReadFailureKind::Transport => "transporte",
        }
    }

    /// O identificador estável da saída JSON.
    pub fn tag(self) -> &'static str {
        match self {
            ReadFailureKind::Echo => "echo",
            ReadFailureKind::OpcodeMismatch => "opcode_mismatch",
            ReadFailureKind::Transport => "transport",
        }
    }

    /// O próximo passo seguro: nada de replug automático, nada de escrita.
    pub fn next_step(self) -> &'static str {
        match self {
            ReadFailureKind::Echo => {
                "o canal de cor por tecla não respondeu nesta sessão; nada foi enviado e este \
                 comando não repluga nem reenvia — repita a leitura numa sessão nova se quiser \
                 confirmar"
            }
            ReadFailureKind::OpcodeMismatch => {
                "a placa respondeu outro opcode; nada foi enviado e nenhum plano existe. Confira a \
                 família e a variante de protocolo (v1/v2) numa sessão nova — sem replug automático"
            }
            ReadFailureKind::Transport => {
                "a leitura não chegou; nada foi enviado. Verifique se outra aplicação segura o HID \
                 e tente numa sessão nova — sem replug automático"
            }
        }
    }
}

/// Classifica o erro do backend pela mensagem que ele produziu: `0x8c voltou
/// ECO` é eco; `unexpected opcode`/`opcode divergiu` é divergência de opcode; o
/// resto é transporte. Nenhuma das duas falhas vira camada de zeros.
pub fn classify_read_failure(reason: &str) -> ReadFailureKind {
    let lower = reason.to_ascii_lowercase();
    if reason.contains("ECO")
        || lower.contains("eco do pedido")
        || lower.contains("voltou como eco")
    {
        ReadFailureKind::Echo
    } else if lower.contains("unexpected opcode")
        || lower.contains("opcode divergiu")
        || lower.contains("opcode divergente")
        || lower.contains("divergência de opcode")
    {
        ReadFailureKind::OpcodeMismatch
    } else {
        ReadFailureKind::Transport
    }
}

/// Um erro que diz o que aconteceu, sem tocar na placa por engano.
#[derive(Debug, thiserror::Error)]
pub enum PerKeyError {
    #[error("{0}")]
    Usage(String),
    #[error("{message}")]
    ReadFailed {
        kind: ReadFailureKind,
        message: String,
    },
    #[error("{0}")]
    WriteFailed(String),
    #[error("arquivo {path}: {reason}")]
    Io { path: String, reason: String },
    #[error("arquivo {path}: {reason}")]
    BadFile { path: String, reason: String },
    #[error(
        "arquivo {path}: {found} bytes de camada, esperado {expected} — o arquivo não é um \
         --out desta camada ou está truncado"
    )]
    WrongSize {
        path: String,
        found: usize,
        expected: usize,
    },
    #[error("{0}")]
    UnknownSlot(String),
    #[error("{0}")]
    Colour(String),
    #[error("o arquivo é da família {file} e a placa fala {board}; nada foi escrito")]
    FamilyMismatch { file: String, board: String },
}

/// Uma tecla pintada: slot da camada, rótulo medido e cor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyColour {
    pub slot: u8,
    pub label: &'static str,
    pub rgb: Rgb,
}

/// O que o comando vai fazer; exatamente um por chamada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Get,
    Set(KeyColour),
    Restore(PathBuf),
    OneKeyProbe(KeyColour),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub op: Op,
    pub yes: bool,
    pub json: bool,
    pub out: Option<PathBuf>,
    pub verify: bool,
}

/// Veredito final de uma escrita conferida por releitura.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A camada lida de volta é o alvo, byte a byte.
    Ok,
    /// Divergiu, o snapshot voltou e foi relido com sucesso.
    Restored,
    /// Divergiu e nem a restauração foi confirmada.
    Failed,
}

/// O que aconteceu, para o `main` escolher o código de saída.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub reads: usize,
    pub writes: usize,
    /// Sem `--yes`: plano impresso, nada enviado.
    pub planned: bool,
    /// Presente quando a escrita foi conferida por releitura.
    pub verdict: Option<Verdict>,
    /// Presente no `--one-key-probe`: a escrita e a restauração conferiram.
    pub probe_ok: Option<bool>,
}

// --------------------------------------------------------------------- parse

fn parse_id(text: &str) -> Option<u16> {
    let clean = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u16::from_str_radix(clean, 16).ok()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    for (index, arg) in args.iter().enumerate() {
        if arg == flag {
            return args.get(index + 1).cloned();
        }
        if let Some(value) = arg.strip_prefix(&prefix) {
            return Some(value.to_string());
        }
    }
    None
}

/// O slot de um texto: número (decimal ou `0x..`) ou nome de tecla.
///
/// Só aceita o que está em [`HE65_V2_SLOTS`]. Um slot cru de 0..125 que não é
/// tecla medida (4, 8, 10 …) é recusado — escrever num LED que a tabela não
/// nomeia seria adivinhar.
pub fn resolve_slot(text: &str) -> Result<&'static royuan_codec::led_map::LedSlot, PerKeyError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(PerKeyError::UnknownSlot(
            "slot vazio: use um número ou o nome de uma tecla".to_string(),
        ));
    }
    let numeric = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u16::from_str_radix(hex, 16).ok()
    } else if text.chars().all(|c| c.is_ascii_digit()) {
        text.parse::<u16>().ok()
    } else {
        None
    };
    if let Some(number) = numeric {
        if number >= LAYER_KEYS as u16 {
            return Err(PerKeyError::UnknownSlot(format!(
                "slot {number}: a camada tem {LAYER_KEYS} triplas (0..{})",
                LAYER_KEYS - 1
            )));
        }
        return HE65_V2_SLOTS
            .iter()
            .find(|slot| slot.slot as u16 == number)
            .ok_or_else(|| {
                PerKeyError::UnknownSlot(format!(
                    "slot {number} não existe na tabela medida da HE65 V2; os slots sem \
                     tecla (buracos da matriz) não são endereçáveis por nome"
                ))
            });
    }
    slot_for_label(text).ok_or_else(|| {
        PerKeyError::UnknownSlot(format!(
            "tecla {text:?} não está na tabela medida da HE65 V2; nomes aceitos são os \
             rótulos do led_map (A, Q, ShiftLeft, Space, ArrowUp …)"
        ))
    })
}

/// `RRGGBB` (aceita `#` e `0x`): seis dígitos hex, exatamente.
pub fn parse_colour(text: &str) -> Result<Rgb, PerKeyError> {
    let clean = text
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    if clean.len() != 6 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(PerKeyError::Colour(format!(
            "cor {text:?} fora de faixa: esperado RRGGBB com seis dígitos hex \
             (ex.: ff0000), veio {:?}",
            text.trim()
        )));
    }
    let byte = |at: usize| {
        u8::from_str_radix(&clean[at..at + 2], 16).expect("seis dígitos hex já validados")
    };
    Ok(Rgb::new(byte(0), byte(2), byte(4)))
}

/// `SLOT|KEY=RRGGBB`.
pub fn parse_key_colour(text: &str) -> Result<KeyColour, PerKeyError> {
    let (slot, colour) = text.split_once('=').ok_or_else(|| {
        PerKeyError::Usage(format!(
            "esperado SLOT|KEY=RRGGBB (ex.: 6=ff0000 ou Q=ff0000), veio {text:?}"
        ))
    })?;
    let slot = resolve_slot(slot)?;
    Ok(KeyColour {
        slot: slot.slot,
        label: slot.label,
        rgb: parse_colour(colour)?,
    })
}

pub fn parse(args: &[String]) -> Result<Args, PerKeyError> {
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(PerKeyError::Usage(
            "usage: epomaker light perkey VID PID <--get|--set|--restore|--one-key-probe> \
             [--out FILE] [--json] [--verify] [--yes] [--family F]"
                .to_string(),
        ));
    };
    let yes = has_flag(args, "--yes");
    let verify = has_flag(args, "--verify");
    let json = has_flag(args, "--json");
    let out = flag_value(args, "--out").map(PathBuf::from);
    let get = has_flag(args, "--get");
    let set = flag_value(args, "--set");
    let restore = flag_value(args, "--restore");
    let probe = flag_value(args, "--one-key-probe");
    let count = [get, set.is_some(), restore.is_some(), probe.is_some()]
        .iter()
        .filter(|chosen| **chosen)
        .count();
    if count > 1 {
        return Err(PerKeyError::Usage(
            "--get, --set, --restore e --one-key-probe são excludentes: escolha um por \
             chamada"
                .to_string(),
        ));
    }
    let op = if let Some(text) = set {
        Op::Set(parse_key_colour(&text)?)
    } else if let Some(path) = restore {
        Op::Restore(PathBuf::from(path))
    } else if let Some(text) = probe {
        if !yes {
            return Err(PerKeyError::Usage(
                "--one-key-probe escreve na camada (lê, altera uma tripla, grava, relê e \
                 restaura): exige --yes"
                    .to_string(),
            ));
        }
        Op::OneKeyProbe(parse_key_colour(&text)?)
    } else {
        Op::Get
    };
    if out.is_some() && !matches!(op, Op::Get) {
        return Err(PerKeyError::Usage(
            "--out só vale com --get: é o arquivo que guarda a camada lida".to_string(),
        ));
    }
    if json && !matches!(op, Op::Get) {
        return Err(PerKeyError::Usage("--json só vale com --get".to_string()));
    }
    if verify {
        match op {
            Op::Set(_) | Op::Restore(_) => {}
            _ => {
                return Err(PerKeyError::Usage(
                    "--verify confere uma escrita: use junto de --set ou --restore".to_string(),
                ))
            }
        }
    }
    Ok(Args {
        vid,
        pid,
        op,
        yes,
        json,
        out,
        verify,
    })
}

// --------------------------------------------------------------------- arquivo

/// Um arquivo de `--out` já validado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerFile {
    pub bytes: Vec<u8>,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub family: Option<String>,
    pub date: Option<String>,
}

/// Serializa a camada com a origem: cabeçalho de texto + 378 bytes crus.
pub fn layer_file_bytes(bytes: &[u8], vid: u16, pid: u16, family: Family, date: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 160);
    out.extend_from_slice(
        format!(
            "{LAYER_MAGIC}\nvidpid={vid:04x}:{pid:04x}\nfamily={}\ndate={date}\nbytes={}\n",
            family.name(),
            bytes.len()
        )
        .as_bytes(),
    );
    out.extend_from_slice(FILE_SEPARATOR);
    out.extend_from_slice(bytes);
    out
}

/// Lê e valida um arquivo de `--out`.
pub fn parse_layer_file(path: &Path) -> Result<LayerFile, PerKeyError> {
    let display = path.display().to_string();
    let data = std::fs::read(path).map_err(|error| PerKeyError::Io {
        path: display.clone(),
        reason: error.to_string(),
    })?;
    let split = data
        .windows(FILE_SEPARATOR.len())
        .position(|window| window == FILE_SEPARATOR)
        .ok_or_else(|| PerKeyError::BadFile {
            path: display.clone(),
            reason: format!("sem cabeçalho {LAYER_MAGIC:?} (separador --- ausente)"),
        })?;
    let header = std::str::from_utf8(&data[..split]).map_err(|_| PerKeyError::BadFile {
        path: display.clone(),
        reason: "cabeçalho não é texto UTF-8".to_string(),
    })?;
    if !header.starts_with(&format!("{LAYER_MAGIC}\n")) {
        return Err(PerKeyError::BadFile {
            path: display.clone(),
            reason: format!("primeira linha não é {LAYER_MAGIC:?}"),
        });
    }
    let payload = &data[split + FILE_SEPARATOR.len()..];
    if payload.len() != LAYER_BYTES {
        return Err(PerKeyError::WrongSize {
            path: display,
            found: payload.len(),
            expected: LAYER_BYTES,
        });
    }
    let mut vid = None;
    let mut pid = None;
    let mut family = None;
    let mut date = None;
    for line in header.lines().skip(1) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "vidpid" => {
                if let Some((v, p)) = value.split_once(':') {
                    vid = parse_id(v);
                    pid = parse_id(p);
                }
            }
            "family" => family = Some(value.trim().to_string()),
            "date" => date = Some(value.trim().to_string()),
            "bytes" => {
                let declared = value.trim().parse::<usize>().ok();
                if declared != Some(LAYER_BYTES) {
                    return Err(PerKeyError::BadFile {
                        path: path.display().to_string(),
                        reason: format!(
                            "cabeçalho declara bytes={}, esperado {LAYER_BYTES}",
                            value.trim()
                        ),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(LayerFile {
        bytes: payload.to_vec(),
        vid,
        pid,
        family,
        date,
    })
}

/// Data UTC em `YYYY-MM-DDTHH:MM:SSZ`, sem dependência de relógio de biblioteca.
pub fn utc_now_stamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// Dias desde 1970-01-01 para (ano, mês, dia), algoritmo civil de Hinnant.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

// ------------------------------------------------------------------ formatação

fn slot_label(slot: u8) -> Option<&'static str> {
    HE65_V2_SLOTS
        .iter()
        .find(|entry| entry.slot == slot)
        .map(|entry| entry.label)
}

fn label_or_dash(slot: u8) -> &'static str {
    slot_label(slot).unwrap_or("-")
}

fn hex_triple(triple: &[u8]) -> String {
    format!("{:02x}{:02x}{:02x}", triple[0], triple[1], triple[2])
}

fn hex8(frame: &[u8]) -> String {
    frame[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// As 126 triplas em texto, com o nome da tecla quando o slot existe.
pub fn render_layer(bytes: &[u8]) -> String {
    let mut out = String::new();
    out.push_str("slot  tecla         r  g  b   hex\n");
    for slot in 0..LAYER_KEYS {
        let at = slot * KEY_BYTES;
        let triple = &bytes[at..at + KEY_BYTES];
        out.push_str(&format!(
            "{slot:>4}  {:<11}  {:02x} {:02x} {:02x}  {}\n",
            label_or_dash(slot as u8),
            triple[0],
            triple[1],
            triple[2],
            hex_triple(triple)
        ));
    }
    out
}

/// A mesma camada em JSON, uma entrada por tripla.
pub fn layer_json(bytes: &[u8], vid: u16, pid: u16, family: Family) -> serde_json::Value {
    let slots: Vec<serde_json::Value> = (0..LAYER_KEYS)
        .map(|slot| {
            let at = slot * KEY_BYTES;
            let triple = &bytes[at..at + KEY_BYTES];
            serde_json::json!({
                "slot": slot,
                "label": slot_label(slot as u8),
                "hex": hex_triple(triple),
                "rgb": [triple[0], triple[1], triple[2]],
            })
        })
        .collect();
    serde_json::json!({
        "vid": format!("{vid:04x}"),
        "pid": format!("{pid:04x}"),
        "family": family.name(),
        "bytes": LAYER_BYTES,
        "slots": slots,
    })
}

fn page_of(frame: &[u8], header: LayerHeader) -> u8 {
    match header {
        LayerHeader::V1 => frame[3],
        LayerHeader::V2 => frame[4],
    }
}

fn checksum_ok(frame: &[u8]) -> bool {
    frame[..7]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte))
        .wrapping_add(frame[7])
        == 0xFF
}

fn first_diff(left: &[u8], right: &[u8]) -> Option<(usize, u8, u8)> {
    left.iter()
        .zip(right.iter())
        .position(|(a, b)| a != b)
        .map(|at| (at, left[at], right[at]))
}

/// Offset do primeiro byte de uma tripla; o slot já foi validado na tabela.
fn triple_range(key: &KeyColour) -> std::ops::Range<usize> {
    let start = key.slot as usize * KEY_BYTES;
    start..start + KEY_BYTES
}

fn painted(bytes: &[u8], key: &KeyColour) -> Vec<u8> {
    let mut target = bytes.to_vec();
    let range = triple_range(key);
    target[range.clone()].copy_from_slice(&[key.rgb.r, key.rgb.g, key.rgb.b]);
    target
}

fn print_plan(family: Family, before: &[u8], target: &[u8], title: &str) {
    let header = LayerHeader::for_family(family);
    let frames = encode_layer_write(family, header, 0, target).expect("378 bytes validados");
    println!("{title}");
    println!(
        "  opcode    : SAVE_CUSTOM_LAYER 0x{:02x} (camada 0), {} páginas de {PAGE_BYTES} \
         (a última com {LAYER_LAST})",
        family.custom_layer_set(),
        LAYER_PAGES
    );
    for frame in &frames {
        let page = page_of(frame, header);
        let len = if page as usize + 1 == LAYER_PAGES {
            LAYER_LAST
        } else {
            PAGE_BYTES
        };
        println!(
            "  página {page}  : {}  (payload {len} bytes, checksum 0x{:02x}{})",
            hex8(frame),
            frame[7],
            if checksum_ok(frame) {
                ", válido"
            } else {
                ", INVÁLIDO"
            }
        );
    }
    let mut changed = 0usize;
    let mut shown = 0usize;
    for slot in 0..LAYER_KEYS {
        let at = slot * KEY_BYTES;
        let old = &before[at..at + KEY_BYTES];
        let new = &target[at..at + KEY_BYTES];
        if old == new {
            continue;
        }
        changed += 1;
        if shown < 32 {
            println!(
                "  diff slot {slot:>3} ({:<11}) bytes {at}..{}: {} -> {}",
                label_or_dash(slot as u8),
                at + KEY_BYTES,
                hex_triple(old),
                hex_triple(new)
            );
            shown += 1;
        }
    }
    if changed == 0 {
        println!("  diff      : nenhum byte muda");
    } else if changed > shown {
        println!("  diff      : … mais {} teclas alteradas", changed - shown);
    }
}

// -------------------------------------------------------------------- execute

#[derive(Default)]
struct Stats {
    reads: usize,
    writes: usize,
}

fn read_layer(backend: &mut dyn LayerBackend, stats: &mut Stats) -> Result<Vec<u8>, PerKeyError> {
    match backend.read_layer() {
        Ok(bytes) if bytes.len() == LAYER_BYTES => {
            stats.reads += 1;
            Ok(bytes)
        }
        Ok(bytes) => Err(PerKeyError::ReadFailed {
            kind: ReadFailureKind::Transport,
            message: format!(
                "leitura da camada por tecla falhou ({}): a placa devolveu {} bytes, esperado \
                 {LAYER_BYTES}; nada foi inventado. {}",
                ReadFailureKind::Transport.label(),
                bytes.len(),
                ReadFailureKind::Transport.next_step()
            ),
        }),
        Err(reason) => {
            let kind = classify_read_failure(&reason);
            Err(PerKeyError::ReadFailed {
                kind,
                message: format!(
                    "leitura da camada por tecla falhou ({}): {reason}. A camada não foi \
                     inventada; {}",
                    kind.label(),
                    kind.next_step()
                ),
            })
        }
    }
}

fn write_layer(
    backend: &mut dyn LayerBackend,
    bytes: &[u8],
    stats: &mut Stats,
) -> Result<(), PerKeyError> {
    backend.write_layer(bytes).map_err(|reason| {
        PerKeyError::WriteFailed(format!("escrita da camada por tecla falhou: {reason}"))
    })?;
    stats.writes += 1;
    Ok(())
}

/// Devolve o snapshot e confirma por releitura; imprime o que aconteceu.
fn try_restore(backend: &mut dyn LayerBackend, snapshot: &[u8], stats: &mut Stats) -> bool {
    println!("  restaurando: reescrevendo o snapshot de {LAYER_BYTES} bytes");
    if let Err(reason) = backend.write_layer(snapshot) {
        println!("  restauração: FALHOU ao escrever — {reason}");
        return false;
    }
    stats.writes += 1;
    match backend.read_layer() {
        Ok(bytes) if bytes == snapshot => {
            stats.reads += 1;
            println!("  restauração: ok — o snapshot voltou e foi relido byte a byte");
            true
        }
        Ok(_) => {
            stats.reads += 1;
            println!("  restauração: FALHOU — a releitura não é o snapshot");
            false
        }
        Err(reason) => {
            println!("  restauração: indeterminada — a releitura falhou: {reason}");
            false
        }
    }
}

fn verify_written(
    backend: &mut dyn LayerBackend,
    target: &[u8],
    snapshot: &[u8],
    stats: &mut Stats,
) -> Verdict {
    println!("  conferência: relendo as {LAYER_PAGES} páginas ({LAYER_BYTES} bytes)");
    match backend.read_layer() {
        Ok(bytes) => {
            stats.reads += 1;
            if bytes == target {
                println!("  leitura de volta: idêntica ao alvo, byte a byte");
                println!("veredito: ok — a camada gravada é a pedida");
                return Verdict::Ok;
            }
            if let Some((at, wanted, found)) = first_diff(target, &bytes) {
                println!(
                    "  leitura de volta diverge no byte {at}: pedido {wanted:02x}, lido {found:02x}"
                );
            } else {
                println!("  leitura de volta tem tamanho diferente do alvo");
            }
            if try_restore(backend, snapshot, stats) {
                println!("veredito: restaurado — os bytes originais voltaram e foram relidos");
                Verdict::Restored
            } else {
                println!(
                    "veredito: falhou — a camada não confere e a restauração não foi confirmada"
                );
                Verdict::Failed
            }
        }
        Err(reason) => {
            println!("  leitura de volta falhou: {reason}");
            if try_restore(backend, snapshot, stats) {
                println!("veredito: restaurado — os bytes originais voltaram e foram relidos");
                Verdict::Restored
            } else {
                println!("veredito: falhou — sem leitura de volta e sem restauração confirmada");
                Verdict::Failed
            }
        }
    }
}

fn run_get(
    backend: &mut dyn LayerBackend,
    args: &Args,
    family: Family,
    stats: &mut Stats,
) -> Result<Outcome, PerKeyError> {
    let bytes = read_layer(backend, stats)?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&layer_json(&bytes, args.vid, args.pid, family))
                .expect("JSON de uma estrutura simples")
        );
    } else {
        println!(
            "camada por tecla — {:04x}:{:04x}, {}, {LAYER_KEYS} teclas × {KEY_BYTES} bytes \
             ({LAYER_BYTES})",
            args.vid,
            args.pid,
            family.name()
        );
        print!("{}", render_layer(&bytes));
    }
    if let Some(path) = &args.out {
        let date = utc_now_stamp();
        let blob = layer_file_bytes(&bytes, args.vid, args.pid, family, &date);
        std::fs::write(path, &blob).map_err(|error| PerKeyError::Io {
            path: path.display().to_string(),
            reason: error.to_string(),
        })?;
        let note = format!(
            "arquivo: {} ({LAYER_BYTES} bytes, {:04x}:{:04x}, {}, {date})",
            path.display(),
            args.vid,
            args.pid,
            family.name()
        );
        if args.json {
            eprintln!("{note}");
        } else {
            println!("{note}");
        }
    }
    Ok(Outcome {
        reads: stats.reads,
        ..Outcome::default()
    })
}

fn run_set(
    backend: &mut dyn LayerBackend,
    args: &Args,
    family: Family,
    key: &KeyColour,
    stats: &mut Stats,
) -> Result<Outcome, PerKeyError> {
    // A leitura inteira antes de qualquer frame: é o snapshot de restauração e
    // a base do diff. Nunca há escrita sem ela.
    let before = read_layer(backend, stats)?;
    let target = painted(&before, key);
    println!(
        "tecla: slot {} ({}) {} -> {}",
        key.slot,
        key.label,
        hex_triple(&before[triple_range(key)]),
        hex_triple(&[key.rgb.r, key.rgb.g, key.rgb.b])
    );
    print_plan(
        family,
        &before,
        &target,
        "plano: SAVE_CUSTOM_LAYER, uma tripla alterada",
    );
    if !args.yes {
        println!("dry-run: nada foi enviado; use --yes para escrever");
        return Ok(Outcome {
            reads: stats.reads,
            planned: true,
            ..Outcome::default()
        });
    }
    write_layer(backend, &target, stats)?;
    println!("escrita: {} frames enviados", LAYER_PAGES);
    let verdict = if args.verify {
        Some(verify_written(backend, &target, &before, stats))
    } else {
        println!("sem --verify: a camada não foi relida (a escrita está sem prova nesta execução)");
        None
    };
    Ok(Outcome {
        reads: stats.reads,
        writes: stats.writes,
        planned: false,
        verdict,
        probe_ok: None,
    })
}

fn run_restore(
    backend: &mut dyn LayerBackend,
    args: &Args,
    family: Family,
    path: &Path,
    stats: &mut Stats,
) -> Result<Outcome, PerKeyError> {
    let file = parse_layer_file(path)?;
    if let Some(file_family) = &file.family {
        if file_family != family.name() {
            return Err(PerKeyError::FamilyMismatch {
                file: file_family.clone(),
                board: family.name().to_string(),
            });
        }
    }
    let before = read_layer(backend, stats)?;
    println!(
        "arquivo: {} ({LAYER_BYTES} bytes, {}, {}, {})",
        path.display(),
        file.vid
            .zip(file.pid)
            .map(|(vid, pid)| format!("{vid:04x}:{pid:04x}"))
            .unwrap_or_else(|| "origem desconhecida".to_string()),
        file.family.as_deref().unwrap_or("família desconhecida"),
        file.date.as_deref().unwrap_or("data desconhecida")
    );
    print_plan(
        family,
        &before,
        &file.bytes,
        "plano: reescrever a camada com o arquivo",
    );
    if !args.yes {
        println!("dry-run: nada foi enviado; use --yes para escrever");
        return Ok(Outcome {
            reads: stats.reads,
            planned: true,
            ..Outcome::default()
        });
    }
    write_layer(backend, &file.bytes, stats)?;
    println!("escrita: {} frames enviados", LAYER_PAGES);
    // O restore sempre confere: o arquivo é a fonte e a releitura é a prova.
    let verdict = Some(verify_written(backend, &file.bytes, &before, stats));
    Ok(Outcome {
        reads: stats.reads,
        writes: stats.writes,
        planned: false,
        verdict,
        probe_ok: None,
    })
}

fn run_probe(
    backend: &mut dyn LayerBackend,
    _args: &Args,
    family: Family,
    key: &KeyColour,
    stats: &mut Stats,
) -> Result<Outcome, PerKeyError> {
    let before = read_layer(backend, stats)?;
    let target = painted(&before, key);
    println!(
        "probe de bancada: slot {} ({}) {} -> {}",
        key.slot,
        key.label,
        hex_triple(&before[triple_range(key)]),
        hex_triple(&[key.rgb.r, key.rgb.g, key.rgb.b])
    );
    print_plan(
        family,
        &before,
        &target,
        "plano: uma escrita e a restauração na mesma execução",
    );

    let mut failure: Option<String> = None;
    if let Err(reason) = write_layer(backend, &target, stats) {
        failure = Some(format!("escrita: {reason}"));
    } else {
        println!("escrita: {} frames enviados", LAYER_PAGES);
        match backend.read_layer() {
            Ok(bytes) => {
                stats.reads += 1;
                if bytes == target {
                    println!("  leitura de volta: a tripla nova está na camada, byte a byte");
                } else if let Some((at, wanted, found)) = first_diff(&target, &bytes) {
                    failure = Some(format!(
                        "leitura de volta divergiu no byte {at}: pedido {wanted:02x}, lido {found:02x}"
                    ));
                } else {
                    failure = Some("leitura de volta com tamanho diferente do alvo".to_string());
                }
            }
            Err(reason) => failure = Some(format!("leitura de volta falhou: {reason}")),
        }
    }

    if let Some(reason) = &failure {
        println!("probe: FALHOU — {reason}");
    }
    // A restauração acontece sempre, inclusive quando a escrita ou a releitura
    // falharam no meio: é o ponto do probe não deixar a placa alterada.
    let restored = try_restore(backend, &before, stats);
    let ok = failure.is_none() && restored;
    if ok {
        println!(
            "veredito: ok — a tecla mudou, foi relida e a camada voltou aos {LAYER_BYTES} \
             bytes originais"
        );
    } else if restored {
        println!("veredito: falhou no probe, mas a camada foi restaurada e conferida");
    } else {
        println!("veredito: falhou — o probe não conferiu e a restauração não foi confirmada");
    }
    Ok(Outcome {
        reads: stats.reads,
        writes: stats.writes,
        planned: false,
        verdict: None,
        probe_ok: Some(ok),
    })
}

/// Executa um comando já parseado contra um backend (HID real ou dublê).
pub fn execute(
    backend: &mut dyn LayerBackend,
    args: &Args,
    family: Family,
) -> Result<Outcome, PerKeyError> {
    let mut stats = Stats::default();
    match &args.op {
        Op::Get => run_get(backend, args, family, &mut stats),
        Op::Set(key) => run_set(backend, args, family, key, &mut stats),
        Op::Restore(path) => run_restore(backend, args, family, path, &mut stats),
        Op::OneKeyProbe(key) => run_probe(backend, args, family, key, &mut stats),
    }
}

/// O objeto de erro de uma leitura que não respondeu, para `--get --json`.
///
/// Só erro de leitura vira JSON: uma falha de uso continua saindo em stderr,
/// para não inventar um formato que o comando não prometeu. `kind` separa eco
/// de divergência de opcode e `sent` é sempre `false` — nada é escrito sem
/// leitura.
pub fn read_error_json(args: &Args, family: Family, error: &PerKeyError) -> Option<serde_json::Value> {
    let PerKeyError::ReadFailed { kind, message } = error else {
        return None;
    };
    Some(serde_json::json!({
        "vid": format!("{:04x}", args.vid),
        "pid": format!("{:04x}", args.pid),
        "family": family.name(),
        "op": "get",
        "sent": false,
        "error": {
            "kind": kind.tag(),
            "label": kind.label(),
            "opcode": "0x8c",
            "message": message,
            "next_step": kind.next_step(),
        }
    }))
}

/// Abre a placa ROYUAN e executa o comando.
pub fn run_device(args: &Args, family: Family) -> Result<Outcome, PerKeyError> {
    let mut region = RoyuanRegion::open(args.vid, args.pid, family).map_err(|reason| {
        PerKeyError::Usage(format!(
            "não abriu {:04x}:{:04x}: {reason}",
            args.vid, args.pid
        ))
    })?;
    match execute(&mut region, args, family) {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            // `--get --json` promete máquina legível também quando a leitura
            // falha: o objeto diz qual das duas falhas foi e que nada saiu.
            if args.json {
                if let Some(value) = read_error_json(args, family, &error) {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&value).expect("JSON de uma estrutura simples")
                    );
                }
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeLayer {
        bytes: Vec<u8>,
        reads: usize,
        writes: Vec<Vec<u8>>,
        /// Quando `Some`, a leitura falha com esta mensagem de fio.
        read_error: Option<String>,
        ignore_writes: bool,
    }

    impl FakeLayer {
        fn new() -> Self {
            let bytes = (0..LAYER_BYTES)
                .map(|index| (index as u8).wrapping_mul(7).wrapping_add(3))
                .collect();
            Self {
                bytes,
                reads: 0,
                writes: Vec::new(),
                read_error: None,
                ignore_writes: false,
            }
        }
    }

    impl LayerBackend for FakeLayer {
        fn read_layer(&mut self) -> Result<Vec<u8>, String> {
            if let Some(reason) = &self.read_error {
                return Err(reason.clone());
            }
            self.reads += 1;
            Ok(self.bytes.clone())
        }

        fn write_layer(&mut self, bytes: &[u8]) -> Result<(), String> {
            assert_eq!(
                bytes.len(),
                LAYER_BYTES,
                "a escrita é sempre a camada inteira"
            );
            self.writes.push(bytes.to_vec());
            if !self.ignore_writes {
                self.bytes = bytes.to_vec();
            }
            Ok(())
        }
    }

    fn args(text: &str) -> Args {
        let list: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        parse(&list).expect("parse")
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("epomaker-perkey-{name}-{}.txt", std::process::id()))
    }

    #[test]
    fn o_arquivo_de_out_volta_byte_a_byte_com_a_origem() {
        let path = temp_path("roundtrip");
        let bytes: Vec<u8> = (0..LAYER_BYTES).map(|i| (i as u8) ^ 0x5A).collect();
        let blob = layer_file_bytes(&bytes, 0x3151, 0x5030, Family::Gen2, "2026-12-04T12:00:00Z");
        std::fs::write(&path, &blob).expect("grava");
        let parsed = parse_layer_file(&path).expect("relê");
        assert_eq!(parsed.bytes, bytes);
        assert_eq!(parsed.vid, Some(0x3151));
        assert_eq!(parsed.pid, Some(0x5030));
        assert_eq!(parsed.family.as_deref(), Some("gen2"));
        assert_eq!(parsed.date.as_deref(), Some("2026-12-04T12:00:00Z"));

        // Truncado: tamanho errado é recusa tipada, não camada curta.
        let mut short = blob.clone();
        short.pop();
        let short_path = temp_path("short");
        std::fs::write(&short_path, &short).expect("grava");
        match parse_layer_file(&short_path) {
            Err(PerKeyError::WrongSize {
                found, expected, ..
            }) => {
                assert_eq!(found, LAYER_BYTES - 1);
                assert_eq!(expected, LAYER_BYTES);
            }
            other => panic!("esperava WrongSize, veio {other:?}"),
        }

        // Sem cabeçalho nenhum: recusado, nunca lido como 378 bytes.
        let raw_path = temp_path("raw");
        std::fs::write(&raw_path, vec![0u8; LAYER_BYTES]).expect("grava");
        assert!(matches!(
            parse_layer_file(&raw_path),
            Err(PerKeyError::BadFile { .. })
        ));
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(short_path);
        let _ = std::fs::remove_file(raw_path);
    }

    #[test]
    fn o_plano_sem_yes_nao_envia_nada() {
        let mut board = FakeLayer::new();
        let original = board.bytes.clone();
        let parsed = args("3151 5030 --set 6=ff0000");
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("plano");
        assert!(outcome.planned);
        assert_eq!(outcome.writes, 0);
        assert!(board.writes.is_empty(), "nenhum frame de escrita saiu");
        assert_eq!(board.bytes, original, "o firmware falso não mudou");
        assert_eq!(outcome.reads, 1, "uma leitura de sete páginas, nada mais");

        // --verify sem --yes continua sendo plano: nada é enviado.
        let parsed = args("3151 5030 --set 6=ff0000 --verify");
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("plano com --verify");
        assert!(outcome.planned);
        assert!(board.writes.is_empty());
        assert_eq!(outcome.verdict, None);
    }

    #[test]
    fn verify_detecta_divergencia_e_restaura_o_snapshot() {
        let mut board = FakeLayer::new();
        board.ignore_writes = true;
        let original = board.bytes.clone();
        let parsed = args("3151 5030 --set Q=ff0000 --yes --verify");
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("verify");
        assert_eq!(outcome.verdict, Some(Verdict::Restored));
        assert_eq!(outcome.writes, 2, "a escrita e a restauração");
        assert_eq!(board.writes.len(), 2);
        let wanted = painted(
            &original,
            &KeyColour {
                slot: 6,
                label: "Q",
                rgb: Rgb::new(0xFF, 0, 0),
            },
        );
        assert_eq!(board.writes[0], wanted, "primeiro frame leva a cor pedida");
        assert_eq!(
            board.writes[1], original,
            "segundo frame devolve o snapshot"
        );
        assert_eq!(board.bytes, original);
    }

    #[test]
    fn one_key_probe_altera_uma_tripla_e_restaura_na_mesma_execucao() {
        let mut board = FakeLayer::new();
        let original = board.bytes.clone();
        let parsed = args("3151 5030 --one-key-probe 6=00ff00 --yes");
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("probe");
        assert_eq!(outcome.probe_ok, Some(true));
        assert_eq!(board.writes.len(), 2, "probe: escrita e restauração");
        assert_eq!(board.bytes, original, "a camada termina como começou");
        // Só a tripla da tecla mudou na escrita do probe.
        let probe = &board.writes[0];
        let range = 6 * KEY_BYTES..6 * KEY_BYTES + KEY_BYTES;
        assert_eq!(&probe[range.clone()], &[0x00, 0xFF, 0x00]);
        for (index, (a, b)) in probe.iter().zip(original.iter()).enumerate() {
            if !range.contains(&index) {
                assert_eq!(a, b, "byte {index} fora da tripla não podia mudar");
            }
        }
        assert_eq!(outcome.reads, 3, "lê, relê o alvo, relê a restauração");
    }

    #[test]
    fn um_probe_que_nao_grava_restaura_e_reporta_falha() {
        let mut board = FakeLayer::new();
        board.ignore_writes = true;
        let original = board.bytes.clone();
        let parsed = args("3151 5030 --one-key-probe Tab=123456 --yes");
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("probe");
        assert_eq!(outcome.probe_ok, Some(false));
        assert_eq!(board.bytes, original);
        assert_eq!(board.writes.len(), 2, "mesmo falhando, tentou restaurar");
    }

    #[test]
    fn restore_de_arquivo_grava_e_confere() {
        let path = temp_path("restore");
        let current = FakeLayer::new().bytes;
        let target: Vec<u8> = (0..LAYER_BYTES)
            .map(|index| (index as u8).wrapping_mul(11).wrapping_add(1))
            .collect();
        std::fs::write(
            &path,
            layer_file_bytes(
                &target,
                0x3151,
                0x5030,
                Family::Gen2,
                "2026-12-04T12:00:00Z",
            ),
        )
        .expect("grava");
        let mut board = FakeLayer::new();
        board.bytes = current;
        let parsed = args(&format!("3151 5030 --restore {} --yes", path.display()));
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("restore");
        assert_eq!(
            outcome.verdict,
            Some(Verdict::Ok),
            "restore confere sem --verify"
        );
        assert_eq!(board.bytes, target);
        assert_eq!(board.writes.len(), 1, "conferiu, não precisou restaurar");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn get_com_out_grava_a_camada_lida_com_origem() {
        let path = temp_path("getout");
        let board_bytes = FakeLayer::new().bytes;
        let mut board = FakeLayer::new();
        let parsed = args(&format!("3151 5030 --get --out {}", path.display()));
        let outcome = execute(&mut board, &parsed, Family::Gen2).expect("get");
        assert_eq!(outcome.reads, 1);
        assert_eq!(board.writes.len(), 0);
        let file = parse_layer_file(&path).expect("arquivo");
        assert_eq!(file.bytes, board_bytes);
        assert_eq!(file.vid, Some(0x3151));
        assert_eq!(file.family.as_deref(), Some("gen2"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn o_json_tem_as_126_triplas_e_nomeia_o_slot_medido() {
        let board = FakeLayer::new();
        let value = layer_json(&board.bytes, 0x3151, 0x5030, Family::Gen2);
        assert_eq!(value["bytes"], LAYER_BYTES);
        assert_eq!(value["family"], "gen2");
        let slots = value["slots"].as_array().expect("slots");
        assert_eq!(slots.len(), LAYER_KEYS);
        assert_eq!(slots[6]["label"], "Q");
        assert_eq!(slots[6]["slot"], 6);
        assert_eq!(slots[4]["label"], serde_json::Value::Null);
        let text = render_layer(&board.bytes);
        assert!(text.contains("Q"), "a tabela nomeia a tecla");
        assert_eq!(
            text.lines().count(),
            LAYER_KEYS + 1,
            "cabeçalho + 126 linhas"
        );
    }

    #[test]
    fn recusas_tipadas_nao_abrem_nem_inventam() {
        // Slot que não é tecla medida.
        match parse(&split("3151 5030 --set 4=ff0000")) {
            Err(PerKeyError::UnknownSlot(text)) => assert!(text.contains("slot 4"), "{text}"),
            other => panic!("esperava UnknownSlot, veio {other:?}"),
        }
        // Slot fora da camada.
        assert!(matches!(
            parse(&split("3151 5030 --set 126=ff0000")),
            Err(PerKeyError::UnknownSlot(_))
        ));
        // Nome que a tabela não tem.
        assert!(matches!(
            parse(&split("3151 5030 --set F5=ff0000")),
            Err(PerKeyError::UnknownSlot(_))
        ));
        // Cor fora de faixa.
        match parse(&split("3151 5030 --set 6=ff00")) {
            Err(PerKeyError::Colour(text)) => assert!(text.contains("fora de faixa"), "{text}"),
            other => panic!("esperava Colour, veio {other:?}"),
        }
        assert!(matches!(
            parse(&split("3151 5030 --set 6=gg0000")),
            Err(PerKeyError::Colour(_))
        ));
        // Probe sem --yes é recusado no parse.
        match parse(&split("3151 5030 --one-key-probe 6=ff0000")) {
            Err(PerKeyError::Usage(text)) => assert!(text.contains("exige --yes"), "{text}"),
            other => panic!("esperava Usage, veio {other:?}"),
        }
        // Leitura que falha não vira camada de zeros.
        let mut board = FakeLayer::new();
        board.read_error = Some("0x8c voltou ECO: frame idêntico ao pedido byte a byte".to_string());
        let parsed = args("3151 5030 --set 6=ff0000 --yes");
        match execute(&mut board, &parsed, Family::Gen2) {
            Err(PerKeyError::ReadFailed { kind, message }) => {
                assert_eq!(kind, ReadFailureKind::Echo);
                assert!(message.contains("não foi inventada"), "{message}");
            }
            other => panic!("esperava ReadFailed, veio {other:?}"),
        }
        assert!(board.writes.is_empty(), "sem leitura, sem escrita");
    }

    #[test]
    fn restore_recusa_familia_diferente_antes_de_ler_a_placa() {
        let path = temp_path("family");
        let bytes = vec![0u8; LAYER_BYTES];
        std::fs::write(
            &path,
            layer_file_bytes(
                &bytes,
                0x3151,
                0x5038,
                Family::Yc500,
                "2026-12-04T12:00:00Z",
            ),
        )
        .expect("grava");
        let mut board = FakeLayer::new();
        let parsed = args(&format!("3151 5030 --restore {} --yes", path.display()));
        match execute(&mut board, &parsed, Family::Gen2) {
            Err(PerKeyError::FamilyMismatch { file, board }) => {
                assert_eq!(file, "yc500");
                assert_eq!(board, "gen2");
            }
            other => panic!("esperava FamilyMismatch, veio {other:?}"),
        }
        assert_eq!(
            board.reads, 0,
            "a família é conferida antes de qualquer leitura"
        );
        assert!(board.writes.is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn o_slot_numerico_e_o_nome_resolvem_para_a_mesma_tripla() {
        let by_number = parse_key_colour("6=ff0000").expect("número");
        let by_name = parse_key_colour("q=ff0000").expect("nome");
        assert_eq!(by_number.slot, 6);
        assert_eq!(by_number, by_name);
        let shifted = parse_key_colour("ShiftLeft=010203").expect("nome do shift");
        assert_eq!(shifted.slot, 2);
    }

    /// As mensagens de fio medidas: o eco do `0x8C` e uma resposta com outro
    /// opcode (a segunda forma de a leitura não entregar a camada).
    const ECHO_WIRE: &str =
        "0x8c voltou ECO: frame idêntico ao pedido byte a byte; a placa não respondeu";
    const OPCODE_WIRE: &str = "unexpected opcode 0x00, expected 0x8c";

    #[test]
    fn eco_e_divergencia_de_opcode_sao_falhas_diferentes() {
        assert_eq!(classify_read_failure(ECHO_WIRE), ReadFailureKind::Echo);
        assert_eq!(
            classify_read_failure(OPCODE_WIRE),
            ReadFailureKind::OpcodeMismatch
        );
        assert_ne!(
            ReadFailureKind::Echo.label(),
            ReadFailureKind::OpcodeMismatch.label()
        );
        assert_ne!(
            ReadFailureKind::Echo.tag(),
            ReadFailureKind::OpcodeMismatch.tag()
        );
        assert_eq!(
            classify_read_failure("timeout no control endpoint"),
            ReadFailureKind::Transport
        );
    }

    /// `--get` com eco: falha nomeando o eco, sem escrever, e o JSON diz o
    /// motivo e que nada saiu — com o próximo passo seguro, sem replug.
    #[test]
    fn get_com_eco_falha_sem_escrever_e_o_json_diz_o_motivo() {
        let mut board = FakeLayer::new();
        board.read_error = Some(ECHO_WIRE.to_string());
        let parsed = args("3151 5030 --get --json");
        let error = execute(&mut board, &parsed, Family::Gen2).expect_err("eco não é camada");
        match &error {
            PerKeyError::ReadFailed { kind, message } => {
                assert_eq!(*kind, ReadFailureKind::Echo);
                assert!(message.contains("eco"), "{message}");
                assert!(message.contains("não respondeu nesta sessão"), "{message}");
                assert!(message.contains("não repluga"), "{message}");
            }
            other => panic!("esperava ReadFailed, veio {other:?}"),
        }
        let json = read_error_json(&parsed, Family::Gen2, &error).expect("JSON do erro");
        assert_eq!(json["sent"], false);
        assert_eq!(json["op"], "get");
        assert_eq!(json["error"]["kind"], "echo");
        assert_eq!(json["error"]["label"], "eco");
        assert_eq!(json["error"]["opcode"], "0x8c");
        let step = json["error"]["next_step"].as_str().expect("next_step");
        assert!(step.contains("não respondeu nesta sessão"), "{step}");
        assert!(step.contains("não repluga"), "{step}");
        assert!(board.writes.is_empty(), "leitura falhou: nada foi escrito");
        assert_eq!(board.reads, 0, "a leitura que falhou não conta como lida");
    }

    /// Divergência de opcode não é eco: a mensagem e o JSON dizem outra coisa.
    #[test]
    fn get_com_opcode_divergente_fala_divergencia_e_nao_eco() {
        let mut board = FakeLayer::new();
        board.read_error = Some(OPCODE_WIRE.to_string());
        let parsed = args("3151 5030 --get --json");
        let error = execute(&mut board, &parsed, Family::Gen2).expect_err("opcode não é camada");
        let PerKeyError::ReadFailed { kind, message } = &error else {
            panic!("esperava ReadFailed, veio {error:?}");
        };
        assert_eq!(*kind, ReadFailureKind::OpcodeMismatch);
        assert!(message.contains("divergência de opcode"), "{message}");
        assert!(!message.contains("(eco)"), "{message}");
        let json = read_error_json(&parsed, Family::Gen2, &error).expect("JSON do erro");
        assert_eq!(json["error"]["kind"], "opcode_mismatch");
        assert_eq!(json["error"]["label"], "divergência de opcode");
        assert!(board.writes.is_empty());
    }

    /// `--set --yes` também não escreve quando a leitura falhou: o plano exige
    /// a base, e a base é a leitura.
    #[test]
    fn set_com_leitura_em_eco_nao_oferece_nem_envia_escrita() {
        let mut board = FakeLayer::new();
        board.read_error = Some(ECHO_WIRE.to_string());
        let parsed = args("3151 5030 --set Q=ff0000 --yes --verify");
        let error = execute(&mut board, &parsed, Family::Gen2)
            .expect_err("sem leitura não há escrita");
        assert!(matches!(
            error,
            PerKeyError::ReadFailed {
                kind: ReadFailureKind::Echo,
                ..
            }
        ));
        assert!(board.writes.is_empty(), "nenhum frame de 0x0C saiu");
        // JSON de erro só existe para leitura; outros erros não ganham formato.
        let usage = PerKeyError::Usage("x".to_string());
        assert!(read_error_json(&parsed, Family::Gen2, &usage).is_none());
    }

    fn split(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }
}
