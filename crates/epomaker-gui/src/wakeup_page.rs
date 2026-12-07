//! A dedicated Wakeup screen: the sleep timers the board already stores, the
//! wake gesture the transport allows, and the sleep detection from
//! [`crate::discovery`].
//!
//! The vendor's `唤醒设置` screen is a place to set the idle timers and to
//! explain how a sleeping board wakes. This build has no wire command that
//! wakes a board: the firmware leaves sleep on any key press or mouse movement,
//! which the host cannot synthesize over the HID configuration channel. The
//! screen therefore shows the timers it can read/write elsewhere, states that
//! limit, and offers the same one-step instruction the sleep probe returns.
//! Nothing here sends a frame.

use royuan_codec::read::SleepTime;

use rust_i18n::t;

use crate::theme::Theme;

/// Everything the screen shows, assembled by the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeupView {
    pub sleep: SleepTime,
    pub board: Option<String>,
    /// Seconds since the last page a board answered; `None` in a fresh session.
    pub since_last_answer_s: Option<u64>,
    /// The prompt from `discovery::asleep_prompt`, when a read proved sleep.
    pub asleep_prompt: Option<String>,
}

impl WakeupView {
    pub fn new(sleep: SleepTime, board: Option<String>) -> Self {
        Self {
            sleep,
            board,
            since_last_answer_s: None,
            asleep_prompt: None,
        }
    }
}

/// The four timers in one readable line. The wire stores seconds; the vendor's
/// selector offers minutes, so the line shows both without converting the
/// stored value.
pub fn timers_line(sleep: &SleepTime) -> String {
    let part = |label: &str, seconds: u16| {
        if seconds == 0 {
            t!("wakeup.timers.never_line", label = label).into_owned()
        } else {
            t!(
                "wakeup.timers.value_line",
                label = label,
                seconds = seconds,
                minutes = seconds / 60
            )
            .into_owned()
        }
    };
    [
        part("BT", sleep.time_bt),
        part("2.4G", sleep.time_24),
        part(&t!("wakeup.label.rest_bt").into_owned(), sleep.deep_bt),
        part(&t!("wakeup.label.rest_24g").into_owned(), sleep.deep_24),
    ]
    .join(" · ")
}

/// The wake path this transport actually offers.
pub fn wake_instruction() -> String {
    t!("wakeup.instruction").into_owned()
}

/// What the screen says about the last quiet period.
pub fn quiet_line(view: &WakeupView) -> String {
    match view.asleep_prompt {
        Some(ref prompt) => prompt.clone(),
        None => match view.since_last_answer_s {
            Some(seconds) => t!("wakeup.quiet.since_line", seconds = seconds).into_owned(),
            None => t!("wakeup.quiet.none_line").into_owned(),
        },
    }
}

/// The dedicated window. Returns `true` while it is open.
pub fn window(ctx: &egui::Context, theme: &Theme, open: &mut bool, view: &WakeupView) -> bool {
    if !*open {
        return false;
    }
    let p = theme.palette;
    let mut showing = true;
    let mut close_clicked = false;
    egui::Window::new(t!("wakeup.window_title").into_owned())
        .open(&mut showing)
        .collapsible(false)
        .resizable(false)
        .default_width(560.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(t!("wakeup.heading").into_owned())
                    .size(theme.type_scale.heading)
                    .color(p.text),
            );
            ui.label(
                egui::RichText::new(match &view.board {
                    Some(board) => t!("wakeup.board_line", board = board).into_owned(),
                    None => t!("common.no_board_selected").into_owned(),
                })
                .size(theme.type_scale.small)
                .color(p.text_muted),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(t!("wakeup.sleep_timers_heading").into_owned()).strong(),
            );
            ui.label(
                egui::RichText::new(timers_line(&view.sleep))
                    .monospace()
                    .small()
                    .color(p.text_muted),
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new(t!("wakeup.how_to_wake_heading").into_owned()).strong());
            ui.label(
                egui::RichText::new(wake_instruction())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add_space(6.0);
            let line = quiet_line(view);
            let tone = if view.asleep_prompt.is_some() {
                p.warn
            } else {
                p.text_muted
            };
            ui.label(egui::RichText::new(line).size(theme.type_scale.small).color(tone));
            ui.add_space(6.0);
            if ui.button(t!("overlay.close").into_owned()).clicked() {
                close_clicked = true;
            }
        });
    if close_clicked {
        showing = false;
    }
    *open = showing;
    showing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sleep() -> SleepTime {
        SleepTime {
            time_bt: 600,
            time_24: 300,
            deep_bt: 3600,
            deep_24: 0,
        }
    }

    #[test]
    fn the_timers_line_reads_seconds_and_minutes_without_converting_storage() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let line = timers_line(&sleep());
        assert!(line.contains("BT: 600 s (10 min)"), "{line}");
        assert!(line.contains("2.4G: 300 s (5 min)"), "{line}");
        assert!(line.contains("repouso BT: 3600 s (60 min)"), "{line}");
        assert!(line.contains("repouso 2.4G: nunca"), "{line}");
    }

    #[test]
    fn the_wake_path_is_the_physical_gesture_and_sends_nothing() {
        let text = wake_instruction();
        assert!(text.contains("tecla"));
        assert!(text.contains("não há comando de wake"));
        assert!(text.contains("não envia frame"));
    }

    #[test]
    fn the_quiet_line_follows_the_sleep_probe() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut view = WakeupView::new(sleep(), Some("HE65".to_string()));
        assert!(quiet_line(&view).contains("nenhuma página respondida"));
        view.since_last_answer_s = Some(42);
        assert!(quiet_line(&view).contains("há 42 s"));
        view.asleep_prompt = Some("acorde a placa".to_string());
        assert_eq!(quiet_line(&view), "acorde a placa");
    }
}
