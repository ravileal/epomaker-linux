# Endurecimento da GUI — plano de correção

Origem: revisão de 3 frentes (segurança, honestidade, engenharia) em 2026-12-02.
Base: commit `f209eec`. Nenhum item abaixo é estético.

## Regra de concorrência

`app.rs` tem um único dono por rodada. Outros agentes só tocam arquivos fora dele.
Cada onda termina com `cargo test` verde e número de testes maior que o anterior.

## Onda 1 — defeitos confirmados (em paralelo, 4 donos)

| Dono | Arquivos | Entrega |
|---|---|---|
| A | `app.rs`, `session.rs` | 8 defeitos + 2 menores, cada um com teste que falha antes |
| B | `epomaker-hid/` | timeout tipado em send/recv/exchange_raw, sem vazar thread |
| C | `theme.rs`, `widgets.rs` | `active.fg_stroke` deixa de ser branco; tokens com contraste ≥ 4,5:1 |
| D | `screen.rs` | limite de decode, token de cancelamento, progresso (aditivo) |

### Defeitos do dono A (com linha na base)

1. `app.rs:793` — `dry_run: false` no construtor. Padrão vira `true`.
2. `execute_mouse_write`/`execute_setting_write`/`execute_macro_write`/`start_restore` — não rechecam `advanced`.
3. `execute_macro_write` — aceita editor de fixture e grava em slot não lido.
4. `control_strip` (`2123`) — troca `layer.profile` sem invalidar a camada.
5. `start()` (`1113`) — sobrescreve job em andamento.
6. `start_restore` (`1747`) — escreve região sem backup em disco.
7. `screen::run_plan` → `app.rs:2028` — ack ausente sai como sucesso verde.
8. `app.rs:2068` — usa contagem de restore, não o relatório por região.
9. `select_slot` (`3600`) — indexação direta de 128 slots.
10. Camada Fn (`4121`) — conta slot zero como alterado.

## Onda 2 — consolidação (app.rs de novo, um dono)

- Motor único de escrita: `Confirmed<T>`, um modal, um reducer, `single-flight` em `start`.
- Sete cópias do padrão plano→modal→envio→releitura viram uma; cada domínio só fornece o construtor de frame.
- Gates extraídos para funções puras (`fn gate_write(...) -> Result<Plan, Refusal>`) com teste por motivo de recusa.
- Planejamento de animação e decode no worker, com progresso e cancelamento ligados ao modal.
- Remover constantes de cor duplicadas (`app.rs:715`) e medidas de layout inline.

## Onda 3 — estrutura

- Quebrar `app.rs` (7.432 linhas, 41 campos) em um módulo por tela: `struct XScreen { estado }` + `fn ui(...) -> Option<Action>`.
- `GuiApp` fica só com shell: tema, placas, seleção, aba, job, status, switches.
- Teste de integração de GUI que instancia `GuiApp` e exercita cada recusa.

## Critério de pronto

- `cargo test --workspace` verde, com contagem maior que 1.636.
- Nenhum caminho de escrita alcançável com `dry_run` ligado, `advanced` desligado, camada não lida ou job em andamento.
- Screenshots regeradas mostrando rótulos legíveis e contraste conforme.
