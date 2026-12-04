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

const USAGE: &str = "usage: epomaker pan1080 VID PID [--device-id N]";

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
                eprintln!("pan1080: {arg} precisa de um productNum do catálogo\n{USAGE}");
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
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };

    let registry = Registry::embedded();
    let records = resolve(&registry, vendor_id, product_id, device_id);
    if records.is_empty() {
        match device_id {
            Some(id) => eprintln!(
                "pan1080: {vendor_id:04x}:{product_id:04x} com productNum {id} não está no catálogo; nada foi aberto"
            ),
            None => eprintln!(
                "pan1080: {vendor_id:04x}:{product_id:04x} não está no catálogo; nada foi aberto"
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
            "pan1080: {vendor_id:04x}:{product_id:04x} está no catálogo, mas não é Pan1080 (famílias: {})",
            families.join(", ")
        );
        return ExitCode::FAILURE;
    }
    if device_id.is_none() && families.len() > 1 {
        // Escolher a linha Pan1080 num par que também tem outra família seria
        // sondar (ou descrever) a placa errada. O productNum decide.
        eprintln!(
            "pan1080: {vendor_id:04x}:{product_id:04x} tem mais de uma família no catálogo ({}); \
             passe --device-id com o productNum da linha Pan1080",
            families.join(", ")
        );
        return ExitCode::FAILURE;
    }
    pan.sort_by_key(|record| record.product_num);

    println!(
        "pan1080 {vendor_id:04x}:{product_id:04x}  família Pan1080 ({})",
        pan[0]
            .proto_family
            .as_deref()
            .unwrap_or("pan1080.mouse (CommonMsPan1080)")
    );
    for record in &pan {
        let product = record
            .product_num
            .map(|id| format!("productNum {id}"))
            .unwrap_or_else(|| "productNum -".to_string());
        println!(
            "  modelo: {:<34} {:<10} {product}",
            record.label(),
            record.device_type.as_deref().unwrap_or("-")
        );
    }
    if pan.len() > 1 {
        println!(
            "  {} linhas do catálogo neste par; use --device-id para uma só",
            pan.len()
        );
    }

    let send = COMMANDS
        .iter()
        .filter(|command| command.kind == pan1080_codec::Kind::Send)
        .count();
    println!(
        "codec: pan1080-codec, {send} comandos com builder de envio, {} recusados ({})",
        REFUSED.len(),
        REFUSED
            .iter()
            .map(|refusal| format!("0x{:02x} {}", refusal.opcode, refusal.command))
            .collect::<Vec<_>>()
            .join(", ")
    );

    println!(
        "plano de leitura: {} GETs, nenhum frame foi enviado",
        read_plan().len()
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
        "plano apenas: nenhum dispositivo foi aberto e nenhum frame saiu; \
         Pan1080 não tem caminho de escrita reversível neste workspace"
    );
    ExitCode::SUCCESS
}
