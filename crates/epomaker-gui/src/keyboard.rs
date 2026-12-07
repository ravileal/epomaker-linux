//! The Keyboard screen: the keymap grid, the slot editor and the
//! proven single-slot write.

use crate::advanced_form::{AdvancedForm, AdvancedKind};
use crate::keycode_picker;
#[allow(unused_imports)]
use crate::prelude::*;
use crate::switch_catalog;
use crate::switch_type::{self, SwitchCatalog, SwitchKind};
use crate::widgets::canvas;
use royuan_codec::keycodes::Category;
use rust_i18n::t;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// The one sentence the custom-layer read has to say: the transport returns a
/// single keymap block, not a second custom layer. The vendor's
/// `Read from Custom Layer` names the same 128-slot block this page already
/// reads; declaring that is the honest way to close the item.
pub const CUSTOM_LAYER_DECLARATION: &str =
    "o transporte devolve só o bloco do keymap (0x80, 128 slots de 4 bytes); não há \
     comando separado de camada Custom devolvendo outro mapa — esta leitura é a mesma \
     do keymap e o resultado é a grade abaixo";

/// What the custom-layer button did in this session.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CustomLayerRead {
    pub(crate) attempted: bool,
    pub(crate) source: Option<Source>,
    pub(crate) reason: Option<String>,
}

impl CustomLayerRead {
    /// A read is only a success when a layer is on screen and it came from the
    /// device; the embedded capture is not a board answer.
    pub(crate) fn line(&self) -> String {
        match (&self.source, &self.reason) {
            (_, Some(reason)) => format!("{CUSTOM_LAYER_DECLARATION}; falhou: {reason}"),
            (Some(Source::Device), None) => CUSTOM_LAYER_DECLARATION.to_string(),
            (Some(Source::Capture), None) => {
                format!("{CUSTOM_LAYER_DECLARATION}; nesta sessão a grade veio da captura embutida")
            }
            (None, None) if self.attempted => {
                format!("{CUSTOM_LAYER_DECLARATION}; nenhuma página voltou")
            }
            (None, None) => CUSTOM_LAYER_DECLARATION.to_string(),
        }
    }
}

/// The four tabs under the keyboard, in the vendor app's order and wording:
/// Custom Keys, Magnetic Switch Settings, Advanced Key Settings, Other
/// Settings. Travel is a sub-section of the magnetic tab, not a tab of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorTab {
    Custom,
    Magnetic,
    Advanced,
    Other,
}

impl EditorTab {
    pub(crate) const ALL: [EditorTab; 4] = [
        EditorTab::Custom,
        EditorTab::Magnetic,
        EditorTab::Advanced,
        EditorTab::Other,
    ];

    // Kept for the out-of-slice callers/tests that pin the pt-BR names by
    // `&str`; the tab strip draws `label_localized`.
    #[allow(dead_code)]
    pub(crate) fn label(self) -> &'static str {
        match self {
            EditorTab::Custom => "Teclas personalizadas",
            EditorTab::Magnetic => "Chaves magnéticas",
            EditorTab::Advanced => "Teclas avançadas",
            EditorTab::Other => "Outras configurações",
        }
    }

    /// The localized tab label for the current `rust-i18n` locale. The
    /// static [`EditorTab::label`] stays for callers outside this slice
    /// (and the legacy tests that pin the pt-BR names); the tab strip
    /// migrated in slice 1 draws this one.
    pub(crate) fn label_localized(self) -> String {
        match self {
            EditorTab::Custom => t!("keyboard.tab.custom").into_owned(),
            EditorTab::Magnetic => t!("keyboard.tab.magnetic").into_owned(),
            EditorTab::Advanced => t!("keyboard.tab.advanced").into_owned(),
            EditorTab::Other => t!("keyboard.tab.other").into_owned(),
        }
    }
}

/// The secondary, vertical navigation inside Custom Keys — the same four rows
/// the vendor app stacks down the left edge of the content card: Combo Keys,
/// Key Scheme, Functions and Disable Key, in that order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CustomSub {
    ComboKeys,
    KeyScheme,
    Functions,
    DisableKey,
}

impl CustomSub {
    pub(crate) const ALL: [CustomSub; 4] = [
        CustomSub::ComboKeys,
        CustomSub::KeyScheme,
        CustomSub::Functions,
        CustomSub::DisableKey,
    ];

    /// The visible label, in the language of the rest of the interface.
    // Kept for the out-of-slice callers/tests that pin the pt-BR names by
    // `&str`; the sub-navigation draws `label_localized`.
    #[allow(dead_code)]
    pub(crate) fn label(self) -> &'static str {
        match self {
            CustomSub::ComboKeys => "Combo de teclas",
            CustomSub::KeyScheme => "Esquema de teclas",
            CustomSub::Functions => "Funções",
            CustomSub::DisableKey => "Desabilitar tecla",
        }
    }

    /// The localized sub-navigation label; see [`EditorTab::label_localized`]
    /// for why the static [`CustomSub::label`] stays. The vendor term keeps
    /// living on the tooltip ([`CustomSub::vendor_label`]), untranslated.
    pub(crate) fn label_localized(self) -> String {
        match self {
            CustomSub::ComboKeys => t!("keyboard.sub.combo_keys").into_owned(),
            CustomSub::KeyScheme => t!("keyboard.sub.key_scheme").into_owned(),
            CustomSub::Functions => t!("keyboard.sub.functions").into_owned(),
            CustomSub::DisableKey => t!("keyboard.sub.disable_key").into_owned(),
        }
    }

    /// The vendor's own term, kept on the tooltip rather than lost with the
    /// translation: the clean screen still declares the mapping it mirrors.
    pub(crate) fn vendor_label(self) -> &'static str {
        match self {
            CustomSub::ComboKeys => "Combo Keys",
            CustomSub::KeyScheme => "Key Scheme",
            CustomSub::Functions => "Functions",
            CustomSub::DisableKey => "Disable Key",
        }
    }
}

/// The visible label of the two parameterised keys whose vendor term was still
/// English in the clean screen. Every other kind keeps its existing label and
/// `AdvancedKind::label()` remains the vendor term on the tooltip.
fn advanced_kind_label(kind: AdvancedKind) -> String {
    match kind {
        AdvancedKind::RestoreKey => {
            t!("keyboard.advanced.restore_read_label").into_owned()
        }
        AdvancedKind::Extended => t!("keyboard.advanced.extended_label").into_owned(),
        _ => kind.label_localized(),
    }
}

/// The keyboard rail's scroll area, configured once so the bar is painted only
/// for content that really overflows. The explicit visibility matters: the
/// left navigation rail uses `AlwaysVisible` and the two must not drift.
fn keyboard_rail_scroll(id: &'static str, max_height: f32) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(max_height)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
}

/// One loaded layer plus the values it had when it was read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayerView {
    pub(crate) source: Source,
    pub(crate) profile: u8,
    pub(crate) slots: Vec<KeySlot>,
    pub(crate) original: Vec<KeySlot>,
}

impl crate::gates::LayerSnapshot for LayerView {
    fn source(&self) -> &Source {
        &self.source
    }
    fn profile(&self) -> u8 {
        self.profile
    }
}

impl LayerView {
    pub(crate) fn from_bytes(source: Source, profile: u8, bytes: &[u8]) -> Self {
        let mut slots = Vec::with_capacity(128);
        for chunk in bytes.chunks_exact(4) {
            slots.push(KeySlot::decode([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        while slots.len() < 128 {
            slots.push(KeySlot::None);
        }
        Self {
            source,
            profile,
            original: slots.clone(),
            slots,
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        self.slots != self.original
    }
}

#[derive(Clone, Debug)]
pub(crate) struct WriteReport {
    pub(crate) plan: WritePlan,
    pub(crate) outcome: Outcome,
}

/// Truncate a key label so it fits a key of `w` units.
pub(crate) fn cap(text: &str, w: f32, unit: f32) -> String {
    let max_chars = ((w * unit) / (unit * 0.16)).max(3.0) as usize;
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{shortened}.")
    }
}

/// Read the keycode field: `3a`, `0x3a` (keyboard page) or a wider value such
/// as `e9`/`0xe9` (consumer page). Zero means the transparent slot. A value
/// whose usage falls outside its page is refused rather than written.
pub(crate) fn parse_keycode(text: &str) -> Option<UsageCode> {
    let digits = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    if digits.is_empty() {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match value {
        0 => Some(UsageCode::Transparent),
        v if v <= 0xFF => UsageCode::hid(v as u8),
        v if v <= 0xFFFF => UsageCode::consumer(v as u16),
        _ => None,
    }
}

/// What Enter/Escape do in the inline keycode field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InlineKey {
    /// Enter with the field losing focus: same as the Confirmar button.
    Confirm,
    /// Escape while the field has focus: throw the typed value away.
    Cancel,
}

/// The vendor's inline-edit keys (`8c1f1a77.js:1 → onKeyDown Enter/Escape`),
/// as one pure decision so the field cannot drift from the test.
pub(crate) fn inline_key(
    lost_focus: bool,
    has_focus: bool,
    enter: bool,
    escape: bool,
) -> Option<InlineKey> {
    if lost_focus && enter {
        Some(InlineKey::Confirm)
    } else if escape && (has_focus || lost_focus) {
        // egui surrenders focus on Escape in the same frame, so both flags can
        // describe the same keystroke.
        Some(InlineKey::Cancel)
    } else {
        None
    }
}

// ------------------------------------------------------------ the page split
//
// The vendor card stacks the keyboard drawing on top and the tabbed editor
// right below it, and both stay inside the window. That stack is a height
// budget, not two independent fills: the canvas may not take the whole column
// (inside a vertical scroll area `available_height()` is infinite, which is
// what once pushed the tabs and the panel out of a 1440×960 window), and the
// panel may not collapse to zero when the window is short.

/// Shortest editor card that still shows the four-row rail and its buttons.
pub(crate) const EDITOR_MIN_HEIGHT: f32 = 300.0;
/// Tallest the keyboard plate may grow, whatever the window height. The vendor
/// screen gives the plate about 30 % of 750 px (~225 px); 220 px at 960 keeps
/// that share and still leaves the character grid whole under the tabs.
pub(crate) const KEYBOARD_MAX_HEIGHT: f32 = 220.0;
/// Shortest keyboard plate the page shrinks to before the editor's floor wins.
pub(crate) const KEYBOARD_MIN_HEIGHT: f32 = 170.0;
/// The strip the keyboard column carries under the plate (Desfazer/Refazer and
/// the zoom row). It is part of the column's height, so the split has to take
/// it off the band before handing a plate height to [`keymap_split`].
pub(crate) const CANVAS_STRIP_HEIGHT: f32 = 42.0;
/// The gap, the tab strip and the gap under it: taken off the band before the
/// keyboard and the editor split the rest.
pub(crate) const KEYMAP_TAB_CHROME: f32 = 56.0;
/// Width of the secondary rail inside the editor card.
pub(crate) const SUB_NAV_WIDTH: f32 = 150.0;

/// How the page's vertical band is shared between the keyboard and the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct KeymapSplit {
    pub keyboard: f32,
    pub editor: f32,
}

/// Split `band` pixels into keyboard + editor.
///
/// `natural_keyboard` is the plate height the current width produces. The
/// keyboard grows with the band up to [`KEYBOARD_MAX_HEIGHT`], never past half
/// of it, and always leaves [`EDITOR_MIN_HEIGHT`] for the panel — in a window
/// too short for both, the keyboard is the half that gives way. The column's
/// own strip ([`CANVAS_STRIP_HEIGHT`]) is spent out of the band first: the
/// split's two halves plus that strip and [`KEYMAP_TAB_CHROME`] add up to the
/// band, which is what keeps the tabs and the panel inside the window.
pub(crate) fn keymap_split(band: f32, natural_keyboard: f32) -> KeymapSplit {
    let usable = (band - KEYMAP_TAB_CHROME - CANVAS_STRIP_HEIGHT).max(0.0);
    if !usable.is_finite() || usable <= 0.0 {
        return KeymapSplit {
            keyboard: 0.0,
            editor: EDITOR_MIN_HEIGHT,
        };
    }
    let ceiling = (usable * 0.5).clamp(KEYBOARD_MIN_HEIGHT.min(usable), KEYBOARD_MAX_HEIGHT);
    let floor = KEYBOARD_MIN_HEIGHT.min(usable * 0.4);
    let wanted = if natural_keyboard.is_finite() {
        natural_keyboard.clamp(floor, ceiling)
    } else {
        ceiling
    };
    // The panel's floor is a hard constraint: the keyboard gives the space
    // back instead of letting the tabs fall below the window.
    let keyboard = wanted.min((usable - EDITOR_MIN_HEIGHT).max(0.0));
    KeymapSplit {
        keyboard,
        editor: (usable - keyboard).max(EDITOR_MIN_HEIGHT),
    }
}

/// Height of the plate the canvas draws for `width`: the SVG aspect plus the
/// card's padding on both sides.
pub(crate) fn plate_height(width: f32, canvas_width: f32, canvas_height: f32, pad: f32) -> f32 {
    if canvas_width <= 0.0 || !width.is_finite() {
        return 0.0;
    }
    (width * (canvas_height / canvas_width)).max(0.0) + pad * 2.0
}

/// Inverse of [`plate_height`]: the width whose plate is at most `height`
/// pixels tall. Zero when there is no height to give.
pub(crate) fn width_for_plate(height: f32, canvas_width: f32, canvas_height: f32, pad: f32) -> f32 {
    if canvas_height <= 0.0 || !height.is_finite() {
        return 0.0;
    }
    ((height - pad * 2.0).max(0.0) * (canvas_width / canvas_height)).max(0.0)
}

/// The editor height the window actually paints: the split's share, but never
/// below the panel's floor. A zero, negative or non-finite leftover (the old
/// `available_height()` bug) is answered with the floor, never with a panel
/// that has no room to draw.
pub(crate) fn editor_panel_height(share: f32) -> f32 {
    if share.is_finite() {
        share.max(EDITOR_MIN_HEIGHT)
    } else {
        EDITOR_MIN_HEIGHT
    }
}

/// The canvas command this frame carries, consuming the key so nothing under
/// the plate sees the same press.
///
/// Only called while the plate is hovered, so `-` inside a text field keeps
/// typing a hyphen.
pub(crate) fn keyboard_canvas_command(ui: &egui::Ui) -> Option<canvas::CanvasCommand> {
    let candidates = [
        (egui::Modifiers::NONE, egui::Key::Plus),
        (egui::Modifiers::NONE, egui::Key::Equals),
        (egui::Modifiers::CTRL, egui::Key::Equals),
        (egui::Modifiers::NONE, egui::Key::Minus),
        (egui::Modifiers::CTRL, egui::Key::Num0),
        (egui::Modifiers::NONE, egui::Key::ArrowLeft),
        (egui::Modifiers::NONE, egui::Key::ArrowRight),
        (egui::Modifiers::NONE, egui::Key::ArrowUp),
        (egui::Modifiers::NONE, egui::Key::ArrowDown),
    ];
    ui.input_mut(|input| {
        for (mods, key) in candidates {
            if input.consume_key(mods, key) {
                return canvas::CanvasCommand::for_key(key, mods);
            }
        }
        None
    })
}

/// How many character keys fit on one row. The vendor's "Basic Characters"
/// grid is a fixed 6×3 block; a fluid count used to reflow it and lose the
/// second legend. Six columns, always.
pub(crate) fn grid_columns(_width: f32) -> usize {
    6
}

/// A cap is 44 px wide; the catalog's `Non-US # and ~` is 84 px of text and
/// painted over its neighbour. The grid prints a short legend for that one
/// entry and carries the full name in the hover, next to the existing action.
// Canonical pt-BR wording of the combo hover; the grid draws
// `keyboard.combo_hint`.
#[allow(dead_code)]
pub(crate) const COMBO_HINT: &str = "põe no Combo key, no rascunho da tecla selecionada";

pub(crate) fn grid_cap_text<'a>(label: &'a str) -> (&'a str, Cow<'static, str>) {
    if label == "Non-US # and ~" {
        (
            "Intl",
            Cow::Owned(
                t!(
                    "keyboard.combo_hint_full",
                    label = label,
                    hint = t!("keyboard.combo_hint")
                )
                .into_owned(),
            ),
        )
    } else {
        (label, Cow::Owned(t!("keyboard.combo_hint").into_owned()))
    }
}

/// The shift legend of a character in the basic grid: `1` → `!`, `2` → `@`,
/// `7` → `&`. `None` where the character has no shifted twin.
pub(crate) fn grid_shift(label: &str) -> Option<&'static str> {
    Some(match label {
        "1" => "!",
        "2" => "@",
        "3" => "#",
        "4" => "$",
        "5" => "%",
        "6" => "^",
        "7" => "&",
        "8" => "*",
        "9" => "(",
        "0" => ")",
        "-" => "_",
        "=" => "+",
        "[" => "{",
        "]" => "}",
        "\\" => "|",
        ";" => ":",
        "'" => "\"",
        "`" => "~",
        "," => "<",
        "." => ">",
        "/" => "?",
        _ => return None,
    })
}

/// Room the basic-character grid leaves under itself: the gap, the
/// "Caracteres estendidos" header and the editor card's own bottom padding.
pub(crate) const CHAR_GRID_FOOTER: f32 = 60.0;
/// Shortest a basic-character cell may get before the grid stops being usable.
pub(crate) const CHAR_CELL_MIN: f32 = 18.0;
/// Tallest a basic-character cell grows; the vendor's grid is a square cap.
pub(crate) const CHAR_CELL_MAX: f32 = 26.0;

/// How many rows the basic-character grid draws in `columns` columns.
///
/// The count is the catalog's, not a constant: the grid has to know how many
/// rows it owes before it can be sized to fit.
pub(crate) fn basic_char_rows(columns: usize) -> usize {
    let columns = columns.max(1);
    let items = usage::CATALOG
        .iter()
        .filter(|option| matches!(option.group, "Letras" | "Dígitos" | "Símbolos"))
        .count();
    items.div_ceil(columns)
}

/// The cell height that makes `rows` rows fit in `height`, spacing included.
///
/// Clamped to a legible band: a window too short for the floor keeps the floor
/// (the page scrolls then, which is honest) instead of drawing a 6 px cap.
pub(crate) fn basic_cell_height(height: f32, rows: usize, spacing: f32) -> f32 {
    if rows == 0 || !height.is_finite() {
        return CHAR_CELL_MAX;
    }
    (height / rows as f32 - spacing).clamp(CHAR_CELL_MIN, CHAR_CELL_MAX)
}

/// Split the vendor SVG's cap legend into the physical key and its shift
/// legend: `1!` → (`1`, `!`), `2@` → (`2`, `@`), `[`+`{` → (`[`, `{`).
/// A plain legend (`A`, `Esc`, `↑`) has no second part, and the spacebar —
/// labelled `Space` in the table — prints nothing on the cap.
pub(crate) fn physical_legends(legend: &str) -> (&str, Option<&str>) {
    if legend == "Space" {
        return ("", None);
    }
    let chars: Vec<char> = legend.chars().collect();
    if chars.len() < 2 {
        return (legend, None);
    }
    let last = *chars.last().unwrap();
    let shifted = matches!(
        last,
        '!' | '@'
            | '#'
            | '$'
            | '%'
            | '^'
            | '&'
            | '*'
            | '('
            | ')'
            | '_'
            | '+'
            | '{'
            | '}'
            | '|'
            | ':'
            | '"'
            | '<'
            | '>'
            | '?'
            | '~'
    );
    if !shifted {
        return (legend, None);
    }
    let cut = legend.len() - last.len_utf8();
    let (head, tail) = legend.split_at(cut);
    (head, Some(tail))
}

/// The combo refusal in the operator's language. The codec's own message names
/// the HID range in hex, which belongs to the diagnostic layer; the clean line
/// says what happened without a byte value.
pub(crate) fn combo_refusal_text(error: &str, debug: bool) -> String {
    if debug {
        return error.to_string();
    }
    if error.contains("at most 3") || error.contains("TooMany") {
        t!("keyboard.combo_refusal.too_many").into_owned()
    } else if error.contains("repeats") {
        t!("keyboard.combo_refusal.repeat").into_owned()
    } else if error.contains("not a HID usage") {
        t!("keyboard.combo_refusal.not_hid").into_owned()
    } else {
        t!("keyboard.combo_refusal.fallback").into_owned()
    }
}

/// "Reset Key": the vendor's button is active whenever a key is selected; with
/// no key (or no read layer) it is grey. Restoring an untouched key is a no-op
/// and says so.
pub(crate) fn reset_key_enabled(layer: Option<&LayerView>, slot: Option<u8>) -> bool {
    layer.is_some() && slot.is_some()
}

/// "Ler da placa" only works when there is a board to read: the demo already
/// holds the embedded capture and has no HID.
pub(crate) fn read_button_enabled(is_demo: bool, job_busy: bool) -> bool {
    !is_demo && !job_busy
}

/// The muted ink of a genuinely disabled control (`Reset Key`, the read chips).
/// `text_faint` is now a 4.57:1 explanatory grey, so a disabled label no longer
/// borrows it: the quieter `#A8A8A8` reads as inactive next to body text.
pub(crate) const DISABLED_INK: Color32 = Color32::from_rgb(0xA8, 0xA8, 0xA8);

/// One of the rail's short read buttons (`↓ placa`, `↓ custom`, `↓ exemplo`).
///
/// The rail keeps its three reads on a single row so all of them stay above the
/// fold; the short label says which map is read and `reason` keeps the whole
/// explanation on hover, disabled or not. Returns whether it was clicked.
pub(crate) fn rail_read_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    enabled: bool,
    width: f32,
    label: &str,
    reason: &str,
) -> bool {
    let p = theme.palette;
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .size(theme.type_scale.micro)
                .color(if enabled { p.text } else { DISABLED_INK }),
        )
        .min_size(Vec2::new(width, 24.0))
        .fill(if enabled { p.accent_soft } else { Color32::TRANSPARENT })
        .stroke(Stroke::new(
            1.0_f32,
            if enabled { p.accent } else { p.border },
        )),
    )
    .on_disabled_hover_text(reason)
    .on_hover_text(reason)
    .clicked()
}

/// As ações do menu do slot, no lugar do arrastar/selecionar do fornecedor.
///
/// O menu abre pelo botão "⋯" ao lado do seletor (o clique direito continua
/// suprimido sobre o teclado: nenhum menu do sistema abre no canvas). Nenhuma
/// ação envia nada — todas mexem só no rascunho; a escrita continua sendo o
/// "Confirmar" e o diálogo único.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotAction {
    /// Desabilita a tecla (`KeySlot::None`).
    Clear,
    /// Volta ao valor que a leitura trouxe.
    Restore,
    /// Guarda a função desta tecla para colar em outra.
    Copy,
    /// Cola a função guardada nesta tecla.
    Paste,
    /// Pula para a próxima tecla alterada.
    NextDirty,
}

impl SlotAction {
    pub(crate) const ALL: [SlotAction; 5] = [
        SlotAction::Clear,
        SlotAction::Restore,
        SlotAction::Copy,
        SlotAction::Paste,
        SlotAction::NextDirty,
    ];

    // Canonical pt-BR kept for the tests; the menus draw `label_localized`.
    #[allow(dead_code)]
    pub(crate) fn label(self) -> &'static str {
        match self {
            SlotAction::Clear => "Desabilitar a tecla",
            SlotAction::Restore => "Restaurar o valor lido",
            SlotAction::Copy => "Copiar a função",
            SlotAction::Paste => "Colar nesta tecla",
            SlotAction::NextDirty => "Ir para a próxima alterada",
        }
    }

    /// Localized form of [`SlotAction::label`] for the menus.
    pub(crate) fn label_localized(self) -> String {
        match self {
            SlotAction::Clear => t!("keyboard.action.clear").into_owned(),
            SlotAction::Restore => t!("keyboard.action.restore").into_owned(),
            SlotAction::Copy => t!("keyboard.action.copy").into_owned(),
            SlotAction::Paste => t!("keyboard.action.paste").into_owned(),
            SlotAction::NextDirty => t!("keyboard.action.next_dirty").into_owned(),
        }
    }

    /// Localized form of [`SlotAction::hint`] for the menus.
    pub(crate) fn hint_localized(self) -> String {
        match self {
            SlotAction::Clear => t!("keyboard.action_hint.clear").into_owned(),
            SlotAction::Restore => t!("keyboard.action_hint.restore").into_owned(),
            SlotAction::Copy => t!("keyboard.action_hint.copy").into_owned(),
            SlotAction::Paste => t!("keyboard.action_hint.paste").into_owned(),
            SlotAction::NextDirty => t!("keyboard.action_hint.next_dirty").into_owned(),
        }
    }

    // Canonical pt-BR kept for the tests; the menus draw `hint_localized`.
    #[allow(dead_code)]
    pub(crate) fn hint(self) -> &'static str {
        match self {
            SlotAction::Clear => {
                "selecione a tecla na grade, aplique Desabilitar a tecla e confirme: a tecla \
                 deixa de disparar; Restaurar o valor lido volta ao padrão"
            }
            SlotAction::Restore => "volta ao byte que a placa devolveu na leitura",
            SlotAction::Copy => "guarda a função para colar em outra tecla",
            SlotAction::Paste => "usa a função copiada; nada é enviado",
            SlotAction::NextDirty => "percorre o rascunho sem tocar no teclado",
        }
    }

    pub(crate) fn enabled(
        self,
        layer: Option<&LayerView>,
        slot: Option<u8>,
        clipboard: Option<u8>,
    ) -> bool {
        let Some(layer) = layer else { return false };
        let Some(slot) = slot else { return false };
        let index = slot as usize;
        match self {
            SlotAction::Clear => layer.slots.get(index).copied() != Some(KeySlot::None),
            SlotAction::Restore => {
                layer.slots.get(index).copied() != layer.original.get(index).copied()
            }
            SlotAction::Copy => index < layer.slots.len(),
            SlotAction::Paste => clipboard
                .map(|source| source as usize != index && (source as usize) < layer.slots.len())
                .unwrap_or(false),
            SlotAction::NextDirty => layer.dirty(),
        }
    }
}

/// O que uma ação do menu fez, para a linha de status e para a seleção.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SlotEffect {
    /// O rascunho mudou; o texto diz o quê.
    Changed(String),
    /// A seleção andou para outro slot.
    Select(u8),
    /// A área de transferência guardou um slot.
    Copied(u8),
    /// Nada a fazer, com o motivo.
    Nothing(String),
}

/// One item of the floating menu that a right-click on a cap opens.
///
/// The vendor's editor opens a context menu on the key itself; this app used to
/// drop the secondary press on the whole plate. The menu now exists on the cap
/// (the empty plate keeps a small menu of its own) and every item edits the
/// draft only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyMenu {
    /// Put the palette's `choice` on this key (or the whole selection).
    ApplyHere(u8),
    /// `KeySlot::None` on this key, or the whole selection.
    Disable(u8),
    /// Back to the value the read brought.
    Restore(u8),
    /// Paste the copied key function here.
    Paste(u8),
    /// Every addressable slot of the layer.
    SelectAll,
    /// No key selected.
    ClearSelection,
}

/// The board whose vendor record publishes the three knob zones
/// (`other.knobKeyCodes`): HE65 V2 TMR, `3151:5030`.
pub(crate) const KNOB_ZONE_USB: (u16, u16) = (0x3151, 0x5030);

/// The three knob zones for a pair, or the honest reason there are none.
///
/// The registry only carries the `knob` flag; the zone functions come from the
/// vendor record (`knobKeyCodes`), which this crate has measured for one pair.
/// For any other pair the answer is “absent with a reason”, never a guessed
/// mapping.
pub(crate) fn knob_zones_for_pair(
    vendor_id: u16,
    product_id: u16,
) -> Result<&'static [keygrid::KnobZoneSpec], String> {
    let registry = epomaker_registry::Registry::embedded();
    let rows = registry.capabilities_for_usb(vendor_id, product_id);
    let declares = rows.iter().any(|row| row.knob.value == Some(true));
    if !declares {
        return Err(t!("keyboard.knob.absent_reason").into_owned());
    }
    if (vendor_id, product_id) == KNOB_ZONE_USB {
        Ok(&keygrid::HE65_KNOB_ZONES)
    } else {
        Err(t!(
            "keyboard.knob.only_pair",
            pair = format!("{:04x}:{:04x}", KNOB_ZONE_USB.0, KNOB_ZONE_USB.1)
        )
        .into_owned())
    }
}

