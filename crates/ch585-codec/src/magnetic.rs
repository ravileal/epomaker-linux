//! O bloco magnético/háptico do mouse CH585 — a área que o app v4 chama de
//! `CommonMsNRF54L` (`re/vendor/app_v4/resources/app/dist/js/82819faf.js`).
//!
//! São dois grupos no mesmo arquivo de 64 bytes:
//!
//! | opcode | direção | frame | evidência |
//! |---|---|---|---|
//! | `0x40` | SET | `[0x40, valor]` | `82819faf.js@1815` (`set磁轴顶部校准`) |
//! | `0x41` | SET | `[0x41, valor]` | `82819faf.js@2150` (`set磁轴底部校准`) |
//! | `0x42` | SET | `[0x42, 1, v]` / `[0x42, 3, v]` / ambos | `82819faf.js@2598` |
//! | `0x43` | SET | mesmo leiaute do `0x42` | `82819faf.js@2848` |
//! | `0x44` | SET | mesmo leiaute, intervalo do rapid trigger | `82819faf.js@3370` |
//! | `0x45` | SET | mesmo leiaute, liga/desliga | `82819faf.js@3769` |
//! | `0x46` | SET | `[0x46]` e corpo zerado | `82819faf.js@4025` |
//! | `0x47` | SET | `[0x47, 1|0]` | `82819faf.js@4168` |
//! | `0x48` | SET | mesmo leiaute, motor háptico | `82819faf.js@4418` |
//! | `0x6E` | SET | `[0x6E, 0xAA, 0x55, bt, 24g]` (!) | `82819faf.js@1678` |
//! | `0xC0` | GET | `[0xC0]` | `82819faf.js@1910` |
//! | `0xC1` | GET | `[0xC1]` | `82819faf.js@2245` |
//! | `0xC2` | GET | `[0xC2]` | `82819faf.js@2943` |
//! | `0xC3` | GET | `[0xC3]` | `82819faf.js@3066` |
//! | `0xC4` | GET | `[0xC4]` | `82819faf.js@3467` |
//! | `0xC5` | GET | `[0xC5]` | `82819faf.js@3864` |
//! | `0xC8` | GET | `[0xC8]` | `82819faf.js@4513` |
//! | `0x9F` | GET | `[0x9F]` → 11 campos em 53..=63 | `82819faf.js` (`getAllParams0`) |
//!
//! (!) O `0x6E` é o único frame desta crate que **não** começa com opcode +
//! argumento: são quatro bytes fixos (`0x6E 0xAA 0x55`) e mais dois flags. O
//! nome do vendor é `Set_设置清除绑定信息` = "limpar informação de vinculação",
//! mas o mesmo método (`setENABLE`) só **liga/desliga** BT e 24G; o chunk não
//! mostra um comando separado de apagar vínculo. O builder reproduz o frame
//! real e não inventa a semântica que falta — ver [`clear_binding`].
//!
//! Os bytes 5/6 do `0xC0`/`0xC1` são `0xAA` quando o lado está calibrado
//! (`t[5]===170`, `t[6]===170`). O ADC é lido como `t[2]<<8|t[1]`, isto é
//! **u16 little-endian**.
//!
//! Nenhum destes frames foi enviado a uma placa: o status de todos é
//! `IMPLEMENTADO NÃO TESTADO`.

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};

/// Lado do mouse que o comando endereça.
///
/// O vendor usa 1 para a esquerda e 3 para a direita (`case "left"`,
/// `case "right"`, `case "alt"` em `82819faf.js@2598`). `Both` não é um
/// seletor: são os dois pares `[1, v, 3, v]` no mesmo frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Botão esquerdo — seletor `1`, valor no byte 2.
    Left,
    /// Botão direito — seletor `3`, valor no byte 4.
    Right,
    /// Os dois lados no mesmo frame (`case "alt"`).
    Both,
}

impl Side {
    /// Pares `(índice do seletor, índice do valor)` no frame, contando o
    /// opcode como índice 0. Os dois lados usam seletor **1**; muda só a
    /// posição: esquerda em 1/2, direita em 3/4 (`82819faf.js@2598`).
    pub fn pairs(self) -> &'static [(u8, u8)] {
        match self {
            Side::Left => &[(1, 2)],
            Side::Right => &[(3, 4)],
            Side::Both => &[(1, 2), (3, 4)],
        }
    }
}

fn side_frame(op: u8, side: Side, value: u8) -> Result<Frame, Error> {
    let mut header = [0u8; 4];
    let mut len = 0;
    for (selector_at, value_at) in side.pairs() {
        header[*selector_at as usize - 1] = 1;
        header[*value_at as usize - 1] = value;
        len = *value_at as usize;
    }
    Frame::with_raw_opcode(op, &header[..len], &[])
}

/// `SET_MAG_AXIS_TOP_CAL` (`0x40`): `[0x40, valor]` — `82819faf.js@1815`.
///
/// O valor é o byte que a UI manda; o chunk não documenta a unidade. O tipo é
/// `u8` porque o fio é um byte — qualquer "faixa" além disso seria invenção.
pub fn set_top_calibration(value: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x40, &[value], &[])
}

