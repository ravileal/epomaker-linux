# Protocolo 睿联威 (Ruilianwei / RLW) — HE60 Lite e HE30 PRO

Documento de engenharia reversa da pilha **睿联威**, a única das pilhas de
teclado da EPOMAKER sem implementação aberta. Alvo: VID `0x2E3C` (11836),
usage page `0xFF1B` (65307), usage 145, report ID 1.

Fonte 1: `re/vendor/bundle.pretty.js` (4.043.294 bytes, 153.100 linhas) — o
bundle do app "hub" que registra os quatro modelos e carrega, por `import()`
dinâmico, o SDK `./hid-manager.min-CQ5mLc9W.js`.

Fonte 2: `re/vendor/hid-manager.pretty.js` (4.635 linhas) — **o próprio SDK**,
recuperado de `https://hub.epomaker.com/assets/hid-manager.min-CQ5mLc9W.js`
(125.940 bytes) e beautified. É onde vivem `getLayoutKey`, `setKey`, as rotinas
de luz (`getLighting`, `setLighting`, `initCustomLightValue`,
`setCustomLighting`), a troca de perfil e a montagem dos pacotes de keymap e
iluminação. As citações `[SDK]` apontam para este arquivo; `[JS]` continua
apontando para o bundle do app.

Legenda de evidência:

- **[JS]** — byte, constante ou deslocamento lido diretamente do JS do app.
- **[SDK]** — o mesmo, mas lido do SDK recuperado (`hid-manager.pretty.js`).
- **[INFERIDO]** — dedução a partir de dois ou mais fatos [JS]/[SDK], sem
  confirmação.
- **[HW]** — confirmado em hardware. **Nenhuma linha deste documento é [HW]**: a
  análise foi 100% estática e nenhum dispositivo foi aberto.

---

## 1. Enquadramento

| Fato | Evidência |
|---|---|
| Cada requisição é um `Uint8Array(63)` preenchido a partir do índice 0. | [JS] 105940, 105968, 106348, 106371, 106461, 106616, 106677, 106703, 106915, 106928, 107060, 107107, 107128, 107144, 108461, 108482, 108569, 108655 |
| Cabeçalho fixo de 5 bytes: `[0]` comando, `[1]` sub-comando, `[2..4]` página (BE16), `[4]` comprimento, `[5..63]` payload. | [JS] 105941-105959 (macro), 108940-108946 (`0x0E`), 106686-106692 (eixos), 107069-107083 (SOCD) |
| O byte `[1]` ora é sub-comando puro (`0x24`, `0x25`, `0x22`), ora carrega o slot com bit 7 (`0x19`: `128 \| slot`). | [JS] 107061, 107108, 106678, 106916, 105941 |
| `[4]` é comprimento de payload nos comandos paginados, mas carrega flag/ID em `0x14` (`=1`), `0x21` (`=0/1`), `0x19` delete (id da macro) e `0x23` (índice de linha no `[3]`). | [JS] 108570, 108483, 106218, 106606 |
| Resposta: `[0]` ecoa o comando, `[1]` ecoa o sub-comando, `[2..4]` ecoa a página, `[4]` comprimento, `[5..]` dados. | [JS] 108940 (checa `r[0]==14`, `r[1..3]==0`, `r[4]==22`), 105948 (matcher compara `(e[2]<<8|e[3])`), 106713 (idem), 106925 (idem) |
| **Não há checksum.** Nenhuma soma, XOR ou `255 - (sum & 0xFF)` é calculada no caminho RLW: o SDK passa o `Uint8Array` de 63 bytes direto para `sendReport`. | [JS] o único checksum do bundle está em outras pilhas: 70037, 70538, 73662 (`r[7] = 255 - r.slice(0,7)...`), 38526-38548; [SDK] 11-14 (`send`) |
| Report ID 1 e 63 bytes de dados por report. | [JS] `reportId: 1` em 109190, 109202, 109214, 109226; [SDK] 14 (`this.device.sendReport(1, e)` — o ID vai como argumento, os 63 bytes como dados) |
| O SDK usa **output report** (`sendReport`), não feature report: o ID é passado separado. | [SDK] 14 |
| As respostas chegam por `inputreport` com `reportId` 1; o SDK descarta qualquer outro ID. | [SDK] 21-27 |
| Escritas não esperam resposta: `expectResponse: false` e 5 ms de intervalo entre pacotes. | [JS] 105787, 105977, 106221, 106521, 106743, 107016, 107117, 107150, 108488, 108573, 108661; [SDK] 28, 47 |
| O `execute()` recebe `packets: [Uint8Array]` e é o SDK que escreve no HID. | [JS] 105784-105788, 108929-108935 |
| Sem CRC, sem confirmação de ACK: comandos de escrita usam `expectResponse: false`. | [JS] 105787, 105977, 106221, 106521, 106743, 107016, 107117, 107150, 108488, 108573, 108661 |

Consequência prática: o codec entrega os 63 bytes crus e um helper
`to_feature_report()` que prefixa o report ID. O vendor **não** monta um report
de 64 bytes: passa o ID como argumento separado de `sendReport`. No `hidraw` do
Linux o caminho equivalente é escrever 64 bytes (ID + dados) ou usar o ioctl de
output report — o codec não decide isso, quem implementa [`Transport`] decide.

### 1.1 Geometria da matriz

