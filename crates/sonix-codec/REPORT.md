# Família B (`0xFF13`) — keymap, macros, sleep e clock

Relatório das lacunas fechadas em `crates/sonix-codec`. Nenhuma API pública
existente foi alterada; só foram acrescentados módulos, tipos e testes.

## 1. Método e fontes

Toda a evidência vem de dois projetos MIT, lidos diretamente do GitHub, sem
acesso a dispositivo HID:

| Fonte | Arquivo | O que forneceu |
|---|---|---|
| `parsiya/f108-pro` | `ai-docs/key-remap-protocol.md` | layout dos 576 bytes, ordem de slots, tipos de ação, pacote de init, exemplo de fio |
| `parsiya/f108-pro` | `ai-docs/key-map.md` | tabela `key_index` completa (usage HID → nome → índice) |
| `parsiya/f108-pro` | `ai-docs/macro-protocol.md` | buffer de macros, formato de evento, sequência `04 19` / `04 15` |
| `parsiya/f108-pro` | `ai-docs/hid-protocol.md` | clock (`04 28`), resposta do `04 02`, protocolo write-only |
| `parsiya/f108-pro` | `ai-docs/ghidra-functions.md` | `FUN_00414230`: sleep/FN/response time via `04 17` + `00 01` |
| `wsclx/ak820pro-modder` | `docs/MACOS-800A.md` | presets de sleep, divergência de clock, ausência de tabela ISO, recusa em escrever o keymap |
| `wsclx/ak820pro-modder` | `crates/ak820-protocol/src/legacy.rs` | pacote de sleep e de clock testados em hardware (`0C45:800A`) |
| `wsclx/ak820pro-modder` | `crates/ak820-protocol/src/commands/clock.rs` | núcleo `01 5A YY MM DD hh mm ss`, dia da semana |

O documento `docs/MACOS-800A.md:233-238` afirma que "os índices lógicos e o
empacotamento nativo não estão estabelecidos o suficiente para reconstruir ou
fazer backup de cada binding". Isso continua verdade **para aquele repositório**;
o `f108-pro` decompilou o mesmo driver e publicou justamente essa tabela. É essa
segunda fonte que fecha a lacuna, e é por isso que cada constante nova cita
arquivo e linha do `f108-pro` e, quando aplicável, o teste de hardware do
`ak820pro-modder`.

## 2. Keymap da família B (`04 11` / `04 27`)

Módulo: `src/feature_keymap.rs`.

### 2.1 Layout de bytes dos 576 bytes

```
offset       conteúdo                                    fonte
0x000..004   slot 0 — não usado, sempre zero             key-remap-protocol.md:58
0x004..1EC   slots 1..=123, um por tecla em key_index×4  key-remap-protocol.md:58-62,73
0x1EC..1F0   slot 123 (Num+)                            key-remap-protocol.md:62
0x1F0..23C   padding zero (slots 124..=142)             key-remap-protocol.md:64
0x23C..23E   metade final do slot 143, zero             derivado: 144×4 = 576
0x23E..240   trailer AA 55 (u16 0x55AA little-endian)   key-remap-protocol.md:65,269
```

O documento se contradiz em `:55` ao chamar o buffer de "144 slots de quatro
bytes + trailer de 2 bytes": 144×4 já são 576, então o trailer cai **dentro** do
último slot. As linhas `:58-65` são autoconsistentes e são o que o módulo segue:
`FEATURE_REMAP_SLOTS` reporta 144 (buffer ÷ 4), mas `FEATURE_REMAP_LAST_SLOT` é
123 e é esse limite que o encoder aplica. Um índice fora de 1..=123 é recusado,
não descartado em silêncio.

### 2.2 Ordem dos slots

`key_index` não é usage HID nem posição de matriz: é o índice do XML do
fornecedor, base 1 e com buracos (`key-map.md:4-15,155-156`).
`slot = key_index × 4` (`key-remap-protocol.md:73`).

`KEY_CAPS` transcreve a tabela publicada, com 104 entradas:

- `FEATURE_REMAP_FIRST_SLOT = 1`, `FEATURE_REMAP_LAST_SLOT = 123`;
- `key_index_of_usage(usage)` e `key_index_of_name(nome)` são as duas buscas;
- buracos documentados ausentes de fato: 14–18, 35–36, 53–54, 71–72, 89–90
  (`key-map.md:155-156`), cobertos por teste.

Contraprova independente: o documento de RGB por tecla do AK820 lista
W = 39, A = 56, S = 57, D = 58, Enter = 85, Space = 94, Backspace = 103
(`docs/PER-KEY-RGB.md:71-72`) e **todos** batem com a tabela do F108 Pro. A
numeração é o mesmo esquema nas duas placas de família B, o que sustenta usar a
tabela para o AK820 ANSI também.

### 2.3 Formato do slot e tipos de ação

Quatro bytes `[ação, param1, param2, param3]` (`key-remap-protocol.md:78-86`);
`00 00 00 00` = sem remap. Tipos implementados, com as tabelas de nomes:

| Tipo | Variante | Evidência |
|---|---|---|
| `00` | `Default` | `:86` |
| `01` | `Special(SpecialFunction)` — Num/Scroll/Caps Lock, Insert, Calculator, Lock PC, App switch, System 8 | `:93-105` |
| `02` | `KeyCombo{modifiers, usage}` + `modifier_bit()` (0xE0–0xE7 → 0x01–0x80) | `:110-144` |
| `03` | `Consumer{usage}` | `:168-188` |
| `05` | `ProfileSwitch{sub}` (`05 02 sub 00`) | `:192-198` |
| `06` | `Macro{index, loops, extra}` | `:203-209` |
| `07` | `Mouse{p1,p2,p3}` | `:214-220` |
| outros | `Raw{...}` — bytes preservados, sem significado atribuído | — |

Decisão de fidelidade: um tipo documentado só decodifica para a variante tipada
quando os bytes que o documento deixa como "não usados" valem zero. Um captura
com lixo no byte reservado vira `Raw` e volta byte a byte; nada é zerado em
silêncio. O teste `decoding_is_total_and_reencoding_is_identity` cobre todas as
combinações de tipo/parâmetro.

### 2.4 Pacotes e sessão

- `RemapLayer::Base.init_packet()` → `04 11 00 00 00 00 00 00 09 00 …`
  (`key-remap-protocol.md:38-45,261`);
- `RemapLayer::Fn.init_packet()` → idem com `04 27` (`:42,50`);
- `remap_blocks()` → nove relatórios crus de 64 bytes, sem cabeçalho nem
  endereço (`:15-16,263-265`);
- a sessão completa (`04 18` → init → 9 blocos → `04 02` → `04 F0`) é montada
  com o `FeatureSession` que já existia (`src/session.rs`), sem duplicar
  handshake.

### 2.5 ISO: indisponível, explicitamente

`ISO_LAYOUT_SUPPORTED = false`. `docs/MACOS-800A.md:139` diz textualmente que a
tabela de slots é só ANSI e que "a tecla ISO à esquerda do Z (slot 98) não tem
índice de LED"; `key-map.md:159` só publica o layout "108 (full-size, com
numpad)". Nenhuma fonte ligada aos dois projetos publica `key_index`/`light_index`
para ISO, então **não foi inventada tabela nenhuma**: `key_index_of_name` devolve
`None` para `IntlBackslash` e um teste garante que a flag e a busca concordam.

## 3. Macros da família B (`04 19` / `04 15`)

Módulo: `src/feature_macro.rs`.

Sequência (`macro-protocol.md:150-163`): `04 19` (init) → `04 15` com a
**quantidade de pacotes de dados no byte 8** → N × 64 bytes → `04 02`
(apply), com 30 ms entre os passos 2–3 e 3–4 (`:159`).

Buffer (`:187-298`), máximo 3584 bytes:

