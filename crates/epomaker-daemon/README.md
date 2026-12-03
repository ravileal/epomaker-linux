# epomakerd — serviço local do EPOMAKER

`epomakerd` é o serviço que expõe o caminho reversível de backup/escrita do
EPOMAKER a qualquer cliente local, por **um socket Unix** e **JSON-RPC 2.0
enquadrado por linha**. Ele não é um daemon de sistema: é um processo de
primeiro plano, descartável, que não se instala em lugar nenhum. Se você o
matar, o teclado continua funcionando e o backup continua no disco.

O que ele não tem, por decisão de projeto:

* **nenhum listener de rede** — não abre TCP, UDP, nem se anuncia por mDNS;
* **nenhuma autenticação** — não há quem autenticar: o controle de acesso é o
  modo do socket (`0600`) dentro de um diretório `0700` sob `$XDG_RUNTIME_DIR`,
  ou seja, exatamente o mesmo usuário que já pode abrir `/dev/hidraw`;
* **nenhum TLS** — não há transporte remoto para proteger;
* **nenhuma interface web** — o socket *é* o transporte inteiro.

Cada método que escreve exige confirmação explícita. As escritas de keymap,
iluminação e restore exigem `confirm: "yes"` **e** um backup da placa em disco;
as escritas de configuração (`profile`, `settings`), de macro e de mouse usam um
**token** que amarra a confirmação ao plano (ver abaixo) e não exigem backup,
porque são frames de NVRAM que já releem o valor para conferir. Sem a
confirmação, o dispositivo nem é aberto.

---

## Como rodar

```console
$ cargo build -p epomaker-daemon
$ ./target/debug/epomakerd
epomakerd: escutando em /run/user/1000/epomaker/epomakerd.sock (modo real, socket 0600, sem rede; pid 41231)
epomakerd: backups em /home/ravi/.local/share/epomaker/backups
```

Modo simulado (nenhum hardware é tocado; o serviço anuncia `backend: simulated`):

```console
$ ./target/debug/epomakerd --simulated --socket /tmp/epomakerd.sock --backup-dir /tmp/backups
epomakerd: MODO SIMULADO: nenhum hardware será tocado
```

Falar com ele:

```console
$ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"ping","params":{}}' | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/epomaker/epomakerd.sock
{"id":1,"jsonrpc":"2.0","result":{"pong":true,"uptime_ms":19}}
```

### Flags e variáveis

| Flag | Variável | Default |
|---|---|---|
| `--socket PATH` | `EPOMAKERD_SOCKET` | `$XDG_RUNTIME_DIR/epomaker/epomakerd.sock` |
| `--backup-dir PATH` | `EPOMAKERD_BACKUP_DIR`, depois `EPOMAKER_BACKUP_DIR` (o da CLI) | `$XDG_DATA_HOME/epomaker/backups` |
| `--idle-timeout-ms N` | `EPOMAKERD_IDLE_TIMEOUT_MS` | `30000` |
| `--watch-interval-ms N` | `EPOMAKERD_WATCH_INTERVAL_MS` | `2000` |
| `--max-line N` | — | `1048576` |
| `--simulated` | `EPOMAKERD_SIM=1` | desligado |
| `--sim-mouse` | `EPOMAKERD_SIM_MOUSE=1` | desligado (com `--simulated`, acrescenta um mouse CH585 em `3151:5043`) |
| `--sim-write-delay-ms N` | `EPOMAKERD_SIM_WRITE_DELAY_MS` | `0` |
| `--print-socket` | — | imprime o caminho do socket e sai |

### Vida do socket

1. o diretório `$XDG_RUNTIME_DIR/epomaker/` é criado com `0700`;
2. se o socket já existe, o `.pid` irmão (`epomakerd.pid`) é lido:
   * **pid vivo** → recusa subir (`já é de outro epomakerd (pid N)`, saída 3);
   * **pid morto** (ou `.pid` ilegível) → o socket órfão é removido;
3. `bind`, `chmod 0600`, e o próprio pid vai para `epomakerd.pid` (`0600`);
4. na saída limpa, socket e pid são removidos.

Um `SIGKILL` deixa o socket para trás; a próxima subida o reclama pelo pid
morto. Não existe "matar o antigo": com o pid vivo o processo novo não sobe.

---

## Métodos

Uma requisição por linha. Resposta com `id`; a assinatura de eventos usa a
mesma conexão e manda notificações (`method: "watch.event"`).

