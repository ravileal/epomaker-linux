//! Importação de imagem de tela: BMP, PNG e GIF decodificados de verdade, com
//! os limites do painel nos quatro pontos (0, 1, máximo, máximo+1).
//!
//! Os três arquivos de `tests/data` foram gerados com o Pillow a partir do
//! mesmo desenho: 160 × 80, metade esquerda vermelha e direita verde (BMP/PNG),
//! e um GIF de dois quadros com 20 cs cada.

use epomaker_backup::screen_image::{Panel, MEASURED_PANELS};
use epomaker_backup::screen_import::{
    decode_frames, load_for_panel, ScreenDecodeError, ScreenFormat, MAX_NAME_CHARS,
};
use epomaker_backup::ImageLimitError;

const BMP: &[u8] = include_bytes!("data/panel-160x80.bmp");
const PNG: &[u8] = include_bytes!("data/panel-160x80.png");
const JPG: &[u8] = include_bytes!("data/panel-160x80.jpg");
const GIF: &[u8] = include_bytes!("data/two-frames-160x80.gif");
const GIF_INTERLACED: &[u8] = include_bytes!("data/interlaced-160x80.gif");
const GIF_TRANSPARENT: &[u8] = include_bytes!("data/transparent-160x80.gif");

fn small_panel() -> Panel {
    MEASURED_PANELS[4] // 160 × 80, 16 MiB declarados
}

#[test]
fn bmp_decodes_to_the_real_pixels() {
    let (format, width, height, frames) = decode_frames(BMP, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Bmp);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 1);
    let rgba = &frames[0].rgba;
    assert_eq!(rgba.len(), 160 * 80 * 4);
    // Canto superior esquerdo é branco no desenho; x=79 é vermelho; x=80 verde.
    assert_eq!(&rgba[0..4], &[255, 255, 255, 255]);
    let red = (79 * 4) as usize;
    assert_eq!(&rgba[red..red + 4], &[255, 0, 0, 255]);
    let green = (80 * 4) as usize;
    assert_eq!(&rgba[green..green + 4], &[0, 255, 0, 255]);
}

#[test]
fn png_decodes_through_the_same_entry_point() {
    let (format, width, height, frames) = decode_frames(PNG, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Png);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 1);
    assert_eq!(&frames[0].rgba[0..4], &[255, 255, 255, 255]);
}

#[test]
fn gif_yields_every_frame_with_its_delay() {
    let (format, width, height, frames) = decode_frames(GIF, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Gif);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 2, "animação de dois quadros");
    assert_eq!(frames[0].delay_cs, 20, "200 ms no gerador");
    assert_eq!(frames[1].delay_cs, 20);
    for frame in &frames {
        assert_eq!(frame.rgba.len(), 160 * 80 * 4);
    }
    // Quadro 1: azul na metade esquerda, preto na direita.
    let left = 10 * 4;
    assert_eq!(&frames[0].rgba[left..left + 4], &[0, 0, 255, 255]);
    let right = (100 * 4) as usize;
    assert_eq!(&frames[0].rgba[right..right + 4], &[0, 0, 0, 255]);
    // Quadro 2: azul na direita (o descarte do quadro 1 limpou a esquerda).
    assert_eq!(&frames[1].rgba[right..right + 4], &[0, 0, 255, 255]);
    assert_eq!(&frames[1].rgba[left..left + 4], &[0, 0, 0, 255]);
}

#[test]
fn a_full_art_for_the_panel_checks_name_layer_and_frames() {
    let art = load_for_panel("anim", 3, GIF, small_panel()).unwrap();
    assert_eq!(art.name, "anim");
    assert_eq!(art.layer, 3);
    assert_eq!((art.width, art.height), (160, 80));
    assert_eq!(art.format, ScreenFormat::Gif);
    assert_eq!(art.frames.len(), 2);
}

#[test]
fn a_name_over_twenty_chars_is_refused() {
    let long = "a".repeat(MAX_NAME_CHARS + 1);
    assert_eq!(
        load_for_panel(&long, 1, BMP, small_panel()).unwrap_err(),
        ScreenDecodeError::Name { chars: 21, max: 20 }
    );
    // Vinte exatos passam.
    load_for_panel(&"a".repeat(MAX_NAME_CHARS), 1, BMP, small_panel()).unwrap();
}

#[test]
fn the_layer_index_is_one_based_and_capped_at_five() {
    assert_eq!(
        load_for_panel("x", 0, BMP, small_panel()).unwrap_err(),
        ScreenDecodeError::Layer(0)
    );
    assert_eq!(
        load_for_panel("x", 6, BMP, small_panel()).unwrap_err(),
        ScreenDecodeError::Layer(6)
    );
    load_for_panel("x", 5, BMP, small_panel()).unwrap();
}

