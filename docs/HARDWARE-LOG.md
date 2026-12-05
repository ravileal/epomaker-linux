# Bancada — medições na HE65 V2 real

Placa: `3151:5030` HE65 V2, device id **3417** (0x00000d59), família resolvida `gen2`.
Sessão de 2026-12-05, **somente leitura**: nenhum frame de escrita foi enviado.

## O que respondeu

| comando | resultado |
|---|---|
| `epomaker identify 3151 5030` | `8f 59 0d 00 00 00 00 09 04` — device 3417, campos [7]=09 [8]=04 desconhecidos |
| `epomaker lighting 3151 5030 --get` | modo 4 (Wave), velocidade 2/4, brilho 4, cor `ff ff ff` (viaja `fa fa fa`), flags 8 |

## O que não respondeu

`LOAD_CUSTOM_LAYER 0x8C` (camada de cor por tecla) **não é atendido** por esta firmware.
Toda variante testada voltou como **eco** do próprio pedido, byte a byte:

| frame enviado | veredito |
|---|---|
| `8c 00 00` (cabeçalho v2, camada 0) | echo |
| `8c 01 00` (v2, camada 1) | echo |
| `8c 00 ff 00` (cabeçalho v1, camada 0) | echo |
| `8c 00 80 01 00` (v2 explícito) | echo |
| `8c 01 ff 00` (v1, camada 1) | echo |

Com `--family yc500` a resposta veio com opcode `0x00` em vez de `0x8c`, ou seja, também não é
a camada.

## Consequências para o produto

- Editor e **plano de cor por tecla** dependem de uma leitura bem-sucedida: com eco, a tela
  declara **"indisponível nesta firmware"** e o botão fica desabilitado com o motivo; o teclado
  continua desenhado com a lavagem do efeito.
- **Nenhuma escrita `0x0C`** foi enviada. Sem leitura não há verificação, e escrever às cegas
  numa placa que não pode ser replugada fica fora de questão.
- O canal não ficou surdo: depois dos testes, `0x07` e `0x8F` continuavam respondendo na mesma
  sessão.
- Se uma firmware futura responder os 378 bytes, o editor reabre sozinho — a decisão é por
  resultado de leitura, não por família presumida.
