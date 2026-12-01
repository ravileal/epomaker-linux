//! Property tests: `via-codec` must survive anything on the wire.
//!
//! Every test below is a total function over arbitrary bytes: the decoder may
//! answer `Err`, but it may never panic, over-read, or report success for data
//! it cannot re-encode.

use proptest::prelude::*;
use via_codec::{BufferKind, Geometry, Plan, Report, Request, Response};

fn cfg() -> ProptestConfig {
    // 96 keeps the workspace suite short; CODEC_FUZZ_CASES raises it for a
    // longer local sweep without changing the default.
    let cases = std::env::var("CODEC_FUZZ_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(96);
    ProptestConfig {
        cases,
        ..ProptestConfig::default()
    }
}

fn any_report() -> impl Strategy<Value = Report> {
    prop::collection::vec(any::<u8>(), 32)
        .prop_map(|v| Report::from(<[u8; 32]>::try_from(v).expect("32 bytes")))
}

/// 0..=128 bytes, plus the lengths the protocol actually cares about.
fn any_frame() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128),
        prop::collection::vec(any::<u8>(), 0..=0),
        prop::collection::vec(any::<u8>(), 31..=31),
        prop::collection::vec(any::<u8>(), 32..=32),
        prop::collection::vec(any::<u8>(), 33..=33),
        prop::collection::vec(any::<u8>(), 63..=63),
        prop::collection::vec(any::<u8>(), 64..=64),
        prop::collection::vec(any::<u8>(), 65..=65),
        prop::collection::vec(any::<u8>(), 128..=128),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    /// `Report::from_wire` is the only slice-shaped entry point here.
    #[test]
    fn from_wire_is_total(bytes in any_frame()) {
        match Report::from_wire(&bytes) {
            Ok(report) => {
                prop_assert!(bytes.len() == 32 || bytes.len() == 33);
                if bytes.len() == 32 {
                    prop_assert_eq!(&report.as_array()[..], &bytes[..]);
                } else {
                    prop_assert_eq!(bytes[0], 0);
                    prop_assert_eq!(&report.as_array()[..], &bytes[1..]);
                }
            }
            Err(_) => {
                prop_assert!(bytes.len() != 32 && bytes.len() != 33
                    || (bytes.len() == 33 && bytes[0] != 0));
            }
        }
    }

    #[test]
    fn response_decode_encode_is_a_fixed_point(report in any_report()) {
        if let Ok(response) = Response::decode(&report) {
            let encoded = response.encode();
            prop_assert!(encoded.is_ok(), "decoded {:?} failed to encode: {:?}", response, encoded);
            let again = Response::decode(&encoded.unwrap()).expect("self-encoded response");
            prop_assert_eq!(again, response);
        }
    }

    #[test]
    fn request_decode_encode_is_a_fixed_point(report in any_report()) {
        if let Ok(request) = Request::decode(&report) {
            let encoded = request.encode();
            prop_assert!(encoded.is_ok(), "decoded {:?} failed to encode: {:?}", request, encoded);
            let again = Request::decode(&encoded.unwrap()).expect("self-encoded request");
            prop_assert_eq!(again, request);
        }
    }

    #[test]
    fn matrix_rows_never_panics(cols in any::<u8>(), payload in prop::collection::vec(any::<u8>(), 29)) {
        // A reply that always decodes as SwitchMatrix, so the row splitter is
        // reached for every generated column count, including 0.
        let mut report = Report::from([0u8; 32]);
        report.set_byte(0, 0x02); // GET_KEYBOARD_VALUE
        report.set_byte(1, 0x03); // SwitchMatrix
        for (i, byte) in payload.iter().enumerate() {
            report.set_byte(2 + i, *byte);
        }
        let response = Response::decode(&report).expect("switch matrix reply");
        let rows = response.matrix_rows(cols);
        // 28-byte window, one row per ceil(cols/8) bytes.
        prop_assert!(rows.len() <= 28);
    }

    #[test]
    fn decode_keymap_round_trips_when_it_accepts(
        layers in 0u8..=32,
        rows in 1u8..=16,
        cols in 1u8..=32,
        blob in prop::collection::vec(any::<u8>(), 0..=200),
    ) {
        let geometry = Geometry::new(layers, rows, cols).expect("bounded geometry");
        match geometry.decode_keymap(&blob) {
            Ok(keycodes) => {
                prop_assert_eq!(blob.len(), geometry.bytes());
                let back = geometry.encode_keymap(&keycodes).expect("encode decoded keymap");
                prop_assert_eq!(back, blob);
            }
            Err(_) => prop_assert_ne!(blob.len(), geometry.bytes()),
        }
    }

    #[test]
    fn assemble_is_total(
        kind in prop_oneof![Just(BufferKind::Keymap), Just(BufferKind::Macro)],
        total in 0usize..=200,
        replies in prop::collection::vec(any_report(), 0..=8),
    ) {
        let plan = Plan::new(kind, total).expect("bounded total");
        if let Ok(out) = plan.assemble(&replies) {
            prop_assert_eq!(out.len(), total);
            prop_assert_eq!(replies.len(), plan.chunk_count());
        }
    }
}

/// Deterministic adversarial frames: targeted at the format's own foot-guns.
#[test]
fn adversarial_frames_are_rejected_or_safe() {
    // All zeros / all 0xFF: byte 0 is an unknown command (0x00 is not a
    // CommandId here) or the "unhandled" marker.
    for fill in [0x00u8, 0xFF] {
        let report = Report::from([fill; 32]);
        if let Ok(response) = Response::decode(&report) {
            let _ = response.encode();
        }
        let _ = Request::decode(&report);
        // 33-byte wire form with a foreign report ID must be refused.
        let mut wire = [fill; 33];
        if fill != 0 {
            wire[0] = fill;
            assert!(Report::from_wire(&wire).is_err());
        }
    }

    // Report ID missing: 32 bytes are accepted, 31 garbage bytes are not.
    assert!(Report::from_wire(&[0u8; 31]).is_err());
    assert!(Report::from_wire(&[0u8; 32]).is_ok());

    // Length field larger than the buffer: every chunked command carries at
    // most 28 data bytes, so 29 must be refused. The two read commands reject
    // it in `Response::decode`; writes echo back and are only validated by
    // `Request::decode`.
    for command in [0x12u8, 0x13, 0x0E, 0x0F] {
        let mut report = Report::from([0u8; 32]);
        report.set_byte(0, command);
        report.set_byte(3, 29);
        assert!(Request::decode(&report).is_err(), "request 0x{command:02x}");
        if matches!(command, 0x12 | 0x0E) {
            assert!(
                Response::decode(&report).is_err(),
                "response 0x{command:02x}"
            );
        }
    }

    // Matrix row width zero (a broken keyboard definition) must not panic.
    let mut report = Report::from([0u8; 32]);
    report.set_byte(0, 0x02); // GET_KEYBOARD_VALUE
    report.set_byte(1, 0x03); // SwitchMatrix
    let response = Response::decode(&report).expect("switch matrix reply");
    assert!(response.matrix_rows(0).is_empty());
}
