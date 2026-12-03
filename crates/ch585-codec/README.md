# ch585-codec

Codec do family **ROYUAN CH585 8 kHz** — os mouses EPOMAKER sem fio e o dongle
2.4G deles. A crate monta e interpreta os pacotes e não abre HID: quem fala com
o dispositivo implementa o trait `Transport` (dois métodos: `send` e `recv`).

Fonte de tudo aqui: o bundle do hub (`re/vendor/bundle.pretty.js`), que é onde a
camada `ch585-v2` de verdade existe. O app v4 (1681 chunks) não tem essa camada
— `protocolId` com `ch585` só aparece no bundle v5.

## Framing

| Fato | Valor | Evidência |
| --- | --- | --- |
| Tipo de relatório | feature report, nos dois sentidos | `bundle.pretty.js:3549`, `:3569` |
| Report ID | `0` | `reportId: 0` em cada modelo CH585 (`:76494`, `:76509`, `:76539`, `:76569`) |
| Tamanho | 64 bytes fixos, resto zerado | `buildPacket(e, t = 64)` (`:38531`) |
| Checksum | `frame[7] = 0xFF - (soma(frame[0..7]) & 0xFF)` | `:38522` (config), `:38528` (`~soma & 255`) |
| Cabeçalho | `[op, args…]` nos bytes 1..=6; byte 7 é o checksum | `:75940`, `:42199` |
| Corpo longo | 56 bytes a partir do byte 8 (bloco de DPI, página de macro) | `:75940`, `:42199` |
| Resposta | byte 0 = eco do opcode; payload a partir do byte 1 | `:75099`, `:75594` |
| Coleção USB | usage page `0xFFFF`, usage `2` | `:76495`, `:76510` |

### Direto (cabo) vs dongle (2.4G)

* **Cabo**: o frame de 64 bytes vai cru (`sendFeatureReport`/`receiveFeatureReport`).
* **Dongle**: o mesmo frame é embrulhado na máquina de estados do canal
  (`PS`, `:45089`): `[0xF6, 5]` trava o alvo (`:45408`), `[0xF7]` + leitura é o
  poll de status (`:45204`), o comando vai, `[0xF7]` espera `byte0 == 1 &&
  byte5 == 1` (`:45317`) e `[0xFC]` busca a resposta (`:45328`).

O frame de status tem `byte5` = envio concluído (`:45258`) e `byte4` = mouse
offline (`offlineByteIndex: 4`, `:72308`); o filtro de plausibilidade é o `OS`
(`:45078`). Na crate isso é o adaptador `Dongle<T>: Transport`, então
`Device::new(Dongle::new(t))` fala com o mouse atrás do receptor sem mudar nada
mais.

## Modelos com `protocolGen: ch585-v2`

| Modelo | VID:PID direto / receptor | Faixa de DPI | Polling |
| --- | --- | --- | --- |
| EPOMAKER Click | `0x3151:0x5043` / `0x3151:0x5045` | 50..12000 passo 50 (`:72869`) | 1k/500/250/125 (`:72853`) |
| EPOMAKER EM3 | `0x3151:0x5043` / `0x3151:0x5045` | 50..32000 (`:73388`) | 1k/500/250/125 (`:73371`) |
| EPOMAKER EM5 | `0x3151:0x5043` / `0x3151:0x5045` | 50..16000 (`:73646`) | 1k/500/250/125 (`:73629`) |
| EPOMAKER EM5 PRO | `0x3151:0x503A` / `0x3151:0x5040` | 50..40000 (`:73775`) | 8k/4k/2k/1k/500/250/125 (`:73739`) |

Registros em `:76487` (EM5 PRO cabo), `:76502` (EM5 PRO 2.4G), `:76532`
(Click), `:76562` (Click 2.4G), `:76607` (EM3), `:76622` (EM3 2.4G), `:76637`
(EM5), `:76652` (EM5 2.4G). `protocolGen` em `:72843` (Click), `:73362` (EM3),
`:73620` (EM5), herdado por `Wk` (EM5 PRO).

