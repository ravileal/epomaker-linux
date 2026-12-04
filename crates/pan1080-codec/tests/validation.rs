//! Validação de faixa, blocklist e leitura das respostas.

use pan1080_codec::{
    self as pan, parse_device_is_boot, parse_dpi_table, parse_version, set_dpi_table,
    set_keymap_page, set_macro_page, set_profile, set_recoil_page, set_report_rate, DpiSlot, Error,
    PollingRate, COMMANDS, DPI_SLOTS, KEYMAP_PAGES, MACRO_PAGES, RECOIL_READ_PAGES,
    RECOIL_WRITE_PAGES,
};

fn page() -> [u8; 56] {
    [0u8; 56]
}

#[test]
fn profile_is_0_to_7() {
    assert_eq!(set_profile(7).map(|f| f.opcode()), Ok(0x05));
    assert_eq!(set_profile(8).unwrap_err(), Error::ProfileOutOfRange(8));
    assert_eq!(
        set_report_rate(8, PollingRate::Hz1000).unwrap_err(),
        Error::ProfileOutOfRange(8)
    );
    assert_eq!(
        set_keymap_page(8, 0, &page()).unwrap_err(),
        Error::ProfileOutOfRange(8)
    );
}

#[test]
fn pages_follow_the_vendor_loops() {
    assert!(set_keymap_page(0, KEYMAP_PAGES - 1, &page()).is_ok());
    assert_eq!(
        set_keymap_page(0, KEYMAP_PAGES, &page()).unwrap_err(),
        Error::PageOutOfRange {
            page: KEYMAP_PAGES,
            max: KEYMAP_PAGES - 1
        }
    );
    assert!(set_macro_page(0, MACRO_PAGES - 1, &page(), true).is_ok());
    assert_eq!(
        set_macro_page(0, MACRO_PAGES, &page(), true).unwrap_err(),
        Error::PageOutOfRange {
            page: MACRO_PAGES,
            max: MACRO_PAGES - 1
        }
    );
    assert!(set_recoil_page(0, RECOIL_WRITE_PAGES - 1, &[9], true).is_ok());
    assert_eq!(
        set_recoil_page(0, RECOIL_WRITE_PAGES, &[9], true).unwrap_err(),
        Error::PageOutOfRange {
            page: RECOIL_WRITE_PAGES,
            max: RECOIL_WRITE_PAGES - 1
        }
    );
    assert!(pan::get_recoil(0, RECOIL_READ_PAGES - 1).is_ok());
    assert_eq!(
        pan::get_recoil(0, RECOIL_READ_PAGES).unwrap_err(),
        Error::PageOutOfRange {
            page: RECOIL_READ_PAGES,
            max: RECOIL_READ_PAGES - 1
        }
    );
}

#[test]
fn dpi_table_refuses_more_than_eight_slots_and_a_current_past_eight() {
    let slot = DpiSlot {
        x: 800,
        y: 800,
        rgb: [0, 0, 0],
    };
    assert!(set_dpi_table(0, DPI_SLOTS as u8, &Vec::from([slot; DPI_SLOTS])).is_ok());
    assert_eq!(
        set_dpi_table(0, 0, &Vec::from([slot; DPI_SLOTS + 1])).unwrap_err(),
        Error::ValueOutOfRange {
            field: "DPI slots",
            value: (DPI_SLOTS + 1) as i32,
            min: 0,
            max: DPI_SLOTS as i32
        }
    );
    assert_eq!(
        set_dpi_table(0, 9, &[slot]).unwrap_err(),
        Error::ValueOutOfRange {
            field: "current DPI slot",
            value: 9,
            min: 0,
            max: DPI_SLOTS as i32
        }
    );
}

#[test]
fn payloads_are_bounded_by_the_64_byte_report() {
    assert_eq!(
        set_recoil_page(0, 0, &[0u8; 57], false).unwrap_err(),
        Error::BodyTooLong { got: 57, max: 56 }
    );
    assert_eq!(
        pan::Frame::new(0x04, &[0u8; 7], &[], 9).unwrap_err(),
        Error::HeaderTooLong { got: 7, max: 6 }
    );
    assert_eq!(
        pan::Frame::new(0x04, &[], &[0u8; 57], 64).unwrap_err(),
        Error::BodyTooLong { got: 57, max: 56 }
    );
    assert_eq!(
        pan::Frame::new(0x04, &[], &[], 8).unwrap_err(),
        Error::FrameLength(8)
    );
    assert_eq!(
        pan::Frame::new(0x53, &[], &[0u8; 56], 63).unwrap_err(),
        Error::FrameLength(63)
    );
}

#[test]
fn rates_round_trip_through_the_code_byte() {
    for rate in [
        PollingRate::Hz125,
        PollingRate::Hz250,
        PollingRate::Hz500,
        PollingRate::Hz1000,
        PollingRate::Hz2000,
        PollingRate::Hz4000,
        PollingRate::Hz8000,
    ] {
        assert_eq!(PollingRate::from_code(rate.code()), Some(rate));
    }
    assert_eq!(PollingRate::from_code(3), None);
    assert!(PollingRate::Hz8000.is_high_rate());
    assert!(!PollingRate::Hz1000.is_high_rate());
}