| Método | Escreve? | Parâmetros | Devolve |
|---|---|---|---|
| `ping` | não | `{}` | `pong`, `uptime_ms` |
| `version` | não | `{}` | versão, socket, backend, `methods`, limites |
| `devices.list` | não | `{}` | catálogo do fornecedor + `attached`, `family`, `variant`, `confidence`, `addressable`, `backup_exists` |
| `devices.probe` | não | `{vid,pid}` ou `[vid,pid]` | `identify` `0x8F` direto; se não houver coleção direta, pelo relay 2.4 GHz |
| `device.state` | não | `{vid?,pid?}` | identidade, `attached`, `addressable`, backup, monitor, perfil e iluminação lidos |
| `input.test` | **não** (só lê) | `{vid,pid, duration_ms?, max_reports?, kind?}` | relatórios de entrada crus do `/dev/hidraw` (`report_id`, `bytes`, `at_ms`) |
| `screen.list` | não | `{}` | conectores DRM conectados (`id`, `width`, `height`, `primary: null`) |
| `screen.render` | não | `{width,height,pixels,format?,crop?,transport?,checksum?}` | cor média, mosaico 21×6 e frame `0x1400` em hex (64/65 bytes) |
| `system.info` | não | `{mount?,interval_ms?}` | painel de sensores (CPU, memória, disco, rede, temperatura) + frame `0x22` |
| `backup.create` | não (lê tudo) | `{path?, note?, vid?, pid?}` | `path`, `sha256`, `bytes`, `sections`, `identity` |
| `backup.diff` | não | `{a,b}` | `counts` semânticos (`slots`, `macros`, `lighting`, `identity`) + `changes` |
| `backup.restore` | **sim** | `{path, confirm:"yes"}` | `restored`, `writes`, `pages_verified`, `changes` |
| `keymap.apply` | **sim** | `{layer, slot, value, profile?, confirm:"yes"}` | `applied`, `opcodes` de escrita e de releitura, `steps` |
| `keymap.read` | não | `{layer, profile?, page_from?, page_to?}` | páginas em hex + slots decodificados |
| `lighting.read` | não | `{}` | `mode`, `speed`, `brightness`, `option`, `flags`, `rgb` |
| `lighting.apply` | **sim** | `{mode, speed?, brightness?, option?, flags?, color, confirm:"yes"}` | `applied`, `opcodes`, `lighting` |
| `profile.read` | não | `{vid?,pid?}` | `profile`, `frames` |
| `profile.apply` / `.confirm` | **sim (token)** | `{profile, confirm?, token?}` | plano em hex + `token`; confirmado: `profile`, `writes`, `read_back` |
| `settings.read` | não | `{vid?,pid?}` | `debounce`, `sleeptime`, `autoos`, `kboption`, frames, `unsupported` |
| `settings.apply` / `.confirm` | **sim (token)** | `{set:{debounce?,sleeptime?,autoos?,kboption?}, confirm?, token?}` | plano por frame; confirmado: `results` com antes/depois |
| `fn.read` | não | `{profile?, page?, os?, gap_ms?}` | 1 ou 8 páginas de `0x90`, slots decodificados, `echoed_pages` |
| `macro.list` | não | `{gap_ms?}` | slots ocupados com texto/repeat/eventos |
| `macro.read` | não | `{slot, gap_ms?}` | páginas de `0x8B`, texto, `blank` |
| `macro.apply` / `.confirm` | **sim (token)** | `{slot, text, profile?, gap_ms?, confirm?, token?}` | plano com um frame por página; confirmado: texto relido |
| `macro.delete` | **não** | `{slot, gap_ms?}` | `deleted:false`, `wire_frames:0` — não existe frame de apagar |
| `mouse.read` | não | `{vid,pid, profile?}` | 14 ajustes + frames + `unsupported` |
| `mouse.apply` / `.confirm` | **sim (token)** | `{vid,pid, set:{...}, profile?, dpi_max?, dpi_step?, confirm?, token?}` | plano frame a frame; confirmado: `results` + `state` relido |
| `watch.subscribe` | — | `{}` | primeiro `result` com `state`/`devices`; depois eventos |

`lighting.apply.confirm` é aceito como alias de `lighting.apply`, com a mesma
exigência de confirmação.

`value` aceita `"hid:04"`, `"consumer:00E9"`, `"macro:0,3"`, `"raw:0A010000"`,
oito dígitos hexadecimais crus, ou `{"kind":"hid","usage":4}`.

### Métodos de observação (somente leitura)

Os cinco métodos novos da onda de serviços não escrevem nada e não exigem
confirmação:

* `device.state` descreve uma placa (aceita `vid`/`pid`; sem eles, exige que
  haja uma só anexada). Perfil e iluminação são lidos; um opcode em eco vira
  uma entrada em `errors` em vez de derrubar o retrato.
* `input.test` abre o `/dev/hidrawN` do par USB com `O_RDONLY | O_NONBLOCK` e
  devolve até `max_reports` (1..512) relatórios numa janela de
  `duration_ms` (1..5000). `kind` aceita `any`, `keyboard` ou `mouse` e é
  conferido contra a família do catálogo. A resposta carrega
  `read_only: true`; no simulador vem `simulated: true` com zero relatórios e
  a nota de que nada foi lido.
