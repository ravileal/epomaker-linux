//! `probe`: enumera HID, resolve o `vid:pid` no catálogo e pergunta `0x8F`.
//!
//! Nada aqui escreve. O `probe` é a etapa em que ainda se pode desistir sem
//! consequência: ele diz **quais** modelos o catálogo oferece para a placa
//! anexada, qual família de opcodes saiu daí, qual coleção HID é a de
//! configuração, e o que o teclado respondeu ao `0x8F` — direto ou pelo relay do
//! dongle. Se o `vid:pid` não está no catálogo, o processo sai com código 3 e não
//! sugere família nenhuma.

use epomaker_hid::discovery::{enumerate, Interface};
use epomaker_registry::Registry;
use royuan_codec::Family;

use crate::board::{self, Candidate, ResolveError, ResolvedBoard, Resolution};
use crate::hidkey::HidKeyboard;
use crate::identify::Identify;

/// O que o `probe` deve olhar.
#[derive(Clone, Debug, Default)]
pub struct ProbeOptions {
    /// Restringe a um `vid:pid` (aceita uma placa não anexada).
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    /// Usa o catálogo + o dublê em memória: testável sem hardware.
    pub simulate: bool,
    /// Só considera dispositivos criados por `/dev/uhid`.
    pub virtual_only: bool,
    /// Família preferida no modo simulado.
    pub prefer: Option<Family>,
    /// Emite JSON em vez de texto.
    pub json: bool,
}

impl ProbeOptions {
    pub fn ids(&self) -> Option<(u16, u16)> {
        match (self.vendor_id, self.product_id) {
            (Some(vendor_id), Some(product_id)) => Some((vendor_id, product_id)),
            _ => None,
        }
    }
}

/// Uma interface HID anexada, com o que o catálogo sabe dela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedLine {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub product: Option<String>,
    pub in_catalog: bool,
    pub catalog_family: Option<&'static str>,
    /// Criado por `/dev/uhid` (sysfs sob `/virtual/misc/uhid`).
    pub virtual_device: bool,
}

impl AttachedLine {
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor_id, self.product_id)
    }
}

/// O resultado do probe, já formatado nas duas saídas.
#[derive(Clone, Debug)]
pub struct ProbeReport {
    pub attached: Vec<AttachedLine>,
    pub board: Option<ResolvedBoard>,
    pub candidates: Vec<Candidate>,
    pub identify: Option<IdentifyLine>,
    /// Uma frase por seção, para o terminal.
    pub lines: Vec<String>,
    pub exit: i32,
}

/// A resposta do `0x8F`, como o relatório a mostra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentifyLine {
    pub opcode: u8,
    pub answered: bool,
    pub via: String,
    pub prefix: Vec<u8>,
    pub error: Option<String>,
}

impl ProbeReport {
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "tool": crate::proof::TOOL,
            "tool_version": crate::VERSION,
            "attached": self.attached.iter().map(|line| serde_json::json!({
                "usb": line.usb(),
                "interface": line.interface_number,
                "usage_page": line.usage_page,
                "usage": line.usage,
                "product": line.product,
                "in_catalog": line.in_catalog,
                "catalog_family": line.catalog_family,
                "virtual_device": line.virtual_device,
            })).collect::<Vec<_>>(),
            "candidates": self.candidates.iter().map(|candidate| serde_json::json!({
                "model": candidate.model,
                "family": candidate.family,
                "confidence": candidate.confidence,
                "config_class": candidate.config_class,
                "wireless": candidate.wireless,
                "supported": candidate.supported,
            })).collect::<Vec<_>>(),
            "board": self.board.as_ref().map(|board| serde_json::json!({
                "usb": board.usb(),
                "model": board.model,
                "catalog_family": board.catalog_family_label(),
                "protocol_family": board.family.name(),
                "scope": board.scope,
                "variant": board.variant,
                "confirmed_by": board.confirmed_by,
                "config_collection": board.collection(),
                "interface_number": board.interface_number,
                "wireless": board.wireless,
            })),
            "identify": self.identify.as_ref().map(|identify| serde_json::json!({
                "opcode": identify.opcode,
                "answered": identify.answered,
                "via": identify.via,
                "prefix": identify.prefix,
                "error": identify.error,
            })),
            "exit": self.exit,
        })
    }
}

