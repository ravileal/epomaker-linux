//! The mouse screen's logic: one field of the CH585 mouse per frame.
//!
//! This mirrors `epomaker mouse` from the CLI, with the GUI's rule on top: a
//! write only exists after [`MousePlan::confirm`], and [`execute`] takes that
//! token — a bare plan cannot be sent. The frame is always the codec's frame
//! (`ch585-codec`), never a byte array written here by hand.
//!
//! Flow of one write, identical to the CLI:
//!
//! 1. `GET` of the same block — the value before.
//! 2. one `SET` frame, 10 ms before and 100 ms after.
//! 3. `GET` again and compare the decoded value with what was requested.
//!
//! Dry-run never calls the [`MouseIo`]: [`execute`] returns `Simulated` with
//! `sent == 0`, which is what the unit tests assert.

use ch585_codec::dpi::{self, DpiBlock, DpiRange, DpiSlot};
use ch585_codec::performance::{self, KeyResponse};
use ch585_codec::receiver_led::{self, ReceiverLed};
use ch585_codec::report_rate::{self, PollingRate, RatePolicy};
use ch585_codec::sensor::{self, SensorProfile};
use ch585_codec::{Frame, Opcode, Report, REPORT_LEN};
use royuan_codec::dpi::{DpiError, DpiSetting, DpiStepRange};

use rust_i18n::t;

use crate::confirm::{ConfirmView, Confirmed};
use crate::frame::hex;
use crate::writeflow::{self, TextMismatch, Verdict, WriteFlow};

/// Colours the vendor keeps per DPI stage for its own UI (not a mouse LED).
/// A stage read from the board keeps its colour; a new stage gets one of these.
pub const DPI_PALETTE: [[u8; 3]; 8] = [
    [0xff, 0x3b, 0x30],
    [0x34, 0xc7, 0x59],
    [0x0a, 0x84, 0xff],
    [0xff, 0xd6, 0x0a],
    [0x30, 0xd1, 0xd1],
    [0xff, 0x2d, 0x95],
    [0xff, 0x95, 0x00],
    [0xf2, 0xf2, 0xf7],
];

/// Um dos dois modos de resposta da tecla, com o byte do `0x0C`.
///
/// Os valores são os do registro do fornecedor (`keyResponseStable` /
/// `keyResponseExtreme`, `re/vendor/bundle.pretty.js:4928-4929`); o byte é o
/// que [`ch585_codec::performance::KeyResponse::byte`] manda no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseMode {
    pub mode: KeyResponse,
    /// Rótulo em PT-BR, com o byte entre parênteses (o valor do registro).
    pub label_pt: &'static str,
    /// O byte que o `SET_KEY_RESPONSE 0x0C` carrega.
    pub byte: u8,
    /// A explicação do fornecedor, sem inventar promessa que o byte não faz.
    pub help_pt: &'static str,
}

/// Os dois modos de resposta, na ordem do registro.
pub const RESPONSE_MODES: [ResponseMode; 2] = [
    ResponseMode {
        mode: KeyResponse::Stable,
        label_pt: "Estável (0)",
        byte: 0,
        help_pt: "resposta uniforme, ideal para o uso diário",
    },
    ResponseMode {
        mode: KeyResponse::Extreme,
        label_pt: "Extremo (1)",
        byte: 1,
        help_pt: "resposta mais rápida e de menor latência, mais sensível a toque acidental",
    },
];

impl ResponseMode {
    /// Localized display label (the stored `label_pt` stays the test fixture).
    pub fn localized_label(&self) -> String {
        match self.mode {
            KeyResponse::Stable => t!("mouse.response_stable_label").into_owned(),
            KeyResponse::Extreme => t!("mouse.response_extreme_label").into_owned(),
        }
    }

    /// Localized display help.
    pub fn localized_help(&self) -> String {
        match self.mode {
            KeyResponse::Stable => t!("mouse.response_stable_help").into_owned(),
            KeyResponse::Extreme => t!("mouse.response_extreme_help").into_owned(),
        }
    }
}

/// O texto que acompanha o interruptor do Super Mode do ângulo.
pub fn super_mode_note() -> String {
    t!("mouse.super_mode_note").into_owned()
}

/// Which of the fourteen adjustments a value belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Dpi,
    Polling,
    KeyResponse,
    MotionSync,
    AngleTune,
    AlwaysFire,
    LiftOff,
    Debounce,
    WheelRelease,
    LineCorrection,
    Ripple,
    KillMode,
    /// 8K real no link 2.4 GHz (`SET_24G_TRUE_8K`, `0x0D`/`0x8D`). É o toggle
    /// de "desempenho máximo" do fornecedor: mais latência baixa, mais consumo.
    True8k,
    ReceiverLed,
    Profile,
}

