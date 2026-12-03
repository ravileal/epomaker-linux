//! Pan1080 — a outra pilha de mouse do app v4 (`type="mousePan1080"`).
//!
//! Fonte: `re/vendor/app_v4/resources/app/dist/js/fde61d29.js` (classe
//! `CommonMsPan1080`, tabela `FEA_CMD_*` em `@130`), com as subclasses
//! `700c063d.js` (`CommonMs8KPan1080`) e `bf925499.js`
//! (`Pan1080_g182aj3311zc21_1k_1k_3311_3m`).
//!
//! O frame é a mesma casca de 64 bytes com checksum `Bit7` em 7
//! (`index.e985458e.js` `___encodeCmd`); só a tabela de opcodes muda.
//!
//! | opcode | direção | frame | evidência |
//! |---|---|---|---|
//! | `0x04` | SET | `[0x04, perfil, código]` | `fde61d29.js@7789` |
//! | `0x05` | SET | `[0x05, perfil]` | `fde61d29.js@7955` |
//! | `0x09` | SET | `[0x09, perfil, 64, 0, página]` + 56 B | `fde61d29.js@9087` |
//! | `0x16` | SET | `[0x16, perfil, página, 56, último]` + 56 B | `fde61d29.js@9813` |
//! | `0x50` | SET | `[0x50, perfil, índice]` + 4 B em 8..11 | `fde61d29.js@8477` |
//! | `0x53` | SET | bloco de 64 B de opções | `fde61d29.js@5951` |
//! | `0x54` | SET | `[0x54, perfil, atual, contagem]` + tabela de DPI | `fde61d29.js@7508` |
//! | `0x60` | SET | `[0x60, perfil, página, len, último]` + 56 B | `fde61d29.js@10952` |
//! | `0x80` | GET | `[0x80]` → versão u16 LE | `fde61d29.js@11490` |
//! | `0xD0` | GET | `[0xD0, perfil]` | `fde61d29.js@9290` |
//! | `0xD3` | GET | `[0xD3]` | `fde61d29.js@6052` |
//! | `0xD4` | GET | `[0xD4, índice]` | `fde61d29.js@6867` |
//! | `0xE0` | GET | `[0xE0, perfil, página]` | `fde61d29.js@11342` |
//! | `0xF7` | GET | `[0xF7]` → bytes 7 e 8 iguais a 1 | `fde61d29.js@12242` |
//!
//! ## Variantes
//!
//! * `bf925499.js` dobra o debounce na escrita (`(e.debounce ?? 1) * 2`) e
//!   divide na leitura. O builder recebe o byte cru; quem usa aquela variante
//!   multiplica antes, como o próprio vendor faz. Não há flag por modelo aqui.
//! * `700c063d.js` troca o papel do `0x80` e do `0xAD`: no 8K, `0x80` é
//!   `getRFVersion` e `0xAD` é `getUSBVersion`; na base, `0x80` é
//!   `getUSBVersion`. O frame é o mesmo — só muda quem responde.
//!
//! ## Recusas
//!
//! `0x02` (`reset`, reinicia a MCU — `fde61d29.js@11884`) e `0xD6`
//! (`getWangBaReset`, reset de fábrica — `210f50c8.js@242`) não têm builder,
//! por política. O bloco de boot da tela (`0x30`/`0x31`/`0x32`,
//! `0xB0`/`0xB1`/`0xB2`) também não. Nenhum caminho de envio existe para eles.
//!
//! Status de tudo: `IMPLEMENTADO NÃO TESTADO`.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::report_rate::PollingRate;

/// Bytes úteis por página de keymap/macro/recuo.
pub const PAGE_LEN: usize = 56;
/// Páginas do keymap (`for o<2`, `fde61d29.js@9087`).
pub const KEYMAP_PAGES: u8 = 2;
/// Páginas da macro (`for s<5`, `fde61d29.js@9813`).
pub const MACRO_PAGES: u8 = 5;
/// Páginas de escrita do recuo (`ceil(256/56)`).
pub const RECOIL_WRITE_PAGES: u8 = 5;
/// Páginas de leitura do recuo (`for i<4`, `fde61d29.js@11342`).
pub const RECOIL_READ_PAGES: u8 = 4;
/// Slots de DPI que cabem no bloco `0x54`.
pub const DPI_SLOTS: usize = 8;

