# epomaker-backup

Formato de backup versionado para teclados EPOMAKER, com diff semântico e plano
de restauração, cobrindo as três famílias de protocolo que este repo fala:
ROYUAN yc500/gen2 (`royuan-codec`), QMK/VIA (`via-codec`) e Sonix SN32F2xx
(`sonix-codec`).

A crate **não abre HID**: é formato de arquivo, comparação e planejamento. Quem
executa o plano é uma camada de transporte que ainda não existe. Também não há
`unsafe` (`#![forbid(unsafe_code)]`).

```bash
cd re/impl2/backup
cargo test                       # 71 testes + 1 doctest
cargo run --example make_fixture # regera tests/data/golden-v1.epobackup
```

Crate isolada: declara `[workspace]` próprio, fora dos membros do workspace
raiz, e depende de `royuan-codec`/`via-codec` por caminho.

---

## 1. O arquivo

Um backup é texto UTF-8, em três partes:

```text
EPOMAKER-BACKUP 1
{ ...corpo JSON... }
SHA256 3f7c…   (64 dígitos hex)
```

| Parte | Regra |
|---|---|
| Linha 1 | `EPOMAKER-BACKUP <schema>`, separada por um espaço, terminada em `\n`. Sem ela o arquivo não é um backup (`NotBackup`). |
| Corpo | JSON indentado, legível em `git diff`, sem indentação significativa. |
| Rodapé | `SHA256 <hex do corpo exato>`, última linha, terminada em `\n`. |

Por que assim:

* **Texto, não binário.** Um slot que mudou aparece como `"00000400"` no diff,
  não como um deslocamento opaco. O hash compensa a perda de compactação.
* **Hash no rodapé.** O hash cobre o corpo exato; um corte no meio do JSON ou
  no meio do hash deixa a última linha sem `SHA256 ` ou com menos de 64 dígitos.
  É o que separa *truncado* de *corrompido* — o README volta nisso na seção 3.
* **Versão na linha 1 e no corpo.** A linha é o que se lê antes de parsear; o
  campo `schema_version` é o que sobrevive a copiar/colar de trecho. Se os dois
  divergirem, é corrupção, não migração.

### Corpo, campo por campo

```json
{
  "schema_version": 1,
  "captured_at": 1730000000,
  "device": {
    "vendor_id": 12625,
    "product_id": 20536,
    "model": "EPOMAKER HE108",
    "variant": "royuan-yc500",
    "firmware": "v1.04"
  },
  "active_profile": 0,
  "profiles": [
    {
      "index": 0,
      "layers": [
        { "kind": "base", "slots": ["00002900", "00001E00", "…"] },
        { "kind": "fn",   "slots": ["00003500", "…"] }
      ]
    }
  ],
  "macros": [ { "index": 0, "blob": "0100048104280581050000000000" } ],
  "lighting": [
    { "profile": 0, "effect": 1, "active": true,
      "state": { "mode": 1, "speed": 0, "brightness": 4,
                 "option": 0, "flags": 7, "color": [255, 0, 0] } }
  ],
  "integrity": {
    "algorithm": "sha256",
    "sections": {
      "identity": "…64 hex…",
      "keymap":   "…64 hex…",
      "macros":   "…64 hex…",
      "lighting": "…64 hex…"
    }
  }
}
```

