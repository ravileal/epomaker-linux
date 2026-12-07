Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 27 — i18n: integração final da fatia 2

Pré-requisitos: lotes A–I da fatia 2 já junto em `master` (suíte GUI 957,
CLI lib 79 + bin 150). Este lote fecha os resíduos nomeados pelos reviewers;
não é tradução nova de página inteira.

Commit: `feat(gui): finish i18n coverage and persistence` (com os ajustes da
CLI junto se forem do mesmo pacote; se preferir separar, use
`feat(cli): localize cli data literals and pin tests` para a parte da CLI).

## Owner paths
- `crates/epomaker-gui/src/i18n.rs`, `app.rs`, `confirm.rs`, `keyboard.rs`,
  `advanced_form.rs`, `magnetic_page.rs`, `settings_page.rs`, `app_tests.rs`
  (só os testes/call sites citados)
- todo `crates/epomaker-gui/src/**/*.rs` **apenas** para aplicar o lock de
  teste do item 2 onde já existe `i18n::set(...)` em teste
- `crates/epomaker-gui/locales/*.yml` (chaves novas nos fragmentos donos)
- `crates/epomaker-gui/src/effectlib.rs`, `macro_page.rs`, `mouse_page.rs`,
  `screen.rs`, `calibration_page.rs`, `switch_type.rs`, `gates.rs`,
  `model_limits.rs` (só os pontos citados)
- `crates/epomaker-cli/src/{lighting_cmd,stream_cmd,fields_cmd,magnetic_cmd}.rs`,
  `crates/epomaker-cli/locales/cli.*.yml`, `crates/epomaker-cli/tests/**`
- `tools/extract-layer-ui-strings.py`, `packaging/epomaker-gui.desktop`

Ban-list: todo o resto; camada debug.class (diagnóstico), dados de
protocolo/vendor, `spec/**`, `TODO.md` (do gestor).

## 1. Persistência da escolha
Seguindo `clicksound.rs` (`prefs_path`: `$XDG_CONFIG_HOME/epomaker-gui/…`):
- Novo `locale_path()` análogo, arquivo `locale` (texto `as_str()`), com
  `create_dir_all` ao gravar. Falha de escrita é ignorada em silêncio
  funcional (a escolha vale na sessão).
- `detect()` passa a: `EPOMAKER_LANG` > arquivo persistido > `LC_ALL` >
  `LANG` > `PtBr`. Fatore a precedência numa função pura
  (entradas `Option<String>`/`Option<Locale>`) e teste a tabela de
  precedência sem mutar env global.
- O seletor em `app.rs` chama `set` **e** persiste ao trocar.

## 2. Lock global dos testes que mutam locale (mata o flake cross-test)
Em `i18n.rs` (cfg(test)): `static LOCALE_TEST_LOCK: Mutex<()>` +
`pub fn locale_test_lock() -> MutexGuard<'static, ()>` (recuperando de poison
com `into_inner()`).
Todo `#[test]` que chama `crate::i18n::set(...)` ganha como primeira linha
`let _locale_guard = crate::i18n::locale_test_lock();` (vale também para o
teste serializado dentro de `i18n.rs`). Varra com grep
`i18n::set(` em `crates/epomaker-gui/src` e garanta que nenhum call site em
teste ficou sem o guard. Prova: rodar a suíte da GUI 5× seguidas sem falhas.

## 3. `MIGRATED_KEYS` completo
Gere (script local, não commitado) a lista achatada de **todas** as chaves de
`crates/epomaker-gui/locales/*.yml` (principais + fragmentos, sem
`_version`), substitua a const em `i18n.rs` e confirme que o teste de
paridade do módulo passa sobre a lista inteira nos 3 locales. Se algum
fragmento tiver chave duplicada entre arquivos, o script deve acusar —
corrija a duplicidade no fragmento mais novo mantendo um único dono.

## 4. Callers externos das variantes localizadas
Troque para as variantes `*_localized()`/`t!()` (criando-as no módulo dono
quando faltarem) os pontos ainda canônicos em código de produção:
- `app.rs`: `kind.name()` (~3323) e `format_label()` (~3349) do lote F;
  `limits.source`/`SYSTEM_SWITCH_PHYSICAL_HINT` (~1909);
  linha de status demo (footer) em pt nos dois idiomas.
- `keyboard.rs`: `kind.label()` de `switch_type` (~3921, ~4509);
  `catalog.summary_pt()`/`legend_label_for()`/`grouped()` (~3877/3905/3991/4049);
  tooltip do avançado com `option.label()` canônico (~3082, `advanced_form.rs`).
