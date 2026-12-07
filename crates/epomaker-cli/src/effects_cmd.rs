//! `effects` and `sled` — the vendor's lighting tables, typed, and the
//! side-light command the codec had but the CLI did not reach.
//!
//! Both pieces come from the vendor's own device classes, not from the old
//! attack-shark document:
//!
//! * main effects — `LightList` in `1ce4de03.js` (gen2, ids `0..=25`) and
//!   `a44a7b2b.js` (yc500, ids `0..=24` plus `66` for `LightUserColor`);
//! * side light — `setSideLightSetting` in `1ce4de03.js` (gen2,
//!   `{0,1,2,3,4,5,6,14,15}`) and `SIDELIGHTLIST` in `a44a7b2b.js` (yc500,
//!   `{0,1,2,3,4,5,20,21,22}`);
//! * power save — not a command: `i[4]` of the yc500 `SET_KBOPTION 0x06`
//!   (`kboption::encode_power_save`). gen2 has no such byte.
//!
//! `Random Color` is a UI brush / the `dazzle` nibble, not an opcode, so it gets
//! no builder here: inventing a byte for it would be worse than saying so.
//!
//! `sled` follows the same discipline as `lighting`: without `--yes` nothing is
//! sent, `--plan` wins over `--yes`, and a write is one frame plus a read-back
//! that is compared.

use std::process::ExitCode;

use royuan_codec::effects::{sled_range, Effect, SledEffect};
use royuan_codec::{opcodes::Family, Error as CodecError, Rgb, SledParam};

use crate::profile_cmd::{
    self, hex, option_value, parse_id, read_checked, Board, CfgError, ClosedBoard, HidBoard,
    Outcome, WRITE_GAP_AFTER_MS, WRITE_GAP_BEFORE_MS,
};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.effects")
}

pub fn sled_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.sled")
}

/// One side-light write, before it becomes a [`SledParam`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sled {
    pub effect: SledEffect,
    pub speed: u8,
    pub brightness: u8,
    pub option: u8,
    pub dazzle: bool,
    pub rgb: Rgb,
}

impl Sled {
    pub fn to_param(&self) -> SledParam {
        SledParam::new(
            self.effect,
            self.speed,
            self.brightness,
            self.option,
            self.dazzle,
            self.rgb,
        )
    }

    pub fn describe(&self) -> String {
        rust_i18n::t!(
            "cli.effects.side_light_speed_brightness_option_colour",
            a0 = self.effect.key(),
            a1 = self.effect.en(),
            a2 = self.effect.zh(),
            a3 = self.speed,
            a4 = self.brightness,
            a5 = self.option,
            a6 = if self.dazzle {
                "dazzle".to_string()
            } else {
                rust_i18n::t!("cli.effects.fixed_colour").into_owned()
            },
            a7 = format!("{:02x}", self.rgb.r),
            a8 = format!("{:02x}", self.rgb.g),
            a9 = format!("{:02x}", self.rgb.b)
        )
        .to_string()
    }
}

/// The family filter of the listing command.
pub fn family_filter(args: &[String]) -> Result<Option<Family>, String> {
    let mut wanted = None;
    for arg in args {
        let value = arg.strip_prefix("--family=").unwrap_or(arg.as_str());
        match value.to_ascii_lowercase().as_str() {
            "gen2" => wanted = Some(Family::Gen2),
            "yc500" | "ycc500" => wanted = Some(Family::Yc500),
            "all" | "" => wanted = None,
            other if other.starts_with('-') => {
                return Err(rust_i18n::t!("cli.cli.unknown_flag", a0 = other).to_string());
            }
            other => {
                return Err(rust_i18n::t!(
                    "cli.effects.unknown_family_use_gen2_yc500_all",
                    a0 = format!("{:?}", other)
                )
                .to_string())
            }
        }
    }
    Ok(wanted)
}

