# Inventário de recursos visíveis — software oficial EPOMAKER

Auditoria somente-leitura do produto de software do fabricante, feita para servir de checklist de paridade do driver Linux. Cada linha é um controle, tela ou fluxo que uma pessoa consegue alcançar na interface — não um comando de protocolo isolado.

## Fontes e método

- **App web/Vue (`bundle.pretty.js`)** — driver web atual ("Keyboard Pro", versão 1.1.8, changelog de 2026-11-26): é a superfície mais completa, com mouse, dock, headset e controlador. Todas as citações `bundle.pretty.js:NNNN` apontam para esse arquivo.
- **App Electron 3.2.31 (React, `re/vendor/app_v4/resources/app/dist/js/`)** — instalador `EPOMAKER_v4_setup_3.2.31`: geração paralela, com biblioteca de esquemas e compartilhamento na nuvem. Citado só onde há recurso que o bundle web não tem.
- **Camada de protocolo (`re/vendor/hid-manager.pretty.js`, `re/analysis/js/opcodes.json`)** — usada para nomear e numerar os opcodes; o número entre parênteses é o valor do opcode no quadro de 9 bytes.

Método: extrair as chaves de i18n do bloco `en` (linhas 3652-5942 de `bundle.pretty.js`), seguir cada chave até o componente que a renderiza e daí até o método de protocolo que monta o comando. Quando o componente é um chunk lazy que não está no disco, a evidência fica na rota (tabela de rotas em `bundle.pretty.js:151874-152180`) e na chave de i18n, e o efeito é marcado como inferido.

## Legenda

| Símbolo | Significado |
|---|---|
| ✅ | handler localizado no bundle: opcode confirmado no código que monta o comando |
| ⚠️ | opcode inferido do enum de constantes, do nome do método, ou tela em chunk não presente no disco |
| — | `nenhum HID`: recurso local (i18n, arquivo, HTTP, validação) |

Colunas: **#** (id estável por área) · **Recurso** (texto como o app mostra, em inglês) · **i18n** (chave) · **Tela** · **Efeito no dispositivo** · **Evidência** · **Tipos** (teclado · mouse · dongle/dock · headset · controlador HIT · app).


## A. Aplicativo

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| A1 | Login de conta (e-mail e senha; conta de teste aceita qualquer credencial) | `login.form.loginButton` | /login (rota 151874) | — nenhum HID — HTTP para a API do app | bundle.pretty.js:4340; 4349; rota 151874 | app |
| A2 | Login SSO via Shopify (callback) | `login.shopify.signingIn` | /login/callback (151885) | — nenhum HID — OAuth/HTTP | bundle.pretty.js:4337; rota 151885 | app |
| A3 | Perfil / conta do usuário (rota protegida) | `login.title` | /profile (152014, requiresAuth) | — nenhum HID | bundle.pretty.js:152014 | app |
| A4 | Troca de idioma da interface (8 locales: en, zh, ja, de, ko, it, es, fr) | `common.language` | AppHeader (147329) | — nenhum HID — i18n local | bundle.pretty.js:3687; blocos de locale bundle.pretty.js:3652-21400 | app |
| A5 | Tema claro / escuro / sistema | `theme.dark` | AppHeader (147329) | — nenhum HID | bundle.pretty.js:3709 | app |
| A6 | Diálogo de feedback (título, e-mail, modelo, detalhes) | `feedback.title` | modal global FeedbackDialog (146878) | — nenhum HID — HTTP | bundle.pretty.js:4280; componente bundle.pretty.js:146878 | app |
| A7 | Update Log (histórico de versões) | `menu.changelog` | /changelog (152092) | — nenhum HID | bundle.pretty.js:3728; ChangelogView bundle.pretty.js:146683; v1.1.8 em bundle.pretty.js:146370 | app |
| A8 | Sobre (About) | `nav.about` | /about (152006) | — nenhum HID | bundle.pretty.js:3716; rota bundle.pretty.js:152006 | app |
| A9 | Log de comunicação HID (copiar, baixar, pausar, limpar; 5000 entradas) | `hidDebug.title` | botão global HidDebugLogButton (147047) | — nenhum HID — apenas observa o tráfego | bundle.pretty.js:5787; componente bundle.pretty.js:147047 | app |
| A10 | Páginas de erro 404 e 403 | `error.notFound.title` | /404, /403 (151896, 151907) | — nenhum HID | bundle.pretty.js:151896; bundle.pretty.js:151907 | app |
| A11 | Menu lateral filtrado por categoria de dispositivo (keyboard / mouse / headphone / controller) | `menu.key-mapping` | AppSidebar (147752); getMenuItems (152180) | — nenhum HID — define quais telas aparecem | bundle.pretty.js:152180-152360; labels 3719-3734 | app |
| A12 | Página de demonstração de componentes (Test UI) | `home.title` | /testHome (152100) | — nenhum HID | bundle.pretty.js:152100 | app |

## B. Conexão e dispositivos

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| B1 | Device Manager: lista de conectados, conectar, desconectar, definir ativo | `device.deviceManager` | modal Device Manager (chunk DeviceManager) | — nenhum HID direto — abre o seletor WebHID | bundle.pretty.js:4120; bundle.pretty.js:4115-4121 | qualquer |
| B2 | Bind Device (seleção do dispositivo via WebHID) | `noDevice.bindButton` | /no-device (151918) | — nenhum HID — abre navigator.hid | bundle.pretty.js:4313; rota bundle.pretty.js:151918 | qualquer |
| B3 | Diagnóstico de dispositivo (código para suporte) | `noDevice.diagBtn` | /no-device | ✅ leituras de identificação (GET_INFOR 143) | bundle.pretty.js:4326; bundle.pretty.js:41494 | qualquer |
| B4 | Script de permissões udev para Linux (download e instruções) | `noDevice.linux.download` | /no-device (bloco Linux) | — nenhum HID — gera script local | bundle.pretty.js:4299-4305 | app |
| B5 | Lista de modelos suportados e navegadores compatíveis | `noDevice.compatibilityInfo` | /no-device | — nenhum HID | bundle.pretty.js:4317 | app |
| B6 | Avisos de dispositivo dormindo (teclado/mouse) com instruções de despertar | `keyboard.keyboardAsleep` | banners/modais globais (148004-148034, 152863-152903) | — nenhum HID — apenas estado | bundle.pretty.js:3667; bundle.pretty.js:4312 (mouse.mouseAsleep) | teclado, mouse |
| B7 | Troca de dispositivo ativo sem recarregar (device switcher) | `device.active` | header | — nenhum HID — reconecta sessão | bundle.pretty.js:4118; bundle.pretty.js:151700+ | qualquer |
| B8 | Indicador de modo de conexão (Wired / 2.4G / Bluetooth) | `device.connectionMode.wired` | header / cartões de dispositivo | — nenhum HID — lê o transporte | bundle.pretty.js:4125-4127 | qualquer |
| B9 | Bateria e estado de carregamento | `device.battery` | header / painel de dispositivo | ✅ GET_BATTERY 130 | bundle.pretty.js:4123; leitura bundle.pretty.js:41556 | teclado, mouse, dongle |

