//! Comandos básicos do mouse CH585 que faltavam: matriz inteira, os dois
//! sleeps, a macro de recuo e o bloco único de parâmetros.
//!
//! Fonte: `re/vendor/app_v4/resources/app/dist/js/960b540a.js`, a classe
//! `CommonMSCH585`. O frame é o mesmo de 64 bytes, com checksum `Bit7` em 7.
//!
//! | opcode | direção | frame | evidência |
//! |---|---|---|---|
//! | `0x01` | SET | `[0x01, perfil, página, 56 B]` ×2 | `960b540a.js@2352` |
//! | `0x06` | SET | `[0x06, lo, hi]` u16 LE | `960b540a.js@5625` |
//! | `0x07` | SET | `[0x07, lo, hi]` u16 LE | `960b540a.js@5910` |
//! | `0x09` | SET | `[0x09, perfil, página, len, último, 0, 0, ck, 56 B]` | `960b540a.js@6706` |
//! | `0x1F` | SET | `[0x1F, 0×7, perfil…], corpo a partir de 8` | `960b540a.js@9857` |
//! | `0x86` | GET | `[0x86]` → u16 LE nos bytes 1/2 | `960b540a.js@5774` |
//! | `0x87` | GET | `[0x87]` → u16 LE nos bytes 1/2 | `960b540a.js@6057` |
//! | `0x89` | GET | `[0x89, perfil, página]` | `960b540a.js@7453` |
//! | `0x9F` | GET | `[0x9F]` → 41 bytes de corpo | `960b540a.js@10243` |
//!
//! `SET_ALL_BUTTONS` manda **duas** páginas de 56 bytes (112 bytes de matriz);
//! não existe um frame único, como `960b540a.js@2352` mostra no laço `r<2`.
//!
//! Status de tudo: `IMPLEMENTADO NÃO TESTADO` — nenhum frame foi enviado a uma
//! placa.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::report_rate::PollingRate;

/// Tamanho da matriz de botões em bytes (16 teclas × 4 bytes).
pub const MATRIX_LEN: usize = 112;
/// Bytes por página da matriz (o corpo disponível no frame).
pub const MATRIX_PAGE_LEN: usize = 56;
/// Páginas em que a matriz é gravada.
pub const MATRIX_PAGES: u8 = 2;

/// Bytes úteis de uma página de macro de recuo (triplas `delay,x,y`).
pub const RECOIL_PAGE_LEN: usize = 56;
/// Páginas de leitura da macro de recuo (`for n<4`, `960b540a.js@7453`).
pub const RECOIL_READ_PAGES: u8 = 4;
/// Páginas máximas de escrita da macro de recuo (256 bytes / 56).
pub const RECOIL_WRITE_PAGES: u8 = 5;

fn check_profile(profile: u8) -> Result<(), Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Ok(())
}

/// `SET_ALL_BUTTONS` (`0x01`): duas páginas de 56 bytes.
///
/// `960b540a.js@2352`: `s[0]=1, s[1]=perfil`, laço `r<2` com `s[2]=página`.
/// Devolve os dois frames na ordem que o vendor envia (página 0, página 1).
pub fn set_all_buttons(profile: u8, matrix: &[u8; MATRIX_LEN]) -> Result<[Frame; 2], Error> {
    check_profile(profile)?;
    let page0 =
        Frame::with_raw_opcode(0x01, &[profile, 0], &matrix[..MATRIX_PAGE_LEN])?;
    let page1 =
        Frame::with_raw_opcode(0x01, &[profile, 1], &matrix[MATRIX_PAGE_LEN..])?;
    Ok([page0, page1])
}

/// `SET_24G_SLEEP_TIME` (`0x06`): `[0x06, lo, hi]`, u16 little-endian —
/// `960b540a.js@5625` (`t & 255`, `t >> 8`).
pub fn set_sleep_24g(ms: u16) -> Result<Frame, Error> {
    let [lo, hi] = ms.to_le_bytes();
    Frame::with_raw_opcode(0x06, &[lo, hi], &[])
}

/// `SET_BT_SLEEP_TIME` (`0x07`): `[0x07, lo, hi]` — `960b540a.js@5910`.
pub fn set_sleep_bt(ms: u16) -> Result<Frame, Error> {
    let [lo, hi] = ms.to_le_bytes();
    Frame::with_raw_opcode(0x07, &[lo, hi], &[])
}

/// `GET_24G_SLEEP_TIME` (`0x86`): `[0x86]` — `960b540a.js@5774`.
pub fn get_sleep_24g() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x86, &[], &[])
}

/// `GET_BT_SLEEP_TIME` (`0x87`): `[0x87]` — `960b540a.js@6057`.
pub fn get_sleep_bt() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x87, &[], &[])
}

/// Lê o u16 little-endian dos bytes 1 e 2 de uma resposta de sleep.
///
/// O vendor faz `t[1] | t[2] << 8` e não confere o eco (`960b540a.js@5774`);
/// aqui o eco é exigido para não aceitar um frame de outra família.
pub fn parse_sleep(opcode: u8, report: &Report) -> Result<u16, Error> {
    check_echo_and_len(opcode, report)?;
    Ok(u16::from_le_bytes([report[1], report[2]]))
}

