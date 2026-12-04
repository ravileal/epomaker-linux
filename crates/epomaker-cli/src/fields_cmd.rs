//! `fields` — os 34 campos do registro do fornecedor, com o valor que a nossa
//! base tem para um modelo.
//!
//! A leitura é a mesma do extrator de cobertura
//! (`tools/extract-layer-device.py`), mas pela CLI: cada linha diz **de onde**
//! veio o valor (`inventory.json`, `capabilities.json`, `model-config.json`) e,
//! quando o fornecedor publica `null`, a linha diz isso — `null` não é zero.
//!
//! Nada aqui abre HID. `--set` valida a faixa e imprime o comando de escrita
//! que faria a mudança; o comando é sempre um plano (dry-run), porque a CLI já
//! tem um subcomando por campo e é ele que fala com a placa.
//!
//! ```
//! epomaker fields HE65 V2
//! epomaker fields 3417 --json
//! epomaker fields HE65 --check
//! epomaker fields HE65 --set travel=1.20 --key 12
//! ```

use std::collections::BTreeSet;
use std::process::ExitCode;

use epomaker_registry::{Device, ModelCapabilities, ModelConfig, Registry};
use royuan_codec::{is_on_step, MmRange, TRAVEL_STEP_MM};

pub const HELP: &str = "\
epomaker fields — os 34 campos do registro do fornecedor, por modelo

USAGE:
    epomaker fields [MODELO] [--json] [--check]
    epomaker fields [MODELO] --set CAMPO=VALOR [--key N]

MODELO    um pedaço do nome (`HE65`), o productNum (`3417`) ou `VID PID`.
          Sem argumento, o padrão é `HE65 V2`.
--json    uma linha JSON por campo, com valor, origem e status.
--check   valida as faixas declaradas (min<=max, passo>0, valor dentro) e as
          do envelope do fornecedor; sai 1 se alguma estiver errada.
--set     valida o valor contra a faixa do campo e imprime o plano dry-run do
          subcomando que escreve (nada é enviado). Exige --key N nos campos
          por tecla (travel, lift, dead-zone, rt-*).

Um campo que o registro do fornecedor publica como `null` aparece como
`null (ausente no fornecedor)`. É dado que o fornecedor não publica para aquele
modelo: não vira zero, e não fecha por código nosso.
";

/// Um campo na saída: valor, origem e o comando que o escreve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRow {
    pub id: &'static str,
    pub name: &'static str,
    pub value: Option<String>,
    /// Arquivo e registro de onde a linha saiu.
    pub origin: &'static str,
    /// Subcomando que escreve o campo, em forma de plano; `None` = só leitura.
    pub write: Option<String>,
}

impl FieldRow {
    pub fn present(&self) -> bool {
        self.value.is_some()
    }
}

fn text(value: &Option<String>) -> Option<String> {
    value.clone()
}

fn num<T: std::fmt::Display>(value: &Option<T>) -> Option<String> {
    value.as_ref().map(ToString::to_string)
}

fn yes_no(value: bool) -> String {
    if value {
        "sim".into()
    } else {
        "não".into()
    }
}

