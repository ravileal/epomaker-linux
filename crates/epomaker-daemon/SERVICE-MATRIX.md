# Matriz de serviços — Onda E

Alvo medido: o daemon do fornecedor tem **7 serviços gRPC (40 métodos)** e
**21 endpoints HTTP**, conforme `re/analysis/inventory/services.json` e
`services.md`. O nosso daemon tinha **28 métodos JSON-RPC** (27 em `METHODS`
mais `watch.subscribe`). Esta matriz classifica cada um dos 61 itens do
fornecedor contra o nosso socket Unix.

## Contagem

| classificação | itens | significado |
|---|---:|---|
| **JÁ TEMOS** | 10 | o método do fornecedor já tem equivalente local, com o nome nosso na coluna `equivalente` |
| **FALTA → implementado** | 8 | não havia equivalente; virou um dos 5 métodos novos abaixo |
| **FORA** | 43 | conta, comunidade, OTA/nuvem, binário do fornecedor ou escrita HID crua — fora por decisão, com motivo na tabela |
| **total** | 61 | 40 gRPC + 21 HTTP |

Os 8 métodos FALTA foram cobertos por **5 métodos novos** (um deles atende
mais de um item do fornecedor):

| método novo | cobre | escreve? |
|---|---|---|
| `device.state` | `ControlDeviceLoopCheckStatus`, `ControlAllDeviceLoopCheckStatus` | não |
| `input.test` | `ListenToReports`, `ListenManyReports`, `SubscribeKeyEvents` | **não** (descritor `O_RDONLY`) |
| `screen.list` | `ListScreens` | não |
| `screen.render` | `StreamScreenThumbnails` | não (frame em memória) |
| `system.info` | `GetSystemInfo` | não |

Daemon: **28 → 33 métodos** (`METHODS` 27 → 32, mais `watch.subscribe`).

## Gate de escrita

Nenhum método novo escreve no hardware, então nenhum deles abre uma porta
lateral ao gate do resto do serviço:

* `device.state`, `screen.list` e `system.info` só leem kernel/sysfs/HID de
  feature report; `screen.render` é aritmética sobre um buffer em memória;
* `input.test` abre `/dev/hidrawN` com `O_RDONLY | O_NONBLOCK` e nunca chama
  `write` nem `send_feature_report` — a resposta carrega `read_only: true`;
* as escritas continuam exclusivamente em `*.apply`, com dry-run por padrão,
  `confirm: "yes"` + token, backup em disco quando é keymap/iluminação, sessão
  única (`busy -32004`) e blocklist de opcode intacta. Nenhum opcode novo
  (`0xAC`, `0x2C`, `0x7F`, `0xF8`, `0x30`, `0xBA`, `0x02`, `0xD6`, `0xB0`–`0xB2`,
  `0x31`/`0x32`) é emitido por qualquer método desta onda; o frame `0x1400` do
  `screen.render` é devolvido em hex e **não** é enviado.

## 1. `iot_manager.IotManager` — 18 métodos (6015)