| Fato | Evidência |
|---|---|
| `matrixIndex = linha * 22 + coluna`, 22 colunas. | [JS] 106509-106510 (`e = Math.floor(n/22)`, `r = n%22`), 107194, 108945 |
| Bitmap de Fn lock cobre 6 linhas: bits 0..5 de cada byte, bits 6-7 proibidos. | [JS] 108945-108947 (`for t < 6`, rejeita `e & 192`) |
| Bitmask de trigger e de travel test aceitam 8 linhas (`e >= 8` corta). | [JS] 106509, 105774, 105792 |
| HE60 Lite: 61 teclas, `matrixIndex` de 22 a 124. | [JS] 103692-103697 (`rows: 5, cols: 15` é a grade física; o comentário do vendor diz "matrixIndex 来自 cmd=0x18") |
| O keymap endereça 132 índices (`0..131`): o blob é `ArrayBuffer(528)` e cada tecla ocupa `4 * matrixIndex`. | [SDK] 2474, 2493-2495 |
| Iluminação custom endereça os mesmos 132 índices, 3 bytes por tecla (`Uint8Array(396)`). | [SDK] 295-302, 401-406 |

---

## 2. Comandos

36 operações estabelecidas. Os nomes vêm das strings `name:` das tarefas
`execute()` do vendor — são os nomes que o próprio app usa nos logs. As linhas
29-36 foram acrescentadas quando o SDK foi recuperado; a numeração segue a
ordem de descoberta, não a ordem dos bytes.

| # | Comando | Nome do vendor | Direção | Evidência |
|---|---|---|---|---|
| 1 | `0x0E [1]=0` | `rlw_fn_lock_diagnostic` | req/resp | [JS] 108924-108951 |
| 2 | `0x14 [4]=1 [5]=1` | `rlw_factory_reset` | req | [JS] 108569-108574 |
| 3 | `0x14 [4]=1` | `rlw_set_win_lock` | req | [JS] 108655-108661 |
| 4 | `0x19 [1]=0x80\|slot` | `rlw_macro_read_{slot}` | req/resp | [JS] 105940-105950 |
| 5 | `0x19 [1]=slot` | `rlw_macro_write_{slot}_{página}` | req | [JS] 105968-105978 |
| 6 | `0x19 [1]=3` | `rlw_macro_delete_{id}` | req | [JS] 106217-106222 |
| 7 | `0x21 [4]=1 [5]=9` | `rlw_get_report_rate` | req/resp | [JS] 108461-108468 |
| 8 | `0x21 [4]=0 [5]=9` | `rlw_set_report_rate` | req | [JS] 108482-108488 |
| 9 | `0x21 [4]=0x18 [5]=4` | `rlw_trigger_config` | req/resp | [JS] 106348-106355 |
| 10 | `0x21 [4]=0x18 [5]=5` | `rlw_trigger_key_{i}` | req/resp | [JS] 106371-106379 |
| 11 | `0x21 [4]=0x18 [5]=6` | `rlw_reset_trigger` | req | [JS] 106530-106536 |
| 12 | `0x21 [4]=0x18 [5]=8` | `rlw_start_calibration` / `rlw_stop_calibration` | req | [JS] 106546-106568 |
| 13 | `0x21 [4]=0x18 [5]=9` | `rlw_save_calibration` | req | [JS] 106577-106584 |
| 14 | `0x21 [4]=0x18 [5]=2` | `travel_test_start` | req | [JS] 105790-105798 |
| 15 | `0x21 [4]=0x18 [5]=3` | `travel_test_stop` | req | [JS] 105783-105788 |
| 16 | `0x21 [4]=0x18 [5]=0\|12\|13` | `rlw_set_trigger_mode{mode}` | req | [JS] 106502-106522 |
| 17 | `0x22 [1]=0x80` | `rlw_adv_key_read` | req/resp | [JS] 106915-106926 |
| 18 | `0x22 [1]=slot` | `rlw_adv_key_write_{slot}` | req | [JS] 107008-107046 |
| 19 | `0x23 [5]=1` | `rlw_open_adc` | req | [JS] 106616-106621 |
| 20 | `0x23 [5]=0` | `rlw_close_adc` | req | [JS] 106628-106633 |
| 21 | `0x23` (device→host) | `adcData` (notificação) | resp | [JS] 106603-106613 |
| 22 | `0x24 [1]=1` | `rlw_socd_read` | req/resp | [JS] 107060-107070 |
| 23 | `0x24 [1]=0` | `rlw_socd_write_page{página}` | req | [JS] 107107-107118 |
| 24 | `0x24 [1]=2` | `rlw_socd_power_read` | req/resp | [JS] 107128-107136 |
| 25 | `0x24 [1]=3` | `rlw_socd_power_write` | req | [JS] 107144-107151 |
| 26 | `0x25 [1]=0` | `rlw_switch_list` | req/resp | [JS] 106677-106685 |
| 27 | `0x25 [1]=2` | `rlw_switch_read` | req/resp | [JS] 106703-106714 |
| 28 | `0x25 [1]=1` | `rlw_switch_write_page{página}` | req | [JS] 106739-106744 |
| 29 | `0x18 [1]=0x80\|camada` | `getLayoutKey_{default,fn}` | req/resp | [SDK] 2239-2256 |
| 30 | `0x18 [1]=0\|2` | `setKeyMapping` / `setFnKeyMapping` | req | [SDK] 2498-2515 |
| 31 | `0x07 [1]=0/1` | `getLightingConfig` / `setLightingConfig` (principal) | req/resp / req | [SDK] 708-745 |
| 32 | `0x08 [1]=0/1` | `getLightingConfig` / `setLightingConfig` (lateral) | req/resp / req | [SDK] 708-745 |
| 33 | `0x0A [1]=1` | `getLightingList` (principal) | req/resp | [SDK] 681-707 |
| 34 | `0x02 [1]=1` | `getLightingList` (lateral) | req/resp | [SDK] 681-707 |
| 35 | `0x09 [1]=128/129` / `0x09 [1]=0\|1` / `0x09 [1]=32` | `getCustomLightValue` / `setCustomLighting` / `getCustomNumber` | req/resp / req / req/resp | [SDK] 746-806 |
| 36 | `0x21 [5]=0x11` / `0x21 [5]=0x12` | `initPresetProfileIndex` / `setProfileIndex` | req + notificação | [SDK] 1563-1640, 117-131 |

