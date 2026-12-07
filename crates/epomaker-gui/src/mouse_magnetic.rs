//! Eixo magnético do mouse CH585 (a página `Mouse_磁轴设置` do vendor).
//!
//! O bloco vem inteiro na resposta de `GET_ALL_PARAMS_0` (`0x9F`, bytes
//! 53..=63) e é escrito por lado com `0x42`..`0x48`. Tudo aqui é **nível**
//! (档位), não milímetro: o bundle do fornecedor não publica tabela nível→mm e
//! converter seria inventar dado.
//!
//! * [`MouseMagneticReading`] — o `0x9F` decodificado e normalizado, com a
//!   procedência (placa e sessão) para o plano não usar leitura de outra tela;
//! * [`MouseMagneticDraft`] — os dois lados editáveis, com faixa e a regra
//!   `release <= press - 1` recusadas **antes** de virarem frame, cada recusa
//!   com o seu tipo ([`MagneticRefusal`]) e a sua frase;
//! * [`MouseMagneticPlan`] — somente os campos que mudaram, um frame por campo
//!   por lado, na ordem do vendor (release, press, RT, enable, háptico);
//! * a calibração de topo/fundo (`0x40`/`0x41`) e o `0x46` como ações
//!   explícitas, com o aviso de que mexem no sensor; sem releitura possível
//!   porque `0xC0`/`0xC1` devolvem o ADC, não o byte enviado.
//!
//! A escrita passa pelo mesmo [`writeflow`] do resto da GUI: dry-run não abre o
//! dispositivo, e só uma leitura de volta do `0x9F` igual ao plano é
//! `Verdict::Landed`.

use ch585_codec::magnetic::{
    check_travel_pair, get_magnetic_params, parse_magnetic_params, set_bottom_calibration,
    set_haptic_level, set_key_travel, set_press_travel_level, set_release_travel_level,
    set_rt_enable, set_rt_interval_level, set_top_calibration, HapticLevel, MagneticParams,
    PressTravelLevel, ReleaseTravelLevel, RtLevel, Side, HAPTIC_LEVEL_MAX, HAPTIC_LEVEL_MIN,
    PRESS_LEVEL_MAX, PRESS_LEVEL_MIN, RELEASE_LEVEL_MAX, RELEASE_LEVEL_MIN, RT_LEVEL_MAX,
    RT_LEVEL_MIN,
};
use ch585_codec::{Frame, REPORT_LEN};

use rust_i18n::t;

use crate::confirm::{confirm_send_label, ConfirmView, Confirmed};
use crate::frame::hex;
use crate::mouse::MouseIo;
use crate::qualitative;
use crate::writeflow::{self, TextMismatch, Verdict, WriteFlow};

#[allow(unused_imports)]
use crate::prelude::*;

/// O lado que a página edita. `Side::Both` edita os dois lados ao mesmo tempo
/// e o plano manda um frame por lado — nunca um valor só para os dois.
pub fn side_name(side: Side) -> String {
    match side {
        Side::Left => t!("mouse.part.left").into_owned(),
        Side::Right => t!("mouse.part.right").into_owned(),
        Side::Both => t!("mouse_magnetic.side.both").into_owned(),
    }
}

/// Um dos quatro níveis por lado.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LevelField {
    Press,
    Release,
    Rt,
    Haptic,
}

impl LevelField {
    pub fn label(self) -> String {
        match self {
            LevelField::Press => t!("mouse.level.press").into_owned(),
            LevelField::Release => t!("mouse.level.release").into_owned(),
            LevelField::Rt => t!("mouse.level.rt").into_owned(),
            LevelField::Haptic => t!("mouse.level.haptic").into_owned(),
        }
    }

    pub fn range(self) -> (u8, u8) {
        match self {
            LevelField::Press => (PRESS_LEVEL_MIN, PRESS_LEVEL_MAX),
            LevelField::Release => (RELEASE_LEVEL_MIN, RELEASE_LEVEL_MAX),
            LevelField::Rt => (RT_LEVEL_MIN, RT_LEVEL_MAX),
            LevelField::Haptic => (HAPTIC_LEVEL_MIN, HAPTIC_LEVEL_MAX),
        }
    }
}

/// Por que uma edição ou um plano foram recusados. Tipado para a UI e os
/// testes falarem do mesmo motivo, com a frase pronta para o operador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MagneticRefusal {
    /// Nenhuma leitura `0x9F` nesta sessão: sem base não há plano.
    NoReading,
    /// O `0x9F` voltou vazio/zerado: esta placa não é um mouse magnético.
    NotMagnetic { reason: String },
    /// O `0x9F` voltou como eco do pedido: o comando não existe na placa.
    Echo,
    /// `Side::Both` não identifica um lado único na leitura por lado.
    SideNotSingle { side: Side },
    /// Nível fora da faixa do vendor.
    LevelOutOfRange {
        side: Side,
        field: LevelField,
        value: u8,
        min: u8,
        max: u8,
    },
    /// `release <= press - 1` violado.
    TravelPair { side: Side, press: u8, release: u8 },
    /// Nada mudou desde a leitura.
    NothingChanged,
    /// Falha de transporte/HID, com o motivo medido.
    Transport(String),
    /// Erro do codec que não tem tipo próprio aqui.
    Codec(String),
}

impl std::fmt::Display for MagneticRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MagneticRefusal::NoReading => {
                write!(f, "{}", t!("mouse_magnetic.refusal_no_reading"))
            }
            MagneticRefusal::NotMagnetic { reason } => write!(
                f,
                "{}",
                t!("mouse_magnetic.refusal_not_magnetic", reason = reason)
            ),
            MagneticRefusal::Echo => {
                write!(f, "{}", t!("mouse_magnetic.refusal_echo"))
            }
            MagneticRefusal::SideNotSingle { side } => write!(
                f,
                "{}",
                t!("mouse_magnetic.refusal_side", side = side_name(*side))
            ),
            MagneticRefusal::LevelOutOfRange {
                side,
                field,
                value,
                min,
                max,
            } => write!(
                f,
                "{}",
                t!(
                    "mouse_magnetic.refusal_level_range",
                    side = side_name(*side),
                    field = field.label(),
                    value = value,
                    min = min,
                    max = max
                )
            ),
            MagneticRefusal::TravelPair {
                side,
                press,
                release,
            } => write!(
                f,
                "{}",
                t!(
                    "mouse_magnetic.refusal_travel_pair",
                    side = side_name(*side),
                    release = release,
                    press = press,
                    max_release = press.saturating_sub(1).min(RELEASE_LEVEL_MAX)
                )
            ),
            MagneticRefusal::NothingChanged => {
                write!(f, "{}", t!("mouse_magnetic.refusal_nothing_changed"))
            }
            MagneticRefusal::Transport(reason) => write!(f, "{reason}"),
            MagneticRefusal::Codec(reason) => write!(f, "{reason}"),
        }
    }
}

fn codec_refusal(error: ch585_codec::Error) -> MagneticRefusal {
    MagneticRefusal::Codec(error.to_string())
}

/// Os cinco valores de um lado, em nível cru (validados na borda).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct SideLevels {
    pub press: u8,
    pub release: u8,
    pub rt: u8,
    pub rt_enabled: bool,
    pub haptic: u8,
}

