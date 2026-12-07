//! The HID discovery panel: what the session layer already enumerates, in a
//! list the operator can pick from.
//!
//! There is no connection screen. `device::scan` enumerates the HID tree and
//! [`crate::device::resolve`] keeps only pairs the catalogue knows, so the panel
//! is a view over that list: pair, the family the catalogue resolves, how many
//! models share the pair, and one button per row.
//!
//! Refreshing runs enumeration only. Nothing here opens a transport, sends a
//! frame or reads a page — the guard test pins that `device::scan` (the one
//! function the refresh calls) mentions `discovery::enumerate` and never a
//! transport. A device that answers badly shows up as unreadable when a page
//! asks, not at discovery time.

use rust_i18n::t;

use crate::device::BoardInfo;
use crate::theme::Theme;
use crate::widgets::{self, PillTone};

/// Space between a device note and its "Abrir na aba Teclado" action.
pub const WELCOME_DEVICE_GAP: f32 = 16.0;
/// Width of the search progress bar; the old thin spinner arc read as a dash.
pub const WELCOME_PROGRESS_WIDTH: f32 = 220.0;

/// The secondary welcome action: a frame-less button, so "Procurar
/// dispositivos" never competes with the primary "Abrir na aba Teclado".
fn ghost_button(ui: &mut egui::Ui, theme: &Theme, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(theme.type_scale.small)
                .color(theme.palette.key_text_muted),
        )
        .frame(false),
    )
}

/// One row of the discovery list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryRow {
    /// Index into the board list the row came from.
    pub index: usize,
    /// `3151:5030`.
    pub pair: String,
    /// Family label the catalogue resolves (`ROYUAN gen2`).
    pub family: String,
    /// Family slug when a codec path exists (`gen2`), else `None`.
    pub family_key: Option<&'static str>,
    /// First catalogue label of the pair.
    pub model: String,
    /// How many catalogue records share the pair.
    pub records: usize,
    /// The vendor configuration collection is present.
    pub config_collection: bool,
    /// The catalogue marks the pair as a magnetic-axis board.
    pub magnetic: bool,
    /// The pair resolves as a CH585 mouse.
    pub mouse: bool,
}

impl DiscoveryRow {
    /// `3151:5030 · ROYUAN gen2`.
    pub fn title(&self) -> String {
        format!("{} · {}", self.pair, self.family)
    }

    /// The honest second line: shared pairs say so instead of pretending the
    /// first catalogue row is "the" board.
    pub fn note(&self) -> String {
        let mut parts = vec![self.model.clone()];
        if self.records > 1 {
            parts.push(t!("discovery.row.shared_models", m = self.records).into_owned());
        }
        if !self.config_collection {
            parts.push(t!("discovery.row.no_config_collection").into_owned());
        }
        if self.mouse {
            parts.push(t!("discovery.row.mouse_ch585").into_owned());
        } else if self.magnetic {
            parts.push(t!("discovery.row.magnetic_axis").into_owned());
        }
        parts.join(" · ")
    }

    /// The family is one a codec in this workspace drives.
    pub fn has_codec(&self) -> bool {
        matches!(
            self.family_key,
            Some("gen2" | "yc500" | "ch585" | "via" | "ruilianwei")
        )
    }

    /// Selecting this row is useful: the pair resolved to a catalogue record.
    /// A pair without a codec stays selectable, because the tabs that read the
    /// catalogue (Sobre, Backup) still work; the row says who can be driven.
    pub fn selectable(&self) -> bool {
        true
    }
}

/// Build the panel's rows from the boards the session layer resolved.
pub fn rows(boards: &[BoardInfo]) -> Vec<DiscoveryRow> {
    boards
        .iter()
        .enumerate()
        .map(|(index, board)| DiscoveryRow {
            index,
            pair: board.usb(),
            family: board.family.clone(),
            family_key: board.family_key,
            model: board.model.clone(),
            records: board.records,
            config_collection: board.config_collection,
            magnetic: board.magnetic,
            mouse: board.is_mouse(),
        })
        .collect()
}

/// The vendor's recovery sentence for a device whose initialization failed.
///
/// The original asks for four things in one paragraph (check the USB link,
/// unplug, reconnect, and pick the pairing again). The panel turns it into one
/// actionable line so the operator does not have to leave the failure screen:
/// reconnect the cable/receiver and pick the pair again in the same list.
pub const INIT_FAILURE_ACTION: &str =
    "desconecte e reconecte o cabo (ou o receptor 2.4G) e escolha o par de novo na \
     lista — a releitura e o reparo começam nesta mesma tela";

/// One line for an initialization failure, with the reason and the recovery.
pub fn init_failure_action() -> String {
    t!("discovery.init_failure_action").into_owned()
}

pub fn init_failure_line(reason: &str) -> String {
    t!(
        "discovery.init_failure_line",
        reason = reason,
        action = init_failure_action()
    )
    .into_owned()
}

/// What the last read observed and how long the board had been quiet.
///
/// Sleep is never guessed from one empty page: the probe only calls a board
/// asleep when **every** page came back as an echo (the transport answered
/// nothing), the board had answered before, and the quiet period already
/// passed the sleep timer configured for the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepEvidence {
    /// Pages the read asked for.
    pub pages: u8,
    /// Pages that carried board data.
    pub answered_pages: u8,
    /// Pages that came back as the request echoed.
    pub echoed_pages: u8,
    /// Seconds since the last page this session actually read; `None` when no
    /// board answered yet (then sleep cannot be distinguished from a board
    /// that never worked).
    pub since_last_answer_s: Option<u64>,
    /// Sleep timeout the link is configured with, in seconds.
    pub sleep_timeout_s: u64,
}

/// The wake prompt, or `None` when the evidence does not prove sleep.
pub fn asleep_prompt(evidence: SleepEvidence) -> Option<String> {
    if evidence.pages == 0
        || evidence.answered_pages != 0
        || evidence.echoed_pages != evidence.pages
    {
        return None;
    }
    let quiet = evidence.since_last_answer_s?;
    if quiet < evidence.sleep_timeout_s {
        return None;
    }
    Some(
        t!(
            "discovery.asleep_prompt",
            pages = evidence.pages,
            quiet = quiet,
            limit = evidence.sleep_timeout_s
        )
        .into_owned(),
    )
}