impl Field {
    pub const ALL: [Field; 15] = [
        Field::Dpi,
        Field::Polling,
        Field::KeyResponse,
        Field::MotionSync,
        Field::AngleTune,
        Field::AlwaysFire,
        Field::LiftOff,
        Field::Debounce,
        Field::WheelRelease,
        Field::LineCorrection,
        Field::Ripple,
        Field::KillMode,
        Field::True8k,
        Field::ReceiverLed,
        Field::Profile,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Field::Dpi => "DPI (estágios)",
            Field::Polling => "polling rate",
            Field::KeyResponse => "resposta da tecla",
            Field::MotionSync => "motion sync",
            Field::AngleTune => "angle tune",
            Field::AlwaysFire => "always fire",
            Field::LiftOff => "lift-off",
            Field::Debounce => "debounce",
            Field::WheelRelease => "liberação da roda",
            Field::LineCorrection => "correção de linha",
            Field::Ripple => "ripple control",
            Field::KillMode => "kill mode (20K FPS)",
            Field::True8k => "8K real no 2.4 GHz (desempenho máximo)",
            Field::ReceiverLed => "LED do receptor",
            Field::Profile => "perfil onboard",
        }
    }

    /// The `GET_*` opcode, for the read and for the read-back.
    pub fn get_opcode(self) -> Opcode {
        match self {
            Field::Dpi => Opcode::GetSensorDpi,
            Field::Polling => Opcode::GetPollingRate,
            Field::KeyResponse => Opcode::GetKeyResponse,
            Field::MotionSync => Opcode::GetMotionSync,
            Field::AngleTune => Opcode::GetAngleTune,
            Field::AlwaysFire => Opcode::GetDowncount,
            Field::LiftOff => Opcode::GetLiftCutoff,
            Field::Debounce => Opcode::GetDebounce,
            Field::WheelRelease => Opcode::GetWheelReleaseTime,
            Field::LineCorrection => Opcode::GetLineCorrection,
            Field::Ripple => Opcode::GetRippleControl,
            Field::KillMode => Opcode::GetFps20000,
            Field::True8k => Opcode::Get24gTrue8k,
            Field::ReceiverLed => Opcode::GetReceiverLed,
            Field::Profile => Opcode::GetProfile,
        }
    }

    /// The `SET_*` opcode the frame carries.
    pub fn set_opcode(self) -> Opcode {
        match self {
            Field::Dpi => Opcode::SetSensorDpi,
            Field::Polling => Opcode::SetPollingRate,
            Field::KeyResponse => Opcode::SetKeyResponse,
            Field::MotionSync => Opcode::SetMotionSync,
            Field::AngleTune => Opcode::SetAngleTune,
            Field::AlwaysFire => Opcode::SetDowncount,
            Field::LiftOff => Opcode::SetLiftCutoff,
            Field::Debounce => Opcode::SetDebounce,
            Field::WheelRelease => Opcode::SetWheelReleaseTime,
            Field::LineCorrection => Opcode::SetLineCorrection,
            Field::Ripple => Opcode::SetRippleControl,
            Field::KillMode => Opcode::SetFps20000,
            Field::True8k => Opcode::Set24gTrue8k,
            Field::ReceiverLed => Opcode::SetReceiverLed,
            Field::Profile => Opcode::SetProfile,
        }
    }

    /// Fields the sensor's own capability table (`nC`) gates.
    pub fn needs_sensor(self) -> bool {
        matches!(
            self,
            Field::MotionSync
                | Field::AngleTune
                | Field::LiftOff
                | Field::LineCorrection
                | Field::Ripple
                | Field::KillMode
        )
    }
}

/// A decoded value, in the vocabulary of the codec.
#[derive(Clone, Debug, PartialEq)]
pub enum MouseValue {
    Dpi(DpiBlock),
    Polling(PollingRate),
    KeyResponse(KeyResponse),
    Flag(bool),
    Byte(u8),
    Angle(i8),
    Led(ReceiverLed),
    Profile(u8),
}

impl MouseValue {
    /// Short text for the confirmation dialog and the "antes" line.
    pub fn label(&self) -> String {
        match self {
            MouseValue::Dpi(block) => {
                let stages: Vec<String> = block
                    .slots
                    .iter()
                    .take(block.count as usize)
                    .map(|slot| slot.x.to_string())
                    .collect();
                format!("{} DPI ({})", block.count, stages.join(", "))
            }
            MouseValue::Polling(rate) => format!("{} Hz", rate.hz()),
            MouseValue::KeyResponse(KeyResponse::Stable) => "stable".to_string(),
            MouseValue::KeyResponse(KeyResponse::Extreme) => "extreme".to_string(),
            MouseValue::Flag(true) => t!("common.on").into_owned(),
            MouseValue::Flag(false) => t!("common.off").into_owned(),
            MouseValue::Byte(value) => format!("{value}"),
            MouseValue::Angle(value) => format!("{value}°"),
            MouseValue::Led(led) => t!(
                "mouse.value_led",
                enabled = if led.enabled {
                    t!("common.on")
                } else {
                    t!("common.off")
                },
                mode = led.mode,
                speed = led.speed,
                brightness = led.brightness,
                r = format!("{:02x}", led.rgb[0]),
                g = format!("{:02x}", led.rgb[1]),
                b = format!("{:02x}", led.rgb[2])
            )
            .into_owned(),
            MouseValue::Profile(value) => t!("mouse.value_profile", value = value).into_owned(),
        }
    }
}

/// One edit: which field, and the value the operator picked.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseEdit {
    pub field: Field,
    pub value: MouseValue,
}

/// Everything a frame builder needs about the board.
#[derive(Clone, Debug)]
pub struct MouseContext {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub dpi: DpiRange,
    /// Faixa + passo do registro e do sensor (`royuan_codec::dpi`), sobrepostos
    /// pelos `dpiStepRanges` quando o chamador os declarar.
    pub dpi_setting: DpiSetting,
    pub rates: RatePolicy,
    pub sensor: Option<SensorProfile>,
}

impl MouseContext {
    /// Build the context from the catalogue row and the sensor the operator
    /// chose (the CLI's `--sensor`). `None` means "the catalogue did not say",
    /// and the sensor-dependent rows stay disabled rather than assume one.
    pub fn new(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        max_dpi: u16,
        polling_hz: &[u16],
        sensor: Option<SensorProfile>,
    ) -> MouseContext {
        let rates = if polling_hz.iter().any(|hz| *hz >= 2_000) {
            RatePolicy::EightK
        } else {
            RatePolicy::Standard
        };
        // Um registro sem teto (0) não pode virar faixa 50..=50: usa o teto
        // global do register, que é o que a tela mostra quando o modelo cala.
        let dpi_max = if max_dpi == 0 {
            royuan_codec::dpi::DPI_GLOBAL_MAX.min(u32::from(u16::MAX)) as u16
        } else {
            max_dpi.max(50)
        };
        let dpi_setting = crate::dpi_editor::scope_from_record(
            sensor.map(|profile| profile.name),
            50,
            u32::from(dpi_max),
            Some(50),
            Vec::new(),
        )
        .map(|scope| scope.setting)
        .unwrap_or_else(|_| {
            royuan_codec::dpi::DpiSetting::vendor_default(royuan_codec::dpi::Sensor::Other)
        });
        MouseContext {
            vendor_id,
            product_id,
            model: model.into(),
            dpi: DpiRange {
                min: 50,
                max: dpi_max,
                step: 50,
            },
            dpi_setting,
            rates,
            sensor,
        }
    }

