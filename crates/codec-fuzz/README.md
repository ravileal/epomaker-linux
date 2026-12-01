# codec-fuzz — endurecimento dos codecs contra entrada hostil

Este crate não tem código de produção. Ele existe para provar uma coisa só: os
decodificadores de bytes de `royuan-codec`, `via-codec`, `sonix-codec`,
`ruilianwei-codec` e `ch585-codec` são funções totais sobre qualquer buffer —
podem devolver `Err`, mas nunca podem entrar em pânico, ler além do buffer nem
relatar um valor que não conseguem reencodar.

Os testes ficam em `tests/`, um arquivo por crate:

| Arquivo | Crate exercitado |
|---|---|
| `tests/royuan.rs` | `royuan-codec` |
| `tests/via.rs` | `via-codec` |
| `tests/sonix.rs` | `sonix-codec` |
| `tests/ruilianwei.rs` | `ruilianwei-codec` |
| `tests/ch585.rs` | `ch585-codec` |

## Como rodar

```sh
cargo test -p codec-fuzz            # 96 casos por propriedade (suite rápida)
CODEC_FUZZ_CASES=5000 cargo test -p codec-fuzz   # varredura longa local
```

O padrão foi calibrado para a suíte do workspace inteiro ficar bem abaixo de um
minuto. A variável `CODEC_FUZZ_CASES` sobe a contagem sem alterar o código.

## Estratégias de entrada

Cada propriedade gera `Vec<u8>` de tamanho 0 a 128 e, em paralelo, as fronteiras
que o protocolo realmente usa: 0, 1, 4, 5, 8, 9, 32, 33, 40, 56, 62, 63, 64, 65,
128, 256, 400 e 600 bytes. Frames de tamanho fixo (`[u8; 32]`, `[u8; 64]`,
`[u8; 4]`) são gerados byte a byte. Valores válidos também são semeados pelos
próprios encoders, para que o caminho de sucesso — e não só o de erro — seja
exercitado no round-trip.

## Invariantes assertados

1. **Totalidade**: para qualquer entrada gerada, o decoder retorna ou `Err`; o
   teste falha se houver pânico (o proptest trata pânico como caso quebrado).
2. **Nunca lê além da entrada**: todo payload ou slice devolvido tem
   comprimento menor ou igual ao buffer recebido; comprimento declarado maior
   que o buffer vira `Err`, nunca slice.
3. **Round-trip**: quando o decoder devolve `Ok`, reencodar e decodificar de
   novo produz o mesmo valor. Onde o encoder normaliza de propósito (LED,
   passo de macro, página SOCD), o invariante é o ponto fixo de bytes: o
   segundo encode é idêntico ao primeiro.
4. **Checksum**: um frame selado é aceito; o mesmo frame com o byte de checksum
   somado de 1 é recusado; frames de 63 e 65 bytes são recusados onde 64 é o
   tamanho.
5. **Índices**: page/report id fora da faixa não podem ser aceitos pelo encoder
   como válidos; a leniência do decoder, quando existe, está listada abaixo.

## Cobertura por entry point

72 funções públicas que consomem bytes são chamadas diretamente pelos testes.