| Campo | Tipo | Obrigatório | Significado |
|---|---|---|---|
| `schema_version` | u16 | sim | Geração do formato. Hoje sempre `1`. Tem de bater com a linha 1. |
| `captured_at` | u64 | sim | Instante da captura em segundos Unix UTC. `0` = não informado. Não entra em hash de seção; entra no hash do arquivo. |
| `device.vendor_id` | u16 | sim | `idVendor` do descritor USB. Ex.: `0x3151` = 12625. |
| `device.product_id` | u16 | sim | `idProduct`. Ex.: `0x5038` = 20536. |
| `device.model` | string | sim | Nome comercial. **Não** entra na checagem de modelo: o catálogo do fornecedor usa nomes diferentes para o mesmo PID. |
| `device.variant` | enum | sim | `royuan-yc500`, `royuan-gen2`, `via` ou `sonix-sn32f2xx`. Decide como cada slot é interpretado; nunca é deduzido do PID. |
| `device.firmware` | string? | não | Revisão lida no `GET_REVISION`/`IDENTIFY`. Ausente = desconhecida, não vazia. |
| `active_profile` | u8 | sim | Perfil selecionado na captura. Precisa existir em `profiles`. |
| `profiles[].index` | u8 | sim | 0..=7 (o byte `profile` do ROYUAN). Único no arquivo. |
| `profiles[].layers[].kind` | enum | sim | `base` ou `fn`; no máximo uma de cada por perfil. |
| `profiles[].layers[].slots` | [string; 128] | sim | Exatamente 128 slots de **4 bytes** em hex maiúsculo de 8 dígitos. |
| `macros[].index` | u8 | sim | Slot de macro. Único. |
| `macros[].blob` | string hex | sim | Bytes **opacos** do slot (máx. 256 B = 512 dígitos). Pode ser vazio. Nenhum byte é interpretado. |
| `lighting[].profile` | u8 | sim | Perfil dono do efeito. |
| `lighting[].effect` | u8 | sim | Id do efeito. Par (perfil, efeito) único. |
| `lighting[].active` | bool | sim | `true` no efeito aceso; no máximo um por perfil. |
| `lighting[].state.mode` | u8 | sim | Id do modo **cru** (0..25 no ROYUAN, 0..19 no Sonix — as numerações não coincidem). |
| `lighting[].state.speed` | u8 | sim | Velocidade na escala do host (ROYUAN 0..=4 já invertida; Sonix 0..=5). |
| `lighting[].state.brightness` | u8 | sim | Brilho como o firmware aceita (ROYUAN 0..=5 dezenas de %, Sonix 0..=5 passos). |
| `lighting[].state.option` | u8 | sim | Nibble específico do modo (direção, slot de USERPIC). |
| `lighting[].state.flags` | u8 | sim | Nibble de flags: 7 = cor fixa, 8 = arco-íris na maioria das placas. Placas que trocam 7/8 gravam o código cru. |
| `lighting[].state.color` | [u8;3] | sim | R, G, B na ordem do host. Branco já convertido de `0xFAFAFA` para `FFFFFF`. |
| `integrity.algorithm` | string | sim | `sha256`. O campo existe para trocar de algoritmo sem mudar o layout. |
| `integrity.sections` | map | sim | Nome da seção → hash. As quatro seções são obrigatórias e recalculadas na leitura. |

### Invariantes checadas em toda gravação (`validate`)

* `schema_version == 1`; `profiles` não vazio; `active_profile` presente.
* `profile.index` em 0..=7, sem repetição; `layers` sem repetir `kind`.
* Toda camada com exatamente **128 slots**.
* `macros` com índice único e blob de até 256 bytes, hex válido e par.
* `lighting` com par (perfil, efeito) único e **no máximo um `active` por
  perfil**.

Gravar normaliza a ordem: perfis por índice, camadas base→fn, macros por
índice, iluminação por (perfil, efeito). Duplicata não é "consertada" em
silêncio — é erro.

---

## 2. Integridade

Cada seção tem hash próprio, e o arquivo tem hash global. São camadas com
propósitos diferentes:

| Seção | Cobre |
|---|---|
| `identity` | o objeto `device` inteiro (incluindo `model` e `firmware`) |
| `keymap` | `active_profile` + `profiles[]` (perfis, camadas, slots) |
| `macros` | `macros[]` |
| `lighting` | `lighting[]` |

* O hash de seção é **SHA-256 do JSON compacto** (`serde_json::to_vec`, sem
  espaços, chaves de mapa ordenadas), então reindentar o arquivo à mão não
  invalida nada; mudar um valor invalida.