## C. Remapeamento (keyboard)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| C1 | Editor de teclado virtual com seleção de tecla e layout do modelo | `keyMapping.title` | /key-mapping (151962), KeyMappingView (32658) | ✅ leitura do keymap; gravação em SET_KEYMATRIX 10 | bundle.pretty.js:3803; view bundle.pretty.js:32658; build bundle.pretty.js:41083 | teclado |
| C2 | Seleção de camada (Base / Fn / camadas extras) | `keyMapping.layer` | toolbar do editor (EditorToolbar 27684) | ✅ paginação do keymap no SET_KEYMATRIX | bundle.pretty.js:3805; bundle.pretty.js:27684; bundle.pretty.js:41083 | teclado |
| C3 | Seleção de perfil do dispositivo (1-4) e indicação do perfil atual | `keyMapping.profile` | toolbar do editor | ✅ SET_PROFILE 4 | bundle.pretty.js:3809; bundle.pretty.js:40368 | teclado |
| C4 | Mapear tecla para tecla normal | `keyMapping.regularKey` | aba Regular do editor (32005) | ✅ SET_KEYMATRIX 10 | bundle.pretty.js:3851; bundle.pretty.js:41083 | teclado |
| C5 | Mapear tecla para função Fn (mídia, luz, perfil, sistema) | `keyMapping.functionKey` | aba Function (32009) | ✅ SET_KEYMATRIX 10 (código de função) | bundle.pretty.js:3855; tabela de funções bundle.pretty.js:3860+ (bundle.pretty.js:4380-4590) | teclado |
| C6 | Mapear tecla para macro existente | `keyMapping.macroSetting` | aba Macro (32015) | ✅ SET_KEYMATRIX 10 com índice de macro | bundle.pretty.js:3853 | teclado |
| C7 | Desabilitar tecla (com aviso e confirmação) | `keyMapping.disableKey` | aba Disabled (32020; só camada Base) | ✅ SET_KEYENABLE 10 (enum) / keycode desabilitado | bundle.pretty.js:3843; bundle.pretty.js:32020 | teclado |
| C8 | Combinação de teclas personalizada (até 3 teclas, separadas por +) | `keyMapping.customCombination` | aba Combination (32269) | ✅ SET_KEYMATRIX 10 (combo) | bundle.pretty.js:3846; bundle.pretty.js:32269 | teclado |
| C9 | Keycode personalizado (KC_XXX ou hexadecimal) | `keyCategories.customInputTitle` | aba Regular → campo custom | ✅ SET_KEYMATRIX 10 | bundle.pretty.js:4063-4064 | teclado |
| C10 | Reset Key / Reset All Keys (com escopo por camada) | `keyMapping.resetAllKeys` | editor | ✅ SET_KEYMATRIX 10 (reenvia o mapa padrão) | bundle.pretty.js:3868-3869; reset bundle.pretty.js:40968 | teclado |
| C11 | Ler configuração do teclado e aplicar configuração | `keyMapping.readConfig` | editor | ✅ GET_KEYMATRIX 138 / SET_KEYMATRIX 10 | bundle.pretty.js:3859; bundle.pretty.js:3870 | teclado |
| C12 | Salvar / exportar / importar perfil (arquivo) | `keyMapping.exportProfile` | editor → barra de perfil | — nenhum HID no arquivo; aplicar grava SET_KEYMATRIX | bundle.pretty.js:3812-3814 | teclado |
| C13 | Seleção de layout do teclado (layout do modelo) | `keyMapping.layout` | editor | — nenhum HID — define a matriz exibida | bundle.pretty.js:3811 | teclado |
| C14 | Modo interativo e exibição de rótulos das teclas | `keyMapping.showLabels` | editor | — nenhum HID | bundle.pretty.js:3817 | teclado |
| C15 | Página Fn Layer (remapear camada Fn) e limpar funções Fn | `fnMapping.title` | menu "Fn Layer" (i18n 3722); editor de keymap | ✅ SET_FN 16 | bundle.pretty.js:4362; bundle.pretty.js:4365; SET_FN bundle.pretty.js:42951 | teclado |
| C16 | Editor de knob: atribuir CW, CCW e Press | `knobKey.title` | KnobEditorDialog (30077) / VendorAKnobDialog (28304) | ⚠️ gravação no keymap/encoder (opcode dedicado não confirmado) | bundle.pretty.js:5574; bundle.pretty.js:30077; bundle.pretty.js:28304 | teclado com knob |

## D. Teclas avançadas

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| D1 | Página Advanced Keys: escolher tipo, teclas vinculadas e ação | `advancedKey.title` | /advanced-key (151971), AdvancedKeyView (chunk lazy) | ✅ estrutura de teclas avançadas; RS via setAdvancedKey (41108) | bundle.pretty.js:5024; rota bundle.pretty.js:151971; bundle.pretty.js:41108 | teclado magnético |
| D2 | RS — Rapid Strike (compara profundidade de duas teclas) | `huafenda.advancedKey.typeText.RS` | Advanced Keys → tipo RS | ✅ setRSAdvancedKey (keycodes 1 e 2) | bundle.pretty.js:5539; bundle.pretty.js:41121 | teclado magnético |
| D3 | SOCD Clean com 4 modos (Up priority, Neutral, Last input, First input) | `advancedKey.directionalSocd.description` | Advanced Keys → SOCD | ⚠️ binding direcional + política SOCD | bundle.pretty.js:5001; modos bundle.pretty.js:4993-4999 | teclado/controlador |
| D4 | DKS — Dynamic Key Stroke com até 4 segmentos e 4 ações | `advancedKey.dksActionSettings` | Advanced Keys → DKS | ⚠️ ações gravadas nos dados de keymap | bundle.pretty.js:5055; aviso bundle.pretty.js:5020 | teclado magnético |
| D5 | MT — Hold/Tap | `huafenda.advancedKey.typeText.MT` | Advanced Keys → MT | ⚠️ tecla avançada (hold/click/long press/chain press) | bundle.pretty.js:5542; bundle.pretty.js:5029-5033 | teclado |
| D6 | TGL — Toggle | `huafenda.advancedKey.typeText.TGL` | Advanced Keys → TGL | ⚠️ tecla avançada | bundle.pretty.js:5543 | teclado |
| D7 | CB / RYCB — Combo (até 3 teclas simultâneas) | `huafenda.advancedKey.typeText.RYCB` | Advanced Keys → Combo | ✅ setCombinationMapping | bundle.pretty.js:5545; bundle.pretty.js:41127 | teclado |
| D8 | SNAP — Snap Mode (par de teclas, última vence) | `advancedKey.snapConfig` | Advanced Keys → SNAP | ⚠️ tecla avançada | bundle.pretty.js:5046 | teclado magnético |
| D9 | Lista de teclas avançadas configuradas, editar e excluir | `advancedKey.currentConfigured` | Advanced Keys → lista | ✅ GET/SET da estrutura de teclas avançadas | bundle.pretty.js:5028; leitura bundle.pretty.js:41237 | teclado |
| D10 | Bloqueio de conflito: uma tecla só pode ter uma tecla avançada | `advancedKey.keyAlreadyUsed` | diálogo de conflito | — nenhum HID — validação local | bundle.pretty.js:4070; bundle.pretty.js:5008 | teclado |