/// `SET_MAG_AXIS_BOTTOM_CAL` (`0x41`): `[0x41, valor]` — `82819faf.js@2150`.
pub fn set_bottom_calibration(value: u8) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x41, &[value], &[])
}

/// `SET_RELEASE_TRAVEL` (`0x42`): nível de liberação por lado —
/// `82819faf.js@2598` (`set释放行程档位`).
pub fn set_release_travel(side: Side, level: u8) -> Result<Frame, Error> {
    side_frame(0x42, side, level)
}

/// `SET_PRESS_TRAVEL` (`0x43`): nível de pressionamento por lado —
/// `82819faf.js@2848` (`set按下行程档位`).
pub fn set_press_travel(side: Side, level: u8) -> Result<Frame, Error> {
    side_frame(0x43, side, level)
}

/// `SET_RT_INTERVAL` (`0x44`): intervalo do rapid trigger por lado —
/// `82819faf.js@3370` (`set快速触发行程间隔`).
pub fn set_rt_interval(side: Side, interval: u8) -> Result<Frame, Error> {
    side_frame(0x44, side, interval)
}

/// `SET_RT_ENABLE` (`0x45`): liga/desliga o rapid trigger por lado —
/// `82819faf.js@3769` (`set快速触发使能`). O valor é 1 ou 0.
pub fn set_rt_enable(side: Side, enabled: bool) -> Result<Frame, Error> {
    side_frame(0x45, side, u8::from(enabled))
}

/// `SET_KEY_TRAVEL` (`0x46`): frame de 64 bytes só com o opcode.
///
/// O vendor chama o método de `set获取按键行程` ("obter curso da tecla") mas ele
/// **escreve** `e[0]=70` e não põe nenhum argumento (`82819faf.js@4025`); os
/// dois parâmetros da assinatura são ignorados. O propósito do frame (pedido de
/// stream? gatilho de leitura?) não está estabelecido, por isso o builder só
/// reproduz os bytes e não promete uma resposta.
pub fn set_key_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x46, &[], &[])
}

/// `SET_LEVEL_AUTO_REPORT` (`0x47`): `[0x47, 1|0]` — `82819faf.js@4168`
/// (`set档位变化自动上传`).
pub fn set_level_auto_report(enabled: bool) -> Result<Frame, Error> {
    Frame::with_raw_opcode(0x47, &[u8::from(enabled)], &[])
}

/// `SET_HAPTIC_STRENGTH` (`0x48`): intensidade do motor por lado —
/// `82819faf.js@4418` (`set马达震动强度`).
pub fn set_haptic_strength(side: Side, strength: u8) -> Result<Frame, Error> {
    side_frame(0x48, side, strength)
}

/// `SET_CLEAR_BINDING` (`0x6E`): `[0x6E, 0xAA, 0x55, bt, 24g]` —
/// `82819faf.js@1678` (`setENABLE`, `Set_设置清除绑定信息 = 110`).
///
/// O vendor põe `t.ENABLE_BT ?? 0` e `t.ENABLE_24G ?? 0`: os dois bytes são
/// presença (1/0) dos modos, não "apagar". O builder exige os dois bools
/// explicitamente para não repetir o erro de mandar zero por omissão.
///
/// **Exceção ao cabeçalho reservado**: o `0x6E` escreve o byte 4
/// (`ENABLE_24G`), então `Frame::has_zero_reserved_header()` é `false` neste
/// frame. É o único comando desta onda que toca 4..=6; os outros mantêm zero.
pub fn clear_binding(enable_bt: bool, enable_24g: bool) -> Result<Frame, Error> {
    Frame::with_raw_opcode(
        0x6E,
        &[0xAA, 0x55, u8::from(enable_bt), u8::from(enable_24g)],
        &[],
    )
}

/// `GET_MAG_AXIS_TOP_CAL` (`0xC0`): `[0xC0]` — `82819faf.js@1910`.
pub fn get_top_calibration() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC0, &[], &[])
}

/// `GET_MAG_AXIS_BOTTOM_CAL` (`0xC1`): `[0xC1]` — `82819faf.js@2245`.
pub fn get_bottom_calibration() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC1, &[], &[])
}

/// `GET_RELEASE_TRAVEL` (`0xC2`): `[0xC2]` — `82819faf.js@2943`.
pub fn get_release_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC2, &[], &[])
}

/// `GET_PRESS_TRAVEL` (`0xC3`): `[0xC3]` — `82819faf.js@3066`.
pub fn get_press_travel() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC3, &[], &[])
}

/// `GET_RT_INTERVAL` (`0xC4`): `[0xC4]` — `82819faf.js@3467`.
pub fn get_rt_interval() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC4, &[], &[])
}

/// `GET_RT_ENABLE` (`0xC5`): `[0xC5]` — `82819faf.js@3864`.
pub fn get_rt_enable() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC5, &[], &[])
}

/// `GET_HAPTIC_STRENGTH` (`0xC8`): `[0xC8]` — `82819faf.js@4513`.
pub fn get_haptic_strength() -> Result<Frame, Error> {
    Frame::with_raw_opcode(0xC8, &[], &[])
}

