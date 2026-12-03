# epomaker-gui

Janela (egui/eframe) para configurar uma placa EPOMAKER no Linux, construída
**somente** sobre o que já foi provado na HE65 V2 (3151:5030, ROYUAN gen2).

```bash
cargo build -p epomaker-gui
./target/debug/epomaker-gui              # usa a placa conectada
./target/debug/epomaker-gui --demo       # abre na captura real embutida, sem HID
./target/debug/epomaker-gui --mouse-demo --tab mouse --advanced
                                         # tela de mouse com fixture, sem rato
```

A janela tem menu lateral escuro de 265 px com o logo EPOMAKER num bloco branco
no topo e as onze seções (Teclado, Mouse, Teste de teclado, Teste de mouse,
Macro, Fn, Ajustes, Tela, Backup, Configurações locais, Sobre); o item ativo é
uma faixa menta de largura total e o cartão do
dispositivo fica simples no rodapé da trilha (nome, selo e ícone — o detalhe
técnico vive em Sobre). O conteúdo começa numa faixa fina com perfil 1–4 e os
switches `avançado`/`dry-run` alinhados à direita, e a tela Teclado põe o
teclado logo abaixo dela, com a legenda de estados à direita e, embaixo, as
quatro abas em português (Teclas, Chaves Magnéticas, Teclas Avançadas, Outras
Configurações). Para capturas determinísticas: `EPOMAKER_GUI_SELECT=<slot>` abre o
editor numa tecla, `EPOMAKER_GUI_CHOICE=<hex>` escolhe o usage novo,
`EPOMAKER_GUI_EDITOR_TAB=<magnetic|advanced|other>` escolhe a aba e
`EPOMAKER_GUI_SUB=<key-scheme|functions|dual-key>` a linha da subnavegação de
Teclas; `EPOMAKER_GUI_FN_DEMO=1` carrega a camada Fn de exemplo (rotulada
como fixture na tela).

## O que a janela faz

| Área | Comportamento | Verificado em hardware? |
|---|---|---|
| Placas | lista o que a descoberta HID + registry do fabricante resolvem, com par USB, modelo, família e se a coleção de configuração `0xFFFF/2` existe | sim (leitura do HID) |
| Teclado | desenha os 128 slots do perfil escolhido como um teclado 65% (67 teclas, `Common67_beat65`) e rotula cada tecla com o HID usage lido ou "transparente" | sim (leitura de 8 páginas) |
| Editor | catálogo curado de usages: letras, dígitos, símbolos, modificadores, F1–F12, setas, navegação e mídia (consumer), mais "transparente" | — |
| Escrever slot | um frame `0a perfil slot 00 00 01 00 ck` com o valor em 8..12, 10 ms antes, 100 ms depois, releitura da página e comparação | **sim** (`epomaker slot-write`, mesmo fluxo) |
| Backup | API de regiões (schema 2) com captura tolerante: região recusada entra no arquivo com o motivo | **sim** (rodado pela GUI nesta placa) |
| Restaurar | replica um backup pelo mesmo backend de regiões | não — atrás da chave "avançado" |
| Mouse | 14 ajustes do CH585 (DPI até 8 estágios, polling, key response, motion sync, angle tune, always fire, lift-off, debounce, roda, linha, ripple, kill mode, LED do receptor, perfil). A aba só aparece quando o catálogo resolve a placa como mouse CH585 | não — atrás de "avançado", etiqueta na tela |
| Ajustes | perfil ativo, debounce, quatro temporizadores de sleep, auto-OS e KB option (OS/Fn/anti/RT/WASD), lidos por 0x84/0x86/0x89/0x91 | não — atrás de "avançado", etiqueta na tela |
| Teste de teclado | eventos crus do nó evdev da placa (tecla, código, ação, perfil e instante), aberto `O_RDONLY` e nunca agarrado | leitura do kernel; nenhuma escrita existe nesta página |
| Teste de mouse | os mesmos eventos crus para eixos e botões do mouse; sem mouse presente, estado vazio com o motivo | leitura do kernel; nenhuma escrita |
| Configurações locais | lista os `.json` por região e os `.epbak` selados do disco do usuário, confere o arquivo, exporta cópia `create_new` (sobrescrever só com checkbox) e importa o JSON por região pela confirmação e pelo motor de restore | exportação local; importação atrás de "avançado" e da confirmação, com dry-run padrão |
| Keymap inteiro / iluminação / macros | existem no repositório, não na GUI; marcados "não verificado em hardware" e desligados | não |