    /// Overlay the record's `dpi.min`/`dpi.delt` (and, when declared, its
    /// `dpiStepRanges`) on the DPI engine. Values that pass
    /// [`royuan_codec::dpi::DpiSetting::validate`] are exactly the ones the
    /// step-aware editor accepts; the CH585 `DpiRange` remains the frame's
    /// coarse guard.
    pub fn with_dpi_record(mut self, min: u16, step: u16) -> MouseContext {
        let sensor = self.sensor.map(|profile| profile.name);
        if let Ok(scope) = crate::dpi_editor::scope_from_record(
            sensor,
            u32::from(min),
            u32::from(self.dpi.max),
            Some(u32::from(step)),
            Vec::new(),
        ) {
            self.dpi = DpiRange {
                min: scope.setting.min.min(u32::from(u16::MAX)) as u16,
                max: scope.setting.max.min(u32::from(u16::MAX)) as u16,
                step: if step == 0 { 50 } else { step },
            };
            self.dpi_setting = scope.setting;
        }
        self
    }

    /// Add the model's `dpiStepRanges`; they win inside their bucket.
    pub fn with_dpi_ranges(mut self, ranges: Vec<DpiStepRange>) -> Result<MouseContext, DpiError> {
        self.dpi_setting = self.dpi_setting.clone().with_ranges(ranges)?;
        Ok(self)
    }

    /// The scope the DPI editor shows: range, step per value and origin.
    pub fn dpi_scope(&self) -> crate::dpi_editor::DpiScope {
        crate::dpi_editor::DpiScope {
            setting: self.dpi_setting.clone(),
            ranges_declared: self.dpi_setting.ranges.len(),
            step_from_record: true,
        }
    }
}

/// The sensor a catalogue name refers to, if the GUI knows it.
pub fn sensor_named(name: &str) -> Option<SensorProfile> {
    match name.trim().to_ascii_lowercase().as_str() {
        "paw3395" => Some(SensorProfile::PAW3395),
        "paw3399" => Some(SensorProfile::PAW3399),
        "paw3950" => Some(SensorProfile::PAW3950),
        "paw3311" => Some(SensorProfile::PAW3311),
        "s205" => Some(SensorProfile::S205),
        _ => None,
    }
}

/// Stages + current slot → a DPI block, keeping each stage's colour.
///
/// Rangeless on purpose: [`MousePlan::prepare`] validates against the model's
/// [`DpiRange`], so this helper only enforces the wire shape (1..=8 stages).
pub fn dpi_from_stages(
    values: &[u16],
    current: u8,
    before: Option<&DpiBlock>,
) -> Result<DpiBlock, String> {
    if values.is_empty() || values.len() > dpi::SLOT_COUNT {
        return Err(t!(
            "mouse.error_dpi_stages",
            max = dpi::SLOT_COUNT,
            count = values.len()
        )
        .into_owned());
    }
    let mut block = DpiBlock::new();
    block.count = values.len() as u8;
    block.current = current.min(block.count - 1);
    for (index, value) in values.iter().enumerate() {
        let rgb = before
            .map(|block| block.slots[index].rgb)
            .filter(|rgb| *rgb != [0, 0, 0])
            .unwrap_or(DPI_PALETTE[index]);
        block.slots[index] = DpiSlot::symmetric(*value, rgb);
    }
    Ok(block)
}

/// One committed edit, with every byte the dialog showed.
#[derive(Clone, Debug)]
pub struct MousePlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    /// Onboard profile the DPI block belongs to.
    pub profile: u8,
    pub field: Field,
    /// The exact 64-byte feature report.
    pub frame: [u8; REPORT_LEN],
    /// Value read before the edit (or from the fixture in demo mode).
    pub before: MouseValue,
    /// Value this plan must read back.
    pub expected: MouseValue,
    pub dry_run: bool,
}

impl MousePlan {
    /// Validate the widget value and build the frame the codec produces.
    pub fn prepare(
        context: &MouseContext,
        profile: u8,
        edit: MouseEdit,
        before: MouseValue,
        dry_run: bool,
    ) -> Result<MousePlan, String> {
        if profile > 7 {
            return Err(t!("mouse.error_profile_range", profile = profile).into_owned());
        }
        let (frame, expected) = build_frame(context, profile, &edit, &before)?;
        Ok(MousePlan {
            vendor_id: context.vendor_id,
            product_id: context.product_id,
            model: context.model.clone(),
            profile,
            field: edit.field,
            frame: frame.into_report(),
            before,
            expected,
            dry_run,
        })
    }

    /// The confirmation token. Only this method produces one, and [`execute`]
    /// accepts nothing else.
    pub fn confirm(self) -> ConfirmedMouse {
        Confirmed::new(self, ConfirmView::default())
    }

    pub fn frame_hex(&self) -> String {
        hex(&self.frame)
    }

    /// Opcode, arguments and checksum (first 14 bytes), for the compact line
    /// under the dialog title.
    pub fn header_hex(&self) -> String {
        hex(&self.frame[..14])
    }
}

/// Proof that the operator answered the confirmation dialog: the shared
/// generic token, not a mouse-local one.
pub type ConfirmedMouse = Confirmed<MousePlan>;

fn frame_result(frame: Result<Frame, ch585_codec::Error>) -> Result<Report, String> {
    frame
        .map(Frame::into_report)
        .map_err(|error| error.to_string())
}

fn sensor_error(context: &MouseContext, field: Field) -> String {
    t!(
        "mouse.error_sensor_missing",
        field = crate::mouse_page::mouse_field_name_pt(field),
        model = context.model
    )
    .into_owned()
}

