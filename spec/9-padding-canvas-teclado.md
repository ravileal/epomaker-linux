Leia ~/AGENTS-DEVELOPMENT.md inteiro antes de comecar.

# Spec 9 — padding do canvas do teclado (bug visual P5)

## Contrato
Fazer o desenho do teclado ter a mesma margem nos quatro lados dentro da placa, sem mudar o
conteúdo, a escala dos caps, o zoom/pan nem o número de colunas do grid de caracteres.
Janela 1440×960.

## Owner paths (só estes)
`crates/epomaker-gui/src/keyboard.rs`.
Ban-list: todos os outros arquivos, inclusive `widgets/canvas/mod.rs` e `app_tests.rs`. Não commite.

## Causa-raiz (já investigada)
- `keyboard.rs:4043` — `pad = theme.spacing.md` = **12 px**; a placa é alocada com
  `plate_size = (width + pad*2, base.canvas_height(layout.height) + pad*2)`, onde
  `base = Metrics::for_canvas(width, layout.width)` aplica `scale = width / layout.width`.
- `keyboard.rs:4083` — `metrics = Metrics::for_canvas(width * zoom.scale(), layout.width)`;
  os caps são pintados com `metrics.cap_rect(origin, cap)`, já escalados.
- `keyboard.rs:4085-4088` — `canvas::Viewport::new(plate, Vec2::new(layout.width, layout.height), zoom, ...)`
  recebe o tamanho **não escalado** do SVG. Com `zoom.scale() = 1.0` e `layout.width` (ex.: 752)
  maior que a placa (~460 pt), `extra = ((plate.size - scaled)*0.5).max(0)` zera e
  `origin = plate.min`: os caps colam no topo/esquerda, enquanto os 24 px de `pad*2` da placa
  sobram só à direita/baixo. Medido em `/tmp/visual-review/ui-layouts/75.png`: placa começa em
  x≈283/y≈94, primeiro cap em x≈288/y≈124; sobra grande apenas em baixo/direita.

## Tarefa (uma causa, um conserto)
Passe ao `Viewport::new` o tamanho **já escalado** do conteúdo — por exemplo
`Vec2::new(layout.width, layout.height) * metrics.scale()` (ou os valores já usados para
`plate_size` menos `pad*2`) — para que `extra` devolva `pad` nos dois eixos e a margem fique
uniforme. Não mude `Metrics`, `Zoom`, `Pan`, a largura da placa nem o desenho dos caps.

## Teste obrigatório (falha antes, passa depois)
Dentro do módulo de testes de `keyboard.rs`, pinte o teclado em egui headless 1440×960 com
pelo menos dois layouts (65% e 75%) a zoom 1 e meça:
- `first_cap.left() - plate.left()` ≈ `plate.right() - last_cap.right()` (tolerância 1 px);
- `first_cap.top() - plate.top()` ≈ `plate.bottom() - last_cap.bottom()` (tolerância 1 px);
- ambos os lados ≥ 10 px (o `pad` de 12 px do tema).
Antes do conserto a asserção de esquerda/top falha (≈0–5 px contra ≈24 px à direita/baixo);
confirme revertendo temporariamente a mudança.

## Verificação
`cargo build -p epomaker-gui` e `cargo test -p epomaker-gui --lib` verdes. Recapture o layout 75%
com o hook temporário `/tmp/visual-review/capture-layouts.sh` (lane própria) e compare o recorte
`/tmp/visual-review/proofs/own/plate-75.png`: a margem agora aparece nos quatro lados. Entregue
`arquivo:linha`, o teste e as coordenadas medidas.
