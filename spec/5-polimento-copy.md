Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 5 — polimento de copy e títulos (P3 C1, C3)

## Contrato
Refinar textos e títulos da GUI egui sem mudar comportamento, protocolo ou arquitetura.
Janela de aceite 1440×960. Nada de "redesign".

## Owner paths (só estes)
`crates/epomaker-gui/src/discovery.rs`, `localsettings_page.rs`, `settings_page.rs`,
`about_page.rs`, `light_page.rs`.
Ban-list: todos os outros arquivos, inclusive testes fora do módulo de cada arquivo e
`app_tests.rs`. Não commite.

## Tarefas
1. **C1 — copy técnica:** `discovery.rs:466` `format!("V: {}", version)` → `"Versão {}"`
   (atualize o teste em `:781`, que hoje exige `V: `). `localsettings_page.rs:276` e `:1092`:
   troque "create-only" por "cópia nova" (ou "não sobrescreve") no texto visível; comentários
   de código podem manter o termo técnico. `settings_page.rs:1460`: "somente leitura: é a versão
   deste build" → "somente leitura: versão compilada neste build" (verifique a mesma frase em
   `about_page.rs` e ajuste aí também). Nada de perder a informação de que a versão não vem da placa.
2. **C3 — título duplicado "Light Edit":** a aba `LightTab::Edit` e a coluna lateral usam o mesmo
   nome (`light_page.rs:396`, `:823`, `:1184`). Renomeie a coluna para "Cor e brilho" (ou equivalente
   curto), mantendo a aba "Light Edit". Atualize os testes de título em `:6310`/`:6486`.
   "Teste de mouse" e "LED do receptor" já foram corrigidos nas lanes anteriores — apenas
   confirme e não os reintroduza.

## Testes
- Texto visível não contém `V: `, `create-only` nem "é a versão deste build".
- Existe exatamente um rótulo "Light Edit" (a aba) e um rótulo distinto para a coluna.
- Testes existentes dos módulos tocados passam (build + `cargo test -p epomaker-gui --lib`).

## Verificação
Recapture `00`/`01`/`14`/`17`/`10` com `/tmp/visual-review/capture-ui.sh <faixa> <faixa> p3copy`
e confira os textos na imagem. Entregue `arquivo:linha` e os testes executados.