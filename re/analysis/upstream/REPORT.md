# Upstream evidence — 13 commands declared impossible

Escopo: fechar, por **documentação**, os 13 comandos que o JS do fornecedor
devolve `null`/stub. Regra: só conta fonte que publica **bytes** (repositório
open-source com leitura de hardware ou documento do fornecedor). Onde nada
existe, o item fecha como impossível com a lista do que foi procurado.

Data: 2026-12-01. Nada aqui foi copiado de código alheio: só fatos de
protocolo. Cada fonte está baixada em `src/` com o commit fixado em
[`SOURCES.md`](SOURCES.md).

## Placar

| | |
|---|---|
| Provados por documento | **6** — (4), (5), (7), (9), (12), (13) |
| Impossíveis, com busca auditável | **7** — (1), (2), (3), (6), (8), (10), (11) |

Achado que muda a leitura do conjunto: **a pilha "Nex/oemsdk" é o command set
Compx.** O frame de 16 bytes, o checksum `(0x55 − Σ − 0x08)`, o report ID 8 e o
mapa de EEPROM batem byte a byte com o que quatro projetos independentes
(hrtz, compx-tray, ScyroxTray, OpenMouse) documentam para mouses Compx/ATK.
Isso é o que destrava (9), (12) e (13).

## Tabela

| # | Comando | Família | Status | Evidência (URL @ commit, arquivo:linha) |
|---|---|---|---|---|
| 1 | BLE `0xFEFE` stack | Sonix 0x0C45 | **PROVEN_IMPOSSIBLE** | gha `docs/PROTOCOL.md:17`; ak820 `docs/PROTOCOL.md:22`; `ak820-board-scan.md:110` |
| 2 | ISO keymap indexes | Sonix família B (0xFF13) | **PROVEN_IMPOSSIBLE** | ak820 `docs/MACOS-800A.md:139`; f108 `ai-docs/key-map.md:146,160` |
| 3 | Device-info query em 0xFF13 | Sonix família B | **PROVEN_IMPOSSIBLE** | f108 `ai-docs/hid-protocol.md:142-155`; gha `docs/PROTOCOL.md:78-96` (só `key_index`, escrita) |
| 4 | 2.4 GHz macro/lighting (pacote `05 10`) | Sonix 0x0C45 (0xFDFD) | **PROVEN_BY_DOC** | f108 `ai-docs/hid-protocol.md:399-419`; f108 `ai-docs/macro-protocol.md:165-188`; gha `docs/receptor-24g.md:29-40` |
| 5 | Matriz FeatureFf13 (ordem dos 576 B) | Sonix família B | **PROVEN_BY_DOC** (ANSI) | gha `docs/PROTOCOL.md:78-113`; f108 `ai-docs/key-map.md:5-16,20-160` |
| 6 | `SET_LED_PARAM`/`GET_LED_PARAM` 0x17/0x97 | CH585 0x3151 | **PROVEN_IMPOSSIBLE** | vendor `bundle.pretty.js:73819` (só enum) + colisão `0x17/0x97` em sharkfin `docs/PROTOCOL.md:154` |
| 7 | Pareamento (`enterPair`/`getPairState`, cmds 5/6) | CH585 → na verdade **oemsdk 16 B** | **PROVEN_BY_DOC** | hrtz `docs/PROTOCOL.md:49-50`; vendor `bundle.pretty.js:78712-78747` |
| 8 | Validação de checksum no dongle CH585 | CH585 | **PROVEN_IMPOSSIBLE** | vendor `bundle.pretty.js:45089-45408`; shark-deck `docs/protocol/mouse-gearhub.md:28` |
| 9 | `PCDriverStatus` (cmd 2) | oemsdk/Compx | **PROVEN_BY_DOC** | hrtz `docs/PROTOCOL.md:46`; ScyroxTray `README.md:138` |
| 10 | `SetDongleRGBBar`/`GetDongleRGBBar` (24/25) | oemsdk/Compx | **PROVEN_IMPOSSIBLE** | vendor `bundle.pretty.js:76682` (só enum); família inteira documenta só 0x14/0x15 (hrtz `:63-64`) |
| 11 | `SetDongle3RGB`/`GetDongle3RGB` (44/45) | oemsdk/Compx | **PROVEN_IMPOSSIBLE** | vendor `bundle.pretty.js:76682`; nenhuma das 6 fontes Compx o cita |
| 12 | Sensor 3955, slot de 6 bytes | oemsdk/Compx | **PROVEN_BY_DOC** | compx-tray `docs/protocol.md:55,72-75`; hrtz `docs/PROTOCOL.md:159` |
| 13 | Unidade da tensão de bateria | oemsdk/Compx | **PROVEN_BY_DOC** | compx-tray `docs/protocol.md:28`; ScyroxTray `README.md:140,147-149`; hrtz `docs/PROTOCOL.md:48` |