#[test]
fn an_image_that_is_not_the_panel_geometry_is_refused() {
    let wide = MEASURED_PANELS[0]; // 428 × 142
    match load_for_panel("x", 1, BMP, wide).unwrap_err() {
        ScreenDecodeError::PanelMismatch {
            image_width,
            image_height,
            panel_width,
            panel_height,
        } => {
            assert_eq!((image_width, image_height), (160, 80));
            assert_eq!((panel_width, panel_height), (428, 142));
        }
        other => panic!("erro errado: {other}"),
    }
}

#[test]
fn file_bytes_zero_one_max_and_max_plus_one() {
    let max = small_panel().max_file_bytes();
    assert_eq!(max, 16 * 1024 * 1024 - 4096);

    assert_eq!(
        decode_frames(&[], max).unwrap_err(),
        ScreenDecodeError::Empty
    );
    // 1 byte com assinatura de BMP: passa o teto de tamanho e falha no
    // decodificador — o erro é de imagem, não de limite.
    assert!(matches!(
        decode_frames(b"B", max).unwrap_err(),
        ScreenDecodeError::UnknownFormat { .. }
    ));
    // Máximo exato de bytes: o teto aceita (o conteúdo é que não decodifica).
    let at_max = vec![0u8; max as usize];
    assert!(matches!(
        decode_frames(&at_max, max).unwrap_err(),
        ScreenDecodeError::UnknownFormat { .. }
    ));
    // máximo+1: recusado pelo tamanho, antes de decodificar.
    let over = vec![0u8; max as usize + 1];
    assert_eq!(
        decode_frames(&over, max).unwrap_err(),
        ScreenDecodeError::Limit(ImageLimitError::Bytes {
            bytes: max + 1,
            max_bytes: max
        })
    );
}

#[test]
fn an_unknown_signature_is_named_with_its_bytes() {
    match decode_frames(b"<svg xmlns=", 4096).unwrap_err() {
        ScreenDecodeError::UnknownFormat { head } => assert!(head.starts_with("3C 73 76 67")),
        other => panic!("erro errado: {other}"),
    }
}

#[test]
fn a_truncated_gif_and_a_truncated_bmp_are_typed_errors() {
    assert!(matches!(
        decode_frames(&GIF[..20], 4096).unwrap_err(),
        ScreenDecodeError::BadGif(_)
    ));
    // BMP cortado no cabeçalho: o decoder de raster recusa, sem pânico.
    assert!(matches!(
        decode_frames(&BMP[..20], 4096).unwrap_err(),
        ScreenDecodeError::BadImage { .. }
    ));
}

#[test]
fn jpeg_is_one_frame_of_the_right_geometry() {
    let (format, width, height, frames) = decode_frames(JPG, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Jpeg);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].rgba.len(), 160 * 80 * 4);
    // JPEG é com perda: basta o canal vermelho dominar a metade esquerda.
    assert!(frames[0].rgba[40 * 4] > frames[0].rgba[40 * 4 + 1]);
}

#[test]
fn an_interlaced_gif_is_deinterlaced_into_scanline_order() {
    // O gerador pintou a imagem com um degradê; o entrelace só muda a ordem
    // **no arquivo**. Se o decoder não desentrelaçasse, as linhas sairiam
    // embaralhadas e a primeira linha não seria a mais escura.
    let (format, width, height, frames) = decode_frames(GIF_INTERLACED, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Gif);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 1);
    let rgba = &frames[0].rgba;
    let column_blue = |row: usize| rgba[row * 160 * 4 + 2];
    // O degradê desce do preto ao branco: em ordem de varredura a coluna azul
    // nunca cai. Se o entrelace não fosse desfeito, a linha 1 traria o valor
    // de uma linha do fim e a série despencaria.
    let mut previous = 0u8;
    for row in 0..80 {
        let value = column_blue(row);
        assert!(
            i16::from(value) + 12 >= i16::from(previous),
            "linha {row} ({value}) caiu em relação à anterior ({previous})"
        );
        previous = value;
    }
    assert!(column_blue(0) < 40, "topo quase preto: {}", column_blue(0));
    assert!(
        column_blue(79) > 200,
        "base quase branca: {}",
        column_blue(79)
    );
}

#[test]
fn a_transparent_gif_keeps_alpha_zero_on_the_transparent_index() {
    let (format, width, height, frames) = decode_frames(GIF_TRANSPARENT, u64::MAX).unwrap();
    assert_eq!(format, ScreenFormat::Gif);
    assert_eq!((width, height), (160, 80));
    assert_eq!(frames.len(), 1);
    let rgba = &frames[0].rgba;
    // Canto (0,0) é o índice transparente: alfa 0.
    assert_eq!(rgba[3], 0, "fundo declarado transparente");
    // Centro (80,40) é o quadrado opaco magenta.
    let center = (40 * 160 + 80) * 4;
    assert_eq!(&rgba[center..center + 4], &[255, 0, 255, 255]);
}
