# pan1080-codec

Builders puros da família de mouse Pan1080 (`type="mousePan1080"`, classe
`CommonMsPan1080`) do app v4. Cobre as 18 linhas Pan1080 de
`docs/PROTOCOL-MAP.md`: 16 têm builder de envio, 2 são recusadas por política
(`0x02` reset de MCU e `0xD6` reset de fábrica) e não têm caminho de envio.

- Casca: feature report de 64 bytes, checksum `Bit7` no byte 7
  (`index.e985458e.js@1782402`, offset de byte).
- Fontes: `fde61d29.js` (base), `bf925499.js` (debounce dobrado),
  `700c063d.js` (8K troca `0x80`/`0xAD`), `210f50c8.js` (`0xD6`).
- Testes: golden byte a byte (`tests/golden.rs`), prova dos offsets no vendor
  (`tests/evidence.rs`), faixas e blocklist (`tests/validation.rs`).

Nada abre HID. Status de todos os comandos: **IMPLEMENTADO NÃO TESTADO** — o
golden prova o frame, não o efeito.
