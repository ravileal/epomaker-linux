# EPOMAKER Driver v4 — design system (extraído do app oficial)

App oficial: **EPOMAKER Driver v4, versão 3.2.31** (`APPVersion.json`), Electron 22.3.15 / Chromium 108,
janela sem moldura de 1441×750 px físicos (1698×884 CSS px, `devicePixelRatio` 0.848).
Fonte dos dados: bundle em `re/vendor/app_v4/resources/app/dist/` — CSS global, CSS-in-JS
(styled-components) dentro dos chunks e valores medidos no DOM vivo via CDP.

Este documento é a referência que faltava para `crates/epomaker-gui/src/theme.rs` (§8.6 mostra o
mapeamento campo por campo).

---

## 0. Como a evidência foi obtida

| etapa | comando / arquivo |
|---|---|
| app extraído | `re/vendor/app_v4/resources/app/dist/index.electron.html` |
| CSS global (tokens) | `dist/assets/css/index.55e17ae4.css` |
| fontes | `dist/assets/css/fonts.8abe1804.css`, `dist/assets/fonts/` |
| CSS-in-JS (componentes) | `dist/js/index.e985458e.js` e chunks por dispositivo |
| medição no DOM | CDP `Runtime.evaluate` + `getComputedStyle`, ver `re/analysis/ui/cdp.py` e `sample.js` |
| captura de tela | `import -display :73 -window root` + `magick -crop 1441x750+79+125` |

Os CSS e a maioria dos bundles JS são minificados em **uma única linha**: por isso as citações
usam `arquivo:1` mais o nome do token (CSS) ou o byte offset (JS), que é estável e verificável
com `grep -b`.

O daemon HID do vendor (`common_hid_rs.exe`) não consegue emitir `HIDIOCSFEATURE` sob Wine
(`re/analysis/capture/RUN.md` §3), então a UI nunca passa de *Searching for Devices...*.
Para capturar as telas reais foi usado `re/analysis/ui/hid_proxy.py`: um servidor gRPC-Web-text
na porta 3838 que responde `hid.HidService` e encaminha os feature reports para o teclado
físico em `/dev/hidraw7` (HE65 V2, 3151:5030) via ioctl. **Nada do app foi alterado** — o
Electron renderizou as telas abaixo com o próprio código; só o backend HID foi substituído.
Limitação registrada em §10.

---

## 1. Paleta

### 1.1 Tokens globais (`index.55e17ae4.css:1`)

O bloco `:root` inteiro está na linha 1 (arquivo minificado de 1 linha, 3 400 bytes), na ordem
abaixo. Reproduzido fielmente, inclusive as duplicatas.

| token | valor | onde é usado |
|---|---|---|
| `--color-background-white` | `#F9F9F9` | fundo da área de conteúdo e da janela |
| `--color-background-default` | `#D8D8D8` | fundo neutro (não usado nas telas capturadas) |
| `--color-background-not-selected` | `#D5D5D5` → **`#989898`** | declarado 2×; o último vence |
| `--color-background-selected` | `#74EBD5` | item selecionado |
| `--color-background-hover` | `#71A4F1` | hover de item |
| `--color-background-current` | `#74EBD5` | item atual |
| `--color-background-current-hover` | `#71A4F1` | hover do item atual |
| `--color-background-disabled` | `#D5D5D5` | botão/tecla desabilitada |
| `--border-color` | `#E5E5E5` | borda padrão de card/input |
| `--border-radius` | `12px` | raio padrão (card, painel, tab) |
| `--color-text-default` | `#FFFFFF` | texto sobre fundo escuro |
| `--color-text-dark` | `#3E3E3E` | texto principal sobre claro |
| `--color-text-not-selected` | `#FFFFFF` | item de menu inativo |
| `--color-text-selected` | `#3E3E3E` | item de menu ativo |
| `--color-text-hover` | `#FFFFFF` | hover de menu |
| `--color-text-current` | `#3E3E3E` | item atual |
| `--color-text-current-hover` | `#FFFFFF` | hover do item atual |
| `--color-text-disabled` | `#FFFFFF` | texto desabilitado |
| `--color-highlight-2` | `#74EBD5` | **accent primário** (mint) |
| `--color-highlight-2-hover` | `#58BAA8` | accent pressionado/hover escuro |
| `--color-highlight-3` | `#71A4F1` | accent secundário (azul) |
| `--color-highlight-3-hover` | `#5582C7` | azul pressionado |
| `--color-key-forbidden` | `#FAFF00` → **`#B9BC25`** | declarado 2×; o último vence |
| `--color-key-changed` | `#58BAA8` | tecla modificada |
| `--color-key-system` | `#FE4545` | tecla de sistema (vermelho) |
| `--color-key-text` | `#FFFFFF` | legenda da tecla |
| `--color-key-background-default` | `#3E3E3E` | face da tecla |
| `--color-key-background-changed` | `#58BAA8` | tecla alterada |
| `--color-key-background-forbidden` | `#FAFF00` | tecla desabilitada |
| `--color-key-background-system` | `#FE4545` | tecla de sistema |
| `--color-button-confirm-background` | `#3E3E3E` | botão Confirmar |
| `--color-button-confirm-background-hover` | `#5E5E5E` | hover do Confirmar |
| `--color-button-confirm-text` | `#FFFFFF` | texto do Confirmar |
| `--color-scrollbar-thumb` | `#3E3E3E` | polegar da scrollbar |
| `--color-scrollbar-thumb-hover` | `#74EDB5` | hover do polegar (typo no original: `EDB5`) |
| `--color-cell-border-default` | `#989898` | borda de célula |
| `--color-cell-border-hover` | `#58BAA8` | hover de célula |
| `--color-cell-border-press` | `#989898` | press de célula |
| `--color-cell-border-disable` | `#989898` | célula desabilitada |
| `--按下` (pressed) | `#58BAA8` | alias chinês de "pressionado" |
| `--不重要字` (unimportant text) | `#D5D5D5` | alias chinês de texto secundário |

