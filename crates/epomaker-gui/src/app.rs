//! The window: device panel, keymap grid, editor, confirmation dialog.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use eframe::egui;
use egui::*;
use epomaker_ops::{RegionRestore, RestoreReport};
use royuan_codec::keymap::KeySlot;
use royuan_codec::read::SleepTime;
use royuan_codec::Os;
use rust_i18n::t;

use crate::backup_page::restore_header_pill;
use crate::calibration_page::{CalibrationKind, CalibrationOutcome, CalibrationPlan};
#[allow(unused_imports)]
use crate::confirm::{self, confirm_send_label, ConfirmView, Confirmed};
#[allow(unused_imports)]
use crate::device::{self, BoardInfo, MouseInfo};
use crate::fn_page::FnLayerView;
use crate::frame::{Outcome, WritePlan};
#[allow(unused_imports)]
use crate::gates::{self, gate_idle, gate_layer, gate_write, Refusal};
use crate::keyboard::{CustomSub, EditorTab, LayerView};
use crate::layout;
use crate::macros::{MacroOutcome, MacroWritePlan};
use crate::magnetic_page::{MagneticOutcome, MagneticPlan};
use crate::mouse::{self, Field, MouseOutcome, MousePlan, MouseSnapshot};
use crate::mouse_page::{mouse_field_name_pt, MouseView};
use crate::recoil_page::{RecoilOutcome, RecoilPlan};
use crate::remap_page::{RemapOutcome, RemapPlan};
use crate::screen::{CancelToken, LoadedImage, ScreenOutcome, ScreenPlan, SimpleCommand};
use crate::screen_page::sample_count;
use crate::session::{self, BackupSummary, FnReadResult, MacroReadReport, RestorePreview};
use crate::settings::{SettingKnob, SettingOutcome, SettingPlan, SettingValue, SettingsSnapshot};
use crate::sysmenu::{self, CloseAction, MenuSignals, SystemMenu};
use crate::theme::Theme;
use crate::usage::UsageCode;
#[allow(unused_imports)]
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
pub(crate) enum CloseOutcome {
    /// Nothing pending: the window may close.
    CloseNow,
    /// A draft would be lost: the exit dialog must answer first.
    ConfirmDiscard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Keymap,
    Mouse,
    Recoil,
    Remap,
    KeyTest,
    MouseTest,
    Macro,
    Fn,
    Light,
    Calibration,
    Settings,
    Screen,
    Backup,
    LocalSettings,
    About,
}

impl Tab {
    /// Sidebar order: keyboards first, then the verified and unverified tool
    /// screens, then the reference pages.
    const NAV: [Tab; 15] = [
        Tab::Keymap,
        Tab::Mouse,
        Tab::Recoil,
        Tab::Remap,
        Tab::KeyTest,
        Tab::MouseTest,
        Tab::Macro,
        Tab::Fn,
        Tab::Light,
        Tab::Calibration,
        Tab::Settings,
        Tab::Screen,
        Tab::Backup,
        Tab::LocalSettings,
        Tab::About,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Keymap => "Teclado",
            Tab::Mouse => "Mouse",
            Tab::Recoil => "Recuo",
            Tab::Remap => "Remapeamento",
            Tab::KeyTest => "Teste de teclado",
            Tab::MouseTest => "Teste de mouse",
            Tab::Macro => "Macro",
            Tab::Fn => "Fn",
            Tab::Light => "Iluminação",
            Tab::Calibration => "Calibração",
            Tab::Settings => "Ajustes",
            Tab::Screen => "Tela",
            Tab::Backup => "Backup",
            Tab::LocalSettings => "Configurações locais",
            Tab::About => "Sobre",
        }
    }

    /// The localized nav label for the current `rust-i18n` locale. The
    /// static [`Tab::label`] stays for callers outside this slice (and the
    /// legacy tests that pin the pt-BR names); the chrome migrated in
    /// slice 1 draws this one.
    pub(crate) fn label_localized(self) -> String {
        match self {
            Tab::Keymap => t!("nav.keyboard").into_owned(),
            Tab::Mouse => t!("nav.mouse").into_owned(),
            Tab::Recoil => t!("nav.recoil").into_owned(),
            Tab::Remap => t!("nav.remap").into_owned(),
            Tab::KeyTest => t!("nav.key_test").into_owned(),
            Tab::MouseTest => t!("nav.mouse_test").into_owned(),
            Tab::Macro => t!("nav.macro").into_owned(),
            Tab::Fn => t!("nav.fn").into_owned(),
            Tab::Light => t!("nav.light").into_owned(),
            Tab::Calibration => t!("nav.calibration").into_owned(),
            Tab::Settings => t!("nav.settings").into_owned(),
            Tab::Screen => t!("nav.screen").into_owned(),
            Tab::Backup => t!("nav.backup").into_owned(),
            Tab::LocalSettings => t!("nav.local_settings").into_owned(),
            Tab::About => t!("nav.about").into_owned(),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Keymap | Tab::KeyTest => Icon::Keyboard,
            Tab::Mouse | Tab::MouseTest | Tab::Remap => Icon::Mouse,
            Tab::Recoil => Icon::Macro,
            Tab::Macro => Icon::Macro,
            Tab::Fn => Icon::Fn,
            // The closest existing mark: a power symbol, the light on/off.
            Tab::Light => Icon::Plug,
            // Course/axis control: the Fn mark is the nearest curve glyph.
            Tab::Calibration => Icon::Fn,
            Tab::Settings => Icon::Settings,
            Tab::Screen => Icon::Screen,
            Tab::Backup | Tab::LocalSettings => Icon::Backup,
            Tab::About => Icon::About,
        }
    }

    /// The eyebrow shown above the page title, in the current locale.
    pub(crate) fn eyebrow_localized(self) -> String {
        match self {
            Tab::Keymap => t!("nav.eyebrow.keyboard").into_owned(),
            Tab::Mouse => t!("nav.eyebrow.mouse").into_owned(),
            Tab::Recoil => t!("nav.eyebrow.recoil").into_owned(),
            Tab::Remap => t!("nav.eyebrow.remap").into_owned(),
            Tab::KeyTest => t!("nav.eyebrow.key_test").into_owned(),
            Tab::MouseTest => t!("nav.eyebrow.mouse_test").into_owned(),
            Tab::Macro => t!("nav.eyebrow.macro").into_owned(),
            Tab::Fn => t!("nav.eyebrow.fn").into_owned(),
            Tab::Light => t!("nav.eyebrow.light").into_owned(),
            Tab::Calibration => t!("nav.eyebrow.calibration").into_owned(),
            Tab::Settings => t!("nav.eyebrow.settings").into_owned(),
            Tab::Screen => t!("nav.eyebrow.screen").into_owned(),
            Tab::Backup => t!("nav.eyebrow.backup").into_owned(),
            Tab::LocalSettings => t!("nav.eyebrow.local_settings").into_owned(),
            Tab::About => t!("nav.eyebrow.about").into_owned(),
        }
    }

    /// Pages that write frames the hardware never confirmed.
    fn is_unverified(self) -> bool {
        matches!(
            self,
            Tab::Macro
                | Tab::Fn
                | Tab::Light
                | Tab::Mouse
                | Tab::Recoil
                | Tab::Remap
                | Tab::Calibration
                | Tab::Settings
                | Tab::Screen
                | Tab::LocalSettings
        )
    }
}

/// What the confirmation dialog asks for. It carries the plan itself, so the
/// dispatch cannot mistake one action for another and there is no string that
/// can silently fall through.
#[derive(Clone, Debug)]
pub(crate) enum ConfirmAction {
    Cancel,
    Slot(WritePlan),
    Macro(MacroWritePlan),
    Mouse(MousePlan),
    /// Um grupo SnapKey/MDS: dois slots do keymap ou quatro frames `0x65`.
    SnapKey(crate::snapkey_page::SnapKeyPlan),
    /// Um plano do eixo magnético do mouse CH585 (`0x42`..`0x48`).
    MouseMagnetic(crate::mouse_magnetic::MouseMagneticPlan),
    /// Calibração de topo/fundo (`0x40`/`0x41`) ou travel da tecla (`0x46`).
    MouseCalibration(crate::mouse_magnetic::MouseCalibrationPlan),
    Setting(SettingPlan),
    /// A profile preset: several settings written in order, one frame each.
    SettingBatch(Vec<SettingPlan>),
    /// One CH585 sleep timer (0x06 2.4G / 0x07 BT).
    MouseSleep(crate::mouse_sleep::MouseSleepPlan),
    Screen(ScreenPlan),
    Magnetic(MagneticPlan),
    Light(crate::light_page::LightPlan),
    /// A camada de cor por tecla (`SAVE_CUSTOM_LAYER 0x0C`, sete páginas).
    PerKey(crate::perkey_layer::LayerPlan),
    /// A side-light frame (`SET_SLEDPARAM 0x08`).
    Sled(crate::light_page::SledPlan),
    /// The yc500 power-save byte (`SET_KBOPTION 0x06`).
    PowerSave(crate::light_page::PowerSavePlan),
    /// The magnetic calibration sweep (`0x1C`/`0x1E`).
    Calibration(CalibrationPlan),
    /// Um controle do bloco magnético (`0x1B` stream / `0x1D` modo).
    Magnet(crate::calibration_page::MagnetPlan),
    /// One mouse button (`SET_BUTTON`), through the shared write engine.
    Remap(RemapPlan),
    /// A recoil table and, when bound, the button that fires it.
    Recoil(RecoilPlan),
    /// One connection slot (`0x0E`) — link or pairing, a normal slot write.
    Wireless(crate::wireless_page::WirelessPlan),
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
pub(crate) enum ScreenUiAction {
    PickImage,
    LoadImage,
    PickAnimation,
    PickAnimationFile,
    LoadAnimation,
    ConfirmImage,
    ConfirmAnimation,
    ConfirmSimple(SimpleCommand),
}

pub(crate) enum Msg {
    #[allow(dead_code)]
    Boards(Result<Vec<BoardInfo>, String>),
    Layer(Result<(u8, Vec<u8>), String>),
    Written(Result<(Outcome, WritePlan), String>),
    /// Um grupo SnapKey/MDS gravado (caminho keymap ou magnético).
    SnapKeySent(
        Result<
            (
                crate::snapkey_page::SnapKeyOutcome,
                crate::snapkey_page::SnapKeyPlan,
            ),
            String,
        >,
    ),
    Macros(Result<MacroReadReport, String>),
    MacroWritten(Result<(MacroOutcome, MacroWritePlan), String>),
    Fn(Result<FnReadResult, String>),
    Mouse(Result<MouseSnapshot, String>),
    MouseWritten(Result<(MouseOutcome, MousePlan), String>),
    /// Bloco magnético do mouse lido de `0x9F`.
    MouseMagnetic(Result<crate::mouse_magnetic::MouseMagneticReading, String>),
    MouseMagneticWritten(
        Result<
            (
                crate::mouse_magnetic::MouseMagneticOutcome,
                crate::mouse_magnetic::MouseMagneticPlan,
            ),
            String,
        >,
    ),
    /// Calibração do sensor do eixo magnético enviada (sem releitura).
    MouseCalibrationSent(
        Result<
            (
                crate::mouse_magnetic::MagCalAction,
                crate::mouse_magnetic::MouseCalibrationOutcome,
            ),
            String,
        >,
    ),
    Settings(Result<SettingsSnapshot, String>),
    SettingWritten(Result<(SettingOutcome, SettingPlan), String>),
    /// Um lote de ajustes (preset de perfil), um frame por campo.
    SettingBatchWritten(Result<Vec<(SettingPlan, SettingOutcome)>, String>),
    /// Os dois temporizadores de sleep do mouse CH585.
    MouseSleep(Result<crate::mouse_sleep::MouseSleepValues, String>),
    MouseSleepWritten(
        Result<
            (
                crate::mouse_sleep::SleepOutcome,
                crate::mouse_sleep::MouseSleepPlan,
            ),
            String,
        >,
    ),
    /// `LOAD_CUSTOM_LAYER 0x8C` da camada por tecla.
    LayerRead(Result<crate::light_page::LayerReading, String>),
    LayerSent(
        Result<
            (
                crate::light_page::LayerOutcome,
                crate::perkey_layer::LayerPlan,
            ),
            String,
        >,
    ),
    /// `SET_LEDPARAM 0x07` then `GET_LEDPARAM 0x87` of the global effect.
    LightSent(
        Result<
            (
                crate::light_page::LightOutcome,
                crate::light_page::LightPlan,
            ),
            String,
        >,
    ),
    /// `GET_SLEDPARAM 0x88` of the side light.
    SledRead(Result<crate::light_page::SledReading, String>),
    SledSent(Result<(crate::light_page::SledOutcome, crate::light_page::SledPlan), String>),
    /// `GET_KBOPTION 0x86` (yc500) or `GET_LEDONOFF 0x85` (gen2).
    PowerSaveRead(Result<crate::light_page::PowerSaveReading, String>),
    PowerSaveSent(
        Result<
            (
                crate::light_page::PowerSaveOutcome,
                crate::light_page::PowerSavePlan,
            ),
            String,
        >,
    ),
    MagneticRead(Result<crate::magnetic_page::MagneticReading, String>),
    MagneticWritten(Result<(MagneticOutcome, MagneticPlan), String>),
    CalibrationRead(Result<crate::magnetic_page::MagneticReading, String>),
    CalibrationSent(Result<(CalibrationOutcome, CalibrationPlan), String>),
    /// `GET_KBOPTION 0x89` lido pelo cartão de sensibilidade.
    CalibrationSettings(Result<SettingsSnapshot, String>),
    /// Um controle magnético (`0x1B`/`0x1D`) enviado.
    MagnetSent(
        Result<
            (
                crate::calibration_page::MagnetOutcome,
                crate::calibration_page::MagnetPlan,
            ),
            String,
        >,
    ),
    RemapRead(Result<[ch585_codec::buttons::ButtonFunction; crate::remap_page::BUTTONS], String>),
    RemapWritten(Result<(RemapOutcome, RemapPlan), String>),
    /// Um slot do keymap lido para o painel de conexão (`0x8A`/`0x89`):
    /// `(perfil, tecla, bytes)`.
    WirelessSlot(Result<(u8, u8, [u8; 4]), String>),
    /// O byte de conexão do `0x8F`, cru.
    WirelessStatus(Result<u8, String>),
    /// Um slot write da função `0x0E` e a releitura.
    WirelessSent(Result<(Outcome, crate::wireless_page::WirelessPlan), String>),
    /// A `0x89` read of one gun's recoil table.
    RecoilRead(Result<(u8, Vec<ch585_codec::recoil::Bullet>), String>),
    RecoilWritten(Result<(RecoilOutcome, RecoilPlan), String>),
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

pub(crate) struct Job {
    pub(crate) label: String,
    pub(crate) rx: Receiver<Msg>,
    /// Set when the job can be stopped from the UI.
    pub(crate) cancel: Option<CancelToken>,
    /// Last `(done, total)` the worker reported.
    pub(crate) progress: Option<(usize, usize)>,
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

/// One line per restored region, typed by the outcome. Unverifiable and skipped
/// regions are not success: they render in the danger colour.
///
/// A barra de status recebe agora um aviso único por restauração; esta função
/// continua sendo o renderizador por região que os testes fixam.
#[allow(dead_code)]
pub(crate) fn restore_notes(report: &RestoreReport) -> Vec<(bool, String)> {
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
                t!(
                    "app.restore_note",
                    kind = line.kind.name(),
                    outcome = line.outcome.label()
                )
                .into_owned(),
            )
        })
        .collect()
}

