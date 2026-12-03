//! Testes de contrato da Onda C: faixas, decoders e recusas.
//!
//! O golden test prova os bytes que saem; aqui ficam as recusas tipadas e a
//! volta (resposta → valor), inclusive os pisos que o vendor aplica só na
//! leitura.

use ch585_codec::{
    audio, magnetic, mouse_basic, pan1080, receiver, refusals, report_rate::PollingRate, rlw,
    Error, Frame, REPORT_LEN,
};

fn response(op: u8, header: &[u8], body: &[u8]) -> [u8; REPORT_LEN] {
    Frame::with_raw_opcode(op, header, body)
        .expect("resposta de teste")
        .into_report()
}

#[test]
fn side_selector_matches_the_vendor_switch() {
    let left = magnetic::set_release_travel(magnetic::Side::Left, 12).expect("left");
    assert_eq!(left.report()[1..3], [1, 12]);
    let right = magnetic::set_release_travel(magnetic::Side::Right, 12).expect("right");
    assert_eq!(right.report()[3..5], [1, 12]);
    let both = magnetic::set_release_travel(magnetic::Side::Both, 12).expect("both");
    assert_eq!(both.report()[1..5], [1, 12, 1, 12]);
}

#[test]
fn magnetic_calibration_decodes_little_endian_adc_and_aa_flags() {
    // left = 0x1234, right = 0x00FF, calibrado só à esquerda.
    let report = response(0xC0, &[0x34, 0x12, 0xFF, 0x00, 0xAA, 0x00], &[]);
    let parsed = magnetic::parse_axis_calibration(0xC0, &report).expect("calibração");
    assert_eq!(parsed.left_adc, 0x1234);
    assert_eq!(parsed.right_adc, 0x00FF);
    assert!(parsed.left_calibrated);
    assert!(!parsed.right_calibrated);
    assert!(matches!(
        magnetic::parse_axis_calibration(0xC1, &report),
        Err(Error::UnexpectedOpcode { .. })
    ));
}

#[test]
fn travel_readers_reproduce_the_vendor_floor_of_one() {
    let report = response(0xC3, &[0, 9], &[]);
    let press = magnetic::parse_sides(0xC3, &report, 1).expect("press");
    assert_eq!((press.left, press.right), (1, 9));

    let report = response(0xC4, &[0, 7], &[]);
    let interval = magnetic::parse_sides(0xC4, &report, 1).expect("interval");
    assert_eq!((interval.left, interval.right), (1, 7));

    let report = response(0xC2, &[0, 12], &[]);
    let release = magnetic::parse_sides(0xC2, &report, 0).expect("release");
    assert_eq!((release.left, release.right), (0, 12));
}

#[test]
fn all_params_round_trips_through_the_wire_layout() {
    let mut params = mouse_basic::AllParams0::neutral();
    params.profile = 5;
    params.debounce = 4;
    params.scroll_up_time = 2;
    params.sleep_24g = 600;
    params.sleep_bt = 900;
    params.report_rate = PollingRate::Hz4000;
    params.silent_height = 1;
    params.line_repair = true;
    params.motion_sync = true;
    params.rates = [
        PollingRate::Hz125,
        PollingRate::Hz250,
        PollingRate::Hz500,
        PollingRate::Hz1000,
        PollingRate::Hz2000,
        PollingRate::Hz4000,
        PollingRate::Hz8000,
        PollingRate::Hz2000,
    ];
    params.key_latency = 9;

    let set = mouse_basic::set_all_params_0(&params).expect("set");
    let mut reply = *set.report();
    reply[0] = 0x9F; // eco do GET
    reply[7] = ch585_codec::checksum(&reply);
    let parsed = mouse_basic::parse_all_params_0(&reply).expect("parse");
    assert_eq!(parsed, params);
}

#[test]
fn unknown_report_rate_in_all_params_is_refused() {
    let mut body = [0u8; 32];
    for i in 0..8 {
        body[12 + i] = 8; // 125 Hz, código válido
    }
    let mut reply = response(0x9F, &[], &body);
    reply[15] = 0x7E; // fora da tabela
    assert!(matches!(
        mouse_basic::parse_all_params_0(&reply),
        Err(Error::UnknownRateCode(0x7E))
    ));
}

#[test]
fn sleep_reads_are_little_endian_u16() {
    let reply = response(0x86, &[0x2C, 0x01], &[]);
    assert_eq!(mouse_basic::parse_sleep(0x86, &reply).expect("sleep"), 300);
    let reply = response(0x87, &[0x58, 0x02], &[]);
    assert_eq!(mouse_basic::parse_sleep(0x87, &reply).expect("sleep"), 600);
}

