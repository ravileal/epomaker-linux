//! A fronteira com o hardware: só um trait de dois métodos.
//!
//! O vendor usa feature report nos dois sentidos, com report ID 0 e payload de
//! 64 bytes (`sendFeatureReport(this.reportId, ...)`,
//! `re/vendor/bundle.pretty.js:3549`; `receiveFeatureReport(this.reportId)`,
//! `:3569`). Esses dois verbos são o trait inteiro — nada de `hidapi` aqui.

use crate::dpi::{self, DpiBlock, DpiRange};
use crate::error::Error;
use crate::frame::{Frame, Report};
use crate::info::{self, DeviceInfo};
use crate::macro_slots;
use crate::receiver_led::{self, DongleReceiverLed, ReceiverLed};
use crate::report_rate::{self, PollingRate, RatePolicy};

/// Um canal de feature reports de 64 bytes.
///
/// Implementações reais ficam fora deste crate (HID do sistema, um dongle TCP
/// de teste, um gravador de fixtures); o codec só conhece estes dois verbos.
pub trait Transport {
    /// Escreve um frame de 64 bytes (feature report de saída).
    fn send(&mut self, frame: &Frame) -> Result<(), Error>;

    /// Lê o próximo frame de 64 bytes (feature report de entrada).
    fn recv(&mut self) -> Result<Report, Error>;
}

/// Fala o protocolo CH585 sobre um [`Transport`].
///
/// Guarda as duas políticas que mudam por modelo: a faixa de DPI e o conjunto
/// de report rates.
pub struct Device<T: Transport> {
    transport: T,
    dpi_range: DpiRange,
    rates: RatePolicy,
}

impl<T: Transport> Device<T> {
    /// Mouse com a faixa do EPOMAKER Click e política `Standard`.
    pub fn new(transport: T) -> Device<T> {
        Device {
            transport,
            dpi_range: DpiRange::CH585_CLICK,
            rates: RatePolicy::Standard,
        }
    }

    /// Troca a faixa de DPI (EM3 32000, EM5 16000, EM5 PRO 40000).
    pub fn with_dpi_range(mut self, range: DpiRange) -> Device<T> {
        self.dpi_range = range;
        self
    }

    /// Troca a política de report rate (`EightK` só no EM5 PRO).
    pub fn with_rate_policy(mut self, policy: RatePolicy) -> Device<T> {
        self.rates = policy;
        self
    }

    /// Faixa de DPI em uso.
    pub fn dpi_range(&self) -> DpiRange {
        self.dpi_range
    }

    /// Política de report rate em uso.
    pub fn rate_policy(&self) -> RatePolicy {
        self.rates
    }

    /// Transporte de baixo (para reconfigurar ou inspecionar).
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Transporte de baixo, mutável.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Consome o `Device` devolvendo o transporte.
    pub fn into_transport(self) -> T {
        self.transport
    }

    fn query(&mut self, frame: Frame) -> Result<Report, Error> {
        self.transport.send(&frame)?;
        self.transport.recv()
    }

    /// Bateria em porcentagem (`GET_BATTERY`).
    pub fn battery(&mut self) -> Result<u8, Error> {
        let report = self.query(info::battery_query())?;
        info::parse_battery(&report)
    }

    /// Identidade (`GET_VERSION_ID`).
    pub fn device_info(&mut self) -> Result<DeviceInfo, Error> {
        let report = self.query(info::device_info_query())?;
        info::parse_device_info(&report)
    }

    /// Perfil atual 0..=7 (`GET_PROFILE`).
    pub fn profile(&mut self) -> Result<u8, Error> {
        let report = self.query(info::profile_query())?;
        info::parse_profile(&report)
    }

    /// Troca de perfil (`SET_PROFILE`).
    pub fn set_profile(&mut self, profile: u8) -> Result<(), Error> {
        self.transport.send(&info::set_profile(profile)?)
    }

    /// Report rate atual (`GET_POLLING_RATE`).
    pub fn polling_rate(&mut self) -> Result<PollingRate, Error> {
        let report = self.query(report_rate::query())?;
        report_rate::parse(&report)
    }

    /// Report rate (`SET_POLLING_RATE`), recusando taxa fora da política.
    pub fn set_polling_rate(&mut self, rate: PollingRate) -> Result<(), Error> {
        self.transport.send(&report_rate::set(rate, self.rates)?)
    }

    /// Bloco de DPI do perfil (`GET_SENSOR_DPI`).
    pub fn dpi(&mut self, profile: u8) -> Result<DpiBlock, Error> {
        let report = self.query(dpi::query(profile)?)?;
        dpi::parse(&report)
    }

    /// Grava o bloco de DPI (`SET_SENSOR_DPI`), validando faixa e passo.
    pub fn set_dpi(&mut self, profile: u8, block: &DpiBlock) -> Result<(), Error> {
        let frame = dpi::set(profile, block, Some(&self.dpi_range))?;
        self.transport.send(&frame)
    }

    /// Uma página de macro (`GET_MACRO`).
    pub fn macro_page(&mut self, id: u8, page: u8) -> Result<Report, Error> {
        self.query(macro_slots::get_page(id, page)?)
    }

    /// Grava uma página de macro (`SET_MACRO`).
    pub fn set_macro_page(
        &mut self,
        id: u8,
        page: u8,
        chunk: &[u8],
        last: bool,
    ) -> Result<(), Error> {
        self.transport
            .send(&macro_slots::set_page(id, page, chunk, last)?)
    }

    /// Grava a macro inteira, página por página, como o `saveMacro` do vendor.
    pub fn set_macro_blob(
        &mut self,
        id: u8,
        blob: &[u8; macro_slots::MACRO_BYTES],
    ) -> Result<(), Error> {
        for frame in macro_slots::set_blob(id, blob)? {
            self.transport.send(&frame)?;
        }
        Ok(())
    }

    /// `RESET_MOUSE` — volta aos padrões de fábrica.
    pub fn reset(&mut self) -> Result<(), Error> {
        self.transport.send(&info::reset())
    }

    /// LED do receptor (`SET_RECEIVER_LED`, 0x19) — `Lk` do vendor.
    pub fn set_receiver_led(&mut self, led: &ReceiverLed) -> Result<(), Error> {
        self.transport.send(&led.encode()?)
    }

    /// LED do receptor (`GET_RECEIVER_LED`, 0x99) — `Ik` do vendor.
    pub fn receiver_led(&mut self) -> Result<ReceiverLed, Error> {
        let report = self.query(receiver_led::get_request())?;
        ReceiverLed::decode(&report)
    }

    /// LED do receptor no leiaute do dongle CH585 do app v4.
    pub fn set_receiver_led_dongle(&mut self, led: &DongleReceiverLed) -> Result<(), Error> {
        self.transport.send(&led.encode()?)
    }

    /// `RESET_RECEIVER_LED` (0x1A) — o frame de um byte, sem checksum, que o
    /// dongle do app v4 manda.
    pub fn reset_receiver_led(&mut self) -> Result<(), Error> {
        self.transport.send(&receiver_led::reset_request())
    }

    // RECUSA: `ENTER_BOOTLOADER` (0x7F, mágica 55 AA 55 AA) não tem método
    // público neste transporte. `docs/PROTOCOL-MAP.md` §6: entrada de
    // bootloader fica fora de escopo porque um byte errado deixa a placa sem
    // resposta. O frame continua em `info::enter_bootloader()` **como dado**
    // (golden/conformance leem os bytes), mas nada nesta crate o envia.
}
