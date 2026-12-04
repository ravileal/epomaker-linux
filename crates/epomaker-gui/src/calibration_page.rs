//! A tela `行程校准` (calibração de curso): o travel/lift/RT que a placa
//! reporta, por tecla, e as duas varreduras de calibração (`0x1C` mínimo,
//! `0x1E` máximo).
//!
//! A leitura usa o mesmo bloco magnético da aba Chaves Magnéticas (`0xE5`,
//! quatro páginas por campo). A calibração em si é um par de frames de
//! controle: o fornecedor liga (`1`), espera a varredura de ~2 s e desliga
//! (`0`) — [`CalibrationPlan`] carrega exatamente esses dois frames, e o
//! diálogo mostra os bytes antes de qualquer coisa sair.
//!
//! Nada aqui é provado no hardware: `0x1C`/`0x1E` nunca foram enviados desta
//! bancada. Por isso o plano nasce em dry-run, a escrita real exige o switch
//! "avançado" e passa pelo mesmo portão (`gates::can_send`) e pelo mesmo slot
//! de trabalho do resto do app.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::magnetic_page::MagneticReading;
use royuan_codec::magnetic::{MagneticField, MmRange};
use royuan_codec::magnetism_ctl;

/// As duas varreduras que o firmware expõe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationKind {
    /// `SET_MAGNETISM_CAL` — curso mínimo (`0x1C`).
    Min,
    /// `SET_MAGNETISM_MAXIMUM_CALIBRATION` — curso máximo (`0x1E`).
    Max,
}

impl CalibrationKind {
    pub const ALL: [CalibrationKind; 2] = [CalibrationKind::Min, CalibrationKind::Max];

    pub fn label(self) -> &'static str {
        match self {
            CalibrationKind::Min => "curso mínimo",
            CalibrationKind::Max => "curso máximo",
        }
    }

    pub fn opcode(self) -> u8 {
        match self {
            CalibrationKind::Min => 0x1C,
            CalibrationKind::Max => 0x1E,
        }
    }

    pub fn vendor_name(self) -> &'static str {
        match self {
            CalibrationKind::Min => "SET_MAGNETISM_CAL",
            CalibrationKind::Max => "SET_MAGNETISM_MAXIMUM_CALIBRATION",
        }
    }

    /// Frames do ciclo completo: liga, a placa varre, desliga.
    pub fn frames(self, family: royuan_codec::Family) -> Result<Vec<[u8; 64]>, String> {
        let on = match self {
            CalibrationKind::Min => magnetism_ctl::encode_calibrate_min(family, true),
            CalibrationKind::Max => magnetism_ctl::encode_calibrate_max(family, true),
        }
        .map_err(|error| format!("codec 0x{:02X}: {error}", self.opcode()))?;
        let off = match self {
            CalibrationKind::Min => magnetism_ctl::encode_calibrate_min(family, false),
            CalibrationKind::Max => magnetism_ctl::encode_calibrate_max(family, false),
        }
        .map_err(|error| format!("codec 0x{:02X}: {error}", self.opcode()))?;
        Ok(vec![on, off])
    }
}

/// Uma calibração pronta para o diálogo. Os frames já estão rendidos; o
/// `dry_run` decide se `execute` abre o dispositivo.
#[derive(Clone, Debug, PartialEq)]
pub struct CalibrationPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub kind: CalibrationKind,
    pub frames: Vec<[u8; 64]>,
    pub dry_run: bool,
    /// De onde veio a leitura que serviu de base.
    pub base_label: String,
}

impl CalibrationPlan {
    pub fn frame_hexes(&self) -> Vec<String> {
        self.frames.iter().map(|frame| frame::hex(frame)).collect()
    }

    pub fn frame_hex(&self) -> String {
        self.frames
            .first()
            .map(|frame| frame::hex(frame))
            .unwrap_or_default()
    }

    pub fn opcode(&self) -> u8 {
        self.kind.opcode()
    }

    /// `true` quando o plano nunca pode virar escrita real: veio de fixture.
    pub fn forced_simulation(&self) -> bool {
        self.base_label.contains("fixture")
    }
}

