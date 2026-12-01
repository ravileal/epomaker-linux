//! End-to-end scenarios over the simulated keyboard: handshake, a full keymap
//! read/write, matrix pages, macros and the unhandled path.
//!
//! Everything here is offline — no HID device is opened, no feature report is
//! sent. `Simulator` answers with the same byte layouts as QMK's
//! `raw_hid_receive()`.

use via_codec::{
    check_protocol, ChannelId, CommandId, Geometry, KeyboardValueId, Keycode, Plan, Report,
    Request, Response, Simulator, EPOMAKER_VID, MAX_DATA, RAW_USAGE, RAW_USAGE_PAGE, REPORT_ID,
    REPORT_LEN,
};

/// A 100-key-class board: 6 rows × 17 columns, 4 layers, as the 100-key
/// EPOMAKER models lay out their matrix.
fn board() -> Geometry {
    Geometry::new(4, 6, 17).unwrap()
}

fn ask(sim: &mut Simulator, request: Request) -> Response {
    let reply = sim.handle_request(&request).unwrap();
    Response::decode(&reply).unwrap()
}

#[test]
fn vendor_bundle_constants_are_the_protocol_constants() {
    assert_eq!(REPORT_LEN, 32);
    assert_eq!(REPORT_ID, 0);
    assert_eq!(RAW_USAGE_PAGE, 0xFF60);
    assert_eq!(RAW_USAGE, 0x61);
    assert_eq!(EPOMAKER_VID, 0x342d);
    assert_eq!(via_codec::vendor::MIN_SUPPORTED, 0x0009);
    assert_eq!(MAX_DATA, 28);
}

