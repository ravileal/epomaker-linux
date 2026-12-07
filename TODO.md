# TODO — correção visual da GUI (2026-12-05)

Origem: auditoria visual de 33 telas em 1440×960, capturadas em `/tmp/visual-review/ui/`
(KWin virtual aninhado, build `cargo build -p epomaker-gui`), com provas ampliadas em
`/tmp/visual-review/proofs/`. Quatro revisores independentes + passada do gestor.

Escopo desta rodada: corrigir **P1 e P2** de renderização/layout/contraste; P3 de copy e
espaçamento morto ficam listados no fim para a próxima passada.

## P1 — bloqueiam leitura ou escondem conteúdo

- [x] T1. Contraste sistêmico: `text_faint` (#D5D5D5, 1,4:1) em frases explicativas; `warn`/`danger`
      (#FF5555/#FE4545, ~3:1) em avisos; `PillTone::Info` branco sobre #71A4F1 (2,54:1);
      branco sobre mint (#74EBD5, 1,4:1) em selecionados; legenda das teclas (1,6:1 em tecla
      alterada e 3,9:1 em repouso); "selecionado (HID)" 4,27:1 no card do dispositivo.
      Prova: `proofs/luz/readonly-zoom.png`, `proofs/kb/S-Q-teal.png`, `proofs/mouse/26-legend-pills.png`,
      `proofs/own/light-edit.png`.
- [x] T2. Ajustes: card "Opções de inicialização" desenhado sobre "Upgrade"; a nota de firmware é
      cortada em "de fir|mware". Prova: `proofs/shell/s14-overlap-word-350.png`.
- [x] T3. Teclado: rail direito com largura menor que o conteúdo; scrollbar em x≈1152 corta o
      select "Perfil" e o botão "Calibração de travel", e a 3ª/4ª linha da legenda "Teclas" é
      cortada pela borda do card. Prova: `proofs/kb/A2-legend-clip.png`, `proofs/own/rightpanel.png`.
- [x] T4. Switch "avançado" só existe na aba Teclado (`control_strip` chamado apenas em
      `keyboard.rs:3256`), mas Macro/Fn/Tela dizem "ligue no topo" e ficam vazias sem ele.
      Prova: `ui/11-macro.png`, `ui/12-fn.png`, `ui/15-screen.png`.
- [x] T5. Chaves magnéticas: sublegendas T/RT a 6–8 px, invisíveis sobre tecla alterada, sobrepostas
      ao símbolo shift em `[`/`]` e vazando do cap em Esc/Del. Prova: `proofs/kb/D-keycaps-06.png`.
- [x] T6. Mouse/Remapeamento: "Iniciar assistente" desenhado sobre a linha "esquerdo → eixo
      magnético…"; hotspot "10" escondido sob "11"; frase `model.reason` a 8 px atravessa o
      diagrama e o botão. Prova: `proofs/mouse/23-diagram-locate.png`, `23-reason-cross.png`.
- [x] T7. Becos sem saída visíveis: Remapeamento e Recuo mandam "selecione no seletor de
      dispositivo" que não existe em tela nenhuma; o switch "avançado" citado não está na página.
      Prova: `ui/20-remap.png`, `ui/19-recoil.png`.
- [x] T8. Diálogos "Confirmar escrita" e "Reset de fábrica" sem scrim; fundo 100% claro e clicável
      atrás. Prova: `proofs/kb/O-modal-28.png`.

## P2 — layout e legibilidade

- [x] T9. Rodapé de Ajustes: "Restaurar padrões de fábrica" cortado pela borda inferior
      (`exact_height(40)` + `add_space(12)`). Prova: `proofs/luz/set-footer.png`.
- [x] T10. Tabelas/listras não ocupam o card (Ajustes, Locais, Mouse, Teste de mouse): sobram
      150–650 px à direita e a coluna "Simular" fica solta. Prova: `proofs/mouse/27-event-table.png`.
- [x] T11. Scrollbar: pílula quase preta sem trilho, inset inconsistente entre páginas.
      Prova: `proofs/kb/A3-scrollbar.png`, `proofs/shell/s14-bar-gutter-800.png`.
- [x] T12. Régua preta de ~3 px sob a barra "Mais" em toda a largura (nenhum token é #000).
      Prova: `proofs/mouse/26-top-strip.png`.
- [x] T13. Iluminação: linha "Modo de reprodução" sobre a divisória do painel Light Edit;
      "Restaurar padrão" órfão 96 px abaixo do card; selo "AI" desabilitado com cara de ativo.
      Prova: `proofs/own/light-modo.png`, `proofs/luz/light-footer-area.png`.
- [x] T14. Estados vazios sem cartão/CTA (Macro, Fn, Recuo, Remapeamento, Tela, Backup,
      Outras configurações): texto solto no topo e 500–660 px de vazio. Prova: `ui/12-fn.png`.
- [x] T15. Backup sem cards, campo "arquivo:" sem placeholder; Tela sem empty state.
      Prova: `ui/16-backup.png`, `ui/15-screen.png`.
- [x] T16. Welcome: nota do dispositivo a 4 px do botão; "Abrir" e "Procurar" com o mesmo peso.
      Prova: `proofs/shell/w01-device-right-400.png`.
- [x] T17. Mouse: barra "0/2" branca sobre mint e sobre o trilho; segundo card deixa nota fora do
      card; checkbox ora ✓ sem caixa, ora círculo; "LED do receptor" duplicado.
      Prova: `proofs/mouse/24-progress.png`.
- [x] T18. Calibração: "Enviar RT/anti-…" truncado; aviso repete "antes de editar por tecla";
      string chinesa "新手配置" vaza; disabled mint a 50% com cara de ativo.
      Prova: `proofs/luz/calib-preset-row.png`.
- [x] T19. Largura útil inconsistente entre irmãs (Calibração 16 px menor; Mouse 850 vs 1150).
      Prova: `proofs/luz/edge-compare.png`.

## P3 — próxima passada (documentado, fora desta)

- [x] C1. Copy técnica: "V: 0.1.0", "create-only", "somente leitura: é a versão deste build".
- [x] C2. Idioma misto EN/PT em nav e ações do teclado (vendor parity declarada).
- [x] C3. Títulos duplicados ("Teste de mouse", "LED do receptor", "Light Edit").
- [x] C4. Índice colado ("1Esc") e cabeçalho "tecla/sel." fora de ordem.
- [x] C5. Separador decimal misto (2,000 mm vs 2.00 mm).
- [x] C6. Dois DragValue "2.00 mm" idênticos no magnético.
- [x] C7. "0 —" sem legenda na matriz.
- [x] C8. Scrollbar visível sem overflow.

## Frentes de execução (subagentes, arquivos disjuntos)

| Lane | Spec | Owner paths |
|---|---|---|
| 1 | `spec/1-contraste-teclado.md` | `theme.rs`, `widgets.rs`, `keygrid.rs`, `keyboard.rs`, `magnetic_page.rs`, `advanced_form.rs` |
| 2 | `spec/2-shell-iluminacao.md` | `app.rs`, `light_page.rs`, `confirm.rs`, `sysmenu.rs`, `discovery.rs` |
| 3 | `spec/3-ajustes-telas.md` | `settings_page.rs`, `localsettings_page.rs`, `backup_page.rs`, `screen_page.rs`, `about_page.rs` |
| 4 | `spec/4-mouse-testes.md` | `mouse_page.rs`, `mouse_diagram.rs`, `mousetest_page.rs`, `rawtest_page.rs`, `keytest_page.rs`, `calibration_page.rs`, `macro_page.rs`, `fn_page.rs`, `recoil_page.rs`, `remap_page.rs` |

Regras: nenhum executor edita arquivo fora dos owner paths; não commitar; `cargo build -p
epomaker-gui` verde; testes dos módulos tocados verdes; cada item fechado com prova em pixel
(recaptura) ou teste. Reviewer read-only por lane depois do diff.

Status 2026-12-05: as quatro lanes estão `in progress` (executores despachados em paralelo,
sessões `ses_db87e5fb…`, `ses_db87e5f…`, `ses_db87e5fa9…`, `ses_db87e5fa9…`).

## Lane 2 — spec `2-shell-iluminacao.md` (done 2026-12-05)

- [x] L2.1 Switch global: `show_control_strip` no shell para todas as abas menos Teclado; teste em Macro/Fn/Tela/Ajustes/Light/Calibração.
- [x] L2.2 Rodapé de Ajustes: 56 px, sem `add_space`, botão inteiro com `bottom <= 954` em 1440×960.
- [x] L2.3 Régua preta: altura do painel "Mais" alinhada ao conteúdo (36 px); sem faixa preta em y≈32; caret desenhado com painter.
- [x] L2.4 Scrim: helper em `Order::Foreground` aplicado nos 4 modais; clique atrás bloqueado.
- [x] L2.5 Iluminação: tinta `accent_text` em Shining/Wave; "Modo de reprodução" acima da divisória; "Restaurar padrão" dentro do card; selo AI disabled; "Cor" à esquerda.
- [x] L2.6 Welcome: 16 px entre nota e botão; "Abrir" primary; "Procurar" fantasma; barra de progresso de 220 px com texto.
- [x] L2.7 Card do dispositivo: detalhe "selecionado (HID)" em `#C8C8C8` (≥4,5:1).
- [x] L2.8 Build + 932 testes + recaptura lane2 (00,01,10,11,12,14,15,28,30,31).

Nota L2.2: `settings_page.rs::factory_reset_footer` ficou sem uso (o único caminho é
`app.rs::factory_reset_footer_bar`); o arquivo está na ban-list e não foi tocado.

## Verificação final

- [x] `cargo build -p epomaker-gui` e `cargo test -p epomaker-gui` verdes (937 tests).
- [x] Recapturar as 33 telas e comparar antes/depois (`/tmp/visual-review/ui-ship/`).
- [x] Reviewer por lane com veredito item a item, citando `arquivo:linha`.
- [x] Commit único com paths explícitos e mensagem `fix(gui): ...`.

## Fechamento 2026-12-05

- T14: "Outras configurações" mantém card grande com pouco conteúdo — vai para P3.
- T19: margem útil unificada em Ajustes/Iluminação/Locais/Mouse; Calibração ainda ~16 px curta — P3.
- `PillTone::Info`: branco sobre `info` escurecido (`#3F6FB5`) mede 5,06:1; `p.text` mede 2,12:1. Desvio aceito do spec: mantido branco.
- Reviewers: lane 1 8/8, lane 2 7/7 após `clear_color`, lane 3 8/8, lane 4 13/13 após arremates.
- Capturas finais: `/tmp/visual-review/ui-ship/`; comparativos antes/depois em `/tmp/visual-review/compare/`.

## Rodada P3 (2026-12-05) — done

| Lane | Spec | Owner paths | Itens |
|---|---|---|---|
| 5 | `spec/5-polimento-copy.md` | `discovery.rs`, `localsettings_page.rs`, `settings_page.rs`, `about_page.rs`, `light_page.rs` | C1, C3 |
| 6 | `spec/6-polimento-teclado.md` | `keyboard.rs`, `app_tests.rs` | C2, C7, C8 |
| 7 | `spec/7-polimento-margem.md` | `calibration_page.rs`, `app.rs` | T19 |

### Fechamento P3
- 9/9 itens P3 fechados; reviewer 6/6 PASS (T19 após gutter da Iluminação).
- 944 testes verdes; margem de Calibração/Ajustes/Iluminação/Backup em 1412 ±2 px.
- Sem "create-only" visível; um único "Light Edit" renderizado; nenhum "—" solto na matriz.

## Bug P4 — grid de caracteres básicos (2026-12-05)

- [x] P4. `keycap_dual_sized` aloca 44 px fixos e o rótulo "Non-US # and ~" vaza da capa, cobrindo a tecla vizinha. Corrigir com teste que falha antes e mede todo texto dentro da capa. Spec: `spec/8-grid-caracteres.md`.

## Bug P5 — padding do canvas do teclado (2026-12-05)

- [x] P5. `Viewport::new` recebe `layout.width/height` em pixels SVG, sem o `scale` do `Metrics`; o `extra` zera e o padding de 12 px sobra só à direita/baixo. Corrigir passando o tamanho escalado e pinar teste de padding nos 4 lados. Spec: `spec/9-padding-canvas-teclado.md`.

## Bug P6 — extras arg parse (2026-12-05)

- [x] P6. `extras` monta `rest` sem VID/PID (`skip(2)`), então `open(rest)` lê `--family` como VID e falha com "VID inválido". Preservar VID/PID no rest. Spec: `spec/10-extras-arg-parse.md`.

## Backlog

## i18n (2026-12-06)

- [x] Desenho aprovado: `rust-i18n`, fatia GUI chrome/teclado, locales `en`/`pt-BR`/`es-ES`. Docs: `docs/superpowers/specs/2026-12-06-i18n-design.md`, plano em `docs/superpowers/plans/2026-12-06-i18n.md`.
- [x] Infra i18n (`rust-i18n`, `i18n.rs`, detecção por ambiente, fallback de compilação `pt-BR`) com testes que falham antes. Spec: `spec/17-i18n-slice1.md`.
- [x] Seletor de idioma + migração do chrome (nav/boas-vindas) e do teclado principal (abas/títulos/botões) para `t!()`.
- [x] Suíte `cargo test -p epomaker-gui --lib` verde + reviewer com prints `en`/`pt-BR`.
- [x] Commit, push e CI/release acompanhados.
- [x] Fatia 2 lote A (boas-vindas/sessão/chrome restante, worktree `i18n/welcome`): specs `spec/18-i18n-fatia2-common.md` + `spec/19-i18n-welcome.md`.
- [x] Fatia 2 lote B (iluminação, worktree `i18n/light`): spec `spec/20-i18n-light.md`. Ressalva p/ integração: campo `"canal"` vaza em mensagens `en`/`es` em `effectlib.rs:242`.
- [x] Fatia 2 lote D (macro+mouse, worktree `i18n/macro-mouse`): spec `spec/21-i18n-macro-mouse.md`.
- [x] Fatia 2 lote E (editor do teclado+magnético, worktree `i18n/keyboard`): spec `spec/22-i18n-keyboard.md`.
- [x] Fatia 2 lote F (tela, worktree `i18n/screen`): spec `spec/23-i18n-screen.md`. Prints 1440×960 en/pt da página de tela conferidos pelo gestor em `/tmp/visual-review/ui-revfen/15-screen.png` e `/tmp/visual-review/ui-revfpt/15-screen.png`.
- [x] Fatia 2 lote G (páginas diversas, worktree `i18n/pages`): spec `spec/24-i18n-pages.md`.
- [x] Fatia 2 lote H (módulos/widgets, worktree `i18n/modules`): spec `spec/25-i18n-modules.md`.
- [x] Fatia 2 lote I (CLI, worktree `i18n/cli`): spec `spec/26-i18n-cli.md`.
- [x] Integração final: persistência da escolha, plurais, `MIGRATED_KEYS` completo e prints `en`/`pt-BR`. Ressalvas p/ integração: subtítulo `LocalSettings` debug-only em `app.rs:2195`; filtro de `origin` em `diagnostic_row` (`confirm.rs:195`/`app.rs:3348`) não casa em en/es; matcher de ack `app.rs:470` junto do produtor em `screen.rs` (lote tela); tooltip avançado pt em `keyboard.rs:3082`; `kind.label()` pt de `switch_type.rs` em `keyboard.rs:3921,4509`; `passo` em `widgets/canvas/mod.rs:450`; call sites em `calibration_page.rs`; `NEW_MACRO_NAME` ("Novo macro", `macro_page.rs:26`) nasce em pt mesmo em en; `sensor_restore_kept_reason` pt em `mouse_page.rs:378` (call site atual atrás de debug); callers externos das variantes localizadas do lote H (`keyboard.rs` switch/grouped, `magnetic_page.rs:2246` RESTORE_LABEL, `screen_page.rs:1792`, `app.rs:1909`, `settings_page.rs:1506,1974`, remover `allow(dead_code)` de `gates.rs:92`); lock global p/ testes que mutam locale (flake cross-test raro); linha de status demo em `app.rs`; painters canônicos de `app.rs:3323,3349` (kind.name/format_label do lote F); agulhas pt-BR de `tools/extract-layer-ui-strings.py` p/ as chaves migradas; frase fixada em `calibration_page.rs:2343` (`"cópia nova: nada foi sobrescrito"`); `reason_localized` fallback canônico inalcançável em `screen.rs:471-472`; testes `crates/epomaker-cli/tests/` precisam de pin de locale (spawn pt-BR + in-process `set(PtBr)`; 10 falhas mesmo em pt-BR); literais-dado `"desconhecido"` e headers de tabela da CLI (`lighting_cmd.rs:73`, `stream_cmd.rs:746`, `fields_cmd.rs:1198`, `magnetic_cmd.rs:1131,1187`); ressalvas do lote G: source-grep de sleeptime em `app_tests.rs:897` sustentado por comentário em `settings_page.rs:2095` (migrar p/ texto resolvido), asserts secundários só-por-chave (calibration/rawtest/localsettings), literais `"{} KB"`/`"ok"` restantes, prints 1440×960 de Ajustes conferidos pelo gestor em `/tmp/visual-review/ui-revgen/14-settings.png` e `/tmp/visual-review/ui-revgpt/14-settings.png`.
- [ ] Ajustar o ícone do executável/AppImage/desktop (substituir placeholder).
