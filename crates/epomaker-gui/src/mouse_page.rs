//! The Mouse screen: fourteen CH585 settings, one GET/SET each.

use crate::mouse_diagram::{self, ButtonTarget, MouseDiagramModel, MousePart, PressWizard};
#[allow(unused_imports)]
use crate::prelude::*;
use rust_i18n::t;

/// The fourteen mouse values, both as read ("loaded") and as being edited
/// ("draft"). A plan is only built when `loaded` exists, so an edit can never
/// pretend a value came from the board.
#[derive(Clone, Debug)]
pub(crate) struct MouseValues {
    pub(crate) dpi: DpiBlock,
    pub(crate) polling: PollingRate,
    pub(crate) key_response: KeyResponse,
    pub(crate) motion_sync: bool,
    pub(crate) angle_tune: i8,
    pub(crate) always_fire: u8,
    pub(crate) lift_off: u8,
    pub(crate) debounce: u8,
    pub(crate) wheel_release: u8,
    pub(crate) line_correction: bool,
    pub(crate) ripple: bool,
    pub(crate) kill_mode: bool,
    /// 8K real no 2.4 GHz (0x0D/0x8D), o toggle de desempenho máximo.
    pub(crate) true_8k: bool,
    pub(crate) led: ReceiverLed,
    pub(crate) onboard_profile: u8,
}

impl MouseValues {
    /// A local example, used by `--demo`/fixtures only and always labelled as
    /// such in the UI.
    pub(crate) fn fixture() -> MouseValues {
        let mut dpi = DpiBlock::new();
        dpi.count = 4;
        dpi.current = 1;
        for (index, value) in [800u16, 1600, 3200, 6400].iter().enumerate() {
            dpi.slots[index] = DpiSlot::symmetric(*value, DPI_PALETTE[index]);
        }
        MouseValues {
            dpi,
            polling: PollingRate::Hz8000,
            key_response: KeyResponse::Extreme,
            motion_sync: true,
            angle_tune: -5,
            always_fire: 120,
            lift_off: 1,
            debounce: 4,
            wheel_release: 120,
            line_correction: true,
            ripple: false,
            kill_mode: false,
            true_8k: false,
            led: ReceiverLed {
                enabled: true,
                mode: 2,
                speed: 2,
                brightness: 3,
                option: 0,
                rgb: [0x7f, 0xb2, 0xff],
            },
            onboard_profile: 1,
        }
    }

    /// A neutral draft used before any read: never the demo fixture. The
    /// editable values start at the codec's empty defaults and the write
    /// buttons stay locked until a real read answers each field.
    pub(crate) fn unread() -> MouseValues {
        MouseValues {
            dpi: DpiBlock::new(),
            polling: PollingRate::Hz1000,
            key_response: KeyResponse::Stable,
            motion_sync: false,
            angle_tune: 0,
            always_fire: 0,
            lift_off: 0,
            debounce: 0,
            wheel_release: 0,
            line_correction: false,
            ripple: false,
            kill_mode: false,
            true_8k: false,
            led: ReceiverLed {
                enabled: false,
                mode: 0,
                speed: 0,
                brightness: 0,
                option: 0,
                rgb: [0, 0, 0],
            },
            onboard_profile: 0,
        }
    }

    /// The fixture as a snapshot: every field `Some`, so the demo path can be
    /// labelled "exemplo local" without pretending it was measured.
    pub(crate) fn to_snapshot(&self) -> MouseSnapshot {
        MouseSnapshot {
            dpi: Some(self.dpi),
            polling: Some(self.polling),
            key_response: Some(self.key_response),
            motion_sync: Some(self.motion_sync),
            angle_tune: Some(self.angle_tune),
            always_fire: Some(self.always_fire),
            lift_off: Some(self.lift_off),
            debounce: Some(self.debounce),
            wheel_release: Some(self.wheel_release),
            line_correction: Some(self.line_correction),
            ripple: Some(self.ripple),
            kill_mode: Some(self.kill_mode),
            true_8k: Some(self.true_8k),
            receiver_led: Some(self.led),
            profile: Some(self.onboard_profile),
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// Merge only the fields the board answered into the editable draft, so a
    /// refused field keeps what the operator had, never a fixture value.
    pub(crate) fn apply_snapshot(&mut self, snapshot: &MouseSnapshot) {
        if let Some(value) = snapshot.dpi {
            self.dpi = value;
        }
        if let Some(value) = snapshot.polling {
            self.polling = value;
        }
        if let Some(value) = snapshot.key_response {
            self.key_response = value;
        }
        if let Some(value) = snapshot.motion_sync {
            self.motion_sync = value;
        }
        if let Some(value) = snapshot.angle_tune {
            self.angle_tune = value;
        }
        if let Some(value) = snapshot.always_fire {
            self.always_fire = value;
        }
        if let Some(value) = snapshot.lift_off {
            self.lift_off = value;
        }
        if let Some(value) = snapshot.debounce {
            self.debounce = value;
        }
        if let Some(value) = snapshot.wheel_release {
            self.wheel_release = value;
        }
        if let Some(value) = snapshot.line_correction {
            self.line_correction = value;
        }
        if let Some(value) = snapshot.ripple {
            self.ripple = value;
        }
        if let Some(value) = snapshot.kill_mode {
            self.kill_mode = value;
        }
        if let Some(value) = snapshot.true_8k {
            self.true_8k = value;
        }
        if let Some(value) = snapshot.receiver_led {
            self.led = value;
        }
        if let Some(value) = snapshot.profile {
            self.onboard_profile = value;
        }
    }

    pub(crate) fn stage_count(&self) -> usize {
        self.dpi.count as usize
    }

    pub(crate) fn add_stage(&mut self) {
        if self.stage_count() >= DPI_SLOTS {
            return;
        }
        let index = self.stage_count();
        let last = self.dpi.slots[index.saturating_sub(1)].x.max(800);
        self.dpi.slots[index] =
            DpiSlot::symmetric(last.saturating_add(800).min(40_000), DPI_PALETTE[index]);
        self.dpi.count += 1;
    }

    pub(crate) fn remove_stage(&mut self) {
        if self.stage_count() <= 1 {
            return;
        }
        let index = self.stage_count() - 1;
        self.dpi.slots[index] = DpiSlot::default();
        self.dpi.count -= 1;
        if self.dpi.current >= self.dpi.count {
            self.dpi.current = self.dpi.count - 1;
        }
    }

    pub(crate) fn before(&self, field: Field) -> MouseValue {
        match field {
            Field::Dpi => MouseValue::Dpi(self.dpi),
            Field::Polling => MouseValue::Polling(self.polling),
            Field::KeyResponse => MouseValue::KeyResponse(self.key_response),
            Field::MotionSync => MouseValue::Flag(self.motion_sync),
            Field::AngleTune => MouseValue::Angle(self.angle_tune),
            Field::AlwaysFire => MouseValue::Byte(self.always_fire),
            Field::LiftOff => MouseValue::Byte(self.lift_off),
            Field::Debounce => MouseValue::Byte(self.debounce),
            Field::WheelRelease => MouseValue::Byte(self.wheel_release),
            Field::LineCorrection => MouseValue::Flag(self.line_correction),
            Field::Ripple => MouseValue::Flag(self.ripple),
            Field::KillMode => MouseValue::Flag(self.kill_mode),
            Field::True8k => MouseValue::Flag(self.true_8k),
            Field::ReceiverLed => MouseValue::Led(self.led),
            Field::Profile => MouseValue::Profile(self.onboard_profile),
        }
    }

    pub(crate) fn draft(&self, field: Field) -> MouseValue {
        self.before(field)
    }

    /// Apply a confirmed read-back to the model, so the panel shows what the
    /// board says after a landed write.
    pub(crate) fn set_value(&mut self, field: Field, value: &MouseValue) {
        match (field, value) {
            (Field::Dpi, MouseValue::Dpi(block)) => self.dpi = *block,
            (Field::Polling, MouseValue::Polling(rate)) => self.polling = *rate,
            (Field::KeyResponse, MouseValue::KeyResponse(mode)) => self.key_response = *mode,
            (Field::MotionSync, MouseValue::Flag(on)) => self.motion_sync = *on,
            (Field::AngleTune, MouseValue::Angle(angle)) => self.angle_tune = *angle,
            (Field::AlwaysFire, MouseValue::Byte(bytes)) => self.always_fire = *bytes,
            (Field::LiftOff, MouseValue::Byte(bytes)) => self.lift_off = *bytes,
            (Field::Debounce, MouseValue::Byte(bytes)) => self.debounce = *bytes,
            (Field::WheelRelease, MouseValue::Byte(bytes)) => self.wheel_release = *bytes,
            (Field::LineCorrection, MouseValue::Flag(on)) => self.line_correction = *on,
            (Field::Ripple, MouseValue::Flag(on)) => self.ripple = *on,
            (Field::KillMode, MouseValue::Flag(on)) => self.kill_mode = *on,
            (Field::True8k, MouseValue::Flag(on)) => self.true_8k = *on,
            (Field::ReceiverLed, MouseValue::Led(led)) => self.led = *led,
            (Field::Profile, MouseValue::Profile(profile)) => self.onboard_profile = *profile,
            _ => {}
        }
    }
}

use ch585_codec::sensor::AngleRange;

pub(crate) struct MouseView {
    /// One `Option` per field: only a field the board really answered is
    /// `Some`. A refused field stays `None` and its "antes" reads "—".
    pub(crate) loaded: MouseSnapshot,
    pub(crate) draft: MouseValues,
    pub(crate) source: Source,
    pub(crate) sensor: Option<SensorProfile>,
    /// The angle dial's window: `Standard` (±45) or `Super` (±90). This is UI
    /// only — both send the same `0x18` byte; the codec has no super-mode byte.
    pub(crate) angle_window: AngleRange,
    /// Fields the last read refused; their write stays locked.
    pub(crate) refused: Vec<Field>,
    pub(crate) unsupported: Vec<String>,
}

/// PT-BR label of the angle window.
pub(crate) fn angle_window_label(range: AngleRange) -> String {
    match range {
        AngleRange::Standard => t!("mouse.angle_window.standard").into_owned(),
        AngleRange::Super => t!("mouse.angle_window.super").into_owned(),
    }
}

/// Clamp an angle into a window before it can be written.
pub(crate) fn clamp_angle(range: AngleRange, angle: i8) -> i8 {
    let (min, max) = range.bounds();
    angle.clamp(min, max)
}

/// PT-BR name for a mouse field: the technical term stays in parentheses on
/// the first occurrence, and no row keeps the English-only label.
pub(crate) fn mouse_field_name_pt(field: Field) -> String {
    match field {
        Field::Dpi => t!("mouse.field.dpi").into_owned(),
        Field::Polling => t!("mouse.field.polling").into_owned(),
        Field::KeyResponse => t!("mouse.field.key_response").into_owned(),
        Field::MotionSync => t!("mouse.field.motion_sync").into_owned(),
        Field::AngleTune => t!("mouse.field.angle_tune").into_owned(),
        Field::AlwaysFire => t!("mouse.field.always_fire").into_owned(),
        Field::LiftOff => t!("mouse.field.lift_off").into_owned(),
        Field::Debounce => t!("mouse.field.debounce").into_owned(),
        Field::WheelRelease => t!("mouse.field.wheel_release").into_owned(),
        Field::LineCorrection => t!("mouse.field.line_correction").into_owned(),
        Field::Ripple => t!("mouse.field.ripple").into_owned(),
        Field::KillMode => t!("mouse.field.kill_mode").into_owned(),
        Field::True8k => t!("mouse.field.true_8k").into_owned(),
        Field::ReceiverLed => t!("mouse.field.receiver_led").into_owned(),
        Field::Profile => t!("mouse.field.profile").into_owned(),
    }
}

/// The seven rows of the sensor panel, in the pointer screen's order. This is
/// the set the vendor groups under 指针设置: DPI stages, polling, motion sync,
/// lift-off, debounce, line correction and ripple. The remaining editable
/// groups (performance and receiver LED) stay out so a panel never repeats a
/// row and every one of the fifteen fields appears exactly once.
pub(crate) const SENSOR_FIELDS: [Field; 7] = [
    Field::Dpi,
    Field::Polling,
    Field::MotionSync,
    Field::LiftOff,
    Field::Debounce,
    Field::LineCorrection,
    Field::Ripple,
];

/// The seven rows of the performance panel: key response, angle tune, always
/// fire, wheel release, kill mode, the 8K real toggle and the onboard profile.
///
/// The panel paints its rows one by one (each one has its own widget), so the
/// list is the partition oracle the tests hold them to, not a second source of
/// rows the UI could drift from.
#[cfg(test)]
pub(crate) const PERFORMANCE_FIELDS: [Field; 7] = [
    Field::KeyResponse,
    Field::AngleTune,
    Field::AlwaysFire,
    Field::WheelRelease,
    Field::KillMode,
    Field::True8k,
    Field::Profile,
];

/// How many DPI stages the model/board declared on the last read.
///
/// The count is byte 3 of the `GET_SENSOR_DPI` block (`t[3] = SA(e.dpiMax, 1,
/// 8)`, `re/vendor/bundle.pretty.js:74874`): the panel shows the number the
/// device itself reported, not a constant of this GUI.
pub(crate) fn declared_stage_count(view: &MouseView) -> Option<u8> {
    match view.before(Field::Dpi) {
        Some(MouseValue::Dpi(block)) => Some(block.count),
        _ => None,
    }
}

/// One line under the DPI editor: the stage count read from the board, or the
/// honest "not read" when the field was refused.
pub(crate) fn stage_count_label(view: &MouseView) -> String {
    match declared_stage_count(view) {
        Some(count) => {
            if crate::debug::enabled() {
                format!("estágios do modelo: {count} de 8 (byte 3 do bloco lido)")
            } else {
                t!("mouse.stage_count", count = count).into_owned()
            }
        }
        None => t!("mouse.stage_count_unread").into_owned(),
    }
}

/// Um campo que o "restaurar padrão" deixa como está, com o motivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensorRestoreKept {
    pub field: Field,
    pub reason: String,
}

/// O que "restaurar padrão do sensor" fez, em rascunho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensorRestore {
    /// Campos que voltaram ao padrão documentado.
    pub reset: Vec<Field>,
    /// Campos que ficaram como estavam, com o motivo — nunca um valor
    /// inventado no lugar de um default que o registro não publica.
    pub kept: Vec<SensorRestoreKept>,
}

