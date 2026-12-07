//! `fn-read` — a camada Fn do teclado gen2, página a página, decodificada.
//!
//! O pedido é o frame que a placa mediu: `90 00 00 FF 00 00 00 70` (os `win`,
//! perfil 0, sentinela `0xFF`, página 0) — `base_1ce4de03.pretty.js:1336-1345`
//! e o teste de hardware em `royuan-codec::fn_layer`. A resposta é **dado
//! cru**: o vendor concatena as oito páginas de 64 bytes sem tirar nada
//! (`:1339-1344`), então uma página que começa com `0x90` é eco, não camada.
//!
//! Cada página é um pedaço da camada de 512 bytes = 128 slots de 4 bytes. O
//! comando imprime o slot, os quatro bytes crus e o que o codec decodifica
//! (`KeySlot::decode`): uma tecla HID com nome, um combo, um botão de mouse, um
//! consumer usage, uma macro, um especial — ou "transparente", que na camada Fn
//! quer dizer "cai para a camada base".
//!
//! `--page N` lê só a página N (16 slots) e mostra todos, inclusive os
//! transparentes; sem `--page`, as oito páginas são lidas com `--gap-ms` entre
//! elas e só os slots ligados são impressos, com um resumo.
//!
//! O eco é tratado como informação, não como corrupção: com **todas** as oito
//! páginas em eco o comando diz que a placa não tem camada Fn atrás de `0x90` e
//! aborta; com algumas, avisa quais e segue com as que responderam.

use epomaker_hid::REPORT_LEN;

use royuan_codec::{
    fn_layer::{encode_fn_page, fn_read_frames, FnLayer, FnPage, FN_PAGES},
    keymap::{KeySlot, LayerKind, SlotMeaning},
    macro_edit::key_name,
    opcodes::{Family, Os},
    read::Framing,
};

use crate::profile_cmd::{
    has, hex, unverified, Board, CfgError, ClosedBoard, HidBoard, Outcome, READ_SETTLE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.fn_read")
}

#[derive(Debug, Clone)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub profile: u8,
    pub page: Option<u8>,
    pub os: Os,
    pub plan_only: bool,
    pub gap_ms: u64,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            vid: 0,
            pid: 0,
            profile: 0,
            page: None,
            os: Os::Win,
            plan_only: false,
            gap_ms: 40,
        }
    }
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.fn_read");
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
        match args[index].as_str() {
            "--plan" => parsed.plan_only = true,
            "--family" => index += 1, // consumido pelo main
            "--profile" => {
                let text = value_at(args, index, "--profile")?;
                parsed.profile = number_u8(&text, "--profile", 7)?;
                index += 1;
            }
            "--page" => {
                let text = value_at(args, index, "--page")?;
                parsed.page = Some(number_u8(&text, "--page", FN_PAGES - 1)?);
                index += 1;
            }
            "--os" => {
                let text = value_at(args, index, "--os")?;
                parsed.os = os_named(&text)?;
                index += 1;
            }
            "--gap-ms" => {
                let text = value_at(args, index, "--gap-ms")?;
                parsed.gap_ms = text.parse().map_err(|_| {
                    CfgError::Usage(
                        rust_i18n::t!(
                            "cli.error.gap_ms_is_not_a_number",
                            a0 = format!("{:?}", text)
                        )
                        .to_string(),
                    )
                })?;
                index += 1;
            }
            other => {
                return Err(CfgError::Usage(
                    rust_i18n::t!(
                        "cli.cli.unknown_argument",
                        a0 = format!("{:?}", other),
                        a1 = USAGE
                    )
                    .to_string(),
                ))
            }
        }
        index += 1;
    }
    Ok(parsed)
}

fn value_at(args: &[String], index: usize, name: &str) -> Result<String, CfgError> {
    args.get(index + 1)
        .filter(|value| !value.starts_with("--"))
        .cloned()
        .ok_or_else(|| {
            CfgError::Usage(rust_i18n::t!("cli.error.requires_a_value", a0 = name).to_string())
        })
}

fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(text, 16).ok()
}

fn number_u8(text: &str, what: &str, max: u8) -> Result<u8, CfgError> {
    let value: u8 = text.parse().map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_number",
                a0 = what,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })?;
    if value > max {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.error.outside_0", a0 = what, a1 = value, a2 = max).to_string(),
        ));
    }
    Ok(value)
}

fn os_named(text: &str) -> Result<Os, CfgError> {
    match text.to_ascii_lowercase().as_str() {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "ios" => Ok(Os::Ios),
        "android" => Ok(Os::Android),
        other => Err(CfgError::Usage(
            rust_i18n::t!("cli.cli.os_unknown_use_win_mac_ios", a0 = other).to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Execução
// ---------------------------------------------------------------------------

pub fn run(args: &Args, family: Family) -> Result<Outcome, CfgError> {
    if args.plan_only {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, family, args);
    }
    let mut board = HidBoard::open(args.vid, args.pid)?;
    run_with_board(&mut board, family, args)
}

fn run_with_board(board: &mut dyn Board, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    let outcome = Outcome::default();
    if args.plan_only {
        print_plan(family, args)?;
        return Ok(outcome);
    }
    match args.page {
        Some(page) => {
            let request = request(family, args, page)?;
            let reply = board.read(&request, READ_SETTLE_MS)?;
            let decoded = FnPage::decode(family, page, &reply)
                .map_err(|error| CfgError::Usage(error.to_string()))?;
            print_header(family, args, page, decoded.echoed);
            if decoded.echoed {
                println!(
                    "{}",
                    rust_i18n::t!("cli.fnread.page_echo_of_the_request_itself", a0 = page)
                );
                return Err(CfgError::Unsupported {
                    opcode: 0x90,
                    command: "GET_FN",
                    message: rust_i18n::t!("cli.fnread.0x90_get_fn_page_the_board", a0 = page)
                        .to_string(),
                });
            }
            print_page_slots(page, &decoded.bytes, true);
        }
        None => {
            let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(FN_PAGES as usize);
            for page in 0..FN_PAGES {
                if page > 0 && args.gap_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(args.gap_ms));
                }
                let request = request(family, args, page)?;
                replies.push(board.read(&request, READ_SETTLE_MS)?);
            }
            let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
            let layer = FnLayer::decode(family, args.profile, args.os, &refs)
                .map_err(|error| CfgError::Usage(error.to_string()))?;
            print_header(family, args, 0, layer.echoed_pages > 0);
            if !layer.answered() {
                println!(
                    "{}",
                    rust_i18n::t!("cli.fnread.all_pages_came_back_as_echo", a0 = FN_PAGES)
                );
                return Err(CfgError::Unsupported {
                    opcode: 0x90,
                    command: "GET_FN",
                    message: rust_i18n::t!("cli.fnread.0x90_get_fn_the_pages_came", a0 = FN_PAGES)
                        .to_string(),
                });
            }
            if layer.echoed_pages > 0 {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.fnread.warning_of_page_s_came_back",
                        a0 = layer.echoed_pages,
                        a1 = FN_PAGES
                    )
                );
            }
            let bound = print_layer_slots(&layer.image);
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.fnread.bound_slot_s_in_pages_of",
                    a0 = bound,
                    a1 = FN_PAGES,
                    a2 = layer.image.len() / 4
                )
            );
        }
    }
    Ok(outcome)
}

fn request(family: Family, args: &Args, page: u8) -> Result<[u8; REPORT_LEN], CfgError> {
    encode_fn_page(family, args.profile, args.os, page, Framing::Classic)
        .map_err(|error| CfgError::Usage(error.to_string()))
}