/// Verdict for one screen send. A missing or wrong acknowledgement is not a
/// success; only a simulated plan or a positive ack turns the note green.
pub(crate) fn screen_note_fields(
    simulated: bool,
    canceled: bool,
    ack: Option<&str>,
    sent: usize,
    elapsed_ms: u128,
) -> (bool, String) {
    use crate::notice::{Domain, Notice};
    if simulated {
        return Notice::simulated(
            Domain::Screen,
            sent,
            t!("app.screen_simulated", sent = sent, elapsed_ms = elapsed_ms).into_owned(),
        )
        .line();
    }
    if canceled {
        return Notice::canceled(Domain::Screen, sent).line();
    }
    match ack {
        // The success signal is the ack bytes themselves
        // (`AC AA AA 55 55`, language-independent), never a word of the
        // localized line: the producer in `screen.rs` only starts a line
        // with them on a positive panel reply.
        Some(text) if crate::screen::clear_ack_confirmed(text) => {
            Notice::landed_with(
                Domain::Screen,
                sent,
                t!("app.screen_elapsed", text = text, elapsed_ms = elapsed_ms).into_owned(),
            )
            .line()
        }
        Some(text) => Notice::unconfirmed(
            Domain::Screen,
            sent,
            t!("app.screen_elapsed", text = text, elapsed_ms = elapsed_ms).into_owned(),
        )
        .line(),
        None => Notice::unconfirmed(
            Domain::Screen,
            sent,
            t!("app.screen_no_confirm", elapsed_ms = elapsed_ms).into_owned(),
        )
        .line(),
    }
}

pub(crate) fn screen_note(outcome: &ScreenOutcome) -> (bool, String) {
    screen_note_fields(
        outcome.simulated,
        outcome.canceled(),
        outcome.ack.as_deref(),
        outcome.sent,
        outcome.elapsed_ms,
    )
}

/// Every page's own state, grouped so `GuiApp` stays the shell.
#[derive(Default)]
pub(crate) struct Pages {
    pub(crate) keyboard: crate::keyboard::KeyboardPage,
    pub(crate) macro_page: crate::macro_page::MacroPage,
    pub(crate) fn_page: crate::fn_page::FnPage,
    pub(crate) light: crate::light_page::LightPage,
    pub(crate) mouse: crate::mouse_page::MousePage,
    pub(crate) mouse_magnetic: crate::mouse_magnetic::MouseMagneticPage,
    pub(crate) recoil: crate::recoil_page::RecoilPage,
    pub(crate) remap: crate::remap_page::RemapPage,
    pub(crate) keytest: crate::keytest_page::KeyTestPage,
    pub(crate) mousetest: crate::mousetest_page::MouseTestPage,
    pub(crate) magnetic: crate::magnetic_page::MagneticPage,
    pub(crate) calibration: crate::calibration_page::CalibrationPage,
    pub(crate) settings: crate::settings_page::SettingsPage,
    pub(crate) screen: crate::screen_page::ScreenPage,
    pub(crate) backup: crate::backup_page::BackupPage,
    pub(crate) localsettings: crate::localsettings_page::LocalSettingsPage,
    pub(crate) about: crate::about_page::AboutPage,
}

/// A page-level request the shell applies after the frame.
///
/// A page mutates its own state in place; when it needs the shell to do
/// something (open the one confirmation dialog, re-read a layer), it returns
/// one of these instead of reaching across modules. `None` is the normal
/// answer, so a page that needs nothing stays free of shell plumbing.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Queue the confirmation dialog for this plan.
    Confirm(ConfirmAction),
}

pub struct GuiApp {
    /// Palette, spacing, radii, type scale and fonts, installed on the context.
    pub(crate) theme: Theme,
    pub(crate) boards: Vec<BoardInfo>,
    pub(crate) selection: Option<Selection>,
    pub(crate) tab: Tab,
    pub(crate) job: Option<Job>,
    pub(crate) status: Vec<(bool, String)>,
    /// Profile the operator selected; the layer on screen must match it.
    pub(crate) profile: u8,
    pub(crate) dry_run: bool,
    pub(crate) advanced: bool,
    /// The one pending confirmation: a plan plus the exact dialog it showed.
    pub(crate) confirm: Option<Confirmed<ConfirmAction>>,
    /// A handle for workers to ask for a repaint while they report progress.
    pub(crate) ctx: Option<egui::Context>,
    pub(crate) pages: Pages,
    /// O painel de descoberta HID está aberto. Ele só enumera; abrir ou
    /// atualizar não lê página nem abre transporte.
    pub(crate) discovery_open: bool,
    /// Estado da última enumeração, desenhado como overlay no próprio painel.
    pub(crate) discovery_phase: crate::discovery::DiscoveryPhase,
    /// A tela de boas-vindas é a primeira tela de um lançamento normal: mostra
    /// a busca e a lista do que o HID enumerou. Escolher uma linha seleciona o
    /// par e leva à aba Teclado; sair dela não abre transporte.
    pub(crate) welcome_open: bool,
    /// Há um rascunho e o operador pediu para fechar: o diálogo de saída está
    /// em tela. Sem rascunho, o pedido de fechar passa direto.
    pub(crate) exit_confirm: bool,
    /// O operador confirmou descartar: o próximo pedido de fechar é aceito sem
    /// perguntar de novo.
    pub(crate) exit_confirmed: bool,
    /// Minimizar ao fechar, autostart e notificações: o que a sessão do desktop
    /// permite sem crate nova, mais a recusa da bandeja (ver `sysmenu`).
    pub(crate) system: SystemMenu,
    /// A recusa do reset de fábrica está em tela, com o motivo e o caminho
    /// seguro. Abrir não escreve nada.
    pub(crate) factory_reset_open: bool,
    /// O último aviso de falha, desenhado no painel curto do topo. É o mesmo
    /// texto da linha de status; fecha no botão ou quando outro evento chega.
    pub(crate) error_overlay: Option<String>,
    /// O diálogo bloqueante de janela pequena foi respondido com "Still
    /// continue". Antes disso ele cobre a tela e nada atrás recebe clique.
    pub(crate) window_size_ack: bool,
    /// Resultado do último "Check Window" que ainda não cabia.
    pub(crate) window_size_check: Option<String>,
    /// Tela de wakeup dedicada está aberta.
    pub(crate) wakeup_open: bool,
    /// Última página que a placa realmente respondeu, para o probe de sono.
    pub(crate) last_board_answer: Option<std::time::Instant>,
    /// Pedido de wake produzido pelo probe (a placa parece dormindo).
    pub(crate) sleep_prompt: Option<String>,
    /// The one diagnostic gate: protocol opcodes, hex frames, byte budgets
    /// and the model panels draw only while this is on. The product default is
    /// off; `EPOMAKER_GUI_DEBUG=1` / `--debug` or the "Mais → Diagnóstico"
    /// item turns it on for the session.
    pub(crate) debug: bool,
}

