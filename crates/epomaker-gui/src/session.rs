//! The only module that touches hardware.
//!
//! Everything here is a thin shell over already-proven building blocks:
//! `epomaker_hid::Transport` for the feature reports, `royuan_region` (the CLI
//! library) for the schema-2 region capture/restore, and [`crate::frame`] for
//! the single-slot write. Reads and writes happen on a worker thread; the UI
//! only ever sees results.

use std::path::{Path, PathBuf};
use std::time::Duration;

use epomaker_hid::{op, packet, Transport, REPORT_LEN};
use ch585_codec::buttons::{self, ButtonFunction};
use ch585_codec::recoil;
use epomaker_ops::{
    provider, restore_region_backup_report, restore_region_backup_selected_report, BoardFamily,
    RegionBackend, RegionBackup, RegionIdentity, RegionKind, RegionProvider, RegionStatus,
    RestoreReport,
};
use royuan_codec::fn_layer::{fn_read_frames, FN_BYTES, FN_PAGES};
use royuan_codec::kboption;
use royuan_codec::led::{LedParam, SledParam, LED_FRAME_USED};
use royuan_codec::macro_blob::{encode_macro_read, join_macro_pages, MACRO_READ_PAGES};
use royuan_codec::macro_edit::{Macro, MACRO_SLOTS, SLOT_BYTES};
use royuan_codec::magnetic::{MagneticField, MagneticModel};
use royuan_codec::read::{encode_multi_magnetism, is_echo, Framing};
use royuan_codec::{Family, Os};

use rust_i18n::t;


use crate::frame::{self, Outcome, SlotIo, WritePlan};
use crate::macros::{self, ConfirmedMacro, MacroIo, MacroOutcome, MacroRow};
use crate::calibration_page::{CalibrationOutcome, CalibrationPlan, MagnetOutcome, MagnetPlan};
use crate::magnetic_page::{self, ConfirmedMagnetic, MagneticIo, MagneticReading};
use crate::mouse::{
    ConfirmedMouse, MouseIo, MouseOutcome, MouseSnapshot,
};
use crate::mouse_sleep::{
    self, ConfirmedMouseSleep, MouseSleepPlan, MouseSleepValues, SleepOutcome,
};
use crate::remap_page::{self, RemapIo, RemapOutcome, RemapPlan, BUTTONS};
use crate::recoil_page::{self, RecoilIo, RecoilOutcome, RecoilPlan};
use crate::snapkey_page::{SnapKeyOutcome, SnapKeyPlan, SnapPath, SnapVerdict};
use crate::wireless_page::{self, ConfirmedWireless, WirelessPlan};
use crate::writeflow::NullIo;
use crate::settings::{
    ConfirmedSetting, SettingIo, SettingOutcome, SettingsSnapshot,
};
use crate::light_page::{
    LayerOutcome, LayerReading, LightOutcome, LightPlan, LightVerdict, PowerSaveOutcome,
    PowerSavePlan, PowerSaveReading, SledOutcome, SledPlan, SledReading,
};
use crate::perkey_layer::LayerPlan;

/// Pages of 64 bytes that make one 512-byte layer.
pub const READ_PAGES: u8 = 8;

/// `0x8A` page request: `[0x8A, profile, 0xFF, page, 0, 0, 0, ck]`.
pub fn page_frame(profile: u8, page: u8) -> [u8; REPORT_LEN] {
    frame::read_page_frame(profile, page)
}

/// Read one 512-byte layer in a single device session.
///
/// The board answers one page and then goes deaf unless the eight pages arrive
/// back to back inside the same open handle, which is why this opens, reads all
/// eight and drops the transport.
pub fn read_layer(vendor_id: u16, product_id: u16, profile: u8) -> Result<Vec<u8>, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    // The vendor app sends the identity frame before a batch; keep it.
    let _ = transport.get(op::IDENTIFY, &[]);
    let mut image = Vec::with_capacity(READ_PAGES as usize * REPORT_LEN);
    for page in 0..READ_PAGES {
        let request = page_frame(profile, page);
        let reply = transport
            .exchange_raw(request, 25)
            .map_err(|error| error.to_string())?;
        if reply == request {
            return Err(
                t!(
                    "session.page_echo",
                    page = page
                )
                .into_owned()
            );
        }
        image.extend_from_slice(&reply);
    }
    Ok(image)
}

/// Live single-slot channel: same timings as `epomaker slot-write`.
struct HidSlotIo {
    transport: Transport,
}

impl HidSlotIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl SlotIo for HidSlotIo {
    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport.send(frame).map_err(|error| error.to_string())?;
        // The vendor sleep after a slot frame, before any read-back.
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn read_back(&mut self, profile: u8, slot: u8) -> Result<[u8; 4], String> {
        let page = slot / 16;
        let request = page_frame(profile, page);
        let reply = self
            .transport
            .exchange_raw(request, 30)
            .map_err(|error| error.to_string())?;
        if reply == request {
            return Err(t!("session.readback_echo").into_owned());
        }
        let offset = (slot as usize % 16) * 4;
        let mut out = [0u8; 4];
        out.copy_from_slice(&reply[offset..offset + 4]);
        Ok(out)
    }
}

/// Run a plan against the real board.
///
/// Dry-run never opens the device: the frame is already rendered in the dialog,
/// and [`frame::perform`] returns "simulated" without touching a transport.
pub fn write_slot(plan: &WritePlan) -> Result<Outcome, String> {
    if plan.dry_run {
        return Ok(frame::perform(&mut NullIo, plan));
    }
    let mut io = HidSlotIo::open(plan.vendor_id, plan.product_id)?;
    // Identity first: confirms the board answers before anything is written.
    let _ = io.transport.get(op::IDENTIFY, &[]);
    // No read before the write — that burst is what stalls the endpoint.
    std::thread::sleep(Duration::from_millis(10));
    Ok(frame::perform(&mut io, plan))
}

// ---------------------------------------------------------------------------
// Conexão (0x0E): um slot write e o status do 0x8F
// ---------------------------------------------------------------------------

/// Read one 4-byte keymap slot through the family's `GET_KEYMATRIX`
/// (`0x8A` gen2, `0x89` yc500), one page per call.
pub fn read_keymap_slot(
    vendor_id: u16,
    product_id: u16,
    family: Family,
    profile: u8,
    slot: u8,
) -> Result<[u8; 4], String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    read_keymap_slot_on(&transport, family, profile, slot)
}

fn read_keymap_slot_on(
    transport: &Transport,
    family: Family,
    profile: u8,
    slot: u8,
) -> Result<[u8; 4], String> {
    let page = slot / 16;
    let request = wireless_page::page_frame(family, profile, page)?;
    let reply = transport
        .exchange_raw(request, 25)
        .map_err(|error| format!("0x{:02x}: {error}", request[0]))?;
    if reply == request {
        return Err(
            t!(
                "session.keymap_echo",
                opcode = format!("0x{:02x}", request[0])
            )
            .into_owned()
        );
    }
    let offset = (slot as usize % 16) * 4;
    let mut out = [0u8; 4];
    out.copy_from_slice(&reply[offset..offset + 4]);
    Ok(out)
}

