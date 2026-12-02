//! `macro` — listar, mostrar, gravar e apagar macros pelo modelo de texto.
//!
//! O codec (`royuan-codec::macro_edit`) já tinha o modelo editável (`Macro`,
//! `MacroBlock`), o formato de texto que vai e volta (`macro(3) name="Combo"
//! repeat=2: press(A) delay(50) release(A)`) e os frames de página; o que
//! faltava era o caminho até a placa com a disciplina do `apply`.
//!
//! # Como lê
//!
//! `GET_MACRO` (`0x8B`) devolve a macro em páginas de 64 bytes crus — quatro
//! páginas cobrem os 256 bytes do slot (`base_1ce4de03.pretty.js:566-572`).
//! A leitura para na página que carrega a sequência `00 00 00 00` (a condição
//! do vendor, `:1579-1584`). Uma página que volta byte a byte igual ao pedido é
//! eco: a placa não respondeu, e o comando aborta em vez de gravar zeros na
//! imagem.
//!
//! `--list` lê a página 0 de cada um dos 50 slots e só continua lendo as outras
//! páginas dos slots que têm conteúdo — 50 leituras no pior caso vazio, nunca a
//! rajada de 200 que ensurdece a placa.
//!
//! # Como grava
//!
//! Uma macro de 256 bytes vai em páginas de 56 bytes (`0x0B`, cabeçalho
//! `[slot, página, 56, última]` no gen2). O vendor manda **só** as páginas que
//! têm algum byte diferente de zero e não espera resposta: 10 ms antes da
//! primeira, 100 ms depois de cada uma (`_setMacro`, `:718-731`).
//!
//! Depois de gravar, a macro é relida e comparada byte a byte com o que foi
//! enviado. Divergência aborta com [`CfgError::Mismatch`].
//!
//! # Por que `--delete` não envia frame
//!
//! Apagar macro não é operação de fio nesta família: o app do vendor apaga do
//! armazenamento local (ou do banco IoT) e nunca chama a placa — `deleteMacro`
//! (`index.e985458e.js:1591525`) não tem `sendMsg`, e o único escritor,
//! `_setMacro`, manda zero frames para um slot todo zero. O comando diz isso na
//! cara: apaga só o modelo local e **não** alega ter apagado a flash. O slot
//! continua na placa até uma escrita posterior sobrescrever as páginas.

use epomaker_hid::REPORT_LEN;

use royuan_codec::{
    macro_blob::{encode_macro_read, join_macro_pages, macro_page_is_terminal, MACRO_READ_PAGES},
    macro_edit::{key_name, Macro, MacroBlock, MACRO_SLOTS, PAGES, PAGE_PAYLOAD, SLOT_BYTES},
    opcodes::{Family, Os},
    read::Framing,
};

