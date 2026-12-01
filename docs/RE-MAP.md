# EPOMAKER — mapa de engenharia reversa

Documento vivo. Cada afirmação abaixo tem lastro em artefato baixado ou em medição
de hardware; o que é inferência está marcado como tal.

## 1. Superfície do fornecedor (o que existe para reverter)

| Superfície | O que é | Tamanho medido | Papel |
|---|---|---|---|
| `hub.epomaker.com` | configurador web, WebHID, bundle Vite/rolldown | `index-*.js` 3.144.444 B + 4 chunks | catálogo atual de modelos |
| `EPOMAKER_v4_setup_3.2.31_WIN` | app Electron (NSIS → `app-32.7z` → `resources/app`) | zip 103 MiB; app desempacotado 128 MiB; 1681 chunks JS = 58 MiB | implementação completa do protocolo |
| `iot_manager/*_rs.exe` | daemons de HID que o Electron chama | 2,98 MB e 7,36 MB | camada de transporte nativa |
| blog `software` / `firmware` / `via-json` | instaladores por modelo + JSONs QMK | — | cauda longa de modelos antigos |

O Windows v4 **não** usa asar: `resources/app/dist/js/*.js` fica legível, e o
`iot_manager` expõe um serviço gRPC consumido pela UI (`@protobuf-ts/grpcweb-transport`
está nas dependências). Ou seja: a arquitetura do fornecedor já é
`UI (JS) ↔ gRPC ↔ daemon HID` — o daemon é o alvo natural de reimplementação em Rust
para Linux, e a UI pode ser reaproveitada.

## 2. Catálogo extraído do hub

`re/tools/parse_registry.py` extrai os registros embutidos no bundle. Resultado real:

- **59 registros** de dispositivo no inventário embutido hoje — o número que o
  binário conta e que a régua imprime (`tools/ruler.py`, cabeçalho). Uma extração
  anterior contava 71; o inventário foi regerado desde então, e o valor válido é o
  que está em `crates/epomaker-registry/data/inventory.json`.
- Cada registro traz `vendorId`, `productId`, `usagePage`, `usage`, `reportId`,
  `name`, `description` (em chinês, nomeia o OEM) e um `configClass` **distinto por modelo**.
- Classificação por família, contada pelo próprio binário (`epomaker families`, 6 famílias):
  `RoyuanYc500 20 · RoyuanGen2 12 · QmkVia 10 · RoyuanCh585 9 · OemSdk 4 · Ruilianwei 4`.

**Limite conhecido:** os registros com descrição genérica ("Vendor A 专业键盘设备")
só revelam a família pela leitura do `configClass` correspondente no bundle; hoje
nenhum registro fica `Unknown` (§5.4), mas o catálogo é dado do bundle e muda com ele.

## 3. Transporte (verificado em hardware)

Medido no dongle 2.4 GHz `3151:5038` desta máquina:

- A coleção de configuração é a **interface 2**, usage page `0xFFFF`, usage `2`,
  feature report de **64 bytes**, report ID **0**. Confirmado em duas trilhas
  independentes: o descritor HID em `/sys/class/hidraw/hidraw8/device/report_descriptor`
  e o `epomaker scan`, que resolve as 7 interfaces do dongle e só marca `ffff/02` como coleção de config.
- `epomaker status 3151 5038` devolve `00 5c 00 01 01 01 01 00 00`: bateria 92%,
  receptor aceita comando, alvo = teclado.
- **GET responde ecoando o opcode; resposta de receptor NÃO ecoa.** Custou uma
  correção no transporte: checar eco em opcode de receptor dá falso negativo.
- Checksum `0xFF - (sum & 0xFF)`: byte 7 para comandos de app, byte 8 para
  `SET_LEDPARAM`/`SET_SLEDPARAM`.
- Fluxo de relay do receptor: `F7` até `[5]==1` → `F6` com `[10]` (teclado) →
  pacote do teclado → `F7` até `[0]==1` → `FC` → GET pega a resposta.
