# Conformidade com o fornecedor — vetores por codec

Relatório gerado por `crates/conformance-vectors` a partir do mesmo catálogo que a suíte executa. Cada vetor afirma duas coisas: o encoder reproduz o byte do fornecedor e o decoder devolve o mesmo valor semântico. A coluna **lacunas** lista comandos que o código documenta mas não implementa — eles não são pulados em silêncio.

| família | comandos implementados | vetores | proveniência | lacunas |
|---|---|---|---|---|
| `royuan-codec` | 16 — SET_KEYMATRIX.yc500, SET_KEYMATRIX.gen2, SET_FN.yc500, SET_FN.gen2-vendor, SET_MACRO.yc500, SET_MACRO.gen2, SET_LEDPARAM.yc500, SET_LEDPA… | 17 | app_v4/resources/app/dist/js/1ce4de03.js (setLightSetting); app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137; … | 13 |
| `via-codec` | 21 — 0x01 GET_PROTOCOL_VERSION, 0x02 GET_KEYBOARD_VALUE, 0x03 SET_KEYBOARD_VALUE, 0x04 DYNAMIC_KEYMAP_GET_KEYCODE, 0x05 DYNAMIC_KEYMAP_SET_KEY… | 23 | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) | 0 |
| `sonix-codec` | 15 — LIGHTING.feature(0x13), LIGHTING.web(0x23), PERKEY.bank(0x23), PERKEY.bank-slot0, PERKEY.web-map(36), PERKEY.96-map, PERKEY.custom-mode(0… | 17 | parsiya/f108-pro ai-docs/hid-protocol.md:134-140; parsiya/f108-pro ai-docs/hid-protocol.md:604-621; parsiya/f108-pro ai-docs/key-remap-protocol.md:256-274; … | 6 |
| `ruilianwei-codec` | 16 — 0x02 SIDE_LIGHT_LIST, 0x07 LIGHTING_EFFECT, 0x08 SIDE_LIGHT_EFFECT, 0x09 CUSTOM_LIGHTING, 0x0A LIGHTING_LIST, 0x0E FN_LOCK, 0x14 SETTINGS… | 26 | re/vendor/bundle.pretty.js (faixas citadas no módulo); re/vendor/hid-manager.pretty.js (SDK 1.1.6) | 4 |
| `ch585-codec` | 20 — SET_PROFILE, SET_MACRO, SET_POLLING_RATE, RESET_MOUSE, SET_SENSOR_DPI, SET_LED_PARAM, SET_RECEIVER_LED, RESET_RECEIVER_LED, ENTER_BOOTLOA… | 21 | re/vendor/bundle.pretty.js:42198; re/vendor/bundle.pretty.js:42476; re/vendor/bundle.pretty.js:45078-45408 (canal do dongle); … | 6 |
| `oemsdk-codec` | 26 — EncryptionData, DeviceOnLine, BatteryLevel, DongleEnterPair, GetPairState, WriteFlashData, ReadFlashData, ClearSetting, StatusChanged, Ge… | 30 | re/vendor/bundle.pretty.js:76682 (enum XA); re/vendor/bundle.pretty.js:76688 (mapa QA); re/vendor/bundle.pretty.js:76697-76711 (nj/rj/tj); … | 7 |

## Vetores por família

### `royuan-codec`

17 vetores, 16 comandos implementados, 13 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `SET_KEYMATRIX.yc500` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `SET_KEYMATRIX.gen2` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `SET_FN.yc500` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `SET_FN.gen2-vendor` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `SET_MACRO.yc500` | ok | ok | royuan-codec/src/macro_blob.rs:1-20 (layout documentado) |
| `SET_MACRO.gen2` | ok | ok | royuan-codec/src/macro_blob.rs:1-20 (layout documentado) |
| `SET_MACRO.blob` | ok | ok | royuan-codec/src/macro_blob.rs:60-120 (layout do blob) |
| `SET_LEDPARAM.yc500` | ok | ok | app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137 |
| `SET_LEDPARAM.gen2` | ok | ok | app_v4/resources/app/dist/js/1ce4de03.js (setLightSetting); docs/RE-MAP.md:137 |
| `GET_LEDPARAM` | ok | ok | app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137 |
| `SET_SLEDPARAM` | ok | ok | app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137 |
| `GET_SLEDPARAM` | ok | ok | app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137 |
| `SINGLE_SLOT.yc500` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `SINGLE_SLOT.gen2` | ok | ok | royuan-codec/src/keymap.rs:260-360 (layout documentado) |
| `RECEIVER_STATUS` | ok | ok | royuan-codec/src/receiver.rs:1-45 (layout do status 0xF7) |
| `KEY_SLOT` | ok | ok | royuan-codec/src/keymap.rs:130-190 (tags de slot) |
| `CHECKSUM` | ok | ok | royuan-codec/src/frame.rs:14-64 (checksum do protocolo) |

Lacunas declaradas:

| comando | motivo / o que fecharia |
|---|---|
| `GET_KEYMATRIX` | só o opcode (0x89/0x8A) existe; não há leitor tipado |
| `GET_FN` | só o opcode 0x90 existe; não há leitor tipado |
| `GET_MACRO` | só o opcode 0x8B existe; não há leitor tipado |
| `SET_PROFILE/GET_PROFILE` | opcode 0x05/0x04 (yc500) e 0x85/0x84; sem frame builder |
| `SET_DEBOUNCE/GET_DEBOUNCE` | opcode 0x11/0x91; offset do valor difere por família e não há encoder |
| `SET_SLEEPTIME/GET_SLEEPTIME` | opcode 0x12/0x92; sem encoder |
| `SET_KBOPTION/GET_KBOPTION` | bitfield yc500 vs campos gen2; sem encoder |
| `SET_USERPIC/GET_USERPIC` | opcode 0x0C/0x8C; payload de imagem não modelado |
| `SET_AUTOOS/GET_AUTOOS` | opcode 0x17/0x97; sem encoder |
| `IDENTIFY` | opcode 0x8F; sem resposta interpretada |
| `GET_REVISION` | opcode 0x80; gen2 responde zeros no cabo |
| `RESET_MOUSE` | opcode 0x02/0x01; sem frame builder |
| `SET/GET_REPORT_RATE` | 0x03/0x83 só no gen2; sem encoder |

### `via-codec`

23 vetores, 21 comandos implementados, 0 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `0x01 GET_PROTOCOL_VERSION` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x02 GET_KEYBOARD_VALUE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x03 SET_KEYBOARD_VALUE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x04 DYNAMIC_KEYMAP_GET_KEYCODE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x05 DYNAMIC_KEYMAP_SET_KEYCODE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x06 DYNAMIC_KEYMAP_RESET` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x07 CUSTOM_SET_VALUE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x08 CUSTOM_GET_VALUE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x09 CUSTOM_SAVE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0A EEPROM_RESET` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0B BOOTLOADER_JUMP` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0C DYNAMIC_KEYMAP_MACRO_GET_COUNT` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0D DYNAMIC_KEYMAP_MACRO_GET_BUFFER_SIZE` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0E DYNAMIC_KEYMAP_MACRO_GET_BUFFER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x0F DYNAMIC_KEYMAP_MACRO_SET_BUFFER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x10 DYNAMIC_KEYMAP_MACRO_RESET` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x11 DYNAMIC_KEYMAP_GET_LAYER_COUNT` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x12 DYNAMIC_KEYMAP_GET_BUFFER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x13 DYNAMIC_KEYMAP_SET_BUFFER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x14 DYNAMIC_KEYMAP_GET_ENCODER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `0x15 DYNAMIC_KEYMAP_SET_ENCODER` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `cobertura` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |
| `REPORT_LEN` | ok | ok | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) |

### `sonix-codec`

17 vetores, 15 comandos implementados, 6 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `LIGHTING.feature(0x13)` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:61-67 |
| `LIGHTING.web(0x23)` | ok | ok | wsclx/ak820pro-modder docs/PROTOCOL.md:62-76,110-140 |
| `PERKEY.bank(0x23)` | ok | ok | wsclx/ak820pro-modder docs/PER-KEY-RGB.md:59-69; parsiya/f108-pro pkg/aula/perkey.go:212-225 |
| `PERKEY.bank-slot0` | ok | ok | wsclx/ak820pro-modder docs/PER-KEY-RGB.md:59-69; parsiya/f108-pro pkg/aula/perkey.go:212-225 |
| `PERKEY.web-map(36)` | ok | ok | re/vendor/bundle.pretty.js:102020-102033; wsclx/ak820pro-modder docs/PROTOCOL.md:110 |
| `PERKEY.96-map` | ok | ok | wsclx/ak820pro-modder docs/PER-KEY-RGB.md:59-69; parsiya/f108-pro pkg/aula/perkey.go:212-225 |
| `PERKEY.custom-mode(0x80)` | ok | ok | wsclx/ak820pro-modder docs/PER-KEY-RGB.md:59-69; parsiya/f108-pro pkg/aula/perkey.go:212-225 |
| `KEYMAP.remap(0x11/0x27)` | ok | ok | parsiya/f108-pro ai-docs/key-remap-protocol.md:256-274 |
| `KEYMAP.web(0x22)` | ok | ok | wsclx/ak820pro-modder docs/PROTOCOL.md:117-140 |
| `KEYMAP.init` | ok | ok | parsiya/f108-pro ai-docs/key-remap-protocol.md:38-45 |
| `MACRO(0x19/0x15)` | ok | ok | parsiya/f108-pro ai-docs/macro-protocol.md:284-298 |
| `SLEEP(0x17)` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:64-67 |
| `CLOCK(0x28)` | ok | ok | parsiya/f108-pro ai-docs/hid-protocol.md:604-621 |
| `BATTERY(0x20/0x01)` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:41-42 |
| `COMMIT_STATE` | ok | ok | parsiya/f108-pro ai-docs/hid-protocol.md:134-140 |
| `ACK` | ok | ok | wsclx/ak820pro-modder docs/HANDOFF.md:171-172 |
| `LCD.web-chunk-header` | ok | ok | wsclx/ak820pro-modder docs/PROTOCOL.md:187-200 |

Lacunas declaradas:

| comando | motivo / o que fecharia |
|---|---|
| `BLE 0xFEFE` | a pilha Bluetooth tem descritor e comandos próprios; nenhum frame foi modelado |
| `ISO keymap` | nenhuma fonte publica light_index/key_index para ISO (REPORT.md §7.1) |
| `family-B device-info query` | o protocolo é write-only; só a bateria 0x20/0x01 é legível (hid-protocol.md:142-155) |
| `2.4 GHz macro/lighting` | os caminhos 05 10 e de macro wireless não foram implementados (REPORT.md §7.11) |
| `LCD animation content` | o cabeçalho e o chunking existem; a codificação do stream de imagem não foi validada em hardware |
| `FeatureFf13 capabilities` | Profile::FeatureFf13 devolve keymap/macros/device_info=false por fidelidade ao upstream; consultar o módulo, não a flag |

### `ruilianwei-codec`

26 vetores, 16 comandos implementados, 4 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `0x02 SIDE_LIGHT_LIST` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x07 LIGHTING_EFFECT` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x08 SIDE_LIGHT_EFFECT` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x09 CUSTOM_LIGHTING` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x09 CUSTOM_LIGHTING.read` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x0A LIGHTING_LIST` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x0E FN_LOCK` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x14 SETTINGS` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x14 SETTINGS.win-lock` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x18 KEYMAP` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x18 KEYMAP.write` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x19 MACRO` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x19 MACRO.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x19 MACRO.delete` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x21 REPORT_RATE` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x21 REPORT_RATE.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x21 PROFILE` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x21 PROFILE.set` | ok | ok | re/vendor/hid-manager.pretty.js (SDK 1.1.6) |
| `0x21 TRIGGER` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x22 ADVANCED_KEY` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x23 ADC` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD.power` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x25 SHAFT` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x25 SHAFT.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |

Lacunas declaradas:

| comando | motivo / o que fecharia |
|---|---|
| `0x0D initProduct` | documentado em PROTOCOL.md com os bytes do SDK; não há encoder nesta crate |
| `0x01 initSupport` | documentado em PROTOCOL.md (bitmap de capacidades); não há encoder |
| `0x21 travel test` | os sub-comandos 2/3 existem na enumeração; o stream de amostras não é modelado |
| `0x21 calibration` | sub-comandos 8/9 mapeados, mas sem vetor de captura do vendor |

### `ch585-codec`

21 vetores, 20 comandos implementados, 6 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `GET_BATTERY` | ok | ok | re/vendor/bundle.pretty.js:75207 |
| `GET_VERSION_ID` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `GET_PROFILE` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `SET_PROFILE` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `RESET_MOUSE` | ok | ok | re/vendor/bundle.pretty.js:73819 |
| `ENTER_BOOTLOADER` | ok | ok | re/vendor/bundle.pretty.js:75241 (mágica 55 AA 55 AA) |
| `GET_SENSOR_DPI` | ok | ok | re/vendor/bundle.pretty.js:75910 |
| `SET_SENSOR_DPI` | ok | ok | re/vendor/bundle.pretty.js:75940 (SET_SENSOR_DPI) |
| `GET_POLLING_RATE` | ok | ok | re/vendor/bundle.pretty.js:75597-75625 (report rate) |
| `SET_POLLING_RATE` | ok | ok | re/vendor/bundle.pretty.js:75597-75625 (report rate) |
| `SET_MACRO` | ok | ok | re/vendor/bundle.pretty.js:42198 |
| `GET_MACRO` | ok | ok | re/vendor/bundle.pretty.js:42476 |
| `F6 target lock` | ok | ok | re/vendor/bundle.pretty.js:45078-45408 (canal do dongle) |
| `F7 status poll` | ok | ok | re/vendor/bundle.pretty.js:45078-45408 (canal do dongle) |
| `FC fetch response` | ok | ok | re/vendor/bundle.pretty.js:45078-45408 (canal do dongle) |
| `dongle status` | ok | ok | re/vendor/bundle.pretty.js:45078-45408 (canal do dongle) |
| `SET_LED_PARAM` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `SET_RECEIVER_LED` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `RESET_RECEIVER_LED` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `GET_LED_PARAM` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `GET_RECEIVER_LED` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |

Lacunas declaradas:

| comando | motivo / o que fecharia |
|---|---|
| `SET_LED_PARAM payload` | o vendor fixa o opcode 0x17, não o payload; falta captura no fio |
| `SET_RECEIVER_LED / RESET_RECEIVER_LED / GET_RECEIVER_LED payload` | só os opcodes 0x19/0x1A/0x99 são conhecidos |
| `pairing handshake` | a UI chama enterPair/getPairState; nenhum opcode aparece no bundle |
| `GET_VERSION_ID bytes 5-6` | o vendor não diz se são modo/tipo ou major/minor de firmware |
| `header bytes 4..6 on SET` | o vendor manda zero; o significado não está estabelecido |
| `dongle checksum validation` | o bundle não mostra o dongle conferindo o checksum |

### `oemsdk-codec`

30 vetores, 26 comandos implementados, 7 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `EncryptionData` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `DeviceOnLine` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `BatteryLevel` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `DongleEnterPair` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetPairState` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `WriteFlashData` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `ReadFlashData` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `ClearSetting` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `StatusChanged` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetCurrentConfig` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `SetCurrentConfig` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `ReadVersionID` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `SetDongleRGB` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetDongleRGB` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `SetLongRange` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetLongRange` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetDongleVersion` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `CRC literais` | ok | ok | re/vendor/bundle.pretty.js:76697-76711 (nj/rj/tj) |
| `respostas` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `NEX_LITE 0x02 Sys` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x03 Rate` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x06 Dpi` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x07 DpiColor` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x09 Led` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x0a Misc` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE 0x81 ConnectInfo` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `NEX_LITE rate code` | ok | ok | re/vendor/yxt-mouse-sdk.js (WASM; ver nex_lite.rs) |
| `BUTTON` | ok | ok | re/vendor/bundle.pretty.js:77645 (writeByteMirrored) |
| `DPI.SLOT` | ok | ok | re/vendor/bundle.pretty.js:76688 (mapa QA) |
| `DPI.COLOR` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |

Lacunas declaradas:

| comando | motivo / o que fecharia |
|---|---|
| `PCDriverStatus` | existe só na enumeração XA; nenhum leitor/escritor no bundle |
| `SetDongleRGBBar / GetDongleRGBBar` | existem só na enumeração; payload desconhecido |
| `SetDongle3RGB / GetDongle3RGB` | existem só na enumeração; payload desconhecido |
| `Nex LITE LED brightness/speed` | o SDK aplica led_info → light_mode=1,bright=0,speed=7 antes de gravar; não transcrito |
| `Nex LITE macro block` | layout de 768 + id*384 tem 31 bytes de cabeçalho; eventos não decodificados |
| `Nex LITE sensor 3955` | slot de 6 bytes (use6ByteSlot) não implementado |
| `battery voltage unit` | o vendor exibe o número cru; a unidade não está estabelecida |