/// Leitura do ADC de topo/base (`0xC0`/`0xC1`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AxisCalibration {
    /// ADC do lado esquerdo, u16 little-endian (`t[2]<<8|t[1]`).
    pub left_adc: u16,
    /// ADC do lado direito, u16 little-endian (`t[4]<<8|t[3]`).
    pub right_adc: u16,
    /// `t[5] == 0xAA` — o vendor chama de "calibrado".
    pub left_calibrated: bool,
    /// `t[6] == 0xAA`.
    pub right_calibrated: bool,
}

/// Decodifica a resposta de `0xC0`/`0xC1`.
///
/// `opcode` é 0xC0 ou 0xC1; o eco é exigido (o vendor não confere, mas um
/// frame de outra origem com os mesmos bytes seria aceito como calibração).
pub fn parse_axis_calibration(opcode: u8, report: &Report) -> Result<AxisCalibration, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)?;
    Ok(AxisCalibration {
        left_adc: u16::from_le_bytes([report[1], report[2]]),
        right_adc: u16::from_le_bytes([report[3], report[4]]),
        left_calibrated: report[5] == 0xAA,
        right_calibrated: report[6] == 0xAA,
    })
}

/// Os dois lados de uma leitura de curso/intervalo/intensidade.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    /// Byte 1 da resposta.
    pub left: u8,
    /// Byte 2 da resposta.
    pub right: u8,
}

/// Decodifica `0xC2`/`0xC3`/`0xC4`/`0xC5`/`0xC8`.
///
/// `floor` reproduz o `Math.max(t[n], 1)` que o vendor aplica em `0xC3`
/// (pressionamento) e `0xC4` (intervalo do rapid trigger); passe `0` nos
/// outros três, onde o chunk lê o byte cru (`82819faf.js@2943`, `@3066`,
/// `@3467`, `@3864`, `@4513`).
pub fn parse_sides(opcode: u8, report: &Report, floor: u8) -> Result<Sides, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Frame::from_report(*report).expect_opcode_raw(opcode)?;
    Ok(Sides {
        left: report[1].max(floor),
        right: report[2].max(floor),
    })
}

// ---------------------------------------------------------------------------
// Bloco do mouse magnético: leitura em massa (`0x9F`) e escrita validada.
// ---------------------------------------------------------------------------
//
// A página do fornecedor é `Mouse_磁轴设置`
// (`re/vendor/app_v4/resources/app/dist/js/3beeb5bd.js`). Ela edita **três**
// visões do mesmo bloco: `全部(左+右)` (`editKey: "both"`), `左键` e `右键`
// (`3beeb5bd.js`, `ws=()=>{...const i=[{...editKey:"both"...},
// {...editKey:"left"...},{...editKey:"right"...}]}`). O estado por lado tem
// exatamente os campos que os opcodes `0x42`..`0x48` carregam.
//
// # Níveis, não milímetros
//
// Os sliders desta página são **档位** (níveis inteiros), não milímetros:
//
// * `we=1,_e=10` — 按下行程档位 (press travel) 1..=10;
// * `Xe=0,Ye=9` — 释放行程档位 (release travel) 0..=9, limitado a
//   `min(release, press-1)` por `K=(e,s)=>Math.max(0,Math.min(9,Math.min(e,s-1)))`;
// * 快速触发行程间隔档位 — o slider usa `min:1,max:5`;
// * 马达震动强度 — o slider usa `min:0,max:5`;
// * defaults em `index.e985458e.js`:
//   `HS={按下行程档位:3,释放行程档位:1,顶部死区挡位:3,快速触发行程间隔档位:2,快速触发使能:0,马达震动强度:0,档位变化自动上传:!0}`.
//
// **Não existe faixa em milímetros neste fio.** O envelope `0.10..=4.00 mm`
// é o do bloco magnético do teclado (`crates/royuan-codec/src/magnetic.rs`,
// `SET_MULTI_MAGNETISM 0x65`), onde dois bytes por tecla guardam centésimos de
// milímetro. O mouse CH585 manda um byte de nível por lado e o bundle não
// publica tabela nível→mm; converter aqui seria inventar dado que o fornecedor
// não tem. Quem exibe mm deve usar a tabela do modelo, não este codec.
//
// A 顶部死区挡位 (top deadzone) também é **local**: a página a guarda em
// `localStorage` (`c_=e=>`${e}_topDead``, `DP`/`AP`) e só a usa para elevar o
// 按下行程 enviado (`oe=(e,s)=>max(1,min(10,max(e,ce(s))))`). Não há opcode de
// deadzone no fio do mouse; por isso ela não aparece em [`MagneticParams`].
//
// A leitura em massa é a resposta de `GET_ALL_PARAMS_0` (`0x9F`): a classe
// `CommonMsNRF54L` estende o decoder do `CommonMSCH585` e lê os bytes 53..=63
// (`82819faf.js`, `getAllParams0`). É o caminho que o app usa na carga da
// página; os GETs `0xC2`..`0xC8` são leituras por campo.

/// Opcode de `GET_ALL_PARAMS_0`, o bloco único de parâmetros
/// (`960b540a.js@10243`, estendido por `82819faf.js`).
pub const ALL_PARAMS_OPCODE: u8 = 0x9F;