## Detalhe por comando

### (4) 2.4 GHz — macro e lighting — PROVEN_BY_DOC

Duas fontes independentes descrevem **o mesmo** enquadramento, com nomes
diferentes. O `05 10` que o repositório tratava como "comando" é
`ordem=0x05`, `comprimento=0x10 (16)` — não é opcode exótico, é a ordem de
lighting com corpo de 16 bytes.

```
byte 0      report id 0x00
byte 1      ordem        0x05 lighting   / 0x09 macro
byte 2      comprimento  0x10 (16)       / 0x1C (28) ou o resto no último bloco
byte 3      nº do bloco  0 (lighting sempre 0)
byte 4..    dados
byte 31     soma dos bytes 0..30, mod 256      (receptor de 32 B, 0xFDFD)
```

Corpo de lighting (16 B, idêntico aos 16 primeiros bytes do pacote com fio):
`[0]=efeito [1..3]=R,G,B [8]=rainbow [9]=brilho 0-5 [10]=velocidade 0-5
[11]=direção [14..15]=AA 55`.

Macro: blocos de 28 B, `[1]=0x09`, `[2]=tamanho`, `[3]=índice`, `[4..31]=28 B
do bloco`, 2 ms entre blocos, trailer `55 AA` no fim dos dados.

**Onde as fontes discordam (flag):** o receptor do AK820 Pro (`0C45:FDFD`) é de
32 bytes com soma no byte 31; o F108 Pro manda o mesmo layout em 64 bytes, com
os bytes 20-63 zerados e **sem** soma documentada. O comprimento e o checksum
são parâmetro de receptor, não constante de família. A ordem `05` (lighting) e
`09` (macro) é igual nas duas — é isso que torna o item implementável.

Fonte: `src/f108-hid-protocol.md:399-419`, `src/f108-macro-protocol.md:165-188`,
`src/gha-receptor-24g.md:29-40`.

### (5) FeatureFf13 — ordem dos slots de 576 B — PROVEN_BY_DOC (ANSI)

O que faltava era a **ordem**: `576 = 144 slots × 4 bytes`, e o slot é indexado
por `key_index` (igual a `light_index` nesta placa). Duas fontes publicam a
tabela inteira:

- gha `docs/PROTOCOL.md:78-96` — lista `Esc 1 · F1 2 · … · RCtrl 98 · ← 99 ·
  ↓ 100 · ↑ 101 · → 102 · Backspace 103 · Numpad 0 104 · …`;
- f108 `ai-docs/key-map.md` — a mesma numeração com `row_col`, 108 teclas,
  "Light index matches key index 1:1".

Slot: `[tipo, p1, p2, 0]` com `00 00 00 00` = fábrica, `02 mods key`,
`03 lo hi`, `06 macro modo count`, `07 k1 k2 k3`. Escrita:
`04 18`(byte8=0) → `04 11`/`04 27`(byte8=9) → 9 pacotes de 64 B → `04 02` →
`04 F0`.

**Limite:** é ANSI/full-size. Nada disso cobre ISO — ver (2). A capacidade
`keymap` da família B pode virar `true` **para layout ANSI**, com a ressalva de
que os 144 slots têm buracos (sem 14-18, 35-36, 53-54, 71-72, 89-90).

