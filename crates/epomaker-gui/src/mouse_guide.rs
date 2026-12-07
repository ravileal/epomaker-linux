//! Mouse screen guide: routes, competitive presets, the maximum-performance
//! toggle and the capability answers the vendor UI shows as free text.
//!
//! Everything here is pure: it names a field that already exists in
//! [`crate::mouse::Field`], a range that the sensor table already declares, or
//! the honest absence of a value. No function opens HID, builds a frame or
//! invents a millimetre figure. The page renders these answers; the write path
//! stays the one in [`crate::mouse`] (plan → confirm → read-back).

use ch585_codec::performance::KeyResponse;
use ch585_codec::report_rate::{PollingRate, RatePolicy};
use ch585_codec::sensor::SensorProfile;
use rust_i18n::t;

use crate::app::Tab;
use crate::mouse::{Field, MouseEdit, MouseValue};

/// The cards the two vendor routes land on. The vendor router has entries
/// `指针设置` (pointer) and `性能设置` (performance) that open the same mouse
/// screen; we keep the screen and name the real section instead of inventing a
/// tab that has no frame of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseCard {
    /// DPI stages, polling, motion sync, angle, LOD — the pointer block.
    Pointer,
    /// Key response, angle window, always fire, wheel, kill mode, profile.
    Performance,
}

impl MouseCard {
    /// Heading the page already prints above the block.
    pub fn heading(self) -> String {
        match self {
            MouseCard::Pointer => t!("mouse.card.pointer_heading").into_owned(),
            MouseCard::Performance => t!("mouse.card.performance_heading").into_owned(),
        }
    }

    /// The anchor id the banner names, so the operator knows which block to
    /// scroll to.
    pub fn anchor(self) -> &'static str {
        match self {
            MouseCard::Pointer => "mouse-tabela-ponteiro",
            MouseCard::Performance => "mouse-painel-desempenho",
        }
    }
}

/// One vendor route resolved to a tab plus a section of that tab.
///
/// `Tab` is `pub(crate)` (it is the app's own navigation enum), so the route and
/// its fields live at the same visibility instead of advertising a type the
/// crate cannot name outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RouteTarget {
    pub(crate) tab: Tab,
    pub(crate) card: MouseCard,
}

/// Resolve a vendor route name to the place that really holds the control.
///
/// Only the two routes the coverage list measured are accepted; anything else
/// is `None` instead of guessing a tab. The page navigates by the enum itself,
/// so the name resolver is what the route tests drive.
#[cfg(test)]
pub(crate) fn route_target(route: &str) -> Option<RouteTarget> {
    match route.trim() {
        "pointer" | "指针设置" => Some(RouteTarget {
            tab: Tab::Mouse,
            card: MouseCard::Pointer,
        }),
        "performance" | "性能设置" => Some(RouteTarget {
            tab: Tab::Mouse,
            card: MouseCard::Performance,
        }),
        _ => None,
    }
}

/// One line for the banner: where the route landed and that it is the same
/// screen, not a new tab.
pub(crate) fn route_line(target: RouteTarget) -> String {
    t!(
        "mouse.route_line",
        anchor = target.card.anchor(),
        tab = target.tab.label(),
        heading = target.card.heading()
    )
    .into_owned()
}

/// A competitive tune: only values that a real field carries.
///
/// The names are ours; the bytes and ranges are the codec's. A tune proposes
/// edits, it never writes: the operator still confirms each field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseTune {
    pub name: &'static str,
    pub help: &'static str,
    pub polling: PollingRate,
    pub response: KeyResponse,
    pub motion_sync: bool,
    pub debounce: u8,
    pub angle: i8,
    /// Kill mode (20K FPS) is the vendor's `mouse.em5Pro.killMode` label for
    /// the same `SET_FPS_20000`; only sensors that declare `fps20000` get it.
    pub kill_mode: bool,
}

/// Three tunes in the order the page offers them. "Competitivo" is the
/// Hunting Shark profile reduced to fields we can actually write; no vendor
/// preset name is copied onto a field it does not own.
pub const TUNES: [MouseTune; 3] = [
    MouseTune {
        name: "Competitivo",
        help: "latência mínima: 8 kHz quando o modelo permite, resposta extrema, debounce 1 ms",
        polling: PollingRate::Hz8000,
        response: KeyResponse::Extreme,
        motion_sync: true,
        debounce: 1,
        angle: 0,
        kill_mode: true,
    },
    MouseTune {
        name: "Equilibrado",
        help: "1 kHz, resposta estável e debounce 4 ms — o dia a dia sem caçar clique",
        polling: PollingRate::Hz1000,
        response: KeyResponse::Stable,
        motion_sync: true,
        debounce: 4,
        angle: 0,
        kill_mode: false,
    },
    MouseTune {
        name: "Precisão",
        help: "1 kHz com angle tune em 0° e motion sync: rastreio reto, sem aceleração",
        polling: PollingRate::Hz1000,
        response: KeyResponse::Stable,
        motion_sync: true,
        debounce: 8,
        angle: 0,
        kill_mode: false,
    },
];

