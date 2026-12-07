//! `pan1080 VID PID [--device-id N]` — resolução de família e plano, sem HID.
//!
//! O caminho reversível por região não cobre Pan1080 (não há código de leitura
//! de backup nem escrita testada), então este comando não é um `apply`: ele
//! resolve o par USB no catálogo, confirma que a família é
//! [`Family::Pan1080`] e imprime o plano de leitura que o codec monta. Nenhum
//! frame sai, nenhum dispositivo é aberto — a última linha diz isso.

use std::process::ExitCode;

use epomaker_registry::{Device, Family, Registry};
use pan1080_codec::{hex, read_plan, COMMANDS, REFUSED};

fn usage() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.usage.pan1080")
}

fn parse_u32(text: &str) -> Option<u32> {
    let trimmed = text.trim_start_matches("0x").trim_start_matches("0X");
    if text.starts_with("0x") || text.starts_with("0X") {
        u32::from_str_radix(trimmed, 16).ok()
    } else {
        text.parse().ok()
    }
}

fn resolve<'a>(
    registry: &'a Registry,
    vendor_id: u16,
    product_id: u16,
    device_id: Option<u32>,
) -> Vec<&'a Device> {
    match device_id {
        // Todos os registros do par com aquele productNum, não só o primeiro:
        // há productNum repetido entre famílias no catálogo, e quem pediu
        // `pan1080` quer a linha Pan1080, não a primeira do par.
        Some(id) => registry
            .devices()
            .iter()
            .filter(|device| {
                device.vendor_id == vendor_id
                    && device.product_id == product_id
                    && device.product_num == Some(id)
            })
            .collect(),
        None => registry.by_usb_ids(vendor_id, product_id),
    }
}

/// `epomaker pan1080` — plano somente, sem abrir HID.
pub fn cli(args: &[String]) -> ExitCode {
    let mut ids: Vec<u16> = Vec::new();
    let mut device_id: Option<u32> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--device-id" || arg == "--product-num" {
            let Some(value) = args.get(index + 1).and_then(|text| parse_u32(text)) else {
                eprintln!(
                    "{}",
                    rust_i18n::t!(
                        "cli.pan1080.pan1080_needs_a_catalogue_productnum",
                        a0 = arg,
                        a1 = usage()
                    )
                );
                return ExitCode::FAILURE;
            };
            device_id = Some(value);
            index += 2;
            continue;
        }
        if let Some(id) = crate::parse_id(arg) {
            ids.push(id);
        }
        index += 1;
    }

    let (Some(&vendor_id), Some(&product_id)) = (ids.first(), ids.get(1)) else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };

    let registry = Registry::embedded();
    let records = resolve(&registry, vendor_id, product_id, device_id);
    if records.is_empty() {
        match device_id {
            Some(id) => eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.pan1080.pan1080_with_productnum_is_not_in",
                    a0 = format!("{:04x}", vendor_id),
                    a1 = format!("{:04x}", product_id),
                    a2 = id
                )
            ),
            None => eprintln!(
                "{}",
                rust_i18n::t!(
                    "cli.pan1080.pan1080_is_not_in_the_catalogue",
                    a0 = format!("{:04x}", vendor_id),
                    a1 = format!("{:04x}", product_id)
                )
            ),
        }
        return ExitCode::FAILURE;
    }

    let mut pan: Vec<&Device> = records
        .iter()
        .copied()
        .filter(|record| record.family() == Family::Pan1080)
        .collect();
    let families: Vec<String> = {
        let mut all: Vec<String> = records
            .iter()
            .map(|record| format!("{:?}", record.family()))
            .collect();
        all.sort();
        all.dedup();
        all
    };
    if pan.is_empty() {
        eprintln!(
            "{}",
            rust_i18n::t!(
                "cli.pan1080.pan1080_is_in_the_catalogue_but",
                a0 = format!("{:04x}", vendor_id),
                a1 = format!("{:04x}", product_id),
                a2 = families.join(", ")
            )
        );
        return ExitCode::FAILURE;
    }
    if device_id.is_none() && families.len() > 1 {
        // Escolher a linha Pan1080 num par que também tem outra família seria
        // sondar (ou descrever) a placa errada. O productNum decide.
        eprintln!(
            "{}",
            rust_i18n::t!(
                "cli.pan1080.pan1080_has_more_than_one_family",
                a0 = format!("{:04x}", vendor_id),
                a1 = format!("{:04x}", product_id),
                a2 = families.join(", ")
            )
        );
        return ExitCode::FAILURE;
    }
    pan.sort_by_key(|record| record.product_num);

    println!(
        "{}",
        rust_i18n::t!(
            "cli.pan1080.pan1080_pan1080_family",
            a0 = format!("{:04x}", vendor_id),
            a1 = format!("{:04x}", product_id),
            a2 = pan[0]
                .proto_family
                .as_deref()
                .unwrap_or("pan1080.mouse (CommonMsPan1080)")
        )
    );
    for record in &pan {
        let product = record
            .product_num
            .map(|id| rust_i18n::t!("cli.pan1080.productnum", a0 = id).to_string())
            .unwrap_or_else(|| rust_i18n::t!("cli.pan1080.productnum_2").to_string());
        println!(
            "{}",
            rust_i18n::t!(
                "cli.pan1080.model",
                a0 = format!("{:<34}", record.label()),
                a1 = format!("{:<10}", record.device_type.as_deref().unwrap_or("-")),
                a2 = product
            )
        );
    }
    if pan.len() > 1 {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.pan1080.catalogue_lines_in_this_pair_use",
                a0 = pan.len()
            )
        );
    }

    let send = COMMANDS
        .iter()
        .filter(|command| command.kind == pan1080_codec::Kind::Send)
        .count();
    println!(
        "{}",
        rust_i18n::t!(
            "cli.pan1080.codec_pan1080_codec_commands_with_a",
            a0 = send,
            a1 = REFUSED.len(),
            a2 = REFUSED
                .iter()
                .map(|refusal| format!("0x{:02x} {}", refusal.opcode, refusal.command))
                .collect::<Vec<_>>()
                .join(", ")
        )
    );

    println!(
        "{}",
        rust_i18n::t!(
            "cli.pan1080.read_plan_gets_no_frame_was",
            a0 = read_plan().len()
        )
    );
    for step in read_plan() {
        println!(
            "  0x{:02x} {:<28} {}",
            step.opcode,
            step.command,
            hex(step.frame.sent())
        );
    }
    println!(
        "{}",
        rust_i18n::t!("cli.pan1080.plan_only_no_device_was_opened")
    );
    ExitCode::SUCCESS
}
