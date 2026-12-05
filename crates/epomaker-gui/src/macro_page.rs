//! The Macro screen: reading the block, editing one slot and saving
//! it through the shared write engine.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::widgets::canvas;
use royuan_codec::keymap::PlaybackMode;
use royuan_codec::macro_edit::{MacroEvent, MACRO_SLOTS};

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
            format!("o codec recusou o modo de reprodução: {error}")
        }
    })
}

/// O mesmo slot a partir do byte cru (0..=2). `3` é recusado aqui, antes de
/// qualquer frame, com a faixa do codec.
pub fn playback_slot_from_byte(byte: u8, index: u8) -> Result<[u8; 4], String> {
    let mode = PlaybackMode::try_from_wire(byte)
        .map_err(|error| format!("modo de reprodução {byte} recusado: {error}"))?;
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
        format!(
            "macro {slot} apagado da lista (o fornecedor não tem comando de apagar: \
             o slot continua na placa até ser sobrescrito)"
        )
    } else {
        format!("macro {slot} apagado da lista; {frames} frame(s) de limpeza enviados")
    }
}

/// `Delete Failed`: nada foi removido da lista, com a causa.
pub fn delete_failure(slot: u8, error: &str) -> String {
    format!("não foi possível apagar o macro {slot}: {error}")
}

/// `Warning! The recorded scheme has unreleased keys` — o balanço press/release
/// já validado no backup (`epomaker_backup::macro_balance`), agora na tela.
pub fn unreleased_warning(kind: &epomaker_backup::macro_balance::MacroBalanceKind) -> String {
    format!("tecla sem release: {kind}. Salvar assim deixa a tecla presa no host.")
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
            let verb = if *down { "pressionar" } else { "soltar" };
            let mut text = format!("{verb} {name}");
            if *mods != 0 {
                if debug {
                    text.push_str(&format!(" (mods 0x{mods:02x})"));
                } else {
                    text.push_str(&format!(" (com {})", modifier_names(*mods)));
                }
            }
            if *delay_ms != 0 {
                text.push_str(&format!(" · esperar {delay_ms} ms"));
            }
            text
        }
        MacroEvent::Delay { ms } => format!("esperar {ms} ms"),
    }
}

/// The held modifiers by name, in HID bit order (`0x01` .. `0x80`). Unknown
/// bits are dropped: the product line never names a byte value.
fn modifier_names(mods: u8) -> String {
    let names: [(u8, &str); 8] = [
        (0x01, "Ctrl"),
        (0x02, "Shift"),
        (0x04, "Alt"),
        (0x08, "Gui"),
        (0x10, "Ctrl direito"),
        (0x20, "Shift direito"),
        (0x40, "Alt direito"),
        (0x80, "Gui direito"),
    ];
    names
        .iter()
        .filter(|(bit, _)| mods & *bit != 0)
        .map(|(_, name)| *name)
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
    let (slot, mac) =
        Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
    Ok(rebuilt_macro(&mac, steps).to_text(slot))
}

/// Set the interval of one step, rewriting only that step's `delay(N)`.
pub(crate) fn step_delay_text(text: &str, step: usize, ms: u16) -> Result<String, String> {
    let (_, mac) = Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
    let mut steps = steps_of(&mac);
    let Some(found) = steps.get_mut(step) else {
        return Err(format!("o passo {} não existe na lista", step + 1));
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
    let (_, mac) = Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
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
    let (_, mac) = Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
    let mut steps = steps_of(&mac);
    for step in &mut steps {
        step.delay_ms = ms.min(INTERVAL_MAX_MS);
    }
    text_with_steps(text, &steps)
}

/// Set the `Loop Count` (`repeat`) of the draft, inside the model's bounds.
pub(crate) fn repeat_text(text: &str, repeat: u16) -> Result<String, String> {
    let (slot, mut mac) =
        Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
    mac.repeat = repeat.clamp(LOOP_MIN, LOOP_MAX);
    Ok(mac.to_text(slot))
}

/// The `Clear` of the vendor: the step list empties and the slot stays. The
/// text keeps the header (`macro(N) name=… repeat=… empty`) so the next step
/// can still parse it, and the draft is invalid until a step comes back —
/// which is what disables Save with a visible reason.
pub(crate) fn cleared_text(text: &str) -> Result<String, String> {
    let (slot, mac) =
        Macro::parse_text(text.trim()).map_err(|error| format!("sintaxe: {error}"))?;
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
        "macro({slot}) name=\"{NEW_MACRO_NAME}\": press(A) delay({INTERVAL_DEFAULT_MS}) release(A)"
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
) -> Option<&'static str> {
    if demo {
        return Some("modo demonstração: nenhuma placa conectada");
    }
    if busy {
        return Some("uma operação está em andamento: espere terminar");
    }
    if !gen2 {
        return Some("esta versão do teclado não aceita gravação de macro");
    }
    if source != &Source::Device {
        return Some("este macro ainda não foi lido da placa: abra-o pela lista antes de salvar");
    }
    if steps == 0 {
        return Some("sem passos: grave ou adicione uma tecla");
    }
    if !has_draft {
        return Some("corrija o texto do macro antes de salvar");
    }
    None
}