/// The one-line summary above the list.
pub fn summary(boards: &[BoardInfo]) -> String {
    if boards.is_empty() {
        t!("discovery.summary_none").into_owned()
    } else {
        t!("discovery.summary_count", count = boards.len()).into_owned()
    }
}

/// Where the discovery panel is right now: idle, enumerating, done or refused.
///
/// This is *only* the enumeration/connection state the panel drives with the
/// existing `Job` — it is not a transport handshake, because discovery never
/// opens one. Reading a page or writing a slot still shows up as a job in the
/// top bar; the panel says so instead of pretending to be connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryPhase {
    /// Nothing was enumerated yet in this session.
    Idle,
    /// `device::scan` is running on the worker.
    Scanning,
    /// The last scan answered with this many compatible boards.
    Ready { boards: usize },
    /// The scan itself failed (no HID access, sysfs refused, …).
    Failed { reason: String },
}

impl DiscoveryPhase {
    /// The phase right after a synchronous scan at startup.
    pub fn from_boards(boards: &[BoardInfo]) -> Self {
        Self::Ready {
            boards: boards.len(),
        }
    }

    /// Short word for the pill: `conectando`, `lido`, `falhou`, `ocioso`.
    pub fn word(&self) -> String {
        match self {
            Self::Idle => t!("discovery.phase.idle").into_owned(),
            Self::Scanning => t!("discovery.phase.connecting").into_owned(),
            Self::Ready { boards: 0 } => t!("discovery.phase.read_empty").into_owned(),
            Self::Ready { .. } => t!("discovery.phase.read").into_owned(),
            Self::Failed { .. } => t!("discovery.phase.failed").into_owned(),
        }
    }

    pub fn tone(&self) -> PillTone {
        match self {
            Self::Idle => PillTone::Muted,
            Self::Scanning => PillTone::Info,
            Self::Ready { boards: 0 } => PillTone::Warn,
            Self::Ready { .. } => PillTone::Ok,
            Self::Failed { .. } => PillTone::Danger,
        }
    }

    /// The line under the pill: what happened and what the panel is waiting for.
    pub fn line(&self) -> String {
        match self {
            Self::Idle => t!("discovery.phase.idle_line").into_owned(),
            Self::Scanning => t!("discovery.phase.scanning_line").into_owned().to_string(),
            Self::Ready { boards: 0 } => t!("discovery.phase.ready_empty_line")
                .into_owned()
                .to_string(),
            Self::Ready { boards } => {
                t!("discovery.phase.ready_line", boards = boards).into_owned()
            }
            Self::Failed { reason } => {
                t!("discovery.phase.failed_line", reason = reason).into_owned()
            }
        }
    }

    /// True while the panel covers the list with its own state.
    pub fn covers_list(&self) -> bool {
        matches!(self, Self::Scanning | Self::Failed { .. })
    }

    /// Title and detail the overlay paints over the list area.
    pub fn overlay_text(&self) -> Option<(String, String)> {
        match self {
            Self::Scanning => Some((
                t!("discovery.overlay_connecting").into_owned(),
                t!("discovery.overlay_connecting_detail").into_owned(),
            )),
            Self::Failed { reason } => Some((
                t!("discovery.overlay_failed").into_owned(),
                init_failure_line(reason),
            )),
            _ => None,
        }
    }

    /// Whether the list underneath should be hidden (the overlay owns the area).
    pub fn hides_rows(&self) -> bool {
        self.covers_list()
    }
}

/// The panel's own empty state: what is missing, and what the operator can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyState {
    pub title: String,
    pub lead: String,
    pub steps: Vec<String>,
}

/// Shown when the scan found no compatible pair. Every step is an action the
/// operator can take on this machine; no device is invented to fill the list.
pub fn empty_state() -> EmptyState {
    EmptyState {
        title: t!("discovery.empty.title").into_owned(),
        lead: t!("discovery.empty.lead").into_owned(),
        steps: [
            "discovery.empty.step_cable",
            "discovery.empty.step_root",
            "discovery.empty.step_vendor_app",
            "discovery.empty.step_retry",
        ]
        .iter()
        .map(|key| t!(*key).into_owned())
        .collect(),
    }
}

