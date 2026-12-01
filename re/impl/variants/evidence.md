# Evidência — como cada variante foi identificada

Tudo aqui é estático e reproduzível. O alvo é
`re/vendor/app_v4/resources/app/dist/js/` (1681 chunks, EPOMAKER Driver v4 / 3.2.31) e,
para os `protocolId`, `re/vendor/bundle.pretty.js` (bundle do hub).

Nenhum arquivo em `re/vendor/` foi modificado. Os scripts em `tools/` só leem.

---

## 1. Ferramentas e expressões regulares

| o que | regex / método | onde |
|---|---|---|
| constante nomeada | `\b([A-Z][A-Z0-9_]{2,})\s*=\s*(\d{1,3})\b`, filtrado por prefixo `FEA_`/`CMD_`/`OP_` | `tools/scan_tables.py`, `CONST_RE` |
| import com alias | `import\s*\{([^}]*)\}\s*from\s*"(\./[^"]+)"` | `IMPORT_RE` |
| import namespace | `import\s*\*\s*as\s*([\w$]+)\s*from\s*"(\./[^"]+)"` | `IMPORT_NS_RE` |
| classe e base | `\bclass\s+([\w$]+)\s*(?:extends\s+([\w$]+))?\s*\{` | `CLASS_RE` |
| export com alias | `export\s*\{([^}]*)\}` | `EXPORT_RE` |
| `protocolId` | `protocolId\s*=\s*`([^`]+)`` | `tools/gen_artifacts.py`, `hub_protocol_ids()` |
| registro de modelos | `([A-Za-z0-9_]+):\(\)=>t\(\(\)=>import\("\./([0-9a-f]+\.js)"\),\[(.*?)\]` | `importer_stats()` / `registry_models()` |

A varredura abre **todos** os 1681 `.js`, byte a byte. Resultado:

- 13 chunks contêm constantes `FEA_CMD_*` (nenhum outro prefixo aparece: a soma dos
  casamentos é 220, todos `FEA_CMD`).
- 220 declarações no total, 117 nomes distintos.
- Nenhum chunk usa mapa de objeto (`{SET_MACRO: 11}`) para opcode — a checagem
  `grep -o "[A-Za-z_]*SET_MACRO[A-Za-z_]*:"` nos 1681 arquivos retorna vazio.

### Resolução de herança

`resolve_table()` monta a tabela efetiva de uma classe assim:

1. localiza o corpo da classe por contagem de chaves `{`/`}` (o `class` pode ter métodos
   com chaves dentro);
2. se `extends` aponta para um **import**, resolve `chunk + export alias` via
   `chunks[src]["exports"][alias]` e recursa;
3. se `extends` aponta para uma classe do mesmo arquivo, recursa localmente;
4. aplica as constantes próprias por último (sobrescrevem a base);
5. cada constante carrega `_owner = "chunk.js::classe"`, então a linha final sabe **onde**
   o número foi lido, mesmo herdado.

Ciclos são detectados (lista `seen`) e interrompem com erro — não houve ciclo neste build.
Classes-base no chunk principal (`index.e985458e.js::s4`/`k1`) entram na cadeia, mas não
declaram `FEA_CMD_*`; por isso a cadeia termina nelas sem contribuir número.

---

## 2. As 13 identificações

Cada linha: chunk, classe dona, `extends`, primeira constante **própria** (nome@byte offset)
e, quando existe cópia beautified em `re/analysis/js/`, a linha real dessa cópia.

| variante | chunk | classe | extends | 1ª constante própria | linha beautified | comandos efetivos |
|---|---|---|---|---|---|---|
| `rongyuan-v1` | `1ce4de03.js` (39 614 B) | `ct` @1731 | `q` (index) | `FEA_CMD_SET_RESERT@2085` | `c1ce4de03.js:44` | 47 |
| `rongyuan-v1-nordic` | `576b698c.js` (550 B) | `C` @83 | `O` = `C` de `1ce4de03.js` | `FEA_CMD_SET_NORDIC_BOOT@101` | — | 51 |
| `rongyuan-v1-led` | `9fc7ce46.js` (526 B) | `c` @75 | `n` = `C` de `1ce4de03.js` | `FEA_CMD_SET_LEDONOFF@93` | — | 48 |
| `ms-pan1080` | `fde61d29.js` (12 628 B) | `m` @112 | `O` (index) | `FEA_CMD_GET_REV@130` | `cfde61d29.js:14` | 85 |
| `pan1080-g62-3395` | `210f50c8.js` (516 B) | `i` @288 | `e` → `o` = `CommonMsPan1080` | `FEA_CMD_SET_WANGBA_RESET@107` | — | 86 |
| `kb-yc-base` | `f756a515.js` (11 019 B) | `F` @112 | `w` (index) | `FEA_CMD_SET_MACRO@750` | `cf756a515.js:43` | 17 |
| `yc500` | `a44a7b2b.js` (30 361 B) | `W` @5530 | `X` @232 (mesmo arq.) → `K` = `C` de `f756a515.js` | `FEA_CMD_SET_SLEEPTIME@381` | `ca44a7b2b.js:37` | 48 |
| `yc3121-mk908b` | `ae1e47c4.js` (4663 B) | `y` @169 | `m` = `CommonKbYc500` | `FEA_CMD_SET_SLEDPARAM@198` | — | 48 |
| `yzw-hf68` | `9444a0a4.js` (5267 B) | `m` @94 | `C` = `F` de `f756a515.js` | `FEA_CMD_SET_MACRO@750` | — | 17 |
| `yc3121-mk825` | `64cb1bcf.js` (6033 B) | `f` @3753 | `o` → `n` = `CommonKbYc500` | `FEA_CMD_GET_REV@179` | — | 51 |
| `dongle-common` | `fb90a2fd.js` (4623 B) | `w` @151 | `D` (index) | `FEA_CMD_GETOLED_VERSION@975` | `cfb90a2fd.js:49` | 9 |
| `dongle-ch585` | `80abe9f8.js` (2844 B) | `T` @174 | `y` = `CommonDongle` | `FEA_CMD_GETOLED_VERSION@367` | — | 12 |
| `oled-boot` | `020f657e.js` (2313 B) | `l` @94 | `_` (index) | `FEA_CMD_SET_OLEDBOOTLOADER@112` | `c020f657e.js:10` | 6 |

Como conferir um offset sem beautifier:

```bash
dd if=re/vendor/app_v4/resources/app/dist/js/fde61d29.js \
   bs=1 skip=112 count=40 2>/dev/null
# class m extends O{FEA_CMD_GET_REV=128;FE
```

O `dd` a partir do byte offset da tabela imprime a declaração exata; o campo `snippet` de
cada linha em `variants.json` é essa mesma substring.

### Por que cada uma é uma variante e não um detalhe

- **Herança declarada** é a prova: cada chunk acima tem `class ... extends <alias>` e o
  alias vem do chunk citado (`import{... as alias}from"./X.js"`). A cadeia completa está em
  `variants[i].inheritance`.
- **O chunk é carregado por modelos reais**: o import dinâmico aparece no registro
  (`0c43ecae.js`, `e6faa065.js`, `901ef1f0.js`, `f28e2f6b.js`, `f7996f8c.js`) e/ou em
  chunks `Ry*/Yc*/Mouse_*`. Contagens em `variants[i].consumers.direct_importers` e a lista
  de chaves de modelo em `models.json`.
- **Só os 13 têm `FEA_CMD_*`**: os demais 1668 chunks não declaram nenhuma constante de
  opcode (podem importar uma das 13, mas não acrescentam número).

---

## 3. Como o `protocolId` foi (e não foi) atribuído

```
$ grep -rl protocolId re/vendor/app_v4/resources/app/dist/js/ | wc -l
0
```

O renderer v4 **não tem** literal `protocolId`: as 13 variantes são identificadas por
chunk + export + cadeia de herança, não por string. Os `protocol_id` em `variants.json` são
slugs nossos (documentado em `identifiers.protocol_id`).

O bundle do hub (`re/vendor/bundle.pretty.js`) tem **51 `protocolId` únicos** (50 strings
reais + 1 template `` `unified-${e.protocolId}` ``), todos de **camada de capacidade**, não de
placa: `vendor-a-keymapping-v1`, `vendor-a-macro-v1`, `vendor-a-mouse-pointer-v2-real`,
`nex-macro-v1`, `yxt-mouse-sensor`, `huafenda-oled-v1`, `rlw-report-rate-v1`,
`qmk-key-mapping`, etc. Lista completa com linhas em `variants.json → hub_protocol_ids`.

A única amarração defensável entre uma string do vendor e uma tabela numérica:

- enum `vx` em `bundle.pretty.js:43768`:
  `SET_RESERT=1`, `SET_SLEEPTIME=17`, `GET_SLEEPTIME=145`, `SET_KBOPTION=9`,
  `GET_KBOPTION=137`, `SET_DEBOUNCE=6`, `GET_DEBOUNCE=134`;
- `1ce4de03.js` declara exatamente os mesmos 7 pares (offsets 2085, 2329, 2994, 2219, 2850,
  2149, 2774 — ver `variants.json`);
- o log do hub em `bundle.pretty.js:76011` chama esse ramo de
  `🐭 容园 v1 协议（FEA_CMD_* / Click Lite / Click Plus）`.

Por isso `rongyuan-v1` é o único `protocol_id` com nome vindo do vendor; os outros
(`pan1080`, `yc-kb`, `dongle`, `oled-boot`) são descritivos.

---

## 4. Conferência cruzada com o levantamento anterior

| métrica | este scan | `re/analysis/js/opcodes.json` | |
|---|---|---|---|
| declarações `FEA_CMD_*` | 220 | `counts.namedOpcodeRecords` = 220 | ✅ |
| nomes distintos | 117 | `counts.distinctNamedOpcodes` = 117 | ✅ |
| chunks com tabela | 13 | 13 (contagem por `protocolChunk`) | ✅ |
| nomes com mais de um número | 20 | `sameNameDifferentNumber` tem 20 chaves | ✅ |
| arquivos varridos | 1681 | 1681 | ✅ |

O conjunto de 20 nomes é idêntico ao de `sameNameDifferentNumber`; os valores por nome
também (ex.: `FEA_CMD_SET_RESERT` = [1,2,26] nos dois). O scan é independente (parser
próprio, com herança resolvida), então a coincidência exata é a validação.

Números que só este scan produz: 525 linhas de tabela após herança, 11 mapas distintos,
28 colisões de **valor** (27 entre famílias), 2 pares de tabelas idênticas.

---

## 5. O que foi verificado à mão (amostragem)

- `1ce4de03.js` offset 2085 → `FEA_CMD_SET_RESERT=1;` (e `fde61d29.js` 130 →
  `FEA_CMD_GET_REV=128;`), conferido com `dd`.
- `64cb1bcf.js` declara **quatro** constantes: `GET_REV=240`, `GET_RF_VERSION=128`,
  `SET_REPORT=4`, `GET_REPORT=132` — as duas últimas só confirmam a base, mas explicam por
  que `128` no MK825 é RF e não revisão.
- `fde61d29.js` tem `SET_DOWNCOUNT=85` **e** `GET_DOWNCOUNT=85` na mesma tabela: colisão
  intra-variante, registrada em `value_collisions` com `cross_variant: false`.
- `a44a7b2b.js` e `ae1e47c4.js` produzem tabelas idênticas (48 linhas); `f756a515.js` e
  `9444a0a4.js` também (17 linhas). Confirmado comparando as tuplas ordenadas
  `(nome, opcode)` — `counts.identical_table_groups`.
- `SET_REPORT` é taxa de polling: o `switch` em `1ce4de03.js` mapeia 1000/500/250/125 Hz
  para os códigos 1..6 do payload, e `fde61d29.js` usa 1/2/4/8. `SET_KBOPTION` carrega
  SO/FN/anti-mistouch/RTS/WASD (`e[1..5]` em `setKBOption`).

---

## 6. Reprodução

```bash
cd re/impl/variants
python3 tools/scan_tables.py     # imprime os 13 e grava _scan.json
python3 tools/gen_artifacts.py   # grava variants.json, models.json, src/data.rs
python3 tools/verify_evidence.py # 525 linhas: snippet == bytes do chunk citado
cd protocol-variants && cargo test --offline   # 23 unit + 1 doc-test
```

`tools/verify_evidence.py` já rodou: **525 linhas conferidas, 0 divergências** — cada
`snippet` é literalmente `chunk[byte_offset : byte_offset+len]`, e o valor da tabela
aparece no snippet.

`tools/scan_tables.py` e `tools/gen_artifacts.py` não escrevem fora de `re/impl/variants/`.