/// Run a confirmed SnapKey/MDS group.
///
/// The keymap path sends the two `0x0A` slot frames and reads both slots back;
/// the magnetic path sends the four `0x65` frames and has no read-back (the
/// vendor never reads the pair either), so its verdict is `Unconfirmed`.
pub fn write_snapkey(plan: &SnapKeyPlan) -> Result<SnapKeyOutcome, String> {
    if plan.dry_run {
        return Ok(SnapKeyOutcome::simulated(plan));
    }
    let transport =
        Transport::open(plan.vendor_id, plan.product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));

    match plan.path {
        SnapPath::Magnetic => {
            for frame in &plan.frames {
                std::thread::sleep(Duration::from_millis(5));
                transport
                    .send(frame)
                    .map_err(|error| format!("0x65: {error}"))?;
                // Vendor cadence between magnetic frames.
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(SnapKeyOutcome {
                sent: plan.frames.len(),
                path: plan.path,
                verdict: SnapVerdict::Unconfirmed {
                    reason: t!("session.snapkey_unconfirmed").into_owned()
                        .to_string(),
                },
                read_back: Vec::new(),
            })
        }
        SnapPath::Keymap => {
            for frame in &plan.frames {
                transport
                    .send(frame)
                    .map_err(|error| format!("0x0A: {error}"))?;
                // The vendor sleep after a slot frame, before the next one.
                std::thread::sleep(Duration::from_millis(100));
            }
            let expected = plan.slots_after();
            let mut read_back: Vec<[u8; 4]> = Vec::with_capacity(2);
            for (slot, _want) in expected.iter() {
                let page = slot / 16;
                let request = page_frame(plan.profile, page);
                let reply = transport
                    .exchange_raw(request, 30)
                    .map_err(|error| format!("0x8A: {error}"))?;
                if reply == request {
                    return Err(
                        t!(
                            "session.key_readback_echo",
                            slot = slot
                        )
                        .into_owned()
                    );
                }
                let offset = (*slot as usize % 16) * 4;
                let mut got = [0u8; 4];
                got.copy_from_slice(&reply[offset..offset + 4]);
                read_back.push(got);
            }
            if read_back == expected.map(|(_, bytes)| bytes).to_vec() {
                Ok(SnapKeyOutcome {
                    sent: plan.frames.len(),
                    path: plan.path,
                    verdict: SnapVerdict::Landed,
                    read_back,
                })
            } else {
                Ok(SnapKeyOutcome {
                    sent: plan.frames.len(),
                    path: plan.path,
                    verdict: SnapVerdict::Diverged {
                        expected: expected
                            .iter()
                            .map(|(_, bytes)| hex4(bytes))
                            .collect::<Vec<_>>()
                            .join(" / "),
                        got: read_back
                            .iter()
                            .map(hex4)
                            .collect::<Vec<_>>()
                            .join(" / "),
                    },
                    read_back,
                })
            }
        }
    }
}

/// `0a 00 05 00` — four slot bytes as hex.
fn hex4(bytes: &[u8; 4]) -> String {
    format!(
        "{:02x} {:02x} {:02x} {:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3]
    )
}

/// `0x8F` GET_DEVICE_INFO: the connection byte, raw (no invented label).
pub fn read_wireless_status(vendor_id: u16, product_id: u16) -> Result<u8, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    let request = royuan_codec::wireless::status_request();
    let reply = transport
        .exchange_raw(request, 25)
        .map_err(|error| format!("0x8F: {error}"))?;
    if reply == request {
        return Err(
            t!("session.wireless_status_echo").into_owned(),
        );
    }
    royuan_codec::wireless::decode_status(&reply)
        .map(|status| status.mode_code())
        .map_err(|error| format!("0x8F: {error}"))
}

/// Live channel for one connection slot: same cadence as a normal slot write,
/// but the read-back is the family's own `GET_KEYMATRIX`.
struct HidWirelessIo {
    transport: Transport,
    family: Family,
}

impl frame::SlotIo for HidWirelessIo {
    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport.send(frame).map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn read_back(&mut self, profile: u8, slot: u8) -> Result<[u8; 4], String> {
        read_keymap_slot_on(&self.transport, self.family, profile, slot)
    }
}

/// One connection write: one frame, one slot read, one comparison.
pub fn write_wireless(accepted: &ConfirmedWireless) -> Result<Outcome, String> {
    let plan: &WirelessPlan = accepted.plan();
    if plan.dry_run {
        return Ok(wireless_page::execute(&mut NullIo, accepted));
    }
    let transport =
        Transport::open(plan.vendor_id, plan.product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let mut io = HidWirelessIo {
        transport,
        family: plan.family,
    };
    Ok(wireless_page::execute(&mut io, accepted))
}

// ---------------------------------------------------------------------------
// Macros: GET_MACRO 0x8B, SET_MACRO pages, read-back
// ---------------------------------------------------------------------------

/// What one "read the macros" pass produced.
#[derive(Clone, Debug, Default)]
pub struct MacroReadReport {
    /// Decoded slots, index order.
    pub rows: Vec<MacroRow>,
    /// Slots that answered but did not decode, with the reason.
    pub skipped: Vec<String>,
    /// Pages that came back as the request itself.
    pub echoed_pages: u8,
    /// Slots whose page 0 was all zero (free), skipped without reading pages 1..3.
    pub empty_slots: usize,
}

/// Read the whole macro block, one slot at a time.
///
/// Each slot is four `0x8B` requests of 64 bytes, exactly the vendor's
/// `GET_MACRO`; a slot whose page 0 is all zero is left alone, which is the
/// same stop condition the vendor uses (four zero bytes end the read).
pub fn read_macros(
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Result<MacroReadReport, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    let mut report = MacroReadReport::default();
    for slot in 0..MACRO_SLOTS as u8 {
        let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(MACRO_READ_PAGES as usize);
        for page in 0..MACRO_READ_PAGES {
            let request = encode_macro_read(family, slot, page, Framing::Classic)
                .map_err(|error| error.to_string())?;
            let reply = transport
                .exchange_raw(request, 25)
                .map_err(|error| t!("session.macro_page_error", slot = slot, page = page, error = error).into_owned())?;
            let all_zero = reply.iter().all(|byte| *byte == 0);
            replies.push(reply);
            if page == 0 && all_zero {
                report.empty_slots += 1;
                break;
            }
        }
        if replies[0].iter().all(|byte| *byte == 0) {
            continue;
        }
        let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
        let read = join_macro_pages(slot, &refs).map_err(|error| error.to_string())?;
        report.echoed_pages = report.echoed_pages.saturating_add(read.echoed_pages);
        if read.bytes.is_empty() {
            continue;
        }
        match Macro::decode(&read.bytes, t!("session.macro_name", n = slot + 1).into_owned()) {
            Ok(mac) if !mac.is_empty() => {
                let mut bytes = [0u8; SLOT_BYTES];
                let copied = read.bytes.len().min(SLOT_BYTES);
                bytes[..copied].copy_from_slice(&read.bytes[..copied]);
                report.rows.push(MacroRow {
                    index: slot as usize,
                    name: mac.name.clone(),
                    events: mac.events.len(),
                    wire_bytes: mac.wire_len().unwrap_or(0),
                    text: mac.to_text(slot as usize),
                    bytes,
                });
            }
            Ok(_) => {}
            Err(error) => report.skipped.push(t!("session.macro_skipped", slot = slot, error = error).into_owned()),
        }
    }
    Ok(report)
}

/// Live macro channel: one report per page, 100 ms apart, then a slot read.
struct HidMacroIo {
    transport: Transport,
    family: Family,
}

impl HidMacroIo {
    fn open(vendor_id: u16, product_id: u16, family: Family) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport, family })
    }
}

impl MacroIo for HidMacroIo {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())?;
        // Vendor cadence for a macro page: 100 ms after each, no reply expected.
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn read_slot(&mut self, slot: u8) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(SLOT_BYTES);
        let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(MACRO_READ_PAGES as usize);
        for page in 0..MACRO_READ_PAGES {
            let request = encode_macro_read(self.family, slot, page, Framing::Classic)
                .map_err(|error| error.to_string())?;
            let reply = self
                .transport
                .exchange_raw(request, 30)
                .map_err(|error| t!("session.macro_reread_error", slot = slot, page = page, error = error).into_owned())?;
            if reply == request {
                return Err(
                    t!(
                        "session.macro_reread_echo",
                        slot = slot,
                        page = page
                    )
                    .into_owned()
                );
            }
            replies.push(reply);
        }
        let refs: Vec<&[u8]> = replies.iter().map(|reply| &reply[..]).collect();
        let read = join_macro_pages(slot, &refs).map_err(|error| error.to_string())?;
        bytes.extend_from_slice(&read.bytes);
        Ok(bytes)
    }
}

/// Send a confirmed macro plan and read the slot back.
///
/// The macro writer in this version is the gen2 page shape (`0x0B`); the plan
/// was built with exactly those frames, so the read-back uses the same family.
pub fn write_macro(accepted: &ConfirmedMacro) -> Result<MacroOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(macros::execute(&mut NullIo, accepted));
    }
    let mut io = HidMacroIo::open(plan.vendor_id, plan.product_id, Family::Gen2)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(macros::execute(&mut io, accepted))
}

// ---------------------------------------------------------------------------
// Fn layer: GET_FN 0x90, eight pages, no write
// ---------------------------------------------------------------------------

