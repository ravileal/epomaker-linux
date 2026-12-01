//! Report rate (polling rate): tabela `qk`/`Jk` do vendor.
//!
//! ```text
//! HZ_125: 8   HZ_250: 4   HZ_500: 2   HZ_1000: 1
//! HZ_2000: 132  HZ_4000: 130  HZ_8000: 129
//! ```
//!
//! `qk` está em `re/vendor/bundle.pretty.js:73823` e `Jk` (o inverso, código →
//! Hz) em `:73832`. O `SET_POLLING_RATE` escreve o código (`[0x08, code]`,
//! `:75625`) e o `GET_POLLING_RATE` lê o código do byte 1 e traduz por `Jk`
//! (`:75594`).

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::opcodes::Opcode;

/// Conjunto de taxas que o modelo aceita.
///
/// O vendor escolhe em `FA` (`re/vendor/bundle.pretty.js:75587`): com
/// `isSupport8KPolling` a lista é `Object.entries(Jk)` (125..8000); sem ele,
/// apenas a constante `PA` (1000/500/250/125 — `:75575`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RatePolicy {
    /// 1000 / 500 / 250 / 125 Hz (EPOMAKER Click, EM3, EM5).
    Standard,
    /// 8000 / 4000 / 2000 / 1000 / 500 / 250 / 125 Hz (EPOMAKER EM5 PRO,
    /// `isSupport8KPolling: !0` em `re/vendor/bundle.pretty.js:73739`).
    EightK,
}

impl RatePolicy {
    /// `true` quando a taxa está na lista que este modelo expõe.
    pub fn allows(self, rate: PollingRate) -> bool {
        match self {
            RatePolicy::Standard => matches!(
                rate,
                PollingRate::Hz125 | PollingRate::Hz250 | PollingRate::Hz500 | PollingRate::Hz1000
            ),
            RatePolicy::EightK => true,
        }
    }
}

/// Uma taxa de report, com o código de fio da tabela `qk`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PollingRate {
    /// `HZ_125 = 8`.
    Hz125,
    /// `HZ_250 = 4`.
    Hz250,
    /// `HZ_500 = 2`.
    Hz500,
    /// `HZ_1000 = 1`.
    Hz1000,
    /// `HZ_2000 = 132` (`0x84`).
    Hz2000,
    /// `HZ_4000 = 130` (`0x82`).
    Hz4000,
    /// `HZ_8000 = 129` (`0x81`).
    Hz8000,
}

impl PollingRate {
    /// Código escrito no byte 1 do `SET_POLLING_RATE` (`qk`).
    pub const fn code(self) -> u8 {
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

    /// Frequência em Hz.
    pub const fn hz(self) -> u32 {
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

    /// Intervalo em ms (`Jk` → `ms: 1e3 / hz`, `:75602`).
    pub const fn interval_ms(self) -> u32 {
        1_000 / self.hz()
    }

    /// Traduz o código recebido pela tabela `Jk`.
    pub const fn from_code(code: u8) -> Option<PollingRate> {
        Some(match code {
            8 => PollingRate::Hz125,
            4 => PollingRate::Hz250,
            2 => PollingRate::Hz500,
            1 => PollingRate::Hz1000,
            132 => PollingRate::Hz2000,
            130 => PollingRate::Hz4000,
            129 => PollingRate::Hz8000,
            _ => return None,
        })
    }

    /// Traduz Hz para a taxa da família.
    pub const fn from_hz(hz: u32) -> Option<PollingRate> {
        Some(match hz {
            125 => PollingRate::Hz125,
            250 => PollingRate::Hz250,
            500 => PollingRate::Hz500,
            1_000 => PollingRate::Hz1000,
            2_000 => PollingRate::Hz2000,
            4_000 => PollingRate::Hz4000,
            8_000 => PollingRate::Hz8000,
            _ => return None,
        })
    }

    /// Todas as taxas da família, do menor para o maior.
    pub const ALL: [PollingRate; 7] = [
        PollingRate::Hz125,
        PollingRate::Hz250,
        PollingRate::Hz500,
        PollingRate::Hz1000,
        PollingRate::Hz2000,
        PollingRate::Hz4000,
        PollingRate::Hz8000,
    ];
}

/// `GET_POLLING_RATE`: `[0x88]` — `re/vendor/bundle.pretty.js:75594`.
pub fn query() -> Frame {
    Frame::command(Opcode::GetPollingRate, &[]).expect("comando sem payload")
}

/// `SET_POLLING_RATE`: `[0x08, code]` — `re/vendor/bundle.pretty.js:75625`.
///
/// Recusa taxa fora da política do modelo antes de montar o frame (o vendor
/// devolve `Unsupported polling rate: ${e}Hz` — `:75648`).
pub fn set(rate: PollingRate, policy: RatePolicy) -> Result<Frame, Error> {
    if !policy.allows(rate) {
        return Err(Error::UnsupportedRate { hz: rate.hz() });
    }
    Frame::command(Opcode::SetPollingRate, &[rate.code()])
}

/// Lê o código do byte 1 da resposta e traduz por `Jk`.
///
/// O vendor cai para `hz: 0` quando o código é desconhecido (`Jk[n] ?? 0`,
/// `:75597`); aqui é erro, porque 0 Hz não é uma taxa.
pub fn parse(report: &Report) -> Result<PollingRate, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(Opcode::GetPollingRate)?;
    let code = report[1];
    PollingRate::from_code(code).ok_or(Error::UnknownRateCode(code))
}