* `screen.list` lê `/sys/class/drm` e devolve só conectores `connected`;
  `primary` é `null` porque o sysfs não diz qual é o primário.
* `screen.render` valida `width`/`height` (até 8192 px e 8.000.000 de
  pixels), `pixels` em hex (`rgba`/`rgb`/`bgra`/`bgrx`/`rgbx`), um `crop`
  opcional e o transporte (`feature` → 64 bytes, `write` → 65 bytes com
  prefixo `0x55`). Devolve cor média, mosaico 21×6 e o frame `0x1400` em hex;
  `written: false`.
* `system.info` amostra `/proc`, `statvfs` e `hwmon` pelo `epomaker-sensors`
  (`mount` e `interval_ms` até 2000 ms) e devolve o painel e o frame `0x22`.
  Métrica ausente fica em `unavailable`, nunca vira zero inventado.

### Confirmação por token

Os métodos com sufixo `.apply` (perfil, settings, macro e mouse) seguem o
desenho do `lighting.apply`, com um passo a mais: sem `confirm`, devolvem erro
`-32001` (`data.kind: "confirm-required"`) com o **plano em hex** e um
`data.token` de 16 hex. O cliente repete o **mesmo** pedido com
`"confirm":"yes"` e `"token":"<o token>"` — ou passa o token direto em
`"confirm"`. Qualquer campo diferente muda o token e a resposta é `-32010`
(`token-mismatch`): um plano não pode ser confirmado para outro valor. O token
muda a cada processo (sal do daemon), então não vale depois de reiniciar.

O `.apply.confirm` é o mesmo método: aceitar o nome explícito deixa claro no
log do cliente que ali houve confirmação. Depois de escrever, todo método relê
o valor e compara; divergência é `-32011` (`verification-failed`), não aviso.

### Sessão de escrita e dispositivo

* **uma escrita por vez**: a segunda recebe `-32004` (`busy`) na hora, com o
  dono da sessão no `data`; não existe fila silenciosa;
* o mutex é liberado no `Drop` do pedido, então um cliente que cai no meio da
  escrita não deixa o dispositivo travado;
* o handle HID é aberto **por requisição** e fechado ao voltar: em repouso
  nada fica aberto. `--idle-timeout-ms` é o teto de espera pelo dispositivo
  ficar livre antes de responder `busy`.

---

## Transcript real

Produzido rodando o binário compilado contra o simulador
(`--simulated --sim-write-delay-ms 120`), socket em
`/run/user` temporário e backups em diretório temporário. Os caminhos longos
aparecem como o serviço os devolveu.

### ping

```json
→ {"jsonrpc":"2.0","id":1,"method":"ping","params":{}}
← {"id":1,"jsonrpc":"2.0","result":{"pong":true,"uptime_ms":19}}
```

### version

```json
→ {"jsonrpc":"2.0","id":2,"method":"version","params":{}}
← {"id":2,"jsonrpc":"2.0","result":{"backend":"simulated","backup_dir":"/home/ravi/.hermes/cache/scratch/epomakerd-transcript/backups","framing":"newline-delimited","idle_timeout_ms":30000,"max_line":1048576,"methods":["ping","version","devices.list","devices.probe","backup.create","backup.diff","backup.restore","keymap.apply","keymap.read","lighting.read","lighting.apply","lighting.apply.confirm","mouse.read","mouse.apply","mouse.apply.confirm","macro.list","macro.read","macro.apply","macro.apply.confirm","macro.delete","fn.read","settings.read","settings.apply","settings.apply.confirm","profile.read","profile.apply","profile.apply.confirm"],"name":"epomakerd","protocol":"jsonrpc-2.0","socket":"/home/ravi/.hermes/cache/scratch/epomakerd-transcript/run/epomaker/epomakerd.sock","transport":"unix-socket","version":"0.1.0","watch":"watch.subscribe"}}
```

### devices.list

```json
→ {"jsonrpc":"2.0","id":3,"method":"devices.list","params":{}}
← {"id":3,"jsonrpc":"2.0","result":{"attached":1,"count":1,"devices":[{"addressable":true,"attached":true,"backup":null,"backup_exists":false,"confidence":"simulated","family":"yc500","model":"EPOMAKER HE108 (simulado)","product_id":20545,"scope":"yc500","usb":"3151:5041","variant":"royuan-yc500","vendor_id":12625}]}}
```

### devices.probe

```json
→ {"jsonrpc":"2.0","id":4,"method":"devices.probe","params":{"vid":12625,"pid":20545}}
← {"id":4,"jsonrpc":"2.0","result":{"detail":"identify respondido pelo simulador","ok":true,"opcode":"0x8f","product_id":20545,"reply":"8f 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00","transport":"direct","usb":"3151:5041","vendor_id":12625}}
```

### backup.create