/// As 34 linhas, na ordem em que o extrator as declara.
pub fn rows(
    device: &Device,
    caps: Option<&ModelCapabilities>,
    config: Option<&ModelConfig>,
) -> Vec<FieldRow> {
    const INV: &str = "inventory.json";
    const CAPS: &str = "capabilities.json";
    const MC: &str = "model-config.json";

    let screen = caps.and_then(|c| c.screen.value.as_ref());
    let screen_geometry = screen
        .and_then(|s| s.width.zip(s.height))
        .map(|(w, h)| format!("{w}x{h}"));

    let rapid = caps.and_then(|c| c.rapid_trigger.value.as_ref());
    let rapid_text = rapid.map(|r| {
        let press = r
            .press_range_mm
            .map(|[a, b]| format!("{a:.2}..{b:.2} mm"))
            .unwrap_or_else(|| "faixa não declarada".into());
        let lift = r
            .lift_range_mm
            .map(|[a, b]| format!("{a:.2}..{b:.2} mm"))
            .unwrap_or_else(|| "sem faixa própria".into());
        let step = r
            .step_mm
            .map(|s| format!("passo {s:.3} mm"))
            .unwrap_or_else(|| "passo herdado".into());
        format!(
            "suportado={} press {press}, lift {lift}, {step}",
            yes_no(r.supported)
        )
    });

    let deadzone = device.deadzone.as_ref().map(|d| {
        format!(
            "min {}, max {}, passo {}, padrão {}",
            d.min.map(|v| format!("{v:.3}")).unwrap_or_else(|| "-".into()),
            d.max.map(|v| format!("{v:.3}")).unwrap_or_else(|| "-".into()),
            d.step.map(|v| format!("{v:.3}")).unwrap_or_else(|| "-".into()),
            d.default_mm
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "-".into())
        )
    });

    let dpi = device.dpi.as_ref().map(|d| {
        format!(
            "{} estágios, {}..{}, passo {}",
            d.count.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
            d.min.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
            d.max.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
            d.step.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into())
        )
    });

    let sleep = device.sleep_timers.as_ref().map(|t| {
        let one = |p: &Option<epomaker_registry::SleepProfile>| match p {
            Some(p) => {
                let r = |x: &Option<epomaker_registry::SleepRange>| match x {
                    Some(r) => format!(
                        "{}..{} s",
                        r.min.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                        r.max.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
                    ),
                    None => "-".into(),
                };
                format!("24G {} / BT {}", r(&p.sleep), r(&p.deep))
            }
            None => "-".into(),
        };
        one(&t.sleep_24) + " · " + &one_dash(&t.sleep_bt)
    });

    let screen_modes = device.screen_modes.as_ref().map(|m| {
        let layers = m.layers.clone().unwrap_or_default().join(", ");
        format!(
            "modo {}, camadas [{}]",
            m.mode.clone().unwrap_or_else(|| "-".into()),
            layers
        )
    });

    let light = device.default_light_values.as_ref().map(|l| {
        format!(
            "brilho {}, velocidade {}",
            l.light_bright.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            l.light_speed.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
        )
    });

    let fn_sys = device.fn_sys_layer.as_ref().map(|f| {
        let mut parts = Vec::new();
        if let Some(v) = f.win {
            parts.push(format!("win {v}"));
        }
        if let Some(v) = f.mac {
            parts.push(format!("mac {v}"));
        }
        if let Some(v) = f.ios {
            parts.push(format!("ios {v}"));
        }
        if parts.is_empty() {
            "-".into()
        } else {
            parts.join(", ")
        }
    });

    let sensor = caps.and_then(|c| c.sensor.value.as_ref()).map(|s| {
        format!(
            "modelo {}, DPI máx {}",
            s.model.clone().unwrap_or_else(|| "-".into()),
            s.max_dpi.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
        )
    });

    let bluetooth = caps
        .and_then(|c| c.bluetooth.value.as_ref())
        .map(|b| {
            format!(
                "banda {}, perfis {}",
                b.band.clone().unwrap_or_else(|| "-".into()),
                b.profiles.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
            )
        });

    vec![
        FieldRow {
            id: "field.device_id",
            name: "id",
            value: num(&device.product_num),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.usb_ids",
            name: "vid/pid",
            value: Some(format!("{:04x}:{:04x}", device.vendor_id, device.product_id)),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.internal_name",
            name: "name",
            value: text(&device.name),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.display_name",
            name: "displayName",
            value: text(&device.display_name),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.brand",
            name: "company",
            value: text(&device.vendor),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.device_type",
            name: "type",
            value: text(&device.device_type),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.proto_family",
            name: "proto_chunk/family_chunk",
            value: device.description.clone().or_else(|| {
                // O `Device` não carrega o `protoFamily` cru; o roteador do
                // fornecedor fica em `vendorSource.protoChunk`/`familyChunk`.
                device.vendor_source.as_ref().and_then(|v| {
                    v.proto_chunk
                        .clone()
                        .zip(v.family_chunk.clone())
                        .map(|(proto, family)| format!("{proto} / {family}"))
                })
            }),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.layout_symbol",
            name: "keyLayout",
            value: config.and_then(|c| text(&c.layout_symbol)),
            origin: MC,
            write: None,
        },
        FieldRow {
            id: "field.layers",
            name: "layer",
            value: caps.and_then(|c| num(&c.layers.value)),
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.fn_layer",
            name: "fnLayer",
            value: num(&device.fn_layer),
            origin: INV,
            write: Some("epomaker fn-read VID PID --plan".into()),
        },
        FieldRow {
            id: "field.fn_sys_layer",
            name: "fnSysLayer",
            value: fn_sys,
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.magnetic_flag",
            name: "magnetism",
            value: config.map(|c| yes_no(c.magnetic_axis)),
            origin: MC,
            write: None,
        },
        FieldRow {
            id: "field.rapid_trigger",
            name: "travel/liftTravel (RT)",
            value: rapid_text,
            origin: CAPS,
            write: Some(
                "epomaker magnetic plan VID PID --key K --travel MM --rt-press MM".into(),
            ),
        },
        FieldRow {
            id: "field.deadzone",
            name: "deadzone",
            value: deadzone,
            origin: INV,
            write: Some("epomaker magnetic plan VID PID --key K --dead-zone MM".into()),
        },
        FieldRow {
            id: "field.switch_types",
            name: "supportedSwitchTypes",
            value: caps
                .and_then(|c| c.hot_swap.value.as_ref())
                .map(|h| h.switch_types.join(", "))
                .filter(|s| !s.is_empty()),
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.hot_swap",
            name: "isSwitchReplaceable",
            value: caps.and_then(|c| c.hot_swap.value.as_ref().map(|h| yes_no(h.replaceable))),
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.knob",
            name: "knobKeyCodes",
            value: caps.and_then(|c| c.knob.value).map(yes_no),
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.knob_keys",
            name: "knobKeyCodes",
            value: device.knob_keys.as_ref().map(|k| k.join(", ")),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.screen",
            name: "screen",
            value: screen.map(|s| format!("{} {}x{}", s.kind, s.width.unwrap_or(0), s.height.unwrap_or(0))),
            origin: CAPS,
            write: Some("epomaker screen VID PID --image PATH --plan".into()),
        },
        FieldRow {
            id: "field.screen_geometry",
            name: "screen.size{w,h}",
            value: screen_geometry,
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.screen_modes",
            name: "screen.mode",
            value: screen_modes,
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.rgb_layout",
            name: "lightLayout",
            value: text(&device.rgb_layout),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.side_light",
            name: "sideLightLayout",
            value: config.map(|c| yes_no(c.sled)),
            origin: MC,
            write: None,
        },
        FieldRow {
            id: "field.default_light_values",
            name: "defaultLightValues",
            value: light,
            origin: INV,
            write: Some("epomaker lighting VID PID --set mode=N,brightness=N --plan".into()),
        },
        FieldRow {
            id: "field.polling",
            name: "reportRate",
            value: caps.and_then(|c| {
                c.polling_hz
                    .value
                    .as_ref()
                    .map(|v| v.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(", "))
            }),
            origin: CAPS,
            write: Some("epomaker mouse VID PID --set reportRate=N --plan".into()),
        },
        FieldRow {
            id: "field.sensor",
            name: "sensor",
            value: sensor,
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.dpi",
            name: "dpi",
            value: dpi,
            origin: INV,
            write: Some("epomaker mouse VID PID --set dpi=N --plan".into()),
        },
        FieldRow {
            id: "field.mouse_layout",
            name: "mouseLayout",
            value: text(&device.mouse_layout),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.bluetooth",
            name: "sleepBT/no_show_bt",
            value: bluetooth,
            origin: CAPS,
            write: None,
        },
        FieldRow {
            id: "field.sleep_timers",
            name: "sleep24/sleepBT",
            value: sleep,
            origin: INV,
            write: Some("epomaker settings VID PID --set sleeptime=N --plan".into()),
        },
        FieldRow {
            id: "field.debounce",
            name: "deBounce",
            value: num(&device.debounce),
            origin: INV,
            write: Some("epomaker settings VID PID --set debounce=N --plan".into()),
        },
        FieldRow {
            id: "field.keyboard_language",
            name: "keyboardLanguageType",
            value: text(&device.keyboard_language),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.chip_flags",
            name: "isYC3123/isRY6602",
            value: device.chip_flags.as_ref().map(|c| c.join(", ")),
            origin: INV,
            write: None,
        },
        FieldRow {
            id: "field.light_sync",
            name: "lightSync",
            value: device.light_sync.map(yes_no),
            origin: INV,
            write: None,
        },
    ]
}

