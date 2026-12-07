//! `wireless` — conexão 2.4G/Bluetooth como função de keymap, não como comando.
//!
//! O fornecedor não tem `SET_CHANNEL`: troca de canal, 2.4G, wired e pareamento
//! são **funções de tecla** com tag `0x0E`, gravadas por um slot write normal.
//! Este subcomando faz três coisas que não mentem:
//!
//! * `channels` lista os cinco canais Bluetooth e os dois destinos fixos, com os
//!   bytes exatos da tabela do fornecedor.
//! * `status` lê o `0x8F` e mostra o byte de conexão **cru** — o fornecedor o
//!   lê e nunca o interpreta, então a CLI também não inventa um nome.
//! * `plan` monta, em dry-run, o frame de um slot write que troca o link, e diz
//!   na primeira linha que não existe frame de troca de canal.
//!
//! Nada aqui abre HID fora do `status`, e nem o `status` escreve: é um GET.

use std::process::ExitCode;

use epomaker_hid::{Transport, REPORT_LEN};
use royuan_codec::keymap::{self, KeySlot};
use royuan_codec::opcodes::{Family, Os};
use royuan_codec::read::DeviceInfo;
use royuan_codec::wireless::{self, ConnectionFunction, Link, Pairing, WirelessError};

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.wireless")
}

/// Um destino pedido em `plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Channel(u8),
    Pair(Pairing),
    Fixed(Link),
}

#[derive(Debug, Clone)]
struct Plan {
    target: Target,
    slot: u8,
    profile: u8,
    fn_layer: bool,
    os: Os,
    family: Family,
    json: bool,
}

pub fn cli(args: &[String]) -> ExitCode {
    let Some(sub) = args.first().map(String::as_str) else {
        eprintln!("{}", help());
        return ExitCode::from(2);
    };
    match sub {
        "channels" | "list" => channels_cmd(&args[1..]),
        "status" => status_cmd(&args[1..]),
        "plan" | "switch" => plan_cmd(&args[1..]),
        "help" | "--help" | "-h" => {
            println!("{}", help());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.wireless.unknown_wireless_subcommand",
                    a0 = format!("{:?}", other),
                    a1 = help()
                )
            );
            ExitCode::from(2)
        }
    }
}

fn channels_cmd(args: &[String]) -> ExitCode {
    let json = has_flag(args, "--json");
    let rows = wireless::table();
    if json {
        let mut out = String::from("[\n");
        for (index, (function, slot)) in rows.iter().enumerate() {
            let comma = if index + 1 == rows.len() { "" } else { "," };
            out.push_str(&format!(
                "  {{\"label\":\"{}\",\"slot\":[{},{},{},{}]}}{comma}\n",
                escape(&function.label()),
                slot[0],
                slot[1],
                slot[2],
                slot[3]
            ));
        }
        out.push(']');
        println!("{out}");
        return ExitCode::SUCCESS;
    }
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.connection_as_a_key_function_tag")
    );
    for (function, slot) in rows {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.wireless.slot_mode_target",
                a0 = format!("{:<22}", function.label()),
                a1 = hex(&slot),
                a2 = slot[1],
                a3 = slot[2]
            )
        );
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.wireless.bluetooth_channels_bluetooth1_5_target_0x00",
            a0 = wireless::channels()
                .map(|channel| channel.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )
    );
    ExitCode::SUCCESS
}

