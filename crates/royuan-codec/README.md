# royuan-codec

Codec tipado do protocolo HID da ROYUAN (容园), usado pelas placas EPOMAKER das
famílias **yc500** e **gen2**. Transforma o formato documentado em
encoders/decoders com tipos, sem tocar em hardware: nada aqui abre
`/dev/hidraw*`, e todo pacote produzido é comparado byte a byte com uma fixture
tirada do documento público ou do JS do fornecedor.

Dependências: `std` + `serde`/`serde_json`/`thiserror`. Testes rodam offline.

## Invariantes do fio

- Feature report de **64 bytes**, report ID **0**. Comando é um frame de 9 bytes
  preenchido com zeros; bytes 9..63 sempre zero.
- Checksum `0xFF - (soma & 0xFF)`: **byte 7** em comando de app, **byte 8** em
  `SET_LEDPARAM`/`SET_SLEDPARAM`.
- Família nunca é inferida de VID/PID: todo encoder recebe `Family` explícito,
  porque os opcodes colidem (yc500 `SET_KEYMATRIX` 0x09 = gen2 `SET_KBOPTION`).

## Módulos

| Arquivo | Conteúdo |
|---|---|
| `src/frame.rs` | report de 64 B, checksum Bit7/Bit8, `seal`/`verify` |
| `src/opcodes.rs` | `Family`, tabela de opcodes das duas famílias, `Os`, `RelayTarget` |
| `src/keymap.rs` | slot de 4 bytes, camada de 512 B, página bulk, escrita de slot único |
| `src/led.rs` | `SET/GET_LEDPARAM`, inversão de speed, quirk do branco, `SLEDPARAM` |
| `src/macro_blob.rs` | blob de macro (u16 repeat + eventos/delays) e páginas de 56 B |
| `src/receiver.rs` | frame de status do receptor 2.4 GHz e pedidos de relay |
| `src/json.rs` | camada em JSON (diff/backup fora do dispositivo) |

## Comandos implementados

| Comando | yc500 | gen2 | Forma do pacote | API |
|---|---|---|---|---|
| keymap bulk, base | `0x09` | `0x0A` | yc500 `[profile,0xF8,1,page]` + 56 B, 9 páginas, commit na página 8; gen2 `[profile,0xFF,page,len,last,os]` + 56 B, 10 páginas | `KeymapPage`, `encode_layer` |
| keymap bulk, Fn | `0x10` | `0x10` | mesma forma da linha acima | `KeymapPage` com `LayerKind::Fn` |
| keymap slot único | `0x13` base / `0x15` Fn | — | `[profile,slot]` + valor em 8..12 | `encode_single_slot_yc500` |
| keymap slot único | — | `0x0A` | `[profile,slot,0,0,apply,os]` + valor em 8..12 | `encode_single_slot_gen2` |
| slot de 4 bytes | — | — | tags `0x00/0x01/0x03/0x09/0x0A`, zero = transparente/morto | `KeySlot::encode/decode/meaning` |
| LEDPARAM set | `0x07` | `0x07` | `[op,mode,speed,bright,(opt<<4)\|flags,R,G,B,ck8]` | `LedParam::encode_set` |
| LEDPARAM get | `0x87` | `0x87` | mesmo layout, speed invertido na volta | `LedParam::decode` |
| SLEDPARAM | `0x08`/`0x88` | `0x08`/`0x88` | layout igual, **speed não invertido** | `encode_sledparam`, `decode_sledparam` |
| macro (escrita) | `0x16` | `0x0B` | `[slot,page,len,last,0,0]` + 56 B, 5 páginas por slot de 256 B | `MacroPage`, `macro_pages`, `pages_for_macro` |
| macro (blob) | — | — | u16 repeat + eventos/delays + zeros | `Macro::encode/decode` |
| keymap leitura | `0x89`* | `0x8A` | `8a <perfil> ff <página> <son> 00 00 ck` + 56 B, 8 páginas de 64 B | `keymap_page_frame`, `keymap_read_sequence`, `MatrixPage`, `join_matrix` |
| Fn leitura | `0x90` | `0x90` | yc500 `[perfil,página]`; gen2 `[os,perfil,0xFF,página]`, 8 páginas | `fn_layer::encode_fn_page`, `FnLayer` |
| macro leitura | `0x8B` | `0x8B` | `[slot,página]`, 4 páginas de 64 B, terminador de 4 zeros | `encode_macro_read`, `join_macro_pages` |
| perfil | `0x05`/`0x85` | `0x04`/`0x84` | `[perfil]`; resposta traz o perfil em 1 | `encode_set_profile`, `decode_profile` |
| debounce | `0x11`/`0x91` | `0x06`/`0x86` | yc500 `[0,valor]` (valor em 2); gen2 `[valor]` (em 1) | `encode_set_debounce`, `decode_debounce` |
| opções de teclado | — | `0x09`/`0x89` | `[os,fn,anti,rt/25,wasd]`; yc500 não tem corpo no vendor | `encode_set_kboption`, `KbOption::decode` |
| sono | `0x12`/`0x92` | `0x11`/`0x91` | quatro LE16 em 8..16, fora do checksum de 0..6 | `encode_set_sleeptime`, `SleepTime::decode` |
| taxa de report | — | `0x03`/`0x83` | `[0,índice]`; só gen2 tem o par | `encode_set_report_rate`, `decode_report_rate` |
| auto-OS | `0x17`/`0x97` | `0x17`/`0x97` | `[0\|1]`; a resposta devolve `1` quando ligado | `encode_set_auto_os`, `decode_auto_os` |
| revisão | `0x80` | `0x80` | nu; resposta LE16 em 1..3 (zero = sem resposta) | `encode_revision`, `decode_revision` |
| reset de fábrica | `0x02` | `0x01` | só o opcode; **destrutivo** | `encode_reset` |
| identidade | `0x8F` | `0x8F` | nu; resposta `8f 59 0d 00 00 00 00 09 04` (deviceID LE32 em 1..4) | `read::encode_device_info`, `DeviceInfo::decode` |
| status do receptor | `0xF7` | — | papéis de byte 0..8 | `ReceiverStatus::decode` |
| selecionar alvo / liberar | `0xF6`/`0xFC` | — | `[0xF6,10\|5\|13]`, `[0xFC]` | `receiver::select_target`, `release` |