```json
→ {"jsonrpc":"2.0","id":5,"method":"backup.create","params":{}}
← {"id":5,"jsonrpc":"2.0","result":{"bytes":51901,"identity":{"family":"yc500","model":"EPOMAKER HE108 (simulado)","product_id":20545,"usb":"3151:5041","variant":"royuan-yc500","vendor_id":12625},"path":"/home/ravi/.hermes/cache/scratch/epomakerd-transcript/backups/3151-5041.epbk","sections":{"identity":1,"keymap":16,"lighting":1,"macros":0,"profiles":8,"slots_set":2016,"slots_stored":2048},"sha256":"c6a3cd0ce5b2ed23097b46ffa46afa1faa121b0066ffdf317aaaf09f731e25e3"}}
```

### keymap.read

```json
→ {"jsonrpc":"2.0","id":7,"method":"keymap.read","params":{"layer":"base","profile":0,"page_from":0,"page_to":0}}
← {"id":7,"jsonrpc":"2.0","result":{"family":"yc500","layer":"base","page_from":0,"page_to":0,"pages":[{"bytes":"00 00 04 00 00 00 05 00 00 00 06 00 00 00 07 00 00 00 08 00 00 00 09 00 00 00 0a 00 00 00 0b 00 00 00 0c 00 00 00 0d 00 00 00 0e 00 00 00 0f 00 00 00 10 00 00 00 11 00","layer":"base","length":56,"page":0,"profile":0,"slots":[{"bytes":"00 00 04 00","slot":0},{"bytes":"00 00 05 00","slot":1},{"bytes":"00 00 06 00","slot":2},{"bytes":"00 00 07 00","slot":3},{"bytes":"00 00 08 00","slot":4},{"bytes":"00 00 09 00","slot":5},{"bytes":"00 00 0a 00","slot":6},{"bytes":"00 00 0b 00","slot":7},{"bytes":"00 00 0c 00","slot":8},{"bytes":"00 00 0d 00","slot":9},{"bytes":"00 00 0e 00","slot":10},{"bytes":"00 00 0f 00","slot":11},{"bytes":"00 00 10 00","slot":12},{"bytes":"00 00 11 00","slot":13}]}],"profile":0,"usb":"3151:5041"}}
```

### keymap.apply — sem `confirm`

```json
→ {"jsonrpc":"2.0","id":8,"method":"keymap.apply","params":{"layer":"base","slot":12,"value":"hid:66"}}
← {"error":{"code":-32001,"data":{"kind":"confirm-required","plan":{"lighting":false,"opcodes":{"verify":["0x89"],"write":["0x13"]},"slots":1,"steps":[{"bytes":"00 00 66 00","kind":"slot","layer":"base","profile":0,"slot":12,"write_opcode":"0x13"}],"writes":1}},"message":"keymap.apply escreve no teclado e exige confirm: \"yes\"; nada foi escrito"},"id":8,"jsonrpc":"2.0"}
```

### keymap.apply — com `confirm: "yes"`

```json
→ {"jsonrpc":"2.0","id":9,"method":"keymap.apply","params":{"layer":"base","slot":12,"value":"hid:66","confirm":"yes"}}
← {"id":9,"jsonrpc":"2.0","result":{"applied":true,"backup":"/home/ravi/.hermes/cache/scratch/epomakerd-transcript/backups/3151-5041.epbk","layer":"base","opcodes":{"verify":["0x89"],"write":["0x13"]},"pages_verified":1,"profile":0,"slot":12,"steps":[{"bytes":"00 00 66 00","kind":"slot","layer":"base","profile":0,"slot":12,"write_opcode":"0x13"}],"usb":"3151:5041","value":"00 00 66 00","writes":1}}
```

### lighting.read

```json
→ {"jsonrpc":"2.0","id":10,"method":"lighting.read","params":{}}
← {"id":10,"jsonrpc":"2.0","result":{"brightness":180,"color":"204080","flags":7,"mode":2,"option":0,"rgb":[32,64,128],"speed":1}}
```

### lighting.apply

```json
→ {"jsonrpc":"2.0","id":11,"method":"lighting.apply","params":{"mode":4,"speed":2,"brightness":200,"color":"ff0000"}}
← {"error":{"code":-32001,"data":{"kind":"confirm-required","plan":{"lighting":true,"opcodes":{"verify":["0x87"],"write":["0x07"]},"slots":0,"steps":[{"brightness":200,"color":"ff0000","kind":"lighting","mode":4,"speed":2,"write_opcode":"0x07"}],"writes":1}},"message":"lighting.apply escreve no teclado e exige confirm: \"yes\"; nada foi escrito"},"id":11,"jsonrpc":"2.0"}
→ {"jsonrpc":"2.0","id":12,"method":"lighting.apply","params":{"mode":4,"speed":2,"brightness":200,"color":"ff0000","confirm":"yes"}}
← {"id":12,"jsonrpc":"2.0","result":{"applied":true,"backup":"/home/ravi/.hermes/cache/scratch/epomakerd-transcript/backups/3151-5041.epbk","lighting":{"brightness":200,"color":"ff0000","flags":7,"mode":4,"option":0,"rgb":[255,0,0],"speed":2},"opcodes":{"verify":["0x87"],"write":["0x07"]},"pages_verified":0,"usb":"3151:5041","writes":1}}
```

