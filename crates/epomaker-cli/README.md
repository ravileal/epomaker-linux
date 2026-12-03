# `epomaker` — uso do caminho de escrita (PT-BR)

O binário `epomaker` continua read-only por padrão. Os quatro comandos abaixo
formam o caminho **reversível**: capturam o estado inteiro antes de qualquer
frame, imprimem o plano primeiro e só escrevem quando o chamador passa
`--yes`. Sem a flag, todo comando roda em modo `--plan`, mostra os opcodes
exatos que enviaria e sai com sucesso sem tocar no teclado.

Backup, diff e plano não escrevem no teclado. `restore` e `apply` exigem um
arquivo de backup em disco para a placa conectada; `restore` também recusa um
arquivo cuja identidade (VID/PID/família) não seja a da placa.

## 1. Capturar o estado antes de mexer

```bash
epomaker backup 3151 5038 --out ~/backups/he108-antes.epbk
```

Grava o arquivo pedido e uma cópia no diretório convencional
(`~/.local/share/epomaker/backups/3151-5038.epbk`, ou
`$EPOMAKER_BACKUP_DIR`), imprime o caminho e um resumo por região.

As quatro famílias usam o modelo de regiões: `identity`, `keymap_layers`,
`lighting`, `macros`, `per_key_lighting` e `settings`. Numa placa ROYUAN isso
significa que a **cor por tecla** (camada custom de 126 teclas × 3 bytes = 378,
lida em sete páginas de `LOAD_CUSTOM_LAYER` 0x8C) entra no backup — o caminho
de páginas antigo não a capturava.

A primeira linha diz qual caminho rodou:

```text
caminho: região (ROYUAN gen2 — per_key_lighting incluída no arquivo)
```

O caminho antigo continua existindo como fallback explícito, para comparar ou
quando o transporte por região falhar:

```bash
epomaker backup 3151 5038 --legacy-pages --out ~/backups/legado.epbk
# caminho: página ROYUAN (legado — sem per_key_lighting)
```

(`EPOMAKER_LEGACY_PAGES=1` faz o mesmo sem a flag.)

## 2. Ver o que mudou entre dois backups

```bash
epomaker diff ~/backups/he108-antes.epbk ~/backups/he108-depois.epbk
```

Aceita os dois formatos (região e selado) e detecta pelo conteúdo. Compara
região a região, incluindo `per_key_lighting`, e fecha com as contagens.

## 3. Restaurar um backup — plano primeiro

```bash
epomaker restore ~/backups/he108-antes.epbk --plan
```

Imprime cada região, o estado (suportada/não suportada com motivo) e os
opcodes de leitura e escrita que serão usados. Nada é enviado.

Para aplicar de verdade, com a invariante completa (backup de segurança em
disco → escrita → releitura de cada região → volta ao backup em divergência):

```bash
epomaker restore ~/backups/he108-antes.epbk --yes
```

## 4. Remapear uma tecla — plano primeiro

```bash
epomaker apply --keymap base:12:hid:04 --plan
```

`CAMADA` é `base` ou `fn`; `INDICE` vai de 0 a 127 (slot dentro da camada);
`VALOR` aceita `hid:04`, `consumer:00E9`, `macro:1,3` ou `raw:0A010000`.
Opções: `--profile 0..7` (padrão 0, só ROYUAN) e `--backup PATH` (padrão: o
arquivo convencional da placa). O plano mostra a região tocada e o opcode de
escrita; no ROYUAN a edição cai em `keymap_layers` no offset
perfil → camada → slot.

```bash
epomaker apply --keymap fn:3:consumer:00E9 --plan
epomaker apply --keymap base:12:hid:04 --yes
```

`apply` recusa quando não existe backup em disco para a placa, e a recusa
acontece antes de qualquer frame.

## 5. Consumir o fluxo de eventos do daemon

```bash
epomaker watch                          # snapshot + eventos até Ctrl-C
epomaker watch --json --count 5         # cinco notificações cruas e sai
epomaker watch --socket /caminho.sock   # socket explícito
```

`watch` conecta no `epomakerd` (`$XDG_RUNTIME_DIR/epomaker/epomakerd.sock` por
padrão), manda `watch.subscribe` e imprime o snapshot inicial e cada
`watch.event` (`device-added`, `device-removed`, `backup-created`,
`write-applied`). É o consumidor do fluxo fora dos testes; a unidade systemd
do daemon é `crates/epomaker-daemon/units/epomakerd.service`.

