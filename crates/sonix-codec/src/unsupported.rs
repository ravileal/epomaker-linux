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

/// 2.4 GHz: protocolo de pacote único `05 10`, sem frames disponíveis.
///
/// `README.md:149` e `REPORT.md:263` registram que o caminho wireless usa outro
/// protocolo (`05 10`) e que os caminhos de macro e lighting sem fio não foram
/// implementados. Não há captura desse caminho em nenhum artefato do vendor.
pub const WIRELESS_MACRO_LIGHTING: Unsupported = Unsupported {
    command: "2.4 GHz macro/lighting",
    why: "o caminho sem fio é um protocolo de pacote único (05 10), diferente dos dois modelados; \
          nem macro nem lighting wireless têm captura ou documento de leiaute",
    evidence: &[
        "crates/sonix-codec/README.md:149 (2.4 GHz usa 05 10)",
        "crates/sonix-codec/REPORT.md:263 (caminhos wireless não implementados)",
    ],
};

/// Matriz de capacidades do perfil `0xFF13`: fidelidade ao upstream, não um
/// comando faltando.
///
/// O perfil `FeatureFf13` devolve `keymap`, `macros` e `device_info` falsos
/// porque é o que o upstream consegue fazer com o protocolo de feature report:
/// a tabela de keymap de 576 bytes existe, mas a ordem dos slots não foi
/// estabelecida. Não é uma lacuna de comando — é a matriz de capacidades
/// documentada em `README.md:66`, e consultar o módulo (não a flag) é o
/// caminho correto.
pub const FEATURE_FF13_CAPABILITIES: Unsupported = Unsupported {
    command: "FeatureFf13 capabilities",
    why: "não é lacuna de comando: keymap/macros/device_info são falsos porque o upstream não \
          estabeleceu a ordem dos slots da tabela de 576 bytes; o módulo existe e a flag só \
          espelha o upstream",
    evidence: &[
        "crates/sonix-codec/README.md:66 (matriz de capacidades)",
        "crates/sonix-codec/README.md:127-130 (ordem dos slots de 576 bytes desconhecida)",
    ],
};

/// Todas as lacunas encerradas da família, na ordem do relatório.
pub const ALL: &[Unsupported] = &[
    BLE_STACK,
    ISO_KEYMAP,
    FEATURE_DEVICE_INFO,
    WIRELESS_MACRO_LIGHTING,
    FEATURE_FF13_CAPABILITIES,
];

/// Consulta de device info na família B — sempre [`Error::Unsupported`].
///
/// Existe para o chamador que chega com um perfil `0xFF13` na mão: recebe um
/// erro com o motivo em vez de um frame que o firmware ignoraria.
pub fn feature_device_info_query() -> Result<ControlFrame, Error> {
    Err(Error::Unsupported(FEATURE_DEVICE_INFO.why))
}

/// Frame de macro/lighting no caminho 2.4 GHz — sempre [`Error::Unsupported`].
pub fn wireless_frame() -> Result<ControlFrame, Error> {
    Err(Error::Unsupported(WIRELESS_MACRO_LIGHTING.why))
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
            for source in entry.evidence {
                assert!(source.contains(':'), "{source} sem arquivo:linha");
            }
        }
    }

    #[test]
    fn os_dois_frames_recusam_com_erro_tipado() {
        assert!(feature_device_info_query().is_err());
        assert!(wireless_frame().is_err());
    }
}