- `magnetic_page.rs`: `RESTORE_LABEL` (~2246).
- `screen_page.rs`: `screen_geometry()` canônico (~1792).
- `settings_page.rs`: `limits.source`/hint (~1506, ~1974).
- `gates.rs`: após migrar os callers de `Refusal::message()` para
  `message_localized()` (app.rs ~1668, keyboard.rs ~1423/1468/1483/1487,
  magnetic_page.rs ~1536/1581), remova o `#[allow(dead_code)]`.
- `calibration_page.rs`: call sites da constante canônica (use a chave/
  variante localizada existente, sem editar `magnetic_page.rs`).
- `app_tests.rs` (sleeptime): troque o source-grep hoje sustentado pelo
  comentário de seção de `settings_page.rs` por asserção sobre o texto
  resolvido de `settings.row.sleep_title` em pt-BR; fortaleça os
  source-greps secundários só-por-chave (calibration `read_course`/
  `backup.empty_state`, rawtest `origin_synthetic`, pill exportado de
  localsettings) com o texto resolvido; literais restantes `"{} KB"` e
  `"ok"` (fn/calibration/localsettings) viram chave ou unidade neutra
  justificada na entrega.
As APIs canônicas continuam existindo para os testes que as fixam.

## 5. Ressalvas nomeadas dos reviewers
- `effectlib.rs:242`: o campo `"canal"` passado como `%{field}` — localize o
  nome do campo (chave nova no fragmento `light.*`) e o call site.
- `app.rs` subtítulo `LocalSettings` debug-only (~2195): migre para `t!()`
  junto do teste legado que pinna a substring no fonte (atualize o teste).
- `confirm.rs diagnostic_row` + `app.rs row_origin`: o filtro da linha de
  origem não casa `origin`/`origen` em en/es — torne o filtro independente
  de idioma (prefixo localizado da chave ou marcação estrutural da linha).
- `macro_page.rs:26` `NEW_MACRO_NAME`: o nome dado ao macro novo deve nascer
  localizado (`t!()` no ponto de criação; chave no fragmento `macro-mouse.*`).
- `mouse_page.rs:378` `sensor_restore_kept_reason`: retorne via `t!()`
  (chave no fragmento `macro-mouse.*`), preservando o comportamento atual.
- `screen.rs:471-472`: fallback canônico inalcançável de `reason_localized` —
  simplifique para a chave localizada correspondente.
- `calibration_page.rs:2343`: teste que busca `"cópia nova: nada foi
  sobrescrito"` via `include_str!` de `screen_page.rs` — atualize para a
  chave/texto resolvido pt-BR do fragmento.
- `tools/extract-layer-ui-strings.py`: reaponte as agulhas `ours(...)` dos
  literais migrados na fatia 2 para as chamadas `t!()`/chaves atuais.
- `packaging/epomaker-gui.desktop`: adicione as entradas localizadas
  (`Name[pt_BR]`, `Comment[pt_BR]`, `Comment[es]`, …) coerentes com o arquivo.

## 6. Plurais
Inventarie as chaves com `%{count}` e o padrão `(s)` nos YAMLs (lote E tem
19). Converta os pontos em que o singular sai errado (`1 keys`, `1 eventos`)
para par `_one`/`_other` com escolha por `count == 1` no call site, nos
3 locales, incluindo as duas formas na paridade. O que for `(s)` aceitável
nos 3 idiomas sem soar errado pode ficar, com a lista na entrega.

## 7. CLI: dados literais + pin nos testes de integração
- Chaves novas `cli.data.*`/`cli.table.*` para `"desconhecido"`
  (`lighting_cmd.rs:73`, `stream_cmd.rs:746`) e headers
  `"campo/valor/origem/escrita"` (`fields_cmd.rs:1198`),
  `"tecla"` (`magnetic_cmd.rs:1131`), `"campo/antes/depois"`
  (`magnetic_cmd.rs:1187`), com os call sites localizados.
- `crates/epomaker-cli/tests/**`: spawns do binário com
  `EPOMAKER_LANG=pt-BR` no `Command` e testes in-process fixando
  `epomaker_cli::i18n::set(Locale::PtBr)` (mesmo valor em todos, benigno em
  paralelo), até `cargo test -p epomaker-cli` (todos os alvos) passar com o
  ambiente padrão **e** com `LANG=en_US.UTF-8`.

## Validação
- `/home/ravi/.cargo/bin/cargo test -p epomaker-gui --lib` ×5 sem falhas
  (prova do lock) e build verde.
- `/home/ravi/.cargo/bin/cargo test -p epomaker-cli` (todos os alvos) verde
  com `LANG=en_US.UTF-8`.
- Prints 1440×960 en/pt pelo reviewer (fluxo de integração): boas-vindas,
  teclado, tela e ajustes — seletor visível, sem truncamento grosseiro.
- Entrega: lista do que foi migrado por item acima, chaves novas por fragmento
  e qualquer resíduo visível restante com o motivo (deve ser zero fora das
  categorias da spec 18).
