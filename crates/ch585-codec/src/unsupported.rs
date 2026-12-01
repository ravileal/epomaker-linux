//! O que o vendor documenta e a evidência **não** permite implementar.
//!
//! Cada entrada é uma afirmação negativa com prova: o comando existe no
//! bundle, mas nenhum byte de payload, nenhum opcode de pareamento ou nenhuma
//! validação de checksum aparece em lugar nenhum do código do vendor. Em vez
//! de inventar um leiaute, a crate devolve [`Error::Unsupported`] e o nome do
//! fato está aqui, para o relatório de conformidade e para o teste citarem a
//! mesma fonte.
//!
//! A regra é a do resto do repositório: sem captura no fio ou sem byte no
//! fornecedor, não há campo.

use crate::error::Error;
use crate::frame::Frame;

/// Um caminho documentado que não foi estabelecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    /// Nome do comando, como o relatório de conformidade o lista.
    pub command: &'static str,
    /// Por que não dá para implementar.
    pub why: &'static str,
    /// Onde a evidência está (arquivo:linha do vendor).
    pub evidence: &'static [&'static str],
}

/// `SET_LED_PARAM` (0x17) / `GET_LED_PARAM` (0x97): o opcode está na tabela
/// `Gk`/`Kk` e nada mais.
///
/// `grep -c SET_LED_PARAM re/vendor/bundle.pretty.js` dá uma ocorrência: a
/// própria enumeração (`re/vendor/bundle.pretty.js:73819`). Não há `buildPacket`
/// com esse comando, não há leitor da resposta e o chunk novo
/// (`re/vendor/index-DOA6YhL7.js`) repete a mesma enumeração.
pub const LED_PARAM_PAYLOAD: Unsupported = Unsupported {
    command: "SET_LED_PARAM / GET_LED_PARAM payload",
    why: "o vendor fixa o opcode (0x17/0x97), não o payload: só a enumeração cita o comando e a \
          própria camada v2-real devolve null em getLEDProtocol(), sem montagem de frame nem \
          leitura de resposta em bundle nenhum",
    evidence: &[
        "re/vendor/bundle.pretty.js:73819 (Gk.SET_LED_PARAM = 23)",
        "re/vendor/bundle.pretty.js:73822 (Kk.GET_LED_PARAM = 151)",
        "re/vendor/bundle.pretty.js:76046-76048 (getLEDProtocol() devolve null)",
        "re/vendor/index-DOA6YhL7.js (enumeração idêntica; nenhum uso)",
    ],
};

/// `SET_RECEIVER_LED` (0x19) / `RESET_RECEIVER_LED` (0x1A) /
/// `GET_RECEIVER_LED` (0x99): mesmos três números e nada mais.
///
/// O dongle expõe os mesmos comandos como `FEA_CMD_SET_LEDPARAM`=25,
/// `FEA_CMD_SET_RESERT`=26 e `FEA_CMD_GET_LEDPARAM`=153
/// (`crates/protocol-variants/src/data.rs:645-653`), o que confirma o
/// *número*, não o leiaute do payload.
pub const RECEIVER_LED_PAYLOAD: Unsupported = Unsupported {
    command: "SET_RECEIVER_LED / RESET_RECEIVER_LED / GET_RECEIVER_LED payload",
    why: "só os opcodes 0x19/0x1A/0x99 são conhecidos: a UI do vendor chama os três nomes, mas \
          o frame é montado por um caminho que não está no bundle e o dongle só confirma os \
          números",
    evidence: &[
        "re/vendor/bundle.pretty.js:73819 (SET_RECEIVER_LED = 25, RESET_RECEIVER_LED = 26)",
        "re/vendor/bundle.pretty.js:73822 (GET_RECEIVER_LED = 153)",
        "re/vendor/bundle.pretty.js:76046-76048 (getLEDProtocol() devolve null)",
        "crates/protocol-variants/src/data.rs:645-653 (FEA_CMD_* do dongle)",
    ],
};