/// The whole listing as text, so a test can assert on it without a TTY.
pub fn render_effects(filter: Option<Family>) -> String {
    let families: &[Family] = match filter {
        Some(Family::Gen2) => &[Family::Gen2],
        Some(Family::Yc500) => &[Family::Yc500],
        None => &[Family::Gen2, Family::Yc500],
    };
    let mut out = String::from(rust_i18n::t!("cli.effects.led_effects_of_the_mode_field"));
    for family in families {
        let table = Effect::table(*family);
        out.push_str(
            &rust_i18n::t!(
                "cli.effects.effects_ids",
                a0 = family.name(),
                a1 = table.len(),
                a2 = royuan_codec::effects::mode_range(*family)
            )
            .to_string(),
        );
        out.push_str(&rust_i18n::t!("cli.effects.id_vendor_key_en_zh"));
        for (id, effect) in table {
            out.push_str(&format!(
                "  {id:>2}  {:<22}  {:<20}  {}\n",
                effect.key(),
                effect.en(),
                effect.zh()
            ));
        }
        let sled = SledEffect::table(*family);
        out.push_str(
            &rust_i18n::t!(
                "cli.effects.side_light_set_sledparam_0x08_effects",
                a0 = sled.len(),
                a1 = sled_range(*family)
            )
            .to_string(),
        );
        for (id, effect) in sled {
            out.push_str(&format!(
                "  {id:>2}  {:<22}  {:<20}  {}\n",
                effect.key(),
                effect.en(),
                effect.zh()
            ));
        }
    }
    out
}

pub fn effects_cli(args: &[String]) -> ExitCode {
    if profile_cmd::has(args, "--help") || profile_cmd::has(args, "-h") {
        print!("{}", help());
        return ExitCode::SUCCESS;
    }
    match family_filter(args) {
        Ok(filter) => {
            print!("{}", render_effects(filter));
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = message));
            ExitCode::FAILURE
        }
    }
}

fn parse_sled(text: &str, family: Family) -> Result<Sled, CfgError> {
    let mut effect = None;
    let mut speed = None;
    let mut brightness = None;
    let mut option = 0u8;
    let mut dazzle = false;
    let mut rgb = [None; 3];
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=').ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!(
                    "cli.effects.set_expects_key_value_got",
                    a0 = format!("{:?}", part)
                )
                .to_string(),
            )
        })?;
        match key.trim().to_ascii_lowercase().as_str() {
            "effect" => {
                let value = value.trim();
                let found = value
                    .parse::<u8>()
                    .ok()
                    .and_then(|id| SledEffect::from_id(family, id).ok())
                    .or_else(|| SledEffect::from_label(value));
                let chosen = found.ok_or_else(|| {
                    CfgError::Usage(
                        rust_i18n::t!(
                            "cli.effects.effect_does_not_exist_in_side",
                            a0 = format!("{:?}", value),
                            a1 = family.name(),
                            a2 = sled_range(family)
                        )
                        .to_string(),
                    )
                })?;
                // A label can exist in the union and still have no id here.
                chosen.id(family).map_err(|_| {
                    CfgError::Usage(
                        rust_i18n::t!(
                            "cli.effects.effect_does_not_exist_in_side",
                            a0 = format!("{:?}", value),
                            a1 = family.name(),
                            a2 = sled_range(family)
                        )
                        .to_string(),
                    )
                })?;
                effect = Some(chosen);
            }
            "speed" => speed = Some(decimal(value, 4, "speed")? as u8),
            "brightness" => brightness = Some(decimal(value, 4, "brightness")? as u8),
            "option" => option = decimal(value, 15, "option")? as u8,
            "dazzle" => dazzle = decimal(value, 1, "dazzle")? != 0,
            "color" => {
                let [r, g, b] = parse_colour(value)?;
                rgb = [Some(r), Some(g), Some(b)];
            }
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
                        "cli.effects.set_does_not_know_use_effect",
                        a0 = format!("{:?}", other)
                    )
                    .to_string(),
                ))
            }
        }
    }
    let (Some(effect), Some(speed), Some(brightness)) = (effect, speed, brightness) else {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.effects.set_needs_effect_speed_and_brightness").to_string(),
        ));
    };
    let (Some(r), Some(g), Some(b)) = (rgb[0], rgb[1], rgb[2]) else {
        return Err(CfgError::Usage(
            rust_i18n::t!("cli.effects.set_needs_color_rrggbb_or_r").to_string(),
        ));
    };
    Ok(Sled {
        effect,
        speed,
        brightness,
        option,
        dazzle,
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

fn parse_colour(text: &str) -> Result<[u8; 3], CfgError> {
    let clean = text.trim().trim_start_matches('#').trim_start_matches("0x");
    if clean.len() != 6 {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.effects.color_is_not_rrggbb",
                a0 = format!("{:?}", text)
            )
            .to_string(),
        ));
    }
    let mut out = [0u8; 3];
    for (slot, pair) in out.iter_mut().zip(clean.as_bytes().chunks(2)) {
        let pair = std::str::from_utf8(pair).map_err(|_| {
            CfgError::Usage(
                rust_i18n::t!("cli.effects.color_is_not_hex", a0 = format!("{:?}", text))
                    .to_string(),
            )
        })?;
        *slot = u8::from_str_radix(pair, 16).map_err(|_| {
            CfgError::Usage(
                rust_i18n::t!("cli.effects.color_is_not_hex", a0 = format!("{:?}", text))
                    .to_string(),
            )
        })?;
    }
    Ok(out)
}

