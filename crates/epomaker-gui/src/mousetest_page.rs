//! The mouse test screen: raw evdev events from the selected mouse.
//!
//! The same read-only panel as the keyboard test, with the relative axes
//! (`REL_X`, `REL_Y`, wheel) and the mouse buttons (`BTN_*`, in the key space).
//! With no mouse present the page shows the empty state and the reason.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::rawinput::InputKind;
use crate::rawtest_page::{RawTestContext, RawTestPage};

pub(crate) struct MouseTestPage {
    pub(crate) page: RawTestPage,
}

impl Default for MouseTestPage {
    fn default() -> Self {
        Self {
            page: RawTestPage::new(InputKind::Mouse),
        }
    }
}

impl MouseTestPage {
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        self.page.ui(
            ui,
            ctx,
            "Teste de mouse",
            "Mexa o mouse e clique num botão: a página mostra o eixo ou o botão, o código evdev, \
             o valor, o perfil selecionado e o instante do kernel. Sem mouse presente, o estado \
             vazio diz o que falta — nenhum evento é inventado.",
            "Escutar mouse",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_page_is_read_only() {
        let source = include_str!("mousetest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for forbidden in ["can_send", "ConfirmAction", "send_frame", "MousePlan"] {
            assert!(
                !source.contains(forbidden),
                "a página de teste não pode conter {forbidden}"
            );
        }
    }

    #[test]
    fn with_no_mouse_the_empty_state_explains_the_group_and_the_pair() {
        let mut page = MouseTestPage::default();
        page.page.panel.scanned = true;
        let reason = page.page.panel.empty_reason(true, false).unwrap();
        assert!(reason.contains("Nenhum nó evdev mouse"));
        assert!(reason.contains("grupo input"));
    }
}
