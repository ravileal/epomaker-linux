# oemsdk-codec

Codec da família **OEM SDK** — os quatro mouses Nex/YXT do catálogo. Só monta e
interpreta bytes: nada aqui abre HID, nada aqui adivinha modelo.

## Veredito: os quatro registros não falam o mesmo protocolo

São **dois** protocolos, e só um deles é visível em JavaScript:

| registro | vid:pid | quem atende | código |
|---|---|---|---|
| `3554-F515-NexPro` | 13652:62741 | módulo nativo do app (frames de 16 bytes) | `bundle.pretty.js:79774` (`kM`) + `:76734` (`cj`) |
| `3554-F517-NexPro-2.4G` | 13652:62743 | o mesmo módulo, atrás do receptor | `bundle.pretty.js:80078` |
| `b6a4-4000-NexLite` | 46756:16384 | SDK do fornecedor em WebAssembly | `bundle.pretty.js:81999` registra `MM`, `:80108` carrega o chunk |
| `b6a4-4001-NexLite-24g` | 46756:16385 | o mesmo SDK, modo receptor | idem |

O **Nex Pro** é implementado nesta crate, e o **Nex LITE** também: todo acesso
passa por `this.sdk.<área>.<método>` (`this.sdk.adv.setDpiValue`,
`this.sdk.led.setLightMode`, `this.sdk.key.setKeyFunc`, …), ou seja, pelo chunk
`assets/yxt-mouse-sdk-Q4YuY2ji.js`, e o framing vive no WASM embutido nele
(`fixtures/yxt-mouse-sdk.wasm`, 140 474 bytes, com nomes de depuração). O
`src/nex_lite.rs` transcreve o framing, a DPI, a taxa, o LED, a suspensão, o
debounce, o liftoff, a cena, o acordar ao mover e o `getConnectInfo`, e a
normalização de LED que o WASM aplica antes de gravar (`bright` = `5 - bright`,
`speed` = `speed + 1`, `light_mode` escolhe o endereço `((modo + 1) & 0x3f) * 25`)
está provada contra o SDK em `fixtures/nex_lite_led_sweep.json`. O `sendRawData`
desse gerente continua devolvendo `rawCommandNotSupported` (`:81562`) — o SDK
não expõe bytes crus, só os métodos.

A superfície que o app USA no Nex LITE (nomes de método do SDK, nenhum byte
visível) é: `adv.get/setDpiValue`, `adv.get/setDpiColor`,
`adv.get/setPollingRate`, `adv.get/setDebounceTime`, `adv.get/setSleepTime`,
`adv.get/setMotionSync`, `adv.get/setRippleControl`,
`adv.get/setLineCorrection`, `adv.get/setMoveWakeUp`,
`led.get/setLedInfo`, `led.get/setLightMode`,
`led.get/setSmartPowerSaving`, `device.get/setDeviceProfile`,
`key.get/setKeyFunc`, `device.getDevices`, `device.connect`,
`device.deviceValid`, `device.onReport`/`offReport`. A UI do Nex LITE oferece
6 estágios de DPI (400..12 000, passo 100) e report rates em Hz cru
(125/250/500/1000) — ou seja, nem a codificação de DPI nem a de report rate é a
do Nex Pro.

## Framing do Nex Pro

* **Report ID 8** nos dois sentidos: `sendReport(8, new Uint8Array(e))`
  (`:76827`, `:76901`) e `if (e.reportId !== 8 …) return` (`:76928`). O ID vai
  fora dos 16 bytes.
* **Frame de 16 bytes** (`Nex frame must be 16 bytes, got …`, `:76697`).
* **Cabeçalho**: `[0] = cmd`, `[1] = status`, `[2..4] = addr` big-endian,
  `[4] = len`, `[5..5+len] = payload` (até 10 bytes), `[15] = checksum` —
  montador `nj` (`:76704`), leitor `rj` (`:76711`).
* **Checksum**: `(85 - soma(bytes 0..15) - 8) & 0xFF` (`tj`, `:76697`). Frame
  todo zero dá `0x4D`.
