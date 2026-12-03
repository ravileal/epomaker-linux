//! O que os dois projetos de referência documentam e **não** dá para
//! implementar — com a prova e a recusa tipada.
//!
//! A crate cobre dois conjuntos de comandos incompatíveis atrás dos mesmos
//! PIDs (`0xFF13` e `0xFF67`). O que está fora dos dois é explícito aqui, não
//! silencioso: cada entrada nomeia o comando, o motivo e o arquivo:linha do
//! upstream que fecha a questão. Onde um chamador poderia tentar montar um
//! frame, há uma função que devolve [`Error::Unsupported`] — nunca um palpite.

use crate::error::Error;
use crate::frame::ControlFrame;

/// Um caminho documentado que não foi estabelecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    /// Nome do comando, como o relatório de conformidade o lista.
    pub command: &'static str,
    /// Por que não dá para implementar.
    pub why: &'static str,
    /// Onde a prova está (documento do upstream com linha).
    pub evidence: &'static [&'static str],
}

/// ISO: nenhuma fonte publica `light_index`/`key_index` para a tecla ao lado
/// do Z.
///
/// `docs/MACOS-800A.md:139` diz textualmente que a tabela de slots é só ANSI e
/// que o slot 98 (ISO) não tem índice de LED; `ai-docs/key-map.md:159` só
/// publica o layout "108 (full-size, incluindo numpad)". Não existe tabela ISO
/// em nenhum dos dois projetos, e inventar uma deslocaria todas as teclas
/// seguintes.
pub const ISO_KEYMAP: Unsupported = Unsupported {
    command: "ISO keymap",
    why: "nenhuma fonte publica light_index/key_index para ISO: a tabela do upstream é ANSI e o \
          slot 98 aparece explicitamente sem índice de LED",
    evidence: &[
        "wsclx/ak820pro-modder docs/MACOS-800A.md:139 (tabela ANSI; slot 98 sem índice)",
        "parsiya/f108-pro ai-docs/key-map.md:159 (só o layout 108 ANSI)",
        "crates/sonix-codec/src/feature_keymap.rs:752 (ISO_LAYOUT_SUPPORTED = false)",
    ],
};

/// BLE `0xFEFE`: outra pilha HID, com descritor e comandos próprios.
///
/// `0x0C45:0xFEFE` é o PID da interface Bluetooth nos registros do vendor
/// (`docs/PROTOCOL.md:19-23`). Ela não expõe as usage pages de controle
/// `0xFF13`/`0xFF67` que selecionam os dois protocolos desta crate — um conjunto
/// de descritores só-BLE cai em [`crate::Error::UnknownProfile`] — e nenhum
/// frame BLE aparece em qualquer artefato extraído.
pub const BLE_STACK: Unsupported = Unsupported {
    command: "BLE 0xFEFE",
    why: "a pilha Bluetooth tem descritor e comandos próprios: nenhuma usage page de controle \
          0xFF13/0xFF67 e nenhum frame BLE em artefato algum, então não há o que modelar",
    evidence: &[
        "wsclx/ak820pro-modder docs/PROTOCOL.md:19-23 (0xFEFE = Bluetooth)",
        "crates/sonix-codec/src/lib.rs:91 (PIDS_OBSERVED inclui 0xFEFE)",
        "crates/sonix-codec/src/profile.rs:222 (resolve classifica por usage page, não por PID)",
    ],
};

/// Device-info da família B: o protocolo é write-only fora de bateria.
///
/// `ai-docs/hid-protocol.md:142-155` lista o que a família `0xFF13` responde e
/// não há consulta de device info; só a bateria (`0x20`/`0x01`) é legível. A
/// capacidade `device_info` do perfil `FeatureFf13` é `false` por isso — o
/// leitor existe para o perfil web (`0xFF67`), onde o comando existe.
pub const FEATURE_DEVICE_INFO: Unsupported = Unsupported {
    command: "family-B device-info query",
    why: "a família 0xFF13 é write-only fora da bateria: nenhum comando de consulta de device \
          info aparece no documento do upstream",
    evidence: &[
        "parsiya/f108-pro ai-docs/hid-protocol.md:142-155 (só 0x20/0x01 é legível)",
        "crates/sonix-codec/src/profile.rs:157-177 (Capabilities.device_info só no perfil web)",
    ],
};

// 2.4 GHz is **implemented** in `crate::wireless`: the single-packet
// `[0]=00 [1]=order [2]=len [3]=chunk` framing (`05` lighting, `09` macro) has
// two publishable sources. The old entry that called this path undocumented
// was removed when the evidence was filed (`re/analysis/upstream/REPORT.md` (4)).
// The only part that stays refused is the 28-byte macro chunk on the 32-byte
// `0C45:FDFD` receiver, where the byte-31 sum leaves 27 body bytes and the
// sources contradict each other; `crate::wireless::encode_macro` returns
// `Error::Wireless` for it instead of inventing a chunk size.

