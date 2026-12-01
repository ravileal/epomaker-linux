# Evidência — os 13 comandos "impossíveis"

Uma linha por comando. `doc` = upstream publica os bytes; `impossível` = busca
auditável sem resultado. Detalhe e layout completo em
[`re/analysis/upstream/REPORT.md`](../re/analysis/upstream/REPORT.md).

| # | Comando | Família | Evidência | Citação |
|---|---|---|---|---|
| 1 | BLE `0xFEFE` | Sonix 0x0C45 | impossível | gha `PROTOCOL.md:17` "no vendor interface"; ak820 `PROTOCOL.md:22` |
| 2 | ISO keymap indexes | Sonix B (0xFF13) | impossível | ak820 `MACOS-800A.md:139` "ISO key left of Z (slot 98) has no LED index" |
| 3 | Device-info 0xFF13 | Sonix B | impossível | f108 `hid-protocol.md:142` "No State Query Commands" |
| 4 | 2.4 GHz macro/luz (`05 10`) | Sonix 0x0C45 (0xFDFD) | doc | f108 `hid-protocol.md:399`; f108 `macro-protocol.md:165`; gha `receptor-24g.md:29` |
| 5 | FeatureFf13 / ordem 576 B | Sonix B | doc (ANSI) | gha `PROTOCOL.md:78`; f108 `key-map.md:146` |
| 6 | `SET/GET_LED_PARAM` 0x17/0x97 | CH585 | impossível | vendor `bundle:73819` (só enum); 0x17/0x97 é AUTOOS em sharkfin `PROTOCOL.md:154` |
| 7 | Pareamento (cmds 5/6) | oemsdk 16 B (**não** CH585) | doc + vendor | hrtz `PROTOCOL.md:49`; vendor `bundle:78712` |
| 8 | Checksum no dongle | CH585 | impossível | vendor `bundle:45089`; shark-deck `mouse-gearhub.md:28` (b7 é eco) |
| 9 | `PCDriverStatus` (2) | oemsdk/Compx | doc | hrtz `PROTOCOL.md:46`; ScyroxTray `README.md:138` |
| 10 | `Set/GetDongleRGBBar` (24/25) | oemsdk/Compx | impossível | vendor `bundle:76682`; família só publica 0x14/0x15 (hrtz `:63`) |
| 11 | `Set/GetDongle3RGB` (44/45) | oemsdk/Compx | impossível | vendor `bundle:76682`; ausente em todas as fontes Compx |
| 12 | Sensor 3955, slot 6 B | oemsdk/Compx | doc | compx-tray `protocol.md:55,72`; hrtz `PROTOCOL.md:159` |
| 13 | Unidade da tensão | oemsdk/Compx | doc + captura | compx-tray `protocol.md:28` "mV (BE)"; ScyroxTray `README.md:147` `0F 6E → 3950 mV` |

**Seis fechados por documentação:** 4, 5, 7, 9, 12, 13 — e, de brinde, o par
0x14/0x15 que já estava implementado. **Sete seguem impossíveis:** 1, 2, 3, 6,
8, 10, 11.

## Implementável agora

- **4** — lighting e macro sem fio, com o enquadramento
  `[0]=0 [1]=ordem [2]=len [3]=bloco [4..]=dados` (ordem `05` luz, `09` macro).
  Duas variantes de receptor: 32 B com soma no byte 31, ou 64 B sem soma.
- **5** — keymap da família B **em layout ANSI**: slot = `key_index`, 144 slots
  de 4 bytes, tabela completa publicada.
- **9** — `PCDriverStatus`: `len 1`, `01` conectado / `00` desconectado.
- **12** — estágio de DPI de 6 bytes do PAW3955, `0x1B00 + 6i`.
- **13** — tensão em mV, big-endian, bytes 7..8.
- **7** — só no enquadramento oemsdk de 16 bytes (já implementado); para CH585
  não existe.

## Não implementável (e por quê, em uma frase)

- **1** — Bluetooth não expõe coleção de fornecedor em nenhum dos três projetos
  que testaram a placa.
- **2** — a tabela do fornecedor é ANSI e o slot 98 é Ctrl direito no ANSI:
  derivar ISO por deslocamento erraria todas as teclas seguintes.
- **3** — a família B é write-only fora do ACK; não há comando de leitura de
  estado em documento algum.
- **6** — 0x17/0x97 é LED só nesta enumeração; nas outras famílias o mesmo
  opcode é auto-OS ou long-range, então não há payload a herdar.
- **8** — o byte 7 da resposta é o checksum do pedido ecoado, não um checksum
  próprio: validar ali rejeita resposta boa.
- **10**, **11** — só o nome na enumeração; a família documenta o par sem barra
  e nada liga os dois formatos.
