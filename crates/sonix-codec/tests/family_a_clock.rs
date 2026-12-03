//! Family-A (`AA 55`) clock: golden byte-for-byte against the vendor builder.
//!
//! Source: `re/vendor/bundle.pretty.js` — command table `kF` at `:101371`
//! (`SET_TEMPORARY_COMMAND_DATA: 52` at `:101405`), the frame builder `SF` at
//! `:101314` (magic `0xAA`, cmd at 1, length at 2, address at 3–4, last-packet
//! flag at 6, payload from 8) and `setTftDateTime`/`OI` at `:102657-102672`
//! (`[90, 1, 90, yy, mm, dd, hh, mi, ss, weekday]`).
//!
//! Status: `IMPLEMENTADO NÃO TESTADO` — the bytes were never sent to a board
//! (the upstream document says the cmd-52 path is not hardware-verified on
//! firmware 1.07).

use sonix_codec::{
    web_clock_packet, web_sleep_packet, Clock, Error, WebFrame, WEB_CLOCK_MARKER,
    WEB_CMD_TEMPORARY_DATA, WEB_SLEEP_SUPPORTED, WEB_TEMPORARY_CONTENT_SIZE,
};

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn family_a_clock_frame_is_byte_identical_to_the_vendor() {
    let clock = Clock::new(2026, 11, 30, 14, 5, 9).expect("valid clock");
    // 2026-11-30 was a Monday → weekday 1 (Sunday = 0).
    let frame: WebFrame = web_clock_packet(&clock, clock.day_of_week()).expect("frame");
    let b = frame.as_bytes();

    assert_eq!(
        hex(&b[..18]),
        "aa 34 18 00 00 00 01 00 5a 01 5a 1a 0b 1e 0e 05 09 01",
        "AA 34 <len=24> <addr=0> <flag=1> | 5A 01 5A yy mm dd hh mi ss weekday"
    );
    assert!(
        b[18..].iter().all(|byte| *byte == 0),
        "resto do relatório zerado, veio {}",
        hex(&b[18..])
    );
    assert_eq!(b[0], 0xAA, "magic de saída do perfil A");
    assert_eq!(b[1], 52, "SET_TEMPORARY_COMMAND_DATA (bundle:101405)");
    assert_eq!(b[2], 24, "contentSize padrão do xF, não os 10 bytes de payload");
    assert_eq!((b[3], b[4]), (0, 0), "addrStart 0");
    assert_eq!(b[5], 0, "otherHeader ausente");
    assert_eq!(b[6], 1, "flag de último pacote (um só frame)");
    assert_eq!(b[7], 0, "byte 7 do perfil A não é checksum");
}

#[test]
fn family_a_clock_constants_match_the_vendor_table() {
    assert_eq!(WEB_CMD_TEMPORARY_DATA, 52);
    assert_eq!(WEB_CLOCK_MARKER, 0x5A);
    assert_eq!(WEB_TEMPORARY_CONTENT_SIZE, 24);
    assert_eq!(WEB_TEMPORARY_CONTENT_SIZE as usize - 8, 16, "cabeçalho de 8 bytes");
}

#[test]
fn family_a_clock_covers_the_sunday_and_year_edges() {
    // Domingo = 0 e 2000 = ano 0 no byte 3.
    let clock = Clock::new(2000, 1, 2, 0, 0, 0).expect("valid clock");
    assert_eq!(clock.day_of_week(), 0, "2000-01-02 foi domingo");
    let b = *web_clock_packet(&clock, 0).expect("frame").as_bytes();
    assert_eq!(&b[8..18], &[0x5A, 0x01, 0x5A, 0x00, 1, 2, 0, 0, 0, 0]);

    // 2099 não estoura o byte de ano: 99.
    let clock = Clock::new(2099, 12, 31, 23, 59, 59).expect("valid clock");
    let b = *web_clock_packet(&clock, 5).expect("frame").as_bytes();
    assert_eq!(&b[8..18], &[0x5A, 0x01, 0x5A, 99, 12, 31, 23, 59, 59, 5]);
}

#[test]
fn family_a_clock_refuses_weekday_outside_zero_to_six() {
    let clock = Clock::new(2026, 11, 30, 14, 5, 9).expect("valid clock");
    assert_eq!(
        web_clock_packet(&clock, 7).unwrap_err(),
        Error::OutOfRange {
            field: "clock weekday",
            value: 7,
            max: 6,
        }
    );
    // O vendor também recusa antes de montar (`if (r < 0 || r > 6) return`).
    assert!(web_clock_packet(&clock, 6).is_ok());
}

#[test]
fn family_a_clock_refuses_an_impossible_date() {
    let bad = Clock {
        year: 2026,
        month: 2,
        day: 29,
        hour: 0,
        minute: 0,
        second: 0,
    };
    assert!(web_clock_packet(&bad, 0).is_err(), "2026 não é bissexto");
}

#[test]
fn family_a_sleep_is_refused_with_the_reason() {
    assert!(!WEB_SLEEP_SUPPORTED);
    match web_sleep_packet(5) {
        Err(Error::Unsupported(why)) => {
            assert!(why.contains("não determinado"), "{why}");
            assert!(why.contains("101371-101438"), "sem a linha da tabela: {why}");
        }
        other => panic!("esperado Unsupported, veio {other:?}"),
    }
    // Todos os quatro passos do perfil B continuam sem equivalente no A.
    for minutes in [0u8, 1, 5, 30] {
        assert!(web_sleep_packet(minutes).is_err());
    }
}
