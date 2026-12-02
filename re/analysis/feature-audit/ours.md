# Auditoria de funcionalidades — o nosso lado

Inventário espelho do que **este repositório** entrega hoje, nas mesmas áreas que a
auditoria do fornecedor vai usar: remap, iluminação, macros, por tecla, tela/OLED,
música/ritmo, sincronia de tela, sem-fio/pareamento, info de dispositivo/bateria,
firmware, perfis, ajustes avançados, mouse, acessórios e nível de aplicação.

Auditoria somente-leitura: nada aqui foi compilado, gravado em placa ou alterado. As
contagens de código vêm do binário já construído (`target/debug/epomaker`) e dos
arquivos citados. Onde a alegação é de hardware, o artefato é indicado.

## Vocabulário de status (usado sem variação nas tabelas)

| status | significado exato |
|---|---|
| `proven on hardware` | a operação foi executada numa placa física e o resultado foi conferido (leitura de volta, imagem antes/depois ou identidade que só aquela placa devolve). |
| `implemented, never run on hardware` | código existe e passa em teste contra dublê/vetor, mas não há prova em placa física — inclusive o que nunca precisou de placa (catálogo, diff de arquivo). |
| `refused with reason` | o caminho existe e recusa de forma tipada, com motivo medido/documentado; nenhum byte é inventado. |
| `not implemented` | nenhum código nosso cobre a funcionalidade. |
| `not in the catalogue` | nem o catálogo do fornecedor que embutimos tem o produto/classe. |

`proven on hardware` é mais estreito que "rodou": uma captura que só armazenou bytes
sem conferência não conta. É por isso que o backup por região da HE65 V2 aparece como
prova de **leitura** e o restore da mesma placa não aparece como prova.

---

# 1. Binários que embarcamos

Todos são `[[bin]]` do workspace (`Cargo.toml`), construídos por `cargo build --release`.

| binário | crate / fonte | o que é | status |
|---|---|---|---|
| `epomaker` | `crates/epomaker-cli/src/main.rs` | CLI principal (catálogo, leitura, escrita reversível) | `proven on hardware` (subconjunto; ver §2) |
| `epomakerd` | `crates/epomaker-daemon/src/main.rs` | serviço local JSON-RPC sobre socket Unix | `implemented, never run on hardware` |
| `epomaker-accept` | `crates/epomaker-acceptance/src/main.rs` | harness de aceitação: `probe`, `run`, `verify`, `slot` | `proven on hardware` (`run`/`slot` na HE65 V2) |
| `epomaker-gui` | `crates/epomaker-gui/src/main.rs` | janela egui/eframe | `proven on hardware` (leitura, backup, escrita de slot) |
| `uhid-kbd` | `crates/uhid-sim/src/main.rs` | teclado ROYUAN falso em `/dev/uhid` | `implemented, never run on hardware` (é simulador, por definição) |
| `uhid-vendor` | `crates/uhid-sim/src/bin/vendor.rs` | HE65 V2 falsa para observar o app do fornecedor | `implemented, never run on hardware` |
| `usb-hid-gadget` | `crates/uhid-sim/src/bin/gadget.rs` | HE65 V2 falsa como USB real (dummy_hcd + FunctionFS) | `implemented, never run on hardware` |
| `via-export` | `crates/via-registry/src/bin/via-export.rs` | exporta a definição VIA embutida (10 modelos) | `implemented, never run on hardware` |

Não existe binário de bandeja, instalador, serviço de usuário para a GUI nem
empacotamento (`.deb`/Flatpak/AppImage). O único unit systemd é
`crates/epomaker-daemon/units/epomakerd.service`.

---

# 2. Subcomandos da CLI (`epomaker`)

Despacho em `crates/epomaker-cli/src/main.rs:126-161`; texto de ajuda em `USAGE`
(linhas 33-120). `keymap-read` e `slot-write` são despachados mas **não aparecem** no
bloco `USAGE` — lacuna de documentação, não de código.

| subcomando | flags / forma | o que faz | status |
|---|---|---|---|
| `catalog` (alias `list`) | `[family]` | lista os 59 registros embutidos | `implemented, never run on hardware` |
| `families` | — | conta registros por pilha (6 famílias) | `implemented, never run on hardware` |
| `discover` | — | enumera HID e resolve cada modelo, com capacidades do catálogo | `proven on hardware` (HE65 V2 e dongle 3151:5038, `docs/RE-MAP.md` §3) |
| `protocol` | — | imprime as tabelas de comandos nomeados do vendor | `implemented, never run on hardware` |
| `variants` | `[collisions\|resolve <variant> <NAME>]` | 13 variantes de protocolo e colisões de nome | `implemented, never run on hardware` |
| `scan` | — | enumera HID e casa com o registro | `proven on hardware` (`RE-MAP` §3: 7 interfaces do dongle) |
| `identify` | `[VID PID]` | `0x8F` direto, fallback relay 2.4 GHz | `proven on hardware` (direto; relay não) |
| `status` | `VID PID` | frame de status do receptor (bateria, alvo) | `proven on hardware` (`RE-MAP` §3) |
| `snapshot` | `VID PID` | dispara todos os `GET_*` das tabelas e imprime JSON | `implemented, never run on hardware` |
| `raw` | `VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]` | um frame, resposta verbatim, veredito de eco | `proven on hardware` (usado nas sessões; sem prova versionada) |
| `probe-sweep` | `--opcodes`, `--settle-ms`, `--gap-ms`, `--wait-ms`, `--stop-on-deaf`, `--out`, `--report-id`, `--family`, `--catalogue`, `--plan-only`, `--candidate N`, `--frame HEX`, `--list-candidates`, `--resume-after-timeout`, `--resume-wait-ms` | varredura só-leitura com allowlist e aborto na surdez | `implemented, never run on hardware` |
| `keymap-read` | `VID PID [--profile N] [--son N] [--gap-ms N]` | 8 páginas de 64 B numa sessão | `proven on hardware` |
| `slot-write` | `VID PID --slot N [--profile N] --value HEX4 [--restore HEX4] [--yes]` | um frame `0x0A`, 100 ms, releitura, restore opcional | `proven on hardware` |
| `backup` | `VID PID --out PATH [--note TEXT] [--family F] [--plan] [--allow-partial] [--legacy-pages]` | captura as 6 regiões e grava | `proven on hardware` (leitura; ver §5) |
| `diff` | `PATH_A PATH_B` | diff semântico entre backups (região ou selado) | `implemented, never run on hardware` |
| `restore` | `PATH [--plan\|--yes] [VID PID] [--family F] [--legacy-pages]` | restaura por região com releitura e rollback | `implemented, never run on hardware` |
| `apply` | `--keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH] [--plan\|--yes] [VID PID] [--family F] [--legacy-pages]` | remapeia uma tecla | `implemented, never run on hardware` |
| `profile` | `VID PID [--set N] [--plan\|--yes] [--family F]` | lê/troca o perfil ativo | `refused with reason` na leitura; escrita `implemented, never run on hardware` |
| `settings` | `VID PID [--get] [--set debounce=N] [--set sleeptime=a,b,c,d] [--set autoos=0\|1] [--set kboption=HEX] [--plan\|--yes] [--family F]` | debounce, sono, auto-OS, KBOPTION | `implemented, never run on hardware` (KBOPTION: `refused with reason`) |
| `lighting` | `VID PID [--get] [--set mode=N,speed=N,brightness=N,r=H,g=H,b=H[,flags=N][,option=N]] [--plan\|--yes] [--family F]` | `GET/SET_LEDPARAM` | leitura `proven on hardware`; escrita `implemented, never run on hardware` |
| `watch` | `[--socket PATH] [--json] [--count N]` | assina `watch.subscribe` no `epomakerd` | `implemented, never run on hardware` |
| `regions` | — | matriz região × família | `implemented, never run on hardware` |
| `-h` / `--help` / `help` | — | ajuda | `implemented, never run on hardware` |

