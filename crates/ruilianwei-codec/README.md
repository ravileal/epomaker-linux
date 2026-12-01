# ruilianwei-codec

Codec Rust do protocolo **睿联威 (Ruilianwei / RLW)** — a pilha usada pelos
EPOMAKER **HE60 Lite** e **HE30 PRO** (VID `0x2E3C`, usage page `0xFF1B`,
usage 145, report ID 1).

Derivado exclusivamente por análise estática do bundle do vendor
(`re/vendor/bundle.pretty.js`). Nenhum dispositivo foi aberto, nada foi
executado do vendor, e nenhum byte foi inventado para preencher lacuna.

- Documento do protocolo, com tabela de evidência linha a linha:
  [`PROTOCOL.md`](PROTOCOL.md)
- 28 comandos estabelecidos, 79 testes, zero dependências.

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

O crate não abre nada. Quem fala com o kernel implementa `Transport`
(`send_feature_report` + `read_feature_report`); `LoopbackTransport` existe para
teste e para inspecionar tráfego.

## Implementado

| Módulo | Comando | O quê |
|---|---|---|
| `frame` | — | pacote de 63 bytes, cabeçalho de 5 bytes, `Response`, `to_feature_report()` |
| `fn_lock` | `0x0E` | bitmap de teclas bloqueadas na camada Fn (22 colunas × 6 linhas) |
| `settings` | `0x14` | reset de fábrica, Win Lock (4 travas + modo 6 teclas) |
| `macro_slot` | `0x19` | 10 slots de 256 bytes; leitura/escrita em 5 páginas de 58, exclusão, remontagem |
| `trigger` | `0x21 [4]=0x18` | config global de curso, leitura por tecla, escrita em lote, reset, calibração, travel test |
| `report_rate` | `0x21 [4]=1/0` | 1000/500/250/125 Hz pelo divisor 1/2/4/8 |
| `advanced_key` | `0x22` | 40 slots: DKS, MT, TGL, RS, com a troca de bytes de mouse |
| `adc` | `0x23` | abrir/fechar stream e decodificar 22 canais por linha |
| `socd` | `0x24` | 20 slots (2 páginas de 10), power on/off |
| `shaft` | `0x25` | lista de eixos suportados e tabela de 132 bytes por tecla |
| `transport` | — | trait `Transport`, `LoopbackTransport`, `strip_report_id` |
| `device` | — | os 4 modelos, VID/PID, filtro HID, `deviceIds` dos perfis |

Constantes com o nome do vendor: `SUB_READ = 0x80`, `SUB_DELETE = 3`,
`SUB_CONFIG/SUB_KEY/SUB_RESET/SUB_CALIBRATION/SUB_SAVE_CALIBRATION`,
`SUB_TRAVEL_START/SUB_TRAVEL_STOP`, `SUB_POWER_READ/SUB_POWER_WRITE`,
`PLAY_MODE_ONCE/COUNT/ALWAYS/RELEASE`, `CODE1_ADVANCED_KEY/MACRO/COMBINATION`,
`EMPTY_SLOT = [7,255,255,255]`, `MATRIX_COLS = 22`.

## Documentado, mas não implementado

Estes aparecem em `PROTOCOL.md` com evidência, mas o crate não os expõe porque o
formato do pacote **não existe** no material disponível — só a chamada de alto
nível do SDK:

| Item | Por que ficou de fora | Onde está documentado |
|---|---|---|
| Leitura/escrita de keymap e camada Fn | `getLayoutKey(layer)` / `setKey(lista, layer, {all})` são do SDK; nenhum byte no JS | PROTOCOL.md §4 |
| Iluminação (efeito, cor, brilho, 2 camadas custom de 132 teclas) | `getLighting` / `setLighting` / `initCustomLightValue` / `setCustomLighting` são do SDK | PROTOCOL.md §4 |
| Troca de perfil (HE30 tem 4) | `setProfileIndex(deviceId)` é do SDK | PROTOCOL.md §3.10 |
| Identificação / versão de firmware | `initData()` do SDK; o app lê `infos[5]` | PROTOCOL.md §4 |

Os **dados** dessas áreas estão no crate como constantes quando são estáticos
(`PROFILE_DEVICE_IDS`, `VENDOR_ID`, `MATRIX_STRIDE`, `PROTOCOL_VERSION`) — o que
falta é o pacote.

## Não foi possível estabelecer (não inventado)

1. **Checksum.** Nenhuma soma/XOR/CRC no caminho RLW. O `255 - (sum & 0xFF)` que
   outras pilhas do mesmo app usam (linhas 70037, 70538, 73662 do bundle) **não**
   aparece aqui. Se o firmware exigir checksum, ele é aplicado dentro do SDK.
2. **Tamanho real do report.** O vendor só declara `reportId: 1` e escreve
   `Uint8Array(63)`. A conta "63 + report ID = 64" é [INFERIDO]; o comprimento
   verdadeiro vem do report descriptor em runtime.
3. **Comando de identificação.** Não existe: nem versão, nem nome, nem número de
   série sai por pacote neste bundle. `0x0E` é o único comando cuja resposta é
   interpretada byte a byte no JS.
4. **Significado dos bits 6-7 do bitmap de Fn lock.** O vendor apenas rejeita
   respostas com esses bits ligados.
5. **Bytes `[16]`, `[17]`, `[19..63]` do pacote `0x14`.** Nunca escritos no JS;
   só 12-15 e 18 têm dono conhecido.
6. **Semântica dos modelos de SOCD** além do mapa de tradução (`dR`/`fR`).
7. **Papel do `iot_manager_rs.exe` / `common_hid_rs.exe`.** `strings` nos seis
   binários não trouxe nenhuma ocorrência de RLW, `0x2e3c` ou 睿联威 — o caminho
   RLW é 100% renderer + SDK JS.

## Testes

```
cargo test
```

79 testes: fixtures de bytes exatos tirados do vendor (requisição de `0x0E`,
slot de macro, bloco de trigger de 31 bytes, páginas de SOCD/eixos, Win Lock) e
round-trips de codificação em todos os formatos com ida e volta.

## Nota de método

Os números de linha citados são de `re/vendor/bundle.pretty.js` (versão
beautified de 153.100 linhas). As classes do vendor aparecem minificadas como
`UL` (macro), `YL` (magnetic axis), `mR` (teclas avançadas), `bR` (keymap),
`ER` (LED), `AR` (report rate), `jR`/`IR` (opções), `LR` (device info),
`FL`/`NL` (config e perfis), `WR` (a classe que orquestra) e `KR` (a conexão que
instancia o SDK).
