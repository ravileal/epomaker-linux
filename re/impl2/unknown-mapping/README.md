# unknown-mapping — os 26 registros "Unknown" do registry do EPOMAKER HUB

O `crates/epomaker-registry` classifica cada registro do configurador pela
`description` em chinês que o bundle traz. 26 dos 71 registros não têm essa
descrição (ou têm o texto genérico *"Vendor A 专业键盘设备，支持背光控制和配置档切换"*),
caem em `Family::Unknown` e travam a cobertura do catálogo: sem família não dá
para dizer qual codec dirige o aparelho.

Este diretório resolve os 26 com evidência de código — nenhum por palpite — e
entrega o resultado como dados (`mapping.json`) mais um crate que responde
`family_for(vid, pid)` e prova, em teste, que nenhum registro do registry
ficou sem família.

## A cadeia da fábrica

O registro de dispositivo **não** escolhe protocolo. Ele só aponta para uma
classe de configuração (`config: new XX`), e essa classe **só atribui dados**
(`keyboardLayout`, `macroUpdateStrategy`, `oledConfig`, `sledConfig`,
`magneticAxisConfig`). Quem instancia os módulos de protocolo é um único
manager, registrado para todos os registros do array `AD`:

```
bundle.pretty.js:70014  var jD = class { static registerAll() {
bundle.pretty.js:70018    e.registerDevice(t.vendorId, t.productId, cD, t, ED)
bundle.pretty.js:68991  var cD = class {              // VendorAProtocolManager
bundle.pretty.js:68994    let n = t?.keyMappingConfig?.keyboardProtocol === `v2`
bundle.pretty.js:68997    this.keyMappingProtocol = n ? new Cx(e, this.deviceConfigProtocol)
                                                      : new qb(e, this.deviceConfigProtocol)
bundle.pretty.js:40286    qb  -> protocolId `vendor-a-keymapping-v1`
bundle.pretty.js:44083    Cx  -> extends qb, protocolId `vendor-a-keymapping-v2`
```

O mesmo `n` escolhe o resto da pilha: macro (`tC`/`px`), Fn (`Dx`/`mx`),
settings (`Fx`/`yx`), magnetic axis (`ZS`/`qS`) e RT (`qx`/`Kx`). Ou seja:
**uma única chave de dispatch** — `keyMappingConfig.keyboardProtocol === 'v2'` —
decide o conjunto inteiro de módulos. `cD.rebuildKeyboardProtocols`
(:69066-69067) repete exatamente a mesma escolha quando a identidade real é
relida depois da conexão; não há um segundo critério escondido.

### De onde vem o `v2`

A classe de config do registro não declara `keyboardProtocol` na maioria dos
casos; ela **herda** da cadeia:

| onde | o que faz |
|---|---|
| `LE` :68302, `RE` :68320, `KE` :68360 | atribuem `keyboardProtocol = 'v2'` |
| `zE` :68479 → `RE`, `BE` :68330 → `RE`, `HE` :68340 → `BE`, `UE` :68345 → `RE`, `VE` :68335 → `RE`, `WE` :68350 → `BE`, `GE` :68355 → `UE` | herdam `v2` por herança |
| `DE` :68070 / `NE` :68197 e todos os demais | não atribuem nada → teste `=== 'v2'` falha → ramo v1 |

`kD` não é classe: é `Object.assign(new NE, {...})` (:69537), logo também cai
no ramo v1.

### `supportedModels` não é o dispatcher

As strings de modelo (`compact-84`, `vendor-a-pro`, `vendor-a-lite`,
`EPOMAKER HIT`, `Epomaker Nex Pro`...) aparecem **só** como metadado de
construtor: 10 ocorrências no bundle, todas `this.supportedModels = [...]`, e
nenhum consumidor (`grep supportedModels` não devolve leitura, apenas
declaração e o rótulo i18n `supportedModelsLabel`). Quem decide o módulo é a
config do registro, não essa lista. Isso importa: procurar a família pela
string de modelo levaria a zero resultados.

