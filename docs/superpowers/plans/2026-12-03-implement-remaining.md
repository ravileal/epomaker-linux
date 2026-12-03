# Implementar todo o inventário restante (exceto hardware estrito e risco de brick)

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development.
> Steps use checkbox (`- [ ]`) syntax. Cada onda é independente por arquivo: dois
> agentes nunca tocam o mesmo crate.

**Goal:** reduzir a lacuna medida entre o software oficial e o nosso de 82,1% para
o mínimo possível sem tocar hardware e sem risco de brick.

**Architecture:** geradores determinísticos para o que é dado (catálogo, formatos),
builders de frame puros com golden fixtures tiradas do bundle para o que é protocolo,
e páginas de UI isoladas por módulo. Nada de teste manual como critério: cada onda
fecha com script que mede.

**Tech Stack:** Rust workspace (royuan-codec, mouse/generic codecs, epomaker-cli,
epomaker-gui, epomaker-registry), Python para extração e conferência.

**Spec:** `docs/PROTOCOL-MAP.md` (315 comandos), `docs/INVENTORY.md` (44 métricas),
`re/analysis/inventory/*.json` (manifestos), `re/analysis/protocol-map/by-family/*.md`.

## Global Constraints

- Nenhum byte é enviado a placa física por código novo; escrita só atrás de `--yes`
  com dry-run ligado por padrão.
- Blocklist absoluta, nem implementada como caminho executável: erase (`0xAC`/`0x2C`),
  entrada de bootloader (`0x7F`, `0xF8`, `0x30`, `0xBA` OTA), reset de MCU (`0x02`),
  reset de fábrica (`0xD6`), flash de TFT/OLED (`0xB0`–`0xB2`, `0x31`, `0x32`).
  Onde o mapa lista esses itens, o código novo só pode conter o motivo da recusa.
- Todo frame novo tem golden test com bytes vindos do bundle (`arquivo:offset`).
- Nenhum comando novo entra em `READ_OPCODES`/allowlist de execução sem prova.
- Build: `CARGO_BUILD_JOBS=3 nice -n 15 cargo test`; `export PATH="$HOME/.cargo/bin:$PATH"`.
- Código, nomes, rotas, logs em inglês; comentários e docs de usuário em PT-BR.
- Cada onda termina com os três scripts em exit 0: `tools/send-coverage.py`,
  `tools/protocol-map-count.py`, `tools/inventory-count.py`.

## Review Focus

- Comando de escrita não exercitado em placa: o golden test prova o frame, não o
  efeito; o status tem de continuar `IMPLEMENTADO NÃO TESTADO`, nunca `PROVADO`.
- Payload de tamanho variável (GIF, imagem de tela, macro): risco de estouro de
  página — testar com payload de 0, 1, máximo e máximo+1 bytes.
- Modelo do catálogo com campos ausentes no fornecedor: campo ausente tem de ser
  `None` explícito, nunca zero inventado (a lição do sentinela magnético).
- GUI: página nova não pode habilitar escrita por padrão nem contornar `writeflow`.
- Concorrência de agente: dois agentes no mesmo crate geram build quebrado; cada
  tarefa declara o crate que possui.

---

## Onda A — Catálogo de modelos (1.224 entradas, só dado)

**Files:**
- Create: `tools/gen-registry.py` (extrator da tabela do fornecedor → `data/inventory.json`)
- Modify: `crates/epomaker-registry/data/inventory.json`, `crates/epomaker-registry/src/lib.rs`
- Create: `crates/epomaker-registry/tests/parity_vendor.rs`
- Test: `tools/registry-parity.py`

- [ ] Gerar entradas a partir da tabela do fornecedor com os 34 campos, campo ausente = `None`.
- [ ] Teste de paridade: 1.283 modelos do fornecedor presentes, 59 antigos preservados,
      `productNum` único, nenhum campo com zero inventado.
- [ ] 15 campos que só existem no fornecedor: adicionar ao struct com `Option<T>` e doc.
- [ ] Medir: `tools/registry-parity.py` imprime 1283/1283 e falha se divergir.

## Onda B — Royuan gen2 + yc500 (28 comandos, a placa do usuário)

**Files:** `crates/royuan-codec/src/{opcodes.rs,read.rs}`, novo `magnetism.rs`,
`user_gif.rs`, `screen_data.rs`, `crates/epomaker-cli/src/`, `crates/epomaker-gui/src/screen_page.rs`