Formas de `--keymap`: `hid:04`, `consumer:00E9`, `macro:1,3`, `raw:0A010000`
(`crates/epomaker-cli/src/write_path.rs`). `--plan` sempre vence `--yes`.

### `epomaker-accept`

`probe`, `run`, `verify`, `slot` (`crates/epomaker-acceptance/src/cli.rs:31-70`).
Flags: `--vid`, `--pid`, `--simulate`, `--virtual`, `--family`, `--json`, `--yes`,
`--backup`, `--portable`, `--proof`, `--profile`, `--slot`, `--layer`,
`--max-unanswered`, `--retries`, `--require-hardware`. Blocklist sem escape: reset
`0x01/0x02`, userpic `0x0c`, macro `0x0b/0x16`.

### Ferramentas UHID / VIA

- `uhid-kbd`: `--vid --pid --family --name --settle-ms --deaf-after --log --force --describe`.
- `uhid-vendor`: `--vid --pid --iface --listener-iface --phys-host --log --seconds --no-listener`.
- `usb-hid-gadget`: `--log --seconds --udc`.
- `via-export`: `--list`, `<model>|<vid:pid>`, `--out PATH`.

---

# 3. Daemon `epomakerd` — métodos JSON-RPC

Fonte: `crates/epomaker-daemon/src/service.rs:31-44` (`METHODS`), README com
transcript. Uma requisição por linha, socket Unix `0600`; nada de rede/TLS.

| método | escreve? | parâmetros | status |
|---|---|---|---|
| `ping` | não | `{}` | `implemented, never run on hardware` |
| `version` | não | `{}` | `implemented, never run on hardware` |
| `devices.list` | não | `{}` | `implemented, never run on hardware` |
| `devices.probe` | não | `{vid,pid}` ou `[vid,pid]` | `implemented, never run on hardware` |
| `backup.create` | não (lê tudo) | `{path?,note?,vid?,pid?}` | `implemented, never run on hardware` |
| `backup.diff` | não | `{a,b}` | `implemented, never run on hardware` |
| `backup.restore` | **sim** | `{path,confirm:"yes"}` | `implemented, never run on hardware` |
| `keymap.apply` | **sim** | `{layer,slot,value,profile?,confirm:"yes"}` | `implemented, never run on hardware` |
| `keymap.read` | não | `{layer,profile?,page_from?,page_to?}` | `implemented, never run on hardware` |
| `lighting.read` | não | `{}` | `implemented, never run on hardware` |
| `lighting.apply` | **sim** | `{mode,speed?,brightness?,option?,flags?,color,confirm:"yes"}` | `implemented, never run on hardware` |
| `lighting.apply.confirm` | **sim** | alias de `lighting.apply` | `implemented, never run on hardware` |
| `watch.subscribe` | — | `{}` | `implemented, never run on hardware` |

O daemon só endereça ROYUAN: `DeviceEntry::board()` exige
`variant.royuan_family()` (`crates/epomaker-daemon/src/source.rs:44-56`), então VIA,
睿联威, CH585, Sonix e OEM SDK aparecem no catálogo mas não são dirigíveis por ele.
Erros tipados `-32001..-32009` em `crates/epomaker-daemon/src/rpc.rs`.

---

# 4. Codecs — cobertura por família

Números do relatório de conformidade (`crates/conformance-vectors/REPORT.md`), que é
gerado a partir do mesmo catálogo que a suíte executa.

| crate | comandos implementados | vetores | lacunas declaradas | superfície fora de código |
|---|---|---|---|---|
| `royuan-codec` | 40 | 45 | 0 abertas, 1 encerrada | yc500 + gen2 |
| `via-codec` | 21 | 23 | 0 | QMK/VIA raw HID |
| `sonix-codec` | 20 | 25 | 0 abertas, 3 encerradas | 0xFF13 e AA/55 |
| `ruilianwei-codec` | 21 no relatório (36 no README) | 31 | 0 | 0x2B3C/0xFF1B |
| `ch585-codec` | 22 | 26 | 0 abertas, 3 encerradas | mouses CH585 |
| `oemsdk-codec` | 31 | 41 | 0 abertas, 2 encerradas | Nex Pro (16 B) e Nex LITE (WASM) |

## 4.1 ROYUAN (`royuan-codec`) — o único com prova física

Implementado (`crates/royuan-codec/README.md` tabela de comandos):
keymap bulk base/Fn (`0x09`/`0x10` no yc500, `0x0A`/`0x10` no gen2), slot único
(`0x13`/`0x15` yc500, `0x0A` gen2), `LEDPARAM` get/set (`0x87`/`0x07`), `SLEDPARAM`
(`0x88`/`0x08`), macro escrita (`0x16`/`0x0B`), macro blob, leitura de keymap
(`0x89`/`0x8A`), leitura de Fn (`0x90`), leitura de macro (`0x8B`), perfil
(`0x05/0x85`, `0x04/0x84`), debounce (`0x11/0x91`, `0x06/0x86`), KBOPTION
(`0x09/0x89`, gen2), sono (`0x12/0x92`, `0x11/0x91`), report rate (`0x03/0x83`,
gen2), auto-OS (`0x17/0x97`), revisão (`0x80`), reset (`0x02`/`0x01`), identidade
(`0x8F`), status de receptor (`0xF7`), alvo/libera (`0xF6`/`0xFC`).

Recusado com motivo: `SET_KBOPTION.yc500` — `Error::Layout`, porque o vendor
implementa `setKBOption = async t => !1` e `getKBOption` vazio
(`REPORT.md` linha 72; `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:318-319`).

Fora do codec (medido, não modelável como comando): `0x90` (GET_FN), `0x89`
(GET_KBOPTION), `0x8C` (LOAD_CUSTOM_LAYER), `0x33`, `0x32`, `0x37` voltam como eco
na HE65 V2 (`README.md`, regra do eco; `crates/epomaker-cli/src/profile_cmd.rs:14-24`).

## 4.2 VIA (`via-codec`)

21 comandos `0x01..0x15` completos (protocol version, keyboard value get/set,
dynamic keymap get/set keycode, buffer, encoder, macro count/buffer/reset, EEPROM
reset, bootloader jump). Sem lacunas declaradas. Valores de teclado: uptime, layout
options, switch matrix, firmware version, device indication, keycodes version.
Nenhum caminho HID no nosso binário: `open_region_backend` recusa VIA com
"transporte HID … ainda não está implementado nesta crate"
(`crates/epomaker-cli/src/main.rs:1737-1741`).

