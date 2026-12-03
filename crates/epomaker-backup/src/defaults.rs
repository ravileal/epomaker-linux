//! Os dez conjuntos de defaults de fábrica do fornecedor, transcritos.
//!
//! Fonte: `re/analysis/inventory/formats.json` §5 (D01–D10) e o bundle 3.2.31
//! por trás de cada item. Cada conjunto guarda **também** a lista de campos que
//! o fornecedor declara (`DEFAULT_FIELDS`), e o teste de módulo percorre essa
//! lista contra o JSON do conjunto: um campo que suma do struct reprova o
//! teste em vez de passar despercebido.
//!
//! Por que aqui e não no `epomaker-registry`: o registro guarda os 34 campos
//! por modelo (`data/model-config.json`), e editar outro crate nesta onda
//! quebraria o dono dele. Estes dez conjuntos são dados **do formato** —
//! valores iniciais de perfil, luz, macro e tela — e ficam neste crate, ao lado
//! do container que os carrega. A resposta da onda declara isso.
//!
//! Convenções:
//!
//! * Campo que o fornecedor **não** declara é `Option::None`, nunca zero
//!   inventado (a lição do sentinela magnético).
//! * Unidades são as do fornecedor, no nome: `_mm` para curso, segundos nos
//!   timers, `_cs` no atraso de quadro, MiB no `memory_mib`.

use serde::{Deserialize, Serialize};

/// Identificadores dos dez conjuntos, na ordem do inventário.
pub const SET_IDS: [&str; 10] = ["D01", "D02", "D03", "D04", "D05", "D06", "D07", "D08", "D09", "D10"];

/// Faixa com passo e default opcional, como `travelSetting` a declara.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default: Option<f64>,
}

/// Faixa de um timer em segundos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seconds {
    pub min: u32,
    pub max: u32,
    pub default: Option<u32>,
}

/// D01 — catálogo embutido: 1.288 registros em 12 arrays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueDefaults {
    pub arrays: u16,
    pub records: u16,
    pub keyboard: u16,
    pub mouse: u16,
    pub dongle: u16,
    /// A forma de cada registro, com um exemplo real (HE108).
    pub record: CatalogueRecord,
}

/// Os campos que todo registro do catálogo carrega.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueRecord {
    pub id: u16,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub display_name: String,
    pub company: String,
    #[serde(rename = "type")]
    pub device_type: String,
    pub layers: u8,
    pub fn_sys_layer: FnSysLayer,
    pub magnetism: bool,
}

/// Camada Fn por sistema, declarada em cada registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FnSysLayer {
    pub win: u8,
    pub mac: u8,
}

/// D02 — DPI do mouse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MouseDpiDefaults {
    pub count: u8,
    pub min: u32,
    pub max: u32,
    pub delt: u32,
    pub default_dpi: Vec<u32>,
    pub default_current_index: u8,
    pub dpi_double_start: u32,
}

/// D03 — luz do teclado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightDefaults {
    pub color: u32,
    pub speed: Option<u8>,
    pub brightness: Option<u8>,
    pub speed_rule: String,
    pub brightness_rule: String,
    pub color_mode: Vec<String>,
    pub initial_effect: String,
}

/// D04 — luz lateral (灯带): mesmas regras, chaves próprias.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SideLightDefaults {
    pub color: u32,
    pub speed: Option<u8>,
    pub brightness: Option<u8>,
    pub side_speed: Option<u8>,
    pub side_bright: Option<u8>,
}

/// D05 — curso e rapid trigger do eixo magnético.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MagneticDefaults {
    pub travel: Span,
    pub fire_press: Span,
    pub fire_lift: Span,
    pub deadzone: Span,
    pub global_max_mm: f64,
}

/// D06 — timers de sono.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepDefaults {
    pub sleep24: SleepWindow,
    pub sleep_bt: SleepWindow,
}

/// Janela de sono de um rádio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepWindow {
    pub sleep: Seconds,
    pub deep: Seconds,
}

/// D07 — geometria de tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenDefaults {
    pub width: u32,
    pub height: u32,
    pub rgb_bits: u8,
    pub memory_mib: u32,
    pub max_layers: u8,
    pub modes: Vec<String>,
}

/// D08 — macro criada do editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDefaults {
    pub delay: u16,
    pub loop_time: u16,
    pub loop_max: u16,
    #[serde(rename = "type")]
    pub kind: String,
    pub name_prefix: String,
    pub id_kind: String,
    pub events: u16,
}

/// D09 — outras configurações e estado inicial do mouse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsDefaults {
    pub report_rate: u16,
    pub report_rate_8k: u16,
    pub debounce: u8,
    pub count_down: u16,
    pub x_sensitivity: u8,
    pub y_sensitivity: u8,
    pub angle: u8,
    pub silent_height_index: u8,
    pub leds_on: bool,
    pub system: String,
    pub sleep_time: Vec<u32>,
}