* O hash do arquivo é SHA-256 do corpo **exato** entre a linha 1 e o rodapé.
* `captured_at` e `schema_version` não estão em nenhuma seção: o hash global
  cobre os dois. Consequência declarada: adulterar só o timestamp sem refazer o
  rodapé é detectado; refazer o rodapé exige o conteúdo do corpo, então não há
  como "esconder" uma mudança de timestamp de quem confere o arquivo.

---

## 3. Versionamento: só para a frente

* **v1** é o que este crate escreve. **v0** é a geração anterior: um perfil,
  slots como `u32` little-endian, macros como arrays de bytes, iluminação
  única, sem firmware e sem hash.
* `decode` lê v0, reconstrói v1 em memória e sela os hashes. Nada é adivinhado:
  o que não existia na v0 (firmware, outros perfis) entra como ausente.
* Versão **maior** que 1 → `UnsupportedSchema` (atualize a ferramenta). Versão
  **menor** que a do arquivo → `DowngradeUnsupported` (não existe caminho de
  volta, porque perderia a integridade por seção).

### O que a migração v0 → v1 faz

| v0 | v1 |
|---|---|
| `layers[]` (um perfil só) | `profiles[0].layers[]`, `active_profile = 0` |
| `slots: [u32]` (LE) | `slots: ["AABBCCDD"]` — os mesmos 4 bytes |
| `macros: [[u8]]` | `macros: [{index, blob}]`, índice = posição no array |
| `lighting: {mode, speed, …}` | `lighting: [{profile: 0, effect: mode, active: true, state}]` |
| sem `firmware` | `firmware` ausente (`null` omitido) |
| sem hashes | `integrity.sections` calculado na migração |

---

## 4. Diff

`diff(a, b) -> Vec<Change>` compara **conteúdo**, não bytes: um backup regravado
com outro timestamp produz diff vazio.

| `Change` | Campos | Quando |
|---|---|---|
| `Identity` | `from`, `to` (identidade completa) | VID, PID **ou** `variant` diferente (nome e firmware fora) |
| `Firmware` | `from`, `to` (`Option<String>`) | mesmo modelo, revisão diferente |
| `Slot` | `profile`, `layer`, `index`, `from`, `to` | um slot de 4 bytes mudou |
| `Macro` | `index`, `from`, `to` (`Option<String>`) | blob mudou, apareceu ou sumiu |
| `Lighting` | `profile`, `effect`, `from`, `to` (`Option<LightingEntry>`) | parâmetros ou marca `active` mudaram |

* Ordem estável: identidade, firmware, slots (perfil, base antes de fn, índice
  crescente), macros (índice), iluminação (perfil, efeito).
* `summarize(&changes)` / `DiffSummary::of` devolve `total`, `slots`, `macros`,
  `lighting`, `identity`, `firmware`.
* Perfil presente só de um lado é comparado contra um perfil **vazio**: um
  perfil novo com duas teclas rende duas mudanças, não 128.
* Macro removida aparece como `from: Some, to: None` — se sumisse do relatório,
  "nada a fazer" deixaria a macro velha no teclado.

---

## 5. Plano de restauração

`plan_restore(current, desired, policy) -> Result<Vec<Op>>` emite **só** o que
difere, na ordem segura.

| Ordem | `Op` | ROYUAN | VIA | Sonix |
|---|---|---|---|---|
| 1 | `SetSlot` | `0x13`/`0x15` (base/Fn) | `SET_KEYCODE` (`0x05`) | `SET_KEY` (`34`) |
| 2 | `WriteLayer` | páginas de 56 B + commit na última | `SET_BUFFER` (`0x13`) | multi-chunk de 56 B |
| 3 | `SetMacro` / `RemoveMacro` | `0x16`/`0x0B` página a página | `MACRO_SET_BUFFER` (`0x0F`) | bloco de macro do SDK |
| 4 | `SetLighting` / `RemoveLighting` | `0x07` (LEDPARAM) | `CUSTOM_SET`+`CUSTOM_SAVE` | `SET_LED_EFFECT` (`0x23`) |
| 5 | `Commit` | commit da última página / `SET_PROFILE` | `CUSTOM_SAVE` (`0x09`) | save de sessão (`04 F0`) |

