//! Read the whole gen2 keymap in a **single** device session.
//!
//! The board answers one page and then stops answering anything until it is
//! physically replugged, unless the eight pages arrive back to back inside the
//! same open handle. This module exists to make that sequence explicit and
//! testable instead of hiding it inside a larger capture.

use epomaker_hid::{op, packet, Transport, REPORT_LEN};
use royuan_codec::keymap::KeySlot;

use crate::error::CliError;

fn hw(e: epomaker_hid::Error) -> CliError {
    CliError::Usage(e.to_string())
}

/// `0x8A` page request: `[0x8A, profile, 0xFF, page, son, 0, 0, ck]`.
///
/// Established from the vendor JS (`re/analysis/keymap-read/REPORT.md`): byte 4
/// is the `son` selector, not a length, and there is no `last` flag.
pub fn page_frame(profile: u8, son: u8, page: u8) -> [u8; REPORT_LEN] {
    packet(0x8a, &[profile, 0xFF, page, son, 0, 0])
}

/// Read `pages` pages for one profile/son pair on an already open transport.
pub fn read_pages(
    transport: &Transport,
    profile: u8,
    son: u8,
    pages: u8,
    gap_ms: u64,
) -> Result<Vec<[u8; REPORT_LEN]>, CliError> {
    let mut out = Vec::with_capacity(pages as usize);
    for page in 0..pages {
        let request = page_frame(profile, son, page);
        let reply = transport
            .exchange_raw(request, gap_ms.max(20))
            .map_err(hw)?;
        if reply == request {
            return Err(CliError::Usage(
                rust_i18n::t!("cli.kmread.page_came_back_as_echo_the", a0 = page).to_string(),
            ));
        }
        out.push(reply);
    }
    Ok(out)
}

/// `keymap-read VID PID [--profile N] [--son N] [--gap-ms N]`
pub fn run(vid: u16, pid: u16, profile: u8, son: u8, gap_ms: u64) -> Result<(), CliError> {
    let transport = Transport::open(vid, pid).map_err(hw)?;

    // The board expects the identity frame before a batch; keep it here so a
    // fresh session matches what the vendor app does.
    let _ = transport.get(op::IDENTIFY, &[]);

    let pages = read_pages(&transport, profile, son, 8, gap_ms)?;
    let mut image = Vec::with_capacity(pages.len() * REPORT_LEN);
    for page in &pages {
        image.extend_from_slice(page);
    }

    println!(
        "{}",
        rust_i18n::t!(
            "cli.kmread.profile_son_pages_bytes",
            a0 = profile,
            a1 = son,
            a2 = pages.len(),
            a3 = image.len()
        )
    );
    for (index, chunk) in image.chunks(4).enumerate() {
        let mut raw = [0u8; 4];
        raw.copy_from_slice(chunk);
        let slot = KeySlot::decode(raw);
        let meaning = if slot.is_none() {
            "transparente".to_string()
        } else {
            format!("{slot:?}")
        };
        if index < 32 || !slot.is_none() {
            // O LED de uma tecla é o próprio slot: 3 bytes por slot na camada
            // 0x0C (base_1ce4de03.pretty.js:226-238, ver `royuan_codec::led_map`).
            match royuan_codec::led_byte_range(index as u8) {
                Some(range) => println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.kmread.slot_led",
                        a0 = format!("{:3}", index),
                        a1 = format!("{:02x?}", raw),
                        a2 = meaning,
                        a3 = format!("{:?}", range)
                    )
                ),
                None => println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.kmread.slot",
                        a0 = format!("{:3}", index),
                        a1 = format!("{:02x?}", raw),
                        a2 = meaning
                    )
                ),
            }
        }
    }
    Ok(())
}