/// Primeiro byte dos campos magnéticos na resposta de `0x9F`.
pub const MAGNETIC_WINDOW_START: usize = 53;

/// Último byte dos campos magnéticos na resposta de `0x9F`.
pub const MAGNETIC_WINDOW_END: usize = 63;

/// 按下行程档位: mínimo 1 (`we=1`, `3beeb5bd.js`).
pub const PRESS_LEVEL_MIN: u8 = 1;
/// 按下行程档位: máximo 10 (`_e=10`, `3beeb5bd.js`).
pub const PRESS_LEVEL_MAX: u8 = 10;
/// Default de fábrica da 按下行程档位 (`HS`, `index.e985458e.js`).
pub const DEFAULT_PRESS_LEVEL: u8 = 3;

/// 释放行程档位: mínimo 0 (`Xe=0`, `3beeb5bd.js`).
pub const RELEASE_LEVEL_MIN: u8 = 0;
/// 释放行程档位: máximo 9 (`Ye=9`, `3beeb5bd.js`).
pub const RELEASE_LEVEL_MAX: u8 = 9;
/// Default de fábrica da 释放行程档位 (`HS`, `index.e985458e.js`).
pub const DEFAULT_RELEASE_LEVEL: u8 = 1;

/// 快速触发行程间隔档位: mínimo 1 (slider `min:1,max:5`, `3beeb5bd.js`).
pub const RT_LEVEL_MIN: u8 = 1;
/// 快速触发行程间隔档位: máximo 5.
pub const RT_LEVEL_MAX: u8 = 5;
/// Default de fábrica do intervalo de RT (`HS`, `index.e985458e.js`).
pub const DEFAULT_RT_LEVEL: u8 = 2;

/// 马达震动强度: mínimo 0 (slider `min:0,max:5`, `3beeb5bd.js`).
pub const HAPTIC_LEVEL_MIN: u8 = 0;
/// 马达震动强度: máximo 5.
pub const HAPTIC_LEVEL_MAX: u8 = 5;
/// Default de fábrica do motor háptico (`HS`, `index.e985458e.js`).
pub const DEFAULT_HAPTIC_LEVEL: u8 = 0;

macro_rules! level_type {
    ($name:ident, $field:literal, $min:ident, $max:ident, $docs:literal) => {
        #[doc = $docs]
        ///
        /// O construtor é a única porta: um valor fora da faixa vira
        /// [`Error::ValueOutOfRange`] antes de qualquer byte ser montado.
        #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u8);

        impl $name {
            /// Menor valor aceito.
            pub const MIN: u8 = $min;
            /// Maior valor aceito.
            pub const MAX: u8 = $max;

            /// Valida e embrulha o nível.
            pub fn new(value: u8) -> Result<Self, Error> {
                if value < Self::MIN || value > Self::MAX {
                    return Err(Error::ValueOutOfRange {
                        field: $field,
                        value: i32::from(value),
                        min: i32::from(Self::MIN),
                        max: i32::from(Self::MAX),
                    });
                }
                Ok(Self(value))
            }

            /// O byte que vai para o fio.
            pub fn get(self) -> u8 {
                self.0
            }
        }

        impl TryFrom<u8> for $name {
            type Error = Error;

            fn try_from(value: u8) -> Result<Self, Error> {
                Self::new(value)
            }
        }
    };
}

level_type!(
    PressTravelLevel,
    "按下行程档位 (press travel level)",
    PRESS_LEVEL_MIN,
    PRESS_LEVEL_MAX,
    "按下行程档位 (`0x43`), 1..=10 — `we=1,_e=10` em `3beeb5bd.js`."
);

level_type!(
    ReleaseTravelLevel,
    "释放行程档位 (release travel level)",
    RELEASE_LEVEL_MIN,
    RELEASE_LEVEL_MAX,
    "释放行程档位 (`0x42`), 0..=9 — `Xe=0,Ye=9` em `3beeb5bd.js`.\n\nO vendor ainda limita a `min(release, press-1)`; veja\n[`check_travel_pair`]."
);

level_type!(
    RtLevel,
    "快速触发行程间隔档位 (RT interval level)",
    RT_LEVEL_MIN,
    RT_LEVEL_MAX,
    "快速触发行程间隔档位 (`0x44`), 1..=5 — slider `min:1,max:5` em\n`3beeb5bd.js`."
);

level_type!(
    HapticLevel,
    "马达震动强度 (haptic strength level)",
    HAPTIC_LEVEL_MIN,
    HAPTIC_LEVEL_MAX,
    "马达震动强度 (`0x48`), 0..=5 — slider `min:0,max:5` em\n`3beeb5bd.js`; 0 desliga o motor."
);

/// `release <= press - 1`, a regra que a página aplica em
/// `K=(e,s)=>Math.max(0,Math.min(9,Math.min(e,s-1)))` (`3beeb5bd.js`).
///
/// Os dois valores só podem ser checados juntos; por isso este predicado
/// existe separado dos setters de um campo.
pub fn check_travel_pair(
    press: PressTravelLevel,
    release: ReleaseTravelLevel,
) -> Result<(), Error> {
    if release.get() > press.get().saturating_sub(1) {
        return Err(Error::MagneticTravelPair {
            press: press.get(),
            release: release.get(),
        });
    }
    Ok(())
}