- **Estado atual:** o relay não entrega resposta porque nenhum teclado está linkado
  nesse receptor; a identificação (`0x8F`) depende de plugar a placa.
- **No gen2 com fio** (HE65 V2) o transporte é o mesmo feature report de 64 bytes,
  mas o frame muda: leitura `8a <perfil> ff <página> <son> 00 00 <ck>`, escrita
  `0a <perfil> <slot> 00 00 01 00 <ck>` — ver §5.7 e §5.8.

## 4. Famílias de protocolo a cobrir

| Família | Onde aparece | Evidência | Estado |
|---|---|---|---|
| ROYUAN yc500 ("容园 v1") | 10 modelos do hub + ~1150 placas no driver legado | protocolo documentado e verificado em hardware (`dniminenn/sharkfin`, `docs/PROTOCOL.md`) | reutilizável |
| ROYUAN gen2 | 12 modelos do hub (Phantom, Breeze, Cybrix) | mesmo doc, com **opcodes que colidem** com yc500 | reutilizável, com trava por família |
| ROYUAN CH585 8K | 7 modelos (mouses Click/EM3/EM5) | descrição do fornecedor; sem captura | RE pendente |
| QMK/VIA | 10 modelos (Luma, Split, LOOP, Galaxy100) | JSONs oficiais por placa | não precisa de RE: VIA resolve |
| 睿联威 (hall-effect) | 4 modelos (HE30 PRO, HE60 Lite) | usage page `0xFE9B`, usage 145 — stack diferente | RE pendente |
| Nex / YXT | 2 mouses | SDK do方案商 | RE pendente |
| Sonix SN32F2xx (`0x0C45`) | fora do hub (AK820 Pro, F108) | 3 projetos públicos com protocolo decodificado | port |

## 5. O que o workspace já faz

Os totais por fase em 5.4–5.6 são o registro histórico de cada entrega; o total de
hoje é **1.208 testes**, medido por `cargo test --workspace` e por `tools/score.sh`.

```
crates/epomaker-registry   catálogo (59), capacidades por modelo, tabelas de comando
crates/epomaker-hid        transporte de feature report, checksums, relay 2.4G, discovery
crates/protocol-variants   13 variantes do fornecedor, 117 nomes, 20 colisões, resolve()
crates/royuan-codec        keymap por páginas (as duas famílias), LEDPARAM, macro, receptor
crates/via-codec           21 comandos VIA, keymap/macro em buffer, encoder
crates/sonix-codec         perfil por descritor, LEDPARAM, keymap, páginas de cor, TFT
crates/epomaker-cli        catalog · families · discover · protocol · variants · snapshot · scan · identify · status
```

Sensores verdes hoje: `cargo test` (1.208 testes em 76 binários de teste, 0 falhas), `epomaker families`
(59 registros, 6 famílias), `epomaker discover` (coleção de config + capacidades),
`epomaker protocol` (10 tabelas, 220 entradas nomeadas), `epomaker status` (leitura real),
`epomaker keymap-read` e `epomaker slot-write` (HE65 V2 física, ver §5.8).

Vocabulário nomeado recuperado do bundle: `COMMUNICATION_START/END`, `GET_DEVICE_INFO`,
`GET_KEY`, `SET_KEY`, `GET/SET_LED_EFFECT`, `GET/SET_MACRO`, `GET/SET_MAGNETIC_AXIS_RT`,
`SET_TFT_MATERIAL`, `SET_FLASH_DOWNLOAD`, `FLASH_ERASE`, `FLASH_WRITE` — 67 entradas só
na tabela principal, mais as de taxa de report (`125…8000`), tipo de valor de tecla e
constantes do protocolo VIA (`0xFF60/0x61`, 32 B).


## 5.1 O daemon do fornecedor (verificado no bundle v4)