## 4.3 Sonix (`sonix-codec`)

Implementado: `LEDPARAM` (feature `0x13`, web `0x23`), banco de cor por tecla
(576 B/9 reports e 512 B/10 páginas), mapa de 96 teclas, **upload de LCD/TFT**
(240×135 e 128×128), escrita de keymap (576 B ANSI / 512 B), ACK de controle e de
página, bateria (`0x20/0x01`), device info de 48 B (só família A), 2.4 GHz
(`05` luz, `09` macro).

Recusado: BLE `0xFEFE` (pilha própria, sem usage page de controle), keymap ISO
(tabela do upstream é ANSI; slot 98 sem índice de LED), device-info da família B
(write-only fora da bateria). Não implementado e declarado: macros (nenhum dos dois
perfis), bootloader/DFU, clock/sleep timer (`crates/sonix-codec/README.md` matriz).

## 4.4 睿联威 (`ruilianwei-codec`)

Implementado: initProduct/initSupport (`0x0D`/`0x01`), listas de efeito e luz
lateral (`0x02/0x07/0x08/0x0A`), camada custom (`0x09`), Fn lock (`0x0E`), settings
`0x14` (reset, Win Lock), keymap `0x18` (2×132 teclas, página de 14), macro `0x19`
(10 slots de 256, leitura/escrita/exclusão), trigger `0x21` (curso global, por
tecla, reset, calibração, travel test), report rate, perfil, advanced key `0x22`
(DKS/MT/TGL/RS), ADC `0x23`, SOCD `0x24`, shaft `0x25`.

Não estabelecido (declarado no README, não inventado): caminho HID no Linux,
bits 6-7 do Fn lock, bytes `[16][17][19..63]` do pacote `0x14`, semântica dos modos
SOCD, dois bytes antes de maxSpeed/maxBrightness. Nada disso tem transporte no
binário.

## 4.5 CH585 (`ch585-codec`) — mouses

Implementado: bateria, `GET_VERSION_ID`, perfil get/set, report rate get/set, DPI
get/set, macro (página e blob), reset do mouse, entrada em bootloader
(`0x7F 55 AA 55 AA`), transporte de dongle `F6`/`F7`/`FC`, status do receptor,
LED param/receiver LED (só opcode), header reservado, checksum.

Recusado: payload de `SET/GET_LED_PARAM` (0x17/0x97) e `SET/GET_RECEIVER_LED`
(0x19/0x99/0x1A) — o vendor devolve `null` em `getLEDProtocol()`; pareamento
(a UI chama, nenhuma classe CH585 implementa); validação de checksum no dongle
(o vendor não confere). Não implementado: `SET_BUTTON`/`GET_ALL_BUTTONS`, long
range, LED do dongle.

## 4.6 OEM SDK (`oemsdk-codec`)

Dois protocolos: Nex Pro (frame de 16 B, report ID 8, leitura/escrita de flash por
endereço) e Nex LITE (framing transcrito do WASM do SDK). Implementado: enums de
comando, CRC, respostas, NEX_LITE `0x02/0x03/0x06/0x07/0x09/0x0a/0x81`, rate code,
LED brightness/speed, bloco de macro, BUTTON, DPI slot/color, bateria em mV,
`DongleEnterPair`, `PCDriverStatus`, estágio PAW3955 de 6 B.

Recusado: `SetDongleRGBBar`/`GetDongleRGBBar` e `SetDongle3RGB`/`GetDongle3RGB`
(só existem na enumeração, sem frame nem contagem de LEDs).

---

# 5. Camada de operações (`epomaker-ops`, `epomaker-backup`)

## 5.1 Modelo de regiões

Seis regiões canônicas (`crates/epomaker-ops/src/region.rs:133-176`): `identity`,
`keymap_layers`, `lighting`, `macros`, `per_key_lighting`, `settings`. Região que a
família não expõe entra como `RegionStatus::Unsupported { reason }` — nunca some.

Matriz impressa por `epomaker regions` (executado):

```
região            yc500  gen2   via    ruilianwei
identity         S      S      S      S
keymap_layers    S      S      S      S
lighting         S      S      S      S
macros           S      S      S      S
per_key_lighting S      S      U      S
settings         S      S      S      U
```

Motivos: VIA não tem cor por tecla (luz é por canal); 睿联威 documenta `0x14` só
para escrita, então não há como capturar e reverter o bloco.

## 5.2 Geometria por família

| família | perfis | camadas capturadas | bytes/camada | páginas de leitura | páginas de escrita | keymap total |
|---|---|---|---|---|---|---|
| yc500 | 8 | 2 (base + Fn) | 504 (9 × 56) | 9 | 9 | 8064 B |
| gen2 | 4 | 1 (só base) | 512 | 8 × 64 B | 10 × 56 B (última com 8) | 2048 B |
| VIA (referência) | 4 camadas | 4 | 6 × 17 × 2 = 204 B | — | 10 frames de 56 | 816 B |
| 睿联威 | 2 camadas | 2 | 132 × 4 = 528 B | 10 páginas de 14 teclas | 10 × 56 B | 1056 B |

Constantes em `crates/epomaker-ops/src/region.rs:364-470`. A camada Fn do gen2 fica
**fora** de propósito: `0x90` devolve eco e deixa a placa surda; capturar zeros faria
todo slot Fn parecer alterado (`GEN2_KEYMAP_LAYERS = 1`, comentário nas linhas
381-390). O schema 2 recusa arquivos v1 porque os offsets mudaram
(`REGION_SCHEMA`, `RegionBackup::load`).

## 5.3 Invariante de escrita

Dez passos (README): captura completa → grava e relê o arquivo → backup obrigatório e
com digest conferido → variante resolvida sem ambiguidade → família compatível →
todo slot endereçável no fio → estado de partida igual ao backup → uma escrita por
slot → releitura de cada página tocada → em divergência, restaura a região e relê.
Implementação `crates/epomaker-ops/src/apply.rs`; testes em
`crates/epomaker-ops/tests/invariant.rs` e `tests/per_key_region.rs`.

## 5.4 Backup e diff

`epomaker-backup` grava texto `EPOMAKER-BACKUP <schema>` + JSON + `SHA256` do corpo,
com hash por seção (identity, keymap, macros, lighting) e migração de schema. O
caminho por região usa `.epbk` (schema 2); o legado usa `.epbak`/JSON. `diff` detecta
o formato pelo conteúdo (`crates/epomaker-cli/src/region_path.rs`).

## 5.5 Transporte real

Só ROYUAN tem backend HID nesta camada (`royuan_region` sobre `epomaker-hid`);
VIA e 睿联威 recusam com mensagem explícita e só rodam com `EPOMAKER_SIM=1`
(`crates/epomaker-cli/src/main.rs:1729-1742`). CH585, Sonix e OEM SDK não têm
nenhum backend de região.

---

# 6. GUI — telas e controles