fn one_dash(p: &Option<epomaker_registry::SleepProfile>) -> String {
    match p {
        Some(p) => {
            let r = |x: &Option<epomaker_registry::SleepRange>| match x {
                Some(r) => format!(
                    "{}..{} s",
                    r.min.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                    r.max.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
                ),
                None => "-".into(),
            };
            format!("{} / {}", r(&p.sleep), r(&p.deep))
        }
        None => "-".into(),
    }
}

// ---------------------------------------------------------------------------
// Seleção do modelo
// ---------------------------------------------------------------------------

/// Um dispositivo do registro com a linha de configuração e a de capacidades
/// que casam com ele, quando existem.
pub struct Model<'a> {
    pub device: &'a Device,
    pub caps: Option<ModelCapabilities>,
    pub config: Option<ModelConfig>,
}

impl Model<'_> {
    pub fn rows(&self) -> Vec<FieldRow> {
        rows(self.device, self.caps.as_ref(), self.config.as_ref())
    }

    pub fn label(&self) -> String {
        self.device
            .display_name
            .clone()
            .or_else(|| self.device.name.clone())
            .unwrap_or_else(|| "<sem nome>".into())
    }
}

/// Quão completa é a linha: a do fornecedor (com `vendorSource`) ganha da
/// curada; entre iguais, vence quem tem mais campos com valor.
fn contains_ci(haystack: Option<&str>, needle: &str) -> bool {
    !needle.is_empty()
        && haystack
            .map(|h| h.to_ascii_uppercase().contains(needle))
            .unwrap_or(false)
}

