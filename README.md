# epomaker-linux

Linux tooling for EPOMAKER keyboards and mice, derived from the vendor's own
software — not from a single model's quirks.

Cada afirmação sobre o protocolo está ancorada em arquivo e linha do software do
fornecedor ou em medição de placa real; o mapa completo fica em
[`docs/RE-MAP.md`](docs/RE-MAP.md).

## Instalar e usar

Build e instalação em `/usr/local` (binários, regra udev, manual e completions),
com `--prefix` para outro lugar e `--uninstall` para remover:

```bash
./packaging/install.sh                  # /usr/local
./packaging/install.sh --prefix "$HOME/.local"
sudo ./packaging/install.sh --uninstall
```

O guia completo (dependências por distro, permissões, primeiro uso e
solução de problemas) está em [`docs/INSTALL.md`](docs/INSTALL.md). Só compilar:

```bash
CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release
./target/release/epomaker discover          # casa os HID conectados com o catálogo
./target/release/epomaker identify VID PID  # 0x8F direto, com fallback de relay
./target/release/epomaker snapshot VID PID  # todos os GET nomeados (recusa eco)
./target/release/epomaker regions           # matriz região × família
```

Leitura é o padrão. Escrita existe, é reversível e **nunca** acontece sem `--yes`:

```bash
epomaker backup 3151 5030 --out ~/teclado.json     # regiões, inclui cor por tecla
epomaker apply --keymap base:12:hid:0A --yes       # um slot, com read-back
epomaker restore ~/teclado.json --yes              # volta ao estado do arquivo
```

Sem `--yes`, todo comando de escrita imprime o plano — quais regiões, quais
opcodes, quantos bytes — e sai com sucesso sem abrir o dispositivo para escrita.

O caminho medido numa placa real (HE65 V2) é mais estreito e mais explícito:

```bash
epomaker keymap-read 3151 5030 --profile 0 --son 0   # 8 páginas de 64 B, uma sessão
epomaker slot-write 3151 5030 --slot 12 --value 00000500 --yes --restore 00000000
```

`keymap-read` lê as oito páginas do keymap no mesmo handle aberto, com pausa entre
elas; `slot-write` manda **um** frame de slot, espera 100 ms, relê a página e
compara — e recusa se o valor não chegou ao firmware.

## As quatro regras do gen2 (medidas na HE65 V2, `3151:5030`)

Valem para a família gen2 (RoyuanGen2). São regras de segurança, não preferências:
cada uma foi descoberta quebrando a placa.

1. **Leitura é `8a <perfil> ff <página> <son> 00 00 <ck>`.** O byte 4 é o `son`
   (sub-perfil magnético, `0..3`), **não** o tamanho do payload. Mandar o
   comprimento ali deixa a placa surda até o replug. São 8 páginas de 64 bytes por
   perfil/son, e o `0xFF` do byte 2 é constante (`crates/epomaker-cli/src/kmread.rs:17`).
2. **Escrita é um frame só: `0a <perfil> <slot> 00 00 01 00 <ck>`, com o valor em
   `8..12`.** O byte 5 (`01`) é o commit para a flash. A placa **não responde**
   escrita: espere 10 ms antes de enviar, não leia resposta, e só releia depois de
   100 ms (`crates/epomaker-cli/src/slotwrite.rs:21`, `crates/epomaker-hw/src/keyboard.rs:248`).
   Quem espera resposta de `0x0A` trava o endpoint.
3. **`0x01` é reset de fábrica (`FEA_CMD_SET_RESERT`) e não abre sessão.** Não
   existe frame de sessão nesta família; o único frame de 64 bytes que se parece
   com um é o reset, e o app só o manda em "restaurar padrões de fábrica". Mandar
   `0x01` apaga a configuração da placa (`crates/royuan-codec/src/read.rs:101`).
4. **Não leia o keymap inteiro imediatamente antes de escrever.** O app não lê
   nada antes da escrita; a rajada de GETs do nosso `apply` antigo (80 GETs, com o
   frame errado) estola o control endpoint e a placa só volta com replug. O caminho
   provado é: um frame de escrita, 100 ms, uma página de leitura
   (`crates/epomaker-cli/src/slotwrite.rs:3`).

Duas correções de geometria que a medição forçou: o gen2 tem **4 perfis** e
**8 páginas de 64 bytes** na leitura — não 8 perfis nem 10 páginas de 56. As 10
páginas de 56 bytes existem, mas são o caminho de **escrita** em bloco
(`crates/royuan-codec/src/keymap.rs:61`, `crates/royuan-codec/src/read.rs:129`).

Eco não é resposta: se a resposta é o próprio frame, a placa não entendeu o
comando. Nesta placa `0x90` (GET_FN), `0x89` (GET_KBOPTION), `0x8C`, `0x33`,
`0x32` e `0x37` (por tecla) voltam como eco — não são leitura disponível hoje.

## O que dá para fazer hoje

- **Ler**: `catalog`, `families`, `discover`, `scan`, `identify`, `status`,
  `protocol`, `variants`, `regions`, `snapshot`, `raw`, `probe-sweep` (só a
  allowlist de leitura), `keymap-read`, `fn-read` e `via-export` (keymap
  dinâmico de placa QMK/VIA para JSON carregável no VIA).