impl MouseTune {
    /// Localized display name (the stored name stays the lookup key).
    pub fn display_name(&self) -> String {
        match self.name {
            "Competitivo" => t!("mouse.tune.competitive_name").into_owned(),
            "Equilibrado" => t!("mouse.tune.balanced_name").into_owned(),
            "Precisão" => t!("mouse.tune.precision_name").into_owned(),
            other => other.to_string(),
        }
    }

    /// Localized display help (the stored help stays the fallback text).
    pub fn display_help(&self) -> String {
        match self.name {
            "Competitivo" => t!("mouse.tune.competitive_help").into_owned(),
            "Equilibrado" => t!("mouse.tune.balanced_help").into_owned(),
            "Precisão" => t!("mouse.tune.precision_help").into_owned(),
            _ => self.help.to_string(),
        }
    }
}

/// Look up a tune by its label.
pub fn tune(name: &str) -> Option<&'static MouseTune> {
    TUNES.iter().find(|tune| tune.name == name)
}

/// Turn a tune into edits, dropping what the model cannot do.
///
/// A dropped field is *absent* from the list, not written with a fallback:
/// the page shows "não oferecido por este modelo" from the same answer.
pub fn tune_edits(
    tune: &MouseTune,
    rates: RatePolicy,
    sensor: Option<SensorProfile>,
) -> Vec<MouseEdit> {
    let mut edits = Vec::new();
    if rates.allows(tune.polling) {
        edits.push(MouseEdit {
            field: Field::Polling,
            value: MouseValue::Polling(tune.polling),
        });
    }
    edits.push(MouseEdit {
        field: Field::KeyResponse,
        value: MouseValue::KeyResponse(tune.response),
    });
    if sensor.is_some_and(|profile| profile.motion_sync) {
        edits.push(MouseEdit {
            field: Field::MotionSync,
            value: MouseValue::Flag(tune.motion_sync),
        });
    }
    edits.push(MouseEdit {
        field: Field::Debounce,
        value: MouseValue::Byte(tune.debounce),
    });
    if sensor.is_some_and(|profile| profile.angle_tune) {
        edits.push(MouseEdit {
            field: Field::AngleTune,
            value: MouseValue::Angle(tune.angle),
        });
    }
    if tune.kill_mode && sensor.is_some_and(|profile| profile.fps_20000) {
        edits.push(MouseEdit {
            field: Field::KillMode,
            value: MouseValue::Flag(true),
        });
    }
    edits
}

/// The fields a tune skipped, with the reason, so the page can say it.
pub fn tune_skipped(
    tune: &MouseTune,
    rates: RatePolicy,
    sensor: Option<SensorProfile>,
) -> Vec<String> {
    let mut skipped = Vec::new();
    if !rates.allows(tune.polling) {
        skipped.push(t!("mouse.tune_skipped.polling", hz = tune.polling.hz()).into_owned());
    }
    if !sensor.is_some_and(|profile| profile.motion_sync) {
        skipped.push(t!("mouse.tune_skipped.motion_sync").into_owned());
    }
    if !sensor.is_some_and(|profile| profile.angle_tune) {
        skipped.push(t!("mouse.tune_skipped.angle_tune").into_owned());
    }
    if tune.kill_mode && !sensor.is_some_and(|profile| profile.fps_20000) {
        skipped.push(t!("mouse.tune_skipped.kill_mode").into_owned());
    }
    skipped
}

/// The vendor's "maximum performance" sentence, bound to the byte that really
/// exists: `SET_24G_TRUE_8K` (`0x0D`), the 8K-in-2.4-GHz toggle. It is not a
/// new sensor command and it does not invent a register.
pub const MAX_PERFORMANCE_HELP: &str =
    "Ligado, o link 2.4 GHz passa a 8K real (0x0D/0x8D): menos latência e rastreio mais \
     preciso, e mais consumo de bateria. Desligado, a taxa de polling escolhida continua \
     valendo.";

/// The single edit the maximum-performance toggle produces.
pub fn max_performance_edit(enabled: bool) -> MouseEdit {
    MouseEdit {
        field: Field::True8k,
        value: MouseValue::Flag(enabled),
    }
}

