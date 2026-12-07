//! The keyboard test screen: the board's own keyboard drawn on screen, lit by
//! the raw evdev event of each key, plus the three counters the vendor app
//! shows (APM, tested keys, total actions).
//!
//! Read-only by construction: the page owns a [`RawTestPage`], which opens the
//! node `O_RDONLY` and carries no plan, no gate and no frame. The empty state
//! names exactly what is missing instead of showing a fake key. The counters
//! are derived from the same events the table shows — clearing the log resets
//! them.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;
use crate::inputstats;
use crate::perkey_layer;
use crate::rawinput::{self, InputKind};
use crate::rawtest_page::{RawTestContext, RawTestPage};

/// Código evdev de cada tecla desenhada do HE65 V2: o desenho acende pela
/// posição física que o kernel reporta, não pelo que a tecla faz no mapa.
///
/// A tecla Fn não aparece: ela é resolvida no firmware do teclado e não chega
/// como evento `EV_KEY`, então não há código para acender.
pub const EVDEV_SLOTS: &[(u16, u8)] = &[
    // Linha dos números
    (1, 1),
    (2, 7),
    (3, 13),
    (4, 19),
    (5, 25),
    (6, 31),
    (7, 37),
    (8, 43),
    (9, 49),
    (10, 55),
    (11, 61),
    (12, 67),
    (13, 73),
    (14, 79),
    // Fileira Q
    (15, 2),
    (16, 8),
    (17, 14),
    (18, 20),
    (19, 26),
    (20, 32),
    (21, 38),
    (22, 44),
    (23, 50),
    (24, 56),
    (25, 62),
    (26, 68),
    (27, 74),
    (43, 80),
    (111, 86),
    // Fileira A
    (58, 3),
    (30, 9),
    (31, 15),
    (32, 21),
    (33, 27),
    (34, 33),
    (35, 39),
    (36, 45),
    (37, 51),
    (38, 57),
    (39, 63),
    (40, 69),
    (28, 81),
    (104, 87),
    // Fileira Z
    (42, 4),
    (44, 16),
    (45, 22),
    (46, 28),
    (47, 34),
    (48, 40),
    (49, 46),
    (50, 52),
    (51, 58),
    (52, 64),
    (53, 70),
    (54, 76),
    (103, 82),
    (109, 88),
    // Barra de espaço
    (29, 5),
    (125, 11),
    (56, 17),
    (57, 41),
    (100, 65),
    (105, 77),
    (108, 83),
    (106, 89),
];

/// O slot desenhado que um código evdev acende.
pub fn slot_for_code(code: u16) -> Option<u8> {
    EVDEV_SLOTS
        .iter()
        .find(|(candidate, _)| *candidate == code)
        .map(|(_, slot)| *slot)
}

/// O código evdev de um slot desenhado.
pub fn code_for_slot(slot: u8) -> Option<u16> {
    EVDEV_SLOTS
        .iter()
        .find(|(_, candidate)| *candidate == slot)
        .map(|(code, _)| *code)
}

/// `(offset, width)` of the keyboard drawing inside an available card width:
/// the drawing keeps its 900 px ceiling and is centred, instead of hugging the
/// left edge of a 1128 px card.
pub(crate) fn centered_keyboard_width(available: f32) -> (f32, f32) {
    let width = available.min(900.0).max(1.0);
    ((available - width).max(0.0) * 0.5, width)
}

pub(crate) struct KeyTestPage {
    pub(crate) page: RawTestPage,
    /// O nó da placa já foi escolhido e a escuta já começou sozinha.
    auto_started: bool,
}

impl Default for KeyTestPage {
    fn default() -> Self {
        let mut page = RawTestPage::new(InputKind::Keyboard);
        // A faixa de leitura abre a página, acima do teclado, como no teste de
        // mouse; o corpo compartilhado não repete a mesma linha.
        page.badges_hoisted = true;
        Self {
            page,
            auto_started: false,
        }
    }
}