/// The card the panel draws instead of rows when the list is empty.
pub fn empty_card(ui: &mut egui::Ui, theme: &Theme) {
    let p = theme.palette;
    let empty = empty_state();
    ui.label(
        egui::RichText::new(empty.title)
            .size(theme.type_scale.body)
            .color(p.text),
    );
    ui.label(
        egui::RichText::new(empty.lead)
            .size(theme.type_scale.small)
            .color(p.text_muted),
    );
    ui.add_space(theme.spacing.xs);
    for step in &empty.steps {
        ui.label(
            egui::RichText::new(format!("• {step}"))
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
    }
}

/// Draw the status pill and its line. Always visible, so the panel never leaves
/// the operator guessing whether the last enumeration worked.
pub fn status(ui: &mut egui::Ui, theme: &Theme, phase: &DiscoveryPhase) {
    ui.horizontal_wrapped(|ui| {
        crate::widgets::pill(ui, theme, &phase.word(), phase.tone());
        ui.label(
            egui::RichText::new(phase.line())
                .size(theme.type_scale.micro)
                .color(theme.palette.text_muted),
        );
    });
}

/// Cover the list area with the panel's own state (connecting / failed).
pub fn overlay(ui: &mut egui::Ui, theme: &Theme, phase: &DiscoveryPhase) {
    let Some((title, detail)) = phase.overlay_text() else {
        return;
    };
    let p = theme.palette;
    let rect = ui.available_rect_before_wrap();
    let height = rect.height().max(72.0);
    let rect = egui::Rect::from_min_size(rect.min, egui::Vec2::new(rect.width(), height));
    ui.allocate_rect(rect, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(0), p.surface);
    painter.text(
        rect.center() - egui::Vec2::new(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::new(theme.type_scale.body, egui::FontFamily::Proportional),
        p.text,
    );
    painter.text(
        rect.center() + egui::Vec2::new(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        detail,
        egui::FontId::new(theme.type_scale.micro, egui::FontFamily::Proportional),
        p.text_muted,
    );
    if matches!(phase, DiscoveryPhase::Scanning) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(120));
    }
}

/// Draw the list. Returns the index of a row whose button was clicked.
pub fn panel(
    ui: &mut egui::Ui,
    theme: &Theme,
    boards: &[BoardInfo],
    phase: &DiscoveryPhase,
) -> Option<usize> {
    let p = theme.palette;
    status(ui, theme, phase);
    ui.separator();
    if phase.hides_rows() {
        overlay(ui, theme, phase);
        return None;
    }
    if boards.is_empty() && phase != &DiscoveryPhase::Idle {
        empty_card(ui, theme);
        return None;
    }
    if boards.is_empty() {
        ui.label(
            egui::RichText::new(summary(boards))
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        return None;
    }
    let mut picked = None;
    for row in rows(boards) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(row.title())
                        .size(theme.type_scale.body)
                        .color(p.text),
                );
                ui.label(
                    egui::RichText::new(row.note())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        row.selectable(),
                        egui::Button::new(
                            egui::RichText::new(t!("discovery.select").into_owned()).small(),
                        ),
                    )
                    .on_hover_text(t!("discovery.select_hint").into_owned())
                    .clicked()
                {
                    picked = Some(row.index);
                }
                if !row.has_codec() {
                    ui.label(
                        egui::RichText::new(t!("discovery.no_codec").into_owned())
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                    );
                }
            });
        });
        ui.separator();
    }
    picked
}

// ---------------------------------------------------------------------------
// Welcome / first screen
//
// The official app opens on a welcome page that searches for devices, then
// lists what it found. This is the same information the discovery panel shows,
// reused as the first screen: the scan only enumerates interfaces, picking a
// row selects it and lands on the Keyboard tab, and nothing here opens a
// transport or reads a page.

/// Big title of the welcome screen.
pub fn welcome_title() -> String {
    t!("welcome.title").into_owned()
}
/// One muted line under the title. The state line below it is the only place
/// that says what the search is doing, so this one does not repeat it.
pub fn welcome_lead() -> String {
    t!("welcome.lead").into_owned()
}

/// The version line the vendor prints in the corner of the search screen.
pub fn welcome_version_line() -> String {
    t!("welcome.version", version = env!("CARGO_PKG_VERSION")).into_owned()
}

/// What the welcome screen is doing, derived from the same phase the panel uses.
pub fn welcome_line(phase: &DiscoveryPhase) -> String {
    match phase {
        DiscoveryPhase::Idle => t!("welcome.line_idle").into_owned(),
        DiscoveryPhase::Scanning => searching_label(),
        DiscoveryPhase::Ready { boards: 0 } => t!("welcome.line_ready_empty").into_owned(),
        DiscoveryPhase::Ready { boards } => t!("welcome.line_found", boards = boards).into_owned(),
        DiscoveryPhase::Failed { reason } => {
            t!("welcome.line_failed", reason = reason).into_owned()
        }
    }
}

/// A única frase de estado da busca: é ela que muda, não o lead.
pub fn searching_label() -> String {
    t!("welcome.searching").into_owned()
}

/// The hint shown on every row button of the welcome list.
pub fn welcome_pick_hint() -> String {
    t!("welcome.pick_hint").into_owned()
}

/// What the welcome overlay asks the shell to do. It is an action, not a
/// connection: `Pick` selects a row, `Refresh` runs the enumeration again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WelcomeAction {
    Pick(usize),
    Refresh,
}