### (7) Pareamento — PROVEN_BY_DOC, mas **não é CH585**

O vendor implementa `enterPair`/`getPairState` no enum `XA` (oemsdk), não no
objeto de protocolo CH585. Os bytes existem e uma fonte independente confirma a
semântica:

```
frame de 16 B, report id 8 (fora do buffer)
[0]     cmd        5 = enter pair, 6 = pairing status
[1]     0
[2..3]  addr (BE)
[4]     len        2   ← ver flag
[5..14] payload
[15]    (0x55 − Σ(b0..b14) − 0x08) & 0xFF
```

`enterPair` do vendor: `n[0]=DongleEnterPair; n[4]=2; n[7]=cid&255; n[15]=crc`.
Resposta de status: byte 5 = `1` pareando, `2` falhou, `3` pareado (hrtz).

**Flag (a):** os dois apps — o da Epomaker e o da Zaopin — declaram `len=2` e
escrevem **três** bytes de payload, com o CID em `[7]`, fora do comprimento
declarado. Reproduzir literalmente; "corrigir" para `len=3` é chute.
**Flag (b):** o item estava na lista do CH585 por causa do dispatch da UI; a
carga é do oemsdk e já está implementada em `crates/oemsdk-codec`. Para a
família CH585 (frame de 64 B, checksum no byte 7) continua não existindo nada.

### (9) PCDriverStatus — PROVEN_BY_DOC

`cmd 2`, `len 1`, payload `01` = "driver conectado", `00` = desconectado; a
resposta ecoa o comando. hrtz chama de "PC driver status" e ScyroxTray de
`PCDriverStatus` com os mesmos dois valores. Frame:
`[0]=02 [1]=00 [2..3]=0000 [4]=01 [5]=01|00 [15]=crc`.

Consequência prática: o handshake que o SDK do fornecedor manda antes de
qualquer leitura é obrigatório — sem `02/01` o mouse não responde a `0x04` e
`0x03` (ScyroxTray §2.4 descreve exatamente essa ordem).

### (12) Sensor 3955 — slot de 6 bytes — PROVEN_BY_DOC

```
[x_lo, x_hi, y_lo, y_hi, flags, crc]        endereço 0x1B00 + 6·i, 8 estágios
v_x = x_lo | x_hi<<8      dpi_x = (v_x + 1) × (flags & 0x01 ? 2 : 1)
v_y = y_lo | y_hi<<8      dpi_y = (v_y + 1) × (flags & 0x10 ? 2 : 1)
acima de 40.000 DPI grava-se dpi/2 − 1 com o flag ligado
crc = byte que fecha o grupo em 0x55 (regra da família)
```

A derivação que autoriza aplicar isso ao Nex LITE: o slot clássico do mesmo SDK
é `[xLo, yLo, ex, crc]` em `QA.DpiValueBase (0x0C) + 4i`, e é **exatamente** o
slot que a família Compx documenta (`[x, y, ex, 0x55−(x+y+ex)]` em `0x0C + 4i`).
Os demais endereços do `QA` batem um a um (`0x2C` cores, `0x60` botões,
`0xA0` barra de LED, `0xA9` debounce, `0xAB` motion sync, `0xAD` sleep,
`0xB5` performance, `0xBD` angle tune). Ou seja: o mapa de EEPROM é o mesmo, e
o slot de 3955 é o mesmo `0x1B00 + 6i`.

**Ressalva:** o endereço `0x1B00` é derivado do mapa comum, não lido no Nex
LITE. Uma leitura de `0x1B00` (8 × 6 B) confirma em um comando.

### (13) Unidade da tensão — PROVEN_BY_DOC

Milivolts, big-endian, em `payload[2..3]` = bytes 7..8 do frame de 16 B — que é
exatamente o que o vendor lê (`t.data[7] << 8 | t.data[8]`) e exibe cru.

Respostas reais citadas por ScyroxTray:

```
RX 08 04 00 00 00 02 41 00 0F 6E … 89   → 65% / não carregando / 3950 mV
RX 08 04 00 00 00 02 3C 00 0F 6A … 92   → 60% / não carregando / 3946 mV
```

`0x0F6E = 3950`. O mesmo projeto publica a curva de descarga usada na UI
(3089 mV → 0%, 4193 mV → 100%), o que fecha a unidade por dois lados.

### (1) BLE 0xFEFE — PROVEN_IMPOSSIBLE

Três projetos, três frases, mesma conclusão: `0xFEFE` é a interface Bluetooth e
**não tem coleção de fornecedor**.

- gha `docs/PROTOCOL.md:17` — "Bluetooth | `0C45:FEFE` | no vendor interface:
  can't be configured".
- ak820 `docs/PROTOCOL.md:22` — "separate HID stack, surfaces only when the BT
  side is paired and active".
- `ak820-board-scan.md:110` — registra a contradição (o web driver e o
  `fromagge/ak820-screen` chamam `0xFEFE` de "2.4G dongle"; ISO-ES receiver
  `0c45:fefe`), e fecha como "ungeklärt (niedrig)".

Nada publica frame BLE. O que existe de BLE nesses projetos é leitura de
bateria pelo serviço padrão `0x180F` do sistema operacional — não é protocolo
do fornecedor.

### (2) ISO — PROVEN_IMPOSSIBLE

A frase que fecha: ak820 `docs/MACOS-800A.md:139` — "The slot table is ANSI
only and was verified there with WASD and E; the ISO key left of Z (slot 98)
has no LED index."

E o conflito que impede derivar por deslocamento: no mapa ANSI de 108 teclas,
o slot **98 é o Ctrl direito** (f108 `ai-docs/key-map.md:146`). O mesmo número
designa duas teclas diferentes conforme o layout, então "somar 1 nos índices
seguintes" produz uma tabela errada em todas as teclas depois do Z.

Procurado e não achado: tabela ISO em ak820pro-modder, f108-pro, gha-projects,
`fpb/ajazz-ak820-pro` (porte QMK — matriz própria, não `key_index` do vendor),
sharkfin (Royuan, outra tabela), `fromagge/ak820-screen`,
`jmanuelcorral/epoaura` (receptor ISO-ES).
`f108-key-map.md:159` só publica "108 (full-size, incluindo numpad)".

### (3) Device-info em 0xFF13 — PROVEN_IMPOSSIBLE

f108 `ai-docs/hid-protocol.md:142-155`, seção "No State Query Commands
(Write-Only Protocol)": o teclado não devolve configuração; o software original
lê tudo de um SQLite local e empurra. O readback de `GET_REPORT` é só ACK
(`byte[3]=0x01`); `04 02` devolve `byte[4..5]` com "modo/estado", mas "no
dedicated 'read current settings' command exists in the protocol".

gha chega ao mesmo por outro caminho (`docs/PROTOCOL.md:95-113`): a tabela de
teclas "can't be read back, so to change one key the whole table has to be sent
again"; a única leitura do caminho com fio é o checksum do `04 02`.

Não há, em nenhuma das duas, um GET de device info/versão na família B.

### (6) SET_LED_PARAM 0x17/0x97 — PROVEN_IMPOSSIBLE

O vendor tem **uma** ocorrência de cada nome, e é a enumeração
(`bundle.pretty.js:73819`/`:73822`); nenhum `buildPacket`, nenhum leitor. O
chunk novo do hub repete a enumeração sem uso.

A busca por fora esbarra numa armadilha que vale registrar: **0x17/0x97 não é
LED em nenhuma outra família** — em Royuan é `SET_AUTOOS_EN`/`GET_AUTOOS_EN`
(sharkfin `docs/PROTOCOL.md:154`) e em Compx é "long-range mode"
(hrtz `docs/PROTOCOL.md:63-64`, `0x16`/`0x17`). Qualquer payload "0x17 = LED"
encontrado por busca seria falso amigo.

