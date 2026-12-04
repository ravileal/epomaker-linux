//! A camada "formatos" do inventário, item a item, com o veredito de cada um.
//!
//! O inventário mede cinco listas nessa camada (15 tipos de arquivo, 13 locais
//! de persistência, 9 canais de import/export, 10 conjuntos de defaults, 16
//! validações). Deste conjunto, **22 itens** são o que a nossa onda de formatos
//! pode entregar sem hardware: os 9 canais de import/export, os 10 conjuntos de
//! defaults e as 3 dimensões medidas de imagem de tela (pixels, bytes, quadros).
//! Dos 9 canais, 8 são nuvem e 1 — a importação local de imagem — passou a ser
//! nossa: [`crate::screen_import`] decodifica PNG, JPEG, BMP e GIF (com os
//! quadros da animação) e aplica o nome de até 20 caracteres e o índice de
//! camada do fornecedor.
//!
//! O que esta tabela **não** cobre: os 13 locais de persistência e as 16
//! validações de serializador. Eles vivem em [`crate::localstate`],
//! [`crate::image_store`] e [`crate::macro_balance`], e a citação por item fica
//! no extrator da camada (`tools/extract-layer-formats.py`), que aponta
//! `arquivo:linha` para o símbolo de cada um.
//!
//! A tabela existe em código, e não só no relatório, para que o número da
//! resposta seja conferível: [`implemented`] e [`out_of_scope`] derivam dela, e
//! o teste de módulo falha se a soma deixar de dar 22.

/// Por que um item ficou de fora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Depende da nuvem do fornecedor (share, galeria, IA): produto que não temos.
    Cloud,
    /// Exige placa em bootloader/DFU: hardware ausente e risco de brick.
    Dfu,
    /// Formato local cuja implementação pertence a outro crate (decoder de
    /// imagem) ou a outro produto.
    Scope,
}

impl Reason {
    /// Rótulo usado no relatório.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Cloud => "nuvem",
            Reason::Dfu => "DFU",
            Reason::Scope => "escopo",
        }
    }
}

/// Veredito de um item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Implementado e coberto por teste neste crate.
    Implemented,
    /// Fora de escopo, com o motivo.
    OutOfScope(Reason),
}

/// Um item da camada.
#[derive(Debug, Clone, Copy)]
pub struct LayerItem {
    /// `IE3`, `D07`, `L02`…
    pub id: &'static str,
    /// Nome curto.
    pub name: &'static str,
    /// Onde ele vive no nosso código (ou por que não vive).
    pub status: Status,
}

/// Os 22 itens: 9 canais + 10 defaults + 3 dimensões de imagem.
pub const LAYER_ITEMS: [LayerItem; 22] = [
    LayerItem {
        id: "IE1",
        name: "upload de perfil (share)",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE2",
        name: "download de perfil",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE3",
        name: "upload de macro",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE4",
        name: "download de macro",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE5",
        name: "upload de efeito de luz",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE6",
        name: "download de efeito de luz",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE7",
        name: "importação local de imagem",
        status: Status::Implemented,
    },
    LayerItem {
        id: "IE8",
        name: "importação de efeito por IA",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "IE9",
        name: "galeria da comunidade",
        status: Status::OutOfScope(Reason::Cloud),
    },
    LayerItem {
        id: "D01",
        name: "catálogo de dispositivos",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D02",
        name: "DPI do mouse",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D03",
        name: "luz do teclado",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D04",
        name: "luz lateral",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D05",
        name: "curso e RT magnético",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D06",
        name: "timers de sono",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D07",
        name: "geometria de tela",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D08",
        name: "macro nova",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D09",
        name: "outras configurações",
        status: Status::Implemented,
    },
    LayerItem {
        id: "D10",
        name: "marca e build",
        status: Status::Implemented,
    },
    LayerItem {
        id: "L01",
        name: "limite de pixels da tela",
        status: Status::Implemented,
    },
    LayerItem {
        id: "L02",
        name: "limite de bytes por quadro/arquivo",
        status: Status::Implemented,
    },
    LayerItem {
        id: "L03",
        name: "limite de quadros",
        status: Status::Implemented,
    },
];

/// Quantos itens estão implementados.
pub fn implemented() -> usize {
    LAYER_ITEMS
        .iter()
        .filter(|item| matches!(item.status, Status::Implemented))
        .count()
}

/// Itens fora de escopo, com o motivo.
pub fn out_of_scope() -> Vec<(&'static str, &'static str, Reason)> {
    LAYER_ITEMS
        .iter()
        .filter_map(|item| match item.status {
            Status::OutOfScope(reason) => Some((item.id, item.name, reason)),
            Status::Implemented => None,
        })
        .collect()
}

/// Itens implementados, com o nome.
pub fn implemented_items() -> Vec<(&'static str, &'static str)> {
    LAYER_ITEMS
        .iter()
        .filter(|item| matches!(item.status, Status::Implemented))
        .map(|item| (item.id, item.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_has_exactly_twenty_two_items() {
        assert_eq!(LAYER_ITEMS.len(), 22);
        let mut ids: Vec<&str> = LAYER_ITEMS.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 22, "ids repetidos");
    }

    #[test]
    fn the_split_adds_up_and_matches_the_declaration() {
        assert_eq!(
            implemented(),
            14,
            "10 defaults + 3 limites + importação local"
        );
        assert_eq!(
            out_of_scope().len(),
            8,
            "os oito canais de nuvem do fornecedor"
        );
        assert_eq!(implemented() + out_of_scope().len(), LAYER_ITEMS.len());
    }

    #[test]
    fn every_out_of_scope_item_has_a_reason_from_the_menu() {
        for (id, _, reason) in out_of_scope() {
            assert!(
                matches!(reason, Reason::Cloud | Reason::Dfu | Reason::Scope),
                "{id} sem motivo válido"
            );
        }
        let cloud: Vec<&str> = out_of_scope()
            .into_iter()
            .filter(|(_, _, reason)| *reason == Reason::Cloud)
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(cloud.len(), 8, "oito canais são nuvem");
    }

    #[test]
    fn the_ten_defaults_three_limits_and_local_import_are_implemented() {
        let ids: Vec<&str> = implemented_items().into_iter().map(|(id, _)| id).collect();
        for id in [
            "D01", "D02", "D03", "D04", "D05", "D06", "D07", "D08", "D09", "D10",
        ] {
            assert!(ids.contains(&id), "{id} deveria estar implementado");
        }
        for id in ["L01", "L02", "L03", "IE7"] {
            assert!(ids.contains(&id), "{id} deveria estar implementado");
        }
        assert_eq!(ids.len(), 14);
    }
}
