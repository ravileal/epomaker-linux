//! The Macro screen: reading the block, editing one slot and saving
//! it through the shared write engine.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::widgets::canvas;
use royuan_codec::keymap::PlaybackMode;
use royuan_codec::macro_edit::{MacroEvent, MACRO_SLOTS};
use rust_i18n::t;

/// Os três modos do seletor de reprodução (`循环 / 自动 / 按下`), na ordem do
/// fornecedor. `Press` é o `按下播放` / press-to-play documentado.
pub const PLAYBACK_MODES: [PlaybackMode; 3] =
    [PlaybackMode::LOOP, PlaybackMode::AUTO, PlaybackMode::PRESS];

/// Repetições mínimas do `Loop Count` (`nr.MIN_LOOP_COUNT`, `bundle.pretty.js:1141`).
pub const LOOP_MIN: u16 = 1;
/// Repetições máximas do modelo (`nr.MAX_LOOP_COUNT`, `bundle.pretty.js:1142`).
pub const LOOP_MAX: u16 = 255;
/// Intervalo máximo de um passo (`nr.MAX_INTERVAL`, `bundle.pretty.js:1145`).
pub const INTERVAL_MAX_MS: u16 = 65_535;
/// Intervalo que o fornecedor usa como padrão (`nr.DEFAULT_INTERVAL`,
/// `bundle.pretty.js:1146`): o valor do passo novo com o intervalo fixo desligado.
pub const INTERVAL_DEFAULT_MS: u16 = 50;
/// Nome padrão de um macro novo (`macro.newMacro`, `bundle.pretty.js:4771`).
pub const NEW_MACRO_NAME: &str = "Novo macro";

/// Um passo como a lista desenha: uma tecla e o intervalo que a segue.
///
/// O texto do editor continua sendo a fonte: o passo é derivado dos eventos
/// (`MacroEvent::Key` mais os `MacroEvent::Delay` que vêm logo depois), e toda
/// edição reescreve o texto com os mesmos tokens `press/release` e `delay(N)`
/// que o codec já lê. Nenhum evento novo nasce aqui.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MacroStep {
    pub(crate) usage: u8,
    pub(crate) mods: u8,
    pub(crate) down: bool,
    /// Soma dos `delay(N)` que seguem esta tecla no texto.
    pub(crate) delay_ms: u16,
}

/// O passo do fornecedor que este editor ainda não sabe montar, com o motivo.
///
/// `macro.coordinate` e `macro.mouse` existem no menu do original
/// (`bundle.pretty.js:23636-23648`), mas o nosso codec só codifica tecla e
/// espera: o menu mostra a opção desabilitada em vez de inventar um evento.
pub const UNMODELLED_STEPS: [(&str, &str); 2] = [
    (
        "Coordinate (coordenada)",
        "o original tem este passo, o nosso ainda não: o formato do macro só codifica tecla e espera",
    ),
    (
        "Mouse (mouse)",
        "o original tem este passo, o nosso ainda não: o formato do macro só codifica tecla e espera",
    ),
];

/// O rótulo que a tela mostra para cada modo.
///
/// PT/EN, sem o texto do fornecedor: o nome chinês de cada modo (`循环`,
/// `自动`, `按下`) fica na documentação do codec, e a tela desenha só o nome
/// que a fonte embarcada cobre.
pub fn playback_label(mode: PlaybackMode) -> &'static str {
    match mode.wire() {
        0 => "Loop",
        1 => "Auto",
        _ => "Press (Press to Play)",
    }
}

/// O alias documentado: `按下播放` (o nome do fornecedor para o modo `2`) é o
/// mesmo valor, não um quarto modo. O nome chinês fica aqui e no codec; a nota
/// desenhada é PT-BR porque a fonte embarcada não tem glifos Han.
pub const PRESS_TO_PLAY_ALIAS: &str =
    "Press to Play é o alias do modo press (`MacroMode::PRESS_TO_PLAY`): mesmo \
     byte 2, não um modo separado";

/// O slot `0x09` que liga `index` ao macro no modo escolhido.
///
/// Byte 0 é o tag, byte 1 é o [`PlaybackMode`], byte 2 é o índice do macro e
/// byte 3 é zero — exatamente o que `configToMatrix` grava. O codec recusa um
/// modo acima de 2 (`PlaybackMode::try_from_wire`) e o `encode_checked` repete
/// a checagem antes do frame.
pub fn playback_slot(mode: PlaybackMode, index: u8) -> Result<[u8; 4], String> {
    KeySlot::Macro {
        mode: mode.macro_mode(),
        index,
    }
    .encode_checked()
    .map_err(|error| {
        if crate::debug::enabled() {
            format!("o codec recusou o slot 0x09: {error}")
        } else {
            t!(
                "macro.error_playback_refused_codec",
                error = error.to_string()
            )
            .into_owned()
        }
    })
}

/// O mesmo slot a partir do byte cru (0..=2). `3` é recusado aqui, antes de
/// qualquer frame, com a faixa do codec.
pub fn playback_slot_from_byte(byte: u8, index: u8) -> Result<[u8; 4], String> {
    let mode = PlaybackMode::try_from_wire(byte).map_err(|error| {
        t!(
            "macro.error_playback_byte",
            byte = byte,
            error = error.to_string()
        )
        .into_owned()
    })?;
    playback_slot(mode, index)
}

/// An open macro slot in the editor.
#[derive(Clone, Debug)]
pub(crate) struct MacroEditor {
    pub(crate) slot: usize,
    pub(crate) name: String,
    pub(crate) text: String,
    /// Modo de reprodução que o slot `0x09` desta ligação vai gravar no byte 1.
    pub(crate) playback: PlaybackMode,
    pub(crate) draft: Option<MacroDraft>,
    pub(crate) error: Option<String>,
    /// What the slot held when it was opened (empty for a free slot).
    pub(crate) before_text: String,
    pub(crate) before_bytes: [u8; 256],
    /// `true` when the slot was free, i.e. this is an insert.
    pub(crate) free_slot: bool,
    /// Where this editor came from: a board read or a local fixture.
    pub(crate) source: Source,
    /// Buffer of the text-step field (1..=3 characters).
    pub(crate) text_step: String,
    /// Text steps inserted in this editing session, shown as their own rows.
    pub(crate) text_steps: Vec<macros::TextStep>,
    /// Typed refusal of the last text-step attempt.
    pub(crate) text_error: Option<String>,
    /// Desfazer/refazer dos passos de texto deste editor: o texto e a lista de
    /// passos antes de cada inserção, com teto.
    pub(crate) history: canvas::History<(String, Vec<macros::TextStep>)>,
    /// `Fixed Interval` do fornecedor: o mesmo `ms` em todo passo novo e, depois
    /// de confirmar, nos passos que já existem.
    pub(crate) fixed_interval: bool,
    /// O valor do campo do `Fixed Interval`, em ms.
    pub(crate) fixed_ms: u16,
    /// Confirmação inline do `Clear` (mesmo teor do fornecedor), desenhada na
    /// própria página porque limpar passos não é uma escrita na placa.
    pub(crate) pending_clear: bool,
    /// Intervalo fixo esperando a confirmação para reescrever os passos que já
    /// existem.
    pub(crate) pending_fixed_ms: Option<u16>,
}

pub(crate) struct MacroPage {
    pub(crate) macro_rows: Vec<MacroRow>,
    pub(crate) macro_skipped: Vec<String>,
    pub(crate) macro_echoed_pages: u8,
    pub(crate) macro_empty_slots: usize,
    pub(crate) macro_source: Option<Source>,
    pub(crate) macro_editor: Option<MacroEditor>,
    pub(crate) macro_outcome: Option<(u8, MacroOutcome)>,
    /// Página da lista de macros: oito linhas por página, com input e elipses.
    pub(crate) pager: canvas::Pager,
    /// Gravador in-app: keydown/keyup da janela viram press/release.
    pub(crate) recorder: canvas::Recorder,
    /// Captura de UMA tecla para o `Add Step` do fornecedor, no mesmo fluxo do
    /// gravador; `step_capture_at` é a posição onde o par press/release entra.
    pub(crate) step_capture: canvas::Recorder,
    pub(crate) step_capture_at: Option<usize>,
}

// ---------------------------------------------------------------------------
// Textos do fornecedor, traduzidos para o que este app realmente faz
// ---------------------------------------------------------------------------

/// `Delete Success`: o slot saiu da lista local. O fornecedor não tem comando
/// de apagar macro, então a mensagem diz o que aconteceu de fato.
pub fn delete_success(slot: u8, frames: usize) -> String {
    if frames == 0 {
        t!("macro.delete_success_no_frames", slot = slot).into_owned()
    } else {
        t!("macro.delete_success_frames", slot = slot, frames = frames).into_owned()
    }
}

/// `Delete Failed`: nada foi removido da lista, com a causa.
pub fn delete_failure(slot: u8, error: &str) -> String {
    t!("macro.delete_failure", slot = slot, error = error).into_owned()
}

/// `Warning! The recorded scheme has unreleased keys` — o balanço press/release
/// já validado no backup (`epomaker_backup::macro_balance`), agora na tela.
pub fn unreleased_warning(kind: &epomaker_backup::macro_balance::MacroBalanceKind) -> String {
    t!("macro.unreleased_warning", kind = kind.to_string()).into_owned()
}

/// `Press event` / `Release event` / delay, o rótulo de cada passo do macro.
///
/// `debug` picks the wire spelling: the diagnostic mode prints the modifier
/// bitmask in hex, the product mode names the held modifiers.
pub fn event_label(event: &royuan_codec::macro_edit::MacroEvent, debug: bool) -> String {
    match event {
        MacroEvent::Key {
            usage,
            mods,
            down,
            delay_ms,
        } => {
            let name = royuan_codec::macro_edit::key_name(*usage);
            let verb = if *down {
                t!("macro.event.press")
            } else {
                t!("macro.event.release")
            };
            let mut text = t!("macro.event.key_line", verb = verb, name = name).into_owned();
            if *mods != 0 {
                if debug {
                    text.push_str(&format!(" (mods 0x{mods:02x})"));
                } else {
                    text.push_str(
                        &t!("macro.event.with_mods", mods = modifier_names(*mods)).into_owned(),
                    );
                }
            }
            if *delay_ms != 0 {
                text.push_str(&t!("macro.event.wait", ms = delay_ms).into_owned());
            }
            text
        }
        MacroEvent::Delay { ms } => t!("macro.event.delay_only", ms = ms).into_owned(),
    }
}

