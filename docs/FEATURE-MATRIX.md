# Matriz de funcionalidades — o software do fornecedor e o nosso driver

Documento único de paridade: uma linha por funcionalidade que uma pessoa alcança no
software oficial, com o que existe do nosso lado hoje. O denominador é a auditoria da
interface do fornecedor; o numerador é o código deste repositório, reconferido arquivo a
arquivo. Nada aqui foi gravado em placa para esta matriz — o que é prova física já estava
provado nos artefatos citados.

## 1. Totais e como os números foram derivados

| medida | valor |
|---|---|
| funcionalidades do fornecedor | **175** |
| áreas | **17** |
| PROVADO EM HARDWARE | **11** |
| IMPLEMENTADO NÃO TESTADO | **62** |
| RECUSADO COM MOTIVO | **14** |
| NÃO EXISTE | **71** |
| FORA DE ESCOPO | **17** |
| cobertura de código (provado + implementado) | **73/175 = 41,7%** |
| cobertura provada em placa | **11/175 = 6,3%** |

**Denominador.** `re/analysis/feature-audit/vendor-ui.md` lista 175 controles, telas e
fluxos em 17 áreas (A–Q), cada um com chave de i18n, rota, opcode e citação. A contagem
por área fecha em 12+9+16+10+14+10+5+13+18+6+8+24+9+6+8+3+4 = 175; a matriz abaixo tem
exatamente uma linha por id, sem fusão e sem omissão — inclusive login, tema, i18n e
About, que aparecem como `FORA DE ESCOPO` com o motivo em uma palavra.

**Numerador.** Cada status é a projeção de uma linha de `ours.md` §7 sobre a
funcionalidade correspondente do fornecedor, reconferida no código:
`PROVADO EM HARDWARE` só quando existe artefato de placa (proof, leitura registrada ou
captura versionada); `IMPLEMENTADO NÃO TESTADO` quando o comando existe e nunca tocou
placa; `RECUSADO COM MOTIVO` quando o caminho recusa de forma tipada e nenhum byte é
inventado; `NÃO EXISTE` quando nenhuma linha nossa cobre; `FORA DE ESCOPO` quando o
recurso não é controle de dispositivo (conta, nuvem, i18n, interface).

**Por que os totais não são os 128 do `ours.md`.** A auditoria do nosso lado conta 128
linhas próprias (11 provadas, 57 implementadas, 15 recusadas, 41 não implementadas, 4 fora
do catálogo). Uma linha nossa cobre várias do fornecedor — `slot-write` sozinho responde
por C4, C9 e parte de C11/C14 — e o fornecedor separa recursos que nós tratamos como um
só (três opções do `SET_KBOPTION` viram três linhas recusadas). Projetar 128 sobre 175 é
por isso uma recontagem, não uma soma: os números desta matriz são os que valem para
paridade, e cada um tem a sua linha abaixo.

**Regra de honestidade aplicada.** Comando recusado nunca conta como implementado;
incerteza da auditoria do fornecedor vai para a coluna `observação` como `não confirmado`,
com a razão, e não vira status.

### Legenda de status

| status | significado exato |
|---|---|
| `PROVADO EM HARDWARE` | executado em placa física e conferido (leitura de volta, imagem antes/depois, identidade da placa). |
| `IMPLEMENTADO NÃO TESTADO` | código existe e passa em teste contra dublê/vetor; nunca rodou em placa — inclui o que nem precisa de placa (catálogo, diff de arquivo). |
| `RECUSADO COM MOTIVO` | o caminho existe e recusa de forma tipada, com motivo medido/documentado; nenhum byte é inventado. |
| `NÃO EXISTE` | nenhum código nosso cobre a funcionalidade. |
| `FORA DE ESCOPO` | não é controle de dispositivo (conta, nuvem, i18n, interface, URL externa). |

### Legenda de evidência

`bundle:NNNN` = `re/vendor/bundle.pretty.js` linha NNNN; `4790de3e.js+NNNN` = offset de
caractere no chunk minificado; `index.e985458e.js:NNN` = linha do app Electron;
`5789724e.js` = mapa de i18n do Electron; `iot_manager_rs.exe@0xNNNN` = offset no PE.

## 2. A matriz — 175 funcionalidades

