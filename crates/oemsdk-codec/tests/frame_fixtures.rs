//! Fixtures byte a byte e as recusas de fronteira do frame.
//!
//! Cada vetor abaixo sai da fórmula do vendor, e a doc de cada teste diz qual
//! expressão do bundle o produz. O único vetor **literal** no código do vendor é
//! `[0, 0, 0, 85]` (tecla desligada), que está em [`buttons`].

use oemsdk_codec::buttons::Button;
use oemsdk_codec::frame::{self, Request, Response};
use oemsdk_codec::{Cmd, Error};

/// Monta a expectativa a partir dos campos, sem passar pelo nosso codificador —
/// é a fórmula do vendor escrita à mão (`tj` + `nj`).
fn expect(cmd: u8, addr: u16, payload: &[u8]) -> [u8; 16] {
    let mut frame = [0u8; 16];
    frame[0] = cmd;
    frame[2] = (addr >> 8) as u8;
    frame[3] = addr as u8;
    frame[4] = payload.len() as u8;
    frame[5..5 + payload.len()].copy_from_slice(payload);
    let sum = frame[..15].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    frame[15] = 85u8.wrapping_sub(sum).wrapping_sub(8);
    frame
}

#[test]
fn device_on_line_request_is_byte_exact() {
    // `nj(XA.DeviceOnLine, 0, [])` — re/vendor/bundle.pretty.js:79884
    let request = Request::new(Cmd::DeviceOnLine);
    let frame = request.encode().unwrap();
    assert_eq!(
        frame,
        [
            0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x4A
        ]
    );
    assert_eq!(frame, expect(3, 0, &[]));
}

#[test]
fn battery_request_is_byte_exact() {
    // `nj(XA.BatteryLevel, 0, [])` — :78692
    assert_eq!(
        Request::new(Cmd::BatteryLevel).encode().unwrap(),
        [
            0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x49
        ]
    );
}

#[test]
fn dongle_and_firmware_version_requests_are_byte_exact() {
    // `nj(XA.GetDongleVersion, 0, [])` — :79846; `nj(XA.ReadVersionID, 0, [])` — :79833
    assert_eq!(
        Request::new(Cmd::GetDongleVersion).encode().unwrap(),
        expect(29, 0, &[])
    );
    assert_eq!(
        Request::new(Cmd::ReadVersionID).encode().unwrap(),
        expect(18, 0, &[])
    );
    // 0x1D = 29 e 0x12 = 18, com o checksum de 15 bytes de zeros.
    assert_eq!(Request::new(Cmd::GetDongleVersion).encode().unwrap()[15], 0x30);
    assert_eq!(Request::new(Cmd::ReadVersionID).encode().unwrap()[15], 0x3B);
}

#[test]
fn read_page_request_carries_len_zero_bytes() {
    // `readPage` monta `new Uint8Array(t)` de zeros e chama `nj(XA.ReadFlashData, e, n)`
    // — :77607
    let frame = Request::with_payload(Cmd::ReadFlashData, 0, vec![0u8; 10])
        .encode()
        .unwrap();
    assert_eq!(
        frame,
        [
            0x08, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x3B
        ]
    );
}

#[test]
fn write_byte_mirrored_is_value_and_complement() {
    // `writeByteMirrored(0, 1)` para 1000 Hz: `[1, 85 - 1]` — :77645
    let frame = Request::with_payload(Cmd::WriteFlashData, 0, [1u8, 84])
        .encode()
        .unwrap();
    assert_eq!(
        frame,
        [
            0x07, 0x00, 0x00, 0x00, 0x02, 0x01, 0x54, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0xEF
        ]
    );
}

#[test]
fn enter_pair_frame_matches_the_vendor_hand_built_layout() {
    // `n[0] = DongleEnterPair, n[4] = 2, n[7] = cid, n[15] = tj(n)` — :78721
    let mut frame = [0u8; 16];
    frame[0] = 0x05;
    frame[4] = 2;
    frame[7] = 0x21;
    let frame = frame::seal(frame);
    assert_eq!(
        frame,
        [
            0x05, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x21, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x25
        ]
    );
}

#[test]
fn set_profile_request_is_byte_exact() {
    // `nj(XA.SetCurrentConfig, 0, [e])` — :78546
    assert_eq!(
        Request::with_payload(Cmd::SetCurrentConfig, 0, [2u8])
            .encode()
            .unwrap(),
        [
            0x0F, 0x00, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x3B
        ]
    );
}