#[test]
fn the_eighteen_map_rows_split_into_sixteen_send_and_two_refusals() {
    assert_eq!(COMMANDS.len(), 18);
    let send: Vec<u8> = COMMANDS
        .iter()
        .filter(|command| command.kind == pan::Kind::Send)
        .map(|command| command.opcode)
        .collect();
    let refused: Vec<u8> = COMMANDS
        .iter()
        .filter(|command| command.kind == pan::Kind::Refused)
        .map(|command| command.opcode)
        .collect();
    assert_eq!(send.len(), 16, "dezesseis comandos de envio");
    assert_eq!(
        refused,
        vec![0x02, 0xD6],
        "blocklist: reset de MCU e de fábrica"
    );
    for command in COMMANDS {
        assert_eq!(
            command.kind == pan::Kind::Refused,
            pan::refusals::is_refused(command.opcode),
            "{} 0x{:02x}: recusa declarada e blocklist discordam",
            command.name,
            command.opcode
        );
        assert_eq!(
            command.builder.is_some(),
            command.kind == pan::Kind::Send,
            "{} 0x{:02x}: builder ausente num comando de envio",
            command.name,
            command.opcode
        );
    }
    for refusal in pan::REFUSED {
        assert!(pan::refusals::is_refused(refusal.opcode));
    }
}

#[test]
fn no_builder_emits_a_refused_opcode() {
    let frames = [
        pan::set_report_rate(0, PollingRate::Hz1000),
        pan::set_profile(0),
        pan::set_keymap_page(0, 0, &page()),
        pan::set_macro_page(0, 0, &page(), true),
        pan::set_key_simple(0, 0, [0; 4]),
        pan::set_mouse_option0(&pan::MouseOption0::default()),
        pan::set_dpi_table(0, 0, &[]),
        pan::set_downcount(0),
        pan::set_recoil_page(0, 0, &[], true),
        pan::get_version(),
        pan::get_oled_version(),
        pan::get_keymap(0),
        pan::get_mouse_option0(),
        pan::get_mouse_option1(0),
        pan::get_recoil(0, 0),
        pan::get_device_is_boot(),
    ];
    for frame in frames {
        let frame = frame.expect("parâmetros neutros válidos");
        assert!(
            !pan::refusals::is_refused(frame.opcode()),
            "0x{:02x} saiu da blocklist",
            frame.opcode()
        );
    }
    assert_eq!(pan::read_plan().len(), 7, "sete GETs no plano de leitura");
    for step in pan::read_plan() {
        assert!(!pan::refusals::is_refused(step.opcode));
        step.frame.verify().expect("frame de leitura selado");
    }
}

#[test]
fn version_and_boot_parsers_follow_the_vendor() {
    let mut report = [0u8; 64];
    report[0] = 0x80;
    report[1] = 0x34;
    report[2] = 0x12;
    assert_eq!(parse_version(0x80, &report), Ok(Some(0x1234)));

    report[0] = 0xAD;
    assert_eq!(parse_version(0xAD, &report), Ok(Some(0x1234)));

    report[1] = 0;
    report[2] = 0;
    assert_eq!(
        parse_version(0xAD, &report),
        Ok(None),
        "zero é não informado"
    );

    report[0] = 0xD4;
    assert_eq!(
        parse_version(0x80, &report),
        Err(Error::UnexpectedOpcode {
            expected: 0x80,
            found: 0xD4
        })
    );

    let mut boot = [0u8; 64];
    boot[0] = 0xF7;
    boot[7] = 1;
    boot[8] = 1;
    assert_eq!(parse_device_is_boot(&boot), Ok(true));
    boot[8] = 0;
    assert_eq!(parse_device_is_boot(&boot), Ok(false));
}

#[test]
fn dpi_response_is_read_in_the_vendor_layout() {
    let mut report = [0u8; 64];
    report[0] = 0xD4;
    report[2] = 2;
    report[3] = 2;
    report[8..10].copy_from_slice(&800u16.to_le_bytes());
    report[10..12].copy_from_slice(&1600u16.to_le_bytes());
    report[24..26].copy_from_slice(&800u16.to_le_bytes());
    report[26..28].copy_from_slice(&1200u16.to_le_bytes());
    report[40..43].copy_from_slice(&[0xFF, 0x00, 0x00]);
    report[43..46].copy_from_slice(&[0x00, 0xFF, 0x00]);

    let table = parse_dpi_table(&report).expect("tabela válida");
    assert_eq!(table.current, 2);
    assert_eq!(
        table.slots,
        vec![
            DpiSlot {
                x: 800,
                y: 800,
                rgb: [0xFF, 0, 0]
            },
            DpiSlot {
                x: 1600,
                y: 1200,
                rgb: [0, 0xFF, 0]
            },
        ]
    );

    report[2] = 9;
    let table = parse_dpi_table(&report).expect("atual > 8 vira 0 no vendor");
    assert_eq!(table.current, 0);

    report[3] = 9;
    assert_eq!(
        parse_dpi_table(&report),
        Err(Error::Malformed("contagem de DPI maior que 8"))
    );
}
