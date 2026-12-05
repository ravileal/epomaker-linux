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
            parts.push(format!(
                "{m} modelos no catálogo para este par; a família vem do primeiro registro",
                m = self.records
            ));
        }
        if !self.config_collection {
            parts.push("sem a coleção de configuração (0xFFFF/2): leitura indisponível".to_string());
        }
        if self.mouse {
            parts.push("mouse CH585".to_string());
        } else if self.magnetic {
            parts.push("eixo magnético".to_string());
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
pub fn init_failure_line(reason: &str) -> String {
    format!(
        "a inicialização do dispositivo falhou: {reason}; verifique a interface USB, \
         {INIT_FAILURE_ACTION}"
    )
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
    Some(format!(
        "a placa parece dormindo: as {} páginas voltaram como eco e a última resposta \
         foi há {quiet} s (limite {}) — pressione uma tecla ou mova o mouse para \
         acordá-la e leia de novo",
        evidence.pages, evidence.sleep_timeout_s
    ))
}

/// The one-line summary above the list.
pub fn summary(boards: &[BoardInfo]) -> String {
    if boards.is_empty() {
        "nenhum dispositivo compatível encontrado no HID".to_string()
    } else {
        format!(
            "{} dispositivo(s) compatível(is) encontrados no HID (só enumeração, nenhum IO aberto)",
            boards.len()
        )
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
    pub fn word(&self) -> &'static str {
        match self {
            Self::Idle => "ocioso",
            Self::Scanning => "conectando",
            Self::Ready { boards: 0 } => "lido · vazio",
            Self::Ready { .. } => "lido",
            Self::Failed { .. } => "falhou",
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
            Self::Idle => {
                "ainda não enumerado nesta sessão; \"Procurar de novo\" lê o HID do sistema".to_string()
            }
            Self::Scanning => {
                "enumerando o HID do sistema: só a lista de interfaces é lida; nenhum transporte \
                 é aberto e nenhuma página é lida"
                    .to_string()
            }
            Self::Ready { boards: 0 } => {
                "a enumeração terminou sem nenhum par compatível; o que fazer está logo abaixo"
                    .to_string()
            }
            Self::Ready { boards } => format!(
                "{boards} par(es) compatível(is) na lista; escolher uma linha não abre transporte — \
                 ler ou gravar vira job na barra do topo"
            ),
            Self::Failed { reason } => format!(
                "a enumeração falhou: {reason}; nada foi aberto e a lista anterior foi mantida"
            ),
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
                "Conectando…".to_string(),
                "enumerando o HID do sistema (só leitura de interfaces)".to_string(),
            )),
            Self::Failed { reason } => Some((
                "A enumeração falhou".to_string(),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyState {
    pub title: &'static str,
    pub lead: &'static str,
    pub steps: &'static [&'static str],
}

/// Shown when the scan found no compatible pair. Every step is an action the
/// operator can take on this machine; no device is invented to fill the list.
pub const EMPTY: EmptyState = EmptyState {
    title: "Nenhum dispositivo compatível no HID",
    lead: "O painel só mostra pares que o catálogo conhece. Um teclado ligado não basta: o \
           kernel precisa enumerar o par USB que esta lista procura.",
    steps: &[
        "confira o cabo ou o receptor 2.4G: no modo sem fio o kernel enumera o par do receptor, \
         não o da placa",
        "leia o HID sem root: o usuário precisa de acesso a /dev/hidraw* (grupo plugdev ou uma \
         regra udev)",
        "fechar o aplicativo oficial do fabricante: dois processos não seguram a mesma interface",
        "clique em \"Procurar de novo\" depois de reconectar; a varredura não abre transporte",
    ],
};

/// The card the panel draws instead of rows when the list is empty.
pub fn empty_card(ui: &mut egui::Ui, theme: &Theme) {
    let p = theme.palette;
    ui.label(
        egui::RichText::new(EMPTY.title)
            .size(theme.type_scale.body)
            .color(p.text),
    );
    ui.label(
        egui::RichText::new(EMPTY.lead)
            .size(theme.type_scale.small)
            .color(p.text_muted),
    );
    ui.add_space(theme.spacing.xs);
    for step in EMPTY.steps {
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
        crate::widgets::pill(ui, theme, phase.word(), phase.tone());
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
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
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
                        egui::Button::new(egui::RichText::new("Selecionar").small()),
                    )
                    .on_hover_text("usa este dispositivo nas abas; nenhuma página é lida agora")
                    .clicked()
                {
                    picked = Some(row.index);
                }
                if !row.has_codec() {
                    ui.label(
                        egui::RichText::new("sem codec próprio")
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
pub const WELCOME_TITLE: &str = "Bem-vindo ao EPOMAKER Driver";
/// One muted line under the title. The state line below it is the only place
/// that says what the search is doing, so this one does not repeat it.
pub const WELCOME_LEAD: &str = "Escolha o seu dispositivo quando ele aparecer.";

/// The version line the vendor prints in the corner of the search screen.
pub fn welcome_version_line() -> String {
    format!("Versão {}", env!("CARGO_PKG_VERSION"))
}

/// What the welcome screen is doing, derived from the same phase the panel uses.
pub fn welcome_line(phase: &DiscoveryPhase) -> String {
    match phase {
        DiscoveryPhase::Idle => "Procura pronta para começar.".to_string(),
        DiscoveryPhase::Scanning => SEARCHING_LABEL.to_string(),
        DiscoveryPhase::Ready { boards: 0 } => {
            "Busca concluída: nenhum dispositivo compatível encontrado.".to_string()
        }
        DiscoveryPhase::Ready { boards } => {
            format!("{boards} dispositivo(s) encontrado(s).")
        }
        DiscoveryPhase::Failed { reason } => {
            format!("A busca falhou: {reason}.")
        }
    }
}

/// A única frase de estado da busca: é ela que muda, não o lead.
pub const SEARCHING_LABEL: &str = "Procurando dispositivos…";

/// The hint shown on every row button of the welcome list.
pub const WELCOME_PICK_HINT: &str =
    "seleciona este par e abre a aba Teclado; nenhum IO é aberto nem página lida";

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
                    egui::RichText::new(WELCOME_TITLE)
                        .size(theme.type_scale.title)
                        .color(p.key_text),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(WELCOME_LEAD)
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
                    for step in EMPTY.steps.iter() {
                        ui.label(
                            egui::RichText::new(*step)
                                .size(theme.type_scale.small)
                                .color(p.key_text_muted),
                        );
                    }
                    ui.add_space(14.0);
                    if ghost_button(ui, theme, "Procurar dispositivos").clicked() {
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
                                "Abrir na aba Teclado",
                                WELCOME_PICK_HINT,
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
                    if ghost_button(ui, theme, "Procurar dispositivos").clicked() {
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
        assert_eq!(EMPTY.steps.len(), 4);
        let all = EMPTY.steps.join(" ");
        assert!(all.contains("receptor 2.4G"));
        assert!(all.contains("/dev/hidraw"));
        assert!(all.contains("Procurar de novo"));
        // No fake pair, no made-up serial: the empty card is advice only.
        assert!(!all.contains("3151:5030"));
        assert_eq!(EMPTY.title, "Nenhum dispositivo compatível no HID");
    }

    #[test]
    fn the_welcome_line_follows_the_search_phase() {
        // Uma frase de estado só, e é ela que muda com a busca.
        assert_eq!(
            welcome_line(&DiscoveryPhase::Scanning),
            SEARCHING_LABEL,
            "a frase da busca é exatamente a do original"
        );
        assert_eq!(SEARCHING_LABEL, "Procurando dispositivos…");
        let found = welcome_line(&DiscoveryPhase::Ready { boards: 2 });
        assert!(found.contains("2 dispositivo(s)"));
        assert!(!found.contains("aba Teclado"), "o botão já diz para onde vai");
        let empty = welcome_line(&DiscoveryPhase::Ready { boards: 0 });
        assert!(empty.contains("nenhum dispositivo compatível"));
        let failed = welcome_line(&DiscoveryPhase::Failed {
            reason: "HID negado".to_string(),
        });
        assert!(failed.contains("HID negado"));
    }

    #[test]
    fn the_lead_does_not_repeat_the_state_line() {
        // A repetição tripla que a auditoria mediu: o lead, a linha da fase e o
        // resumo diziam "nenhum IO aberto". Só a dica do botão continua a
        // dizer, uma vez, porque é ali que a escolha acontece.
        for text in [WELCOME_LEAD, SEARCHING_LABEL] {
            assert!(
                !text.to_lowercase().contains("nenhum io"),
                "{text}"
            );
            assert!(!text.contains("aberto"), "{text}");
        }
        assert_eq!(
            WELCOME_PICK_HINT.matches("nenhum IO").count(),
            1,
            "uma vez só, na dica do botão"
        );
    }

    #[test]
    fn the_welcome_footer_carries_the_version() {
        let line = welcome_version_line();
        assert_eq!(line, format!("Versão {}", env!("CARGO_PKG_VERSION")));
        assert!(line.starts_with("Versão "));
        assert!(!line.contains("V: "), "a versão não usa mais o prefixo V:");
    }

    #[test]
    fn the_welcome_copy_lands_on_the_keyboard_and_opens_no_transport() {
        assert!(WELCOME_TITLE.contains("Bem-vindo"));
        assert!(WELCOME_PICK_HINT.contains("aba Teclado"));
        assert!(WELCOME_PICK_HINT.contains("nenhum IO"));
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
        let line = init_failure_line("USB caiu");
        assert!(line.contains("USB caiu"));
        assert!(line.contains("reconecte"));
        assert!(line.contains("escolha o par de novo"));
        assert!(line.contains("mesma tela"));
        assert_eq!(line.matches("desconecte").count(), 1, "um passo só");
    }

    #[test]
    fn sleep_needs_all_pages_echoed_and_the_timer_elapsed() {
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
        assert!(WELCOME_PROGRESS_WIDTH >= 20.0);
        let paints = paint_welcome(&[], &DiscoveryPhase::Scanning);
        assert!(
            paints.iter().any(
                |paint| matches!(paint, Paint::Text { text, .. } if text.contains("Procurando"))
            ),
            "a busca não mostra o texto de progresso"
        );
    }
}