/// Draw the welcome/first screen as the vendor's splash: the whole window is
/// one dark surface, the logo and the spinner sit in the middle, and the list
/// of what the HID enumerated only appears once the search finished. The
/// version sits in the bottom-right corner, exactly where `00-welcome-searching`
/// prints `V: 3.2.31`. It never opens a transport.
pub fn welcome_panel(
    ui: &mut egui::Ui,
    theme: &Theme,
    boards: &[BoardInfo],
    phase: &DiscoveryPhase,
) -> Option<WelcomeAction> {
    let p = theme.palette;
    let mut action = None;
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::ZERO, p.surface_inverse);
    let searching = matches!(phase, DiscoveryPhase::Scanning | DiscoveryPhase::Idle);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(56.0, 40.0))),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(760.0);
                ui.add_space((rect.height() * 0.16).max(36.0));
                // The wordmark is the logo: the crate ships no bitmap, so the
                // product name in the brand face is what "logo" means here.
                ui.label(
                    egui::RichText::new("EPOMAKER")
                        .font(egui::FontId::new(
                            theme.type_scale.device,
                            egui::FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.accent),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(welcome_title())
                        .size(theme.type_scale.title)
                        .color(p.key_text),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(welcome_lead())
                        .size(theme.type_scale.small)
                        .color(p.key_text_muted),
                );
                ui.add_space(28.0);
                if searching {
                    ui.add(
                        egui::ProgressBar::new(0.5)
                            .desired_width(WELCOME_PROGRESS_WIDTH)
                            .animate(true),
                    );
                    ui.add_space(10.0);
                }
                ui.label(
                    egui::RichText::new(welcome_line(phase))
                        .size(theme.type_scale.body)
                        .color(p.key_text),
                );
                ui.add_space(18.0);
                if !searching && phase.hides_rows() {
                    let reason = phase.line();
                    ui.label(
                        egui::RichText::new(reason)
                            .size(theme.type_scale.small)
                            .color(p.key_text_muted),
                    );
                    return;
                }
                if searching {
                    return;
                }
                if boards.is_empty() {
                    for step in empty_state().steps.iter() {
                        ui.label(
                            egui::RichText::new(step.clone())
                                .size(theme.type_scale.small)
                                .color(p.key_text_muted),
                        );
                    }
                    ui.add_space(14.0);
                    if ghost_button(ui, theme, &t!("welcome.search_devices").into_owned()).clicked()
                    {
                        action = Some(WelcomeAction::Refresh);
                    }
                    return;
                }
                for row in rows(boards) {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(row.title())
                                    .size(theme.type_scale.body)
                                    .color(p.key_text),
                            );
                            ui.label(
                                egui::RichText::new(row.note())
                                    .size(theme.type_scale.micro)
                                    .color(p.key_text_muted),
                            );
                        });
                    });
                    // The note and the action are separate lines with a real gap:
                    // the button used to sit 4 px from the note, on the same row.
                    ui.add_space(WELCOME_DEVICE_GAP);
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(ui.available_width(), 30.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if widgets::primary_button_enabled(
                                ui,
                                theme,
                                row.selectable(),
                                &t!("welcome.open_keyboard").into_owned(),
                                &welcome_pick_hint(),
                            )
                            .clicked()
                            {
                                action = Some(WelcomeAction::Pick(row.index));
                            }
                        },
                    );
                    ui.add_space(12.0);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ghost_button(ui, theme, &t!("welcome.search_devices").into_owned()).clicked()
                    {
                        action = Some(WelcomeAction::Refresh);
                    }
                });
            });
            // Version in the corner: the vendor prints it there on the search
            // screen, and it is the only version a first launch can show.
            ui.painter().text(
                rect.right_bottom() - egui::vec2(18.0, 12.0),
                egui::Align2::RIGHT_BOTTOM,
                welcome_version_line(),
                egui::FontId::monospace(theme.type_scale.micro),
                p.key_text_muted,
            );
        },
    );
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_hid::discovery::Interface;

    fn iface(vid: u16, pid: u16, page: u16, usage: u16) -> Interface {
        Interface {
            vendor_id: vid,
            product_id: pid,
            interface_number: 2,
            usage_page: page,
            usage,
            product: Some("HE65 V2".to_string()),
        }
    }

    #[test]
    fn rows_carry_pair_family_and_the_shared_model_count() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let interfaces = vec![
            iface(0x3151, 0x5030, 0x0001, 0x06),
            iface(0x3151, 0x5030, 0xFFFF, 0x02),
        ];
        let boards = crate::device::resolve(&interfaces);
        let rows = rows(&boards);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.pair, "3151:5030");
        assert_eq!(row.family, "ROYUAN gen2");
        assert_eq!(row.family_key, Some("gen2"));
        assert!(row.config_collection);
        assert!(row.selectable());
        // The shared pair is spelled out; it is not collapsed to one model.
        assert!(row.records > 1);
        assert!(row.note().contains("modelos no catálogo"));
        assert!(summary(&boards).contains("nenhum IO aberto"));
        assert_eq!(
            summary(&[]),
            "nenhum dispositivo compatível encontrado no HID"
        );
    }

    #[test]
    fn the_refresh_path_enumerates_and_never_opens_a_transport() {
        // `device::scan` is the only thing the panel's refresh calls. Pinning
        // its source keeps a future edit from opening a transport at discovery
        // time.
        let source = include_str!("device.rs");
        assert!(source.contains("discovery::enumerate"));
        assert!(!source.contains("Transport::open"));
        assert!(!source.contains("send("));
    }

    #[test]
    fn the_phase_names_connecting_loaded_and_failed() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let scanning = DiscoveryPhase::Scanning;
        assert_eq!(scanning.word(), "conectando");
        assert!(scanning.covers_list());
        let (title, detail) = scanning.overlay_text().expect("overlay enquanto enumera");
        assert!(title.contains("Conectando"));
        assert!(detail.contains("nenhum transporte") || detail.contains("só leitura"));

        let ready = DiscoveryPhase::Ready { boards: 2 };
        assert_eq!(ready.word(), "lido");
        assert!(!ready.covers_list());
        assert!(ready.line().contains("job na barra"));

        let empty = DiscoveryPhase::Ready { boards: 0 };
        assert_eq!(empty.word(), "lido · vazio");
        assert!(empty.line().contains("sem nenhum par compatível"));

        let failed = DiscoveryPhase::Failed {
            reason: "permissão negada em /dev/hidraw0".to_string(),
        };
        assert_eq!(failed.word(), "falhou");
        let (title, detail) = failed.overlay_text().expect("overlay de falha");
        assert!(title.contains("falhou"));
        assert!(detail.contains("permissão negada"));

        assert_eq!(DiscoveryPhase::Idle.word(), "ocioso");
        assert!(DiscoveryPhase::Idle.overlay_text().is_none());
    }

    #[test]
    fn the_empty_state_says_what_to_do_without_inventing_a_device() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let empty = empty_state();
        assert_eq!(empty.steps.len(), 4);
        let all = empty.steps.join(" ");
        assert!(all.contains("receptor 2.4G"));
        assert!(all.contains("/dev/hidraw"));
        assert!(all.contains("Procurar de novo"));
        // No fake pair, no made-up serial: the empty card is advice only.
        assert!(!all.contains("3151:5030"));
        assert_eq!(empty.title, "Nenhum dispositivo compatível no HID");
    }

    #[test]
    fn the_welcome_line_follows_the_search_phase() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // Uma frase de estado só, e é ela que muda com a busca.
        assert_eq!(
            welcome_line(&DiscoveryPhase::Scanning),
            searching_label(),
            "a frase da busca é exatamente a do original"
        );
        assert_eq!(searching_label(), "Procurando dispositivos…");
        let found = welcome_line(&DiscoveryPhase::Ready { boards: 2 });
        assert!(found.contains("2 dispositivo(s)"));
        assert!(
            !found.contains("aba Teclado"),
            "o botão já diz para onde vai"
        );
        let empty = welcome_line(&DiscoveryPhase::Ready { boards: 0 });
        assert!(empty.contains("nenhum dispositivo compatível"));
        let failed = welcome_line(&DiscoveryPhase::Failed {
            reason: "HID negado".to_string(),
        });
        assert!(failed.contains("HID negado"));
    }

    #[test]
    fn the_lead_does_not_repeat_the_state_line() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // A repetição tripla que a auditoria mediu: o lead, a linha da fase e o
        // resumo diziam "nenhum IO aberto". Só a dica do botão continua a
        // dizer, uma vez, porque é ali que a escolha acontece.
        for text in [welcome_lead(), searching_label()] {
            assert!(!text.to_lowercase().contains("nenhum io"), "{text}");
            assert!(!text.contains("aberto"), "{text}");
        }
        assert_eq!(
            welcome_pick_hint().matches("nenhum IO").count(),
            1,
            "uma vez só, na dica do botão"
        );
    }

    #[test]
    fn the_welcome_footer_carries_the_version() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let line = welcome_version_line();
        assert_eq!(line, format!("Versão {}", env!("CARGO_PKG_VERSION")));
        assert!(line.starts_with("Versão "));
        assert!(!line.contains("V: "), "a versão não usa mais o prefixo V:");
    }

    #[test]
    fn the_welcome_copy_lands_on_the_keyboard_and_opens_no_transport() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(welcome_title().contains("Bem-vindo"));
        assert!(welcome_pick_hint().contains("aba Teclado"));
        assert!(welcome_pick_hint().contains("nenhum IO"));
        // The whole module only reads the enumerated board list: the welcome
        // path cannot open a transport or send a frame.
        let source = include_str!("discovery.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(!source.contains("Transport::open"));
        assert!(!source.contains("send("));
    }

    #[test]
    fn init_failure_line_reconnects_and_repairs_on_the_same_screen() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let line = init_failure_line("USB caiu");
        assert!(line.contains("USB caiu"));
        assert!(line.contains("reconecte"));
        assert!(line.contains("escolha o par de novo"));
        assert!(line.contains("mesma tela"));
        assert_eq!(line.matches("desconecte").count(), 1, "um passo só");
    }

    #[test]
    fn sleep_needs_all_pages_echoed_and_the_timer_elapsed() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let asleep = SleepEvidence {
            pages: 8,
            answered_pages: 0,
            echoed_pages: 8,
            since_last_answer_s: Some(900),
            sleep_timeout_s: 600,
        };
        let prompt = asleep_prompt(asleep).expect("dormindo");
        assert!(prompt.contains("pressione uma tecla"));
        assert!(prompt.contains("900 s"));

        assert!(
            asleep_prompt(SleepEvidence {
                since_last_answer_s: Some(120),
                ..asleep
            })
            .is_none(),
            "antes do timer não é sono"
        );
        assert!(
            asleep_prompt(SleepEvidence {
                answered_pages: 1,
                ..asleep
            })
            .is_none(),
            "uma página respondida basta"
        );
        assert!(
            asleep_prompt(SleepEvidence {
                echoed_pages: 7,
                ..asleep
            })
            .is_none(),
            "eco parcial não prova sono"
        );
        assert!(
            asleep_prompt(SleepEvidence {
                since_last_answer_s: None,
                ..asleep
            })
            .is_none(),
            "sem resposta anterior não há sono"
        );
    }

    // ------------------------------------------------------- welcome layout
    #[derive(Clone, Debug)]
    enum Paint {
        Rect {
            rect: egui::Rect,
            fill: egui::Color32,
        },
        Text {
            rect: egui::Rect,
            text: String,
            color: egui::Color32,
        },
    }

    fn walk_paint(shape: &egui::Shape, out: &mut Vec<Paint>) {
        match shape {
            egui::Shape::Rect(rect) => out.push(Paint::Rect {
                rect: rect.rect,
                fill: rect.fill,
            }),
            egui::Shape::Text(text) => {
                let color = text.override_text_color.unwrap_or_else(|| {
                    text.galley
                        .job
                        .sections
                        .last()
                        .map(|section| section.format.color)
                        .unwrap_or(text.fallback_color)
                });
                out.push(Paint::Text {
                    rect: egui::Rect::from_min_size(text.pos, text.galley.size()),
                    text: text.galley.text().to_string(),
                    color,
                });
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk_paint(shape, out);
                }
            }
            _ => {}
        }
    }

    fn paint_welcome(boards: &[BoardInfo], phase: &DiscoveryPhase) -> Vec<Paint> {
        use egui::{CentralPanel, RawInput};
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut input = RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 960.0),
        ));
        let mut output = None;
        for _ in 0..2 {
            ctx.begin_pass(input.clone());
            CentralPanel::default().show(&ctx, |ui| {
                let _ = welcome_panel(ui, &theme, boards, phase);
            });
            output = Some(ctx.end_pass());
        }
        let mut paints = Vec::new();
        for clipped in &output.unwrap().shapes {
            walk_paint(&clipped.shape, &mut paints);
        }
        paints
    }

    fn welcome_boards() -> Vec<BoardInfo> {
        let interfaces = vec![iface(0x3151, 0x5030, 0x0001, 0x06)];
        crate::device::resolve(&interfaces)
    }

    #[test]
    fn a_nota_do_dispositivo_fica_a_16_px_do_botao_primario() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let boards = welcome_boards();
        let note = rows(&boards)[0].note();
        let paints = paint_welcome(&boards, &DiscoveryPhase::Ready { boards: 1 });
        let note_rect = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { rect, text, .. } if *text == note => Some(*rect),
                _ => None,
            })
            .expect("a nota do dispositivo não foi pintada");
        let open_rect = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { rect, text, .. } if text == "Abrir na aba Teclado" => Some(*rect),
                _ => None,
            })
            .expect("Abrir na aba Teclado não foi pintado");
        let gap = open_rect.top() - note_rect.bottom();
        assert!(
            gap >= 12.0,
            "o vão entre a nota e o botão é {gap:.1} px (mínimo 12)"
        );

        // The action is a real primary button (accent fill); the refresh is a
        // frame-less ghost, so it has no accent or sunken box of its own.
        let theme = Theme::official();
        let accent = theme.palette.accent;
        assert!(
            paints.iter().any(|paint| match paint {
                Paint::Rect { rect, fill } => *fill == accent && rect.contains(open_rect.center()),
                _ => false,
            }),
            "Abrir na aba Teclado não usa o accent do primary_button"
        );
        let open_color = paints.iter().find_map(|paint| match paint {
            Paint::Text { rect, text, color } if text == "Abrir na aba Teclado" => {
                Some((*rect, *color))
            }
            _ => None,
        });
        let (open_text_rect, open_color) = open_color.unwrap();
        assert_eq!(open_color, egui::Color32::BLACK);

        let refresh = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { rect, text, .. } if text == "Procurar dispositivos" => Some(*rect),
                _ => None,
            })
            .expect("Procurar dispositivos não foi pintado");
        assert!(
            !paints.iter().any(|paint| match paint {
                Paint::Rect { rect, fill } if rect.contains(refresh.center()) => {
                    *fill == accent || *fill == theme.palette.surface_sunken
                }
                _ => false,
            }),
            "Procurar dispositivos ganhou moldura de botão primário"
        );
        assert!(open_text_rect.height() > 0.0);
    }

    #[test]
    fn o_indicador_de_busca_tem_pelo_menos_20_px_e_texto() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(WELCOME_PROGRESS_WIDTH >= 20.0);
        let paints = paint_welcome(&[], &DiscoveryPhase::Scanning);
        assert!(
            paints.iter().any(
                |paint| matches!(paint, Paint::Text { text, .. } if text.contains("Procurando"))
            ),
            "a busca não mostra o texto de progresso"
        );
    }
    /// Every key migrated in i18n slice 2 batch A (specs 18/19), pinned
    /// against the three `welcome.*.yml` fragments by the parity test below.
    const WELCOME_BATCH_KEYS: &[&str] = &[
        "discovery.row.shared_models",
        "discovery.row.no_config_collection",
        "discovery.row.mouse_ch585",
        "discovery.row.magnetic_axis",
        "discovery.init_failure_action",
        "discovery.init_failure_line",
        "discovery.asleep_prompt",
        "discovery.summary_none",
        "discovery.summary_count",
        "discovery.phase.idle",
        "discovery.phase.connecting",
        "discovery.phase.read_empty",
        "discovery.phase.read",
        "discovery.phase.failed",
        "discovery.phase.idle_line",
        "discovery.phase.scanning_line",
        "discovery.phase.ready_empty_line",
        "discovery.phase.ready_line",
        "discovery.phase.failed_line",
        "discovery.overlay_connecting",
        "discovery.overlay_connecting_detail",
        "discovery.overlay_failed",
        "discovery.empty.title",
        "discovery.empty.lead",
        "discovery.empty.step_cable",
        "discovery.empty.step_root",
        "discovery.empty.step_vendor_app",
        "discovery.empty.step_retry",
        "discovery.select",
        "discovery.select_hint",
        "discovery.no_codec",
        "welcome.title",
        "welcome.lead",
        "welcome.version",
        "welcome.line_idle",
        "welcome.line_ready_empty",
        "welcome.line_found",
        "welcome.line_failed",
        "welcome.searching",
        "welcome.pick_hint",
        "welcome.search_devices",
        "welcome.open_keyboard",
        "sysmenu.tray_absent",
        "sysmenu.preview_states_absent",
        "sysmenu.notify_absent",
        "sysmenu.factory_reset_refused_debug",
        "sysmenu.factory_reset_refused",
        "sysmenu.safe_reset_path_debug",
        "sysmenu.safe_reset_path",
        "sysmenu.error_create_dir",
        "sysmenu.error_write",
        "sysmenu.error_remove",
        "sysmenu.desktop_name",
        "sysmenu.desktop_comment",
        "sysmenu.no_autostart_dir",
        "sysmenu.autostart_started",
        "sysmenu.autostart_removed",
        "sysmenu.error_current_exe",
        "sysmenu.more",
        "sysmenu.more_hint",
        "sysmenu.diagnostic",
        "sysmenu.diagnostic_hint",
        "sysmenu.save_scheme",
        "sysmenu.save_scheme_hint",
        "sysmenu.import_export",
        "sysmenu.import_export_hint",
        "sysmenu.mouse_hint",
        "sysmenu.pointer",
        "sysmenu.pointer_hint",
        "sysmenu.performance",
        "sysmenu.performance_hint",
        "sysmenu.discovery",
        "sysmenu.discovery_hint",
        "sysmenu.system",
        "sysmenu.minimize_on_close",
        "sysmenu.minimize_hint",
        "sysmenu.autostart",
        "sysmenu.autostart_write_hint",
        "sysmenu.autostart_no_dir",
        "sysmenu.notifications",
        "sysmenu.factory_reset_button",
        "sysmenu.factory_reset_hint",
        "sysmenu.save_error",
        "sysmenu.quit",
        "confirm.bytes_empty",
        "confirm.bytes_list",
        "confirm.bytes_truncated",
        "confirm.send_simulate",
        "confirm.send_frame",
        "confirm.title",
        "confirm.dry_run_note_default",
        "overlay.warning",
        "overlay.close",
        "notice.domain.keymap",
        "notice.domain.macro",
        "notice.domain.fn_layer",
        "notice.domain.light",
        "notice.domain.sled",
        "notice.domain.power_save",
        "notice.domain.wireless",
        "notice.domain.magnetic_keys",
        "notice.domain.mouse_magnetic",
        "notice.domain.mouse_calibration",
        "notice.domain.calibration",
        "notice.domain.screen",
        "notice.domain.recoil",
        "notice.domain.remap",
        "notice.domain.mouse",
        "notice.domain.settings",
        "notice.domain.backup",
        "notice.code.advanced_off",
        "notice.code.busy",
        "notice.code.layer",
        "notice.code.unsupported",
        "notice.code.invalid_value",
        "notice.code.transport",
        "notice.code.read_back",
        "notice.code.no_read_back",
        "notice.code.file",
        "notice.code.canceled",
        "notice.wait.connecting",
        "notice.wait.initializing",
        "notice.wait.reading_config",
        "notice.wait.transferring",
        "notice.wait.loading",
        "notice.wait.working",
        "notice.wait_detail.connecting",
        "notice.wait_detail.initializing",
        "notice.wait_detail.reading_config",
        "notice.wait_detail.transferring",
        "notice.wait_detail.loading",
        "notice.wait_detail.working",
        "notice.waiting",
        "notice.waiting_detail",
        "notice.landed",
        "notice.landed_detail",
        "notice.diverged",
        "notice.unconfirmed",
        "notice.refused",
        "notice.io_failed",
        "notice.canceled",
        "notice.no_frame_sent",
        "notice.simulated_frames",
        "notice.simulated",
        "notice.saved",
        "notice.deleted",
        "notice.restored_ok",
        "notice.restored_partial",
        "notice.sent_one",
        "notice.sent_other",
        "session.page_echo",
        "session.readback_echo",
        "session.keymap_echo",
        "session.snapkey_unconfirmed",
        "session.key_readback_echo",
        "session.wireless_status_echo",
        "session.macro_page_error",
        "session.macro_name",
        "session.macro_skipped",
        "session.macro_reread_error",
        "session.macro_reread_echo",
        "session.fn_family",
        "session.fn_page_error",
        "session.fn_all_echoed",
        "session.fn_some_echoed",
        "session.mouse_press_out_of_range",
        "session.sled_read_note",
        "session.sled_echo",
        "session.sled_text",
        "session.sled_dazzle",
        "session.sled_fixed",
        "session.error_open_hid",
        "session.perkey_read_note",
        "session.perkey_before_write",
        "session.perkey_after_write",
        "session.bytes_count",
        "session.bytes_diff",
        "session.power_save_echo_85",
        "session.power_save_echo_86",
        "session.power_on",
        "session.power_off",
        "session.magnet_page_error",
        "session.magnet_page_echo",
        "session.region_supported",
        "session.region_unsupported_reason",
        "session.region_unsupported",
        "session.pre_restore_failed",
        "session.pre_restore_create_failed",
        "session.pre_restore_write_failed",
        "session.backup_other_board",
        "session.backup_other_family",
        "session.button_map_echo",
        "session.recoil_page_echo",
        "session.recoil_gun_error",
        "session.magnet_stream_note",
        "session.magnet_mode_ok",
        "session.magnet_mode_mismatch",
        "events.boards_found",
        "events.discovery_failed",
        "events.profile_read",
        "events.read_failed",
        "events.key_confirmed",
        "events.key_value",
        "events.describe_reason",
        "events.macros_read",
        "events.macros_read_failed",
        "events.bytes_compared",
        "events.byte_value",
        "events.fn_read_ok",
        "events.fn_no_answer",
        "events.fn_read_failed",
        "events.mouse_read_summary",
        "events.mouse_read_failed",
        "events.field_now",
        "events.field_value",
        "events.mouse_magnetic_read",
        "events.mouse_magnetic_failed",
        "events.magnetic_9f_matches",
        "events.calibration_assembled",
        "events.calibration_no_readback",
        "events.settings_read_summary",
        "events.settings_read_failed",
        "events.preset_field_mismatch",
        "events.preset_checked",
        "events.sleep_read",
        "events.sleep_read_failed",
        "events.sleep_now",
        "events.channel_seconds",
        "events.perkey_read_failed",
        "events.perkey_plan_assembled",
        "events.perkey_sent_no_readback",
        "events.sled_read_failed",
        "events.sled_plan_assembled",
        "events.sled_sent_no_readback",
        "events.power_on",
        "events.power_off",
        "events.power_save_readonly_suffix",
        "events.power_save_read",
        "events.power_save_read_failed",
        "events.power_save_plan_assembled",
        "events.power_save_sent_no_readback",
        "events.magnetic_read_none",
        "events.magnetic_read_ok",
        "events.magnetic_read_failed",
        "events.magnetic_block_matches",
        "events.travel_read_none",
        "events.travel_read_ok",
        "events.travel_read_failed",
        "events.travel_sent_no_confirm",
        "events.failed_colon",
        "events.kboption_read_ok",
        "events.kboption_no_block",
        "events.kboption_read_failed",
        "events.mode_returns",
        "events.mode_value",
        "events.stream_no_readback",
        "events.remap_read_ok",
        "events.buttons_read_failed",
        "events.other_function",
        "events.wireless_slot_read",
        "events.slot_read_failed",
        "events.wireless_status_no_name",
        "events.wireless_status_read",
        "events.wireless_status_failed",
        "events.key_now_loads",
        "events.key_plan_assembled",
        "events.recoil_read_ok",
        "events.recoil_read_refused",
        "events.recoil_read_failed",
        "events.recoil_written",
        "events.gun_plan_assembled",
        "events.gun_value",
        "events.screen_decoded",
        "events.screen_animation_planned",
        "events.backup_regions_noun",
        "events.backup_path_summary",
        "events.restore_plan_read",
        "events.backup_unreadable",
        "events.regions_skipped",
        "events.no_region_skipped",
        "events.restore_failed",
        "events.worker_enum_no_answer",
        "events.worker_no_answer",
        "events.worker_no_answer_label",
        "app.restore_note",
        "app.screen_simulated",
        "app.screen_elapsed",
        "app.screen_no_confirm",
        "app.boards_found_keymap_not_read",
        "app.fn_fixture_note",
        "app.notify_title",
        "app.demo_capture_note",
        "app.demo_local_loaded",
        "app.mouse_demo_note",
        "app.mouse_demo_loaded",
        "app.screen_demo_loaded",
        "app.screen_demo_loaded_debug",
        "app.welcome_picked",
        "app.dry_run",
        "app.factory_reset_restore_defaults",
        "app.factory_reset_decided_note",
        "app.factory_reset_dialog_title",
        "app.refused_by_decision",
        "app.nothing_written",
        "app.restore_key_button",
        "app.presets_schemes_button",
        "app.factory_reset_shortcuts_note",
        "app.restore_key_note",
        "app.presets_note",
        "app.exit_without_saving_title",
        "app.exit_without_saving_body",
        "app.discard_and_exit",
        "app.keep_editing",
        "app.job_busy",
        "app.cancel_requested",
        "app.job_not_cancellable",
        "app.job_searching_boards",
        "app.advanced_tip",
        "app.board_removed",
        "app.demo_capture_label",
        "app.demo_mouse_label",
        "app.demo_screen_label",
        "app.no_device",
        "app.device_heading",
        "app.no_known_board",
        "app.demo_capture_option",
        "app.demo_mouse_option",
        "app.mode_heading",
        "app.mode_usb_demo_debug",
        "app.mode_usb_demo",
        "app.mode_usb_wired",
        "app.mode_24g_unverified",
        "app.mode_bt_unverified",
        "app.model_profiles",
        "app.nav_mouse_only",
        "app.nav_calibration_only",
        "app.nav_keyboard_only",
        "app.device_connected_debug",
        "app.device_selected_debug",
        "app.discovery_title",
        "app.search_again",
        "app.discovery_refresh_hint",
        "app.wait_current_job",
        "app.page_subtitle.keymap",
        "app.page_subtitle.macro",
        "app.page_subtitle.key_test",
        "app.page_subtitle.mouse_test",
        "app.page_subtitle.fn",
        "app.page_subtitle.light",
        "app.page_subtitle.mouse",
        "app.page_subtitle.recoil",
        "app.page_subtitle.remap",
        "app.page_subtitle.calibration",
        "app.page_subtitle.settings",
        "app.page_subtitle.screen",
        "app.page_subtitle.backup",
        "app.page_subtitle.local_settings",
        "app.page_subtitle.about",
        "app.unverified_hardware",
        "app.advanced_on",
        "app.restore_unverified",
        "app.confirm_canceled",
        "app.demo_capture_selected_note",
        "app.demo_local_loaded_dry",
        "app.window_fits_note",
        "app.window_small_accepted",
        "app.window_small_title",
        "app.window_small_body",
        "app.yes",
        "app.no",
        "app.window_check",
        "app.window_continue",
        "app.window_still_small",
        "app.window_warning",
        "app.profile_key",
        "app.proven_this_board",
        "app.proven_elsewhere",
        "app.confidence_vendor",
        "app.confidence_class",
        "app.confidence_unknown",
        "app.picker_dir",
        "app.picker_file",
        "app.picker_list_frames",
        "app.picker_load",
        "app.picker_unavailable",
        "app.picker_title",
        "app.picker_images_filter",
        "app.demo_screen_reason_none",
        "app.demo_mouse_screen_reason",
        "app.demo_screen_source",
        "app.row_board",
        "app.row_profile",
        "app.row_key",
        "app.row_before",
        "app.row_after",
        "app.row_macro",
        "app.row_pages",
        "app.row_setting",
        "app.row_family",
        "app.row_panel",
        "app.row_format",
        "app.row_origin",
        "app.row_frames",
        "app.row_total",
        "app.row_delay",
        "app.row_cadence",
        "app.slot_frame_caption",
        "app.slot_hint",
        "app.frame_dry_run_note",
        "app.confirm_macro_subtitle",
        "app.slot_free",
        "app.macro_frame_caption",
        "app.macro_hint",
        "app.macro_dry_run_note",
        "app.macro_warning",
        "app.frame_page_line",
        "app.send_pages_one",
        "app.send_pages_other",
        "app.send_frames_one",
        "app.send_frames_other",
        "app.macro_pages_row",
        "app.confirm_mouse_subtitle",
        "app.confirm_setting_subtitle",
        "app.mouse_frame_caption",
        "app.mouse_hint",
        "app.mouse_warning",
        "app.setting_hint",
        "app.family_warning",
        "app.confirm_preset_subtitle",
        "app.batch_frame_caption",
        "app.batch_hint",
        "app.batch_dry_run_note",
        "app.confirm_screen_subtitle",
        "app.screen_panel_layers",
        "app.screen_frames_pages",
        "app.screen_total_pages",
        "app.screen_page_one",
        "app.screen_page_other",
        "app.screen_delay_ms",
        "app.screen_pages_gap",
        "app.screen_many_frames_caption",
        "app.screen_one_frame_caption",
        "app.screen_middle_pages",
        "app.screen_clear_hint",
        "app.screen_dry_run_note",
        "app.screen_warning",
        "app.confirm_delete_subtitle",
        "app.delete_macro_primary",
        "app.delete_macro_hint",
        "app.delete_macro_note",
        "app.confirm_restore_subtitle",
        "app.restore_keymap_only_primary",
        "app.restore_all_primary",
        "app.restore_regions_caption",
        "app.restore_warning",
        "app.restore_region_line",
        "app.restore_first_frame_caption",
        "app.demo_capture_debug_title",
        "app.switch_to_capture",
        "app.demo_capture_debug_note",
        "app.demo_capture_title",
        "app.demo_capture_confirm_note",
    ];

    fn fragment_keys(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && key != "_version")
            .collect()
    }

    #[test]
    fn welcome_batch_keys_resolve_in_all_three_locales_without_moving_the_global_locale() {
        crate::i18n::prime_backend();
        use rust_i18n::t;

        let pt = fragment_keys(include_str!("../locales/welcome.pt-BR.yml"));
        let en = fragment_keys(include_str!("../locales/welcome.en.yml"));
        let es = fragment_keys(include_str!("../locales/welcome.es-ES.yml"));
        assert_eq!(pt, en, "welcome.en.yml diverge de welcome.pt-BR.yml");
        assert_eq!(pt, es, "welcome.es-ES.yml diverge de welcome.pt-BR.yml");
        assert_eq!(
            pt, WELCOME_BATCH_KEYS,
            "WELCOME_BATCH_KEYS diverge dos fragmentos welcome.*.yml"
        );

        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in WELCOME_BATCH_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty() || value.as_ref() == *key || direct.map_or(true, str::is_empty)
                {
                    missing.push(format!("{}:{}", locale.as_str(), key));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote A sem tradução nos 3 locales: {missing:?}"
        );
    }
}