/// Por que um campo do painel do sensor não tem padrão restaurável.
pub fn sensor_restore_kept_reason(field: Field) -> String {
    match field {
        Field::Dpi => t!("mouse.restore_kept.dpi_default_not_published").into_owned(),
        Field::Polling => t!("mouse.restore_kept.polling").into_owned(),
        Field::MotionSync => t!("mouse.restore_kept.motion_sync").into_owned(),
        Field::LiftOff => t!("mouse.restore_kept.lift_off").into_owned(),
        Field::Debounce => t!("mouse.restore_kept.debounce").into_owned(),
        Field::LineCorrection => t!("mouse.restore_kept.line_correction").into_owned(),
        Field::Ripple => t!("mouse.restore_kept.ripple").into_owned(),
        _ => t!("mouse.restore_kept.not_sensor").into_owned(),
    }
}

impl MouseView {
    /// Restaura o padrão do sensor para o que o fornecedor documenta.
    ///
    /// O bundle só tem dois resets sem opcode próprio: o botão 重置 da página
    /// de ângulo (grava 0 pelo `0x18`, `sensor.rs` §reset) e o 重置所有DPI, que
    /// reescreve a lista com o `defaultDPI` do modelo — dado que o registro
    /// deste par não publica. Então o único campo que volta é o ângulo, e os
    /// demais aparecem como "mantidos" com o motivo, em vez de receberem um
    /// default inventado. Tudo é rascunho: quem escreve é o `write_cell` de
    /// cada campo, com a confirmação de sempre.
    pub fn restore_sensor_defaults(&mut self) -> SensorRestore {
        self.draft.angle_tune = 0;
        self.angle_window = AngleRange::Standard;
        let kept = SENSOR_FIELDS
            .iter()
            .map(|field| SensorRestoreKept {
                field: *field,
                reason: sensor_restore_kept_reason(*field),
            })
            .collect();
        SensorRestore {
            reset: vec![Field::AngleTune],
            kept,
        }
    }
}

/// A linha que a página mostra depois do reset: o que voltou e o que ficou.
pub fn sensor_restore_line(restore: &SensorRestore) -> String {
    let reset: Vec<String> = restore
        .reset
        .iter()
        .map(|field| mouse_field_name_pt(*field))
        .collect();
    t!(
        "mouse.restore_line",
        reset = reset.join(", "),
        count = restore.kept.len()
    )
    .into_owned()
}

/// The value a snapshot holds for one field, or `None` when the board did not
/// answer it.
pub(crate) fn snapshot_value(snapshot: &MouseSnapshot, field: Field) -> Option<MouseValue> {
    match field {
        Field::Dpi => snapshot.dpi.map(MouseValue::Dpi),
        Field::Polling => snapshot.polling.map(MouseValue::Polling),
        Field::KeyResponse => snapshot.key_response.map(MouseValue::KeyResponse),
        Field::MotionSync => snapshot.motion_sync.map(MouseValue::Flag),
        Field::AngleTune => snapshot.angle_tune.map(MouseValue::Angle),
        Field::AlwaysFire => snapshot.always_fire.map(MouseValue::Byte),
        Field::LiftOff => snapshot.lift_off.map(MouseValue::Byte),
        Field::Debounce => snapshot.debounce.map(MouseValue::Byte),
        Field::WheelRelease => snapshot.wheel_release.map(MouseValue::Byte),
        Field::LineCorrection => snapshot.line_correction.map(MouseValue::Flag),
        Field::Ripple => snapshot.ripple.map(MouseValue::Flag),
        Field::KillMode => snapshot.kill_mode.map(MouseValue::Flag),
        Field::True8k => snapshot.true_8k.map(MouseValue::Flag),
        Field::ReceiverLed => snapshot.receiver_led.map(MouseValue::Led),
        Field::Profile => snapshot.profile.map(MouseValue::Profile),
    }
}

/// Write a single confirmed read-back value into a snapshot, so a landed write
/// updates only the field it touched.
pub(crate) fn set_snapshot_value(snapshot: &mut MouseSnapshot, field: Field, value: &MouseValue) {
    match (field, value) {
        (Field::Dpi, MouseValue::Dpi(block)) => snapshot.dpi = Some(*block),
        (Field::Polling, MouseValue::Polling(rate)) => snapshot.polling = Some(*rate),
        (Field::KeyResponse, MouseValue::KeyResponse(mode)) => snapshot.key_response = Some(*mode),
        (Field::MotionSync, MouseValue::Flag(on)) => snapshot.motion_sync = Some(*on),
        (Field::AngleTune, MouseValue::Angle(angle)) => snapshot.angle_tune = Some(*angle),
        (Field::AlwaysFire, MouseValue::Byte(bytes)) => snapshot.always_fire = Some(*bytes),
        (Field::LiftOff, MouseValue::Byte(bytes)) => snapshot.lift_off = Some(*bytes),
        (Field::Debounce, MouseValue::Byte(bytes)) => snapshot.debounce = Some(*bytes),
        (Field::WheelRelease, MouseValue::Byte(bytes)) => snapshot.wheel_release = Some(*bytes),
        (Field::LineCorrection, MouseValue::Flag(on)) => snapshot.line_correction = Some(*on),
        (Field::Ripple, MouseValue::Flag(on)) => snapshot.ripple = Some(*on),
        (Field::KillMode, MouseValue::Flag(on)) => snapshot.kill_mode = Some(*on),
        (Field::True8k, MouseValue::Flag(on)) => snapshot.true_8k = Some(*on),
        (Field::ReceiverLed, MouseValue::Led(led)) => snapshot.receiver_led = Some(*led),
        (Field::Profile, MouseValue::Profile(profile)) => snapshot.profile = Some(*profile),
        _ => {}
    }
}