/// The held modifiers by name, in HID bit order (`0x01` .. `0x80`). Unknown
/// bits are dropped: the product line never names a byte value.
fn modifier_names(mods: u8) -> String {
    let names: [(u8, &str, bool); 8] = [
        (0x01, "Ctrl", false),
        (0x02, "Shift", false),
        (0x04, "Alt", false),
        (0x08, "Gui", false),
        (0x10, "Ctrl", true),
        (0x20, "Shift", true),
        (0x40, "Alt", true),
        (0x80, "Gui", true),
    ];
    names
        .iter()
        .filter(|(bit, _, _)| mods & *bit != 0)
        .map(|(_, name, right)| {
            if *right {
                t!("macro.modifier_right", name = name).into_owned()
            } else {
                (*name).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

// ---------------------------------------------------------------------------
// Passos: o texto continua a fonte, a lista é a visão do fornecedor
// ---------------------------------------------------------------------------

/// The steps of a macro as the vendor's event list draws them: one row per
/// key, carrying the delay that follows it.
///
/// A `MacroEvent::Delay` folds into the key before it — exactly how the wire
/// stores it (`Macro::expand`) — so the row's milliseconds are one number even
/// when the text spells them as a separate `delay(N)` token.
pub(crate) fn steps_of(mac: &Macro) -> Vec<MacroStep> {
    let mut steps: Vec<MacroStep> = Vec::new();
    for event in &mac.events {
        match *event {
            MacroEvent::Key {
                usage,
                mods,
                down,
                delay_ms,
            } => steps.push(MacroStep {
                usage,
                mods,
                down,
                delay_ms,
            }),
            MacroEvent::Delay { ms } => {
                if let Some(last) = steps.last_mut() {
                    last.delay_ms = last.delay_ms.saturating_add(ms);
                }
            }
        }
    }
    steps
}

/// Rebuild the event list from the step view: each key plus one `delay(N)`
/// token when it has an interval, the spelling [`Macro::to_text`] already
/// produces. A delay that belonged to no key is not carried over — such a text
/// is not a valid draft anyway.
fn rebuilt_macro(mac: &Macro, steps: &[MacroStep]) -> Macro {
    let mut events = Vec::new();
    let mut next = 0;
    for event in &mac.events {
        if !matches!(*event, MacroEvent::Key { .. }) {
            continue;
        }
        let Some(step) = steps.get(next) else {
            break;
        };
        next += 1;
        events.push(MacroEvent::Key {
            usage: step.usage,
            mods: step.mods,
            down: step.down,
            delay_ms: 0,
        });
        if step.delay_ms != 0 {
            events.push(MacroEvent::delay(step.delay_ms));
        }
    }
    // Extra steps (an insertion always keeps the count in step) still render.
    for step in steps.get(next..).unwrap_or_default() {
        events.push(MacroEvent::Key {
            usage: step.usage,
            mods: step.mods,
            down: step.down,
            delay_ms: 0,
        });
        if step.delay_ms != 0 {
            events.push(MacroEvent::delay(step.delay_ms));
        }
    }
    Macro {
        name: mac.name.clone(),
        repeat: mac.repeat,
        events,
    }
}

fn text_with_steps(text: &str, steps: &[MacroStep]) -> Result<String, String> {
    let (slot, mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    Ok(rebuilt_macro(&mac, steps).to_text(slot))
}

/// Set the interval of one step, rewriting only that step's `delay(N)`.
pub(crate) fn step_delay_text(text: &str, step: usize, ms: u16) -> Result<String, String> {
    let (_, mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    let mut steps = steps_of(&mac);
    let Some(found) = steps.get_mut(step) else {
        return Err(t!("macro.error_step_missing", step = step + 1).into_owned());
    };
    found.delay_ms = ms.min(INTERVAL_MAX_MS);
    text_with_steps(text, &steps)
}

/// Insert a press/release pair for `usage` at `at` (0 = before the first step,
/// `steps` = after the last one), the pair separated by `interval_ms`.
pub(crate) fn insert_key_steps_text(
    text: &str,
    at: usize,
    usage: u8,
    mods: u8,
    interval_ms: u16,
) -> Result<String, String> {
    let (_, mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    let mut steps = steps_of(&mac);
    let at = at.min(steps.len());
    steps.insert(
        at,
        MacroStep {
            usage,
            mods,
            down: true,
            delay_ms: interval_ms.min(INTERVAL_MAX_MS),
        },
    );
    steps.insert(
        at + 1,
        MacroStep {
            usage,
            mods,
            down: false,
            delay_ms: 0,
        },
    );
    text_with_steps(text, &steps)
}

/// Rewrite every existing step with the same interval.
pub(crate) fn fixed_interval_text(text: &str, ms: u16) -> Result<String, String> {
    let (_, mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    let mut steps = steps_of(&mac);
    for step in &mut steps {
        step.delay_ms = ms.min(INTERVAL_MAX_MS);
    }
    text_with_steps(text, &steps)
}

/// Set the `Loop Count` (`repeat`) of the draft, inside the model's bounds.
pub(crate) fn repeat_text(text: &str, repeat: u16) -> Result<String, String> {
    let (slot, mut mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    mac.repeat = repeat.clamp(LOOP_MIN, LOOP_MAX);
    Ok(mac.to_text(slot))
}

/// The `Clear` of the vendor: the step list empties and the slot stays. The
/// text keeps the header (`macro(N) name=… repeat=… empty`) so the next step
/// can still parse it, and the draft is invalid until a step comes back —
/// which is what disables Save with a visible reason.
pub(crate) fn cleared_text(text: &str) -> Result<String, String> {
    let (slot, mac) = Macro::parse_text(text.trim())
        .map_err(|error| t!("macro.syntax_error", error = error.to_string()).into_owned())?;
    Ok(Macro::new(mac.name, mac.repeat).to_text(slot))
}

/// The `repeat` the text carries, even when it is not a valid draft yet.
pub(crate) fn parsed_repeat(text: &str) -> u16 {
    Macro::parse_text(text.trim())
        .map(|(_, mac)| mac.repeat)
        .unwrap_or(LOOP_MIN)
}

/// `+ New Macro`: the smallest draft that saves — a closed press/release pair
/// with the vendor's default interval, no fixture involved.
pub(crate) fn new_macro_text(slot: usize) -> String {
    format!(
        "macro({slot}) name=\"{}\": press(A) delay({INTERVAL_DEFAULT_MS}) release(A)",
        t!("macro.new_name").into_owned()
    )
}

/// Why the `Save` button is disabled, in the order the operator can fix it.
/// The page shows this sentence next to the button, not only on hover.
pub(crate) fn save_block_reason(
    demo: bool,
    busy: bool,
    gen2: bool,
    source: &Source,
    has_draft: bool,
    steps: usize,
) -> Option<String> {
    if demo {
        return Some(t!("macro.save_reason_demo").into_owned());
    }
    if busy {
        return Some(t!("macro.save_reason_busy").into_owned());
    }
    if !gen2 {
        return Some(t!("macro.save_reason_not_gen2").into_owned());
    }
    if source != &Source::Device {
        return Some(t!("macro.save_reason_not_read").into_owned());
    }
    if steps == 0 {
        return Some(t!("macro.save_reason_no_steps").into_owned());
    }
    if !has_draft {
        return Some(t!("macro.save_reason_fix_text").into_owned());
    }
    None
}

/// The row's label, without the interval: the ms field is its own column.
pub(crate) fn step_label(step: &MacroStep, debug: bool) -> String {
    let name = royuan_codec::macro_edit::key_name(step.usage);
    let verb = if step.down {
        t!("macro.event.press")
    } else {
        t!("macro.event.release")
    };
    let mut text = t!("macro.event.key_line", verb = verb, name = name).into_owned();
    if step.mods != 0 {
        if debug {
            text.push_str(&format!(" (mods 0x{:02x})", step.mods));
        } else {
            text.push_str(
                &t!("macro.event.with_mods", mods = modifier_names(step.mods)).into_owned(),
            );
        }
    }
    text
}

/// O conjunto de macros é o "scheme" do fornecedor: uma gravação conferida
/// salva o esquema global, com este slot dentro dele.
pub fn scheme_saved(slot: u8, slots: usize) -> String {
    t!("macro.scheme_saved", slot = slot, slots = slots).into_owned()
}

/// The press/release balance of a slot, as the backup already validates it.
pub fn balance_warning(bytes: &[u8]) -> Option<String> {
    epomaker_backup::macro_balance::check_blob(bytes)
        .err()
        .map(|kind| unreleased_warning(&kind))
}

impl Default for MacroPage {
    fn default() -> Self {
        Self {
            macro_rows: Vec::new(),
            macro_skipped: Vec::new(),
            macro_echoed_pages: 0,
            macro_empty_slots: 0,
            macro_source: None,
            macro_editor: None,
            macro_outcome: None,
            pager: canvas::Pager::new(8),
            recorder: canvas::Recorder::default(),
            step_capture: canvas::Recorder::default(),
            step_capture_at: None,
        }
    }
}

/// Card de estado vazio para as abas atrás do switch "avançado": título,
/// explicação e o botão que liga o switch. Devolve `true` no clique.
pub(crate) fn advanced_gate_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    explanation: &str,
) -> bool {
    let mut enable = false;
    widgets::card(ui, theme, title, None, |ui| {
        ui.label(
            RichText::new(explanation)
                .size(theme.type_scale.small)
                .color(theme.palette.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        if ui
            .button(t!("macro.turn_advanced_on").into_owned())
            .clicked()
        {
            enable = true;
        }
    });
    enable
}

impl GuiApp {
    /// A local fixture, never device content: the editor needs something to
    /// show when no board is attached.
    pub(crate) fn load_sample(&mut self) {
        let text = macros::example_text(0);
        let draft = macros::draft_from_text(&text);
        self.pages.macro_page.macro_editor = Some(MacroEditor {
            slot: 0,
            name: t!("device.local_example").into_owned(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: String::new(),
            before_bytes: [0u8; 256],
            free_slot: true,
            source: Source::Capture,
            text,
            playback: PlaybackMode::LOOP,
            text_step: String::new(),
            text_steps: Vec::new(),
            text_error: None,
            history: canvas::History::new(16),
            fixed_interval: false,
            fixed_ms: INTERVAL_DEFAULT_MS,
            pending_clear: false,
            pending_fixed_ms: None,
        });
        self.pages.keyboard.sample_loaded = true;
        self.note(true, t!("macro.example_loaded_note").into_owned());
    }
    pub(crate) fn open_macro_row(&mut self, row: &MacroRow) {
        let draft = macros::draft_from_text(&row.text);
        self.pages.macro_page.macro_editor = Some(MacroEditor {
            slot: row.index,
            name: row.name.clone(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: row.text.clone(),
            before_bytes: row.bytes,
            free_slot: false,
            source: Source::Device,
            text: row.text.clone(),
            playback: PlaybackMode::LOOP,
            text_step: String::new(),
            text_steps: Vec::new(),
            text_error: None,
            history: canvas::History::new(16),
            fixed_interval: false,
            fixed_ms: INTERVAL_DEFAULT_MS,
            pending_clear: false,
            pending_fixed_ms: None,
        });
    }
    /// `+ New Macro` do fornecedor: um slot livre, nome padrão e o menor texto
    /// que salva.
    ///
    /// Não depende da fixture: quando a lista veio da placa, o slot livre é o
    /// próprio resultado da leitura e o editor nasce com a fonte `Device`. Sem
    /// essa leitura, o macro é um rascunho local e a página diz por que salvar
    /// está desabilitado.
    pub(crate) fn new_macro(&mut self) {
        let mut used: Vec<usize> = self
            .pages
            .macro_page
            .macro_rows
            .iter()
            .map(|row| row.index)
            .collect();
        if let Some(editor) = &self.pages.macro_page.macro_editor {
            used.push(editor.slot);
        }
        let Some(slot) = (0..MACRO_SLOTS).find(|slot| !used.contains(slot)) else {
            self.note(
                false,
                t!("macro.slots_busy", slots = MACRO_SLOTS).into_owned(),
            );
            return;
        };
        let text = new_macro_text(slot);
        let draft = match macros::draft_from_text(&text) {
            Ok(draft) => draft,
            Err(error) => {
                self.note(false, t!("macro.new_failed", error = error).into_owned());
                return;
            }
        };
        let source = match self.pages.macro_page.macro_source.as_ref() {
            Some(Source::Device) => Source::Device,
            _ => Source::Capture,
        };
        self.pages.macro_page.macro_editor = Some(MacroEditor {
            slot,
            name: t!("macro.new_name").into_owned(),
            draft: Some(draft),
            error: None,
            before_text: String::new(),
            before_bytes: [0u8; 256],
            free_slot: true,
            source,
            text,
            playback: PlaybackMode::LOOP,
            text_step: String::new(),
            text_steps: Vec::new(),
            text_error: None,
            history: canvas::History::new(16),
            fixed_interval: false,
            fixed_ms: INTERVAL_DEFAULT_MS,
            pending_clear: false,
            pending_fixed_ms: None,
        });
        self.note(
            true,
            t!("macro.new_created", slot = slot, ms = INTERVAL_DEFAULT_MS).into_owned(),
        );
    }

    /// Commit a candidate text only when the codec accepts it as a draft, so a
    /// step edit never leaves the editor invalid for a reason the operator did
    /// not choose.
    fn commit_macro_text(&mut self, candidate: String) -> Result<(), String> {
        let draft = macros::draft_from_text(&candidate)?;
        let Some(editor) = self.pages.macro_page.macro_editor.as_mut() else {
            return Err(t!("macro.no_open_macro").into_owned());
        };
        let before = (editor.text.clone(), editor.text_steps.clone());
        editor.history.record(before);
        editor.text = candidate;
        editor.draft = Some(draft);
        editor.error = None;
        editor.text_error = None;
        Ok(())
    }

    /// Adopt a text even when it is not a valid draft (the `Clear` case): the
    /// list empties and validation supplies the reason Save is disabled.
    fn adopt_macro_text(&mut self, candidate: String) {
        let Some(editor) = self.pages.macro_page.macro_editor.as_mut() else {
            return;
        };
        let before = (editor.text.clone(), editor.text_steps.clone());
        editor.history.record(before);
        editor.text = candidate;
        editor.text_steps.clear();
        editor.text_error = None;
        self.validate_macro_editor();
    }

    /// The per-step ms field: rewrites that step's `delay(N)` in the text.
    pub(crate) fn set_macro_step_delay(&mut self, step: usize, ms: u16) {
        let Some(text) = self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| editor.text.clone())
        else {
            return;
        };
        match step_delay_text(&text, step, ms) {
            Ok(candidate) => {
                if let Err(error) = self.commit_macro_text(candidate) {
                    self.note(
                        false,
                        t!("macro.interval_refused", error = error).into_owned(),
                    );
                }
            }
            Err(error) => self.note(
                false,
                t!("macro.interval_not_applied", error = error).into_owned(),
            ),
        }
    }

    /// Insert the captured key as a press/release pair — the `Add Step` of the
    /// vendor. `at` is the row the pair starts on; `usize::MAX` appends.
    pub(crate) fn insert_macro_key_step(&mut self, at: usize, usage: u8, mods: u8) {
        let Some((text, fixed, fixed_ms)) = self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| (editor.text.clone(), editor.fixed_interval, editor.fixed_ms))
        else {
            return;
        };
        let interval = if fixed { fixed_ms } else { INTERVAL_DEFAULT_MS };
        let at = match Macro::parse_text(text.trim()) {
            Ok((_, mac)) => at.min(steps_of(&mac).len()),
            Err(_) => at,
        };
        match insert_key_steps_text(&text, at, usage, mods, interval) {
            Ok(candidate) => match self.commit_macro_text(candidate) {
                Ok(()) => self.note(
                    true,
                    t!(
                        "macro.steps_inserted",
                        from = at + 1,
                        to = at + 2,
                        key = royuan_codec::macro_edit::key_name(usage),
                        interval = interval
                    )
                    .into_owned(),
                ),
                Err(error) => {
                    self.note(false, t!("macro.step_refused", error = error).into_owned())
                }
            },
            Err(error) => self.note(
                false,
                t!("macro.step_not_inserted", error = error).into_owned(),
            ),
        }
    }

    /// Apply the `Fixed Interval` to the steps that already exist, after the
    /// page asked for confirmation.
    pub(crate) fn apply_fixed_interval_to_steps(&mut self, ms: u16) {
        let Some(text) = self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| editor.text.clone())
        else {
            return;
        };
        if let Ok((_, mac)) = Macro::parse_text(text.trim()) {
            if steps_of(&mac).is_empty() {
                self.note(true, t!("macro.fixed_interval_no_steps").into_owned());
                return;
            }
        }
        match fixed_interval_text(&text, ms) {
            Ok(candidate) => match self.commit_macro_text(candidate) {
                Ok(()) => self.note(
                    true,
                    t!("macro.fixed_interval_applied", ms = ms).into_owned(),
                ),
                Err(error) => self.note(
                    false,
                    t!("macro.fixed_interval_refused", error = error).into_owned(),
                ),
            },
            Err(error) => self.note(
                false,
                t!("macro.fixed_interval_not_applied", error = error).into_owned(),
            ),
        }
    }

    /// `Clear Events`: empty the step list without deleting the slot.
    pub(crate) fn clear_macro_steps(&mut self) {
        let Some(text) = self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| editor.text.clone())
        else {
            return;
        };
        match cleared_text(&text) {
            Ok(candidate) => {
                self.adopt_macro_text(candidate);
                self.note(true, t!("macro.steps_cleared").into_owned());
            }
            Err(error) => self.note(false, t!("macro.clear_failed", error = error).into_owned()),
        }
    }

    /// The `Loop Count` field: writes the draft's `repeat`.
    pub(crate) fn set_macro_repeat(&mut self, repeat: u16) {
        let Some(text) = self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| editor.text.clone())
        else {
            return;
        };
        match repeat_text(&text, repeat) {
            Ok(candidate) => {
                if let Err(error) = self.commit_macro_text(candidate) {
                    self.note(
                        false,
                        t!("macro.repeat_not_applied", error = error).into_owned(),
                    );
                }
            }
            Err(error) => self.note(
                false,
                t!("macro.repeat_not_applied", error = error).into_owned(),
            ),
        }
    }

    /// Start the one-key capture of `Add Step`. `at` is the row the new pair
    /// starts on; `usize::MAX` appends.
    pub(crate) fn start_macro_step_capture(&mut self, at: usize, now: f64) {
        if self.pages.macro_page.recorder.is_active()
            || self.pages.macro_page.step_capture.is_active()
        {
            self.note(false, t!("macro.capture_busy").into_owned());
            return;
        }
        self.pages.macro_page.step_capture.start(now);
        self.pages.macro_page.step_capture_at = Some(at);
    }

    pub(crate) fn cancel_macro_step_capture(&mut self) {
        self.pages.macro_page.step_capture.clear();
        self.pages.macro_page.step_capture_at = None;
    }

    /// Drain this frame's keys into the one-key capture and insert the pair as
    /// soon as a press arrives. Esc cancels before the key becomes a step.
    fn poll_macro_step_capture(&mut self, ui: &egui::Ui) {
        if !self.pages.macro_page.step_capture.is_active()
            || self.pages.macro_page.macro_editor.is_none()
        {
            return;
        }
        let escape =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape {
            self.cancel_macro_step_capture();
            self.note(true, t!("macro.step_capture_canceled").into_owned());
            return;
        }
        canvas::recorder::capture(ui, &mut self.pages.macro_page.step_capture);
        let press = self
            .pages
            .macro_page
            .step_capture
            .events()
            .iter()
            .copied()
            .find(|event| event.down);
        if let Some(key) = press {
            let at = self.pages.macro_page.step_capture_at.unwrap_or(usize::MAX);
            self.cancel_macro_step_capture();
            self.insert_macro_key_step(at, key.usage, key.mods);
        }
    }

    /// Insert the 1..=3-character text step into the open macro.
    ///
    /// and expands to press/release records on the wire (there is no text
    /// opcode). The vendor's 248-unit budget is checked before the text
    /// changes, so a refusal leaves the editor untouched.
    pub(crate) fn insert_macro_text(&mut self) {
        let Some(editor) = self.pages.macro_page.macro_editor.as_mut() else {
            return;
        };
        let buffer = editor.text_step.clone();
        let step = match macros::TextStep::new(buffer.clone(), 0) {
            Ok(step) => step,
            Err(error) => {
                editor.text_error = Some(error.message());
                return;
            }
        };
        let before = (editor.text.clone(), editor.text_steps.clone());
        match macros::append_text(&editor.text, &step) {
            Ok(line) => {
                editor.history.record(before);
                editor.text = line;
                editor.text_step.clear();
                editor.text_error = None;
                editor.text_steps.push(step);
            }
            Err(error) => editor.text_error = Some(error.message()),
        }
        self.validate_macro_editor();
        if let Some(editor) = self.pages.macro_page.macro_editor.as_ref() {
            if let Some(error) = &editor.text_error {
                self.note(false, error.clone());
            } else {
                self.note(true, t!("macro.text_inserted", text = buffer).into_owned());
            }
        }
    }

    /// Ctrl+Z of the macro editor: undo the last inserted text step.
    pub(crate) fn undo_macro_step(&mut self) -> Option<String> {
        let editor = self.pages.macro_page.macro_editor.as_mut()?;
        let current = (editor.text.clone(), editor.text_steps.clone());
        let previous = editor.history.undo(current)?;
        editor.text = previous.0;
        editor.text_steps = previous.1;
        editor.text_error = None;
        let steps = editor.text_steps.len();
        self.validate_macro_editor();
        Some(t!("macro.undo_text", steps = steps).into_owned())
    }

    /// Ctrl+Y of the macro editor.
    pub(crate) fn redo_macro_step(&mut self) -> Option<String> {
        let editor = self.pages.macro_page.macro_editor.as_mut()?;
        let current = (editor.text.clone(), editor.text_steps.clone());
        let next = editor.history.redo(current)?;
        editor.text = next.0;
        editor.text_steps = next.1;
        editor.text_error = None;
        let steps = editor.text_steps.len();
        self.validate_macro_editor();
        Some(t!("macro.redo_text", steps = steps).into_owned())
    }

    pub(crate) fn validate_macro_editor(&mut self) {
        let Some(editor) = self.pages.macro_page.macro_editor.as_mut() else {
            return;
        };
        match macros::draft_from_text(&editor.text) {
            Ok(draft) => {
                editor.draft = Some(draft);
                editor.error = None;
            }
            Err(error) => {
                editor.draft = None;
                editor.error = Some(error);
            }
        }
    }
    pub(crate) fn read_macros(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if self.is_demo() {
            self.note(false, t!("macro.read_demo").into_owned());
            return;
        }
        if !board.supports_slot_write() {
            self.note(false, t!("macro.read_no_region").into_owned());
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, t!("macro.read_no_backend").into_owned());
            return;
        };
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Macros(session::read_macros(vid, pid, family)));
        });
        if let Err(error) = self.start(t!("macro.status_reading").into_owned(), rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_macro(&mut self) {
        let Some(editor) = self.pages.macro_page.macro_editor.clone() else {
            self.note(false, t!("macro.open_first").into_owned());
            return;
        };
        let Some(_draft) = &editor.draft else {
            self.note(
                false,
                t!(
                    "macro.fix_text_first",
                    error = editor
                        .error
                        .unwrap_or_else(|| t!("macro.invalid").into_owned())
                )
                .into_owned(),
            );
            return;
        };
        if let Err(refusal) = gate_macro_source(Some(&editor.source)) {
            self.note(false, refusal.message_localized());
            return;
        }
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if board.family_key != Some("gen2") {
            self.note(false, t!("macro.save_wrong_family").into_owned());
            return;
        }
        match MacroWritePlan::prepare(
            board.vendor_id,
            board.product_id,
            &board.model,
            editor.slot,
            &editor.before_text,
            &editor.text,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Macro(plan.clone()),
                    confirm_view_macro(&plan),
                ));
            }
            Err(error) => self.note(false, t!("macro.cannot_save", error = error).into_owned()),
        }
    }
    pub(crate) fn execute_macro_write(&mut self, plan: MacroWritePlan) {
        let board = self.board();
        let source = self.pages.macro_page.macro_source.as_ref();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Macro { source },
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Macro, &refusal);
            return;
        }
        let slot = plan.slot;
        if plan.dry_run {
            let accepted = plan.confirmed();
            let outcome = macros::execute(&mut writeflow::NullIo, &accepted);
            self.pages.macro_page.macro_outcome = Some((slot, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Macro,
                0,
                t!("macro.plan_built", slot = slot).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let accepted = plan.clone().confirmed();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_macro(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::MacroWritten(result));
        });
        if let Err(error) = self.start(t!("macro.status_sending", slot = slot).into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Macro,
                error,
            ));
        }
    }
    /// Drop the slot from the local model using `MacroBlock::delete`, which
    /// returns no frames — the vendor has no delete command for a macro.
    pub(crate) fn forget_macro(&mut self, slot: u8) -> Result<String, String> {
        let row = self
            .pages
            .macro_page
            .macro_rows
            .iter()
            .find(|row| row.index == slot as usize)
            .cloned()
            .ok_or_else(|| t!("macro.error_slot_not_listed", slot = slot).into_owned())?;
        let mac = Macro::decode(&row.bytes, row.name.clone()).map_err(|error| {
            t!(
                "macro.error_reread_slot",
                slot = slot,
                error = error.to_string()
            )
            .into_owned()
        })?;
        let mut block = MacroBlock::new();
        block.replace(slot as usize, mac).map_err(|error| {
            t!(
                "macro.error_slot_refused",
                slot = slot,
                error = error.to_string()
            )
            .into_owned()
        })?;
        let frames = block.delete(slot as usize).map_err(|error| {
            t!("macro.error_delete_refused", error = error.to_string()).into_owned()
        })?;
        self.pages
            .macro_page
            .macro_rows
            .retain(|row| row.index != slot as usize);
        if self
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .map(|editor| editor.slot)
            == Some(slot as usize)
        {
            self.pages.macro_page.macro_editor = None;
        }
        Ok(delete_success(slot, frames.len()))
    }
    /// Keep the list in step with a slot that just landed.
    pub(crate) fn upsert_macro_row(&mut self, slot: u8) {
        let Some(editor) = self.pages.macro_page.macro_editor.clone() else {
            return;
        };
        let Some(draft) = &editor.draft else {
            return;
        };
        let Ok(bytes) = draft.macro_.encode_slot() else {
            return;
        };
        let row = MacroRow {
            index: slot as usize,
            name: draft.macro_.name.clone(),
            events: draft.macro_.events.len(),
            wire_bytes: draft.wire_bytes,
            text: draft.macro_.to_text(slot as usize),
            bytes,
        };
        match self
            .pages
            .macro_page
            .macro_rows
            .iter_mut()
            .find(|row| row.index == slot as usize)
        {
            Some(existing) => *existing = row,
            None => {
                self.pages.macro_page.macro_rows.push(row);
                self.pages
                    .macro_page
                    .macro_rows
                    .sort_by_key(|row| row.index);
            }
        }
        if let Some(editor) = self.pages.macro_page.macro_editor.as_mut() {
            editor.before_text = editor.text.clone();
            editor.before_bytes = bytes;
            editor.free_slot = false;
        }
        self.pages.macro_page.macro_source = Some(Source::Device);
    }
    /// CTA de estado vazio das abas Macro e Fn: liga o switch "avançado".
    /// Fica numa função só para o teste afirmar o antes/depois do estado.
    pub(crate) fn enable_advanced(&mut self) {
        self.advanced = true;
    }
    pub(crate) fn macro_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        // Ctrl+Z / Ctrl+Y undo the inserted text steps while no field has
        // focus; a focused text editor keeps its own character undo.
        let editing = ui.ctx().memory(|memory| memory.focused().is_some());
        if !editing {
            let undo_key =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Z));
            let redo_key = ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                    || input.consume_key(
                        egui::Modifiers {
                            ctrl: true,
                            shift: true,
                            ..Default::default()
                        },
                        egui::Key::Z,
                    )
            });
            if undo_key {
                if let Some(text) = self.undo_macro_step() {
                    self.note(true, text);
                }
            }
            if redo_key {
                if let Some(text) = self.redo_macro_step() {
                    self.note(true, text);
                }
            }
        }
        // A running capture reads this frame's key events before anything is
        // drawn, so the events of the frame that presses "Parar" are still
        // counted (except the click itself, which is a pointer event).
        if self.pages.macro_page.recorder.is_active() {
            canvas::recorder::capture(ui, &mut self.pages.macro_page.recorder);
        }
        // A captura de UMA tecla do `Add Step` lê os eventos antes do desenho,
        // como o gravador: o par press/release entra assim que a tecla desce.
        self.poll_macro_step_capture(ui);
        let debug = crate::debug::enabled();
        // Estado vazio: um cartão com título, explicação e o CTA que liga o
        // switch. Nada de parágrafo solto no topo de 600 px de vazio.
        if !self.advanced {
            if advanced_gate_card(
                ui,
                &theme,
                &t!("macro.gate_title").into_owned(),
                &t!("macro.gate_explanation").into_owned(),
            ) {
                self.enable_advanced();
            }
            return;
        }

        ui.label(
            RichText::new(if debug {
                "Lista lida por GET_MACRO 0x8B; abrir um slot mostra o texto no formato do \
                 macro_edit (press/release/delay), com sintaxe e limite de 256 bytes conferidos \
                 antes de qualquer oferta de salvar."
                    .to_string()
            } else {
                t!("macro.intro_clean").into_owned()
            })
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        let mut want_sample = false;
        let mut want_new = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.advanced && self.job.is_none(),
                    egui::Button::new(t!("macro.new_button").into_owned()),
                )
                .on_hover_text(t!("macro.new_hover").into_owned())
                .on_disabled_hover_text(t!("macro.new_disabled_hover").into_owned())
                .clicked()
            {
                want_new = true;
            }
            if ui
                .add_enabled(
                    can_read,
                    egui::Button::new(t!("macro.read_button").into_owned()),
                )
                .on_disabled_hover_text(if self.is_demo() {
                    t!("macro.read_hover_demo").into_owned()
                } else {
                    t!("macro.read_hover_needs").into_owned()
                })
                .clicked()
            {
                want_read = true;
            }
            if ui
                .add_enabled(
                    self.advanced && self.job.is_none(),
                    egui::Button::new(if debug {
                        "Exemplo local (fixture)".to_string()
                    } else {
                        t!("macro.example_button").into_owned()
                    }),
                )
                .on_disabled_hover_text(t!("macro.example_disabled_hover").into_owned())
                .clicked()
            {
                want_sample = true;
            }
            if self.is_demo() {
                ui.label(
                    RichText::new(t!("macro.demo_empty_list").into_owned())
                        .small()
                        .color(p.text_muted),
                );
            }
        });
        if want_read {
            self.read_macros();
        }
        if want_sample {
            self.load_sample();
        }
        if want_new {
            self.new_macro();
        }

        if self.advanced {
            match (
                &self.pages.macro_page.macro_source,
                self.pages.macro_page.macro_rows.len(),
            ) {
                (Some(Source::Device), count) => ui.label(
                    RichText::new(
                        t!(
                            "macro.source_board",
                            count = count,
                            free = self.pages.macro_page.macro_empty_slots,
                            echoed = self.pages.macro_page.macro_echoed_pages
                        )
                        .into_owned(),
                    )
                    .small()
                    .color(p.text_muted),
                ),
                (Some(Source::Capture), count) => ui.label(
                    RichText::new(t!("macro.source_capture", count = count).into_owned())
                        .small()
                        .color(p.text_muted),
                ),
                (None, _) => ui.label(
                    RichText::new(t!("macro.no_macros_read").into_owned())
                        .small()
                        .color(p.text_muted),
                ),
            };
            for skip in self.pages.macro_page.macro_skipped.clone() {
                if debug {
                    ui.label(
                        RichText::new(format!("slot não decodificado · {skip}"))
                            .small()
                            .color(p.warn),
                    );
                }
            }

            if !self.pages.macro_page.macro_rows.is_empty() {
                ui.add_space(4.0);
                let rows = self.pages.macro_page.macro_rows.clone();
                let mut pager = self.pages.macro_page.pager.clone();
                pager.set_total(rows.len());
                let slice = pager.slice();
                let page_rows: Vec<MacroRow> = rows
                    .get(slice.clone())
                    .map(|slice| slice.to_vec())
                    .unwrap_or_default();
                let mut open_row: Option<MacroRow> = None;
                egui::Grid::new("macros-lista")
                    .num_columns(4)
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        for header in [
                            t!("macro.header.macro").into_owned(),
                            t!("macro.header.name").into_owned(),
                            t!("macro.header.events").into_owned(),
                            t!("macro.header.size").into_owned(),
                        ] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for row in &page_rows {
                            let selected = self
                                .pages
                                .macro_page
                                .macro_editor
                                .as_ref()
                                .map(|editor| editor.slot)
                                == Some(row.index);
                            if ui
                                .selectable_label(selected, format!("{:>2}", row.index))
                                .clicked()
                            {
                                open_row = Some(row.clone());
                            }
                            ui.label(RichText::new(&row.name).small());
                            ui.label(
                                RichText::new(
                                    if row.events == 1 {
                                        t!("macro.row_events_one", count = row.events).into_owned()
                                    } else {
                                        t!("macro.row_events_other", count = row.events).into_owned()
                                    }
                                )
                                .small()
                                .monospace(),
                            );
                            ui.label(
                                RichText::new(format!("{}/256 B", row.wire_bytes))
                                    .small()
                                    .monospace(),
                            );
                            ui.end_row();
                        }
                    });
                if let Some(row) = open_row {
                    self.open_macro_row(&row);
                }
                ui.add_space(4.0);
                let _ = canvas::pager_row(ui, &theme, "macros", &mut pager);
                self.pages.macro_page.pager = pager;
                let _ = slice;
            }
        }

        if let Some(editor) = self.pages.macro_page.macro_editor.clone() {
            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        t!(
                            "macro.editor_title",
                            slot = editor.slot,
                            name = editor.name.clone()
                        )
                        .into_owned(),
                    )
                    .strong(),
                );
                if editor.free_slot {
                    ui.label(
                        RichText::new(t!("macro.editor_draft_note").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                } else {
                    ui.label(
                        RichText::new(t!("common.read_from_board").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                }
            });

            let recording = self.pages.macro_page.recorder.is_active();
            let capturing = self.pages.macro_page.step_capture.is_active();
            let steps = editor
                .draft
                .as_ref()
                .map(|draft| steps_of(&draft.macro_))
                .unwrap_or_default();
            let repeat = parsed_repeat(&editor.text);
            let gen2 = self
                .board()
                .map(|board| board.family_key == Some("gen2"))
                .unwrap_or(false);
            let save_reason = save_block_reason(
                self.is_demo(),
                self.job.is_some(),
                gen2,
                &editor.source,
                editor.draft.is_some(),
                steps.len(),
            );
            let can_save = save_reason.is_none();

            // A linha superior do fornecedor: Loop Count e os modos de reprodução.
            let mut picked: Option<PlaybackMode> = None;
            let mut wanted_repeat: Option<u16> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(t!("macro.loop_count_label").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let mut shown = repeat;
                let loop_mode = editor.playback == PlaybackMode::LOOP;
                let response = ui.add_enabled(
                    loop_mode,
                    egui::DragValue::new(&mut shown)
                        .range(LOOP_MIN..=LOOP_MAX)
                        .speed(0.2),
                );
                if response.changed() {
                    wanted_repeat = Some(shown);
                }
                if !loop_mode {
                    let _ =
                        response.on_disabled_hover_text(t!("macro.loop_count_hover").into_owned());
                }
                ui.separator();
                for mode in PLAYBACK_MODES {
                    if ui
                        .selectable_label(editor.playback == mode, playback_label(mode))
                        .clicked()
                    {
                        picked = Some(mode);
                    }
                }
            });

            // A toolbar única, na ordem do fornecedor, acima da lista de passos.
            let mut start_recording = false;
            let mut start_step_capture: Option<usize> = None;
            let mut want_clear = false;
            let mut toggle_fixed = false;
            let mut fixed_ms_edit: Option<u16> = None;
            let mut want_save = false;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !recording && !capturing,
                        egui::Button::new(t!("macro.record_button").into_owned()),
                    )
                    .on_disabled_hover_text(t!("macro.record_disabled_hover").into_owned())
                    .clicked()
                {
                    start_recording = true;
                }
                ui.menu_button(t!("macro.add_menu").into_owned(), |ui| {
                    if ui.button(t!("macro.add_key").into_owned()).clicked() {
                        start_step_capture = Some(steps.len());
                        ui.close_menu();
                    }
                    for (label, _reason) in UNMODELLED_STEPS {
                        let (label, reason) = match label {
                            "Coordinate (coordenada)" => (
                                t!("macro.unmodelled.coordinate_label").into_owned(),
                                t!("macro.unmodelled.reason").into_owned(),
                            ),
                            "Mouse (mouse)" => (
                                t!("macro.unmodelled.mouse_label").into_owned(),
                                t!("macro.unmodelled.reason").into_owned(),
                            ),
                            other => (other.to_string(), _reason.to_string()),
                        };
                        let _ = ui
                            .add_enabled(false, egui::Button::new(label))
                            .on_disabled_hover_text(reason);
                    }
                });
                if ui
                    .add_enabled(
                        !capturing,
                        egui::Button::new(t!("macro.clear_button").into_owned()),
                    )
                    .on_hover_text(t!("macro.clear_hover").into_owned())
                    .clicked()
                {
                    want_clear = true;
                }
                let mut fixed = editor.fixed_interval;
                if ui
                    .checkbox(&mut fixed, t!("macro.fixed_interval_label").into_owned())
                    .on_hover_text(t!("macro.fixed_interval_hover").into_owned())
                    .changed()
                {
                    toggle_fixed = true;
                }
                let mut ms = editor.fixed_ms;
                if ui
                    .add_enabled(
                        editor.fixed_interval,
                        egui::DragValue::new(&mut ms)
                            .range(0..=INTERVAL_MAX_MS)
                            .suffix(" ms")
                            .speed(1.0),
                    )
                    .on_disabled_hover_text(t!("macro.fixed_interval_disabled_hover").into_owned())
                    .changed()
                {
                    fixed_ms_edit = Some(ms);
                }
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_save,
                    &t!("macro.save_button").into_owned(),
                    save_reason.as_deref().unwrap_or(""),
                )
                .clicked()
                {
                    want_save = true;
                }
            });
            // A nota vermelha do fornecedor, junto do botão que ela cobra.
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(t!("macro.no_save_note").into_owned())
                        .small()
                        .color(p.text_muted),
                );
                if let Some(reason) = save_reason {
                    ui.label(
                        RichText::new(
                            t!("macro.save_disabled_prefix", reason = reason).into_owned(),
                        )
                        .small()
                        .color(p.warn),
                    );
                }
            });

            let mut stop_recording = false;
            let mut cancel_recording = false;
            if recording {
                ui.horizontal(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("macro.recording_pill").into_owned(),
                        PillTone::Danger,
                    );
                    ui.label(
                        RichText::new(t!("macro.recording_note").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    if ui.button(t!("macro.stop_and_use").into_owned()).clicked() {
                        stop_recording = true;
                    }
                    if ui.button(t!("common.cancel").into_owned()).clicked() {
                        cancel_recording = true;
                    }
                });
                let captured = self.pages.macro_page.recorder.events().len();
                ui.label(
                    RichText::new(
                        t!(
                            "macro.captured_count",
                            count = captured,
                            dropped = self.pages.macro_page.recorder.dropped()
                        )
                        .into_owned(),
                    )
                    .small()
                    .color(p.text_muted),
                );
                ui.label(
                    RichText::new(t!("macro.capture_in_app_note").into_owned())
                        .small()
                        .color(p.text_muted),
                );
            }
            let mut cancel_capture = false;
            if capturing {
                ui.horizontal_wrapped(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("macro.step_capture_pill").into_owned(),
                        PillTone::Warn,
                    );
                    ui.label(
                        RichText::new(t!("macro.step_capture_note").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    if ui.button(t!("macro.cancel_capture").into_owned()).clicked() {
                        cancel_capture = true;
                    }
                });
            }

            // As duas confirmações desta página: limpar os passos e espalhar o
            // intervalo fixo pelos passos que já existem. Nenhuma das duas
            // escreve na placa.
            let mut confirm_clear = false;
            let mut cancel_clear = false;
            if editor.pending_clear {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("macro.clear_confirm_title").into_owned())
                            .strong()
                            .color(p.danger),
                    );
                    ui.label(
                        RichText::new(t!("macro.clear_confirm_text").into_owned())
                            .small()
                            .color(p.warn),
                    );
                    if widgets::primary_button(
                        ui,
                        &theme,
                        &t!("macro.clear_confirm_button").into_owned(),
                    )
                    .clicked()
                    {
                        confirm_clear = true;
                    }
                    if ui.button(t!("common.cancel").into_owned()).clicked() {
                        cancel_clear = true;
                    }
                });
            }
            let mut confirm_fixed: Option<u16> = None;
            let mut cancel_fixed = false;
            if let Some(ms) = editor.pending_fixed_ms {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t!("macro.fixed_interval_label").into_owned()).strong());
                    ui.label(
                        RichText::new(
                            t!("macro.fixed_confirm_text", ms = ms, count = steps.len())
                                .into_owned(),
                        )
                        .small()
                        .color(p.warn),
                    );
                    if widgets::primary_button(ui, &theme, &t!("macro.apply_button").into_owned())
                        .clicked()
                    {
                        confirm_fixed = Some(ms);
                    }
                    if ui.button(t!("common.cancel").into_owned()).clicked() {
                        cancel_fixed = true;
                    }
                });
            }

            // A lista de passos: uma linha por evento, com o intervalo em ms.
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t!("macro.step_list_title").into_owned())
                        .size(theme.type_scale.body),
                );
                ui.label(
                    RichText::new(t!("macro.step_count", count = steps.len()).into_owned())
                        .small()
                        .color(p.text_muted),
                );
            });
            if steps.is_empty() {
                ui.label(
                    RichText::new(t!("macro.no_steps").into_owned())
                        .small()
                        .color(p.text_muted),
                );
            } else {
                let editable = !recording && !capturing;
                let mut delay_edits: Vec<(usize, u16)> = Vec::new();
                let mut insert_after: Option<usize> = None;
                egui::Grid::new("macro-passos")
                    .num_columns(4)
                    .striped(true)
                    .spacing([12.0, 3.0])
                    .show(ui, |ui| {
                        for header in [
                            t!("macro.header.step").into_owned(),
                            t!("macro.header.action").into_owned(),
                            t!("macro.header.interval").into_owned(),
                            String::new(),
                        ] {
                            ui.label(RichText::new(header).small().color(p.text_muted));
                        }
                        ui.end_row();
                        for (index, step) in steps.iter().enumerate() {
                            ui.label(
                                RichText::new(format!("{:>2}", index + 1))
                                    .small()
                                    .monospace(),
                            );
                            ui.label(RichText::new(step_label(step, debug)).small());
                            let mut ms = step.delay_ms;
                            if ui
                                .add_enabled(
                                    editable,
                                    egui::DragValue::new(&mut ms)
                                        .range(0..=INTERVAL_MAX_MS)
                                        .suffix(" ms")
                                        .speed(1.0),
                                )
                                .changed()
                            {
                                delay_edits.push((index, ms));
                            }
                            if ui
                                .add_enabled(editable, egui::Button::new("+").small())
                                .on_hover_text(t!("macro.insert_after_hover").into_owned())
                                .clicked()
                            {
                                insert_after = Some(index + 1);
                            }
                            ui.end_row();
                        }
                    });
                for (index, ms) in delay_edits {
                    self.set_macro_step_delay(index, ms);
                }
                if let Some(at) = insert_after {
                    let now = ui.input(|input| input.time);
                    self.start_macro_step_capture(at, now);
                }
            }

            if let Some(error) = &editor.error {
                // Uma lista vazia por escolha (Clear) não é erro de texto: a
                // própria lista diz "No actions" e o Save diz o motivo.
                if !steps.is_empty() || Macro::parse_text(editor.text.trim()).is_err() {
                    ui.label(
                        RichText::new(t!("macro.invalid_text", error = error).into_owned())
                            .small()
                            .color(p.danger),
                    );
                }
            }
            if let Some(error) = &editor.text_error {
                ui.label(
                    RichText::new(t!("macro.text_step_refused", error = error).into_owned())
                        .small()
                        .color(p.danger),
                );
            }

            // O texto continua existindo como visão avançada: a lista e ele
            // mostram a mesma coisa, e o codec aceita de volta o que ele mesmo
            // escreve.
            let mut insert_text = false;
            ui.add_space(4.0);
            egui::CollapsingHeader::new(t!("macro.advanced_view_title").into_owned())
                .id_salt("macro-texto")
                .default_open(false)
                .show(ui, |ui| {
                    if recording || capturing {
                        ui.label(
                            RichText::new(t!("macro.capture_editing_note").into_owned())
                                .small()
                                .color(p.text_muted),
                        );
                        return;
                    }
                    let mut text = editor.text.clone();
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .code_editor()
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    if response.changed() {
                        if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                            live.text = text;
                        }
                        self.validate_macro_editor();
                    }
                    ui.label(
                        RichText::new(t!("macro.format_hint").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    // Macro de texto: o evento próprio do editor. O fio não
                    // tem opcode de texto, então o passo expande em
                    // press/release na hora de salvar.
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t!("macro.text_step_label").into_owned())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                            ui.add(
                                egui::TextEdit::singleline(&mut live.text_step)
                                    .hint_text(t!("macro.text_step_hint").into_owned())
                                    .char_limit(macros::TEXT_STEP_MAX_CHARS)
                                    .desired_width(78.0),
                            );
                        }
                        if ui
                            .button(t!("macro.insert_text_button").into_owned())
                            .on_hover_text(t!("macro.insert_text_hover").into_owned())
                            .clicked()
                        {
                            insert_text = true;
                        }
                    });
                    if !editor.text_steps.is_empty() {
                        let text_steps: Vec<String> = editor
                            .text_steps
                            .iter()
                            .map(|step| {
                                t!(
                                    "macro.text_step_row",
                                    text = step.text,
                                    count = step.events().len()
                                )
                                .into_owned()
                            })
                            .collect();
                        ui.label(
                            RichText::new(
                                t!("macro.text_steps_line", steps = text_steps.join(" · "))
                                    .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                });

            if let Some(draft) = &editor.draft {
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(format!(
                            "válido · {} eventos · {} registros no fio · {}/256 bytes · {} página(s) gen2",
                            draft.macro_.events.len(),
                            draft.records,
                            draft.wire_bytes,
                            draft.frames.len()
                        ))
                        .small()
                        .color(p.ok),
                    );
                    let budget = draft.budget;
                    ui.label(
                        RichText::new(format!(
                            "orçamento do fornecedor: {}/{} unidades · {}/{} registros no slot",
                            budget.units,
                            budget.limit,
                            budget.records,
                            royuan_codec::macro_edit::MAX_EVENTS
                        ))
                        .small()
                        .color(if budget.remaining() < 12 {
                            p.warn
                        } else {
                            p.text_muted
                        }),
                    );
                }
                ui.label(
                    RichText::new(if debug {
                        format!(
                            "o save envia {} bytes e confere relendo o slot; o resto do slot não é tocado",
                            draft.sent_bytes()
                        )
                    } else {
                        t!("macro.save_note_clean").into_owned()
                    })
                    .small()
                    .color(p.text_muted),
                );
                // O balanço press/release que o backup já exige, na tela: o
                // fornecedor chama isto de "Unreleased keys" e pede confirmação
                // antes de salvar.
                if let Ok(bytes) = draft.macro_.encode_slot() {
                    if let Some(warning) = balance_warning(&bytes) {
                        ui.label(
                            RichText::new(
                                t!("macro.unreleased_keys_prefix", warning = warning).into_owned(),
                            )
                            .small()
                            .color(p.warn),
                        );
                    }
                }
                if debug {
                    egui::CollapsingHeader::new(format!(
                        "frames de página ({} · header [0x0B, slot, page, 56, last, 0, 0, ck])",
                        draft.frames.len()
                    ))
                    .default_open(true)
                    .show(ui, |ui| {
                        for (page, head) in draft.head_hexes().iter().enumerate() {
                            ui.label(
                                RichText::new(format!("página {page}: {head} …"))
                                    .monospace()
                                    .small(),
                            );
                        }
                    });
                }
            }

            if let Some(mode) = picked {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.playback = mode;
                }
            }
            if let Some(repeat) = wanted_repeat {
                self.set_macro_repeat(repeat);
            }
            if toggle_fixed {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.fixed_interval = !live.fixed_interval;
                    if live.fixed_interval && !steps.is_empty() {
                        live.pending_fixed_ms = Some(live.fixed_ms);
                    }
                }
            }
            if let Some(ms) = fixed_ms_edit {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.fixed_ms = ms;
                    if live.fixed_interval && !steps.is_empty() {
                        live.pending_fixed_ms = Some(ms);
                    }
                }
            }
            if want_clear {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.pending_clear = true;
                }
            }
            if confirm_clear {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.pending_clear = false;
                }
                self.clear_macro_steps();
            }
            if cancel_clear {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.pending_clear = false;
                }
            }
            if let Some(ms) = confirm_fixed {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.pending_fixed_ms = None;
                }
                self.apply_fixed_interval_to_steps(ms);
            }
            if cancel_fixed {
                if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                    live.pending_fixed_ms = None;
                }
            }
            if insert_text {
                self.insert_macro_text();
            }
            if start_recording {
                let now = ui.input(|input| input.time);
                self.pages.macro_page.recorder.start(now);
                self.note(true, t!("macro.recording_started").into_owned());
            }
            if cancel_recording {
                self.pages.macro_page.recorder.clear();
                self.note(true, t!("macro.recording_canceled").into_owned());
            }
            if stop_recording {
                let line = self
                    .pages
                    .macro_page
                    .recorder
                    .to_text(editor.slot, &t!("macro.recording_name").into_owned());
                self.pages.macro_page.recorder.stop();
                match line {
                    Some(line) => {
                        if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                            live.text = line;
                        }
                        self.validate_macro_editor();
                        self.note(true, t!("macro.capture_applied").into_owned());
                    }
                    None => self.note(false, t!("macro.capture_empty").into_owned()),
                }
            }
            if let Some(at) = start_step_capture {
                let now = ui.input(|input| input.time);
                self.start_macro_step_capture(at, now);
                self.note(true, t!("macro.step_capture_started").into_owned());
            }
            if cancel_capture {
                self.cancel_macro_step_capture();
                self.note(true, t!("macro.step_capture_canceled").into_owned());
            }

            let editor = self.pages.macro_page.macro_editor.clone().unwrap_or(editor);

            // Modo de reprodução: o byte 1 do slot 0x09 que liga a tecla a este
            // macro. O seletor do fornecedor vive na página de macro
            // (`currentSelectedMacro.type`) e é o mesmo campo.
            {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if debug {
                        "Modo de reprodução (byte 1 do slot 0x09)".to_string()
                    } else {
                        t!("macro.playback_title_clean").into_owned()
                    })
                    .size(theme.type_scale.body),
                );
                let playback = editor.playback;
                ui.label(
                    RichText::new(
                        t!("macro.playback_chosen", mode = playback_label(playback)).into_owned(),
                    )
                    .small()
                    .color(p.text_muted),
                );
                match playback_slot(playback, editor.slot as u8) {
                    Ok(bytes) => {
                        if debug {
                            ui.label(
                                RichText::new(format!(
                                    "slot 09  {:02x} {:02x} {:02x} {:02x}",
                                    bytes[0], bytes[1], bytes[2], bytes[3]
                                ))
                                .monospace()
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                        }
                    }
                    Err(error) => {
                        ui.label(
                            RichText::new(error)
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                    }
                }
                ui.label(
                    RichText::new(if debug {
                        PRESS_TO_PLAY_ALIAS.to_string()
                    } else {
                        t!("macro.press_alias_clean").into_owned()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
                let selected = self.pages.keyboard.selected_slot;
                let mut bind = false;
                if ui
                    .add_enabled(
                        selected.is_some(),
                        egui::Button::new(t!("macro.bind_button").into_owned()),
                    )
                    .on_hover_text(if debug {
                        "põe o slot 0x09 no rascunho da tecla; o Confirmar da aba Teclado \
                         grava o byte 1 com este modo"
                            .to_string()
                    } else {
                        t!("macro.bind_hover_clean").into_owned()
                    })
                    .on_disabled_hover_text(t!("macro.bind_disabled_hover").into_owned())
                    .clicked()
                {
                    bind = true;
                }
                if bind {
                    if let Some(slot) = selected {
                        self.pages.keyboard.choice = UsageCode::Macro {
                            mode: playback,
                            index: editor.slot as u8,
                        };
                        self.note(
                            true,
                            if debug {
                                format!(
                                    "tecla {slot} recebeu a ligação ao macro {} no modo {}; \
                                     confirme na aba Teclado para gravar o slot 0x09",
                                    editor.slot,
                                    playback_label(playback)
                                )
                            } else {
                                t!(
                                    "macro.bind_done_clean",
                                    slot = slot,
                                    index = editor.slot,
                                    mode = playback_label(playback)
                                )
                                .into_owned()
                            },
                        );
                    }
                }
            }

            let can_delete = self.advanced
                && !editor.free_slot
                && !self.is_demo()
                && self.job.is_none()
                && self
                    .pages
                    .macro_page
                    .macro_rows
                    .iter()
                    .any(|row| row.index == editor.slot);
            let mut want_delete = false;
            let mut want_close = false;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        can_delete,
                        egui::Button::new(t!("macro.delete_button").into_owned()),
                    )
                    .on_hover_text(t!("macro.delete_hover").into_owned())
                    .on_disabled_hover_text(t!("macro.delete_disabled_hover").into_owned())
                    .clicked()
                {
                    want_delete = true;
                }
                if ui
                    .button(t!("macro.close_editor").into_owned())
                    .on_hover_text(t!("macro.close_editor_hover").into_owned())
                    .clicked()
                {
                    want_close = true;
                }
            });
            if want_save {
                self.open_confirm_for_macro();
            }
            if want_delete {
                let row = self
                    .pages
                    .macro_page
                    .macro_rows
                    .iter()
                    .find(|row| row.index == editor.slot);
                if let Some(row) = row {
                    self.confirm = Some(Confirmed::new(
                        ConfirmAction::DeleteMacro {
                            slot: editor.slot as u8,
                        },
                        confirm_view_delete(editor.slot as u8, &row.name, row.wire_bytes),
                    ));
                }
            }
            if want_close {
                self.pages.macro_page.macro_editor = None;
            }
        }

        self.macro_outcome_ui(ui);
    }
    pub(crate) fn macro_outcome_ui(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let Some((slot, outcome)) = self.pages.macro_page.macro_outcome.clone() else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            RichText::new(t!("macro.outcome_title", slot = slot).into_owned())
                .small()
                .color(p.text_muted),
        );
        match &outcome.verdict {
            Verdict::Simulated => {
                ui.label(
                    RichText::new(if debug {
                        "dry-run: nenhuma página foi enviada; os frames estão acima".to_string()
                    } else {
                        t!("macro.outcome_simulated_clean").into_owned()
                    })
                    .color(p.accent_text),
                );
            }
            Verdict::Landed => {
                ui.label(
                    RichText::new(if debug {
                        format!(
                            "read-back confere: {} página(s) enviadas, {} bytes relidos",
                            outcome.sent, outcome.compared
                        )
                    } else {
                        t!("macro.outcome_landed_clean").into_owned()
                    })
                    .color(p.ok),
                );
            }
            Verdict::Mismatch(mismatch) => {
                let offset = mismatch.offset;
                let expected = mismatch.expected;
                let got = mismatch.got;
                ui.label(
                    RichText::new(t!("macro.outcome_mismatch").into_owned())
                        .strong()
                        .color(p.danger),
                );
                if debug {
                    ui.label(
                        RichText::new(format!(
                            "byte {offset}: esperado {expected:02x}, lido {got:02x} ({} páginas enviadas)",
                            outcome.sent
                        ))
                        .monospace()
                        .small(),
                    );
                }
            }
            Verdict::Canceled => {
                ui.label(
                    RichText::new(t!("common.canceled_nothing_confirmed").into_owned())
                        .color(p.text_muted),
                );
            }
            Verdict::Failed(error) => {
                ui.label(
                    RichText::new(t!("common.failed", error = error.to_string()).into_owned())
                        .color(p.danger),
                );
            }
        }
        if debug && !outcome.read_back.is_empty() && outcome.verdict != Verdict::Simulated {
            let head: Vec<String> = outcome
                .read_back
                .iter()
                .take(12)
                .map(|byte| format!("{byte:02x}"))
                .collect();
            ui.label(
                RichText::new(format!("relido: {} …", head.join(" ")))
                    .monospace()
                    .small(),
            );
        }
    }
}