/// O que o envio devolveu. A calibração não tem leitura de volta: o firmware
/// varre o curso e não confirma. O texto abaixo é o que a tela pode afirmar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalibrationOutcome {
    pub sent: usize,
    pub simulated: bool,
    pub note: String,
}

impl CalibrationOutcome {
    pub fn simulated(kind: CalibrationKind) -> Self {
        Self {
            sent: 0,
            simulated: true,
            note: format!(
                "dry-run: nada foi enviado; o ciclo {} ({:02X} liga / {:02X} desliga) \
                 é o que sairia",
                kind.label(),
                kind.opcode(),
                kind.opcode()
            ),
        }
    }

    pub fn sent(frames: usize) -> Self {
        Self {
            sent: frames,
            simulated: false,
            note: format!(
                "{frames} frame(s) de calibração enviados; a placa não devolve confirmação — \
                 confira o curso no teclado"
            ),
        }
    }
}

/// A família que fala `0x1C`/`0x1E`. Fora dela, a tela recusa a calibração em
/// vez de mandar um opcode que a placa trata como outra coisa.
/// Relógio em ms para a linha do tempo do popup (o `egui` usa segundos em
/// `input.time`; aqui o instantâneo do sistema serve ao worker e à tela).
pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

pub fn calibration_family(family_key: Option<&str>) -> Result<royuan_codec::Family, String> {
    match family_key {
        Some("gen2") => Ok(royuan_codec::Family::Gen2),
        Some("yc500") => Ok(royuan_codec::Family::Yc500),
        _ => Err(
            "esta placa não fala a família que tem 0x1C/0x1E (gen2 ou yc500); \
             a calibração fica fora de faixa"
                .to_string(),
        ),
    }
}

/// Valores que caíram fora da faixa física do campo (`0.1..=4.0` mm para
/// travel/lift/RT). Uma leitura assim não serve de base: o plano é recusado.
pub fn out_of_range(reading: &MagneticReading) -> Vec<(u16, MagneticField, f32)> {
    let mut out = Vec::new();
    for key in &reading.block.keys {
        for field in [
            MagneticField::Travel,
            MagneticField::Lift,
            MagneticField::RtPress,
            MagneticField::RtLift,
        ] {
            if let Some(mm) = key.get(field) {
                if !MagneticField::range(field).contains(mm) {
                    out.push((key.index, field, mm));
                }
            }
        }
    }
    out
}

/// Uma linha da tabela por tecla: o que a leitura trouxe e se está na faixa.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyTravel {
    pub index: u16,
    pub name: String,
    pub travel: Option<f32>,
    pub lift: Option<f32>,
    pub rt_press: Option<f32>,
    pub rt_lift: Option<f32>,
    pub out_of_range: Vec<MagneticField>,
}

impl KeyTravel {
    pub fn has_values(&self) -> bool {
        self.travel.is_some() || self.lift.is_some() || self.rt_press.is_some() || self.rt_lift.is_some()
    }
}

/// As teclas com algum valor, na ordem do bloco. Uma tecla que a placa omitiu
/// fica fora; a tela mostra só o que existe.
pub fn key_travels(reading: &MagneticReading) -> Vec<KeyTravel> {
    let mut out = Vec::new();
    for key in &reading.block.keys {
        let mut row = KeyTravel {
            index: key.index,
            name: crate::magnetic_page::key_name(key.index),
            travel: key.get(MagneticField::Travel),
            lift: key.get(MagneticField::Lift),
            rt_press: key.get(MagneticField::RtPress),
            rt_lift: key.get(MagneticField::RtLift),
            out_of_range: Vec::new(),
        };
        if !row.has_values() {
            continue;
        }
        for (index, field, mm) in out_of_range(reading) {
            if index == key.index {
                let _ = mm;
                if !row.out_of_range.contains(&field) {
                    row.out_of_range.push(field);
                }
            }
        }
        out.push(row);
    }
    out
}

