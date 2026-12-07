Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 19 — i18n fatia 2, lote A: boas-vindas/sessão/chrome restante

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-a-welcome` (branch `i18n/welcome`).
Commit: `feat(gui): localize welcome session and chrome strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/discovery.rs`
- `crates/epomaker-gui/src/sysmenu.rs`
- `crates/epomaker-gui/src/session.rs`
- `crates/epomaker-gui/src/notice.rs`
- `crates/epomaker-gui/src/events.rs`
- `crates/epomaker-gui/src/app.rs` (só o restante: subtítulos de `page_meta`, frases longas de status/ajuda, rodapé de Ajustes e demais literais visíveis ainda fixos)
- `crates/epomaker-gui/src/confirm.rs`
- `crates/epomaker-gui/src/overlay.rs`
- Fragmentos: `crates/epomaker-gui/locales/welcome.en.yml`, `welcome.pt-BR.yml`, `welcome.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos sugeridos: `welcome.*`, `sysmenu.*`, `session.*`, `notice.*`, `events.*`, `app.*`, `confirm.*`, `overlay.*` (sem duplicar `welcome.row` da fatia 1).
Teste de paridade do lote: em `discovery.rs`.
