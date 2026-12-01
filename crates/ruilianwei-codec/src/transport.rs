//! Transporte — nada aqui abre um dispositivo.
//!
//! O crate monta bytes e interpreta bytes; quem fala com o kernel implementa
//! [`Transport`]. Isso mantém o codec testável sem hardware e deixa explícito
//! onde termina o que é evidência do vendor e começa o `hidraw`.

use crate::frame::{Packet, PACKET_LEN, REPORT_ID};

/// Report de 64 bytes: report ID + pacote de 63.
pub const FEATURE_REPORT_LEN: usize = PACKET_LEN + 1;

/// Interface mínima de HID que o codec precisa.
///
/// O SDK do vendor não monta report de 64 bytes: chama
/// `device.sendReport(1, pacote)` com os 63 bytes, deixando o ID como argumento
/// separado (`hid-manager.pretty.js:14`). `to_feature_report()` e o nome
/// `send_feature_report` ficam como o caminho mais comum no `hidraw` do Linux
/// (64 bytes com o ID na frente) — quem implementa escolhe qual dos dois
/// escrever, e é por isso que o trait recebe o buffer já montado.
pub trait Transport {
    /// Erro do backend (io, hidraw, mock).
    type Error;

    /// Envia uma feature report já montada.
    fn send_feature_report(&mut self, report: &[u8]) -> Result<(), Self::Error>;

    /// Lê uma feature report; retorna quantos bytes vieram.
    fn read_feature_report(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error>;

    /// Envia um pacote do codec.
    fn send(&mut self, packet: &Packet) -> Result<(), Self::Error> {
        let report = packet.to_feature_report();
        self.send_feature_report(&report)
    }

    /// Envia um pacote e devolve a resposta crua (sem o report ID, se vier).
    fn query(&mut self, packet: &Packet) -> Result<Vec<u8>, Self::Error> {
        self.send(packet)?;
        let mut buf = [0u8; FEATURE_REPORT_LEN];
        let got = self.read_feature_report(&mut buf)?;
        Ok(strip_report_id(&buf[..got]))
    }
}

/// Remove o report ID do começo do buffer, quando presente.
///
/// O vendor nunca faz essa checagem no JS — o SDK entrega só os 63 bytes.
/// Aqui os dois formatos são aceitos: se o primeiro byte for `REPORT_ID` e
/// houver bytes suficientes, ele é descartado; caso contrário o buffer é
/// devolvido como veio.
pub fn strip_report_id(buf: &[u8]) -> Vec<u8> {
    if buf.len() == FEATURE_REPORT_LEN && buf[0] == REPORT_ID {
        buf[1..].to_vec()
    } else {
        buf.to_vec()
    }
}

/// Transporte em memória: enfileira respostas e guarda o que foi enviado.
///
/// Serve para testes e para inspecionar o tráfego sem hardware.
#[derive(Debug, Default)]
pub struct LoopbackTransport {
    /// Tudo o que foi enviado, na ordem.
    pub sent: Vec<Vec<u8>>,
    responses: std::collections::VecDeque<Vec<u8>>,
}

impl LoopbackTransport {
    /// Cria um transporte vazio.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enfileira a próxima resposta (63 bytes, sem report ID).
    pub fn push_response(&mut self, response: Vec<u8>) {
        self.responses.push_back(response);
    }

    /// Último pacote enviado.
    pub fn last_sent(&self) -> Option<&[u8]> {
        self.sent.last().map(|v| v.as_slice())
    }
}

impl Transport for LoopbackTransport {
    type Error = std::convert::Infallible;

    fn send_feature_report(&mut self, report: &[u8]) -> Result<(), Self::Error> {
        self.sent.push(report.to_vec());
        Ok(())
    }

    fn read_feature_report(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let next = self.responses.pop_front().unwrap_or_default();
        let len = next.len().min(buf.len());
        buf[..len].copy_from_slice(&next[..len]);
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Command;

    #[test]
    fn loopback_registra_o_report_com_id() {
        let mut t = LoopbackTransport::new();
        let p = Packet::new(Command::FnLock, 0);
        t.send(&p).unwrap();
        let sent = t.last_sent().unwrap();
        assert_eq!(sent.len(), 64);
        assert_eq!(sent[0], REPORT_ID);
        assert_eq!(sent[1], 0x0E);
    }

    #[test]
    fn query_devolve_a_resposta_enfileirada() {
        let mut t = LoopbackTransport::new();
        let mut resposta = vec![0u8; 63];
        resposta[0] = 0x0E;
        resposta[4] = 22;
        t.push_response(resposta);
        let out = t.query(&Packet::new(Command::FnLock, 0)).unwrap();
        assert_eq!(out.len(), 63);
        assert_eq!(out[0], 0x0E);
    }

    #[test]
    fn strip_report_id_aceita_os_dois_formatos() {
        let mut com_id = [0u8; FEATURE_REPORT_LEN];
        com_id[0] = REPORT_ID;
        com_id[1] = 0x0E;
        com_id[5] = 22;
        let out = strip_report_id(&com_id);
        assert_eq!(out.len(), 63);
        assert_eq!(out[0], 0x0E);
        assert_eq!(out[4], 22);

        let mut sem_id = vec![0u8; 63];
        sem_id[0] = 0x0E;
        assert_eq!(strip_report_id(&sem_id).len(), 63);
    }
}
