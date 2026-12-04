# Implementar os 1.489 itens abertos do registro de cobertura

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development.
> Uma frente por crate; ninguém toca arquivo de outro.

**Goal:** converter `MISSING` e `PARTIAL` do registro (`re/analysis/coverage/items.jsonl`,
1.489 itens) em `COVERED`, sem tocar hardware e sem risco de brick.

**Architecture:** as lacunas são massivamente concentradas por tema, não espalhadas:
iluminação (182 itens: 130 textos + 52 componentes), catálogo/tipo de switch (140),
keycodes de firmware (147), remapeamento de mouse (29), calibração (40), idioma (11),
formatos/persistência (15), campos (16). Trabalhar por tema cobre centenas de itens por
frente. Cada frente termina re-rodando o extrator da sua camada, para o status novo vir
de código real e não de edição à mão no JSONL.

**Tech Stack:** Rust (epomaker-gui, royuan-codec, ch585-codec, epomaker-backup, CLI),
Python (extratores e verificador).

**Spec:** `re/analysis/coverage/SCHEMA.md`, `docs/COVERAGE.md`, `docs/PROTOCOL-MAP.md`.

## Global Constraints

- Nada de escrita em hardware; dry-run default; blocklist intacta (`protocol-guard` verde).
- Item só vira `COVERED` se o extrator o achar por código real — proibido editar JSONL à mão.
- `PARTIAL` exige `reason` dizendo o que falta; lacuna que não for resolvida continua visível.
- Nuvem/conta/OTA/bootloader continuam `OUT_OF_SCOPE` com motivo.
- Cada frente roda: `cargo test` do crate + `tools/merge-coverage.py` + `tools/coverage-all.py`.

## Review Focus

- Tela nova não pode habilitar escrita por padrão nem fugir do `writeflow`.
- Tabela de keycode copiada do vendor sem validação de faixa gera escrita errada: limite
  testado em 0, 1, máximo e máximo+1.
- Iluminação por tecla tem 3 bytes por LED e paginação: testar 0 LEDs, 1, o total da placa
  e total+1.
- Idioma: 19 locales do fornecedor; se a decisão for interface só em PT-BR, isso é
  `OUT_OF_SCOPE` declarado, não `MISSING` eterno.
- Item de tema que aparece em duas camadas (texto + componente) precisa fechar nas duas.

## Onda 1 — as quatro maiores massas (paralelo, crates disjuntos)

- [ ] A1 **Iluminação** (`crates/epomaker-gui/src/light_page.rs` novo, `app.rs` dono único):
      efeito, velocidade, brilho, cor, cor por tecla, presets; lê e escreve via motor
      existente, dry-run default. Fecha ~130 textos + ~52 componentes.
- [ ] A2 **Keycodes** (`crates/royuan-codec/src/keycodes.rs` novo + CLI): tabela completa
      dos 147 keycodes de firmware do vendor, com faixa validada e teste nos limites.
- [ ] A3 **Mouse remap**: backend de botão (codec + CLI) e página na GUI conforme o
      `改键设置` do fornecedor, com preview e confirmação.
- [ ] A4 **Formatos/persistência**: os 8 `MISSING` e 5 `PARTIAL` de `persist`, mais as 2
      validações de serializador que faltam (uma delas: par press/release de macro).

## Onda 2 — fechar telas e catálogo

- [ ] B1 **Tipo de switch**: legenda e cor por tecla no `keygrid`, lendo `switchTypes` do
      registro; catálogo de switch do fornecedor mapeado (140 itens).
- [ ] B2 **Calibração como tela própria** (rota `行程校准`): expõe o que já existe na CLI.
- [ ] B3 **Campos e interações**: os 16 `MISSING` de campo e as interações parciais.

## Onda 3 — fechar o registro

- [ ] C1 Rodar os 8 extratores, merge e verificador; contagem nova por status.
- [ ] C2 `docs/COVERAGE.md` regenerado; `docs/PROTOCOL-MAP.md` e `docs/INVENTORY.md`
      reconciliados.
- [ ] C3 Declarar explicitamente o que continua aberto e por quê (hardware, risco, decisão).