/// D10 — marca e build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrandDefaults {
    pub company: String,
    pub display_name: String,
    pub languages: Vec<String>,
    pub current_language: String,
    pub append_v4_to_driver_name: bool,
    pub app_version: String,
    pub iot_version: String,
    pub iot_manager_version: String,
}

/// Os dez conjuntos, na ordem D01…D10.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactoryDefaults {
    pub catalogue: CatalogueDefaults,
    pub mouse_dpi: MouseDpiDefaults,
    pub keyboard_light: LightDefaults,
    pub side_light: SideLightDefaults,
    pub magnetic: MagneticDefaults,
    pub sleep: SleepDefaults,
    pub screen: ScreenDefaults,
    pub macro_defaults: MacroDefaults,
    pub settings: SettingsDefaults,
    pub brand: BrandDefaults,
}

impl FactoryDefaults {
    /// Os valores medidos no fornecedor, sem nenhum campo inventado.
    pub fn vendor() -> Self {
        Self {
            catalogue: CatalogueDefaults {
                arrays: 12,
                records: 1288,
                keyboard: 1061,
                mouse: 194,
                dongle: 33,
                record: CatalogueRecord {
                    id: 4257,
                    vid: 14763,
                    pid: 36886,
                    name: "ry5088_hf_he108_3m_8k_8k".to_string(),
                    display_name: "HE108".to_string(),
                    company: "EPOMAKER".to_string(),
                    device_type: "keyboard".to_string(),
                    layers: 3,
                    fn_sys_layer: FnSysLayer { win: 1, mac: 1 },
                    magnetism: true,
                },
            },
            mouse_dpi: MouseDpiDefaults {
                count: 5,
                min: 50,
                max: 24_000,
                delt: 50,
                default_dpi: vec![800, 1600, 2400, 5000, 12_000],
                default_current_index: 0,
                dpi_double_start: 0,
            },
            keyboard_light: LightDefaults {
                color: 0x00FF_FFFF,
                speed: Some(2),
                brightness: Some(4),
                speed_rule: "floor(max/2)".to_string(),
                brightness_rule: "max".to_string(),
                color_mode: vec!["单色".to_string(), "炫彩".to_string()],
                initial_effect: "LightOff".to_string(),
            },
            side_light: SideLightDefaults {
                color: 0x00FF_FFFF,
                speed: None,
                brightness: None,
                side_speed: Some(4),
                side_bright: Some(4),
            },
            magnetic: MagneticDefaults {
                travel: Span { min: 0.1, max: 3.3, step: 0.005, default: Some(2.0) },
                fire_press: Span { min: 0.01, max: 2.0, step: 0.01, default: Some(0.2) },
                fire_lift: Span { min: 0.01, max: 2.0, step: 0.01, default: Some(0.2) },
                deadzone: Span { min: 0.0, max: 1.0, step: 0.01, default: Some(0.3) },
                global_max_mm: 3.3,
            },
            sleep: SleepDefaults {
                sleep24: SleepWindow {
                    sleep: Seconds { min: 0, max: 64_800, default: None },
                    deep: Seconds { min: 10, max: 64_800, default: None },
                },
                sleep_bt: SleepWindow {
                    sleep: Seconds { min: 3600, max: 64_800, default: None },
                    deep: Seconds { min: 1800, max: 64_800, default: Some(1800) },
                },
            },
            screen: ScreenDefaults {
                width: 160,
                height: 80,
                rgb_bits: 16,
                memory_mib: 7,
                max_layers: 5,
                modes: vec!["16".to_string(), "24".to_string()],
            },
            macro_defaults: MacroDefaults {
                delay: 1,
                loop_time: 1,
                loop_max: 65_535,
                kind: "循环次数".to_string(),
                name_prefix: "新的宏".to_string(),
                id_kind: "randomUUID".to_string(),
                events: 0,
            },
            settings: SettingsDefaults {
                report_rate: 125,
                report_rate_8k: 8000,
                debounce: 1,
                count_down: 10,
                x_sensitivity: 1,
                y_sensitivity: 1,
                angle: 0,
                silent_height_index: 0,
                leds_on: false,
                system: "win".to_string(),
                sleep_time: vec![0, 0, 0],
            },
            brand: BrandDefaults {
                company: "EPOMAKER".to_string(),
                display_name: "EPOMAKER".to_string(),
                languages: vec![
                    "英语".to_string(),
                    "中文简体".to_string(),
                    "德语".to_string(),
                    "西班牙语".to_string(),
                ],
                current_language: "英语".to_string(),
                append_v4_to_driver_name: true,
                app_version: "3.2.31".to_string(),
                iot_version: "222".to_string(),
                iot_manager_version: "0.1.8".to_string(),
            },
        }
    }
}

