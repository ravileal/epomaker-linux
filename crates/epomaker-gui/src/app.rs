//! The window: device panel, keymap grid, editor, confirmation dialog.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui;
use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use royuan_codec::keymap::KeySlot;
use royuan_codec::macro_edit::{Macro, MacroBlock};
use royuan_codec::Os;

use crate::device::{self, BoardInfo};
use crate::fnpage;
use crate::frame::{self, Outcome, Verdict, WritePlan};
use crate::layout;
use crate::macros::{self, MacroDraft, MacroOutcome, MacroRow, MacroVerdict, MacroWritePlan};
use crate::session::{self, BackupSummary, FnReadResult, MacroReadReport, RestorePreview};
use crate::usage::{self, UsageCode};

/// Where the keymap in the view came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Read from the board over HID.
    Device,
    /// The embedded real capture (no hardware involved).
    Capture,
}

/// What the operator picked in the device panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Device(usize),
    Demo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Keymap,
    Macro,
    Fn,
    Backup,
    Advanced,
}

/// One loaded layer plus the values it had when it was read.
#[derive(Clone, Debug)]
struct LayerView {
    source: Source,
    profile: u8,
    slots: Vec<KeySlot>,
    original: Vec<KeySlot>,
}

impl LayerView {
    fn from_bytes(source: Source, profile: u8, bytes: &[u8]) -> Self {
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

    fn dirty(&self) -> bool {
        self.slots != self.original
    }
}

#[derive(Clone, Debug)]
struct WriteReport {
    plan: WritePlan,
    outcome: Outcome,
}

/// An open macro slot in the editor.
#[derive(Clone, Debug)]
struct MacroEditor {
    slot: usize,
    name: String,
    text: String,
    draft: Option<MacroDraft>,
    error: Option<String>,
    /// What the slot held when it was opened (empty for a free slot).
    before_text: String,
    before_bytes: [u8; 256],
    /// `true` when the slot was free, i.e. this is an insert.
    free_slot: bool,
}

/// A Fn layer read in this session.
#[derive(Clone, Debug)]
struct FnLayerView {
    image: Vec<u8>,
    echoed_pages: u8,
    pages: u8,
    profile: u8,
    os: Os,
}

/// The pending confirmation; nothing is sent until it is answered.
#[derive(Clone, Debug)]
enum Confirm {
    Slot(WritePlan),
    Macro(MacroWritePlan),
    MacroDelete {
        slot: u8,
        name: String,
        had_bytes: usize,
    },
    Restore {
        preview: RestorePreview,
        keymap_only: bool,
    },
}

enum Msg {
    Boards(Result<Vec<BoardInfo>, String>),
    Layer(Result<(u8, Vec<u8>), String>),
    Written(Result<Outcome, String>),
    Macros(Result<MacroReadReport, String>),
    MacroWritten(Result<MacroOutcome, String>),
    Fn(Result<FnReadResult, String>),
    BackedUp(Result<BackupSummary, String>),
    Previewed(Result<RestorePreview, String>),
    Restored(Result<usize, String>),
}

struct Job {
    label: String,
    rx: Receiver<Msg>,
}

const KEY_BG: Color32 = Color32::from_rgb(0x2c, 0x31, 0x39);
const KEY_BG_HOVER: Color32 = Color32::from_rgb(0x3a, 0x41, 0x4b);
const KEY_BG_SELECTED: Color32 = Color32::from_rgb(0x31, 0x4a, 0x6d);
const KEY_BG_DIRTY: Color32 = Color32::from_rgb(0x4d, 0x3f, 0x1c);
const KEY_STROKE: Color32 = Color32::from_rgb(0x4a, 0x51, 0x5c);
const KEY_TEXT: Color32 = Color32::from_rgb(0xe9, 0xec, 0xf0);
const ACCENT: Color32 = Color32::from_rgb(0x7f, 0xb2, 0xff);
const WARN: Color32 = Color32::from_rgb(0xff, 0xc1, 0x4d);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
const OK: Color32 = Color32::from_rgb(0x6f, 0xd0, 0x8a);
const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa0, 0xaa);

pub struct GuiApp {
    boards: Vec<BoardInfo>,
    selection: Option<Selection>,
    tab: Tab,
    job: Option<Job>,
    status: Vec<(bool, String)>,
    layer: Option<LayerView>,
    selected_slot: Option<u8>,
    choice: UsageCode,
    dry_run: bool,
    advanced: bool,
    confirm: Option<Confirm>,
    last_write: Option<WriteReport>,
    pending_plan: Option<WritePlan>,
    backup_path: String,
    backup: Option<BackupSummary>,
    restore_path: String,
    preview: Option<RestorePreview>,
    macro_rows: Vec<MacroRow>,
    macro_skipped: Vec<String>,
    macro_echoed_pages: u8,
    macro_empty_slots: usize,
    macro_source: Option<Source>,
    macro_editor: Option<MacroEditor>,
    macro_outcome: Option<(u8, MacroOutcome)>,
    pending_macro_slot: Option<u8>,
    fn_layer: Option<FnLayerView>,
    fn_reason: Option<String>,
    fn_attempted: bool,
    sample_loaded: bool,
}