Regras que os testes travam:

* **Idempotência**: `plan_restore(d, d) == []`; e, aplicando o plano sobre
  `current` (`Op::apply`), `plan_restore(resultado, d) == []`. Aplicar duas
  vezes é inofensivo.
* **Sem commit vazio**: nada a escrever e mesmo perfil ativo ⇒ plano vazio.
* **Per-key antes de camada inteira**, nunca as duas para a mesma camada: uma
  camada com mais de `per_key_limit` slots alterados (default 32) vira um
  `WriteLayer` e não emite `SetSlot` nenhum para ela.
* **Commit por último**, no máximo um.
* **Identidade**: modelo/família diferente é recusado
  (`Error::IdentityMismatch`), a menos que `RestorePolicy::allowing_identity_mismatch()`
  diga o contrário.
* Dentro da fase de iluminação, o efeito que acende é a última operação — para
  ele não aparecer com parâmetro velho.

Exemplo real (fixture dourado com slot 3 de `A`→`B`, macro 0 alterada, brilho do
efeito 2 de 3→5 e perfil ativo 0→1):

```text
perfil 0 base slot 3 := 00000500 (hid 0x05)
macro 0 := 4 bytes
iluminação perfil 0 efeito 2: modo 2 brilho 5
commit (perfil ativo 1)
```

---

## 6. Testes e fixtures

| Arquivo | O que trava |
|---|---|
| `tests/golden.rs` | fixture dourado regrava **byte a byte**; identidade, slots, macro, luz; hash de cada seção; diff e plano vazios contra si mesmo |
| `tests/migration.rs` | v0 → v1 (timestamp, slots, macros, luz, relatório de 5 notas); regravação estável; downgrade recusado; cabeçalho e corpo têm de concordar |
| `tests/rejection.rs` | truncado (vazio, só cabeçalho, corpo pela metade, rodapé pela metade, hash curto), `NotBackup`, hash de arquivo, hash de seção com corpo reenquadrado, schema mais novo, schema não numérico, campo desconhecido, não-UTF-8, 128 slots, duplicatas (perfil/camada/macro/luz), dois efeitos ativos, macro grande, `active_profile` inexistente, slot fora de faixa, identidade cruzada |
| `tests/diff_plan.rs` | diff exato das mutações, ordem estável, identidade/firmware separados, plano mínimo, idempotência, `WriteLayer` acima do limiar, commit só quando necessário, ativação por último |
| `tests/export_variants.rs` | os três recortes com hash próprio, recorte gravado no arquivo, gravação create-only, recorte recusado como fonte de restauração |
| `tests/screen_limits.rs` | limites medidos de tela em 0, 1, máximo e máximo+1 (pixels, bytes, quadros, atraso, camadas) |
| `tests/defaults_layer.rs` | os 10 conjuntos com todos os campos que o fornecedor lista; a camada formatos fecha em 22 itens (13 implementados, 9 fora) |
| unidade (`src/*.rs`) | vetores FIPS de SHA-256, hex, JSON canônico, round-trip de slot (4096 padrões de byte), tradução de slot por família, migração, ordenação do plano, exportação, defaults, fórmula de memória da tela |

Fixtures:

* `tests/data/golden-v1.epobackup` — HE108 (`3151:5038`, yc500, fw `v1.04`), dois
  perfis, camada base/Fn, uma macro, dois efeitos de luz. Regenerar com
  `cargo run --example make_fixture` só quando o formato mudar de propósito.
* `tests/data/legacy-v0.epobackup` — mesmo teclado na geração anterior, montado
  por `examples/make_legacy_fixture.rs`. O crate lê v0, não escreve.