## Como os 26 foram decididos

Três grupos, cada um com sua fábrica:

1. **17 teclados Vendor A** (array `AD`): `cD` decide por `keyboardProtocol`.
   Nenhuma das classes envolvidas (`OE`, `AE`, `jE`, `kE`, `ZE`, `$E`, `QE`,
   `IE`, `FE`, `qE`, `YE`, `kD`) grava `v2` — todas caem em **qb →
   `vendor-a-keymapping-v1` → família yc500**.
2. **1 clone de receptor** (`0x3151:0x5052`): `OD`/`DD` (:69526/:69508)
   expandem o `wirelessForm` do TH80 V2 (:70007) num registro extra que herda
   `config: kE` e é registrado por `jD` com `cD` → mesmo ramo v1.
3. **8 registros de mouse/controle**, com outras fábricas:
   - EM5 PRO (`Wk` :73723 → `Pk` :73536, `mouseConfig.protocolGen =
     'ch585-v2'` :73620) → `YA.registerAll` :76671 escolhe `qA` :76426; `HA`
     :76002 entra no ramo v2-real (:76005) e instancia `EA`/`KA`
     (`vendor-a-mouse-device-v2-real` :74991) → **ch585**.
   - Click 8K (`Ek` :73017, `protocolGen = 'rongyuan-v1'` :73107) → `HA` no
     ramo *"容园 v1 协议 (FEA_CMD_* / Click Lite / Click Plus)"* (:76012) →
     `Xk` (`vendor-a-mouse-device-v2` :73845) → **yc500**.
   - Nex Pro (`kj` :77353) → `jM.registerAll` :80091 com `kM` :79774 →
     `Gj` (`nex-device-v1` :78536) → **oem-sdk**.
   - HIT (`0x3151:0x5048`, registro real `$O` :72112, registrado por `tk()`
     :72215 com o manager `ek` :72124) → `KO` (`vendor-a-hit` :71318), com
     `QO` :71956 estendendo `DE` sem `v2`. A tela do HIT
     (`0x3151:0x504a`, `zD` :70062, transporte `BD` :70066) é o descritor da
     segunda interface do mesmo aparelho.

### Tabela — 17 teclados Vendor A

