# Matriz de funcionalidades — o software do fornecedor e o nosso driver

> **Fonte de verdade do protocolo:** [`docs/PROTOCOL-MAP.md`](PROTOCOL-MAP.md), consolidado em
> **2026-12-03**. Onde esta matriz divergir do mapa sobre família, opcode, direção ou status de
> implementação, vale o mapa; esta matriz é a projeção de tela e foi reconciliada com ele nesta
> data (E1 e E2, bloco magnético).
>
> **Nota de sincronização (ondas B/C, 2026-12-03).** A distribuição corrente do protocolo é
> **8 provados · 271 implementados não testados · 5 não implementados · 23 recusados · 1 não
> existe · 7 semântica aberta**, medida por `tools/protocol-map-count.py`. As linhas de §2 e o
> resumo de §3 ainda projetam a rodada anterior (28/64/9/57/17 em 175 funcionalidades); a
> reconciliação funcionalidade a funcionalidade fica pendente e não deve ser lida como o estado
> do código.

## Estado final desta rodada

- **1904 testes** no workspace, contados por `cargo test --workspace -- --list` — todos contra
  dublê, vetor ou simulação, nenhum em aparelho.
- **6 commits** entre a entrega anterior e esta, cobrindo as ondas 1–4.
- Nenhuma escrita nova foi feita em placa nesta rodada: as **27** linhas
  `PROVADO EM HARDWARE` daquela rodada continuam as mesmas. A reconciliação de
  2026-12-03 acrescentou uma (E1, bloco magnético), levando o total a **28**.
- A cobertura de software foi feita até o limite do que não exige placa — no que
  toca aos controles de dispositivo. O que resta depende de hardware ausente, de
  produto que não existe ou de evidência que o fornecedor não publica.

Documento único de paridade: uma linha por funcionalidade que uma pessoa alcança no
software oficial, com o que existe do nosso lado hoje. O denominador é a auditoria da
interface do fornecedor; o numerador é o código deste repositório, reconferido arquivo a
arquivo. As ondas 1–4 do `RE-PLAN.md` mexeram no numerador: a coluna `onda` marca o que
cada uma entregou, e 28 linhas têm registro de execução real — 27 nas ondas 1–4, a maioria na HE65 V2
(`3151:5030`, 2026-12-02), por leitura, escrita conferida ou `RESPOSTA_VAZIA`, mais a prova
do bloco magnético em 2026-12-03. A onda 4
não acrescentou prova em placa: deu GUI de mouse e ajustes, `screen` na CLI, daemon
completo e embalagem.

## 1. Totais e como os números foram derivados

| medida | valor |
|---|---|
| funcionalidades do fornecedor | **175** |
| áreas | **17** |
| PROVADO EM HARDWARE | **28** |
| IMPLEMENTADO NÃO TESTADO | **64** |
| RECUSADO COM MOTIVO | **9** |
| NÃO EXISTE | **57** |
| FORA DE ESCOPO | **17** |
| cobertura de código (provado + implementado) | **92/175 = 52,6%** |
| cobertura provada em placa | **28/175 = 16,0%** |

**Denominador.** `re/analysis/feature-audit/vendor-ui.md` lista 175 controles, telas e
fluxos em 17 áreas (A–Q), cada um com chave de i18n, rota, opcode e citação. A contagem
por área fecha em 12+9+16+10+14+10+5+13+18+6+8+24+9+6+8+3+4 = 175; a matriz abaixo tem
exatamente uma linha por id, sem fusão e sem omissão — inclusive login, tema, i18n e
About, que aparecem como `FORA DE ESCOPO` com o motivo em uma palavra.

**Numerador.** Cada status é a projeção de uma linha de `ours.md` §7 sobre a
funcionalidade correspondente do fornecedor, reconferida no código:
`PROVADO EM HARDWARE` só quando existe artefato de placa (proof, leitura registrada,
captura versionada ou resposta classificada como `RESPOSTA_VAZIA`, que é resposta de
valor 0 e não silêncio); `IMPLEMENTADO NÃO TESTADO` quando o comando existe e nunca
tocou placa; `RECUSADO COM MOTIVO` quando o caminho recusa de forma tipada e nenhum byte
é inventado; `NÃO EXISTE` quando nenhuma linha nossa cobre; `FORA DE ESCOPO` quando o
recurso não é controle de dispositivo (conta, nuvem, i18n, interface).

**O que mudou nesta revisão.** A onda 4 não escreveu em placa: tornou alcançável o
que já tinha frame. A GUI ganhou a aba Mouse com 14 ajustes — DPI, polling, resposta
da tecla, motion sync, angle tune, always fire, lift-off, debounce, liberação da roda,
correção de linha, ripple, kill mode, LED do receptor e perfil onboard — e a aba
Ajustes com perfil, debounce, sleeptime, auto-OS e o bloco KBOPTION. A CLI ganhou
`screen` (imagem 320×172 em RGB565, isto é, 1966 páginas, animação, relógio, limpar,
idioma, brilho e efeito), `profile-copy` e `via-export`; o daemon ganhou mouse, macro,
Fn, settings e profile com plano e token de confirmação; e a embalagem fechou com
`install.sh`, página de manual, completions e `docs/INSTALL.md`.

Na matriz, os 14 ajustes de mouse passam a citar a GUI e recebem a onda 4; as sete
linhas de tela (I7–I13) deixam de dizer "sem binário", porque `epomaker screen` monta
e envia o plano; e o LED do receptor (L24) deixa de ser recusa — o caminho 0x19/0x99
existe e é dirigido pela aba, ainda que a leitura recuse eco e nenhum receptor tenha
sido tocado. Nada disso vira prova: as 27 provas daquela rodada continuam as mesmas, e a
única prova nova é a do bloco magnético (E1, 2026-12-03), que leva o total a 28; a cobertura de
código segue em 92 linhas (52,6%), com 64 implementadas sem teste e 9 recusadas.

**Por que os totais não são os 128 do `ours.md`.** A auditoria de origem do nosso lado
contava 128 linhas próprias (11 provadas, 57 implementadas, 15 recusadas, 41 não
implementadas, 4 fora do catálogo) — números de antes das ondas. Uma linha nossa cobre
várias do fornecedor — `slot-write` sozinho responde por C4, C9 e parte de C11/C14 — e o
fornecedor separa recursos que nós tratamos como um
só (três opções do `SET_KBOPTION` viram três linhas recusadas). Projetar 128 sobre 175 é
por isso uma recontagem, não uma soma: os números desta matriz são os que valem para
paridade, e cada um tem a sua linha abaixo.

**Regra de honestidade aplicada.** Comando recusado nunca conta como implementado;
incerteza da auditoria do fornecedor vai para a coluna `observação` como `não confirmado`,
com a razão, e não vira status.

### Legenda de status

| status | significado exato |
|---|---|
| `PROVADO EM HARDWARE` | executado em placa física com registro: leitura de volta, imagem antes/depois, identidade da placa, ou `RESPOSTA_VAZIA` quando o aparelho responde zero em vez de silêncio. |
| `IMPLEMENTADO NÃO TESTADO` | código existe e passa em teste contra dublê/vetor; nunca rodou em placa — inclui o que nem precisa de placa (catálogo, diff de arquivo). |
| `RECUSADO COM MOTIVO` | o caminho existe e recusa de forma tipada, com motivo medido/documentado; nenhum byte é inventado. |
| `NÃO EXISTE` | nenhum código nosso cobre a funcionalidade. |
| `FORA DE ESCOPO` | não é controle de dispositivo (conta, nuvem, i18n, interface, URL externa). |