```
0..400      100 slots × 4: offset LE u16 em +0..2, +2..4 = 0; vazio = FF FF FF FF
400..       bloco por macro: contagem LE u16, 6 bytes zero, contagem × evento de 4 bytes
```

Evento (`:220-244`): `[delay_lo, delay_hi, código, flag]`, com `B0` key down,
`30` key up, `90` mouse down, `10` mouse up, `50` delay; botões de mouse no fio
esquerdo `01`, direito `04`, meio `02` (`:246-253`) — ordem diferente da do banco
de dados. Delay abaixo de 10 ms é preso em 10 (`:272-282`). O limite
`(macros + eventos) × 8 ≤ 2700` é aplicado antes de montar (`:144-148`).

API: `Macro`, `MacroStep`, `MouseButton`, `encode_macros`, `decode_macros`,
`macro_packets`, `macro_init_packet`, `macro_data_header`.

Ressalva registrada em código e aqui: o próprio autor do `f108-pro` diz que
documentou o protocolo de macro mas **nunca implementou nem testou**
(`macro-protocol.md:1-3`). Este módulo é transcrição de formato com fixtures, não
caminho de escrita validado em hardware.

Achado aritmético: com o orçamento USB de 2700, o máximo possível é
337 macros+eventos ⇒ 1792 bytes depois do padding. O teto de 3584 do formato é,
portanto, inalcançável via `encode_macros`; ele só é checado em `macro_packets`.
Isso está documentado no teste `the_usb_budget_binds_before_the_3584_byte_format_ceiling`.

## 4. Sleep e clock (`04 17` / `04 28`)

Módulo: `src/feature_settings.rs`.

### 4.1 Sleep

Presets fixos: Nunca / 1 / 5 / 30 minutos (`docs/MACOS-800A.md:40`), codificados
como 0/1/2/3 (`legacy.rs:90-101`). Sessão `04 18` → `04 17` (sub 1, valor 1) →
dados → `04 02` → `04 F0` (`docs/MACOS-800A.md:64-67`, `legacy.rs:233-236`);
pacote de dados com o passo no byte 8 e `AA 55` em 62–63
(`legacy.rs:102-105`, transação de 5 minutos completada em hardware,
`docs/MACOS-800A.md:209`).

API: `sleep_step`, `sleep_preamble`, `sleep_data_packet`, `SLEEP_STEPS`.

### 4.2 Clock

Sessão `04 18` → `04 28` (valor 1) → dados → `04 02`, **sem** `04 F0` na
implementação de referência (`hid-protocol.md:593-600`). Pacote de dados
(`:604-621`):

```
0 = 00 | 1 = 01 (perfil) | 2 = 5A | 3 = ano%2000 | 4 mês | 5 dia | 6 hora
7 minuto | 8 segundo | 9 = 00 | 10 dia da semana (0=Dom) | 62–63 = AA 55
```

O núcleo `01 5A YY MM DD hh mm ss` é o mesmo que a família A envia no comando 52
(`commands/clock.rs:1-10`), o que sustenta a ordem dos campos.

API: `Clock` (validação real: ano 2000–2099, dia conforme o mês, bissexto),
`Clock::day_of_week()` (Sakamoto, 0=domingo), `clock_data_packet`,
`clock_data_packet_with_weekday`, `decode_clock_data_packet`.

Divergência tratada e não escondida: a porta da família B copia o payload da
família A e **fixa 4** no offset 10 (`legacy.rs:110-118`), enquanto a análise do
fornecedor diz que o offset 10 é o dia da semana (`hid-protocol.md:618`). O
encoder calcula o dia da semana e oferece a variante explícita para reproduzir um
pacote capturado.

### 4.3 Device-info: não existe para a família B

`FEATURE_DEVICE_INFO_SUPPORTED = false`. Isso é resultado, não omissão:

- `ai-docs/hid-protocol.md:142-155`: "The keyboard does not support reading back
  its current configuration … no dedicated 'read current settings' command
  exists in the protocol"; o GET_REPORT é só ACK (byte 3 = 01).