- [ ] gen2: `SET_USERGIF 0x12`, `MAGNETISM_REPOR 0x1B`, `MAGNETISM_CAL 0x1C`,
      `MAGNETISM_MAXIMUM_CALIBRATION 0x1E`, `SET_SKU 0x50`, `GET_LCD 0xA5`,
      `GET_SCREEN_24BIT 0xA9`, `GET_OLED_VERSION 0xAD`, `GET_MLED_VERSION 0xAE`, `0x0F`.
- [ ] yc500: `KBOPTION 0x06/0x86`, `OLEDWEATHER 0x2A`, versões `0xAD/0xAE`,
      `USERGIFSTART 0x18`, `USERGIF 0x19`, `0xA5/0xA9`, `0x1B/0x1C/0x1E`,
      `KEY_MAGNETISM_MODE 0x1D/0x9D`, `SET/GET_REPORT 0x04/0x84`, `0xF0`, macro `0x0B`.
- [ ] Calibração magnética exposta em `magnetic` (leitura de ADC, nível de liberação e
      pressionamento por tecla) — é o que falta para o curso por tecla.
- [ ] Golden tests com bytes do bundle para cada frame; payload variável nos limites.
- [ ] CLI + GUI: ações novas atrás de dry-run, sem habilitar escrita por padrão.

## Onda C — CH585 mouse (28) + receptor (9 fora da blocklist) + Pan1080 (14) + RLW (2) + transporte (2) + áudio (1)

**Files:** `crates/epomaker-codecs/src/` (ou crate de mouse existente), testes golden.

- [ ] Bloco magnético/háptico: `0x40/0x41` calibração topo/base, `0x42/0x43` nível de
      liberação e pressionamento, `0x44/0x45` RT intervalo e on/off, `0x46/0x47` curso e
      auto-upload, `0x48` motor háptico, leituras `0xC0`–`0xC5`, `0xC8`.
- [ ] Básicos do mouse: `0x01`, `0x06/0x86`, `0x07/0x87`, `0x09/0x89`, `0x1F/0x9F`.
- [ ] Receptor: `0xA5/0xA9`, `0x2F`, `0xF0`, `0xFB` (os `0x30`–`0x32`, `0xB0`–`0xB2`
      ficam só como recusa).
- [ ] Pan1080: 14 opcodes, incluindo blocos `0x53/0x54` e keymap `0x50`/`0x09`.
- [ ] RLW `0x0B/0x26`; transporte `0x77` poll e `0xFE` aviso; áudio `0xA5` (volume/whoAmI).
- [ ] Status: tudo `IMPLEMENTADO NÃO TESTADO`; nenhum vira `PROVADO` sem placa.

## Onda D — GUI: páginas que faltam (4)

- [ ] Página de teste de teclado (raw HID read-only, sem escrita).
- [ ] Página de teste de mouse (idem, se mouse presente; senão estado vazio honesto).
- [ ] Página de configurações locais (import/export do nosso container, sem nuvem).
- [ ] Conta/galeria e modo de recuperação: documentar como FORA DE ESCOPO no Sobre
      (nuvem inexistente / recuperação = bootloader, risco de brick).

## Onda E — Daemon e serviços (33 métodos)

- [ ] Mapear os 40 métodos gRPC + 21 endpoints para equivalentes locais; implementar os
      que não dependem de binário do fornecedor (estado do device, perfil, macros, tela,
      mouse, teste read-only).
- [ ] Nuvem/conta/community ficam de fora com motivo no `docs/INVENTORY.md`.

## Onda F — Formatos (22 itens)

- [ ] Import/export VIA JSON (QMK) com validação e versão.
- [ ] Exportação do nosso container em variantes (perfil único, tudo, só macros).
- [ ] Formatos de imagem de tela: validar limites reais (px, bytes, frames) com teste
      de 0/1/máximo/máximo+1.
- [ ] Defaults de fábrica: 10 conjuntos do fornecedor traduzidos para o nosso registro.

## Fechamento

- [ ] Rodar os três scripts; atualizar `docs/INVENTORY.md` e a matriz.
- [ ] Recalcular a lacuna: itens faltando e % — comparar com 1.378 / 82,1%.
- [ ] Commit por onda, com o número medido no corpo da mensagem.
