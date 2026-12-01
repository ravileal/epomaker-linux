# ruilianwei-codec

Codec Rust do protocolo **睿联威 (Ruilianwei / RLW)** — a pilha usada pelos
EPOMAKER **HE60 Lite** e **HE30 PRO** (VID `0x2E3C`, usage page `0xFF1B`,
usage 145, report ID 1).

Derivado por análise estática do bundle do vendor (`re/vendor/bundle.pretty.js`)
e do SDK que ele carrega por `import()` dinâmico, recuperado em
`re/vendor/hid-manager.pretty.js` — é dele que saem o keymap, a iluminação, a
troca de perfil e a montagem do report HID. Nenhum dispositivo foi aberto, nada
foi executado do vendor, e nenhum byte foi inventado para preencher lacuna.

- Documento do protocolo, com tabela de evidência linha a linha:
  [`PROTOCOL.md`](PROTOCOL.md)
- 36 comandos estabelecidos, 116 testes, zero dependências.

## Como usar

```rust
use ruilianwei_codec::macro_slot::{MacroSlot, MacroStep};
use ruilianwei_codec::{LoopbackTransport, Transport};

let mut link = LoopbackTransport::new(); // troque pelo seu impl de hidraw
let slot = MacroSlot {
    macro_index: 0,
    play_mode: 1,
    loop_count: 2,
    steps: vec![
        MacroStep { code: 4, step_type: 0, state: 1, interval: 10 },
        MacroStep { code: 5, step_type: 0, state: 0, interval: 0 },
    ],
};

for packet in slot.write_packets(0).unwrap() {
    link.send(&packet).unwrap(); // envia 64 bytes: report ID 1 + 63
}
```

Keymap segue a mesma ideia, e a menor unidade de escrita é a página de 14
teclas — trocar uma tecla não precisa reescrever as outras 131:

```rust
use ruilianwei_codec::keymap::{KeyLayer, KeyMapping, Layer};

let mut layer = KeyLayer::new(Layer::Default);
layer.set(0, KeyMapping::keyboard(0x04)).unwrap();          // A
let page = layer.set_slot_packet(0, KeyMapping::keyboard(0x05)).unwrap();
link.send(&page).unwrap();                                  // 1 página de 56 bytes
```

O crate não abre nada. Quem fala com o kernel implementa `Transport`
(`send_feature_report` + `read_feature_report`); `LoopbackTransport` existe para
teste e para inspecionar tráfego. O SDK do vendor usa `sendReport(1, ...)`
(output report, ID como argumento); o trait mantém o nome de feature report
porque o caminho no `hidraw` é decisão de quem implementa.

## Implementado

| Módulo | Comando | O quê |
|---|---|---|
| `frame` | — | pacote de 63 bytes, cabeçalho de 5 bytes, `Response`, `to_feature_report()` |
| `fn_lock` | `0x0E` | bitmap de teclas bloqueadas na camada Fn (22 colunas × 6 linhas) |
| `settings` | `0x14` | reset de fábrica, Win Lock (4 travas + modo 6 teclas) |
| `keymap` | `0x18` | 2 camadas × 132 teclas de 4 bytes; leitura em 14 teclas/página, escrita em 10 páginas de 56, escrita de tecla única sem apagar vizinhas |
| `macro_slot` | `0x19` | 10 slots de 256 bytes; leitura/escrita em 5 páginas de 58, exclusão, remontagem |
| `trigger` | `0x21 [4]=0x18` | config global de curso, leitura por tecla, escrita em lote, reset, calibração, travel test |
| `report_rate` | `0x21 [4]=1/0` | 1000/500/250/125 Hz pelo divisor 1/2/4/8 |
| `profile` | `0x21 [5]=0x11/0x12` | perfil ativo (até 4 no HE30 PRO, 1 no HE60 Lite), resposta por notificação |
| `advanced_key` | `0x22` | 40 slots: DKS, MT, TGL, RS, com a troca de bytes de mouse |
| `adc` | `0x23` | abrir/fechar stream e decodificar 22 canais por linha |
| `socd` | `0x24` | 20 slots (2 páginas de 10), power on/off |
| `shaft` | `0x25` | lista de eixos suportados e tabela de 132 bytes por tecla |
| `lighting` | `0x02/0x07/0x08/0x09/0x0A` | efeito com cor (frente/fundo, brilho, velocidade, direção), listas de efeitos das duas luzes, camada custom de 132 teclas em 8 páginas de 54 |
| `transport` | — | trait `Transport`, `LoopbackTransport`, `strip_report_id` |
| `device` | — | os 4 modelos, VID/PID, filtro HID, `deviceIds` dos perfis |