/// `SET_RELEASE_TRAVEL` com nível validado (`0x42`).
pub fn set_release_travel_level(side: Side, level: ReleaseTravelLevel) -> Result<Frame, Error> {
    side_frame(0x42, side, level.get())
}

/// `SET_PRESS_TRAVEL` com nível validado (`0x43`).
pub fn set_press_travel_level(side: Side, level: PressTravelLevel) -> Result<Frame, Error> {
    side_frame(0x43, side, level.get())
}

/// `SET_RT_INTERVAL` com nível validado (`0x44`).
pub fn set_rt_interval_level(side: Side, level: RtLevel) -> Result<Frame, Error> {
    side_frame(0x44, side, level.get())
}

/// `SET_HAPTIC_STRENGTH` com nível validado (`0x48`).
pub fn set_haptic_level(side: Side, level: HapticLevel) -> Result<Frame, Error> {
    side_frame(0x48, side, level.get())
}

/// Os dois frames de curso de um lado, na ordem em que o vendor os envia:
/// release (`0x42`) e depois press (`0x43`)
/// (`index.e985458e.js`, `___checkMagAxisPerKeyWrites`).
pub fn set_travel_pair(
    side: Side,
    press: PressTravelLevel,
    release: ReleaseTravelLevel,
) -> Result<[Frame; 2], Error> {
    check_travel_pair(press, release)?;
    Ok([
        set_release_travel_level(side, release)?,
        set_press_travel_level(side, press)?,
    ])
}

/// O bloco completo de um lado, com cada campo já validado.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SideMagnetic {
    /// 按下行程档位.
    pub press: PressTravelLevel,
    /// 释放行程档位.
    pub release: ReleaseTravelLevel,
    /// 快速触发使能.
    pub rt_enabled: bool,
    /// 快速触发行程间隔档位.
    pub rt_interval: RtLevel,
    /// 马达震动强度.
    pub haptic: HapticLevel,
}

/// Escreve os cinco campos de um lado, na ordem do vendor: release, press,
/// RT interval, RT enable e háptico.
///
/// O `0x47` (upload automático quando o nível muda) é global, não por lado;
/// mande-o à parte com [`set_level_auto_report`].
pub fn set_side_magnetic(side: Side, cfg: &SideMagnetic) -> Result<Vec<Frame>, Error> {
    check_travel_pair(cfg.press, cfg.release)?;
    Ok(vec![
        set_release_travel_level(side, cfg.release)?,
        set_press_travel_level(side, cfg.press)?,
        set_rt_interval_level(side, cfg.rt_interval)?,
        set_rt_enable(side, cfg.rt_enabled)?,
        set_haptic_level(side, cfg.haptic)?,
    ])
}

/// `GET_ALL_PARAMS_0` (`0x9F`) — o pedido que traz o bloco magnético inteiro.
///
/// É o mesmo frame de [`crate::mouse_basic::get_all_params_0`]; existe aqui
/// para o bloco magnético ter leitura e escrita no mesmo módulo.
pub fn get_magnetic_params() -> Result<Frame, Error> {
    Frame::with_raw_opcode(ALL_PARAMS_OPCODE, &[], &[])
}

/// Os 11 campos magnéticos da resposta de `0x9F` (bytes 53..=63).
///
/// Os valores são **crus**, como o fio entrega. O vendor não valida essa
/// resposta; [`MagneticParams::normalized`] aplica os clamps da página para
/// quem quer escrever de volta.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MagneticParams {
    /// 左键马达震动强度 (byte 53).
    pub haptic_left: u8,
    /// 右键马达震动强度 (byte 54).
    pub haptic_right: u8,
    /// 档位变化自动上传 (byte 55) — o vendor só considera `== 1`.
    pub level_auto_report: bool,
    /// 左键释放行程 (byte 56).
    pub release_left: u8,
    /// 右键释放行程 (byte 57).
    pub release_right: u8,
    /// 左键按下行程 (byte 58).
    pub press_left: u8,
    /// 右键按下行程 (byte 59).
    pub press_right: u8,
    /// 左键快速触发使能 (byte 60).
    pub rt_enabled_left: bool,
    /// 右键快速触发使能 (byte 61).
    pub rt_enabled_right: bool,
    /// 左键快速触发行程间隔 (byte 62).
    pub rt_interval_left: u8,
    /// 右键快速触发行程间隔 (byte 63).
    pub rt_interval_right: u8,
}

fn clamp_level(value: u8, min: u8, max: u8) -> u8 {
    value.clamp(min, max.max(min))
}