impl MouseView {
    pub(crate) fn empty() -> MouseView {
        MouseView {
            loaded: MouseSnapshot::default(),
            draft: MouseValues::unread(),
            source: Source::Device,
            sensor: None,
            angle_window: AngleRange::Standard,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    pub(crate) fn fixture(sensor: Option<SensorProfile>) -> MouseView {
        let values = MouseValues::fixture();
        MouseView {
            loaded: values.to_snapshot(),
            draft: values,
            source: Source::Capture,
            sensor,
            angle_window: AngleRange::Standard,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// The "antes" for one field, or `None` when it was never read.
    pub(crate) fn before(&self, field: Field) -> Option<MouseValue> {
        snapshot_value(&self.loaded, field)
    }

    /// `true` once at least one field came from a read.
    pub(crate) fn read_any(&self) -> bool {
        Field::ALL.iter().any(|field| self.before(*field).is_some())
    }
}

/// The "antes" text for a mouse field, from the per-field snapshot. A field the
/// board never answered reads "—"; a demo fixture says so.
pub(crate) fn mouse_before_text(view: &MouseView, field: Field) -> String {
    match view.before(field) {
        Some(value) => value.label(),
        None => "—".to_string(),
    }
}

/// A field's write stays locked until that exact field was read.
pub(crate) fn mouse_write_allowed(view: &MouseView, field: Field, base_enabled: bool) -> bool {
    base_enabled && view.before(field).is_some() && !view.refused.contains(&field)
}

/// A mouse row's name plus the value it had when read, on one compact line so
/// the whole fourteen-row table fits the window.
pub(crate) fn field_label(ui: &mut egui::Ui, title: String, view: &MouseView, field: Field) {
    let before = mouse_before_text(view, field);
    // A fixture é um estado da tela (a tarja do topo), não um carimbo em cada
    // campo: com o gate limpo a linha mostra só o nome e o valor lido.
    let text = if crate::debug::enabled() {
        let tag = if view.source == Source::Capture {
            t!("device.local_example").into_owned()
        } else if view.before(field).is_some() {
            t!("common.read_from_board").into_owned()
        } else {
            t!("common.not_read").into_owned()
        };
        t!(
            "mouse.field_label_before_tag",
            title = title,
            before = before,
            tag = tag
        )
        .into_owned()
    } else if view.before(field).is_some() {
        t!("mouse.field_label_before", title = title, before = before).into_owned()
    } else {
        title
    };
    ui.label(RichText::new(text).small().strong());
}

pub(crate) fn write_cell(
    ui: &mut egui::Ui,
    view: &MouseView,
    field: Field,
    enabled: bool,
    dry: bool,
    action: &mut Option<Field>,
) {
    let enabled = mouse_write_allowed(view, field, enabled);
    let label = if dry {
        t!("mouse.write_simulate").into_owned()
    } else {
        t!("mouse.write_write").into_owned()
    };
    let hover = if view.before(field).is_none() {
        t!("mouse.write_hover_unread").into_owned()
    } else if dry {
        t!("mouse.write_hover_dry").into_owned()
    } else {
        t!("mouse.write_hover_write").into_owned()
    };
    // A minimum width keeps "Simular" whole in the write column; the old
    // label ended in an ellipsis and the button clipped it to "Simu…".
    // A coluna de ação é a última do grid: o botão encosta na borda direita e
    // o espaço restante é preenchido à esquerda, então a faixa zebrada e o
    // botão chegam à borda interna (24 px) em vez de parar na largura do
    // conteúdo.
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let response = ui
            .add_enabled(
                enabled,
                egui::Button::new(label).min_size(Vec2::new(88.0, 24.0)),
            )
            .on_disabled_hover_text(hover);
        if response.clicked() {
            *action = Some(field);
        }
        fill_last_cell(ui);
    });
}

/// Stretch a grid's last cell to the card edge, so the zebra band and the
/// action column reach the inner border instead of the content width.
pub(crate) fn fill_last_cell(ui: &mut egui::Ui) {
    let rest = ui.available_width();
    if rest > 0.0 {
        ui.allocate_space(Vec2::new(rest, 0.0));
    }
}

pub(crate) fn checkbox(
    ui: &mut egui::Ui,
    enabled: bool,
    value: &mut bool,
    text: &str,
) -> egui::Response {
    ui.add_enabled(enabled, egui::Checkbox::new(value, text))
}

/// Geometry of one mouse progress row: the label above the track, the mint
/// fill inside it. Both progress bars (the wizard card and the live magnetic
/// test) are drawn from this, so they share the same height and radius and no
/// text lands on the track — the old `ProgressBar` text sat white over mint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProgressGeometry {
    pub label: Rect,
    pub track: Rect,
    pub fill: Rect,
}

/// Split `area` into the label band and the track below it.
pub(crate) fn progress_geometry(area: Rect, fraction: f32) -> ProgressGeometry {
    const LABEL_HEIGHT: f32 = 16.0;
    const TRACK_HEIGHT: f32 = 10.0;
    const GAP: f32 = 4.0;
    let label = Rect::from_min_size(area.min, Vec2::new(area.width(), LABEL_HEIGHT));
    let track = Rect::from_min_size(
        label.left_bottom() + Vec2::new(0.0, GAP),
        Vec2::new(area.width(), TRACK_HEIGHT),
    );
    let filled = track.width() * fraction.clamp(0.0, 1.0);
    let fill = Rect::from_min_size(track.min, Vec2::new(filled, track.height()));
    ProgressGeometry { label, track, fill }
}

/// One progress row with the dark label outside the mint track.
pub(crate) fn mouse_progress_bar(ui: &mut egui::Ui, theme: &Theme, fraction: f32, label: &str) {
    let p = theme.palette;
    let area_height = 16.0 + 4.0 + 10.0;
    let (area, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), area_height), Sense::hover());
    let geometry = progress_geometry(area, fraction);
    ui.painter().text(
        geometry.label.left_center(),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(theme.type_scale.small),
        p.text,
    );
    let radius = CornerRadius::same((geometry.track.height() * 0.5) as u8);
    ui.painter()
        .rect_filled(geometry.track, radius, p.surface_sunken);
    if geometry.fill.width() > 0.5 {
        ui.painter().rect_filled(geometry.fill, radius, p.accent);
    }
}

pub(crate) fn mouse_outcome_ui(
    ui: &mut egui::Ui,
    theme: &Theme,
    outcome: Option<&(MousePlan, MouseOutcome)>,
) {
    let p = theme.palette;
    let Some((plan, outcome)) = outcome else {
        return;
    };
    ui.add_space(8.0);
    ui.separator();
    ui.label(
        RichText::new(
            t!(
                "mouse.outcome_title",
                field = mouse_field_name_pt(plan.field)
            )
            .into_owned(),
        )
        .small()
        .color(p.text_muted),
    );
    ui.label(
        RichText::new(
            t!(
                "mouse.outcome_before_after",
                before = plan.before.label(),
                after = plan.expected.label()
            )
            .into_owned(),
        )
        .small(),
    );
    match &outcome.verdict {
        Verdict::Simulated => {
            ui.label(
                RichText::new(t!("mouse.outcome_simulated").into_owned()).color(p.accent_text),
            );
            ui.label(RichText::new(plan.header_hex()).monospace().small());
        }
        Verdict::Landed => {
            ui.label(
                RichText::new(
                    t!(
                        "mouse.outcome_readback",
                        value = outcome
                            .read_back
                            .as_ref()
                            .map(MouseValue::label)
                            .unwrap_or_default()
                    )
                    .into_owned(),
                )
                .color(p.ok),
            );
        }
        Verdict::Mismatch(mismatch) => {
            let (expected, got) = (&mismatch.expected, &mismatch.got);
            ui.label(
                RichText::new(t!("mouse.outcome_mismatch").into_owned())
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(
                    t!(
                        "mouse_magnetic.mismatch_line",
                        expected = expected,
                        got = got
                    )
                    .into_owned(),
                )
                .monospace()
                .small(),
            );
        }
        Verdict::Canceled => {
            ui.label(
                RichText::new(t!("common.canceled_nothing_confirmed").into_owned())
                    .color(p.text_muted),
            );
        }
        Verdict::Failed(error) => {
            ui.label(
                RichText::new(t!("common.failed", error = error.to_string()).into_owned())
                    .color(p.danger),
            );
        }
    }
}

/// O parágrafo de engenharia que saiu da tela: fica no tooltip do título da
/// sub-página, não como texto de produto.
pub fn mouse_page_help() -> String {
    t!("mouse.page_help").into_owned()
}

/// Por que os botões de escrita estão desabilitados sem o switch.
pub fn write_gated_hint() -> String {
    t!("mouse.write_gated_hint").into_owned()
}

/// Os presets de ângulo do fornecedor, dentro da janela ±45°.
pub const ANGLE_PRESETS: [i8; 5] = [-30, -15, 0, 15, 30];

/// O gauge circular do ângulo: arrastar dentro do mostrador escolhe o valor, e
/// a agulha sai do mesmo byte `0x18` que o slider antigo escrevia. Devolve o
/// novo valor quando o ponteiro mudou alguma coisa.
pub(crate) fn angle_gauge(
    ui: &mut egui::Ui,
    theme: &Theme,
    angle: i8,
    min: i8,
    max: i8,
) -> Option<i8> {
    let p = theme.palette;
    let size = 120.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    let centre = rect.center();
    let radius = size * 0.40;
    let to_screen = |degrees: f32| -std::f32::consts::FRAC_PI_2 + degrees.to_radians();
    // O arco do mostrador: uma linha por passo, do mínimo ao máximo.
    let steps = 40;
    let span = f32::from(max) - f32::from(min);
    for step in 0..steps {
        let t0 = step as f32 / steps as f32;
        let t1 = (step + 1) as f32 / steps as f32;
        let a0 = to_screen(f32::from(min) + span * t0);
        let a1 = to_screen(f32::from(min) + span * t1);
        ui.painter().line_segment(
            [
                centre + Vec2::angled(a0) * radius,
                centre + Vec2::angled(a1) * radius,
            ],
            Stroke::new(2.0_f32, p.border),
        );
    }
    // O zero fica marcado, e a agulha aponta o valor atual.
    let zero = to_screen(0.0);
    ui.painter().line_segment(
        [
            centre + Vec2::angled(zero) * (radius - 8.0),
            centre + Vec2::angled(zero) * (radius + 4.0),
        ],
        Stroke::new(1.0_f32, p.text_faint),
    );
    let needle = to_screen(f32::from(angle));
    ui.painter().line_segment(
        [centre, centre + Vec2::angled(needle) * (radius - 6.0)],
        Stroke::new(2.5_f32, p.accent),
    );
    ui.painter().circle_filled(centre, 3.0, p.accent);
    ui.painter().text(
        centre + Vec2::new(0.0, radius * 0.55),
        Align2::CENTER_CENTER,
        format!("{angle}°"),
        FontId::proportional(theme.type_scale.small),
        p.text,
    );

    let mut next = angle;
    if response.dragged() || response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let delta = pointer - centre;
            let degrees = delta.y.atan2(delta.x).to_degrees() + 90.0;
            let degrees = if degrees > 180.0 {
                degrees - 360.0
            } else {
                degrees
            };
            next = (degrees.round() as i32).clamp(i32::from(min), i32::from(max)) as i8;
        }
    }
    if next != angle {
        Some(next)
    } else {
        None
    }
}

/// As cinco páginas do fornecedor (`ui.json`, rotas 11-15), na ordem em que
/// elas aparecem lá: ponteiro (DPI + ângulo), desempenho, remapeamento,
/// magnético e calibração.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseSection {
    Pointer,
    Performance,
    Remap,
    Magnetic,
    Calibration,
}

impl MouseSection {
    pub const ALL: [MouseSection; 5] = [
        MouseSection::Pointer,
        MouseSection::Performance,
        MouseSection::Remap,
        MouseSection::Magnetic,
        MouseSection::Calibration,
    ];

    pub fn label(self) -> String {
        match self {
            MouseSection::Pointer => t!("mouse.section.pointer").into_owned(),
            MouseSection::Performance => t!("mouse.section.performance").into_owned(),
            MouseSection::Remap => t!("mouse.section.remap").into_owned(),
            MouseSection::Magnetic => t!("mouse.section.magnetic").into_owned(),
            MouseSection::Calibration => t!("mouse.section.calibration").into_owned(),
        }
    }

    pub fn index(self) -> usize {
        MouseSection::ALL
            .iter()
            .position(|section| *section == self)
            .unwrap_or(0)
    }
}

pub(crate) struct MousePage {
    /// Sub-página aberta; o fornecedor separa as cinco e abre a do ponteiro.
    pub(crate) section: MouseSection,
    pub(crate) mouse_view: Option<MouseView>,
    pub(crate) last_mouse: Option<(MousePlan, MouseOutcome)>,
    /// Diagram built from the model's declared button count; `None` until the
    /// page knows the board.
    pub(crate) diagram: Option<MouseDiagramModel>,
    pub(crate) diagram_selected: Option<MousePart>,
    /// The press-a-button wizard, read-only on evdev.
    pub(crate) wizard: PressWizard,
    /// O que o último "restaurar padrão do sensor" fez (rascunho).
    pub(crate) reset_note: Option<(bool, String)>,
    /// Rota do fornecedor que abriu esta aba (`pointer`/`performance`): o
    /// banner aponta o cartão real e some no primeiro clique.
    pub(crate) route_focus: Option<crate::mouse_guide::MouseCard>,
    /// Resultado do último preset competitivo aplicado ao rascunho.
    pub(crate) tune_note: Option<String>,
    /// Teste ao vivo do magnético: percurso por tempo e assistente de fundo.
    pub(crate) mag_live: crate::mag_live::LiveMag,
    /// Rects do bloco de explicação e do botão "Iniciar assistente" na última
    /// passada, para o teste de layout provar que o botão não cobre o texto.
    #[cfg(test)]
    pub(crate) wizard_geometry: Option<(Rect, Rect)>,
}

impl Default for MousePage {
    fn default() -> Self {
        Self {
            section: MouseSection::Pointer,
            mouse_view: None,
            last_mouse: None,
            diagram: None,
            diagram_selected: None,
            wizard: PressWizard::default(),
            reset_note: None,
            route_focus: None,
            tune_note: None,
            mag_live: crate::mag_live::LiveMag::default(),
            #[cfg(test)]
            wizard_geometry: None,
        }
    }
}