### mouse.apply — plano sem escrita e confirmação

Sessão real contra o simulador com mouse CH585 (`--simulated --sim-mouse`).
O plano devolve o frame em hex e o token; o confirm repete os mesmos campos.

```json
→ {"jsonrpc":"2.0","id":2,"method":"mouse.apply","params":{"vid":12625,"pid":20547,"set":{"debounce":7}}}
← {"error":{"code":-32001,"data":{"confirm":"yes","kind":"confirm-required","plan":{"dpi_profile":0,"dpi_range":{"max":12000,"min":50,"step":50},"kind":"mouse","opcodes":{"verify":["0x84"],"write":["0x04"]},"steps":[{"command":"SET_DEBOUNCE","frame":"04 07 00 00 00 00 00 f4","get_command":"GET_DEBOUNCE","get_frame":"84 00 00 00 00 00 00 7b","setting":"debounce=7","write_opcode":"0x04"}],"writes":1},"token":"72c9122afad59ef5"},"message":"mouse.apply escreve na placa e exige confirmação; nada foi escrito. Repita com confirm: \"yes\" e token: \"72c9122afad59ef5\""},"id":2,"jsonrpc":"2.0"}
→ {"jsonrpc":"2.0","id":3,"method":"mouse.apply.confirm","params":{"vid":12625,"pid":20547,"set":{"debounce":7},"confirm":"yes","token":"72c9122afad59ef5"}}
← {"id":3,"jsonrpc":"2.0","result":{"applied":true,"dpi_profile":0,"plan":{"dpi_profile":0,"dpi_range":{"max":12000,"min":50,"step":50},"kind":"mouse","opcodes":{"verify":["0x84"],"write":["0x04"]},"steps":[{"command":"SET_DEBOUNCE","frame":"04 07 00 00 00 00 00 f4","get_command":"GET_DEBOUNCE","get_frame":"84 00 00 00 00 00 00 7b","setting":"debounce=7","write_opcode":"0x04"}],"writes":1},"results":[{"after":7,"before":4,"command":"SET_DEBOUNCE","frame":"04 07 00 00 00 00 00 f4","setting":"debounce=7","verified":true}],"state":{"frames":{"GET_ANGLE_TUNE":"98 00 00 00 00 00 00 67","GET_DEBOUNCE":"84 00 00 00 00 00 00 7b","GET_DOWNCOUNT":"8b 00 00 00 00 00 00 74","GET_FPS_20000":"95 00 00 00 00 00 00 6a","GET_KEY_RESPONSE":"8c 00 00 00 00 00 00 73","GET_LIFT_CUTOFF":"91 00 00 00 00 00 00 6e","GET_LINE_CORRECTION":"92 00 00 00 00 00 00 6d","GET_MOTION_SYNC":"94 00 00 00 00 00 00 6b","GET_POLLING_RATE":"88 00 00 00 00 00 00 77","GET_RECEIVER_LED":"99 00 00 00 00 00 00 66","GET_RIPPLE_CONTROL":"93 00 00 00 00 00 00 6c","GET_SENSOR_DPI":"90 00 00 00 00 00 00 6f","GET_WHEEL_RELEASE_TIME":"85 00 00 00 00 00 00 7a"},"profile":1,"unsupported":{},"values":{"always_fire_s":60,"angle_tune":-5,"debounce_ms":7,"dpi":{"count":3,"current":0,"stages":[{"current":true,"dpi":800,"index":0,"rgb":"00 00 00","x":800,"y":800},{"current":false,"dpi":1600,"index":1,"rgb":"01 00 00","x":1600,"y":1600},{"current":false,"dpi":3200,"index":2,"rgb":"02 00 00","x":3200,"y":3200}]},"key_response":"extreme","kill_mode":true,"lift_off":1,"line_correction":true,"motion_sync":true,"polling_hz":1000,"profile":1,"receiver_led":{"brightness":3,"enabled":true,"mode":1,"option":0,"rgb":"ff 80 00","speed":2},"ripple":true,"wheel_release_ms":120}},"usb":"3151:5043","writes":1}}
```

### backup.diff

Dois arquivos: o "antes" (backup convencional) e o "depois", capturado após o
`keymap.apply` e o `lighting.apply`.

