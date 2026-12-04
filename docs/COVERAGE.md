# Cobertura total

Documento gerado por `tools/merge-coverage.py` a partir dos oito JSONL de `re/analysis/coverage/`. Não editar à mão: qualquer número abaixo sai do registro consolidado `items.jsonl`.

## Números

- total de itens: **4000**

| status | itens |
|---|---:|
| COVERED | 1675 |
| PARTIAL | 767 |
| MISSING | 722 |
| OUT_OF_SCOPE | 836 |

Lacuna real (**MISSING + PARTIAL**): **1489** itens (722 MISSING + 767 PARTIAL), **47.1%** do total sem os OUT_OF_SCOPE (1489/3164).

## Por arquivo (8 camadas)

| arquivo | JSONL | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---|---:|---:|---:|---:|---:|
| ui-string | [ui-string.jsonl](../re/analysis/coverage/ui-string.jsonl) | 1589 | 119 | 332 | 575 | 563 |
| ui-component | [ui-component.jsonl](../re/analysis/coverage/ui-component.jsonl) | 599 | 241 | 78 | 110 | 170 |
| service | [service.jsonl](../re/analysis/coverage/service.jsonl) | 96 | 33 | 6 | 0 | 57 |
| format | [format.jsonl](../re/analysis/coverage/format.jsonl) | 63 | 19 | 14 | 8 | 22 |
| field | [field.jsonl](../re/analysis/coverage/field.jsonl) | 66 | 27 | 23 | 16 | 0 |
| wire | [wire.jsonl](../re/analysis/coverage/wire.jsonl) | 285 | 17 | 240 | 9 | 19 |
| route | [route.jsonl](../re/analysis/coverage/route.jsonl) | 19 | 7 | 3 | 4 | 5 |
| model | [model.jsonl](../re/analysis/coverage/model.jsonl) | 1283 | 1212 | 71 | 0 | 0 |

## Por camada declarada na linha

| camada | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---:|---:|---:|---:|---:|
| default | 10 | 10 | 0 | 0 | 0 |
| field | 34 | 20 | 14 | 0 | 0 |
| format | 15 | 5 | 3 | 1 | 6 |
| iede | 9 | 0 | 1 | 0 | 8 |
| interaction | 15 | 1 | 2 | 12 | 0 |
| model | 1283 | 1212 | 71 | 0 | 0 |
| persist | 13 | 0 | 4 | 5 | 4 |
| route | 19 | 7 | 3 | 4 | 5 |
| serialvalid | 16 | 4 | 6 | 2 | 4 |
| service | 96 | 33 | 6 | 0 | 57 |
| ui-component | 599 | 241 | 78 | 110 | 170 |
| ui-string | 1589 | 119 | 332 | 575 | 563 |
| validation | 17 | 6 | 7 | 4 | 0 |
| wire | 285 | 17 | 240 | 9 | 19 |

## MISSING, por área e por quê

### format

**prefixo `format`** — 1 item

- `format.mp3` (.mp3) — som de clique do teclado virtual; não embarcamos áudio nem tocamos som

### interaction

**interações de tela (`ui.json`)** — 12 itens

- `interaction.arrow_increment_numeric` (setas ↑/↓ incrementam input numérico) — nenhum handler de seta; o campo numérico muda por arrasto ou texto
- `interaction.canvas_context_menu` (botão direito suprimido no canvas) — não há canvas de edição para suprimir o botão direito
- `interaction.color_picker` (color picker (saturação/matiz/swatch)) — cor só por paleta fixa de 8 cores (DPI); sem seletor de matiz, saturação ou swatch livre
- `interaction.drag_dks_point` (arrastar o ponto azul (DKS/动态键程) entre estágios) — não existe editor de DKS; a página magnética edita travel, lift, RT e zona morta por valor, nunca um ponto arrastável entre estágios
- `interaction.freehand_draw` (desenho à mão livre (mousedown/move/up)) — não há canvas de desenho; a tela recebe imagem PNG/JPEG pronta
- `interaction.macro_key_recorder` (gravador de macro captura keydown/keyup/mousedown/mouseup globais) — macro é escrito como linha de texto; não há gravador de keydown/keyup/mousedown/mouseup
- `interaction.pagination_input` (paginação com input de página + elipses) — a lista de macros é uma grade única; não há paginação com input de página nem elipses
- `interaction.space_drag_pan` (segurar Space + arrastar = pan do canvas) — o canvas não se move: não há pan nem atalho de Space
- `interaction.touch_drag_color_slider` (arrastar sliders do color picker por toque) — sem color picker, não há slider de cor para arrastar por toque
- `interaction.undo_redo_shortcut` (Ctrl+Z / Ctrl+Y desfazer/refazer) — nenhum Ctrl+Z/Ctrl+Y; a edição só tem descarte antes de confirmar
- `interaction.wheel_canvas_zoom` (roda do mouse = zoom do canvas (escala 1..5)) — o keymap é desenhado em escala fixa; não há zoom de canvas
- `interaction.wheel_numeric_field` (roda do mouse altera valor de campo numérico) — a roda não altera campo numérico; nenhum handler de scroll

### persist

**prefixo `persist`** — 5 itens

- `persist.p04` (localStorage: key `DeviceGun_<deviceId>`) — tabela de recuo (recoil/gun) por dispositivo não existe na CLI nem na GUI
- `persist.p05` (localStorage: single-value preference keys) — nenhuma preferência é gravada: não há chave nem arquivo para idioma, fundo, prompts ou switches
- `persist.p07` (file: %APPDATA%\EPOMAKER Driver v4\main-language.json (app.getPath('userData'))) — não há escolha de idioma da interface nem main-language.json; a GUI é PT-BR fixa
- `persist.p08` (file: <install dir>/clickLanguage (app.getAppPath())) — não há marcador de idioma já escolhido (clickLanguage)
- `persist.p12` (OS autostart entry: setLoginItemSettings({openAtLogin, path: execPath})) — não há toggle de iniciar com o sistema (autostart/login item)

### route

**改键设置** — 1 item

- `route.mouse-remap` (改键设置) — a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse

**灯光协同** — 1 item

- `route.light-sync` (灯光协同) — sincronia de luz entre dispositivos não existe em lugar nenhum

**灯光设置** — 1 item

- `route.lighting` (灯光设置) — nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação

**行程校准** — 1 item

- `route.travel-calibration` (行程校准) — calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI

### serialvalid

**prefixo `serialvalid`** — 2 itens

- `serialvalid.v05` (Macro key balance) — não há checagem de par press/release: o parser aceita press sem release e o slot fica com tecla presa
- `serialvalid.v06` (Display name length) — nenhuma validação de nome com 20 caracteres em backup, CLI ou GUI

### ui-component

**chunk `3790fc64.js`** — 18 itens