impl GuiApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let boards = match device::scan() {
            Ok(boards) => boards,
            Err(error) => {
                eprintln!("descoberta HID falhou: {error}");
                Vec::new()
            }
        };
        let mut app = Self {
            boards,
            selection: None,
            tab: Tab::Keymap,
            job: None,
            status: Vec::new(),
            layer: None,
            selected_slot: None,
            choice: UsageCode::Transparent,
            dry_run: false,
            advanced: false,
            confirm: None,
            last_write: None,
            pending_plan: None,
            backup_path: String::new(),
            backup: None,
            restore_path: String::new(),
            preview: None,
            macro_rows: Vec::new(),
            macro_skipped: Vec::new(),
            macro_echoed_pages: 0,
            macro_empty_slots: 0,
            macro_source: None,
            macro_editor: None,
            macro_outcome: None,
            pending_macro_slot: None,
            fn_layer: None,
            fn_reason: None,
            fn_attempted: false,
            sample_loaded: false,
        };
        if app.boards.is_empty() || std::env::var_os("EPOMAKER_GUI_DEMO").is_some() {
            app.enter_demo();
        } else {
            app.selection = Some(Selection::Device(0));
            app.backup_path = session::default_backup_path(0x3151, 0x5030)
                .display()
                .to_string();
            app.preload_capture(0);
            if let Some(board) = app.board() {
                app.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                    .display()
                    .to_string();
            }
            app.note(
                true,
                format!("{} placa(s) encontrada(s); keymap ainda não lido", app.boards.len()),
            );
        }
        app.apply_startup_flags();
        app
    }

    /// `EPOMAKER_GUI_TAB` / `EPOMAKER_GUI_ADVANCED`: deterministic startup for
    /// screenshots and for opening straight on one screen.
    fn apply_startup_flags(&mut self) {
        if std::env::var_os("EPOMAKER_GUI_ADVANCED").is_some() {
            self.advanced = true;
        }
        if let Ok(tab) = std::env::var("EPOMAKER_GUI_TAB") {
            self.tab = match tab.as_str() {
                "macro" => Tab::Macro,
                "fn" => Tab::Fn,
                "backup" => Tab::Backup,
                "advanced" | "avancado" => Tab::Advanced,
                _ => Tab::Keymap,
            };
        }
        if self.tab == Tab::Macro && self.is_demo() && self.advanced {
            self.load_sample();
            if std::env::var("EPOMAKER_GUI_CONFIRM").as_deref() == Ok("macro") {
                // Screenshot path: opens the dialog the operator would see,
                // with the dry-run plan, and sends nothing.
                self.open_confirm_for_macro();
            }
        }
    }

    // ------------------------------------------------------------- helpers

    fn note(&mut self, ok: bool, text: impl Into<String>) {
        self.status.push((ok, text.into()));
        if self.status.len() > 12 {
            self.status.remove(0);
        }
    }

    fn board(&self) -> Option<BoardInfo> {
        match self.selection {
            Some(Selection::Device(index)) => self.boards.get(index).cloned(),
            Some(Selection::Demo) => Some(demo_board()),
            None => None,
        }
    }

    fn is_demo(&self) -> bool {
        matches!(self.selection, Some(Selection::Demo))
    }

    /// Demo mode: the embedded capture, so the grid is populated without a board.
    fn enter_demo(&mut self) {
        self.selection = Some(Selection::Demo);
        self.backup_path = session::default_backup_path(0x3151, 0x5030)
            .display()
            .to_string();
        let bytes = layout::real_read();
        self.layer = Some(LayerView::from_bytes(Source::Capture, 1, &bytes));
        self.selected_slot = None;
        self.note(
            true,
            "modo captura real: o keymap vem de uma leitura da placa (perfil 1), nenhum HID foi aberto",
        );
    }

    /// Show something in the grid before the operator presses "Ler".
    fn preload_capture(&mut self, profile: u8) {
        if self.layer.is_none() {
            let bytes = layout::real_read();
            self.layer = Some(LayerView::from_bytes(Source::Capture, profile, &bytes));
        }
    }

    fn select_device(&mut self, index: usize) {
        self.selection = Some(Selection::Device(index));
        self.preview = None;
        self.backup = None;
        self.layer = None;
        self.selected_slot = None;
        self.macro_rows.clear();
        self.macro_skipped.clear();
        self.macro_source = None;
        self.macro_editor = None;
        self.macro_outcome = None;
        self.fn_layer = None;
        self.fn_reason = None;
        self.fn_attempted = false;
        self.preload_capture(0);
        if let Some(board) = self.board() {
            self.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                .display()
                .to_string();
        }
    }

    fn start(&mut self, label: impl Into<String>, rx: Receiver<Msg>) {
        self.job = Some(Job {
            label: label.into(),
            rx,
        });
    }

    fn refresh_boards(&mut self) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Boards(device::scan()));
        });
        self.start("procurando placas HID", rx);
    }

    fn read_layer(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.enter_demo();
            return;
        }
        if !board.supports_slot_write() {
            self.note(false, "esta placa não expõe a coleção 0xFFFF/2; leitura recusada");
            return;
        }
        let profile = self.layer.as_ref().map(|layer| layer.profile).unwrap_or(0);
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_layer(vid, pid, profile).map(|bytes| (profile, bytes));
            let _ = tx.send(Msg::Layer(result));
        });
        self.start("lendo 8 páginas do keymap", rx);
    }

    fn open_confirm_for_slot(&mut self) {
        let (Some(board), Some(layer), Some(slot)) = (self.board(), self.layer.as_ref(), self.selected_slot)
        else {
            self.note(false, "selecione uma tecla antes de escrever");
            return;
        };
        let before = layer.slots[slot as usize].encode();
        let after = self.choice.bytes();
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
            self.note(true, format!("slot {slot} já tem esse valor; nada a escrever"));
            return;
        }
        self.confirm = Some(Confirm::Slot(plan));
    }

    fn execute_slot_write(&mut self, plan: WritePlan) {
        if plan.dry_run {
            // A dry-run is answered locally: no thread, no HID, no send.
            let outcome = frame::perform(&mut frame::NullIo, &plan);
            self.last_write = Some(WriteReport { plan, outcome });
            self.note(true, "dry-run: nada foi enviado à placa");
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Written(session::write_slot(&for_thread)));
        });
        self.pending_plan = Some(plan);
        self.start("enviando um frame de slot", rx);
    }

    // ------------------------------------------------------------ macros

    /// A local fixture, never device content: the editor needs something to
    /// show when no board is attached.
    fn load_sample(&mut self) {
        let text = macros::example_text(0);
        let draft = macros::draft_from_text(&text);
        self.macro_editor = Some(MacroEditor {
            slot: 0,
            name: "Exemplo local".to_string(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: String::new(),
            before_bytes: [0u8; 256],
            free_slot: true,
            text,
        });
        self.sample_loaded = true;
        self.note(
            true,
            "exemplo local carregado: fixture do repositório, não é conteúdo lido da placa",
        );
    }

    fn open_macro_row(&mut self, row: &MacroRow) {
        let draft = macros::draft_from_text(&row.text);
        self.macro_editor = Some(MacroEditor {
            slot: row.index,
            name: row.name.clone(),
            draft: draft.as_ref().ok().cloned(),
            error: draft.err(),
            before_text: row.text.clone(),
            before_bytes: row.bytes,
            free_slot: false,
            text: row.text.clone(),
        });
    }

    fn validate_macro_editor(&mut self) {
        let Some(editor) = self.macro_editor.as_mut() else {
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

    fn read_macros(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.note(
                false,
                "modo captura real: nenhum HID aberto, então os macros não foram lidos",
            );
            return;
        }
        if !board.supports_slot_write() {
            self.note(false, "esta placa não expõe a coleção 0xFFFF/2; leitura de macro recusada");
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de macro nesta placa");
            return;
        };
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Macros(session::read_macros(vid, pid, family)));
        });
        self.start("lendo 50 slots de macro (0x8B)", rx);
    }

    fn read_fn(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if self.is_demo() {
            self.fn_attempted = true;
            self.fn_reason = Some(
                "modo captura real: nenhum HID aberto, então 0x90 não foi enviado; a grade \
                 mostra a base com a coluna Fn marcada \"não lido\""
                    .to_string(),
            );
            self.note(false, "0x90 não foi enviado: modo captura real");
            return;
        }
        if !board.supports_slot_write() {
            self.fn_attempted = true;
            self.fn_reason = Some(
                "esta placa não expõe a coleção 0xFFFF/2; o pedido 0x90 não tem por onde sair"
                    .to_string(),
            );
            self.note(false, "leitura Fn recusada: sem coleção de configuração");
            return;
        }
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.fn_attempted = true;
            self.fn_reason = Some("família sem leitura Fn nesta GUI".to_string());
            return;
        };
        let profile = self.layer.as_ref().map(|layer| layer.profile).unwrap_or(0);
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        self.fn_attempted = true;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Fn(session::read_fn(vid, pid, family, profile, Os::Win)));
        });
        self.start("lendo a camada Fn (0x90, 8 páginas)", rx);
    }

    fn open_confirm_for_macro(&mut self) {
        let Some(editor) = self.macro_editor.clone() else {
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
            Ok(plan) => self.confirm = Some(Confirm::Macro(plan)),
            Err(error) => self.note(false, format!("não dá para salvar: {error}")),
        }
    }

    fn execute_macro_write(&mut self, plan: MacroWritePlan) {
        let slot = plan.slot;
        if plan.dry_run {
            let accepted = plan.confirmed();
            let outcome = macros::execute(&mut macros::NullMacroIo, &accepted);
            self.macro_outcome = Some((slot, outcome));
            self.note(true, "dry-run: nenhuma página de macro foi enviada");
            return;
        }
        let (tx, rx) = channel();
        let accepted = plan.confirmed();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MacroWritten(session::write_macro(&accepted)));
        });
        self.pending_macro_slot = Some(slot);
        self.start(format!("enviando páginas do macro {slot}"), rx);
    }

    /// Drop the slot from the local model using `MacroBlock::delete`, which
    /// returns no frames — the vendor has no delete command for a macro.
    fn forget_macro(&mut self, slot: u8) -> Result<String, String> {
        let row = self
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
        self.macro_rows.retain(|row| row.index != slot as usize);
        if self.macro_editor.as_ref().map(|editor| editor.slot) == Some(slot as usize) {
            self.macro_editor = None;
        }
        Ok(if frames.is_empty() {
            format!(
                "slot {slot} saiu da lista e nenhum frame foi enviado: o fornecedor não tem \
                 comando de apagar macro, o slot continua na placa até ser sobrescrito"
            )
        } else {
            format!("slot {slot}: {} frame(s) enviados", frames.len())
        })
    }

    /// Keep the list in step with a slot that just landed.
    fn upsert_macro_row(&mut self, slot: u8) {
        let Some(editor) = self.macro_editor.clone() else {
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
        match self.macro_rows.iter_mut().find(|row| row.index == slot as usize) {
            Some(existing) => *existing = row,
            None => {
                self.macro_rows.push(row);
                self.macro_rows.sort_by_key(|row| row.index);
            }
        }
        if let Some(editor) = self.macro_editor.as_mut() {
            editor.before_text = editor.text.clone();
            editor.before_bytes = bytes;
            editor.free_slot = false;
        }
        self.macro_source = Some(Source::Device);
    }


    fn start_backup(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        if self.is_demo() {
            self.note(false, "modo captura real não tem HID para ler o backup");
            return;
        }
        let Some(family_key) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de regiões nesta placa");
            return;
        };
        if self.backup_path.trim().is_empty() {
            self.backup_path = session::default_backup_path(board.vendor_id, board.product_id)
                .display()
                .to_string();
        }
        let out = PathBuf::from(self.backup_path.clone());
        let (tx, rx) = channel();
        let model = board.model.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::backup(vid, pid, family_key, &model, &out);
            let _ = tx.send(Msg::BackedUp(result));
        });
        self.start("capturando regiões", rx);
    }

    fn start_preview(&mut self) {
        let path = PathBuf::from(self.restore_path.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Previewed(session::preview_restore(&path)));
        });
        self.start("lendo o arquivo de backup", rx);
    }

    fn start_restore(&mut self, preview: RestorePreview, keymap_only: bool) {
        let Some(board) = self.board() else {
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(false, "família sem backend de regiões");
            return;
        };
        let (tx, rx) = channel();
        let path = preview.path.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = if keymap_only {
                session::restore_keymap_only(vid, pid, family, &path)
            } else {
                session::restore(vid, pid, family, &path)
            };
            let _ = tx.send(Msg::Restored(result));
        });
        self.start("replicando o backup", rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.job.take() else {
            return;
        };
        match job.rx.try_recv() {
            Ok(msg) => {
                self.handle(msg);
            }
            Err(TryRecvError::Empty) => {
                self.job = Some(job);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(TryRecvError::Disconnected) => {
                self.note(false, format!("{}: worker terminou sem resposta", job.label));
            }
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Boards(Ok(boards)) => {
                self.note(true, format!("{} placa(s) encontrada(s)", boards.len()));
                self.boards = boards;
                if self.boards.is_empty() {
                    self.enter_demo();
                } else if self.selection.is_none() {
                    self.select_device(0);
                }
            }
            Msg::Boards(Err(error)) => self.note(false, format!("descoberta falhou: {error}")),
            Msg::Layer(Ok((profile, bytes))) => {
                self.layer = Some(LayerView::from_bytes(Source::Device, profile, &bytes));
                self.selected_slot = None;
                self.note(true, format!("perfil {} lido da placa (512 bytes)", profile + 1));
            }
            Msg::Layer(Err(error)) => self.note(false, format!("leitura falhou: {error}")),
            Msg::Written(Ok(outcome)) => {
                let plan = self.pending_plan.take();
                if let Some(plan) = plan {
                    if outcome.verdict == Verdict::Landed {
                        if let Some(layer) = self.layer.as_mut() {
                            layer.original[plan.slot as usize] = KeySlot::decode(plan.after);
                        }
                        self.note(true, format!("slot {} confirmado por leitura", plan.slot));
                    } else {
                        self.note(
                            false,
                            format!("slot {}: a leitura de volta não confere", plan.slot),
                        );
                    }
                    self.last_write = Some(WriteReport { plan, outcome });
                }
            }
            Msg::Written(Err(error)) => {
                self.pending_plan = None;
                self.note(false, format!("escrita falhou: {error}"));
            }
            Msg::Macros(Ok(report)) => {
                let count = report.rows.len();
                let empty = report.empty_slots;
                let echoed = report.echoed_pages;
                let skipped = report.skipped.len();
                self.macro_rows = report.rows;
                self.macro_skipped = report.skipped;
                self.macro_echoed_pages = echoed;
                self.macro_empty_slots = empty;
                self.macro_source = Some(Source::Device);
                self.macro_editor = None;
                self.note(
                    true,
                    format!(
                        "{count} macro(s) lido(s) de 50 slots, {empty} livre(s); \
                         {echoed} página(s) voltaram como eco, {skipped} slot(s) não decodificaram"
                    ),
                );
            }
            Msg::Macros(Err(error)) => self.note(false, format!("leitura de macros falhou: {error}")),
            Msg::MacroWritten(Ok(outcome)) => {
                let slot = self.pending_macro_slot.take();
                if let Some(slot) = slot {
                    let landed = outcome.verdict == MacroVerdict::Landed;
                    if landed {
                        self.upsert_macro_row(slot);
                        self.note(
                            true,
                            format!(
                                "macro {slot} confirmado por leitura ({} bytes comparados)",
                                outcome.compared
                            ),
                        );
                    } else if let MacroVerdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("macro {slot} falhou: {error}"));
                    } else {
                        self.note(false, format!("macro {slot}: a releitura não confere"));
                    }
                    self.macro_outcome = Some((slot, outcome));
                }
            }
            Msg::MacroWritten(Err(error)) => {
                self.pending_macro_slot = None;
                self.note(false, format!("escrita de macro falhou: {error}"));
            }
            Msg::Fn(Ok(result)) => {
                if result.answered {
                    self.fn_layer = Some(FnLayerView {
                        image: result.image,
                        echoed_pages: result.echoed_pages,
                        pages: result.pages,
                        profile: result.profile,
                        os: result.os,
                    });
                    match &result.reason {
                        Some(reason) => self.note(false, reason.clone()),
                        None => self.note(
                            true,
                            format!(
                                "0x90 respondeu às 8 páginas; camada Fn do perfil {} lida",
                                result.profile + 1
                            ),
                        ),
                    }
                } else {
                    self.fn_layer = None;
                    self.fn_reason = result.reason.clone();
                    self.note(
                        false,
                        result
                            .reason
                            .unwrap_or_else(|| "0x90 não respondeu".to_string()),
                    );
                }
            }
            Msg::Fn(Err(error)) => {
                self.fn_layer = None;
                self.fn_reason = Some(error.clone());
                self.note(false, format!("leitura Fn falhou: {error}"));
            }
            Msg::BackedUp(Ok(summary)) => {
                self.note(
                    true,
                    format!(
                        "backup gravado: {} ({} de {} regiões suportadas)",
                        summary.path.display(),
                        summary.supported,
                        summary.total()
                    ),
                );
                self.backup = Some(summary);
            }
            Msg::BackedUp(Err(error)) => self.note(false, format!("backup falhou: {error}")),
            Msg::Previewed(Ok(preview)) => {
                self.note(true, format!("plano de restauração lido de {}", preview.path.display()));
                self.preview = Some(preview);
            }
            Msg::Previewed(Err(error)) => self.note(false, format!("backup ilegível: {error}")),
            Msg::Restored(Ok(writes)) => {
                self.note(true, format!("restauração aplicada: {writes} região(ões) escrita(s)"));
            }
            Msg::Restored(Err(error)) => self.note(false, format!("restauração falhou: {error}")),
        }
    }

    // -------------------------------------------------------------- drawing

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("topo").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("EPOMAKER");
                ui.label(RichText::new("configurador Linux").color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Procurar placas").clicked() {
                        self.refresh_boards();
                    }
                    ui.checkbox(&mut self.advanced, "avançado")
                        .on_hover_text("libera os caminhos não verificados em hardware");
                    ui.checkbox(&mut self.dry_run, "dry-run")
                        .on_hover_text("mostra o frame e não envia nada");
                });
            });
            ui.horizontal(|ui| {
                if let Some(job) = &self.job {
                    ui.spinner();
                    ui.label(RichText::new(&job.label).color(ACCENT));
                } else if let Some((ok, text)) = self.status.last() {
                    let color = if *ok { MUTED } else { DANGER };
                    ui.label(RichText::new(text).color(color));
                }
            });
            ui.add_space(2.0);
        });
    }

    fn device_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("placas")
            .default_width(330.0)
            .width_range(280.0..=460.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.heading("Placas");
                ui.label(
                    RichText::new(format!(
                        "{} encontrada(s) via HID; coleção de configuração 0xFFFF/2",
                        self.boards.len()
                    ))
                    .small()
                    .color(MUTED),
                );
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let boards = self.boards.clone();
                        for (index, board) in boards.iter().enumerate() {
                            let selected = self.selection == Some(Selection::Device(index));
                            let title = format!("{}  {}", board.usb(), board.model);
                            let response = ui.selectable_label(selected, title);
                            if response.clicked() {
                                self.select_device(index);
                            }
                            ui.label(
                                RichText::new(format!(
                                    "    {} · {} interface(s) · {}",
                                    board.family,
                                    board.interfaces,
                                    if board.config_collection {
                                        "config OK"
                                    } else {
                                        "sem coleção 0xFFFF/2"
                                    }
                                ))
                                .small()
                                .color(if board.config_collection { MUTED } else { WARN }),
                            );
                            if board.records > 1 {
                                ui.label(
                                    RichText::new(format!(
                                        "    {} registros do fabricante compartilham este par USB",
                                        board.records
                                    ))
                                    .small()
                                    .color(MUTED),
                                );
                            }
                            ui.add_space(2.0);
                        }
                        if self.boards.is_empty() {
                            ui.label(RichText::new("nenhuma placa conhecida no HID").color(MUTED));
                        }
                    });

                ui.separator();
                let demo_selected = self.selection == Some(Selection::Demo);
                if ui
                    .selectable_label(
                        demo_selected,
                        "Captura real da placa (sem HID)",
                    )
                    .clicked()
                {
                    self.enter_demo();
                }
                ui.label(
                    RichText::new(
                        "keymap de uma leitura real da HE65 V2 (proofs/), útil para conferir a grade sem placa",
                    )
                    .small()
                    .color(MUTED),
                );

                if let Some(board) = self.board() {
                    ui.separator();
                    ui.label(RichText::new("selecionada").small().color(MUTED));
                    ui.label(RichText::new(format!("{} — {}", board.usb(), board.model)).strong());
                    ui.label(board.family.clone());
                    if !board.is_unique() {
                        ui.label(
                            RichText::new("modelo ambíguo no catálogo")
                                .small()
                                .color(WARN),
                        );
                        for candidate in board.candidates.iter().take(6) {
                            ui.label(RichText::new(format!("· {candidate}")).small().color(MUTED));
                        }
                    }
                }
            });
    }

    fn editor_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("editor")
            .default_width(360.0)
            .width_range(320.0..=520.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.heading("Tecla");
                let Some(slot) = self.selected_slot else {
                    ui.label(
                        RichText::new("clique numa tecla do desenho ou num slot da matriz")
                            .color(MUTED),
                    );
                    self.write_report_ui(ui);
                    return;
                };
                let (current, geo) = match self.layer.as_ref() {
                    Some(layer) => (
                        layer.slots[slot as usize],
                        layout::key_for_slot(slot).copied(),
                    ),
                    None => (KeySlot::None, None),
                };
                ui.label(
                    RichText::new(format!(
                        "slot {slot}{}",
                        geo.map(|g| format!(" — tecla {}", g.name)).unwrap_or_default()
                    ))
                    .strong(),
                );
                ui.label(
                    RichText::new(format!(
                        "atual: {}  ·  bytes {}",
                        usage::slot_label(current),
                        frame::hex(&current.encode())
                    ))
                    .monospace(),
                );
                ui.add_space(6.0);

                if UsageCode::from_slot(current).is_none() {
                    ui.label(
                        RichText::new(
                            "este slot guarda um valor que o editor não produz (macro, combo, mouse). \
                             Escolher uma tecla abaixo o substitui.",
                        )
                        .small()
                        .color(WARN),
                    );
                }
                ui.label(RichText::new("nova tecla").small().color(MUTED));
                let selected_text = self.choice.full();
                egui::ComboBox::from_id_salt("catalogo")
                    .selected_text(selected_text)
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        for group in usage::groups() {
                            ui.label(RichText::new(group).small().strong());
                            for option in usage::CATALOG.iter().filter(|o| o.group == group) {
                                ui.selectable_value(&mut self.choice, option.code, option.label);
                            }
                            ui.separator();
                        }
                    });

                ui.add_space(8.0);
                let after = self.choice.bytes();
                let before = current.encode();
                ui.label(
                    RichText::new(format!(
                        "antes {}   →   depois {}",
                        frame::hex(&before),
                        frame::hex(&after)
                    ))
                    .monospace()
                    .small(),
                );

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = if self.dry_run || self.is_demo() {
                        "Escrever (dry-run)…"
                    } else {
                        "Escrever slot…"
                    };
                    if ui
                        .add_enabled(after != before, egui::Button::new(label))
                        .clicked()
                    {
                        self.open_confirm_for_slot();
                    }
                    if ui
                        .add_enabled(
                            self.layer.as_ref().map(|l| l.dirty()).unwrap_or(false),
                            egui::Button::new("Descartar alterações"),
                        )
                        .clicked()
                    {
                        if let Some(layer) = self.layer.as_mut() {
                            layer.slots = layer.original.clone();
                        }
                        self.note(true, "alterações pendentes descartadas");
                    }
                });
                if self.is_demo() {
                    ui.label(
                        RichText::new(
                            "captura real: escrever aqui só simula, porque nenhum HID está aberto",
                        )
                        .small()
                        .color(WARN),
                    );
                }
                if let Some(layer) = &self.layer {
                    if layer.source == Source::Capture && !self.is_demo() {
                        ui.label(
                            RichText::new(
                                "a grade mostra a captura real até você clicar em \"Ler da placa\"",
                            )
                            .small()
                            .color(MUTED),
                        );
                    }
                }
                ui.separator();
                self.write_report_ui(ui);
            });
    }

    fn write_report_ui(&mut self, ui: &mut egui::Ui) {
        let Some(report) = self.last_write.clone() else {
            ui.label(RichText::new("nenhuma escrita nesta sessão").small().color(MUTED));
            return;
        };
        let plan = &report.plan;
        ui.label(RichText::new("última escrita").small().color(MUTED));
        ui.label(
            RichText::new(format!(
                "slot {} · perfil {} · {}",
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
        ui.label(
            RichText::new(format!(
                "antes {}\ndepois {}\n{read_line}",
                plan.before_hex(),
                plan.after_hex(),
            ))
            .monospace()
            .small(),
        );
        match &report.outcome.verdict {
            Verdict::Landed => {
                ui.label(RichText::new("read-back confere: o firmware aceitou").color(OK));
            }
            Verdict::Simulated => {
                ui.label(
                    RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                        .color(ACCENT),
                );
                ui.label(RichText::new(plan.frame_head_hex()).monospace().small());
            }
            Verdict::Mismatch { expected, got } => {
                ui.label(
                    RichText::new("A LEITURA DE VOLTA NÃO CONFERE")
                        .strong()
                        .color(DANGER),
                );
                ui.label(
                    RichText::new(format!(
                        "esperado {} · lido {}",
                        frame::hex(expected),
                        frame::hex(got)
                    ))
                    .monospace()
                    .small(),
                );
                if ui.button("Restaurar o valor original…").clicked() {
                    self.confirm = Some(Confirm::Slot(plan.reversed()));
                }
            }
            Verdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(DANGER));
            }
        }
    }

    fn keymap_tab(&mut self, ui: &mut egui::Ui) {
        let mut pick_profile = None;
        ui.horizontal(|ui| {
            ui.label("perfil:");
            if let Some(layer) = &self.layer {
                let current = layer.profile;
                for profile in 0..4u8 {
                    let selected = current == profile;
                    if ui.selectable_label(selected, format!("{}", profile + 1)).clicked() {
                        pick_profile = Some(profile);
                    }
                }
            }
            ui.separator();
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new("Ler da placa"))
                .clicked()
            {
                self.read_layer();
            }
            if ui.button("Mostrar captura real").clicked() {
                self.enter_demo();
            }
        });
        if let Some(profile) = pick_profile {
            if let Some(layer) = self.layer.as_mut() {
                layer.profile = profile;
            }
        }
        if let Some(layer) = &self.layer {
            let (source, profile) = (
                match layer.source {
                    Source::Device => "placa (HID)",
                    Source::Capture => "captura real embutida",
                },
                layer.profile,
            );
            ui.label(
                RichText::new(format!(
                    "fonte: {source} · perfil {} · 128 slots · grade 65% (Common67_beat65)",
                    profile + 1
                ))
                .small()
                .color(MUTED),
            );
        }
        ui.add_space(6.0);
        self.keyboard(ui);
        ui.add_space(4.0);
        self.media_cluster(ui);
        ui.add_space(8.0);

        egui::CollapsingHeader::new(format!(
            "matriz — {} slots sem tecla física",
            layout::unmapped_slots().len()
        ))
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "o firmware endereça 128 slots por camada; estes não têm posição no bloco 65%. \
                     Clicar seleciona para editar igual.",
                )
                .small()
                .color(MUTED),
            );
            self.matrix_strip(ui);
        });
    }

    fn keyboard(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer.clone() else {
            ui.label(RichText::new("nenhuma camada carregada").color(MUTED));
            return;
        };
        let width = ui.available_width().min(1000.0).max(320.0);
        let unit = width / layout::GRID_WIDTH;
        let gap = 3.0;
        let height = layout::ROWS as f32 * (unit + gap);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let painter = ui.painter_at(rect);

        for key in layout::HE65_KEYS {
            let x = rect.left() + key.x * unit;
            let y = rect.top() + key.row as f32 * (unit + gap);
            let key_rect = Rect::from_min_size(
                egui::pos2(x, y),
                Vec2::new(key.w * unit - gap, unit - gap),
            );
            let id = ui.id().with(("tecla", key.slot));
            let response = ui.interact(key_rect, id, Sense::click());
            let selected = self.selected_slot == Some(key.slot);
            let value = layer.slots[key.slot as usize];
            let changed = layer.original[key.slot as usize] != value;
            let fill = if selected {
                KEY_BG_SELECTED
            } else if changed {
                KEY_BG_DIRTY
            } else if response.hovered() {
                KEY_BG_HOVER
            } else {
                KEY_BG
            };
            painter.rect_filled(key_rect, egui::CornerRadius::same(5), fill);
            let stroke_color = if selected {
                ACCENT
            } else if changed {
                WARN
            } else {
                KEY_STROKE
            };
            painter.rect_stroke(
                key_rect,
                egui::CornerRadius::same(5),
                Stroke::new(1.0_f32, stroke_color),
                StrokeKind::Inside,
            );
            let label = cap(&usage::slot_label(value), key.w, unit);
            painter.text(
                key_rect.center() - Vec2::new(0.0, 3.0),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional((unit * 0.30).clamp(8.0, 13.0)),
                KEY_TEXT,
            );
            painter.text(
                key_rect.left_bottom() + Vec2::new(4.0, -2.0),
                Align2::LEFT_BOTTOM,
                format!("{}", key.slot),
                FontId::monospace((unit * 0.20).clamp(6.0, 8.5)),
                MUTED,
            );
            if response.clicked() {
                self.select_slot(key.slot);
            }
            if response.hovered() {
                response.on_hover_text(format!(
                    "slot {} · {}\n{}",
                    key.slot,
                    key.name,
                    usage::slot_label(value)
                ));
            }
        }
    }

    fn media_cluster(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer.clone() else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("teclas fora do bloco:").small().color(MUTED));
            for slot in layout::EXTRA_SLOTS {
                let value = layer.slots[*slot as usize];
                let changed = layer.original[*slot as usize] != value;
                let selected = self.selected_slot == Some(*slot);
                let text = format!("{} · slot {slot}", usage::slot_label(value));
                let mut button = egui::Button::new(RichText::new(text).small());
                if selected {
                    button = button.fill(KEY_BG_SELECTED);
                } else if changed {
                    button = button.fill(KEY_BG_DIRTY);
                }
                if ui.add(button).clicked() {
                    self.select_slot(*slot);
                }
            }
        });
    }

    fn matrix_strip(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.layer.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for slot in layout::unmapped_slots() {
                let value = layer.slots[slot as usize];
                let label = usage::slot_label(value);
                let short = if label == "transparente" {
                    "—".to_string()
                } else {
                    cap(&label, 1.0, 20.0)
                };
                let selected = self.selected_slot == Some(slot);
                let text = RichText::new(format!("{slot:3} {short}")).monospace().size(10.0);
                let mut button = egui::Button::new(text).min_size(Vec2::new(58.0, 20.0));
                if selected {
                    button = button.fill(KEY_BG_SELECTED);
                }
                if ui.add(button).on_hover_text(format!("slot {slot} · {label}")).clicked() {
                    self.select_slot(slot);
                }
            }
        });
    }

    fn select_slot(&mut self, slot: u8) {
        self.selected_slot = Some(slot);
        if let Some(layer) = &self.layer {
            let value = layer.slots[slot as usize];
            self.choice = UsageCode::from_slot(value).unwrap_or(UsageCode::Transparent);
        }
    }

    // ------------------------------------------------------------- macros UI

    fn macro_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Macros");
            ui.label(
                RichText::new("não verificado em hardware")
                    .small()
                    .color(DANGER)
                    .background_color(Color32::from_rgb(0x3a, 0x1d, 0x1d)),
            );
            ui.label(RichText::new("50 slots × 256 bytes").small().color(MUTED));
        });
        ui.label(
            RichText::new(
                "Lista lida por GET_MACRO 0x8B; abrir um slot mostra o texto no formato do \
                 macro_edit (press/release/delay), com sintaxe e limite de 256 bytes conferidos \
                 antes de qualquer oferta de salvar.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(4.0);

        if !self.advanced {
            ui.label(
                RichText::new(
                    "Esta aba está atrás do switch \"avançado\": marque-o no topo para ler, \
                     editar ou apagar. Sem ele, só a explicação aparece.",
                )
                .small()
                .color(WARN),
            );
            ui.add_space(4.0);
            return;
        }

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        let mut want_sample = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_read, egui::Button::new("Ler macros da placa"))
                .on_disabled_hover_text(if self.is_demo() {
                    "modo captura real não tem HID para enviar 0x8B"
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
                    egui::Button::new("Exemplo local (fixture)"),
                )
                .on_disabled_hover_text("ligue \"avançado\" para abrir o exemplo de edição")
                .clicked()
            {
                want_sample = true;
            }
            if self.is_demo() {
                ui.label(
                    RichText::new("modo captura real: sem HID, a lista fica vazia")
                        .small()
                        .color(WARN),
                );
            }
        });
        if want_read {
            self.read_macros();
        }
        if want_sample {
            self.load_sample();
        }

        if self.advanced {
            match (&self.macro_source, self.macro_rows.len()) {
                (Some(Source::Device), count) => ui.label(
                    RichText::new(format!(
                        "fonte: placa (HID) · {count} macro(s) ocupando slot · {} slot(s) livres · \
                         {} página(s) em eco",
                        self.macro_empty_slots, self.macro_echoed_pages
                    ))
                    .small()
                    .color(MUTED),
                ),
                (Some(Source::Capture), count) => ui.label(
                    RichText::new(format!("fonte: captura embutida · {count} linha(s)"))
                        .small()
                        .color(MUTED),
                ),
                (None, _) => ui.label(
                    RichText::new(
                        "nenhum macro lido nesta sessão; a lista aparece depois de \"Ler macros da placa\"",
                    )
                    .small()
                    .color(MUTED),
                ),
            };
            for skip in self.macro_skipped.clone() {
                ui.label(RichText::new(format!("slot não decodificado · {skip}")).small().color(WARN));
            }

            if !self.macro_rows.is_empty() {
                ui.add_space(4.0);
                let rows = self.macro_rows.clone();
                let mut open_row: Option<MacroRow> = None;
                egui::Grid::new("macros-lista")
                    .num_columns(4)
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["slot", "nome", "eventos", "tamanho"] {
                            ui.label(RichText::new(header).small().color(MUTED));
                        }
                        ui.end_row();
                        for row in &rows {
                            let selected = self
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
            }
        }

        if let Some(editor) = self.macro_editor.clone() {
            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("slot {} · {}", editor.slot, editor.name)).strong(),
                );
                if editor.free_slot {
                    ui.label(
                        RichText::new("slot livre: este texto ainda não está na placa")
                            .small()
                            .color(WARN),
                    );
                } else {
                    ui.label(RichText::new("lido da placa").small().color(MUTED));
                }
            });
            let mut text = editor.text.clone();
            let response = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            if response.changed() {
                if let Some(live) = self.macro_editor.as_mut() {
                    live.text = text;
                }
                self.validate_macro_editor();
            }
            let editor = self.macro_editor.clone().unwrap_or(editor);
            ui.label(
                RichText::new(
                    "formato: macro(N) name=\"…\" repeat=…: press(A, mods=lctrl) delay(30) release(A)",
                )
                .small()
                .color(MUTED),
            );

            if let Some(error) = &editor.error {
                ui.label(
                    RichText::new(format!("texto inválido — {error}"))
                        .small()
                        .color(DANGER),
                );
            }
            if let Some(draft) = &editor.draft {
                ui.label(
                    RichText::new(format!(
                        "válido · {} eventos · {} registros no fio · {}/256 bytes · {} página(s) gen2",
                        draft.macro_.events.len(),
                        draft.records,
                        draft.wire_bytes,
                        draft.frames.len()
                    ))
                    .small()
                    .color(OK),
                );
                ui.label(
                    RichText::new(format!(
                        "o save envia {} bytes e confere relendo o slot; o resto do slot não é tocado",
                        draft.sent_bytes()
                    ))
                    .small()
                    .color(MUTED),
                );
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

            let gen2 = self
                .board()
                .map(|board| board.family_key == Some("gen2"))
                .unwrap_or(false);
            let can_save = self.advanced
                && editor.draft.is_some()
                && !self.is_demo()
                && self.job.is_none()
                && gen2;
            let can_delete = self.advanced
                && !editor.free_slot
                && !self.is_demo()
                && self.job.is_none()
                && self
                    .macro_rows
                    .iter()
                    .any(|row| row.index == editor.slot);
            let mut want_save = false;
            let mut want_delete = false;
            let mut want_close = false;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_save, egui::Button::new("Salvar no slot…"))
                    .on_disabled_hover_text(if self.is_demo() {
                        "modo captura real: o HID não está aberto"
                    } else if !gen2 {
                        "esta versão salva com as páginas do gen2 (0x0B)"
                    } else {
                        "precisa de um texto válido, de avançado ligado e de uma placa gen2"
                    })
                    .clicked()
                {
                    want_save = true;
                }
                if ui
                    .add_enabled(can_delete, egui::Button::new("Apagar macro…"))
                    .on_disabled_hover_text(
                        "só para um slot que veio da placa; apagar não tem frame no fornecedor",
                    )
                    .clicked()
                {
                    want_delete = true;
                }
                if ui.button("Fechar editor").clicked() {
                    want_close = true;
                }
            });
            if want_save {
                self.open_confirm_for_macro();
            }
            if want_delete {
                let row = self
                    .macro_rows
                    .iter()
                    .find(|row| row.index == editor.slot);
                if let Some(row) = row {
                    self.confirm = Some(Confirm::MacroDelete {
                        slot: editor.slot as u8,
                        name: row.name.clone(),
                        had_bytes: row.wire_bytes,
                    });
                }
            }
            if want_close {
                self.macro_editor = None;
            }
        }

        self.macro_outcome_ui(ui);
    }

    fn macro_outcome_ui(&mut self, ui: &mut egui::Ui) {
        let Some((slot, outcome)) = self.macro_outcome.clone() else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new(format!("última escrita de macro · slot {slot}")).small().color(MUTED));
        match &outcome.verdict {
            MacroVerdict::Simulated => {
                ui.label(
                    RichText::new("dry-run: nenhuma página foi enviada; os frames estão acima")
                        .color(ACCENT),
                );
            }
            MacroVerdict::Landed => {
                ui.label(
                    RichText::new(format!(
                        "read-back confere: {} página(s) enviadas, {} bytes relidos",
                        outcome.sent, outcome.compared
                    ))
                    .color(OK),
                );
            }
            MacroVerdict::Mismatch {
                offset,
                expected,
                got,
            } => {
                ui.label(
                    RichText::new("A RELEITURA DO MACRO NÃO CONFERE")
                        .strong()
                        .color(DANGER),
                );
                ui.label(
                    RichText::new(format!(
                        "byte {offset}: esperado {expected:02x}, lido {got:02x} ({} páginas enviadas)",
                        outcome.sent
                    ))
                    .monospace()
                    .small(),
                );
            }
            MacroVerdict::Failed(error) => {
                ui.label(RichText::new(format!("falhou: {error}")).color(DANGER));
            }
        }
        if !outcome.read_back.is_empty() && outcome.verdict != MacroVerdict::Simulated {
            let head: Vec<String> = outcome
                .read_back
                .iter()
                .take(12)
                .map(|byte| format!("{byte:02x}"))
                .collect();
            ui.label(RichText::new(format!("relido: {} …", head.join(" "))).monospace().small());
        }
    }

    // ----------------------------------------------------------------- Fn UI

    fn fn_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Camada Fn");
            ui.label(
                RichText::new("não verificado em hardware")
                    .small()
                    .color(DANGER)
                    .background_color(Color32::from_rgb(0x3a, 0x1d, 0x1d)),
            );
            ui.label(RichText::new("somente leitura").small().color(MUTED));
        });
        ui.label(
            RichText::new(
                "GET_FN 0x90, oito páginas de 64 bytes: o pedido gen2 é \
                 [0x90, os, perfil, 0xFF, página]. A grade põe a Fn ao lado da base; \
                 um slot zerado na Fn cai para a tecla da base e aparece como —.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(4.0);
        if !self.advanced {
            ui.label(
                RichText::new(
                    "Leitura e grade ficam atrás do switch \"avançado\" enquanto 0x90 não estiver \
                     provado nesta GUI.",
                )
                .small()
                .color(WARN),
            );
            ui.add_space(4.0);
            return;
        }

        let can_read = self.advanced
            && self.job.is_none()
            && !self.is_demo()
            && self
                .board()
                .map(|board| board.supports_slot_write())
                .unwrap_or(false);
        let mut want_read = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_read, egui::Button::new("Ler camada Fn (0x90)"))
                .on_disabled_hover_text(if self.is_demo() {
                    "modo captura real: nenhum HID aberto, 0x90 não sai"
                } else {
                    "precisa de avançado ligado e de uma placa gen2 com a coleção 0xFFFF/2"
                })
                .clicked()
            {
                want_read = true;
            }
            if let Some(view) = &self.fn_layer {
                ui.label(
                    RichText::new(format!(
                        "medido agora: {}/{} páginas responderam · {} em eco · perfil {} · os {:?}",
                        view.pages.saturating_sub(view.echoed_pages),
                        view.pages,
                        view.echoed_pages,
                        view.profile + 1,
                        view.os
                    ))
                    .small()
                    .color(if view.echoed_pages == 0 { OK } else { WARN }),
                );
            }
        });
        if want_read {
            self.read_fn();
        }

        if self.fn_layer.is_none() {
            if self.is_demo() {
                ui.label(
                    RichText::new(
                        "motivo medido: modo captura real — nenhum HID aberto, então o pedido \
                         0x90 nunca saiu; os valores da coluna Fn não existem nesta sessão",
                    )
                    .small()
                    .color(WARN),
                );
            }
            match &self.fn_reason {
                Some(reason) => {
                    ui.label(RichText::new(format!("por que não há grade Fn: {reason}")).small().color(WARN));
                }
                None => {
                    ui.label(
                        RichText::new("nenhuma leitura de 0x90 nesta sessão")
                            .small()
                            .color(MUTED),
                    );
                }
            }
            ui.label(
                RichText::new(
                    "medido em bancada, fora desta sessão: 90 00 00 ff 00 00 00 70 respondeu \
                     com 00 00 00 00 0a 02 00 00 …, e as páginas 6 e 7 vieram zeradas \
                     (royuan-codec fn_layer). Não é leitura desta janela e não preenche a grade.",
                )
                .small()
                .color(MUTED),
            );
        }

        let base_slots: Vec<KeySlot> = self
            .layer
            .as_ref()
            .map(|layer| layer.slots.clone())
            .unwrap_or_else(|| vec![KeySlot::None; 128]);
        let func_slots = self
            .fn_layer
            .as_ref()
            .and_then(|view| fnpage::decode_image(&view.image).ok());
        let cells = fnpage::grid(&base_slots, func_slots.as_deref());
        let extras = fnpage::extras(&base_slots, func_slots.as_deref());
        let changed = func_slots
            .as_deref()
            .map(|func| fnpage::changed_keys(&base_slots, func))
            .unwrap_or(0);
        let read = func_slots.is_some();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} teclas desenhadas · {} com valor Fn diferente da base · \
                     {} slot(s) fora do bloco 65%",
                    cells.len() + extras.len(),
                    changed,
                    fnpage::unbound_slots()
                ))
                .small()
                .color(MUTED),
            );
            if !read {
                ui.label(
                    RichText::new("coluna Fn marcada \"não lido\" de propósito")
                        .small()
                        .color(WARN),
                );
            }
        });
        ui.add_space(4.0);
        egui::CollapsingHeader::new("grade lado a lado (tecla · base · Fn · slot)")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("fn-grade")
                    .num_columns(4)
                    .striped(true)
                    .spacing([18.0, 3.0])
                    .show(ui, |ui| {
                        for header in ["tecla", "base", "Fn", "slot"] {
                            ui.label(RichText::new(header).small().color(MUTED));
                        }
                        ui.end_row();
                        for cell in cells.iter().chain(extras.iter()) {
                            ui.label(RichText::new(cell.key).small());
                            ui.label(RichText::new(&cell.base).small().color(MUTED));
                            let color = match (&cell.func, cell.changed) {
                                (None, _) => MUTED,
                                (Some(_), true) => OK,
                                (Some(_), false) => MUTED,
                            };
                            ui.label(RichText::new(cell.func_text()).small().color(color));
                            ui.label(RichText::new(format!("{}", cell.slot)).small().monospace());
                            ui.end_row();
                        }
                    });
            });
    }

    fn backup_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Backup");
        ui.label(
            RichText::new(
                "API de regiões (schema 2): captura identity, keymap_layers, lighting, macros, \
                 per_key_lighting e settings; o que a placa recusa entra no arquivo com o motivo.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.backup_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        ui.horizontal(|ui| {
            let can = self.selection.is_some() && !self.is_demo() && self.job.is_none();
            if ui
                .add_enabled(can, egui::Button::new("Fazer backup"))
                .clicked()
            {
                self.start_backup();
            }
            if self.is_demo() {
                ui.label(RichText::new("modo captura real: sem HID para ler").small().color(WARN));
            }
        });

        if let Some(backup) = &self.backup {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("gravado em {}", backup.path.display())).monospace());
            ui.label(
                RichText::new(format!(
                    "{} · {} de {} regiões suportadas",
                    backup.family,
                    backup.supported,
                    backup.total()
                ))
                .small()
                .color(MUTED),
            );
            egui::Grid::new("regioes-backup")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for line in &backup.regions {
                        ui.label(RichText::new(&line.kind).monospace());
                        ui.label(
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { MUTED } else { WARN }),
                        );
                        ui.end_row();
                    }
                });
        }

        ui.add_space(12.0);
        ui.separator();
        ui.heading("Restaurar");
        ui.horizontal(|ui| {
            ui.label("arquivo:");
            ui.add(
                egui::TextEdit::singleline(&mut self.restore_path)
                    .desired_width(ui.available_width() - 90.0),
            );
        });
        if ui
            .add_enabled(
                !self.restore_path.trim().is_empty() && self.job.is_none(),
                egui::Button::new("Ler plano"),
            )
            .clicked()
        {
            self.start_preview();
        }
        if let Some(preview) = &self.preview {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("arquivo: {}", preview.path.display())).monospace());
            ui.label(
                RichText::new(format!("{} · {} · {}", preview.family, preview.model, {
                    format!("{} região(ões)", preview.regions.len())
                }))
                .small()
                .color(MUTED),
            );
            egui::Grid::new("regioes-restore")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for line in &preview.regions {
                        ui.label(RichText::new(&line.kind).monospace());
                        ui.label(
                            RichText::new(line.status())
                                .small()
                                .color(if line.supported { MUTED } else { WARN }),
                        );
                        ui.end_row();
                    }
                });
            if let Some(frame_hex) = &preview.first_frame {
                ui.label(
                    RichText::new(format!(
                        "primeira página do bloco de keymap ({} páginas):",
                        preview.keymap_pages
                    ))
                    .small()
                    .color(MUTED),
                );
                ui.label(RichText::new(frame_hex).monospace().small());
            }
            ui.add_space(4.0);
            let writable = preview.writable_regions().len();
            if !self.advanced {
                ui.label(
                    RichText::new(
                        "restaurar reescreve regiões inteiras, caminho não verificado em hardware. \
                         Ligue \"avançado\" para liberar.",
                    )
                    .small()
                    .color(WARN),
                );
            }
            if ui
                .add_enabled(
                    self.advanced && writable > 0 && !self.is_demo() && self.job.is_none(),
                    egui::Button::new(format!("Restaurar {writable} região(ões)…")),
                )
                .clicked()
            {
                let preview = preview.clone();
                self.confirm = Some(Confirm::Restore {
                    preview,
                    keymap_only: false,
                });
            }
        }
    }

    fn advanced_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Avançado");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.advanced, "avançado");
            ui.label(
                RichText::new("sem esta chave, tudo que escreve além de um slot fica desligado")
                    .small()
                    .color(MUTED),
            );
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Só o slot único foi provado na placa. Os caminhos abaixo existem no repositório, \
                 mas nunca foram confirmados no hardware: ficam marcados e desligados até você \
                 assumir o risco.",
            )
            .small()
            .color(WARN),
        );
        ui.add_space(10.0);

        let rows: [(&str, &str); 4] = [
            (
                "Keymap inteiro (bulk 0x0A, 80 páginas)",
                "aplica a região keymap_layers de um backup",
            ),
            ("Iluminação (LEDPARAM)", "sem caminho verificado nesta GUI"),
            (
                "Macros (SET_MACRO 0x0B, 5 páginas por slot)",
                "aba Macro; só salva com confirmação mostrando os frames",
            ),
            ("Configurações (debounce, sleep)", "sem caminho verificado nesta GUI"),
        ];
        for (index, (title, note)) in rows.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(*title).strong());
                ui.label(
                    RichText::new("não verificado em hardware")
                        .small()
                        .color(DANGER)
                        .background_color(Color32::from_rgb(0x3a, 0x1d, 0x1d)),
                );
            });
            ui.label(RichText::new(*note).small().color(MUTED));
            if index == 0 {
                let can = self.advanced
                    && self.preview.is_some()
                    && !self.is_demo()
                    && self.job.is_none();
                if ui
                    .add_enabled(can, egui::Button::new("Aplicar o keymap do backup…"))
                    .clicked()
                {
                    if let Some(preview) = self.preview.clone() {
                        self.confirm = Some(Confirm::Restore {
                            preview,
                            keymap_only: true,
                        });
                    }
                }
                if self.preview.is_none() {
                    ui.label(
                        RichText::new("leia um backup na aba Backup para escolher o arquivo")
                            .small()
                            .color(MUTED),
                    );
                }
            } else if index == 2 {
                if ui.button("Abrir a aba Macro").clicked() {
                    self.tab = Tab::Macro;
                }
            } else {
                let _ = ui.add_enabled(false, egui::Button::new("indisponível nesta GUI"));
            }
            ui.add_space(10.0);
        }
    }

    fn confirmation(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let mut action: Option<&'static str> = None;
        egui::Window::new("Confirmar escrita")
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| match &confirm {
                Confirm::Slot(plan) => {
                    ui.label(
                        RichText::new(format!("{} — {}", plan.model, plan_frame(plan)))
                            .small()
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-slot")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("perfil");
                            ui.label(format!("{}", plan.profile + 1));
                            ui.end_row();
                            ui.label("slot");
                            ui.label(format!("{}", plan.slot));
                            ui.end_row();
                            ui.label("antes");
                            ui.monospace(plan.before_hex());
                            ui.end_row();
                            ui.label("depois");
                            ui.monospace(plan.after_hex());
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(RichText::new("frame exato (64 bytes, report de feature):").small());
                    ui.label(RichText::new(plan.frame_hex()).monospace().small());
                    ui.label(
                        RichText::new(
                            "um frame · 10 ms antes · 100 ms depois · releitura da página para conferir",
                        )
                        .small()
                        .color(MUTED),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: este frame NÃO será enviado")
                                .strong()
                                .color(ACCENT),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = if plan.dry_run { "Simular (nada é enviado)" } else { "Enviar frame" };
                        if ui.button(send).clicked() {
                            action = Some("send");
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some("cancel");
                        }
                    });
                }
                Confirm::Macro(plan) => {
                    ui.label(
                        RichText::new(format!("{} — slot {} (macro)", plan.model, plan.slot))
                            .small()
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("confirma-macro")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("placa");
                            ui.label(format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id));
                            ui.end_row();
                            ui.label("slot");
                            ui.label(format!("{}", plan.slot));
                            ui.end_row();
                            ui.label("antes");
                            ui.label(
                                RichText::new(if plan.before_text.is_empty() {
                                    "(slot livre)"
                                } else {
                                    &plan.before_text
                                })
                                .monospace()
                                .small(),
                            );
                            ui.end_row();
                            ui.label("depois");
                            ui.label(RichText::new(&plan.text).monospace().small());
                            ui.end_row();
                            ui.label("páginas");
                            ui.label(format!(
                                "{} · {} bytes comparados na releitura",
                                plan.frames.len(),
                                plan.compared_bytes()
                            ));
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "frames exatos ({} páginas de 64 bytes, header [0x0B, slot, page, 56, last, 0, 0, ck]):",
                            plan.frames.len()
                        ))
                        .small(),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (page, hex) in plan.frame_hexes().iter().enumerate() {
                                ui.label(
                                    RichText::new(format!("página {page}: {hex}"))
                                        .monospace()
                                        .small(),
                                );
                            }
                        });
                    ui.label(
                        RichText::new(
                            "10 ms antes do primeiro frame · 100 ms depois de cada · sem resposta \
                             esperada · releitura de 4 páginas por 0x8B para conferir",
                        )
                        .small()
                        .color(MUTED),
                    );
                    if plan.dry_run {
                        ui.label(
                            RichText::new("dry-run ligado: estas páginas NÃO serão enviadas")
                                .strong()
                                .color(ACCENT),
                        );
                    }
                    ui.label(
                        RichText::new(
                            "NÃO VERIFICADO EM HARDWARE: a escrita de macro nunca foi provada \
                             nesta placa; o que for enviado fica até ser sobrescrito.",
                        )
                        .strong()
                        .color(DANGER),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let send = if plan.dry_run {
                            "Simular (nada é enviado)".to_string()
                        } else {
                            format!("Enviar {} páginas", plan.frames.len())
                        };
                        if ui.button(send).clicked() {
                            action = Some("macro");
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some("cancel");
                        }
                    });
                }
                Confirm::MacroDelete {
                    slot,
                    name,
                    had_bytes,
                } => {
                    ui.label(RichText::new(format!("macro({slot}) — {name}")).strong());
                    ui.label(
                        RichText::new(format!(
                            "o slot ocupa {had_bytes} bytes na placa; a lista local vai esquecê-lo"
                        ))
                        .small()
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "O fornecedor não tem frame de apagar macro: o app dele remove o \
                             item do armazenamento local e o hub recusa a operação. Nenhum byte \
                             será enviado — o slot continua na placa até uma escrita futura \
                             sobrescrever as páginas.",
                        )
                        .small()
                        .color(WARN),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Remover da lista (nenhum frame)").clicked() {
                            action = Some("macro_delete");
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some("cancel");
                        }
                    });
                }
                Confirm::Restore {
                    preview,
                    keymap_only,
                } => {
                    ui.label(RichText::new(format!("arquivo: {}", preview.path.display())).monospace());
                    ui.label(
                        RichText::new(format!("{} · {}", preview.family, preview.model))
                            .small()
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    for line in preview.writable_regions() {
                        ui.label(
                            RichText::new(format!("· {} — {}", line.kind, line.status()))
                                .monospace()
                                .small(),
                        );
                    }
                    if let Some(frame_hex) = &preview.first_frame {
                        ui.label(RichText::new("primeira página do bloco de keymap:").small());
                        ui.label(RichText::new(frame_hex).monospace().small());
                    }
                    ui.label(
                        RichText::new(
                            "NÃO VERIFICADO EM HARDWARE: reescreve regiões inteiras em lote. \
                             A conferência é feita relendo cada região depois da escrita.",
                        )
                        .strong()
                        .color(DANGER),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let label = if *keymap_only {
                            "Aplicar só o keymap"
                        } else {
                            "Restaurar tudo"
                        };
                        if ui.button(label).clicked() {
                            action = Some("restore");
                        }
                        if ui.button("Cancelar").clicked() {
                            action = Some("cancel");
                        }
                    });
                }
            });

        match action {
            Some("cancel") => {
                self.confirm = None;
                self.note(true, "confirmação cancelada; nada foi enviado");
            }
            Some("send") => {
                if let Confirm::Slot(plan) = &confirm {
                    let plan = plan.clone();
                    self.confirm = None;
                    self.execute_slot_write(plan);
                }
            }
            Some("macro") => {
                if let Confirm::Macro(plan) = &confirm {
                    let plan = plan.clone();
                    self.confirm = None;
                    self.execute_macro_write(plan);
                }
            }
            Some("macro_delete") => {
                if let Confirm::MacroDelete { slot, .. } = &confirm {
                    let slot = *slot;
                    self.confirm = None;
                    match self.forget_macro(slot) {
                        Ok(text) => self.note(true, text),
                        Err(error) => self.note(false, error),
                    }
                }
            }
            Some("restore") => {
                if let Confirm::Restore {
                    preview,
                    keymap_only,
                } = &confirm
                {
                    let (preview, keymap_only) = (preview.clone(), *keymap_only);
                    self.confirm = None;
                    self.start_restore(preview, keymap_only);
                }
            }
            _ => {}
        }
    }

    fn status_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("log").show(ctx, |ui| {
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .max_height(84.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for (ok, line) in &self.status {
                        ui.label(
                            RichText::new(format!("{} {line}", if *ok { "·" } else { "!" }))
                                .small()
                                .color(if *ok { MUTED } else { DANGER }),
                        );
                    }
                });
        });
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.top_bar(ctx);
        self.device_panel(ctx);
        if self.tab == Tab::Keymap {
            self.editor_panel(ctx);
        }
        self.status_panel(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Keymap, "Teclado");
                ui.selectable_value(&mut self.tab, Tab::Macro, "Macro");
                ui.selectable_value(&mut self.tab, Tab::Fn, "Fn");
                ui.selectable_value(&mut self.tab, Tab::Backup, "Backup");
                ui.selectable_value(&mut self.tab, Tab::Advanced, "Avançado");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("caminho verificado: um slot por vez")
                            .small()
                            .color(MUTED),
                    );
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match self.tab {
                    Tab::Keymap => self.keymap_tab(ui),
                    Tab::Macro => self.macro_tab(ui),
                    Tab::Fn => self.fn_tab(ui),
                    Tab::Backup => self.backup_tab(ui),
                    Tab::Advanced => self.advanced_tab(ui),
                });
        });

        self.confirmation(ctx);
    }
}

