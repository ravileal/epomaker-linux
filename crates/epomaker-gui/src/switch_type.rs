//! O tipo de switch que o *registro do modelo* declara — e nada além disso.
//!
//! O fornecedor pinta as teclas por tipo de switch e mostra a legenda
//! `Switch Type` na tela de remapeamento. O dado vive no registro, campo
//! `switchTypes` (`hot_swap.switch_types` nas capabilities, `switchTypes` no
//! inventário): é uma lista de nomes de switch que o modelo aceita, por
//! **modelo**, não por tecla. Nenhuma leitura de firmware devolve o tipo de
//! uma tecla, então este módulo nunca inventa um: quando a lista tem mais de
//! um tipo, a grade fica neutra e a tela diz por quê; quando o operador
//! escolhe um dos tipos declarados, ele escolheu — não foi adivinhado.
//!
//! A classificação é conservadora por nome: `磁` (magnético), `机械`
//! (mecânico), `光` (óptico), `静电` (capacitivo). Nome que não cai em nenhuma
//! regra vira [`SwitchKind::Unknown`] e não colore nada.

use egui::Color32;

use crate::theme::Theme;

use rust_i18n::t;

/// A família de switch que um nome do registro descreve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchKind {
    /// `磁玉`, `云玉磁轴`, … — eixo magnético (Hall).
    Magnetic,
    /// `机械轴`, `高特`, … — switch mecânico comum.
    Mechanical,
    /// `光轴` — switch óptico.
    Optical,
    /// `静电容` — switch capacitivo.
    Capacitive,
    /// Nome que nenhuma regra reconhece: nunca colore.
    Unknown,
}

impl SwitchKind {
    /// Os quatro tipos que a legenda mostra, na ordem da tela do fornecedor.
    pub const ALL: [SwitchKind; 4] = [
        SwitchKind::Magnetic,
        SwitchKind::Mechanical,
        SwitchKind::Optical,
        SwitchKind::Capacitive,
    ];

    /// Rótulo em PT-BR.
    pub fn label(self) -> &'static str {
        match self {
            SwitchKind::Magnetic => "magnético",
            SwitchKind::Mechanical => "mecânico",
            SwitchKind::Optical => "óptico",
            SwitchKind::Capacitive => "capacitivo",
            SwitchKind::Unknown => "não classificado",
        }
    }

    /// [`SwitchKind::label`] in the current locale.
    pub fn label_localized(self) -> String {
        match self {
            SwitchKind::Magnetic => t!("switch.kind.magnetic").into_owned(),
            SwitchKind::Mechanical => t!("switch.kind.mechanical").into_owned(),
            SwitchKind::Optical => t!("switch.kind.optical").into_owned(),
            SwitchKind::Capacitive => t!("switch.kind.capacitive").into_owned(),
            SwitchKind::Unknown => t!("switch.kind.unknown").into_owned(),
        }
    }

    /// O nome que o registro usa em inglês (a agulha de cobertura procura por
    /// ele, e o teste garante que existe).
    pub fn wire(self) -> &'static str {
        match self {
            SwitchKind::Magnetic => "magnetic",
            SwitchKind::Mechanical => "mechanical",
            SwitchKind::Optical => "optical",
            SwitchKind::Capacitive => "capacitive",
            SwitchKind::Unknown => "unknown",
        }
    }

    /// `true` para os quatro tipos que podem pintar uma tecla.
    pub fn known(self) -> bool {
        self != SwitchKind::Unknown
    }

    /// Lê o tipo de um texto de configuração (`magnetic`, `mecânico`, …).
    pub fn from_wire(text: &str) -> Option<SwitchKind> {
        let value = text.trim().to_ascii_lowercase();
        SwitchKind::ALL
            .into_iter()
            .find(|kind| {
                value == kind.wire()
                    || value == kind.label()
                    || (kind.wire() == "magnetic" && value == "magnetica")
            })
    }

    /// Cor da faixa na tecla. Valores fixos, medidos contra o branco da
    /// grade; não saem do tema para a legenda e a tecla nunca divergirem.
    pub fn color(self) -> Color32 {
        match self {
            SwitchKind::Magnetic => Color32::from_rgb(0x2F, 0x7F, 0x72),
            SwitchKind::Mechanical => Color32::from_rgb(0xB4, 0x69, 0x0E),
            SwitchKind::Optical => Color32::from_rgb(0x6D, 0x5B, 0xD0),
            SwitchKind::Capacitive => Color32::from_rgb(0x2F, 0x6F, 0xB0),
            SwitchKind::Unknown => Color32::TRANSPARENT,
        }
    }

    /// Tinta legível sobre [`Self::color`].
    pub fn ink(self) -> Color32 {
        Color32::from_rgb(0xF7, 0xF7, 0xF2)
    }

    /// Cor suave para o fundo da tecla (a faixa usa [`Self::color`]).
    pub fn wash(self) -> Color32 {
        let c = self.color();
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 28)
    }
}

