//! Builders puros dos dezesseis comandos de envio da família Pan1080.
//!
//! Cada função só monta bytes. Faixa validada onde o vendor valida; onde ele
//! não valida, o valor passa cru e o `doc` diz isso. Nada abre HID.
//!
//! Os dois opcodes da blocklist (`0x02` reset de MCU e `0xD6` reset de fábrica)
//! não têm builder: eles vivem em [`crate::refusals`], só como comentário.

use crate::error::Error;
use crate::frame::Frame;
use crate::rate::PollingRate;

/// Bytes úteis por página de keymap/macro/recuo.
pub const PAGE_LEN: usize = 56;
/// Páginas do keymap (`for o<2`, `fde61d29.js:1@8910`).
pub const KEYMAP_PAGES: u8 = 2;
/// Páginas da macro (`for s<5`, `fde61d29.js:1@9461`).
pub const MACRO_PAGES: u8 = 5;
/// Páginas de escrita do recuo (`ceil(256/56)`).
pub const RECOIL_WRITE_PAGES: u8 = 5;
/// Páginas de leitura do recuo (`for i<4`, `fde61d29.js:1@11186`).
pub const RECOIL_READ_PAGES: u8 = 4;
/// Tamanho do frame de `SET_DOWNCOUNT` (`new Uint8Array(24)`,
/// `fde61d29.js:1@11988`).
pub const DOWNCOUNT_FRAME_LEN: usize = 24;

fn check_profile(profile: u8) -> Result<(), Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Ok(())
}

fn check_page(page: u8, pages: u8) -> Result<(), Error> {
    if page >= pages {
        return Err(Error::PageOutOfRange {
            page,
            max: pages - 1,
        });
    }
    Ok(())
}

/// `FEA_CMD_SET_REPORT` (`0x04`): `[0x04, perfil, código]`
/// (`setReportRate`, `fde61d29.js:1@7563`).
pub fn set_report_rate(profile: u8, rate: PollingRate) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::command(0x04, &[profile, rate.code()])
}

/// `FEA_CMD_SET_PROFILE` (`0x05`): `[0x05, perfil]`
/// (`setCurrentProfile`, `fde61d29.js:1@7844`).
pub fn set_profile(profile: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::command(0x05, &[profile])
}

/// `FEA_CMD_SET_KEYMATRIX` (`0x09`): uma página de 56 bytes do keymap.
///
/// `[0x09, perfil, 64, 0, página]` + 56 bytes. O `64`/`0` são constantes do
/// vendor (`s[2]=64, s[3]=0`), não o tamanho do bloco.
pub fn set_keymap_page(profile: u8, page: u8, data: &[u8; PAGE_LEN]) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, KEYMAP_PAGES)?;
    Frame::block(0x09, &[profile, 64, 0, page], data)
}

/// `FEA_CMD_SET_MACRO_SIMPLE` (`0x16`): uma página de 56 bytes da macro.
///
/// `[0x16, perfil, página, 56, último]` + 56 bytes (`_setMacro`,
/// `fde61d29.js:1@9461`).
pub fn set_macro_page(
    profile: u8,
    page: u8,
    data: &[u8; PAGE_LEN],
    last: bool,
) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, MACRO_PAGES)?;
    Frame::block(0x16, &[profile, page, PAGE_LEN as u8, u8::from(last)], data)
}

/// `FEA_CMD_MOUSE_SET_KEYMATRIX` (`0x50`): uma tecla.
///
/// `[0x50, perfil, índice]` e a função de 4 bytes em `8..12`
/// (`fde61d29.js:1@8368`). O índice vai cru: o vendor não valida.
pub fn set_key_simple(profile: u8, index: u8, action: [u8; 4]) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::block(0x50, &[profile, index], &action)
}