O app não fala HID direto: a UI chama **quatro serviços gRPC locais**, e quem tem
a porta série USB é um daemon. Portas e donos confirmados no bundle:

| Serviço | Porta | Binário | Métodos |
|---|---|---|---|
| `hid.HidService` | 3838 | `common_hid_rs.exe` | 11 (`Write`, `GetFeatureReport`, `SendFeatureReport`, `ListenToReports`…) |
| `iot_manager.IotManager` | 6015 | `iot_manager_rs.exe` | 18 (supervisor: `SetAutostart`, `InsertDb`, `ControlService`…) |
| `systeminfo.SystemInfoService` | 3850 | `system_info_hid_rs.exe` | 1 |
| `keyboard.KeyboardService` | 3834 | `keyboard_monitor_service.exe` | eventos de tecla |

Os três binários são **Rust x86-64**: hidapi-rs, tonic/prost, axum, sled, tokio.
Nenhum VID/PID está compilado dentro — o filtro chega em runtime por
`AddDeviceFilter{vendor_id, product_id, usage, usage_page, interface_number}`.
Consequência direta: no Linux o mesmo desenho é hidapi + tonic, sem Windows e sem
browser; e o catálogo continua sendo dado, não código.

## 5.2 Vocabulário de comandos (extraído do bundle v4)

- **220 opcodes nomeados** do tipo `FEA_CMD_*`, distribuídos em **13 variantes de
  protocolo**, mais 18 notificações e uma tabela própria de controle do receptor.
- **20 nomes aparecem com números diferentes** entre variantes — a colisão de
  opcodes que o protocolo público já documenta, agora medida.
- Enquadramento: comando de 9 bytes, checksum `255-(soma&0xFF)` no byte 7 ou 8,
  embutido em feature report de 64 bytes; Bluetooth prefixa `0x55` e usa output
  report; o dongle usa `F6/F7/FC/FE/F1/8F` com polling de 2 s.

## 5.3 Estado da arte (17 projetos auditados, 7 stacks)

| Stack | Cobertura existente | Licença | Uso |
|---|---|---|---|
| ROYUAN 0x3151 (v1 / YC500 V2 / gen2) | sharkfin: **1.315 de 1.508** placas, com PROTOCOL.md marcado [HW]/[FW] | GPL-3.0 | referência forte |
| ROYUAN 0x3151 | `ramarivera/epomaker-driver-linux` (Python, 39 backends) | MIT | referência permissiva, sem verificação em hardware |
| QMK/VIA 0x342d | VIA/Vial no Chromium | — | **zero código**: só distribuir os JSONs |
| Sonix 0x0c45 | `wsclx/ak820pro-modder` (Rust) + `f108-pro` (Go) | MIT | porta |
| CH585, 睿联威 RLW, Nex/YXT | nada em Linux | — | RE original |
| TH80 family | `blzkz/open-epomaker-panel-control` (Rust) | MIT | referência |


## 5.4 Fase 4 — o que entrou

| Frente | Testes | Estado |
|---|---|---|
| `epomaker-ops` | 24 | invariante `backup → variante → write → read-back → restore` provado em simulador com injeção de falha |
| `epomaker-backup` | 72 | formato versionado com hash por seção, diff semântico, plano de restore idempotente |
| `ruilianwei-codec` | 79 | 28 operações da pilha 睿联威, todas com evidência [JS] marcada; keymap/luz ficaram fora |
| `unknown-mapping` | 11 | 26/26 registros sem descrição resolvidos pela cadeia de fábrica (calibração 14/14) |
| `sonix-codec` | 164 | família B: keymap 576 B, macro `04 19/04 15`, sleep `04 17`, clock `04 28` |

**71/71 modelos classificados** — não há mais registro `Unknown` no catálogo.