/// Classifica um nome de switch do registro. Nunca adivinha: o que não casa
/// com uma regra explícita fica [`SwitchKind::Unknown`].
pub fn classify(name: &str) -> SwitchKind {
    let text = name.trim();
    if text.is_empty() {
        return SwitchKind::Unknown;
    }
    let lower = text.to_ascii_lowercase();
    // Nomes do fornecedor vêm em chinês; o inglês cobre registros traduzidos.
    if text.contains('磁') || lower.contains("magnetic") || lower.contains("hall effect") {
        return SwitchKind::Magnetic;
    }
    if text.contains("机械") || lower.contains("mechanical") {
        return SwitchKind::Mechanical;
    }
    if text.contains('光') || lower.contains("optical") {
        return SwitchKind::Optical;
    }
    if text.contains("静电") || lower.contains("capacitive") {
        return SwitchKind::Capacitive;
    }
    SwitchKind::Unknown
}

/// O que o registro declara para um par USB: os nomes crus, os tipos que a
/// classificação reconhece e a linha de onde vieram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchCatalog {
    /// Modelo cuja linha trouxe a lista (o par USB pode ter várias linhas).
    pub model: String,
    /// Nomes exatamente como o registro os publica.
    pub types: Vec<String>,
    /// Tipos reconhecidos, sem repetição e na ordem do registro.
    pub kinds: Vec<SwitchKind>,
    /// Linha de fonte do registro (`hot_swap.source`).
    pub source: String,
}

impl SwitchCatalog {
    /// O único tipo que o registro declara, quando **todos** os nomes caem no
    /// mesmo tipo conhecido. Lista vazia, mista ou com nome não classificado
    /// devolve `None`: a grade fica neutra em vez de escolher um lado.
    pub fn unique_kind(&self) -> Option<SwitchKind> {
        let mut kinds = self.types.iter().map(|name| classify(name));
        let first = kinds.next()?;
        if !first.known() {
            return None;
        }
        if kinds.all(|kind| kind == first) {
            Some(first)
        } else {
            None
        }
    }

    /// Os tipos conhecidos que o registro lista, sem repetição.
    pub fn kinds_known(&self) -> Vec<SwitchKind> {
        let mut out: Vec<SwitchKind> = Vec::new();
        for name in &self.types {
            let kind = classify(name);
            if kind.known() && !out.contains(&kind) {
                out.push(kind);
            }
        }
        out
    }

    /// Quantos nomes o registro lista e quantos não classificaram.
    pub fn unknown_count(&self) -> usize {
        self.types
            .iter()
            .filter(|name| !classify(name).known())
            .count()
    }

    /// Uma linha honesta para a legenda.
    pub fn summary_pt(&self) -> String {
        self.summary_inner(false)
    }