#[test]
fn paginated_writes_refuse_a_page_past_the_last() {
    let page = [0u8; 56];
    assert!(matches!(
        mouse_basic::set_recoil_page(0, mouse_basic::RECOIL_WRITE_PAGES, &page, true),
        Err(Error::PageOutOfRange { .. })
    ));
    assert!(matches!(
        mouse_basic::get_recoil(0, mouse_basic::RECOIL_READ_PAGES),
        Err(Error::PageOutOfRange { .. })
    ));
    assert!(matches!(
        pan1080::set_keymap_page(0, pan1080::KEYMAP_PAGES, &page),
        Err(Error::PageOutOfRange { .. })
    ));
    assert!(matches!(
        pan1080::set_macro_page(0, pan1080::MACRO_PAGES, &page, true),
        Err(Error::PageOutOfRange { .. })
    ));
    assert!(matches!(
        pan1080::get_recoil(0, pan1080::RECOIL_READ_PAGES),
        Err(Error::PageOutOfRange { .. })
    ));
}

#[test]
fn profiles_are_validated_in_every_family() {
    assert!(matches!(
        mouse_basic::set_all_buttons(8, &[0u8; 112]),
        Err(Error::ProfileOutOfRange(8))
    ));
    assert!(matches!(
        pan1080::set_profile(8),
        Err(Error::ProfileOutOfRange(8))
    ));
    assert!(matches!(
        pan1080::set_report_rate(8, PollingRate::Hz1000),
        Err(Error::ProfileOutOfRange(8))
    ));
    assert!(matches!(
        pan1080::set_mouse_option1(0, 9, &[]),
        Err(Error::ValueOutOfRange { .. })
    ));
}

#[test]
fn payload_limits_are_checked_before_the_frame_exists() {
    let too_big = [0u8; 57];
    assert!(matches!(
        mouse_basic::set_recoil_page(0, 0, &too_big, true),
        Err(Error::PayloadOverflow { got: 57, max: 56 })
    ));
    assert!(matches!(
        pan1080::set_recoil_page(0, 0, &too_big, true),
        Err(Error::PayloadOverflow { got: 57, max: 56 })
    ));
    assert!(matches!(
        rlw::dead_band_write(0, &[0u8; 59]),
        Err(Error::PayloadOverflow { got: 59, max: 58 })
    ));
    assert!(matches!(
        audio::encode(1, 2, &[0u8; 59]),
        Err(Error::PayloadOverflow { got: 59, max: 58 })
    ));
    assert!(matches!(
        audio::set_volume(101),
        Err(Error::ValueOutOfRange { .. })
    ));
}

#[test]
fn pan_dpi_block_refuses_more_than_eight_slots() {
    let slots = [pan1080::PanDpiSlot::default(); 9];
    assert!(matches!(
        pan1080::set_mouse_option1(0, 0, &slots),
        Err(Error::ValueOutOfRange { .. })
    ));
    let eight = [pan1080::PanDpiSlot::default(); 8];
    assert!(pan1080::set_mouse_option1(0, 7, &eight).is_ok());
}

#[test]
fn receiver_versions_are_little_endian_and_zero_means_none() {
    let reply = response(0xF0, &[0x34, 0x12], &[]);
    assert_eq!(
        receiver::parse_usb_version(&reply).expect("usb"),
        Some(0x1234)
    );
    let zero = response(0xF0, &[0, 0], &[]);
    assert_eq!(receiver::parse_usb_version(&zero).expect("usb"), None);

    let reply = response(0xFB, &[0, 0, 7], &[]);
    assert_eq!(receiver::parse_rf_version(&reply).expect("rf"), Some(7));
    let reply = response(0xFB, &[0, 0, 0], &[]);
    assert_eq!(receiver::parse_rf_version(&reply).expect("rf"), None);
}

#[test]
fn pan_version_and_boot_flag_follow_the_vendor_offsets() {
    let reply = response(0x80, &[0x01, 0x02], &[]);
    assert_eq!(
        pan1080::parse_version(0x80, &reply).expect("versão"),
        Some(0x0201)
    );

    let mut boot = [0u8; REPORT_LEN];
    boot[0] = 0xF7;
    boot[7] = 1;
    boot[8] = 1;
    assert!(pan1080::parse_device_is_boot(&boot).expect("boot"));
    boot[8] = 0;
    assert!(!pan1080::parse_device_is_boot(&boot).expect("boot"));
}