/// Monta o plano. `dry_run` vem do app; uma leitura de fixture força `true`.
/// Recusa família sem `0x1C`/`0x1E` e leitura com valor fora de faixa.
pub fn build_plan(
    board: &BoardInfo,
    reading: &MagneticReading,
    kind: CalibrationKind,
    dry_run: bool,
) -> Result<CalibrationPlan, String> {
    let family = calibration_family(board.family_key)?;
    if reading.fields.is_empty() {
        return Err(
            "a leitura não trouxe nenhum campo de curso; sem base não há calibração".to_string(),
        );
    }
    let bad = out_of_range(reading);
    if !bad.is_empty() {
        let (index, field, mm) = bad[0];
        return Err(format!(
            "recusado: a tecla {index} tem {} fora de faixa ({mm:.2} mm; a faixa é {}); \
             corrija o curso antes de calibrar",
            field.name(),
            MagneticField::range(field).label()
        ));
    }
    let frames = kind.frames(family)?;
    Ok(CalibrationPlan {
        vendor_id: board.vendor_id,
        product_id: board.product_id,
        model: board.model.clone(),
        kind,
        frames,
        dry_run: dry_run || reading.fixture,
        base_label: reading.base_label().to_string(),
    })
}

/// A faixa de um campo, para a legenda da tabela.
pub fn range_text(field: MagneticField) -> String {
    let range: MmRange = MagneticField::range(field);
    range.label()
}

/// O diálogo de confirmação, com os dois frames e o aviso de que o curso muda.
pub(crate) fn confirm_view_calibration(plan: &CalibrationPlan) -> ConfirmView {
    let mut view = ConfirmView::new(
        format!("{} — calibração de {}", plan.model, plan.kind.label()),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            format!("Enviar {} frames", plan.frames.len())
        },
    )
    .row("placa", format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id))
    .row("comando", format!("{} (0x{:02X})", plan.kind.vendor_name(), plan.opcode()))
    .row("base", plan.base_label.clone())
    .row("ciclo", "liga (1) · espera ~2 s · desliga (0)".to_string())
    .frame_caption("frames exatos (64 bytes, feature report — liga e desliga):")
    .hint(
        "10 ms antes · 2 s de varredura entre os dois frames · a placa não devolve ack; \
         o curso só se confere no teclado",
    )
    .dry_run(plan.dry_run)
    .dry_run_note("dry-run ligado: nenhum frame de calibração será enviado")
    .warning(
        "Isto altera a placa: 0x1C/0x1E iniciam uma varredura de calibração de ~2 s e a tecla \
         fica sem curso utilizável durante ela. Não provado em hardware nesta bancada.",
    );
    if plan.forced_simulation() {
        view = view.note("A base é um fixture local (sem HID): este plano só simula.");
    }
    for (index, hex) in plan.frame_hexes().iter().enumerate() {
        view = view.frame(format!(
            "{} {}: {hex}",
            if index == 0 { "liga " } else { "desliga" },
            index
        ));
    }
    view
}

/// Quanto o vendor espera entre ligar e desligar a varredura (`~2 s`).
pub const SWEEP_MS: f64 = 2_000.0;

/// O passo do ciclo que o popup mostra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationStage {
    /// Nada em andamento.
    Idle,
    /// Primeiro frame enviado: a varredura começou.
    Lit,
    /// Os ~2 s passaram; o segundo frame (desligar) está a caminho.
    Settling,
    /// Os dois frames saíram (ou o envio falhou depois do primeiro).
    Done,
}

impl CalibrationStage {
    pub fn label(self) -> &'static str {
        match self {
            CalibrationStage::Idle => "parado",
            CalibrationStage::Lit => "1/2 · varredura ligada",
            CalibrationStage::Settling => "2/2 · desligando",
            CalibrationStage::Done => "concluído",
        }
    }
}

/// Progresso do ciclo de calibração.
///
/// O firmware não reporta progresso: ele recebe "ligar", varre o curso por
/// ~2 s e recebe "desligar". O popup mostra essa linha do tempo medida e diz
/// que a barra é de tempo, não de leitura da placa — nenhum número é inventado
/// como se viesse do hardware.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalibrationProgress {
    /// Ciclo em andamento/concluído; `None` = popup fechado.
    pub kind: Option<CalibrationKind>,
    /// Instante de início em ms (relógio do `egui`).
    pub started_ms: Option<f64>,
    /// O envio terminou (com ou sem erro).
    pub finished: bool,
    /// Última linha do resultado, quando o envio volta.
    pub note: String,
}