/// Build the exact frame plus the value the read-back must show.
fn build_frame(
    context: &MouseContext,
    profile: u8,
    edit: &MouseEdit,
    _before: &MouseValue,
) -> Result<(Frame, MouseValue), String> {
    if edit.field.needs_sensor() && context.sensor.is_none() {
        return Err(sensor_error(context, edit.field));
    }
    let sensor = context.sensor.as_ref();
    match (edit.field, &edit.value) {
        (Field::Dpi, MouseValue::Dpi(block)) => {
            // A faixa/passo do registro+sensor é a primeira guarda: 11.050 DPI
            // num sensor de passo 100 é recusado aqui, não arredondado no fio.
            for slot in block.slots.iter().take(usize::from(block.count)) {
                if slot.x != 0 {
                    context
                        .dpi_setting
                        .validate(u32::from(slot.x))
                        .map_err(|error| error.to_string())?;
                }
                if slot.y != 0 && slot.y != slot.x {
                    context
                        .dpi_setting
                        .validate(u32::from(slot.y))
                        .map_err(|error| error.to_string())?;
                }
            }
            block
                .validate(Some(&context.dpi))
                .map_err(|e| e.to_string())?;
            let frame =
                dpi::set(profile, block, Some(&context.dpi)).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Dpi(*block)))
        }
        (Field::Polling, MouseValue::Polling(rate)) => {
            let frame =
                report_rate::set(*rate, context.rates).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Polling(*rate)))
        }
        (Field::KeyResponse, MouseValue::KeyResponse(mode)) => {
            let frame = performance::set_key_response(*mode).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::KeyResponse(*mode)))
        }
        (Field::MotionSync, MouseValue::Flag(on)) => {
            let frame = sensor::set_motion_sync(sensor, *on).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Flag(*on)))
        }
        (Field::LineCorrection, MouseValue::Flag(on)) => {
            let frame =
                sensor::set_line_correction(sensor, *on).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Flag(*on)))
        }
        (Field::Ripple, MouseValue::Flag(on)) => {
            let frame =
                sensor::set_ripple_control(sensor, *on).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Flag(*on)))
        }
        (Field::KillMode, MouseValue::Flag(on)) => {
            let profile = sensor.ok_or_else(|| sensor_error(context, Field::KillMode))?;
            if !profile.fps_20000 {
                return Err(t!("mouse.error_kill_mode", sensor = profile.name).into_owned());
            }
            let frame = sensor::set_kill_mode(*on).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Flag(*on)))
        }
        (Field::True8k, MouseValue::Flag(on)) => {
            let frame = performance::set_true_8k(*on).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Flag(*on)))
        }
        (Field::AngleTune, MouseValue::Angle(angle)) => {
            let profile = sensor.ok_or_else(|| sensor_error(context, Field::AngleTune))?;
            if !profile.angle_tune {
                return Err(if crate::debug::enabled() {
                    format!("angle tune: {} declara angleTune: false", profile.name)
                } else {
                    t!("mouse.error_angle_tune", sensor = profile.name).into_owned()
                });
            }
            let frame = sensor::set_angle_tune_in(*angle, ch585_codec::sensor::AngleRange::Super)
                .map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Angle(*angle)))
        }
        (Field::LiftOff, MouseValue::Byte(index)) => {
            let profile = sensor.ok_or_else(|| sensor_error(context, Field::LiftOff))?;
            let frame =
                sensor::set_lift_cutoff(profile, *index).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Byte(*index)))
        }
        (Field::Debounce, MouseValue::Byte(ms)) => {
            if *ms == 0 {
                return Err(t!("mouse.error_debounce_range").into_owned());
            }
            let frame = performance::set_debounce(*ms).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Byte(*ms)))
        }
        (Field::WheelRelease, MouseValue::Byte(ms)) => {
            if *ms == 0 {
                return Err(t!("mouse.error_wheel_range").into_owned());
            }
            let frame = performance::set_wheel_simulate(*ms).map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Byte(*ms)))
        }
        (Field::AlwaysFire, MouseValue::Byte(seconds)) => {
            if *seconds == 0 {
                return Err(t!("mouse.error_always_fire_range").into_owned());
            }
            let frame = performance::set_always_fire_seconds(*seconds)
                .map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Byte(*seconds)))
        }
        (Field::ReceiverLed, MouseValue::Led(led)) => {
            let frame = led.encode().map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Led(*led)))
        }
        (Field::Profile, MouseValue::Profile(onboard)) => {
            if *onboard > 7 {
                return Err(t!("mouse.error_profile_range", profile = onboard).into_owned());
            }
            let frame = Frame::command(Opcode::SetProfile, &[*onboard])
                .map_err(|error| error.to_string())?;
            Ok((frame, MouseValue::Profile(*onboard)))
        }
        _ => Err(t!(
            "mouse.error_field_mismatch",
            field = crate::mouse_page::mouse_field_name_pt(edit.field)
        )
        .into_owned()),
    }
}

/// `GET` frame for one field's before/read-back.
pub fn query_frame(field: Field, profile: u8) -> Result<[u8; REPORT_LEN], String> {
    let frame = match field {
        Field::Dpi => dpi::query(profile),
        Field::Polling => Ok(report_rate::query()),
        Field::KeyResponse => performance::query_byte(Opcode::GetKeyResponse),
        Field::MotionSync => sensor::query(Opcode::GetMotionSync),
        Field::AngleTune => sensor::query(Opcode::GetAngleTune),
        Field::AlwaysFire => performance::query_byte(Opcode::GetDowncount),
        Field::LiftOff => sensor::query(Opcode::GetLiftCutoff),
        Field::Debounce => performance::query_byte(Opcode::GetDebounce),
        Field::WheelRelease => performance::query_byte(Opcode::GetWheelReleaseTime),
        Field::LineCorrection => sensor::query(Opcode::GetLineCorrection),
        Field::Ripple => sensor::query(Opcode::GetRippleControl),
        Field::KillMode => sensor::query(Opcode::GetFps20000),
        Field::True8k => performance::get_true_8k(),
        Field::ReceiverLed => Ok(receiver_led::get_request()),
        Field::Profile => Frame::command(Opcode::GetProfile, &[]),
    };
    frame_result(frame)
}

/// Decode the answer to [`query_frame`].
pub fn parse_value(field: Field, report: &Report) -> Result<MouseValue, String> {
    let answer =
        |value: Result<MouseValue, ch585_codec::Error>| value.map_err(|error| error.to_string());
    match field {
        Field::Dpi => answer(dpi::parse(report).map(MouseValue::Dpi)),
        Field::Polling => answer(report_rate::parse(report).map(MouseValue::Polling)),
        Field::KeyResponse => {
            answer(performance::parse_key_response(report).map(MouseValue::KeyResponse))
        }
        Field::MotionSync => {
            answer(sensor::parse_bool(Opcode::GetMotionSync, report).map(MouseValue::Flag))
        }
        Field::AngleTune => answer(sensor::parse_angle(report).map(MouseValue::Angle)),
        Field::AlwaysFire => {
            answer(performance::parse_always_fire_seconds(report).map(MouseValue::Byte))
        }
        Field::LiftOff => answer(sensor::parse_lift_cutoff(report).map(MouseValue::Byte)),
        Field::Debounce => answer(performance::parse_debounce(report).map(MouseValue::Byte)),
        Field::WheelRelease => {
            answer(performance::parse_wheel_release(report).map(MouseValue::Byte))
        }
        Field::LineCorrection => {
            answer(sensor::parse_bool(Opcode::GetLineCorrection, report).map(MouseValue::Flag))
        }
        Field::Ripple => {
            answer(sensor::parse_bool(Opcode::GetRippleControl, report).map(MouseValue::Flag))
        }
        Field::KillMode => {
            answer(sensor::parse_bool(Opcode::GetFps20000, report).map(MouseValue::Flag))
        }
        Field::True8k => answer(performance::parse_true_8k(report).map(MouseValue::Flag)),
        Field::ReceiverLed => answer(ReceiverLed::decode(report).map(MouseValue::Led)),
        Field::Profile => {
            let frame = Frame::from_report(*report);
            frame
                .expect_opcode(Opcode::GetProfile)
                .map_err(|error| error.to_string())?;
            Ok(MouseValue::Profile(report[1]))
        }
    }
}