impl GuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let theme = Theme::official();
        theme.install(&cc.egui_ctx);
        let (boards, scan_error) = match device::scan() {
            Ok(boards) => (boards, None),
            Err(error) => {
                eprintln!("descoberta HID falhou: {error}");
                (Vec::new(), Some(error))
            }
        };
        let mut app = Self::new_inner(theme, boards);
        // The real window picks its language from the environment, once, at
        // creation. `new_inner` first pins the pt-BR compile-time fallback
        // (the legacy behaviour for paths without a window); this overrides
        // it with the detected locale. The startup note `new_inner` already
        // resolved under pt-BR is re-resolved here so the footer is born in
        // the detected language, not duplicated (see refresh_startup_notes).
        crate::i18n::set(crate::i18n::Locale::detect());
        app.refresh_startup_notes();
        if let Some(error) = scan_error {
            app.discovery_phase = crate::discovery::DiscoveryPhase::Failed { reason: error };
        }
        // A janela real lê os switches do `prefs.json` e sonda `notify-send`;
        // os testes ficam com o `inert()` de `new_inner` e nunca tocam o HOME.
        app.system = SystemMenu::load();
        // A welcome/discovery first screen, like the official app. A
        // deterministic startup flag (demo, tab, screenshot) skips it.
        app.open_welcome();
        app.apply_startup_flags();
        app
    }
    /// The window with no `CreationContext`: same initial state `new` builds,
    /// but testable without an egui backend. Dry-run is the default here, so
    /// every constructor path starts with the safe switch on.
    pub(crate) fn new_inner(theme: Theme, boards: Vec<BoardInfo>) -> Self {
        // Paths that never reach the real window constructor (tests, presets)
        // keep the pt-BR fallback behaviour, not rust-i18n's built-in "en"
        // default. `GuiApp::new` overrides this with the detected locale.
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let discovery_phase = crate::discovery::DiscoveryPhase::from_boards(&boards);
        let mut app = Self {
            theme,
            boards,
            selection: None,
            tab: Tab::Keymap,
            job: None,
            status: Vec::new(),
            profile: 0,
            dry_run: true,
            advanced: false,
            confirm: None,
            pages: Pages::default(),
            ctx: None,
            discovery_open: false,
            discovery_phase,
            welcome_open: false,
            exit_confirm: false,
            exit_confirmed: false,
            system: SystemMenu::inert(),
            factory_reset_open: false,
            error_overlay: None,
            window_size_ack: false,
            window_size_check: None,
            wakeup_open: false,
            last_board_answer: None,
            sleep_prompt: None,
            debug: crate::debug::from_env(),
        };
        crate::debug::set_enabled(app.debug);
        if app.boards.is_empty() || std::env::var_os("EPOMAKER_GUI_DEMO").is_some() {
            app.enter_demo();
        } else {
            app.selection = Some(Selection::Device(0));
            app.pages.backup.backup_path = session::default_backup_path(0x3151, 0x5030)
                .display()
                .to_string();
            app.preload_capture(0);
            if let Some(board) = app.board() {
                app.pages.backup.backup_path =
                    session::default_backup_path(board.vendor_id, board.product_id)
                        .display()
                        .to_string();
            }
            app.note(
                true,
                t!("app.boards_found_keymap_not_read", count = app.boards.len()).into_owned(),
            );
        }
        app
    }

    /// Re-resolve, in the now-current locale, the startup note `new_inner`
    /// added while the locale was still pinned to pt-BR (the demo note when
    /// no board was found, or the boards-found note). Entries are rewritten
    /// in place — never appended — and only an exact stale-locale match of a
    /// known startup key is touched, so later status lines are safe.
    pub(crate) fn refresh_startup_notes(&mut self) {
        let boards = self.boards.len();
        let candidates: [(&str, Option<usize>); 3] = [
            ("app.demo_local_loaded", None),
            ("app.demo_capture_note", None),
            ("app.boards_found_keymap_not_read", Some(boards)),
        ];
        for (_, text) in &mut self.status {
            for (key, count) in candidates {
                let stale = crate::i18n::Locale::ALL.iter().any(|locale| {
                    let rendered = match count {
                        Some(count) => {
                            rust_i18n::t!(key, locale = locale.as_str(), count = count)
                                .into_owned()
                        }
                        None => rust_i18n::t!(key, locale = locale.as_str()).into_owned(),
                    };
                    rendered == *text
                });
                if stale {
                    *text = match count {
                        Some(count) => t!(key, count = count).into_owned(),
                        None => t!(key).into_owned(),
                    };
                    break;
                }
            }
        }
    }

    /// A deterministic window for unit tests: no HID scan, the demo capture
    /// loaded, dry-run on. The same `new_inner` path the real constructor uses.
    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        let mut app = Self::new_inner(Theme::official(), Vec::new());
        app.status.clear();
        // The suite is deterministic: the diagnostic gate is off here even if
        // the developer's shell exported EPOMAKER_GUI_DEBUG for a screenshot.
        app.debug = false;
        crate::debug::set_enabled(false);
        app
    }
    /// `EPOMAKER_GUI_TAB` / `EPOMAKER_GUI_ADVANCED`: deterministic startup for
    /// screenshots and for opening straight on one screen.
    pub(crate) fn apply_startup_flags(&mut self) {
        // A deterministic startup (demo, screenshot tab, confirm dialog) wants
        // a concrete page, not the welcome screen.
        let deterministic = [
            "EPOMAKER_GUI_DEMO",
            "EPOMAKER_GUI_MOUSE_DEMO",
            "EPOMAKER_GUI_SCREEN_DEMO",
            "EPOMAKER_GUI_TAB",
            "EPOMAKER_GUI_EDITOR_TAB",
            "EPOMAKER_GUI_CONFIRM",
            "EPOMAKER_GUI_EFFECT",
        ]
        .iter()
        .any(|key| std::env::var_os(key).is_some());
        if deterministic {
            self.welcome_open = false;
        }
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
                "luz" | "light" | "iluminacao" | "iluminação" => Tab::Light,
                "mouse" => Tab::Mouse,
                "recuo" | "recoil" | "arma" => Tab::Recoil,
                "remapeamento" | "remap" | "botoes" | "botões" => Tab::Remap,
                "calibracao" | "calibração" | "calibration" | "curso" => Tab::Calibration,
                "keytest" | "teste-teclado" => Tab::KeyTest,
                "mousetest" | "teste-mouse" => Tab::MouseTest,
                "settings" | "ajustes" => Tab::Settings,
                "tela" | "screen" => Tab::Screen,
                "backup" => Tab::Backup,
                "local" | "config" | "configuracoes" | "locais" => Tab::LocalSettings,
                "sobre" | "about" => Tab::About,
                // The inventory of unverified paths moved into Sobre; keep the
                // old screenshot flag working.
                "advanced" | "avancado" => Tab::About,
                _ => Tab::Keymap,
            };
        }
        // Deterministic editor tab under the keyboard, for screenshots.
        if let Ok(tab) = std::env::var("EPOMAKER_GUI_EDITOR_TAB") {
            self.pages.keyboard.editor_tab = match tab.as_str() {
                "magnetic" | "switch" | "magnetica" => EditorTab::Magnetic,
                // Travel is a sub-section of the magnetic tab now.
                "travel" | "viagem" => {
                    self.pages.magnetic.field = Some(royuan_codec::magnetic::MagneticField::Travel);
                    EditorTab::Magnetic
                }
                "avancado" | "advanced" => EditorTab::Advanced,
                "outras" | "other" => EditorTab::Other,
                _ => EditorTab::Custom,
            };
        }
        // Deterministic secondary row inside Custom Keys.
        if let Ok(sub) = std::env::var("EPOMAKER_GUI_SUB") {
            self.pages.keyboard.custom_sub = match sub.as_str() {
                "scheme" | "key-scheme" => CustomSub::KeyScheme,
                "functions" | "fn" => CustomSub::Functions,
                "disable" | "disable-key" => CustomSub::DisableKey,
                _ => CustomSub::ComboKeys,
            };
        }
        // Chaves Magnéticas: demo loads the labelled fixture, and the screenshot
        // switch `_CONFIRM=magnetic` opens the dry-run plan over a few edits.
        if self.pages.keyboard.editor_tab == EditorTab::Magnetic && self.is_demo() {
            self.pages
                .magnetic
                .load_fixture(royuan_codec::magnetic::MagneticModel::HE65_V2);
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("magnetic") {
                self.pages.magnetic.demo_edits();
                self.open_confirm_for_magnetic();
            }
        }
        if let Ok(slot) = std::env::var("EPOMAKER_GUI_SELECT") {
            if let Ok(slot) = slot.parse::<u8>() {
                self.select_slot(slot);
            }
        }
        // Screenshot path for the light grid: start with one effect selected so
        // two captures can prove the cells do not move when the selection does.
        if let Ok(effect) = std::env::var("EPOMAKER_GUI_EFFECT") {
            if let Ok(id) = effect.parse::<u8>() {
                self.pages.light.draft.effect = id;
            }
        }
        // Capturas da tela de busca e das sub-páginas do mouse: o estado é
        // fixado para a foto sair igual todas as vezes.
        // Captura do diálogo de recusa do reset, aberto sem clique.
        if std::env::var_os("EPOMAKER_GUI_FACTORY_RESET").is_some() {
            self.factory_reset_open = true;
        }
        if std::env::var("EPOMAKER_GUI_WELCOME").as_deref() == Ok("searching") {
            self.welcome_open = true;
            self.discovery_phase = crate::discovery::DiscoveryPhase::Scanning;
        }
        if let Ok(section) = std::env::var("EPOMAKER_GUI_MOUSE_SECTION") {
            self.pages.mouse.section = match section.as_str() {
                "performance" | "desempenho" => crate::mouse_page::MouseSection::Performance,
                "remap" | "remapeamento" => crate::mouse_page::MouseSection::Remap,
                "magnetic" | "magnetico" | "magnético" => {
                    crate::mouse_page::MouseSection::Magnetic
                }
                "calibration" | "calibracao" | "calibração" => {
                    crate::mouse_page::MouseSection::Calibration
                }
                _ => crate::mouse_page::MouseSection::Pointer,
            };
        }
        // Teste de teclado e de mouse: uma rodada sintética entra no mesmo log,
        // marcada como sintética, para a captura mostrar as duas telas.
        if std::env::var("EPOMAKER_GUI_RAWTEST").as_deref() == Ok("sample") {
            self.pages.keytest.page.simulate = true;
            crate::simulation::inject(&mut self.pages.keytest.page.panel);
            self.pages.mousetest.page.simulate = true;
            crate::simulation::inject(&mut self.pages.mousetest.page.panel);
        }
        // Deterministic editor state: which usage the dropdown holds.
        if let Ok(choice) = std::env::var("EPOMAKER_GUI_CHOICE") {
            if let Ok(usage) = u8::from_str_radix(&choice, 16) {
                self.pages.keyboard.choice = UsageCode::Hid(usage);
            }
        }
        // Screenshot path for the slot dialog: one key selected, a different
        // usage chosen, dry-run because the demo has no HID.
        if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("slot") {
            if self.pages.keyboard.selected_slot.is_none() {
                self.select_slot(41);
            }
            self.pages.keyboard.choice = UsageCode::Hid(0x3A);
            self.open_confirm_for_slot();
        }
        // Local Fn sample: the only way to look at the Fn overlay with no
        // keyboard attached. Labelled as a fixture wherever it is shown.
        if std::env::var_os("EPOMAKER_GUI_FN_DEMO").is_some() && self.advanced {
            self.pages.fn_page.fn_layer = Some(FnLayerView {
                image: fn_fixture_image(),
                echoed_pages: 0,
                pages: 8,
                profile: self
                    .pages
                    .keyboard
                    .layer
                    .as_ref()
                    .map(|layer| layer.profile)
                    .unwrap_or(0),
                os: Os::Win,
                fixture: true,
            });
            self.note(true, t!("app.fn_fixture_note").into_owned());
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
                if let Some(view) = self.pages.mouse.mouse_view.as_mut() {
                    view.draft.debounce = 8;
                }
                self.open_confirm_for_mouse(Field::Debounce);
            }
        }
        if self.tab == Tab::Settings && self.is_demo() {
            self.ensure_settings_view();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("settings") {
                if let Some(view) = self.pages.settings.settings_view.as_mut() {
                    view.draft.debounce = 8;
                }
                self.open_confirm_for_setting(SettingKnob::Debounce(8));
            }
        }
        // Tipo de switch: a cor por tecla vem do registro; `off` desliga, e um
        // tipo nomeado é uma escolha explícita entre os que o registro lista.
        if let Ok(value) = std::env::var("EPOMAKER_GUI_SWITCH") {
            let value = value.trim().to_ascii_lowercase();
            if matches!(value.as_str(), "off" | "0" | "none" | "nenhum") {
                self.pages.keyboard.switch_tint = false;
            } else if let Some(kind) = crate::switch_type::SwitchKind::from_wire(&value) {
                self.pages.keyboard.switch_choice = Some(kind);
                self.pages.keyboard.switch_tint = true;
            }
        }
        // Calibração: the fixture fills the travel table; the dialog opens over
        // a dry-run plan so the screenshot shows the two frames and the warning.
        if self.tab == Tab::Calibration && self.is_demo() {
            self.pages.calibration.fixture();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("calibration") {
                self.open_confirm_for_calibration(CalibrationKind::Max);
            }
        }
        // Remapeamento: the CH585 fixture, one button changed, dry-run dialog.
        if self.tab == Tab::Remap && self.is_demo() {
            self.ensure_remap_view();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("remap") {
                self.pages.remap.select(3);
                if let Some(drafts) = self.pages.remap.drafts.as_mut() {
                    drafts[3] = ch585_codec::buttons::ButtonFunction::Forward;
                }
                self.pages.remap.input = ch585_codec::buttons::ButtonFunction::Forward.label();
                self.open_confirm_for_remap();
            }
        }
        // Local containers: the listing is a directory read, so it can happen
        // during startup without opening a device.
        if self.tab == Tab::LocalSettings {
            self.pages.localsettings.refresh();
        }
        // Tela: a sample image or the clock dialog, always as a dry-run plan.
        if self.tab == Tab::Screen {
            if let Ok(path) = std::env::var("EPOMAKER_GUI_SCREEN_IMAGE") {
                self.pages.screen.screen_form.image.path = path;
                self.decode_screen_image_now();
            }
            if let Ok(dir) = std::env::var("EPOMAKER_GUI_SCREEN_ANIMATION") {
                self.pages.screen.screen_form.animation.dir = dir;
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
        // Iluminação: the dialog over the measured default state, dry-run.
        if self.tab == Tab::Light && std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("light")
        {
            self.open_confirm_for_light();
        }
    }
    pub(crate) fn note(&mut self, ok: bool, text: impl Into<String>) {
        let text = text.into();
        // Um aviso fora da janela quando algo falhou; o switch desligado (o
        // padrão) deixa tudo só na linha de status.
        if !ok {
            self.system
                .notify(&t!("app.notify_title").into_owned(), &text);
            // O painel curto do topo mostra o mesmo texto; um sucesso novo o
            // substitui, então o aviso não fica preso na tela.
            self.error_overlay = Some(text.clone());
        } else {
            self.error_overlay = None;
        }
        self.status.push((ok, text));
        if self.status.len() > 12 {
            self.status.remove(0);
        }
    }

    /// Publica exatamente uma linha de status para um plano executado.
    pub(crate) fn publish(&mut self, notice: crate::notice::Notice) {
        let (ok, text) = notice.line();
        self.note(ok, text);
    }

    /// Publica a recusa de um gate, com o motivo medido e o código do catálogo.
    pub(crate) fn publish_refusal(&mut self, domain: crate::notice::Domain, refusal: &Refusal) {
        self.publish(crate::notice::Notice::refused_gate(domain, refusal));
    }

    /// The global-effect worker result: one status line per verdict, then the
    /// before/after outcome the Light tab renders. Mirrors the side-light path.
    pub(crate) fn handle_light_sent(
        &mut self,
        result: Result<
            (crate::light_page::LightOutcome, crate::light_page::LightPlan),
            String,
        >,
    ) {
        use crate::light_page::LightVerdict;
        use crate::notice::{Domain, Notice};

        match result {
            Ok((outcome, plan)) => {
                let frames = usize::from(outcome.sent);
                match &outcome.verdict {
                    LightVerdict::Verified => self.publish(Notice::landed_with(
                        Domain::Light,
                        frames,
                        plan.describe(),
                    )),
                    LightVerdict::Simulated => self.publish(Notice::simulated(
                        Domain::Light,
                        frames,
                        t!("light.verdict.simulated").into_owned(),
                    )),
                    LightVerdict::Unverified => self.publish(Notice::unconfirmed(
                        Domain::Light,
                        frames,
                        t!("light.verdict.unverified").into_owned(),
                    )),
                    LightVerdict::Mismatch { expected, got } => self.publish(Notice::diverged(
                        Domain::Light,
                        frames,
                        expected.clone(),
                        got.clone(),
                    )),
                }
                self.pages.light.last_outcome = Some(outcome);
            }
            Err(error) => self.publish(Notice::io_failed(Domain::Light, error)),
        }
    }
    pub(crate) fn board(&self) -> Option<BoardInfo> {
        match self.selection {
            Some(Selection::Device(index)) => self.boards.get(index).cloned(),
            Some(Selection::Demo) => Some(demo_board()),
            Some(Selection::MouseDemo) => Some(demo_mouse_board()),
            Some(Selection::ScreenDemo) => Some(demo_screen_board()),
            None => None,
        }
    }

    /// O par USB da seleção da sessão, para a linha "VID/PID" do Sobre.
    ///
    /// Sai da mesma resolução que o resto da janela usa ([`Self::board`]):
    /// placa enumerada, captura embutida ou fixture. Sem seleção não há par, e
    /// o Sobre diz isso em vez de mostrar um par de catálogo.
    pub(crate) fn selected_vid_pid(&self) -> Option<(u16, u16)> {
        self.board()
            .map(|board| (board.vendor_id, board.product_id))
    }
    pub(crate) fn is_demo(&self) -> bool {
        matches!(
            self.selection,
            Some(Selection::Demo) | Some(Selection::MouseDemo) | Some(Selection::ScreenDemo)
        )
    }
    /// Stop both raw listeners and forget the node lists. Called when the
    /// selected board changes: the nodes belong to the previous USB pair.
    pub(crate) fn stop_raw_tests(&mut self) {
        self.pages.keytest.page.panel.reset();
        self.pages.mousetest.page.panel.reset();
        self.pages.mouse.wizard.cancel();
    }

    /// Stop the listener whose page is off screen; the reader would otherwise
    /// keep filling a channel nobody drains. Read-only either way.
    pub(crate) fn pause_inactive_raw_tests(&mut self) {
        if self.tab != Tab::KeyTest {
            self.pages.keytest.page.panel.stop();
        }
        if self.tab != Tab::MouseTest {
            self.pages.mousetest.page.panel.stop();
        }
    }

    /// Demo mode: the embedded capture, so the grid is populated without a board.
    pub(crate) fn enter_demo(&mut self) {
        self.selection = Some(Selection::Demo);
        self.stop_raw_tests();
        // The capture is only an example: the safe switch goes on with it.
        self.dry_run = true;
        self.pages.mouse.mouse_view = None;
        self.pages.settings.settings_view = None;
        self.pages.magnetic.clear();
        self.pages.calibration.clear();
        self.pages.remap.clear();
        self.pages.backup.backup_path = session::default_backup_path(0x3151, 0x5030)
            .display()
            .to_string();
        let bytes = layout::real_read();
        // The capture is profile 1, i.e. index 0 — the note below and the
        // profile selector have to agree with the bytes on screen.
        self.profile = 0;
        self.pages.keyboard.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        self.pages.keyboard.selected_slot = None;
        if self.debug {
            self.note(true, t!("app.demo_capture_note").into_owned());
        } else {
            self.note(true, t!("app.demo_local_loaded").into_owned());
        }
    }
    /// Local CH585 fixture: the mouse screen without a mouse attached. Values
    /// are labelled as a fixture everywhere, and writes stay dry-run.
    pub(crate) fn enter_mouse_demo(&mut self) {
        self.selection = Some(Selection::MouseDemo);
        self.stop_raw_tests();
        self.pages.keyboard.layer = None;
        self.pages.keyboard.selected_slot = None;
        self.pages.macro_page.macro_rows.clear();
        self.pages.macro_page.macro_skipped.clear();
        self.pages.macro_page.macro_source = None;
        self.pages.macro_page.macro_editor = None;
        self.pages.macro_page.macro_outcome = None;
        self.pages.fn_page.fn_layer = None;
        self.pages.fn_page.fn_reason = None;
        self.pages.fn_page.fn_attempted = false;
        self.pages.settings.settings_view = None;
        self.pages.magnetic.clear();
        self.pages.calibration.clear();
        self.pages.remap.clear();
        self.pages.backup.backup = None;
        self.pages.backup.preview = None;
        self.pages.backup.backup_path = session::default_backup_path(0x3151, 0x5047)
            .display()
            .to_string();
        let sensor = demo_mouse_board()
            .mouse
            .and_then(|info| info.sensor)
            .as_deref()
            .and_then(mouse::sensor_named);
        self.pages.mouse.mouse_view = Some(MouseView::fixture(sensor));
        self.note(
            true,
            if crate::debug::enabled() {
                t!("app.mouse_demo_note").into_owned()
            } else {
                t!("app.mouse_demo_loaded").into_owned()
            },
        );
    }
    /// Local screen fixture: the RT85 panel the catalogue declares. No HID is
    /// opened; every plan built from here is dry-run and says so.
    pub(crate) fn enter_screen_demo(&mut self) {
        self.selection = Some(Selection::ScreenDemo);
        self.stop_raw_tests();
        self.pages.keyboard.layer = None;
        self.pages.keyboard.selected_slot = None;
        self.pages.macro_page.macro_rows.clear();
        self.pages.macro_page.macro_skipped.clear();
        self.pages.macro_page.macro_source = None;
        self.pages.macro_page.macro_editor = None;
        self.pages.macro_page.macro_outcome = None;
        self.pages.fn_page.fn_layer = None;
        self.pages.fn_page.fn_reason = None;
        self.pages.fn_page.fn_attempted = false;
        self.pages.settings.settings_view = None;
        self.pages.magnetic.clear();
        self.pages.calibration.clear();
        self.pages.remap.clear();
        self.pages.backup.backup = None;
        self.pages.backup.preview = None;
        self.pages.backup.backup_path = session::default_backup_path(0x3151, 0x5002)
            .display()
            .to_string();
        self.note(
            true,
            if crate::debug::enabled() {
                // Debug-only note: the exact panel line, in the current locale.
                t!("app.screen_demo_loaded_debug").into_owned()
            } else {
                t!("app.screen_demo_loaded").into_owned()
            },
        );
    }
    pub(crate) fn select_device(&mut self, index: usize) {
        self.selection = Some(Selection::Device(index));
        self.stop_raw_tests();
        self.pages.backup.preview = None;
        self.pages.backup.backup = None;
        self.pages.keyboard.layer = None;
        self.pages.keyboard.selected_slot = None;
        self.pages.macro_page.macro_rows.clear();
        self.pages.macro_page.macro_skipped.clear();
        self.pages.macro_page.macro_source = None;
        self.pages.macro_page.macro_editor = None;
        self.pages.macro_page.macro_outcome = None;
        self.pages.fn_page.fn_layer = None;
        self.pages.fn_page.fn_reason = None;
        self.pages.fn_page.fn_attempted = false;
        self.pages.mouse.mouse_view = None;
        self.pages.settings.settings_view = None;
        self.pages.magnetic.clear();
        self.pages.calibration.clear();
        self.pages.remap.clear();
        // A reading belongs to the board it came from: drop the side-light and
        // power-save state rather than show a gen2 value under a yc500 board.
        self.pages.light = crate::light_page::LightPage::default();
        self.profile = 0;
        self.preload_capture(0);
        if let Some(board) = self.board() {
            self.pages.backup.backup_path =
                session::default_backup_path(board.vendor_id, board.product_id)
                    .display()
                    .to_string();
        }
    }
    /// Open the welcome/first screen. Used by the real constructor; tests call
    /// it directly because they never run the HID scan.
    pub(crate) fn open_welcome(&mut self) {
        self.welcome_open = true;
    }

    /// Draw the welcome screen. Picking a row selects it and lands on the
    /// Keyboard tab; refreshing only enumerates the HID again.
    pub(crate) fn welcome_screen(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        match crate::discovery::welcome_panel(ui, &theme, &self.boards, &self.discovery_phase) {
            Some(crate::discovery::WelcomeAction::Pick(index)) => self.welcome_pick(index),
            Some(crate::discovery::WelcomeAction::Refresh) => self.refresh_boards(),
            None => {}
        }
    }

    /// Select a row found by the welcome search and go straight to the
    /// Keyboard tab. This is the same `select_device` the discovery panel uses
    /// — no page is read and no transport is opened.
    pub(crate) fn welcome_pick(&mut self, index: usize) {
        self.select_device(index);
        self.welcome_open = false;
        self.tab = Tab::Keymap;
        let label = self
            .board()
            .map(|board| board.model.clone())
            .unwrap_or_else(|| t!("welcome.row", index = index).into_owned());
        self.note(true, t!("app.welcome_picked", label = label).into_owned());
    }

    /// Leave the welcome screen without picking a device.
    pub(crate) fn dismiss_welcome(&mut self) {
        self.welcome_open = false;
    }

    /// Whether closing the window would drop something the operator did not
    /// write: the keymap draft, the screen draft, or a plan waiting for the
    /// confirmation dialog.
    pub(crate) fn has_pending_draft(&self) -> bool {
        let keymap = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer.dirty())
            .unwrap_or(false);
        keymap || self.pages.screen.has_unsaved_draft() || self.confirm.is_some()
    }

    /// The close request state machine: no draft closes at once; a draft opens
    /// the exit dialog instead of losing it.
    pub(crate) fn request_close(&mut self) -> CloseOutcome {
        if self.exit_confirmed || !self.has_pending_draft() {
            CloseOutcome::CloseNow
        } else {
            self.exit_confirm = true;
            CloseOutcome::ConfirmDiscard
        }
    }

    /// "Descartar e sair": the next close request is accepted without asking.
    pub(crate) fn discard_and_exit(&mut self) {
        self.exit_confirm = false;
        self.exit_confirmed = true;
    }

    /// "Continuar editando": the draft stays and the window stays open.
    pub(crate) fn keep_editing(&mut self) {
        self.exit_confirm = false;
    }

    /// A decisão do X, sem tocar no viewport: rascunho pergunta, "minimizar ao
    /// fechar" esconde a janela, e o resto fecha. Uma saída explícita
    /// (`exit_confirmed`, posto por "Sair" ou por "Descartar e sair") nunca
    /// minimiza; a pergunta do rascunho continua sendo a de `request_close`.
    pub(crate) fn close_action(&mut self) -> CloseAction {
        match self.request_close() {
            CloseOutcome::ConfirmDiscard => CloseAction::AskDraft,
            CloseOutcome::CloseNow => {
                if self.system.minimize_on_close && !self.exit_confirmed {
                    CloseAction::Minimize
                } else {
                    CloseAction::Close
                }
            }
        }
    }

    /// "Sair" do menu: fecha de verdade, sem passar pelo "minimizar ao
    /// fechar". Com rascunho, o diálogo de saída responde primeiro.
    pub(crate) fn request_quit(&mut self) {
        if self.has_pending_draft() {
            self.exit_confirm = true;
        } else {
            self.exit_confirmed = true;
        }
    }

    /// Aplica os pedidos do menu "Mais" depois que ele foi desenhado: o menu
    /// só sinaliza, o shell muda a aba ou abre o painel.
    pub(crate) fn apply_more_signals(&mut self, signals: MenuSignals) {
        if signals.global_save || signals.import_export {
            self.tab = Tab::LocalSettings;
            self.dismiss_welcome();
            // Só o pedido de salvar chega com o cartão armado para ser
            // destacado; importar/exportar abre a página no topo, sem armar
            // nada que possa gravar.
            self.pages.localsettings.focus_global_save = signals.global_save;
        }
        if signals.discovery {
            self.discovery_open = true;
        }
        if signals.about {
            self.tab = Tab::About;
            self.dismiss_welcome();
        }
        if signals.factory_reset {
            self.factory_reset_open = true;
        }
        if signals.mouse_pointer || signals.mouse_performance {
            let card = if signals.mouse_pointer {
                crate::mouse_guide::MouseCard::Pointer
            } else {
                crate::mouse_guide::MouseCard::Performance
            };
            self.tab = Tab::Mouse;
            self.dismiss_welcome();
            self.pages.mouse.route_focus = Some(card);
        }
        if signals.quit {
            self.request_quit();
        }
    }

    /// A barra do topo com o menu "Mais": as ações que estavam espalhadas
    /// (salvar global, importar/exportar, descoberta, Sobre, sair) e os
    /// switches da sessão. A sidebar não muda de lugar.
    pub(crate) fn more_menu(&mut self, ctx: &egui::Context) {
        let theme = self.theme;
        let p = theme.palette;
        let frame = egui::Frame::new()
            .fill(p.app_bg)
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 2,
                bottom: 2,
            });
        egui::TopBottomPanel::top("menu-mais")
            .exact_height(36.0)
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let signals = sysmenu::draw(ui, &theme, &mut self.system, &mut self.debug);
                    // The menu's checkbox is the in-memory switch; publish it
                    // at once so the page drawn later in this frame agrees.
                    crate::debug::set_enabled(self.debug);
                    self.apply_more_signals(signals);
                    // Language selector on the global bar: endonyms are fixed
                    // in their own language; switching applies at once and
                    // repaints, with no restart.
                    egui::ComboBox::from_id_salt("language-selector")
                        .selected_text(crate::i18n::current().endonym())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for locale in crate::i18n::Locale::ALL {
                                let selected = crate::i18n::current() == locale;
                                if ui.selectable_label(selected, locale.endonym()).clicked() {
                                    crate::i18n::set(locale);
                                    crate::i18n::persist(locale);
                                    ui.ctx().request_repaint();
                                }
                            }
                        });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let board = self
                            .board()
                            .map(|board| display_board_name(&board.model, self.debug))
                            .unwrap_or_else(|| t!("status.no_board").into_owned());
                        ui.label(
                            RichText::new(format!("{} · {}", board, self.tab.label_localized()))
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                        if self.dry_run && self.debug {
                            widgets::pill(
                                ui,
                                &theme,
                                &t!("app.dry_run").into_owned(),
                                PillTone::Muted,
                            );
                        }
                    });
                });
            });
    }

    /// Whether the global switch strip belongs to this state: every page but
    /// the welcome splash. The keyboard page no longer draws its own strip, so
    /// the shell must paint it there too; only the splash has no bar at all.
    pub(crate) fn shows_control_strip(&self) -> bool {
        !self.welcome_open
    }

    /// The global `control_strip` (avançado + dry-run) directly under the
    /// "Mais" bar, for every page including the keyboard. One `TopBottomPanel`
    /// places it in the shell, so Macro/Fn/Tela/Ajustes/Teclado stop telling
    /// the operator to "turn it on up top" without a switch on screen.
    pub(crate) fn show_control_strip(&mut self, ctx: &egui::Context) {
        if !self.shows_control_strip() {
            return;
        }
        let theme = self.theme;
        let frame = egui::Frame::new()
            .fill(theme.palette.app_bg)
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 2,
                bottom: 2,
            });
        egui::TopBottomPanel::top("faixa-controle")
            .exact_height(30.0)
            .frame(frame)
            .show_separator_line(false)
            .show(ctx, |ui| {
                // The panel is declared 30 px tall, but `Frame::show` sizes its
                // fill from the content. The strip content is shorter than 30,
                // so without stretching it the leftover showed the window clear
                // colour as a dark band under the strip. Fill the whole panel.
                ui.set_min_height(ui.available_height());
                self.control_strip(ui);
                // Close the strip with the 1 px `p.border` the spec asks for:
                // the rule inside `control_strip` lands after a full-width
                // right-aligned row, so it is zero-width there.
                let body = ui.max_rect();
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(body.left(), body.bottom() - 1.0),
                        egui::vec2(body.width(), 1.0),
                    ),
                    egui::CornerRadius::ZERO,
                    theme.palette.border,
                );
            });
    }

    /// The settings footer bar: "Restaurar padrões de fábrica" right-aligned
    /// with the full button chrome inside the 56 px panel (6 px of bottom
    /// slack). The old footer added 12 px above the button and cut its lower
    /// border at y≈960; here the button is placed directly.
    pub(crate) fn factory_reset_footer_bar(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = self.debug;
        let mut clicked = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            clicked = ui
                .button(t!("app.factory_reset_restore_defaults").into_owned())
                .on_hover_text(format!(
                    "{} — {}",
                    crate::sysmenu::factory_reset_refused(debug),
                    crate::sysmenu::safe_reset_path(debug)
                ))
                .clicked();
            ui.label(
                RichText::new(t!("app.factory_reset_decided_note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
        });
        if clicked {
            self.factory_reset_open = true;
        }
    }

    /// The fixed foot of the shell: the Settings factory-reset footer (56 px,
    /// full chrome) and the 30 px status line. Both are panels, so they never
    /// scroll and never move with the page content.
    pub(crate) fn show_bottom_panels(&mut self, ctx: &egui::Context) {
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
        // O rodapé de Ajustes, com "Restaurar padrões de fábrica" no canto
        // direito, como o original: fica fixo, não no fim de uma rolagem.
        if self.tab == Tab::Settings {
            egui::TopBottomPanel::bottom("ajustes-rodape")
                .exact_height(56.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme.palette.app_bg)
                        .inner_margin(egui::Margin {
                            left: 16,
                            right: 16,
                            top: 6,
                            bottom: 6,
                        }),
                )
                .show(ctx, |ui| self.factory_reset_footer_bar(ui));
        }
        egui::TopBottomPanel::bottom("rodape")
            .exact_height(30.0)
            .frame(footer_frame)
            .show(ctx, |ui| self.inline_status(ui));
    }

    /// A recusa do reset de fábrica, em tela: o motivo medido e o caminho
    /// seguro (Restore Key por tecla e presets). Nenhum botão daqui grava no
    /// mapa ou na iluminação; os dois atalhos só levam à tela que já existe.
    pub(crate) fn factory_reset_dialog(&mut self, ctx: &egui::Context) {
        if !self.factory_reset_open {
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let mut close = false;
        let mut restore_key = false;
        let mut presets = false;
        confirm::scrim(ctx, "reset-fabrica");
        egui::Window::new(t!("app.factory_reset_dialog_title").into_owned())
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("app.refused_by_decision").into_owned(),
                        PillTone::Warn,
                    );
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("app.nothing_written").into_owned(),
                        PillTone::Muted,
                    );
                });
                ui.add_space(theme.spacing.sm);
                let debug = crate::debug::enabled();
                ui.label(
                    RichText::new(sysmenu::factory_reset_refused(debug))
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                ui.add_space(theme.spacing.sm);
                ui.label(
                    RichText::new(sysmenu::safe_reset_path(debug))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add_space(theme.spacing.md);
                ui.horizontal(|ui| {
                    if widgets::primary_button(
                        ui,
                        &theme,
                        &t!("app.restore_key_button").into_owned(),
                    )
                    .clicked()
                    {
                        restore_key = true;
                    }
                    if ui
                        .button(t!("app.presets_schemes_button").into_owned())
                        .clicked()
                    {
                        presets = true;
                    }
                    if ui.button(t!("overlay.close").into_owned()).clicked() {
                        close = true;
                    }
                });
                ui.label(
                    RichText::new(t!("app.factory_reset_shortcuts_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
            });
        if close {
            self.factory_reset_open = false;
        }
        if restore_key {
            self.factory_reset_open = false;
            self.tab = Tab::Keymap;
            self.dismiss_welcome();
            self.note(true, t!("app.restore_key_note").into_owned());
        }
        if presets {
            self.factory_reset_open = false;
            self.tab = Tab::Light;
            self.dismiss_welcome();
            self.note(true, t!("app.presets_note").into_owned());
        }
    }

    /// The exit dialog. It has exactly two answers, matching `request_close`;
    /// it never writes anything.
    pub(crate) fn exit_dialog(&mut self, ctx: &egui::Context) {
        if !self.exit_confirm {
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let mut discard = false;
        let mut keep = false;
        confirm::scrim(ctx, "sair-sem-gravar");
        egui::Window::new(t!("app.exit_without_saving_title").into_owned())
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(t!("app.exit_without_saving_body").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, &theme, &t!("app.discard_and_exit").into_owned())
                        .clicked()
                    {
                        discard = true;
                    }
                    if ui.button(t!("app.keep_editing").into_owned()).clicked() {
                        keep = true;
                    }
                });
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    keep = true;
                }
            });
        if discard {
            self.discard_and_exit();
        } else if keep {
            self.keep_editing();
        }
    }

    /// Reserve the single worker slot. Refuses instead of overwriting a job
    /// already in flight: replacing the receiver would orphan the old worker and
    /// hide its failure.
    pub(crate) fn start(
        &mut self,
        label: impl Into<String>,
        rx: Receiver<Msg>,
    ) -> Result<(), String> {
        self.start_cancellable(label, rx, None)
    }
    /// Reserve the worker slot with an optional stop token. The cancel button
    /// flips the token; the worker notices between pages/decodes.
    pub(crate) fn start_cancellable(
        &mut self,
        label: impl Into<String>,
        rx: Receiver<Msg>,
        cancel: Option<CancelToken>,
    ) -> Result<(), String> {
        if let Some(job) = &self.job {
            return Err(t!("app.job_busy", label = job.label).into_owned());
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
    pub(crate) fn cancel_job(&mut self) {
        let Some(job) = self.job.as_ref() else {
            return;
        };
        match &job.cancel {
            Some(token) => {
                token.cancel();
                let label = job.label.clone();
                self.note(true, t!("app.cancel_requested", label = label).into_owned());
                if let Some(ctx) = &self.ctx {
                    ctx.request_repaint();
                }
            }
            None => {
                let label = job.label.clone();
                self.note(
                    false,
                    t!("app.job_not_cancellable", label = label).into_owned(),
                );
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn refresh_boards(&mut self) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        self.discovery_phase = crate::discovery::DiscoveryPhase::Scanning;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Boards(device::scan()));
        });
        if let Err(error) = self.start(t!("app.job_searching_boards").into_owned(), rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn wordmark(&mut self, ui: &mut egui::Ui) {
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
    pub(crate) fn control_strip(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        // One compact line: the two mode switches. The profile lives in the
        // keymap rail as a dropdown, where the vendor app puts it.
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let advanced_tip = t!("app.advanced_tip").into_owned();
                let advanced_label = t!("common.advanced").into_owned();
                widgets::switch(ui, &theme, &mut self.advanced, &advanced_label)
                    .on_hover_text(advanced_tip);
                ui.add_space(theme.spacing.md);
                widgets::switch(
                    ui,
                    &theme,
                    &mut self.dry_run,
                    &t!("app.dry_run").into_owned(),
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
    pub(crate) fn strip_rule(&self, ui: &mut egui::Ui) {
        let (rule, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
        ui.painter()
            .rect_filled(rule, CornerRadius::ZERO, self.theme.palette.border);
    }

    /// The active device, as a dropdown on the strip: every board HID found
    /// plus the two local fixtures.
    #[allow(dead_code)]
    pub(crate) fn device_selector(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let label = match self.selection {
            Some(Selection::Device(index)) => self
                .boards
                .get(index)
                .map(|board| format!("{} · {}", board.usb(), board.model))
                .unwrap_or_else(|| t!("app.board_removed").into_owned()),
            Some(Selection::Demo) => t!("app.demo_capture_label").into_owned(),
            Some(Selection::MouseDemo) => t!("app.demo_mouse_label").into_owned(),
            Some(Selection::ScreenDemo) => t!("app.demo_screen_label").into_owned(),
            None => t!("app.no_device").into_owned(),
        };
        let mut pick: Option<Selection> = None;
        ui.label(
            RichText::new(t!("app.device_heading").into_owned())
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
                    ui.label(RichText::new(t!("app.no_known_board").into_owned()).small());
                }
                ui.separator();
                if ui
                    .selectable_label(
                        self.selection == Some(Selection::Demo),
                        t!("app.demo_capture_option").into_owned(),
                    )
                    .clicked()
                {
                    pick = Some(Selection::Demo);
                }
                if ui
                    .selectable_label(
                        self.selection == Some(Selection::MouseDemo),
                        t!("app.demo_mouse_option").into_owned(),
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
    pub(crate) fn mode_indicator(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let live = self.board().is_some();
        let demo = self.is_demo();
        ui.label(
            RichText::new(t!("app.mode_heading").into_owned())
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
            if crate::debug::enabled() {
                t!("app.mode_usb_demo_debug").into_owned()
            } else {
                t!("app.mode_usb_demo").into_owned()
            }
        } else {
            t!("app.mode_usb_wired").into_owned()
        };
        let modes = [
            ("USB", live, usb_tip),
            ("2.4G", false, t!("app.mode_24g_unverified").into_owned()),
            ("BT", false, t!("app.mode_bt_unverified").into_owned()),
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
            response.on_hover_text(tip.as_str());
        }
    }

    /// Number of profile slots the selected model declares, with the reason
    /// for the UI. No board: the fallback, which is still a reasoned 4.
    pub(crate) fn profile_count(&self) -> crate::profile_presets::ProfileCount {
        match self.board() {
            Some(board) => {
                // O bloco do modelo manda: o registro resolve o par para cinco
                // modelos, e cada um declara o seu profileCount. O HE65 V2
                // declara 3, então a régua não oferece um quarto perfil que a
                // placa não tem.
                if let Some(limits) =
                    crate::model_limits::for_pair(board.vendor_id, board.product_id)
                {
                    return crate::profile_presets::ProfileCount {
                        declared: vec![limits.profile_count],
                        count: limits.profile_count,
                        reason: t!(
                            "app.model_profiles",
                            count = limits.profile_count,
                            source = limits.source_localized()
                        )
                        .into_owned(),
                    };
                }
                crate::profile_presets::profile_count_for_usb(board.vendor_id, board.product_id)
            }
            None => crate::profile_presets::profile_count_from_counts([]),
        }
    }

    /// One segment per profile the model declares. Clicking only moves the
    /// cursor: nothing is read until "Ler da placa", so the grid always shows
    /// what was read.
    #[allow(dead_code)]
    pub(crate) fn profile_selector(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let profile = self.profile;
        let mut pick: Option<u8> = None;
        let profile_count = self.profile_count();
        let labels = profile_count.labels();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        ui.label(
            RichText::new(t!("keyboard.profile").into_owned())
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted)
                .strong(),
        )
        .on_hover_text(profile_count.reason);
        if let Some(index) = widgets::segmented_h(
            ui,
            &theme,
            "perfil-strip",
            &refs,
            (profile as usize).min(refs.len().saturating_sub(1)),
            24.0,
        ) {
            pick = Some(index as u8);
        }
        if let Some(profile) = pick {
            self.set_profile(profile);
        }
    }
    /// The rail: brand plate, the scrolling navigation list and the device
    /// card. The card is reserved first as a bottom panel with a fixed height;
    /// the list then lives in the strip between the plate and the card and owns
    /// its scrolling. Painting a row past the strip is therefore impossible at
    /// any window height — at 960 px the 15 rows fit, below that the list
    /// scrolls instead of running under the card.
    pub(crate) fn nav_panel(&mut self, ctx: &egui::Context) {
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
            .exact_width(NAV_WIDTH)
            .resizable(false)
            .frame(frame)
            .show(ctx, |ui| {
                // Reserve the card's strip before anything else, so the list
                // below can only ever use the height that is left.
                egui::TopBottomPanel::bottom("rail-device")
                    .exact_height(DEVICE_CARD_HEIGHT)
                    .frame(egui::Frame::new().inner_margin(egui::Margin {
                        left: 20,
                        right: 20,
                        top: 8,
                        bottom: 0,
                    }))
                    .show_inside(ui, |ui| {
                        self.device_card(ui);
                    });
                // The brand plate lives inside the dark rail, at its very top.
                self.wordmark(ui);
                let board = self.board();
                egui::ScrollArea::vertical()
                    .id_salt("rail-nav")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for tab in Tab::NAV {
                            let applicable = match tab {
                                Tab::Mouse | Tab::Remap => {
                                    board.as_ref().map(|b| b.is_mouse()).unwrap_or(false)
                                }
                                Tab::Settings | Tab::Calibration => {
                                    board.as_ref().map(|b| b.is_keyboard()).unwrap_or(false)
                                }
                                _ => true,
                            };
                            let enabled = applicable || self.tab == tab;
                            let nav_label = tab.label_localized();
                            let response = widgets::nav_item(
                                ui,
                                &theme,
                                tab.icon(),
                                &nav_label,
                                enabled,
                                self.tab == tab,
                            );
                            if !applicable {
                                let why = match tab {
                                    Tab::Mouse | Tab::Remap => {
                                        t!("app.nav_mouse_only").into_owned()
                                    }
                                    Tab::Calibration => t!("app.nav_calibration_only").into_owned(),
                                    _ => t!("app.nav_keyboard_only").into_owned(),
                                };
                                response.on_hover_text(why);
                            } else if response.clicked() {
                                self.tab = tab;
                                // Picking a page is an explicit way out of the welcome
                                // screen: no device is selected, but the operator asked
                                // for this tab.
                                self.dismiss_welcome();
                                if tab != Tab::Mouse && self.pages.mouse.wizard.open {
                                    self.pages.mouse.wizard.cancel();
                                }
                            }
                        }
                    });
            });
    }
    /// The bottom card: exactly what the vendor card shows — the device icon
    /// and the model name. No badge, no HID list button, no claim of a
    /// connection the app cannot prove: "conectado" only appears after the
    /// board answered a read, and before that the line says "selecionado".
    pub(crate) fn device_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let board = self.board();
        let answered = self.last_board_answer.is_some();
        let (name, detail, icon) = match (&board, self.selection) {
            (Some(board), _) => {
                let name = short_model(board.model.split(" — ").next().unwrap_or(&board.model));
                let detail = if self.debug {
                    if answered {
                        t!("app.device_connected_debug").into_owned()
                    } else {
                        t!("app.device_selected_debug").into_owned()
                    }
                } else if answered {
                    t!("device.connected").into_owned()
                } else {
                    t!("device.selected_hid").into_owned()
                };
                let icon = if board.is_mouse() {
                    Icon::Mouse
                } else {
                    Icon::Keyboard
                };
                (name, detail, icon)
            }
            (None, Some(Selection::Demo)) => (
                "HE65 V2".to_string(),
                t!("device.local_example").into_owned(),
                Icon::Keyboard,
            ),
            (None, Some(Selection::MouseDemo)) => (
                "CH585".to_string(),
                t!("device.local_example").into_owned(),
                Icon::Mouse,
            ),
            _ => (
                t!("device.none").into_owned(),
                t!("device.none_selected").into_owned(),
                Icon::Keyboard,
            ),
        };
        egui::Frame::new()
            .fill(p.surface_inverse)
            .stroke(Stroke::new(1.0_f32, p.surface_inverse))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::hover());
                    widgets::draw_icon(ui.painter(), icon, icon_rect, p.accent);
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&name)
                                    .font(FontId::new(
                                        theme.type_scale.device,
                                        FontFamily::Name(theme.fonts.strong.into()),
                                    ))
                                    .color(p.key_text),
                            )
                            .truncate(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&detail)
                                    .size(theme.type_scale.small)
                                    .color(DEVICE_DETAIL_INK),
                            )
                            .truncate(),
                        );
                    });
                });
            });
    }
    /// O painel de descoberta: só enumeração, nada de IO.
    pub(crate) fn discovery_window(&mut self, ctx: &egui::Context) {
        if !self.discovery_open {
            return;
        }
        let theme = self.theme;
        let mut open = self.discovery_open;
        let mut picked = None;
        let mut refresh = false;
        egui::Window::new(t!("app.discovery_title").into_owned())
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.job.is_none(),
                            egui::Button::new(t!("app.search_again").into_owned()),
                        )
                        .on_hover_text(t!("app.discovery_refresh_hint").into_owned())
                        .clicked()
                    {
                        refresh = true;
                    }
                    if self.job.is_some() {
                        ui.label(
                            RichText::new(t!("app.wait_current_job").into_owned())
                                .size(theme.type_scale.micro)
                                .color(theme.palette.text_muted),
                        );
                    }
                });
                ui.separator();
                if let Some(index) =
                    crate::discovery::panel(ui, &theme, &self.boards, &self.discovery_phase)
                {
                    picked = Some(index);
                }
            });
        self.discovery_open = open;
        if refresh {
            self.refresh_boards();
        }
        if let Some(index) = picked {
            self.select_device(index);
        }
    }
    /// Eyebrow, title and one-line description per section.
    ///
    /// The description carries protocol opcodes and frame numbers, so it is a
    /// diagnostic surface: with the gate off it is empty and the header is
    /// just eyebrow + title.
    pub(crate) fn page_meta(&self) -> (String, String, String) {
        let subtitle = match self.tab {
            Tab::Keymap => t!("app.page_subtitle.keymap").into_owned(),
            Tab::Macro => t!("app.page_subtitle.macro").into_owned(),
            Tab::KeyTest => t!("app.page_subtitle.key_test").into_owned(),
            Tab::MouseTest => t!("app.page_subtitle.mouse_test").into_owned(),
            Tab::Fn => t!("app.page_subtitle.fn").into_owned(),
            Tab::Light => t!("app.page_subtitle.light").into_owned(),
            Tab::Mouse => t!("app.page_subtitle.mouse").into_owned(),
            Tab::Recoil => t!("app.page_subtitle.recoil").into_owned(),
            Tab::Remap => t!("app.page_subtitle.remap").into_owned(),
            Tab::Calibration => t!("app.page_subtitle.calibration").into_owned(),
            Tab::Settings => t!("app.page_subtitle.settings").into_owned(),
            Tab::Screen => t!("app.page_subtitle.screen").into_owned(),
            Tab::Backup => t!("app.page_subtitle.backup").into_owned(),
            Tab::LocalSettings => {
                t!("app.page_subtitle.local_settings").into_owned()
            }
            Tab::About => t!("app.page_subtitle.about").into_owned(),
        };
        (
            self.tab.eyebrow_localized(),
            self.tab.label_localized(),
            if self.debug {
                subtitle.to_string()
            } else {
                String::new()
            },
        )
    }
    /// Page header plus the state pills: what the window is doing right now.
    pub(crate) fn content_header(&mut self, ui: &mut egui::Ui) {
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
            .pages
            .keyboard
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
                    if job_cancellable && ui.button(t!("common.cancel").into_owned()).clicked() {
                        self.cancel_job();
                    }
                } else if dirty {
                    let unsaved = t!("status.unsaved_changes").into_owned();
                    widgets::pill(ui, &theme, &unsaved, PillTone::Warn);
                }
                if self.debug {
                    if unverified {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("app.unverified_hardware").into_owned(),
                            PillTone::Danger,
                        );
                    }
                    if advanced {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("app.advanced_on").into_owned(),
                            PillTone::Warn,
                        );
                    }
                    if self.tab == Tab::Backup && restore_header_pill(advanced) {
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("app.restore_unverified").into_owned(),
                            PillTone::Danger,
                        );
                    }
                    if dry_run {
                        widgets::pill(ui, &theme, &t!("app.dry_run").into_owned(), PillTone::Info);
                    }
                }
            });
        });
    }
    /// Draw the one confirmation dialog and dispatch its one action.
    pub(crate) fn confirmation(&mut self, ctx: &egui::Context) {
        confirm::show(self, ctx);
    }

    /// A área do trabalho em curso: o painel de espera diz "teclado" ou
    /// "tela", nunca uma área genérica.
    pub(crate) fn wait_domain(&self) -> crate::notice::Domain {
        use crate::notice::Domain;
        match self.tab {
            Tab::Keymap | Tab::KeyTest => Domain::Keymap,
            Tab::Mouse | Tab::MouseTest => Domain::Mouse,
            Tab::Recoil => Domain::Recoil,
            Tab::Remap => Domain::Remap,
            Tab::Macro => Domain::Macro,
            Tab::Fn => Domain::Fn,
            Tab::Light => Domain::Light,
            Tab::Calibration => Domain::Calibration,
            Tab::Settings => Domain::Settings,
            Tab::Screen => Domain::Screen,
            Tab::Backup => Domain::Backup,
            Tab::LocalSettings => Domain::Settings,
            Tab::About => Domain::Settings,
        }
    }

    /// O painel estático de espera, enquanto o trabalho existe.
    ///
    /// Não há animação além do indicador do egui, nem fila: a etapa é derivada
    /// do rótulo do próprio [`Job`], e o painel some quando o trabalho termina.
    pub(crate) fn wait_overlay(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.as_ref() else {
            return;
        };
        let notice = crate::overlay::wait_notice(self.wait_domain(), &job.label);
        let progress = job.progress;
        let cancellable = job.cancel.is_some();
        if crate::overlay::draw_wait(ctx, &self.theme, &notice, progress, cancellable) {
            self.cancel_job();
        }
    }

    /// O painel curto de erro do topo; o mesmo texto da linha de status.
    pub(crate) fn error_panel(&mut self, ctx: &egui::Context) {
        let Some(line) = self.error_overlay.clone() else {
            return;
        };
        if crate::overlay::draw_error(ctx, &self.theme, &line) {
            self.error_overlay = None;
        }
    }
    /// The only place a confirmation turns into work. Each arm has its plan;
    /// a cancel writes nothing and says so.
    pub(crate) fn apply_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::Cancel => {
                self.note(true, t!("app.confirm_canceled").into_owned());
            }
            ConfirmAction::Slot(plan) => self.execute_slot_write(plan),
            ConfirmAction::SnapKey(plan) => self.execute_snapkey_plan(plan),
            ConfirmAction::Macro(plan) => self.execute_macro_write(plan),
            ConfirmAction::Mouse(plan) => self.execute_mouse_write(plan),
            ConfirmAction::MouseMagnetic(plan) => self.execute_mouse_magnetic_write(plan),
            ConfirmAction::MouseCalibration(plan) => self.execute_mouse_calibration_write(plan),
            ConfirmAction::Setting(plan) => self.execute_setting_write(plan),
            ConfirmAction::SettingBatch(plans) => self.execute_setting_batch(plans),
            ConfirmAction::MouseSleep(plan) => self.execute_mouse_sleep_write(plan),
            ConfirmAction::Screen(plan) => self.execute_screen_plan(plan),
            ConfirmAction::Magnetic(plan) => self.execute_magnetic_write(plan),
            ConfirmAction::Light(plan) => self.execute_light_plan(plan),
            ConfirmAction::PerKey(plan) => self.execute_layer_plan(plan),
            ConfirmAction::Sled(plan) => self.execute_sled_plan(plan),
            ConfirmAction::PowerSave(plan) => self.execute_power_save_plan(plan),
            ConfirmAction::Calibration(plan) => self.execute_calibration_plan(plan),
            ConfirmAction::Magnet(plan) => self.execute_magnet_plan(plan),
            ConfirmAction::Remap(plan) => self.execute_remap_write(plan),
            ConfirmAction::Recoil(plan) => self.execute_recoil_write(plan),
            ConfirmAction::Wireless(plan) => self.wireless_execute(plan),
            ConfirmAction::DeleteMacro { slot } => match self.forget_macro(slot) {
                Ok(text) => self.note(true, text),
                Err(error) => self.note(false, crate::macro_page::delete_failure(slot, &error)),
            },
            ConfirmAction::Restore {
                preview,
                keymap_only,
            } => self.start_restore(preview, keymap_only),
            ConfirmAction::DemoCapture => {
                self.enter_demo();
                if self.debug {
                    self.note(true, t!("app.demo_capture_selected_note").into_owned());
                } else {
                    self.note(true, t!("app.demo_local_loaded_dry").into_owned());
                }
            }
        }
    }
    /// One discreet line at the foot of the content area: the last event and
    /// how many events this session logged. No bar, no fill, no shadow.
    pub(crate) fn inline_status(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (rule, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
        ui.add_space(1.0);
        ui.horizontal(|ui| {
            widgets::dot(ui, &theme, p.accent);
            let no_events = t!("status.no_events").into_owned();
            let (ok, text) = match self.status.last() {
                Some((ok, text)) => (*ok, text.as_str()),
                None => (true, no_events.as_str()),
            };
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.small)
                    .color(if ok { p.text_muted } else { p.danger }),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.debug {
                    ui.label(
                        RichText::new(if self.status.len() == 1 {
                            t!("status.events_one", count = self.status.len()).into_owned()
                        } else {
                            t!("status.events_other", count = self.status.len()).into_owned()
                        })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
            });
        });
    }
}

