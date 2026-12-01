# Janela do extrator: duplicatas de receptor e reindexação segura

Fecha o item 1 de "Sinalizado, não corrigido" em `AUDIT-config-class.md`.

## Causa

`parse_registry.py` varria o bundle com uma janela de 4000 caracteres a partir
de qualquer `{ vendorId: N, productId: M,`. O `wirelessForm` de um registro é
um objeto aninhado que começa exatamente com esse par, então o extrator criava
uma segunda linha para o receptor 2.4G e preenchia o `name` com o registro
seguinte. Resultado: linhas cujo `productId` pertencia ao `wirelessForm` de
outro modelo.

## Correção

- `re/tools/bundle_records.py` lê o bundle casando chaves (ignorando strings e
  template literals), aceita apenas o objeto mais externo de cada registro e
  separa os campos de nível 0. O `wirelessForm` vira `wirelessVid`/`wirelessPid`
  do próprio registro.
- `re/tools/parse_registry.py` usa esse leitor, colapsa repetições reais do
  fornecedor por `(vendorId, productId, name)` e grava
  `crates/epomaker-registry/data/vendor-records.json` (todos os 62 registros
  externos, com a linha de origem) como evidência para os testes.
- Campos que o bundle não publica (`displayName`, classe do app v4, layout de
  LED, knob da HE65 V2) ficam em `crates/epomaker-registry/data/record-overrides.json`,
  indexados pela mesma identidade.
- `re/tools/rekey_mapping.py` reescreve `mapping.json` por identidade e
  `re/tools/verify_reindex.py` prova a preservação das famílias.

## Números

| métrica | antes | depois |
|---|---|---|
| registros no catálogo | 71 | 59 |
| linhas sem registro externo no bundle (duplicatas de janela) | 12 | 0 |
| pares `(vendorId, productId)` com mais de um nome | 8 | 6 |
| registros sem família | 0 | 0 |

As 12 linhas removidas eram 11 nomes duplicados (RT85 0x5026, Glyph 0x5006,
RT75 0x5006, G84 HE 0x5006, HE65 V2 TMR 0x5038, HE75 V2 TMR 0x5038, HE75 Mag
0x5038 e 0x502b, HE60 Wireless 0x5038, HE108 0x5038, Cybrix 29 0x5038) mais a
linha sem nome 0x5052 (receptor do TH80 V2). Todos os modelos continuam no
catálogo pela sua identidade real.

Os 6 pares compartilhados que restam são repetições do próprio fornecedor
(0x4015, 0x5002, 0x5030, 0x5043, 0x5045, 0x9016) e cada nome existe no bundle
com aquele par — é a exceção que o teste novo exige.

## Mapping

`mapping.json` agora é indexado por `vendorId + productId + name`
(`"keyedBy"` no arquivo). `registryIndex` continua sendo escrito, recalculado,
apenas para leitores antigos; `Registry::embedded` ignora o índice.

- 26 entradas → 20; 6 entradas eram fantasmas de janela e saíram junto com as
  linhas (Glyph/G84/HE65/HE75 V2 TMR/HE75 Mag em PIDs de receptor e a 0x5052).
- 18 entradas de confiança `high` antes → 17 reais depois (a 0x5052 não tem
  registro no fornecedor). Nenhuma mudou de família.
- 0 registros ficaram `Unknown`; a contagem de modelos resolvidos não caiu
  (59/59 depois, 71/71 antes — a queda absoluta é só a remoção das duplicatas).

## Cobertura

`tools/coverage.py` passou a consultar o mapping por identidade. Totais atuais:
59 modelos, 100% com codec — yc500 20, gen2 12, QMK/VIA 10, CH585 9, SDK 4,
Ruilianwei 4. Antes: 71 modelos, yc500 29, gen2 15 (as 12 linhas fantasmas
somavam 9 yc500 + 3 gen2); as demais famílias não mudaram.

## Pendência fora deste escopo

`crates/unknown-mapping/src/lib.rs` fixa `71` registros e `26` Unknown em testes
e documentação. O crate não é deste escopo; com o registry em 59/20 esses dois
testes precisam ser atualizados pelo dono do crate. O schema lido continua
válido (`registryIndex` presente), então o crate compila e as demais asserções
seguem passando.

## Testes

`cargo test -p epomaker-registry`: 11 passaram, 0 falharam.

- `every_catalogue_row_comes_from_a_vendor_record` — toda linha do catálogo
  precisa existir no bundle com a mesma classe e `productNum`.
- `duplicate_usb_pairs_are_repeated_by_the_vendor_source` — par compartilhado
  por nomes diferentes só passa se o bundle repetir o par com cada nome.

Reprodução:

```
python3 re/tools/parse_registry.py re/vendor/bundle.pretty.js \
  -o crates/epomaker-registry/data/inventory.json \
  --vendor-index crates/epomaker-registry/data/vendor-records.json \
  --overrides crates/epomaker-registry/data/record-overrides.json
python3 re/tools/extract_models.py re/vendor/bundle.pretty.js \
  crates/epomaker-registry/data/inventory.json \
  -o crates/epomaker-registry/data/model-config.json \
  --overrides crates/epomaker-registry/data/record-overrides.json
python3 re/tools/rekey_mapping.py crates/epomaker-registry/data/inventory.json \
  crates/unknown-mapping/data/mapping.json
python3 re/tools/verify_reindex.py
```
