Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 23 — i18n fatia 2, lote F: tela/screen

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-f-screen` (branch `i18n/screen`).
Commit: `feat(gui): localize screen strings`.

## Owner paths (só estes)
- `crates/epomaker-gui/src/screen_page.rs`
- `crates/epomaker-gui/src/screen.rs`
- `crates/epomaker-gui/src/screen_canvas.rs`
- `crates/epomaker-gui/src/screen_artlib.rs`
- `crates/epomaker-gui/src/artlib.rs`
- `crates/epomaker-gui/src/prancheta_import.rs`
- `crates/epomaker-gui/src/app.rs` (**só** o matcher do ack de tela ~linha 470 e seu call site; nenhuma outra região de `app.rs`)
- Fragmentos: `crates/epomaker-gui/locales/screen.en.yml`, `screen.pt-BR.yml`, `screen.es-ES.yml`

Ban-list: todo o resto, inclusive `locales/*.yml` principais e `i18n.rs`.
Prefixos sugeridos: `screen.*`, `artlib.*`, `prancheta.*`.
Teste de paridade do lote: em `screen_page.rs`.

## Ponto especial: ack produtor/consumidor
Hoje o produtor do ack (em `screen.rs`) emite texto contendo `confirmada` e o
matcher em `app.rs` procura essa palavra. Os dois lados são seus: troque o
sinal casado por um marcador **independente de idioma** (código/ prefixo
estruturado), mantendo o texto exibido localizado via `t!()`. Os testes
existentes dos dois lados têm de continuar provando o caminho de sucesso e o
de falha.
