//! Status e identidade: bateria, `GET_VERSION_ID`, firmware e perfil.
//!
//! Diferente de DPI, estes comandos cabem no cabeçalho: o vendor só olha o
//! byte 1 (e, no `GET_VERSION_ID`, até o byte 7) da resposta
//! (`re/vendor/bundle.pretty.js:73928`).

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::opcodes::Opcode;

/// `GET_BATTERY`: `[0x8A]`; resposta = byte 1 em porcentagem —
/// `re/vendor/bundle.pretty.js:75207` (`battery: t?.[1] ?? 0`).
pub fn battery_query() -> Frame {
    Frame::command(Opcode::GetBattery, &[]).expect("comando sem payload")
}

/// Porcentagem de bateria da resposta de `GET_BATTERY`.
///
/// O vendor não valida a faixa nem o eco do opcode aqui; aqui o eco é exigido
/// (um frame de status do dongle também começa com 0x01/0x00 e seria aceito
/// como "1%").
pub fn parse_battery(report: &Report) -> Result<u8, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(Opcode::GetBattery)?;
    Ok(report[1])
}

/// `GET_VERSION_ID`: `[0x8F]` — `re/vendor/bundle.pretty.js:75096`.
pub fn device_info_query() -> Frame {
    Frame::command(Opcode::GetVersionId, &[]).expect("comando sem payload")
}

/// Identidade lida de `GET_VERSION_ID` (`re/vendor/bundle.pretty.js:75099`):
/// `deviceId = (b4 << 24 | b3 << 16 | b2 << 8 | b1) >>> 0`, `mode = b5`,
/// `deviceType = b6`, `numField = b7`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// ID de 32 bits montado dos bytes 1..=4 (little-endian).
    pub device_id: u32,
    /// Byte 5 (`mode`).
    pub mode: u8,
    /// Byte 6 (`deviceType`).
    pub device_type: u8,
    /// Byte 7 (`numField`).
    pub num_field: u8,
    /// Os quatro bytes crus do ID, na ordem do fio.
    pub id_bytes: [u8; 4],
}

impl DeviceInfo {
    /// Bytes 5 e 6 lidos como BCD de firmware.
    ///
    /// **Ambíguo no vendor**: `EA.getFirmwareVersion`
    /// (`re/vendor/bundle.pretty.js:75155`) usa a *mesma* resposta de
    /// `GET_VERSION_ID` e trata o byte 5 como `versionMinor` e o 6 como
    /// `versionMajor`, enquanto `EA.getMouseInfo` (`:75096`) trata os mesmos
    /// bytes como `mode` e `deviceType`. Não há como decidir pelos bytes; está
    /// na lista de desconhecidos do README.
    pub fn firmware_bcd(&self) -> u16 {
        ((self.device_type as u16) << 8) | self.mode as u16
    }

    /// String de exibição do vendor: `V{major:x}{minor:02x}`
    /// (`re/vendor/bundle.pretty.js:75173`).
    pub fn firmware_string(&self) -> String {
        format!("V{:x}{:02x}", self.device_type, self.mode)
    }
}

/// Decodifica `GET_VERSION_ID`.
pub fn parse_device_info(report: &Report) -> Result<DeviceInfo, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(Opcode::GetVersionId)?;
    let id_bytes = [report[1], report[2], report[3], report[4]];
    let device_id = (report[4] as u32) << 24
        | (report[3] as u32) << 16
        | (report[2] as u32) << 8
        | report[1] as u32;
    Ok(DeviceInfo {
        device_id,
        mode: report[5],
        device_type: report[6],
        num_field: report[7],
        id_bytes,
    })
}

/// `GET_PROFILE`: `[0x82]` — `re/vendor/bundle.pretty.js:75034`.
pub fn profile_query() -> Frame {
    Frame::command(Opcode::GetProfile, &[]).expect("comando sem payload")
}

/// Perfil atual, do byte 1 (`profile: t?.[1] ?? 0`, `:75040`).
pub fn parse_profile(report: &Report) -> Result<u8, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(Opcode::GetProfile)?;
    let profile = report[1];
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Ok(profile)
}

/// `SET_PROFILE`: `[0x02, profile]` — `re/vendor/bundle.pretty.js:75002`.
///
/// O vendor recusa antes de enviar: `Profile must be 0-7, got ${e}`
/// (`:74998`).
pub fn set_profile(profile: u8) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Frame::command(Opcode::SetProfile, &[profile])
}

/// `RESET_MOUSE`: `[0x0E]` — `re/vendor/bundle.pretty.js:75070`.
///
/// Nota: a camada v2 antiga (`Xk.resetMouse`, `:73903`) manda `[2]`, que é o
/// mesmo número de `SET_PROFILE`. A camada v2-real desta família manda
/// `RESET_MOUSE` (14); é o valor usado aqui.
///
/// Este é o **único** reset do CH585: reinicia o mouse e ele volta a
/// enumerar. Não existe opcode de restaurar padrão de fábrica, do sensor ou do
/// ponteiro — os botões "重置" da UI reescrevem o valor normal (`0x18` para
/// ângulo, `0x10` para DPI). O app v4 chama o mesmo `[0x0E]` em `reset`
/// (`960b540a.js:1@7639`) e espera [`RESET_SETTLE_MS`] antes do próximo frame.
pub fn reset() -> Frame {
    Frame::command(Opcode::ResetMouse, &[]).expect("comando sem payload")
}

/// Espera que o vendor aplica depois de [`reset`]: `vendorSleep(300)`
/// (`960b540a.js:1@7639`). É política de transporte; o frame não a carrega.
pub const RESET_SETTLE_MS: u64 = 300;

/// Mágica do bootloader: `[0x7F, 55 AA 55 AA]` —
/// `re/vendor/bundle.pretty.js:75241`.
pub const BOOTLOADER_MAGIC: [u8; 4] = [0x55, 0xAA, 0x55, 0xAA];

/// `ENTER_BOOTLOADER`.
pub fn enter_bootloader() -> Frame {
    Frame::command(Opcode::EnterBootloader, &BOOTLOADER_MAGIC).expect("payload fixo de 4 bytes")
}
