Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 1 — contraste, legenda do teclado e rail direito

## Contrato
Refinar (não redesenhar) a GUI egui do EPOMAKER para eliminar falhas de contraste e de layout
medidas em 2026-12-05. O app é desktop, tema claro, janela de aceite 1440×960. Não invente
frames nem mude a arquitetura de telas.

## Owner paths (só estes arquivos)
`crates/epomaker-gui/src/theme.rs`, `widgets.rs`, `keygrid.rs`, `keyboard.rs`,
`magnetic_page.rs`, `advanced_form.rs`.
Ban-list: não toque em `app.rs`, `light_page.rs`, `settings_page.rs`, `mouse_page.rs`,
`app_tests.rs` (testes novos vão nos módulos com `#[cfg(test)]` existentes), nem em qualquer
outro arquivo. Não commite.

## Fatos medidos (provados em pixel)
- `theme.rs:302` `text_faint = #D5D5D5` → 1,4:1 sobre branco/#F9F9F9. Usado em 107 lugares,
  muitos em frases explicativas (não só disabled).
- `warn #FF5555` = 3,0:1 e `danger #FE4545` = 3,4:1 quando usados como **texto**.
- `widgets.rs:363` `PillTone::Info` = branco sobre `info #71A4F1` = 2,54:1.
- `keygrid.rs:581/588/591` e `632-646`: tecla alterada `#58BAA8` com texto `#FFFFFF` = 2,5:1;
  tecla selecionada `#74EBD5` com branco = 1,4:1; sublegenda `#D5D5D5` sobre cap `#DEDEDE` = 1,1:1;
  legenda principal em repouso = 3,9:1.
- `keyboard.rs:3268` `legend_width = 200.0`, mas a coluna direita reservada tem ~492 px:
  os widgets são desenhados até x≈1370 e a scroll area/clip termina em x≈1152, então a barra
  corta "Perfil"/"Calibração de travel" e a legenda "Teclas" perde a 3ª/4ª linha
  (`proofs/kb/A2-legend-clip.png`, `proofs/own/rightpanel.png`).
- `magnetic_page.rs`: sublegendas T/RT a 6–8 px, invisíveis sobre tecla alterada, sobrepostas ao
  símbolo shift em `[`/`]`, vazando do cap em Esc/Del (`proofs/kb/D-keycaps-06.png`).
  Cabeçalho da tabela deslocado ("tecla" sobre a coluna dos checkboxes; `proofs/kb/P-table-tecla.png`).
  Primeira coluna "1Esc" e "0 tecla 0" (`proofs/kb`).
- `keyboard.rs:3378` usa `text_faint` em botão disabled.
- `keyboard.rs` página Disable Key pinta status em azul `hyperlink_color = info` (`#71A4F1`),
  parece link, 2,8:1.

## Tarefas

1. **Tokens em `theme.rs` (mude valor, não crie campos novos):**
   - `text_faint` → `#767676` (4,54:1 no branco). Onde for label de controle realmente
     desabilitado (`Reset Key`, chips `↓ placa`/`↓ custom`), mantenha o tom apagado usando
     `visuals.widgets.inactive.fg_stroke.color` ou `#A8A8A8`, não `text_faint`.
   - `warn` → `#C62828` (5,6:1 no branco) e `danger` → `#B3261E` (6,5:1). Se algum uso for
     **preenchimento** (badge, tecla Fn), troque para `badge_danger_bg`/`key_bg_fn`, que continuam
     vermelhos claros.
   - `info` → `#3F6FB5` (branco 5,06:1; texto branco em pill segue legível).
   - `badge_danger_bg` → `#B3261E` (branco 6,5:1).
   - Scrollbar no `Visuals`: handle `#989898`, track `#F1F1F1`, `bar_width 8`,
     `bar_outer_margin` igual em todas as telas. Nada de handle `#3E3E3E`/`#2E2E2E`.
