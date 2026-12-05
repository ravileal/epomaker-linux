Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 2 — shell (switch global), Iluminação, diálogos e boas-vindas

## Contrato
Refinar a GUI egui existente. O tema, a paleta e a identidade visual ficam; não redesenhe telas.
Janela de aceite 1440×960.

## Owner paths (só estes arquivos)
`crates/epomaker-gui/src/app.rs`, `light_page.rs`, `confirm.rs`, `sysmenu.rs`, `discovery.rs`.
Ban-list: não toque em `theme.rs`, `widgets.rs`, `keyboard.rs`, `settings_page.rs`,
`mouse_page.rs`, `app_tests.rs`, nem em outros arquivos. Não commite.

## Fatos medidos
- O switch "avançado"/"dry-run" só aparece na aba Teclado porque `control_strip` é chamado apenas
  em `keyboard.rs:3256`. Macro/Fn/Tela dizem "ligue no topo" e não têm o switch
  (`ui/11-macro.png`, `ui/12-fn.png`, `ui/15-screen.png`).
- Rodapé de Ajustes: `app.rs:2431` `exact_height(40)` + `settings_page.rs` `add_space(12)` →
  botão "Restaurar padrões de fábrica" cortado em y≈936..960 (`proofs/luz/set-footer.png`).
- Régua preta de ~3 px em y=32–35 sob a barra "Mais", em toda a largura do conteúdo
  (`proofs/mouse/26-top-strip.png`, `proofs/luz/topbar-full.png`); nenhum token é `#000`.
- Diálogos "Confirmar escrita" (`confirm.rs`) e "Reset de fábrica" (`app.rs`) sem scrim; o fundo
  fica 100% claro e clicável (`proofs/kb/O-modal-28.png`).
- Iluminação: "Shining" e a célula "Wave" usam branco sobre mint `#74EBD5` = 1,4:1
  (`proofs/own/light-edit.png`); a linha "Modo de reprodução" é pintada sobre a divisória do
  painel Light Edit (`proofs/own/light-modo.png`); "Restaurar padrão" fica órfão 96 px abaixo do
  card (`proofs/luz/light-footer-area.png`); o selo "AI" está desabilitado mas saturado
  (`proofs/luz/light-footer-buttons.png`).
- Welcome: nota do dispositivo a 4 px do botão "Abrir na aba Teclado"; "Abrir" e "Procurar" com o
  mesmo peso (`proofs/shell/w01-device-right-400.png`); spinner de busca é um traço de ~12 px.

## Tarefas

1. **Switch global:** desenhe o `control_strip` (avançado + dry-run) no shell para **todas** as
   abas, logo abaixo da barra "Mais" (um `TopBottomPanel::top` próprio, ~30 px, quando
   `!welcome`). Mantenha `keyboard.rs` sem a chamada (a lane 1 remove). O strip precisa aparecer
   em Macro, Fn, Tela, Recuo, Remapeamento, Mouse, Ajustes, Backup, Locais, Sobre.
   Nada de duplicar na aba Teclado.
2. **Rodapé de Ajustes:** `exact_height` 40 → 56; remova o `add_space(12)` antes do botão em
   `factory_reset_footer` e garanta 6 px de folga inferior. O botão inteiro (borda + descendentes)
   deve caber em 960. Teste de layout com `painted_text_rects`/rect do botão dentro da janela.
3. **Régua preta:** localize o stroke de ~3 px em y≈32 (não é token do `Palette`; suspeite de
   `TopBottomPanel`/`show_separator_line`/`Frame` herdado) e troque por 1 px `p.border`
   (`#E5E5E5`) ou sombra suave. Dê ao "Mais" um caret de menu (▾) para não parecer aba ativa.
4. **Scrim dos diálogos:** crie um helper que desenhe, antes de cada janela modal, uma `Area` em
   `Order::Foreground` cobrindo `ctx.screen_rect()`, preenchida com `Color32::from_black_alpha(90)`
   e `Sense::click()` para consumir cliques. Aplique em:
   `confirm::show` (Confirmar escrita), `factory_reset_dialog`, `exit_dialog` e
   `window_size_dialog` (app.rs). A janela deve continuar por cima do scrim. Teste: um clique
   dentro do rect do scrim não chega ao widget de trás (use a API de eventos/`interact` disponível).
5. **Iluminação (`light_page.rs`):**
   - tinta do selecionado em `choice_button` e na célula ativa de `effect_grid` → `p.accent_text`
     (ou `p.text`), nunca `Color32::WHITE` sobre `p.accent`.
   - "Modo de reprodução": reposicione a linha para ficar acima da divisória do painel Light Edit
     (a linha divisória hoje passa por trás do select em y≈667). Aumente o padding inferior do
     painel ou mova a linha para o rodapé externo antes de fechar o card.
   - "Restaurar padrão": ancore no rodapé do card (right-aligned, mesma margem de 24 px), com
     ícone de reset desenhado; nada de controle solto 96 px abaixo.
   - selo "AI": se continuar sem função, esconda ou deixe com opacidade/outline de disabled e
     tooltip "em breve"; não pode parecer o botão mais ativo da tela.
   - "Cor": alinhe o rótulo à esquerda sobre os dois botões (hoje centralizado) e mantenha o
     swatch só quando "Custom Color".
6. **Welcome (`discovery.rs`):** 16 px entre a nota do dispositivo e o botão; "Abrir na aba
   Teclado" como `primary_button`, "Procurar dispositivos" como secundário fantasma; spinner de
   busca visível (≥20 px) ou um indicador de progresso com texto.
7. **Card do dispositivo (`app.rs`):** "selecionado (HID)" de `#AEAEAE` para `#C8C8C8`
   (≥4,5:1 sobre `#464646`).

## Testes obrigatórios
- O strip global aparece em `Tab::Macro`, `Tab::Fn`, `Tab::Screen`, `Tab::Settings` (procure os
  textos "avançado"/"dry-run" nos rects pintados pelo shell).
- O botão "Restaurar padrões de fábrica" tem `rect.bottom() <= 954` em 1440×960.
- O scrim existe (pixel escuro no fundo ou flag) e um clique atrás não dispara a ação.
- "Shining"/"Wave" usam tinta `accent_text`/`text` (asserção sobre a cor do texto pintado).
- "Restaurar padrão" tem `rect` dentro do card de Iluminação.
- Welcome: gap entre a nota e o botão ≥12 px (rects).

## Verificação visual
`cargo build -p epomaker-gui` + testes verdes. Recapture as telas afetadas:
`/tmp/visual-review/capture-ui.sh 0 1 lane2` e `/tmp/visual-review/capture-ui.sh 10 18 lane2`
e também `/tmp/visual-review/capture-ui.sh 28 31 lane2`.
Saída em `/tmp/visual-review/ui-lane2/`. Confira 00, 01, 10, 11, 12, 14, 15, 28, 30, 31 e
anexe os caminhos antes/depois.

## Critério de aceite
Cada item com prova (teste ou recorte). Sem deleção fora do escopo. Sem regressão. Relatório com
`arquivo:linha`.