/// As três instruções numeradas com que o fornecedor ensina a desabilitar.
///
/// São as chaves `1. Select the key to disable…`, `2. After selecting the key,
/// click the "Disable Key" button…` e `3. After disabling, the key will not be
/// triggered and disabling can be restored to default`. Aqui a mesma instrução
/// aparece numerada na página, apontando para os controles que esta janela tem.
#[allow(dead_code)]
pub(crate) const DISABLE_STEPS: [&str; 3] = [
    "1. Selecione a tecla na grade ao lado — ou um grupo, com Shift+clique ou o retângulo.",
    "2. Clique em \"Desabilitar a tecla\" e confirme: a função da tecla fica vazia no rascunho.",
    "3. Desabilitada, a tecla não dispara; \"Restaurar o valor lido\" devolve o valor que a placa devolveu.",
];

/// Localized form of [`DISABLE_STEPS`] for the guided page; the const
/// stays the canonical pt-BR wording the tests pin.
pub(crate) fn disable_steps_localized() -> [String; 3] {
    [
        t!("keyboard.disable.step1").into_owned(),
        t!("keyboard.disable.step2").into_owned(),
        t!("keyboard.disable.step3").into_owned(),
    ]
}

/// Os slots que o rascunho desabilitou: vazios agora, com função na leitura.
///
/// Comparar com `original` é o que separa "esta tecla já vinha vazia" de "esta
/// tecla foi desabilitada aqui", que é o item que o fornecedor mostra.
pub(crate) fn disabled_by_draft(layer: &LayerView) -> Vec<u8> {
    (0..layer.slots.len())
        .filter(|index| {
            layer.slots.get(*index).copied() == Some(KeySlot::None)
                && layer.original.get(*index).copied() != Some(KeySlot::None)
        })
        .map(|index| index as u8)
        .collect()
}

/// "Item desabilitado atual: tecla 12 (A); tecla 30 (S)" ou "nenhum".
pub(crate) fn disabled_item_line(layer: Option<&LayerView>) -> String {
    let Some(layer) = layer else {
        return t!("keyboard.disabled.current_none_map").into_owned();
    };
    let disabled = disabled_by_draft(layer);
    if disabled.is_empty() {
        return t!("keyboard.disabled.current_none").into_owned();
    }
    let names: Vec<String> = disabled
        .iter()
        .take(6)
        .map(|slot| {
            let name = layer
                .original
                .get(usize::from(*slot))
                .copied()
                .map(crate::usage::slot_label)
                .unwrap_or_else(|| "—".to_string());
            t!("keyboard.disabled.key_named", slot = slot, name = name).into_owned()
        })
        .collect();
    let more = if disabled.len() > 6 {
        t!("keyboard.disabled.more", count = disabled.len() - 6).into_owned()
    } else {
        String::new()
    };
    t!(
        "keyboard.disabled.current",
        names = format!("{}{more}", names.join("; "))
    )
    .into_owned()
}

/// "Limpar a função de 2 tecla(s): 5, 9" — o escopo exato do gesto.
pub(crate) fn clear_scope_line(slots: &[u8]) -> String {
    if slots.is_empty() {
        return t!("keyboard.clear.none").into_owned();
    }
    let list: Vec<String> = slots.iter().take(8).map(|slot| slot.to_string()).collect();
    let more = if slots.len() > 8 {
        t!("keyboard.disabled.more", count = slots.len() - 8).into_owned()
    } else {
        String::new()
    };
    t!(
        "keyboard.clear.scope",
        count = slots.len(),
        list = list.join(", "),
        more = more
    )
    .into_owned()
}

/// Aplica uma ação do menu ao rascunho. Puro: nada aqui toca a placa.
pub(crate) fn apply_slot_action(
    layer: &mut LayerView,
    slot: u8,
    action: SlotAction,
    clipboard: &mut Option<u8>,
) -> SlotEffect {
    let index = slot as usize;
    if index >= layer.slots.len() {
        return SlotEffect::Nothing(t!("keyboard.slot.outside_layer", slot = slot).into_owned());
    }
    match action {
        SlotAction::Clear => {
            layer.slots[index] = KeySlot::None;
            SlotEffect::Changed(t!("keyboard.slot.disabled_draft", slot = slot).into_owned())
        }
        SlotAction::Restore => {
            let Some(original) = layer.original.get(index).copied() else {
                return SlotEffect::Nothing(t!("keyboard.slot.no_read_value", slot = slot).into_owned());
            };
            layer.slots[index] = original;
            SlotEffect::Changed(
                t!(
                    "keyboard.slot.restored_to",
                    slot = slot,
                    label = crate::usage::slot_label(original)
                )
                .into_owned(),
            )
        }
        SlotAction::Copy => {
            *clipboard = Some(slot);
            SlotEffect::Copied(slot)
        }
        SlotAction::Paste => {
            let Some(source) = *clipboard else {
                return SlotEffect::Nothing(t!("keyboard.slot.no_copied_function").into_owned());
            };
            let Some(value) = layer.slots.get(source as usize).copied() else {
                return SlotEffect::Nothing(t!("keyboard.slot.source_gone", source = source).into_owned());
            };
            layer.slots[index] = value;
            SlotEffect::Changed(
                t!(
                    "keyboard.slot.received_from",
                    slot = slot,
                    label = crate::usage::slot_label(value),
                    source = source
                )
                .into_owned(),
            )
        }
        SlotAction::NextDirty => {
            let len = layer.slots.len();
            let next = (1..=len)
                .map(|step| ((index + step) % len) as u8)
                .find(|candidate| {
                    layer.slots.get(*candidate as usize).copied()
                        != layer.original.get(*candidate as usize).copied()
                });
            match next {
                Some(candidate) => SlotEffect::Select(candidate),
                None => SlotEffect::Nothing(t!("keyboard.slot.none_changed").into_owned()),
            }
        }
    }
}

/// Apply one menu action to every selected key. Pure like the single version,
/// and it walks the selection in ascending slot order so repeated runs report
/// the same count.
pub(crate) fn apply_slot_action_many(
    layer: &mut LayerView,
    slots: &[u8],
    action: SlotAction,
    clipboard: &mut Option<u8>,
) -> SlotEffect {
    if slots.is_empty() {
        return SlotEffect::Nothing(t!("keyboard.slot.none_selected").into_owned());
    }
    if slots.len() == 1 {
        return apply_slot_action(layer, slots[0], action, clipboard);
    }
    match action {
        SlotAction::Clear => {
            let mut changed = 0;
            for slot in slots {
                if let Some(value) = layer.slots.get_mut(usize::from(*slot)) {
                    if *value != KeySlot::None {
                        *value = KeySlot::None;
                        changed += 1;
                    }
                }
            }
            SlotEffect::Changed(t!("keyboard.slot.many_disabled", count = changed).into_owned())
        }
        SlotAction::Restore => {
            let mut changed = 0;
            for slot in slots {
                let index = usize::from(*slot);
                if let (Some(value), Some(original)) = (
                    layer.slots.get_mut(index),
                    layer.original.get(index).copied(),
                ) {
                    if *value != original {
                        *value = original;
                        changed += 1;
                    }
                }
            }
            SlotEffect::Changed(
                t!("keyboard.slot.many_restored", count = changed).into_owned(),
            )
        }
        SlotAction::Copy => {
            // The clipboard holds one slot, so a group copy keeps the primary.
            let slot = slots[0];
            *clipboard = Some(slot);
            SlotEffect::Copied(slot)
        }
        SlotAction::Paste => {
            let Some(source) = *clipboard else {
                return SlotEffect::Nothing(t!("keyboard.slot.no_copied_function").into_owned());
            };
            let Some(value) = layer.slots.get(usize::from(source)).copied() else {
                return SlotEffect::Nothing(t!("keyboard.slot.source_gone", source = source).into_owned());
            };
            let mut changed = 0;
            for slot in slots {
                if *slot == source {
                    continue;
                }
                if let Some(target) = layer.slots.get_mut(usize::from(*slot)) {
                    *target = value;
                    changed += 1;
                }
            }
            SlotEffect::Changed(
                t!(
                    "keyboard.slot.many_received",
                    count = changed,
                    label = crate::usage::slot_label(value),
                    source = source
                )
                .into_owned(),
            )
        }
        SlotAction::NextDirty => apply_slot_action(layer, slots[0], action, clipboard),
    }
}

/// Put the pending `choice` on every selected key. Returns how many slots
/// actually changed; the board is untouched.
pub(crate) fn apply_choice_to_selection(
    layer: &mut LayerView,
    slots: &[u8],
    choice: UsageCode,
) -> usize {
    let value = choice.to_slot();
    let mut changed = 0;
    for slot in slots {
        if let Some(target) = layer.slots.get_mut(usize::from(*slot)) {
            if *target != value {
                *target = value;
                changed += 1;
            }
        }
    }
    changed
}

/// Index of the HE65 V2 layout (`Common67_beat65`) in the extracted tables.
pub(crate) fn default_layout_index() -> usize {
    crate::layouts::LAYOUTS
        .iter()
        .position(|layout| layout.model == "Keyboard_67_beat65")
        .unwrap_or(0)
}

pub(crate) struct KeyboardPage {
    pub(crate) editor_tab: EditorTab,
    pub(crate) custom_sub: CustomSub,
    pub(crate) layer: Option<LayerView>,
    pub(crate) selected_slot: Option<u8>,
    pub(crate) choice: UsageCode,
    pub(crate) keycode_input: String,
    /// Busca do seletor de keycodes de firmware (nome ou apelido).
    pub(crate) keycode_query: String,
    /// Filtro de categoria do seletor; `None` = todas.
    pub(crate) keycode_category: Option<Category>,
    /// Código de 4 bytes digitado à mão (`0a 01 00 00`).
    pub(crate) keycode_bytes: String,
    /// Recusa tipada do seletor (fora de faixa, nome desconhecido).
    pub(crate) keycode_error: Option<String>,
    pub(crate) last_write: Option<WriteReport>,
    pub(crate) sample_loaded: bool,
    /// Coloração por tipo de switch ligada (o registro é a única fonte).
    pub(crate) switch_tint: bool,
    /// Tipo escolhido pelo operador entre os que o registro declara.
    pub(crate) switch_choice: Option<SwitchKind>,
    /// Tipo atribuído **por tecla** depois de trocar o switch. O firmware não
    /// guarda esse campo (nenhuma leitura devolve tipo por tecla): fica local,
    /// junto do rascunho, e a tela diz isso.
    pub(crate) per_key_switch: BTreeMap<u8, SwitchKind>,
    /// Nome do switch do registro que o operador escolheu para a tecla, para a
    /// legenda não perder o nome real (`磁玉`, …).
    pub(crate) per_key_switch_name: BTreeMap<u8, String>,
    /// Números de travel/RT no cap, da última leitura magnética.
    pub(crate) show_cap_numbers: bool,
    /// O que a leitura chamada "da camada Custom" realmente devolveu.
    pub(crate) custom_layer: CustomLayerRead,
    /// Biblioteca de esquemas nomeados de teclado/tecla.
    pub(crate) schemes: crate::keyscheme::KeySchemeStore,
    /// Se o arquivo da biblioteca já foi carregado nesta sessão.
    pub(crate) schemes_loaded: bool,
    /// Nome do próximo esquema a criar.
    pub(crate) scheme_name: String,
    /// Modo de reprodução do esquema novo.
    pub(crate) scheme_playback: royuan_codec::keymap::PlaybackMode,
    /// Slot de macro do esquema novo.
    pub(crate) scheme_macro: u8,
    /// Alvo da atribuição do esquema (tecla/knob/roda).
    pub(crate) scheme_target: crate::keyscheme::SchemeTarget,
    /// Recusa da biblioteca (duplicado, nome vazio, regra do fornecedor).
    pub(crate) scheme_error: Option<String>,
    /// Cache do catálogo do par USB: `Registry::embedded` reparseia o JSON.
    pub(crate) switch_catalog: Option<((u16, u16), Option<SwitchCatalog>)>,
    /// Busca no catálogo do fornecedor (por nome, código ou fabricante).
    pub(crate) switch_search: String,
    /// Zoom do canvas do keymap: cinco degraus, 1×..4×.
    pub(crate) canvas_zoom: canvas::Zoom,
    /// Deslocamento do canvas (Space + arrastar).
    pub(crate) canvas_pan: canvas::Pan,
    /// Índice da tabela de layout extraída que o canvas desenha.
    pub(crate) layout: usize,
    /// Pilha de desfazer/refazer da edição pendente, limitada.
    pub(crate) history: canvas::History<KeyEdit>,
    /// Um passo de desfazer/refazer aplicado neste quadro não volta à pilha.
    pub(crate) skip_history: bool,
    /// Slot copiado pelo menu do slot (a área de transferência da edição).
    pub(crate) slot_clipboard: Option<u8>,
    /// Conjunto de teclas selecionadas (clique, Shift+clique e retângulo).
    /// `selected_slot` continua sendo o cursor primário.
    pub(crate) selection: crate::selection::Selection,
    /// Retângulo de seleção em andamento, em pontos de tela.
    pub(crate) drag: Option<(egui::Pos2, egui::Pos2)>,
    /// Formulário das teclas avançadas (DKS, MT, TGL, Fn Lock, Restore Key,
    /// System Key, Extended): campos, recusa e prévia.
    pub(crate) advanced: AdvancedForm,
    /// Grupo SnapKey/MDS: as duas teclas escolhidas e o último envio.
    pub(crate) snapkey: crate::snapkey_page::SnapKeyForm,
    /// Rascunho do combo de 3 teclas (grade do layout + limite visual).
    pub(crate) combo: crate::combo_editor::ComboDraft,
    /// Recusa tipada do combo (1 tecla, repetida, fora da faixa HID).
    pub(crate) combo_error: Option<String>,
    /// Passo 2 do fluxo guiado de desabilitar: o gesto foi pedido e espera a
    /// confirmação. Só limpa o rascunho; o envio continua no Confirmar.
    pub(crate) disable_armed: bool,
    /// O que o último quadro mediu: quanto a página passou da área visível e
    /// onde terminaram os controles do rail e a grade. É o que os testes leem
    /// para provar que nada é cortado sem depender de uma captura.
    pub(crate) layout_fit: LayoutFit,
}

/// Medidas do último quadro da página Teclado, em pontos de tela.
///
/// `page_overflow` é positivo quando o conteúdo passou do fim da área visível —
/// o defeito que empurrava a grade para baixo do rodapé. `rail_bottom` é o fim
/// do último controle do rail e `rail_limit` o fim da área que ele recebeu:
/// enquanto `rail_bottom <= rail_limit`, todo controle está à vista.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LayoutFit {
    pub(crate) page_overflow: f32,
    pub(crate) rail_bottom: f32,
    pub(crate) rail_limit: f32,
    pub(crate) grid_cell: f32,
    pub(crate) grid_rows: usize,
    /// Onde a última linha da grade terminou e onde a área visível acaba.
    pub(crate) grid_bottom: f32,
    pub(crate) page_bottom: f32,
    /// Onde o cartão do editor termina: a grade é dimensionada contra esta
    /// linha, não contra o recorte da página.
    pub(crate) editor_bottom: f32,
    /// Topo e direita da coluna do rail, e a maior borda direita que um filho
    /// dela pintou. `rail_children_right <= rail_right` prova que nada escapa
    /// do recorte da coluna.
    pub(crate) rail_top: f32,
    pub(crate) rail_left: f32,
    pub(crate) rail_right: f32,
    pub(crate) rail_children_right: f32,
    /// Onde a última linha da legenda terminou: tem de ficar acima do fim da
    /// área do rail para as quatro linhas aparecerem inteiras.
    pub(crate) legend_bottom: f32,
}

/// What an undo step restores: the pending edit, not a write.
///
/// The keymap page never mutates the board directly — it keeps a `choice` for the
/// selected slot and a draft copy of the layer. Undo walks that draft, so the
/// operator sees the grid step back before anything is confirmed, and a write is
/// still one explicit confirmation away.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyEdit {
    pub(crate) slot: Option<u8>,
    pub(crate) choice: UsageCode,
    pub(crate) layer: Option<LayerView>,
    /// The multi-key set at the time, so Ctrl+Z also steps a Shift+click or a
    /// rectangle back — the selection is part of the pending edit, not chrome.
    pub(crate) selection: crate::selection::Selection,
}

impl Default for KeyboardPage {
    fn default() -> Self {
        Self {
            editor_tab: EditorTab::Custom,
            custom_sub: CustomSub::ComboKeys,
            layer: None,
            selected_slot: None,
            choice: UsageCode::Transparent,
            keycode_input: String::new(),
            keycode_query: String::new(),
            keycode_category: None,
            keycode_bytes: String::new(),
            keycode_error: None,
            last_write: None,
            sample_loaded: false,
            switch_tint: true,
            switch_choice: None,
            per_key_switch: BTreeMap::new(),
            per_key_switch_name: BTreeMap::new(),
            show_cap_numbers: true,
            custom_layer: CustomLayerRead::default(),
            schemes: crate::keyscheme::KeySchemeStore::empty(
                crate::keyscheme::KeySchemeStore::default_path(),
            ),
            schemes_loaded: false,
            scheme_name: String::new(),
            scheme_playback: royuan_codec::keymap::PlaybackMode::LOOP,
            scheme_macro: 0,
            scheme_target: crate::keyscheme::SchemeTarget::Key(0),
            scheme_error: None,
            switch_catalog: None,
            switch_search: String::new(),
            canvas_zoom: canvas::Zoom::default(),
            canvas_pan: canvas::Pan::default(),
            layout: default_layout_index(),
            history: canvas::History::default(),
            skip_history: false,
            slot_clipboard: None,
            selection: crate::selection::Selection::default(),
            drag: None,
            advanced: AdvancedForm::default(),
            snapkey: crate::snapkey_page::SnapKeyForm::default(),
            combo: crate::combo_editor::ComboDraft::new(),
            combo_error: None,
            disable_armed: false,
            layout_fit: LayoutFit::default(),
        }
    }
}

impl KeyboardPage {
    /// Index of the default layout in [`crate::layouts::LAYOUTS`].
    pub(crate) fn layout(&self) -> &'static crate::layouts::Layout {
        crate::layouts::LAYOUTS
            .get(self.layout)
            .unwrap_or_else(|| crate::layouts::default_layout())
    }

    /// Select one extracted table by index; out-of-range keeps the default.
    pub(crate) fn set_layout(&mut self, index: usize) {
        if index < crate::layouts::LAYOUTS.len() {
            self.layout = index;
            self.canvas_pan.reset();
        }
    }

    /// Assign a declared switch type to one key. Local by design: no codec
    /// call exists for a per-key type, so the map never leaves the draft.
    pub(crate) fn assign_switch(&mut self, slot: u8, kind: SwitchKind, name: Option<String>) {
        self.per_key_switch.insert(slot, kind);
        match name {
            Some(name) => {
                self.per_key_switch_name.insert(slot, name);
            }
            None => {
                self.per_key_switch_name.remove(&slot);
            }
        }
    }

    pub(crate) fn clear_switch(&mut self, slot: u8) {
        self.per_key_switch.remove(&slot);
        self.per_key_switch_name.remove(&slot);
    }

    /// The kind a cap paints: the per-key assignment wins over the global one,
    /// and an unknown kind never paints.
    pub(crate) fn switch_for_slot(
        &self,
        slot: u8,
        global: Option<SwitchKind>,
    ) -> Option<SwitchKind> {
        self.per_key_switch.get(&slot).copied().or(global)
    }

    /// Travel and RT for one cap, straight from a magnetic reading. The
    /// magnetic block uses the same 128-slot order as the keymap, so the slot
    /// is the index and no table is invented.
    pub(crate) fn travel_rt_for(
        &self,
        reading: Option<&crate::magnetic_page::MagneticReading>,
        slot: u8,
    ) -> (Option<f32>, Option<f32>) {
        if !self.show_cap_numbers {
            return (None, None);
        }
        let Some(reading) = reading else {
            return (None, None);
        };
        use royuan_codec::magnetic::MagneticField;
        (
            reading.value(slot as u16, MagneticField::Travel),
            reading.value(slot as u16, MagneticField::RtPress),
        )
    }

    /// The state an undo step restores.
    pub(crate) fn edit_state(&self) -> KeyEdit {
        KeyEdit {
            slot: self.selected_slot,
            choice: self.choice,
            layer: self.layer.clone(),
            selection: self.selection.clone(),
        }
    }

    /// Put `edit` back, without touching the board.
    pub(crate) fn restore_edit(&mut self, edit: KeyEdit) {
        self.selected_slot = edit.slot;
        self.choice = edit.choice;
        self.layer = edit.layer;
        self.selection = edit.selection;
    }

    /// Ctrl+Z: step the pending edit back. Returns what was restored, for the
    /// status line.
    pub(crate) fn undo_edit(&mut self) -> Option<String> {
        let current = self.edit_state();
        let previous = self.history.undo(current)?;
        let slot = previous.slot;
        let label = usage::slot_label(previous.choice.to_slot());
        self.restore_edit(previous);
        self.skip_history = true;
        Some(match slot {
            Some(slot) => t!(
                "keyboard.undo.slot",
                slot = slot,
                label = label
            )
            .into_owned(),
            None => t!("keyboard.undo.none").into_owned(),
        })
    }

    /// Ctrl+Y (or Ctrl+Shift+Z): replay the step that was undone.
    pub(crate) fn redo_edit(&mut self) -> Option<String> {
        let current = self.edit_state();
        let next = self.history.redo(current)?;
        let slot = next.slot;
        let label = usage::slot_label(next.choice.to_slot());
        self.restore_edit(next);
        self.skip_history = true;
        Some(match slot {
            Some(slot) => t!(
                "keyboard.redo.slot",
                slot = slot,
                label = label
            )
            .into_owned(),
            None => t!("keyboard.redo.none").into_owned(),
        })
    }
}

impl GuiApp {
    /// The switch-type catalog of the selected pair, cached per pair.
    pub(crate) fn switch_catalog(&mut self) -> Option<&SwitchCatalog> {
        let board = self.board()?;
        let key = (board.vendor_id, board.product_id);
        let cached = self
            .pages
            .keyboard
            .switch_catalog
            .as_ref()
            .map(|(pair, _)| *pair)
            == Some(key);
        if !cached {
            let catalog = switch_type::catalog_for_pair(key.0, key.1);
            self.pages.keyboard.switch_catalog = Some((key, catalog));
        }
        self.pages
            .keyboard
            .switch_catalog
            .as_ref()
            .and_then(|(_, catalog)| catalog.as_ref())
    }

    /// The kind the grid paints with: only when the toggle is on and either the
    /// record has one single type or the operator picked one of the declared
    /// types. `None` is the neutral cap.
    pub(crate) fn active_switch_kind(&mut self) -> Option<SwitchKind> {
        if !self.pages.keyboard.switch_tint {
            return None;
        }
        let choice = self.pages.keyboard.switch_choice;
        let tint = match self.switch_catalog() {
            Some(catalog) => switch_type::tint_for(catalog, choice),
            None => None,
        };
        tint
    }