impl SideLevels {
    pub fn from_params(params: &MagneticParams, side: Side) -> Result<Self, MagneticRefusal> {
        let (press, release, rt, rt_enabled, haptic) = match side {
            Side::Left => (
                params.press_left,
                params.release_left,
                params.rt_interval_left,
                params.rt_enabled_left,
                params.haptic_left,
            ),
            Side::Right => (
                params.press_right,
                params.release_right,
                params.rt_interval_right,
                params.rt_enabled_right,
                params.haptic_right,
            ),
            Side::Both => return Err(MagneticRefusal::SideNotSingle { side }),
        };
        Ok(SideLevels {
            press,
            release,
            rt,
            rt_enabled,
            haptic,
        })
    }
}

/// Os dois lados do bloco, editáveis.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MouseMagneticDraft {
    pub left: SideLevels,
    pub right: SideLevels,
}

impl Default for MouseMagneticDraft {
    fn default() -> Self {
        Self {
            left: SideLevels {
                press: 3,
                release: 1,
                rt: 2,
                rt_enabled: false,
                haptic: 0,
            },
            right: SideLevels {
                press: 3,
                release: 1,
                rt: 2,
                rt_enabled: false,
                haptic: 0,
            },
        }
    }
}

impl MouseMagneticDraft {
    pub fn from_params(params: &MagneticParams) -> Result<Self, MagneticRefusal> {
        Ok(Self {
            left: SideLevels::from_params(params, Side::Left)?,
            right: SideLevels::from_params(params, Side::Right)?,
        })
    }

    pub fn side(&self, side: Side) -> Result<SideLevels, MagneticRefusal> {
        match side {
            Side::Left => Ok(self.left),
            Side::Right => Ok(self.right),
            Side::Both => Err(MagneticRefusal::SideNotSingle { side }),
        }
    }

    /// Todos os lados que a edição/planejamento toca.
    pub fn scope_sides(side: Side) -> Vec<Side> {
        match side {
            Side::Left => vec![Side::Left],
            Side::Right => vec![Side::Right],
            Side::Both => vec![Side::Left, Side::Right],
        }
    }

    fn each_side_mut(&mut self, side: Side) -> Vec<&mut SideLevels> {
        match side {
            Side::Left => vec![&mut self.left],
            Side::Right => vec![&mut self.right],
            Side::Both => vec![&mut self.left, &mut self.right],
        }
    }

    /// Grava um nível, recusando faixa e par (release/press) na hora. A recusa
    /// é tipada e a mensagem diz o que fazer.
    pub fn set_level(
        &mut self,
        side: Side,
        field: LevelField,
        value: u8,
    ) -> Result<(), MagneticRefusal> {
        let (min, max) = field.range();
        if value < min || value > max {
            return Err(MagneticRefusal::LevelOutOfRange {
                side,
                field,
                value,
                min,
                max,
            });
        }
        for levels in self.each_side_mut(side) {
            match field {
                LevelField::Press => {
                    if levels.release > value.saturating_sub(1) {
                        return Err(MagneticRefusal::TravelPair {
                            side,
                            press: value,
                            release: levels.release,
                        });
                    }
                    levels.press = value;
                }
                LevelField::Release => {
                    if value > levels.press.saturating_sub(1) {
                        return Err(MagneticRefusal::TravelPair {
                            side,
                            press: levels.press,
                            release: value,
                        });
                    }
                    levels.release = value;
                }
                LevelField::Rt => levels.rt = value,
                LevelField::Haptic => levels.haptic = value,
            }
        }
        Ok(())
    }

    pub fn set_rt_enabled(&mut self, side: Side, enabled: bool) {
        for levels in self.each_side_mut(side) {
            levels.rt_enabled = enabled;
        }
    }

    /// Confere faixa e par de todos os lados do escopo; é o que o plano roda
    /// antes de montar qualquer byte.
    pub fn validate(&self, side: Side) -> Result<(), MagneticRefusal> {
        for target in Self::scope_sides(side) {
            let levels = self.side(target)?;
            for field in [
                LevelField::Press,
                LevelField::Release,
                LevelField::Rt,
                LevelField::Haptic,
            ] {
                let value = match field {
                    LevelField::Press => levels.press,
                    LevelField::Release => levels.release,
                    LevelField::Rt => levels.rt,
                    LevelField::Haptic => levels.haptic,
                };
                let (min, max) = field.range();
                if value < min || value > max {
                    return Err(MagneticRefusal::LevelOutOfRange {
                        side: target,
                        field,
                        value,
                        min,
                        max,
                    });
                }
            }
            let press = PressTravelLevel::new(levels.press).map_err(codec_refusal)?;
            let release = ReleaseTravelLevel::new(levels.release).map_err(codec_refusal)?;
            check_travel_pair(press, release).map_err(|_| MagneticRefusal::TravelPair {
                side: target,
                press: levels.press,
                release: levels.release,
            })?;
        }
        Ok(())
    }

    /// Uma linha por lado, o que o diálogo e o read-back mostram. `Both`
    /// descreve os dois lados, porque é isso que o escopo escreve.
    pub fn describe_side(&self, side: Side) -> String {
        if side == Side::Both {
            return t!(
                "mouse_magnetic.describe_both",
                left = self.describe_side(Side::Left),
                right = self.describe_side(Side::Right)
            )
            .into_owned();
        }
        match self.side(side) {
            Ok(levels) => t!(
                "mouse_magnetic.describe_one",
                press = levels.press,
                release = levels.release,
                rt = levels.rt,
                rt_enabled = if levels.rt_enabled { "on" } else { "off" },
                haptic = levels.haptic
            )
            .into_owned(),
            Err(_) => "—".to_string(),
        }
    }
}

/// O que o `0x9F` devolveu, normalizado e com procedência.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseMagneticReading {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    /// Os bytes normalizados pelos clamps da página do vendor.
    pub params: MagneticParams,
    /// `true` só para o exemplo local do modo demo.
    pub fixture: bool,
}

impl MouseMagneticReading {
    pub fn draft(&self) -> MouseMagneticDraft {
        MouseMagneticDraft::from_params(&self.params).unwrap_or_default()
    }

    pub fn valid_for(&self, vendor_id: u16, product_id: u16) -> bool {
        !self.fixture && self.vendor_id == vendor_id && self.product_id == product_id
    }

    /// Um bloco magnético de verdade tem press em 1..=10 em pelo menos um lado;
    /// tudo zero é a resposta de uma placa que só repetiu o buffer vazio.
    pub fn is_magnetic(params: &MagneticParams) -> bool {
        params.press_left >= PRESS_LEVEL_MIN || params.press_right >= PRESS_LEVEL_MIN
    }

    pub fn label(&self) -> String {
        if self.fixture {
            t!("mouse_magnetic.reading_fixture").into_owned()
        } else {
            t!("mouse_magnetic.reading_board").into_owned()
        }
    }

    /// Uma linha com os dois lados, para o status depois da leitura.
    pub fn describe_pairs(&self) -> String {
        t!(
            "mouse_magnetic.describe_pairs",
            pl = self.params.press_left,
            rl = self.params.release_left,
            rtl = self.params.rt_interval_left,
            hl = self.params.haptic_left,
            pr = self.params.press_right,
            rr = self.params.release_right,
            rtr = self.params.rt_interval_right,
            hr = self.params.haptic_right
        )
        .into_owned()
    }
}