- `ai-docs/device-info.md` (todas as 89 linhas) só traz VID/PID/nome do XML do
  fornecedor, nenhum comando HID.
- `docs/MACOS-800A.md:41-42`: a bateria (`20 01`) é o único valor legível.
- `docs/HANDOFF.md:46-49`: no perfil FF13, tabelas internas, macros e knob "não
  estão decodificados".

O único estado derivável de resposta que o upstream estabelece é o par
mode/state do reply de `04 02` (`hid-protocol.md:134-140`, exemplo
`04 02 00 01 07 02`). Implementado como `parse_commit_state` → `CommitState{mode, state}`,
com `None` para qualquer reply que não seja `04 02` com status 1, e sem
interpretar os bytes como nome de efeito (o documento usa "may indicate").

## 5. Fixtures

`tests/feature_b_vectors.rs` (13 testes) reproduz sequências de bytes
documentadas, não inventadas:

| Fixture | Origem |
|---|---|
| init `04 11` e `04 27` completos, 64 bytes | `key-remap-protocol.md:42,261` |
| CapsLock (55) → Left Ctrl em `220..224 = 02 01 00 00`, trailer em 574 | `:256-274` |
| CapsLock → A = `02 00 04 00` | `:148` |
| sessão completa: `18, 11, 9×00, 02, F0` com pacing 35/50 ms | `:28-36` |
| sessão Fn: só muda o byte de comando para `27` | `:42` |
| macro: `90 01 00 00 FF FF FF FF`, bloco em 400, trailer `55 AA` em 446 | `macro-protocol.md:284-298` |
| sequência de macro `18, 19, 15(N=7), 7×dados, 02, F0` | `:150-163` |
| mouse direito `00 00 04 90` / `00 00 04 10`, delay 120 = `78 00 00 50` | `:246-253,275-280` |
| sleep: `04 17 01 … 01 00`, passo 2 para 5 min, `AA 55` em 62 | `MACOS-800A.md:64-67` |
| clock 2026-11-30 14:05:09 → `00 01 5A 1A 0B 1E 0E 05 09 00 01` | `hid-protocol.md:604-621` |
| sessão de clock sem `04 F0` | `:593-600` |
| reply de commit `04 02 00 01 07 02` → `{mode: 7, state: 2}` | `:139` |

## 6. Testes

`cargo test` em `crates/sonix-codec`: **138 unitários + 13 (`feature_b_vectors`) +
13 (`upstream_vectors`) = 164, 0 falhas**. Os 107 anteriores (94 + 13) continuam
passando sem alteração. `cargo clippy --all-targets` sem nenhum aviso.

## 7. O que continua desconhecido

1. **ISO** — nenhuma fonte publica índices de LED/key para ISO; a tecla à
   esquerda do Z não tem índice (`MACOS-800A.md:139`).
2. **Device-info da família B** — não existe comando de consulta; só bateria.
3. **Execução em hardware** — nada foi enviado a um teclado. O keymap, o sleep e
   o clock têm teste de hardware de terceiros; as macros não
   (`macro-protocol.md:1-3`).
4. **Ordem do trailer de macro** — o documento de macros imprime `55 AA`
   (`:161-163,297`) e o de remap `AA 55` para o mesmo tipo de campo no mesmo
   driver. Ficou `55 AA` por fidelidade ao documento, marcado como não verificado.
5. **Byte 1 do pacote de sleep** — `ghidra-functions.md:45` descreve o comando de
   dados como `00 01` (FN switch, sleep time, response time), mas o pacote
   testado em hardware tem byte 1 = 0 (`legacy.rs:102-105`). Segui o pacote
   testado; os campos de FN switch e tempo de resposta não estão estabelecidos.
6. **Dia da semana no clock** — offset 10 é dia da semana para o fornecedor e 4
   fixo na porta testada; ambos os caminhos estão disponíveis, nenhum foi
   confirmado no mostrador.
7. **Quatro teclas sem índice** — `key-map.md:159` conta 108 teclas e as tabelas
   listam 104 `key_index` distintos; os valores 107–111 e 114 nunca aparecem.
   Quatro teclas ficam sem mapeamento publicado.