| Crate | Entry point | Invariante principal |
|---|---|---|
| royuan | `frame::verify` | checksum, 64 bytes, bit flip recusado |
| royuan | `KeySlot::decode` | identidade de 4 bytes (`encode`→`decode`) |
| royuan | `Layer::from_bytes` | 512 bytes exatos; `to_bytes` idêntico |
| royuan | `KeymapPage::decode` | payload ≤ 56 e ≤ entrada; round-trip do struct |
| royuan | `decode_layer` | soma dos payloads ≤ páginas × 56 |
| royuan | `Macro::decode` | round-trip de `Macro` (passos e delays) |
| royuan | `MacroPage::decode` | payload ≤ 56; round-trip do struct |
| royuan | `verify_page` | checksum Bit7 sem pânico |
| royuan | `LedParam::decode` | round-trip, inclusive branco `FAFAFA` |
| royuan | `decode_sledparam` | round-trip da tupla de 6 campos |
| royuan | `ReceiverStatus::decode` | `raw` = 9 primeiros bytes |
| royuan | `decode_single_slot_gen2` | round-trip quando `slot < 128` |
| royuan | `json::layer_from_json` | JSON hostil e UTF-8 inválido |
| via | `Report::from_wire` | 32 ou 33 bytes; nunca outro tamanho |
| via | `Request::decode` | ponto fixo decode→encode→decode |
| via | `Response::decode` | ponto fixo decode→encode→decode |
| via | `Response::matrix_rows` | qualquer `cols`, inclusive 0 |
| via | `Geometry::decode_keymap` | tamanho exato; `encode_keymap` idêntico |
| via | `Plan::assemble` | `Ok` ⇒ exatamente `total` bytes |
| sonix | `ControlAck::parse` | ≥ 4 bytes; campos ecoados |
| sonix | `PageAck::parse` | prefixo `01 5A 02 00` |
| sonix | `WebResponse::parse` | payload e `data()` dentro da entrada |
| sonix | `WebDeviceInfo::parse` | ≥ 32 bytes; campos posicionais |
| sonix | `decode_feature_battery` | total, sem índice fora da faixa |
| sonix | `LedParam::decode_web` | ponto fixo de bytes do payload de 16 |
| sonix | `LedParam::decode_feature` | ponto fixo de bytes do pacote de 64 |
| sonix | `KeySlot::from_bytes` | 4 bytes válidos; página ≤ 15 |
| sonix | `unpack_slots` | múltiplo de 4; `pack_slots` idêntico |
| sonix | `reassemble` | `Ok` ⇒ `content_size` exato |
| sonix | `web_keymap_frames` | frames cobrem o mapa sem perder byte |
| sonix | `feature_keymap_blocks` | tabela de 576 bytes, sem sobra |
| sonix | `decode_remap_table` | índices 1..=123; reencode idêntico |
| sonix | `FeatureKeyAction::from_bytes` | identidade de 4 bytes |
| sonix | `MacroStep::from_bytes` | ponto fixo após o clamp de delay |
| sonix | `decode_macros` | 100 slots; round-trip do conteúdo |
| sonix | `decode_clock_data_packet` | round-trip com weekday |
| sonix | `parse_commit_state` | total; header `04 02` |
| sonix | `plan_feature` | múltiplo de 4096; `buffer_len` coerente |
| sonix | `plan_web` | `total_bytes` = entrada |
| sonix | `decode_web_map` | 512 bytes; reencode idêntico |
| sonix | `decode_feature_bank` | 576 bytes; entradas 1..=142 voltam |
| sonix | `key_index_of_name` | qualquer `&str`, inclusive Unicode inválido |
| ruilianwei | `Response::parse` | `len` declarado ≤ buffer; payload recortado |
| ruilianwei | `LayerAssembler::push` | página < 10; camada ecoada |
| ruilianwei | `MacroSlot::decode` | 256 bytes; ponto fixo de bytes |
| ruilianwei | `AdvancedSlot::decode` | tamanho mínimo por tipo; ponto fixo |
| ruilianwei | `TriggerConfig::decode` | ≥ 6 bytes; campos posicionais |
| ruilianwei | `TriggerKey::decode` | ≥ 10 bytes; campos posicionais |
| ruilianwei | `socd::decode_page` | ≥ 40 bytes; ponto fixo via `write_page` |
| ruilianwei | `socd::decode_power` | ≥ 1 byte; booleano |
| ruilianwei | `shaft::decode_list` | contagem ≤ bytes disponíveis |
| ruilianwei | `shaft::decode_page` | nada além dos 132 bytes da tabela |
| ruilianwei | `FnLockBitmap::decode` | ≥ 27 bytes; índices ordenados < 132 |
| ruilianwei | `profile::decode` | ≥ 7 bytes; `[0] = 0x21` |
| ruilianwei | `report_rate::decode` | divisor conhecido; reencode idêntico |
| ruilianwei | `Effect::decode` | ≥ 12 bytes; ponto fixo via `write_packet` |
| ruilianwei | `LightingList::decode` | `modes.len() = len − 4` |
| ruilianwei | `decode_custom_number` | ≥ 2 bytes; índice 0/1 |
| ruilianwei | `CustomAssembler::push` | página < 8 |
| ruilianwei | `AdcBlock::from_notification` | ≥ 49 bytes; 22 canais BE |
| ruilianwei | `strip_report_id` | nunca cresce; 64→63 só com ID 1 |
| ch585 | `Frame::from_report` | adota e devolve os mesmos 64 bytes |
| ch585 | `Frame::verify_checksum` | checksum no byte 7 |
| ch585 | `frame::verify` | 64 bytes exatos; bit flip recusado |
| ch585 | `frame::checksum` | total sobre qualquer slice |
| ch585 | `DongleStatus::parse` | ≥ 6 bytes; flags ≤ 1; bateria ≤ 100 |
| ch585 | `dpi::parse` | eco do opcode; corpo reconstruível |
| ch585 | `DpiBlock::from_body` | 56 bytes; `body()` idempotente |
| ch585 | `parse_battery` | opcode ecoado; byte 1 |
| ch585 | `parse_device_info` | ID LE de 4 bytes; bytes 5..7 |
| ch585 | `parse_profile` | perfil ≤ 7 |
| ch585 | `report_rate::parse` | código conhecido |

