Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 25 — i18n fatia 2, lote H: módulos/widgets compartilhados

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-h-modules` (branch `i18n/modules`).
Commit: `feat(gui): localize widgets and shared module strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/widgets.rs`
- `crates/epomaker-gui/src/widgets/canvas/mod.rs`
- `crates/epomaker-gui/src/widgets/canvas/numeric.rs`
- `crates/epomaker-gui/src/widgets/canvas/pager.rs`
- `crates/epomaker-gui/src/widgets/canvas/picker.rs`
- `crates/epomaker-gui/src/widgets/canvas/history.rs`
- `crates/epomaker-gui/src/clicksound.rs`
- `crates/epomaker-gui/src/writeflow.rs`
- `crates/epomaker-gui/src/device.rs`
- `crates/epomaker-gui/src/frame.rs`
- `crates/epomaker-gui/src/simulation.rs`
- `crates/epomaker-gui/src/qualitative.rs`
- `crates/epomaker-gui/src/model_limits.rs`
- `crates/epomaker-gui/src/keyguard.rs`
- `crates/epomaker-gui/src/switch_type.rs`
- `crates/epomaker-gui/src/switch_catalog.rs`
- `crates/epomaker-gui/src/gates.rs`
- `crates/epomaker-gui/src/theme.rs`
- Fragmentos: `crates/epomaker-gui/locales/modules.en.yml`, `modules.pt-BR.yml`, `modules.es-ES.yml`

Ban-list: todo o resto — em especial `debug.rs`, `layout*.rs`, `app.rs`, `keyboard.rs` (call sites de `switch_type`/`gates` lá dentro ficam para a integração), YAMLs principais e `i18n.rs`.
Prefixos sugeridos: `widgets.*`, `canvas.*`, `clicksound.*`, `writeflow.*`, `device.*`, `switch.*`, `gates.*`, `theme.*`, `frame.*`.
Teste de paridade do lote: em `widgets.rs`.

## Pontos especiais
- `switch_type.rs`: crie a(s) variante(s) localizada(s) dos rótulos (`kind.label()` e afins) mantendo a API canônica para os callers existentes; quem pinta dentro dos seus arquivos usa a localizada.
- `widgets/canvas/mod.rs`: o rótulo `passo` pintado sob o slider de curso magnético entra para `t!()` (chave deste lote).
- `gates.rs`: mensagens de recusa exibidas (`refusal.message()` e afins) localizadas nos pontos de pintura dos seus arquivos; call sites em outros arquivos ficam para a integração.
