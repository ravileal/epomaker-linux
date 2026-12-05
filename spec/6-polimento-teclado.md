Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 6 — polimento do teclado (P3 C2, C7, C8)

## Contrato
Refinar rótulos e affordances da aba Teclado sem mudar o mapa, o protocolo nem a arquitetura.
Janela de aceite 1440×960.

## Owner paths (só estes)
`crates/epomaker-gui/src/keyboard.rs` e `crates/epomaker-gui/src/app_tests.rs`
(só para ajustar assertivas de texto que as mudanças de rótulo exigirem).
Não commite.

## Tarefas
1. **C2 — idioma:** os rótulos de nav/ação "Combo Keys", "Key Scheme", "Functions",
   "Disable Key", "Reset Key", "Restore Key" e "Extended" aparecem em inglês entre o resto em
   pt-BR. Traduza o texto visível para pt-BR (ex.: "Combo de teclas", "Esquema de teclas",
   "Funções", "Desabilitar tecla", "Restaurar tecla", "Restaurar tecla lida", "Estendido"),
   mantendo o termo do fornecedor no `on_hover_text` para não perder a paridade declarada.
   Ajuste as assertivas de texto em `app_tests.rs` e nos testes do próprio módulo.
2. **C7 — legenda da matriz:** `keyboard.rs:4552` `matrix_strip` pintava chips "0 —", "6 —"…
   sem legenda. Use "0 · transparente" (ou "0 · livre") e adicione uma legenda curta acima da
   matriz explicando o que o travessão/estado significa. Teste: nenhum chip termina em "—" solto.
3. **C8 — scrollbar sem overflow:** a `ScrollArea` do rail (`keyboard.rs:3341`) mostra a barra
   mesmo quando o conteúdo quase não excede. Use
   `egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded` (ou equivalente desta versão do
   egui) nessa scroll area e cubra com teste: com conteúdo curto, nenhuma barra é pintada; com
   conteúdo longo, a barra aparece.

## Testes
- Rótulos visíveis em pt-BR e ausência dos antigosstrings na pintura.
- Chips da matriz com legenda; nenhum "—" isolado.
- Scrollbar: antes/depois medido por teste de pintura (ou recorte com overflow curto/longo).
- `cargo build -p epomaker-gui` e `cargo test -p epomaker-gui --lib` verdes.

## Verificação
Recapture `02`/`03`/`08` com lane `p3keyboard` e confira os rótulos e a matriz na imagem.