## Casos adversariais determinísticos

Além das propriedades, cada arquivo tem um teste com frames montados à mão a
partir do formato real:

- checksum somado de 1 (royuan, ch585);
- report ID ausente ou estranho, 31/33/63/65 bytes (via, ch585);
- campo de comprimento maior que o buffer: 29 bytes de chunk no VIA, 57 na
  página gen2, 58 no pacote RLW, 255 no cabeçalho de resposta Sonix;
- página fora da faixa: 9 no yc500, 10 no gen2, 300 e 65535 no RLW;
- slot de macro com `byte3` ímpar, 255 e 6 (ruilianwei);
- frame todo zero e todo `0xFF` em todos os decoders;
- UTF-8 inválido no único campo textual: `layer_from_json` (royuan) e
  `key_index_of_name` (sonix);
- offset de macro apontando para `0xFFFF` (sonix) e tabela de 575 bytes.

## Defeitos reais encontrados

### Corrigidos (mudança cirúrgica no crate dono)

1. **`via-codec/src/response.rs:144`** — `Response::matrix_rows(0)` panics.
   `matrix_row_bytes(0)` devolve 0 e `rows.chunks_exact(0)` entra em pânico
   ("chunk size must be non-zero") em `response.rs:147`. Um `cols = 0` só
   aparece com definição de teclado corrompida, mas é entrada pública e não
   pode derrubar o processo. Correção: `if row_bytes == 0 { return Vec::new(); }`.

2. **`royuan-codec/src/keymap.rs:154`** — `KeySlot::decode` perde o byte 2.
   Para um slot `[0x00, x, y, z]` com `y != 0` e `z != 0`, o decoder devolvia
   `Combo { first: x, second: z }` e o `encode` reconstruía `[0, x, 0, z]`:
   sucesso relatado sem round-trip. Correção: `Combo` exige `b2 == 0`; o resto
   cai em `Raw(bytes)`, que preserva os quatro bytes. Slots legítimos
   (`[0, x, 0, z]`, `[0, 0, usage, 0]`) não mudam.

### Findings não forçados (a correção mudaria comportamento público)

3. **`sonix-codec/src/perkey.rs` — `decode_feature_bank` / `encode_feature_bank`.**
   Um banco com cor no slot 0 (`[0, R, G, B, ...]`) decodifica para
   `KeyColor { light_index: 0, ... }`, mas `encode_feature_bank` descarta o
   índice 0 por contrato ("indices 0 e ≥144 são ignorados"). O decoder relata
   uma entrada que o encoder não reemite. Não foi alterado porque remover o
   índice 0 do `Vec` devolvido é mudança de API; o teste fixa o comportamento
   atual em `sonix.rs::adversarial_frames_are_rejected_or_safe`.

4. **`ruilianwei-codec/src/socd.rs:117` — `decode_page` não valida a página.**
   Qualquer `u16` é aceito e o índice calculado (`page * 10 + slot`) é truncado
   para `u8`, então páginas diferentes produzem os mesmos `index`. Não há
   pânico; rejeitar `page > 1` mudaria o contrato do decoder, então ficou como
   finding (coberto em `ruilianwei.rs`).

5. **royuan — `KeymapPage::decode` / `MacroPage::decode` aceitam página fora da
   faixa** (gen2 > 9, yc500 > 8, macro > 4) e devolvem `Ok`; só o `encode`
   recusa. É leniência de leitura, não pânico nem perda de bytes; mantida para
   não mudar o que o decoder aceita. O teste adversarial confirma que
   `decode` aceita e `encode` recusa o mesmo frame.

## O que este harness não cobre

- I/O HID real, timing e pacing: nenhum decoder aqui abre dispositivo.
- Cobertura de código exaustiva: é property-based com contagem limitada, não
  `cargo-fuzz` com sanitizers.
- Formatos fora dos cinco crates acima.
