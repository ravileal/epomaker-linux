# Conformidade com o fornecedor — vetores por codec

Relatório gerado por `crates/conformance-vectors` a partir do mesmo catálogo que a suíte executa. Cada vetor afirma duas coisas: o encoder reproduz o byte do fornecedor e o decoder devolve o mesmo valor semântico. A coluna **lacunas** conta dois tipos, nenhum deles pulado em silêncio: as **abertas** (o código documenta e ainda não implementa) e as **encerradas** (impossíveis com a evidência disponível: cada uma tem o motivo e um vetor que prova a recusa tipada, listados no fim de cada família).

| família | comandos implementados | vetores | proveniência | lacunas |
|---|---|---|---|---|
| `royuan-codec` | 40 — SET_KEYMATRIX.yc500, SET_KEYMATRIX.gen2, SET_FN.yc500, SET_FN.gen2-vendor, SET_MACRO.yc500, SET_MACRO.gen2, SET_MACRO.blob, SET_LEDPARAM.… | 45 | app_v4/resources/app/dist/js/1ce4de03.js (setLightSetting); app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting); docs/RE-MAP.md:137; … | 0 (1 encerrada) |
| `via-codec` | 21 — 0x01 GET_PROTOCOL_VERSION, 0x02 GET_KEYBOARD_VALUE, 0x03 SET_KEYBOARD_VALUE, 0x04 DYNAMIC_KEYMAP_GET_KEYCODE, 0x05 DYNAMIC_KEYMAP_SET_KEY… | 23 | https://www.caniusevia.com/docs/specification; re/vendor/bundle.pretty.js:28081 (enum XR) | 0 |
| `sonix-codec` | 29 — LIGHTING.feature(0x13), LIGHTING.web(0x23), PERKEY.bank(0x23), PERKEY.bank-slot0, PERKEY.web-map(36), PERKEY.96-map, PERKEY.custom-mode(0… | 35 | crates/sonix-codec/src/feature_keymap.rs:752 (ISO_LAYOUT_SUPPORTED = false); crates/sonix-codec/src/lib.rs:110 (PID_BOOTLOADER 0x7140, ISP); crates/sonix-codec/src/lib.rs:91 (PIDS_OBSERVED inclui 0xFEFE); … | 0 (4 encerradas) |
| `ruilianwei-codec` | 21 — 0x01 initSupport, 0x02 SIDE_LIGHT_LIST, 0x07 LIGHTING_EFFECT, 0x08 SIDE_LIGHT_EFFECT, 0x09 CUSTOM_LIGHTING, 0x0A LIGHTING_LIST, 0x0D init… | 31 | re/vendor/bundle.pretty.js (faixas citadas no módulo); re/vendor/bundle.pretty.js:105783-105798 (travel_test_start/stop); re/vendor/bundle.pretty.js:106531-106584 (bloco 0x21 [4]=0x18); … | 0 |
| `ch585-codec` | 48 — SET_PROFILE, SET_MACRO, SET_POLLING_RATE, RESET_MOUSE, SET_SENSOR_DPI, SET_LED_PARAM, SET_RECEIVER_LED, RESET_RECEIVER_LED, ENTER_BOOTLOA… | 54 | re/vendor/app_v4/resources/app/dist/js/80abe9f8.js (FEA_CMD_SET_RESERT = 26; reset → sendMsg([26])); re/vendor/app_v4/resources/app/dist/js/index.e985458e.js (___encodeCmd só preenche, não soma); re/vendor/bundle.pretty.js:149812-149870 (reset: resetValues, slot vazio preservado, resetCurrentDpi); … | 0 (5 encerradas) |
| `oemsdk-codec` | 40 — EncryptionData, DeviceOnLine, BatteryLevel, DongleEnterPair, GetPairState, WriteFlashData, ReadFlashData, ClearSetting, StatusChanged, Ge… | 51 | Brunovncs/compx-tray docs/protocol.md:28; Brunovncs/compx-tray docs/protocol.md:55,72-75; azaek/hrtz docs/PROTOCOL.md:159; … | 0 (3 encerradas) |

## Vetores por família

### `royuan-codec`

45 vetores, 40 comandos implementados, 1 lacunas declaradas.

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
| `IDENTIFY` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:128-135 (getUSBVersion) |
| `GET_KEYMATRIX` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:643-653 (_getKeyMatrix) |
| `GET_FN.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1338-1345 (_getFnKeyMatrix) |
| `GET_FN.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:302-311 (_getFnKeyMatrix) |
| `GET_MACRO` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:566-573 (getMacro) |
| `GET_PROFILE` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:171-176 (getCurrentProfile) |
| `SET_PROFILE.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:167-171 (setCurrentProfile) |
| `SET_PROFILE.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:283-287 (setCurrentProfile) |
| `GET_DEBOUNCE.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:181-186 (getDeBounce) |
| `GET_DEBOUNCE.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:171-174 (getDeBounce) |
| `SET_DEBOUNCE.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:179-180 (setDeBounce) |
| `SET_DEBOUNCE.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:169-170 (setDeBounce) |
| `GET_KBOPTION` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1234-1263 (getKBOption) |
| `SET_KBOPTION.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1230-1233 (setKBOption) |
| `SET_KBOPTION.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:318-319 (setKBOption = async t => !1; getKBOption vazio) |
| `GET_SLEEPTIME` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:199-214 (getSleepTime) |
| `SET_SLEEPTIME.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:187-196 (setSleepTime) |
| `SET_SLEEPTIME.yc500` | ok | ok | re/analysis/he65v2/js/raw/yc500_a44a7b2b.pretty.js:37-47 (setSleepTime) |
| `GET_REPORT` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1410-1431 (getReportRate) |
| `SET_REPORT.gen2` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1382-1409 (setReportRate) |
| `AUTOOS` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1432-1443 (setAutoOsen/getAutoOsen) |
| `GET_REVISION` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:137-144 (getRFVersion) |
| `RESET` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:120-126 (reset); re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:416-419 (reset) |
| `SET_USERPIC/GET_USERPIC` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:216-225 (_setLightPic, 0x0C); re/analysis/he65v2/web/_src/PROTOCOL.md:567-593 (SET_USERPIC por família; GET não reflete a escrita); https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/RoyuanKeyboardController/RoyuanKeyboardController.cpp:445-490 (SetUserPic: 7 quadros, 0x0C, 0xFF, len 56/42 + hi 1) |
| `SET_USERPIC.page6` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:216-225 (_setLightPic, 0x0C); https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/RoyuanKeyboardController/RoyuanKeyboardController.cpp:445-490 (SetUserPic: 7 quadros, 0x0C, 0xFF, len 56/42 + hi 1) |
| `SET_USERPIC.yc500` | ok | ok | re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:177-188 (_setLightPic, 0x0C); re/analysis/he65v2/web/_src/PROTOCOL.md:567-593 (SET_USERPIC por família; GET não reflete a escrita) |
| `GET_USERPIC` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:238-248 (_getLightPic, 0x8C); re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:202-211 (_getLightPic, 0x8C); re/analysis/he65v2/web/_src/PROTOCOL.md:567-593 (SET_USERPIC por família; GET não reflete a escrita) |
| `SET_USERPIC.size` | ok | ok | re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:216-225 (_setLightPic, 0x0C); re/analysis/he65v2/web/_src/PROTOCOL.md:567-593 (SET_USERPIC por família; GET não reflete a escrita) |

Lacunas encerradas — impossíveis com a evidência disponível:

| comando | por que não dá para implementar |
|---|---|
| `SET_KBOPTION.yc500` | o vendor não implementa: setKBOption = async t => !1 e getKBOption vazio (ycbase_f756a515.pretty.js:318-319); a crate recusa com Error::Layout em vez de inventar um layout que essa família nunca lê |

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

35 vetores, 29 comandos implementados, 4 lacunas declaradas.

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
| `LCD.animation` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:109-110 (cabeçalho de 256, atraso /2); wsclx/ak820pro-modder docs/PROTOCOL.md:170-182 (atraso /5, terminador 00) |
| `LCD.image-header(0x04 0x72)` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:124-127 (slot 1..3) |
| `SCREEN.image(0x25)` | ok | ok | re/analysis/js/c1ce4de03.js:279-293 (0x25 + frame/frameCount/delay + página LE + len; chunks de 56); re/vendor/bundle.pretty.js:43494-43495 (RGB565 big-endian), :43515,43525-43528 (páginas de 56), :38522-38530 (checksum no byte 7) |
| `SCREEN.animation(0x25)` | ok | ok | re/vendor/bundle.pretty.js:43443-43447 (writeStaticImage/writeAnimation); re/vendor/bundle.pretty.js:43524 (atraso do frame no byte 3; estático = 0); re/vendor/bundle.pretty.js:68129-68134 (atraso padrão 50 ms, faixa 1..255) |
| `SCREEN.clock(0x28)` | ok | ok | re/vendor/bundle.pretty.js:43346-43356 (0x28; ano big-endian em 8-9, mês..segundo em 10-14); re/analysis/js/c1ce4de03.js:294-313 (mesma ordem) |
| `SCREEN.clear(0xAC)` | ok | ok | re/vendor/bundle.pretty.js:43386-43389 (0xAC dispara o erase); re/vendor/bundle.pretty.js:43398 (resposta AC AA AA 55 55) |
| `SCREEN.language(0x27)` | ok | ok | re/vendor/bundle.pretty.js:43277 (CHINESE=0, ENGLISH=1, JAPANESE=2); re/vendor/bundle.pretty.js:43291 (0x27 + código) |
| `SCREEN.brightness(0x2E)` | ok | ok | re/vendor/bundle.pretty.js:43328 ([46, nível, 0…]); re/vendor/bundle.pretty.js:70159-70163 (0..100, passo 1) |
| `SCREEN.effect(0x2B)` | ok | ok | re/vendor/bundle.pretty.js:43701-43704 (0x2B + efeito); re/vendor/bundle.pretty.js:43734-43737 (leitura 0xAB) |
| `SCREEN.version(0xAD)` | ok | ok | re/vendor/bundle.pretty.js:41600-41627 (versões LE16, flash externo, product number LE32, modelo ASCII); re/vendor/bundle.pretty.js:43663-43665 (produto 3918 no HIT); re/analysis/js/c1ce4de03.js:153-160 (versões LE16) |
| `SCREEN.system-info(0x22)` | ok | ok | re/analysis/js/c1ce4de03.js:315-326 (0x22; GiB LE16 em 8-15 e 18-21, % e °C em 16-17) |
| `2.4 GHz lighting(0x05)` | ok | ok | parsiya/f108-pro ai-docs/hid-protocol.md:399-419; gha-projects/ak820-mac docs/receptor-24g.md:29-40 |
| `2.4 GHz macro(0x09)` | ok | ok | parsiya/f108-pro ai-docs/macro-protocol.md:165-188; gha-projects/ak820-mac docs/receptor-24g.md:29-40 |
| `FeatureFf13 keymap(ANSI)` | ok | ok | gha-projects/ak820-mac docs/PROTOCOL.md:78-113; parsiya/f108-pro ai-docs/key-map.md:5-16,20-160; wsclx/ak820pro-modder docs/MACOS-800A.md:139 (tabela ANSI; ISO sem índice) |
| `BOOTLOADER/DFU` | ok | ok | docs/PROTOCOL-MAP.md §6 ("Fora de escopo — decisão do usuário"): OTA / firmware / bootloader / erase fora de escopo por decisão do usuário; re/vendor/bundle.pretty.js:101427-101433 (tabela OTA 128..134 da família A, recusada); crates/sonix-codec/src/profile.rs:181 (Capabilities.bootloader = false nos dois perfis); crates/sonix-codec/src/lib.rs:110 (PID_BOOTLOADER 0x7140, ISP) |
| `ISO keymap` | ok | ok | wsclx/ak820pro-modder docs/MACOS-800A.md:139 (tabela ANSI; slot 98 sem índice); parsiya/f108-pro ai-docs/key-map.md:159 (só o layout 108 ANSI); crates/sonix-codec/src/feature_keymap.rs:752 (ISO_LAYOUT_SUPPORTED = false) |
| `BLE 0xFEFE` | ok | ok | wsclx/ak820pro-modder docs/PROTOCOL.md:19-23 (0xFEFE = Bluetooth); crates/sonix-codec/src/lib.rs:91 (PIDS_OBSERVED inclui 0xFEFE); crates/sonix-codec/src/profile.rs:222 (resolve classifica por usage page, não por PID) |
| `family-B device-info query` | ok | ok | parsiya/f108-pro ai-docs/hid-protocol.md:142-155 (só 0x20/0x01 é legível); crates/sonix-codec/src/profile.rs:157-177 (Capabilities.device_info só no perfil web) |

Lacunas encerradas — impossíveis com a evidência disponível:

| comando | por que não dá para implementar |
|---|---|
| `BLE 0xFEFE` | a pilha Bluetooth tem descritor e comandos próprios: nenhuma usage page de controle 0xFF13/0xFF67 e nenhum frame BLE em artefato algum, então não há o que modelar |
| `ISO keymap` | nenhuma fonte publica light_index/key_index para ISO: a tabela do upstream é ANSI e o slot 98 aparece explicitamente sem índice de LED |
| `family-B device-info query` | a família 0xFF13 é write-only fora da bateria: nenhum comando de consulta de device info aparece no documento do upstream |
| `BOOTLOADER/DFU` | ISP/DFU entry é recusa de política, não lacuna de leiaute: imagem errada no bootloader deixa a placa sem resposta e sem recuperação verificada, então nenhum frame de OTA/ bootloader é montado (docs/PROTOCOL-MAP.md §6) |

### `ruilianwei-codec`

31 vetores, 21 comandos implementados, 0 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `0x0D initProduct` | ok | ok | re/vendor/hid-manager.pretty.js:651,658 (opcodes i=1, d=13); re/vendor/hid-manager.pretty.js:1314-1340 (initProduct) |
| `0x01 initSupport` | ok | ok | re/vendor/hid-manager.pretty.js:651 (opcode i=1); re/vendor/hid-manager.pretty.js:1341-1410 (initSupport) |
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
| `0x21 travel test` | ok | ok | re/vendor/bundle.pretty.js:105783-105798 (travel_test_start/stop) |
| `0x21 calibration` | ok | ok | re/vendor/bundle.pretty.js:106546-106584 (start/stop/save) |
| `0x21 TRIGGER.reset` | ok | ok | re/vendor/bundle.pretty.js:106531-106584 (bloco 0x21 [4]=0x18) |
| `0x22 ADVANCED_KEY` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x23 ADC` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x24 SOCD.power` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x25 SHAFT` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |
| `0x25 SHAFT.write` | ok | ok | re/vendor/bundle.pretty.js (faixas citadas no módulo) |

### `ch585-codec`

54 vetores, 48 comandos implementados, 5 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `GET_BATTERY` | ok | ok | re/vendor/bundle.pretty.js:75207 |
| `GET_VERSION_ID` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `GET_VERSION_ID.firmware` | ok | ok | re/vendor/bundle.pretty.js:75096-75120 (getMouseInfo: mode/deviceType); re/vendor/bundle.pretty.js:75155-75175 (getFirmwareVersion: minor/major) |
| `GET_PROFILE` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `SET_PROFILE` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `RESET_MOUSE` | ok | ok | re/vendor/bundle.pretty.js:73819 |
| `ENTER_BOOTLOADER` | ok | ok | re/vendor/bundle.pretty.js:75241 (mágica 55 AA 55 AA) |
| `SET_RECEIVER_LED` | ok | ok | re/vendor/bundle.pretty.js:73658-73685 (Fk/Ik/Lk do receptor); re/vendor/bundle.pretty.js:76309-76370 (ReceiverProtocol do EM5 PRO) |
| `GET_RECEIVER_LED` | ok | ok | re/vendor/bundle.pretty.js:73667-73676 (Ik: leitura e faixas); re/vendor/bundle.pretty.js:76354-76358 (getLighting → Fk(153)) |
| `RESET_RECEIVER_LED` | ok | ok | re/vendor/app_v4/resources/app/dist/js/80abe9f8.js (FEA_CMD_SET_RESERT = 26; reset → sendMsg([26])); re/vendor/app_v4/resources/app/dist/js/index.e985458e.js (___encodeCmd só preenche, não soma) |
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
| `GET_LED_PARAM` | ok | ok | re/vendor/bundle.pretty.js:73818-73823 (Gk/Kk/qk) |
| `header 4..6 reserved-zero` | ok | ok | re/vendor/bundle.pretty.js:38531-38542 (buildPacket preenche com zero); re/vendor/bundle.pretty.js:75940 (DPI usa 1..=3) |
| `SET_BUTTON` | ok | ok | re/vendor/bundle.pretty.js:75313 (setButton); re/vendor/bundle.pretty.js:74125-74127 ($k.fireKey) |
| `SET_BUTTON.combination` | ok | ok | re/vendor/bundle.pretty.js:74114-74118 ($k.combination, até 3) |
| `SET_BUTTON.macro` | ok | ok | re/vendor/bundle.pretty.js:74122-74124 ($k.macro) |
| `GET_ALL_BUTTONS` | ok | ok | re/vendor/bundle.pretty.js:75447-75449 (getAllButtonsRaw) |
| `RESET_ALL_KEYS` | ok | ok | re/vendor/bundle.pretty.js:75487-75506 (resetAllButtons percorre as 16); re/vendor/bundle.pretty.js:75268 (DA = [1, 0, 240, 0], o padrão do botão esquerdo) |
| `SET_DEBOUNCE` | ok | ok | re/vendor/bundle.pretty.js:75696-75699 (sendByte SET_DEBOUNCE) |
| `GET_DEBOUNCE` | ok | ok | re/vendor/bundle.pretty.js:75803-75820 (queryByte) |
| `SET_WHEEL_RELEASE_TIME` | ok | ok | re/vendor/bundle.pretty.js:75705-75707 |
| `GET_WHEEL_RELEASE_TIME` | ok | ok | re/vendor/bundle.pretty.js:75700 (queryByte 133) |
| `SET_DOWNCOUNT` | ok | ok | re/vendor/bundle.pretty.js:75768-75770 (setDownCount, 1..=255); re/vendor/bundle.pretty.js:4951-4954 (Always Fire na UI) |
| `GET_DOWNCOUNT` | ok | ok | re/vendor/bundle.pretty.js:75763 (getDownCount) |
| `SET_KEY_RESPONSE` | ok | ok | re/vendor/bundle.pretty.js:75777-75779 (1 = Extreme, 0 = Stable) |
| `GET_KEY_RESPONSE` | ok | ok | re/vendor/bundle.pretty.js:75772-75774 |
| `SET_LIFT_CUTOFF` | ok | ok | re/vendor/bundle.pretty.js:76178-76184 (set(17, e), [0,1,2]); re/vendor/bundle.pretty.js:48784-48790 (índice de liftCutoffLevels, não mm) |
| `GET_LIFT_CUTOFF` | ok | ok | re/vendor/bundle.pretty.js:76175-76177 (query(145, 'level')) |
| `SET_LINE_CORRECTION` | ok | ok | re/vendor/bundle.pretty.js:75834-75835 (sendBool) |
| `GET_LINE_CORRECTION` | ok | ok | re/vendor/bundle.pretty.js:75865-75870 (queryBool) |
| `SET_RIPPLE_CONTROL` | ok | ok | re/vendor/bundle.pretty.js:75840-75841 |
| `GET_RIPPLE_CONTROL` | ok | ok | re/vendor/bundle.pretty.js:75822-75831 |
| `SET_MOTION_SYNC` | ok | ok | re/vendor/bundle.pretty.js:76188-76190 (set(20, e?1:0)) |
| `GET_MOTION_SYNC` | ok | ok | re/vendor/bundle.pretty.js:76185-76187 |
| `SET_FPS_20000` | ok | ok | re/vendor/bundle.pretty.js:76194-76196 (set(21, e?1:0)); re/vendor/bundle.pretty.js:73750-73757 (fps20K.labelKey = mouse.em5Pro.killMode) |
| `GET_FPS_20000` | ok | ok | re/vendor/bundle.pretty.js:76191-76193 |
| `SET_ANGLE_TUNE` | ok | ok | re/vendor/bundle.pretty.js:76215-76223 (complemento de dois, ±90) |
| `GET_ANGLE_TUNE` | ok | ok | re/vendor/bundle.pretty.js:76197-76202 (query(152, 'encoded')) |
| `RESET_DPI` | ok | ok | re/vendor/bundle.pretty.js:149812-149870 (reset: resetValues, slot vazio preservado, resetCurrentDpi); re/vendor/bundle.pretty.js:73778-73784 (resetValues do EM5 PRO e resetCurrentDpi = 1) |
| `SET_SENSOR_MODE (recusa)` | ok | ok | re/vendor/bundle.pretty.js:73819-73822 (Gk/Kk sem SET_SENSOR_MODE); re/vendor/bundle.pretty.js:78486-78500 (setSensorMode do Nex, QA.SensorMode = 185) |
| `POINTER_SENSITIVITY (recusa)` | ok | ok | re/vendor/bundle.pretty.js:75660-75668 (getSensitivity/setSensitivity recusam); re/vendor/bundle.pretty.js:4899-4900 (texto da UI: multiplicador do sistema) |
| `SET_LED_PARAM / GET_LED_PARAM payload` | ok | ok | re/vendor/bundle.pretty.js:73819 (Gk.SET_LED_PARAM = 23); re/vendor/bundle.pretty.js:73822 (Kk.GET_LED_PARAM = 151); re/vendor/bundle.pretty.js:76046-76048 (getLEDProtocol() devolve null); re/vendor/index-DOA6YhL7.js (enumeração idêntica; nenhum uso) |
| `pairing handshake` | ok | ok | re/vendor/bundle.pretty.js:22398-22409 (dispatch mouseEnterPair/mouseGetPairState); re/vendor/bundle.pretty.js:78712-78747 (enterPair/getPairState do Nex Pro) |
| `dongle checksum validation` | ok | ok | re/vendor/bundle.pretty.js:38522-38540 (buildPacket/checksum); re/vendor/bundle.pretty.js:45089-45408 (máquina de estados do dongle) |

Lacunas encerradas — impossíveis com a evidência disponível:

| comando | por que não dá para implementar |
|---|---|
| `SET_SENSOR_MODE (recusa)` | Gk/Kk não têm SET_SENSOR_MODE e IA/LA/UA não definem setSensorMode (re/vendor/bundle.pretty.js:73819-73822, :75690-76230); o LP/HP só é gravado no Nex de 16 bytes, em QA.SensorMode = 185 (:78486-78500) |
| `POINTER_SENSITIVITY (recusa)` | a camada v2-real devolve 'Sensitivity not supported on Click v2 protocol' (re/vendor/bundle.pretty.js:75672-75681): é velocidade de cursor do sistema operacional, não um byte do mouse |
| `SET_LED_PARAM / GET_LED_PARAM payload` | o vendor fixa o opcode (0x17/0x97), não o payload: só a enumeração cita o comando e a própria camada v2-real devolve null em getLEDProtocol(), sem montagem de frame nem leitura de resposta em bundle nenhum |
| `pairing handshake` | a UI do vendor chama enterPair/getPairState, mas o objeto de protocolo do CH585 não define nenhum dos dois; as únicas implementações são do Nex Pro (frames de 16 bytes, comandos 5/6), outro dispositivo e outro framing |
| `dongle checksum validation` | o bundle calcula o checksum das requisições e nunca confere o das respostas: a máquina de estados do dongle filtra por canal livre e dados prontos, não por soma |

### `oemsdk-codec`

51 vetores, 40 comandos implementados, 3 lacunas declaradas.

| comando | fio | semântica | proveniência |
|---|---|---|---|
| `EncryptionData` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `DeviceOnLine` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `BatteryLevel` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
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
| `NEX_LITE LED brightness/speed` | ok | ok | crates/oemsdk-codec/fixtures/nex_lite_led_sweep.json (captura do SDK); re/vendor/yxt-mouse-sdk.pretty.js (WASM f56 @0x9520: speed+1, 5-bright) |
| `Nex LITE macro block` | ok | ok | re/vendor/yxt-mouse-sdk.pretty.js:1594-1620 (transWriteMacroKeyData/transWriteMacroDataAll); crates/oemsdk-codec/fixtures/nex_lite_macro_capture.mjs (captura do SDK); crates/oemsdk-codec/fixtures/nex_lite_macro_codes.json (código de cada ação) |
| `BUTTON` | ok | ok | re/vendor/bundle.pretty.js:77645 (writeByteMirrored) |
| `DPI.SLOT` | ok | ok | re/vendor/bundle.pretty.js:76688 (mapa QA) |
| `DPI.COLOR` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `BUTTON.action` | ok | ok | re/vendor/bundle.pretty.js:79236-79266 (buildButtonState: tipo 4 = fireKey) |
| `BUTTON.shortcut` | ok | ok | re/vendor/bundle.pretty.js:77122-77124 (shortcutKey grava r = 0, i = 0); re/vendor/bundle.pretty.js:79425 (bloco em ShortcutBase + keyNo * 32) |
| `SHORTCUT.combination` | ok | ok | re/vendor/bundle.pretty.js:78937-78953 ($j: contagem, triplas, 85 - soma); re/vendor/bundle.pretty.js:79315-79330 (modificador down, teclas down, teclas up, modificador up) |
| `BUTTONS.reset` | ok | ok | re/vendor/bundle.pretty.js:79354-79375 (resetAllButtons percorre as 12); re/vendor/bundle.pretty.js:79783 (fallback [0, 0, 0, 85]) |
| `DPI.RESET` | ok | ok | re/vendor/bundle.pretty.js:149812-149870 (resetValues, slot vazio preservado, resetCurrentDpi); re/vendor/bundle.pretty.js:73778-73784 (resetValues do EM5 PRO) |
| `LOD.index` | ok | ok | re/vendor/bundle.pretty.js:48784-48790 (liftCutoffLevels.map((mm, value))); re/vendor/bundle.pretty.js:48686 (PAW3950: [0.7, 1, 2]); re/vendor/bundle.pretty.js:78403-78410 (setLiftCutoff 0..=255) |
| `SENSOR.capabilities` | ok | ok | re/vendor/bundle.pretty.js:48630-48710 (tabela nC) |
| `ANGLE.range` | ok | ok | re/vendor/bundle.pretty.js:76215-76223 (|ângulo| > 90 recusado); re/vendor/bundle.pretty.js:78530 (complemento de dois) |
| `SENSOR_MODE.corded` | ok | ok | re/vendor/bundle.pretty.js:78486-78500 (SensorMode 0/1 apenas); re/vendor/bundle.pretty.js:4890-4894 (Corded é derivado: cabo, 20K ou ≥2000 Hz) |
| `DongleEnterPair` | ok | ok | azaek/hrtz docs/PROTOCOL.md:49-50; re/vendor/bundle.pretty.js:78712-78747 (enterPair: n[4]=2, n[7]=cid, n[15]=crc) |
| `PCDriverStatus` | ok | ok | azaek/hrtz docs/PROTOCOL.md:46; zzy6-a/ScyroxTray README.md:138 |
| `PAW3955 6-byte stage` | ok | ok | Brunovncs/compx-tray docs/protocol.md:55,72-75; azaek/hrtz docs/PROTOCOL.md:159 |
| `battery voltage (mV)` | ok | ok | Brunovncs/compx-tray docs/protocol.md:28; zzy6-a/ScyroxTray README.md:140,147-149 |
| `SetDongleRGBBar` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetDongleRGBBar` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `SetDongle3RGB` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `GetDongle3RGB` | ok | ok | re/vendor/bundle.pretty.js:76682 (enum XA) |
| `SetDongleRGBBar / GetDongleRGBBar` | ok | ok | re/vendor/bundle.pretty.js:76682 (SetDongleRGBBar = 24, GetDongleRGBBar = 25); re/vendor/bundle.pretty.js:78814-78850 (payload do par sem bar, 10 bytes) |
| `SetDongle3RGB / GetDongle3RGB` | ok | ok | re/vendor/bundle.pretty.js:76682 (SetDongle3RGB = 44, GetDongle3RGB = 45) |
| `Pointer Sensitivity (1-100, Lock X/Y)` | ok | ok | re/vendor/bundle.pretty.js:76682 (enumeração XA, sem sensibilidade); re/vendor/bundle.pretty.js:80936-80941 (getSensitivity/setSensitivity do Nex LITE) |

Lacunas encerradas — impossíveis com a evidência disponível:

| comando | por que não dá para implementar |
|---|---|
| `SetDongleRGBBar / GetDongleRGBBar` | existem só na enumeração (bytes 24/25); o par sem bar tem 10 bytes de payload, mas nada liga os dois formatos e o número de LEDs da barra não aparece no bundle |
| `SetDongle3RGB / GetDongle3RGB` | existem só na enumeração (bytes 44/45); nenhum frame, nenhum leitor, nenhuma captura |
| `Pointer Sensitivity (1-100, Lock X/Y)` | não existe opcode: XA não nomeia sensibilidade e o protocolo do Nex LITE devolve {x:50,y:50} fixo ao ler e um sucesso vazio ao gravar — o controle é multiplicador de cursor do SO |