/// What one `0x90` read produced, with the measured reason when it failed.
#[derive(Clone, Debug)]
pub struct FnReadResult {
    /// 512 bytes, concatenated the way the vendor concatenates whole replies.
    pub image: Vec<u8>,
    pub pages: u8,
    pub echoed_pages: u8,
    /// At least one page answered.
    pub answered: bool,
    /// Why the layer is not usable, when it is not.
    pub reason: Option<String>,
    pub profile: u8,
    pub os: Os,
}

/// Read the Fn layer: [`FN_PAGES`] requests of `0x90`, all inside one session.
///
/// Nothing is written and nothing is invented: a board that echoes all eight
/// pages is reported as `answered == false`, with the echo count as the reason.
pub fn read_fn(
    vendor_id: u16,
    product_id: u16,
    family: Family,
    profile: u8,
    os: Os,
) -> Result<FnReadResult, String> {
    if !matches!(family, Family::Gen2) {
        return Err(
            t!(
                "session.fn_family",
                family = family.name()
            )
            .into_owned()
        );
    }
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    let frames = fn_read_frames(family, profile, os).map_err(|error| error.to_string())?;
    let mut replies: Vec<[u8; REPORT_LEN]> = Vec::with_capacity(FN_PAGES as usize);
    let mut echoed_pages = 0u8;
    for (page, request) in frames.iter().enumerate() {
        let reply = transport
            .exchange_raw(*request, 25)
            .map_err(|error| t!("session.fn_page_error", page = page, error = error).into_owned())?;
        if reply[0] == 0x90 {
            echoed_pages += 1;
        }
        replies.push(reply);
    }
    let mut image = Vec::with_capacity(FN_BYTES);
    for reply in &replies {
        image.extend_from_slice(reply);
    }
    let answered = echoed_pages < FN_PAGES;
    let reason = if !answered {
        Some(
            t!(
                "session.fn_all_echoed",
                pages = FN_PAGES
            )
            .into_owned()
        )
    } else if echoed_pages > 0 {
        Some(
            t!(
                "session.fn_some_echoed",
                echoed = echoed_pages,
                pages = FN_PAGES
            )
            .into_owned()
        )
    } else {
        None
    };
    Ok(FnReadResult {
        image,
        pages: FN_PAGES,
        echoed_pages,
        answered,
        reason,
        profile,
        os,
    })
}


// ---------------------------------------------------------------------------
// Mouse: CH585 feature reports, one field at a time
// ---------------------------------------------------------------------------

/// Live mouse channel: 64-byte feature reports, vendor cadence on writes.
struct HidMouseIo {
    transport: Transport,
}

impl HidMouseIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl MouseIo for HidMouseIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(*request, 25)
            .map_err(|error| error.to_string())
    }

    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(10));
        self.transport.send(frame).map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

/// Read all fourteen mouse fields, one GET each, in one open handle.
pub fn read_mouse(
    vendor_id: u16,
    product_id: u16,
    profile: u8,
) -> Result<MouseSnapshot, String> {
    let mut io = HidMouseIo::open(vendor_id, product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok(MouseSnapshot::read(&mut io, profile))
}

/// Run a confirmed mouse plan against the board.
pub fn write_mouse(accepted: &ConfirmedMouse) -> Result<MouseOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(crate::mouse::execute(&mut NullIo, accepted));
    }
    let mut io = HidMouseIo::open(plan.vendor_id, plan.product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok(crate::mouse::execute(&mut io, accepted))
}

/// Read the two CH585 sleep timers (0x86/0x87).
pub fn read_mouse_sleep(
    vendor_id: u16,
    product_id: u16,
) -> Result<MouseSleepValues, String> {
    let mut io = HidMouseIo::open(vendor_id, product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    MouseSleepValues::read(&mut io)
}

/// Run a confirmed sleep plan against the board.
pub fn write_mouse_sleep(
    accepted: &ConfirmedMouseSleep,
) -> Result<(SleepOutcome, MouseSleepPlan), String> {
    let plan = accepted.plan().clone();
    if plan.dry_run {
        return Ok((mouse_sleep::execute(&mut NullIo, accepted), plan));
    }
    let mut io = HidMouseIo::open(plan.vendor_id, plan.product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok((mouse_sleep::execute(&mut io, accepted), plan))
}

/// Lê o bloco magnético do mouse (`0x9F`) e o classifica. Eco, tamanho errado
/// ou bloco zerado viram `Err` com o motivo medido — nunca um nível inventado.
pub fn read_mouse_magnetic(
    vendor_id: u16,
    product_id: u16,
    model: &str,
) -> Result<crate::mouse_magnetic::MouseMagneticReading, String> {
    let mut io = HidMouseIo::open(vendor_id, product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    let params = crate::mouse_magnetic::read_params(&mut io).map_err(|error| error.to_string())?;
    if !crate::mouse_magnetic::MouseMagneticReading::is_magnetic(&params) {
        return Err(crate::mouse_magnetic::MagneticRefusal::NotMagnetic {
            reason: t!(
                "session.mouse_press_out_of_range",
                left = params.press_left,
                right = params.press_right
            )
            .into_owned(),
        }
        .to_string());
    }
    Ok(crate::mouse_magnetic::MouseMagneticReading {
        vendor_id,
        product_id,
        model: model.to_string(),
        params: params.normalized(),
        fixture: false,
    })
}

/// Roda um plano magnético confirmado contra a placa.
pub fn write_mouse_magnetic(
    accepted: &crate::mouse_magnetic::ConfirmedMouseMagnetic,
) -> Result<crate::mouse_magnetic::MouseMagneticOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(crate::mouse_magnetic::execute(&mut NullIo, accepted));
    }
    let mut io = HidMouseIo::open(plan.vendor_id, plan.product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    Ok(crate::mouse_magnetic::execute(&mut io, accepted))
}

/// Envia uma calibração de topo/fundo/travel; sem releitura (não há GET do byte).
pub fn send_mouse_calibration(
    accepted: &crate::mouse_magnetic::ConfirmedMouseCalibration,
) -> Result<
    (
        crate::mouse_magnetic::MagCalAction,
        crate::mouse_magnetic::MouseCalibrationOutcome,
    ),
    String,
> {
    let plan = accepted.plan();
    let action = plan.action;
    if plan.dry_run {
        return crate::mouse_magnetic::execute_calibration(&mut NullIo, accepted)
            .map(|outcome| (action, outcome));
    }
    let mut io = HidMouseIo::open(plan.vendor_id, plan.product_id)?;
    std::thread::sleep(Duration::from_millis(10));
    crate::mouse_magnetic::execute_calibration(&mut io, accepted).map(|outcome| (action, outcome))
}

// ---------------------------------------------------------------------------
// Keyboard settings: GET/SET profile, debounce, sleep, auto-OS, KB option
// ---------------------------------------------------------------------------

/// Live settings channel: same one-frame discipline as the CLI.
struct HidSettingIo {
    transport: Transport,
}

impl HidSettingIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl SettingIo for HidSettingIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        self.transport
            .exchange_raw(*request, 30)
            .map_err(|error| error.to_string())
    }

    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(10));
        self.transport.send(frame).map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

/// Read the five settings blocks, one GET each.
pub fn read_settings(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
) -> Result<SettingsSnapshot, String> {
    let mut io = HidSettingIo::open(vendor_id, product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(SettingsSnapshot::read(&mut io, family))
}

/// Run a confirmed settings plan.
pub fn write_setting(accepted: &ConfirmedSetting) -> Result<SettingOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(crate::settings::execute(
            &mut NullIo,
            accepted,
        ));
    }
    let mut io = HidSettingIo::open(plan.vendor_id, plan.product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(crate::settings::execute(&mut io, accepted))
}

// ---------------------------------------------------------------------------
// Global effect: SET_LEDPARAM 0x07 / GET_LEDPARAM 0x87
// ---------------------------------------------------------------------------