### 1.2 Cores estruturais (CSS-in-JS, medidas no DOM)

Estas não estão no `:root`; vêm de estilos inline/styled-components e foram confirmadas por
`getComputedStyle` na tela aberta.

| papel | hex | evidência |
|---|---|---|
| sidebar | `#3E3E34` | `mae="#3E3E34"` em `js/index.e985458e.js:1` byte 2 414 018 (`navigationBar1Color`) |
| sidebar variante 2 | `#3E3E3E` | `pae="#3E3E3E"` no mesmo ponto (`navigationBar2Color`) |
| card de dispositivo | `#464646` | `style:{backgroundColor:"#464646",padding:"15px",borderRadius:"12px",margin:"0 17px 25px 23px",minHeight:"206px"}` — `js/index.e985458e.js:1` byte 2 432 907 |
| botão-ícone do topo | `#1F1F1F` | medido: `button` 38×38, `border-radius: 8px` |
| pill Login | `#3E3E3E` | medido: 88×43, `border-radius: 16px` |
| botão primário | `#74EBD5` | medido: 130×35, `border-radius: 6px`, `padding: 6px 24px` |
| campo/select | `#F5F5F5` | medido: "Profile 1", 130×35, `border-radius: 12px` |
| painel branco | `#FFFFFF` | tabs/painéis |
| texto principal | `#000000` | maioria dos textos sobre claro (411 nós) |
| texto secundário | `#3E3E3E` | 112 nós |
| texto mudo | `#989898` | `q.li` 12px/18px `#989898` — `js/index.e985458e.js:1` byte 2 151 350 |
| aviso/erro inline | `#FF5555` | 2 nós na tela de remap ("*Please select the key…") |
| sistema/perigo | `#FE4545` | `--color-key-system` |
| slider/preenchido | `#74EBD5` com trilho `#D5D5D5` | medido |

### 1.3 Estados

| estado | fundo | texto | borda |
|---|---|---|---|
| default (botão primário) | `#74EBD5` | `#000000` | nenhuma |
| hover (checkbox/célula) | transparente | `#3E3E3E` | `#58BAA8` (`js/index.e985458e.js:1` byte 2 036 660) |
| checked/ativo | `#74EBD5` | `#3E3E3E` | `#74EBD5` (mesmo bloco) |
| pressionado | `#58BAA8` | `#FFFFFF` | — |
| desabilitado | `#D5D5D5` | `#989898`/`#FFFFFF` | `#E5E5E5` |

Não existe token de "hover de card" nem de "focus ring" — o app usa só troca de fundo/borda
(ver §10).

---

## 2. Tipografia

### 2.1 Famílias