**Fora do family**: o Click Lite (PID `0x5032`/`0x5031`) é hardware CH585 mas o
registro aponta para a config `yk`, cujo `protocolGen` é `rongyuan-v1`
(`:72556`) — tabela de opcodes diferente, atendida pela crate `royuan-codec`.

## Comandos

Opcode, direção e evidência. `Gk` = enum `SET_*`, `Kk` = enum `GET_*`
(`bundle.pretty.js:73818` e `:73821`).

| Nome do vendor | Opcode | Direção | Evidência | Status |
| --- | --- | --- | --- | --- |
| `SET_BUTTON` | `0x00` | host→device | `:73819` | documentado, não implementado |
| `SET_PROFILE` | `0x02` | host→device | `:73819`, `:75002` | **implementado** |
| `SET_MACRO` | `0x03` | host→device | `:73819`, `:42198` | **implementado** |
| `SET_POLLING_RATE` | `0x08` | host→device | `:73819`, `:75625` | **implementado** |
| `RESET_MOUSE` | `0x0E` | host→device | `:73819`, `:75070` | **implementado** |
| `SET_SENSOR_DPI` | `0x10` | host→device | `:73819`, `:75940` | **implementado** |
| `SET_LED_PARAM` | `0x17` | host→device | `:73819` | documentado, payload desconhecido |
| `SET_RECEIVER_LED` | `0x19` | host→device | `:73819` = `FEA_CMD_SET_LEDPARAM` (`protocol-variants/data.rs:650`) | documentado, payload desconhecido |
| `RESET_RECEIVER_LED` | `0x1A` | host→device | `:73819` = `FEA_CMD_SET_RESERT` (`data.rs:653`) | documentado, payload desconhecido |
| `ENTER_BOOTLOADER` | `0x7F` | host→device | `:73820`, `:75241` | **implementado** (mágica `55 AA 55 AA`) |
| `GET_PROFILE` | `0x82` | device→host | `:73822`, `:75034` | **implementado** |
| `GET_MACRO` | `0x83` | device→host | `:73822`, `:42488` | **implementado** (monta; devolve `Report` cru) |
| `GET_POLLING_RATE` | `0x88` | device→host | `:73822`, `:75594` | **implementado** |
| `GET_BATTERY` | `0x8A` | device→host | `:73822`, `:75207` | **implementado** |
| `GET_VERSION_ID` | `0x8F` | device→host | `:73822`, `:75099` | **implementado** |
| `GET_SENSOR_DPI` | `0x90` | device→host | `:73822`, `:75910` | **implementado** |
| `GET_LED_PARAM` | `0x97` | device→host | `:73822` | documentado, payload desconhecido |
| `GET_RECEIVER_LED` | `0x99` | device→host | `:73822` = `FEA_CMD_GET_LEDPARAM` (`data.rs:645`) | documentado, payload desconhecido |
| `F6` trava alvo | `0xF6` | host→dongle | `:45408` | **implementado** |
| `F7` status | `0xF7` | host→dongle | `:45204` | **implementado** (encode + decode) |
| `FC` busca resposta | `0xFC` | host→dongle | `:45328` | **implementado** |

### Formas de pacote estabelecidas

```text
GET_BATTERY        [0x8A, 0, 0, 0, 0, 0, 0, 0x75]      resposta: b1 = %
GET_VERSION_ID     [0x8F, 0, …]                        resposta: id = b1..b4 LE,
                                                       mode = b5, type = b6, n = b7
GET_PROFILE        [0x82, 0, …]                        resposta: b1 = 0..7
SET_PROFILE        [0x02, perfil, 0, …]
GET_POLLING_RATE   [0x88, 0, …]                        resposta: b1 = código qk
SET_POLLING_RATE   [0x08, código, 0, …]                125→8, 250→4, 500→2, 1k→1,
                                                       2k→132, 4k→130, 8k→129
GET_SENSOR_DPI     [0x90, perfil, 0, …]
SET_SENSOR_DPI     [0x10, perfil, slot, qtde, 0,0,0,ck, 56 bytes]
                   X em 8+2i, Y em 24+2i, RGB em 40+3i (bA/xA: :74848/:74872)
SET_MACRO          [0x03, id, página, len, last, 0, 0, ck, …até 56 bytes]
GET_MACRO          [0x83, id, página, 0, 0, 0, 0, ck]
RESET_MOUSE        [0x0E, 0, …]
ENTER_BOOTLOADER   [0x7F, 0x55, 0xAA, 0x55, 0xAA, 0, 0, ck]
```