fn status_cmd(args: &[String]) -> ExitCode {
    let vid = args.first().and_then(|text| parse_id(text));
    let pid = args.get(1).and_then(|text| parse_id(text));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_wireless_status_vid_pid")
        );
        return ExitCode::from(2);
    };
    let json = has_flag(args, "--json");
    let request = wireless::status_request();
    let transport = match Transport::open(vid, pid) {
        Ok(transport) => transport,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.wireless.wireless_status_did_not_open",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid),
                    a2 = error
                )
            );
            return ExitCode::FAILURE;
        }
    };
    let reply = match transport.exchange_raw(request, 20) {
        Ok(reply) if reply == request => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.wireless.wireless_status_the_board_returned_the")
            );
            return ExitCode::FAILURE;
        }
        Ok(reply) => reply,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.wireless.wireless_status_0x8f_no_reply", a0 = error)
            );
            return ExitCode::FAILURE;
        }
    };
    let info = match DeviceInfo::decode(&reply) {
        Ok(info) => info,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.wireless.wireless_status_0x8f_reply_outside_the",
                    a0 = error
                )
            );
            console_hex(&reply);
            return ExitCode::FAILURE;
        }
    };
    let status = wireless::decode_status(&reply).expect("DeviceInfo já decodificou");
    if json {
        println!(
            "{{\"reply\":\"{}\",\"device_id\":{},\"connection_mode\":{},\"connection_name\":null,\
             \"firmware\":\"{}\"}}",
            escape(&hex(&reply[..9])),
            info.device_id,
            status.code,
            info.firmware_string()
        );
        return ExitCode::SUCCESS;
    }
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.reply_0x8f", a0 = hex(&reply[..9]))
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.wireless.device_id_0x",
            a0 = info.device_id,
            a1 = format!("{:08x}", info.device_id)
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.wireless.connection_raw_byte_the_vendor_reads",
            a0 = status.code
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.wireless.firmware_major_minor",
            a0 = info.firmware_string(),
            a1 = info.firmware_major,
            a2 = info.firmware_minor
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.note_2_4g_dongle_status_is")
    );
    ExitCode::SUCCESS
}

fn plan_cmd(args: &[String]) -> ExitCode {
    let parsed = match parse_plan(args) {
        Ok(plan) => plan,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    let (function, slot) = match build(&parsed) {
        Ok(pair) => pair,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.wireless.wireless_plan", a0 = error)
            );
            return ExitCode::from(2);
        }
    };
    let frame = match slot_frame(&parsed, slot) {
        Ok(frame) => frame,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!("cli.wireless.wireless_plan", a0 = error)
            );
            return ExitCode::FAILURE;
        }
    };
    if parsed.json {
        println!(
            "{{\"connection\":\"{}\",\"slot\":[{},{},{},{}],\"frame\":\"{}\",\"family\":\"{}\",\
             \"profile\":{},\"slot_index\":{},\"layer\":\"{}\",\"sent\":false}}",
            escape(&function.label()),
            slot[0],
            slot[1],
            slot[2],
            slot[3],
            escape(&frame),
            parsed.family.name(),
            parsed.profile,
            parsed.slot,
            if parsed.fn_layer { "fn" } else { "base" }
        );
        return ExitCode::SUCCESS;
    }

    match parsed.target {
        Target::Channel(channel) => println!(
            "{}",
            rust_i18n::t!(
                "cli.wireless.command_set_connection_channel_does_not",
                a0 = parsed.family.name(),
                a1 = channel
            )
        ),
        _ => println!(
            "{}",
            rust_i18n::t!(
                "cli.wireless.command_set_connection_channel_does_not_2",
                a0 = parsed.family.name()
            )
        ),
    }
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.plan_write_the_connection_function_into")
    );
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.function", a0 = function.label())
    );
    println!("{}", rust_i18n::t!("cli.wireless.slot", a0 = hex(&slot)));
    println!(
        "{}",
        rust_i18n::t!(
            "cli.wireless.frame_slot_write_profile_slot_commit",
            a0 = frame,
            a1 = if parsed.fn_layer { "Fn" } else { "base" },
            a2 = parsed.profile,
            a3 = parsed.slot,
            a4 = if parsed.family == Family::Gen2 {
                "0x0A"
            } else {
                "0x13"
            }
        )
    );
    println!("{}", rust_i18n::t!("cli.wireless.dry_run_nothing_was_sent"));
    ExitCode::SUCCESS
}

fn build(plan: &Plan) -> Result<(ConnectionFunction, [u8; 4]), WirelessError> {
    match plan.target {
        Target::Channel(channel) => {
            // Valida o canal primeiro: um canal fora de 1..=5 é erro de uso.
            let bytes = wireless::channel_function(channel)?;
            Ok((ConnectionFunction::Link(Link::Bluetooth { channel }), bytes))
        }
        Target::Pair(pairing) => Ok((
            ConnectionFunction::Pair(pairing),
            wireless::pairing_function(pairing),
        )),
        Target::Fixed(link) => {
            let function = ConnectionFunction::Link(link);
            Ok((function, function.encode()?))
        }
    }
}

