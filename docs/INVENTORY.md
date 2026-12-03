# Inventário do software oficial — EPOMAKER Driver v4

**Data:** 2026-12-03 · **Alvo:** EPOMAKER Driver v4 3.2.31 (Electron 22, Windows) e os binários auxiliares em `re/vendor/`.

**O que este documento é.** O inventário do que o software oficial faz: as telas que oferece, os processos e serviços que sobe, os modelos que conhece, os formatos que lê e grava, e os comandos que fala no fio. Cada número foi medido nos artefatos do fornecedor, não estimado.

**O que este documento NÃO é.** Não é plano de implementação, não é backlog e não é promessa de paridade. Ele descreve o lado do fornecedor; a nossa cobertura aparece só como contraste, para dizer o que já existe do nosso lado e o que falta — com a razão de cada lacuna.

**Método.** Cada camada tem manifesto e script de conferência: os manifestos ficam em `re/analysis/inventory/*.json` e `tools/inventory-count.py` relê os quatro do fornecedor mais a tabela do mapa de protocolo, recalcula toda contagem a partir das listas e falha se um manifesto faltar, se um campo de contagem divergir do tamanho da lista correspondente ou se este documento citar um número diferente do calculado. O lado nosso — métodos JSON-RPC do daemon, itens da camada de formatos, registro, páginas de GUI e total de testes — fica em `re/analysis/inventory/project.json`. O protocolo tem contador próprio, `tools/protocol-map-count.py`; aqui só se repete o que os dois fecham.

## Tabela consolidada — todas as contagens medidas

<!-- BEGIN contagens -->
| camada | métrica | valor |
|---|---|---|
| UI | rotas do app | 19 |
| UI | componentes | 598 |
| UI | funções JSX | 597 |
| UI | chunks JS varridos | 75 |
| UI | chaves i18n canônicas | 1589 |
| UI | entradas i18n | 30184 |
| UI | arquivos de idioma | 19 |
| UI | menus | 10 |
| UI | interações | 15 |
| UI | validações de interface | 17 |
| SERVIÇOS | executáveis do vendor | 9 |
| SERVIÇOS | serviços gRPC | 7 |
| SERVIÇOS | métodos gRPC | 40 |
| SERVIÇOS | endpoints HTTP | 21 |
| SERVIÇOS | portas TCP | 9 |
| SERVIÇOS | URLs externas | 17 |
| MODELOS | modelos do fornecedor | 1283 |
| MODELOS | modelos no nosso registro | 1342 |
| MODELOS | campos no fornecedor | 34 |
| MODELOS | campos nossos | 32 |
| MODELOS | com eixo magnético | 619 |
| MODELOS | com RT declarado | 184 |
| MODELOS | pareados por productNum | 1319 |
| MODELOS | sem par no fornecedor | 23 |
| FORMATOS | tipos de arquivo | 15 |
| FORMATOS | locais de persistência | 13 |
| FORMATOS | canais import/export | 9 |
| FORMATOS | conjuntos de defaults | 10 |
| FORMATOS | validações de serializador | 16 |
| PROTOCOLO | linhas de comando | 316 |
| PROTOCOLO | provados em hardware | 8 |
| PROTOCOLO | implementados não testados | 275 |
| PROTOCOLO | não implementados | 0 |
| PROTOCOLO | recusados com motivo | 24 |
| PROTOCOLO | não existe neste modelo | 1 |
| PROTOCOLO | semântica não determinada | 8 |
| PROTOCOLO | pares no bundle | 138 |
| PROTOCOLO | pares sem linha no mapa | 9 |
| PROTOCOLO | com frame no nosso código | 283 |
| NOSSO LADO | crates no workspace | 25 |
| NOSSO LADO | codecs de família | 6 |
| NOSSO LADO | famílias no nosso registro | 6 |
| NOSSO LADO | métodos JSON-RPC no daemon | 33 |
| NOSSO LADO | páginas de função no GUI | 11 |
<!-- END contagens -->

---

## 1. UI — o app que o usuário vê

O app é um shell Electron com 19 rotas: quinze telas de menu (teclado, Fn, iluminação, tela, mouse, perfis, conta, mais), duas rotas de teste por hash (`#/keyboard-testing` e `#/mouse-testing`), a página de boas-vindas e o modo resgate. A UI é feita de componentes JSX espalhados por chunks carregados sob demanda; o texto vem de um dicionário com chave canônica única e 19 arquivos de idioma, um por locale.