fn richness(model: &Model<'_>) -> (u8, usize) {
    (
        u8::from(model.device.vendor_source.is_some()),
        model.rows().iter().filter(|r| r.present()).count(),
    )
}

pub fn resolve<'a>(reg: &'a Registry, selector: &[String]) -> Result<Vec<Model<'a>>, String> {
    let devices: Vec<&Device> = match selector {
        [] => reg
            .devices()
            .iter()
            .filter(|d| {
                d.display_name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case("HE65 V2"))
            })
            .collect(),
        [vid, pid] => {
            let (Some(vid), Some(pid)) = (parse_id(vid), parse_id(pid)) else {
                return Err(format!("VID/PID inválidos: {vid} {pid}"));
            };
            reg.by_usb_ids(vid as u16, pid as u16)
        }
        [one] => match parse_id(one) {
            Some(id) if !one.contains(':') => reg
                .devices()
                .iter()
                .filter(|d| d.product_num == Some(id))
                .collect(),
            _ => {
                let needle = one.to_ascii_uppercase();
                reg.devices()
                    .iter()
                    .filter(|d| {
                        d.name
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_uppercase()
                            .contains(&needle)
                            || d.display_name
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_uppercase()
                                .contains(&needle)
                    })
                    .collect()
            }
        },
        _ => return Err(format!("seletor demais: {selector:?}")),
    };

    if devices.is_empty() {
        return Err(format!("nenhum modelo casou com {}", selector.join(" ")));
    }
    let mut models: Vec<Model<'a>> = devices
        .into_iter()
        .map(|device| {
            // A linha do fornecedor não traz `configClass`; a curada traz. Por
            // isso a configuração é procurada pela classe quando existe e,
            // quando não existe, pelo nome do modelo dentro do nome da linha
            // ("EPOMAKER HE65 V2 TMR" contém "HE65 V2").
            let display = device
                .display_name
                .as_deref()
                .or(device.name.as_deref())
                .unwrap_or("")
                .to_ascii_uppercase();
            let configs = reg.model_configs(device.vendor_id, device.product_id);
            let config = configs
                .iter()
                .find(|c| device.config_class.is_some() && c.config_class == device.config_class)
                .or_else(|| configs.iter().find(|c| contains_ci(c.name.as_deref(), &display)))
                .cloned();

            let caps_list = reg.capabilities_for_usb(device.vendor_id, device.product_id);
            let caps = caps_list
                .iter()
                .find(|c| device.config_class.is_some() && c.config_class == device.config_class)
                .or_else(|| caps_list.iter().find(|c| contains_ci(c.name.as_deref(), &display)))
                .cloned()
                .or_else(|| reg.capabilities_of(device));

            Model {
                caps,
                config,
                device,
            }
        })
        .collect();

    // O catálogo publica o mesmo aparelho duas vezes (linha curada + linha do
    // fornecedor, com o mesmo productNum — a colisão que `royuan_cli.rs` já
    // lista). Para a leitura de campos elas são a mesma placa: fica a que tem
    // capacidades resolvidas.
    let mut unique: Vec<Model<'a>> = Vec::new();
    for model in models.drain(..) {
        let key = (
            model.device.vendor_id,
            model.device.product_id,
            model.device.product_num,
            model.label(),
        );
        match unique.iter_mut().find(|kept| {
            (
                kept.device.vendor_id,
                kept.device.product_id,
                kept.device.product_num,
                kept.label(),
            ) == key.clone()
        }) {
            Some(kept) => {
                // A linha curada e a linha do fornecedor descrevem a mesma
                // placa; fica a mais preenchida (é a do fornecedor, a mesma
                // que o extrator lê).
                if richness(&model) > richness(kept) {
                    *kept = model;
                }
            }
            None => unique.push(model),
        }
    }
    if unique.len() > 1 {
        let names: Vec<String> = unique
            .iter()
            .map(|m| {
                format!(
                    "{:04x}:{:04x} {} (productNum {})",
                    m.device.vendor_id,
                    m.device.product_id,
                    m.label(),
                    m.device
                        .product_num
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "-".into())
                )
            })
            .collect();
        return Err(format!(
            "{} modelos casam com {}; escolha um nome mais específico:\n  {}",
            unique.len(),
            selector.join(" "),
            names.join("\n  ")
        ));
    }
    Ok(unique)
}

