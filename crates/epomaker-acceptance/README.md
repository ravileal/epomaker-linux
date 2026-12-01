# epomaker-accept

Harness de aceitação de hardware: transforma "achamos que funciona" em um
arquivo de prova que outra pessoa consegue conferir.

```console
$ epomaker-accept probe                      # enumera HID, resolve no catálogo, pergunta 0x8F
$ epomaker-accept run                        # imprime o plano e sai com 2 (nada é enviado)
$ epomaker-accept run --yes                  # executa a sequência e grava o proof
$ epomaker-accept run --simulate --yes       # idem, contra o teclado em memória
$ epomaker-accept verify epomaker-accept.proof.json
```

## A sequência

| # | passo | o que garante |
|---|---|---|
| 0 | `identify` | o `0x8F` respondeu (direto ou pelo relay do dongle) |
| 1 | `snapshot-initial` | todos os GETs documentados, com os que não responderam contados |
| 2 | gate | acima de `--max-unanswered`, recusa sem escrever |
| 3 | `backup-capture` | 8 perfis × 2 camadas × N páginas + luz, em memória |
| 4 | `backup-save` | arquivo do orquestrador, relido com o mesmo digest |
| 5 | `backup-portable` | `.epbak` versionado do `epomaker-backup`, decodificado e conferido |
| 6 | `write-slot` | **uma** escrita, num slot, com valor derivado do que foi lido |
| 7 | `read-back` | o valor escrito apareceu no fio |
| 8 | `restore` | o valor original voltou, e a página foi relida |
| 9 | `snapshot-final` + compare | imagem final byte a byte igual à inicial |
| 10 | `verify` | o arquivo gravado passa nas sete invariantes |

O valor de teste nunca é inventado do nada: se o slot tinha `Hid{usage}`, escreve
`Hid{0x04}` (ou `Hid{0x05}`); o restore devolve exatamente os quatro bytes lidos.

## O proof

```json
{
  "tool": "epomaker-accept", "schema": 1, "simulated": true,
  "board": { "usb": "3151:5038", "catalog_family": "royuan-yc500",
             "protocol_family": "yc500", "scope": "yc500", "variant": "yc500",
             "config_collection": "usage_page 0xffff / usage 2",
             "identify": { "opcode": 143, "answered": true, "via": "simulated" } },
  "snapshot": { "gets": 145, "answered": 145, "unanswered": [], "passes": 1 },
  "writes": [ { "region": "slot 12 do perfil 0 (camada base)", "opcode": 19,
                "before": [0,0,0,0], "probe": [0,0,5,0],
                "read_back": [0,0,5,0], "restored": [0,0,0,0],
                "byte_delta": 1, "read_back_status": "match",
                "restore_status": "match", "write_micros": 4961 } ],
  "steps": [ { "name": "snapshot-initial", "ok": true, "ms": 0,
               "reads": 145, "writes": 0, "opcodes": [137, 144, 135] } ],
  "opcodes_used": [143, 137, 144, 135, 19],
  "initial_image": { "bytes": 8071, "sha256": "b2c3…" },
  "final_image":   { "bytes": 8071, "sha256": "b2c3…" },
  "invariant": { "initial_equals_final": true, "writes": 1,
                 "writes_read_back": 1, "destructive_opcodes": [],
                 "single_write": true },
  "result": "pass"
}
```

`verify` não confia em `result` nem em `invariant`: recalcula o que pode e recusa
quando inicial ≠ final, quando uma escrita não tem leitura de volta, quando o
restore não voltou ao valor lido, quando há mais de uma escrita, ou quando
qualquer opcode do blocklist aparece (reset `0x02`/`0x01`, userpic `0x0C`, macro
`0x16`/`0x0B`) — em `writes`, em `steps` ou em `opcodes_used`.

## Códigos de saída

| código | significado |
|---|---|
| 0 | ok |
| 1 | falhou (sem hardware, identify mudo, proof inválido) |
| 2 | recusado: falta `--yes` |
| 3 | identidade ou variante de protocolo não resolvida |
| 4 | gate de snapshot, ou slot não endereçável |
| 64 | linha de comando inválida |

## Limites declarados

* O snapshot cobre `0x8F`, todas as páginas de keymap base e Fn, e `GET_LEDPARAM`
  — o estado que o restore devolve. Macro e userpic ficam fora porque o backup
  não os cobre.
* O yc500 transmite 504 dos 512 bytes por camada: os slots 126 e 127 entram como
  zero no arquivo portátil e ficam listados em `backup.unaddressable_slots`.
* O caminho HID real (`hidkey`) é exercitado por frames (cabeçalho e checksum)
  nos testes, não contra hardware: este repositório não tem placa na bancada.
