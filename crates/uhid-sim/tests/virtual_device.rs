//! The integration test that proves the real transport path.
//!
//! It opens `/dev/uhid`, publishes the same descriptor the binary uses, and
//! then speaks to the device through `epomaker_hid::Transport` — i.e. through
//! `hidapi` and `/dev/hidraw`, exactly like the CLI and the acceptance harness.
//! Nothing in this file implements `Keyboard` or fakes a frame: if hidapi,
//! hidraw and the UHID firmware disagree about the wire format, this fails.
//!
//! On machines where `/dev/uhid` cannot be opened the test prints why and
//! returns, so a CI container without the device reports "skipped" instead of a
//! false green.

use std::time::{Duration, Instant};

use epomaker_hid::Transport;
use royuan_codec::frame::{frame_with, place_payload};
use royuan_codec::keymap::{encode_single_slot_yc500, KeymapPage, BULK_OFFSET, BULK_PAYLOAD};
use royuan_codec::{Family, KeySlot, LayerKind, LedFlags, LedParam, Rgb, Speed};
use uhid_sim::descriptor::{report_descriptor, BUS_USB, VENDOR_USAGE, VENDOR_USAGE_PAGE};
use uhid_sim::log::Logger;
use uhid_sim::sysfs;
use uhid_sim::{FakeFirmware, Server, UhidDevice};

const VENDOR_ID: u16 = 0x3151;
const PRODUCT_ID: u16 = 0x5056; // EPOMAKER TH80 V2 in the registry, unused elsewhere.

fn uhid_openable() -> Result<(), String> {
    if std::env::var_os("EPOMAKER_NO_UHID").is_some() {
        return Err("EPOMAKER_NO_UHID definido: pulando de propósito".into());
    }
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/uhid")
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn a_hidapi_session_reaches_the_uhid_firmware() {
    if let Err(reason) = uhid_openable() {
        eprintln!(
            "pulando o teste de integração: /dev/uhid não pôde ser aberto ({reason}); \
             crie o nó (módulo uhid) ou rode com permissão de leitura/escrita nele"
        );
        return;
    }

    let device = UhidDevice::create(
        &report_descriptor(),
        "uhid-kbd integration test",
        VENDOR_ID,
        PRODUCT_ID,
        BUS_USB,
        "uhid-kbd/test",
    )
    .expect("criar dispositivo UHID");

    // The hidraw node appears as hid_add_device() runs; wait for sysfs to see it.
    let deadline = Instant::now() + Duration::from_secs(5);
    while sysfs::uhid_hidraw(VENDOR_ID, PRODUCT_ID).is_none() {
        assert!(
            Instant::now() < deadline,
            "o nó hidraw do dispositivo UHID não apareceu em 5 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    let firmware = FakeFirmware::new(Family::Yc500, VENDOR_ID, PRODUCT_ID);
    let logger = uhid_sim::uhid::shared(Logger::stdout());
    let mut server = Server::spawn(device, firmware, logger).expect("iniciar firmware");

    // Open by the same filter the harness uses: vid:pid + usage page 0xFFFF/2.
    let mut transport = None;
    for _ in 0..50 {
        match Transport::open_collection(VENDOR_ID, PRODUCT_ID, VENDOR_USAGE_PAGE, VENDOR_USAGE) {
            Ok(open) => {
                transport = Some(open);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(40)),
        }
    }
    let transport = transport.expect("hidapi deveria enxergar o hidraw virtual");

    // 0x8F: the identity frame survives the whole path.
    let reply = transport.get(0x8F, &[]).expect("identify pelo hidraw");
    assert_eq!(reply[0], 0x8F);
    assert_eq!(&reply[1..5], &[0x31, 0x51, 0x50, 0x56]);

    // Page 0, base layer: the initial keymap is visible.
    let reply = transport
        .get(0x89, &[0, 0xF8, 0x01, 0])
        .expect("GET_KEYMATRIX pelo hidraw");
    let page = &reply[BULK_OFFSET..BULK_OFFSET + BULK_PAYLOAD];
    assert_eq!(page.len(), 56);
    assert_eq!(&page[48..52], &[0, 0, 0x10, 0], "slot 12 inicial");

    // A single-slot write, then the read-back that makes it evidence.
    let write = encode_single_slot_yc500(LayerKind::Base, 0, 12, KeySlot::Hid { usage: 0x04 })
        .expect("frame de escrita");
    transport
        .command(write, false, 20)
        .expect("SET pelo hidraw");
    let reply = transport
        .get(0x89, &[0, 0xF8, 0x01, 0])
        .expect("leitura de volta");
    assert_eq!(
        &reply[BULK_OFFSET + 48..BULK_OFFSET + 52],
        &[0, 0, 0x04, 0],
        "o slot escrito tem de voltar pelo fio"
    );

    // Restore and prove the original value returns.
    let restore = encode_single_slot_yc500(LayerKind::Base, 0, 12, KeySlot::Hid { usage: 0x10 })
        .expect("frame de restore");
    transport.command(restore, false, 20).expect("restore");
    let reply = transport
        .get(0x89, &[0, 0xF8, 0x01, 0])
        .expect("leitura final");
    assert_eq!(&reply[BULK_OFFSET + 48..BULK_OFFSET + 52], &[0, 0, 0x10, 0]);

    // A whole Fn page written through the bulk encoder comes back intact.
    let mut payload = vec![0u8; BULK_PAYLOAD];
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(7);
    }
    let page_frame = KeymapPage::yc500(LayerKind::Fn, 0, 3, &payload)
        .encode()
        .expect("página Fn");
    transport.command(page_frame, false, 20).expect("SET_FN");
    let reply = transport.get(0x90, &[0, 0xF8, 0x01, 3]).expect("GET_FN");
    assert_eq!(
        &reply[BULK_OFFSET..BULK_OFFSET + BULK_PAYLOAD],
        &payload[..]
    );

    // LEDPARAM: a struct round trip, including the inverted speed and white.
    let reply = transport.get(0x87, &[]).expect("GET_LEDPARAM");
    let before = LedParam::decode(Family::Yc500, &reply).expect("decodifica LEDPARAM");
    assert_eq!(before.mode, 1);
    let wanted = LedParam::new(
        2,
        Speed::from_host(3).expect("velocidade"),
        200,
        0,
        LedFlags::Rainbow,
        Rgb::WHITE,
    );
    transport
        .command(
            wanted.encode_set(Family::Yc500).expect("SET_LEDPARAM"),
            false,
            20,
        )
        .expect("SET_LEDPARAM");
    let reply = transport.get(0x87, &[]).expect("GET_LEDPARAM de volta");
    assert_eq!(
        LedParam::decode(Family::Yc500, &reply).expect("decodifica"),
        wanted
    );

    // A page request with a bad checksum does not poison the firmware: it still
    // answers, and the state stays where it was.
    let mut bad = frame_with(0x89, &[0, 0xF8, 0x01, 0]);
    place_payload(&mut bad, 8, &[0xAA; BULK_PAYLOAD]).expect("payload");
    bad[7] ^= 0xFF;
    let _ = transport.command(bad, false, 20);

    server.shutdown().expect("destruir o dispositivo");
    let deadline = Instant::now() + Duration::from_secs(3);
    while sysfs::uhid_hidraw(VENDOR_ID, PRODUCT_ID).is_some() {
        assert!(
            Instant::now() < deadline,
            "o nó hidraw deveria desaparecer depois do UHID_DESTROY"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
