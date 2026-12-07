Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 24 — i18n fatia 2, lote G: páginas diversas

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-g-pages` (branch `i18n/pages`).
Commit: `feat(gui): localize settings and misc pages strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/settings_page.rs`
- `crates/epomaker-gui/src/settings.rs`
- `crates/epomaker-gui/src/localsettings_page.rs`
- `crates/epomaker-gui/src/wireless_page.rs`
- `crates/epomaker-gui/src/wakeup_page.rs`
- `crates/epomaker-gui/src/fn_page.rs`
- `crates/epomaker-gui/src/fnpage.rs`
- `crates/epomaker-gui/src/backup_page.rs`
- `crates/epomaker-gui/src/about_page.rs`
- `crates/epomaker-gui/src/keytest_page.rs`
- `crates/epomaker-gui/src/mousetest_page.rs`
- `crates/epomaker-gui/src/rawtest_page.rs`
- `crates/epomaker-gui/src/calibration_page.rs`
- `crates/epomaker-gui/src/local_save.rs`
- `crates/epomaker-gui/src/localstore.rs`
- `crates/epomaker-gui/src/localschemas.rs`
- `crates/epomaker-gui/src/profile_presets.rs`
- `crates/epomaker-gui/src/inputstats.rs`
- `crates/epomaker-gui/src/click_assist.rs`
- `crates/epomaker-gui/src/app.rs` (**só** variantes localizadas de `proven_card_header(_gated)` e o call site em `about_page.rs` — nenhuma outra região)
- Fragmentos: `crates/epomaker-gui/locales/pages.en.yml`, `pages.pt-BR.yml`, `pages.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos sugeridos: `settings.*`, `localsettings.*`, `wireless.*`, `wakeup.*`, `fn.*`, `backup.*`, `about.*`, `keytest.*`, `mousetest.*`, `calibration.*`, `presets.*`.
Teste de paridade do lote: em `settings_page.rs`, cobrindo todas as chaves do lote.

## Pontos especiais
- Nos arquivos deste lote, troque as consts pt `TRAY_ABSENT`/`PREVIEW_STATES_ABSENT`/`NOTIFY_ABSENT`/`INIT_FAILURE_ACTION` (definidas em `sysmenu.rs`/`discovery.rs`, fora do lote) pelas funções localizadas já existentes nesses módulos (`tray_absent()`, `preview_states_absent()`, `notify_absent()`, `init_failure_action()`). Não edite `sysmenu.rs`/`discovery.rs`.
- `calibration_page.rs` ainda pinta a constante canônica `CUSTOM_MODE_REQUIRED` (de `magnetic_page.rs`, lote E): use a chave/variante localizada já existente (`magnetic.*`, via `t!()` direto) no call site deste arquivo, sem editar `magnetic_page.rs`.