    /// Show something in the grid before the operator presses "Ler".
    pub(crate) fn preload_capture(&mut self, profile: u8) {
        if self.pages.keyboard.layer.is_none() {
            let bytes = layout::real_read();
            self.pages.keyboard.layer =
                Some(LayerView::from_bytes(Source::Capture, profile, &bytes));
        }
    }
    pub(crate) fn read_layer(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("device.none_selected").into_owned());
            return;
        };
        if self.is_demo() {
            if self.pages.keyboard.custom_layer.attempted {
                self.pages.keyboard.custom_layer.source = Some(Source::Capture);
            }
            self.enter_demo();
            return;
        }
        if !board.supports_slot_write() {
            let unsupported = if crate::debug::enabled() {
                t!("keyboard.read.unsupported_debug").into_owned()
            } else {
                t!("keyboard.read.unsupported").into_owned()
            };
            self.note(false, unsupported);
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let profile = self.profile;
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_layer(vid, pid, profile).map(|bytes| (profile, bytes));
            let _ = tx.send(Msg::Layer(result));
        });
        if let Err(error) = self.start(t!("keyboard.job.reading_keymap").into_owned(), rx) {
            self.note(false, error);
        }
    }
    /// Move the profile cursor. The old layer belongs to another profile and is
    /// discarded: building a plan with its `before` would mix two layers.
    pub(crate) fn set_profile(&mut self, profile: u8) {
        if self.profile == profile {
            return;
        }
        self.profile = profile;
        self.pages.keyboard.layer = None;
        self.pages.keyboard.selected_slot = None;
        self.pages.keyboard.selection.clear();
        self.pages.keyboard.drag = None;
        self.pages.magnetic.clear();
        self.note(
            true,
            t!(
                "keyboard.profile_selected",
                profile = profile + 1
            )
            .into_owned(),
        );
    }
    pub(crate) fn open_confirm_for_slot(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("device.none_selected").into_owned());
            return;
        };
        let Some(slot) = self.pages.keyboard.selected_slot else {
            self.note(false, t!("keyboard.confirm.select_key_first").into_owned());
            return;
        };
        let Some(layer) = self.pages.keyboard.layer.as_ref() else {
            self.note(false, Refusal::LayerMissing(self.profile).message_localized());
            return;
        };
        if layer.profile != self.profile {
            self.note(
                false,
                Refusal::LayerForOtherProfile {
                    shown: layer.profile,
                    selected: self.profile,
                }
                .message_localized(),
            );
            return;
        }
        if layer.source != Source::Device && !self.dry_run && !self.is_demo() {
            self.note(false, Refusal::LayerNotFromDevice.message_localized());
            return;
        }
        let Some(before_slot) = layer.slots.get(slot as usize) else {
            self.note(false, Refusal::SlotOutOfLayer(slot).message_localized());
            return;
        };
        // The vendor refuses to remap the board's own Fn key
        // (`Fn按键无法修改`). This is that key, so the confirm path stops here
        // with the reason instead of writing a replacement.
        if self.fn_slot() == Some(slot) {
            self.note(
                false,
                t!("keyboard.fn_not_remappable").into_owned(),
            );
            return;
        }
        let before = before_slot.encode();
        let after = self.pages.keyboard.choice.bytes();
        let plan = WritePlan {
            vendor_id: board.vendor_id,
            product_id: board.product_id,
            model: board.model.clone(),
            profile: layer.profile,
            slot,
            before,
            after,
            dry_run: self.dry_run || self.is_demo(),
        };
        if plan.is_noop() {
            self.note(
                true,
                t!("keyboard.slot.already_value", slot = slot).into_owned(),
            );
            return;
        }
        self.confirm = Some(Confirmed::new(
            ConfirmAction::Slot(plan.clone()),
            confirm_view_slot(&plan),
        ));
    }
    pub(crate) fn execute_slot_write(&mut self, plan: WritePlan) {
        if plan.dry_run {
            // A dry-run is answered locally: no thread, no HID, no send.
            let outcome = frame::perform(&mut writeflow::NullIo, &plan);
            let detail = t!(
                "keyboard.slot.frame_built",
                profile = plan.profile + 1,
                slot = plan.slot
            )
            .into_owned();
            self.pages.keyboard.last_write = Some(WriteReport { plan, outcome });
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Keymap,
                0,
                detail,
            ));
            return;
        }
        let board = self.board();
        let layer = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer as &dyn crate::gates::LayerSnapshot);
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Slot {
                layer,
                profile: self.profile,
            },
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Keymap, &refusal);
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result =
                session::write_slot(&for_thread).map(|outcome| (outcome, for_thread.clone()));
            let _ = tx.send(Msg::Written(result));
        });
        if let Err(error) = self.start(t!("keyboard.job.sending_slot").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Keymap,
                error,
            ));
        }
    }
    /// The area under the keyboard: four tabs plus the panel they open, exactly
    /// the shape of the vendor app (keyboard on top, editor below in tabs).
    ///
    /// `share` is the height [`keymap_split`] gave this half of the band. It is
    /// deliberately not `ui.available_height()`: inside the vertical scroll
    /// area that value is infinite, and using it is what pushed the tab strip
    /// and the panel out of the 1440×960 window.
    pub(crate) fn editor_tabs(&mut self, ui: &mut egui::Ui, share: f32) {
        let theme = self.theme;
        let p = theme.palette;
        let labels: Vec<String> = EditorTab::ALL
            .iter()
            .map(|tab| tab.label_localized())
            .collect();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let current = EditorTab::ALL
            .iter()
            .position(|tab| *tab == self.pages.keyboard.editor_tab)
            .unwrap_or(0);
        if let Some(index) = widgets::tab_strip(ui, &theme, &label_refs, current) {
            self.pages.keyboard.editor_tab = EditorTab::ALL[index];
        }
        // The panel hangs from the tab row: flat top, rounded bottom, hairline.
        // It fills exactly the share of the band it was given, so the page ends
        // where the window ends: no clipped panel, no dead gap below it.
        let fill_height = (editor_panel_height(share) - 10.0).max(0.0);
        let inner_height = (fill_height - theme.spacing.md * 2.0).max(210.0);
        // Width comes from the window, not from whatever the content measured
        // last frame: inside the page's scroll area a child can be wider than
        // the visible area, and that is how the right-aligned Confirm used to
        // land outside a 1024-wide window.
        let card_width = ui
            .available_width()
            .min((ui.clip_rect().right() - ui.cursor().left()).max(240.0));
        let inner_width = (card_width - theme.spacing.md * 2.0).max(200.0);
        let content_width = (inner_width - SUB_NAV_WIDTH - 13.0).max(180.0);
        // The card's own bottom edge, in page coordinates: the character grid
        // sizes itself against this, not against the page clip rect, or it draws
        // past the card and pushes the page under the status bar.
        self.pages.keyboard.layout_fit.editor_bottom = ui.cursor().top() + fill_height;
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius {
                nw: 0,
                ne: theme.radius.md,
                sw: theme.radius.md,
                se: theme.radius.md,
            })
            .inner_margin(theme.spacing.md)
            .show(ui, |ui| {
                ui.set_width(inner_width);
                ui.set_min_height(inner_height);
                match self.pages.keyboard.editor_tab {
                    EditorTab::Custom => {
                        // The warnings and the one Confirmar belong to the whole
                        // Custom Keys tab, not to a single sub-page: choosing a
                        // function in "Functions" writes to the same draft.
                        self.custom_header(ui, content_width);
                        ui.add_space(4.0);
                        // The secondary, vertical rail on the left edge of the
                        // card, exactly where the vendor app puts it.
                        ui.horizontal_top(|ui| {
                            self.custom_sub_nav(ui, inner_height - 30.0);
                            let (line, _) = ui.allocate_exact_size(
                                Vec2::new(1.0, (inner_height - 30.0).max(180.0)),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(line, CornerRadius::ZERO, p.border);
                            ui.add_space(theme.spacing.md);
                            ui.vertical(|ui| {
                                ui.set_width(content_width);
                                match self.pages.keyboard.custom_sub {
                                    CustomSub::ComboKeys => self.slot_editor(ui),
                                    CustomSub::KeyScheme => self.key_scheme_page(ui),
                                    CustomSub::Functions => self.functions_page(ui),
                                    CustomSub::DisableKey => self.disable_key_page(ui),
                                }
                            });
                        });
                    }
                    EditorTab::Magnetic => {
                        // The magnetic page owns its state; hand it the frame
                        // and take the state back, like every other page.
                        let mut page = std::mem::take(&mut self.pages.magnetic);
                        let _ = page.ui(ui, self);
                        self.pages.magnetic = page;
                    }
                    EditorTab::Advanced => self.advanced_editor(ui),
                    EditorTab::Other => self.other_editor(ui),
                }
            });
    }
    /// The Custom Keys header, shared by all four sub-pages: the two vendor
    /// warnings on the left and the single Confirmar/Descartar on the right.
    /// Every sub-page edits the same draft, so the write button cannot live
    /// inside only one of them.
    pub(crate) fn custom_header(&mut self, ui: &mut egui::Ui, width: f32) {
        let theme = self.theme;
        let p = theme.palette;
        let slot = self.pages.keyboard.selected_slot;
        let current = slot
            .and_then(|slot| {
                self.pages
                    .keyboard
                    .layer
                    .as_ref()
                    .and_then(|layer| layer.slots.get(slot as usize).copied())
            })
            .unwrap_or(KeySlot::None);
        let before = current.encode();
        let after = self.pages.keyboard.choice.bytes();
        let can_write = slot.is_some() && after != before;
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.label(
                RichText::new(t!("keyboard.header.hint").into_owned())
                .size(theme.type_scale.small)
                .color(p.danger),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let confirm_label = t!("common.confirm").into_owned();
                let confirm_hint = if slot.is_none() {
                    t!("keyboard.confirm.select_first").into_owned()
                } else {
                    t!("keyboard.confirm.already_value").into_owned()
                };
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_write,
                    &confirm_label,
                    &confirm_hint,
                )
                .clicked()
                {
                    self.open_confirm_for_slot();
                }
                ui.add_space(theme.spacing.sm);
                if ui
                    .add_enabled(
                        self.pages
                            .keyboard
                            .layer
                            .as_ref()
                            .map(|layer| layer.dirty())
                            .unwrap_or(false),
                        egui::Button::new(
                            RichText::new(t!("common.discard").into_owned())
                                .size(theme.type_scale.button),
                        ),
                    )
                    .clicked()
                {
                    if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                        layer.slots = layer.original.clone();
                    }
                    self.note(true, t!("keyboard.discard_pending").into_owned());
                }
            });
        });
    }

    /// The four rows of the Custom Keys sub-navigation: a dark column that
    /// belongs to the same family as the sidebar, with a mint bar on the
    /// active row (the vendor app marks it on the left edge, not as a pill).
    pub(crate) fn custom_sub_nav(&mut self, ui: &mut egui::Ui, card_height: f32) {
        let theme = self.theme;
        let p = theme.palette;
        let height = card_height.max(220.0);
        egui::Frame::new()
            .fill(p.sidebar_bg)
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::same(0))
            .show(ui, |ui| {
                ui.set_width(SUB_NAV_WIDTH);
                ui.set_min_height(height);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for sub in CustomSub::ALL {
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(SUB_NAV_WIDTH, 46.0), Sense::click());
                        let active = self.pages.keyboard.custom_sub == sub;
                        if response.hovered() && !active {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::ZERO,
                                Color32::from_white_alpha(16),
                            );
                        }
                        if active {
                            let bar = Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height()));
                            ui.painter().rect_filled(bar, CornerRadius::ZERO, p.accent);
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 18.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            sub.label_localized(),
                            FontId::new(
                                theme.type_scale.small,
                                if active {
                                    FontFamily::Name(theme.fonts.strong.into())
                                } else {
                                    FontFamily::Proportional
                                },
                            ),
                            if active {
                                p.accent
                            } else {
                                Color32::from_white_alpha(210)
                            },
                        );
                        if response.clicked() {
                            self.pages.keyboard.custom_sub = sub;
                        }
                        response.on_hover_text(sub.vendor_label());
                    }
                });
            });
    }
    /// A page for one of the paths this build does not implement: the title,
    /// a one-line lead and an inventory of what is missing, each row marked
    /// "não existe" instead of pretending to be a control.
    #[allow(dead_code)]
    pub(crate) fn honest_page(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        lead: &str,
        rows: &[(&str, &str)],
    ) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(title)
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(lead)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(8.0);
        for (name, why) in rows {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(260.0, 20.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(*name)
                                .size(theme.type_scale.small)
                                .color(p.text)
                                .strong(),
                        );
                    },
                );
                widgets::pill(
                    ui,
                    &theme,
                    &t!("keyboard.honest.not_exists").into_owned(),
                    PillTone::Warn,
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(*why)
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            });
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(t!("keyboard.honest.footer").into_owned())
            .size(theme.type_scale.micro)
            .color(p.text_muted),
        );
    }
    /// Key Scheme: the named scheme library, with the two supplier assignment
    /// rules. A scheme is a saved macro-playback preset; the only write is the
    /// proven single `0x09` slot, so a scheme is applied to one target at a
    /// time instead of overwriting a whole layout.
    pub(crate) fn key_scheme_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        if !self.pages.keyboard.schemes_loaded {
            self.pages.keyboard.schemes_loaded = true;
            match crate::keyscheme::KeySchemeStore::load(
                crate::keyscheme::KeySchemeStore::default_path(),
            ) {
                Ok(store) => self.pages.keyboard.schemes = store,
                Err(error) => self.pages.keyboard.scheme_error = Some(error),
            }
        }
        ui.label(
            RichText::new(t!("keyboard.scheme.title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(if debug {
                t!("keyboard.scheme.intro_debug").into_owned()
            } else {
                t!("keyboard.scheme.intro").into_owned()
            })
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.label(
            RichText::new(t!("keyboard.scheme.maps_note").into_owned())
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("keyboard.scheme.name").into_owned())
                    .small()
                    .color(p.text_muted),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.keyboard.scheme_name)
                    .desired_width(160.0)
                    .hint_text(t!("keyboard.scheme.name_hint").into_owned()),
            );
            let current = match self.pages.keyboard.scheme_playback.wire() {
                0 => "Loop",
                1 => "Auto",
                _ => "Press (touch_repeat)",
            };
            egui::ComboBox::from_id_salt("esquema-playback")
                .selected_text(RichText::new(current).small())
                .width(150.0)
                .show_ui(ui, |ui| {
                    for mode in [
                        royuan_codec::keymap::PlaybackMode::LOOP,
                        royuan_codec::keymap::PlaybackMode::AUTO,
                        royuan_codec::keymap::PlaybackMode::PRESS,
                    ] {
                        let label = match mode.wire() {
                            0 => "Loop",
                            1 => "Auto",
                            _ => "Press / touch_repeat",
                        };
                        ui.selectable_value(&mut self.pages.keyboard.scheme_playback, mode, label);
                    }
                });
            ui.label(RichText::new("macro").small().color(p.text_muted));
            ui.add(
                egui::DragValue::new(&mut self.pages.keyboard.scheme_macro)
                    .range(0..=31)
                    .speed(1),
            );
            if ui.button(t!("keyboard.scheme.new").into_owned()).clicked() {
                match self.pages.keyboard.schemes.create(
                    &self.pages.keyboard.scheme_name,
                    self.pages.keyboard.scheme_playback,
                    self.pages.keyboard.scheme_macro,
                ) {
                    Ok(_) => {
                        self.pages.keyboard.scheme_error = None;
                        self.pages.keyboard.scheme_name.clear();
                    }
                    Err(error) => self.pages.keyboard.scheme_error = Some(error),
                }
            }
            if ui.button(t!("keyboard.scheme.save_library").into_owned()).clicked() {
                match self.pages.keyboard.schemes.save() {
                    Ok(()) => {
                        self.pages.keyboard.scheme_error = None;
                        self.note(true, t!("keyboard.scheme.saved").into_owned());
                    }
                    Err(error) => self.pages.keyboard.scheme_error = Some(error),
                }
            }
        });
        if let Some(error) = &self.pages.keyboard.scheme_error {
            ui.label(RichText::new(error).small().color(p.danger));
        }
        ui.add_space(4.0);

        // Assignment target + the two rules.
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("keyboard.scheme.assign_to").into_owned())
                    .small()
                    .color(p.text_muted),
            );
            let selected = self.pages.keyboard.selected_slot.unwrap_or(0);
            let target = self.pages.keyboard.scheme_target;
            for candidate in [
                crate::keyscheme::SchemeTarget::Key(selected),
                crate::keyscheme::SchemeTarget::Knob,
                crate::keyscheme::SchemeTarget::WheelUp,
                crate::keyscheme::SchemeTarget::WheelDown,
            ] {
                let label = match candidate {
                    crate::keyscheme::SchemeTarget::Key(_) => {
                        t!("keyboard.key_at", slot = selected).into_owned()
                    }
                    other => other.label(),
                };
                if ui
                    .selectable_label(target == candidate, RichText::new(label).small())
                    .clicked()
                {
                    self.pages.keyboard.scheme_target = candidate;
                }
            }
        });
        ui.add_space(4.0);

        let schemes = self.pages.keyboard.schemes.schemes().to_vec();
        if schemes.is_empty() {
            ui.label(
                RichText::new(t!("keyboard.scheme.none_saved").into_owned())
                    .small()
                    .color(p.text_muted),
            );
        }
        for (index, scheme) in schemes.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{} · {}", scheme.name, scheme.playback.label()))
                        .small()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!("macro {}", scheme.macro_index))
                        .small()
                        .monospace()
                        .color(p.text_muted),
                );
                if ui.small_button(t!("keyboard.scheme.apply").into_owned()).clicked() {
                    let target = self.pages.keyboard.scheme_target;
                    match crate::keyscheme::assign_rule(target, scheme.playback) {
                        Err(error) => self.pages.keyboard.scheme_error = Some(error),
                        Ok(()) => match (target, scheme.slot()) {
                            (crate::keyscheme::SchemeTarget::Key(slot), Ok(bytes)) => {
                                self.pages.keyboard.choice = UsageCode::Advanced(bytes);
                                self.pages.keyboard.selected_slot = Some(slot);
                                self.pages.keyboard.scheme_error = None;
                                let applied = if crate::debug::enabled() {
                                    t!(
                                        "keyboard.scheme.applied_debug",
                                        name = scheme.name,
                                        slot = slot
                                    )
                                    .into_owned()
                                } else {
                                    t!(
                                        "keyboard.scheme.applied",
                                        name = scheme.name,
                                        slot = slot
                                    )
                                    .into_owned()
                                };
                                self.note(true, applied);
                            }
                            (_, Err(error)) => self.pages.keyboard.scheme_error = Some(error),
                            _ => {
                                self.pages.keyboard.scheme_error = Some(
                                    if crate::debug::enabled() {
                                        t!("keyboard.scheme.knob_wheel_debug").into_owned()
                                    } else {
                                        t!("keyboard.scheme.knob_wheel").into_owned()
                                    },
                                );
                            }
                        },
                    }
                }
                if ui.small_button(t!("keyboard.scheme.delete").into_owned()).clicked() {
                    self.pages.keyboard.schemes.remove(index);
                }
            });
        }
        ui.add_space(6.0);
        if crate::debug::enabled() {
            ui.label(
                RichText::new(t!("keyboard.scheme.vendor_rules_debug").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
    }
    /// One assignable function row: the label the operator reads and the value
    /// the proven slot write carries. Nothing here is a new frame — every
    /// `code` is a usage/keycode the single-slot path already writes.
    pub(crate) fn assignable_functions() -> Vec<(String, String, UsageCode)> {
        let mut out: Vec<(String, String, UsageCode)> = Vec::new();
        for option in usage::CATALOG {
            if matches!(option.group, "Mídia" | "Navegador" | "Aplicativos") {
                out.push((
                    usage::group_localized(option.group),
                    usage::label_localized(option.label),
                    option.code,
                ));
            }
        }
        for keycode in royuan_codec::keycodes::KEYCODES.iter() {
            if keycode.category == royuan_codec::keycodes::Category::System {
                out.push((
                    usage::group_localized("Sistema"),
                    keycode.name.to_string(),
                    UsageCode::Keycode(keycode),
                ));
            }
        }
        for switch in keycode_picker::ProfileSwitch::ALL {
            if let Some(code) = switch.choice() {
                out.push((
                    t!("keyboard.functions.group_profile").into_owned(),
                    switch.label_localized(),
                    code,
                ));
            }
        }
        if let Some(code) = keycode_picker::fn_choice() {
            out.push((
                t!("keyboard.functions.group_layer").into_owned(),
                t!("keyboard.functions.fn_key_name").into_owned(),
                code,
            ));
        }
        out
    }

    /// Functions: the vendor's list of special actions (media, browser, power,
    /// profile, Fn) as a navigable list. Picking a row puts that value on the
    /// selected key's draft; the Confirmar is still the only write.
    pub(crate) fn functions_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(t!("keyboard.sub.functions").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.add_space(2.0);
        let slot = self.pages.keyboard.selected_slot;
        ui.label(
            RichText::new(match slot {
                Some(slot) => t!(
                    "keyboard.functions.intro_slot",
                    slot = slot
                )
                .into_owned(),
                None => t!("keyboard.functions.intro_none").into_owned(),
            })
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(6.0);

        let entries = Self::assignable_functions();
        let mut picked: Option<UsageCode> = None;
        let mut current_group = String::new();
        egui::ScrollArea::vertical()
            .id_salt("lista-funcoes")
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (group, name, code) in &entries {
                    if *group != current_group {
                        current_group.clone_from(group);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(group.as_str())
                                .size(theme.type_scale.small)
                                .color(p.text_muted)
                                .strong(),
                        );
                    }
                    let selected = self.pages.keyboard.choice == *code;
                    ui.horizontal(|ui| {
                        let response = ui.selectable_label(
                            selected,
                            RichText::new(name.as_str()).size(theme.type_scale.small),
                        );
                        if response.clicked() {
                            picked = Some(*code);
                        }
                        if crate::debug::enabled() {
                            ui.label(
                                RichText::new(frame::hex(&code.bytes()))
                                    .monospace()
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                            );
                        }
                    });
                }
            });
        if let Some(code) = picked {
            self.pages.keyboard.choice = code;
            self.note(
                true,
                t!(
                    "keyboard.functions.picked",
                    label = usage::slot_label(code.to_slot()),
                    suffix = match slot {
                        Some(slot) => t!(
                            "keyboard.functions.picked_suffix",
                            slot = slot
                        )
                        .into_owned(),
                        None => String::new(),
                    }
                )
                .into_owned(),
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(t!("keyboard.functions.fn_macro_note").into_owned())
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
    }

    /// Disable Key: the vendor's own sub-page. It is the guided flow that used
    /// to hide in an accordion, on its own row and reused whole: three steps,
    /// the exact scope, the item disabled now, and the armed confirmation.
    pub(crate) fn disable_key_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(t!("keyboard.sub.disable_key").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        )
        .on_hover_text("Disable Key");
        ui.add_space(2.0);
        ui.label(
            RichText::new(t!("keyboard.disable.intro").into_owned())
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(6.0);

        let slot = self.pages.keyboard.selected_slot;
        let selected_slots: Vec<u8> = self.pages.keyboard.selection.slots().collect();
        let scope: Vec<u8> = if selected_slots.is_empty() {
            slot.into_iter().collect()
        } else {
            selected_slots
        };
        let mut arm = false;
        let mut confirm = false;
        let mut cancel = false;
        for step in &disable_steps_localized() {
            ui.label(
                RichText::new(step)
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add_space(2.0);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(clear_scope_line(&scope))
                .size(theme.type_scale.small)
                .color(p.text),
        );
        ui.label(
            RichText::new(disabled_item_line(self.pages.keyboard.layer.as_ref()))
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(6.0);
        if self.pages.keyboard.disable_armed {
            ui.label(
                RichText::new(
                    t!(
                        "keyboard.disable.confirm_question",
                        count = scope.len()
                    )
                    .into_owned(),
                )
                .size(theme.type_scale.small)
                .color(p.danger),
            );
            ui.horizontal(|ui| {
                if ui.button(t!("keyboard.disable.confirm_clean").into_owned()).clicked() {
                    confirm = true;
                }
                if ui.button(t!("common.cancel").into_owned()).clicked() {
                    cancel = true;
                }
            });
        } else {
            let can_arm = !scope.is_empty() && self.pages.keyboard.layer.is_some();
            if ui
                .add_enabled(can_arm, egui::Button::new(t!("keyboard.action.clear").into_owned()))
                .on_disabled_hover_text(t!("keyboard.disable.need_selection").into_owned())
                .clicked()
            {
                arm = true;
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(t!("keyboard.disable.footer").into_owned())
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
        if arm {
            self.pages.keyboard.disable_armed = true;
        }
        if cancel {
            self.pages.keyboard.disable_armed = false;
            self.note(true, t!("keyboard.disable.cancelled_note").into_owned());
        }
        if confirm {
            self.pages.keyboard.disable_armed = false;
            if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                let mut clipboard = self.pages.keyboard.slot_clipboard;
                let effect =
                    apply_slot_action_many(layer, &scope, SlotAction::Clear, &mut clipboard);
                self.pages.keyboard.slot_clipboard = clipboard;
                match effect {
                    SlotEffect::Changed(text) => self.note(true, text),
                    SlotEffect::Nothing(text) => self.note(false, text),
                    SlotEffect::Copied(slot) => {
                        self.note(true, t!("keyboard.slot.copied_short", slot = slot).into_owned())
                    }
                    SlotEffect::Select(slot) => self.select_slot(slot),
                }
            }
        }
    }
    /// The remap editor in the vendor app's shape: instructions on top, the
    /// wide Basic Characters grid below, a compact slot bar between them, and
    /// Confirm at the top-right corner of the content area.
    pub(crate) fn slot_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let slot = self.pages.keyboard.selected_slot;
        let (current, geo) = match (slot, self.pages.keyboard.layer.as_ref()) {
            (Some(slot), Some(layer)) => (
                layer.slots[slot as usize],
                layout::key_for_slot(slot).copied(),
            ),
            _ => (KeySlot::None, None),
        };
        let before = current.encode();

        // ------------------------------------- compact slot bar above the grid
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let selection_len = self.pages.keyboard.selection.len();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let title = match slot {
                        Some(slot) if selection_len > 1 => t!(
                            "keyboard.slot.title_group",
                            count = selection_len,
                            slot = slot,
                            suffix = geo
                                .map(|g| {
                                    t!(
                                        "keyboard.slot.title_suffix_paren",
                                        name = g.name
                                    )
                                    .into_owned()
                                })
                                .unwrap_or_default()
                        )
                        .into_owned(),
                        Some(slot) => t!(
                            "keyboard.slot.title_one",
                            slot = slot,
                            suffix = geo
                                .map(|g| {
                                    t!(
                                        "keyboard.slot.title_suffix_geo",
                                        name = g.name
                                    )
                                    .into_owned()
                                })
                                .unwrap_or_default()
                        )
                        .into_owned(),
                        None => t!("keyboard.slot.title_none").into_owned(),
                    };
                    ui.label(
                        RichText::new(title)
                            .size(theme.type_scale.body)
                            .color(p.text)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(if crate::debug::enabled() {
                            t!(
                                "keyboard.slot.current_debug",
                                label = usage::slot_label(current),
                                hex = frame::hex(&before)
                            )
                            .into_owned()
                        } else {
                            t!(
                                "keyboard.slot.current",
                                label = usage::slot_label(current)
                            )
                            .into_owned()
                        })
                        .monospace()
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(t!("keyboard.slot.new_key").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    egui::ComboBox::from_id_salt("catalogo")
                        .selected_text(
                            RichText::new(if crate::debug::enabled() {
                                self.pages.keyboard.choice.full()
                            } else {
                                self.pages.keyboard.choice.short()
                            })
                            .size(theme.type_scale.small),
                        )
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for group in usage::groups() {
                                ui.label(
                                    RichText::new(usage::group_localized(group))
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                                for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                                    ui.selectable_value(
                                        &mut self.pages.keyboard.choice,
                                        option.code,
                                        usage::label_localized(option.label),
                                    );
                                }
                                ui.separator();
                            }
                        });
                    ui.separator();
                    ui.label(
                        RichText::new(t!("keyboard.slot.keycode_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.pages.keyboard.keycode_input)
                            .hint_text(t!("keyboard.slot.keycode_hint").into_owned())
                            .desired_width(74.0),
                    );
                    if response.changed() {
                        if let Some(code) = parse_keycode(&self.pages.keyboard.keycode_input) {
                            self.pages.keyboard.choice = code;
                        }
                    }
                    // Enter confirms the slot exactly like the Confirmar button;
                    // Escape throws the typed value away and restores what the
                    // slot holds. Both are the vendor's inline-edit keys
                    // (`8c1f1a77.js:1 → onKeyDown Enter/Escape`).
                    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    match inline_key(response.lost_focus(), response.has_focus(), enter, escape) {
                        Some(InlineKey::Confirm) => {
                            self.note(true, t!("keyboard.slot.enter_note").into_owned());
                            self.open_confirm_for_slot();
                        }
                        Some(InlineKey::Cancel) => {
                            self.pages.keyboard.keycode_input.clear();
                            self.pages.keyboard.keycode_error = None;
                            if let Some(slot) = slot {
                                self.bind_cursor_to(slot);
                            } else {
                                self.pages.keyboard.choice = UsageCode::Transparent;
                            }
                            response.surrender_focus();
                            self.note(
                                true,
                                t!("keyboard.slot.escape_note").into_owned(),
                            );
                        }
                        None => {}
                    }
                    ui.add_space(8.0);
                    // Com N teclas selecionadas, a nova tecla vale para o
                    // grupo inteiro; continua sendo rascunho.
                    if selection_len > 1
                        && ui
                            .button(
                                t!(
                                    "keyboard.selection.apply_to_counted",
                                    count = selection_len
                                )
                                .into_owned(),
                            )
                            .on_hover_text(
                                t!("keyboard.selection.apply_hover").into_owned(),
                            )
                            .clicked()
                    {
                        self.apply_choice_to_selection();
                    }
                    ui.add_space(8.0);
                    // Menu do slot: as mesmas ações do clique direito na tecla,
                    // sempre disponíveis na barra do editor.
                    let mut picked: Option<SlotAction> = None;
                    let mut select_all = false;
                    let mut clear_selection = false;
                    let clipboard = self.pages.keyboard.slot_clipboard;
                    ui.menu_button("⋯", |ui| {
                        ui.label(
                            RichText::new(match slot {
                                Some(slot) if selection_len > 1 => t!(
                                    "keyboard.slot.menu_group",
                                    count = selection_len,
                                    slot = slot
                                )
                                .into_owned(),
                                Some(slot) => t!(
                                    "keyboard.slot.menu_one",
                                    slot = slot
                                )
                                .into_owned(),
                                None => t!("keyboard.slot.none_selected").into_owned(),
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        ui.separator();
                        for action in SlotAction::ALL {
                            let enabled =
                                action.enabled(self.pages.keyboard.layer.as_ref(), slot, clipboard);
                            let response = ui
                                .add_enabled(enabled, egui::Button::new(action.label_localized()))
                                .on_hover_text(action.hint_localized());
                            if response.clicked() {
                                picked = Some(action);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button(t!("keyboard.selection.select_all").into_owned()).clicked() {
                            select_all = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                !self.pages.keyboard.selection.is_empty(),
                                egui::Button::new(t!("keyboard.selection.cancel").into_owned()),
                            )
                            .clicked()
                        {
                            clear_selection = true;
                            ui.close_menu();
                        }
                    })
                    .response
                    .on_hover_text(t!("keyboard.slot.menu_hover").into_owned());
                    if let Some(action) = picked {
                        let mut slots: Vec<u8> = self.pages.keyboard.selection.slots().collect();
                        if slots.is_empty() {
                            slots.extend(slot);
                        }
                        if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                            let mut clipboard = self.pages.keyboard.slot_clipboard;
                            let effect = apply_slot_action_many(layer, &slots, action, &mut clipboard);
                            self.pages.keyboard.slot_clipboard = clipboard;
                            match effect {
                                SlotEffect::Changed(text) => self.note(true, text),
                                SlotEffect::Copied(slot) => self.note(
                                    true,
                                    t!("keyboard.slot.copied_choose", slot = slot).into_owned(),
                                ),
                                SlotEffect::Select(slot) => self.select_slot(slot),
                                SlotEffect::Nothing(text) => self.note(false, text),
                            }
                        }
                    }
                    if select_all {
                        let count = self.select_all_slots();
                        self.note(
                            true,
                            t!(
                                "keyboard.selection.selected_count_note",
                                count = count
                            )
                            .into_owned(),
                        );
                    }
                    if clear_selection {
                        self.clear_selection();
                        self.note(true, t!("keyboard.selection.cancelled_note").into_owned());
                    }
                });

                if UsageCode::from_slot(current).is_none() && slot.is_some() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t!("keyboard.slot.unsupported_note").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                }
            });
        ui.add_space(10.0);

        // ------------------------------------------- keycodes de firmware
        // Supplier catalogue with raw 4-byte codes: diagnostic only.
        if crate::debug::enabled() {
            let kb = &mut self.pages.keyboard;
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Keycodes de firmware ({} entradas do fornecedor)",
                    keycode_picker::CATALOG_LEN
                ))
                .size(theme.type_scale.body),
            )
            .id_salt("keycodes-firmware")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "as 126 entradas de royuan_codec::keycodes — as mesmas que o firmware \
                         grava para luz, perfil, troca de dispositivo, mouse e OLED. O catálogo \
                         básico acima continua sendo HID/consumer.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("categoria")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.selectable_value(&mut kb.keycode_category, None, "todas");
                    for category in keycode_picker::CATEGORIES {
                        ui.selectable_value(
                            &mut kb.keycode_category,
                            Some(category),
                            keycode_picker::category_label(category),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("buscar")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut kb.keycode_query)
                            .hint_text("volume, bluetooth, fn, mouse left")
                            .desired_width(260.0),
                    );
                });
                let matches = keycode_picker::search(&kb.keycode_query, kb.keycode_category);
                ui.label(
                    RichText::new(format!(
                        "{} de {} entradas",
                        matches.len(),
                        keycode_picker::CATALOG_LEN
                    ))
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                let range = kb
                    .keycode_category
                    .map(keycode_picker::category_range)
                    .unwrap_or("todas as categorias; a faixa do código escolhido aparece abaixo");
                ui.label(
                    RichText::new(range)
                        .monospace()
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                );
                let mut picked: Option<UsageCode> = None;
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for &keycode in matches.iter().take(80) {
                            let text = format!(
                                "{}  ·  {:02x} {:02x} {:02x} {:02x}",
                                keycode.name,
                                keycode.bytes[0],
                                keycode.bytes[1],
                                keycode.bytes[2],
                                keycode.bytes[3]
                            );
                            let selected = matches!(
                                kb.choice,
                                UsageCode::Keycode(chosen) if chosen == keycode
                            );
                            if ui
                                .selectable_label(
                                    selected,
                                    RichText::new(text).size(theme.type_scale.small),
                                )
                                .clicked()
                            {
                                picked = Some(UsageCode::Keycode(keycode));
                            }
                        }
                        if matches.len() > 80 {
                            ui.label(
                                RichText::new(format!(
                                    "… e mais {} entradas; refine a busca",
                                    matches.len() - 80
                                ))
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                            );
                        }
                    });
                if let Some(choice) = picked {
                    kb.choice = choice;
                    kb.keycode_error = None;
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("código 4 bytes")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut kb.keycode_bytes)
                            .hint_text("0a 01 00 00")
                            .desired_width(130.0),
                    );
                    if ui.button("Usar código").clicked() {
                        match keycode_picker::parse_hex_bytes(&kb.keycode_bytes) {
                            None => {
                                kb.keycode_error = Some(
                                    "código em hexa de 4 bytes, ex.: \"0a 01 00 00\"".to_string(),
                                )
                            }
                            Some(bytes) => match keycode_picker::pick_bytes(bytes) {
                                Ok(keycode_picker::Picked::Named(keycode)) => {
                                    kb.choice = UsageCode::Keycode(keycode);
                                    kb.keycode_error = None;
                                }
                                Ok(keycode_picker::Picked::Plain(slot)) => {
                                    match UsageCode::from_slot(slot) {
                                        Some(code) => {
                                            kb.choice = code;
                                            kb.keycode_error = None;
                                        }
                                        None => {
                                            kb.keycode_error = Some(
                                                "bytes válidos, mas sem nome no catálogo: o \
                                                 editor não representa este slot"
                                                    .to_string(),
                                            )
                                        }
                                    }
                                }
                                Err(error) => kb.keycode_error = Some(error.to_string()),
                            },
                        }
                    }
                });
                if let Some(error) = &kb.keycode_error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if let UsageCode::Keycode(keycode) = kb.choice {
                    if let Some(category) = keycode_picker::category_of_tag(keycode.tag()) {
                        ui.label(
                            RichText::new(format!(
                                "faixa de {}: {}",
                                keycode_picker::category_label(category),
                                keycode_picker::category_range(category)
                            ))
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                    }
                }
                ui.label(
                    RichText::new(
                        "escolher um keycode troca só o rascunho desta tecla; a gravação \
                         continua sendo uma confirmação (um frame, releitura comparada).",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
            });
        }
        ui.add_space(10.0);

        // ------------------------------------------- Combo key (até 3 chars)
        {
            let kb = &mut self.pages.keyboard;
            egui::Frame::new()
                .fill(p.surface_sunken)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(theme.radius.md())
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Combo key")
                                .size(theme.type_scale.small)
                                .color(p.text_muted)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(t!("keyboard.combo.count_of_3", count = kb.combo.len()).into_owned())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.separator();
                        let mut remove: Option<u8> = None;
                        for key in kb.combo.keys() {
                            let name = usage::slot_label(KeySlot::Hid { usage: *key });
                            if ui
                                .button(format!("{name}  ✕"))
                                .on_hover_text(t!("keyboard.combo.remove_hover").into_owned())
                                .clicked()
                            {
                                remove = Some(*key);
                            }
                        }
                        if let Some(usage) = remove {
                            kb.combo.remove(usage);
                        }
                        if ui
                            .add_enabled(!kb.combo.is_empty(), egui::Button::new(t!("keyboard.combo.clear").into_owned()))
                            .clicked()
                        {
                            kb.combo.clear();
                        }
                        match kb.combo.choice() {
                            Ok(choice) => {
                                let label = match &choice {
                                    crate::combo_editor::ComboChoice::Single(usage) => {
                                        usage::slot_label(KeySlot::Hid { usage: *usage })
                                    }
                                    crate::combo_editor::ComboChoice::Combo(combo) => {
                                        let names: Vec<String> = combo
                                            .keys()
                                            .iter()
                                            .map(|usage| {
                                                usage::slot_label(KeySlot::Hid { usage: *usage })
                                            })
                                            .collect();
                                        format!("combo {}", names.join(" + "))
                                    }
                                };
                                ui.label(
                                    RichText::new(label)
                                        .size(theme.type_scale.small)
                                        .color(p.accent_text),
                                );
                                let button = if matches!(
                                    choice,
                                    crate::combo_editor::ComboChoice::Single(_)
                                ) {
                                    t!("keyboard.combo.use_single").into_owned()
                                } else {
                                    t!("keyboard.combo.use_combo").into_owned()
                                };
                                if ui.button(button).clicked() {
                                    kb.choice = match choice {
                                        crate::combo_editor::ComboChoice::Single(usage) => {
                                            UsageCode::Hid(usage)
                                        }
                                        crate::combo_editor::ComboChoice::Combo(combo) => {
                                            UsageCode::combo(combo)
                                        }
                                    };
                                    kb.combo_error = None;
                                }
                            }
                            Err(refusal) => {
                                if kb.combo.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            t!("keyboard.combo.choose_hint").into_owned(),
                                        )
                                        .size(theme.type_scale.small)
                                        .color(p.text_faint),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(
                                            t!(
                                                "keyboard.combo.refused",
                                                reason = combo_refusal_text(
                                                    &refusal.to_string(),
                                                    crate::debug::enabled()
                                                )
                                            )
                                            .into_owned(),
                                        )
                                        .size(theme.type_scale.small)
                                        .color(p.warn),
                                    );
                                }
                            }
                        }
                        if let Some(error) = &kb.combo_error {
                            ui.label(
                                RichText::new(combo_refusal_text(error, crate::debug::enabled()))
                                    .size(theme.type_scale.small)
                                    .color(p.danger),
                            );
                        }
                    });
                });
        }
        ui.add_space(4.0);

        // ------------------------------------------------ wide Basic Characters
        // One line for the caption: the grid below it is the tallest thing in
        // the card, and a second caption line was a row of caps the window did
        // not have. The hint stays, inline, in the muted ink.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(t!("keyboard.chars.basic_title").into_owned())
                    .size(theme.type_scale.body)
                    .color(p.text)
                    .strong(),
            );
            ui.label(
                RichText::new(t!("keyboard.chars.basic_hint").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted),
            );
        });
        ui.add_space(2.0);
        // The grid takes exactly the room the card has left: six columns and
        // every row visible, cells shrunk just enough to fit instead of a
        // seventh-of-a-row hanging under the status bar.
        let columns = grid_columns(ui.available_width());
        let rows = basic_char_rows(columns);
        let card_bottom = self
            .pages
            .keyboard
            .layout_fit
            .editor_bottom
            .min(ui.clip_rect().bottom());
        let budget = (card_bottom - ui.cursor().top() - CHAR_GRID_FOOTER).max(0.0);
        let cell = basic_cell_height(budget, rows, 3.0);
        self.pages.keyboard.layout_fit.grid_rows = rows;
        self.pages.keyboard.layout_fit.grid_cell = cell;
        let options: Vec<&usage::UsageOption> = ["Letras", "Dígitos", "Símbolos"]
            .iter()
            .flat_map(|group| usage::CATALOG.iter().filter(move |o| &o.group == group))
            .collect();
        let mut pick: Option<u8> = None;
        // Rows laid out by hand instead of `Grid`: a `Grid` pads the row it
        // ends on, which was exactly the extra 24 px that put the last row
        // under the status bar. Here the height is `rows × cell + spacing`, and
        // the row spacing is set here so the theme's 12 px gap cannot creep in.
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
        for row in options.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                for option in row {
                    let usage = match option.code {
                        UsageCode::Hid(usage) => Some(usage),
                        _ => None,
                    };
                    let in_combo = usage
                        .map(|usage| self.pages.keyboard.combo.contains(usage))
                        .unwrap_or(false);
                    let (label, hover) = grid_cap_text(option.label);
                    if widgets::keycap_dual_sized(
                        ui,
                        &theme,
                        label,
                        grid_shift(option.label),
                        in_combo,
                        cell,
                    )
                    .on_hover_text(hover)
                    .clicked()
                    {
                        pick = usage;
                    }
                }
            });
        }
        if let Some(usage) = pick {
            let kb = &mut self.pages.keyboard;
            if kb.combo.contains(usage) {
                kb.combo.remove(usage);
            } else {
                match kb.combo.push(usage) {
                    Ok(()) => kb.combo_error = None,
                    Err(error) => kb.combo_error = Some(error.to_string()),
                }
            }
        }
        self.pages.keyboard.layout_fit.grid_bottom = ui.cursor().top();
        ui.add_space(10.0);
        // ------------------------------------------- extended characters
        // The vendor's second panel (`拓展字符` / Extended Characters,
        // ff33264d.js): navigation, modifiers, arrows, F1–F24 and the numpad.
        // It is the same catalog, grouped, not a list of invented characters.
        egui::CollapsingHeader::new(
            RichText::new(t!("keyboard.chars.extended_title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        )
        .id_salt("caracteres-estendidos")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                RichText::new(t!("keyboard.chars.extended_hint").into_owned())
                .size(theme.type_scale.small)
                .color(p.text_muted),
            );
            ui.add_space(6.0);
            let columns = grid_columns(ui.available_width());
            egui::Grid::new("grade-caracteres-estendidos")
                .num_columns(columns)
                .spacing(Vec2::new(4.0, 4.0))
                .show(ui, |ui| {
                    let mut column = 0;
                    for group in usage::EXTENDED_GROUPS {
                        for option in usage::extended_options().filter(|o| o.group == group) {
                            let option_text = usage::label_localized(option.label);
                            if widgets::keycap(
                                ui,
                                &theme,
                                &option_text,
                                self.pages.keyboard.choice == option.code,
                            )
                            .clicked()
                            {
                                self.pages.keyboard.choice = option.code;
                            }
                            column += 1;
                            if column == columns {
                                ui.end_row();
                                column = 0;
                            }
                        }
                    }
                    if column != 0 {
                        ui.end_row();
                    }
                });
        });
    }
    /// The advanced-key form: DKS, MT, TGL, Fn Lock, Restore Key, System Key and
    /// Extended, all of them the firmware's parameterised keycodes. Choosing
    /// one only fills the draft; the Confirmar still decides the write.
    pub(crate) fn advanced_key_form(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let slot = self.pages.keyboard.selected_slot;
        let profile = self.profile;
        let frame_slot = slot.unwrap_or(0);
        let kb = &mut self.pages.keyboard;
        ui.label(
            RichText::new(if crate::debug::enabled() {
                t!("keyboard.advanced.intro_debug").into_owned()
            } else {
                t!("keyboard.advanced.intro").into_owned()
            })
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        let kind = kb.advanced.kind;
        ui.horizontal_wrapped(|ui| {
            for option in AdvancedKind::ALL {
                ui.selectable_value(&mut kb.advanced.kind, option, advanced_kind_label(option))
                    .on_hover_text(option.label_localized());
            }
        });
        let hint = kb.advanced.kind.target_hint_localized();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if kind.needs_layer() {
                ui.label(
                    RichText::new(t!("editor.advanced.layer_label").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add(
                    egui::DragValue::new(&mut kb.advanced.layer)
                        .range(0..=3)
                        .speed(1),
                );
            }
            if kind.needs_target() {
                ui.label(
                    RichText::new(t!("editor.advanced.target_label").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut kb.advanced.target)
                        .hint_text(hint)
                        .desired_width(180.0),
                );
            }
            if kind.needs_time() {
                ui.label(
                    RichText::new(t!("editor.advanced.time_label").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add(
                    egui::DragValue::new(&mut kb.advanced.time_ms)
                        .range(10..=1000)
                        .speed(10),
                );
            }
        });
        match kb.advanced.bytes() {
            Ok(bytes) => {
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(format!(
                            "4 bytes  {:02x} {:02x} {:02x} {:02x}",
                            bytes[0], bytes[1], bytes[2], bytes[3]
                        ))
                        .monospace()
                        .size(theme.type_scale.small)
                        .color(p.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "frame  {}",
                            frame::hex(&frame::slot_frame(profile, frame_slot, bytes, true))
                        ))
                        .monospace()
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
                if slot.is_none() {
                    ui.label(
                        RichText::new(t!("keyboard.advanced.no_slot_preview").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                }
            }
            Err(error) => {
                ui.label(
                    RichText::new(error.to_string())
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
            }
        }
        ui.horizontal(|ui| {
            let can_use = slot.is_some();
            if ui
                .add_enabled(
                    can_use,
                    egui::Button::new(
                        RichText::new(t!("keyboard.advanced.use_button").into_owned()).size(theme.type_scale.button),
                    ),
                )
                .on_hover_text(t!("keyboard.advanced.use_hover").into_owned())
                .clicked()
            {
                if let Ok(bytes) = kb.advanced.accept() {
                    kb.choice = UsageCode::Advanced(bytes);
                    kb.keycode_error = None;
                }
            }
            if let Some(error) = &kb.advanced.error {
                ui.label(
                    RichText::new(error)
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
            }
        });
    }

    /// The advanced tab: the parameterised key types first — the feature the
    /// vendor's "Advanced Key Settings" is about — then the keys the block does
    /// not draw and the matrix. SnapKey/MDS is not in the vendor bundle at all,
    /// so it only appears in the diagnostic layer, at the bottom.
    pub(crate) fn advanced_editor(&mut self, ui: &mut egui::Ui) {
        self.advanced_key_form(ui);
        ui.add_space(14.0);
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(t!("keyboard.outside.title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(t!("keyboard.outside.hint").into_owned())
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(6.0);
        self.media_cluster(ui);
        ui.add_space(10.0);
        ui.label(
            RichText::new(t!("keyboard.matrix.title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(
                t!(
                    "keyboard.matrix.hint",
                    count = layout::unmapped_slots().len()
                )
                .into_owned(),
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        self.matrix_strip(ui);
        // SnapKey/MDS belongs to the diagnostic layer only: the vendor bundle
        // does not contain either name, so it is never in the clean screen.
        if crate::debug::enabled() {
            ui.add_space(14.0);
            ui.label(
                RichText::new("Diagnóstico · SnapKey / MDS")
                    .font(FontId::new(
                        theme.type_scale.heading,
                        FontFamily::Name(theme.fonts.strong.into()),
                    ))
                    .color(p.text_muted),
            );
            ui.label(
                RichText::new(
                    "grupo de duas teclas: nenhuma ocorrência no bundle do fornecedor; \
                     painel de diagnóstico, não um ajuste da tela",
                )
                .size(theme.type_scale.small)
                .color(p.text_faint),
            );
            ui.add_space(4.0);
            self.snapkey_editor(ui);
        }
    }
    /// The session read-out: what the last write did and where the grid came
    /// from. This is the same report the old right-hand panel ended with.
    pub(crate) fn other_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (source, profile) = match &self.pages.keyboard.layer {
            Some(layer) => (
                match layer.source {
                    Source::Device => t!("keyboard.other.source_device").into_owned(),
                    Source::Capture => {
                        if self.debug {
                            t!("keyboard.other.source_capture_debug").into_owned()
                        } else {
                            t!("keyboard.other.source_example").into_owned()
                        }
                    }
                },
                profile_label(Some(layer.profile)),
            ),
            None => (
                t!("keyboard.other.source_none").into_owned(),
                profile_label(None),
            ),
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ui.label(
                    RichText::new(t!("keyboard.other.grid_origin").into_owned())
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.add_space(4.0);
                for (key, value) in [
                    (t!("keyboard.other.source_label").into_owned(), source.clone()),
                    (t!("keyboard.profile").into_owned(), profile.clone()),
                    (
                        t!("keyboard.other.pending_changes").into_owned(),
                        if self
                            .pages
                            .keyboard
                            .layer
                            .as_ref()
                            .map(|l| l.dirty())
                            .unwrap_or(false)
                        {
                            t!("keyboard.other.yes").into_owned()
                        } else {
                            t!("keyboard.other.no").into_owned()
                        },
                    ),
                    ("dry-run".to_string(), sim(self.dry_run).to_string()),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(key.as_str())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(value)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                    });
                }
            });
            ui.add_space(theme.spacing.lg);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(t!("keyboard.other.last_write_title").into_owned())
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.add_space(4.0);
                self.write_report_ui(ui);
            });
        });
    }
    pub(crate) fn write_report_ui(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(report) = self.pages.keyboard.last_write.clone() else {
            ui.label(
                RichText::new(t!("keyboard.write.none").into_owned())
                    .small()
                    .color(p.text_muted),
            );
            return;
        };
        let plan = &report.plan;
        ui.label(
            RichText::new(t!("keyboard.write.last_label").into_owned())
                .small()
                .color(p.text_muted),
        );
        ui.label(
            RichText::new(
                t!(
                    "keyboard.write.slot_line",
                    slot = plan.slot,
                    profile = plan.profile + 1,
                    model = plan.model
                )
                .into_owned(),
            )
            .small(),
        );
        let read_line = match &report.outcome.verdict {
            Verdict::Simulated => t!("keyboard.write.read_dry").into_owned(),
            _ => t!(
                "keyboard.write.read_prefix",
                hex = report
                    .outcome
                    .read_back
                    .map(|value| frame::hex(&value))
                    .unwrap_or_else(|| "—".to_string())
            )
            .into_owned(),
        };
        if crate::debug::enabled() {
            ui.label(
                RichText::new(format!(
                    "antes {}\ndepois {}\n{read_line}",
                    plan.before_hex(),
                    plan.after_hex(),
                ))
                .monospace()
                .small(),
            );
        }
        match &report.outcome.verdict {
            Verdict::Landed => {
                ui.label(
                    RichText::new(t!("keyboard.write.landed").into_owned()).color(p.ok),
                );
            }
            Verdict::Simulated => {
                ui.label(
                    RichText::new(t!("keyboard.write.simulated").into_owned())
                        .color(p.accent_text),
                );
                if crate::debug::enabled() {
                    ui.label(RichText::new(plan.frame_head_hex()).monospace().small());
                }
            }
            Verdict::Mismatch(mismatch) => {
                let expected = &mismatch.expected;
                let got = &mismatch.got;
                ui.label(
                    RichText::new(t!("keyboard.write.mismatch_title").into_owned())
                        .strong()
                        .color(p.danger),
                );
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(format!(
                            "esperado {} · lido {}",
                            frame::hex(expected),
                            frame::hex(got)
                        ))
                        .monospace()
                        .small(),
                    );
                }
                if ui.button(t!("keyboard.write.restore_original").into_owned()).clicked() {
                    let restore = plan.reversed();
                    self.confirm = Some(Confirmed::new(
                        ConfirmAction::Slot(restore.clone()),
                        confirm_view_slot(&restore),
                    ));
                }
            }
            Verdict::Canceled => {
                ui.label(
                    RichText::new(t!("keyboard.write.cancelled").into_owned()).color(p.warn),
                );
            }
            Verdict::Failed(error) => {
                ui.label(
                    RichText::new(t!("keyboard.write.failed", error = error).into_owned())
                        .color(p.danger),
                );
            }
        }
    }
    pub(crate) fn keymap_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let mut want_read = false;
        let mut want_capture = false;
        let mut want_custom = false;
        let mut want_reset = false;
        let mut want_calibration = false;
        let mut pick_profile: Option<u8> = None;
        // Ctrl+Z / Ctrl+Y (and Ctrl+Shift+Z) walk the pending edit. They are
        // consumed before any TextEdit can take them, so the keycode field does
        // not undo its own characters.
        let undo_key = ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Z));
        let redo_key = ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                || (input.consume_key(
                    egui::Modifiers {
                        ctrl: true,
                        shift: true,
                        ..Default::default()
                    },
                    egui::Key::Z,
                ))
        });
        if undo_key {
            if let Some(text) = self.pages.keyboard.undo_edit() {
                self.note(true, text);
            }
        }
        if redo_key {
            if let Some(text) = self.pages.keyboard.redo_edit() {
                self.note(true, text);
            }
        }
        // The page scrolls vertically: on a 1024 px window the keyboard plus
        // the editor does not fit, and a clipped grid was the bug.
        let page_bottom = ui.clip_rect().bottom();
        egui::ScrollArea::vertical()
            .id_salt("pagina-teclado")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // The dense strip (device, mode, profile, toggles) belongs to the
                // shell: it is drawn once for every tab, not only here.
                ui.add_space(6.0);

                // Keyboard on the left, the state legend in a vertical column on its
                // right, drawn straight on the workspace like the vendor app — no
                // extra card around them.
                ui.add_space(2.0);
                // The band this page has to share, measured against the window
                // and not against the scroll area: from the current cursor to
                // the bottom of the clip rect. `available_height()` here is
                // infinite and must never size the two halves.
                let band = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
                // The rail takes the width that is actually left after the
                // plate: 200 px was narrower than the column the shell reserves
                // (~492 px at 1440), so the scroll clip cut "Perfil" and
                // "Calibração de travel". `min_rail` only sizes the keyboard
                // first; the rail is then given the real remainder.
                let content_width = ui.available_width();
                let gap = theme.spacing.lg;
                let min_rail = 200.0;
                let width_cap = (content_width - min_rail - gap).clamp(360.0, 960.0);
                let pad = theme.spacing.md;
                let canvas = self.pages.keyboard.layout();
                let natural = plate_height(width_cap, canvas.width, canvas.height, pad);
                let split = keymap_split(band, natural);
                // The plate's height follows its width, so the keyboard's share
                // is honoured by shrinking the width; never below 360 px, where
                // the keys stop being legible, and never above the row's cap.
                let keyboard_width = width_cap
                    .min(width_for_plate(
                        split.keyboard,
                        canvas.width,
                        canvas.height,
                        pad,
                    ))
                    .clamp(360.0_f32.min(width_cap), width_cap);
                let rail_width = (content_width - keyboard_width - gap).max(min_rail);
                // Keyboard on the left, the action rail on its right, drawn
                // straight on the workspace like the vendor app — no extra card
                // around them. The rail is exactly as tall as the column the
                // plate draws (plate + its strip): that height already belongs
                // to the row, so a rail that fills it cannot push the tabs and
                // the editor below the window.
                let mut rail_controls_bottom = 0.0_f32;
                let mut rail_limit = 0.0_f32;
                let row_top = ui.cursor().top();
                ui.horizontal_top(|ui| {
                    let column = ui.vertical(|ui| {
                        ui.set_width(keyboard_width);
                        self.keyboard(ui, None, keyboard_width);
                    });
                    ui.add_space(gap);
                    let rail_height = column
                        .response
                        .rect
                        .height()
                        .max(split.keyboard + CANVAS_STRIP_HEIGHT);
                    // Absolute bottom of the rail's area: the controls have to
                    // end above this line, and the legend lives below it.
                    rail_limit = row_top + rail_height;
                    // The controls come first and are short enough to fit; only
                    // the state legend, which is as long as the model's record,
                    // may scroll inside the rail. The rail is boxed to its own
                    // width so its scrollbar sits next to the controls instead
                    // of at the far right edge of the page, where it read as a
                    // page scrollbar.
                    let rail = ui.allocate_ui_with_layout(
                        Vec2::new(rail_width, rail_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(rail_width);
                            keyboard_rail_scroll("legenda-teclado", rail_height).show(ui, |ui| {
                                // The scroll area inherits the row's horizontal
                                // layout, so the column is built explicitly here;
                                // otherwise the legend lays itself out sideways and
                                // the page grows a few thousand pixels wide. The
                                // available width already excludes the scrollbar's
                                // 12 px, so children stop before the bar.
                                ui.set_max_width(ui.available_width());
                                ui.vertical(|ui| {
                                    let rail_inner = ui.available_width().max(0.0);
                                    // The rail shares the plate's height; a 4 px
                                    // vertical rhythm (instead of egui's 8) lets
                                    // the 4 legend rows fit above the clip.
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.set_width(rail_inner);
                                    // Perfil: the vendor's rail has a dropdown, not a
                                    // segmented strip in the top bar.
                                    ui.label(
                                        RichText::new(t!("keyboard.profile").into_owned())
                                            .size(theme.type_scale.micro)
                                            .color(p.text_muted)
                                            .strong(),
                                    )
                                    .on_hover_text(self.profile_count().reason);
                                    let profile_labels = self.profile_count().labels();
                                    egui::ComboBox::from_id_salt("perfil-rail")
                                        .width(rail_inner)
                                        .selected_text(
                                            RichText::new(
                                                t!(
                                                    "keyboard.profile_current",
                                                    profile = self.profile + 1
                                                )
                                                .into_owned(),
                                            )
                                            .size(theme.type_scale.small),
                                        )
                                        .show_ui(ui, |ui| {
                                            for (index, label) in profile_labels.iter().enumerate() {
                                                if ui
                                                    .selectable_label(
                                                        self.profile as usize == index,
                                                        t!(
                                                            "keyboard.profile_option",
                                                            label = label
                                                        )
                                                        .into_owned(),
                                                    )
                                                    .clicked()
                                                {
                                                    pick_profile = Some(index as u8);
                                                }
                                            }
                                        });
                                    ui.add_space(4.0);
                                    // Reset Key: the vendor's button under the
                                    // profile, grey until a key is selected.
                                    let layer_ref = self.pages.keyboard.layer.as_ref();
                                    let can_reset =
                                        reset_key_enabled(layer_ref, self.pages.keyboard.selected_slot)
                                            || (layer_ref.is_some()
                                                && !self.pages.keyboard.selection.is_empty()
                                                && layer_ref
                                                    .map(|layer| {
                                                        self.pages
                                                            .keyboard
                                                            .selection
                                                            .slots()
                                                            .any(|slot| {
                                                                layer.slots.get(slot as usize)
                                                                    != layer.original.get(slot as usize)
                                                            })
                                                    })
                                                    .unwrap_or(false));
                                    if ui
                                        .add_enabled(
                                            can_reset,
                                            egui::Button::new(
                                                RichText::new(
                                                    t!("keyboard.reset_key").into_owned(),
                                                )
                                                .size(theme.type_scale.small)
                                                    .color(if can_reset {
                                                        p.accent_text
                                                    } else {
                                                        DISABLED_INK
                                                    }),
                                            )
                                            .min_size(Vec2::new(rail_inner, 24.0))
                                            .fill(if can_reset {
                                                p.accent_soft
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if can_reset { p.accent } else { p.border },
                                            )),
                                        )
                                        .on_disabled_hover_text(
                                            t!("keyboard.rail.reset_hover_disabled").into_owned(),
                                        )
                                        .on_hover_text(
                                            t!("keyboard.rail.reset_hover").into_owned(),
                                        )
                                        .clicked()
                                    {
                                        want_reset = true;
                                    }
                                    ui.add_space(2.0);
                                    // Calibração de travel: the vendor's mint button
                                    // in the rail, opening the page that already
                                    // exists instead of hiding it in the sidebar.
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(
                                                    t!(
                                                        "keyboard.travel_calibration"
                                                    )
                                                    .into_owned(),
                                                )
                                                .size(theme.type_scale.small),
                                            )
                                            .min_size(Vec2::new(rail_inner, 24.0))
                                            .fill(p.accent_soft)
                                            .stroke(Stroke::new(1.0_f32, p.accent)),
                                        )
                                        .on_hover_text(t!("keyboard.rail.calibration_hover").into_owned())
                                        .clicked()
                                    {
                                        want_calibration = true;
                                    }
                                    ui.add_space(6.0);
                                    // The three reads share one row of short
                                    // buttons: stacked, the last one fell under the
                                    // fold. The short label says which map is read
                                    // and the hover keeps the whole reason.
                                    let read_enabled =
                                        read_button_enabled(self.is_demo(), self.job.is_some());
                                    let cell = ((rail_inner - 8.0) / 3.0).max(0.0);
                                    let read_reason = if self.is_demo() {
                                        t!("keyboard.rail.read_reason_demo").into_owned()
                                    } else {
                                        t!("keyboard.rail.read_reason_busy").into_owned()
                                    };
                                    ui.horizontal(|ui| {
                                        // Three short buttons share the rail's
                                        // 200 px: tight spacing and padding, or
                                        // the last one runs past the rail.
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.spacing_mut().button_padding = Vec2::new(3.0, 2.0);
                                        let read_board = t!("keyboard.read_board").into_owned();
                                        let read_custom =
                                            t!("keyboard.read_custom").into_owned();
                                        let read_example =
                                            t!("keyboard.read_example").into_owned();
                                        if rail_read_button(
                                            ui,
                                            &theme,
                                            read_enabled,
                                            cell,
                                            &read_board,
                                            &read_reason,
                                        ) {
                                            want_read = true;
                                        }
                                        if rail_read_button(
                                            ui,
                                            &theme,
                                            read_enabled,
                                            cell,
                                            &read_custom,
                                            &t!("keyboard.rail.read_custom_hover").into_owned(),
                                        ) {
                                            want_custom = true;
                                        }
                                        if rail_read_button(
                                            ui,
                                            &theme,
                                            true,
                                            cell,
                                            &read_example,
                                            &t!("keyboard.rail.read_example_hover").into_owned(),
                                        ) {
                                            want_capture = true;
                                        }
                                    });
                                    if crate::debug::enabled() {
                                        ui.label(
                                            RichText::new(self.pages.keyboard.custom_layer.line())
                                                .size(theme.type_scale.micro)
                                                .color(theme.palette.text_faint),
                                        );
                                    }
                                    rail_controls_bottom = ui.cursor().top();
                                    ui.add_space(6.0);
                                    self.keyboard_legend(ui);
                                    // Padding below the last legend row: without
                                    // it the 4th line ("Tipo de switch") ended
                                    // exactly on the clip edge.
                                    ui.add_space(24.0);
                                    self.pages.keyboard.layout_fit.rail_children_right =
                                        ui.min_rect().right();
                                });
                            });
                        },
                    );
                    self.pages.keyboard.layout_fit.rail_top = rail.response.rect.top();
                    self.pages.keyboard.layout_fit.rail_left = rail.response.rect.left();
                    self.pages.keyboard.layout_fit.rail_right = rail.response.rect.right();
                });
                self.pages.keyboard.layout_fit.rail_bottom = rail_controls_bottom;
                self.pages.keyboard.layout_fit.rail_limit = rail_limit;

                ui.add_space(6.0);
                // What is left of the window after the row that was just drawn:
                // the tabs and the panel take exactly this, so the page ends on
                // the bottom bar with no dead gap and nothing below the fold.
                let remaining = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
                self.editor_tabs(ui, (remaining - KEYMAP_TAB_CHROME).max(EDITOR_MIN_HEIGHT));
                // What the page actually used against what it was given: a
                // positive number is exactly the clipping the operator saw, and
                // it is the number the fit test asserts on.
                self.pages.keyboard.layout_fit.page_overflow =
                    ui.cursor().top() - page_bottom;
                self.pages.keyboard.layout_fit.page_bottom = page_bottom;
            });

        if want_read {
            self.read_layer();
        }
        if want_custom {
            self.pages.keyboard.custom_layer = CustomLayerRead {
                attempted: true,
                source: None,
                reason: None,
            };
            self.read_layer();
        }
        if want_capture {
            // Switching boards is destructive to the current view, so it asks
            // first instead of silently replacing the selection.
            self.confirm = Some(Confirmed::new(
                ConfirmAction::DemoCapture,
                confirm_view_demo_capture(),
            ));
        }
        if let Some(profile) = pick_profile {
            self.set_profile(profile);
        }
        if want_calibration {
            self.tab = Tab::Calibration;
        }
        if want_reset {
            let mut slots: Vec<u8> = self.pages.keyboard.selection.slots().collect();
            if slots.is_empty() {
                slots.extend(self.pages.keyboard.selected_slot);
            }
            if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                let mut clipboard = self.pages.keyboard.slot_clipboard;
                let effect = apply_slot_action_many(layer, &slots, SlotAction::Restore, &mut clipboard);
                self.pages.keyboard.slot_clipboard = clipboard;
                match effect {
                    SlotEffect::Changed(text) => {
                        self.note(true, t!("keyboard.reset_note_prefix", text = text).into_owned())
                    }
                    SlotEffect::Nothing(text) => self.note(false, text),
                    SlotEffect::Copied(slot) => {
                        self.note(true, t!("keyboard.slot.copied_short", slot = slot).into_owned())
                    }
                    SlotEffect::Select(slot) => self.select_slot(slot),
                }
            }
        }
    }
    /// The switch-type block of the legend: the toggle, the type the record
    /// declares and, when the record lists more than one type, the explicit
    /// choice. Never a per-key claim the record does not support.
    pub(crate) fn switch_legend(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (rule, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
        ui.add_space(4.0);
        ui.label(
            RichText::new(t!("keyboard.legend.switch_type").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(2.0);
        widgets::switch(
            ui,
            &theme,
            &mut self.pages.keyboard.switch_tint,
            &t!("keyboard.switch.color_by").into_owned(),
        )
        .on_hover_text(t!("keyboard.switch.color_hover").into_owned());
        let catalog = self.switch_catalog().cloned();
        match catalog {
            None => {
                ui.label(
                    RichText::new(t!("keyboard.switch.none_declared").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
            }
            Some(catalog) => {
                ui.label(
                    RichText::new(catalog.summary_localized())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                )
                .on_hover_text(&catalog.source);
                let mut choice = self.pages.keyboard.switch_choice;
                for kind in catalog.kinds_known() {
                    if switch_type::legend_chip(ui, &theme, kind, choice == Some(kind)) {
                        choice = if choice == Some(kind) {
                            None
                        } else {
                            Some(kind)
                        };
                    }
                    ui.add_space(1.0);
                }
                self.pages.keyboard.switch_choice = choice;
                if crate::debug::enabled() {
                    // The real names the record publishes, translated only where
                    // the supplier dictionary names the same switch.
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("nomes do registro")
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                    for name in &catalog.types {
                        let kind = switch_type::classify(name);
                        let text = switch_type::legend_label_for_localized(Some(name), kind);
                        ui.label(RichText::new(text).size(theme.type_scale.micro).color(
                            if kind.known() {
                                kind.color()
                            } else {
                                p.text_muted
                            },
                        ));
                    }
                }
                match switch_type::tint_for(&catalog, choice) {
                    Some(kind) => {
                        ui.label(
                            RichText::new(
                                t!(
                                    "keyboard.switch.strip_line",
                                    kind = kind.label_localized()
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(kind.color()),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(t!("keyboard.switch.no_single_type").into_owned())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                        );
                    }
                }
            }
        }
        self.switch_catalog_browser(ui, &theme);
        // The per-key type and the travel/RT numbers are diagnostic: neither is
        // stored by the firmware, so neither is offered as an adjustment.
        if crate::debug::enabled() {
            ui.add_space(4.0);
            widgets::switch(
                ui,
                &theme,
                &mut self.pages.keyboard.show_cap_numbers,
                "travel/RT no cap",
            )
            .on_hover_text(
                "mostra no cap o travel de acionamento e o ponto de RT da última leitura \
                 magnética; sem leitura, nenhum número aparece",
            );
        }
        if crate::debug::enabled() {
            if let Some(slot) = self.pages.keyboard.selected_slot {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("tipo da tecla {slot}"))
                    .size(theme.type_scale.micro)
                    .color(p.text_muted)
                    .strong(),
            );
            let assigned = self.pages.keyboard.per_key_switch.get(&slot).copied();
            let names: Vec<String> = self
                .switch_catalog()
                .map(|catalog| catalog.types.clone())
                .unwrap_or_default();
            let mut pick: Option<(SwitchKind, Option<String>)> = None;
            let mut seen: Vec<SwitchKind> = Vec::new();
            for name in names {
                let kind = switch_type::classify(&name);
                if !kind.known() || seen.contains(&kind) {
                    continue;
                }
                seen.push(kind);
                if switch_type::legend_chip(ui, &theme, kind, assigned == Some(kind)) {
                    pick = Some((kind, Some(name.clone())));
                }
                ui.add_space(1.0);
            }
            if let Some((kind, name)) = pick {
                self.pages.keyboard.assign_switch(slot, kind, name);
            }
            if assigned.is_some() && ui.small_button("limpar tipo da tecla").clicked() {
                self.pages.keyboard.clear_switch(slot);
            }
            let label = match self.pages.keyboard.per_key_switch_name.get(&slot) {
                Some(name) => {
                    let kind = switch_type::classify(name);
                    switch_type::legend_label_for_localized(Some(name), kind)
                }
                None => "nenhum tipo atribuído a esta tecla".to_string(),
            };
            ui.label(
                RichText::new(format!(
                    "{label} — atribuição local: o firmware não devolve tipo por tecla, \
                     então nada disto é gravado"
                ))
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            }
        }
        ui.add_space(4.0);
    }

    /// The supplier catalogue: search, manufacturer groups, and what this board
    /// declares versus what the catalogue names.
    pub(crate) fn switch_catalog_browser(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        // The 146-entry supplier catalogue is a reference block, not a
        // control: it belongs to the diagnostic layer.
        if !crate::debug::enabled() {
            return;
        }
        let p = theme.palette;
        let label = format!(
            "Catálogo de switch do fornecedor ({} entradas)",
            switch_catalog::SWITCHES.len()
        );
        egui::CollapsingHeader::new(RichText::new(label).size(theme.type_scale.micro))
            .id_salt("switch-catalog-browser")
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("buscar")
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.keyboard.switch_search)
                            .desired_width(140.0)
                            .hint_text("nome, código ou fabricante"),
                    );
                    if !self.pages.keyboard.switch_search.is_empty()
                        && ui.small_button("limpar").clicked()
                    {
                        self.pages.keyboard.switch_search.clear();
                    }
                });
                let query = self.pages.keyboard.switch_search.clone();
                let matches = switch_catalog::search(&query);
                ui.label(
                    RichText::new(format!("{} de 20", matches.len()))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
                for (maker, entries) in switch_catalog::grouped() {
                    let visible: Vec<&&switch_catalog::CatalogSwitch> = entries
                        .iter()
                        .filter(|entry| matches.iter().any(|found| found.key == entry.key))
                        .collect();
                    if visible.is_empty() {
                        continue;
                    }
                    let maker = if maker == switch_catalog::NO_MANUFACTURER {
                        switch_catalog::no_manufacturer_localized()
                    } else {
                        maker.to_string()
                    };
                    ui.label(
                        RichText::new(format!("{maker} · {}", visible.len()))
                            .size(theme.type_scale.micro)
                            .color(p.text_muted)
                            .strong(),
                    );
                    for entry in visible {
                        ui.label(
                            RichText::new(switch_catalog::display_line(entry))
                                .size(theme.type_scale.micro)
                                .color(p.text),
                        );
                    }
                }
                ui.add_space(4.0);
                let Some(catalog) = self.switch_catalog().cloned() else {
                    ui.label(
                        RichText::new(if crate::debug::enabled() {
                            "o registro deste modelo não declara switchTypes: nada a comparar"
                        } else {
                            "o registro deste modelo não declara classes de switch: nada a comparar"
                        })
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                    return;
                };
                ui.label(
                    RichText::new("a placa declara")
                        .size(theme.type_scale.micro)
                        .color(p.text_muted)
                        .strong(),
                );
                for row in switch_catalog::board_vs_catalog(&catalog.types) {
                    ui.label(
                        RichText::new(switch_catalog::declared_line(&row))
                        .size(theme.type_scale.micro)
                        .color(if row.in_catalog {
                            p.text
                        } else {
                            p.warn
                        }),
                    );
                }
            });
    }
    /// The colour legend as a compact vertical column to the right of the
    /// keyboard, the way the vendor app stacks it: four chips plus the block's
    /// name and the source of what is on screen.
    pub(crate) fn keyboard_legend(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(t!("keyboard.keys").into_owned())
                .size(theme.type_scale.micro)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(2.0);
        let changed_label = t!("keyboard.legend.changed").into_owned();
        let disabled_label = t!("keyboard.legend.disabled").into_owned();
        let switch_type_label = t!("keyboard.legend.switch_type").into_owned();
        widgets::legend_chip(ui, &theme, p.key_bg_dirty, p.key_bg_dirty, &changed_label);
        widgets::legend_chip(
            ui,
            &theme,
            p.key_bg_forbidden,
            p.key_border_forbidden,
            &disabled_label,
        );
        let switch_swatch = self
            .active_switch_kind()
            .map(|kind| kind.color())
            .unwrap_or(p.key_border_idle);
        widgets::legend_chip(
            ui,
            &theme,
            switch_swatch,
            switch_swatch,
            &switch_type_label,
        );
        // The 4th legend row ("Tipo de switch") ends here: the fit test wants
        // it inside the rail's visible area, not the whole switch block below.
        self.pages.keyboard.layout_fit.legend_bottom = ui.cursor().top();
        ui.add_space(6.0);
        self.switch_legend(ui);
        if self.is_demo() && crate::debug::enabled() {
            ui.label(
                RichText::new("cores ilustrativas no modo de demonstração")
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        }
        if crate::debug::enabled() {
            ui.add_space(6.0);
            let (rule, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(rule, CornerRadius::ZERO, p.border);
            ui.add_space(6.0);
            ui.label(
                RichText::new("Common67_beat65")
                    .size(theme.type_scale.micro)
                    .color(p.text)
                    .strong(),
            );
            ui.label(
                RichText::new("66 teclas + knob · geometria do SVG (746×236)")
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
            ui.label(
                RichText::new(
                    "esta grade é a medida do HE65 V2; para outro modelo o registro publica \
                     só o símbolo do layout, não a geometria, e nada é inventado aqui",
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            ui.add_space(2.0);
            let (source, profile) = match &self.pages.keyboard.layer {
                Some(layer) => (
                    match layer.source {
                        Source::Device => "lido da placa",
                        Source::Capture => {
                            if self.debug {
                                "captura real"
                            } else {
                                "exemplo local"
                            }
                        }
                    },
                    profile_label(Some(layer.profile)),
                ),
                None => ("não lido", profile_label(None)),
            };
            ui.label(
                RichText::new(format!("{source} · perfil {profile}"))
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
        }
    }
    /// The keyboard. `fn_slots`, when an image was read, adds the Fn legend to
    /// every key that the Fn layer overrides.
    pub(crate) fn keyboard(
        &mut self,
        ui: &mut egui::Ui,
        fn_slots: Option<&[KeySlot]>,
        width_cap: f32,
    ) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.pages.keyboard.layer.clone() else {
            ui.label(
                RichText::new(t!("keyboard.no_layer").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            return;
        };
        let width = ui.available_width().min(width_cap).max(360.0);
        let switch = self.active_switch_kind();
        // Travel/RT numbers are a read-out of the magnetic editor screen: they
        // only come from the reading while that sub-tab is open. A cached
        // reading must not leak the numbers onto the other keyboard sub-tabs.
        let magnetic = if self.pages.keyboard.editor_tab == EditorTab::Magnetic {
            self.pages.magnetic.reading.clone()
        } else {
            None
        };
        let knob_zones = self
            .board()
            .map(|board| knob_zones_for_pair(board.vendor_id, board.product_id))
            .unwrap_or_else(|| Err(t!("keyboard.knob.no_board_zones").into_owned()));
        let pad = theme.spacing.md;
        let layout = self.pages.keyboard.layout();
        let base = Metrics::for_canvas(width, layout.width);
        let plate_size = Vec2::new(
            width + pad * 2.0,
            base.canvas_height(layout.height) + pad * 2.0,
        );
        let (plate, plate_response) = ui.allocate_exact_size(plate_size, Sense::click_and_drag());

        // Canvas gestures. The wheel only zooms while the pointer is over the
        // plate, and Space turns the drag into a pan so a plain drag stays with
        // the content (a key click). The keyboard does the same job without a
        // mouse: `+`/`-` change the level, the arrows move the plate and
        // `Ctrl+0` recentres.
        // Canvas gestures belong to the diagnostic layer: the vendor screen is a
        // static keyboard, with no zoom, no pan and no shortcut hint under it.
        let diagnose = crate::debug::enabled();
        if diagnose && plate_response.hovered() {
            let wheel = ui.input(|input| input.raw_scroll_delta.y);
            if wheel.abs() > 0.5 {
                self.pages.keyboard.canvas_zoom.wheel(wheel);
            }
            if let Some(command) = keyboard_canvas_command(ui) {
                let moved = {
                    let page = &mut self.pages.keyboard;
                    command.apply(&mut page.canvas_zoom, &mut page.canvas_pan)
                };
                if moved {
                    self.note(true, format!("canvas: {}", command.label()));
                }
            }
        }
        let space_held = diagnose && ui.input(|input| input.key_down(egui::Key::Space));
        if diagnose && plate_response.dragged() {
            self.pages
                .keyboard
                .canvas_pan
                .drag(space_held, plate_response.drag_delta());
        }
        // A right-click on a cap opens that cap's menu; the empty plate keeps
        // its own menu (select all / cancel / zoom). No other widget under the
        // canvas is a TextEdit, so the secondary press no longer has to be
        // swallowed for the whole plate.
        let zoom = self.pages.keyboard.canvas_zoom;
        let metrics = Metrics::for_canvas(width * zoom.scale(), layout.width);
        // The vendor SVG leaves uneven blank margins (the 65% caps span
        // x=1..735 of a 746 px canvas). Centring the raw canvas would leave
        // that asymmetry as uneven padding, so centre the caps' own box:
        // `origin` lands at plate centre minus (min+max)/2, giving `pad` on
        // all four sides without touching Metrics, Zoom or Pan.
        let cap_edges = layout
            .keys
            .iter()
            .fold(None::<(Vec2, Vec2)>, |edges, cap| {
                let lo = Vec2::new(cap.x, cap.y);
                let hi = Vec2::new(cap.x + cap.w, cap.y + cap.h);
                Some(match edges {
                    Some((min, max)) => (min.min(lo), max.max(hi)),
                    None => (lo, hi),
                })
            })
            .unwrap_or((Vec2::ZERO, Vec2::new(layout.width, layout.height)));
        let content = (cap_edges.0 + cap_edges.1) * base.scale;
        let view = canvas::Viewport::new(
            plate,
            content,
            zoom,
            &mut self.pages.keyboard.canvas_pan,
        );
        let origin = view.origin;
        canvas::plate(ui, &theme, plate);
        let painter = ui.painter_at(plate);

        let mut clicked = None;
        // Right-click item chosen in this frame, applied after the loop so the
        // draft the loop draws from does not change mid-draw.
        let mut key_menu: Option<KeyMenu> = None;
        // The demo fixture shows the three states the vendor screen explains:
        // mint = modified, yellow = disabled, grey = untouched. These marks are
        // display-only — the captured bytes are never altered.
        const DEMO_CHANGED: &[u8] = &[
            7, 13, 19, 25, 31, 37, 43, 49, 55, 61, 67, 73, 8, 14, 20, 26, 32, 38, 44, 50, 56, 62,
            9, 15, 21, 27, 33, 39, 45, 51,
        ];
        const DEMO_DISABLED: &[u8] = &[2, 79, 80, 86];
        let showcase = self
            .is_demo()
            .then_some(())
            .filter(|_| layer.source == Source::Capture);
        for cap in layout.keys {
            let key_rect = metrics.cap_rect(origin, cap);
            // A cap from a table the HE65 keymap does not address: the vendor
            // geometry is drawn, but there is no slot to edit and no position
            // is invented for it.
            let Some(slot) = keygrid::slot_for_name(cap.name) else {
                let visual = KeyVisual {
                    label: cap.legend,
                    sub: None,
                    shift: physical_legends(cap.legend).1,
                    fn_label: None,
                    look: KeyLook::Rest,
                    dim: true,
                    switch,
                    travel: None,
                    rt: None,
                };
                keygrid::draw_key(&painter, &theme, &metrics, key_rect, &visual);
                continue;
            };
            // A key clipped by the zoom keeps no hit area: the plate owns the
            // pointer there, otherwise a half-visible cap would steal a pan.
            let response = if space_held || !view.key_visible(key_rect) {
                None
            } else {
                Some(ui.interact(key_rect, ui.id().with(("tecla", slot)), Sense::click()))
            };
            let hovered = response
                .as_ref()
                .map(egui::Response::hovered)
                .unwrap_or(false);
            let value = layer.slots[slot as usize];
            let changed = match showcase {
                Some(()) => DEMO_CHANGED.contains(&slot),
                None => layer.original[slot as usize] != value,
            };
            let disabled = match showcase {
                Some(()) => DEMO_DISABLED.contains(&slot),
                None => matches!(value, KeySlot::None),
            };
            let selected = self.pages.keyboard.selection.contains(slot)
                || self.pages.keyboard.selected_slot == Some(slot);
            // The cap prints the physical legend of the key, with its shift
            // legend in the corner — never the assigned function, which the
            // original shows only in the slot bar. The slot number is diagnostic.
            let (cap_label, cap_shift) = physical_legends(cap.legend);
            let label = cap_label.to_string();
            let fn_text = fn_slots
                .and_then(|slots| slots.get(slot as usize).copied())
                .map(fnpage::func_label);
            let overlay = fn_text
                .as_deref()
                .filter(|text| *text != "—" && *text != label);
            let look = if selected {
                KeyLook::Selected
            } else if changed {
                KeyLook::Dirty
            } else if disabled {
                KeyLook::Disabled
            } else if overlay.is_some() {
                KeyLook::FnLayer
            } else if hovered {
                KeyLook::Hover
            } else {
                KeyLook::Rest
            };
            let (travel_mm, rt_mm) = self.pages.keyboard.travel_rt_for(magnetic.as_ref(), slot);
            let (travel, rt) = keygrid::cap_settings_labels(travel_mm, rt_mm);
            let visual = KeyVisual {
                label: &label,
                sub: diagnose.then(|| slot.to_string()),
                shift: cap_shift,
                fn_label: overlay,
                look,
                dim: false,
                switch: self.pages.keyboard.switch_for_slot(slot, switch),
                travel,
                rt,
            };
            keygrid::draw_key(&painter, &theme, &metrics, key_rect, &visual);
            if let Some(response) = &response {
                if response.clicked() {
                    clicked = Some(slot);
                }
                // The floating menu on the cap: the same actions the "⋯" strip
                // offers, plus the two selection commands the vendor puts in
                // the canvas menu.
                let original_value = layer.original[slot as usize];
                let clipboard = self.pages.keyboard.slot_clipboard;
                let in_selection = self.pages.keyboard.selection.contains(slot);
                let selection_len = self.pages.keyboard.selection.len();
                let group = if in_selection && selection_len > 1 {
                    t!(
                        "keyboard.menu.group_suffix",
                        count = selection_len
                    )
                    .into_owned()
                } else {
                    String::new()
                };
                response.clone().context_menu(|ui| {
                    ui.label(
                        RichText::new(
                            t!(
                                "keyboard.menu.key_title",
                                slot = slot,
                                name = cap.name
                            )
                            .into_owned(),
                        )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.separator();
                    if ui
                        .button(
                            t!("keyboard.menu.apply_choice", group = group)
                                .into_owned(),
                        )
                        .on_hover_text(t!("keyboard.menu.apply_hover").into_owned())
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::ApplyHere(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            value != KeySlot::None,
                            egui::Button::new(t!("keyboard.menu.disable", group = group).into_owned()),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Disable(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            value != original_value,
                            egui::Button::new(t!("keyboard.action.restore").into_owned()),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Restore(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            clipboard.is_some_and(|source| source != slot),
                            egui::Button::new(t!("keyboard.menu.paste_copied").into_owned()),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Paste(slot));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(t!("keyboard.selection.select_all").into_owned()).clicked() {
                        key_menu = Some(KeyMenu::SelectAll);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            !self.pages.keyboard.selection.is_empty(),
                            egui::Button::new(t!("keyboard.selection.cancel").into_owned()),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::ClearSelection);
                        ui.close_menu();
                    }
                });
                if response.hovered() {
                    let mut text = t!(
                        "keyboard.menu.key_title",
                        slot = slot,
                        name = cap.name
                    )
                    .into_owned();
                    text.push('\n');
                    text.push_str(&usage::slot_label(value));
                    if let Some(fn_text) = &fn_text {
                        text.push_str(
                        &t!("keyboard.hover.fn_line", label = fn_text).into_owned(),
                    );
                    }
                    if let Some(kind) = switch {
                        text.push_str(
                            &t!(
                                "keyboard.hover.switch_line",
                                kind = kind.label_localized()
                            )
                            .into_owned(),
                        );
                    }
                    response.clone().on_hover_text(text);
                }
            }
        }
        // The rotary controls of the selected table: hardware, not keys, so a
        // click only fills the draft with the function the vendor record
        // publishes for that zone. The three zones exist only where the record
        // publishes them; elsewhere the knob says so instead of inventing one.
        for (index, knob) in layout.knobs.iter().enumerate() {
            let knob_rect = metrics.layout_knob_rect(origin, knob);
            let knob_response = if view.key_visible(knob_rect) && !space_held {
                Some(ui.interact(knob_rect, ui.id().with(("knob", index)), Sense::click()))
            } else {
                None
            };
            let zone = knob_response
                .as_ref()
                .and_then(egui::Response::hover_pos)
                .and_then(|point| {
                    keygrid::KnobZone::of(point, knob_rect.center(), knob_rect.width() * 0.5)
                });
            keygrid::draw_knob(
                &painter,
                &theme,
                &metrics,
                knob_rect,
                knob_response
                    .as_ref()
                    .map(egui::Response::hovered)
                    .unwrap_or(false),
            );
            match &knob_zones {
                Ok(zones) => {
                    keygrid::draw_knob_zones(&painter, &theme, &metrics, knob_rect, zone);
                    if let Some(response) = &knob_response {
                        if response.clicked() {
                            if let Some(spec) =
                                zone.and_then(|zone| zones.iter().find(|spec| spec.zone == zone))
                            {
                                self.pages.keyboard.choice = UsageCode::Consumer(spec.consumer);
                                self.pages.keyboard.keycode_error = None;
                                self.note(
                                    true,
                                    t!(
                                        "keyboard.knob.chosen_note",
                                        label = keygrid::knob_zone_label_localized(spec.zone),
                                        usage = format!("0x{:04x}", spec.consumer)
                                    )
                                    .into_owned(),
                                );
                            }
                        }
                        let text = zone
                            .and_then(|zone| zones.iter().find(|spec| spec.zone == zone))
                            .map(|spec| {
                                t!(
                                    "keyboard.knob.hover_zone",
                                    label = keygrid::knob_zone_label_localized(spec.zone),
                                    usage = format!("0x{:04x}", spec.consumer)
                                )
                                .into_owned()
                            })
                            .unwrap_or_else(|| {
                                t!("keyboard.knob.choose_zone").into_owned()
                            });
                        response.clone().on_hover_text(text);
                    }
                }
                Err(reason) => {
                    if let Some(response) = &knob_response {
                        if response.clicked() {
                            self.note(true, t!("keyboard.knob.no_zones_note", reason = reason).into_owned());
                        }
                        response
                            .clone()
                            .on_hover_text(t!("keyboard.knob.no_zone_hover", reason = reason).into_owned());
                    }
                }
            }
        }
        if let Some(item) = key_menu {
            self.apply_key_menu(item);
        }
        // The empty plate keeps the vendor's canvas menu: the two selection
        // commands and the zoom pair. Nothing here edits a key, and a
        // right-click on a cap belongs to the cap, so the plate only opens it
        // when the pointer is not over a key.
        let pointer_over_key = ui
            .input(|input| input.pointer.latest_pos())
            .map(|point| {
                layout
                    .keys
                    .iter()
                    .any(|cap| metrics.cap_rect(origin, cap).contains(point))
            })
            .unwrap_or(false);
        let mut plate_select_all = false;
        let mut plate_clear = false;
        if !pointer_over_key {
            plate_response.context_menu(|ui| {
                ui.label(
                    RichText::new(t!("keyboard.canvas.menu_title").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.separator();
                if ui.button(t!("keyboard.selection.select_all").into_owned()).clicked() {
                    plate_select_all = true;
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        !self.pages.keyboard.selection.is_empty(),
                        egui::Button::new(t!("keyboard.selection.cancel").into_owned()),
                    )
                    .clicked()
                {
                    plate_clear = true;
                    ui.close_menu();
                }
                ui.separator();
                if diagnose {
                    if ui
                        .add_enabled(
                            self.pages.keyboard.canvas_zoom.level() < canvas::Zoom::MAX_LEVEL,
                            egui::Button::new("Aumentar o zoom  (+)"),
                        )
                        .clicked()
                    {
                        self.pages.keyboard.canvas_zoom.zoom_in();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            self.pages.keyboard.canvas_zoom.level() > 1,
                            egui::Button::new("Diminuir o zoom  (−)"),
                        )
                        .clicked()
                    {
                        self.pages.keyboard.canvas_zoom.zoom_out();
                        ui.close_menu();
                    }
                    if ui.button("Recentrar  (Ctrl+0)").clicked() {
                        self.pages.keyboard.canvas_pan.reset();
                        ui.close_menu();
                    }
                }
            });
        }
        if plate_select_all {
            let count = self.select_all_slots();
            self.note(
                true,
                t!(
                                "keyboard.selection.selected_count_note",
                                count = count
                            )
                            .into_owned(),
            );
        }
        if plate_clear {
            self.clear_selection();
            self.note(true, t!("keyboard.selection.cancelled_note").into_owned());
        }
        if let Some(slot) = clicked {
            if ui.input(|input| input.modifiers.shift) {
                self.toggle_slot_selection(slot);
            } else {
                self.select_slot(slot);
            }
        }
        // Retângulo de seleção: um arrasto simples sobre a chapa (sem Space,
        // que é o pan) seleciona toda tecla que ele toca. O gesto é lido do
        // ponteiro, não da resposta de uma tecla: um arrasto que começa sobre
        // um cap nunca chega à chapa. Nada aqui muda o rascunho.
        let shift_held = ui.input(|input| input.modifiers.shift);
        let press_origin = ui.input(|input| input.pointer.press_origin());
        let pointer_down = ui.input(|input| input.pointer.primary_down());
        let latest = ui.input(|input| input.pointer.latest_pos());
        if let (Some(start), Some(current)) = (press_origin, latest) {
            if plate.contains(start) && !space_held && current.distance(start) > 6.0 {
                self.pages.keyboard.drag = Some((start, current));
            }
        }
        if !pointer_down {
            if let Some((start, end)) = self.pages.keyboard.drag.take() {
                let rect = Rect::from_two_pos(start, end);
                let slots = crate::selection::keys_in_rect(rect, origin, &metrics, layout.keys);
                self.select_rect(&slots, shift_held);
            }
        }
        if let Some((start, end)) = self.pages.keyboard.drag {
            let rect = Rect::from_two_pos(start, end);
            painter.rect_filled(rect, CornerRadius::same(2), p.accent.gamma_multiply(0.12));
            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, p.accent),
                StrokeKind::Inside,
            );
        }
        self.canvas_controls(ui, &theme);
    }
    /// The strip under the plate: zoom, undo/redo and recentre.
    fn canvas_controls(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let history = &self.pages.keyboard.history;
        let (can_undo, can_redo) = (history.can_undo(), history.can_redo());
        let pan_offset = self.pages.keyboard.canvas_pan.offset;
        let diagnose = crate::debug::enabled();
        let mut undo = false;
        let mut redo = false;
        let mut recentre = false;
        let mut pick_layout = None;
        ui.horizontal_wrapped(|ui| {
            // The layout picker, the zoom bar and the shortcut hint are the
            // diagnostic layer: the vendor's plate is static, with no strip
            // under it. Undo/redo stay, because they act on the draft.
            if diagnose {
                egui::ComboBox::from_id_salt("layout-modelo")
                    .width(340.0)
                    .selected_text(self.pages.keyboard.layout().label())
                    .show_ui(ui, |ui| {
                        for (index, layout) in crate::layouts::LAYOUTS.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    self.pages.keyboard.layout == index,
                                    layout.label(),
                                )
                                .clicked()
                            {
                                pick_layout = Some(index);
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "tabela de teclas do fornecedor (posição, tamanho e knob do SVG do modelo); \
                         os slots editáveis continuam sendo os da placa lida — tecla sem slot no \
                         keymap não é editável",
                    );
                ui.add_space(8.0);
                canvas::zoom_bar(ui, theme, &mut self.pages.keyboard.canvas_zoom);
                ui.add_space(8.0);
            }
            undo = ui
                .add_enabled(can_undo, egui::Button::new(t!("keyboard.canvas.undo").into_owned()).small())
                .on_hover_text(t!("keyboard.canvas.undo_hover").into_owned())
                .clicked();
            redo = ui
                .add_enabled(can_redo, egui::Button::new(t!("keyboard.canvas.redo").into_owned()).small())
                .clicked();
            if diagnose {
                ui.label(
                    RichText::new("+ / − zoom · setas movem · Ctrl+0 recentra")
                        .size(theme.type_scale.micro)
                        .color(theme.palette.text_faint),
                );
                if pan_offset != Vec2::ZERO {
                    recentre = ui.button("Recentrar").clicked();
                }
            }
        });
        if undo {
            if let Some(text) = self.pages.keyboard.undo_edit() {
                self.note(true, text);
            }
        }
        if redo {
            if let Some(text) = self.pages.keyboard.redo_edit() {
                self.note(true, text);
            }
        }
        if recentre {
            self.pages.keyboard.canvas_pan.reset();
        }
        if let Some(index) = pick_layout {
            self.pages.keyboard.set_layout(index);
        }
    }
    pub(crate) fn media_cluster(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.pages.keyboard.layer.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for slot in layout::EXTRA_SLOTS {
                let value = layer.slots[*slot as usize];
                let changed = layer.original[*slot as usize] != value;
                let selected = self.pages.keyboard.selected_slot == Some(*slot);
                let text = t!(
                    "keyboard.media_cluster.line",
                    label = usage::slot_label(value),
                    slot = slot
                )
                .into_owned();
                let mut button = egui::Button::new(
                    RichText::new(text)
                        .size(theme.type_scale.small)
                        .color(if changed { p.key_text } else { p.text })
                        .font(FontId::new(
                            theme.type_scale.small,
                            FontFamily::Name(theme.fonts.strong.into()),
                        )),
                )
                .corner_radius(theme.radius.sm())
                .min_size(Vec2::new(150.0, 34.0));
                button = if selected {
                    button
                        .fill(p.key_bg_selected)
                        .stroke(Stroke::new(2.0_f32, p.text))
                } else if changed {
                    button
                        .fill(p.key_bg_dirty)
                        .stroke(Stroke::new(1.0_f32, p.key_bg_dirty))
                } else if matches!(value, KeySlot::None) {
                    button
                        .fill(p.key_bg_forbidden)
                        .stroke(Stroke::new(1.0_f32, p.key_border_forbidden))
                } else {
                    button
                        .fill(p.key_bg)
                        .stroke(Stroke::new(1.0_f32, p.key_border_idle))
                };
                if ui.add(button).clicked() {
                    self.select_slot(*slot);
                }
            }
        });
    }
    pub(crate) fn matrix_strip(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(layer) = self.pages.keyboard.layer.clone() else {
            return;
        };
        ui.label(
            RichText::new(t!("keyboard.matrix.note1").into_owned())
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.label(
            RichText::new(t!("keyboard.matrix.legend_note").into_owned())
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        ui.horizontal_wrapped(|ui| {
            for slot in layout::unmapped_slots() {
                let value = layer.slots[slot as usize];
                let label = usage::slot_label(value);
                let short = if matches!(value, KeySlot::None) {
                    t!("usage.transparent").into_owned()
                } else {
                    cap(&label, 1.0, 20.0)
                };
                let selected = self.pages.keyboard.selection.contains(slot)
                    || self.pages.keyboard.selected_slot == Some(slot);
                let text = RichText::new(format!("{slot:3} · {short}"))
                    .monospace()
                    .size(theme.type_scale.micro);
                let mut button = egui::Button::new(text).min_size(Vec2::new(62.0, 24.0));
                if selected {
                    button = button
                        .fill(p.key_bg_selected)
                        .stroke(Stroke::new(1.0_f32, p.accent));
                } else {
                    button = button
                        .fill(p.surface_raised)
                        .stroke(Stroke::new(1.0_f32, p.border));
                }
                if ui
                    .add(button)
                    .on_hover_text(t!("keyboard.hover.slot_line", slot = slot, label = label).into_owned())
                    .clicked()
                {
                    self.select_slot(slot);
                }
            }
        });
    }
    pub(crate) fn select_slot(&mut self, slot: u8) {
        self.pages.keyboard.selection.set(slot);
        self.pages.keyboard.drag = None;
        self.bind_cursor_to(slot);
    }
    /// Shift+click: add or remove one key without discarding the rest.
    pub(crate) fn toggle_slot_selection(&mut self, slot: u8) {
        self.pages.keyboard.selection.toggle(slot);
        match self.pages.keyboard.selection.primary() {
            Some(primary) => self.bind_cursor_to(primary),
            None => {
                self.pages.keyboard.selected_slot = None;
                self.pages.keyboard.choice = UsageCode::Transparent;
            }
        }
    }
    /// A dragged rectangle: replace the set, or add to it when Shift is held.
    pub(crate) fn select_rect(&mut self, slots: &[u8], extend: bool) {
        let selection = &mut self.pages.keyboard.selection;
        if extend {
            selection.extend(slots.iter().copied());
        } else {
            selection.replace(slots.iter().copied());
        }
        match selection.primary() {
            Some(primary) => self.bind_cursor_to(primary),
            None => {
                self.pages.keyboard.selected_slot = None;
                self.pages.keyboard.choice = UsageCode::Transparent;
            }
        }
        self.pages.keyboard.drag = None;
    }
    /// Point the slot editor at `slot` and load its value into the palette.
    fn bind_cursor_to(&mut self, slot: u8) {
        self.pages.keyboard.selected_slot = Some(slot);
        if let Some(value) = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .and_then(|layer| layer.slots.get(slot as usize))
        {
            self.pages.keyboard.choice =
                UsageCode::from_slot(*value).unwrap_or(UsageCode::Transparent);
        } else {
            self.pages.keyboard.choice = UsageCode::Transparent;
        }
    }
    /// The pending `choice` on every selected key, as a draft. The count is
    /// what the status line and the card report.
    pub(crate) fn apply_choice_to_selection(&mut self) -> usize {
        let slots: Vec<u8> = self.pages.keyboard.selection.slots().collect();
        let Some(layer) = self.pages.keyboard.layer.as_mut() else {
            self.note(false, t!("keyboard.apply.no_layer").into_owned());
            return 0;
        };
        let changed = apply_choice_to_selection(layer, &slots, self.pages.keyboard.choice);
        if changed == 0 {
            self.note(
                true,
                t!("keyboard.apply.already").into_owned(),
            );
        } else {
            self.note(
                true,
                t!(
                    "keyboard.apply.received",
                    count = changed,
                    label = crate::usage::slot_label(
                        self.pages.keyboard.choice.to_slot()
                    )
                )
                .into_owned(),
            );
        }
        changed
    }
    /// The slot at which the layout draws the board's own Fn key. The vendor
    /// refuses to remap it (`Fn按键无法修改`), so the confirm path checks this
    /// slot and refuses with the reason instead of writing a replacement.
    pub(crate) fn fn_slot(&self) -> Option<u8> {
        self.pages
            .keyboard
            .layout()
            .keys
            .iter()
            .find(|cap| cap.name == "Fn")
            .and_then(|cap| keygrid::slot_for_name(cap.name))
    }

    /// “Selecionar todas”: every slot the loaded layer addresses. Returns the
    /// count, for the status line.
    pub(crate) fn select_all_slots(&mut self) -> usize {
        let len = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer.slots.len())
            .unwrap_or(crate::keygrid::SLOT_COUNT);
        let count = self.pages.keyboard.selection.select_all(len);
        if let Some(primary) = self.pages.keyboard.selection.primary() {
            self.bind_cursor_to(primary);
        }
        count
    }

    /// “Cancelar seleção”: nothing selected, no cursor, neutral palette.
    pub(crate) fn clear_selection(&mut self) {
        self.pages.keyboard.selection.clear();
        self.pages.keyboard.selected_slot = None;
        self.pages.keyboard.choice = UsageCode::Transparent;
        self.pages.keyboard.drag = None;
    }

    /// Apply the palette's `choice` to one slot group, as a draft only.
    pub(crate) fn apply_choice_to_slots(&mut self, slots: &[u8]) -> usize {
        let Some(layer) = self.pages.keyboard.layer.as_mut() else {
            self.note(false, t!("keyboard.apply.no_layer").into_owned());
            return 0;
        };
        apply_choice_to_selection(layer, slots, self.pages.keyboard.choice)
    }

    /// Run one item of the floating key menu. Every arm edits the draft; the
    /// write stays behind the single Confirmar dialog.
    pub(crate) fn apply_key_menu(&mut self, item: KeyMenu) {
        match item {
            KeyMenu::ApplyHere(slot) => {
                let slots = self.menu_targets(slot);
                let changed = self.apply_choice_to_slots(&slots);
                if changed == 0 {
                    self.note(true, t!("keyboard.apply.already_short").into_owned());
                } else {
                    self.note(
                        true,
                        t!(
                            "keyboard.apply.received",
                            count = changed,
                            label = usage::slot_label(
                                self.pages.keyboard.choice.to_slot()
                            )
                        )
                        .into_owned(),
                    );
                }
            }
            KeyMenu::Disable(slot) | KeyMenu::Restore(slot) | KeyMenu::Paste(slot) => {
                let action = match item {
                    KeyMenu::Disable(_) => SlotAction::Clear,
                    KeyMenu::Restore(_) => SlotAction::Restore,
                    _ => SlotAction::Paste,
                };
                let slots = self.menu_targets(slot);
                if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                    let mut clipboard = self.pages.keyboard.slot_clipboard;
                    match apply_slot_action_many(layer, &slots, action, &mut clipboard) {
                        SlotEffect::Changed(text) => self.note(true, text),
                        SlotEffect::Copied(source) => self.note(
                            true,
                            t!("keyboard.slot.copied_choose_dest", source = source).into_owned(),
                        ),
                        SlotEffect::Select(next) => self.select_slot(next),
                        SlotEffect::Nothing(text) => self.note(false, text),
                    }
                    self.pages.keyboard.slot_clipboard = clipboard;
                }
            }
            KeyMenu::SelectAll => {
                let count = self.select_all_slots();
                self.note(
                    true,
                    t!(
                                "keyboard.selection.selected_count_note",
                                count = count
                            )
                            .into_owned(),
                );
            }
            KeyMenu::ClearSelection => {
                self.clear_selection();
                self.note(true, t!("keyboard.selection.cancelled_note").into_owned());
            }
        }
    }

    /// The slots a key-menu action lands on: the selection when the clicked key
    /// belongs to it, otherwise just the clicked key.
    fn menu_targets(&self, slot: u8) -> Vec<u8> {
        if self.pages.keyboard.selection.contains(slot) {
            self.pages.keyboard.selection.slots().collect()
        } else {
            vec![slot]
        }
    }

    /// The inventory of paths that exist in the repository but were never
    /// confirmed on hardware. It lives inside Sobre now; the top-bar switch is
    /// the only thing that unlocks them.
    pub(crate) fn advanced_inventory(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let rows: [(String, String); 4] = if debug {
            [
                (
                    t!("keyboard.inventory.keymap_title_debug").into_owned(),
                    t!("keyboard.inventory.keymap_note").into_owned(),
                ),
                (
                    t!("keyboard.inventory.light_title_debug").into_owned(),
                    t!("keyboard.inventory.light_note").into_owned(),
                ),
                (
                    t!("keyboard.inventory.macro_title_debug").into_owned(),
                    t!("keyboard.inventory.macro_note_debug").into_owned(),
                ),
                (
                    t!("keyboard.inventory.settings_title").into_owned(),
                    t!("keyboard.inventory.settings_note_debug").into_owned(),
                ),
            ]
        } else {
            [
                (
                    t!("keyboard.inventory.keymap_title").into_owned(),
                    t!("keyboard.inventory.keymap_note").into_owned(),
                ),
                (
                    t!("keyboard.inventory.light_title").into_owned(),
                    t!("keyboard.inventory.light_note").into_owned(),
                ),
                (
                    t!("keyboard.inventory.macro_title").into_owned(),
                    t!("keyboard.inventory.macro_note").into_owned(),
                ),
                (
                    t!("keyboard.inventory.settings_title").into_owned(),
                    t!("keyboard.inventory.settings_note").into_owned(),
                ),
            ]
        };
        for (index, (title, note)) in rows.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(widgets::strong(&theme, title.as_str(), theme.type_scale.body));
                widgets::pill(
                    ui,
                    &theme,
                    &t!("keyboard.inventory.unverified").into_owned(),
                    PillTone::Danger,
                );
            });
            ui.label(
                RichText::new(note.as_str())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add_space(theme.spacing.xs);
            if index == 0 {
                let can = self.advanced
                    && self.pages.backup.preview.is_some()
                    && !self.is_demo()
                    && self.job.is_none();
                if ui
                    .add_enabled(can, egui::Button::new(t!("keyboard.inventory.apply_backup").into_owned()))
                    .clicked()
                {
                    if let Some(preview) = self.pages.backup.preview.clone() {
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::Restore {
                                preview: preview.clone(),
                                keymap_only: true,
                            },
                            confirm_view_restore(&preview, true),
                        ));
                    }
                }
                if self.pages.backup.preview.is_none() {
                    ui.label(
                        RichText::new(t!("keyboard.inventory.read_backup_first").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
            } else if index == 2 {
                if ui.button(t!("keyboard.inventory.open_macro").into_owned()).clicked() {
                    self.tab = Tab::Macro;
                }
            } else if index == 3 {
                if ui.button(t!("keyboard.inventory.open_settings").into_owned()).clicked() {
                    self.tab = Tab::Settings;
                }
                if ui.button(t!("keyboard.inventory.open_mouse").into_owned()).clicked() {
                    self.tab = Tab::Mouse;
                }
            } else {
                let _ = ui.add_enabled(
                    false,
                    egui::Button::new(
                        t!("keyboard.inventory.unavailable").into_owned(),
                    ),
                );
            }
            ui.add_space(theme.spacing.md);
        }
    }
}

impl KeyboardPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.keyboard` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        // One snapshot per frame: every path that mutates the pending edit
        // (palette click, keycode field, discard, restore) lands in the same
        // undo stack without each of them having to remember to record.
        let before = self.edit_state();
        std::mem::swap(&mut app.pages.keyboard, self);
        app.keymap_page(ui);
        std::mem::swap(&mut app.pages.keyboard, self);
        let after = self.edit_state();
        if self.skip_history {
            self.skip_history = false;
        } else if before != after {
            self.history.record(before);
        }
        None
    }
}

/// The canvas interactions, asserted on the page that owns them.
///
/// A drag lives in `widgets::canvas`, but the *edit* it feeds is this page's, so
/// these tests drive the real `KeyboardPage` state: what undo restores, how far
/// the stack goes, and that the canvas starts neutral.
#[cfg(test)]
mod canvas_tests {
    use super::*;

    fn page() -> KeyboardPage {
        let mut page = KeyboardPage::default();
        page.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        page.selected_slot = Some(7);
        page.choice = UsageCode::Hid(0x04);
        page
    }

    fn paint_keymap_at(window: egui::Vec2) -> KeyboardPage {
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        app.select_slot(41);
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window));
        for _ in 0..3 {
            ctx.begin_pass(input.clone());
            egui::TopBottomPanel::top("teste-topo")
                .exact_height(46.0)
                .show(&ctx, |_ui| {});
            egui::TopBottomPanel::bottom("teste-rodape")
                .exact_height(30.0)
                .show(&ctx, |_ui| {});
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 8,
                }))
                .show(&ctx, |ui| app.show_keyboard(ui));
            let _ = ctx.end_pass();
        }
        app.pages.keyboard
    }

    /// Collect the filled rects egui actually painted. The plate and the caps
    /// are then identified by colour, never by recomputing the geometry under
    /// test, so a broken `Viewport` content size shows up in the measurements.
    fn collect_filled_rect(shape: &egui::Shape, out: &mut Vec<(egui::Color32, egui::Rect)>) {
        match shape {
            egui::Shape::Rect(rect) if rect.fill.a() > 0 => out.push((rect.fill, rect.rect)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_filled_rect(shape, out);
                }
            }
            _ => {}
        }
    }

    /// Paint one extracted layout with the real keymap chrome at 1440x960 and
    /// return the painted plate plus every painted cap-coloured rect.
    fn paint_canvas_padding(layout_index: usize) -> (egui::Rect, Vec<egui::Rect>) {
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.set_layout(layout_index);
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        let theme = app.theme;
        let cap_fills: Vec<egui::Color32> = [
            KeyLook::Rest,
            KeyLook::Hover,
            KeyLook::Selected,
            KeyLook::Dirty,
            KeyLook::Disabled,
            KeyLook::FnLayer,
            KeyLook::Pressed,
            KeyLook::Tested,
        ]
        .iter()
        .map(|look| keygrid::key_colors(&theme, *look).0)
        .collect();
        let ctx = egui::Context::default();
        theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 960.0),
        ));
        let (mut plate, mut caps) = (None, Vec::new());
        for _ in 0..3 {
            ctx.begin_pass(input.clone());
            egui::TopBottomPanel::top("padding-topo")
                .exact_height(46.0)
                .show(&ctx, |_ui| {});
            egui::TopBottomPanel::bottom("padding-rodape")
                .exact_height(30.0)
                .show(&ctx, |_ui| {});
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 8,
                }))
                .show(&ctx, |ui| app.show_keyboard(ui));
            let mut rects = Vec::new();
            for clipped in &ctx.end_pass().shapes {
                collect_filled_rect(&clipped.shape, &mut rects);
            }
            caps = rects
                .iter()
                .filter(|(fill, _)| cap_fills.contains(fill))
                .map(|(_, rect)| *rect)
                .collect();
            // Other panels share the sunken fill; the plate is the large one
            // that actually contains the painted caps.
            plate = rects
                .iter()
                .filter(|(fill, rect)| {
                    *fill == theme.palette.surface_sunken
                        && rect.width() > 200.0
                        && rect.height() > 80.0
                })
                .max_by_key(|(_, rect)| {
                    caps.iter()
                        .filter(|cap| rect.contains(cap.center()))
                        .count()
                })
                .map(|(_, rect)| *rect);
        }
        (plate.expect("a placa do teclado não foi pintada"), caps)
    }

    /// One cause, one fix: `Viewport::new` gets the caps' extreme sum
    /// (`min + max` per axis, scaled by the base metrics), which centres the
    /// caps despite the SVG's uneven margins. Measured at zoom 1 on 65% and 75%.
    #[test]
    fn the_canvas_keeps_the_plate_padding_on_all_four_sides() {
        let _locale_guard = crate::i18n::locale_test_lock();
        for (name, model) in [
            ("65%", "Keyboard_67_beat65"),
            ("75%", "Keyboard_87_EPOMAKER_X87A_HE75Mag"),
        ] {
            let index = crate::layouts::LAYOUTS
                .iter()
                .position(|layout| layout.model == model)
                .unwrap_or_else(|| panic!("layout {model} ausente"));
            let (plate, painted) = paint_canvas_padding(index);
            let caps: Vec<egui::Rect> = painted
                .into_iter()
                .filter(|cap| plate.contains(cap.center()))
                .collect();
            assert!(caps.len() > 40, "{name}: só {} capas pintadas", caps.len());
            let first = caps
                .iter()
                .min_by(|a, b| a.left().total_cmp(&b.left()))
                .unwrap();
            let last = caps
                .iter()
                .max_by(|a, b| a.right().total_cmp(&b.right()))
                .unwrap();
            let top = caps
                .iter()
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap();
            let bottom = caps
                .iter()
                .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
                .unwrap();
            let left = first.left() - plate.left();
            let right = plate.right() - last.right();
            let top_pad = top.top() - plate.top();
            let bottom_pad = plate.bottom() - bottom.bottom();
            let where_ = format!(
                "{name}: placa {plate:?}; capas {first:?} .. {last:?}, {top:?} .. {bottom:?}"
            );
            assert!(
                (left - right).abs() <= 1.0,
                "{where_}; esquerda {left:.1} px vs direita {right:.1} px"
            );
            assert!(
                (top_pad - bottom_pad).abs() <= 1.0,
                "{where_}; topo {top_pad:.1} px vs baixo {bottom_pad:.1} px"
            );
            assert!(
                left >= 10.0 && right >= 10.0 && top_pad >= 10.0 && bottom_pad >= 10.0,
                "{where_}; paddings {left:.1}/{right:.1}/{top_pad:.1}/{bottom_pad:.1} abaixo do mínimo"
            );
        }
    }

    #[test]
    fn the_right_rail_takes_the_real_leftover_column_and_keeps_every_child_inside() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let page = paint_keymap_at(egui::vec2(1440.0, 960.0));
        let fit = page.layout_fit;
        let rail_width = fit.rail_right - fit.rail_left;
        assert!(
            rail_width > 300.0,
            "a coluna do rail ficou com {rail_width:.1} px, a largura fixa que cortava o rail"
        );
        assert!(
            fit.rail_children_right >= fit.rail_left,
            "filho pintado antes da coluna: {:.1} < {:.1}",
            fit.rail_children_right,
            fit.rail_left
        );
        assert!(
            fit.rail_children_right <= fit.rail_right + 0.5,
            "um filho do rail termina em {:.1}, depois da coluna em {:.1}",
            fit.rail_children_right,
            fit.rail_right
        );
        // The legend's 4th line sits inside the rail's clip, not on its edge.
        assert!(fit.legend_bottom > fit.rail_top, "{fit:?}");
        assert!(
            fit.legend_bottom <= fit.rail_limit + 0.5,
            "a legenda termina em {:.1}, além da área do rail {:.1}",
            fit.legend_bottom,
            fit.rail_limit
        );
    }

    /// Type one edit and record it the way `KeyboardPage::ui` does.
    fn edit(page: &mut KeyboardPage, choice: UsageCode) {
        let before = page.edit_state();
        page.choice = choice;
        page.history.record(before);
    }

    #[test]
    fn cap_numbers_are_only_returned_when_the_toggle_is_on() {
        use royuan_codec::magnetic::MagneticModel;
        let reading = crate::magnetic_page::MagneticReading::fixture(MagneticModel::HE65_V2);
        let mut page = page();
        page.show_cap_numbers = false;
        assert_eq!(page.travel_rt_for(Some(&reading), 7), (None, None));
        page.show_cap_numbers = true;
        let (travel, rt) = page.travel_rt_for(Some(&reading), 7);
        assert!(travel.is_some(), "sem travel com a leitura e o toggle ligados");
        assert!(rt.is_some(), "sem RT com a leitura e o toggle ligados");
        assert_eq!(page.travel_rt_for(None, 7), (None, None), "sem leitura, nada");
    }

    /// Every text the keyboard grid paints, so a cap number can be found
    /// without the rail/editor text of the whole page getting in the way.
    fn painted_key_texts(app: &mut GuiApp, window: egui::Vec2) -> Vec<String> {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window));
        let mut out = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(input.clone());
            egui::CentralPanel::default().show(&ctx, |ui| {
                app.keyboard(ui, None, window.x);
            });
            let output = ctx.end_pass();
            out.clear();
            for clipped in &output.shapes {
                collect_key_text(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn collect_key_text(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_key_text(shape, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn magnetic_cap_numbers_stay_on_the_magnetic_editor_tab() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use royuan_codec::magnetic::MagneticModel;
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        app.pages.magnetic.load_fixture(MagneticModel::HE65_V2);
        app.pages.keyboard.show_cap_numbers = true;
        app.select_slot(7);

        // ANTES: a leitura magnética em cache pintava T/RT na tecla
        // selecionada em qualquer sub-aba. DEPOIS: só na aba magnética.
        app.pages.keyboard.editor_tab = EditorTab::Custom;
        let custom = painted_key_texts(&mut app, egui::vec2(1000.0, 720.0));
        assert!(
            !custom
                .iter()
                .any(|text| text.starts_with("T ") || text.starts_with("RT ")),
            "a sub-aba Teclas personalizadas herdou T/RT da leitura magnética: {custom:?}"
        );

        // Controle positivo: na aba magnética a tecla 7 selecionada mostra os
        // dois valores da fixture.
        app.pages.keyboard.editor_tab = EditorTab::Magnetic;
        let magnetic = painted_key_texts(&mut app, egui::vec2(1000.0, 720.0));
        assert!(
            magnetic.iter().any(|text| text.starts_with("T ")),
            "sem T na aba magnética: {magnetic:?}"
        );
        assert!(
            magnetic.iter().any(|text| text.starts_with("RT ")),
            "sem RT na aba magnética: {magnetic:?}"
        );
    }

    #[test]
    fn the_guided_disable_counts_only_the_keys_the_draft_cleared() {
        let mut page = page();
        // A tecla 7 tem função na captura; a 8 também.
        let before = disabled_by_draft(page.layer.as_ref().unwrap());
        assert!(
            before.is_empty(),
            "o rascunho nasce igual à leitura: {before:?}"
        );

        // Limpar a 7 e a 8 pelo fluxo guiado (SlotAction::Clear).
        let mut clipboard = None;
        let effect = apply_slot_action_many(
            page.layer.as_mut().unwrap(),
            &[7, 8],
            SlotAction::Clear,
            &mut clipboard,
        );
        assert!(
            matches!(effect, SlotEffect::Changed(ref text) if text.contains("2 tecla(s)")),
            "{effect:?}"
        );
        assert_eq!(disabled_by_draft(page.layer.as_ref().unwrap()), vec![7, 8]);

        // O "item desabilitado atual" nomeia as teclas pelo valor lido.
        let line = disabled_item_line(page.layer.as_ref());
        assert!(line.contains("tecla 7"), "{line}");
        assert!(line.contains("tecla 8"), "{line}");
        // Uma tecla que já vinha vazia não entra na lista.
        if let Some(layer) = page.layer.as_mut() {
            layer.slots[9] = KeySlot::None;
            layer.original[9] = KeySlot::None;
        }
        assert_eq!(disabled_by_draft(page.layer.as_ref().unwrap()), vec![7, 8]);
        // Sem leitura, a linha diz que o mapa não foi lido em vez de inventar.
        assert!(disabled_item_line(None).contains("ainda não lido"));
    }

    #[test]
    fn the_three_disable_instructions_are_numbered_and_the_scope_is_named() {
        assert_eq!(DISABLE_STEPS.len(), 3);
        for (index, step) in DISABLE_STEPS.iter().enumerate() {
            assert!(
                step.starts_with(&format!("{}.", index + 1)),
                "passo fora de ordem: {step}"
            );
        }
        assert!(DISABLE_STEPS[1].contains("Desabilitar a tecla"));
        assert!(DISABLE_STEPS[2].contains("Restaurar o valor lido"));

        assert_eq!(
            clear_scope_line(&[5, 9]),
            "Limpar a função de 2 tecla(s): 5, 9"
        );
        assert!(clear_scope_line(&[]).contains("nenhuma tecla no escopo"));
        let many: Vec<u8> = (0..10).collect();
        assert!(clear_scope_line(&many).contains("e mais 2"));
    }

    #[test]
    fn the_disable_key_page_carries_the_guided_flow_not_just_the_menu_item() {
        let source = include_str!("keyboard.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(source.contains("fn disable_key_page"));
        assert!(source.contains("CustomSub::DisableKey => self.disable_key_page(ui)"));
        assert!(source.contains("keyboard.disable.confirm_clean"));
        assert!(source.contains("disabled_item_line"));
        assert!(source.contains("disable_armed"));
        // The flow left the slot bar: it is not drawn as an accordion any more.
        assert!(!source.contains("Desabilitar tecla (passo a passo)"));
    }

    #[test]
    fn reset_key_needs_a_loaded_layer_and_a_selected_key() {
        let layer = LayerView::from_bytes(Source::Capture, 0, &layout::real_read());
        assert!(!reset_key_enabled(None, Some(7)), "sem mapa, nada a restaurar");
        assert!(!reset_key_enabled(Some(&layer), None), "sem tecla, botão cinza");
        // A selected key enables the button even before the draft diverges: the
        // vendor's button is grey only when no key is chosen.
        assert!(reset_key_enabled(Some(&layer), Some(7)));
        // And the action itself only changes a key that diverges.
        let mut draft = layer.clone();
        draft.slots[7] = KeySlot::None;
        let mut clipboard = None;
        let effect = apply_slot_action_many(&mut draft, &[7], SlotAction::Restore, &mut clipboard);
        assert!(
            matches!(effect, SlotEffect::Changed(ref text) if text.contains("tecla 7")),
            "{effect:?}"
        );
        assert_eq!(draft.slots[7], layer.slots[7]);
    }

    #[test]
    fn every_assignable_function_is_a_value_the_slot_write_already_carries() {
        let entries = GuiApp::assignable_functions();
        assert!(entries.len() > 10, "a lista de funções veio curta: {}", entries.len());
        for (group, name, code) in entries {
            assert!(!name.is_empty(), "{group}: nome vazio");
            let bytes = code.bytes();
            assert!(
                bytes != [0, 0, 0, 0],
                "{group} · {name} carrega o slot transparente"
            );
            // Every entry round-trips through the same 4-byte slot the single
            // key write uses; none of them invents a new frame.
            assert_eq!(bytes.len(), 4);
        }
    }

    /// The clean screen, as source: the pieces that must exist in the layout and
    /// the protocol text that must not leak outside the diagnostic gate.
    #[test]
    fn the_keyboard_layout_matches_the_vendor_sections() {
        let source = include_str!("keyboard.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        // O primeiro item da navegação é o de combos, agora em pt-BR; o termo
        // do fornecedor sobrevive só no tooltip.
        assert!(source.contains("\"Combo de teclas\""));
        assert!(source.contains("\"Combo Keys\""));
        assert!(source.contains("keyboard.header.hint"));
        // O botão de restaurar e o atalho de calibração vivem no rail
        // (slice 1: os rótulos saíram dos literais para as chaves t!()).
        assert!(source.contains("keyboard.reset_key"));
        assert!(source.contains("keyboard.rail.reset_hover"));
        assert!(source.contains("keyboard.travel_calibration"));
        // The three legend names of the original, now as t!() keys.
        assert!(source.contains("keyboard.legend.changed"));
        assert!(source.contains("keyboard.legend.disabled"));
        assert!(source.contains("keyboard.legend.switch_type"));
        // The advanced tab leads with the parameterised key types, and the
        // SnapKey panel is behind the diagnostic gate.
        assert!(source.contains("fn advanced_editor"));
        let advanced = source
            .split("pub(crate) fn advanced_editor")
            .nth(1)
            .unwrap_or("");
        let first_form = advanced.find("self.advanced_key_form(ui)").unwrap_or(usize::MAX);
        let snapkey = advanced.find("self.snapkey_editor(ui)").unwrap_or(usize::MAX);
        assert!(first_form < snapkey, "o formulário avançado vem antes do SnapKey");
    }

    #[test]
    fn undo_restores_the_previous_choice_and_redo_replays_it() {
        let mut page = page();
        edit(&mut page, UsageCode::Hid(0x05));
        assert_eq!(page.choice, UsageCode::Hid(0x05));
        assert!(page.history.can_undo());

        let message = page.undo_edit().expect("há um passo para desfazer");
        assert!(message.contains("tecla 7"), "{message}");
        assert_eq!(
            page.choice,
            UsageCode::Hid(0x04),
            "voltou ao valor de antes"
        );
        assert!(page.skip_history, "o passo restaurado não volta à pilha");
        page.skip_history = false;

        assert!(page.redo_edit().is_some());
        assert_eq!(page.choice, UsageCode::Hid(0x05), "refez a mesma edição");
        assert!(page.skip_history);
    }

    #[test]
    fn undo_also_restores_a_discarded_layer() {
        let mut page = page();
        // One edit, then the discard button: the undo step is the state the
        // discard is about to throw away.
        if let Some(layer) = page.layer.as_mut() {
            layer.slots[7] = KeySlot::Hid { usage: 0x06 };
        }
        let edited = page.edit_state();
        page.history.record(edited);
        if let Some(layer) = page.layer.as_mut() {
            layer.slots = layer.original.clone();
        }
        assert!(
            !page.layer.as_ref().unwrap().dirty(),
            "o descarte limpou a camada"
        );
        assert!(page.undo_edit().is_some());
        let layer = page.layer.as_ref().expect("camada");
        assert_eq!(
            layer.slots[7],
            KeySlot::Hid { usage: 0x06 },
            "a edição descartada volta"
        );
    }

    #[test]
    fn the_undo_stack_stops_at_its_limit() {
        let mut page = page();
        for step in 0..(canvas::history::DEFAULT_LIMIT + 6) {
            let choice = if step % 2 == 0 {
                UsageCode::Hid(0x05)
            } else {
                UsageCode::Hid(0x06)
            };
            edit(&mut page, choice);
        }
        assert_eq!(page.history.len(), canvas::history::DEFAULT_LIMIT);
        let mut steps = 0;
        while page.undo_edit().is_some() {
            steps += 1;
            page.skip_history = false;
        }
        assert_eq!(steps, canvas::history::DEFAULT_LIMIT, "nem um passo a mais");
        assert!(!page.history.can_undo());
    }

    #[test]
    fn an_empty_history_does_not_move_the_edit() {
        let mut page = page();
        let before = page.edit_state();
        assert!(page.undo_edit().is_none());
        assert!(page.redo_edit().is_none());
        assert_eq!(page.edit_state(), before);
    }

    #[test]
    fn undo_also_steps_the_multi_key_selection_back() {
        let mut page = page();
        page.selection.set(7);
        page.selection.extend([13, 19]);
        let edited = page.edit_state();
        page.history.record(edited);
        // A plain click collapses the set to one key, which is an edit too.
        page.selection.set(25);
        assert_eq!(page.selection.len(), 1);
        assert!(page.undo_edit().is_some());
        assert_eq!(
            page.selection.slots().collect::<Vec<_>>(),
            vec![7, 13, 19],
            "o grupo inteiro volta, não só o cursor"
        );
        assert_eq!(page.selection.primary(), Some(7));
    }

    #[test]
    fn the_measured_knob_zones_exist_only_where_the_record_publishes_them() {
        let zones = knob_zones_for_pair(KNOB_ZONE_USB.0, KNOB_ZONE_USB.1)
            .expect("o par medido publica as três zonas");
        assert_eq!(zones.len(), 3);
        assert_eq!(
            zones.iter().map(|spec| spec.consumer).collect::<Vec<_>>(),
            vec![0x00EA, 0x00E2, 0x00E9]
        );
        // A pair whose record does not declare a knob, and a pair that declares
        // one but publishes no zone list, both say so instead of guessing.
        let absent = knob_zones_for_pair(0x0000, 0x0000).expect_err("par desconhecido");
        assert!(absent.contains("não declara knob"), "{absent}");
    }

    #[test]
    fn enter_confirms_and_escape_cancels_the_inline_field() {
        assert_eq!(
            inline_key(true, false, true, false),
            Some(InlineKey::Confirm)
        );
        assert_eq!(
            inline_key(false, true, false, true),
            Some(InlineKey::Cancel)
        );
        // Escape after the field lost focus is still the field's cancel: egui
        // surrenders focus in the same frame. A plain lost focus (click
        // elsewhere) confirms nothing by itself.
        assert_eq!(
            inline_key(true, false, false, true),
            Some(InlineKey::Cancel)
        );
        assert_eq!(inline_key(false, false, false, true), None);
        assert_eq!(inline_key(true, false, false, false), None);
        assert_eq!(inline_key(false, true, true, false), None);
    }

    #[test]
    fn the_page_reads_the_canvas_keys_from_the_frame() {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Plus,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        input.events.push(egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut seen = Vec::new();
        ctx.begin_pass(input);
        egui::CentralPanel::default().show(&ctx, |ui| {
            seen.push(keyboard_canvas_command(ui));
            seen.push(keyboard_canvas_command(ui));
            seen.push(keyboard_canvas_command(ui));
        });
        let _ = ctx.end_pass();
        assert_eq!(seen[0], Some(canvas::CanvasCommand::ZoomIn));
        assert_eq!(seen[1], Some(canvas::CanvasCommand::PanLeft));
        assert_eq!(seen[2], None, "a tecla consumida não dispara duas vezes");
    }

    /// The interactions only count if the pages call them: a source scan keeps
    /// a future refactor from dropping the wiring while the unit tests of
    /// `widgets::canvas` stay green.
    #[test]
    fn every_canvas_interaction_is_reached_from_a_page() {
        let keyboard = include_str!("keyboard.rs");
        for needle in [
            "canvas::suppress_context_menu",
            "canvas::zoom_bar",
            "canvas_zoom.wheel",
            "canvas_pan",
            "undo_edit",
            "redo_edit",
        ] {
            assert!(keyboard.contains(needle), "keyboard.rs não usa {needle}");
        }
        // A aba Iluminação pinta **uma** tecla por clique (o editor da tecla
        // selecionada); o traço livre continua na aba Tela (`perkey_ink`), então
        // aqui o que precisa estar ligado é a seleção e a cor.
        let light = include_str!("light_page.rs");
        for needle in ["canvas::color_picker", "canvas::number_field", "luz-tecla"] {
            assert!(light.contains(needle), "light_page.rs não usa {needle}");
        }
        let magnetic = include_str!("magnetic_page.rs");
        assert!(
            magnetic.contains("canvas::dks_strip"),
            "a régua de DKS não está ligada"
        );
        let macro_page = include_str!("macro_page.rs");
        assert!(
            macro_page.contains("canvas::pager_row"),
            "a lista de macros não pagina"
        );
        assert!(
            macro_page.contains("canvas::recorder::capture"),
            "o gravador não é chamado pela aba Macro"
        );
    }

    #[test]
    fn the_canvas_starts_at_one_to_one_and_centred() {
        let page = KeyboardPage::default();
        assert_eq!(page.canvas_zoom.level(), 1);
        assert!((page.canvas_zoom.scale() - 1.0).abs() < f32::EPSILON);
        assert_eq!(page.canvas_pan.offset, Vec2::ZERO);
        assert!(page.history.is_empty());
        assert!(!page.skip_history);
    }

    /// The whole keyboard page, unlike `painted_key_texts`, includes the
    /// navigation rail and the editor sub-pages — the copy the user actually
    /// reads at 1440×960.
    fn keyboard_app() -> GuiApp {
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        app
    }

    fn paint_keyboard_texts(app: &mut GuiApp, window: egui::Vec2) -> Vec<String> {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window));
        let mut out = Vec::new();
        for _ in 0..3 {
            ctx.begin_pass(input.clone());
            egui::CentralPanel::default().show(&ctx, |ui| app.show_keyboard(ui));
            let full = ctx.end_pass();
            out.clear();
            for clipped in &full.shapes {
                collect_key_text(&clipped.shape, &mut out);
            }
        }
        out
    }

    #[test]
    fn keyboard_nav_and_action_labels_are_portuguese_on_paint() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = keyboard_app();
        app.pages.keyboard.editor_tab = EditorTab::Custom;
        for (sub, pt, vendor) in [
            (CustomSub::ComboKeys, "Combo de teclas", "Combo Keys"),
            (CustomSub::KeyScheme, "Esquema de teclas", "Key Scheme"),
            (CustomSub::Functions, "Funções", "Functions"),
            (CustomSub::DisableKey, "Desabilitar tecla", "Disable Key"),
        ] {
            app.pages.keyboard.custom_sub = sub;
            let texts = paint_keyboard_texts(&mut app, egui::vec2(1440.0, 960.0));
            assert!(
                texts.iter().any(|text| text == pt),
                "{sub:?}: rótulo pt-BR {pt:?} ausente: {texts:?}"
            );
            assert!(
                !texts.iter().any(|text| text == vendor),
                "{sub:?}: termo do fornecedor {vendor:?} vazou para a pintura: {texts:?}"
            );
        }

        app.pages.keyboard.editor_tab = EditorTab::Advanced;
        let texts = paint_keyboard_texts(&mut app, egui::vec2(1440.0, 960.0));
        for pt in ["Restaurar tecla", "Restaurar tecla lida", "Estendido"] {
            assert!(
                texts.iter().any(|text| text == pt),
                "ação avançada {pt:?} ausente na pintura: {texts:?}"
            );
        }
        for vendor in ["Reset Key", "Restore Key", "Extended (HID estendido)"] {
            assert!(
                !texts.iter().any(|text| text == vendor),
                "termo do fornecedor {vendor:?} vazou para a pintura: {texts:?}"
            );
        }
    }

    #[test]
    fn matrix_chips_name_the_transparent_state_and_never_end_in_a_lone_dash() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = keyboard_app();
        app.pages.keyboard.editor_tab = EditorTab::Advanced;
        let texts = paint_keyboard_texts(&mut app, egui::vec2(1440.0, 960.0));
        let chips: Vec<&String> = texts
            .iter()
            .filter(|text| {
                let text = text.trim_start();
                text.chars().next().is_some_and(|c| c.is_ascii_digit()) && text.contains('·')
            })
            .collect();
        assert!(chips.len() >= 8, "a matriz pintou poucos chips: {chips:?}");
        let lone_dash: Vec<&&String> = chips
            .iter()
            .filter(|text| text.trim_end().ends_with('—'))
            .collect();
        assert!(
            lone_dash.is_empty(),
            "chip com travessão solto: {lone_dash:?}"
        );
        assert!(
            chips.iter().any(|text| text.contains("· transparente")),
            "nenhum chip diz o estado transparente: {chips:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("legenda") && text.contains("transparente")),
            "a legenda curta da matriz não foi pintada: {texts:?}"
        );
    }

    /// egui paints a solid scrollbar as two rects: the track in
    /// `extreme_bg_color` and the handle in the inactive `fg_stroke`. Counting
    /// the track is counting the affordance that used to show on a short rail.
    fn count_rail_scroll_tracks(shapes: &[egui::epaint::ClippedShape]) -> usize {
        fn count(shape: &egui::Shape, out: &mut usize) {
            match shape {
                egui::Shape::Rect(rect) => {
                    let width = rect.rect.width();
                    if rect.fill == Color32::from_rgb(0xF1, 0xF1, 0xF1)
                        && (8.0..10.0).contains(&width)
                        && rect.rect.height() >= 24.0
                    {
                        *out += 1;
                    }
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        count(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = 0;
        for clipped in shapes {
            count(&clipped.shape, &mut out);
        }
        out
    }

    fn paint_rail_scroll(lines: usize, id: &'static str) -> usize {
        let ctx = egui::Context::default();
        let app = keyboard_app();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 960.0),
        ));
        let mut bars = 0;
        for frame in 0..10 {
            input.time = Some(frame as f64 * 0.1);
            ctx.begin_pass(input.clone());
            egui::CentralPanel::default().show(&ctx, |ui| {
                ui.set_max_width(320.0);
                keyboard_rail_scroll(id, 160.0).show(ui, |ui| {
                    ui.vertical(|ui| {
                        for line in 0..lines {
                            ui.label(format!("linha {line}"));
                        }
                    });
                });
            });
            bars = count_rail_scroll_tracks(&ctx.end_pass().shapes);
        }
        bars
    }

    #[test]
    fn keyboard_rail_scrollbar_only_paints_when_the_content_overflows() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // A configuração do rail não pode derivar para `AlwaysVisible`, como a
        // navegação à esquerda: ela é explícita na tela de teclado.
        let source = include_str!("keyboard.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(
            source.contains("ScrollBarVisibility::VisibleWhenNeeded"),
            "a scroll area do rail perdeu a visibilidade explícita"
        );
        assert!(
            source.contains("keyboard_rail_scroll(\"legenda-teclado\", rail_height)"),
            "a tela não usa a scroll area medida"
        );
        // ANTES: a barra aparecia com o rail quase vazio. DEPOIS: o mesmo
        // ScrollArea só pinta a trilha quando o conteúdo passa da altura.
        let short_bars = paint_rail_scroll(2, "rail-curto-teste");
        assert_eq!(short_bars, 0, "conteúdo curto pintou {short_bars} trilhas");

        let long_bars = paint_rail_scroll(40, "rail-longo-teste");
        assert!(long_bars >= 1, "conteúdo longo não pintou a trilha da barra");
    }
}

#[cfg(test)]
mod slot_menu_tests {
    use super::*;

    /// Uma camada de 128 slots: A, B, C e o resto apagado.
    fn layer() -> LayerView {
        let mut bytes = Vec::with_capacity(128 * 4);
        for (index, usage) in [0x04u8, 0x05, 0x06].into_iter().enumerate() {
            let _ = index;
            bytes.extend_from_slice(&KeySlot::Hid { usage }.encode());
        }
        while bytes.len() < 128 * 4 {
            bytes.extend_from_slice(&KeySlot::None.encode());
        }
        LayerView::from_bytes(Source::Capture, 0, &bytes)
    }

    #[test]
    fn clear_restore_copy_and_paste_change_only_the_draft() {
        let mut layer = layer();
        let mut clipboard = None;
        assert_eq!(layer.slots[0], KeySlot::Hid { usage: 0x04 });
        // Copiar não muda byte nenhum.
        assert_eq!(
            apply_slot_action(&mut layer, 0, SlotAction::Copy, &mut clipboard),
            SlotEffect::Copied(0)
        );
        assert_eq!(clipboard, Some(0));
        assert_eq!(layer.slots[0], layer.original[0]);
        // Colar em outra tecla copia o rascunho, não a placa.
        match apply_slot_action(&mut layer, 1, SlotAction::Paste, &mut clipboard) {
            SlotEffect::Changed(text) => assert!(text.contains("tecla 1"), "{text}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(layer.slots[1], KeySlot::Hid { usage: 0x04 });
        assert!(layer.dirty(), "o rascunho divergiu da leitura");
        // Desabilitar e restaurar.
        assert!(matches!(
            apply_slot_action(&mut layer, 1, SlotAction::Clear, &mut clipboard),
            SlotEffect::Changed(_)
        ));
        assert_eq!(layer.slots[1], KeySlot::None);
        assert!(matches!(
            apply_slot_action(&mut layer, 1, SlotAction::Restore, &mut clipboard),
            SlotEffect::Changed(_)
        ));
        assert_eq!(layer.slots[1], KeySlot::Hid { usage: 0x05 });
        // Sem nada copiado, colar não inventa função.
        clipboard = None;
        assert!(matches!(
            apply_slot_action(&mut layer, 1, SlotAction::Paste, &mut clipboard),
            SlotEffect::Nothing(_)
        ));
        assert_eq!(layer.slots[1], KeySlot::Hid { usage: 0x05 });
    }

    #[test]
    fn copy_and_paste_edit_the_same_slot_are_guarded() {
        let mut layer = layer();
        let mut clipboard = Some(2);
        // Colar da própria tecla é recusado pelo estado do menu.
        assert!(!SlotAction::Paste.enabled(Some(&layer), Some(2), clipboard));
        assert!(SlotAction::Paste.enabled(Some(&layer), Some(1), clipboard));
        assert!(SlotAction::Copy.enabled(Some(&layer), Some(1), clipboard));
        // Desabilitar uma tecla já apagada fica desabilitado no menu.
        assert!(!SlotAction::Clear.enabled(Some(&layer), Some(9), clipboard));
        assert!(SlotAction::Clear.enabled(Some(&layer), Some(0), clipboard));
        // Restaurar só com divergência.
        assert!(!SlotAction::Restore.enabled(Some(&layer), Some(0), clipboard));
        layer.slots[0] = KeySlot::None;
        assert!(SlotAction::Restore.enabled(Some(&layer), Some(0), clipboard));
        clipboard = None;
        assert!(!SlotAction::Paste.enabled(Some(&layer), Some(1), clipboard));
    }

    #[test]
    fn next_dirty_walks_the_draft_and_wraps() {
        let mut layer = layer();
        let mut clipboard = None;
        assert!(matches!(
            apply_slot_action(&mut layer, 0, SlotAction::NextDirty, &mut clipboard),
            SlotEffect::Nothing(_)
        ));
        layer.slots[5] = KeySlot::Hid { usage: 0x1D };
        assert_eq!(
            apply_slot_action(&mut layer, 0, SlotAction::NextDirty, &mut clipboard),
            SlotEffect::Select(5)
        );
        // De 5, a próxima alterada é a mesma 5 depois da volta completa.
        assert_eq!(
            apply_slot_action(&mut layer, 5, SlotAction::NextDirty, &mut clipboard),
            SlotEffect::Select(5)
        );
        layer.slots[127] = KeySlot::Hid { usage: 0x06 };
        assert_eq!(
            apply_slot_action(&mut layer, 5, SlotAction::NextDirty, &mut clipboard),
            SlotEffect::Select(127)
        );
    }

    #[test]
    fn a_bulk_action_applies_to_every_selected_key_and_reports_the_count() {
        let mut layer = layer();
        let mut clipboard = None;
        let slots = [0u8, 1, 2];
        let before: Vec<KeySlot> = slots
            .iter()
            .map(|slot| layer.slots[*slot as usize])
            .collect();
        let effect = apply_slot_action_many(&mut layer, &slots, SlotAction::Clear, &mut clipboard);
        match effect {
            SlotEffect::Changed(text) => assert!(text.contains("3 tecla(s)"), "{text}"),
            other => panic!("esperava Changed, veio {other:?}"),
        }
        for slot in slots {
            assert_eq!(layer.slots[slot as usize], KeySlot::None);
        }
        // Restaurar devolve as três ao valor lido.
        let effect =
            apply_slot_action_many(&mut layer, &slots, SlotAction::Restore, &mut clipboard);
        assert!(matches!(effect, SlotEffect::Changed(text) if text.contains("3 tecla(s)")));
        for (slot, original) in slots.iter().zip(before) {
            assert_eq!(layer.slots[*slot as usize], original);
        }
        // Colar leva o valor copiado às três, sem tocar na tecla de origem.
        clipboard = Some(0);
        let source = layer.slots[0];
        let effect = apply_slot_action_many(&mut layer, &[1, 2], SlotAction::Paste, &mut clipboard);
        assert!(matches!(effect, SlotEffect::Changed(text) if text.contains("2 tecla(s)")));
        assert_eq!(layer.slots[1], source);
        assert_eq!(layer.slots[2], source);
    }

    #[test]
    fn one_choice_reaches_the_whole_selection_as_a_draft_only() {
        let mut layer = layer();
        let original_layer = layer.clone();
        let changed = apply_choice_to_selection(&mut layer, &[7, 13, 19], UsageCode::Hid(0x1D));
        assert_eq!(changed, 3);
        for slot in [7u8, 13, 19] {
            assert_eq!(layer.slots[slot as usize], KeySlot::Hid { usage: 0x1D });
        }
        // Tudo o que mudou veio do rascunho: o valor lido segue intacto.
        assert_eq!(layer.original, original_layer.original);
        // Rodar de novo não muda nada (o contador diz zero).
        assert_eq!(
            apply_choice_to_selection(&mut layer, &[7, 13, 19], UsageCode::Hid(0x1D)),
            0
        );
    }

    #[test]
    fn the_profile_switch_key_lands_in_the_slot_as_a_firmware_keycode() {
        use crate::keycode_picker::ProfileSwitch;

        let mut layer = LayerView::from_bytes(Source::Capture, 0, &layout::real_read());
        let before = layer.slots[7];
        let choice = ProfileSwitch::Up.choice().expect("perfil + no catálogo");
        layer.slots[7] = choice.to_slot();
        assert_eq!(layer.slots[7].encode(), [0x08, 0x00, 0x01, 0x00]);
        assert_ne!(layer.slots[7], before);
        assert!(layer.dirty(), "a troca de perfil entra como rascunho");
        // A escrita é o mesmo slot único de qualquer tecla: o plano não ganha
        // um caminho novo por ser um keycode de firmware.
        assert_eq!(
            crate::keycode_picker::name_for_slot(layer.slots[7]).map(|keycode| keycode.name),
            Some(ProfileSwitch::Up.keycode().expect("nome").name)
        );
    }

    #[test]
    fn the_page_selection_keeps_the_cursor_and_the_grid_in_step() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        app.select_slot(7);
        assert_eq!(app.pages.keyboard.selection.len(), 1);
        app.toggle_slot_selection(13);
        app.toggle_slot_selection(19);
        assert_eq!(app.pages.keyboard.selection.len(), 3);
        assert_eq!(app.pages.keyboard.selected_slot, Some(19));
        assert!(app.pages.keyboard.selection.contains(7));
        // Remove o cursor: o primário volta para o menor membro.
        app.toggle_slot_selection(19);
        assert_eq!(app.pages.keyboard.selected_slot, Some(7));
        assert_eq!(app.pages.keyboard.selection.len(), 2);
    }
}

#[cfg(test)]
mod page_height_tests {
    // The page's vertical budget, as numbers.
    //!
    // These tests never look at a screenshot: they exercise the one function the
    // page uses to divide the window between the keyboard plate and the editor
    // card. A zero, negative or infinite panel height, or a canvas with no
    // ceiling, fails here before it can be seen in a window.

    use super::*;

    /// The band a window of `height` pixels gives the keymap page: window minus
    /// the top bar, the status bar and the dense control strip. Measured against
    /// the window, not against `available_height()` (which is infinite inside the
    /// vertical scroll area).
    fn band(window_height: f32) -> f32 {
        window_height - 40.0 - 26.0 - 44.0
    }

    /// The plate the current layout produces at the row's widest keyboard.
    fn natural_at_full_width() -> f32 {
        plate_height(700.0, 746.0, 236.0, 16.0)
    }

    #[test]
    fn the_editor_keeps_its_floor_in_the_default_1440x960_window() {
        let split = keymap_split(band(960.0), natural_at_full_width());
        assert!(
            split.editor >= EDITOR_MIN_HEIGHT,
            "o painel herdou menos que o piso: {split:?}"
        );
        assert!(split.keyboard > 0.0, "o teclado sumiu: {split:?}");
        assert!(
            split.editor > split.keyboard,
            "no 960 o painel tem de ficar com a maior metade: {split:?}"
        );
        // The plate, the strip the column carries under it, the tab strip and
        // the panel are exactly the band: no clipped panel and no dead gap.
        let total =
            split.keyboard + CANVAS_STRIP_HEIGHT + KEYMAP_TAB_CHROME + split.editor;
        assert!(
            (total - band(960.0)).abs() < 0.01,
            "chapa + faixa do canvas + abas + painel = {total}, faixa = {}",
            band(960.0)
        );
    }

    #[test]
    fn a_tall_window_caps_the_keyboard_instead_of_letting_it_grow() {
        let short = keymap_split(band(960.0), natural_at_full_width());
        let tall = keymap_split(band(1600.0), natural_at_full_width());
        let absurd = keymap_split(100_000.0, 10_000.0);
        assert!(short.keyboard <= tall.keyboard + 0.01);
        assert!(tall.keyboard <= KEYBOARD_MAX_HEIGHT + 0.01, "{tall:?}");
        assert_eq!(
            absurd.keyboard, KEYBOARD_MAX_HEIGHT,
            "o teto do canvas não foi respeitado: {absurd:?}"
        );
        assert!(
            absurd.editor.is_finite() && absurd.editor > 0.0,
            "painel com altura infinita é o defeito original: {absurd:?}"
        );
    }

    #[test]
    fn a_panel_never_gets_zero_negative_or_infinite_height() {
        for share in [f32::NEG_INFINITY, -500.0, -1.0, 0.0, 1.0] {
            assert!(
                editor_panel_height(share) >= EDITOR_MIN_HEIGHT,
                "share {share} virou painel de {}",
                editor_panel_height(share)
            );
        }
        assert_eq!(editor_panel_height(f32::INFINITY), EDITOR_MIN_HEIGHT);
        for window in [f32::NEG_INFINITY, -200.0, 0.0, 100.0, 300.0] {
            let split = keymap_split(band(window), natural_at_full_width());
            assert!(split.editor >= EDITOR_MIN_HEIGHT, "{window}: {split:?}");
            assert!(
                split.keyboard >= 0.0 && split.keyboard.is_finite(),
                "{window}: {split:?}"
            );
            assert!(split.editor.is_finite(), "{window}: {split:?}");
        }
    }

    #[test]
    fn the_short_window_shrinks_the_plate_instead_of_pushing_the_tabs_out() {
        // 1024×680: the band cannot hold the natural plate plus the panel, so the
        // plate gives way — it never grows past what the editor leaves.
        let split = keymap_split(band(680.0), natural_at_full_width());
        assert!(split.keyboard < natural_at_full_width(), "{split:?}");
        assert!(split.editor >= EDITOR_MIN_HEIGHT, "{split:?}");
        let width = width_for_plate(split.keyboard, 746.0, 236.0, 16.0);
        assert!(width > 0.0 && width.is_finite());
        assert!(
            (plate_height(width, 746.0, 236.0, 16.0) - split.keyboard).abs() <= 0.5,
            "a largura escolhida não produz a altura que o split reservou"
        );
    }

    #[test]
    fn the_width_cap_and_the_plate_height_are_the_same_constraint() {
        for width in [360.0, 480.0, 700.0] {
            let height = plate_height(width, 746.0, 236.0, 16.0);
            let back = width_for_plate(height, 746.0, 236.0, 16.0);
            assert!((back - width).abs() < 0.01, "{width} -> {height} -> {back}");
        }
        assert_eq!(plate_height(100.0, 0.0, 0.0, 16.0), 0.0);
        assert_eq!(width_for_plate(0.0, 746.0, 236.0, 16.0), 0.0);
    }
}

#[cfg(test)]
mod char_grid_tests {
    use super::*;

    #[derive(Clone, Debug)]
    struct PaintedText {
        text: String,
        rect: egui::Rect,
    }

    #[derive(Clone, Copy, Debug)]
    struct PaintedRect {
        rect: egui::Rect,
        fill: egui::Color32,
    }

    fn collect(
        shape: &egui::Shape,
        texts: &mut Vec<PaintedText>,
        rects: &mut Vec<PaintedRect>,
    ) {
        match shape {
            egui::Shape::Text(text) => texts.push(PaintedText {
                text: text.galley.text().to_string(),
                rect: egui::Rect::from_min_size(text.pos, text.galley.size()),
            }),
            egui::Shape::Rect(rect) => rects.push(PaintedRect {
                rect: rect.rect,
                fill: rect.fill,
            }),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, texts, rects);
                }
            }
            _ => {}
        }
    }

    /// The real keymap page inside the vendor's 1440×960 window, with the real
    /// chrome. Three frames settle the font cache before shapes are collected.
    fn paint_grid(window: egui::Vec2) -> (Vec<PaintedText>, Vec<PaintedRect>, LayoutFit) {
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        app.select_slot(41);
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window));
        let (mut texts, mut rects) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            ctx.begin_pass(input.clone());
            egui::TopBottomPanel::top("chars-topo")
                .exact_height(46.0)
                .show(&ctx, |_ui| {});
            egui::TopBottomPanel::bottom("chars-rodape")
                .exact_height(30.0)
                .show(&ctx, |_ui| {});
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 8,
                }))
                .show(&ctx, |ui| app.show_keyboard(ui));
            let output = ctx.end_pass();
            texts.clear();
            rects.clear();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut texts, &mut rects);
            }
        }
        (texts, rects, app.pages.keyboard.layout_fit)
    }

    /// The grid caps are the opaque 44 px squares exactly one grid cell tall.
    fn grid_caps(rects: &[PaintedRect], fit: LayoutFit) -> Vec<egui::Rect> {
        rects
            .iter()
            .filter(|p| {
                p.fill.a() > 0
                    && (p.rect.width() - 44.0).abs() < 0.5
                    && (p.rect.height() - fit.grid_cell).abs() < 0.5
            })
            .map(|p| p.rect)
            .collect()
    }

    #[test]
    fn every_basic_character_label_stays_inside_its_cap() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let (texts, rects, fit) = paint_grid(egui::vec2(1440.0, 960.0));
        let caps = grid_caps(&rects, fit);
        let options = usage::CATALOG
            .iter()
            .filter(|o| matches!(o.group, "Letras" | "Dígitos" | "Símbolos"))
            .count();
        assert_eq!(caps.len(), options, "capas pintadas: {}", caps.len());

        // Same six columns, eight rows above the card edge, legible cells.
        assert_eq!(grid_columns(1400.0), 6);
        assert_eq!(fit.grid_rows, 8, "{fit:?}");
        assert!(fit.grid_cell >= 18.0, "{fit:?}");
        assert!(fit.grid_bottom <= fit.editor_bottom + 0.5, "{fit:?}");
        assert!(fit.page_overflow <= 0.5, "{fit:?}");

        // The three shifted pairs keep their second legend.
        for (main, shift) in [("1", "!"), ("2", "@"), ("3", "#")] {
            assert_eq!(grid_shift(main), Some(shift));
            assert!(texts.iter().any(|t| t.text == main), "sem {main}");
            assert!(texts.iter().any(|t| t.text == shift), "sem {shift}");
        }

        // The one overlong label shows a short legend; the full name survives
        // in the hover together with the action every cap already had.
        let (short, hover) = grid_cap_text("Non-US # and ~");
        assert_eq!(short, "Intl");
        assert!(hover.contains("Non-US # and ~"), "{hover}");
        assert!(hover.contains(COMBO_HINT), "{hover}");
        assert!(texts.iter().any(|t| t.text == "Intl"), "capa Intl não pintada");
        assert!(
            !texts.iter().any(|t| t.text == "Non-US # and ~"),
            "o rótulo longo ainda foi pintado"
        );
        for option in usage::CATALOG
            .iter()
            .filter(|o| matches!(o.group, "Letras" | "Dígitos" | "Símbolos"))
        {
            let (label, hover) = grid_cap_text(option.label);
            assert!(hover.contains(COMBO_HINT), "{}: {hover}", option.label);
            assert!(label.len() <= 4, "{} ainda é longo", option.label);
        }

        // Every legend painted in a cap has to fit inside that cap.
        let mut checked = 0;
        for cap in &caps {
            for text in texts.iter().filter(|t| {
                let center = t.rect.center();
                center.x >= cap.left()
                    && center.x <= cap.right()
                    && center.y >= cap.top()
                    && center.y <= cap.bottom()
            }) {
                assert!(
                    text.rect.left() >= cap.left() - 0.5
                        && text.rect.right() <= cap.right() + 0.5,
                    "rótulo {:?} mede {:.1} px e vaza da capa de {:.0} px: texto [{:.1},{:.1}], capa [{:.1},{:.1}]",
                    text.text,
                    text.rect.width(),
                    cap.width(),
                    text.rect.left(),
                    text.rect.right(),
                    cap.left(),
                    cap.right()
                );
                checked += 1;
            }
        }
        assert!(checked >= options, "só {checked} rótulos medidos");
    }
}

/// Batch parity (spec 22): every key of the `keyboard.*` fragments
/// resolves in all three locales, asked directly from the backend with
/// no fallback chain and without mutating the process-global locale.
#[cfg(test)]
mod keyboard_i18n_parity {
    use rust_i18n::t;

    const BATCH_KEYS: [&str; 511] = [
        "keyboard.key_at",
        "keyboard.combo_hint",
        "keyboard.combo_hint_full",
        "keyboard.combo_refusal.too_many",
        "keyboard.combo_refusal.repeat",
        "keyboard.combo_refusal.not_hid",
        "keyboard.combo_refusal.fallback",
        "keyboard.action.clear",
        "keyboard.action.restore",
        "keyboard.action.copy",
        "keyboard.action.paste",
        "keyboard.action.next_dirty",
        "keyboard.action_hint.clear",
        "keyboard.action_hint.restore",
        "keyboard.action_hint.copy",
        "keyboard.action_hint.paste",
        "keyboard.action_hint.next_dirty",
        "keyboard.knob_label",
        "keyboard.knob_zone.ccw",
        "keyboard.knob_zone.press",
        "keyboard.knob_zone.cw",
        "keyboard.knob.absent_reason",
        "keyboard.knob.only_pair",
        "keyboard.knob.chosen_note",
        "keyboard.knob.hover_zone",
        "keyboard.knob.choose_zone",
        "keyboard.knob.no_zones_note",
        "keyboard.knob.no_zone_hover",
        "keyboard.knob.no_board_zones",
        "keyboard.disable.step1",
        "keyboard.disable.step2",
        "keyboard.disable.step3",
        "keyboard.disabled.current_none_map",
        "keyboard.disabled.current_none",
        "keyboard.disabled.key_named",
        "keyboard.disabled.more",
        "keyboard.disabled.current",
        "keyboard.clear.none",
        "keyboard.clear.scope",
        "keyboard.slot.outside_layer",
        "keyboard.slot.disabled_draft",
        "keyboard.slot.no_read_value",
        "keyboard.slot.restored_to",
        "keyboard.slot.no_copied_function",
        "keyboard.slot.source_gone",
        "keyboard.slot.received_from",
        "keyboard.slot.none_changed",
        "keyboard.slot.none_selected",
        "keyboard.slot.many_disabled",
        "keyboard.slot.many_restored",
        "keyboard.slot.many_received",
        "keyboard.slot.copied_short",
        "keyboard.slot.copied_choose",
        "keyboard.slot.copied_choose_dest",
        "keyboard.undo.slot",
        "keyboard.undo.none",
        "keyboard.redo.slot",
        "keyboard.redo.none",
        "keyboard.read.unsupported_debug",
        "keyboard.read.unsupported",
        "keyboard.job.reading_keymap",
        "keyboard.profile_selected",
        "keyboard.confirm.select_key_first",
        "keyboard.fn_not_remappable",
        "keyboard.slot.already_value",
        "keyboard.slot.frame_built",
        "keyboard.job.sending_slot",
        "keyboard.header.hint",
        "keyboard.confirm.select_first",
        "keyboard.confirm.already_value",
        "keyboard.discard_pending",
        "keyboard.honest.not_exists",
        "keyboard.honest.footer",
        "keyboard.scheme.title",
        "keyboard.scheme.intro_debug",
        "keyboard.scheme.intro",
        "keyboard.scheme.maps_note",
        "keyboard.scheme.name",
        "keyboard.scheme.name_hint",
        "keyboard.scheme.new",
        "keyboard.scheme.save_library",
        "keyboard.scheme.saved",
        "keyboard.scheme.assign_to",
        "keyboard.scheme.none_saved",
        "keyboard.scheme.apply",
        "keyboard.scheme.applied_debug",
        "keyboard.scheme.applied",
        "keyboard.scheme.knob_wheel_debug",
        "keyboard.scheme.knob_wheel",
        "keyboard.scheme.delete",
        "keyboard.scheme.vendor_rules_debug",
        "keyboard.scheme.wheel_up",
        "keyboard.scheme.wheel_down",
        "keyboard.scheme.err_name_missing",
        "keyboard.scheme.err_name",
        "keyboard.scheme.err_playback_missing",
        "keyboard.scheme.err_playback",
        "keyboard.scheme.err_macro_missing",
        "keyboard.scheme.rule_knob",
        "keyboard.scheme.rule_wheel",
        "keyboard.scheme.store_open_failed",
        "keyboard.scheme.store_not_json",
        "keyboard.scheme.store_root_not_list",
        "keyboard.scheme.store_duplicate",
        "keyboard.scheme.store_missing_index",
        "keyboard.scheme.store_create_dir",
        "keyboard.scheme.store_json_failed",
        "keyboard.scheme.store_write_failed",
        "keyboard.scheme.store_replace_failed",
        "keyboard.functions.intro_slot",
        "keyboard.functions.intro_none",
        "keyboard.functions.group_profile",
        "keyboard.functions.group_layer",
        "keyboard.functions.fn_key_name",
        "keyboard.functions.picked",
        "keyboard.functions.picked_suffix",
        "keyboard.functions.fn_macro_note",
        "keyboard.disable.intro",
        "keyboard.disable.confirm_question",
        "keyboard.disable.confirm_clean",
        "keyboard.disable.need_selection",
        "keyboard.disable.cancelled_note",
        "keyboard.disable.footer",
        "keyboard.slot.title_group",
        "keyboard.slot.title_one",
        "keyboard.slot.title_suffix_paren",
        "keyboard.slot.title_suffix_geo",
        "keyboard.slot.title_none",
        "keyboard.slot.current_debug",
        "keyboard.slot.current",
        "keyboard.slot.new_key",
        "keyboard.slot.keycode_label",
        "keyboard.slot.keycode_hint",
        "keyboard.slot.enter_note",
        "keyboard.slot.escape_note",
        "keyboard.selection.apply_to_counted",
        "keyboard.selection.apply_hover",
        "keyboard.slot.menu_group",
        "keyboard.slot.menu_one",
        "keyboard.selection.select_all",
        "keyboard.selection.cancel",
        "keyboard.slot.menu_hover",
        "keyboard.selection.selected_count_note",
        "keyboard.selection.cancelled_note",
        "keyboard.slot.unsupported_note",
        "keyboard.combo.count_of_3",
        "keyboard.combo.remove_hover",
        "keyboard.combo.clear",
        "keyboard.combo.use_single",
        "keyboard.combo.use_combo",
        "keyboard.combo.choose_hint",
        "keyboard.combo.refused",
        "keyboard.chars.basic_title",
        "keyboard.chars.basic_hint",
        "keyboard.chars.extended_title",
        "keyboard.chars.extended_hint",
        "keyboard.advanced.intro_debug",
        "keyboard.advanced.intro",
        "keyboard.advanced.restore_read_label",
        "keyboard.advanced.extended_label",
        "keyboard.advanced.no_slot_preview",
        "keyboard.advanced.use_button",
        "keyboard.advanced.use_hover",
        "keyboard.outside.title",
        "keyboard.outside.hint",
        "keyboard.matrix.title",
        "keyboard.matrix.hint",
        "keyboard.matrix.note1",
        "keyboard.matrix.legend_note",
        "keyboard.other.source_device",
        "keyboard.other.source_capture_debug",
        "keyboard.other.source_example",
        "keyboard.other.source_none",
        "keyboard.other.grid_origin",
        "keyboard.other.source_label",
        "keyboard.other.pending_changes",
        "keyboard.other.yes",
        "keyboard.other.no",
        "keyboard.other.last_write_title",
        "keyboard.write.none",
        "keyboard.write.last_label",
        "keyboard.write.slot_line",
        "keyboard.write.read_dry",
        "keyboard.write.read_prefix",
        "keyboard.write.landed",
        "keyboard.write.simulated",
        "keyboard.write.mismatch_title",
        "keyboard.write.restore_original",
        "keyboard.write.cancelled",
        "keyboard.write.failed",
        "keyboard.rail.reset_hover_disabled",
        "keyboard.rail.reset_hover",
        "keyboard.rail.calibration_hover",
        "keyboard.rail.read_reason_demo",
        "keyboard.rail.read_reason_busy",
        "keyboard.rail.read_custom_hover",
        "keyboard.rail.read_example_hover",
        "keyboard.switch.color_by",
        "keyboard.switch.color_hover",
        "keyboard.switch.none_declared",
        "keyboard.switch.strip_line",
        "keyboard.switch.no_single_type",
        "keyboard.menu.key_title",
        "keyboard.menu.group_suffix",
        "keyboard.menu.apply_choice",
        "keyboard.menu.apply_hover",
        "keyboard.menu.disable",
        "keyboard.menu.paste_copied",
        "keyboard.hover.fn_line",
        "keyboard.hover.switch_line",
        "keyboard.canvas.menu_title",
        "keyboard.canvas.undo",
        "keyboard.canvas.undo_hover",
        "keyboard.canvas.redo",
        "keyboard.media_cluster.line",
        "keyboard.hover.slot_line",
        "keyboard.apply.no_layer",
        "keyboard.apply.already",
        "keyboard.apply.already_short",
        "keyboard.apply.received",
        "keyboard.reset_note_prefix",
        "keyboard.inventory.unverified",
        "keyboard.inventory.keymap_title_debug",
        "keyboard.inventory.keymap_title",
        "keyboard.inventory.keymap_note",
        "keyboard.inventory.light_title_debug",
        "keyboard.inventory.light_title",
        "keyboard.inventory.light_note",
        "keyboard.inventory.macro_title_debug",
        "keyboard.inventory.macro_title",
        "keyboard.inventory.macro_note_debug",
        "keyboard.inventory.macro_note",
        "keyboard.inventory.settings_title",
        "keyboard.inventory.settings_note_debug",
        "keyboard.inventory.settings_note",
        "keyboard.inventory.apply_backup",
        "keyboard.inventory.read_backup_first",
        "keyboard.inventory.open_macro",
        "keyboard.inventory.open_settings",
        "keyboard.inventory.open_mouse",
        "keyboard.inventory.unavailable",
        "editor.combo.picker_full",
        "editor.combo.picker_not_hid",
        "editor.combo.picker_remove",
        "editor.combo.picker_add",
        "editor.dks.title",
        "editor.dks.subtitle_debug",
        "editor.dks.subtitle",
        "editor.dks.entry_label",
        "editor.dks.vendor_default_button",
        "editor.dks.range_note",
        "editor.dks.action_label",
        "editor.dks.no_action",
        "editor.dks.unknown_code",
        "editor.dks.refused",
        "editor.advanced.kind.dks",
        "editor.advanced.kind.mt",
        "editor.advanced.kind.tgl",
        "editor.advanced.kind.fn_lock",
        "editor.advanced.kind.restore_key",
        "editor.advanced.kind.system_key",
        "editor.advanced.kind.extended",
        "editor.advanced.hint.system",
        "editor.advanced.hint.extended",
        "editor.advanced.hint.default",
        "editor.advanced.layer_label",
        "editor.advanced.target_label",
        "editor.advanced.time_label",
        "editor.advanced.err_layer_range",
        "editor.advanced.err_time_range",
        "editor.advanced.err_time_step",
        "editor.advanced.err_empty_target",
        "editor.advanced.err_unknown_target",
        "editor.advanced.err_unrepresentable",
        "editor.advanced.err_target_range",
        "editor.advanced.err_codec",
        "editor.advanced.short_fallback",
        "editor.advanced.full_label",
        "editor.advanced.describe_dks",
        "editor.advanced.describe_mt",
        "editor.advanced.describe_tgl",
        "usage.transparent",
        "usage.group.special",
        "usage.group.letters",
        "usage.group.digits",
        "usage.group.symbols",
        "usage.group.navigation",
        "usage.group.editing",
        "usage.group.system",
        "usage.group.modifiers",
        "usage.group.function",
        "usage.group.arrows",
        "usage.group.keypad",
        "usage.group.keypad_extended",
        "usage.group.international",
        "usage.group.locks",
        "usage.group.media",
        "usage.group.browser",
        "usage.group.applications",
        "usage.keypad_label",
        "usage.arrow_right",
        "usage.arrow_left",
        "usage.arrow_down",
        "usage.arrow_up",
        "usage.mute",
        "usage.next_track",
        "usage.prev_track",
        "usage.full_hid",
        "usage.full_consumer",
        "usage.full_keycode",
        "usage.full_macro",
        "usage.full_combo",
        "usage.mouse_button",
        "usage.slot_macro",
        "usage.slot_snapkey",
        "usage.slot_mds",
        "usage.slot_raw",
        "picker.profile_up",
        "picker.profile_down",
        "picker.profile_cycle",
        "picker.category.hid",
        "picker.category.system",
        "picker.category.consumer",
        "picker.category.mouse",
        "picker.category.firmware",
        "picker.error.unknown_name",
        "picker.error.unknown_tag",
        "picker.error.out_of_range",
        "picker.error.unknown_value",
        "picker.error.codec",
        "perkey.tool.brush",
        "perkey.tool.eraser",
        "perkey.frame.slot_counter",
        "perkey.restore.empty",
        "perkey.restore.too_many_frames",
        "perkey.restore.delay_out",
        "perkey.restore.layers_out",
        "perkey.restore.cells_out",
        "perkey.plan.no_panel",
        "perkey.plan.describe",
        "perkey.layer.no_led_reason",
        "perkey.layer.err_no_keys",
        "perkey.layer.err_base_missing",
        "perkey.layer.err_wrong_base",
        "perkey.layer.err_unknown_slot",
        "perkey.layer.err_codec",
        "perkey.layer.changed_line",
        "perkey.layer.describe",
        "magnetic.field.travel",
        "magnetic.field.lift",
        "magnetic.field.rt_press",
        "magnetic.field.rt_lift",
        "magnetic.field.dead_zone",
        "magnetic.field.dynamic",
        "magnetic.field.top_dead_zone",
        "magnetic.field_short.travel",
        "magnetic.field_short.lift",
        "magnetic.field_short.rt_press",
        "magnetic.field_short.rt_lift",
        "magnetic.field_short.dead_zone",
        "magnetic.field_short.dynamic",
        "magnetic.field_short.top_dead_zone",
        "magnetic.table.sel",
        "magnetic.table.key",
        "magnetic.table.read",
        "magnetic.key_at",
        "magnetic.bulk.skipped_suffix",
        "magnetic.range.not_number",
        "magnetic.range.travel_out",
        "magnetic.range.out",
        "magnetic.cell.outside_block",
        "magnetic.custom_mode_required",
        "magnetic.mode.current_other",
        "magnetic.mode.read_first",
        "magnetic.gate.no_reading",
        "magnetic.gate.no_fields",
        "magnetic.gate.other_board",
        "magnetic.gate.no_edits",
        "magnetic.gate.busy",
        "magnetic.base.board",
        "magnetic.base.fixture",
        "magnetic.plan.frame_unknown_field",
        "magnetic.plan.frame_field_not_draft",
        "magnetic.plan.collateral_refused",
        "magnetic.plan.changed_line",
        "magnetic.plan.no_fields_board",
        "magnetic.plan.fixture_not_board",
        "magnetic.plan.other_profile",
        "magnetic.plan.field_missing_base",
        "magnetic.plan.nothing_changed",
        "magnetic.plan.unread_key",
        "magnetic.plan.no_frames",
        "magnetic.plan.model_title",
        "magnetic.plan.model_name",
        "magnetic.compare.cell_diff",
        "magnetic.compare.collateral_key",
        "magnetic.compare.more_keys",
        "magnetic.compare.collateral_fail",
        "magnetic.reread.no_fields",
        "magnetic.compare.expected_text",
        "magnetic.backup.missing_region",
        "magnetic.backup.capture_failed",
        "magnetic.backup.reason_unknown",
        "magnetic.backup.too_small",
        "magnetic.confirm.send_frames",
        "magnetic.confirm.row_board",
        "magnetic.confirm.row_profile",
        "magnetic.confirm.row_base",
        "magnetic.confirm.row_keys",
        "magnetic.confirm.row_fields",
        "magnetic.confirm.row_total",
        "magnetic.confirm.row_backup_before",
        "magnetic.confirm.total_line",
        "magnetic.confirm.frame_caption",
        "magnetic.confirm.hint",
        "magnetic.confirm.capture_note",
        "magnetic.confirm.unverified",
        "magnetic.confirm.dry_note",
        "magnetic.read.not_gen2_keyboard",
        "magnetic.read.demo_note",
        "magnetic.read.other_family",
        "magnetic.job.reading",
        "magnetic.confirm.read_first",
        "magnetic.confirm.stale_reading",
        "magnetic.confirm.nothing_edited",
        "magnetic.confirm.cannot_write",
        "magnetic.restore.outside_layer",
        "magnetic.restore.applied",
        "magnetic.job.sending",
        "magnetic.simulated_notice",
        "magnetic.board.not_gen2",
        "magnetic.board.other_family",
        "magnetic.reading.discarded",
        "magnetic.title.actuation_per_key",
        "magnetic.intro_debug",
        "magnetic.intro",
        "magnetic.read.button",
        "magnetic.read.demo_tooltip",
        "magnetic.read.busy_tooltip",
        "magnetic.pill.fixture",
        "magnetic.pill.from_board",
        "magnetic.pill.not_read",
        "magnetic.pill.no_advanced",
        "magnetic.empty.note",
        "magnetic.review.button",
        "magnetic.reason_prefix",
        "magnetic.refused_prefix",
        "magnetic.empty.no_fields_board",
        "magnetic.selector.field_label",
        "magnetic.bulk.value_label",
        "magnetic.bulk.apply_counted",
        "magnetic.bulk.need_one",
        "magnetic.bulk.outside_layer",
        "magnetic.bulk.applied_line",
        "magnetic.bulk.all128",
        "magnetic.bulk.all128_hover",
        "magnetic.bulk.none_button",
        "magnetic.bulk.with_value_button",
        "magnetic.guard.note",
        "magnetic.strip.dead_zone",
        "magnetic.strip.range",
        "magnetic.strip.label",
        "magnetic.table.sort_hover",
        "magnetic.table.read_hover",
        "magnetic.table.no_value",
        "magnetic.guard.refused_title",
        "magnetic.guard.restore_button",
        "magnetic.guard.restore_hover",
        "magnetic.export.label",
        "magnetic.export.path_hint",
        "magnetic.export.button",
        "magnetic.export.hover",
        "magnetic.export.saved",
        "magnetic.export.refused",
        "magnetic.draft.clean",
        "magnetic.draft.dirty_line",
        "magnetic.draft.discard_button",
        "magnetic.draft.discarded_note",
        "magnetic.draft.dks_note",
        "magnetic.honest.title",
        "magnetic.honest.pill",
        "magnetic.honest.note",
        "magnetic.outcome.last_line",
        "magnetic.outcome.simulated",
        "magnetic.outcome.landed",
        "magnetic.outcome.mismatch_title",
        "magnetic.outcome.expected_line",
        "magnetic.outcome.cancelled",
        "magnetic.outcome.failed",
        "magnetic.live.summary",
        "magnetic.live.summary_none",
        "magnetic.live.button_left",
        "magnetic.live.button_right",
        "magnetic.live.button_generic",
        "magnetic.wizard.left",
        "magnetic.wizard.right",
        "magnetic.wizard.done",
        "magnetic.wizard.line",
        "magnetic.live.no_evdev_node",
        "magnetic.status.tone_error",
        "magnetic.status.tone_warning",
        "magnetic.status.tone_info",
        "magnetic.status.action_refused",
        "magnetic.status.action_transport",
        "magnetic.status.action_undecodable",
        "magnetic.status.message",
        "magnetic.status.mismatch_cause",
        "magnetic.status.cancelled",
        "usage.full_transparent",
        "editor.combo_choice.single",
        "editor.combo_choice.combo",
    ];

    #[test]
    fn every_keyboard_batch_key_resolves_in_all_three_locales() {
        crate::i18n::prime_backend();
        use rust_i18n::Backend as _;
        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in BATCH_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                let direct =
                    crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty()
                    || value.as_ref() == key
                    || direct.map_or(true, str::is_empty)
                {
                    missing.push(format!("{}:{}", locale.as_str(), key));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote sem tradução nos 3 locales: {missing:?}"
        );
    }
}
