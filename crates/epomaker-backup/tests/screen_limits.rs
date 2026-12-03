//! Limites de imagem de tela nos quatro pontos que importam: 0, 1, máximo e
//! máximo+1.
//!
//! Os números não são escolhidos aqui: saem de `screen_image::MEASURED_PANELS`,
//! transcritos das fórmulas do bundle (`index.e985458e.js:489:21248`).

use epomaker_backup::screen_image::{
    check_file_bytes, check_frame_delay, check_frames, check_geometry, check_layers,
    ImageLimitError, Panel, MAX_FRAME_DELAY_CS, MAX_FRAMES, MAX_LAYERS, MAX_PIXELS, MAX_SIDE,
    MEASURED_PANELS,
};

fn largest_panel() -> Panel {
    MEASURED_PANELS[0]
}

#[test]
fn the_measured_panels_agree_with_the_global_ceilings() {
    for panel in MEASURED_PANELS {
        panel.check().unwrap_or_else(|error| panic!("{}: {error}", panel.name));
        assert!(panel.width <= MAX_SIDE && panel.height <= MAX_SIDE);
        assert!(panel.pixels() <= MAX_PIXELS);
        assert!(panel.max_frames() >= 1 && panel.max_frames() <= MAX_FRAMES);
        assert_eq!(panel.frame_bytes() % 4096, 0, "{}: bloco de 4 KiB", panel.name);
    }
}

#[test]
fn pixels_zero_one_max_and_max_plus_one() {
    // 0 px não é imagem.
    assert_eq!(
        check_geometry(0, 1).unwrap_err(),
        ImageLimitError::Empty { axis: "largura" }
    );
    assert_eq!(
        check_geometry(1, 0).unwrap_err(),
        ImageLimitError::Empty { axis: "altura" }
    );

    // 1 px é a menor imagem válida.
    assert_eq!(check_geometry(1, 1).unwrap(), 1);

    // O máximo medido (320 × 240) passa.
    assert_eq!(check_geometry(320, 240).unwrap(), MAX_PIXELS);

    // máximo+1 em área: um pixel a mais na altura (320 × 241 = 77.120) estoura
    // o teto; 76.801 não é fatorável dentro de lados ≤ 428, então este é o
    // menor retângulo acima do máximo medido.
    assert!(matches!(
        check_geometry(320, 241).unwrap_err(),
        ImageLimitError::Pixels { pixels, max_pixels, .. }
            if pixels == 77_120 && max_pixels == MAX_PIXELS
    ));

    // máximo+1 em lado: 429 não existe em nenhum painel do catálogo.
    assert_eq!(
        check_geometry(MAX_SIDE + 1, 1).unwrap_err(),
        ImageLimitError::Side { width: 429, height: 1, max_side: MAX_SIDE }
    );

    // O painel mais largo (428 × 142) ainda passa: 428 é lado, não área.
    assert_eq!(check_geometry(428, 142).unwrap(), 60_776);
}

#[test]
fn file_bytes_zero_one_max_and_max_plus_one() {
    let max = largest_panel().max_file_bytes();
    assert_eq!(max, 12 * 1024 * 1024 - 4096, "12 MiB menos a reserva do firmware");

    assert_eq!(
        check_file_bytes(0, max).unwrap_err(),
        ImageLimitError::Empty { axis: "arquivo" }
    );
    check_file_bytes(1, max).unwrap();
    check_file_bytes(max, max).unwrap();
    assert_eq!(
        check_file_bytes(max + 1, max).unwrap_err(),
        ImageLimitError::Bytes { bytes: max + 1, max_bytes: max }
    );
}

#[test]
fn frames_zero_one_max_and_max_plus_one() {
    let max = largest_panel().max_frames();
    assert_eq!(max, 97, "102 quadros cabem numa tela de 12 MiB, 5 são estáticos");

    assert_eq!(
        check_frames(0, max).unwrap_err(),
        ImageLimitError::Empty { axis: "quadros" }
    );
    check_frames(1, max).unwrap();
    check_frames(max, max).unwrap();
    assert_eq!(
        check_frames(max + 1, max).unwrap_err(),
        ImageLimitError::Frames { frames: max + 1, max_frames: max }
    );

    // O teto de efeito de luz é 255, independente da memória do painel.
    check_frames(MAX_FRAMES, MAX_FRAMES).unwrap();
    assert_eq!(
        check_frames(MAX_FRAMES + 1, MAX_FRAMES).unwrap_err(),
        ImageLimitError::Frames { frames: 256, max_frames: 255 }
    );
}

#[test]
fn frame_delay_zero_one_max_and_max_plus_one() {
    assert!(matches!(
        check_frame_delay(0).unwrap_err(),
        ImageLimitError::Delay { delay: 0, min: 1, max: 255 }
    ));
    check_frame_delay(1).unwrap();
    check_frame_delay(MAX_FRAME_DELAY_CS).unwrap();
    assert!(matches!(
        check_frame_delay(MAX_FRAME_DELAY_CS + 1).unwrap_err(),
        ImageLimitError::Delay { delay: 256, .. }
    ));
}

#[test]
fn layers_zero_one_max_and_max_plus_one() {
    assert_eq!(
        check_layers(0).unwrap_err(),
        ImageLimitError::Empty { axis: "camadas" }
    );
    check_layers(1).unwrap();
    check_layers(MAX_LAYERS).unwrap();
    assert_eq!(
        check_layers(MAX_LAYERS + 1).unwrap_err(),
        ImageLimitError::Layers { layers: 6, max_layers: 5 }
    );
}

#[test]
fn a_panel_formula_matches_the_vendor_arithmetic() {
    let wide = largest_panel();
    assert_eq!(wide.frame_bytes(), 30 * 4096);
    assert_eq!(wide.available_bytes(), 12 * 1024 * 1024 - 4096);

    let small = MEASURED_PANELS[4]; // 160 × 80, 16 MiB
    assert_eq!(small.frame_bytes(), 7 * 4096);
    assert_eq!(small.max_frames(), 255, "cabe mais que o teto de efeito");

    let tiny = MEASURED_PANELS[5]; // 7 × 7 em 24 bits, 2.352 MiB declarados
    assert_eq!(tiny.frame_bytes(), 4096, "um bloco por quadro");
    assert_eq!(tiny.max_frames(), 255);
}