---

## 7. Exportação em recortes, limites de tela e defaults

Três módulos que não mudam o formato do arquivo, mas fecham a camada de
formatos do inventário:

* **`export`** — grava o mesmo `.epbak` em três recortes: `full`, `profile N`
  (um perfil + a luz dele, sem macros) e `macros` (sem perfis nem luz). O
  recorte vai no campo `scope` (omitido em `full`, então os backups antigos não
  mudam de byte), o hash é recalculado sobre o recorte e `write_create_new` usa
  `create_new`: nunca sobrescreve um backup existente. `plan_restore` recusa um
  recorte como fonte (`PartialExport`) — um arquivo só de macros aplicado como
  backup completo apagaria o keymap.
* **`screen_image`** — os limites **medidos** de imagem de tela, com as
  fórmulas do fornecedor (`index.e985458e.js:489:21248`): memória total =
  `memorySize × 1 MiB`, reserva de 4 KiB, quadro arredondado em blocos de 4 KiB,
  5 imagens estáticas descontadas, teto de 255 quadros. A tabela
  `MEASURED_PANELS` traz os seis tamanhos distintos do catálogo; a checagem
  recusa zero, lado > 428, área > 76.800 px, arquivo acima da memória
  disponível e quadros acima do que cabe — sempre com erro tipado.
* **`defaults`** — os dez conjuntos de fábrica do fornecedor (D01–D10) como
  dado tipado, cada um com a lista de campos que o fornecedor declara; o teste
  percorre a lista contra o JSON do conjunto. Campo que o fornecedor não declara
  é `null` explícito, nunca zero inventado. Estes valores **não** entram no
  arquivo de backup: são a semente de um teclado sem backup.

O módulo `layer` fecha a conta da camada: 22 itens (9 canais de import/export +
10 conjuntos de defaults + 3 dimensões de limite de imagem), 14 implementados
(10 defaults, 3 limites e a importação local de imagem) e 8 fora (todos nuvem).

---

## 8. Importação de imagem, buffers em disco e estado local

Quatro módulos que fecham as lacunas de formato e persistência do inventário sem
tocar hardware nem nuvem.

* **`screen_import`** — importa imagem de tela em **quatro** formatos: PNG, JPEG,
  BMP (decoder do `image`, feature `bmp` ligada neste crate) e GIF. O GIF usa o
  decoder próprio de `gif_decode`, porque o decoder de GIF do `image` depende do
  crate `gif`, que não está no cache offline do repo — a CLI listava `.gif` e
  `.bmp` sem conseguir abrir nenhum dos dois. O decoder entrega **todos** os
  quadros da animação, com delay em centésimos e descarte (disposal) aplicado,
  e o LZW é decodificado de verdade (não é leitura de cabeçalho). A importação
  aplica as regras do fornecedor: nome de até 20 caracteres, camada 1..=5,
  geometria igual à do painel, bytes e quadros dentro da fórmula medida. Todo
  erro é tipado (`ScreenDecodeError`) — nada falha em silêncio.
* **`image_store`** — os dois buffers do fornecedor em disco:
  `screen_image_buffer` (arte salva) e `db_img_share` (cache de galeria). Nome
  do arquivo = SHA-256 do conteúdo, gravação **create-only** (mesmo conteúdo é
  idempotente; arquivo existente nunca é reaberto para escrita), leitura que
  reconfere o hash contra o nome, e teto por arquivo igual ao do painel
  (`12 MiB − 4 KiB` por padrão). O teste cobre 0, 1, máximo e máximo+1 bytes.