2. **`widgets.rs`:** `PillTone::Info` usa `p.text` como tinta (mesmo tratamento já dado a `Ok`);
   `PillTone::Danger` usa branco sobre `badge_danger_bg` escurecido. Não mude a API pública.
3. **`keygrid.rs` — contraste das teclas:** cada `KeyLook` deve ter par fundo/tinta ≥4,5:1:
   - repouso: tinta `p.text` (#3E) sobre `key_bg` (#DEDEDE) = 7,6:1; sublegenda `#5F5F5F`.
   - alterada (`key_bg_dirty`): tinta `p.text`; selecionada (`key_bg_selected`): tinta `p.text`.
   - Fn (`key_bg_fn`): branco; proibida (`key_bg_forbidden`): `p.text`.
   Adicione um teste de contraste para cada par (função de luminância já existente ou escreva uma).
4. **`keygrid.rs` — T/RT magnético:** só desenhe T/RT quando `show_cap_numbers` estiver ligado e a
   tela for a magnética. Coloque os dois valores numa faixa inferior interna do cap (ou só na
   tecla selecionada/hover), com fonte mínima 10 px, tinta ≥4,5:1 sobre o fill, sem dividir o canto
   com o símbolo shift e sem vazar do retângulo (`painter.with_clip_rect(cap)`).
5. **Rail direito (`keyboard.rs`):** troque a largura fixa de 200 px pela largura real da coluna
   (a que sobra depois do teclado; ~492 px em 1440). A `ScrollArea` deve ter o scrollbar na borda
   direita da coluna, com os filhos limitados à mesma largura (`ui.set_max_width`), e padding
   inferior para as 4 linhas da legenda aparecerem inteiras. Nenhum widget pode pintar fora do
   clip da coluna (teste: os rects dos filhos ⊆ rect da coluna).
6. **`keyboard.rs`:** remova a chamada `self.control_strip(ui);` de `keymap_page` (linha ~3256).
   O shell passa a desenhar o strip em todas as abas (lane 2). Não mexa em `app.rs`.
7. **`keyboard.rs`/`magnetic_page.rs`:** status "item desabilitado atual" em `text_muted`
   (não azul). Tabela magnética: cabeçalho na ordem das células (`sel.` antes de `tecla`); índice
   formatado como `"1 · Esc"`; separador decimal vírgula (`2,00 mm`) em toda a tela; remova o
   `DragValue` duplicado de "2.00 mm" (deixe um controle só).
8. **`advanced_form.rs`:** se houver labels/legendas em `text_faint`, use `text_muted`.

## Testes obrigatórios (no próprio crate)
- Contraste: pares de token e de tecla ≥4,5:1 (texto normal) — teste que falha com os valores velhos.
- Layout: em 1440×960, o rect de cada filho do rail ⊆ rect da coluna; a última linha da legenda
  ("Tipo de switch"/4ª linha) tem altura > 0 dentro do clip.
- T/RT: com `show_cap_numbers` desligado, nenhum texto `T `/`RT ` é pintado; ligado, o texto fica
  dentro do rect do cap.
- Cabeçalho da tabela magnética na mesma ordem dos dados.

## Verificação visual (depois do build)
`cargo build -p epomaker-gui` e os testes dos módulos tocados verdes. Recapture só as telas do
escopo com:
`/tmp/visual-review/capture-ui.sh 0 9 lane1` e `/tmp/visual-review/capture-ui.sh 28 32 lane1`
As imagens saem em `/tmp/visual-review/ui-lane1/`. Olhe 02, 05, 06, 29 e 32 com recorte ampliado
(`magick ... -crop ... -resize 300%`) e confirme: legenda das teclas legível, rail sem corte,
T/RT legíveis. Anexe no relatório final os caminhos das provas antes/depois.

## Critério de aceite
Cada item acima com prova (teste verde ou recorte antes/depois). Sem deleção fora do escopo.
Sem regressão nos testes existentes. Relatório com `arquivo:linha` de cada mudança.