#[test]
fn handshake_accepts_version_nine_and_rejects_eight() {
    let mut sim = Simulator::new(board());
    match ask(&mut sim, Request::get_protocol_version()) {
        Response::ProtocolVersion { version } => {
            assert_eq!(version, 9);
            assert_eq!(check_protocol(version), Ok(9), "vendor minimum is 9");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(check_protocol(8).is_err());
}

#[test]
fn full_keymap_read_ends_with_a_partial_chunk() {
    let geometry = board(); // 4 × 6 × 17 = 408 keycodes = 816 bytes
    let mut sim = Simulator::new(geometry);
    let blob: Vec<u8> = (0..geometry.bytes())
        .map(|i| ((i * 5) % 256) as u8)
        .collect();
    sim.set_keymap(&blob);

    let layer_count = match ask(&mut sim, Request::GetLayerCount) {
        Response::LayerCount { count } => count,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(layer_count, 4);

    let geometry = Geometry::from_device(layer_count, 6, 17).unwrap();
    let plan = Plan::keymap(&geometry).unwrap();
    assert_eq!(plan.total(), 816);
    assert_eq!(plan.chunk_count(), 30); // 29 full reports + 4 bytes
    assert_eq!(
        *plan.chunks().last().unwrap(),
        via_codec::Chunk {
            offset: 812,
            len: 4
        }
    );

    let replies: Vec<Report> = plan
        .read_requests()
        .iter()
        .map(|request| sim.handle_request(request).unwrap())
        .collect();
    let read_back = plan.assemble(&replies).unwrap();
    assert_eq!(read_back, blob);

    // The last keycode occupies the final two bytes and survives the split.
    let keycodes = geometry.decode_keymap(&read_back).unwrap();
    assert_eq!(keycodes.len(), 408);
    assert_eq!(
        keycodes[407].to_buffer(),
        [blob[814], blob[815]],
        "last slot must land in the partial chunk"
    );
}

#[test]
fn write_then_read_back_a_single_slot() {
    let mut sim = Simulator::new(board());
    let request = Request::set_keycode(2, 5, 16, Keycode(0x0052)); // KC_ESC in the corner
    let echo = sim.handle_request(&request).unwrap();
    assert_eq!(
        Response::decode(&echo)
            .unwrap()
            .verify_echo(&request.encode().unwrap()),
        Ok(())
    );

    assert_eq!(
        ask(&mut sim, Request::get_keycode(2, 5, 16)),
        Response::Keycode {
            layer: 2,
            row: 5,
            col: 16,
            keycode: Keycode(0x0052)
        }
    );
}

#[test]
fn switch_matrix_page_holds_nine_rows_of_seventeen_columns() {
    let mut sim = Simulator::new(board());
    sim.set_matrix_row(0, 0b1);
    sim.set_matrix_row(5, 0b1000_0000);

    match ask(&mut sim, Request::get_switch_matrix(0)) {
        Response::SwitchMatrix { offset, rows } => {
            assert_eq!(offset, 0);
            assert_eq!(rows.len(), 28);
            let parsed = Response::SwitchMatrix { offset, rows }.matrix_rows(17);
            assert_eq!(parsed.len(), 9, "28 bytes / 3 bytes per row");
            assert_eq!(parsed[0], 1);
            assert_eq!(parsed[5], 0b1000_0000);
            // Rows the 6-row matrix does not have read as unpressed.
            assert_eq!(&parsed[6..], &[0u32; 3]);
        }
        other => panic!("unexpected {other:?}"),
    }

    // Page 2 starts at row 9, where the matrix is unpressed.
    match ask(&mut sim, Request::get_switch_matrix(9)) {
        Response::SwitchMatrix { offset, rows } => {
            assert_eq!(offset, 9);
            assert!(Response::SwitchMatrix { offset, rows }
                .matrix_rows(17)
                .iter()
                .all(|row| *row == 0));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn macro_transfer_uses_the_device_reported_size() {
    let mut sim = Simulator::new(board()).with_macro_buffer(1000);
    let size = match ask(&mut sim, Request::MacroGetBufferSize) {
        Response::MacroBufferSize { size } => size,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(size, 1000);

    let plan = Plan::macro_buffer(size).unwrap();
    assert_eq!(plan.chunk_count(), 36); // 35 * 28 = 980, + 20
    let payload: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    for request in plan.write_requests(&payload).unwrap() {
        sim.handle_request(&request).unwrap();
    }
    let replies: Vec<Report> = plan
        .read_requests()
        .iter()
        .map(|request| sim.handle_request(request).unwrap())
        .collect();
    assert_eq!(plan.assemble(&replies).unwrap(), payload);
}

#[test]
fn custom_channel_round_trip_and_save() {
    let mut sim = Simulator::new(board());
    sim.handle_request(&Request::custom_set(ChannelId::Custom, 1, [0x10, 0x20]))
        .unwrap();
    match ask(&mut sim, Request::custom_get(ChannelId::Custom, 1)) {
        Response::CustomValue {
            channel,
            value_id,
            data,
        } => {
            assert_eq!((channel, value_id), (0, 1));
            assert_eq!(&data[..2], &[0x10, 0x20]);
        }
        other => panic!("unexpected {other:?}"),
    }
    let echo = sim
        .handle_request(&Request::custom_save(ChannelId::Custom))
        .unwrap();
    assert_eq!(
        Response::decode(&echo).unwrap(),
        Response::Echo {
            command: CommandId::CustomSave,
            report: echo
        }
    );
}

#[test]
fn unknown_value_reports_unhandled_instead_of_erroring() {
    let mut sim = Simulator::new(board());
    // 0x02 with value ID 0x05: device indication is write-only in QMK.
    let mut request = Report::for_command(CommandId::GetKeyboardValue);
    request.set_byte(1, KeyboardValueId::DeviceIndication.as_u8());
    let reply = sim.handle(&request);
    assert_eq!(Response::decode(&reply).unwrap(), Response::Unhandled);
}

#[test]
fn drafting_a_write_for_the_wrong_length_fails_before_the_wire() {
    let plan = Plan::keymap(&board()).unwrap();
    assert!(plan.write_requests(&[0u8; 815]).is_err());
    assert!(plan.write_requests(&[0u8; 817]).is_err());
    assert_eq!(plan.write_requests(&[0u8; 816]).unwrap().len(), 30);
}