| # | método do fornecedor | classificação | equivalente nosso / motivo |
|---:|---|---|---|
| 1 | `ControlService` | FORA | sobe/desce os seis `.exe` do fornecedor; não temos esses binários |
| 2 | `SetAutostart` | FORA | autostart no registro do Windows; o nosso é unidade systemd opt-in |
| 3 | `GetAutostart` | FORA | idem (registro do Windows) |
| 4 | `InsertDb` | FORA | KV sled interno da UI (`iot_db`), não é estado do dispositivo |
| 5 | `DeleteItemFromDb` | FORA | idem |
| 6 | `GetItemFromDb` | FORA | idem |
| 7 | `GetAllKeysFromDb` | FORA | idem |
| 8 | `GetAllValuesFromDb` | FORA | idem |
| 9 | `ControlFeature` | FORA | liga/desliga os serviços do fornecedor (ritmo/tela/sensores/teclado/HID) |
| 10 | `IsRunning` | JÁ TEMOS | `ping` |
| 11 | `ControlDeviceLoopCheckStatus` | FALTA → `device.state` | a sonda é sempre ligada; o estado e o intervalo aparecem em `monitor` |
| 12 | `ControlAllDeviceLoopCheckStatus` | FALTA → `device.state` | idem, sem `vid`/`pid` quando há uma placa só |
| 13 | `ControlDeviceLight` | JÁ TEMOS | `lighting.read` / `lighting.apply` (com confirmação) |
| 14 | `StartClientMonitoring` | JÁ TEMOS | `watch.subscribe` (snapshot + eventos) |
| 15 | `GetVersion` | JÁ TEMOS | `version` |
| 16 | `KillProcessOnPort` | FORA | mata processo por porta TCP no Windows; aqui não há listener de rede |
| 17 | `AddDeviceFilter` | JÁ TEMOS | `devices.list`: o catálogo embutido por VID/PID é o filtro, fixo |
| 18 | `Shutdown` | FORA | encerrar é `SIGTERM`/Ctrl-C; um RPC que mata o próprio serviço não tem uso local |

## 2. `hid.HidService` — 11 métodos (3838)

| # | método do fornecedor | classificação | equivalente nosso / motivo |
|---:|---|---|---|
| 1 | `StartDeviceMonitoring` | JÁ TEMOS | `watch.subscribe` |
| 2 | `Write` | FORA | escrita HID crua sem semântica; o nosso caminho é operação tipada com confirmação |
| 3 | `GetFeatureReport` | JÁ TEMOS | `devices.probe` (identify `0x8F` por feature report) |
| 4 | `SendFeatureReport` | FORA | idem `Write`: frame arbitrário não passa pelo gate |
| 5 | `ListenToReports` | FALTA → `input.test` | stream de entrada virou janela limitada de relatórios crus |
| 6 | `ListenManyReports` | FALTA → `input.test` | os nós hidraw do par USB são lidos juntos |
| 7 | `LockDevice` | JÁ TEMOS | sessão de escrita única (`busy -32004`) |
| 8 | `UnlockDevice` | JÁ TEMOS | `Drop` do guard libera ao fim do pedido |
| 9 | `GetVersion` | JÁ TEMOS | `version` |
| 10 | `Shutdown` | FORA | idem `IotManager.Shutdown` |
| 11 | `KillProcessOnPort` | FORA | idem (sem listener TCP) |

## 3. `rhythm_analysis.RhythmAnalysisService` — 4 métodos (3839)

| # | método do fornecedor | classificação | motivo |
|---:|---|---|---|
| 1 | `ListAudioDevices` | FORA | serviço de áudio em tempo real, não estado do dispositivo |
| 2 | `GetConfiguration` | FORA | configuração do analisador FFT do fornecedor |
| 3 | `Configure` | FORA | idem |
| 4 | `StreamData` | FORA | stream contínuo de espectro; exigiria consumir o monitor do PipeWire num serviço residente |

O crate `epomaker-music` já monta o frame `0x59` de ritmo a partir de um
buffer; o que falta é o serviço de captura contínua, deliberadamente fora
desta onda.

## 4. `screen.ScreenService` — 2 métodos (3840)

| # | método do fornecedor | classificação | equivalente nosso |
|---:|---|---|---|
| 1 | `StreamScreenThumbnails` | FALTA → `screen.render` | reduz o buffer (com recorte) à cor média, ao mosaico 21×6 e ao frame `0x1400`; nada é enviado |
| 2 | `ListScreens` | FALTA → `screen.list` | conectores DRM conectados, lidos de `/sys/class/drm` |

## 5. `systeminfo.SystemInfoService` — 1 método (3850)

| # | método do fornecedor | classificação | equivalente nosso |
|---:|---|---|---|
| 1 | `GetSystemInfo` | FALTA → `system.info` | CPU, memória, disco, rede e temperatura do kernel; frame `0x22` em hex, sem abrir HID |

## 6. `keyboard.KeyboardService` — 1 método (3834)