/// Truncate a key label so it fits a key of `w` units.
fn cap(text: &str, w: f32, unit: f32) -> String {
    let max_chars = ((w * unit) / (unit * 0.16)).max(3.0) as usize;
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{shortened}.")
    }
}

fn plan_frame(plan: &WritePlan) -> String {
    format!("perfil {} · slot {}", plan.profile + 1, plan.slot)
}

fn royuan_family(key: &str) -> Option<royuan_codec::Family> {
    epomaker_ops::BoardFamily::parse(key).and_then(|family| family.royuan())
}

/// The board the demo entry stands in for: the HE65 V2 whose real capture is
/// embedded in [`crate::layout`].
pub fn demo_board() -> BoardInfo {
    BoardInfo {
        vendor_id: 0x3151,
        product_id: 0x5030,
        product: Some("captura real (sem HID)".to_string()),
        model: "EPOMAKER HE65 V2 — captura real".to_string(),
        family: "ROYUAN gen2".to_string(),
        family_key: Some("gen2"),
        records: 5,
        candidates: vec![
            "EPOMAKER HE65 V2".to_string(),
            "EPOMAKER G84 HE".to_string(),
            "EPOMAKER HE75 V2".to_string(),
        ],
        config_collection: true,
        interfaces: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_key_selects_that_slot_and_not_its_neighbour() {
        // The mapping the grid paints is the same one the editor reads.
        for key in layout::HE65_KEYS {
            assert_eq!(layout::key_for_slot(key.slot).map(|geo| geo.slot), Some(key.slot));
        }
    }

    #[test]
    fn cap_shortens_only_what_does_not_fit() {
        assert_eq!(cap("A", 1.0, 40.0), "A");
        assert!(cap("transparente", 1.0, 40.0).chars().count() <= 6);
    }

    #[test]
    fn the_demo_board_is_the_captured_pair() {
        let board = demo_board();
        assert_eq!(board.usb(), "3151:5030");
        assert_eq!(board.family_key, Some("gen2"));
        assert!(!board.is_unique());
    }
}
