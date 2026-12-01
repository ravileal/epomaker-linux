//! O que o vendor nomeia e não estabelece — com prova e recusa tipada.
//!
//! Cinco comandos existem **só** na enumeração `XA`
//! (`re/vendor/bundle.pretty.js:76682`): `PCDriverStatus` (2),
//! `SetDongleRGBBar` (24), `GetDongleRGBBar` (25), `SetDongle3RGB` (44) e
//! `GetDongle3RGB` (45). Nenhum deles tem leitor, escritor, matcher ou
//! `buildPacket` em lugar nenhum do bundle — e o chunk novo do hub
//! (`re/vendor/index-DOA6YhL7.js`) repete a mesma enumeração sem uso. Um
//! leiaute inventado seria pior que a ausência: [`documented_only_frame`]
//! devolve [`Error::NotSupported`] e o nome do fato fica nesta tabela, que o
//! relatório de conformidade renderiza.
//!
//! As outras duas entradas são lacunas de *formato* no caminho Nex LITE: o SDK
//! devolve `null` para o sensor de slot de 6 bytes e nunca converte a tensão de
//! bateria. O bloco de macro saiu desta tabela: o leiaute foi recuperado do
//! WASM e está em [`crate::nex_lite::Macro`].

use crate::error::Error;
use crate::frame::{Request, FRAME_LEN};
use crate::opcodes::Cmd;

/// Um caminho documentado que não foi estabelecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    /// Nome do comando, como o relatório de conformidade o lista.
    pub command: &'static str,
    /// Por que não dá para implementar.
    pub why: &'static str,
    /// Onde a evidência está (arquivo:linha do vendor ou offset do WASM).
    pub evidence: &'static [&'static str],
}

/// `PCDriverStatus` (2): só o nome.
pub const PC_DRIVER_STATUS: Unsupported = Unsupported {
    command: "PCDriverStatus",
    why: "existe só na enumeração XA (byte 2); nenhum leitor, escritor ou matcher no bundle",
    evidence: &[
        "re/vendor/bundle.pretty.js:76682 (XA.PCDriverStatus = 2)",
        "re/vendor/index-DOA6YhL7.js (enumeração idêntica, sem uso)",
    ],
};

/// `SetDongleRGBBar` (24) / `GetDongleRGBBar` (25): só os nomes.
///
/// O par sem `Bar` (`SetDongleRGB`/`GetDongleRGB`, 20/21) tem payload de 10
/// bytes e leitor de 1 byte (`re/vendor/bundle.pretty.js:78833`, `:78814`).
/// Reaproveitar esse leiaute para o par `Bar` seria suposição: a barra pode ter
/// outra contagem de LEDs, e o bundle não diz quantas.
pub const DONGLE_RGB_BAR: Unsupported = Unsupported {
    command: "SetDongleRGBBar / GetDongleRGBBar",
    why: "existem só na enumeração (bytes 24/25); o par sem bar tem 10 bytes de payload, mas \
          nada liga os dois formatos e o número de LEDs da barra não aparece no bundle",
    evidence: &[
        "re/vendor/bundle.pretty.js:76682 (SetDongleRGBBar = 24, GetDongleRGBBar = 25)",
        "re/vendor/bundle.pretty.js:78814-78850 (payload do par sem bar, 10 bytes)",
    ],
};

/// `SetDongle3RGB` (44) / `GetDongle3RGB` (45): só os nomes.
pub const DONGLE_3_RGB: Unsupported = Unsupported {
    command: "SetDongle3RGB / GetDongle3RGB",
    why: "existem só na enumeração (bytes 44/45); nenhum frame, nenhum leitor, nenhuma captura",
    evidence: &["re/vendor/bundle.pretty.js:76682 (SetDongle3RGB = 44, GetDongle3RGB = 45)"],
};

