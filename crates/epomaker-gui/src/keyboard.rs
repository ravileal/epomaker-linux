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

/// The four tabs under the keyboard, in the vendor app's order and wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorTab {
    Custom,
    Magnetic,
    Travel,
    Advanced,
    Other,
}

impl EditorTab {
    pub(crate) const ALL: [EditorTab; 5] = [
        EditorTab::Custom,
        EditorTab::Magnetic,
        EditorTab::Travel,
        EditorTab::Advanced,
        EditorTab::Other,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            EditorTab::Custom => "Teclas",
            EditorTab::Magnetic => "Chaves Magnéticas",
            EditorTab::Travel => "Travel",
            EditorTab::Advanced => "Teclas Avançadas",
            EditorTab::Other => "Outras Configurações",
        }
    }
}

/// The secondary, vertical navigation inside Custom Keys — the same four rows
/// the vendor app stacks down the left edge of the content card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CustomSub {
    CustomKeys,
    KeyScheme,
    Functions,
    DualKey,
}

impl CustomSub {
    pub(crate) const ALL: [CustomSub; 4] = [
        CustomSub::CustomKeys,
        CustomSub::KeyScheme,
        CustomSub::Functions,
        CustomSub::DualKey,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            CustomSub::CustomKeys => "Teclas",
            CustomSub::KeyScheme => "Esquema de Teclas",
            CustomSub::Functions => "Funções",
            CustomSub::DualKey => "Tecla Dupla",
        }
    }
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
/// Tallest the keyboard plate may grow, whatever the window height.
pub(crate) const KEYBOARD_MAX_HEIGHT: f32 = 520.0;
/// Shortest keyboard plate the page shrinks to before the editor's floor wins.
pub(crate) const KEYBOARD_MIN_HEIGHT: f32 = 170.0;
/// The gap, the tab strip and the gap under it: taken off the band before the
/// keyboard and the editor split the rest.
pub(crate) const KEYMAP_TAB_CHROME: f32 = 50.0;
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
/// too short for both, the keyboard is the half that gives way.
pub(crate) fn keymap_split(band: f32, natural_keyboard: f32) -> KeymapSplit {
    let usable = (band - KEYMAP_TAB_CHROME).max(0.0);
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

/// How many character keys fit on one row: a fixed 20 cut the grid on a
/// 1024 px window. About 44 px per cap, kept between 4 and 20.
pub(crate) fn grid_columns(width: f32) -> usize {
    ((width / 44.0).floor() as usize).clamp(4, 20)
}

/// "Ler da placa" only works when there is a board to read: the demo already
/// holds the embedded capture and has no HID.
pub(crate) fn read_button_enabled(is_demo: bool, job_busy: bool) -> bool {
    !is_demo && !job_busy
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

    pub(crate) fn label(self) -> &'static str {
        match self {
            SlotAction::Clear => "Desabilitar a tecla",
            SlotAction::Restore => "Restaurar o valor lido",
            SlotAction::Copy => "Copiar a função",
            SlotAction::Paste => "Colar nesta tecla",
            SlotAction::NextDirty => "Ir para a próxima alterada",
        }
    }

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
        return Err(
            "o registro deste modelo não declara knob (`knob` ausente ou nulo); sem zona na grade"
                .to_string(),
        );
    }
    if (vendor_id, product_id) == KNOB_ZONE_USB {
        Ok(&keygrid::HE65_KNOB_ZONES)
    } else {
        Err(format!(
            "o modelo declara knob, mas as três zonas (girar/apertar) só estão publicadas \
             para {vendor:04x}:{product:04x}; sem byte inventado",
            vendor = KNOB_ZONE_USB.0,
            product = KNOB_ZONE_USB.1
        ))
    }
}

/// As três instruções numeradas com que o fornecedor ensina a desabilitar.
///
/// São as chaves `1. Select the key to disable…`, `2. After selecting the key,
/// click the "Disable Key" button…` e `3. After disabling, the key will not be
/// triggered and disabling can be restored to default`. Aqui a mesma instrução
/// aparece numerada na página, apontando para os controles que esta janela tem.
pub(crate) const DISABLE_STEPS: [&str; 3] = [
    "1. Selecione a tecla na grade ao lado — ou um grupo, com Shift+clique ou o retângulo.",
    "2. Clique em \"Desabilitar a tecla\" e confirme: a função da tecla fica vazia no rascunho.",
    "3. Desabilitada, a tecla não dispara; \"Restaurar o valor lido\" devolve o valor que a placa devolveu.",
];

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
        return "Item desabilitado atual: — (mapa ainda não lido)".to_string();
    };
    let disabled = disabled_by_draft(layer);
    if disabled.is_empty() {
        return "Item desabilitado atual: nenhum no rascunho".to_string();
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
            format!("tecla {slot} ({name})")
        })
        .collect();
    let more = if disabled.len() > 6 {
        format!(" e mais {}", disabled.len() - 6)
    } else {
        String::new()
    };
    format!("Item desabilitado atual: {}{more}", names.join("; "))
}