/// Why the toggle is unavailable, or `None` when it is.
///
/// `0x0D` is not gated by the sensor table in the codec; what is missing is the
/// wireless link, which the page knows from the board's connection. Here the
/// only refusal is a wired-only board, passed by the caller.
pub fn max_performance_refusal(wireless: bool) -> Option<String> {
    if wireless {
        None
    } else {
        Some(t!("mouse.max_performance_refusal").into_owned())
    }
}

/// LOD choices for the sensor the page knows.
#[derive(Clone, Debug, PartialEq)]
pub enum LodChoice {
    /// `(index, mm)` pairs the sensor table publishes, in order.
    Levels(Vec<(u8, f32)>),
    /// No sensor chosen: the write stays locked and the page says why.
    SensorMissing,
    /// Sensor chosen, but it declares no lift-off table.
    SensorWithoutLod { sensor: &'static str },
}

/// Read the LOD table out of the sensor profile; never synthesize millimetres.
pub fn lod_choices(sensor: Option<SensorProfile>) -> LodChoice {
    match sensor {
        None => LodChoice::SensorMissing,
        Some(profile) if profile.lift_levels.is_empty() => LodChoice::SensorWithoutLod {
            sensor: profile.name,
        },
        Some(profile) => LodChoice::Levels(
            profile
                .lift_levels
                .iter()
                .enumerate()
                .map(|(index, mm)| (index as u8, *mm))
                .collect(),
        ),
    }
}

/// One line for the LOD cell. Absence is a sentence, not a zero.
pub fn lod_line(choice: &LodChoice) -> String {
    match choice {
        LodChoice::Levels(levels) => t!(
            "mouse.lod_levels",
            count = levels.len(),
            levels = levels
                .iter()
                .map(|(index, mm)| { t!("mouse.lod_level", index = index, mm = mm).into_owned() })
                .collect::<Vec<_>>()
                .join(" · ")
        )
        .into_owned(),
        LodChoice::SensorMissing => t!("mouse.lod_missing_sensor").into_owned(),
        LodChoice::SensorWithoutLod { sensor } => {
            t!("mouse.lod_no_table", sensor = sensor).into_owned()
        }
    }
}

/// The pointer defaults the registry does not publish.
///
/// The vendor keeps `defaultDPI` in the model record; our embedded
/// `inventory.json` has no such field (`dpi.default` is absent), so the page
/// must declare the hole instead of starting from made-up stages.
pub const POINTER_DEFAULTS_UNPUBLISHED: &str =
    "o registro não publica `defaultDPI`/defaults do ponteiro; a tela parte da leitura \
     (GET 0x18) e o reset só aplica uma lista quando ela existir — nenhum estágio é inventado";

/// What the pointer-defaults row shows. The wire name and the opcode are
/// diagnostic; the product line says the same thing without them.
pub fn pointer_defaults_line(debug: bool) -> String {
    if debug {
        POINTER_DEFAULTS_UNPUBLISHED.to_string()
    } else {
        t!("mouse.pointer_defaults_clean").into_owned()
    }
}

/// The clean or diagnostic wording of the 8K-in-2.4-GHz toggle.
pub fn max_performance_help(debug: bool) -> String {
    if debug {
        MAX_PERFORMANCE_HELP.to_string()
    } else {
        t!("mouse.max_performance_help_clean").into_owned()
    }
}

/// The clean or diagnostic wording of the absent top dead zone.
pub fn top_dead_zone_absent(debug: bool) -> String {
    if debug {
        TOP_DEAD_ZONE_ABSENT.to_string()
    } else {
        t!("mouse.top_dead_zone_clean").into_owned()
    }
}

/// The magnetic block of the CH585 mouse has no top-deadzone byte.
///
/// `MagneticParams` (0x9F) carries press/release/RT/haptic only; the
/// `TopDeadZone` field exists in `royuan-codec` for the HE keyboard's
/// `topDeadZoneTravel` (0xFB), a different device family. Declaring the hole
/// keeps the mouse card from showing a slider that has no frame.
pub const TOP_DEAD_ZONE_ABSENT: &str =
    "o bloco magnético do mouse (0x9F) não carrega zona morta superior: `MagneticParams` tem \
     press, release, RT e háptico, e nenhum byte de topo. A zona morta superior existe só no \
     codec royuan da placa HE (`topDeadZoneTravel`), não neste mouse";

/// `None` because the field does not exist on this family. Kept as a function
/// so the page and the test speak the same API.
pub fn top_dead_zone_field() -> Option<Field> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouse::Field;

