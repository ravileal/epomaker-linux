Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 22 — i18n fatia 2, lote E: editor do teclado + magnético

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-e-keyboard` (branch `i18n/keyboard`).
Commit: `feat(gui): localize keyboard editor and magnetic strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/keyboard.rs` (só o restante: corpo do editor de slot, abas Advanced/Magnetic/Travel além dos títulos já migrados, diálogos e estados vazios)
- `crates/epomaker-gui/src/usage.rs` (rótulos visíveis no seletor de teclas; nomes de protocolo/vendor como substantivos ficam)
- `crates/epomaker-gui/src/magnetic_page.rs`
- `crates/epomaker-gui/src/mag_live.rs`
- `crates/epomaker-gui/src/magnetic_status.rs`
- `crates/epomaker-gui/src/keycode_picker.rs`
- `crates/epomaker-gui/src/keygrid.rs`
- `crates/epomaker-gui/src/keyscheme.rs`
- `crates/epomaker-gui/src/combo_editor.rs`
- `crates/epomaker-gui/src/dks_editor.rs`
- `crates/epomaker-gui/src/advanced_form.rs`
- `crates/epomaker-gui/src/perkey.rs`
- `crates/epomaker-gui/src/perkey_layer.rs`
- Fragmentos: `crates/epomaker-gui/locales/keyboard.en.yml`, `keyboard.pt-BR.yml`, `keyboard.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos: continuar `keyboard.*` onde for a mesma área (sem duplicar as chaves da fatia 1); `usage.*`, `magnetic.*`, `picker.*`, `perkey.*`, `editor.*` para as demais.
Teste de paridade do lote: em `keyboard.rs`.