```json
→ {"jsonrpc":"2.0","id":14,"method":"backup.diff","params":{"a":".../depois.epbk","b":".../3151-5041.epbk"}}
← {"id":14,"jsonrpc":"2.0","result":{"a":".../depois.epbk","b":".../3151-5041.epbk","changes":[{"change":{"from":"00006600","index":12,"kind":"slot","layer":"base","profile":0,"to":"00001000"},"describe":"perfil 0 base slot 12: 00006600 (hid 0x66) -> 00001000 (hid 0x10)"},{"change":{"effect":0,"from":{"active":true,"effect":0,"profile":0,"state":{"brightness":200,"color":[255,0,0],"flags":7,"mode":4,"option":0,"speed":2}},"kind":"lighting","profile":0,"to":{"active":true,"effect":0,"profile":0,"state":{"brightness":180,"color":[32,64,128],"flags":7,"mode":2,"option":0,"speed":1}}},"describe":"iluminação perfil 0 efeito 0: modo 4 velocidade 2 brilho 200 (ativo) -> modo 2 velocidade 1 brilho 180 (ativo)"}],"counts":{"firmware":false,"identity":false,"lighting":1,"macros":0,"slots":1,"total":2},"variant":"royuan-yc500"}}
```

### backup.restore — sem `confirm` e com `confirm`

```json
→ {"jsonrpc":"2.0","id":15,"method":"backup.restore","params":{"path":".../3151-5041.epbk"}}
← {"error":{"code":-32001,"data":{"kind":"confirm-required","plan":{"lighting":true,"opcodes":{"verify":["0x89","0x87"],"write":["0x13","0x07"]},"slots":1,"steps":[{"bytes":"00 00 10 00","kind":"slot","layer":"base","profile":0,"slot":12,"write_opcode":"0x13"},{"brightness":180,"color":"204080","kind":"lighting","mode":2,"speed":1,"write_opcode":"0x07"}],"writes":2}},"message":"backup.restore escreve no teclado e exige confirm: \"yes\"; nada foi escrito"},"id":15,"jsonrpc":"2.0"}
→ {"jsonrpc":"2.0","id":16,"method":"backup.restore","params":{"path":".../3151-5041.epbk","confirm":"yes"}}
← {"id":16,"jsonrpc":"2.0","result":{"changes":{"lighting":1,"slots":1,"total":2},"lighting":true,"pages_verified":1,"path":".../3151-5041.epbk","plan":{"lighting":true,"opcodes":{"verify":["0x89","0x87"],"write":["0x13","0x07"]},"slots":1,"steps":[{"bytes":"00 00 10 00","kind":"slot","layer":"base","profile":0,"slot":12,"write_opcode":"0x13"},{"brightness":180,"color":"204080","kind":"lighting","mode":2,"speed":1,"write_opcode":"0x07"}],"writes":2},"restored":true,"sha256":"c6a3cd0ce5b2ed23097b46ffa46afa1faa121b0066ffdf317aaaf09f731e25e3","slots":1,"writes":2}}
```

### watch.subscribe — primeiro `result` e depois eventos

```json
→ {"jsonrpc":"2.0","id":1,"method":"watch.subscribe","params":{}}
← {"id":1,"jsonrpc":"2.0","result":{"devices":[{"family":"yc500","model":"EPOMAKER HE108 (simulado)","usb":"3151:5041"}],"events":["device-added","device-removed","backup-created","write-applied"],"subscribed":true,"watch":"watch.subscribe"}}
← {"jsonrpc":"2.0","method":"watch.event","params":{"data":{"path":".../3151-5041.epbk","sha256":"c6a3cd0ce5b2ed23097b46ffa46afa1faa121b0066ffdf317aaaf09f731e25e3","usb":"3151:5041"},"event":"backup-created"}}
← {"jsonrpc":"2.0","method":"watch.event","params":{"data":{"method":"keymap.apply","usb":"3151:5041","writes":1},"event":"write-applied"}}
← {"jsonrpc":"2.0","method":"watch.event","params":{"data":{"method":"lighting.apply","usb":"3151:5041","writes":1},"event":"write-applied"}}
```

`device-added`/`device-removed` vêm da sonda periódica de HID
(`--watch-interval-ms`); `device-state` traz o snapshot recontado sempre que a
lista muda ou uma escrita é aplicada; `backup-created` e `write-applied` vêm dos
métodos; `error` carrega `method`, `usb`, `code`, `kind` e `message` de uma
escrita recusada (token inválido, dispositivo, conferência).

### Recusas e erros de protocolo