/// Sensor 3955: o próprio vendor devolve `null` para o slot de 6 bytes.
///
/// `Fj.decodeSlot` e `Fj.encodeSlotXY` começam com
/// `if (!n || n.use6ByteSlot ...) return null;`
/// (`re/vendor/bundle.pretty.js:77867`, `:77889`), e a tabela de sensores marca
/// `3955: { use6ByteSlot: true }` (`:77857`). Ou seja: nem o fornecedor sabe
/// ler esse slot — não há leiaute a transcrever, só uma recusa a reproduzir.
pub const LITE_SENSOR_3955: Unsupported = Unsupported {
    command: "Nex LITE sensor 3955",
    why: "o vendor marca use6ByteSlot: true e o próprio encoder/decoder devolve null para esses \
          sensores; não existe leiaute de 6 bytes no bundle para transcrever",
    evidence: &[
        "re/vendor/bundle.pretty.js:77857 (3955: { use6ByteSlot: true })",
        "re/vendor/bundle.pretty.js:77867 (decodeSlot devolve null)",
        "re/vendor/bundle.pretty.js:77889 (encodeSlotXY devolve null)",
    ],
};

/// Unidade da tensão de bateria: o vendor mostra o número cru.
///
/// `BatteryLevel` carrega dois bytes big-endian em 7..8
/// (`re/vendor/bundle.pretty.js:78692`) e a UI exibe o valor sem escala; não há
/// divisão, multiplicação nem tabela em nenhum ponto do bundle.
pub const BATTERY_VOLTAGE_UNIT: Unsupported = Unsupported {
    command: "battery voltage unit",
    why: "o vendor exibe o número cru dos bytes 7..8; nenhuma conversão (mV, 10 mV, 0.1 V) \
          aparece no bundle, então qualquer fator seria invenção",
    evidence: &["re/vendor/bundle.pretty.js:78692 (bytes 7..8 exibidos sem escala)"],
};

/// Todas as lacunas encerradas da família, na ordem do relatório.
pub const ALL: &[Unsupported] = &[
    PC_DRIVER_STATUS,
    DONGLE_RGB_BAR,
    DONGLE_3_RGB,
    LITE_SENSOR_3955,
    BATTERY_VOLTAGE_UNIT,
];

/// Frame de um comando que só existe na enumeração — sempre
/// [`Error::NotSupported`].
///
/// Recusa também os comandos implementados: quem monta frame é
/// [`Request::encode`], e este atalho existe só para deixar a recusa explícita
/// no tipo.
pub fn documented_only_frame(cmd: Cmd) -> Result<Request, Error> {
    if !cmd.documented_only() {
        return Err(Error::NotSupported(
            "comando implementado: use Request::encode, não documented_only_frame",
        ));
    }
    Err(Error::NotSupported(cmd.vendor_name()))
}

/// Bytes que um comando documentado-apenas ocuparia, se um dia for
/// estabelecido — hoje só o opcode é conhecido.
///
/// Devolve um frame de 16 bytes zerados com o opcode em `[0]`, útil para
/// *reconhecer* a resposta de um firmware que implemente o comando sem que a
/// crate finja saber o payload.
pub fn documented_only_matcher(cmd: Cmd) -> [u8; FRAME_LEN] {
    let mut out = [0u8; FRAME_LEN];
    out[0] = cmd.as_u8();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_tem_cinco_lacunas_e_todas_tem_prova() {
        assert_eq!(ALL.len(), 5);
        for entry in ALL {
            assert!(!entry.command.is_empty());
            assert!(!entry.why.is_empty());
            assert!(
                !entry.evidence.is_empty(),
                "{} sem evidência",
                entry.command
            );
        }
    }

    #[test]
    fn os_cinco_comandos_documentados_recusam_e_os_outros_tambem() {
        for cmd in Cmd::DOCUMENTED_ONLY {
            match documented_only_frame(cmd) {
                Err(Error::NotSupported(name)) => assert_eq!(name, cmd.vendor_name()),
                other => panic!("{cmd:?}: esperava Unsupported, veio {other:?}"),
            }
        }
        // Um comando implementado não passa pelo atalho.
        assert!(documented_only_frame(Cmd::BatteryLevel).is_err());
    }

    #[test]
    fn o_matcher_so_carrega_o_opcode() {
        let matcher = documented_only_matcher(Cmd::PcDriverStatus);
        assert_eq!(matcher[0], 2);
        assert!(matcher[1..].iter().all(|&b| b == 0));
    }
}