/// Does the read-back carry what the plan asked for?
///
/// DPI compares the active stages (X, which the vendor writes equal to Y); the
/// LED compares every field, including the preserved `option`.
pub fn matches(plan: &MousePlan, actual: &MouseValue) -> bool {
    match (&plan.expected, actual) {
        (MouseValue::Dpi(expected), MouseValue::Dpi(actual)) => {
            if expected.count != actual.count {
                return false;
            }
            (0..expected.count as usize).all(|index| {
                let want = expected.slots[index];
                let got = actual.slots[index];
                want.x == got.x && want.y == got.y
            })
        }
        (MouseValue::Led(expected), MouseValue::Led(actual)) => {
            expected.enabled == actual.enabled
                && expected.mode == actual.mode
                && expected.speed == actual.speed
                && expected.brightness == actual.brightness
                && expected.option == actual.option
                && expected.rgb == actual.rgb
        }
        (expected, actual) => expected == actual,
    }
}

/// What one write did: the shared verdict plus the values around it.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub before: Option<MouseValue>,
    pub read_back: Option<MouseValue>,
}

/// The narrow hardware slice a mouse write needs.
pub trait MouseIo {
    /// Send a `GET` and return the reply (echo included, so the caller can
    /// recognise "unsupported" instead of inventing a value).
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String>;

    /// Send one `SET` frame with the vendor cadence (10 ms before, 100 ms
    /// after). No reply is expected.
    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
}

fn read_field(io: &mut dyn MouseIo, field: Field, profile: u8) -> Result<MouseValue, String> {
    let request = query_frame(field, profile)?;
    let reply = io.read(&request)?;
    if reply == request {
        return Err(t!(
            "mouse.error_echo",
            opcode = format!("{:02x}", request[0]),
            field = crate::mouse_page::mouse_field_name_pt(field)
        )
        .into_owned());
    }
    parse_value(field, &reply)
}

impl<'io> WriteFlow<dyn MouseIo + 'io> for MousePlan {
    type Before = MouseValue;
    type ReadBack = MouseValue;
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, io: &mut (dyn MouseIo + 'io)) -> Result<MouseValue, String> {
        read_field(io, self.field, self.profile)
    }