| família | arquivo | uso |
|---|---|---|
| `Source Han Sans SC` Regular (400) | `dist/assets/fonts/SourceHanSansSC-Regular-2.84bbd4ac.otf` (`fonts.8abe1804.css:1`) | corpo, legendas, tabelas |
| `Source Han Sans SC` Medium (500) | `dist/assets/fonts/SourceHanSansSC-Medium-2.c43383a8.otf` (`fonts.8abe1804.css:1`) | títulos, labels de menu, botões |
| `FRIZON` | `dist/assets/fonts/Frizon-2.c55c2d18.ttf` (`AiFloat.db6806a6.css:1`) | números grandes das teclas (40 px) |
| `MiSans-Medium` | não vem no pacote (fonte do sistema Windows) | 66 nós de 12 px — fallback; **não copiar** |
| `Comic Sans MS` | sistema | somente no painel de IA (`AiFloat.db6806a6.css:1`) |

O CSS global força `span { font-family: var(--font-family-sc) !important }`
(`index.55e17ae4.css:1`), então tudo que é `<span>` herda "Source Han Sans SC-Regular".

### 2.2 Escala (`--font-size-*`, `index.55e17ae4.css:1`)

| token | px | uso observado |
|---|---|---|
| `--font-size-small` | 12 | corpo padrão, labels, tabelas, tabs inativas |
| `--font-size-medium` | 14 | labels de menu (SVG, `font-size="14"`), botões |
| `--font-size-large` | 16 | títulos de seção ("Basic Characters") |
| `--font-size-xlarge` | 18 | títulos de painel |
| `--font-size-xxlarge` | 20 | título da página / cabeçalho do card |

Fora da escala (hardcoded):

| px | uso | evidência |
|---|---|---|
| 8 | sub-legenda da tecla (valor de travel/segundo rótulo) | histograma do DOM: 264 nós |
| 24 | nome do dispositivo no card ("HE65 V2") | medido no card |
| 40 | número FRIZON no keycap (line-height 116 px) | histograma: `FRIZON | 40px` |

### 2.3 Pesos e alturas de linha

- 400 Regular: corpo, textos longos, tabs.
- 500 Medium: títulos, menu, botões, valores.
- 600: aparece só em botões de reload/erro (`fontWeight:600`, `js/index.e985458e.js:1` byte 2 414 018).
- `12px` → `line-height: 18px` (1.5) nos textos de ajuda/li; `14.4px` (1.2) em labels;
  `15px` em alguns blocos; `normal` no resto.

---

## 3. Espaçamento e grid

Base **4 px**. Escala observada: 2, 4, 5, 6, 8, 10, 12, 14, 15, 16, 17, 20, 22, 23, 24, 25, 32.

| medida | valor | evidência |
|---|---|---|
| largura da sidebar | **265 px** | `min-width:265px`, SVG `width="265"` do item de menu |
| altura do item de menu | **50 px** | `<svg width="265" height="50">` |
| ícone do menu | 24×24 em x=19, y=13 | `<g transform="translate(19,13)">` |
| texto do menu | x=55, baseline y=30.1 | `<tspan x="55" y="30.104">` |
| logo do topo | 102×87 | `<img>` medido |
| barra superior | ~70 px | botões em y=13..56 |
| card de dispositivo | 225×206, margem `0 17px 25px 23px`, padding 15 | `js/index.e985458e.js:1` byte 2 432 907 |
| coluna de ações à direita | 130 px | botões "Read Device Configuration"/"Travel Calibration" |
| altura de botão | 35 px (padrão), 43 px (Login) | medido |
| padding de botão | `6px 24px` (`6.5px 24px` em um bloco) | medido + `js/index.e985458e.js:1` byte 2 041 725 |
| tab ativa | 130×54, padding 14 | medido |
| gap entre ícone e label | 55 − (19+24) = 12 px | SVG |
| padding do conteúdo | 24 px (topo/esquerda), 12–14 px em cards | medido |
| scrollbar | 8 px de largura, trilho `#F1F1F1`, polegar `#C1C1C1`, raio 4 | `index.55e17ae4.css:1` |

Estrutura:

```
┌─────────────── 1698 CSS px ───────────────────────────────┐
│ sidebar 265 │ top bar 70                                   │
│  logo       ├──────────────────────────────────────────────┤
│  nav 50/item│ content #F9F9F9                              │
│             │  ┌ keyboard card (branco, r12) ────────────┐ │
│             │  └──────────────────────────────────────────┘ │
│             │  tabs 54px (ativa branca, r12 12 0 0)        │
│  card 225×206│  painel branco (r0 12 12)                   │
└───────────────┴──────────────────────────────────────────────┘
```