impl GuiApp {
    /// Apply one of the two blocking-dialog choices at the current size.
    pub(crate) fn window_size_action(&mut self, choice: WindowSizeChoice, size: egui::Vec2) {
        match choice {
            WindowSizeChoice::CheckWindow => match window_size_check(size) {
                Ok(()) => {
                    self.window_size_ack = true;
                    self.window_size_check = None;
                    self.note(true, t!("app.window_fits_note").into_owned());
                }
                Err(message) => self.window_size_check = Some(message),
            },
            WindowSizeChoice::StillContinue => {
                self.window_size_ack = true;
                self.window_size_check = None;
                self.note(true, t!("app.window_small_accepted").into_owned());
            }
        }
    }

    /// Record that the board answered a page; the sleep probe measures quiet
    /// time from here.
    pub(crate) fn note_board_answer(&mut self) {
        self.last_board_answer = Some(std::time::Instant::now());
        self.sleep_prompt = None;
    }

    /// Sleep timer from the Settings draft, in seconds. The wire stores
    /// seconds; `0` means "never", which cannot wake a board.
    pub(crate) fn sleep_timeout_seconds(&self) -> u64 {
        let sleep = self
            .pages
            .settings
            .settings_view
            .as_ref()
            .map(|view| view.draft.sleep.clone());
        match sleep {
            Some(sleep) if sleep.time_24 > 0 => u64::from(sleep.time_24),
            Some(sleep) if sleep.time_bt > 0 => u64::from(sleep.time_bt),
            _ => 600,
        }
    }

