Leia /home/ravi/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 17 — i18n fatia 1: infra rust-i18n + chrome/teclado localizados

Desenho: `docs/superpowers/specs/2026-12-06-i18n-design.md`.
Plano: `docs/superpowers/plans/2026-12-06-i18n.md`.

## Contrato
A GUI passa a ter seleção de idioma (`en`, `pt-BR`, `es-ES`) com troca
imediata, detecção pelo ambiente no init e fallback de compilação `pt-BR`
(comportamento e testes atuais preservados). São migrados para `t!()` apenas:
a barra global/nav, a tela de boas-vindas e as abas/títulos/botões principais
da página do teclado.

## Owner paths (só estes)
- `Cargo.toml`
- `crates/epomaker-gui/Cargo.toml`
- `crates/epomaker-gui/src/lib.rs`
- `crates/epomaker-gui/src/i18n.rs` (novo)
- `crates/epomaker-gui/locales/en.yml`, `pt-BR.yml`, `es-ES.yml` (novos)
- `crates/epomaker-gui/src/app.rs`
- `crates/epomaker-gui/src/keyboard.rs`

Ban-list: todos os outros arquivos (CLI, outras páginas, outros crates).
Não commite.

## Interface obrigatória (`i18n.rs`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale { En, PtBr, EsEs }
impl Locale {
    pub fn as_str(&self) -> &'static str;          // "en" | "pt-BR" | "es-ES"
    pub fn parse(input: &str) -> Option<Locale>;     // case-insensitive; corta em '.' e '@'; '_'→'-'; pt→PtBr, es→EsEs, en→En
    pub fn detect() -> Locale;                       // EPOMAKER_LANG, senão LC_ALL, senão LANG (parse), senão PtBr
}
pub fn set(locale: Locale);
pub fn current() -> Locale;                          // parse do locale atual do rust-i18n, fallback PtBr
```
Em `lib.rs`: `rust_i18n::i18n!("locales", fallback = "pt-BR")`.
Confira a API real do crate (versão 3.x) na fonte baixada em
`~/.cargo/registry/src/` antes de codar; se o formato do YAML ou a macro
divergirem, adapte mantendo as assinaturas acima.

Init: no caminho de criação do app (o mesmo lugar que constrói a janela),
chame `i18n::set(i18n::Locale::detect())` uma vez. O seletor é um `ComboBox`
na barra global com os três endônimos fixos (`English`, `Português (BR)`,
`Español`); ao trocar, `i18n::set(...)` + `request_repaint`.

## Migração (inventário antes de trocar)
Liste os literais visíveis em `app.rs` (barra global, nav, boas-vindas/status)
e em `keyboard.rs` (barra de abas, títulos e botões/ações principais da
página). Crie chaves dotted em inglês (`nav.keyboard`, `welcome.searching`,
`common.cancel`, `keyboard.tab.magnetic`, …) nos três YAML — `pt-BR` com o
texto atual, `en` e `es-ES` traduzidos — e substitua os literais por `t!()`.
Não migre frases longas de ajuda/erro/tooltip nem corpos de outras páginas.
Textos com placeholders usam a interpolação do `rust-i18n` (`{{nome}}`),
nunca concatenação montando a frase na mão.

## Testes obrigatórios (falha antes, passa depois)
Em `i18n.rs`:
1. `parse`: `pt_BR.UTF-8`→`PtBr`, `pt-BR`→`PtBr`, `es-ES`→`EsEs`,
   `es_ES.UTF-8@euro`→`EsEs`, `en_US.UTF-8`→`En`, `EN`→`En`,
   `fr-FR`→`None`, `""`→`None`, `"C"`→`None`.
2. Roundtrip: `set(En)`→`current()==En`, `set(EsEs)`→`EsEs`, e ao final
   restaurar `set(PtBr)` (o locale é global ao processo; não vaze estado).
3. Paridade: uma `const` com TODAS as chaves migradas; para cada locale,
   `t!(chave)` é não-vazia e diferente da chave crua; restaurar `pt-BR`.

Confirme o RED revertendo temporariamente o corpo de `parse`/chaves.

## Verificação
`/home/ravi/.cargo/bin/cargo test -p epomaker-gui --lib` verde (suíte atual
+ testes novos) e `/home/ravi/.cargo/bin/cargo build -p epomaker-gui` verde.
Entregue: inventário de chaves por arquivo, arquivo:linha das trocas
principais, saída dos testes e qualquer literal visível que ficou de fora
com o motivo.
