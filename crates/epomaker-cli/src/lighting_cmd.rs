//! `lighting` — o `GET/SET_LEDPARAM`, que o codec já modelava e a CLI não
//! alcançava.
//!
//! O frame é `[07|87, modo, velocidade, brilho, (opção<<4)|flags, R, G, B, ck8]`
//! com três manhas que o codec carrega e este comando não repete:
//!
//! * a velocidade é **invertida** na wire (`4 - host` no gen2, `5 - host` no
//!   yc500) — o usuário digita a escala de host, 0..=4;
//! * branco (`ffffff`) viaja como `fafafa` e volta como branco;
//! * o nibble de flags é por placa: 7 fixa a cor do pacote, 8 é arco-íris.
//!
//! Medido na HE65 V2 (`3151:5030`, gen2): `0x87` responde
//! `04 02 04 08 ff ff ff` — modo 4, velocidade 2, brilho 4, flags 8, branco.
//! É esse o estado que os defaults da placa falsa reproduzem.
//!
//! Escrita: um frame, 10 ms antes e 100 ms depois, leitura de volta e
//! comparação. Sem `--yes`, só o plano em hex.

use epomaker_hid::packet;
use royuan_codec::{led::mode_name, opcodes::Family, Effect, LedFlags, LedParam, Rgb, Speed};

use crate::profile_cmd::{
    self, hex, option_value, parse_id, read_checked, unverified, Board, CfgError, ClosedBoard,
    HidBoard, Outcome, WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.lighting")
}

/// Os campos que `--set` preenche, antes de virar `LedParam`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lighting {
    pub mode: u8,
    pub speed: Speed,
    pub brightness: u8,
    pub option: u8,
    pub flags: LedFlags,
    pub rgb: Rgb,
}

impl Lighting {
    pub fn to_param(&self) -> LedParam {
        LedParam::new(
            self.mode,
            self.speed,
            self.brightness,
            self.option,
            self.flags,
            self.rgb,
        )
    }

    /// A frase que o relatório usa para "antes", "pedido" e "lido".
    pub fn describe(&self) -> String {
        describe(&self.to_param())
    }

    pub fn frame(&self, family: Family) -> Result<[u8; 64], CfgError> {
        // Typed table check: the mode byte is per family, so 66 is yc500-only
        // and 25 is gen2-only. The refusal happens before a frame exists.
        self.to_param()
            .encode_set_checked(family)
            .map_err(|error| CfgError::Usage(error.to_string()))
    }
}

/// O rótulo do modo pelo nome do fornecedor; 66 só existe no yc500, 25 no gen2.
fn effect_label(mode: u8) -> String {
    Effect::from_id(Family::Yc500, mode)
        .or_else(|_| Effect::from_id(Family::Gen2, mode))
        .map(|effect| effect.en().to_string())
        .unwrap_or_else(|_| {
            mode_name(mode).map_or_else(
                || rust_i18n::t!("cli.data.unknown").into_owned(),
                str::to_string,
            )
        })
}

/// Um `LedParam` em português, com o branco dito por extenso.
pub fn describe(param: &LedParam) -> String {
    let colour = format!(
        "{:02x} {:02x} {:02x}",
        param.rgb.r, param.rgb.g, param.rgb.b
    );
    rust_i18n::t!(
        "cli.lighting.mode_speed_4_brightness_colour_flags",
        a0 = param.mode,
        a1 = effect_label(param.mode),
        a2 = param.speed.host(),
        a3 = param.brightness,
        a4 = colour,
        a5 = if param.rgb == Rgb::WHITE {
            rust_i18n::t!("cli.lighting.white_travels_as_fa_fa_fa").into_owned()
        } else {
            String::new()
        },
        a6 = param.flags.code()
    )
    .to_string()
}

#[derive(Debug, Clone, Default)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub plan_only: bool,
    pub yes: bool,
    pub set: Option<Lighting>,
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.lighting");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let set = match option_value(args, "--set") {
        Some(text) => Some(parse_set(text)?),
        None => None,
    };
    if set.is_some() && args.iter().any(|arg| arg == "--get") {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.lighting.get_reads_and_set_writes_pick").to_string(),
        ));
    }
    Ok(Args {
        vid,
        pid,
        plan_only: args.iter().any(|arg| arg == "--plan"),
        yes: args.iter().any(|arg| arg == "--yes"),
        set,
    })
}