fn slot_frame(plan: &Plan, slot: [u8; 4]) -> Result<String, royuan_codec::Error> {
    let value = KeySlot::Raw(slot);
    let report = match plan.family {
        Family::Gen2 => {
            keymap::encode_single_slot_gen2(plan.profile, plan.slot, plan.os, true, value)?
        }
        Family::Yc500 => keymap::encode_single_slot_yc500(
            if plan.fn_layer {
                keymap::LayerKind::Fn
            } else {
                keymap::LayerKind::Base
            },
            plan.profile,
            plan.slot,
            value,
        )?,
    };
    Ok(hex(&report[..12]))
}

fn parse_plan(args: &[String]) -> Result<Plan, String> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.wireless_plan");
    let mut target: Option<Target> = None;
    let mut plan = Plan {
        target: Target::Channel(1),
        slot: 16,
        profile: 0,
        fn_layer: false,
        os: Os::Win,
        family: Family::Gen2,
        json: false,
    };
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--json" => plan.json = true,
            "--layer" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                plan.fn_layer = match value.as_str() {
                    "fn" => true,
                    "base" => false,
                    other => {
                        return Err(rust_i18n::t!(
                            "cli.wireless.layer_expects_base_fn_got",
                            a0 = format!("{:?}", other)
                        )
                        .to_string())
                    }
                };
                index += 1;
            }
            "--os" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                plan.os = parse_os(value)?;
                index += 1;
            }
            "--family" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                plan.family = match value.as_str() {
                    "gen2" => Family::Gen2,
                    "yc500" => Family::Yc500,
                    other => {
                        return Err(rust_i18n::t!(
                            "cli.wireless.family_expects_gen2_yc500_got",
                            a0 = format!("{:?}", other)
                        )
                        .to_string())
                    }
                };
                index += 1;
            }
            "--slot" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                plan.slot = number(value, 127, "--slot")?;
                index += 1;
            }
            "--profile" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                plan.profile = number(value, 3, "--profile")?;
                index += 1;
            }
            "--channel" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                let channel = number(value, u8::MAX as u64, "--channel")?;
                target = Some(Target::Channel(channel));
                index += 1;
            }
            "--pair" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                target = Some(Target::Pair(match value.as_str() {
                    "24g" | "2.4g" => Pairing::Wireless24G,
                    "bt" | "bluetooth" => Pairing::Bluetooth,
                    other => {
                        return Err(rust_i18n::t!(
                            "cli.wireless.pair_expects_24g_bt_got",
                            a0 = format!("{:?}", other)
                        )
                        .to_string())
                    }
                }));
                index += 1;
            }
            "--target" => {
                let value = args.get(index + 1).ok_or_else(|| USAGE.to_string())?;
                target = Some(parse_target(value)?);
                index += 1;
            }
            other => {
                if let Some(value) = other.strip_prefix("--channel=") {
                    target = Some(Target::Channel(number(value, u8::MAX as u64, "--channel")?));
                } else if let Some(value) = other.strip_prefix("--pair=") {
                    target = Some(Target::Pair(match value {
                        "24g" | "2.4g" => Pairing::Wireless24G,
                        "bt" | "bluetooth" => Pairing::Bluetooth,
                        _ => {
                            return Err(rust_i18n::t!(
                                "cli.wireless.pair_expects_24g_bt_got",
                                a0 = format!("{:?}", value)
                            )
                            .to_string())
                        }
                    }));
                } else if let Some(value) = other.strip_prefix("--target=") {
                    target = Some(parse_target(value)?);
                } else {
                    return Err(rust_i18n::t!(
                        "cli.cli.unknown_argument",
                        a0 = format!("{:?}", other),
                        a1 = USAGE
                    )
                    .to_string());
                }
            }
        }
        index += 1;
    }
    let target = target.ok_or_else(|| {
        rust_i18n::t!(
            "cli.wireless.wireless_plan_requires_channel_n_pair",
            a0 = USAGE
        )
        .to_string()
    })?;
    plan.target = target;
    Ok(plan)
}