/// Campos que o fornecedor lista para cada conjunto (caminhos com ponto).
pub const DEFAULT_FIELDS: [(&str, &[&str]); 10] = [
    (
        "D01",
        &[
            "arrays",
            "records",
            "keyboard",
            "mouse",
            "dongle",
            "record.id",
            "record.vid",
            "record.pid",
            "record.name",
            "record.display_name",
            "record.company",
            "record.type",
            "record.layers",
            "record.fn_sys_layer.win",
            "record.fn_sys_layer.mac",
            "record.magnetism",
        ],
    ),
    (
        "D02",
        &[
            "count",
            "min",
            "max",
            "delt",
            "default_dpi",
            "default_current_index",
            "dpi_double_start",
        ],
    ),
    (
        "D03",
        &[
            "color",
            "speed",
            "brightness",
            "speed_rule",
            "brightness_rule",
            "color_mode",
            "initial_effect",
        ],
    ),
    (
        "D04",
        &["color", "speed", "brightness", "side_speed", "side_bright"],
    ),
    (
        "D05",
        &[
            "travel.min",
            "travel.max",
            "travel.step",
            "travel.default",
            "fire_press.min",
            "fire_press.max",
            "fire_press.step",
            "fire_lift.min",
            "fire_lift.max",
            "fire_lift.step",
            "deadzone.min",
            "deadzone.max",
            "deadzone.step",
            "deadzone.default",
            "global_max_mm",
        ],
    ),
    (
        "D06",
        &[
            "sleep24.sleep.min",
            "sleep24.sleep.max",
            "sleep24.deep.min",
            "sleep24.deep.max",
            "sleep_bt.sleep.min",
            "sleep_bt.sleep.max",
            "sleep_bt.deep.min",
            "sleep_bt.deep.max",
            "sleep_bt.deep.default",
        ],
    ),
    (
        "D07",
        &["width", "height", "rgb_bits", "memory_mib", "max_layers", "modes"],
    ),
    (
        "D08",
        &[
            "delay",
            "loop_time",
            "loop_max",
            "type",
            "name_prefix",
            "id_kind",
            "events",
        ],
    ),
    (
        "D09",
        &[
            "report_rate",
            "report_rate_8k",
            "debounce",
            "count_down",
            "x_sensitivity",
            "y_sensitivity",
            "angle",
            "silent_height_index",
            "leds_on",
            "system",
            "sleep_time",
        ],
    ),
    (
        "D10",
        &[
            "company",
            "display_name",
            "languages",
            "current_language",
            "append_v4_to_driver_name",
            "app_version",
            "iot_version",
            "iot_manager_version",
        ],
    ),
];

impl FactoryDefaults {
    /// Um conjunto e o seu JSON, na ordem de [`SET_IDS`].
    pub fn sets(&self) -> Vec<(&'static str, serde_json::Value)> {
        [
            serde_json::to_value(&self.catalogue),
            serde_json::to_value(&self.mouse_dpi),
            serde_json::to_value(&self.keyboard_light),
            serde_json::to_value(&self.side_light),
            serde_json::to_value(&self.magnetic),
            serde_json::to_value(&self.sleep),
            serde_json::to_value(&self.screen),
            serde_json::to_value(&self.macro_defaults),
            serde_json::to_value(&self.settings),
            serde_json::to_value(&self.brand),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, value)| (SET_IDS[index], value.expect("defaults serializam")))
        .collect()
    }
}

/// Resolve `a.b.c` em um JSON. Chave presente com `null` conta como presente:
/// `null` é a forma explícita de "o fornecedor não declara este campo".
pub fn field_present(value: &serde_json::Value, path: &str) -> bool {
    let mut current = value;
    for part in path.split('.') {
        match current.get(part) {
            Some(next) => current = next,
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vendor_set_carries_every_listed_field() {
        let defaults = FactoryDefaults::vendor();
        let sets = defaults.sets();
        assert_eq!(sets.len(), SET_IDS.len());

        for ((id, value), (listed_id, fields)) in sets.iter().zip(DEFAULT_FIELDS) {
            assert_eq!(*id, listed_id, "ordem dos conjuntos");
            for field in fields {
                assert!(
                    field_present(value, field),
                    "{id}: campo `{field}` ausente no conjunto"
                );
            }
        }
    }

    #[test]
    fn the_catalogue_counts_add_up() {
        let catalogue = FactoryDefaults::vendor().catalogue;
        assert_eq!(
            catalogue.keyboard + catalogue.mouse + catalogue.dongle,
            catalogue.records,
            "1.061 teclados + 194 mouses + 33 dongles = 1.288 registros"
        );
        assert_eq!(catalogue.arrays, 12);
    }

    #[test]
    fn absent_is_none_and_never_a_made_up_zero() {
        let defaults = FactoryDefaults::vendor();
        assert_eq!(defaults.side_light.speed, None, "灯带 não declara velocidade própria");
        assert_eq!(defaults.sleep.sleep24.deep.default, None);
        assert_eq!(defaults.sleep.sleep_bt.deep.default, Some(1800));
    }

    #[test]
    fn the_defaults_round_trip_through_json() {
        let defaults = FactoryDefaults::vendor();
        let text = serde_json::to_string(&defaults).unwrap();
        let back: FactoryDefaults = serde_json::from_str(&text).unwrap();
        assert_eq!(back, defaults);
    }
}