fn check_profile(profile: u8) -> Result<(), Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Ok(())
}

fn check_page(page: u8, max: u8) -> Result<(), Error> {
    if page >= max {
        return Err(Error::PageOutOfRange { page, max: max - 1 });
    }
    Ok(())
}

/// `SET_REPORT` (`0x04`): `[0x04, perfil, código]` — `fde61d29.js@7789`.
///
/// Códigos iguais aos do CH585 (`_encodeReportRate`): 1000→1, 500→2, 250→4,
/// 125→8, e o 8K acrescenta 2k→132, 4k→130, 8k→129.
pub fn set_report_rate(profile: u8, rate: PollingRate) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::with_raw_opcode(0x04, &[profile, rate.code()], &[])
}

/// `SET_PROFILE` (`0x05`): `[0x05, perfil]` — `fde61d29.js@7955`.
pub fn set_profile(profile: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::with_raw_opcode(0x05, &[profile], &[])
}

/// `SET_KEYMATRIX` (`0x09`): uma página de 56 bytes do keymap.
///
/// Header `[0x09, perfil, 64, 0, página]` — o `64` é constante no vendor
/// (`s[2]=64`, `s[3]=0`), não o tamanho do bloco.
pub fn set_keymap_page(
    profile: u8,
    page: u8,
    data: &[u8; PAGE_LEN],
) -> Result<Frame, Error> {
    self::check_profile(profile)?;
    check_page(page, KEYMAP_PAGES)?;
    Frame::with_raw_opcode(0x09, &[profile, 64, 0, page], data)
}

/// `SET_MACRO_SIMPLE` (`0x16`): uma página de 56 bytes da macro.
pub fn set_macro_page(
    profile: u8,
    page: u8,
    data: &[u8; PAGE_LEN],
    last: bool,
) -> Result<Frame, Error> {
    self::check_profile(profile)?;
    check_page(page, MACRO_PAGES)?;
    Frame::with_raw_opcode(
        0x16,
        &[profile, page, PAGE_LEN as u8, u8::from(last)],
        data,
    )
}

/// `MOUSE_SET_KEYMATRIX` (`0x50`): uma tecla.
///
/// Header `[0x50, perfil, índice]`, função de 4 bytes em 8..11
/// (`fde61d29.js@8477`).
pub fn set_key_simple(
    profile: u8,
    index: u8,
    action: [u8; 4],
) -> Result<Frame, Error> {
    self::check_profile(profile)?;
    Frame::with_raw_opcode(0x50, &[profile, index], &action)
}

/// Flags do bloco de opções (`o[12..13]`, u16 little-endian).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionFlags {
    /// Bit 0 — luz ligada (`lightOff ? 0 : 1`).
    pub light_on: bool,
    /// Bit 1 — luz da roda.
    pub wheel_light_on: bool,
    /// Bit 2 — movimento suave.
    pub smooth: bool,
    /// Bit 3 — seleção de LED.
    pub led_select: bool,
    /// Bit 4 — economia de energia.
    pub power_save: bool,
}

fn bit(value: bool) -> u16 {
    if value { 1 } else { 0 }
}

impl OptionFlags {
    /// u16 como o vendor compõe (`r = …`, `fde61d29.js@5951`).
    pub fn bits(self) -> u16 {
        bit(self.light_on)
            | (bit(self.wheel_light_on) << 1)
            | (bit(self.smooth) << 2)
            | (bit(self.led_select) << 3)
            | (bit(self.power_save) << 4)
    }
}