/// Pareamento: a UI chama `enterPair`/`getPairState`, o protocolo do CH585 não
/// implementa nenhum dos dois.
///
/// A tabela de dispatch da UI (`re/vendor/bundle.pretty.js:22398-22409`) aponta
/// `mouseEnterPair`/`mouseGetPairState` para `getMouseDeviceProtocol` →
/// `enterPair`/`getPairState`. As duas únicas implementações no bundle são as
/// do **Nex Pro** (`:78712` e `:78737`), que falam frames de 16 bytes com os
/// comandos 5 e 6 — não os frames de 64 bytes do CH585. Para a família CH585 a
/// chamada cai em método ausente: o vendor devolve `undefined`.
pub const PAIRING: Unsupported = Unsupported {
    command: "pairing handshake",
    why: "a UI do vendor chama enterPair/getPairState, mas o objeto de protocolo do CH585 não \
          define nenhum dos dois; as únicas implementações são do Nex Pro (frames de 16 bytes, \
          comandos 5/6), outro dispositivo e outro framing",
    evidence: &[
        "re/vendor/bundle.pretty.js:22398-22409 (dispatch mouseEnterPair/mouseGetPairState)",
        "re/vendor/bundle.pretty.js:78712-78747 (enterPair/getPairState do Nex Pro)",
    ],
};

/// Validação de checksum no caminho do dongle: não existe no vendor.
///
/// `buildPacket` calcula o checksum de tudo que sai
/// (`re/vendor/bundle.pretty.js:38522`), mas a máquina de estados do dongle
/// (`:45089-45408`) nunca confere o byte 7 do que chega: ela filtra por
/// `byte5 == 1` (canal livre) e `byte0 == 1` (dados prontos). Não há
/// comportamento a reproduzir, e por isso [`Frame::verify_checksum`] só é
/// aplicado a frames que a própria crate monta.
pub const DONGLE_CHECKSUM: Unsupported = Unsupported {
    command: "dongle checksum validation",
    why: "o bundle calcula o checksum das requisições e nunca confere o das respostas: a máquina \
          de estados do dongle filtra por canal livre e dados prontos, não por soma",
    evidence: &[
        "re/vendor/bundle.pretty.js:38522-38540 (buildPacket/checksum)",
        "re/vendor/bundle.pretty.js:45089-45408 (máquina de estados do dongle)",
    ],
};

/// Todas as lacunas encerradas da família, na ordem do relatório.
pub const ALL: &[Unsupported] = &[
    LED_PARAM_PAYLOAD,
    RECEIVER_LED_PAYLOAD,
    PAIRING,
    DONGLE_CHECKSUM,
];

/// Frame de `SET_LED_PARAM` — sempre [`Error::Unsupported`].
///
/// Existe para que um chamador que só tem o opcode receba um erro tipado em
/// vez de mandar um frame com payload inventado.
pub fn led_param_frame() -> Result<Frame, Error> {
    Err(Error::Unsupported(LED_PARAM_PAYLOAD.why))
}

/// Frame de `SET_RECEIVER_LED` — sempre [`Error::Unsupported`].
pub fn receiver_led_frame() -> Result<Frame, Error> {
    Err(Error::Unsupported(RECEIVER_LED_PAYLOAD.why))
}

/// Frame de pareamento — sempre [`Error::Unsupported`].
pub fn pairing_frame() -> Result<Frame, Error> {
    Err(Error::Unsupported(PAIRING.why))
}

/// `true` se o vendor confere o checksum no caminho do dongle.
///
/// `None` = não estabelecido (nem sim, nem não). O único caminho de leitura do
/// dongle no bundle (`re/vendor/bundle.pretty.js:45089-45408`) não olha o byte
/// 7 de nada, então o valor honesto é "não se sabe".
pub fn dongle_validates_checksum() -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_cobre_as_quatro_lacunas_e_cada_uma_tem_prova() {
        assert_eq!(ALL.len(), 4);
        for entry in ALL {
            assert!(!entry.command.is_empty());
            assert!(!entry.why.is_empty());
            assert!(
                !entry.evidence.is_empty(),
                "{} sem evidência",
                entry.command
            );
            for source in entry.evidence {
                assert!(
                    source.contains(".js:") || source.contains(".rs:") || source.contains(".js "),
                    "{source}"
                );
            }
        }
    }

    #[test]
    fn os_tres_frames_recusam_com_erro_tipado() {
        for result in [led_param_frame(), receiver_led_frame(), pairing_frame()] {
            match result {
                Err(Error::Unsupported(why)) => assert!(!why.is_empty()),
                other => panic!("esperava Unsupported, veio {other:?}"),
            }
        }
    }

    #[test]
    fn o_checksum_do_dongle_continua_indeterminado() {
        assert_eq!(dongle_validates_checksum(), None);
    }
}