---

## 3. Payload por comando

### 3.1 `0x0E` — teclas bloqueadas na Fn

Requisição: 63 bytes, apenas `[0]=0x0E` ([JS] 108925-108926).

Resposta: `[0]=0x0E`, `[1]=[2]=[3]=0`, `[4]=22`, e 22 bytes de bitmap em
`[5..27]`; cada byte é uma coluna, cada bit 0..5 uma linha, bits 6-7 têm de ser
zero ([JS] 108940-108947).

```
[0]=0E [1]=00 [2]=00 [3]=00 [4]=16 [5..27]=bitmap 22 colunas
matrixIndex = bit(0..5) * 22 + coluna
```

### 3.2 `0x14` — opções gerais

- Reset de fábrica: `[4]=1`, `[5]=1`, resto zero ([JS] 108570).
- Win Lock: `[4]=1`, `[12]=lockWin`, `[13]=lockShiftTab`, `[14]=lockAltTab`,
  `[15]=lockAltF4`, `[18]=is6KeyMode` ([JS] 108656).
- Não existe pacote de **leitura** das opções: o app usa os flags vindos de
  `initInfo()` do SDK ([JS] 108600-108635).

### 3.3 `0x19` — macros

Slot de 256 bytes na memória do teclado ([JS] 105856-105898):

| Offset | Campo |
|---|---|
| 0 | `macroIndex & 0x7F` |
| 1 | modo: 0 = uma vez, 1 = N repetições, 2 = sempre, 3 = ao soltar |
| 3 | `passos * 4` (0 ou 255 = slot vazio; >248 inválido) |
| 4..6 | `loopCount` BE16 (0 → 1 na escrita) |
| 8 + n*4 | passo: `[code, (state<<4)\|type, intervalHi, intervalLo]` |

O intervalo do **último** passo é sempre gravado como 0 ([JS] 105894).
Máximo de 20 passos ([JS] 105885).

Leitura: `[1] = 0x80 | slot`; cada página vem com `[2..4]=página`,
`[4]=len`, dados em `[5..]`; o app remonta em `offset = página * 58` e para
quando `[4]==0` ou quando chega a página 4 ([JS] 105941-105959).

Escrita: `[1]=slot`, `[2..4]=página`, `[4]=len`, dados em `[5..]`, 5 páginas de
58 bytes → 290 ≥ 256 ([JS] 105968-105977).

Exclusão: `[1]=3`, `[4]=id` (o ID ocupa o byte de comprimento) ([JS] 106218).

### 3.4 `0x21 [4]=1` — report rate

Leitura: `[4]=1`, `[5]=9`; resposta traz o divisor em `[6]` ([JS] 108462-108470).
Escrita: `[4]=0`, `[5]=9`, `[6]=1`, `[7]=divisor` ([JS] 108483).

| Enum do app | Divisor | Hz |
|---|---|---|
| 3 | 1 | 1000 |
| 4 | 2 | 500 |
| 5 | 4 | 250 |
| 6 | 8 | 125 |

Mapas `OR` (enum→divisor) e `kR` (divisor→enum) em [JS] 108424-108435.

### 3.5 `0x21 [4]=0x18` — curso / RT / calibração

O byte `[5]` é seletor **ou** modo de escrita; os dois espaços não colidem
(seletores 2,3,4,5,6,8,9; modos 0,12,13).

| `[5]` | Significado | Bytes extras |
|---|---|---|
| 4 | ler configuração global | — |
| 5 | ler uma tecla | `[6]=linha`, `[7]=coluna` |
| 6 | reset do curso | — |
| 8 | calibração | `[6]=0` inicia, `[6]=1` para |
| 9 | salvar calibração | — |
| 2 | travel test start | bitmask 22 colunas em `[6..28]` |
| 3 | travel test stop | — |
| 0/12/13 | escrever lote | bloco de 31 bytes em `[5..36]` |

Evidências: 106348-106354, 106371-106378, 106530, 106546-106563, 106577,
105790-105792, 105783-105786, 106502-106518.

Leitura da configuração global ([JS] 106358-106362):
`unit = ([7]==0 ? 10 : [7]) / 100` mm, `maxTravel = [9]<<8 | [6]`,
`minTravel = [10]`.

Leitura por tecla ([JS] 106382-106388):
`mode = [6]`, `travel = [11]<<8 | [7]`, `interval1 = [13]<<8 | [9]`,
`interval2 = [14]<<8 | [10]`.

Bloco de escrita (31 bytes a partir de `[5]`, [JS] 106502-106518):

```
t[0]      = mode (0 = curso simples, 12 = RT simétrico, 13 = RT assimétrico)
t[1..23]  = bitmask: t[coluna+1] |= 1 << linha
t[23..25] = travel & 0xFF (duplicado)
t[25]     = interval1 & 0xFF
t[26]     = interval2 & 0xFF
t[27..29] = travel >> 8 (duplicado)
t[29]     = interval1 >> 8
t[30]     = interval2 >> 8
```

