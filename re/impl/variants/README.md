# Variantes de protocolo do EPOMAKER Driver v4 — resolvedor de colisões

**Veredito:** o build v4 carrega **13 módulos com tabela de opcodes `FEA_CMD_*`**, que
correspondem a **11 mapas numéricos distintos** (dois pares são idênticos), **117 nomes de
comando** e **220 declarações** espalhadas pelos chunks. Desses nomes, **20 têm mais de um
número** conforme a variante. A crate `protocol-variants` expõe as 13 tabelas e **recusa
responder** quando o nome é ambíguo no escopo pedido, em vez de escolher um número.

Nada aqui abre HID: é leitura estática dos 1681 chunks + uma tabela embutida.

---

## 1. O que é uma "variante" neste build

Cada chunk `dist/js/<hash>.js` que declara constantes `FEA_CMD_*` é uma classe de protocolo.
Ele exporta um nome (`C`, `CommonKbYc500`, `CommonMsPan1080`, ...) e as classes de modelo
fazem `class X extends <esse export>`. A tabela **efetiva** de um modelo é a união da
cadeia de herança — por isso `64cb1bcf.js` declara só 4 constantes mas herda 47 de
`1ce4de03.js` e chega a 51 comandos.

| variante (`id`) | chunk | export/classe | comandos efetivos | declarados no chunk | dialeto | chunks que importam |
|---|---|---|---|---|---|---|
| `rongyuan-v1` | `1ce4de03.js` | `C` / `ct` | 47 | 47 | rongyuan | 886 |
| `rongyuan-v1-nordic` | `576b698c.js` | `C` / `C` | 51 | 5 | rongyuan | 53 |
| `rongyuan-v1-led` | `9fc7ce46.js` | `C` / `c` | 48 | 2 | rongyuan | 54 |
| `ms-pan1080` | `fde61d29.js` | `CommonMsPan1080` / `m` | 85 | 85 | pan1080 | 66 |
| `pan1080-g62-3395` | `210f50c8.js` | `Mouse_pan1080_g62_3395_1k_8k` / `i` | 86 | 1 | pan1080 | 1 |
| `kb-yc-base` | `f756a515.js` | `C` / `F` | 17 | 17 | pan1080 | 122 |
| `yc500` | `a44a7b2b.js` | `CommonKbYc500` / `W` | 48 | 36 | pan1080 | 118 |
| `yc3121-mk908b` | `ae1e47c4.js` | `Yc3121_mk908b_soc` / `y` | 48 | 2 | pan1080 | 1 |
| `yzw-hf68` | `9444a0a4.js` | `Yzw_hf68_lunaswift68_soc` / `m` | 17 | 2 | pan1080 | 1 |
| `yc3121-mk825` | `64cb1bcf.js` | `Yc3121_mk825_dm_hall_8k` / `f` | 51 | 4 | pan1080 | 1 |
| `dongle-common` | `fb90a2fd.js` | `CommonDongle` / `w` | 9 | 9 | dongle | 5 |
| `dongle-ch585` | `80abe9f8.js` | `CommonDgCh585` / `T` | 12 | 4 | dongle | 3 |
| `oled-boot` | `020f657e.js` | `B` / `l` | 6 | 6 | boot | 1002 |

Os nomes de export se repetem (`C` aparece em três chunks), então o identificador estável é
o `id` da tabela acima — nunca o nome do export.

### Como saber qual é a placa

- `1ce4de03.js` é a base de 886 chunks de modelo (`Ry5088_*`, `Ry1086_*`, `Ry6609_*`,
  `Pan1086_*`) e de 901 entradas do registro `e6faa065.js` — é a família **RongYuan
  (容园 v1)**. O bundle do hub repete exatamente os mesmos 7 pares numéricos no enum `vx`
  (`bundle.pretty.js:43768`) e registra esse ramo como "容园 v1 协议"
  (`bundle.pretty.js:76011`). É a única família com nome de protocolo confirmado pelo vendor.
- `a44a7b2b.js` (`CommonKbYc500`) é a base de 118 chunks `Yc3121_*` (registro
  `0c43ecae.js`), com `f756a515.js` como classe-pai.