fn attached_line(interface: &Interface, registry: &Registry, virtual_device: bool) -> AttachedLine {
    let devices = registry.by_usb_ids(interface.vendor_id, interface.product_id);
    AttachedLine {
        vendor_id: interface.vendor_id,
        product_id: interface.product_id,
        interface_number: interface.interface_number,
        usage_page: interface.usage_page,
        usage: interface.usage,
        product: interface.product.clone(),
        in_catalog: !devices.is_empty(),
        catalog_family: devices
            .first()
            .map(|device| board::family_label(device.family())),
        virtual_device,
    }
}

/// Enumera e resolve. Sempre devolve um relatório: os casos "não anexada" e
/// "fora do catálogo" são respostas, com código de saída próprio.
pub fn probe(options: &ProbeOptions) -> Result<ProbeReport, String> {
    let registry = Registry::embedded();
    let mut lines = vec![format!(
        "epomaker-accept probe — catálogo com {} modelo(s)",
        registry.len()
    )];

    let mut attached: Vec<AttachedLine> = Vec::new();
    if options.simulate {
        let resolution = board::simulate(options.prefer).map_err(|error| error.to_string())?;
        attached.push(AttachedLine {
            vendor_id: resolution.board.vendor_id,
            product_id: resolution.board.product_id,
            interface_number: resolution.board.interface_number.unwrap_or(2),
            usage_page: resolution.board.usage_page,
            usage: resolution.board.usage,
            product: Some(format!("{} (simulado)", resolution.board.model)),
            in_catalog: true,
            catalog_family: Some(resolution.board.catalog_family_label()),
            virtual_device: false,
        });
    } else {
        let interfaces = enumerate().map_err(|error| format!("enumeração HID falhou: {error}"))?;
        let virtual_ids = crate::device::virtual_usb_ids();
        for interface in &interfaces {
            let is_virtual = virtual_ids.contains(&(interface.vendor_id, interface.product_id));
            attached.push(attached_line(interface, &registry, is_virtual));
        }
    }

    lines.push(format!(
        "interfaces HID anexadas: {} ({} do catálogo)",
        attached.len(),
        attached.iter().filter(|line| line.in_catalog).count()
    ));
    for line in &attached {
        lines.push(format!(
            "  · {} iface {} usage_page {:#06x}/{}{}{}{}",
            line.usb(),
            line.interface_number,
            line.usage_page,
            line.usage,
            line.product
                .as_ref()
                .map(|product| format!(" {product:?}"))
                .unwrap_or_default(),
            line.catalog_family
                .map(|family| format!(" [{family}]"))
                .unwrap_or_else(|| " [fora do catálogo]".to_string()),
            if line.virtual_device { " [uhid]" } else { "" }
        ));
    }

    // Alvo: o par pedido na linha de comando, ou a primeira interface catalogada
    // (ou a primeira interface UHID, com `--virtual`).
    let target = match options.ids() {
        Some(ids) => Some(ids),
        None if options.simulate => attached
            .first()
            .map(|line| (line.vendor_id, line.product_id)),
        None if options.virtual_only => attached
            .iter()
            .find(|line| line.in_catalog && line.virtual_device)
            .map(|line| (line.vendor_id, line.product_id)),
        None => attached
            .iter()
            .find(|line| line.in_catalog)
            .map(|line| (line.vendor_id, line.product_id)),
    };

    let Some((vendor_id, product_id)) = target else {
        let mut report = ProbeReport {
            attached,
            board: None,
            candidates: Vec::new(),
            identify: None,
            lines,
            exit: crate::EXIT_FAILED,
        };
        report.lines.push(if options.virtual_only {
            format!(
                "nenhum dispositivo UHID do catálogo está anexado; inicie uhid-kbd (ou passe --vid/--pid de um nó uhid) — {} modelo(s) no catálogo",
                registry.len()
            )
        } else {
            format!(
                "nenhuma placa do catálogo está anexada; anexe um teclado ou passe --vid/--pid ({} modelo(s) no catálogo)",
                registry.len()
            )
        });
        return Ok(report);
    };

    lines.push(format!("alvo: {vendor_id:04x}:{product_id:04x}"));

    if options.virtual_only
        && !attached.iter().any(|line| {
            line.vendor_id == vendor_id
                && line.product_id == product_id
                && line.virtual_device
        })
    {
        lines.push(format!(
            "recusa: {vendor_id:04x}:{product_id:04x} não é um dispositivo UHID anexado; `--virtual` não aceita hardware nem placa ausente"
        ));
        return Ok(ProbeReport {
            attached,
            board: None,
            candidates: board::candidates(&registry, vendor_id, product_id),
            identify: None,
            lines,
            exit: crate::EXIT_UNRESOLVED,
        });
    }

    // A interface é resolvida depois, pela coleção de configuração; aqui o que
    // importa é identidade + variante.
    let resolution: Resolution = match board::resolve(&registry, vendor_id, product_id, None) {
        Ok(resolution) => resolution,
        Err(error) => {
            return Ok(out_of_catalog(lines, error, &registry, vendor_id, product_id))
        }
    };

    lines.push(format!(
        "candidatos do catálogo para {}: {}",
        resolution.board.usb(),
        resolution.candidates.len()
    ));
    for candidate in &resolution.candidates {
        lines.push(format!(
            "  · {} [{}]{}{}",
            candidate.model,
            candidate.family,
            candidate
                .confidence
                .as_ref()
                .map(|confidence| format!(" confiança {confidence}"))
                .unwrap_or_default(),
            if candidate.supported { "" } else { " (não suportado)" }
        ));
    }
    lines.push(format!(
        "família: {} → {} ({})",
        resolution.board.catalog_family_label(),
        resolution.board.family.name(),
        "royuan-codec"
    ));
    lines.push(format!(
        "variante: {} (confirmada por {} variante(s) do escopo {})",
        resolution.board.variant,
        resolution.board.confirmed_by,
        resolution.board.scope
    ));
    // A coleção de configuração é a que o registro declara (0xFFFF/2 no
    // configurador do fornecedor), não a primeira interface do par: um receptor
    // 2.4 GHz expõe seis interfaces e só uma delas fala o protocolo.
    let config_interface = attached
        .iter()
        .find(|line| {
            line.vendor_id == vendor_id
                && line.product_id == product_id
                && line.usage_page == resolution.board.usage_page
                && line.usage == resolution.board.usage
        })
        .or_else(|| {
            attached
                .iter()
                .find(|line| line.vendor_id == vendor_id && line.product_id == product_id)
        })
        .map(|line| line.interface_number);

    let mut board = resolution.board.clone();
    board.interface_number = config_interface;

    lines.push(format!(
        "coleção de configuração: {} (interface {})",
        board.collection(),
        config_interface
            .map(|number| number.to_string())
            .unwrap_or_else(|| "não anexada".to_string())
    ));

    let target_attached = attached
        .iter()
        .any(|line| line.vendor_id == vendor_id && line.product_id == product_id);
    let identify = identify_of(&board, options, !target_attached);
    match &identify {
        Some(line) if line.answered => lines.push(format!(
            "identify {:#04x}: respondeu via {} — {}",
            line.opcode,
            line.via,
            line.prefix
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        )),
        Some(line) => lines.push(format!(
            "identify {:#04x}: sem resposta ({})",
            line.opcode,
            line.error.clone().unwrap_or_else(|| "sem detalhe".to_string())
        )),
        None => lines.push(format!(
            "identify {:#04x}: não tentado — a placa está no catálogo mas não está anexada",
            0x8Fu8
        )),
    }

    let answered = identify.as_ref().map(|line| line.answered).unwrap_or(false);
    let exit = if answered { crate::EXIT_OK } else { crate::EXIT_FAILED };
    lines.push(match exit {
        crate::EXIT_OK => "resultado: placa resolvida e identificada".to_string(),
        _ => "resultado: placa no catálogo, mas o 0x8f não confirmou identidade".to_string(),
    });

    Ok(ProbeReport {
        attached,
        board: Some(board),
        candidates: resolution.candidates,
        identify,
        lines,
        exit,
    })
}

