# Auditoria de `configClass` × bundle (HE65 V2 / G84 HE)

Fonte: `re/vendor/bundle.pretty.js` (HUB 1.0.3+, registros entre as linhas 69547 e
144316) e `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:365`
(ficha do app v4). Inventário auditado:
`crates/epomaker-registry/data/inventory.json` (71 linhas).

## Método

O bundle foi lido com casamento de chaves (não janela deslizante): cada objeto
`{ vendorId, productId, … }` de nível de modelo é delimitado até a chave de
fechamento, e dele se extraem `name`, `id`, `productNum`, `config: new X` e
`wirelessForm`. Depois cada linha do inventário é comparada por
`(vendorId, productId, name)`.

- 60 registros de modelo no bundle; todos os 60 aparecem no inventário.
- 57 linhas do inventário casam 1:1 com um registro do bundle.
- 14 linhas não têm registro de modelo no bundle: 11 duplicatas criadas pela
  janela do extrator a partir de `wirelessForm` (`productId` 0x5006, 0x5026,
  0x502b, 0x5023 e 0x5038) e 3 linhas sem nome (0x5052, 0x5048, 0x504a).

## Corrigido

| linha | registro | antes | depois | evidência |
|---|---|---|---|---|
| 9 | EPOMAKER G84 HE `3151:5030` | `configClass: ZE` | `kD` | `bundle.pretty.js:69644` — `config: kD` (sem `new`, por isso o extrator leu o `new ZE` do registro seguinte, o HE65 V2 em `:69652`) |
| 8 | EPOMAKER G84 HE `3151:5006` | `ZE` | `kD` | mesma duplicata de janela; classe corrigida junto com a linha 9 |
| 10 | EPOMAKER HE65 V2 TMR `3151:5038` | classe ZE, sem `productNum` | `productNum: 3417`, `displayName: HE65 V2`, `vendorConfigClass: Ry5088_MLCY_EPOMAKERHE65Pro`, `ZE` | `index.e985458e.js:365` (`id:3417`, `displayName:"HE65 V2"`, `name:"ry5088_MLCY_EPOMAKERHE65Pro"`) + `bundle.pretty.js:69652-69669` (`productNum: 3417`, `config: new ZE`) |
| 11 | EPOMAKER HE65 V2 TMR `3151:5030` | classe ZE, sem `productNum` | idem acima | idem |

O `ZE` do HE65 V2 no hub está correto (é a classe que o bundle publica); o que
faltava era o `productNum` e o nome da classe do app v4. Nenhuma outra linha
discorda do bundle: as 57 linhas casadas batem em `configClass` e `productNum`.

Capacidades do HE65 V2 em `model-config.json` (linhas 10 e 11) foram refeitas
pela cadeia `ZE -> NE -> DE`: `magneticAxis: true` (NE), `oled: false` (DE),
`sled: false` (`ZE` desliga em `bundle.pretty.js:68492`), `profileCount: 4`
(DE), layout `KT` (65%), knob (app `knobKeyCodes` + descrição "右上角旋钮") e
`ledLayoutSymbol: "b"` (`lightLayout` do app).

## Sinalizado, não corrigido

1. **Duplicatas de janela do extrator** — linhas 1 (RT85 0x5026), 3 (Glyph
   0x5006), 6 (RT75 0x5006), 8 (G84 HE 0x5006), 10 (HE65 V2 0x5038), 12
   (HE75 V2 TMR 0x5038), 15 (HE75 Mag 0x5038), 17 (HE75 Mag 0x502b), 28 (HE60
   Wireless 0x5038), 31 (HE108 0x5038), 33 (Cybrix 29 0x5038). O `productId`
   delas veio do `wirelessForm` de outro registro. Não podem ser removidas sem
   deslocar os índices posicionais que `crates/unknown-mapping/data/mapping.json`
   referencia (o crate desconhecido fixa `registryIndex` e pina `devices().len()
   == 71`), então ficam como estão e estão listadas aqui.
2. **Linhagem `NE`/`DE` do hub** — `$E`, `QE`, `IE`, `LE`, `qE`, `YE`, `kE`,
   `FE`, `XE`, `eD` não definem `keyMappingConfig.keyboardProtocol`, caem no
   ramo v1 e usam a mesma tabela `FEA_CMD_*` do `ct` do app (números do nosso
   gen2) — ver `re/analysis/he65v2/js/REPORT.md` §3. Hoje só os registros com
   classe `ZE` (HE65 V2) e o G84 HE (`kD`, por `productNum` 2959) foram
   virados para gen2; o resto continua yc500 pelo mapeamento de fábrica.
   Re-derivar esses registros exige regerar `unknown-mapping`, fora do escopo
   desta mudança.
3. **Teste do harness desatualizado** — `epomaker-acceptance`,
   `board::tests::a_catalogued_yc500_resolves_end_to_end` resolve
   `3151:5038` esperando `Yc500`, mas o primeiro registro suportado desse par
   agora é o HE65 V2 (gen2). O crate não é deste escopo; o teste precisa passar
   a usar a identidade `productNum` (3417) ou outro par yc500.