    /// Feed one failed Fn read to the sleep probe. Only all-echo reads with a
    /// past timer become a wake prompt; everything else keeps the old reason.
    pub(crate) fn probe_sleep(&mut self, pages: u8, echoed_pages: u8, answered_pages: u8) {
        let since = self
            .last_board_answer
            .map(|instant| instant.elapsed().as_secs());
        let prompt = crate::discovery::asleep_prompt(crate::discovery::SleepEvidence {
            pages,
            answered_pages,
            echoed_pages,
            since_last_answer_s: since,
            sleep_timeout_s: self.sleep_timeout_seconds(),
        });
        if let Some(prompt) = prompt {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Keymap,
                prompt.clone(),
            ));
            self.sleep_prompt = Some(prompt);
        }
    }

    /// The blocking window-size dialog. It is drawn before the rest of the UI
    /// would accept input and offers exactly the two vendor exits.
    pub(crate) fn window_size_dialog(&mut self, ctx: &egui::Context) {
        let size = ctx.screen_rect().size();
        if size.x >= MIN_WINDOW.0 && size.y >= MIN_WINDOW.1 {
            return;
        }
        if self.window_size_ack {
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let mut choice = None;
        confirm::scrim(ctx, "janela-pequena");
        let response = egui::Modal::new(egui::Id::new("janela-pequena-dialogo"))
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(
                    RichText::new(t!("app.window_small_title").into_owned())
                        .size(theme.type_scale.heading)
                        .color(p.text),
                );
                ui.label(
                    RichText::new(
                        t!(
                            "app.window_small_body",
                            w = size.x.max(0.0) as u32,
                            h = size.y.max(0.0) as u32,
                            min_w = MIN_WINDOW.0 as u32,
                            min_h = MIN_WINDOW.1 as u32
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                if let Some(message) = &self.window_size_check {
                    ui.label(RichText::new(message).small().color(p.danger));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, &theme, &WindowSizeChoice::CheckWindow.label())
                        .clicked()
                    {
                        choice = Some(WindowSizeChoice::CheckWindow);
                    }
                    if ui.button(WindowSizeChoice::StillContinue.label()).clicked() {
                        choice = Some(WindowSizeChoice::StillContinue);
                    }
                });
            });
        // Clicking the backdrop is not a silent dismissal: the vendor dialog
        // has only its two exits, so it stays until one is chosen.
        let _ = response;
        if let Some(choice) = choice {
            self.window_size_action(choice, size);
        }
    }

    /// The dedicated Wakeup window, fed from the Settings sleep timers and the
    /// sleep probe.
    pub(crate) fn wakeup_window(&mut self, ctx: &egui::Context) {
        if self.pages.fn_page.wakeup_requested {
            self.pages.fn_page.wakeup_requested = false;
            self.wakeup_open = true;
        }
        if !self.wakeup_open {
            return;
        }
        let sleep = self
            .pages
            .settings
            .settings_view
            .as_ref()
            .map(|view| view.draft.sleep.clone())
            .unwrap_or_else(SleepTime::vendor_default);
        let mut view = crate::wakeup_page::WakeupView::new(
            sleep,
            self.board().map(|board| board.model.clone()),
        );
        view.since_last_answer_s = self
            .last_board_answer
            .map(|instant| instant.elapsed().as_secs());
        view.asleep_prompt = self.sleep_prompt.clone();
        let theme = self.theme;
        let mut open = self.wakeup_open;
        crate::wakeup_page::window(ctx, &theme, &mut open, &view);
        self.wakeup_open = open;
    }
}