8. **Tipos de ação 4 e ≥8** — não documentados; preservados como `Raw`, sem
   semântica.
9. **Mapa de `fnlayer_disable`** (`this+0x82c`, `key-remap-protocol.md:224-231`)
   — o conteúdo não está publicado, só o mecanismo: teclas com Fn controlado pelo
   firmware devem ficar `00 00 00 00` na camada Fn.
10. **Capacidades** — `Profile::FeatureFf13.capabilities()` agora devolve
    `keymap = true` e `fn_keymap = true`: a ordem ANSI da tabela de 576 bytes
    está publicada (`gha-projects/ak820-mac docs/PROTOCOL.md:78-113`;
    `parsiya/f108-pro ai-docs/key-map.md:5-16,20-160`). `macros` e
    `device_info` continuam falsos. ISO segue sem tabela: `encode_ansi_keymap`
    devolve `Error::AnsiOnly` e `ISO_LAYOUT_SUPPORTED` continua `false`.
11. **2.4G** — implementado em `src/wireless.rs`: `[0]=00 [1]=ordem [2]=len
    [3]=bloco [4..]=corpo`, ordem `05` (lighting, corpo de 16 bytes com a ordem
    de campos documentada: efeito, RGB, rainbow, brilho, velocidade, direção,
    `AA 55`) e `09` (macro em blocos de 28). O byte 4 do corpo é reservado `00`
    na tabela wireless; é o único ponto em que ela difere do pacote com fio
    (que grava `FF` como `driverSetting`), e a divergência está documentada no
    módulo. Receptor de 32 B com soma no byte 31
    (`gha-projects/ak820-mac docs/receptor-24g.md:29-40`) e de 64 B sem soma
    (`parsiya/f108-pro ai-docs/hid-protocol.md:399-419`). O bloco de 28 bytes no
    receptor de 32 B é recusado — 28 bytes de corpo e a soma no byte 31 não
    cabem juntos, e as duas fontes se contradizem.

## 8. Arquivos

Novos:

- `src/feature_keymap.rs` — 576 bytes, ordem de slots, `KEY_CAPS`, ações, blocos.
- `src/feature_macro.rs` — buffer de macros, eventos, pacotes.
- `src/feature_settings.rs` — sleep, clock, `CommitState`, flag de device-info.
- `tests/feature_b_vectors.rs` — fixtures de byte documentadas.
- `REPORT.md` — este arquivo.

Alterado:

- `src/lib.rs` — três `pub mod` e reexportações; nenhum item existente mudou.

## 9. Tela do fornecedor (`0x22`, `0x25`, `0x27`, `0x28`, `0x29`, `0x2B`, `0x2E`, `0xAC`, `0xAD`)

Módulo: `src/screen.rs`; vetores: `tests/screen_vectors.rs` e o bloco sonix de
`crates/conformance-vectors`.

Este é um caminho **diferente** do upload TFT de `src/lcd.rs`. O `lcd.rs`
modela o firmware da família B (`0xFF68`, páginas de 4096, cabeçalho
`04 72 <slot>`). O serviço abaixo é o que o app chama para a tela/OLED:
relatório de 64 bytes, comando no byte 0, **checksum no byte 7** e payload em
8..64. Os dois convivem no crate sem compartilhar formato.

### 9.1 Enquadramento e checksum

```
0        comando
1..6     campos do comando
7        checksum = 0xFF - (soma dos bytes 0..=6 & 0xFF)
8..63    payload (zeros quando o comando não usa)
```

`re/vendor/bundle.pretty.js:38522-38530` (`buildPacket`, `sum_complement`,
`startIndex 0`, `endIndex 7`, `checksumIndex 7`) e
`re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:1` (`___encodeCmd`:
`a[7] = 255 - (n & 255)`). O mesmo byte 7 é reescrito nos dois caminhos, então
não é campo reservado nem terminador.