/// Bloco `0x53`/`0xD3` de opções do mouse.
///
/// O leiaute é o do `setMouseOption0` (`fde61d29.js@5951`). `light` e
/// `logo_light` ficam crus porque o encoder de cor/efeito é outro bloco do
/// vendor (`_encodeLight`) e não faz parte dos 14 opcodes desta onda.
///
/// **Colisão do vendor**: o laço de cores de bateria escreve em `54..59` e
/// logo depois `o[54] = FPS ? 1 : 0` sobrescreve o R da primeira cor. O builder
/// reproduz essa ordem (cores e depois FPS), então o byte 54 é o flag de FPS,
/// não uma cor. Está documentado em vez de "corrigido": o aparelho espera o
/// que o vendor manda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseOption0 {
    /// Perfil 0..=7.
    pub profile: u8,
    /// Taxa atual.
    pub report_rate: PollingRate,
    /// Debounce cru (a variante `bf925499` dobra antes de chamar).
    pub debounce: u8,
    /// Flags de energia/luz.
    pub flags: OptionFlags,
    /// `buttonChange` (byte 14).
    pub button_change: u8,
    /// `wheelToButton` (byte 15).
    pub wheel_to_button: u8,
    /// `buttonToWheel` (byte 16).
    pub button_to_wheel: u8,
    /// Oito bytes de luz principal (24..31).
    pub light: [u8; 8],
    /// Oito bytes de luz do logo (32..39), zerados no vendor.
    pub logo_light: [u8; 8],
    /// Quatro u16 little-endian: `time_bt`, `deepTime_bt`, `time_24`,
    /// `deepTime_24` (`_encodeSleep`, `fde61d29.js`).
    pub sleep: [u16; 4],
    /// Sensibilidade X (byte 50).
    pub x_sensitivity: u8,
    /// Sensibilidade Y (byte 51).
    pub y_sensitivity: u8,
    /// Lift-off (byte 52).
    pub lift_cut_off: u8,
    /// Angle snap (byte 53).
    pub angle_snap: bool,
    /// Até duas cores de bateria RGB em 54..59 (o R da primeira é
    /// sobrescrito pelo flag de FPS).
    pub battery_colors: [[u8; 3]; 2],
    /// `FPS` no byte 54 (`t.mp.FPS ? 1 : 0`).
    pub fps: bool,
    /// `chargingSwitch` no byte 60.
    pub charging_switch: bool,
}

impl Default for MouseOption0 {
    fn default() -> MouseOption0 {
        MouseOption0 {
            profile: 0,
            report_rate: PollingRate::Hz1000,
            debounce: 0,
            flags: OptionFlags::default(),
            button_change: 1,
            wheel_to_button: 10,
            button_to_wheel: 10,
            light: [0u8; 8],
            logo_light: [0u8; 8],
            sleep: [0u16; 4],
            x_sensitivity: 100,
            y_sensitivity: 100,
            lift_cut_off: 0,
            angle_snap: false,
            battery_colors: [[0u8; 3]; 2],
            fps: false,
            charging_switch: false,
        }
    }
}

/// `MOUSE_SET_OPTIONPARAM0` (`0x53`): o bloco de 64 bytes.
pub fn set_mouse_option0(option: &MouseOption0) -> Result<Frame, Error> {
    check_profile(option.profile)?;
    let mut body = [0u8; 56];
    body[0] = option.profile;
    body[1] = option.report_rate.code();
    body[2] = option.debounce;
    body[3] = 0;
    body[4..6].copy_from_slice(&option.flags.bits().to_le_bytes());
    body[6] = option.button_change;
    body[7] = option.wheel_to_button;
    body[8] = option.button_to_wheel;
    body[9] = 255;
    body[10] = 8;
    body[16..24].copy_from_slice(&option.light);
    body[24..32].copy_from_slice(&option.logo_light);
    for (i, value) in option.sleep.iter().enumerate() {
        body[32 + i * 2..34 + i * 2].copy_from_slice(&value.to_le_bytes());
    }
    body[42] = option.x_sensitivity;
    body[43] = option.y_sensitivity;
    body[44] = option.lift_cut_off;
    body[45] = u8::from(option.angle_snap);
    for (i, rgb) in option.battery_colors.iter().enumerate() {
        body[46 + i * 3..49 + i * 3].copy_from_slice(rgb);
    }
    body[46] = u8::from(option.fps);
    body[52] = u8::from(option.charging_switch);
    Frame::with_raw_opcode(0x53, &[], &body)
}

/// Um estágio de DPI do bloco `0x54`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PanDpiSlot {
    /// Sensibilidade X.
    pub x: u16,
    /// Sensibilidade Y.
    pub y: u16,
    /// Cor RGB.
    pub rgb: [u8; 3],
}

