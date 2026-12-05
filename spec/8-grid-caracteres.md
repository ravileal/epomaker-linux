Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 8 — grid de caracteres básicos (bug visual P4)

## Contrato
Corrigir o vazamento de texto no grid "Caracteres básicos" da aba Teclado sem mudar o número de
colunas, a seleção de caracteres nem o catálogo de usos. Janela 1440×960.

## Owner paths (só estes)
`crates/epomaker-gui/src/keyboard.rs` e `crates/epomaker-gui/src/widgets.rs`.
Ban-list: `usage.rs`, `app_tests.rs`, todos os outros. Não commite.

## Causa-raiz (já investigada)
- `widgets.rs:583` — `keycap_dual_sized` chama `ui.allocate_exact_size(Vec2::new(44.0, height))`:
  largura fixa, qualquer que seja o rótulo.
- `keyboard.rs:2768-2782` — o grid passa `option.label` direto para a capa.
- `usage.rs:308` — existe a entrada `"Non-US # and ~"` (14 caracteres) no grupo "Símbolos".
- Resultado medido em `/tmp/visual-review/ui-ship/02-keyboard-combo.png`: o texto dessa entrada
  tem ~95 px e vaza ~50 px para fora da capa de 44 px, sobrepondo a tecla vizinha
  (`/tmp/visual-review/proofs/own/chars-port.png`). É o único rótulo longo do grid.

## Tarefa (uma causa, um conserto)
Na renderização do grid (`keyboard.rs`), use um rótulo curto de exibição para entradas cujo texto
não cabe na capa — `"Non-US # and ~"` → `"Intl"` (ou `"Não-US"`) — e mantenha o nome completo no
`on_hover_text` junto com a ação existente ("põe no Combo key, no rascunho da tecla selecionada").
Não altere `usage::CATALOG` nem a largura das outras capas. Se preferir consertar no widget, meça o
texto e limite a capa ao conteúdo, mas sem mudar o ritmo de 6 colunas nem quebrar os outros usos de
`keycap_dual`.

## Teste obrigatório (falha antes, passa depois)
Pinte o grid em egui headless a 1440×960 e colete os retângulos de texto pintados (há helpers em
`app_tests.rs`; escreva o teste dentro de `keyboard.rs` para não editar `app_tests.rs`). Asserções:
- todo retângulo de texto das capas do grid está contido no retângulo da própria capa
  (`text.left() >= cap.left()` e `text.right() <= cap.right()`);
- a capa "Intl"/"Não-US" existe e o hover contém `"Non-US # and ~"`;
- o grid continua com 6 colunas, todas as linhas acima do rodapé, e os pares `1`/`!`, `2`/`@`,
  `3`/`#` intactos.

Antes do fix o teste deve falhar com o texto de 14 caracteres fora da capa; confirme revertendo
temporariamente o conserto.

## Verificação
`cargo build -p epomaker-gui` e `cargo test -p epomaker-gui --lib` verdes. Recapture só a tela 02
com `/tmp/visual-review/capture-ui.sh 2 2 gridfix` e compare o recorte
`/tmp/visual-review/proofs/own/chars-port.png` com o novo. Entregue `arquivo:linha`, o teste e a
prova visual.
