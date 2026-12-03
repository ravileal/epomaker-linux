# via-codec

Codec tipado do protocolo **QMK/VIA raw HID** — o que as 10 placas QMK da
EPOMAKER (Galaxy100, Split70, Split65, Luma84, Luma100, Jade75, LOOP 65,
LOOP 75, Moonshadow V2, Cybrix 16) falam no VID `0x342d`. Não abre
`/dev/hidraw*`: produz e interpreta buffers de 32 bytes, e todo layout é
conferido contra a especificação pública da VIA e contra `quantum/via.c` do QMK.

Dependências: `std` + `serde` (derives) + `thiserror`. Todos os testes rodam
offline.

## Invariantes do fio

| Item | Valor |
|---|---|
| Coleção | usage page `0xFF60`, usage `0x61` |
| Report | 32 bytes, report ID **0** |
| Buffer para o hidapi | 33 bytes (ID + payload); `Report::to_wire()` |
| Byte 0 | command ID (`0x01..=0x15`) |
| Buffer commands (`0x0E`, `0x0F`, `0x12`, `0x13`) | offset `u16` BE, size, **28 bytes** de dados |
| Resposta | é o request ecoado com os campos sobrescritos |
| Comando desconhecido | byte 0 volta como `0xFF` (`Response::Unhandled`) |
| Versão mínima aceita | protocolo `0x0009` |

O eco é o que permite casar resposta com request sem número de sequência — o
protocolo não tem none. Write commands devolvem o buffer intacto
(`Response::Echo`), o que dá de graça a confirmação `verify_echo`.

## Comandos

| ID | Nome | Request (após o byte 0) | Resposta |
|---|---|---|---|
| `01` | GET_PROTOCOL_VERSION | vazio | `01 hi lo` |
| `02` | GET_KEYBOARD_VALUE | `value_id [index]` | `02 value_id dados` |
| `03` | SET_KEYBOARD_VALUE | `value_id dados` | eco |
| `04` | DYNAMIC_KEYMAP_GET_KEYCODE | `layer row col` | `04 layer row col hi lo` |
| `05` | DYNAMIC_KEYMAP_SET_KEYCODE | `layer row col hi lo` | eco |
| `06` | DYNAMIC_KEYMAP_RESET | vazio | eco |
| `07` | CUSTOM_SET | `channel value_id dados…` (≤29) | eco |
| `08` | CUSTOM_GET | `channel value_id` | `08 channel value_id dados…` |
| `09` | CUSTOM_SAVE | `channel` | eco |
| `0A` | EEPROM_RESET | vazio | eco |
| `0B` | BOOTLOADER_JUMP | vazio | eco (a placa reinicia) |
| `0C` | MACRO_GET_COUNT | vazio | `0C count` |
| `0D` | MACRO_GET_BUFFER_SIZE | vazio | `0D hi lo` |
| `0E` | MACRO_GET_BUFFER | `off_hi off_lo size` | `0E off_hi off_lo size dados` |
| `0F` | MACRO_SET_BUFFER | `off_hi off_lo size dados` | eco |
| `10` | MACRO_RESET | vazio | eco |
| `11` | GET_LAYER_COUNT | vazio | `11 count` |
| `12` | DYNAMIC_KEYMAP_GET_BUFFER | `off_hi off_lo size` | `12 off_hi off_lo size dados` |
| `13` | DYNAMIC_KEYMAP_SET_BUFFER | `off_hi off_lo size dados` | eco |
| `14` | DYNAMIC_KEYMAP_GET_ENCODER | `layer idx dir` | `14 layer idx dir hi lo` |
| `15` | DYNAMIC_KEYMAP_SET_ENCODER | `layer idx dir hi lo` | eco |

`size` nunca passa de 28. `dir` é `1` para horário. Keycodes viajam big-endian no
report e ficam little-endian no buffer do keymap (`Keycode::to_buffer`).

### Valores de teclado (`0x02` / `0x03`)

| ID | Enum | Leitura | Escrita | Conteúdo |
|---|---|---|---|---|
| `01` | `Uptime` | sim | não | `u32` BE, ms desde o boot |
| `02` | `LayoutOptions` | sim | sim | `u32` BE, bitfield do layout |
| `03` | `SwitchMatrixState` | sim | não | `index` = primeira linha; 28 B de linhas |
| `04` | `FirmwareVersion` | sim | não | `u32` BE, `VIA_FIRMWARE_VERSION` |
| `05` | `DeviceIndication` | não | sim | 1 byte; firmware responde `0xFF` ao GET |
| `06` | `KeycodesVersion` | sim | não | `u32` BE, BCD do QMK |

