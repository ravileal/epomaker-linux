//! Escrita de **um** slot no gen2, no fluxo exato do fornecedor.
//!
//! O que aprendemos medindo: o app **não lê nada antes de escrever** — ele manda
//! um único frame de slot com o bit de commit, dorme, e só depois relê. O nosso
//! `apply` lia a keymap inteira (80 GETs) imediatamente antes do primeiro
//! `0x0A`, e é essa rajada que estola o control endpoint: a placa fica surda
//! até replug, inclusive para leitura.
//!
//! Este comando existe para provar o caminho de escrita sem rajada nenhuma:
//! um frame, 100 ms, uma leitura, comparação.

use epomaker_hid::{op, packet, Transport, REPORT_LEN};
use royuan_codec::keymap::KeySlot;

use crate::error::CliError;

fn hw(e: epomaker_hid::Error) -> CliError {
    CliError::Usage(e.to_string())
}

/// Frame de slot único do gen2: `0a perfil slot 00 00 commit 00 ck` + valor.
pub fn slot_frame(profile: u8, slot: u8, value: [u8; 4], commit: bool) -> [u8; REPORT_LEN] {
    let mut frame = packet(0x0a, &[profile, slot, 0, 0, u8::from(commit), 0]);
    frame[8..12].copy_from_slice(&value);
    frame
}

/// Página de leitura: `8a perfil ff pagina 00 00 00 ck`.
pub fn read_page_frame(profile: u8, page: u8) -> [u8; REPORT_LEN] {
    packet(0x8a, &[profile, 0xFF, page, 0, 0, 0])
}

/// `slot-write VID PID --slot N [--profile N] [--value HEX4] [--restore HEX4] [--yes]`
///
/// Sem `--yes` imprime o plano e sai. Com `--yes`: escreve o slot, espera 100 ms,
/// lê a página de volta e diz se o valor chegou ao firmware.
pub fn run(
    vid: u16,
    pid: u16,
    slot: u8,
    profile: u8,
    value: [u8; 4],
    restore: Option<[u8; 4]>,
    yes: bool,
) -> Result<(), CliError> {
    let frame = slot_frame(profile, slot, value, true);
    println!(
        "{}",
        rust_i18n::t!(
            "cli.slotwrite.slot_profile_writes_with_frame",
            a0 = slot,
            a1 = profile,
            a2 = format!("{:02x?}", value),
            a3 = hex(&frame[..12])
        )
    );
    if !yes {
        println!(
            "{}",
            rust_i18n::t!(
                "cli.slotwrite.dry_run_nothing_was_sent_use",
                a0 = format!("{:04x}", vid),
                a1 = format!("{:04x}", pid)
            )
        );
        return Ok(());
    }

    let transport = Transport::open(vid, pid).map_err(hw)?;

    // 1. identidade: confirma que a placa responde antes de qualquer escrita.
    let identity = transport.get(op::IDENTIFY, &[]).map_err(hw)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.slotwrite.identity",
            a0 = hex(&identity[..8.min(identity.len())])
        )
    );

    // 2. o frame de escrita, isolado: nada de leitura antes.
    std::thread::sleep(std::time::Duration::from_millis(10));
    transport.send(&frame).map_err(hw)?;
    println!("{}", rust_i18n::t!("cli.slotwrite.write_frame_sent"));

    // 3. o vendorSleep de 100 ms antes de qualquer leitura de volta.
    std::thread::sleep(std::time::Duration::from_millis(100));

    // 4. leitura de volta: uma página só, o slot está nela.
    let page = slot / 16;
    let reply = transport
        .exchange_raw(read_page_frame(profile, page), 30)
        .map_err(hw)?;
    let offset = (slot as usize % 16) * 4;
    let mut got = [0u8; 4];
    got.copy_from_slice(&reply[offset..offset + 4]);
    let slot_now = KeySlot::decode(got);
    println!(
        "{}",
        rust_i18n::t!(
            "cli.slotwrite.read_back_slot",
            a0 = slot,
            a1 = format!("{:02x?}", got),
            a2 = format!("{:?}", slot_now)
        )
    );

    let landed = got == value;
    if landed {
        println!(
            "{}",
            rust_i18n::t!("cli.slotwrite.verdict_the_value_reached_the_firmware")
        );
    } else {
        println!(
            "{}",
            rust_i18n::t!("cli.slotwrite.verdict_the_board_answered_but_the")
        );
    }

    if let Some(original) = restore {
        let back = slot_frame(profile, slot, original, true);
        std::thread::sleep(std::time::Duration::from_millis(10));
        transport.send(&back).map_err(hw)?;
        std::thread::sleep(std::time::Duration::from_millis(100));
        let reply = transport
            .exchange_raw(read_page_frame(profile, page), 30)
            .map_err(hw)?;
        let mut now = [0u8; 4];
        now.copy_from_slice(&reply[offset..offset + 4]);
        println!(
            "{}",
            rust_i18n::t!(
                "cli.slotwrite.restore_slot",
                a0 = slot,
                a1 = format!("{:02x?}", now)
            )
        );
        if now != original {
            return Err(CliError::Usage(
                rust_i18n::t!(
                    "cli.slotwrite.restore_did_not_confirm_the_original",
                    a0 = format!("{:02x?}", original),
                    a1 = format!("{:02x?}", now)
                )
                .to_string(),
            ));
        }
        println!(
            "{}",
            rust_i18n::t!("cli.slotwrite.restore_confirmed_by_read_back")
        );
    }

    if landed {
        Ok(())
    } else {
        Err(CliError::Usage(
            rust_i18n::t!("cli.slotwrite.the_write_did_not_reach_the").to_string(),
        ))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
