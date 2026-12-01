# Fontes — URLs, commits e licenças

Tudo abaixo foi baixado em 2026-12-01 e está em `src/` no commit indicado.
Nenhum código foi copiado para o repositório: só fatos de protocolo (opcode,
offset, checksum). Onde a licença é copyleft, a citação é descritiva.

| Repositório | Commit | Licença | Arquivos em `src/` | Uso |
|---|---|---|---|---|
| `wsclx/ak820pro-modder` | `55a2ca250e7f7918e09eee506d54ef0d84fc66ff` | MIT | `ak820-PROTOCOL.md`, `ak820-MACOS-800A.md`, `ak820-HANDOFF.md`, `ak820-PER-KEY-RGB.md`, `ak820-board-scan.md`, `ak820-keymap.rs` | família B / 0xFF13, keymap, ISO |
| `parsiya/f108-pro` | `f7782b02e254490d9c4ae063a8c27cae38be226f` | MIT | `f108-hid-protocol.md`, `f108-key-map.md`, `f108-device-info.md`, `f108-macro-protocol.md` | 2.4 GHz, tabela de teclas, write-only |
| `gha-projects/ak820-mac` | `abd46c441039ec41fd485a60011966237e75bb84` | MIT | `gha-PROTOCOL.md`, `gha-receptor-24g.md`, `gha-teclas.md` | receptor 0xFDFD, key_index |
| `dniminenn/sharkfin` | `27f928c93e3d4703e60f59792c6541b3c96ce558` | GPL-3.0 | `sharkfin-PROTOCOL.md`, `sharkfin-keymap-evidence.json` | colisão 0x17/0x97 (Royuan) |
| `alexandrewillame/shark-deck` | `a5d1775b60eaf8293254b98e6040389ae5aa18f6` | (repo) | `sd-keyboard-compx.md`, `sd-mouse-gearhub.md`, `sd-receiver-relay.md` | eco de checksum na resposta (b7) |
| `azaek/hrtz` | `a661671697267e0b9410520bb3229b0615223bc6` | AGPL-3.0 | `hrtz-PROTOCOL.md` | Compx: cmds 2/4/5/6, mV, 3955 |
| `Brunovncs/compx-tray` | `a48082401a3a958f818ed2692baab1a91ea5485e` | MIT | `compx-tray-protocol.md` | Compx: tabela de comandos, 3955 |
| `zzy6-a/ScyroxTray` | `0378a346b06e2e64a386d33d6f5f55bbfbfc8818` | — | `scyrox-README.md` | PCDriverStatus, capturas de bateria |
| `OpenMouse-Project/mouse-protocol` | `088b7dd644663602c53ca92027bb995fb3e65d79` | AGPL-3.0 | `om-gearhub-index.ts`, `om-gearhub-hid.ts`, `om-atk-hid.ts` | enquadramentos, relay |
| `CalcProgrammer1/OpenRGB` | `252dbed47ffdca6e8d47eec5800e28180091f09b` | GPL-2.0-or-later | `openrgb-EpomakerController.{cpp,h}`, `openrgb-RoyuanKeyboardController.{cpp,h}`, `openrgb-RoyuanDetect.cpp` | escopo do que o OpenRGB cobre |
| `echtzeit-solutions/monsgeek-akko-linux` | `2ad20dc5e0e059aaab37758eef8e9e069712d47a` | — | `monsgeek-PROTOCOL.md` | 0x3151 teclado, 0x17 = AUTOOS |
| `Aiacos/ajazz-control-center` | `03a29f7a90dd32057ca7cd0d6e6fa8f13d5400f3` | — | `aj-aj_series_vendor.md`, `aj-aj_series_opcode_table.md` | 0x3151, FEA_CMD, pareamento pendente |

## URLs canônicas (raw, com o commit no caminho)

```
https://raw.githubusercontent.com/wsclx/ak820pro-modder/55a2ca250e7f7918e09eee506d54ef0d84fc66ff/docs/MACOS-800A.md
https://raw.githubusercontent.com/wsclx/ak820pro-modder/55a2ca250e7f7918e09eee506d54ef0d84fc66ff/docs/PROTOCOL.md
https://raw.githubusercontent.com/parsiya/f108-pro/f7782b02e254490d9c4ae063a8c27cae38be226f/ai-docs/hid-protocol.md
https://raw.githubusercontent.com/parsiya/f108-pro/f7782b02e254490d9c4ae063a8c27cae38be226f/ai-docs/key-map.md
https://raw.githubusercontent.com/parsiya/f108-pro/f7782b02e254490d9c4ae063a8c27cae38be226f/ai-docs/macro-protocol.md
https://raw.githubusercontent.com/gha-projects/ak820-mac/abd46c441039ec41fd485a60011966237e75bb84/docs/PROTOCOL.md
https://raw.githubusercontent.com/gha-projects/ak820-mac/abd46c441039ec41fd485a60011966237e75bb84/docs/receptor-24g.md
https://raw.githubusercontent.com/azaek/hrtz/a661671697267e0b9410520bb3229b0615223bc6/docs/PROTOCOL.md
https://raw.githubusercontent.com/Brunovncs/compx-tray/a48082401a3a958f818ed2692baab1a91ea5485e/docs/protocol.md
https://raw.githubusercontent.com/zzy6-a/ScyroxTray/0378a346b06e2e64a386d33d6f5f55bbfbfc8818/README.md
https://raw.githubusercontent.com/alexandrewillame/shark-deck/a5d1775b60eaf8293254b98e6040389ae5aa18f6/docs/protocol/mouse-gearhub.md
https://raw.githubusercontent.com/dniminenn/sharkfin/27f928c93e3d4703e60f59792c6541b3c96ce558/docs/PROTOCOL.md
```

## Verificações negativas (o que NÃO existe)

- `qmk_firmware` @ master: `platforms/chibios` não tem vendor WCH; `drivers/`
  não tem nada de CH58x. Suporte CH58x é port externo (`O-H-M2/qmk_port_ch582`,
  CH582M) e é firmware, não protocolo de host. Pedido nativo
  (`qmk_firmware#23837`) fechado como `not planned`.
- OpenRGB @ `252dbed`: não há `Controllers/SonixKeyboardController`; existe
  `SinowealthController` (0x258A) e `RoyuanKeyboardController/EpomakerController`
  (só TH80 Pro, `0x3151:4010/4011`, `SET_LED_PARAMS 0x07`).
- `SignalRGB/plugins`: HTTP 404 (repositório oficial não é público).
- `re/vendor`, `re/analysis/he65v2/web/_src`: nenhum PDF de fornecedor; o único
  descritor HID em disco é o da HE65 V2 (20 bytes, `docs/RE-MAP.md` §5.7).