## Camada visual

`src/theme.rs` guarda o `Theme`: a paleta num struct, a escala de espaçamento
de 4 pt (4/8/12/16/24), os raios (6/10/12/pílula), duas sombras (cartão e
diálogo) e a rampa tipográfica (24/20/16/14/12/11). `Theme::install` publica
`Visuals`, `Style`, `Spacing`, `TextStyle` e `CornerRadius` de uma vez, e
`theme::apply(ctx)` faz isso com o tema padrão.

A paleta é a do app oficial, campo por campo de `re/analysis/ui/DESIGN.md`
(§1.1 tokens, §1.2 cores estruturais, §8.6 o mapeamento): casco `#F9F9F9`,
cartões brancos, trilha lateral `#3E3E34`, cartão de dispositivo `#464646`,
texto `#3E3E3E`, texto mudo `#989898`, acento menta `#74EBD5` (hover
`#58BAA8`), azul `#71A4F1`, vermelho de sistema `#FE4545`, face da tecla
`#3E3E3E`, tecla alterada `#58BAA8`, tecla selecionada `#74EBD5`. Raios 6
(botão/tecla), 12 (cartão/painel) e 16 (pílula); as duas sombras do app
(`0 3px 4px` e `0 -2px 4px`, 10 % de preto) e a rampa 12/14/16/18/20 px. O app
oficial não tem tema escuro (§9), então esta camada também não tem: um
`Theme::official()` só.

`src/widgets.rs` é o vocabulário: cartão (casca, cabeçalho com ações, corpo),
cabeçalho de seção, item de navegação com ícone desenhado a traço (sem emoji),
switch, `pill`, controle segmentado, botão primário e a legenda de estados de
tecla.

`src/keygrid.rs` desenha o teclado: um passo (pitch) por linha, folga
constante de 3 px e larguras em `u` — 1, 1.25, 1.5, 1.75, 2, 2.25 e o espaço de
6.25. O Backspace é desenhado com 2u (a medida da captura continua 1.5u em
`layout.rs`, que é dado medido); com isso a linha numérica soma 15u. A coluna
de setas é alinhada com a linha de baixo, e a tecla em branco que o desenho
65% mostra sem slot na tabela aparece com contorno tracejado, não clicável.

Fontes embutidas com `include_bytes!`, sem download: `Source Han Sans SC`
Regular e Medium — a fonte do próprio app (§2.1), que vem no pacote do
fornecedor e foi reduzida com `pyftsubset` a Latin-1 + Latin Extended-A +
pontuação + setas (79 KB e 80 KB no lugar de 16 MB cada), com os mesmos
contornos. `DejaVu Sans Mono` (`/usr/share/fonts/TTF`) cobre os frames em hex,
onde o avanço fixo mantém as colunas de byte alinhadas.

## Regras que a GUI não quebra

* Nenhuma escrita sem diálogo de confirmação mostrando o frame exato em hex.
* `dry-run` (caixa no topo) mostra o frame e **não abre o dispositivo** — nem
  leitura, nem escrita. A função pura `frame::perform` devolve
  `Verdict::Simulated` sem tocar no `SlotIo`; é o que o teste
  `dry_run_sends_nothing_and_still_shows_the_frame` prova.
* Se a releitura não bater com o valor enviado, a janela diz "A LEITURA DE VOLTA
  NÃO CONFERE" em vermelho e oferece **Restaurar o valor original** (o frame
  reverso, com o mesmo diálogo de confirmação).
* O keymap inteiro, iluminação, macros, configurações e a restauração por região
  ficam visivelmente marcados **não verificado em hardware** e só ligam com a
  chave `avançado`.
* Mouse e Ajustes seguem o mesmo fluxo do slot: ler antes, diálogo com o frame
  exato de 64 bytes, um frame só, 10 ms antes / 100 ms depois, releitura e
  comparação. Um campo cujo `GET` voltou como eco fica **travado para escrita**
  (sem o antes lido não há depois honesto) e aparece com o motivo na tela.