fn parse_set(text: &str) -> Result<Lighting, CfgError> {
    let mut mode = None;
    let mut speed = None;
    let mut brightness = None;
    let mut option = 0u8;
    let mut flags = LedFlags::Fixed;
    let mut rgb = [None; 3];
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=').ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.lighting.set_expects_comma_separated_key_value",
                    a0 = format!("{:?}", part)
                )
                .to_string(),
            )
        })?;
        match key.trim().to_ascii_lowercase().as_str() {
            "mode" => mode = Some(decimal(value, 255, "mode")? as u8),
            "speed" => {
                let host = decimal(value, 4, "speed")? as u8;
                speed = Some(Speed::from_host(host).map_err(|error| {
                    CfgError::Usage(rust_i18n::t!("cli.lighting.speed", a0 = error).to_string())
                })?);
            }
            "brightness" => brightness = Some(decimal(value, 255, "brightness")? as u8),
            "flags" => flags = LedFlags::from_code(decimal(value, 15, "flags")? as u8),
            "option" => option = decimal(value, 15, "option")? as u8,
            "r" | "g" | "b" => {
                let slot = match key.trim().to_ascii_lowercase().as_str() {
                    "r" => 0,
                    "g" => 1,
                    _ => 2,
                };
                rgb[slot] = Some(hex_byte(value, key)?);
            }
            other => {
                return Err(CfgError::Usage(
                    rust_i18n::t!(
                        "cli.lighting.set_does_not_know_use_mode",
                        a0 = format!("{:?}", other)
                    )
                    .to_string(),
                ))
            }
        }
    }
    let (Some(mode), Some(speed), Some(brightness)) = (mode, speed, brightness) else {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.lighting.set_needs_mode_speed_and_brightness").to_string(),
        ));
    };
    let (Some(r), Some(g), Some(b)) = (rgb[0], rgb[1], rgb[2]) else {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.lighting.set_needs_all_three_colour_components").to_string(),
        ));
    };
    Ok(Lighting {
        mode,
        speed,
        brightness,
        option,
        flags,
        rgb: Rgb::new(r, g, b),
    })
}

fn decimal(text: &str, max: u64, what: &str) -> Result<u64, CfgError> {
    let text = text.trim();
    let value = text.parse::<u64>().map_err(|_| {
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
            rust_i18n::t!(
                "cli.error.above_the_maximum",
                a0 = what,
                a1 = value,
                a2 = max
            )
            .to_string(),
        ));
    }
    Ok(value)
}

fn hex_byte(text: &str, what: &str) -> Result<u8, CfgError> {
    let clean = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u8::from_str_radix(clean, 16).map_err(|_| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.error.is_not_a_hex_byte",
                a0 = what,
                a1 = format!("{:?}", text)
            )
            .to_string(),
        )
    })
}

/// `epomaker lighting VID PID [--get] [--set ...] [--plan|--yes]`.
pub fn run(vid: u16, pid: u16, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    if args.set.is_some() && (args.plan_only || !args.yes) {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, family, args);
    }
    let mut board = HidBoard::open(vid, pid)?;
    run_with_board(&mut board, family, args)
}

fn run_with_board(board: &mut dyn Board, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    let Some(set) = &args.set else {
        let current = read_lighting(board, family)?;
        println!(
            "{}",
            rust_i18n::t!("cli.lighting.lighting", a0 = describe(&current))
        );
        return Ok(outcome);
    };
    if args.plan_only || !args.yes {
        print_plan(family, set)?;
        return Ok(outcome);
    }
    let before = read_lighting(board, family)?;
    println!(
        "{}",
        rust_i18n::t!("cli.lighting.lighting_before", a0 = describe(&before))
    );
    let frame = set.frame(family)?;
    println!(
        "{}",
        rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..9]))
    );
    board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
    outcome.writes += 1;
    let after = read_lighting(board, family)?;
    println!(
        "{}",
        rust_i18n::t!("cli.common.read_back", a0 = describe(&after))
    );
    if after != set.to_param() {
        return Err(CfgError::Mismatch {
            command: "SET_LEDPARAM",
            expected: set.describe(),
            found: describe(&after),
        });
    }
    println!(
        "{}",
        rust_i18n::t!("cli.lighting.verdict_the_lighting_changed_in_the")
    );
    Ok(outcome)
}

fn read_lighting(board: &mut dyn Board, family: Family) -> Result<LedParam, CfgError> {
    // Pedido selado em byte 7, como todo GET do app; a resposta tem o checksum
    // de 9 bytes (`ck8`), que o decoder do codec não confere.
    let request = packet(family.ledparam_get(), &[]);
    let reply = read_checked(board, &request, "GET_LEDPARAM")?;
    LedParam::decode(family, &reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.lighting.get_ledparam_outside_the_layout", a0 = error).to_string(),
        )
    })
}