| # | método do fornecedor | classificação | equivalente nosso |
|---:|---|---|---|
| 1 | `SubscribeKeyEvents` | FALTA → `input.test` | relatórios de entrada do teclado, janela de até 5 s, somente leitura |

## 7. `aimsg.AiService` — 3 métodos (remoto, 443)

| # | método do fornecedor | classificação | motivo |
|---:|---|---|---|
| 1 | `SendMsg` | FORA | assistente de IA na nuvem (`aidshk.qmk.top`) |
| 2 | `SendMsgV2` | FORA | idem, com histórico e ferramentas |
| 3 | `GenerateKeyboardEffect` | FORA | geração de efeito na nuvem |

## 8. Endpoints HTTP — 21

| # | endpoint | base | classificação | motivo |
|---:|---|---|---|---|
| 1 | `POST /register` | `/v1` | FORA | conta na nuvem |
| 2 | `POST /login` | `/v1` | FORA | conta na nuvem |
| 3 | `POST /get_web_sess` | `/v1` | FORA | sessão de conta |
| 4 | `POST /logout` | `/v1` | FORA | conta na nuvem |
| 5 | `POST /req_find_password_verify_code` | `/v1` | FORA | recuperação de conta por e-mail |
| 6 | `POST /find_password` | `/v1` | FORA | idem |
| 7 | `POST /change_password` | `/v1` | FORA | idem |
| 8 | `POST /list` | `/api/v2` | FORA | comunidade (bit images) |
| 9 | `POST /list_v2` | `/api/v2` | FORA | comunidade |
| 10 | `POST /user_likes` | `/api/v2` | FORA | comunidade |
| 11 | `POST /user_bit_image_list` | `/api/v2` | FORA | comunidade |
| 12 | `POST /search/search_list` | `/api/v2` | FORA | comunidade |
| 13 | `POST /like` | `/api/v2` | FORA | comunidade |
| 14 | `POST /report_bit_image` | `/api/v2` | FORA | comunidade |
| 15 | `POST /delete_bit_image` | `/api/v2` | FORA | comunidade |
| 16 | `POST /add_bit_image_download_count` | `/api/v2` | FORA | comunidade |
| 17 | `POST /get_image_by_md5` | `/api/v2` | FORA | comunidade (download de imagem) |
| 18 | `POST /share_bit_image` | `/api/v2` | FORA | comunidade (multipart) |
| 19 | `POST /get_app_version` | `/api/v2` | FORA | versão/publicação na nuvem (OTA) |
| 20 | `POST /get_fw_version` | `/api/v2` | FORA | firmware na nuvem (OTA) |
| 21 | `POST /get_iot_version` | `/api/v2` | FORA | versão do daemon na nuvem (OTA) |

## 9. O que mudou no daemon

`version.methods` passou de 27 para 32 entradas; com `watch.subscribe`, o
total é **33 métodos**. Os cinco novos são somente leitura e cada um tem
teste de integração em `tests/observe.rs`, além de teste de unidade no módulo
(`screen.rs`, `input.rs`, `system.rs`):

* `device.state` — identidade, anexado, endereçável, backup em disco, estado
  da sonda, perfil e iluminação lidos. Um opcode em eco vira entrada em
  `errors` em vez de derrubar o retrato.
* `input.test` — relatórios de entrada crus (`report_id`, `length`, `bytes`,
  `at_ms`), janela 1..5000 ms, teto de 1..512 relatórios; `read_only: true`.
  No simulador devolve zero relatórios e diz por quê.
* `screen.list` — conectores DRM conectados; `primary: null` porque o sysfs
  não informa qual é o primário.
* `screen.render` — valida `width`/`height` (até 8192 px e 8.000.000 de
  pixels), `pixels` em hex, recorte e transporte; devolve cor média, mosaico
  21×6 e o frame `0x1400` (64/65 bytes) em hex.
* `system.info` — painel do `epomaker-sensors` (CPU, memória, disco, rede,
  temperatura), com `unavailable` para o que não existe e `written: false`.