use crate::profile_cmd::{
    has, hex, Board, CfgError, ClosedBoard, HidBoard, Outcome, READ_SETTLE_MS, UNVERIFIED,
    WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub const HELP: &str = r#"epomaker macro — macros do teclado pelo modelo de texto do codec

USAGE:
    epomaker macro VID PID [--list] [--show N] [--set N --text 'LINHA'] [--delete N]
                           [--plan|--yes] [--profile N] [--os win|mac|ios|android]
                           [--gap-ms N] [--family F]

Leituras:
    --list        página 0 de cada um dos 50 slots; os slots com conteúdo têm as
                  outras páginas lidas também, e o resumo é uma linha por macro
    --show N      as quatro páginas do slot N e a macro decodificada, em texto

Escrita:
    --set N --text 'macro(N) name="Combo" repeat=1: press(A) delay(50) release(A)'
                  grava o slot N. A linha é o formato do codec (o mesmo que
                  `--show` imprime), o índice precisa ser N, o slot tem 256
                  bytes e o bloco 50 slots. Um frame por página usada (até 5),
                  cabeçalho gen2 [0x0B, slot, página, 56, última, 0, 0]; dorme
                  10 ms antes da primeira e 100 ms depois de cada; sem esperar
                  resposta. Relê e compara byte a byte.
    --delete N    apaga a macro do modelo local. NÃO HÁ FRAME DE APAGAR: o
                  vendor só apaga localmente e o comando diz isso; nada é
                  enviado e o slot continua na placa até uma escrita posterior.

Sem --yes a escrita imprime o plano em hex e não abre o dispositivo; --plan
vence --yes. --profile N (0..=7) é o perfil cujo bloco de macros é lido;
--os escolhe o byte de sistema das leituras de Fn (aqui só afeta o pedido).
--gap-ms (padrão 40) separa as leituras de uma mesma macro.

--family F (gen2|yc500) escolhe o cabeçalho de página: gen2 usa
[0x0B, slot, página, 56, última, 0, 0] e yc500 [0x0B, slot, 0, 1, página, 0, 0].

Escrita marcada NÃO VERIFICADO EM HARDWARE: os frames vêm do codec
(base_1ce4de03.pretty.js:718-731, ycbase_f756a515.pretty.js:44-55), não de uma
captura nesta placa.
"#;

#[derive(Debug, Clone)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub list: bool,
    pub show: Option<usize>,
    pub set: Option<usize>,
    pub text: Option<String>,
    pub delete: Option<usize>,
    pub plan_only: bool,
    pub yes: bool,
    pub profile: u8,
    pub os: Os,
    pub gap_ms: u64,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            vid: 0,
            pid: 0,
            list: false,
            show: None,
            set: None,
            text: None,
            delete: None,
            plan_only: false,
            yes: false,
            profile: 0,
            os: Os::Win,
            gap_ms: 40,
        }
    }
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    const USAGE: &str = "usage: epomaker macro VID PID [--list] [--show N] \
                         [--set N --text 'LINHA'] [--delete N] [--plan|--yes] [--profile N] \
                         [--os win|mac|ios|android] [--gap-ms N] [--family F]";
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let mut parsed = Args {
        vid,
        pid,
        ..Args::default()
    };
    let mut index = 2;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--list" => parsed.list = true,
            "--plan" => parsed.plan_only = true,
            "--yes" => parsed.yes = true,
            "--family" => index += 1, // consumido pelo main
            "--profile" => {
                let text = value_at(args, index, "--profile")?;
                parsed.profile = profile_number(&text)?;
                index += 1;
            }
            "--gap-ms" => {
                let text = value_at(args, index, "--gap-ms")?;
                parsed.gap_ms = text
                    .parse()
                    .map_err(|_| CfgError::Usage(format!("--gap-ms: {text:?} não é um número")))?;
                index += 1;
            }
            "--os" => {
                let text = value_at(args, index, "--os")?;
                parsed.os = os_named(&text)?;
                index += 1;
            }
            "--show" | "--set" | "--delete" => {
                let text = value_at(args, index, arg)?;
                let slot = slot_index(&text, arg)?;
                match arg {
                    "--show" => parsed.show = Some(slot),
                    "--set" => parsed.set = Some(slot),
                    _ => parsed.delete = Some(slot),
                }
                index += 1;
            }
            "--text" => {
                parsed.text = Some(value_at(args, index, "--text")?);
                index += 1;
            }
            other => {
                return Err(CfgError::Usage(format!(
                    "argumento desconhecido: {other:?}\n{USAGE}"
                )))
            }
        }
        index += 1;
    }
    let actions = [
        parsed.list,
        parsed.show.is_some(),
        parsed.set.is_some(),
        parsed.delete.is_some(),
    ]
    .iter()
    .filter(|used| **used)
    .count();
    if actions > 1 {
        return Err(CfgError::Usage(
            "--list, --show, --set e --delete são exclusivos; escolha um".to_string(),
        ));
    }
    if parsed.set.is_some() && parsed.text.is_none() {
        return Err(CfgError::Usage(
            "--set exige --text 'macro(N) …' com a macro inteira".to_string(),
        ));
    }
    if parsed.text.is_some() && parsed.set.is_none() {
        return Err(CfgError::Usage(
            "--text só vale junto de --set N".to_string(),
        ));
    }
    Ok(parsed)
}

/// O valor de uma flag, recusando a próxima flag como valor.
fn value_at(args: &[String], index: usize, name: &str) -> Result<String, CfgError> {
    args.get(index + 1)
        .filter(|value| !value.starts_with("--"))
        .cloned()
        .ok_or_else(|| CfgError::Usage(format!("{name} exige um valor")))
}

fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(text, 16).ok()
}