#[test]
fn checksum_is_the_vendor_formula_with_the_minus_eight() {
    // `(85 - soma) - 8`: frame zero dá 85 - 8 = 77 = 0x4D (:76699)
    assert_eq!(frame::checksum(&[0u8; 15]), 0x4D);
    // e o mesmo `85` sem o `- 8` é o checksum de estrutura (:77727)
    assert_eq!(frame::struct_crc(&[0, 0, 0]), 0x55);
    assert_eq!(
        frame::struct_crc(&[0, 0, 0]),
        frame::checksum(&[0u8; 15]).wrapping_add(8)
    );
}

#[test]
fn disabled_button_record_is_the_vendor_literal() {
    // `[0, 0, 0, 85]` — :79810 (`Array.from({length: 12}, () => [0, 0, 0, 85])`)
    // e :79221 (`resetButton`).
    assert_eq!(Button::DISABLED.encode(), [0x00, 0x00, 0x00, 85]);
    assert_eq!(Button::decode(&[0, 0, 0, 85]).unwrap(), Button::DISABLED);
}

#[test]
fn macro_button_encodes_kind_hi_lo_and_checksum() {
    // `n === 6` → `{macroId: r, loopCount: i}` — :79244
    assert_eq!(
        Button::macro_slot(3, 5).encode(),
        [6, 3, 5, 85 - 6 - 3 - 5]
    );
}

#[test]
fn response_parses_header_and_payload() {
    let reply = expect(4, 0, &[77, 1, 0x0C, 0x80]);
    let response = Response::parse(&reply).unwrap();
    assert_eq!(response.cmd, 4);
    assert_eq!(response.status, 0);
    assert_eq!(response.addr, 0);
    assert_eq!(response.len, 4);
    assert_eq!(response.payload, vec![77, 1, 0x0C, 0x80]);
    // índice absoluto, como o vendor lê (`t.data[5]`)
    assert_eq!(response.data(5).unwrap(), 77);
    assert_eq!(response.data(8).unwrap(), 0x80);
    assert!(response.data(9).is_err());
}

#[test]
fn response_rejects_a_wrong_checksum() {
    let mut reply = expect(4, 0, &[77]);
    reply[15] ^= 0xFF;
    assert!(matches!(
        Response::parse(&reply),
        Err(Error::Checksum { .. })
    ));
}

#[test]
fn response_rejects_a_foreign_command_echo() {
    let reply = expect(4, 0, &[77]);
    assert_eq!(
        Response::parse_echo(&reply, Cmd::BatteryLevel).unwrap().cmd,
        4
    );
    assert!(matches!(
        Response::parse_echo(&reply, Cmd::DeviceOnLine),
        Err(Error::UnexpectedCmd { .. })
    ));
}

#[test]
fn request_refuses_payload_over_ten_bytes() {
    let request = Request::with_payload(Cmd::WriteFlashData, 0, vec![0u8; 11]);
    assert_eq!(
        request.encode(),
        Err(Error::PayloadTooLong { got: 11, max: 10 })
    );
}

#[test]
fn frame_address_is_big_endian() {
    // `addr: e[2] << 8 | e[3]` — :76714
    let frame = Request::with_payload(Cmd::ReadFlashData, 0x0142, vec![0u8; 4])
        .encode()
        .unwrap();
    assert_eq!(&frame[2..4], &[0x01, 0x42]);
    assert_eq!(Response::parse(&frame).unwrap().addr, 0x0142);
}

#[test]
fn command_table_is_complete_and_disjoint() {
    assert_eq!(Cmd::ALL.len(), 22);
    assert_eq!(Cmd::IMPLEMENTED.len(), 17);
    assert_eq!(Cmd::DOCUMENTED_ONLY.len(), 5);
    for cmd in Cmd::DOCUMENTED_ONLY {
        assert!(!Cmd::IMPLEMENTED.contains(&cmd));
    }
    for cmd in Cmd::ALL {
        assert_eq!(Cmd::from_u8(cmd.as_u8()), Some(cmd));
        assert!(!cmd.vendor_name().is_empty());
    }
    // os valores da enumeração `XA` (:76682), um a um
    let values: Vec<u8> = Cmd::ALL.iter().map(|c| c.as_u8()).collect();
    assert_eq!(
        values,
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 14, 15, 18, 20, 21, 22, 23, 24, 25, 29, 44, 45]
    );
}

#[test]
fn report_id_is_eight_and_payload_cap_is_ten() {
    assert_eq!(oemsdk_codec::REPORT_ID, 8);
    assert_eq!(oemsdk_codec::FRAME_LEN, 16);
    assert_eq!(oemsdk_codec::MAX_PAYLOAD, 10);
}