impl MagneticParams {
    /// Aplica os clamps da página (`ce`/`K` em `3beeb5bd.js`): press 1..=10,
    /// release 0..=`min(9, press-1)`, RT 1..=5 e háptico 0..=5.
    ///
    /// Serve para ler um `0x9F` cru que veio com zeros/valores fora da faixa
    /// sem transformar isso em erro de protocolo — o vendor também normaliza
    /// antes de mostrar.
    pub fn normalized(self) -> MagneticParams {
        let press_left = clamp_level(self.press_left, PRESS_LEVEL_MIN, PRESS_LEVEL_MAX);
        let press_right = clamp_level(self.press_right, PRESS_LEVEL_MIN, PRESS_LEVEL_MAX);
        let release_max_left = press_left.saturating_sub(1).min(RELEASE_LEVEL_MAX);
        let release_max_right = press_right.saturating_sub(1).min(RELEASE_LEVEL_MAX);
        MagneticParams {
            haptic_left: clamp_level(self.haptic_left, HAPTIC_LEVEL_MIN, HAPTIC_LEVEL_MAX),
            haptic_right: clamp_level(self.haptic_right, HAPTIC_LEVEL_MIN, HAPTIC_LEVEL_MAX),
            level_auto_report: self.level_auto_report,
            release_left: clamp_level(self.release_left, RELEASE_LEVEL_MIN, release_max_left),
            release_right: clamp_level(self.release_right, RELEASE_LEVEL_MIN, release_max_right),
            press_left,
            press_right,
            rt_enabled_left: self.rt_enabled_left,
            rt_enabled_right: self.rt_enabled_right,
            rt_interval_left: clamp_level(self.rt_interval_left, RT_LEVEL_MIN, RT_LEVEL_MAX),
            rt_interval_right: clamp_level(self.rt_interval_right, RT_LEVEL_MIN, RT_LEVEL_MAX),
        }
    }

    /// Os campos de um lado, já validados. `Side::Both` é recusado porque não
    /// é um lado único — os bytes do fio têm colunas separadas para 左键 e
    /// 右键.
    pub fn side(self, side: Side) -> Result<SideMagnetic, Error> {
        let side = match side {
            Side::Left => 0,
            Side::Right => 1,
            Side::Both => {
                return Err(Error::Malformed(
                    "Side::Both não identifica um lado único do bloco magnético",
                ))
            }
        };
        let press = if side == 0 {
            self.press_left
        } else {
            self.press_right
        };
        let release = if side == 0 {
            self.release_left
        } else {
            self.release_right
        };
        let rt_interval = if side == 0 {
            self.rt_interval_left
        } else {
            self.rt_interval_right
        };
        let rt_enabled = if side == 0 {
            self.rt_enabled_left
        } else {
            self.rt_enabled_right
        };
        let haptic = if side == 0 {
            self.haptic_left
        } else {
            self.haptic_right
        };
        let press = PressTravelLevel::new(press)?;
        let release = ReleaseTravelLevel::new(release)?;
        check_travel_pair(press, release)?;
        Ok(SideMagnetic {
            press,
            release,
            rt_enabled,
            rt_interval: RtLevel::new(rt_interval)?,
            haptic: HapticLevel::new(haptic)?,
        })
    }
}

/// Decodifica a resposta de `0x9F` a partir de um slice, conferindo tamanho e
/// eco antes de ler qualquer campo.
///
/// O eco é obrigatório: um `0xC3`/`0xC4` com 64 bytes tem o mesmo tamanho e
/// não pode ser aceito como bloco magnético.
pub fn parse_magnetic_params_slice(bytes: &[u8]) -> Result<MagneticParams, Error> {
    if bytes.len() != REPORT_LEN {
        return Err(Error::ReportLength(bytes.len()));
    }
    if bytes[0] != ALL_PARAMS_OPCODE {
        return Err(Error::UnexpectedOpcode {
            expected: ALL_PARAMS_OPCODE,
            found: bytes[0],
        });
    }
    Ok(MagneticParams {
        haptic_left: bytes[53],
        haptic_right: bytes[54],
        level_auto_report: bytes[55] == 1,
        release_left: bytes[56],
        release_right: bytes[57],
        press_left: bytes[58],
        press_right: bytes[59],
        rt_enabled_left: bytes[60] == 1,
        rt_enabled_right: bytes[61] == 1,
        rt_interval_left: bytes[62],
        rt_interval_right: bytes[63],
    })
}