- `fde61d29.js` (`CommonMsPan1080`) é base de 66 modelos `Mouse_pan10*`.
- `fb90a2fd.js`/`80abe9f8.js` são dongles (OLED/TFT/menu, sem keymap).
- `020f657e.js` é o canal de boot OLED/TFT importado por 1002 chunks — usado só durante
  atualização de firmware, não é uma variante de teclado.

---

## 2. Dois dialetos, não treze

As 13 tabelas se reduzem a **dois esquemas de numeração** (mais dongle e boot):

- **RongYuan**: `SET_RESERT=1`, `SET_REPORT=3`, `SET_PROFILE=4`, `SET_DEBOUNCE=6`,
  `SET_KBOPTION=9`, `SET_KEYMATRIX=10`, `SET_SLEEPTIME=17`, `SET_USERGIF=18`;
  `GET_REPORT=131`, `GET_PROFILE=132`, `GET_DEBOUNCE=134`, `GET_KBOPTION=137`,
  `GET_KEYMATRIX=138`, `GET_SLEEPTIME=145`.
- **PAN1080/YC**: `SET_RESERT=2`, `SET_REPORT=4`, `SET_PROFILE=5`, `SET_DEBOUNCE=17`,
  `SET_KBOPTION=6`, `SET_KEYMATRIX=9`, `SET_SLEEPTIME=18`, `SET_USERGIF=25`;
  `GET_REPORT=132`, `GET_PROFILE=133`, `GET_DEBOUNCE=145`, `GET_KBOPTION=134`,
  `GET_KEYMATRIX=137`, `GET_SLEEPTIME=146`.

Não é um deslocamento uniforme: no bloco `SET` os comandos de teclado foram atribuídos em
ordens diferentes nas duas famílias; no bloco `GET` a faixa andou −1 num dialeto e +11 no
outro. Qualquer regra do tipo "soma 1" erra em algum par — daí a tabela explícita.

`FEA_CMD_SET_MACRO` é 11 nos dois primeiros dialetos e 22 no `yc500` — ou seja, a mesma
família de teclado tem **três** respostas possíveis para macro.

---

## 3. As 20 colisões de nome

Formato: nome — número por variante — o que um chute errado atinge.

