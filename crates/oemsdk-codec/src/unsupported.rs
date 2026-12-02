//! O que o vendor nomeia e não estabelece — com prova e recusa tipada.
//!
//! Quatro comandos existem **só** na enumeração `XA`
//! (`re/vendor/bundle.pretty.js:76682`): `SetDongleRGBBar` (24),
//! `GetDongleRGBBar` (25), `SetDongle3RGB` (44) e `GetDongle3RGB` (45).
//! Nenhum deles tem leitor, escritor, matcher ou `buildPacket` em lugar nenhum
//! do bundle — e o chunk novo do hub (`re/vendor/index-DOA6YhL7.js`) repete a
//! mesma enumeração sem uso. Um leiaute inventado seria pior que a ausência:
//! [`documented_only_frame`] devolve [`Error::NotSupported`] e o nome do fato
//! fica nesta tabela, que o relatório de conformidade renderiza.
//!
//! Três entradas antigas saíram desta tabela quando a documentação foi
//! arquivada: `PCDriverStatus` (2) tem payload `01`/`00` (`azaek/hrtz
//! docs/PROTOCOL.md:46`), o sensor PAW3955 tem o slot de 6 bytes em
//! `0x1B00 + 6i` (`compx-tray docs/protocol.md:55,72-75`) e a tensão de bateria
//! é em milivolts (`compx-tray docs/protocol.md:28`). Ver
//! [`crate::status::encode_driver_status`], [`crate::dpi::encode_paw3955_stage`]
//! e [`crate::status::Battery::voltage_millivolts`].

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

/// Sensibilidade do ponteiro (1..=100) com trava de eixo: não é comando de
/// dispositivo.
///
/// A enumeração `XA` (`re/vendor/bundle.pretty.js:76682`) não tem nome para
/// isso e nenhum protocolo do Nex (`nex-performance-v1`, `nex-sensor-v1`,
/// `nex-pointer-v1`) grava um byte de sensibilidade. No Nex LITE o caminho do
/// SDK devolve um valor fixo — `getSensitivity()` → `{x: 50, y: 50}` e
/// `setSensitivity()` → sucesso sem escrita
/// (`re/vendor/bundle.pretty.js:80936-80941`). É multiplicador de cursor do
/// sistema operacional, não estado do mouse.
pub const POINTER_SENSITIVITY: Unsupported = Unsupported {
    command: "Pointer Sensitivity (1-100, Lock X/Y)",
    why: "não existe opcode: XA não nomeia sensibilidade e o protocolo do Nex LITE devolve {x:50,y:50} \
          fixo ao ler e um sucesso vazio ao gravar — o controle é multiplicador de cursor do SO",
    evidence: &[
        "re/vendor/bundle.pretty.js:76682 (enumeração XA, sem sensibilidade)",
        "re/vendor/bundle.pretty.js:80936-80941 (getSensitivity/setSensitivity do Nex LITE)",
    ],
};

/// Todas as lacunas encerradas da família, na ordem do relatório.
pub const ALL: &[Unsupported] = &[DONGLE_RGB_BAR, DONGLE_3_RGB, POINTER_SENSITIVITY];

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
    fn tabela_tem_tres_lacunas_e_todas_tem_prova() {
        assert_eq!(ALL.len(), 3);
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
    fn os_quatro_comandos_documentados_recusam_e_os_outros_tambem() {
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