- `component.3790fc64.1.Ge` (Ge) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.Je` (Je) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.Ve` (Ve) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.Ye` (Ye) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.e` ($e) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.fe` (fe) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.he` (he) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.n` (n) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.pe` (pe) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.qe` (qe) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.render` (render) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.render.2` (render) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.render.3` (render) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.render.4` (render) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.render.5` (render) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.3790fc64.1.xt` (Page_灯光设置页 (xt)) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação

**chunk `4790de3e.js`** — 32 itens

- `component.4790de3e.1.ui` (LightSync (ui)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1011.Jo` (Jo) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1011.qo` (qo) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1017.er` (er) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1064.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1064.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1069.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1069.ar` (ar) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1069.cr` (cr) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1212.Cr` (Cr) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1212.Rr` (Rr) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1353.Xr` (Xr) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1373.Jr` (LightSync (Jr)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.1373.qr` (qr) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.255.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.279.Pi` (Pi) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.279.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.279.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.283.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.442.Zi` (Zi) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.442.qi` (qi) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.446.Qi` (Qi) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.446.jn` (jn) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.831.Re` (Re) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.901.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.901.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.905.Fo` (Fo) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.905.Ho` (Ho) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.905.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.905.o` ($o) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.95.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum
- `component.4790de3e.95.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: sincronia de luz entre dispositivos não existe em lugar nenhum

**chunk `57ab9305.js`** — 29 itens

- `component.57ab9305.1.De` (Mouse_改键设置 (De)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.Ee` (Mouse_改键设置 (Ee)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.Te` (Mouse_改键设置 (Te)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.anonymous` (Mouse_改键设置 ((anonymous))) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.anonymous.2` (Mouse_改键设置 ((anonymous))) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.anonymous.3` (Mouse_改键设置 ((anonymous))) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.1.ie` (Mouse_改键设置 (ie)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.112.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.112.tt` (tt) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.120.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.120.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.120.bt` (Mouse_改键设置 (bt)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.120.ot` (ot) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.120.st` (st) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.39.He` (He) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.39.Ne` (Ne) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.4.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.4.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.4.te` (te) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.Je` (Je) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.Ve` (Ve) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.Ze` (Ze) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous.2` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous.3` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous.4` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous.5` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.anonymous.6` ((anonymous)) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse
- `component.57ab9305.92.qe` (qe) — tela sem equivalente no nosso GUI: a aba Mouse só ajusta sensor e desempenho; não há remapeamento de botão do mouse

**chunk `5cf55ce0.js`** — 2 itens

- `component.5cf55ce0.1.anon` (Menu_左侧导航按钮 ($)) — seletor de idioma do app não existe (interface fixa em PT-BR)
- `component.5cf55ce0.1.anonymous` (Menu_左侧导航按钮 ((anonymous))) — seletor de idioma do app não existe (interface fixa em PT-BR)

**chunk `6bcfaff5.js`** — 3 itens

- `component.6bcfaff5.1.E` (L (E)) — seletor de idioma do app não existe: interface fixa em PT-BR (o combo de idioma da tela é do dispositivo)
- `component.6bcfaff5.1.anonymous` ((anonymous)) — seletor de idioma do app não existe: interface fixa em PT-BR (o combo de idioma da tela é do dispositivo)
- `component.6bcfaff5.1.anonymous.2` ((anonymous)) — seletor de idioma do app não existe: interface fixa em PT-BR (o combo de idioma da tela é do dispositivo)

**chunk `6c51ee67.js`** — 2 itens

- `component.6c51ee67.4.H` (H) — prévia/edição de iluminação não existe na nossa GUI
- `component.6c51ee67.4.anonymous` ((anonymous)) — prévia/edição de iluminação não existe na nossa GUI

**chunk `ae365a8f.js`** — 2 itens

- `component.ae365a8f.1.anonymous` (Menu_语言选择列表 ((anonymous))) — menu/seleção de idioma do app não existe: interface fixa em PT-BR
- `component.ae365a8f.1.anonymous.2` (Menu_语言选择列表 ((anonymous))) — menu/seleção de idioma do app não existe: interface fixa em PT-BR

**chunk `bf2a4d1f.js`** — 1 item

- `component.bf2a4d1f.2.xe` (d (xe)) — tipo de switch por tecla não existe na nossa GUI (grep switchType = 0)

**chunk `d6f04cb4.js`** — 9 itens

- `component.d6f04cb4.1.A` (Mouse_行程校准 (A)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.B` (Mouse_行程校准 (B)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.E` (Mouse_行程校准 (E)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.L` (Mouse_行程校准 (L)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.S` (Mouse_行程校准 (S)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.b` (Mouse_行程校准 (b)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.1.m` (Mouse_行程校准 (m)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.2.F` (Mouse_行程校准 (F)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI
- `component.d6f04cb4.3.anonymous` ((anonymous)) — tela sem equivalente no nosso GUI: calibração de curso (0x1C/0x1E) só existe como comando no CLI, sem tela no GUI

**chunk `df3ca5f3.js`** — 3 itens

- `component.df3ca5f3.4.Ct` (Ct) — tipo de switch por tecla não existe na nossa GUI (grep switchType = 0)
- `component.df3ca5f3.4.anonymous` ((anonymous)) — tipo de switch por tecla não existe na nossa GUI (grep switchType = 0)
- `component.df3ca5f3.4.vt` (vt) — tipo de switch por tecla não existe na nossa GUI (grep switchType = 0)

**chunk `e4b2da53.js`** — 2 itens

- `component.e4b2da53.1.B` (MouseLight (B)) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação
- `component.e4b2da53.1.anonymous` (MouseLight ((anonymous))) — tela sem equivalente no nosso GUI: nenhum código de RGB/efeito: o brilho existente é do painel, não da iluminação

**chunk `index.e985458e.js`** — 7 itens

- `component.index.e985458e.1922.lie` (lie) — prévia/edição de iluminação não existe na nossa GUI
- `component.index.e985458e.2081.Kie` (Kie) — prévia/edição de iluminação não existe na nossa GUI
- `component.index.e985458e.2081.anonymous` ((anonymous)) — prévia/edição de iluminação não existe na nossa GUI
- `component.index.e985458e.2454.Yae` (Yae) — seletor de idioma do app não existe (interface fixa em PT-BR)
- `component.index.e985458e.3370.Coe` (Coe) — seletor de idioma do app não existe (interface fixa em PT-BR)
- `component.index.e985458e.509.anonymous.3` ((anonymous)) — seletor de idioma do app não existe (interface fixa em PT-BR)
- `component.index.e985458e.509.anonymous.4` ((anonymous)) — seletor de idioma do app não existe (interface fixa em PT-BR)

### ui-string

**chunk `b277685f.js`** — 575 itens

- `string.1_select_the_key_you_want_to_clear_the_function_from_the_keyboard_above` (1. Select the key you want to clear the function from the keyboard above;) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.1_you_can_scroll_the_mouse_wheel_in_the_board_to_zoom_in_or_out_2_after_zooming_in_or_out_hold_the_space_key_to_drag_the_canvas_3_ctrl_z_undo_ctrl_y_redo_4_wireless_mode_upload_is_disabled_supports_writing_gif_animations_and_images_in_wired_mode` (1. You can scroll the mouse wheel in the board to zoom in or out. 2. After zooming in or out, hold the Space key to drag the canvas. 3. Ctrl+Z: Undo, Ctrl+Y: Redo. 4. Wireless mode upload is disabled, supports writing GIF animations and images in wired mode.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.1_you_can_scroll_the_mouse_wheel_in_the_board_to_zoom_in_or_out_2_after_zooming_in_or_out_hold_the_space_key_to_drag_the_canvas_3_ctrl_z_undo_ctrl_y_redo_4_wireless_mode_upload_is_disabled_supports_writing_gif_animations_and_images_in_wired_mode-893453` (1. You can scroll the mouse wheel in the board to zoom in or out. 2. After zooming in or out, hold the Space key to drag the canvas. 3. Ctrl+Z: Undo, Ctrl+Y: Redo. 4. Wireless mode upload is disabled, supports writing GIF animations and images in wired mode.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_4g` (2.4G) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.2_4g_deep_sleep_time` (2.4G Deep sleep time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_4g_device_is_not_connected` (2.4G device is not connected) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_4g_pairing` (2.4G pairing) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.2_4g_standby_time` (2.4G Standby Time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_4g_turn_off_backlight` (2.4G Turn off backlight) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_4g_turn_off_backlight_time` (2.4G Turn off backlight time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.2_after_selecting_the_key_click_the_clear_function_button_to_clear` (2. After selecting the key, click the "Clear Function" button to clear;) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.3_after_clearing_the_key_will_have_no_function_in_the_fn_layer` (3. After clearing, the key will have no function in the Fn layer.) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.50` (50) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.8_0_magnetic_crystal_switch` (8.0 Magnetic Crystal Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.actions` (Actions) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.advanced_key_settings` (Advanced Key Settings) — nossa aba 'Teclas Avançadas' é inventário de teclas fora do bloco, não DKS/MT/TGL
- `string.after_enabling_pressing_a_key_will_show_a_simulated_displacement_test_for_the_left_shaft_core_and_it_will_also_affect_key_response_speed` (After enabling, pressing a key will show a simulated displacement test for the left shaft core, and it will also affect key response speed.) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.all_pom_magnet_king_axis` (All POM Magnet King Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.always_on` (Always On) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.always_on-5ab35e` (Always On) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.ammunition_plan` (Ammunition plan) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.animation_name` (Animation Name) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.animation_saving_failed` (Animation saving failed) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.animation_saving_successful` (Animation saving successful) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.anti_accidental_trigger_mode` (Anti-Accidental Trigger Mode) — sem RT contínuo nem modo anti-toque nesta GUI
- `string.app_ctrl` (App Ctrl) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.aquarius` (Aquarius) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.at_least_one_key_with_fn_functionality_must_be_retained` (At least one key with Fn functionality must be retained) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.back` (Back) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.back-8534d1` (Back) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.barbie_axis` (Barbie Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.beginner_configuration` (Beginner Configuration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.black_magnetic_switch` (Black Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.blue_jade` (Blue Jade) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.blue_jade_magnetic_axis` (Blue Jade Magnetic Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.bluetooth_1` (Bluetooth 1) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_2` (Bluetooth 2) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_3` (Bluetooth 3) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_4` (Bluetooth 4) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_5` (Bluetooth 5) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_deep_sleep` (Bluetooth Deep sleep) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bluetooth_deep_sleep_time` (Bluetooth Deep sleep time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bluetooth_device_is_not_connected` (Bluetooth device is not connected) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bluetooth_pairing` (Bluetooth pairing) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.bluetooth_standby_time` (Bluetooth Standby Time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bluetooth_turn_off_backlight` (Bluetooth Turn off backlight) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bluetooth_turn_off_backlight_time` (Bluetooth Turn off backlight time) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.bmw_switch` (BMW Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.both_l_r` (Both (L+R)) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.bottom_out_magnetic` (Bottom-out magnetic) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.break_brand_barriers_and_synchronize_lighting_across_your_entire_desktop_enjoy_pixel_level_multi_device_coordination_dynamic_ambient_capture_across_multiple_screens_and_freeform_canvas_based_control` (Break brand barriers and synchronize lighting across your entire desktop. Enjoy pixel-level multi-device coordination, dynamic ambient capture across multiple screens, and freeform canvas-based control.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.breath` (Breath) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.breathing` (Breathing) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.brightness` (Brightness) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.brightness-baec87` (Brightness +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.brightness-c76cf4` (Brightness -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.brightness_down` (Brightness Down) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.brightness_down-5da234` (Brightness down) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.brightness_up` (Brightness Up) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.brightness_up-acd18b` (Brightness up) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.bullet` (Bullet) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.bullets` (Bullets:) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.button_calibration_count_indicators_are_not_supported_in_wireless_mode` (Button calibration count indicators are not supported in wireless mode.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.calculator` (Calculator) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.calculator-16b6e0` (Calculator) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.calibrating_keystroke_please_do_not_touch_the_device` (Calibrating keystroke, please do not touch the device) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.calibration_complete` (Calibration Complete) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.cancel_calibration` (Cancel Calibration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.caps_led` (Caps LED) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.caps_swap` (Caps swap) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.charge_led` (Charge LED) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.check_battery` (Check battery) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.check_window` (Check Window) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.circle_wave` (Circle Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.clear` (Clear) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.clear_function` (Clear Function) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.click_spring_switch` (Click Spring Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.clock` (Clock) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.clockwise` (Clockwise) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.close` (Close) — fechar a janela é do SO; sem diálogo de saída
- `string.cloud_cyan_switch` (Cloud Cyan Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.cloud_jade_magnetic_switch` (Cloud Jade Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.cloud_magnet_axis` (Cloud Magnet Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.color-c7bd0c` (Color) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.color_flow` (Color Flow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.color_picker` (Color Picker) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.color_spring` (Color Spring) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.colorful_cross` (Colorful Cross) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.comfort_mode` (Comfort Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.command_json_format_error` (Command JSON format error) — execução de comando JSON do fornecedor; nosso app não expõe essa API
- `string.compatible_with_2_4g_devices` (· Compatible with 2.4G devices) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.confirm_close` (Confirm close) — fechar a janela é do SO; sem diálogo de saída
- `string.continue` (Continue) — não há diálogo em etapas que precise de 'continuar'
- `string.counterclockwise` (Counterclockwise) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.cpu` (CPU) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.crystal_blue` (Crystal Blue) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.crystal_field_magnetic_switch` (Crystal Field Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.crystal_jade_mag` (Crystal Jade Mag) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.crystal_white` (Crystal White) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.cuiyu` (CuiYu) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.current_clear_item` (Current Clear Item) — não há 'limpar função' por tecla; o slot se sobrescreve com outro valor
- `string.current_size` (Current size) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.custom` (Custom) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom-70d085` (Custom) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom-c49333` (Custom) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom_1` (Custom 1) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom_2` (Custom 2) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom_3` (Custom 3) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom_color` (Custom Color) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.custom_mode` (Custom Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.cyberpunk_neon` (Cyberpunk neon) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.cycle_lighting_modes` (Cycle lighting modes) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.dark_blue_base_random_keys_pulse_cyan_blue_like_deep_sea_plankton` (Dark blue base; random keys pulse cyan-blue like deep-sea plankton.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.deep_sea_bioluminescence` (Deep-sea bioluminescence) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.designed_for_players_who_seek_the_ultimate_speed_wasd_keys_set_to_0_1mm_trigger_travel_and_rt_set_to_the_most_sensitive_0_04mm_providing_lightning_fast_response_speed` (Designed for players who seek the ultimate speed. WASD keys set to 0.1mm trigger travel, and RT set to the most sensitive 0.04mm, providing lightning-fast response speed.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.device_initialization_failed_please_check_if_the_usb_interface_is_stable_and_if_the_device_can_be_used_normally_then_unplug_and_reconnect_the_device_and_reselect_the_device_pairing` (Device initialization failed. Please check if the USB interface is stable and if the device can be used normally. Then unplug and reconnect the device, and reselect the device pairing.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.device_wired_bt_2_4g` (Device (wired / BT / 2.4G)) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.dks` (DKS) — DKS só é decodificado, nunca produzido pelo editor
- `string.double_jade` (Double Jade) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.double_star` (Double Star) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.dpi` (DPI+) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.dpi-9ea3be` (DPI-) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.dual_effect` (Dual Effect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.dynamic_breathing` (Dynamic Breathing) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.dynamic_key_stroke` (Dynamic Key Stroke) — DKS não é produzido pelo editor (o codec só decodifica)
- `string.dynamic_keytroke_dks` (Dynamic Keytroke (DKS)) — DKS só é decodificado, nunca produzido pelo editor
- `string.dynamic_keytroke_dks-f60c4f` (Dynamic Keytroke (DKS)) — DKS não é produzido pelo editor (o codec só decodifica)
- `string.dynamic_light_effect_saved_successfully` (Dynamic light effect saved successfully) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.effect_mode` (Effect mode) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.effect_name` (Effect name) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.eight_treasures_axis` (Eight Treasures Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.electromagnetic_switch` (Electromagnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.email` (Email) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.email-9ed627` (Email) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.endless` (Endless) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.epomaker_duskrise_magnetic` (Epomaker Duskrise Magnetic) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.epomaker_linear_magnetic_axis` (EPOMAKER Linear Magnetic Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.exit` (Exit) — fechar a janela é do SO; sem diálogo de saída
- `string.extreme_8k` (Extreme 8k) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.extreme_magnetic_pro` (Extreme magnetic pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.failed_to_generate_dynamic_light_effect` (Failed to generate dynamic light effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.failed_to_generate_static_light_effect` (Failed to generate static light effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.failed_to_save_dynamic_light_effect` (Failed to save dynamic light effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.failed_to_save_static_light_effect` (Failed to save static light effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.favorites` (Favorites) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.fireworks` (Fireworks) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.flower_wave` (Flower Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.fn` (Fn) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.fn-97f220` (Fn) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.fn_key_cannot_be_modified` (Fn key cannot be modified) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.fn_key_matrix` (Fn key matrix) — sem tecla Fn especial no editor; só HID/consumer
- `string.fn_key_swap` (Fn key swap) — sem tecla Fn especial no editor; só HID/consumer
- `string.fn_lock` (Fn Lock) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.fn_lock-dcde1b` (Fn lock) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.forward` (Forward) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.forward-6e2580` (Forward) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.freya` (Freya) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.frost_crystals` (Frost crystals) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.full_travel_continuous_rapid_trigger_rt` (Full Travel Continuous Rapid Trigger (RT)) — sem RT contínuo nem modo anti-toque nesta GUI
- `string.fully_press_each_left_and_right_button_to_the_bottom_in_turn_and_hold_until_the_dot_indicator_appears_then_release_indicating_successful_calibration_of_that_button_do_not_skip_any_button_you_may_press_buttons_repeatedly_do_not_unplug_the_data_cable_during_calibration` (Fully press each left and right button to the bottom in turn, and hold until the {dot} indicator appears, then release (indicating successful calibration of that button). Do not skip any button; you may press buttons repeatedly. Do not unplug the data cable during calibration.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.galaxy_swirl` (Galaxy swirl) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.game_configuration` (Game Configuration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.game_mode` (Game Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.gaming_mode` (Gaming Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.gaote_blue_ice_switch` (GaoTe Blue Ice Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.gaote_ice_jade` (GaoTe Ice Jade) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.god_s_eye_switch` (God's Eye Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.gun_switch_loop` (Gun Switch (Loop)) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.gun_switch_minus` (Gun Switch Minus) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.gun_switch_plus` (Gun Switch Plus) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.gute_silent` (Gute Silent) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.gute_touch_bottom_magnetic_switch` (Gute Touch Bottom Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.hailan` (Hailan) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.haimu` (Haimu) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.haimu_arctic_switch` (Haimu Arctic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.haimu_flounder_switch` (Haimu Flounder Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.haptic_feedback` (Haptic Feedback) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.heavenly_king` (Heavenly King) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.heavenly_king_gaming` (Heavenly King Gaming) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.heavenly_king_se` (Heavenly King SE) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.hejin` (Hejin) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.high_tech_red` (High-Tech Red) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.home` (Home) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.home-2616cc` (Home) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.hunting_shark_competitive_mode` (Hunting Shark Competitive Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.ice_cream_switch` (Ice Cream Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_isle_switch` (Ice Isle Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_jade` (Ice Jade) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_jade_pro` (Ice Jade Pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_mint` (Ice Mint) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_silent_v2_magnetic_switch` (Ice Silent V2 Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ice_ultra_r2` (Ice Ultra R2) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.image_name` (Image Name) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.image_saving_failed` (Image saving failed) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.image_saving_successful` (Image saving successful) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.input_language` (Input language) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.intersect` (Intersect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.interstellar_magnetic_switch_pro` (Interstellar Magnetic Switch PRO) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.inward` (Inward) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.jade_max` (Jade MAX) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.jellyfish_magnetic_switch` (Jellyfish Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.k35d40b6e` (带) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.kaihua_d30d32` (Kaihua D30D32) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.kaihua_switch` (Kaihua Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.kailh_pink` (Kailh Pink) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.kb009e_switch` (KB009E Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.keyboard_lock` (Keyboard lock) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.keystroke_calibration_operation_guide` (Keystroke Calibration Operation Guide) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.kill_two_birds` (Kill Two Birds) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.king_of_elves` (King of Elves) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.kingdom_axis_gaming` (Kingdom Axis Gaming) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.laser` (Laser) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.launchpad` (Launchpad) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.lava_cracks` (Lava cracks) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.led_on_off` (LED on/off) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.led_on_off-9080e8` (LED on/off) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.left_and_right_buttons_have_different_haptic_feedback_settings_drag_the_sliders_below_to_sync_both` (Left and right buttons have different haptic feedback settings. Drag the sliders below to sync both.) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.left_and_right_buttons_have_different_rapid_trigger_settings_drag_the_sliders_below_to_sync_both` (Left and right buttons have different rapid trigger settings. Drag the sliders below to sync both.) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.left_and_right_buttons_have_different_travel_settings_drag_the_sliders_below_to_sync_both` (Left and right buttons have different travel settings. Drag the sliders below to sync both.) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.left_click` (Left Click) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.left_tilt_scroll` (Left tilt scroll) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.light` (Light) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_brightness` (Light Brightness) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_description` (Light Description) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_edit` (Light Edit) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_effect` (Light Effect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_effect_already_exists` (Light Effect already exists) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.light_effect_edit` (Light Effect Edit) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.light_effect_settings` (Light Effect Settings) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.light_effect_share` (Light Effect Share) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.light_green` (Light Green) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_green-22ba69` (Light Green) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_name` (Light Name) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_play_mode` (Light Play Mode) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_settings` (Light Settings) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_shadow` (Light & Shadow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_speed` (Light Speed) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.light_switch` (Light Switch) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.lighting_effect` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-112851` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-116b30` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-31414b` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-99332a` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-ab1061` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lighting_effect-c2d565` (Lighting effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.lightning` (Lightning) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.lime_switch` (Lime Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.liyu_magnetism` (Liyu Magnetism) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.longhua_magnetism` (Longhua Magnetism) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.loop_class` (Loop class +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.loop_class-ca1d12` (Loop class -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.loop_class_loop` (Loop class loop +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.loop_class_loop-6c6a27` (Loop class loop -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.magnetic_crystal_switch` (Magnetic Crystal Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_jade` (Magnetic Jade) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_jade_customized` (Magnetic Jade Customized) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_jade_gaming` (Magnetic Jade Gaming) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_jade_max` (Magnetic Jade Max) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_jade_pro` (Magnetic Jade Pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_pole` (Magnetic Pole) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_powder` (Magnetic Powder) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_rice` (Magnetic Rice) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_switch_v2` (Magnetic Switch V2) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magnetic_white_switch` (Magnetic White Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto` (Magneto) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_gaming` (Magneto Gaming) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_god` (Magneto God) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_pom` (Magneto POM) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_pro` (Magneto PRO) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_pro-13df2e` (Magneto pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_pro-9f8cac` (Magneto PRO) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_pro-fed8fc` (Magneto PRO) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.magneto_rgb` (Magneto RGB) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.mail` (Mail) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.main_class` (Main class +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.main_class-bc90e6` (Main class -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.main_class_loop` (Main class loop +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.main_class_loop-c306f8` (Main class loop -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.mechanical_switch` (Mechanical Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.media_player` (Media Player) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.media_player-c89bec` (Media player) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.meow_meow_magnetic_switch` (Meow Meow Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.mercury` (Mercury) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.mi_switch` (Mi Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.mic_switch` (Mic Switch) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.microphone_operation_is_not_supported` (Microphone operation is not supported) — não há tecla de microfone no catálogo HID desta GUI
- `string.minimize_to_tray_when_closed_do_not_exit_the_program` (Minimize to tray when closed, do not exit the program) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.mission_control_mac` (Mission Control (Mac)) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.mochi_magnetic_switch` (Mochi Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.moonlight_magnetic_switch_gram_force` (Moonlight Magnetic Switch Gram-force) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.moonlight_magnetic_switch_v2` (Moonlight Magnetic Switch V2) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.more` (More) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.mountain_wave` (Mountain Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.mouse_dpi` (Mouse Dpi) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.mouse_functions` (Mouse Functions) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.multicolor` (Multicolor) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_beat` (Music beat) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_follow` (Music Follow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_follow-abb00d` (Music Follow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_follow_3` (Music Follow 3) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_mode_1` (Music Mode 1) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.music_mode_2` (Music Mode 2) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.my_computer` (My Computer) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.my_computer-095ba6` (My computer) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.neon` (Neon) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.neon-9fe128` (Neon) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.new_animation` (New Animation) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.new_image` (New Image) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.new_light_effect` (New Light Effect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.newcomer` (Newcomer) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.next_color` (Next color) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.next_effect` (Next effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.next_effect_mode` (Next effect mode) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.night_blue` (Night Blue) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.no_frame_data_to_save` (No frame data to save) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.no_gun_selected` (No gun selected) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.notification_settings` (Notification settings) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.nova_magnetic_switch` (Nova Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.oblique_wave` (Oblique Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.off` (Off) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.off-5df8e6` (Off) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.office_gaming` (Office / Gaming) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.office_mode` (Office Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.oled_switch` (OLED switch) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.oled_wheel` (OLED wheel) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.omega_magnetism` (Omega Magnetism) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.on_dark_red_bright_orange_cracks_spread_and_fade_randomly_like_cooling_lava` (On dark red, bright orange cracks spread and fade randomly like cooling lava.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.one_click_white_light` (One-click white light) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.one_key_implements_four_functions_which_can_bind_1_to_4_functions_according_to_different_pressing_and_releasing_levels_click_the_button_to_achieve_single_trigger_drag_across_multiple_buttons_to_achieve_continuous_trigger_customizable_start_point_and_fully_released_trigger_point` (One key implements four functions, which can bind 1 to 4 functions according to different pressing and releasing levels. * Click the button to achieve single trigger, drag across multiple buttons to achieve continuous trigger; customizable start point and fully released trigger point.) — DKS não é produzido pelo editor (o codec só decodifica)
- `string.optimized_for_gaming_wasd_keys_set_to_0_1mm_trigger_travel_and_rt_while_other_keys_maintain_1_5mm_travel_get_an_edge_in_games` (Optimized for gaming, WASD keys set to 0.1mm trigger travel and RT, while other keys maintain 1.5mm travel. Get an edge in games.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.orange_magnet` (Orange Magnet) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.other` (Other) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.outemu` (Outemu) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.outemu_silent_peach` (Outemu Silent Peach) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.outward` (Outward) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.owlab_ti` (OWlab Ti) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.paste_the_canvas_lighting_javascript_code_first` (Paste the Canvas lighting JavaScript code first.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.pattern_1` (Pattern 1) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.pattern_2` (Pattern 2) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.pattern_3` (Pattern 3) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.pattern_4` (Pattern 4) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.pattern_5` (Pattern 5) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.peach_axis` (Peach Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.pegasus_magnetic_axis` (Pegasus Magnetic Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.phoenix_silent_magnetic_axis` (Phoenix Silent Magnetic Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.please_keep_at_least_one_mouse_left_button_function_before_modifying` (Please keep at least one mouse left button function before modifying) — não há editor de botões de mouse (só campos de sensor)
- `string.please_press_each_key_lightly_do_not_miss_any_and_press_the_key_again_wireless_does_not_support_the_number_of_key_calibrations` (Please press each key lightly, do not miss any, and press the key again. Wireless does not support the number of key calibrations.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.please_press_each_key_lightly_do_not_miss_any_and_press_the_key_again_wireless_does_not_support_the_number_of_key_calibrations-815f78` (Please press each key lightly, do not miss any, and press the key again. Wireless does not support the number of key calibrations.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.please_press_each_key_to_the_bottom_lightly_and_stay_for_at_least_1_second_when_the_key_turns_green_the_calibration_for_that_key_is_complete_please_do_not_miss_the_key_you_may_press_a_key_multiple_times_the_number_of_keys_calibrated_will_not_be_displayed_in_wireless_mode_do_not_unplug_the_cable_during_calibration` (Please press each key to the bottom lightly and stay for at least 1 second. When the key turns green, the calibration for that key is complete. Please do not miss the key. You may press a key multiple times. The number of keys calibrated will not be displayed in wireless mode. Do not unplug the cable during calibration.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.please_return_to_the_light_editing_page_for_editing` (Please return to the light editing page for editing) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.please_save_after_editing_in_the_light_editor_page` (Please save after editing in the light editor page) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.please_switch_to_custom_mode_first` (Please switch to custom mode first) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.pom_magnet_king` (POM Magnet King) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.power_down` (Power down) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.power_saving` (Power saving) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.power_saving_mode` (Power Saving Mode) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.power_saving_mode_does_not_allow_setting_light_effects` (Power saving mode does not allow setting light effects) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.press_ctrl_to_reduce_the_page_zoom_ratio` (Press Ctrl + "-" to reduce the page zoom ratio) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.previous_color` (Previous color) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.previous_effect` (Previous effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.previous_effect_mode` (Previous effect mode) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile-079123` (Profile +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile-34263f` (Profile-) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile-966436` (Profile+) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile-ae8f22` (Profile -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile_cycle` (Profile + (cycle)) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile_loop` (Profile Loop) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.profile_loop-f9f44c` (Profile Loop) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.purple_blade_switch` (Purple Blade Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.purple_flame` (Purple Flame) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.purple_magnetic_switch` (Purple Magnetic Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.purple_nine_scepter` (Purple Nine Scepter) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.purple_pink_and_gold_particles_at_the_center_slowly_spin_out_and_back_like_a_mini_galaxy` (Purple, pink, and gold particles at the center slowly spin out and back, like a mini galaxy.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.purple_star` (Purple Star) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.qian_switch` (Qian Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.qinghua` (Qinghua) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.quantum_mechanical_kit` (Quantum Mechanical Kit) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.rainbow` (Rainbow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.rainbow_wave` (Rainbow wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.random_color` (Random Color) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.rapid_fire_key` (Rapid-fire key) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.rapid_trigger` (Rapid Trigger) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.read_current_config` (Read Current Config) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.reading_device_configuration_please_wait_wireless_mode_may_have_a_longer_read_time_please_be_patient` (Reading device configuration, please wait. Wireless mode may have a longer read time, please be patient.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.reading_device_configuration_will_synchronize_all_settings_of_the_current_device_to_the_driver_wireless_mode_may_read_slower_it_is_recommended_to_read_in_wired_mode` (Reading device configuration will synchronize all settings of the current device to the driver. * Wireless mode may read slower, it is recommended to read in wired mode.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.red_sky_axis` (Red Sky Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.refresh` (Refresh) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.refresh-9f998e` (Refresh) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.reload` (Reload) — não há recarga de página: o app é nativo, não web
- `string.report_rate-1c6712` (Report rate -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.report_rate-360682` (Report rate +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.report_rate_cycle` (Report rate + (cycle)) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.reset` (Reset) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.reset-44c57a` (Reset) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.reset_key` (Reset Key) — não há comando de reset de tecla nem de fábrica provado nesta GUI
- `string.reset_lighting` (Reset Lighting) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.restore_factory_settings` (Restore Factory Settings) — sem comando de reset de fábrica nesta GUI
- `string.restore_factory_settings-673c95` (Restore Factory Settings) — sem comando de reset de fábrica nesta GUI
- `string.restoring_factory_settings_please_do_not_touch_the_device` (Restoring factory settings, please do not touch the device) — sem comando de reset de fábrica nesta GUI
- `string.retry` (Retry) — não há recarga de página: o app é nativo, não web
- `string.rgb_magnetism` (RGB Magnetism) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.right_click` (Right Click) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.right_tilt_scroll` (Right tilt scroll) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.ring_waterfall` (Ring Waterfall) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.ripple` (Ripple) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.ripple-b9367d` (Ripple) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.ripple_wave` (Ripple Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.round` (Round) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.rt_stab` (RT Stab) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.rtstab_rt_stable_increase_algorithm` (RTStab (RT Stable Increase Algorithm)) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.ruixun_magnetic_amber_switch` (Ruixun Magnetic Amber Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ruyi_axis` (Ruyi Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.rx120_mx` (RX120-MX) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.save_animation` (Save Animation) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.save_dynamic_light_effect` (Save Dynamic Light Effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.save_image` (Save Image) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.save_static_light_effect` (Save Static Light Effect) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.scroll_down` (Scroll down) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.scroll_up` (Scroll up) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.search` (Search) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.search-2d5558` (Search) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.seawood_silent` (Seawood Silent) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.sensitive` (Sensitive) — não há presets de sensibilidade (só valores por campo)
- `string.sensitive_mode` (Sensitive Mode) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.sensitive_press_the_bound_key_to_trigger_the_ammo_scheme_switch_hold_hold_the_bound_key_left_click_triggers_the_scheme_release_to_restore_normal_left_click_switch_toggle_press_the_bound_key_once_left_click_triggers_the_scheme_press_again_to_restore_normal_left_click` (Sensitive: Press the bound key to trigger the ammo scheme; Switch (Hold): Hold the bound key; left click triggers the scheme; release to restore normal left click; Switch (Toggle): Press the bound key once; left click triggers the scheme; press again to restore normal left click.) — recurso de jogo (munição/recuo) do app oficial; não existe nesta GUI
- `string.separate` (Separate) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.set_light_brightness` (Set Light Brightness) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.set_light_color` (Set Light Color) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.set_light_option` (Set Light Option) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.set_light_speed` (Set Light Speed) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.set_light_type` (Set Light Type) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.set_to_0_to_not_enter_standby` (*Set to 0 to not enter standby) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.shadow` (Shadow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.shadow-da41ab` (Shadow) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.shine` (Shine) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.shining` (Shining) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.shooting_star` (Shooting Star) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.side_light` (Side light) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.silent_magnetic` (Silent magnetic) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.silent_switch` (Silent Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.similarly_press_each_key_lightly_to_the_bottom_and_hold_for_at_least_4_seconds_1_second_in_wired_mode_when_the_key_turns_green_its_calibration_is_complete_repeat_for_the_other_keys_the_number_of_keys_calibrated_will_not_be_displayed_in_wireless_mode_do_not_unplug_the_cable_during_calibration` (Similarly, press each key lightly to the bottom and hold for at least 4 seconds (1 second in wired mode). When the key turns green, its calibration is complete. Repeat for the other keys. The number of keys calibrated will not be displayed in wireless mode. Do not unplug the cable during calibration.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.simulates_the_trigger_sensitivity_of_a_mechanical_keyboard_for_office_work_and_various_types_of_games_the_default_trigger_travel_is_1_5mm_and_the_fast_trigger_rt_is_disabled` (Simulates the trigger sensitivity of a mechanical keyboard for office work and various types of games. The default trigger travel is 1.5mm, and the fast trigger (RT) is disabled.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.sine_wave` (Sine Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.sine_wave-f3ae8d` (Sine Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.single_key_implements_4_functions_you_can_bind_1_4_functions_according_to_4_different_pressing_degrees_click_the_key_to_bind_dynamic_key_travel_by_setting_the_desired_key_according_to_different_trigger_travels_1_click_pattern_to_achieve_single_trigger_2_drag_the_blue_dot_to_the_next_pattern_to_achieve_continuous_key_trigger_until_released_at_next_travel_3_drag_the_blue_dot_across_multiple_patterns_to_achieve_continuous_key_trigger_if_you_want_to_repeat_an_action_just_return_to_the_original_key_travel_position_to_continue_no_need_to_complete_the_entire_key_travel_setting` (Single key implements 4 functions: You can bind 1-4 functions according to 4 different pressing degrees. Click the key to bind dynamic key travel by setting the desired key according to different trigger travels. 1.Click pattern to achieve single trigger; 2.Drag the blue dot to the next pattern to achieve continuous key trigger until released at next travel; 3.Drag the blue dot across multiple patterns to achieve continuous key trigger. If you want to repeat an action, just return to the original key travel position to continue, no need to complete the entire key travel setting.) — DKS não é produzido pelo editor (o codec só decodifica)
- `string.siri_mac` (Siri (Mac)) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_brightness` (SLED brightness) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_color` (SLED color) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_color-0f5f88` (SLED color -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_color-929d61` (SLED color +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_effect` (SLED effect) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_option` (SLED option) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_option-36d85f` (SLED option +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_option-3d5ceb` (SLED option -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_speed` (SLED speed) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_speed-1600a7` (SLED speed -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sled_speed-94ed6a` (SLED speed +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sleep_timer` (Sleep timer) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.sleep_toggle` (Sleep toggle) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.snake` (Snake) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.snake-55955e` (Snake) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.snake_effect_red_elongated_snake_green_square_food_snake_moves_toward_food_on_eat_food_respawns_randomly_and_snake_grows_moderate_speed` (Snake effect: red elongated snake, green square food; snake moves toward food; on eat, food respawns randomly and snake grows; moderate speed.) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.snake_game` (Snake Game) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.snow_fall` (Snow Fall) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.snowfall` (Snowfall) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.soldier_king` (Soldier King) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.something_went_wrong_on_this_page` (Something went wrong on this page) — não há recarga de página: o app é nativo, não web
- `string.spectrum_cycle` (Spectrum Cycle) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.speed` (Speed) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.speed-34d368` (Speed +) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.speed-850844` (Speed -) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.spiral` (Spiral) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.spread` (Spread) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.spread-eea40b` (Spread) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.stable_8k` (Stable 8k) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.star_attraction` (Star Attraction) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.star_magnetic_shaft` (Star Magnetic Shaft) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.starlight` (Starlight) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.starlight-63e403` (Starlight) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.starlight-8c2190` (Starlight) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.starlight-a72527` (Starlight) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.start_calibration` (Start Calibration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.start_on_boot` (Start on boot) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.starting_calibration` (Starting calibration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.startup_options` (Startup Options) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.static_light_effect` (Static Light Effect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.static_light_effect_saved_successfully` (Static light effect saved successfully) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.steady` (Steady) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.still_continue` (Still continue) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.stop` (Stop) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.stop-22cccf` (Stop) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.stop-9e2534` (Stop) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.stream` (Stream) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.stream-74bd9e` (Stream) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.strong` (Strong) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.switch_settings` (Switch Settings) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.switch_to_a_larger_display_or_adjust_the_window_size` (Switch to a larger display or adjust the window size) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.switch_to_android` (Switch to Android) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.switch_to_macos` (Switch to macOS) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.switch_to_windows` (Switch to Windows) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.switch_type` (Switch Type) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.system_power` (System power) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.system_sleep` (System sleep) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.system_switch` (System switch) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.system_wake` (System wake) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.taishan_switch` (Taishan Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.tap_wave` (Tap Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.task_view` (Task View) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.temporarily_unavailable` (Temporarily unavailable) — fechar a janela é do SO; sem diálogo de saída
- `string.thanos` (Thanos) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.the_current_window_size_is_too_small_please_adjust_using_the_following_methods` (The current window size is too small Please adjust using the following methods:) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.the_device_initialization_failed_please_check_if_the_usb_interface_is_stable_and_the_device_can_be_used_normally_then_unplug_the_device_and_try_to_reconnect` (The device initialization failed. Please check if the USB interface is stable and the device can be used normally. Then, unplug the device and try to reconnect.) — não há recarga de página: o app é nativo, não web
- `string.the_extreme_8k_increases_the_wireless_transmission_data_which_increases_the_power_consumption_of_the_device_itself` (The extreme 8K increases the wireless transmission data, which increases the power consumption of the device itself.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.the_keyboard_only_supports_static_lighting_so_even_if_you_describe_dynamic_lighting_ai_will_generate_static_lighting` (The keyboard only supports static lighting, so even if you describe dynamic lighting, AI will generate static lighting.) — não há editor/gerador de imagem ou animação; só importamos PNG/JPEG
- `string.the_selected_bluetooth_device_has_not_detected_the_paired_device_please_check_if_the_device_is_offline_or_not_connected` (The selected Bluetooth device has not detected the paired device. Please check if the device is offline or not connected.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.the_selected_receiver_has_not_detected_the_paired_device_please_check_if_the_device_is_offline_or_not_connected` (The selected receiver has not detected the paired device. Please check if the device is offline or not connected.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.the_window_size_may_continue_to_shrink_which_may_affect_the_user_experience_please_adjust_the_window_size` (The window size may continue to shrink, which may affect the user experience. Please adjust the window size:) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.this_feature_prevents_accidental_triggering_due_to_desktop_shaking_or_switch_tolerances_which_may_cause_a_0_1mm_travel_discrepancy_when_enabled_the_algorithm_optimizes_the_bottom_key_trigger_to_compensate_for_the_travel_discrepancy_and_improve_keyboard_stability` (This feature prevents accidental triggering due to desktop shaking or switch tolerances, which may cause a 0.1mm travel discrepancy. When enabled, the algorithm optimizes the bottom key trigger to compensate for the travel discrepancy and improve keyboard stability.) — sem RT contínuo nem modo anti-toque nesta GUI
- `string.tian_qing_switch` (Tian Qing Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.tianba_air_axis` (Tianba AIR Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.tianba_axis` (Tianba Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.tianqing_pro` (Tianqing Pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.to_ensure_the_effective_use_of_the_keyboard_please_perform_a_travel_calibration_before_the_following_situations_occur_1_plug_replace_the_switch_2_upgrade_the_firmware_3_the_keyboard_does_not_work_it_is_recommended_to_perform_travel_calibration_in_wired_mode_wireless_mode_may_have_a_larger_delay_for_travel_calibration` (To ensure the effective use of the keyboard, please perform a travel calibration before the following situations occur: 1. Plug/replace the switch 2. Upgrade the firmware 3. The keyboard does not work * It is recommended to perform travel calibration in wired mode. Wireless mode may have a larger delay for travel calibration.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.toggle_light_color_type` (Toggle Light Color Type) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.traceless_snowstep` (Traceless Snowstep) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.train` (Train) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.travel_calibration` (Travel Calibration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.travel_setting_test` (Travel Setting & Test) — recurso de mouse com switch magnético; nosso catálogo de mouse é o CH585, sem esses campos
- `string.ttc_magnet_king` (TTC Magnet King) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ttc_magnet_king_pro` (TTC Magnet King Pro) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.turn_off_sound_effects` (Turn off sound effects) — não há som na GUI
- `string.turn_on_sound_effects` (Turn on sound effects) — não há som na GUI
- `string.ufo_purple` (UFO Purple) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ultimate_configuration` (Ultimate Configuration) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.ultimate_lighting_atmosphere` (Ultimate Lighting Atmosphere) — não há presets de sensibilidade (só valores por campo)
- `string.untitled_lighting_effect` (Untitled lighting effect) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.upright` (Upright) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.user` (User) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.user_image` (User image) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.void_switch` (Void Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.wall_orange_switch` (Wall Orange Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.wasd_swap` (WASD swap) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.water_king_magnetic_shaft` (Water King Magnetic Shaft) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.waterfall` (Waterfall) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.wave` (Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.wave-559297` (Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.wave-8c7929` (Wave) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.wheel_backward` (Wheel Backward) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_click` (Wheel Click) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_down` (Wheel Down) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_down-5cabb1` (Wheel Down) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_forward` (Wheel Forward) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_swap` (Wheel swap) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.wheel_up` (Wheel Up) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.wheel_up-097800` (Wheel Up) — sem equivalente no catálogo HID desta GUI (usage.rs)
- `string.when_enabled_rapid_trigger_will_only_reset_when_you_completely_release_the_key_when_disabled_it_will_reset_when_you_release_the_key_and_the_switch_passes_the_actuation_point` (When enabled, Rapid Trigger will only reset when you completely release the key. When disabled, it will reset when you release the key and the switch passes the actuation point.) — sem RT contínuo nem modo anti-toque nesta GUI
- `string.when_rt_stab_is_turned_on_the_algorithm_intervenes_to_enhance_the_stability_of_the_bottom_of_the_switch_the_higher_the_intervention_percentage_the_stronger_the_stability_and_the_delay_will_also_increase` (When RT Stab is turned on, the algorithm intervenes to enhance the stability of the bottom of the switch. The higher the intervention percentage, the stronger the stability, and the delay will also increase.) — só edição numérica de travel/RT/deadzone; sem calibração, RT Stab nem presets
- `string.when_turned_on_the_sensor_s_maximum_performance_will_be_brought_into_play_reducing_latency_and_making_the_mouse_track_more_precise_but_it_consumes_more_power` (When turned on, the sensor's maximum performance will be brought into play, reducing latency and making the mouse track more precise, but it consumes more power.) — não há presets de sensibilidade (só valores por campo)
- `string.white_jade_magnet` (White Jade Magnet) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.white_star` (White Star) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.win_lock` (Win lock) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.window_size_is_too_small` (Window size is too small) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.window_size_is_too_small_which_may_cause_some_features_to_not_work_properly_it_is_recommended_to_adjust_the_window_size_to_get_the_best_experience` (⚠️ Window size is too small, which may cause some features to not work properly. It is recommended to adjust the window size to get the best experience) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.wired` (Wired) — código de firmware do fornecedor; nosso editor escreve só HID/consumer (usage.rs) e não fabrica esse valor
- `string.wireless_8k_settings` (Wireless 8K Settings) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.womier_switch` (WOMIER Switch) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.ws_flux` (WS Flux) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.xuanwu_axis` (Xuanwu Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.xuhua` (Xuhua) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.xuhua_ice_shine` (Xuhua Ice Shine) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.you_are_currently_in_wireless_mode_reading_device_configuration_may_take_longer_it_is_recommended_to_switch_to_wired_mode_to_continue_this_operation_if_you_still_want_to_continue_please_click_ok` (You are currently in wireless mode. Reading device configuration may take longer. It is recommended to switch to wired mode to continue this operation. If you still want to continue, please click OK.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.z_shape` (Z-shape) — sem tela de iluminação nesta GUI (LEDPARAM declarado 'sem caminho verificado')
- `string.zaodi_axis` (ZaoDi Axis) — catálogo de switch do fornecedor; nossa GUI não tem seletor de switch
- `string.zoom_in` (Zoom In) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.zoom_out` (Zoom Out) — aviso de janela/zoom do app web; o egui redimensiona sem aviso

### validation

**validações de campo (`ui.json`)** — 4 itens

- `validation.fn_key_not_remappable` (tecla Fn não pode ser remapeada) — select_slot (keyboard.rs:1357) aceita o slot 71 como qualquer outro; não há recusa da tecla Fn
- `validation.gif_min_frames` (GIF exige ≥ 2 quadros) — animação é um diretório de PNG/JPEG e não exige 2 quadros; nenhuma recusa de GIF de 1 quadro
- `validation.scheme_name_length` (nome de esquema/macro ≤ 20 caracteres) — o nome do macro não tem limite de caracteres; o fornecedor corta em 20
- `validation.text_macro_char_limit` (macro de texto: máx. 3 caracteres (1 na variante 组合键)) — não há macro de texto (1 ou 3 caracteres); o editor só grava teclas, modificadores e delays

### wire

**família `ch585-mouse`** — 2 itens

- `wire.ch585-mouse.46.82819faf.1.4025` (SET_KEY_TRAVEL) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (frame de 64 B só com o opcode e corpo zerado, à espera de ACK; o nome diz "obter curso" mas o método é de escrita)
- `wire.ch585-mouse.99.45d53ea9.1.171` (GET_KEY_MODULE) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (nenhum: o campo é declarado e nunca usado na classe do mouse)

**família `ch585-receptor`** — 1 item

- `wire.ch585-receptor.af.fb90a2fd.1.3747` (GET_MENU) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (intenção obscura; o leitor do vendor parece copiado de `getOledVersion`)

**família `pan1080-mouse`** — 2 itens

- `wire.pan1080-mouse.55.fde61d29.1.12097` (FEA_CMD_SET_DOWNCOUNT) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (frame de 24 B com o valor no byte 8; o que conta (sleep, desligamento, timer) não está estabelecido)
- `wire.pan1080-mouse.ad.700c063d.1.175` (FEA_CMD_GETOLED_VERSION) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (pede versão; o 8K usa o mesmo 173 como `getUSBVersion`, então quem responde (painel ou USB) não está separado)

**família `royuan-gen2`** — 4 itens

- `wire.royuan-gen2.05.9fc7ce46.1.233` (FEA_CMD_SET_LEDONOFF) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (byte 3 igual a 1 ou 0; o vendor chama o método de `setKbPowerSaveMode`)
- `wire.royuan-gen2.85.1ce4de03.1.31413` (FEA_CMD_GET_LEDONOFF) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (semântica não determinada)
- `wire.royuan-gen2.85.9fc7ce46.1.359` (FEA_CMD_GET_LEDONOFF) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (semântica não determinada)
- `wire.royuan-gen2.85.fa4a56e0.1.201` (FEA_CMD_GET_LEDONOFF) — opcode existe no fornecedor, efeito não estabelecido o bastante para implementar sem adivinhar (semântica não determinada)

## Veredito

**Nenhum item sem linha.** Os oito extratores regeneram o consolidado item a item (4000 itens), todo `ours` de COVERED/PARTIAL aponta para caminho ou símbolo existente no repositório, todo OUT_OF_SCOPE tem motivo e nenhum `id` se repete.