impl CalibrationProgress {
    /// Começa o popup do ciclo.
    pub fn start(&mut self, kind: CalibrationKind, now_ms: f64) {
        self.kind = Some(kind);
        self.started_ms = Some(now_ms);
        self.finished = false;
        self.note.clear();
    }

    /// O envio voltou: fecha a linha do tempo.
    pub fn finish(&mut self, note: impl Into<String>) {
        if self.kind.is_some() {
            self.finished = true;
            self.note = note.into();
        }
    }

    /// Esconde o popup.
    pub fn close(&mut self) {
        *self = CalibrationProgress::default();
    }

    /// Popup visível?
    pub fn is_open(&self) -> bool {
        self.kind.is_some()
    }

    /// Passo da linha do tempo em `now_ms`.
    pub fn stage(&self, now_ms: f64) -> CalibrationStage {
        let (Some(_), Some(started)) = (self.kind, self.started_ms) else {
            return CalibrationStage::Idle;
        };
        if self.finished {
            return CalibrationStage::Done;
        }
        if now_ms - started < SWEEP_MS {
            CalibrationStage::Lit
        } else {
            CalibrationStage::Settling
        }
    }

    /// Fração da barra: tempo decorrido sobre [`SWEEP_MS`], presa em `0..=1`.
    pub fn fraction(&self, now_ms: f64) -> f32 {
        match (self.kind, self.started_ms) {
            (Some(_), Some(started)) if !self.finished => {
                (((now_ms - started) / SWEEP_MS).clamp(0.0, 1.0)) as f32
            }
            (Some(_), Some(_)) => 1.0,
            _ => 0.0,
        }
    }
}

pub(crate) struct CalibrationPage {
    pub reading: Option<MagneticReading>,
    pub read_error: Option<String>,
    pub kind: CalibrationKind,
    pub last: Option<(CalibrationPlan, CalibrationOutcome)>,
    /// Popup do ciclo em andamento.
    pub progress: CalibrationProgress,
}

impl Default for CalibrationPage {
    fn default() -> Self {
        Self {
            reading: None,
            read_error: None,
            kind: CalibrationKind::Min,
            last: None,
            progress: CalibrationProgress::default(),
        }
    }
}

impl CalibrationPage {
    pub(crate) fn fixture(&mut self) {
        self.reading = Some(MagneticReading::fixture(
            royuan_codec::magnetic::MagneticModel::HE65_V2,
        ));
        self.read_error = None;
    }

    pub(crate) fn clear(&mut self) {
        self.reading = None;
        self.read_error = None;
        self.last = None;
    }

    /// Entry point, same swap the other pages use.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.calibration, self);
        app.calibration_tab(ui);
        std::mem::swap(&mut app.pages.calibration, self);
        None
    }
}