## 6. Sondar GETs sem escrever

```bash
epomaker probe-sweep 3151 502b --plan-only     # só o plano, sem abrir HID
epomaker probe-sweep 3151 502b                 # gen2 detectado: plano do codec
epomaker probe-sweep 3151 5038 --family gen2   # par ambíguo: família explícita
```

O plano vem do `read_plan` do `royuan-codec` quando a placa é gen2 (opcodes e
ordem por comando, página a página na matriz), das regiões da família nas
outras, e da lista fixa do catálogo quando a família não é conhecida
(`--catalogue` força esse último). A allowlist de leitura continua sendo o
filtro final: opcode fora dela nunca é enviado (saída 2), e opcodes que o
plano cita mas a allowlist recusa aparecem listados como "não serão enviados".
Timeout aborta na hora; `--stop-on-deaf` também aborta no eco do próprio frame.

## 7. Eixo magnético por tecla (`magnetic`)

O bloco de ponto de acionamento da HE65 V2 vive em `0xE5` (leitura, 64 bytes
por página) e `0x65` (escrita, 56 bytes de payload por página). A CLI lê o
bloco, decodifica em milímetros pelo `royuan-codec` e escreve **só as páginas
que mudam**:

```bash
epomaker magnetic read 3151 5030 --family gen2 --key 12
# bloco magnético: 128 teclas, precisão 0.01mm (1 count = 0.010 mm, ×100)
# tecla     travel       lift   rt-press    rt-lift    dynamic
#    12       1.00       1.20          —          —          —

epomaker magnetic plan 3151 5030 --family gen2 --key 12 --travel 1.50mm --lift 1.30mm
# campo            antes    depois      wire
# travel         1.00 mm   1.50 mm      100 -> 150
# lift           1.20 mm   1.30 mm      120 -> 130
# frames 0x65: 2 página(s) a enviar de 10 que o campo usa (sub 0: 1) (sub 1: 1)
#   65 00 01 00 00 00 00 99 | 64 00 ... 96 00 ...
```

`plan` não abre HID: a base é o backup magnético em disco (`--backup` ou
`<backup_dir>/<vid>-<pid>.magnetic.epbk`) e, sem arquivo, todas as teclas
começam sem valor, como o fornecedor grava o que não tem valor. Um valor fora
de `0.10..=4.00 mm` é recusado com a mensagem do codec.

`set` é a escrita, e exige `--yes` (sem ele, plano e saída 2). Antes do
primeiro frame ele captura o bloco inteiro e grava o backup da região
`magnetic` — captura que falha aborta sem frame. Depois envia as páginas que
mudam com o ritmo do fornecedor (10 ms antes, 5 ms entre páginas, 100 ms
depois), relê e compara tecla a tecla: `aplicado`, `divergente` (campo,
esperado e lido) ou `timeout`.

```bash
epomaker magnetic set 3151 5030 --family gen2 --key 12 --travel 1.50mm --yes
epomaker magnetic restore --backup ~/.local/share/epomaker/backups/3151-5030.magnetic.epbk --yes
```

`restore` reusa a máquina de restore por região, restrita a `magnetic`, e
reporta `Restored` / `FillerNormalized` / `Unverifiable` / `Skipped`. Uma placa
sem `rapid_trigger`/`magnetic_axis` no catálogo, ou que não fala gen2, é
recusada antes de qualquer frame.

## Regras que o código garante

- Sem `--yes`, o contador de escritas do dispositivo fica em zero; o teste
  `apply_sem_yes_nao_escreve_nada` prova isso contra o simulador.
- O plano é montado a partir da tabela resolvida em `protocol-variants`; uma
  resolução ambígua é erro de abertura, não um palpite.
- `restore` confere a identidade do arquivo contra a placa antes de ler
  qualquer região.
- Toda escrita real grava o estado anterior em
  `3151-5038.pre-write.ops.json` e usa a invariante de `epomaker-ops`
  (escrita → releitura → volta ao backup em divergência).
- O backend ROYUAN por região fala o fio com `royuan-codec` (checksum
  `0xFF - sum`, cabeçalho v1/v2 da camada custom) atrás de `FrameIo`, então
  cada frame é verificável com um firmware falso — nenhum teste abre
  `/dev/hidraw`.
