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
use rust_i18n::t;

use crate::prelude::*;
use crate::magnetic_page::MagneticReading;
use crate::qualitative;
use royuan_codec::magnetic::{MagneticField, MmRange};
use royuan_codec::read::{Framing, KbOption};
use royuan_codec::{magnetism_ctl, Family};
use royuan_codec::magnetism_ctl::KeyMagnetismMode;

/// The local device key for the RT flag files. The model string has spaces,
/// which `localstate::device_key` refuses; the USB pair is stable and within
/// the allowed alphabet.
pub fn rt_device_key(vendor_id: u16, product_id: u16) -> String {
    format!("{vendor_id:04x}-{product_id:04x}")
}

/// Persist the RT choice where the vendor keeps `_RTStab_value`/`_RTStab_open`
/// (`epomaker-backup`'s local state, not the .epbak container).
pub fn remember_rt_stab(
    root: &std::path::Path,
    vendor_id: u16,
    product_id: u16,
    value_ms: u8,
    open: bool,
) -> Result<std::path::PathBuf, String> {
    let state = epomaker_backup::localstate::LocalState::new(root);
    let (value_path, _open_path) = state
        .save_rt_stab(
            &rt_device_key(vendor_id, product_id),
            epomaker_backup::localstate::RtStab { value_ms, open },
        )
        .map_err(|error| error.to_string())?;
    Ok(value_path)
}

/// Read the RT choice back. `None` means the pair was never saved; an error
/// (corrupt file) is reported, never replaced by a default.
pub fn recall_rt_stab(
    root: &std::path::Path,
    vendor_id: u16,
    product_id: u16,
) -> Result<Option<(u8, bool)>, String> {
    let state = epomaker_backup::localstate::LocalState::new(root);
    state
        .load_rt_stab(&rt_device_key(vendor_id, product_id))
        .map(|value| value.map(|stab| (stab.value_ms, stab.open)))
        .map_err(|error| error.to_string())
}

/// Where the GUI keeps the RT flag: the same backup directory the rest of the
/// local state lives in.
pub fn rt_root() -> std::path::PathBuf {
    crate::session::backup_dir()
}

/// Um dos três presets de sensibilidade do fornecedor.
///
/// Os valores vêm do texto do próprio app v4, não desta bancada:
///
/// * `Beginner` — "default trigger travel is 1.5 mm, and the fast trigger (RT)
///   is disabled" (`app_v4/dist/js/5789724e.js`, locale EN; alemão em
///   `16265489.js`);
/// * `Sensitive` (o `Game Configuration` do fornecedor) — "WASD keys set to
///   0.1 mm trigger travel and RT, while other keys maintain 1.5 mm travel";
/// * `Ultimate` — "WASD keys set to 0.1 mm trigger travel, and RT set to the
///   most sensitive 0.04 mm".
///
/// O próprio fornecedor avisa: "Note: This configuration cannot adjust the
/// trigger settings". Este módulo repete o aviso e **não escreve** travel/RT
/// por tecla: o caminho de preset só transporta o modo `0x1D` (yc500). Os
/// quatro modos são os do vendor (`comfort|sensitive|gaming|custom`); o
/// mapeamento nome→modo é declarado na tela, porque o app v4 não publica qual
/// modo cada preset escolhe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensitivityPreset {
    pub name: &'static str,
    /// O rótulo do fornecedor, para a paridade ficar legível.
    pub vendor_name: &'static str,
    /// Acionamento documentado, em mm, para as teclas do escopo.
    pub travel_mm: f32,
    /// Acionamento das demais teclas (`0.1` só em WASD; as outras ficam em 1.5).
    pub other_travel_mm: f32,
    /// `true` quando o preset vale só para WASD.
    pub wasd_only: bool,
    /// RT documentado em mm; `None` quando o fornecedor não publica o valor.
    pub rt_mm: Option<f32>,
    /// RT ligado/desligado, como o texto do fornecedor diz.
    pub rt_enabled: bool,
    /// Modo `0x1D` que este preset manda no yc500 (mapeamento declarado).
    pub mode: KeyMagnetismMode,
}

/// Maior RT stab que o byte 4 do `SET_KBOPTION` aceita (5 × 25 ms).
pub const MAX_RT_STAB_MS: u8 = 125;

/// Collapse runs of whitespace (the vendor gate string carries six literal
/// spaces between "Sensitive" and "gravam") so a label reads as one sentence.
pub(crate) fn normalized_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The "Ler o curso atual" button: primary mint only when it can act. When it
/// cannot, it is an ordinary disabled button — the old primary-at-50% read as
/// an enabled control.
pub(crate) fn read_course_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    enabled: bool,
    hover: &str,
) -> bool {
    if enabled {
        return widgets::primary_button_enabled(
            ui,
            theme,
            true,
            &t!("calibration.read_course_button").into_owned(),
            hover,
        )
        .clicked();
    }
    ui.add_enabled(
        false,
        egui::Button::new(t!("calibration.read_course_button").into_owned()),
    )
        .on_disabled_hover_text(hover)
        .clicked()
}

/// O aviso do fornecedor sobre o preset travar o ajuste fino do gatilho.
///
/// Texto EN original: "Note: This configuration cannot adjust the trigger
/// settings" (`app_v4/dist/js/5789724e.js`). A tela mostra o original e a
/// consequência: os valores por tecla são referência, não são gravados.
pub const TRIGGER_LOCK_NOTICE: &str = "Nota do fornecedor: \"This configuration cannot adjust the \
     trigger settings\" — com este preset, o acionamento por tecla não é ajustado; os valores \
     documentados são referência, e o preset não grava travel/RT por tecla";

/// Localized form of [`TRIGGER_LOCK_NOTICE`] for the screen.
pub fn trigger_lock_notice() -> String {
    t!("calibration.trigger_lock_notice").into_owned()
}

/// Os três presets do fornecedor, na ordem da tela.
pub const SENSITIVITY_PRESETS: [SensitivityPreset; 3] = [
    SensitivityPreset {
        name: "Beginner",
        vendor_name: "新手配置 (Beginner Configuration)",
        travel_mm: 1.5,
        other_travel_mm: 1.5,
        wasd_only: false,
        rt_mm: None,
        rt_enabled: false,
        mode: KeyMagnetismMode::Comfort,
    },
    SensitivityPreset {
        name: "Sensitive",
        vendor_name: "游戏配置 (Game Configuration)",
        travel_mm: 0.1,
        other_travel_mm: 1.5,
        wasd_only: true,
        rt_mm: None,
        rt_enabled: true,
        mode: KeyMagnetismMode::Gaming,
    },
    SensitivityPreset {
        name: "Ultimate",
        vendor_name: "极限配置 (Ultimate Configuration)",
        travel_mm: 0.1,
        other_travel_mm: 1.5,
        wasd_only: true,
        rt_mm: Some(0.04),
        rt_enabled: true,
        mode: KeyMagnetismMode::Sensitive,
    },
];

impl SensitivityPreset {
    pub const ALL: [SensitivityPreset; 3] = SENSITIVITY_PRESETS;

    /// O nome do fornecedor como a tela desenha: só o nome EN. O texto chinês
    /// (`新手配置`) fica no dado do fornecedor, não na tela — mesmo quando a
    /// máquina tem face CJK — porque a interface é PT/EN e o parêntese inglês
    /// já nomeia o preset.
    pub fn display_vendor_name(&self, _fallback_font: bool) -> String {
        crate::cjk::render(self.vendor_name, false)
    }

    pub fn label(self) -> &'static str {
        self.name
    }

    /// A frase do fornecedor que este preset resume, em PT, com a fonte no
    /// módulo. Não é um segundo conjunto de valores: é a leitura do texto.
    pub fn documented_hint(self) -> String {
        match self.mode {
            KeyMagnetismMode::Comfort => {
                t!("calibration.preset.hint_comfort").into_owned()
            }
            KeyMagnetismMode::Gaming => {
                t!("calibration.preset.hint_gaming").into_owned()
            }
            _ => t!("calibration.preset.hint_ultimate").into_owned(),
        }
    }

    /// A regra documentada em uma linha: escopo, acionamento e RT.
    pub fn summary(self) -> String {
        let scope = if self.wasd_only {
            t!(
                "calibration.preset.scope_wasd",
                travel = format!("{:.2}", self.travel_mm),
                other = format!("{:.2}", self.other_travel_mm)
            )
            .into_owned()
        } else {
            t!(
                "calibration.preset.scope_all",
                travel = format!("{:.2}", self.travel_mm)
            )
            .into_owned()
        };
        let rt = if !self.rt_enabled {
            t!("calibration.preset.rt_off").into_owned()
        } else if let Some(mm) = self.rt_mm {
            t!(
                "calibration.preset.rt_value",
                mm = format!("{mm:.2}")
            )
            .into_owned()
        } else {
            t!("calibration.preset.rt_on_unpublished").into_owned()
        };
        t!(
            "calibration.preset.summary_line",
            name = self.name,
            scope = scope,
            rt = rt,
            mode = self.mode.name()
        )
        .into_owned()
    }
}