    fn send_all(&self, io: &mut (dyn MouseIo + 'io)) -> Result<usize, (usize, String)> {
        io.write(&self.frame).map(|_| 1).map_err(|error| (0, error))
    }

    fn reread(&self, io: &mut (dyn MouseIo + 'io)) -> Result<MouseValue, String> {
        read_field(io, self.field, self.profile)
    }

    fn compare(&self, got: &MouseValue) -> Verdict<TextMismatch> {
        if matches(self, got) {
            Verdict::Landed
        } else {
            Verdict::Mismatch(TextMismatch {
                expected: self.expected.label(),
                got: got.label(),
            })
        }
    }

    fn simulated(&self) -> (Option<MouseValue>, Option<MouseValue>) {
        (Some(self.before.clone()), None)
    }
}

/// One write: before, one frame, read-back, comparison.
pub fn execute(io: &mut dyn MouseIo, accepted: &ConfirmedMouse) -> MouseOutcome {
    let plan = accepted.plan();
    let flow = writeflow::run(plan, io);
    MouseOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// Everything one "Ler do mouse" produced, field by field.
#[derive(Clone, Debug, Default)]
pub struct MouseSnapshot {
    pub dpi: Option<DpiBlock>,
    pub polling: Option<PollingRate>,
    pub key_response: Option<KeyResponse>,
    pub motion_sync: Option<bool>,
    pub angle_tune: Option<i8>,
    pub always_fire: Option<u8>,
    pub lift_off: Option<u8>,
    pub debounce: Option<u8>,
    pub wheel_release: Option<u8>,
    pub line_correction: Option<bool>,
    pub ripple: Option<bool>,
    pub kill_mode: Option<bool>,
    /// 8K real no 2.4 GHz (`0x0D`).
    pub true_8k: Option<bool>,
    pub receiver_led: Option<ReceiverLed>,
    pub profile: Option<u8>,
    /// Fields the board refused, so their write stays locked.
    pub refused: Vec<Field>,
    /// Fields the board refused, with the measured reason.
    pub unsupported: Vec<String>,
}

impl MouseSnapshot {
    /// Read all fifteen fields, one `GET` each. A field that answers with the
    /// request itself is recorded as unsupported and does not abort the pass.
    pub fn read(io: &mut dyn MouseIo, profile: u8) -> MouseSnapshot {
        let mut out = MouseSnapshot::default();
        for field in Field::ALL {
            match read_field(io, field, profile) {
                Ok(value) => out.set(field, value),
                Err(error) => {
                    out.refused.push(field);
                    out.unsupported.push(error);
                }
            }
        }
        out
    }

    fn set(&mut self, field: Field, value: MouseValue) {
        match (field, value) {
            (Field::Dpi, MouseValue::Dpi(block)) => self.dpi = Some(block),
            (Field::Polling, MouseValue::Polling(rate)) => self.polling = Some(rate),
            (Field::KeyResponse, MouseValue::KeyResponse(mode)) => self.key_response = Some(mode),
            (Field::MotionSync, MouseValue::Flag(on)) => self.motion_sync = Some(on),
            (Field::AngleTune, MouseValue::Angle(angle)) => self.angle_tune = Some(angle),
            (Field::AlwaysFire, MouseValue::Byte(seconds)) => self.always_fire = Some(seconds),
            (Field::LiftOff, MouseValue::Byte(index)) => self.lift_off = Some(index),
            (Field::Debounce, MouseValue::Byte(ms)) => self.debounce = Some(ms),
            (Field::WheelRelease, MouseValue::Byte(ms)) => self.wheel_release = Some(ms),
            (Field::LineCorrection, MouseValue::Flag(on)) => self.line_correction = Some(on),
            (Field::Ripple, MouseValue::Flag(on)) => self.ripple = Some(on),
            (Field::KillMode, MouseValue::Flag(on)) => self.kill_mode = Some(on),
            (Field::True8k, MouseValue::Flag(on)) => self.true_8k = Some(on),
            (Field::ReceiverLed, MouseValue::Led(led)) => self.receiver_led = Some(led),
            (Field::Profile, MouseValue::Profile(onboard)) => self.profile = Some(onboard),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(sensor: Option<SensorProfile>) -> MouseContext {
        MouseContext::new(
            0x3151,
            0x5047,
            "EPOMAKER EM5 PRO",
            40_000,
            &[125, 250, 500, 1_000, 2_000, 4_000, 8_000],
            sensor,
        )
    }

    fn dpi_before() -> MouseValue {
        MouseValue::Dpi(dpi_from_stages(&[800, 1600], 1, None).unwrap())
    }

    fn plan_of(edit: MouseEdit) -> Result<MousePlan, String> {
        MousePlan::prepare(
            &context(Some(SensorProfile::PAW3395)),
            0,
            edit,
            dpi_before(),
            false,
        )
    }

    fn plan_of_in(context: &MouseContext, edit: MouseEdit) -> Result<MousePlan, String> {
        MousePlan::prepare(context, 0, edit, dpi_before(), false)
    }

    #[test]
    fn a_dpi_edit_is_the_codec_frame_with_the_stages_at_8_and_24() {
        let block = dpi_from_stages(&[800, 1600, 3200], 0, None).unwrap();
        let plan = plan_of(MouseEdit {
            field: Field::Dpi,
            value: MouseValue::Dpi(block),
        })
        .expect("plano de DPI");
        assert_eq!(plan.frame[0], 0x10, "SET_SENSOR_DPI");
        assert_eq!(plan.frame[1], 0, "perfil 0");
        assert_eq!(plan.frame[2], 0, "slot atual");
        assert_eq!(plan.frame[3], 3, "três estágios");
        assert_eq!(u16::from_le_bytes([plan.frame[8], plan.frame[9]]), 800);
        assert_eq!(u16::from_le_bytes([plan.frame[10], plan.frame[11]]), 1600);
        assert_eq!(u16::from_le_bytes([plan.frame[12], plan.frame[13]]), 3200);
        // Y carries the same values, 16 bytes later.
        assert_eq!(u16::from_le_bytes([plan.frame[24], plan.frame[25]]), 800);
        let sum: u8 = plan.frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(plan.frame[7]), 0xFF);
    }

    #[test]
    fn widget_values_map_to_the_proven_byte_frames() {
        let polling = plan_of(MouseEdit {
            field: Field::Polling,
            value: MouseValue::Polling(PollingRate::Hz1000),
        })
        .unwrap();
        assert_eq!(&polling.frame[..2], &[0x08, 0x01]);

        let lift = plan_of(MouseEdit {
            field: Field::LiftOff,
            value: MouseValue::Byte(1),
        })
        .unwrap();
        assert_eq!(&lift.frame[..2], &[0x11, 0x01]);

        let angle = plan_of(MouseEdit {
            field: Field::AngleTune,
            value: MouseValue::Angle(-15),
        })
        .unwrap();
        assert_eq!(&angle.frame[..2], &[0x18, 0xF1], "complemento de dois");

        let fire = plan_of(MouseEdit {
            field: Field::AlwaysFire,
            value: MouseValue::Byte(120),
        })
        .unwrap();
        assert_eq!(&fire.frame[..2], &[0x0B, 120]);

        let profile = plan_of(MouseEdit {
            field: Field::Profile,
            value: MouseValue::Profile(2),
        })
        .unwrap();
        assert_eq!(&profile.frame[..2], &[0x02, 0x02]);
    }

    #[test]
    fn dpi_out_of_range_or_off_step_never_becomes_a_frame() {
        let block = dpi_from_stages(&[800, 12_025], 0, None).unwrap();
        let error = plan_of(MouseEdit {
            field: Field::Dpi,
            value: MouseValue::Dpi(block),
        })
        .expect_err("12 025 não é múltiplo do passo do sensor");
        assert!(error.contains("passo") || error.contains("step"), "{error}");

        let block = dpi_from_stages(&[40_050], 0, None).unwrap();
        let error = plan_of(MouseEdit {
            field: Field::Dpi,
            value: MouseValue::Dpi(block),
        })
        .expect_err("acima do teto de 40000");
        assert!(error.contains("faixa") || error.contains("40000") || error.contains("range"));
    }

    #[test]
    fn more_than_eight_stages_is_refused_by_the_helper() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let values = [800u16; 9];
        let error = dpi_from_stages(&values, 0, None).expect_err("9 estágios");
        assert!(error.contains("1 a 8"), "{error}");
    }

    #[test]
    fn polling_above_the_model_policy_is_refused() {
        let context = MouseContext::new(
            0x3151,
            0x5030,
            "EPOMAKER Click Lite",
            12_000,
            &[125, 250, 500, 1_000],
            Some(SensorProfile::PAW3311),
        );
        let error = MousePlan::prepare(
            &context,
            0,
            MouseEdit {
                field: Field::Polling,
                value: MouseValue::Polling(PollingRate::Hz8000),
            },
            MouseValue::Polling(PollingRate::Hz1000),
            false,
        )
        .expect_err("Click não tem 8K");
        assert!(error.contains("8000"), "{error}");

        let plan = MousePlan::prepare(
            &context,
            0,
            MouseEdit {
                field: Field::Polling,
                value: MouseValue::Polling(PollingRate::Hz1000),
            },
            MouseValue::Polling(PollingRate::Hz500),
            false,
        )
        .expect("1000 Hz está na política");
        assert_eq!(&plan.frame[..2], &[0x08, 0x01]);
    }

    #[test]
    fn indexes_out_of_range_are_refused_before_any_frame() {
        let error = plan_of(MouseEdit {
            field: Field::Profile,
            value: MouseValue::Profile(8),
        })
        .expect_err("perfil 8");
        assert!(error.contains("0..=7"), "{error}");

        let error = plan_of(MouseEdit {
            field: Field::AngleTune,
            value: MouseValue::Angle(91),
        })
        .expect_err("ângulo 91");
        assert!(!error.is_empty());

        let error = plan_of(MouseEdit {
            field: Field::LiftOff,
            value: MouseValue::Byte(2),
        })
        .expect_err("PAW3395 só tem índices 0 e 1");
        assert!(!error.is_empty());

        let error = plan_of(MouseEdit {
            field: Field::Debounce,
            value: MouseValue::Byte(0),
        })
        .expect_err("debounce 0");
        assert!(error.contains("1..=255"), "{error}");
    }

    #[test]
    fn a_sensor_dependent_field_without_a_declared_sensor_is_refused() {
        let context = context(None);
        let error = MousePlan::prepare(
            &context,
            0,
            MouseEdit {
                field: Field::MotionSync,
                value: MouseValue::Flag(true),
            },
            MouseValue::Flag(false),
            false,
        )
        .expect_err("sem sensor declarado");
        assert!(error.contains("sensor"), "{error}");
    }

    #[test]
    fn the_kill_mode_row_refuses_a_sensor_that_declares_no_20k() {
        let context = context(Some(SensorProfile::PAW3399));
        let error = MousePlan::prepare(
            &context,
            0,
            MouseEdit {
                field: Field::KillMode,
                value: MouseValue::Flag(true),
            },
            MouseValue::Flag(false),
            false,
        )
        .expect_err("PAW3399 não tem fps_20000");
        assert!(error.contains("fps20000"), "{error}");
    }

    /// Records frames and answers GETs from a mutable in-memory mouse.
    struct FakeMouse {
        sent: Vec<[u8; REPORT_LEN]>,
        reads: usize,
        dpi: DpiBlock,
        polling: PollingRate,
        debounce: u8,
        profile: u8,
    }

    impl FakeMouse {
        fn new() -> Self {
            Self {
                sent: Vec::new(),
                reads: 0,
                dpi: dpi_from_stages(&[800, 1600], 0, None).unwrap(),
                polling: PollingRate::Hz1000,
                debounce: 4,
                // A profile of 0 would make the reply byte-identical to the
                // bare GET, which the read path calls an echo; 2 is readable.
                profile: 2,
            }
        }
    }

    impl MouseIo for FakeMouse {
        fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
            self.reads += 1;
            let mut reply = *request;
            match request[0] {
                0x90 => reply = self.dpi.body_report(),
                0x88 => reply[1] = self.polling.code(),
                0x84 => reply[1] = self.debounce,
                0x82 => reply[1] = self.profile,
                other => {
                    return Err(format!(
                    "o mock não responde 0x{other:02x}; o teste só cobre os campos que ele modela"
                ))
                }
            }
            Ok(reply)
        }

        fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            match frame[0] {
                0x08 => {
                    self.polling = PollingRate::from_code(frame[1])
                        .ok_or_else(|| "código de polling inválido".to_string())?;
                }
                0x04 => self.debounce = frame[1],
                0x02 => self.profile = frame[1],
                0x10 => {
                    self.dpi = DpiBlock::from_body(&frame[8..]).map_err(|e| e.to_string())?;
                    self.dpi.current = frame[2];
                    self.dpi.count = frame[3];
                }
                other => return Err(format!("o mock recusa SET 0x{other:02x}")),
            }
            self.sent.push(*frame);
            Ok(())
        }
    }

    /// Helper the fake uses to render a DPI answer with the right header.
    trait BodyReport {
        fn body_report(&self) -> [u8; REPORT_LEN];
    }

    impl BodyReport for DpiBlock {
        fn body_report(&self) -> [u8; REPORT_LEN] {
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = 0x90;
            reply[2] = self.current;
            reply[3] = self.count;
            reply[8..].copy_from_slice(&self.body());
            reply
        }
    }

    fn debounce_plan(context: &MouseContext) -> MousePlan {
        MousePlan::prepare(
            context,
            0,
            MouseEdit {
                field: Field::Debounce,
                value: MouseValue::Byte(8),
            },
            MouseValue::Byte(4),
            false,
        )
        .unwrap()
    }

    #[test]
    fn a_bare_plan_sends_nothing_until_the_dialog_confirms_it() {
        let context = context(Some(SensorProfile::PAW3395));
        let plan = debounce_plan(&context);
        let mut io = FakeMouse::new();
        // The only door to `execute` is the confirmation token.
        let outcome = execute(&mut io, &plan.clone().confirm());
        assert_eq!(outcome.sent, 1);
        assert_eq!(io.sent.len(), 1);
        assert_eq!(outcome.verdict, Verdict::Landed);
    }

    #[test]
    fn dry_run_never_touches_the_device_and_sends_nothing() {
        let context = context(Some(SensorProfile::PAW3395));
        let mut plan = debounce_plan(&context);
        plan.dry_run = true;
        let mut io = FakeMouse::new();
        let outcome = execute(&mut io, &plan.clone().confirm());
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(outcome.sent, 0);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
        assert!(!plan.frame_hex().is_empty());
    }

    #[test]
    fn a_real_write_is_one_frame_and_the_read_back_compares_it() {
        let context = context(Some(SensorProfile::PAW3395));
        let plan = debounce_plan(&context);
        let mut io = FakeMouse::new();
        let outcome = execute(&mut io, &plan.confirm());
        assert_eq!(io.sent.len(), 1, "um frame só");
        assert_eq!(io.sent[0][0], 0x04);
        assert_eq!(outcome.before, Some(MouseValue::Byte(4)));
        assert_eq!(outcome.read_back, Some(MouseValue::Byte(8)));
        assert_eq!(outcome.verdict, Verdict::Landed);
    }

    #[test]
    fn a_stubborn_field_is_a_loud_mismatch() {
        struct Stubborn(FakeMouse);
        impl MouseIo for Stubborn {
            fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
                self.0.read(request)
            }
            fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
        }
        let context = context(Some(SensorProfile::PAW3395));
        let plan = debounce_plan(&context);
        let mut io = Stubborn(FakeMouse::new());
        let outcome = execute(&mut io, &plan.confirm());
        assert!(matches!(outcome.verdict, Verdict::Mismatch(_)));
        assert_eq!(outcome.sent, 1);
    }

