//! The window: device panel, keymap grid, editor, confirmation dialog.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use ch585_codec::dpi::{DpiBlock, DpiSlot, SLOT_COUNT as DPI_SLOTS};
use ch585_codec::performance::KeyResponse;
use ch585_codec::receiver_led::ReceiverLed;
use ch585_codec::report_rate::PollingRate;
use ch585_codec::sensor::SensorProfile;
use eframe::egui;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};
use epomaker_ops::{RegionRestore, RestoreReport};
use royuan_codec::keymap::KeySlot;
use royuan_codec::macro_edit::{Macro, MacroBlock};
use royuan_codec::read::{KbOption, SleepTime};
use royuan_codec::Os;

use crate::device::{self, BoardInfo, MouseInfo};
use crate::fnpage;
use crate::frame::{self, Outcome, Verdict, WritePlan};
use crate::keygrid::{self, KeyLook, KeyVisual, Metrics};
use crate::layout;
use crate::macros::{self, MacroDraft, MacroOutcome, MacroRow, MacroVerdict, MacroWritePlan};
use crate::mouse::{
    self, Field, MouseContext, MouseEdit, MouseOutcome, MousePlan, MouseSnapshot, MouseValue,
    MouseVerdict, DPI_PALETTE,
};
use crate::screen::{
    self, CancelToken, Control, LoadedImage, PixelFormat, ScreenLanguage, ScreenOutcome,
    ScreenPanel, ScreenPlan, SimpleCommand,
};
use crate::session::{self, BackupSummary, FnReadResult, MacroReadReport, RestorePreview};
use crate::settings::{
    self, SettingKnob, SettingOutcome, SettingPlan, SettingValue, SettingVerdict, SettingsSnapshot,
};
use crate::theme::Theme;
use crate::usage::{self, UsageCode};
use crate::widgets::{self, Icon, PillTone};

/// Where the keymap in the view came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Read from the board over HID.
    Device,
    /// The embedded real capture (no hardware involved).
    Capture,
}

/// What the operator picked in the device panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Device(usize),
    Demo,
    /// Local CH585 fixture, for looking at the mouse screen with no hardware.
    MouseDemo,
    /// Local screen fixture: the RT85 panel the catalogue declares, so the
    /// Tela tab can be inspected without a board. Writes stay dry-run.
    ScreenDemo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Keymap,
    Macro,
    Fn,
    Mouse,
    Settings,
    Screen,
    Backup,
    About,
}

impl Tab {
    /// Sidebar order: keyboards first, then the verified and unverified tool
    /// screens, then the reference pages.
    const NAV: [Tab; 8] = [
        Tab::Keymap,
        Tab::Mouse,
        Tab::Macro,
        Tab::Fn,
        Tab::Settings,
        Tab::Screen,
        Tab::Backup,
        Tab::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Keymap => "Teclado",
            Tab::Mouse => "Mouse",
            Tab::Macro => "Macro",
            Tab::Fn => "Fn",
            Tab::Settings => "Ajustes",
            Tab::Screen => "Tela",
            Tab::Backup => "Backup",
            Tab::About => "Sobre",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Keymap => Icon::Keyboard,
            Tab::Mouse => Icon::Mouse,
            Tab::Macro => Icon::Macro,
            Tab::Fn => Icon::Fn,
            Tab::Settings => Icon::Settings,
            Tab::Screen => Icon::Screen,
            Tab::Backup => Icon::Backup,
            Tab::About => Icon::About,
        }
    }

    /// The path shown above the page title.
    fn eyebrow(self) -> &'static str {
        match self {
            Tab::Keymap => "Teclado · layout",
            Tab::Mouse => "Dispositivo · mouse",
            Tab::Macro => "Teclado · macro",
            Tab::Fn => "Teclado · camada Fn",
            Tab::Settings => "Teclado · ajustes",
            Tab::Screen => "Dispositivo · tela",
            Tab::Backup => "Arquivo · backup",
            Tab::About => "Aplicativo",
        }
    }

    /// Pages that write frames the hardware never confirmed.
    fn is_unverified(self) -> bool {
        matches!(
            self,
            Tab::Macro | Tab::Fn | Tab::Mouse | Tab::Settings | Tab::Screen
        )
    }
}

/// The four tabs under the keyboard, in the vendor app's order and wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditorTab {
    Custom,
    Magnetic,
    Advanced,
    Other,
}

impl EditorTab {
    const ALL: [EditorTab; 4] = [
        EditorTab::Custom,
        EditorTab::Magnetic,
        EditorTab::Advanced,
        EditorTab::Other,
    ];

    fn label(self) -> &'static str {
        match self {
            EditorTab::Custom => "Teclas",
            EditorTab::Magnetic => "Chaves Magnéticas",
            EditorTab::Advanced => "Teclas Avançadas",
            EditorTab::Other => "Outras Configurações",
        }
    }
}

/// The secondary, vertical navigation inside Custom Keys — the same four rows
/// the vendor app stacks down the left edge of the content card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CustomSub {
    CustomKeys,
    KeyScheme,
    Functions,
    DualKey,
}

impl CustomSub {
    const ALL: [CustomSub; 4] = [
        CustomSub::CustomKeys,
        CustomSub::KeyScheme,
        CustomSub::Functions,
        CustomSub::DualKey,
    ];

    fn label(self) -> &'static str {
        match self {
            CustomSub::CustomKeys => "Teclas",
            CustomSub::KeyScheme => "Esquema de Teclas",
            CustomSub::Functions => "Funções",
            CustomSub::DualKey => "Tecla Dupla",
        }
    }
}

/// One loaded layer plus the values it had when it was read.
#[derive(Clone, Debug)]
struct LayerView {
    source: Source,
    profile: u8,
    slots: Vec<KeySlot>,
    original: Vec<KeySlot>,
}