impl eframe::App for GuiApp {
    /// Paint the window clear with the shell background, never the eframe
    /// default `rgba(12,12,12,180)` (which composites to #090909). Any gap a
    /// panel leaves unpainted now shows the page tint instead of a dark ruler.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let fill = if self.welcome_open {
            self.theme.palette.surface_inverse
        } else {
            self.theme.palette.app_bg
        };
        fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ctx = Some(ctx.clone());
        if ctx.input(|input| input.viewport().close_requested()) {
            match self.close_action() {
                CloseAction::AskDraft => {
                    // O diálogo responde primeiro; o rascunho não se perde.
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                CloseAction::Minimize => {
                    // "Minimizar ao fechar": o X esconde a janela. Cancelar o
                    // fechamento antes de minimizar é o que impede a janela de
                    // sumir de vez.
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                CloseAction::Close => {}
            }
        }
        self.poll(Some(ctx));
        // The blocking size dialog is drawn before any page: its foreground
        // layer owns the pointer for the frame, so nothing behind it is clicked.
        self.window_size_dialog(ctx);
        self.pause_inactive_raw_tests();
        // A tela de boas-vindas é o splash de tela cheia do original: sem
        // sidebar, sem barra "Mais" e sem rodapé de status nesse estado.
        let welcome = self.welcome_open;
        if !welcome {
            self.nav_panel(ctx);
            self.more_menu(ctx);
            self.show_control_strip(ctx);
        }

        let theme = self.theme;
        if !welcome {
            self.show_bottom_panels(ctx);
        }
        let frame = egui::Frame::new()
            .fill(if welcome {
                // The search screen is one dark surface edge to edge.
                theme.palette.surface_inverse
            } else if self.tab == Tab::Keymap {
                // The keyboard page sits on one white workspace, like the
                // vendor app; the other sections keep the tinted shell.
                theme.palette.surface
            } else {
                theme.palette.app_bg
            })
            .inner_margin(if welcome {
                egui::Margin::ZERO
            } else {
                egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 8,
                }
            });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if self.welcome_open {
                self.welcome_screen(ui);
                return;
            }
            if self.tab == Tab::Keymap {
                // The keyboard page owns its own chrome (the strip) and must
                // fit without scrolling along the main axis.
                self.show_keyboard(ui);
                return;
            }
            self.content_header(ui);
            ui.add_space(theme.spacing.md);
            // P3 T19: reserve the scrollbar gutter on every content tab. With
            // automatic visibility the bar appeared only on the taller page
            // (Calibração), narrowing its cards by 16 px and making the content
            // jump when switching to Ajustes/Iluminação. AlwaysVisible keeps
            // the useful right edge at the same x regardless of page height.
            // Iluminação fits at 1440×960, so this reserves the gutter without
            // adding any scrolling to it; its own sub-tabs keep their scroll.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.tab {
                        Tab::Keymap => {}
                        Tab::Light => {
                            // show_light builds its child area from the parent
                            // max_rect, which already carries the scrollbar's
                            // two inner margins; give back those 4 px so its
                            // card lands on the same x as the other tabs.
                            let outer = ui.max_rect();
                            let inner = ui.spacing().scroll.bar_inner_margin;
                            let area = egui::Rect::from_min_max(
                                outer.min,
                                egui::pos2(outer.right() - 2.0 * inner, outer.max.y),
                            );
                            let mut light_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
                            self.show_light(&mut light_ui)
                        }
                        Tab::Macro => self.show_macro_page(ui),
                        Tab::Fn => self.show_fn_page(ui),
                        Tab::Mouse => self.show_mouse(ui),
                        Tab::Recoil => self.show_recoil(ui),
                        Tab::Remap => self.show_remap(ui),
                        Tab::KeyTest => self.show_keytest(ui),
                        Tab::MouseTest => self.show_mousetest(ui),
                        Tab::Calibration => self.show_calibration(ui),
                        Tab::Settings => self.show_settings(ui),
                        Tab::Screen => self.show_screen(ui),
                        Tab::Backup => self.show_backup(ui),
                        Tab::LocalSettings => self.show_localsettings(ui),
                        Tab::About => self.show_about(ui),
                    }
                });
        });

        self.confirmation(ctx);
        self.discovery_window(ctx);
        self.exit_dialog(ctx);
        self.factory_reset_dialog(ctx);
        self.wait_overlay(ctx);
        self.error_panel(ctx);
        self.wakeup_window(ctx);
        if self.exit_confirmed {
            // The dialog said "discard and exit": let the close request through.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Drop the vendor prefix the rail card does not show: the official card reads
/// "HE65 V2", while the catalogue row is "EPOMAKER HE65 V2".
pub(crate) fn short_model(model: &str) -> String {
    model.strip_prefix("EPOMAKER ").unwrap_or(model).to_string()
}

/// The name the menu bar prints. With the diagnostic gate off the capture
/// marker is not part of the product: "HE65 V2 — captura real" reads
/// "HE65 V2". With it on, the string is exactly the catalogue's.
pub(crate) fn display_board_name(model: &str, debug: bool) -> String {
    let short = short_model(model);
    if debug {
        short
    } else {
        short
            .split(" — ")
            .next()
            .unwrap_or(&short)
            .trim()
            .to_string()
    }
}

pub(crate) fn sim(on: bool) -> String {
    if on {
        t!("app.yes").into_owned()
    } else {
        t!("app.no").into_owned()
    }
}

/// Smallest window the vendor app draws without a warning: below 1280×720 it
/// tells the operator that some panels are cut or scroll.
pub const MIN_WINDOW: (f32, f32) = (1280.0, 720.0);

/// Rail geometry, as numbers rather than pixels read off a screenshot.
#[allow(dead_code)]
pub(crate) const NAV_WIDTH: f32 = 265.0;
#[allow(dead_code)]
pub(crate) const WORDMARK_HEIGHT: f32 = 66.0;
pub(crate) const DEVICE_CARD_HEIGHT: f32 = 200.0;
/// The "selecionado (HID)" line on the dark card: #C8C8C8 on #464646 keeps
/// ≥4.5:1. It used to be #AEAEAE (4.27:1), which failed the normal-text bar.
pub(crate) const DEVICE_DETAIL_INK: Color32 = Color32::from_rgb(0xC8, 0xC8, 0xC8);
#[allow(dead_code)]
pub(crate) const RAIL_BOTTOM_MARGIN: f32 = 12.0;

/// The two strips of the rail, laid out exactly as `nav_panel` reserves them:
/// the navigation list between the plate and the card, and the card at the
/// bottom. `scrolls` says whether the list needs its scrollbar at this height.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RailLayout {
    pub nav: egui::Rect,
    pub card: egui::Rect,
    pub scrolls: bool,
}

