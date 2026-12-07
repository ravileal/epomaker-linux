Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 21 — i18n fatia 2, lote D: macro + mouse

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-d-macro-mouse` (branch `i18n/macro-mouse`).
Commit: `feat(gui): localize macro and mouse strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/macro_page.rs`
- `crates/epomaker-gui/src/macro_read.rs`
- `crates/epomaker-gui/src/macros.rs`
- `crates/epomaker-gui/src/widgets/canvas/recorder.rs`
- `crates/epomaker-gui/src/mouse_page.rs`
- `crates/epomaker-gui/src/mouse_diagram.rs`
- `crates/epomaker-gui/src/mouse_magnetic.rs`
- `crates/epomaker-gui/src/mouse_guide.rs`
- `crates/epomaker-gui/src/mouse.rs`
- `crates/epomaker-gui/src/mouse_sleep.rs`
- `crates/epomaker-gui/src/dpi_editor.rs`
- Fragmentos: `crates/epomaker-gui/locales/macro-mouse.en.yml`, `macro-mouse.pt-BR.yml`, `macro-mouse.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos sugeridos: `macro.*`, `mouse.*`, `recorder.*`, `dpi.*`.
Teste de paridade do lote: em `macro_page.rs` (cobrindo também as chaves de mouse, ou um segundo teste equivalente em `mouse_page.rs`).
