//! O mapa de registradores do firmware, como a enumeração `QA` do vendor
//! (`re/vendor/bundle.pretty.js:76688`).
//!
//! Não existe comando de "ler configuração X": tudo é leitura e escrita de
//! flash por endereço. O `addr` do frame (bytes 2 e 3) é esse offset. A maior
//! parte é 1 byte (com um byte de espelho quando é escrita), alguns blocos são
//! maiores: cada slot de DPI ocupa 4 bytes, cada tecla ocupa 4 bytes.

/// Offset do byte de report rate (`QA.ReportRate = 0`).
pub const REPORT_RATE: u16 = 0;
/// Offset de `dpiMax` (índice do último slot ativo, 1..=8) —
/// `QA.MaxDpi = 2`.
pub const MAX_DPI: u16 = 2;
/// Offset do `currentDpi` (índice do slot ativo, 0..=7) —
/// `QA.CurrentDpi = 4`.
pub const CURRENT_DPI: u16 = 4;
/// Offset do LOD (`QA.LOD = 10`).
pub const LOD: u16 = 10;
/// Base dos slots de DPI: 4 bytes cada, 8 slots (12..44) —
/// `QA.DpiValueBase = 12`.
pub const DPI_VALUE_BASE: u16 = 12;
/// Base das cores dos slots: 4 bytes cada, 8 slots (44..76) —
/// `QA.DpiColorBase = 44`.
pub const DPI_COLOR_BASE: u16 = 44;
/// Modo do LED de DPI (0..=2) — `QA.DpiLightMode = 76`.
pub const DPI_LIGHT_MODE: u16 = 76;
/// Brilho do LED de DPI (nível × 25) — `QA.DpiLightBrightness = 78`.
pub const DPI_LIGHT_BRIGHTNESS: u16 = 78;
/// Velocidade do LED de DPI (1..=5) — `QA.DpiLightSpeed = 80`.
pub const DPI_LIGHT_SPEED: u16 = 80;
/// Liga/desliga o LED de DPI — `QA.DpiLightSwitch = 82`.
pub const DPI_LIGHT_SWITCH: u16 = 82;
/// Base das 12 teclas: 4 bytes cada (96..144) — `QA.KeyFunctionBase = 96`.
pub const KEY_FUNCTION_BASE: u16 = 96;
/// Base da luz decorativa — `QA.DecorLightBase = 160`. Declarado no vendor e
/// sem leitor nem escritor no bundle: ver [`crate::UNKNOWNS`].
pub const DECOR_LIGHT_BASE: u16 = 160;
/// Liga/desliga da luz decorativa — `QA.DecorLightSwitch = 167`. Idem acima.
pub const DECOR_LIGHT_SWITCH: u16 = 167;
/// Debounce em ms — `QA.DebounceTime = 169`.
pub const DEBOUNCE_TIME: u16 = 169;
/// Motion sync — `QA.MotionSync = 171`.
pub const MOTION_SYNC: u16 = 171;
/// Sleep em unidades de 10 s — `QA.SleepTime = 173` e `Vj = 10`
/// (`:78235`).
pub const SLEEP_TIME: u16 = 173;
/// Correção de ângulo (line correction) — `QA.AngleCorrection = 175`.
pub const ANGLE_CORRECTION: u16 = 175;
/// Ripple control — `QA.Ripple = 177`.
pub const RIPPLE: u16 = 177;
/// `QA.MovingOff = 179`. Declarado no vendor, sem leitor nem escritor.
pub const MOVING_OFF: u16 = 179;
/// Always-fire ligado/desligado — `QA.PerformanceState = 181`.
pub const PERFORMANCE_STATE: u16 = 181;
/// Always-fire em segundos / 10 — `QA.PerformanceTime = 183`.
pub const PERFORMANCE_TIME: u16 = 183;
/// Modo do sensor, 0 = LP, 1 = HP — `QA.SensorMode = 185`.
pub const SENSOR_MODE: u16 = 185;
/// Ângulo do angle tune, byte com sinal — `QA.AngleTune = 189`.
pub const ANGLE_TUNE: u16 = 189;
/// Liga/desliga do angle tune — `QA.AngleTuneState = 191`.
pub const ANGLE_TUNE_STATE: u16 = 191;
/// Sensor a 20 000 fps — `QA.SensorFPS20K = 225`.
pub const SENSOR_FPS_20K: u16 = 225;
/// Debounce do wheel — `QA.WheelDebounceTime = 227`. Sem leitor no bundle.
pub const WHEEL_DEBOUNCE_TIME: u16 = 227;
/// Debounce de release — `QA.DebounceReleaseTime = 229`. Sem leitor no bundle.
pub const DEBOUNCE_RELEASE_TIME: u16 = 229;

/// Base dos blocos de atalho: 32 bytes por tecla (`$A.ShortcutBase = 256`).
pub const SHORTCUT_BASE: u16 = 256;
/// Bytes por bloco de atalho (`$A.ShortcutBase + e * 32` — `:79264`).
pub const SHORTCUT_BLOCK: u16 = 32;
/// Base dos macros: 384 bytes por macro (`$A.MacroBase = 768` e
/// `MacroBase + e.id * 384` — `:76690`, `:79624`).
pub const MACRO_BASE: u16 = 768;
/// Bytes por macro (`e.id * 384` — `:79624`).
pub const MACRO_BLOCK: u16 = 384;

/// Fim do espaço de configuração que `readPage`/`writePage` aceitam
/// (`e + t > 256` é `RangeError` — `:77603`).
pub const CONFIG_SPACE: usize = 256;

/// Quantidade de slots de DPI (`Rj = 8` — `:77987`).
pub const DPI_SLOTS: u8 = 8;

/// Quantidade de teclas na tabela de botões (`keyNo` 0..=11 — `:79168`).
pub const BUTTONS: u8 = 12;

/// Quantidade de perfis (`profile must be 0..3` — `:78544`).
pub const PROFILES: u8 = 4;

/// Offset do slot `index` de DPI.
pub fn dpi_value_offset(index: u8) -> u16 {
    DPI_VALUE_BASE + index as u16 * 4
}

/// Offset da cor do slot `index` de DPI.
pub fn dpi_color_offset(index: u8) -> u16 {
    DPI_COLOR_BASE + index as u16 * 4
}

/// Offset da tecla `index` (4 bytes: tipo, parâmetro alto, parâmetro baixo,
/// checksum).
pub fn button_offset(index: u8) -> u16 {
    KEY_FUNCTION_BASE + index as u16 * 4
}