| métrica | valor medido |
|---|---|
| rotas do app | 19 rotas |
| componentes | 598 componentes |
| funções JSX | 597 funções JSX |
| chunks JS varridos | 75 chunks |
| chaves i18n canônicas | 1589 chaves i18n |
| entradas i18n | 30184 entradas i18n |
| arquivos de idioma | 19 arquivos de idioma |
| menus | 10 menus |
| interações | 15 interações |
| validações de interface | 17 validações de interface |

Detalhe: [`re/analysis/inventory/ui.md`](../re/analysis/inventory/ui.md) (dados em `ui.json`).

### Cobertura nossa — UI

Temos um GUI nativo (Rust) com 11 páginas de função mais o shell: keymap e camada Fn, iluminação, macros, tela/OLED, mouse (DPI, polling, performance), configuração do dispositivo, backup/restore, "sobre" e as três páginas desta onda — teste de teclado, teste de mouse e configurações locais. As duas de teste são somente leitura sobre o raw HID, sem rota de escrita; a de configurações locais importa e exporta o nosso container, sem nuvem. A matriz de teclas, o editor de macro e as páginas de eixo magnético/curso são funcionais sobre o codec, sem depender do app do fornecedor.

| Implementado | Falta | Razão |
|---|---|---|
| editor de keymap e Fn, iluminação, macros, tela, mouse, configuração, backup/restore, sobre, teste de teclado e mouse (raw read-only), configurações locais (import/export do nosso container) | biblioteca e compartilhamento de perfis (键方案库), sincronia de luz entre dispositivos (灯光协同), central de conta e galeria da comunidade (个人中心/社区分享), modo resgate/atualização de firmware (救援模式) | conta/galeria dependem da nuvem do fornecedor, produto que não temos; resgate exige placa entrando em bootloader, hardware ausente; sincronia de luz exige vários dispositivos na mesma máquina e fica fora por decisão de escopo |

## 2. Serviços e rede — o que o app sobe e para onde fala

O app oficial não é um processo só: são 9 executáveis, sendo 7 serviços gRPC (6 locais em `127.0.0.1` e 1 remoto de IA), que conversam por 40 métodos gRPC e expõem 21 endpoints HTTP para a nuvem do fornecedor. As 9 portas TCP incluem as seis dos serviços locais, a do driver legado, a das APIs de nuvem e a do servidor de IA.

| métrica | valor medido |
|---|---|
| executáveis do vendor | 9 executáveis |
| serviços gRPC | 7 serviços gRPC |
| métodos gRPC | 40 métodos gRPC |
| endpoints HTTP | 21 endpoints HTTP |
| portas TCP | 9 portas |
| URLs externas | 17 URLs externas |

Detalhe: [`re/analysis/inventory/services.md`](../re/analysis/inventory/services.md) (dados em `services.json`).

### Cobertura nossa — serviços e rede

Do nosso lado há um daemon (`epomakerd`) em socket Unix, com 33 métodos JSON-RPC — 32 no array `METHODS` mais `watch.subscribe`, tratado pela conexão — e escrita só com confirmação e backup, mais a CLI. Os cinco métodos desta onda (`device.state`, `input.test`, `screen.list`, `screen.render`, `system.info`) são todos somente leitura, e a matriz em `crates/epomaker-daemon/SERVICE-MATRIX.md` classifica os 61 itens do fornecedor em 10 que já tínhamos, 8 cobertos pelos métodos novos e 43 fora de escopo. Não há TCP, não há gRPC e não há dependência de nuvem: a arquitetura de sete processos do vendor foi trocada por um processo local por decisão de escopo.

| Implementado | Falta | Razão |
|---|---|---|
| daemon em socket Unix com métodos de leitura/escrita, CLI por família, barramento de eventos, trava de escrita única, retrato de dispositivo, teste de entrada cru, lista/recorte de tela e painel de sistema (todos somente leitura) | camada gRPC-Web compatível, broker HID dedicado, captura contínua de áudio/FFT, hook global de teclado, endpoints de nuvem (share, galeria, IA) | a arquitetura de 7 serviços é decisão do vendor; replicá-la não é necessário para falar HID — troca por socket local é decisão de escopo; captura de áudio em tempo real e IA são produto que não temos; a nuvem fica fora por decisão offline-first |