/// "Limpar a função de 2 tecla(s): 5, 9" — o escopo exato do gesto.
pub(crate) fn clear_scope_line(slots: &[u8]) -> String {
    if slots.is_empty() {
        return "Limpar: nenhuma tecla no escopo — selecione uma na grade".to_string();
    }
    let list: Vec<String> = slots.iter().take(8).map(|slot| slot.to_string()).collect();
    let more = if slots.len() > 8 {
        format!(" e mais {}", slots.len() - 8)
    } else {
        String::new()
    };
    format!(
        "Limpar a função de {} tecla(s): {}{more}",
        slots.len(),
        list.join(", ")
    )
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
        return SlotEffect::Nothing(format!("tecla {slot} fora da camada"));
    }
    match action {
        SlotAction::Clear => {
            layer.slots[index] = KeySlot::None;
            SlotEffect::Changed(format!("tecla {slot}: desabilitada no rascunho"))
        }
        SlotAction::Restore => {
            let Some(original) = layer.original.get(index).copied() else {
                return SlotEffect::Nothing(format!("tecla {slot}: sem valor lido"));
            };
            layer.slots[index] = original;
            SlotEffect::Changed(format!(
                "tecla {slot}: de volta a {} (nada foi enviado)",
                crate::usage::slot_label(original)
            ))
        }
        SlotAction::Copy => {
            *clipboard = Some(slot);
            SlotEffect::Copied(slot)
        }
        SlotAction::Paste => {
            let Some(source) = *clipboard else {
                return SlotEffect::Nothing("nenhuma função copiada".to_string());
            };
            let Some(value) = layer.slots.get(source as usize).copied() else {
                return SlotEffect::Nothing(format!("tecla {source} não existe mais"));
            };
            layer.slots[index] = value;
            SlotEffect::Changed(format!(
                "tecla {slot}: recebeu {} da tecla {source}",
                crate::usage::slot_label(value)
            ))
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
                None => SlotEffect::Nothing("nenhuma tecla alterada no rascunho".to_string()),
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
        return SlotEffect::Nothing("nenhuma tecla selecionada".to_string());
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
            SlotEffect::Changed(format!("{changed} tecla(s) desabilitada(s) no rascunho"))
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
            SlotEffect::Changed(format!(
                "{changed} tecla(s) de volta ao valor lido (nada foi enviado)"
            ))
        }
        SlotAction::Copy => {
            // The clipboard holds one slot, so a group copy keeps the primary.
            let slot = slots[0];
            *clipboard = Some(slot);
            SlotEffect::Copied(slot)
        }
        SlotAction::Paste => {
            let Some(source) = *clipboard else {
                return SlotEffect::Nothing("nenhuma função copiada".to_string());
            };
            let Some(value) = layer.slots.get(usize::from(source)).copied() else {
                return SlotEffect::Nothing(format!("tecla {source} não existe mais"));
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
            SlotEffect::Changed(format!(
                "{changed} tecla(s) receberam {} da tecla {source}",
                crate::usage::slot_label(value)
            ))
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
            custom_sub: CustomSub::CustomKeys,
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
            Some(slot) => format!("desfeito: tecla {slot} volta a {label} (nada foi enviado)"),
            None => "desfeito: nenhuma tecla estava selecionada".to_string(),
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
            Some(slot) => format!("refeito: tecla {slot} em {label} (nada foi enviado)"),
            None => "refeito: seleção limpa".to_string(),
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
            self.note(false, "nenhuma placa selecionada");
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
            self.note(
                false,
                if crate::debug::enabled() {
                    "esta placa não expõe a coleção 0xFFFF/2; leitura recusada"
                } else {
                    "esta placa não expõe a camada personalizada; leitura recusada"
                },
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let profile = self.profile;
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_layer(vid, pid, profile).map(|bytes| (profile, bytes));
            let _ = tx.send(Msg::Layer(result));
        });
        if let Err(error) = self.start("lendo 8 páginas do mapa de teclas", rx) {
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
            format!(
                "perfil {} selecionado: leia a placa para carregar a camada deste perfil",
                profile + 1
            ),
        );
    }
    pub(crate) fn open_confirm_for_slot(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(slot) = self.pages.keyboard.selected_slot else {
            self.note(false, "selecione uma tecla antes de escrever");
            return;
        };
        let Some(layer) = self.pages.keyboard.layer.as_ref() else {
            self.note(false, Refusal::LayerMissing(self.profile).message());
            return;
        };
        if layer.profile != self.profile {
            self.note(
                false,
                Refusal::LayerForOtherProfile {
                    shown: layer.profile,
                    selected: self.profile,
                }
                .message(),
            );
            return;
        }
        if layer.source != Source::Device && !self.dry_run && !self.is_demo() {
            self.note(false, Refusal::LayerNotFromDevice.message());
            return;
        }
        let Some(before_slot) = layer.slots.get(slot as usize) else {
            self.note(false, Refusal::SlotOutOfLayer(slot).message());
            return;
        };
        // The vendor refuses to remap the board's own Fn key
        // (`Fn按键无法修改`). This is that key, so the confirm path stops here
        // with the reason instead of writing a replacement.
        if self.fn_slot() == Some(slot) {
            self.note(
                false,
                "a tecla Fn da placa não é remapeável (regra do fornecedor); \
                 use outra tecla para uma função Fn",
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
                format!("tecla {slot} já tem esse valor; nada a escrever"),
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
            let detail = format!(
                "frame do perfil {} tecla {} montado",
                plan.profile + 1,
                plan.slot
            );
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
        if let Err(error) = self.start("enviando um frame de slot", rx) {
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
        let labels: Vec<&str> = EditorTab::ALL.iter().map(|tab| tab.label()).collect();
        let current = EditorTab::ALL
            .iter()
            .position(|tab| *tab == self.pages.keyboard.editor_tab)
            .unwrap_or(0);
        if let Some(index) = widgets::tab_strip(ui, &theme, &labels, current) {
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
                        // The secondary, vertical rail on the left edge of the
                        // card, exactly where the vendor app puts it.
                        ui.horizontal_top(|ui| {
                            self.custom_sub_nav(ui, inner_height);
                            let (line, _) = ui.allocate_exact_size(
                                Vec2::new(1.0, inner_height.max(180.0)),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(line, CornerRadius::ZERO, p.border);
                            ui.add_space(theme.spacing.md);
                            ui.vertical(|ui| {
                                ui.set_width(content_width);
                                match self.pages.keyboard.custom_sub {
                                    CustomSub::CustomKeys => self.slot_editor(ui),
                                    CustomSub::KeyScheme => self.key_scheme_page(ui),
                                    CustomSub::Functions => self.functions_page(ui),
                                    CustomSub::DualKey => self.dual_key_page(ui),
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
                    EditorTab::Travel => {
                        // 行程设置 is its own home page in the vendor app. The
                        // editor is the same proven magnetic field engine, with
                        // the field pinned to the actuation travel; the full
                        // selector stays in Chaves Magnéticas.
                        ui.label(
                            RichText::new(crate::cjk::text("Travel · 行程设置"))
                                .font(FontId::new(
                                    theme.type_scale.heading,
                                    FontFamily::Name(theme.fonts.strong.into()),
                                ))
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                "aba dedicada ao acionamento: o campo fica fixo em \
                                 travel (passo de 0,005 mm, teto 3,3 mm); lift, RT e \
                                 as zonas mortas continuam em Chaves Magnéticas",
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        ui.add_space(6.0);
                        if self.is_demo() && self.pages.magnetic.reading.is_none() {
                            self.pages
                                .magnetic
                                .load_fixture(royuan_codec::magnetic::MagneticModel::HE65_V2);
                        }
                        self.pages.magnetic.field =
                            Some(royuan_codec::magnetic::MagneticField::Travel);
                        let mut page = std::mem::take(&mut self.pages.magnetic);
                        let _ = page.ui(ui, self);
                        self.pages.magnetic = page;
                    }
                    EditorTab::Advanced => self.advanced_editor(ui),
                    EditorTab::Other => self.other_editor(ui),
                }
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
                            sub.label(),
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
                    }
                });
            });
    }
    /// A page for one of the paths this build does not implement: the title,
    /// a one-line lead and an inventory of what is missing, each row marked
    /// "não existe" instead of pretending to be a control.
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
                widgets::pill(ui, &theme, "não existe", PillTone::Warn);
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
            RichText::new(
                "nada nesta página escreve na placa; os caminhos provados continuam em Teclas.",
            )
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
            RichText::new("Biblioteca de esquemas")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(if debug {
                "um esquema é um preset nomeado de reprodução de macro (nome + modo + slot); \
                 aplicar grava o slot 0x09 provado, uma tecla por vez — não existe frame que \
                 troque os 66 slots numa passada"
            } else {
                "um esquema é um preset nomeado de reprodução de macro (nome + modo + slot); \
                 aplicar grava a ligação em uma tecla por vez"
            })
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.label(
            RichText::new(
                "os mapas prontos QWERTY/Colemak do fornecedor não vêm no bundle: esta \
                 biblioteca não inventa mapas — guarda presets nomeados de reprodução",
            )
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("nome").small().color(p.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.pages.keyboard.scheme_name)
                    .desired_width(160.0)
                    .hint_text("até 20 caracteres"),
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
            if ui.button("Novo esquema").clicked() {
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
            if ui.button("Salvar biblioteca").clicked() {
                match self.pages.keyboard.schemes.save() {
                    Ok(()) => {
                        self.pages.keyboard.scheme_error = None;
                        self.note(true, "biblioteca de esquemas salva em disco");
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
            ui.label(RichText::new("atribuir a").small().color(p.text_muted));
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
                        format!("tecla {selected}")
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
                RichText::new("nenhum esquema salvo ainda; crie um acima")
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
                if ui.small_button("aplicar").clicked() {
                    let target = self.pages.keyboard.scheme_target;
                    match crate::keyscheme::assign_rule(target, scheme.playback) {
                        Err(error) => self.pages.keyboard.scheme_error = Some(error),
                        Ok(()) => match (target, scheme.slot()) {
                            (crate::keyscheme::SchemeTarget::Key(slot), Ok(bytes)) => {
                                self.pages.keyboard.choice = UsageCode::Advanced(bytes);
                                self.pages.keyboard.selected_slot = Some(slot);
                                self.pages.keyboard.scheme_error = None;
                                self.note(
                                    true,
                                    if crate::debug::enabled() {
                                        format!(
                                            "esquema \"{}\" no rascunho da tecla {slot} \
                                             (0x09 confirmado no Confirmar)",
                                            scheme.name
                                        )
                                    } else {
                                        format!(
                                            "esquema \"{}\" no rascunho da tecla {slot}; \
                                             confirme para gravar",
                                            scheme.name
                                        )
                                    },
                                );
                            }
                            (_, Err(error)) => self.pages.keyboard.scheme_error = Some(error),
                            _ => {
                                self.pages.keyboard.scheme_error = Some(
                                    if crate::debug::enabled() {
                                        "knob e roda não têm slot 0x09 nesta placa: o esquema \
                                         não vira frame"
                                    } else {
                                        "knob e roda não aceitam este esquema nesta placa"
                                    }
                                    .to_string(),
                                );
                            }
                        },
                    }
                }
                if ui.small_button("apagar").clicked() {
                    self.pages.keyboard.schemes.remove(index);
                }
            });
        }
        ui.add_space(6.0);
        if crate::debug::enabled() {
            ui.label(
                RichText::new(
                    "regras do fornecedor: o knob recusa “Press to Play” e a roda recusa \
                     “touch_repeat” — as duas são o mesmo byte 2 e são barradas antes do frame",
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
    }
    /// Functions: the vendor's list of special actions (media, macro, layer).
    pub(crate) fn functions_page(&mut self, ui: &mut egui::Ui) {
        let debug = crate::debug::enabled();
        let fn_rule = if debug {
            "a camada Fn tem tela própria (Fn) e leitura 0x90; não é esta página."
        } else {
            "a camada Fn tem tela própria na aba Fn; não é esta página."
        };
        let macro_rule = if debug {
            "macros são entradas de 256 bytes na tela Macro, não um valor de tecla."
        } else {
            "macros têm tela própria na aba Macro; não são um valor de tecla."
        };
        self.honest_page(
            ui,
            "Funções",
            "atalhos prontos por função (mídia, brilho, camada, macro) em um clique.",
            &[
                (
                    "mídia e brilho",
                    "existem como códigos no catálogo de Teclas; aqui ainda não há atalho.",
                ),
                ("camada Fn", fn_rule),
                ("macro", macro_rule),
            ],
        );
    }
    /// Dual-Key: two actions on one key (tap / hold), a vendor-only feature.
    pub(crate) fn dual_key_page(&mut self, ui: &mut egui::Ui) {
        self.honest_page(
            ui,
            "Tecla Dupla",
            "duas funções numa tecla, separadas por toque curto e toque longo.",
            &[
                (
                    "tap / hold",
                    "o codec conhece um valor por slot; não há campo duplo decodificado.",
                ),
                (
                    "gravação",
                    if crate::debug::enabled() {
                        "nenhum frame dual-key foi capturado ou provado no hardware."
                    } else {
                        "este recurso ainda não foi capturado ou provado no hardware."
                    },
                ),
                (
                    "leitura",
                    "um slot dual lido hoje aparece como valor que o editor não produz.",
                ),
            ],
        );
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
        let after = self.pages.keyboard.choice.bytes();
        let can_write = slot.is_some() && after != before;

        // ------------------------------------------------- top: notices + Confirm
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("* Selecione a tecla acima do teclado primeiro")
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
                ui.label(
                    RichText::new("* Combinação: no máximo 3 caracteres")
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_write,
                    "Confirmar",
                    if slot.is_none() {
                        "selecione uma tecla antes de confirmar"
                    } else {
                        "a tecla já tem esse valor; escolha outro na lista"
                    },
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
                            .map(|l| l.dirty())
                            .unwrap_or(false),
                        egui::Button::new(RichText::new("Descartar").size(theme.type_scale.button)),
                    )
                    .clicked()
                {
                    if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                        layer.slots = layer.original.clone();
                    }
                    self.note(true, "alterações pendentes descartadas");
                }
            });
        });
        if self.is_demo() && crate::debug::enabled() {
            ui.label(
                RichText::new(
                    "captura real: confirmar aqui só simula, porque nenhum HID está aberto",
                )
                .size(theme.type_scale.micro)
                .color(p.warn),
            );
        }
        ui.add_space(6.0);

        // ------------------------------- profile switch key, one click away
        {
            let slot_label = slot
                .map(|slot| format!("no slot da tecla {slot}"))
                .unwrap_or_else(|| "sem tecla selecionada: escolha uma na grade".to_string());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Troca de perfil no keymap")
                        .size(theme.type_scale.small)
                        .color(p.text_muted)
                        .strong(),
                );
                for switch in keycode_picker::ProfileSwitch::ALL {
                    let label = switch.label();
                    let hint = switch
                        .keycode()
                        .map(|keycode| {
                            format!(
                                "{} grava [{:02x} {:02x} {:02x} {:02x}] — keycode de firmware; \
                                 nada é enviado até o Confirmar",
                                keycode.name,
                                keycode.bytes[0],
                                keycode.bytes[1],
                                keycode.bytes[2],
                                keycode.bytes[3]
                            )
                        })
                        .unwrap_or_else(|| "esta entrada não está no catálogo".to_string());
                    if ui.button(label).on_hover_text(hint).clicked() {
                        if let Some(choice) = switch.choice() {
                            self.pages.keyboard.choice = choice;
                            self.pages.keyboard.keycode_error = None;
                            self.note(
                                true,
                                format!(
                                    "{} escolhido {} — confirme para gravar",
                                    label, slot_label
                                ),
                            );
                        }
                    }
                }
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(format!(
                            "tag 0x08 · {slot_label}; a gravação é um frame só, com releitura"
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
                ui.separator();
                match keycode_picker::fn_choice() {
                    Some(choice) => {
                        let fn_bytes = match choice {
                            UsageCode::Keycode(keycode) => keycode.bytes,
                            _ => [0x0A, 0x01, 0x00, 0x00],
                        };
                        if ui
                            .button("tecla Fn (especial)")
                            .on_hover_text(format!(
                                "grava [{:02x} {:02x} {:02x} {:02x}] — a tecla passa a valer \
                                 como Fn; a Fn da própria placa o fornecedor não deixa remapear",
                                fn_bytes[0], fn_bytes[1], fn_bytes[2], fn_bytes[3]
                            ))
                            .clicked()
                        {
                            self.pages.keyboard.choice = choice;
                            self.pages.keyboard.keycode_error = None;
                            self.note(
                                true,
                                format!("Fn escolhida {slot_label} — confirme para gravar"),
                            );
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new("Fn ausente do catálogo do codec")
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                    }
                }
            });
        }
        ui.add_space(6.0);

        // ------------------------------------- compact slot bar above the grid
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let selection_len = self.pages.keyboard.selection.len();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let title = match slot {
                        Some(slot) if selection_len > 1 => format!(
                            "{selection_len} teclas selecionadas  ·  cursor na tecla {slot}{}",
                            geo.map(|g| format!(" ({})", g.name)).unwrap_or_default()
                        ),
                        Some(slot) => format!(
                            "Tecla {slot}{}",
                            geo.map(|g| format!("  ·  {}", g.name)).unwrap_or_default()
                        ),
                        None => "Nenhuma tecla selecionada".to_string(),
                    };
                    ui.label(
                        RichText::new(title)
                            .font(FontId::new(
                                theme.type_scale.heading,
                                FontFamily::Name(theme.fonts.strong.into()),
                            ))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(if crate::debug::enabled() {
                            format!(
                                "atual {} · {}",
                                usage::slot_label(current),
                                frame::hex(&before)
                            )
                        } else {
                            format!("atual {}", usage::slot_label(current))
                        })
                        .monospace()
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if crate::debug::enabled() {
                            ui.label(
                                RichText::new(format!(
                                    "{}  →  {}",
                                    frame::hex(&before),
                                    frame::hex(&after)
                                ))
                                .monospace()
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Nova tecla")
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
                                    RichText::new(group)
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                );
                                for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                                    ui.selectable_value(
                                        &mut self.pages.keyboard.choice,
                                        option.code,
                                        option.label,
                                    );
                                }
                                ui.separator();
                            }
                        });
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("código da tecla")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.pages.keyboard.keycode_input)
                            .hint_text("ex.: 3a")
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
                            self.note(true, "Enter no campo do código da tecla: mesma ação do Confirmar");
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
                                "Escape cancelou a edição do campo: a tecla voltou ao valor do rascunho",
                            );
                        }
                        None => {}
                    }
                    ui.add_space(8.0);
                    // Com N teclas selecionadas, a nova tecla vale para o
                    // grupo inteiro; continua sendo rascunho.
                    if selection_len > 1
                        && ui
                            .button(format!("Aplicar às {selection_len} selecionadas"))
                            .on_hover_text(
                                "coloca a nova tecla em todas as selecionadas no rascunho; a \
                                 escrita continua no Confirmar, tecla por tecla",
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
                                Some(slot) if selection_len > 1 => {
                                    format!("{selection_len} teclas · cursor na tecla {slot}")
                                }
                                Some(slot) => format!("tecla {slot} · ações"),
                                None => "nenhuma tecla selecionada".to_string(),
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        ui.separator();
                        for action in SlotAction::ALL {
                            let enabled =
                                action.enabled(self.pages.keyboard.layer.as_ref(), slot, clipboard);
                            let response = ui
                                .add_enabled(enabled, egui::Button::new(action.label()))
                                .on_hover_text(action.hint());
                            if response.clicked() {
                                picked = Some(action);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("Selecionar todas").clicked() {
                            select_all = true;
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                !self.pages.keyboard.selection.is_empty(),
                                egui::Button::new("Cancelar seleção"),
                            )
                            .clicked()
                        {
                            clear_selection = true;
                            ui.close_menu();
                        }
                    })
                    .response
                    .on_hover_text("menu do slot: desabilitar, restaurar, copiar/colar, próxima alterada");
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
                                    format!("tecla {slot} copiada; escolha a tecla de destino e use Colar"),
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
                            format!("{count} tecla(s) selecionadas; os ajustes valem para o grupo"),
                        );
                    }
                    if clear_selection {
                        self.clear_selection();
                        self.note(true, "seleção cancelada; nenhuma tecla está selecionada");
                    }
                });

                // Fluxo guiado de desabilitar: as três instruções do fornecedor,
                // o escopo do gesto e o item desabilitado atual. O passo 2 só
                // mexe no rascunho depois de confirmado.
                {
                    let selected_slots: Vec<u8> = self.pages.keyboard.selection.slots().collect();
                    let scope: Vec<u8> = if selected_slots.is_empty() {
                        slot.into_iter().collect()
                    } else {
                        selected_slots
                    };
                    let mut arm = false;
                    let mut confirm = false;
                    let mut cancel = false;
                    egui::CollapsingHeader::new(
                        RichText::new("Desabilitar tecla (passo a passo)")
                            .size(theme.type_scale.body),
                    )
                    .id_salt("desabilitar-passo-a-passo")
                    .default_open(true)
                    .show(ui, |ui| {
                        for step in DISABLE_STEPS {
                            ui.label(
                                RichText::new(step)
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.add_space(2.0);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(clear_scope_line(&scope))
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(disabled_item_line(
                                self.pages.keyboard.layer.as_ref(),
                            ))
                            .size(theme.type_scale.small)
                            .color(p.info),
                        );
                        ui.add_space(4.0);
                        if self.pages.keyboard.disable_armed {
                            ui.label(
                                RichText::new(format!(
                                    "confirmar: limpar a função de {} tecla(s) no rascunho?",
                                    scope.len()
                                ))
                                .size(theme.type_scale.small)
                                .color(p.danger),
                            );
                            ui.horizontal(|ui| {
                                if ui.button("Confirmar limpeza").clicked() {
                                    confirm = true;
                                }
                                if ui.button("Cancelar").clicked() {
                                    cancel = true;
                                }
                            });
                        } else {
                            let can_arm = !scope.is_empty()
                                && self.pages.keyboard.layer.is_some();
                            if ui
                                .add_enabled(can_arm, egui::Button::new("Desabilitar a tecla"))
                                .on_disabled_hover_text(
                                    "selecione uma tecla na grade; o mapa também precisa estar lido",
                                )
                                .clicked()
                            {
                                arm = true;
                            }
                        }
                        ui.label(
                            RichText::new(
                                "nada é enviado aqui: a limpeza fica no rascunho e a escrita \
                                 continua no Confirmar, uma tecla por vez",
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                        );
                    });
                    if arm {
                        self.pages.keyboard.disable_armed = true;
                    }
                    if cancel {
                        self.pages.keyboard.disable_armed = false;
                        self.note(true, "limpeza cancelada: nenhuma tecla foi alterada");
                    }
                    if confirm {
                        self.pages.keyboard.disable_armed = false;
                        if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                            let mut clipboard = self.pages.keyboard.slot_clipboard;
                            let effect = apply_slot_action_many(
                                layer,
                                &scope,
                                SlotAction::Clear,
                                &mut clipboard,
                            );
                            self.pages.keyboard.slot_clipboard = clipboard;
                            match effect {
                                SlotEffect::Changed(text) => self.note(true, text),
                                SlotEffect::Nothing(text) => self.note(false, text),
                                SlotEffect::Copied(slot) => {
                                    self.note(true, format!("tecla {slot} copiada"))
                                }
                                SlotEffect::Select(slot) => self.select_slot(slot),
                            }
                        }
                    }
                }
                if UsageCode::from_slot(current).is_none() && slot.is_some() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "este slot guarda um valor que o editor não produz (macro, \
                             combo, mouse ou código cru sem nome no catálogo); escolher uma \
                             tecla abaixo o substitui.",
                        )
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

        // ------------------------------------------- combo de 3 teclas
        {
            let kb = &mut self.pages.keyboard;
            egui::CollapsingHeader::new(
                RichText::new("Combo de 3 teclas (grade do layout)").size(theme.type_scale.body),
            )
            .id_salt("combo-tres-teclas")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "escolha 2 ou 3 teclas na grade; as já escolhidas ficam em destaque e a \
                         quarta fica bloqueada. Uma tecla na grade vira tecla simples (o \
                         fornecedor grava [00 00 uso 00]); tecla repetida e código fora de \
                         0x04..=0xE7 são recusados pelo codec.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    let mut remove: Option<u8> = None;
                    for key in kb.combo.keys() {
                        let name = usage::slot_label(KeySlot::Hid { usage: *key });
                        if ui
                            .button(format!("{name}  ✕"))
                            .on_hover_text("remover do combo")
                            .clicked()
                        {
                            remove = Some(*key);
                        }
                    }
                    if kb.combo.is_empty() {
                        ui.label(
                            RichText::new("nenhuma tecla ainda")
                                .size(theme.type_scale.small)
                                .color(p.text_faint),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("{} de 3", kb.combo.len()))
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                    }
                    if let Some(usage) = remove {
                        kb.combo.remove(usage);
                    }
                    if ui
                        .add_enabled(!kb.combo.is_empty(), egui::Button::new("limpar"))
                        .clicked()
                    {
                        kb.combo.clear();
                    }
                });
                let before = kb.combo;
                crate::combo_editor::combo_picker(ui, &theme, &mut kb.combo);
                if kb.combo != before {
                    kb.combo_error = None;
                }
                match kb.combo.choice() {
                    Ok(choice) => {
                        ui.label(
                            RichText::new(choice.label_pt())
                                .size(theme.type_scale.small)
                                .color(p.accent_text),
                        );
                        if matches!(choice, crate::combo_editor::ComboChoice::Single(_)) {
                            ui.label(
                                RichText::new(
                                    "uma tecla na grade é tecla simples: o fornecedor grava \
                                     [00 00 uso 00], não um combo de um",
                                )
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                            );
                        }
                        let button =
                            if matches!(choice, crate::combo_editor::ComboChoice::Single(_)) {
                                "Usar como tecla simples"
                            } else {
                                "Usar combo nesta tecla"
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
                        ui.label(
                            RichText::new(format!("combo recusado: {refusal}"))
                                .size(theme.type_scale.small)
                                .color(if kb.combo.is_empty() {
                                    p.text_muted
                                } else {
                                    p.warn
                                }),
                        );
                    }
                }
                if let Some(error) = &kb.combo_error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
            });
        }
        ui.add_space(10.0);

        // ------------------------------------------- teclas avançadas
        {
            let profile = self.profile;
            let frame_slot = slot.unwrap_or(0);
            let kb = &mut self.pages.keyboard;
            egui::CollapsingHeader::new(
                RichText::new("Teclas avançadas (DKS, MT, TGL, Fn Lock, Restore Key, System Key, Extended)")
                    .size(theme.type_scale.body),
            )
            .id_salt("teclas-avancadas")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "teclas parametrizadas do firmware: camada 0-3, alvo de 1 byte do \
                         catálogo e janela de tempo. A prévia mostra os 4 bytes e o frame; \
                         escolher aqui só troca o rascunho, como qualquer keycode.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                let kind = kb.advanced.kind;
                ui.horizontal_wrapped(|ui| {
                    for option in AdvancedKind::ALL {
                        ui.selectable_value(&mut kb.advanced.kind, option, option.label());
                    }
                });
                let hint = kb.advanced.kind.target_hint();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if kind.needs_layer() {
                        ui.label(
                            RichText::new("camada (0-3)")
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
                            RichText::new("alvo (keycode do catálogo)")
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
                            RichText::new("tempo (10-1000 ms, passo 10)")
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
                        if slot.is_none() {
                            ui.label(
                                RichText::new(
                                    "nenhuma tecla selecionada: a prévia usa a tecla 0, mas \
                                     nada entra no rascunho até escolher uma",
                                )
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
                            egui::Button::new(RichText::new("Usar tecla avançada").size(
                                theme.type_scale.button,
                            )),
                        )
                        .on_hover_text("põe os 4 bytes no rascunho da tecla selecionada; o Confirmar decide o envio")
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
            });
        }
        ui.add_space(10.0);

        // ------------------------------------------------ wide Basic Characters
        ui.label(
            RichText::new("Caracteres básicos")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new("letras, dígitos e símbolos")
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        ui.add_space(6.0);
        egui::Grid::new("grade-caracteres")
            .num_columns(grid_columns(ui.available_width()))
            .spacing(Vec2::new(4.0, 4.0))
            .show(ui, |ui| {
                let columns = grid_columns(ui.available_width());
                let mut column = 0;
                for group in ["Letras", "Dígitos", "Símbolos"] {
                    for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                        if widgets::keycap(
                            ui,
                            &theme,
                            option.label,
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
        ui.add_space(10.0);
        // ------------------------------------------- extended characters
        // The vendor's second panel (`拓展字符` / Extended Characters,
        // ff33264d.js): navigation, modifiers, arrows, F1–F24 and the numpad.
        // It is the same catalog, grouped, not a list of invented characters.
        egui::CollapsingHeader::new(
            RichText::new("Caracteres estendidos")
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
                RichText::new(
                    "navegação, modificadores, setas, F1–F24 e teclado numérico — o \
                     conjunto estendido do fornecedor",
                )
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
                            if widgets::keycap(
                                ui,
                                &theme,
                                option.label,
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
    /// The advanced inventory: the keys the 65 % block does not draw and the
    /// matrix slots that have no cap, where they used to live beside the
    /// keyboard. Only reachable with the advanced switch on.
    pub(crate) fn advanced_editor(&mut self, ui: &mut egui::Ui) {
        self.snapkey_editor(ui);
        ui.add_space(12.0);
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("Teclas fora do bloco")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(
                "três teclas que o firmware endereça mas o bloco de layout 65% não desenha",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(6.0);
        self.media_cluster(ui);
        ui.add_space(10.0);
        ui.label(
            RichText::new("Matriz")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(format!(
                "{} slots sem tecla física; clicar seleciona igual",
                layout::unmapped_slots().len()
            ))
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(4.0);
        self.matrix_strip(ui);
    }
    /// The session read-out: what the last write did and where the grid came
    /// from. This is the same report the old right-hand panel ended with.
    pub(crate) fn other_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let (source, profile) = match &self.pages.keyboard.layer {
            Some(layer) => (
                match layer.source {
                    Source::Device => "lido da placa (HID)",
                    Source::Capture => {
                        if self.debug {
                            "captura real embutida"
                        } else {
                            "exemplo local embutido"
                        }
                    }
                },
                profile_label(Some(layer.profile)),
            ),
            None => ("nenhuma leitura nesta sessão", profile_label(None)),
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ui.label(
                    RichText::new("Origem da grade")
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.add_space(4.0);
                for (key, value) in [
                    ("Fonte", source.to_string()),
                    ("Perfil", profile.clone()),
                    (
                        "Alterações pendentes",
                        if self
                            .pages
                            .keyboard
                            .layer
                            .as_ref()
                            .map(|l| l.dirty())
                            .unwrap_or(false)
                        {
                            "sim".to_string()
                        } else {
                            "não".to_string()
                        },
                    ),
                    ("dry-run", sim(self.dry_run).to_string()),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(key)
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
                    RichText::new("Última escrita")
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
                RichText::new("nenhuma escrita nesta sessão")
                    .small()
                    .color(p.text_muted),
            );
            return;
        };
        let plan = &report.plan;
        ui.label(RichText::new("última escrita").small().color(p.text_muted));
        ui.label(
            RichText::new(format!(
                "tecla {} · perfil {} · {}",
                plan.slot,
                plan.profile + 1,
                plan.model
            ))
            .small(),
        );
        let read_line = match &report.outcome.verdict {
            Verdict::Simulated => "lido   — (dry-run não lê)".to_string(),
            _ => format!(
                "lido   {}",
                report
                    .outcome
                    .read_back
                    .map(|value| frame::hex(&value))
                    .unwrap_or_else(|| "—".to_string())
            ),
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
                ui.label(RichText::new("read-back confere: o firmware aceitou").color(p.ok));
            }
            Verdict::Simulated => {
                ui.label(
                    RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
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
                    RichText::new("A leitura de volta não confere")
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
                if ui.button("Restaurar o valor original…").clicked() {
                    let restore = plan.reversed();
                    self.confirm = Some(Confirmed::new(
                        ConfirmAction::Slot(restore.clone()),
                        confirm_view_slot(&restore),
                    ));
                }
            }
            Verdict::Canceled => {
                ui.label(RichText::new("cancelado; nada foi confirmado").color(p.warn));
            }
            Verdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
            }
        }
    }
    pub(crate) fn keymap_page(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let mut want_read = false;
        let mut want_capture = false;
        let mut want_custom = false;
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
        egui::ScrollArea::vertical()
            .id_salt("pagina-teclado")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // The dense strip (device, mode, profile, toggles) is the only chrome
                // above the keyboard: one line, embedded in the content area.
                self.control_strip(ui);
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
                let legend_width = 164.0;
                let width_cap = ((ui.available_width() - legend_width - theme.spacing.lg)
                    .clamp(360.0, 700.0))
                .min(700.0);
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
                // Keyboard on the left, the state legend in a vertical column on its
                // right, drawn straight on the workspace like the vendor app — no
                // extra card around them.
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(keyboard_width);
                        self.keyboard(ui, None, keyboard_width);
                    });
                    ui.add_space(theme.spacing.lg);
                    // The legend is a long column — every switch name the record
                    // publishes — and it used to stretch this row to 1359 px,
                    // which pushed the tab strip and the editor below the
                    // window. It gets the plate's height and scrolls on its own.
                    egui::ScrollArea::vertical()
                        .id_salt("legenda-teclado")
                        .max_height(split.keyboard)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // The scroll area inherits the row's horizontal
                            // layout, so the column is built explicitly here;
                            // otherwise the legend lays itself out sideways and
                            // the page grows a few thousand pixels wide.
                            ui.vertical(|ui| {
                                ui.set_width(legend_width);
                                if widgets::primary_button_enabled(
                                    ui,
                                    &theme,
                                    read_button_enabled(self.is_demo(), self.job.is_some()),
                                    "Ler da placa",
                                    if self.is_demo() {
                                        "modo demonstração: a grade já é o exemplo \
                                         embutido; sem a placa conectada não há o que ler"
                                    } else {
                                        "uma leitura já está em andamento"
                                    },
                                )
                                .clicked()
                                {
                                    want_read = true;
                                }
                                ui.add_space(4.0);
                                // The vendor's `Read from Custom Layer` is the
                                // same keymap read; this button declares that
                                // instead of pretending a second map exists.
                                if widgets::primary_button_enabled(
                                    ui,
                                    &theme,
                                    read_button_enabled(self.is_demo(), self.job.is_some()),
                                    "Ler da camada Custom",
                                    "a leitura da camada Custom é a mesma do keymap: \
                                     o transporte não devolve outro bloco",
                                )
                                .clicked()
                                {
                                    want_custom = true;
                                }
                                if crate::debug::enabled() {
                                    ui.label(
                                        RichText::new(self.pages.keyboard.custom_layer.line())
                                            .size(theme.type_scale.micro)
                                            .color(theme.palette.text_faint),
                                    );
                                }
                                ui.add_space(4.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(if crate::debug::enabled() {
                                                "Captura real (troca a placa e liga o dry-run)"
                                            } else {
                                                "Carregar exemplo local (liga o dry-run)"
                                            })
                                            .size(theme.type_scale.small),
                                        )
                                        .min_size(Vec2::new(0.0, 24.0)),
                                    )
                                    .clicked()
                                {
                                    want_capture = true;
                                }
                                ui.add_space(6.0);
                                self.keyboard_legend(ui);
                            });
                        });
                });

                ui.add_space(6.0);
                // What is left of the window after the row that was just drawn:
                // the tabs and the panel take exactly this, so the page ends on
                // the bottom bar with no dead gap and nothing below the fold.
                let remaining = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
                self.editor_tabs(ui, (remaining - KEYMAP_TAB_CHROME).max(EDITOR_MIN_HEIGHT));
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
            RichText::new("Tipo de switch")
                .size(theme.type_scale.micro)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(2.0);
        widgets::switch(
            ui,
            &theme,
            &mut self.pages.keyboard.switch_tint,
            "colorir por switch",
        )
        .on_hover_text(
            "pinta uma faixa na tecla com o tipo que o registro do modelo declara; \
             desligado, a grade volta a ser neutra",
        );
        let catalog = self.switch_catalog().cloned();
        match catalog {
            None => {
                ui.label(
                    RichText::new(
                        "o registro deste modelo não declara tipo de switch \
                         (switchTypes ausente): grade neutra, nenhum tipo inventado",
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
            }
            Some(catalog) => {
                ui.label(
                    RichText::new(catalog.summary_pt())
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
                // The real names the record publishes, translated only where the
                // supplier dictionary names the same switch.
                ui.add_space(2.0);
                ui.label(
                    RichText::new("nomes do registro")
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
                for name in &catalog.types {
                    let kind = switch_type::classify(name);
                    let text = switch_type::legend_label_for(Some(name), kind);
                    ui.label(RichText::new(text).size(theme.type_scale.micro).color(
                        if kind.known() {
                            kind.color()
                        } else {
                            p.text_muted
                        },
                    ));
                }
                match switch_type::tint_for(&catalog, choice) {
                    Some(kind) => {
                        ui.label(
                            RichText::new(format!(
                                "faixa {}: declaração do registro, não leitura por tecla",
                                kind.label()
                            ))
                            .size(theme.type_scale.micro)
                            .color(kind.color()),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(
                                "sem tipo único no registro: a grade fica neutra até você \
                                 escolher um dos tipos acima",
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                        );
                    }
                }
            }
        }
        self.switch_catalog_browser(ui, &theme);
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
                    switch_type::legend_label_for(Some(name), kind)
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
            RichText::new("Estados")
                .size(theme.type_scale.micro)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(2.0);
        widgets::legend_chip(ui, &theme, p.key_bg, p.key_border_idle, "repouso");
        widgets::legend_chip(ui, &theme, p.key_bg_selected, p.text, "selecionada");
        widgets::legend_chip(
            ui,
            &theme,
            p.key_bg_forbidden,
            p.key_border_forbidden,
            "desabilitada",
        );
        widgets::legend_chip(ui, &theme, p.key_bg_dirty, p.key_bg_dirty, "alterada");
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
                RichText::new("nenhuma camada carregada")
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            return;
        };
        let width = ui.available_width().min(width_cap).max(360.0);
        let switch = self.active_switch_kind();
        // Travel/RT numbers come from the magnetic reading, cloned once so the
        // loop can borrow the page mutably for clicks.
        let magnetic = self.pages.magnetic.reading.clone();
        let knob_zones = self
            .board()
            .map(|board| knob_zones_for_pair(board.vendor_id, board.product_id))
            .unwrap_or_else(|| Err("nenhuma placa selecionada: sem zonas de knob".to_string()));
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
        if plate_response.hovered() {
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
        let space_held = ui.input(|input| input.key_down(egui::Key::Space));
        if plate_response.dragged() {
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
        let view = canvas::Viewport::new(
            plate,
            Vec2::new(layout.width, layout.height),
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
            let label = usage::slot_label(value);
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
                sub: Some(slot.to_string()),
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
                    format!(" ({} teclas)", selection_len)
                } else {
                    String::new()
                };
                response.clone().context_menu(|ui| {
                    ui.label(
                        RichText::new(format!("tecla {slot} · {}", cap.name))
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.separator();
                    if ui
                        .button(format!("Aplicar a escolha{group}"))
                        .on_hover_text("usa a Nova tecla do painel, só no rascunho")
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::ApplyHere(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            value != KeySlot::None,
                            egui::Button::new(format!("Desabilitar{group}")),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Disable(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            value != original_value,
                            egui::Button::new("Restaurar o valor lido"),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Restore(slot));
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            clipboard.is_some_and(|source| source != slot),
                            egui::Button::new("Colar a tecla copiada"),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::Paste(slot));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Selecionar todas").clicked() {
                        key_menu = Some(KeyMenu::SelectAll);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            !self.pages.keyboard.selection.is_empty(),
                            egui::Button::new("Cancelar seleção"),
                        )
                        .clicked()
                    {
                        key_menu = Some(KeyMenu::ClearSelection);
                        ui.close_menu();
                    }
                });
                if response.hovered() {
                    let mut text = format!("tecla {} · {}", slot, cap.name);
                    if cap.legend != label {
                        text.push_str(&format!(" ({})", cap.legend));
                    }
                    text.push('\n');
                    text.push_str(&label);
                    if let Some(fn_text) = &fn_text {
                        text.push_str(&format!("\nFn: {fn_text}"));
                    }
                    if let Some(kind) = switch {
                        text.push_str(&format!(
                            "\ntipo de switch: {} (registro do modelo)",
                            kind.label()
                        ));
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
                                    format!(
                                        "knob · {} escolhido (consumer 0x{:04x}, registro do \
                                         fornecedor); confirme para gravar na tecla",
                                        spec.label, spec.consumer
                                    ),
                                );
                            }
                        }
                        let text = zone
                            .and_then(|zone| zones.iter().find(|spec| spec.zone == zone))
                            .map(|spec| {
                                format!(
                                    "{}\nconsumer 0x{:04x} · função do knob no registro do \
                                     fornecedor; clique para usar na tecla",
                                    spec.label, spec.consumer
                                )
                            })
                            .unwrap_or_else(|| "Knob · escolha uma das três zonas".to_string());
                        response.clone().on_hover_text(text);
                    }
                }
                Err(reason) => {
                    if let Some(response) = &knob_response {
                        if response.clicked() {
                            self.note(true, format!("knob sem zonas: {reason}"));
                        }
                        response
                            .clone()
                            .on_hover_text(format!("Knob · sem zona: {reason}"));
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
                    RichText::new("canvas do teclado")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.separator();
                if ui.button("Selecionar todas").clicked() {
                    plate_select_all = true;
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        !self.pages.keyboard.selection.is_empty(),
                        egui::Button::new("Cancelar seleção"),
                    )
                    .clicked()
                {
                    plate_clear = true;
                    ui.close_menu();
                }
                ui.separator();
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
            });
        }
        if plate_select_all {
            let count = self.select_all_slots();
            self.note(
                true,
                format!("{count} tecla(s) selecionadas; os ajustes valem para o grupo"),
            );
        }
        if plate_clear {
            self.clear_selection();
            self.note(true, "seleção cancelada; nenhuma tecla está selecionada");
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
        let mut undo = false;
        let mut redo = false;
        let mut recentre = false;
        let mut pick_layout = None;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("layout-modelo")
                .width(340.0)
                .selected_text(if crate::debug::enabled() {
                    self.pages.keyboard.layout().label()
                } else {
                    "Layout 65%".to_string()
                })
                .show_ui(ui, |ui| {
                    for (index, layout) in crate::layouts::LAYOUTS.iter().enumerate() {
                        if ui
                            .selectable_label(self.pages.keyboard.layout == index, layout.label())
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
            undo = ui
                .add_enabled(can_undo, egui::Button::new("Desfazer · Ctrl+Z").small())
                .on_hover_text("volta a edição pendente um passo; nada é enviado à placa")
                .clicked();
            redo = ui
                .add_enabled(can_redo, egui::Button::new("Refazer · Ctrl+Y").small())
                .clicked();
            ui.label(
                RichText::new("+ / − zoom · setas movem · Ctrl+0 recentra")
                    .size(theme.type_scale.micro)
                    .color(theme.palette.text_faint),
            );
            if pan_offset != Vec2::ZERO {
                recentre = ui.button("Recentrar").clicked();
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
                let text = format!("{}  ·  tecla {slot}", usage::slot_label(value));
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
            RichText::new(
                "o firmware endereça 128 posições por camada; estas não têm posição no bloco de layout 65% \
                 e continuam editáveis por aqui",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        ui.horizontal_wrapped(|ui| {
            for slot in layout::unmapped_slots() {
                let value = layer.slots[slot as usize];
                let label = usage::slot_label(value);
                let short = if label == "transparente" {
                    "—".to_string()
                } else {
                    cap(&label, 1.0, 20.0)
                };
                let selected = self.pages.keyboard.selection.contains(slot)
                    || self.pages.keyboard.selected_slot == Some(slot);
                let text = RichText::new(format!("{slot:3} {short}"))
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
                    .on_hover_text(format!("tecla {slot} · {label}"))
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
            self.note(false, "nenhuma camada carregada: nada a aplicar");
            return 0;
        };
        let changed = apply_choice_to_selection(layer, &slots, self.pages.keyboard.choice);
        if changed == 0 {
            self.note(
                true,
                "as teclas selecionadas já têm esse valor; nada mudou no rascunho",
            );
        } else {
            self.note(
                true,
                format!(
                    "{changed} tecla(s) receberam {} no rascunho (nada foi enviado)",
                    crate::usage::slot_label(self.pages.keyboard.choice.to_slot())
                ),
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
            self.note(false, "nenhuma camada carregada: nada a aplicar");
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
                    self.note(true, "as teclas já têm esse valor; nada mudou no rascunho");
                } else {
                    self.note(
                        true,
                        format!(
                            "{changed} tecla(s) receberam {} no rascunho (nada foi enviado)",
                            usage::slot_label(self.pages.keyboard.choice.to_slot())
                        ),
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
                            format!("tecla {source} copiada; escolha o destino e use Colar"),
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
                    format!("{count} tecla(s) selecionadas; os ajustes valem para o grupo"),
                );
            }
            KeyMenu::ClearSelection => {
                self.clear_selection();
                self.note(true, "seleção cancelada; nenhuma tecla está selecionada");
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
        let rows: [(&str, &str); 4] = if debug {
            [
                (
                    "Keymap inteiro (bulk 0x0A, 80 páginas)",
                    "aplica a região keymap_layers de um backup",
                ),
                ("Iluminação (LEDPARAM)", "sem caminho verificado nesta GUI"),
                (
                    "Macros (SET_MACRO 0x0B, 5 páginas por slot)",
                    "aba Macro; só salva com confirmação mostrando os frames",
                ),
                (
                    "Configurações do teclado e ajustes do mouse",
                    "abas Ajustes e Mouse; um frame por escrita, com o hex no diálogo",
                ),
            ]
        } else {
            [
                (
                    "Keymap inteiro (todas as camadas)",
                    "aplica a região keymap_layers de um backup",
                ),
                ("Iluminação", "sem caminho verificado nesta GUI"),
                (
                    "Macros",
                    "aba Macro; só salva com confirmação antes de enviar",
                ),
                (
                    "Configurações do teclado e ajustes do mouse",
                    "abas Ajustes e Mouse; cada escrita pede confirmação",
                ),
            ]
        };
        for (index, (title, note)) in rows.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(widgets::strong(&theme, *title, theme.type_scale.body));
                widgets::pill(ui, &theme, "não verificado", PillTone::Danger);
            });
            ui.label(
                RichText::new(*note)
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
                    .add_enabled(can, egui::Button::new("Aplicar o keymap do backup…"))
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
                        RichText::new("leia um backup na aba Backup para escolher o arquivo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
            } else if index == 2 {
                if ui.button("Abrir a aba Macro").clicked() {
                    self.tab = Tab::Macro;
                }
            } else if index == 3 {
                if ui.button("Abrir a aba Ajustes").clicked() {
                    self.tab = Tab::Settings;
                }
                if ui.button("Abrir a aba Mouse").clicked() {
                    self.tab = Tab::Mouse;
                }
            } else {
                let _ = ui.add_enabled(false, egui::Button::new("indisponível nesta GUI"));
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

    /// Type one edit and record it the way `KeyboardPage::ui` does.
    fn edit(page: &mut KeyboardPage, choice: UsageCode) {
        let before = page.edit_state();
        page.choice = choice;
        page.history.record(before);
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
    fn the_slot_editor_draws_the_guided_disable_flow_not_just_the_menu_item() {
        let source = include_str!("keyboard.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(source.contains("Desabilitar tecla (passo a passo)"));
        assert!(source.contains("Confirmar limpeza"));
        assert!(source.contains("disabled_item_line"));
        assert!(source.contains("disable_armed"));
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
        // Both halves plus the tab strip are exactly the band: no clipped panel
        // and no dead gap under it.
        let total = split.keyboard + KEYMAP_TAB_CHROME + split.editor;
        assert!(
            (total - band(960.0)).abs() < 0.01,
            "teclado + abas + painel = {total}, faixa = {}",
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