fn parse_id(text: &str) -> Option<u32> {
    let t = text.trim();
    match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => t.parse::<u32>().ok(),
    }
}

// ---------------------------------------------------------------------------
// Validação de faixa
// ---------------------------------------------------------------------------

/// Uma faixa numérica e de onde ela veio.
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    pub field: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: Option<f64>,
    pub source: &'static str,
}

impl Range {
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && value >= self.min && value <= self.max
    }

    pub fn on_step(&self, value: f64) -> bool {
        match self.step {
            Some(step) if step > 0.0 => is_on_step(value as f32, step as f32),
            _ => true,
        }
    }

    pub fn label(&self) -> String {
        let whole = |v: f64| v.fract() == 0.0;
        match self.step {
            Some(step) if whole(self.min) && whole(self.max) && whole(step) => format!(
                "{}..={} (passo {})",
                self.min as i64, self.max as i64, step as i64
            ),
            Some(step) => format!("{:.3}..={:.3} (passo {step:.3})", self.min, self.max),
            None => format!("{:.3}..={:.3}", self.min, self.max),
        }
    }
}

/// As faixas que o registro declara para este modelo, mais o envelope do
/// fornecedor para os campos magnéticos (0.1..=3.3 mm, passo 0.005).
pub fn ranges(model: &Model<'_>) -> Vec<Range> {
    let mut out = Vec::new();
    if let Some(dz) = model.device.deadzone.as_ref() {
        if let (Some(min), Some(max)) = (dz.min, dz.max) {
            out.push(Range {
                field: "deadzone",
                min: min as f64,
                max: max as f64,
                step: dz.step.map(f64::from),
                source: "inventory.json (deadzone)",
            });
        }
    }
    if let Some(dpi) = model.device.dpi.as_ref() {
        if let (Some(min), Some(max)) = (dpi.min, dpi.max) {
            out.push(Range {
                field: "dpi",
                min: min as f64,
                max: max as f64,
                step: dpi.step.map(f64::from),
                source: "inventory.json (dpi)",
            });
        }
    }
    if let Some(timers) = model.device.sleep_timers.as_ref() {
        for (name, profile) in [
            ("sleep24", timers.sleep_24.as_ref()),
            ("sleepBT", timers.sleep_bt.as_ref()),
        ] {
            if let Some(profile) = profile {
                for (which, range) in [
                    ("sleep", profile.sleep.as_ref()),
                    ("deep", profile.deep.as_ref()),
                ] {
                    if let Some(range) = range {
                        if let (Some(min), Some(max)) = (range.min, range.max) {
                            out.push(Range {
                                field: if which == "sleep" { name } else { "deep" },
                                min: min as f64,
                                max: max as f64,
                                step: None,
                                source: "inventory.json (sleepTimers)",
                            });
                        }
                    }
                }
            }
        }
    }
    if let Some(rapid) = model
        .caps
        .as_ref()
        .and_then(|c| c.rapid_trigger.value.as_ref())
    {
        if let Some([min, max]) = rapid.press_range_mm {
            out.push(Range {
                field: "travel",
                min: min as f64,
                max: max as f64,
                step: Some(TRAVEL_STEP_MM as f64),
                source: "capabilities.json (rapid_trigger.press_range_mm)",
            });
        }
        if let Some([min, max]) = rapid.lift_range_mm {
            out.push(Range {
                field: "lift",
                min: min as f64,
                max: max as f64,
                step: rapid.step_mm.map(f64::from),
                source: "capabilities.json (rapid_trigger.lift_range_mm)",
            });
        }
    }
    out
}