    /// [`SwitchCatalog::summary_pt`] in the current locale.
    pub fn summary_localized(&self) -> String {
        self.summary_inner(true)
    }

    fn summary_inner(&self, localized: bool) -> String {
        let known = self.kinds_known().len();
        let unknown = self.unknown_count();
        let mut text = if localized {
            t!("switch.catalog.summary", count = self.types.len()).into_owned()
        } else {
            format!(
                "registro do modelo: {} tipo(s) listado(s)",
                self.types.len()
            )
        };
        if unknown > 0 {
            if localized {
                text.push_str(
                    &t!("switch.catalog.summary_unknown_suffix", unknown = unknown).into_owned(),
                );
            } else {
                text.push_str(&format!(", {unknown} sem classificação"));
            }
        }
        if known > 1 {
            if localized {
                text.push_str(&t!("switch.catalog.summary_neutral_suffix").into_owned());
            } else {
                text.push_str("; sem dado por tecla, a grade fica neutra até você escolher um tipo");
            }
        }
        text
    }
}

/// Lê `switchTypes` do registro para um par USB.
///
/// Usa as capabilities do par (o mesmo registro que o resto do app lê). O par
/// pode compartilhar várias linhas; a lista é a união delas, porque qualquer
/// uma descreve um modelo que o par pode ser. Um par sem linha com
/// `switchTypes` devolve `None` — e a tela diz que não há dado.
pub fn catalog_for_pair(vendor_id: u16, product_id: u16) -> Option<SwitchCatalog> {
    let registry = epomaker_registry::Registry::embedded();
    catalog_from_rows(&registry.capabilities_for_usb(vendor_id, product_id))
}

