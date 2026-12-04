# Divergências entre o app oficial e o nosso — teste exploratório

Material: capturas oficiais em `re/analysis/ui/shots/` (8 telas) contra capturas do build
atual em `/tmp/shots-drift/` (32 telas, geradas pelo `scripts/screenshots.sh` mais a
boas-vindas e as duas da iluminação). Comparação tela a tela, por conteúdo, não por nome
de aba.

Legenda de severidade: **alta** = o usuário não consegue fazer o que o original faz;
**média** = consegue, por caminho pior ou invisível; **baixa** = cosmético;
**intencional** = regra declarada do projeto (dry-run, recusa de escrita que pode brickar,
aviso de não verificado), não é defeito.

## Defeitos reais encontrados (corrigíveis sem hardware)

### 1. Editor do teclado fica abaixo da dobra na janela padrão — alta

- Original: o mesmo cartão tem o desenho do teclado em cima e, logo abaixo, a faixa de
  abas (`Custom Keys` / `Magnetic Switch Settings` / `Advanced Key Settings` /
  `Other Settings`), o rail lateral, a grade de caracteres e o `Confirm`.
- Nosso: em 1440×960 a área central mostra o teclado e um **vazio** até a barra de status;
  a faixa de abas e o painel de edição existem, mas são empurrados para fora da janela.
  Em 1440×1600 eles aparecem no rodapé, com um vão grande entre o teclado e eles.
- Evidência: `/tmp/shots-drift/01-teclado.png` (vazio) contra `/tmp/kb-tall.png` (abas e
  `Descartar`/`Confirmar` no rodapé). Causa provável: o canvas do teclado consome
  `available_height()` sem teto, então o painel herda só a sobra.
- Consequência: na janela padrão **não há como atribuir função a uma tecla por clique**,
  que é a função central da tela do fornecedor.

### 2. Slot 76 rotulado `RGui` no desenho do teclado — média

- Original: a tecla depois de `/` é `Shift` (o direito).
- Nosso: `crates/epomaker-gui/src/layout.rs:109` rotula o slot 76 como `RGui`, enquanto
  `keygrid.rs:39` já corrige o mesmo slot para Right Shift (HID `0xE5`) e `usage.rs:364`
  usa `0xE5` para Right GUI. Duas fontes discordam no mesmo pixel.
- Consequência: quem seleciona aquela tecla acha que está editando o Shift direito e edita
  outra tecla.

### 3. Botões de ação e opcode cortados na borda direita em Ajustes — média

- Original: botões de ação inteiros, alinhados à direita do cartão.
- Nosso: em `/tmp/shots-drift/08-ajustes.png` os sete botões aparecem como `Sim…` e o
  código da última linha como `0x03 SE…`; o rótulo (`Simular`) fica fora da largura útil.
- Consequência: a ação existe e é executável, mas o usuário não lê o que ela faz.

### 4. Nomes chineses viram quadrados na tela de macro — média para quem lê o original

- Original: `Loop Count`, `Toggle Playback with Assigned Key`, `Press to Play` legíveis.
- Nosso: `Loop (□□)`, `Auto (□□)`, `Press (□□ / Press to Play)`; a nota repete "alias de □□".
- Causa: a fonte embarcada não tem CJK. A decisão de adicionar fonte do sistema é de tema,
  não de protocolo; até lá o rótulo deve citar o nome em inglês e não um quadrado.

## Lacunas de capacidade (declaradas, não bugs)

- **Prévia da iluminação**: o original ancora a tela no desenho do teclado aceso; nós
  mostramos faixa de cor e velocidade e dizemos que a grade por tecla depende do mapa
  tecla→LED, que o registro não publica. Sem prova em hardware não há como desenhar.
- **Camada Fn**: original atribui valor Fn e confirma; nós só lemos (`0x90`). Não existe
  frame de escrita Fn provado — implementar seria inventar byte.
- **Restauração de fábrica**: o original tem botão ativo; nós recusamos com motivo e
  oferecemos o caminho seguro (Restore Key por tecla e presets), porque não há blob de
  padrões por layout/camada.
- **Login/conta/AI/OTA**: chrome do fornecedor, fora de escopo declarado.
- **Bandeja do sistema**: eframe 0.31 não expõe StatusNotifier; recusamos puxar crate nova.

## Diferenças de forma que valem revisão de desenho (não são falha)

- Boas-vindas: o original é um splash (logo, spinner, `Searching for Devices…`) que entra
  sozinho no dispositivo; o nosso abre o shell completo com sidebar, cartão e uma lista
  técnica de enumeração que exige clicar em `Abrir na aba Teclado`.
- Iluminação: original tem grade à esquerda e painel de edição à direita na mesma tela;
  o nosso empilha grade → teclas de ciclo → prévia → brilho/velocidade → presets, então
  ajustar exige rolar.
- Macro: original monta a sequência com `Start Recording`/`Add`/`Clear`/`Fixed Interval`/
  `Loop Count`; o nosso edita uma DSL de texto (`press(C) delay(40)`) com `Gravar`,
  `Inserir texto` e `Apagar macro…`. Ganhamos edição por script, perdemos montagem por
  clique.
- Ajustes: o original tem só `Upgrade` (driver/firmware) e `Startup Options`; nós
  mostramos perfil, debounce, sleep, auto-OS, KB option e report rate. Falta mostrar
  **versão de driver e de firmware** (ler não tem risco) e sobram controles que o
  original põe em outra tela.
- Remapeamento: original tem `Reset Key` e `Travel Calibration` no mesmo painel do
  teclado; os nossos vivem em `Restore Key` e na aba Calibração.

## Veredito

Dezoito divergências sustentadas por imagem em oito telas. Três são defeito de layout ou
de rótulo e se corrigem sem placa: **editor fora da janela**, **slot 76 como RGui** e
**botões cortados em Ajustes**.

### Corrigidos (build de 4/dez, 796 testes na GUI)

- Editor do teclado: o canvas passou a ter teto (520 px, nunca mais de metade da faixa) e o
  painel piso de 300 px; a causa real era dupla, porque a coluna de legenda do switch
  esticava a linha. Em 1440×960 as abas, o rail e `Descartar`/`Confirmar` ficam visíveis;
  a legenda rola dentro da altura da placa.
- Slot 76: `layout.rs` diz `RShift`, e a tabela de usage foi corrigida — `0xE5` é Right
  Shift e `0xE7` Right GUI (HID 1.11 §B.1); os dois estavam trocados, e era isso que fazia
  a captura real (`0xE5`) sair rotulada `RGui`.
- Ajustes: as quatro colunas têm largura reservada calculada da largura útil, o rótulo
  encurta quando falta espaço e o botão não quebra linha; os sete `Simular` e todos os
  opcodes aparecem inteiros em 1440 e em 1024.
- Regressão pinada por 11 testes: altura do painel e da legenda, coerência entre o mapa de
  `layout.rs` e o de `keygrid.rs`, e largura das linhas de Ajustes.

Ressalva registrada: em 1440×960 o conteúdo interno do cartão (grade de caracteres) ainda
é mais alto que a janela, então o rodapé do cartão pede rolagem — os controles exigidos
ficam acima da dobra. As demais são ou declarações nossas com motivo medido
(iluminação por tecla, Fn, restauração de fábrica) ou diferenças de desenho que precisam
de decisão de produto, não de código novo.