impl GuiApp {
    /// Create the mouse panel state for the selected board, if missing. A real
    /// board starts with nothing loaded; a fixture starts loaded and labelled.
    pub(crate) fn ensure_mouse_view(&mut self) {
        if self.pages.mouse.diagram.is_none() {
            if let Some(board) = self.board() {
                let model = MouseDiagramModel::for_pair(board.vendor_id, board.product_id);
                self.pages.mouse.wizard.set_model(&model);
                self.pages.mouse.diagram = Some(model);
            }
        }
        if self.pages.mouse.mouse_view.is_some() {
            return;
        }
        let sensor = self
            .board()
            .and_then(|board| board.mouse.and_then(|info| info.sensor))
            .as_deref()
            .and_then(mouse::sensor_named);
        self.pages.mouse.mouse_view = Some(if self.is_demo() {
            MouseView::fixture(sensor)
        } else {
            let mut view = MouseView::empty();
            view.sensor = sensor;
            view
        });
    }
    /// DPI/slot e taxa de polling que o cabeçalho do teste mostra.
    ///
    /// `(polling_hz, (dpi, slot 1-based, count), lido_da_placa)`: campo não
    /// respondido pela placa fica no rascunho local e `lido_da_placa` diz que
    /// não veio do dispositivo.
    pub(crate) fn pointer_summary(&self) -> (Option<u32>, Option<(u16, u8, u8)>, bool) {
        let Some(view) = self.pages.mouse.mouse_view.as_ref() else {
            return (None, None, false);
        };
        let polling = view.loaded.polling.unwrap_or(view.draft.polling);
        let dpi_block = view.loaded.dpi.unwrap_or(view.draft.dpi);
        let slot = dpi_block.current.min(7) as usize;
        let dpi = (
            dpi_block.slots[slot].x,
            dpi_block.current + 1,
            dpi_block.count.max(1),
        );
        let read = view.loaded.polling.is_some() && view.loaded.dpi.is_some();
        (Some(polling.hz()), Some(dpi), read)
    }