## E. Eixo magnético e actuação

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| E1 | Trigger Actuation Setting: distância de pressão e de liberação por tecla | `magneticAxis.normalMode.title` | /magnetic-axis (151988), MagneticAxisView (chunk lazy) | ⚠️ SET_KEYSTROKE 35 (enum) — o handler desta família é stub (41474); gravação real em outra família de protocolo | bundle.pretty.js:5287; rota bundle.pretty.js:151988; enum/handler 41474 | teclado magnético |
| E2 | Rapid Trigger (RT) / Full-Actuation Rapid Trigger | `magneticAxis.normalMode.fastTrigger` | aba Normal Mode | ⚠️ RT por tecla via buildModeCommand (payload numérico não decodificado) | bundle.pretty.js:5289; bundle.pretty.js:44552; bundle.pretty.js:44804 | teclado magnético |
| E3 | Dual stroke: press e release independentes | `magneticAxis.normalMode.dualStrokeMode` | aba Normal Mode | ⚠️ parâmetros de actuação por tecla (bloco magnético, opcode não isolado) | bundle.pretty.js:5297; bundle.pretty.js:44552 | teclado magnético |
| E4 | Whole Fast Mode (fast trigger em toda a actuação) | `magneticAxis.normalMode.wholeFastMode` | aba Normal Mode | ⚠️ parâmetros por tecla (bloco magnético) | bundle.pretty.js:5300; bundle.pretty.js:44552 | teclado magnético |
| E5 | Rampage Mode (resposta mais rápida) | `magneticAxis.normalMode.rampageMode` | aba Normal Mode | ⚠️ parâmetros por tecla (bloco magnético) | bundle.pretty.js:5302; bundle.pretty.js:44552 | teclado magnético |
| E6 | Deadzone superior e inferior (0-1,0 mm) | `magneticAxis.normalMode.deadzone` | aba Normal Mode | ⚠️ parâmetros por tecla (bloco magnético) | bundle.pretty.js:5304-5310; bundle.pretty.js:44552 | teclado magnético |
| E7 | RT Stab (estabilidade no fundo do curso) | `keyMapping.rtStab` | aba Normal Mode / keymap | ✅ SET_KBOPTION 9 (bit de opção) | bundle.pretty.js:3880; bundle.pretty.js:44645 | teclado magnético |
| E8 | Stability Mode / Anti-ghosting (compensação de vibração) | `settings.stabilityMode` | Other Settings e Magnetic Axis | ✅ SET_KBOPTION 9 | bundle.pretty.js:4187; bundle.pretty.js:3882; bundle.pretty.js:44645 | teclado magnético |
| E9 | Adaptive Dynamic Calibration (calibração automática em uso) | `settings.autoCalibration` | Other Settings | ⚠️ SET_KBOPTION 9 (bit de auto-calibração não verificado no payload) | bundle.pretty.js:4189; bundle.pretty.js:44645 | teclado magnético |
| E10 | Re-calibração manual: iniciar, parar, salvar, resetar (por tecla, verde quando calibrada) | `magneticAxis.calibration.title` | aba Calibration | ✅ SET_MAGNETISM_CAL 28 (início) e 30 (máx./parada) | bundle.pretty.js:5260; início bundle.pretty.js:44605; parada bundle.pretty.js:44613 | teclado magnético |
| E11 | Switch Selector (tipo de switch magnético: Magnetic Jade, Magneto, Outemu, Ice Jade…) | `settings.shaftTypes` | /shaft-type (151997), ShaftTypeView (chunk lazy) | ⚠️ setShaftType — implementação vazia nesta família (41477); gravação em outra variante | bundle.pretty.js:4223-4244; rota 151997; stub 41477 | teclado magnético |
| E12 | Actuation Test (teste de curso em tempo real, com histórico) | `travelTest.title` | diálogo Actuation Test | ✅ leitura de curso (notificação de travel) | bundle.pretty.js:5757-5766 | teclado magnético |
| E13 | Key Output Test (registra press/release reportados pelo dispositivo, até 200) | `travelTest.keyOutput` | diálogo Actuation Test → aba de saída | ✅ observa eventos do dispositivo | bundle.pretty.js:5766 | teclado |
| E14 | Seleção múltipla de teclas, limpar seleção, reset e salvar actuação | `magneticAxis.normalMode.selectAllKeys` | aba Normal Mode | ⚠️ SET_KEYSTROKE 35 em lote (mesma ressalva do E1) | bundle.pretty.js:5317; bundle.pretty.js:41474 | teclado magnético |

## F. Iluminação (teclado)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| F1 | Escolher efeito de iluminação (lista com ~120 efeitos, inclui Custom) | `lighting.effect` | /lighting (152057), LightingView (35389) → LightEffectView (34717) | ✅ SET_LEDPARAM 7 | bundle.pretty.js:3888; efeitos bundle.pretty.js:3941-4430; handler bundle.pretty.js:38566 | teclado |
| F2 | Cor do efeito (color picker, cor única / vibrante) | `lighting.color` | Lighting → painel de cor | ✅ SET_LEDPARAM 7 (byte de cor) | bundle.pretty.js:3889; bundle.pretty.js:38566 | teclado |
| F3 | Velocidade do efeito (lento → rápido) | `lighting.speed` | Lighting | ✅ SET_LEDPARAM 7 | bundle.pretty.js:3890 | teclado |
| F4 | Brilho (escuro → brilhante) | `lighting.brightness` | Lighting | ✅ SET_LEDPARAM 7 | bundle.pretty.js:3891 | teclado |
| F5 | Direção / opção do efeito (esquerda, direita, Z, U, padrões 1-5…) | `lighting.option` | Lighting → opções | ✅ SET_LEDPARAM 7 (byte de opção) | bundle.pretty.js:3892; opções bundle.pretty.js:4086-4108 | teclado |
| F6 | LED Strip (luz lateral): efeito, cor, velocidade, brilho | `lighting.ledStrip` | Lighting → aba LED Strip (LedStripView 35282) | ✅ SET_SLEDPARM 8 | bundle.pretty.js:3897; handler bundle.pretty.js:38688 | teclado com fita lateral |
| F7 | LOGO Light (efeito/cor/brilho/velocidade do logo) | `lighting.logoLight` | Lighting → aba LOGO | ⚠️ SET_SLEDPARM 8 ou canal de logo dedicado (não confirmado) | bundle.pretty.js:3898; bundle.pretty.js:38688 | teclado com logo iluminado |
| F8 | Light Switch (liga/desliga backlight pelo software) | `lighting.lightSwitch` | Lighting → interruptor | ✅ SET_LEDONOFF 5 (enum em 28084+) | bundle.pretty.js:3936; aviso bundle.pretty.js:3937 | teclado |
| F9 | Efeito Music Rhythm (id 100, oculto no seletor; acionado por tecla Audio Light) | `lighting.effects.musicRhythm` | tabela de efeitos (não aparece no picker) | ⚠️ efeito 100 na tabela (SET_LEDPARAM) — envio não verificado | bundle.pretty.js:3953; registro bundle.pretty.js:104673; capacidade bundle.pretty.js:108899 | teclado com áudio |
| F10 | Ler dados atuais e gravar no dispositivo (Read Data / Write to Device) | `lighting.writeToDevice` | Lighting → rodapé | ✅ GET_LEDPARAM 135 / SET_LEDPARAM 7 | bundle.pretty.js:3926-3927 | teclado |

## G. Iluminação por tecla (Light Edit)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| G1 | Pintar teclas individualmente (brush) com cor escolhida | `lighting.customKeyLighting` | Lighting → Light Edit (LightEditView 34878) | ✅ SAVE_CUSTOM_LAYER 12 | bundle.pretty.js:3918; view bundle.pretty.js:34878; handler bundle.pretty.js:38823 | teclado |
| G2 | Cor aleatória e limpar pintura | `lighting.randomColor` | Light Edit | ✅ SAVE_CUSTOM_LAYER 12 | bundle.pretty.js:3934; bundle.pretty.js:38823 | teclado |
| G3 | Selecionar camada custom (Custom Layer 1..N) | `lighting.customLayer` | Light Edit → seletor de camada | ✅ SAVE_CUSTOM_LAYER 12 / LOAD_CUSTOM_LAYER 140 | bundle.pretty.js:3929; bundle.pretty.js:38554 | teclado |
| G4 | Aplicar cor à tecla e ver índice de matriz | `lighting.applyColor` | Light Edit → painel da tecla | ✅ SAVE_CUSTOM_LAYER 12 | bundle.pretty.js:3908-3911; bundle.pretty.js:38823 | teclado |
| G5 | Ler camada custom do dispositivo (Read Data) | `lighting.readData` | Light Edit | ✅ LOAD_CUSTOM_LAYER 140 | bundle.pretty.js:38554 | teclado |

