//! Perfis (`0x21` `[5]=0x11` consulta, `[5]=0x12` troca).
//!
//! Evidência: `re/vendor/hid-manager.pretty.js` linhas 1563-1588
//! (`initPresetProfileIndex`), 1606-1640 (`setProfileIndex`) e 117-131
//! (`_onPacket`, que desvia qualquer `0x21` com `[5]` 17/18 para o evento
//! `presetIndex` antes de entregar o pacote a um `matcher`).
//!
//! Consequência do desvio: a resposta dos dois comandos nunca chega pelo
//! caminho normal de requisição/resposta — o app escuta o evento. Por isso os
//! dois pedidos saem com `expectResponse: false` e este módulo expõe apenas o
//! codificador da requisição e o decodificador do pacote de notificação.

use crate::frame::{Command, Error, Packet};

/// `[5]` da consulta — o firmware também manda este pacote sozinho.
pub const SUB_QUERY: u8 = 0x11;
/// `[5]` da troca de perfil.
pub const SUB_SET: u8 = 0x12;
/// Perfis que o HE30 PRO declara (`deviceIds: [1,2,3,4]`); o HE60 Lite tem 1.
pub const MAX_PROFILES: u8 = 4;

/// De onde veio o índice lido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProfileSource {
    /// Resposta à consulta `[5]=0x11` — ou um pacote não solicitado (o vendor
    /// chama as duas origens de `query_or_unsolicited`).
    Query,
    /// Eco da troca `[5]=0x12`.
    SetEcho,
}

/// Índice de perfil corrente, como o firmware reporta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileIndex {
    /// Índice do perfil ativo.
    pub index: u8,
    /// Se veio de uma consulta ou do eco de uma troca.
    pub source: ProfileSource,
}

/// Requisição da consulta: `[0]=0x21`, `[5]=0x11` (`[SDK]` 1566).
pub fn query_request() -> Packet {
    let mut packet = Packet::new(Command::RgbAndTrigger, 0);
    packet.bytes_mut()[5] = SUB_QUERY;
    packet
}

/// Requisição de troca: `[0]=0x21`, `[5]=0x12`, `[6]=índice` (`[SDK]` 1622).
///
/// O vendor só recusa índice negativo; o teto de 4 vem de `deviceIds` e do
/// HE60 Lite, que tem um único perfil (índice 0 obrigatório).
pub fn set_request(index: u8) -> Result<Packet, Error> {
    if index >= MAX_PROFILES {
        return Err(Error::ProfileOutOfRange {
            got: index,
            max: MAX_PROFILES - 1,
        });
    }
    let mut packet = Packet::new(Command::RgbAndTrigger, 0);
    packet.bytes_mut()[5] = SUB_SET;
    packet.bytes_mut()[6] = index;
    Ok(packet)
}

/// Decodifica o pacote de notificação `0x21` com `[5]=0x11|0x12`.
///
/// `[SDK]` 117-131: o índice é `[6]` e a origem é decidida pelo `[5]`.
pub fn decode(packet: &[u8]) -> Result<ProfileIndex, Error> {
    if packet.len() < 7 {
        return Err(Error::BufferTooShort {
            need: 7,
            got: packet.len(),
        });
    }
    if packet[0] != Command::RgbAndTrigger as u8 {
        return Err(Error::UnexpectedCommand {
            expected: Command::RgbAndTrigger as u8,
            got: packet[0],
        });
    }
    let source = match packet[5] {
        SUB_QUERY => ProfileSource::Query,
        SUB_SET => ProfileSource::SetEcho,
        other => return Err(Error::UnknownValue(other)),
    };
    Ok(ProfileIndex {
        index: packet[6],
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consulta_bate_com_initpresetprofileindex() {
        // [SDK] 1566 — `t[0] = p, t[5] = m` com `p = 33`, `m = 17`.
        let packet = query_request();
        assert_eq!(packet.as_slice()[..2], [0x21, 0x00]);
        assert_eq!(packet.as_slice()[5], 0x11);
        assert_eq!(packet.len(), 0);
    }

    #[test]
    fn troca_bate_com_setprofileindex() {
        // [SDK] 1622 — `n[0] = p, n[5] = h, n[6] = e` com `h = 18`.
        let packet = set_request(2).unwrap();
        assert_eq!(packet.as_slice()[..7], [0x21, 0x00, 0x00, 0x00, 0x00, 0x12, 2]);
    }

    #[test]
    fn indice_fora_dos_quatro_perfis_e_recusado() {
        assert_eq!(
            set_request(4),
            Err(Error::ProfileOutOfRange { got: 4, max: 3 })
        );
        assert!(set_request(3).is_ok());
    }

    #[test]
    fn notificacao_distingue_consulta_de_eco() {
        let mut buf = [0u8; 63];
        buf[0] = 0x21;
        buf[5] = 0x11;
        buf[6] = 2;
        let reply = decode(&buf).unwrap();
        assert_eq!(reply.index, 2);
        assert_eq!(reply.source, ProfileSource::Query);

        buf[5] = 0x12;
        buf[6] = 0;
        let echo = decode(&buf).unwrap();
        assert_eq!(echo.source, ProfileSource::SetEcho);
        assert_eq!(echo.index, 0);
    }

    #[test]
    fn pacote_de_outro_comando_e_recusado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x24;
        buf[5] = 0x11;
        assert!(matches!(
            decode(&buf),
            Err(Error::UnexpectedCommand { expected: 0x21, got: 0x24 })
        ));
        // 0x21 com [5]=1 é notificação de trigger, não de perfil ([SDK] 131).
        buf[0] = 0x21;
        buf[5] = 1;
        assert!(matches!(decode(&buf), Err(Error::UnknownValue(1))));
    }
}