    /// Teste ao vivo do magnético: percurso medido pelo evdev e o assistente
    /// "pressione até o fundo". Nada é enviado; o HID não é aberto.
    pub(crate) fn mag_live_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let board = self
            .board()
            .map(|board| (board.vendor_id, board.product_id));
        let mut start = false;
        let mut stop = false;
        let mut reset = false;
        if self.pages.mouse.mag_live.open && self.pages.mouse.mag_live.poll() {
            ui.ctx().request_repaint();
        }
        widgets::card(
            ui,
            &theme,
            &t!("mouse.mag_live_title").into_owned(),
            Some(&t!("mouse.mag_live_subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    let open = self.pages.mouse.mag_live.open;
                    if ui
                        .add_enabled(
                            !open && board.is_some(),
                            egui::Button::new(t!("mouse.mag_live_listen").into_owned()),
                        )
                        .on_disabled_hover_text(t!("mouse.mag_live_listen_hover").into_owned())
                        .clicked()
                    {
                        start = true;
                    }
                    if ui
                        .add_enabled(
                            open,
                            egui::Button::new(t!("mouse.mag_live_stop").into_owned()),
                        )
                        .clicked()
                    {
                        stop = true;
                    }
                    if ui
                        .add_enabled(
                            open,
                            egui::Button::new(t!("mouse.mag_live_reset").into_owned()),
                        )
                        .clicked()
                    {
                        reset = true;
                    }
                    if open {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("mouse.mag_live_listening").into_owned(),
                            PillTone::Ok,
                        );
                    }
                });
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(self.pages.mouse.mag_live.live.line(MousePart::Left))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(self.pages.mouse.mag_live.live.line(MousePart::Right))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add_space(theme.spacing.sm);
                ui.label(
                    RichText::new(t!("mouse.mag_live_assistant").into_owned())
                        .small()
                        .strong()
                        .color(p.text),
                );
                let wizard = &self.pages.mouse.mag_live.wizard;
                mouse_progress_bar(
                    ui,
                    &theme,
                    wizard.progress() as f32 / 2.0,
                    &format!("{}/2", wizard.progress()),
                );
                ui.label(
                    RichText::new(wizard.line())
                        .size(theme.type_scale.micro)
                        .color(if wizard.is_done() {
                            p.info
                        } else {
                            p.text_muted
                        }),
                );
                if let Some(error) = self.pages.mouse.mag_live.panel.error.clone() {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.micro)
                            .color(p.danger),
                    );
                }
            },
        );
        if start {
            if let Some((vendor_id, product_id)) = board {
                if let Err(error) = self.pages.mouse.mag_live.start(vendor_id, product_id) {
                    self.pages.mouse.mag_live.panel.error = Some(error);
                }
            }
        }
        if stop {
            self.pages.mouse.mag_live.stop();
        }
        if reset {
            self.pages.mouse.mag_live.reset();
        }
    }

    pub(crate) fn mouse_context(&self) -> Option<MouseContext> {
        let board = self.board()?;
        let info: MouseInfo = board.mouse?;
        let view = self.pages.mouse.mouse_view.as_ref()?;
        Some(
            MouseContext::new(
                board.vendor_id,
                board.product_id,
                board.model.clone(),
                info.max_dpi,
                &info.polling_hz,
                view.sensor,
            )
            .with_dpi_record(info.min_dpi, info.dpi_step),
        )
    }
    pub(crate) fn read_mouse_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_mouse() {
            self.note(false, t!("mouse.note_not_mouse_read").into_owned());
            return;
        }
        self.ensure_mouse_view();
        if self.is_demo() {
            self.note(
                true,
                if crate::debug::enabled() {
                    "demonstração do mouse carregada; a tarja da aba diz o que é exemplo"
                        .to_string()
                } else {
                    t!("mouse.note_demo_loaded").into_owned()
                },
            );
            return;
        }
        let profile = self
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Mouse(session::read_mouse(vid, pid, profile)));
        });
        if let Err(error) = self.start(t!("mouse.status_reading").into_owned(), rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_mouse(&mut self, field: Field) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_mouse() {
            self.note(false, t!("mouse.note_not_mouse").into_owned());
            return;
        }
        let Some(context) = self.mouse_context() else {
            self.note(false, t!("mouse.note_no_context").into_owned());
            return;
        };
        let Some(view) = self.pages.mouse.mouse_view.as_ref() else {
            self.note(false, t!("mouse.note_open_tab_first").into_owned());
            return;
        };
        let Some(before) = view.before(field) else {
            self.note(
                false,
                t!(
                    "mouse.note_field_unread",
                    field = mouse_field_name_pt(field)
                )
                .into_owned(),
            );
            return;
        };
        if view.refused.contains(&field) {
            self.note(
                false,
                t!("mouse.note_field_echo", field = mouse_field_name_pt(field)).into_owned(),
            );
            return;
        }
        if field == Field::AngleTune && !view.angle_window.contains(view.draft.angle_tune) {
            self.note(
                false,
                t!(
                    "mouse.note_angle_outside",
                    angle = view.draft.angle_tune,
                    window = angle_window_label(view.angle_window)
                )
                .into_owned(),
            );
            return;
        }
        let value = view.draft.draft(field);
        if before == value {
            self.note(
                true,
                t!(
                    "mouse.note_already_value",
                    field = mouse_field_name_pt(field)
                )
                .into_owned(),
            );
            return;
        }
        let edit = MouseEdit { field, value };
        let dry_run = self.dry_run || self.is_demo();
        match MousePlan::prepare(&context, view.draft.onboard_profile, edit, before, dry_run) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Mouse(plan.clone()),
                    confirm_view_mouse(&plan),
                ));
            }
            Err(error) => self.note(
                false,
                t!("mouse_magnetic.note_cannot_write", error = error).into_owned(),
            ),
        }
    }
    pub(crate) fn execute_mouse_write(&mut self, plan: MousePlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Mouse,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Mouse, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = mouse::execute(&mut writeflow::NullIo, &accepted);
            let field = plan.field;
            self.pages.mouse.last_mouse = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Mouse,
                0,
                t!("mouse.plan_built", field = mouse_field_name_pt(field)).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_mouse(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::MouseWritten(result));
        });
        if let Err(error) = self.start(t!("mouse.status_sending").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Mouse,
                error,
            ));
        }
    }
    /// The diagram and the press-a-button wizard card.
    ///
    /// The diagram reads the model's button count and paints one hotspot per
    /// button; clicking a hotspot shows which field edits it and links to it.
    /// "Iniciar assistente" opens the evdev reader read-only and the popup walks
    /// the operator through the buttons; it never writes.
    pub(crate) fn mouse_diagram_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(board) = self.board() else {
            return;
        };
        if !board.is_mouse() {
            return;
        }
        let model = self
            .pages
            .mouse
            .diagram
            .clone()
            .unwrap_or_else(|| MouseDiagramModel::for_pair(board.vendor_id, board.product_id));
        let mut wizard = std::mem::take(&mut self.pages.mouse.wizard);
        wizard.set_model(&model);
        if wizard.open && wizard.panel.is_listening() {
            wizard.poll();
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        let mut selected = self.pages.mouse.diagram_selected;
        let mut start = false;
        let mut skip = false;
        let mut cancel = false;
        let mut open_target: Option<ButtonTarget> = None;
        let (step, total) = wizard.progress();
        let expected = wizard
            .current_part()
            .map(|part| part.label())
            .unwrap_or_else(|| "—".to_string());
        let pressed_line = wizard.pressed_line();
        let target_line = wizard.target_line();
        let listening = wizard.panel.is_listening();
        let finished = wizard.finished;
        let demo = self.is_demo();
        let busy = self.job.is_some();
        #[cfg(test)]
        let mut wizard_geometry: Option<(Rect, Rect)> = None;

        widgets::card(
            ui,
            &theme,
            &t!("mouse.diagram_card_title").into_owned(),
            Some(&t!("mouse.diagram_card_subtitle").into_owned()),
            |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(310.0);
                        if let Some(clicked) =
                            mouse_diagram::show(ui, &theme, &model, selected, wizard.pressed)
                        {
                            selected = Some(clicked);
                        }
                        ui.label(
                            RichText::new(&model.reason)
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    });
                    ui.add_space(theme.spacing.md);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 8.0).max(220.0));
                        ui.label(
                            RichText::new(t!("mouse.wizard_card_title").into_owned())
                                .size(theme.type_scale.body)
                                .color(p.text)
                                .strong(),
                        );
                        let _step_ui = ui.label(
                            RichText::new(
                                t!(
                                    "mouse.wizard_step_line",
                                    step = step,
                                    total = total,
                                    expected = expected
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        mouse_progress_bar(
                            ui,
                            &theme,
                            wizard.fraction(),
                            &format!("{step}/{total}"),
                        );
                        let _pressed_ui = ui.label(
                            RichText::new(&pressed_line)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                        let _target_ui = ui.label(
                            RichText::new(&target_line)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                        ui.add_space(4.0);
                        // O botão fica em linha própria, depois da explicação:
                        // antes ele era desenhado sobre a linha do alvo.
                        if !wizard.open && !finished {
                            let enabled = !demo && !busy;
                            let response = ui
                                .add_enabled(
                                    enabled,
                                    egui::Button::new(t!("mouse.wizard_start").into_owned()),
                                )
                                .on_disabled_hover_text(if demo {
                                    t!("mouse.wizard_start_hover_demo").into_owned()
                                } else {
                                    t!("mouse.wizard_start_hover_busy").into_owned()
                                });
                            #[cfg(test)]
                            {
                                // O bloco inteiro da explicação (título, etapa,
                                // sob o dedo e alvo) tem de terminar acima do
                                // botão: ele ganhou linha própria e não pode
                                // voltar a cobrir o texto.
                                let labels =
                                    _step_ui.rect.union(_pressed_ui.rect).union(_target_ui.rect);
                                wizard_geometry = Some((labels, response.rect));
                            }
                            if response.clicked() {
                                start = true;
                            }
                        }
                        if wizard.open && !finished {
                            ui.horizontal(|ui| {
                                if ui.button(t!("mouse.wizard_skip").into_owned()).clicked() {
                                    skip = true;
                                }
                                if ui.button(t!("common.cancel").into_owned()).clicked() {
                                    cancel = true;
                                }
                            });
                        }
                        if listening {
                            widgets::pill(
                                ui,
                                &theme,
                                &t!("mouse.wizard_listening_pill").into_owned(),
                                PillTone::Ok,
                            );
                        }
                        if demo {
                            ui.label(
                                RichText::new(t!("mouse.wizard_demo_note").into_owned())
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        }
                    });
                });
                ui.add_space(theme.spacing.sm);
                if let Some(part) = selected {
                    let target = part.target();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(
                                t!("mouse.wizard_chosen_button", part = part.label()).into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted)
                            .strong(),
                        );
                        if ui.button(target.action_label()).clicked() {
                            open_target = Some(target.clone());
                        }
                        ui.label(
                            RichText::new(target.label())
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    });
                } else {
                    ui.label(
                        RichText::new(t!("mouse.diagram_hint").into_owned())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                }
            },
        );
        #[cfg(test)]
        {
            self.pages.mouse.wizard_geometry = wizard_geometry;
        }
        ui.add_space(4.0);
        self.pages.mouse.diagram_selected = selected;
        if start {
            match wizard.start(board.vendor_id, board.product_id) {
                Ok(()) => self.note(true, t!("mouse.wizard_started_note").into_owned()),
                Err(error) => self.note(false, error),
            }
        }
        if skip {
            wizard.skip();
        }
        if cancel {
            wizard.cancel();
            self.note(true, t!("mouse.wizard_canceled_note").into_owned());
        }
        if let Some(target) = open_target {
            self.apply_diagram_target(target);
        }
        self.pages.mouse.wizard = wizard;
        self.mouse_wizard_popup(ui.ctx());
    }

    /// Open the field a diagram hotspot points at. Magnetic sides set the
    /// scope of the magnetic card; mapping jumps to the Remap tab with the
    /// button selected. The sensor target only reports the field, because the
    /// wheel release row is already on this screen.
    fn apply_diagram_target(&mut self, target: ButtonTarget) {
        match target {
            ButtonTarget::Magnetic(side) => {
                self.pages.mouse_magnetic.scope = Some(side);
                self.note(
                    true,
                    t!("mouse.note_diagram_magnetic", target = target.label()).into_owned(),
                );
            }
            ButtonTarget::Sensor(name) => {
                self.note(
                    true,
                    t!("mouse.note_diagram_sensor", name = name).into_owned(),
                );
            }
            ButtonTarget::Mapping(index) => {
                if self.pages.mouse.wizard.open {
                    self.pages.mouse.wizard.cancel();
                }
                self.tab = Tab::Remap;
                self.pages.remap.select(index as usize);
                self.note(
                    true,
                    t!("mouse.note_diagram_mapping", index = index).into_owned(),
                );
            }
        }
    }

    /// The wizard popup: step/count, progress, "under the finger" and cancel.
    ///
    /// Same modal shape as the calibration progress: anchored centre, not
    /// collapsible, one bar, and the only way out is Cancel/Close. Cancelling
    /// stops the evdev reader; nothing was ever written.
    pub(crate) fn mouse_wizard_popup(&mut self, ctx: &egui::Context) {
        let mut wizard = std::mem::take(&mut self.pages.mouse.wizard);
        if !wizard.open {
            self.pages.mouse.wizard = wizard;
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let (step, total) = wizard.progress();
        let expected = wizard
            .current_part()
            .map(|part| part.label())
            .unwrap_or_else(|| "—".to_string());
        let pressed_line = wizard.pressed_line();
        let target_line = wizard.target_line();
        let fraction = wizard.fraction();
        let finished = wizard.finished;
        let mut cancel = false;
        let mut close = false;
        let mut skip = false;
        egui::Window::new(t!("mouse.wizard_popup_title").into_owned())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(400.0);
                ui.label(
                    RichText::new(
                        t!(
                            "mouse.wizard_popup_line",
                            step = step,
                            total = total,
                            state = if finished {
                                t!("mouse.wizard_done").into_owned()
                            } else {
                                t!("mouse.wizard.press", expected = expected).into_owned()
                            }
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.body)
                    .color(p.text)
                    .strong(),
                );
                ui.add_space(6.0);
                mouse_progress_bar(ui, &theme, fraction, &format!("{step}/{total}"));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(&pressed_line)
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                ui.label(
                    RichText::new(&target_line)
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(t!("mouse.wizard_popup_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if finished {
                        if ui.button(t!("mouse.wizard_close").into_owned()).clicked() {
                            close = true;
                        }
                    } else {
                        if ui.button(t!("mouse.wizard_skip").into_owned()).clicked() {
                            skip = true;
                        }
                        if ui.button(t!("common.cancel").into_owned()).clicked() {
                            cancel = true;
                        }
                        ui.label(
                            RichText::new(t!("mouse.wizard_press_hint").into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.info),
                        );
                    }
                });
            });
        if cancel {
            wizard.cancel();
        }
        if close {
            wizard.close();
        }
        if skip {
            wizard.skip();
        }
        if wizard.open && !wizard.finished {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.pages.mouse.wizard = wizard;
    }

    /// A sub-página de calibração: os níveis de lift-off que o sensor declara e
    /// o que está no rascunho. Sem sensor declarado, a tela diz o motivo em vez
    /// de inventar uma altura.
    pub(crate) fn mouse_calibration_card(
        &mut self,
        ui: &mut egui::Ui,
        board: &BoardInfo,
        view: &MouseView,
    ) {
        let theme = self.theme;
        let p = theme.palette;
        let sensor = view.sensor;
        widgets::card(
            ui,
            &theme,
            &t!("mouse.cal_card_title").into_owned(),
            Some(&t!("mouse.cal_card_subtitle").into_owned()),
            |ui| {
                match sensor {
                    Some(profile) if !profile.lift_levels.is_empty() => {
                        egui::Grid::new("mouse-calibracao")
                            .num_columns(2)
                            .spacing([24.0, 6.0])
                            .show(ui, |ui| {
                                for (index, mm) in profile.lift_levels.iter().enumerate() {
                                    let current = view.draft.lift_off == index as u8;
                                    ui.label(
                                        RichText::new(
                                            t!("mouse.cal_level", index = index).into_owned(),
                                        )
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{mm} mm{}",
                                            if current {
                                                t!("mouse.cal_current_suffix").into_owned()
                                            } else {
                                                String::new()
                                            }
                                        ))
                                        .size(theme.type_scale.small)
                                        .color(if current { p.accent_text } else { p.text }),
                                    );
                                    ui.end_row();
                                }
                            });
                    }
                    _ => {
                        ui.label(
                            RichText::new(t!("mouse.cal_no_sensor").into_owned())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                    }
                }
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        t!(
                            "mouse.cal_model_line",
                            model = crate::app::short_model(
                                board.model.split(" — ").next().unwrap_or(&board.model)
                            )
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
            },
        );
        ui.add_space(theme.spacing.sm);
    }

    pub(crate) fn mouse_tab(&mut self, ui: &mut egui::Ui) {
        let debug = crate::debug::enabled();
        let theme = self.theme;
        let p = theme.palette;
        let Some(board) = self.board() else {
            ui.label(
                RichText::new(t!("common.no_board_selected").into_owned()).color(p.text_muted),
            );
            return;
        };
        if !board.is_mouse() {
            ui.label(RichText::new(t!("mouse.not_a_mouse_tab").into_owned()).color(p.text_muted));
            return;
        }
        self.ensure_mouse_view();

        // Cinco páginas como no fornecedor, e a tela abre pronta em leitura: o
        // switch "avançado" só libera o que escreve, nunca esconde a tela.
        let labels_owned: Vec<String> = MouseSection::ALL
            .iter()
            .map(|section| section.label())
            .collect();
        let labels: Vec<&str> = labels_owned.iter().map(String::as_str).collect();
        let mut section = self.pages.mouse.section;
        if let Some(index) = widgets::tab_strip(ui, &theme, &labels, section.index()) {
            section = MouseSection::ALL[index];
            self.pages.mouse.section = section;
        }
        ui.add_space(theme.spacing.xs);
        ui.horizontal(|ui| {
            let line = match section {
                MouseSection::Pointer => t!("mouse.section_line.pointer").into_owned(),
                MouseSection::Performance => t!("mouse.section_line.performance").into_owned(),
                MouseSection::Remap => t!("mouse.section_line.remap").into_owned(),
                MouseSection::Magnetic => t!("mouse.section_line.magnetic").into_owned(),
                MouseSection::Calibration => t!("mouse.section_line.calibration").into_owned(),
            };
            ui.label(
                RichText::new(line)
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            )
            .on_hover_text(mouse_page_help());
            if !self.advanced {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("mouse.read_only_pill").into_owned(),
                    PillTone::Muted,
                )
                .on_hover_text(write_gated_hint());
            }
        });
        // Rota do fornecedor (指针/性能): o banner nomeia o cartão real; não
        // existe aba própria e o clique só dispensa o aviso.
        if let Some(card) = self.pages.mouse.route_focus {
            let line = crate::mouse_guide::route_line(crate::mouse_guide::RouteTarget {
                tab: Tab::Mouse,
                card,
            });
            ui.horizontal(|ui| {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("mouse.route_pill").into_owned(),
                    PillTone::Info,
                );
                ui.label(RichText::new(line).small().color(p.text_muted));
                if ui.small_button("ok").clicked() {
                    self.pages.mouse.route_focus = None;
                }
            });
            ui.add_space(theme.spacing.xs);
        }
        ui.add_space(theme.spacing.xs);
        if section == MouseSection::Remap {
            self.mouse_diagram_card(ui);
        }
        let Some(mut view) = self.pages.mouse.mouse_view.take() else {
            return;
        };
        // A fixture é um estado da tela, não de cada campo: uma tarja só, no
        // topo, e nenhuma repetição ao lado dos valores.
        if view.source == Source::Capture {
            ui.horizontal(|ui| {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("mouse.fixture_pill").into_owned(),
                    PillTone::Warn,
                );
                ui.label(
                    RichText::new(t!("mouse.fixture_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            });
            ui.add_space(theme.spacing.xs);
        }
        // Presets competitivos: preenchem o rascunho com campos que existem;
        // cada linha ainda passa pelo write_cell/Confirmar.
        if section == MouseSection::Performance {
            let tune_sensor = view.sensor;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(t!("mouse.presets_label").into_owned())
                        .small()
                        .color(p.text_muted),
                );
                for tune in &crate::mouse_guide::TUNES {
                    if ui
                        .button(RichText::new(tune.display_name()).small())
                        .on_hover_text(tune.display_help())
                        .clicked()
                    {
                        let scope = self.mouse_context().map(|context| context.rates);
                        let rates = scope.unwrap_or(ch585_codec::report_rate::RatePolicy::Standard);
                        let edits = crate::mouse_guide::tune_edits(tune, rates, tune_sensor);
                        let skipped = crate::mouse_guide::tune_skipped(tune, rates, tune_sensor);
                        for edit in edits {
                            view.draft.set_value(edit.field, &edit.value);
                        }
                        self.pages.mouse.tune_note = Some(if skipped.is_empty() {
                            t!("mouse.tune_applied", tune = tune.display_name()).into_owned()
                        } else {
                            t!(
                                "mouse.tune_applied_skipped",
                                tune = tune.display_name(),
                                skipped = skipped.join(" · ")
                            )
                            .into_owned()
                        });
                    }
                }
            });
            if let Some(note) = self.pages.mouse.tune_note.clone() {
                ui.label(
                    RichText::new(note)
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            }
        }
        let mut action: Option<Field> = None;
        let mut read_clicked = false;
        let dry = self.dry_run || self.is_demo();
        // A leitura é sempre possível; a escrita é o que fica atrás do switch.
        let can_write = self.advanced && view.read_any() && self.job.is_none();

        if section == MouseSection::Pointer {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("mouse.sensor_label").into_owned())
                        .small()
                        .color(p.text_muted),
                );
                let current = view
                    .sensor
                    .map(|sensor| sensor.name.to_string())
                    .unwrap_or_else(|| t!("mouse.sensor_undeclared").into_owned());
                egui::ComboBox::from_id_salt("mouse-sensor")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                view.sensor.is_none(),
                                t!("mouse.sensor_undeclared_option").into_owned(),
                            )
                            .clicked()
                        {
                            view.sensor = None;
                        }
                        for (name, sensor) in [
                            ("PAW3395", SensorProfile::PAW3395),
                            ("PAW3399", SensorProfile::PAW3399),
                            ("PAW3950", SensorProfile::PAW3950),
                            ("PAW3311", SensorProfile::PAW3311),
                            ("S205", SensorProfile::S205),
                        ] {
                            if ui
                                .selectable_label(
                                    view.sensor.map(|s| s.name) == Some(sensor.name),
                                    name,
                                )
                                .clicked()
                            {
                                view.sensor = Some(sensor);
                            }
                        }
                    });
                if let Some(sensor) = view.sensor {
                    ui.label(
                        RichText::new(
                            t!(
                                "mouse.sensor_caps",
                                lod = if sensor.lift_levels.is_empty() {
                                    "—".to_string()
                                } else {
                                    sensor
                                        .lift_levels
                                        .iter()
                                        .map(|mm| format!("{mm} mm"))
                                        .collect::<Vec<_>>()
                                        .join(" / ")
                                },
                                motion = sim(sensor.motion_sync),
                                fps = sim(sensor.fps_20000),
                                angle = sim(sensor.angle_tune)
                            )
                            .into_owned(),
                        )
                        .small()
                        .color(p.text_muted),
                    );
                }
            });
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.job.is_none() && !self.is_demo(),
                    egui::Button::new(t!("mouse.read_button").into_owned()),
                )
                .on_disabled_hover_text(if self.is_demo() {
                    t!("mouse.read_hover_demo").into_owned()
                } else {
                    t!("mouse.read_hover_frame").into_owned()
                })
                .clicked()
            {
                read_clicked = true;
            }
            // A fixture já está marcada uma vez, na tarja do topo: aqui só a
            // leitura da placa merece uma palavra.
            if view.source == Source::Device && view.read_any() {
                ui.label(
                    RichText::new(t!("mouse.source_board_label").into_owned())
                        .small()
                        .color(p.text_muted),
                );
            }
        });
        ui.add_space(4.0);
        // Restaurar padrão do ponteiro: só o que o fornecedor documenta.
        if section == MouseSection::Pointer {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(t!("mouse.restore_button").into_owned())
                    .on_hover_text(t!("mouse.restore_hover").into_owned())
                    .clicked()
                {
                    let restore = view.restore_sensor_defaults();
                    self.pages.mouse.reset_note = Some((true, sensor_restore_line(&restore)));
                }
                if let Some((ok, text)) = self.pages.mouse.reset_note.clone() {
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.small)
                            .color(if ok { p.info } else { p.danger }),
                    );
                }
            });
            if self.pages.mouse.reset_note.is_some() && crate::debug::enabled() {
                egui::CollapsingHeader::new(RichText::new(
                    t!("mouse.restore_kept_header", count = SENSOR_FIELDS.len()).into_owned(),
                ))
                .id_salt("mouse-restore-kept")
                .default_open(false)
                .show(ui, |ui| {
                    for field in SENSOR_FIELDS {
                        ui.label(
                            RichText::new(
                                t!(
                                    "mouse.restore_kept_line",
                                    field = mouse_field_name_pt(field),
                                    reason = sensor_restore_kept_reason(field)
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                });
            }
        }
        ui.add_space(4.0);
        let policy = if board
            .mouse
            .as_ref()
            .is_some_and(|info| info.polling_hz.iter().any(|hz| *hz >= 2_000))
        {
            ch585_codec::report_rate::RatePolicy::EightK
        } else {
            ch585_codec::report_rate::RatePolicy::Standard
        };
        let sensor = view.sensor;
        let dpi_scope = match board.mouse.as_ref() {
            Some(info) => crate::dpi_editor::scope_from_record(
                info.sensor.as_deref(),
                u32::from(info.min_dpi),
                u32::from(info.max_dpi),
                Some(u32::from(info.dpi_step)),
                Vec::new(),
            )
            .unwrap_or_else(|_| crate::dpi_editor::default_scope(info.sensor.as_deref())),
            None => crate::dpi_editor::default_scope(None),
        };
        // O 重置所有DPI do fornecedor reescreve a lista pelo `defaultDPI` do
        // modelo. Só aplica o que o registro publica; sem a lista, a linha diz
        // o motivo em vez de inventar cinco estágios.
        let dpi_reset = crate::dpi_editor::reset_dpi(
            crate::dpi_editor::published_default_dpi(board.vendor_id, board.product_id).as_deref(),
            &dpi_scope,
        );
        if section == MouseSection::Pointer {
            ui.label(
                RichText::new(dpi_reset.describe())
                    .size(theme.type_scale.micro)
                    .color(if dpi_reset.is_applied() {
                        p.info
                    } else {
                        p.text_muted
                    }),
            );
            ui.label(
                RichText::new(crate::mouse_guide::pointer_defaults_line(
                    crate::debug::enabled(),
                ))
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            if let Some(stages) = dpi_reset.stages() {
                if ui
                    .button(t!("mouse.dpi_reset_button", count = stages.len()).into_owned())
                    .on_hover_text(t!("mouse.dpi_reset_hover").into_owned())
                    .clicked()
                {
                    let applied = crate::dpi_editor::apply_reset(&mut view.draft.dpi, &dpi_reset);
                    self.pages.mouse.reset_note = Some((
                        true,
                        t!("mouse.dpi_reset_applied_note", applied = applied).into_owned(),
                    ));
                }
            }
        }
        egui::Grid::new("mouse-ajustes")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                if section == MouseSection::Pointer {
                    ui.label(
                        RichText::new(t!("mouse.pointer_heading").into_owned())
                            .small()
                            .strong()
                            .color(p.text),
                    );
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    // --- DPI
                    field_label(ui, mouse_field_name_pt(Field::Dpi), &view, Field::Dpi);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t!("mouse.field.profile").into_owned())
                                    .small()
                                    .color(p.text_muted),
                            );
                            let mut shown_profile = i32::from(view.draft.onboard_profile) + 1;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut shown_profile)
                                        .range(1..=8)
                                        .speed(1)
                                        .prefix(t!("mouse.profile_prefix").into_owned()),
                                )
                                .changed()
                            {
                                view.draft.onboard_profile = (shown_profile - 1).clamp(0, 7) as u8;
                            }
                            ui.label(
                                RichText::new(t!("mouse.current_stage_label").into_owned())
                                    .small()
                                    .color(p.text_muted),
                            );
                            let max_slot = view.draft.stage_count().saturating_sub(1) as u8;
                            let mut shown_stage = view.draft.dpi.current + 1;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut shown_stage)
                                        .range(1..=max_slot + 1)
                                        .prefix("#"),
                                )
                                .changed()
                            {
                                view.draft.dpi.current = (shown_stage - 1).min(max_slot);
                            }
                        });
                        ui.label(
                            RichText::new(stage_count_label(&view))
                                .small()
                                .color(p.text_muted),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for index in 0..view.draft.stage_count() {
                                let current = view.draft.dpi.slots[index].x;
                                let step = dpi_scope.step_for(u32::from(current)).max(1);
                                let lo = dpi_scope.min().min(u32::from(u16::MAX)) as u16;
                                let hi = dpi_scope.max().min(u32::from(u16::MAX)) as u16;
                                let response = ui.add(
                                    egui::DragValue::new(&mut view.draft.dpi.slots[index].x)
                                        .range(lo..=hi)
                                        .speed(f64::from(step))
                                        .prefix(format!("#{} ", index + 1))
                                        .suffix(" dpi"),
                                );
                                if response.changed() {
                                    let snapped = dpi_scope
                                        .snap(u32::from(view.draft.dpi.slots[index].x))
                                        .min(u32::from(u16::MAX))
                                        as u16;
                                    view.draft.dpi.slots[index].x = snapped;
                                    view.draft.dpi.slots[index].y = snapped;
                                }
                            }
                            if ui
                                .add_enabled(
                                    view.draft.stage_count() < DPI_SLOTS,
                                    egui::Button::new(t!("mouse.add_stage").into_owned()),
                                )
                                .clicked()
                            {
                                view.draft.add_stage();
                            }
                            if ui
                                .add_enabled(
                                    view.draft.stage_count() > 1,
                                    egui::Button::new(t!("mouse.remove_stage").into_owned()),
                                )
                                .clicked()
                            {
                                view.draft.remove_stage();
                            }
                        });
                        let current =
                            view.draft.dpi.slots[usize::from(view.draft.dpi.current.min(7))].x;
                        let step = dpi_scope.step_for(u32::from(current));
                        let label = RichText::new(dpi_scope.describe(u32::from(current)))
                            .small()
                            .color(if dpi_scope.validate(u32::from(current)).is_ok() {
                                p.text_muted
                            } else {
                                p.warn
                            });
                        ui.label(label).on_hover_text(
                            t!(
                                "mouse.step_hover",
                                step = step,
                                min = dpi_scope.min(),
                                max = dpi_scope.max(),
                                base = royuan_codec::dpi::DPI_DEFAULT_STEP
                            )
                            .into_owned(),
                        );
                    });
                    ui.label(
                        RichText::new(if debug { "0x10 SET_SENSOR_DPI" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::Dpi, can_write, dry, &mut action);
                    ui.end_row();
                }

                if section == MouseSection::Performance {
                    // --- polling
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::Polling),
                        &view,
                        Field::Polling,
                    );
                    let mut rate = view.draft.polling;
                    egui::ComboBox::from_id_salt("mouse-polling")
                        .selected_text(format!("{} Hz", rate.hz()))
                        .show_ui(ui, |ui| {
                            for candidate in PollingRate::ALL {
                                if policy.allows(candidate)
                                    && ui
                                        .selectable_value(
                                            &mut rate,
                                            candidate,
                                            format!("{} Hz", candidate.hz()),
                                        )
                                        .clicked()
                                {
                                    view.draft.polling = candidate;
                                }
                            }
                        });
                    ui.label(
                        RichText::new(if debug { "0x08 SET_POLLING_RATE" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::Polling, can_write, dry, &mut action);
                    ui.end_row();

                    // --- motion sync
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::MotionSync),
                        &view,
                        Field::MotionSync,
                    );
                    checkbox(
                        ui,
                        sensor.is_some_and(|s| s.motion_sync),
                        &mut view.draft.motion_sync,
                        &t!("common.on").into_owned(),
                    );
                    ui.label(
                        RichText::new(if debug { "0x14 SET_MOTION_SYNC" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::MotionSync, can_write, dry, &mut action);
                    ui.end_row();

                    // --- lift-off
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::LiftOff),
                        &view,
                        Field::LiftOff,
                    );
                    let lift_ok = sensor.is_some_and(|s| !s.lift_levels.is_empty());
                    ui.add_enabled_ui(lift_ok, |ui| {
                        let text = sensor
                            .and_then(|s| s.lift_cutoff_mm(view.draft.lift_off))
                            .map(|mm| {
                                t!("mouse.lift_index_mm", index = view.draft.lift_off, mm = mm)
                                    .into_owned()
                            })
                            .unwrap_or_else(|| {
                                t!("mouse.lift_index", index = view.draft.lift_off).into_owned()
                            });
                        egui::ComboBox::from_id_salt("mouse-lift")
                            .selected_text(text)
                            .show_ui(ui, |ui| {
                                if let Some(profile) = sensor {
                                    for (index, mm) in profile.lift_levels.iter().enumerate() {
                                        let index = index as u8;
                                        if ui
                                            .selectable_label(
                                                view.draft.lift_off == index,
                                                t!("mouse.lift_index_mm", index = index, mm = mm)
                                                    .into_owned(),
                                            )
                                            .clicked()
                                        {
                                            view.draft.lift_off = index;
                                        }
                                    }
                                }
                            });
                    });
                    let lod = crate::mouse_guide::lod_choices(sensor);
                    if !matches!(lod, crate::mouse_guide::LodChoice::Levels(_)) || !lift_ok {
                        ui.label(
                            RichText::new(crate::mouse_guide::lod_line(&lod))
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    }
                    ui.label(
                        RichText::new(if debug { "0x11 SET_LIFT_CUTOFF" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(
                        ui,
                        &view,
                        Field::LiftOff,
                        can_write && lift_ok,
                        dry,
                        &mut action,
                    );
                    ui.end_row();

                    // --- debounce
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::Debounce),
                        &view,
                        Field::Debounce,
                    );
                    ui.add(
                        egui::DragValue::new(&mut view.draft.debounce)
                            .range(1..=255)
                            .speed(1)
                            .suffix(" ms"),
                    );
                    ui.label(
                        RichText::new(if debug { "0x04 SET_DEBOUNCE" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::Debounce, can_write, dry, &mut action);
                    ui.end_row();

                    // --- line correction
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::LineCorrection),
                        &view,
                        Field::LineCorrection,
                    );
                    checkbox(
                        ui,
                        sensor.is_some_and(|s| s.line_correction),
                        &mut view.draft.line_correction,
                        &t!("common.on").into_owned(),
                    );
                    ui.label(
                        RichText::new(if debug {
                            "0x12 SET_LINE_CORRECTION"
                        } else {
                            ""
                        })
                        .monospace()
                        .small()
                        .color(p.text_muted),
                    );
                    write_cell(
                        ui,
                        &view,
                        Field::LineCorrection,
                        can_write,
                        dry,
                        &mut action,
                    );
                    ui.end_row();

                    // --- ripple
                    field_label(ui, mouse_field_name_pt(Field::Ripple), &view, Field::Ripple);
                    checkbox(
                        ui,
                        sensor.is_some_and(|s| s.ripple_control),
                        &mut view.draft.ripple,
                        &t!("common.on").into_owned(),
                    );
                    ui.label(
                        RichText::new(if debug { "0x13 SET_RIPPLE_CONTROL" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::Ripple, can_write, dry, &mut action);
                    ui.end_row();
                }

                if section == MouseSection::Performance {
                    ui.label(
                        RichText::new(t!("mouse.performance_heading").into_owned())
                            .small()
                            .strong()
                            .color(p.text),
                    );
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    // --- key response
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::KeyResponse),
                        &view,
                        Field::KeyResponse,
                    );
                    ui.horizontal(|ui| {
                        for entry in crate::mouse::RESPONSE_MODES {
                            ui.selectable_value(
                                &mut view.draft.key_response,
                                entry.mode,
                                entry.localized_label(),
                            )
                            .on_hover_text(
                                t!("mouse.key_response_hover", help = entry.localized_help())
                                    .into_owned(),
                            );
                        }
                    });
                    ui.label(
                        RichText::new(if debug {
                            "0x0C SET_KEY_RESPONSE · registro: Estável 0 · Extremo 1"
                        } else {
                            ""
                        })
                        .monospace()
                        .small()
                        .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::KeyResponse, can_write, dry, &mut action);
                    ui.end_row();
                }

                if section == MouseSection::Pointer {
                    // --- angle tune
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::AngleTune),
                        &view,
                        Field::AngleTune,
                    );
                    ui.vertical(|ui| {
                        ui.add_enabled_ui(sensor.is_some_and(|s| s.angle_tune), |ui| {
                            ui.horizontal(|ui| {
                                for window in [AngleRange::Standard, AngleRange::Super] {
                                    if ui
                                        .selectable_label(
                                            view.angle_window == window,
                                            angle_window_label(window),
                                        )
                                        .on_hover_text(if window == AngleRange::Super {
                                            t!("mouse.super_mode_hover").into_owned()
                                        } else {
                                            t!("mouse.standard_window_hover").into_owned()
                                        })
                                        .clicked()
                                    {
                                        view.angle_window = window;
                                        view.draft.angle_tune =
                                            clamp_angle(window, view.draft.angle_tune);
                                    }
                                }
                            });
                            if view.angle_window == AngleRange::Super {
                                ui.label(
                                    RichText::new(crate::mouse::super_mode_note())
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                            }
                            // Mostrador do original: arrastar, digitar e presets.
                            // O byte 0x18 é o mesmo do slider que estava aqui.
                            ui.horizontal(|ui| {
                                let (min, max) = view.angle_window.bounds();
                                if let Some(angle) =
                                    angle_gauge(ui, &theme, view.draft.angle_tune, min, max)
                                {
                                    view.draft.angle_tune = clamp_angle(view.angle_window, angle);
                                }
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut view.draft.angle_tune)
                                            .range(min..=max)
                                            .speed(1)
                                            .suffix("°"),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        for preset in ANGLE_PRESETS {
                                            let inside = preset >= min && preset <= max;
                                            if ui
                                                .add_enabled(
                                                    inside,
                                                    egui::Button::new(
                                                        RichText::new(format!("{preset}°")).small(),
                                                    ),
                                                )
                                                .on_disabled_hover_text(
                                                    t!("mouse.angle_preset_hover").into_owned(),
                                                )
                                                .clicked()
                                            {
                                                view.draft.angle_tune = preset;
                                            }
                                        }
                                    });
                                    if ui
                                        .button(t!("mouse.zero_angle_button").into_owned())
                                        .on_hover_text(t!("mouse.zero_angle_hover").into_owned())
                                        .clicked()
                                    {
                                        view.draft.angle_tune = 0;
                                        view.angle_window = AngleRange::Standard;
                                    }
                                });
                            });
                        });
                    });
                    ui.label(
                        RichText::new(if debug { "0x18 SET_ANGLE_TUNE" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(
                        ui,
                        &view,
                        Field::AngleTune,
                        can_write && sensor.is_some_and(|s| s.angle_tune),
                        dry,
                        &mut action,
                    );
                    ui.end_row();
                }

                if section == MouseSection::Performance {
                    // --- always fire
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::AlwaysFire),
                        &view,
                        Field::AlwaysFire,
                    );
                    ui.add(
                        egui::DragValue::new(&mut view.draft.always_fire)
                            .range(1..=255)
                            .speed(1)
                            .suffix(" s"),
                    );
                    ui.label(
                        RichText::new(if debug { "0x0B SET_DOWNCOUNT" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::AlwaysFire, can_write, dry, &mut action);
                    ui.end_row();

                    // --- wheel release
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::WheelRelease),
                        &view,
                        Field::WheelRelease,
                    );
                    ui.add(
                        egui::Slider::new(&mut view.draft.wheel_release, 1..=255)
                            .suffix(" ms")
                            .text(t!("mouse.wheel_slider_text").into_owned()),
                    );
                    ui.label(
                        RichText::new(if debug {
                            "0x05 SET_WHEEL_RELEASE_TIME"
                        } else {
                            ""
                        })
                        .monospace()
                        .small()
                        .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::WheelRelease, can_write, dry, &mut action);
                    ui.end_row();

                    // --- kill mode
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::KillMode),
                        &view,
                        Field::KillMode,
                    );
                    checkbox(
                        ui,
                        sensor.is_some_and(|s| s.fps_20000),
                        &mut view.draft.kill_mode,
                        &t!("common.on").into_owned(),
                    );
                    ui.label(
                        RichText::new(if debug { "0x15 SET_FPS_20000" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::KillMode, can_write, dry, &mut action);
                    ui.end_row();

                    // --- 8K real (toggle de desempenho máximo)
                    field_label(ui, mouse_field_name_pt(Field::True8k), &view, Field::True8k);
                    // A explicação do 8K é tooltip, não parágrafo na linha.
                    checkbox(
                        ui,
                        true,
                        &mut view.draft.true_8k,
                        &t!("common.on").into_owned(),
                    )
                    .on_hover_text(crate::mouse_guide::max_performance_help(
                        crate::debug::enabled(),
                    ));
                    ui.label(
                        RichText::new(if debug {
                            "0x0D SET_24G_TRUE_8K · registro: 8K real no link 2.4 GHz"
                        } else {
                            ""
                        })
                        .monospace()
                        .small()
                        .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::True8k, can_write, dry, &mut action);
                    ui.end_row();

                    // --- onboard profile
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::Profile),
                        &view,
                        Field::Profile,
                    );
                    ui.add(
                        egui::DragValue::new(&mut view.draft.onboard_profile)
                            .range(0..=7)
                            .speed(1)
                            .prefix(t!("mouse.profile_prefix").into_owned()),
                    );
                    ui.label(
                        RichText::new(if debug { "0x02 SET_PROFILE" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::Profile, can_write, dry, &mut action);
                    ui.end_row();
                    // --- receiver LED
                    field_label(
                        ui,
                        mouse_field_name_pt(Field::ReceiverLed),
                        &view,
                        Field::ReceiverLed,
                    );
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            checkbox(
                                ui,
                                true,
                                &mut view.draft.led.enabled,
                                &t!("common.on").into_owned(),
                            );
                            ui.label(
                                RichText::new(t!("mouse.led_mode").into_owned())
                                    .small()
                                    .color(p.text_muted),
                            );
                            ui.add(egui::DragValue::new(&mut view.draft.led.mode).range(0..=5));
                            ui.label(
                                RichText::new(t!("mouse.led_speed").into_owned())
                                    .small()
                                    .color(p.text_muted),
                            );
                            ui.add(egui::DragValue::new(&mut view.draft.led.speed).range(0..=4));
                            ui.label(
                                RichText::new(t!("mouse.led_brightness").into_owned())
                                    .small()
                                    .color(p.text_muted),
                            );
                            ui.add(
                                egui::DragValue::new(&mut view.draft.led.brightness).range(0..=4),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("rgb").small().color(p.text_muted));
                            for (index, channel) in ["r", "g", "b"].iter().enumerate() {
                                ui.label(RichText::new(*channel).small().color(p.text_muted));
                                ui.add(
                                    egui::DragValue::new(&mut view.draft.led.rgb[index])
                                        .range(0..=255),
                                );
                            }
                        });
                    });
                    ui.label(
                        RichText::new(if debug { "0x19 SET_RECEIVER_LED" } else { "" })
                            .monospace()
                            .small()
                            .color(p.text_muted),
                    );
                    write_cell(ui, &view, Field::ReceiverLed, can_write, dry, &mut action);
                    ui.end_row();
                }
            });

        ui.add_space(6.0);
        if !view.read_any() {
            ui.label(
                RichText::new(t!("mouse.nothing_read").into_owned())
                    .small()
                    .color(p.text_muted),
            );
        }
        for reason in &view.unsupported {
            ui.label(
                RichText::new(t!("mouse.refused_line", reason = reason).into_owned())
                    .small()
                    .color(p.text_muted),
            );
        }
        if section == MouseSection::Calibration {
            self.mouse_calibration_card(ui, &board, &view);
        }
        mouse_outcome_ui(ui, &theme, self.pages.mouse.last_mouse.as_ref());
        if section == MouseSection::Magnetic {
            self.mag_live_card(ui);
            // O cartão do eixo magnético fecha a página dentro da moldura de
            // cartão: a nota "não oferece zona morta superior" fica com o
            // padding inferior do cartão, não solta abaixo dele.
            let _ = widgets::card_frame(&theme).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.mouse_magnetic_card(ui);
            });
        }

        self.pages.mouse.mouse_view = Some(view);
        if read_clicked {
            self.read_mouse_board();
        }
        if let Some(field) = action {
            if self.job.is_some() {
                self.note(false, t!("mouse.note_wait_reading").into_owned());
            } else {
                self.open_confirm_for_mouse(field);
            }
        }
    }
}