* **Checksum de estrutura** (slot de DPI, tecla, cor): `(85 - soma) & 0xFF`
  (`Mj.structCrc`, `:77727`). É o mesmo 85 sem o `-8`. Registro zero dá `0x55`.
* **Sem comando de configuração**: todo ajuste é leitura/escrita de flash por
  endereço (`ReadFlashData` / `WriteFlashData`), e escrita de 1 byte vai em par
  `[valor, 85 - valor]` (`writeByteMirrored`, `:77645`).
* **Resposta**: mesmo layout, com o byte 0 ecoando o comando (conferido em todo
  leitor — `:77618`). Do byte 1 só um valor é interpretado: `1` significa
  "sem suporte a isto" em `getCurrentProfile` (`:78596`) e `getLongRangeMode`
  (`:78774`), e no `GetDongleVersion` significa "dongle 1.0, sem bytes de
  versão" (`:79844`). Os demais valores estão em `UNKNOWNS`.

### Direto versus dongle

Não existe campo de alvo no frame. O mesmo frame de 16 bytes vai para o mouse no
cabo ou para o receptor 2.4G; quem escolhe é a **interface HID** que o chamador
abriu, fixada no registro do modelo:

* cabo: `usagePage: 65285` (0xFF05), `usage: 0` — `:80066`;
* receptor: `usagePage: 65282` (0xFF02), `usage: 2` — `:80081`;
* casamento por `model.usagePage === t && model.usage === n` — `:21525`.

Os comandos que só o receptor responde (`GetDongleVersion`, `SetDongleRGB`,
`GetDongleRGB`, `SetLongRange`, `GetLongRange`, `DongleEnterPair`,
`GetPairState`, `GetDongleRGBBar`, `SetDongleRGBBar`) usam o mesmo `sendCommand`.
O único comportamento especial do vendor é de política: com o receptor ativo e o
mouse dormindo, ele curto-circuita todo comando fora da lista branca `sj`
(`:76733`) e aborta os pendentes quando `DeviceOnLine` diz "dormindo" (`:76993`).
Esta crate não guarda estado: essa política é do chamador.

## Comandos

Os 22 nomes são a enumeração `XA` (`bundle.pretty.js:76682`), um a um.

| # | comando | status | evidência |
|---|---|---|---|
| 1 | `EncryptionData` | implementado | `:79819`, `cid/mid/type` nos bytes 9/10/11 |
| 2 | `PCDriverStatus` | implementado | `azaek/hrtz PROTOCOL.md:46`, cmd 2, len 1, `01`/`00` |
| 3 | `DeviceOnLine` | implementado | `:79883`, byte 5 = acordado, 6..8 = RF |
| 4 | `BatteryLevel` | implementado | `:78691`, byte 5 = %, 6 = carregando, 7..8 = tensão |
| 5 | `DongleEnterPair` | implementado | `:78712`, frame montado à mão (`len=2`, `cid` no byte 7) |
| 6 | `GetPairState` | implementado | `:78737`, byte 5 = 1/2/3, byte 6 = segundos |
| 7 | `WriteFlashData` | implementado | `:77633` |
| 8 | `ReadFlashData` | implementado | `:77602`, pedido carrega `len` zeros |
| 9 | `ClearSetting` | implementado | `:78615` (`resetMouse`) |
| 10 | `StatusChanged` | implementado (decodificador) | `:77009`, byte 5 = máscara |
| 14 | `GetCurrentConfig` | implementado | `:78596`, byte 5 = perfil |
| 15 | `SetCurrentConfig` | implementado | `:78541`, payload de 1 byte, 0..=3 |
| 18 | `ReadVersionID` | implementado | `:79832`, bytes 5 e 6 = major/minor |
| 20 | `SetDongleRGB` | implementado | `:78833`, 10 bytes: modo + 3 triplas |
| 21 | `GetDongleRGB` | implementado | `:78814`, byte 5 = modo |
| 22 | `SetLongRange` | implementado | `:78797`, 10 bytes, byte 0 |
| 23 | `GetLongRange` | implementado | `:78774`, byte 5 (status 1 = não suportado) |
| 24 | `SetDongleRGBBar` | só documentado | só na enumeração |
| 25 | `GetDongleRGBBar` | só documentado | só na enumeração |
| 29 | `GetDongleVersion` | implementado | `:79844`, status 1 = "v1.0" |
| 44 | `SetDongle3RGB` | só documentado | só na enumeração |
| 45 | `GetDongle3RGB` | só documentado | só na enumeração |

