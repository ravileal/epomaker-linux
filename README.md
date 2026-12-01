# epomaker-linux

Linux tooling for EPOMAKER keyboards and mice, derived from the vendor's own
software — not from a single model's quirks.

Escopo: **todas** as placas do catálogo (71 registros, 7 famílias de protocolo).
Cada afirmação sobre o protocolo está ancorada em arquivo e linha do software do
fornecedor; o mapa completo fica em [`docs/RE-MAP.md`](docs/RE-MAP.md).

## Instalar e usar

```bash
cargo build --release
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

## O invariante de escrita

Nesta ordem, sem atalho:

1. **backup em disco** obrigatório; sem arquivo para a placa, recusa;
2. **variante de protocolo resolvida**; se ambígua, recusa antes de qualquer byte;
3. escrita;
4. **read-back** e comparação;
5. divergência → **restore automático** da região tocada e erro;
6. erase de flash, entrada em bootloader e reset **bloqueados por padrão**.

`epomaker-accept run --yes --require-hardware` executa o ciclo completo numa placa
real e grava um proof JSON com `device_kind` = `physical`, `virtual` ou
`simulated`. O `verify` recusa tratar prova virtual como evidência de hardware —
inclusive quando alguém tenta rotulá-la como física.

## Serviço local (opcional)

```bash
epomakerd --simulated &          # socket Unix 0600, sem rede, sem auth
epomaker watch                   # consome o stream de eventos
```

`units/epomakerd.service` é um unit de usuário, opt-in, com
`RestrictAddressFamilies=AF_UNIX`. Nada se instala sozinho.

## O que está verificado, e como

- **1.064 testes** no workspace, 0 falhas.
- **Conformidade**: vetores com proveniência (arquivo:linha, offset de WASM ou URL)
  e as lacunas declaradas em `crates/conformance-vectors/REPORT.md`.
- **Prova virtual**: `uhid-kbd` cria um teclado em `/dev/uhid` com firmware falso;
  o ciclo completo roda pelo caminho real do hidraw e o `verify` recusa chamar isso
  de hardware.
- **Prova física**: parcial numa EPOMAKER HE65 V2 (gen2, `3151:5030`) — identify,
  LEDPARAM e macro lidos do firmware; keymap ainda não aceito. Nada de número
  inflado: `tools/ruler.py` calcula o score a partir dos arquivos e declara qual
  camada falta.

## Estrutura

- `crates/epomaker-registry` — catálogo do bundle do hub + do app Windows,
  classificação de família pelo registro do fornecedor (nunca pela descrição).
- `crates/epomaker-hid` — feature reports de 64 B (report ID 0), checksums Bit7/Bit8,
  relay do receptor 2.4 GHz, detecção de eco.
- `crates/royuan-codec`, `via-codec`, `sonix-codec`, `ruilianwei-codec`,
  `ch585-codec`, `oemsdk-codec` — um codec por stack, sem HID dentro.
- `crates/epomaker-ops` + `epomaker-backup` — o invariante e o formato de backup.
- `crates/epomaker-cli`, `epomaker-daemon`, `epomaker-acceptance`, `uhid-sim`,
  `conformance-vectors`, `codec-fuzz`.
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
