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
| Keymap inteiro / iluminação / macros | existem no repositório, não na GUI; marcados "não verificado em hardware" e desligados | não |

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

Cobrem só a lógica pura: mapeamento slot↔grade (contra a captura real),
decodificação de usage, o frame que a interface enviaria (byte a byte contra o
frame provado `0a 00 0c 00 00 01 00 e8 ...`), dry-run sem envio, mismatch com
restauração, e a leitura/recusa de arquivos de backup. A UI em si não tem teste
automatizado.

## Capturas

`screenshots/` — janela principal (dry-run com o relatório da última escrita),
diálogo de confirmação com o frame em hex, aba Backup com a tabela de regiões
desta placa, a aba Avançado com os caminhos não verificados, a aba **Mouse**
(14 ajustes, fixture), o diálogo de escrita do mouse, a aba **Ajustes do
teclado** (perfil, debounce, sleep, auto-OS, KB option) e o diálogo de escrita
de ajuste. As capturas novas saem de
`xvfb-run` com `--mouse-demo --tab mouse --advanced` e
`--demo --tab settings --advanced`; o diálogo usa `EPOMAKER_GUI_CONFIRM`.
