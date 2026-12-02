//! Teste byte-exato do frame de cor de tela, com o caso de alpha parcial e o
//! transporte prefixado com `0x55`.
//!
//! Layout provado em `re/analysis/features-stream/REPORT.md` §3 e conferido na
//! desassembleagem: `movw $0x1400,0x160` + `movb $0x1,0x162` guardam opcode e
//! flag; o builder lê o u16 em `cmd+0x21` (`0x140076abc`) e escreve em
//! `report[0..2]`, o que dá `14 01`; o corpo de 3 bytes entra em `+2`; o
//! checksum é `0xFF - soma` em `[7]` (modo Bit7) ou `[8]` (Bit8); o transporte
//! `kind >= 2` prefixa `0x55` e o report vira 65 bytes.

use epomaker_screen::{ChecksumMode, Frame, Rgb, TransportKind};

/// Report com zeros à direita até `len` bytes.
fn padded(prefix: &[u8], len: usize) -> Vec<u8> {
    let mut v = prefix.to_vec();
    v.resize(len, 0);
    v
}

#[test]
fn pure_red_is_64_bytes_exact() {
    let frame = Frame::from_color(Rgb::new(0xFF, 0x00, 0x00));
    assert_eq!(frame.len(), 64);
    assert_eq!(
        frame.as_bytes(),
        padded(&[0x14, 0x01, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xEB], 64).as_slice()
    );
    // 0x14 + 0x01 + 0xFF = 0x114 -> low 0x14 -> !0x14 = 0xEB
    assert_eq!(frame.checksum(), 0xEB);
    assert_eq!(frame.command_word(), 0x0114);
    assert_eq!(frame.flag(), 0x01);
    assert_eq!(frame.rgb(), Rgb::new(0xFF, 0, 0));
}

#[test]
fn pure_red_with_transport_prefix_is_65_bytes() {
    let frame = Frame::from_color_for(Rgb::new(0xFF, 0x00, 0x00), TransportKind::Kind2);
    assert_eq!(frame.len(), 65);
    assert_eq!(
        frame.as_bytes(),
        padded(&[0x55, 0x14, 0x01, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xEB], 65).as_slice()
    );
    assert_eq!(frame.checksum_index(), 8);
    assert_eq!(frame.rgb(), Rgb::new(0xFF, 0, 0));
}

#[test]
fn partial_alpha_premultiplies_before_the_checksum() {
    let rgb = Rgb::new(200, 100, 50).premultiplied(128);
    assert_eq!(rgb, Rgb::new(100, 50, 25));

    let frame = Frame::from_color(rgb);
    // 0x14 + 0x01 + 100 + 50 + 25 = 196 (0xC4) -> !0xC4 = 0x3B
    assert_eq!(
        frame.as_bytes(),
        padded(&[0x14, 0x01, 100, 50, 25, 0x00, 0x00, 0x3B], 64).as_slice()
    );
}

#[test]
fn zero_alpha_is_black_in_the_body() {
    let frame = Frame::from_color(Rgb::WHITE.premultiplied(0));
    assert_eq!(&frame.as_bytes()[2..5], &[0, 0, 0]);
    assert_eq!(frame.as_bytes()[7], 0xEA);
}

#[test]
fn bit8_mode_puts_the_checksum_one_byte_later() {
    let frame = Frame::build(Rgb::new(0xFF, 0, 0), TransportKind::Legacy, ChecksumMode::Bit8);
    assert_eq!(frame.as_bytes()[7], 0x00);
    assert_eq!(frame.as_bytes()[8], 0xEB);
    assert_eq!(frame.len(), 64);
}

#[test]
fn every_colour_round_trips_through_the_body() {
    for rgb in [
        Rgb::BLACK,
        Rgb::WHITE,
        Rgb::new(1, 2, 3),
        Rgb::new(255, 0, 127),
        Rgb::new(7, 200, 9),
    ] {
        let legacy = Frame::from_color(rgb);
        let prefixed = Frame::from_color_for(rgb, TransportKind::Kind2);
        assert_eq!(legacy.rgb(), rgb);
        assert_eq!(prefixed.rgb(), rgb);

        let cs = legacy.checksum();
        let sum = legacy.as_bytes()[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(cs, !sum);
        // O prefixo não recalcula nada: o checksum só desliza.
        assert_eq!(prefixed.checksum(), cs);
    }
}