Fonte: `crates/epomaker-gui/src/app.rs`, `layout.rs`, `usage.rs`, `frame.rs`,
`session.rs`. Três abas (`Tab::Keymap`, `Tab::Backup`, `Tab::Advanced`), painel
esquerdo "Placas", painel direito "Tecla", barra superior com "Procurar placas",
checkbox "avançado" e checkbox "dry-run".

## Tela Keymap

| controle | comportamento | status |
|---|---|---|
| "Procurar placas" | enumera HID e resolve no catálogo | `proven on hardware` |
| lista de placas | par USB, modelo, família, aviso de modelo ambíguo | `proven on hardware` |
| seletor de perfil 1-4 | escolhe o perfil a ler | `proven on hardware` |
| "Ler da placa" | 8 páginas de 64 B numa sessão, `0x8F` antes | `proven on hardware` |
| "Mostrar captura real" | modo `--demo` com `REAL_READ_HEX` embutido | `implemented, never run on hardware` |
| grade 65% (66 teclas, `Common67_beat65`) | desenha slots na ordem medida do firmware | `proven on hardware` (conferida contra a captura real) |
| matriz de slots fora do bloco | slots 90/91/92 e rabo dos 128 clicáveis | `implemented, never run on hardware` |
| editor "nova tecla" | catálogo curado: letras, dígitos, símbolos, mods, F1-F12, setas, navegação, mídia, transparente | `implemented, never run on hardware` |
| "Escrever slot…" | diálogo com frame de 64 B, antes/depois | `proven on hardware` (mesmo frame do `slot-write`) |
| "Descartar alterações" | volta ao estado lido | `implemented, never run on hardware` |
| "Restaurar o valor original…" | frame reverso após mismatch | `implemented, never run on hardware` |
| indicador "A LEITURA DE VOLTA NÃO CONFERE" | mismatch em vermelho | `implemented, never run on hardware` |

Layout: `layout.rs` guarda a ordem real dos slots (`HE65_KEYS`, 66 teclas) e a
geometria de 5 linhas; `layout_matches_the_real_read` compara com
`proofs/gen2-he65v2-slot12-accept.keymap.bin`.

## Tela Backup

| controle | comportamento | status |
|---|---|---|
| campo "arquivo" + "Fazer backup" | API de regiões schema 2, região recusada entra com motivo | `proven on hardware` (README da GUI; `proofs/he65v2-schema2.epbk`) |
| tabela de regiões | `kind` + suportada/não suportada com motivo | `proven on hardware` |
| campo "arquivo" + "Ler plano" (restore) | prévia das regiões graváveis e do primeiro frame | `implemented, never run on hardware` |
| "Restaurar N região(ões)…" | só com "avançado" ligado | `implemented, never run on hardware` |

## Tela Avançado

Quatro linhas, três delas com botão desligado:

| linha | controle | status |
|---|---|---|
| "Keymap inteiro (bulk 0x0A, 80 páginas)" | "Aplicar o keymap do backup…" (exige avançado + backup lido) | `implemented, never run on hardware` |
| "Iluminação (LEDPARAM)" | "indisponível nesta GUI" | `not implemented` |
| "Macros" | "indisponível nesta GUI" | `not implemented` |
| "Configurações (debounce, sleep)" | "indisponível nesta GUI" | `not implemented` |

## O que a GUI não tem

Editor de macros, controles de iluminação, tela de configurações, editor por tecla
(cor), seleção de camada Fn, múltiplas placas ao mesmo tempo, bandeja, i18n,
preview de layout alternativo (ISO/ABNT), importação/exportação VIA.

---

# 7. As quinze áreas, uma por uma

## 7.1 Remap

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| leitura do keymap gen2 (8 páginas / 512 B por camada) | `epomaker keymap-read`; GUI "Ler da placa" | `proven on hardware` | `proofs/gen2-he65v2-slot12-accept.json` passos `keymap-initial`/`keymap-final`, 4096 B; `crates/epomaker-cli/src/kmread.rs` |
| remap de um slot, gen2 | `epomaker slot-write --yes`; GUI "Escrever slot…" | `proven on hardware` | slot 12 `00000000` → `00000500` → restaurado; imagem 4096 B idêntica; `crates/epomaker-cli/src/slotwrite.rs` |
| remap por região (backup → escrita → releitura → rollback) | `epomaker apply --yes` | `implemented, never run on hardware` | `crates/epomaker-cli/src/region_path.rs`, `crates/epomaker-ops/src/apply.rs`; README: "não foram provados na HE65 V2" |
| remap de slot no yc500 (0x13/0x15) | codec + `epomaker-hw`, sem CLI específica | `implemented, never run on hardware` | `royuan-codec/src/keymap.rs`, `epomaker-hw/src/keyboard.rs` (só testes) |
| remap da camada Fn no gen2 | — | `refused with reason` | `0x90` devolve eco e ensurdece; `GEN2_KEYMAP_LAYERS = 1` em `epomaker-ops/src/region.rs:381-390` |
| remap da camada Fn no yc500 (bulk 0x10) | codec + `epomaker-hw` | `implemented, never run on hardware` | `write_fn_page` em `epomaker-hw/src/keyboard.rs:323` |
| remap VIA (0x04/0x05/0x12/0x13) | codec; CLI recusa | `refused with reason` | `crates/epomaker-cli/src/main.rs:1737-1741` |
| remap 睿联威 (0x18) | codec; CLI recusa | `refused with reason` | idem |
| aplicação do keymap inteiro pela GUI | Avançado → "Aplicar o keymap do backup…" | `implemented, never run on hardware` | `crates/epomaker-gui/src/app.rs:1158-1193` |
| catálogo de keycodes no editor | GUI, painel "Tecla" | `implemented, never run on hardware` | `crates/epomaker-gui/src/usage.rs` (`CATALOG`, `groups`) |
| tipos avançados de tecla (DKS/MT/TGL/RS) | só codec 睿联威 | `implemented, never run on hardware` | `ruilianwei-codec/src/advanced_key.rs`; sem transporte |
| macro como valor de tecla (`macro:1,3`) | `apply --keymap` | `implemented, never run on hardware` | `crates/epomaker-cli/src/write_path.rs` |

**O que não temos nesta área:** combos/chords, tap-dance, camadas além de base/Fn,
editor visual de layout alternativo, importação de keymap VIA/QMK, remap por
arrastar-e-soltar, desfazer global, remap de encoder no ROYUAN.