fn identify_of(board: &ResolvedBoard, options: &ProbeOptions, detached: bool) -> Option<IdentifyLine> {
    if detached && !options.simulate {
        return None;
    }
    if options.simulate {
        let mut keyboard = epomaker_ops::SimulatedKeyboard::new(board.family);
        return Some(match keyboard.identify() {
            Ok(reply) => IdentifyLine {
                opcode: reply.opcode,
                answered: true,
                via: reply.via.to_string(),
                prefix: reply.bytes.iter().copied().take(8).collect(),
                error: None,
            },
            Err(error) => IdentifyLine {
                opcode: 0x8F,
                answered: false,
                via: "simulated".to_string(),
                prefix: Vec::new(),
                error: Some(error),
            },
        });
    }

    // Direto primeiro; se o teclado não estiver na coleção com fio (o caso de um
    // dongle 2.4 GHz), o mesmo 0x8F vai pelo relay, que seleciona o alvo e libera
    // a resposta. Nenhum dos dois caminhos escreve.
    let mut errors: Vec<String> = Vec::new();
    match HidKeyboard::open_direct(board) {
        Ok(mut keyboard) => match keyboard.identify() {
            Ok(reply) => return Some(line_of(&reply)),
            Err(error) => errors.push(format!("direto: {error}")),
        },
        Err(error) => errors.push(format!("direto: {error}")),
    }
    match HidKeyboard::open_relay(board) {
        Ok(mut keyboard) => match keyboard.identify() {
            Ok(reply) => return Some(line_of(&reply)),
            Err(error) => errors.push(format!("relay: {error}")),
        },
        Err(error) => errors.push(format!("relay: {error}")),
    }
    Some(IdentifyLine {
        opcode: 0x8F,
        answered: false,
        via: "direct+relay".to_string(),
        prefix: Vec::new(),
        error: Some(errors.join("; ")),
    })
}

