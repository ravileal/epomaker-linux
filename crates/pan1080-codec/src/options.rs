//! Os blocos de opções do mouse: `0x53` (parâmetros) e `0x54` (DPI).
//!
//! Leiaute lido de `setMouseOption0` (`fde61d29.js:1@5045`), `getMouseOption0`
//! (`:6006`), `setMouseOption1` (`:7159`) e `getMouseOption1` (`:6821`).

use crate::error::Error;
use crate::frame::Frame;
use crate::rate::PollingRate;

/// Slots de DPI que cabem no bloco `0x54` (X/Y/RGB de 8 bits por slot).
pub const DPI_SLOTS: usize = 8;

fn check_profile(profile: u8) -> Result<(), Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Ok(())
}

fn bit(value: bool) -> u16 {
    u16::from(value)
}

/// Flags de energia/luz: u16 little-endian em `e[12]`/`e[13]`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionFlags {
    /// Bit 0 — luz principal ligada (`lightOff ? 0 : 1`).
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

impl OptionFlags {
    /// u16 como o vendor compõe (`r = n | i<<1 | s<<2 | o<<3 | ...`).
    pub fn bits(self) -> u16 {
        bit(self.light_on)
            | (bit(self.wheel_light_on) << 1)
            | (bit(self.smooth) << 2)
            | (bit(self.led_select) << 3)
            | (bit(self.power_save) << 4)
    }
}

/// Os quatro tempos de sleep, na ordem de `_encodeSleep`
/// (`fde61d29.js:1@5045`): `time_bt`, `deepTime_bt`, `time_24`, `deepTime_24`,
/// cada um u16 little-endian em `e[40..48]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SleepTimers {
    /// Sleep no Bluetooth, em segundos.
    pub time_bt: u16,
    /// Deep sleep no Bluetooth.
    pub deep_time_bt: u16,
    /// Sleep no 2.4G.
    pub time_24: u16,
    /// Deep sleep no 2.4G.
    pub deep_time_24: u16,
}

impl Default for SleepTimers {
    /// Os padrões de `_decodedSleepBuf`: 120 s e 1680 s nos dois rádios.
    fn default() -> SleepTimers {
        SleepTimers {
            time_bt: 120,
            deep_time_bt: 1680,
            time_24: 120,
            deep_time_24: 1680,
        }
    }
}

/// O bloco `0x53` inteiro.
///
/// **Colisão do vendor, reproduzida**: o laço de cores de bateria escreve
/// `e[54..60]` e a linha seguinte faz `e[54] = FPS ? 1 : 0`, sobrescrevendo o R
/// da primeira cor. O builder mantém a ordem (cores, depois FPS), então
/// `battery_colors[0][0]` nunca chega ao fio — é o que o aparelho espera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseOption0 {
    /// Perfil 0..=7 (`e[8]`).
    pub profile: u8,
    /// Taxa atual (`e[9]`, código de [`PollingRate::code`]).
    pub report_rate: PollingRate,
    /// Debounce cru (`e[10]`). A variante `bf925499.js:1@279` dobra o valor
    /// antes de chamar; quem usa aquela variante multiplica aqui.
    pub debounce: u8,
    /// Flags de energia/luz (`e[12..14]`).
    pub flags: OptionFlags,
    /// `buttonChange` (byte 14), padrão 1 no vendor.
    pub button_change: u8,
    /// `wheelToButton` (byte 15), padrão 10.
    pub wheel_to_button: u8,
    /// `buttonToWheel` (byte 16), padrão 10.
    pub button_to_wheel: u8,
    /// Oito bytes de luz principal (`e[24..32]`).
    pub light: [u8; 8],
    /// Oito bytes de luz do logo (`e[32..40]`), zerados no vendor.
    pub logo_light: [u8; 8],
    /// Tempos de sleep (`e[40..48]`).
    pub sleep: SleepTimers,
    /// Sensibilidade X (byte 50), padrão 100.
    pub x_sensitivity: u8,
    /// Sensibilidade Y (byte 51), padrão 100.
    pub y_sensitivity: u8,
    /// Lift-off (byte 52), padrão 0.
    pub lift_cut_off: u8,
    /// Angle snap (byte 53), `angelSnap ? 1 : 0`.
    pub angle_snap: bool,
    /// Até duas cores de bateria em `e[54..60]` (o R da primeira é
    /// sobrescrito pelo flag de FPS).
    pub battery_colors: [[u8; 3]; 2],
    /// `FPS` no byte 54 (`e[54] = t.mp.FPS ? 1 : 0`).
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
            sleep: SleepTimers::default(),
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

/// `MOUSE_SET_OPTIONPARAM0` (`0x53`): bloco de 64 bytes de parâmetros.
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
    let sleep = [
        option.sleep.time_bt,
        option.sleep.deep_time_bt,
        option.sleep.time_24,
        option.sleep.deep_time_24,
    ];
    for (index, value) in sleep.iter().enumerate() {
        body[32 + index * 2..34 + index * 2].copy_from_slice(&value.to_le_bytes());
    }
    body[42] = option.x_sensitivity;
    body[43] = option.y_sensitivity;
    body[44] = option.lift_cut_off;
    body[45] = u8::from(option.angle_snap);
    for (index, rgb) in option.battery_colors.iter().enumerate() {
        body[46 + index * 3..49 + index * 3].copy_from_slice(rgb);
    }
    // Sobrescreve o R da primeira cor de propósito — ordem do vendor.
    body[46] = u8::from(option.fps);
    body[52] = u8::from(option.charging_switch);
    Frame::block(0x53, &[], &body)
}

/// Um estágio de DPI do bloco `0x54`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DpiSlot {
    /// Sensibilidade X (u16 em `8 + 2i`).
    pub x: u16,
    /// Sensibilidade Y (u16 em `24 + 2i`).
    pub y: u16,
    /// Cor RGB (3 bytes em `40 + 3i`).
    pub rgb: [u8; 3],
}

/// `MOUSE_SET_OPTIONPARAM1` (`0x54`): tabela de DPI.
///
/// Cabeçalho `[0x54, perfil, atual, contagem]`; X em `8 + 2i`, Y em `24 + 2i`,
/// RGB em `40 + 3i` (`setMouseOption1`, `fde61d29.js:1@7159`). O vendor força
/// `atual > 8 → 0`; aqui isso é erro tipado em vez de correção silenciosa.
pub fn set_dpi_table(profile: u8, current: u8, slots: &[DpiSlot]) -> Result<Frame, Error> {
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
    for (index, slot) in slots.iter().enumerate() {
        body[index * 2..index * 2 + 2].copy_from_slice(&slot.x.to_le_bytes());
        body[16 + index * 2..18 + index * 2].copy_from_slice(&slot.y.to_le_bytes());
        body[32 + index * 3..35 + index * 3].copy_from_slice(&slot.rgb);
    }
    Frame::block(0x54, &[profile, current, slots.len() as u8], &body)
}
