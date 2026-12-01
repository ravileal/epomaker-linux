# Plano de implementação (fase 3: codecs por família)

Quatro frentes em paralelo, cada uma num diretório isolado sob `re/impl/`. Nenhuma
toca `crates/`, `docs/` ou `re/vendor/`; a integração no workspace é feita depois,
por mim, com o sensor de cada uma já verde.

| Frente | Diretório | Crate | Cobre | Sensor de aceite |
|---|---|---|---|---|
| ROYUAN yc500 + gen2 | `re/impl/royuan/` | `royuan-codec` | keymap (slot, páginas, commit), LEDPARAM, macro, status do receptor | `cargo test` + fixtures byte-a-byte do doc e do bundle |
| QMK/VIA | `re/impl/via/` | `via-codec` | 21 comandos VIA, keymap em buffer, macro buffer, encoder | `cargo test` + round-trip e último chunk parcial |
| Variantes/colisões | `re/impl/variants/` | `protocol-variants` | 13 variantes, 220 nomes, mapa de colisão | `variants.json` com evidência arquivo:linha; `resolve()` recusa ambíguo |
| Sonix SN32F2xx | `re/impl/sonix/` | `sonix-codec` | perfil por descritor, LEDPARAM, keymap, páginas de cor, TFT 4096 | `cargo test` + fixtures dos repos upstream (MIT, com atribuição) |

## Critério de integração (o que precisa estar verdadeiro para entrar em `crates/`)

1. **Compila e testa** no próprio diretório: `cargo test --manifest-path re/impl/<frente>/Cargo.toml`.
2. **Fixture byte-a-byte**: cada encoder tem pelo menos uma saída conferida contra o
   doc público ou o bundle do fornecedor, citada no teste.
3. **Nenhum palpite silencioso**: quando o nome do comando é ambíguo entre variantes,
   a API devolve erro em vez de escolher um número.
4. **Nenhum acesso a hardware** no código da crate: transporte entra por trait.

## Ordem de merge

1. `protocol-variants` primeiro — é a trava de segurança que os outros consultam.
2. `royuan-codec` e `sonix-codec` (famílias com placa física disponível para prova).
3. `via-codec` (não precisa de placa: protocolo público, valida por fixtures).

## O que continua fora do escopo desta fase

- Escrita em teclado real (entra depois, com `backup → write → read-back → restore`).
- Famílias 睿联威 (0x2e3c) e Nex/YXT: só há SDK JS do fabricante, RE original.
- Bootloader/DFU de qualquer família.

## Sensor já implementado nesta fase

`epomaker snapshot VID PID` percorre **todos os comandos GET** nomeados da tabela do
fornecedor e emite um dossiê JSON por placa, sem saber o modelo. É o sensor de leitura
que cada codec novo tem de tornar verde.

## Resultado (fase 3 concluída)

| Frente | Testes | Estado |
|---|---|---|
| `royuan-codec` | 71 | keymap por páginas nas duas famílias, LEDPARAM/SLEDPARAM, macro, status do receptor |
| `via-codec` | 83 | 21 comandos, keymap em buffer com último chunk parcial, macro buffer |
| `protocol-variants` | 24 | 13 variantes, 525 linhas de tabela, 20 colisões de nome e 28 de valor |
| `sonix-codec` | 107 | perfil por descritor, LEDPARAM, keymap 56 B, 7 páginas de cor, TFT 4096, ACK |

Total no workspace: **294 testes em 22 suítes**. Nenhuma crate abre HID: transporte entra por trait.

Lacunas que continuam abertas, declaradas pelos próprios autores: leitura orquestrada de
keymap/macro no ROYUAN, macro bytecode não decodificado no VIA, keymap/macro da família B
no Sonix, e bootloader/DFU em todas.
