//! Taxa de polling e o código de um byte do `SET_REPORT` (`0x04`).
//!
//! `_encodeReportRate` (`fde61d29.js:1@2774`) e `_decodedReportRate`
//! (`fde61d29.js:1@2592`) são a fonte dos dois sentidos.

/// Taxas que o `_encodeReportRate` conhece.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PollingRate {
    /// 125 Hz.
    Hz125,
    /// 250 Hz.
    Hz250,
    /// 500 Hz.
    Hz500,
    /// 1000 Hz.
    Hz1000,
    /// 2000 Hz (só em modelos que declaram 8K).
    Hz2000,
    /// 4000 Hz (só em modelos que declaram 8K).
    Hz4000,
    /// 8000 Hz (só em modelos que declaram 8K).
    Hz8000,
}

impl PollingRate {
    /// Valor em Hz.
    pub fn hz(self) -> u32 {
        match self {
            PollingRate::Hz125 => 125,
            PollingRate::Hz250 => 250,
            PollingRate::Hz500 => 500,
            PollingRate::Hz1000 => 1_000,
            PollingRate::Hz2000 => 2_000,
            PollingRate::Hz4000 => 4_000,
            PollingRate::Hz8000 => 8_000,
        }
    }

    /// Byte do frame: 125→8, 250→4, 500→2, 1000→1, 2k→132, 4k→130, 8k→129.
    pub fn code(self) -> u8 {
        match self {
            PollingRate::Hz125 => 8,
            PollingRate::Hz250 => 4,
            PollingRate::Hz500 => 2,
            PollingRate::Hz1000 => 1,
            PollingRate::Hz2000 => 132,
            PollingRate::Hz4000 => 130,
            PollingRate::Hz8000 => 129,
        }
    }

    /// Código de volta para a taxa; `None` para um byte desconhecido.
    pub fn from_code(code: u8) -> Option<PollingRate> {
        match code {
            8 => Some(PollingRate::Hz125),
            4 => Some(PollingRate::Hz250),
            2 => Some(PollingRate::Hz500),
            1 => Some(PollingRate::Hz1000),
            132 => Some(PollingRate::Hz2000),
            130 => Some(PollingRate::Hz4000),
            129 => Some(PollingRate::Hz8000),
            _ => None,
        }
    }

    /// `true` para 2k/4k/8k, que o vendor só oferece quando o modelo declara
    /// `isSupport8KPolling`; a política por modelo fica com o chamador.
    pub fn is_high_rate(self) -> bool {
        matches!(
            self,
            PollingRate::Hz2000 | PollingRate::Hz4000 | PollingRate::Hz8000
        )
    }
}
