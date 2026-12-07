//! The single confirmation dialog.
//!
//! Every write path builds the same [`Confirmed`] token: a [`ConfirmView`]
//! with the exact rows and frames the operator is about to accept, plus the
//! [`ConfirmAction`] to run if they do. There is one modal, one primary button
//! and one `pending` slot on the shell — no screen keeps its own `pending_*`
//! plan.

use egui::{Align2, Color32, Order, RichText, Sense, Vec2};
use rust_i18n::t;

use crate::app::{ConfirmAction, GuiApp};
use crate::widgets;

/// The modal scrim: a full-screen dark `Area` in front of the page that eats
/// every click which is not on the dialog itself. Each modal draws it before
/// its own window, and the window is raised to [`Order::Foreground`] too, so
/// it paints after (above) the scrim.
pub fn scrim(ctx: &egui::Context, id: &str) -> egui::Response {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new(("modal-scrim", id)))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .fade_in(false)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::ZERO,
                Color32::from_black_alpha(90),
            );
            response
        })
        .inner
}

/// A piece of text the dialog shows, with the emphasis it needs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ConfirmView {
    /// Title line under "Confirmar escrita": model and the exact field.
    pub subtitle: String,
    /// Two-column rows ("antes", "depois", "placa", …).
    pub rows: Vec<(String, String)>,
    /// Optional caption above the monospace frame list.
    pub frame_caption: Option<String>,
    /// Monospace lines (the exact 64-byte frames).
    pub frames: Vec<String>,
    /// One muted hint under the frames (timings, read-back).
    pub hint: Option<String>,
    /// The unverified-path warning, shown in the danger colour.
    pub warning: Option<String>,
    /// A softer note, shown in the warn colour (e.g. delete semantics).
    pub note: Option<String>,
    /// A dry-run plan must say so, and must never offer "Enviar".
    pub dry_run: bool,
    /// The exact dry-run sentence this plan used before the dialog was unified.
    pub dry_run_note: Option<String>,
    /// Primary button label.
    pub primary: String,
}

impl ConfirmView {
    pub fn new(subtitle: impl Into<String>, primary: impl Into<String>) -> Self {
        Self {
            subtitle: subtitle.into(),
            primary: primary.into(),
            ..Self::default()
        }
    }

    pub fn row(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.rows.push((key.into(), value.into()));
        self
    }

    pub fn frame_caption(mut self, caption: impl Into<String>) -> Self {
        self.frame_caption = Some(caption.into());
        self
    }