/// O que o preset manda no fio, por família.
///
/// yc500 tem `SET_KEY_MAGNETISM_MODE 0x1D`, então o preset vira o modo.
/// gen2 NÃO tem `0x1D` e o preset do fornecedor é travel/RT por tecla: escrever
/// o `SET_KBOPTION` com um RT stab escolhido aqui seria inventar um byte que o
/// fornecedor não publica. Por isso o gen2 recusa, com o motivo nomeado.
pub fn preset_action(
    family: royuan_codec::Family,
    preset: SensitivityPreset,
) -> Result<MagnetAction, String> {
    match family {
        royuan_codec::Family::Yc500 => Ok(MagnetAction::Mode(preset.mode)),
        other => Err(t!(
            "calibration.preset.action_refused",
            preset = preset.label(),
            family = format!("{other:?}")
        )
        .into_owned()),
    }
}

/// Um controle do bloco magnético que não é a varredura de curso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MagnetAction {
    /// `SET_KEY_MAGNETISM_MODE 0x1D` (yc500).
    Mode(KeyMagnetismMode),
    /// `SET_MAGNETISM_REPOR 0x1B` — o fluxo de curso ao vivo ("RT contínuo").
    Stream(bool),
}

impl MagnetAction {
    pub fn label(self) -> String {
        match self {
            MagnetAction::Mode(mode) => {
                t!("calibration.magnet.mode_label", mode = mode.name()).into_owned()
            }
            MagnetAction::Stream(true) => {
                t!("calibration.magnet.stream_on_label").into_owned()
            }
            MagnetAction::Stream(false) => {
                t!("calibration.magnet.stream_off_label").into_owned()
            }
        }
    }
}

/// Um controle magnético pronto para o diálogo. O frame já está rendido pelo
/// codec; `dry_run` decide se `send` abre o dispositivo.
#[derive(Clone, Debug, PartialEq)]
pub struct MagnetPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: Family,
    pub action: MagnetAction,
    pub frame: [u8; 64],
    pub dry_run: bool,
}

impl MagnetPlan {
    pub fn build(
        board: &BoardInfo,
        action: MagnetAction,
        dry_run: bool,
    ) -> Result<MagnetPlan, String> {
        let family = calibration_family(board.family_key)?;
        let report = match action {
            MagnetAction::Mode(mode) => magnetism_ctl::encode_key_mode(family, mode),
            MagnetAction::Stream(on) => magnetism_ctl::encode_report_stream(family, on),
        }
        .map_err(|error| {
            t!("calibration.error.codec", error = error.to_string()).into_owned()
        })?;
        Ok(MagnetPlan {
            vendor_id: board.vendor_id,
            product_id: board.product_id,
            model: board.model.clone(),
            family,
            action,
            frame: report,
            dry_run,
        })
    }

    pub fn opcode(&self) -> u8 {
        self.frame[0]
    }

    pub fn frame_hex(&self) -> String {
        frame::hex(&self.frame)
    }
}

/// O que um controle magnético devolveu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagnetOutcome {
    pub sent: usize,
    pub simulated: bool,
    /// `0x9D` lido depois do modo; `None` quando o comando não tem leitura.
    pub read_back: Option<KeyMagnetismMode>,
    pub note: String,
}

impl MagnetOutcome {
    pub fn simulated(action: MagnetAction) -> Self {
        Self {
            sent: 0,
            simulated: true,
            read_back: None,
            note: t!(
                "calibration.magnet.simulated_note",
                label = action.label(),
                opcode = format!(
                    "{:02X}",
                    match action {
                        MagnetAction::Mode(_) => 0x1D,
                        MagnetAction::Stream(_) => 0x1B,
                    }
                )
            )
            .into_owned(),
        }
    }
}

/// O `GET` do modo de sensibilidade (`0x9D`), só yc500.
pub fn mode_query_frame(family: Family) -> Result<[u8; 64], String> {
    let opcode = family
        .key_magnetism_mode_get()
        .ok_or_else(|| t!("calibration.error.no_mode_get").into_owned())?;
    royuan_codec::read::build(opcode, &[], Framing::Classic).map_err(|error| error.to_string())
}

/// Fase do assistente de calibração por tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantPhase {
    Idle,
    /// "Solte todas as teclas" antes da varredura mínima.
    Release,
    /// Pressionando cada tecla, uma por vez.
    Pressing,
    /// Todas confirmadas: falta a varredura máxima.
    MaxSweep,
    Done,
}

impl AssistantPhase {
    pub fn label(self) -> String {
        match self {
            AssistantPhase::Idle => t!("calibration.phase.idle").into_owned(),
            AssistantPhase::Release => {
                t!("calibration.phase.release").into_owned()
            }
            AssistantPhase::Pressing => {
                t!("calibration.phase.pressing").into_owned()
            }
            AssistantPhase::MaxSweep => {
                t!("calibration.phase.max_sweep").into_owned()
            }
            AssistantPhase::Done => t!("calibration.phase.done").into_owned(),
        }
    }
}

/// Assistente que ordena as teclas para o operador durante a varredura.
///
/// O firmware só tem `0x1C`/`0x1E`: uma varredura do bloco inteiro, sem
/// comando por tecla. O assistente não finge medir tecla por tecla — ele
/// ordena a sequência, guarda o que o operador confirmou e diz, em cada passo,
/// que a confirmação é do operador e não da placa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PressAssistant {
    pub phase: AssistantPhase,
    pub cursor: usize,
    pub keys: Vec<u16>,
}

impl PressAssistant {
    pub fn new(keys: Vec<u16>) -> Self {
        Self {
            phase: AssistantPhase::Idle,
            cursor: 0,
            keys,
        }
    }

    /// A ordem medida do bloco: uma entrada por tecla desenhada.
    pub fn for_layout() -> Self {
        Self::new((0..crate::layout::HE65_KEYS.len() as u16).collect())
    }

    pub fn start(&mut self) {
        self.phase = AssistantPhase::Release;
        self.cursor = 0;
    }

    pub fn reset(&mut self) {
        self.phase = AssistantPhase::Idle;
        self.cursor = 0;
    }

    /// A varredura mínima saiu: começa a sequência de teclas.
    pub fn min_sent(&mut self) -> bool {
        if self.phase != AssistantPhase::Release {
            return false;
        }
        self.phase = AssistantPhase::Pressing;
        true
    }

    pub fn current_key(&self) -> Option<u16> {
        if self.phase != AssistantPhase::Pressing {
            return None;
        }
        self.keys.get(self.cursor).copied()
    }

    pub fn current_name(&self) -> Option<String> {
        self.current_key().map(crate::magnetic_page::key_name)
    }

    /// O operador confirma a tecla atual; a última leva à varredura máxima.
    pub fn confirm(&mut self) -> bool {
        if self.phase != AssistantPhase::Pressing {
            return false;
        }
        self.cursor += 1;
        if self.cursor >= self.keys.len() {
            self.phase = AssistantPhase::MaxSweep;
        }
        true
    }