#[allow(dead_code)]
pub(crate) fn rail_layout(panel_height: f32) -> RailLayout {
    let card_top = (panel_height - DEVICE_CARD_HEIGHT - RAIL_BOTTOM_MARGIN).max(WORDMARK_HEIGHT);
    let nav_top = WORDMARK_HEIGHT;
    let nav_bottom = card_top.max(nav_top);
    let nav = egui::Rect::from_min_max(egui::pos2(0.0, nav_top), egui::pos2(NAV_WIDTH, nav_bottom));
    let card = egui::Rect::from_min_max(
        egui::pos2(0.0, card_top),
        egui::pos2(NAV_WIDTH, card_top + DEVICE_CARD_HEIGHT),
    );
    let content = Tab::NAV.len() as f32 * widgets::NAV_ITEM_HEIGHT;
    RailLayout {
        nav,
        card,
        scrolls: content > nav.height() + 0.5,
    }
}

/// The two exits of the blocking window-size dialog, in the vendor's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSizeChoice {
    /// Re-measure now; still small keeps the dialog, large enough closes it.
    CheckWindow,
    /// Accept the small window and continue with the advisory.
    StillContinue,
}

impl WindowSizeChoice {
    pub fn label(self) -> String {
        match self {
            WindowSizeChoice::CheckWindow => t!("app.window_check").into_owned(),
            WindowSizeChoice::StillContinue => t!("app.window_continue").into_owned(),
        }
    }
}

/// Re-measure for `Check Window`: `Ok(())` when the window now fits, `Err` with
/// the current size when it does not.
pub fn window_size_check(size: egui::Vec2) -> Result<(), String> {
    if size.x >= MIN_WINDOW.0 && size.y >= MIN_WINDOW.1 {
        Ok(())
    } else {
        Err(t!(
            "app.window_still_small",
            min_w = MIN_WINDOW.0 as u32,
            min_h = MIN_WINDOW.1 as u32,
            w = size.x.max(0.0) as u32,
            h = size.y.max(0.0) as u32
        )
        .into_owned())
    }
}

/// The banner line for a window below [`MIN_WINDOW`], or `None` when the
/// window is large enough.
///
/// It is an *advisory*, matching the vendor's: the text says the operation
/// continues, and nothing in the window is disabled by it.
pub fn window_warning(size: egui::Vec2) -> Option<String> {
    if size.x >= MIN_WINDOW.0 && size.y >= MIN_WINDOW.1 {
        return None;
    }
    Some(
        t!(
            "app.window_warning",
            min_w = MIN_WINDOW.0 as u32,
            min_h = MIN_WINDOW.1 as u32,
            w = size.x.max(0.0) as u32,
            h = size.y.max(0.0) as u32
        )
        .into_owned(),
    )
}

pub(crate) fn plan_frame(plan: &WritePlan) -> String {
    t!(
        "app.profile_key",
        profile = plan.profile + 1,
        slot = plan.slot
    )
    .into_owned()
}

pub(crate) fn royuan_family(key: &str) -> Option<royuan_codec::Family> {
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

/// The profile as the screen numbers it: 1-based, "—" when never read. The
/// frame keeps 0-based indices; only this display layer adds one.
pub(crate) fn profile_label(profile: Option<u8>) -> String {
    match profile {
        Some(profile) => (u16::from(profile) + 1).to_string(),
        None => "—".to_string(),
    }
}

/// The one pair this workspace measured on hardware.
pub(crate) const PROVEN_VENDOR: u16 = 0x3151;

pub(crate) const PROVEN_PRODUCT: u16 = 0x5030;

/// `true` only for the measured HE65 V2 pair; every other board gets the
/// "not measured here" wording.
pub(crate) fn proven_pair(vendor: u16, product: u16) -> bool {
    vendor == PROVEN_VENDOR && product == PROVEN_PRODUCT
}

/// The settings header: a claim about *this* board only when it is the pair
/// the probes ran on.
pub(crate) fn settings_proven_note(vendor: u16, product: u16) -> String {
    if proven_pair(vendor, product) {
        t!("app.proven_this_board").into_owned()
    } else {
        t!("app.proven_elsewhere").into_owned()
    }
}

/// Title and subtitle of the Sobre "proven" card, conditioned on the pair.
pub(crate) fn proven_card_header(vendor: u16, product: u16) -> (String, String) {
    if proven_pair(vendor, product) {
        (
            t!("about.proven.this_board_title").into_owned(),
            t!("about.proven.this_board_subtitle_debug").into_owned(),
        )
    } else {
        (
            t!("about.proven.elsewhere_title").into_owned(),
            t!("about.proven.elsewhere_subtitle").into_owned(),
        )
    }
}

/// Title and subtitle of the Sobre "proven" card with the diagnostic gate
/// applied: off, the board is named without the USB pair.
pub(crate) fn proven_card_header_gated(
    vendor: u16,
    product: u16,
    debug: bool,
) -> (String, String) {
    if debug {
        return proven_card_header(vendor, product);
    }
    if proven_pair(vendor, product) {
        (
            t!("about.proven.this_board_title").into_owned(),
            t!("about.proven.this_board_subtitle").into_owned(),
        )
    } else {
        (
            t!("about.proven.bench_title").into_owned(),
            t!("about.proven.elsewhere_subtitle").into_owned(),
        )
    }
}

/// Catalogue confidence in plain words.
pub(crate) fn confidence_label(confidence: epomaker_registry::Confidence) -> String {
    match confidence {
        epomaker_registry::Confidence::VendorRecord => t!("app.confidence_vendor").into_owned(),
        epomaker_registry::Confidence::ClassInference => t!("app.confidence_class").into_owned(),
        epomaker_registry::Confidence::Unknown => t!("app.confidence_unknown").into_owned(),
    }
}

/// What the native dialog returned: a pick, a cancel, or the dialog itself is
/// missing. The third state must be visible, not a silent no-op.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PickOutcome {
    Picked(String),
    Cancelled,
    Unavailable(String),
}

/// The message shown when zenity is not installed: the text field is the
/// fallback, and it has to say so.
pub(crate) fn picker_unavailable_message(directory: bool) -> String {
    let what = if directory {
        t!("app.picker_dir").into_owned()
    } else {
        t!("app.picker_file").into_owned()
    };
    t!(
        "app.picker_unavailable",
        what = what,
        button = if directory {
            t!("app.picker_list_frames").into_owned()
        } else {
            t!("app.picker_load").into_owned()
        }
    )
    .into_owned()
}

