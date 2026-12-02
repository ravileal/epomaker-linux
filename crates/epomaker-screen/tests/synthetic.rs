//! Reduções sobre imagens sintéticas: cor conhecida → cor esperada, alpha
//! parcial premultiplicando, preto e branco nos extremos, mosaico 21×6.

use epomaker_screen::{Frame, Mosaic, PixelFormat, Rgb, ScreenFrame};

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> ScreenFrame {
    ScreenFrame::from_rgba(w, h, rgba.iter().copied().cycle().take((w * h * 4) as usize).collect())
        .unwrap()
}

#[test]
fn known_solid_colour_survives_the_round_trip() {
    let frame = solid(64, 48, [12, 34, 56, 255]);
    assert_eq!(frame.average_color(), Rgb::new(12, 34, 56));
    assert_eq!(Frame::from_color(frame.average_color()).rgb(), Rgb::new(12, 34, 56));
}

#[test]
fn average_of_two_halves_is_the_midpoint() {
    // 4x2: metade esquerda (255,0,0), direita (0,0,255) -> (128,0,128)
    let w = 4u32;
    let h = 2u32;
    let mut data = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            if x < w / 2 {
                data.extend_from_slice(&[255, 0, 0, 255]);
            } else {
                data.extend_from_slice(&[0, 0, 255, 255]);
            }
        }
    }
    let screen = ScreenFrame::from_rgba(w, h, data).unwrap();
    assert_eq!(screen.average_color(), Rgb::new(128, 0, 128));
}

#[test]
fn partial_alpha_is_weighted_and_then_premultiplied() {
    // Pixel opaco azul + pixel translúcido vermelho (alpha 128).
    let mut data = Vec::new();
    data.extend_from_slice(&[0, 0, 255, 255]);
    data.extend_from_slice(&[255, 0, 0, 128]);
    let screen = ScreenFrame::from_rgba(2, 1, data).unwrap();

    // Peso por alpha: (255*128, 0, 255*255) / (255+128) -> (85, 0, 170)
    assert_eq!(screen.average_color(), Rgb::new(85, 0, 170));

    // E o alpha parcial premultiplica de novo, como o firmware faz por pixel.
    let final_colour = screen.average_color().premultiplied(128);
    assert_eq!(final_colour, Rgb::new(42, 0, 85));
}

#[test]
fn black_and_white_are_the_extremes() {
    assert_eq!(solid(3, 3, [0, 0, 0, 255]).average_color(), Rgb::BLACK);
    assert_eq!(solid(3, 3, [255, 255, 255, 255]).average_color(), Rgb::WHITE);

    assert_eq!(&Frame::from_color(Rgb::BLACK).as_bytes()[2..5], &[0, 0, 0]);
    assert_eq!(&Frame::from_color(Rgb::WHITE).as_bytes()[2..5], &[255, 255, 255]);
}

#[test]
fn bgrx_source_is_converted_to_rgb() {
    let screen = ScreenFrame::new(2, 2, 8, PixelFormat::Bgrx, [0x10, 0x20, 0x30, 0].repeat(4)).unwrap();
    assert_eq!(screen.average_color(), Rgb::new(0x30, 0x20, 0x10));
}

#[test]
fn mosaic_is_21_by_6_and_marked_unused() {
    let screen = solid(210, 60, [9, 9, 9, 255]);
    let mosaic = screen.mosaic_21x6();
    assert_eq!(Mosaic::COLS, 21);
    assert_eq!(Mosaic::ROWS, 6);
    const { assert!(!Mosaic::USED_BY_CURRENT_FRAME) };
    for col in 0..Mosaic::COLS {
        for row in 0..Mosaic::ROWS {
            assert_eq!(mosaic.cell(col, row), Rgb::new(9, 9, 9));
        }
    }
    assert_eq!(mosaic.average(), Rgb::new(9, 9, 9));
}

#[test]
fn padded_stride_does_not_leak_into_the_average() {
    // 2x2 úteis, stride 12 com 4 bytes de lixo por linha.
    let mut data = Vec::new();
    for _ in 0..2 {
        data.extend_from_slice(&[40, 50, 60, 255, 40, 50, 60, 255, 255, 255, 255, 255]);
    }
    let screen = ScreenFrame::new(2, 2, 12, PixelFormat::Rgba, data).unwrap();
    assert_eq!(screen.average_color(), Rgb::new(40, 50, 60));
}