fn profile_number(text: &str) -> Result<u8, CfgError> {
    let value = text
        .parse::<u8>()
        .map_err(|_| CfgError::Usage(format!("--profile {text:?} não é um número")))?;
    if value > 7 {
        return Err(CfgError::Usage(format!("perfil {value} fora de 0..=7")));
    }
    Ok(value)
}

fn os_named(text: &str) -> Result<Os, CfgError> {
    match text.to_ascii_lowercase().as_str() {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "ios" => Ok(Os::Ios),
        "android" => Ok(Os::Android),
        other => Err(CfgError::Usage(format!(
            "--os desconhecido: {other}; use win, mac, ios ou android"
        ))),
    }
}

/// `N` de 0..=49, recusando o 50º slot imaginário.
fn slot_index(text: &str, what: &str) -> Result<usize, CfgError> {
    let slot: usize = text
        .trim()
        .parse()
        .map_err(|_| CfgError::Usage(format!("{what}: {text:?} não é um número de slot")))?;
    if slot >= MACRO_SLOTS {
        return Err(CfgError::Usage(format!(
            "{what}: slot {slot} fora de 0..={}: o bloco tem {MACRO_SLOTS} slots de {SLOT_BYTES} \
             bytes",
            MACRO_SLOTS - 1
        )));
    }
    Ok(slot)
}

// ---------------------------------------------------------------------------
// Execução
// ---------------------------------------------------------------------------

pub fn run(args: &Args, family: Family) -> Result<Outcome, CfgError> {
    let writes = args.set.is_some();
    if args.plan_only || (writes && !args.yes) {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, family, args);
    }
    let mut board = HidBoard::open(args.vid, args.pid)?;
    run_with_board(&mut board, family, args)
}

fn run_with_board(board: &mut dyn Board, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    if args.list {
        if args.plan_only {
            println!(
                "plano: --list lê a página 0 de {MACRO_SLOTS} slots (um frame cada) e as demais \
                 páginas só dos slots com conteúdo; nada é escrito"
            );
            let request = encode_macro_read(family, 0, 0, Framing::Classic)
                .map_err(|error| CfgError::Usage(error.to_string()))?;
            println!("  frame exemplo: {}", hex(&request[..8]));
            return Ok(outcome);
        }
        let found = list_slots(board, family, args)?;
        if found.is_empty() {
            println!("nenhum slot ocupado nos {MACRO_SLOTS} slots do bloco");
        } else {
            for (slot, mac) in &found {
                println!(
                    "slot {slot:>2}: {:>3} evento(s), {:>3} byte(s), repeat {} — {}",
                    mac.events.len(),
                    mac.wire_len().unwrap_or(0),
                    mac.repeat,
                    mac.to_text(*slot)
                );
            }
            println!("{} slot(s) ocupado(s) de {MACRO_SLOTS}", found.len());
        }
        return Ok(outcome);
    }
    if let Some(slot) = args.show {
        if args.plan_only {
            println!(
                "plano: --show {slot} lê as {MACRO_READ_PAGES} páginas do slot {slot} \
                 (frames 0x8B), nada é escrito"
            );
            for page in 0..MACRO_READ_PAGES {
                let request = encode_macro_read(family, slot as u8, page, Framing::Classic)
                    .map_err(|error| CfgError::Usage(error.to_string()))?;
                println!("  página {page}: {}", hex(&request[..8]));
            }
            return Ok(outcome);
        }
        let (mac, raw) = read_slot(board, family, slot, args.gap_ms)?;
        print_macro(slot, &mac, &raw);
        return Ok(outcome);
    }
    if let Some(slot) = args.set {
        write_slot(board, family, args, slot, &mut outcome)?;
        return Ok(outcome);
    }
    if let Some(slot) = args.delete {
        delete_slot(args, slot, &mut outcome)?;
        return Ok(outcome);
    }
    Err(CfgError::Usage(
        "macro: escolha --list, --show N, --set N --text '…' ou --delete N".to_string(),
    ))
}

