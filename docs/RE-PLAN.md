# Plano de engenharia reversa — cobrir as 175 funcionalidades

Base: `docs/FEATURE-MATRIX.md` (175 linhas), `re/analysis/feature-audit/*`.
Estado de partida: 11 provadas em hardware · 62 implementadas sem teste · 14 recusadas · 71 não existem · 17 fora de escopo.

## Regras de execução

1. Nenhuma onda começa antes de a anterior produzir artefato (report com citação + vetor de conformidade).
2. Toda tarefa tem dono de caminho: dois agentes nunca editam o mesmo crate na mesma onda.
3. Toda afirmação de bytes tem citação `arquivo:linha` ou captura; o que não tiver fica `não confirmado`.
4. Escrita em placa real só depois de: backup schema 2 + plano em hex + leitura de volta.
5. Tarefa que depende de hardware ausente entra como `BLOQUEADO` e não consome onda.

## Ondas

### Onda 1 — fechar o que já temos aberto (4 tarefas paralelas)

| # | Tarefa | Escopo | Evidência | Entrega |
|---|---|---|---|---|
| 1.1 | Mouse: DPI, sensor, polling, lift-off, botões | `crates/oemsdk-codec`, `crates/ch585-codec` | WASM Nex LITE, docs Compx/Scyrox/hrtz, enum XA | frames + vetores + recusas |
| 1.2 | Tela/OLED: imagem, animação, relógio, system-info | `crates/sonix-codec` | 0x22 SET_OLEDOPTION, chunks LCD/TFT | frames de imagem + painel |
| 1.3 | gen2 na placa: perfil 0x84, Fn layer, macro delete, mapa tecla→LED | `crates/royuan-codec`, `crates/epomaker-cli` | placa real + vendor JS | leitura/escrita provada |
| 1.4 | Ritmo de música e cor de tela: opcodes por frame | somente leitura de `re/`, novo `re/analysis/features-stream` | iot_manager_rs, rhythm/screen services | opcode + payload por frame |

### Onda 2 — tornar usável o que foi descoberto (4 tarefas)

| # | Tarefa | Depende de |
|---|---|---|
| 2.1 | CLI `mouse`: dpi, polling, buttons, sensor | 1.1 |
| 2.2 | CLI `macro` (new/add/save/list/delete) + GUI | 1.3, modelo macro existente |
| 2.3 | Regra udev + instalador + docs | — |
| 2.4 | Catálogo: as 14 capacidades por modelo | 1.1, 1.3 |

### Onda 3 — serviços equivalentes aos do fornecedor (3 tarefas)

| # | Tarefa | Depende de |
|---|---|---|
| 3.1 | Ritmo de música: captura PipeWire + FFT + frames | 1.4 |
| 3.2 | Cor de tela: portal ScreenCast + média 21×6 | 1.4 |
| 3.3 | Painel OLED de sistema: hwmon/nvml/sysinfo | 1.2 |

### Onda 4 — o que só fecha com produto (BLOQUEADO)

- GX2 (headset): sem chunk de transporte e sem produto no catálogo.
- HIT / gamepad: idem.
- Dock screen: imagem não decodificada, sem dock.
- Definição: cada item fica registrado como `BLOQUEADO POR AUSÊNCIA DE PRODUTO`, com o que seria necessário.

## Critério de conclusão

Uma funcionalidade está concluída quando: (a) existe código, (b) existe vetor de conformidade byte-exato ou captura, (c) existe prova em hardware **ou** declaração explícita de que não há placa para provar. Sem (b) não sai de `não confirmado`.