Matriz: cada linha ocupa `ceil(cols/8)` bytes, byte mais significativo primeiro;
a página traz `28 / row_bytes` linhas inteiras (`Response::matrix_rows(cols)`).

## Transferência em bloco

Não existe "leia o keymap inteiro" nem "qual o tamanho do keymap": o tamanho sai
da definição (`layers × rows × cols × 2`) e a contagem de layers vem de
`GET_LAYER_COUNT`. `Plan` faz a conta e valida cada resposta pelo offset/size
ecoados.

```rust
use via_codec::{Geometry, Plan};

let geometry = Geometry::new(4, 6, 17).unwrap(); // 100 teclas, 4 layers
let plan = Plan::keymap(&geometry).unwrap();     // 816 bytes
assert_eq!(plan.chunk_count(), 30);              // 29 × 28 + 4
assert_eq!(*plan.chunks().last().unwrap(), via_codec::Chunk { offset: 812, len: 4 });

// read_requests() -> GET_BUFFER(offset, len); write_requests(&blob) -> SET_BUFFER
// assemble(&replies) -> Vec<u8>, erro se algum offset/size não bater
```

Casos de borda cobertos: zero layers (plano vazio, nenhum request), 32 layers
(o teto do QMK, 8192 bytes → 293 chunks, último com 16), último chunk parcial,
buffer no limite do offset de 16 bits (65535) e recusa acima disso.

`Plan::macro_buffer(size)` roda a mesma máquina para o buffer de macros, cujo
tamanho **pode** ser consultado (`0x0D`).

## Uso

```rust
use via_codec::{Keycode, Request, Response, Simulator, Geometry};

let mut kb = Simulator::new(Geometry::new(1, 1, 3).unwrap()); // dry run, sem USB
let reply = kb.handle_request(&Request::set_keycode(0, 0, 0, Keycode(0x0004))).unwrap();
assert_eq!(
    Response::decode(&reply).unwrap().verify_echo(&Request::set_keycode(0, 0, 0, Keycode(0x0004)).encode().unwrap()),
    Ok(())
);
```

Para hardware de verdade, `Report::to_wire()` é o buffer de 33 bytes que o
`send_feature_report` espera e `Report::from_wire()` aceita o retorno de 32 ou 33
bytes — o transporte não está nesta crate de propósito.

## Testes

```bash
cargo test --offline
```

83 testes: layouts byte a byte de cada comando, round-trip encode/decode de todo
variante, limites (31/29/28 bytes, chunk de 29 rejeitado), matriz de 17 colunas,
zero/32 layers, plano completo ida-e-volta contra o `Simulator`, contagem errada
de respostas, offset trocado e resposta `Unhandled` no meio de um plano.

## O que não está coberto

- **Vial** (`0xFE`/`0xFF`, keymap próprio, tap dance, combo): outro protocolo,
  não é o que estas 10 placas usam.
- **Canais de iluminação da VIA** (`1..=5`): só os IDs de canal são
  constantes; os `value_id` pertencem aos módulos `via_qmk_*` do firmware e
  variam por placa.
- **Bytecode de macro**: a crate move o buffer (0x0E/0x0F), não interpreta o
  conteúdo.
- **Geometria de layout (KLE)**: o desenho das teclas não é interpretado; de
  `layouts.keymap` só se aproveita o `"r,c"` de cada entrada (e o `eN` do
  encoder), que é o que a matriz usa. `via_json` lê e grava a definição, com
  versão de formato e validação de campo obrigatório.
- **Tabela de keycodes**: `Keycode` é um `u16` com apenas `KC_NO`/`KC_TRNS`
  nomeados.
- **Transporte HID e tempo**: quem chama decide quantos ms esperar e como
  reabrir o dispositivo depois de `BOOTLOADER_JUMP`.
- **Split keyboard**: não há tratamento de master/slave; o firmware responde
  como uma unidade só.
- **`VIA_INSECURE`**: com essa flag o firmware devolve o estado real da matriz;
  sem ela a leitura vem zerada, e a crate não tenta adivinhar.

## Referências

- Especificação VIA: <https://www.caniusevia.com/docs/specification>
- Firmware de referência: `quantum/via.c` e `quantum/via.h` em
  <https://github.com/qmk/qmk_firmware>
- Implementação host: <https://github.com/the-via/app>
