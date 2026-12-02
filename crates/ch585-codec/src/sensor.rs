//! Sensor do mouse: lift-off, correção de linha, ripple, motion sync,
//! 20K FPS (o "Kill Mode" do EM5 PRO) e angle tune.
//!
//! ## Onde o handler está
//!
//! A `docs/FEATURE-MATRIX.md` dizia que o handler destes comandos vivia num
//! chunk da `MousePerformanceView` que não tinha sido localizado. Ele está no
//! próprio `bundle.pretty.js`, em duas camadas:
//!
//! * o *store* da tela, que despacha por nome
//!   (`mouseSetMotionSync` → `getMousePerformanceProtocol`,
//!   `:22682-22764`; a tela em si em `:150410-150570`);
//! * o objeto de protocolo do sensor, que monta o frame:
//!   `UA` (v1 "容园", `:76151-76230`) com opcodes literais 17/20/21/24 e
//!   leituras 145/148/149/152, e `LA` (v2 "real", `:75818-75870`) com
//!   `Gk`/`Kk`. As duas camadas produzem **o mesmo frame**, porque `Gk`/`Kk`
//!   têm exatamente esses números (`:73819`, `:73822`).
//!
//! ## O frame
//!
//! Uma escrita é `sendBool`/`set`: `[opcode, valor]` com checksum em `[7]`
//! (`Fk`, `:73658-73666`; `sendBool`, `:75843-75856`). Uma leitura é
//! `[opcode]`; a resposta traz o eco em `[0]` e o valor em `[1]`
//! (`query`/`queryBool`, `:75831-75870`, `:76155-76170`).
//!
//! | comando | SET | GET | valor | prova |
//! |---|---|---|---|---|
//! | lift-off | 17 (`0x11`) | 145 (`0x91`) | índice em `liftCutoffLevels` | `set(17, e)` com `[0,1,2]`, `:76178-76184` |
//! | correção de linha | 18 (`0x12`) | 146 (`0x92`) | 1/0 | `setLineCorrection`, `:75831-75835` |
//! | ripple control | 19 (`0x13`) | 147 (`0x93`) | 1/0 | `setRippleControl`, `:75837-75841` |
//! | motion sync | 20 (`0x14`) | 148 (`0x94`) | 1/0 | `set(20, e?1:0)`, `:76185-76190` |
//! | 20K FPS / Kill Mode | 21 (`0x15`) | 149 (`0x95`) | 1/0 | `set(21, e?1:0)`, `:76191-76196` |
//! | angle tune | 24 (`0x18`) | 152 (`0x98`) | byte assinado, ±90 | `set(24, e)`, `:76197-76223` |
//!
//! ## O lift-off é um índice, não milímetros
//!
//! `setLiftCutoff` aceita só `0`, `1` ou `2` (`:76182`), e `fC` monta as opções
//! a partir do sensor: `liftCutoffLevels.map((mm, value) => ({mm, value}))`
//! (`:48784-48790`). Ou seja o byte é a **posição** na tabela do sensor —
//! PAW3395 `[1, 2]` mm (`:48654`), PAW3399 `[1, 2, 3]` (`:48670`), PAW3950
//! `[0.7, 1, 2]` (`:48686`), PAW3311 e S205 `null` (sem LOD, `:48638`,
//! `:48702`). Um encoder que exigisse 1..=3 recusaria o nível de 0,7 mm e
//! escreveria o índice errado; [`SensorProfile::lift_cutoff_mm`] devolve o mm
//! do índice e [`set_lift_cutoff`] recusa índice fora da tabela.
//!
//! ## O que esta família **não** tem
//!
//! * **Modo do sensor (LP/HP)**: não existe `SET_SENSOR_MODE` em `Gk`/`Kk`
//!   (`:73819-73822`) nem `setSensorMode` em `IA`/`LA`/`UA`
//!   (`:75690-76230`). Só o Nex (16 bytes) o implementa. [`set_sensor_mode`]
//!   recusa com [`Error::Unsupported`].
//! * **Kill Mode como comando próprio**: no EM5 PRO ele é o *rótulo* do 20K FPS
//!   (`performancePresentation.fps20K.labelKey = mouse.em5Pro.killMode`,
//!   `:73750-73757`), não um opcode novo; [`set_kill_mode`] é o mesmo frame de
//!   [`set_fps_20000`].
//! * **Pointer Sensitivity**: a camada v2-real devolve erro
//!   `Sensitivity not supported on Click v2 protocol` (`:75660-75668`) — é
//!   velocidade de cursor do sistema operacional, não um byte do mouse.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::opcodes::Opcode;

