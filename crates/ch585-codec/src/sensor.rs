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
//! * **Super Mode de ângulo**: é UI pura. O botão "超频模式" da página
//!   `Mouse_指针设置` só troca os limites do mostrador
//!   (`w=()=>s?{min:-90,max:90}:{min:-45,max:45}`, `15444890.js:1@12902`) e o
//!   booleano nunca entra no store nem em `setSNESOR_ANGLE`
//!   (`index.e985458e.js:490`). O byte do ângulo é o mesmo `0x18` com
//!   −90..=90; por isso [`AngleRange`] é só a janela de validação, e não um
//!   segundo comando.
//! * **Reset do padrão do ponteiro/sensor**: o botão "重置" da página de
//!   ângulo grava `0` pelo `0x18` (`D(0),a.鼠标设置.ANGLE=E(0)`,
//!   `15444890.js:1@17850`) e o "重置所有DPI" reescreve a lista pelos comandos
//!   normais de DPI; nenhum dos dois tem opcode próprio. O único reset de
//!   dispositivo é [`crate::info::reset`] (`0x0E`), que reinicia o mouse e não
//!   restaura padrões de fábrica.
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

/// Menor ângulo que o vendor aceita: `Math.abs(t) > 90` é erro
/// (`re/vendor/bundle.pretty.js:76220`).
pub const ANGLE_TUNE_MIN_DEGREES: i8 = -90;

/// Maior ângulo que o vendor aceita (`re/vendor/bundle.pretty.js:76220`).
pub const ANGLE_TUNE_MAX_DEGREES: i8 = 90;

/// Maior ângulo do mostrador **sem** "Super Mode" (`{min:-45,max:45}`,
/// `15444890.js:1@12902`).
pub const ANGLE_TUNE_STANDARD_MAX_DEGREES: i8 = 45;

/// Janela de ângulo que a UI v4 mostra — e que não muda o byte.
///
/// O botão "超频模式" (Super Mode) da página `Mouse_指针设置` liga/desliga
/// apenas os limites do mostrador; o store não guarda o booleano e
/// `setSNESOR_ANGLE` manda o mesmo `[0x18, byte]` nos dois casos
/// (`index.e985458e.js:490`). Não existe comando de super mode: um encoder que
/// inventasse um segundo opcode estaria enviando um byte que o vendor nunca
/// mandou. O valor em graus, esse sim, é real e é validado aqui.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AngleRange {
    /// ±45°, o mostrador padrão (`{min:-45,max:45}`).
    Standard,
    /// ±90° com o "Super Mode" ligado (`{min:-90,max:90}`).
    Super,
}

impl AngleRange {
    /// Limites inclusivos em graus.
    pub const fn bounds(self) -> (i8, i8) {
        match self {
            AngleRange::Standard => (
                -ANGLE_TUNE_STANDARD_MAX_DEGREES,
                ANGLE_TUNE_STANDARD_MAX_DEGREES,
            ),
            AngleRange::Super => (ANGLE_TUNE_MIN_DEGREES, ANGLE_TUNE_MAX_DEGREES),
        }
    }

    /// `true` quando `angle` cabe na janela do mostrador.
    pub const fn contains(self, angle: i8) -> bool {
        let (min, max) = self.bounds();
        angle >= min && angle <= max
    }
}

/// `SET_ANGLE_TUNE` validado pela janela do mostrador ([`AngleRange`]).
///
/// Em [`AngleRange::Super`] o frame é idêntico ao de [`set_angle_tune`];
/// em [`AngleRange::Standard`] valores fora de ±45 são recusados, que é o que
/// a UI v4 faz ao arrastar o ponteiro sem o super mode
/// (`Math.max(o.min,Math.min(o.max,n))`, `15444890.js:1@13084`).
pub fn set_angle_tune_in(angle: i8, range: AngleRange) -> Result<Frame, Error> {
    let (min, max) = range.bounds();
    if !range.contains(angle) {
        return Err(Error::ValueOutOfRange {
            field: "angle tune",
            value: i32::from(angle),
            min: i32::from(min),
            max: i32::from(max),
        });
    }
    byte_command(Opcode::SetAngleTune, angle as u8)
}

