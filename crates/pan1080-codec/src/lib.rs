//! `pan1080-codec` — builders puros da família de mouse Pan1080
//! (`type="mousePan1080"`, classe `CommonMsPan1080` no app v4).
//!
//! Setenta e um modelos do catálogo (53 `pan1080*`, 14 `pan1076*` e 4 sem
//! prefixo de silício) declaram `protoFamily: "pan1080.mouse
//! (CommonMsPan1080)"`; todos carregam o mesmo `familyChunk: fde61d29.js`.
//! Esta crate é o codec que faltava para eles: bytes puros, sem HID, sem
//! adivinhar modelo.
//!
//! ## Casca e checksum
//!
//! Feature report de 64 bytes, report ID 0, checksum `Bit7` no byte 7:
//! `___encodeCmd` (`index.e985458e.js:1@1782402`) faz
//! `a[7] = 255 - (soma(a[0..7]) & 255)` e completa qualquer frame com menos de
//! 9 bytes até 9. O comprimento enviado varia (9, 24 ou 64) e está em
//! [`frame::Frame::sent`]; [`frame::Frame::report`] devolve os 64 bytes do
//! feature report.
//!
//! ## As 18 linhas do mapa
//!
//! Fonte: `re/vendor/app_v4/resources/app/dist/js/fde61d29.js` (tabela
//! `FEA_CMD_*` em `:1@130`), extensões `bf925499.js`, `700c063d.js` e
//! `210f50c8.js`. `N` = linha 1 do chunk minificado; `@` = byte offset.
//!
//! | opcode | comando | frame | prova |
//! |---|---|---|---|
//! | `0x02` | `SET_RESERT` | `[0x02]` — **recusado** | `fde61d29.js:1@11838` |
//! | `0x04` | `SET_REPORT` | `[0x04, perfil, código]` | `fde61d29.js:1@7563` |
//! | `0x05` | `SET_PROFILE` | `[0x05, perfil]` | `fde61d29.js:1@7844` |
//! | `0x09` | `SET_KEYMATRIX` | `[0x09, perfil, 64, 0, página]` + 56 B | `fde61d29.js:1@8910` |
//! | `0x16` | `SET_MACRO_SIMPLE` | `[0x16, perfil, página, 56, último]` + 56 B | `fde61d29.js:1@9461` |
//! | `0x50` | `MOUSE_SET_KEYMATRIX` | `[0x50, perfil, índice]` + 4 B em 8..12 | `fde61d29.js:1@8368` |
//! | `0x53` | `MOUSE_SET_OPTIONPARAM0` | bloco de 64 B (perfil em 8, cores em 54..60) | `fde61d29.js:1@5045` |
//! | `0x54` | `MOUSE_SET_OPTIONPARAM1` | `[0x54, perfil, atual, contagem]` + X/Y/RGB | `fde61d29.js:1@7159` |
//! | `0x55` | `SET_DOWNCOUNT` | 24 B, valor no 8 (semântica não determinada) | `fde61d29.js:1@11988` |
//! | `0x60` | `SET_CONTROLRECOIL` | `[0x60, perfil, página, tamanho, último]` + 56 B | `fde61d29.js:1@10420` |
//! | `0x80` | `GET_REV` | `[0x80]` → versão u16 LE | `fde61d29.js:1@11446` |
//! | `0xAD` | `GETOLED_VERSION` | `[0xAD]` (no 8K é `getUSBVersion`) | `700c063d.js:1@184` |
//! | `0xD0` | `MOUSE_GET_KEYMATRIX` | `[0xD0, perfil]` | `fde61d29.js:1@9175` |
//! | `0xD3` | `MOUSE_GET_OPTIONPARAM0` | `[0xD3]` | `fde61d29.js:1@6006` |
//! | `0xD4` | `MOUSE_GET_OPTIONPARAM1` | `[0xD4, índice]` | `fde61d29.js:1@6821` |
//! | `0xD6` | `SET_WANGBA_RESET` | `[0xD6]` — **recusado** | `210f50c8.js:1@169` |
//! | `0xE0` | `GET_CONTROLRECOIL` | `[0xE0, perfil, página]` | `fde61d29.js:1@11186` |
//! | `0xF7` | `GET_DEVICE_IS_BOOT` | `[0xF7]` → bytes 7 e 8 iguais a 1 | `fde61d29.js:1@12152` |
//!
//! Dezesseis opcodes têm builder ([`commands`] e [`options`]); `0x02` e `0xD6`
//! só existem em [`refusals`], sem caminho de envio.
//!
//! ## Variantes
//!
//! * `bf925499.js:1@279` (`Pan1080_g182aj3311zc21_1k_1k_3311_3m`) dobra o
//!   debounce na escrita e divide na leitura. O builder recebe o byte cru; a
//!   variante multiplica antes, como o próprio vendor.
//! * `700c063d.js` (`CommonMs8KPan1080`) troca o papel de `0x80`/`0xAD`: no 8K,
//!   `0x80` é RF e `0xAD` é USB. O frame é o mesmo.
//! * `210f50c8.js` (`Mouse_pan1080_g62_3395_1k_8k`) acrescenta `0xD6`, recusado.
//!
//! ## Status
//!
//! `IMPLEMENTADO NÃO TESTADO`: o golden prova o frame, não o efeito. Nenhum
//! destes bytes foi enviado a um mouse Pan1080.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod commands;
pub mod error;
pub mod frame;
pub mod options;
pub mod parse;
pub mod rate;
pub mod refusals;

pub use catalog::{read_plan, Command, Direction, Kind, ReadStep, COMMANDS, REFUSED_OPCODES};
pub use commands::{
    get_device_is_boot, get_keymap, get_mouse_option0, get_mouse_option1, get_oled_version,
    get_recoil, get_version, set_downcount, set_key_simple, set_keymap_page, set_macro_page,
    set_profile, set_recoil_page, set_report_rate, DOWNCOUNT_FRAME_LEN, KEYMAP_PAGES, MACRO_PAGES,
    PAGE_LEN, RECOIL_READ_PAGES, RECOIL_WRITE_PAGES,
};
pub use error::Error;
pub use frame::{
    checksum, hex, Frame, Report, BODY_OFFSET, CHECKSUM_INDEX, MAX_BODY_LEN, MAX_HEADER_LEN,
    MIN_SENT_LEN, REPORT_LEN,
};
pub use options::{
    set_dpi_table, set_mouse_option0, DpiSlot, MouseOption0, OptionFlags, SleepTimers, DPI_SLOTS,
};
pub use parse::{parse_device_is_boot, parse_dpi_table, parse_version, DpiTable};
pub use rate::PollingRate;
pub use refusals::{is_refused, Refusal, REFUSED, SET_FACTORY_RESET, SET_MCU_RESET};