A janela é frameless: os controles minimizar/maximizar/fechar são desenhados no canto
superior direito (38×38, `#1F1F1F`, raio 8) e a faixa superior é `-webkit-app-region: drag`
(`.electron__drag`, `index.55e17ae4.css:1`).

---

## 4. Raios, bordas e sombras

| token | valor | uso |
|---|---|---|
| `--border-radius` | **12 px** | cards, painéis, tabs, card de dispositivo, submenu |
| botão | **6 px** | primário, secundário, Confirmar |
| tab ativa | **12 px 12 px 0 0** | topo arredondado, base reta |
| painel sob as tabs | **0 12 px 12 px** | canto inferior |
| pill Login | **16 px** | — |
| pill "Need help?" | **24 px** | — |
| swatch de legenda | 4 px (externo) / 2 px (interno) | 16×16 e 8×8 |
| barra de seleção do submenu | 4 px | — |
| scrollbar | 4 px | — |
| micro (badge/checkbox) | 2–5 px | — |

Bordas: **1 px** `#E5E5E5` em cards/inputs; `1 px rgba(255,255,255,.5)` como divisor dentro do
card de dispositivo; nenhuma borda nos botões primários.

Sombras (só existem duas na UI principal, ambas medidas):

| valor | uso |
|---|---|
| `0 3px 4px rgba(0,0,0,.10)` | elevação de card/painel flutuante |
| `0 -2px 4px rgba(0,0,0,.10)` | barra inferior / rodapé |
| `0 0 6px #E9E6F6` | só no painel de IA (`AiFloat.db6806a6.css:1`) |

Não há escala de elevação (elevation 1–5); são sombras pontuais.

---

## 5. Ícones

A navegação **não usa sprite nem icon font**: cada ícone é um **SVG inline exportado do Figma**,
embutido no bundle como JSX (`<svg width="24" height="24" fill="none">` com `path`/`g` e
`id` em chinês, ex. `id="键盘设置"`). O rótulo do menu é desenhado como `<text>` dentro do mesmo
SVG (`font-size="14"`, `Source Han Sans SC-Medium`, `fill="#F9F9F9"`).

| ícone | tamanho | formato | origem / arquivo |
|---|---|---|---|
| logo do topo | 102×87 | PNG | `re/vendor/app_v4/resources/app/company/company_EPOMAKER/topnav_logo.png` |
| logo da marca (splash) | — | PNG | `dist/assets/images/logo.e3fecafb.png` |
| teclado (card do dispositivo) | 48×48 | SVG inline, mint `#74EBD5` | bundle (`LF` component) |
| Keyboard Settings | 24×24 | SVG inline | bundle, `id="键盘设置"` |
| Fn Layer Settings | 24×24 | SVG inline | bundle |
| Key Scheme Library | 24×24 | SVG inline | bundle |
| Light Settings | 24×24 | SVG inline | bundle (lâmpada) |
| Local Configuration | 24×24 | SVG inline | bundle |
| Community Share | 24×24 | SVG inline | bundle |
| Profile | 24×24 | SVG inline | bundle |
| More | 24×24 | SVG inline | bundle |
| globo (idioma) | 16×16 | SVG inline | bundle |
| headset (suporte) | 20×20 | SVG inline | bundle |
| setas de carrossel | 24×24 | SVG | `center.svg`, `left.svg`, `right.svg` + `_hover` |
| `mingcute_*` (AI/float) | 16–24 | SVG | `mingcute_add-fill.svg`, `mingcute_left-line.svg`, `mingcute_minimize-fill.svg`, `mingcute_stop-circle-fill.svg`, `mingcute_arrow-up-circle-fill.svg` |
| fundo do botão de IA | — | PNG | `ai_btn_bg.2266e8ed.png` |
| fundo do painel de IA | — | PNG | `BG.1af845bd.png` |
| tesoura/limpar | 16 | SVG | `清空.5a978c9c.svg` |
| salvar | 16 | SVG | `Save_White.fb061d1a.svg` |
| reset | 16 | SVG | `reset_hover.e9b5dcfb.svg` |
| ferramenta de teste | 24 | SVG | `test-tool.85e1e932.svg`, `test-tool-dark.66d2b87c.svg`, `test-tool-hover.4ea87184.svg` |

Os ícones de status (tecla alterada / desabilitada / tipo de switch) não são arquivos: são
**swatches** `div` 16×16 com raio 4 (`#58BAA8`, `#FAFF00`, `#000000`, e um miolo 8×8 `#74EBD5`).