**17 comandos implementados, 5 somente documentados.** `Cmd::IMPLEMENTED` e
`Cmd::DOCUMENTED_ONLY` são as listas que os testes conferem.

### Ajustes (registradores, via `ReadFlashData` / `WriteFlashData`)

Mapa `QA` (`:76688`). Cada linha é um método tipado em `Device`.

| ajuste | offset | conversão | evidência |
|---|---|---|---|
| report rate | 0 | código de `Lj` (8→125 Hz, 4→250, 2→500, 1→1000, 16→2000, 32→4000, 64→8000) | `:77965`, `:78231` |
| `dpiMax` | 2 | índice 1..=8 | `:78128` |
| `currentDpi` | 4 | índice 0..=7 | `:78116` |
| LOD | 10 | 1/2/3 (0,7 / 1 / 2 mm) | `:77489`, `:78403` |
| slots de DPI | 12 + i·4 | `[xLo, yLo, ex, crc]` | `:77864`, `:78214` |
| cores dos slots | 44 + i·4 | `[r, g, b, crc]` | `:78227` |
| LED de DPI | 76/78/80/82 | modo 0..=2, brilho nível·25, velocidade 1..=5, chave | `:78149`, `:78168` |
| teclas | 96 + i·4 | `[tipo, alto, baixo, crc]`, 12 teclas | `:79168`, `:79183` |
| debounce | 169 | ms 0..=255 (UI 0..=15) | `:78252`, `:77463` |
| motion sync | 171 | 0/1 | `:78422` |
| sleep | 173 | segundos / 10, máx. 2550 s | `:78235`, `:78344` |
| correção de ângulo | 175 | 0/1 | `:78382` |
| ripple | 177 | 0/1 | `:78391` |
| always-fire | 181/183 | 0/1 e segundos / 10 | `:78299`, `:78333` |
| modo do sensor | 185 | 0 = LP, 1 = HP | `:78486` |
| angle tune | 189/191 | byte com sinal + chave | `:78456`, `:78530` |
| 20 kfps | 225 | 0/1 | `:78437` |

## Fixtures byte a byte

Todos derivados da fórmula do vendor (não são exemplos inventados); o único
literal citado do código é a tecla desligada `[0, 0, 0, 85]` (`:79781`, `:79214`).

```
DeviceOnLine     03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 4A
BatteryLevel     04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 49
ReadFlashData 0 len=10
                 08 00 00 00 0A 00 00 00 00 00 00 00 00 00 00 3B
WriteFlash rate=1000Hz (addr 0, par 1 | 84)
                 07 00 00 00 02 01 54 00 00 00 00 00 00 00 00 EF
DongleEnterPair cid=0x21
                 05 00 00 00 02 00 00 21 00 00 00 00 00 00 00 25
SetCurrentConfig profile=2
                 0F 00 00 00 01 02 00 00 00 00 00 00 00 00 00 3B
slot DPI 800/800    0F 0F 00 37
slot DPI 26100      04 04 55 F8
slot DPI 52000      07 07 99 AE
cor 255,0,0         FF 00 00 56
tecla desligada     00 00 00 55
```

## Recusas de fronteira

Nada é saturado em silêncio:

* payload acima de 10 bytes → `PayloadTooLong`;
* `addr + len` acima de 256 em `read_page`/`write_page` → `AddrOutOfRange`;
* perfil acima de 3 → `ProfileOutOfRange`;
* DPI fora da faixa do sensor (49 ou 52 001 no PAW3395) → `DpiOutOfRange`;
* eixos em classes de escala diferentes → `DpiAxesDiffer`;
* report rate inexistente (3000 Hz, 750 Hz) → `UnsupportedRate`; código
  desconhecido → `UnknownRateCode`;