/// Bootloader/DFU: **refused on purpose, no send path exists.**
///
/// This is not a missing byte layout. Entering ISP is a policy refusal:
/// `docs/PROTOCOL-MAP.md` §6 ("Fora de escopo — decisão do usuário") puts
/// OTA/firmware/bootloader/erase in the blocklist for every family, because a
/// wrong image in the bootloader leaves the board unresponsive with no
/// verified recovery. §6 itself records the reason
/// ("uma imagem errada no bootloader deixa a placa sem resposta e sem
/// recuperação verificada").
///
/// Concretely, for the two profiles this crate speaks:
///
/// * family B (`0xFF13`) — `Capabilities.bootloader` is `false`
///   (`crate::profile`), and neither upstream document this crate is built
///   from (`docs/MACOS-800A.md`, `ai-docs/hid-protocol.md`) publishes an OTA or
///   ISP command for the feature profile at all. There is nothing to build.
/// * family A (`AA 55`) — the web command table
///   (`re/vendor/bundle.pretty.js:101427-101433`) does list the OTA block
///   (`OTA_GET_DEVICE_SYSTEM_INFO` 128 … `OTA_SET_DEVICE_SN` 134), which is
///   exactly why the refusal has to be explicit: the bytes are published, the
///   decision is not to send them.
/// * ISP mode itself is `0x0C45:0x7140`, excluded from application enumeration
///   (`crate::PID_BOOTLOADER`, `docs/PROTOCOL.md:23`).
///
/// There is deliberately **no builder** for any of these bytes. The test
/// `tests/bootloader_refusal.rs` greps this crate's sources and fails if one
/// appears.
pub const BOOTLOADER_DFU: Unsupported = Unsupported {
    command: "BOOTLOADER/DFU",
    why: "ISP/DFU entry é recusa de política, não lacuna de leiaute: imagem errada no bootloader \
          deixa a placa sem resposta e sem recuperação verificada, então nenhum frame de OTA/ \
          bootloader é montado (docs/PROTOCOL-MAP.md §6)",
    evidence: &[
        "docs/PROTOCOL-MAP.md §6 (\"Fora de escopo — decisão do usuário\"): OTA / firmware / bootloader / erase fora de escopo por decisão do usuário",
        "re/vendor/bundle.pretty.js:101427-101433 (tabela OTA 128..134 da família A, recusada)",
        "crates/sonix-codec/src/profile.rs:181 (Capabilities.bootloader = false nos dois perfis)",
        "crates/sonix-codec/src/lib.rs:110 (PID_BOOTLOADER 0x7140, ISP)",
    ],
};

/// OTA/bootloader command bytes of the family-A table — the ones this crate
/// refuses to mount.
///
/// `re/vendor/bundle.pretty.js:101427-101433`: `OTA_GET_DEVICE_SYSTEM_INFO`
/// 128, `OTA_VERIFY_FIRMWARE_INFO` 129, `OTA_DEVICE_ENTER_BOOT` 130,
/// `OTA_SEND_FIRMWARE_INFO` 131, `OTA_GET_DEVICE_SN` 132,
/// `OTA_SWITCH_APP_PARTITION` 133, `OTA_SET_DEVICE_SN` 134.
pub const OTA_COMMAND_BYTES: [u8; 7] = [128, 129, 130, 131, 132, 133, 134];

/// Todas as lacunas encerradas da família, na ordem do relatório.
pub const ALL: &[Unsupported] = &[
    BLE_STACK,
    ISO_KEYMAP,
    FEATURE_DEVICE_INFO,
    BOOTLOADER_DFU,
];

/// Consulta de device info na família B — sempre [`Error::Unsupported`].
///
/// Existe para o chamador que chega com um perfil `0xFF13` na mão: recebe um
/// erro com o motivo em vez de um frame que o firmware ignoraria.
pub fn feature_device_info_query() -> Result<ControlFrame, Error> {
    Err(Error::Unsupported(FEATURE_DEVICE_INFO.why))
}

/// Entrada de bootloader/DFU — sempre [`Error::Unsupported`].
///
/// Este símbolo é o **único** caminho que um chamador encontra para
/// "bootloader": não há builder, não há frame, e o erro carrega o motivo e a
/// referência a `docs/PROTOCOL-MAP.md` §6. É o par tipado da entrada
/// [`BOOTLOADER_DFU`] na blocklist.
pub fn bootloader_entry() -> Result<ControlFrame, Error> {
    Err(Error::Unsupported(BOOTLOADER_DFU.why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_tem_quatro_lacunas_e_todas_tem_prova() {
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
                assert!(source.contains(':'), "{source} sem arquivo:linha");
            }
        }
    }

    #[test]
    fn o_frame_de_device_info_recusa_com_erro_tipado() {
        assert!(feature_device_info_query().is_err());
    }

    #[test]
    fn bootloader_recusa_com_erro_tipado_e_cita_o_mapa() {
        match bootloader_entry() {
            Err(Error::Unsupported(why)) => {
                assert!(why.contains("PROTOCOL-MAP"), "motivo sem referência: {why}");
            }
            other => panic!("esperado Unsupported, veio {other:?}"),
        }
        // A decisão é de política: o PID de ISP é o único nomeado no ISP,
        // `0x7140` (`docs/PROTOCOL.md:23`).
        assert_eq!(crate::PID_BOOTLOADER, 0x7140);
    }
}