/// `SET_RECOIL_MACRO` (`0x09`): uma página da macro de recuo.
///
/// Header do vendor: `[0x09, perfil, página, len, último]`; o restante do
/// cabeçalho é zero e o byte 7 é o checksum. `payload` são as triplas
/// `delay,x,y`, no máximo 56 bytes nesta página (`960b540a.js@6706`).
pub fn set_recoil_page(
    profile: u8,
    page: u8,
    payload: &[u8],
    last: bool,
) -> Result<Frame, Error> {
    check_profile(profile)?;
    if page >= RECOIL_WRITE_PAGES {
        return Err(Error::PageOutOfRange {
            page,
            max: RECOIL_WRITE_PAGES - 1,
        });
    }
    if payload.len() > RECOIL_PAGE_LEN {
        return Err(Error::PayloadOverflow {
            got: payload.len(),
            max: RECOIL_PAGE_LEN,
        });
    }
    let len = u8::try_from(payload.len()).expect("payload ≤ 56");
    Frame::with_raw_opcode(0x09, &[profile, page, len, u8::from(last)], payload)
}

/// `GET_RECOIL_MACRO` (`0x89`): `[0x89, perfil, página]` — `960b540a.js@7453`.
pub fn get_recoil(profile: u8, page: u8) -> Result<Frame, Error> {
    check_profile(profile)?;
    if page >= RECOIL_READ_PAGES {
        return Err(Error::PageOutOfRange {
            page,
            max: RECOIL_READ_PAGES - 1,
        });
    }
    Frame::with_raw_opcode(0x89, &[profile, page], &[])
}

/// `SET_ALL_PARAMS_0` (`0x1F`): o frame único de ajustes.
///
/// Corpo a partir do byte 8 (`960b540a.js@9857`):
///
/// ```text
/// 8 perfil · 9 debounce · 10 scrollUpTime
/// 11..12 sleep 24G u16 LE · 13..14 sleep BT u16 LE
/// 15 código de report rate · 16 silentHeight
/// 17 lineRepair · 18 waveRepair · 19 motionSync
/// 20..27 oito códigos de report rate
/// 40 key latency (按键低延时)
/// ```
///
/// O vendor **não** escreve ângulo, FPS 20K nem 8K real neste frame: eles
/// ficam zero. O builder também não os inventa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllParams0 {
    /// Perfil 0..=7.
    pub profile: u8,
    /// Debounce em ms.
    pub debounce: u8,
    /// Tempo de subida da roda.
    pub scroll_up_time: u8,
    /// Sleep no 2.4 GHz, u16.
    pub sleep_24g: u16,
    /// Sleep no Bluetooth, u16.
    pub sleep_bt: u16,
    /// Taxa atual.
    pub report_rate: PollingRate,
    /// Altura de lift-off.
    pub silent_height: u8,
    /// Correção de linha.
    pub line_repair: bool,
    /// Ripple control.
    pub wave_repair: bool,
    /// Motion sync.
    pub motion_sync: bool,
    /// As oito taxas da lista onboard.
    pub rates: [PollingRate; 8],
    /// Latência da tecla (byte 40).
    pub key_latency: u8,
}

impl AllParams0 {
    /// Valores neutros: perfil 0, tudo zero, todas as taxas em 125 Hz (o
    /// `?? 125` do decoder, `960b540a.js@10243`). Não é um default de fábrica;
    /// é só um ponto de partida tipado.
    pub fn neutral() -> AllParams0 {
        AllParams0 {
            profile: 0,
            debounce: 0,
            scroll_up_time: 0,
            sleep_24g: 0,
            sleep_bt: 0,
            report_rate: PollingRate::Hz125,
            silent_height: 0,
            line_repair: false,
            wave_repair: false,
            motion_sync: false,
            rates: [PollingRate::Hz125; 8],
            key_latency: 0,
        }
    }
}

/// Monta `SET_ALL_PARAMS_0` (`0x1F`).
pub fn set_all_params_0(params: &AllParams0) -> Result<Frame, Error> {
    check_profile(params.profile)?;
    let mut body = [0u8; 56];
    body[0] = params.profile;
    body[1] = params.debounce;
    body[2] = params.scroll_up_time;
    body[3..5].copy_from_slice(&params.sleep_24g.to_le_bytes());
    body[5..7].copy_from_slice(&params.sleep_bt.to_le_bytes());
    body[7] = params.report_rate.code();
    body[8] = params.silent_height;
    body[9] = u8::from(params.line_repair);
    body[10] = u8::from(params.wave_repair);
    body[11] = u8::from(params.motion_sync);
    for (i, rate) in params.rates.iter().enumerate() {
        body[12 + i] = rate.code();
    }
    body[32] = params.key_latency;
    Frame::with_raw_opcode(0x1F, &[], &body)
}

/// `GET_ALL_PARAMS_0` (`0x9F`): `[0x9F]` — `960b540a.js@10243`.
pub fn get_all_params_0() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x9F, &[], &[])
}

fn check_echo_and_len(opcode: u8, report: &Report) -> Result<(), Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)
}

/// Decodifica a resposta de `0x9F`.
pub fn parse_all_params_0(report: &Report) -> Result<AllParams0, Error> {
    check_echo_and_len(0x9F, report)?;
    let profile = report[8];
    check_profile(profile)?;
    let mut rates = [PollingRate::Hz125; 8];
    for (i, slot) in rates.iter_mut().enumerate() {
        let code = report[20 + i];
        *slot = PollingRate::from_code(code).ok_or(Error::UnknownRateCode(code))?;
    }
    let rate_code = report[15];
    Ok(AllParams0 {
        profile,
        debounce: report[9],
        scroll_up_time: report[10],
        sleep_24g: u16::from_le_bytes([report[11], report[12]]),
        sleep_bt: u16::from_le_bytes([report[13], report[14]]),
        report_rate: PollingRate::from_code(rate_code)
            .ok_or(Error::UnknownRateCode(rate_code))?,
        silent_height: report[16],
        line_repair: report[17] == 1,
        wave_repair: report[18] == 1,
        motion_sync: report[19] == 1,
        rates,
        key_latency: report[40],
    })
}