### 3.6 `0x22` — teclas avançadas (40 slots)

Leitura: `[1]=0x80`, 40 páginas, uma por slot; `[2..4]` = índice do slot,
`[4]=50`, dados em `[5..]` ([JS] 106916-106931).

Escrita: `[1]=slot`, `[4]=50`, `[5]=typeCode`, dados a partir de `[6]`
([JS] 107013).

| Type | Nome | Layout a partir de `[5]` |
|---|---|---|
| 1 | DKS | `[1..5]` pontos de curso; `[5+t*8..]` 4 ações; `[9+t*8..]` 4 estados por ação |
| 2 | MT | `[1..5]` hold, `[5..9]` click, `[9]` duração (décimos, default 20) |
| 3 | TGL | `[1..5]` ação |
| 4 | RS | `[1..5]` ação 1, `[5..7]` posição 1, `[7..11]` ação 2, `[11..13]` posição 2 |

Cada "ação" tem 4 bytes `[code1, code2, code3, code4]`; quando `code1 == 18`
(mouse) o vendor troca os bytes 2 e 3 na serialização ([JS] 107018-107021,
106966-106972).

Na camada de keymap, `code1 = 23` marca a tecla como avançada e `[2]` guarda o
slot ([JS] 107385-107387, 108074).

### 3.7 `0x23` — ADC

Ligar: `[5]=1`; desligar: `[5]=0` ([JS] 106617, 106629).

Notificação: `[0]=0x23`, `[3]=linha`, 22 canais de 16 bits big-endian em
`[5 + 2i] << 8 | [6 + 2i]` ([JS] 106606-106611).

### 3.8 `0x24` — SOCD (20 slots, 2 páginas)

Sub-comandos: 0 escrita, 1 leitura, 2 power read, 3 power write
([JS] 106848-106852).

Slot = 4 bytes `[state, model, keyCode1, keyCode2]`; vazio é
`[7, 255, 255, 255]`, e a escrita força `state = 1` quando há par
([JS] 106853, 107078-107083, 107112).

Página: `[2..4]=página`, `[4]=40`, 10 slots a partir de `[5]`
([JS] 107108-107112). Leitura: matcher espera a página 1 como última
([JS] 107069).

Power: leitura `[1]=2`, resposta `[5]==1` = ligado; escrita `[1]=3`, `[2]=1`,
`[3]=0/1` ([JS] 107129-107145).

Modelos: `dR` (0→3, 1→1, 2→2, 3→4) e `fR` (1→1, 2→2, 3→0, 4→3)
([JS] 106874-106885).

### 3.9 `0x25` — tipo de eixo

Lista: `[1]=0`; resposta `[4]=len`, contagem BE16 em `[5..7]`, IDs a partir de
`[7]`, zeros descartados ([JS] 106677-106694).

Leitura de página: `[1]=2`, `[2..4]=página`, dados em `[5..]`, 58 bytes por
página ([JS] 106703-106719).

Escrita de página: `[1]=1`, `[2..4]=página`, `[4]=len`, dados em `[5..]`;
tabela inteira tem 132 bytes em 3 páginas ([JS] 106730-106744).

### 3.10 Perfis (`0x21` `[5]=0x11` / `[5]=0x12`)

`rlwProfiles = { deviceIds: [1, 2, 3, 4] }` ([JS] 104810-104812). HE30 PRO usa
`profileCount = 4` e HE60 Lite `profileCount = 1` ([JS] 105610-105614,
104680-104682).

Consulta: `[0]=0x21`, `[5]=0x11` ([SDK] 1566), `expectResponse: false`
([SDK] 1581).

Troca: `[0]=0x21`, `[5]=0x12`, `[6]=índice` ([SDK] 1622), com `priority: high`
e `expectResponse: false` ([SDK] 1625-1631); antes de enviar, o SDK esvazia a
fila de comandos pendentes ([SDK] 1621).

A resposta dos dois **não** chega pelo `matcher`: `_onPacket` intercepta
qualquer `0x21` com `[5]` 17 ou 18 e emite o evento `presetIndex` com
`index = [6]`, antes de olhar o `_waiter` ([SDK] 117-131). Ou seja, a leitura do
perfil é uma notificação assíncrona (`source: query_or_unsolicited`) e o eco da
troca vem marcado como `set_response`.

```
consulta  [0]=21 [1..5]=00 [5]=11                  → notificação [0]=21 [5]=11 [6]=índice
troca     [0]=21 [1..5]=00 [5]=12 [6]=índice       → notificação [0]=21 [5]=12 [6]=índice
```

O vendor só recusa índice negativo; o teto é o `deviceIds` do modelo — no HE60
Lite só existe o índice 0.

### 3.11 `0x18` — keymap (2 camadas, 132 teclas de 4 bytes)

O blob de uma camada tem **528 bytes** = 132 teclas × 4 ([SDK] 2474), com cada
tecla em `4 * matrixIndex` — o mesmo `matrixIndex = linha * 22 + coluna` da
seção 1.1.

**Leitura.** Um único pacote, sem payload: `[0]=0x18`,
`[1] = 0x80 | camada` (128 = padrão, 130 = Fn) ([SDK] 2242). O dispositivo
devolve as páginas em sequência; o SDK considera a leitura terminada quando
chega a página **9** (`matcher: (e[2]<<8|e[3]) == 9`), com `idleTimeout` de
300 ms entre pacotes ([SDK] 2246-2249).