---

## 6. Mapa de telas

| # | tela | screenshot | o que aparece |
|---|---|---|---|
| 00 | splash / busca de dispositivo | `shots/00-welcome-searching.png` | fundo preto, logo EPOMAKER em contorno, "Welcome To / EPOMAKER Driver", spinner mint, "Searching for Devices...", "V: 3.2.31", controles de janela brancos |
| 01 | Keyboard Settings (remap) | `shots/01-keyboard-remap.png` | teclado 65% desenhado, legenda de cores, botões de leitura/calibração, tabs Custom Keys / Magnetic Switch / Advanced / Other, submenu escuro (Combo Keys, Key Scheme, Functions…), grade de caracteres, Confirm |
| 02 | Light Settings | `shots/02-lighting.png` | tabs Light / Light Edit / My Works, preview do teclado com brilho, grade de 20 efeitos, Shining/Custom Color, sliders Brightness/Speed, Play Mode |
| 03 | Key Scheme Library (macros) | `shots/03-macros.png` | coluna Popular/New Scheme vazia, painel de gravação (Loop Count, Press to Play, Start Recording, Add, Clear, Fixed Interval, Save) |
| 04 | More (configurações) | `shots/04-settings.png` | Upgrade (Driver Version, Firmware Version, Check for Updates, Firmware Upgrade) e Startup Options (Start on boot, Minimize to tray), toggles |
| 05 | Fn Layer Settings | `shots/05-fn-layer.png` | mesma estrutura do remap, porém edita a camada Fn; Fn aparece em vermelho como tecla de sistema; dropdown "Fn Profile 1" |
| 06 | Magnetic Switch Settings | `shots/06-magnetic-switch.png` | teclado com valores de travel por tecla, submenu Travel Settings / Switch Settings / Simulation Test, sliders de 2.000 mm, RT, dead zone |
| 07 | card do dispositivo (recorte da sidebar) | `shots/07-device-card.png` | logo, 8 itens de menu, card `#464646` 225×206 com nome e ícone de teclado mint |

Não existe uma tela separada de "device manager": o gerenciamento de dispositivos é o **card da
sidebar** (item 07) mais o estado vazio de busca (item 00). Quando só há um teclado, o app pula
a seleção e abre direto em Keyboard Settings.

---

## 7. Anatomia dos componentes

- **Sidebar** — 265 px, `#3E3E34`, texto branco 14 px Medium; item 50 px; ativo com pill mint
  `#74EBD5` e texto `#3E3E3E`. O token de hover `#71A4F1` existe no `:root`, mas não foi
  possível observar o hover real (o CDP não sintetiza o estado `:hover` do styled-components).
- **Top bar** — 70 px, fundo `#F9F9F9`; globo + "Auto Detect" truncado a ~130 px; botão-ícone
  38×38 `#1F1F1F` r8; Login pill 88×43 `#3E3E3E` r16 branco 14 px; "Register" texto puro;
  três controles de janela brancos.
- **Card de dispositivo** — `#464646`, r12, 225×206, padding 15; título branco 24 px; divisor
  `rgba(255,255,255,.5)` 1 px; ícone de teclado 48×48 mint; margem `0 17px 25px 23px`.
- **Tabs** — 54 px de altura, ativa branca r12 12 0 0 com texto preto 14 px; inativas
  transparentes com texto `#3E3E3E`.
- **Painel** — branco, r0 12 12, borda 1 px `#E5E5E5`, sombra `0 3px 4px rgba(0,0,0,.1)`.
- **Submenu vertical** — `#3E3E3E`, r12, 150×447, item ativo com barra mint 4 px à esquerda.
- **Botão primário** — `#74EBD5`, r6, 35 px de altura, padding 6×24, texto 14 px Medium preto.
- **Botão secundário/desabilitado** — `#D5D5D5`, r6/12, texto `#989898`.
- **Campo/select** — `#F5F5F5`, r12, 35 px, sem borda.
- **Tecla virtual** — face `#3E3E3E` (default), `#58BAA8` (alterada), `#FAFF00` (desabilitada),
  `#FE4545` (sistema); legenda branca 12 px, sub-legenda 8 px, raio 6 px, número FRIZON 40 px.
- **Toast** — 400 px de largura, 14 px, `line-height: 1.5`, padding direito 20
  (`index.55e17ae4.css:1`).

---

## 8. Como reproduzir em egui