    #[test]
    fn an_echoed_get_is_reported_unsupported_and_sends_nothing() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        struct Echo(FakeMouse);
        impl MouseIo for Echo {
            fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
                Ok(*request)
            }
            fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                self.0.write(frame)
            }
        }
        let context = context(Some(SensorProfile::PAW3395));
        let plan = debounce_plan(&context);
        let mut io = Echo(FakeMouse::new());
        let outcome = execute(&mut io, &plan.confirm());
        assert_eq!(outcome.sent, 0);
        assert_eq!(io.0.sent.len(), 0);
        match outcome.verdict {
            Verdict::Failed(error) => assert!(error.contains("eco"), "{error}"),
            other => panic!("esperava Failed, veio {other:?}"),
        }
    }

    #[test]
    fn the_led_frame_preserves_the_fields_the_ui_did_not_touch() {
        let before = ReceiverLed {
            enabled: true,
            mode: 2,
            speed: 3,
            brightness: 4,
            option: 7,
            rgb: [0x11, 0x22, 0x33],
        };
        let mut updated = before;
        updated.enabled = false;
        let plan = plan_of(MouseEdit {
            field: Field::ReceiverLed,
            value: MouseValue::Led(updated),
        })
        .unwrap();
        assert_eq!(plan.frame[0], 0x19);
        assert_eq!(plan.frame[8], 1, "enabled=false vira 1");
        assert_eq!(&plan.frame[9..14], &[2, 3, 4, 7, 0x11]);
    }

    #[test]
    fn the_snapshot_reads_only_what_the_mock_answers() {
        let mut io = FakeMouse::new();
        let snapshot = MouseSnapshot::read(&mut io, 0);
        assert_eq!(snapshot.debounce, Some(4));
        assert_eq!(snapshot.polling, Some(PollingRate::Hz1000));
        assert_eq!(snapshot.profile, Some(2));
        assert!(snapshot.dpi.is_some());
        assert_eq!(snapshot.unsupported.len(), 11, "os campos fora do mock");
        assert_eq!(snapshot.refused.len(), 11);
        assert!(
            !snapshot.refused.contains(&Field::Profile),
            "perfil respondeu"
        );
    }

    #[test]
    fn the_wheel_emulation_is_the_1_to_255_ms_codec_frame() {
        let plan = plan_of(MouseEdit {
            field: Field::WheelRelease,
            value: MouseValue::Byte(37),
        })
        .expect("37 ms entra");
        assert_eq!(&plan.frame[..2], &[0x05, 37]);
        // O slider começa em 1: 0 é recusado antes de montar frame.
        let error = plan_of(MouseEdit {
            field: Field::WheelRelease,
            value: MouseValue::Byte(0),
        })
        .expect_err("0 ms recusado");
        assert!(error.contains("1..=255"), "{error}");
        assert!(ch585_codec::performance::set_wheel_simulate(0).is_err());
        assert_eq!(
            &ch585_codec::performance::set_wheel_simulate(1)
                .unwrap()
                .report()[..2],
            &[0x05, 1]
        );
    }

    #[test]
    fn the_angle_window_is_validation_only_and_both_windows_send_the_same_byte() {
        use ch585_codec::sensor::AngleRange;
        // ±45 e ±90 chegam ao mesmo `[0x18, byte]`: o "super mode" não inventa
        // opcode, só muda a janela do mostrador.
        for angle in [-45i8, -5, 0, 30, 45] {
            let standard = ch585_codec::sensor::set_angle_tune_in(angle, AngleRange::Standard)
                .unwrap()
                .into_report();
            let super_mode = ch585_codec::sensor::set_angle_tune_in(angle, AngleRange::Super)
                .unwrap()
                .into_report();
            assert_eq!(standard, super_mode);
            assert_eq!(&standard[..2], &[0x18, angle as u8]);
        }
        assert_eq!(
            ch585_codec::sensor::set_angle_tune_reset()
                .unwrap()
                .into_report()[..2],
            [0x18, 0x00]
        );
        assert!(ch585_codec::sensor::set_angle_tune_in(60, AngleRange::Standard).is_err());
        assert!(ch585_codec::sensor::set_angle_tune_in(60, AngleRange::Super).is_ok());
        assert!(ch585_codec::sensor::set_angle_tune_in(91, AngleRange::Super).is_err());
    }

    #[test]
    fn a_dpi_value_off_the_sensor_step_is_refused_before_the_frame() {
        // O registro do EM5 PRO declara teto 40 000; PAW3395 usa passo 50 até
        // 26 000 e 100 acima. 25 950 passa; 26 050 não.
        let context = context(Some(SensorProfile::PAW3395));
        let ok = plan_of_in(
            &context,
            MouseEdit {
                field: Field::Dpi,
                value: MouseValue::Dpi(dpi_from_stages(&[25_950], 0, None).unwrap()),
            },
        );
        assert!(ok.is_ok(), "{ok:?}");
        let refused = plan_of_in(
            &context,
            MouseEdit {
                field: Field::Dpi,
                value: MouseValue::Dpi(dpi_from_stages(&[26_050], 0, None).unwrap()),
            },
        )
        .expect_err("26 050 não é múltiplo de 100");
        assert!(
            refused.contains("step") || refused.contains("passo"),
            "{refused}"
        );
    }

    #[test]
    fn the_dpi_scope_carries_the_record_and_accepts_step_ranges() {
        let context = MouseContext::new(
            0x3151,
            0x503A,
            "EPOMAKER Click Lite",
            12_000,
            &[125, 250, 500, 1_000],
            Some(SensorProfile::PAW3311),
        )
        .with_dpi_record(100, 50);
        let scope = context.dpi_scope();
        assert_eq!(scope.min(), 100);
        assert_eq!(scope.max(), 12_000);
        assert!(scope.step_from_record);
        // Um `dpiStepRanges` do modelo vence dentro do balde, inclusive o
        // passo que o sensor sozinho não daria em 8 000 DPI.
        let ranged = context
            .with_dpi_ranges(vec![DpiStepRange {
                min: 100,
                max: 10_000,
                step: 10,
            }])
            .expect("balde válido");
        let scope = ranged.dpi_scope();
        assert_eq!(scope.ranges_declared, 1);
        assert_eq!(scope.step_for(8_000), 10);
        assert!(scope.validate(8_010).is_ok());
        assert!(scope.validate(8_015).is_err());
    }
}