/// A parte pura de [`catalog_for_pair`], testável sem tocar o registro.
pub fn catalog_from_rows(rows: &[epomaker_registry::ModelCapabilities]) -> Option<SwitchCatalog> {
    let mut model = String::new();
    let mut types: Vec<String> = Vec::new();
    let mut source = String::new();
    for row in rows {
        let Some(swap) = row.hot_swap.value.as_ref() else {
            continue;
        };
        if swap.switch_types.is_empty() {
            continue;
        }
        if model.is_empty() {
            model = row
                .name
                .clone()
                .unwrap_or_else(|| format!("{:04x}:{:04x}", row.vendor_id, row.product_id));
            source = row.hot_swap.source.clone();
        }
        for name in &swap.switch_types {
            if !types.iter().any(|seen| seen == name) {
                types.push(name.clone());
            }
        }
    }
    if types.is_empty() {
        return None;
    }
    let mut kinds: Vec<SwitchKind> = Vec::new();
    for name in &types {
        let kind = classify(name);
        if kind.known() && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    Some(SwitchCatalog {
        model,
        types,
        kinds,
        source,
    })
}

/// A cor que a tecla recebe: só quando o operador ligou a coloração e existe
/// um tipo escolhido (ou um único tipo declarado). `None` = tecla neutra.
pub fn tint_for(catalog: &SwitchCatalog, choice: Option<SwitchKind>) -> Option<SwitchKind> {
    match choice {
        Some(kind) if catalog.kinds_known().contains(&kind) => Some(kind),
        Some(_) => None,
        None => catalog.unique_kind(),
    }
}

/// Legenda curta de um tipo, com o nome do registro ao lado quando houver.
pub fn legend_label(kind: SwitchKind) -> String {
    format!("{} ({})", kind.label(), kind.wire())
}

/// [`legend_label`] in the current locale.
pub fn legend_label_localized(kind: SwitchKind) -> String {
    t!(
        "switch.legend.with_wire",
        label = kind.label_localized(),
        wire = kind.wire()
    )
    .into_owned()
}

/// The legend line for one declared name: the supplier's real name when the
/// dictionary publishes it, else the generic kind label. Never invents a name.
///
/// The name that comes out is drawable text: the record's Chinese is replaced
/// by the catalogue's English name, then by the catalogue key, and only then by
/// the kind label — so a machine with no CJK face shows `Magneto King Switch
/// (magnético)` or `switchType12 (magnético)`, never a box.
pub fn legend_label_for(name: Option<&str>, kind: SwitchKind) -> String {
    legend_label_for_with(name, kind, crate::cjk::available())
}

/// [`legend_label_for`] with the fallback stated, for the test that pins the
/// machine without a CJK face.
pub fn legend_label_for_with(name: Option<&str>, kind: SwitchKind, fallback_font: bool) -> String {
    let english = name
        .and_then(crate::switch_catalog::catalog_name_for_cn)
        .map(|english| crate::cjk::render(english, fallback_font))
        .filter(|english| !english.is_empty());
    if let Some(english) = english {
        return format!("{english} ({})", kind.label());
    }
    match name {
        Some(name) => {
            // With a face that draws Han the declared name is already legible;
            // without one it becomes the catalogue name, then the catalogue key.
            let direct = crate::cjk::render(name, fallback_font);
            let drawn = if direct.is_empty() {
                crate::switch_catalog::drawable_name_for_cn(name, fallback_font)
            } else {
                direct
            };
            if drawn.is_empty() {
                legend_label(kind)
            } else {
                format!("{drawn} · {}", kind.label())
            }
        }
        None => legend_label(kind),
    }
}

/// [`legend_label_for`] in the current locale.
pub fn legend_label_for_localized(name: Option<&str>, kind: SwitchKind) -> String {
    legend_label_for_localized_with(name, kind, crate::cjk::available())
}

/// [`legend_label_for_localized`] with the fallback stated, for tests.
pub fn legend_label_for_localized_with(
    name: Option<&str>,
    kind: SwitchKind,
    fallback_font: bool,
) -> String {
    let english = name
        .and_then(crate::switch_catalog::catalog_name_for_cn)
        .map(|english| crate::cjk::render(english, fallback_font))
        .filter(|english| !english.is_empty());
    if let Some(english) = english {
        return t!(
            "switch.legend.with_name",
            name = english.as_str(),
            label = kind.label_localized()
        )
        .into_owned();
    }
    match name {
        Some(name) => {
            let direct = crate::cjk::render(name, fallback_font);
            let drawn = if direct.is_empty() {
                crate::switch_catalog::drawable_name_for_cn(name, fallback_font)
            } else {
                direct
            };
            if drawn.is_empty() {
                legend_label_localized(kind)
            } else {
                t!(
                    "switch.legend.with_drawn",
                    drawn = drawn.as_str(),
                    label = kind.label_localized()
                )
                .into_owned()
            }
        }
        None => legend_label_localized(kind),
    }
}

/// Um chip de legenda do tipo, desenhado direto no `ui` (a grade usa a mesma
/// cor na faixa da tecla).
pub fn legend_chip(ui: &mut egui::Ui, theme: &Theme, kind: SwitchKind, selected: bool) -> bool {
    let label = kind.label_localized();
    let width = 20.0 + label.chars().count() as f32 * 6.2_f32;
    let (rect, response) = ui.allocate_exact_size(
        egui::Vec2::new(width.min(150.0), 18.0),
        egui::Sense::click(),
    );
    let fill = if selected {
        kind.color()
    } else {
        theme.palette.surface_sunken
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(
            if selected { 1.5_f32 } else { 1.0_f32 },
            if selected {
                kind.color()
            } else {
                theme.palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    let swatch = egui::Rect::from_min_size(
        rect.min + egui::Vec2::new(4.0, 4.0),
        egui::Vec2::new(10.0, 10.0),
    );
    ui.painter().rect_filled(swatch, 2.0, kind.color());
    ui.painter().text(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(10.5),
        if selected {
            kind.ink()
        } else {
            theme.palette.text
        },
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_names_classify_without_guessing() {
        assert_eq!(classify("磁玉"), SwitchKind::Magnetic);
        assert_eq!(classify("云玉磁轴"), SwitchKind::Magnetic);
        assert_eq!(classify("万磁王"), SwitchKind::Magnetic);
        assert_eq!(classify("机械轴"), SwitchKind::Mechanical);
        // `高特` é uma marca de switch, não um tipo: fica desconhecido.
        assert_eq!(classify("高特"), SwitchKind::Unknown);
        assert_eq!(classify("光轴"), SwitchKind::Optical);
        assert_eq!(classify("静电容"), SwitchKind::Capacitive);
        assert_eq!(classify("Hall Effect"), SwitchKind::Magnetic);
        assert_eq!(classify("mechanical"), SwitchKind::Mechanical);
        assert_eq!(classify(""), SwitchKind::Unknown);
        assert_eq!(classify("天王"), SwitchKind::Unknown, "nome sem regra fica desconhecido");
    }

    #[test]
    fn the_legend_uses_the_real_name_when_the_dictionary_has_it() {
        assert_eq!(
            legend_label_for_with(Some("磁玉"), SwitchKind::Magnetic, true),
            "Magnetic Jade (magnético)"
        );
        assert_eq!(
            legend_label_for_with(Some("磁玉pro"), SwitchKind::Magnetic, true),
            "Jade Pro (magnético)"
        );
        // A name with no published translation keeps the declared text and the
        // kind; it is never renamed into a switch the vendor did not name.
        assert_eq!(
            legend_label_for_with(Some("未知轴"), SwitchKind::Unknown, true),
            "未知轴 · não classificado"
        );
        assert_eq!(
            legend_label_for_with(None, SwitchKind::Optical, true),
            "óptico (optical)"
        );
    }

    /// The same legend without a CJK face: the Chinese becomes the catalogue
    /// name, then the catalogue key, then the kind — never a `□`.
    #[test]
    fn the_legend_never_draws_cjk_without_a_fallback_face() {
        assert_eq!(
            legend_label_for_with(Some("磁玉"), SwitchKind::Magnetic, false),
            "Magnetic Jade (magnético)"
        );
        assert_eq!(
            legend_label_for_with(Some("未知轴"), SwitchKind::Unknown, false),
            "não classificado (unknown)"
        );
        // A known switch with no English dictionary entry falls back to its
        // catalogue key, so the operator still knows which switch it is.
        let documented = crate::switch_catalog::SWITCHES
            .iter()
            .find(|entry| entry.name_cn.is_some() && entry.name_en == entry.name_cn.unwrap())
            .expect("o catálogo guarda nomes só em chinês");
        let line = legend_label_for_with(documented.name_cn, SwitchKind::Unknown, false);
        assert!(!crate::cjk::has_cjk(&line), "{line}");
        assert!(line.contains(documented.key), "{line}");
    }

    #[test]
    fn the_four_known_kinds_have_distinct_colours_and_labels() {
        let mut colours = Vec::new();
        let mut labels = Vec::new();
        for kind in SwitchKind::ALL {
            assert!(kind.known());
            colours.push((kind.color().r(), kind.color().g(), kind.color().b()));
            labels.push(kind.label());
            assert!(!kind.wire().is_empty());
        }
        colours.sort_unstable();
        colours.dedup();
        assert_eq!(colours.len(), 4, "duas cores iguais na legenda");
        labels.dedup();
        assert_eq!(labels.len(), 4);
        assert_eq!(SwitchKind::Unknown.color().a(), 0, "desconhecido não pinta");
    }

    fn row(name: &str, types: &[&str]) -> epomaker_registry::ModelCapabilities {
        let json = serde_json::json!({
            "vendorId": 0x3151,
            "productId": 0x5030,
            "name": name,
            "layers": {"value": null, "source": "", "confidence": "unknown"},
            "screen": {"value": null, "source": "", "confidence": "unknown"},
            "rgb_matrix_size": {"value": null, "source": "", "confidence": "unknown"},
            "rgb_per_key": {"value": null, "source": "", "confidence": "unknown"},
            "knob": {"value": null, "source": "", "confidence": "unknown"},
            "bluetooth": {"value": null, "source": "", "confidence": "unknown"},
            "battery": {"value": null, "source": "", "confidence": "unknown"},
            "dongle": {"value": null, "source": "", "confidence": "unknown"},
            "rapid_trigger": {"value": null, "source": "", "confidence": "unknown"},
            "macro_count": {"value": null, "source": "", "confidence": "unknown"},
            "nkro": {"value": null, "source": "", "confidence": "unknown"},
            "polling_hz": {"value": null, "source": "", "confidence": "unknown"},
            "sensor": {"value": null, "source": "", "confidence": "unknown"},
            "display_language": {"value": null, "source": "", "confidence": "unknown"},
            "hot_swap": {
                "value": {"replaceable": true, "switch_types": types},
                "source": "fixture do teste",
                "confidence": "vendor_record"
            }
        });
        serde_json::from_value(json).expect("capabilities de teste")
    }

    #[test]
    fn a_single_declared_kind_colours_the_whole_board() {
        let catalog = catalog_from_rows(&[row("Placa X", &["磁玉", "磁玉pro"])]).expect("catálogo");
        assert_eq!(catalog.unique_kind(), Some(SwitchKind::Magnetic));
        assert_eq!(tint_for(&catalog, None), Some(SwitchKind::Magnetic));
        assert_eq!(catalog.kinds, vec![SwitchKind::Magnetic]);
    }

    #[test]
    fn a_mixed_record_leaves_the_grid_neutral_until_the_operator_chooses() {
        let catalog =
            catalog_from_rows(&[row("HE65 V2 TMR", &["磁玉", "机械轴", "天王"])]).expect("catálogo");
        assert_eq!(catalog.unique_kind(), None, "lista mista não escolhe por conta própria");
        assert_eq!(tint_for(&catalog, None), None, "sem dado por tecla = tecla neutra");
        assert_eq!(
            catalog.kinds_known(),
            vec![SwitchKind::Magnetic, SwitchKind::Mechanical]
        );
        assert_eq!(catalog.unknown_count(), 1);
        // Uma escolha explícita de um tipo declarado pinta; escolher um tipo
        // que o registro não lista continua neutro.
        assert_eq!(
            tint_for(&catalog, Some(SwitchKind::Magnetic)),
            Some(SwitchKind::Magnetic)
        );
        assert_eq!(tint_for(&catalog, Some(SwitchKind::Optical)), None);
        assert!(catalog.summary_pt().contains("neutra"));
    }

    #[test]
    fn a_record_without_switch_types_has_no_catalog() {
        assert!(catalog_from_rows(&[]).is_none());
        let empty = row("Sem lista", &[]);
        assert!(catalog_from_rows(&[empty]).is_none());
    }

    #[test]
    fn the_embedded_record_of_the_he65_pair_declares_its_switch_types() {
        // O dado existe no registro: o HE65 V2 (TMR, productNum 3417) publica
        // a lista. O par compartilha linhas, então a união é o que a tela vê.
        let catalog = catalog_for_pair(0x3151, 0x5030).expect("HE65 V2 declara switchTypes");
        assert!(!catalog.types.is_empty());
        assert!(catalog.types.iter().any(|name| name.contains('磁')), "{:?}", catalog.types);
        assert!(catalog.kinds.contains(&SwitchKind::Magnetic));
        assert!(catalog.unique_kind().is_none(), "o registro lista mais de um tipo");
        assert!(catalog.source.contains("supportedSwitchTypes"), "{}", catalog.source);
        // Um par inexistente não inventa catálogo.
        assert!(catalog_for_pair(0xFFFF, 0xFFFF).is_none());
    }
}
