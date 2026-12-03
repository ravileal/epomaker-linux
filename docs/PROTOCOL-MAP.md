# Mapa de protocolo — tudo que cada família fala no fio

## Método, fonte e contagem

**Fonte.** Bundle do app oficial `re/vendor/app_v4/resources/app/dist/js/*.js` (1681 chunks,
setup 3.2.31), extraído mecanicamente para `re/analysis/protocol-map/raw-commands.json`:
**138 pares** `(nome, opcode)`, **117 nomes**, **110 opcodes**. Complementos fora do espaço
`FEA_CMD`: `re/vendor/bundle.pretty.js`, `re/vendor/hid-manager.pretty.js`,
`re/vendor/yxt-mouse-sdk.pretty.js` e os quatro relatórios de família em
`re/analysis/protocol-map/by-family/`. **Data da consolidação: 2026-12-03.**

**Por que o mapa é por família.** Os 138 pares não são 138 comandos: o mesmo nome e o mesmo
opcode mudam de significado conforme a família. **20 nomes têm dois opcodes** e **28 opcodes
têm dois nomes**; por isso a chave desta tabela é `(família, comando, opcode)` e nunca o
opcode sozinho. Exemplos que quebram um dicionário global: `0x19` é `SET_LEDPARAM` no
receptor CH585 e `SET_USERGIF` no teclado; `0x09` grava keymap no yc500 e opções de teclado
no gen2; `SET_MACRO` é `0x0B` na base yc500 e `0x16` na classe concreta.

**O que está contado.** **316 linhas** de comando em treze recortes de família: 102 Royuan
(50 gen2 + 52 yc500), 120 CH585/SONIX (87 CH585 + 33 SONIX), 68 OEM SDK/VIA/睿联威
(22 Nex Pro + 7 Nex LITE + 21 VIA + 18 RLW) e 26 das três famílias abertas para fechar a
cobertura de pontos de envio (18 Pan1080, 7 transporte 24G/dongle, 1 áudio A5 5A). Cada linha
é um par `(família, comando, opcode)` com direção, efeito, status nosso e o campo de
evidência — arquivo e linha do nosso código, do bundle ou do artefato de prova.

**Cobertura do corpus.** Dos 138 pares do bundle, 9 não têm linha com o mesmo nome e
opcode: 0 são do chunk `fde61d29.js` (os 46 pares Pan1080 entraram como família própria), 5 do
boot Nordic (`576b698c.js`), 4 do boot OLED (`020f657e.js`, presentes na tabela do receptor
CH585 sob o nome `_OLED_BOOT`), 0 do `9fc7ce46.js` e 0 do `210f50c8.js` — esses dois últimos
entraram em `royuan · gen2` (`SET_LEDONOFF 0x05` e `SET_WANGBA_RESET 0xD6`). O que sobra são
os dois boots, fora deste mapa por escopo (§6). Nenhum par foi descartado por conveniência.

**PROVADO EM HARDWARE** 8 · **IMPLEMENTADO NÃO TESTADO** 275 · **NÃO IMPLEMENTADO** 0 · **RECUSADO COM MOTIVO** 24 · **NÃO EXISTE NESTE MODELO** 1 · **SEMÂNTICA NÃO DETERMINADA** 8 · **soma 316**

**Nota sobre Sonix e OEM/VIA/RLW.** Nenhum dos 138 pares `FEA_CMD_*` pertence a essas
famílias: o app v4 é o app ROYUAN/0x3151, Sonix (`0x0C45`) está fora do catálogo dele, e
OEM SDK/VIA/RLW usam enumeração e transporte próprios. As linhas dessas famílias vêm do
nosso codec, com a citação do upstream ou do vendor — estão marcadas como tal na evidência.

### Como ler o status

| status | significado exato |
|---|---|
| `PROVADO EM HARDWARE` | executado em placa física, com artefato em `proofs/`: leitura de volta, escrita conferida ou resposta real classificada. |
| `IMPLEMENTADO NÃO TESTADO` | o frame existe no nosso código e passa em teste contra vetor/dublê; nunca tocou placa. |
| `NÃO IMPLEMENTADO` | o vendor (ou o upstream) publica o comando e nós não montamos o frame. |
| `RECUSADO COM MOTIVO` | existe caminho que recusa de forma tipada, ou decisão registrada de não enviar; nenhum byte é inventado. |
| `NÃO EXISTE NESTE MODELO` | o firmware daquela variante não implementa o recurso; não é lacuna nossa. |
| `SEMÂNTICA NÃO DETERMINADA` | o opcode existe, mas o efeito não está estabelecido o bastante para implementar sem adivinhar; a linha diz o que medir. |

**Prova física.** Oito comandos estão provados em hardware, todos na HE65 V2
(`3151:5030`, família gen2): `SET_KEYMATRIX 0x0A`, `GET_PROFILE 0x84`, `GET_LEDPARAM 0x87`,
`GET_KEYMATRIX 0x8A`, `GET_USB_VERSION 0x8F`, `GET_FN 0x90`, `SET_MULTI_MAGNETISM 0x65` e
`GET_MULTI_MAGNETISM 0xE5` — `proofs/gen2-he65v2-probe-1.3.json`,
`proofs/gen2-he65v2-slot12-accept.json` e `proofs/gen2-he65v2-magnetic-key12.json`.
Nenhuma outra família tem placa nesta bancada; ausência de prova ali é ausência de bancada.

## Tabela principal — 316 linhas