Resposta: `[0]=0x18`, `[1]=0x80|camada` (o SDK descarta pacotes com outro
`[1]`), `[2..4]=página` BE16, `[4]=len`, e `floor(len/4)` teclas de 4 bytes a
partir de `[5]`, endereçadas por `índice = 14 * página + t` ([SDK] 2263-2273).

```
[0]=18 [1]=80|camada [2..4]=página [4]=len [5..]= 14 teclas × 4 bytes
índice = página * 14 + posição
```

[INFERIDO]: o `len` da resposta espelha o da escrita — 56 nas páginas 0..8 e 24
na 9. O vendor não assume isso: ele lê `floor(len/4)` teclas de cada pacote
([SDK] 2267), então o decoder do crate também aceita qualquer `len` múltiplo de
4 e descarta índices acima de 131.

**Escrita.** O blob de 528 bytes é fatiado em páginas de 56 bytes
(`i = 528 % 56 = 24`, `a = 10`) ([SDK] 2499-2501). Cada pacote leva
`[0]=0x18`, `[1]=camada` (0 = padrão, 2 = Fn — note que a escrita usa o índice
cru, não `0x80|`), `[2..4]=página` BE16, `[4]=len`, dados a partir de `[5]`,
com `expectResponse: false` ([SDK] 2504-2512).

```
página 0..8: [0]=18 [1]=00|02 [2..4]=n [4]=38(56) [5..60]=56 bytes
página 9:    [0]=18 [1]=00|02 [2..4]=9 [4]=18(24) [5..28]=24 bytes
```

**Não existe escrita de slot único.** A menor unidade é a página de 14 teclas:
gravar uma tecla exige reler a camada (ou já tê-la em memória) e reenviar a
página inteira — o codec faz isso em `KeyLayer::set_slot_packet`.

**Os 4 bytes de uma tecla** ([SDK] 2491-2495 na escrita, 2270-2320 na leitura):

| `code1` | Significado | Bytes 1..3 |
|---|---|---|
| 0 / 1 | tecla comum (1 = `KeyFn` na camada padrão) | `hidCode`, `code3`, `code4` |
| 16 | macro | `hidCode`, **id da macro**, 0 (o quarto byte é sempre zerado na escrita) |
| 18 | mouse | **bytes 1 e 2 trocados**: `[18, code3, hidCode, code4]` |
| 19 | combinação de até 3 teclas | `hidCode` (1ª), 3ª, 4ª |
| 23 | tecla avançada | `slot` (0..39), 0, 0 |
| 24 / 25 | gamepad clássico / Xbox 360 | `hidCode`, `code3`, `code4` |

Tecla vazia é `[0,0,0,0]`; o vendor ainda zera o `hidCode` quando não há
`code1`, `code3` nem `code4` ([SDK] 2495).

### 3.12 `0x07` / `0x08` — efeito de iluminação com cor

`0x07` é a luz principal, `0x08` a lateral (constantes `o = 7` e `s = 8` em
[SDK] 648-662).

**Leitura:** `[1]=1` ([SDK] 710). Resposta: `[4]=len` e 12 campos em `[5..16]`
— `mode`, `brightness`, `speed`, `fg.r`, `fg.g`, `fg.b`, `bg.r`, `bg.g`,
`bg.b`, `direction`, `fullColor`, `power` ([SDK] 711-733).

**Escrita:** `[1]=0`, `[4]=14`, e os mesmos 12 campos em `[5..16]` mais
`[17]=timer` ([SDK] 740). O comprimento declarado é 14 mas só 13 bytes têm
dono; `[18]` fica zero.

```
[0]=07|08 [1]=00 [2..4]=00 [4]=0E
[5]=mode [6]=brilho [7]=velocidade [8..10]=fg.rgb [11..13]=bg.rgb
[14]=direção [15]=fullColor [16]=power [17]=timer [18]=00
```

`power` é invertido em relação ao nome: `openLighting` grava 0 e
`closedLighting` grava 1 ([SDK] 4413-4423). O `timer` não volta na leitura.

### 3.13 `0x0A` / `0x02` — lista de efeitos

`0x0A` principal (`l = 10`), `0x02` lateral (`a = 2`); pedido `[1]=1`
([SDK] 683).

Resposta: `[4]=len`, dados em `[5..5+len]`. Os primeiros `len-4` bytes são os
índices de efeito aceitos; os **quatro últimos** são `reservado[0]`,
`reservado[1]`, `maxSpeed`, `maxBrightness` — o vendor só lê os dois últimos
(`i[r-2]` e `i[r-1]`, [SDK] 697-702), então o papel dos dois anteriores é
[INFERIDO] desconhecido.

O app ainda concatena `100` (ritmo de música, se `isMusicRhythm`) e `10`
(custom) na lista principal ([SDK] 690-691) — isso é do app, não do firmware:
um `mode` 10 ou 100 pode não aparecer na resposta do dispositivo.

### 3.14 `0x09` — camada custom de cor por tecla

Duas camadas de 396 bytes = 132 teclas × 3 (R, G, B) ([SDK] 295-302 e
401-406).

**Leitura:** `[1]=128` para `layer0`, `[1]=129` para `layer1` ([SDK] 761),
`collectPages` até a página **7** ([SDK] 765). Resposta com `[4]=len`, 3 bytes
por tecla em `[5..]`, endereçadas por `índice = 18 * página + e` ([SDK] 775).
A leitura é considerada completa com 8 páginas ([SDK] 785).

**Escrita:** sempre 8 pacotes de 54 bytes, `[1]=camada` (0 ou 1), `[2..4]=página`
BE16, `[4]=54`, dados em `[5..59]` ([SDK] 796-800). A última página só tem 18
bytes reais (396 = 7×54 + 18) e vai preenchida com zeros; `expectResponse:
false`.