## 7.2 Iluminação

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| leitura do `LEDPARAM` (modo, velocidade, brilho, cor) | `epomaker lighting --get`; daemon `lighting.read` | `proven on hardware` | `0x87` devolveu `04 02 04 08 ff ff ff` na HE65 V2 (`crates/epomaker-cli/src/profile_cmd.rs:14-24`, `lighting_cmd.rs:8-12`) |
| escrita do `LEDPARAM` (um frame) | `epomaker lighting --set --yes`; daemon `lighting.apply` | `implemented, never run on hardware` | `lighting_cmd.rs` marca `NÃO VERIFICADO EM HARDWARE`; transcript do daemon é simulado |
| captura da região de iluminação | `epomaker backup` | `proven on hardware` | `lighting` supported, 7 B em `proofs/he65v2-schema2.epbk` |
| cor por tecla (leitura 0x8C) | região `per_key_lighting` | `refused with reason` | `0x8C` volta eco; motivo gravado em `proofs/he65v2-schema2.epbk` |
| cor por tecla (escrita 0x0C / `SET_USERPIC`) | só codec | `implemented, never run on hardware` | `royuan-codec/src/per_key.rs`, `src/userpic.rs`; sem CLI |
| luz lateral `SLEDPARAM` (0x08/0x88) | só codec | `implemented, never run on hardware` | `royuan-codec/src/led.rs` |
| catálogo de 25 efeitos | `lighting mode=N` | `implemented, never run on hardware` | `royuan-codec/src/led.rs:250-280` |
| LEDPARAM Sonix (0x13/0x23) | só codec | `implemented, never run on hardware` | `sonix-codec/src/lighting.rs` |
| iluminação 睿联威 (0x07/0x08/0x09/0x0A) | só codec | `implemented, never run on hardware` | `ruilianwei-codec/src/lighting.rs` |
| RGB VIA por canal (`CUSTOM_SET/GET/SAVE`) | só codec | `implemented, never run on hardware` | `via-codec/src/command.rs` |
| lista de efeitos do vendor / parâmetros por efeito | — | `not implemented` | nenhum comando devolve a lista; só nomes fixos |
| editor de cor por tecla (GUI) | — | `not implemented` | `app.rs:1163` "Iluminação (LEDPARAM) — sem caminho verificado nesta GUI" |
| prévia de iluminação | — | `not implemented` | — |

**O que não temos:** editor por tecla, sincronia de cor entre perfis, importação de
tema, controle de luz lateral na CLI, brilho por perfil, modo "screen colour" e
"music follow" (só nomes de modo, ver §7.6/§7.7).

## 7.3 Macros

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| leitura de macro (0x8B, 4 páginas de 64 B) | `epomaker backup` (região `macros`) | `proven on hardware` | 12800 B não nulos capturados da HE65 V2 em `proofs/he65v2-schema2.epbk` |
| blob de macro (u16 repeat + eventos/delays) | codec | `implemented, never run on hardware` | `royuan-codec/src/macro_blob.rs` |
| escrita de macro (0x16/0x0B, 5 páginas de 56 por slot) | só codec | `implemented, never run on hardware` | `royuan-codec/src/macro_blob.rs`, `epomaker-hw` |
| macros VIA (buffer 0x0C-0x10) | só codec | `implemented, never run on hardware` | `via-codec/src/command.rs` |
| macros 睿联威 (10 slots de 256) | só codec | `implemented, never run on hardware` | `ruilianwei-codec/src/macro_slot.rs` |
| macros CH585 | só codec | `implemented, never run on hardware` | `ch585-codec/src/macro_slots.rs` |
| bloco de macro Nex LITE | só codec | `implemented, never run on hardware` | `oemsdk-codec/src/nex_lite.rs` |
| macros Sonix | — | `not implemented` | matriz do README: `Macros — —` |
| editor/gravador de macro na CLI | — | `not implemented` | nenhum subcomando |
| editor de macro na GUI | — | `not implemented` | `app.rs:1164` "Macros — indisponível nesta GUI" |
| apagar/limpar macro | — | `not implemented` | só 睿联威 tem `MACRO.delete` no codec |

**O que não temos:** gravador de macro (captura de teclas), biblioteca/presets,
macro por perfil, edição passo a passo com delays, reprodução/teste.

## 7.4 Por tecla (cor por tecla)

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| captura da camada custom 0x8C | região `per_key_lighting` | `refused with reason` | eco do `0x8C` na HE65 V2 (`proofs/he65v2-schema2.epbk`) |
| escrita da camada custom 0x0C | só restore/apply por região | `implemented, never run on hardware` | `royuan-codec/src/per_key.rs`; região só existe com layout conhecido (`royuan_per_key_spec_for_layout`) |
| banco de cor por tecla Sonix (576 B / 512 B) | só codec | `implemented, never run on hardware` | `sonix-codec/src/perkey.rs` |
| camada custom 睿联威 (132 teclas, 8 páginas) | só codec | `implemented, never run on hardware` | `ruilianwei-codec/src/lighting.rs` |
| cor por tecla VIA | — | `refused with reason` | matriz de regiões: VIA não tem comando por tecla |
| editor por tecla | — | `not implemented` | nenhuma GUI/CLI |
| efeitos reativos por tecla (ripple por tecla, reactive) | — | `not implemented` | só modo global |

**O que não temos:** mapa tecla→LED (o registro do modelo não traz contagem/índices;
motivo `PER_KEY_NO_LAYOUT` em `epomaker-ops/src/region.rs`), editor, importação de
imagem por tecla, gradiente por tecla.

## 7.5 Tela / OLED

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| upload de LCD/TFT Sonix (240×135 / 128×128) | só codec, sem binário | `implemented, never run on hardware` | `sonix-codec/src/lcd.rs`; nenhum subcomando |
| conteúdo de tela no ROYUAN | — | `not implemented` | `userpic` é cor por tecla, não tela (`royuan-codec/src/userpic.rs`) |
| brilho/timeout/rotação de tela | — | `not implemented` | — |
| relógio, faces, GIF, imagem de boot | — | `not implemented` | — |
| variante `oled-boot` do vendor (6 comandos) | — | `not implemented` | `epomaker variants`: variante existe na tabela, sem código |
| modelos com OLED no catálogo | `epomaker discover` mostra a flag | `not in the catalogue` | 5 registros com `oled: true` em `crates/epomaker-registry/data/model-config.json` — metadado, nenhum comando de tela |

**O que não temos:** qualquer coisa que só faça sentido com tela — conteúdo, imagem,
relógio, temperatura, status na tela, sincronia com a tela do PC, brilho.

## 7.6 Música / ritmo

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| modos "music follow" / "music follow 2" | só nome de modo em `lighting mode=20/22` | `not implemented` | `royuan-codec/src/led.rs:272-274`; não há captura de áudio nem análise |
| batida/ritmo, VU, espectro | — | `not implemented` | nenhum código de áudio no workspace |
| teclas de mídia no remap | GUI, grupo "mídia" (`consumer`) | `implemented, never run on hardware` | `crates/epomaker-gui/src/usage.rs` |
| áudio via USB/ALSA | — | `not implemented` | — |

**O que não temos:** entrada de áudio, detecção de batida, visualizador, perfis por
gênero, sincronia de luz com player.

## 7.7 Sincronia de tela

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| modo 21 "screen colour" | só nome de modo | `not implemented` | `royuan-codec/src/led.rs:273` |
| captura de tela / cor média / ambi-light | — | `not implemented` | — |
| sincronia entre vários dispositivos | — | `not implemented` | — |
| sincronia com perfil do app | — | `not implemented` | — |

**O que não temos:** nada. É a área mais vazia depois de tela: existe um nome de
modo e nenhuma linha de captura, IPC ou cálculo de cor.

