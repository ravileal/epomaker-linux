Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 20 — i18n fatia 2, lote B: iluminação

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-b-light` (branch `i18n/light`).
Commit: `feat(gui): localize lighting page strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/light_page.rs`
- `crates/epomaker-gui/src/effectlib.rs`
- Fragmentos: `crates/epomaker-gui/locales/light.en.yml`, `light.pt-BR.yml`, `light.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos sugeridos: `light.*`, `effect.*`.
Teste de paridade do lote: em `light_page.rs`.