    #[test]
    fn the_two_routes_land_on_the_mouse_tab_and_name_a_real_card() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let pointer = route_target("pointer").expect("rota do ponteiro");
        assert_eq!(pointer.tab, Tab::Mouse);
        assert_eq!(pointer.card, MouseCard::Pointer);
        assert!(pointer.card.heading().contains("DPI"));
        let performance = route_target("性能设置").expect("rota do desempenho");
        assert_eq!(performance.card, MouseCard::Performance);
        assert!(performance.card.heading().contains("desempenho"));
        assert!(
            route_target("macro").is_none(),
            "rota desconhecida não vira aba"
        );
        let line = route_line(pointer);
        assert!(line.contains("aba Mouse"));
        assert!(line.contains("não existe aba separada"));
    }

    #[test]
    fn a_tune_only_proposes_fields_that_exist_and_fit_their_range() {
        for tune in &TUNES {
            let edits = tune_edits(tune, RatePolicy::EightK, Some(SensorProfile::PAW3395));
            assert!(!edits.is_empty());
            for edit in &edits {
                assert!(Field::ALL.contains(&edit.field), "{:?}", edit.field);
                match edit.value {
                    MouseValue::Byte(ms) => assert!((1..=255).contains(&ms)),
                    MouseValue::Angle(angle) => assert!((-45..=45).contains(&angle)),
                    _ => {}
                }
            }
            let fields: Vec<Field> = edits.iter().map(|edit| edit.field).collect();
            let mut unique = fields.clone();
            unique.dedup();
            assert_eq!(fields, unique, "um campo por edição, sem repetir");
        }
    }

    #[test]
    fn a_tune_drops_what_the_model_cannot_do_and_says_why() {
        // PAW3311 declares motion sync but no angle tune and no 20K.
        let sensor = Some(SensorProfile::PAW3311);
        let competitive = tune("Competitivo").unwrap();
        let edits = tune_edits(competitive, RatePolicy::Standard, sensor);
        assert!(edits.iter().all(|edit| edit.field != Field::KillMode));
        assert!(edits.iter().all(|edit| edit.field != Field::Polling));
        let skipped = tune_skipped(competitive, RatePolicy::Standard, sensor);
        assert!(skipped.iter().any(|line| line.contains("kill mode")));
        assert!(skipped.iter().any(|line| line.contains("polling")));
        assert!(skipped.iter().any(|line| line.contains("angle")));

        let no_sensor = tune_edits(competitive, RatePolicy::EightK, None);
        assert!(no_sensor.iter().all(|edit| edit.field != Field::MotionSync));
    }

    #[test]
    fn the_maximum_performance_toggle_writes_the_8k_byte_and_never_a_new_register() {
        let edit = max_performance_edit(true);
        assert_eq!(edit.field, Field::True8k);
        assert_eq!(edit.value, MouseValue::Flag(true));
        assert!(Field::ALL.contains(&edit.field));
        assert!(MAX_PERFORMANCE_HELP.contains("0x0D"));
        assert!(max_performance_refusal(false).is_some());
        assert!(max_performance_refusal(true).is_none());
    }

    #[test]
    fn lod_reads_the_sensor_table_and_declares_the_missing_rows() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let levels = lod_choices(Some(SensorProfile::PAW3395));
        match &levels {
            LodChoice::Levels(rows) => {
                assert_eq!(rows.len(), SensorProfile::PAW3395.lift_levels.len());
                assert!(rows.iter().all(|(_, mm)| *mm > 0.0));
            }
            other => panic!("PAW3395 publica LOD: {other:?}"),
        }
        let line = lod_line(&levels);
        assert!(line.contains("altura(s) publicadas"));

        let missing = lod_choices(None);
        assert_eq!(missing, LodChoice::SensorMissing);
        assert!(lod_line(&missing).contains("travado"));
    }

    #[test]
    fn the_unpublished_defaults_and_the_top_dead_zone_are_declared_not_zeroed() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(pointer_defaults_line(true).contains("não publica"));
        assert!(pointer_defaults_line(true).contains("nenhum estágio é inventado"));
        assert!(pointer_defaults_line(false).contains("nenhum estágio é inventado"));
        assert!(!pointer_defaults_line(false).contains("0x"));
        assert_eq!(top_dead_zone_field(), None);
        assert!(TOP_DEAD_ZONE_ABSENT.contains("0x9F"));
        assert!(TOP_DEAD_ZONE_ABSENT.contains("não carrega zona morta superior"));
        assert!(!top_dead_zone_absent(false).contains("0x"));
        assert!(!max_performance_help(false).contains("0x"));
    }
}