/// The row's label, without the interval: the ms field is its own column.
pub(crate) fn step_label(step: &MacroStep, debug: bool) -> String {
    let name = royuan_codec::macro_edit::key_name(step.usage);
    let verb = if step.down { "pressionar" } else { "soltar" };
    let mut text = format!("{verb} {name}");
    if step.mods != 0 {
        if debug {
            text.push_str(&format!(" (mods 0x{:02x})", step.mods));
        } else {
            text.push_str(&format!(" (com {})", modifier_names(step.mods)));
        }
    }
    text
}

/// O conjunto de macros é o "scheme" do fornecedor: uma gravação conferida
/// salva o esquema global, com este slot dentro dele.
pub fn scheme_saved(slot: u8, slots: usize) -> String {
    format!(
        "esquema de macros salvo: slot {slot} conferido por releitura ({slots} slot(s) na lista)"
    )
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
        if ui.button("Ligar avançado").clicked() {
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
            name: "Exemplo local".to_string(),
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
        self.note(
            true,
            "exemplo local carregado: fixture do repositório, não é conteúdo lido da placa",
        );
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
                format!("os {MACRO_SLOTS} macros estão ocupados: apague um antes de criar outro"),
            );
            return;
        };
        let text = new_macro_text(slot);
        let draft = match macros::draft_from_text(&text) {
            Ok(draft) => draft,
            Err(error) => {
                self.note(false, format!("não consegui montar o macro novo: {error}"));
                return;
            }
        };
        let source = match self.pages.macro_page.macro_source.as_ref() {
            Some(Source::Device) => Source::Device,
            _ => Source::Capture,
        };
        self.pages.macro_page.macro_editor = Some(MacroEditor {
            slot,
            name: NEW_MACRO_NAME.to_string(),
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
            format!(
                "macro novo no slot {slot}: pressionar e soltar A com {INTERVAL_DEFAULT_MS} ms; nada foi enviado"
            ),
        );
    }

    /// Commit a candidate text only when the codec accepts it as a draft, so a
    /// step edit never leaves the editor invalid for a reason the operator did
    /// not choose.
    fn commit_macro_text(&mut self, candidate: String) -> Result<(), String> {
        let draft = macros::draft_from_text(&candidate)?;
        let Some(editor) = self.pages.macro_page.macro_editor.as_mut() else {
            return Err("nenhum macro aberto".to_string());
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
                    self.note(false, format!("intervalo recusado: {error}"));
                }
            }
            Err(error) => self.note(false, format!("intervalo não aplicado: {error}")),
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
                    format!(
                        "passos {}/{} inseridos: pressionar e soltar {} com {interval} ms entre eles",
                        at + 1,
                        at + 2,
                        royuan_codec::macro_edit::key_name(usage)
                    ),
                ),
                Err(error) => self.note(false, format!("passo recusado: {error}")),
            },
            Err(error) => self.note(false, format!("passo não inserido: {error}")),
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
                self.note(
                    true,
                    "sem passos ainda: o intervalo fixo vale para os próximos",
                );
                return;
            }
        }
        match fixed_interval_text(&text, ms) {
            Ok(candidate) => match self.commit_macro_text(candidate) {
                Ok(()) => self.note(
                    true,
                    format!("intervalo fixo de {ms} ms aplicado a todos os passos"),
                ),
                Err(error) => self.note(false, format!("intervalo fixo recusado: {error}")),
            },
            Err(error) => self.note(false, format!("intervalo fixo não aplicado: {error}")),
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
                self.note(
                    true,
                    "passos limpos: o macro que está na placa continua lá até salvar de novo",
                );
            }
            Err(error) => self.note(false, format!("não consegui limpar os passos: {error}")),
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
                    self.note(false, format!("repetições não aplicadas: {error}"));
                }
            }
            Err(error) => self.note(false, format!("repetições não aplicadas: {error}")),
        }
    }

    /// Start the one-key capture of `Add Step`. `at` is the row the new pair
    /// starts on; `usize::MAX` appends.
    pub(crate) fn start_macro_step_capture(&mut self, at: usize, now: f64) {
        if self.pages.macro_page.recorder.is_active()
            || self.pages.macro_page.step_capture.is_active()
        {
            self.note(
                false,
                "já existe uma captura em andamento: pare-a antes de adicionar um passo",
            );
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
            self.note(true, "captura do passo cancelada");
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
                self.note(
                    true,
                    format!(
                        "texto `{}` inserido como um passo do macro; revise e salve pelo diálogo",
                        buffer
                    ),
                );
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
        Some(format!(
            "desfeito: texto do macro volta a {steps} passo(s) de texto (nada foi enviado)"
        ))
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
        Some(format!(
            "refeito: texto do macro com {steps} passo(s) de texto (nada foi enviado)"
        ))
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.note(
                false,
                "modo demonstração: nenhum dispositivo aberto, então os macros não foram lidos",
            );
            return;
        }
        if !board.supports_slot_write() {
            self.note(
                false,
                "esta placa não expõe a região de macros; leitura recusada",
            );
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de macro nesta placa");
            return;
        };
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Macros(session::read_macros(vid, pid, family)));
        });
        if let Err(error) = self.start("lendo 50 slots de macro (0x8B)", rx) {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_macro(&mut self) {
        let Some(editor) = self.pages.macro_page.macro_editor.clone() else {
            self.note(false, "abra um macro antes de salvar");
            return;
        };
        let Some(_draft) = &editor.draft else {
            self.note(
                false,
                format!(
                    "corrija o texto antes de salvar: {}",
                    editor.error.unwrap_or_else(|| "macro inválido".to_string())
                ),
            );
            return;
        };
        if let Err(refusal) = gate_macro_source(Some(&editor.source)) {
            self.note(false, refusal.message());
            return;
        }
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.family_key != Some("gen2") {
            self.note(
                false,
                "salvar macro nesta versão usa as páginas do gen2 (0x0B); esta placa fala outra família",
            );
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
            Err(error) => self.note(false, format!("não dá para salvar: {error}")),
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
                format!("plano do macro {slot} montado"),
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
        if let Err(error) = self.start(format!("enviando páginas do macro {slot}"), rx) {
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
            .ok_or_else(|| format!("o slot {slot} não está na lista"))?;
        let mac = Macro::decode(&row.bytes, row.name.clone())
            .map_err(|error| format!("não consigo reler o slot {slot}: {error}"))?;
        let mut block = MacroBlock::new();
        block
            .replace(slot as usize, mac)
            .map_err(|error| format!("slot {slot} recusado: {error}"))?;
        let frames = block
            .delete(slot as usize)
            .map_err(|error| format!("apagar recusado: {error}"))?;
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
                "Macros",
                "A lista vem da placa; abrir um item mostra o texto no formato de edição \
                 (pressionar, soltar, espera), com a sintaxe e o limite de tamanho conferidos \
                 antes de qualquer oferta de salvar. Ler, criar, editar e apagar ficam atrás do \
                 switch \"avançado\".",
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
            } else {
                "A lista vem da placa; abrir um item mostra o texto no formato de edição \
                 (pressionar, soltar, espera), com a sintaxe e o limite de tamanho conferidos \
                 antes de qualquer oferta de salvar."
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
                .add_enabled(self.advanced && self.job.is_none(), egui::Button::new("+ New Macro (novo macro)"))
                .on_hover_text(
                    "abre um macro vazio num slot livre, com nome padrão e um par pressionar/soltar",
                )
                .on_disabled_hover_text("ligue \"avançado\" para criar um macro")
                .clicked()
            {
                want_new = true;
            }
            if ui
                .add_enabled(can_read, egui::Button::new("Ler macros da placa"))
                .on_disabled_hover_text(if self.is_demo() {
                    "modo demonstração: sem a placa conectada não há macros para ler"
                } else {
                    "precisa de avançado ligado e de uma placa com a coleção 0xFFFF/2"
                })
                .clicked()
            {
                want_read = true;
            }
            if ui
                .add_enabled(
                    self.advanced && self.job.is_none(),
                    egui::Button::new(if debug {
                        "Exemplo local (fixture)"
                    } else {
                        "Exemplo local"
                    }),
                )
                .on_disabled_hover_text("ligue \"avançado\" para abrir o exemplo de edição")
                .clicked()
            {
                want_sample = true;
            }
            if self.is_demo() {
                ui.label(
                    RichText::new("modo demonstração: sem a placa conectada, a lista fica vazia")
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
            match (&self.pages.macro_page.macro_source, self.pages.macro_page.macro_rows.len()) {
                (Some(Source::Device), count) => ui.label(
                    RichText::new(format!(
                        "fonte: placa (HID) · {count} macro(s) na placa · {} macro(s) livres · \
                         {} página(s) em eco",
                        self.pages.macro_page.macro_empty_slots, self.pages.macro_page.macro_echoed_pages
                    ))
                    .small()
                    .color(p.text_muted),
                ),
                (Some(Source::Capture), count) => ui.label(
                    RichText::new(format!("fonte: captura embutida · {count} linha(s)"))
                        .small()
                        .color(p.text_muted),
                ),
                (None, _) => ui.label(
                    RichText::new(
                        "nenhum macro lido nesta sessão; a lista aparece depois de \"Ler macros da placa\"",
                    )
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
                        for header in ["macro", "nome", "eventos", "tamanho"] {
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
                                RichText::new(format!("{} eventos", row.events))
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
                    RichText::new(format!("macro {} · {}", editor.slot, editor.name)).strong(),
                );
                if editor.free_slot {
                    ui.label(
                        RichText::new("rascunho: este texto ainda não está na placa")
                            .small()
                            .color(p.text_muted),
                    );
                } else {
                    ui.label(RichText::new("lido da placa").small().color(p.text_muted));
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
                    RichText::new("Loop Count (repetições)")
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
                    let _ = response.on_disabled_hover_text(
                        "o Loop Count só vale no modo Loop Execution (repetir N vezes)",
                    );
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
                        egui::Button::new("Start Recording (gravar)"),
                    )
                    .on_disabled_hover_text("pare a captura em andamento primeiro")
                    .clicked()
                {
                    start_recording = true;
                }
                ui.menu_button("Add (adicionar passo)", |ui| {
                    if ui.button("Key (tecla)").clicked() {
                        start_step_capture = Some(steps.len());
                        ui.close_menu();
                    }
                    for (label, reason) in UNMODELLED_STEPS {
                        let _ = ui
                            .add_enabled(false, egui::Button::new(label))
                            .on_disabled_hover_text(reason);
                    }
                });
                if ui
                    .add_enabled(!capturing, egui::Button::new("Clear (limpar)"))
                    .on_hover_text(
                        "esvazia os passos do editor; o macro que está na placa só muda quando você salvar",
                    )
                    .clicked()
                {
                    want_clear = true;
                }
                let mut fixed = editor.fixed_interval;
                if ui
                    .checkbox(&mut fixed, "Fixed Interval (intervalo fixo)")
                    .on_hover_text(
                        "o mesmo intervalo em todo passo novo; depois de confirmar, também nos passos que já existem",
                    )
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
                    .on_disabled_hover_text("ligue o intervalo fixo para editar o valor")
                    .changed()
                {
                    fixed_ms_edit = Some(ms);
                }
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    can_save,
                    "Save (salvar)",
                    save_reason.unwrap_or(""),
                )
                .clicked()
                {
                    want_save = true;
                }
            });
            // A nota vermelha do fornecedor, junto do botão que ela cobra.
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        "Sem Save, nada vai para a placa: a macro só é gravada quando você confirmar o envio.",
                    )
                    .small()
                    .color(p.text_muted),
                );
                if let Some(reason) = save_reason {
                    ui.label(
                        RichText::new(format!("Save desabilitado — {reason}"))
                            .small()
                            .color(p.warn),
                    );
                }
            });

            let mut stop_recording = false;
            let mut cancel_recording = false;
            if recording {
                ui.horizontal(|ui| {
                    widgets::pill(ui, &theme, "gravando", PillTone::Danger);
                    ui.label(
                        RichText::new(
                            "teclas dadas nesta janela viram press/release; nada vai para a placa",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if ui.button("Parar e usar").clicked() {
                        stop_recording = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        cancel_recording = true;
                    }
                });
                let captured = self.pages.macro_page.recorder.events().len();
                ui.label(
                    RichText::new(format!(
                        "{captured} evento(s) capturado(s) · teclas sem nome HID são recusadas \
                         ({})",
                        self.pages.macro_page.recorder.dropped()
                    ))
                    .small()
                    .color(p.text_muted),
                );
                ui.label(
                    RichText::new(
                        "captura só dentro do app (sem hook global do sistema): troque de janela e \
                         a gravação não vê mais nada",
                    )
                    .small()
                    .color(p.text_muted),
                );
            }
            let mut cancel_capture = false;
            if capturing {
                ui.horizontal_wrapped(|ui| {
                    widgets::pill(ui, &theme, "Input…", PillTone::Warn);
                    ui.label(
                        RichText::new(
                            "pressione a tecla do passo novo; ela entra como pressionar e soltar \
                             pronto para usar. Esc cancela.",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if ui.button("Cancelar captura").clicked() {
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
                        RichText::new("Clear macro events (limpar os passos)")
                            .strong()
                            .color(p.danger),
                    );
                    ui.label(
                        RichText::new(
                            "apaga todos os passos deste macro; o que está na placa continua lá \
                             até você salvar de novo.",
                        )
                        .small()
                        .color(p.warn),
                    );
                    if widgets::primary_button(ui, &theme, "Limpar").clicked() {
                        confirm_clear = true;
                    }
                    if ui.button("Cancelar").clicked() {
                        cancel_clear = true;
                    }
                });
            }
            let mut confirm_fixed: Option<u16> = None;
            let mut cancel_fixed = false;
            if let Some(ms) = editor.pending_fixed_ms {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Fixed Interval (intervalo fixo)").strong());
                    ui.label(
                        RichText::new(format!(
                            "aplicar {ms} ms aos {} passos que já existem?",
                            steps.len()
                        ))
                        .small()
                        .color(p.warn),
                    );
                    if widgets::primary_button(ui, &theme, "Aplicar").clicked() {
                        confirm_fixed = Some(ms);
                    }
                    if ui.button("Cancelar").clicked() {
                        cancel_fixed = true;
                    }
                });
            }

            // A lista de passos: uma linha por evento, com o intervalo em ms.
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Action Event List (lista de passos)")
                        .size(theme.type_scale.body),
                );
                ui.label(
                    RichText::new(format!("{} passo(s)", steps.len()))
                        .small()
                        .color(p.text_muted),
                );
            });
            if steps.is_empty() {
                ui.label(
                    RichText::new(
                        "No actions, please start recording (nenhum passo: grave ou use Add)",
                    )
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
                        for header in ["passo", "ação", "intervalo", ""] {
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
                                .on_hover_text(
                                    "Insert a step after this one (inserir um passo depois deste)",
                                )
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
                        RichText::new(format!("texto inválido — {error}"))
                            .small()
                            .color(p.danger),
                    );
                }
            }
            if let Some(error) = &editor.text_error {
                ui.label(
                    RichText::new(format!("passo de texto recusado — {error}"))
                        .small()
                        .color(p.danger),
                );
            }

            // O texto continua existindo como visão avançada: a lista e ele
            // mostram a mesma coisa, e o codec aceita de volta o que ele mesmo
            // escreve.
            let mut insert_text = false;
            ui.add_space(4.0);
            egui::CollapsingHeader::new("Visão avançada (texto do macro)")
                .id_salt("macro-texto")
                .default_open(false)
                .show(ui, |ui| {
                    if recording || capturing {
                        ui.label(
                            RichText::new(
                                "captura em andamento: o texto volta a ser editável quando você parar",
                            )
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
                        RichText::new(
                            "formato: macro(N) name=\"…\" repeat=…: press(A, mods=lctrl) delay(30) release(A)",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    // Macro de texto: o evento próprio do editor. O fio não
                    // tem opcode de texto, então o passo expande em
                    // press/release na hora de salvar.
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("macro de texto (1 a 3 caracteres)")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                            ui.add(
                                egui::TextEdit::singleline(&mut live.text_step)
                                    .hint_text("Oi!")
                                    .char_limit(macros::TEXT_STEP_MAX_CHARS)
                                    .desired_width(78.0),
                            );
                        }
                        if ui
                            .button("Inserir texto")
                            .on_hover_text(
                                "acrescenta o texto como um passo do macro; expande em press/release \
                                 e respeita o orçamento do fornecedor",
                            )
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
                                format!(
                                    "“{}” ({} registro(s) no fio)",
                                    step.text,
                                    step.events().len()
                                )
                            })
                            .collect();
                        ui.label(
                            RichText::new(format!(
                                "passos de texto: {}",
                                text_steps.join(" · ")
                            ))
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
                        "o save grava o macro no slot e confere relendo; o resto do slot não é tocado"
                            .to_string()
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
                            RichText::new(format!("teclas não soltas — {warning}"))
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
                self.note(
                    true,
                    "gravando: as teclas desta janela entram como press/release com o intervalo real",
                );
            }
            if cancel_recording {
                self.pages.macro_page.recorder.clear();
                self.note(true, "gravação cancelada: o texto do editor não mudou");
            }
            if stop_recording {
                let line = self
                    .pages
                    .macro_page
                    .recorder
                    .to_text(editor.slot, "Gravação");
                self.pages.macro_page.recorder.stop();
                match line {
                    Some(line) => {
                        if let Some(live) = self.pages.macro_page.macro_editor.as_mut() {
                            live.text = line;
                        }
                        self.validate_macro_editor();
                        self.note(
                            true,
                            "captura aplicada ao editor: revise o texto e salve pelo diálogo de sempre",
                        );
                    }
                    None => self.note(
                        false,
                        "nenhuma tecla capturada: a gravação ficou vazia e o editor não mudou",
                    ),
                }
            }
            if let Some(at) = start_step_capture {
                let now = ui.input(|input| input.time);
                self.start_macro_step_capture(at, now);
                self.note(
                    true,
                    "Add Step: pressione a tecla que entra como passo; Esc cancela",
                );
            }
            if cancel_capture {
                self.cancel_macro_step_capture();
                self.note(true, "captura do passo cancelada");
            }

            let editor = self.pages.macro_page.macro_editor.clone().unwrap_or(editor);

            // Modo de reprodução: o byte 1 do slot 0x09 que liga a tecla a este
            // macro. O seletor do fornecedor vive na página de macro
            // (`currentSelectedMacro.type`) e é o mesmo campo.
            {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(if debug {
                        "Modo de reprodução (byte 1 do slot 0x09)"
                    } else {
                        "Modo de reprodução"
                    })
                    .size(theme.type_scale.body),
                );
                let playback = editor.playback;
                ui.label(
                    RichText::new(format!(
                        "reprodução escolhida: {}",
                        playback_label(playback)
                    ))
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
                        PRESS_TO_PLAY_ALIAS
                    } else {
                        "Press to Play é o alias do modo press: o mesmo modo, não um modo separado"
                    })
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
                let selected = self.pages.keyboard.selected_slot;
                let mut bind = false;
                if ui
                    .add_enabled(
                        selected.is_some(),
                        egui::Button::new("Usar esta ligação na tecla selecionada"),
                    )
                    .on_hover_text(if debug {
                        "põe o slot 0x09 no rascunho da tecla; o Confirmar da aba Teclado \
                         grava o byte 1 com este modo"
                    } else {
                        "põe a ligação no rascunho da tecla; o Confirmar da aba Teclado grava o \
                         modo escolhido"
                    })
                    .on_disabled_hover_text("selecione a tecla na aba Teclado primeiro")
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
                                format!(
                                    "tecla {slot} recebeu a ligação ao macro {} no modo {}; \
                                     confirme na aba Teclado para gravar",
                                    editor.slot,
                                    playback_label(playback)
                                )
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
                    .add_enabled(can_delete, egui::Button::new("Apagar macro…"))
                    .on_hover_text("Apagar o macro deste slot depois da confirmação.")
                    .on_disabled_hover_text(
                        "só para um macro que veio da placa; apagar não tem frame no fornecedor",
                    )
                    .clicked()
                {
                    want_delete = true;
                }
                if ui
                    .button("Fechar editor")
                    .on_hover_text("fecha o editor; o texto não muda de lugar")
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
            RichText::new(format!("última escrita de macro · macro {slot}"))
                .small()
                .color(p.text_muted),
        );
        match &outcome.verdict {
            Verdict::Simulated => {
                ui.label(
                    RichText::new(if debug {
                        "dry-run: nenhuma página foi enviada; os frames estão acima"
                    } else {
                        "nada foi enviado: este teste deixa a placa intacta"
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
                        "releitura confere: o macro foi gravado na placa".to_string()
                    })
                    .color(p.ok),
                );
            }
            Verdict::Mismatch(mismatch) => {
                let offset = mismatch.offset;
                let expected = mismatch.expected;
                let got = mismatch.got;
                ui.label(
                    RichText::new("A releitura do macro não confere")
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
                ui.label(RichText::new("cancelado; nada foi confirmado").color(p.text_muted));
            }
            Verdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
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
        let message = delete_success(3, 0);
        assert!(message.contains("macro 3"), "{message}");
        assert!(message.contains("apagado da lista"), "{message}");
        assert!(message.contains("não tem comando de apagar"), "{message}");
        let sent = delete_success(3, 4);
        assert!(sent.contains("4 frame(s)"), "{sent}");
    }

    #[test]
    fn delete_failure_keeps_the_slot_and_the_cause() {
        let message = delete_failure(9, "slot não está na lista");
        assert!(
            message.contains("não foi possível apagar o macro 9"),
            "{message}"
        );
        assert!(message.contains("slot não está na lista"), "{message}");
    }

    #[test]
    fn an_unreleased_press_is_flagged_before_saving() {
        let warning = balance_warning(&press_only_slot()).expect("press sem release");
        assert!(warning.contains("sem release"), "{warning}");
        assert!(
            balance_warning(&balanced_slot()).is_none(),
            "press+release não gera aviso"
        );
    }

    #[test]
    fn the_press_and_release_events_have_a_pt_br_label() {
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
        let device = Source::Device;
        let capture = Source::Capture;
        assert!(save_block_reason(false, false, true, &device, true, 2).is_none());
        assert_eq!(
            save_block_reason(true, false, true, &device, true, 2),
            Some("modo demonstração: nenhuma placa conectada")
        );
        assert_eq!(
            save_block_reason(false, true, true, &device, true, 2),
            Some("uma operação está em andamento: espere terminar")
        );
        assert_eq!(
            save_block_reason(false, false, false, &device, true, 2),
            Some("esta versão do teclado não aceita gravação de macro")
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
        assert!(tab.contains("\"Ligar avançado\"") || source.contains("\"Ligar avançado\""));
        assert!(
            !tab.contains("só a explicação aparece"),
            "o texto solto do estado vazio voltou"
        );
    }
}