impl GuiApp {
    /// `Ler o curso` — the same `0xE5` block the magnetic editor reads. Demo
    /// answers with the labelled fixture and opens no HID.
    pub(crate) fn read_calibration_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_keyboard() {
            self.note(false, "esta placa não é um teclado gen2/yc500; não há curso a ler");
            return;
        }
        if self.is_demo() {
            self.pages.calibration.fixture();
            self.note(
                true,
                "calibração: exemplo local (fixture), nenhum HID foi aberto; \
                 toda calibração aqui é dry-run",
            );
            return;
        }
        if let Err(error) = calibration_family(board.family_key) {
            self.note(false, error);
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let profile = self.profile;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::CalibrationRead(session::read_magnetic(
                vid,
                pid,
                profile,
                royuan_codec::magnetic::MagneticModel::HE65_V2,
            )));
        });
        if let Err(error) = self.start("lendo o curso por tecla (0xE5, quatro páginas por campo)", rx)
        {
            self.note(false, error);
        }
    }

    /// Build the calibration plan and open the one dialog.
    pub(crate) fn open_confirm_for_calibration(&mut self, kind: CalibrationKind) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        let Some(reading) = self.pages.calibration.reading.clone() else {
            self.note(
                false,
                "leia o curso atual antes de calibrar: sem base não há plano",
            );
            return;
        };
        if !reading.fixture
            && !reading.valid_for(board.vendor_id, board.product_id, self.profile)
        {
            self.note(
                false,
                "a leitura em tela é de outra placa ou de outro perfil; leia de novo",
            );
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        match build_plan(&board, &reading, kind, dry_run) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Calibration(plan.clone()),
                    confirm_view_calibration(&plan),
                ));
            }
            Err(error) => self.note(false, error),
        }
    }

    /// The only place a calibration confirmation becomes work.
    pub(crate) fn execute_calibration_plan(&mut self, plan: CalibrationPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Calibration,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.note(false, refusal.message());
            return;
        }
        if plan.dry_run {
            let outcome = CalibrationOutcome::simulated(plan.kind);
            self.note(true, outcome.note.clone());
            self.pages.calibration.last = Some((plan, outcome));
            return;
        }
        self.pages
            .calibration
            .progress
            .start(plan.kind, now_ms());
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_calibration(&for_thread)
                .map(|outcome| (outcome, for_thread.clone()));
            let _ = tx.send(Msg::CalibrationSent(result));
        });
        if let Err(error) = self.start("enviando a calibração (0x1C/0x1E)", rx) {
            self.pages
                .calibration
                .progress
                .finish(format!("não iniciou: {error}"));
            self.note(false, error);
        }
    }

    /// O popup do ciclo de calibração.
    ///
    /// Os dois frames levam ~2 s entre si; a placa não manda progresso, então
    /// a barra é o tempo medido e o texto diz isso. Fecha sozinho quando o
    /// envio volta; antes disso só o "Fechar" esconde o popup (o worker
    /// continua e o resultado ainda chega ao status).
    pub(crate) fn calibration_progress_ui(&mut self, ctx: &egui::Context) {
        let progress = &self.pages.calibration.progress;
        if !progress.is_open() {
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let now = now_ms();
        let stage = progress.stage(now);
        let fraction = progress.fraction(now);
        let kind = progress.kind.map(|kind| kind.label()).unwrap_or("—");
        let note = progress.note.clone();
        let finished = progress.finished;
        let mut close = false;
        egui::Window::new("Calibração de curso")
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(
                    RichText::new(format!("{kind} · {}", stage.label()))
                        .size(theme.type_scale.body)
                        .color(p.text)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .animate(!finished)
                        .text(format!("{:.0}%", fraction * 100.0)),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "A placa não reporta o andamento da varredura: a barra segue o \
                         tempo medido (~2 s entre ligar e desligar), não uma leitura. \
                         Nada aqui confirma que o curso mudou.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                if !note.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&note).size(theme.type_scale.small).color(p.text));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(finished, egui::Button::new("Fechar"))
                        .clicked()
                    {
                        close = true;
                    }
                    if !finished {
                        ui.label(
                            RichText::new("envio em andamento…")
                                .size(theme.type_scale.micro)
                                .color(p.info),
                        );
                    }
                });
            });
        if close {
            self.pages.calibration.progress.close();
        }
        if !finished {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The tab body: base values, the table and the two calibration buttons.
    pub(crate) fn calibration_tab(&mut self, ui: &mut egui::Ui) {
        // Clicking the tab in demo mode shows the labelled fixture instead of
        // an empty page; a real board always starts with nothing read.
        if self.is_demo() && self.pages.calibration.reading.is_none() {
            self.pages.calibration.fixture();
        }
        self.calibration_progress_ui(ui.ctx());
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new(
                "Calibração de curso: mostra por tecla o travel, o lift e os dois \
                 pontos de rapid trigger que a placa reporta, e envia a varredura de curso \
                 mínimo (0x1C) ou máximo (0x1E). A varredura altera a placa e dura ~2 s; \
                 dry-run é o padrão.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(6.0);

        let Some(board) = self.board() else {
            ui.label(RichText::new("nenhuma placa selecionada").color(p.text_muted));
            return;
        };
        if !board.is_keyboard() {
            ui.label(
                RichText::new(
                    "Esta tela só existe para um teclado da família com eixo magnético \
                     (gen2/yc500); a placa selecionada não é uma.",
                )
                .color(p.warn),
            );
            return;
        }
        if let Err(error) = calibration_family(board.family_key) {
            ui.label(RichText::new(error).color(p.warn));
            return;
        }

        ui.horizontal(|ui| {
            if widgets::primary_button_enabled(
                ui,
                &theme,
                !self.is_demo() && self.job.is_none(),
                "Ler o curso atual",
                if self.is_demo() {
                    "modo fixture: a tabela já é o exemplo local; não há HID para ler"
                } else {
                    "uma leitura já está em andamento"
                },
            )
            .clicked()
            {
                self.read_calibration_board();
            }
            if self.is_demo() {
                ui.label(
                    RichText::new("fixture local: valores de exemplo, nenhum HID aberto")
                        .small()
                        .color(p.warn),
                );
            }
        });
        if let Some(reading) = &self.pages.calibration.reading {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} · perfil {} · {} campo(s)",
                    reading.base_label(),
                    self.profile + 1,
                    reading.fields.len()
                ))
                .small()
                .color(p.text_muted),
            );
        }
        if let Some(error) = &self.pages.calibration.read_error {
            ui.label(RichText::new(error).small().color(p.danger));
        }
        ui.add_space(8.0);

        let Some(reading) = self.pages.calibration.reading.clone() else {
            ui.label(
                RichText::new(
                    "Nenhuma leitura nesta sessão. Clique em \"Ler o curso atual\" para ver \
                     o travel/lift/RT por tecla; sem base, calibrar fica desabilitado.",
                )
                .color(p.text_muted),
            );
            return;
        };
        let rows = key_travels(&reading);
        if rows.is_empty() {
            ui.label(
                RichText::new(
                    "A leitura não devolveu nenhum valor de curso: esta placa não respondeu \
                     ao bloco magnético, então não há o que calibrar por aqui.",
                )
                .color(p.warn),
            );
            return;
        }
        let bad = out_of_range(&reading);
        if !bad.is_empty() {
            let (index, field, mm) = bad[0];
            ui.label(
                RichText::new(format!(
                    "{} tecla(s) com valor fora de faixa (ex.: tecla {index}, {} {mm:.2} mm): \
                     a calibração fica recusada até o curso ser corrigido.",
                    bad.len(),
                    field.name()
                ))
                .color(p.danger),
            );
        }

        let mut want: Option<CalibrationKind> = None;
        ui.horizontal_top(|ui| {
            // Table on the left, in its own scroll box: the page keeps the
            // calibration controls visible without scrolling past 69 keys.
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 306.0).max(420.0));
                egui::ScrollArea::vertical()
                    .id_salt("curso-tabela")
                    .max_height(430.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("tabela-curso")
                            .num_columns(6)
                            .spacing([10.0, 3.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for header in
                                    ["tecla", "travel", "lift", "RT press", "RT lift", "faixa"]
                                {
                                    ui.label(
                                        RichText::new(header)
                                            .small()
                                            .strong()
                                            .color(p.text_muted),
                                    );
                                }
                                ui.end_row();
                                for row in &rows {
                                    ui.label(
                                        RichText::new(format!("{} · {}", row.index, row.name))
                                            .small()
                                            .color(p.text),
                                    );
                                    for value in
                                        [row.travel, row.lift, row.rt_press, row.rt_lift]
                                    {
                                        ui.label(
                                            RichText::new(crate::magnetic_page::mm_text(value))
                                                .monospace()
                                                .small()
                                                .color(p.text),
                                        );
                                    }
                                    if row.out_of_range.is_empty() {
                                        ui.label(RichText::new("ok").small().color(p.ok));
                                    } else {
                                        widgets::pill(
                                            ui,
                                            &theme,
                                            "fora de faixa",
                                            PillTone::Danger,
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Faixas físicas: travel/lift/RT {} · zona morta {} · {} tecla(s) com valor.",
                        range_text(MagneticField::Travel),
                        range_text(MagneticField::DeadZone),
                        rows.len()
                    ))
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
            });
            ui.add_space(16.0);
            // The action column: choose the sweep and open the one dialog.
            ui.vertical(|ui| {
                ui.set_width(280.0);
                ui.label(
                    RichText::new("Calibrar")
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.label(
                    RichText::new(
                        "0x1C calibra o curso mínimo; 0x1E, o máximo. O ciclo liga, espera \
                         ~2 s e desliga.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.add_space(4.0);
                let labels: Vec<&str> =
                    CalibrationKind::ALL.iter().map(|kind| kind.label()).collect();
                let current = CalibrationKind::ALL
                    .iter()
                    .position(|kind| *kind == self.pages.calibration.kind)
                    .unwrap_or(0);
                let mut next = CalibrationKind::ALL[current];
                if let Some(index) = widgets::segmented_h(
                    ui,
                    &theme,
                    "tipo-calibracao",
                    &labels,
                    current,
                    26.0,
                ) {
                    next = CalibrationKind::ALL[index];
                    self.pages.calibration.kind = next;
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} · 0x{:02X}",
                        next.vendor_name(),
                        next.opcode()
                    ))
                    .small()
                    .color(p.warn),
                );
                ui.add_space(4.0);
                let enabled = bad.is_empty() && !self.is_demo() && self.job.is_none();
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    enabled,
                    &format!("Calibrar {}…", next.label()),
                    if self.is_demo() {
                        "fixture local: use a captura real de uma placa para simular a calibração"
                    } else if !bad.is_empty() {
                        "há valor fora de faixa na leitura; corrija antes de calibrar"
                    } else {
                        "espere o trabalho atual terminar"
                    },
                )
                .clicked()
                {
                    want = Some(next);
                }
                if self.is_demo() {
                    ui.label(
                        RichText::new(
                            "No modo fixture o botão fica travado; o diálogo abre pelo \
                             caminho de captura (EPOMAKER_GUI_CONFIRM=calibration).",
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
                if let Some((plan, outcome)) = &self.pages.calibration.last {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "última calibração · {} · {}",
                            plan.kind.label(),
                            if outcome.simulated { "simulada" } else { "enviada" }
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(&outcome.note)
                            .small()
                            .color(if outcome.simulated { p.accent_text } else { p.text }),
                    );
                }
            });
        });
        if let Some(kind) = want {
            self.open_confirm_for_calibration(kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::magnetic_page::MagneticRead;
    use royuan_codec::magnetic::{MagneticBlock, MagneticModel};

    fn reading_with(travel: &[(u16, f32)]) -> MagneticReading {
        let model = MagneticModel::HE65_V2;
        let mut block = MagneticBlock::empty(model);
        for (index, mm) in travel {
            // Valores gravados direto no campo: o teste constrói uma leitura
            // decodificada fora de faixa, que `set` recusaria de propósito.
            let key = block.key_mut(*index).expect("tecla existe");
            key.travel_mm = Some(*mm);
            key.lift_mm = Some((*mm + 0.5).min(4.0));
        }
        MagneticReading::new(
            0x3151,
            0x5030,
            0,
            model,
            MagneticRead {
                block,
                refused: Vec::new(),
            },
        )
    }

    #[test]
    fn a_calibration_plan_starts_in_dry_run_and_renders_the_two_frames() {
        let board = crate::app::demo_board();
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        let plan = build_plan(&board, &reading, CalibrationKind::Min, false)
            .expect("a fixture monta um plano");
        assert!(plan.dry_run, "fixture nunca vira escrita real, mesmo com dry-run desligado");
        assert_eq!(plan.frames.len(), 2, "liga e desliga");
        assert_eq!(plan.frames[0][0], 0x1C);
        assert_eq!(plan.frames[0][1], 1);
        assert_eq!(plan.frames[1][0], 0x1C);
        assert_eq!(plan.frames[1][1], 0);
        assert_eq!(plan.opcode(), 0x1C);
        assert!(plan.base_label.contains("fixture"));

        let max = build_plan(&board, &reading, CalibrationKind::Max, true).expect("máximo");
        assert_eq!(max.frames[0][0], 0x1E);
        assert_eq!(max.frames[1][0], 0x1E);
        assert_eq!(max.opcode(), 0x1E);
        assert_eq!(
            max.frame_hex().split(' ').next().unwrap(),
            "1e",
            "o primeiro byte do frame é o opcode"
        );

        let view = confirm_view_calibration(&max);
        assert!(view.dry_run);
        assert!(view.warning.unwrap_or_default().contains("altera a placa"));
        assert_eq!(view.frames.len(), 2);
    }

    #[test]
    fn an_out_of_range_value_refuses_the_calibration_instead_of_sending_it() {
        // 4.5 mm está fora de 0.1..=4.0: a leitura não serve de base.
        let reading = reading_with(&[(0, 1.5), (1, 4.5), (2, 2.0)]);
        let bad = out_of_range(&reading);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert_eq!(bad[0].1, MagneticField::Travel);
        let rows = key_travels(&reading);
        let key1 = rows.iter().find(|row| row.index == 1).expect("tecla 1 na tabela");
        assert_eq!(key1.out_of_range, vec![MagneticField::Travel]);

        let board = crate::app::demo_board();
        let error = build_plan(&board, &reading, CalibrationKind::Min, true)
            .expect_err("fora de faixa recusa");
        assert!(error.contains("fora de faixa"), "{error}");
        assert!(error.contains("tecla 1"), "{error}");
    }

    #[test]
    fn a_family_without_the_calibration_opcode_is_refused() {
        let mut board = crate::app::demo_board();
        board.family_key = Some("via");
        let reading = MagneticReading::fixture(MagneticModel::HE65_V2);
        let error = build_plan(&board, &reading, CalibrationKind::Min, true)
            .expect_err("via não tem 0x1C");
        assert!(error.contains("fora de faixa"), "{error}");
        assert!(calibration_family(Some("gen2")).is_ok());
        assert!(calibration_family(Some("yc500")).is_ok());
        assert!(calibration_family(Some("ch585")).is_err());
        assert!(calibration_family(None).is_err());
    }

    #[test]
    fn the_table_lists_only_keys_that_the_read_filled() {
        let fixture = MagneticReading::fixture(MagneticModel::HE65_V2);
        let rows = key_travels(&fixture);
        assert_eq!(
            rows.len(),
            crate::layout::HE65_KEYS.len() + crate::layout::EXTRA_SLOTS.len(),
            "o fixture preenche as teclas desenhadas mais os slots extras"
        );
        assert!(rows.iter().all(KeyTravel::has_values));
        assert!(rows.iter().all(|row| !row.name.is_empty()));
        assert!(rows.iter().all(|row| row.out_of_range.is_empty()));

        let sparse = reading_with(&[(5, 1.2)]);
        let rows = key_travels(&sparse);
        assert_eq!(rows.len(), 1, "só a tecla com valor entra");
        assert_eq!(rows[0].index, 5);
        assert_eq!(rows[0].travel, Some(1.2));
    }

    #[test]
    fn the_progress_popup_follows_the_measured_two_seconds() {
        let mut progress = CalibrationProgress::default();
        assert!(!progress.is_open());
        assert_eq!(progress.stage(0.0), CalibrationStage::Idle);
        assert_eq!(progress.fraction(0.0), 0.0);
        progress.start(CalibrationKind::Min, 1_000.0);
        assert!(progress.is_open());
        assert_eq!(progress.stage(1_000.0), CalibrationStage::Lit);
        assert_eq!(progress.stage(2_999.0), CalibrationStage::Lit);
        assert!((progress.fraction(2_000.0) - 0.5).abs() < 1e-4);
        assert_eq!(progress.stage(3_000.0), CalibrationStage::Settling);
        assert!((progress.fraction(9_000.0) - 1.0).abs() < f32::EPSILON);
        progress.finish("dois frames enviados");
        assert_eq!(progress.stage(9_000.0), CalibrationStage::Done);
        assert_eq!(progress.fraction(1_100.0), 1.0, "concluído é barra cheia");
        assert!(progress.note.contains("dois frames"));
        progress.close();
        assert!(!progress.is_open());
        assert_eq!(progress.stage(9_000.0), CalibrationStage::Idle);
    }

    #[test]
    fn the_simulated_outcome_never_claims_a_write() {
        let outcome = CalibrationOutcome::simulated(CalibrationKind::Max);
        assert!(outcome.simulated);
        assert_eq!(outcome.sent, 0);
        assert!(outcome.note.contains("dry-run"));
        let sent = CalibrationOutcome::sent(2);
        assert!(!sent.simulated);
        assert_eq!(sent.sent, 2);
        assert!(sent.note.contains("não devolve confirmação"));
    }
}