## O que está implementado

15 comandos com encoder tipado (`Device`): bateria, `GET_VERSION_ID`, perfil
(get/set), report rate (get/set), DPI (get/set), macro (página e blob de 256
bytes), reset, bootloader, e os três de transporte do dongle (`F6`/`F7`/`FC`),
mais o decodificador do frame de status. O caminho do dongle é um `Transport`
adaptador, então o mesmo código atende cabo e receptor.

Validações que o vendor **não** faz e a crate faz: DPI fora da faixa, DPI fora
do passo de 50, slot/contagem de DPI fora de 0..7 / 1..8, report rate fora da
política do modelo, perfil fora de 0..7, id/página de macro fora da faixa, eco
de opcode errado na resposta.

## Onda C — famílias sem hardware

Esta crate também hospeda os builders puros das famílias que o app v4 entrega
sem codec nosso. **Nenhum foi exercitado em placa**: o status de todos é
`IMPLEMENTADO NÃO TESTADO`; o golden prova o frame, não o efeito.

| família | opcodes | módulo | fixture |
| --- | --- | --- | --- |
| CH585 · mouse (magnético/háptico) | `0x40`–`0x48`, `0x6E`, `0xC0`–`0xC5`, `0xC8` | `src/magnetic.rs` | `82819faf.js` |
| CH585 · mouse (básicos) | `0x01`, `0x06/0x86`, `0x07/0x87`, `0x09/0x89`, `0x1F/0x9F` | `src/mouse_basic.rs` | `960b540a.js` |
| CH585 · receptor | `0xA5`, `0xA9`, `0x2F`, `0xF0`, `0xFB` | `src/receiver.rs` | `cfb90a2fd.js`, `80abe9f8.js` |
| Pan1080 | `0x04`, `0x05`, `0x09`, `0x16`, `0x50`, `0x53`, `0x54`, `0x60`, `0x80`, `0xD0`, `0xD3`, `0xD4`, `0xE0`, `0xF7` | `src/pan1080.rs` | `fde61d29.js` |
| 睿联威 RLW | `0x26` (dead band) | `src/rlw.rs` | `hid-manager.pretty.js` |
| transporte 24G | `0x77`, `0xFE` | `src/relay.rs` | `index.e985458e.js` |
| áudio A5 5A | `0xA5` header | `src/audio.rs` | `51139f2c.js` |

`tests/golden/onda_c.json` guarda **54** frames com o `arquivo:offset` de cada
um; `tests/golden.rs` reconstrói todos e compara byte a byte. O checksum
`Bit7` é recalculado na fixture porque o chunk só entrega o cabeçalho ao
`sendMsg`. RLW (63 B), poll BT (1 B) e aviso de tamanho (2 B) não têm checksum.

### Recusas (sem caminho de envio)

`src/refusals.rs` lista os 12 opcodes deliberadamente ausentes: Pan1080 `0x02`
(reset de MCU) e `0xD6` (reset de fábrica); receptor `0x30/0x31/0x32` e
`0xB0/0xB1/0xB2` (boot/flash da tela); transporte `0x7F`/`0xF8` (bootloader) e
`0xBA` (OTA); RLW `0x0B` (bootloader). Não existe função que produza esses
bytes — a lista é dado, para relatório e teste.

## Documentado mas não implementado

Nada aqui é silencioso: cada item abaixo está em `src/unsupported.rs` com a
prova em arquivo:linha e uma função que devolve `Error::Unsupported` em vez de
um frame inventado.