## 3. Modelos — o catálogo que o app conhece

O catálogo do fornecedor tem 1283 modelos de teclado, mouse e dongle, com 34 campos no esquema; 619 têm eixo magnético e 184 declaram faixa de atuação (rapid trigger). O nosso registro tem 1342 modelos — 1283 importados do fornecedor mais 59 curados — em 6 famílias e 32 campos; 1319 linhas casam com o fornecedor pelo `productNum` e 23 não têm par.

| métrica | valor medido |
|---|---|
| modelos do fornecedor | 1283 modelos do fornecedor |
| modelos no nosso registro | 1342 modelos no nosso registro |
| campos no fornecedor | 34 campos no fornecedor |
| campos nossos | 32 campos nossos |
| com eixo magnético | 619 com eixo magnético |
| com RT declarado | 184 com RT declarado |
| pareados por productNum | 1319 pareados por productNum |
| sem par no fornecedor | 23 sem par no fornecedor |

Detalhe: [`re/analysis/inventory/models.md`](../re/analysis/inventory/models.md) (dados em `models.json`).

### Cobertura nossa — modelos

Dos 48 campos semânticos, 34 existem no fornecedor e 32 no nosso registro; 15 existem só no fornecedor (`device_type`, `fn_layer`, `fn_sys_layer`, `deadzone`, `knob_keys`, `screen_modes`, `rgb_layout`, `default_light_values`, `dpi`, `mouse_layout`, `sleep_timers`, `debounce`, `keyboard_language`, `chip_flags`, `light_sync`) e 13 só no nosso (`profiles`, `led_per_key`, `macro_count`, `macro_strategy`, `dks`, `nkro`, `battery`, `wireless_ids`, `connection_mode`, `transport_meta`, `config_class`, `protocol_ids`, `description`).

| Implementado | Falta | Razão |
|---|---|---|
| registro com 1342 modelos (1283 importados do fornecedor + 59 curados), família de protocolo por chunk, os 34 campos do fornecedor e os campos de codec (perfis, LED por tecla, macro, DKS, NKRO, bateria, IDs wireless) | campos de apresentação e de mouse que o fornecedor não publica (DPI, layout, modos de tela, teclas do knob, defaults de luz, timers, flags de chip, sincronia de luz) | o catálogo agora é importado inteiro por `tools/gen-registry.py` com paridade 1283/1283; o que falta é campo que o fornecedor não declara — inventar zero seria pior que deixar `None` |

## 4. Formatos e persistência — o que o app lê, grava e compartilha

O app oficial trabalha com 15 tipos de arquivo (firmware, atualização, imagens de tela, fontes, som, binários auxiliares), grava em 13 locais de persistência (preferências, `iot_db`, `APPVersion.json`, `Local Storage`), tem 9 canais de import/export (share de perfil e macro, galeria, efeito gerado por IA) e 10 conjuntos de defaults de fábrica, com 16 validações de serializador.

| métrica | valor medido |
|---|---|
| tipos de arquivo | 15 tipos de arquivo |
| locais de persistência | 13 locais de persistência |
| canais import/export | 9 canais import/export |
| conjuntos de defaults | 10 conjuntos de defaults |
| validações de serializador | 16 validações de serializador |

Detalhe: [`re/analysis/inventory/formats.md`](../re/analysis/inventory/formats.md) (dados em `formats.json`).

### Cobertura nossa — formatos e persistência

O nosso backup é um container próprio (`.epbak`): texto puro com versão na primeira linha e no corpo, hash SHA-256 do arquivo e hash por seção, migração v0→v1 e recusa de versão futura. O daemon grava, compara e restaura esse arquivo; não há leitura dos formatos de imagem do vendor nem gravação de firmware.