/// Níveis de lift-off de um sensor, em mm, na ordem do índice do fio.
///
/// `liftCutoffLevels` de `nC` (`re/vendor/bundle.pretty.js:48630-48710`).
pub type LiftLevels = &'static [f32];

/// Capacidades do sensor, como o vendor as declara em `nC`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorProfile {
    /// Nome do sensor (`PAW3395`, …).
    pub name: &'static str,
    /// Níveis de lift-off em mm; vazio = sensor sem LOD configurável
    /// (`liftCutoffLevels: null`).
    pub lift_levels: LiftLevels,
    /// `lineCorrection`.
    pub line_correction: bool,
    /// `rippleControl`.
    pub ripple_control: bool,
    /// `motionSync`.
    pub motion_sync: bool,
    /// `fps20000`.
    pub fps_20000: bool,
    /// `angleTune`.
    pub angle_tune: bool,
}

impl SensorProfile {
    /// PAW3395: LOD `[1, 2]`, tudo ligado (`:48642-48659`).
    pub const PAW3395: SensorProfile = SensorProfile {
        name: "PAW3395",
        lift_levels: &[1.0, 2.0],
        line_correction: true,
        ripple_control: true,
        motion_sync: true,
        fps_20000: true,
        angle_tune: true,
    };

    /// PAW3399: LOD `[1, 2, 3]`, sem 20K FPS (`:48660-48677`).
    pub const PAW3399: SensorProfile = SensorProfile {
        name: "PAW3399",
        lift_levels: &[1.0, 2.0, 3.0],
        line_correction: true,
        ripple_control: true,
        motion_sync: true,
        fps_20000: false,
        angle_tune: true,
    };

    /// PAW3950: LOD `[0.7, 1, 2]` (`:48678-48695`).
    pub const PAW3950: SensorProfile = SensorProfile {
        name: "PAW3950",
        lift_levels: &[0.7, 1.0, 2.0],
        line_correction: true,
        ripple_control: true,
        motion_sync: true,
        fps_20000: true,
        angle_tune: true,
    };

    /// PAW3311: sem LOD, sem motion sync, sem 20K, sem angle tune
    /// (`:48630-48641`).
    pub const PAW3311: SensorProfile = SensorProfile {
        name: "PAW3311",
        lift_levels: &[],
        line_correction: true,
        ripple_control: true,
        motion_sync: false,
        fps_20000: false,
        angle_tune: false,
    };

    /// S205: só DPI (`:48696-48709`).
    pub const S205: SensorProfile = SensorProfile {
        name: "S205",
        lift_levels: &[],
        line_correction: false,
        ripple_control: false,
        motion_sync: false,
        fps_20000: false,
        angle_tune: false,
    };

    /// Perfil que os vetores usam: é o sensor declarado para o Nex Pro
    /// (`sensorType: 'PAW3395'`, `:77453`) e o único com todas as capacidades.
    pub const DEFAULT: SensorProfile = SensorProfile::PAW3395;

    /// mm do índice de lift-off, ou `None` quando o sensor não tem LOD.
    pub fn lift_cutoff_mm(&self, index: u8) -> Option<f32> {
        self.lift_levels.get(index as usize).copied()
    }

    /// Índice que grava um nível em mm, se ele existir na tabela.
    pub fn lift_cutoff_index(&self, mm: f32) -> Option<u8> {
        self.lift_levels
            .iter()
            .position(|level| (*level - mm).abs() < f32::EPSILON)
            .map(|i| i as u8)
    }
}

fn check(
    profile: Option<&SensorProfile>,
    supported: bool,
    command: &'static str,
) -> Result<(), Error> {
    match profile {
        Some(p) if !supported => Err(Error::Unsupported(command_for(p, command))),
        _ => Ok(()),
    }
}