/// O envelope de UI do fornecedor para o curso, que vale mesmo quando o
/// registro do modelo não declara faixa própria.
pub fn vendor_travel_range() -> Range {
    Range {
        field: "travel",
        min: MmRange::VENDOR_TRAVEL.min as f64,
        max: MmRange::VENDOR_TRAVEL.max as f64,
        step: Some(TRAVEL_STEP_MM as f64),
        source: "index.e985458e.js:365 (travel:{min:.1,max:3.3,step:.005})",
    }
}

/// Um problema encontrado por [`check`].
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub field: &'static str,
    pub detail: String,
}

/// Valida as faixas declaradas e os valores presentes.
pub fn check(model: &Model<'_>) -> Vec<Issue> {
    let mut issues = Vec::new();
    for range in ranges(model) {
        if range.min > range.max {
            issues.push(Issue {
                field: range.field,
                detail: format!(
                    "min {:.3} > max {:.3} ({})",
                    range.min, range.max, range.source
                ),
            });
        }
        if matches!(range.step, Some(step) if !(step > 0.0)) {
            issues.push(Issue {
                field: range.field,
                detail: format!("passo {} não é positivo ({})", range.step.unwrap_or(0.0), range.source),
            });
        }
    }

    // O envelope de UI do fornecedor: press_range acima de 3.3 mm é o registro
    // do modelo falando mais alto que o diálogo do fornecedor. Não é erro de
    // dados (o fio aceita 4.0), mas é a diferença que a cobertura mede.
    if let Some(rapid) = model
        .caps
        .as_ref()
        .and_then(|c| c.rapid_trigger.value.as_ref())
    {
        if let Some([_, max]) = rapid.press_range_mm {
            if f64::from(max) > vendor_travel_range().max {
                issues.push(Issue {
                    field: "travel",
                    detail: format!(
                        "press_range_mm termina em {max:.3} mm, acima do envelope de UI do fornecedor {:.3}",
                        vendor_travel_range().max
                    ),
                });
            }
        }
    }

    // A camada Fn, quando declarada, tem de caber no número de camadas.
    if let (Some(fn_layer), Some(caps)) = (model.device.fn_layer, model.caps.as_ref()) {
        if let Some(layers) = caps.layers.value {
            if fn_layer >= layers {
                issues.push(Issue {
                    field: "fn_layer",
                    detail: format!("fnLayer {fn_layer} não cabe em {layers} camadas"),
                });
            }
        }
    }

    // Painel: geometria publicada tem de ter os dois lados.
    if let Some(screen) = model.caps.as_ref().and_then(|c| c.screen.value.as_ref()) {
        if screen.width.is_none() != screen.height.is_none() {
            issues.push(Issue {
                field: "screen_geometry",
                detail: "screen.size publica só um dos lados (width/height)".into(),
            });
        }
        if screen.width == Some(0) || screen.height == Some(0) {
            issues.push(Issue {
                field: "screen_geometry",
                detail: "screen.size tem lado zero".into(),
            });
        }
    }

    let mut seen = BTreeSet::new();
    for range in ranges(model) {
        if !seen.insert(range.field) {
            issues.push(Issue {
                field: range.field,
                detail: "faixa duplicada no registro (dois blocos para o mesmo campo)".into(),
            });
        }
    }
    issues
}

// ---------------------------------------------------------------------------
// `--set`: valida e imprime o plano
// ---------------------------------------------------------------------------