| funcionalidade | área | evidência no fornecedor | nosso status | onde está no nosso código ou comando | observação |
|---|---|---|---|---|---|
| A1 · Login de conta (e-mail e senha) | Aplicativo | `bundle:4340; rota 151874` | FORA DE ESCOPO | — | interface, não dispositivo |
| A2 · Login SSO via Shopify | Aplicativo | `bundle:4337; rota 151885` | FORA DE ESCOPO | — | conta |
| A3 · Perfil / conta do usuário | Aplicativo | `bundle:152014` | FORA DE ESCOPO | — | conta |
| A4 · Troca de idioma da interface (8 locales) | Aplicativo | `bundle:3687; 3652-21400` | FORA DE ESCOPO | — | i18n |
| A5 · Tema claro / escuro / sistema | Aplicativo | `bundle:3709` | FORA DE ESCOPO | — | interface |
| A6 · Diálogo de feedback | Aplicativo | `bundle:4280; 146878` | FORA DE ESCOPO | — | HTTP |
| A7 · Update Log | Aplicativo | `bundle:3728; 146683` | FORA DE ESCOPO | — | documentação |
| A8 · Sobre (About) | Aplicativo | `bundle:3716; rota 152006` | FORA DE ESCOPO | — | documentação |
| A9 · Log de comunicação HID (copiar, pausar, limpar) | Aplicativo | `bundle:5787; 147047` | FORA DE ESCOPO | — | interface; o `raw` já imprime a resposta verbatim |
| A10 · Páginas de erro 404 e 403 | Aplicativo | `bundle:151896; 151907` | FORA DE ESCOPO | — | rotas |
| A11 · Menu lateral filtrado por categoria | Aplicativo | `bundle:152180-152360` | FORA DE ESCOPO | — | interface |
| A12 · Página de demonstração de componentes | Aplicativo | `bundle:152100` | FORA DE ESCOPO | — | interno |
| B1 · Device Manager (listar, conectar, desconectar, ativo) | Conexão e dispositivos | `bundle:4120; 4115-4121` | PROVADO EM HARDWARE | `discover`, `scan`; GUI "Procurar placas" | uma placa por vez; sem conexão simultânea |
| B2 · Bind Device (seleção do dispositivo) | Conexão e dispositivos | `bundle:4313; rota 151918` | PROVADO EM HARDWARE | `epomaker discover` (hidraw) | WebHID é do navegador; aqui é hidraw |
| B3 · Diagnóstico de dispositivo (código para suporte) | Conexão e dispositivos | `bundle:4326; 41494` | PROVADO EM HARDWARE | `identify`; `devices.probe` | 0x8F direto provado; relay não |
| B4 · Script de permissões udev para Linux | Conexão e dispositivos | `bundle:4299-4305` | NÃO EXISTE | — | nenhuma regra udev no repositório; exige `input`/`plugdev` à mão |
| B5 · Lista de modelos suportados e navegadores | Conexão e dispositivos | `bundle:4317` | IMPLEMENTADO NÃO TESTADO | `epomaker catalog` (59 registros) | só dados; nada de hardware |
| B6 · Avisos de dispositivo dormindo | Conexão e dispositivos | `bundle:3667; 4312` | NÃO EXISTE | — | estado é do app; não modelamos sono |
| B7 · Troca de dispositivo ativo sem recarregar | Conexão e dispositivos | `bundle:4118; 151700+` | NÃO EXISTE | — | a GUI abre uma placa e a mantém |
| B8 · Indicador de modo de conexão (Wired / 2.4G / BT) | Conexão e dispositivos | `bundle:4125-4127` | NÃO EXISTE | — | `status` lê bateria e alvo, não o transporte |
| B9 · Bateria e estado de carregamento | Conexão e dispositivos | `bundle:4123; 41556` | PROVADO EM HARDWARE | `epomaker status VID PID` | 92% no dongle `3151:5038` |
| C1 · Editor de teclado virtual com layout do modelo | Remapeamento | `bundle:3803; 32658` | PROVADO EM HARDWARE | GUI, grade 65% (`layout.rs`) | geometria conferida contra a captura real |
| C2 · Seleção de camada (Base / Fn / extras) | Remapeamento | `bundle:3805; 27684` | IMPLEMENTADO NÃO TESTADO | `apply --keymap LAYER:...`; `write_fn_page` (yc500) | GUI não tem seletor; Fn do gen2 recusada |
| C3 · Perfil 1-4 e indicação do perfil atual | Remapeamento | `bundle:3809; 40368` | RECUSADO COM MOTIVO | `profile` recusa a leitura; GUI lê camadas por perfil | `0x84` devolve o próprio pedido; `SET_PROFILE` existe sem teste |
| C4 · Mapear tecla para tecla normal | Remapeamento | `bundle:3851; 41083` | PROVADO EM HARDWARE | `slot-write --value HEX4`; GUI "Escrever slot" | slot 12 `0000`→`0005`→restaurado |
| C5 · Mapear tecla para função Fn (mídia, luz, perfil) | Remapeamento | `bundle:3855; 4380-4590` | IMPLEMENTADO NÃO TESTADO | keymap do `royuan-codec`; `write_fn_page` | códigos de função nunca escritos em placa |
| C6 · Mapear tecla para macro existente | Remapeamento | `bundle:3853` | IMPLEMENTADO NÃO TESTADO | `apply --keymap macro:1,3` (`write_path.rs`) | nunca gravado em placa |
| C7 · Desabilitar tecla | Remapeamento | `bundle:3843; 32020` | NÃO EXISTE | — | o editor só tem "transparente"; sem `SET_KEYENABLE` |
| C8 · Combinação de teclas (até 3) | Remapeamento | `bundle:3846; 32269` | NÃO EXISTE | — | combos não modelados em nenhum codec |
| C9 · Keycode personalizado (KC_XXX ou hexadecimal) | Remapeamento | `bundle:4063-4064` | PROVADO EM HARDWARE | `slot-write --value HEX4` | mesmo caminho do C4; não há campo KC_XXX no editor |
| C10 · Reset Key / Reset All Keys | Remapeamento | `bundle:3868-3869; 40968` | NÃO EXISTE | — | `restore` volta ao backup, não ao padrão; reset de fábrica bloqueado |
| C11 · Ler configuração do teclado e aplicar | Remapeamento | `bundle:3859; 3870` | PROVADO EM HARDWARE | `keymap-read`; `slot-write` | leitura de 4096 B confirmada na HE65 V2 |
| C12 · Salvar / exportar / importar perfil (arquivo) | Remapeamento | `bundle:3812-3814` | IMPLEMENTADO NÃO TESTADO | `backup`, `diff`, `restore` | captura provada; importação e restore não |
| C13 · Seleção de layout do teclado | Remapeamento | `bundle:3811` | NÃO EXISTE | — | só a geometria da HE65 V2 (`HE65_KEYS`) |
| C14 · Modo interativo e exibição de rótulos | Remapeamento | `bundle:3817` | PROVADO EM HARDWARE | GUI, grade + rótulos (`usage.rs`) | conferida contra a captura real |
| C15 · Página Fn Layer / remapear a camada Fn | Remapeamento | `bundle:4362; 4365; 42951` | RECUSADO COM MOTIVO | gen2: `0x90` eco; yc500: `write_fn_page` | `GEN2_KEYMAP_LAYERS = 1`; no yc500 só código sem prova |
| C16 · Editor de knob (CW, CCW, Press) | Remapeamento | `bundle:5574; 30077; 28304` | NÃO EXISTE | — | só remap de encoder VIA no codec; caminho de gravação não confirmado |
| D1 · Página Advanced Keys (tipo, teclas, ação) | Teclas avançadas | `bundle:5024; 41108` | IMPLEMENTADO NÃO TESTADO | `ruilianwei-codec/src/advanced_key.rs` | 40 slots; sem transporte e sem UI |
| D2 · RS — Rapid Strike | Teclas avançadas | `bundle:5539; 41121` | IMPLEMENTADO NÃO TESTADO | `advanced_key.rs` (`SlotType::RS`) | só 睿联威; sem transporte |
| D3 · SOCD Clean com 4 modos | Teclas avançadas | `bundle:5001; 4993-4999` | IMPLEMENTADO NÃO TESTADO | `ruilianwei-codec/src/socd.rs` | semântica dos 4 modos não estabelecida |
| D4 · DKS — Dynamic Key Stroke (4 segmentos) | Teclas avançadas | `bundle:5055; 5020` | IMPLEMENTADO NÃO TESTADO | `advanced_key.rs` (DKS, 4 segmentos) | só 睿联威; sem transporte |
| D5 · MT — Hold/Tap | Teclas avançadas | `bundle:5542; 5029-5033` | IMPLEMENTADO NÃO TESTADO | `advanced_key.rs` (MT) | só 睿联威; sem transporte |
| D6 · TGL — Toggle | Teclas avançadas | `bundle:5543` | IMPLEMENTADO NÃO TESTADO | `advanced_key.rs` (TGL) | só 睿联威; sem transporte |
| D7 · CB / RYCB — Combo (até 3 teclas) | Teclas avançadas | `bundle:5545; 41127` | NÃO EXISTE | — | combo não modelado |
| D8 · SNAP — Snap Mode | Teclas avançadas | `bundle:5046` | NÃO EXISTE | — | sem opcode localizado no fornecedor (não confirmado) |
| D9 · Lista de teclas avançadas (ler, editar, excluir) | Teclas avançadas | `bundle:5028; 41237` | IMPLEMENTADO NÃO TESTADO | `advanced_key::read_request`/`decode` | leitura modelada; sem transporte |
| D10 · Bloqueio de conflito (uma tecla, uma tecla avançada) | Teclas avançadas | `bundle:4070; 5008` | NÃO EXISTE | — | regra de validação da interface |
| E1 · Trigger Actuation por tecla (press e release) | Eixo magnético | `bundle:5287; 41474` | IMPLEMENTADO NÃO TESTADO | `ruilianwei-codec/src/trigger.rs` | só 睿联威; a HE65 V2 não tem comando modelado |
| E2 · Rapid Trigger / Full-Actuation RT | Eixo magnético | `bundle:5289; 44552` | IMPLEMENTADO NÃO TESTADO | `trigger.rs` (`mode_from_rt`) | só 睿联威; sem transporte |
| E3 · Dual stroke (press e release independentes) | Eixo magnético | `bundle:5297; 44552` | NÃO EXISTE | — | não modelado |
| E4 · Whole Fast Mode | Eixo magnético | `bundle:5300` | NÃO EXISTE | — | não modelado |
| E5 · Rampage Mode | Eixo magnético | `bundle:5302` | NÃO EXISTE | — | não modelado |
| E6 · Deadzone superior e inferior | Eixo magnético | `bundle:5304-5310` | NÃO EXISTE | — | não modelado |
| E7 · RT Stab | Eixo magnético | `bundle:3880; 44645` | RECUSADO COM MOTIVO | `kboption` recusa na HE65 V2 | bit de opção do `SET_KBOPTION`; `0x89` devolve eco |
| E8 · Stability Mode / anti-ghosting | Eixo magnético | `bundle:4187; 3882` | RECUSADO COM MOTIVO | `kboption` recusa na HE65 V2 | mesmo bloco `SET_KBOPTION` |
| E9 · Adaptive Dynamic Calibration | Eixo magnético | `bundle:4189; 44645` | RECUSADO COM MOTIVO | `kboption` recusa na HE65 V2 | bit de auto-calibração não verificado no payload (não confirmado) |
| E10 · Re-calibração manual (iniciar, parar, salvar, resetar) | Eixo magnético | `bundle:5260; 44605; 44613` | IMPLEMENTADO NÃO TESTADO | `trigger::calibration_request`/`save_calibration_request` | só 睿联威; sem transporte |
| E11 · Switch Selector (tipo de switch magnético) | Eixo magnético | `bundle:4223-4244; 41477` | IMPLEMENTADO NÃO TESTADO | `ruilianwei-codec/src/shaft.rs` | só 睿联威; sem transporte |
| E12 · Actuation Test (curso em tempo real) | Eixo magnético | `bundle:5757-5766` | IMPLEMENTADO NÃO TESTADO | `trigger::travel_test_request` | protocolo existe; sem UI nem transporte |
| E13 · Key Output Test (press/release, até 200) | Eixo magnético | `bundle:5766` | NÃO EXISTE | — | nenhum observador de eventos |
| E14 · Seleção múltipla / reset / salvar atuação | Eixo magnético | `bundle:5317; 41474` | NÃO EXISTE | — | um frame por ajuste; não há escrita em lote |
| F1 · Escolher efeito (~120 efeitos, inclui Custom) | Iluminação | `bundle:3888; 3941-4430` | IMPLEMENTADO NÃO TESTADO | `lighting --set mode=N`; 25 nomes em `led.rs` | temos 25 nomes fixos, não 120 |
| F2 · Cor do efeito | Iluminação | `bundle:3889; 38566` | IMPLEMENTADO NÃO TESTADO | `lighting --set ...,r=H,g=H,b=H` | escrita nunca conferida em placa |
| F3 · Velocidade do efeito | Iluminação | `bundle:3890` | IMPLEMENTADO NÃO TESTADO | `lighting --set ...,speed=N` | idem |
| F4 · Brilho | Iluminação | `bundle:3891` | IMPLEMENTADO NÃO TESTADO | `lighting --set ...,brightness=N` | idem |
| F5 · Direção / opção do efeito | Iluminação | `bundle:3892; 4086-4108` | IMPLEMENTADO NÃO TESTADO | `lighting --set ...,option=N` | idem |
| F6 · LED Strip (luz lateral) | Iluminação | `bundle:3897; 38688` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/led.rs` (`SLEDPARAM`) | só codec; nenhum subcomando |
| F7 · LOGO Light | Iluminação | `bundle:3898; 38688` | NÃO EXISTE | — | canal de logo não confirmado no fornecedor |
| F8 · Light Switch (liga/desliga backlight) | Iluminação | `bundle:3936; 3937` | NÃO EXISTE | — | `SET_LEDONOFF` (0x05) não implementado |
| F9 · Efeito Music Rhythm (id 100) | Iluminação | `bundle:3953; 104673` | NÃO EXISTE | — | só o nome dos modos 20/22; sem áudio nem envio |
| F10 · Read Data / Write to Device | Iluminação | `bundle:3926-3927` | IMPLEMENTADO NÃO TESTADO | `lighting --get` / `--set` | a leitura é provada; a escrita não |
| G1 · Pintar teclas individualmente (brush) | Cor por tecla | `bundle:3918; 34878` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/per_key.rs` (0x0C) | 7 páginas de 56 B; sem CLI e sem UI |
| G2 · Cor aleatória e limpar pintura | Cor por tecla | `bundle:3934` | NÃO EXISTE | — | regra de interface; o codec só grava a camada |
| G3 · Selecionar camada custom (1..N) | Cor por tecla | `bundle:3929; 38554` | IMPLEMENTADO NÃO TESTADO | `per_key.rs` (byte de camada) | sem CLI; camada passa direto, sem inventar contagem |
| G4 · Aplicar cor à tecla e ver índice de matriz | Cor por tecla | `bundle:3908-3911` | RECUSADO COM MOTIVO | região `per_key_lighting` recusa (`PER_KEY_NO_LAYOUT`) | sem mapa tecla→LED no registro do modelo |
| G5 · Ler camada custom do dispositivo | Cor por tecla | `bundle:38554` | RECUSADO COM MOTIVO | `0x8C` volta eco na HE65 V2 | motivo gravado em `proofs/he65v2-schema2.epbk` |
| H1 · Lista de macros (nome, tamanho, uso) | Macros | `bundle:4751; 42606` | IMPLEMENTADO NÃO TESTADO | `backup`, região `macros` | blob cru; nome e tamanho não decodificados |
| H2 · Criar novo macro | Macros | `bundle:4752` | IMPLEMENTADO NÃO TESTADO | `macro_blob::Macro::new` | estrutura existe; nenhum editor |
| H3 · Gravar ações de teclado (start/stop) | Macros | `bundle:4769; 4768` | NÃO EXISTE | — | sem gravador (evdev/uinput não usados) |
| H4 · Gravar ações de mouse | Macros | `bundle:4763-4766; 4792-4796` | NÃO EXISTE | — | idem |
| H5 · Editar lista de eventos (inserir, excluir) | Macros | `bundle:4813; 4802-4806` | IMPLEMENTADO NÃO TESTADO | `macro_blob::MacroStep` (evento + delay) | modelo de dados existe |
| H6 · Loop Count | Macros | `bundle:4798; 40616` | IMPLEMENTADO NÃO TESTADO | `Macro.repeat` (u16 LE) | gravado junto ao blob; nunca em placa |
| H7 · Modos de reprodução (loop, always, press, until key) | Macros | `bundle:4719-4727` | NÃO EXISTE | — | o blob só tem repetição; o byte de tipo do `SET_MACRO` não é modelado |
| H8 · Limpar eventos do macro | Macros | `bundle:4810; 4740` | IMPLEMENTADO NÃO TESTADO | `macro_slot::delete_request` (睿联威) | só 睿联威; ROYUAN não tem delete |
| H9 · Salvar macro no dispositivo | Macros | `bundle:4812; 40616` | IMPLEMENTADO NÃO TESTADO | escrita `0x16`/`0x0B` no `royuan-codec` | o harness de aceitação bloqueia 0x0B/0x16 |
| H10 · Ler macros do dispositivo | Macros | `bundle:42606` | PROVADO EM HARDWARE | `backup`, região `macros` | 12800 B não nulos lidos da HE65 V2 |
| H11 · Indicador de armazenamento (pool / bytes) | Macros | `bundle:4821-4822` | NÃO EXISTE | — | nenhum cálculo de pool |
| H12 · Tocar macro pelo aplicativo | Macros | `bundle:28078` | NÃO EXISTE | — | `PLAY_MACRO` é só constante no fornecedor; chamada não localizada (não confirmado) |
| H13 · Nome do macro fixo (M1, M2, …) | Macros | `bundle:4749` | FORA DE ESCOPO | — | interface |
| I1 · Editor de tela OLED em canvas (brush, eraser) | Tela / OLED / LCD | `bundle:5082; 38256` | NÃO EXISTE | — | nenhum editor |
| I2 · Importar imagem para a tela | Tela / OLED / LCD | `bundle:5130` | NÃO EXISTE | — | sem decodificação de imagem |
| I3 · Importar GIF | Tela / OLED / LCD | `bundle:5131; 36539` | NÃO EXISTE | — | sem worker de GIF |
| I4 · Gerenciar frames (adicionar, excluir, delay) | Tela / OLED / LCD | `bundle:5132-5141` | NÃO EXISTE | — | só o tipo `LcdFrame` no codec Sonix, sem editor |
| I5 · Undo / Redo no editor | Tela / OLED / LCD | `bundle:5126-5127` | NÃO EXISTE | — | não há editor |
| I6 · Preview de imagem e animação | Tela / OLED / LCD | `bundle:5084-5085` | NÃO EXISTE | — | não há renderizador |
| I7 · Write Image (imagem estática na tela) | Tela / OLED / LCD | `bundle:5086; 43594` | IMPLEMENTADO NÃO TESTADO | `sonix-codec/src/lcd.rs` (`encode`/`execute`) | nenhum binário chama; TFT 240×135 e 128×128 |
| I8 · Write Animation (sequência de frames) | Tela / OLED / LCD | `bundle:5087; 43446` | IMPLEMENTADO NÃO TESTADO | `lcd.rs` (`LcdAnimation`) | idem |
| I9 · Sync Time (data/hora na tela) | Tela / OLED / LCD | `bundle:5088; 43355` | NÃO EXISTE | — | `SET_OLEDCLOCK` não implementado |
| I10 · Clear Screen | Tela / OLED / LCD | `bundle:5089; 43389` | NÃO EXISTE | — | nenhum erase de flash |
| I11 · Trocar idioma da tela (CN/EN) | Tela / OLED / LCD | `bundle:5090-5091; 43291` | NÃO EXISTE | — | não modelado |
| I12 · Brilho da tela | Tela / OLED / LCD | `bundle:5081` | NÃO EXISTE | — | `SET_OLEDOPTION` só existe como payload de system info no fornecedor |
| I13 · Efeito da tela (OLEDEFFECT) | Tela / OLED / LCD | `bundle:43704` | NÃO EXISTE | — | não modelado |
| I14 · Ler configurações da tela (idioma, brilho) | Tela / OLED / LCD | `bundle:5074-5075` | NÃO EXISTE | — | não modelado |
| I15 · Upload de imagens para LCD por slots | Tela / OLED / LCD | `bundle:5175-5180; 37585` | IMPLEMENTADO NÃO TESTADO | `lcd.rs` (`plan_feature(slot)`) | plano de páginas e ACK existem; sem binário |
| I16 · Editor de imagem LCD (texto, formas, zoom, flip) | Tela / OLED / LCD | `bundle:5185-5210` | NÃO EXISTE | — | não há editor |
| I17 · Autorizar a tela na primeira utilização | Tela / OLED / LCD | `bundle:5181-5183` | NÃO EXISTE | — | reabertura de handle é do navegador |
| I18 · Ler versão de firmware da tela | Tela / OLED / LCD | `bundle:4138; 41603` | NÃO EXISTE | — | `GET_OLED_VERSION` (173) não implementado |
| J1 · Win Lock (Win, Shift+Tab, Alt+Tab, Alt+F4) | Ajustes avançados | `bundle:4180-4184; 108636` | IMPLEMENTADO NÃO TESTADO | `ruilianwei-codec/src/settings.rs` | só 睿联威; sem transporte |
| J2 · Key Debounce | Ajustes avançados | `bundle:4161; 43925` | IMPLEMENTADO NÃO TESTADO | `settings --set debounce=N` | frames montados, nunca enviados |
| J3 · Key Response Time / Key Delay | Ajustes avançados | `bundle:4274; 44645` | RECUSADO COM MOTIVO | `kboption` recusa na HE65 V2 | campo de delay do fornecedor não confirmado |
| J4 · Polling rate do teclado (125-8000 Hz) | Ajustes avançados | `bundle:4191; 68684` | IMPLEMENTADO NÃO TESTADO | `royuan-codec/src/config.rs` (`SET_REPORT`) | só gen2; sem CLI dedicada |
| J5 · Factory Reset | Ajustes avançados | `bundle:4151-4158; 43774` | RECUSADO COM MOTIVO | blocklist de aceitação (0x01/0x02) | recusa por política, sem flag de escape |
| J6 · Versões de firmware (teclado, mouse, receiver, tela) | Ajustes avançados | `bundle:4245-4247` | IMPLEMENTADO NÃO TESTADO | `snapshot` (`GET_REVISION`, 0x80) | leitura no codec; GUI não mostra |
| K1 · Pareamento do dongle (mouse ↔ receptor) | Sem-fio e energia | `bundle:4165-4175; 78721` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/pairing.rs` | só OEM SDK; CH585 recusa o handshake |
| K2 · Backlight off em 2.4G e Bluetooth | Sem-fio e energia | `bundle:4259-4262; 146157` | IMPLEMENTADO NÃO TESTADO | `settings --set sleeptime=a,b,c,d` | nunca enviado |
| K3 · Sono profundo em 2.4G e Bluetooth | Sem-fio e energia | `bundle:4260-4263; 146170` | IMPLEMENTADO NÃO TESTADO | `settings --set sleeptime=...` | idem |
| K4 · Backlight Idle Timeout | Sem-fio e energia | `bundle:4268-4270; 146111` | IMPLEMENTADO NÃO TESTADO | `sleeptime` / `kboption` | idem |
| K5 · Primary Sleep Time (controlador) | Sem-fio e energia | `bundle:4149; 145248` | NÃO EXISTE | — | controlador HIT não está nos 59 registros |
| K6 · Sleep do mouse (BT, 2.4G, tempo) | Sem-fio e energia | `bundle:4913-4918; 75736` | IMPLEMENTADO NÃO TESTADO | `nex_lite::REG_SLEEP_TIME` | só Nex LITE |
| K7 · Smart Power Saving / Move to Wake | Sem-fio e energia | `bundle:4833-4836; 74788` | IMPLEMENTADO NÃO TESTADO | `nex_lite::power_saving_byte`, `REG_MOVE_WAKE_UP` | só Nex LITE |
| K8 · Long-Range Mode | Sem-fio e energia | `bundle:4943; 78797` | NÃO EXISTE | — | documentado no CH585 e não implementado |
| L1 · Mouse key mapping (Regular, Macro, Disabled) | Mouse | `bundle:152147; 74177` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/buttons.rs` | nenhum binário dirige mouse |
| L2 · Fire Key (tecla, intervalo, repetição) | Mouse | `bundle:4859-4862; 74400` | IMPLEMENTADO NÃO TESTADO | `buttons.rs` (`fire_key`) | idem |
| L3 · Combinação de botões (até 3, com modificador) | Mouse | `bundle:4861; 74380` | NÃO EXISTE | — | só `Kind::ShortcutKey`; sem modelo de 3 teclas |
| L4 · Atribuir macro a um botão | Mouse | `bundle:74372` | IMPLEMENTADO NÃO TESTADO | `buttons.rs` (`macro_slot`) | idem |
| L5 · Reset All Keys / Reset Key (mouse) | Mouse | `bundle:4872-4875; 74352` | NÃO EXISTE | — | sem comando de reset de botões |
| L6 · DPI Stages (ativar, valor por estágio) | Mouse | `bundle:4895-4896; 75940` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/dpi.rs`; `oemsdk-codec/src/dpi.rs` | idem |
| L7 · Reset DPI | Mouse | `bundle:4894; 75940` | IMPLEMENTADO NÃO TESTADO | `DpiBlock::default`/`symmetric` | escreve o bloco padrão; não há comando de reset |
| L8 · DPI Indicator Light (off, solid, breathing) | Mouse | `bundle:4955-4961; 73819` | RECUSADO COM MOTIVO | `ch585` recusa o payload de LED | `getLEDProtocol()` devolve `null` no fornecedor |
| L9 · Pointer Sensitivity (1-100) com Lock X/Y | Mouse | `bundle:4898-4900; 74788` | NÃO EXISTE | — | sem modelo de sensibilidade nem trava de eixo |
| L10 · Polling rate do mouse | Mouse | `bundle:4888; 75625` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/report_rate.rs` | sem binário |
| L11 · Button Response (Stable / Extreme) | Mouse | `bundle:4927-4930; 75779` | NÃO EXISTE | — | não modelado |
| L12 · Sensor Mode (LP / HP / Corded, 20K FPS) | Mouse | `bundle:4922-4925` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/tuning.rs` (`SensorMode`) | só o modo; o scan rate 20K não |
| L13 · Motion Sync | Mouse | `bundle:4920-4921` | IMPLEMENTADO NÃO TESTADO | `nex_lite`/`tuning` | só Nex LITE; sem binário |
| L14 · Angle Tune (±30°) com habilitar | Mouse | `bundle:4940-4942` | IMPLEMENTADO NÃO TESTADO | `tuning::angle_to_byte` | idem |
| L15 · Always Fire | Mouse | `bundle:4951-4954` | NÃO EXISTE | — | não modelado |
| L16 · Lift-off Distance | Mouse | `bundle:4905-4906` | IMPLEMENTADO NÃO TESTADO | `tuning::lod_byte` | só Nex LITE |
| L17 · Debounce / Key Response do mouse | Mouse | `bundle:4907-4908` | IMPLEMENTADO NÃO TESTADO | `tuning::debounce_byte` | só Nex LITE |
| L18 · Wheel Release Delay | Mouse | `bundle:4909-4910; 75707` | NÃO EXISTE | — | não modelado |
| L19 · Line Correction | Mouse | `bundle:4901-4902; 75835` | IMPLEMENTADO NÃO TESTADO | `nex_lite`/`tuning` | só Nex LITE |
| L20 · Ripple Control | Mouse | `bundle:4903-4904; 75841` | IMPLEMENTADO NÃO TESTADO | `nex_lite`/`tuning` | só Nex LITE |
| L21 · Kill Mode (EM5 PRO) | Mouse | `bundle:4934-4935` | NÃO EXISTE | — | não modelado |
| L22 · Iluminação do mouse (efeito, cor, brilho) | Mouse | `bundle:4837-4842` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/lighting.rs` | só OEM SDK; CH585 recusa o payload |
| L23 · Perfil onboard do mouse | Mouse | `bundle:4879; 75002` | IMPLEMENTADO NÃO TESTADO | `ch585-codec/src/info.rs` (`set_profile`) | sem binário |
| L24 · LED indicator do receptor | Mouse | `bundle:4945-4950; 73819` | RECUSADO COM MOTIVO | `ch585-codec/src/receiver_led.rs` recusa | `0x99` devolve o eco do pedido |
| M1 · Dock Lighting (efeito, brilho, velocidade, cor) | Dongle / dock | `bundle:5886-5895; 78837` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/lighting.rs` (`DongleRgb`) | só o par RGB único; barra e 3RGB recusados |
| M2 · Dock Screen: modo de reprodução e intervalo | Dongle / dock | `bundle:5872-5876; 152138` | NÃO EXISTE | — | `WriteFlashData` 7 sem decodificação byte a byte (não confirmado) |
| M3 · Canvas de desenho do dock | Dongle / dock | `bundle:5898-5905` | NÃO EXISTE | — | não há editor |
| M4 · Frames do dock (adicionar, duplicar, intervalo) | Dongle / dock | `bundle:5906-5913` | NÃO EXISTE | — | idem |
| M5 · Importar imagem/GIF para o dock | Dongle / dock | `bundle:5907` | NÃO EXISTE | — | idem |
| M6 · Write current image / Write animation para o dock | Dongle / dock | `bundle:5914-5915; 77637` | NÃO EXISTE | — | opcode conhecido, payload de imagem não |
| M7 · Limpar a tela do dock | Dongle / dock | `bundle:5879; 76682` | NÃO EXISTE | — | `ClearSetting` 9 sem frame |
| M8 · Time sync do dock | Dongle / dock | `bundle:5880` | NÃO EXISTE | — | comando citado, não confirmado |
| M9 · Status do dock e do mouse (online/offline) | Dongle / dock | `bundle:5883-5884; 76682` | IMPLEMENTADO NÃO TESTADO | `oemsdk-codec/src/status.rs` (`DriverStatus`, `Online`) | o `status` do receptor lê bateria/alvo (provado); online do dock não decodificado |
| N1 · Equalizer 5+ bandas (filtro, frequência, ganho, Q) | Headset GX2 | `bundle:5813-5822; 152113` | NÃO EXISTE | — | sem codec de áudio; GX2 fora dos 59 registros |
| N2 · EQ global (ganho e bypass) | Headset GX2 | `bundle:5829` | NÃO EXISTE | — | idem |
| N3 · Read device / Apply / Save to device (EQ) | Headset GX2 | `bundle:5823-5827` | NÃO EXISTE | — | transporte do EQ não confirmado no fornecedor |
| N4 · Exportar / importar preset de EQ | Headset GX2 | `bundle:5824-5825` | NÃO EXISTE | — | arquivo local; não modelado |
| N5 · Factory reset do EQ | Headset GX2 | `bundle:5867-5868` | NÃO EXISTE | — | idem |
| N6 · Iluminação do GX2 (breathing, flowing, off) | Headset GX2 | `bundle:5799-5801; 152121` | NÃO EXISTE | — | chunk do headset não está no disco |
| O1 · Telas do controlador HIT (hit/keys, hit/magnetic…) | Controlador HIT | `bundle:151940-151960` | NÃO EXISTE | — | controlador fora dos 59 registros |
| O2 · Competition Lock | Controlador HIT | `bundle:4140-4141` | RECUSADO COM MOTIVO | `kboption` recusa na HE65 V2 | bit de lock do `SET_KBOPTION` |
| O3 · Turbo response mode | Controlador HIT | `bundle:4142-4145` | RECUSADO COM MOTIVO | `kboption` recusa | mesmo bloco |
| O4 · D-pad as left stick | Controlador HIT | `bundle:4146-4147` | RECUSADO COM MOTIVO | `kboption` recusa | mesmo bloco |
| O5 · Gamepad mode (Xbox 360 / Classic) | Controlador HIT | `bundle:5674-5678; 151980` | NÃO EXISTE | — | não modelado |
| O6 · Gamepad mapping (eixos, botões, sticks, gatilhos) | Controlador HIT | `bundle:5680-5683; 5693-5747` | NÃO EXISTE | — | não modelado |
| O7 · Limpar / restaurar mapeamentos | Controlador HIT | `bundle:5684-5685` | NÃO EXISTE | — | idem |
| O8 · Abrir gamepad tester (site externo) | Controlador HIT | `bundle:5690` | FORA DE ESCOPO | — | URL externa |
| P1 · Keyboard Test (teste de componentes) | Diagnóstico | `bundle:152023` | NÃO EXISTE | — | sem modo de teste de matriz |
| P2 · Send HID (comando cru) | Diagnóstico | `bundle:152041` | PROVADO EM HARDWARE | `epomaker raw VID PID OPCODE [HEX]` | resposta verbatim e veredito de eco |
| P3 · Cache Test (cache de dados do dispositivo) | Diagnóstico | `bundle:152049` | NÃO EXISTE | — | não existe cache no nosso lado |
| Q1 · Key Scheme Library | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | biblioteca; tela não mapeada (não confirmado) |
| Q2 · Recovery Mode (救援模式) | App Electron | `5789724e.js (i18n)` | NÃO EXISTE | — | reflash; efeito não confirmado no fornecedor |
| Q3 · Community Share (esquemas, luz, animações) | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | nuvem |
| Q4 · Device ID / vinculação ao app | App Electron | `5789724e.js (i18n)` | FORA DE ESCOPO | — | conta |

## 3. Resumo por área

`cobertura de código` = (provadas + implementadas sem teste) / total; `cobertura real` =
provadas / total. A segunda coluna é a que responde "quanto disto já foi visto numa placa".

| área | total | provadas | implementadas sem teste | recusadas | não existem | fora de escopo | cobertura de código | cobertura real |
|---|---|---|---|---|---|---|---|---|
| A. Aplicativo | 12 | 0 | 0 | 0 | 0 | 12 | 0,0% | 0,0% |
| B. Conexão e dispositivos | 9 | 4 | 1 | 0 | 4 | 0 | 55,6% | 44,4% |
| C. Remapeamento | 16 | 5 | 4 | 2 | 5 | 0 | 56,2% | 31,2% |
| D. Teclas avançadas | 10 | 0 | 7 | 0 | 3 | 0 | 70,0% | 0,0% |
| E. Eixo magnético | 14 | 0 | 5 | 3 | 6 | 0 | 35,7% | 0,0% |
| F. Iluminação | 10 | 0 | 7 | 0 | 3 | 0 | 70,0% | 0,0% |
| G. Cor por tecla | 5 | 0 | 2 | 2 | 1 | 0 | 40,0% | 0,0% |
| H. Macros | 13 | 1 | 6 | 0 | 5 | 1 | 53,8% | 7,7% |
| I. Tela / OLED / LCD | 18 | 0 | 3 | 0 | 15 | 0 | 16,7% | 0,0% |
| J. Ajustes avançados | 6 | 0 | 4 | 2 | 0 | 0 | 66,7% | 0,0% |
| K. Sem-fio e energia | 8 | 0 | 6 | 0 | 2 | 0 | 75,0% | 0,0% |
| L. Mouse | 24 | 0 | 15 | 2 | 7 | 0 | 62,5% | 0,0% |
| M. Dongle / dock | 9 | 0 | 2 | 0 | 7 | 0 | 22,2% | 0,0% |
| N. Headset GX2 | 6 | 0 | 0 | 0 | 6 | 0 | 0,0% | 0,0% |
| O. Controlador HIT | 8 | 0 | 0 | 3 | 4 | 1 | 0,0% | 0,0% |
| P. Diagnóstico | 3 | 1 | 0 | 0 | 2 | 0 | 33,3% | 33,3% |
| Q. App Electron | 4 | 0 | 0 | 0 | 1 | 3 | 0,0% | 0,0% |
| **total** | **175** | **11** | **62** | **14** | **71** | **17** | **41,7%** | **6,3%** |

Leitura curta: as áreas onde o código existe quase inteiro são as de protocolo de teclado
(C, F, J, K e L); as onde quase não existe são tela, dock, headset e controlador. A
cobertura real é baixa em todas porque só uma placa (HE65 V2, família `royuan-gen2`) foi
tocada — 11 linhas provadas em 175.

## 4. Buracos de dados — o que o catálogo não modela

Da matriz de capacidades (`capability-matrix.md`): 14 capacidades existem nos registros do
fornecedor ou nos codecs, mas não têm campo em `inventory.json` / `model-config.json`, e
por isso nenhum consumidor do registro consegue perguntar por elas. Sem o campo, a
funcionalidade correspondente não pode ser oferecida por modelo, só por família.

| # | capacidade ausente | o que bloqueia hoje |
|---|---|---|
| 1 | contagem de camadas do keymap (distinta de perfis onboard) | C2, C15 e a geometria de região; o gen2 assume 1 camada por decisão, não por dado |
| 2 | presença / tamanho / tipo de tela | toda a área I; 3 telas declaradas só em prosa, nenhuma com tamanho |
| 3 | tamanho da matriz RGB por tecla | G1–G4; o fornecedor guarda um símbolo de layout, nunca a contagem de LEDs |
| 4 | knob / dial (fora do override da HE65 V2) | C16 e o remap de encoder; `knob:false` em 58 linhas por ausência da flag no bundle |
| 5 | rádio Bluetooth | B8, K2, K3; 3 modelos tri-mode só pela prosa |
| 6 | bateria | B9 por modelo; 25 linhas inferidas de `wirelessVid/Pid`, nenhuma com flag |
| 7 | pareamento dongle / receptor | K1 e M9; o par receptor↔mouse não é verificável no catálogo |
| 8 | rapid trigger e sub-lift por modelo | E1, E2, E7; 18 linhas magnéticas, 7 com flag explícita |
| 9 | contagem de macros | H1, H11; 57 linhas com número derivado da classe, não do modelo |
| 10 | NKRO | nenhuma linha visível hoje; só 4 linhas com toggle 6KRO |
| 11 | opções de polling rate | J4, L10; 26 linhas, com a flag e a prosa a discordarem nos mouses CH585 |
| 12 | DPI / modelo do sensor | L6, L7; 8 linhas com sensor nomeado, 8 em `?`, 43 n/a |
| 13 | idioma do display | I11; 5 linhas com tela e só 2 com `canSwitchLanguage` |
| 14 | tipo de switch hot-swap | nada visível; não há campo e nenhuma feature do fornecedor o expõe |

Duas destas não estão apenas ausentes, estão erradas: **`knob`** reporta `false` em 58
linhas porque `isSupportKnob` não existe no bundle HUB (a fonte real é
`other.knobKeyCodes`, que cobre 3 das nossas linhas e 60+ placas do fornecedor), e
**`wireless`** tem regex no extractor mas nenhuma flag no bundle — a presença só se
infere de `wirelessVid/Pid` (12 linhas) ou `connectionMode` (16).

Campos recomendados por registro, para fechar os buracos de uma vez: `layers`,
`screen{kind,w,h,language}`, `knob`, `rgb{per_key,matrix_size,side}`,
`switch{type,hot_swap}`, `wireless{radio_2g4,bt,battery,dongle}`,
`rt{sublift,fire_press_mm,fire_lift_mm}`, `macros{count,max_actions}`, `nkro`,
`polling_hz[]`, `dpi{sensor,max}`, `language`.

## 5. Lacunas priorizadas

### 5.1 As dez melhores razões valor / esforço

Valor = quantas linhas da matriz saem de `IMPLEMENTADO NÃO TESTADO`/`NÃO EXISTE` para
`PROVADO`/entregue. Esforço é estimativa honesta de dias de uma pessoa que já conhece o
código, não promessa.

| # | lacuna | valor | esforço | o que exige no Linux |
|---|---|---|---|---|
| 1 | Provar a escrita de `LEDPARAM` na HE65 V2 (`lighting --set` + releitura) | fecha F1–F5 e F10 de uma vez: 6 linhas passam a provadas | 1 hora | nada além da placa; o frame já é montado e a leitura de volta já existe |
| 2 | Regra udev + instruções de instalação (B4) | elimina o atrito de permissão que precede qualquer uso real | meio dia | um arquivo `70-epomaker.rules` com `TAG+="uaccess"` por VID/PID e um teste em `/dev/hidraw*` |
| 3 | `epomaker mouse` para Nex Pro/LITE e CH585 (L1–L24) | 15 linhas de codec já prontas viram uso; hoje nenhum mouse é dirigível | 2–3 dias | subcomando que escolhe o transporte por família; DPI, polling e perfil são frames prontos |
| 4 | Editor de macro na CLI (`macro new/add/save`, H2/H5/H6/H9) | macros são o recurso mais pedido e o blob já está modelado | 2–3 dias | leitura/escrita existentes; falta o parser de argumentos e a conferência de espaço |
| 5 | Mapa tecla→LED por modelo (G1, G3, G4) | desbloqueia cor por tecla, hoje recusada por `PER_KEY_NO_LAYOUT` | 2–4 dias | derivar a ordem da matriz do layout do fornecedor (por classe) e gravá-la no registro |
| 6 | Music rhythm via monitor do PipeWire (F9) | um efeito visível e exclusivo; o protocolo de envio já é conhecido (`SET_MUSIC_DATA` 0x35) | 3–5 dias | `cpal` com fonte `*.monitor`, FFT (`rustfft`), 37 bandas e um frame por bloco |
| 7 | Perfil ativo: decodificar `0x84` no gen2 (C3, §7.11) | hoje é a única leitura que recusa numa placa que já responda a tudo o resto | 1–2 dias | captura `usbmon` de um `SET_PROFILE` do app do fornecedor e comparação com o eco |
| 8 | Screen colour 21×6 via xdg-desktop-portal (área de sincronia de tela) | feature de vitrine; a matemática é trivial, o plumbing é o custo | 5–8 dias | ScreenCast/PipeWire com `ashpd`, consentimento por sessão, seleção de monitor |
| 9 | Camada Fn do gen2 (C15) | fecha o único buraco de remap numa família já provada | 2–3 dias | descobrir o enquadramento que a HE65 V2 aceita sem ensurdecer (hoje `0x90` volta eco) |
| 10 | Painel de system info no OLED (`SET_OLEDOPTION` 0x22) | payload já decodificado; valor alto em placas com tela | 4–6 dias | agregador hwmon + nvml + sysinfo; bloqueado até existir uma placa OLED que saibamos dirigir |

### 5.2 O que nunca dá para fazer aqui

Não é falta de esforço: falta evidência pública ou falta o hardware.

- **Equalizer e iluminação do GX2 (N1–N6).** O chunk que fala com o headset não está no
  disco e o GX2 não está nos 59 registros; sem captura de um headset real, qualquer
  frame seria invenção.
- **Controlador HIT (O1, O5–O7).** Mesma situação: classe ausente do catálogo e nenhum
  protocolo documentado; as três opções que sobraram (O2–O4) só existem como bits do
  `SET_KBOPTION`, que a placa medida recusa.
- **Tela do dock (M2–M8).** O opcode existe (`WriteFlashData` 7, `ClearSetting` 9), mas o
  mapeamento byte a byte da imagem nunca foi decodificado e não há dock para conferir.
- **Recovery Mode / reflash (Q2, firmware).** Não há formato de imagem público, nem
  checksum, nem caminho de recuperação; tentar às cegas brica a placa.
- **Factory reset (J5).** Tecnicamente possível, recusado por política: `0x01/0x02` estão
  na blocklist sem escape. Isto é decisão, não limitação — e deve continuar assim.
- **Tamanho da matriz RGB por tecla (G4).** O fornecedor nunca guarda a contagem de LEDs,
  só um símbolo de layout; sem uma placa aberta, o mapa tecla→LED não é derivável.

## 6. Como reconferir

```sh
python3 - <<'PY'
import re, collections
rows = [l for l in open('docs/FEATURE-MATRIX.md') if re.match(r'^\| [A-Q]\d+ · ', l)]
print(len(rows), collections.Counter(l.split('|')[4].strip() for l in rows))
PY
```

Tem de imprimir `175` e a distribuição da §1. Se imprimir outro número, há linha fundida
ou duplicada — e a matriz deixa de responder à pergunta que lhe deu origem.