| # | comando | números (variantes) | erro concreto |
|---|---|---|---|
| 1 | `FEA_CMD_SET_RESERT` | **1** (rongyuan) · **2** (pan1080/YC) · **26** (dongle-ch585) | `1` num teclado PAN1080 é `SET_WIRELESS_SYNC` (sincroniza link 2.4G); `2` num RongYuan não existe; `26` não existe em nenhuma tabela de teclado. Reset não acontece e o rádio pode entrar em modo de pareamento. |
| 2 | `FEA_CMD_SET_REPORT` | **3** (rongyuan) · **4** (ms-pan1080, g62, mk825) | `4` num RongYuan é `SET_PROFILE`: em vez de mudar a taxa de polling, troca o perfil ativo. `3` num PAN1080 não existe. |
| 3 | `FEA_CMD_SET_PROFILE` | **4** (rongyuan) · **5** (pan1080/YC) | `5` num RongYuan é `SET_LEDONOFF` (só na variante LED): apaga/acende a luz em vez de trocar perfil. |
| 4 | `FEA_CMD_SET_DEBOUNCE` | **6** (rongyuan) · **17** (pan1080/YC) | `6` num PAN1080 é `SET_KBOPTION`: grava o valor de debounce como flags de SO/FN/anti-mistouch/WASD-swap. `17` num RongYuan é `SET_SLEEPTIME`: o debounce vira tempo de sono. |
| 5 | `FEA_CMD_SET_LEDPARAM` | **7** (teclados) · **25** (dongle-ch585) | `25` num teclado é `SET_USERGIF`: manda um frame de parâmetro de LED para o buffer de GIF. `7` num dongle não existe. |
| 6 | `FEA_CMD_SET_KBOPTION` | **9** (rongyuan) · **6** (pan1080/YC) | **O pior par.** `9` num PAN1080 é `SET_KEYMATRIX`: os 6 bytes de opção (SO, FN, anti-mistouch, RTS, WASD) são gravados como página de keymap — corrompe o layout até reescrever a matriz. `6` num RongYuan é `SET_DEBOUNCE`. |
| 7 | `FEA_CMD_SET_KEYMATRIX` | **10** (rongyuan) · **9** (pan1080/YC) | `10` no `ms-pan1080`/`g62` é `SET_KEYENABLE`: em vez de escrever a matriz, habilita/desabilita teclas (no YC500 o byte 10 não existe). `9` num RongYuan é `SET_KBOPTION`. |
| 8 | `FEA_CMD_SET_MACRO` | **11** (rongyuan, ms-pan1080, g62, hf68) · **22** (yc500, mk825, mk908b) | `11` num YC500 não existe (lá o macro é 22 e o macro simples é 21); `22` num RongYuan é `SET_MACRO_SIMPLE` (formato antigo), então o blob novo é lido no formato simples. |
| 9 | `FEA_CMD_SET_SLEEPTIME` | **17** (rongyuan) · **18** (pan1080/YC) | `17` num PAN1080 é `SET_DEBOUNCE`: o tempo de sono (segundos/minutos) cai no registrador de debounce — teclas ficam lentas ou mortas. `18` num RongYuan é `SET_USERGIF`. |
| 10 | `FEA_CMD_SET_USERGIF` | **18** (rongyuan) · **25** (pan1080/YC) | `18` num PAN1080 é `SET_SLEEPTIME`: cada frame do GIF reescreve o timer de sono. `25` num RongYuan não existe; num dongle CH585 é `SET_LEDPARAM`. |
| 11 | `FEA_CMD_SET_FLASHCHIPERASSE` | **44** (ms-pan1080, g62) · **172** (demais) | `172` num PAN1080 é `GET_FLASHCHIPERASSE` (leitura): o erase não acontece. `44` não existe no RongYuan nem nos dongles. |
| 12 | `FEA_CMD_GET_RF_VERSION` | **128** (rongyuan, mk825) · **197** (rongyuan-nordic) | `128` no nórdico não está na tabela (o RF virou 197), então a leitura não retorna nada e o parser usa lixo/timeout; `197` nos demais não existe. |
| 13 | `FEA_CMD_GET_REPORT` | **131** (rongyuan) · **132** (ms-pan1080, g62, mk825) | `131` num PAN1080 não existe; `132` num RongYuan é `GET_PROFILE`: a taxa de polling é lida do registrador de perfil. |
| 14 | `FEA_CMD_GET_PROFILE` | **132** (rongyuan) · **133** (pan1080/YC) | `133` num RongYuan é `GET_LEDONOFF` (variante LED): o parser lê estado de LED como índice de perfil. `132` num PAN1080 é `GET_REPORT`. |
| 15 | `FEA_CMD_GET_DEBOUNCE` | **134** (rongyuan) · **145** (pan1080/YC) | `134` num PAN1080 é `GET_KBOPTION`: os bytes de opção viram "debounce". `145` num RongYuan é `GET_SLEEPTIME`. |
| 16 | `FEA_CMD_GET_LEDPARAM` | **135** (teclados) · **153** (dongle-ch585) | `153` num teclado não existe; `135` num dongle não existe. Leitura falha silenciosamente. |
| 17 | `FEA_CMD_GET_KBOPTION` | **137** (rongyuan) · **134** (pan1080/YC) | `137` num PAN1080 é `GET_KEYMATRIX`: o parser trata uma página de 64 bytes de matriz como flags de opção. `134` num RongYuan é `GET_DEBOUNCE`. |
| 18 | `FEA_CMD_GET_KEYMATRIX` | **138** (rongyuan) · **137** (pan1080/YC) | `138` num PAN1080 é `GET_KEYENABLE`: recebe bitmap de teclas habilitadas e grava como keymap. `137` num RongYuan é `GET_KBOPTION`. |
| 19 | `FEA_CMD_GET_SLEEPTIME` | **145** (rongyuan) · **146** (pan1080/YC) | `145` num PAN1080 é `GET_DEBOUNCE`: o tempo de sono lido é o debounce. `146` num RongYuan não existe. |
| 20 | `FEA_CMD_GET_REV` | **128** (pan1080/YC, hf68) · **240** (só mk825) | `128` no MK825 é `GET_RF_VERSION` (ou reservado): a revisão de firmware lida é a versão de RF. `240` em qualquer outro teclado não existe. |

As 20 batem exatamente com `sameNameDifferentNumber` de `re/analysis/js/opcodes.json`
(conferência independente, ver `evidence.md`).

---