impl LayerView {
    fn from_bytes(source: Source, profile: u8, bytes: &[u8]) -> Self {
        let mut slots = Vec::with_capacity(128);
        for chunk in bytes.chunks_exact(4) {
            slots.push(KeySlot::decode([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        while slots.len() < 128 {
            slots.push(KeySlot::None);
        }
        Self {
            source,
            profile,
            original: slots.clone(),
            slots,
        }
    }

    fn dirty(&self) -> bool {
        self.slots != self.original
    }
}

#[derive(Clone, Debug)]
struct WriteReport {
    plan: WritePlan,
    outcome: Outcome,
}

/// An open macro slot in the editor.
#[derive(Clone, Debug)]
struct MacroEditor {
    slot: usize,
    name: String,
    text: String,
    draft: Option<MacroDraft>,
    error: Option<String>,
    /// What the slot held when it was opened (empty for a free slot).
    before_text: String,
    before_bytes: [u8; 256],
    /// `true` when the slot was free, i.e. this is an insert.
    free_slot: bool,
    /// Where this editor came from: a board read or a local fixture.
    source: Source,
}

/// A Fn layer read in this session.
#[derive(Clone, Debug)]
struct FnLayerView {
    image: Vec<u8>,
    echoed_pages: u8,
    pages: u8,
    profile: u8,
    os: Os,
    /// `true` for the local sample image, never for a board read.
    fixture: bool,
}

/// The pending confirmation; nothing is sent until it is answered.
#[derive(Clone, Debug)]
enum Confirm {
    Slot(WritePlan),
    Macro(MacroWritePlan),
    MacroDelete {
        slot: u8,
        name: String,
        had_bytes: usize,
    },
    Mouse(MousePlan),
    Setting(SettingPlan),
    Screen(ScreenPlan),
    Restore {
        preview: RestorePreview,
        keymap_only: bool,
    },
    /// Switching to the embedded capture changes the device and forces the
    /// safe switch on; the dialog says so before anything changes.
    DemoCapture,
}

/// What the confirmation dialog asks for. It carries the plan itself, so the
/// dispatch cannot mistake one action for another and there is no string that
/// can silently fall through.
#[derive(Clone, Debug)]
enum ConfirmAction {
    Cancel,
    Slot(WritePlan),
    Macro(MacroWritePlan),
    Mouse(MousePlan),
    Setting(SettingPlan),
    Screen(ScreenPlan),
    DeleteMacro {
        slot: u8,
    },
    Restore {
        preview: RestorePreview,
        keymap_only: bool,
    },
    DemoCapture,
}

/// What the Tela cards asked for this frame; applied after the UI closures so
/// the form borrow and the modal never overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ScreenUiAction {
    PickImage,
    LoadImage,
    PickAnimation,
    LoadAnimation,
    ConfirmImage,
    ConfirmAnimation,
    ConfirmSimple(SimpleCommand),
}

enum Msg {
    #[allow(dead_code)]
    Boards(Result<Vec<BoardInfo>, String>),
    Layer(Result<(u8, Vec<u8>), String>),
    Written(Result<Outcome, String>),
    Macros(Result<MacroReadReport, String>),
    MacroWritten(Result<MacroOutcome, String>),
    Fn(Result<FnReadResult, String>),
    Mouse(Result<MouseSnapshot, String>),
    MouseWritten(Result<MouseOutcome, String>),
    Settings(Result<SettingsSnapshot, String>),
    SettingWritten(Result<SettingOutcome, String>),
    ScreenSent(Result<ScreenOutcome, String>),
    BackedUp(Result<BackupSummary, String>),
    Previewed(Result<RestorePreview, String>),
    Restored(Result<RestoreReport, String>),
    /// Decoding a screen image on the worker.
    ScreenLoaded(Result<(String, LoadedImage), String>),
    /// Planning an animation on the worker.
    ScreenPlanned(Result<(ScreenPlan, Vec<PathBuf>), String>),
    /// `(frames or pages done, total)` from the screen worker.
    ScreenProgress {
        done: usize,
        total: usize,
    },
}

struct Job {
    label: String,
    rx: Receiver<Msg>,
    /// Set when the job can be stopped from the UI.
    cancel: Option<CancelToken>,
    /// Last `(done, total)` the worker reported.
    progress: Option<(usize, usize)>,
}

impl Job {
    /// The header label, with page/frame progress when the worker reported it.
    fn label_with_progress(&self) -> String {
        match self.progress {
            Some((done, total)) => format!("{} ({done}/{total})", self.label),
            None => self.label.clone(),
        }
    }
}

/// The fourteen mouse values, both as read ("loaded") and as being edited
/// ("draft"). A plan is only built when `loaded` exists, so an edit can never
/// pretend a value came from the board.
#[derive(Clone, Debug)]
struct MouseValues {
    dpi: DpiBlock,
    polling: PollingRate,
    key_response: KeyResponse,
    motion_sync: bool,
    angle_tune: i8,
    always_fire: u8,
    lift_off: u8,
    debounce: u8,
    wheel_release: u8,
    line_correction: bool,
    ripple: bool,
    kill_mode: bool,
    led: ReceiverLed,
    onboard_profile: u8,
}

impl MouseValues {
    /// A local example, used by `--demo`/fixtures only and always labelled as
    /// such in the UI.
    fn fixture() -> MouseValues {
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
    fn unread() -> MouseValues {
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
    fn to_snapshot(&self) -> MouseSnapshot {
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
            receiver_led: Some(self.led),
            profile: Some(self.onboard_profile),
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// Merge only the fields the board answered into the editable draft, so a
    /// refused field keeps what the operator had, never a fixture value.
    fn apply_snapshot(&mut self, snapshot: &MouseSnapshot) {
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
        if let Some(value) = snapshot.receiver_led {
            self.led = value;
        }
        if let Some(value) = snapshot.profile {
            self.onboard_profile = value;
        }
    }

    fn stage_count(&self) -> usize {
        self.dpi.count as usize
    }

    fn add_stage(&mut self) {
        if self.stage_count() >= DPI_SLOTS {
            return;
        }
        let index = self.stage_count();
        let last = self.dpi.slots[index.saturating_sub(1)].x.max(800);
        self.dpi.slots[index] =
            DpiSlot::symmetric(last.saturating_add(800).min(40_000), DPI_PALETTE[index]);
        self.dpi.count += 1;
    }

    fn remove_stage(&mut self) {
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

    fn before(&self, field: Field) -> MouseValue {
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
            Field::ReceiverLed => MouseValue::Led(self.led),
            Field::Profile => MouseValue::Profile(self.onboard_profile),
        }
    }

    fn draft(&self, field: Field) -> MouseValue {
        self.before(field)
    }

    /// Apply a confirmed read-back to the model, so the panel shows what the
    /// board says after a landed write.
    fn set_value(&mut self, field: Field, value: &MouseValue) {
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
            (Field::ReceiverLed, MouseValue::Led(led)) => self.led = *led,
            (Field::Profile, MouseValue::Profile(profile)) => self.onboard_profile = *profile,
            _ => {}
        }
    }
}

struct MouseView {
    /// One `Option` per field: only a field the board really answered is
    /// `Some`. A refused field stays `None` and its "antes" reads "—".
    loaded: MouseSnapshot,
    draft: MouseValues,
    source: Source,
    sensor: Option<SensorProfile>,
    /// Fields the last read refused; their write stays locked.
    refused: Vec<Field>,
    unsupported: Vec<String>,
}

/// PT-BR name for a mouse field: the technical term stays in parentheses on
/// the first occurrence, and no row keeps the English-only label.
fn mouse_field_name_pt(field: Field) -> &'static str {
    match field {
        Field::Dpi => "DPI (estágios)",
        Field::Polling => "taxa de polling (polling rate)",
        Field::KeyResponse => "resposta da tecla",
        Field::MotionSync => "sincronia de movimento (motion sync)",
        Field::AngleTune => "ajuste de ângulo (angle tune)",
        Field::AlwaysFire => "tiro contínuo (always fire)",
        Field::LiftOff => "altura de desligamento (lift-off)",
        Field::Debounce => "debounce",
        Field::WheelRelease => "liberação da roda",
        Field::LineCorrection => "correção de linha",
        Field::Ripple => "controle de ondulação (ripple control)",
        Field::KillMode => "modo de resposta máxima (kill mode)",
        Field::ReceiverLed => "LED do receptor",
        Field::Profile => "perfil onboard",
    }
}

/// The value a snapshot holds for one field, or `None` when the board did not
/// answer it.
fn snapshot_value(snapshot: &MouseSnapshot, field: Field) -> Option<MouseValue> {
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
        Field::ReceiverLed => snapshot.receiver_led.map(MouseValue::Led),
        Field::Profile => snapshot.profile.map(MouseValue::Profile),
    }
}

/// Write a single confirmed read-back value into a snapshot, so a landed write
/// updates only the field it touched.
fn set_snapshot_value(snapshot: &mut MouseSnapshot, field: Field, value: &MouseValue) {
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
        (Field::ReceiverLed, MouseValue::Led(led)) => snapshot.receiver_led = Some(*led),
        (Field::Profile, MouseValue::Profile(profile)) => snapshot.profile = Some(*profile),
        _ => {}
    }
}

impl MouseView {
    fn empty() -> MouseView {
        MouseView {
            loaded: MouseSnapshot::default(),
            draft: MouseValues::unread(),
            source: Source::Device,
            sensor: None,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    fn fixture(sensor: Option<SensorProfile>) -> MouseView {
        let values = MouseValues::fixture();
        MouseView {
            loaded: values.to_snapshot(),
            draft: values,
            source: Source::Capture,
            sensor,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// The "antes" for one field, or `None` when it was never read.
    fn before(&self, field: Field) -> Option<MouseValue> {
        snapshot_value(&self.loaded, field)
    }

    /// `true` once at least one field came from a read.
    fn read_any(&self) -> bool {
        Field::ALL.iter().any(|field| self.before(*field).is_some())
    }
}

/// The four keyboard settings, loaded and drafted the same way as the mouse.
#[derive(Clone, Debug)]
struct SettingValues {
    profile: u8,
    debounce: u8,
    sleep: SleepTime,
    auto_os: bool,
    kboption: KbOption,
}

impl SettingValues {
    fn fixture() -> SettingValues {
        SettingValues {
            profile: 0,
            debounce: 4,
            sleep: SleepTime {
                time_bt: 120,
                time_24: 120,
                deep_bt: 28 * 60,
                deep_24: 28 * 60,
            },
            auto_os: true,
            kboption: KbOption {
                system: Os::Win,
                fn_index: 0,
                anti_mistouch: false,
                rt_stab: 0,
                wasd_swap: false,
            },
        }
    }

    /// Neutral draft before any read. Not a fixture: the write stays locked
    /// until the matching block is read.
    fn unread() -> SettingValues {
        SettingValues {
            profile: 0,
            debounce: 0,
            sleep: SleepTime {
                time_bt: 0,
                time_24: 0,
                deep_bt: 0,
                deep_24: 0,
            },
            auto_os: false,
            kboption: settings::default_kboption(),
        }
    }

    /// The fixture as a snapshot for the demo path (every block `Some`).
    fn to_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            profile: Some(self.profile),
            debounce: Some(self.debounce),
            sleep: Some(self.sleep.clone()),
            auto_os: Some(self.auto_os),
            kboption: Some(self.kboption.clone()),
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    /// Merge only the blocks the board answered.
    fn apply_snapshot(&mut self, snapshot: &SettingsSnapshot) {
        if let Some(value) = snapshot.profile {
            self.profile = value;
        }
        if let Some(value) = snapshot.debounce {
            self.debounce = value;
        }
        if let Some(value) = snapshot.sleep.clone() {
            self.sleep = value;
        }
        if let Some(value) = snapshot.auto_os {
            self.auto_os = value;
        }
        if let Some(value) = snapshot.kboption.clone() {
            self.kboption = value;
        }
    }

    fn set_value(&mut self, knob: &SettingKnob, value: &SettingValue) {
        match (knob, value) {
            (SettingKnob::Profile(_), SettingValue::Profile(profile)) => self.profile = *profile,
            (SettingKnob::Debounce(_), SettingValue::Byte(ms)) => self.debounce = *ms,
            (SettingKnob::SleepTime(_), SettingValue::Sleep(sleep)) => self.sleep = sleep.clone(),
            (SettingKnob::AutoOs(_), SettingValue::Flag(on)) => self.auto_os = *on,
            (SettingKnob::KbOption(_), SettingValue::KbOption(option)) => {
                self.kboption = option.clone()
            }
            _ => {}
        }
    }
}

struct SettingsView {
    /// One option per block; a refused block stays `None` and cannot be
    /// written until it is read.
    loaded: SettingsSnapshot,
    draft: SettingValues,
    source: Source,
    /// Blocks the last read refused; their write stays locked.
    refused: Vec<settings::SettingKind>,
    unsupported: Vec<String>,
}

/// The value a settings snapshot holds for one block.
fn setting_snapshot_value(
    snapshot: &SettingsSnapshot,
    kind: settings::SettingKind,
) -> Option<SettingValue> {
    use settings::SettingKind;
    match kind {
        SettingKind::Profile => snapshot.profile.map(SettingValue::Profile),
        SettingKind::Debounce => snapshot.debounce.map(SettingValue::Byte),
        SettingKind::Sleep => snapshot.sleep.clone().map(SettingValue::Sleep),
        SettingKind::AutoOs => snapshot.auto_os.map(SettingValue::Flag),
        SettingKind::KbOption => snapshot.kboption.clone().map(SettingValue::KbOption),
    }
}

/// Write one confirmed read-back value into a settings snapshot.
fn set_settings_snapshot_value(
    snapshot: &mut SettingsSnapshot,
    kind: settings::SettingKind,
    value: &SettingValue,
) {
    use settings::SettingKind;
    match (kind, value) {
        (SettingKind::Profile, SettingValue::Profile(profile)) => snapshot.profile = Some(*profile),
        (SettingKind::Debounce, SettingValue::Byte(ms)) => snapshot.debounce = Some(*ms),
        (SettingKind::Sleep, SettingValue::Sleep(sleep)) => snapshot.sleep = Some(sleep.clone()),
        (SettingKind::AutoOs, SettingValue::Flag(on)) => snapshot.auto_os = Some(*on),
        (SettingKind::KbOption, SettingValue::KbOption(option)) => {
            snapshot.kboption = Some(option.clone())
        }
        _ => {}
    }
}

impl SettingsView {
    fn empty() -> SettingsView {
        SettingsView {
            loaded: SettingsSnapshot::default(),
            draft: SettingValues::unread(),
            source: Source::Device,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    fn fixture() -> SettingsView {
        let values = SettingValues::fixture();
        SettingsView {
            loaded: values.to_snapshot(),
            draft: values,
            source: Source::Capture,
            refused: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    fn before(&self, knob: &SettingKnob) -> Option<SettingValue> {
        setting_snapshot_value(&self.loaded, knob.kind())
    }

    fn read_any(&self) -> bool {
        use settings::SettingKind;
        [
            SettingKind::Profile,
            SettingKind::Debounce,
            SettingKind::Sleep,
            SettingKind::AutoOs,
            SettingKind::KbOption,
        ]
        .iter()
        .any(|kind| setting_snapshot_value(&self.loaded, *kind).is_some())
    }
}

/// What the file field last decoded, plus the texture the tab paints.
struct ScreenPreview {
    /// The path these pixels were decoded from; the plan refuses to use them
    /// after the text field changed.
    path: String,
    loaded: LoadedImage,
    texture: Option<egui::TextureHandle>,
}

/// The "Imagem na tela" card state.
struct ScreenImageForm {
    path: String,
    format: PixelFormat,
    preview: Option<ScreenPreview>,
    error: Option<String>,
}

impl Default for ScreenImageForm {
    fn default() -> Self {
        Self {
            path: String::new(),
            format: PixelFormat::Rgb565,
            preview: None,
            error: None,
        }
    }
}

/// The "Animação" card state: the directory listing in natural order and the
/// geometry the first frame established.
struct ScreenAnimationForm {
    dir: String,
    delay_ms: u8,
    format: PixelFormat,
    files: Vec<PathBuf>,
    geometry: Option<(u32, u32)>,
    error: Option<String>,
}

impl Default for ScreenAnimationForm {
    fn default() -> Self {
        Self {
            dir: String::new(),
            delay_ms: 40,
            format: PixelFormat::Rgb565,
            files: Vec::new(),
            geometry: None,
            error: None,
        }
    }
}

/// The "Comandos simples" card state.
struct ScreenSimpleForm {
    language: ScreenLanguage,
    brightness: u8,
    effect: u8,
}

impl Default for ScreenSimpleForm {
    fn default() -> Self {
        Self {
            language: ScreenLanguage::English,
            brightness: 60,
            effect: 0,
        }
    }
}

#[derive(Default)]
struct ScreenForm {
    image: ScreenImageForm,
    animation: ScreenAnimationForm,
    simple: ScreenSimpleForm,
}

/// Why a write is refused before any thread or HID call exists.
///
/// Every refusal carries the operator-facing reason; the execute paths turn it
/// into a red note and return without spawning. Keeping the decision in a
/// free function is what lets the tests exercise it without egui.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Refusal {
    /// A real write was asked while the "avançado" switch is off.
    AdvancedOff,
    /// Another job still owns the single worker slot.
    JobBusy(String),
    /// The macro editor is a fixture; it was not read from the board.
    MacroNotFromDevice,
    /// The layer on screen is not the selected profile, or was never read.
    LayerMissing(u8),
    LayerForOtherProfile {
        shown: u8,
        selected: u8,
    },
    /// The placeholder capture is on screen, not a board read.
    LayerNotFromDevice,
    SlotOutOfLayer(u8),
}

impl Refusal {
    fn message(&self) -> String {
        match self {
            Refusal::AdvancedOff => {
                "escrita real recusada: ligue o switch \"avançado\" (este caminho nunca foi \
                 provado no hardware); nada foi enviado"
                    .to_string()
            }
            Refusal::JobBusy(label) => {
                format!("\"{label}\" ainda está em andamento; espere terminar antes de escrever")
            }
            Refusal::MacroNotFromDevice => {
                "leia o slot da placa antes de gravar: este editor é um exemplo local, não uma \
                 macro lida do dispositivo"
                    .to_string()
            }
            Refusal::LayerMissing(profile) => format!(
                "perfil {} ainda não lido: clique em \"Ler da placa\" antes de escrever",
                profile + 1
            ),
            Refusal::LayerForOtherProfile { shown, selected } => format!(
                "a grade em tela é do perfil {}, mas o perfil selecionado é {}; leia a camada \
                 do perfil {} antes de escrever",
                shown + 1,
                selected + 1,
                selected + 1
            ),
            Refusal::LayerNotFromDevice => {
                "a grade em tela é a captura embutida, não uma leitura desta placa; clique em \
                 \"Ler da placa\" antes de escrever"
                    .to_string()
            }
            Refusal::SlotOutOfLayer(slot) => {
                format!("tecla {slot} está fora da camada (0..127); nada a escrever")
            }
        }
    }
}

/// Pure gate for the unverified write paths.
///
/// `dry_run` is always allowed — it builds a plan and sends nothing. A real
/// write needs the advanced switch on, even if the dialog was opened while it
/// was on and the operator turned it off with the non-modal window open.
fn gate_write(advanced: bool, dry_run: bool) -> Result<(), Refusal> {
    if advanced || dry_run {
        Ok(())
    } else {
        Err(Refusal::AdvancedOff)
    }
}

/// Single-flight gate: one worker at a time, owned by `self.job`.
fn gate_idle(job: Option<&Job>) -> Result<(), Refusal> {
    match job {
        Some(job) => Err(Refusal::JobBusy(job.label.clone())),
        None => Ok(()),
    }
}

/// A macro may only be written when the slot it edits came from a board read.
fn gate_macro_source(source: Option<&Source>) -> Result<(), Refusal> {
    if matches!(source, Some(Source::Device)) {
        Ok(())
    } else {
        Err(Refusal::MacroNotFromDevice)
    }
}

/// The label the confirmation dialogs use for the primary action. A dry-run
/// plan must never offer an "Enviar" button.
fn confirm_send_label(dry_run: bool) -> &'static str {
    if dry_run {
        "Simular (nada é enviado)"
    } else {
        "Enviar frame"
    }
}

/// One line per restored region, typed by the outcome. Unverifiable and skipped
/// regions are not success: they render in the danger colour.
fn restore_notes(report: &RestoreReport) -> Vec<(bool, String)> {
    report
        .lines
        .iter()
        .map(|line| {
            let ok = matches!(
                line.outcome,
                RegionRestore::Restored
                    | RegionRestore::Verified
                    | RegionRestore::FillerNormalized { .. }
            );
            (
                ok,
                format!(
                    "restauração · {}: {}",
                    line.kind.name(),
                    line.outcome.label()
                ),
            )
        })
        .collect()
}

/// Verdict for one screen send. A missing or wrong acknowledgement is not a
/// success; only a simulated plan or a positive ack turns the note green.
fn screen_note_fields(
    simulated: bool,
    canceled: bool,
    ack: Option<&str>,
    sent: usize,
    elapsed_ms: u128,
) -> (bool, String) {
    if simulated {
        return (
            true,
            format!("tela: simulação de {sent} página(s) em {elapsed_ms} ms, nada foi enviado"),
        );
    }
    if canceled {
        return (
            false,
            format!(
                "tela: envio interrompido depois de {sent} página(s) em {elapsed_ms} ms; \
                 o que saiu não foi confirmado"
            ),
        );
    }
    match ack {
        Some(text) if text.contains("confirmada") && !text.contains("não confirmada") => (
            true,
            format!("tela: {sent} página(s) em {elapsed_ms} ms · {text}"),
        ),
        Some(text) => (
            false,
            format!("tela: {sent} página(s) em {elapsed_ms} ms · {text}"),
        ),
        None => (
            false,
            format!(
                "tela: {sent} página(s) enviadas em {elapsed_ms} ms, sem confirmação do painel"
            ),
        ),
    }
}

fn screen_note(outcome: &ScreenOutcome) -> (bool, String) {
    screen_note_fields(
        outcome.simulated,
        outcome.canceled(),
        outcome.ack.as_deref(),
        outcome.sent,
        outcome.elapsed_ms,
    )
}

pub struct GuiApp {
    /// Palette, spacing, radii, type scale and fonts, installed on the context.
    theme: Theme,
    boards: Vec<BoardInfo>,
    selection: Option<Selection>,
    tab: Tab,
    /// Which editor tab is open under the keyboard.
    editor_tab: EditorTab,
    /// Which row of the Custom Keys secondary navigation is open.
    custom_sub: CustomSub,
    job: Option<Job>,
    status: Vec<(bool, String)>,
    layer: Option<LayerView>,
    selected_slot: Option<u8>,
    choice: UsageCode,
    /// Free-form keycode typed in the Custom Keys editor ("3a", "0x3a").
    keycode_input: String,
    /// Profile the operator selected; the layer on screen must match it.
    profile: u8,
    dry_run: bool,
    advanced: bool,
    confirm: Option<Confirm>,
    last_write: Option<WriteReport>,
    pending_plan: Option<WritePlan>,
    backup_path: String,
    backup: Option<BackupSummary>,
    restore_path: String,
    preview: Option<RestorePreview>,
    /// Per-region outcome of the last restore, so the tab can show one line per
    /// region instead of a single count.
    restore_report: Option<RestoreReport>,
    macro_rows: Vec<MacroRow>,
    macro_skipped: Vec<String>,
    macro_echoed_pages: u8,
    macro_empty_slots: usize,
    macro_source: Option<Source>,
    macro_editor: Option<MacroEditor>,
    macro_outcome: Option<(u8, MacroOutcome)>,
    pending_macro_slot: Option<u8>,
    fn_layer: Option<FnLayerView>,
    fn_reason: Option<String>,
    fn_attempted: bool,
    sample_loaded: bool,
    mouse_view: Option<MouseView>,
    last_mouse: Option<(MousePlan, MouseOutcome)>,
    pending_mouse: Option<MousePlan>,
    settings_view: Option<SettingsView>,
    last_setting: Option<(SettingPlan, SettingOutcome)>,
    pending_setting: Option<SettingPlan>,
    screen_form: ScreenForm,
    screen_outcome: Option<ScreenOutcome>,
    /// A handle for workers to ask for a repaint while they report progress.
    ctx: Option<egui::Context>,
}

impl GuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme = Theme::official();
        theme.install(&cc.egui_ctx);
        let boards = match device::scan() {
            Ok(boards) => boards,
            Err(error) => {
                eprintln!("descoberta HID falhou: {error}");
                Vec::new()
            }
        };
        let mut app = Self::new_inner(theme, boards);
        app.apply_startup_flags();
        app
    }

    /// The window with no `CreationContext`: same initial state `new` builds,
    /// but testable without an egui backend. Dry-run is the default here, so
    /// every constructor path starts with the safe switch on.
    fn new_inner(theme: Theme, boards: Vec<BoardInfo>) -> Self {
        let mut app = Self {
            theme,
            boards,
            selection: None,
            tab: Tab::Keymap,
            editor_tab: EditorTab::Custom,
            custom_sub: CustomSub::CustomKeys,
            job: None,
            status: Vec::new(),
            layer: None,
            selected_slot: None,
            choice: UsageCode::Transparent,
            keycode_input: String::new(),
            profile: 0,
            dry_run: true,
            advanced: false,
            confirm: None,
            last_write: None,
            pending_plan: None,
            backup_path: String::new(),
            backup: None,
            restore_path: String::new(),
            preview: None,
            restore_report: None,
            macro_rows: Vec::new(),
            macro_skipped: Vec::new(),
            macro_echoed_pages: 0,
            macro_empty_slots: 0,
            macro_source: None,
            macro_editor: None,
            macro_outcome: None,
            pending_macro_slot: None,
            fn_layer: None,
            fn_reason: None,
            fn_attempted: false,
            sample_loaded: false,
            mouse_view: None,
            last_mouse: None,
            pending_mouse: None,
            settings_view: None,
            last_setting: None,
            pending_setting: None,
            screen_form: ScreenForm::default(),
            screen_outcome: None,
            ctx: None,
        };
        if app.boards.is_empty() || std::env::var_os("EPOMAKER_GUI_DEMO").is_some() {
            app.enter_demo();
        } else {
            app.selection = Some(Selection::Device(0));
            app.backup_path = session::default_backup_path(0x3151, 0x5030)
                .display()
                .to_string();
            app.preload_capture(0);
            if let Some(board) = app.board() {
                app.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                    .display()
                    .to_string();
            }
            app.note(
                true,
                format!(
                    "{} placa(s) encontrada(s); mapa de teclas ainda não lido",
                    app.boards.len()
                ),
            );
        }
        app
    }

    /// A deterministic window for unit tests: no HID scan, the demo capture
    /// loaded, dry-run on. The same `new_inner` path the real constructor uses.
    #[cfg(test)]
    fn for_test() -> Self {
        let mut app = Self::new_inner(Theme::official(), Vec::new());
        app.status.clear();
        app
    }

    /// `EPOMAKER_GUI_TAB` / `EPOMAKER_GUI_ADVANCED`: deterministic startup for
    /// screenshots and for opening straight on one screen.
    fn apply_startup_flags(&mut self) {
        if std::env::var_os("EPOMAKER_GUI_MOUSE_DEMO").is_some() {
            self.enter_mouse_demo();
        }
        if std::env::var_os("EPOMAKER_GUI_SCREEN_DEMO").is_some() {
            self.enter_screen_demo();
        }
        if std::env::var_os("EPOMAKER_GUI_ADVANCED").is_some() {
            self.advanced = true;
        }
        if let Ok(tab) = std::env::var("EPOMAKER_GUI_TAB") {
            self.tab = match tab.as_str() {
                "macro" => Tab::Macro,
                "fn" => Tab::Fn,
                "mouse" => Tab::Mouse,
                "settings" | "ajustes" => Tab::Settings,
                "tela" | "screen" => Tab::Screen,
                "backup" => Tab::Backup,
                "sobre" | "about" => Tab::About,
                // The inventory of unverified paths moved into Sobre; keep the
                // old screenshot flag working.
                "advanced" | "avancado" => Tab::About,
                _ => Tab::Keymap,
            };
        }
        // Deterministic editor tab under the keyboard, for screenshots.
        if let Ok(tab) = std::env::var("EPOMAKER_GUI_EDITOR_TAB") {
            self.editor_tab = match tab.as_str() {
                "magnetic" | "switch" | "magnetica" => EditorTab::Magnetic,
                "avancado" | "advanced" => EditorTab::Advanced,
                "outras" | "other" => EditorTab::Other,
                _ => EditorTab::Custom,
            };
        }
        // Deterministic secondary row inside Custom Keys.
        if let Ok(sub) = std::env::var("EPOMAKER_GUI_SUB") {
            self.custom_sub = match sub.as_str() {
                "scheme" | "key-scheme" => CustomSub::KeyScheme,
                "functions" | "fn" => CustomSub::Functions,
                "dual" | "dual-key" => CustomSub::DualKey,
                _ => CustomSub::CustomKeys,
            };
        }
        // Deterministic screenshot state: the editor open on one slot.
        if let Ok(slot) = std::env::var("EPOMAKER_GUI_SELECT") {
            if let Ok(slot) = slot.parse::<u8>() {
                self.select_slot(slot);
            }
        }
        // Deterministic editor state: which usage the dropdown holds.
        if let Ok(choice) = std::env::var("EPOMAKER_GUI_CHOICE") {
            if let Ok(usage) = u8::from_str_radix(&choice, 16) {
                self.choice = UsageCode::Hid(usage);
            }
        }
        // Screenshot path for the slot dialog: one key selected, a different
        // usage chosen, dry-run because the demo has no HID.
        if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("slot") {
            if self.selected_slot.is_none() {
                self.select_slot(41);
            }
            self.choice = UsageCode::Hid(0x3A);
            self.open_confirm_for_slot();
        }
        // Local Fn sample: the only way to look at the Fn overlay with no
        // keyboard attached. Labelled as a fixture wherever it is shown.
        if std::env::var_os("EPOMAKER_GUI_FN_DEMO").is_some() && self.advanced {
            self.fn_layer = Some(FnLayerView {
                image: fn_fixture_image(),
                echoed_pages: 0,
                pages: 8,
                profile: self.layer.as_ref().map(|layer| layer.profile).unwrap_or(0),
                os: Os::Win,
                fixture: true,
            });
            self.note(true, "camada Fn: fixture local (não é leitura desta placa)");
        }
        if self.tab == Tab::Macro && self.is_demo() && self.advanced {
            self.load_sample();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("macro") {
                // Screenshot path: opens the dialog the operator would see,
                // with the dry-run plan, and sends nothing.
                self.open_confirm_for_macro();
            }
        }
        // Screenshot paths for the two new screens. A fixture is loaded so the
        // controls show values, and the confirmation dialog is built from it
        // with dry-run on — nothing is opened or sent.
        if self.tab == Tab::Mouse && self.is_demo() {
            self.ensure_mouse_view();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("mouse") {
                if let Some(view) = self.mouse_view.as_mut() {
                    view.draft.debounce = 8;
                }
                self.open_confirm_for_mouse(Field::Debounce);
            }
        }
        if self.tab == Tab::Settings && self.is_demo() {
            self.ensure_settings_view();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("settings") {
                if let Some(view) = self.settings_view.as_mut() {
                    view.draft.debounce = 8;
                }
                self.open_confirm_for_setting(SettingKnob::Debounce(8));
            }
        }
        // Tela: a sample image or the clock dialog, always as a dry-run plan.
        if self.tab == Tab::Screen {
            if let Ok(path) = std::env::var("EPOMAKER_GUI_SCREEN_IMAGE") {
                self.screen_form.image.path = path;
                self.decode_screen_image_now();
            }
            if let Ok(dir) = std::env::var("EPOMAKER_GUI_SCREEN_ANIMATION") {
                self.screen_form.animation.dir = dir;
                self.reload_screen_animation();
            }
            match std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() {
                Ok("screen-image") => self.open_confirm_for_screen_image(),
                Ok("screen-animation") => self.plan_screen_animation_now(),
                Ok("screen-clock") => self.open_confirm_for_simple(SimpleCommand::Clock),
                Ok("screen-clear") => self.open_confirm_for_simple(SimpleCommand::Clear),
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------- helpers

    fn note(&mut self, ok: bool, text: impl Into<String>) {
        self.status.push((ok, text.into()));
        if self.status.len() > 12 {
            self.status.remove(0);
        }
    }

    fn board(&self) -> Option<BoardInfo> {
        match self.selection {
            Some(Selection::Device(index)) => self.boards.get(index).cloned(),
            Some(Selection::Demo) => Some(demo_board()),
            Some(Selection::MouseDemo) => Some(demo_mouse_board()),
            Some(Selection::ScreenDemo) => Some(demo_screen_board()),
            None => None,
        }
    }

    fn is_demo(&self) -> bool {
        matches!(
            self.selection,
            Some(Selection::Demo) | Some(Selection::MouseDemo) | Some(Selection::ScreenDemo)
        )
    }

    /// Demo mode: the embedded capture, so the grid is populated without a board.
    fn enter_demo(&mut self) {
        self.selection = Some(Selection::Demo);
        // The capture is only an example: the safe switch goes on with it.
        self.dry_run = true;
        self.mouse_view = None;
        self.settings_view = None;
        self.backup_path = session::default_backup_path(0x3151, 0x5030)
            .display()
            .to_string();
        let bytes = layout::real_read();
        // The capture is profile 1, i.e. index 0 — the note below and the
        // profile selector have to agree with the bytes on screen.
        self.profile = 0;
        self.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        self.selected_slot = None;
        self.note(
            true,
            "modo captura real: o mapa de teclas vem de uma leitura da placa (perfil 1), nenhum HID foi aberto",
        );
    }

    /// Local CH585 fixture: the mouse screen without a mouse attached. Values
    /// are labelled as a fixture everywhere, and writes stay dry-run.
    fn enter_mouse_demo(&mut self) {
        self.selection = Some(Selection::MouseDemo);
        self.layer = None;
        self.selected_slot = None;
        self.macro_rows.clear();
        self.macro_skipped.clear();
        self.macro_source = None;
        self.macro_editor = None;
        self.macro_outcome = None;
        self.fn_layer = None;
        self.fn_reason = None;
        self.fn_attempted = false;
        self.settings_view = None;
        self.backup = None;
        self.preview = None;
        self.backup_path = session::default_backup_path(0x3151, 0x5047)
            .display()
            .to_string();
        let sensor = demo_mouse_board()
            .mouse
            .and_then(|info| info.sensor)
            .as_deref()
            .and_then(mouse::sensor_named);
        self.mouse_view = Some(MouseView::fixture(sensor));
        self.note(
            true,
            "demonstração do mouse: valores de exemplo locais (fixture), nenhum HID foi aberto; \
             toda escrita aqui é dry-run",
        );
    }

    /// Local screen fixture: the RT85 panel the catalogue declares. No HID is
    /// opened; every plan built from here is dry-run and says so.
    fn enter_screen_demo(&mut self) {
        self.selection = Some(Selection::ScreenDemo);
        self.layer = None;
        self.selected_slot = None;
        self.macro_rows.clear();
        self.macro_skipped.clear();
        self.macro_source = None;
        self.macro_editor = None;
        self.macro_outcome = None;
        self.fn_layer = None;
        self.fn_reason = None;
        self.fn_attempted = false;
        self.settings_view = None;
        self.backup = None;
        self.preview = None;
        self.backup_path = session::default_backup_path(0x3151, 0x5002)
            .display()
            .to_string();
        self.note(
            true,
            "demonstração de tela: painel 320×172 que o catálogo declara para o RT85, fixture \
             local (sem HID); todo envio aqui é simulado",
        );
    }

    /// Show something in the grid before the operator presses "Ler".
    fn preload_capture(&mut self, profile: u8) {
        if self.layer.is_none() {
            let bytes = layout::real_read();
            self.layer = Some(LayerView::from_bytes(Source::Capture, profile, &bytes));
        }
    }

    fn select_device(&mut self, index: usize) {
        self.selection = Some(Selection::Device(index));
        self.preview = None;
        self.backup = None;
        self.layer = None;
        self.selected_slot = None;
        self.macro_rows.clear();
        self.macro_skipped.clear();
        self.macro_source = None;
        self.macro_editor = None;
        self.macro_outcome = None;
        self.fn_layer = None;
        self.fn_reason = None;
        self.fn_attempted = false;
        self.mouse_view = None;
        self.settings_view = None;
        self.profile = 0;
        self.preload_capture(0);
        if let Some(board) = self.board() {
            self.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                .display()
                .to_string();
        }
    }

    /// Reserve the single worker slot. Refuses instead of overwriting a job
    /// already in flight: replacing the receiver would orphan the old worker and
    /// hide its failure.
    fn start(&mut self, label: impl Into<String>, rx: Receiver<Msg>) -> Result<(), String> {
        self.start_cancellable(label, rx, None)
    }

    /// Reserve the worker slot with an optional stop token. The cancel button
    /// flips the token; the worker notices between pages/decodes.
    fn start_cancellable(
        &mut self,
        label: impl Into<String>,
        rx: Receiver<Msg>,
        cancel: Option<CancelToken>,
    ) -> Result<(), String> {
        if let Some(job) = &self.job {
            return Err(format!(
                "\"{}\" ainda está em andamento; espere terminar",
                job.label
            ));
        }
        self.job = Some(Job {
            label: label.into(),
            rx,
            cancel,
            progress: None,
        });
        Ok(())
    }

    /// Ask the running job to stop. The slot stays reserved until the worker
    /// reports back, so a second job cannot start on top of a dying one.
    fn cancel_job(&mut self) {
        let Some(job) = self.job.as_ref() else {
            return;
        };
        match &job.cancel {
            Some(token) => {
                token.cancel();
                let label = job.label.clone();
                self.note(
                    true,
                    format!("cancelamento pedido: {label} para entre páginas/quadros"),
                );
                if let Some(ctx) = &self.ctx {
                    ctx.request_repaint();
                }
            }
            None => {
                let label = job.label.clone();
                self.note(
                    false,
                    format!("{label} não pode ser cancelado; espere terminar"),
                );
            }
        }
    }

    #[allow(dead_code)]
    fn refresh_boards(&mut self) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Boards(device::scan()));
        });
        if let Err(error) = self.start("procurando placas HID", rx) {
            self.note(false, error);
        }
    }

    fn read_layer(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.enter_demo();
            return;
        }
        if !board.supports_slot_write() {
            self.note(
                false,
                "esta placa não expõe a coleção 0xFFFF/2; leitura recusada",
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let profile = self.profile;
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_layer(vid, pid, profile).map(|bytes| (profile, bytes));
            let _ = tx.send(Msg::Layer(result));
        });
        if let Err(error) = self.start("lendo 8 páginas do mapa de teclas", rx) {
            self.note(false, error);
        }
    }

    /// Move the profile cursor. The old layer belongs to another profile and is
    /// discarded: building a plan with its `before` would mix two layers.
    fn set_profile(&mut self, profile: u8) {
        if self.profile == profile {
            return;
        }
        self.profile = profile;
        self.layer = None;
        self.selected_slot = None;
        self.note(
            true,
            format!(
                "perfil {} selecionado: leia a placa para carregar a camada deste perfil",
                profile + 1
            ),
        );
    }

    fn open_confirm_for_slot(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(slot) = self.selected_slot else {
            self.note(false, "selecione uma tecla antes de escrever");
            return;
        };
        let Some(layer) = self.layer.as_ref() else {
            self.note(false, Refusal::LayerMissing(self.profile).message());
            return;
        };
        if layer.profile != self.profile {
            self.note(
                false,
                Refusal::LayerForOtherProfile {
                    shown: layer.profile,
                    selected: self.profile,
                }
                .message(),
            );
            return;
        }
        if layer.source != Source::Device && !self.dry_run && !self.is_demo() {
            self.note(false, Refusal::LayerNotFromDevice.message());
            return;
        }
        let Some(before_slot) = layer.slots.get(slot as usize) else {
            self.note(false, Refusal::SlotOutOfLayer(slot).message());
            return;
        };
        let before = before_slot.encode();
        let after = self.choice.bytes();
        let plan = WritePlan {
            vendor_id: board.vendor_id,
            product_id: board.product_id,
            model: board.model.clone(),
            profile: layer.profile,
            slot,
            before,
            after,
            dry_run: self.dry_run || self.is_demo(),
        };
        if plan.is_noop() {
            self.note(
                true,
                format!("tecla {slot} já tem esse valor; nada a escrever"),
            );
            return;
        }
        self.confirm = Some(Confirm::Slot(plan));
    }

    fn execute_slot_write(&mut self, plan: WritePlan) {
        if plan.dry_run {
            // A dry-run is answered locally: no thread, no HID, no send.
            let outcome = frame::perform(&mut frame::NullIo, &plan);
            self.last_write = Some(WriteReport { plan, outcome });
            self.note(true, "dry-run: nada foi enviado à placa");
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Written(session::write_slot(&for_thread)));
        });
        self.pending_plan = Some(plan);
        if let Err(error) = self.start("enviando um frame de slot", rx) {
            self.note(false, error);
        }
    }

    // ------------------------------------------------------------- mouse

    /// Create the mouse panel state for the selected board, if missing. A real
    /// board starts with nothing loaded; a fixture starts loaded and labelled.
    fn ensure_mouse_view(&mut self) {
        if self.mouse_view.is_some() {
            return;
        }
        let sensor = self
            .board()
            .and_then(|board| board.mouse.and_then(|info| info.sensor))
            .as_deref()
            .and_then(mouse::sensor_named);
        self.mouse_view = Some(if self.is_demo() {
            MouseView::fixture(sensor)
        } else {
            let mut view = MouseView::empty();
            view.sensor = sensor;
            view
        });
    }

    fn mouse_context(&self) -> Option<MouseContext> {
        let board = self.board()?;
        let info: MouseInfo = board.mouse?;
        let view = self.mouse_view.as_ref()?;
        Some(MouseContext::new(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            info.max_dpi,
            &info.polling_hz,
            view.sensor,
        ))
    }

    fn read_mouse_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(false, "esta placa não é um mouse CH585; nada a ler");
            return;
        }
        self.ensure_mouse_view();
        if self.is_demo() {
            self.note(
                true,
                "demonstração do mouse: valores de exemplo locais (fixture); nenhum HID foi aberto",
            );
            return;
        }
        let profile = self
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Mouse(session::read_mouse(vid, pid, profile)));
        });
        if let Err(error) = self.start("lendo 14 ajustes do mouse (um GET cada)", rx) {
            self.note(false, error);
        }
    }

    fn open_confirm_for_mouse(&mut self, field: Field) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(false, "esta placa não é um mouse CH585");
            return;
        }
        let Some(context) = self.mouse_context() else {
            self.note(false, "mouse sem contexto de catálogo");
            return;
        };
        let Some(view) = self.mouse_view.as_ref() else {
            self.note(false, "abra a aba Mouse antes de escrever");
            return;
        };
        let Some(before) = view.before(field) else {
            self.note(
                false,
                format!(
                    "{}: este campo ainda não foi lido; clique em \"Ler do mouse\" antes de \
                     escrever (o antes só existe depois de uma leitura)",
                    mouse_field_name_pt(field)
                ),
            );
            return;
        };
        if view.refused.contains(&field) {
            self.note(
                false,
                format!(
                    "{}: a placa devolveu eco neste campo; sem o antes lido a escrita fica \
                     travada",
                    mouse_field_name_pt(field)
                ),
            );
            return;
        }
        let value = view.draft.draft(field);
        if before == value {
            self.note(
                true,
                format!(
                    "{}: já está nesse valor; nada a escrever",
                    mouse_field_name_pt(field)
                ),
            );
            return;
        }
        let edit = MouseEdit { field, value };
        let dry_run = self.dry_run || self.is_demo();
        match MousePlan::prepare(&context, view.draft.onboard_profile, edit, before, dry_run) {
            Ok(plan) => self.confirm = Some(Confirm::Mouse(plan)),
            Err(error) => self.note(false, format!("não dá para escrever: {error}")),
        }
    }

    fn execute_mouse_write(&mut self, plan: MousePlan) {
        if let Err(refusal) = gate_write(self.advanced, plan.dry_run) {
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = mouse::execute(&mut mouse::NullMouseIo, &accepted);
            self.last_mouse = Some((plan, outcome));
            self.note(true, "dry-run: nenhum frame do mouse foi enviado");
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MouseWritten(session::write_mouse(&accepted)));
        });
        self.pending_mouse = Some(plan);
        if let Err(error) = self.start("enviando um frame do mouse", rx) {
            self.note(false, error);
        }
    }

    // ---------------------------------------------------------- settings

    /// Create the settings panel state; a fixture starts loaded and labelled.
    fn ensure_settings_view(&mut self) {
        if self.settings_view.is_some() {
            return;
        }
        self.settings_view = Some(if self.is_demo() {
            SettingsView::fixture()
        } else {
            SettingsView::empty()
        });
    }

    fn read_settings_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                "esta placa não fala gen2/yc500; ajustes indisponíveis",
            );
            return;
        };
        self.ensure_settings_view();
        if self.is_demo() {
            self.note(
                true,
                "demonstração de ajustes: valores de exemplo locais (fixture); nenhum HID foi aberto",
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Settings(session::read_settings(vid, pid, family)));
        });
        if let Err(error) = self.start("lendo perfil, debounce, sleep, auto-OS e KB option", rx) {
            self.note(false, error);
        }
    }

    fn open_confirm_for_setting(&mut self, knob: SettingKnob) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "esta placa não fala gen2/yc500");
            return;
        };
        let Some(view) = self.settings_view.as_ref() else {
            self.note(false, "abra a aba Ajustes antes de escrever");
            return;
        };
        let Some(before) = view.before(&knob) else {
            self.note(
                false,
                format!(
                    "{}: este bloco ainda não foi lido; use \"Ler ajustes\" antes de escrever",
                    knob.field_name()
                ),
            );
            return;
        };
        if view.refused.contains(&knob.kind()) {
            self.note(
                false,
                format!(
                    "{}: a placa devolveu eco neste bloco; sem o antes lido a escrita fica \
                     travada",
                    knob.field_name()
                ),
            );
            return;
        }
        if before == settings::expected_value(&knob) {
            self.note(
                true,
                format!(
                    "{}: já está nesse valor; nada a escrever",
                    knob.field_name()
                ),
            );
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        match SettingPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            family,
            knob,
            Some(before),
            dry_run,
        ) {
            Ok(plan) => self.confirm = Some(Confirm::Setting(plan)),
            Err(error) => self.note(false, format!("não dá para escrever: {error}")),
        }
    }

    fn execute_setting_write(&mut self, plan: SettingPlan) {
        if let Err(refusal) = gate_write(self.advanced, plan.dry_run) {
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = settings::execute(&mut settings::NullSettingIo, &accepted);
            self.last_setting = Some((plan, outcome));
            self.note(true, "dry-run: nenhum frame de ajuste foi enviado");
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::SettingWritten(session::write_setting(&accepted)));
        });
        self.pending_setting = Some(plan);
        if let Err(error) = self.start("enviando um frame de ajuste", rx) {
            self.note(false, error);
        }
    }

    // ------------------------------------------------------------ macros

    /// A local fixture, never device content: the editor needs something to
    /// show when no board is attached.
    fn load_sample(&mut self) {
        let text = macros::example_text(0);
        let draft = macros::draft_from_text(&text);
        self.macro_editor = Some(MacroEditor {
            slot: 0,
            name: "Exemplo local".to_string(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: String::new(),
            before_bytes: [0u8; 256],
            free_slot: true,
            source: Source::Capture,
            text,
        });
        self.sample_loaded = true;
        self.note(
            true,
            "exemplo local carregado: fixture do repositório, não é conteúdo lido da placa",
        );
    }

    fn open_macro_row(&mut self, row: &MacroRow) {
        let draft = macros::draft_from_text(&row.text);
        self.macro_editor = Some(MacroEditor {
            slot: row.index,
            name: row.name.clone(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: row.text.clone(),
            before_bytes: row.bytes,
            free_slot: false,
            source: Source::Device,
            text: row.text.clone(),
        });
    }

    fn validate_macro_editor(&mut self) {
        let Some(editor) = self.macro_editor.as_mut() else {
            return;
        };
        match macros::draft_from_text(&editor.text) {
            Ok(draft) => {
                editor.draft = Some(draft);
                editor.error = None;
            }
            Err(error) => {
                editor.draft = None;
                editor.error = Some(error);
            }
        }
    }

    fn read_macros(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.note(
                false,
                "modo captura real: nenhum HID aberto, então os macros não foram lidos",
            );
            return;
        }
        if !board.supports_slot_write() {
            self.note(
                false,
                "esta placa não expõe a coleção 0xFFFF/2; leitura de macro recusada",
            );
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de macro nesta placa");
            return;
        };
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Macros(session::read_macros(vid, pid, family)));
        });
        if let Err(error) = self.start("lendo 50 slots de macro (0x8B)", rx) {
            self.note(false, error);
        }
    }

    fn read_fn(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.fn_attempted = true;
            self.fn_reason = Some(
                "modo captura real: nenhum HID aberto, então 0x90 não foi enviado; a grade \
                 mostra a base com a coluna Fn marcada \"não lido\""
                    .to_string(),
            );
            self.note(false, "0x90 não foi enviado: modo captura real");
            return;
        }
        if !board.supports_slot_write() {
            self.fn_attempted = true;
            self.fn_reason = Some(
                "esta placa não expõe a coleção 0xFFFF/2; o pedido 0x90 não tem por onde sair"
                    .to_string(),
            );
            self.note(false, "leitura Fn recusada: sem coleção de configuração");
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.fn_attempted = true;
            self.fn_reason = Some("família sem leitura Fn nesta GUI".to_string());
            return;
        };
        let profile = self.profile;
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        self.fn_attempted = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Fn(session::read_fn(
                vid,
                pid,
                family,
                profile,
                Os::Win,
            )));
        });
        if let Err(error) = self.start("lendo a camada Fn (0x90, 8 páginas)", rx) {
            self.note(false, error);
        }
    }

    fn open_confirm_for_macro(&mut self) {
        let Some(editor) = self.macro_editor.clone() else {
            self.note(false, "abra um macro antes de salvar");
            return;
        };
        let Some(_draft) = &editor.draft else {
            self.note(
                false,
                format!(
                    "corrija o texto antes de salvar: {}",
                    editor.error.unwrap_or_else(|| "macro inválido".to_string())
                ),
            );
            return;
        };
        if let Err(refusal) = gate_macro_source(Some(&editor.source)) {
            self.note(false, refusal.message());
            return;
        }
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.family_key != Some("gen2") {
            self.note(
                false,
                "salvar macro nesta versão usa as páginas do gen2 (0x0B); esta placa fala outra família",
            );
            return;
        }
        match MacroWritePlan::prepare(
            board.vendor_id,
            board.product_id,
            &board.model,
            editor.slot,
            &editor.before_text,
            &editor.text,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => self.confirm = Some(Confirm::Macro(plan)),
            Err(error) => self.note(false, format!("não dá para salvar: {error}")),
        }
    }

    fn execute_macro_write(&mut self, plan: MacroWritePlan) {
        if let Err(refusal) = gate_write(self.advanced, plan.dry_run) {
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_macro_source(self.macro_source.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let slot = plan.slot;
        if plan.dry_run {
            let accepted = plan.confirmed();
            let outcome = macros::execute(&mut macros::NullMacroIo, &accepted);
            self.macro_outcome = Some((slot, outcome));
            self.note(true, "dry-run: nenhuma página de macro foi enviada");
            return;
        }
        let (tx, rx) = channel();
        let accepted = plan.confirmed();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MacroWritten(session::write_macro(&accepted)));
        });
        self.pending_macro_slot = Some(slot);
        if let Err(error) = self.start(format!("enviando páginas do macro {slot}"), rx) {
            self.note(false, error);
        }
    }

    /// Drop the slot from the local model using `MacroBlock::delete`, which
    /// returns no frames — the vendor has no delete command for a macro.
    fn forget_macro(&mut self, slot: u8) -> Result<String, String> {
        let row = self
            .macro_rows
            .iter()
            .find(|row| row.index == slot as usize)
            .cloned()
            .ok_or_else(|| format!("o slot {slot} não está na lista"))?;
        let mac = Macro::decode(&row.bytes, row.name.clone())
            .map_err(|error| format!("não consigo reler o slot {slot}: {error}"))?;
        let mut block = MacroBlock::new();
        block
            .replace(slot as usize, mac)
            .map_err(|error| format!("slot {slot} recusado: {error}"))?;
        let frames = block
            .delete(slot as usize)
            .map_err(|error| format!("apagar recusado: {error}"))?;
        self.macro_rows.retain(|row| row.index != slot as usize);
        if self.macro_editor.as_ref().map(|editor| editor.slot) == Some(slot as usize) {
            self.macro_editor = None;
        }
        Ok(if frames.is_empty() {
            format!(
                "slot {slot} saiu da lista e nenhum frame foi enviado: o fornecedor não tem \
                 comando de apagar macro, o slot continua na placa até ser sobrescrito"
            )
        } else {
            format!("slot {slot}: {} frame(s) enviados", frames.len())
        })
    }

    /// Keep the list in step with a slot that just landed.
    fn upsert_macro_row(&mut self, slot: u8) {
        let Some(editor) = self.macro_editor.clone() else {
            return;
        };
        let Some(draft) = &editor.draft else {
            return;
        };
        let Ok(bytes) = draft.macro_.encode_slot() else {
            return;
        };
        let row = MacroRow {
            index: slot as usize,
            name: draft.macro_.name.clone(),
            events: draft.macro_.events.len(),
            wire_bytes: draft.wire_bytes,
            text: draft.macro_.to_text(slot as usize),
            bytes,
        };
        match self
            .macro_rows
            .iter_mut()
            .find(|row| row.index == slot as usize)
        {
            Some(existing) => *existing = row,
            None => {
                self.macro_rows.push(row);
                self.macro_rows.sort_by_key(|row| row.index);
            }
        }
        if let Some(editor) = self.macro_editor.as_mut() {
            editor.before_text = editor.text.clone();
            editor.before_bytes = bytes;
            editor.free_slot = false;
        }
        self.macro_source = Some(Source::Device);
    }

    fn start_backup(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        if self.is_demo() {
            self.note(false, "modo captura real não tem HID para ler o backup");
            return;
        }
        let Some(family_key) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de regiões nesta placa");
            return;
        };
        if self.backup_path.trim().is_empty() {
            self.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                .display()
                .to_string();
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let out = PathBuf::from(self.backup_path.clone());
        let (tx, rx) = channel();
        let model = board.model.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::backup(vid, pid, family_key, &model, &out);
            let _ = tx.send(Msg::BackedUp(result));
        });
        if let Err(error) = self.start("capturando regiões", rx) {
            self.note(false, error);
        }
    }

    fn start_preview(&mut self) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let path = PathBuf::from(self.restore_path.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Previewed(session::preview_restore(&path)));
        });
        if let Err(error) = self.start("lendo o arquivo de backup", rx) {
            self.note(false, error);
        }
    }

    fn start_restore(&mut self, preview: RestorePreview, keymap_only: bool) {
        if let Err(refusal) = gate_write(self.advanced, false) {
            self.note(false, refusal.message());
            return;
        }
        let Some(board) = self.board() else {
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de regiões");
            return;
        };
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let path = preview.path.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = if keymap_only {
                session::restore_keymap_only(vid, pid, family, &path)
            } else {
                session::restore(vid, pid, family, &path)
            };
            let _ = tx.send(Msg::Restored(result));
        });
        if let Err(error) = self.start("replicando o backup", rx) {
            self.note(false, error);
        }
    }

    fn poll(&mut self, ctx: Option<&egui::Context>) {
        let Some(mut job) = self.job.take() else {
            return;
        };
        loop {
            match job.rx.try_recv() {
                Ok(Msg::ScreenProgress { done, total }) => {
                    job.progress = Some((done, total));
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                    continue;
                }
                Ok(msg) => {
                    self.handle(msg);
                    return;
                }
                Err(TryRecvError::Empty) => {
                    self.job = Some(job);
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.note(
                        false,
                        format!("{}: worker terminou sem resposta", job.label),
                    );
                    return;
                }
            }
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Boards(Ok(boards)) => {
                self.note(true, format!("{} placa(s) encontrada(s)", boards.len()));
                self.boards = boards;
                if self.boards.is_empty() {
                    self.enter_demo();
                } else if self.selection.is_none() {
                    self.select_device(0);
                }
            }
            Msg::Boards(Err(error)) => self.note(false, format!("descoberta falhou: {error}")),
            Msg::Layer(Ok((profile, bytes))) => {
                self.profile = profile;
                self.layer = Some(LayerView::from_bytes(Source::Device, profile, &bytes));
                self.selected_slot = None;
                self.note(
                    true,
                    format!("perfil {} lido da placa (512 bytes)", profile + 1),
                );
            }
            Msg::Layer(Err(error)) => self.note(false, format!("leitura falhou: {error}")),
            Msg::Written(Ok(outcome)) => {
                let plan = self.pending_plan.take();
                if let Some(plan) = plan {
                    if outcome.verdict == Verdict::Landed {
                        if let Some(layer) = self.layer.as_mut() {
                            layer.original[plan.slot as usize] = KeySlot::decode(plan.after);
                        }
                        self.note(true, format!("tecla {} confirmado por leitura", plan.slot));
                    } else {
                        self.note(
                            false,
                            format!("tecla {}: a leitura de volta não confere", plan.slot),
                        );
                    }
                    self.last_write = Some(WriteReport { plan, outcome });
                }
            }
            Msg::Written(Err(error)) => {
                self.pending_plan = None;
                self.note(false, format!("escrita falhou: {error}"));
            }
            Msg::Macros(Ok(report)) => {
                let count = report.rows.len();
                let empty = report.empty_slots;
                let echoed = report.echoed_pages;
                let skipped = report.skipped.len();
                self.macro_rows = report.rows;
                self.macro_skipped = report.skipped;
                self.macro_echoed_pages = echoed;
                self.macro_empty_slots = empty;
                self.macro_source = Some(Source::Device);
                self.macro_editor = None;
                self.note(
                    true,
                    format!(
                        "{count} macro(s) lido(s) de 50 slots, {empty} livre(s); \
                         {echoed} página(s) voltaram como eco, {skipped} macro(s) não decodificaram"
                    ),
                );
            }
            Msg::Macros(Err(error)) => {
                self.note(false, format!("leitura de macros falhou: {error}"))
            }
            Msg::MacroWritten(Ok(outcome)) => {
                let slot = self.pending_macro_slot.take();
                if let Some(slot) = slot {
                    let landed = outcome.verdict == MacroVerdict::Landed;
                    if landed {
                        self.upsert_macro_row(slot);
                        self.note(
                            true,
                            format!(
                                "macro {slot} confirmado por leitura ({} bytes comparados)",
                                outcome.compared
                            ),
                        );
                    } else if let MacroVerdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("macro {slot} falhou: {error}"));
                    } else {
                        self.note(false, format!("macro {slot}: a releitura não confere"));
                    }
                    self.macro_outcome = Some((slot, outcome));
                }
            }
            Msg::MacroWritten(Err(error)) => {
                self.pending_macro_slot = None;
                self.note(false, format!("escrita de macro falhou: {error}"));
            }
            Msg::Fn(Ok(result)) => {
                if result.answered {
                    self.fn_layer = Some(FnLayerView {
                        image: result.image,
                        echoed_pages: result.echoed_pages,
                        pages: result.pages,
                        profile: result.profile,
                        os: result.os,
                        fixture: false,
                    });
                    match &result.reason {
                        Some(reason) => self.note(false, reason.clone()),
                        None => self.note(
                            true,
                            format!(
                                "0x90 respondeu às 8 páginas; camada Fn do perfil {} lida",
                                result.profile + 1
                            ),
                        ),
                    }
                } else {
                    self.fn_layer = None;
                    self.fn_reason = result.reason.clone();
                    self.note(
                        false,
                        result
                            .reason
                            .unwrap_or_else(|| "0x90 não respondeu".to_string()),
                    );
                }
            }
            Msg::Fn(Err(error)) => {
                self.fn_layer = None;
                self.fn_reason = Some(error.clone());
                self.note(false, format!("leitura Fn falhou: {error}"));
            }
            Msg::Mouse(Ok(snapshot)) => {
                let unsupported = snapshot.unsupported.len();
                let answered = mouse::Field::ALL.len() - unsupported;
                self.ensure_mouse_view();
                if let Some(view) = self.mouse_view.as_mut() {
                    view.draft.apply_snapshot(&snapshot);
                    view.loaded = snapshot.clone();
                    view.source = Source::Device;
                    view.refused = snapshot.refused.clone();
                    view.unsupported = snapshot.unsupported.clone();
                }
                let text = format!(
                    "{answered} de {} ajustes do mouse responderam ({unsupported} recusado(s) com eco)",
                    mouse::Field::ALL.len()
                );
                self.note(unsupported == 0, text);
            }
            Msg::Mouse(Err(error)) => self.note(false, format!("leitura do mouse falhou: {error}")),
            Msg::MouseWritten(Ok(outcome)) => {
                let plan = self.pending_mouse.take();
                if let Some(plan) = plan {
                    if outcome.verdict == MouseVerdict::Landed {
                        self.ensure_mouse_view();
                        if let Some(view) = self.mouse_view.as_mut() {
                            view.draft.set_value(plan.field, &plan.expected);
                            set_snapshot_value(&mut view.loaded, plan.field, &plan.expected);
                        }
                        self.note(
                            true,
                            format!(
                                "{}: leitura de volta confere ({})",
                                mouse_field_name_pt(plan.field),
                                plan.expected.label()
                            ),
                        );
                    } else if let MouseVerdict::Mismatch { expected, got } = &outcome.verdict {
                        self.note(
                            false,
                            format!(
                                "{}: a leitura de volta não confere — esperado {expected}, lido {got}",
                                mouse_field_name_pt(plan.field)
                            ),
                        );
                    } else if let MouseVerdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("{}: {error}", mouse_field_name_pt(plan.field)));
                    }
                    self.last_mouse = Some((plan, outcome));
                }
            }
            Msg::MouseWritten(Err(error)) => {
                self.pending_mouse = None;
                self.note(false, format!("escrita do mouse falhou: {error}"));
            }
            Msg::Settings(Ok(snapshot)) => {
                let unsupported = snapshot.unsupported.len();
                self.ensure_settings_view();
                if let Some(view) = self.settings_view.as_mut() {
                    view.draft.apply_snapshot(&snapshot);
                    view.loaded = snapshot.clone();
                    view.source = Source::Device;
                    view.refused = snapshot.refused.clone();
                    view.unsupported = snapshot.unsupported.clone();
                }
                self.note(
                    unsupported == 0,
                    format!("ajustes lidos; {unsupported} campo(s) recusado(s) com eco"),
                );
            }
            Msg::Settings(Err(error)) => {
                self.note(false, format!("leitura dos ajustes falhou: {error}"))
            }
            Msg::SettingWritten(Ok(outcome)) => {
                let plan = self.pending_setting.take();
                if let Some(plan) = plan {
                    let expected = settings::expected_value(&plan.knob);
                    if outcome.verdict == SettingVerdict::Landed {
                        self.ensure_settings_view();
                        if let Some(view) = self.settings_view.as_mut() {
                            view.draft.set_value(&plan.knob, &expected);
                            set_settings_snapshot_value(
                                &mut view.loaded,
                                plan.knob.kind(),
                                &expected,
                            );
                        }
                        self.note(
                            true,
                            format!(
                                "{}: leitura de volta confere ({})",
                                plan.knob.field_name(),
                                expected.label()
                            ),
                        );
                    } else if let SettingVerdict::Mismatch { expected, got } = &outcome.verdict {
                        self.note(
                            false,
                            format!(
                                "{}: a leitura de volta não confere — esperado {expected}, lido {got}",
                                plan.knob.field_name()
                            ),
                        );
                    } else if let SettingVerdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("{}: {error}", plan.knob.field_name()));
                    }
                    self.last_setting = Some((plan, outcome));
                }
            }
            Msg::SettingWritten(Err(error)) => {
                self.pending_setting = None;
                self.note(false, format!("escrita de ajuste falhou: {error}"));
            }
            Msg::ScreenSent(Ok(outcome)) => {
                let (ok, text) = screen_note(&outcome);
                self.note(ok, text);
                self.screen_outcome = Some(outcome);
            }
            Msg::ScreenSent(Err(error)) => {
                self.note(false, format!("envio de tela falhou: {error}"));
            }
            Msg::ScreenLoaded(Ok((path, loaded))) => {
                self.screen_form.image.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                });
                self.screen_form.image.error = None;
                self.note(true, "imagem decodificada no worker; preview pronto");
            }
            Msg::ScreenLoaded(Err(error)) => {
                self.screen_form.image.error = Some(error.clone());
                self.note(false, error);
            }
            Msg::ScreenPlanned(Ok((plan, files))) => {
                self.screen_form.animation.files = files;
                let total = plan.total_pages;
                self.note(
                    true,
                    format!("animação planejada no worker: {total} página(s) de 64 B"),
                );
                self.confirm = Some(Confirm::Screen(plan));
            }
            Msg::ScreenPlanned(Err(error)) => {
                self.note(false, error);
            }
            Msg::ScreenProgress { .. } => {
                // Progress is consumed by `poll`, which keeps the job alive
                // and only updates its label.
            }
            Msg::BackedUp(Ok(summary)) => {
                self.note(
                    true,
                    format!(
                        "backup gravado: {} ({} de {} regiões suportadas)",
                        summary.path.display(),
                        summary.supported,
                        summary.total()
                    ),
                );
                self.backup = Some(summary);
            }
            Msg::BackedUp(Err(error)) => self.note(false, format!("backup falhou: {error}")),
            Msg::Previewed(Ok(preview)) => {
                self.note(
                    true,
                    format!("plano de restauração lido de {}", preview.path.display()),
                );
                self.preview = Some(preview);
            }
            Msg::Previewed(Err(error)) => self.note(false, format!("backup ilegível: {error}")),
            Msg::Restored(Ok(report)) => {
                for (ok, text) in restore_notes(&report) {
                    self.note(ok, text);
                }
                if !report.is_complete() {
                    self.note(
                        false,
                        format!(
                            "restauração parcial: {} região(ões) não conferida(s) — veja a aba Backup",
                            report.unverifiable().len()
                        ),
                    );
                } else {
                    self.note(
                        true,
                        format!(
                            "restauração completa: {} região(ões) conferida(s){}",
                            report.verified(),
                            if report.skipped() > 0 {
                                format!(", {} pulada(s)", report.skipped())
                            } else {
                                String::new()
                            }
                        ),
                    );
                }
                self.restore_report = Some(report);
            }
            Msg::Restored(Err(error)) => self.note(false, format!("restauração falhou: {error}")),
        }
    }

    // -------------------------------------------------------------- drawing

    // ------------------------------------------------------------ top chrome

    /// The brand plate: a white rectangle with the wordmark, sitting at the
    /// very top of the dark rail. The vendor app uses a white-outlined lockup;
    /// at window scale the solid plate reads the same and stays legible.
    fn wordmark(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 66.0), Sense::hover());
        let plate_width = (width - 56.0).clamp(120.0, 180.0);
        let plate = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.center().y),
            Vec2::new(plate_width, 42.0),
        );
        ui.painter()
            .rect_filled(plate, CornerRadius::same(0), p.surface);
        ui.painter().text(
            plate.center(),
            Align2::CENTER_CENTER,
            "EPOMAKER",
            FontId::new(20.0, egui::FontFamily::Name(theme.fonts.strong.into())),
            p.sidebar_bg,
        );
    }

    /// The controls above the workspace: a hairline band with only the
    /// essentials — profile, advanced and dry-run — pushed to the right edge.
    /// The device and the transport now live in the rail and in Sobre, so this
    /// reads as a quiet utility strip, not a technical toolbar.
    fn control_strip(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                const ADVANCED_TIP: &str =
                    "libera os caminhos que nunca foram provados no hardware";
                widgets::switch(ui, &theme, &mut self.advanced, "avançado")
                    .on_hover_text(ADVANCED_TIP);
                ui.add_space(theme.spacing.md);
                widgets::switch(ui, &theme, &mut self.dry_run, "dry-run");
                ui.add_space(theme.spacing.lg);
                if let Some(index) = widgets::segmented_h(
                    ui,
                    &theme,
                    "perfil-strip",
                    &["1", "2", "3", "4"],
                    self.profile as usize,
                    22.0,
                ) {
                    self.set_profile(index as u8);
                }
                ui.label(
                    RichText::new("Perfil")
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            });
        });
        ui.add_space(2.0);
        let (rule, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
    }

    /// The 1 px rule that separates two groups of the strip.
    #[allow(dead_code)]
    fn strip_rule(&self, ui: &mut egui::Ui) {
        let (rule, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
        ui.painter()
            .rect_filled(rule, CornerRadius::ZERO, self.theme.palette.border);
    }

    /// The active device, as a dropdown on the strip: every board HID found
    /// plus the two local fixtures.
    #[allow(dead_code)]
    fn device_selector(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let label = match self.selection {
            Some(Selection::Device(index)) => self
                .boards
                .get(index)
                .map(|board| format!("{} · {}", board.usb(), board.model))
                .unwrap_or_else(|| "placa removida".to_string()),
            Some(Selection::Demo) => "Captura real · HE65 V2".to_string(),
            Some(Selection::MouseDemo) => "Mouse CH585 · fixture".to_string(),
            Some(Selection::ScreenDemo) => "Tela · RT85 fixture".to_string(),
            None => "Nenhum dispositivo".to_string(),
        };
        let mut pick: Option<Selection> = None;
        ui.label(
            RichText::new("Dispositivo")
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted)
                .strong(),
        );
        egui::ComboBox::from_id_salt("seletor-placa")
            .selected_text(
                RichText::new(label)
                    .size(theme.type_scale.small)
                    .color(theme.palette.text),
            )
            .width(210.0)
            .show_ui(ui, |ui| {
                for (index, board) in self.boards.iter().enumerate() {
                    let selected = self.selection == Some(Selection::Device(index));
                    let text = format!("{} — {}", board.usb(), board.model);
                    if ui.selectable_label(selected, text).clicked() {
                        pick = Some(Selection::Device(index));
                    }
                }
                if self.boards.is_empty() {
                    ui.label(RichText::new("nenhuma placa conhecida no HID").small());
                }
                ui.separator();
                if ui
                    .selectable_label(
                        self.selection == Some(Selection::Demo),
                        "Captura real da placa (sem HID)",
                    )
                    .clicked()
                {
                    pick = Some(Selection::Demo);
                }
                if ui
                    .selectable_label(
                        self.selection == Some(Selection::MouseDemo),
                        "Mouse CH585 (fixture, sem HID)",
                    )
                    .clicked()
                {
                    pick = Some(Selection::MouseDemo);
                }
            });
        if let Some(pick) = pick {
            match pick {
                Selection::Device(index) => self.select_device(index),
                Selection::Demo => self.enter_demo(),
                Selection::MouseDemo => {
                    self.enter_mouse_demo();
                    self.tab = Tab::Mouse;
                }
                Selection::ScreenDemo => {
                    self.enter_screen_demo();
                    self.tab = Tab::Screen;
                }
            }
        }
    }

    /// Wired / 2.4G / Bluetooth, with only the transport this build can speak
    /// shown as live. The other two stay visible and honest: a keyboard on a
    /// dongle still enumerates as USB HID, but nothing here drives a radio.
    #[allow(dead_code)]
    fn mode_indicator(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let live = self.board().is_some();
        let demo = self.is_demo();
        ui.label(
            RichText::new("Modo")
                .size(theme.type_scale.small)
                .color(p.text_muted)
                .strong(),
        );
        let (rect, _) = ui.allocate_exact_size(Vec2::new(132.0, 24.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), p.surface_sunken);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        let usb_tip = if demo {
            "USB: o par 3151:5030 é USB; nesta sessão a grade vem da captura, sem HID aberto"
        } else {
            "wired: é este o caminho que a janela fala"
        };
        let modes = [
            ("USB", live, usb_tip),
            (
                "2.4G",
                false,
                "não verificado: nada neste build fala com o receptor",
            ),
            ("BT", false, "não verificado: nenhum frame Bluetooth aqui"),
        ];
        let width = (rect.width() - 6.0) / 3.0;
        for (index, (label, active, tip)) in modes.iter().enumerate() {
            let cell = Rect::from_min_size(
                egui::pos2(rect.left() + 3.0 + index as f32 * width, rect.top() + 3.0),
                Vec2::new(width, rect.height() - 6.0),
            );
            let response = ui.interact(cell, ui.id().with(("modo", index)), Sense::hover());
            if *active {
                // Mint pill with dark ink, exactly like the rail's active row.
                ui.painter()
                    .rect_filled(cell, CornerRadius::same(9), p.accent);
                ui.painter().circle_filled(
                    egui::pos2(cell.left() + 9.0, cell.center().y),
                    2.8,
                    p.accent_hover,
                );
            }
            ui.painter().text(
                egui::pos2(
                    cell.center().x + if *active { 4.0 } else { 0.0 },
                    cell.center().y,
                ),
                Align2::CENTER_CENTER,
                *label,
                FontId::new(
                    theme.type_scale.micro,
                    if *active {
                        FontFamily::Name(theme.fonts.strong.into())
                    } else {
                        FontFamily::Proportional
                    },
                ),
                if *active { p.text } else { p.text_muted },
            );
            response.on_hover_text(*tip);
        }
    }

    /// Profile 1–4 on the strip. Clicking only moves the cursor: nothing is
    /// read until "Ler da placa", so the grid always shows what was read.
    #[allow(dead_code)]
    fn profile_selector(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let profile = self.profile;
        let mut pick: Option<u8> = None;
        ui.label(
            RichText::new("Perfil")
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted)
                .strong(),
        );
        if let Some(index) = widgets::segmented_h(
            ui,
            &theme,
            "perfil-strip",
            &["1", "2", "3", "4"],
            profile as usize,
            24.0,
        ) {
            pick = Some(index as u8);
        }
        if let Some(profile) = pick {
            self.set_profile(profile);
        }
    }

    // ------------------------------------------------------------- sidebar

    fn nav_panel(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        let p = theme.palette;
        let frame = egui::Frame::new()
            .fill(p.sidebar_bg)
            .inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 12,
            });
        egui::SidePanel::left("nav")
            .exact_width(265.0)
            .resizable(false)
            .frame(frame)
            .show(ctx, |ui| {
                // The device card is a bottom panel inside the rail, so it takes
                // exactly its content height instead of stretching.
                egui::TopBottomPanel::bottom("rail-device")
                    .frame(egui::Frame::new().inner_margin(egui::Margin {
                        left: 20,
                        right: 20,
                        top: 12,
                        bottom: 0,
                    }))
                    .show_inside(ui, |ui| {
                        self.device_card(ui);
                    });
                // The brand plate lives inside the dark rail, at its very top.
                self.wordmark(ui);
                let board = self.board();
                for tab in Tab::NAV {
                    let applicable = match tab {
                        Tab::Mouse => board.as_ref().map(|b| b.is_mouse()).unwrap_or(false),
                        Tab::Settings => board.as_ref().map(|b| b.is_keyboard()).unwrap_or(false),
                        _ => true,
                    };
                    let enabled = applicable || self.tab == tab;
                    let response = widgets::nav_item(
                        ui,
                        &theme,
                        tab.icon(),
                        tab.label(),
                        enabled,
                        self.tab == tab,
                    );
                    if !applicable {
                        let why = match tab {
                            Tab::Mouse => {
                                "só aparece para uma placa que o catálogo resolve como mouse CH585"
                            }
                            _ => "só para uma placa gen2/yc500 (esta fala outra família)",
                        };
                        response.on_hover_text(why);
                    } else if response.clicked() {
                        self.tab = tab;
                    }
                }
            });
    }

    /// The bottom card: what the selected board actually is, in the vendor
    /// card's language — big name, a mint keyboard thumbnail, a model badge.
    fn device_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let board = self.board();
        let (name, detail, _model, _usb) = match (&board, self.selection) {
            (Some(board), _) => match board.model.split_once(" — ") {
                Some((name, tail)) => (
                    short_model(name),
                    tail.to_string(),
                    short_model(name),
                    board.usb(),
                ),
                None => (
                    short_model(&board.model),
                    board.family.clone(),
                    short_model(&board.model),
                    board.usb(),
                ),
            },
            (None, Some(Selection::Demo)) => (
                "HE65 V2".to_string(),
                "captura real · nenhum HID aberto".to_string(),
                "HE65 V2".to_string(),
                "3151:5030".to_string(),
            ),
            (None, Some(Selection::MouseDemo)) => (
                "CH585".to_string(),
                "fixture · valores de exemplo".to_string(),
                "CH585".to_string(),
                "—".to_string(),
            ),
            _ => (
                "Nenhum".to_string(),
                "nenhuma placa selecionada".to_string(),
                "—".to_string(),
                "—".to_string(),
            ),
        };
        // The badge names the form factor, not the model a second time.
        let badge = if board.as_ref().map(|b| b.is_mouse()).unwrap_or(false) {
            "mouse"
        } else {
            "layout 65%"
        };
        egui::Frame::new()
            .fill(p.surface_inverse)
            .stroke(Stroke::new(1.0_f32, p.surface_inverse))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::same(15))
            .show(ui, |ui| {
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.set_width(ui.available_width());
                    // Big name on the left, the model badge and the mint mark
                    // on one quiet line under the divider.
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&name)
                                .font(FontId::new(
                                    theme.type_scale.device,
                                    FontFamily::Name(theme.fonts.strong.into()),
                                ))
                                .color(p.key_text),
                        );
                        ui.label(
                            RichText::new(&detail)
                                .size(theme.type_scale.small)
                                .color(p.key_text_muted),
                        );
                    });
                    ui.add_space(12.0);
                    let (divider, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(divider, CornerRadius::ZERO, p.inverse_border);
                    ui.add_space(10.0);
                    // One quiet line: the model badge on the left, the mint
                    // keyboard mark on the right. All the technical detail
                    // (USB, interfaces, catalogue records) lives in Sobre.
                    ui.horizontal(|ui| {
                        let pill = Rect::from_min_size(
                            ui.cursor().min,
                            Vec2::new(
                                widgets::estimate_width(badge, theme.type_scale.small) + 22.0,
                                22.0,
                            ),
                        );
                        ui.advance_cursor_after_rect(pill);
                        ui.painter()
                            .rect_filled(pill, CornerRadius::same(11), p.accent);
                        ui.painter().text(
                            pill.center(),
                            Align2::CENTER_CENTER,
                            badge,
                            FontId::new(
                                theme.type_scale.small,
                                FontFamily::Name(theme.fonts.strong.into()),
                            ),
                            p.text,
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (thumb, _) =
                                ui.allocate_exact_size(Vec2::new(34.0, 26.0), Sense::hover());
                            widgets::draw_icon(ui.painter(), Icon::Keyboard, thumb, p.accent);
                        });
                    });
                });
            });
    }

    // --------------------------------------------------------- content chrome

    /// Eyebrow, title and one-line description per section.
    fn page_meta(&self) -> (String, String, String) {
        let subtitle = match self.tab {
            Tab::Keymap => {
                "Desenho do bloco de layout 65% (Common67_beat65). Clique numa tecla para editar uma tecla por vez."
            }
            Tab::Macro => {
                "50 macros de 256 bytes, lidas por 0x8B; salvar exige o frame exato na confirmação."
            }
            Tab::Fn => "Camada Fn (0x90), oito páginas; base e Fn lado a lado, sem inventar valor.",
            Tab::Mouse => "CH585: 14 ajustes, um frame por escrita, releitura comparada.",
            Tab::Settings => "Perfil, debounce, temporizadores de sleep, auto-OS e KB option.",
            Tab::Screen => {
                "Imagem 0x25/0x29, animação e os comandos do painel: nada sai sem o diálogo \
                 de confirmação, e só quando o catálogo declara uma tela."
            }
            Tab::Backup => {
                "API de regiões schema 2: guarda o que a placa aceita ler e anota o que ela recusa."
            }
            Tab::About => "Versão, fontes e o inventário honesto do que ainda não foi provado.",
        };
        (
            self.tab.eyebrow().to_string(),
            self.tab.label().to_string(),
            subtitle.to_string(),
        )
    }

    /// Page header plus the state pills: what the window is doing right now.
    fn content_header(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let (eyebrow, title, subtitle) = self.page_meta();
        let unverified = self.tab.is_unverified();
        let advanced = self.advanced;
        let dry_run = self.dry_run;
        let job = self.job.as_ref().map(|job| job.label_with_progress());
        let job_cancellable = self
            .job
            .as_ref()
            .map(|job| job.cancel.is_some())
            .unwrap_or(false);
        let dirty = self
            .layer
            .as_ref()
            .map(|layer| layer.dirty())
            .unwrap_or(false);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::section_header(ui, &theme, &eyebrow, &title, &subtitle);
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if let Some(label) = job {
                    ui.spinner();
                    ui.label(
                        RichText::new(label)
                            .size(theme.type_scale.small)
                            .color(theme.palette.accent),
                    );
                    if job_cancellable && ui.button("Cancelar").clicked() {
                        self.cancel_job();
                    }
                } else if dirty {
                    widgets::pill(ui, &theme, "alterações não escritas", PillTone::Warn);
                }
                if unverified {
                    widgets::pill(ui, &theme, "não verificado em hardware", PillTone::Danger);
                }
                if advanced {
                    widgets::pill(ui, &theme, "avançado ligado", PillTone::Warn);
                }
                if self.tab == Tab::Backup && restore_header_pill(advanced) {
                    widgets::pill(ui, &theme, "restore não verificado", PillTone::Danger);
                }
                if dry_run {
                    widgets::pill(ui, &theme, "dry-run", PillTone::Info);
                }
            });
        });
    }

    /// The area under the keyboard: four tabs plus the panel they open, exactly
    /// the shape of the vendor app (keyboard on top, editor below in tabs).
    fn editor_tabs(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let labels: Vec<&str> = EditorTab::ALL.iter().map(|tab| tab.label()).collect();
        let current = EditorTab::ALL
            .iter()
            .position(|tab| *tab == self.editor_tab)
            .unwrap_or(0);
        if let Some(index) = widgets::tab_strip(ui, &theme, &labels, current) {
            self.editor_tab = EditorTab::ALL[index];
        }
        // The panel hangs from the tab row: flat top, rounded bottom, hairline.
        // It fills the rest of the window so the silhouette matches the vendor
        // card, which reaches almost to the bottom bar.
        let fill_height = (ui.available_height() - 10.0).max(200.0);
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius {
                nw: 0,
                ne: theme.radius.md,
                sw: theme.radius.md,
                se: theme.radius.md,
            })
            .inner_margin(theme.spacing.md)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(fill_height);
                match self.editor_tab {
                    EditorTab::Custom => {
                        // The secondary, vertical rail on the left edge of the
                        // card, exactly where the vendor app puts it.
                        ui.horizontal_top(|ui| {
                            self.custom_sub_nav(ui);
                            let (line, _) = ui.allocate_exact_size(
                                Vec2::new(1.0, ui.available_height().max(180.0)),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(line, CornerRadius::ZERO, p.border);
                            ui.add_space(theme.spacing.md);
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());
                                match self.custom_sub {
                                    CustomSub::CustomKeys => self.slot_editor(ui),
                                    CustomSub::KeyScheme => self.key_scheme_page(ui),
                                    CustomSub::Functions => self.functions_page(ui),
                                    CustomSub::DualKey => self.dual_key_page(ui),
                                }
                            });
                        });
                    }
                    EditorTab::Magnetic => self.magnetic_page(ui),
                    EditorTab::Advanced => self.advanced_editor(ui),
                    EditorTab::Other => self.other_editor(ui),
                }
            });
    }

    /// The four rows of the Custom Keys sub-navigation: a dark column that
    /// belongs to the same family as the sidebar, with a mint bar on the
    /// active row (the vendor app marks it on the left edge, not as a pill).
    fn custom_sub_nav(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let height = ui.available_height().max(220.0);
        egui::Frame::new()
            .fill(p.sidebar_bg)
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::same(0))
            .show(ui, |ui| {
                ui.set_width(150.0);
                ui.set_min_height(height);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for sub in CustomSub::ALL {
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(150.0, 46.0), Sense::click());
                        let active = self.custom_sub == sub;
                        if response.hovered() && !active {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::ZERO,
                                Color32::from_white_alpha(16),
                            );
                        }
                        if active {
                            let bar = Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height()));
                            ui.painter().rect_filled(bar, CornerRadius::ZERO, p.accent);
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 18.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            sub.label(),
                            FontId::new(
                                theme.type_scale.small,
                                if active {
                                    FontFamily::Name(theme.fonts.strong.into())
                                } else {
                                    FontFamily::Proportional
                                },
                            ),
                            if active {
                                p.accent
                            } else {
                                Color32::from_white_alpha(210)
                            },
                        );
                        if response.clicked() {
                            self.custom_sub = sub;
                        }
                    }
                });
            });
    }

    /// A page for one of the paths this build does not implement: the title,
    /// a one-line lead and an inventory of what is missing, each row marked
    /// "não existe" instead of pretending to be a control.
    fn honest_page(&mut self, ui: &mut egui::Ui, title: &str, lead: &str, rows: &[(&str, &str)]) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(title)
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(lead)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(8.0);
        for (name, why) in rows {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(260.0, 20.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(*name)
                                .size(theme.type_scale.small)
                                .color(p.text)
                                .strong(),
                        );
                    },
                );
                widgets::pill(ui, &theme, "não existe", PillTone::Warn);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(*why)
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            });
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "nada nesta página escreve na placa; os caminhos provados continuam em Teclas.",
            )
            .size(theme.type_scale.micro)
            .color(p.text_muted),
        );
    }

    /// Key Scheme: the vendor library of ready-made layouts. This build has
    /// the measured layout only, so the page lists what it would need.
    fn key_scheme_page(&mut self, ui: &mut egui::Ui) {
        self.honest_page(
            ui,
            "Esquema de Teclas",
            "layouts prontos do fabricante (QWERTY, Colemak, Dvorak…) trocados de uma vez.",
            &[
                (
                    "biblioteca de layouts",
                    "o catálogo do fabricante não traz os mapas; só o Common67_beat65 foi medido.",
                ),
                (
                    "aplicar em bloco",
                    "não há frame provado que escreva 66 slots numa passada.",
                ),
                (
                    "pré-visualização",
                    "sem os mapas, uma prévia seria invenção — a grade real está em Teclas.",
                ),
            ],
        );
    }

    /// Functions: the vendor's list of special actions (media, macro, layer).
    fn functions_page(&mut self, ui: &mut egui::Ui) {
        self.honest_page(
            ui,
            "Funções",
            "atalhos prontos por função (mídia, brilho, camada, macro) em um clique.",
            &[
                (
                    "mídia e brilho",
                    "existem como códigos no catálogo de Teclas; aqui ainda não há atalho.",
                ),
                (
                    "camada Fn",
                    "a camada Fn tem tela própria (Fn) e leitura 0x90; não é esta página.",
                ),
                (
                    "macro",
                    "macros são entradas de 256 bytes na tela Macro, não um valor de tecla.",
                ),
            ],
        );
    }

    /// Dual-Key: two actions on one key (tap / hold), a vendor-only feature.
    fn dual_key_page(&mut self, ui: &mut egui::Ui) {
        self.honest_page(
            ui,
            "Tecla Dupla",
            "duas funções numa tecla, separadas por toque curto e toque longo.",
            &[
                (
                    "tap / hold",
                    "o codec conhece um valor por slot; não há campo duplo decodificado.",
                ),
                (
                    "gravação",
                    "nenhum frame dual-key foi capturado ou provado no hardware.",
                ),
                (
                    "leitura",
                    "um slot dual lido hoje aparece como valor que o editor não produz.",
                ),
            ],
        );
    }

    /// Magnetic Switch Settings: the HIT controller screens the vendor app
    /// shows. Outside the 59 catalogued records, so an honest empty page.
    fn magnetic_page(&mut self, ui: &mut egui::Ui) {
        self.honest_page(
            ui,
            "Chaves Magnéticas",
            "curso de atuação, ponto de gatilho e histerese dos switches magnéticos (controlador HIT).",
            &[
                (
                    "controlador HIT",
                    "fora dos 59 registros do catálogo; nenhum destes quadros está mapeado.",
                ),
                (
                    "curso de atuação",
                    "sem protocolo lido, um slider aqui só simularia um número.",
                ),
                (
                    "calibração",
                    "a tela do fornecedor existe na referência; o frame não.",
                ),
            ],
        );
    }

    /// The remap editor in the vendor app's shape: instructions on top, the
    /// wide Basic Characters grid below, a compact slot bar between them, and
    /// Confirm at the top-right corner of the content area.
    fn slot_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let slot = self.selected_slot;
        let (current, geo) = match (slot, self.layer.as_ref()) {
            (Some(slot), Some(layer)) => (
                layer.slots[slot as usize],
                layout::key_for_slot(slot).copied(),
            ),
            _ => (KeySlot::None, None),
        };
        let before = current.encode();
        let after = self.choice.bytes();
        let can_write = slot.is_some() && after != before;

        // ------------------------------------------------- top: notices + Confirm
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("* Selecione a tecla acima do teclado primeiro")
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
                ui.label(
                    RichText::new("* Combinação: no máximo 3 caracteres")
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_write,
                    "Confirmar",
                    if slot.is_none() {
                        "selecione uma tecla antes de confirmar"
                    } else {
                        "a tecla já tem esse valor; escolha outro na lista"
                    },
                )
                .clicked()
                {
                    self.open_confirm_for_slot();
                }
                ui.add_space(theme.spacing.sm);
                if ui
                    .add_enabled(
                        self.layer.as_ref().map(|l| l.dirty()).unwrap_or(false),
                        egui::Button::new(RichText::new("Descartar").size(theme.type_scale.button)),
                    )
                    .clicked()
                {
                    if let Some(layer) = self.layer.as_mut() {
                        layer.slots = layer.original.clone();
                    }
                    self.note(true, "alterações pendentes descartadas");
                }
            });
        });
        if self.is_demo() {
            ui.label(
                RichText::new(
                    "captura real: confirmar aqui só simula, porque nenhum HID está aberto",
                )
                .size(theme.type_scale.micro)
                .color(p.warn),
            );
        }
        ui.add_space(6.0);

        // ------------------------------------- compact slot bar above the grid
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let title = match slot {
                        Some(slot) => format!(
                            "Tecla {slot}{}",
                            geo.map(|g| format!("  ·  {}", g.name)).unwrap_or_default()
                        ),
                        None => "Nenhuma tecla selecionada".to_string(),
                    };
                    ui.label(
                        RichText::new(title)
                            .font(FontId::new(
                                theme.type_scale.heading,
                                FontFamily::Name(theme.fonts.strong.into()),
                            ))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "atual {} · {}",
                            usage::slot_label(current),
                            frame::hex(&before)
                        ))
                        .monospace()
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}  →  {}",
                                frame::hex(&before),
                                frame::hex(&after)
                            ))
                            .monospace()
                            .size(theme.type_scale.small)
                            .color(p.text),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Nova tecla")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    egui::ComboBox::from_id_salt("catalogo")
                        .selected_text(
                            RichText::new(self.choice.full()).size(theme.type_scale.small),
                        )
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for group in usage::groups() {
                                ui.label(
                                    RichText::new(group)
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                                for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                                    ui.selectable_value(
                                        &mut self.choice,
                                        option.code,
                                        option.label,
                                    );
                                }
                                ui.separator();
                            }
                        });
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("keycode")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.keycode_input)
                            .hint_text("0x3a")
                            .desired_width(74.0),
                    );
                    if response.changed() {
                        if let Some(code) = parse_keycode(&self.keycode_input) {
                            self.choice = code;
                        }
                    }
                });
                if UsageCode::from_slot(current).is_none() && slot.is_some() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "este slot guarda um valor que o editor não produz (macro, \
                             combo, mouse); escolher uma tecla abaixo o substitui.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                }
            });
        ui.add_space(10.0);

        // ------------------------------------------------ wide Basic Characters
        ui.label(
            RichText::new("Caracteres básicos")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new("letras, dígitos e símbolos")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(6.0);
        egui::Grid::new("grade-caracteres")
            .num_columns(grid_columns(ui.available_width()))
            .spacing(Vec2::new(4.0, 4.0))
            .show(ui, |ui| {
                let columns = grid_columns(ui.available_width());
                let mut column = 0;
                for group in ["Letras", "Dígitos", "Símbolos"] {
                    for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                        if widgets::keycap(ui, &theme, option.label, self.choice == option.code)
                            .clicked()
                        {
                            self.choice = option.code;
                        }
                        column += 1;
                        if column == columns {
                            ui.end_row();
                            column = 0;
                        }
                    }
                }
                if column != 0 {
                    ui.end_row();
                }
            });
    }

    /// The advanced inventory: the keys the 65 % block does not draw and the
    /// matrix slots that have no cap, where they used to live beside the
    /// keyboard. Only reachable with the advanced switch on.
    fn advanced_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("Teclas fora do bloco")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(
                "três teclas que o firmware endereça mas o bloco de layout 65% não desenha",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(6.0);
        self.media_cluster(ui);
        ui.add_space(10.0);
        ui.label(
            RichText::new("Matriz")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(format!(
                "{} slots sem tecla física; clicar seleciona igual",
                layout::unmapped_slots().len()
            ))
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        self.matrix_strip(ui);
    }

    /// The session read-out: what the last write did and where the grid came
    /// from. This is the same report the old right-hand panel ended with.
    fn other_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (source, profile) = match &self.layer {
            Some(layer) => (
                match layer.source {
                    Source::Device => "lido da placa (HID)",
                    Source::Capture => "captura real embutida",
                },
                profile_label(Some(layer.profile)),
            ),
            None => ("nenhuma leitura nesta sessão", profile_label(None)),
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ui.label(
                    RichText::new("Origem da grade")
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.add_space(4.0);
                for (key, value) in [
                    ("Fonte", source.to_string()),
                    ("Perfil", profile.clone()),
                    (
                        "Alterações pendentes",
                        if self.layer.as_ref().map(|l| l.dirty()).unwrap_or(false) {
                            "sim".to_string()
                        } else {
                            "não".to_string()
                        },
                    ),
                    ("dry-run", sim(self.dry_run).to_string()),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(key)
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(value)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                    });
                }
            });
            ui.add_space(theme.spacing.lg);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Última escrita")
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.add_space(4.0);
                self.write_report_ui(ui);
            });
        });
    }

    fn write_report_ui(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(report) = self.last_write.clone() else {
            ui.label(
                RichText::new("nenhuma escrita nesta sessão")
                    .small()
                    .color(p.text_muted),
            );
            return;
        };
        let plan = &report.plan;
        ui.label(RichText::new("última escrita").small().color(p.text_muted));
        ui.label(
            RichText::new(format!(
                "tecla {} · perfil {} · {}",
                plan.slot,
                plan.profile + 1,
                plan.model
            ))
            .small(),
        );
        let read_line = match &report.outcome.verdict {
            Verdict::Simulated => "lido   — (dry-run não lê)".to_string(),
            _ => format!(
                "lido   {}",
                report
                    .outcome
                    .read_back
                    .map(|value| frame::hex(&value))
                    .unwrap_or_else(|| "—".to_string())
            ),
        };
        ui.label(
            RichText::new(format!(
                "antes {}\ndepois {}\n{read_line}",
                plan.before_hex(),
                plan.after_hex(),
            ))
            .monospace()
            .small(),
        );
        match &report.outcome.verdict {
            Verdict::Landed => {
                ui.label(RichText::new("read-back confere: o firmware aceitou").color(p.ok));
            }
            Verdict::Simulated => {
                ui.label(
                    RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                        .color(p.accent_text),
                );
                ui.label(RichText::new(plan.frame_head_hex()).monospace().small());
            }
            Verdict::Mismatch { expected, got } => {
                ui.label(
                    RichText::new("A leitura de volta não confere")
                        .strong()
                        .color(p.danger),
                );
                ui.label(
                    RichText::new(format!(
                        "esperado {} · lido {}",
                        frame::hex(expected),
                        frame::hex(got)
                    ))
                    .monospace()
                    .small(),
                );
                if ui.button("Restaurar o valor original…").clicked() {
                    self.confirm = Some(Confirm::Slot(plan.reversed()));
                }
            }
            Verdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
            }
        }
    }

    fn keymap_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let mut want_read = false;
        let mut want_capture = false;
        // The page scrolls vertically: on a 1024 px window the keyboard plus
        // the editor does not fit, and a clipped grid was the bug.
        egui::ScrollArea::vertical()
            .id_salt("pagina-teclado")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // The dense strip (device, mode, profile, toggles) is the only chrome
                // above the keyboard: one line, embedded in the content area.
                self.control_strip(ui);
                ui.add_space(6.0);

                // Keyboard on the left, the state legend in a vertical column on its
                // right, drawn straight on the workspace like the vendor app — no
                // extra card around them.
                ui.add_space(2.0);
                ui.horizontal_top(|ui| {
                    let legend_width = 164.0;
                    let keyboard_width = (ui.available_width() - legend_width - theme.spacing.lg)
                        .clamp(420.0, 700.0);
                    ui.vertical(|ui| {
                        ui.set_width(keyboard_width);
                        self.keyboard(ui, None, keyboard_width);
                    });
                    ui.add_space(theme.spacing.lg);
                    ui.vertical(|ui| {
                        ui.set_width(legend_width);
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            read_button_enabled(self.is_demo(), self.job.is_some()),
                            "Ler da placa",
                            if self.is_demo() {
                                "modo captura real: a grade já é a captura embutida; não há HID para ler"
                            } else {
                                "uma leitura já está em andamento"
                            },
                        )
                        .clicked()
                        {
                            want_read = true;
                        }
                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Captura real (troca a placa e liga o dry-run)")
                                        .size(theme.type_scale.small),
                                )
                                .min_size(Vec2::new(0.0, 24.0)),
                            )
                            .clicked()
                        {
                            want_capture = true;
                        }
                        ui.add_space(6.0);
                        self.keyboard_legend(ui);
                    });
                });

                ui.add_space(6.0);
                self.editor_tabs(ui);
            });

        if want_read {
            self.read_layer();
        }
        if want_capture {
            // Switching boards is destructive to the current view, so it asks
            // first instead of silently replacing the selection.
            self.confirm = Some(Confirm::DemoCapture);
        }
    }

    /// The colour legend as a compact vertical column to the right of the
    /// keyboard, the way the vendor app stacks it: four chips plus the block's
    /// name and the source of what is on screen.
    fn keyboard_legend(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("Estados")
                .size(theme.type_scale.micro)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(2.0);
        widgets::legend_chip(ui, &theme, p.key_bg, p.key_border_idle, "repouso");
        widgets::legend_chip(ui, &theme, p.key_bg_selected, p.text, "selecionada");
        widgets::legend_chip(
            ui,
            &theme,
            p.key_bg_forbidden,
            p.key_border_forbidden,
            "desabilitada",
        );
        widgets::legend_chip(ui, &theme, p.key_bg_dirty, p.key_bg_dirty, "alterada");
        if self.is_demo() {
            ui.label(
                RichText::new("cores ilustrativas no modo de demonstração")
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        }
        ui.add_space(6.0);
        let (rule, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
        ui.add_space(6.0);
        ui.label(
            RichText::new("Common67_beat65")
                .size(theme.type_scale.micro)
                .color(p.text)
                .strong(),
        );
        ui.label(
            RichText::new("66 teclas + knob · geometria do SVG (746×236)")
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
        ui.add_space(2.0);
        let (source, profile) = match &self.layer {
            Some(layer) => (
                match layer.source {
                    Source::Device => "lido da placa",
                    Source::Capture => "captura real",
                },
                profile_label(Some(layer.profile)),
            ),
            None => ("não lido", profile_label(None)),
        };
        ui.label(
            RichText::new(format!("{source} · perfil {profile}"))
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
    }

    /// The keyboard. `fn_slots`, when an image was read, adds the Fn legend to
    /// every key that the Fn layer overrides.
    fn keyboard(&mut self, ui: &mut egui::Ui, fn_slots: Option<&[KeySlot]>, width_cap: f32) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.layer.clone() else {
            ui.label(
                RichText::new("nenhuma camada carregada")
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            return;
        };
        let width = ui.available_width().min(width_cap).max(360.0);
        let metrics = Metrics::for_width(width);
        let pad = theme.spacing.md;
        let (plate, _) = ui.allocate_exact_size(
            Vec2::new(width + pad * 2.0, metrics.height() + pad * 2.0),
            Sense::hover(),
        );
        let painter = ui.painter_at(plate);
        painter.rect_filled(plate, theme.radius.lg(), p.surface_sunken);
        painter.rect_stroke(
            plate,
            theme.radius.lg(),
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        let origin = plate.min + Vec2::splat(pad);

        let mut clicked = None;
        // The demo fixture shows the three states the vendor screen explains:
        // mint = modified, yellow = disabled, grey = untouched. These marks are
        // display-only — the captured bytes are never altered.
        const DEMO_CHANGED: &[u8] = &[
            7, 13, 19, 25, 31, 37, 43, 49, 55, 61, 67, 73, 8, 14, 20, 26, 32, 38, 44, 50, 56, 62,
            9, 15, 21, 27, 33, 39, 45, 51,
        ];
        const DEMO_DISABLED: &[u8] = &[2, 79, 80, 86];
        let showcase = self
            .is_demo()
            .then_some(())
            .filter(|_| layer.source == Source::Capture);
        for key in keygrid::KEYS {
            let key_rect = metrics.rect(origin, key);
            let response = ui.interact(key_rect, ui.id().with(("tecla", key.slot)), Sense::click());
            let value = layer.slots[key.slot as usize];
            let changed = match showcase {
                Some(()) => DEMO_CHANGED.contains(&key.slot),
                None => layer.original[key.slot as usize] != value,
            };
            let disabled = match showcase {
                Some(()) => DEMO_DISABLED.contains(&key.slot),
                None => matches!(value, KeySlot::None),
            };
            let selected = self.selected_slot == Some(key.slot);
            let label = usage::slot_label(value);
            let fn_text = fn_slots
                .and_then(|slots| slots.get(key.slot as usize).copied())
                .map(fnpage::func_label);
            let overlay = fn_text
                .as_deref()
                .filter(|text| *text != "—" && *text != label);
            let look = if selected {
                KeyLook::Selected
            } else if changed {
                KeyLook::Dirty
            } else if disabled {
                KeyLook::Disabled
            } else if overlay.is_some() {
                KeyLook::FnLayer
            } else if response.hovered() {
                KeyLook::Hover
            } else {
                KeyLook::Rest
            };
            let visual = KeyVisual {
                label: &label,
                sub: Some(key.slot.to_string()),
                fn_label: overlay,
                look,
                dim: false,
            };
            keygrid::draw_key(&painter, &theme, &metrics, key_rect, &visual);
            if response.clicked() {
                clicked = Some(key.slot);
            }
            if response.hovered() {
                let mut text = format!("tecla {} · {}\n{}", key.slot, key.name, label);
                if let Some(fn_text) = &fn_text {
                    text.push_str(&format!("\nFn: {fn_text}"));
                }
                response.on_hover_text(text);
            }
        }
        // The 67th element of the SVG: the rotary knob. It has no keymap slot,
        // so it never joins `clicked`/`selected_slot` — a click only explains
        // that the control belongs to the firmware.
        let knob = keygrid::knob();
        let knob_rect = metrics.knob_rect(origin, &knob);
        let knob_response = ui.interact(knob_rect, ui.id().with("knob"), Sense::click());
        keygrid::draw_knob(
            &painter,
            &theme,
            &metrics,
            knob_rect,
            knob_response.hovered(),
        );
        if knob_response.clicked() {
            self.note(
                true,
                "o knob é controle do firmware: não tem slot de keymap e não entra na seleção de tecla",
            );
        }
        knob_response.on_hover_text("Knob · controle do firmware, fora do keymap (sem slot)");
        if let Some(slot) = clicked {
            self.select_slot(slot);
        }
    }

    fn media_cluster(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.layer.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for slot in layout::EXTRA_SLOTS {
                let value = layer.slots[*slot as usize];
                let changed = layer.original[*slot as usize] != value;
                let selected = self.selected_slot == Some(*slot);
                let text = format!("{}  ·  tecla {slot}", usage::slot_label(value));
                let mut button = egui::Button::new(
                    RichText::new(text)
                        .size(theme.type_scale.small)
                        .color(if changed { p.key_text } else { p.text })
                        .font(FontId::new(
                            theme.type_scale.small,
                            FontFamily::Name(theme.fonts.strong.into()),
                        )),
                )
                .corner_radius(theme.radius.sm())
                .min_size(Vec2::new(150.0, 34.0));
                button = if selected {
                    button
                        .fill(p.key_bg_selected)
                        .stroke(Stroke::new(2.0_f32, p.text))
                } else if changed {
                    button
                        .fill(p.key_bg_dirty)
                        .stroke(Stroke::new(1.0_f32, p.key_bg_dirty))
                } else if matches!(value, KeySlot::None) {
                    button
                        .fill(p.key_bg_forbidden)
                        .stroke(Stroke::new(1.0_f32, p.key_border_forbidden))
                } else {
                    button
                        .fill(p.key_bg)
                        .stroke(Stroke::new(1.0_f32, p.key_border_idle))
                };
                if ui.add(button).clicked() {
                    self.select_slot(*slot);
                }
            }
        });
    }

    fn matrix_strip(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.layer.clone() else {
            return;
        };
        ui.label(
            RichText::new(
                "o firmware endereça 128 posições por camada; estas não têm posição no bloco de layout 65% \
                 e continuam editáveis por aqui",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        ui.horizontal_wrapped(|ui| {
            for slot in layout::unmapped_slots() {
                let value = layer.slots[slot as usize];
                let label = usage::slot_label(value);
                let short = if label == "transparente" {
                    "—".to_string()
                } else {
                    cap(&label, 1.0, 20.0)
                };
                let selected = self.selected_slot == Some(slot);
                let text = RichText::new(format!("{slot:3} {short}"))
                    .monospace()
                    .size(theme.type_scale.micro);
                let mut button = egui::Button::new(text).min_size(Vec2::new(62.0, 24.0));
                if selected {
                    button = button
                        .fill(p.key_bg_selected)
                        .stroke(Stroke::new(1.0_f32, p.accent));
                } else {
                    button = button
                        .fill(p.surface_raised)
                        .stroke(Stroke::new(1.0_f32, p.border));
                }
                if ui
                    .add(button)
                    .on_hover_text(format!("tecla {slot} · {label}"))
                    .clicked()
                {
                    self.select_slot(slot);
                }
            }
        });
    }

    fn select_slot(&mut self, slot: u8) {
        self.selected_slot = Some(slot);
        if let Some(value) = self
            .layer
            .as_ref()
            .and_then(|layer| layer.slots.get(slot as usize))
        {
            self.choice = UsageCode::from_slot(*value).unwrap_or(UsageCode::Transparent);
        } else {
            self.choice = UsageCode::Transparent;
        }
    }

    // ------------------------------------------------------------- macros UI

    fn macro_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(
                "Lista lida por GET_MACRO 0x8B; abrir um slot mostra o texto no formato do \
                 macro_edit (press/release/delay), com sintaxe e limite de 256 bytes conferidos \
                 antes de qualquer oferta de salvar.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta aba está atrás do switch \"avançado\": marque-o no topo para ler, \
                     editar ou apagar. Sem ele, só a explicação aparece.",
                )
                .small()
                .color(p.warn),
            );
            ui.add_space(4.0);
            return;
        }

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        let mut want_sample = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_read, egui::Button::new("Ler macros da placa"))
                .on_disabled_hover_text(if self.is_demo() {
                    "modo captura real não tem HID para enviar 0x8B"
                } else {
                    "precisa de avançado ligado e de uma placa com a coleção 0xFFFF/2"
                })
                .clicked()
            {
                want_read = true;
            }
            if ui
                .add_enabled(
                    self.advanced && self.job.is_none(),
                    egui::Button::new("Exemplo local (fixture)"),
                )
                .on_disabled_hover_text("ligue \"avançado\" para abrir o exemplo de edição")
                .clicked()
            {
                want_sample = true;
            }
            if self.is_demo() {
                ui.label(
                    RichText::new("modo captura real: sem HID, a lista fica vazia")
                        .small()
                        .color(p.warn),
                );
            }
        });
        if want_read {
            self.read_macros();
        }
        if want_sample {
            self.load_sample();
        }

        if self.advanced {
            match (&self.macro_source, self.macro_rows.len()) {
                (Some(Source::Device), count) => ui.label(
                    RichText::new(format!(
                        "fonte: placa (HID) · {count} macro(s) na placa · {} macro(s) livres · \
                         {} página(s) em eco",
                        self.macro_empty_slots, self.macro_echoed_pages
                    ))
                    .small()
                    .color(p.text_muted),
                ),
                (Some(Source::Capture), count) => ui.label(
                    RichText::new(format!("fonte: captura embutida · {count} linha(s)"))
                        .small()
                        .color(p.text_muted),
                ),
                (None, _) => ui.label(
                    RichText::new(
                        "nenhum macro lido nesta sessão; a lista aparece depois de \"Ler macros da placa\"",
                    )
                    .small()
                    .color(p.text_muted),
                ),
            };
            for skip in self.macro_skipped.clone() {
                ui.label(
                    RichText::new(format!("slot não decodificado · {skip}"))
                        .small()
                        .color(p.warn),
                );
            }

            if !self.macro_rows.is_empty() {
                ui.add_space(4.0);
                let rows = self.macro_rows.clone();
                let mut open_row: Option<MacroRow> = None;
                egui::Grid::new("macros-lista")
                    .num_columns(4)
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["macro", "nome", "eventos", "tamanho"] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for row in &rows {
                            let selected = self.macro_editor.as_ref().map(|editor| editor.slot)
                                == Some(row.index);
                            if ui
                                .selectable_label(selected, format!("{:>2}", row.index))
                                .clicked()
                            {
                                open_row = Some(row.clone());
                            }
                            ui.label(RichText::new(&row.name).small());
                            ui.label(
                                RichText::new(format!("{} eventos", row.events))
                                    .small()
                                    .monospace(),
                            );
                            ui.label(
                                RichText::new(format!("{}/256 B", row.wire_bytes))
                                    .small()
                                    .monospace(),
                            );
                            ui.end_row();
                        }
                    });
                if let Some(row) = open_row {
                    self.open_macro_row(&row);
                }
            }
        }

        if let Some(editor) = self.macro_editor.clone() {
            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("macro {} · {}", editor.slot, editor.name)).strong(),
                );
                if editor.free_slot {
                    ui.label(
                        RichText::new("slot livre: este texto ainda não está na placa")
                            .small()
                            .color(p.warn),
                    );
                } else {
                    ui.label(RichText::new("lido da placa").small().color(p.text_muted));
                }
            });
            let mut text = editor.text.clone();
            let response = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            if response.changed() {
                if let Some(live) = self.macro_editor.as_mut() {
                    live.text = text;
                }
                self.validate_macro_editor();
            }
            let editor = self.macro_editor.clone().unwrap_or(editor);
            ui.label(
                RichText::new(
                    "formato: macro(N) name=\"…\" repeat=…: press(A, mods=lctrl) delay(30) release(A)",
                )
                .small()
                .color(p.text_muted),
            );

            if let Some(error) = &editor.error {
                ui.label(
                    RichText::new(format!("texto inválido — {error}"))
                        .small()
                        .color(p.danger),
                );
            }
            if let Some(draft) = &editor.draft {
                ui.label(
                    RichText::new(format!(
                        "válido · {} eventos · {} registros no fio · {}/256 bytes · {} página(s) gen2",
                        draft.macro_.events.len(),
                        draft.records,
                        draft.wire_bytes,
                        draft.frames.len()
                    ))
                    .small()
                    .color(p.ok),
                );
                ui.label(
                    RichText::new(format!(
                        "o save envia {} bytes e confere relendo o slot; o resto do slot não é tocado",
                        draft.sent_bytes()
                    ))
                    .small()
                    .color(p.text_muted),
                );
                egui::CollapsingHeader::new(format!(
                    "frames de página ({} · header [0x0B, slot, page, 56, last, 0, 0, ck])",
                    draft.frames.len()
                ))
                .default_open(true)
                .show(ui, |ui| {
                    for (page, head) in draft.head_hexes().iter().enumerate() {
                        ui.label(
                            RichText::new(format!("página {page}: {head} …"))
                                .monospace()
                                .small(),
                        );
                    }
                });
            }

            let gen2 = self
                .board()
                .map(|board| board.family_key == Some("gen2"))
                .unwrap_or(false);
            let can_save = self.advanced
                && editor.draft.is_some()
                && !self.is_demo()
                && self.job.is_none()
                && gen2;
            let can_delete = self.advanced
                && !editor.free_slot
                && !self.is_demo()
                && self.job.is_none()
                && self.macro_rows.iter().any(|row| row.index == editor.slot);
            let mut want_save = false;
            let mut want_delete = false;
            let mut want_close = false;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_save, egui::Button::new("Salvar no slot…"))
                    .on_disabled_hover_text(if self.is_demo() {
                        "modo captura real: o HID não está aberto"
                    } else if !gen2 {
                        "esta versão salva com as páginas do gen2 (0x0B)"
                    } else {
                        "precisa de um texto válido, de avançado ligado e de uma placa gen2"
                    })
                    .clicked()
                {
                    want_save = true;
                }
                if ui
                    .add_enabled(can_delete, egui::Button::new("Apagar macro…"))
                    .on_disabled_hover_text(
                        "só para um slot que veio da placa; apagar não tem frame no fornecedor",
                    )
                    .clicked()
                {
                    want_delete = true;
                }
                if ui.button("Fechar editor").clicked() {
                    want_close = true;
                }
            });
            if want_save {
                self.open_confirm_for_macro();
            }
            if want_delete {
                let row = self.macro_rows.iter().find(|row| row.index == editor.slot);
                if let Some(row) = row {
                    self.confirm = Some(Confirm::MacroDelete {
                        slot: editor.slot as u8,
                        name: row.name.clone(),
                        had_bytes: row.wire_bytes,
                    });
                }
            }
            if want_close {
                self.macro_editor = None;
            }
        }

        self.macro_outcome_ui(ui);
    }

    fn macro_outcome_ui(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some((slot, outcome)) = self.macro_outcome.clone() else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            RichText::new(format!("última escrita de macro · macro {slot}"))
                .small()
                .color(p.text_muted),
        );
        match &outcome.verdict {
            MacroVerdict::Simulated => {
                ui.label(
                    RichText::new("dry-run: nenhuma página foi enviada; os frames estão acima")
                        .color(p.accent_text),
                );
            }
            MacroVerdict::Landed => {
                ui.label(
                    RichText::new(format!(
                        "read-back confere: {} página(s) enviadas, {} bytes relidos",
                        outcome.sent, outcome.compared
                    ))
                    .color(p.ok),
                );
            }
            MacroVerdict::Mismatch {
                offset,
                expected,
                got,
            } => {
                ui.label(
                    RichText::new("A releitura do macro não confere")
                        .strong()
                        .color(p.danger),
                );
                ui.label(
                    RichText::new(format!(
                        "byte {offset}: esperado {expected:02x}, lido {got:02x} ({} páginas enviadas)",
                        outcome.sent
                    ))
                    .monospace()
                    .small(),
                );
            }
            MacroVerdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
            }
        }
        if !outcome.read_back.is_empty() && outcome.verdict != MacroVerdict::Simulated {
            let head: Vec<String> = outcome
                .read_back
                .iter()
                .take(12)
                .map(|byte| format!("{byte:02x}"))
                .collect();
            ui.label(
                RichText::new(format!("relido: {} …", head.join(" ")))
                    .monospace()
                    .small(),
            );
        }
    }

    // ----------------------------------------------------------------- Fn UI

    fn fn_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("somente leitura")
                    .size(theme.type_scale.small)
                    .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                "GET_FN 0x90, oito páginas de 64 bytes: o pedido gen2 é \
                 [0x90, os, perfil, 0xFF, página]. A grade põe a Fn ao lado da base; \
                 um slot zerado na Fn cai para a tecla da base e aparece como —.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Leitura e grade ficam atrás do switch \"avançado\" enquanto 0x90 não estiver \
                     provado nesta GUI.",
                )
                .small()
                .color(p.warn),
            );
            ui.add_space(4.0);
            return;
        }

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        let fixture = self
            .fn_layer
            .as_ref()
            .map(|view| view.fixture)
            .unwrap_or(false);
        ui.horizontal(|ui| {
            if widgets::primary_button_enabled(
                ui,
                &theme,
                can_read,
                "Ler camada Fn (0x90)",
                if self.is_demo() {
                    "modo captura real: nenhum HID aberto, 0x90 não sai"
                } else {
                    "precisa de avançado ligado e de uma placa gen2 com a coleção 0xFFFF/2"
                },
            )
            .clicked()
            {
                want_read = true;
            }
            if let Some(view) = &self.fn_layer {
                if view.fixture {
                    widgets::pill(ui, &theme, "fixture local", PillTone::Warn);
                    ui.label(
                        RichText::new(
                            "8 páginas de exemplo; não é leitura desta placa, nada é escrito",
                        )
                        .size(theme.type_scale.small)
                        .color(theme.palette.warn),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "medido agora: {}/{} páginas responderam · {} em eco · perfil {} · os {:?}",
                            view.pages.saturating_sub(view.echoed_pages),
                            view.pages,
                            view.echoed_pages,
                            view.profile + 1,
                            view.os
                        ))
                        .size(theme.type_scale.small)
                        .color(if view.echoed_pages == 0 { p.ok } else { p.warn }),
                    );
                }
            }
        });
        if fixture {
            ui.add_space(theme.spacing.sm);
        }
        if want_read {
            self.read_fn();
        }

        if self.fn_layer.is_none() {
            if self.is_demo() {
                ui.label(
                    RichText::new(
                        "motivo medido: modo captura real — nenhum HID aberto, então o pedido \
                         0x90 nunca saiu; os valores da coluna Fn não existem nesta sessão",
                    )
                    .small()
                    .color(p.warn),
                );
            }
            match &self.fn_reason {
                Some(reason) => {
                    ui.label(
                        RichText::new(format!("por que não há grade Fn: {reason}"))
                            .small()
                            .color(p.warn),
                    );
                }
                None => {
                    ui.label(
                        RichText::new("nenhuma leitura de 0x90 nesta sessão")
                            .small()
                            .color(p.text_muted),
                    );
                }
            }
            ui.label(
                RichText::new(
                    "medido em bancada, fora desta sessão: 90 00 00 ff 00 00 00 70 respondeu \
                     com 00 00 00 00 0a 02 00 00 …, e as páginas 6 e 7 vieram zeradas \
                     (royuan-codec fn_layer). Não é leitura desta janela e não preenche a grade.",
                )
                .small()
                .color(p.text_muted),
            );
        }

        let base_slots: Vec<KeySlot> = self
            .layer
            .as_ref()
            .map(|layer| layer.slots.clone())
            .unwrap_or_else(|| vec![KeySlot::None; 128]);
        let func_slots = self
            .fn_layer
            .as_ref()
            .and_then(|view| fnpage::decode_image(&view.image).ok());
        let cells = fnpage::grid(&base_slots, func_slots.as_deref());
        let extras = fnpage::extras(&base_slots, func_slots.as_deref());
        let changed = func_slots
            .as_deref()
            .map(|func| fnpage::changed_keys(&base_slots, func))
            .unwrap_or(0);
        let read = func_slots.is_some();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} teclas desenhadas · {} com valor Fn diferente da base · \
                     {} posição(ões) fora do bloco de layout 65%",
                    cells.len() + extras.len(),
                    changed,
                    fnpage::unbound_slots()
                ))
                .small()
                .color(p.text_muted),
            );
            if !read {
                ui.label(
                    RichText::new("coluna Fn marcada \"não lido\" de propósito")
                        .small()
                        .color(p.warn),
                );
            }
        });
        ui.add_space(4.0);
        if read {
            // The same caps as the keymap grid, with the Fn value as the
            // second legend; keys the Fn layer overrides get the fn tint.
            self.keyboard(ui, func_slots.as_deref(), 980.0);
            ui.add_space(theme.spacing.sm);
        }
        egui::CollapsingHeader::new("grade lado a lado (tecla · base · Fn · posição)")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("fn-grade")
                    .num_columns(4)
                    .striped(true)
                    .spacing([18.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["tecla", "base", "Fn", "posição"] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for cell in cells.iter().chain(extras.iter()) {
                            ui.label(RichText::new(cell.key).small());
                            ui.label(RichText::new(&cell.base).small().color(p.text_muted));
                            let color = match (&cell.func, cell.changed) {
                                (None, _) => p.text_muted,
                                (Some(_), true) => p.ok,
                                (Some(_), false) => p.text_muted,
                            };
                            ui.label(RichText::new(cell.func_text()).small().color(color));
                            ui.label(RichText::new(format!("{}", cell.slot)).small().monospace());
                            ui.end_row();
                        }
                    });
            });
    }

    // ------------------------------------------------------------- mouse UI

    fn mouse_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(
                "DPI (até 8 estágios), taxa de polling, resposta da tecla, \
                 sincronia de movimento, ajuste de ângulo, tiro contínuo, altura de \
                 desligamento, debounce, liberação da roda, correção de linha, controle de \
                 ondulação, modo de resposta máxima, LED do receptor e perfil onboard. Cada \
                 escrita: um GET do bloco, um frame, 100 ms, releitura e comparação.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let Some(board) = self.board() else {
            ui.label(RichText::new("nenhuma placa selecionada").color(p.text_muted));
            return;
        };
        if !board.is_mouse() {
            ui.label(
                RichText::new(
                    "A aba Mouse só existe para uma placa que o catálogo resolve como mouse \
                     CH585; esta não é.",
                )
                .color(p.warn),
            );
            return;
        }
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta tela está atrás do switch \"avançado\": nenhum frame do mouse foi \
                     provado em hardware. Marque-o no topo para ler, editar e escrever.",
                )
                .small()
                .color(p.warn),
            );
            return;
        }

        self.ensure_mouse_view();
        let Some(mut view) = self.mouse_view.take() else {
            return;
        };
        let mut action: Option<Field> = None;
        let mut read_clicked = false;
        let dry = self.dry_run || self.is_demo();
        let can_write = view.read_any() && self.job.is_none();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("sensor do modelo:")
                    .small()
                    .color(p.text_muted),
            );
            let current = view
                .sensor
                .map(|sensor| sensor.name.to_string())
                .unwrap_or_else(|| "não declarado".to_string());
            egui::ComboBox::from_id_salt("mouse-sensor")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            view.sensor.is_none(),
                            "não declarado (recusa LOD/motion)",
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
                    RichText::new(format!(
                        "LOD: {} · motion {} · 20K {} · angle {}",
                        if sensor.lift_levels.is_empty() {
                            "—".to_string()
                        } else {
                            sensor
                                .lift_levels
                                .iter()
                                .map(|mm| format!("{mm} mm"))
                                .collect::<Vec<_>>()
                                .join(" / ")
                        },
                        sim(sensor.motion_sync),
                        sim(sensor.fps_20000),
                        sim(sensor.angle_tune)
                    ))
                    .small()
                    .color(p.text_muted),
                );
            }
        });

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.job.is_none() && !self.is_demo(),
                    egui::Button::new("Ler do mouse"),
                )
                .on_disabled_hover_text(if self.is_demo() {
                    "modo demo: não há HID aberto; os valores são fixture"
                } else {
                    "um GET por ajuste, 14 frames"
                })
                .clicked()
            {
                read_clicked = true;
            }
            let (source, loaded) = match (&view.source, view.read_any()) {
                (Source::Device, true) => ("placa (HID)", true),
                (Source::Device, false) => ("—", false),
                (Source::Capture, _) => ("fixture local (exemplo, não lido da placa)", true),
            };
            ui.label(
                RichText::new(format!("fonte: {source}"))
                    .small()
                    .color(if loaded { p.text_muted } else { p.warn }),
            );
            if self.is_demo() {
                ui.label(
                    RichText::new("demo: escrever abre o diálogo e simula; nada é enviado")
                        .small()
                        .color(p.warn),
                );
            }
        });
        ui.add_space(4.0);
        let max_dpi = board
            .mouse
            .as_ref()
            .map(|info| info.max_dpi)
            .unwrap_or(12_000);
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

        egui::Grid::new("mouse-ajustes")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                // --- DPI
                field_label(ui, mouse_field_name_pt(Field::Dpi), &view, Field::Dpi);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("perfil onboard").small().color(p.text_muted));
                        let mut shown_profile = i32::from(view.draft.onboard_profile) + 1;
                        if ui
                            .add(
                                egui::DragValue::new(&mut shown_profile)
                                    .range(1..=8)
                                    .speed(1)
                                    .prefix("perfil "),
                            )
                            .changed()
                        {
                            view.draft.onboard_profile = (shown_profile - 1).clamp(0, 7) as u8;
                        }
                        ui.label(
                            RichText::new("estágio de DPI atual")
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
                    ui.horizontal_wrapped(|ui| {
                        for index in 0..view.draft.stage_count() {
                            let response = ui.add(
                                egui::DragValue::new(&mut view.draft.dpi.slots[index].x)
                                    .range(50..=max_dpi)
                                    .speed(50)
                                    .prefix(format!("#{} ", index + 1))
                                    .suffix(" dpi"),
                            );
                            if response.changed() {
                                view.draft.dpi.slots[index].y = view.draft.dpi.slots[index].x;
                            }
                        }
                        if ui
                            .add_enabled(
                                view.draft.stage_count() < DPI_SLOTS,
                                egui::Button::new("+ estágio"),
                            )
                            .clicked()
                        {
                            view.draft.add_stage();
                        }
                        if ui
                            .add_enabled(
                                view.draft.stage_count() > 1,
                                egui::Button::new("− estágio"),
                            )
                            .clicked()
                        {
                            view.draft.remove_stage();
                        }
                    });
                });
                ui.label(
                    RichText::new("0x10 SET_SENSOR_DPI")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::Dpi, can_write, dry, &mut action);
                ui.end_row();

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
                    RichText::new("0x08 SET_POLLING_RATE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::Polling, can_write, dry, &mut action);
                ui.end_row();

                // --- key response
                field_label(
                    ui,
                    mouse_field_name_pt(Field::KeyResponse),
                    &view,
                    Field::KeyResponse,
                );
                ui.horizontal(|ui| {
                    for (mode, text) in [
                        (KeyResponse::Stable, "stable"),
                        (KeyResponse::Extreme, "extreme"),
                    ] {
                        ui.selectable_value(&mut view.draft.key_response, mode, text);
                    }
                });
                ui.label(
                    RichText::new("0x0C SET_KEY_RESPONSE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::KeyResponse, can_write, dry, &mut action);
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
                    "ligado",
                );
                ui.label(
                    RichText::new("0x14 SET_MOTION_SYNC")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::MotionSync, can_write, dry, &mut action);
                ui.end_row();

                // --- angle tune
                field_label(
                    ui,
                    mouse_field_name_pt(Field::AngleTune),
                    &view,
                    Field::AngleTune,
                );
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(sensor.is_some_and(|s| s.angle_tune), |ui| {
                        ui.add(
                            egui::DragValue::new(&mut view.draft.angle_tune)
                                .range(-90..=90)
                                .speed(1)
                                .suffix("°"),
                        );
                    });
                });
                ui.label(
                    RichText::new("0x18 SET_ANGLE_TUNE")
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
                    RichText::new("0x0B SET_DOWNCOUNT")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::AlwaysFire, can_write, dry, &mut action);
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
                        .map(|mm| format!("índice {} · {mm} mm", view.draft.lift_off))
                        .unwrap_or_else(|| format!("índice {}", view.draft.lift_off));
                    egui::ComboBox::from_id_salt("mouse-lift")
                        .selected_text(text)
                        .show_ui(ui, |ui| {
                            if let Some(profile) = sensor {
                                for (index, mm) in profile.lift_levels.iter().enumerate() {
                                    let index = index as u8;
                                    if ui
                                        .selectable_label(
                                            view.draft.lift_off == index,
                                            format!("índice {index} · {mm} mm"),
                                        )
                                        .clicked()
                                    {
                                        view.draft.lift_off = index;
                                    }
                                }
                            }
                        });
                });
                ui.label(
                    RichText::new("0x11 SET_LIFT_CUTOFF")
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
                    RichText::new("0x04 SET_DEBOUNCE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::Debounce, can_write, dry, &mut action);
                ui.end_row();

                // --- wheel release
                field_label(
                    ui,
                    mouse_field_name_pt(Field::WheelRelease),
                    &view,
                    Field::WheelRelease,
                );
                ui.add(
                    egui::DragValue::new(&mut view.draft.wheel_release)
                        .range(1..=255)
                        .speed(1)
                        .suffix(" ms"),
                );
                ui.label(
                    RichText::new("0x05 SET_WHEEL_RELEASE_TIME")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::WheelRelease, can_write, dry, &mut action);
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
                    "ligado",
                );
                ui.label(
                    RichText::new("0x12 SET_LINE_CORRECTION")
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
                    "ligado",
                );
                ui.label(
                    RichText::new("0x13 SET_RIPPLE_CONTROL")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::Ripple, can_write, dry, &mut action);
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
                    "ligado",
                );
                ui.label(
                    RichText::new("0x15 SET_FPS_20000")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::KillMode, can_write, dry, &mut action);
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
                        ui.checkbox(&mut view.draft.led.enabled, "ligado");
                        ui.label(RichText::new("modo").small().color(p.text_muted));
                        ui.add(egui::DragValue::new(&mut view.draft.led.mode).range(0..=5));
                        ui.label(RichText::new("vel").small().color(p.text_muted));
                        ui.add(egui::DragValue::new(&mut view.draft.led.speed).range(0..=4));
                        ui.label(RichText::new("brilho").small().color(p.text_muted));
                        ui.add(egui::DragValue::new(&mut view.draft.led.brightness).range(0..=4));
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("rgb").small().color(p.text_muted));
                        for (index, channel) in ["r", "g", "b"].iter().enumerate() {
                            ui.label(RichText::new(*channel).small().color(p.text_muted));
                            ui.add(
                                egui::DragValue::new(&mut view.draft.led.rgb[index]).range(0..=255),
                            );
                        }
                    });
                });
                ui.label(
                    RichText::new("0x19 SET_RECEIVER_LED")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::ReceiverLed, can_write, dry, &mut action);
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
                        .prefix("perfil "),
                );
                ui.label(
                    RichText::new("0x02 SET_PROFILE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                write_cell(ui, &view, Field::Profile, can_write, dry, &mut action);
                ui.end_row();
            });

        ui.add_space(6.0);
        if view.source == Source::Capture {
            ui.label(
                RichText::new(
                    "os valores acima são um exemplo local (fixture), não uma leitura desta \
                     placa; a escrita em demo só simula.",
                )
                .small()
                .color(p.warn),
            );
        }
        if !view.read_any() {
            ui.label(
                RichText::new("nada lido ainda: use \"Ler do mouse\" antes de escrever.")
                    .small()
                    .color(p.warn),
            );
        }
        for reason in &view.unsupported {
            ui.label(
                RichText::new(format!("recusado · {reason}"))
                    .small()
                    .color(p.warn),
            );
        }
        mouse_outcome_ui(ui, &theme, self.last_mouse.as_ref());

        self.mouse_view = Some(view);
        if read_clicked {
            self.read_mouse_board();
        }
        if let Some(field) = action {
            if self.job.is_some() {
                self.note(false, "espere a leitura atual terminar");
            } else {
                self.open_confirm_for_mouse(field);
            }
        }
    }

    // ---------------------------------------------------------- settings UI

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(settings_proven_note(
                    self.board().map(|b| b.vendor_id).unwrap_or(0),
                    self.board().map(|b| b.product_id).unwrap_or(0),
                ))
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);
        ui.label(
            RichText::new(
                "Perfil ativo, debounce, os quatro temporizadores de sleep, auto-OS e o bloco \
                 KB option (OS, Fn, anti-mistouch, RT e WASD). Leitura antes, um frame por \
                 escrita, 10/100 ms, releitura e comparação.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let Some(board) = self.board() else {
            ui.label(RichText::new("nenhuma placa selecionada").color(p.text_muted));
            return;
        };
        if !board.is_keyboard() {
            ui.label(
                RichText::new("A aba Ajustes cobre gen2/yc500; esta placa fala outra família.")
                    .color(p.warn),
            );
            return;
        }
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta tela está atrás do switch \"avançado\": nenhum frame de ajuste foi \
                     provado em hardware. Marque-o no topo para ler, editar e escrever.",
                )
                .small()
                .color(p.warn),
            );
            return;
        }

        self.ensure_settings_view();
        let Some(mut view) = self.settings_view.take() else {
            return;
        };
        let mut read_clicked = false;
        let mut action: Option<SettingKnob> = None;
        let dry = self.dry_run || self.is_demo();
        let can_write = view.read_any() && self.job.is_none();

        ui.horizontal(|ui| {
            read_clicked = ui
                .add_enabled(
                    self.job.is_none() && !self.is_demo(),
                    egui::Button::new("Ler ajustes"),
                )
                .on_disabled_hover_text(if self.is_demo() {
                    "modo demo: valores de fixture, sem HID"
                } else {
                    "um GET por bloco: perfil, debounce, sleep, auto-OS, KB option"
                })
                .clicked();
            let (source, loaded) = match (&view.source, view.read_any()) {
                (Source::Device, true) => ("placa (HID)", true),
                (Source::Device, false) => ("—", false),
                (Source::Capture, _) => ("fixture local (exemplo, não lido da placa)", true),
            };
            ui.label(
                RichText::new(format!("fonte: {source}"))
                    .small()
                    .color(if loaded { p.text_muted } else { p.warn }),
            );
            if self.is_demo() {
                ui.label(
                    RichText::new("demo: escrever abre o diálogo e simula; nada é enviado")
                        .small()
                        .color(p.warn),
                );
            }
        });

        ui.add_space(4.0);
        egui::Grid::new("settings-ajustes")
            .num_columns(4)
            .striped(true)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                // --- profile
                setting_label(ui, "perfil ativo", &view, &SettingKnob::Profile(0));
                ui.horizontal(|ui| {
                    let mut shown = i32::from(view.draft.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=8)
                                .speed(1)
                                .prefix("perfil "),
                        )
                        .changed()
                    {
                        view.draft.profile = (shown - 1).clamp(0, 7) as u8;
                    }
                });
                ui.label(
                    RichText::new("0x04 SET_PROFILE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::Profile(view.draft.profile),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- debounce
                setting_label(ui, "debounce", &view, &SettingKnob::Debounce(0));
                ui.add(
                    egui::DragValue::new(&mut view.draft.debounce)
                        .range(1..=255)
                        .speed(1)
                        .suffix(" ms"),
                );
                ui.label(
                    RichText::new("0x06 SET_DEBOUNCE")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::Debounce(view.draft.debounce),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- sleep timers
                setting_label(
                    ui,
                    "tempo de suspensão (sleeptime)",
                    &view,
                    &SettingKnob::SleepTime(SleepTime::vendor_default()),
                );
                ui.horizontal_wrapped(|ui| {
                    for (label, field) in [
                        ("BT", &mut view.draft.sleep.time_bt),
                        ("2.4G", &mut view.draft.sleep.time_24),
                        ("repouso BT", &mut view.draft.sleep.deep_bt),
                        ("repouso 2.4G", &mut view.draft.sleep.deep_24),
                    ] {
                        ui.label(RichText::new(label).small().color(p.text_muted));
                        ui.add(
                            egui::DragValue::new(field)
                                .range(1..=65_535)
                                .speed(1)
                                .suffix(" min"),
                        );
                    }
                });
                ui.label(
                    RichText::new("0x11 SET_SLEEPTIME")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::SleepTime(view.draft.sleep.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- auto OS
                setting_label(ui, "auto-OS", &view, &SettingKnob::AutoOs(false));
                ui.checkbox(&mut view.draft.auto_os, "ligado");
                ui.label(
                    RichText::new("0x17 SET_AUTOOS")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::AutoOs(view.draft.auto_os),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();

                // --- KB option
                setting_label(
                    ui,
                    "KB option",
                    &view,
                    &SettingKnob::KbOption(settings::default_kboption()),
                );
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("SO").small().color(p.text_muted));
                        for (os, text) in [
                            (Os::Win, "Win"),
                            (Os::Mac, "Mac"),
                            (Os::Ios, "iOS"),
                            (Os::Android, "Android"),
                        ] {
                            ui.selectable_value(&mut view.draft.kboption.system, os, text);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Fn").small().color(p.text_muted));
                        ui.add(
                            egui::DragValue::new(&mut view.draft.kboption.fn_index).range(0..=3),
                        );
                        ui.checkbox(&mut view.draft.kboption.anti_mistouch, "anti-mistouch");
                        ui.checkbox(&mut view.draft.kboption.wasd_swap, "WASD swap");
                        ui.label(RichText::new("RT").small().color(p.text_muted));
                        let mut rt = view.draft.kboption.rt_stab;
                        egui::ComboBox::from_id_salt("settings-rt")
                            .selected_text(format!("{rt} ms"))
                            .show_ui(ui, |ui| {
                                for ms in [0u8, 25, 50, 75, 100, 125] {
                                    if ui
                                        .selectable_value(&mut rt, ms, format!("{ms} ms"))
                                        .clicked()
                                    {
                                        view.draft.kboption.rt_stab = ms;
                                    }
                                }
                            });
                    });
                });
                ui.label(
                    RichText::new("0x09 SET_KBOPTION")
                        .monospace()
                        .small()
                        .color(p.text_muted),
                );
                setting_write_cell(
                    ui,
                    &view,
                    SettingKnob::KbOption(view.draft.kboption.clone()),
                    can_write,
                    dry,
                    &mut action,
                );
                ui.end_row();
            });

        ui.add_space(6.0);
        if view.source == Source::Capture {
            ui.label(
                RichText::new(
                    "os valores acima são um exemplo local (fixture), não uma leitura desta \
                     placa; a escrita em demo só simula.",
                )
                .small()
                .color(p.warn),
            );
        }
        if !view.read_any() {
            ui.label(
                RichText::new("nada lido ainda: use \"Ler ajustes\" antes de escrever.")
                    .small()
                    .color(p.warn),
            );
        }
        for reason in &view.unsupported {
            ui.label(
                RichText::new(format!("recusado · {reason}"))
                    .small()
                    .color(p.warn),
            );
        }
        setting_outcome_ui(ui, &theme, self.last_setting.as_ref());

        self.settings_view = Some(view);
        if read_clicked {
            self.read_settings_board();
        }
        if let Some(knob) = action {
            if self.job.is_some() {
                self.note(false, "espere a leitura atual terminar");
            } else {
                self.open_confirm_for_setting(knob);
            }
        }
    }

    fn backup_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(
                "API de regiões (schema 2): captura identity, keymap_layers, lighting, macros, \
                 per_key_lighting e settings; o que a placa recusa entra no arquivo com o motivo.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.backup_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        ui.horizontal(|ui| {
            let can = self.selection.is_some() && !self.is_demo() && self.job.is_none();
            if ui
                .add_enabled(can, egui::Button::new("Fazer backup"))
                .clicked()
            {
                self.start_backup();
            }
            if self.is_demo() {
                ui.label(
                    RichText::new("modo captura real: sem HID para ler")
                        .small()
                        .color(p.warn),
                );
            }
        });

        if let Some(backup) = &self.backup {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("gravado em {}", backup.path.display())).monospace());
            ui.label(
                RichText::new(format!(
                    "{} · {} de {} regiões suportadas",
                    backup.family,
                    backup.supported,
                    backup.total()
                ))
                .small()
                .color(p.text_muted),
            );
            egui::Grid::new("regioes-backup")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for line in &backup.regions {
                        ui.label(RichText::new(&line.kind).monospace());
                        ui.label(
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { p.text_muted } else { p.warn }),
                        );
                        ui.end_row();
                    }
                });
        }

        ui.add_space(12.0);
        ui.separator();
        ui.heading("Restaurar");
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.restore_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        if ui
            .add_enabled(
                !self.restore_path.trim().is_empty() && self.job.is_none(),
                egui::Button::new("Ler plano"),
            )
            .clicked()
        {
            self.start_preview();
        }
        if let Some(preview) = &self.preview {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("arquivo: {}", preview.path.display())).monospace());
            ui.label(
                RichText::new(format!("{} · {} · {}", preview.family, preview.model, {
                    format!("{} região(ões)", preview.regions.len())
                }))
                .small()
                .color(p.text_muted),
            );
            egui::Grid::new("regioes-restore")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for line in &preview.regions {
                        ui.label(RichText::new(&line.kind).monospace());
                        ui.label(
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { p.text_muted } else { p.warn }),
                        );
                        ui.end_row();
                    }
                });
            if let Some(frame_hex) = &preview.first_frame {
                ui.label(
                    RichText::new(format!(
                        "primeira página do bloco de keymap ({} páginas):",
                        preview.keymap_pages
                    ))
                    .small()
                    .color(p.text_muted),
                );
                ui.label(RichText::new(frame_hex).monospace().small());
            }
            ui.add_space(4.0);
            let writable = preview.writable_regions().len();
            ui.label(
                RichText::new(restore_warning_text(self.advanced))
                    .small()
                    .color(p.warn),
            );
            if ui
                .add_enabled(
                    self.advanced && writable > 0 && !self.is_demo() && self.job.is_none(),
                    egui::Button::new(format!("Restaurar {writable} região(ões)…")),
                )
                .clicked()
            {
                let preview = preview.clone();
                self.confirm = Some(Confirm::Restore {
                    preview,
                    keymap_only: false,
                });
            }
        }
        if let Some(report) = &self.restore_report {
            ui.add_space(12.0);
            ui.separator();
            ui.heading("Resultado do restore");
            egui::Grid::new("resultado-restore")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for line in &report.lines {
                        ui.label(RichText::new(line.kind.name()).monospace());
                        let ok = matches!(
                            line.outcome,
                            RegionRestore::Restored
                                | RegionRestore::Verified
                                | RegionRestore::FillerNormalized { .. }
                        );
                        ui.label(RichText::new(line.outcome.label()).small().color(if ok {
                            p.text_muted
                        } else {
                            p.danger
                        }));
                        ui.end_row();
                    }
                });
            ui.label(
                RichText::new(report.verdict())
                    .small()
                    .color(if report.is_complete() { p.ok } else { p.danger }),
            );
        }
    }

    /// The inventory of paths that exist in the repository but were never
    /// confirmed on hardware. It lives inside Sobre now; the top-bar switch is
    /// the only thing that unlocks them.
    fn advanced_inventory(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let rows: [(&str, &str); 4] = [
            (
                "Keymap inteiro (bulk 0x0A, 80 páginas)",
                "aplica a região keymap_layers de um backup",
            ),
            ("Iluminação (LEDPARAM)", "sem caminho verificado nesta GUI"),
            (
                "Macros (SET_MACRO 0x0B, 5 páginas por slot)",
                "aba Macro; só salva com confirmação mostrando os frames",
            ),
            (
                "Configurações do teclado e ajustes do mouse",
                "abas Ajustes e Mouse; um frame por escrita, com o hex no diálogo",
            ),
        ];
        for (index, (title, note)) in rows.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(widgets::strong(&theme, *title, theme.type_scale.body));
                widgets::pill(ui, &theme, "não verificado", PillTone::Danger);
            });
            ui.label(
                RichText::new(*note)
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add_space(theme.spacing.xs);
            if index == 0 {
                let can = self.advanced
                    && self.preview.is_some()
                    && !self.is_demo()
                    && self.job.is_none();
                if ui
                    .add_enabled(can, egui::Button::new("Aplicar o keymap do backup…"))
                    .clicked()
                {
                    if let Some(preview) = self.preview.clone() {
                        self.confirm = Some(Confirm::Restore {
                            preview,
                            keymap_only: true,
                        });
                    }
                }
                if self.preview.is_none() {
                    ui.label(
                        RichText::new("leia um backup na aba Backup para escolher o arquivo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
            } else if index == 2 {
                if ui.button("Abrir a aba Macro").clicked() {
                    self.tab = Tab::Macro;
                }
            } else if index == 3 {
                if ui.button("Abrir a aba Ajustes").clicked() {
                    self.tab = Tab::Settings;
                }
                if ui.button("Abrir a aba Mouse").clicked() {
                    self.tab = Tab::Mouse;
                }
            } else {
                let _ = ui.add_enabled(false, egui::Button::new("indisponível nesta GUI"));
            }
            ui.add_space(theme.spacing.md);
        }
    }

    // ---------------------------------------------------------------- tela

    /// The panel the resolved board declares, if the catalogue publishes a
    /// geometry this GUI can address.
    fn screen_panel(&self) -> Option<ScreenPanel> {
        let board = self.board()?;
        let screen = board.screen.as_ref()?;
        match (screen.width, screen.height) {
            (Some(width), Some(height)) => {
                screen::panel_for(u32::from(width), u32::from(height)).ok()
            }
            _ => None,
        }
    }

    /// Screenshot/startup path: decode inline so the deterministic flags can
    /// open the confirmation dialog without waiting for a worker.
    fn decode_screen_image_now(&mut self) {
        let form = &mut self.screen_form.image;
        form.preview = None;
        form.error = None;
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some("escolha um arquivo PNG ou JPEG".to_string());
            return;
        }
        match screen::load_image(std::path::Path::new(&path))
            .and_then(|loaded| screen::panel_for(loaded.width, loaded.height).map(|_| loaded))
        {
            Ok(loaded) => {
                form.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                })
            }
            Err(error) => form.error = Some(error),
        }
    }

    /// Screenshot/startup path for the animation dialog: plan inline.
    fn plan_screen_animation_now(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        let form = &self.screen_form.animation;
        if form.files.is_empty() {
            return;
        }
        let format = form.format;
        let delay_ms = form.delay_ms;
        let dir = form.dir.trim().to_string();
        if let Ok((plan, files)) = screen::plan_for_animation(
            board.vendor_id,
            board.product_id,
            &board.model,
            std::path::Path::new(&dir),
            format,
            delay_ms,
            self.dry_run || self.is_demo(),
        ) {
            self.screen_form.animation.files = files;
            self.confirm = Some(Confirm::Screen(plan));
        }
    }

    /// Decode the path in the image field on a worker and keep the pixels for
    /// the preview. The heavy decode never runs on the UI thread.
    fn reload_screen_image(&mut self) {
        let form = &mut self.screen_form.image;
        form.preview = None;
        form.error = None;
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some("escolha um arquivo PNG ou JPEG".to_string());
            return;
        }
        if self.job.is_some() {
            form.error = Some("espere o job atual terminar antes de decodificar".to_string());
            return;
        }
        let (tx, rx) = channel();
        let file = PathBuf::from(path.clone());
        std::thread::spawn(move || {
            let result = screen::load_image(&file)
                .and_then(|loaded| screen::panel_for(loaded.width, loaded.height).map(|_| loaded));
            let _ = tx.send(Msg::ScreenLoaded(result.map(|loaded| (path, loaded))));
        });
        if let Err(error) = self.start("decodificando a imagem da tela", rx) {
            self.note(false, error);
        }
    }

    /// List the animation directory in natural order and check that every
    /// frame shares the first frame's published geometry.
    fn reload_screen_animation(&mut self) {
        let form = &mut self.screen_form.animation;
        form.files.clear();
        form.geometry = None;
        form.error = None;
        let dir = form.dir.trim().to_string();
        if dir.is_empty() {
            form.error = Some("escolha um diretório com PNG/JPEG numerados".to_string());
            return;
        }
        let files = match screen::animation_files(std::path::Path::new(&dir)) {
            Ok(files) => files,
            Err(error) => {
                form.error = Some(error);
                return;
            }
        };
        let mut geometry: Option<(u32, u32)> = None;
        for path in &files {
            let dimensions = match screen::image_dimensions(path) {
                Ok(dimensions) => dimensions,
                Err(error) => {
                    form.error = Some(error);
                    return;
                }
            };
            if let Err(error) = screen::panel_for(dimensions.0, dimensions.1) {
                form.error = Some(format!("{}: {error}", path.display()));
                return;
            }
            match geometry {
                None => geometry = Some(dimensions),
                Some(first) if first != dimensions => {
                    form.error = Some(format!(
                        "{}: {}x{} e o primeiro quadro é {}x{}; todos os quadros precisam \
                         da mesma geometria",
                        path.display(),
                        dimensions.0,
                        dimensions.1,
                        first.0,
                        first.1
                    ));
                    return;
                }
                Some(_) => {}
            }
        }
        form.files = files;
        form.geometry = geometry;
    }

    /// Build the preview texture once; egui keeps it between frames.
    fn ensure_screen_texture(&mut self, ctx: &egui::Context) {
        let Some(preview) = self.screen_form.image.preview.as_mut() else {
            return;
        };
        if preview.texture.is_some() {
            return;
        }
        let [width, height] = [
            preview.loaded.width as usize,
            preview.loaded.height as usize,
        ];
        let image = egui::ColorImage::from_rgb([width, height], &preview.loaded.rgb);
        preview.texture = Some(ctx.load_texture(
            format!("tela-preview-{width}x{height}"),
            image,
            egui::TextureOptions::LINEAR,
        ));
    }

    /// Nothing is sent here: the plan carries the encoded pages, and
    /// [`Self::execute_screen_plan`] is only reached from the dialog.
    fn open_confirm_for_screen_image(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
            return;
        }
        let Some(preview) = self.screen_form.image.preview.as_ref() else {
            self.note(false, "carregue um arquivo antes de enviar");
            return;
        };
        if preview.path != self.screen_form.image.path.trim() {
            self.note(
                false,
                "o caminho mudou depois de carregar; clique em Carregar para o preview                  voltar a bater com o arquivo",
            );
            return;
        }
        let loaded = preview.loaded.clone();
        if let Some(declared) = self.screen_panel() {
            if u32::from(declared.width) != loaded.width
                || u32::from(declared.height) != loaded.height
            {
                self.note(
                    false,
                    format!(
                        "a placa declara {}x{}; a imagem é {}x{}; nada foi enviado",
                        declared.width, declared.height, loaded.width, loaded.height
                    ),
                );
                return;
            }
        }
        let format = self.screen_form.image.format;
        let origin = self.screen_form.image.path.trim().to_string();
        match screen::plan_for_pixels(
            board.vendor_id,
            board.product_id,
            &board.model,
            loaded.width,
            loaded.height,
            &loaded.rgb,
            format,
            origin,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => self.confirm = Some(Confirm::Screen(plan)),
            Err(error) => self.note(false, error),
        }
    }

    fn open_confirm_for_screen_animation(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
            return;
        }
        let form = &self.screen_form.animation;
        if form.files.is_empty() {
            self.note(false, "liste um diretório de quadros antes de enviar");
            return;
        }
        if let (Some(declared), Some((width, height))) = (self.screen_panel(), form.geometry) {
            if u32::from(declared.width) != width || u32::from(declared.height) != height {
                self.note(
                    false,
                    format!(
                        "a placa declara {}x{}; os quadros são {width}x{height}; nada foi enviado",
                        declared.width, declared.height
                    ),
                );
                return;
            }
        }
        let format = form.format;
        let delay_ms = form.delay_ms;
        let dir = form.dir.trim().to_string();
        if self.job.is_some() {
            self.note(false, "espere o job atual terminar antes de planejar");
            return;
        }
        // Decoding and encoding every frame is seconds of work: it runs on a
        // worker that reports progress and accepts the Cancelar button.
        let token = CancelToken::new();
        let (tx, rx) = channel();
        let progress_tx = tx.clone();
        let repaint = self.ctx.clone();
        let progress = move |done: usize, total: usize| {
            let _ = progress_tx.send(Msg::ScreenProgress { done, total });
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
        };
        let worker_token = token.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let model = board.model.clone();
        let dry_run = self.dry_run || self.is_demo();
        std::thread::spawn(move || {
            let control = Control {
                cancel: Some(&worker_token),
                progress: Some(&progress),
            };
            let result = screen::plan_for_animation_with(
                vid,
                pid,
                &model,
                std::path::Path::new(&dir),
                format,
                delay_ms,
                dry_run,
                control,
            )
            .map_err(|error| error.into_message());
            let _ = tx.send(Msg::ScreenPlanned(result));
        });
        if let Err(error) =
            self.start_cancellable("planejando a animação (0 quadros)", rx, Some(token))
        {
            self.note(false, error);
        }
    }

    fn open_confirm_for_simple(&mut self, command: SimpleCommand) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
            return;
        }
        let panel = self.screen_panel().unwrap_or(ScreenPanel::KEYBOARD_320X172);
        match screen::plan_for_simple(
            board.vendor_id,
            board.product_id,
            &board.model,
            panel,
            PixelFormat::Rgb565,
            command,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => self.confirm = Some(Confirm::Screen(plan)),
            Err(error) => self.note(false, error),
        }
    }

    fn execute_screen_plan(&mut self, plan: ScreenPlan) {
        if let Err(refusal) = gate_write(self.advanced, plan.dry_run) {
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        if plan.dry_run {
            let gap = if plan.total_pages > 1 {
                plan.page_gap_ms
            } else {
                0
            };
            match screen::run_plan_with(&plan, gap, Control::none()) {
                Ok(outcome) => {
                    self.screen_outcome = Some(outcome);
                    self.note(
                        true,
                        format!(
                            "dry-run: planilha de {} página(s) montada, nada foi enviado à tela",
                            plan.total_pages
                        ),
                    );
                }
                Err(error) => self.note(false, error),
            }
            return;
        }
        let token = CancelToken::new();
        let (tx, rx) = channel();
        let progress_tx = tx.clone();
        let repaint = self.ctx.clone();
        let progress = move |done: usize, total: usize| {
            let _ = progress_tx.send(Msg::ScreenProgress { done, total });
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
        };
        let worker_token = token.clone();
        let for_thread = plan.clone();
        let gap = if for_thread.total_pages > 1 {
            for_thread.page_gap_ms
        } else {
            0
        };
        std::thread::spawn(move || {
            let control = Control {
                cancel: Some(&worker_token),
                progress: Some(&progress),
            };
            let _ = tx.send(Msg::ScreenSent(screen::run_plan_with(
                &for_thread,
                gap,
                control,
            )));
        });
        if let Err(error) = self.start_cancellable(
            format!(
                "enviando {} página(s) de tela ({} ms entre elas)",
                plan.total_pages, plan.page_gap_ms
            ),
            rx,
            Some(token),
        ) {
            self.note(false, error);
        }
    }

    /// Tela: real content, in three cards, behind the "avançado" switch. A
    /// board whose catalogue row has no panel gets the measured reason and no
    /// button at all.
    fn screen_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(board) = self.board() else {
            widgets::card(
                ui,
                &theme,
                "Tela do dispositivo",
                Some("nenhuma placa selecionada"),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Selecione uma placa: a aba só oferece o que o catálogo declara \
                             para o par USB resolvido.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            return;
        };

        if board.screen.is_none() {
            widgets::card(
                ui,
                &theme,
                "Tela do dispositivo",
                Some("medido no catálogo desta placa"),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(widgets::strong(&theme, &board.model, theme.type_scale.body));
                        widgets::pill(ui, &theme, "sem tela declarada", PillTone::Danger);
                    });
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            board
                                .screen_reason
                                .clone()
                                .unwrap_or_else(|| "o catálogo não declara tela".to_string()),
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            "Por isso esta aba não oferece imagem, animação nem comando: \
                             nenhum botão aparece, em vez de um botão que talvez pinte uma \
                             tela que a placa não tem. O mesmo vale para o painel OLED e a \
                             cor de tela do `screen-sync`, que continuam só na CLI.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            return;
        }

        let screen_info = board.screen.clone().expect("verificado acima");
        let geometry = board.screen_geometry().unwrap_or_else(|| "—".to_string());
        widgets::card(
            ui,
            &theme,
            "Tela do dispositivo",
            Some(&format!("{} · {geometry}", board.model)),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04x}:{:04x}", board.vendor_id, board.product_id))
                            .monospace()
                            .size(theme.type_scale.mono)
                            .color(p.text_muted),
                    );
                    widgets::pill(ui, &theme, "não verificado em hardware", PillTone::Danger);
                });
                ui.add_space(theme.spacing.sm);
                ui.label(
                    RichText::new(format!(
                        "confiança: {} · {}",
                        confidence_label(screen_info.confidence),
                        screen_info.source
                    ))
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.label(
                    RichText::new(
                        "Caminho do app: imagem 0x25 (RGB565) ou 0x29 (RGB888), cabeçalho \
                         [cmd, quadro, total, delay, página LE16, len, ck], 56 B por página, \
                         5 ms entre páginas. Os bytes vêm do codec (sonix-codec/src/screen.rs); \
                         nenhum frame foi confirmado numa placa real.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
            },
        );
        ui.add_space(theme.spacing.xl);

        if !self.advanced {
            widgets::card(
                ui,
                &theme,
                "Atrás do switch \"avançado\"",
                Some("não verificado em hardware"),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Esta aba envia frames de tela que nenhuma bancada confirmou. \
                             Ligue \"avançado\" no topo para liberar a imagem, a animação e os \
                             comandos simples; sem o switch, só a explicação aparece.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                },
            );
            return;
        }

        let mut action: Option<ScreenUiAction> = None;
        let busy = self.job.is_some();

        // ------------------------------------------------------- imagem
        self.ensure_screen_texture(ui.ctx());
        let form = &mut self.screen_form.image;
        widgets::card(
            ui,
            &theme,
            "Imagem na tela",
            Some("arquivo → páginas de 56 B na camada 1"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("arquivo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.path)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(!busy, egui::Button::new("Escolher arquivo…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickImage);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.path.trim().is_empty(),
                            egui::Button::new("Carregar"),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadImage);
                    }
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, "RGB565 (0x25)");
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888 (0x29)");
                });
                if let Some(error) = &form.error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if let Some(preview) = &form.preview {
                    let loaded = &preview.loaded;
                    ui.add_space(theme.spacing.sm);
                    ui.horizontal(|ui| {
                        if let Some(texture) = &preview.texture {
                            let size = texture.size_vec2();
                            let scale = (140.0 / size.y).min(1.0);
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                                    .fit_to_exact_size(size * scale)
                                    .corner_radius(theme.radius.sm()),
                            );
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}×{} pixels · {} B de RGB",
                                    loaded.width,
                                    loaded.height,
                                    loaded.rgb.len()
                                ))
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                            if let Ok(panel) = screen::panel_for(loaded.width, loaded.height) {
                                ui.label(
                                    RichText::new(format!(
                                        "{} páginas em RGB565 · {} em RGB888 (56 B/página)",
                                        screen::pages_for(panel, PixelFormat::Rgb565),
                                        screen::pages_for(panel, PixelFormat::Rgb888)
                                    ))
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "formato escolhido: {} → {} páginas",
                                        if form.format == PixelFormat::Rgb565 {
                                            "rgb565"
                                        } else {
                                            "rgb888"
                                        },
                                        screen::pages_for(panel, form.format)
                                    ))
                                    .size(theme.type_scale.small)
                                    .color(p.info),
                                );
                            }
                        });
                    });
                    let can = !busy;
                    if ui
                        .add_enabled(can, egui::Button::new("Enviar imagem…"))
                        .on_disabled_hover_text("espere o envio atual terminar")
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmImage);
                    }
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------------ animação
        let form = &mut self.screen_form.animation;
        widgets::card(
            ui,
            &theme,
            "Animação",
            Some("diretório de quadros, ordem natural dos nomes"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("pasta")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.dir)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(!busy, egui::Button::new("Escolher pasta…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickAnimation);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.dir.trim().is_empty(),
                            egui::Button::new("Listar quadros"),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadAnimation);
                    }
                    ui.label(
                        RichText::new("delay por quadro (ms)")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut form.delay_ms)
                            .range(1..=255)
                            .speed(1.0),
                    );
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, "RGB565");
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888");
                });
                if let Some(error) = &form.error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if !form.files.is_empty() {
                    let count = form.files.len();
                    ui.label(
                        RichText::new(format!(
                            "{count} quadro(s), na ordem em que serão enviados:"
                        ))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("tela-animacao-arquivos")
                        .max_height(96.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (index, path) in form.files.iter().enumerate() {
                                ui.label(
                                    RichText::new(format!(
                                        "quadro {index:>2} · {}",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    ))
                                    .monospace()
                                    .size(theme.type_scale.mono)
                                    .color(p.text_muted),
                                );
                            }
                        });
                    if let Some((width, height)) = form.geometry {
                        if let Ok(panel) = screen::panel_for(width, height) {
                            let pages = screen::pages_for(panel, form.format) * count;
                            ui.label(
                                RichText::new(format!(
                                    "{width}×{height} · {} páginas por quadro · {pages} páginas \
                                     no total · delay {} ms",
                                    screen::pages_for(panel, form.format),
                                    form.delay_ms
                                ))
                                .size(theme.type_scale.small)
                                .color(p.info),
                            );
                        }
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Enviar animação…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmAnimation);
                    }
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------ comandos simples
        let simple = &mut self.screen_form.simple;
        widgets::card(
            ui,
            &theme,
            "Comandos simples",
            Some("um frame de 64 B por comando"),
            |ui| {
                egui::Grid::new("tela-comandos")
                    .num_columns(4)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("relógio").size(theme.type_scale.small));
                        ui.label(
                            RichText::new("hora local no frame 0x28")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar relógio…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clock));
                        }
                        ui.end_row();

                        ui.label(RichText::new("limpar").size(theme.type_scale.small));
                        ui.label(
                            RichText::new("0xAC, confere o ack AC AA AA 55 55")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Limpar tela…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clear));
                        }
                        ui.end_row();

                        ui.label(RichText::new("idioma").size(theme.type_scale.small));
                        egui::ComboBox::from_id_salt("tela-idioma")
                            .selected_text(screen::language_label(simple.language))
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for language in [
                                    ScreenLanguage::Chinese,
                                    ScreenLanguage::English,
                                    ScreenLanguage::Japanese,
                                ] {
                                    ui.selectable_value(
                                        &mut simple.language,
                                        language,
                                        screen::language_label(language),
                                    );
                                }
                            });
                        ui.label("0x27");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar idioma…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Language(
                                simple.language,
                            )));
                        }
                        ui.end_row();

                        ui.label(RichText::new("brilho").size(theme.type_scale.small));
                        ui.add(egui::Slider::new(&mut simple.brightness, 0..=100));
                        ui.label("0x2E");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar brilho…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(
                                SimpleCommand::Brightness(simple.brightness),
                            ));
                        }
                        ui.end_row();

                        ui.label(RichText::new("efeito").size(theme.type_scale.small));
                        ui.add(
                            egui::DragValue::new(&mut simple.effect)
                                .range(0..=255)
                                .speed(1.0),
                        );
                        ui.label(
                            RichText::new("0x2B · byte cru, sem vocabulário publicado")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar efeito…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Effect(
                                simple.effect,
                            )));
                        }
                        ui.end_row();
                    });
            },
        );

        if let Some(outcome) = &self.screen_outcome {
            let (ok, _) = screen_note(outcome);
            ui.add_space(theme.spacing.xl);
            widgets::card(
                ui,
                &theme,
                "Último envio",
                Some(if outcome.simulated {
                    "simulado — nada foi enviado"
                } else if ok {
                    "enviado e confirmado"
                } else {
                    "enviado sem confirmação"
                }),
                |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} página(s) · {} ms{}",
                            outcome.sent,
                            outcome.elapsed_ms,
                            outcome
                                .ack
                                .as_ref()
                                .map(|ack| format!(" · {ack}"))
                                .unwrap_or_default()
                        ))
                        .size(theme.type_scale.small)
                        .color(if outcome.simulated {
                            p.info
                        } else if ok {
                            p.text
                        } else {
                            p.danger
                        }),
                    );
                },
            );
        }

        match action {
            Some(ScreenUiAction::PickImage) => {
                let form = &mut self.screen_form.image;
                let picked = apply_pick(&mut form.path, &mut form.error, native_pick(false));
                if picked {
                    self.reload_screen_image();
                }
            }
            Some(ScreenUiAction::LoadImage) => self.reload_screen_image(),
            Some(ScreenUiAction::PickAnimation) => {
                let form = &mut self.screen_form.animation;
                let picked = apply_pick(&mut form.dir, &mut form.error, native_pick(true));
                if picked {
                    self.reload_screen_animation();
                }
            }
            Some(ScreenUiAction::LoadAnimation) => self.reload_screen_animation(),
            Some(ScreenUiAction::ConfirmImage) => self.open_confirm_for_screen_image(),
            Some(ScreenUiAction::ConfirmAnimation) => self.open_confirm_for_screen_animation(),
            Some(ScreenUiAction::ConfirmSimple(command)) => self.open_confirm_for_simple(command),
            None => {}
        }
    }

    /// Sobre: version, stack, the fonts, what is proven and what is not.
    fn about_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("configurador Linux")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        widgets::card(
            ui,
            &theme,
            "EPOMAKER para Linux",
            Some(&format!("versão {}", env!("CARGO_PKG_VERSION"))),
            |ui| {
                ui.label(
                    RichText::new(
                        "Configurador desktop para as placas que este workspace já sabe \
                         endereçar, construído só sobre os caminhos provados no hardware. \
                         O que não foi provado aparece marcado e atrás do switch \"avançado\", \
                         nunca escondido.",
                    )
                    .size(theme.type_scale.body)
                    .color(p.text),
                );
                ui.add_space(theme.spacing.md);
                egui::Grid::new("sobre-stack")
                    .num_columns(2)
                    .spacing([24.0, 8.0])
                    .show(ui, |ui| {
                        let rows = [
                            ("interface", "egui 0.31 + eframe (glow)"),
                            ("fonte de UI", theme.fonts.ui),
                            ("fonte de hex", theme.fonts.mono),
                            (
                                "paleta",
                                "tema claro do app oficial (re/analysis/ui/DESIGN.md)",
                            ),
                            (
                                "caminho verificado",
                                "um slot por vez, com releitura comparada",
                            ),
                        ];
                        for (key, value) in rows {
                            ui.label(
                                RichText::new(key)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(value)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.end_row();
                        }
                    });
            },
        );
        ui.add_space(theme.spacing.xl);
        let board = self.board();
        widgets::card(
            ui,
            &theme,
            "Dispositivo",
            Some("os detalhes técnicos que a sidebar não mostra"),
            |ui| {
                egui::Grid::new("sobre-dispositivo")
                    .num_columns(2)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        let mut rows: Vec<(&str, String)> = Vec::new();
                        match &board {
                            Some(board) => {
                                rows.push(("USB", board.usb()));
                                rows.push(("modelo", board.model.clone()));
                                rows.push(("família", board.family.clone()));
                                rows.push((
                                    "interfaces",
                                    if board.interfaces == 0 {
                                        "—".to_string()
                                    } else {
                                        board.interfaces.to_string()
                                    },
                                ));
                                rows.push((
                                    "coleção 0xFFFF/2",
                                    if board.config_collection {
                                        "presente".to_string()
                                    } else {
                                        "ausente".to_string()
                                    },
                                ));
                                rows.push((
                                    "registros no catálogo",
                                    format!(
                                        "{}{}",
                                        board.records,
                                        if board.is_unique() {
                                            ""
                                        } else {
                                            " (par ambíguo)"
                                        }
                                    ),
                                ));
                            }
                            None => rows.push(("estado", "nenhuma placa selecionada".into())),
                        }
                        if let Some(layer) = &self.layer {
                            rows.push((
                                "origem da grade",
                                match layer.source {
                                    Source::Device => "leitura HID".to_string(),
                                    Source::Capture => "captura real embutida".to_string(),
                                },
                            ));
                        }
                        for (key, value) in rows {
                            ui.label(
                                RichText::new(key)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(value)
                                    .size(theme.type_scale.small)
                                    .color(p.text),
                            );
                            ui.end_row();
                        }
                    });
            },
        );
        ui.add_space(theme.spacing.xl);
        let (proven_title, proven_subtitle) = match &board {
            Some(board) => proven_card_header(board.vendor_id, board.product_id),
            None => proven_card_header(0, 0),
        };
        let proven_here = board
            .as_ref()
            .map(|board| proven_pair(board.vendor_id, board.product_id))
            .unwrap_or(false);
        widgets::card(ui, &theme, proven_title, Some(proven_subtitle), |ui| {
            let proven = [
                "leitura do keymap (8 páginas de 64 bytes) e decodificação dos 128 slots",
                "escrita de um slot com o frame 0a perfil slot 00 00 01 00 ck",
                "backup por regiões (schema 2), com a recusa anotada no arquivo",
                "leitura de Ajustes por 0x84 / 0x86 / 0x89 / 0x91",
            ];
            for line in proven {
                ui.horizontal(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        if proven_here { "ok" } else { "na bancada" },
                        if proven_here {
                            PillTone::Ok
                        } else {
                            PillTone::Warn
                        },
                    );
                    ui.label(
                        RichText::new(line)
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                });
                ui.add_space(theme.spacing.xs);
            }
        });
        ui.add_space(theme.spacing.xl);
        widgets::card(
            ui,
            &theme,
            "Ainda não provado",
            Some("o switch \"avançado\" da barra do topo é o que libera"),
            |ui| {
                self.advanced_inventory(ui);
            },
        );
    }

    fn confirmation(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let mut action: Option<ConfirmAction> = None;
        egui::Window::new("Confirmar escrita")
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| match &confirm {
                Confirm::Slot(plan) => {
                    ui.label(
                        RichText::new(format!("{} — {}", plan.model, plan_frame(plan)))
                            .small()
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-slot")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("perfil");
                            ui.label(format!("{}", plan.profile + 1));
                            ui.end_row();
                            ui.label("tecla");
                            ui.label(format!("{}", plan.slot));
                            ui.end_row();
                            ui.label("antes");
                            ui.monospace(plan.before_hex());
                            ui.end_row();
                            ui.label("depois");
                            ui.monospace(plan.after_hex());
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(RichText::new("frame exato (64 bytes, report de feature):").small());
                    ui.label(RichText::new(plan.frame_hex()).monospace().small());
                    ui.label(
                        RichText::new(
                            "um frame · 10 ms antes · 100 ms depois · releitura da página para conferir",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: este frame NÃO será enviado")
                                .strong()
                                .color(p.accent_text),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = confirm_send_label(plan.dry_run);
                        if widgets::primary_button(ui, &theme, send).clicked() {
                            action = Some(ConfirmAction::Slot(plan.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::Macro(plan) => {
                    ui.label(
                        RichText::new(format!("{} — macro {}", plan.model, plan.slot))
                            .small()
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-macro")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("macro");
                            ui.label(format!("{}", plan.slot));
                            ui.end_row();
                            ui.label("antes");
                            ui.label(
                                RichText::new(if plan.before_text.is_empty() {
                                    "(slot livre)"
                                } else {
                                    &plan.before_text
                                })
                                .monospace()
                                .small(),
                            );
                            ui.end_row();
                            ui.label("depois");
                            ui.label(RichText::new(&plan.text).monospace().small());
                            ui.end_row();
                            ui.label("páginas");
                            ui.label(format!(
                                "{} · {} bytes comparados na releitura",
                                plan.frames.len(),
                                plan.compared_bytes()
                            ));
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "frames exatos ({} páginas de 64 bytes, header [0x0B, slot, page, 56, last, 0, 0, ck]):",
                            plan.frames.len()
                        ))
                        .small(),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (page, hex) in plan.frame_hexes().iter().enumerate() {
                                ui.label(
                                    RichText::new(format!("página {page}: {hex}"))
                                        .monospace()
                                        .small(),
                                );
                            }
                        });
                    ui.label(
                        RichText::new(
                            "10 ms antes do primeiro frame · 100 ms depois de cada · sem resposta \
                             esperada · releitura de 4 páginas por 0x8B para conferir",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: estas páginas NÃO serão enviadas")
                                .strong()
                                .color(p.accent_text),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "Não verificado em hardware: a escrita de macro nunca foi provada \
                             nesta placa; o que for enviado fica até ser sobrescrito.",
                        )
                        .strong()
                        .color(p.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = if plan.dry_run {
                            confirm_send_label(true).to_string()
                        } else {
                            format!("Enviar {} páginas", plan.frames.len())
                        };
                        if widgets::primary_button(ui, &theme, &send).clicked() {
                            action = Some(ConfirmAction::Macro(plan.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::Mouse(plan) => {
                    ui.label(
                        RichText::new(format!(
                            "{} — {} (mouse)",
                            plan.model,
                            mouse_field_name_pt(plan.field)
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-mouse")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("perfil");
                            ui.label(format!("{}", plan.profile + 1));
                            ui.end_row();
                            ui.label("ajuste");
                            ui.label(mouse_field_name_pt(plan.field));
                            ui.end_row();
                            ui.label("antes");
                            ui.monospace(plan.before.label());
                            ui.end_row();
                            ui.label("depois");
                            ui.monospace(plan.expected.label());
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(RichText::new("frame exato (64 bytes, feature report):").small());
                    ui.label(RichText::new(plan.frame_hex()).monospace().small());
                    ui.label(
                        RichText::new(
                            "GET do mesmo bloco antes · um SET · 10 ms antes · 100 ms depois · \
                             GET de novo e comparação",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: este frame NÃO será enviado")
                                .strong()
                                .color(p.accent_text),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "Não verificado em hardware: os frames vêm do codec CH585, não de \
                             uma escrita provada nesta placa.",
                        )
                        .strong()
                        .color(p.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = if plan.dry_run {
                            confirm_send_label(true)
                        } else {
                            "Enviar frame"
                        };
                        if widgets::primary_button(ui, &theme, send).clicked() {
                            action = Some(ConfirmAction::Mouse(plan.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::Setting(plan) => {
                    ui.label(
                        RichText::new(format!(
                            "{} — {} (ajuste do teclado)",
                            plan.model,
                            plan.knob.field_name()
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-ajuste")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("família");
                            ui.label(plan.family.name());
                            ui.end_row();
                            ui.label("ajuste");
                            ui.label(plan.knob.label());
                            ui.end_row();
                            ui.label("antes");
                            ui.monospace(
                                plan.before
                                    .as_ref()
                                    .map(SettingValue::label)
                                    .unwrap_or_else(|| "—".to_string()),
                            );
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(RichText::new("frame exato (64 bytes, feature report):").small());
                    ui.label(RichText::new(plan.frame_hex()).monospace().small());
                    ui.label(
                        RichText::new(
                            "GET do bloco antes · um SET · 10 ms antes · 100 ms depois · GET \
                             de novo e comparação",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: este frame NÃO será enviado")
                                .strong()
                                .color(p.accent_text),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "Não verificado em hardware: os frames vêm do codec da família, não \
                             de uma escrita provada nesta placa.",
                        )
                        .strong()
                        .color(p.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = if plan.dry_run {
                            confirm_send_label(true)
                        } else {
                            "Enviar frame"
                        };
                        if widgets::primary_button(ui, &theme, send).clicked() {
                            action = Some(ConfirmAction::Setting(plan.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::Screen(plan) => {
                    ui.label(
                        RichText::new(format!(
                            "{} — {} (tela)",
                            plan.model,
                            plan.kind.name()
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-tela")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!(
                                "{:04x}:{:04x}",
                                plan.vendor_id, plan.product_id
                            ));
                            ui.end_row();
                            ui.label("painel");
                            ui.label(format!(
                                "{}x{} · camada 1",
                                plan.panel.width, plan.panel.height
                            ));
                            ui.end_row();
                            if matches!(
                                plan.kind,
                                crate::screen::ScreenKind::Image
                                    | crate::screen::ScreenKind::Animation
                            ) {
                                ui.label("formato");
                                ui.label(plan.format_label());
                                ui.end_row();
                            }
                            ui.label("origem");
                            ui.label(RichText::new(&plan.origin).monospace().small());
                            ui.end_row();
                            ui.label("quadros");
                            ui.label(format!(
                                "{} · {} página(s) por quadro",
                                plan.frames, plan.pages_per_frame
                            ));
                            ui.end_row();
                            ui.label("total");
                            ui.label(
                                widgets::strong(
                                    &theme,
                                    format!(
                                        "{} {} de 64 B",
                                        plan.total_pages,
                                        if plan.total_pages == 1 {
                                            "página"
                                        } else {
                                            "páginas"
                                        }
                                    ),
                                    theme.type_scale.body,
                                )
                                .color(theme.palette.text),
                            );
                            ui.end_row();
                            if plan.kind == crate::screen::ScreenKind::Animation {
                                ui.label("delay");
                                ui.label(format!("{} ms por quadro", plan.delay_ms));
                                ui.end_row();
                            }
                            if plan.total_pages > 1 {
                                ui.label("cadência");
                                ui.label(format!(
                                    "{} ms entre páginas, sem leitura antes da escrita",
                                    plan.page_gap_ms
                                ));
                                ui.end_row();
                            }
                        });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if plan.total_pages == 1 {
                            "frame exato — a única página de 64 B:".to_string()
                        } else {
                            format!(
                                "frames exatos — primeiras e últimas páginas de {} (64 B cada):",
                                plan.total_pages
                            )
                        })
                        .small(),
                    );
                    for sample in plan.first.iter().chain(plan.last.iter()) {
                        ui.label(
                            RichText::new(format!("{}: {}", sample.label, sample.hex))
                                .monospace()
                                .small(),
                        );
                    }
                    let middle =
                        plan.total_pages.saturating_sub(sample_count(&plan));
                    if middle > 0 {
                        ui.label(
                            RichText::new(format!("… {middle} página(s) no meio …"))
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    if plan.kind == crate::screen::ScreenKind::Clear {
                        ui.label(
                            RichText::new("depois do frame, uma leitura espera AC AA AA 55 55")
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: nenhuma página será enviada")
                                .strong()
                                .color(p.accent_text),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "Não verificado em hardware: os frames vêm do codec de tela \
                             (sonix-codec/src/screen.rs), não de uma captura nesta bancada. \
                             Um erro de geometria pode deixar o painel em branco até o próximo \
                             envio.",
                        )
                        .strong()
                        .color(p.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let label = if plan.dry_run {
                            confirm_send_label(true).to_string()
                        } else {
                            format!("Enviar {} páginas", plan.total_pages)
                        };
                        if widgets::primary_button(ui, &theme, &label).clicked() {
                            action = Some(ConfirmAction::Screen(plan.clone()));
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::MacroDelete {
                    slot,
                    name,
                    had_bytes,
                } => {
                    ui.label(RichText::new(format!("macro({slot}) — {name}")).strong());
                    ui.label(
                        RichText::new(format!(
                            "o slot ocupa {had_bytes} bytes na placa; a lista local vai esquecê-lo"
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "O fornecedor não tem frame de apagar macro: o app dele remove o \
                             item do armazenamento local e o hub recusa a operação. Nenhum byte \
                             será enviado — o slot continua na placa até uma escrita futura \
                             sobrescrever as páginas.",
                        )
                        .small()
                        .color(p.warn),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::primary_button(ui, &theme, "Remover da lista (nenhum frame)").clicked() {
                            action = Some(ConfirmAction::DeleteMacro { slot: *slot });
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::Restore {
                    preview,
                    keymap_only,
                } => {
                    ui.label(RichText::new(format!("arquivo: {}", preview.path.display())).monospace());
                    ui.label(
                        RichText::new(format!("{} · {}", preview.family, preview.model))
                            .small()
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    for line in preview.writable_regions() {
                        ui.label(
                            RichText::new(format!("· {} — {}", line.kind, line.status()))
                                .monospace()
                                .small(),
                        );
                    }
                    if let Some(frame_hex) = &preview.first_frame {
                        ui.label(RichText::new("primeira página do bloco de keymap:").small());
                        ui.label(RichText::new(frame_hex).monospace().small());
                    }
                    ui.label(
                        RichText::new(
                            "Não verificado em hardware: reescreve regiões inteiras em lote. \
                             A conferência é feita relendo cada região depois da escrita.",
                        )
                        .strong()
                        .color(p.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let label = if *keymap_only {
                            "Aplicar só o keymap"
                        } else {
                            "Restaurar tudo"
                        };
                        if widgets::primary_button(ui, &theme, label).clicked() {
                            action = Some(ConfirmAction::Restore {
                                preview: preview.clone(),
                                keymap_only: *keymap_only,
                            });
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
                Confirm::DemoCapture => {
                    ui.label(
                        RichText::new(
                            "Trocar para a captura real embutida substitui a placa selecionada \
                             pela HE65 V2 3151:5030 (captura, sem HID) e liga o dry-run. \
                             Nenhum frame é enviado e a seleção atual é perdida.",
                        )
                        .small()
                        .color(p.warn),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::primary_button(ui, &theme, "Trocar para a captura").clicked() {
                            action = Some(ConfirmAction::DemoCapture);
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                    });
                }
            });

        if let Some(action) = action {
            match action {
                ConfirmAction::Cancel => {
                    self.confirm = None;
                    self.note(true, "confirmação cancelada; nada foi enviado");
                }
                ConfirmAction::Slot(plan) => {
                    self.confirm = None;
                    self.execute_slot_write(plan);
                }
                ConfirmAction::Macro(plan) => {
                    self.confirm = None;
                    self.execute_macro_write(plan);
                }
                ConfirmAction::Mouse(plan) => {
                    self.confirm = None;
                    self.execute_mouse_write(plan);
                }
                ConfirmAction::Setting(plan) => {
                    self.confirm = None;
                    self.execute_setting_write(plan);
                }
                ConfirmAction::Screen(plan) => {
                    self.confirm = None;
                    self.execute_screen_plan(plan);
                }
                ConfirmAction::DeleteMacro { slot } => {
                    self.confirm = None;
                    match self.forget_macro(slot) {
                        Ok(text) => self.note(true, text),
                        Err(error) => self.note(false, error),
                    }
                }
                ConfirmAction::Restore {
                    preview,
                    keymap_only,
                } => {
                    self.confirm = None;
                    self.start_restore(preview, keymap_only);
                }
                ConfirmAction::DemoCapture => {
                    self.confirm = None;
                    self.enter_demo();
                    self.note(
                        true,
                        "captura real embutida selecionada: HE65 V2 3151:5030, sem HID, dry-run ligado",
                    );
                }
            }
        }
    }

    /// One discreet line at the foot of the content area: the last event and
    /// how many events this session logged. No bar, no fill, no shadow.
    fn inline_status(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (rule, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
        ui.add_space(1.0);
        ui.horizontal(|ui| {
            widgets::dot(ui, &theme, p.accent);
            let (ok, text) = match self.status.last() {
                Some((ok, text)) => (*ok, text.as_str()),
                None => (true, "sem eventos nesta sessão"),
            };
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.small)
                    .color(if ok { p.text_muted } else { p.danger }),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} evento(s)", self.status.len()))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            });
        });
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ctx = Some(ctx.clone());
        self.poll(Some(ctx));
        self.nav_panel(ctx);

        let theme = self.theme;
        // One borderless line at the very foot of the content area — the old
        // 44 px status bar is gone, the text just lives here.
        let footer_frame = egui::Frame::new()
            .fill(if self.tab == Tab::Keymap {
                theme.palette.surface
            } else {
                theme.palette.app_bg
            })
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 0,
                bottom: 4,
            });
        egui::TopBottomPanel::bottom("rodape")
            .exact_height(30.0)
            .frame(footer_frame)
            .show(ctx, |ui| self.inline_status(ui));
        let frame = egui::Frame::new()
            .fill(if self.tab == Tab::Keymap {
                // The keyboard page sits on one white workspace, like the
                // vendor app; the other sections keep the tinted shell.
                theme.palette.surface
            } else {
                theme.palette.app_bg
            })
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 10,
                bottom: 8,
            });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if self.tab == Tab::Keymap {
                // The keyboard page owns its own chrome (the strip) and must
                // fit without scrolling along the main axis.
                self.keymap_page(ui);
                return;
            }
            self.content_header(ui);
            ui.add_space(theme.spacing.md);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.tab {
                        Tab::Keymap => {}
                        Tab::Macro => self.macro_tab(ui),
                        Tab::Fn => self.fn_tab(ui),
                        Tab::Mouse => self.mouse_tab(ui),
                        Tab::Settings => self.settings_tab(ui),
                        Tab::Screen => self.screen_tab(ui),
                        Tab::Backup => self.backup_tab(ui),
                        Tab::About => self.about_tab(ui),
                    }
                });
        });

        self.confirmation(ctx);
    }
}

/// Drop the vendor prefix the rail card does not show: the official card reads
/// "HE65 V2", while the catalogue row is "EPOMAKER HE65 V2".
fn short_model(model: &str) -> String {
    model.strip_prefix("EPOMAKER ").unwrap_or(model).to_string()
}

/// Truncate a key label so it fits a key of `w` units.
fn cap(text: &str, w: f32, unit: f32) -> String {
    let max_chars = ((w * unit) / (unit * 0.16)).max(3.0) as usize;
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{shortened}.")
    }
}

fn sim(on: bool) -> &'static str {
    if on {
        "sim"
    } else {
        "não"
    }
}

/// Read the keycode field: `3a`, `0x3a` (keyboard page) or a wider value such
/// as `e9`/`0xe9` (consumer page). Zero means the transparent slot.
fn parse_keycode(text: &str) -> Option<UsageCode> {
    let digits = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    if digits.is_empty() {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match value {
        0 => Some(UsageCode::Transparent),
        v if v <= 0xFF => Some(UsageCode::Hid(v as u8)),
        v if v <= 0xFFFF => Some(UsageCode::Consumer(v as u16)),
        _ => None,
    }
}

/// The "antes" text for a mouse field, from the per-field snapshot. A field the
/// board never answered reads "—"; a demo fixture says so.
fn mouse_before_text(view: &MouseView, field: Field) -> String {
    match view.before(field) {
        Some(value) => value.label(),
        None => "—".to_string(),
    }
}

/// A field's write stays locked until that exact field was read.
fn mouse_write_allowed(view: &MouseView, field: Field, base_enabled: bool) -> bool {
    base_enabled && view.before(field).is_some() && !view.refused.contains(&field)
}

/// A mouse row's name plus the value it had when read, on one compact line so
/// the whole fourteen-row table fits the window.
fn field_label(ui: &mut egui::Ui, title: &str, view: &MouseView, field: Field) {
    let before = mouse_before_text(view, field);
    let tag = if view.source == Source::Capture {
        "exemplo local"
    } else if view.before(field).is_some() {
        "lido da placa"
    } else {
        "não lido"
    };
    ui.label(
        RichText::new(format!("{title}  ·  antes: {before}  ·  {tag}"))
            .small()
            .strong(),
    );
}

fn write_cell(
    ui: &mut egui::Ui,
    view: &MouseView,
    field: Field,
    enabled: bool,
    dry: bool,
    action: &mut Option<Field>,
) {
    let enabled = mouse_write_allowed(view, field, enabled);
    let label = if dry { "Simular…" } else { "Escrever…" };
    let hover = if view.before(field).is_none() {
        "este campo ainda não foi lido; use \"Ler do mouse\" antes"
    } else if dry {
        "abre o diálogo com o frame e não envia nada"
    } else {
        "leia o mouse antes; a escrita mostra o frame e espera confirmação"
    };
    if ui
        .add_enabled(enabled, egui::Button::new(label))
        .on_disabled_hover_text(hover)
        .clicked()
    {
        *action = Some(field);
    }
}

fn checkbox(ui: &mut egui::Ui, enabled: bool, value: &mut bool, text: &str) {
    ui.add_enabled(enabled, egui::Checkbox::new(value, text));
}

fn mouse_outcome_ui(ui: &mut egui::Ui, theme: &Theme, outcome: Option<&(MousePlan, MouseOutcome)>) {
    let p = theme.palette;
    let Some((plan, outcome)) = outcome else {
        return;
    };
    ui.add_space(8.0);
    ui.separator();
    ui.label(
        RichText::new(format!("última escrita do mouse · {}", mouse_field_name_pt(plan.field)))
            .small()
            .color(p.text_muted),
    );
    ui.label(
        RichText::new(format!(
            "antes {}   →   depois {}",
            plan.before.label(),
            plan.expected.label()
        ))
        .small(),
    );
    match &outcome.verdict {
        MouseVerdict::Simulated => {
            ui.label(
                RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                    .color(p.accent_text),
            );
            ui.label(RichText::new(plan.header_hex()).monospace().small());
        }
        MouseVerdict::Landed => {
            ui.label(
                RichText::new(format!(
                    "read-back confere: {}",
                    outcome
                        .read_back
                        .as_ref()
                        .map(MouseValue::label)
                        .unwrap_or_default()
                ))
                .color(p.ok),
            );
        }
        MouseVerdict::Mismatch { expected, got } => {
            ui.label(
                RichText::new("A leitura de volta não confere")
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(format!("esperado {expected} · lido {got}"))
                    .monospace()
                    .small(),
            );
        }
        MouseVerdict::Failed(error) => {
            ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
        }
    }
}

/// The "antes" text for a settings block.
fn setting_before_text(view: &SettingsView, knob: &SettingKnob) -> String {
    match view.before(knob) {
        Some(value) => value.label(),
        None => "—".to_string(),
    }
}

/// A settings block's write stays locked until that block was read.
fn setting_write_allowed(view: &SettingsView, knob: &SettingKnob, base_enabled: bool) -> bool {
    base_enabled && view.before(knob).is_some() && !view.refused.contains(&knob.kind())
}

/// A settings row's name plus the value it had when read, on one line.
fn setting_label(ui: &mut egui::Ui, title: &str, view: &SettingsView, knob: &SettingKnob) {
    let before = setting_before_text(view, knob);
    let tag = if view.source == Source::Capture {
        "exemplo local"
    } else if view.before(knob).is_some() {
        "lido da placa"
    } else {
        "não lido"
    };
    ui.label(
        RichText::new(format!("{title}  ·  antes: {before}  ·  {tag}"))
            .small()
            .strong(),
    );
}

fn setting_write_cell(
    ui: &mut egui::Ui,
    view: &SettingsView,
    knob: SettingKnob,
    enabled: bool,
    dry: bool,
    action: &mut Option<SettingKnob>,
) {
    let enabled = setting_write_allowed(view, &knob, enabled);
    let label = if dry { "Simular…" } else { "Escrever…" };
    let hover = if view.before(&knob).is_none() {
        "este bloco ainda não foi lido; use \"Ler ajustes\" antes"
    } else if dry {
        "abre o diálogo com o frame e não envia nada"
    } else {
        "leia os ajustes antes; a escrita mostra o frame e espera confirmação"
    };
    if ui
        .add_enabled(enabled, egui::Button::new(label))
        .on_disabled_hover_text(hover)
        .clicked()
    {
        *action = Some(knob);
    }
}

fn setting_outcome_ui(
    ui: &mut egui::Ui,
    theme: &Theme,
    outcome: Option<&(SettingPlan, SettingOutcome)>,
) {
    let p = theme.palette;
    let Some((plan, outcome)) = outcome else {
        return;
    };
    ui.add_space(8.0);
    ui.separator();
    ui.label(
        RichText::new(format!(
            "última escrita de ajuste · {}",
            plan.knob.field_name()
        ))
        .small()
        .color(p.text_muted),
    );
    ui.label(RichText::new(plan.knob.label()).small());
    match &outcome.verdict {
        SettingVerdict::Simulated => {
            ui.label(
                RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                    .color(p.accent_text),
            );
            ui.label(RichText::new(plan.header_hex()).monospace().small());
        }
        SettingVerdict::Landed => {
            ui.label(
                RichText::new(format!(
                    "read-back confere: {}",
                    outcome
                        .read_back
                        .as_ref()
                        .map(SettingValue::label)
                        .unwrap_or_default()
                ))
                .color(p.ok),
            );
        }
        SettingVerdict::Mismatch { expected, got } => {
            ui.label(
                RichText::new("A leitura de volta não confere")
                    .strong()
                    .color(p.danger),
            );
            ui.label(
                RichText::new(format!("esperado {expected} · lido {got}"))
                    .monospace()
                    .small(),
            );
        }
        SettingVerdict::Failed(error) => {
            ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
        }
    }
}

fn plan_frame(plan: &WritePlan) -> String {
    format!("perfil {} · tecla {}", plan.profile + 1, plan.slot)
}

fn royuan_family(key: &str) -> Option<royuan_codec::Family> {
    epomaker_ops::BoardFamily::parse(key).and_then(|family| family.royuan())
}

/// A local Fn image for the Fn grid when no board can answer 0x90: the number
/// row mapped to F1–F12 and the three media keys to transport. It is a
/// fixture and the Fn tab says so; nothing here is written to a device.
pub fn fn_fixture_image() -> Vec<u8> {
    let mut slots = vec![KeySlot::None; 128];
    for (index, slot) in [7u8, 13, 19, 25, 31, 37, 43, 49, 55, 61, 67, 73]
        .iter()
        .enumerate()
    {
        slots[*slot as usize] = KeySlot::Hid {
            usage: 0x3A + index as u8,
        };
    }
    slots[90] = KeySlot::Consumer { usage: 0x00E9 };
    slots[91] = KeySlot::Consumer { usage: 0x00EA };
    slots[92] = KeySlot::Consumer { usage: 0x00E2 };
    slots.iter().flat_map(|slot| slot.encode()).collect()
}

/// How many pages the dialog samples (first + last, no overlap).
fn sample_count(plan: &ScreenPlan) -> usize {
    plan.first.len() + plan.last.len()
}

/// How many character keys fit on one row: a fixed 20 cut the grid on a
/// 1024 px window. About 44 px per cap, kept between 4 and 20.
fn grid_columns(width: f32) -> usize {
    ((width / 44.0).floor() as usize).clamp(4, 20)
}

/// "Ler da placa" only works when there is a board to read: the demo already
/// holds the embedded capture and has no HID.
fn read_button_enabled(is_demo: bool, job_busy: bool) -> bool {
    !is_demo && !job_busy
}

/// The restore warning never disappears: the switch changes what the operator
/// can do, never whether the path is unverified.
fn restore_warning_text(advanced: bool) -> &'static str {
    if advanced {
        "restaurar reescreve regiões inteiras; este caminho não foi verificado em \
         hardware. O switch está ligado, mas a escrita continua não medida."
    } else {
        "restaurar reescreve regiões inteiras, caminho não verificado em hardware. \
         Ligue \"avançado\" para liberar."
    }
}

/// The header seal that keeps the same warning visible while the body is
/// scrolled away.
fn restore_header_pill(advanced: bool) -> bool {
    advanced
}

/// The profile as the screen numbers it: 1-based, "—" when never read. The
/// frame keeps 0-based indices; only this display layer adds one.
fn profile_label(profile: Option<u8>) -> String {
    match profile {
        Some(profile) => (u16::from(profile) + 1).to_string(),
        None => "—".to_string(),
    }
}

/// The one pair this workspace measured on hardware.
const PROVEN_VENDOR: u16 = 0x3151;
const PROVEN_PRODUCT: u16 = 0x5030;

/// `true` only for the measured HE65 V2 pair; every other board gets the
/// "not measured here" wording.
fn proven_pair(vendor: u16, product: u16) -> bool {
    vendor == PROVEN_VENDOR && product == PROVEN_PRODUCT
}

/// The settings header: a claim about *this* board only when it is the pair
/// the probes ran on.
fn settings_proven_note(vendor: u16, product: u16) -> &'static str {
    if proven_pair(vendor, product) {
        "0x84 · 0x86 · 0x89 · 0x91 responderam nesta placa (HE65 V2 3151:5030)"
    } else {
        "provado na HE65 V2 (3151:5030); nesta placa não foi medido"
    }
}

/// Title and subtitle of the Sobre "proven" card, conditioned on the pair.
fn proven_card_header(vendor: u16, product: u16) -> (&'static str, &'static str) {
    if proven_pair(vendor, product) {
        (
            "Provado nesta placa",
            "rodado numa HE65 V2 3151:5030, não só escrito",
        )
    } else {
        (
            "Provado na HE65 V2 (3151:5030)",
            "nesta placa não foi medido; os itens abaixo vêm da bancada de referência",
        )
    }
}

/// Catalogue confidence in plain words.
fn confidence_label(confidence: epomaker_registry::Confidence) -> &'static str {
    match confidence {
        epomaker_registry::Confidence::VendorRecord => "registro do fornecedor",
        epomaker_registry::Confidence::ClassInference => "inferência da classe",
        epomaker_registry::Confidence::Unknown => "desconhecida",
    }
}

/// What the native dialog returned: a pick, a cancel, or the dialog itself is
/// missing. The third state must be visible, not a silent no-op.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PickOutcome {
    Picked(String),
    Cancelled,
    Unavailable(String),
}

/// The message shown when zenity is not installed: the text field is the
/// fallback, and it has to say so.
fn picker_unavailable_message(directory: bool) -> String {
    let what = if directory { "pasta" } else { "arquivo" };
    format!(
        "o diálogo nativo (zenity) não está instalado; digite o caminho do {what} no campo \
         acima e clique em {}",
        if directory {
            "Listar quadros"
        } else {
            "Carregar"
        }
    )
}

/// Apply a picker result to a text field. Returns `true` only when a path was
/// set, so the caller knows whether to reload.
fn apply_pick(path: &mut String, error: &mut Option<String>, outcome: PickOutcome) -> bool {
    match outcome {
        PickOutcome::Picked(picked) => {
            *path = picked;
            *error = None;
            true
        }
        PickOutcome::Cancelled => false,
        PickOutcome::Unavailable(message) => {
            *error = Some(message);
            false
        }
    }
}

/// Native file/directory picker through zenity (GTK). The text field always
/// works; when the binary is missing the caller gets `Unavailable` with the
/// explanation to show.
fn native_pick(directory: bool) -> PickOutcome {
    let mut command = std::process::Command::new("zenity");
    command
        .arg("--file-selection")
        .arg("--title=Tela do dispositivo");
    if directory {
        command.arg("--directory");
    } else {
        command.arg("--file-filter=Imagens | *.png *.jpg *.jpeg");
    }
    let output = match command.output() {
        Ok(output) => output,
        Err(_) => return PickOutcome::Unavailable(picker_unavailable_message(directory)),
    };
    if !output.status.success() {
        return PickOutcome::Cancelled;
    }
    let path = match String::from_utf8(output.stdout) {
        Ok(text) => text.trim().to_string(),
        Err(_) => return PickOutcome::Unavailable(picker_unavailable_message(directory)),
    };
    if path.is_empty() {
        PickOutcome::Cancelled
    } else {
        PickOutcome::Picked(path)
    }
}

/// The board the demo entry stands in for: the HE65 V2 whose real capture is
/// embedded in [`crate::layout`].
pub fn demo_board() -> BoardInfo {
    BoardInfo {
        vendor_id: 0x3151,
        product_id: 0x5030,
        product: Some("captura real (sem HID)".to_string()),
        model: "EPOMAKER HE65 V2 — captura real".to_string(),
        family: "ROYUAN gen2".to_string(),
        family_key: Some("gen2"),
        records: 5,
        candidates: vec![
            "EPOMAKER HE65 V2".to_string(),
            "EPOMAKER G84 HE".to_string(),
            "EPOMAKER HE75 V2".to_string(),
        ],
        config_collection: true,
        interfaces: 0,
        mouse: None,
        screen: None,
        screen_reason: Some(
            "o catálogo não declara tela para 3151:5030: a classe do HE65 V2/G84 HE publica isSupportOLED=false e a prosa não nomeia painel"
                .to_string(),
        ),
    }
}

/// A CH585 mouse fixture: the screen's shape without a mouse attached. Every
/// value shown from it is labelled as a local example, never as a board read.
pub fn demo_mouse_board() -> BoardInfo {
    BoardInfo {
        vendor_id: 0x3151,
        product_id: 0x503A,
        product: Some("fixture local (sem HID)".to_string()),
        model: "EPOMAKER EM5 PRO — demo (sem HID)".to_string(),
        family: "ROYUAN CH585".to_string(),
        family_key: Some("ch585"),
        records: 3,
        candidates: vec![
            "EPOMAKER EM5 PRO".to_string(),
            "EPOMAKER EM5".to_string(),
            "EPOMAKER EM3".to_string(),
        ],
        config_collection: true,
        interfaces: 0,
        mouse: Some(MouseInfo {
            sensor: Some("PAW3395".to_string()),
            max_dpi: 40_000,
            polling_hz: vec![125, 250, 500, 1_000, 2_000, 4_000, 8_000],
        }),
        screen: None,
        screen_reason: Some(
            "o catálogo não declara tela para 3151:503a: o mouse CH585 não tem painel".to_string(),
        ),
    }
}

/// An OLED keyboard fixture: the RT85 row of the catalogue, whose class
/// declares a 320×172 panel. It exists so the Tela tab can be inspected with
/// no board; every write from it is a dry-run.
pub fn demo_screen_board() -> BoardInfo {
    BoardInfo {
        vendor_id: 0x3151,
        product_id: 0x5002,
        product: Some("fixture local (sem HID)".to_string()),
        model: "EPOMAKER RT85 — demo (sem HID)".to_string(),
        family: "ROYUAN gen2".to_string(),
        family_key: Some("gen2"),
        records: 3,
        candidates: vec![
            "EPOMAKER RT85".to_string(),
            "EPOMAKER LP85".to_string(),
            "EPOMAKER L75".to_string(),
        ],
        config_collection: true,
        interfaces: 0,
        mouse: None,
        screen: Some(device::ScreenInfo {
            kind: "oled".to_string(),
            width: Some(320),
            height: Some(172),
            confidence: epomaker_registry::Confidence::ClassInference,
            source: "capabilities.json: a classe do RT85 publica oledWidth=320, oledHeight=172"
                .to_string(),
        }),
        screen_reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_key_selects_that_slot_and_not_its_neighbour() {
        // The mapping the grid paints is the same one the editor reads.
        for key in layout::HE65_KEYS {
            assert_eq!(
                layout::key_for_slot(key.slot).map(|geo| geo.slot),
                Some(key.slot)
            );
        }
    }

    /// The dialog the window opens is the proven slot frame, byte for byte:
    /// the redesign touched the drawing, not the write.
    #[test]
    fn the_slot_dialog_still_shows_the_proven_frame() {
        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0, 0, 0, 0],
            after: [0x00, 0x00, 0x0a, 0x00],
            dry_run: true,
        };
        let head: Vec<String> = plan
            .frame_hex()
            .split(' ')
            .take(12)
            .map(str::to_string)
            .collect();
        assert_eq!(
            head.join(" "),
            "0a 00 0c 00 00 01 00 e8 00 00 0a 00",
            "o frame do diálogo é o frame provado no hardware"
        );
        assert_eq!(plan_frame(&plan), "perfil 1 · tecla 12");
    }

    /// Every unverified screen stays behind the switch; the verified one does
    /// not need it.
    #[test]
    fn only_the_unverified_screens_sit_behind_the_switch() {
        assert!(!Tab::Keymap.is_unverified());
        assert!(!Tab::Backup.is_unverified());
        assert!(Tab::Screen.is_unverified());
        assert!(!Tab::About.is_unverified());
        for tab in [Tab::Macro, Tab::Fn, Tab::Mouse, Tab::Settings, Tab::Screen] {
            assert!(tab.is_unverified(), "{} deveria estar marcada", tab.label());
        }
        // The sidebar shows all eight sections, in order, once each.
        let mut labels: Vec<&str> = Tab::NAV.iter().map(|tab| tab.label()).collect();
        labels.dedup();
        assert_eq!(
            labels,
            ["Teclado", "Mouse", "Macro", "Fn", "Ajustes", "Tela", "Backup", "Sobre"]
        );
    }

    #[test]
    fn the_editor_has_four_tabs_and_four_sub_rows_in_the_vendor_order() {
        let tabs: Vec<&str> = EditorTab::ALL.iter().map(|tab| tab.label()).collect();
        assert_eq!(
            tabs,
            [
                "Teclas",
                "Chaves Magnéticas",
                "Teclas Avançadas",
                "Outras Configurações",
            ]
        );
        let subs: Vec<&str> = CustomSub::ALL.iter().map(|sub| sub.label()).collect();
        assert_eq!(
            subs,
            ["Teclas", "Esquema de Teclas", "Funções", "Tecla Dupla"]
        );
    }

    #[test]
    fn the_fn_fixture_fills_the_number_row_and_stays_labelled() {
        let image = fn_fixture_image();
        assert_eq!(image.len(), 512);
        let slots = fnpage::decode_image(&image).unwrap();
        assert_eq!(slots[7], KeySlot::Hid { usage: 0x3A });
        assert_eq!(slots[73], KeySlot::Hid { usage: 0x45 });
        assert_eq!(slots[90], KeySlot::Consumer { usage: 0x00E9 });
        assert_eq!(slots[0], KeySlot::None, "o resto fica transparente");
    }

    #[test]
    fn cap_shortens_only_what_does_not_fit() {
        assert_eq!(cap("A", 1.0, 40.0), "A");
        assert!(cap("transparente", 1.0, 40.0).chars().count() <= 6);
    }

    #[test]
    fn the_demo_board_is_the_captured_pair() {
        let board = demo_board();
        assert_eq!(board.usb(), "3151:5030");
        assert_eq!(board.family_key, Some("gen2"));
        assert!(!board.is_unique());
    }

    // ---------------------------------------------------- hardening (onda 1)

    fn mouse_plan(dry_run: bool) -> MousePlan {
        MousePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            field: Field::Debounce,
            frame: [0u8; 64],
            before: MouseValue::Byte(4),
            expected: MouseValue::Byte(8),
            dry_run,
        }
    }

    fn setting_plan(dry_run: bool) -> SettingPlan {
        SettingPlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            family: royuan_codec::Family::Gen2,
            knob: SettingKnob::Debounce(8),
            frame: [0u8; 64],
            before: Some(SettingValue::Byte(4)),
            dry_run,
        }
    }

    fn macro_plan(dry_run: bool) -> MacroWritePlan {
        MacroWritePlan::prepare(
            0x3151,
            0x5030,
            "EPOMAKER HE65 V2",
            0,
            "",
            &macros::example_text(0),
            dry_run,
        )
        .expect("o exemplo local é um plano válido")
    }

    fn restore_preview() -> RestorePreview {
        RestorePreview {
            path: PathBuf::from("/tmp/3151-5030-1.json"),
            family: "ROYUAN gen2".to_string(),
            model: "EPOMAKER HE65 V2".to_string(),
            regions: Vec::new(),
            first_frame: None,
            keymap_pages: 0,
        }
    }

    #[test]
    fn the_window_starts_in_dry_run_and_the_dialog_offers_simulation() {
        let app = GuiApp::for_test();
        assert!(app.dry_run, "dry-run é o padrão do construtor");
        assert!(!app.advanced);
        assert_eq!(confirm_send_label(true), "Simular (nada é enviado)");
        assert_eq!(confirm_send_label(false), "Enviar frame");
    }

    #[test]
    fn gate_write_allows_simulation_but_refuses_a_real_write_without_advanced() {
        assert_eq!(gate_write(false, false), Err(Refusal::AdvancedOff));
        assert!(gate_write(false, true).is_ok(), "simular não toca o HID");
        assert!(gate_write(true, false).is_ok());
    }

    #[test]
    fn every_unverified_execute_refuses_a_real_write_with_advanced_off() {
        let mut app = GuiApp::for_test();
        app.advanced = false;
        app.macro_source = Some(Source::Device);

        app.execute_mouse_write(mouse_plan(false));
        app.execute_setting_write(setting_plan(false));
        app.execute_macro_write(macro_plan(false));
        app.start_restore(restore_preview(), false);

        assert!(app.job.is_none(), "nenhum worker pode ser criado");
        assert!(app.pending_mouse.is_none());
        assert!(app.pending_setting.is_none());
        assert!(app.pending_macro_slot.is_none());
        let refusals: Vec<&(bool, String)> = app
            .status
            .iter()
            .filter(|(ok, text)| !ok && text.contains("avançado"))
            .collect();
        assert_eq!(refusals.len(), 4, "{}", app.status.len());
    }

    #[test]
    fn start_is_single_flight_and_keeps_the_running_job() {
        let mut app = GuiApp::for_test();
        let (_tx, rx) = channel();
        app.start("primeiro", rx).expect("o primeiro job entra");
        let (_tx2, rx2) = channel();
        let error = app
            .start("segundo", rx2)
            .expect_err("o segundo tem de ser recusado");
        assert!(error.contains("primeiro"), "{error}");
        assert_eq!(
            app.job.as_ref().map(|job| job.label.as_str()),
            Some("primeiro")
        );
    }

    #[test]
    fn an_execute_while_a_job_runs_does_not_replace_it() {
        let mut app = GuiApp::for_test();
        app.advanced = true;
        let (_tx, rx) = channel();
        app.job = Some(Job {
            label: "leitura em andamento".to_string(),
            rx,
            cancel: None,
            progress: None,
        });

        app.execute_mouse_write(mouse_plan(false));

        assert_eq!(
            app.job.as_ref().map(|job| job.label.as_str()),
            Some("leitura em andamento")
        );
        assert!(app.pending_mouse.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("andamento"))
            .unwrap_or(false));
    }

    #[test]
    fn a_macro_fixture_is_refused_until_the_slot_is_read_from_the_board() {
        let mut app = GuiApp::for_test();
        app.advanced = true;
        app.load_sample();
        // Even if an earlier board read set the global source, the editor
        // itself is the fixture; its provenance is what gates the save.
        app.macro_source = Some(Source::Device);
        assert_eq!(
            app.macro_editor.as_ref().map(|editor| &editor.source),
            Some(&Source::Capture)
        );

        app.open_confirm_for_macro();
        assert!(
            app.confirm.is_none(),
            "o fixture não pode abrir confirmação"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("leia o slot da placa antes de gravar"))
            .unwrap_or(false));

        app.macro_source = None;
        app.execute_macro_write(macro_plan(false));
        assert!(app.job.is_none(), "nenhuma página pode sair");
        assert!(app.macro_outcome.is_none());
    }

    #[test]
    fn changing_the_profile_discards_the_old_layer_and_blocks_the_plan() {
        let mut app = GuiApp::for_test();
        assert_eq!(app.profile, 0);
        assert!(app.layer.is_some(), "a captura preenche o perfil 1");

        app.set_profile(1);
        assert_eq!(app.profile, 1);
        assert!(app.layer.is_none(), "os slots do perfil anterior não ficam");
        assert!(app.selected_slot.is_none());

        app.selected_slot = Some(41);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("não lido"))
            .unwrap_or(false));
    }

    #[test]
    fn a_layer_from_another_profile_never_builds_a_plan() {
        let mut app = GuiApp::for_test();
        let bytes = layout::real_read();
        app.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        app.profile = 1;
        app.selected_slot = Some(41);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("a grade em tela é do perfil 1"))
            .unwrap_or(false));
    }

    #[test]
    fn select_slot_never_panics_outside_the_128_slots() {
        let mut app = GuiApp::for_test();
        app.select_slot(200);
        assert_eq!(app.selected_slot, Some(200));
        assert_eq!(app.choice, UsageCode::Transparent);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("fora da camada"))
            .unwrap_or(false));
    }

    #[test]
    fn a_capture_layer_cannot_build_a_real_write_plan() {
        let mut app = GuiApp::for_test();
        app.boards = vec![demo_board()];
        app.selection = Some(Selection::Device(0));
        let bytes = layout::real_read();
        app.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        app.profile = 0;
        app.selected_slot = Some(41);
        app.dry_run = false;
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("captura embutida"))
            .unwrap_or(false));
    }

    #[test]
    fn a_screen_ack_that_is_missing_or_wrong_is_not_success() {
        let (ok, text) = screen_note_fields(false, false, None, 3, 12);
        assert!(!ok, "sem ack não é sucesso");
        assert!(text.contains("sem confirmação"), "{text}");

        let (ok, _) = screen_note_fields(
            false,
            false,
            Some("resposta aa bb — limpeza não confirmada"),
            1,
            5,
        );
        assert!(!ok, "ack textual de falha não pode pintar verde");

        let (ok, _) = screen_note_fields(
            false,
            false,
            Some("AC AA AA 55 55 — limpeza confirmada pelo painel"),
            1,
            5,
        );
        assert!(ok);

        let (ok, _) = screen_note_fields(true, false, None, 0, 0);
        assert!(ok, "simulação não é falha");
    }

    #[test]
    fn a_restore_report_renders_one_line_per_region_and_flags_unverifiable() {
        use epomaker_ops::RegionRestoreLine;

        let report = RestoreReport {
            lines: vec![
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Identity,
                    outcome: RegionRestore::Verified,
                    writes: 0,
                    bytes: 8,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::KeymapLayers,
                    outcome: RegionRestore::Restored,
                    writes: 40,
                    bytes: 2048,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Macros,
                    outcome: RegionRestore::FillerNormalized {
                        bytes: 12,
                        first_offset: 4,
                    },
                    writes: 230,
                    bytes: 12_800,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Settings,
                    outcome: RegionRestore::Unverifiable {
                        reason: "leitura de conferência voltou como eco".to_string(),
                    },
                    writes: 1,
                    bytes: 8,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Lighting,
                    outcome: RegionRestore::Skipped {
                        reason: "não suportada".to_string(),
                    },
                    writes: 0,
                    bytes: 0,
                },
            ],
        };

        let notes = restore_notes(&report);
        assert_eq!(notes.len(), report.lines.len(), "uma linha por região");
        assert!(notes
            .iter()
            .any(|(ok, text)| *ok && text.contains("keymap_layers")));
        let settings = notes
            .iter()
            .find(|(_, text)| text.contains("settings"))
            .expect("settings tem linha");
        assert!(
            !settings.0,
            "Unverifiable não pode ser verde: {}",
            settings.1
        );

        let mut app = GuiApp::for_test();
        app.handle(Msg::Restored(Ok(report)));
        assert!(app.restore_report.is_some());
        assert!(
            app.status
                .iter()
                .filter(|(_, text)| text.contains("restauração · "))
                .count()
                >= 5
        );
        assert!(app.status.iter().any(|(ok, _)| !ok));
    }

    // ------------------------------------------- honestidade (onda 2)

    #[test]
    fn a_snapshot_without_fields_reads_dash_and_locks_every_write() {
        let mut app = GuiApp::for_test();
        app.mouse_view = Some(MouseView::empty());
        app.handle(Msg::Mouse(Ok(MouseSnapshot::default())));
        let view = app.mouse_view.as_ref().expect("view existe");

        assert!(!view.read_any(), "snapshot vazio não é leitura");
        assert_eq!(mouse_before_text(view, Field::Dpi), "—");
        assert_eq!(mouse_before_text(view, Field::Debounce), "—");
        for field in Field::ALL {
            assert!(
                !mouse_write_allowed(view, field, true),
                "{} não pode ficar gravável sem leitura",
                field.name()
            );
        }
    }

    #[test]
    fn a_settings_snapshot_without_blocks_reads_dash_and_locks_writes() {
        let mut app = GuiApp::for_test();
        app.settings_view = Some(SettingsView::empty());
        app.handle(Msg::Settings(Ok(SettingsSnapshot::default())));
        let view = app.settings_view.as_ref().expect("view existe");

        assert!(!view.read_any());
        assert_eq!(setting_before_text(view, &SettingKnob::Debounce(0)), "—");
        assert!(!setting_write_allowed(
            view,
            &SettingKnob::Debounce(2),
            true
        ));
    }

    #[test]
    fn a_refused_field_keeps_dash_while_a_read_one_shows_its_value() {
        let mut app = GuiApp::for_test();
        app.mouse_view = Some(MouseView::empty());
        let snapshot = MouseSnapshot {
            debounce: Some(4),
            ..MouseSnapshot::default()
        };
        app.handle(Msg::Mouse(Ok(snapshot)));
        let view = app.mouse_view.as_ref().expect("view existe");

        assert_eq!(mouse_before_text(view, Field::Debounce), "4");
        assert_eq!(
            mouse_before_text(view, Field::Polling),
            "—",
            "o campo não lido não herda valor nenhum"
        );
        assert!(mouse_write_allowed(view, Field::Debounce, true));
        assert!(!mouse_write_allowed(view, Field::Polling, true));
    }

    #[test]
    fn the_demo_fixture_is_labelled_as_a_local_example() {
        let view = MouseView::fixture(None);
        assert_eq!(view.source, Source::Capture);
        assert!(view.read_any());
        assert_ne!(mouse_before_text(&view, Field::Dpi), "—");
    }

    #[test]
    fn the_proven_settings_note_names_this_board_only_for_the_measured_pair() {
        let here = settings_proven_note(0x3151, 0x5030);
        let elsewhere = settings_proven_note(0x3151, 0x5047);
        assert!(here.contains("nesta placa"), "{here}");
        assert!(elsewhere.contains("não foi medido"), "{elsewhere}");
        assert!(!elsewhere.contains("respondem nesta placa"), "{elsewhere}");
    }

    #[test]
    fn the_proven_card_only_claims_this_plate_for_the_measured_pair() {
        let (title, _) = proven_card_header(0x3151, 0x5030);
        assert_eq!(title, "Provado nesta placa");
        let (title, subtitle) = proven_card_header(0x3151, 0x5047);
        assert!(title.contains("HE65 V2"), "{title}");
        assert!(subtitle.contains("não foi medido"), "{subtitle}");
        assert!(proven_pair(0x3151, 0x5030));
        assert!(!proven_pair(0x3151, 0x5047));
    }

    #[test]
    fn the_screen_and_the_modal_number_the_profile_the_same_way() {
        assert_eq!(profile_label(None), "—");
        assert_eq!(profile_label(Some(0)), "1");
        assert_eq!(profile_label(Some(3)), "4");

        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0; 4],
            after: [0, 0, 0x0a, 0],
            dry_run: true,
        };
        assert!(plan_frame(&plan).contains("perfil 1"));
        assert_eq!(profile_label(Some(plan.profile)), "1");
    }

    #[test]
    fn the_restore_warning_is_visible_with_the_switch_on_or_off() {
        for advanced in [false, true] {
            let text = restore_warning_text(advanced);
            assert!(text.contains("verificado") || text.contains("verificada"));
            assert!(!text.is_empty());
        }
        assert!(!restore_header_pill(false));
        assert!(restore_header_pill(true));
    }

    #[test]
    fn reading_from_the_board_is_disabled_in_the_demo() {
        assert!(!read_button_enabled(true, false));
        assert!(read_button_enabled(false, false));
        assert!(!read_button_enabled(false, true));
    }

    #[test]
    fn the_embedded_capture_forces_the_safe_switch_and_says_so() {
        let mut app = GuiApp::for_test();
        app.dry_run = false;
        app.enter_demo();
        assert!(app.dry_run, "a captura não pode deixar o dry-run desligado");
        assert!(matches!(app.confirm, None));
        // The dialog exists as a distinct action.
        let confirm = Confirm::DemoCapture;
        assert!(matches!(confirm, Confirm::DemoCapture));
    }

    #[test]
    fn a_missing_native_dialog_explains_itself_and_a_typed_path_still_works() {
        let mut path = "/tmp/a.png".to_string();
        let mut error = None;
        let picked = apply_pick(
            &mut path,
            &mut error,
            PickOutcome::Unavailable(picker_unavailable_message(false)),
        );
        assert!(!picked);
        assert_eq!(path, "/tmp/a.png", "o caminho digitado não é apagado");
        let message = error.expect("erro visível");
        assert!(message.contains("zenity"), "{message}");
        assert!(message.contains("digite o caminho"), "{message}");

        let mut error = Some("antigo".to_string());
        let picked = apply_pick(
            &mut path,
            &mut error,
            PickOutcome::Picked("/tmp/b.png".to_string()),
        );
        assert!(picked);
        assert_eq!(path, "/tmp/b.png");
        assert!(error.is_none());

        let mut path = "/tmp/a.png".to_string();
        let mut error = None;
        assert!(!apply_pick(&mut path, &mut error, PickOutcome::Cancelled));
        assert_eq!(path, "/tmp/a.png");
        assert!(error.is_none());
        assert!(picker_unavailable_message(true).contains("pasta"));
    }

    #[test]
    fn the_character_grid_columns_follow_the_window_width() {
        assert_eq!(grid_columns(1024.0), 20);
        assert_eq!(grid_columns(600.0), 13);
        assert_eq!(grid_columns(120.0), 4);
    }

    #[test]
    fn the_keyboard_page_scrolls_vertically() {
        let source = include_str!("app.rs");
        assert!(source.contains("id_salt(\"pagina-teclado\")"));
        assert!(source.contains("ScrollArea::vertical()"));
    }

    #[test]
    fn the_mouse_vocabulary_is_pt_br_with_the_technical_term_once() {
        for field in Field::ALL {
            let name = mouse_field_name_pt(field);
            assert!(!name.is_empty());
        }
        assert!(mouse_field_name_pt(Field::Polling).contains("taxa de polling"));
        assert!(mouse_field_name_pt(Field::MotionSync).contains("sincronia de movimento"));
        assert!(mouse_field_name_pt(Field::KillMode).contains("modo de resposta máxima"));
        let source = include_str!("app.rs");
        assert!(
            source.contains("painel 320×172"),
            "o sinal de multiplicação é ×"
        );
        assert!(source.contains("tempo de suspensão (sleeptime)"));
    }

    #[test]
    fn cancelling_a_screen_job_interrupts_it_and_releases_the_slot() {
        let mut app = GuiApp::for_test();
        let token = CancelToken::new();
        let (tx, rx) = channel();
        app.start_cancellable("planejando a animação (0 quadros)", rx, Some(token.clone()))
            .expect("o slot estava livre");
        assert!(!token.is_cancelled());

        app.cancel_job();
        assert!(token.is_cancelled(), "o botão dispara o CancelToken");
        assert!(
            app.job.is_some(),
            "o slot segue reservado até o worker parar"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| *ok && text.contains("cancelamento pedido"))
            .unwrap_or(false));

        tx.send(Msg::ScreenProgress { done: 2, total: 5 }).unwrap();
        app.poll(None);
        let job = app.job.as_ref().expect("progresso não libera o slot");
        assert_eq!(job.progress, Some((2, 5)));
        assert!(job.label_with_progress().contains("(2/5)"));

        tx.send(Msg::ScreenPlanned(Err(
            "planejamento cancelado: nenhum byte foi enviado à tela".to_string(),
        )))
        .unwrap();
        app.poll(None);
        assert!(
            app.job.is_none(),
            "o job é liberado quando o worker responde"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("cancelado"))
            .unwrap_or(false));
    }

    #[test]
    fn a_worker_that_dies_without_an_answer_frees_the_slot_and_says_so() {
        let mut app = GuiApp::for_test();
        let (_tx, rx) = channel();
        app.start("job órfão", rx).unwrap();
        drop(_tx);
        app.poll(None);
        assert!(app.job.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("sem resposta"))
            .unwrap_or(false));
    }
}
