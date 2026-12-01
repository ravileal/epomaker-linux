# Protocolo 睿联威 (Ruilianwei / RLW) — HE60 Lite e HE30 PRO

Documento de engenharia reversa da pilha **睿联威**, a única das pilhas de
teclado da EPOMAKER sem implementação aberta. Alvo: VID `0x2E3C` (11836),
usage page `0xFF1B` (65307), usage 145, report ID 1.

Fonte única: `re/vendor/bundle.pretty.js` (4.043.294 bytes, 153.100 linhas) — o
bundle do app "hub" que registra os quatro modelos e carrega, por `import()`
dinâmico, o SDK `./hid-manager.min-CQ5mLc9W.js`.

Legenda de evidência:

- **[JS]** — byte, constante ou deslocamento lido diretamente do JS do vendor.
- **[INFERIDO]** — dedução a partir de dois ou mais fatos [JS], sem confirmação.
- **[HW]** — confirmado em hardware. **Nenhuma linha deste documento é [HW]**: a
  análise foi 100% estática e nenhum dispositivo foi aberto.

> O SDK `hid-manager.min-CQ5mLc9W.js` **não está presente** nos artefatos
> locais (só a string do `import()` em `bundle.pretty.js:109099`). Tudo que o
> SDK faz — abrir HID, montar a feature report, traduzir keymap e luz — está
> fora do alcance deste documento.

---

## 1. Enquadramento

| Fato | Evidência |
|---|---|
| Cada requisição é um `Uint8Array(63)` preenchido a partir do índice 0. | [JS] 105940, 105968, 106348, 106371, 106461, 106616, 106677, 106703, 106915, 106928, 107060, 107107, 107128, 107144, 108461, 108482, 108569, 108655 |
| Cabeçalho fixo de 5 bytes: `[0]` comando, `[1]` sub-comando, `[2..4]` página (BE16), `[4]` comprimento, `[5..63]` payload. | [JS] 105941-105959 (macro), 108940-108946 (`0x0E`), 106686-106692 (eixos), 107069-107083 (SOCD) |
| O byte `[1]` ora é sub-comando puro (`0x24`, `0x25`, `0x22`), ora carrega o slot com bit 7 (`0x19`: `128 \| slot`). | [JS] 107061, 107108, 106678, 106916, 105941 |
| `[4]` é comprimento de payload nos comandos paginados, mas carrega flag/ID em `0x14` (`=1`), `0x21` (`=0/1`), `0x19` delete (id da macro) e `0x23` (índice de linha no `[3]`). | [JS] 108570, 108483, 106218, 106606 |
| Resposta: `[0]` ecoa o comando, `[1]` ecoa o sub-comando, `[2..4]` ecoa a página, `[4]` comprimento, `[5..]` dados. | [JS] 108940 (checa `r[0]==14`, `r[1..3]==0`, `r[4]==22`), 105948 (matcher compara `(e[2]<<8|e[3])`), 106713 (idem), 106925 (idem) |
| **Não há checksum.** Nenhuma soma, XOR ou `255 - (sum & 0xFF)` é calculada no caminho RLW. | [JS] o único checksum do bundle está em outras pilhas: 70037, 70538, 73662 (`r[7] = 255 - r.slice(0,7)...`), 38526-38548 |
| Report ID 1 e 64 bytes por report. | [JS] `reportId: 1` em 109190, 109202, 109214, 109226; [INFERIDO] 63 bytes de payload + report ID = 64 bytes de feature report |
| O `execute()` recebe `packets: [Uint8Array]` e é o SDK que escreve no HID. | [JS] 105784-105788, 108929-108935 |
| Sem CRC, sem confirmação de ACK: comandos de escrita usam `expectResponse: false`. | [JS] 105787, 105977, 106221, 106521, 106743, 107016, 107117, 107150, 108488, 108573, 108661 |

Consequência prática: o codec entrega os 63 bytes crus e um helper
`to_feature_report()` que prefixa o report ID. Se o `hidraw` do kernel exigir
um checksum no último byte, isso **não** está estabelecido por este material.

### 1.1 Geometria da matriz

| Fato | Evidência |
|---|---|
| `matrixIndex = linha * 22 + coluna`, 22 colunas. | [JS] 106509-106510 (`e = Math.floor(n/22)`, `r = n%22`), 107194, 108945 |
| Bitmap de Fn lock cobre 6 linhas: bits 0..5 de cada byte, bits 6-7 proibidos. | [JS] 108945-108947 (`for t < 6`, rejeita `e & 192`) |
| Bitmask de trigger e de travel test aceitam 8 linhas (`e >= 8` corta). | [JS] 106509, 105774, 105792 |
| HE60 Lite: 61 teclas, `matrixIndex` de 22 a 124. | [JS] 103692-103697 (`rows: 5, cols: 15` é a grade física; o comentário do vendor diz "matrixIndex 来自 cmd=0x18") |

---

## 2. Comandos

28 operações estabelecidas. Os nomes vêm das strings `name:` das tarefas
`execute()` do vendor — são os nomes que o próprio app usa nos logs.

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