    pub fn frame(mut self, line: impl Into<String>) -> Self {
        self.frames.push(line.into());
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn warning(mut self, warning: impl Into<String>) -> Self {
        self.warning = Some(warning.into());
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn dry_run_note(mut self, note: impl Into<String>) -> Self {
        self.dry_run_note = Some(note.into());
        self
    }
}

/// A plan the operator accepted, with everything the dialog showed. The only
/// way to reach an `execute_*` path is through one of these.
#[derive(Clone, Debug)]
pub struct Confirmed<T> {
    action: T,
    view: ConfirmView,
}

impl<T> Confirmed<T> {
    pub fn new(action: T, view: ConfirmView) -> Self {
        Self { action, view }
    }

    pub fn action(&self) -> &T {
        &self.action
    }

    /// The plan itself, under the name the execute paths use.
    pub fn plan(&self) -> &T {
        &self.action
    }

    pub fn view(&self) -> &ConfirmView {
        &self.view
    }
}

/// One line for any byte payload in the generic modal: the exact length and a
/// bounded hex preview. The first and last byte are always visible, so a long
/// 512-byte Fn image still says what it starts and ends with instead of
/// flooding the dialog.
pub fn bytes_summary(bytes: &[u8]) -> String {
    const HEAD: usize = 8;
    const TAIL: usize = 4;
    if bytes.is_empty() {
        return t!("confirm.bytes_empty").into_owned();
    }
    let hex = |slice: &[u8]| {
        slice
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    if bytes.len() <= HEAD + TAIL {
        return t!("confirm.bytes_list", count = bytes.len(), hex = hex(bytes)).into_owned();
    }
    let omitted = bytes.len() - HEAD - TAIL;
    t!(
        "confirm.bytes_truncated",
        count = bytes.len(),
        head = hex(&bytes[..HEAD]),
        omitted = omitted,
        tail = hex(&bytes[bytes.len() - TAIL..])
    )
    .into_owned()
}

impl ConfirmView {
    /// A two-column row whose value is a byte payload through
    /// [`bytes_summary`] — the generic modal's byte utility.
    pub fn bytes_row(self, key: impl Into<String>, bytes: &[u8]) -> Self {
        self.row(key, bytes_summary(bytes))
    }
}

/// The primary button label. A dry-run plan must never offer "Enviar".
pub fn confirm_send_label(dry_run: bool) -> String {
    if dry_run {
        t!("confirm.send_simulate").into_owned()
    } else {
        t!("confirm.send_frame").into_owned()
    }
}

/// Whether a dialog row is a diagnostic (USB ids, keycode hex, opcode labels)
/// rather than a value the operator needs before confirming. With the gate off
/// these rows are not drawn, so the clean dialog states what changes without
/// showing frames.
fn diagnostic_row(key: &str, value: &str) -> bool {
    const KEYS: &[&str] = &[
        "board", "placa", "opcode", "comando", "frame", "slot", "bytes", "tamanho", "origem",
    ];
    let key = key.trim().to_ascii_lowercase();
    // The origin row's label comes from the current locale (`app.row_origin`
    // in app.rs), so the filter matches that localized prefix instead of
    // only the pt-BR word — `origin`/`origen` are diagnostic rows too.
    let origin_label = t!("app.row_origin").to_ascii_lowercase();
    if key == origin_label || key.starts_with(&format!("{origin_label} ")) {
        return true;
    }
    if KEYS
        .iter()
        .any(|diagnostic| key == *diagnostic || key.starts_with(&format!("{diagnostic} ")))
    {
        return true;
    }
    looks_like_hex(value)
}

/// A value that is nothing but two-digit hex groups (`00 00 2c 00`). A keycode
/// or a frame is exactly that; a sentence never is.
fn looks_like_hex(value: &str) -> bool {
    let tokens: Vec<&str> = value
        .split([' ', ',', '·', '-'])
        .filter(|token| !token.is_empty())
        .collect();
    tokens.len() >= 2
        && tokens
            .iter()
            .all(|token| token.len() == 2 && token.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Draw the one dialog and dispatch the one action it can produce.
pub fn show(app: &mut GuiApp, ctx: &egui::Context) {
    let Some(confirm) = app.confirm.clone() else {
        return;
    };
    let view = confirm.view();
    let theme = app.theme;
    let p = theme.palette;
    let debug = crate::debug::enabled();
    let mut action: Option<ConfirmAction> = None;

    scrim(ctx, "confirmar-escrita");

    egui::Window::new(t!("confirm.title").into_owned())
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(true)
        .default_width(620.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let subtitle = if debug {
                view.subtitle.clone()
            } else {
                view.subtitle.replace(" — captura real", "")
            };
            ui.label(RichText::new(subtitle).small().color(p.text_muted));
            ui.add_space(6.0);
            let rows: Vec<&(String, String)> = view
                .rows
                .iter()
                .filter(|(key, value)| debug || !diagnostic_row(key, value))
                .collect();
            if !rows.is_empty() {
                egui::Grid::new("confirma-escrita")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for (key, value) in rows {
                            ui.label(key);
                            ui.label(value);
                            ui.end_row();
                        }
                    });
            }
            if debug && !view.frames.is_empty() {
                ui.add_space(6.0);
                if let Some(caption) = &view.frame_caption {
                    ui.label(RichText::new(caption).small());
                }
                if view.frames.len() <= 8 {
                    for line in &view.frames {
                        ui.label(RichText::new(line).monospace().small());
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for line in &view.frames {
                                ui.label(RichText::new(line).monospace().small());
                            }
                        });
                }
            }
            if let Some(hint) = &view.hint {
                if debug {
                    ui.label(RichText::new(hint).small().color(p.text_muted));
                }
            }
            if view.dry_run && debug {
                let note = view
                    .dry_run_note
                    .clone()
                    .unwrap_or_else(|| t!("confirm.dry_run_note_default").into_owned());
                ui.label(RichText::new(note).strong().color(p.accent_text));
            }
            if let Some(note) = &view.note {
                ui.label(RichText::new(note).small().color(p.warn));
            }
            if let Some(warning) = &view.warning {
                ui.label(RichText::new(warning).strong().color(p.danger));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, &theme, &view.primary).clicked() {
                    action = Some(confirm.action().clone());
                }
                if ui.button(t!("common.cancel").into_owned()).clicked() {
                    action = Some(ConfirmAction::Cancel);
                }
            });
        });

    if let Some(action) = action {
        app.confirm = None;
        app.apply_confirm(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_summary_states_the_exact_length_and_both_ends() {
        assert_eq!(bytes_summary(&[]), "0 byte(s)");
        assert_eq!(
            bytes_summary(&[0x0a, 0x01, 0x00, 0x00]),
            "4 byte(s) · 0a 01 00 00"
        );

        let mut image = vec![0u8; 512];
        image[0] = 0xaa;
        image[511] = 0xbb;
        let line = bytes_summary(&image);
        assert!(line.starts_with("512 byte(s)"), "{line}");
        assert!(line.contains("aa 00 00"), "{line}");
        assert!(line.contains("+500 byte(s)"), "{line}");
        assert!(line.ends_with("00 00 00 bb"), "{line}");
    }

    #[test]
    fn the_generic_modal_has_a_byte_row() {
        let view = ConfirmView::new("esquema Fn", "Salvar").bytes_row("imagem", &[1, 2, 3]);
        assert_eq!(
            view.rows,
            vec![("imagem".to_string(), "3 byte(s) · 01 02 03".to_string())]
        );
    }

    #[test]
    fn the_clean_dialog_drops_ids_keycodes_and_frames() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // Rows the clean dialog keeps: the value the operator is changing.
        assert!(!diagnostic_row("perfil", "1"));
        assert!(!diagnostic_row("tecla", "41"));
        assert!(!diagnostic_row("região", "identity"));
        assert!(!diagnostic_row("função", "forward"));
        // The origin row is diagnostic under its localized label in every
        // locale the selector offers (app.row_origin at the call site).
        for (locale, label) in [
            (crate::i18n::Locale::PtBr, "origem"),
            (crate::i18n::Locale::En, "origin"),
            (crate::i18n::Locale::EsEs, "origen"),
        ] {
            crate::i18n::set(locale);
            assert!(diagnostic_row(label, "captura"), "{label}");
        }
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // Rows it drops: the board pair, the slot's hex, an opcode label.
        assert!(diagnostic_row("placa", "3151:5030"));
        assert!(diagnostic_row("antes", "00 00 2c 00"));
        assert!(diagnostic_row("depois", "00 00 3a 00"));
        assert!(diagnostic_row("comando", "SET_LEDPARAM (0x07)"));
        assert!(diagnostic_row("frame", "0a 00 29 00 00 01 cb 00"));
        // A sentence that merely contains a hex word is not a payload.
        assert!(!looks_like_hex("tema claro 0x28"));
        assert!(looks_like_hex("AC AA AA 55 55"));
    }

    // ------------------------------------------------------------- scrim

    fn scrim_rects(ctx: &egui::Context) -> Vec<egui::Rect> {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        ));
        let mut output = None;
        for _ in 0..2 {
            ctx.begin_pass(input.clone());
            scrim(ctx, "teste");
            output = Some(ctx.end_pass());
        }
        fn walk(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Rect(rect) if rect.fill.a() == 90 => out.push(rect.rect),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut rects = Vec::new();
        for clipped in &output.unwrap().shapes {
            walk(&clipped.shape, &mut rects);
        }
        rects
    }

    #[test]
    fn the_scrim_covers_the_whole_screen() {
        let ctx = egui::Context::default();
        let rects = scrim_rects(&ctx);
        assert_eq!(rects.len(), 1, "o scrim precisa de um retângulo só");
        assert_eq!(
            rects[0],
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
            "o scrim não cobre ctx.screen_rect()"
        );
    }

    /// A click on a widget behind the dialog must not reach it. The control
    /// run (same frames, no scrim) proves the harness delivers the click.
    fn clicks_with(scrim_on: bool) -> usize {
        let ctx = egui::Context::default();
        let pos = egui::pos2(200.0, 160.0);
        let mut clicks = 0;
        let base = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        for frame in 0..4 {
            let mut input = base.clone();
            input.events = match frame {
                2 => vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                3 => vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
                _ => Vec::new(),
            };
            ctx.begin_pass(input);
            egui::CentralPanel::default().show(&ctx, |ui| {
                let response = ui.put(
                    egui::Rect::from_min_size(egui::pos2(150.0, 130.0), egui::vec2(100.0, 60.0)),
                    egui::Button::new("alvo"),
                );
                if response.clicked() {
                    clicks += 1;
                }
            });
            if scrim_on {
                scrim(&ctx, "teste");
            }
            let _ = ctx.end_pass();
        }
        clicks
    }

    #[test]
    fn a_click_behind_the_scrim_does_not_reach_the_page() {
        let without = clicks_with(false);
        assert_eq!(without, 1, "sem scrim o clique de controle precisa chegar");
        let with = clicks_with(true);
        assert_eq!(with, 0, "o scrim não consumiu o clique de trás");
    }
}