/// One `0x87` read. `None` means the board echoed the request — no state, not a
/// remembered value.
///
/// The request carries the Bit7 checksum at byte 7, like every GET in the
/// vendor app and in the CLI. `LedParam::request` is a bare frame and the board
/// answers it with an echo, so it cannot be used to read state back.
fn read_led_on(transport: &Transport, family: Family) -> Result<Option<LedParam>, String> {
    let request = packet(family.ledparam_get(), &[]);
    let reply = transport
        .exchange_raw(request, 30)
        .map_err(|error| format!("0x87: {error}"))?;
    if reply == request {
        return Ok(None);
    }
    LedParam::decode(family, &reply)
        .map(Some)
        .map_err(|error| format!("0x87: {error}"))
}

/// The frame in the same hex form the confirmation dialog shows, so a
/// mismatch names the bytes compared instead of a guessed description.
fn led_frame_hex(param: &LedParam, family: Family) -> String {
    param
        .encode_set_checked(family)
        .map(|frame| frame::hex(&frame[..LED_FRAME_USED]))
        .unwrap_or_else(|_| format!("{param:?}"))
}

/// Send one `SET_LEDPARAM` frame and read `0x87` back in the same session.
/// Dry-run returns before any transport is opened.
pub fn send_lighting(plan: &LightPlan) -> Result<LightOutcome, String> {
    if plan.dry_run {
        return Ok(LightOutcome::simulated(plan));
    }
    let transport =
        Transport::open(plan.vendor_id, plan.product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let before = read_led_on(&transport, plan.family)?;
    let frame = plan.frames.first().ok_or("0x07: no frame in plan")?;
    transport
        .send(frame)
        .map_err(|error| format!("0x07: {error}"))?;
    // The vendor's settle time before the read-back.
    std::thread::sleep(Duration::from_millis(100));
    let after = read_led_on(&transport, plan.family)?;
    let verdict = match after {
        None => LightVerdict::Unverified,
        Some(seen) if seen == plan.param => LightVerdict::Verified,
        Some(seen) => LightVerdict::Mismatch {
            expected: led_frame_hex(&plan.param, plan.family),
            got: led_frame_hex(&seen, plan.family),
        },
    };
    Ok(LightOutcome {
        sent: true,
        before,
        after,
        verdict,
    })
}

// ---------------------------------------------------------------------------
// Lighting side light: SET_SLEDPARAM 0x08 / GET_SLEDPARAM 0x88
// ---------------------------------------------------------------------------

/// One `0x88` read. `None` means the board echoed the request — no state, not a
/// remembered value.
fn read_sled_on(transport: &Transport, family: Family) -> Result<Option<SledParam>, String> {
    let request = SledParam::request(family);
    let reply = transport
        .exchange_raw(request, 25)
        .map_err(|error| format!("0x88: {error}"))?;
    if reply == request {
        return Ok(None);
    }
    SledParam::decode(family, &reply)
        .map(Some)
        .map_err(|error| format!("0x88: {error}"))
}

/// Read the side light of one board.
pub fn read_sled(
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Result<SledReading, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let param = read_sled_on(&transport, family)?;
    let note = if param.is_some() {
        t!("session.sled_read_note").into_owned()
    } else {
        t!("session.sled_echo").into_owned()
            .to_string()
    };
    Ok(SledReading {
        family,
        param,
        note,
    })
}

fn sled_text(param: &SledParam) -> String {
    t!(
        "session.sled_text",
        effect = param.effect.key(),
        speed = param.speed,
        brightness = param.brightness,
        option = param.option,
        dazzle = if param.dazzle {
            t!("session.sled_dazzle").into_owned()
        } else {
            t!("session.sled_fixed").into_owned()
        },
        r = format!("{:02x}", param.rgb.r),
        g = format!("{:02x}", param.rgb.g),
        b = format!("{:02x}", param.rgb.b)
    )
    .into_owned()
}

/// Send one `SET_SLEDPARAM` frame and read `0x88` back in the same session.
/// Dry-run returns before any transport is opened.
pub fn send_sled(plan: &SledPlan) -> Result<SledOutcome, String> {
    if plan.dry_run {
        return Ok(SledOutcome::simulated(plan));
    }
    let transport =
        Transport::open(plan.vendor_id, plan.product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let before = read_sled_on(&transport, plan.family)?;
    transport
        .send(&plan.frame)
        .map_err(|error| format!("0x08: {error}"))?;
    // The vendor's settle time before the read-back.
    std::thread::sleep(Duration::from_millis(100));
    let after = read_sled_on(&transport, plan.family)?;
    let verdict = match after {
        None => LightVerdict::Unverified,
        Some(seen) if seen == plan.param => LightVerdict::Verified,
        Some(seen) => LightVerdict::Mismatch {
            expected: sled_text(&plan.param),
            got: sled_text(&seen),
        },
    };
    Ok(SledOutcome {
        sent: true,
        before,
        after,
        verdict,
    })
}

// ---------------------------------------------------------------------------
// Per-key colour layer: LOAD_CUSTOM_LAYER 0x8C / SAVE_CUSTOM_LAYER 0x0C
//
// The frames are the codec's (`royuan_codec::per_key`, seven pages of 56, the
// last with 42) and the transport is the same `RoyuanRegion` backend the
// backup/restore page already uses — this adds no new route to the wire, it
// reuses the region one.
// ---------------------------------------------------------------------------

/// Read the 378-byte per-key colour layer with `LOAD_CUSTOM_LAYER 0x8C`.
pub fn read_per_key_layer(
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Result<LayerReading, String> {
    let mut region = epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
        .map_err(|error| t!("session.error_open_hid", error = error).into_owned())?;
    let layer = RegionBackend::read_region(&mut region, RegionKind::PerKeyLighting)
        .map_err(|error| format!("0x8C: {error}"))?;
    Ok(LayerReading {
        family,
        layer,
        note: t!("session.perkey_read_note").into_owned(),
    })
}

/// Send the seven `SAVE_CUSTOM_LAYER` pages and read the layer back. Dry-run
/// returns before any transport is opened.
pub fn send_per_key_layer(plan: &LayerPlan) -> Result<LayerOutcome, String> {
    if plan.dry_run {
        return Ok(LayerOutcome::simulated());
    }
    let mut region =
        epomaker_cli::royuan_region::RoyuanRegion::open(plan.vendor_id, plan.product_id, plan.family)
            .map_err(|error| t!("session.error_open_hid", error = error).into_owned())?;
    // A leitura antes não é decoração: é o snapshot que a tabela de LEDs não
    // toca, e é o que mostra na tela o que a placa tinha.
    let _before = RegionBackend::read_region(&mut region, RegionKind::PerKeyLighting)
        .map_err(|error| t!("session.perkey_before_write", error = error).into_owned())?;
    RegionBackend::write_region(&mut region, RegionKind::PerKeyLighting, &plan.layer)
        .map_err(|error| format!("0x0C: {error}"))?;
    std::thread::sleep(Duration::from_millis(100));
    let after = RegionBackend::read_region(&mut region, RegionKind::PerKeyLighting)
        .map_err(|error| t!("session.perkey_after_write", error = error).into_owned())?;
    let verdict = if after == plan.layer {
        LightVerdict::Verified
    } else {
        let diff = after
            .iter()
            .zip(plan.layer.iter())
            .filter(|(seen, wanted)| seen != wanted)
            .count();
        LightVerdict::Mismatch {
            expected: t!("session.bytes_count", count = plan.layer.len()).into_owned(),
            got: t!("session.bytes_diff", diff = diff).into_owned(),
        }
    };
    Ok(LayerOutcome {
        sent: true,
        after: Some(after),
        verdict,
    })
}

// ---------------------------------------------------------------------------
// Power save: yc500 SET_KBOPTION 0x06 / GET_KBOPTION 0x86,
// gen2 GET_LEDONOFF 0x85 (read only)
// ---------------------------------------------------------------------------

/// The `0x85` reply on gen2, or the `0x86` block on yc500.
pub fn read_power_save(
    vendor_id: u16,
    product_id: u16,
    family: Family,
) -> Result<PowerSaveReading, String> {
    let transport = Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    match family {
        Family::Gen2 => {
            let request = kboption::gen2_power_save_request();
            let reply = transport
                .exchange_raw(request, 25)
                .map_err(|error| format!("0x85: {error}"))?;
            if reply == request {
                return Err(
                    t!("session.power_save_echo_85").into_owned()
                        .to_string(),
                );
            }
            let power_save = kboption::decode_gen2_power_save(&reply)
                .map_err(|error| format!("0x85: {error}"))?;
            Ok(PowerSaveReading {
                family,
                power_save,
                base: None,
                read_only: true,
                opcode: kboption::GEN2_LED_ON_OFF,
            })
        }
        Family::Yc500 => {
            let channel = 0u8;
            let request =
                kboption::encode_get(family, channel).map_err(|error| format!("0x86: {error}"))?;
            let reply = transport
                .exchange_raw(request, 25)
                .map_err(|error| format!("0x86: {error}"))?;
            if reply == request {
                return Err(
                    t!("session.power_save_echo_86").into_owned()
                        .to_string(),
                );
            }
            let option = kboption::decode_get(&reply, channel)
                .map_err(|error| format!("0x86: {error}"))?;
            Ok(PowerSaveReading {
                family,
                power_save: option.power_save,
                base: Some(option),
                read_only: false,
                opcode: family.options_get(),
            })
        }
    }
}

/// Send the yc500 `0x06` frame and read `0x86` back. gen2 never has a plan.
pub fn send_power_save(plan: &PowerSavePlan) -> Result<PowerSaveOutcome, String> {
    if plan.dry_run {
        return Ok(PowerSaveOutcome::simulated());
    }
    let transport =
        Transport::open(plan.vendor_id, plan.product_id).map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    transport
        .send(&plan.frame)
        .map_err(|error| format!("0x06: {error}"))?;
    std::thread::sleep(Duration::from_millis(100));
    let channel: u8 = plan.base.channel;
    let request =
        kboption::encode_get(plan.family, channel).map_err(|error| format!("0x86: {error}"))?;
    let reply = transport
        .exchange_raw(request, 25)
        .map_err(|error| format!("0x86: {error}"))?;
    if reply == request {
        return Ok(PowerSaveOutcome {
            sent: true,
            after: None,
            verdict: LightVerdict::Unverified,
        });
    }
    let option = kboption::decode_get(&reply, channel).map_err(|error| format!("0x86: {error}"))?;
    let after = option.power_save;
    let verdict = if after == plan.enabled {
        LightVerdict::Verified
    } else {
        LightVerdict::Mismatch {
            expected: if plan.enabled {
                t!("session.power_on").into_owned()
            } else {
                t!("session.power_off").into_owned()
            },
            got: if after {
                t!("session.power_on").into_owned()
            } else {
                t!("session.power_off").into_owned()
            },
        }
    };
    Ok(PowerSaveOutcome {
        sent: true,
        after: Some(after),
        verdict,
    })
}

// ---------------------------------------------------------------------------
// Magnetic block: GET_MULTI_MAGNETISM 0xE5, SET_MULTI_MAGNETISM 0x65
// ---------------------------------------------------------------------------

/// Live magnetic channel: four bare `0xE5` pages per field, `0x65` frames with
/// the vendor cadence.
struct HidMagneticIo {
    transport: Transport,
}

impl HidMagneticIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl MagneticIo for HidMagneticIo {
    fn read_page(
        &mut self,
        field: MagneticField,
        page: u8,
    ) -> Result<[u8; REPORT_LEN], String> {
        let request = encode_multi_magnetism(field.sub(), page, Framing::Classic)
            .map_err(|error| error.to_string())?;
        let reply = self
            .transport
            .exchange_raw(request, 25)
            .map_err(|error| t!("session.magnet_page_error", sub = field.sub(), page = page, error = error).into_owned())?;
        if is_echo(&request, &reply) {
            return Err(
                t!(
                    "session.magnet_page_echo",
                    sub = field.sub(),
                    page = page
                )
                .into_owned()
            );
        }
        Ok(reply)
    }

    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(5));
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())?;
        // Vendor cadence for a magnetic page; the next page follows after it.
        std::thread::sleep(Duration::from_millis(20));
        Ok(())
    }
}