/// Reconstrói o `MagneticParams` a partir do rascunho, para atualizar a
/// leitura em tela depois de uma escrita que aterrissou.
pub fn params_from_draft(draft: &MouseMagneticDraft) -> MagneticParams {
    MagneticParams {
        haptic_left: draft.left.haptic,
        haptic_right: draft.right.haptic,
        level_auto_report: false,
        release_left: draft.left.release,
        release_right: draft.right.release,
        press_left: draft.left.press,
        press_right: draft.right.press,
        rt_enabled_left: draft.left.rt_enabled,
        rt_enabled_right: draft.right.rt_enabled,
        rt_interval_left: draft.left.rt,
        rt_interval_right: draft.right.rt,
    }
}

/// Lê o `0x9F` de um canal já aberto. Eco e bloco zerado são recusas com
/// motivo, não um valor inventado.
pub fn read_params(io: &mut dyn MouseIo) -> Result<MagneticParams, MagneticRefusal> {
    let request = get_magnetic_params().map_err(codec_refusal)?.into_report();
    let reply = io.read(&request).map_err(MagneticRefusal::Transport)?;
    if reply == request {
        return Err(MagneticRefusal::Echo);
    }
    parse_magnetic_params(&reply).map_err(codec_refusal)
}

fn frame_report(frame: Frame) -> [u8; REPORT_LEN] {
    frame.into_report()
}

/// Um frame do plano, com o lado e o opcode para o diálogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagneticFrame {
    pub side: Side,
    pub opcode: u8,
    pub frame: [u8; REPORT_LEN],
}

impl MagneticFrame {
    pub fn line(&self) -> String {
        t!(
            "mouse_magnetic.frame_line",
            side = side_name(self.side),
            opcode = format!("{:02x}", self.opcode),
            frame = hex(&self.frame)
        )
        .into_owned()
    }
}

/// Um plano de escrita do eixo magnético, só com os campos que mudaram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseMagneticPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub scope: Side,
    pub before: MouseMagneticDraft,
    pub after: MouseMagneticDraft,
    pub frames: Vec<MagneticFrame>,
    pub dry_run: bool,
}

impl MouseMagneticPlan {
    /// O token de confirmação: só este método produz um, e [`execute`] não
    /// aceita outra coisa.
    pub fn confirm(self) -> ConfirmedMouseMagnetic {
        Confirmed::new(self, ConfirmView::default())
    }

    pub fn frame_lines(&self) -> Vec<String> {
        self.frames.iter().map(MagneticFrame::line).collect()
    }

    /// Quantos campos mudaram, por lado (para o resumo do diálogo).
    pub fn changed_summary(&self) -> String {
        let mut parts = Vec::new();
        for side in MouseMagneticDraft::scope_sides(self.scope) {
            let before = self.before.side(side).ok();
            let after = self.after.side(side).ok();
            if before == after {
                continue;
            }
            parts.push(
                t!(
                    "mouse_magnetic.changed_side",
                    side = side_name(side),
                    before = before.map(|b| levels_line(&b)).unwrap_or_default(),
                    after = after.map(|a| levels_line(&a)).unwrap_or_default()
                )
                .into_owned(),
            );
        }
        parts.join(" · ")
    }
}

fn levels_line(levels: &SideLevels) -> String {
    t!(
        "mouse_magnetic.levels_line",
        press = levels.press,
        release = levels.release,
        rt = levels.rt,
        haptic = levels.haptic
    )
    .into_owned()
}

pub type ConfirmedMouseMagnetic = Confirmed<MouseMagneticPlan>;

/// Monta o plano. Sem leitura não há base; sem diferença não há frame; par
/// inválido é recusado com [`MagneticRefusal::TravelPair`].
pub fn build_plan(
    reading: Option<&MouseMagneticReading>,
    draft: &MouseMagneticDraft,
    scope: Side,
    dry_run: bool,
) -> Result<MouseMagneticPlan, MagneticRefusal> {
    let Some(reading) = reading else {
        return Err(MagneticRefusal::NoReading);
    };
    draft.validate(scope)?;
    let before = reading.draft();
    let mut frames = Vec::new();
    for side in MouseMagneticDraft::scope_sides(scope) {
        let old = before.side(side)?;
        let new = draft.side(side)?;
        if old.release != new.release {
            let frame = set_release_travel_level(
                side,
                ReleaseTravelLevel::new(new.release).map_err(codec_refusal)?,
            )
            .map_err(codec_refusal)?;
            frames.push(MagneticFrame {
                side,
                opcode: 0x42,
                frame: frame_report(frame),
            });
        }
        if old.press != new.press {
            let frame = set_press_travel_level(
                side,
                PressTravelLevel::new(new.press).map_err(codec_refusal)?,
            )
            .map_err(codec_refusal)?;
            frames.push(MagneticFrame {
                side,
                opcode: 0x43,
                frame: frame_report(frame),
            });
        }
        if old.rt != new.rt {
            let frame = set_rt_interval_level(side, RtLevel::new(new.rt).map_err(codec_refusal)?)
                .map_err(codec_refusal)?;
            frames.push(MagneticFrame {
                side,
                opcode: 0x44,
                frame: frame_report(frame),
            });
        }
        if old.rt_enabled != new.rt_enabled {
            let frame = set_rt_enable(side, new.rt_enabled).map_err(codec_refusal)?;
            frames.push(MagneticFrame {
                side,
                opcode: 0x45,
                frame: frame_report(frame),
            });
        }
        if old.haptic != new.haptic {
            let frame =
                set_haptic_level(side, HapticLevel::new(new.haptic).map_err(codec_refusal)?)
                    .map_err(codec_refusal)?;
            frames.push(MagneticFrame {
                side,
                opcode: 0x48,
                frame: frame_report(frame),
            });
        }
    }
    if frames.is_empty() {
        return Err(MagneticRefusal::NothingChanged);
    }
    Ok(MouseMagneticPlan {
        vendor_id: reading.vendor_id,
        product_id: reading.product_id,
        model: reading.model.clone(),
        scope,
        before,
        after: *draft,
        frames,
        dry_run,
    })
}

/// O que a leitura de volta deve mostrar, comparado lado a lado.
fn compare_plan(plan: &MouseMagneticPlan, got: &MouseMagneticDraft) -> Option<String> {
    let mut differences = Vec::new();
    for side in MouseMagneticDraft::scope_sides(plan.scope) {
        let (Ok(want), Ok(have)) = (plan.after.side(side), got.side(side)) else {
            continue;
        };
        for (field, want, have) in [
            (LevelField::Press, want.press, have.press),
            (LevelField::Release, want.release, have.release),
            (LevelField::Rt, want.rt, have.rt),
            (LevelField::Haptic, want.haptic, have.haptic),
        ] {
            if want != have {
                differences.push(
                    t!(
                        "mouse_magnetic.mismatch_field",
                        side = side_name(side),
                        field = field.label(),
                        want = want,
                        have = have
                    )
                    .into_owned(),
                );
            }
        }
        if want.rt_enabled != have.rt_enabled {
            differences.push(
                t!(
                    "mouse_magnetic.mismatch_rt",
                    side = side_name(side),
                    want = if want.rt_enabled { "on" } else { "off" },
                    have = if have.rt_enabled { "on" } else { "off" }
                )
                .into_owned(),
            );
        }
    }
    if differences.is_empty() {
        None
    } else {
        Some(differences.join(" · "))
    }
}

