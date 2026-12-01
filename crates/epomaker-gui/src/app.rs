//! The window: device panel, keymap grid, editor, confirmation dialog.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui;
use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use royuan_codec::keymap::KeySlot;

use crate::device::{self, BoardInfo};
use crate::frame::{self, Outcome, Verdict, WritePlan};
use crate::layout;
use crate::session::{self, BackupSummary, RestorePreview};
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

/// The pending confirmation; nothing is sent until it is answered.
#[derive(Clone, Debug)]
enum Confirm {
    Slot(WritePlan),
    Restore {
        preview: RestorePreview,
        keymap_only: bool,
    },
}

enum Msg {
    Boards(Result<Vec<BoardInfo>, String>),
    Layer(Result<(u8, Vec<u8>), String>),
    Written(Result<Outcome, String>),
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
        app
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
            ("Macros", "sem caminho verificado nesta GUI"),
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