* **LED** (`SET_LED_PARAM` 0x17, `GET_LED_PARAM` 0x97, `SET_RECEIVER_LED` 0x19,
  `RESET_RECEIVER_LED` 0x1A, `GET_RECEIVER_LED` 0x99): só o número existe. O
  gerenciador `HA` devolve `null` em `getLEDProtocol()`
  (`bundle.pretty.js:76046-76048`), ou seja, a própria camada v2-real não
  implementa. `unsupported::led_param_frame()` e `receiver_led_frame()` recusam.
* **Pareamento**: a UI chama `mouseEnterPair`/`mouseGetPairState`
  (`:22398`, `:22404`, `:145372`), mapeados para `enterPair`/`getPairState`, que
  **nenhuma** classe de protocolo do CH585 implementa. Não há opcode.
  `unsupported::pairing_frame()` recusa.
* **Checksum no dongle**: o vendor calcula o das requisições e não confere o das
  respostas; `unsupported::dongle_validates_checksum()` devolve `None`. O
  contrato de leitura continua em [`Dongle`].
* **Botões** (`SET_BUTTON` 0x00, `GET_ALL_BUTTONS` 0x81): o leiaute de 4 bytes
  por tecla existe (`:75317`), mas a chave de 16 teclas e o campo de perfil
  ficam fora do escopo desta fase.
* **Long range / LED do dongle**: `getLongRangeMode`, `setDongleLEDMode` etc.
  estão no mapa de comandos (`:22410`) e também não têm implementação.
* **Read/erase de flash, tela do receptor** (`FEA_CMD_*` da tabela
  `dongle-ch585`, 12 nomes): é a tabela do dongle, não do mouse.

## Desconhecidos

1. Bytes 5 e 6 de `GET_VERSION_ID`: `getMouseInfo` chama de `mode`/`deviceType`
   (`:75099`), `getFirmwareVersion` chama de `minor`/`major` (`:75155`). Mesma
   resposta, duas leituras — a crate expõe as duas
   (`DeviceInfo::firmware_bcd()` e `DeviceInfo::mode`/`device_type`).
2. Se o dongle valida o checksum do comando que encaminha (ele repassa os 64
   bytes; o checksum só é montado no host) — `unsupported::dongle_validates_checksum()` devolve `None`.
3. Resposta dos `SET_*`: o vendor usa `waitForResponse: !1` e não lê nada.
4. `RESET_MOUSE`: a camada v2 antiga manda `[2]` (`:73903`), que colide com
   `SET_PROFILE`; a camada v2-real manda 14. A crate usa 14.
5. Faixa de DPI por *firmware*: o vendor só declara a faixa na config do modelo.

## Uso

```rust
use ch585_codec::{Device, Dongle, DpiBlock, DpiSlot, PollingRate, RatePolicy};

// transporte direto (cabo) ou atrás do dongle: só muda o adaptador
let mut mouse = Device::new(Dongle::new(meu_transporte))
    .with_rate_policy(RatePolicy::EightK);

mouse.set_polling_rate(PollingRate::Hz8000)?;

let mut bloco = DpiBlock::new();
bloco.count = 2;
bloco.slots[0] = DpiSlot::symmetric(800, [0xFF, 0, 0]);
bloco.slots[1] = DpiSlot::symmetric(1600, [0, 0xFF, 0]);
mouse.set_dpi(0, &bloco)?;   // 1601 aqui devolveria Error::DpiStep
```

## Testes

`cargo test -p ch585-codec` — 79 testes: 54 fixtures golden da Onda C (byte a
byte contra o chunk), 19 testes de contrato da Onda C (faixas, pisos de
leitura, recusas) e os anteriores — bateria, DPI get/set, macro, perfil,
reset, bootloader, `F6`/`F7`/`FC`, frame de status, limites e a sequência exata
do canal do dongle. Um teste cruza os opcodes de LED do receptor com a tabela
`dongle-ch585` de `protocol-variants`.