impl<'io> WriteFlow<dyn MouseIo + 'io> for MouseMagneticPlan {
    type Before = MouseMagneticDraft;
    type ReadBack = MouseMagneticDraft;
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    /// O plano já carrega o bloco que o operador revisou.
    fn read_before(&self, _io: &mut (dyn MouseIo + 'io)) -> Result<MouseMagneticDraft, String> {
        Ok(self.before)
    }

    fn send_all(&self, io: &mut (dyn MouseIo + 'io)) -> Result<usize, (usize, String)> {
        let mut sent = 0;
        for entry in &self.frames {
            if let Err(reason) = io.write(&entry.frame) {
                return Err((sent, reason));
            }
            sent += 1;
        }
        Ok(sent)
    }

    fn reread(&self, io: &mut (dyn MouseIo + 'io)) -> Result<MouseMagneticDraft, String> {
        let params = read_params(io).map_err(|error| error.to_string())?;
        MouseMagneticDraft::from_params(&params).map_err(|error| error.to_string())
    }

    fn compare(&self, got: &MouseMagneticDraft) -> Verdict<TextMismatch> {
        match compare_plan(self, got) {
            None => Verdict::Landed,
            Some(got) => Verdict::Mismatch(TextMismatch {
                expected: self.changed_summary(),
                got,
            }),
        }
    }

    fn simulated(&self) -> (Option<MouseMagneticDraft>, Option<MouseMagneticDraft>) {
        (Some(self.before), None)
    }
}

/// O que uma escrita do eixo magnético produziu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseMagneticOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub read_back: Option<MouseMagneticDraft>,
}

/// Uma escrita: antes (do plano), frames, releitura do `0x9F`, comparação.
pub fn execute(io: &mut dyn MouseIo, accepted: &ConfirmedMouseMagnetic) -> MouseMagneticOutcome {
    let flow = writeflow::run(accepted.plan(), io);
    MouseMagneticOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        read_back: flow.read_back,
    }
}

/// O diálogo de um plano magnético.
pub fn confirm_view(plan: &MouseMagneticPlan) -> ConfirmView {
    let left_label = if plan.scope == Side::Left {
        t!("confirm.before").into_owned()
    } else {
        t!("mouse_magnetic.before_left").into_owned()
    };
    let left_after = if plan.scope == Side::Left {
        t!("confirm.after").into_owned()
    } else {
        t!("mouse_magnetic.after_left").into_owned()
    };
    let mut view = ConfirmView::new(
        t!("mouse_magnetic.confirm_title", model = plan.model).into_owned(),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            t!("mouse_magnetic.send_frames", count = plan.frames.len()).into_owned()
        },
    )
    .row(
        t!("confirm.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("mouse_magnetic.row_side").into_owned(),
        side_name(plan.scope),
    )
    .row(left_label, plan.before.describe_side(Side::Left))
    .row(left_after, plan.after.describe_side(Side::Left));

    if plan.scope != Side::Left {
        view = view
            .row(
                t!("mouse_magnetic.before_right").into_owned(),
                plan.before.describe_side(Side::Right),
            )
            .row(
                t!("mouse_magnetic.after_right").into_owned(),
                plan.after.describe_side(Side::Right),
            );
    }
    view = view
        .row(
            t!("mouse_magnetic.row_frames").into_owned(),
            t!("mouse_magnetic.frames_row", count = plan.frames.len()).into_owned(),
        )
        .frame_caption(t!("mouse_magnetic.frame_caption").into_owned());
    for line in plan.frame_lines() {
        view = view.frame(line);
    }
    view.hint(t!("mouse_magnetic.hint").into_owned())
        .note(t!("mouse_magnetic.note_levels").into_owned())
        .warning(t!("mouse_magnetic.warning_unverified").into_owned())
        .dry_run(plan.dry_run)
        .dry_run_note(t!("mouse_magnetic.dry_run_note").into_owned())
}

// ---------------------------------------------------------------------------
// Calibração de topo/fundo e travel da tecla (ações explícitas)
// ---------------------------------------------------------------------------

/// As três ações que mexem no sensor.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MagCalAction {
    Top(u8),
    Bottom(u8),
    KeyTravel,
}

impl MagCalAction {
    pub fn label(self) -> String {
        match self {
            MagCalAction::Top(value) => t!("mouse_magnetic.cal_top", value = value).into_owned(),
            MagCalAction::Bottom(value) => {
                t!("mouse_magnetic.cal_bottom", value = value).into_owned()
            }
            MagCalAction::KeyTravel => t!("mouse_magnetic.cal_travel").into_owned(),
        }
    }

    pub fn opcode(self) -> u8 {
        match self {
            MagCalAction::Top(_) => 0x40,
            MagCalAction::Bottom(_) => 0x41,
            MagCalAction::KeyTravel => 0x46,
        }
    }

    pub fn frame(self) -> Result<[u8; REPORT_LEN], MagneticRefusal> {
        let frame = match self {
            MagCalAction::Top(value) => set_top_calibration(value),
            MagCalAction::Bottom(value) => set_bottom_calibration(value),
            MagCalAction::KeyTravel => set_key_travel(),
        };
        frame.map(frame_report).map_err(codec_refusal)
    }
}

/// Um plano de calibração: um frame, sem releitura (o 0xC0/0xC1 devolve ADC).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseCalibrationPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub action: MagCalAction,
    pub frame: [u8; REPORT_LEN],
    pub dry_run: bool,
}

impl MouseCalibrationPlan {
    pub fn confirm(self) -> ConfirmedMouseCalibration {
        Confirmed::new(self, ConfirmView::default())
    }

    pub fn frame_hex(&self) -> String {
        hex(&self.frame)
    }
}

pub type ConfirmedMouseCalibration = Confirmed<MouseCalibrationPlan>;