Alvo: `egui 0.31` (o crate usa `CornerRadius`, antigo `Rounding`; `Margin` é `i8`).
Todos os valores abaixo são os medidos acima — nenhum é inventado; quando não há token no app,
está marcado.

### 8.1 `egui::Visuals` (tema claro oficial)

```rust
use egui::{Color32, CornerRadius, Stroke, Visuals, WidgetVisuals, Widgets, Selection};

const BG:        Color32 = Color32::from_rgb(0xF9, 0xF9, 0xF9); // --color-background-white
const SURFACE:   Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF); // painéis/tabs
const FIELD:     Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF5); // select/input
const SIDEBAR:   Color32 = Color32::from_rgb(0x3E, 0x3E, 0x34); // navigationBar1Color
const CARD:      Color32 = Color32::from_rgb(0x46, 0x46, 0x46); // card de dispositivo
const BORDER:    Color32 = Color32::from_rgb(0xE5, 0xE5, 0xE5); // --border-color
const TEXT:      Color32 = Color32::from_rgb(0x3E, 0x3E, 0x3E); // --color-text-dark
const TEXT_MUTED:Color32 = Color32::from_rgb(0x98, 0x98, 0x98);
const ACCENT:    Color32 = Color32::from_rgb(0x74, 0xEB, 0xD5); // --color-highlight-2
const ACCENT_DN: Color32 = Color32::from_rgb(0x58, 0xBA, 0xA8); // --color-highlight-2-hover
const BLUE:      Color32 = Color32::from_rgb(0x71, 0xA4, 0xF1); // --color-highlight-3
const DANGER:    Color32 = Color32::from_rgb(0xFE, 0x45, 0x45); // --color-key-system
const WARN:      Color32 = Color32::from_rgb(0xFF, 0x55, 0x55); // aviso inline

let mut v = Visuals::light();
v.dark_mode              = false;
v.override_text_color    = Some(TEXT);
v.panel_fill             = BG;
v.window_fill            = SURFACE;
v.extreme_bg_color       = FIELD;
v.faint_bg_color         = FIELD;
v.window_stroke          = Stroke::new(1.0, BORDER);
v.window_corner_radius   = CornerRadius::same(12);
v.menu_corner_radius     = CornerRadius::same(12);
v.selection              = Selection { bg_fill: ACCENT, stroke: Stroke::new(1.0, ACCENT_DN) };
v.hyperlink_color        = BLUE;
v.warn_fg_color          = WARN;
v.error_fg_color         = DANGER;
v.widgets = Widgets {
    noninteractive: WidgetVisuals {
        bg_fill: BG, weak_bg_fill: BG,
        bg_stroke: Stroke::new(1.0, BORDER),
        corner_radius: CornerRadius::same(12),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    },
    inactive: WidgetVisuals {
        bg_fill: FIELD, weak_bg_fill: FIELD,
        bg_stroke: Stroke::new(1.0, BORDER),
        corner_radius: CornerRadius::same(6),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    },
    hovered: WidgetVisuals {
        bg_fill: Color32::from_rgb(0xEA, 0xFB, 0xF7), // derivado de #74EBD5 a ~20% — o app
                                                       // não tem token de hover de botão
        weak_bg_fill: Color32::from_rgb(0xEA, 0xFB, 0xF7),
        bg_stroke: Stroke::new(1.0, ACCENT_DN),
        corner_radius: CornerRadius::same(6),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    },
    active: WidgetVisuals {
        bg_fill: ACCENT_DN, weak_bg_fill: ACCENT_DN,
        bg_stroke: Stroke::new(0.0, ACCENT_DN),
        corner_radius: CornerRadius::same(6),
        fg_stroke: Stroke::new(1.0, Color32::WHITE),
        expansion: 0.0,
    },
    open: WidgetVisuals {
        bg_fill: SURFACE, weak_bg_fill: SURFACE,
        bg_stroke: Stroke::new(1.0, BORDER),
        corner_radius: CornerRadius::same(12),
        fg_stroke: Stroke::new(1.0, TEXT),
        expansion: 0.0,
    },
};
```

### 8.2 `Style` / `Spacing`

