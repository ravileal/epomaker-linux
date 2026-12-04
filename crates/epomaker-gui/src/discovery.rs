//! The HID discovery panel: what the session layer already enumerates, in a
//! list the operator can pick from.
//!
//! There is no connection screen. `device::scan` enumerates the HID tree and
//! [`crate::device::resolve`] keeps only pairs the catalogue knows, so the panel
//! is a view over that list: pair, the family the catalogue resolves, how many
//! models share the pair, and one button per row.
//!
//! Refreshing runs enumeration only. Nothing here opens a transport, sends a
//! frame or reads a page — the guard test pins that `device::scan` (the one
//! function the refresh calls) mentions `discovery::enumerate` and never a
//! transport. A device that answers badly shows up as unreadable when a page
//! asks, not at discovery time.

use crate::device::BoardInfo;
use crate::theme::Theme;

/// One row of the discovery list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryRow {
    /// Index into the board list the row came from.
    pub index: usize,
    /// `3151:5030`.
    pub pair: String,
    /// Family label the catalogue resolves (`ROYUAN gen2`).
    pub family: String,
    /// Family slug when a codec path exists (`gen2`), else `None`.
    pub family_key: Option<&'static str>,
    /// First catalogue label of the pair.
    pub model: String,
    /// How many catalogue records share the pair.
    pub records: usize,
    /// The vendor configuration collection is present.
    pub config_collection: bool,
    /// The catalogue marks the pair as a magnetic-axis board.
    pub magnetic: bool,
    /// The pair resolves as a CH585 mouse.
    pub mouse: bool,
}

impl DiscoveryRow {
    /// `3151:5030 · ROYUAN gen2`.
    pub fn title(&self) -> String {
        format!("{} · {}", self.pair, self.family)
    }

    /// The honest second line: shared pairs say so instead of pretending the
    /// first catalogue row is "the" board.
    pub fn note(&self) -> String {
        let mut parts = vec![self.model.clone()];
        if self.records > 1 {
            parts.push(format!(
                "{m} modelos no catálogo para este par; a família vem do primeiro registro",
                m = self.records
            ));
        }
        if !self.config_collection {
            parts.push("sem a coleção de configuração (0xFFFF/2): leitura indisponível".to_string());
        }
        if self.mouse {
            parts.push("mouse CH585".to_string());
        } else if self.magnetic {
            parts.push("eixo magnético".to_string());
        }
        parts.join(" · ")
    }

    /// The family is one a codec in this workspace drives.
    pub fn has_codec(&self) -> bool {
        matches!(
            self.family_key,
            Some("gen2" | "yc500" | "ch585" | "via" | "ruilianwei")
        )
    }

    /// Selecting this row is useful: the pair resolved to a catalogue record.
    /// A pair without a codec stays selectable, because the tabs that read the
    /// catalogue (Sobre, Backup) still work; the row says who can be driven.
    pub fn selectable(&self) -> bool {
        true
    }
}

/// Build the panel's rows from the boards the session layer resolved.
pub fn rows(boards: &[BoardInfo]) -> Vec<DiscoveryRow> {
    boards
        .iter()
        .enumerate()
        .map(|(index, board)| DiscoveryRow {
            index,
            pair: board.usb(),
            family: board.family.clone(),
            family_key: board.family_key,
            model: board.model.clone(),
            records: board.records,
            config_collection: board.config_collection,
            magnetic: board.magnetic,
            mouse: board.is_mouse(),
        })
        .collect()
}

/// The one-line summary above the list.
pub fn summary(boards: &[BoardInfo]) -> String {
    if boards.is_empty() {
        "nenhum dispositivo compatível encontrado no HID".to_string()
    } else {
        format!(
            "{} dispositivo(s) compatível(is) encontrados no HID (só enumeração, nenhum IO aberto)",
            boards.len()
        )
    }
}

/// Draw the list. Returns the index of a row whose button was clicked.
pub fn panel(ui: &mut egui::Ui, theme: &Theme, boards: &[BoardInfo]) -> Option<usize> {
    let p = theme.palette;
    ui.label(
        egui::RichText::new(summary(boards))
            .size(theme.type_scale.small)
            .color(p.text_muted),
    );
    if boards.is_empty() {
        return None;
    }
    let mut picked = None;
    for row in rows(boards) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(row.title())
                        .size(theme.type_scale.body)
                        .color(p.text),
                );
                ui.label(
                    egui::RichText::new(row.note())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        row.selectable(),
                        egui::Button::new(egui::RichText::new("Selecionar").small()),
                    )
                    .on_hover_text("usa este dispositivo nas abas; nenhuma página é lida agora")
                    .clicked()
                {
                    picked = Some(row.index);
                }
                if !row.has_codec() {
                    ui.label(
                        egui::RichText::new("sem codec próprio")
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                    );
                }
            });
        });
        ui.separator();
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_hid::discovery::Interface;

    fn iface(vid: u16, pid: u16, page: u16, usage: u16) -> Interface {
        Interface {
            vendor_id: vid,
            product_id: pid,
            interface_number: 2,
            usage_page: page,
            usage,
            product: Some("HE65 V2".to_string()),
        }
    }

    #[test]
    fn rows_carry_pair_family_and_the_shared_model_count() {
        let interfaces = vec![
            iface(0x3151, 0x5030, 0x0001, 0x06),
            iface(0x3151, 0x5030, 0xFFFF, 0x02),
        ];
        let boards = crate::device::resolve(&interfaces);
        let rows = rows(&boards);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.pair, "3151:5030");
        assert_eq!(row.family, "ROYUAN gen2");
        assert_eq!(row.family_key, Some("gen2"));
        assert!(row.config_collection);
        assert!(row.selectable());
        // The shared pair is spelled out; it is not collapsed to one model.
        assert!(row.records > 1);
        assert!(row.note().contains("modelos no catálogo"));
        assert!(summary(&boards).contains("nenhum IO aberto"));
        assert_eq!(
            summary(&[]),
            "nenhum dispositivo compatível encontrado no HID"
        );
    }

    #[test]
    fn the_refresh_path_enumerates_and_never_opens_a_transport() {
        // `device::scan` is the only thing the panel's refresh calls. Pinning
        // its source keeps a future edit from opening a transport at discovery
        // time.
        let source = include_str!("device.rs");
        assert!(source.contains("discovery::enumerate"));
        assert!(!source.contains("Transport::open"));
        assert!(!source.contains("send("));
    }
}
