//! O conjunto de comandos do protocolo, com os nomes do próprio vendor.
//!
//! A enumeração `XA` do bundle (`re/vendor/bundle.pretty.js:76682`) tem 22
//! nomes. Cinco deles aparecem só na enumeração — nenhum leitor nem escritor no
//! bundle — e ficam em [`DOCUMENTED_ONLY`] em vez de virarem código inventado.

/// Comando do frame (byte 0 do frame, byte 0 de qualquer resposta).
///
/// Os valores são exatamente os da enumeração `XA`
/// (`re/vendor/bundle.pretty.js:76682`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cmd {
    /// 1 — `EncryptionData`. Payload de 8 bytes aleatórios; a resposta devolve
    /// `cid` / `mid` / `type` nos bytes 9, 10 e 11 do frame
    /// (`re/vendor/bundle.pretty.js:79827`).
    EncryptionData,
    /// 2 — `PCDriverStatus`. Payload `[1]` = driver connected, `[0]` =
    /// disconnected; the reply echoes it
    /// (`azaek/hrtz docs/PROTOCOL.md:46`; `zzy6-a/ScyroxTray README.md:138`).
    PcDriverStatus,
    /// 3 — `DeviceOnLine`. Byte 5 = 1 acordado, 0 dormindo; bytes 6..8 =
    /// endereço RF (`re/vendor/bundle.pretty.js:79883`).
    DeviceOnLine,
    /// 4 — `BatteryLevel`. Byte 5 = %, byte 6 = 1 carregando, bytes 7..8 =
    /// tensão big-endian (`re/vendor/bundle.pretty.js:78692`).
    BatteryLevel,
    /// 5 — `DongleEnterPair`. `len = 2` and three bytes written:
    /// `[5]=0 [6]=0 [7]=cid`, the CID outside the declared length, exactly as
    /// the vendor builds it (`azaek/hrtz docs/PROTOCOL.md:49`;
    /// `re/vendor/bundle.pretty.js:78712-78747`). See
    /// [`crate::pairing::enter_pair`].
    DongleEnterPair,
    /// 6 — `GetPairState`. Byte 5 = 1 pareando / 3 sucesso / outro falha,
    /// byte 6 = segundos restantes (`re/vendor/bundle.pretty.js:78757`).
    GetPairState,
    /// 7 — `WriteFlashData`. `addr` = offset, payload = bytes a gravar.
    WriteFlashData,
    /// 8 — `ReadFlashData`. Payload do pedido = `len` zeros; resposta devolve
    /// os bytes pedidos (`re/vendor/bundle.pretty.js:77602`).
    ReadFlashData,
    /// 9 — `ClearSetting`. Sem payload: volta aos padrões de fábrica
    /// (`resetMouse`, `re/vendor/bundle.pretty.js:78615`).
    ClearSetting,
    /// 10 — `StatusChanged`. Push do firmware; byte 5 é uma máscara de flags
    /// (`ZA`, `re/vendor/bundle.pretty.js:76685`).
    StatusChanged,
    /// 14 — `GetCurrentConfig`. Byte 5 = índice do perfil
    /// (`re/vendor/bundle.pretty.js:78596`).
    GetCurrentConfig,
    /// 15 — `SetCurrentConfig`. Payload de 1 byte com o perfil 0..=3.
    SetCurrentConfig,
    /// 18 — `ReadVersionID`. Bytes 5 e 6 = major e minor do firmware
    /// (`re/vendor/bundle.pretty.js:79832`).
    ReadVersionID,
    /// 20 — `SetDongleRGB`. Payload de 10 bytes: modo + 3 triplas RGB.
    SetDongleRgb,
    /// 21 — `GetDongleRGB`. Byte 5 = modo.
    GetDongleRgb,
    /// 22 — `SetLongRange`. Payload de 10 bytes, byte 0 = ligado/desligado.
    SetLongRange,
    /// 23 — `GetLongRange`. Byte 5 = ligado.
    GetLongRange,
    /// 24 — `SetDongleRGBBar`. Só existe na enumeração.
    SetDongleRgbBar,
    /// 25 — `GetDongleRGBBar`. Só existe na enumeração.
    GetDongleRgbBar,
    /// 29 — `GetDongleVersion`. Bytes 5 e 6 = major e minor do dongle
    /// (`re/vendor/bundle.pretty.js:79846`).
    GetDongleVersion,
    /// 44 — `SetDongle3RGB`. Só existe na enumeração.
    SetDongle3Rgb,
    /// 45 — `GetDongle3RGB`. Só existe na enumeração.
    GetDongle3Rgb,
}

impl Cmd {
    /// Todos os 22 comandos nomeados pelo vendor.
    pub const ALL: [Cmd; 22] = [
        Cmd::EncryptionData,
        Cmd::PcDriverStatus,
        Cmd::DeviceOnLine,
        Cmd::BatteryLevel,
        Cmd::DongleEnterPair,
        Cmd::GetPairState,
        Cmd::WriteFlashData,
        Cmd::ReadFlashData,
        Cmd::ClearSetting,
        Cmd::StatusChanged,
        Cmd::GetCurrentConfig,
        Cmd::SetCurrentConfig,
        Cmd::ReadVersionID,
        Cmd::SetDongleRgb,
        Cmd::GetDongleRgb,
        Cmd::SetLongRange,
        Cmd::GetLongRange,
        Cmd::SetDongleRgbBar,
        Cmd::GetDongleRgbBar,
        Cmd::GetDongleVersion,
        Cmd::SetDongle3Rgb,
        Cmd::GetDongle3Rgb,
    ];