/// Read the magnetic block, field by field. A field the board refuses stays out
/// of the block with its measured reason; nothing is invented.
pub fn read_magnetic(
    vendor_id: u16,
    product_id: u16,
    profile: u8,
    model: MagneticModel,
) -> Result<MagneticReading, String> {
    let mut io = HidMagneticIo::open(vendor_id, product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let read = magnetic_page::read_block(&mut io, model);
    Ok(MagneticReading::new(
        vendor_id, product_id, profile, model, read,
    ))
}

/// Run a confirmed magnetic plan. Before the first frame, the whole board is
/// captured through the existing region backup; a failed capture aborts the
/// write with nothing sent.
pub fn write_magnetic(
    accepted: &ConfirmedMagnetic,
) -> Result<magnetic_page::MagneticOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(magnetic_page::execute(&mut NullIo, accepted));
    }
    let mut io = HidMagneticIo::open(plan.vendor_id, plan.product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let model = plan.model.clone();
    magnetic_page::write_checked(accepted, &mut io, |path| {
        backup(plan.vendor_id, plan.product_id, Family::Gen2, &model, path)
    })
}

/// One line of the region table the Backup tab shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionLine {
    pub kind: String,
    pub supported: bool,
    pub bytes: usize,
    pub reason: Option<String>,
}

impl RegionLine {
    pub fn status(&self) -> String {
        match (&self.supported, &self.reason) {
            (true, _) => t!("session.region_supported", bytes = self.bytes).into_owned(),
            (false, Some(reason)) => t!("session.region_unsupported_reason", reason = reason).into_owned(),
            (false, None) => t!("session.region_unsupported").into_owned(),
        }
    }
}

/// What a backup produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    pub path: PathBuf,
    pub family: String,
    pub model: String,
    pub regions: Vec<RegionLine>,
    pub supported: usize,
}

impl BackupSummary {
    pub fn total(&self) -> usize {
        self.regions.len()
    }

    pub fn unsupported(&self) -> Vec<&RegionLine> {
        self.regions.iter().filter(|line| !line.supported).collect()
    }
}

fn lines_of(backup: &RegionBackup) -> Vec<RegionLine> {
    backup
        .regions
        .iter()
        .map(|dump| RegionLine {
            kind: dump.kind.name().to_string(),
            supported: dump.status.is_supported(),
            bytes: dump.bytes.len(),
            reason: match &dump.status {
                RegionStatus::Unsupported { reason } => Some(reason.clone()),
                RegionStatus::Supported => None,
            },
        })
        .collect()
}

/// Capture every region (schema 2) and write the file.
///
/// Uses the tolerant capture: a region the board refuses is recorded as
/// unsupported *with its reason* instead of aborting, which is exactly what the
/// UI must show the operator.
pub fn backup(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    model: &str,
    out: &Path,
) -> Result<BackupSummary, String> {
    let backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| t!("session.error_open_hid", error = error).into_owned())?;
    let board_family = BoardFamily::from_royuan(family);
    let prov = provider(board_family);
    let mut backend = backend;
    let captured = RegionBackup::capture_tolerant(
        &mut backend,
        prov.as_ref(),
        RegionIdentity::new(vendor_id, product_id, model),
        "captura via epomaker-gui",
    )
    .map_err(|error| error.to_string())?;

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    captured.save(out).map_err(|error| error.to_string())?;

    let regions = lines_of(&captured);
    let supported = regions.iter().filter(|line| line.supported).count();
    Ok(BackupSummary {
        path: out.to_path_buf(),
        family: board_family.label().to_string(),
        model: model.to_string(),
        regions,
        supported,
    })
}

/// What a restore would do / did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorePreview {
    pub path: PathBuf,
    pub family: String,
    pub model: String,
    pub regions: Vec<RegionLine>,
    /// First bulk page of the keymap region, as the backend builds it.
    pub first_frame: Option<String>,
    /// Pages the keymap region alone is written in.
    pub keymap_pages: usize,
}

impl RestorePreview {
    pub fn writable_regions(&self) -> Vec<&RegionLine> {
        self.regions
            .iter()
            .filter(|line| line.supported && line.kind != "identity")
            .collect()
    }
}