pub fn sled_cli(args: &[String], family: Family) -> ExitCode {
    if profile_cmd::has(args, "--help") || profile_cmd::has(args, "-h") {
        print!("{}", sled_help());
        return ExitCode::SUCCESS;
    }
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_sled_vid_pid_get")
        );
        return ExitCode::FAILURE;
    };
    let set = match option_value(args, "--set") {
        Some(text) => match parse_sled(text, family) {
            Ok(set) => Some(set),
            Err(error) => {
                eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    if set.is_some() && profile_cmd::has(args, "--get") {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.effects.error_get_reads_and_set_writes")
        );
        return ExitCode::FAILURE;
    }
    let plan_only = profile_cmd::has(args, "--plan");
    let yes = profile_cmd::has(args, "--yes");
    let args = Args {
        plan_only,
        yes,
        set,
    };
    let result = if args.set.is_some() && (plan_only || !yes) {
        let mut closed = ClosedBoard;
        run_with_board(&mut closed, family, &args)
    } else {
        match HidBoard::open(vid, pid) {
            Ok(mut board) => run_with_board(&mut board, family, &args),
            Err(error) => Err(error),
        }
    };
    match result {
        Ok(outcome) if outcome.unsupported.is_empty() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Args {
    pub plan_only: bool,
    pub yes: bool,
    pub set: Option<Sled>,
}

fn run_with_board(board: &mut dyn Board, family: Family, args: &Args) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    let Some(set) = &args.set else {
        let current = read_sled(board, family)?;
        println!(
            "{}",
            rust_i18n::t!("cli.effects.side_light", a0 = describe(&current))
        );
        return Ok(outcome);
    };
    let param = set.to_param();
    let frame = param
        .encode_set(family)
        .map_err(|error| CfgError::Usage(error.to_string()))?;
    if args.plan_only || !args.yes {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.effects.plan_side_light_change_1_write",
                a0 = family.name()
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.effects.read_1_get_sledparam_0x88_the")
        );
        println!(
            "{}",
            rust_i18n::t!("cli.effects.write_set_sledparam_0x08", a0 = set.describe())
        );
        println!(
            "{}",
            rust_i18n::t!("cli.effects.read_2_get_sledparam_0x88_the")
        );
        println!(
            "{}",
            rust_i18n::t!("cli.common.frame_2", a0 = hex(&frame[..9]))
        );
        println!("  {}", profile_cmd::cadence_line());
        println!(
            "{}",
            rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
        );
        return Ok(outcome);
    }
    let before = read_sled(board, family)?;
    println!(
        "{}",
        rust_i18n::t!("cli.effects.side_light_before", a0 = describe(&before))
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..9]))
    );
    board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
    outcome.writes += 1;
    let after = read_sled(board, family)?;
    println!(
        "{}",
        rust_i18n::t!("cli.common.read_back", a0 = describe(&after))
    );
    if after != param {
        return Err(CfgError::Mismatch {
            command: "SET_SLEDPARAM",
            expected: set.describe(),
            found: describe(&after),
        });
    }
    println!(
        "{}",
        rust_i18n::t!("cli.effects.verdict_the_side_light_changed_in")
    );
    Ok(outcome)
}