O que **existe** é o LED do **receptor** (0x19/0x99), implementado no vendor na
classe do receptor EM5 PRO e já transcrito em `crates/ch585-codec/src/receiver_led.rs`
— não confundir com o LED do mouse.

### (8) Checksum do dongle CH585 — PROVEN_IMPOSSIBLE

O vendor calcula o checksum de tudo que sai (`buildPacket`, `:38522`) e a
máquina de estados do dongle (`:45089-45408`) filtra por canal livre
(`byte5==1`) e dados prontos (`byte0==1`), nunca pelo byte 7.

Corroboração de fora, no mesmo enquadramento de 64 B com checksum no byte 7:
shark-deck `docs/protocol/mouse-gearhub.md:28` — "the reply's `b7` is the
request's checksum echoed, not a check of its own". Ou seja: não é que ninguém
validou; é que o byte **não carrega** checksum próprio na resposta. Validar ali
rejeitaria resposta boa.

### (10)/(11) DongleRGBBar 24/25 e Dongle3RGB 44/45 — PROVEN_IMPOSSIBLE

Só a enumeração `XA` (`bundle.pretty.js:76682`). A família Compx documenta o par
**sem** "bar" — `0x14`/`0x15`, `len 10` (hrtz `docs/PROTOCOL.md:63-64`), que o
`crates/oemsdk-codec` já implementa — e para aí. Nenhuma das fontes Compx lidas
(hrtz, compx-tray, ScyroxTray, OpenMouse `atk`) cita 0x18/0x19 ou 0x2C/0x2D como
RGB de receptor, e 0x2C na família é endereço de cor de estágio de DPI, não
comando.

Reaproveitar o payload de 10 bytes do par sem "bar" seria suposição: a barra
pode ter outra contagem de LEDs, e nada no bundle diz quantas.

## O que foi procurado (auditável)

Repositórios lidos, com o commit em `SOURCES.md`: ak820pro-modder, f108-pro,
gha-projects/ak820-mac, sharkfin, shark-deck (`keyboard-compx.md`,
`mouse-gearhub.md`, `receiver-relay.md`), OpenRGB (Royuan/Epomaker/Sonix),
monsgeek-akko-linux, ajazz-control-center, OpenMouse mouse-protocol (gearhub e
atk), hrtz, compx-tray, ScyroxTray, qmk_firmware (platforms/chibios, drivers) e
o issue #23837.

- **QMK:** não tem `CH585`. A lista de `platforms/chibios` não tem vendor WCH, e
  o suporte a CH58x é um port fora da árvore (`O-H-M2/qmk_port_ch582`,
  CH582M, firmware — não protocolo de host). O pedido de suporte nativo
  (`qmk_firmware#23837`) foi fechado como `not planned`. QMK não contribui para
  nenhum dos 13.
- **OpenRGB:** o controlador `SonixKeyboardController` **não existe** no master
  atual; o que existe é `SinowealthController` (0x258A, outro vendor) e
  `RoyuanKeyboardController/EpomakerController`, que cobre só o TH80 Pro
  (0x3151:4010/4011) com `SET_LED_PARAMS 0x07`. Não toca nos 13.
- **SignalRGB:** o repositório oficial de plugins não é público
  (`SignalRGB/plugins` → 404); os plugins da comunidade cobrem outras placas
  (AULA, Redragon, Keychron). Nada de Epomaker CH585/Nex.
- **ckb-next / librgb:** Corsair e agregadores; nenhum protocolo Epomaker.
- **PDF/descritor do fornecedor:** `re/vendor` e `re/analysis/he65v2/web/_src`
  não têm PDF nem dump de descritor além dos já citados; o único descritor é o
  da HE65 V2 (`docs/RE-MAP.md` §5.7).

## Próximo passo sugerido (não é evidência)

Um `GET` cru de `0x1B00`, 8 × 6 B, no Nex LITE fecha (12) em hardware; e um
`0x18`/`0x19` com payload de 10 bytes (o do par sem bar) num receptor com barra
seria o único teste que separa "não documentado" de "não existe" em (10).