/// Botão "重置" da página de ângulo: grava `0` no mesmo `SET_ANGLE_TUNE`.
///
/// Não há opcode de "restaurar padrão do sensor/ponteiro": o componente chama
/// `D(0),a.鼠标设置.ANGLE=E(0)` (`15444890.js:1@17850`), que chega ao fio como
/// `[0x18, 0x00]`. Este builder é o frame real por trás daquele botão.
pub fn set_angle_tune_reset() -> Result<Frame, Error> {
    byte_command(Opcode::SetAngleTune, 0)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{CHECKSUM_INDEX, REPORT_LEN};

    /// Frames do vendor: `setSNESOR_ANGLE=async t=>sendMsg([24, t])`
    /// (`960b540a.js:1@13343`) e `Math.abs(t) > 90` recusado
    /// (`bundle.pretty.js:76220`). O byte é complemento de dois.
    #[test]
    fn angle_golden_matches_the_bundle() {
        let minus45 = set_angle_tune(-45).expect("-45");
        assert_eq!(&minus45.report()[..2], &[0x18, 0xD3]);
        assert_eq!(minus45.report()[CHECKSUM_INDEX], 0x14);
        assert!(minus45.verify_checksum().is_ok());

        let plus90 = set_angle_tune(90).expect("+90");
        assert_eq!(&plus90.report()[..2], &[0x18, 0x5A]);
        assert_eq!(plus90.report()[CHECKSUM_INDEX], 0x8D);

        let minus90 = set_angle_tune(-90).expect("-90");
        assert_eq!(&minus90.report()[..2], &[0x18, 0xA6]);
        assert_eq!(minus90.report()[CHECKSUM_INDEX], 0x41);
    }

    /// Super Mode troca só a janela; o byte é o mesmo e o frame de ±90 é
    /// idêntico ao de `set_angle_tune`. ±46 é válido em Super e recusado em
    /// Standard.
    #[test]
    fn super_mode_widens_the_window_but_not_the_wire() {
        assert_eq!(AngleRange::Standard.bounds(), (-45, 45));
        assert_eq!(AngleRange::Super.bounds(), (-90, 90));
        assert_eq!(set_angle_tune_in(90, AngleRange::Super), set_angle_tune(90));
        assert_eq!(
            set_angle_tune_in(-90, AngleRange::Super),
            set_angle_tune(-90)
        );
        assert!(set_angle_tune_in(46, AngleRange::Super).is_ok());
        assert_eq!(
            set_angle_tune_in(46, AngleRange::Standard),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: 46,
                min: -45,
                max: 45,
            })
        );
        assert_eq!(
            set_angle_tune_in(-46, AngleRange::Standard),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: -46,
                min: -45,
                max: 45,
            })
        );
    }

    #[test]
    fn angle_outside_the_device_limit_is_rejected_in_both_windows() {
        assert_eq!(
            set_angle_tune_in(91, AngleRange::Super),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: 91,
                min: -90,
                max: 90,
            })
        );
        assert_eq!(
            set_angle_tune_in(-91, AngleRange::Super),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: -91,
                min: -90,
                max: 90,
            })
        );
        // A janela padrão já recusa 91 por ser maior que 45 — o erro reporta o
        // limite que foi violado, não o do dispositivo.
        assert_eq!(
            set_angle_tune_in(91, AngleRange::Standard),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: 91,
                min: -45,
                max: 45,
            })
        );
        assert_eq!(
            set_angle_tune_in(-91, AngleRange::Standard),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: -91,
                min: -45,
                max: 45,
            })
        );
        // O limite do dispositivo continua valendo para o builder sem janela.
        assert_eq!(
            set_angle_tune(91),
            Err(Error::ValueOutOfRange {
                field: "angle tune",
                value: 91,
                min: -90,
                max: 90,
            })
        );
    }

    /// O "重置" da UI grava zero pelo mesmo `0x18`; não há opcode de reset de
    /// ponteiro/sensor.
    #[test]
    fn pointer_reset_is_a_zero_angle_command() {
        let reset = set_angle_tune_reset().expect("reset");
        assert_eq!(&reset.report()[..2], &[0x18, 0x00]);
        assert_eq!(reset.report()[CHECKSUM_INDEX], 0xE7);
        assert_eq!(reset, set_angle_tune(0).expect("zero"));
    }

    #[test]
    fn parse_angle_reads_two_complement_and_checks_the_echo() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x98;
        report[1] = 0xA6;
        assert_eq!(parse_angle(&report), Ok(-90));

        report[1] = 0x2D;
        assert_eq!(parse_angle(&report), Ok(45));

        report[0] = 0x95;
        assert!(matches!(
            parse_angle(&report),
            Err(Error::UnexpectedOpcode {
                expected: 0x98,
                found: 0x95
            })
        ));
    }
}