**Achado:** o chunk `hid-manager.min-CQ5mLc9W.js` (125.940 B), que o bundle carrega por
`import()` dinâmico, **não estava** nos artefatos e foi baixado de `hub.epomaker.com`.
Ele contém `getLayoutKey`, `setKey` e as rotinas de iluminação — exatamente o que faltava
para fechar keymap e luz da pilha 睿联威.


## 5.5 Fase 5 — escrita reversível e prova

| Frente | Testes | Estado |
|---|---|---|
| `epomaker-hw` + CLI | 123 | adapter real sobre o transporte, `backup`/`diff`/`restore`/`apply` com `--yes` obrigatório |
| `ruilianwei-codec` | 116 | keymap (leitura/escrita paginada, 10 páginas), luz principal e side, luz por tecla (8 páginas), perfis |
| `epomaker-acceptance` | 57 | harness `probe`/`run`/`verify` com proof JSON e invariante inicial = final |
| `ch585-codec` | 34 | 15 comandos dos mouses 8K: DPI, report rate, bateria, slots de macro, dongle |
| `via-registry` | 12 | 10/10 definições VIA oficiais baixadas (HTTP 200) e embutidas, com `via-export` |

**Prova executada nesta máquina** (`run --simulate --yes`): 145 GETs, backup de 102.868 B,
uma escrita reversível no slot 12, read-back idêntico, restore, snapshot final igual ao
inicial — e o `verify` **rejeita** um proof adulterado (testado mudando o hash final).

Total do workspace: **704 testes**.

O que a fase 5 **não** prova: nada disso rodou em placa. O proof tem o campo
`simulated: true`; a coluna de hardware do relatório continua em 0/7 até existir um
proof com `simulated: false`.


## 5.6 Fase 6 — serviço, regiões e teclado virtual

| Frente | Testes | Estado |
|---|---|---|
| `epomakerd` | 38 | 13 métodos JSON-RPC em socket 0600, `watch.subscribe`, escrita só com `confirm` |
| regiões por família | 117 | backup/diff/restore em yc500, gen2, VIA e 睿联威, com "não suportada + motivo" |
| `uhid-sim` | 24 | teclado virtual em `/dev/uhid`, firmware falso, prova real pelo caminho hidraw |
| `oemsdk-codec` | 82 | Nex Pro (17 comandos) e Nex LITE (7 comandos) a partir do WASM do SDK |
| `codec-fuzz` | 534 | 72 entry points, 2 bugs reais corrigidos (pânico no VIA, perda de byte no ROYUAN) |

**Prova virtual executada nesta sessão:** `uhid-kbd` criou `/dev/hidraw9` sob
`/sys/devices/virtual/misc/uhid`, o harness rodou 145 GETs, escreveu um slot, releu,
restaurou e comparou — imagens idênticas. O `verify --require-hardware` **recusa** essa
prova, e uma prova rotulada como física mas com caminho sysfs de uhid também é recusada.

**Bug corrigido na integração:** `apply --yes` e `restore --yes` imprimiam o cabeçalho de
dry-run ("nenhum byte foi enviado") mesmo aplicando; o caminho ROYUAN chamava
`render()` em vez de `render_applied()`.

Cobertura: **todos os modelos do inventário têm codec** (71/71 no inventário da época;
hoje são 59, §2). Hardware segue **0/7** naquele relatório — por desenho, prova
virtual não conta; a primeira prova física é a de §5.7/§5.8.


## 5.7 A placa real na mesa — HE65 V2 (3151:5030)

**Identidade:** USB `3151:5030`, id interno `0x0D59` (3417), resposta ao `0x8F`:
`8f 59 0d 00 00 00 00 09 04 00 00 00` → `deviceID = LE32(bytes 1..4) = 0x0D59`.

**A coleção de configuração é exatamente a que usamos:** o descritor da interface 2 tem
20 bytes — `06 ff ff 09 02 a1 01 09 02 15 80 25 7f 95 40 75 08 b1 02 c0` — isto é,
usage page `FFFF`/usage `2`, **feature report de 64 bytes sem report ID**. Nosso
transporte está certo por construção.