/// Mensagem de recusa por sensor: o vendor declara a capacidade em `nC` e a UI
/// esconde o controle quando ela é `false` (`supportMotionSync` etc.,
/// `:150520-150545`).
fn command_for(profile: &SensorProfile, command: &'static str) -> &'static str {
    match (profile.name, command) {
        ("PAW3311", "motion sync") => {
            "PAW3311 declara motionSync: false em nC (re/vendor/bundle.pretty.js:48640)"
        }
        ("PAW3311", "20K FPS") => {
            "PAW3311 declara fps20000: false em nC (re/vendor/bundle.pretty.js:48641)"
        }
        ("PAW3311", "angle tune") => {
            "PAW3311 declara angleTune: false em nC (re/vendor/bundle.pretty.js:48642)"
        }
        ("PAW3399", "20K FPS") => {
            "PAW3399 declara fps20000: false em nC (re/vendor/bundle.pretty.js:48672)"
        }
        ("S205", "line correction") => {
            "S205 declara lineCorrection: false em nC (re/vendor/bundle.pretty.js:48700)"
        }
        ("S205", "ripple control") => {
            "S205 declara rippleControl: false em nC (re/vendor/bundle.pretty.js:48701)"
        }
        ("S205", _) => "S205 só expõe DPI em nC (re/vendor/bundle.pretty.js:48696-48709)",
        (_, _) => "o sensor deste modelo não declara esta capacidade em nC",
    }
}

fn byte_command(op: Opcode, value: u8) -> Result<Frame, Error> {
    Frame::command(op, &[value])
}

fn bool_command(op: Opcode, enabled: bool) -> Result<Frame, Error> {
    byte_command(op, u8::from(enabled))
}

/// `SET_LIFT_CUTOFF`: `[0x11, índice]`.
///
/// O índice é a posição em `liftCutoffLevels` do sensor — 0..=2 no máximo
/// (`[0,1,2].includes(e)`, `:76170`). Sensor sem LOD
/// (`liftCutoffLevels: null`) recusa qualquer índice.
pub fn set_lift_cutoff(profile: &SensorProfile, index: u8) -> Result<Frame, Error> {
    if profile.lift_levels.is_empty() {
        return Err(Error::Unsupported(command_for(profile, "lift-off")));
    }
    if profile.lift_cutoff_mm(index).is_none() {
        return Err(Error::ValueOutOfRange {
            field: "lift-off",
            value: index as i32,
            min: 0,
            max: profile.lift_levels.len() as i32 - 1,
        });
    }
    byte_command(Opcode::SetLiftCutoff, index)
}

/// `SET_LINE_CORRECTION`: `[0x12, 1|0]`.
pub fn set_line_correction(profile: Option<&SensorProfile>, enabled: bool) -> Result<Frame, Error> {
    if let Some(p) = profile {
        check(Some(p), p.line_correction, "line correction")?;
    }
    bool_command(Opcode::SetLineCorrection, enabled)
}

/// `SET_RIPPLE_CONTROL`: `[0x13, 1|0]`.
pub fn set_ripple_control(profile: Option<&SensorProfile>, enabled: bool) -> Result<Frame, Error> {
    if let Some(p) = profile {
        check(Some(p), p.ripple_control, "ripple control")?;
    }
    bool_command(Opcode::SetRippleControl, enabled)
}

/// `SET_MOTION_SYNC`: `[0x14, 1|0]`.
pub fn set_motion_sync(profile: Option<&SensorProfile>, enabled: bool) -> Result<Frame, Error> {
    if let Some(p) = profile {
        check(Some(p), p.motion_sync, "motion sync")?;
    }
    bool_command(Opcode::SetMotionSync, enabled)
}

/// `SET_FPS_20000`: `[0x15, 1|0]`.
pub fn set_fps_20000(profile: Option<&SensorProfile>, enabled: bool) -> Result<Frame, Error> {
    if let Some(p) = profile {
        check(Some(p), p.fps_20000, "20K FPS")?;
    }
    bool_command(Opcode::SetFps20000, enabled)
}

/// "Kill Mode" do EM5 PRO: **o mesmo** `SET_FPS_20000`.
///
/// O modelo EM5 PRO só troca o rótulo do 20K FPS para `mouse.em5Pro.killMode`
/// (`re/vendor/bundle.pretty.js:73750-73757`); não há segundo comando. Manter a
/// função separada é o que impede um opcode inventado de "kill mode".
pub fn set_kill_mode(enabled: bool) -> Result<Frame, Error> {
    set_fps_20000(None, enabled)
}

/// `SET_ANGLE_TUNE`: `[0x18, byte em complemento de dois]`.
///
/// O vendor converte para assinado antes de validar e recusa `|ângulo| > 90`
/// (`:76215-76223`). A faixa mostrada na UI é `angleTuneRange` do modelo
/// (−90..=90 no EM5 PRO, `:73761-73764`).
pub fn set_angle_tune(angle: i8) -> Result<Frame, Error> {
    let value = i32::from(angle);
    if !(-90..=90).contains(&value) {
        return Err(Error::ValueOutOfRange {
            field: "angle tune",
            value,
            min: -90,
            max: 90,
        });
    }
    byte_command(Opcode::SetAngleTune, angle as u8)
}

/// Pedido de leitura de um campo do sensor: `[opcode]`.
pub fn query(op: Opcode) -> Result<Frame, Error> {
    match op {
        Opcode::GetLiftCutoff
        | Opcode::GetLineCorrection
        | Opcode::GetRippleControl
        | Opcode::GetMotionSync
        | Opcode::GetFps20000
        | Opcode::GetAngleTune => Frame::command(op, &[]),
        _ => Err(Error::Unsupported(
            "o opcode não é leitura de sensor nesta família",
        )),
    }
}

/// Byte 1 da resposta, com o eco exigido.
fn value_byte(op: Opcode, report: &Report) -> Result<u8, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode(op)?;
    Ok(report[1])
}

