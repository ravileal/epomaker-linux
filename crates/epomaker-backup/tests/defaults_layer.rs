//! Defaults de fábrica e a contagem da camada formatos.
//!
//! Cada um dos dez conjuntos do fornecedor tem de carregar **todos** os campos
//! que o inventário lista para ele (`DEFAULT_FIELDS`), e a camada tem de fechar
//! em 22 itens com 14 implementados (10 defaults + 3 limites + importação
//! local) e 8 fora (os canais de nuvem).

use epomaker_backup::{defaults, layer, FactoryDefaults, DEFAULT_FIELDS, SET_IDS};

#[test]
fn all_ten_vendor_sets_are_present_and_numbered() {
    let sets = FactoryDefaults::vendor().sets();
    assert_eq!(sets.len(), 10);
    assert_eq!(SET_IDS.len(), 10);
    for (id, _) in &sets {
        assert!(matches!(
            *id,
            "D01" | "D02" | "D03" | "D04" | "D05" | "D06" | "D07" | "D08" | "D09" | "D10"
        ));
    }
}

#[test]
fn every_listed_field_is_carried_by_its_set() {
    let sets = FactoryDefaults::vendor().sets();
    for (id, fields) in DEFAULT_FIELDS {
        let (_, value) = sets
            .iter()
            .find(|(set_id, _)| *set_id == id)
            .unwrap_or_else(|| panic!("{id} sem conjunto"));
        for field in fields {
            assert!(
                defaults::field_present(value, field),
                "{id}: o conjunto não carrega `{field}`"
            );
        }
    }
}

#[test]
fn the_vendor_values_are_the_measured_ones() {
    let defaults = FactoryDefaults::vendor();

    // D01: 1.288 registros = 1.061 teclados + 194 mouses + 33 dongles.
    assert_eq!(defaults.catalogue.records, 1288);
    assert_eq!(
        defaults.catalogue.keyboard + defaults.catalogue.mouse + defaults.catalogue.dongle,
        1288
    );
    assert_eq!(defaults.catalogue.arrays, 12);

    // D02: 5 níveis, 50..24.000 passo 50, lista [800, 1600, 2400, 5000, 12000].
    assert_eq!(
        defaults.mouse_dpi.default_dpi,
        vec![800, 1600, 2400, 5000, 12_000]
    );
    assert_eq!(
        (defaults.mouse_dpi.min, defaults.mouse_dpi.max),
        (50, 24_000)
    );

    // D03/D04: branco, efeito inicial desligado.
    assert_eq!(defaults.keyboard_light.color, 0x00FF_FFFF);
    assert_eq!(defaults.keyboard_light.initial_effect, "LightOff");
    assert_eq!(defaults.side_light.color, defaults.keyboard_light.color);

    // D05: curso 0,1..3,3 passo 0,005, deadzone 0..1 default 0,3.
    assert_eq!(defaults.magnetic.travel.max, 3.3);
    assert_eq!(defaults.magnetic.travel.step, 0.005);
    assert_eq!(defaults.magnetic.deadzone.default, Some(0.3));

    // D06: 0..64800 s (18 h) e deep de 30 min no 2.4G/Bluetooth.
    assert_eq!(defaults.sleep.sleep24.sleep.max, 64_800);
    assert_eq!(defaults.sleep.sleep_bt.deep.default, Some(1800));

    // D07: 160 × 80, RGB565, 5 camadas.
    assert_eq!(
        (
            defaults.screen.width,
            defaults.screen.height,
            defaults.screen.rgb_bits
        ),
        (160, 80, 16)
    );
    assert_eq!(defaults.screen.max_layers, 5);

    // D08: macro {delay:1, loopTime:1}, 65535 no teto de repetição.
    assert_eq!(
        (
            defaults.macro_defaults.delay,
            defaults.macro_defaults.loop_time
        ),
        (1, 1)
    );
    assert_eq!(defaults.macro_defaults.loop_max, 65_535);

    // D09: reportRate 125 (8.000 nas peças 8K), debounce 1, system win.
    assert_eq!(defaults.settings.report_rate, 125);
    assert_eq!(defaults.settings.report_rate_8k, 8000);
    assert_eq!(defaults.settings.system, "win");

    // D10: marca, idiomas e tabela de versão de fallback.
    assert_eq!(defaults.brand.company, "EPOMAKER");
    assert_eq!(defaults.brand.languages.len(), 4);
    assert_eq!(defaults.brand.app_version, "3.2.31");
    assert!(defaults.brand.append_v4_to_driver_name);
}

#[test]
fn the_format_layer_declares_twenty_two_items() {
    assert_eq!(layer::LAYER_ITEMS.len(), 22);
    assert_eq!(layer::implemented(), 14);
    assert_eq!(layer::out_of_scope().len(), 8);

    // Os oito canais de nuvem do fornecedor são os que ficam de fora; a
    // importação local de imagem (IE7) passou a ser nossa.
    let out: Vec<&str> = layer::out_of_scope()
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    for id in ["IE1", "IE2", "IE3", "IE4", "IE5", "IE6", "IE8", "IE9"] {
        assert!(out.contains(&id), "{id} deveria estar fora de escopo");
    }
    let implemented: Vec<&str> = layer::implemented_items()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert!(implemented.contains(&"IE7"));

    let cloud = layer::out_of_scope()
        .into_iter()
        .filter(|(_, _, reason)| *reason == layer::Reason::Cloud)
        .count();
    assert_eq!(cloud, 8);
    let dfu = layer::out_of_scope()
        .into_iter()
        .filter(|(_, _, reason)| *reason == layer::Reason::Dfu)
        .count();
    assert_eq!(dfu, 0, "nenhum item de formato exige DFU nesta onda");
}