## H. Macros

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| H1 | Lista de macros com nome, tamanho e uso de armazenamento | `macro.macroList` | /new-macro (152032), NewMacroView (34040) → MacroListView (33912) | ✅ GET_MACRO 139 (getMacroList) | bundle.pretty.js:4751; view bundle.pretty.js:33912; leitura bundle.pretty.js:42606 | teclado, mouse |
| H2 | Criar novo macro | `macro.createMacro` | Macro List → “+ New Macro” | — nenhum HID até salvar | bundle.pretty.js:4752 | teclado, mouse |
| H3 | Gravar ações de teclado (start/stop recording) | `macro.startRecording` | editor de macro → Start Recording | — nenhum HID durante a gravação (captura local) | bundle.pretty.js:4769; bundle.pretty.js:4768 | teclado, mouse |
| H4 | Gravar ações de mouse (botões L/R/M, wheel, movimento com coordenadas) | `macro.mouse` | editor de macro → Select Mouse Action | — nenhum HID durante a gravação | bundle.pretty.js:4763-4766; bundle.pretty.js:4792-4796 | teclado, mouse |
| H5 | Lista de eventos: editar tecla, inserir passo depois, excluir passo | `macro.actionEventList` | MacroEventList (33741) | — nenhum HID até salvar | bundle.pretty.js:4813; bundle.pretty.js:4802-4806 | teclado, mouse |
| H6 | Loop Count (número de repetições) | `macro.loopCount` | editor de macro | ✅ gravado junto ao macro no SET_MACRO | bundle.pretty.js:4798; bundle.pretty.js:40616 | teclado, mouse |
| H7 | Modos de reprodução: Loop Execution / Always Play / Press to Play / Loop Until Key | `macroTypes.loopExecution` | editor de macro → Macro Type | ✅ byte de tipo no SET_MACRO 11 | bundle.pretty.js:4719-4727; bundle.pretty.js:40616 | teclado, mouse |
| H8 | Limpar eventos do macro (com confirmação; apaga também no dispositivo) | `macro.clearEvents` | editor de macro | ✅ SET_MACRO 11 (macro vazio) | bundle.pretty.js:4810; bundle.pretty.js:4740 | teclado |
| H9 | Salvar macro no dispositivo (com verificação de espaço) | `macro.saveToDevice` | editor de macro → Save to Device | ✅ SET_MACRO 11 | bundle.pretty.js:4812; bundle.pretty.js:40616 | teclado, mouse |
| H10 | Ler macros do dispositivo | `macro.macroList` | Macro List → recarregar | ✅ GET_MACRO 139 | bundle.pretty.js:42606 | teclado, mouse |
| H11 | Indicador de armazenamento (pool total / uso deste macro / bytes) | `macro.poolUsed` | editor de macro → rodapé | — nenhum HID — calculado | bundle.pretty.js:4821-4822 | teclado, mouse |
| H12 | Tocar macro pelo aplicativo | `macro.startRecording` | Macro List → play | ⚠️ PLAY_MACRO 13 (constante definida; chamada não localizada) | bundle.pretty.js:28078 | teclado, mouse |
| H13 | Nome do macro fixo (M1, M2, …) quando o firmware limita | `macro.macroNameFixed` | Macro List | — nenhum HID — regra de UI | bundle.pretty.js:4749 | teclado |

## I. Tela / OLED / LCD

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| I1 | Editor de tela OLED em canvas (brush e eraser) | `oled.title` | /oled (152066), OLEDView (38256) | — nenhum HID até gravar | bundle.pretty.js:5082; view bundle.pretty.js:38256; ferramentas bundle.pretty.js:5127-5128 | teclado com tela |
| I2 | Importar imagem (foto) para a tela | `oled.actions.importImage` | OLED → barra de ações | — nenhum HID até gravar | bundle.pretty.js:5130 | teclado com tela |
| I3 | Importar GIF (com limite de frames e parsing) | `oled.actions.importGif` | OLED → barra de ações | — nenhum HID até gravar | bundle.pretty.js:5131; worker de GIF bundle.pretty.js:36539 | teclado com tela |
| I4 | Gerenciar frames: adicionar, excluir, copiar anterior, limpar frame, apagar todos, delay por frame | `oled.labels.frameManagement` | OLED → painel de frames | — nenhum HID até gravar | bundle.pretty.js:5132-5136; bundle.pretty.js:5139-5141 | teclado com tela |
| I5 | Undo / Redo no editor | `oled.actions.undo` | OLED → barra de ferramentas | — nenhum HID | bundle.pretty.js:5126-5127 | teclado com tela |
| I6 | Preview de imagem e de animação | `oled.previewImage` | OLED → Preview | — nenhum HID | bundle.pretty.js:5084-5085 | teclado com tela |
| I7 | Write Image (grava imagem estática na tela) | `oled.writeImage` | OLED → Device Operations | ✅ SET_TFTLCDDATA 37 / GET_TFTLCDDATA 165 (família TFT); SET_OLEDPICDATA 33 em outras | bundle.pretty.js:5086; bundle.pretty.js:43594; bundle.pretty.js:43556 | teclado com tela |
| I8 | Write Animation (grava sequência de frames) | `oled.writeAnimation` | OLED → Device Operations | ✅ SET_OLEDGIFDATA 36 / TFT LCD 37 | bundle.pretty.js:5087; bundle.pretty.js:43446 | teclado com tela |
| I9 | Sync Time (envia data/hora para a tela) | `oled.syncTime` | OLED → Device Operations | ✅ SET_OLEDCLOCK 40 | bundle.pretty.js:5088; handler bundle.pretty.js:43355 | teclado com tela |
| I10 | Clear Screen (apaga todas as imagens da tela) | `oled.clearScreen` | OLED → Device Operations | ✅ GET_FLASHCHIPERASE 172 | bundle.pretty.js:5089; handler bundle.pretty.js:43389 | teclado com tela |
| I11 | Trocar idioma da tela (Chinese / English) | `oled.switchLanguage` | OLED → Device Operations | ✅ SET_OLEDLANGUAGE 39 | bundle.pretty.js:5090-5091; handler bundle.pretty.js:43291 | teclado com tela |
| I12 | Brilho da tela | `oled.screenBrightness` | OLED → cabeçalho | ⚠️ SET_OLEDOPTION 34 | bundle.pretty.js:5081 | teclado com tela |
| I13 | Efeito da tela (OLEDEFFECT) | `oled.title` | OLED (quando o modelo expõe) | ✅ SET_OLEDEFFECT 43 | bundle.pretty.js:43704 | teclado com tela |
| I14 | Parear/ler configurações da tela (idioma e brilho) | `oled.readScreenSettings` | OLED → botão de leitura | ✅ leitura de idioma/brilho da tela | bundle.pretty.js:5074-5075 | teclado com tela |
| I15 | Upload de imagens para tela LCD por slots (Upload All, remover, encodar) | `oled.lcdUploadAll` | OLED → LCD Upload (QMKLCDUploadComponent 37585) | ✅ SET_TFTLCDDATA 37 | bundle.pretty.js:5175-5180; bundle.pretty.js:37585 | teclado com LCD |
| I16 | Editor de imagem LCD: texto, desenho (pen/line/rect/circle), saturação, matiz, zoom, rotação, flip, remover fundo | `oled.lcdEditorTitle` | OLED → LCD Editor | — nenhum HID até upload | bundle.pretty.js:5185-5210 | teclado com LCD |
| I17 | Autorizar a tela na primeira utilização (Connect Screen / Authorize) | `oled.lcdAuthorizeLCD` | OLED → LCD | ✅ reabre o dispositivo de tela via WebHID | bundle.pretty.js:5181-5183 | teclado com tela |
| I18 | Ler versão de firmware da tela | `settings.readScreenFirmware` | Other Settings → versões | ✅ GET_OLED_VERSION 173 | bundle.pretty.js:4138; leitura bundle.pretty.js:41603 | teclado com tela |

## J. Configurações avançadas (Other Settings)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| J1 | Win Lock: desabilitar Win, Shift+Tab, Alt+Tab, Alt+F4 | `settings.winLock.title` | /settings (152084), SettingsView (145677) | ✅ quadro raw de 63 bytes do protocolo RLW (byte 0 = NR, bytes 12-15 = flags de bloqueio); em outras famílias, SET_KBOPTION 9 | bundle.pretty.js:4180-4184; handler 108636/108656; campo na tela 145891 | teclado |
| J2 | Key Debounce (nível, ~5 ms por nível) | `settings.keyDebounce.title` | Other Settings | ✅ SET_DEBOUNCE 6 | bundle.pretty.js:4161; handler bundle.pretty.js:43925; bundle.pretty.js:44886 | teclado |
| J3 | Key Response Time / Key Delay (nível) | `settings.keyDelay.title` | Other Settings | ⚠️ SET_KBOPTION 9 via setKeyboardOptions (campo de delay) — não confirmado | bundle.pretty.js:4274; 44645 (payload [9, system, fnLayer, debounce, rtStab, wasd]) | teclado |
| J4 | Polling Rate do teclado (125 Hz a 8000 Hz) | `settings.reportRate` | Other Settings | ✅ SET_REPORT 3 | bundle.pretty.js:4191; handler bundle.pretty.js:68684 | teclado |
| J5 | Factory Reset (restaura padrões de fábrica, com confirmação e estado de progresso) | `settings.factoryReset.title` | Other Settings | ✅ SET_RESERT 1 (teclado/controlador); RESET_MOUSE 14 (mouse) | bundle.pretty.js:4151-4158; handler 43774; mouse 75070 | teclado, mouse, controlador |
| J6 | Versões de firmware exibidas (teclado, mouse, receiver, tela) | `settings.version` | Other Settings → Device | ✅ GET_DEVICE_INFO 143 / GET_OLED_VERSION 173 | bundle.pretty.js:4245-4247; bundle.pretty.js:41494; bundle.pretty.js:41603 | teclado, mouse, dongle |