Constantes com o nome do vendor: `SUB_READ = 0x80`, `SUB_DELETE = 3`,
`SUB_CONFIG/SUB_KEY/SUB_RESET/SUB_CALIBRATION/SUB_SAVE_CALIBRATION`,
`SUB_TRAVEL_START/SUB_TRAVEL_STOP`, `SUB_POWER_READ/SUB_POWER_WRITE`,
`PLAY_MODE_ONCE/COUNT/ALWAYS/RELEASE`, `CODE1_ADVANCED_KEY/MACRO/COMBINATION`,
`EMPTY_SLOT = [7,255,255,255]`, `MATRIX_COLS = 22`, `LAYER_DEFAULT/LAYER_FN`,
`KEYS = 132`, `PAGES = 10`, `CUSTOM_PAGES = 8`, `SUB_QUERY/SUB_SET`.

## Documentado e implementado

A identificação tem encoder e decodificador em `src/identify.rs`, com o pacote
documentado byte a byte em `PROTOCOL.md` §3.15:

| Item | API | Onde está documentado |
|---|---|---|
| `0x0D` `initProduct` | `identify::init_product_request`, `ProductInfo::decode` | PROTOCOL.md §3.15; `hid-manager.pretty.js:1314-1340` |
| `0x01` `initSupport` | `identify::init_support_request`, `SupportMap::decode` | PROTOCOL.md §3.15; `hid-manager.pretty.js:1341-1410` |

Os **dados** estáticos continuam no crate como constantes
(`PROFILE_DEVICE_IDS`, `VENDOR_ID`, `MATRIX_STRIDE`, `PROTOCOL_VERSION`).

## Não foi possível estabelecer (não inventado)

1. **Caminho HID no Linux.** O SDK usa `sendReport(1, 63 bytes)` (output report,
   ID separado); se o firmware aceita feature report pelo `hidraw` só se confirma
   em hardware. O trait `Transport` mantém o nome `send_feature_report` de
   propósito — quem implementa escolhe o ioctl.
2. **Significado dos bits 6-7 do bitmap de Fn lock.** O vendor apenas rejeita
   respostas com esses bits ligados.
3. **Bytes `[16]`, `[17]`, `[19..63]` do pacote `0x14`.** Nunca escritos no JS;
   só 12-15 e 18 têm dono conhecido.
4. **Semântica dos modelos de SOCD** além do mapa de tradução (`dR`/`fR`).
5. **Dois bytes antes de `maxSpeed`/`maxBrightness` na lista de efeitos.** O SDK
   os descarta sem ler.
6. **Campos da string de `0x0D` além do índice 5 (versão).** O app guarda o
   resto sem interpretar.
7. **Papel do `iot_manager_rs.exe` / `common_hid_rs.exe`.** `strings` nos seis
   binários não trouxe nenhuma ocorrência de RLW, `0x2e3c` ou 睿联威 — o caminho
   RLW é 100% renderer + SDK JS.

## Testes

```
cargo test
```

116 testes: fixtures de bytes exatos tirados do vendor (requisição de `0x0E`,
slot de macro, bloco de trigger de 31 bytes, páginas de SOCD/eixos, Win Lock,
páginas de keymap e de camada custom de luz), round-trips de ida e volta,
fronteiras de paginação (primeira página cheia e última parcial) e recusa de
`matrixIndex` fora da matriz.

## Nota de método

Os números de linha citados em `[JS]` são de `re/vendor/bundle.pretty.js`
(versão beautified de 153.100 linhas); os `[SDK]` são de
`re/vendor/hid-manager.pretty.js` (4.635 linhas, o `hid-manager.min-CQ5mLc9W.js`
recuperado do hub). As classes do vendor no bundle aparecem minificadas como
`UL` (macro), `YL` (magnetic axis), `mR` (teclas avançadas), `bR` (keymap),
`ER` (LED), `AR` (report rate), `jR`/`IR` (opções), `LR` (device info),
`FL`/`NL` (config e perfis), `WR` (a classe que orquestra) e `KR` (a conexão que
instancia o SDK).