impl MacroPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.macro_page` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.macro_page, self);
        app.macro_tab(ui);
        std::mem::swap(&mut app.pages.macro_page, self);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::macro_edit::MacroEvent;

    /// `press(A)` sem `release`: o balanço do backup tem de acusar.
    fn press_only_slot() -> [u8; 256] {
        let mut mac = Macro::new("Fixa", 1);
        mac.events.push(MacroEvent::press(0x04));
        mac.events.push(MacroEvent::delay(40));
        mac.encode_slot().expect("slot cabe")
    }

    /// `press(A) release(A)`: par fechado.
    fn balanced_slot() -> [u8; 256] {
        let mut mac = Macro::new("Ok", 1);
        mac.events.push(MacroEvent::press(0x04));
        mac.events.push(MacroEvent::release(0x04));
        mac.encode_slot().expect("slot cabe")
    }

    #[test]
    fn delete_success_names_the_list_and_the_missing_vendor_command() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let message = delete_success(3, 0);
        assert!(message.contains("macro 3"), "{message}");
        assert!(message.contains("apagado da lista"), "{message}");
        assert!(message.contains("não tem comando de apagar"), "{message}");
        let sent = delete_success(3, 4);
        assert!(sent.contains("4 frame(s)"), "{sent}");
    }

    #[test]
    fn delete_failure_keeps_the_slot_and_the_cause() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let message = delete_failure(9, "slot não está na lista");
        assert!(
            message.contains("não foi possível apagar o macro 9"),
            "{message}"
        );
        assert!(message.contains("slot não está na lista"), "{message}");
    }

    #[test]
    fn an_unreleased_press_is_flagged_before_saving() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let warning = balance_warning(&press_only_slot()).expect("press sem release");
        assert!(warning.contains("sem release"), "{warning}");
        assert!(
            balance_warning(&balanced_slot()).is_none(),
            "press+release não gera aviso"
        );
    }

    #[test]
    fn the_press_and_release_events_have_a_pt_br_label() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let press = event_label(&MacroEvent::press(0x04), true);
        assert!(press.starts_with("pressionar"), "{press}");
        let release = event_label(&MacroEvent::release(0x04), true);
        assert!(release.starts_with("soltar"), "{release}");
        let delay = event_label(&MacroEvent::delay(30), true);
        assert_eq!(delay, "esperar 30 ms");
    }

    /// The same event in the clean UI names the modifier and never prints the
    /// bitmask; the diagnostic mode keeps the byte.
    #[test]
    fn the_clean_event_label_names_modifiers_without_hex() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let held = MacroEvent::Key {
            usage: 0x06,
            mods: 0x01,
            down: true,
            delay_ms: 0,
        };
        let clean = event_label(&held, false);
        assert!(clean.contains("com Ctrl"), "{clean}");
        assert!(!clean.contains("0x"), "{clean}");
        let debug = event_label(&held, true);
        assert!(debug.contains("mods 0x01"), "{debug}");
    }

    #[test]
    fn a_saved_slot_reports_the_global_scheme() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let message = scheme_saved(2, 5);
        assert!(message.contains("esquema de macros salvo"), "{message}");
        assert!(message.contains("slot 2"), "{message}");
        assert!(message.contains("5 slot(s)"), "{message}");
    }

    #[test]
    fn playback_modes_write_bytes_0_1_and_2_at_slot_byte_one() {
        for (mode, byte) in [
            (PlaybackMode::LOOP, 0u8),
            (PlaybackMode::AUTO, 1),
            (PlaybackMode::PRESS, 2),
        ] {
            let slot = playback_slot(mode, 7).expect("modo válido");
            assert_eq!(slot, [0x09, byte, 7, 0x00], "{}", playback_label(mode));
            assert_eq!(playback_slot_from_byte(byte, 7).unwrap(), slot);
        }
    }

    #[test]
    fn playback_mode_3_is_refused_before_any_frame() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let error = playback_slot_from_byte(3, 7).expect_err("3 não tem significado");
        assert!(error.contains('3'), "{error}");
        assert!(error.contains("recusado"), "{error}");
        // O codec também recusa pelo caminho tipado: não existe um quarto modo.
        assert!(PlaybackMode::try_from_wire(3).is_err());
    }

    #[test]
    fn press_to_play_is_the_documented_alias_of_mode_2() {
        assert_eq!(royuan_codec::keymap::MacroMode::PRESS_TO_PLAY.code(), 2);
        assert_eq!(PlaybackMode::PRESS.wire(), 2);
        assert_eq!(PlaybackMode::PRESS.label(), "press to play");
        assert!(
            PRESS_TO_PLAY_ALIAS.contains("mesmo byte 2"),
            "{PRESS_TO_PLAY_ALIAS}"
        );
        assert!(playback_label(PlaybackMode::PRESS).contains("Press to Play"));
    }

    // -- a lista de passos ------------------------------------------------

    /// O exemplo do editor: `press(C) delay(40) release(C)`.
    fn sample_macro(slot: usize) -> Macro {
        Macro::parse_text(&macros::example_text(slot))
            .expect("o exemplo é válido")
            .1
    }

    #[test]
    fn a_step_is_one_row_with_the_delay_that_follows_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let steps = steps_of(&sample_macro(3));
        assert_eq!(steps.len(), 2);
        assert!(steps[0].down && !steps[1].down);
        assert_eq!(steps[0].usage, 0x06);
        assert_eq!(steps[0].delay_ms, 40, "o delay(40) pertence ao passo 1");
        assert_eq!(steps[1].delay_ms, 0);
        assert_eq!(step_label(&steps[0], false), "pressionar C (com Ctrl)");
        assert_eq!(step_label(&steps[1], false), "soltar C (com Ctrl)");
        assert!(
            !step_label(&steps[0], false).contains("ms"),
            "o intervalo tem coluna própria"
        );
    }

    #[test]
    fn editing_a_step_ms_rewrites_only_that_delay_and_the_draft_agrees() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let text = macros::example_text(1);
        let edited = step_delay_text(&text, 0, 120).expect("passo 1");
        assert!(edited.contains("delay(120)"), "{edited}");
        assert!(!edited.contains("delay(40)"), "{edited}");
        let draft = macros::draft_from_text(&edited).expect("continua válido");
        let steps = steps_of(&draft.macro_);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].delay_ms, 120);
        assert_eq!(steps[1].delay_ms, 0);
        // O texto continua sendo a fonte: a lista foi reconstruída do mesmo
        // blob que o codec gravaria.
        assert_eq!(
            draft.macro_.encode_slot(),
            Macro::parse_text(&edited).unwrap().1.encode_slot()
        );
        let error = step_delay_text(&text, 9, 10).expect_err("não existe passo 10");
        assert!(error.contains("passo 10"), "{error}");
    }

    #[test]
    fn add_step_inserts_a_press_release_pair_around_the_interval() {
        let text = new_macro_text(4);
        let edited = insert_key_steps_text(&text, 2, 0x17, 0, 30).expect("insere");
        let (slot, mac) = Macro::parse_text(&edited).expect("parse");
        assert_eq!(slot, 4);
        let steps = steps_of(&mac);
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[2].usage, 0x17);
        assert!(steps[2].down);
        assert_eq!(steps[2].delay_ms, 30);
        assert_eq!(steps[3].usage, 0x17);
        assert!(!steps[3].down);
        assert!(
            balance_warning(&mac.encode_slot().unwrap()).is_none(),
            "o par fecha: nada de tecla presa"
        );
        // O '+' de uma linha insere logo depois dela.
        let after_first = insert_key_steps_text(&text, 1, 0x05, 0, 10).expect("depois do 1");
        let steps = steps_of(&Macro::parse_text(&after_first).unwrap().1);
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[1].usage, 0x05);
        assert!(steps[1].down);
        assert_eq!(steps[1].delay_ms, 10);
        assert_eq!(steps[2].usage, 0x05);
        assert!(!steps[2].down);
    }

    #[test]
    fn fixed_interval_rewrites_every_existing_step() {
        let text = macros::example_text(2);
        let edited = fixed_interval_text(&text, 250).expect("aplica");
        let steps = steps_of(&Macro::parse_text(&edited).unwrap().1);
        assert_eq!(steps.len(), 2);
        assert!(steps.iter().all(|step| step.delay_ms == 250), "{edited}");
        // 0 ms é o mínimo do fornecedor e não deixa token de espera.
        let none = fixed_interval_text(&text, 0).expect("0 ms");
        assert!(!none.contains("delay("), "{none}");
        let top = fixed_interval_text(&text, INTERVAL_MAX_MS).expect("máximo");
        assert!(top.contains(&format!("delay({INTERVAL_MAX_MS})")), "{top}");
    }

    #[test]
    fn clear_empties_the_steps_but_keeps_the_header_and_the_macro() {
        let text = macros::example_text(5);
        let cleared = cleared_text(&text).expect("limpa");
        assert!(cleared.starts_with("macro(5)"), "{cleared}");
        assert!(cleared.contains("empty"), "{cleared}");
        let (_, mac) = Macro::parse_text(&cleared).expect("o cabeçalho continua legível");
        assert!(steps_of(&mac).is_empty());
        // Não é um rascunho salvável — é isso que desabilita o Save com motivo.
        let error = macros::draft_from_text(&cleared).expect_err("sem teclas não há save");
        assert!(error.contains("nenhuma tecla"), "{error}");
    }

    #[test]
    fn loop_count_is_the_drafts_repeat_inside_the_model_bounds() {
        let text = macros::example_text(0);
        assert_eq!(parsed_repeat(&text), 1);
        let seven = repeat_text(&text, 7).expect("repeat");
        assert!(seven.contains("repeat=7"), "{seven}");
        assert_eq!(parsed_repeat(&seven), 7);
        // 1 é o padrão omitido; o piso e o teto são os do fornecedor.
        assert!(!repeat_text(&text, 1).unwrap().contains("repeat="));
        assert_eq!(parsed_repeat(&repeat_text(&text, 0).unwrap()), LOOP_MIN);
        assert_eq!(parsed_repeat(&repeat_text(&text, 900).unwrap()), LOOP_MAX);
        assert_eq!((LOOP_MIN, LOOP_MAX), (1, 255));
    }

    #[test]
    fn new_macro_is_a_valid_draft_without_the_fixture() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let text = new_macro_text(7);
        assert!(text.starts_with("macro(7)"), "{text}");
        assert!(text.contains(NEW_MACRO_NAME), "{text}");
        let draft = macros::draft_from_text(&text).expect("válido");
        assert_eq!(draft.slot, 7);
        assert_eq!(draft.macro_.name, NEW_MACRO_NAME);
        assert_eq!(draft.macro_.repeat, 1);
        let steps = steps_of(&draft.macro_);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].delay_ms, INTERVAL_DEFAULT_MS);
        assert!(balance_warning(&draft.macro_.encode_slot().unwrap()).is_none());
    }

    #[test]
    fn the_save_reason_names_the_first_thing_to_fix() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let device = Source::Device;
        let capture = Source::Capture;
        assert!(save_block_reason(false, false, true, &device, true, 2).is_none());
        assert_eq!(
            save_block_reason(true, false, true, &device, true, 2),
            Some("modo demonstração: nenhuma placa conectada".to_string())
        );
        assert_eq!(
            save_block_reason(false, true, true, &device, true, 2),
            Some("uma operação está em andamento: espere terminar".to_string())
        );
        assert_eq!(
            save_block_reason(false, false, false, &device, true, 2),
            Some("esta versão do teclado não aceita gravação de macro".to_string())
        );
        assert!(save_block_reason(false, false, true, &capture, true, 2)
            .unwrap()
            .contains("não foi lido da placa"));
        assert!(save_block_reason(false, false, true, &device, false, 0)
            .unwrap()
            .contains("sem passos"));
        assert!(save_block_reason(false, false, true, &device, false, 3)
            .unwrap()
            .contains("corrija o texto"));
    }

    #[test]
    fn mouse_and_coordinate_are_declared_unsupported_not_invented() {
        assert_eq!(UNMODELLED_STEPS.len(), 2);
        assert!(UNMODELLED_STEPS[0].0.contains("Coordinate"));
        assert!(UNMODELLED_STEPS[1].0.contains("Mouse"));
        for (_, reason) in UNMODELLED_STEPS {
            assert!(reason.contains("o original tem"), "{reason}");
            assert!(reason.contains("tecla e espera"), "{reason}");
        }
        // E o codec continua recusando coordenada quando ela aparece num slot.
        let mut slot = [0u8; 256];
        slot[0] = 1;
        slot[2] = royuan_codec::macro_edit::COORDINATE_MOTION;
        slot[3] = 0x80;
        assert!(Macro::decode(&slot, "x").is_err());
    }

    #[test]
    fn a_new_macro_takes_a_free_slot_and_clear_empties_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.pages.macro_page.macro_rows.push(MacroRow {
            index: 0,
            name: "Zero".to_string(),
            events: 2,
            wire_bytes: 10,
            text: macros::example_text(0),
            bytes: [0u8; 256],
        });
        app.new_macro();
        let editor = app
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .expect("macro novo");
        assert_eq!(editor.slot, 1, "o slot 0 já tem macro");
        assert_eq!(editor.name, NEW_MACRO_NAME);
        assert!(editor.draft.is_some(), "nasce salvável");
        assert!(editor.free_slot);

        app.clear_macro_steps();
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        assert!(editor.text.contains("empty"), "{}", editor.text);
        assert!(
            editor.draft.is_none(),
            "lista vazia não é rascunho salvável"
        );
        assert_eq!(
            app.pages.macro_page.macro_rows.len(),
            1,
            "limpar não apaga o macro da lista"
        );

        // Add Step volta a preencher a lista limpa, com o intervalo do fornecedor.
        app.insert_macro_key_step(usize::MAX, 0x17, 0);
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        let steps = steps_of(&editor.draft.as_ref().expect("válido").macro_);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].delay_ms, INTERVAL_DEFAULT_MS);

        // Com o intervalo fixo ligado, o passo novo já nasce com o valor.
        if let Some(live) = app.pages.macro_page.macro_editor.as_mut() {
            live.fixed_interval = true;
            live.fixed_ms = 90;
        }
        app.insert_macro_key_step(0, 0x04, 0);
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        let steps = steps_of(&editor.draft.as_ref().expect("válido").macro_);
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0].usage, 0x04);
        assert_eq!(steps[0].delay_ms, 90);
    }

    #[test]
    fn the_empty_state_cta_turns_the_advanced_switch_on() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        assert!(!app.advanced, "o estado inicial é desligado");
        app.enable_advanced();
        assert!(app.advanced, "o CTA \"Ligar avançado\" não ligou o switch");
    }

    #[test]
    fn the_gate_card_is_the_empty_state_not_loose_text() {
        let source = include_str!("macro_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        let tab = source
            .split("pub(crate) fn macro_tab(")
            .nth(1)
            .and_then(|rest| rest.split("let can_read = self.advanced").next())
            .unwrap_or("");
        assert!(tab.contains("advanced_gate_card("), "cartão do CTA ausente");
        assert!(
            tab.contains("macro.turn_advanced_on") || source.contains("macro.turn_advanced_on")
        );
        assert!(
            !tab.contains("só a explicação aparece"),
            "o texto solto do estado vazio voltou"
        );
    }

    /// Lote D (spec 21): every macro+mouse key resolves in the three locales.
    /// Uses `locale =` plus the backend directly, never the global locale,
    /// so it cannot leak a language into parallel tests.
    #[test]
    fn lote_d_macro_mouse_keys_resolve_in_all_three_locales() {
        use rust_i18n::Backend as _;
        const BATCH_KEYS: [&str; 514] = [
            "common.canceled_nothing_confirmed",
            "common.failed",
            "common.no_board_selected",
            "common.not_read",
            "common.off",
            "common.on",
            "common.read_from_board",
            "confirm.after",
            "confirm.before",
            "confirm.board",
            "dpi.empty_clean",
            "dpi.none_invented",
            "dpi.not_published_clean",
            "dpi.origin_default",
            "dpi.origin_ranges_clean",
            "dpi.origin_record",
            "dpi.reset_applied",
            "dpi.reset_declared",
            "dpi.reset_origin_clean",
            "dpi.scope_describe",
            "dpi.stage_refused",
            "macro.add_key",
            "macro.add_menu",
            "macro.advanced_view_title",
            "macro.apply_button",
            "macro.bind_button",
            "macro.bind_disabled_hover",
            "macro.bind_done_clean",
            "macro.bind_hover_clean",
            "macro.budget_over",
            "macro.cancel_capture",
            "macro.cannot_save",
            "macro.capture_applied",
            "macro.capture_busy",
            "macro.capture_editing_note",
            "macro.capture_empty",
            "macro.capture_in_app_note",
            "macro.captured_count",
            "macro.clear_button",
            "macro.clear_confirm_button",
            "macro.clear_confirm_text",
            "macro.clear_confirm_title",
            "macro.clear_failed",
            "macro.clear_hover",
            "macro.close_editor",
            "macro.close_editor_hover",
            "macro.delete_button",
            "macro.delete_disabled_hover",
            "macro.delete_failure",
            "macro.delete_hover",
            "macro.delete_success_frames",
            "macro.delete_success_no_frames",
            "macro.demo_empty_list",
            "macro.editor_draft_note",
            "macro.editor_title",
            "macro.error_delete_refused",
            "macro.error_empty_text",
            "macro.error_many_lines",
            "macro.error_no_keys",
            "macro.error_outside_block",
            "macro.error_page_count",
            "macro.error_pages",
            "macro.error_playback_byte",
            "macro.error_playback_refused_codec",
            "macro.error_repeat_zero",
            "macro.error_reread_slot",
            "macro.error_slot_mismatch",
            "macro.error_slot_not_listed",
            "macro.error_slot_refused",
            "macro.error_step_missing",
            "macro.error_too_many_records",
            "macro.event.delay_only",
            "macro.event.key_line",
            "macro.event.press",
            "macro.event.release",
            "macro.event.wait",
            "macro.event.with_mods",
            "macro.example_button",
            "macro.example_disabled_hover",
            "macro.example_loaded_note",
            "macro.example_name",
            "macro.fix_text_first",
            "macro.fixed_confirm_text",
            "macro.fixed_interval_applied",
            "macro.fixed_interval_disabled_hover",
            "macro.fixed_interval_hover",
            "macro.fixed_interval_label",
            "macro.fixed_interval_no_steps",
            "macro.fixed_interval_not_applied",
            "macro.fixed_interval_refused",
            "macro.format_hint",
            "macro.gate_explanation",
            "macro.gate_title",
            "macro.header.action",
            "macro.header.events",
            "macro.header.interval",
            "macro.header.macro",
            "macro.header.name",
            "macro.header.size",
            "macro.header.step",
            "macro.insert_after_hover",
            "macro.insert_text_button",
            "macro.insert_text_hover",
            "macro.interval_not_applied",
            "macro.interval_refused",
            "macro.intro_clean",
            "macro.invalid",
            "macro.invalid_text",
            "macro.loop_count_hover",
            "macro.loop_count_label",
            "macro.modifier_right",
            "macro.new_button",
            "macro.new_created",
            "macro.new_disabled_hover",
            "macro.new_failed",
            "macro.new_hover",
            "macro.new_name",
            "macro.no_macros_read",
            "macro.no_open_macro",
            "macro.no_save_note",
            "macro.no_steps",
            "macro.open_first",
            "macro.outcome_landed_clean",
            "macro.outcome_mismatch",
            "macro.outcome_simulated_clean",
            "macro.outcome_title",
            "macro.plan_built",
            "macro.playback_chosen",
            "macro.playback_title_clean",
            "macro.press_alias_clean",
            "macro.read_button",
            "macro.read_demo",
            "macro.read_hover_demo",
            "macro.read_hover_needs",
            "macro.read_no_backend",
            "macro.read_no_region",
            "macro.record_button",
            "macro.record_disabled_hover",
            "macro.recording_canceled",
            "macro.recording_name",
            "macro.recording_note",
            "macro.recording_pill",
            "macro.recording_started",
            "macro.redo_text",
            "macro.repeat_not_applied",
            "macro.row_events_one",
            "macro.row_events_other",
            "macro.save_button",
            "macro.save_disabled_prefix",
            "macro.save_note_clean",
            "macro.save_reason_busy",
            "macro.save_reason_demo",
            "macro.save_reason_fix_text",
            "macro.save_reason_no_steps",
            "macro.save_reason_not_gen2",
            "macro.save_reason_not_read",
            "macro.save_wrong_family",
            "macro.scheme_saved",
            "macro.slot_limit",
            "macro.slots_busy",
            "macro.source_board",
            "macro.source_capture",
            "macro.status_reading",
            "macro.status_sending",
            "macro.step_capture_canceled",
            "macro.step_capture_note",
            "macro.step_capture_pill",
            "macro.step_capture_started",
            "macro.step_count",
            "macro.step_list_title",
            "macro.step_not_inserted",
            "macro.step_refused",
            "macro.steps_cleared",
            "macro.steps_inserted",
            "macro.stop_and_use",
            "macro.syntax_error",
            "macro.text_inserted",
            "macro.text_step_empty",
            "macro.text_step_hint",
            "macro.text_step_invalid",
            "macro.text_step_label",
            "macro.text_step_refused",
            "macro.text_step_row",
            "macro.text_step_too_long",
            "macro.text_step_unsupported",
            "macro.text_steps_line",
            "macro.turn_advanced_on",
            "macro.undo_text",
            "macro.unmodelled.coordinate_label",
            "macro.unmodelled.mouse_label",
            "macro.unmodelled.reason",
            "macro.unreleased_keys_prefix",
            "macro.unreleased_warning",
            "macro_read.line",
            "macro_read.no_name",
            "mouse.add_stage",
            "mouse.angle_preset_hover",
            "mouse.angle_window.standard",
            "mouse.angle_window.super",
            "mouse.cal_card_subtitle",
            "mouse.cal_card_title",
            "mouse.cal_current_suffix",
            "mouse.cal_level",
            "mouse.cal_model_line",
            "mouse.cal_no_sensor",
            "mouse.card.performance_heading",
            "mouse.card.pointer_heading",
            "mouse.current_stage_label",
            "mouse.diagram.reason_declared",
            "mouse.diagram.reason_range",
            "mouse.diagram.reason_unknown",
            "mouse.diagram.wheel_short",
            "mouse.diagram_card_subtitle",
            "mouse.diagram_card_title",
            "mouse.diagram_hint",
            "mouse.dpi_reset_applied_note",
            "mouse.dpi_reset_button",
            "mouse.dpi_reset_hover",
            "mouse.error_always_fire_range",
            "mouse.error_angle_tune",
            "mouse.error_debounce_range",
            "mouse.error_dpi_stages",
            "mouse.error_echo",
            "mouse.error_field_mismatch",
            "mouse.error_kill_mode",
            "mouse.error_profile_range",
            "mouse.error_sensor_missing",
            "mouse.error_wheel_range",
            "mouse.field.always_fire",
            "mouse.field.angle_tune",
            "mouse.field.debounce",
            "mouse.field.dpi",
            "mouse.field.key_response",
            "mouse.field.kill_mode",
            "mouse.field.lift_off",
            "mouse.field.line_correction",
            "mouse.field.motion_sync",
            "mouse.field.polling",
            "mouse.field.profile",
            "mouse.field.receiver_led",
            "mouse.field.ripple",
            "mouse.field.true_8k",
            "mouse.field.wheel_release",
            "mouse.field_label_before",
            "mouse.field_label_before_tag",
            "mouse.fixture_note",
            "mouse.fixture_pill",
            "mouse.key_response_hover",
            "mouse.led_brightness",
            "mouse.led_mode",
            "mouse.led_speed",
            "mouse.level.haptic",
            "mouse.level.press",
            "mouse.level.release",
            "mouse.level.rt",
            "mouse.lift_index",
            "mouse.lift_index_mm",
            "mouse.lod_level",
            "mouse.lod_levels",
            "mouse.lod_missing_sensor",
            "mouse.lod_no_table",
            "mouse.mag_live_assistant",
            "mouse.mag_live_listen",
            "mouse.mag_live_listen_hover",
            "mouse.mag_live_listening",
            "mouse.mag_live_reset",
            "mouse.mag_live_stop",
            "mouse.mag_live_subtitle",
            "mouse.mag_live_title",
            "mouse.max_performance_help_clean",
            "mouse.max_performance_refusal",
            "mouse.not_a_mouse_tab",
            "mouse.note_already_value",
            "mouse.note_angle_outside",
            "mouse.note_demo_loaded",
            "mouse.note_diagram_magnetic",
            "mouse.note_diagram_mapping",
            "mouse.note_diagram_sensor",
            "mouse.note_field_echo",
            "mouse.note_field_unread",
            "mouse.note_no_context",
            "mouse.note_not_mouse",
            "mouse.note_not_mouse_read",
            "mouse.note_open_tab_first",
            "mouse.note_wait_reading",
            "mouse.nothing_read",
            "mouse.outcome_before_after",
            "mouse.outcome_mismatch",
            "mouse.outcome_readback",
            "mouse.outcome_simulated",
            "mouse.outcome_title",
            "mouse.page_help",
            "mouse.part.back",
            "mouse.part.extra",
            "mouse.part.forward",
            "mouse.part.left",
            "mouse.part.right",
            "mouse.part.wheel",
            "mouse.performance_heading",
            "mouse.plan_built",
            "mouse.pointer_defaults_clean",
            "mouse.pointer_heading",
            "mouse.presets_label",
            "mouse.profile_prefix",
            "mouse.read_button",
            "mouse.read_hover_demo",
            "mouse.read_hover_frame",
            "mouse.read_only_pill",
            "mouse.refused_line",
            "mouse.remove_stage",
            "mouse.response_extreme_help",
            "mouse.response_extreme_label",
            "mouse.response_stable_help",
            "mouse.response_stable_label",
            "mouse.restore_button",
            "mouse.restore_hover",
            "mouse.restore_kept.dpi_default_not_published",
            "mouse.restore_kept.debounce",
            "mouse.restore_kept.lift_off",
            "mouse.restore_kept.line_correction",
            "mouse.restore_kept.motion_sync",
            "mouse.restore_kept.not_sensor",
            "mouse.restore_kept.polling",
            "mouse.restore_kept.ripple",
            "mouse.restore_kept_header",
            "mouse.restore_kept_line",
            "mouse.restore_line",
            "mouse.route_line",
            "mouse.route_pill",
            "mouse.section.calibration",
            "mouse.section.magnetic",
            "mouse.section.performance",
            "mouse.section.pointer",
            "mouse.section.remap",
            "mouse.section_line.calibration",
            "mouse.section_line.magnetic",
            "mouse.section_line.performance",
            "mouse.section_line.pointer",
            "mouse.section_line.remap",
            "mouse.sensor_caps",
            "mouse.sensor_label",
            "mouse.sensor_undeclared",
            "mouse.sensor_undeclared_option",
            "mouse.source_board_label",
            "mouse.stage_count",
            "mouse.stage_count_unread",
            "mouse.standard_window_hover",
            "mouse.status_reading",
            "mouse.status_sending",
            "mouse.step_hover",
            "mouse.super_mode_hover",
            "mouse.super_mode_note",
            "mouse.target.action_magnetic",
            "mouse.target.action_mapping",
            "mouse.target.action_sensor",
            "mouse.target.magnetic_both",
            "mouse.target.magnetic_left",
            "mouse.target.magnetic_right",
            "mouse.target.mapping",
            "mouse.target.sensor",
            "mouse.target.sensor_wheel",
            "mouse.top_dead_zone_clean",
            "mouse.tune.balanced_help",
            "mouse.tune.balanced_name",
            "mouse.tune.competitive_help",
            "mouse.tune.competitive_name",
            "mouse.tune.precision_help",
            "mouse.tune.precision_name",
            "mouse.tune_applied",
            "mouse.tune_applied_skipped",
            "mouse.tune_skipped.angle_tune",
            "mouse.tune_skipped.kill_mode",
            "mouse.tune_skipped.motion_sync",
            "mouse.tune_skipped.polling",
            "mouse.value_led",
            "mouse.value_profile",
            "mouse.wheel_slider_text",
            "mouse.wizard.no_evdev",
            "mouse.wizard.press",
            "mouse.wizard.target_line",
            "mouse.wizard.under_finger",
            "mouse.wizard.under_finger_matches",
            "mouse.wizard.under_finger_waits",
            "mouse.wizard_canceled_note",
            "mouse.wizard_card_title",
            "mouse.wizard_chosen_button",
            "mouse.wizard_close",
            "mouse.wizard_demo_note",
            "mouse.wizard_done",
            "mouse.wizard_listening_pill",
            "mouse.wizard_popup_line",
            "mouse.wizard_popup_note",
            "mouse.wizard_popup_title",
            "mouse.wizard_press_hint",
            "mouse.wizard_skip",
            "mouse.wizard_start",
            "mouse.wizard_start_hover_busy",
            "mouse.wizard_start_hover_demo",
            "mouse.wizard_started_note",
            "mouse.wizard_step_line",
            "mouse.write_gated_hint",
            "mouse.write_hover_dry",
            "mouse.write_hover_unread",
            "mouse.write_hover_write",
            "mouse.write_simulate",
            "mouse.write_write",
            "mouse.zero_angle_button",
            "mouse.zero_angle_hover",
            "mouse_magnetic.after_left",
            "mouse_magnetic.after_right",
            "mouse_magnetic.before_left",
            "mouse_magnetic.before_right",
            "mouse_magnetic.cal_bottom",
            "mouse_magnetic.cal_bottom_button",
            "mouse_magnetic.cal_bottom_label",
            "mouse_magnetic.cal_card_warning",
            "mouse_magnetic.cal_disabled_hover",
            "mouse_magnetic.cal_dry_run_note",
            "mouse_magnetic.cal_hint",
            "mouse_magnetic.cal_note",
            "mouse_magnetic.cal_outcome_dry",
            "mouse_magnetic.cal_outcome_sent",
            "mouse_magnetic.cal_title",
            "mouse_magnetic.cal_top",
            "mouse_magnetic.cal_top_button",
            "mouse_magnetic.cal_top_label",
            "mouse_magnetic.cal_travel",
            "mouse_magnetic.cal_travel_button",
            "mouse_magnetic.cal_unavailable",
            "mouse_magnetic.cal_warning",
            "mouse_magnetic.card_intro_clean",
            "mouse_magnetic.card_title",
            "mouse_magnetic.changed_side",
            "mouse_magnetic.confirm_title",
            "mouse_magnetic.describe_both",
            "mouse_magnetic.describe_one",
            "mouse_magnetic.describe_pairs",
            "mouse_magnetic.draft_differs",
            "mouse_magnetic.draft_same",
            "mouse_magnetic.dry_run_note",
            "mouse_magnetic.empty_reason",
            "mouse_magnetic.frame_caption",
            "mouse_magnetic.frame_caption_exact",
            "mouse_magnetic.frame_line",
            "mouse_magnetic.frames_row",
            "mouse_magnetic.hint",
            "mouse_magnetic.levels_line",
            "mouse_magnetic.mismatch_field",
            "mouse_magnetic.mismatch_line",
            "mouse_magnetic.mismatch_rt",
            "mouse_magnetic.no_reread",
            "mouse_magnetic.note_cal_built",
            "mouse_magnetic.note_cal_refused",
            "mouse_magnetic.note_cannot_write",
            "mouse_magnetic.note_demo",
            "mouse_magnetic.note_discarded",
            "mouse_magnetic.note_levels",
            "mouse_magnetic.note_no_draft",
            "mouse_magnetic.note_not_mouse_ch585",
            "mouse_magnetic.note_plan_built",
            "mouse_magnetic.note_read_first_cal",
            "mouse_magnetic.note_read_first_write",
            "mouse_magnetic.note_reading_discarded",
            "mouse_magnetic.note_stale_cal",
            "mouse_magnetic.note_stale_reading",
            "mouse_magnetic.outcome_landed",
            "mouse_magnetic.outcome_mismatch",
            "mouse_magnetic.outcome_simulated",
            "mouse_magnetic.outcome_title",
            "mouse_magnetic.pill_advanced_off",
            "mouse_magnetic.pill_no_axis",
            "mouse_magnetic.read_button",
            "mouse_magnetic.read_hover_demo",
            "mouse_magnetic.read_hover_frame",
            "mouse_magnetic.read_line",
            "mouse_magnetic.reading_board",
            "mouse_magnetic.reading_fixture",
            "mouse_magnetic.reason_edit_first",
            "mouse_magnetic.reason_wait",
            "mouse_magnetic.refusal_echo",
            "mouse_magnetic.refusal_level_range",
            "mouse_magnetic.refusal_no_reading",
            "mouse_magnetic.refusal_not_magnetic",
            "mouse_magnetic.refusal_nothing_changed",
            "mouse_magnetic.refusal_side",
            "mouse_magnetic.refusal_travel_pair",
            "mouse_magnetic.review_button",
            "mouse_magnetic.row_action",
            "mouse_magnetic.row_frames",
            "mouse_magnetic.row_opcode",
            "mouse_magnetic.row_reread",
            "mouse_magnetic.row_side",
            "mouse_magnetic.rt_on",
            "mouse_magnetic.scope_both",
            "mouse_magnetic.send_calibration",
            "mouse_magnetic.send_frames",
            "mouse_magnetic.side.both",
            "mouse_magnetic.status_reading",
            "mouse_magnetic.status_sending",
            "mouse_magnetic.status_sending_cal",
            "mouse_magnetic.warning_unverified",
            "mouse_sleep.channel.bluetooth",
            "mouse_sleep.channel.wireless",
            "mouse_sleep.confirm_title",
            "mouse_sleep.echo",
            "mouse_sleep.frame_caption",
            "mouse_sleep.hint",
            "mouse_sleep.minutes_seconds",
            "mouse_sleep.out_of_range",
            "mouse_sleep.range",
            "mouse_sleep.range_from_model",
            "mouse_sleep.range_not_published",
            "mouse_sleep.seconds",
            "mouse_sleep.seconds_off",
        ];
        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in BATCH_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty() || value.as_ref() == key || direct.map_or(true, str::is_empty) {
                    missing.push(format!("{}:{key}", locale.as_str()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote sem tradução em todos os locales: {missing:?}"
        );
    }
}
