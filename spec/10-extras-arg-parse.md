Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de começar.

# Spec 10 — corrigir parsing de argumentos do `extras`

## Contrato
Fazer `epomaker extras VID PID [--family F] <subcomando> ...` abrir o dispositivo com o VID/PID corretos, em vez de falhar com "VID inválido".

## Owner paths (só estes)
`crates/epomaker-cli/src/extras_cmd.rs` (e teste no mesmo arquivo/módulo).
Ban-list: todos os outros arquivos. Não commite.

## Causa-raiz
`cli()` monta `rest` pulando VID/PID (`args[..sub_index].iter().skip(2)...`) e passa `rest` aos handlers. Os handlers chamam `open(args)`/`execute(..., args, ...)`, e `open()` lê VID/PID de `args[0]/args[1]`. Quando `--family` aparece antes do subcomando (forma normal, após `royuan_cmd` manter args originais), `rest[0]` vira `--family` e `parse_id` falha com "VID inválido". Reproduzido: `extras 3151 5030 --family gen2 info` => "VID inválido"; `extras 3151 5030 info` (sem --family) chega a parsear VID/PID.

## Tarefa
Preservar VID/PID em `rest` (índices 0 e 1) ao remover apenas o subcomando. Não mudar semântica de subcomandos.

## Teste obrigatório (falha antes, passa depois)
Adicionar teste unitário puro (sem HID) que constrói args como `["3151","5030","--family","gen2","info"]`, calcula o `rest`/dispatch e afirma que os dois primeiros elementos do args passado a open/exec são `"3151"` e `"5030"` (e que `--family`/`gen2` permanecem). O teste deve falhar no código atual e passar após o conserto.

## Verificação
`cargo test -p epomaker-cli --lib` verde (ou o alvo de teste que existir). Entregue arquivo:linha e a prova do teste antes/depois.
