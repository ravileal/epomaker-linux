//! O mínimo que o adaptador precisa de um transporte: enviar um feature report
//! de 64 bytes e ler outro.
//!
//! O `epomaker-hid` já implementa isso sobre `hidapi`; o trait existe para que
//! o mapeamento frame→operação seja testável com um dublê, sem abrir `/dev`.

use epomaker_hid::{Transport, REPORT_LEN};

use crate::error::HwError;

/// Feature reports de 64 bytes, report ID 0.
pub trait FeatureTransport {
    /// Envia um frame completo (checksum já gravado).
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), HwError>;

    /// Lê um frame completo, descartando o report ID.
    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], HwError>;
}

impl FeatureTransport for Transport {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), HwError> {
        self.send(frame).map_err(HwError::from)
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], HwError> {
        self.recv().map_err(HwError::from)
    }
}

impl FeatureTransport for Box<dyn FeatureTransport> {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), HwError> {
        (**self).send_frame(frame)
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], HwError> {
        (**self).recv_frame()
    }
}