A camada de formatos fecha em **22 itens** que a nossa onda podia entregar sem hardware, e **13 estão implementados**: os 10 conjuntos de defaults de fábrica (D01–D10, transcritos em `epomaker-backup/src/defaults.rs`) e as 3 dimensões de limite de imagem de tela (pixels, bytes por quadro e quadros). Os outros **9 ficam fora por nuvem/escopo** — 8 canais de import/export que dependem do servidor do fornecedor (share de perfil, macro e efeito, galeria e efeito por IA) e 1 de escopo local (importação de imagem do disco). A conta vive em código (`epomaker-backup/src/layer.rs`), então `implemented()` + `out_of_scope()` somam 22 ou o teste reprova.

| Implementado | Falta | Razão |
|---|---|---|
| container `.epbak` com schema versionado, hash de arquivo e de seção, diff e restore; exportação em três recortes (inteiro, perfil, macros); backup em diretório XDG; 10 conjuntos de defaults de fábrica; limites de imagem de tela | canais de share/galeria/IA, importação de PNG/GIF/JPG/BMP, efeitos dinâmicos, pacote `.zip` de atualização, imagem `.bin` de firmware, regras do serializador do vendor | share/galeria/IA são nuvem — produto inexistente; firmware e atualização exigem DFU e placa em bootloader — hardware ausente; imagem, fonte e som são assets da UI do vendor — decisão de escopo; as regras do serializador são dados do vendor não transcritos — escopo |

## 5. Protocolo — o que cada família fala no fio

O mapa de protocolo tem 316 linhas de comando em treze recortes de família. Desses, 8 estão provados em hardware (todos na HE65 V2, família gen2), 275 estão implementados sem teste em placa, nenhum continua sem frame, 24 são recusados com motivo, 1 não existe no modelo e 8 têm semântica não determinada. O bundle do vendor tem 138 pares `(nome, opcode)`; 9 ficaram sem linha no mapa, por escopo declarado — os 46 pares da pilha Pan1080 entraram como família própria, junto do transporte 24G/dongle e do frame de áudio A5 5A, para que todo ponto de envio do bundle tenha linha.

| métrica | valor medido |
|---|---|
| linhas de comando | 316 linhas de comando |
| provados em hardware | 8 provados em hardware |
| implementados não testados | 275 implementados não testados |
| não implementados | 0 não implementados |
| recusados com motivo | 24 recusados com motivo |
| não existe neste modelo | 1 não existe neste modelo |
| semântica não determinada | 8 semânticas não determinadas |
| pares no bundle | 138 pares no bundle |
| pares sem linha no mapa | 9 pares sem linha |
| com frame no nosso código | 283 com frame no nosso código |

Detalhe: [`docs/PROTOCOL-MAP.md`](PROTOCOL-MAP.md), conferido por `tools/protocol-map-count.py`; a origem mecânica é `re/analysis/protocol-map/raw-commands.json`. A cobertura de pontos de envio é conferida por `tools/send-coverage.py`, que resolve o primeiro byte dos 285 frames do bundle contra a tabela.

### Cobertura nossa — protocolo

283 comandos têm frame no nosso código (8 provados + 275 implementados sem prova). A lacuna não tem mais falta de frame: o que resta são três naturezas diferentes, que não se somam como se fossem uma só — bancada ausente, decisão de não enviar e dúvida de semântica.

| Implementado | Falta | Razão |
|---|---|---|
| codecs para as seis famílias, leitura/escrita com plano e verificação, 8 comandos provados na HE65 V2, frames novos das ondas B, C e D com golden contra o bundle, relógio do perfil A conferido byte a byte | 9 pares do bundle sem linha; 275 comandos sem prova em placa; 8 semânticas não determinadas; 24 recusas deliberadas | hardware ausente: só a HE65 V2 está na bancada, nenhuma outra família tem placa; escopo: o boot Nordic e o reset de fábrica ficam fora do mapa; produto inexistente: a variante SONIX não está no catálogo; recusa deliberada: 24 comandos perigosos recusam de forma tipada em vez de arriscar escrita |

---

**Testes do workspace.** `cargo test --workspace -- --list` lista **2006 testes** na data desta revisão, doctests incluídos; todos contra dublê, vetor ou simulação, nenhum em placa. O número é medido na suíte — sai da execução, não de uma cópia que envelhece.

**Veredito:** o software oficial é grande em catálogo e em UI, mas o que importa para o nosso código — comandos, campos e formatos — está medido e separado por natureza de lacuna; nenhum total deste documento é redondo por invenção, todos saem do script de conferência.