## 7.8 Sem-fio / pareamento

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| status do receptor (bateria, alvo, aceite) | `epomaker status VID PID` | `proven on hardware` | `00 5c 00 01 01 01 01 00 00` no dongle `3151:5038` (`docs/RE-MAP.md` §3) |
| identify pelo relay 2.4 GHz | `epomaker identify` (fallback) | `implemented, never run on hardware` | relay medido sem resposta com receptor vazio (`RE-MAP` §3) |
| canal do dongle `F6`/`F7`/`FC` | só codec CH585 | `implemented, never run on hardware` | `ch585-codec/src/dongle.rs` |
| `DongleEnterPair` (Nex Pro) | só codec OEM SDK | `implemented, never run on hardware` | `oemsdk-codec/src/pairing.rs` |
| pareamento CH585 | — | `refused with reason` | `ch585-codec/src/unsupported.rs` (`PAIRING`) |
| BLE `0xFEFE` (Sonix) | — | `refused with reason` | `sonix-codec/src/unsupported.rs` (`BLE_STACK`) |
| luz/macro 2.4 GHz Sonix (`05`/`09`) | só codec | `implemented, never run on hardware` | `sonix-codec/src/wireless.rs` |
| long range / LED do dongle (CH585) | — | `not implemented` | `ch585-codec/README.md` "documentado mas não implementado" |
| pareamento/despareamento na CLI ou GUI | — | `not implemented` | nenhum comando |
| troca 2.4G/BT/cabo | — | `not implemented` | — |

**O que não temos:** fluxo de pareamento, escolha de canal, atualização de firmware
do dongle, diagnóstico de RSSI/latência, mapeamento de receptor para dispositivo.

## 7.9 Info de dispositivo / bateria

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| identidade `0x8F` e resolução de modelo | `identify`, `devices.probe`, GUI "Procurar placas" | `proven on hardware` | `8f 59 0d 00 00 00 00 09` no passo `identify` do proof; `confirmed_by: 3` |
| bateria pelo receptor | `epomaker status` | `proven on hardware` | `RE-MAP` §3: 92% |
| bateria/versão Sonix, CH585, OEM SDK | só codec | `implemented, never run on hardware` | `sonix-codec/src/device_info.rs`, `ch585-codec/src/info.rs`, `oemsdk-codec/src/status.rs` |
| revisão de firmware `0x80` (ROYUAN) | só codec / `snapshot` | `implemented, never run on hardware` | `royuan-codec/src/read.rs` |
| `snapshot` de todos os GETs | `epomaker snapshot` | `implemented, never run on hardware` | `crates/epomaker-cli/src/snapshot.rs` |
| versão de firmware na GUI | — | `not implemented` | GUI não mostra |
| número de série, uptime (ROYUAN) | — | `not implemented` | VIA tem uptime no codec; ROYUAN não |

**O que não temos:** serial, fabricante, data de fabricação, contagem de ciclos,
saúde da bateria, diagnóstico de carga.

## 7.10 Firmware

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| leitura de versão/revisão | `snapshot` (GET_REVISION) | `implemented, never run on hardware` | `royuan-codec/src/read.rs` |
| entrada em bootloader (VIA 0x0B, CH585 `7F 55 AA`) | só codec | `implemented, never run on hardware` | `via-codec`, `ch585-codec/src/opcodes.rs` |
| reset de fábrica (ROYUAN 0x01/0x02) | bloqueado por política | `refused with reason` | blocklist em `epomaker-acceptance/src/blocklist.rs`; sem flag de escape |
| apagar/gravar flash | — | `not implemented` | blocklist; nenhum comando |
| atualização de firmware/DFU | — | `not implemented` | `sonix-codec/README.md`: "not implemented for any profile" |
| bootloader de OLED/TFT | — | `not implemented` | variante só no catálogo |
| downgrade/verify de imagem | — | `not implemented` | — |

**O que não temos:** flashing, checksum de imagem, recuperação de brick, versão
mínima, canal de atualização.

## 7.11 Perfis

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| leitura do perfil ativo (`GET_PROFILE`) | `epomaker profile VID PID` | `refused with reason` | `0x84` devolveu o próprio pedido; `hidraw` não separa "perfil 0" de "não suportado" (`profile_cmd.rs:15-24`) |
| troca de perfil (`SET_PROFILE`) | `epomaker profile --set N --yes` | `implemented, never run on hardware` | `profile_cmd.rs`, marco `NÃO VERIFICADO EM HARDWARE` |
| leitura das camadas por perfil | GUI, seletor 1-4 + "Ler da placa" | `proven on hardware` | 64 páginas de 64 B (4096 B) no passo `keymap-initial` do proof; `session.rs:28-56` |
| perfil ativo no backup | `backup` grava `active_profile` | `implemented, never run on hardware` | `epomaker-backup/src/model.rs` |
| contagem de perfis por modelo | `discover` imprime `profileCount` | `implemented, never run on hardware` | `model-config.json` (ex.: 4 perfis) |
| copiar/renomear/apagar perfil | — | `not implemented` | — |
| iluminação/macros por perfil | — | `not implemented` | `LEDPARAM` não tem byte de perfil |
| troca de perfil na GUI | — | `implemented, never run on hardware` | a GUI só relê; não envia `SET_PROFILE` |

**O que não temos:** gestão de perfis (duplicar, renomear, reordenar), perfil por
aplicativo/jogo, perfil automático por dispositivo.

## 7.12 Ajustes avançados

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| debounce (get/set) | `epomaker settings --get/--set debounce=N` | `implemented, never run on hardware` | `settings_cmd.rs` (frames do vendor, não de captura) |
| temporizadores de sono | `--set sleeptime=a,b,c,d` | `implemented, never run on hardware` | idem |
| auto-OS | `--set autoos=0\|1` | `implemented, never run on hardware` | idem |
| bloco KBOPTION (5 bytes) | `--set kboption=HEX` | `refused with reason` | `0x89` volta eco na HE65 V2; escrita não acontece (`settings_cmd.rs:8-16`) |
| taxa de report (0x83, gen2) | só codec | `implemented, never run on hardware` | `royuan-codec/src/config.rs` |
| Win Lock / Fn lock | só codec 睿联威 | `implemented, never run on hardware` | `ruilianwei-codec/src/settings.rs`, `fn_lock.rs` |
| rapid trigger, curso, calibração, travel test | só codec 睿联威 | `implemented, never run on hardware` | `ruilianwei-codec/src/trigger.rs` |
| SOCD, shaft, ADC, advanced key | só codec 睿联威 | `implemented, never run on hardware` | `socd.rs`, `shaft.rs`, `adc.rs`, `advanced_key.rs` |
| configuração de eixo magnético (18 modelos `magneticAxis`) | — | `not implemented` | nenhum comando; só metadado |
| ajuste em lote / "aplicar tudo" | — | `not implemented` | um frame por ajuste, por decisão |

**O que não temos:** painel de ajustes, configuração de histerese/ponto de atuação
nas HE, debounce por tecla, perfil de digitação, reinício de configuração.