Duas inversões de speed: host 0..4 vira **1..5** em yc500 (`5 - host`) e **0..4**
em gen2 (`4 - host`). O branco `0xFFFFFF` vai como `0xFAFAFA` e volta como branco.

## Fixtures

Cada string abaixo está fixada num teste; nenhuma é calculada dentro do teste.

| Fixture | Origem |
|---|---|
| `09 02 f8 01 00 00 00 fb` + 56 B | `_setKeyConfig` em `dist/js/a44a7b2b.js`; `docs/PROTOCOL.md` §Keymap |
| `0a 02 ff 03 38 00 00 b9` + 56 B | `_setKeyConfig` em `dist/js/1ce4de03.js`; §Keymap gen2 |
| `13 01 0a 00 00 00 00 e1` + valor | §Keymap yc500 (slot único) |
| `0a 01 0a 00 00 01 00 e9` + valor | §Keymap gen2 + `configToMatrix` do fornecedor |
| `07 01 05 04 07 fa fa fa f9` | §Lighting + `setLightSetting` (`MAXSPEED - speed`, quirk do branco) |
| `07 01 04 04 07 fa fa fa fa` | idem, ramo gen2 (`MAXSPEED=4`) |
| `16 03 00 38 00 00 00 ae` | `_setMacro` (yc500) / `buildMacroCommand` |
| `0b 00 01 38 00 00 00 bb` | idem, opcode gen2 |
| `01 00 04 8a 04 0a 00 00` | §Macros + `convertActionsToRawData` |
| `00 5c 00 01 01 01 01 00 00` | `docs/RE-MAP.md` §3 (`epomaker status` no dongle desta máquina) |
| `f7 … 08`, `f6 0a … ff`, `fc … 03` | §Transport (receiver) |

## O que NÃO está implementado

- `USERPIC` (`0x0C`/`0x8C`), OLED/TFT, GIF, eixo magnético, flash/bootloader.
- `SET_KBOPTION`/`GET_KBOPTION` no yc500: a base do fornecedor devolve
  `setKBOption = async t => !1` e um `getKBOption` vazio
  (`ycbase_f756a515.pretty.js:319-320`) — não há corpo para transcrever.
- `GET_SKU` (`0xD0`) e `GET_FEATURE_LIST` (`0xE6`) têm encoder no módulo `read`,
  mas ficam fora do catálogo do relatório porque nenhuma captura os exercita.
- Inversão por placa do nibble de flags (7/8), faixas de brilho e lista de modos
  por modelo — `LedFlags::Other` carrega o valor cru, a tabela é dado, não código.
- Layout físico (qual slot é qual tecla), perfis por camada, sub-camadas.
- Transporte HID, relay, timeouts e cadência de upload.
- Divergência conhecida: o módulo gen2 de Fn do fornecedor emite
  `[profile,0,0xFF,page,len,last]` (sentinela no byte 3, sem `os`), enquanto o
  documento lista `[profile,0xFF,page,len,last,os]`. As duas formas existem:
  `KeymapPage` segue o documento, `encode_gen2_fn_page_vendor` nomeia a do
  fornecedor.
- Checagem de checksum em resposta de GET não é feita por padrão (só `verify`
  explícito), porque o formato de resposta varia entre placa e firmware.

Cross-check com `wsclx/ak820pro-modder`: é Sonix SN32F299 em `0C45:8009/800A`,
usage pages `0xFF68`/`0xFF67`/`0xFF13` — não compartilha opcode, página de uso
nem formato de frame com ROYUAN `3151`/`0xFFFF:2`, então não serviu de fixture.

## Rodar

```bash
cd re/impl/royuan
cargo test --offline
```

71 testes: tabelas de opcode e colisões, slot model e camada, páginas bulk das
duas famílias, slot único, LEDPARAM/SLEDPARAM, macro, status de receptor e
framing/checksum.