* **`localstate`** — o que é estado da máquina e não do teclado, com arquivo
  próprio: tabela de recuo por dispositivo (`DeviceGun_<id>.json`, P04), RT por
  dispositivo (`<id>_RTStab_value` + `_RTStab_open`, P03, 0..=125 ms),
  preferências tipadas com chaves desconhecidas preservadas (P05), idioma
  (`main-language.json`, P07, lista fechada de 15 códigos), marcador de idioma
  já escolhido (`clickLanguage` vazio, P08) e autostart XDG (P12). Id de
  dispositivo vira nome de arquivo, então é validado antes de qualquer I/O;
  configuração é gravada de forma atômica (temporário + `rename`), e só a marca
  de idioma é create-only.
* **`macro_balance`** — o par press/release que o fornecedor exige
  (`checkAreAllKeysReleased`, `index.e985458e.js:487`). O slot de 256 bytes é
  lido registro a registro (inclusive a forma longa do delay) e a gravação é
  recusada com `Error::MacroBalance` quando uma tecla é pressionada sem
  release ou solta sem press. A checagem roda em `BackupFile::sealed`, ou seja,
  no caminho de gravação: backup antigo com macro torto continua **abrindo**
  (leitura permissiva), e `BackupFile::check_macro_balance` audita sob demanda.
  Movimento de mouse (`0xF9`) não entra no balanço — não tem par.

O que fica de fora, com motivo: os canais de nuvem (share, galeria, IA), o
`APPVersion.json` e o `iot_manager` do autoatualizador, o leveldb do Chromium,
o som de clique (`.mp3`) e os binários do fornecedor (`.exe`, `.dll`, `.sys`,
`.dmg`, `.zip`, `.bin`). Nenhum deles é formato nosso, e os de nuvem/OTA
dependem de serviço que não temos.

---

## 9. O que **não** é modelado

Declarado de propósito, para ninguém supor que "backup completo" cobre isto:

* **RGB por tecla (per-key RGB).** Sonix tem tabela de cor por tecla (páginas de
  3 bytes); VIA tem `RGB_MATRIX` por índice de LED; ROYUAN tem cor por slot em
  alguns modos. O formato guarda **um estado por efeito**, não o mapa LED→tecla
  nem a cor de cada tecla.
* **Imagens de TFT/LCD.** Sonix família A envia 4096 B por página de output
  report; USERPIC do ROYUAN (modo 13) também é imagem. Nada disso entra no
  backup — só o id do modo.
* **Eixo magnético.** Curso de atuação, rapid trigger, deadzone, histerese e
  zona por tecla (família 睿联威/磁轴) não têm campo. Um backup de teclado
  magnético restaura keymap e luz, não o comportamento analógico.
* **Opções de teclado**: debounce, sleep time, report rate, `KBOPTION`
  (NKRO/6KRO, swap Win/Alt), auto-OS, idioma do layout.
* **Keycode semântico.** Os bytes são preservados; nomes vêm do codec quando a
  família sabe traduzir (`hid 0x04`, `via 0x04A1`), mas não há tabela de
  keycodes QMK no arquivo.
* **Bytecode de macro.** O blob continua opaco: não é decodificado em eventos
  nem reescrito. A única leitura é estrutural, para o balanço press/release
  (`macro_balance`); o buffer do VIA, cujo conteúdo é aplicação, não é
  interpretado.
* **Sonix família B (`0xFF13`).** A tabela de 576 B / 144 slots não tem ordem
  lógica reconstruída upstream; o formato fixa 128 slots e não finge cobrir.
* **Variante de cabeçalho Fn do gen2** (`vendor-a-fnmapping-v2`), que desloca o
  sentinela — o backup guarda o resultado, não a página.
* **Estado do receptor 2.4 GHz / rádio**: pareamento, bateria, relay, modo
  wireless vs. cabo, MAC.
* **Bootloader/DFU e atualização de firmware.** Nenhum opcode destrutivo.
* **Encoders/knobs e perfil por OS** (byte `os` das páginas gen2): o keymap
  gravado é o do OS em que a captura foi feita.

## Licença

GPL-3.0-or-later, igual ao workspace. Os layouts de byte vêm dos codecs do repo;
nada aqui foi copiado de código de terceiros.