impl MousePage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.mouse` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.mouse, self);
        app.mouse_tab(ui);
        std::mem::swap(&mut app.pages.mouse, self);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_panels_partition_the_editable_fields() {
        assert_eq!(SENSOR_FIELDS.len(), 7);
        assert_eq!(PERFORMANCE_FIELDS.len(), 7);
        for (index, field) in SENSOR_FIELDS.iter().enumerate() {
            assert!(
                !SENSOR_FIELDS[..index].contains(field),
                "{field:?} repetido no painel do sensor"
            );
            assert!(
                !PERFORMANCE_FIELDS.contains(field),
                "{field:?} nos dois painéis"
            );
        }
        for (index, field) in PERFORMANCE_FIELDS.iter().enumerate() {
            assert!(
                !PERFORMANCE_FIELDS[..index].contains(field),
                "{field:?} repetido no painel de desempenho"
            );
        }
        // 7 + 7 + o LED do receptor = os 15 campos; nenhum some.
        for field in Field::ALL {
            let in_sensor = SENSOR_FIELDS.contains(&field);
            let in_performance = PERFORMANCE_FIELDS.contains(&field);
            assert!(
                in_sensor ^ in_performance ^ (field == Field::ReceiverLed),
                "{field:?} não aparece exatamente uma vez"
            );
        }
    }

    #[test]
    fn the_stage_count_is_the_byte_the_board_reported() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let fixture = MouseView::fixture(None);
        assert_eq!(declared_stage_count(&fixture), Some(4));
        assert!(stage_count_label(&fixture).contains("4 de 8"));
        let empty = MouseView::empty();
        assert_eq!(declared_stage_count(&empty), None);
        assert!(stage_count_label(&empty).contains("—"));
    }

    #[test]
    fn restoring_the_sensor_defaults_only_touches_what_the_vendor_documents() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut view = MouseView::fixture(None);
        view.draft.angle_tune = 37;
        view.angle_window = AngleRange::Super;
        view.draft.debounce = 9;
        let restore = view.restore_sensor_defaults();
        assert_eq!(restore.reset, vec![Field::AngleTune]);
        assert_eq!(view.draft.angle_tune, 0);
        assert_eq!(view.angle_window, AngleRange::Standard);
        // O que não tem default documentado não muda.
        assert_eq!(view.draft.debounce, 9);
        // Todo campo do painel aparece como mantido, com motivo não vazio.
        assert_eq!(restore.kept.len(), SENSOR_FIELDS.len());
        for kept in &restore.kept {
            assert!(!kept.reason.is_empty(), "{:?}", kept.field);
            // Só entram no painel campos que o app sabe escrever.
            assert_ne!(kept.field.set_opcode(), Field::AngleTune.set_opcode());
        }
        let line = sensor_restore_line(&restore);
        assert!(line.contains("0°"), "{line}");
        assert!(line.contains("nada foi enviado"), "{line}");
        assert!(line.contains("mantido"), "{line}");
    }

    #[test]
    fn the_two_response_modes_carry_their_register_bytes() {
        assert_eq!(crate::mouse::RESPONSE_MODES.len(), 2);
        assert_eq!(crate::mouse::RESPONSE_MODES[0].mode, KeyResponse::Stable);
        assert_eq!(crate::mouse::RESPONSE_MODES[0].byte, 0);
        assert!(crate::mouse::RESPONSE_MODES[0].label_pt.contains("Estável"));
        assert_eq!(crate::mouse::RESPONSE_MODES[1].mode, KeyResponse::Extreme);
        assert_eq!(crate::mouse::RESPONSE_MODES[1].byte, 1);
        assert!(crate::mouse::RESPONSE_MODES[1].label_pt.contains("Extremo"));
        for entry in crate::mouse::RESPONSE_MODES {
            // O rótulo mostra o valor do registro e o byte é o do codec.
            assert_eq!(entry.byte, entry.mode.byte(), "{:?}", entry.mode);
            assert!(entry.help_pt.len() > 10);
        }
    }

    #[test]
    fn the_super_mode_note_says_the_frame_does_not_change() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let note = crate::mouse::super_mode_note();
        assert!(
            note.contains("±90") || note.contains("−90° a +90°"),
            "{note}"
        );
        assert!(note.contains("0x18"), "{note}");
        assert!(note.contains("não existe segundo comando"), "{note}");
    }

    #[test]
    fn the_angle_window_starts_standard_and_clamps_before_writing() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let view = MouseView::fixture(None);
        assert_eq!(view.angle_window, AngleRange::Standard);
        assert_eq!(clamp_angle(AngleRange::Standard, 60), 45);
        assert_eq!(clamp_angle(AngleRange::Standard, -60), -45);
        assert_eq!(clamp_angle(AngleRange::Super, 60), 60);
        assert_eq!(clamp_angle(AngleRange::Super, -60), -60);
        assert_eq!(clamp_angle(AngleRange::Super, 91), 90);
        assert_eq!(angle_window_label(AngleRange::Standard), "Standard (±45°)");
        assert_eq!(angle_window_label(AngleRange::Super), "Super Mode (±90°)");
        assert!(!AngleRange::Standard.contains(60));
        assert!(AngleRange::Super.contains(60));
    }

    #[test]
    fn the_five_sections_are_the_vendor_pages_in_order() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let labels: Vec<String> = MouseSection::ALL
            .iter()
            .map(|section| section.label())
            .collect();
        assert_eq!(
            labels,
            [
                "Ponteiro",
                "Desempenho",
                "Remapeamento",
                "Magnético",
                "Calibração"
            ]
        );
        for (index, section) in MouseSection::ALL.iter().enumerate() {
            assert_eq!(section.index(), index);
        }
        let page = MousePage::default();
        assert_eq!(page.section, MouseSection::Pointer, "abre no ponteiro");
    }

    #[test]
    fn the_angle_presets_stay_inside_the_standard_window() {
        for preset in ANGLE_PRESETS {
            assert!(
                AngleRange::Standard.contains(preset),
                "preset {preset} fora de ±45°"
            );
        }
        assert!(ANGLE_PRESETS.contains(&0));
    }

    #[test]
    fn the_engineering_paragraph_moved_to_the_tooltip() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(mouse_page_help().contains("DPI"));
        assert!(write_gated_hint().contains("switch"));
        // O texto de produto da sub-página é uma linha, não o parágrafo antigo.
        assert!(
            mouse_page_help().len() > 120,
            "o tooltip guarda o parágrafo inteiro"
        );
    }

    #[test]
    fn every_mouse_checkbox_uses_the_same_widget() {
        let source = include_str!("mouse_page.rs")
            .split("mod tests {")
            .next()
            .unwrap_or("");
        assert!(
            !source.contains("ui.checkbox("),
            "uma linha ainda desenha o checkbox por fora do helper"
        );
        assert_eq!(
            source.matches("checkbox(").count(),
            7,
            "definição + os seis checkboxes das linhas do mouse"
        );
        assert!(
            source.matches("mouse.field.receiver_led").count() == 1,
            "o rótulo do LED do receptor aparece mais de uma vez"
        );
    }

    #[test]
    fn the_progress_label_never_sits_on_the_track() {
        let area = Rect::from_min_size(egui::Pos2::new(0.0, 0.0), Vec2::new(400.0, 30.0));
        for fraction in [0.0_f32, 0.25, 0.5, 1.0] {
            let geometry = progress_geometry(area, fraction);
            assert!(
                geometry.label.bottom() <= geometry.track.top(),
                "rótulo invade o trilho em {fraction}"
            );
            assert!(geometry.track.contains_rect(geometry.fill), "{fraction}");
            assert_eq!(geometry.track.height(), 10.0);
            assert_eq!(geometry.track.height(), geometry.fill.height());
        }
        // O preenchimento acompanha a fração, sem passar do trilho.
        assert_eq!(progress_geometry(area, 0.5).fill.width(), 200.0);
        assert_eq!(progress_geometry(area, 1.5).fill.width(), 400.0);
        assert_eq!(progress_geometry(area, -1.0).fill.width(), 0.0);
    }

    #[test]
    fn both_progress_bars_use_the_shared_row() {
        let source = include_str!("mouse_page.rs")
            .split("mod tests {")
            .next()
            .unwrap_or("");
        assert!(
            !source.contains("egui::ProgressBar"),
            "sobrou uma barra com texto por cima do trilho"
        );
        assert_eq!(
            source.matches("mouse_progress_bar(").count(),
            4,
            "definição + os dois cartões + o diálogo devem usar a barra comum"
        );
    }

    #[test]
    fn the_table_action_cell_fills_the_card_edge() {
        // A grade de duas colunas dentro de um cartão de 1128 px: a última
        // célula tem de chegar à borda interna (a 24 px da borda externa).
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let view = MouseView::empty();
        let mut inner_edge = 0.0_f32;
        let mut content_edge = 0.0_f32;
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    widgets::card(ui, &theme, "t", None, |ui| {
                        inner_edge = ui.max_rect().right();
                        let mut action = None;
                        egui::Grid::new("teste-coluna-acao")
                            .num_columns(4)
                            .striped(true)
                            .spacing([16.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("campo");
                                ui.label("controle");
                                ui.label("");
                                write_cell(ui, &view, Field::Dpi, false, false, &mut action);
                                ui.end_row();
                            });
                        content_edge = ui.min_rect().right();
                    });
                });
            });
            ctx.request_repaint();
        }
        assert!(
            (inner_edge - content_edge).abs() <= 1.0,
            "zebra/ação param a {} px da borda interna",
            inner_edge - content_edge
        );
    }

    #[test]
    fn the_assistant_button_gets_its_own_line_below_the_explanation() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // O cartão real, em demo: o botão é desenhado (desabilitado) e os
        // labels da explicação têm de terminar acima dele.
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.enter_mouse_demo();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1440.0, 960.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        for _ in 0..4 {
            let _ = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.mouse_diagram_card(ui);
                });
            });
            ctx.request_repaint();
        }
        let (labels, button) = app
            .pages
            .mouse
            .wizard_geometry
            .expect("o cartão não registrou o botão nem os labels");
        assert!(labels.height() > 0.0, "labels sem altura: {labels:?}");
        assert!(button.height() > 0.0, "botão sem altura: {button:?}");
        assert!(
            !button.intersects(labels),
            "o botão cobre a explicação: {button:?} × {labels:?}"
        );
        assert!(
            button.top() >= labels.bottom(),
            "o botão não está em linha própria: {button:?} × {labels:?}"
        );
    }
}