## 7.13 Mouse

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| DPI get/set | só codec CH585 / OEM SDK | `implemented, never run on hardware` | `ch585-codec/src/dpi.rs`, `oemsdk-codec/src/dpi.rs` |
| taxa de polling | só codec | `implemented, never run on hardware` | `ch585-codec/src/report_rate.rs` |
| remap de botões (OEM SDK) | só codec | `implemented, never run on hardware` | `oemsdk-codec/src/buttons.rs` |
| remap de botões (CH585) | — | `not implemented` | `SET_BUTTON` só documentado |
| macros de mouse (CH585) | só codec | `implemented, never run on hardware` | `ch585-codec/src/macro_slots.rs` |
| liftoff, debounce, motion sync, ripple, line correction, sleep (Nex LITE) | só codec | `implemented, never run on hardware` | `oemsdk-codec/src/nex_lite.rs`, `tuning.rs` |
| bateria/tensão | só codec | `implemented, never run on hardware` | `oemsdk-codec/src/status.rs` |
| LED do mouse | parcial no codec; CH585 recusa | `refused with reason` | `ch585-codec/src/unsupported.rs` |
| pareamento do mouse | — | `refused with reason` | idem |
| qualquer comando de mouse na CLI/GUI/daemon | — | `not implemented` | os 13 registros de mouse não são dirigíveis por nenhum binário |

**O que não temos:** aplicativo de mouse, DPI por estágio na UI, teste de sensor,
calibração de superfície, indicador de bateria, troca de modo de conexão.

## 7.14 Acessórios

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| RGB do dongle (par único) | só codec OEM SDK | `implemented, never run on hardware` | `oemsdk-codec/src/regs.rs` |
| RGB bar / 3RGB do dongle | — | `refused with reason` | `oemsdk-codec/src/unsupported.rs` |
| LED do receptor (CH585) | — | `refused with reason` | `ch585-codec/src/unsupported.rs` (`LED_PARAM_PAYLOAD`) |
| remap de encoder/knob (VIA 0x14/0x15) | só codec | `implemented, never run on hardware` | `via-codec/src/command.rs` |
| funções do knob (volume, modo) | — | `not implemented` | só a flag `knob` no catálogo (1 modelo) |
| macro pads, numpads, switch testers | — | `not in the catalogue` | 59 registros: teclados e 4 mouses Nex |
| mouse pads, apoios, cases, keycaps, switches | — | `not in the catalogue` | idem |
| hubs, cabos, adaptadores | — | `not in the catalogue` | idem |

**O que não temos:** qualquer controle de acessório — o knob é uma flag de catálogo
sem comportamento, e não há produto de acessório no inventário.

## 7.15 Nível de aplicação

| funcionalidade | como se chega | status | evidência |
|---|---|---|---|
| CLI completa | `epomaker …` | `proven on hardware` (subconjunto) | §2 |
| GUI | `epomaker-gui` | `proven on hardware` | README da GUI; §6 |
| daemon + watch | `epomakerd`, `epomaker watch` | `implemented, never run on hardware` | transcript só em `--simulated` |
| unit systemd do daemon | `units/epomakerd.service` | `implemented, never run on hardware` | `crates/epomaker-daemon/units/epomakerd.service` |
| exportação de definição VIA | `via-export` | `implemented, never run on hardware` | `crates/via-registry/src/bin/via-export.rs` |
| formato de backup versionado + diff | `backup`, `diff` | `implemented, never run on hardware` | `crates/epomaker-backup` |
| bandeja / autostart / notificação | — | `not implemented` | nenhum código |
| i18n (o texto é PT-BR fixo) | — | `not implemented` | strings literais |
| conta/nuvem/sincronia | — | `not implemented` | — |
| plug-in para VIA/Vial | — | `not implemented` | só exporta JSON |
| empacotamento (deb/Flatpak/AppImage) | — | `not implemented` | nenhum manifesto |

**O que não temos:** bandeja, autostart, i18n, telemetria, atualização automática,
perfil por aplicativo, API estável versionada do daemon (só `version`).

---

# 8. O que está provado em hardware — e o que é só simulação

## 8.1 Prova física (a única que conta)

`proofs/gen2-he65v2-slot12-accept.json`: HE65 V2 real em `/dev/hidraw7`,
`device_kind: physical`, `simulated: false`, `result: pass`.

- `0x8F` respondeu `8f 59 0d 00 00 00 00 09` (deviceID 0x0D59).
- 64 páginas de `0x8A` leram 4096 B de keymap.
- Um frame `0a 00 0c 00 00 01 00 e8 00 00 05 00` gravou o slot 12.
- Releitura `00 00 05 00`; restore com o valor original; releitura `00 00 00 00`.
- Imagem final idêntica à inicial (4096 B), `invariant.initial_equals_final: true`,
  um único write, nenhum opcode destrutivo.

Artefatos irmãos: `gen2-he65v2-slot12-accept.keymap.bin` (captura crua),
`pre-capture.epbk`/`post-capture.epbk`/`he65v2-schema2.epbk` (captura por região,
schema 2, família `royuan-gen2`, identidade G84 HE em `3151:5030`).

## 8.2 Provas de leitura em placa (medidas citadas, sem artefato versionado)

- `0x87` (`GET_LEDPARAM`) devolve `04 02 04 08 ff ff ff` na HE65 V2
  (`crates/epomaker-cli/src/profile_cmd.rs:14-24`).
- `0x89` (KBOPTION), `0x8C` (per-key), `0x90` (Fn), `0x33/0x32/0x37` devolvem eco —
  "não suportado", não "transporte falhou" (`README.md`; `lighting_cmd.rs`;
  `proofs/he65v2-schema2.epbk` grava os motivos).
- `epomaker status 3151 5038` devolveu `00 5c 00 01 01 01 01 00 00` (92% de bateria,
  alvo teclado) e `scan` resolveu as 7 interfaces do dongle (`docs/RE-MAP.md` §3).
- Coleção de configuração: interface 2, usage page `0xFFFF`, usage 2, feature de 64 B,
  report ID 0 (descritor em `/sys/class/hidraw/hidraw8/device/report_descriptor`).

## 8.3 Virtual / simulado (não é hardware)

- `uhid-kbd`: cria `/dev/hidraw` com firmware ROYUAN falso; `epomaker-accept
  --virtual` marca `device_kind: virtual`. `verify --require-hardware` recusa.
- `uhid-vendor` e `usb-hid-gadget`: HE65 V2 falsa para observar o app do fornecedor.
- `epomaker-accept --simulate` / `EPOMAKER_SIM=1`: teclado em memória com injeção de
  falha (`DropWrite`, `CorruptWrite`, `ShortPage`, `StaleReadBack`, `ForeignOpcode`).
- `epomakerd --simulated`: transcript inteiro do README do daemon é desse modo.

## 8.4 Números da régua

`tools/ruler-snapshot.json`: score geral 0,529; implementação 0,958; conformidade
1,000; prova física 0,542. Por família, a coluna física só tem valor em
`royuan-codec` (0,976) — as outras cinco estão em 0,0. Isso resume o estado: o
protocolo está implementado e conforme em seis stacks, mas só um foi tocado.

## 8.5 Declarado como não provado

`docs/HW-SESSION.md` lista o que falta: se `0xAA` é o enquadramento desta família, se
`0x84/0x86/0x89/0x91/0x83` precisam de payload, o significado de `[7]=09 [8]=04` no
identify e se o firmware honra `light_mode > 0`.