```
[0]=09 [1]=00|01 [2..4]=página 0..7 [4]=36(54) [5..58]= 18 teclas × RGB
```

**Camada em uso:** `[0]=0x09`, `[1]=32` ([SDK] 748); o matcher é
`[0]==9 && [1] != 128 && [1] != 129` e o valor sai de `[1]` ([SDK] 749-751).
[INFERIDO]: o firmware responde `[1] = camada` (0/1) em vez de ecoar o `32` do
pedido — se ecoasse, o matcher devolveria 32 e a camada nunca seria válida.

A cor por tecla só aparece no dispositivo quando o efeito é o modo custom (10).

### 3.15 `0x0D` / `0x01` — identificação e mapa de suporte

Implementado em `src/identify.rs` (`init_product_request`, `ProductInfo::decode`,
`init_support_request`, `SupportMap::decode`), com vetor de conformidade em
`crates/conformance-vectors`.

`0x0D` (`initProduct`, [SDK] 1314-1345): requisição `[0]=13` sem payload,
repetida até 3 vezes. Resposta: `[3]=status` (0 = ok), `[4]=len`, e uma string
UTF-8 em `[5..5+len]` separada por vírgulas; o campo 5 é a versão de firmware,
com `V` removido e `_` trocado por `.` ([SDK] 1326-1336).

`0x01` (`initSupport`, [SDK] 1346-1400): requisição `[0]=1`. Resposta com 18
bytes de flags em `[5..22]`: `n[0]==1` trava de teclas; `n[9]` SOCD; `n[10]`
super performance; `n[11]` modo super performance; bits de `n[12]` (7→0): 6-key
switch, report key settings, ritmo de música, dead band, poll rate, mais
switches, DKS com mouse, **luz custom**; bits de `n[13]` (5→0): calibração por
tecla, RKRT, RS, gamepad, troca de posição de luz, alta precisão; `n[14]`
calibrado; bits de `n[15]` (3→0): Alt+Tab, Alt+F4, Shift+Tab, Win; `n[16]`
ritmo de música ligado; bit 0 de `n[17]` modo 6 teclas.

---

## 4. O que não foi estabelecido

| Lacuna | Por quê |
|---|---|
| Semântica dos dois bytes antes de `maxSpeed`/`maxBrightness` na lista de efeitos | O SDK os ignora (`i.slice(0, r - 4)`); nenhum código do app os lê. |
| Significado dos 4 bytes de `mode` 10 e 100 que o app injeta na lista | São constantes do app (`isMusicRhythm`, custom), não vêm do dispositivo. |
| Bytes `[16]`, `[17]`, `[19..63]` do pacote `0x14` | Nunca escritos no JS; só 12-15 e 18 têm dono conhecido. |
| Semântica dos modelos de SOCD além do mapa de tradução (`dR`/`fR`) | O app só converte entre os dois enums. |
| Significado dos bits de `0x0E` além de "bloqueado na Fn" | O app só usa para marcar `fnDisable`. |
| Campos da string de `0x0D` além do índice 5 (versão) | O app lê `i[5]` e guarda o resto sem interpretar. |
| Se o firmware espera `sendReport` (output) ou aceita feature report | O SDK usa `sendReport(1, ...)`; o `hidraw` do Linux aceita os dois caminhos, e o correto só se confirma em hardware. |
| Papel de `0x21 [5]=1/7/8/15` como notificações espontâneas | O SDK as desvia para `triggerData`/`calibration` ([SDK] 131, 180-230), mas o gatilho exato de cada uma não está no JS. |

O que saiu desta lista com a recuperação do SDK: keymap (leitura, escrita,
paginação, bytes por tecla), iluminação (efeito, cor, listas, camada custom
paginada), troca de perfil, formato do transporte (63 bytes + report ID 1 via
`sendReport`, sem checksum) e identificação/versão (`0x0D`, `0x01`).

Nada foi inventado para cobrir as lacunas restantes: o crate simplesmente não
expõe essas operações.

---

## 5. Tabela de evidência consolidada