* slot de DPI acima de 7, `dpiMax` fora de 1..=8 → `SlotOutOfRange` /
  `SlotIndex`;
* modo de LED acima de 2 → `LightMode`; brilho fora de 1..=10 e velocidade fora
  de 1..=5 → `Level`;
* modo de sensor diferente de 0/1 → `SensorMode`;
* tecla acima de 11 → `ButtonOutOfRange`;
* resposta com checksum errado, eco de outro comando ou `addr` de outro pedido
  → `Checksum` / `UnexpectedCmd` / `AddrMismatch`.

DPI fora da grade **não** é recusado: o vendor arredonda (`Math.round` em
`:77949`), e 26 005 vira 26 000, com teste fixando essa paridade.

## O que não está estabelecido

Lista viva em `UNKNOWNS` (`src/lib.rs`):

1. **Nex LITE**: framing e normalização de LED recuperados do WASM
   `assets/yxt-mouse-sdk-Q4YuY2ji.js` (carregado em `:80108`) e provados contra
   o SDK em `fixtures/nex_lite_led_sweep.json`; em aberto só se o firmware honra
   as tabelas de `light_mode` > 0 (o SDK só escreve na de endereço 25) e como
   desligar a luz — o vendor nunca grava um byte de desligada.
2. Byte 1 da resposta: só o valor 1 é interpretado ("não suportado").
3. Payload de `SetDongleRGBBar` (24), `GetDongleRGBBar` (25), `SetDongle3RGB`
   (44) e `GetDongle3RGB` (45).
4. Registradores declarados e nunca usados: `DecorLightBase` (160),
   `DecorLightSwitch` (167), `MovingOff` (179), `WheelDebounceTime` (227),
   `DebounceReleaseTime` (229).
5. Layout interno dos blocos de atalho (256 + tecla·32, 32 bytes).
6. Se o dongle valida o checksum dos frames que encaminha.
7. Por que a UI oferece 6 estágios de DPI (`dpiConfig.maxStages`, `:77482`) e o
   protocolo tem 8 slots (`Rj = 8`, `:77987`).
8. Sensores com tabela `values` (3311 e 3335) não são lineares e não foram
   transcritos; usá-los devolve `NotSupported`/`DpiOutOfRange`.

Fechados por documento: `PCDriverStatus` (`status::encode_driver_status`, cmd 2,
len 1, `01`/`00` — `azaek/hrtz docs/PROTOCOL.md:46`), o estágio de 6 bytes do
PAW3955 (`dpi::encode_paw3955_stage`, `[x_lo, x_hi, y_lo, y_hi, flags, crc]` em
`0x1B00 + 6i` — `compx-tray docs/protocol.md:55,72-75`) e a unidade da tensão
(`Battery::voltage_millivolts`, mV em `payload[2..3]` big-endian —
`compx-tray docs/protocol.md:28`). O pareamento ganhou o frame literal do vendor
(`pairing::enter_pair`: `len = 2` declarado, CID no byte 7 fora do comprimento —
`re/vendor/bundle.pretty.js:78712-78747`).

O bloco de macro **saiu** desta lista: o leiaute está em `nex_lite::{Macro,
MacroEvent, MacroBinding}` (cabeçalho `rptTimes` + comprimento, eventos
variáveis, páginas de 32 bytes, código de ação por tabela capturada em
`fixtures/nex_lite_macro_codes.json`).

## Testes

```
cargo test -p oemsdk-codec
```

28 testes de módulo — 21 do codec e 7 que comparam com a varredura do SDK
(`fixtures/nex_lite_led_sweep.json`: 924 frames de `led_info`, 1024 do byte de
luz, 10 de economia de energia) —, 17 de fixture de frame e 45 sobre um
`Transport` de mentira que confere byte a byte o que saiu e o que foi
decodificado.