/// Valida `campo=valor` e devolve o comando de plano que escreveria o campo.
pub fn plan_set(model: &Model<'_>, assignment: &str, key: Option<u16>) -> Result<String, String> {
    let (field, raw) = assignment
        .split_once('=')
        .ok_or_else(|| format!("--set espera CAMPO=VALOR, veio `{assignment}`"))?;
    let value: f64 = raw
        .parse()
        .map_err(|_| format!("valor de {field} não é número: `{raw}`"))?;
    let vid = model.device.vendor_id;
    let pid = model.device.product_id;

    if field == "reportRate" {
        let allowed: Vec<u16> = model
            .caps
            .as_ref()
            .and_then(|c| c.polling_hz.value.clone())
            .unwrap_or_default();
        if allowed.is_empty() {
            return Err(
                "o registro deste modelo não publica reportRate; não há faixa para validar".into(),
            );
        }
        let rate = value.round();
        if !allowed.iter().any(|hz| f64::from(*hz) == rate) {
            return Err(format!(
                "reportRate={raw} não está entre os valores do modelo ({} Hz)",
                allowed
                    .iter()
                    .map(|hz| hz.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        return Ok(format!(
            "plano (dry-run, nada é escrito): epomaker mouse {vid:04x} {pid:04x} --set reportRate={rate}\n             faixa: {} Hz — valor do modelo (capabilities.json)",
            allowed
                .iter()
                .map(|hz| hz.to_string())
                .collect::<Vec<_>>()
                .join("/")
        ));
    }

    let range = match field {
        "deadzone" => Some(
            ranges(model)
                .into_iter()
                .find(|r| r.field == "deadzone")
                .unwrap_or_else(|| Range {
                    field: "deadzone",
                    min: MmRange::DEAD_ZONE.min as f64,
                    max: MmRange::DEAD_ZONE.max as f64,
                    step: Some(TRAVEL_STEP_MM as f64),
                    source: "codec (MmRange::DEAD_ZONE)",
                }),
        ),
        "travel" | "lift" | "rt-press" | "rt-lift" | "dynamic" => Some(
            ranges(model)
                .into_iter()
                .find(|r| r.field == "travel" || r.field == "lift")
                .filter(|_| field == "travel" || field == "lift")
                .unwrap_or_else(vendor_travel_range),
        ),
        "debounce" => Some(Range {
            field: "debounce",
            min: 0.0,
            max: 255.0,
            step: Some(1.0),
            source: "settings_cmd::number (u8)",
        }),
        "brightness" => Some(Range {
            field: "brightness",
            min: 0.0,
            max: 255.0,
            step: Some(1.0),
            source: "u8 do SET_LEDPARAM",
        }),
        "sleeptime" => ranges(model)
            .into_iter()
            .find(|r| r.field == "sleep24" || r.field == "sleepBT"),
        "dpi" => ranges(model).into_iter().find(|r| r.field == "dpi"),
        other => return Err(format!("campo sem escrita pela CLI: `{other}`; veja a coluna `escrita` na tabela")),
    };

    let Some(range) = range else {
        return Err(format!(
            "o registro deste modelo não declara faixa para `{field}`; não há como validar o valor"
        ));
    };
    if !range.contains(value) {
        return Err(format!(
            "{field}={raw} fora de {} ({})",
            range.label(),
            range.source
        ));
    }
    if !range.on_step(value) {
        return Err(format!(
            "{field}={raw} não cai no passo {} ({})",
            range.step.unwrap_or(0.0),
            range.source
        ));
    }

    let command = match field {
        "deadzone" => format!(
            "epomaker magnetic plan {vid:04x} {pid:04x} --key {} --dead-zone {value:.3}",
            key.ok_or("--key N é obrigatório para deadzone")?
        ),
        "travel" => format!(
            "epomaker magnetic plan {vid:04x} {pid:04x} --key {} --travel {value:.3}",
            key.ok_or("--key N é obrigatório para travel")?
        ),
        "lift" => format!(
            "epomaker magnetic plan {vid:04x} {pid:04x} --key {} --lift {value:.3}",
            key.ok_or("--key N é obrigatório para lift")?
        ),
        "rt-press" | "rt-lift" | "dynamic" => {
            let flag = match field {
                "rt-press" => "--rt-press",
                "rt-lift" => "--rt-lift",
                _ => "--dynamic",
            };
            format!(
                "epomaker magnetic plan {vid:04x} {pid:04x} --key {} {flag} {value:.3}",
                key.ok_or("--key N é obrigatório para um campo por tecla")?
            )
        }
        "debounce" => format!(
            "epomaker settings {vid:04x} {pid:04x} --set debounce={}",
            value.round() as u32
        ),
        "sleeptime" => format!(
            "epomaker settings {vid:04x} {pid:04x} --set sleeptime={}",
            value.round() as u32
        ),
        "dpi" => format!("epomaker mouse {vid:04x} {pid:04x} --set dpi={}", value.round() as u32),
        "brightness" => format!(
            "epomaker lighting {vid:04x} {pid:04x} --set mode=0,brightness={}",
            value.round() as u32
        ),
        _ => unreachable!("campo filtrado acima"),
    };
    Ok(format!(
        "plano (dry-run, nada é escrito): {command}\n\
         faixa: {} — {value:.3} dentro, passo ok ({})",
        range.label(),
        range.source
    ))
}

// ---------------------------------------------------------------------------
// Saída
// ---------------------------------------------------------------------------

pub fn render_table(model: &Model<'_>) -> String {
    let rows = model.rows();
    let nulls = rows.iter().filter(|r| !r.present()).count();
    let mut out = format!(
        "{} · {:04x}:{:04x} · productNum {} · {} campos ({} com valor, {nulls} null no fornecedor)\n\n",
        model.label(),
        model.device.vendor_id,
        model.device.product_id,
        model
            .device
            .product_num
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".into()),
        rows.len(),
        rows.len() - nulls
    );
    out.push_str(&format!(
        "{:<26} {:<52} {:<22} {}\n",
        "campo", "valor", "origem", "escrita"
    ));
    for row in &rows {
        let value = match &row.value {
            Some(v) => v.clone(),
            None => "null (ausente no fornecedor)".into(),
        };
        out.push_str(&format!(
            "{:<26} {:<52} {:<22} {}\n",
            row.id,
            truncate(&value, 52),
            row.origin,
            row.write.as_deref().unwrap_or("—")
        ));
    }
    out.push_str(&format!(
        "\nnull = o registro do fornecedor para {} (productNum {}) publica o campo como null.\n\
         Não é zero: é dado que o fornecedor não publica.\n",
        model.label(),
        model
            .device
            .product_num
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".into())
    ));
    out
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn render_json(model: &Model<'_>) -> String {
    let fields: Vec<serde_json::Value> = model
        .rows()
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id,
                "name": row.name,
                "value": row.value,
                "origin": row.origin,
                "write": row.write,
                "status": if row.present() { "presente" } else { "ausente_no_fornecedor" },
            })
        })
        .collect();
    serde_json::json!({
        "model": {
            "name": model.device.name,
            "displayName": model.device.display_name,
            "vendorId": model.device.vendor_id,
            "productId": model.device.product_id,
            "productNum": model.device.product_num,
        },
        "fields": fields,
    })
    .to_string()
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

pub fn cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let mut selector: Vec<String> = Vec::new();
    let mut json = false;
    let mut check_ranges = false;
    let mut set: Option<String> = None;
    let mut key: Option<u16> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => json = true,
            "--check" => check_ranges = true,
            "--set" => {
                index += 1;
                match args.get(index) {
                    Some(v) => set = Some(v.clone()),
                    None => {
                        eprintln!("--set espera CAMPO=VALOR");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--key" => {
                index += 1;
                key = args.get(index).and_then(|v| v.parse().ok());
                if key.is_none() {
                    eprintln!("--key espera um índice de tecla");
                    return ExitCode::FAILURE;
                }
            }
            other if other.starts_with("--") => {
                eprintln!("flag desconhecida: {other}\n\n{HELP}");
                return ExitCode::FAILURE;
            }
            other => selector.push(other.to_string()),
        }
        index += 1;
    }

    let reg = Registry::embedded();
    let models = match resolve(&reg, &selector) {
        Ok(models) => models,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let model = &models[0];

    if let Some(assignment) = set {
        return match plan_set(model, &assignment, key) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }

    if check_ranges {
        let issues = check(model);
        if issues.is_empty() {
            println!(
                "{}: faixas ok ({} declaradas, envelope do fornecedor respeitado)",
                model.label(),
                ranges(model).len()
            );
            return ExitCode::SUCCESS;
        }
        for issue in &issues {
            println!("FORA {:<14} {}", issue.field, issue.detail);
        }
        eprintln!("{} problema(s) de faixa", issues.len());
        return ExitCode::FAILURE;
    }

    if json {
        println!("{}", render_json(model));
    } else {
        print!("{}", render_table(model));
    }
    ExitCode::SUCCESS
}