/// Read a backup file and describe what a restore would write.
pub fn preview_restore(path: &Path) -> Result<RestorePreview, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    let regions = lines_of(&backup);
    let mut first_frame = None;
    let mut keymap_pages = 0;
    if let Some(dump) = backup
        .regions
        .iter()
        .find(|dump| dump.kind.name() == "keymap_layers")
    {
        if dump.status.is_supported() && dump.bytes.len() >= 512 {
            keymap_pages = (dump.bytes.len() + 55) / 56;
            if backup.family == BoardFamily::RoyuanGen2 {
                let page = royuan_codec::keymap::KeymapPage::gen2(
                    0,
                    0,
                    royuan_codec::opcodes::Os::Win,
                    false,
                    &dump.bytes[..56],
                );
                if let Ok(report) = page.encode() {
                    first_frame = Some(frame::hex(&report[..12]));
                }
            }
        }
    }
    Ok(RestorePreview {
        path: path.to_path_buf(),
        family: backup.family.label().to_string(),
        model: backup.identity.model.clone(),
        regions,
        first_frame,
        keymap_pages,
    })
}

/// File the automatic pre-restore capture gets: the same directory
/// [`backup_dir`] (and therefore [`backup`]) writes to, named after the file
/// being replayed with a `-pre-restore` suffix. The timestamp keeps two
/// restores of the same source from overwriting each other's undo capture.
pub fn pre_restore_path(source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup".to_string());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    backup_dir().join(format!("{stem}-{stamp}-pre-restore.json"))
}

/// Replay a backup only after draining the board into a pre-restore file.
///
/// The capture is strict: any supported region that cannot be read aborts the
/// restore **before** the first write. If the file cannot be written, the same
/// abort applies. Only then does the replay run, and the per-region report is
/// returned so the caller can render each outcome instead of a count.
///
/// Generic over [`RegionBackend`] so the ordering — file exists before any
/// `write_region` — is a unit test with a fake board, not a hardware promise.
pub fn restore_with_pre_backup<B: RegionBackend + ?Sized>(
    backend: &mut B,
    provider: &dyn RegionProvider,
    backup: &RegionBackup,
    pre_backup_path: &Path,
    keymap_only: bool,
) -> Result<RestoreReport, String> {
    let snapshot = RegionBackup::capture(
        backend,
        provider,
        backup.identity.clone(),
        "captura automática antes do restore (pre-restore)",
    )
    .map_err(|error| {
        t!("session.pre_restore_failed", error = error).into_owned()
    })?;
    if let Some(parent) = pre_backup_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
            t!(
                "session.pre_restore_create_failed",
                path = parent.display(),
                error = error
            )
            .into_owned()
            })?;
        }
    }
    snapshot.save(pre_backup_path).map_err(|error| {
        t!(
            "session.pre_restore_write_failed",
            path = pre_backup_path.display(),
            error = error
        )
        .into_owned()
    })?;
    if keymap_only {
        restore_region_backup_selected_report(
            backend,
            provider,
            backup,
            Some(&[RegionKind::KeymapLayers]),
        )
    } else {
        restore_region_backup_report(backend, provider, backup)
    }
    .map_err(|error| error.to_string())
}

/// Replay a backup through the region API. Writes, so the caller must have
/// confirmed the dialog first. A pre-restore capture is written to disk before
/// the first region is touched; if that capture or its file fails, nothing is
/// written.
pub fn restore(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    path: &Path,
) -> Result<RestoreReport, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    if backup.identity.vendor_id != vendor_id || backup.identity.product_id != product_id {
        return Err(
            t!(
                "session.backup_other_board",
                vid = format!("{:04x}", backup.identity.vendor_id),
                pid = format!("{:04x}", backup.identity.product_id),
                model = backup.identity.model
            )
            .into_owned()
        );
    }
    let board_family = BoardFamily::from_royuan(family);
    if backup.family != board_family {
        return Err(
            t!(
                "session.backup_other_family",
                backup_family = backup.family.label(),
                board_family = board_family.label()
            )
            .into_owned()
        );
    }
    let mut backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| t!("session.error_open_hid", error = error).into_owned())?;
    let prov = provider(board_family);
    let pre = pre_restore_path(path);
    restore_with_pre_backup(&mut backend, prov.as_ref(), &backup, &pre, false)
}

/// Replay **only** the keymap region of a backup (the whole-keymap write the
/// advanced panel offers). Same pre-restore capture and same replay code as
/// [`restore`], one region.
pub fn restore_keymap_only(
    vendor_id: u16,
    product_id: u16,
    family: royuan_codec::Family,
    path: &Path,
) -> Result<RestoreReport, String> {
    let backup = RegionBackup::load(path).map_err(|error| error.to_string())?;
    if backup.identity.vendor_id != vendor_id || backup.identity.product_id != product_id {
        return Err(
            t!(
                "session.backup_other_board",
                vid = format!("{:04x}", backup.identity.vendor_id),
                pid = format!("{:04x}", backup.identity.product_id),
                model = backup.identity.model
            )
            .into_owned()
        );
    }
    let board_family = BoardFamily::from_royuan(family);
    if backup.family != board_family {
        return Err(
            t!(
                "session.backup_other_family",
                backup_family = backup.family.label(),
                board_family = board_family.label()
            )
            .into_owned()
        );
    }
    let mut backend =
        epomaker_cli::royuan_region::RoyuanRegion::open(vendor_id, product_id, family)
            .map_err(|error| t!("session.error_open_hid", error = error).into_owned())?;
    let prov = provider(board_family);
    let pre = pre_restore_path(path);
    restore_with_pre_backup(&mut backend, prov.as_ref(), &backup, &pre, true)
}

/// Default backup directory, honouring `EPOMAKER_BACKUP_DIR` like the CLI.
pub fn backup_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EPOMAKER_BACKUP_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("epomaker-backups")
}

/// `~/epomaker-backups/3151-5030-<unix>.json`
pub fn default_backup_path(vendor_id: u16, product_id: u16) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    backup_dir().join(format!("{vendor_id:04x}-{product_id:04x}-{stamp}.json"))
}

// ---------------------------------------------------------------------------
// Mouse buttons: GET_ALL_BUTTONS 0x81, SET_BUTTON 0x00 (tela 改键设置)
// ---------------------------------------------------------------------------

/// Live button channel: 0x81 reads the 64-byte block, 0x00 writes one button.
struct HidButtonIo {
    transport: Transport,
}

impl HidButtonIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }
}

impl RemapIo for HidButtonIo {
    fn read_map(&mut self, profile: u8) -> Result<[ButtonFunction; BUTTONS], String> {
        let request = *buttons::query_all(profile)
            .map_err(|error| format!("0x81: {error}"))?
            .report();
        let reply = self
            .transport
            .exchange_raw(request, 30)
            .map_err(|error| format!("0x81: {error}"))?;
        if reply == request {
            return Err(
                t!("session.button_map_echo").into_owned()
                    .to_string(),
            );
        }
        buttons::parse_map(&reply).map_err(|error| error.to_string())
    }

    fn write(&mut self, frame: &[u8; 64]) -> Result<(), String> {
        // Mesma cadência do vendor para um SET de mouse.
        std::thread::sleep(Duration::from_millis(10));
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

/// Read the 16 button functions in one device session.
pub fn read_button_map(
    vendor_id: u16,
    product_id: u16,
    profile: u8,
) -> Result<[ButtonFunction; BUTTONS], String> {
    let mut io = HidButtonIo::open(vendor_id, product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    io.read_map(profile)
}

/// Run a confirmed remap: the same `writeflow` as the other screens.
pub fn write_remap(plan: &RemapPlan) -> Result<RemapOutcome, String> {
    if plan.dry_run {
        return Ok(remap_page::execute(&mut NullIo, plan));
    }
    let mut io = HidButtonIo::open(plan.vendor_id, plan.product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(remap_page::execute(&mut io, plan))
}

// ---------------------------------------------------------------------------
// Recoil per gun: GET_RECOIL_MACRO 0x89, SET_RECOIL_MACRO 0x09 and SET_BUTTON
// ---------------------------------------------------------------------------

/// Live recoil channel: the 0x89 pages and 0x09 writes in one handle, plus the
/// 0x81/0x00 pair for the button that fires the table.
struct HidRecoilIo {
    transport: Transport,
}

impl HidRecoilIo {
    fn open(vendor_id: u16, product_id: u16) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self { transport })
    }

    /// The vendor's mouse cadence around a SET.
    fn set(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(10));
        self.transport
            .send(frame)
            .map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }
}

impl RecoilIo for HidRecoilIo {
    fn read_page(&mut self, gun: u8, page: u8) -> Result<[u8; REPORT_LEN], String> {
        let request = *recoil::read(
            ch585_codec::recoil::Gun::new(gun).map_err(|error| error.to_string())?,
            page,
        )
        .map_err(|error| error.to_string())?
        .report();
        let reply = self
            .transport
            .exchange_raw(request, 30)
            .map_err(|error| format!("0x89: {error}"))?;
        if reply == request {
            return Err(
                t!(
                    "session.recoil_page_echo",
                    gun = gun + 1,
                    page = page
                )
                .into_owned()
            );
        }
        Ok(reply)
    }