fn describe(param: &SledParam) -> String {
    rust_i18n::t!(
        "cli.effects.speed_brightness_option_colour",
        a0 = param.effect.key(),
        a1 = param.effect.en(),
        a2 = param.speed,
        a3 = param.brightness,
        a4 = param.option,
        a5 = if param.dazzle {
            "dazzle".to_string()
        } else {
            rust_i18n::t!("cli.effects.fixed_colour").into_owned()
        },
        a6 = format!("{:02x}", param.rgb.r),
        a7 = format!("{:02x}", param.rgb.g),
        a8 = format!("{:02x}", param.rgb.b)
    )
    .to_string()
}

fn read_sled(board: &mut dyn Board, family: Family) -> Result<SledParam, CfgError> {
    let request = SledParam::request(family);
    let reply = read_checked(board, &request, "GET_SLEDPARAM")?;
    SledParam::decode(family, &reply).map_err(|error: CodecError| {
        CfgError::Hw(
            rust_i18n::t!("cli.effects.get_sledparam_outside_the_layout", a0 = error).to_string(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::frame::{checksum_bit8, frame_with, Report};
    use royuan_codec::REPORT_LEN;

    #[test]
    fn a_lista_traz_as_duas_familias_e_o_id_66() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let text = render_effects(None);
        assert!(text.contains("gen2 — 26 efeitos, ids 0..=25"), "{text}");
        assert!(
            text.contains("yc500 — 26 efeitos, ids 0..=24 plus 66"),
            "{text}"
        );
        assert!(text.contains("LightFireWorks"), "{text}");
        assert!(text.contains("灯效编辑"), "{text}");
        // A luz lateral mostra tabelas diferentes, não uma média.
        assert!(text.contains("LightRaindrop"), "{text}");
        assert!(text.contains("LightMusicFollow3"), "{text}");
        let gen2 = render_effects(Some(Family::Gen2));
        assert!(!gen2.contains("yc500 —"), "{gen2}");
    }

    #[test]
    fn familia_desconhecida_falha() {
        assert!(family_filter(&["gen2".to_string()]).is_ok());
        assert!(family_filter(&["yc500".to_string()]).is_ok());
        assert!(family_filter(&["apm".to_string()]).is_err());
    }

    #[test]
    fn o_plano_do_sled_nao_envia_nada() {
        let set = Sled {
            effect: SledEffect::Breathing,
            speed: 2,
            brightness: 3,
            option: 0,
            dazzle: false,
            rgb: Rgb::WHITE,
        };
        let args = Args {
            plan_only: false,
            yes: false,
            set: Some(set),
        };
        let mut closed = ClosedBoard;
        run_with_board(&mut closed, Family::Yc500, &args).expect("plano é sempre Ok");
    }

    #[test]
    fn um_efeito_da_outra_familia_e_recusado_no_parse() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let error = parse_sled(
            "effect=LightScreenColor,speed=1,brightness=2,color=ffffff",
            Family::Gen2,
        )
        .expect_err("ScreenColor não existe no gen2");
        assert!(
            error.to_string().contains("não existe na luz lateral"),
            "{error}"
        );
        let ok = parse_sled(
            "effect=LightScreenColor,speed=1,brightness=2,color=ffffff",
            Family::Yc500,
        )
        .expect("yc500 aceita");
        assert_eq!(ok.effect, SledEffect::ScreenColor);
    }

    #[test]
    fn o_parse_aceita_chave_en_zh_e_id() {
        for text in [
            "effect=LightBreath,speed=1,brightness=2,color=ff0000",
            "effect=Dynamic Breathing,speed=1,brightness=2,color=ff0000",
            "effect=呼吸,speed=1,brightness=2,color=ff0000",
            "effect=2,speed=1,brightness=2,color=ff0000",
        ] {
            let sled = parse_sled(text, Family::Gen2).expect(text);
            assert_eq!(sled.effect, SledEffect::Breathing);
            assert_eq!(sled.rgb, Rgb::new(0xFF, 0, 0));
        }
    }

    /// A board that keeps one side-light state, enough for a write+read test.
    struct SledBoard {
        state: SledParam,
        written: Vec<Report>,
    }

    impl Board for SledBoard {
        fn read(
            &mut self,
            request: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], CfgError> {
            if request[0] != 0x88 {
                return Err(CfgError::Hw(format!(
                    "placa falsa não conhece a leitura 0x{:02x}",
                    request[0]
                )));
            }
            self.state
                .encode_set(Family::Yc500)
                .map_err(|error| CfgError::Hw(error.to_string()))
                .map(|mut frame| {
                    frame[0] = 0x88;
                    frame
                })
        }

        fn write(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _gap_before_ms: u64,
            _gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            if frame[0] != 0x08 {
                return Err(CfgError::Hw(format!(
                    "placa falsa não conhece a escrita 0x{:02x}",
                    frame[0]
                )));
            }
            self.written.push(*frame);
            self.state =
                SledParam::decode(Family::Yc500, frame).map_err(|e| CfgError::Hw(e.to_string()))?;
            Ok(())
        }
    }

    #[test]
    fn a_escrita_do_sled_e_um_frame_e_a_leitura_de_volta_confere() {
        let mut board = SledBoard {
            state: SledParam::new(SledEffect::Off, 1, 2, 0, false, Rgb::new(0, 0, 0)),
            written: Vec::new(),
        };
        let set = Sled {
            effect: SledEffect::MusicFollow3,
            speed: 3,
            brightness: 4,
            option: 1,
            dazzle: true,
            rgb: Rgb::new(0x11, 0x22, 0x33),
        };
        let args = Args {
            plan_only: false,
            yes: true,
            set: Some(set),
        };
        let outcome = run_with_board(&mut board, Family::Yc500, &args).expect("escrita");
        assert_eq!(outcome.writes, 1);
        assert_eq!(board.written.len(), 1);
        let frame = board.written[0];
        assert_eq!(frame[0], 0x08);
        assert_eq!(frame[1], 20, "LightMusicFollow3 = 20 no yc500");
        assert_eq!(frame[4], 0x10, "option 1, dazzle on -> nibble 0");
        assert_eq!(frame[8], checksum_bit8(&frame), "Bit8 usa bytes 0..=7");
    }

    #[test]
    fn um_frame_fora_da_tabela_da_familia_nao_vira_escrita() {
        // 20 (Music Follow 3) não existe na luz lateral do gen2.
        let set = Sled {
            effect: SledEffect::MusicFollow3,
            speed: 1,
            brightness: 1,
            option: 0,
            dazzle: false,
            rgb: Rgb::WHITE,
        };
        let error = set
            .to_param()
            .encode_set(Family::Gen2)
            .expect_err("recusa tipada");
        assert!(matches!(error, CodecError::EffectUnavailable { .. }));
    }

    #[test]
    fn a_descricao_nao_depende_de_terminal() {
        let text = describe(&SledParam::new(SledEffect::Neon, 2, 3, 0, true, Rgb::WHITE));
        assert!(text.contains("LightNeon"), "{text}");
        assert!(text.contains("dazzle"), "{text}");
        // frame_with is still what the encoder builds on top of.
        let frame = frame_with(0x08, &[]);
        assert_eq!(frame[0], 0x08);
    }
}