---

# 9. Leituras que a auditoria do fornecedor deve comparar

Pontos onde a paridade é assimétrica hoje:

1. **Tela/OLED**: o vendor tem conteúdo; nós temos metadado e nenhum comando.
2. **Mouse**: 13 registros no catálogo, zero comandos em qualquer binário.
3. **Macros**: codec completo, nenhum editor e nenhuma escrita provada.
4. **Perfis**: vendor troca e gerencia; nós lemos camadas e não conseguimos nem ler o
   perfil ativo de forma conclusiva na HE65 V2.
5. **Iluminação por tecla**: vendor edita; nós capturamos a região, e a placa
   medida recusa a leitura.
6. **Pareamento/sem-fio**: vendor pareia; nós lemos status e recusamos o handshake.
7. **Firmware**: vendor atualiza; nós só lemos versão (e nem isso na CLI direta).
8. **Ajustes avançados**: vendor tem UI para trigger/SOCD/DKS; nós temos codec 睿联威
   sem transporte.
9. **Acessórios**: vendor controla dongle/barra; nós recusamos o payload.
10. **Aplicação**: vendor tem tray, i18n, conta; nós temos CLI/GUI/daemon.

---

# 10. Comandos que expomos

Lista plana, para diff automático contra a lista de funcionalidades do vendor.
Formato: `superfície: comando`.

```
epomaker: catalog [family]
epomaker: families
epomaker: discover
epomaker: protocol
epomaker: variants
epomaker: variants collisions
epomaker: variants resolve <variant> <NAME>
epomaker: scan
epomaker: identify [VID PID]
epomaker: status VID PID
epomaker: snapshot VID PID
epomaker: raw VID PID OPCODE [HEX] [--session] [--report-id N] [--settle MS]
epomaker: probe-sweep VID PID [--opcodes ...] [--plan-only] [--candidate N] [--frame HEX]
epomaker: keymap-read VID PID [--profile N] [--son N] [--gap-ms N]
epomaker: slot-write VID PID --slot N [--profile N] --value HEX4 [--restore HEX4] [--yes]
epomaker: backup VID PID --out PATH [--note TEXT] [--family F] [--plan] [--allow-partial] [--legacy-pages]
epomaker: diff PATH_A PATH_B
epomaker: restore PATH [--plan|--yes] [VID PID] [--family F] [--legacy-pages]
epomaker: apply --keymap LAYER:INDEX:VALUE [--profile N] [--backup PATH] [--plan|--yes] [VID PID] [--family F]
epomaker: profile VID PID [--set N] [--plan|--yes] [--family F]
epomaker: settings VID PID [--get] [--set debounce=N] [--set sleeptime=a,b,c,d] [--set autoos=0|1] [--set kboption=HEX] [--plan|--yes] [--family F]
epomaker: lighting VID PID [--get] [--set mode=N,speed=N,brightness=N,r=H,g=H,b=H[,flags=N][,option=N]] [--plan|--yes] [--family F]
epomaker: watch [--socket PATH] [--json] [--count N]
epomaker: regions
epomakerd: ping
epomakerd: version
epomakerd: devices.list
epomakerd: devices.probe {vid,pid}
epomakerd: backup.create {path?,note?,vid?,pid?}
epomakerd: backup.diff {a,b}
epomakerd: backup.restore {path,confirm:"yes"}
epomakerd: keymap.apply {layer,slot,value,profile?,confirm:"yes"}
epomakerd: keymap.read {layer,profile?,page_from?,page_to?}
epomakerd: lighting.read {}
epomakerd: lighting.apply {mode,speed?,brightness?,option?,flags?,color,confirm:"yes"}
epomakerd: lighting.apply.confirm
epomakerd: watch.subscribe
epomaker-accept: probe [--vid HEX --pid HEX] [--simulate] [--virtual] [--family F] [--json]
epomaker-accept: run [--yes] [--simulate] [--virtual] [--vid HEX --pid HEX] [--backup PATH] [--portable PATH] [--proof PATH] [--profile N] [--slot N] [--layer base|fn]
epomaker-accept: verify PATH [--json] [--require-hardware]
epomaker-accept: slot [--yes] [--vid HEX --pid HEX] [--slot N] [--profile N] [--proof PATH]
uhid-kbd: [--vid HEX] [--pid HEX] [--family yc500|gen2] [--name NOME] [--settle-ms N] [--deaf-after N] [--log PATH] [--force] [--describe]
uhid-vendor: [--vid HEX] [--pid HEX] [--iface N] [--listener-iface N] [--phys-host STR] [--log PATH] [--seconds N] [--no-listener]
usb-hid-gadget: [--log PATH] [--seconds N] [--udc dummy_udc.0]
via-export: --list | <model> | <vid:pid> [--out PATH]
```

Exposto apenas como biblioteca (nenhum binário alcança): todos os comandos de
`royuan-codec` fora da lista acima (macro escrita, `SLEDPARAM`, `SET_USERPIC`,
reset), todo o `via-codec`, `sonix-codec`, `ruilianwei-codec`, `ch585-codec` e
`oemsdk-codec`.

---

# 11. Áreas com nada implementado

Lista plana, no grão de área/funcionalidade, para diff automático.

```
tela/OLED: conteúdo, imagem, GIF, relógio, brilho, timeout, rotação
tela/OLED: upload de LCD/TFT exposto (o codec Sonix existe, nenhum binário o chama)
música/ritmo: entrada de áudio, detecção de batida, VU, espectro
música/ritmo: modos "music follow" (só o nome do modo existe)
sincronia de tela: captura de tela, cor média, ambi-light, multi-dispositivo
mouse: qualquer comando em CLI, GUI ou daemon para os 13 registros de mouse
mouse: remap de botões CH585, teste de sensor, calibração de superfície
acessórios: knob com comportamento, macro pads, numpads, switch testers
acessórios: mouse pads, cases, keycaps, switches, hubs, cabos
firmware: atualização/DFU, gravação e erase de flash, verificação de imagem
firmware: bootloader de OLED/TFT
macros: editor/gravador na CLI, na GUI e no daemon; apagar macro no ROYUAN
por tecla: editor de cor, mapa tecla→LED, importação de imagem, efeitos por tecla
remap: combos, tap-dance, camadas além de base/Fn, editor de layout ISO/ABNT
remap: remap de encoder/knob no ROYUAN
perfis: copiar, renomear, apagar, perfil por aplicativo, luz/macro por perfil
ajustes avançados: eixo magnético (18 modelos), histerese/ponto de atuação, debounce por tecla
ajustes avançados: aplicar tudo em lote, painel de ajustes na GUI
sem-fio: pareamento/despareamento, troca 2.4G/BT/cabo, RSSI, firmware do dongle
sem-fio: long range, LED do dongle, pareamento CH585
info de dispositivo: serial, uptime ROYUAN, saúde/ciclos de bateria, versão na GUI
aplicação: bandeja, autostart, i18n, conta/nuvem, plug-in VIA/Vial, empacotamento
aplicação: API versionada do daemon além de `version`
```

Fim.
