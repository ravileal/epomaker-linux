Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 18 — i18n fatia 2: regras comuns dos lotes

Desenho: `docs/superpowers/specs/2026-12-06-i18n-design.md` (fatia 1 já entregue).
Estes lotes migram os textos visíveis restantes da GUI para o `rust-i18n` já
integrado (`t!()`, fallback de compilação `pt-BR`, interpolação `%{nome}`).

## Regras para todos os lotes

1. Trabalhe **só na worktree do lote** indicada no spec do lote, com caminhos
   absolutos. Um escritor por worktree.
2. Arquivos do locale: crie **fragmentos próprios**
   `crates/epomaker-gui/locales/<lote>.en.yml`, `<lote>.pt-BR.yml`,
   `<lote>.es-ES.yml` (o loader do `rust-i18n` deduz o locale pelo sufixo do
   nome e mescla os fragmentos). **Não edite** `locales/en.yml`,
   `pt-BR.yml`, `es-ES.yml` nem `src/i18n.rs` (`MIGRATED_KEYS` é atualizado
   numa integração final do gestor).
3. Chaves: dotted por área (`luz.playback`, `macro.hint`, …). Antes de criar,
   confira duplicidade contra os YAML existentes (`grep` em `locales/`).
   É aceitável continuar prefixos da fatia 1 na mesma área (ex.: `keyboard.*`).
4. Migre todo literal **visível ao usuário** nos arquivos do lote: rótulos,
   botões, títulos, headings, tooltips, placeholders, estados vazios,
   diálogos, frases de ajuda/erro/status mostradas na tela.
   Fora do escopo, com justificativa na entrega: strings de teste, logs e
   camada de diagnóstico (`debug`), nomes próprios/vendor/layouts de teclado
   como substantivos, literais que são comandos/valores de protocolo.
5. `pt-BR` dos fragmentos = texto atual, byte a byte (incluindo quebras
   tratadas como o YAML pedir). `en`/`es-ES`: tradução fiel e concisa de UI,
   mantendo placeholders `%{nome}` idênticos. Nunca monte frase por
   concatenação na mão; use a interpolação do `t!()`.
   String com contagem e plural sensível: crie par `_one`/`_other` e escolha
   por `count == 1` no código.
6. Substituição dos literais por `t!()` pode ser feita com script local
   (mapa literal→chave) guardado fora do repo; o que vale é o `git diff`
   revisável ao final, sem o script commitado.
7. Teste do lote (no arquivo principal indicado no spec do lote): paridade
   das chaves do lote nos 3 locales **sem mutar o locale global** — padrão da
   fatia 1 em `i18n.rs` (leia-o): `t!(chave, locale = ...)` + consulta direta
   `_RUST_I18N_BACKEND.translate(locale, chave)`. Não chame `set_locale`.
   Se testes existentes em arquivos do lote afirmam texto pt-BR e passarem a
   renderizar em `en` por construção direta da página, fixe `PtBr` só nesses
   testes (mínimo necessário) e reporte.
8. Validação: `/home/ravi/.cargo/bin/cargo test -p epomaker-gui --lib` verde
   e `/home/ravi/.cargo/bin/cargo build -p epomaker-gui` verde, na worktree.
9. Commit **na branch do lote** com a mensagem do spec, só com os arquivos do
   lote + fragmentos; árvore limpa ao final. Não faça push nem merge.

## Entrega de cada lote

Resumo com: nº de chaves por locale, arquivos tocados, literais visíveis que
ficaram de fora com o motivo, números medidos dos testes e o hash do commit.