/// Apply a picker result to a text field. Returns `true` only when a path was
/// set, so the caller knows whether to reload.
pub(crate) fn apply_pick(
    path: &mut String,
    error: &mut Option<String>,
    outcome: PickOutcome,
) -> bool {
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
pub(crate) fn native_pick(directory: bool) -> PickOutcome {
    let mut command = std::process::Command::new("zenity");
    command
        .arg("--file-selection")
        .arg(format!("--title={}", t!("app.picker_title").into_owned()));
    if directory {
        command.arg("--directory");
    } else {
        command.arg(format!(
            "--file-filter={} | *.png *.jpg *.jpeg",
            t!("app.picker_images_filter").into_owned()
        ));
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
        magnetic: true,
        interfaces: 0,
        mouse: None,
        screen: None,
        screen_reason: Some(t!("app.demo_screen_reason_none").into_owned().to_string()),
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
        magnetic: false,
        interfaces: 0,
        mouse: Some(MouseInfo {
            sensor: Some("PAW3395".to_string()),
            max_dpi: 40_000,
            min_dpi: 50,
            dpi_step: 50,
            polling_hz: vec![125, 250, 500, 1_000, 2_000, 4_000, 8_000],
            sleep: None,
        }),
        screen: None,
        screen_reason: Some(t!("app.demo_mouse_screen_reason").into_owned()),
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
        magnetic: false,
        interfaces: 0,
        mouse: None,
        screen: Some(device::ScreenInfo {
            kind: "oled".to_string(),
            width: Some(320),
            height: Some(172),
            confidence: epomaker_registry::Confidence::ClassInference,
            source: t!("app.demo_screen_source").into_owned().to_string(),
        }),
        screen_reason: None,
    }
}

/// One dialog per plan kind, all built on the same [`ConfirmView`].
pub(crate) fn confirm_view_slot(plan: &WritePlan) -> ConfirmView {
    ConfirmView::new(
        format!("{} — {}", plan.model, plan_frame(plan)),
        confirm_send_label(plan.dry_run),
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("app.row_profile").into_owned(),
        format!("{}", plan.profile + 1),
    )
    .row(t!("app.row_key").into_owned(), format!("{}", plan.slot))
    .row(t!("app.row_before").into_owned(), plan.before_hex())
    .row(t!("app.row_after").into_owned(), plan.after_hex())
    .frame_caption(t!("app.slot_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("app.slot_hint").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("app.frame_dry_run_note").into_owned())
}

pub(crate) fn confirm_view_macro(plan: &MacroWritePlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        if plan.frames.len() == 1 {
            t!("app.send_pages_one", count = plan.frames.len()).into_owned()
        } else {
            t!("app.send_pages_other", count = plan.frames.len()).into_owned()
        }
    };
    let mut view = ConfirmView::new(
        t!(
            "app.confirm_macro_subtitle",
            model = plan.model,
            slot = plan.slot
        )
        .into_owned(),
        primary,
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("app.row_macro").into_owned(), format!("{}", plan.slot))
    .row(
        t!("app.row_before").into_owned(),
        if plan.before_text.is_empty() {
            t!("app.slot_free").into_owned()
        } else {
            plan.before_text.clone()
        },
    )
    .row(t!("app.row_after").into_owned(), plan.text.clone())
    .row(
        t!("app.row_pages").into_owned(),
        t!(
            "app.macro_pages_row",
            frames = plan.frames.len(),
            bytes = plan.compared_bytes()
        )
        .into_owned(),
    )
    .frame_caption(t!("app.macro_frame_caption", count = plan.frames.len()).into_owned())
    .hint(t!("app.macro_hint").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("app.macro_dry_run_note").into_owned())
    .warning(t!("app.macro_warning").into_owned());
    for (page, hex) in plan.frame_hexes().iter().enumerate() {
        view = view.frame(t!("app.frame_page_line", page = page, hex = hex).into_owned());
    }
    // O fornecedor pede confirmação quando o esquema tem teclas não soltas
    // ("Warning! The recorded scheme has unreleased keys"); o balanço é o
    // mesmo que o backup já exige, aplicado aos bytes deste slot.
    if let Some(warning) = crate::macro_page::balance_warning(&plan.bytes) {
        view = view.note(warning);
    }
    view
}

pub(crate) fn confirm_view_mouse(plan: &MousePlan) -> ConfirmView {
    ConfirmView::new(
        t!(
            "app.confirm_mouse_subtitle",
            model = plan.model,
            field = mouse_field_name_pt(plan.field)
        )
        .into_owned(),
        confirm_send_label(plan.dry_run),
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("app.row_profile").into_owned(),
        format!("{}", plan.profile + 1),
    )
    .row(
        t!("app.row_setting").into_owned(),
        mouse_field_name_pt(plan.field),
    )
    .row(t!("app.row_before").into_owned(), plan.before.label())
    .row(t!("app.row_after").into_owned(), plan.expected.label())
    .frame_caption(t!("app.mouse_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("app.mouse_hint").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("app.frame_dry_run_note").into_owned())
    .warning(t!("app.mouse_warning").into_owned())
}

pub(crate) fn confirm_view_setting(plan: &SettingPlan) -> ConfirmView {
    ConfirmView::new(
        t!(
            "app.confirm_setting_subtitle",
            model = plan.model,
            field = plan.knob.field_name()
        )
        .into_owned(),
        confirm_send_label(plan.dry_run),
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("app.row_family").into_owned(), plan.family.name())
    .row(t!("app.row_setting").into_owned(), plan.knob.label())
    .row(
        t!("app.row_before").into_owned(),
        plan.before
            .as_ref()
            .map(SettingValue::label)
            .unwrap_or_else(|| "—".to_string()),
    )
    .frame_caption(t!("app.mouse_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("app.setting_hint").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("app.frame_dry_run_note").into_owned())
    .warning(t!("app.family_warning").into_owned())
}

/// The batch confirmation for a profile preset: every frame in one dialog.
pub(crate) fn confirm_view_setting_batch(plans: &[SettingPlan]) -> ConfirmView {
    let dry_run = plans.iter().any(|plan| plan.dry_run);
    let first = plans.first();
    let mut view = ConfirmView::new(
        t!(
            "app.confirm_preset_subtitle",
            model = first
                .map(|plan| plan.model.as_str())
                .unwrap_or(&t!("app.row_board").into_owned()),
            count = plans.len()
        )
        .into_owned(),
        if dry_run {
            confirm_send_label(true).to_string()
        } else {
            if plans.len() == 1 {
                t!("app.send_frames_one", count = plans.len()).into_owned()
            } else {
                t!("app.send_frames_other", count = plans.len()).into_owned()
            }
        },
    );
    if let Some(plan) = first {
        view = view
            .row(
                t!("app.row_board").into_owned(),
                format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
            )
            .row(t!("app.row_family").into_owned(), plan.family.name());
    }
    for plan in plans {
        view = view.row(
            plan.knob.field_name(),
            format!(
                "{} → {}",
                plan.before
                    .as_ref()
                    .map(SettingValue::label)
                    .unwrap_or_else(|| "—".to_string()),
                crate::settings::expected_value(&plan.knob).label()
            ),
        );
    }
    view = view.frame_caption(t!("app.batch_frame_caption").into_owned());
    for plan in plans {
        view = view.frame(plan.frame_hex());
    }
    view.hint(t!("app.batch_hint").into_owned())
        .dry_run(dry_run)
        .dry_run_note(t!("app.batch_dry_run_note").into_owned())
        .warning(t!("app.family_warning").into_owned())
}

pub(crate) fn confirm_view_screen(plan: &ScreenPlan) -> ConfirmView {
    let mut view = ConfirmView::new(
        t!(
            "app.confirm_screen_subtitle",
            model = plan.model,
            kind = plan.kind.name_localized()
        )
        .into_owned(),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            if plan.total_pages == 1 {
                t!("app.send_pages_one", count = plan.total_pages).into_owned()
            } else {
                t!("app.send_pages_other", count = plan.total_pages).into_owned()
            }
        },
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("app.row_panel").into_owned(),
        t!(
            "app.screen_panel_layers",
            width = plan.panel.width,
            height = plan.panel.height
        )
        .into_owned(),
    );
    if matches!(
        plan.kind,
        crate::screen::ScreenKind::Image | crate::screen::ScreenKind::Animation
    ) {
        view = view.row(t!("app.row_format").into_owned(), plan.format_label_localized());
    }
    view = view
        .row(t!("app.row_origin").into_owned(), plan.origin.clone())
        .row(
            t!("app.row_frames").into_owned(),
            t!(
                "app.screen_frames_pages",
                frames = plan.frames,
                pages = plan.pages_per_frame
            )
            .into_owned(),
        )
        .row(
            t!("app.row_total").into_owned(),
            t!(
                "app.screen_total_pages",
                count = plan.total_pages,
                unit = if plan.total_pages == 1 {
                    t!("app.screen_page_one").into_owned()
                } else {
                    t!("app.screen_page_other").into_owned()
                }
            )
            .into_owned(),
        );
    if plan.kind == crate::screen::ScreenKind::Animation {
        view = view.row(
            t!("app.row_delay").into_owned(),
            t!("app.screen_delay_ms", ms = plan.delay_ms).into_owned(),
        );
    }
    if plan.total_pages > 1 {
        view = view.row(
            t!("app.row_cadence").into_owned(),
            t!("app.screen_pages_gap", ms = plan.page_gap_ms).into_owned(),
        );
    }
    view = view.frame_caption(if plan.total_pages == 1 {
        t!("app.screen_one_frame_caption").into_owned()
    } else {
        t!("app.screen_many_frames_caption", count = plan.total_pages).into_owned()
    });
    for sample in plan.first.iter().chain(plan.last.iter()) {
        view = view.frame(format!("{}: {}", sample.label, sample.hex));
    }
    let middle = plan.total_pages.saturating_sub(sample_count(plan));
    if middle > 0 {
        view = view.hint(t!("app.screen_middle_pages", middle = middle).into_owned());
    }
    if plan.kind == crate::screen::ScreenKind::Clear {
        view = view.hint(t!("app.screen_clear_hint").into_owned());
    }
    view.dry_run(plan.dry_run)
        .dry_run_note(t!("app.screen_dry_run_note").into_owned())
        .warning(t!("app.screen_warning").into_owned())
}

pub(crate) fn confirm_view_delete(slot: u8, name: &str, had_bytes: usize) -> ConfirmView {
    ConfirmView::new(
        t!("app.confirm_delete_subtitle", slot = slot, name = name).into_owned(),
        t!("app.delete_macro_primary").into_owned(),
    )
    .hint(t!("app.delete_macro_hint", bytes = had_bytes).into_owned())
    .note(t!("app.delete_macro_note").into_owned())
}

pub(crate) fn confirm_view_restore(preview: &RestorePreview, keymap_only: bool) -> ConfirmView {
    let mut view = ConfirmView::new(
        t!(
            "app.confirm_restore_subtitle",
            path = preview.path.display()
        )
        .into_owned(),
        if keymap_only {
            t!("app.restore_keymap_only_primary").into_owned()
        } else {
            t!("app.restore_all_primary").into_owned()
        },
    )
    .row(t!("app.row_family").into_owned(), preview.family.clone())
    .row(t!("app.row_board").into_owned(), preview.model.clone())
    .frame_caption(t!("app.restore_regions_caption").into_owned())
    .warning(t!("app.restore_warning").into_owned());
    for line in preview.writable_regions() {
        view = view.frame(
            t!(
                "app.restore_region_line",
                kind = line.kind,
                status = line.status()
            )
            .into_owned(),
        );
    }
    if let Some(frame_hex) = &preview.first_frame {
        view = view
            .frame_caption(t!("app.restore_first_frame_caption").into_owned())
            .frame(frame_hex.clone());
    }
    view
}

/// The confirmation the "switch to the embedded capture" item opens.
///
/// The capture marker, the USB pair and the HID wording are diagnostics: with
/// the gate off the dialog names the action and the board, nothing more.
pub(crate) fn confirm_view_demo_capture() -> ConfirmView {
    let debug = crate::debug::enabled();
    if debug {
        ConfirmView::new(
            t!("app.demo_capture_debug_title").into_owned(),
            t!("app.switch_to_capture").into_owned(),
        )
        .note(t!("app.demo_capture_debug_note").into_owned())
    } else {
        ConfirmView::new(
            t!("app.demo_capture_title").into_owned(),
            t!("app.switch_to_capture").into_owned(),
        )
        .note(t!("app.demo_capture_confirm_note").into_owned())
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;

#[cfg(test)]
mod shell_tests {
    use super::*;

    #[derive(Clone, Debug)]
    enum Paint {
        Rect {
            rect: egui::Rect,
            fill: Color32,
            stroke: Stroke,
        },
        Text {
            rect: egui::Rect,
            text: String,
            color: Color32,
        },
    }

    fn text_color(text: &egui::epaint::TextShape) -> Color32 {
        if let Some(color) = text.override_text_color {
            return color;
        }
        text.galley
            .job
            .sections
            .last()
            .map(|section| section.format.color)
            .unwrap_or(text.fallback_color)
    }

    fn walk_shapes(shape: &egui::Shape, out: &mut Vec<Paint>) {
        match shape {
            egui::Shape::Rect(rect) => out.push(Paint::Rect {
                rect: rect.rect,
                fill: rect.fill,
                stroke: rect.stroke,
            }),
            egui::Shape::Text(text) => out.push(Paint::Text {
                rect: egui::Rect::from_min_size(text.pos, text.galley.size()),
                text: text.galley.text().to_string(),
                color: text_color(text),
            }),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk_shapes(shape, out);
                }
            }
            _ => {}
        }
    }

    fn paint(ctx: &egui::Context, mut build: impl FnMut(&egui::Context)) -> Vec<Paint> {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 960.0),
        ));
        let mut output = None;
        for _ in 0..2 {
            ctx.begin_pass(input.clone());
            build(ctx);
            output = Some(ctx.end_pass());
        }
        let mut paints = Vec::new();
        for clipped in &output.unwrap().shapes {
            walk_shapes(&clipped.shape, &mut paints);
        }
        paints
    }

    fn texts(paints: &[Paint]) -> Vec<String> {
        paints
            .iter()
            .filter_map(|paint| match paint {
                Paint::Text { text, .. } => Some(text.clone()),
                Paint::Rect { .. } => None,
            })
            .collect()
    }

    fn text_rect(paints: &[Paint], needle: &str) -> Option<egui::Rect> {
        paints.iter().find_map(|paint| match paint {
            Paint::Text { rect, text, .. } if text == needle => Some(*rect),
            _ => None,
        })
    }

    fn text_color_of(paints: &[Paint], needle: &str) -> Option<Color32> {
        paints.iter().find_map(|paint| match paint {
            Paint::Text { text, color, .. } if text == needle => Some(*color),
            _ => None,
        })
    }

    #[test]
    fn the_global_strip_is_painted_on_every_page_but_welcome() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let pages = [
            Tab::Keymap,
            Tab::Macro,
            Tab::Fn,
            Tab::Screen,
            Tab::Recoil,
            Tab::Remap,
            Tab::Mouse,
            Tab::Settings,
            Tab::Backup,
            Tab::LocalSettings,
            Tab::About,
            Tab::Light,
            Tab::Calibration,
            Tab::KeyTest,
            Tab::MouseTest,
        ];
        for tab in pages {
            let mut app = GuiApp::for_test();
            app.selection = Some(Selection::Demo);
            app.welcome_open = false;
            app.tab = tab;
            let paints = paint(&ctx, |ctx| {
                app.nav_panel(ctx);
                app.more_menu(ctx);
                app.show_control_strip(ctx);
            });
            let painted = texts(&paints);
            assert!(
                painted.iter().any(|text| text == "avançado"),
                "{tab:?} não pintou o switch avançado: {painted:?}"
            );
            assert!(
                painted.iter().any(|text| text == "dry-run"),
                "{tab:?} não pintou o switch dry-run: {painted:?}"
            );
        }

        // The welcome splash has no bar at all: only it may omit the strip.
        let mut welcome = GuiApp::for_test();
        welcome.welcome_open = true;
        welcome.tab = Tab::Macro;
        let paints = paint(&ctx, |ctx| welcome.show_control_strip(ctx));
        assert!(
            !texts(&paints).iter().any(|text| text == "avançado"),
            "a tela de boas-vindas não tem barra nem strip"
        );
    }

    /// The strip ends with a real 1 px `p.border` rule, painted at panel width.
    /// The allocation inside [`GuiApp::control_strip`] follows a right-aligned
    /// row and comes out zero-width, so the shell paints the rule at the foot.
    #[test]
    fn the_strip_closes_with_a_one_pixel_border_rule() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.welcome_open = false;
        app.tab = Tab::Macro;
        let paints = paint(&ctx, |ctx| {
            app.nav_panel(ctx);
            app.more_menu(ctx);
            app.show_control_strip(ctx);
        });
        let rule = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Rect { rect, fill, .. }
                    if *fill == theme.palette.border
                        && (rect.height() - 1.0).abs() < 0.6
                        && rect.width() > 600.0 =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("o rule de 1 px p.border não foi pintado no pé do strip");
        assert!(rule.width() > 600.0, "rule estreito demais: {rule:?}");
    }

    /// The dark band under "Mais"/strip was the eframe clear colour showing
    /// through an unpainted panel gap. The clear must be the shell background,
    /// so no #090909/#000 ruler can appear between the strip and the content.
    #[test]
    fn the_window_clear_is_the_shell_background_not_the_eframe_dark() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let theme = Theme::official();
        let ctx = egui::Context::default();
        theme.install(&ctx);
        let style = ctx.style();

        let mut app = GuiApp::for_test();
        app.welcome_open = false;
        let clear = eframe::App::clear_color(&app, &style.visuals);
        assert_eq!(clear, theme.palette.app_bg.to_normalized_gamma_f32());
        let eframe_dark =
            Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32();
        assert_ne!(
            clear, eframe_dark,
            "o clear do eframe ainda vira a faixa #090909 sob o strip"
        );

        // The splash is a dark surface edge to edge; its clear follows it.
        app.welcome_open = true;
        assert_eq!(
            eframe::App::clear_color(&app, &style.visuals),
            theme.palette.surface_inverse.to_normalized_gamma_f32()
        );
    }

    /// In 1440×960 the fixed Settings footer must keep the whole factory-reset
    /// button (border included) above y = 954.
    #[test]
    fn the_settings_factory_reset_button_fits_in_960() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.welcome_open = false;
        app.tab = Tab::Settings;
        let paints = paint(&ctx, |ctx| app.show_bottom_panels(ctx));
        let label = "Restaurar padrões de fábrica";
        let label_rect = text_rect(&paints, label).expect("o rótulo do botão não foi pintado");
        let button = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Rect { rect, fill, .. }
                    if rect.contains(label_rect.center())
                        && rect.height() < 40.0
                        && rect.height() > 10.0
                        && *fill == theme.palette.surface_sunken =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("o fundo do botão não foi encontrado");
        assert!(
            button.bottom() <= 954.0,
            "o botão termina em {:.1} e estoura o limite de 954: {button:?}",
            button.bottom()
        );
        assert!(
            label_rect.bottom() <= button.bottom(),
            "o texto do botão passa da borda: texto {label_rect:?}, botão {button:?}"
        );
        assert!(
            button.top() >= 900.0 && button.bottom() <= 960.0,
            "o botão saiu da janela: {button:?}"
        );
    }

    #[test]
    fn the_selected_hid_line_uses_the_c8_ink_at_four_and_a_half_to_one() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.debug = false;
        let paints = paint(&ctx, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.device_card(ui));
        });
        let ink = text_color_of(&paints, "selecionado (HID)")
            .expect("a linha 'selecionado (HID)' não foi pintada");
        assert_eq!(ink, DEVICE_DETAIL_INK);
        assert_eq!(ink, Color32::from_rgb(0xC8, 0xC8, 0xC8));

        fn channel(value: u8) -> f32 {
            let value = value as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        fn luminance(color: Color32) -> f32 {
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        }
        let ratio = (luminance(ink) + 0.05) / (luminance(theme.palette.surface_inverse) + 0.05);
        assert!(
            ratio >= 4.5,
            "contraste {ratio:.2}:1 abaixo de 4,5:1 sobre #464646"
        );
    }
}
