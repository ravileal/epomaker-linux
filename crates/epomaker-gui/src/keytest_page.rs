//! The keyboard test screen: raw evdev events from the selected board.
//!
//! Read-only by construction: the page owns a [`RawTestPage`], which opens the
//! node `O_RDONLY` and carries no plan, no gate and no frame. The empty state
//! names exactly what is missing instead of showing a fake key.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::rawinput::InputKind;
use crate::rawtest_page::{RawTestContext, RawTestPage};

pub(crate) struct KeyTestPage {
    pub(crate) page: RawTestPage,
}

impl Default for KeyTestPage {
    fn default() -> Self {
        Self {
            page: RawTestPage::new(InputKind::Keyboard),
        }
    }
}

impl KeyTestPage {
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, ctx: &RawTestContext) {
        self.page.ui(
            ui,
            ctx,
            "Teste de teclado",
            "Pressione uma tecla na placa e veja o evento cru: posição física, código evdev, \
             ação, o perfil selecionado e o instante do kernel. Esta página não monta frame, não \
             abre o transporte de escrita e não tem botão de enviar.",
            "Escutar teclado",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