**Família: gen2, não yc500.** Três fontes independentes convergem: o registro do app
Windows (`id:3417 vid:12625 pid:20528`, classe `Ry5088_MLCY_EPOMAKERHE65Pro`, tabela
`rongyuan-v1` numericamente idêntica à nossa gen2), o sharkfin (id 3417, família gen2)
e a auditoria do bundle do HUB. Nossa atribuição anterior (yc500) veio do mapping por
descrição — e é a causa raiz da surdez: o `0x09` que mandávamos como leitura de keymap
é `SET_KBOPTION` no gen2, uma **escrita** de bitfield.

**O que a placa respondeu, medido:**
| opcode | resultado |
|---|---|
| `0x8F` GET_DEVICE_INFO | resposta real, estável |
| `0xE5` leitura de eixo magnético | resposta real (`c8 00 ...`) |
| `0x8A` GET_KEYMATRIX com `[perfil,FF,página,son,0,0]` | **resposta real**: 8 páginas de 64 B por perfil/son, 4096 B no total (§5.8) |
| `0x84 0x86 0x89 0x91 0x83 0x80 0x13 0x09` | eco do próprio pedido |
| `0x90` GET_FN | eco; a placa ainda fica surda por um instante — a camada Fn não é lida |
| `probe-sweep` com allowlist | abortou em `0x84` (eco), 0 timeouts: a placa continua viva, só não responde |
| `0x87` GET_LEDPARAM | **resposta real**: `04 02 04 08 ff ff ff` — modo 4, velocidade 2, brilho 4, branco |
| `0x8B` GET_MACRO | **resposta real**: bloco com pares `04 9e 04 1e 05 9e …` (teclas 4, 5, 6, 0x2c) |
| `backup --family gen2` (antes da correção do byte 4) | **recusou antes de escrever**: keymap devolveu timeout, invariante segurou |

**Hipótese que caiu:** o prefixo `0xAA` não era o problema. A placa respondia só ao
`0x8F` porque o nosso `0x8A` mandava o **tamanho** no byte 4; ali vai o `son`, e o
`0xAA` pertence ao pager de LED/24G do hub, nunca a um GET do gen2
(`crates/royuan-codec/src/read.rs:93-104`). Com o byte 4 certo, o keymap fecha: 8
páginas de 64 bytes por perfil/son são dado real, não zeros.

**Regra que ficou:** eco não é resposta (o `get()` e o `snapshot` agora recusam frame
idêntico ao pedido), e numeração de outra família pode escrever em registrador vivo.

## 5.8 A escrita no gen2 — um frame, sem resposta, sem leitura antes

Esta seção fecha o que a §5.7 deixou aberto e é o que o `slot-write` executa hoje.

**O frame.** Um slot é um frame só: `0a <perfil> <slot> 00 00 01 00 <ck>` com o
valor de 4 bytes em `8..12`. O byte 5 é o commit para a flash (`s[5] = r === n-1 ? 1 : 0`
no caminho de página, `Number(s ?? !0)` no de slot único —
`re/analysis/keymap-write/REPORT.md:90`), o checksum no byte 7 é
`255 - (soma 0..6)` (`:168`), e não existe frame de commit depois, nem `0x04` de
perfil antes, nem sessão (`:154-166`). Construtor: `crates/epomaker-cli/src/slotwrite.rs:21-29`.

**A placa não responde escrita.** `sendMsg` do fornecedor é *sleep + SET_FEATURE*,
sem leitura (`:158-160`); quem lê é o `commonMsg`, que a escrita não usa. Nosso
caminho segue igual: 10 ms antes de enviar, `send`, nenhuma espera de resposta,
100 ms depois antes de reler (`crates/epomaker-cli/src/slotwrite.rs:67-72`,
`crates/epomaker-hw/src/keyboard.rs:248-251`). Esperar resposta de `0x0A` trava o
endpoint e é a causa documentada do "SFEATURE timeout, depois surdo até replug"
(`re/analysis/keymap-write/REPORT.md:189-193`, `docs/HW-SESSION.md:40`).

