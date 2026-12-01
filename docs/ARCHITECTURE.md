# Arquitetura: por que isto funciona para todos os modelos

## O achado que define o projeto

O app do fornecedor **não tem código por modelo**. Cada registro de dispositivo
aponta para uma classe de configuração cujo construtor só atribui dados:

```js
OE = class extends DE {
  constructor(e) {
    super(e),
    this.keyboardLayout = hC,
    this.macroUpdateStrategy = Qn.DEVICE_ONLY,
    this.oledConfig.isSupportOLED = !0;
  }
}
```

Quem implementa comando é um conjunto de **módulos de protocolo compartilhados**,
escolhidos por flags do modelo (`deviceConfigProtocol`, `ledProtocol`,
`keyMappingProtocol`, `macroProtocol`, `oledProtocol`, `fanProtocol`,
`magneticAxisProtocol`…), e cada módulo declara o vocabulário que fala:

```js
this.protocolId = `vendor-a-macro-v1`;
this.supportedModels = [`compact-84`, `vendor-a-pro`, `vendor-a-lite`];
this.setMacroCmd = n?.setMacro ?? qc.SET_MACRO;
```

Ou seja: **N modelos = dados; M famílias = código**, com N ≫ M. Um driver Linux
que replique esse desenho cobre o catálogo inteiro sem escrever nada por modelo.

## O que este repositório replica

| Camada do fornecedor | Aqui | Fonte |
|---|---|---|
| array de dispositivos no bundle | `crates/epomaker-registry/data/inventory.json` (71 registros) | `re/tools/parse_registry.py` |
| construtor de cada modelo (flags, layout, perfil) | `data/model-config.json` | `re/tools/extract_models.py` |
| tabelas de comando (`kF`, `_F`, `qk`, `Z`, `kz`…) | `data/opcodes.json` (125 entradas nomeadas) | `re/tools/extract_opcodes.py` |
| módulos de protocolo compartilhados | `crates/epomaker-hid` (transporte + checksums + relay) | este repo |
| escolha do módulo por modelo | `Family` + `ModelConfig` | este repo |
| seleção da coleção HID | `discovery::pick_config_collection` | candidatos lidos do registro |

Nada disso tem `match` por nome de teclado. A única coisa específica de modelo
são **dados**, e os dados vêm do próprio bundle, regeneráveis por script.

## Como um modelo novo passa a ser suportado

1. Baixar o bundle do hub e rodar os três extratores (comando no `README`).
2. Se o modelo usa uma família já implementada: **acabou**, sem código novo.
3. Se traz uma família nova (`protocolId` inédito): implementar um módulo de
   protocolo — um por família, não por modelo.

## Cobertura por família

| Família | Modelos no hub | Código necessário |
|---|---|---|
| ROYUAN yc500 / gen2 (comandos colidem) | 22 | transporte + tabela de opcodes (feito) |
| QMK/VIA | 10 | protocolo público: `0xFF60/0x61`, 32 B, comandos 1–21 |
| ROYUAN CH585 8K (mouses) | 7 | RE pendente da variante v2 |
| 睿联威 (hall-effect) | 4 | RE pendente (coleção `0xFF1B/0x91`) |
| Nex / YXT (mouses) | 2 | SDK do方案商 |
| Sonix SN32F2xx (fora do hub) | — | port de 3 projetos públicos |

## Política de segurança

Read-only por construção. O binário não contém `SET_*`; opcodes destrutivos
(`FLASH_ERASE`, entry de bootloader, reset de fábrica) existem apenas como
constantes nomeadas na tabela, para documentação. Quando a escrita entrar, ela
nasce com o invariante `backup → write → read-back → restore`.