* Em modo demo (`--demo` / `--mouse-demo`) todo valor de Mouse/Ajustes é um
  fixture local, dito na tela; escrever abre o diálogo e simula, nunca envia.

## Grade e ordem dos slots

O firmware não numera os slots na ordem de leitura: `keymap-read` devolve as
teclas na ordem da tabela da placa (Esc, Tab, Caps, LShift, LCtrl, depois 1, Q,
A, LGui, ...). `src/layout.rs` guarda essa ordem medida e a geometria do bloco
65%; o teste `layout_matches_the_real_read` confere cada tecla contra
`REAL_READ_HEX`, o segundo bloco de 512 bytes de
`proofs/gen2-he65v2-slot12-accept.keymap.bin` — uma leitura real, embutida no
crate para o modo `--demo`.

Slots sem tecla física (o rabo dos 128, e as teclas de mídia) aparecem na
"matriz" abaixo do desenho, clicáveis do mesmo jeito.

## Testes

```bash
cargo test -p epomaker-gui
```

Cobrem só a lógica pura, mais a camada visual onde ela é numérica: mapeamento
slot↔grade (contra a captura real), decodificação de usage, o frame que a
interface enviaria (byte a byte contra o frame provado
`0a 00 0c 00 00 01 00 e8 ...`, agora também a partir do diálogo), dry-run sem
envio, mismatch com restauração, e a leitura/recusa de arquivos de backup.

O tema tem teste de snapshot (paleta, escala de espaçamento, raios, sombras,
rampa tipográfica e o `Style` instalado), e a grade tem teste de unidade por
linha: a numérica soma 15u, Tab/home/shift 15,5u/15,5u/14,25u e a inferior
16,75u, com o espaço em 6,25u e nenhuma sobreposição de teclas em nenhuma
largura testada. Nenhum teste abre uma janela.

## Capturas

`screenshots/` é gerado por `scripts/screenshots.sh` (Xvfb em `:97`, ponteiro
parado no canto para não capturar hover, `import -window root` por tela):

| arquivo | tela |
|---|---|
| `01-teclado.png` | Teclado, tecla selecionada, F1 escolhido no editor |
| `02-teclado-avancado.png` | idem com o switch `avançado` ligado |
| `03-confirmacao-slot.png` | diálogo do slot com o frame de 64 bytes em hex |
| `04-macro.png` | Macro (50 slots de 256 bytes) |
| `05-fn.png` | Fn com a camada de exemplo e o segundo rótulo nas teclas |
| `06-mouse.png` | Mouse CH585 (fixture, 14 ajustes) |
| `07-confirmacao-mouse.png` | diálogo de escrita do mouse |
| `08-ajustes.png` | Ajustes do teclado |
| `09-confirmacao-ajuste.png` | diálogo de escrita de ajuste |
| `10-backup.png` | Backup por regiões |
| `11-tela.png` | Tela (frames de tela/OLED, só CLI) |
| `12-sobre.png` | Sobre, com o inventário do que não foi provado |
| `13-key-scheme.png` | Teclas › Esquema de Teclas (aviso honesto do que não existe) |
| `14-functions.png` | Teclas › Funções (idem) |
| `15-dual-key.png` | Teclas › Tecla Dupla (idem) |
| `16-magnetic-switch.png` | aba Chaves Magnéticas (controlador HIT fora do catálogo) |

Duas comparações completam o conjunto:

* `comparacao-app-oficial.png` — o app oficial
  (`re/analysis/ui/shots/01-keyboard-remap.png`, 1441×750) sobre esta janela,
  para conferir a família visual: trilha escura, tela clara, cartões brancos e
  menta como acento;
* `comparacao-antes-depois.png` — a terceira passada visual sobre o estado
  atual, para ver o que mudou de estrutura.

As capturas antigas (`epomaker-gui.png`, `avancado.png`, `backup-regioes.png`,
`confirmacao-frame.png`, `ajustes.png`, `mouse.png`) ficam como estavam, para
comparação lado a lado com a camada anterior.