## K. Wireless, pareamento e energia

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| K1 | Pareamento do dongle (mouse ↔ receptor 2.4G) com contagem de 20 s e polling de estado | `settings.pairing.title` | Other Settings → Dongle Pairing (diálogo) | ✅ DongleEnterPair 5 e GetPairState 6 (quadro de 16 bytes do dongle) | bundle.pretty.js:4165-4175; bundle.pretty.js:145367-145394; enterPair bundle.pretty.js:78721; estado bundle.pretty.js:78738 | mouse + dongle |
| K2 | Tempo de desligamento do backlight em 2.4G e em Bluetooth | `settings.sleepTime.wirelessBacklightOffTime` | Other Settings → Wireless & Power | ✅ SET_SLEEPTIME 17 | bundle.pretty.js:4259-4262; campos bundle.pretty.js:146157-146200; handler bundle.pretty.js:43808 | teclado |
| K3 | Tempo de sono profundo em 2.4G e em Bluetooth (0-1080 min) | `settings.sleepTime.wirelessDeepSleepTime` | Other Settings → Wireless & Power | ✅ SET_SLEEPTIME 17 | bundle.pretty.js:4260-4263; bundle.pretty.js:146170-146200; bundle.pretty.js:43808 | teclado |
| K4 | Backlight Idle Timeout (minutos até apagar a luz) | `settings.sleepIdle.title` | Other Settings | ✅ SET_SLEEPTIME 17 / SET_KBOPTION | bundle.pretty.js:4268-4270; bundle.pretty.js:146111 | teclado |
| K5 | Primary Sleep Time (sleep primário do controlador) | `settings.primarySleepTime` | Other Settings | ✅ setPrimarySleepTime (protocolo do controlador) | bundle.pretty.js:4149; componente bundle.pretty.js:145248; chamada bundle.pretty.js:145279 | controlador HIT |
| K6 | Sleep do mouse: Bluetooth, 2.4G e tempo de sono do mouse | `mouse.sleepSettings` | Mouse → Performance | ✅ SET_BT_SLEEP 7 / SET_2_4G_SLEEP 6 | bundle.pretty.js:4913-4918; handler bundle.pretty.js:75736 | mouse |
| K7 | Smart Power Saving (apaga a luz ao mover) e Move to Wake | `mouse.smartPowerSaving` | Mouse → Performance | ✅ SET_OPTIONPARAM 83/84 (bloco de opções) | bundle.pretty.js:4833-4836; bundle.pretty.js:74788; bundle.pretty.js:74934 | mouse |
| K8 | Long-Range Mode (aumenta alcance e anti-interferência) | `mouse.longRange` | Mouse → Performance | ✅ SetLongRange 22 do dongle | bundle.pretty.js:4943; handler bundle.pretty.js:78797 | mouse + dongle |

## L. Mouse

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| L1 | Mouse Key Mapping: abas Regular / Combination / Macro / Disabled / Fire Key | `menu.mouse-key-mapping` | /mouse-key-mapping (152147), MouseKeyMappingView (149674) | ✅ SET_KEYMATRIX_MOUSE 80 (variante: SET_BUTTON 0) | bundle.pretty.js:152147; view bundle.pretty.js:149674; handler bundle.pretty.js:74177; variante bundle.pretty.js:75313 | mouse |
| L2 | Fire Key: tecla-alvo, intervalo (ms), repetição (0 = segurar) | `mouse.fireKey` | Mouse Key Mapping → aba Fire Key | ✅ setFireKey (bloco de macro/mouse) | bundle.pretty.js:4859-4862; bundle.pretty.js:74400 | mouse |
| L3 | Combinação de botões (até 3 teclas, com modificador) | `mouse.combination` | Mouse Key Mapping → aba Combination | ✅ setCombinationBinding | bundle.pretty.js:4861; bundle.pretty.js:74380 | mouse |
| L4 | Atribuir macro a um botão | `mouse.macro` | Mouse Key Mapping → aba Macro | ✅ setMacroBinding | bundle.pretty.js:74372 | mouse |
| L5 | Reset All Keys / Reset Key (com confirmação) | `mouse.resetAll` | Mouse Key Mapping | ✅ RESET de botões (SET_BUTTON/SET_ALL_BUTTONS) | bundle.pretty.js:4872-4875; bundle.pretty.js:74352; bundle.pretty.js:74212 | mouse |
| L6 | DPI Stages: ativar/desativar estágios e definir valor por estágio | `mouse.dpiSection` | /mouse-pointer (152156), MousePointerView (150662) | ✅ SET_SENSOR_DPI 16 | bundle.pretty.js:4895-4896; handler bundle.pretty.js:75940 | mouse |
| L7 | Reset DPI (restaura os valores padrão do perfil) | `mouse.resetDpi` | Mouse → Pointer | ✅ SET_SENSOR_DPI 16 (valores padrão) | bundle.pretty.js:4894; bundle.pretty.js:75940 | mouse |
| L8 | DPI Indicator Light: off / solid / breathing, com brilho e velocidade | `mouse.dpiLight` | Mouse → Pointer | ⚠️ SET_LED_PARAM 23 (enum em 73819) | bundle.pretty.js:4955-4961; enum bundle.pretty.js:73819 | mouse |
| L9 | Pointer Sensitivity (1-100) com trava Lock X/Y | `mouse.sensitivity` | Mouse → Pointer | ✅ SET_OPTIONPARAM 83/84 | bundle.pretty.js:4898-4900; bundle.pretty.js:74788 | mouse |
| L10 | Polling Rate do mouse (Hz) | `mouse.reportRate` | Mouse → Performance (151284) | ✅ SET_POLLING_RATE 8 | bundle.pretty.js:4888; handler bundle.pretty.js:75625 | mouse |
| L11 | Button Response: Stable / Extreme | `mouse.keyResponse` | Mouse → Performance | ⚠️ SET_KEY_RESPONSE 12 | bundle.pretty.js:4927-4930; uso bundle.pretty.js:75779 | mouse |
| L12 | Sensor Mode: LP / HP / Corded e 20K FPS Scan Rate | `mouse.sensorMode` | Mouse → Performance | ⚠️ SET_FPS_20000 21 (enum 73819) | bundle.pretty.js:4922-4925; bundle.pretty.js:4938 | mouse |
| L13 | Motion Sync (suaviza a trajetória no sensor) | `mouse.motionSync` | Mouse → Performance | ⚠️ SET_MOTION_SYNC 20 (enum 73819) | bundle.pretty.js:4920-4921 | mouse |
| L14 | Angle Tune (±30°) com habilitar/desabilitar | `mouse.angleTune` | Mouse → Performance | ⚠️ SET_ANGLE_TUNE 24 (enum 73819) | bundle.pretty.js:4940-4942 | mouse |
| L15 | Always Fire (sensor no máximo por um tempo determinado) | `mouse.alwaysFire` | Mouse → Performance | ⚠️ SET_DOWNCOUNT 11 / SET_FPS_20000 21 | bundle.pretty.js:4951-4954 | mouse |
| L16 | Lift-off Distance (altura em que o sensor para de rastrear) | `mouse.liftCutoff` | Mouse → Performance | ⚠️ SET_LIFT_CUTOFF 17 (enum 73819; handler não localizado) | bundle.pretty.js:4905-4906 | mouse |
| L17 | Debounce / Key Response Time do mouse (ms) | `mouse.debounce` | Mouse → Performance | ⚠️ SET_DEBOUNCE 17 (enum 73819; handler não localizado) | bundle.pretty.js:4907-4908 | mouse |
| L18 | Wheel Release Delay (ms antes de tratar o clique da roda) | `mouse.wheelSimulate` | Mouse → Performance | ✅ SET_WHEEL_RELEASE_TIME 5 | bundle.pretty.js:4909-4910; uso bundle.pretty.js:75707 | mouse |
| L19 | Line Correction (corrige jitter em linhas retas) | `mouse.lineCorrection` | Mouse → Performance | ✅ SET_LINE_CORRECTION 18 | bundle.pretty.js:4901-4902; uso bundle.pretty.js:75835 | mouse |
| L20 | Ripple Control (reduz ruído do sensor em movimento lento) | `mouse.rippleControl` | Mouse → Performance | ✅ SET_RIPPLE_CONTROL 19 | bundle.pretty.js:4903-4904; uso bundle.pretty.js:75841 | mouse |
| L21 | Kill Mode (EM5 PRO: mais desempenho, mais consumo) | `mouse.em5Pro.killMode` | Mouse → Performance → Advanced Settings | ⚠️ SET_OPTIONPARAM 83/84 | bundle.pretty.js:4934-4935 | mouse EM5 PRO |
| L22 | Iluminação do mouse: efeito, brilho, velocidade, cores, direção | `mouse.lighting` | /mouse-lighting (152174), MouseLightingView (151707) | ⚠️ SET_LED_PARAM 23 | bundle.pretty.js:4837-4842; efeitos bundle.pretty.js:4847-4856; enum bundle.pretty.js:73819 | mouse |
| L23 | Perfil onboard do mouse (troca de perfil gravado no dispositivo) | `mouse.onboardProfile` | Mouse → cabeçalho (MouseProfileSwitcher 148780) | ✅ SET_PROFILE 5 (família mouse) | bundle.pretty.js:4879; bundle.pretty.js:148780; bundle.pretty.js:75002 | mouse |
| L24 | LED indicator do receptor (polling rate ou bateria, com cores por faixa) | `mouse.dongleLEDIndicator` | Mouse → Pointer | ⚠️ SET_RECEIVER_LED 25 (enum 73819) | bundle.pretty.js:4945-4950 | mouse + dongle |