/// `FEA_CMD_SET_DOWNCOUNT` (`0x55`): frame de 24 bytes, valor no byte 8.
///
/// `setCountDown`, `fde61d29.js:1@11988`. **Semântica não determinada**: o
/// mesmo `85` aparece como `GET_DOWNCOUNT` na tabela do vendor, então o que o
/// valor conta (sleep, desligamento, timer) não está estabelecido. O checksum
/// cobre só `0x55` — o valor em 8 fica fora da soma, porque o `___encodeCmd`
/// sempre soma `0..7`.
pub fn set_downcount(value: u8) -> Result<Frame, Error> {
    let mut body = [0u8; DOWNCOUNT_FRAME_LEN - crate::frame::BODY_OFFSET];
    body[0] = value;
    Frame::new(0x55, &[], &body, DOWNCOUNT_FRAME_LEN)
}

/// `FEA_CMD_SET_CONTROLRECOIL` (`0x60`): uma página da tabela de recuo.
///
/// `[0x60, perfil, página, tamanho, último]` + página de 56 bytes
/// (`_setGun`, `fde61d29.js:1@10420`). O vendor calcula o byte `tamanho` a
/// partir da última trinca não-zero da tabela inteira; aqui o chamador entrega
/// a página já recortada e o builder grava `payload.len()`.
pub fn set_recoil_page(profile: u8, page: u8, payload: &[u8], last: bool) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, RECOIL_WRITE_PAGES)?;
    if payload.len() > PAGE_LEN {
        return Err(Error::BodyTooLong {
            got: payload.len(),
            max: PAGE_LEN,
        });
    }
    Frame::block(
        0x60,
        &[profile, page, payload.len() as u8, u8::from(last)],
        payload,
    )
}

/// `FEA_CMD_GET_REV` (`0x80`): pede a versão.
///
/// Na base é a versão USB; no 8K (`700c063d.js:1@184` troca o papel) o mesmo
/// frame é `getRFVersion`. Builder único: os bytes são idênticos.
pub fn get_version() -> Result<Frame, Error> {
    Frame::command(0x80, &[])
}

/// `FEA_CMD_GETOLED_VERSION` (`0xAD`): pede a versão.
///
/// A base declara `getOledVersion` vazio; o 8K manda o mesmo `173` como
/// `getUSBVersion` (`700c063d.js:1@184`), então quem responde (painel ou USB)
/// não está separado. O frame é o mesmo.
pub fn get_oled_version() -> Result<Frame, Error> {
    Frame::command(0xAD, &[])
}

/// `FEA_CMD_MOUSE_GET_KEYMATRIX` (`0xD0`): `[0xD0, perfil]`
/// (`_getKeyMatrix`, `fde61d29.js:1@9175`).
pub fn get_keymap(profile: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    Frame::command(0xD0, &[profile])
}

/// `FEA_CMD_MOUSE_GET_OPTIONPARAM0` (`0xD3`): `[0xD3]`
/// (`getMouseOption0`, `fde61d29.js:1@6006`).
pub fn get_mouse_option0() -> Result<Frame, Error> {
    Frame::command(0xD3, &[])
}

/// `FEA_CMD_MOUSE_GET_OPTIONPARAM1` (`0xD4`): `[0xD4, índice]`
/// (`getMouseOption1`, `fde61d29.js:1@6821`). Índice cru: o vendor não valida.
pub fn get_mouse_option1(index: u8) -> Result<Frame, Error> {
    Frame::command(0xD4, &[index])
}

/// `FEA_CMD_GET_CONTROLRECOIL` (`0xE0`): `[0xE0, perfil, página]`
/// (`getGun`, `fde61d29.js:1@11186`).
pub fn get_recoil(profile: u8, page: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    check_page(page, RECOIL_READ_PAGES)?;
    Frame::command(0xE0, &[profile, page])
}

/// `GET_DEVICE_IS_BOOT` (`0xF7`): `[0xF7]`
/// (`getDeviceIsBoot`, `fde61d29.js:1@12152`).
pub fn get_device_is_boot() -> Result<Frame, Error> {
    Frame::command(0xF7, &[])
}