## 4. O perigo que a lista de nomes não mostra: mesmo byte, nomes diferentes

Agrupar por **nome** esconde o caso mais destrutivo: o **mesmo número** significa coisas
diferentes. `variants.json` traz 28 valores assim (27 entre famílias distintas). Os que
importam:

| byte | significado A | significado B |
|---|---|---|
| 6 | `SET_DEBOUNCE` (RongYuan) | `SET_KBOPTION` (PAN1080/YC) |
| 9 | `SET_KBOPTION` (RongYuan) | `SET_KEYMATRIX` (PAN1080/YC) |
| 10 | `SET_KEYMATRIX` (RongYuan) | `SET_KEYENABLE` (ms-pan1080) |
| 17 | `SET_SLEEPTIME` (RongYuan) | `SET_DEBOUNCE` (PAN1080/YC) |
| 18 | `SET_USERGIF` (RongYuan) | `SET_SLEEPTIME` (PAN1080/YC) |
| 25 | `SET_USERGIF` (PAN1080/YC) | `SET_LEDPARAM` (dongle-ch585) |
| 80 | `SET_SKU` (RongYuan) | `MOUSE_SET_KEYMATRIX` (ms-pan1080) |
| 128 | `GET_RF_VERSION` (RongYuan) | `GET_REV` (PAN1080/YC) |
| 132 | `GET_PROFILE` (RongYuan) | `GET_REPORT` (PAN1080/YC) |
| 134 | `GET_DEBOUNCE` (RongYuan) | `GET_KBOPTION` (PAN1080/YC) |
| 137 | `GET_KBOPTION` (RongYuan) | `GET_KEYMATRIX` (PAN1080/YC) |
| 145 | `GET_SLEEPTIME` (RongYuan) | `GET_DEBOUNCE` (PAN1080/YC) |
| 172 | `SET_FLASHCHIPERASSE` (RongYuan) | `GET_FLASHCHIPERASSE` (ms-pan1080) |

Ou seja: mesmo que o chamador "acerte o nome", se ele pegou o número na tabela errada o
frame é aceito e executa **outra** operação. `9` e `6` são os casos de corrupção de
keymap/opções; `172` é o caso de "erase que virou leitura".

---

## 5. Duas tabelas duplicadas (13 módulos, 11 mapas)

- `kb-yc-base` (`f756a515.js`) e `yzw-hf68` (`9444a0a4.js`): 17 comandos, números idênticos.
  O chunk do HF68 só reescreve `SET_RESERT=2`, que já era 2.
- `yc500` (`a44a7b2b.js`) e `yc3121-mk908b` (`ae1e47c4.js`): 48 comandos idênticos; o MK908B
  redefine `SET_SLEDPARAM=8`, valor que a base já tinha.

São variantes de **comportamento** (métodos sobrescritos, layouts default), não de
numeração. A crate as mantém separadas porque o `id` é o que o chamador usa para escolher a
classe, mas `opcode()` devolve o mesmo número nas duas.

---

## 6. A crate `protocol-variants`

Standalone (`std` + `serde`), fora do workspace da raiz, sem dependência de HID.

```rust
use protocol_variants::{opcode, resolve, variants, variants_for_command, collisions};

opcode("rongyuan-v1", "FEA_CMD_SET_RESERT");      // Some(1)
opcode("ms-pan1080",  "FEA_CMD_SET_RESERT");      // Some(2)
opcode("ms-pan1080",  "FEA_CMD_SET_KBOPTION");    // Some(6)
opcode("ms-pan1080",  "FEA_CMD_NAO_EXISTE");      // None — não cai para outra variante

variants_for_command("FEA_CMD_SET_RESERT").len(); // 8 variantes definem o nome
collisions().len();                               // 20

resolve("ms-pan1080", "FEA_CMD_SET_DEBOUNCE");    // Ok(17), confirmed_by = 1
resolve("rongyuan-v1", "FEA_CMD_SET_RESERT");     // Ok(1), confirmed_by = 3 (família concorda)
resolve("rongyuan-v1", "FEA_CMD_GET_RF_VERSION"); // Err(Ambiguous: 128 vs 197)
resolve("placa-x", "FEA_CMD_SET_RESERT");         // Err(UnknownProtocol)
```

Regra de `resolve(protocol_id, name)`:

1. o escopo é o conjunto de variantes cujo `id` **ou** `protocol_id` casa com o argumento;
2. se nenhuma casar → `UnknownProtocol`;
3. se o nome não existir em nenhuma do escopo → `UnknownCommand`;
4. se os membros do escopo discordarem do número → `Ambiguous` com todos os candidatos;
5. só devolve `Ok` quando há um único número no escopo (mesmo que várias variantes
   concordem — nesse caso `confirmed_by > 1`).

Assim `resolve("rongyuan-v1", ...)` funciona para o que a família toda concorda e **para**
no `GET_RF_VERSION`, que é justamente onde a variante nórdica muda o byte. Para garantir
certeza total, passe o `id` da variante (`"rongyuan-v1-nordic"`), que é sempre inequívoco.

`Variant` também expõe `declaration(name)` → `"1ce4de03.js::ct"`, o chunk e a classe onde o
número foi lido (inclusive quando veio por herança).

---

## 7. Limitações e o que não deu para ler

1. **Não existe `protocolId` no build v4.** `grep -rl protocolId` nos 1681 chunks retorna
   vazio; o renderer só tem nomes de classe e exports. Os `protocol_id` de
   `variants.json` são identificadores **nossos**, derivados do módulo/família, e estão
   marcados como tal em `identifiers.protocol_id`. As strings reais do vendor existem só no
   bundle do hub (v5), são de camada de capacidade (keymapping, macro, OLED, mouse pointer…)
   e estão listadas em `hub_protocol_ids` — nenhuma delas mapeia 1:1 para uma placa.
2. **Só a família RongYuan tem nome de protocolo comprovado.** O enum `vx` do hub
   (`bundle.pretty.js:43768`) repete 7/7 os números de `1ce4de03.js`, e o log do hub chama
   esse ramo de "容园 v1 协议" (`:76011`). Para as demais famílias o nome é descritivo
   (`pan1080`, `yc500`, `dongle`), tirado de exports e do registro de modelos, não de uma
   string do vendor.
3. **Chunks são minificados em uma linha.** Todo `line` em `variants.json` é 1; o localizador
   real é `byte_offset` (== `column`), acompanhado do `snippet` exato. Para 6 chunks existem
   cópias beautified em `re/analysis/js/c*.js` com linhas reais — `evidence.md` dá a linha
   beautified de cada tabela.
4. **A varredura cobre constantes nomeadas, não números inline.** Há 25 sítios de opcode
   inline (`new Uint8Array([...])`) e opcodes de notificação/dongle que não têm nome; eles
   não entram nas tabelas. Se um modelo usar um número inline que conflite com um nome, isso
   não aparece aqui.
5. **`ms-pan1080` tem dois nomes no mesmo byte**: `SET_DOWNCOUNT` e `GET_DOWNCOUNT` valem 85
   na mesma tabela (`fde61d29.js`). É ambíguo até dentro da variante; a crate devolve 85 para
   os dois nomes e não tenta desambiguar — o chamador precisa saber o contexto.
6. **Tabela "parcialmente ilegível":** não há caso de número truncado, mas a semântica de
   alguns comandos é inferida do sitio de uso (`SET_REPORT` = taxa de polling, confirmado
   pelo `switch` 1000/500/250/125 Hz em `1ce4de03.js`; `SET_KBOPTION` = SO/FN/anti-mistouch/
   RTS/WASD, confirmado pelo payload de `setKBOption`). Os nomes são os do vendor; a
   descrição do efeito é inferida.
7. **Não há mapeamento modelo→variante pronto.** O vínculo é por `vid/pid` em tabelas de
   modelo; `models.json` dá a contagem de modelos por chunk (ex.: 901 para `rongyuan-v1`,
   118 para `yc500`), mas a escolha em runtime depende do descritor HID do dispositivo.

---

## 8. Reproduzir

```bash
cd re/impl/variants
python3 tools/scan_tables.py      # varre os 1681 chunks -> _scan.json
python3 tools/gen_artifacts.py    # -> variants.json, models.json, src/data.rs
python3 tools/verify_evidence.py  # confere os 525 snippets byte a byte contra os chunks
cd protocol-variants && cargo test --offline
```

Os dois scripts são somente leitura em `re/vendor/`. `src/data.rs` é gerado; não editar à mão.