<!-- BEGIN main-table -->
| família | comando | opcode | direção | efeito | status | evidência |
|---|---|---|---|---|---|---|
| royuan · gen2 | `FEA_CMD_SET_RESERT` | `0x01` | SET | restaura a configuração de fábrica | RECUSADO COM MOTIVO | `royuan-codec/src/config.rs:203` codifica o frame tipado; `epomaker-acceptance/src/blocklist.rs:45-50` recusa em prova |
| royuan · gen2 | `FEA_CMD_SET_REPORT` | `0x03` | SET | muda a taxa de polling | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:137`; único chamador é o vetor `conformance-vectors/src/families/royuan.rs:802` |
| royuan · gen2 | `FEA_CMD_SET_PROFILE` | `0x04` | SET | troca a camada ativa | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:53`; `epomaker-cli/src/profile_cmd.rs:459` |
| royuan · gen2 | `FEA_CMD_SET_DEBOUNCE` | `0x06` | SET | debounce das teclas | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:67-70`; `epomaker-cli/src/royuan_region.rs:1151` |
| royuan · gen2 | `FEA_CMD_SET_LEDPARAM` | `0x07` | SET | retroiluminação por tecla e efeito | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:199`; `epomaker-cli/src/lighting_cmd.rs:293` |
| royuan · gen2 | `FEA_CMD_SET_SLEDPARAM` | `0x08` | SET | luz lateral | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:305`; sem subcomando na CLI, só codec + `conformance-vectors/src/families/royuan.rs:381` |
| royuan · gen2 | `FEA_CMD_SET_KBOPTION` | `0x09` | SET | opções de teclado (SO, Fn, anti-toque, RT, WASD) | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:85`; `epomaker-cli/src/royuan_region.rs:1146` |
| royuan · gen2 | `FEA_CMD_SET_KEYMATRIX` | `0x0a` | SET | grava a keymap: página inteira (10) ou um slot quando byte 2 traz o slot | PROVADO EM HARDWARE | `royuan-codec/src/keymap.rs:481` e `:589`; `proofs/gen2-he65v2-slot12-accept.json` (`opcodes_used` inclui 10, slot 12 escrito e relido) |
| royuan · gen2 | `FEA_CMD_SET_MACRO` | `0x0b` | SET | grava uma macro de 256 B | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/macro_blob.rs:227`; `epomaker-cli/src/royuan_region.rs:1066`; bloqueado em prova (`blocklist.rs:57-62`) |
| royuan · gen2 | `FEA_CMD_SET_USERPIC` | `0x0c` | SET | cor por tecla (126 slots) | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/userpic.rs:219` e `:315`; bloqueado em prova (`blocklist.rs:51-56`) |
| royuan · gen2 | `FEA_CMD_SET_FN` | `0x10` | SET | grava a camada Fn | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/keymap.rs:621`; `epomaker-cli/src/royuan_region.rs:890` |
| royuan · gen2 | `FEA_CMD_SET_SLEEPTIME` | `0x11` | SET | timers de suspensão | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:119` |
| royuan · gen2 | `FEA_CMD_SET_USERGIF` | `0x12` | SET | anima um GIF por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/user_gif.rs:83` monta as 7 páginas `[0x12, frame, página, 1, total, delay]`; golden `royuan-codec/tests/onda_b_golden.rs:374` |
| royuan · gen2 | `FEA_CMD_SET_CMD_AUTOOSEN` | `0x17` | SET | liga a troca automática de SO | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:155`; `epomaker-cli/src/settings_cmd.rs:130` |
| royuan · gen2 | `FEA_CMD_SET_MAGNETISM_REPOR` | `0x1b` | SET | liga/desliga o stream de fluxo magnético | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:40` (`encode_report_stream`); golden `royuan-codec/tests/onda_b_golden.rs:399` |
| royuan · gen2 | `FEA_CMD_SET_MAGNETISM_CAL` | `0x1c` | SET | calibração de curso mínimo (2 s em 1) | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:50` (`encode_calibrate_min`); golden `royuan-codec/tests/onda_b_golden.rs:411` |
| royuan · gen2 | `FEA_CMD_SET_MAGNETISM_MAXIMUM_CALIBRATION` | `0x1e` | SET | calibração de curso máximo | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:59` (`encode_calibrate_max`); golden `royuan-codec/tests/onda_b_golden.rs:425` |
| royuan · gen2 | `FEA_CMD_SET_OLEDOPTION` | `0x22` | SET | painel de sistema no OLED | IMPLEMENTADO NÃO TESTADO | `epomaker-sensors/src/frame.rs:94`; `epomaker-cli/src/stream_cmd.rs:457`; o próprio crate avisa que nunca foi confirmado nesta placa (`stream_cmd.rs:96`) |
| royuan · gen2 | `FEA_CMD_SETTFTLCDDATA` | `0x25` | SET | envia imagem 16-bit ao painel | IMPLEMENTADO NÃO TESTADO | builder em `sonix-codec/src/screen.rs:46`/`:219`; `epomaker-cli/src/screen_cmd.rs:552`. O header vem do serviço de tela do bundle, não da classe gen2 |
| royuan · gen2 | `FEA_CMD_SET_OLEDLUANGAGE` | `0x27` | SET | alterna o idioma do OLED | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:527`; `epomaker-cli/src/screen_cmd.rs:88`. Divergência: nosso `--language` manda 0/1/2 (`screen.rs:492-509`), o corpo gen2 só usa booleano — medir antes de confiar |
| royuan · gen2 | `FEA_CMD_SET_OLEDCLOCK` | `0x28` | SET | acerta o relógio do OLED | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:636`; `epomaker-cli/src/screen_cmd.rs:665` |
| royuan · gen2 | `FEA_CMD_SET_SCREEN_24BITDATA` | `0x29` | SET | envia imagem 24-bit ao painel | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:55`/`:220`; `epomaker-cli/src/screen_cmd.rs:553` |
| royuan · gen2 | `FEA_CMD_SET_SKU` | `0x50` | SET | grava o SKU — o vendor só envia se `company === "TITANHUB"` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/sku.rs:34` (`encode_set_sku`; gate `TITANHUB` em `:25`); golden `royuan-codec/tests/onda_b_golden.rs:439` |
| royuan · gen2 | `FEA_CMD_SET_MULTI_MAGNETISM` | `0x65` | SET | grava o bloco magnético por tecla (2 B por tecla) | PROVADO EM HARDWARE | `royuan-codec/src/magnetic.rs:749`; `proofs/gen2-he65v2-magnetic-key12.json` (1 frame, releitura igual, tecla 12) |
| royuan · gen2 | `FEA_CMD_SET_FLASHCHIPERASSE` | `0xac` | SET | limpa a tela do painel; o mesmo 0xAC é o erase do flash do receptor | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:595` monta o frame e `epomaker-cli/src/screen_cmd.rs:768` o envia, conferindo o ACK `AC AA AA 55 55`; o uso destrutivo (erase do flash) fica fora de escopo (§6) |
| royuan · gen2 | `FEA_CMD_GET_RF_VERSION` | `0x80` | GET | versão do firmware RF | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:172`; único chamador é o vetor `conformance-vectors/src/families/royuan.rs:830` |
| royuan · gen2 | `FEA_CMD_GET_REPORT` | `0x83` | GET | lê a taxa de polling | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:1106` (`decode_report_rate`); entra em `read_plan` (`read.rs:884`) |
| royuan · gen2 | `FEA_CMD_GET_PROFILE` | `0x84` | GET | lê a camada ativa | PROVADO EM HARDWARE | `royuan-codec/src/read.rs:960`; `proofs/gen2-he65v2-probe-1.3.json` (2 respostas + colisão do perfil 0 documentada) |
| royuan · gen2 | `FEA_CMD_GET_LEDONOFF` | `0x85` | GET | semântica não determinada | SEMÂNTICA NÃO DETERMINADA | sem accessor; o getter do vendor se chama `getKbPowerSaveMode` (`base_1ce4de03.pretty.js:1265-1268`) e o SET equivalente devolve `!1` (`:1269`) |
| royuan · gen2 | `FEA_CMD_GET_DEBOUNCE` | `0x86` | GET | lê o debounce | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:970`; `epomaker-cli/src/profile_cmd.rs:292` |
| royuan · gen2 | `FEA_CMD_GET_LEDPARAM` | `0x87` | GET | lê a retroiluminação | PROVADO EM HARDWARE | `royuan-codec/src/led.rs:224`; `proofs/gen2-he65v2-probe-1.3.json` (frame `87 …` respondido) |
| royuan · gen2 | `FEA_CMD_GET_SLEDPARAM` | `0x88` | GET | lê a luz lateral | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:329`; só codec |
| royuan · gen2 | `FEA_CMD_GET_KBOPTION` | `0x89` | GET | lê as opções de teclado | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:995`; `epomaker-cli/src/settings_cmd.rs:409` |
| royuan · gen2 | `FEA_CMD_GET_KEYMATRIX` | `0x8a` | GET | lê a keymap | PROVADO EM HARDWARE | `royuan-codec/src/read.rs:884` + `keymap.rs:530`; `proofs/gen2-he65v2-slot12-accept.json` (64 páginas lidas) e `probe-1.3` (páginas 0 e 7) |
| royuan · gen2 | `FEA_CMD_GET_MACRO` | `0x8b` | GET | lê uma macro | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/macro_blob.rs:291` e `:359`; `epomaker-cli/src/royuan_region.rs:583` |
| royuan · gen2 | `FEA_CMD_GET_USERPIC` | `0x8c` | GET | lê a cor por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/userpic.rs:380`; só codec |
| royuan · gen2 | `FEA_CMD_GET_USB_VERSION` | `0x8f` | GET | identifica a placa | PROVADO EM HARDWARE | `royuan-codec/src/read.rs:932`; `proofs/gen2-he65v2-probe-1.3.json` e `slot12-accept` (`8f 59 0d …`) |
| royuan · gen2 | `FEA_CMD_GET_FN` | `0x90` | GET | lê a camada Fn | PROVADO EM HARDWARE | `royuan-codec/src/fn_layer.rs:55`/`:158`; `proofs/gen2-he65v2-probe-1.3.json` (8 páginas, 6 e 7 vazias) |
| royuan · gen2 | `FEA_CMD_GET_SLEEPTIME` | `0x91` | GET | lê os timers | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:1034`; `epomaker-cli/src/profile_cmd.rs:299` |
| royuan · gen2 | `FEA_CMD_GET_CMD_AUTOOSEN` | `0x97` | GET | lê o auto-OS | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:160`; `epomaker-cli/src/profile_cmd.rs:308` |
| royuan · gen2 | `FEA_CMD_GETTFTLCDDATA` | `0xa5` | GET | pede a leitura de um quadro 16-bit | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:129` (`encode_read`, quadro RGB565); golden `royuan-codec/tests/onda_b_golden.rs:453` |
| royuan · gen2 | `FEA_CMD_GET_SCREEN_24BITDATA` | `0xa9` | GET | pede a leitura de um quadro 24-bit | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:129` (`encode_read`, quadro RGB888); golden `royuan-codec/tests/onda_b_golden.rs:469` |
| royuan · gen2 | `FEA_CMD_GETOLED_VERSION` | `0xad` | GET | versão do painel OLED | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:184` (`encode_oled_version`) com decoder em `:194`; golden `royuan-codec/tests/onda_b_golden.rs:488` |
| royuan · gen2 | `FEA_CMD_GETMLED_VERSION` | `0xae` | GET | versão do módulo de LED | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:189` (`encode_mled_version`) com decoder em `:207`; golden `royuan-codec/tests/onda_b_golden.rs:510` |
| royuan · gen2 | `FEA_CMD_GET_SKU` | `0xd0` | GET | lê o SKU (vendor: só TITANHUB) | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:586` e `:1112`; entra no plano de leitura (`read.rs:884`) |
| royuan · gen2 | `FEA_CMD_GET_MULTI_MAGNETISM` | `0xe5` | GET | lê o bloco magnético | PROVADO EM HARDWARE | `royuan-codec/src/magnetic.rs:804`; `proofs/gen2-he65v2-magnetic-key12.json` e `probe-1.3` comentado (`c8 00 …`) |
| royuan · gen2 | `FEA_CMD_GET_FEATURE_LIST` | `0xe6` | GET | descobre recursos do modelo | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:591` e `:1119`; `read_plan` (`read.rs:884`) |
| royuan · gen2 | `FEA_CMD_SET_LEDONOFF` | `0x05` | SET | byte 3 igual a 1 ou 0; o vendor chama o método de `setKbPowerSaveMode` | SEMÂNTICA NÃO DETERMINADA | `9fc7ce46.js@233`; falta medir se o byte 3 desliga o LED ou entra em power-save — o GET 0x85 carrega a mesma dúvida |
| royuan · gen2 | `sendSyncColor` | `0x0f` | SET | páginas de 56 B de cor sincronizada: `[0x0F, 1, página, 56, último]`; sem constante no vendor | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/sync_color.rs:36` (`encode_page`, gated por `0x8F[11]` em `:18`); golden `royuan-codec/tests/onda_b_golden.rs:527` |
| royuan · gen2 | `OTA_0xBA` | `0xba` | SET | handshake do upgrade: `[0xBA, 0xC0, páginas]` e `[0xBA, 0xC2, checksum]`, resposta com 0x55 | RECUSADO COM MOTIVO | `b50099e8.js@305` e `@546`; OTA fora de escopo por decisão (§6) |
| royuan · yc500 | `FEA_CMD_SET_MACRO` | `0x16` | SET | grava uma macro de 256 B | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/macro_blob.rs:227`; `epomaker-cli/src/royuan_region.rs:1066`; bloqueado em prova (`epomaker-acceptance/src/blocklist.rs:39-44`) |
| royuan · yc500 | `FEA_CMD_GET_MACRO` | `0x8b` | GET | lê uma macro | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/macro_blob.rs:291` |
| royuan · yc500 | `FEA_CMD_GET_REV` | `0x80` | GET | versão de firmware | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:172` (`Family::Yc500.revision()` = 0x80) |
| royuan · yc500 | `FEA_CMD_SET_PROFILE` | `0x05` | SET | troca a camada ativa | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:53`; `epomaker-cli/src/profile_cmd.rs:459`. O codec manda o perfil cru — o `*4` do vendor (`yc500_a44a7b2b.pretty.js:285`) não está modelado |
| royuan · yc500 | `FEA_CMD_GET_PROFILE` | `0x85` | GET | lê a camada ativa | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:960`; `epomaker-cli/src/profile_cmd.rs:284`. Defeito: `decode_profile` fixa `0x84` no `classify_echo` (`read.rs:960-962`), então a resposta `0x85` seria recusada — implementado com o número errado, não ausente |
| royuan · yc500 | `FEA_CMD_SET_DEBOUNCE` | `0x11` | SET | debounce | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:67-69`; `epomaker-cli/src/royuan_region.rs:1151` |
| royuan · yc500 | `FEA_CMD_GET_DEBOUNCE` | `0x91` | GET | lê o debounce | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:970` (`family.debounce_get()`) |
| royuan · yc500 | `FEA_CMD_SET_USERPIC` | `0x0c` | SET | cor por tecla (128 slots) | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/userpic.rs:219`; bloqueado em prova (`blocklist.rs:33-38`) |
| royuan · yc500 | `FEA_CMD_GET_USERPIC` | `0x8c` | GET | lê a cor por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/userpic.rs:380` |
| royuan · yc500 | `FEA_CMD_SET_KEYMATRIX` | `0x09` | SET | grava a keymap inteira | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/keymap.rs:481-499` e `:310` |
| royuan · yc500 | `FEA_CMD_GET_KEYMATRIX` | `0x89` | GET | lê a keymap | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:884`; `keymap.rs:530`. Atenção: `0x89` é `GET_KBOPTION` no gen2 |
| royuan · yc500 | `FEA_CMD_SET_FN` | `0x10` | SET | grava a camada Fn | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/keymap.rs:481` (ramo yc500, `LayerKind::Fn`) |
| royuan · yc500 | `FEA_CMD_GET_FN` | `0x90` | GET | lê a camada Fn | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/fn_layer.rs:55` |
| royuan · yc500 | `FEA_CMD_GET_KBOPTION` | `0x86` | GET | lê as opções de teclado | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/kboption.rs:146` (`encode_get`) com decoder em `:156`; golden `royuan-codec/tests/onda_b_golden.rs:574` |
| royuan · yc500 | `FEA_CMD_SET_LEDPARAM` | `0x07` | SET | retroiluminação | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:199` (velocidade yc500 = 5 - host, `led.rs:110`); `epomaker-cli/src/lighting_cmd.rs:293` |
| royuan · yc500 | `FEA_CMD_GET_LEDPARAM` | `0x87` | GET | lê a retroiluminação | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:224` |
| royuan · yc500 | `FEA_CMD_SET_RESERT` | `0x02` | SET | factory reset | RECUSADO COM MOTIVO | `royuan-codec/src/config.rs:203`; `blocklist.rs:27-32` |
| royuan · yc500 | `FEA_CMD_SET_SLEEPTIME` | `0x12` | SET | timers de suspensão | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:119` |
| royuan · yc500 | `FEA_CMD_GET_SLEEPTIME` | `0x92` | GET | lê os timers | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:1034` — mas o decoder lê 8..16; o yc500 devolve em 1..8 (`yc500_a44a7b2b.pretty.js:62-65`). Divergência a corrigir antes de usar |
| royuan · yc500 | `FEA_CMD_SET_SLEDPARAM` | `0x08` | SET | luz lateral | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:305`; só codec |
| royuan · yc500 | `FEA_CMD_GET_SLEDPARAM` | `0x88` | GET | lê a luz lateral | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs:329` |
| royuan · yc500 | `FEA_CMD_SET_KBOPTION` | `0x06` | SET | opções de teclado em bitfield | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/kboption.rs:129` (`encode_set`, bitfield yc500 de 8 flags); golden `royuan-codec/tests/onda_b_golden.rs:557` |
| royuan · yc500 | `FEA_CMD_SET_OLEDWEATHER` | `0x2a` | SET | previsão do tempo no OLED | IMPLEMENTADO NÃO TESTADO | `epomaker-cli/src/extras_cmd.rs:522` monta o frame de 64 B (`frame[0] = 0x2A`, até 3 previsões em 8..14) com checksum; golden `royuan-codec/tests/onda_b_golden.rs:591` |
| royuan · yc500 | `FEA_CMD_GETMLED_VERSION` | `0xae` | GET | versão do módulo de LED | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:189` (`encode_mled_version`) com decoder em `:207`; golden `royuan-codec/tests/onda_b_golden.rs:610` |
| royuan · yc500 | `FEA_CMD_GETOLED_VERSION` | `0xad` | GET | versão do painel | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:184` (`encode_oled_version`) com decoder em `:194`; golden `royuan-codec/tests/onda_b_golden.rs:601` |
| royuan · yc500 | `FEA_CMD_SET_CMD_AUTOOSEN` | `0x17` | SET | liga o auto-OS | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:155`; `epomaker-cli/src/settings_cmd.rs:130` |
| royuan · yc500 | `FEA_CMD_GET_CMD_AUTOOSEN` | `0x97` | GET | lê o auto-OS | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs:160` |
| royuan · yc500 | `FEA_CMD_SET_KEYMATRIX_SIMPLE` | `0x13` | SET | grava um único slot | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/keymap.rs:552` (`Family::Yc500.single_slot_set(false)` = 0x13, `opcodes.rs:155`) |
| royuan · yc500 | `FEA_CMD_SET_FN_SIMPLE` | `0x15` | SET | grava um slot da camada Fn | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/keymap.rs:552` (`single_slot_set(true)` = 0x15) |
| royuan · yc500 | `FEA_CMD_SET_USERGIFSTART` | `0x18` | SET | inicia a gravação do GIF | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/user_gif.rs:72` (`encode_start`, só yc500); golden `royuan-codec/tests/onda_b_golden.rs:620` |
| royuan · yc500 | `FEA_CMD_SET_USERGIF` | `0x19` | SET | anima um GIF por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/user_gif.rs:83` (`encode_page`, ramo yc500 `[0x19, página, frame, total, delay]`); golden `royuan-codec/tests/onda_b_golden.rs:629` |
| royuan · yc500 | `FEA_CMD_GETTFTLCDDATA` | `0xa5` | GET | lê um quadro do painel | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:129` (`encode_read`, quadro RGB565); golden `royuan-codec/tests/onda_b_golden.rs:653` |
| royuan · yc500 | `FEA_CMD_GET_SCREEN_24BITDATA` | `0xa9` | GET | lê um quadro 24-bit | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/screen_data.rs:129` (`encode_read`, quadro RGB888); golden `royuan-codec/tests/onda_b_golden.rs:669` |
| royuan · yc500 | `FEA_CMD_SETTFTLCDDATA` | `0x25` | SET | envia imagem 16-bit | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:219`; `epomaker-cli/src/screen_cmd.rs:552` |
| royuan · yc500 | `FEA_CMD_SET_SCREEN_24BITDATA` | `0x29` | SET | envia imagem 24-bit | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:220`; `epomaker-cli/src/screen_cmd.rs:553` |
| royuan · yc500 | `FEA_CMD_SET_OLEDCLOCK` | `0x28` | SET | acerta o relógio do OLED | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:636`; `epomaker-cli/src/screen_cmd.rs:665` |
| royuan · yc500 | `FEA_CMD_SET_OLEDOPTION` | `0x22` | SET | painel de sistema no OLED | IMPLEMENTADO NÃO TESTADO | `epomaker-sensors/src/frame.rs:94`; `epomaker-cli/src/stream_cmd.rs:457` |
| royuan · yc500 | `FEA_CMD_SET_OLEDLUANGAGE` | `0x27` | SET | alterna o idioma do OLED | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:527`; divergência 0/1/2 vs booleano, como no gen2 |
| royuan · yc500 | `FEA_CMD_SET_FLASHCHIPERASSE` | `0xac` | SET | limpa a tela do painel; o mesmo 0xAC é o erase do flash do receptor | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:595` monta o frame e `epomaker-cli/src/screen_cmd.rs:768` o envia, conferindo o ACK `AC AA AA 55 55`; o uso destrutivo (erase do flash) fica fora de escopo (§6) |
| royuan · yc500 | `FEA_CMD_SET_MAGNETISM_REPOR` | `0x1b` | SET | liga o stream de fluxo magnético | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:40` (`encode_report_stream`); golden `royuan-codec/tests/onda_b_golden.rs:684` |
| royuan · yc500 | `FEA_CMD_SET_MAGNETISM_CAL` | `0x1c` | SET | calibração de curso mínimo | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:50` (`encode_calibrate_min`); golden `royuan-codec/tests/onda_b_golden.rs:693` |
| royuan · yc500 | `FEA_CMD_SET_MAGNETISM_MAXIMUM_CALIBRATION` | `0x1e` | SET | calibração de curso máximo | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:59` (`encode_calibrate_max`); golden `royuan-codec/tests/onda_b_golden.rs:702` |
| royuan · yc500 | `FEA_CMD_GET_MAGNETISM_CALMAX` | `0x9e` | GET | lê o valor de calibração máximo por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:356` (`MagnetismCalMax`); aqui o número é o do vendor, não um palpite |
| royuan · yc500 | `FEA_CMD_GET_MAGNETISM_CAL` | `0x9c` | GET | lê o valor de calibração mínimo por tecla | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/read.rs:355` |
| royuan · yc500 | `FEA_CMD_GET_MULTI_MAGNETISM` | `0xe5` | GET | lê o bloco magnético | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetic.rs:804` (mesmo codec do gen2, que é o provado) |
| royuan · yc500 | `FEA_CMD_SET_MULTI_MAGNETISM` | `0x65` | SET | grava o bloco magnético | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetic.rs:749`; mesma prova gen2, mas o `sub` do yc500 não foi medido nesta placa |
| royuan · yc500 | `FEA_CMD_SET_KEY_MAGNETISM_MODE` | `0x1d` | SET | modo de sensibilidade global do eixo | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:119` (`encode_key_mode`, 4 modos); golden `royuan-codec/tests/onda_b_golden.rs:711` |
| royuan · yc500 | `FEA_CMD_GET_KEY_MAGNETISM_MODE` | `0x9d` | GET | lê o modo de sensibilidade | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/magnetism_ctl.rs:132` (`decode_key_mode`, byte 1 em 0..=3); golden `royuan-codec/tests/onda_b_golden.rs:724` |
| royuan · yc500 | `FEA_CMD_SET_REPORT` | `0x04` | SET | taxa de polling só no Yc3121 8K: `[0x04, perfil, código]`, com 8000→0, 4000→1, 2000→2, 1000→3, 500→4, 125→5 | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/report_rate.rs:42` (`encode_set`; escala yc500 em `:81`); golden `royuan-codec/tests/onda_b_golden.rs:743` |
| royuan · yc500 | `FEA_CMD_GET_REPORT` | `0x84` | GET | lê a taxa: `[0x84, perfil]`, resposta com o código no byte 2 | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/report_rate.rs:60` (`encode_get`) com decoder em `:70`; golden `royuan-codec/tests/onda_b_golden.rs:761` |
| royuan · yc500 | `FEA_CMD_GET_REV` | `0xf0` | GET | versão USB no Yc3121, onde a constante sobrescreve 0x80 por 0xF0 | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/report_rate.rs:135` (`encode_legacy_revision`) com decoder em `:146`; golden `royuan-codec/tests/onda_b_golden.rs:780` |
| royuan · yc500 | `FEA_CMD_SET_MACRO` | `0x0b` | SET | macro em 5 páginas de 56 B na classe base: `[0x0B, perfil, 0, 1, página]` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/macro_blob.rs:301` (`encode_legacy_yc500_page`, opcode 0x0B da base); golden `royuan-codec/tests/onda_b_golden.rs:801` |
| CH585 · mouse | `SET_BUTTON` | `0x00` | SET | grava a função de uma tecla do `defaultMatrix` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/buttons.rs:222` |
| CH585 · mouse | `SET_ALL_BUTTONS` | `0x01` | SET | grava a matriz inteira em 2 páginas de 56 B | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:54` (`set_all_buttons`, 2 páginas de 56 B); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_PROFILE` | `0x02` | SET | troca o perfil onboard ativo | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:114` |
| CH585 · mouse | `SET_MACRO` | `0x03` | SET | grava uma página do macro (até 5) | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/macro_slots.rs:52` |
| CH585 · mouse | `SET_DEBOUNCE` | `0x04` | SET | debounce das teclas do mouse | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:61` |
| CH585 · mouse | `SET_WHEEL_RELEASE_TIME` | `0x05` | SET | tempo de liberação do clique da roda | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:67` |
| CH585 · mouse | `SET_24G_SLEEP_TIME` | `0x06` | SET | sleep no modo 2.4 GHz | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:65` (`set_sleep_24g`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_BT_SLEEP_TIME` | `0x07` | SET | sleep no modo Bluetooth | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:71` (`set_sleep_bt`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_POLLING_RATE` | `0x08` | SET | taxa de report | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/report_rate.rs:144` |
| CH585 · mouse | `SET_RECOIL_MACRO` | `0x09` | SET | macro de recuo ("anti-recoil") | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:100` (`set_recoil_page`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_DOWNCOUNT` | `0x0B` | SET | Always Fire / contagem regressiva | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:75` |
| CH585 · mouse | `SET_KEY_RESPONSE` | `0x0C` | SET | latência de resposta da tecla; o hub chama o mesmo byte de Stable/Extreme (`opcodes.rs:54-56`) | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:80` |
| CH585 · mouse | `SET_24G_TRUE_8K` | `0x0D` | SET | liga o 8K real no 2.4 GHz: `[0x0D, 1 ou 0]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:92` (`set_true_8k`), opcode em `opcodes.rs:64`; golden `ch585-codec/tests/onda_d.rs:52` |
| CH585 · mouse | `RESET_MOUSE` | `0x0E` | SET | reinicia o mouse (vendor dorme 300 ms) | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:126` |
| CH585 · mouse | `SET_SENSOR_DPI` | `0x10` | SET | grava os 8 estágios de DPI com cor | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/dpi.rs:246` |
| CH585 · mouse | `SET_LIFT_CUTOFF` | `0x11` | SET | altura de lift-off | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:216` |
| CH585 · mouse | `SET_LINE_CORRECTION` | `0x12` | SET | correção de linha | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:232` |
| CH585 · mouse | `SET_RIPPLE_CONTROL` | `0x13` | SET | ripple control | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:240` |
| CH585 · mouse | `SET_MOTION_SYNC` | `0x14` | SET | motion sync | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:248` |
| CH585 · mouse | `SET_FPS_20000` | `0x15` | SET | 20 000 FPS do sensor; na EM5 PRO a UI chama o mesmo bit de Kill Mode (`opcodes.rs:70-73`) | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:256` |
| CH585 · mouse | `SET_MOUSE_LIGHT_PARAM` | `0x17` | SET | LED do corpo do mouse | RECUSADO COM MOTIVO | `ch585-codec/src/unsupported.rs:34` e `:92` recusam o payload |
| CH585 · mouse | `SET_ANGLE_TUNE` | `0x18` | SET | angle tune em complemento de dois | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:277` |
| CH585 · mouse | `SET_ALL_PARAMS_0` | `0x1F` | SET | grava perfil, debounce, roda, sleeps, taxa, LOD, correções, 8 taxas e latência num frame só | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:201` (`set_all_params_0`, struct `AllParams0`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `ENTER_BOOTLOADER` | `0x7F` | SET | entra no bootloader; não está na classe do app v4, só na tabela do hub | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:135`, `transport.rs:193` |
| CH585 · mouse | `GET_BUTTON` | `0x80` | GET | lê uma tecla; no fio o pedido é o `GET_ALL_BUTTONS 0x81`, porque o vendor nunca envia `0x80` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/buttons.rs:278` (`query_one` monta `[0x81, perfil, 1]`) e `:291` (`parse_one`); golden `ch585-codec/tests/onda_d.rs:144` |
| CH585 · mouse | `GET_ALL_BUTTONS` | `0x81` | GET | lê a matriz de botões | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/buttons.rs:232` |
| CH585 · mouse | `GET_PROFILE` | `0x82` | GET | perfil ativo | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:93` |
| CH585 · mouse | `GET_MACRO` | `0x83` | GET | lê o macro | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/macro_slots.rs:83` |
| CH585 · mouse | `GET_DEBOUNCE` | `0x84` | GET | debounce atual | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:102` |
| CH585 · mouse | `GET_WHEEL_RELEASE_TIME` | `0x85` | GET | liberação da roda | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:102` |
| CH585 · mouse | `GET_24G_SLEEP_TIME` | `0x86` | GET | sleep 2.4 GHz | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:77` (`get_sleep_24g`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_BT_SLEEP_TIME` | `0x87` | GET | sleep Bluetooth | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:82` (`get_sleep_bt`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_POLLING_RATE` | `0x88` | GET | taxa atual | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/report_rate.rs:136` |
| CH585 · mouse | `GET_RECOIL_MACRO` | `0x89` | GET | macro de recuo | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:124` (`get_recoil`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_BATTERY` | `0x8A` | GET | bateria | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:13` |
| CH585 · mouse | `GET_DOWNCOUNT` | `0x8B` | GET | Always Fire | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:102` |
| CH585 · mouse | `GET_KEY_RESPONSE` | `0x8C` | GET | latência da tecla | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:127` |
| CH585 · mouse | `GET_24G_TRUE_8K` | `0x8D` | GET | 8K real ligado, lido com igualdade em 1 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/performance.rs:98` (`get_true_8k`) e `:108` (`parse_true_8k`); golden `ch585-codec/tests/onda_d.rs:68` |
| CH585 · mouse | `GET_VERSION_AND_ID` | `0x8F` | GET | versão e ID do mouse | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs:31` |
| CH585 · mouse | `GET_SENSOR_DPI` | `0x90` | GET | blocos de DPI | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/dpi.rs:237` |
| CH585 · mouse | `GET_LIFT_CUTOFF` | `0x91` | GET | lift-off | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:315` |
| CH585 · mouse | `GET_LINE_CORRECTION` | `0x92` | GET | correção de linha | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:320` |
| CH585 · mouse | `GET_RIPPLE_CONTROL` | `0x93` | GET | ripple | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:320` |
| CH585 · mouse | `GET_MOTION_SYNC` | `0x94` | GET | motion sync | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:320` |
| CH585 · mouse | `GET_FPS_20000` | `0x95` | GET | 20K FPS / Kill Mode | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:320` |
| CH585 · mouse | `GET_MOUSE_LIGHT_PARAM` | `0x97` | GET | LED do corpo do mouse | RECUSADO COM MOTIVO | `ch585-codec/src/unsupported.rs:34` (lector existe no vendor; a crate recusa) |
| CH585 · mouse | `GET_ANGLE_TUNE` | `0x98` | GET | angle tune | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/sensor.rs:325` |
| CH585 · mouse | `GET_KEY_MODULE` | `0x99` | GET | nenhum: o campo é declarado e nunca usado na classe do mouse | SEMÂNTICA NÃO DETERMINADA | `ch585-codec/src/opcodes.rs:207` lê `0x99` como LED do receptor, não como módulo de teclas |
| CH585 · mouse | `GET_ALL_PARAMS_0` | `0x9F` | GET | lê o bloco inteiro num frame | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/mouse_basic.rs:222` (`get_all_params_0`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_MAG_AXIS_TOP_CAL` | `0x40` | SET | calibração do topo do eixo magnético: `[0x40, valor]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:86` (`set_top_calibration`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_MAG_AXIS_BOTTOM_CAL` | `0x41` | SET | calibração da base do eixo magnético: `[0x41, valor]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:91` (`set_bottom_calibration`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_RELEASE_TRAVEL` | `0x42` | SET | nível de liberação por lado: esquerda em `[1, valor]`, direita em `[3, valor]`, ou as duas | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:97` (`set_release_travel`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_PRESS_TRAVEL` | `0x43` | SET | nível de pressionamento por lado, mesmo leiaute do 0x42 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:103` (`set_press_travel`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_RT_INTERVAL` | `0x44` | SET | intervalo do rapid trigger por lado: `[1, valor]` ou `[3, valor]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:109` (`set_rt_interval`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_RT_ENABLE` | `0x45` | SET | liga ou desliga o rapid trigger por lado | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:115` (`set_rt_enable`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_KEY_TRAVEL` | `0x46` | SET | frame de 64 B só com o opcode e corpo zerado, à espera de ACK; o nome diz "obter curso" mas o método é de escrita | SEMÂNTICA NÃO DETERMINADA | `82819faf.js@4025` (`set获取按键行程`); falta captura da resposta e de quem inicia o stream |
| CH585 · mouse | `SET_LEVEL_AUTO_REPORT` | `0x47` | SET | `[0x47, 0 ou 1]` liga o upload automático quando o nível muda | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:132` (`set_level_auto_report`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_HAPTIC_STRENGTH` | `0x48` | SET | intensidade do motor háptico por lado: `[1, valor]` ou `[3, valor]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:138` (`set_haptic_strength`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `SET_CLEAR_BINDING` | `0x6e` | SET | `[0x6E, 0xAA, 0x55, bt, 24g]` limpa os vínculos e liga ou desliga BT e 24G | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:152` (`clear_binding`, `6E AA 55 bt 24g`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_MAG_AXIS_TOP_CAL` | `0xc0` | GET | lê ADC esquerdo e direito como u16 e as flags de calibração 0xAA | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:161` (`get_top_calibration`) com decoder em `:215`; golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_MAG_AXIS_BOTTOM_CAL` | `0xc1` | GET | mesmo leiaute do 0xC0, para a base | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:166` (`get_bottom_calibration`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_RELEASE_TRAVEL` | `0xc2` | GET | esquerda no byte 1 e direita no byte 2 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:171` (`get_release_travel`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_PRESS_TRAVEL` | `0xc3` | GET | leitura do pressionamento com piso 1 em cada lado | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:176` (`get_press_travel`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_RT_INTERVAL` | `0xc4` | GET | leitura do intervalo do rapid trigger, piso 1 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:181` (`get_rt_interval`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_RT_ENABLE` | `0xc5` | GET | estado do rapid trigger por lado | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:186` (`get_rt_enable`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · mouse | `GET_HAPTIC_STRENGTH` | `0xc8` | GET | intensidade do motor nos bytes 1 e 2 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/magnetic.rs:191` (`get_haptic_strength`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `SET_LEDPARAM` | `0x19` | SET | LED do receptor | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver_led.rs:88` |
| CH585 · receptor | `GET_LEDPARAM` | `0x99` | GET | lê o LED do receptor | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver_led.rs:109` |
| CH585 · receptor | `SET_RESERT` | `0x1A` | SET | o vendor chama de reset; o hub chama `0x1A` de `RESET_RECEIVER_LED` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver_led.rs:175`, `transport.rs:188` |
| CH585 · receptor | `GETOLED_VERSION` | `0xAD` | GET | versão da tela | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:780` |
| CH585 · receptor | `GETTFTLCDDATA` | `0xA5` | GET | lê um quadro RGB565 da tela | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver.rs:98` (`get_tft_lcd_data`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `GET_SCREEN_24BITDATA` | `0xA9` | GET | lê um quadro 24-bit | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver.rs:103` (`get_screen_24bit_data`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `SETTFTLCDDATA` | `0x25` | SET | grava um pedaço RGB565 | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:196` e `:363` |
| CH585 · receptor | `SET_SCREEN_24BITDATA` | `0x29` | SET | grava um pedaço RGB888 | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:363` |
| CH585 · receptor | `SET_OLEDCLOCK` | `0x28` | SET | relógio da tela | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:633` |
| CH585 · receptor | `SET_FLASHCHIPERASSE` | `0xAC` | SET | limpa a tela; o enum de teclado usa 44 (`0x2C`) para o nome parecido | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/screen.rs:595` |
| CH585 · receptor | `SET_MENU` | `0x2F` | SET | liga/desliga o menu da tela | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver.rs:111` (`set_screen_menu`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `GET_MENU` | `0xAF` | GET | intenção obscura; o leitor do vendor parece copiado de `getOledVersion` | SEMÂNTICA NÃO DETERMINADA | `sonix-codec/src/screen.rs:43-71` não tem `0xAF` |
| CH585 · receptor | `GET_REV` | `0xF0` | GET | versão USB do receptor | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver.rs:116` (`get_usb_version`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `GET_RF_VERSION` | `0xFB` | GET | versão de RF do receptor | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/receiver.rs:121` (`get_rf_version`); golden `ch585-codec/tests/golden/onda_c.json` |
| CH585 · receptor | `GET_DEVICE_IS_BOOT` | `0xF7` | GET | o mesmo `0xF7` é o poll de status do relay (`dongle.rs:106`) | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/dongle.rs:106` |
| CH585 · receptor | `GET_OLED_BOOT` | `0xB0` | GET | confirma entrada no bootloader da tela | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — boot da tela, §6 |
| CH585 · receptor | `GET_OLED_BOOTSTART` | `0xB1` | GET | confere o checksum do firmware gravado | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — checksum do firmware da tela, §6 |
| CH585 · receptor | `GETTFTFLASHDATA` | `0xB2` | GET | prepara a gravação da flash da tela | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — flash da tela, §6 |
| CH585 · receptor | `SET_OLED_BOOT` | `0x30` | SET | entra no bootloader da tela | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — boot da tela, §6 |
| CH585 · receptor | `SET_OLED_BOOTSTART` | `0x31` | SET | inicia a gravação | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — flash da tela, §6 |
| CH585 · receptor | `SETTFTFLASHDATA` | `0x32` | SET | escreve a flash da tela | RECUSADO COM MOTIVO | `ch585-codec/src/receiver.rs:168` lista em `REFUSED`; nenhuma função monta os bytes — flash da tela, §6 |
| SONIX · B (0xFF13) | `START` | `0x18` | SET | abre a sessão de escrita | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/session.rs:22` |
| SONIX · B (0xFF13) | `COMMIT` | `0x02` | SET | confirma o bloco | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/session.rs:25` |
| SONIX · B (0xFF13) | `FINISH` | `0xF0` | SET | fecha a sessão; sem ele a placa recusa por ~2 s | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/session.rs:28` |
| SONIX · B (0xFF13) | `REMAP` | `0x11` | SET | 576 B de keymap ANSI | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_keymap.rs:136` |
| SONIX · B (0xFF13) | `REMAP_FN` | `0x27` | SET | 576 B da camada Fn | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_keymap.rs:142` |
| SONIX · B (0xFF13) | `MACRO_INIT` | `0x19` | SET | abre o buffer de macro | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_macro.rs:76` |
| SONIX · B (0xFF13) | `MACRO_DATA` | `0x15` | SET | envia o buffer de macro | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_macro.rs:79` |
| SONIX · B (0xFF13) | `FUNCTION` | `0x17` sub `0x01` | SET | sleep 0/1/5/30 min | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_settings.rs:100` |
| SONIX · B (0xFF13) | `CLOCK` | `0x28` | SET | acerta o RTC | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_settings.rs:204` |
| SONIX · B (0xFF13) | `LED_EFFECT` | `0x13` | SET | efeito global de LED | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lighting.rs:413` |
| SONIX · B (0xFF13) | `COLOR_BANK` | `0x23` | SET | 576 B de cor por tecla | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/perkey.rs:73` |
| SONIX · B (0xFF13) | `IMAGE_HEADER` | `0x72` | SET | abre o upload de imagem 240×135 | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lcd.rs:272` |
| SONIX · B (0xFF13) | `BATTERY` | `0x20 0x01` | GET | bateria | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/device_info.rs:160` |
| SONIX · B (0xFF13) | `DEVICE_INFO` | — | GET | a família B **não tem** consulta de estado: `hid-protocol.md:142` "No State Query Commands" | NÃO EXISTE NESTE MODELO | `sonix-codec/src/unsupported.rs:67` e `:93` |
| SONIX · B (0xFF13) | `ISO keymap` | — | SET | a tabela `key_index` publicada é ANSI; a tecla ISO ao lado do Z (slot 98) não tem índice | RECUSADO COM MOTIVO | `sonix-codec/src/unsupported.rs:32` |
| SONIX · B (0xFF13) | `BLE 0xFEFE` | — | — | pilha Bluetooth com descritor e comandos próprios; nenhum frame em artefato | RECUSADO COM MOTIVO | `sonix-codec/src/unsupported.rs:50` |
| SONIX · B (0xFF13) | `BOOTLOADER/DFU` | — | — | entrada de ISP recusada por política: imagem errada no bootloader deixa a placa sem resposta e sem recuperação verificada (§6) | RECUSADO COM MOTIVO | `sonix-codec/src/unsupported.rs:113` (`BOOTLOADER_DFU`) e `:157` (`bootloader_entry` devolve `Unsupported`); teste de ausência de envio `sonix-codec/tests/bootloader_refusal.rs:44` |
| SONIX · A (AA 55) | `GET_DEVICE_INFO` | `0x10` | GET | identifica a placa | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/device_info.rs:15` e `:85` |
| SONIX · A (AA 55) | `SET_LED_EFFECT` | `0x23` | SET | efeito global | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lighting.rs:420` |
| SONIX · A (AA 55) | `GET_LED_EFFECT` | `0x13` | GET | lê o efeito | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lighting.rs:425` |
| SONIX · A (AA 55) | `SET_CUSTOM_LED` | `0x24` | SET | cor por tecla | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/perkey.rs:307` |
| SONIX · A (AA 55) | `GET_CUSTOM_LED` | `0x14` | GET | lê a página de cor | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/perkey.rs:68` |
| SONIX · A (AA 55) | `GET_KEY` | `0x12` | GET | lê um slot do keymap | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/keymap.rs:45` |
| SONIX · A (AA 55) | `SET_KEY` | `0x22` | SET | grava um slot | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/keymap.rs:50` |
| SONIX · A (AA 55) | `GET_FN_KEY` | `0x16` | GET | lê a camada Fn | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/keymap.rs:55` |
| SONIX · A (AA 55) | `SET_FN_KEY` | `0x26` | SET | grava a camada Fn | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/keymap.rs:60` |
| SONIX · A (AA 55) | `IMAGE_HEADER` | `0x72` | SET | abre upload 128×128 | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lcd.rs:272` |
| SONIX · A (AA 55) | `TFT_CHUNK` | `0x50` | SET | envia um chunk de imagem | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lcd.rs:527` |
| SONIX · A (AA 55) | `TFT_CHUNK_ACK` | `0x41` | resposta | ack de chunk | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/ack.rs:202` |
| SONIX · A (AA 55) | `WIRELESS_LIGHTING` | `0x05` | SET | luz pelo receptor | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/wireless.rs:194` |
| SONIX · A (AA 55) | `WIRELESS_MACRO` | `0x09` | SET | macro pelo receptor | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/wireless.rs:236` |
| SONIX · A (AA 55) | `CLOCK` | `0x34` sub 52 | SET | acerta o RTC: `AA 34 18 00 00 00 01 00 5A 01 5A aa mm dd hh mi ss dia-da-semana` | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/feature_settings.rs:336` (`web_clock_packet`); golden byte a byte `sonix-codec/tests/family_a_clock.rs:36` |
| SONIX · A (AA 55) | `SLEEP` | — | — | a tabela do perfil A, lida inteira, não tem comando de sleep: só 52 (relógio) e 53 (`SET_MUSIC_DATA`) | SEMÂNTICA NÃO DETERMINADA | `sonix-codec/src/feature_settings.rs:363` (`WEB_SLEEP_UNDETERMINED`) e `:373` (`web_sleep_packet` recusa); tabela em `re/vendor/bundle.pretty.js:101371-101438` |
| OEM SDK · Nex Pro | `EncryptionData` | `0x01` (1) | host→dev | identidade do receptor/dongle | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:236` |
| OEM SDK · Nex Pro | `PCDriverStatus` | `0x02` (2) | host→dev | informa ao mouse se o driver do PC está ativo | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/status.rs:31` |
| OEM SDK · Nex Pro | `DeviceOnLine` | `0x03` (3) | host→dev | estado de sono e endereço RF | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:224` |
| OEM SDK · Nex Pro | `BatteryLevel` | `0x04` (4) | host→dev | leitura de bateria | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:230` |
| OEM SDK · Nex Pro | `DongleEnterPair` | `0x05` (5) | host→dev | abre janela de pareamento de 20 s | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/pairing.rs:50` |
| OEM SDK · Nex Pro | `GetPairState` | `0x06` (6) | host→dev | progresso do pareamento | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:305` |
| OEM SDK · Nex Pro | `WriteFlashData` | `0x07` (7) | host→dev | escrita no mapa de flash (DPI, botões, luz, tuning) | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:139` |
| OEM SDK · Nex Pro | `ReadFlashData` | `0x08` (8) | host→dev | leitura do mapa de flash | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:117` |
| OEM SDK · Nex Pro | `ClearSetting` | `0x09` (9) | host→dev | restaura padrões de fábrica | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:278` |
| OEM SDK · Nex Pro | `StatusChanged` | `0x0A` (10) | dev→host | notifica mudança de estado sem pedido | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:339` |
| OEM SDK · Nex Pro | `GetCurrentConfig` | `0x0E` (14) | host→dev | lê perfil ativo | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:263` |
| OEM SDK · Nex Pro | `SetCurrentConfig` | `0x0F` (15) | host→dev | troca o perfil ativo | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:269` |
| OEM SDK · Nex Pro | `ReadVersionID` | `0x12` (18) | host→dev | versão de firmware do mouse | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:245` |
| OEM SDK · Nex Pro | `SetDongleRGB` | `0x14` (20) | host→dev | cor do LED do dongle | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:332` |
| OEM SDK · Nex Pro | `GetDongleRGB` | `0x15` (21) | host→dev | lê o modo de cor do dongle | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:325` |
| OEM SDK · Nex Pro | `SetLongRange` | `0x16` (22) | host→dev | liga o modo de longo alcance | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:317` |
| OEM SDK · Nex Pro | `GetLongRange` | `0x17` (23) | host→dev | lê o modo de longo alcance | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:311` |
| OEM SDK · Nex Pro | `SetDongleRGBBar` | `0x18` (24) | host→dev | barra de LED do dongle | RECUSADO COM MOTIVO | `crates/oemsdk-codec/src/unsupported.rs:41` (payload é semântica não determinada) |
| OEM SDK · Nex Pro | `GetDongleRGBBar` | `0x19` (25) | host→dev (leitura) | leitura da barra de LED | RECUSADO COM MOTIVO | `crates/oemsdk-codec/src/unsupported.rs:41` (payload é semântica não determinada) |
| OEM SDK · Nex Pro | `GetDongleVersion` | `0x1D` (29) | host→dev | versão do firmware do dongle | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/transport.rs:254` |
| OEM SDK · Nex Pro | `SetDongle3RGB` | `0x2C` (44) | host→dev | trio de LEDs do dongle | RECUSADO COM MOTIVO | `crates/oemsdk-codec/src/unsupported.rs:52` (payload é semântica não determinada) |
| OEM SDK · Nex Pro | `GetDongle3RGB` | `0x2D` (45) | host→dev (leitura) | leitura do trio de LEDs | RECUSADO COM MOTIVO | `crates/oemsdk-codec/src/unsupported.rs:52` (payload é semântica não determinada) |
| OEM SDK · Nex LITE | `Sys` | `0x02` (2) | host→dev | ajustes de sistema | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1219-1273` |
| OEM SDK · Nex LITE | `Rate` | `0x03` (3) | host→dev | taxa de report | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1134` |
| OEM SDK · Nex LITE | `Dpi` | `0x06` (6) | host→dev | DPI por estágio | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1106` |
| OEM SDK · Nex LITE | `DpiColor` | `0x07` (7) | host→dev | cor por estágio de DPI | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1119` |
| OEM SDK · Nex LITE | `Led` | `0x09` (9) | host→dev | cor por zona e estado da luz | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1150` |
| OEM SDK · Nex LITE | `Misc` | `0x0A` (10) | host→dev | debounce e wake-on-move | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1238-1252` |
| OEM SDK · Nex LITE | `ConnectInfo` | `0x81` (129) | host→dev (leitura) | informações de conexão | IMPLEMENTADO NÃO TESTADO | `crates/oemsdk-codec/src/nex_lite.rs:1080-1086` |
| VIA · QMK | `GET_PROTOCOL_VERSION` | `0x01` | host→dev | negocia a versão (mínimo 9) | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:25`, `request.rs:25` |
| VIA · QMK | `GET_KEYBOARD_VALUE` | `0x02` | host→dev | lê uptime, layout, matriz, firmware, indicação, versão de keycodes | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:27`, `request.rs:28` |
| VIA · QMK | `SET_KEYBOARD_VALUE` | `0x03` | host→dev | grava layout options ou indicação | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:29`, `request.rs:30` |
| VIA · QMK | `DYNAMIC_KEYMAP_GET_KEYCODE` | `0x04` | host→dev | lê um slot do keymap | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:31`, `request.rs:35` |
| VIA · QMK | `DYNAMIC_KEYMAP_SET_KEYCODE` | `0x05` | host→dev | grava um slot do keymap | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:33`, `request.rs:37` |
| VIA · QMK | `DYNAMIC_KEYMAP_RESET` | `0x06` | host→dev | volta ao keymap compilado | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:35`, `request.rs:44` |
| VIA · QMK | `CUSTOM_SET_VALUE` | `0x07` | host→dev | grava valor customizado por canal | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:37`, `request.rs:46` |
| VIA · QMK | `CUSTOM_GET_VALUE` | `0x08` | host→dev | lê valor customizado | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:39`, `request.rs:52` |
| VIA · QMK | `CUSTOM_SAVE` | `0x09` | host→dev | persiste o estado customizado | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:41`, `request.rs:54` |
| VIA · QMK | `EEPROM_RESET` | `0x0A` | host→dev | invalida a EEPROM e recarrega padrões | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:43`, `request.rs:56` |
| VIA · QMK | `BOOTLOADER_JUMP` | `0x0B` | host→dev | reinicia no bootloader | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:45`, `request.rs:58` |
| VIA · QMK | `DYNAMIC_KEYMAP_MACRO_GET_COUNT` | `0x0C` | host→dev | número de macros | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:47`, `request.rs:60` |
| VIA · QMK | `DYNAMIC_KEYMAP_MACRO_GET_BUFFER_SIZE` | `0x0D` | host→dev | tamanho do buffer de macro | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:49`, `request.rs:62` |
| VIA · QMK | `DYNAMIC_KEYMAP_MACRO_GET_BUFFER` | `0x0E` | host→dev | lê o buffer de macro | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:51`, `request.rs:64` |
| VIA · QMK | `DYNAMIC_KEYMAP_MACRO_SET_BUFFER` | `0x0F` | host→dev | grava o buffer de macro | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:53`, `request.rs:66` |
| VIA · QMK | `DYNAMIC_KEYMAP_MACRO_RESET` | `0x10` | host→dev | apaga todas as macros | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:55`, `request.rs:68` |
| VIA · QMK | `DYNAMIC_KEYMAP_GET_LAYER_COUNT` | `0x11` | host→dev | número de camadas | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:57`, `request.rs:70` |
| VIA · QMK | `DYNAMIC_KEYMAP_GET_BUFFER` | `0x12` | host→dev | lê o keymap em bloco | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:59`, `request.rs:72` |
| VIA · QMK | `DYNAMIC_KEYMAP_SET_BUFFER` | `0x13` | host→dev | grava o keymap em bloco | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:61`, `request.rs:74` |
| VIA · QMK | `DYNAMIC_KEYMAP_GET_ENCODER` | `0x14` | host→dev | lê um slot de encoder | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:63`, `request.rs:76` |
| VIA · QMK | `DYNAMIC_KEYMAP_SET_ENCODER` | `0x15` | host→dev | grava um slot de encoder | IMPLEMENTADO NÃO TESTADO | `crates/via-codec/src/command.rs:65`, `request.rs:82` |
| 睿联威 · RLW | `initSupport` | `0x01` | host→dev | informa o que o teclado suporta | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/identify.rs:54` |
| 睿联威 · RLW | `getLightingList(side)` | `0x02` | host→dev | lista de efeitos da luz lateral | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/lighting.rs:209` |
| 睿联威 · RLW | `get/setLightingConfig(main)` | `0x07` | ambos | efeito principal | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/lighting.rs:135, 182` |
| 睿联威 · RLW | `get/setLightingConfig(side)` | `0x08` | ambos | efeito da luz lateral | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/lighting.rs:135, 182` |
| 睿联威 · RLW | `getCustomNumber` | `0x09` | ambos | cor por tecla | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/lighting.rs:338-388` |
| 睿联威 · RLW | `getLightingList(main)` | `0x0A` | host→dev | lista de efeitos da luz principal | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/lighting.rs:209` |
| 睿联威 · RLW | `bootloader` | `0x0B` | host→dev | reinicia no bootloader | RECUSADO COM MOTIVO | `ch585-codec/src/rlw.rs:44` (`BOOTLOADER_OPCODE` + `REFUSED_REASON`) e `refusals.rs:100`; sem builder — bootloader, §6 |
| 睿联威 · RLW | `initProduct` | `0x0D` | host→dev | identifica o modelo | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/identify.rs:47` |
| 睿联威 · RLW | `getFnKey` | `0x0E` | host→dev | estado do Fn lock | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/fn_lock.rs:16` |
| 睿联威 · RLW | `settings` | `0x14` | ambos | Win Lock, reset de teclado e modo 6K/NKRO | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/settings.rs:30, 41` (parcial: sono, reset `[1]=2` e gamepad não estão no codec) |
| 睿联威 · RLW | `getLayoutKey` | `0x18` | ambos | keymap e camada Fn | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/keymap.rs:233-266` |
| 睿联威 · RLW | `rlw_macro_*` | `0x19` | ambos | 10 slots de macro | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/macro_slot.rs:139-173` |
| 睿联威 · RLW | `rlw_trigger_*` | `0x21` | ambos | curso/RT, calibração, taxa e perfil | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/trigger.rs:216-263`, `report_rate.rs:68-86`, `profile.rs:42-68` (15/16 de calibração de qualquer tecla fora do codec) |
| 睿联威 · RLW | `rlw_adv_key_*` | `0x22` | ambos | teclas avançadas | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/advanced_key.rs:99-172` |
| 睿联威 · RLW | `rlw_open_adc` | `0x23` | ambos | stream de tensão por tecla | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/adc.rs:19-47` |
| 睿联威 · RLW | `rlw_socd_*` | `0x24` | ambos | SOCD | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/socd.rs:79-125` |
| 睿联威 · RLW | `rlw_switch_*` | `0x25` | ambos | tipo de eixo por tecla | IMPLEMENTADO NÃO TESTADO | `crates/ruilianwei-codec/src/shaft.rs:24-88` |
| 睿联威 · RLW | `dead band` | `0x26` | ambos | zona morta | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/rlw.rs:77` (`dead_band_write`) e leitura em `:65`, pacote de 63 B; golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_RESERT` | `0x02` | SET | `[0x02]` reinicia a MCU; o vendor espera ACK e dorme | RECUSADO COM MOTIVO | `fde61d29.js@11884` (`reset`) monta o frame de 1 byte; reset fora de escopo por política (§6) |
| Pan1080 · mouse | `FEA_CMD_SET_REPORT` | `0x04` | SET | taxa de polling: `[0x04, perfil, código]`, com 1000→1, 500→2, 250→4, 125→8 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:81` (`set_report_rate`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_PROFILE` | `0x05` | SET | troca o perfil ativo: `[0x05, perfil]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:87` (`set_profile`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_KEYMATRIX` | `0x09` | SET | keymap em 2 páginas de 56 B: `[0x09, perfil, 64, 0, página, 56 B]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:96` (`set_keymap_page`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_MACRO_SIMPLE` | `0x16` | SET | macro em até 5 páginas de 56 B: `[0x16, perfil, página, 56, último]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:107` (`set_macro_page`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_MOUSE_SET_KEYMATRIX` | `0x50` | SET | grava uma tecla: `[0x50, perfil, índice]` com os 4 B de função em 8..11 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:126` (`set_key_simple`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_MOUSE_SET_OPTIONPARAM0` | `0x53` | SET | bloco de opções do mouse de 64 B: perfil, polling, debounce, flags de energia e superfície, luz em 24, logo em 32, sleep em 40, sensibilidade em 50..52, lift e snap em 53, cores de bateria em 54..59 e carga em 60 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:241` (`set_mouse_option0`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_MOUSE_SET_OPTIONPARAM1` | `0x54` | SET | tabela de DPI: `[0x54, perfil, atual, contagem]` com X u16 em 8, Y u16 em 24 e RGB em 40 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:287` (`set_mouse_option1`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_DOWNCOUNT` | `0x55` | SET | frame de 24 B com o valor no byte 8; o que conta (sleep, desligamento, timer) não está estabelecido | SEMÂNTICA NÃO DETERMINADA | `fde61d29.js@12097` (`setCountDown`); falta captura do aparelho antes e depois de o valor estourar |
| Pan1080 · mouse | `FEA_CMD_SET_CONTROLRECOIL` | `0x60` | SET | tabela de recuo em páginas de 56 B de triplas (delay, X, Y): `[0x60, perfil, página, tamanho, último]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:320` (`set_recoil_page`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_GET_REV` | `0x80` | GET | versão de firmware lida dos bytes 1 e 2; no 8K o mesmo frame é `getRFVersion` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:345` (`get_version_0x80`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_GETOLED_VERSION` | `0xad` | GET | pede versão; o 8K usa o mesmo 173 como `getUSBVersion`, então quem responde (painel ou USB) não está separado | SEMÂNTICA NÃO DETERMINADA | `700c063d.js@175` (`getUSBVersion` manda 173); a base declara `getOledVersion` vazio |
| Pan1080 · mouse | `FEA_CMD_MOUSE_GET_KEYMATRIX` | `0xd0` | GET | lê a matriz de teclas do mouse: `[0xD0, perfil]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:350` (`get_keymap`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_MOUSE_GET_OPTIONPARAM0` | `0xd3` | GET | lê o bloco de 64 B de opções, mesmo leiaute do 0x53 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:356` (`get_mouse_option0`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_MOUSE_GET_OPTIONPARAM1` | `0xd4` | GET | lê a tabela de DPI: `[0xD4, índice]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:361` (`get_mouse_option1`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `FEA_CMD_SET_WANGBA_RESET` | `0xd6` | GET | apesar do nome SET, é pedido com resposta no byte 1 e restaura a configuração de fábrica | RECUSADO COM MOTIVO | `210f50c8.js@242` (`getWangBaReset`); reset de fábrica fora de escopo (§6) |
| Pan1080 · mouse | `FEA_CMD_GET_CONTROLRECOIL` | `0xe0` | GET | lê o recuo em 4 páginas: `[0xE0, perfil, página]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:366` (`get_recoil`); golden `ch585-codec/tests/golden/onda_c.json` |
| Pan1080 · mouse | `GET_DEVICE_IS_BOOT` | `0xf7` | GET | pergunta se o aparelho está em boot: resposta com os bytes 7 e 8 iguais a 1 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/pan1080.rs:373` (`get_device_is_boot`); golden `ch585-codec/tests/golden/onda_c.json` |
| transporte · 24G/dongle | `STATUS_POLL_BT` | `0x77` | SET | escrita de 1 byte `[0x77]` para acordar e pollar o status no transporte Bluetooth; a leitura vem depois | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/relay.rs:27` (`status_poll_bt`, 1 byte cru sem checksum); golden `ch585-codec/tests/golden/onda_c.json` |
| transporte · 24G/dongle | `RELAY_TARGET` | `0xf6` | SET | seleciona o alvo do relay 24G: `[0xF6, 10 teclado, 5 mouse, 13 ambos]` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/receiver.rs:102` (`select_target`); `index.e985458e.js@206583` |
| transporte · 24G/dongle | `RELAY_RELEASE` | `0xfc` | SET | libera a resposta relayada para leitura: `[0xFC]` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/receiver.rs:107` (`release`); `index.e985458e.js@209530` |
| transporte · 24G/dongle | `RELAY_SEND_LEN` | `0xfe` | SET | anuncia ao dongle o tamanho do bloco que vem: `[0xFE, tamanho]` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/relay.rs:32` (`notice_send_len`, frame de 2 B `[0xFE, n]`); golden `ch585-codec/tests/golden/onda_c.json` |
| transporte · 24G/dongle | `ENTER_BOOTLOADER_USB` | `0x7f` | SET | entra no bootloader USB: `7F 55 AA 55 AA 00 00` | RECUSADO COM MOTIVO | `index.e985458e.js@79236` (`boot_usb`); bootloader fora de escopo (§6) |
| transporte · 24G/dongle | `ENTER_BOOTLOADER_RF` | `0xf8` | SET | entra no bootloader de RF: `F8 55 AA 55 AA 00 00` e depois poll de 0xF7 até os bytes 7 e 8 valerem 1 | RECUSADO COM MOTIVO | `index.e985458e.js@79443` (`boot_rf`); bootloader fora de escopo (§6) |
| transporte · 24G/dongle | `OTA_DATA` | `payload` | DATA | bloco de firmware: 64 B por `sendMsg`, primeiro byte é dado e não opcode | RECUSADO COM MOTIVO | `index.e985458e.js@78631` (`upgradeFirmware`); OTA fora de escopo (§6) |
| áudio · A5 5A | `A5_5A_FRAME` | `0xa5` | SET | header `A5 5A`, control, tamanho, paramCode, dados e terminador 0x16; `whoAmI` usa control 17 com param 255 e `setVolume` usa control 18 com param 2 | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/audio.rs:66` (`encode`) com `who_am_i` em `:86` e `set_volume` em `:95`; golden `ch585-codec/tests/golden/onda_c.json` |<!-- END main-table -->

## 1. Royuan — gen2 (50) e yc500 (52)

**Fronteira.** `gen2` é a classe base `rongyuan-v1` (`base_1ce4de03.pretty.js:31`, tabela em
`:44-86` mais quatro declarações tardias em `:145`, `:152`, `:315` e `:328`); a HE65 V2 é
gen2 (`Ry5088_MLCY_EPOMAKERHE65Pro`). `yc500` é `CommonKbYc500` (`a44a7b2b.js`), que estende
`f756a515.js`; a classe concreta sobrescreve `SET_MACRO 0x0B` por `0x16`. Os ramos
`Yc3121`/`Yc3123` (224 módulos) acrescentam quatro comandos só deles — `SET_REPORT 0x04`,
`GET_REPORT 0x84`, `GET_REV 0xF0` e o `SET_MACRO 0x0B` herdado da base — e entram sob `yc500`
com essa ressalva na evidência.

**A colisão que obriga a separar.** Os mesmos números significam coisas diferentes:

| comando | gen2 | yc500 | o que quebra se trocar |
|---|---:|---:|---|
| `SET_KEYMATRIX` / `SET_KBOPTION` | `0x0A` / `0x09` | `0x09` / `0x06` | `0x09` grava keymap no yc500 e opções no gen2 |
| `GET_KEYMATRIX` / `GET_KBOPTION` | `0x8A` / `0x89` | `0x89` / `0x86` | `0x89` é keymap no yc500 e opções no gen2 |
| `SET_DEBOUNCE` / `SET_SLEEPTIME` | `0x06` / `0x11` | `0x11` / `0x12` | `0x11` é sleep no gen2 e debounce no yc500 |
| `GET_DEBOUNCE` / `GET_SLEEPTIME` | `0x86` / `0x91` | `0x91` / `0x92` | `0x91` é sleep no gen2 e debounce no yc500 |
| `SET_PROFILE` / `GET_PROFILE` | `0x04` / `0x84` | `0x05` / `0x85` | perfil trocado escreve na camada errada |
| `SET_PROFILE` / `SET_REPORT` | `0x04` / `0x03` | `0x05` / `0x04` | no yc500 8K o `0x04` é taxa de polling, não perfil |
| `GET_PROFILE` / `GET_REPORT` | `0x84` / `0x83` | `0x85` / `0x84` | no yc500 8K o `0x84` é taxa de polling, não perfil |
| `SET_MACRO` | `0x0B` | `0x16` | `0x0B` no yc500 é o valor da base, sobrescrito |
| `SET_USERGIF` | `0x12` | `0x19` | `0x12` é sleep no yc500 |
| `SET_RESERT` | `0x01` | `0x02` | reset no número da outra família |
| `SET_FN` / `GET_FN` | `0x10` / `0x90` | `0x10` / `0x90` | mesmo número, header diferente (gen2 tem byte de SO na frente) |
| `SET_MULTI_MAGNETISM` / `GET_MULTI_MAGNETISM` | `0x65` / `0xE5` | `0x65` / `0xE5` | iguais nas duas; o `sub` é que muda |

**Gen2 — 50 linhas: 8 provadas, 38 implementadas sem prova, 0 faltando, 2 recusadas, 2 com
semântica aberta.**
Os oito provados são `SET_KEYMATRIX 0x0A`, `GET_PROFILE 0x84`, `GET_LEDPARAM 0x87`,
`GET_KEYMATRIX 0x8A`, `GET_USB_VERSION 0x8F`, `GET_FN 0x90`, `SET_MULTI_MAGNETISM 0x65` e
`GET_MULTI_MAGNETISM 0xE5`. As recusas são `SET_RESERT 0x01` (blocklist de aceitação) e o
handshake de OTA `0xBA` (fora de escopo, §6).
O `SET_FLASHCHIPERASSE 0xAC` **não** é recusa de código: `sonix-codec/src/screen.rs:595`
monta o clear e `epomaker-cli/src/screen_cmd.rs:768` o envia com ACK — o que fica fora de
escopo é o uso destrutivo do mesmo byte (erase do flash do receptor, §6); o relatório de
família dizia "sem builder", e o builder existe.
Duas semânticas abertas: `GET_LEDONOFF 0x85`, cujo nome diz LED on/off mas o vendor só o
chama de `getKbPowerSaveMode`, e o par de escrita `SET_LEDONOFF 0x05`, montado em
`9fc7ce46.js` sobre a mesma dúvida (byte 3 igual a 1 ou 0).

**Os dez que faltavam ganharam frame.** `SET_USERGIF 0x12`, o trio `SET_MAGNETISM_*`
(`0x1B`/`0x1C`/`0x1E`), `SET_SKU 0x50`, as leituras de quadro `0xA5`/`0xA9`, as versões
`0xAD`/`0xAE` e `sendSyncColor 0x0F` saíram de `NÃO IMPLEMENTADO` para `IMPLEMENTADO NÃO
TESTADO`: `royuan-codec/src/{user_gif,magnetism_ctl,sku,screen_data,sync_color}.rs` monta
o frame e `royuan-codec/tests/onda_b_golden.rs` compara byte a byte com o bundle. Nenhum
tocou placa, então nenhum vira `PROVADO`.

**Yc500 — 52 linhas: 0 provadas, 51 implementadas sem prova, 0 faltando, 1 recusada.**
Nenhum yc500 foi medido na HE65 V2 (a placa é gen2), então o teto aqui é implementação sem
prova. Três defeitos ficam registrados para não virarem surpresa: `decode_profile` fixa
`0x84` no `classify_echo` (`read.rs:960`), então a resposta `0x85` seria recusada; o decode
de `GET_SLEEPTIME` lê 8..16 enquanto o yc500 devolve em 1..8; e o `*4` do perfil magnético
(`yc500_a44a7b2b.pretty.js:285`) não está modelado — o codec manda o perfil cru. Quatro
comandos só existem no ramo Yc3121 8K (`0x04`, `0x84`, `0xF0` e o `0x0B` da base): por isso
o codec gen2 recusa report-rate em yc500, e o 8K precisa da sua própria linha.

**Os dezoito que faltavam ganharam frame**, inclusive `SET_OLEDWEATHER 0x2A`, cujo builder
de 64 B mora na CLI (`epomaker-cli/src/extras_cmd.rs:522`) porque o leiaute é um recorde de
três previsões, não um campo do codec. `kboption`, `report_rate`, `user_gif`,
`magnetism_ctl`, `screen_data` e `macro_blob` cobrem o resto; `onda_b_golden.rs` prova cada
frame. Zero linhas Royuan continuam sem frame; as duas semânticas abertas do gen2 não são
lacuna de código, são dúvida de nome que §5 mantém fora da lista de trabalho. As recusas
continuam as mesmas (`0x01`/`0x02` da blocklist e o OTA `0xBA`).

## 2. CH585 (mouse e receptor) e SONIX — 120 linhas

**CH585 — 87 linhas (66 mouse + 21 receptor): 0 provadas, 76 implementadas, 0 faltando,
8 recusadas, 3 com semântica aberta.** O mouse é `CommonMSCH585` (`960b540a.js`), frame de 64 B com checksum no byte
7; o receptor é `CommonDgCh585` (`80abe9f8.js`) sobre `CommonDongle` (`fb90a2fd.js`), com o
serviço de boot/tela em `020f657e.js`. Nenhum mouse CH585 existe nesta bancada, por isso
zero provas — inclusive nos 76 frames que o código monta byte a byte. Oito recusas: o LED do
corpo (`0x17`/`0x97`), cujo payload está publicado mas a crate recusa antes de decidir se o
leiaute do app v4 é o mesmo da EM5 PRO, e o bloco de boot/flash da tela do receptor
(`0x30`–`0x32`, `0xB0`–`0xB2`), que fica sem builder por risco de brick (§6).

**O bloco que faltava é o eixo magnético do mouse.** O chunk `82819faf.js` (`CommonMsNRF54L`)
publica 17 comandos que não estavam no mapa: calibração de topo e base (`0x40`/`0xC0`,
`0x41`/`0xC1`), nível de liberação e de pressionamento (`0x42`/`0xC2`, `0x43`/`0xC3`),
intervalo e liga/desliga do rapid trigger (`0x44`/`0xC4`, `0x45`/`0xC5`), intensidade do motor
háptico (`0x48`/`0xC8`), upload automático na troca de nível (`0x47`) e limpeza de vínculo
(`0x6E`). Todo esse bloco tem builder em `ch585-codec/src/magnetic.rs` e golden em
`tests/golden/onda_c.json`; o `0x46` (`set获取按键行程`) continua com semântica aberta —
manda só o opcode, corpo zerado, e espera ACK: o nome promete leitura, o método é escrita.
Três comandos do mouse ficaram sem frame até a última onda e agora o têm: `0x0D`/`0x8D`
(8K real, builder e decoder em `performance.rs`) e `0x80` (`GET_BUTTON`), cujo pedido no fio é
o `0x81` do vendor — `getButton(profile, keyNo)` lê a matriz inteira e fatia uma tecla, então o
builder emite `[0x81, perfil, 1]` e o decoder corta os 64 bytes; montar `0x80` seria inventar
um comando que o vendor não envia.

**Três semânticas abertas** (as demais linhas são determinadas): `0x99` do mouse
(`Get_获取按键模组`, sem chamador), `0x46` do bloco magnético e, no receptor, `0xAF`
(`GET_MENU`, cujo decoder do vendor devolve versões OLED/flash). Duas ambiguidades de nome
ficam registradas na evidência sem mudar o status: `0x1A` (`SET_RESERT` vs
`RESET_RECEIVER_LED`) e `0xF7` (`GET_DEVICE_IS_BOOT` vs poll de status).

**Colisões que só a tabela por família resolve:**

| opcode | nome A (origem) | nome B (origem) | o que muda |
|---|---|---|---|
| `0x19` | `SET_LEDPARAM` (receptor) | `SET_USERGIF` (teclado) | LED do receptor × quadro de GIF |
| `0x30` | `SET_OLEDBOOTLOADER` | `SET_OLED_BOOT` (Pan1080) | mesma função, grafia por família |
| `0x31` | `SET_OLEDBOOTSTART` | `SET_OLED_BOOTSTART` | idem |
| `0xAC` | `SET_FLASHCHIPERASSE` (receptor) | `GET_FLASHCHIPERASSE` (teclado) | escrita × leitura |
| `0xB0` | `GET_OLEDBOOTLOADER` | `GET_OLED_BOOT` | mesma leitura, nome diferente |
| `0xB1` | `GET_OLEDBOOTCHECKSUM` | `GET_OLED_BOOTSTART` | **semânticas diferentes**: checksum × partida |

**SONIX — 33 linhas (17 no perfil B/0xFF13 + 16 no perfil A/AA 55): 0 provadas,
28 implementadas, 0 faltando, 3 recusadas, 1 com semântica aberta, 1 não existe neste
modelo.** O ponto que domina a
leitura: **zero** dos 138 pares do bundle pertence a Sonix — o app v4 não carrega
`0x0C45:0x8009/0x800A`. O que existe no nosso codec veio de dois projetos MIT
(`wsclx/ak820pro-modder` e `parsiya/f108-pro`), então a linha é "o que o nosso codec
codifica", não "o que o vendor declara". A linha `NÃO EXISTE NESTE MODELO` é a consulta de
estado do perfil B: o documento do upstream diz "No State Query Commands"; é limitação do
firmware, não lacuna nossa.

**O que fechou no SONIX.** O relógio do perfil A saiu de "leiaute não transcrito" para frame
conferido: `web_clock_packet` monta `AA 34 18 00 00 00 01 00 5A 01 5A aa mm dd hh mi ss wd`,
com o `contentSize` de 24 do `xF` (não os 10 bytes de payload) e a flag de último pacote no
byte 6, e `sonix-codec/tests/family_a_clock.rs` compara byte a byte — o frame nunca foi enviado
a uma placa. O bootloader/DFU do perfil B deixou de ser "falta" e virou recusa: `BOOTLOADER_DFU`
e `bootloader_entry` devolvem `Unsupported` antes de qualquer byte, e
`sonix-codec/tests/bootloader_refusal.rs` varre o crate inteiro e reprova se algum builder
montar um byte de OTA (`0x80`–`0x86`). O sleep do perfil A ficou `SEMÂNTICA NÃO DETERMINADA`,
não "falta": a tabela de comandos do perfil A, lida inteira em
`re/vendor/bundle.pretty.js:101371-101438`, não tem comando de sleep — só 52 (relógio) e 53
(`SET_MUSIC_DATA`) —, então `web_sleep_packet` recusa em vez de inventar um byte.

## 2A. Pan1080 — 18 linhas

**18 linhas: 0 provadas, 14 implementadas sem prova, 2 recusadas, 2 com semântica aberta.** A pilha é
`CommonMsPan1080` (`fde61d29.js`), classe de mouse `type="mousePan1080"` com a tabela de
constantes em `fde61d29.js@130` (os `FEA_CMD_*`), estendida por `CommonMs8KPan1080`
(`700c063d.js`), por `Pan1080_g182aj3311zc21_1k_1k_3311_3m` (`bf925499.js`) e pela variante
`Mouse_pan1080_g62_3395_1k_8k` (`210f50c8.js`, que acrescenta `SET_WANGBA_RESET 0xD6`). Não é
teclado: os comandos de keymap, macro e recuo são do mouse, com payload em páginas de 56 B.

**O que entra e por quê.** Os 18 opcodes são exatamente os pontos de envio que o bundle
entrega nessa pilha; nenhum outro foi inventado. A escrita é SET com perfil no byte 1, e as
leituras devolvem blocos de 64 B: opções do mouse (`0x53`/`0xD3`), tabela de DPI
(`0x54`/`0xD4`), keymap (`0x09`/`0xD0` e a variante de uma tecla `0x50`) e recuo
(`0x60`/`0xE0`).

**O que entrou.** Os quatorze opcodes de trabalho têm builder em `ch585-codec/src/pan1080.rs`
(blocos `0x53`/`0x54`, keymap `0x09`/`0x50`, macro e recuo, versões e o poll de boot) e
golden em `tests/golden/onda_c.json`; nenhum tocou um mouse Pan1080.

**Colisões com as famílias ROYUAN.** `0x50` é `MOUSE_SET_KEYMATRIX` aqui e `SET_SKU` no gen2;
`0xD0` é `MOUSE_GET_KEYMATRIX` aqui e `GET_SKU` no gen2. Dentro da própria pilha, `0x05` é
`SET_PROFILE` e `SET_LEDONOFF` no gen2 é outro `0x05` de outra família; `0x80` e `0xAD` têm
dois papéis: `GET_REV` e `GETOLED_VERSION` na base, `getRFVersion` e `getUSBVersion` no 8K.
Por isso as linhas `0x80` e `0xAD` dizem o que cada subclasse faz com o mesmo número, e `0xAD`
fica com semântica aberta até uma captura separar painel de USB.

## 2B. Transporte 24G/dongle — 7 linhas

**7 linhas: 4 implementadas sem prova, 0 faltando, 3 recusadas.** A classe base de dispositivo
(`index.e985458e.js`) fala com o dongle por frames crus que não passam pelo `sendMsg` de
família: `0xF6` seleciona o alvo do relay, `0xF7` lê o status (documentado na família
`CH585 · receptor`, não é ponto de envio aqui), `0xFC` libera a resposta relayada, `0xFE`
anuncia o tamanho do bloco e `0x77` polla o status no transporte Bluetooth. `0x7F` e `0xF8`
entram no bootloader, USB e RF respectivamente, e o chunk de firmware do OTA é o único ponto
de envio do corpus sem opcode: 64 B por `sendMsg`, primeiro byte é dado.

**O que já temos.** `royuan-codec/src/receiver.rs` monta `0xF6` (`select_target`) e `0xFC`
(`release`), com o checksum Bit7 no byte 7 e teste de vetor; `ch585-codec/src/relay.rs`
monta `0x77` (`status_poll_bt`, 1 byte cru) e `0xFE` (`notice_send_len`, `[0xFE, n]`), sem
casca nem checksum, como o vendor. Nenhum dos quatro tocou placa. `0x7F`, `0xF8` e o bloco
de firmware são recusa por política (§6), não lacuna.

## 2C. Áudio A5 5A — 1 linha

**1 linha: 0 faltando, 1 implementada sem prova.** `commonAudio` (`51139f2c.js`) monta
frames com header `A5 5A`, `control`, tamanho, `paramCode`, dados e terminador `0x16`, e os
entrega por `sendFeature`. Dois usos aparecem: `whoAmI` (control 17, param 255, devolve o ID
em u16 no offset 50) e `setVolume` (control 18, param 2, 0..100). Não é teclado nem mouse —
é a classe de dispositivo de áudio do app. `ch585-codec/src/audio.rs:66` monta esse frame
(`whoAmI` em `:86`, `setVolume` em `:95`) com golden em `tests/golden/onda_c.json`; o nosso
`epomaker-music` continua montando outro frame, o `52 59` de 64 B
(`crates/epomaker-music/src/frame.rs:161`), e é por isso que os dois protocolos convivem sem
se confundir.

## 3. OEM SDK, VIA e 睿联威 — 68 linhas

**68 linhas: 0 provadas, 63 implementadas sem prova, 0 faltando, 5 recusadas.** Nenhuma
delas toca os 138 pares `FEA_CMD_*`: OEM SDK usa a enumeração `XA` e frame de 16 B (Nex Pro)
ou cabeçalho de 8 B com report ID 6 (Nex LITE); VIA é raw HID de 32 B na usage page
`0xFF60`; RLW é pacote de 63 B com cabeçalho de 5 B. Quatro recusas OEM (`0x18`, `0x19`,
`0x2C`, `0x2D`) são de leiaute não publicado: só o nome existe na enumeração. As duas faltas
RLW eram `0x0B` (bootloader) e `0x26` (dead band): o dead band agora tem builder em
`ch585-codec/src/rlw.rs:77` (leitura em `:65`) e golden em `tests/golden/onda_c.json`; o
`0x0B` virou recusa tipada, sem caminho de envio. VIA é o único conjunto completo: 21 de 21
comandos com montagem, decodificação, chunking e simulador.

## 4. Serviços, conta e OTA

O app oficial também sobe seis executáveis (`rhythm_service` 3839, `screen_capture_service`
3840, `system_info_hid_rs` 3850, `keyboard_monitor_service`, `common_hid_rs` 3838 e
`iot_manager_rs` 6015). Três têm equivalente nosso (`epomaker-music`, `epomaker-screen`,
`epomaker-sensors`), um (`common_hid_rs`) é substituído pela nossa camada hidraw e um
(`keyboard_monitor_service`) não tem consumidor localizado no bundle. Nada disso é linha de
comando de teclado e por isso não entra nas 316. Detalhe e citações:
`re/analysis/protocol-map/by-family/servicos-e-apps.md`.

## 5. O que falta — 0 comandos

A lista de trabalho fechou. As cinco linhas que faltavam na rodada anterior saíram da coluna
"falta" por três caminhos diferentes, e nenhuma delas continua sendo trabalho de código:
três ganharam frame, uma virou recusa tipada e uma virou semântica não determinada com prova
de que o comando não existe no bundle.

| família | opcode | comando | o que aconteceu |
|---|---|---|---|
| CH585 · mouse | `0x0D` | `SET_24G_TRUE_8K` | `performance::set_true_8k` monta `[0x0D, 1 ou 0]`; golden em `ch585-codec/tests/onda_d.rs` |
| CH585 · mouse | `0x8D` | `GET_24G_TRUE_8K` | `performance::get_true_8k` monta `[0x8D]` e `parse_true_8k` lê com igualdade em 1; golden idem |
| CH585 · mouse | `0x80` | `GET_BUTTON` | `buttons::query_one` emite o frame real do vendor, `[0x81, perfil, 1]`, e `parse_one` fatia a tecla |
| SONIX · B (0xFF13) | — | `BOOTLOADER/DFU` | recusa tipada (`BOOTLOADER_DFU`, `bootloader_entry`) e teste que prova ausência de envio |
| SONIX · A (AA 55) | — | `SLEEP` | a tabela do perfil A não tem comando de sleep; `web_sleep_packet` recusa |

**Por que os dois SONIX não viraram código.** O bootloader é recusa de política (§6), não
leiaute faltando: os bytes de OTA `0x80`–`0x86` estão publicados em
`re/vendor/bundle.pretty.js:101427-101433` e é justamente por isso que a recusa é explícita.
O sleep do perfil A é o oposto: a tabela do perfil A (`bundle.pretty.js:101371-101438`) não
tem verbo de sleep — só 52 (relógio) e 53 (`SET_MUSIC_DATA`) —, então não há byte a montar e
`web_sleep_packet` devolve `Unsupported` com o motivo.

**O que resta na tabela, então.** Nada de "não implementado": as 316 linhas são 8 provadas,
275 implementadas sem placa, 24 recusadas com motivo, 8 com semântica aberta e 1 que o
firmware do modelo não tem. A lacuna de código é zero; o que sobra é bancada ausente, recusa
deliberada e dúvida de nome.

## 6. Fora de escopo — decisão do usuário

Esta seção não é limitação técnica nem falta de pesquisa: é **decisão registrada do usuário**
(`docs/ARCHITECTURE.md:66-71`, `docs/IMPL-PLAN.md:33`) e vale para todas as famílias.

- **OTA / firmware / bootloader / erase.** 17 pares `FEA_CMD_*` do recorte OTA (16 nomes, 12
  opcodes) mais três sequências cruas de entrada — `0x7F` (USB), `0xF8` (2,4 GHz) e `0x30`
  (OLED), todas com `55 AA 55 AA`. Motivo: uma imagem errada no bootloader deixa a placa sem
  resposta e sem recuperação verificada (`re/analysis/he65v2/web/_src/PROTOCOL.md:1163`);
  `probe.rs` recusa `0xB0`, `0x30` e `0x7F` pela allowlist. As linhas de OTA aparecem na
  tabela com o status do código que existe (o `0xAC` de clear de tela, por exemplo) ou como
  RECUSADO COM MOTIVO — é o caso de `0xBA` no gen2 e de `0x7F`, `0xF8` e do bloco `payload`
  em `transporte · 24G/dongle` —, mas nunca na lista de trabalho de §5: OTA não é trabalho
  pendente.
- **Conta.** 7 endpoints (`/register`, `/login`, `/logout`, recuperação e troca de senha)
  mais 2 de versão. Motivo: conta remota e sessão por cookie; não muda um byte no aparelho.
- **Community / nuvem.** 12 endpoints de catálogo, busca, curtida, publicação, download,
  denúncia e vínculo por device ID, mais 4 URLs externas (driver IOT, LeiGod, Gear Lab,
  news). Motivo: baixar bitmap de servidor de terceiro não é operação de driver, e o vínculo
  por device ID é justamente o que um driver local não precisa ter.
- **Factory reset.** `0x01`/`0x02` continuam na blocklist sem escape; é recusa por política,
  não bloqueio.

## 7. Conferência por script

`python3 tools/protocol-map-count.py` lê a tabela principal, exige status do vocabulário e
campo de evidência em toda linha, e falha se a soma por status não fechar com o total de
linhas. Saída desta versão:

```
docs/PROTOCOL-MAP.md — 316 linhas de comando
status: PROVADO EM HARDWARE 8 · IMPLEMENTADO NÃO TESTADO 275 · NÃO IMPLEMENTADO 0 · RECUSADO COM MOTIVO 24 · NÃO EXISTE NESTE MODELO 1 · SEMÂNTICA NÃO DETERMINADA 8
soma por status: 316 | linhas na tabela: 316
por família:
  royuan · gen2: 50 = PROVADO EM HARDWARE 8 · IMPLEMENTADO NÃO TESTADO 38 · RECUSADO COM MOTIVO 2 · SEMÂNTICA NÃO DETERMINADA 2
  royuan · yc500: 52 = IMPLEMENTADO NÃO TESTADO 51 · RECUSADO COM MOTIVO 1
  CH585 · mouse: 66 = IMPLEMENTADO NÃO TESTADO 62 · RECUSADO COM MOTIVO 2 · SEMÂNTICA NÃO DETERMINADA 2
  CH585 · receptor: 21 = IMPLEMENTADO NÃO TESTADO 14 · RECUSADO COM MOTIVO 6 · SEMÂNTICA NÃO DETERMINADA 1
  SONIX · B (0xFF13): 17 = IMPLEMENTADO NÃO TESTADO 13 · RECUSADO COM MOTIVO 3 · NÃO EXISTE NESTE MODELO 1
  SONIX · A (AA 55): 16 = IMPLEMENTADO NÃO TESTADO 15 · SEMÂNTICA NÃO DETERMINADA 1
  OEM SDK · Nex Pro: 22 = IMPLEMENTADO NÃO TESTADO 18 · RECUSADO COM MOTIVO 4
  OEM SDK · Nex LITE: 7 = IMPLEMENTADO NÃO TESTADO 7
  VIA · QMK: 21 = IMPLEMENTADO NÃO TESTADO 21
  睿联威 · RLW: 18 = IMPLEMENTADO NÃO TESTADO 17 · RECUSADO COM MOTIVO 1
  Pan1080 · mouse: 18 = IMPLEMENTADO NÃO TESTADO 14 · RECUSADO COM MOTIVO 2 · SEMÂNTICA NÃO DETERMINADA 2
  transporte · 24G/dongle: 7 = IMPLEMENTADO NÃO TESTADO 4 · RECUSADO COM MOTIVO 3
  áudio · A5 5A: 1 = IMPLEMENTADO NÃO TESTADO 1
OK: status no enum, evidência em toda linha, soma fecha
```

`python3 tools/send-coverage.py` varre os 285 pontos de envio do bundle, resolve o primeiro
byte de cada frame e confere o `(família, opcode)` contra esta tabela. Ele sai com 1 enquanto
houver fresta ou ponto indeterminado; a linha `payload` da família de transporte é o único
ponto sem opcode por desenho (bloco de firmware do OTA) e é conferida como tal. Saída desta
versão:

```
bundle: /home/ravi/projects/epomaker-linux/re/vendor/app_v4/resources/app/dist/js
pontos de envio: 285
  named 185 · literal 37 · indirect 62 · payload 1 · gap 0 · indeterminate 0
cobertura: 285/285 (100.0%)
mapa: 316 linhas, 13 famílias

FRESTAS (pontos de envio sem linha no mapa), por família:
  (nenhuma)

OK: todo ponto de envio classificado
```