```json
→ {isto nao e json
← {"error":{"code":-32700,"message":"JSON inválido: key must be a string at line 1 column 2"},"id":null,"jsonrpc":"2.0"}

→ {"jsonrpc":"2.0","id":17,"method":"keymap.apply","params":{"layer":"base","slot":2,"value":"hid:05","confirm":"yes"}}
← {"error":{"code":-32004,"data":{"holder":"3151:5041","kind":"busy"},"message":"outra escrita está em andamento (3151:5041); tente de novo"},"id":17,"jsonrpc":"2.0"}

→ {"jsonrpc":"2.0","id":1,"method":"ping","params":{"padding":"xxxx… (5001 bytes)"}}
← {"error":{"code":-32008,"data":{"kind":"line-too-long","limit":4096},"message":"linha maior que 4096 bytes; a conexão foi encerrada"},"id":null,"jsonrpc":"2.0"}

→ {"jsonrpc":"2.0","id":1,"method":"backup.restore","params":{"path":".../3151-5041.epbk","confirm":"yes"}}
← {"error":{"code":-32003,"data":{"expected":"3151:5043 EPOMAKER HE108 (simulado) [royuan-yc500]","fields":"product_id","found":"3151:5041 EPOMAKER HE108 (simulado) [royuan-yc500]","kind":"identity-mismatch"},"message":"o backup é de 3151:5041 … e a placa conectada é 3151:5043 …; campos: product_id"},"id":1,"jsonrpc":"2.0"}
```

### Códigos de erro

| Código | Significado |
|---|---|
| `-32700` | linha não é JSON |
| `-32600` | objeto sem `method`, ou `jsonrpc` diferente de `"2.0"` |
| `-32601` | método desconhecido |
| `-32602` | parâmetro ausente/fora de faixa |
| `-32603` | falha interna do serviço |
| `-32001` | escrita sem `confirm: "yes"` (`data.plan` traz o que seria enviado) |
| `-32002` | escrita sem backup em disco desta placa (`data.path`) |
| `-32003` | backup de outra placa (`data.expected`/`data.found`/`data.fields`) |
| `-32004` | outra escrita em andamento (`data.holder`) |
| `-32005` | erro do dispositivo (abertura, frame, divergência) |
| `-32006` | disco (backup ilegível, gravação falhou) |
| `-32007` | placa não anexada / não está no catálogo |
| `-32008` | linha maior que `--max-line`; a conexão é encerrada |
| `-32009` | placa sem caminho de escrita ROYUAN |
| `-32010` | token de confirmação inválido (`data.kind: "token-mismatch"`); nada foi escrito |
| `-32011` | leitura de volta diverge do escrito (`data.kind: "verification-failed"`); nada foi reenviado |

---

## Segurança

* **Transporte**: socket Unix em `$XDG_RUNTIME_DIR/epomaker/epomakerd.sock`,
  modo `0600`, dentro de diretório `0700`. Fora do `$XDG_RUNTIME_DIR` (por
  exemplo com `--socket /tmp/...`) o modo continua `0600`, mas o diretório é
  seu: o serviço não relaxa permissão para "facilitar".
* **Sem rede**: o binário não abre socket de rede em nenhum caminho. A unidade
  systemd abaixo reforça isso com `RestrictAddressFamilies=AF_UNIX`.
* **Sem autenticação, por construção**: quem consegue conectar já é o dono do
  `$XDG_RUNTIME_DIR` e já pode abrir `/dev/hidraw` — autenticação aqui seria
  teatro. O limite de confiança é a conta Unix.
* **Escrita é explícita**: `confirm: "yes"` é literal (nem `"true"` passa) e
  backup em disco é obrigatório antes de qualquer frame. Toda escrita passa
  pela invariante do `epomaker-ops`: captura do estado atual em disco,
  `SET_*`, releitura de cada página tocada, e volta ao backup se a leitura
  discordar.
* **Nada se instala**: sem `install`, sem `enable`, sem cron, sem arquivo em
  `~/.config`. A unidade abaixo é opt-in e copiada à mão.
* **Recursos limitados**: linha máxima (`--max-line`), uma escrita por vez,
  handle HID aberto só durante o pedido, e assinantes mortos são podados no
  próximo evento.

---

## Unidade systemd de usuário (opt-in)

A unidade é um arquivo real da crate:
[`units/epomakerd.service`](units/epomakerd.service). Nada a instala sozinho —
copiar/linkar e habilitar é decisão sua.

Passo a passo, com as prévias antes de qualquer mudança:

```console
# 1) o binário precisa estar no PATH da unidade (/usr/local/bin/epomakerd)
$ cargo build --release -p epomaker-daemon
$ install -Dvm755 target/release/epomakerd ~/.local/bin/epomakerd   # instala

# 2) confira a unidade antes de ativá-la (não muda nada)
$ systemd-analyze verify crates/epomaker-daemon/units/epomakerd.service

# 3) prévia do que será copiado, depois copie para o diretório de usuário
$ install -Dvn644 crates/epomaker-daemon/units/epomakerd.service ~/.config/systemd/user/epomakerd.service
$ install -Dv644  crates/epomaker-daemon/units/epomakerd.service ~/.config/systemd/user/epomakerd.service

# 4) habilite e veja o estado
$ systemctl --user daemon-reload
$ systemctl --user enable --now epomakerd.service
$ systemctl --user status epomakerd.service
```

