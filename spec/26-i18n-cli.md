Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 26 — i18n fatia 2, lote I: CLI localizada

Regras comuns: `spec/18-i18n-fatia2-common.md` (leia antes, com as adaptações abaixo).
Worktree: `/home/ravi/projects/.worktrees/epomaker-linux-i18n-i-cli` (branch `i18n/cli`).
Commit: `feat(cli): localize help and error messages`.

## Owner paths (só estes)
- `crates/epomaker-cli/Cargo.toml`
- `crates/epomaker-cli/src/lib.rs` (módulo `i18n` novo, ver abaixo)
- `crates/epomaker-cli/src/main.rs`
- `crates/epomaker-cli/src/*.rs` (módulos de comando do binário)
- `crates/epomaker-cli/locales/cli.en.yml`, `cli.pt-BR.yml`, `cli.es-ES.yml` (novos)
- `Cargo.lock` (só a aresta mecânica da dependência já existente no workspace)

Ban-list: crate da GUI, outros crates, specs/docs na worktree.
Prefixos sugeridos: `cli.help.*`, `cli.usage.*`, `cli.error.*` e por comando (`cli.macro.*`, `cli.settings.*`, …) — confira duplicidade nos fragmentos.

## Desenho obrigatório
1. Dependência: `rust-i18n.workspace = true` em `crates/epomaker-cli/Cargo.toml` (a entrada do workspace já existe desde a fatia 1).
2. Módulo `pub mod i18n` em `src/lib.rs` espelhando a semântica da GUI:
   `Locale { En, PtBr, EsEs }`, `parse`, `detect` (`EPOMAKER_LANG` > `LC_ALL` > `LANG` > `PtBr`), `set`, `current` e um `init()` que faz `set(detect())`. O `main()` do binário chama `init()` antes do despacho.
3. **Crucial — cruzar lib/bin:** leia a expansão de `t!()`/`i18n!()` na fonte do crate (`~/.cargo/registry/src/*/rust-i18n-{macro,support}-3.1.5/src`) e escolha o mecanismo que funciona nos módulos do **binário**: invocar `i18n!("locales", fallback = "pt-BR")` também na raiz do binário (`main.rs`, lendo a mesma pasta `crates/epomaker-cli/locales`) ou expor na lib um helper de tradução com interpolação usado pelos módulos do binário. O que não pode: depender de sorte — prove com um teste/smoke de que um módulo do binário resolve chave em `en` e `pt-BR`.
4. Migre: o texto de uso/`USAGE` principal, os `HELP` por comando, `unknown command`, erros de uso e as mensagens de erro/saída voltadas ao usuário construídas nos módulos (o `CfgError` e afins). Textos longos de help viram chaves YAML multilinha fiéis ao original (pt byte a byte).
5. Fora do escopo, com justificativa: strings de teste, logs internos, dados de protocolo/formato (JSON, nomes de regiões/opcodes), nomes próprios/vendor.
6. Fallback de compilação `pt-BR` e init só no `main()` real: os testes existentes (lib + bin) que afirmam texto pt-BR continuam verdes sem setar locale; qualquer pin `PtBr` necessário deve ser mínimo e reportado.
7. Teste de paridade do lote num módulo de testes do binário/lib (sem mutar o locale global quando o mecanismo permitir `t!` com `locale =`; se o mecanismo for helper da lib, teste o helper por locale) + RED removendo uma chave do fragmento `en`.
8. Smoke manual sem hardware: `EPOMAKER_LANG=en` e `EPOMAKER_LANG=pt-BR` sobre `./target/debug/epomaker --help` (build debug), mostrando as primeiras linhas nos dois idiomas na entrega.

## Validação
`/home/ravi/.cargo/bin/cargo test -p epomaker-cli --lib` e
`/home/ravi/.cargo/bin/cargo test -p epomaker-cli --bin epomaker` verdes e
`/home/ravi/.cargo/bin/cargo build -p epomaker-cli` verde, na worktree.