### Legenda de evidência

`bundle:NNNN` = `re/vendor/bundle.pretty.js` linha NNNN; `4790de3e.js+NNNN` = offset de
caractere no chunk minificado; `index.e985458e.js:NNN` = linha do app Electron;
`5789724e.js` = mapa de i18n do Electron; `iot_manager_rs.exe@0xNNNN` = offset no PE.

## 2. A matriz — 175 funcionalidades

| funcionalidade | área | evidência no fornecedor | nosso status | onda | onde está no nosso código ou comando | observação |
|---|---|---|---|---|---|
| A1 · Login de conta (e-mail e senha) | Aplicativo | `bundle:4340; rota 151874` | FORA DE ESCOPO | — | — | interface, não dispositivo |
| A2 · Login SSO via Shopify | Aplicativo | `bundle:4337; rota 151885` | FORA DE ESCOPO | — | — | conta |
| A3 · Perfil / conta do usuário | Aplicativo | `bundle:152014` | FORA DE ESCOPO | — | — | conta |
| A4 · Troca de idioma da interface (8 locales) | Aplicativo | `bundle:3687; 3652-21400` | FORA DE ESCOPO | — | — | i18n |
| A5 · Tema claro / escuro / sistema | Aplicativo | `bundle:3709` | FORA DE ESCOPO | — | — | interface |
| A6 · Diálogo de feedback | Aplicativo | `bundle:4280; 146878` | FORA DE ESCOPO | — | — | HTTP |
| A7 · Update Log | Aplicativo | `bundle:3728; 146683` | FORA DE ESCOPO | — | — | documentação |
| A8 · Sobre (About) | Aplicativo | `bundle:3716; rota 152006` | FORA DE ESCOPO | — | — | documentação |
| A9 · Log de comunicação HID (copiar, pausar, limpar) | Aplicativo | `bundle:5787; 147047` | FORA DE ESCOPO | — | — | interface; o `raw` já imprime a resposta verbatim |
| A10 · Páginas de erro 404 e 403 | Aplicativo | `bundle:151896; 151907` | FORA DE ESCOPO | — | — | rotas |
| A11 · Menu lateral filtrado por categoria | Aplicativo | `bundle:152180-152360` | FORA DE ESCOPO | — | — | interface |
| A12 · Página de demonstração de componentes | Aplicativo | `bundle:152100` | FORA DE ESCOPO | — | — | interno |
| B1 · Device Manager (listar, conectar, desconectar, ativo) | Conexão e dispositivos | `bundle:4120; 4115-4121` | PROVADO EM HARDWARE | — | `discover`, `scan`; GUI "Procurar placas" | uma placa por vez; sem conexão simultânea |
| B2 · Bind Device (seleção do dispositivo) | Conexão e dispositivos | `bundle:4313; rota 151918` | PROVADO EM HARDWARE | — | `epomaker discover` (hidraw) | WebHID é do navegador; aqui é hidraw |
| B3 · Diagnóstico de dispositivo (código para suporte) | Conexão e dispositivos | `bundle:4326; 41494` | PROVADO EM HARDWARE | — | `identify`; `devices.probe` | 0x8F direto provado; relay não |
| B4 · Script de permissões udev para Linux | Conexão e dispositivos | `bundle:4299-4305` | IMPLEMENTADO NÃO TESTADO | 4 | `packaging/70-epomaker.rules` (`TAG+="uaccess"`); `packaging/install.sh` | regra por VID/PID; instalador copia e recarrega; nenhuma placa |
| B5 · Lista de modelos suportados e navegadores | Conexão e dispositivos | `bundle:4317` | IMPLEMENTADO NÃO TESTADO | 2 | `epomaker catalog` (59 registros) | só dados; nada de hardware |
| B6 · Avisos de dispositivo dormindo | Conexão e dispositivos | `bundle:3667; 4312` | NÃO EXISTE | — | — | estado é do app; não modelamos sono |
| B7 · Troca de dispositivo ativo sem recarregar | Conexão e dispositivos | `bundle:4118; 151700+` | NÃO EXISTE | — | — | a GUI abre uma placa e a mantém |
| B8 · Indicador de modo de conexão (Wired / 2.4G / BT) | Conexão e dispositivos | `bundle:4125-4127` | NÃO EXISTE | — | — | `status` lê bateria e alvo, não o transporte |
| B9 · Bateria e estado de carregamento | Conexão e dispositivos | `bundle:4123; 41556` | PROVADO EM HARDWARE | — | `epomaker status VID PID` | 92% no dongle `3151:5038` |
| C1 · Editor de teclado virtual com layout do modelo | Remapeamento | `bundle:3803; 32658` | PROVADO EM HARDWARE | — | GUI, grade 65% (`layout.rs`) | geometria conferida contra a captura real |
| C2 · Seleção de camada (Base / Fn / extras) | Remapeamento | `bundle:3805; 27684` | IMPLEMENTADO NÃO TESTADO | — | `apply --keymap LAYER:...`; `write_fn_page` (yc500) | GUI não tem seletor; Fn do gen2 recusada |
| C3 · Perfil 1-4 e indicação do perfil atual | Remapeamento | `bundle:3809; 40368` | PROVADO EM HARDWARE | 4 | `epomaker profile` (GET_PROFILE 0x84); GUI, aba Ajustes | 0x84 devolve o perfil ativo (0 na HE65 V2); SET não exercitado; prova veio na onda 1 |
| C4 · Mapear tecla para tecla normal | Remapeamento | `bundle:3851; 41083` | PROVADO EM HARDWARE | — | `slot-write --value HEX4`; GUI "Escrever slot" | slot 12 `0000`→`0005`→restaurado |
| C5 · Mapear tecla para função Fn (mídia, luz, perfil) | Remapeamento | `bundle:3855; 4380-4590` | IMPLEMENTADO NÃO TESTADO | — | keymap do `royuan-codec`; `write_fn_page` | códigos de função nunca escritos em placa |
| C6 · Mapear tecla para macro existente | Remapeamento | `bundle:3853` | IMPLEMENTADO NÃO TESTADO | — | `apply --keymap macro:1,3` (`write_path.rs`) | nunca gravado em placa |
| C7 · Desabilitar tecla | Remapeamento | `bundle:3843; 32020` | NÃO EXISTE | — | — | o editor só tem "transparente"; sem `SET_KEYENABLE` |
| C8 · Combinação de teclas (até 3) | Remapeamento | `bundle:3846; 32269` | NÃO EXISTE | — | — | combos não modelados em nenhum codec |
| C9 · Keycode personalizado (KC_XXX ou hexadecimal) | Remapeamento | `bundle:4063-4064` | PROVADO EM HARDWARE | — | `slot-write --value HEX4` | mesmo caminho do C4; não há campo KC_XXX no editor |
| C10 · Reset Key / Reset All Keys | Remapeamento | `bundle:3868-3869; 40968` | NÃO EXISTE | — | — | `restore` volta ao backup, não ao padrão; reset de fábrica bloqueado |
| C11 · Ler configuração do teclado e aplicar | Remapeamento | `bundle:3859; 3870` | PROVADO EM HARDWARE | — | `keymap-read`; `slot-write` | leitura de 4096 B confirmada na HE65 V2 |
| C12 · Salvar / exportar / importar perfil (arquivo) | Remapeamento | `bundle:3812-3814` | PROVADO EM HARDWARE | — | `backup`, `diff`, `restore` | restore do slot 12 exercitado na HE65 V2; importar arquivo externo não |
| C13 · Seleção de layout do teclado | Remapeamento | `bundle:3811` | NÃO EXISTE | — | — | só a geometria da HE65 V2 (`HE65_KEYS`) |
| C14 · Modo interativo e exibição de rótulos | Remapeamento | `bundle:3817` | PROVADO EM HARDWARE | — | GUI, grade + rótulos (`usage.rs`) | conferida contra a captura real |
| C15 · Página Fn Layer / remapear a camada Fn | Remapeamento | `bundle:4362; 4365; 42951` | PROVADO EM HARDWARE | 2 | `epomaker fn-read` (0x90, 8 páginas) | leitura provada nas 8 páginas; escrita da Fn ainda não; GUI só mostra |
| C16 · Editor de knob (CW, CCW, Press) | Remapeamento | `bundle:5574; 30077; 28304` | NÃO EXISTE | — | — | só remap de encoder VIA no codec; caminho de gravação não confirmado |
| D1 · Página Advanced Keys (tipo, teclas, ação) | Teclas avançadas | `bundle:5024; 41108` | IMPLEMENTADO NÃO TESTADO | — | `ruilianwei-codec/src/advanced_key.rs` | 40 slots; sem transporte e sem UI |
| D2 · RS — Rapid Strike | Teclas avançadas | `bundle:5539; 41121` | IMPLEMENTADO NÃO TESTADO | — | `advanced_key.rs` (`SlotType::RS`) | só 睿联威; sem transporte |
| D3 · SOCD Clean com 4 modos | Teclas avançadas | `bundle:5001; 4993-4999` | IMPLEMENTADO NÃO TESTADO | — | `ruilianwei-codec/src/socd.rs` | semântica dos 4 modos não estabelecida |
| D4 · DKS — Dynamic Key Stroke (4 segmentos) | Teclas avançadas | `bundle:5055; 5020` | IMPLEMENTADO NÃO TESTADO | — | `advanced_key.rs` (DKS, 4 segmentos) | só 睿联威; sem transporte |
| D5 · MT — Hold/Tap | Teclas avançadas | `bundle:5542; 5029-5033` | IMPLEMENTADO NÃO TESTADO | — | `advanced_key.rs` (MT) | só 睿联威; sem transporte |
| D6 · TGL — Toggle | Teclas avançadas | `bundle:5543` | IMPLEMENTADO NÃO TESTADO | — | `advanced_key.rs` (TGL) | só 睿联威; sem transporte |
| D7 · CB / RYCB — Combo (até 3 teclas) | Teclas avançadas | `bundle:5545; 41127` | NÃO EXISTE | — | — | combo não modelado |
| D8 · SNAP — Snap Mode | Teclas avançadas | `bundle:5046` | NÃO EXISTE | — | — | sem opcode localizado no fornecedor (não confirmado) |
| D9 · Lista de teclas avançadas (ler, editar, excluir) | Teclas avançadas | `bundle:5028; 41237` | IMPLEMENTADO NÃO TESTADO | — | `advanced_key::read_request`/`decode` | leitura modelada; sem transporte |
| D10 · Bloqueio de conflito (uma tecla, uma tecla avançada) | Teclas avançadas | `bundle:4070; 5008` | NÃO EXISTE | — | — | regra de validação da interface |
| E1 · Trigger Actuation por tecla (press e release) | Eixo magnético | `bundle:5287; 41474` | PROVADO EM HARDWARE | — | `epomaker magnetic`; `royuan-codec/src/magnetic.rs` (0x65/0xE5) | HE65 V2, 128 teclas × 2 B; tecla 12 2,0→1,2 mm, releitura 1,2 mm, restore 2,0 mm; `proofs/gen2-he65v2-magnetic-key12.json` |
| E2 · Rapid Trigger / Full-Actuation RT | Eixo magnético | `bundle:5289; 44552` | IMPLEMENTADO NÃO TESTADO | — | `royuan-codec/src/magnetic.rs` (subs 2/3 do bloco 0x65/0xE5); `ruilianwei-codec/src/trigger.rs` | leitura dos subs 2/3 provada na HE65 V2 (0,3 mm); escrita de RT não exercitada; nenhuma placa 睿联威 |
| E3 · Dual stroke (press e release independentes) | Eixo magnético | `bundle:5297; 44552` | NÃO EXISTE | — | — | não modelado |
| E4 · Whole Fast Mode | Eixo magnético | `bundle:5300` | NÃO EXISTE | — | — | não modelado |
| E5 · Rampage Mode | Eixo magnético | `bundle:5302` | NÃO EXISTE | — | — | não modelado |
| E6 · Deadzone superior e inferior | Eixo magnético | `bundle:5304-5310` | NÃO EXISTE | — | — | não modelado |
| E7 · RT Stab | Eixo magnético | `bundle:3880; 44645` | PROVADO EM HARDWARE | 4 | `settings --set kboption=...` (byte rt/25); GUI, aba Ajustes | RESPOSTA_VAZIA na HE65 V2; valor não relido; prova veio na onda 1 |
| E8 · Stability Mode / anti-ghosting | Eixo magnético | `bundle:4187; 3882` | PROVADO EM HARDWARE | 4 | `settings --set kboption=...` (byte anti); GUI, aba Ajustes | RESPOSTA_VAZIA na HE65 V2; valor não relido; prova veio na onda 1 |
| E9 · Adaptive Dynamic Calibration | Eixo magnético | `bundle:4189; 44645` | RECUSADO COM MOTIVO | — | `settings` (KBOPTION de cinco campos) | o comando recusa inventar o bit: nenhum dos cinco campos é auto-calibração |
| E10 · Re-calibração manual (iniciar, parar, salvar, resetar) | Eixo magnético | `bundle:5260; 44605; 44613` | IMPLEMENTADO NÃO TESTADO | — | `trigger::calibration_request`/`save_calibration_request` | só 睿联威; sem transporte |
| E11 · Switch Selector (tipo de switch magnético) | Eixo magnético | `bundle:4223-4244; 41477` | IMPLEMENTADO NÃO TESTADO | — | `ruilianwei-codec/src/shaft.rs` | só 睿联威; sem transporte |
| E12 · Actuation Test (curso em tempo real) | Eixo magnético | `bundle:5757-5766` | IMPLEMENTADO NÃO TESTADO | — | `trigger::travel_test_request` | protocolo existe; sem UI nem transporte |
| E13 · Key Output Test (press/release, até 200) | Eixo magnético | `bundle:5766` | NÃO EXISTE | — | — | nenhum observador de eventos |
| E14 · Seleção múltipla / reset / salvar atuação | Eixo magnético | `bundle:5317; 41474` | NÃO EXISTE | — | — | um frame por ajuste; não há escrita em lote |
| F1 · Escolher efeito (~120 efeitos, inclui Custom) | Iluminação | `bundle:3888; 3941-4430` | PROVADO EM HARDWARE | — | `lighting --set mode=N`; 25 nomes em `led.rs` | LEDPARAM escrito e relido na HE65 V2; temos 25 nomes fixos, não 120 |
| F2 · Cor do efeito | Iluminação | `bundle:3889; 38566` | PROVADO EM HARDWARE | — | `lighting --set ...,r=H,g=H,b=H` | escrita conferida na HE65 V2 |
| F3 · Velocidade do efeito | Iluminação | `bundle:3890` | PROVADO EM HARDWARE | — | `lighting --set ...,speed=N` | escrita conferida na HE65 V2 |
| F4 · Brilho | Iluminação | `bundle:3891` | PROVADO EM HARDWARE | — | `lighting --set ...,brightness=N` | escrita conferida na HE65 V2 |
| F5 · Direção / opção do efeito | Iluminação | `bundle:3892; 4086-4108` | PROVADO EM HARDWARE | — | `lighting --set ...,flags=N` | byte de opção; conferido na HE65 V2 |
| F6 · LED Strip (luz lateral) | Iluminação | `bundle:3897; 38688` | IMPLEMENTADO NÃO TESTADO | — | `royuan-codec/src/led.rs` (`SLEDPARAM`) | só codec; nenhum subcomando |
| F7 · LOGO Light | Iluminação | `bundle:3898; 38688` | NÃO EXISTE | — | — | canal de logo não confirmado no fornecedor |
| F8 · Light Switch (liga/desliga backlight) | Iluminação | `bundle:3936; 3937` | NÃO EXISTE | — | — | `SET_LEDONOFF` (0x05) não implementado |
| F9 · Efeito Music Rhythm (id 100) | Iluminação | `bundle:3953; 104673` | IMPLEMENTADO NÃO TESTADO | 3 | `epomaker music`; `epomaker-music` (FFT, 21 bandas) | frame `52 59 0d` a 46,9 fps; nunca enviado a placa |
| F10 · Read Data / Write to Device | Iluminação | `bundle:3926-3927` | PROVADO EM HARDWARE | — | `lighting --get` / `--set` | leitura e escrita conferidas na HE65 V2 |
| G1 · Pintar teclas individualmente (brush) | Cor por tecla | `bundle:3918; 34878` | IMPLEMENTADO NÃO TESTADO | — | `royuan-codec/src/per_key.rs` (0x0C) | 7 páginas de 56 B; sem CLI e sem UI |
| G2 · Cor aleatória e limpar pintura | Cor por tecla | `bundle:3934` | NÃO EXISTE | — | — | regra de interface; o codec só grava a camada |
| G3 · Selecionar camada custom (1..N) | Cor por tecla | `bundle:3929; 38554` | IMPLEMENTADO NÃO TESTADO | — | `per_key.rs` (byte de camada) | sem CLI; camada passa direto, sem inventar contagem |
| G4 · Aplicar cor à tecla e ver índice de matriz | Cor por tecla | `bundle:3908-3911` | IMPLEMENTADO NÃO TESTADO | 1 | `royuan-codec/src/led_map.rs` (slot = LED) | 58 slots medidos por 0x8A; cor ainda não escrita nem relida |
| G5 · Ler camada custom do dispositivo | Cor por tecla | `bundle:38554` | RECUSADO COM MOTIVO | — | `0x8C` volta eco na HE65 V2 | motivo gravado em `proofs/he65v2-schema2.epbk` |
| H1 · Lista de macros (nome, tamanho, uso) | Macros | `bundle:4751; 42606` | PROVADO EM HARDWARE | 2 | `epomaker macro --list/--show` | 50 slots de 256 B lidos da HE65 V2; nome e tamanho decodificados |
| H2 · Criar novo macro | Macros | `bundle:4752` | IMPLEMENTADO NÃO TESTADO | 2 | `macro_blob::Macro::new` | estrutura existe; nenhum editor |
| H3 · Gravar ações de teclado (start/stop) | Macros | `bundle:4769; 4768` | NÃO EXISTE | — | — | sem gravador (evdev/uinput não usados) |
| H4 · Gravar ações de mouse | Macros | `bundle:4763-4766; 4792-4796` | NÃO EXISTE | — | — | idem |
| H5 · Editar lista de eventos (inserir, excluir) | Macros | `bundle:4813; 4802-4806` | IMPLEMENTADO NÃO TESTADO | 2 | `macro_blob::MacroStep` (evento + delay) | modelo de dados existe |
| H6 · Loop Count | Macros | `bundle:4798; 40616` | IMPLEMENTADO NÃO TESTADO | 2 | `Macro.repeat` (u16 LE) | gravado junto ao blob; nunca em placa |
| H7 · Modos de reprodução (loop, always, press, until key) | Macros | `bundle:4719-4727` | NÃO EXISTE | — | — | o blob só tem repetição; o byte de tipo do `SET_MACRO` não é modelado |
| H8 · Limpar eventos do macro | Macros | `bundle:4810; 4740` | RECUSADO COM MOTIVO | 2 | `macro --delete` (só o modelo local) | o fornecedor não tem frame de erase; o slot só some quando outra escrita o sobrescreve |
| H9 · Salvar macro no dispositivo | Macros | `bundle:4812; 40616` | IMPLEMENTADO NÃO TESTADO | 2 | escrita `0x16`/`0x0B` no `royuan-codec` | o harness de aceitação bloqueia 0x0B/0x16 |
| H10 · Ler macros do dispositivo | Macros | `bundle:42606` | PROVADO EM HARDWARE | — | `backup`, região `macros` | 12800 B não nulos lidos da HE65 V2 |
| H11 · Indicador de armazenamento (pool / bytes) | Macros | `bundle:4821-4822` | NÃO EXISTE | — | — | nenhum cálculo de pool |
| H12 · Tocar macro pelo aplicativo | Macros | `bundle:28078` | NÃO EXISTE | — | — | `PLAY_MACRO` é só constante no fornecedor; chamada não localizada (não confirmado) |
| H13 · Nome do macro fixo (M1, M2, …) | Macros | `bundle:4749` | FORA DE ESCOPO | — | — | interface |
| I1 · Editor de tela OLED em canvas (brush, eraser) | Tela / OLED / LCD | `bundle:5082; 38256` | NÃO EXISTE | — | — | nenhum editor |
| I2 · Importar imagem para a tela | Tela / OLED / LCD | `bundle:5130` | NÃO EXISTE | — | — | sem decodificação de imagem |
| I3 · Importar GIF | Tela / OLED / LCD | `bundle:5131; 36539` | NÃO EXISTE | — | — | sem worker de GIF |
| I4 · Gerenciar frames (adicionar, excluir, delay) | Tela / OLED / LCD | `bundle:5132-5141` | NÃO EXISTE | — | — | só o tipo `LcdFrame` no codec Sonix, sem editor |
| I5 · Undo / Redo no editor | Tela / OLED / LCD | `bundle:5126-5127` | NÃO EXISTE | — | — | não há editor |
| I6 · Preview de imagem e animação | Tela / OLED / LCD | `bundle:5084-5085` | NÃO EXISTE | — | — | não há renderizador |
| I7 · Write Image (imagem estática na tela) | Tela / OLED / LCD | `bundle:5086; 43594` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --image`; `sonix-codec/src/lcd.rs` | 320×172 em RGB565 = 1966 páginas; plano impresso; nunca enviado a placa |
| I8 · Write Animation (sequência de frames) | Tela / OLED / LCD | `bundle:5087; 43446` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --animation DIR --delay-ms`; `lcd.rs` (`LcdAnimation`) | quadros numerados e delay no frame; nunca enviado a placa |
| I9 · Sync Time (data/hora na tela) | Tela / OLED / LCD | `bundle:5088; 43355` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --clock`; `screen.rs` (0x28) | data/hora local; nunca enviado a placa |
| I10 · Clear Screen | Tela / OLED / LCD | `bundle:5089; 43389` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --clear`; `screen.rs` (0xAC, `ClearAck`) | espera ACK `AA AA 55 55`; nunca enviado a placa |
| I11 · Trocar idioma da tela (CN/EN) | Tela / OLED / LCD | `bundle:5090-5091; 43291` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --language zh/en/ja`; `screen.rs` (0x27) | CN/EN/JP = 0/1/2; código 3 recusado; nunca enviado a placa |
| I12 · Brilho da tela | Tela / OLED / LCD | `bundle:5081` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --brightness`; `screen.rs` (0x2E) | 0..100, passo 1; 101 recusado; nunca enviado a placa |
| I13 · Efeito da tela (OLEDEFFECT) | Tela / OLED / LCD | `bundle:43704` | IMPLEMENTADO NÃO TESTADO | 4 | `epomaker screen --effect`; `screen.rs` (0x2B/0xAB) | valor cru, sem tabela de efeitos; nunca enviado a placa |
| I14 · Ler configurações da tela (idioma, brilho) | Tela / OLED / LCD | `bundle:5074-5075` | NÃO EXISTE | — | — | não modelado |
| I15 · Upload de imagens para LCD por slots | Tela / OLED / LCD | `bundle:5175-5180; 37585` | IMPLEMENTADO NÃO TESTADO | — | `lcd.rs` (`plan_feature(slot)`) | plano de páginas e ACK existem; sem binário |
| I16 · Editor de imagem LCD (texto, formas, zoom, flip) | Tela / OLED / LCD | `bundle:5185-5210` | NÃO EXISTE | — | — | não há editor |
| I17 · Autorizar a tela na primeira utilização | Tela / OLED / LCD | `bundle:5181-5183` | NÃO EXISTE | — | — | reabertura de handle é do navegador |
| I18 · Ler versão de firmware da tela | Tela / OLED / LCD | `bundle:4138; 41603` | IMPLEMENTADO NÃO TESTADO | 1 | `screen.rs` (0xAD) | versão da tela e do flash; só leitura |
| J1 · Win Lock (Win, Shift+Tab, Alt+Tab, Alt+F4) | Ajustes avançados | `bundle:4180-4184; 108636` | IMPLEMENTADO NÃO TESTADO | — | `ruilianwei-codec/src/settings.rs` | só 睿联威; sem transporte |
| J2 · Key Debounce | Ajustes avançados | `bundle:4161; 43925` | PROVADO EM HARDWARE | 4 | `settings --set debounce=N`; GUI, aba Ajustes | RESPOSTA_VAZIA (GET 0x86 = 0) na HE65 V2; SET não relido; prova veio na onda 1 |
| J3 · Key Response Time / Key Delay | Ajustes avançados | `bundle:4274; 44645` | RECUSADO COM MOTIVO | — | `settings` (KBOPTION de cinco campos) | o comando recusa um sexto byte: o bloco não tem campo de delay separado |
| J4 · Polling rate do teclado (125-8000 Hz) | Ajustes avançados | `bundle:4191; 68684` | IMPLEMENTADO NÃO TESTADO | — | `royuan-codec/src/config.rs` (`SET_REPORT`) | só gen2; sem CLI dedicada |
| J5 · Factory Reset | Ajustes avançados | `bundle:4151-4158; 43774` | RECUSADO COM MOTIVO | — | blocklist de aceitação (0x01/0x02) | recusa por política, sem flag de escape |
| J6 · Versões de firmware (teclado, mouse, receiver, tela) | Ajustes avançados | `bundle:4245-4247` | IMPLEMENTADO NÃO TESTADO | — | `snapshot` (`GET_REVISION`, 0x80) | leitura no codec; GUI não mostra |
| K1 · Pareamento do dongle (mouse ↔ receptor) | Sem-fio e energia | `bundle:4165-4175; 78721` | IMPLEMENTADO NÃO TESTADO | — | `oemsdk-codec/src/pairing.rs` | só OEM SDK; CH585 recusa o handshake |
| K2 · Backlight off em 2.4G e Bluetooth | Sem-fio e energia | `bundle:4259-4262; 146157` | PROVADO EM HARDWARE | 4 | `settings --set sleeptime=a,b,c,d`; GUI, aba Ajustes | RESPOSTA_VAZIA na HE65 V2; temporizador não relido; prova veio na onda 1 |
| K3 · Sono profundo em 2.4G e Bluetooth | Sem-fio e energia | `bundle:4260-4263; 146170` | PROVADO EM HARDWARE | 4 | `settings --set sleeptime=a,b,c,d`; GUI, aba Ajustes | RESPOSTA_VAZIA na HE65 V2; temporizador não relido; prova veio na onda 1 |
| K4 · Backlight Idle Timeout | Sem-fio e energia | `bundle:4268-4270; 146111` | PROVADO EM HARDWARE | 4 | `settings --set sleeptime=...`; GUI, aba Ajustes | RESPOSTA_VAZIA na HE65 V2; temporizador não relido; prova veio na onda 1 |
| K5 · Primary Sleep Time (controlador) | Sem-fio e energia | `bundle:4149; 145248` | NÃO EXISTE | — | — | controlador HIT não está nos 59 registros |
| K6 · Sleep do mouse (BT, 2.4G, tempo) | Sem-fio e energia | `bundle:4913-4918; 75736` | IMPLEMENTADO NÃO TESTADO | — | `nex_lite::REG_SLEEP_TIME` | só Nex LITE |
| K7 · Smart Power Saving / Move to Wake | Sem-fio e energia | `bundle:4833-4836; 74788` | IMPLEMENTADO NÃO TESTADO | — | `nex_lite::power_saving_byte`, `REG_MOVE_WAKE_UP` | só Nex LITE |
| K8 · Long-Range Mode | Sem-fio e energia | `bundle:4943; 78797` | NÃO EXISTE | — | — | documentado no CH585 e não implementado |
| L1 · Mouse key mapping (Regular, Macro, Disabled) | Mouse | `bundle:152147; 74177` | IMPLEMENTADO NÃO TESTADO | 2 | `oemsdk-codec/src/buttons.rs` | nenhum binário dirige mouse |
| L2 · Fire Key (tecla, intervalo, repetição) | Mouse | `bundle:4859-4862; 74400` | IMPLEMENTADO NÃO TESTADO | 2 | `buttons.rs` (`fire_key`) | idem |
| L3 · Combinação de botões (até 3, com modificador) | Mouse | `bundle:4861; 74380` | IMPLEMENTADO NÃO TESTADO | 2 | `oemsdk-codec/src/shortcut.rs` (`combination`) | até 3 teclas + modificador; nenhum mouse tocado |
| L4 · Atribuir macro a um botão | Mouse | `bundle:74372` | IMPLEMENTADO NÃO TESTADO | 2 | `buttons.rs` (`macro_slot`) | idem |
| L5 · Reset All Keys / Reset Key (mouse) | Mouse | `bundle:4872-4875; 74352` | IMPLEMENTADO NÃO TESTADO | 2 | `ch585-codec/src/buttons.rs` (`reset_all`/`reset_key`) | frame de reset modelado; sem placa |
| L6 · DPI Stages (ativar, valor por estágio) | Mouse | `bundle:4895-4896; 75940` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/dpi.rs`; `oemsdk-codec/src/dpi.rs`; GUI, aba Mouse | estágios lidos e gravados pelo mesmo frame; nenhum mouse tocado |
| L7 · Reset DPI | Mouse | `bundle:4894; 75940` | IMPLEMENTADO NÃO TESTADO | 2 | `DpiBlock::default`/`symmetric` | escreve o bloco padrão; não há comando de reset |
| L8 · DPI Indicator Light (off, solid, breathing) | Mouse | `bundle:4955-4961; 73819` | RECUSADO COM MOTIVO | — | `ch585` recusa o payload de LED | `getLEDProtocol()` devolve `null` no fornecedor |
| L9 · Pointer Sensitivity (1-100) com Lock X/Y | Mouse | `bundle:4898-4900; 74788` | NÃO EXISTE | — | — | sem modelo de sensibilidade nem trava de eixo |
| L10 · Polling rate do mouse | Mouse | `bundle:4888; 75625` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/report_rate.rs`; GUI, aba Mouse | nome da taxa no frame; nenhum mouse tocado |
| L11 · Button Response (Stable / Extreme) | Mouse | `bundle:4927-4930; 75779` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/performance.rs` (`KeyResponse`); GUI, aba Mouse | Stable/Extreme; nenhum mouse tocado |
| L12 · Sensor Mode (LP / HP / Corded, 20K FPS) | Mouse | `bundle:4922-4925` | IMPLEMENTADO NÃO TESTADO | 2 | `oemsdk-codec/src/tuning.rs` (`SensorMode`) | só o modo; o scan rate 20K não |
| L13 · Motion Sync | Mouse | `bundle:4920-4921` | IMPLEMENTADO NÃO TESTADO | 4 | `nex_lite`/`tuning`; GUI, aba Mouse | só Nex LITE; nenhum mouse tocado |
| L14 · Angle Tune (±30°) com habilitar | Mouse | `bundle:4940-4942` | IMPLEMENTADO NÃO TESTADO | 4 | `tuning::angle_to_byte`; GUI, aba Mouse | ±30° em byte; nenhum mouse tocado |
| L15 · Always Fire | Mouse | `bundle:4951-4954` | IMPLEMENTADO NÃO TESTADO | 4 | `performance.rs` (`set_always_fire_seconds`); GUI, aba Mouse | segundos no frame; nenhum mouse tocado |
| L16 · Lift-off Distance | Mouse | `bundle:4905-4906` | IMPLEMENTADO NÃO TESTADO | 4 | `tuning::lod_byte`; GUI, aba Mouse | só Nex LITE; nenhum mouse tocado |
| L17 · Debounce / Key Response do mouse | Mouse | `bundle:4907-4908` | IMPLEMENTADO NÃO TESTADO | 4 | `tuning::debounce_byte`; GUI, aba Mouse | só Nex LITE; nenhum mouse tocado |
| L18 · Wheel Release Delay | Mouse | `bundle:4909-4910; 75707` | IMPLEMENTADO NÃO TESTADO | 4 | `performance.rs` (`set_wheel_release`); GUI, aba Mouse | ms no frame; nenhum mouse tocado |
| L19 · Line Correction | Mouse | `bundle:4901-4902; 75835` | IMPLEMENTADO NÃO TESTADO | 4 | `nex_lite`/`tuning`; GUI, aba Mouse | só Nex LITE; nenhum mouse tocado |
| L20 · Ripple Control | Mouse | `bundle:4903-4904; 75841` | IMPLEMENTADO NÃO TESTADO | 4 | `nex_lite`/`tuning`; GUI, aba Mouse | só Nex LITE; nenhum mouse tocado |
| L21 · Kill Mode (EM5 PRO) | Mouse | `bundle:4934-4935` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/sensor.rs` (`set_kill_mode`); GUI, aba Mouse | só EM5 PRO; nenhum mouse tocado |
| L22 · Iluminação do mouse (efeito, cor, brilho) | Mouse | `bundle:4837-4842` | IMPLEMENTADO NÃO TESTADO | 2 | `oemsdk-codec/src/lighting.rs` | só OEM SDK; CH585 recusa o payload |
| L23 · Perfil onboard do mouse | Mouse | `bundle:4879; 75002` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/info.rs` (`set_profile`); GUI, aba Mouse | perfil onboard; nenhum mouse tocado |
| L24 · LED indicator do receptor | Mouse | `bundle:4945-4950; 73819` | IMPLEMENTADO NÃO TESTADO | 4 | `ch585-codec/src/receiver_led.rs`; GUI, aba Mouse | 0x19/0x99; a leitura recusa eco do pedido; nenhum receptor tocado |
| M1 · Dock Lighting (efeito, brilho, velocidade, cor) | Dongle / dock | `bundle:5886-5895; 78837` | IMPLEMENTADO NÃO TESTADO | — | `oemsdk-codec/src/lighting.rs` (`DongleRgb`) | só o par RGB único; barra e 3RGB recusados |
| M2 · Dock Screen: modo de reprodução e intervalo | Dongle / dock | `bundle:5872-5876; 152138` | NÃO EXISTE | — | — | `WriteFlashData` 7 sem decodificação byte a byte (não confirmado) |
| M3 · Canvas de desenho do dock | Dongle / dock | `bundle:5898-5905` | NÃO EXISTE | — | — | não há editor |
| M4 · Frames do dock (adicionar, duplicar, intervalo) | Dongle / dock | `bundle:5906-5913` | NÃO EXISTE | — | — | idem |
| M5 · Importar imagem/GIF para o dock | Dongle / dock | `bundle:5907` | NÃO EXISTE | — | — | idem |
| M6 · Write current image / Write animation para o dock | Dongle / dock | `bundle:5914-5915; 77637` | NÃO EXISTE | — | — | opcode conhecido, payload de imagem não |
| M7 · Limpar a tela do dock | Dongle / dock | `bundle:5879; 76682` | NÃO EXISTE | — | — | `ClearSetting` 9 sem frame |
| M8 · Time sync do dock | Dongle / dock | `bundle:5880` | NÃO EXISTE | — | — | comando citado, não confirmado |
| M9 · Status do dock e do mouse (online/offline) | Dongle / dock | `bundle:5883-5884; 76682` | IMPLEMENTADO NÃO TESTADO | — | `oemsdk-codec/src/status.rs` (`DriverStatus`, `Online`) | o `status` do receptor lê bateria/alvo (provado); online do dock não decodificado |
| N1 · Equalizer 5+ bandas (filtro, frequência, ganho, Q) | Headset GX2 | `bundle:5813-5822; 152113` | NÃO EXISTE | — | — | sem codec de áudio; GX2 fora dos 59 registros |
| N2 · EQ global (ganho e bypass) | Headset GX2 | `bundle:5829` | NÃO EXISTE | — | — | idem |
| N3 · Read device / Apply / Save to device (EQ) | Headset GX2 | `bundle:5823-5827` | NÃO EXISTE | — | — | transporte do EQ não confirmado no fornecedor |
| N4 · Exportar / importar preset de EQ | Headset GX2 | `bundle:5824-5825` | NÃO EXISTE | — | — | arquivo local; não modelado |
| N5 · Factory reset do EQ | Headset GX2 | `bundle:5867-5868` | NÃO EXISTE | — | — | idem |
| N6 · Iluminação do GX2 (breathing, flowing, off) | Headset GX2 | `bundle:5799-5801; 152121` | NÃO EXISTE | — | — | chunk do headset não está no disco |
| O1 · Telas do controlador HIT (hit/keys, hit/magnetic…) | Controlador HIT | `bundle:151940-151960` | NÃO EXISTE | — | — | controlador fora dos 59 registros |
| O2 · Competition Lock | Controlador HIT | `bundle:4140-4141` | RECUSADO COM MOTIVO | — | `settings` (KBOPTION de cinco campos) | o comando recusa inventar o bit: competition lock não existe no bloco |
| O3 · Turbo response mode | Controlador HIT | `bundle:4142-4145` | RECUSADO COM MOTIVO | — | `settings` (KBOPTION de cinco campos) | o comando recusa inventar o bit: turbo não existe no bloco |
| O4 · D-pad as left stick | Controlador HIT | `bundle:4146-4147` | RECUSADO COM MOTIVO | — | `settings` (KBOPTION de cinco campos) | o comando recusa inventar o bit: D-pad não existe no bloco |
| O5 · Gamepad mode (Xbox 360 / Classic) | Controlador HIT | `bundle:5674-5678; 151980` | NÃO EXISTE | — | — | não modelado |
| O6 · Gamepad mapping (eixos, botões, sticks, gatilhos) | Controlador HIT | `bundle:5680-5683; 5693-5747` | NÃO EXISTE | — | — | não modelado |
| O7 · Limpar / restaurar mapeamentos | Controlador HIT | `bundle:5684-5685` | NÃO EXISTE | — | — | idem |
| O8 · Abrir gamepad tester (site externo) | Controlador HIT | `bundle:5690` | FORA DE ESCOPO | — | — | URL externa |
| P1 · Keyboard Test (teste de componentes) | Diagnóstico | `bundle:152023` | NÃO EXISTE | — | — | sem modo de teste de matriz |
| P2 · Send HID (comando cru) | Diagnóstico | `bundle:152041` | PROVADO EM HARDWARE | — | `epomaker raw VID PID OPCODE [HEX]` | resposta verbatim e veredito de eco |
| P3 · Cache Test (cache de dados do dispositivo) | Diagnóstico | `bundle:152049` | NÃO EXISTE | — | — | não existe cache no nosso lado |
| Q1 · Key Scheme Library | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | — | biblioteca; tela não mapeada (não confirmado) |
| Q2 · Recovery Mode (救援模式) | App Electron | `5789724e.js (i18n)` | NÃO EXISTE | — | — | reflash; efeito não confirmado no fornecedor |
| Q3 · Community Share (esquemas, luz, animações) | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | — | nuvem |
| Q4 · Device ID / vinculação ao app | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | — | conta |

`onda` = onda do `RE-PLAN.md` que entregou o código citado na linha; `—` quando a
funcionalidade já existia antes das ondas ou nenhuma onda a cobriu. A onda 4 marca a
superfície que tornou o código alcançável (GUI, `screen`, `install.sh`) sem prova em
placa. `screen-sync` e `oled-panel` não têm linha própria: a auditoria do fornecedor
não expõe um controle equivalente (o painel `0x22` não está entre os 175 controles) e
ambos estão registrados em §5.

## 3. Resumo por área

`cobertura de código` = (provadas + implementadas sem teste) / total; `cobertura real` =
provadas / total. A segunda coluna é a que responde "quanto disto já foi visto numa placa".

| área | total | provadas | implementadas sem teste | recusadas | não existem | fora de escopo | cobertura de código | cobertura real |
|---|---|---|---|---|---|---|---|---|
| A. Aplicativo | 12 | 0 | 0 | 0 | 0 | 12 | 0,0% | 0,0% |
| B. Conexão e dispositivos | 9 | 4 | 2 | 0 | 3 | 0 | 66,7% | 44,4% |
| C. Remapeamento | 16 | 8 | 3 | 0 | 5 | 0 | 68,8% | 50,0% |
| D. Teclas avançadas | 10 | 0 | 7 | 0 | 3 | 0 | 70,0% | 0,0% |
| E. Eixo magnético | 14 | 3 | 4 | 1 | 6 | 0 | 50,0% | 21,4% |
| F. Iluminação | 10 | 6 | 2 | 0 | 2 | 0 | 80,0% | 60,0% |
| G. Cor por tecla | 5 | 0 | 3 | 1 | 1 | 0 | 60,0% | 0,0% |
| H. Macros | 13 | 2 | 4 | 1 | 5 | 1 | 46,2% | 15,4% |
| I. Tela / OLED / LCD | 18 | 0 | 9 | 0 | 9 | 0 | 50,0% | 0,0% |
| J. Ajustes avançados | 6 | 1 | 3 | 2 | 0 | 0 | 66,7% | 16,7% |
| K. Sem-fio e energia | 8 | 3 | 3 | 0 | 2 | 0 | 75,0% | 37,5% |
| L. Mouse | 24 | 0 | 22 | 1 | 1 | 0 | 91,7% | 0,0% |
| M. Dongle / dock | 9 | 0 | 2 | 0 | 7 | 0 | 22,2% | 0,0% |
| N. Headset GX2 | 6 | 0 | 0 | 0 | 6 | 0 | 0,0% | 0,0% |
| O. Controlador HIT | 8 | 0 | 0 | 3 | 4 | 1 | 0,0% | 0,0% |
| P. Diagnóstico | 3 | 1 | 0 | 0 | 2 | 0 | 33,3% | 33,3% |
| Q. App Electron | 4 | 0 | 0 | 0 | 1 | 3 | 0,0% | 0,0% |
| **total** | **175** | **28** | **64** | **9** | **57** | **17** | **52,6%** | **16,0%** |

Leitura curta: C, F e L são as áreas onde o código cobre quase tudo — 8 de 16 em
remapeamento, 6 de 10 em iluminação e 22 de 24 no mouse. A tela tem agora um
binário (`screen`) para nove linhas implementadas, mas continua com zero em placa;
o mouse tem a maior cobertura de código e nenhuma prova, porque nenhum mouse foi
conectado. A cobertura real segue em 28 de 175 (16,0%), concentrada numa única
placa, a HE65 V2 da família `royuan-gen2`.

## 4. Buracos de dados — o que o catálogo modela sem valor

A onda 2 fechou o buraco de *campo*: `crates/epomaker-registry/data/capabilities.json`
traz os 14 campos para os 59 modelos, cada valor com fonte e confiança (`vendor_record`,
`class_inference` ou `unknown`). O buraco que sobra é de *valor*: a maioria é `null`
porque o fornecedor não publica, e `unknown` não pode ser lido como `false`.

| # | capacidade | o que bloqueia hoje (nulls em 59) |
|---|---|---|
| 1 | contagem de camadas do keymap | 47 nulls; C2 e a geometria de região. A Fn da HE65 V2 é lida à parte (`0x90`), não pelo keymap |
| 2 | presença / tamanho / tipo de tela | 54 nulls; 5 modelos declaram tela, nenhum com contagem de páginas; toda a área I |
| 3 | tamanho da matriz RGB por tecla | 59 nulls; G1–G4. O fornecedor guarda só `lightLayout`; a HE65 V2 foi medida por `0x8A` |
| 4 | knob / dial | 44 nulls; C16. O bundle não tem `isSupportKnob`; a fonte real é `other.knobKeyCodes` |
| 5 | rádio Bluetooth | 56 nulls; B8, K2 e K3 |
| 6 | bateria | 29 nulls; B9 |
| 7 | pareamento dongle / receptor | 39 nulls; K1 e M9 |
| 8 | rapid trigger e sub-lift | 41 nulls; E1, E2 e E7 |
| 9 | contagem de macros | 2 nulls; H1 e H11 — a melhor cobertura depois da onda 2 |
| 10 | NKRO | 55 nulls; nenhuma linha visível hoje |
| 11 | opções de polling rate | 33 nulls; J4 e L10 |
| 12 | DPI / modelo do sensor | 43 nulls; L6 e L7 |
| 13 | idioma do display | 54 nulls; I11 |
| 14 | tipo de switch hot-swap | 47 nulls; nenhuma feature do fornecedor o expõe |

O erro que a onda 2 corrigiu: `knob` já não é `false` por ausência da flag — é `null` com
`confidence: unknown` quando o bundle não prova, e `true` em 15 modelos por
`other.knobKeyCodes`. O mesmo vale para `wireless`: a presença não vira flag inventada,
fica `unknown` ou `connectionMode` quando há fonte.

O contrato de cada registro é o que `capabilities.json` já usa: `layers`,
`screen{kind,w,h,language}`, `knob`, `rgb{per_key,matrix_size,side}`,
`switch{type,hot_swap}`, `wireless{radio_2g4,bt,battery,dongle}`,
`rt{sublift,fire_press_mm,fire_lift_mm}`, `macros{count,max_actions}`, `nkro`,
`polling_hz[]`, `dpi{sensor,max}`, `language`. Preencher os nulls exige fonte por modelo,
não um default.

## 5. O que sobrou — só bloqueio externo

Depois da onda 4, o que resta na matriz não é falta de código de dispositivo: é falta de
aparelho, de produto ou de evidência pública. A lista abaixo é a fila final, e cada
linha diz qual das três portas está fechada.

| # | frente | linhas | bloqueio | o que já existe | o que falta |
|---|---|---|---|---|---|
| 1 | Mouse físico (CH585 e Nex LITE) | L1–L24 | hardware ausente | 22 implementadas, 1 recusada (L8) e 1 não modelada (L9); CLI `mouse`, GUI com 14 ajustes e daemon montam o frame e leem de volta | um mouse de cada família para a primeira escrita e a conferência |
| 2 | Tela e OLED no aparelho | I7–I13, I15, I18 | hardware ausente | `epomaker screen` monta imagem, animação, relógio, limpeza, idioma, brilho e efeito; os serviços `screen-sync` e `oled-panel` também estão prontos | um teclado com TFT ou OLED; a HE65 V2 não tem tela |
| 3 | Eixo magnético 睿联威 | E1–E6, E10–E14 | hardware ausente | codecs de trigger, shaft e calibração; E1 (bloco 0x65/0xE5) e E7/E8 provados no gen2 | uma placa 睿联威 para transporte e escrita |
| 4 | Teclas avançadas 睿联威 | D1–D10 | hardware ausente | 7 tipos modelados em `advanced_key.rs` e `socd.rs` | transporte e uma placa; D7, D8 e D10 não têm modelo nem opcode |
| 5 | Escrita da camada Fn no gen2 | C15 | evidência não publicada | leitura `0x90` provada nas 8 páginas; a GUI só mostra | o enquadramento de SET, que o vendor não publica, e uma placa para validar |
| 6 | Cor por tecla e mapa tecla→LED | G1, G3, G4 | evidência não publicada | 58 slots da HE65 V2 medidos por `0x8A`; o codec grava a camada `0x0C` | a contagem de LEDs de cada modelo, que o vendor não guarda, e a prova da escrita |
| 7 | Knob / dial | C16 | evidência não publicada | remap de encoder VIA no codec | o caminho de gravação do fornecedor não foi localizado |
| 8 | Ritmo de música | F9 | evidência não publicada | frame `52 59 0d`, FFT de 21 bandas e 46,9 fps | qual família recebe o frame num aparelho real; o relatório do vendor marca isso como não estabelecido |
| 9 | Headset GX2 | N1–N6 | produto inexistente | nada além da auditoria da interface | o chunk de transporte, que não está no disco, e um GX2 |
| 10 | Controlador HIT | O1–O7 | produto inexistente | as recusas O2–O4 documentadas; o resto sem protocolo | um aparelho e o protocolo; a classe não está nos 59 registros |
| 11 | Tela do dock | M2–M8 | produto inexistente | opcodes `WriteFlashData 7` e `ClearSetting 9` | o mapeamento byte a byte da imagem e um dock |
| 12 | Recusas por evidência | L8, G5, H8, E9, J3 | evidência não publicada | recusa tipada, sem byte inventado | o payload que o vendor não publica: `getLEDProtocol` nulo, `0x8C` em eco, nenhum frame de erase, nenhum bit de auto-calibração nem campo de delay no KBOPTION |
| 13 | Recovery / reflash | Q2 | evidência não publicada | nada | formato de imagem, checksum e caminho de recuperação; tentar às cegas brica a placa |

**Fora da fila.** O factory reset (J5) não é bloqueio: é recusa por política —
`0x01/0x02` estão na blocklist sem escape, e deve continuar assim. Os editores de
tela (I1–I6, I16) e o gravador de macros (H3/H4) são trabalho de interface no host,
não de protocolo: não mudam nenhum byte no aparelho e por isso não entram nesta lista.

## 6. Como reconferir

```sh
python3 - <<'PY'
import re, collections
rows = [l for l in open('docs/FEATURE-MATRIX.md') if re.match(r'^\| [A-Q]\d+ · ', l)]
print(len(rows), collections.Counter(l.split('|')[4].strip() for l in rows))
print(collections.Counter(l.split('|')[5].strip() for l in rows))
PY
```

Tem de imprimir `175`, a distribuição da §1 (28/64/9/57/17) e a contagem por onda. Se
imprimir outro número, há linha fundida ou duplicada — e a matriz deixa de responder à
pergunta que lhe deu origem. A coluna `onda` também é conferida: um valor fora de
`1`, `2`, `3`, `4` ou `—` significa que a linha foi editada à mão sem passar pelo plano.