| # | VID:PID (registry) | modelo | config | cadeia | módulo | protocolId | família | conf. |
|---|---|---|---|---|---|---|---|---|
| 2 | `0x3151:0x5002` | EPOMAKER RT85 | `OE` | `OE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 3 | `0x3151:0x5006` | EPOMAKER Glyph | `AE` | `AE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 4 | `0x3151:0x5002` | EPOMAKER Glyph | `AE` | `AE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 5 | `0x3151:0x5002` | EPOMAKER RT100 Pro | `jE` | `jE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 8 | `0x3151:0x5006` | EPOMAKER G84 HE | `ZE`¹ | `kD → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 9 | `0x3151:0x5030` | EPOMAKER G84 HE | `ZE`¹ | `kD → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 10 | `0x3151:0x5038` | EPOMAKER HE65 V2 TMR | `ZE` | `ZE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 11 | `0x3151:0x5030` | EPOMAKER HE65 V2 TMR | `ZE` | `ZE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 12 | `0x3151:0x5038` | EPOMAKER HE75 V2 TMR | `$E` | `$E → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 13 | `0x3151:0x5030` | EPOMAKER HE75 V2 TMR | `$E` | `$E → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 14 | `0x3151:0x5054` | EPOMAKER HE75 V2 | `QE` | `QE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 15 | `0x3151:0x5038` | EPOMAKER HE75 Mag | `IE` | `IE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | medium |
| 16 | `0x3151:0x502f` | EPOMAKER HE75 Mag | `IE` | `IE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 30 | `0x39ab:0x9016` | EPOMAKER G84 HE JIS | `FE` | `FE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 35 | `0x3151:0x5029` | EPOMAKER HE68 Lite | `qE` | `qE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 36 | `0x3151:0x502d` | EPOMAKER HE68 Mag | `YE` | `YE → NE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 37 | `0x3151:0x5056` | EPOMAKER TH80 V2 | `kE` | `kE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |

¹ o registry diz `ZE`, mas o registro real em `:69634` usa `config: kD`
(:69644). As duas classes derivam de `NE` sem `v2`, então a família não muda.

### Tabela — 9 registros fora da fábrica de teclado

| # | VID:PID (registry) | modelo | config | cadeia | módulo | protocolId | família | conf. |
|---|---|---|---|---|---|---|---|---|
| 38 | `0x3151:0x5052` | *(sem nome)* — receptor do TH80 V2 | `kE` | `kE → DE` | `qb` :40286 | `vendor-a-keymapping-v1` | **yc500** | high |
| 39 | `0x3151:0x5048` | *(sem nome)* — HIT | `QO` | `QO → DE` | `KO` :71318 | `vendor-a-hit` | **yc500** | medium |
| 40 | `0x3151:0x504a` | *(sem nome)* — tela do HIT | — | `BD` :70066 | `BD` :70066 | `vendor-a-hit` (tela) | **yc500** | medium |
| 41 | `0x3151:0x503a` | EPOMAKER EM5 PRO | `Wk` | `Wk → Pk` | `qA` :76426 | `vendor-a-mouse-device-v2-real` | **ch585** | high |
| 42 | `0x3151:0x5040` | EPOMAKER EM5 PRO (2.4G) | `Wk` | `Wk → Pk` | `qA` :76426 | `vendor-a-mouse-device-v2-real` | **ch585** | high |
| 47 | `0x3151:0x402a` | EPOMAKER Click 8K | `Ek` | `Ek` | `HA` :76002 | `vendor-a-mouse-device-v2` | **yc500** | high |
| 48 | `0x3151:0x402d` | EPOMAKER Click 8K (2.4G) | `Ek` | `Ek` | `HA` :76002 | `vendor-a-mouse-device-v2` | **yc500** | high |
| 53 | `0x3554:0xf515` | Epomaker Nex Pro | `kj` | `kj` | `kM` :79774 | `nex-device-v1` | **oem-sdk** | high |
| 54 | `0x3554:0xf517` | Epomaker Nex Pro (2.4G) | `kj` | `kj` | `kM` :79774 | `nex-device-v1` | **oem-sdk** | high |

Resultado: **22 yc500, 2 ch585, 2 oem-sdk, 0 unresolved**.

## Por que essa regra vale: calibração

A mesma regra (`keyboardProtocol` → `qb`/`Cx`) foi aplicada aos registros que o
registry **já** classifica e o resultado bate 14/14 modelos, sem divergência:

| modelo | config | keyboardProtocol | família pela descrição | fecha? | linha |
|---|---|---|---|---|---|
| KiiBOOM Cybrix30 | `PE` | v1 | yc500 | ok | :69565 |
| EPOMAKER RT75 | `ME` | v1 | yc500 | ok | :69626 |
| EPOMAKER HE75 Mag | `LE` | v2 | gen2 | ok | :69729 |
| KiiBOOM Phantom 81 V4 | `RE` | v2 | gen2 | ok | :69743 |
| KiiBOOM Phantom 64 | `zE` | v2 | gen2 | ok | :69757 |
| KiiBOOM Phantom 98 | `BE` | v2 | gen2 | ok | :69771 |
| KiiBOOM Phantom 68 | `VE` | v2 | gen2 | ok | :69785 |
| KiiBOOM Phantom 21 | `HE` | v2 | gen2 | ok | :69799 |
| KiiBOOM Phantom 81 V2 | `UE` | v2 | gen2 | ok | :69813 |
| KiiBOOM Phantom 81 V3 | `GE` | v2 | gen2 | ok | :69827 |
| KiiBOOM Breeze 75 | `WE` | v2 | gen2 | ok | :69855 |
| EPOMAKER HE60 Wireless | `XE` | v1 | yc500 | ok | :69868 |
| EPOMAKER HE108 | `eD` | v1 | yc500 | ok | :69918 |
| KiiBOOM Cybrix 29 | `KE` | v2 | gen2 | ok | :69937 |

Todo aparelho que o vendor descreve como "YC500 V2"/"容园 v2" resolve para uma
cadeia que grava `v2`; todo aparelho descrito como "容园 v1" resolve para uma
cadeia que não grava. É essa correspondência 14/14 que autoriza usar a mesma
chave nos 13 teclados sem descrição.

## Defeitos do registry que apareceram no caminho

`re/tools/parse_registry.py` casa `{vendorId, productId` e lê uma janela de
4000 caracteres, então algumas linhas herdam `productId`/`configClass` do
vizinho. Isso não muda nenhuma família (as classes vizinhas derivam do mesmo
tronco), mas fica registrado em `notes` de cada entrada e em
`calibration.excludedParserArtifacts`:

| # | modelo | PID herdado |
|---|---|---|
| 1 | EPOMAKER RT85 | `0x5026` (receptor do Cybrix30) |
| 6 | EPOMAKER RT75 | `0x5006` |
| 17 | EPOMAKER HE75 Mag | `0x502b` (receptor do HE75 Mag v1) |
| 28 | EPOMAKER HE60 Wireless | `0x5038` |
| 31 | EPOMAKER HE108 | `0x5038` |
| 33 | KiiBOOM Cybrix 29 | `0x5038` |
| 45 | EPOMAKER Click Lite | `0x5031` |

Consequência prática: **VID:PID não identifica modelo**. `0x5038` hospeda
HE65/HE75 V2 TMR (v1) *e* Cybrix 29 (V2); `0x4015` hospeda toda a linha Phantom
V2, separada só pelo `productNum` lido na identidade (`sD` :68985,
`productFallback`). Por isso o crate expõe `families_for(vid, pid)` além de
`family_for`, e o teste `colisao_de_pid_fica_visivel` fixa esse comportamento.

## O que não fecha (e por quê)

Nenhum dos 26 ficou `unresolved`. Dois ficaram em confiança **medium**, e a
razão é explícita:

- **`0x3151:0x5048` (HIT)** — o módulo está estabelecido (`KO`,
  `vendor-a-hit`, :71318), mas o HIT não usa `qb`: tem camada de comandos
  própria sobre o mesmo quadro v1 de 64 bytes com header `0x8F`
  (`ND`/`PD` :70034) e config `QO` que estende `DE` sem `v2`. Chamar de yc500
  é correto no transporte, não no nome do módulo de keymapping.
- **`0x3151:0x504a`** — não é linha de modelo, é o descritor da interface de
  tela do HIT (`zD` :70062; `BD` :70066 exige identidade de produto 3918 em
  :70079). A família vem do aparelho-pai, não de um `config` próprio.

Os três registros sem nome (`0x5052`, `0x5048`, `0x504a`) não são modelos
novos: são o clone de receptor gerado por `OD`/`DD` e dois descritores de
interface que o parser capturou como registro.

## Conteúdo e uso

```
mapping.json              # 26 entradas + fábrica + calibração (fonte da verdade)
scripts/gen_mapping.py    # regenera mapping.json a partir do bundle (sem edição manual)
src/lib.rs                # crate: Family, Mapping, family_for, unmapped, testes
Cargo.toml                # std + serde/serde_json, standalone ([workspace] próprio)
```

```bash
python3 scripts/gen_mapping.py     # regrava mapping.json (idempotente)
cargo test                         # 11 testes
```

O crate lê o registry direto de
`crates/epomaker-registry/data/inventory.json` via `include_str!` — sem cópia,
sem drift. `unmapped()` devolve vazio; `family_for(vid, pid)` responde tanto os
26 mapeados quanto os 45 que o registry já classificava.