### 9.2 Imagem e animação (`0x25` / `0x29`)

Cabeçalho de cada página (`re/analysis/js/c1ce4de03.js:279-293`;
`re/vendor/bundle.pretty.js:43589-43595`):

```
0 = 0x25 (RGB565) ou 0x29 (RGB888)
1 = índice do frame (0-based)
2 = quantidade de frames
3 = atraso do frame em ms (0 na imagem estática)
4..5 = índice da página, LE u16
6 = bytes desta página (56, exceto a última)
7 = checksum
8..63 = até 56 bytes de pixel, completados com zero
```

- **Resolução e bytes por pixel são configuração, não constante de fio.** O
  codec recebe um `ScreenPanel`; os presets vêm do app: HIT 320×172, 27
  frames, 5 camadas (`bundle:70143,70149-70154`), padrão de teclado 320×172,
  50 frames (`bundle:68126-68130`), 394×142 (`:68178`) e 240×240
  (`:68186,68327`).
- **RGB565 é big-endian**: `bundle:43494-43495` empurra `p >> 8` antes de
  `p & 255`. RGB888 (0x29) passa os bytes como estão (`c1ce:282`); a ordem de
  canal não está publicada.
- **Chunk de 56 bytes**, página = `ceil(frame_bytes / 56)`. Em 320×172 RGB565
  são 110080 bytes → **1966 páginas**; a última leva 40 bytes.
- **Sem terminador e sem checksum de frame**: o fim é a última página
  (`ceil(len/56)`). O checksum existe por página, no byte 7.
- **Sem ACK por página** no caminho de escrita: `waitForResponse: !1`
  (`bundle:43596-43599`), com pausa de 5 ms (2 ms no macOS)
  (`c1ce:283,289`). O ack existe na leitura (0xA5) e no erase.
- **Animação**: até `max_frames` do painel (27 no HIT, 50 no padrão). O atraso
  é um byte em milissegundos, faixa 1..255 (`bundle:68132-68134`); a imagem
  estática grava 0 (`bundle:43524`). Não há “quantos frames cabem” no fio além
  do byte 2 e do limite de flash da configuração.
- Validação do app: frame count, geometria exata e camada 1..N
  (`bundle:43465`). O codec recusa com erro tipado: pixel buffer diferente de
  `w*h*bpp`, contagem fora de 1..=max, atraso 0 numa animação, atraso ≠ 0 numa
  imagem estática, camada fora de 1..=camadas, padding não-zero e checksum
  errado.

### 9.3 Relógio (`0x28`)

`bundle:43346-43356` e `c1ce:294-313`:

```
0 = 0x28
8..9 = ano, big-endian u16 (2026 = 07 EA)
10 = mês | 11 = dia | 12 = hora | 13 = minuto | 14 = segundo
7 = checksum
```

É **outro** relógio: a família B usa `04 28` + `00 01 5A YY MM DD hh mm ss`
([`crate::feature_settings::clock_data_packet`]). O codec valida data real
(mês, dia, bissexto) reutilizando `Clock`.

### 9.4 Limpar a tela (`0xAC`)

`bundle:43386-43389` envia `[172, 0…]`; a resposta positiva é exatamente
`AC AA AA 55 55` (`bundle:43398`, `c1ce:330-335`). O nome do enum oscila entre
`SET_FLASHCHIPERASE` (44) e `GET_FLASHCHIPERASE` (172), mas o byte de fio é
172. `ClearAck::parse` aceita só os cinco bytes e recusa o resto.

### 9.5 Idioma (`0x27`), brilho (`0x2E`) e efeito (`0x2B`)

- Idioma: `[0x27, código]`, `0 = chinês`, `1 = inglês`, `2 = japonês`
  (`bundle:43277,43291,70166-70177`); código 3 é recusado.
- Brilho: `[0x2E, nível]`, 0..100 passo 1 (`bundle:43328,70159-70163`);
  101 é recusado antes de virar byte.