## M. Dongle / dock (tela e luz)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| M1 | Dock Lighting: efeito (off, steady, breathing, spectrum, wave, chase), brilho, velocidade, cor | `receiver.power` | /receiver-lighting (152129), ReceiverLightingView (chunk lazy) | ✅ SetDongleRGB 20 / SetDongleRGBBar 24 / SetDongle3RGB 44 | bundle.pretty.js:5886-5895; rota bundle.pretty.js:152129; handler bundle.pretty.js:78837; enum bundle.pretty.js:76682 | dongle/dock |
| M2 | Dock Screen: modo de reprodução (manual / loop) e intervalo do loop | `receiver.playbackMode` | /receiver-screen (152138), ReceiverScreenView (chunk lazy) | ⚠️ WriteFlashData 7 (bloco de configuração de reprodução — não decodificado) | bundle.pretty.js:5872-5876; rota bundle.pretty.js:152138 | dongle/dock |
| M3 | Canvas de desenho do dock (brush, tamanho, eraser, preencher, limpar frame, undo/redo) | `receiver.canvas` | Receiver Screen → canvas | — nenhum HID até gravar | bundle.pretty.js:5898-5905 | dongle/dock |
| M4 | Frames do dock: adicionar, duplicar, excluir, intervalo, preview | `receiver.frame` | Receiver Screen → frames | — nenhum HID até gravar | bundle.pretty.js:5906-5913 | dongle/dock |
| M5 | Importar imagem/GIF para a tela do dock | `receiver.import` | Receiver Screen → importar | — nenhum HID até gravar | bundle.pretty.js:5907 | dongle/dock |
| M6 | Write current image / Write animation para o dock | `receiver.writeImage` | Receiver Screen → gravar | ✅ WriteFlashData 7 | bundle.pretty.js:5914-5915; handler bundle.pretty.js:77637 | dongle/dock |
| M7 | Limpar a tela do dock (apaga imagens e animações salvas) | `receiver.clearConfirm` | Receiver Screen → Clear | ⚠️ ClearSetting 9 | bundle.pretty.js:5879; enum bundle.pretty.js:76682 | dongle/dock |
| M8 | Time sync do dock | `receiver.timeSent` | Receiver Screen | ⚠️ comando de sincronismo de hora do dongle (não confirmado) | bundle.pretty.js:5880 | dongle/dock |
| M9 | Status do dock e do mouse (dock conectado / mouse online-offline) | `receiver.connected` | Receiver Screen → cabeçalho | ⚠️ DeviceOnLine 3 / BatteryLevel 4 | bundle.pretty.js:5883-5884; enum bundle.pretty.js:76682 | dongle/dock |

## N. Headset / áudio (GX2)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| N1 | Equalizer: 5+ bandas com tipo de filtro, frequência, ganho e Q/slope | `eq.title` | /equalizer (152113), EqualizerView (chunk lazy) | ⚠️ protocolo de áudio do GX2 (chunk não presente no disco) | bundle.pretty.js:5813-5822; rota bundle.pretty.js:152113 | headset GX2 |
| N2 | EQ global: ganho global e bypass | `eq.globalGain` | Equalizer → barra superior | ⚠️ protocolo de áudio do GX2 | bundle.pretty.js:5829; bundle.pretty.js:5822 | headset GX2 |
| N3 | Read device / Apply / Save to device | `eq.save` | Equalizer → rodapé | ⚠️ protocolo de áudio do GX2 | bundle.pretty.js:5823-5827 | headset GX2 |
| N4 | Exportar / importar preset de EQ | `eq.export` | Equalizer → presets | — nenhum HID (arquivo local) | bundle.pretty.js:5824-5825 | headset GX2 |
| N5 | Factory reset do EQ | `eq.factoryReset` | Equalizer → avançado | ⚠️ reset do dispositivo de áudio | bundle.pretty.js:5867-5868 | headset GX2 |
| N6 | Iluminação do GX2: Breathing / Flowing gradient / Off | `gx2Lighting.selectMode` | /gx2-lighting (152121), Gx2LightingView (chunk lazy) | ⚠️ comandos de luz do GX2 (chunk não presente) | bundle.pretty.js:5799-5801; rota bundle.pretty.js:152121 | headset GX2 |