```rust
use egui::{FontId, TextStyle, Vec2, Margin};

let mut style = egui::Style::default();
style.visuals = v;

style.spacing.item_spacing      = Vec2::new(8.0, 8.0);   // base 4, passos de 8
style.spacing.button_padding    = Vec2::new(24.0, 6.0);  // medido: 6px 24px
style.spacing.menu_margin       = Margin::same(12);
style.spacing.window_margin     = Margin::same(12);
style.spacing.indent            = 16.0;
style.spacing.interact_size     = Vec2::new(40.0, 24.0);
style.spacing.slider_width      = 100.0;
style.spacing.combo_width       = 130.0;                 // largura da coluna direita
style.spacing.scroll.bar_width  = 8.0;                   // scrollbar do app
style.spacing.scroll.bar_inner_margin = 2.0;
style.spacing.scroll.floating  = false;

style.text_styles = [
    (TextStyle::Small,    FontId::proportional(12.0)),
    (TextStyle::Body,     FontId::proportional(12.0)),   // 12px é o corpo do app
    (TextStyle::Button,   FontId::proportional(14.0)),   // botões/menu em 14
    (TextStyle::Heading,  FontId::proportional(20.0)),
    (TextStyle::Monospace, FontId::monospace(12.0)),
].into();
```

### 8.3 Tipografia

```rust
use egui::{FontData, FontDefinitions, FontFamily};

let mut fonts = FontDefinitions::default();
fonts.font_data.insert(
    "source-han-regular".into(),
    FontData::from_owned(std::fs::read(
        "/home/ravi/projects/epomaker-linux/re/vendor/app_v4/resources/app/dist/assets/fonts/SourceHanSansSC-Regular-2.84bbd4ac.otf"
    ).unwrap()).into(),
);
fonts.font_data.insert(
    "source-han-medium".into(),
    FontData::from_owned(std::fs::read(
        "/home/ravi/projects/epomaker-linux/re/vendor/app_v4/resources/app/dist/assets/fonts/SourceHanSansSC-Medium-2.c43383a8.otf"
    ).unwrap()).into(),
);
fonts.families.get_mut(&FontFamily::Proportional).unwrap()
     .insert(0, "source-han-regular".into());
fonts.families.get_mut(&FontFamily::Proportional).unwrap()
     .insert(1, "source-han-medium".into());
ctx.set_fonts(fonts);
```

`FRIZON` (`Frizon-2.c55c2d18.ttf`, `AiFloat.db6806a6.css:1`) só é necessário se você quiser o
número 40 px dentro da tecla; para o resto, `FontId::proportional`.

### 8.4 Componentes

```rust
// item de menu da sidebar: 265x50, ativo = pill mint, texto #3E3E3E
let (rect, resp) = ui.allocate_exact_size(Vec2::new(265.0, 50.0), Sense::click());
let bg = if active { ACCENT } else if resp.hovered() { BLUE } else { SIDEBAR };
ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
ui.painter().text(rect.left_top() + Vec2::new(55.0, 15.0),
                  Align2::LEFT_TOP, label, FontId::proportional(14.0),
                  if active { TEXT } else { Color32::WHITE });

// card de dispositivo: 225x206, #464646, r12
ui.painter().rect_filled(card_rect, CornerRadius::same(12), CARD);

// tab ativa: branca, r12 12 0 0
ui.painter().rect_filled(tab_rect, CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, SURFACE);

// painel sob as tabs: r0 12 12, borda 1px #E5E5E5
ui.painter().rect(panel, CornerRadius { nw: 0, ne: 12, sw: 12, se: 12 },
                  SURFACE, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);

// botão primário: 35px de altura, 6px de raio
let (r, _) = ui.allocate_exact_size(Vec2::new(130.0, 35.0), Sense::click());
ui.painter().rect_filled(r, CornerRadius::same(6), ACCENT);
ui.painter().text(r.center(), Align2::CENTER_CENTER, "Read Device Configuration",
                  FontId::proportional(14.0), Color32::BLACK);
```

### 8.5 Sombras

```rust
// só duas sombras no app inteiro
let card_shadow  = egui::Shadow { offset: [0, 3],  blur: 4, spread: 0,
                                  color: Color32::from_black_alpha(25) }; // 10%
let bottom_shadow = egui::Shadow { offset: [0, -2], blur: 4, spread: 0,
                                   color: Color32::from_black_alpha(25) };
```

### 8.6 Mapeamento para o `Palette` já existente

`crates/epomaker-gui/src/theme.rs` hoje é um tema **escuro provisório**. Para o tema oficial:

| campo | valor | token |
|---|---|---|
| `app_bg` | `#F9F9F9` | `--color-background-white` |
| `sidebar_bg` | `#3E3E34` | `navigationBar1Color` |
| `topbar_bg` | `#F9F9F9` | fundo medido |
| `surface` | `#FFFFFF` | painéis/tabs |
| `surface_raised` | `#FFFFFF` | card |
| `surface_sunken` | `#F5F5F5` | campos/select |
| `border` | `#E5E5E5` | `--border-color` |
| `border_strong` | `#989898` | `--color-cell-border-default` |
| `text` | `#3E3E3E` | `--color-text-dark` |
| `text_muted` | `#989898` | `--color-background-not-selected` |
| `text_faint` | `#D5D5D5` | `--不重要字` |
| `accent` | `#74EBD5` | `--color-highlight-2` |
| `accent_hover` | `#58BAA8` | `--color-highlight-2-hover` |
| `accent_soft` | `#EAFBF7` (derivado) | **não existe no app** |
| `info` | `#71A4F1` | `--color-highlight-3` |
| `ok` | `#58BAA8` | `--color-key-changed` |
| `warn` | `#FAFF00` | `--color-key-background-forbidden` |
| `danger` | `#FE4545` | `--color-key-system` |
| `key_bg` | `#3E3E3E` | `--color-key-background-default` |
| `key_bg_hover` | **não existe** | — |
| `key_bg_selected` | `#74EBD5` | `--color-background-selected` |
| `key_bg_dirty` | `#58BAA8` | `--color-key-background-changed` |
| `key_bg_fn` | `#FE4545` | `--color-key-system` |
| `key_border` | `#989898` | `--color-cell-border-default` |
| `key_text` | `#FFFFFF` | `--color-key-text` |
| `key_text_muted` | `#D5D5D5` | `--不重要字` |
| `Radius::sm/md/lg/pill` | 6 / 12 / 12 / 16 | medido |

---

## 9. O que **não** existe no app (não inventar)

- **Tema escuro**: não há. A UI oficial é clara (`#F9F9F9`) com sidebar escura `#3E3E34`.
  O `theme.rs` atual (fundo `#14161A`) é uma decisão nossa, não uma cópia.
- **Escala de elevação**: só 2 sombras (0 3px e 0 -2px) + 1 no painel de IA.
- **Focus ring / outline de teclado**: não há estilo de foco visível.
- **Hover de card**: não existe; cards não mudam no hover.
- **Estado "hover" de botão primário**: o token `--color-background-hover` é azul `#71A4F1`
  (usado em listas), não há variante mint de hover para o botão mint.
- **Ícone em fonte/sprite**: não há icon font nem sprite sheet.
- **Grid de 8**: o app não segue 8 px; a base real é 4 px com passos ímpares (5, 6, 14, 15, 17, 23, 25).
- **Tokens de opacidade**: não há; as transparências são valores soltos
  (`rgba(255,255,255,.5)`, gradientes do painel de IA).
- **Scrollbar escura**: a scrollbar é `#C1C1C1` sobre `#F1F1F1`, mesmo na sidebar.

---

## 10. Limitações da captura

- As telas 01–07 foram renderizadas pelo Electron real, mas com o serviço HID do vendor
  substituído por `hid_proxy.py` (porta 3838) falando com o teclado físico. Sem isso o app
  fica eternamente em *Searching for Devices...* — o `common_hid_rs.exe` morre no primeiro
  `GetFeatureReport` sob Wine (`re/analysis/capture/RUN.md` §3).
- Consequência visível: na tela de remap muitas teclas aparecem mint/lime porque o keymap lido
  do aparelho tem alterações reais/leituras parciais; isso é **dado**, não estilo.
- A tela 00 foi capturada em um launch sem o proxy (estado vazio real).
- O painel de IA (bolha flutuante) não foi aberto; seu CSS está em `AiFloat.db6806a6.css`.
- Login/Register/Community exigem conta e não foram abertos.

## 11. Screenshots

Todas em `re/analysis/ui/shots/`, 1441×750 (exceto a 00, 1600×1000), capturadas do display
Xvfb com `import`, sem edição além do crop da janela.

| arquivo | conteúdo |
|---|---|
| `00-welcome-searching.png` | splash/busca |
| `01-keyboard-remap.png` | remap principal |
| `02-lighting.png` | iluminação |
| `03-macros.png` | key scheme library / macro |
| `04-settings.png` | More / upgrade + startup |
| `05-fn-layer.png` | camada Fn |
| `06-magnetic-switch.png` | magnetic switch / travel |
| `07-device-card.png` | recorte da sidebar com o card do dispositivo |