fn pause(ms: u64) {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

fn echo_error() -> CfgError {
    CfgError::Unsupported {
        opcode: 0x8B,
        command: "GET_MACRO",
        message: "0x8b GET_MACRO: a placa devolveu o próprio pedido (eco) — não respondeu; \
                  nada foi lido nem escrito. Recoloque o cabo antes de tentar de novo"
            .to_string(),
    }
}

/// As páginas de um slot, da primeira até a página terminal (ou as quatro).
fn read_pages(
    board: &mut dyn Board,
    family: Family,
    slot: usize,
    gap_ms: u64,
    stop_at_terminal: bool,
) -> Result<Vec<[u8; REPORT_LEN]>, CfgError> {
    let mut replies = Vec::new();
    for page in 0..MACRO_READ_PAGES {
        let request = encode_macro_read(family, slot as u8, page, Framing::Classic)
            .map_err(|error| CfgError::Usage(error.to_string()))?;
        if page > 0 {
            pause(gap_ms);
        }
        let reply = board.read(&request, READ_SETTLE_MS)?;
        if reply == request {
            return Err(echo_error());
        }
        replies.push(reply);
        if stop_at_terminal && macro_page_is_terminal(&reply) {
            break;
        }
    }
    Ok(replies)
}

/// Uma macro inteira do slot, já decodificada, com os bytes como vieram.
pub fn read_slot(
    board: &mut dyn Board,
    family: Family,
    slot: usize,
    gap_ms: u64,
) -> Result<(Macro, Vec<u8>), CfgError> {
    let replies = read_pages(board, family, slot, gap_ms, true)?;
    let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
    let read =
        join_macro_pages(slot as u8, &refs).map_err(|error| CfgError::Usage(error.to_string()))?;
    // Slot apagado na flash desta placa é 0xFF em todos os bytes. Decodificar
    // isso como evento daria "127 × press(0xFF)" com repeat 65535 — um slot
    // vazio disfarçado de macro. Vazio é vazio: zero ou 0xFF.
    if slot_is_blank(&read.bytes) {
        return Ok((Macro::new(format!("Macro {}", slot + 1), 0), read.bytes));
    }
    let mac = Macro::decode(&read.bytes, format!("Macro {}", slot + 1))
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    Ok((mac, read.bytes))
}

/// Slot sem macro: só bytes de flash vazia (0x00 nunca escrito, 0xFF apagado).
///
/// Uma macro de verdade sempre tem alguma tecla (0x04..=0xE7) ou um flag
/// (0x80); um slot só de 0x00/0xFF não é macro, mesmo que a leitura tenha
/// parado cedo numa página com quatro zeros.
fn slot_is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0x00 || *byte == 0xFF)
}

/// O slot tem 0xFF (apagado), não só zeros.
fn slot_is_erased(bytes: &[u8]) -> bool {
    slot_is_blank(bytes) && bytes.iter().any(|byte| *byte == 0xFF)
}

/// `--list`: página 0 de cada slot; as demais só para quem tem conteúdo.
pub fn list_slots(
    board: &mut dyn Board,
    family: Family,
    args: &Args,
) -> Result<Vec<(usize, Macro)>, CfgError> {
    let mut found = Vec::new();
    for slot in 0..MACRO_SLOTS {
        if slot > 0 {
            pause(args.gap_ms);
        }
        let request = encode_macro_read(family, slot as u8, 0, Framing::Classic)
            .map_err(|error| CfgError::Usage(error.to_string()))?;
        let reply = board.read(&request, READ_SETTLE_MS)?;
        if reply == request {
            return Err(echo_error());
        }
        if reply.iter().all(|byte| *byte == 0x00 || *byte == 0xFF) {
            continue;
        }
        let (mac, _) = read_slot(board, family, slot, args.gap_ms)?;
        if !mac.is_empty() {
            found.push((slot, mac));
        }
    }
    Ok(found)
}

fn print_macro(slot: usize, mac: &Macro, raw: &[u8]) {
    if slot_is_blank(raw) {
        println!(
            "slot {slot}: vazio ({})",
            if slot_is_erased(raw) {
                "flash apagada, bytes 0x00/0xff"
            } else {
                "todos os bytes zero"
            }
        );
        return;
    }
    println!("slot {slot}: {}", mac.to_text(slot));
    println!(
        "  repeat {} — {} evento(s), {} byte(s) de fio (escrita: até {PAGES} páginas de \
         {PAGE_PAYLOAD} bytes)",
        mac.repeat,
        mac.events.len(),
        mac.wire_len().unwrap_or(0)
    );
    let used = mac.wire_len().unwrap_or(0).min(raw.len());
    if used > 0 {
        println!("  bytes: {}", hex(&raw[..used]));
    }
    let mut names = Vec::new();
    for event in &mac.events {
        if let Some(usage) = event.usage() {
            names.push(key_name(usage));
        }
    }
    if !names.is_empty() {
        println!("  teclas: {}", names.join(" "));
    }
}