fn print_plan(family: Family, args: &Args) -> Result<(), CfgError> {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.fnread.plan_read_the_fn_layer_0x90",
            a0 = if args.page.is_some() {
                1
            } else {
                FN_PAGES as usize
            }
        )
    );
    match args.page {
        Some(page) => {
            let frame = request(family, args, page)?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.page", a0 = page, a1 = hex(&frame[..8]))
            );
        }
        None => {
            for frame in fn_read_frames(family, args.profile, args.os)
                .map_err(|error| CfgError::Usage(error.to_string()))?
            {
                println!(
                    "{}",
                    rust_i18n::t!("cli.common.page", a0 = frame[4], a1 = hex(&frame[..8]))
                );
            }
        }
    }
    println!(
        "{}",
        rust_i18n::t!("cli.fnread.the_frame_is_what_the_codec", a0 = unverified())
    );
    println!("{}", rust_i18n::t!("cli.fnread.dry_run_plan_does_not_open"));
    Ok(())
}

fn print_header(family: Family, args: &Args, page: u8, any_echo: bool) {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.fnread.fn_layer_family_profile_os",
            a0 = family.name(),
            a1 = args.profile,
            a2 = os_label(args.os),
            a3 = format!("{:02x}", args.os.vendor_byte()),
            a4 = match args.page {
                Some(_) => rust_i18n::t!("cli.fnread.page", a0 = page).to_string(),
                None => rust_i18n::t!("cli.fnread.pages", a0 = FN_PAGES).to_string(),
            }
        )
    );
    if any_echo {
        println!("{}", rust_i18n::t!("cli.fnread.there_are_echoed_page_s_in"));
    }
}

fn os_label(os: Os) -> &'static str {
    match os {
        Os::Win => "win",
        Os::Mac => "mac",
        Os::Ios => "ios",
        Os::Android => "android",
    }
}

/// Os quatro bytes de um slot, decodificados.
fn describe_slot(slot: &[u8]) -> (KeySlot, String) {
    let mut bytes = [0u8; 4];
    let len = slot.len().min(4);
    bytes[..len].copy_from_slice(&slot[..len]);
    let key = KeySlot::decode(bytes);
    let text = match key {
        KeySlot::None => match key.meaning(LayerKind::Fn) {
            SlotMeaning::Transparent => {
                rust_i18n::t!("cli.fnread.transparent_falls_to_base").to_string()
            }
            SlotMeaning::Dead => rust_i18n::t!("cli.fnread.no_function").to_string(),
            SlotMeaning::Bound => rust_i18n::t!("cli.common.on").to_string(),
        },
        KeySlot::Hid { usage } => rust_i18n::t!("cli.fnread.hid", a0 = key_name(usage)).to_string(),
        KeySlot::Combo { first, second } => rust_i18n::t!(
            "cli.fnread.combo",
            a0 = key_name(first),
            a1 = key_name(second)
        )
        .to_string(),
        KeySlot::MouseButton { button } => {
            rust_i18n::t!("cli.fnread.mouse_button", a0 = button).to_string()
        }
        KeySlot::Consumer { usage } => {
            rust_i18n::t!("cli.fnread.consumer_0x", a0 = format!("{:04x}", usage)).to_string()
        }
        KeySlot::Macro { mode, index } => rust_i18n::t!(
            "cli.fnread.macro_mode",
            a0 = index,
            a1 = format!("{:?}", mode)
        )
        .to_string(),
        KeySlot::Special(special) => {
            rust_i18n::t!("cli.fnread.special", a0 = format!("{:?}", special)).to_string()
        }
        KeySlot::SnapKey { number, keycode } => rust_i18n::t!(
            "cli.fnread.snapkey_group_key",
            a0 = number,
            a1 = key_name(keycode)
        )
        .to_string(),
        KeySlot::Mds { number, keycode } => rust_i18n::t!(
            "cli.fnread.mds_group_key",
            a0 = number,
            a1 = key_name(keycode)
        )
        .to_string(),
        KeySlot::Raw(bytes) => rust_i18n::t!("cli.fnread.raw", a0 = hex(&bytes)).to_string(),
    };
    (key, text)
}

