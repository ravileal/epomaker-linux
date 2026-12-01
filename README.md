# epomaker-linux

Linux tooling for EPOMAKER keyboards, derived from the vendor's own software.

Escopo: **todas** as placas e mouses da marca, não só um modelo. O estado da
engenharia reversa, com a evidência de cada afirmação, está em
[`docs/RE-MAP.md`](docs/RE-MAP.md).

## O que já funciona

```bash
cargo build
./target/debug/epomaker families            # 71 registros, por stack de OEM
./target/debug/epomaker list qmk            # catálogo filtrado por família
./target/debug/epomaker scan                # casa os HID conectados com o registro
./target/debug/epomaker status 3151 5038    # lê o dongle 2.4 GHz de verdade
./target/debug/epomaker identify 3151 5038  # 0x8F direto, com fallback de relay
```

Tudo read-only: só opcodes de GET e status de receptor. Nenhum caminho de escrita
existe ainda, e os opcodes destrutivos (erase de flash, bootloader, reset) ficam
bloqueados por padrão quando existirem.

## Estrutura

- `crates/epomaker-registry` — catálogo extraído do bundle de `hub.epomaker.com`,
  embutido no binário, com classificador de família por OEM.
- `crates/epomaker-hid` — transporte de feature reports (64 B, report ID 0),
  checksums Bit7/Bit8 e o fluxo de relay do receptor 2.4 GHz.
- `crates/epomaker-cli` — CLI.
- `re/tools/` — scripts de extração, re-executáveis.
- `re/vendor/` — artefatos baixados do fornecedor (fora do git).

## Regerar o catálogo

```bash
curl -sL https://hub.epomaker.com/assets/index-DOA6YhL7.js -o re/vendor/index.js
npx --yes js-beautify -s 1 re/vendor/index.js -o re/vendor/bundle.pretty.js
python3 re/tools/parse_registry.py re/vendor/bundle.pretty.js -o crates/epomaker-registry/data/inventory.json
```

O hash do arquivo muda a cada publicação do hub; ajuste o nome conforme o
`<script src>` de `hub.epomaker.com`.

## Licença

GPL-3.0-or-later. O protocolo documentado por terceiros (`dniminenn/sharkfin`)
é GPL-3.0; o código aqui é original, mas a mesma licença evita fricção.