pub fn calibration_plan(
    reading: &MouseMagneticReading,
    action: MagCalAction,
    dry_run: bool,
) -> Result<MouseCalibrationPlan, MagneticRefusal> {
    Ok(MouseCalibrationPlan {
        vendor_id: reading.vendor_id,
        product_id: reading.product_id,
        model: reading.model.clone(),
        action,
        frame: action.frame()?,
        dry_run,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseCalibrationOutcome {
    pub sent: usize,
    pub frame_hex: String,
    pub dry_run: bool,
}

/// Envia a calibração; sem releitura porque não existe GET do byte enviado.
pub fn execute_calibration(
    io: &mut dyn MouseIo,
    accepted: &ConfirmedMouseCalibration,
) -> Result<MouseCalibrationOutcome, String> {
    let plan = accepted.plan();
    if plan.dry_run {
        return Ok(MouseCalibrationOutcome {
            sent: 0,
            frame_hex: plan.frame_hex(),
            dry_run: true,
        });
    }
    io.write(&plan.frame)?;
    Ok(MouseCalibrationOutcome {
        sent: 1,
        frame_hex: plan.frame_hex(),
        dry_run: false,
    })
}

/// O diálogo da calibração: um frame, o aviso de que mexe no sensor e o fato
/// de não haver releitura. Confirmação única — é o mecanismo que a GUI já tem.
pub fn confirm_view_calibration(plan: &MouseCalibrationPlan) -> ConfirmView {
    ConfirmView::new(
        format!("{} — {}", plan.model, plan.action.label()),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            t!("mouse_magnetic.send_calibration").into_owned()
        },
    )
    .row(
        t!("confirm.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("mouse_magnetic.row_action").into_owned(),
        plan.action.label(),
    )
    .row(
        t!("mouse_magnetic.row_opcode").into_owned(),
        format!("0x{:02x}", plan.action.opcode()),
    )
    .row(
        t!("mouse_magnetic.row_reread").into_owned(),
        t!("mouse_magnetic.no_reread").into_owned(),
    )
    .frame_caption(t!("mouse_magnetic.frame_caption_exact").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("mouse_magnetic.cal_hint").into_owned())
    .warning(t!("mouse_magnetic.cal_warning").into_owned())
    .note(t!("mouse_magnetic.cal_note").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("mouse_magnetic.cal_dry_run_note").into_owned())
}

// ---------------------------------------------------------------------------
// Estado da página e o cartão na aba Mouse
// ---------------------------------------------------------------------------

/// O cartão do eixo magnético dentro da aba Mouse.
#[derive(Default)]
pub(crate) struct MouseMagneticPage {
    pub(crate) reading: Option<MouseMagneticReading>,
    pub(crate) draft: Option<MouseMagneticDraft>,
    pub(crate) scope: Option<Side>,
    pub(crate) last: Option<(MouseMagneticPlan, MouseMagneticOutcome)>,
    pub(crate) calib_top: u8,
    pub(crate) calib_bottom: u8,
    pub(crate) last_cal: Option<(MagCalAction, MouseCalibrationOutcome)>,
    /// Motivo medido quando o `0x9F` não devolveu um mouse magnético.
    pub(crate) empty_reason: Option<String>,
}

impl MouseMagneticPage {
    pub(crate) fn scope(&self) -> Side {
        self.scope.unwrap_or(Side::Left)
    }

    pub(crate) fn clear(&mut self) {
        self.reading = None;
        self.draft = None;
        self.last = None;
        self.empty_reason = None;
    }
}

impl GuiApp {
    /// `Ler eixo magnético`: um `0x9F`, decodificado; eco e bloco zerado viram
    /// estado vazio honesto, nunca um valor.
    pub(crate) fn read_mouse_magnetic(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        if !board.is_mouse() {
            self.note(
                false,
                t!("mouse_magnetic.note_not_mouse_ch585").into_owned(),
            );
            return;
        }
        if self.is_demo() {
            self.pages.mouse_magnetic.clear();
            self.note(false, t!("mouse_magnetic.note_demo").into_owned());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let model = board.model.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::MouseMagnetic(session::read_mouse_magnetic(
                vid, pid, &model,
            )));
        });
        if let Err(error) = self.start(t!("mouse_magnetic.status_reading").into_owned(), rx) {
            self.note(false, error);
        }
    }

    /// Monta o plano do rascunho e abre o diálogo único.
    pub(crate) fn open_confirm_for_mouse_magnetic(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let page = &self.pages.mouse_magnetic;
        let Some(reading) = page.reading.clone() else {
            self.note(
                false,
                t!("mouse_magnetic.note_read_first_write").into_owned(),
            );
            return;
        };
        if !reading.valid_for(board.vendor_id, board.product_id) {
            self.note(false, t!("mouse_magnetic.note_stale_reading").into_owned());
            return;
        }
        let Some(draft) = page.draft else {
            self.note(false, t!("mouse_magnetic.note_no_draft").into_owned());
            return;
        };
        let dry_run = self.dry_run || self.is_demo();
        if let Err(refusal) = gates::gate_write(self.advanced, dry_run) {
            self.note(false, refusal.message_localized());
            return;
        }
        match build_plan(Some(&reading), &draft, page.scope(), dry_run) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::MouseMagnetic(plan.clone()),
                    confirm_view(&plan),
                ));
            }
            Err(refusal) => self.note(
                false,
                t!(
                    "mouse_magnetic.note_cannot_write",
                    error = refusal.to_string()
                )
                .into_owned(),
            ),
        }
    }

    pub(crate) fn execute_mouse_magnetic_write(&mut self, plan: MouseMagneticPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Mouse,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::MouseMagnetic, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = execute(&mut writeflow::NullIo, &accepted);
            self.pages.mouse_magnetic.last = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::MouseMagnetic,
                0,
                t!("mouse_magnetic.note_plan_built").into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result =
                session::write_mouse_magnetic(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::MouseMagneticWritten(result));
        });
        if let Err(error) = self.start(t!("mouse_magnetic.status_sending").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::MouseMagnetic,
                error,
            ));
        }
    }

    /// Abre o diálogo de topo/fundo/travel. Exige leitura magnética: a ação é
    /// do mesmo bloco e o plano registra a placa de onde veio.
    pub(crate) fn open_confirm_for_mouse_calibration(&mut self, action: MagCalAction) {
        let Some(board) = self.board() else {
            self.note(false, t!("common.no_board_selected").into_owned());
            return;
        };
        let Some(reading) = self.pages.mouse_magnetic.reading.clone() else {
            self.note(false, t!("mouse_magnetic.note_read_first_cal").into_owned());
            return;
        };
        if !reading.valid_for(board.vendor_id, board.product_id) {
            self.note(false, t!("mouse_magnetic.note_stale_cal").into_owned());
            return;
        }
        let dry_run = self.dry_run || self.is_demo();
        if let Err(refusal) = gates::gate_write(self.advanced, dry_run) {
            self.note(false, refusal.message_localized());
            return;
        }
        match calibration_plan(&reading, action, dry_run) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::MouseCalibration(plan.clone()),
                    confirm_view_calibration(&plan),
                ));
            }
            Err(refusal) => self.note(
                false,
                t!(
                    "mouse_magnetic.note_cal_refused",
                    error = refusal.to_string()
                )
                .into_owned(),
            ),
        }
    }

    pub(crate) fn execute_mouse_calibration_write(&mut self, plan: MouseCalibrationPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Calibration,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::MouseCalibration, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        let action = plan.action;
        if plan.dry_run {
            let outcome = execute_calibration(&mut writeflow::NullIo, &accepted).unwrap_or(
                MouseCalibrationOutcome {
                    sent: 0,
                    frame_hex: plan.frame_hex(),
                    dry_run: true,
                },
            );
            self.pages.mouse_magnetic.last_cal = Some((action, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::MouseCalibration,
                0,
                t!("mouse_magnetic.note_cal_built", action = action.label()).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = session::send_mouse_calibration(&accepted);
            let _ = tx.send(Msg::MouseCalibrationSent(result));
        });
        if let Err(error) = self.start(t!("mouse_magnetic.status_sending_cal").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::MouseCalibration,
                error,
            ));
        }
    }

    /// O cartão do eixo magnético, no fim da aba Mouse.
    pub(crate) fn mouse_magnetic_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(board) = self.board() else {
            return;
        };
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(
            RichText::new(t!("mouse_magnetic.card_title").into_owned())
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(if crate::debug::enabled() {
                "0x9F lê o bloco inteiro; 0x42..0x48 escrevem um nível por lado. \
                 Press 1..=10, release 0..=9 com release <= press-1, RT 1..=5, háptico 0..=5."
                    .to_string()
            } else {
                t!("mouse_magnetic.card_intro_clean").into_owned()
            })
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );
        ui.label(
            RichText::new(crate::mouse_guide::top_dead_zone_absent(
                crate::debug::enabled(),
            ))
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );
        let mut read_clicked = false;
        ui.horizontal_wrapped(|ui| {
            let can_read = !self.is_demo() && self.job.is_none();
            if widgets::primary_button_enabled(
                ui,
                &theme,
                can_read,
                &t!("mouse_magnetic.read_button").into_owned(),
                &if self.is_demo() {
                    t!("mouse_magnetic.read_hover_demo").into_owned()
                } else {
                    t!("mouse_magnetic.read_hover_frame").into_owned()
                },
            )
            .clicked()
            {
                read_clicked = true;
            }
            match &self.pages.mouse_magnetic.reading {
                Some(reading) if reading.fixture => {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("device.local_example").into_owned(),
                        PillTone::Warn,
                    );
                }
                Some(_) => {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("common.read_from_board").into_owned(),
                        PillTone::Ok,
                    );
                }
                None if self.pages.mouse_magnetic.empty_reason.is_some() => {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("mouse_magnetic.pill_no_axis").into_owned(),
                        PillTone::Muted,
                    );
                }
                None => {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("common.not_read").into_owned(),
                        PillTone::Muted,
                    );
                }
            }
            if !self.advanced {
                widgets::pill(
                    ui,
                    &theme,
                    &t!("mouse_magnetic.pill_advanced_off").into_owned(),
                    PillTone::Muted,
                );
            }
        });
        if read_clicked {
            self.read_mouse_magnetic();
            return;
        }

        let Some(reading) = self.pages.mouse_magnetic.reading.clone() else {
            let reason = self
                .pages
                .mouse_magnetic
                .empty_reason
                .clone()
                .unwrap_or_else(|| t!("mouse_magnetic.empty_reason").into_owned());
            ui.add_space(4.0);
            ui.label(
                RichText::new(reason)
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            self.calibration_card(ui, &None);
            return;
        };
        if !reading.valid_for(board.vendor_id, board.product_id) {
            self.pages.mouse_magnetic.clear();
            self.note(
                false,
                t!("mouse_magnetic.note_reading_discarded").into_owned(),
            );
            return;
        }
        let Some(mut draft) = self.pages.mouse_magnetic.draft else {
            self.pages.mouse_magnetic.draft = Some(reading.draft());
            return;
        };
        let mut scope = self.pages.mouse_magnetic.scope();
        let mut errors: Vec<String> = Vec::new();
        let mut want_plan = false;
        let mut discard = false;

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("mouse_magnetic.row_side").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            for (candidate, text) in [
                (Side::Left, t!("mouse.part.left").into_owned()),
                (Side::Right, t!("mouse.part.right").into_owned()),
                (Side::Both, t!("mouse_magnetic.scope_both").into_owned()),
            ] {
                if ui.selectable_label(scope == candidate, text).clicked() {
                    scope = candidate;
                }
            }
        });

        let levels = draft.side(scope).unwrap_or(draft.left);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(LevelField::Press.label())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut press = levels.press;
            if ui
                .add(egui::Slider::new(&mut press, PRESS_LEVEL_MIN..=PRESS_LEVEL_MAX).step_by(1.0))
                .changed()
            {
                if let Err(refusal) = draft.set_level(scope, LevelField::Press, press) {
                    errors.push(refusal.to_string());
                }
            }
            ui.label(
                RichText::new(LevelField::Release.label())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut release = levels.release;
            if ui
                .add(
                    egui::Slider::new(&mut release, RELEASE_LEVEL_MIN..=RELEASE_LEVEL_MAX)
                        .step_by(1.0),
                )
                .changed()
            {
                if let Err(refusal) = draft.set_level(scope, LevelField::Release, release) {
                    errors.push(refusal.to_string());
                }
            }
            ui.label(
                RichText::new(LevelField::Rt.label())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut rt = levels.rt;
            if ui
                .add(egui::Slider::new(&mut rt, RT_LEVEL_MIN..=RT_LEVEL_MAX).step_by(1.0))
                .changed()
            {
                if let Err(refusal) = draft.set_level(scope, LevelField::Rt, rt) {
                    errors.push(refusal.to_string());
                }
            }
            // Alta/Média/Baixa como atalho para os mesmos níveis 1..=5.
            if let Some(picked) = qualitative::buttons(ui, &qualitative::rt_level_scale(), rt) {
                if let Err(refusal) = draft.set_level(scope, LevelField::Rt, picked) {
                    errors.push(refusal.to_string());
                }
            }
            ui.label(
                RichText::new(LevelField::Haptic.label())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut haptic = levels.haptic;
            if ui
                .add(
                    egui::Slider::new(&mut haptic, HAPTIC_LEVEL_MIN..=HAPTIC_LEVEL_MAX)
                        .step_by(1.0),
                )
                .changed()
            {
                if let Err(refusal) = draft.set_level(scope, LevelField::Haptic, haptic) {
                    errors.push(refusal.to_string());
                }
            }
            if let Some(picked) = qualitative::buttons(ui, &qualitative::haptic_scale(), haptic) {
                if let Err(refusal) = draft.set_level(scope, LevelField::Haptic, picked) {
                    errors.push(refusal.to_string());
                }
            }
            let mut rt_enabled = levels.rt_enabled;
            if ui
                .checkbox(&mut rt_enabled, t!("mouse_magnetic.rt_on").into_owned())
                .changed()
            {
                draft.set_rt_enabled(scope, rt_enabled);
            }
            qualitative::note(ui, &theme);
        });

        ui.label(
            RichText::new(
                t!(
                    "mouse_magnetic.read_line",
                    side = side_name(scope),
                    levels = reading.draft().describe_side(scope)
                )
                .into_owned(),
            )
            .size(theme.type_scale.micro)
            .color(p.text_faint),
        );

        let dirty = draft != reading.draft();
        ui.horizontal_wrapped(|ui| {
            if dirty {
                ui.label(
                    RichText::new(t!("mouse_magnetic.draft_differs").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.accent_text)
                        .strong(),
                );
                if ui.button(t!("common.discard").into_owned()).clicked() {
                    discard = true;
                }
            } else {
                ui.label(
                    RichText::new(t!("mouse_magnetic.draft_same").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let reason = if !dirty {
                    t!("mouse_magnetic.reason_edit_first").into_owned()
                } else if self.job.is_some() {
                    t!("mouse_magnetic.reason_wait").into_owned()
                } else {
                    String::new()
                };
                if widgets::primary_button_enabled(
                    ui,
                    &theme,
                    reason.is_empty(),
                    &t!("mouse_magnetic.review_button").into_owned(),
                    &reason,
                )
                .clicked()
                {
                    want_plan = true;
                }
            });
        });

        self.pages.mouse_magnetic.draft = Some(draft);
        self.pages.mouse_magnetic.scope = Some(scope);
        for error in errors {
            self.note(false, error);
        }
        if discard {
            self.pages.mouse_magnetic.draft = Some(reading.draft());
            self.note(true, t!("mouse_magnetic.note_discarded").into_owned());
        }
        if want_plan {
            self.open_confirm_for_mouse_magnetic();
        }

        self.calibration_card(ui, &Some(reading));
        self.magnetic_outcome_card(ui);
    }
    /// Topo/fundo/travel como ações explícitas. O cartão só existe quando há
    /// leitura do bloco: são comandos do mesmo sensor.
    fn calibration_card(&mut self, ui: &mut egui::Ui, reading: &Option<MouseMagneticReading>) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(reading) = reading.as_ref() else {
            ui.add_space(6.0);
            ui.label(
                RichText::new(t!("mouse_magnetic.cal_unavailable").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
            return;
        };
        ui.add_space(8.0);
        ui.label(
            RichText::new(t!("mouse_magnetic.cal_title").into_owned())
                .small()
                .strong()
                .color(p.text),
        );
        ui.label(
            RichText::new(t!("mouse_magnetic.cal_card_warning").into_owned())
                .size(theme.type_scale.micro)
                .color(p.warn),
        );
        let enabled = !self.is_demo()
            && self.job.is_none()
            && reading.valid_for(
                self.board().map(|b| b.vendor_id).unwrap_or(0),
                self.board().map(|b| b.product_id).unwrap_or(0),
            );
        let mut action: Option<MagCalAction> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t!("mouse_magnetic.cal_top_label").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut top = self.pages.mouse_magnetic.calib_top;
            if ui
                .add(egui::DragValue::new(&mut top).range(0..=255))
                .changed()
            {
                self.pages.mouse_magnetic.calib_top = top;
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(t!("mouse_magnetic.cal_top_button").into_owned()),
                )
                .on_disabled_hover_text(t!("mouse_magnetic.cal_disabled_hover").into_owned())
                .clicked()
            {
                action = Some(MagCalAction::Top(self.pages.mouse_magnetic.calib_top));
            }
            ui.label(
                RichText::new(t!("mouse_magnetic.cal_bottom_label").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let mut bottom = self.pages.mouse_magnetic.calib_bottom;
            if ui
                .add(egui::DragValue::new(&mut bottom).range(0..=255))
                .changed()
            {
                self.pages.mouse_magnetic.calib_bottom = bottom;
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(t!("mouse_magnetic.cal_bottom_button").into_owned()),
                )
                .clicked()
            {
                action = Some(MagCalAction::Bottom(self.pages.mouse_magnetic.calib_bottom));
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(t!("mouse_magnetic.cal_travel_button").into_owned()),
                )
                .clicked()
            {
                action = Some(MagCalAction::KeyTravel);
            }
        });
        if let Some((action, outcome)) = &self.pages.mouse_magnetic.last_cal {
            let text = if outcome.dry_run {
                t!(
                    "mouse_magnetic.cal_outcome_dry",
                    action = action.label(),
                    frame = outcome.frame_hex
                )
                .into_owned()
            } else {
                t!(
                    "mouse_magnetic.cal_outcome_sent",
                    action = action.label(),
                    frame = outcome.frame_hex
                )
                .into_owned()
            };
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.micro)
                    .color(if outcome.dry_run {
                        p.accent_text
                    } else {
                        p.text_muted
                    }),
            );
        }
        if let Some(action) = action {
            self.open_confirm_for_mouse_calibration(action);
        }
    }

    fn magnetic_outcome_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some((plan, outcome)) = &self.pages.mouse_magnetic.last else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            RichText::new(
                t!(
                    "mouse_magnetic.outcome_title",
                    count = plan.frames.len(),
                    side = side_name(plan.scope)
                )
                .into_owned(),
            )
            .small()
            .color(p.text_muted),
        );
        match &outcome.verdict {
            Verdict::Simulated => {
                ui.label(
                    RichText::new(t!("mouse_magnetic.outcome_simulated").into_owned())
                        .color(p.accent_text),
                );
                for line in plan.frame_lines() {
                    ui.label(RichText::new(line).monospace().small());
                }
            }
            Verdict::Landed => {
                ui.label(
                    RichText::new(t!("mouse_magnetic.outcome_landed").into_owned()).color(p.ok),
                );
            }
            Verdict::Mismatch(mismatch) => {
                ui.label(
                    RichText::new(t!("mouse_magnetic.outcome_mismatch").into_owned())
                        .strong()
                        .color(p.danger),
                );
                ui.label(
                    RichText::new(
                        t!(
                            "mouse_magnetic.mismatch_line",
                            expected = mismatch.expected,
                            got = mismatch.got
                        )
                        .into_owned(),
                    )
                    .monospace()
                    .small(),
                );
            }
            Verdict::Failed(error) => {
                ui.label(
                    RichText::new(t!("common.failed", error = error.to_string()).into_owned())
                        .color(p.danger),
                );
            }
            Verdict::Canceled => {
                ui.label(
                    RichText::new(t!("common.canceled_nothing_confirmed").into_owned())
                        .color(p.text_muted),
                );
            }
        }
    }
}