fn print_plan(family: Family, set: &Lighting) -> Result<(), CfgError> {
    let frame = set.frame(family)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.lighting.plan_lighting_change_1_write_frame",
            a0 = family.name()
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.lighting.read_1_get_ledparam_0x_the",
            a0 = format!("{:02x}", family.ledparam_get())
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.lighting.write_set_ledparam_0x",
            a0 = format!("{:02x}", family.ledparam_set()),
            a1 = set.describe()
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.lighting.read_2_get_ledparam_0x_the",
            a0 = format!("{:02x}", family.ledparam_get())
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.frame_2", a0 = hex(&frame[..9]))
    );
    println!("  {}", profile_cmd::cadence_line());
    println!(
        "{}",
        rust_i18n::t!("cli.common.no_keymap_is_read_before_the")
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.lighting.the_frame_comes_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_cmd::fake::FakeBoard;

    fn args(set: Lighting) -> Args {
        Args {
            vid: 0x3151,
            pid: 0x5030,
            plan_only: false,
            yes: true,
            set: Some(set),
        }
    }

    fn measured() -> Lighting {
        Lighting {
            mode: 4,
            speed: Speed::from_host(2).expect("velocidade"),
            brightness: 4,
            option: 0,
            flags: LedFlags::Rainbow,
            rgb: Rgb::WHITE,
        }
    }

    #[test]
    fn o_plano_nao_envia_nada() {
        let mut board = FakeBoard::he65_v2();
        let mut parsed = args(measured());
        parsed.yes = false;
        run_with_board(&mut board, Family::Gen2, &parsed).expect("plano");
        assert_eq!(board.reads.len(), 0);
        assert_eq!(board.write_count(), 0);
    }

    #[test]
    fn a_escrita_e_um_frame_com_o_default_medido() {
        let mut board = FakeBoard::he65_v2();
        let outcome = run_with_board(&mut board, Family::Gen2, &args(measured())).expect("escrita");
        assert_eq!(board.write_count(), 1);
        let frame = board.written()[0];
        assert_eq!(
            &frame[..9],
            &[0x07, 4, 2, 4, 0x08, 0xFA, 0xFA, 0xFA, 0xF8],
            "modo 4, velocidade 2, brilho 4, rainbow, branco em fafafa"
        );
        assert_eq!(board.writes[0].1, WRITE_GAP_BEFORE_MS);
        assert_eq!(board.writes[0].2, WRITE_GAP_AFTER_MS);
        assert_eq!(outcome.writes, 1);
        assert_eq!(board.keymap_reads, 0);
    }

    #[test]
    fn o_get_le_o_estado_medido_sem_escrever() {
        let mut board = FakeBoard::he65_v2();
        let mut parsed = args(measured());
        parsed.set = None;
        let outcome = run_with_board(&mut board, Family::Gen2, &parsed).expect("--get");
        assert_eq!(board.write_count(), 0);
        assert_eq!(board.read_opcodes(), vec![0x87]);
        assert_eq!(outcome.unsupported, Vec::<u8>::new());
    }

    #[test]
    fn o_opcode_que_ecoa_vira_nao_suportada_sem_retry() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = FakeBoard::he65_v2().echoing(0x87);
        let error = run_with_board(&mut board, Family::Gen2, &args(measured()))
            .expect_err("eco é erro tipado");
        match &error {
            CfgError::Unsupported {
                opcode, message, ..
            } => {
                assert_eq!(*opcode, 0x87);
                assert!(message.contains("não suportada nesta placa"), "{message}");
            }
            other => panic!("esperava Unsupported, veio {other:?}"),
        }
        assert_eq!(board.reads.len(), 1, "um pedido, nenhum retry");
        assert_eq!(board.write_count(), 0);
    }

    #[test]
    fn leitura_de_volta_divergente_aborta() {
        // O alvo difere do estado da placa e a escrita é ignorada: a leitura de
        // volta tem de acusar, não passar.
        let mut board = FakeBoard::he65_v2();
        board.ignore_writes = true;
        let mut target = measured();
        target.mode = 1;
        target.brightness = 200;
        target.rgb = Rgb::new(0, 0, 0xFF);
        let error = run_with_board(&mut board, Family::Gen2, &args(target))
            .expect_err("divergência aborta");
        match &error {
            CfgError::Mismatch { command, .. } => assert_eq!(*command, "SET_LEDPARAM"),
            other => panic!("esperava Mismatch, veio {other:?}"),
        }
        assert_eq!(board.write_count(), 1);
    }

    #[test]
    fn o_parse_aceita_a_lista_de_campos() {
        let v = |text: &str| {
            text.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let parsed = parse(&v(
            "3151 5030 --set mode=2,speed=3,brightness=200,r=00,g=00,b=ff,flags=7",
        ))
        .expect("parse");
        let set = parsed.set.expect("--set");
        assert_eq!(set.mode, 2);
        assert_eq!(set.speed.host(), 3);
        assert_eq!(set.brightness, 200);
        assert_eq!(set.flags, LedFlags::Fixed);
        assert_eq!(set.rgb, Rgb::new(0, 0, 0xFF));
        assert!(parse(&v("3151 5030 --set mode=2,r=00,g=00,b=ff")).is_err());
        assert!(parse(&v("3151 5030 --set speed=9,brightness=1,r=0,g=0,b=0")).is_err());
    }
}