### 3.10 Perfis

`rlwProfiles = { deviceIds: [1, 2, 3, 4] }` ([JS] 104810-104812). HE30 PRO usa
`profileCount = 4` e HE60 Lite `profileCount = 1` ([JS] 105610-105614,
104680-104682). A troca é feita por `setProfileIndex(deviceId)` **no SDK**
([JS] 105736); não há pacote de perfil no JS público.

---

## 4. O que não foi estabelecido

| Lacuna | Por quê |
|---|---|
| Comando de identificação / versão | Vem de `initData()` do SDK; o app lê `infos[5]` como firmware ([JS] 108887, 105825). Nenhum byte de requisição aparece. |
| Leitura/escrita de keymap | Feita por `getLayoutKey(layer)` / `setKey(lista, layer, {all})` do SDK ([JS] 107450, 107802); o formato do pacote não existe no bundle. O comentário do vendor em 103696 cita `cmd=0x18` como origem do `matrixIndex`, mas sem payload. |
| Iluminação (efeito, cor, camadas custom) | `getLighting` / `setLighting` / `initCustomLightValue` / `setCustomLighting` do SDK ([JS] 108227, 108236, 108343, 108350). |
| Troca de perfil | `setProfileIndex` / `openProfileIndex` do SDK ([JS] 105709, 105736). |
| Formato do transport (checksum, tamanho real do report) | O SDK monta; `reportId: 1` é o único dado [JS]. |
| Semântica de `0x14` `[16]`, `[17]`, `[19..63]` | Nunca escritos no JS; só 12-15 e 18. |
| Significado dos bits de `0x0E` além de "bloqueado na Fn" | O app só usa para marcar `fnDisable`. |

Nada foi inventado para cobrir essas lacunas: o crate simplesmente não expõe
essas operações.

---

## 5. Tabela de evidência consolidada

| # | Afirmação | Arquivo:linha | Tipo |
|---|---|---|---|
| 1 | VID 11836 (0x2E3C) e PIDs 50021/50022/50023/50024 | `bundle.pretty.js:109181-109228` | [JS] |
| 2 | usagePage 65307, usage 145, reportId 1, protocolVersion 1.1.6 | `bundle.pretty.js:109184-109193` | [JS] |
| 3 | SDK é inicializado com `deviceFilters` de usagePage 65307 / usage 145 | `bundle.pretty.js:109099-109110` | [JS] |
| 4 | SDK é carregado por `import('./hid-manager.min-CQ5mLc9W.js')` — arquivo ausente | `bundle.pretty.js:109099` | [JS] |
| 5 | Requisições são `Uint8Array(63)` | `bundle.pretty.js:105940` | [JS] |
| 6 | Cabeçalho: comando `[0]`, sub `[1]`, página BE16 `[2..4]`, len `[4]`, dados `[5..]` | `bundle.pretty.js:105941-105959` | [JS] |
| 7 | Resposta ecoa comando/sub/página e traz len em `[4]` | `bundle.pretty.js:108940-108946` | [JS] |
| 8 | Sem checksum no caminho RLW | `bundle.pretty.js:105600-109300` (nenhuma ocorrência de soma) | [JS] |
| 9 | Checksums `255 - sum` existem, mas em outras pilhas | `bundle.pretty.js:70037, 70538, 73662` | [JS] |
| 10 | Report de 64 bytes com report ID | `bundle.pretty.js:109190` + `Uint8Array(63)` | [INFERIDO] |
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
| 46 | Troca de perfil só no SDK (`setProfileIndex`) | `bundle.pretty.js:105736` | [JS] |
| 47 | Keymap só no SDK (`getLayoutKey`, `setKey`) | `bundle.pretty.js:107450, 107802` | [JS] |
| 48 | Iluminação só no SDK (`getLighting`, `setLighting`) | `bundle.pretty.js:108227, 108236` | [JS] |
| 49 | Versão de firmware = `infos[5]` de `initData()` | `bundle.pretty.js:105825, 108887` | [JS] |
| 50 | Limites de macro: 10 slots, 20 ações | `bundle.pretty.js:104703-104712, 105885` | [JS] |
| 51 | Curso: 0,1–3,2 mm, default 1,6, escala 100 | `bundle.pretty.js:104762-104772` | [JS] |
| 52 | Eixos do HE60: 1 HM1, 2 HH1, 3 CY1, 5 TC1 | `bundle.pretty.js:104775-104793` | [JS] |
| 53 | Enum de report rate suportado: 3, 4, 5, 6 | `bundle.pretty.js:104800` | [JS] |
| 54 | Seletor `[5]` compartilha espaço entre modo de escrita e leitura | `bundle.pretty.js:106349, 106372, 106519` | [INFERIDO] |
| 55 | `0x23` usa `[3]` como linha porque `[2..4]` é a "página" | `bundle.pretty.js:106606` | [INFERIDO] |

Veredito: 28 comandos documentados com byte exato; o transporte HID em si
(checksum e tamanho real do report) continua [INFERIDO] porque mora no SDK que
não está nos artefatos locais.