## O. Controlador (HIT / gamepad)

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| O1 | Telas do controlador HIT: atalhos hit/keys, hit/magnetic, hit/advanced, hit/macros, hit/settings, hit/screen | `menu.gamepad` | rotas hit/* (151940-151960) redirecionam para as telas equivalentes | ⚠️ mesmos comandos da tela de destino | bundle.pretty.js:151940-151960 | controlador HIT |
| O2 | Competition Lock (desabilita os seis botões de sistema) | `settings.controller.lock` | Other Settings → Controller | ⚠️ SET_KBOPTION 9 (bit de lock) | bundle.pretty.js:4140-4141; bundle.pretty.js:44645 | controlador HIT |
| O3 | Turbo response mode (quick/no memory, quick/remember, delayed/remember) | `settings.controller.turbo` | Other Settings → Controller | ⚠️ SET_KBOPTION 9 | bundle.pretty.js:4142-4145; bundle.pretty.js:44645 | controlador HIT |
| O4 | D-pad as left stick | `settings.controller.dpad` | Other Settings → Controller | ⚠️ SET_KBOPTION 9 | bundle.pretty.js:4146-4147; bundle.pretty.js:44645 | controlador HIT |
| O5 | Gamepad mode: habilitar e escolher tipo de controle (Xbox 360 / Classic) | `gamepad.title` | /gamepad (151980), GamePadView (chunk lazy) | ⚠️ configuração de gamepad (SET_KBOPTION / bloco próprio) | bundle.pretty.js:5674-5678; rota bundle.pretty.js:151980 | teclado com gamepad |
| O6 | Gamepad mapping: tecla do teclado → ação do controle (eixos, botões, sticks, gatilhos) | `gamepad.mapping` | Gamepad → mapa | ⚠️ keymap com códigos de gamepad | bundle.pretty.js:5680-5683; ações bundle.pretty.js:5693-5747 | teclado com gamepad |
| O7 | Limpar mapeamento / restaurar todos os mapeamentos padrão | `gamepad.clearMapping` | Gamepad → mapa | ⚠️ SET_KEYMATRIX 10 | bundle.pretty.js:5684-5685 | teclado com gamepad |
| O8 | Abrir gamepad tester (site externo) | `gamepad.openTester` | Gamepad → botão | — nenhum HID — abre URL | bundle.pretty.js:5690 | teclado com gamepad |

## P. Ferramentas e telas de diagnóstico

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| P1 | Keyboard Test (teste de componentes do teclado) | `keyMapping.title` | /keyboard-test (152023), KeyboardTestView (chunk lazy) | ⚠️ leitura da matriz / eventos de tecla | bundle.pretty.js:152023 | teclado |
| P2 | Send HID (envia comando cru para o dispositivo) | `hidDebug.title` | /send-hid (152041), SendHIDView (chunk lazy) | ⚠️ comando cru (raw) pelo transporte HID | bundle.pretty.js:152041 | qualquer |
| P3 | Cache Test (testa o cache de dados do dispositivo) | `keyMapping.readConfig` | /cache-test (152049), CacheTestView (chunk lazy) | ⚠️ leituras de páginas do dispositivo | bundle.pretty.js:152049 | teclado |

## Q. App Electron 3.2.31 (React) — telas adicionais

| # | Recurso (UI) | i18n | Tela / rota | Efeito no dispositivo | Evidência | Tipos |
|---|---|---|---|---|---|---|
| Q1 | Key Scheme Library (biblioteca de esquemas de teclas) | `键方案库` | app Electron 3.2.31 (chunk i18n) | ⚠️ não confirmado — tela não mapeada | app_v4/resources/app/dist/js/5789724e.js (mapa i18n: '键方案库' → 'Key Scheme Library') | teclado |
| Q2 | Recovery Mode (救援模式) para dispositivo que não responde | `救援模式` | app Electron 3.2.31 | ⚠️ não confirmado — provável reflash/recuperação | app_v4/resources/app/dist/js/5789724e.js ('救援模式' → 'Recovery Mode') | teclado |
| Q3 | Community Share: compartilhar/baixar esquemas de teclas, efeitos de luz e animações | `社区分享` | app Electron 3.2.31 | — nenhum HID — nuvem | app_v4/resources/app/dist/js/5789724e.js ('社区分享'/'灯效分享'/'动画分享'/'键方案分享') | app |
| Q4 | Device ID / vinculação do dispositivo ao app | `请输入您的设备id` | app Electron 3.2.31 | ⚠️ não confirmado | app_v4/resources/app/dist/js/5789724e.js | app |

## Incertezas (marcadas como não confirmado)

1. **Equalizer e iluminação do GX2** — as telas existem (`/equalizer`, `/gx2-lighting`) e o i18n está completo, mas o chunk que fala com o headset não está no disco; o transporte do EQ não foi confirmado.
2. **Dock/receiver screen** — o protocolo do dongle está no bundle (quadro próprio: `WriteFlashData` 7, `SetDongleRGB` 20, `ClearSetting` 9), mas o componente da tela é chunk lazy; o mapeamento byte a byte da imagem não foi verificado.
3. **Opções do mouse sem handler localizado** — `SET_ANGLE_TUNE` 24, `SET_MOTION_SYNC` 20, `SET_FPS_20000` 21, `SET_LIFT_CUTOFF` 17, `SET_RECEIVER_LED` 25 e `SET_LED_PARAM` 23 aparecem no enum do protocolo (linha 73819) e são usados pela tela, mas o método que monta o pacote está no chunk da `MousePerformanceView`.
4. **Knob** — a UI de CW/CCW/Press existe (`KnobEditorDialog`), mas o caminho de gravação (keymap do encoder x opcode dedicado) não foi confirmado.
5. **Tipos de tecla avançada DKS/SOCD/MT/TGL/SNAP** — a UI e as validações estão no bundle; o armazenamento é na estrutura de keymap, sem opcode dedicado localizado. RS e Combo têm handler explícito.
6. **Teclas avançadas, eixo magnético, keyboard test, gamepad e receiver screen** — os componentes são chunks lazy ausentes; a existência está provada pela rota + i18n + handlers de protocolo, não pela leitura do componente.
7. **Recursos do Electron 3.2.31** (Key Scheme Library, Recovery Mode, Community Share, Device ID) — provados apenas pelo mapa de i18n `5789724e.js`; a tela e o efeito no dispositivo não foram mapeados.
8. **Firmware** — não há tela de atualização de firmware no app web: só leitura de versão (teclado/receiver/tela) e o opcode `ENTER_BOOTLOADER` 127 disparado por atalho de tecla. Um updater, se existir, está fora do bundle web.
9. **Music Rhythm** — o efeito existe na tabela (id 100) mas está `hiddenInPicker`; é acionado por função de tecla (Audio Light), não por uma tela dedicada. Não há tela de "screen colour sync" no bundle.

## Lista simples de recursos (uma por linha, para diff)

Login de conta (e-mail e senha; conta de teste aceita qualquer credencial)
Login SSO via Shopify (callback)
Perfil / conta do usuário (rota protegida)
Troca de idioma da interface (8 locales: en, zh, ja, de, ko, it, es, fr)
Tema claro / escuro / sistema
Diálogo de feedback (título, e-mail, modelo, detalhes)
Update Log (histórico de versões)
Sobre (About)
Log de comunicação HID (copiar, baixar, pausar, limpar; 5000 entradas)
Páginas de erro 404 e 403
Menu lateral filtrado por categoria de dispositivo (keyboard / mouse / headphone / controller)
Página de demonstração de componentes (Test UI)
Device Manager: lista de conectados, conectar, desconectar, definir ativo
Bind Device (seleção do dispositivo via WebHID)
Diagnóstico de dispositivo (código para suporte)
Script de permissões udev para Linux (download e instruções)
Lista de modelos suportados e navegadores compatíveis
Avisos de dispositivo dormindo (teclado/mouse) com instruções de despertar
Troca de dispositivo ativo sem recarregar (device switcher)
Indicador de modo de conexão (Wired / 2.4G / Bluetooth)
Bateria e estado de carregamento
Editor de teclado virtual com seleção de tecla e layout do modelo
Seleção de camada (Base / Fn / camadas extras)
Seleção de perfil do dispositivo (1-4) e indicação do perfil atual
Mapear tecla para tecla normal
Mapear tecla para função Fn (mídia, luz, perfil, sistema)
Mapear tecla para macro existente
Desabilitar tecla (com aviso e confirmação)
Combinação de teclas personalizada (até 3 teclas, separadas por +)
Keycode personalizado (KC_XXX ou hexadecimal)
Reset Key / Reset All Keys (com escopo por camada)
Ler configuração do teclado e aplicar configuração
Salvar / exportar / importar perfil (arquivo)
Seleção de layout do teclado (layout do modelo)
Modo interativo e exibição de rótulos das teclas
Página Fn Layer (remapear camada Fn) e limpar funções Fn
Editor de knob: atribuir CW, CCW e Press
Página Advanced Keys: escolher tipo, teclas vinculadas e ação
RS — Rapid Strike (compara profundidade de duas teclas)
SOCD Clean com 4 modos (Up priority, Neutral, Last input, First input)
DKS — Dynamic Key Stroke com até 4 segmentos e 4 ações
MT — Hold/Tap
TGL — Toggle
CB / RYCB — Combo (até 3 teclas simultâneas)
SNAP — Snap Mode (par de teclas, última vence)
Lista de teclas avançadas configuradas, editar e excluir
Bloqueio de conflito: uma tecla só pode ter uma tecla avançada
Trigger Actuation Setting: distância de pressão e de liberação por tecla
Rapid Trigger (RT) / Full-Actuation Rapid Trigger
Dual stroke: press e release independentes
Whole Fast Mode (fast trigger em toda a actuação)
Rampage Mode (resposta mais rápida)
Deadzone superior e inferior (0-1,0 mm)
RT Stab (estabilidade no fundo do curso)
Stability Mode / Anti-ghosting (compensação de vibração)
Adaptive Dynamic Calibration (calibração automática em uso)
Re-calibração manual: iniciar, parar, salvar, resetar (por tecla, verde quando calibrada)
Switch Selector (tipo de switch magnético: Magnetic Jade, Magneto, Outemu, Ice Jade…)
Actuation Test (teste de curso em tempo real, com histórico)
Key Output Test (registra press/release reportados pelo dispositivo, até 200)
Seleção múltipla de teclas, limpar seleção, reset e salvar actuação
Escolher efeito de iluminação (lista com ~120 efeitos, inclui Custom)
Cor do efeito (color picker, cor única / vibrante)
Velocidade do efeito (lento → rápido)
Brilho (escuro → brilhante)
Direção / opção do efeito (esquerda, direita, Z, U, padrões 1-5…)
LED Strip (luz lateral): efeito, cor, velocidade, brilho
LOGO Light (efeito/cor/brilho/velocidade do logo)
Light Switch (liga/desliga backlight pelo software)
Efeito Music Rhythm (id 100, oculto no seletor; acionado por tecla Audio Light)
Ler dados atuais e gravar no dispositivo (Read Data / Write to Device)
Pintar teclas individualmente (brush) com cor escolhida
Cor aleatória e limpar pintura
Selecionar camada custom (Custom Layer 1..N)
Aplicar cor à tecla e ver índice de matriz
Ler camada custom do dispositivo (Read Data)
Lista de macros com nome, tamanho e uso de armazenamento
Criar novo macro
Gravar ações de teclado (start/stop recording)
Gravar ações de mouse (botões L/R/M, wheel, movimento com coordenadas)
Lista de eventos: editar tecla, inserir passo depois, excluir passo
Loop Count (número de repetições)
Modos de reprodução: Loop Execution / Always Play / Press to Play / Loop Until Key
Limpar eventos do macro (com confirmação; apaga também no dispositivo)
Salvar macro no dispositivo (com verificação de espaço)
Ler macros do dispositivo
Indicador de armazenamento (pool total / uso deste macro / bytes)
Tocar macro pelo aplicativo
Nome do macro fixo (M1, M2, …) quando o firmware limita
Editor de tela OLED em canvas (brush e eraser)
Importar imagem (foto) para a tela
Importar GIF (com limite de frames e parsing)
Gerenciar frames: adicionar, excluir, copiar anterior, limpar frame, apagar todos, delay por frame
Undo / Redo no editor
Preview de imagem e de animação
Write Image (grava imagem estática na tela)
Write Animation (grava sequência de frames)
Sync Time (envia data/hora para a tela)
Clear Screen (apaga todas as imagens da tela)
Trocar idioma da tela (Chinese / English)
Brilho da tela
Efeito da tela (OLEDEFFECT)
Parear/ler configurações da tela (idioma e brilho)
Upload de imagens para tela LCD por slots (Upload All, remover, encodar)
Editor de imagem LCD: texto, desenho (pen/line/rect/circle), saturação, matiz, zoom, rotação, flip, remover fundo
Autorizar a tela na primeira utilização (Connect Screen / Authorize)
Ler versão de firmware da tela
Win Lock: desabilitar Win, Shift+Tab, Alt+Tab, Alt+F4
Key Debounce (nível, ~5 ms por nível)
Key Response Time / Key Delay (nível)
Polling Rate do teclado (125 Hz a 8000 Hz)
Factory Reset (restaura padrões de fábrica, com confirmação e estado de progresso)
Versões de firmware exibidas (teclado, mouse, receiver, tela)
Pareamento do dongle (mouse ↔ receptor 2.4G) com contagem de 20 s e polling de estado
Tempo de desligamento do backlight em 2.4G e em Bluetooth
Tempo de sono profundo em 2.4G e em Bluetooth (0-1080 min)
Backlight Idle Timeout (minutos até apagar a luz)
Primary Sleep Time (sleep primário do controlador)
Sleep do mouse: Bluetooth, 2.4G e tempo de sono do mouse
Smart Power Saving (apaga a luz ao mover) e Move to Wake
Long-Range Mode (aumenta alcance e anti-interferência)
Mouse Key Mapping: abas Regular / Combination / Macro / Disabled / Fire Key
Fire Key: tecla-alvo, intervalo (ms), repetição (0 = segurar)
Combinação de botões (até 3 teclas, com modificador)
Atribuir macro a um botão
Reset All Keys / Reset Key (com confirmação)
DPI Stages: ativar/desativar estágios e definir valor por estágio
Reset DPI (restaura os valores padrão do perfil)
DPI Indicator Light: off / solid / breathing, com brilho e velocidade
Pointer Sensitivity (1-100) com trava Lock X/Y
Polling Rate do mouse (Hz)
Button Response: Stable / Extreme
Sensor Mode: LP / HP / Corded e 20K FPS Scan Rate
Motion Sync (suaviza a trajetória no sensor)
Angle Tune (±30°) com habilitar/desabilitar
Always Fire (sensor no máximo por um tempo determinado)
Lift-off Distance (altura em que o sensor para de rastrear)
Debounce / Key Response Time do mouse (ms)
Wheel Release Delay (ms antes de tratar o clique da roda)
Line Correction (corrige jitter em linhas retas)
Ripple Control (reduz ruído do sensor em movimento lento)
Kill Mode (EM5 PRO: mais desempenho, mais consumo)
Iluminação do mouse: efeito, brilho, velocidade, cores, direção
Perfil onboard do mouse (troca de perfil gravado no dispositivo)
LED indicator do receptor (polling rate ou bateria, com cores por faixa)
Dock Lighting: efeito (off, steady, breathing, spectrum, wave, chase), brilho, velocidade, cor
Dock Screen: modo de reprodução (manual / loop) e intervalo do loop
Canvas de desenho do dock (brush, tamanho, eraser, preencher, limpar frame, undo/redo)
Frames do dock: adicionar, duplicar, excluir, intervalo, preview
Importar imagem/GIF para a tela do dock
Write current image / Write animation para o dock
Limpar a tela do dock (apaga imagens e animações salvas)
Time sync do dock
Status do dock e do mouse (dock conectado / mouse online-offline)
Equalizer: 5+ bandas com tipo de filtro, frequência, ganho e Q/slope
EQ global: ganho global e bypass
Read device / Apply / Save to device
Exportar / importar preset de EQ
Factory reset do EQ
Iluminação do GX2: Breathing / Flowing gradient / Off
Telas do controlador HIT: atalhos hit/keys, hit/magnetic, hit/advanced, hit/macros, hit/settings, hit/screen
Competition Lock (desabilita os seis botões de sistema)
Turbo response mode (quick/no memory, quick/remember, delayed/remember)
D-pad as left stick
Gamepad mode: habilitar e escolher tipo de controle (Xbox 360 / Classic)
Gamepad mapping: tecla do teclado → ação do controle (eixos, botões, sticks, gatilhos)
Limpar mapeamento / restaurar todos os mapeamentos padrão
Abrir gamepad tester (site externo)
Keyboard Test (teste de componentes do teclado)
Send HID (envia comando cru para o dispositivo)
Cache Test (testa o cache de dados do dispositivo)
Key Scheme Library (biblioteca de esquemas de teclas)
Recovery Mode (救援模式) para dispositivo que não responde
Community Share: compartilhar/baixar esquemas de teclas, efeitos de luz e animações
Device ID / vinculação do dispositivo ao app