/// `--set N --text '…'`: valida, mostra o plano, grava página a página e relê.
fn write_slot(
    board: &mut dyn Board,
    family: Family,
    args: &Args,
    slot: usize,
    outcome: &mut Outcome,
) -> Result<(), CfgError> {
    let text = args.text.as_deref().unwrap_or_default();
    let (index, mac) =
        Macro::parse_text(text).map_err(|error| CfgError::Usage(format!("--text: {error}")))?;
    if index != slot {
        return Err(CfgError::Usage(format!(
            "--text nomeia o slot {index}, mas --set pede {slot}; os dois precisam concordar"
        )));
    }
    // `replace` codifica antes de aceitar: uma macro acima de 256 bytes é
    // recusada aqui, nunca truncada.
    let mut block = MacroBlock::new();
    block
        .replace(slot, mac.clone())
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    let frames = block
        .page_frames(family, args.profile, slot)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    let slot_bytes = block
        .slot_bytes(slot)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    let needed = mac
        .wire_len()
        .map_err(|error| CfgError::Usage(error.to_string()))?;

    if args.plan_only || !args.yes {
        println!(
            "plano: macro no slot {slot} ({}), {} página(s) de 1 frame cada",
            family.name(),
            frames.len()
        );
        println!("  texto: {}", mac.to_text(slot));
        println!(
            "  tamanho: {}/{} bytes do slot — {} evento(s), repeat {}",
            needed,
            SLOT_BYTES,
            mac.events.len(),
            mac.repeat
        );
        for (page, frame) in frames.iter().enumerate() {
            println!(
                "  página {page}: opcode 0x{:02x}, slot {}, {} bytes{}",
                frame[0],
                frame[1],
                frame[3] as usize,
                if frame[4] != 0 { ", última" } else { "" }
            );
            println!("     frame: {}", hex(&frame[..8 + 56]));
        }
        println!(
            "  cadência: {WRITE_GAP_BEFORE_MS} ms antes da primeira, 1 frame por página, \
             {WRITE_GAP_AFTER_MS} ms depois de cada, sem esperar resposta"
        );
        println!(
            "  {UNVERIFIED}: os frames vêm do codec (base_1ce4de03.pretty.js:718-731), não de \
             uma captura nesta placa"
        );
        println!("dry-run: nada foi enviado; use --yes para escrever");
        return Ok(());
    }

    // O "antes" é informativo: o slot pode estar vazio ou ter outra macro.
    match read_slot(board, family, slot, args.gap_ms) {
        Ok((before, _)) if !before.is_empty() => {
            println!("slot {slot} antes: {}", before.to_text(slot))
        }
        Ok(_) => println!("slot {slot} antes: vazio"),
        // Sem ler o "antes" não há como conferir o "depois": um eco aqui é
        // motivo para parar, não para escrever às cegas.
        Err(other) => {
            println!("slot {slot} antes: ilegível — a gravação não acontece");
            return Err(other);
        }
    }

    for (page, frame) in frames.iter().enumerate() {
        println!("frame {page}: {}", hex(&frame[..8 + usize::from(frame[3])]));
        let lead = if page == 0 { WRITE_GAP_BEFORE_MS } else { 0 };
        board.write(frame, lead, WRITE_GAP_AFTER_MS)?;
        outcome.writes += 1;
    }

    let (after, raw) = read_slot(board, family, slot, args.gap_ms)?;
    println!("leitura de volta: {}", after.to_text(slot));
    if raw.len() < needed || raw[..needed] != slot_bytes[..needed] {
        return Err(CfgError::Mismatch {
            command: "SET_MACRO",
            expected: format!("slot {slot} com {needed} byte(s) de fio"),
            found: format!(
                "slot {slot} com {} byte(s) — {}",
                raw.len(),
                hex(&raw[..raw.len().min(needed)])
            ),
        });
    }
    println!(
        "veredito: slot {slot} conferido por leitura ({} byte(s), {} página(s))",
        needed,
        frames.len()
    );
    Ok(())
}

