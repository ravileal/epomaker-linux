Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 3 — Ajustes, Configurações locais, Backup, Tela e Sobre

## Contrato
Refinar a GUI egui existente (tema claro, 1440×960). Corrigir sobreposição, larguras, estados
vazios e placeholders. Não redesenhar a identidade.

## Owner paths (só estes arquivos)
`crates/epomaker-gui/src/settings_page.rs`, `localsettings_page.rs`, `backup_page.rs`,
`screen_page.rs`, `about_page.rs`.
Ban-list: não toque em `app.rs`, `theme.rs`, `widgets.rs`, `keyboard.rs`, `mouse_page.rs`,
`app_tests.rs`, nem em outros. Não commite.

## Fatos medidos
- Ajustes: `ui.columns(2)` em `settings_page.rs:1561` + `upgrade_card` com Grid de texto longo
  faz o card esquerdo medir 962 px numa coluna de ~574; o card "Opções de inicialização" (x=848)
  é desenhado por cima e corta a nota em "de fir|mware" (`proofs/shell/s14-overlap-word-350.png`).
- Ajustes: a tabela de perfis/Key Response Time/sleep termina em x≈1052 dentro de um card de
  1410; o botão "Simular" fica solto e sobram ~358 px vazios
  (`proofs/shell/s14-table-right-300.png`).
- Locais: a faixa zebrada da linha termina em x=772 num card de ~1143 (~650 px vazios); o botão
  de exportar aparece como stub sem rótulo no rodapé (`proofs/shell/s17-band-250.png`,
  `s17-bottom2-250.png`).
- Backup: nenhuma seção usa card (só divisórias), o campo de restaurar não tem placeholder e a
  tela fica 80% vazia (`ui/16-backup.png`).
- Tela: o único card ("Atrás do switch avançado") termina em y≈297 e sobram ~630 px vazios, sem
  ação na própria página (`ui/15-screen.png`). O switch agora existe no topo (lane 2), mas a
  página precisa de um CTA.
- Sobre: parágrafos de 1000+ px numa linha só (measure >75ch) (`ui/18-about.png`).
- Ajustes: os dois switches de "Opções de inicialização" começam em x diferentes (1022 e 1158).

## Tarefas

1. **Ajustes — colisão:** limite cada coluna à própria largura (`ui.set_max_width(col_w - 24.0)`
   e `Label::wrap()` no texto longo) e reserve 16–24 px de gutter. O card esquerdo não pode
   invadir o direito; a nota "o modelo não publica uma leitura de versão de firmware…" deve
   aparecer inteira. Teste de layout: `rect_left.intersect(rect_right).is_empty()` e a nota
   pintada dentro do card esquerdo (use os helpers de `app_tests.rs` via um teste no módulo, sem
   editar `app_tests.rs`).
2. **Ajustes — tabela de largura total:** faça a faixa zebrada e a coluna "Simular" irem até a
   borda direita do card (margem de 24 px), com a ação alinhada à direita. Mesma coisa para o
   formulário de sleep/auto-OS. Nada de coluna morta de 358 px.
3. **Ajustes — switches alinhados:** grid de 2 colunas, rótulo à esquerda com wrap, switch
   alinhado à direita; as bordas direitas dos dois switches no mesmo x.
4. **Locais:** faixa da linha até a borda do card; a action row de exportar inteira acima do
   rodapé (padding inferior no card). O pill "destino livre" já herda o conserto de tinta da lane 1.
5. **Backup:** use `widgets::card` nas seções "Backup" e "Restaurar"; placeholder no campo de
   restaurar (`"caminho do .json ou .epbak"`); estado vazio com CTA: em demo, "Fazer backup"
   desabilitado com o motivo inline que já existe + botão "Abrir Configurações locais".
6. **Tela:** no card do estado "atrás do switch", adicione CTA primária "Ligar avançado" que faz
   `self.advanced = true` (a página é método de `GuiApp`) e uma secundária "Abrir Teclado".
   Reduza o vazio: card centralizado verticalmente ou com a ação no topo do vazio. O botão
   "Restaurar padrões" não se aplica aqui.
7. **Sobre:** limite a medida dos parágrafos a ~760 px (`ui.set_max_width(760.0)` + wrap).
8. **Consistência:** todas as cinco páginas com a mesma margem direita útil (a do card de
   Ajustes/Iluminação, ~1412 px); nada de card terminando 16 px antes.

## Testes obrigatórios
- Ajustes: não-interseção dos dois cards; nota de firmware integralmente dentro do card esquerdo.
- Ajustes/Locais: o fundo zebrado e o botão "Simular"/"Exportar" terminam a ≤24 px da borda do card.
- Backup: placeholder pintado no campo vazio; card presente.
- Tela: CTA "Ligar avançado" pintada; clicar seta `advanced = true` (teste de estado antes/depois).
- Sobre: largura do texto ≤760 px.

## Verificação visual
`cargo build -p epomaker-gui` + testes verdes. Recapture:
`/tmp/visual-review/capture-ui.sh 14 18 lane3` e `/tmp/visual-review/capture-ui.sh 31 31 lane3`.
Saída em `/tmp/visual-review/ui-lane3/`. Olhe 14, 15, 16, 17, 18, 31 e anexe os caminhos.

## Critério de aceite
Cada item com prova; sem deleção fora do escopo; sem regressão; relatório com `arquivo:linha`.
