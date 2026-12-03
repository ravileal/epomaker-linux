# Mapa de Protocolo do Fornecedor — Plano de Implementação

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Produzir a tabela exaustiva de tudo que o software oficial fala no fio — os 117 `FEA_CMD_*` do bundle — cruzada com o nosso status de implementação e de prova em hardware, e reconciliar com as 175 linhas de tela de `docs/FEATURE-MATRIX.md`.

**Architecture:** Extração mecânica do bundle (nome → opcode → família → parâmetros), comparação automática contra a tabela de opcodes dos nossos crates, e só então julgamento humano/LLM do que falta. A matriz de tela é corrigida onde o protocolo contradiz.

**Tech Stack:** Rust (crates do repo), Python 3 para extração, Markdown para o documento.

**Spec:** `docs/FEATURE-MATRIX.md` + `re/analysis/feature-audit/` + bundle em `re/vendor/app_v4/resources/app/dist/js/`.

## Global Constraints

- Nenhuma linha sem evidência `arquivo:linha` do bundle ou do nosso código.
- Status possíveis, sem inventar: `PROVADO EM HARDWARE`, `IMPLEMENTADO NÃO TESTADO`, `NÃO IMPLEMENTADO`, `RECUSADO COM MOTIVO`, `NÃO EXISTE NESTE MODELO`.
- Nome de modelo sempre com a variante exata; nunca chamar um comando pelo nome de outro.
- Documento em PT-BR; identificadores de protocolo em inglês, como no código.

## Review Focus

- Opcode que existe em mais de uma família com semântica diferente (`0x04` é SET_PROFILE num caminho e SET_DEBOUNCE noutro): o mapa tem de mostrar a família em cada linha, nunca um opcode solto.
- Comando que o fornecedor declara mas o modelo do usuário não implementa (echo): precisa aparecer como `NÃO EXISTE NESTE MODELO`, não como "não implementado por nós".
- GET e SET do mesmo recurso: um pode estar provado e o outro não.
- Comandos destrutivos (erase de flash, bootloader, reset de fábrica): marcados com o motivo da recusa.
- Contagem: o total do documento tem de bater com a contagem do script, e a contagem do script com o `grep` do bundle.

---

### Task 1: Extração do bundle

**Files:**
- Create: `re/analysis/protocol-map/raw-commands.json`
- Create: `tools/extract-commands.py`

**Interfaces:**
- Produces: lista JSON `[{name, opcode, file, line, families_hint}]`

- [ ] **Step 1: Escrever `tools/extract-commands.py`** que varre `re/vendor/app_v4/resources/app/dist/js/*.js` e emite para cada `NOME=valor` de `FEA_CMD_*`: nome, valor decimal e hex, arquivo e deslocamento de linha.
- [ ] **Step 2: Rodar e conferir a contagem** com `grep -rhoE 'FEA_CMD_[A-Z0-9_]+=[0-9]+' ... | sed 's/=.*//' | sort -u | wc -l`. Esperado: **117** (medido em 2026-12-03). Divergência significa captura incompleta, não "o bundle mudou".
- [ ] **Step 3: Deduplicar por (nome, opcode)** e separar os casos em que o mesmo nome aparece com dois valores diferentes e em que nomes diferentes caem no mesmo opcode — esses dois grupos são a parte difícil e vão para o Task 3.

### Task 2: Nossa tabela de opcodes

**Files:**
- Create: `re/analysis/protocol-map/ours.json`
- Create: `tools/ours-opcodes.py`

**Interfaces:**
- Produces: `[{opcode, crate, symbol, family}]`

- [ ] **Step 1:** Para cada crate de codec (`royuan-codec`, `ch585-codec`, `sonix-codec`, `oemsdk-codec`) e para `epomaker-cli`, extrair os opcodes declarados (constantes, match arms, tabelas de probe/read_plan).
- [ ] **Step 2:** Marcar quais desses caminhos têm prova física: ler `proofs/*.json` e `docs/EVIDENCE.md` e cruzar por opcode.
- [ ] **Step 3:** Conferir que a soma por crate bate com a leitura direta do código em pelo menos 3 amostras escolhidas por sorteio — se não bater, o extrator está errado, não o código.

### Task 3: Julgamento por família (subagentes em paralelo)

**Files:**
- Create: `re/analysis/protocol-map/by-family/{royuan-gen2,ch585,sonix,via,ruilianwei,oemsdk}.md`

- [ ] **Step 1:** Um subagente por família recebe o subconjunto do bundle que aquela família usa (o mapa de import do bundle e as tabelas de opcode do fornecedor apontam qual chunk pertence a quem) e escreve, por comando: o que faz, parâmetros, resposta esperada, e o que nosso código faz hoje.
- [ ] **Step 2:** Cada subagente classifica com os cinco status do Global Constraints e cita `arquivo:linha` nas duas pontas.
- [ ] **Step 3:** Revisão cruzada: um revisor independente lê os seis arquivos e aponta qualquer linha sem evidência ou com status otimista.

### Task 4: Consolidar `docs/PROTOCOL-MAP.md`

**Files:**
- Create: `docs/PROTOCOL-MAP.md`
- Create: `tools/protocol-map-count.py`

- [ ] **Step 1:** Montar a tabela única com colunas: comando, opcode hex, família, efeito, nosso status, prova, observação.
- [ ] **Step 2:** Cabeçalho com o resumo por status e a frase de método (fonte, data, contagem).
- [ ] **Step 3:** Script de contagem que imprime total, distribuição por status e por família, e falha se alguma linha não tiver evidência.

### Task 5: Reconciliar a matriz de tela

**Files:**
- Modify: `docs/FEATURE-MATRIX.md`

- [ ] **Step 1:** Para cada linha da matriz que o mapa de protocolo contradiz, corrigir com a evidência do mapa (o caso conhecido: bloco magnético, hoje `NÃO EXISTE`, que já está provado em hardware).
- [ ] **Step 2:** Registrar no topo da matriz a data da reconciliação e apontar para `docs/PROTOCOL-MAP.md` como fonte de verdade do protocolo.

### Task 6: Verificação final

- [ ] **Step 1:** `python3 tools/protocol-map-count.py` → total = 117 e distribuição somando 117.
- [ ] **Step 2:** Spot-check em hardware, só leitura, de 3 comandos marcados como `PROVADO`: `magnetic read`, `identify` e leitura de keymap. Esperado: os três respondem.
- [ ] **Step 3:** `cargo test --workspace` verde (linha de base 1804).
- [ ] **Step 4:** Commit.