/// `--delete N`: o modelo local, e a verdade sobre o fio.
fn delete_slot(args: &Args, slot: usize, outcome: &mut Outcome) -> Result<(), CfgError> {
    let mut block = MacroBlock::new();
    let existed = block
        .clear(slot)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    let frames = block
        .delete(slot)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    println!("delete slot {slot}: o vendor só apaga localmente — NÃO existe frame de apagar");
    println!(
        "  frames de escrita: {} — nada foi enviado à placa",
        frames.len()
    );
    println!("  o slot {slot} continua na placa até uma escrita posterior sobrescrever as páginas");
    println!(
        "  o modelo local {} o slot; para apagar de verdade, grave uma macro nova no lugar",
        if existed { "liberou" } else { "não tinha" }
    );
    if args.plan_only {
        println!("dry-run: --plan só confirma que não há nada a enviar");
    }
    let _ = outcome;
    Ok(())
}

/// `epomaker macro ...`: parse + resolve a família + roda.
pub fn cli(args: &[String], family: Family) -> std::process::ExitCode {
    use std::process::ExitCode;
    if has(args, "--help") || has(args, "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("erro: {error}");
            return ExitCode::FAILURE;
        }
    };
    match run(&parsed, family) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::frame::checksum_bit7;
    use royuan_codec::macro_edit::BLOCK_BYTES;

    /// Um teclado gen2 em memória: 12 800 bytes de bloco de macro.
    pub struct FakeMacroBoard {
        pub storage: Vec<u8>,
        pub echoes: Vec<u8>,
        pub ignore_writes: bool,
        pub reads: Vec<[u8; REPORT_LEN]>,
        pub writes: Vec<([u8; REPORT_LEN], u64, u64)>,
    }

    impl FakeMacroBoard {
        pub fn new() -> Self {
            Self {
                storage: vec![0u8; BLOCK_BYTES],
                echoes: Vec::new(),
                ignore_writes: false,
                reads: Vec::new(),
                writes: Vec::new(),
            }
        }

        pub fn with_macro(slot: usize, mac: &Macro) -> Self {
            let mut board = Self::new();
            let bytes = mac.encode_slot().expect("macro válida");
            board.storage[slot * SLOT_BYTES..(slot + 1) * SLOT_BYTES].copy_from_slice(&bytes);
            board
        }

        pub fn echoing(mut self, opcode: u8) -> Self {
            self.echoes.push(opcode);
            self
        }

        pub fn write_count(&self) -> usize {
            self.writes.len()
        }

        pub fn written(&self) -> Vec<[u8; REPORT_LEN]> {
            self.writes.iter().map(|(frame, _, _)| *frame).collect()
        }
    }

    impl Board for FakeMacroBoard {
        fn read(
            &mut self,
            request: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], CfgError> {
            self.reads.push(*request);
            if self.echoes.contains(&request[0]) {
                return Ok(*request);
            }
            if request[0] != 0x8B {
                return Err(CfgError::Hw(format!(
                    "o teclado falso não conhece a leitura 0x{:02x}",
                    request[0]
                )));
            }
            let slot = request[1] as usize;
            let page = request[2] as usize;
            let start = slot * SLOT_BYTES + page * REPORT_LEN;
            let mut reply = [0u8; REPORT_LEN];
            reply.copy_from_slice(&self.storage[start..start + REPORT_LEN]);
            Ok(reply)
        }

        fn write(
            &mut self,
            frame: &[u8; REPORT_LEN],
            gap_before_ms: u64,
            gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            self.writes.push((*frame, gap_before_ms, gap_after_ms));
            if self.ignore_writes {
                return Ok(());
            }
            if frame[0] != 0x0B {
                return Err(CfgError::Hw(format!(
                    "o teclado falso não conhece a escrita 0x{:02x}",
                    frame[0]
                )));
            }
            let slot = frame[1] as usize;
            let page = frame[2] as usize;
            let len = frame[3] as usize;
            let at = slot * SLOT_BYTES + page * PAGE_PAYLOAD;
            // O gen2 manda só as páginas usadas: as anteriores continuam.
            self.storage[at..at + len].copy_from_slice(&frame[8..8 + len]);
            Ok(())
        }
    }

    fn sample_macro() -> Macro {
        Macro::parse_text(
            "macro(3) name=\"Combo\" repeat=2: press(A) delay(50) press(B) release(B)",
        )
        .expect("linha válida")
        .1
    }

    fn args_set(slot: usize, text: &str) -> Args {
        Args {
            vid: 0x3151,
            pid: 0x5030,
            set: Some(slot),
            text: Some(text.to_string()),
            yes: true,
            os: Os::Win,
            gap_ms: 0,
            ..Args::default()
        }
    }

    #[test]
    fn o_plano_do_macro_nao_envia_nada() {
        let mut board = FakeMacroBoard::new();
        let mut args = args_set(3, "macro(3) name=\"X\" repeat=1: press(A) release(A)");
        args.yes = false;
        let outcome = run_with_board(&mut board, Family::Gen2, &args).expect("plano");
        assert_eq!(board.reads.len(), 0);
        assert_eq!(board.write_count(), 0);
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn o_plano_completa_com_placa_fechada() {
        let mut closed = ClosedBoard;
        let mut args = args_set(3, "macro(3) name=\"X\" repeat=1: press(A) release(A)");
        args.yes = false;
        assert!(run_with_board(&mut closed, Family::Gen2, &args).is_ok());
    }

    #[test]
    fn cada_pagina_e_um_frame_com_o_checksum_e_o_cabecalho_do_gen2() {
        let mut board = FakeMacroBoard::new();
        let mac = sample_macro();
        let text = mac.to_text(3);
        let args = args_set(3, &text);
        let outcome = run_with_board(&mut board, Family::Gen2, &args).expect("gravação");
        assert!(outcome.writes >= 1);
        assert_eq!(board.write_count(), outcome.writes);
        let frames = board.written();
        for (page, frame) in frames.iter().enumerate() {
            assert_eq!(frame[0], 0x0B, "SET_MACRO");
            assert_eq!(frame[1], 3, "slot");
            assert_eq!(frame[2], page as u8, "página");
            assert_eq!(frame[3], 56, "56 bytes por página");
            assert_eq!(frame[4], u8::from(page + 1 == frames.len()), "última");
            assert_eq!(&frame[5..7], &[0, 0], "reservado zero");
            assert_eq!(frame[7], checksum_bit7(frame), "checksum do byte 7");
            let (_, lead, tail) = board.writes[page];
            assert_eq!(
                lead,
                if page == 0 { WRITE_GAP_BEFORE_MS } else { 0 },
                "10 ms só antes da primeira"
            );
            assert_eq!(tail, WRITE_GAP_AFTER_MS, "100 ms depois de cada");
        }
        // E a placa ficou com a macro certa.
        let stored = &board.storage[3 * SLOT_BYTES..4 * SLOT_BYTES];
        let expected = mac.encode_slot().unwrap();
        assert_eq!(
            &stored[..mac.wire_len().unwrap()],
            &expected[..mac.wire_len().unwrap()]
        );
    }

    #[test]
    fn leitura_de_volta_divergente_aborta() {
        let mut board = FakeMacroBoard::new();
        board.ignore_writes = true;
        let mac = sample_macro();
        let args = args_set(3, &mac.to_text(3));
        let error = run_with_board(&mut board, Family::Gen2, &args).expect_err("divergência");
        assert!(
            matches!(
                error,
                CfgError::Mismatch {
                    command: "SET_MACRO",
                    ..
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn o_eco_aborta_a_gravacao_sem_reenviar() {
        let mut board = FakeMacroBoard::new().echoing(0x8B);
        let args = args_set(3, "macro(3) name=\"X\" repeat=1: press(A) release(A)");
        let error = run_with_board(&mut board, Family::Gen2, &args).expect_err("eco");
        assert!(matches!(error, CfgError::Unsupported { opcode: 0x8B, .. }));
        assert_eq!(
            board.write_count(),
            0,
            "sem o antes legível, não se escreve"
        );
        assert_eq!(board.reads.len(), 1, "um pedido, nenhum retry");
    }

    #[test]
    fn o_delete_nao_envia_frame_e_diz_que_e_local() {
        let mut board = FakeMacroBoard::new();
        let args = Args {
            vid: 0x3151,
            pid: 0x5030,
            delete: Some(3),
            yes: true,
            os: Os::Win,
            gap_ms: 0,
            ..Args::default()
        };
        let outcome = run_with_board(&mut board, Family::Gen2, &args).expect("delete");
        assert_eq!(board.write_count(), 0, "não há frame de apagar");
        assert_eq!(board.reads.len(), 0, "nem leitura: nada é enviado");
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn o_list_le_a_pagina_zero_de_cada_slot_sem_escrever() {
        let mut board = FakeMacroBoard::with_macro(3, &sample_macro());
        let args = Args {
            vid: 0x3151,
            pid: 0x5030,
            list: true,
            yes: false,
            os: Os::Win,
            gap_ms: 0,
            ..Args::default()
        };
        let found = list_slots(&mut board, Family::Gen2, &args).expect("list");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 3);
        assert_eq!(board.write_count(), 0);
        // 50 páginas 0 + as outras páginas do slot ocupado (até completar 4).
        assert!(board.reads.len() >= MACRO_SLOTS, "{}", board.reads.len());
        assert!(board.reads[0..MACRO_SLOTS]
            .iter()
            .all(|frame| frame[2] == 0));
    }

    #[test]
    fn o_show_imprime_a_macro_do_slot() {
        let mut board = FakeMacroBoard::with_macro(7, &sample_macro());
        let (mac, raw) = read_slot(&mut board, Family::Gen2, 7, 0).expect("show");
        assert_eq!(mac.repeat, 2);
        assert_eq!(
            mac.events.len(),
            3,
            "o delay(50) gruda no press(A) que o antecede"
        );
        assert!(!raw.is_empty());
        // O nome não existe no fio: o codec sintetiza `Macro N`, como o vendor.
        assert!(
            mac.to_text(7)
                .starts_with("macro(7) name=\"Macro 8\" repeat=2:"),
            "{}",
            mac.to_text(7)
        );
    }

    #[test]
    fn um_slot_apagado_de_0xff_e_vazio_e_nao_uma_macro() {
        // A HE65 V2 devolve 0xFF em slot apagado; decodificar isso daria
        // "press(0xFF)" 127 vezes com repeat 65535.
        let mut board = FakeMacroBoard::new();
        board.storage[..SLOT_BYTES].fill(0xFF);
        let (mac, raw) = read_slot(&mut board, Family::Gen2, 0, 0).expect("leitura");
        assert!(mac.is_empty(), "{:?}", mac.events.len());
        assert_eq!(mac.repeat, 0);
        assert!(slot_is_erased(&raw));
    }

    #[test]
    fn o_parse_valida_slots_e_o_par_set_text() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert!(parse(&words("3151 5030 --show 49")).is_ok());
        assert!(
            parse(&words("3151 5030 --show 50")).is_err(),
            "50 slots, 0..=49"
        );
        assert!(parse(&words("3151 5030 --set 3")).is_err(), "sem --text");
        assert!(
            parse(&words("3151 5030 --text x")).is_err(),
            "--text sem --set"
        );
        assert!(
            parse(&words("3151 5030 --list --show 1")).is_err(),
            "ações exclusivas"
        );
    }

    #[test]
    fn a_macro_acima_de_256_bytes_e_recusada_antes_do_fio() {
        // 63 eventos longos de 4 bytes não cabem com cabeçalho e terminador.
        let mut text = String::from("macro(1) name=\"Grande\" repeat=1:");
        for _ in 0..70 {
            text.push_str(" press(A) delay(200)");
        }
        let args = args_set(1, &text);
        let mut board = FakeMacroBoard::new();
        run_with_board(&mut board, Family::Gen2, &args).expect_err("grande demais");
        assert_eq!(board.write_count(), 0, "nada chega ao fio");
    }

    #[test]
    fn o_texto_com_indice_diferente_do_set_e_recusado() {
        let args = args_set(3, "macro(4) name=\"X\" repeat=1: press(A) release(A)");
        let mut board = FakeMacroBoard::new();
        let error = run_with_board(&mut board, Family::Gen2, &args).expect_err("índice");
        assert!(error.to_string().contains("slot 4"), "{error}");
    }
}
