Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 4 — Mouse, testes, Calibração e estados vazios (Macro/Fn/Recuo/Remapeamento)

## Contrato
Refinar a GUI egui existente (tema claro, 1440×960). Corrigir sobreposição no diagrama, larguras
de tabela, pills de progresso, truncamentos e estados vazios sem CTA. Não redesenhar.

## Owner paths (só estes arquivos)
`crates/epomaker-gui/src/mouse_page.rs`, `mouse_diagram.rs`, `mousetest_page.rs`,
`rawtest_page.rs`, `keytest_page.rs`, `calibration_page.rs`, `macro_page.rs`, `fn_page.rs`,
`recoil_page.rs`, `remap_page.rs`.
Ban-list: não toque em `app.rs`, `theme.rs`, `widgets.rs`, `keyboard.rs`, `settings_page.rs`,
`app_tests.rs`, nem em outros. Não commite.

## Fatos medidos
- Remapeamento: "Iniciar assistente" é desenhado **sobre** a linha "esquerdo → eixo magnético…";
  a frase interna (`model.reason`, 8 px) atravessa o diagrama e o botão; hotspots extras
  "9"/"10"/"11" se sobrepõem (10 fica escondido) (`proofs/mouse/23-diagram-locate.png`,
  `23-reason-cross.png`).
- Progresso: em 23 um ponto mint com "1/12"; em 24 um círculo mint grande com "0/2" branco por
  cima (`proofs/mouse/24-progress.png`).
- Tabelas/listras de mouse e teste param em x≈860–1253 num card de ~1410
  (`proofs/mouse/27-event-table.png`).
- Remapeamento/Recuo: a tela inteira é um parágrafo vermelho que manda "selecione no seletor de
  dispositivo", mas não há seletor na página (`ui/20-remap.png`, `ui/19-recoil.png`).
- Macro/Fn/Recuo/Remapeamento: texto solto no topo + 500–660 px de vazio, sem cartão nem CTA
  (`ui/11-macro.png`, `ui/12-fn.png`).
- Calibração: "Enviar RT/anti-…" truncado; "Mudar para Custom…"; seis espaços literais entre
  "Sensitive" e "gravam"; string chinesa "新手配置 (Beginner Configuration)" vaza; botão
  desabilitado "Ler o curso atual" com mint a 50% (`proofs/luz/calib-preset-row.png`).
- Teste de teclado: teclado limitado a 900 px alinhado à esquerda num cartão de 1128; pílulas
  "acesa agora"/"somente leitura" com branco sobre azul; título do cartão repete o da página em 27.
- Teste de mouse: descrição do modo simulação começa no meio de uma linha e a continuação "nada é
  escrito na placa" cai órfã na margem; tabela ocupa metade do cartão.

## Tarefas

1. **`mouse_diagram.rs` — hotspots:** distribua a largura disponível entre os botões extras
   (`(largura - gaps)/n`, largura mínima legível) ou quebre em duas linhas; nenhum hotspot pode
   intersectar outro. Teste: todos os `hotspot_rect` disjuntos e "10"/"11" clicáveis.
2. **`mouse_diagram.rs` — rótulo "roda":** alargue o hotspot ou encurte o rótulo para caber.
3. **`mouse_diagram.rs` — `model.reason`:** remova a pintura de 8 px dentro do corpo do mouse
   (mantenha só a frase abaixo do diagrama) ou faça wrap + clip dentro do corpo. Não pinte a
   mesma frase duas vezes.
4. **`mouse_page.rs` — assistente:** ponha o botão "Iniciar assistente" em linha própria, depois
   da explicação, sem sobrepor texto. Teste de layout: o rect do botão não intersecta os labels.
5. **`mouse_page.rs` — progresso:** unifique as duas barras (mesma altura/raio), tinta escura
   (`p.text`) sobre mint, rótulo fora do trilho (acima ou ao lado). Nada de texto por cima da barra.
6. **`mouse_page.rs` — cards:** a nota "este mouse não oferece zona morta superior…" deve ficar
   dentro do card (padding inferior); "LED do receptor" aparece uma vez só; checkbox com o mesmo
   desenho em todas as linhas (círculo/check consistentes).
7. **Tabelas largura total:** em `mouse_page.rs` e `rawtest_page.rs`, faixa zebrada e coluna de
   ação até a borda do card (24 px), com "Simular"/ações alinhados à direita.
8. **`keytest_page.rs`:** centralize o desenho do teclado no cartão (ou reduza o cartão à largura
   do desenho); pílulas usam a tinta nova de `PillTone::Info` (lane 1) e `text_muted` para as
   legendas; mantenha os badges de leitura no topo.
9. **`mousetest_page.rs` / `rawtest_page.rs`:** título do cartão diferente do título da página
   ("Eventos e controles"); intro/badges no topo; descrição da simulação em linha própria de
   largura total com wrap normal (sem continuação órfã); cabeçalho da tabela na ordem dos dados.
10. **`calibration_page.rs`:** rótulos completos ("Mudar para Custom…" pode virar duas linhas;
    "Enviar RT/anti-toque"); remova os seis espaços literais; remova a string chinesa ou
    apresente-a como nota do fornecedor em inglês legível; botão "Ler o curso atual" desabilitado
    com estilo de disabled (não mint 50%).
11. **Estados vazios com CTA (Macro/Fn):** card com título, explicação e botão "Ligar avançado"
    que faz `self.advanced = true`; nada de texto solto no topo de um vazio.
12. **Recuo/Remapeamento:** card de estado com CTA "Abrir Mouse (fixture CH585)" que faz
    `self.tab = Tab::Mouse; self.enter_mouse_demo();` (ou o método equivalente já existente).
    O texto deixa de mandar "selecione no seletor" sem seletor.
13. **Avisos em vermelho:** instruções/estados informativos (não erro) usam `text_muted`/`text`;
    o vermelho escuro novo (lane 1) fica só para erro real.

## Testes obrigatórios
- Hotspots disjuntos (todos os pares) e todos os botões 5..12 presentes.
- Botão do assistente não intersecta os labels da explicação.
- Rótulo do progresso não intersecta o trilho.
- Zebra/ação da tabela chega a ≤24 px da borda do card em 1440.
- CTA de Macro/Fn seta `advanced = true`; CTA de Recuo/Remapeamento abre Mouse/fixture
  (estado antes/depois).
- Calibração: nenhum label com "…" escondendo objeto ("RT/anti-toque" completa) e ausência da
  string chinesa.

## Verificação visual
`cargo build -p epomaker-gui` + testes verdes. Recapture:
`/tmp/visual-review/capture-ui.sh 11 13 lane4` e `/tmp/visual-review/capture-ui.sh 19 27 lane4`.
Saída em `/tmp/visual-review/ui-lane4/`. Olhe 11, 12, 13, 19, 20, 21, 22, 23, 24, 25, 26, 27 e
anexe os caminhos.

## Critério de aceite
Cada item com prova; sem deleção fora do escopo; sem regressão; relatório com `arquivo:linha`.