    /// Comandos que este crate monta e interpreta.
    pub const IMPLEMENTED: [Cmd; 18] = [
        Cmd::EncryptionData,
        Cmd::PcDriverStatus,
        Cmd::DeviceOnLine,
        Cmd::BatteryLevel,
        Cmd::DongleEnterPair,
        Cmd::GetPairState,
        Cmd::WriteFlashData,
        Cmd::ReadFlashData,
        Cmd::ClearSetting,
        Cmd::StatusChanged,
        Cmd::GetCurrentConfig,
        Cmd::SetCurrentConfig,
        Cmd::ReadVersionID,
        Cmd::SetDongleRgb,
        Cmd::GetDongleRgb,
        Cmd::SetLongRange,
        Cmd::GetLongRange,
        Cmd::GetDongleVersion,
    ];

    /// Comandos que existem na enumeração do vendor e não têm corpo conhecido.
    pub const DOCUMENTED_ONLY: [Cmd; 4] = [
        Cmd::SetDongleRgbBar,
        Cmd::GetDongleRgbBar,
        Cmd::SetDongle3Rgb,
        Cmd::GetDongle3Rgb,
    ];

    /// Valor do byte 0 do frame.
    pub fn as_u8(self) -> u8 {
        match self {
            Cmd::EncryptionData => 1,
            Cmd::PcDriverStatus => 2,
            Cmd::DeviceOnLine => 3,
            Cmd::BatteryLevel => 4,
            Cmd::DongleEnterPair => 5,
            Cmd::GetPairState => 6,
            Cmd::WriteFlashData => 7,
            Cmd::ReadFlashData => 8,
            Cmd::ClearSetting => 9,
            Cmd::StatusChanged => 10,
            Cmd::GetCurrentConfig => 14,
            Cmd::SetCurrentConfig => 15,
            Cmd::ReadVersionID => 18,
            Cmd::SetDongleRgb => 20,
            Cmd::GetDongleRgb => 21,
            Cmd::SetLongRange => 22,
            Cmd::GetLongRange => 23,
            Cmd::SetDongleRgbBar => 24,
            Cmd::GetDongleRgbBar => 25,
            Cmd::GetDongleVersion => 29,
            Cmd::SetDongle3Rgb => 44,
            Cmd::GetDongle3Rgb => 45,
        }
    }

    /// Nome do comando como o vendor escreve (`XA.*`).
    pub fn vendor_name(self) -> &'static str {
        match self {
            Cmd::EncryptionData => "EncryptionData",
            Cmd::PcDriverStatus => "PCDriverStatus",
            Cmd::DeviceOnLine => "DeviceOnLine",
            Cmd::BatteryLevel => "BatteryLevel",
            Cmd::DongleEnterPair => "DongleEnterPair",
            Cmd::GetPairState => "GetPairState",
            Cmd::WriteFlashData => "WriteFlashData",
            Cmd::ReadFlashData => "ReadFlashData",
            Cmd::ClearSetting => "ClearSetting",
            Cmd::StatusChanged => "StatusChanged",
            Cmd::GetCurrentConfig => "GetCurrentConfig",
            Cmd::SetCurrentConfig => "SetCurrentConfig",
            Cmd::ReadVersionID => "ReadVersionID",
            Cmd::SetDongleRgb => "SetDongleRGB",
            Cmd::GetDongleRgb => "GetDongleRGB",
            Cmd::SetLongRange => "SetLongRange",
            Cmd::GetLongRange => "GetLongRange",
            Cmd::SetDongleRgbBar => "SetDongleRGBBar",
            Cmd::GetDongleRgbBar => "GetDongleRGBBar",
            Cmd::GetDongleVersion => "GetDongleVersion",
            Cmd::SetDongle3Rgb => "SetDongle3RGB",
            Cmd::GetDongle3Rgb => "GetDongle3RGB",
        }
    }

    /// Devolve o comando correspondente ao byte, se for um dos 22 nomeados.
    pub fn from_u8(byte: u8) -> Option<Cmd> {
        Cmd::ALL.iter().copied().find(|c| c.as_u8() == byte)
    }

    /// `true` quando o comando existe só na enumeração `XA`, sem corpo
    /// conhecido (ver [`crate::unsupported`]).
    pub fn documented_only(self) -> bool {
        Cmd::DOCUMENTED_ONLY.contains(&self)
    }
}

/// Flags do push `StatusChanged` (`ZA`, `re/vendor/bundle.pretty.js:76685`).
pub mod status_flags {
    /// 1 — DPI mudou.
    pub const DPI_CHANGED: u8 = 1;
    /// 2 — report rate mudou.
    pub const REPORT_RATE_CHANGED: u8 = 2;
    /// 4 — configuração/perfil mudou.
    pub const CONFIG_CHANGED: u8 = 4;
    /// 8 — LED de DPI mudou.
    pub const DPI_LIGHT_CHANGED: u8 = 8;
    /// 32 — luz decorativa mudou.
    pub const DECOR_LIGHT_CHANGED: u8 = 32;
    /// 64 — bateria mudou.
    pub const BATTERY_CHANGED: u8 = 64;
}