/// Índice de lift-off lido (`query(145, 'level')`, `:76175-76177`).
pub fn parse_lift_cutoff(report: &Report) -> Result<u8, Error> {
    value_byte(Opcode::GetLiftCutoff, report)
}

/// Booleano de qualquer um dos campos 1/0 (`queryBool`, `:75862-75870`).
pub fn parse_bool(op: Opcode, report: &Report) -> Result<bool, Error> {
    value_byte(op, report).map(|b| b != 0)
}

/// Ângulo em graus, complemento de dois (`t > 127 ? t - 256 : t`, `:76200`).
pub fn parse_angle(report: &Report) -> Result<i8, Error> {
    value_byte(Opcode::GetAngleTune, report).map(|b| b as i8)
}

/// Modo do sensor: **não existe** nesta família.
///
/// Não há `SET_SENSOR_MODE` em `Gk` (`:73819`) nem em `Kk` (`:73822`), e
/// `IA`/`LA`/`UA` não definem `setSensorMode` (`:75690-76230`). Quem o
/// implementa é o Nex de 16 bytes, com o registrador `QA.SensorMode = 185`
/// (`:78486-78500`).
pub fn set_sensor_mode(_mode: u8) -> Result<Frame, Error> {
    Err(Error::Unsupported(
        "SET_SENSOR_MODE não existe na tabela Gk/Kk do CH585: o modo LP/HP só é gravado no Nex de 16 bytes (QA.SensorMode = 185)",
    ))
}

/// Sensibilidade do ponteiro: **não é comando de dispositivo**.
///
/// A camada v2-real devolve `Sensitivity not supported on Click v2 protocol`
/// (`re/vendor/bundle.pretty.js:75660-75668`); a UI mostra o controle como
/// velocidade de cursor do sistema, não como byte do mouse.
pub fn set_sensitivity(_x: u8, _y: u8) -> Result<Frame, Error> {
    Err(Error::Unsupported(
        "Pointer Sensitivity é velocidade de cursor do SO: a camada v2-real do vendor devolve 'Sensitivity not supported on Click v2 protocol' (bundle.pretty.js:75660)",
    ))
}