**A leitura antes da escrita é o que matava o `apply`.** Três diferenças, todas
medidas, entre o nosso `apply` antigo e o app:

1. o `apply` lia a imagem primeiro e aquele pedido punha o **tamanho** no byte 4
   (`epomaker-hw/src/keyboard.rs:170-175` na época) — era o `[00 ff 00 38 01 00]`
   que deixava a placa surda (`re/analysis/keymap-write/REPORT.md:182-188`). Hoje o
   ramo gen2 ignora o `len` e manda `son = 0` (`crates/epomaker-hw/src/keyboard.rs:164-176`);
2. mandar e **esperar resposta** num comando que nunca responde (`:189-193`); hoje o
   `write_slot` só envia (`crates/epomaker-hw/src/keyboard.rs:248-251`);
3. cadência: o fornecedor dorme 10 ms antes de cada página e 100 ms depois da última
   (`:194-196`). O `slot-write` cumpre os 100 ms (`crates/epomaker-cli/src/slotwrite.rs:72`);
   o adapter `epomaker-hw` ainda **não** dorme os 100 ms depois da escrita, então
   read-back imediato por esse caminho é o próximo aperto.

**Geometria (corrigida pela medição).** O gen2 endereça **4 perfis**
(`crates/royuan-codec/src/read.rs:132`) e **4 sub-perfis `son`**
(`:129`); a leitura é de **8 páginas de 64 bytes** por perfil/son
(`:123-124`), e a escrita em bloco é de **10 páginas de 56 bytes úteis**
(`crates/royuan-codec/src/keymap.rs:61-63`). A tabela de perfis do ops tem teto 8
para o yc500 e 4 para o gen2 (`crates/epomaker-ops/src/region.rs:370-372`), mas o
guarda do adapter de hardware usa o teto genérico 8 (`crates/epomaker-hw/src/keyboard.rs:214`):
escrever no perfil 4..7 de um gen2 passaria pelo guarda e iria para o fio.

**Medido na placa, não deduzido.** `proofs/gen2-he65v2-slot12-accept.json`:
identify `0x8F`, leitura inicial de 64 páginas (4096 B), um único frame de escrita
`0a 00 0c 00 00 01 00 e8 00 00 05 00` (slot 12, perfil 0), read-back `00 00 05 00`,
restore `00 00 00 00`, imagem final igual à inicial. `invariant.writes = 1`,
`destructive_opcodes = []`, `simulated = false`, `device_kind = physical`,
nó `/dev/hidraw7`.

**Eco nesta placa.** `0x90` (GET_FN), `0x89` (GET_KBOPTION) e os comandos por tecla
`0x8C`/`0x33`/`0x32`/`0x37` devolvem o próprio pedido — não são leitura disponível,
e o `0x90` ainda deixa a placa surda por um instante (nota do próprio proof). Nomes
em `crates/epomaker-cli/src/probe.rs:86-91`.

## 6. Pendências, em ordem de valor

1. **Fechar o read-back do adapter:** os 100 ms depois da escrita existem no
   `slot-write`, não em `epomaker-hw` (§5.8); sem isso o `apply` relê cedo demais.
2. **Guard de perfil por família:** `crates/epomaker-hw/src/keyboard.rs:214` usa 8
   para o gen2, que tem 4 (§5.8).
3. **Camada Fn da HE65 V2:** `0x90` volta eco; até existir frame aceito, a imagem é
   só a camada base.
4. Nex LITE: transcrever a normalização de brilho/velocidade que vive dentro do WASM.
5. Registry legado do driver antigo, para a cauda longa fora do hub.
6. Confirmar em hardware o caminho de feature report da 睿联威 (o SDK usa output report).
