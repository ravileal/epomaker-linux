//! Leitura dos comandos de estado: online, bateria, identidade, versões,
//! perfil, pareamento, long range e o push de status.
//!
//! Cada parser recebe a [`Response`] já com o eco conferido e lê os bytes pelos
//! índices absolutos que o vendor usa (`t.data[5]`, `t.data[9]`, …). A tabela
//! de cada campo está na documentação do item.

use crate::error::Error;
use crate::frame::Response;
use crate::opcodes::status_flags;

/// Estado do mouse atrás do dongle (`readDeviceOnLine`, `:79883`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Online {
    /// Byte 5 == 1 (`online: t.data[5] === 1`).
    pub awake: bool,
    /// Bytes 6, 7 e 8 (`rfAddress: [t.data[6], t.data[7], t.data[8]]`).
    pub rf_address: [u8; 3],
}

impl Online {
    /// `readDeviceOnLine` (`:79883`); a resposta precisa de pelo menos 9 bytes.
    pub fn parse(response: &Response) -> Result<Online, Error> {
        Ok(Online {
            awake: response.data(5)? == 1,
            rf_address: [response.data(6)?, response.data(7)?, response.data(8)?],
        })
    }
}

/// Bateria (`getBattery`, `:78691`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// Byte 5: porcentagem (`level: t.data[5]`). O vendor só aceita o valor
    /// como estado da UI quando é ≤ 100 (`e <= 100 && (U.mouseBattery = e)`,
    /// `:76986`).
    pub percent: u8,
    /// Byte 6 == 1 (`charging: t.data[6] === 1`).
    pub charging: bool,
    /// Bytes 7 e 8, big-endian (`voltage: t.data[7] << 8 | t.data[8]`).
    /// A unidade não está estabelecida — ver [`crate::UNKNOWNS`].
    pub voltage: u16,
}

impl Battery {
    /// `getBattery` (`:78691`); a resposta precisa de pelo menos 9 bytes.
    pub fn parse(response: &Response) -> Result<Battery, Error> {
        Ok(Battery {
            percent: response.data(5)?,
            charging: response.data(6)? == 1,
            voltage: u16::from_be_bytes([response.data(7)?, response.data(8)?]),
        })
    }

    /// O vendor descarta percentuais acima de 100 ao atualizar o estado da UI.
    pub fn is_plausible(&self) -> bool {
        self.percent <= 100
    }
}

/// Identidade devolvida por `EncryptionData` (`readEncryptionData`, `:79819`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// Byte 9.
    pub cid: u8,
    /// Byte 10.
    pub mid: u8,
    /// Byte 11.
    pub kind: u8,
}

impl Identity {
    /// `readEncryptionData` (`:79819`); precisa de 12 bytes.
    pub fn parse(response: &Response) -> Result<Identity, Error> {
        Ok(Identity {
            cid: response.data(9)?,
            mid: response.data(10)?,
            kind: response.data(11)?,
        })
    }
}

/// Versão de firmware ou de dongle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    /// Byte 5.
    pub major: u8,
    /// Byte 6.
    pub minor: u8,
}

impl Version {
    /// `readFirmwareVersion` (`:79832`) e `readDongleVersion` (`:79844`):
    /// major no byte 5, minor no byte 6, exibido como `v{major}.{minor:02x}`.
    pub fn parse(response: &Response) -> Result<Version, Error> {
        Ok(Version {
            major: response.data(5)?,
            minor: response.data(6)?,
        })
    }

    /// Formato de exibição do vendor (`v${n}.${r.toString(16).padStart(2,'0')}`).
    pub fn display(&self) -> String {
        format!("v{}.{:02x}", self.major, self.minor)
    }
}

/// Perfil atual (`getCurrentProfile`, `:78596`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Byte 5 quando o firmware suporta múltiplos perfis.
    pub index: u8,
    /// Falso quando o byte 1 da resposta é 1 — o vendor lê isso como
    /// "sem multi-perfil" e reporta o perfil 0.
    pub multi_profile: bool,
}

impl Profile {
    /// `getCurrentProfile` (`:78596`).
    pub fn parse(response: &Response) -> Result<Profile, Error> {
        if response.status == 1 {
            Ok(Profile {
                index: 0,
                multi_profile: false,
            })
        } else {
            Ok(Profile {
                index: response.data(5)?,
                multi_profile: true,
            })
        }
    }
}

/// Estado do pareamento (`getPairState`, `:78737`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairState {
    /// Byte 5 == 1.
    Pairing,
    /// Byte 5 == 3.
    Success,
    /// Byte 5 == 2 ou qualquer outro valor (o `default` do `switch` do vendor).
    Fail,
}

/// Resultado de `GetPairState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pairing {
    /// Estado.
    pub state: PairState,
    /// Byte 6: segundos restantes da janela.
    pub remaining_seconds: u8,
}

impl Pairing {
    /// `getPairState` (`:78737`).
    pub fn parse(response: &Response) -> Result<Pairing, Error> {
        let state = match response.data(5)? {
            1 => PairState::Pairing,
            3 => PairState::Success,
            _ => PairState::Fail,
        };
        Ok(Pairing {
            state,
            remaining_seconds: response.data(6)?,
        })
    }
}

/// Flags do push `StatusChanged` (comando 10, byte 5 —
/// `handleStatusChanged`, `:77009`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusPush {
    /// Bit 1.
    pub dpi_changed: bool,
    /// Bit 2.
    pub report_rate_changed: bool,
    /// Bit 4.
    pub config_changed: bool,
    /// Bit 8.
    pub dpi_light_changed: bool,
    /// Bit 32.
    pub decor_light_changed: bool,
    /// Bit 64.
    pub battery_changed: bool,
}

impl StatusPush {
    /// `handleStatusChanged` (`:77009`): `byteLength < 6` é ignorado.
    pub fn parse(response: &Response) -> Result<StatusPush, Error> {
        let flags = response.data(5)?;
        Ok(StatusPush {
            dpi_changed: flags & status_flags::DPI_CHANGED != 0,
            report_rate_changed: flags & status_flags::REPORT_RATE_CHANGED != 0,
            config_changed: flags & status_flags::CONFIG_CHANGED != 0,
            dpi_light_changed: flags & status_flags::DPI_LIGHT_CHANGED != 0,
            decor_light_changed: flags & status_flags::DECOR_LIGHT_CHANGED != 0,
            battery_changed: flags & status_flags::BATTERY_CHANGED != 0,
        })
    }
}

/// Long range (`getLongRangeMode`, `:78774`).
///
/// O vendor trata o byte 1 == 1 como "este firmware não tem long range"; aqui
/// isso vira [`Error::Unsupported`].
pub fn parse_long_range(response: &Response) -> Result<bool, Error> {
    if response.status == 1 {
        return Err(Error::Unsupported);
    }
    Ok(response.data(5)? == 1)
}

/// Modo do LED do dongle (`getDongleLEDMode`, `:78814`): byte 5.
pub fn parse_dongle_led_mode(response: &Response) -> Result<u8, Error> {
    response.data(5)
}
