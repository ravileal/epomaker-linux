Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 7 — polimento da margem de Calibração (P3 T19)

## Contrato
Unificar a margem direita útil da aba Calibração com as abas irmãs (Ajustes/Iluminação/Locais/Mouse),
sem mudar conteúdo, protocolo ou comportamento. Janela 1440×960.

## Owner paths (só estes)
`crates/epomaker-gui/src/calibration_page.rs` e `crates/epomaker-gui/src/app.rs`
(este último só se o gutter vier da `ScrollArea` compartilhada).
Não commite.

## Fato medido
O card de Calibração termina em x≈1412 enquanto o de Iluminação/Ajustes termina em x≈1428
(16 px de diferença), e a scrollbar fica ~16 px mais à esquerda; ao trocar de aba o conteúdo
"salta". A causa pode ser `ScrollArea`/margem aninhada na página ou no shell.

## Tarefa
Encontre a origem dos 16 px e faça a borda direita útil da Calibração bater com a das irmãs
(1411–1428 conforme a presença da scrollbar), sem criar overflow horizontal. Não altere o
conteúdo nem desative a rolagem. Adicione um teste de layout: em 1440×960, o rect do card de
Calibração e o de Ajustes têm a mesma margem direita dentro de ±3 px.

## Verificação
`cargo build -p epomaker-gui` + testes verdes; recapture `13`/`14` com lane `p3margin` e meça
a borda direita e a posição da scrollbar nas duas imagens. Entregue `arquivo:linha`, teste e
coordenadas medidas.