/// `MOUSE_SET_OPTIONPARAM1` (`0x54`): a tabela de DPI.
///
/// Header `[0x54, perfil, atual, contagem]`; X em `8+2i`, Y em `24+2i`, RGB em
/// `40+3i` (`fde61d29.js@7508`). O vendor força `atual > 8 → 0`; aqui isso é
/// erro tipado em vez de correção silenciosa.
pub fn set_mouse_option1(
    profile: u8,
    current: u8,
    slots: &[PanDpiSlot],
) -> Result<Frame, Error> {
    check_profile(profile)?;
    if slots.len() > DPI_SLOTS {
        return Err(Error::ValueOutOfRange {
            field: "DPI slots",
            value: slots.len() as i32,
            min: 0,
            max: DPI_SLOTS as i32,
        });
    }
    if current as usize > DPI_SLOTS {
        return Err(Error::ValueOutOfRange {
            field: "current DPI slot",
            value: current as i32,
            min: 0,
            max: DPI_SLOTS as i32,
        });
    }
    let mut body = [0u8; 56];
    for (i, slot) in slots.iter().enumerate() {
        body[i * 2..i * 2 + 2].copy_from_slice(&slot.x.to_le_bytes());
        body[16 + i * 2..18 + i * 2].copy_from_slice(&slot.y.to_le_bytes());
        body[32 + i * 3..35 + i * 3].copy_from_slice(&slot.rgb);
    }
    let count = slots.len() as u8;
    Frame::with_raw_opcode(0x54, &[profile, current, count], &body)
}

/// `SET_CONTROLRECOIL` (`0x60`): uma página da tabela de recuo.
pub fn set_recoil_page(
    profile: u8,
    page: u8,
    payload: &[u8],
    last: bool,
) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, RECOIL_WRITE_PAGES)?;
    if payload.len() > PAGE_LEN {
        return Err(Error::PayloadOverflow {
            got: payload.len(),
            max: PAGE_LEN,
        });
    }
    Frame::with_raw_opcode(
        0x60,
        &[profile, page, payload.len() as u8, u8::from(last)],
        payload,
    )
}

/// `GET_REV` (`0x80`): `[0x80]`.
///
/// Na base é a versão USB; no 8K (`700c063d.js`) o mesmo frame é
/// `getRFVersion`. Um builder só, porque o frame é idêntico.
pub fn get_version_0x80() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x80, &[], &[])
}

/// `MOUSE_GET_KEYMATRIX` (`0xD0`): `[0xD0, perfil]`.
pub fn get_keymap(profile: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::with_raw_opcode(0xD0, &[profile], &[])
}

/// `MOUSE_GET_OPTIONPARAM0` (`0xD3`): `[0xD3]`.
pub fn get_mouse_option0() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xD3, &[], &[])
}

/// `MOUSE_GET_OPTIONPARAM1` (`0xD4`): `[0xD4, índice]`.
pub fn get_mouse_option1(index: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xD4, &[index], &[])
}

/// `GET_CONTROLRECOIL` (`0xE0`): `[0xE0, perfil, página]`.
pub fn get_recoil(profile: u8, page: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, RECOIL_READ_PAGES)?;
    Frame::with_raw_opcode(0xE0, &[profile, page], &[])
}

/// `GET_DEVICE_IS_BOOT` (`0xF7`): `[0xF7]`.
pub fn get_device_is_boot() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xF7, &[], &[])
}

fn check(opcode: u8, report: &Report) -> Result<(), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)
}

/// Versão da resposta de `0x80` (ou `0xAD` no 8K).
///
/// `fde61d29.js@11490`: `t[2] << 8 | t[1]` — u16 little-endian; zero é
/// "não informado" (`if (e !== 0) return e`).
pub fn parse_version(opcode: u8, report: &Report) -> Result<Option<u16>, Error> {
    check(opcode, report)?;
    let version = u16::from_le_bytes([report[1], report[2]]);
    Ok((version != 0).then_some(version))
}

/// Resposta de `GET_DEVICE_IS_BOOT`: `t[7] == 1 && t[8] == 1`
/// (`fde61d29.js@12242`).
pub fn parse_device_is_boot(report: &Report) -> Result<bool, Error> {
    check(0xF7, report)?;
    Ok(report[7] == 1 && report[8] == 1)
}