fn parse_target(text: &str) -> Result<Target, String> {
    match text {
        "24g" | "2.4g" => Ok(Target::Fixed(Link::Wireless24G)),
        "wired" | "usb" => Ok(Target::Fixed(Link::Wired)),
        "cycle" | "loop" => Ok(Target::Fixed(Link::Cycle)),
        other => {
            if let Some(channel) = other
                .strip_prefix("bt")
                .and_then(|digits| digits.parse::<u8>().ok())
            {
                Ok(Target::Channel(channel))
            } else {
                Err(rust_i18n::t!(
                    "cli.wireless.target_expects_24g_wired_cycle_bt1",
                    a0 = format!("{:?}", other)
                )
                .to_string())
            }
        }
    }
}

fn parse_os(text: &str) -> Result<Os, String> {
    match text {
        "win" | "windows" => Ok(Os::Win),
        "mac" | "macos" => Ok(Os::Mac),
        "android" => Ok(Os::Android),
        "ios" => Ok(Os::Ios),
        other => Err(rust_i18n::t!(
            "cli.wireless.os_expects_win_mac_android_ios",
            a0 = format!("{:?}", other)
        )
        .to_string()),
    }
}

fn number(text: &str, max: u64, what: &str) -> Result<u8, String> {
    let value = text.parse::<u64>().map_err(|_| {
        rust_i18n::t!(
            "cli.error.is_not_a_number",
            a0 = what,
            a1 = format!("{:?}", text)
        )
        .to_string()
    })?;
    if value > max {
        return Err(rust_i18n::t!(
            "cli.error.above_the_maximum",
            a0 = what,
            a1 = value,
            a2 = max
        )
        .to_string());
    }
    Ok(value as u8)
}

fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u16::from_str_radix(hex, 16).ok(),
        None => u16::from_str_radix(text, 16).ok(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn console_hex(reply: &[u8; REPORT_LEN]) {
    println!(
        "{}",
        rust_i18n::t!("cli.wireless.raw_reply", a0 = hex(&reply[..12]))
    );
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_of_channel_three_is_the_vendor_slot() {
        let plan = parse_plan(&["--channel".into(), "3".into()]).unwrap();
        let (function, slot) = build(&plan).unwrap();
        assert_eq!(slot, [0x0E, 0x00, 0x02, 0x00]);
        assert_eq!(function.label(), "bluetooth 3");
        assert_eq!(plan.family, Family::Gen2);
    }

    #[test]
    fn channel_zero_is_a_usage_error() {
        let plan = parse_plan(&["--channel".into(), "0".into()]).unwrap();
        assert!(matches!(
            build(&plan),
            Err(WirelessError::ChannelOutOfRange { got: 0 })
        ));
    }

    #[test]
    fn channel_six_is_a_usage_error() {
        let plan = parse_plan(&["--channel".into(), "6".into()]).unwrap();
        assert!(matches!(
            build(&plan),
            Err(WirelessError::ChannelOutOfRange { got: 6 })
        ));
    }

    #[test]
    fn target_bt5_and_pair_bt_parse() {
        let plan = parse_plan(&["--target".into(), "bt5".into()]).unwrap();
        let (_, slot) = build(&plan).unwrap();
        assert_eq!(slot, [0x0E, 0x00, 0x04, 0x00]);

        let plan = parse_plan(&["--pair".into(), "bt".into()]).unwrap();
        let (_, slot) = build(&plan).unwrap();
        assert_eq!(slot, [0x0E, 0x01, 0x01, 0x00]);
    }

    #[test]
    fn yc500_frame_uses_0x13_and_gen2_uses_0x0a() {
        let mut plan = parse_plan(&["--channel".into(), "1".into()]).unwrap();
        let (_, slot) = build(&plan).unwrap();
        let gen2 = slot_frame(&plan, slot).unwrap();
        assert!(gen2.starts_with("0a 00 10"), "{gen2}");

        plan.family = Family::Yc500;
        let yc500 = slot_frame(&plan, slot).unwrap();
        assert!(yc500.starts_with("13 00 10"), "{yc500}");
    }

    #[test]
    fn unusable_slot_index_is_refused() {
        let mut plan = parse_plan(&["--channel".into(), "1".into()]).unwrap();
        plan.slot = 128;
        let (_, slot) = build(&plan).unwrap();
        assert!(slot_frame(&plan, slot).is_err());
    }
}