    fn write_page(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.set(frame)
    }

    fn read_buttons(&mut self, profile: u8) -> Result<[ButtonFunction; BUTTONS], String> {
        let request = *buttons::query_all(profile)
            .map_err(|error| format!("0x81: {error}"))?
            .report();
        let reply = self
            .transport
            .exchange_raw(request, 30)
            .map_err(|error| format!("0x81: {error}"))?;
        if reply == request {
            return Err(
                t!("session.button_map_echo").into_owned()
                    .to_string(),
            );
        }
        buttons::parse_map(&reply).map_err(|error| error.to_string())
    }

    fn write_button(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.set(frame)
    }
}

/// Reads the 4 pages of one gun's recoil table, 74 bullets at most.
pub fn read_recoil(
    vendor_id: u16,
    product_id: u16,
    gun: u8,
) -> Result<(u8, Vec<ch585_codec::recoil::Bullet>), String> {
    // Reject a slot the table does not have before opening the device.
    ch585_codec::recoil::Gun::new(gun).map_err(|error| error.to_string())?;
    let mut io = HidRecoilIo::open(vendor_id, product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let mut reports = Vec::with_capacity(usize::from(ch585_codec::recoil::READ_PAGES));
    for page in 0..ch585_codec::recoil::READ_PAGES {
        reports.push(io.read_page(gun, page)?);
    }
    let bullets = ch585_codec::recoil::parse(&reports)
        .map_err(|error| t!("session.recoil_gun_error", gun = gun + 1, error = error).into_owned())?;
    Ok((gun, bullets))
}

/// Runs a confirmed recoil plan: pages 0x09, the SET_BUTTON when bound, then
/// the re-read of both.
pub fn write_recoil(plan: &RecoilPlan) -> Result<RecoilOutcome, String> {
    if plan.dry_run {
        return Ok(recoil_page::execute(&mut NullIo, plan));
    }
    let mut io = HidRecoilIo::open(plan.vendor_id, plan.product_id)?;
    let _ = io.transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    Ok(recoil_page::execute(&mut io, plan))
}

// ---------------------------------------------------------------------------
// Calibration: SET_MAGNETISM_CAL 0x1C / MAXIMUM 0x1E
// ---------------------------------------------------------------------------

/// Send the calibration cycle. The vendor toggles the sweep on, waits ~2 s and
/// toggles it off; there is no read-back and the board sends no ack, so the
/// outcome says exactly that instead of claiming a verification.
pub fn send_calibration(plan: &CalibrationPlan) -> Result<CalibrationOutcome, String> {
    if plan.dry_run {
        return Ok(CalibrationOutcome::simulated(plan.kind));
    }
    let transport = Transport::open(plan.vendor_id, plan.product_id)
        .map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let mut sent = 0usize;
    for (index, frame) in plan.frames.iter().enumerate() {
        if index > 0 {
            // The sweep the vendor waits for before turning it off.
            std::thread::sleep(Duration::from_millis(2_000));
        }
        transport
            .send(frame)
            .map_err(|error| format!("0x{:02X}: {error}", plan.opcode()))?;
        sent += 1;
    }
    Ok(CalibrationOutcome::sent(sent))
}

/// Envia um controle do bloco magnético: o modo `0x1D` (yc500, com `0x9D`
/// antes e depois) ou o stream `0x1B` (sem leitura de volta em nenhuma família).
///
/// O modo só é afirmado gravado quando a segunda leitura do `0x9D` devolve o
/// mesmo código; o stream diz explicitamente que não há confirmação.
pub fn send_magnet(plan: &MagnetPlan) -> Result<MagnetOutcome, String> {
    use crate::calibration_page::{mode_query_frame, MagnetAction};
    if plan.dry_run {
        return Ok(MagnetOutcome::simulated(plan.action));
    }
    let transport = Transport::open(plan.vendor_id, plan.product_id)
        .map_err(|error| error.to_string())?;
    let _ = transport.get(op::IDENTIFY, &[]);
    std::thread::sleep(Duration::from_millis(10));
    let read_mode = |transport: &Transport| -> Result<royuan_codec::magnetism_ctl::KeyMagnetismMode, String> {
        let query = mode_query_frame(plan.family)?;
        let reply = transport
            .exchange_raw(query, 30)
            .map_err(|error| format!("0x9D: {error}"))?;
        royuan_codec::magnetism_ctl::decode_key_mode(plan.family, &reply)
            .map_err(|error| format!("0x9D: {error}"))
    };
    let before = match plan.action {
        MagnetAction::Mode(_) => Some(read_mode(&transport)?),
        MagnetAction::Stream(_) => None,
    };
    transport
        .send(&plan.frame)
        .map_err(|error| format!("0x{:02X}: {error}", plan.opcode()))?;
    std::thread::sleep(Duration::from_millis(100));
    match plan.action {
        MagnetAction::Stream(enabled) => Ok(MagnetOutcome {
            sent: 1,
            simulated: false,
            read_back: None,
            note: t!(
                "session.magnet_stream_note",
                enabled = u8::from(enabled)
            )
            .into_owned(),
        }),
        MagnetAction::Mode(mode) => {
            let after = read_mode(&transport)?;
            let note = if after == mode {
                t!(
                    "session.magnet_mode_ok",
                    mode = mode.name(),
                    before = before.map(|value| value.name()).unwrap_or("—")
                )
                .into_owned()
            } else {
                t!(
                    "session.magnet_mode_mismatch",
                    mode = mode.name(),
                    got = after.name()
                )
                .into_owned()
            };
            Ok(MagnetOutcome {
                sent: 1,
                simulated: false,
                read_back: Some(after),
                note,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::{OpError, RegionDump, RegionKind, RegionRestore, REGION_SCHEMA};
    use std::collections::HashMap;

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("epomaker-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    /// A fake board for the restore ordering test. It records how many writes
    /// landed before the pre-restore file existed, and can fail the keymap
    /// verification read to produce an `Unverifiable` outcome.
    struct FakeBoard {
        family: BoardFamily,
        contents: HashMap<RegionKind, Vec<u8>>,
        writes: usize,
        writes_before_file: usize,
        pre_path: PathBuf,
        fail_keymap_read: bool,
        fail_keymap_after_write: bool,
    }

    impl FakeBoard {
        fn seeded(pre_path: PathBuf, byte: u8) -> Self {
            let family = BoardFamily::RoyuanGen2;
            let specs = epomaker_ops::specs_for(family);
            let mut contents = HashMap::new();
            for spec in &specs {
                if spec.is_supported() {
                    contents.insert(spec.kind, vec![byte; spec.len]);
                }
            }
            Self {
                family,
                contents,
                writes: 0,
                writes_before_file: 0,
                pre_path,
                fail_keymap_read: false,
                fail_keymap_after_write: false,
            }
        }
    }

    impl RegionBackend for FakeBoard {
        fn family(&self) -> BoardFamily {
            self.family
        }

        fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
            if kind == RegionKind::KeymapLayers
                && (self.fail_keymap_read
                    || (self.fail_keymap_after_write && self.writes > 0))
            {
                return Err(OpError::Transport(
                    "leitura de conferência voltou como eco".to_string(),
                ));
            }
            self.contents.get(&kind).cloned().ok_or_else(|| {
                OpError::UnsupportedRegion {
                    region: kind.name().to_string(),
                    reason: "o fake não semeou esta região".to_string(),
                }
            })
        }

        fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
            self.writes += 1;
            if self.pre_path.as_os_str().is_empty() || !self.pre_path.exists() {
                self.writes_before_file += 1;
            }
            self.contents.insert(kind, bytes.to_vec());
            Ok(())
        }

        fn writes(&self) -> usize {
            self.writes
        }
    }

    fn write_sample_backup(path: &Path, vendor_id: u16, product_id: u16) {
        let backup = RegionBackup {
            schema: REGION_SCHEMA,
            family: BoardFamily::RoyuanGen2,
            scope: BoardFamily::RoyuanGen2.scope().to_string(),
            identity: RegionIdentity::new(vendor_id, product_id, "EPOMAKER HE65 V2"),
            note: "teste".to_string(),
            regions: vec![
                RegionDump {
                    kind: RegionKind::KeymapLayers,
                    status: RegionStatus::Supported,
                    bytes: vec![0x11; 4096],
                },
                RegionDump {
                    kind: RegionKind::PerKeyLighting,
                    status: RegionStatus::Unsupported {
                        reason: "sem layout por tecla nesta placa".to_string(),
                    },
                    bytes: Vec::new(),
                },
            ],
        };
        backup.save(path).expect("gravou o backup de teste");
    }

    #[test]
    fn the_read_frame_is_the_one_keymap_read_uses() {
        let request = page_frame(1, 3);
        assert_eq!(&request[..7], &[0x8A, 1, 0xFF, 3, 0, 0, 0]);
        let sum: u8 = request[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(request[7]), 0xFF);
    }

    #[test]
    fn preview_reads_the_file_and_names_every_region_including_the_skipped_one() {
        let path = scratch_dir().join("preview.json");
        write_sample_backup(&path, 0x3151, 0x5030);
        let preview = preview_restore(&path).expect("plano legível");
        assert_eq!(preview.family, "ROYUAN gen2");
        assert_eq!(preview.model, "EPOMAKER HE65 V2");
        assert_eq!(preview.regions.len(), 2);
        assert!(preview.first_frame.is_some(), "keymap gen2 tem página 0");
        assert_eq!(preview.keymap_pages, 4096 / 56 + 1);
        let unsupported: Vec<&RegionLine> = preview
            .regions
            .iter()
            .filter(|line| !line.supported)
            .collect();
        assert_eq!(unsupported.len(), 1);
        assert!(unsupported[0].status().contains("sem layout por tecla"));
        assert_eq!(
            preview
                .writable_regions()
                .iter()
                .map(|line| line.kind.as_str())
                .collect::<Vec<_>>(),
            ["keymap_layers"]
        );
    }

    #[test]
    fn a_backup_from_another_board_is_refused_before_any_hid_is_opened() {
        let path = scratch_dir().join("outra-placa.json");
        write_sample_backup(&path, 0x3151, 0x5030);
        let error = restore(0x1234, 0x5678, royuan_codec::Family::Gen2, &path)
            .expect_err("backup de outra placa tem de ser recusado");
        assert!(error.contains("não desta placa"), "{error}");
        let error = restore_keymap_only(0x1234, 0x5678, royuan_codec::Family::Gen2, &path)
            .expect_err("idem no caminho só-keymap");
        assert!(error.contains("não desta placa"), "{error}");
    }

    #[test]
    fn preview_of_a_missing_file_is_an_error_and_not_a_panic() {
        let error = preview_restore(Path::new("/nonexistent/epomaker/backup.json"))
            .expect_err("arquivo ausente");
        assert!(!error.is_empty());
    }

    #[test]
    fn default_backup_path_lives_under_the_backup_dir() {
        let path = default_backup_path(0x3151, 0x5030);
        assert!(path.to_string_lossy().starts_with(&*backup_dir().to_string_lossy()));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("3151-5030-"), "{name}");
        assert!(name.ends_with(".json"), "{name}");
    }

    #[test]
    fn region_lines_name_the_reason_an_unsupported_region_was_skipped() {
        let line = RegionLine {
            kind: "per_key_lighting".to_string(),
            supported: false,
            bytes: 0,
            reason: Some("a placa não expõe layout por tecla".to_string()),
        };
        assert!(line.status().contains("não suportada"));
        assert!(line.status().contains("layout por tecla"));
        let ok = RegionLine {
            kind: "keymap_layers".to_string(),
            supported: true,
            bytes: 4096,
            reason: None,
        };
        assert_eq!(ok.status(), "suportada (4096 bytes)");
    }

    fn sample_region_backup() -> RegionBackup {
        let prov = provider(BoardFamily::RoyuanGen2);
        let mut source = FakeBoard::seeded(PathBuf::new(), 0x11);
        RegionBackup::capture(
            &mut source,
            prov.as_ref(),
            RegionIdentity::new(0x3151, 0x5030, "EPOMAKER HE65 V2"),
            "teste",
        )
        .expect("o fake lê todas as regiões suportadas")
    }

    #[test]
    fn the_pre_restore_file_is_in_the_backup_dir_with_the_suffix() {
        let source = Path::new("/tmp/algum/3151-5030-123.json");
        let path = pre_restore_path(source);
        assert_eq!(path.parent(), Some(backup_dir().as_path()));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("3151-5030-123-"), "{name}");
        assert!(name.ends_with("-pre-restore.json"), "{name}");
    }

    #[test]
    fn a_restore_writes_the_pre_restore_file_before_any_region_write() {
        let dir = scratch_dir().join("pre-restore-order");
        std::fs::create_dir_all(&dir).expect("dir do teste");
        let pre = dir.join("3151-5030-1-pre-restore.json");
        let _ = std::fs::remove_file(&pre);
        let backup = sample_region_backup();
        let prov = provider(BoardFamily::RoyuanGen2);
        let mut target = FakeBoard::seeded(pre.clone(), 0x11);

        let report = restore_with_pre_backup(&mut target, prov.as_ref(), &backup, &pre, false)
            .expect("restore completo no fake");

        assert!(pre.exists(), "o backup pré-restore tem de existir");
        assert!(target.writes > 0, "o restore tem de ter escrito algo");
        assert_eq!(
            target.writes_before_file, 0,
            "nenhuma escrita pode acontecer antes de o arquivo existir"
        );
        assert!(report.is_complete(), "{}", report.verdict());
        let saved = RegionBackup::load(&pre).expect("o arquivo gravado tem de reler");
        assert_eq!(saved.identity.model, "EPOMAKER HE65 V2");
    }

    #[test]
    fn a_failed_pre_restore_capture_aborts_before_any_write() {
        let dir = scratch_dir().join("pre-restore-abort");
        std::fs::create_dir_all(&dir).expect("dir do teste");
        let pre = dir.join("3151-5030-2-pre-restore.json");
        let _ = std::fs::remove_file(&pre);
        let backup = sample_region_backup();
        let prov = provider(BoardFamily::RoyuanGen2);
        let mut target = FakeBoard::seeded(pre.clone(), 0x11);
        target.fail_keymap_read = true;

        let error = restore_with_pre_backup(&mut target, prov.as_ref(), &backup, &pre, false)
            .expect_err("captura falhou, o restore tem de abortar");

        assert!(error.contains("nada foi escrito"), "{error}");
        assert_eq!(target.writes, 0, "nenhuma região pode ser escrita");
        assert!(!pre.exists(), "não há backup para gravar se a captura falhou");
    }

    #[test]
    fn a_verification_read_that_fails_is_reported_as_unverifiable() {
        let dir = scratch_dir().join("pre-restore-unverifiable");
        std::fs::create_dir_all(&dir).expect("dir do teste");
        let pre = dir.join("3151-5030-3-pre-restore.json");
        let _ = std::fs::remove_file(&pre);
        let backup = sample_region_backup();
        let prov = provider(BoardFamily::RoyuanGen2);
        let mut target = FakeBoard::seeded(pre.clone(), 0x11);
        target.fail_keymap_after_write = true;

        let report = restore_with_pre_backup(&mut target, prov.as_ref(), &backup, &pre, false)
            .expect("o restore segue e relata a região sem leitura");

        let unverifiable = report.unverifiable();
        assert!(
            unverifiable
                .iter()
                .any(|(kind, _)| *kind == RegionKind::KeymapLayers),
            "{unverifiable:?}"
        );
        assert!(!report.is_complete());
        let keymap = report
            .line(RegionKind::KeymapLayers)
            .expect("keymap tem linha no relatório");
        assert!(matches!(keymap.outcome, RegionRestore::Unverifiable { .. }));
    }
}
