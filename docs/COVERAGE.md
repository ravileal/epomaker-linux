# Cobertura total

Documento gerado por `tools/merge-coverage.py` a partir dos oito JSONL de `re/analysis/coverage/`. Não editar à mão: qualquer número abaixo sai do registro consolidado `items.jsonl`.

## Números

- total de itens: **4000**

| status | itens |
|---|---:|
| COVERED | 2656 |
| PARTIAL | 321 |
| MISSING | 11 |
| OUT_OF_SCOPE | 1012 |

Lacuna real (**MISSING + PARTIAL**): **332** itens (11 MISSING + 321 PARTIAL), **11.1%** do total sem os OUT_OF_SCOPE (332/2988).

## Por arquivo (8 camadas)

| arquivo | JSONL | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---|---:|---:|---:|---:|---:|
| ui-string | [ui-string.jsonl](../re/analysis/coverage/ui-string.jsonl) | 1589 | 862 | 41 | 2 | 684 |
| ui-component | [ui-component.jsonl](../re/analysis/coverage/ui-component.jsonl) | 599 | 371 | 12 | 0 | 216 |
| service | [service.jsonl](../re/analysis/coverage/service.jsonl) | 96 | 33 | 2 | 0 | 61 |
| format | [format.jsonl](../re/analysis/coverage/format.jsonl) | 63 | 30 | 9 | 0 | 24 |
| field | [field.jsonl](../re/analysis/coverage/field.jsonl) | 66 | 50 | 14 | 0 | 2 |
| wire | [wire.jsonl](../re/analysis/coverage/wire.jsonl) | 285 | 17 | 240 | 9 | 19 |
| route | [route.jsonl](../re/analysis/coverage/route.jsonl) | 19 | 10 | 3 | 0 | 6 |
| model | [model.jsonl](../re/analysis/coverage/model.jsonl) | 1283 | 1283 | 0 | 0 | 0 |

## Por camada declarada na linha

| camada | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---:|---:|---:|---:|---:|
| default | 10 | 10 | 0 | 0 | 0 |
| field | 34 | 20 | 14 | 0 | 0 |
| format | 15 | 6 | 1 | 0 | 8 |
| iede | 9 | 1 | 0 | 0 | 8 |
| interaction | 15 | 13 | 0 | 0 | 2 |
| model | 1283 | 1283 | 0 | 0 | 0 |
| persist | 13 | 5 | 4 | 0 | 4 |
| route | 19 | 10 | 3 | 0 | 6 |
| serialvalid | 16 | 8 | 4 | 0 | 4 |
| service | 96 | 33 | 2 | 0 | 61 |
| ui-component | 599 | 371 | 12 | 0 | 216 |
| ui-string | 1589 | 862 | 41 | 2 | 684 |
| validation | 17 | 17 | 0 | 0 | 0 |
| wire | 285 | 17 | 240 | 9 | 19 |

## MISSING, por área e por quê

### ui-string

**chunk `b277685f.js`** — 2 itens

- `string.sensitive` (Sensitive) — preset 'Sensitive' do fornecedor: nossos três presets são Comfort/Game/Office (SENSITIVITY_PRESETS) e o modo Sensitive do codec é o do preset Office — não há entrada com esse nome
- `string.ultimate_lighting_atmosphere` (Ultimate Lighting Atmosphere) — efeito de atmosfera do fornecedor sem par entre as 26 identidades do codec (royuan_codec::effects::Effect); a aba não inventa modo

### wire

**família `ch585-mouse`** — 2 itens

- `wire.ch585-mouse.46.82819faf.1.4025` (SET_KEY_TRAVEL) — semântica não determinada — falta captura do fornecedor
- `wire.ch585-mouse.99.45d53ea9.1.171` (GET_KEY_MODULE) — semântica não determinada — falta captura do fornecedor

**família `ch585-receptor`** — 1 item

- `wire.ch585-receptor.af.fb90a2fd.1.3747` (GET_MENU) — semântica não determinada — falta captura do fornecedor

**família `pan1080-mouse`** — 2 itens

- `wire.pan1080-mouse.55.fde61d29.1.12097` (FEA_CMD_SET_DOWNCOUNT) — semântica não determinada — falta captura do fornecedor
- `wire.pan1080-mouse.ad.700c063d.1.175` (FEA_CMD_GETOLED_VERSION) — semântica não determinada — falta captura do fornecedor

**família `royuan-gen2`** — 4 itens

- `wire.royuan-gen2.05.9fc7ce46.1.233` (FEA_CMD_SET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.1ce4de03.1.31413` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.9fc7ce46.1.359` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.fa4a56e0.1.201` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor

## Veredito

**Nenhum item sem linha.** Os oito extratores regeneram o consolidado item a item (4000 itens), todo `ours` de COVERED/PARTIAL aponta para caminho ou símbolo existente no repositório, todo OUT_OF_SCOPE tem motivo e nenhum `id` se repete.