fn line_of(reply: &crate::identify::IdentifyReply) -> IdentifyLine {
    IdentifyLine {
        opcode: reply.opcode,
        answered: true,
        via: reply.via.to_string(),
        prefix: reply.bytes.iter().copied().take(8).collect(),
        error: None,
    }
}

fn out_of_catalog(
    mut lines: Vec<String>,
    error: ResolveError,
    registry: &Registry,
    vendor_id: u16,
    product_id: u16,
) -> ProbeReport {
    lines.push(format!("recusa: {error}"));
    ProbeReport {
        attached: Vec::new(),
        board: None,
        candidates: board::candidates(registry, vendor_id, product_id),
        identify: None,
        lines,
        exit: crate::EXIT_UNRESOLVED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulate_reports_family_variant_and_identify() {
        let report = probe(&ProbeOptions {
            simulate: true,
            prefer: Some(Family::Yc500),
            ..ProbeOptions::default()
        })
        .expect("probe simulado");
        assert_eq!(report.exit, crate::EXIT_OK);
        assert_eq!(report.board.as_ref().expect("placa").family, Family::Yc500);
        let identify = report.identify.as_ref().expect("identify");
        assert!(identify.answered);
        assert_eq!(identify.via, "simulated");
        assert!(report.text().contains("yc500"));
    }

    #[test]
    fn an_unknown_usb_id_exits_non_zero_and_names_the_catalog() {
        let report = probe(&ProbeOptions {
            vendor_id: Some(0x1234),
            product_id: Some(0x5678),
            ..ProbeOptions::default()
        })
        .expect("probe");
        assert_eq!(report.exit, crate::EXIT_UNRESOLVED);
        assert!(report.board.is_none());
        assert!(report.text().contains("não está no catálogo"));
    }

    #[test]
    fn a_catalogued_but_absent_board_reports_no_identify() {
        // 3151:4015 é a linha Phantom no catálogo; se algum dia estiver anexada,
        // o teste deixa de valer (e o `probe` real continua sem escrever nada).
        let report = probe(&ProbeOptions {
            vendor_id: Some(0x3151),
            product_id: Some(0x4015),
            ..ProbeOptions::default()
        })
        .expect("probe");
        assert_eq!(report.exit, crate::EXIT_FAILED);
        let board = report.board.as_ref().expect("catálogo resolve");
        assert_eq!(board.family, Family::Gen2, "a linha Phantom é gen2");
        assert!(report.identify.is_none());
        assert!(report.text().contains("não está anexada"));
    }

    #[test]
    fn the_json_view_carries_the_same_facts() {
        let report = probe(&ProbeOptions {
            simulate: true,
            prefer: Some(Family::Gen2),
            ..ProbeOptions::default()
        })
        .expect("probe simulado");
        let json = report.json();
        assert_eq!(json["board"]["protocol_family"], "gen2");
        assert_eq!(json["identify"]["answered"], true);
        assert_eq!(json["exit"], 0);
    }
}