    /// A varredura máxima saiu: o assistente termina.
    pub fn max_sent(&mut self) -> bool {
        if self.phase != AssistantPhase::MaxSweep {
            return false;
        }
        self.phase = AssistantPhase::Done;
        true
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.cursor.min(self.keys.len()), self.keys.len())
    }
}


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

    pub fn label(self) -> String {
        match self {
            CalibrationKind::Min => t!("calibration.kind.min").into_owned(),
            CalibrationKind::Max => t!("calibration.kind.max").into_owned(),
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
        .map_err(|error| {
            t!(
                "calibration.error.codec_opcode",
                opcode = format!("{:02X}", self.opcode()),
                error = error.to_string()
            )
            .into_owned()
        })?;
        let off = match self {
            CalibrationKind::Min => magnetism_ctl::encode_calibrate_min(family, false),
            CalibrationKind::Max => magnetism_ctl::encode_calibrate_max(family, false),
        }
        .map_err(|error| {
            t!(
                "calibration.error.codec_opcode",
                opcode = format!("{:02X}", self.opcode()),
                error = error.to_string()
            )
            .into_owned()
        })?;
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
            note: t!(
                "calibration.outcome.simulated_note",
                kind = kind.label(),
                opcode = format!("{:02X}", kind.opcode())
            )
            .into_owned(),
        }
    }

    pub fn sent(frames: usize) -> Self {
        Self {
            sent: frames,
            simulated: false,
            note: t!(
                "calibration.outcome.sent_note",
                frames = frames
            )
            .into_owned(),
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
        _ => Err(t!("calibration.error.family_without_sweep").into_owned()),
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
        return Err(t!("calibration.plan.no_fields_error").into_owned());
    }
    let bad = out_of_range(reading);
    if !bad.is_empty() {
        let (index, field, mm) = bad[0];
        return Err(t!(
            "calibration.plan.out_of_range_error",
            index = index,
            field = field.name(),
            mm = format!("{mm:.2}"),
            range = MagneticField::range(field).label()
        )
        .into_owned());
    }
    let frames = kind.frames(family)?;
    Ok(CalibrationPlan {
        vendor_id: board.vendor_id,
        product_id: board.product_id,
        model: board.model.clone(),
        kind,
        frames,
        dry_run: dry_run || reading.fixture,
        base_label: reading.base_label_localized(),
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
        t!(
            "calibration.confirm.title",
            model = plan.model.clone(),
            kind = plan.kind.label()
        )
        .into_owned(),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            if plan.frames.len() == 1 {
                t!("calibration.confirm.send_frames_one", count = plan.frames.len()).into_owned()
            } else {
                t!("calibration.confirm.send_frames_other", count = plan.frames.len()).into_owned()
            }
        },
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("calibration.confirm.command_label").into_owned(),
        t!(
            "calibration.confirm.command_value",
            vendor = plan.kind.vendor_name(),
            opcode = format!("{:02X}", plan.opcode())
        )
        .into_owned(),
    )
    .row(t!("magnetic.confirm.row_base").into_owned(), plan.base_label.clone())
    .row(
        t!("calibration.confirm.cycle_label").into_owned(),
        t!("calibration.confirm.cycle_value").into_owned(),
    )
    .frame_caption(t!("calibration.confirm.frame_caption").into_owned())
    .hint(t!("calibration.confirm.hint").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("mouse_magnetic.cal_dry_run_note").into_owned())
    .warning(t!("calibration.confirm.warning").into_owned());
    if plan.forced_simulation() {
        view = view.note(t!("calibration.confirm.fixture_note").into_owned());
    }
    for (index, hex) in plan.frame_hexes().iter().enumerate() {
        view = view.frame(
            t!(
                "calibration.confirm.frame_line",
                phase = if index == 0 {
                    t!("calibration.confirm.frame_on").into_owned()
                } else {
                    t!("calibration.confirm.frame_off").into_owned()
                },
                index = index,
                hex = hex
            )
            .into_owned(),
        );
    }
    view
}