/// A calibração antes de qualquer leitura: um cartão honesto, sem botão ativo.
#[cfg(test)]
mod tests {
    use super::*;

    fn reading_with(press_left: u8, release_left: u8) -> MouseMagneticReading {
        let params = MagneticParams {
            haptic_left: 1,
            haptic_right: 2,
            level_auto_report: true,
            release_left,
            release_right: 1,
            press_left,
            press_right: 4,
            rt_enabled_left: false,
            rt_enabled_right: true,
            rt_interval_left: 2,
            rt_interval_right: 3,
        }
        .normalized();
        MouseMagneticReading {
            vendor_id: 0x3151,
            product_id: 0x5047,
            model: "EPOMAKER teste".to_string(),
            params,
            fixture: false,
        }
    }

    fn draft_of(reading: &MouseMagneticReading) -> MouseMagneticDraft {
        reading.draft()
    }

    #[test]
    fn level_edges_follow_the_vendor_sliders() {
        let mut draft = MouseMagneticDraft::default();
        for (field, min, max) in [
            (LevelField::Press, 1u8, 10u8),
            (LevelField::Release, 0, 9),
            (LevelField::Rt, 1, 5),
            (LevelField::Haptic, 0, 5),
        ] {
            assert_eq!(field.range(), (min, max), "{}", field.label());
        }

        // press 1 e 10 aceitos; 0 e 11 recusados. Começa com release 0 para o
        // par não confundir a borda do press.
        assert!(draft.set_level(Side::Left, LevelField::Release, 0).is_ok());
        assert!(draft.set_level(Side::Left, LevelField::Press, 1).is_ok());
        assert!(draft.set_level(Side::Left, LevelField::Press, 10).is_ok());
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Press, 0),
            Err(MagneticRefusal::LevelOutOfRange {
                min: 1,
                max: 10,
                ..
            })
        ));
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Press, 11),
            Err(MagneticRefusal::LevelOutOfRange { min: 1, .. })
        ));

        // release 0 e 9 aceitos; 10 recusado (com press 10 o par cabe).
        assert!(draft.set_level(Side::Left, LevelField::Release, 0).is_ok());
        assert!(draft.set_level(Side::Left, LevelField::Release, 9).is_ok());
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Release, 10),
            Err(MagneticRefusal::LevelOutOfRange { min: 0, max: 9, .. })
        ));

        // RT 1..=5 e háptico 0..=5.
        assert!(draft.set_level(Side::Left, LevelField::Rt, 1).is_ok());
        assert!(draft.set_level(Side::Left, LevelField::Rt, 5).is_ok());
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Rt, 0),
            Err(MagneticRefusal::LevelOutOfRange { min: 1, max: 5, .. })
        ));
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Rt, 6),
            Err(MagneticRefusal::LevelOutOfRange { .. })
        ));
        assert!(draft.set_level(Side::Left, LevelField::Haptic, 0).is_ok());
        assert!(draft.set_level(Side::Left, LevelField::Haptic, 5).is_ok());
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Haptic, 6),
            Err(MagneticRefusal::LevelOutOfRange { min: 0, max: 5, .. })
        ));
    }

    #[test]
    fn release_equal_to_press_is_refused_with_a_clear_reason() {
        let mut draft = MouseMagneticDraft::default(); // press 3, release 1
        let refusal = draft
            .set_level(Side::Left, LevelField::Release, 3)
            .expect_err("release == press");
        assert_eq!(
            refusal,
            MagneticRefusal::TravelPair {
                side: Side::Left,
                press: 3,
                release: 3,
            }
        );
        assert!(refusal.to_string().contains("press-1"));
        // release == press-1 é o limite aceito.
        assert!(draft.set_level(Side::Left, LevelField::Release, 2).is_ok());
        // dimunuir o press abaixo do release atual também recusa.
        assert!(matches!(
            draft.set_level(Side::Left, LevelField::Press, 2),
            Err(MagneticRefusal::TravelPair { .. })
        ));
    }

    #[test]
    fn side_both_is_refused_where_a_single_side_is_required() {
        let reading = reading_with(5, 2);
        let params = reading.params;
        assert_eq!(
            SideLevels::from_params(&params, Side::Both),
            Err(MagneticRefusal::SideNotSingle { side: Side::Both })
        );
        let draft = draft_of(&reading);
        assert_eq!(
            draft.side(Side::Both),
            Err(MagneticRefusal::SideNotSingle { side: Side::Both })
        );
    }

    #[test]
    fn plan_without_a_reading_is_refused() {
        let draft = MouseMagneticDraft::default();
        assert_eq!(
            build_plan(None, &draft, Side::Left, true),
            Err(MagneticRefusal::NoReading)
        );
    }

    #[test]
    fn plan_refuses_an_invalid_pair_even_if_the_draft_was_built_by_hand() {
        let reading = reading_with(3, 1);
        let mut draft = draft_of(&reading);
        draft.left.release = 3; // mesma coisa que press
        assert_eq!(
            build_plan(Some(&reading), &draft, Side::Left, true),
            Err(MagneticRefusal::TravelPair {
                side: Side::Left,
                press: 3,
                release: 3,
            })
        );
    }

    #[test]
    fn plan_emits_only_the_changed_field_in_vendor_order() {
        let reading = reading_with(5, 2);
        let mut draft = draft_of(&reading);
        draft
            .set_level(Side::Right, LevelField::Press, 7)
            .expect("press 7");
        draft
            .set_level(Side::Right, LevelField::Release, 3)
            .expect("release 3");
        let plan = build_plan(Some(&reading), &draft, Side::Right, true).expect("plano");
        assert_eq!(plan.frames.len(), 2);
        // vendor: release (0x42) antes de press (0x43), só o lado direito.
        assert_eq!(plan.frames[0].opcode, 0x42);
        assert_eq!(&plan.frames[0].frame[..5], &[0x42, 0, 0, 1, 3]);
        assert_eq!(plan.frames[1].opcode, 0x43);
        assert_eq!(&plan.frames[1].frame[..5], &[0x43, 0, 0, 1, 7]);
        assert!(plan.dry_run);
    }

    #[test]
    fn plan_without_changes_is_refused() {
        let reading = reading_with(5, 2);
        let draft = draft_of(&reading);
        assert_eq!(
            build_plan(Some(&reading), &draft, Side::Left, true),
            Err(MagneticRefusal::NothingChanged)
        );
    }

    #[test]
    fn rt_and_haptic_changes_use_their_own_opcodes() {
        let reading = reading_with(5, 2);
        let mut draft = draft_of(&reading);
        draft
            .set_level(Side::Left, LevelField::Rt, 4)
            .expect("rt 4");
        draft
            .set_level(Side::Left, LevelField::Haptic, 5)
            .expect("háptico 5");
        draft.set_rt_enabled(Side::Left, true);
        let plan = build_plan(Some(&reading), &draft, Side::Left, true).expect("plano");
        let opcodes: Vec<u8> = plan.frames.iter().map(|entry| entry.opcode).collect();
        assert_eq!(opcodes, vec![0x44, 0x45, 0x48]);
    }

    #[test]
    fn an_all_zero_block_is_not_a_magnetic_mouse() {
        // Cru, como vem do fio: o `normalized` elevaria press 0 para 1 e
        // esconderia a placa sem bloco. A checagem é antes do clamp.
        let params = MagneticParams {
            haptic_left: 0,
            haptic_right: 0,
            level_auto_report: false,
            release_left: 0,
            release_right: 0,
            press_left: 0,
            press_right: 0,
            rt_enabled_left: false,
            rt_enabled_right: false,
            rt_interval_left: 0,
            rt_interval_right: 0,
        };
        assert!(!MouseMagneticReading::is_magnetic(&params));
        assert!(MouseMagneticReading::is_magnetic(
            &reading_with(3, 1).params
        ));
    }

    #[test]
    fn a_plan_reads_back_the_five_levels_of_its_scope() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let reading = reading_with(5, 2);
        let mut draft = draft_of(&reading);
        draft
            .set_level(Side::Left, LevelField::Press, 6)
            .expect("press 6");
        let plan = build_plan(Some(&reading), &draft, Side::Left, true).expect("plano");
        let got = plan.after;
        assert_eq!(compare_plan(&plan, &got), None);
        let mut wrong = got;
        wrong.left.press = 5;
        let difference = compare_plan(&plan, &wrong).expect("diferença");
        assert!(difference.contains("esperado 6, lido 5"));
    }

    /// Um canal que devolve o próprio pedido (eco) ou um `0x9F` cru.
    struct ReplyIo {
        reply: [u8; REPORT_LEN],
    }

    impl MouseIo for ReplyIo {
        fn read(&mut self, _request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
            Ok(self.reply)
        }
        fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn an_echoing_0x9f_is_refused_not_decoded() {
        let request = get_magnetic_params().expect("0x9F").into_report();
        let mut io = ReplyIo { reply: request };
        assert_eq!(read_params(&mut io), Err(MagneticRefusal::Echo));
    }

    #[test]
    fn calibration_frame_carries_the_raw_byte_and_no_argument() {
        let top = MagCalAction::Top(200).frame().expect("0x40");
        assert_eq!(top[0], 0x40);
        assert_eq!(top[1], 200);
        let travel = MagCalAction::KeyTravel.frame().expect("0x46");
        assert_eq!(travel[0], 0x46);
        assert_eq!(&travel[1..8], &[0, 0, 0, 0, 0, 0, travel[7]]);
        assert_eq!(MagCalAction::Bottom(7).opcode(), 0x41);
    }
}