- **Escrever, um slot por vez**: `slot-write` com `--yes`, com read-back e
  `--restore` conferido por leitura. É o único caminho de escrita provado em placa.
- **Ajustes por frame**: `profile`, `profile-copy`, `settings`, `lighting`,
  `mouse` e `macro` leem e escrevem um conjunto por vez, imprimem o plano sem
  `--yes` e exigem backup em disco. Existem e compilam; não foram provados na
  HE65 V2.
- **Streaming**: `music` (ritmo 52 59 0D), `screen-sync` (cor média, 14 01),
  `oled-panel` (painel 0x22) e `screen` (imagem/animação no canal 0x25/0x29)
  montam os frames documentados e não escrevem sem `--yes`. **Não foram
  verificados em hardware.**
- **Backup/diff/restore/apply**: existem, exigem backup em disco e variante
  resolvida, e imprimem o plano sem `--yes`. Não foram provados na HE65 V2.
- **Serviço local**: `epomakerd` (socket Unix 0600) e `epomaker watch`.

O que **não** dá hoje: ler a camada Fn da HE65 V2 (`0x90` volta eco e deixa a placa
surda por um instante); tratar escrita em bloco como provada nesta placa; e provar
qualquer coisa em CH585, 睿联威 ou Nex sem a placa na mão. Erase de flash, entrada
em bootloader e reset continuam bloqueados por padrão.

## O que está verificado, e como

- **1.547 testes** no workspace, 0 falhas. O worktree atual, com os testes
  novos de GUI e serviço, coleta **1.602** (`cargo test --workspace -- --list`).
- **Score derivado dos artefatos**: implementação **95,8%**, conformidade
  **100,0%**, prova física **54,2%**, número geral **52,9%** — impressos por
  `python3 tools/ruler.py`, calculados a partir dos arquivos, sem peso escrito à mão.
- **Três provas, e cada uma vale o que vale**:
  - **simulada** — teclado em memória com injeção de falha: prova o invariante, não
    o protocolo;
  - **virtual** — `uhid-kbd` cria `/dev/hidraw` com firmware falso: prova o caminho
    real do kernel, não o firmware do fornecedor; `verify --require-hardware` a recusa;
  - **física** — `proofs/gen2-he65v2-slot12-accept.json`: HE65 V2 real em
    `/dev/hidraw7`, slot 12 foi `00 00 00 00` → `00 00 05 00` e voltou, imagem
    inicial e final idênticas (4096 B). É a única prova que conta como hardware.

`tools/score.sh` fecha a porta do número que anda sozinho:

```bash
tools/score.sh            # testes + régua, compara com tools/ruler-snapshot.json
tools/score.sh --update   # grava o snapshot novo, só depois de uma melhora real
```

Sem `--update` ele sai diferente de zero se um teste falhar ou se o número cair; na
primeira execução cria o snapshot. O que ele não faz: provar hardware. A coluna
física só se move com um proof novo de placa.

## Estrutura

- `crates/epomaker-registry` — catálogo do bundle do hub + do app Windows,
  classificação de família pelo registro do fornecedor (nunca pela descrição).
- `crates/epomaker-hid` — feature reports de 64 B (report ID 0), checksums Bit7/Bit8,
  relay do receptor 2.4 GHz, detecção de eco.
- `crates/royuan-codec`, `via-codec`, `sonix-codec`, `ruilianwei-codec`,
  `ch585-codec`, `oemsdk-codec` — um codec por stack, sem HID dentro.
- `crates/epomaker-ops` + `epomaker-backup` — o invariante e o formato de backup.
- `crates/epomaker-cli`, `epomaker-daemon`, `epomaker-acceptance`, `uhid-sim`,
  `conformance-vectors`, `codec-fuzz`, `epomaker-gui`, `epomaker-music`,
  `epomaker-sensors`, `epomaker-screen`.
- `packaging/` — `install.sh` (build release + instalação com manifesto),
  regra udev `70-epomaker.rules`, `epomaker.1` e `completions/` geradas por
  `packaging/gen-completions.py` a partir do `--help` real.
- `re/tools/` — extratores re-executáveis; `re/vendor/` — artefatos do fornecedor
  (fora do git); `docs/HW-SESSION.md` — roteiro de sessão com hardware real.

## Regerar o catálogo

```bash
curl -sL https://hub.epomaker.com/assets/index-DOA6YhL7.js -o re/vendor/index.js
npx --yes js-beautify -s 1 re/vendor/index.js -o re/vendor/bundle.pretty.js
python3 re/tools/parse_registry.py re/vendor/bundle.pretty.js -o crates/epomaker-registry/data/inventory.json
```

O hash do asset muda a cada publicação do hub; pegue o nome no `<script src>` de
`hub.epomaker.com`. O instalador Windows e os chunks carregados por `import()`
dinâmico (que faltam no zip) também são fonte: veja `docs/RE-MAP.md`.

## Licença

GPL-3.0-or-later. O protocolo documentado por terceiros (`dniminenn/sharkfin`) é
GPL-3.0; o código aqui é original, e a mesma licença evita fricção.