| # | Afirmação | Arquivo:linha | Tipo |
|---|---|---|---|
| 1 | VID 11836 (0x2E3C) e PIDs 50021/50022/50023/50024 | `bundle.pretty.js:109181-109228` | [JS] |
| 2 | usagePage 65307, usage 145, reportId 1, protocolVersion 1.1.6 | `bundle.pretty.js:109184-109193` | [JS] |
| 3 | SDK é inicializado com `deviceFilters` de usagePage 65307 / usage 145 | `bundle.pretty.js:109099-109110` | [JS] |
| 4 | SDK é carregado por `import('./hid-manager.min-CQ5mLc9W.js')`; o arquivo foi recuperado em `re/vendor/hid-manager.pretty.js` | `bundle.pretty.js:109099`; `hid-manager.pretty.js:1` | [JS] |
| 5 | Requisições são `Uint8Array(63)` | `bundle.pretty.js:105940` | [JS] |
| 6 | Cabeçalho: comando `[0]`, sub `[1]`, página BE16 `[2..4]`, len `[4]`, dados `[5..]` | `bundle.pretty.js:105941-105959` | [JS] |
| 7 | Resposta ecoa comando/sub/página e traz len em `[4]` | `bundle.pretty.js:108940-108946` | [JS] |
| 8 | Sem checksum no caminho RLW | `bundle.pretty.js:105600-109300` (nenhuma ocorrência de soma) | [JS] |
| 9 | Checksums `255 - sum` existem, mas em outras pilhas | `bundle.pretty.js:70037, 70538, 73662` | [JS] |
| 10 | O SDK envia 63 bytes com o ID separado: `sendReport(1, e)` | `hid-manager.pretty.js:11-14` | [SDK] |
| 11 | Estride da matriz = 22 colunas | `bundle.pretty.js:106509-106510` | [JS] |
| 12 | Bitmap de Fn lock: 22 bytes, 6 bits por coluna, `bit*22+col` | `bundle.pretty.js:108945-108947` | [JS] |
| 13 | Travel test aceita linha < 8, coluna < 22 | `bundle.pretty.js:105774` | [JS] |
| 14 | `0x0E` requisição = só `[0]=14` | `bundle.pretty.js:108925-108926` | [JS] |
| 15 | `0x14` reset: `[4]=1, [5]=1` | `bundle.pretty.js:108570` | [JS] |
| 16 | `0x14` win lock em `[12..16]` e `[18]` | `bundle.pretty.js:108656` | [JS] |
| 17 | `0x19` leitura: `[1]=128\|slot` | `bundle.pretty.js:105941` | [JS] |
| 18 | `0x19` leitura: página `[2..4]`, len `[4]`, dados `[5..]`, offset `página*58` | `bundle.pretty.js:105954-105959` | [JS] |
| 19 | `0x19` escrita: 5 páginas de 58 bytes | `bundle.pretty.js:105967-105978` | [JS] |
| 20 | `0x19` delete: `[1]=3`, `[4]=id` | `bundle.pretty.js:106218` | [JS] |
| 21 | Layout do slot de macro (256 B, campos, 20 passos) | `bundle.pretty.js:105856-105898` | [JS] |
| 22 | `0x21` report rate leitura `[4]=1 [5]=9`, valor em `[6]` | `bundle.pretty.js:108462-108470` | [JS] |
| 23 | `0x21` report rate escrita `[4]=0 [5]=9 [6]=1 [7]=divisor` | `bundle.pretty.js:108483` | [JS] |
| 24 | Mapas enum↔divisor do report rate | `bundle.pretty.js:108424-108435` | [JS] |
| 25 | `0x21/0x18/4` config global e offsets de resposta | `bundle.pretty.js:106349-106362` | [JS] |
| 26 | `0x21/0x18/5` leitura por tecla e offsets de resposta | `bundle.pretty.js:106372-106388` | [JS] |
| 27 | `0x21/0x18/6` reset, `/9` save, `/8` start-stop calibração | `bundle.pretty.js:106531, 106547, 106563, 106578` | [JS] |
| 28 | `0x21/0x18/2,3` travel test e bitmask | `bundle.pretty.js:105791-105798` | [JS] |
| 29 | Bloco de 31 bytes do `rlw_set_trigger_mode` | `bundle.pretty.js:106503-106518` | [JS] |
| 30 | Modo derivado do RT: 12 simétrico, 13 assimétrico | `bundle.pretty.js:106525` | [JS] |
| 31 | `0x22` leitura: `[1]=128`, 40 páginas de 50 bytes | `bundle.pretty.js:106916-106931` | [JS] |
| 32 | `0x22` escrita: `[1]=slot`, `[4]=50`, `[5]=typeCode` | `bundle.pretty.js:107013` | [JS] |
| 33 | Layouts DKS/MT/TGL/RS dos slots avançados | `bundle.pretty.js:106974-106992, 107022-107040` | [JS] |
| 34 | Troca de bytes quando `code1 == 18` | `bundle.pretty.js:106966-106972, 107018-107021` | [JS] |
| 35 | `code1` 23 = avançada, 16 = macro, 19 = combinação | `bundle.pretty.js:107385-107387` | [JS] |
| 36 | `0x23` abrir/fechar: `[5]=1` / `[5]=0` | `bundle.pretty.js:106617, 106629` | [JS] |
| 37 | Formato da notificação ADC (linha em `[3]`, 22 canais BE16) | `bundle.pretty.js:106606-106611` | [JS] |
| 38 | `0x24` sub-comandos 0/1/2/3 | `bundle.pretty.js:106848-106852` | [JS] |
| 39 | Slot SOCD de 4 bytes e marca de vazio `[7,255,255,255]` | `bundle.pretty.js:106853, 107078-107083` | [JS] |
| 40 | Página SOCD: 10 slots, 40 bytes, `[4]=40` | `bundle.pretty.js:107108-107112` | [JS] |
| 41 | Power SOCD leitura `[1]=2`, escrita `[1]=3` | `bundle.pretty.js:107129, 107145` | [JS] |
| 42 | `0x25` lista: contagem BE16 em `[5..7]`, IDs a partir de `[7]` | `bundle.pretty.js:106686-106692` | [JS] |
| 43 | `0x25` leitura/escrita de página em `[1]=2` / `[1]=1` | `bundle.pretty.js:106703, 106739-106744` | [JS] |
| 44 | Tabela de eixos = 132 bytes, 3 páginas de 58 | `bundle.pretty.js:106730-106733` | [JS] |
| 45 | Perfis: `deviceIds [1,2,3,4]`, HE30 com 4, HE60 com 1 | `bundle.pretty.js:104810-104812, 105610, 104681` | [JS] |
| 46 | Troca de perfil: `0x21 [5]=0x12 [6]=índice` | `hid-manager.pretty.js:1622, 1625-1631` | [SDK] |
| 47 | Keymap: leitura `0x18 [1]=128/130`, blob de 528 bytes, 10 páginas de 56 | `hid-manager.pretty.js:2242, 2474, 2500-2508` | [SDK] |
| 48 | Iluminação: `0x07`/`0x08` efeito, `0x0A`/`0x02` lista, `0x09` camada custom | `hid-manager.pretty.js:683, 710, 740, 761, 798` | [SDK] |
| 49 | Versão de firmware = campo 5 da string de `0x0D`, com `V` removido e `_`→`.` | `bundle.pretty.js:105825, 108887`; `hid-manager.pretty.js:1326-1336` | [JS]+[SDK] |
| 50 | Limites de macro: 10 slots, 20 ações | `bundle.pretty.js:104703-104712, 105885` | [JS] |
| 51 | Curso: 0,1–3,2 mm, default 1,6, escala 100 | `bundle.pretty.js:104762-104772` | [JS] |
| 52 | Eixos do HE60: 1 HM1, 2 HH1, 3 CY1, 5 TC1 | `bundle.pretty.js:104775-104793` | [JS] |
| 53 | Enum de report rate suportado: 3, 4, 5, 6 | `bundle.pretty.js:104800` | [JS] |
| 54 | Seletor `[5]` compartilha espaço entre modo de escrita e leitura | `bundle.pretty.js:106349, 106372, 106519` | [INFERIDO] |
| 55 | `0x23` usa `[3]` como linha porque `[2..4]` é a "página" | `bundle.pretty.js:106606` | [INFERIDO] |
| 56 | Respostas chegam por `inputreport` com `reportId` 1 | `hid-manager.pretty.js:21-27` | [SDK] |
| 57 | Escritas mandam 5 ms de intervalo e `expectResponse: false` | `hid-manager.pretty.js:28, 47` | [SDK] |
| 58 | Keymap: leitura `[0]=24 [1]=128` (padrão) ou `130` (Fn) | `hid-manager.pretty.js:2242` | [SDK] |
| 59 | Keymap: leitura termina na página 9, `idleTimeout` 300 ms | `hid-manager.pretty.js:2246-2249` | [SDK] |
| 60 | Keymap: resposta ecoa `[1]=128/130` e é descartada se não bater | `hid-manager.pretty.js:2263-2264` | [SDK] |
| 61 | Keymap: `índice = 14 * página + t`, 4 bytes por tecla a partir de `[5]` | `hid-manager.pretty.js:2265-2273` | [SDK] |
| 62 | Keymap: blob de 528 bytes, 4 por tecla | `hid-manager.pretty.js:2474, 2493-2495` | [SDK] |
| 63 | Keymap: macro zera `code4`; mouse troca os bytes 1 e 2 | `hid-manager.pretty.js:2491-2494` | [SDK] |
| 64 | Keymap: páginas de 56, 10 pacotes, última com 24 | `hid-manager.pretty.js:2499-2508` | [SDK] |
| 65 | Keymap: escrita usa `[1]=0` (padrão) / `2` (Fn), sem `0x80` | `hid-manager.pretty.js:2505, 2433-2452` | [SDK] |
| 66 | Iluminação: comandos `0x02`, `0x07`, `0x08`, `0x09`, `0x0A` | `hid-manager.pretty.js:648-662` | [SDK] |
| 67 | Efeito: leitura `[1]=1`, 12 campos em `[5..17]` | `hid-manager.pretty.js:710-733` | [SDK] |
| 68 | Efeito: escrita `[1]=0`, `[4]=14`, `timer` em `[17]` | `hid-manager.pretty.js:740` | [SDK] |
| 69 | Lista: modos = `len-4` primeiros bytes, tetos nos dois últimos | `hid-manager.pretty.js:697-702` | [SDK] |
| 70 | Lista: app concatena 100 (música) e 10 (custom) | `hid-manager.pretty.js:690-691` | [SDK] |
| 71 | Custom: leitura `[1]=128/129`, 8 páginas, `índice = 18*página + e` | `hid-manager.pretty.js:761-777` | [SDK] |
| 72 | Custom: escrita `[4]=54` fixo, 8 pacotes de 54 bytes | `hid-manager.pretty.js:796-800` | [SDK] |
| 73 | Custom: 396 bytes por camada, `maxKeys = 132` | `hid-manager.pretty.js:295-302, 679-680` | [SDK] |
| 74 | Custom: `getCustomNumber` = `[0]=9 [1]=32`, matcher exclui 128/129 | `hid-manager.pretty.js:746-755` | [SDK] |
| 75 | Custom: `complete` = 8 páginas lidas | `hid-manager.pretty.js:785` | [SDK] |
| 76 | Perfil: consulta `0x21 [5]=0x11`, troca `[5]=0x12 [6]=índice` | `hid-manager.pretty.js:1566, 1622` | [SDK] |
| 77 | Perfil: resposta interceptada antes do matcher, `index = [6]` | `hid-manager.pretty.js:117-131` | [SDK] |
| 78 | Identificação: `0x0D` sem payload, string CSV em `[5..5+len]`, status em `[3]` | `hid-manager.pretty.js:1314-1345` | [SDK] |
| 79 | Suporte: `0x01`, 18 bytes de flags em `[5..22]` | `hid-manager.pretty.js:1346-1400` | [SDK] |

Veredito: 36 comandos documentados com byte exato — os 28 do bundle do app mais
8 que só existiam no SDK (keymap, três de iluminação, camada custom, perfil,
identificação e suporte). O transporte também saiu do campo [INFERIDO]: o SDK
manda 63 bytes por `sendReport(1, ...)`, sem checksum. O que resta em aberto é
de hardware (se o firmware aceita output report pelo `hidraw`) e de payload não
lido pelo app, listado na seção 4.
