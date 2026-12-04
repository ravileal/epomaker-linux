# Cobertura total: registro único de itens, sem lacuna não mapeada

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development.
> Uma camada por agente; nenhum agente toca o arquivo de outro.

**Goal:** substituir as coberturas parciais (fio, telas) por um registro único em que
**todo item extraível da fonte** tem ID, evidência e status — e um verificador que
falha quando aparece item novo sem linha.

**Architecture:** um JSONL por camada, gerado por extrator próprio
(`tools/extract-layer-<camada>.py`), consolidado em `re/analysis/coverage/items.jsonl`
por um merge determinístico; `tools/coverage-all.py` re-extrai e reprova em qualquer
divergência. Esquema em `re/analysis/coverage/SCHEMA.md`.

**Tech Stack:** Python (extração), JSONL (registro), Rust workspace (evidência do nosso
lado), bundle minificado do fornecedor (fonte).

**Spec:** `re/analysis/coverage/SCHEMA.md`, `docs/INVENTORY.md`, `docs/PROTOCOL-MAP.md`.

## Global Constraints

- Status só: `COVERED`, `PARTIAL`, `MISSING`, `OUT_OF_SCOPE`. Fora disso, reprova.
- `source` obrigatório em todo item; `ours` obrigatório em `COVERED`/`PARTIAL`; `reason`
  obrigatório em `OUT_OF_SCOPE` e `PARTIAL`.
- `ours` tem de existir no repositório: caminho real e, quando símbolo, presente no arquivo.
- Nenhuma lista digitada à mão no verificador: ele lê os JSONL e os extratores.
- Extrator é idempotente: rodar duas vezes dá o mesmo arquivo (ordem por `id`).
- Nada de número agregado sem lista: toda contagem do relatório sai do JSONL.
- Nenhuma escrita em hardware nova; cobertura é leitura e mapeamento.

## Review Focus

- Item que só existe em runtime (texto vindo de servidor, label montada por concatenação)
  não aparece no bundle: tem de entrar como `MISSING` com `reason`, nunca sumir.
- Componente de biblioteca não é item de produto: classificar `component.*` como
  biblioteca e excluir do denominador com motivo, sem apagar a linha.
- `PARTIAL` é a categoria que mais esconde lacuna: exige `reason` dizendo o que falta.
- Texto nosso em PT-BR não é equivalente automático do texto do fornecedor: `COVERED`
  exige símbolo/função que executa a mesma ação, não string parecida.
- Duas camadas podem descrever o mesmo item (ex.: botão de calibração e comando 0x1C):
  manter as duas linhas, ligadas por `related_id`, sem fundir à força.

## Camadas e extratores

| camada | prefixo | fonte | conta esperada |
|---|---|---|---|
| wire | `wire` | pontos de envio do bundle | 285 |
| route | `route` | `ui.json route_list` | 19 |
| component | `component` | funções JSX do bundle | 598 |
| string | `string` | 19 arquivos de i18n | 1589 |
| service | `service` | gRPC + HTTP do fornecedor | 61 |
| port/url/exec | `port`,`url`,`exec` | `services.json` | 9+17+9 |
| format/persist/iede/default/serialvalid | idem | `formats.json` | 15+13+9+10+16 |
| field | `field` | `models.json` (34 campos) | 34 |
| interaction | `interaction` | `ui.json` | 15 |
| validation | `validation` | `ui.json` | 17 |
| model | `model` | catálogo do fornecedor | 1283 |

## Onda 1 — extração por camada (5 agentes, arquivos disjuntos)

- [ ] A1 `ui-strings` → `tools/extract-layer-ui-strings.py` + `coverage/ui-string.jsonl`
      (1589 chaves, 3 diálogos nomeados) com status apurado por busca de símbolo nosso.
- [ ] A2 `ui-components` → 598 componentes, com `reason` de biblioteca e `related_id`.
- [ ] A3 `services` → 61 métodos + 9 portas + 17 URLs + 9 executáveis.
- [ ] A4 `formats` → 63 itens (15+13+9+10+16) item a item, com o que temos por item.
- [ ] A5 `field+interaction+validation` → 34 + 15 + 17.

## Onda 2 — merge e verificador

- [ ] `tools/merge-coverage.py`: junta os JSONL, deduplica por `id`, ordena, checa enum
      e campos obrigatórios; escreve `coverage/items.jsonl` e o resumo por camada.
- [ ] `tools/coverage-all.py`: roda todos os extratores em memória, compara conjuntos de
      `id` com o consolidado e reprova em (a) item sem linha, (b) linha sem item,
      (c) `ours` inexistente, (d) status fora do enum, (e) `reason` faltando.

## Onda 3 — relatório e reconciliação

- [ ] `docs/COVERAGE.md`: total por camada e por status, com o link do JSONL; a frase
      "nenhum item sem linha" só entra se o verificador passar.
- [ ] Reconciliação com `docs/INVENTORY.md` e `docs/PROTOCOL-MAP.md`: os totais têm de
      bater com o consolidado; onde não bater, o documento se corrige.
- [ ] Recalcular a lacuna real (itens `MISSING` + `PARTIAL`) e comparar com o número
      anterior (52 de 1.695) dizendo exatamente o que mudou no denominador.