fn print_page_slots(page: u8, bytes: &[u8; REPORT_LEN], include_transparent: bool) {
    for index in 0..(REPORT_LEN / 4) {
        let at = index * 4;
        let (key, text) = describe_slot(&bytes[at..at + 4]);
        if !include_transparent && key.is_none() {
            continue;
        }
        let slot = usize::from(page) * (REPORT_LEN / 4) + index;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.fnread.slot",
                a0 = format!("{:>3}", slot),
                a1 = hex(&bytes[at..at + 4]),
                a2 = text
            )
        );
    }
}

fn print_layer_slots(image: &[u8]) -> usize {
    let mut bound = 0;
    for slot in 0..(image.len() / 4) {
        let (key, text) = describe_slot(&image[slot * 4..slot * 4 + 4]);
        if key.is_none() {
            continue;
        }
        bound += 1;
        println!(
            "{}",
            rust_i18n::t!(
                "cli.fnread.slot",
                a0 = format!("{:>3}", slot),
                a1 = hex(&image[slot * 4..slot * 4 + 4]),
                a2 = text
            )
        );
    }
    bound
}

/// `epomaker fn-read ...`: parse + resolve a família + roda.
pub fn cli(args: &[String], family: Family) -> std::process::ExitCode {
    use std::process::ExitCode;
    if has(args, "--help") || has(args, "-h") {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            return ExitCode::FAILURE;
        }
    };
    match run(&parsed, family) {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uma placa gen2 em memória com oito páginas de camada Fn.
    pub struct FakeFnBoard {
        pub pages: Vec<[u8; REPORT_LEN]>,
        pub echo_all: bool,
        pub reads: Vec<[u8; REPORT_LEN]>,
        pub writes: usize,
    }

    impl FakeFnBoard {
        pub fn new() -> Self {
            Self {
                pages: vec![[0u8; REPORT_LEN]; FN_PAGES as usize],
                echo_all: false,
                reads: Vec::new(),
                writes: 0,
            }
        }

        /// Põe um slot HID na página/índice dados.
        pub fn with_key(mut self, page: u8, index: usize, usage: u8) -> Self {
            let at = index * 4;
            self.pages[page as usize][at + 2] = usage;
            self
        }
    }

    impl Board for FakeFnBoard {
        fn read(
            &mut self,
            request: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], CfgError> {
            self.reads.push(*request);
            if self.echo_all {
                return Ok(*request);
            }
            let page = request[4] as usize;
            Ok(self.pages[page])
        }

        fn write(
            &mut self,
            _frame: &[u8; REPORT_LEN],
            _gap_before_ms: u64,
            _gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            self.writes += 1;
            Err(CfgError::Hw(
                "fn-read não escreve: a placa falsa recusou a escrita".to_string(),
            ))
        }
    }

    #[test]
    fn o_frame_default_e_o_que_a_he65_v2_mede() {
        let args = Args::default();
        let frame = request(Family::Gen2, &args, 0).unwrap();
        assert_eq!(
            &frame[..8],
            &[0x90, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x70]
        );
        assert!(frame[8..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn o_plano_nao_le_nem_escreve() {
        let mut board = FakeFnBoard::new();
        let mut args = Args::default();
        args.plan_only = true;
        run_with_board(&mut board, Family::Gen2, &args).expect("plano");
        assert_eq!(board.reads.len(), 0);
        assert_eq!(board.writes, 0);
    }

    #[test]
    fn o_plano_completa_com_uma_placa_fechada() {
        let mut closed = ClosedBoard;
        let args = Args {
            plan_only: true,
            ..Args::default()
        };
        assert!(run_with_board(&mut closed, Family::Gen2, &args).is_ok());
    }

    #[test]
    fn a_camada_inteira_le_oito_paginas_e_decodifica() {
        let mut board = FakeFnBoard::new().with_key(0, 1, 0x04);
        let board = &mut board;
        board.pages[2][8 + 2] = 0x05; // página 2, slot 2 (índice 2) = B
        let args = Args::default();
        run_with_board(board, Family::Gen2, &args).expect("leitura");
        assert_eq!(board.reads.len(), FN_PAGES as usize);
        assert_eq!(board.writes, 0);
        let pages: Vec<u8> = board.reads.iter().map(|frame| frame[4]).collect();
        assert_eq!(
            pages,
            vec![0, 1, 2, 3, 4, 5, 6, 7],
            "página 0..7, uma leitura cada"
        );
    }

    #[test]
    fn cada_pedido_leva_o_os_e_o_perfil_pedidos() {
        let mut board = FakeFnBoard::new();
        let args = Args {
            profile: 3,
            os: Os::Android,
            ..Args::default()
        };
        run_with_board(&mut board, Family::Gen2, &args).expect("leitura");
        for frame in &board.reads {
            assert_eq!(frame[0], 0x90);
            assert_eq!(frame[1], 0x03, "android = 3 no byte do vendor");
            assert_eq!(frame[2], 3, "perfil");
            assert_eq!(frame[3], 0xFF, "sentinela");
        }
    }

    #[test]
    fn a_pagina_unica_le_so_ela_e_mostra_os_transparentes() {
        let mut board = FakeFnBoard::new().with_key(4, 0, 0x04);
        let args = Args {
            page: Some(4),
            ..Args::default()
        };
        run_with_board(&mut board, Family::Gen2, &args).expect("página 4");
        assert_eq!(board.reads.len(), 1);
        assert_eq!(board.reads[0][4], 4);
        assert_eq!(board.reads[0][3], 0xFF);
    }

    #[test]
    fn todas_as_paginas_em_eco_abortam_com_a_razao() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = FakeFnBoard::new();
        board.echo_all = true;
        let error =
            run_with_board(&mut board, Family::Gen2, &Args::default()).expect_err("sem camada Fn");
        match &error {
            CfgError::Unsupported {
                opcode, message, ..
            } => {
                assert_eq!(*opcode, 0x90);
                assert!(
                    message.contains("eco") || message.contains("próprio pedido"),
                    "{message}"
                );
            }
            other => panic!("esperava Unsupported, veio {other:?}"),
        }
        assert_eq!(
            board.reads.len(),
            FN_PAGES as usize,
            "uma leitura por página, sem retry"
        );
    }

    #[test]
    fn a_pagina_unica_em_eco_aborta() {
        let mut board = FakeFnBoard::new();
        board.echo_all = true;
        let args = Args {
            page: Some(0),
            ..Args::default()
        };
        let error = run_with_board(&mut board, Family::Gen2, &args).expect_err("eco");
        assert!(matches!(error, CfgError::Unsupported { opcode: 0x90, .. }));
        assert_eq!(board.reads.len(), 1);
    }

    #[test]
    fn os_slots_decodificados_batem_com_os_bytes() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
                                                                   // slot 1 = [00 00 04 00] = A; slot 2 = [00 00 00 00] = transparente.
        let (key, text) = describe_slot(&[0x00, 0x00, 0x04, 0x00]);
        assert!(matches!(key, KeySlot::Hid { usage: 0x04 }));
        assert_eq!(text, "HID A");
        let (key, text) = describe_slot(&[0x00, 0x00, 0x00, 0x00]);
        assert!(key.is_none());
        assert_eq!(text, "transparente (cai para a base)");
    }

    #[test]
    fn o_parse_recusa_pagina_oito_e_perfil_nove() {
        let words = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert!(parse(&words("3151 5030 --page 7")).is_ok());
        assert!(parse(&words("3151 5030 --page 8")).is_err());
        assert!(parse(&words("3151 5030 --profile 8")).is_err());
        assert!(parse(&words("3151 5030 --os freedos")).is_err());
    }
}