/// O diálogo de um controle magnético (modo `0x1D` ou stream `0x1B`).
pub(crate) fn confirm_view_magnet(plan: &MagnetPlan) -> ConfirmView {
    let readback = matches!(plan.action, MagnetAction::Mode(_));
    let mut view = ConfirmView::new(
        t!(
            "calibration.magnet_confirm.title",
            model = plan.model.clone(),
            action = plan.action.label()
        )
        .into_owned(),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            t!("confirm.send_frame").into_owned()
        },
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("light.row.family").into_owned(), plan.family.name())
    .row(
        t!("calibration.confirm.command_label").into_owned(),
        format!("0x{:02X}", plan.opcode()),
    )
    .frame_caption(t!("app.mouse_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(if readback {
        t!("calibration.magnet_confirm.hint_readback").into_owned()
    } else {
        t!("calibration.magnet_confirm.hint_stream").into_owned()
    })
    .dry_run(plan.dry_run)
    .dry_run_note(t!("app.frame_dry_run_note").into_owned())
    .warning(t!("calibration.magnet_confirm.warning").into_owned());
    if plan.family == Family::Gen2 && matches!(plan.action, MagnetAction::Mode(_)) {
        view = view.note(t!("calibration.magnet_confirm.gen2_note").into_owned());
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
    pub fn label(self) -> String {
        match self {
            CalibrationStage::Idle => t!("calibration.stage.idle").into_owned(),
            CalibrationStage::Lit => t!("calibration.stage.lit").into_owned(),
            CalibrationStage::Settling => {
                t!("calibration.stage.settling").into_owned()
            }
            CalibrationStage::Done => t!("calibration.stage.done").into_owned(),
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
    /// Bloco KBOPTION lido (gen2): de onde o RT stab/anti-toque parte.
    pub kboption: Option<KbOption>,
    /// Valor de RT stab em edição; múltiplo de 25 e no máximo 125.
    pub rt_stab: u8,
    pub anti_touch: bool,
    /// Preset escolhido no cartão de sensibilidade.
    pub preset: SensitivityPreset,
    /// Último controle magnético (modo/stream) confirmado.
    pub last_magnet: Option<(MagnetPlan, MagnetOutcome)>,
    /// Modo de sensibilidade que a placa confirmou por último (`0x1D`): a
    /// edição por tecla exige `Custom` (`magnetic_page::custom_mode_gate`).
    pub mode: Option<KeyMagnetismMode>,
    /// Assistente de pressionar tecla por tecla.
    pub assistant: PressAssistant,
    pub control_error: Option<String>,
}

impl Default for CalibrationPage {
    fn default() -> Self {
        Self {
            reading: None,
            read_error: None,
            kind: CalibrationKind::Min,
            last: None,
            progress: CalibrationProgress::default(),
            kboption: None,
            rt_stab: 50,
            anti_touch: false,
            preset: SENSITIVITY_PRESETS[0],
            mode: None,
            last_magnet: None,
            assistant: PressAssistant::for_layout(),
            control_error: None,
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
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_keyboard() {
            self.note(
                false,
                if crate::debug::enabled() {
                    t!("calibration.read.not_keyboard_debug").into_owned()
                } else {
                    t!("calibration.read.not_keyboard_clean").into_owned()
                },
            );
            return;
        }
        if self.is_demo() {
            self.pages.calibration.fixture();
            self.note(true, t!("calibration.read.demo_note").into_owned());
            return;
        }
        if let Err(error) = calibration_family(board.family_key) {
            self.note(false, error);
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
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
        if let Err(error) = self
            .start(t!("calibration.read.status").into_owned(), rx)
        {
            self.note(false, error);
        }
    }

    /// Escreve o bloco KBOPTION com o RT stab/anti-toque escolhidos, mantendo
    /// os outros campos exatamente como foram lidos.
    pub(crate) fn apply_rt_stab(&mut self, rt_stab: u8, anti_touch: bool) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                if crate::debug::enabled() {
                    t!("calibration.rt.family_debug").into_owned()
                } else {
                    t!("calibration.rt.family_clean").into_owned()
                },
            );
            return;
        };
        if family != Family::Gen2 {
            let text = if crate::debug::enabled() {
                t!("calibration.rt.non_gen2_debug").into_owned()
            } else {
                t!("calibration.rt.non_gen2_clean").into_owned()
            };
            self.pages.calibration.control_error = Some(text.clone());
            self.note(false, text);
            return;
        }
        if rt_stab > 125 || rt_stab % 25 != 0 {
            let text = t!(
                "calibration.rt.invalid_error",
                rt_stab = rt_stab
            )
            .into_owned();
            self.pages.calibration.control_error = Some(text.clone());
            self.note(false, text);
            return;
        }
        let Some(base) = self.pages.calibration.kboption.clone() else {
            let text = t!("calibration.rt.read_first_error").into_owned();
            self.pages.calibration.control_error = Some(text.clone());
            self.note(false, text);
            return;
        };
        let mut after = base.clone();
        after.rt_stab = rt_stab;
        after.anti_mistouch = anti_touch;
        let knob = crate::settings::SettingKnob::KbOption(after);
        match crate::settings::SettingPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            family,
            knob,
            Some(crate::settings::SettingValue::KbOption(base)),
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => {
                self.pages.calibration.control_error = None;
                // O flag local é a escolha do operador, não a confirmação:
                // grava mesmo em dry-run, como o `_RTStab_open` do fornecedor.
                if let Err(error) = remember_rt_stab(
                    &rt_root(),
                    board.vendor_id,
                    board.product_id,
                    rt_stab,
                    anti_touch || rt_stab > 0,
                ) {
                    self.note(
                        false,
                        t!(
                            "calibration.rt.flag_save_failed",
                            error = error
                        )
                        .into_owned(),
                    );
                }
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Setting(plan.clone()),
                    confirm_view_setting(&plan),
                ));
            }
            Err(error) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Troca o modo de sensibilidade para `Custom` (`0x1D`, yc500), que é o
    /// pré-requisito da edição por tecla. Mesmo diálogo de qualquer escrita;
    /// dry-run não envia.
    pub(crate) fn apply_custom_mode(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                if crate::debug::enabled() {
                    t!("calibration.custom.family_debug").into_owned()
                } else {
                    t!("calibration.custom.family_clean").into_owned()
                },
            );
            return;
        };
        if family != Family::Yc500 {
            let text = t!("calibration.custom.non_yc500_error").into_owned();
            self.pages.calibration.control_error = Some(text.clone());
            self.note(false, text);
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        match MagnetPlan::build(
            &board,
            MagnetAction::Mode(KeyMagnetismMode::Custom),
            dry_run,
        ) {
            Ok(plan) => {
                self.pages.calibration.mode = Some(KeyMagnetismMode::Custom);
                self.pages.calibration.control_error = None;
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Magnet(plan.clone()),
                    confirm_view_magnet(&plan),
                ));
            }
            Err(error) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// `Ler RT stab / anti-toque` — o `GET_KBOPTION 0x89` (gen2) que o cartão de
    /// sensibilidade usa como base. Sem essa leitura a escrita do bloco fica
    /// travada: mandar o bloco com o resto zerado apagaria sistema/Fn/WASD.
    pub(crate) fn read_calibration_settings(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                if crate::debug::enabled() {
                    t!("calibration.kboption_read.family_debug").into_owned()
                } else {
                    t!("calibration.kboption_read.family_clean").into_owned()
                },
            );
            return;
        };
        if self.is_demo() {
            let option = crate::settings::default_kboption();
            self.pages.calibration.rt_stab = option.rt_stab;
            self.pages.calibration.anti_touch = option.anti_mistouch;
            self.pages.calibration.kboption = Some(option);
            self.pages.calibration.control_error = None;
            self.note(
                true,
                t!("calibration.kboption_read.demo_note").into_owned(),
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::CalibrationSettings(session::read_settings(vid, pid, family)));
        });
        if let Err(error) =
            self.start(t!("calibration.kboption_read.status").into_owned(), rx)
        {
            self.note(false, error);
        }
    }

    /// Aplica o preset escolhido. No yc500 ele manda o modo `0x1D`; no gen2 a
    /// tela recusa com o motivo (o preset do fornecedor é travel/RT por tecla,
    /// e esta família não tem `0x1D`). O aviso de que a configuração não ajusta
    /// o gatilho acompanha o cartão.
    pub(crate) fn apply_sensitivity_preset(&mut self, preset: SensitivityPreset) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(family) = board.family_key.and_then(royuan_family) else {
            self.note(
                false,
                if crate::debug::enabled() {
                    t!("calibration.preset.family_debug").into_owned()
                } else {
                    t!("calibration.preset.family_clean").into_owned()
                },
            );
            return;
        };
        let dry_run = self.dry_run || self.is_demo();
        let action = match preset_action(family, preset) {
            Ok(action) => action,
            Err(error) => {
                self.pages.calibration.preset = preset;
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, error);
                return;
            }
        };
        match MagnetPlan::build(&board, action, dry_run) {
            Ok(plan) => {
                self.pages.calibration.preset = preset;
                self.pages.calibration.mode = Some(preset.mode);
                self.pages.calibration.control_error = None;
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Magnet(plan.clone()),
                    confirm_view_magnet(&plan),
                ));
            }
            Err(error) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Abre o diálogo de um controle magnético solto (RT contínuo).
    pub(crate) fn open_confirm_for_magnet(&mut self, action: MagnetAction) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let dry_run = self.dry_run || self.is_demo();
        match MagnetPlan::build(&board, action, dry_run) {
            Ok(plan) => {
                self.pages.calibration.control_error = None;
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Magnet(plan.clone()),
                    confirm_view_magnet(&plan),
                ));
            }
            Err(error) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// O único lugar onde um controle magnético confirmado vira trabalho.
    pub(crate) fn execute_magnet_plan(&mut self, plan: MagnetPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Calibration,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::MagneticKeys, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = MagnetOutcome::simulated(plan.action);
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::MagneticKeys,
                0,
                outcome.note.clone(),
            ));
            self.pages.calibration.last_magnet = Some((plan, outcome));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_magnet(&for_thread).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::MagnetSent(result));
        });
        if let Err(error) =
            self.start(t!("calibration.magnet.sending_status").into_owned(), rx)
        {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::MagneticKeys,
                error,
            ));
        }
    }

    /// Build the calibration plan and open the one dialog.
    pub(crate) fn open_confirm_for_calibration(&mut self, kind: CalibrationKind) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(reading) = self.pages.calibration.reading.clone() else {
            self.note(
                false,
                t!("calibration.plan.read_first_note").into_owned(),
            );
            return;
        };
        if !reading.fixture
            && !reading.valid_for(board.vendor_id, board.product_id, self.profile)
        {
            self.note(
                false,
                t!("magnetic.gate.other_board").into_owned(),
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
            self.publish_refusal(crate::notice::Domain::Calibration, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = CalibrationOutcome::simulated(plan.kind);
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Calibration,
                0,
                outcome.note.clone(),
            ));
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
        if let Err(error) =
            self.start(t!("calibration.plan.sending_status").into_owned(), rx)
        {
            self.pages
                .calibration
                .progress
                .finish(t!(
                    "calibration.plan.not_started_note",
                    error = error
                )
                .into_owned());
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Calibration,
                error,
            ));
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
        let kind = progress.kind.map(|kind| kind.label()).unwrap_or_else(|| "—".to_string());
        let note = progress.note.clone();
        let finished = progress.finished;
        let mut close = false;
        egui::Window::new(t!("mouse.cal_card_title").into_owned())
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label(
                    RichText::new(
                        t!(
                            "calibration.progress.header_line",
                            kind = kind,
                            stage = stage.label()
                        )
                        .into_owned(),
                    )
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
                    RichText::new(t!("calibration.progress.note").into_owned())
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
                        .add_enabled(
                            finished,
                            egui::Button::new(t!("overlay.close").into_owned()),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                    if !finished {
                        ui.label(
                            RichText::new(t!("calibration.progress.sending").into_owned())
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
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(if debug {
                t!("calibration.tab.intro_debug").into_owned()
            } else {
                t!("calibration.tab.intro_clean").into_owned()
            })
            .small()
            .color(p.text_muted),
        );
        ui.add_space(6.0);

        let Some(board) = self.board() else {
            ui.label(
                RichText::new(t!("common.no_board_selected").into_owned())
                    .color(p.text_muted),
            );
            return;
        };
        if !board.is_keyboard() {
            ui.label(
                RichText::new(t!("calibration.tab.not_keyboard").into_owned())
                .color(p.text_muted),
            );
            return;
        }
        if let Err(error) = calibration_family(board.family_key) {
            ui.label(RichText::new(error).color(p.warn));
            return;
        }

        ui.horizontal(|ui| {
            if read_course_button(
                ui,
                &theme,
                !self.is_demo() && self.job.is_none(),
                &if self.is_demo() {
                    t!("calibration.tab.read_demo_hover").into_owned()
                } else {
                    t!("keyboard.rail.read_reason_busy").into_owned()
                },
            ) {
                self.read_calibration_board();
            }
            if self.is_demo() {
                if debug {
                    ui.label(
                        RichText::new(
                            t!("calibration.tab.fixture_debug_label").into_owned(),
                        )
                            .small()
                            .color(p.text_muted),
                    );
                }
            }
        });
        if let Some(reading) = &self.pages.calibration.reading {
            ui.add_space(4.0);
            ui.label(
                RichText::new(if debug {
                    t!(
                        "calibration.tab.reading_debug_line",
                        base = reading.base_label_localized(),
                        profile = self.profile + 1,
                        fields = reading.fields.len()
                    )
                    .into_owned()
                } else {
                    t!(
                        "calibration.tab.reading_clean_line",
                        base = if reading.fixture {
                            t!("calibration.tab.fixture_base_clean").into_owned()
                        } else {
                            reading.base_label_localized()
                        },
                        profile = self.profile + 1
                    )
                    .into_owned()
                })
                .small()
                .color(p.text_muted),
            );
        }
        if let Some(error) = &self.pages.calibration.read_error {
            ui.label(RichText::new(error).small().color(p.danger));
        }
        ui.add_space(8.0);

        // ------------------------------------------ presets de sensibilidade
        let mut preset_action: Option<SensitivityPreset> = None;
        let mut custom_mode_action = false;
        let mut rt_action: Option<(u8, bool)> = None;
        let mut magnet_action: Option<MagnetAction> = None;
        let mut read_rt = false;
        let mut assistant_sweep: Option<CalibrationKind> = None;
        let mut assistant_step: Option<u8> = None; // 0 start, 1 min sent, 2 confirm, 3 max sent, 4 reset
        widgets::card(
            ui,
            &theme,
            &t!("calibration.presets_card.title").into_owned(),
            crate::debug::only(
                debug,
                t!("calibration.presets_card.subtitle_debug").into_owned(),
            )
            .as_deref(),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for preset in SensitivityPreset::ALL {
                        let selected = self.pages.calibration.preset == preset;
                        if ui
                            .selectable_label(selected, RichText::new(preset.label()).small())
                            .clicked()
                        {
                            self.pages.calibration.preset = preset;
                        }
                    }
                    if widgets::primary_button_enabled(
                        ui,
                        &theme,
                        self.job.is_none(),
                        &t!("calibration.presets_card.apply_button").into_owned(),
                        &t!("magnetic.gate.busy").into_owned(),
                    )
                    .clicked()
                    {
                        preset_action = Some(self.pages.calibration.preset);
                    }
                    if ui
                        .add_enabled(
                            self.job.is_none()
                                && self.pages.calibration.mode
                                    != Some(KeyMagnetismMode::Custom),
                            egui::Button::new(
                                t!("calibration.presets_card.custom_button").into_owned(),
                            ),
                        )
                        .on_hover_text(crate::magnetic_page::custom_mode_required_localized())
                        .clicked()
                    {
                        custom_mode_action = true;
                    }
                    if ui
                        .add_enabled(
                            self.job.is_none(),
                            egui::Button::new(
                                t!("calibration.presets_card.read_rt_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("calibration.presets_card.read_rt_hover").into_owned(),
                        )
                        .clicked()
                    {
                        read_rt = true;
                    }
                });
                let mode_line = match self.pages.calibration.mode {
                    Some(KeyMagnetismMode::Custom) => {
                        t!("calibration.presets_card.mode_custom_line").into_owned()
                    }
                    Some(mode) => crate::magnetic_page::custom_mode_gate(Some(mode))
                        .err()
                        .unwrap_or_default(),
                    None => crate::magnetic_page::custom_mode_gate(None)
                        .err()
                        .unwrap_or_default(),
                };
                ui.label(
                    RichText::new(normalized_space(&mode_line))
                        .size(theme.type_scale.small)
                        .color(if self.pages.calibration.mode == Some(KeyMagnetismMode::Custom) {
                            p.info
                        } else {
                            p.text_muted
                        }),
                );
                ui.label(
                    RichText::new(self.pages.calibration.preset.summary())
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                ui.label(
                    RichText::new(self.pages.calibration.preset.display_vendor_name(
                        crate::cjk::available(),
                    ))
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
                );
                ui.label(
                    RichText::new(trigger_lock_notice())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                if debug {
                    ui.label(
                        RichText::new(
                            t!("calibration.presets_card.origin_debug_note").into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                }
                if let Some(kb) = &self.pages.calibration.kboption {
                    if debug {
                        ui.label(
                            RichText::new(
                                t!(
                                    "calibration.presets_card.kb_block_line",
                                    system = format!("{:?}", kb.system),
                                    fn_index = kb.fn_index,
                                    anti = kb.anti_mistouch,
                                    rt = kb.rt_stab,
                                    wasd = kb.wasd_swap
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new(if debug {
                            t!("calibration.presets_card.no_kb_debug").into_owned()
                        } else {
                            t!("calibration.presets_card.no_kb_clean").into_owned()
                        })
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------- RT stab · anti-toque · RT contínuo
        widgets::card(
            ui,
            &theme,
            &t!("calibration.rt_card.title").into_owned(),
            crate::debug::only(
                debug,
                t!("calibration.rt_card.subtitle_debug").into_owned(),
            )
            .as_deref(),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("calibration.rt_card.rt_stab_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let mut rt = self.pages.calibration.rt_stab.min(MAX_RT_STAB_MS);
                    let response = ui.add(
                        egui::Slider::new(&mut rt, 0..=MAX_RT_STAB_MS)
                            .step_by(25.0)
                            .suffix(" ms"),
                    );
                    if response.changed() {
                        self.pages.calibration.rt_stab = rt;
                    }
                    if let Some(picked) = qualitative::buttons(
                        ui,
                        &qualitative::rt_stab_scale(),
                        self.pages.calibration.rt_stab,
                    ) {
                        self.pages.calibration.rt_stab = picked;
                    }
                    if ui
                        .checkbox(
                            &mut self.pages.calibration.anti_touch,
                            t!("calibration.rt_card.anti_touch_label").into_owned(),
                        )
                        .on_hover_text(
                            t!("calibration.rt_card.anti_touch_hover").into_owned(),
                        )
                        .changed()
                    {
                        // O valor em tela acompanha o clique; a escrita é o botão.
                    }
                    if widgets::primary_button_enabled(
                        ui,
                        &theme,
                        self.job.is_none(),
                        &t!("calibration.rt_card.send_button").into_owned(),
                        &t!("magnetic.gate.busy").into_owned(),
                    )
                    .on_hover_text(t!("calibration.rt_card.send_hover").into_owned())
                    .clicked()
                    {
                        rt_action = Some((
                            self.pages.calibration.rt_stab,
                            self.pages.calibration.anti_touch,
                        ));
                    }
                });
                qualitative::note(ui, &theme);
                if debug {
                    ui.label(
                        RichText::new(t!("calibration.rt_card.debug_note").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("calibration.rt_card.stream_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text),
                    );
                    if ui
                        .add_enabled(
                            self.job.is_none(),
                            egui::Button::new(
                                t!("calibration.rt_card.stream_on_button").into_owned(),
                            ),
                        )
                        .on_hover_text(if debug {
                            t!("calibration.rt_card.stream_on_hover_debug").into_owned()
                        } else {
                            t!("calibration.rt_card.stream_on_hover_clean").into_owned()
                        })
                        .clicked()
                    {
                        magnet_action = Some(MagnetAction::Stream(true));
                    }
                    if ui
                        .add_enabled(
                            self.job.is_none(),
                            egui::Button::new(
                                t!("calibration.rt_card.stream_off_button").into_owned(),
                            ),
                        )
                        .on_hover_text(if debug {
                            t!("calibration.rt_card.stream_off_hover_debug").into_owned()
                        } else {
                            t!("calibration.rt_card.stream_off_hover_clean").into_owned()
                        })
                        .clicked()
                    {
                        magnet_action = Some(MagnetAction::Stream(false));
                    }
                });
                if debug {
                    ui.label(
                        RichText::new(t!("calibration.rt_card.stream_debug_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------ assistente por tecla
        widgets::card(
            ui,
            &theme,
            &t!("calibration.assistant_card.title").into_owned(),
            crate::debug::only(
                debug,
                t!("calibration.assistant_card.subtitle_debug").into_owned(),
            )
            .as_deref(),
            |ui| {
                let phase = self.pages.calibration.assistant.phase;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(phase.label())
                            .size(theme.type_scale.small)
                            .strong()
                            .color(p.text),
                    );
                    let (done, total) = self.pages.calibration.assistant.progress();
                    if total > 0 && phase == AssistantPhase::Pressing {
                        ui.add(
                            egui::ProgressBar::new(done as f32 / total as f32)
                                .desired_width(160.0)
                                .text(format!("{done}/{total}")),
                        );
                    }
                });
                match phase {
                    AssistantPhase::Idle => {
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            self.job.is_none(),
                            &t!("mouse.wizard_start").into_owned(),
                            &t!("magnetic.gate.busy").into_owned(),
                        )
                        .clicked()
                        {
                            assistant_step = Some(0);
                        }
                    }
                    AssistantPhase::Release => {
                        ui.label(
                            RichText::new(if debug {
                                t!("calibration.assistant_card.release_debug").into_owned()
                            } else {
                                t!("calibration.assistant_card.release_clean").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            self.job.is_none() && !self.is_demo(),
                            &t!("calibration.assistant_card.min_sweep_button").into_owned(),
                            &if self.is_demo() {
                                t!(
                                    "calibration.assistant_card.fixture_locked_hover"
                                )
                                .into_owned()
                            } else {
                                t!("magnetic.gate.busy").into_owned()
                            },
                        )
                        .clicked()
                        {
                            assistant_sweep = Some(CalibrationKind::Min);
                        }
                        if ui
                            .add_enabled(
                                self.is_demo() && self.job.is_none(),
                                egui::Button::new(
                                    t!("calibration.assistant_card.mark_min_button").into_owned(),
                                ),
                            )
                            .on_hover_text(
                                t!("calibration.assistant_card.mark_fixture_hover").into_owned(),
                            )
                            .clicked()
                        {
                            assistant_step = Some(1);
                        }
                    }
                    AssistantPhase::Pressing => {
                        let current = self
                            .pages
                            .calibration
                            .assistant
                            .current_name()
                            .unwrap_or_else(|| "—".to_string());
                        ui.label(
                            RichText::new(
                                t!(
                                    "calibration.assistant_card.pressing_line",
                                    current = current
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.body)
                            .color(p.accent_text),
                        );
                        if ui
                            .add_enabled(
                                self.job.is_none(),
                                egui::Button::new(
                                    t!("calibration.assistant_card.pressed_button").into_owned(),
                                ),
                            )
                            .clicked()
                        {
                            assistant_step = Some(2);
                        }
                    }
                    AssistantPhase::MaxSweep => {
                        ui.label(
                            RichText::new(if debug {
                                t!("calibration.assistant_card.max_sweep_debug").into_owned()
                            } else {
                                t!("calibration.assistant_card.max_sweep_clean").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            self.job.is_none() && !self.is_demo(),
                            &t!("calibration.assistant_card.max_sweep_button").into_owned(),
                            &if self.is_demo() {
                                t!(
                                    "calibration.assistant_card.fixture_locked_hover"
                                )
                                .into_owned()
                            } else {
                                t!("magnetic.gate.busy").into_owned()
                            },
                        )
                        .clicked()
                        {
                            assistant_sweep = Some(CalibrationKind::Max);
                        }
                        if ui
                            .add_enabled(
                                self.is_demo() && self.job.is_none(),
                                egui::Button::new(
                                    t!("calibration.assistant_card.mark_max_button").into_owned(),
                                ),
                            )
                            .on_hover_text(
                                t!("calibration.assistant_card.mark_fixture_hover").into_owned(),
                            )
                            .clicked()
                        {
                            assistant_step = Some(3);
                        }
                    }
                    AssistantPhase::Done => {
                        ui.label(
                            RichText::new(
                                t!("calibration.assistant_card.done_note").into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text),
                        );
                        if ui
                            .button(t!("calibration.assistant_card.restart_button").into_owned())
                            .clicked()
                        {
                            assistant_step = Some(4);
                        }
                    }
                }
                if debug {
                    ui.label(
                        RichText::new(t!("calibration.assistant_card.debug_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
            },
        );
        if let Some(error) = &self.pages.calibration.control_error {
            ui.add_space(4.0);
            ui.label(RichText::new(error).size(theme.type_scale.small).color(p.danger));
        }
        if read_rt {
            self.read_calibration_settings();
        }
        if let Some(preset) = preset_action {
            self.apply_sensitivity_preset(preset);
        }
        if custom_mode_action {
            self.apply_custom_mode();
        }
        if let Some((rt, anti)) = rt_action {
            self.apply_rt_stab(rt, anti);
        }
        if let Some(action) = magnet_action {
            self.open_confirm_for_magnet(action);
        }
        if let Some(kind) = assistant_sweep {
            self.open_confirm_for_calibration(kind);
        }
        if let Some(step) = assistant_step {
            match step {
                0 => {
                    self.pages.calibration.assistant.start();
                    self.pages.calibration.control_error = None;
                }
                1 => {
                    self.pages.calibration.assistant.min_sent();
                }
                2 => {
                    self.pages.calibration.assistant.confirm();
                }
                3 => {
                    self.pages.calibration.assistant.max_sent();
                }
                _ => self.pages.calibration.assistant.reset(),
            }
        }
        ui.add_space(theme.spacing.xl);

        let Some(reading) = self.pages.calibration.reading.clone() else {
            ui.label(
                RichText::new(t!("calibration.tab.no_reading").into_owned())
                .color(p.text_muted),
            );
            return;
        };
        let rows = key_travels(&reading);
        if rows.is_empty() {
            ui.label(
                RichText::new(t!("calibration.tab.no_values").into_owned())
                .color(p.text_muted),
            );
            return;
        }
        let bad = out_of_range(&reading);
        if !bad.is_empty() {
            let (index, field, mm) = bad[0];
            ui.label(
                RichText::new(
                    t!(
                        "calibration.tab.out_of_range_banner",
                        count = bad.len(),
                        index = index,
                        field = field.name(),
                        mm = format!("{mm:.2}")
                    )
                    .into_owned(),
                )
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
                                for header in [
                                    t!("magnetic.table.key").into_owned(),
                                    t!("calibration.table.travel_header").into_owned(),
                                    t!("calibration.table.lift_header").into_owned(),
                                    t!("magnetic.field_short.rt_press").into_owned(),
                                    t!("magnetic.field_short.rt_lift").into_owned(),
                                    t!("calibration.table.range_header").into_owned(),
                                ]
                                {
                                    let header = header.as_str();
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
                                        ui.label(RichText::new(t!("calibration.table.ok").into_owned()).small().color(p.ok));
                                    } else {
                                        widgets::pill(
                                            ui,
                                            &theme,
                                            &t!("calibration.table.out_of_range_pill")
                                                .into_owned(),
                                            PillTone::Danger,
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(6.0);
                if debug {
                    ui.label(
                        RichText::new(
                            t!(
                                "calibration.table.debug_ranges_line",
                                travel_range = range_text(MagneticField::Travel),
                                dead_range = range_text(MagneticField::DeadZone),
                                count = rows.len()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
            });
            ui.add_space(16.0);
            // The action column: choose the sweep and open the one dialog.
            ui.vertical(|ui| {
                ui.set_width(280.0);
                ui.label(
                    RichText::new(t!("calibration.action.heading").into_owned())
                        .font(FontId::new(
                            theme.type_scale.heading,
                            FontFamily::Name(theme.fonts.strong.into()),
                        ))
                        .color(p.text),
                );
                ui.label(
                    RichText::new(if debug {
                        t!("calibration.action.note_debug").into_owned()
                    } else {
                        t!("calibration.action.note_clean").into_owned()
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.add_space(4.0);
                let labels: Vec<String> =
                    CalibrationKind::ALL.iter().map(|kind| kind.label()).collect();
                let label_refs: Vec<&str> =
                    labels.iter().map(|label| label.as_str()).collect();
                let current = CalibrationKind::ALL
                    .iter()
                    .position(|kind| *kind == self.pages.calibration.kind)
                    .unwrap_or(0);
                let mut next = CalibrationKind::ALL[current];
                if let Some(index) = widgets::segmented_h(
                    ui,
                    &theme,
                    "tipo-calibracao",
                    &label_refs,
                    current,
                    26.0,
                ) {
                    next = CalibrationKind::ALL[index];
                    self.pages.calibration.kind = next;
                }
                ui.add_space(4.0);
                if debug {
                    ui.label(
                        RichText::new(format!(
                            "{} · 0x{:02X}",
                            next.vendor_name(),
                            next.opcode()
                        ))
                        .small()
                        .color(p.text_muted),
                    );
                }
                ui.add_space(4.0);
                let enabled = bad.is_empty() && !self.is_demo() && self.job.is_none();
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    enabled,
                    &t!(
                        "calibration.action.button",
                        kind = next.label()
                    )
                    .into_owned(),
                    &if self.is_demo() {
                        if crate::debug::enabled() {
                            t!("calibration.action.demo_debug_hover").into_owned()
                        } else {
                            t!("calibration.action.demo_clean_hover").into_owned()
                        }
                    } else if !bad.is_empty() {
                        t!("calibration.action.bad_values_hover").into_owned()
                    } else {
                        t!("magnetic.gate.busy").into_owned()
                    },
                )
                .clicked()
                {
                    want = Some(next);
                }
                if self.is_demo() && debug {
                    ui.label(
                        RichText::new(t!("calibration.action.fixture_locked_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
                if let Some((plan, outcome)) = &self.pages.calibration.last {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(
                        RichText::new(
                            t!(
                                "calibration.action.last_line",
                                kind = plan.kind.label(),
                                outcome = if outcome.simulated {
                                    t!("calibration.action.last_simulated").into_owned()
                                } else {
                                    t!("calibration.action.last_sent").into_owned()
                                }
                            )
                            .into_owned(),
                        )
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

    /// The right edge of the card surface painted by the real shell at the
    /// acceptance window. Cards are the only large rects filled with
    /// `palette.surface`; the central panel behind them uses `app_bg`.
    fn painted_card_right(tab: crate::app::Tab) -> f32 {
        let mut app = crate::app::GuiApp::for_test();
        app.selection = Some(crate::app::Selection::Demo);
        app.tab = tab;
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut right = 0.0;
        // Three frames settle the shared scroll area; the last one is measured.
        for _ in 0..3 {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 960.0),
                )),
                ..Default::default()
            });
            eframe::App::update(&mut app, &ctx, &mut frame);
            let output = ctx.end_pass();
            right = 0.0;
            for clipped in &output.shapes {
                collect_surface_right(&clipped.shape, app.theme.palette.surface, &mut right);
            }
        }
        right
    }

    fn collect_surface_right(shape: &egui::Shape, surface: egui::Color32, right: &mut f32) {
        match shape {
            egui::Shape::Rect(fill) if fill.fill == surface && fill.rect.width() > 200.0 => {
                *right = right.max(fill.rect.right());
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_surface_right(shape, surface, right);
                }
            }
            _ => {}
        }
    }

    /// P3 T19: the shared scrollbar used to appear only on the taller page, so
    /// its 16 px gutter narrowed Calibração while a short page such as Backup
    /// kept the full width — switching tabs made the cards jump. The useful
    /// right edge must be the same on both, with no horizontal overflow.
    #[test]
    fn calibration_and_settings_cards_share_the_right_margin() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let calibration = painted_card_right(crate::app::Tab::Calibration);
        let settings = painted_card_right(crate::app::Tab::Settings);
        let light = painted_card_right(crate::app::Tab::Light);
        let short_page = painted_card_right(crate::app::Tab::Backup);
        assert!(
            calibration > 0.0 && settings > 0.0 && light > 0.0 && short_page > 0.0,
            "nenhum card foi medido"
        );
        assert!(
            (calibration - settings).abs() <= 3.0,
            "card de Calibração termina em {calibration:.1}, o de Ajustes em {settings:.1}"
        );
        assert!(
            (calibration - light).abs() <= 3.0,
            "Iluminação termina em {light:.1}, Calibração em {calibration:.1}: gutter divergente"
        );
        assert!(
            (calibration - short_page).abs() <= 3.0,
            "gutter depende da altura da página: Calibração {calibration:.1}, Backup {short_page:.1}"
        );
        for (name, right) in [
            ("Calibração", calibration),
            ("Ajustes", settings),
            ("Iluminação", light),
            ("Backup", short_page),
        ] {
            assert!(right <= 1431.0, "card de {name} vaza para {right:.1}");
        }
    }

    /// P3 C1: "create-only" is an implementation detail, not operator copy.
    /// It may stay in technical comments, but not in a painted screen string.
    #[test]
    fn the_create_only_jargon_does_not_reach_the_screens() {
        for (name, source) in [
            ("app.rs", include_str!("app.rs")),
            ("backup_page.rs", include_str!("backup_page.rs")),
            ("magnetic_page.rs", include_str!("magnetic_page.rs")),
            ("screen_page.rs", include_str!("screen_page.rs")),
        ] {
            let painted: String = source
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !painted.contains("create-only"),
                "{name}: jargão técnico ainda em string de tela"
            );
        }
        // The operator copy behind those painted strings, resolved in pt-BR:
        // the LocalSettings subtitle, the backup empty state and the screen
        // work-saved note must keep saying "fresh copy", never the jargon.
        let local_settings_subtitle =
            rust_i18n::t!("app.page_subtitle.local_settings", locale = "pt-BR");
        assert!(
            local_settings_subtitle.contains("nova e importar pela confirmação"),
            "{local_settings_subtitle}"
        );
        let empty_state = rust_i18n::t!("backup.empty_state", locale = "pt-BR");
        assert!(empty_state.contains("exportação em cópia nova"), "{empty_state}");
        let saved_work = rust_i18n::t!(
            "screen.works.saved",
            locale = "pt-BR",
            path = "/obra.json",
            hash = "hash"
        );
        assert!(
            saved_work.contains("cópia nova: nada foi sobrescrito"),
            "{saved_work}"
        );
        assert!(include_str!("magnetic_page.rs").contains("arquivo .csv (cria arquivo novo)"));
    }

    #[test]
    fn the_screen_draws_only_the_english_vendor_name() {
        for preset in SensitivityPreset::ALL {
            // Even with a CJK face installed, the screen shows the EN name.
            let shown = preset.display_vendor_name(true);
            assert!(!crate::cjk::has_cjk(&shown), "{shown}");
            assert!(!shown.trim().is_empty(), "{shown}");
            assert!(preset.vendor_name.contains(shown.as_str()), "{shown}");
        }
    }

    #[test]
    fn the_gate_sentence_collapses_the_six_literal_spaces() {
        let gate = crate::magnetic_page::custom_mode_gate(Some(
            royuan_codec::magnetism_ctl::KeyMagnetismMode::Gaming,
        ))
        .unwrap_err();
        assert!(gate.contains("      "), "o dado de origem mudou: {gate}");
        let shown = normalized_space(&gate);
        assert!(!shown.contains("  "), "{shown}");
        assert!(shown.contains("Sensitive gravam"), "{shown}");
    }

    #[test]
    fn the_rt_button_names_the_whole_object() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use rust_i18n::t;
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let source = include_str!("calibration_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(
            source.contains("calibration.rt_card.send_button"),
            "rótulo truncado"
        );
        assert!(!source.contains("Enviar RT/anti…"), "sobrou o rótulo com …");
        assert_eq!(
            t!("calibration.rt_card.send_button").as_ref(),
            "Enviar RT/anti-toque"
        );
    }

    #[test]
    fn the_disabled_read_course_button_uses_the_disabled_style() {
        let source = include_str!("calibration_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(
            source.contains("calibration.read_course_button"),
            "o botão desabilitado ainda é o primário mint a 50%"
        );
        // And the key resolves to the full button label, not a truncation.
        let label = rust_i18n::t!("calibration.read_course_button", locale = "pt-BR");
        assert_eq!(label.as_ref(), "Ler o curso atual");
        // E o caminho habilitado continua sendo o primário.
        assert!(source.contains("widgets::primary_button_enabled("));
    }

    #[test]
    fn the_rt_flag_round_trips_per_usb_pair_and_absent_is_none() {
        let root = std::env::temp_dir().join(format!(
            "epomaker-gui-rt-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(recall_rt_stab(&root, 0x3151, 0x503A).unwrap(), None);
        let path = remember_rt_stab(&root, 0x3151, 0x503A, 75, true).unwrap();
        assert!(path.exists());
        assert_eq!(
            recall_rt_stab(&root, 0x3151, 0x503A).unwrap(),
            Some((75, true))
        );
        // Outro par não herda a escolha.
        assert_eq!(recall_rt_stab(&root, 0x3151, 0x5030).unwrap(), None);
        // Chave de dispositivo dentro do alfabeto do localstate.
        assert_eq!(rt_device_key(0x3151, 0x503A), "3151-503a");
        let _ = std::fs::remove_dir_all(&root);
    }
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let outcome = CalibrationOutcome::simulated(CalibrationKind::Max);
        assert!(outcome.simulated);
        assert_eq!(outcome.sent, 0);
        assert!(outcome.note.contains("dry-run"));
        let sent = CalibrationOutcome::sent(2);
        assert!(!sent.simulated);
        assert_eq!(sent.sent, 2);
        assert!(sent.note.contains("não devolve confirmação"));
    }

    // ------------------------------------------- presets, RT e RT contínuo

    #[test]
    fn os_presets_do_fornecedor_tem_os_valores_publicados_no_app_v4() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let [beginner, sensitive, ultimate] = SensitivityPreset::ALL;
        assert_eq!(beginner.label(), "Beginner");
        assert!(beginner.vendor_name.contains("Beginner Configuration"));
        assert_eq!(beginner.travel_mm, 1.5);
        assert!(!beginner.wasd_only, "Beginner vale para todas as teclas");
        assert!(!beginner.rt_enabled, "RT desligado");
        assert!(beginner.rt_mm.is_none(), "o fornecedor não publica RT para o Beginner");

        assert_eq!(sensitive.label(), "Sensitive");
        assert!(sensitive.vendor_name.contains("Game Configuration"));
        assert_eq!((sensitive.travel_mm, sensitive.other_travel_mm), (0.1, 1.5));
        assert!(sensitive.wasd_only);
        assert!(sensitive.rt_enabled);
        assert!(
            sensitive.rt_mm.is_none(),
            "o texto do Game diz RT ligado, mas não publica o valor"
        );

        assert_eq!(ultimate.label(), "Ultimate");
        assert!(ultimate.vendor_name.contains("Ultimate Configuration"));
        assert_eq!((ultimate.travel_mm, ultimate.other_travel_mm), (0.1, 1.5));
        assert!(ultimate.wasd_only);
        assert!(ultimate.rt_enabled);
        assert_eq!(ultimate.rt_mm, Some(0.04));

        // O resumo mostra o que o fornecedor publica, e nada além.
        assert!(beginner.summary().contains("todas as teclas 1.50 mm"));
        assert!(beginner.summary().contains("RT desligado"));
        assert!(sensitive.summary().contains("WASD 0.10 mm"));
        assert!(sensitive.summary().contains("demais 1.50 mm"));
        assert!(ultimate.summary().contains("RT 0.04 mm"));
        for preset in SensitivityPreset::ALL {
            assert!(preset.summary().contains("mapeamento declarado"));
            assert!(!preset.summary().contains("RT stab"), "não é um valor nosso");
        }
    }

    #[test]
    fn o_aviso_do_fornecedor_diz_que_o_preset_nao_ajusta_o_gatilho() {
        assert!(
            TRIGGER_LOCK_NOTICE.contains("cannot adjust the trigger settings"),
            "o texto original é citado"
        );
        assert!(TRIGGER_LOCK_NOTICE.contains("não é ajustado"));
        assert!(TRIGGER_LOCK_NOTICE.contains("não grava travel/RT por tecla"));
        // Os três presets aceitam o aviso sem contradizer o resumo.
        for preset in SensitivityPreset::ALL {
            assert!(!preset.documented_hint().is_empty());
        }
    }

    #[test]
    fn o_preset_vira_modo_no_yc500_e_recusa_no_gen2_sem_inventar_byte() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        for preset in SensitivityPreset::ALL {
            assert_eq!(
                preset_action(Family::Yc500, preset),
                Ok(MagnetAction::Mode(preset.mode)),
                "yc500 tem 0x1D"
            );
            let error = preset_action(Family::Gen2, preset).expect_err("gen2 não tem 0x1D");
            assert!(error.contains(preset.label()), "{error}");
            assert!(error.contains("0x65"), "o caminho por tecla é nomeado: {error}");
            assert!(error.contains("nada foi enviado"), "{error}");
        }
        // O modo é o único byte que o preset carrega; o mapeamento é declarado.
        assert_eq!(SensitivityPreset::ALL[0].mode, KeyMagnetismMode::Comfort);
        assert_eq!(SensitivityPreset::ALL[1].mode, KeyMagnetismMode::Gaming);
        assert_eq!(SensitivityPreset::ALL[2].mode, KeyMagnetismMode::Sensitive);
    }

    #[test]
    fn o_modo_0x1d_so_existe_no_yc500_e_o_stream_0x1b_nas_duas() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let gen2 = crate::app::demo_board();
        let mut yc500 = gen2.clone();
        yc500.family_key = Some("yc500");

        let error = MagnetPlan::build(&gen2, MagnetAction::Mode(KeyMagnetismMode::Gaming), true)
            .expect_err("gen2 não tem 0x1D");
        assert!(error.contains("0x1D") || error.contains("SET_KEY_MAGNETISM_MODE"), "{error}");

        let mode = MagnetPlan::build(&yc500, MagnetAction::Mode(KeyMagnetismMode::Comfort), true)
            .expect("modo yc500");
        assert_eq!(mode.opcode(), 0x1D);
        assert_eq!(mode.frame[1], KeyMagnetismMode::Comfort.code());
        assert_eq!(mode.frame[1], 0);

        let on = MagnetPlan::build(&gen2, MagnetAction::Stream(true), true).expect("stream gen2");
        assert_eq!(on.opcode(), 0x1B);
        assert_eq!(on.frame[1], 1);
        let off = MagnetPlan::build(&yc500, MagnetAction::Stream(false), true).expect("stream yc500");
        assert_eq!(off.opcode(), 0x1B);
        assert_eq!(off.frame[1], 0);

        // O diálogo mostra o frame exato e o aviso; dry-run não promete envio.
        let view = confirm_view_magnet(&mode);
        assert!(view.dry_run);
        assert_eq!(view.frames.len(), 1);
        assert!(view.warning.unwrap_or_default().contains("Não verificado"));

        let simulated = MagnetOutcome::simulated(on.action);
        assert!(simulated.simulated);
        assert_eq!(simulated.sent, 0);
        assert!(simulated.note.contains("0x1B"));
    }

    #[test]
    fn o_assistente_percorre_as_fases_sem_afirmar_medicao_por_tecla() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut assistant = PressAssistant::new(vec![3, 4, 5]);
        assert_eq!(assistant.phase, AssistantPhase::Idle);
        assert_eq!(assistant.current_key(), None);
        assert!(!assistant.confirm(), "parado não confirma tecla");

        assistant.start();
        assert_eq!(assistant.phase, AssistantPhase::Release);
        assert!(assistant.min_sent());
        assert_eq!(assistant.phase, AssistantPhase::Pressing);
        assert!(!assistant.min_sent(), "a mínima só passa uma vez");

        assert_eq!(assistant.current_key(), Some(3));
        assert!(assistant.current_name().is_some());
        assert_eq!(assistant.progress(), (0, 3));
        assert!(assistant.confirm());
        assert_eq!(assistant.progress(), (1, 3));
        assert_eq!(assistant.current_key(), Some(4));
        assert!(assistant.confirm());
        assert!(assistant.confirm(), "a última tecla fecha a sequência");
        assert_eq!(assistant.phase, AssistantPhase::MaxSweep);
        assert_eq!(assistant.current_key(), None);
        assert_eq!(assistant.progress(), (3, 3));
        assert!(assistant.max_sent());
        assert_eq!(assistant.phase, AssistantPhase::Done);

        assistant.reset();
        assert_eq!(assistant.phase, AssistantPhase::Idle);
        assert_eq!(assistant.progress(), (0, 3));

        // A fase terminal é dita em texto; a tela usa o label.
        assert_eq!(AssistantPhase::Done.label(), "concluído");
        assert!(AssistantPhase::MaxSweep.label().contains("varredura máxima"));
        assert_eq!(
            PressAssistant::for_layout().keys.len(),
            crate::layout::HE65_KEYS.len()
        );
    }
}
