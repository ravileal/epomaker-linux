# Iluminação com paridade de layout com o app oficial

Referência: `re/analysis/ui/shots/02-lighting.png` (aba `Light Settings` › `Light`).
Nosso estado atual: grade de efeitos em largura total, prévia em faixa, brilho/velocidade
abaixo e rolagem. Diferente o bastante para o dono do produto cobrar paridade.

## Layout do original, medido na captura

Um cartão branco único, sem rolagem, dividido assim:

1. **Teclado desenhado** centralizado no topo do cartão, ocupando a largura, com o knob no
   canto superior direito e brilho lavanda sobre as teclas.
2. **Divisória horizontal** logo abaixo do teclado.
3. **Duas colunas** embaixo da divisória:
   - **Esquerda — `Light Effect`**: grade 5×4 de 20 botões; ativo em ciano, inativos em
     cinza-claro com texto cinza.
   - **Direita — `Light Edit`**, nesta ordem: `Color` (`Shining` / `Custom Color`),
     `Light Brightness` (slider com `Dark/0` e `Bright/4`), `Light Speed` (slider com
     `Slow/0` e `Fast/4`), `Light Play Mode` (dropdown).
4. **`Restore Factory Settings`** no rodapé direito, com ícone circular de reset.
5. Marca d'água `AI` no canto inferior direito (fora do nosso escopo).

Sliders: trilho fino com preenchimento ciano e botão circular branco; faixa 0–4, valores
inteiros, rótulo nos extremos. Não são estrelas.

## O que muda no nosso

- Deixar de empilhar seções: um cartão, teclado no topo, divisória, duas colunas.
- Mover `Brilho` e `Velocidade` para a coluna direita, com rótulo de extremo
  (`Escuro/0` … `Brilho/4`, `Lento/0` … `Rápido/4`) e slider 0–4.
- Manter `Shining` / `Cor personalizada` na coluna direita, na ordem do original.
- `Light Play Mode` como dropdown da coluna direita, último item.
- `Restaurar padrão` no rodapé direito com ícone circular — hoje ele recusa escrita, e a
  recusa continua, só que no lugar certo e com o motivo acessível.
- Presets, `Montar plano` e o cartão de prévia saem da dobra principal: viram barra de
  ação no rodapé do cartão (plano/confirmar) e item de diagnóstico (presets).
- Sem rolagem em 1440×960.

## Honestidade da prévia

O original pinta o teclado com o efeito escolhido. O mapa tecla→LED **existe** e é
medido: `royuan_codec::led_map::HE65_V2_SLOTS` (58 entradas do `0x8A`, índice do LED =
slot do keymap). A GUI casa o desenho com a tabela pelo uso HID — nunca pelo número do
slot — e pinta cada tecla com a cor própria da camada quando o rascunho tem uma; o resto
fica com a cor do efeito em lavagem uniforme. As teclas que a tabela medida não cobre
(Esc, Fn, G, W, T, Z, 8, `\`, `.`, Enter e os dois Alt) continuam no desenho, não são
editáveis e dizem o motivo ao clique. A antiga recusa "falta o mapa" foi vencida: o que
falta hoje é só **prova em hardware** da escrita `0x0C`, e ela aparece como aviso.

## Estado

- Layout entregue: cartão único, teclado no topo (desenho do fornecedor), divisória, duas
  colunas (`Efeito de luz` 5×4 / `Editar luz`), rodapé com plano e `Restaurar padrão`.
  Sem rolagem em 1440×960; a área útil medida é 1119×659 e o cartão precisa de 652.
- Camada por tecla: plano real de sete páginas `SAVE_CUSTOM_LAYER` (`0x0C`) a partir da
  camada lida (`LOAD_CUSTOM_LAYER`, `0x8C`), pelo mesmo backend de região que o
  backup/restore usa; Confirmar envia pelo writeflow e relê a camada.
- Pendente: ler de volta na placa a escrita da camada e decidir se a leitura `0x8A` deve
  cobrir as 12 teclas que hoje ficam fora da tabela (Enter, W, T, Z, 8, `\`, `.`, G, Esc,
  Fn e os dois Alt).

## Critério de aceite

- Em 1440×960 a tela inteira cabe sem rolagem, com teclado, grade e coluna direita visíveis.
- Ordem e rótulos iguais aos do original (traduzidos: `Efeito de luz`, `Editar luz`, `Cor`,
  `Brilho`, `Velocidade`, `Modo de reprodução`), com os ingleses preservados onde são nome
  de efeito.
- Slider de 0 a 4 com rótulo nos extremos, arrastável, e o mesmo valor que vai ao frame.
- `Restaurar padrão` presente no rodapé direito, com a recusa acessível.
- Teste de layout: as duas colunas cabem na largura útil e não há sobreposição; teste de que
  o valor do slider é o byte enviado.
- Captura nova em `/tmp` comparada com a original.