impl KeyTestPage {
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let intro = t!("keytest.intro").into_owned();
        // Abrir a página é o pedido para testar: escolhe o nó da placa e começa
        // a escutar sem exigir dois cliques antes do primeiro evento.
        self.auto_listen(ctx);
        // Os badges de leitura abrem a página, na mesma ordem do teste de mouse.
        self.page.badges(ui, &ctx.theme);
        ui.add_space(ctx.theme.spacing.sm);
        self.keyboard_card(ui, ctx);
        // As três métricas do fornecedor vêm logo abaixo do teclado: são o que
        // a tela responde, e ficam visíveis sem rolar.
        self.counters(ui, ctx);
        self.page
            .ui(ui, ctx, &intro, &t!("keytest.listen_button").into_owned());
    }

    /// Escolhe o primeiro nó da placa e começa a escutar, uma vez por página.
    fn auto_listen(&mut self, ctx: &RawTestContext) {
        if self.auto_started || ctx.demo || !ctx.has_board {
            return;
        }
        if !self.page.panel.scanned {
            self.page.panel.scan(ctx.vendor, ctx.product);
        }
        if self.page.panel.nodes.is_empty() || self.page.panel.is_listening() {
            return;
        }
        if self.page.panel.selected.is_none() {
            self.page.panel.selected = Some(self.page.panel.nodes[0].path.clone());
        }
        if self.page.panel.start().is_ok() {
            self.auto_started = true;
        }
    }

    /// Códigos com o último evento em "pressionada".
    fn pressed_codes(&self) -> Vec<u16> {
        let mut pressed: Vec<u16> = Vec::new();
        for event in &self.page.panel.events {
            if event.relative {
                continue;
            }
            match event.value {
                1 | 2 => {
                    if !pressed.contains(&event.code) {
                        pressed.push(event.code);
                    }
                }
                0 => pressed.retain(|code| *code != event.code),
                _ => {}
            }
        }
        pressed
    }

    /// Códigos já pressionados nesta sessão.
    fn tested_codes(&self) -> Vec<u16> {
        let mut tested: Vec<u16> = Vec::new();
        for event in &self.page.panel.events {
            if !event.relative && event.value == 1 && !tested.contains(&event.code) {
                tested.push(event.code);
            }
        }
        tested
    }

    /// O teclado do modelo, com a tecla acesa pelo código evdev do evento.
    fn keyboard_card(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let theme = ctx.theme;
        let p = theme.palette;
        let pressed = self.pressed_codes();
        let tested = self.tested_codes();
        widgets::card(
            ui,
            &theme,
            &t!("keytest.card.title").into_owned(),
            Some(&t!("keytest.card.subtitle").into_owned()),
            |ui| {
                // O desenho fica centrado no cartão, na largura máxima do
                // teclado; antes ele era alinhado à esquerda num cartão de
                // 1128 px.
                let (offset, width) = centered_keyboard_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_space(offset);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        let metrics = keygrid::Metrics::for_width(width);
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(width, metrics.height()),
                            Sense::hover(),
                        );
                        let painter = ui.painter_at(rect);
                        for key in keygrid::KEYS {
                            let code = code_for_slot(key.slot);
                            let is_pressed = code.is_some_and(|code| pressed.contains(&code));
                            let is_tested = code.is_some_and(|code| tested.contains(&code));
                            let look = if is_pressed {
                                KeyLook::Pressed
                            } else if is_tested {
                                KeyLook::Tested
                            } else {
                                KeyLook::Rest
                            };
                            keygrid::draw_key(
                                &painter,
                                &theme,
                                &metrics,
                                metrics.rect(rect.min, key),
                                &KeyVisual {
                                    label: perkey_layer::legend(key.name),
                                    sub: None,
                                    shift: None,
                                    fn_label: None,
                                    look,
                                    dim: false,
                                    switch: None,
                                    travel: None,
                                    rt: None,
                                },
                            );
                        }
                        ui.add_space(theme.spacing.xs);
                        ui.horizontal(|ui| {
                            widgets::pill(
                                ui,
                                &theme,
                                &t!("keytest.pill_lit_now").into_owned(),
                                PillTone::Info,
                            );
                            widgets::pill(
                                ui,
                                &theme,
                                &t!("keytest.pill_tested").into_owned(),
                                PillTone::Ok,
                            );
                            ui.label(
                                RichText::new(
                                    t!(
                                        "keytest.lit_line",
                                        tested = tested.len().min(EVDEV_SLOTS.len()),
                                        drawn = EVDEV_SLOTS.len()
                                    )
                                    .into_owned(),
                                )
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                            );
                        });
                    });
                });
            },
        );
        ui.add_space(theme.spacing.sm);
    }

    /// As três métricas do fornecedor em destaque: APM, teclas testadas e total
    /// de ações. O resto (modo, último valor) fica na linha de diagnóstico.
    fn counters(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        let theme = ctx.theme;
        let p = theme.palette;
        let stats = inputstats::key_stats(&self.page.panel.events, rawinput::wall_clock_ms());
        ui.add_space(theme.spacing.md);
        let mut reset = false;
        let debug = crate::debug::enabled();
        widgets::card(
            ui,
            &theme,
            &t!("keytest.counters.title").into_owned(),
            Some(&t!("keytest.counters.subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    for (label, value) in [
                        ("APM".to_string(), format!("{}", stats.apm)),
                        (
                            t!("keytest.counters.tested_keys").into_owned(),
                            format!("{}", stats.tested_count()),
                        ),
                        (
                            t!("keytest.counters.total_actions").into_owned(),
                            format!("{}", stats.actions),
                        ),
                    ] {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(value)
                                    .size(theme.type_scale.heading)
                                    .color(p.text),
                            );
                            ui.label(
                                RichText::new(label)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        });
                        ui.add_space(theme.spacing.xl);
                    }
                });
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(
                        t!(
                            "keytest.counters.tested_line",
                            names = names_of(&stats.tested)
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                if debug {
                    ui.add_space(theme.spacing.xs);
                    ui.label(
                        RichText::new(
                            t!(
                                "keytest.counters.mode_line",
                                mode = stats.mode_label(),
                                last = stats
                                    .last
                                    .as_ref()
                                    .map(|(name, value)| format!("{name} = {value}"))
                                    .unwrap_or_else(|| "—".to_string())
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(t!("keytest.counters.apm_note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                if ui
                    .add_enabled(
                        !self.page.panel.events.is_empty(),
                        egui::Button::new(t!("keytest.reset_button").into_owned()),
                    )
                    .on_disabled_hover_text(t!("keytest.reset_disabled_hover").into_owned())
                    .clicked()
                {
                    reset = true;
                }
            },
        );
        if reset {
            self.page.panel.clear();
            self.auto_started = false;
        }
    }
}

/// `A, B, Seta cima` for the keys already tested, bounded for the label.
fn names_of(codes: &[u16]) -> String {
    let mut names: Vec<String> = codes
        .iter()
        .take(6)
        .map(|code| {
            rawinput::key_name(*code)
                .map(str::to_string)
                .unwrap_or_else(|| format!("0x{code:03x}"))
        })
        .collect();
    if codes.len() > 6 {
        names.push("…".to_string());
    }
    if names.is_empty() {
        return "—".to_string();
    }
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_drawing_is_centred_in_the_card() {
        let (offset, width) = centered_keyboard_width(1128.0);
        assert_eq!(width, 900.0);
        assert!((offset - 114.0).abs() < 0.01, "offset {offset}");
        // Centro do desenho = centro da área disponível.
        assert!(((offset + width / 2.0) - 1128.0 / 2.0).abs() < 0.01);
        // Abaixo do teto, usa a largura toda sem deslocar.
        assert_eq!(centered_keyboard_width(600.0), (0.0, 600.0));
    }

    #[test]
    fn the_read_badges_open_the_page_above_the_keyboard() {
        let source = include_str!("keytest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        let body = source
            .split("pub(crate) fn ui(")
            .nth(1)
            .and_then(|rest| rest.split("fn auto_listen").next())
            .unwrap_or("");
        let badges = body
            .find("self.page.badges(ui, &ctx.theme)")
            .expect("faixa de leitura ausente do topo");
        let keyboard = body
            .find("self.keyboard_card(ui, ctx)")
            .expect("teclado ausente da página");
        assert!(badges < keyboard, "a faixa de leitura não abre a página");
        // O texto mora no corpo compartilhado e é desenhado uma vez: o corpo
        // pula a linha quando a página a içou para o topo.
        let shared = include_str!("rawtest_page.rs");
        assert!(shared.contains("pub(crate) fn badges("));
        assert!(shared.contains("badges_hoisted"));
        assert!(
            !source.contains("\"somente leitura\""),
            "o texto da faixa foi duplicado na página"
        );
    }

    #[test]
    fn the_keyboard_page_is_read_only() {
        // Only the non-test body can carry a write route; the assertions below
        // name the forbidden strings themselves.
        let source = include_str!("keytest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for forbidden in ["can_send", "ConfirmAction", "send_frame", "WritePlan"] {
            assert!(
                !source.contains(forbidden),
                "a página de teste não pode conter {forbidden}"
            );
        }
        let raw = include_str!("rawinput.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(raw.contains("O_RDONLY"));
        assert!(!raw.contains("O_WRONLY"));
        assert!(!raw.contains("libc::write"));
    }

    #[test]
    fn the_empty_state_of_a_keyboard_says_press_a_key() {
        let mut page = KeyTestPage::default();
        page.page.panel.scanned = true;
        page.page.panel.nodes.push(crate::rawinput::InputNode {
            path: PathBuf::from("/dev/input/event3"),
            name: "HE65".into(),
            vendor: 0x3151,
            product: 0x5030,
            kind: InputKind::Keyboard,
        });
        let reason = page.page.panel.empty_reason(true, false).unwrap();
        assert!(reason.contains("Pressione e solte uma tecla"));
    }

    #[test]
    fn the_counter_label_names_the_tested_keys() {
        assert_eq!(names_of(&[30, 31]), "A, S");
        assert_eq!(names_of(&[999]), "0x3e7");
        assert_eq!(names_of(&[]), "—");
        let many: Vec<u16> = (30..40).collect();
        assert!(names_of(&many).ends_with('…'));
    }

    #[test]
    fn every_drawn_key_has_one_evdev_code_and_vice_versa() {
        // Cada tecla desenhada que o kernel reporta tem exatamente um código, e
        // cada código da tabela aponta para um slot que existe no desenho.
        assert_eq!(EVDEV_SLOTS.len(), 65);
        let mut slots: Vec<u8> = EVDEV_SLOTS.iter().map(|(_, slot)| *slot).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), EVDEV_SLOTS.len(), "slot repetido na tabela");
        for (code, slot) in EVDEV_SLOTS {
            assert!(
                keygrid::key_for_slot(*slot).is_some(),
                "slot {slot} não é desenhado (código {code})"
            );
            assert_eq!(slot_for_code(*code), Some(*slot));
            assert_eq!(code_for_slot(*slot), Some(*code));
        }
        // A tecla Fn não tem código evdev e por isso não acende.
        let fn_key = keygrid::KEYS
            .iter()
            .find(|key| key.name == "Fn")
            .expect("o desenho tem Fn");
        assert_eq!(code_for_slot(fn_key.slot), None);
    }
}