`ExecStart` aponta para `/usr/local/bin/epomakerd` na unidade; se você instalou
em `~/.local/bin`, troque o caminho na cópia (ou use o binário do
`cargo install --path crates/epomaker-daemon`). O `Documentation=` da unidade
aponta para este README no checkout do repositório.

Sem a unidade, o processo é o que sempre foi: primeiro plano, `Ctrl-C` e
acabou. `Restart=on-failure` reinicia porque o socket órfão é reclamado pelo
pid morto — é o mesmo caminho testado em `reclaims_a_stale_socket_whose_pid_is_dead`.

O consumidor do fluxo de eventos também é real, não só teste: com o serviço no
ar,

```console
$ epomaker watch                       # snapshot + eventos até Ctrl-C
$ epomaker watch --json --count 5      # cinco eventos crus e sai
```


---

## Testes

```console
$ cargo test -p epomaker-daemon
```

Os testes de integração sobem o binário real com o backend simulado — nenhum
teste abre `/dev/hidraw`. Cobrem, por método, o caminho feliz e as recusas:

* `ping`, `version`, `devices.list`, `devices.probe` (identify direto);
* `device.state` (teclado com perfil/iluminação e mouse sem caminho de escrita);
* `input.test` (simulado honesto, tipo trocado recusado, limites de janela);
* `screen.list` (conectores DRM) e `screen.render` (cor média, mosaico,
  frame `0x1400` de 64/65 bytes e as recusas de 0, máximo+1, buffer errado e
  recorte fora da imagem);
* `system.info` (painel e frame `0x22`, mount inexistente e janela acima do teto);
* `backup.create` (sha256, contagens por seção, arquivo versionado em disco);
* `backup.diff` (contagens semânticas de slot e iluminação);
* `backup.restore` (sem `confirm`, identidade de outra placa, volta ao backup,
  repetir no alvo não escreve nada);
* `keymap.apply` (sem `confirm`, sem backup, `confirm` errado, sucesso com
  opcodes e leitura de volta, idempotência, camada Fn, slot não endereçável);
* `keymap.read` (faixa de páginas, faixa inválida);
* `lighting.read` / `lighting.apply` (recusa e aplicação);
* `profile.read`/`profile.apply` (plano, token, troca e leitura de volta);
* `settings.read`/`settings.apply` (debounce/autoos, cada frame com antes/depois);
* `fn.read` (página única e as oito páginas de `0x90`, slots decodificados);
* `macro.list`/`macro.read`/`macro.apply` (texto do codec, páginas e releitura) e
  `macro.delete` honesto (sem frame de apagar);
* `mouse.read` (14 ajustes) e `mouse.apply`/`confirm` (plano sem escrita, token
  inválido recusado `-32010`, confirmação com leitura de volta);
* socket `0600` dentro de diretório `0700`;
* duas escritas concorrentes → `busy`; cliente que cai no meio não trava;
* JSON quebrado, método desconhecido, linha acima do limite;
* `watch.subscribe` com `device-state`, `write-applied` e `error` na mesma conexão;
* uma placa gen2 (`EPOMAKERD_SIM_VARIANT=gen2`): opcode `0x0a`, 10 páginas,
  última página com 8 bytes;
* socket com daemon vivo (recusa) e socket órfão de pid morto (reclama).

## Limites conhecidos

* Só as famílias ROYUAN yc500/gen2 têm caminho de escrita de keymap; o catálogo
  lista as outras com `addressable: false` em vez de fingir suporte. Os métodos
  `mouse.*` são o caminho do CH585 e não usam keymap/backup.
* As escritas de `profile`, `settings`, `macro` e `mouse` são frames de NVRAM,
  não de keymap: exigem token e releitura, mas não um backup em disco (o backup
  versionado não carrega o bloco de configuração nem o bloco de macros).
* `macro.delete` não apaga a flash: o vendor não tem frame de apagar, então o
  método relê o slot e diz `deleted:false`/`wire_frames:0`. O slot só sai da
  placa quando outra macro for gravada por cima.
* O mouse é o CH585 (`ch585-codec`); um par USB de teclado é recusado com
  `-32009` em vez de receber frames de outro protocolo.
* Um valor **0** lido de volta tem os mesmos bytes do pedido na hidraw; a CLI e
  o daemon tratam isso como eco (não suportado/indeterminado), porque não há
  como distinguir "valor 0" de "comando não entendido". A escrita não é
  reenviada nesse caso.
* Macros, RGB por tecla, imagens de TFT e eixos magnéticos não entram no
  backup (o formato versionado reserva a seção `macros`, mas o protocolo
  ROYUAN deste caminho não a escreve).
* `restore` escreve por plano (diff contra o estado atual), não em bloco: é
  mais lento e é o que garante que a região tocada volte ao backup.
* Não há histórico de backups: `backup.create` grava onde você mandar (ou no
  caminho convencional da placa) e sobrescreve.