- Efeito: `[0x2B, valor]` (`bundle:43704`) e leitura `0xAB`
  (`bundle:43737`). O artefato passa o valor cru, sem tabela: o codec expõe
  `u8`, não inventa enum.

### 9.6 Versão da tela (`0xAD`)

`bundle:41600-41627` (e a forma curta em `c1ce:153-160`): versão da tela LE u16
em 1–2, versão de flash LE u16 em 3–4, flash externo = byte 5 == 1, product
number LE u32 em 8–11 (3918 no HIT, `bundle:43663-43665`), modo no byte 12 e
modelo ASCII em 13–25. O codec só decodifica: não há caminho de escrita nem
upgrade de firmware da tela.

### 9.7 Painel de system info (`0x22`)

`c1ce:315-327`; 64 bytes, tudo a partir do byte 8:

| offset | campo | codificação |
|---|---|---|
| 8..10 | disco disponível | LE u16, GiB arredondado |
| 10..12 | disco total | LE u16, GiB |
| 12..14 | memória usada | LE u16, GiB |
| 14..16 | memória total | LE u16, GiB |
| 16 | uso de CPU | u8, % |
| 17 | temperatura da CPU | u8, °C |
| 18..20 | rede enviada | LE u16, GiB |
| 20..22 | rede recebida | LE u16, GiB |

O app converte bytes → GiB com `Math.round(x / 1024³)`
(`c1ce:317-324`); `gb_from_bytes` faz o mesmo arredondamento meio-para-cima em
inteiros e satura em `u16::MAX`. Não há leitura de volta documentada para esse
painel: o enum tem `GET_OLEDOPTION` (162), mas nenhum chamador nos artefatos.

### 9.8 O que não foi provado

1. **Camada de destino na escrita** — o app valida `layerIndex` 1..5
   (`bundle:43465`), mas o cabeçalho `0x25` não carrega camada; só o comando
   de leitura tem o byte 18. Como o firmware escolhe a camada no write não
   está estabelecido.
2. **Vocabulário do efeito `0x2B`** — nenhum artefato lista os valores; só o
   byte cru.
3. **Ordem de canal no RGB888 (0x29)** — os bytes passam sem conversão; R/G/B
   não é afirmado.
4. **Rotação/orientação** — `oledDirection`/bounding box existem na config
   (`bundle:68136`, `43551-43560`), mas o caminho de escrita usa o frame
   inteiro; rotação não foi modelada.
5. **ACK/ritmo de página** — a escrita não espera resposta e usa 5 ms fixos;
   o comportamento em firmware real não foi observado.
6. **Hardware** — nada foi enviado a uma tela. Todos os vetores são bytes do
   artefato, não captura de placa.
7. **Editor, GIF e frames da UI (I1–I6, I16)** — são interface, não fio; só o
   formato de imagem/animação foi modelado.
8. **Autorização da tela (I17)** — é `navigator.hid.requestDevice` /
   `getDevices` (`bundle:70086-70116`), camada WebHID; não existe byte de
   protocolo para modelar no codec.
9. **Firmware/upgrade da tela** — `oledUpgrade` usa a classe de upgrade
   (`bundle:43658+`, `HD`), fora do escopo desta tarefa.
10. **Leitura de idioma/brilho (I14)** — `GET_OLEDOPTION` 162 existe no enum
    (`cfde61d29.js:60`), mas nenhum chamador foi encontrado; não foi inventado
    um formato de resposta.

### 9.9 Arquivos desta seção

Novos:

- `src/screen.rs` — opcodes, checksum, painéis, imagem/animação, relógio,
  limpar, idioma, brilho, efeito, versão e system info.
- `tests/screen_vectors.rs` — 14 testes, incluindo imagem estática de 1966
  páginas e animação de 2 frames com atrasos 120/40 ms.

Alterados:

- `src/error.rs` — `ScreenContract` e `ScreenChecksum`.
- `src/lib.rs` — `pub mod screen` e reexportações.
- `crates/conformance-vectors/src/families/sonix.rs` — nove vetores `SCREEN.*`.