/// Igual a [`parse_magnetic_params_slice`], para o array fixo de 64 bytes.
pub fn parse_magnetic_params(report: &Report) -> Result<MagneticParams, Error> {
    parse_magnetic_params_slice(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_with(fields: &[(usize, u8)]) -> Report {
        let mut report = [0u8; REPORT_LEN];
        report[0] = ALL_PARAMS_OPCODE;
        for (index, value) in fields {
            report[*index] = *value;
        }
        report[7] = crate::frame::checksum(&report);
        report
    }

    #[test]
    fn ranges_match_the_vendor_page_literals() {
        // 3beeb5bd.js: `we=1,_e=10,Xe=0,Ye=9,Tt=3`
        assert_eq!((PRESS_LEVEL_MIN, PRESS_LEVEL_MAX), (1, 10));
        assert_eq!((RELEASE_LEVEL_MIN, RELEASE_LEVEL_MAX), (0, 9));
        // 3beeb5bd.js: sliders `min:1,max:5` (RT) e `min:0,max:5` (háptico)
        assert_eq!((RT_LEVEL_MIN, RT_LEVEL_MAX), (1, 5));
        assert_eq!((HAPTIC_LEVEL_MIN, HAPTIC_LEVEL_MAX), (0, 5));
        // index.e985458e.js: HS={按下行程档位:3,释放行程档位:1,
        // 快速触发行程间隔档位:2,马达震动强度:0}
        assert_eq!(DEFAULT_PRESS_LEVEL, 3);
        assert_eq!(DEFAULT_RELEASE_LEVEL, 1);
        assert_eq!(DEFAULT_RT_LEVEL, 2);
        assert_eq!(DEFAULT_HAPTIC_LEVEL, 0);
    }

    #[test]
    fn bundle_page_still_carries_the_level_literals() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../re/vendor/app_v4/resources/app/dist/js/3beeb5bd.js"
        );
        // Sem o bundle (crate publicado sozinho) o golden é pulado; com ele,
        // qualquer mudança nos limites quebra o teste.
        let Ok(source) = std::fs::read_to_string(path) else {
            return;
        };
        assert!(source.contains("we=1,_e=10,Xe=0,Ye=9,Tt=3"));
        assert!(source.contains("min:1,max:5"));
        assert!(source.contains("min:0,max:5"));
        assert!(source.contains("export{ws as Mouse_磁轴设置}"));
    }

    #[test]
    fn press_level_edges_are_enforced() {
        assert_eq!(
            PressTravelLevel::new(0),
            Err(Error::ValueOutOfRange {
                field: "按下行程档位 (press travel level)",
                value: 0,
                min: 1,
                max: 10,
            })
        );
        assert_eq!(PressTravelLevel::new(1).expect("mínimo").get(), 1);
        assert_eq!(PressTravelLevel::new(10).expect("máximo").get(), 10);
        assert_eq!(
            PressTravelLevel::new(11),
            Err(Error::ValueOutOfRange {
                field: "按下行程档位 (press travel level)",
                value: 11,
                min: 1,
                max: 10,
            })
        );
    }

    #[test]
    fn release_level_edges_are_enforced() {
        assert_eq!(ReleaseTravelLevel::new(0).expect("mínimo").get(), 0);
        assert_eq!(ReleaseTravelLevel::new(9).expect("máximo").get(), 9);
        assert_eq!(
            ReleaseTravelLevel::new(10),
            Err(Error::ValueOutOfRange {
                field: "释放行程档位 (release travel level)",
                value: 10,
                min: 0,
                max: 9,
            })
        );
    }

    #[test]
    fn rt_and_haptic_edges_are_enforced() {
        assert!(RtLevel::new(0).is_err());
        assert_eq!(RtLevel::new(1).expect("RT mínimo").get(), 1);
        assert_eq!(RtLevel::new(5).expect("RT máximo").get(), 5);
        let err = RtLevel::new(6).expect_err("RT 6");
        assert_eq!(
            err,
            Error::ValueOutOfRange {
                field: "快速触发行程间隔档位 (RT interval level)",
                value: 6,
                min: 1,
                max: 5,
            }
        );

        assert_eq!(HapticLevel::new(0).expect("motor off").get(), 0);
        assert_eq!(HapticLevel::new(5).expect("motor máximo").get(), 5);
        assert!(matches!(
            HapticLevel::new(6),
            Err(Error::ValueOutOfRange {
                value: 6,
                min: 0,
                max: 5,
                ..
            })
        ));
    }

    #[test]
    fn travel_pair_keeps_release_below_press() {
        let press = PressTravelLevel::new(3).expect("press");
        let release = ReleaseTravelLevel::new(2).expect("release");
        assert_eq!(check_travel_pair(press, release), Ok(()));
        assert_eq!(
            check_travel_pair(press, ReleaseTravelLevel::new(0).expect("release 0")),
            Ok(())
        );
        assert_eq!(
            check_travel_pair(press, ReleaseTravelLevel::new(3).expect("release 3")),
            Err(Error::MagneticTravelPair {
                press: 3,
                release: 3,
            })
        );
        // press 1 só admite release 0.
        let press_one = PressTravelLevel::new(1).expect("press 1");
        assert_eq!(
            check_travel_pair(press_one, ReleaseTravelLevel::new(1).expect("release 1")),
            Err(Error::MagneticTravelPair {
                press: 1,
                release: 1,
            })
        );
    }

    #[test]
    fn checked_setters_keep_the_vendor_byte_layout() {
        let left = set_press_travel_level(Side::Left, PressTravelLevel::new(9).expect("press 9"))
            .expect("frame esquerdo");
        assert_eq!(
            left.report(),
            set_press_travel(Side::Left, 9).expect("cru").report()
        );
        assert_eq!(&left.report()[..3], &[0x43, 1, 9]);
        left.verify_checksum().expect("checksum");

        let right =
            set_release_travel_level(Side::Right, ReleaseTravelLevel::new(2).expect("release 2"))
                .expect("frame direito");
        assert_eq!(&right.report()[..5], &[0x42, 0, 0, 1, 2]);

        let both = set_rt_interval_level(Side::Both, RtLevel::new(5).expect("RT 5"))
            .expect("frame dos dois lados");
        assert_eq!(&both.report()[..5], &[0x44, 1, 5, 1, 5]);
    }

    #[test]
    fn bulk_read_decodes_the_eleven_magnetic_bytes() {
        let report = report_with(&[
            (53, 5),
            (54, 4),
            (55, 1),
            (56, 2),
            (57, 1),
            (58, 7),
            (59, 6),
            (60, 1),
            (61, 0),
            (62, 5),
            (63, 3),
        ]);
        let params = parse_magnetic_params(&report).expect("bloco 0x9F");
        assert_eq!(params.haptic_left, 5);
        assert_eq!(params.haptic_right, 4);
        assert!(params.level_auto_report);
        assert_eq!((params.release_left, params.release_right), (2, 1));
        assert_eq!((params.press_left, params.press_right), (7, 6));
        assert!(params.rt_enabled_left);
        assert!(!params.rt_enabled_right);
        assert_eq!((params.rt_interval_left, params.rt_interval_right), (5, 3));
    }

    #[test]
    fn bulk_read_round_trips_through_the_checked_writers() {
        let params = MagneticParams {
            haptic_left: 5,
            haptic_right: 4,
            level_auto_report: true,
            release_left: 2,
            release_right: 1,
            press_left: 7,
            press_right: 6,
            rt_enabled_left: true,
            rt_enabled_right: false,
            rt_interval_left: 5,
            rt_interval_right: 3,
        };
        let left = params.side(Side::Left).expect("lado esquerdo");
        let frames = set_side_magnetic(Side::Left, &left).expect("bloco esquerdo");
        assert_eq!(frames.len(), 5);
        assert_eq!(&frames[0].report()[..3], &[0x42, 1, 2]);
        assert_eq!(&frames[1].report()[..3], &[0x43, 1, 7]);
        assert_eq!(&frames[2].report()[..3], &[0x44, 1, 5]);
        assert_eq!(&frames[3].report()[..3], &[0x45, 1, 1]);
        assert_eq!(&frames[4].report()[..3], &[0x48, 1, 5]);

        let right = params.side(Side::Right).expect("lado direito");
        let frames = set_side_magnetic(Side::Right, &right).expect("bloco direito");
        assert_eq!(&frames[0].report()[..5], &[0x42, 0, 0, 1, 1]);
        assert_eq!(&frames[1].report()[..5], &[0x43, 0, 0, 1, 6]);
        assert_eq!(&frames[3].report()[..5], &[0x45, 0, 0, 1, 0]);
    }

    #[test]
    fn normalized_applies_the_page_clamps() {
        let raw = MagneticParams {
            haptic_left: 99,
            haptic_right: 0,
            level_auto_report: false,
            release_left: 9,
            release_right: 255,
            press_left: 0,
            press_right: 200,
            rt_enabled_left: false,
            rt_enabled_right: true,
            rt_interval_left: 0,
            rt_interval_right: 200,
        };
        let normalized = raw.normalized();
        assert_eq!(normalized.press_left, 1);
        assert_eq!(normalized.release_left, 0);
        assert_eq!(normalized.press_right, 10);
        assert_eq!(normalized.release_right, 9);
        assert_eq!(normalized.rt_interval_left, 1);
        assert_eq!(normalized.rt_interval_right, 5);
        assert_eq!(normalized.haptic_left, 5);
    }

    #[test]
    fn refuses_wrong_channel_and_wrong_block() {
        // Canal errado: eco de 0xC3 não é o bloco 0x9F.
        let mut report = report_with(&[(58, 7)]);
        report[0] = 0xC3;
        assert_eq!(
            parse_magnetic_params(&report),
            Err(Error::UnexpectedOpcode {
                expected: 0x9F,
                found: 0xC3,
            })
        );

        // Bloco errado: tamanho que não é 64.
        let short = [0u8; 63];
        assert_eq!(
            parse_magnetic_params_slice(&short),
            Err(Error::ReportLength(63))
        );

        // `parse_sides` também recusa o eco errado.
        let mut wrong = [0u8; REPORT_LEN];
        wrong[0] = 0xC4;
        wrong[1] = 3;
        wrong[2] = 2;
        assert_eq!(
            parse_sides(0xC3, &wrong, 1),
            Err(Error::UnexpectedOpcode {
                expected: 0xC3,
                found: 0xC4,
            })
        );

        // `Side::Both` não é um lado único na leitura.
        let params = MagneticParams {
            haptic_left: 0,
            haptic_right: 0,
            level_auto_report: false,
            release_left: 0,
            release_right: 0,
            press_left: 3,
            press_right: 3,
            rt_enabled_left: false,
            rt_enabled_right: false,
            rt_interval_left: 2,
            rt_interval_right: 2,
        };
        assert!(matches!(params.side(Side::Both), Err(Error::Malformed(_))));
    }

    #[test]
    fn get_frame_uses_the_all_params_opcode() {
        let frame = get_magnetic_params().expect("0x9F");
        assert_eq!(frame.opcode(), 0x9F);
        assert_eq!(frame.report()[1..8], [0, 0, 0, 0, 0, 0, frame.report()[7]]);
        frame.verify_checksum().expect("checksum");
    }
}