#[test]
fn audio_frame_decodes_and_requires_its_terminator() {
    let who = audio::who_am_i().expect("whoAmI");
    let decoded = audio::decode(&who).expect("decode");
    assert_eq!(decoded.control, audio::CONTROL_WHO_AM_I);
    assert_eq!(decoded.param_code, audio::PARAM_WHO_AM_I);
    assert!(decoded.data.is_empty());

    let volume = audio::set_volume(50).expect("volume");
    let decoded = audio::decode(&volume).expect("decode");
    assert_eq!(decoded.control, audio::CONTROL_VOLUME);
    assert_eq!(decoded.param_code, audio::PARAM_VOLUME);
    assert_eq!(decoded.data, [50]);

    let mut broken = volume;
    broken[6] = 0x00;
    assert!(matches!(
        audio::decode(&broken),
        Err(Error::MissingTerminator { .. })
    ));
}

#[test]
fn audio_id_is_the_u16_at_offset_fifty() {
    let mut data = [0u8; 52];
    data[50] = 0x34;
    data[51] = 0x12;
    assert_eq!(audio::id_u16(&data), Some(0x1234));
    assert_eq!(audio::id_u16(&data[..50]), None);
}

#[test]
fn rlw_dead_band_page_parses_pairs_and_checks_the_echo() {
    let payload: Vec<u8> = (0..58).map(|v| v as u8).collect();
    let packet = rlw::dead_band_write(4, &payload).expect("write");
    assert_eq!(&packet[..5], &[0x26, 1, 0, 4, 58]);

    let mut reply = packet;
    reply[1] = rlw::DEAD_BAND_READ;
    let (page, keys) = rlw::parse_dead_band_page(&reply).expect("page");
    assert_eq!(page, 4);
    assert_eq!(keys.len(), 29);
    assert_eq!(keys[0], (0, 1));

    let mut bad = reply;
    bad[0] = 0x25;
    assert!(matches!(
        rlw::parse_dead_band_page(&bad),
        Err(Error::UnexpectedOpcode { .. })
    ));
}

#[test]
fn refusals_are_data_only_and_cover_the_blocklist() {
    assert_eq!(refusals::ALL.len(), 12);
    for (family, opcode) in [
        ("Pan1080 · mouse", 0x02u8),
        ("Pan1080 · mouse", 0xD6),
        ("CH585 · receptor", 0x30),
        ("CH585 · receptor", 0x31),
        ("CH585 · receptor", 0x32),
        ("CH585 · receptor", 0xB0),
        ("CH585 · receptor", 0xB1),
        ("CH585 · receptor", 0xB2),
        ("transporte · 24G/dongle", 0x7F),
        ("transporte · 24G/dongle", 0xF8),
        ("transporte · 24G/dongle", 0xBA),
        ("睿联威 · RLW", 0x0B),
    ] {
        assert!(refusals::contains(family, opcode), "{family} 0x{opcode:02X}");
    }
    assert!(!refusals::contains("CH585 · mouse", 0x01));
    assert_eq!(receiver::REFUSED.len(), 6);
    for entry in receiver::REFUSED {
        assert!(receiver::is_refused(entry.opcode));
        assert!(!entry.reason.is_empty());
    }
    assert!(rlw::REFUSED_REASON.contains("bootloader"));
}

#[test]
fn frames_keep_the_reserved_header_zero_and_the_checksum_valid() {
    for frame in [
        mouse_basic::set_sleep_24g(300).expect("sleep"),
        pan1080::set_profile(3).expect("profile"),
        receiver::set_screen_menu(true, 1).expect("menu"),
    ] {
        assert_eq!(frame.reserved_header(), [0, 0, 0]);
        frame.verify_checksum().expect("checksum");
    }
}

#[test]
fn raw_opcode_builder_still_rejects_oversized_blocks() {
    assert!(matches!(
        Frame::with_raw_opcode(0x53, &[0; 7], &[]),
        Err(Error::PayloadTooLong { got: 7, max: 6 })
    ));
    assert!(matches!(
        Frame::with_raw_opcode(0x53, &[], &[0; 57]),
        Err(Error::BodyTooLong { got: 57 })
    ));
}

#[test]
fn pan_option0_keeps_the_vendor_fps_overwrite_of_the_first_colour() {
    let mut option = pan1080::MouseOption0::default();
    option.battery_colors = [[10, 20, 30], [40, 50, 60]];
    option.fps = true;
    let frame = pan1080::set_mouse_option0(&option).expect("option0");
    // O builder escreve as cores e depois o flag de FPS em 54, como o vendor.
    assert_eq!(&frame.report()[54..60], &[1, 20, 30, 40, 50, 60]);
}
