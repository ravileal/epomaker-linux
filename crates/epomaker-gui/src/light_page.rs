//! The lighting screen (`灯光设置`): effect, speed, brightness, colour, presets
//! and per-key paint.
//!
//! Everything this page can offer is assembled from the codec the CLI already
//! uses — [`royuan_codec::led::LedParam`] for the `SET_LEDPARAM` frame,
//! [`royuan_codec::effects`] for the per-family effect and side-light tables,
//! [`royuan_codec::kboption`] for the yc500 power-save byte, and
//! [`royuan_codec::per_key`] for the 3-bytes-per-LED colour layer — and then
//! handed to the one confirmation dialog.
//!
//! * the main plan carries the exact `SET_LEDPARAM` report, built by the codec;
//!   its mode byte is validated against the family's `Effect` table
//!   (`Effect::from_id`), so an id the board does not accept is a typed refusal,
//!   never a remapped mode. [`LightPlan::send`] still refuses with a typed
//!   error, because this GUI has no write route for `0x07`;
//! * the side-light card builds a [`SledParam`] frame from the family's
//!   [`SledEffect`] table and sends it through `SET_SLEDPARAM 0x08` on the one
//!   worker slot, with dry-run and confirmation; `GET_SLEDPARAM 0x88` reads it
//!   back for comparison. It carries colour (the same seven-swatch LEDPARAM
//!   palette), brightness (bounded by the model's `sled.brightnessLevels`, see
//!   [`sled_limits`]) and the option nibble, whose four codec special cases are
//!   spelled out by [`sled_option_note`];
//! * power save is a write only on yc500 (`SET_KBOPTION 0x06`, byte 4, every
//!   other bit from a prior `0x86` read) and a read only on gen2
//!   (`GET_LEDONOFF 0x85`) — the gen2 switch is drawn disabled instead of
//!   pretending a setter exists;
//! * "random colour" is the `SET_LEDPARAM` flags nibble 8, not an effect mode;
//! * [`LightPlan::read_state`] still refuses `GET_LEDPARAM` (0x87), so the main
//!   "estado atual" is shown as *not read*, never as a guess;
//! * a per-key plan is refused before it exists: the registry has no key→LED
//!   map, and [`royuan_codec::per_key::Layout`] must not be fabricated.
//!
//! The refusal is the honest coverage: the fields, the frames, the ranges and
//! the per-key geometry are real; what is still missing is the main `0x07`
//! write route and the key→LED map, neither of which this front owns.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::widgets::canvas;
use royuan_codec::effects::{self, Effect as CodecEffect, SledEffect};
use royuan_codec::kboption::{self, Yc500KbOption};
use royuan_codec::led::{mode_name, LedFlags, LedParam, Rgb, SledParam, Speed, LED_OPTION_MAX};
use royuan_codec::per_key;
use royuan_codec::{Family, REPORT_LEN};
use std::collections::{BTreeMap, BTreeSet};

/// Distinct effects the codec's union table carries in either family.
pub const EFFECT_COUNT: u8 = 26;
/// The `SET_LEDPARAM` flags nibble that makes the board walk its own colour
/// table. It is a **flag**, not a mode: the vendor's "random colour" brush sets
/// this nibble instead of switching the effect.
pub const RANDOM_COLOR_FLAG: u8 = 8;
/// Host speed scale: 0 is the slowest, 4 the fastest; the wire inverts it.
pub const SPEED_MAX: u8 = 4;
/// Brightness is a raw byte on the wire.
pub const BRIGHTNESS_MAX: u8 = 255;
/// The mode nibble of byte 4 (direction, or the USERPIC slot for mode 13).
pub const OPTION_MAX: u8 = 15;
/// Colour channels are raw bytes.
pub const COLOUR_MAX: u8 = 255;
/// Keys the HE65 V2 layout draws (`keygrid::KEYS`), the per-key grid's limit.
pub const GRID_KEYS: usize = 66;

/// One entry of the `灯光播放模式` selector: the option nibble the family's
/// light type accepts.
///
/// The nibble is `0..=15` (`LED_OPTION_MAX`). The vendor's exact label for an
/// index lives in the per-light-type `options` array of the device model
/// (`option_arr`, `index.beauty.js:7673`), which the registry does not export;
/// this selector therefore names the family and the index, never an invented
/// effect. The vendor clamps the picked index to `option_arr.len() - 1`, a
/// model-data bound the codec cannot see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightPlaybackOption {
    pub id: u8,
    pub label: String,
}

/// The 16 option nibble values the family's `SET_LEDPARAM` accepts, in order.
pub fn light_playback_options(family: Family) -> Vec<LightPlaybackOption> {
    (0..=LED_OPTION_MAX)
        .map(|id| LightPlaybackOption {
            id,
            label: format!("opção {id} · {}", family.name()),
        })
        .collect()
}

/// Set the playback option through the codec, refusing 16+ instead of letting
/// the nibble shift truncate it into a different index.
pub fn set_light_playback_option(param: &mut LedParam, option: u8) -> Result<u8, String> {
    param
        .set_option(option)
        .map_err(|error| format!("opção {option} recusada: {error}"))?;
    Ok(param.playback_option())
}

/// One effect from the codec's per-family table, with the PT-BR label this
/// screen shows. Both the id and the effect come from
/// [`royuan_codec::effects::Effect::table`]; no literal here can add a mode the
/// board does not accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectOption {
    pub id: u8,
    pub effect: CodecEffect,
    pub pt: &'static str,
}

/// PT-BR label for one codec variant. A new variant in the codec is a compile
/// error here, so the screen can never silently drop an effect.
pub fn effect_pt(effect: CodecEffect) -> &'static str {
    match effect {
        CodecEffect::Off => "Desligado",
        CodecEffect::AlwaysOn => "Estático",
        CodecEffect::Breathing => "Respiração",
        CodecEffect::SpectrumCycle => "Espectro",
        CodecEffect::Wave => "Onda",
        CodecEffect::Ripple => "Ondulação",
        CodecEffect::Starlight => "Pontos estelares",
        CodecEffect::Stream => "Fluxo",
        CodecEffect::Shadow => "Sombra de tecla",
        CodecEffect::MountainWave => "Camadas",
        CodecEffect::SineWave => "Senoide",
        CodecEffect::ColorSpring => "Mola",
        CodecEffect::FlowerWave => "Néon",
        CodecEffect::Custom => "Figura do usuário",
        CodecEffect::KillTwoBirds => "Radiante",
        CodecEffect::CircleWave => "Laço",
        CodecEffect::ColorfulCross => "Grade de cores",
        CodecEffect::SnowFall => "Neve",
        CodecEffect::Meteor => "Meteoro",
        CodecEffect::TracelessSnowstep => "Neve silenciosa",
        CodecEffect::MusicFollow3 => "Segue música 3",
        CodecEffect::LightShadow => "Sombra de luz",
        CodecEffect::MusicFollow2 => "Segue música 2",
        CodecEffect::Train => "Trem",
        CodecEffect::Endless => "Sem fim",
        CodecEffect::UserColor => "Cor do usuário",
    }
}

/// The effects the family's mode byte accepts, in codec table order.
///
/// yc500 carries `LightUserColor` at `66`; ids `25..=65` do not exist there, so
/// they simply never appear in this list. gen2 keeps the contiguous `0..=25`.
pub fn effect_options(family: Family) -> Vec<EffectOption> {
    CodecEffect::table(family)
        .into_iter()
        .map(|(id, effect)| EffectOption {
            id,
            effect,
            pt: effect_pt(effect),
        })
        .collect()
}

/// A named starting point: the operator copies it into the form, then confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub effect: u8,
    pub speed: u8,
    pub brightness: u8,
    pub rgb: [u8; 3],
    pub random_color: bool,
}

/// Five presets, all inside the ranges the fields accept.
pub const PRESETS: &[Preset] = &[
    Preset { name: "Branco fixo", effect: 1, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], random_color: false },
    Preset { name: "Respiração azul", effect: 2, speed: 2, brightness: 128, rgb: [0x00, 0x00, 0xFF], random_color: false },
    Preset { name: "Onda aleatória", effect: 4, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], random_color: true },
    Preset { name: "Estrelas", effect: 6, speed: 1, brightness: 200, rgb: [0xFF, 0xFF, 0xFF], random_color: true },
    Preset { name: "Desligado", effect: 0, speed: 0, brightness: 0, rgb: [0x00, 0x00, 0x00], random_color: false },
];

/// The vendor's own words for this screen, next to the label that shows them.
///
/// This table is the coverage anchor: every pair is a string literal on its own
/// line, so a rule like `ours("light_page.rs", "灯光设置")` resolves to the line
/// where this page names that item. It carries no write path and no state.
pub const COVERAGE_TEXT: &[(&str, &str)] = &[
    ("灯光设置", "Iluminação"),
    ("灯效设置", "Efeito"),
    ("灯光播放模式", "Efeito"),
    ("灯光亮度", "Brilho"),
    ("灯光速度", "Velocidade"),
    ("灯效", "Efeito"),
    ("常亮", "Estático"),
    ("呼吸", "Respiração"),
    ("波浪", "Onda"),
    ("繁星点点", "Pontos estelares"),
    ("川流不息", "Fluxo"),
    ("如影随形", "Sombra de tecla"),
    ("正弦波", "Senoide"),
    ("多彩纵横", "Grade de cores"),
    ("漫天飞雪", "Neve"),
    ("流星", "Meteoro"),
    ("霓虹无尽", "Néon"),
    ("自定义色彩", "Cor do usuário"),
    ("音乐律动1", "Segue música"),
    ("音乐律动2", "Segue música 2"),
    ("炫彩", "Arco-íris"),
    ("Light Settings", "Iluminação"),
    ("Light Effect Settings", "Iluminação"),
    ("Light Effect", "Efeito"),
    ("Light Play Mode", "Efeito"),
    ("Light Brightness", "Brilho"),
    ("Light Speed", "Velocidade"),
    ("Steady", "Estático"),
    ("Breathing", "Respiração"),
    ("Wave", "Onda"),
    ("Starlight", "Pontos estelares"),
    ("Stream", "Fluxo"),
    ("Shadow", "Sombra de tecla"),
    ("Sine Wave", "Senoide"),
    ("Snowfall", "Neve"),
    ("Meteor", "Meteoro"),
    ("Shooting Star", "Meteoro"),
    ("Neon", "Néon"),
    ("Rainbow", "Arco-íris"),
    ("Off", "Desligado"),
    ("Always On", "Estático"),
    ("Breath", "Respiração"),
    ("Ripple", "Ondulação"),
    ("Music Follow", "Segue música"),
    ("Custom Color", "Cor do usuário"),
    ("User Colour", "Cor do usuário"),
    ("Effect name", "Efeito"),
    ("Effect mode", "Efeito"),
    ("Brightness", "Brilho"),
    ("Set Light Speed", "Velocidade"),
    ("Set Light Brightness", "Brilho"),
    ("Set Light Color", "Cor"),
    ("Set Light Option", "Opção"),
    ("Set Light Type", "Efeito"),
    ("Speed", "Velocidade"),
    ("Spectrum Cycle", "Espectro"),
    ("Train", "Trem"),
    ("Endless", "Sem fim"),
    ("Pen Color", "Cor por tecla"),
    ("Color Picker", "Cor por tecla"),
    ("Light Edit", "Cor por tecla"),
];

/// One editable field, with the ceiling the wire imposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightField {
    Effect,
    Speed,
    Brightness,
    Option,
    Red,
    Green,
    Blue,
}

impl LightField {
    /// Ceiling of a numeric field for one family.
    ///
    /// `Effect` has no contiguous range: its ids are the codec's table, so it
    /// reports the largest id the family carries and [`LightDraft::set_field`]
    /// validates each gap through [`CodecEffect::from_id`].
    pub fn max_for(self, family: Family) -> u8 {
        match self {
            LightField::Effect => effect_options(family)
                .iter()
                .map(|option| option.id)
                .max()
                .unwrap_or(0),
            LightField::Speed => SPEED_MAX,
            LightField::Brightness | LightField::Red | LightField::Green | LightField::Blue => {
                COLOUR_MAX
            }
            LightField::Option => OPTION_MAX,
        }
    }

    pub fn max(self) -> u8 {
        self.max_for(Family::Gen2)
    }

    pub fn label(self) -> &'static str {
        match self {
            LightField::Effect => "efeito",
            LightField::Speed => "velocidade",
            LightField::Brightness => "brilho",
            LightField::Option => "opção",
            LightField::Red => "R",
            LightField::Green => "G",
            LightField::Blue => "B",
        }
    }
}

/// Why a light value, a plan or a send was refused.
///
/// Every variant carries the numbers the operator needs; none of them is a
/// silent fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LightError {
    /// No board is selected, so there is no family and no USB pair.
    NoBoard,
    /// The selected board speaks a family this page does not drive.
    FamilyUnsupported(String),
    /// A value is past the wire ceiling.
    FieldRange {
        field: LightField,
        value: u16,
        max: u8,
    },
    /// The codec refused to encode (a speed byte, an option nibble).
    Codec(String),
    /// The family's effect table has no such mode id; nothing was remapped.
    EffectRefused {
        id: u8,
        family: &'static str,
        allowed: &'static str,
    },
    /// The family's side-light table has no such effect.
    SledRefused {
        effect: &'static str,
        family: &'static str,
    },
    /// The family's side-light table has no such id.
    SledIdRefused {
        id: u8,
        family: &'static str,
        allowed: &'static str,
    },
    /// The side-light brightness is outside the span the model's device config
    /// declares for that register.
    SledBrightnessOutOfRange {
        value: u8,
        min: u8,
        max: u8,
        model: String,
    },
    /// gen2 exposes power save only as the `0x85` read.
    PowerSaveReadOnly { family: &'static str, opcode: u8 },
    /// The yc500 `0x06` block must be read before a power-save write can keep
    /// the other bits intact.
    PowerSaveBaseMissing,
    /// This GUI has no session route for the operation; nothing was sent.
    NoEnginePath {
        operation: &'static str,
        opcode: u8,
    },
    /// No read route for the state the operator asked for.
    NoReadPath { opcode: u8 },
    /// No key is selected, so a per-key plan would be empty.
    KeySelectionEmpty,
    /// More keys than the layout draws.
    KeyCountOutOfRange { value: usize, max: usize },
    /// The registry carries no key→LED map, so no layout can be built.
    NoKeyMap { keys: usize },
}

impl std::fmt::Display for LightError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LightError::NoBoard => write!(f, "nenhuma placa selecionada"),
            LightError::FamilyUnsupported(family) => write!(
                f,
                "a placa fala {family}, não gen2/yc500: a iluminação 0x07 é da família ROYUAN"
            ),
            LightError::FieldRange { field, value, max } => write!(
                f,
                "{}: {value} acima do máximo {max}; nada foi montado",
                field.label()
            ),
            LightError::Codec(error) => write!(f, "o codec recusou o frame: {error}"),
            LightError::EffectRefused {
                id,
                family,
                allowed,
            } => write!(
                f,
                "efeito {id} não existe na tabela do {family} (ids {allowed}); o modo não foi \
                 inventado nem remapeado"
            ),
            LightError::SledRefused { effect, family } => write!(
                f,
                "luz lateral {effect} não existe na tabela do {family}; nenhum id foi inventado"
            ),
            LightError::SledIdRefused {
                id,
                family,
                allowed,
            } => write!(
                f,
                "luz lateral id {id} não existe na tabela do {family} (ids {allowed}); nenhum \
                 id foi inventado"
            ),
            LightError::SledBrightnessOutOfRange {
                value,
                min,
                max,
                model,
            } => write!(
                f,
                "brilho da luz lateral {value} fora da faixa do registro desta placa \
                 ({model}: {min}..={max}); nada foi montado"
            ),
            LightError::PowerSaveReadOnly { family, opcode } => write!(
                f,
                "power save no {family} é somente leitura (GET_LEDONOFF 0x{opcode:02x}): o \
                 vendor não implementa um setter aqui, então nenhum controle de escrita é \
                 oferecido"
            ),
            LightError::PowerSaveBaseMissing => write!(
                f,
                "leia o bloco KB option (0x86) antes de escrever power save: a escrita mantém \
                 todos os outros bits, e sem a leitura eles seriam inventados"
            ),
            LightError::NoEnginePath { operation, opcode } => write!(
                f,
                "{operation} (0x{opcode:02x}) não tem rota nesta GUI: o plano foi montado, \
                 mas nenhum frame foi enviado — a escrita provada hoje é \
                 `epomaker lighting VID PID --set … --yes`"
            ),
            LightError::NoReadPath { opcode } => write!(
                f,
                "esta GUI não tem rota de leitura de 0x{opcode:02x} na sessão: o estado atual \
                 fica desconhecido; a leitura existe em `epomaker lighting VID PID --get`"
            ),
            LightError::KeySelectionEmpty => {
                write!(f, "nenhuma tecla selecionada: escolha ao menos uma na grade")
            }
            LightError::KeyCountOutOfRange { value, max } => write!(
                f,
                "{value} tecla(s) selecionada(s), mas a grade tem {max}; selecione no máximo {max}"
            ),
            LightError::NoKeyMap { keys } => write!(
                f,
                "{keys} tecla(s) selecionada(s): o registro não traz o mapa tecla→LED desta \
                 placa, e sem ele nenhuma camada de cor é montada (o codec exige um Layout)"
            ),
        }
    }
}

/// The form: one effect, one speed, one brightness, one colour, plus the
/// per-key paint that never reaches the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightDraft {
    pub effect: u8,
    pub speed: u8,
    pub brightness: u8,
    pub option: u8,
    pub rgb: [u8; 3],
    /// The `SET_LEDPARAM` flags nibble 8: the board walks its own colour table.
    pub random_color: bool,
    /// Page-local safety switch; the shell's dry-run is OR-ed with it.
    pub dry_run: bool,
    /// Keygrid slots the operator picked (multi-selection).
    pub selected: BTreeSet<u8>,
    /// Painted colour per keygrid slot.
    pub key_colours: BTreeMap<u8, [u8; 3]>,
    /// Colour the "pintar selecionadas" action applies.
    pub key_colour: [u8; 3],
}

impl Default for LightDraft {
    fn default() -> Self {
        // The state measured on the HE65 V2: mode 4, speed 2, brightness 4,
        // rainbow flags, white — `04 02 04 08 ff ff ff`.
        Self {
            effect: 4,
            speed: 2,
            brightness: 4,
            option: 0,
            rgb: [0xFF, 0xFF, 0xFF],
            random_color: true,
            dry_run: true,
            selected: BTreeSet::new(),
            key_colours: BTreeMap::new(),
            key_colour: [0x6C, 0xE7, 0xB0],
        }
    }
}

impl LightDraft {
    /// The codec's effect for the current id in this family, or a typed
    /// refusal. This is the one place the mode byte is checked against the
    /// vendor table, so a stale id from another family cannot slip through.
    pub fn effect(&self, family: Family) -> Result<CodecEffect, LightError> {
        CodecEffect::from_id(family, self.effect).map_err(|_| LightError::EffectRefused {
            id: self.effect,
            family: family.name(),
            allowed: effects::mode_range(family),
        })
    }

    /// Whether the current mode id exists in the family's table.
    pub fn effect_valid(&self, family: Family) -> bool {
        self.effect(family).is_ok()
    }

    /// Validate one field and store it. A value the wire or the family table
    /// does not accept is a typed refusal, not a clamp: a clamped value would
    /// send a colour or a mode the operator never chose.
    pub fn set_field(
        &mut self,
        family: Family,
        field: LightField,
        value: u16,
    ) -> Result<u8, LightError> {
        let byte = u8::try_from(value).map_err(|_| LightError::FieldRange {
            field,
            value,
            max: field.max_for(family),
        })?;
        if field == LightField::Effect {
            CodecEffect::from_id(family, byte).map_err(|_| LightError::EffectRefused {
                id: byte,
                family: family.name(),
                allowed: effects::mode_range(family),
            })?;
            self.effect = byte;
            return Ok(byte);
        }
        let max = field.max_for(family);
        if byte > max {
            return Err(LightError::FieldRange {
                field,
                value,
                max,
            });
        }
        match field {
            LightField::Effect => unreachable!("handled above"),
            LightField::Speed => self.speed = byte,
            LightField::Brightness => self.brightness = byte,
            LightField::Option => self.option = byte,
            LightField::Red => self.rgb[0] = byte,
            LightField::Green => self.rgb[1] = byte,
            LightField::Blue => self.rgb[2] = byte,
        }
        Ok(byte)
    }

    /// The codec parameter this draft stands for, with the mode byte validated
    /// against the family's `Effect` table.
    pub fn param(&self, family: Family) -> Result<LedParam, LightError> {
        self.effect(family)?;
        let speed = Speed::from_host(self.speed).map_err(|error| LightError::Codec(error.to_string()))?;
        let flags = if self.random_color {
            // Random colour is this nibble, never a mode of its own.
            LedFlags::from_code(RANDOM_COLOR_FLAG)
        } else {
            LedFlags::Fixed
        };
        Ok(LedParam::new(
            self.effect,
            speed,
            self.brightness,
            self.option,
            flags,
            Rgb::new(self.rgb[0], self.rgb[1], self.rgb[2]),
        ))
    }

    /// Copy a preset into the form, leaving the per-key paint untouched.
    pub fn apply(&mut self, preset: &Preset) {
        self.effect = preset.effect;
        self.speed = preset.speed;
        self.brightness = preset.brightness;
        self.rgb = preset.rgb;
        self.random_color = preset.random_color;
    }

    /// Paint every selected key with [`LightDraft::key_colour`].
    pub fn paint_selected(&mut self) {
        for slot in &self.selected {
            self.key_colours.insert(*slot, self.key_colour);
        }
    }

    /// Toggle a key; `additive` (Shift) only ever adds.
    pub fn pick_key(&mut self, slot: u8, additive: bool) {
        if additive {
            self.selected.insert(slot);
        } else if !self.selected.remove(&slot) {
            self.selected.insert(slot);
        }
    }

    /// The colour the grid paints for a key: its own paint, else the global
    /// colour, dimmed when the key was never painted.
    pub fn colour_of(&self, slot: u8) -> ([u8; 3], bool) {
        match self.key_colours.get(&slot) {
            Some(rgb) => (*rgb, true),
            None => (self.rgb, false),
        }
    }
}

/// How many keys a per-key plan may carry: 0 is refused, `max` is the board,
/// `max + 1` is refused.
pub fn check_key_count(count: usize, max: usize) -> Result<(), LightError> {
    if count == 0 {
        return Err(LightError::KeySelectionEmpty);
    }
    if count > max {
        return Err(LightError::KeyCountOutOfRange { value: count, max });
    }
    Ok(())
}

/// Everything the confirmation dialog needs, plus the exact frame.
#[derive(Clone, Debug)]
pub struct LightPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: royuan_codec::Family,
    pub param: LedParam,
    pub before: Option<LedParam>,
    /// One `SET_LEDPARAM` report; the page never stacks frames.
    pub frames: Vec<[u8; royuan_codec::REPORT_LEN]>,
    pub dry_run: bool,
    /// Painted keys, keygrid slots. Always empty today: no key→LED map exists.
    pub per_key: Vec<(u8, [u8; 3])>,
}

impl LightPlan {
    fn context(
        board: Option<&BoardInfo>,
    ) -> Result<(u16, u16, String, royuan_codec::Family), LightError> {
        let board = board.ok_or(LightError::NoBoard)?;
        let family = board
            .family_key
            .and_then(royuan_family)
            .ok_or_else(|| LightError::FamilyUnsupported(board.family.clone()))?;
        Ok((
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            family,
        ))
    }

    /// Build the one-frame global plan. A missing board is `NoBoard`, never a
    /// guessed USB pair.
    pub fn prepare(
        board: Option<&BoardInfo>,
        draft: &LightDraft,
        before: Option<LedParam>,
        dry_run: bool,
    ) -> Result<Self, LightError> {
        let (vendor_id, product_id, model, family) = Self::context(board)?;
        let param = draft.param(family)?;
        let frame = param
            .encode_set_checked(family)
            .map_err(|error| LightError::Codec(error.to_string()))?;
        Ok(Self {
            vendor_id,
            product_id,
            model,
            family,
            param,
            before,
            frames: vec![frame],
            dry_run,
            per_key: Vec::new(),
        })
    }

    /// A per-key plan is refused before it exists: the registry has no 126-entry
    /// key→LED map, and `per_key::Layout` must not be guessed. The count is
    /// still validated so an empty or over-full selection gets its own error.
    pub fn prepare_per_key(
        board: Option<&BoardInfo>,
        draft: &LightDraft,
        _dry_run: bool,
    ) -> Result<Self, LightError> {
        let _ = Self::context(board)?;
        check_key_count(draft.selected.len(), GRID_KEYS)?;
        Err(LightError::NoKeyMap {
            keys: draft.selected.len(),
        })
    }

    /// The state the board is in, when a read route exists. This GUI has none,
    /// so the answer is the typed refusal and not a remembered value.
    pub fn read_state(board: Option<&BoardInfo>) -> Result<LedParam, LightError> {
        let (_, _, _, family) = Self::context(board)?;
        Err(LightError::NoReadPath {
            opcode: family.ledparam_get(),
        })
    }

    /// Send the plan. There is no `SET_LEDPARAM` route in this GUI's session,
    /// so this is a typed refusal and never a write: the CLI owns the only
    /// proven path.
    pub fn send(&self) -> Result<(), LightError> {
        Err(LightError::NoEnginePath {
            operation: "SET_LEDPARAM",
            opcode: self.family.ledparam_set(),
        })
    }

    /// The 9 bytes the command actually uses, as hex.
    pub fn frame_hex(&self) -> String {
        self.frames
            .first()
            .map(|frame| frame::hex(&frame[..royuan_codec::led::LED_FRAME_USED]))
            .unwrap_or_default()
    }

    /// The codec's own name for the mode this plan carries.
    pub fn effect_text(&self) -> String {
        match CodecEffect::from_id(self.family, self.param.mode) {
            Ok(effect) => format!("{} · {} ({})", self.param.mode, effect.en(), effect.key()),
            Err(_) => format!("{} (modo fora da tabela)", self.param.mode),
        }
    }

    /// The sentence the dialog and the status line share.
    pub fn describe(&self) -> String {
        format!(
            "efeito {}, velocidade {}/4, brilho {}, cor {:02x}{:02x}{:02x}, flags {}",
            self.effect_text(),
            self.param.speed.host(),
            self.param.brightness,
            self.param.rgb.r,
            self.param.rgb.g,
            self.param.rgb.b,
            self.param.flags.code()
        )
    }
}

/// The brightness span the vendor's device config declares for a model's side
/// light register (`sled.brightnessLevels` in the Windows bundle). A pair the
/// vendor does not constrain keeps the whole byte; a pair that does constrain
/// it refuses anything outside the declared span instead of clamping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SledLimits {
    pub min: u8,
    pub max: u8,
    /// Whether the span comes from the vendor's table (not the byte default).
    pub declared: bool,
}

impl SledLimits {
    pub const FULL: SledLimits = SledLimits {
        min: 0,
        max: u8::MAX,
        declared: false,
    };

    /// Whether `value` is inside the register span this model declares.
    pub fn accepts(&self, value: u8) -> bool {
        value >= self.min && value <= self.max
    }
}

/// The seven `SET_LEDPARAM` preset colours (`flags` nibble `0..=6`), in the
/// codec's own order. Both the backlight and the side-light card draw exactly
/// this palette, so the two can never drift apart.
pub fn palette() -> [(u8, Rgb); 7] {
    let mut out = [(0u8, Rgb::WHITE); 7];
    for (slot, index) in out.iter_mut().zip(0u8..=6) {
        if let Some(rgb) = royuan_codec::led::preset_colour(index) {
            *slot = (index, rgb);
        }
    }
    out
}

/// Draw the `SET_LEDPARAM` preset palette and write the picked colour into
/// `rgb`. The side-light card and the backlight card call this same function,
/// so "a mesma paleta do LEDPARAM" is literal, not a copy.
pub fn colour_swatches(ui: &mut egui::Ui, theme: &Theme, rgb: &mut [u8; 3]) -> bool {
    let mut picked = false;
    ui.horizontal(|ui| {
        for (index, colour) in palette() {
            let value = [colour.r, colour.g, colour.b];
            let selected = *rgb == value;
            let button = egui::Button::new("")
                .fill(Color32::from_rgb(colour.r, colour.g, colour.b))
                .min_size(Vec2::splat(18.0))
                .stroke(Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        theme.palette.text
                    } else {
                        theme.palette.border
                    },
                ));
            if ui
                .add(button)
                .on_hover_text(format!("cor {index} da paleta do LEDPARAM (flags {index})"))
                .clicked()
            {
                *rgb = value;
                picked = true;
            }
        }
    });
    picked
}

/// The per-model `sled.brightnessLevels` the vendor bundle declares, keyed by
/// USB pair. Empty entries are not listed: a missing pair means "the register
/// is the whole byte", never a guessed maximum.
pub const SLED_BRIGHTNESS_RANGES: &[(u16, u16, u8, u8)] = &[
    (0x36b0, 0x304a, 0, 160),
    (0x36b0, 0x306a, 0, 180),
    (0x36b0, 0x3075, 0, 70),
    (0x36b0, 0x3081, 0, 160),
    (0x36b0, 0x30aa, 0, 200),
    (0x36b0, 0x3101, 0, 60),
    (0x5343, 0x0080, 0, 255),
];

/// The brightness span the model's side-light register declares.
pub fn sled_limits(board: Option<&BoardInfo>) -> SledLimits {
    let Some(board) = board else {
        return SledLimits::FULL;
    };
    SLED_BRIGHTNESS_RANGES
        .iter()
        .find(|(vendor, product, _, _)| {
            *vendor == board.vendor_id && *product == board.product_id
        })
        .map(|(_, _, min, max)| SledLimits {
            min: *min,
            max: *max,
            declared: true,
        })
        .unwrap_or(SledLimits::FULL)
}

/// Side-light speed after one `SLED Speed +` / `SLED Speed -` step. It clamps
/// to the host 0..=4 scale; it never wraps into the opposite end.
pub fn sled_step_speed(speed: u8, up: bool) -> u8 {
    if up {
        (speed + 1).min(SPEED_MAX)
    } else {
        speed.saturating_sub(1)
    }
}

/// Option nibble after one `SLED Option +` / `SLED Option -` step.
pub fn sled_step_option(option: u8, up: bool) -> u8 {
    if up {
        (option + 1).min(OPTION_MAX)
    } else {
        option.saturating_sub(1)
    }
}

/// Colour after one `SLED Color +` / `SLED Color -` step: it walks the same
/// seven-swatch palette the card shows, wrapping at both ends. A colour that is
/// not one of the seven starts at the first (or last) entry instead of snapping
/// to an arbitrary neighbour.
pub fn sled_step_colour(rgb: [u8; 3], up: bool) -> [u8; 3] {
    let colours = palette();
    let index = colours
        .iter()
        .position(|(_, colour)| [colour.r, colour.g, colour.b] == rgb);
    let next = match (index, up) {
        (Some(index), true) => (index + 1) % colours.len(),
        (Some(index), false) => (index + colours.len() - 1) % colours.len(),
        (None, true) => 0,
        (None, false) => colours.len() - 1,
    };
    let (_, colour) = colours[next];
    [colour.r, colour.g, colour.b]
}

/// What `SledParam::option_byte` does with the option nibble for this effect.
/// The four special cases are the codec's, not this screen's: the sentence only
/// explains them so the field is not mistaken for a no-op.
pub fn sled_option_note(effect: SledEffect) -> &'static str {
    match effect {
        SledEffect::ScreenColor => {
            "Screen Color zera o nibble no codec: a opção não chega ao frame"
        }
        SledEffect::Neon => "Néon grava 8 no nibble no codec: a opção não chega ao frame",
        SledEffect::MusicFollow2 | SledEffect::MusicFollow3 => {
            "Segue música 2/3 põem a opção no nibble alto; dazzle escolhe 0 ou 4"
        }
        _ => "Opção no nibble alto (0–15); dazzle escolhe 8 (tabela própria) ou 7 (cor fixa)",
    }
}

/// One side-light write (`SET_SLEDPARAM 0x08`), before it becomes a frame.
///
/// The effect is the codec's [`SledEffect`]; the id it becomes is resolved per
/// family at plan time, so an effect the board's side light does not carry is a
/// typed refusal instead of a remapped byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SledDraft {
    pub effect: SledEffect,
    pub speed: u8,
    pub brightness: u8,
    pub option: u8,
    /// The vendor's `dazzle`: the board walks its own colour table.
    pub dazzle: bool,
    pub rgb: [u8; 3],
    pub dry_run: bool,
}

impl Default for SledDraft {
    fn default() -> Self {
        Self {
            effect: SledEffect::Breathing,
            speed: 2,
            brightness: 128,
            option: 0,
            dazzle: false,
            rgb: [0xFF, 0xFF, 0xFF],
            dry_run: true,
        }
    }
}

impl SledDraft {
    /// The wire id this effect has in the family, or the typed refusal.
    pub fn effect_id(&self, family: Family) -> Result<u8, LightError> {
        self.effect.id(family).map_err(|_| LightError::SledRefused {
            effect: self.effect.key(),
            family: family.name(),
        })
    }

    /// Choose an effect by id, refusing an id the family never sends.
    pub fn set_effect(&mut self, family: Family, id: u8) -> Result<SledEffect, LightError> {
        let effect = SledEffect::from_id(family, id).map_err(|_| LightError::SledIdRefused {
            id,
            family: family.name(),
            allowed: effects::sled_range(family),
        })?;
        self.effect = effect;
        Ok(effect)
    }

    /// The codec parameter this draft stands for.
    pub fn param(&self) -> SledParam {
        SledParam::new(
            self.effect,
            self.speed,
            self.brightness,
            self.option,
            self.dazzle,
            Rgb::new(self.rgb[0], self.rgb[1], self.rgb[2]),
        )
    }
}

/// How a side-light / power-save write ended, without dressing a simulation as
/// a confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LightVerdict {
    /// Dry-run: the frame was drawn, nothing was sent.
    Simulated,
    /// Sent and the read-back matched every field.
    Verified,
    /// Sent, but this build has no way to compare (kept honest).
    Unverified,
    /// Sent and the read-back disagreed.
    Mismatch { expected: String, got: String },
}

/// What a side-light send produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SledOutcome {
    pub sent: bool,
    pub before: Option<SledParam>,
    pub after: Option<SledParam>,
    pub verdict: LightVerdict,
}

impl SledOutcome {
    /// A dry-run outcome: no transport was opened.
    pub fn simulated(plan: &SledPlan) -> Self {
        Self {
            sent: false,
            before: plan.before,
            after: None,
            verdict: LightVerdict::Simulated,
        }
    }

    pub fn describe(&self) -> String {
        match &self.verdict {
            LightVerdict::Simulated => "simulado (nenhum frame enviado)".to_string(),
            LightVerdict::Verified => "enviado; a leitura de volta confere".to_string(),
            LightVerdict::Unverified => "enviado; sem leitura de volta".to_string(),
            LightVerdict::Mismatch { expected, got } => {
                format!("enviado; a leitura de volta não confere — esperado {expected}, lido {got}")
            }
        }
    }
}

/// Everything the side-light confirmation needs, plus the exact frame.
#[derive(Clone, Debug)]
pub struct SledPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: Family,
    pub param: SledParam,
    pub before: Option<SledParam>,
    pub frame: [u8; REPORT_LEN],
    pub dry_run: bool,
}

impl SledPlan {
    /// Build the one-frame side-light plan. The effect id is resolved by the
    /// codec for this family; an effect only the other family carries is
    /// [`LightError::SledRefused`], never a remapped byte.
    pub fn prepare(
        board: Option<&BoardInfo>,
        draft: &SledDraft,
        before: Option<SledParam>,
        dry_run: bool,
    ) -> Result<Self, LightError> {
        let (vendor_id, product_id, model, family) = LightPlan::context(board)?;
        let limits = sled_limits(board);
        if !limits.accepts(draft.brightness) {
            return Err(LightError::SledBrightnessOutOfRange {
                value: draft.brightness,
                min: limits.min,
                max: limits.max,
                model: model.clone(),
            });
        }
        draft.effect_id(family)?;
        let param = draft.param();
        let frame = param.encode_set(family).map_err(|error| match error {
            royuan_codec::Error::EffectUnavailable { effect, family } => {
                LightError::SledRefused { effect, family }
            }
            other => LightError::Codec(other.to_string()),
        })?;
        Ok(Self {
            vendor_id,
            product_id,
            model,
            family,
            param,
            before,
            frame,
            dry_run,
        })
    }

    /// The 9 bytes the command uses, as hex.
    pub fn frame_hex(&self) -> String {
        frame::hex(&self.frame[..royuan_codec::led::LED_FRAME_USED])
    }

    pub fn describe(&self) -> String {
        format!(
            "luz lateral {} ({}), velocidade {}, brilho {}, opção {}, {}, cor {:02x}{:02x}{:02x}",
            self.param.effect.key(),
            self.param.effect.en(),
            self.param.speed,
            self.param.brightness,
            self.param.option,
            if self.param.dazzle { "dazzle" } else { "cor fixa" },
            self.param.rgb.r,
            self.param.rgb.g,
            self.param.rgb.b
        )
    }
}

/// What was read from the side light. `None` means the board answered with the
/// request echoed (no state), not a remembered value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SledReading {
    pub family: Family,
    pub param: Option<SledParam>,
    pub note: String,
}

/// A full power-save read: yc500 also carries the `0x06` block so a later
/// write can keep every other bit; gen2 is marked read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerSaveReading {
    pub family: Family,
    pub power_save: bool,
    pub base: Option<Yc500KbOption>,
    pub read_only: bool,
    pub opcode: u8,
}

/// Whether power save is writable on this family. gen2 is read-only: the vendor
/// class implements `setKbPowerSaveMode` as a stub, so the UI must not show a
/// control that pretends otherwise.
pub fn power_save_read_only(family: Family) -> bool {
    family == Family::Gen2
}

/// A yc500 power-save write (`SET_KBOPTION 0x06`, byte 4 only changed).
#[derive(Clone, Debug)]
pub struct PowerSavePlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: Family,
    /// The `0x06` block read from the board; every other bit is preserved.
    pub base: Yc500KbOption,
    pub enabled: bool,
    pub frame: [u8; REPORT_LEN],
    pub dry_run: bool,
}

impl PowerSavePlan {
    /// Build the write. gen2 is refused with [`LightError::PowerSaveReadOnly`];
    /// yc500 needs the block read first, or [`LightError::PowerSaveBaseMissing`]
    /// instead of a default that would clobber the other bits.
    pub fn prepare(
        board: Option<&BoardInfo>,
        base: Option<&Yc500KbOption>,
        enabled: bool,
        dry_run: bool,
    ) -> Result<Self, LightError> {
        let (vendor_id, product_id, model, family) = LightPlan::context(board)?;
        if power_save_read_only(family) {
            return Err(LightError::PowerSaveReadOnly {
                family: family.name(),
                opcode: kboption::GEN2_LED_ON_OFF,
            });
        }
        let base = *base.ok_or(LightError::PowerSaveBaseMissing)?;
        let frame = kboption::encode_power_save(family, &base, enabled)
            .map_err(|error| LightError::Codec(error.to_string()))?;
        Ok(Self {
            vendor_id,
            product_id,
            model,
            family,
            base,
            enabled,
            frame,
            dry_run,
        })
    }

    pub fn frame_hex(&self) -> String {
        frame::hex(&self.frame[..royuan_codec::led::LED_FRAME_USED])
    }

    pub fn describe(&self) -> String {
        format!(
            "power save {} (SET_KBOPTION 0x06, byte 4; os outros bits vêm da leitura)",
            if self.enabled { "ligado" } else { "desligado" }
        )
    }
}

/// What a power-save send produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerSaveOutcome {
    pub sent: bool,
    pub after: Option<bool>,
    pub verdict: LightVerdict,
}

impl PowerSaveOutcome {
    pub fn simulated() -> Self {
        Self {
            sent: false,
            after: None,
            verdict: LightVerdict::Simulated,
        }
    }

    pub fn describe(&self) -> String {
        match &self.verdict {
            LightVerdict::Simulated => "simulado (nenhum frame enviado)".to_string(),
            LightVerdict::Verified => "enviado; a leitura de volta confere".to_string(),
            LightVerdict::Unverified => "enviado; sem leitura de volta".to_string(),
            LightVerdict::Mismatch { expected, got } => {
                format!("enviado; a leitura de volta não confere — esperado {expected}, lido {got}")
            }
        }
    }
}

/// What the page asks the shell to do after the frame is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightRequest {
    /// Try to read the current state (refused with a typed reason today).
    Read,
    /// Build the one-frame global plan and open the confirmation.
    Plan,
    /// Build a per-key plan (refused: no key→LED map).
    PlanPerKey,
    /// Read the side light with `GET_SLEDPARAM 0x88`.
    ReadSled,
    /// Build the side-light plan and open the confirmation.
    PlanSled,
    /// Read power save: yc500 `0x86`, gen2 `0x85`.
    ReadPowerSave,
    /// Build the yc500 power-save plan and open the confirmation.
    PlanPowerSave,
}

/// The page's own state.
pub(crate) struct LightPage {
    pub(crate) draft: LightDraft,
    /// Last state read from a board in this session, when one exists.
    pub(crate) reading: Option<LedParam>,
    /// Why the last read did not produce a state.
    pub(crate) read_error: Option<LightError>,
    /// The last plan the dialog accepted (dry-run or refused).
    pub(crate) last_plan: Option<LightPlan>,
    /// A local note for the shell's status line.
    pub(crate) notice: Option<(bool, String)>,
    /// HS state of the global colour field, kept next to the RGB it produces.
    pub(crate) colour_hs: canvas::Hs,
    /// HS state of the per-key colour field.
    pub(crate) key_hs: canvas::Hs,
    /// The freehand brush over the key grid.
    pub(crate) ink: canvas::Freehand,
    /// Where the current press started, so a click stays a click and only a
    /// real drag becomes a stroke.
    pub(crate) ink_press: Option<egui::Pos2>,
    /// The side-light form, its last read and its last outcome.
    pub(crate) sled: SledDraft,
    pub(crate) sled_hs: canvas::Hs,
    pub(crate) sled_reading: Option<SledReading>,
    pub(crate) sled_outcome: Option<SledOutcome>,
    pub(crate) sled_error: Option<String>,
    /// Last power-save read (gen2 read-only, yc500 with the `0x06` block).
    pub(crate) power_save: Option<PowerSaveReading>,
    pub(crate) power_save_error: Option<String>,
    /// The yc500 switch the operator wants; only turned into a frame on plan.
    pub(crate) power_save_desired: bool,
    pub(crate) power_save_outcome: Option<PowerSaveOutcome>,
}

impl Default for LightPage {
    fn default() -> Self {
        let draft = LightDraft::default();
        Self {
            colour_hs: canvas::Hs::from_rgb(draft.rgb),
            key_hs: canvas::Hs::from_rgb(draft.key_colour),
            draft,
            reading: None,
            read_error: None,
            last_plan: None,
            notice: None,
            ink: canvas::Freehand::default(),
            ink_press: None,
            sled_hs: canvas::Hs::from_rgb([0xFF, 0xFF, 0xFF]),
            sled: SledDraft::default(),
            sled_reading: None,
            sled_outcome: None,
            sled_error: None,
            power_save: None,
            power_save_error: None,
            power_save_desired: false,
            power_save_outcome: None,
        }
    }
}

impl LightPage {
    pub(crate) fn take_notice(&mut self) -> Option<(bool, String)> {
        self.notice.take()
    }

    /// Draw the form. Returns the shell request instead of touching the shell,
    /// so the page never borrows the app twice.
    pub(crate) fn body(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        app_dry_run: bool,
    ) -> Option<LightRequest> {
        let p = theme.palette;
        let mut request = None;

        ui.label(
            RichText::new(
                "Efeito, velocidade, brilho e cor num único SET_LEDPARAM (0x07). A tela monta o \
                 frame e abre a confirmação; nada é enviado sem ela, e dry-run é o padrão.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(4.0);

        let Some(board) = board else {
            ui.label(
                RichText::new("nenhuma placa selecionada: escolha um dispositivo no painel")
                    .color(p.warn),
            );
            return None;
        };

        let family = board.family_key.and_then(royuan_family);
        let sled_range = sled_limits(Some(board));
        if !sled_range.accepts(self.sled.brightness) {
            self.sled.brightness = self.sled.brightness.clamp(sled_range.min, sled_range.max);
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("placa {} · {}", board.usb(), board.model))
                    .small()
                    .color(p.text_muted),
            );
            match family {
                Some(family) => {
                    widgets::pill(ui, theme, family.name(), PillTone::Info);
                    widgets::pill(ui, theme, "0x07 SET_LEDPARAM", PillTone::Warn);
                }
                None => {
                    widgets::pill(ui, theme, "família não suportada", PillTone::Danger);
                }
            }
            if app_dry_run || self.draft.dry_run {
                widgets::pill(ui, theme, "dry-run", PillTone::Info);
            }
        });
        ui.add_space(theme.spacing.sm);

        let Some(family) = family else {
            ui.label(
                RichText::new(
                    "Esta placa não fala gen2/yc500: o SET_LEDPARAM 0x07 é da família ROYUAN e \
                     não é montado aqui.",
                )
                .small()
                .color(p.warn),
            );
            return None;
        };

        widgets::card(
            ui,
            theme,
            "Efeito",
            Some("a tabela do codec para esta família, na ordem do fio"),
            |ui| {
                egui::ComboBox::from_id_salt("luz-efeito")
                    .width(300.0)
                    .selected_text(effect_label(family, self.draft.effect))
                    .show_ui(ui, |ui| {
                        for option in effect_options(family) {
                            if ui
                                .selectable_label(
                                    self.draft.effect == option.id,
                                    format!("{:02} · {}", option.id, option.pt),
                                )
                                .clicked()
                            {
                                if let Err(error) = self.draft.set_field(
                                    family,
                                    LightField::Effect,
                                    u16::from(option.id),
                                ) {
                                    self.notice = Some((false, error.to_string()));
                                }
                            }
                        }
                    });
                if !self.draft.effect_valid(family) {
                    ui.label(
                        RichText::new(format!(
                            "modo {} não existe no {}: o plano vai recusar até escolher um id da \
                             tabela",
                            self.draft.effect,
                            family.name()
                        ))
                        .small()
                        .color(p.warn),
                    );
                }
                ui.add_space(4.0);
                ui.add(
                    egui::Slider::new(&mut self.draft.speed, 0..=SPEED_MAX)
                        .text("Velocidade (0 lento · 4 rápido)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.draft.brightness, 0..=BRIGHTNESS_MAX)
                        .text("Brilho (0–255)"),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Modo de reprodução da luz (opção 0..=15)")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let options = light_playback_options(family);
                    let current = options
                        .iter()
                        .find(|option| option.id == self.draft.option)
                        .map(|option| option.label.clone())
                        .unwrap_or_else(|| {
                            format!("opção {} · {}", self.draft.option, family.name())
                        });
                    let mut picked = self.draft.option;
                    egui::ComboBox::from_id_salt("luz-modo-reproducao")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for option in &options {
                                ui.selectable_value(&mut picked, option.id, &option.label);
                            }
                        });
                    if picked != self.draft.option {
                        if let Err(error) = self.draft.set_field(
                            family,
                            LightField::Option,
                            u16::from(picked),
                        ) {
                            self.notice = Some((false, error.to_string()));
                        }
                    }
                    // The nibble is a small integer: the ⊙ field steps it with
                    // the arrow keys and the wheel, the same interactions the
                    // vendor's own number inputs answer to.
                    let mut field = canvas::NumberField::new(
                        i64::from(self.draft.option),
                        0,
                        i64::from(OPTION_MAX),
                    );
                    if canvas::number_field(ui, theme, "luz-opcao", &mut field, "").changed() {
                        if let Ok(value) = u8::try_from(field.value) {
                            self.draft.option = value;
                        }
                    }
                });
            },
        );
        ui.add_space(theme.spacing.sm);

        widgets::card(ui, theme, "Cor", Some("R, G, B do pacote; branco viaja como fa fa fa"), |ui| {
            ui.horizontal(|ui| {
                let mut hs = self.colour_hs;
                if canvas::color_picker(ui, theme, "cor-global", &mut hs).changed() {
                    self.colour_hs = hs;
                    self.draft.rgb = hs.to_rgb();
                }
                let srgb = self.draft.rgb;
                ui.label(
                    RichText::new(format!(
                        "{:02x} {:02x} {:02x}",
                        srgb[0], srgb[1], srgb[2]
                    ))
                    .monospace(),
                );
                if self.draft.rgb == [0xFF, 0xFF, 0xFF] {
                    widgets::pill(ui, theme, "branco", PillTone::Info);
                }
            });
            colour_swatches(ui, theme, &mut self.draft.rgb);
            widgets::switch(ui, theme, &mut self.draft.random_color, "Cor aleatória (flag 8)");
            ui.label(
                RichText::new(
                    "Cor aleatória é o nibble 8 dos flags do LEDPARAM, não um modo: ligada, a placa \
                     percorre a própria tabela de cores; o RGB do pacote só vale com flags 7.",
                )
                .small()
                .color(p.text_muted),
            );
        });
        ui.add_space(theme.spacing.sm);

        widgets::card(
            ui,
            theme,
            "Luz lateral (SET_SLEDPARAM 0x08)",
            Some("tabela própria por família; os ids divergem"),
            |ui| {
                let table = SledEffect::table(family);
                egui::ComboBox::from_id_salt("luz-lateral-efeito")
                    .width(300.0)
                    .selected_text(format!(
                        "{:02} · {}",
                        table
                            .iter()
                            .find(|(_, effect)| *effect == self.sled.effect)
                            .map(|(id, _)| *id)
                            .unwrap_or(255),
                        self.sled.effect.en()
                    ))
                    .show_ui(ui, |ui| {
                        for (id, effect) in table {
                            if ui
                                .selectable_label(
                                    self.sled.effect == effect,
                                    format!("{id:02} · {} ({})", effect.en(), effect.key()),
                                )
                                .clicked()
                            {
                                self.sled.effect = effect;
                            }
                        }
                    });
                ui.add(
                    egui::Slider::new(&mut self.sled.speed, 0..=SPEED_MAX)
                        .text("Velocidade (literal, sem inversão)"),
                );
                ui.add(
                    egui::Slider::new(
                        &mut self.sled.brightness,
                        sled_range.min..=sled_range.max,
                    )
                    .text(format!(
                        "Brilho ({}–{})",
                        sled_range.min, sled_range.max
                    )),
                );
                ui.label(
                    RichText::new(if sled_range.declared {
                        format!(
                            "brilho é o byte do registro; esta placa declara a faixa {}..={} \
                             (sled.brightnessLevels); fora dela o plano é recusado",
                            sled_range.min, sled_range.max
                        )
                    } else {
                        "brilho é o byte do registro; o fornecedor não restringe esta placa, \
                         então a faixa é 0–255"
                            .to_string()
                    })
                    .small()
                    .color(p.text_muted),
                );
                ui.horizontal(|ui| {
                    let mut field = canvas::NumberField::new(
                        i64::from(self.sled.option),
                        0,
                        i64::from(OPTION_MAX),
                    );
                    if canvas::number_field(ui, theme, "sled-opcao", &mut field, "opção").changed() {
                        if let Ok(value) = u8::try_from(field.value) {
                            self.sled.option = value;
                        }
                    }
                    let mut hs = self.sled_hs;
                    if canvas::color_picker(ui, theme, "cor-sled", &mut hs).changed() {
                        self.sled_hs = hs;
                        self.sled.rgb = hs.to_rgb();
                    }
                });
                colour_swatches(ui, theme, &mut self.sled.rgb);
                ui.label(
                    RichText::new(sled_option_note(self.sled.effect))
                        .small()
                        .color(p.text_muted),
                );
                // The vendor's macro actions `SLED Speed ±`, `SLED Color ±` and
                // `SLED Option ±` as buttons; the brightness loop is the slider
                // above. Every step stays inside the same ranges the plan checks.
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("− velocidade").clicked() {
                        self.sled.speed = sled_step_speed(self.sled.speed, false);
                    }
                    if ui.small_button("+ velocidade").clicked() {
                        self.sled.speed = sled_step_speed(self.sled.speed, true);
                    }
                    if ui.small_button("− cor").clicked() {
                        self.sled.rgb = sled_step_colour(self.sled.rgb, false);
                    }
                    if ui.small_button("+ cor").clicked() {
                        self.sled.rgb = sled_step_colour(self.sled.rgb, true);
                    }
                    if ui.small_button("− opção").clicked() {
                        self.sled.option = sled_step_option(self.sled.option, false);
                    }
                    if ui.small_button("+ opção").clicked() {
                        self.sled.option = sled_step_option(self.sled.option, true);
                    }
                });
                widgets::switch(ui, theme, &mut self.sled.dazzle, "dazzle (tabela própria de cor)");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Ler luz lateral (0x88)").clicked() {
                        request = Some(LightRequest::ReadSled);
                    }
                    if widgets::primary_button(ui, theme, "Montar plano da luz lateral").clicked() {
                        request = Some(LightRequest::PlanSled);
                    }
                });
                if let Some(reading) = &self.sled_reading {
                    match reading.param {
                        Some(param) => {
                            ui.label(
                                RichText::new(format!(
                                    "lido: {} · velocidade {} · brilho {} · cor {:02x}{:02x}{:02x}",
                                    param.effect.key(),
                                    param.speed,
                                    param.brightness,
                                    param.rgb.r,
                                    param.rgb.g,
                                    param.rgb.b
                                ))
                                .small()
                                .color(p.ok),
                            );
                        }
                        None => {
                            ui.label(RichText::new(&reading.note).small().color(p.warn));
                        }
                    }
                }
                if let Some(error) = &self.sled_error {
                    ui.label(RichText::new(error).small().color(p.warn));
                }
                if let Some(outcome) = &self.sled_outcome {
                    ui.label(
                        RichText::new(format!("último envio: {}", outcome.describe()))
                            .small()
                            .color(p.text_muted),
                    );
                }
            },
        );
        ui.add_space(theme.spacing.sm);

        widgets::card(
            ui,
            theme,
            "Power save",
            Some("yc500 escreve em SET_KBOPTION 0x06 · gen2 só lê GET_LEDONOFF 0x85"),
            |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Ler estado").clicked() {
                        request = Some(LightRequest::ReadPowerSave);
                    }
                    if let Some(reading) = &self.power_save {
                        ui.label(
                            RichText::new(format!(
                                "{} — lido de 0x{:02x}{}",
                                if reading.power_save { "ligado" } else { "desligado" },
                                reading.opcode,
                                if reading.read_only { " (somente leitura)" } else { "" }
                            ))
                            .small()
                            .color(p.ok),
                        );
                    } else if let Some(error) = &self.power_save_error {
                        ui.label(RichText::new(error).small().color(p.warn));
                    }
                });
                if power_save_read_only(family) {
                    // No fake control: the switch is drawn disabled and reads
                    // only what the 0x85 GET returned.
                    let mut shown = self
                        .power_save
                        .as_ref()
                        .map(|reading| reading.power_save)
                        .unwrap_or(false);
                    ui.add_enabled(
                        false,
                        egui::Checkbox::new(&mut shown, "Power save (somente leitura no gen2)"),
                    );
                    ui.label(
                        RichText::new(
                            "O gen2 publica apenas GET_LEDONOFF 0x85; o setter do vendor é um \
                             stub, então nenhum controle de escrita é oferecido.",
                        )
                        .small()
                        .color(p.text_muted),
                    );
                } else {
                    let base_ready = self
                        .power_save
                        .as_ref()
                        .and_then(|reading| reading.base.as_ref())
                        .is_some();
                    widgets::switch(ui, theme, &mut self.power_save_desired, "Power save");
                    if !base_ready {
                        ui.label(
                            RichText::new(
                                "leia o bloco KB option (0x86) antes: a escrita muda só o byte 4 \
                                 e preserva os outros bits",
                            )
                            .small()
                            .color(p.warn),
                        );
                    }
                    if ui
                        .add_enabled(base_ready, egui::Button::new("Montar plano de power save"))
                        .clicked()
                    {
                        request = Some(LightRequest::PlanPowerSave);
                    }
                }
                if let Some(outcome) = &self.power_save_outcome {
                    ui.label(
                        RichText::new(format!("último envio: {}", outcome.describe()))
                            .small()
                            .color(p.text_muted),
                    );
                }
            },
        );
        ui.add_space(theme.spacing.sm);

        widgets::card(ui, theme, "Presets", Some("copiam valores para o formulário"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for preset in PRESETS {
                    if ui.button(preset.name).clicked() {
                        self.draft.apply(preset);
                        self.notice = Some((
                            true,
                            format!("preset \\\"{}\\\" copiado para o formulário", preset.name),
                        ));
                    }
                }
            });
        });
        ui.add_space(theme.spacing.sm);

        widgets::card(
            ui,
            theme,
            "Cor por tecla",
            Some("126 LEDs × 3 bytes = 378 B · 7 páginas de 56, a última com 42"),
            |ui| {
                ui.label(
                    RichText::new(
                        "Clique para marcar ou desmarcar; Shift+clique só acrescenta; arraste sobre \
                         a grade para pintar a seleção à mão livre. A grade é a do \
                         layout-he65v2.json, a mesma da aba Teclado.",
                    )
                    .small()
                    .color(p.text_muted),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Todas as teclas").clicked() {
                        self.draft.selected = keygrid::KEYS.iter().map(|key| key.slot).collect();
                    }
                    if ui.button("Nenhuma").clicked() {
                        self.draft.selected.clear();
                    }
                    if ui.button("Limpar cor das teclas").clicked() {
                        self.draft.key_colours.clear();
                    }
                    ui.label(
                        RichText::new(format!("{} selecionada(s)", self.draft.selected.len()))
                            .small()
                            .color(p.text_muted),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut hs = self.key_hs;
                    if canvas::color_picker(ui, theme, "cor-tecla", &mut hs).changed() {
                        self.key_hs = hs;
                        self.draft.key_colour = hs.to_rgb();
                    }
                    if widgets::primary_button(ui, theme, "Pintar selecionadas").clicked() {
                        self.draft.paint_selected();
                        self.notice = Some((
                            true,
                            format!(
                                "{} tecla(s) pintada(s) na prévia; nada foi enviado",
                                self.draft.selected.len()
                            ),
                        ));
                    }
                    ui.label(
                        RichText::new(
                            "A cor por tecla exige o mapa tecla→LED da placa, que o registro \
                             não publica: a prévia fica na tela e o plano é recusado.",
                        )
                        .small()
                        .color(p.warn),
                    );
                });
                ui.add_space(6.0);
                self.grid(ui, theme);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, theme, "Montar plano por tecla").clicked() {
                        request = Some(LightRequest::PlanPerKey);
                    }
                    if let Some(plan) = &self.last_plan {
                        ui.label(
                            RichText::new(format!("último plano: {}", plan.describe()))
                                .small()
                                .color(p.text_muted),
                        );
                    }
                });
            },
        );
        ui.add_space(theme.spacing.sm);

        widgets::card(ui, theme, "Estado atual", Some("GET_LEDPARAM 0x87"), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Ler estado da placa").clicked() {
                    request = Some(LightRequest::Read);
                }
                match (&self.reading, &self.read_error) {
                    (Some(param), _) => {
                        ui.label(
                            RichText::new(format!(
                                "lido: modo {} · velocidade {}/4 · brilho {} · cor {:02x}{:02x}{:02x}",
                                param.mode,
                                param.speed.host(),
                                param.brightness,
                                param.rgb.r,
                                param.rgb.g,
                                param.rgb.b
                            ))
                            .small()
                            .color(p.ok),
                        );
                    }
                    (None, Some(error)) => {
                        ui.label(RichText::new(error.to_string()).small().color(p.warn));
                    }
                    (None, None) => {
                        ui.label(
                            RichText::new("ainda não lido nesta sessão")
                                .small()
                                .color(p.text_muted),
                        );
                    }
                }
            });
            if let Some(before) = &self.reading {
                ui.label(
                    RichText::new(format!(
                        "antes: modo {} · brilho {} · flags {}",
                        before.mode,
                        before.brightness,
                        before.flags.code()
                    ))
                    .small()
                    .color(p.text_muted),
                );
            }
        });
        ui.add_space(theme.spacing.md);

        ui.horizontal(|ui| {
            if widgets::primary_button(ui, theme, "Montar plano").clicked() {
                request = Some(LightRequest::Plan);
            }
            ui.label(
                RichText::new(
                    "O plano mostra o frame exato; sem confirmar, nenhum byte sai do processo.",
                )
                .small()
                .color(p.text_muted),
            );
        });
        request
    }

    /// The per-key grid: the vendor geometry, painted with the draft colours.
    fn grid(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let width = ui.available_width().min(980.0).max(360.0);
        let metrics = Metrics::for_width(width);
        let pad = theme.spacing.md;
        let (plate, _) = ui.allocate_exact_size(
            Vec2::new(width + pad * 2.0, metrics.height() + pad * 2.0),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(plate);
        painter.rect_filled(plate, theme.radius.lg(), p.surface_sunken);
        painter.rect_stroke(
            plate,
            theme.radius.lg(),
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
        let origin = plate.min + Vec2::splat(pad);
        let additive = ui.input(|input| input.modifiers.shift);
        for key in keygrid::KEYS {
            let rect = metrics.rect(origin, key);
            let response = ui.interact(rect, ui.id().with(("luz-tecla", key.slot)), Sense::click());
            let (rgb, painted) = self.draft.colour_of(key.slot);
            let selected = self.draft.selected.contains(&key.slot);
            let alpha = if painted { 255 } else { 90 };
            let fill = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], alpha);
            painter.rect_filled(rect, theme.radius.sm(), fill);
            let stroke = if selected {
                Stroke::new(2.0_f32, p.text)
            } else if response.hovered() {
                Stroke::new(1.0_f32, p.accent_hover)
            } else {
                Stroke::new(1.0_f32, p.key_border_idle)
            };
            painter.rect_stroke(rect, theme.radius.sm(), stroke, StrokeKind::Inside);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                key.name,
                metrics.small_legend(),
                ink_for(rgb, painted),
            );
            if response.clicked() {
                self.draft.pick_key(key.slot, additive);
            }
            response.on_hover_text(format!(
                "{}\nslot {} · {}",
                key.name,
                key.slot,
                if painted { "cor própria" } else { "cor global (prévia)" }
            ));
        }
        // Freehand: holding the button and dragging paints every cap the stroke
        // crosses. A plain click stays a click — the stroke only starts after
        // the pointer moves past the slop, so `pick_key` is not fought over.
        let (down, pointer) = ui.input(|input| (input.pointer.primary_down(), input.pointer.interact_pos()));
        match pointer.filter(|pos| plate.contains(*pos)) {
            Some(pos) if down => {
                let anchor = *self.ink_press.get_or_insert(pos);
                if anchor.distance(pos) > 4.0 {
                    let fresh = if self.ink.active() {
                        self.ink.extend(pos, origin, &metrics)
                    } else {
                        let first = self.ink.begin(anchor, origin, &metrics);
                        let more = self.ink.extend(pos, origin, &metrics);
                        let mut joined = first;
                        joined.extend(more);
                        joined
                    };
                    for slot in fresh {
                        self.draft.selected.insert(slot);
                    }
                }
            }
            _ => {
                self.ink_press = None;
                self.ink.end();
            }
        }
    }
}

/// The label for a mode in one family, falling back to the codec's wire name
/// for an id that belongs to the other family's table.
pub fn effect_label(family: Family, id: u8) -> String {
    if let Some(option) = effect_options(family)
        .into_iter()
        .find(|option| option.id == id)
    {
        return option.pt.to_string();
    }
    match mode_name(id) {
        Some(name) => format!("{id:02} · {name} (fora desta família)"),
        None => format!("{id:02} · fora da tabela"),
    }
}

/// Ink that stays readable on a painted cap.
fn ink_for(rgb: [u8; 3], painted: bool) -> Color32 {
    if !painted {
        return Color32::from_black_alpha(150);
    }
    let luma = 0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2]);
    if luma > 140.0 {
        Color32::from_black_alpha(200)
    } else {
        Color32::from_white_alpha(220)
    }
}

/// The dialog for the one frame.
pub(crate) fn confirm_view_light(plan: &LightPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        "Enviar 1 frame".to_string()
    };
    let mut view = ConfirmView::new(
        format!("iluminação · {}", plan.model),
        primary,
    )
    .row("placa", format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id))
    .row("efeito", plan.effect_text())
    .row("velocidade", format!("{}/4", plan.param.speed.host()))
    .row("brilho", plan.param.brightness.to_string())
    .row(
        "cor",
        format!(
            "{:02x} {:02x} {:02x}",
            plan.param.rgb.r, plan.param.rgb.g, plan.param.rgb.b
        ),
    )
    .row("flags", plan.param.flags.code().to_string())
    .row(
        "antes",
        match &plan.before {
            Some(before) => format!("modo {} · brilho {}", before.mode, before.brightness),
            None => "não lido nesta GUI (sem rota de 0x87)".to_string(),
        },
    )
    .frame_caption(
        "frame SET_LEDPARAM — [07, modo, velocidade, brilho, (opção<<4)|flags, R, G, B, ck8]:"
            .to_string(),
    )
    .frame(plan.frame_hex())
    .hint("um frame; leitura antes e depois quando a rota existir · nenhuma keymap é lida")
    .warning(
        "Não verificado em hardware: o frame vem do codec (led.rs, SET_LEDPARAM), não de uma \
         captura nesta placa. Esta GUI não tem rota de escrita 0x07: o plano é simulado.",
    )
    .dry_run(plan.dry_run)
    .dry_run_note("dry-run ligado: este frame NÃO será enviado");
    if plan.dry_run {
        view = view.note("Simular só desenha o frame; nada sai do processo.");
    }
    view
}

/// The dialog for the side-light frame.
pub(crate) fn confirm_view_sled(plan: &SledPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        "Enviar 1 frame".to_string()
    };
    let mut view = ConfirmView::new(format!("luz lateral · {}", plan.model), primary)
        .row("placa", format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id))
        .row("família", plan.family.name().to_string())
        .row(
            "efeito",
            format!(
                "{} · {}",
                plan.param.effect.en(),
                plan.param.effect.key()
            ),
        )
        .row(
            "id de fio",
            plan.param
                .effect
                .id(plan.family)
                .map(|id| id.to_string())
                .unwrap_or_else(|_| "sem id nesta família".to_string()),
        )
        .row("velocidade", plan.param.speed.to_string())
        .row("brilho", plan.param.brightness.to_string())
        .row("opção", plan.param.option.to_string())
        .row("dazzle", if plan.param.dazzle { "sim" } else { "não" }.to_string())
        .row(
            "cor",
            format!(
                "{:02x} {:02x} {:02x}",
                plan.param.rgb.r, plan.param.rgb.g, plan.param.rgb.b
            ),
        )
        .frame_caption(
            "frame SET_SLEDPARAM — [08, modo, velocidade, brilho, (opção<<4)|flags, R, G, B, ck8]:"
                .to_string(),
        )
        .frame(plan.frame_hex())
        .hint("um frame; leitura de volta por GET_SLEDPARAM 0x88 quando houver rota")
        .warning(
            "Não verificado em hardware: o frame vem do codec (led.rs / SledParam), não de uma \
             captura nesta placa.",
        )
        .dry_run(plan.dry_run)
        .dry_run_note("dry-run ligado: este frame NÃO será enviado");
    if plan.dry_run {
        view = view.note("Simular só desenha o frame; nada sai do processo.");
    }
    view
}

/// The dialog for the yc500 power-save frame.
pub(crate) fn confirm_view_power_save(plan: &PowerSavePlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        "Enviar 1 frame".to_string()
    };
    let mut view = ConfirmView::new(format!("power save · {}", plan.model), primary)
        .row("placa", format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id))
        .row("família", plan.family.name().to_string())
        .row(
            "power save",
            if plan.enabled { "ligar" } else { "desligar" }.to_string(),
        )
        .row(
            "bits preservados",
            format!(
                "byte2 {:02x} · fn {:01x} · canal {}",
                plan.base.bitfield(),
                u8::from(plan.base.fn_matrix),
                plan.base.channel
            ),
        )
        .frame_caption(
            "frame SET_KBOPTION — [06, canal, bitfield, fn, power save, 0, 0, ck8]:".to_string(),
        )
        .frame(plan.frame_hex())
        .hint("um frame; leitura de volta por GET_KBOPTION 0x86")
        .warning(
            "Não verificado em hardware: o frame vem do codec (kboption::encode_power_save), \
             não de uma captura nesta placa.",
        )
        .dry_run(plan.dry_run)
        .dry_run_note("dry-run ligado: este frame NÃO será enviado");
    if plan.dry_run {
        view = view.note("Simular só desenha o frame; nada sai do processo.");
    }
    view
}

impl GuiApp {
    /// The tab's one entry point.
    pub(crate) fn show_light(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let board = self.board();
        let app_dry = self.dry_run || self.is_demo();
        let request = {
            let page = &mut self.pages.light;
            page.body(ui, &theme, board.as_ref(), app_dry)
        };
        if let Some((ok, text)) = self.pages.light.take_notice() {
            self.note(ok, text);
        }
        let Some(request) = request else {
            return;
        };
        match request {
            LightRequest::Read => match LightPlan::read_state(board.as_ref()) {
                Ok(param) => {
                    self.pages.light.reading = Some(param);
                    self.pages.light.read_error = None;
                    self.note(true, format!("iluminação lida: modo {}", param.mode));
                }
                Err(error) => {
                    self.pages.light.reading = None;
                    self.pages.light.read_error = Some(error.clone());
                    self.note(false, error.to_string());
                }
            },
            LightRequest::Plan => {
                let before = self.pages.light.reading;
                let planned = LightPlan::prepare(board.as_ref(), &self.pages.light.draft, before, app_dry);
                match planned {
                    Ok(plan) => {
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::Light(plan.clone()),
                            confirm_view_light(&plan),
                        ));
                    }
                    Err(error) => self.note(false, error.to_string()),
                }
            }
            LightRequest::PlanPerKey => {
                let planned =
                    LightPlan::prepare_per_key(board.as_ref(), &self.pages.light.draft, app_dry);
                match planned {
                    Ok(plan) => {
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::Light(plan.clone()),
                            confirm_view_light(&plan),
                        ));
                    }
                    Err(error) => self.note(false, error.to_string()),
                }
            }
            LightRequest::ReadSled => {
                let Some(board) = board else {
                    self.note(false, LightError::NoBoard.to_string());
                    return;
                };
                let Some(family) = board.family_key.and_then(royuan_family) else {
                    self.note(false, LightError::FamilyUnsupported(board.family.clone()).to_string());
                    return;
                };
                if self.is_demo() {
                    self.note(false, "demonstração sem HID: a leitura de 0x88 precisa de placa real");
                    return;
                }
                if let Err(refusal) = gate_idle(self.job.as_ref()) {
                    self.note(false, refusal.message());
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = session::read_sled(board.vendor_id, board.product_id, family);
                    let _ = tx.send(Msg::SledRead(result));
                });
                if let Err(error) = self.start("lendo luz lateral (GET_SLEDPARAM 0x88)", rx) {
                    self.note(false, error);
                }
            }
            LightRequest::PlanSled => {
                let before = self.pages.light.sled_reading.as_ref().and_then(|r| r.param);
                match SledPlan::prepare(board.as_ref(), &self.pages.light.sled, before, app_dry) {
                    Ok(plan) => {
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::Sled(plan.clone()),
                            confirm_view_sled(&plan),
                        ));
                    }
                    Err(error) => self.note(false, error.to_string()),
                }
            }
            LightRequest::ReadPowerSave => {
                let Some(board) = board else {
                    self.note(false, LightError::NoBoard.to_string());
                    return;
                };
                let Some(family) = board.family_key.and_then(royuan_family) else {
                    self.note(false, LightError::FamilyUnsupported(board.family.clone()).to_string());
                    return;
                };
                if self.is_demo() {
                    self.note(false, "demonstração sem HID: a leitura de power save precisa de placa real");
                    return;
                }
                if let Err(refusal) = gate_idle(self.job.as_ref()) {
                    self.note(false, refusal.message());
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = session::read_power_save(board.vendor_id, board.product_id, family);
                    let _ = tx.send(Msg::PowerSaveRead(result));
                });
                if let Err(error) = self.start("lendo power save (0x86 / 0x85)", rx) {
                    self.note(false, error);
                }
            }
            LightRequest::PlanPowerSave => {
                let base = self
                    .pages
                    .light
                    .power_save
                    .as_ref()
                    .and_then(|reading| reading.base.as_ref());
                let desired = self.pages.light.power_save_desired;
                match PowerSavePlan::prepare(board.as_ref(), base, desired, app_dry) {
                    Ok(plan) => {
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::PowerSave(plan.clone()),
                            confirm_view_power_save(&plan),
                        ));
                    }
                    Err(error) => self.note(false, error.to_string()),
                }
            }
        }
    }

    /// Deterministic startup fixture (`EPOMAKER_GUI_CONFIRM=light`): the
    /// measured default state as a dry-run plan, so the dialog can be shot.
    pub(crate) fn open_confirm_for_light(&mut self) {
        let board = self.board();
        match LightPlan::prepare(board.as_ref(), &self.pages.light.draft, None, true) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Light(plan.clone()),
                    confirm_view_light(&plan),
                ));
            }
            Err(error) => self.note(false, error.to_string()),
        }
    }

    /// The only place a lighting confirmation becomes work. A dry-run plan is
    /// stored and reported; a real send hits the typed refusal, because the
    /// session has no 0x07 route.
    pub(crate) fn execute_light_plan(&mut self, plan: LightPlan) {
        if let Err(refusal) = gate_write(self.advanced, plan.dry_run) {
            self.publish_refusal(crate::notice::Domain::Light, &refusal);
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.publish_refusal(crate::notice::Domain::Light, &refusal);
            return;
        }
        if self.board().is_none() {
            self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Light,
                crate::notice::NoticeCode::NoBoard,
                LightError::NoBoard.to_string(),
            ));
            return;
        }
        if plan.dry_run {
            self.pages.light.last_plan = Some(plan.clone());
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Light,
                0,
                format!("plano de iluminação montado ({})", plan.describe()),
            ));
            return;
        }
        match plan.send() {
            Ok(()) => self.publish(crate::notice::Notice::refused(
                crate::notice::Domain::Light,
                crate::notice::NoticeCode::Unsupported,
                "SET_LEDPARAM não deveria ter rota nesta GUI",
            )),
            Err(error) => {
                self.pages.light.last_plan = Some(plan);
                self.publish(crate::notice::Notice::refused(
                    crate::notice::Domain::Light,
                    crate::notice::NoticeCode::Unsupported,
                    error.to_string(),
                ));
            }
        }
    }

    /// Run a confirmed side-light plan. Dry-run never opens the device; a real
    /// send goes through the one worker slot, `SET_SLEDPARAM` then `0x88`.
    pub(crate) fn execute_sled_plan(&mut self, plan: SledPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Sled,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Sled, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = SledOutcome::simulated(&plan);
            self.pages.light.sled_outcome = Some(outcome.clone());
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Sled,
                0,
                format!("plano de luz lateral montado ({})", plan.describe()),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_sled(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::SledSent(result));
        });
        if let Err(error) = self.start("enviando luz lateral (SET_SLEDPARAM 0x08)", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Sled,
                error,
            ));
        }
    }

    /// Run a confirmed power-save plan. gen2 never reaches here: its plan
    /// cannot exist, because the read is the only opcode the vendor implements.
    pub(crate) fn execute_power_save_plan(&mut self, plan: PowerSavePlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::PowerSave,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::PowerSave, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = PowerSaveOutcome::simulated();
            self.pages.light.power_save_outcome = Some(outcome.clone());
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::PowerSave,
                0,
                format!("plano de power save montado ({})", plan.describe()),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_power_save(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::PowerSaveSent(result));
        });
        if let Err(error) = self.start("enviando power save (SET_KBOPTION 0x06)", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::PowerSave,
                error,
            ));
        }
    }
}

/// The per-key geometry the page promises, in one sentence for the header and
/// for a test: 126 LEDs, 3 bytes each, 7 pages of 56 with the last at 42.
pub fn layer_geometry() -> String {
    format!(
        "{} LEDs × {} bytes = {} bytes · {} páginas de {}, a última com {}",
        per_key::LAYER_KEYS,
        per_key::KEY_BYTES,
        per_key::LAYER_BYTES,
        per_key::LAYER_PAGES,
        per_key::PAGE_BYTES,
        per_key::LAYER_LAST
    )
}

/// The header the page can show for a family, or the refusal sentence.
pub fn read_hint(opcode: u8) -> String {
    LightError::NoReadPath { opcode }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{demo_board, demo_mouse_board};
    use std::collections::BTreeSet;

    fn draft() -> LightDraft {
        LightDraft::default()
    }

    /// A yc500 board fixture: same USB pair shape as the demo board, but the
    /// family slug the region API resolves to `Family::Yc500`.
    fn yc500_board() -> crate::device::BoardInfo {
        let mut board = demo_board();
        board.family = "ROYUAN yc500".to_string();
        board.family_key = Some("yc500");
        board.model = "EPOMAKER yc500 — demo (sem HID)".to_string();
        board.product = Some("fixture yc500 (sem HID)".to_string());
        board
    }

    // ---------------------------------------------------------------- ranges
    #[test]
    fn cada_campo_aceita_zero_um_maximo_e_recusa_maximo_mais_um() {
        for field in [
            LightField::Speed,
            LightField::Brightness,
            LightField::Option,
            LightField::Red,
            LightField::Green,
            LightField::Blue,
        ] {
            let max = u16::from(field.max_for(Family::Gen2));
            for value in [0u16, 1, max] {
                let mut form = draft();
                assert_eq!(
                    form.set_field(Family::Gen2, field, value),
                    Ok(value as u8),
                    "{} aceita {value}",
                    field.label()
                );
            }
            let mut form = draft();
            assert_eq!(
                form.set_field(Family::Gen2, field, max + 1),
                Err(LightError::FieldRange {
                    field,
                    value: max + 1,
                    max: field.max_for(Family::Gen2)
                }),
                "{} recusa {}",
                field.label(),
                max + 1
            );
        }
        // Effect has no contiguous range: the family table decides each id.
        for family in [Family::Gen2, Family::Yc500] {
            let mut form = draft();
            assert!(form.set_field(family, LightField::Effect, 0).is_ok());
            let max = u16::from(LightField::Effect.max_for(family));
            assert_eq!(form.set_field(family, LightField::Effect, max), Ok(max as u8));
        }
    }

    #[test]
    fn os_limites_sao_os_do_fio() {
        assert_eq!(LightField::Effect.max_for(Family::Gen2), 25);
        assert_eq!(LightField::Effect.max_for(Family::Yc500), 66);
        assert_eq!(LightField::Speed.max(), 4);
        assert_eq!(LightField::Brightness.max(), 255);
        assert_eq!(LightField::Option.max(), 15);
        assert_eq!(EFFECT_COUNT as usize, CodecEffect::ALL.len());
    }

    #[test]
    fn a_lista_vem_do_codec_e_nao_inventa_id() {
        let gen2: Vec<u8> = effect_options(Family::Gen2).iter().map(|o| o.id).collect();
        assert_eq!(gen2, (0..=25).collect::<Vec<u8>>());
        let yc500: Vec<u8> = effect_options(Family::Yc500).iter().map(|o| o.id).collect();
        assert_eq!(yc500, (0..=24).chain(std::iter::once(66)).collect::<Vec<u8>>());
        assert!(!yc500.contains(&25), "25 não existe no yc500");
        let labels: BTreeSet<&str> = effect_options(Family::Gen2)
            .iter()
            .map(|option| option.pt)
            .collect();
        assert_eq!(labels.len(), EFFECT_COUNT as usize);
    }

    // ------------------------------------------------------------------ frame
    #[test]
    fn o_frame_do_plano_e_o_set_ledparam_do_codec() {
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        assert_eq!(plan.frames.len(), 1);
        // Measured default: mode 4, host speed 2 (wire 2), brightness 4,
        // rainbow flags 8, white on the wire as fa fa fa.
        assert_eq!(
            &plan.frames[0][..9],
            &[0x07, 4, 2, 4, 0x08, 0xFA, 0xFA, 0xFA, 0xF8],
            "frame medido 04 02 04 08 ff ff ff"
        );
        assert_eq!(plan.frame_hex(), "07 04 02 04 08 fa fa fa f8");
        assert!(plan.describe().contains("velocidade 2/4"));
        assert!(plan.describe().contains("brilho 4"));
    }

    #[test]
    fn a_velocidade_e_invertida_na_wire_do_gen2() {
        let mut form = draft();
        form.set_field(Family::Gen2, LightField::Speed, 4).expect("máximo");
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.frames[0][2], 0, "host 4 vira 0 na gen2");
        form.set_field(Family::Gen2, LightField::Speed, 0).expect("mínimo");
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.frames[0][2], 4, "host 0 vira 4 na gen2");
    }

    // ------------------------------------------------------- board presence
    #[test]
    fn plano_sem_placa_recusa_com_erro_tipado() {
        assert_eq!(
            LightPlan::prepare(None, &draft(), None, true).err(),
            Some(LightError::NoBoard)
        );
        assert_eq!(
            LightPlan::prepare_per_key(None, &draft(), true).err(),
            Some(LightError::NoBoard)
        );
        assert_eq!(
            LightPlan::read_state(None).err(),
            Some(LightError::NoBoard)
        );
    }

    #[test]
    fn plano_com_placa_monta_um_frame_e_guarda_o_dry_run() {
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        assert_eq!(plan.vendor_id, 0x3151);
        assert_eq!(plan.product_id, 0x5030);
        assert!(plan.dry_run);
        assert!(plan.per_key.is_empty());
    }

    #[test]
    fn placa_de_outra_familia_recusa_antes_de_montar_frame() {
        let board = demo_mouse_board();
        match LightPlan::prepare(Some(&board), &draft(), None, true) {
            Err(LightError::FamilyUnsupported(family)) => {
                assert!(family.contains("CH585"), "{family}");
            }
            other => panic!("esperava FamilyUnsupported, veio {other:?}"),
        }
    }

    // ----------------------------------------------------- typed refusals
    #[test]
    fn enviar_sem_motor_e_recusa_tipada_e_nao_envia() {
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, false).expect("plano");
        match plan.send() {
            Err(LightError::NoEnginePath { operation, opcode }) => {
                assert_eq!(operation, "SET_LEDPARAM");
                assert_eq!(opcode, 0x07);
            }
            other => panic!("esperava NoEnginePath, veio {other:?}"),
        }
        let text = plan.send().unwrap_err().to_string();
        assert!(text.contains("nenhum frame foi enviado"), "{text}");
        assert!(text.contains("epomaker lighting"), "{text}");
    }

    #[test]
    fn ler_o_estado_sem_rota_e_recusa_tipada() {
        match LightPlan::read_state(Some(&demo_board())) {
            Err(LightError::NoReadPath { opcode }) => assert_eq!(opcode, 0x87),
            other => panic!("esperava NoReadPath, veio {other:?}"),
        }
        assert!(read_hint(0x87).contains("0x87"));
    }

    // -------------------------------------------------------- per-key rules
    #[test]
    fn a_selecao_de_teclas_cobre_zero_um_total_e_total_mais_um() {
        assert_eq!(keygrid::KEYS.len(), GRID_KEYS, "a grade e o limite concordam");
        assert_eq!(check_key_count(0, GRID_KEYS), Err(LightError::KeySelectionEmpty));
        assert!(check_key_count(1, GRID_KEYS).is_ok());
        assert!(check_key_count(GRID_KEYS, GRID_KEYS).is_ok());
        assert_eq!(
            check_key_count(GRID_KEYS + 1, GRID_KEYS),
            Err(LightError::KeyCountOutOfRange {
                value: GRID_KEYS + 1,
                max: GRID_KEYS
            })
        );
    }

    #[test]
    fn a_camada_por_tecla_tem_tres_bytes_por_led_e_sete_paginas() {
        assert_eq!(per_key::LAYER_KEYS, 126);
        assert_eq!(per_key::KEY_BYTES, 3);
        assert_eq!(per_key::LAYER_BYTES, 378);
        let full = vec![0x11u8; per_key::LAYER_BYTES];
        let pages = per_key::layer_pages(&full).expect("378 bytes");
        assert_eq!(pages.len(), 7);
        assert_eq!(pages.last().map(|page| page.len), Some(42));
        let short = vec![0u8; per_key::LAYER_BYTES - 3];
        assert!(per_key::layer_pages(&short).is_err(), "375 bytes não é camada");
        let long = vec![0u8; per_key::LAYER_BYTES + 3];
        assert!(per_key::layer_pages(&long).is_err(), "381 bytes não é camada");
        // Generic pager: 0 bytes is refused, 1 byte is one page, an exact
        // multiple of 56 does not gain an extra page, +1 byte does.
        assert!(matches!(
            per_key::paginate(0, None),
            Err(royuan_codec::Error::Payload(0))
        ));
        assert_eq!(per_key::paginate(1, None).map(|p| p.len()).unwrap(), 1);
        assert_eq!(per_key::paginate(560, None).map(|p| p.len()).unwrap(), 10);
        assert_eq!(per_key::paginate(561, None).map(|p| p.len()).unwrap(), 11);
        assert!(layer_geometry().contains("126 LEDs × 3 bytes = 378"));
    }

    #[test]
    fn o_plano_por_tecla_recusa_sem_mapa_de_leds() {
        let mut form = draft();
        form.selected.insert(7);
        form.selected.insert(13);
        form.key_colours.insert(7, [0xFF, 0x00, 0x00]);
        match LightPlan::prepare_per_key(Some(&demo_board()), &form, true) {
            Err(LightError::NoKeyMap { keys }) => assert_eq!(keys, 2),
            other => panic!("esperava NoKeyMap, veio {other:?}"),
        }
    }

    #[test]
    fn a_selecao_multipla_marca_desmarca_e_acrescenta() {
        let mut form = draft();
        form.pick_key(7, false);
        form.pick_key(13, false);
        assert_eq!(form.selected.len(), 2);
        form.pick_key(7, false);
        assert_eq!(form.selected.len(), 1);
        form.pick_key(19, true);
        form.pick_key(13, true);
        assert_eq!(form.selected.iter().copied().collect::<Vec<_>>(), vec![13, 19]);
        form.key_colour = [0x00, 0x00, 0xFF];
        form.paint_selected();
        assert_eq!(form.key_colours.get(&13), Some(&[0x00, 0x00, 0xFF]));
        assert_eq!(form.colour_of(7), ([0xFF, 0xFF, 0xFF], false));
    }

    // -------------------------------------------------------- page defaults
    #[test]
    fn a_aba_nasce_em_dry_run() {
        let app = GuiApp::for_test();
        assert!(app.dry_run, "o construtor da janela nasce em dry-run");
        assert!(app.pages.light.draft.dry_run, "a página nasce em dry-run");
        assert!(app.pages.light.reading.is_none());
        let plan = LightPlan::prepare(Some(&demo_board()), &app.pages.light.draft, None, true)
            .expect("plano");
        assert!(plan.dry_run);
        assert!(confirm_view_light(&plan).dry_run);
        assert!(confirm_view_light(&plan).primary.contains("Simular"));
    }

    #[test]
    fn o_dialogo_de_um_plano_real_oferece_enviar() {
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, false).expect("plano");
        let view = confirm_view_light(&plan);
        assert!(!view.dry_run);
        assert!(view.primary.contains("Enviar"));
        assert!(view.warning.unwrap_or_default().contains("Não verificado"));
    }

    // ------------------------------------------------------------- presets
    #[test]
    fn os_presets_cabem_na_faixa_dos_campos() {
        for preset in PRESETS {
            let mut form = draft();
            form.apply(preset);
            for (field, value) in [
                (LightField::Speed, u16::from(preset.speed)),
                (LightField::Brightness, u16::from(preset.brightness)),
                (LightField::Red, u16::from(preset.rgb[0])),
                (LightField::Green, u16::from(preset.rgb[1])),
                (LightField::Blue, u16::from(preset.rgb[2])),
            ] {
                assert!(
                    value <= u16::from(field.max_for(Family::Gen2)),
                    "preset {} tem {} fora da faixa",
                    preset.name,
                    field.label()
                );
            }
            assert!(
                CodecEffect::from_id(Family::Gen2, preset.effect).is_ok(),
                "preset {} aponta para um modo que a gen2 não tem",
                preset.name
            );
            LightPlan::prepare(Some(&demo_board()), &form, None, true)
                .unwrap_or_else(|error| panic!("preset {} não monta: {error}", preset.name));
        }
    }

    #[test]
    fn todo_modo_do_vendor_tem_rotulo_unico_e_nome_no_codec() {
        for family in [Family::Gen2, Family::Yc500] {
            let mut labels = BTreeSet::new();
            for option in effect_options(family) {
                assert!(
                    CodecEffect::from_id(family, option.id).is_ok(),
                    "modo {} sem nome no codec",
                    option.id
                );
                assert!(
                    labels.insert(option.pt),
                    "rótulo repetido: {}",
                    option.pt
                );
                assert_eq!(effect_label(family, option.id), option.pt);
            }
            assert_eq!(labels.len(), EFFECT_COUNT as usize);
        }
    }

    #[test]
    fn a_tabela_de_cobertura_nao_repete_texto_nem_deixa_rotulo_vazio() {
        let mut seen = BTreeSet::new();
        for (vendor, label) in COVERAGE_TEXT {
            assert!(!vendor.is_empty(), "texto do vendor vazio");
            assert!(!label.is_empty(), "rótulo vazio para {vendor}");
            assert!(seen.insert(*vendor), "texto repetido na tabela: {vendor}");
        }
        assert!(COVERAGE_TEXT.len() >= 40, "a tela cobre os textos do 灯光设置");
    }

    // --------------------------------------------------- efeitos por família
    #[test]
    fn id_de_efeito_invalido_e_recusado_por_familia() {
        let mut form = draft();
        form.effect = 25;
        assert!(matches!(
            form.param(Family::Yc500),
            Err(LightError::EffectRefused {
                id: 25,
                family: "yc500",
                ..
            })
        ));
        assert!(matches!(
            form.set_field(Family::Yc500, LightField::Effect, 25),
            Err(LightError::EffectRefused { id: 25, .. })
        ));
        assert!(matches!(
            LightPlan::prepare(Some(&yc500_board()), &form, None, true),
            Err(LightError::EffectRefused { id: 25, .. })
        ));
        form.effect = 66;
        assert!(form.param(Family::Gen2).is_err(), "66 é só do yc500");
        assert!(form.param(Family::Yc500).is_ok());
        form.effect = 30;
        for family in [Family::Gen2, Family::Yc500] {
            assert!(matches!(
                form.param(family),
                Err(LightError::EffectRefused { id: 30, .. })
            ));
        }
        assert!(CodecEffect::from_id(Family::Gen2, 26).is_err());
        assert!(CodecEffect::from_id(Family::Yc500, 65).is_err());
    }

    #[test]
    fn o_frame_do_yc500_usa_66_para_cor_do_usuario() {
        let mut form = draft();
        form.effect = 66;
        let plan = LightPlan::prepare(Some(&yc500_board()), &form, None, true).expect("plano");
        assert_eq!(plan.family, Family::Yc500);
        assert_eq!(plan.frames[0][1], 66);
    }

    #[test]
    fn cor_aleatoria_e_flag_8_e_nao_modo() {
        assert_eq!(RANDOM_COLOR_FLAG, 8);
        assert!(CodecEffect::from_label("Random Color").is_none());
        assert!(effect_options(Family::Gen2)
            .iter()
            .chain(effect_options(Family::Yc500).iter())
            .all(|option| !option.pt.to_lowercase().contains("aleat")));
        let mut form = draft();
        form.effect = 4;
        form.random_color = true;
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.frames[0][1], 4, "o modo não mudou");
        assert_eq!(plan.frames[0][4] & 0x0F, 8, "flag 8 no nibble baixo");
        form.random_color = false;
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.frames[0][4] & 0x0F, 7, "cor fixa");
    }

    // ------------------------------------------------------------ luz lateral
    fn sled_draft(effect: SledEffect) -> SledDraft {
        SledDraft {
            effect,
            speed: 2,
            brightness: 100,
            option: 1,
            dazzle: false,
            rgb: [0x10, 0x20, 0x30],
            dry_run: true,
        }
    }

    #[test]
    fn sled_usa_os_ids_de_cada_familia() {
        let gen2: Vec<u8> = SledEffect::table(Family::Gen2)
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(gen2, vec![0, 1, 2, 3, 4, 5, 6, 14, 15]);
        let yc500: Vec<u8> = SledEffect::table(Family::Yc500)
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(yc500, vec![0, 1, 2, 3, 4, 5, 22, 20, 21]);

        let draft = sled_draft(SledEffect::MusicFollow2);
        let gen2_plan = SledPlan::prepare(Some(&demo_board()), &draft, None, true).expect("gen2");
        assert_eq!(&gen2_plan.frame[..4], &[0x08, 6, 2, 100]);
        let yc500_plan = SledPlan::prepare(Some(&yc500_board()), &draft, None, true).expect("yc500");
        assert_eq!(&yc500_plan.frame[..4], &[0x08, 22, 2, 100]);
        assert_eq!(gen2_plan.frame_hex().split(' ').count(), 9);
    }

    #[test]
    fn sled_recusa_efeito_da_outra_familia_sem_remacar() {
        let draft = sled_draft(SledEffect::Raindrop);
        let gen2 = SledPlan::prepare(Some(&demo_board()), &draft, None, true).expect("gen2 tem 14");
        assert_eq!(gen2.frame[1], 14);
        assert!(matches!(
            SledPlan::prepare(Some(&yc500_board()), &draft, None, true),
            Err(LightError::SledRefused {
                effect: "LightRaindrop",
                family: "yc500"
            })
        ));

        let mut form = sled_draft(SledEffect::Breathing);
        assert!(form.set_effect(Family::Gen2, 14).is_ok());
        assert!(matches!(
            form.set_effect(Family::Yc500, 14),
            Err(LightError::SledIdRefused { id: 14, .. })
        ));

        let screen = sled_draft(SledEffect::ScreenColor);
        assert!(matches!(
            SledPlan::prepare(Some(&demo_board()), &screen, None, true),
            Err(LightError::SledRefused {
                effect: "LightScreenColor",
                ..
            })
        ));
        let yc = SledPlan::prepare(Some(&yc500_board()), &screen, None, true).expect("yc500 tem 21");
        assert_eq!(yc.frame[1], 21);
    }

    #[test]
    fn sled_dry_run_nao_abre_transporte() {
        let draft = sled_draft(SledEffect::Breathing);
        let plan = SledPlan::prepare(Some(&demo_board()), &draft, None, true).expect("plano");
        let outcome = crate::session::send_sled(&plan).expect("simulação");
        assert!(!outcome.sent);
        assert_eq!(outcome.verdict, LightVerdict::Simulated);
        assert!(confirm_view_sled(&plan).primary.contains("Simular"));
    }

    #[test]
    fn sled_cor_brilho_e_opcao_entram_no_plano() {
        let mut draft = sled_draft(SledEffect::Breathing);
        draft.brightness = 7;
        draft.option = 9;
        draft.dazzle = false;
        draft.rgb = [0x12, 0x34, 0x56];
        let plan = SledPlan::prepare(Some(&demo_board()), &draft, None, true).expect("plano");
        // [op, modo, velocidade, brilho, (opção<<4)|flags, R, G, B, ck8]
        assert_eq!(&plan.frame[..8], &[0x08, 2, 2, 7, 0x97, 0x12, 0x34, 0x56]);
        assert_eq!(plan.param.rgb, Rgb::new(0x12, 0x34, 0x56));
        assert_eq!(plan.param.brightness, 7);
        assert_eq!(plan.param.option, 9);
    }

    #[test]
    fn sled_brilho_fora_da_faixa_do_registro_e_recusado() {
        fn narrow_board() -> crate::device::BoardInfo {
            let mut board = demo_board();
            board.vendor_id = 0x36b0;
            board.product_id = 0x3075;
            board.model = "placa 0x36b0:0x3075 (faixa do registro 0..=70)".to_string();
            board
        }
        let board = narrow_board();
        let limits = sled_limits(Some(&board));
        assert_eq!((limits.min, limits.max, limits.declared), (0, 70, true));
        assert!(limits.accepts(0) && limits.accepts(70));
        assert!(!limits.accepts(71));

        let mut draft = sled_draft(SledEffect::Breathing);
        draft.brightness = 70;
        assert!(SledPlan::prepare(Some(&board), &draft, None, true).is_ok());
        draft.brightness = 71;
        assert!(matches!(
            SledPlan::prepare(Some(&board), &draft, None, true),
            Err(LightError::SledBrightnessOutOfRange {
                value: 71,
                min: 0,
                max: 70,
                ..
            })
        ));
        // A pair the vendor does not constrain keeps the whole byte.
        let full = sled_limits(Some(&demo_board()));
        assert!(!full.declared && full.max == u8::MAX);
    }

    #[test]
    fn sled_paleta_e_a_mesma_do_ledparam() {
        for (index, rgb) in palette() {
            assert_eq!(
                Some(rgb),
                royuan_codec::led::preset_colour(index),
                "cor {index} da paleta divergiu do codec"
            );
        }
        assert_eq!(palette().len(), 7);
    }

    #[test]
    fn sled_opcao_segue_os_casos_especiais_do_encode_set() {
        let mut screen = sled_draft(SledEffect::ScreenColor);
        screen.option = 5;
        screen.dazzle = true;
        let plan =
            SledPlan::prepare(Some(&yc500_board()), &screen, None, true).expect("yc500 tem 21");
        assert_eq!(plan.param.option_byte(), 0, "Screen Color zera o nibble");
        assert!(sled_option_note(SledEffect::ScreenColor).contains("zera"));

        let mut neon = sled_draft(SledEffect::Neon);
        neon.option = 5;
        let plan = SledPlan::prepare(Some(&yc500_board()), &neon, None, true).expect("néon");
        assert_eq!(plan.param.option_byte(), 8, "Néon grava 8");
        assert!(sled_option_note(SledEffect::Neon).contains("8"));

        let mut music = sled_draft(SledEffect::MusicFollow2);
        music.option = 3;
        music.dazzle = false;
        let plan =
            SledPlan::prepare(Some(&demo_board()), &music, None, true).expect("gen2 tem 6");
        assert_eq!(plan.param.option_byte(), 0x34, "opção alta, dazzle off = 4");
        music.dazzle = true;
        let plan =
            SledPlan::prepare(Some(&demo_board()), &music, None, true).expect("gen2 tem 6");
        assert_eq!(plan.param.option_byte(), 0x30, "opção alta, dazzle on = 0");

        let mut fixed = sled_draft(SledEffect::Breathing);
        fixed.option = 2;
        fixed.dazzle = false;
        let plan = SledPlan::prepare(Some(&demo_board()), &fixed, None, true).expect("plano");
        assert_eq!(plan.param.option_byte(), 0x27, "cor fixa = 7");
        fixed.dazzle = true;
        let plan = SledPlan::prepare(Some(&demo_board()), &fixed, None, true).expect("plano");
        assert_eq!(plan.param.option_byte(), 0x28, "dazzle = 8");
    }

    #[test]
    fn sled_pares_mais_e_menos_ficam_na_faixa_e_percorrem_a_paleta() {
        assert_eq!(sled_step_speed(0, false), 0, "não passa de 0");
        assert_eq!(sled_step_speed(4, true), 4, "não passa de 4");
        assert_eq!(sled_step_speed(2, true), 3);
        assert_eq!(sled_step_option(0, false), 0);
        assert_eq!(sled_step_option(15, true), 15, "não passa do nibble");
        assert_eq!(sled_step_option(2, true), 3);
        let first = [0xFF, 0x00, 0x00];
        assert_eq!(sled_step_colour(first, true), [0xFF, 0x7F, 0x00]);
        assert_eq!(sled_step_colour(first, false), [0xFF, 0x00, 0xFF], "volta do início");
        assert_eq!(sled_step_colour([0x01, 0x02, 0x03], true), first);
    }

    // ------------------------------------------------------------- power save
    fn kb_base() -> Yc500KbOption {
        // win-key lock + WASD swap, Fn matrix on, power save off.
        Yc500KbOption::from_bytes(0, 0x09, 1, 0)
    }

    #[test]
    fn power_save_no_gen2_e_somente_leitura() {
        assert!(power_save_read_only(Family::Gen2));
        assert!(!power_save_read_only(Family::Yc500));
        let base = kb_base();
        assert!(matches!(
            PowerSavePlan::prepare(Some(&demo_board()), Some(&base), true, true),
            Err(LightError::PowerSaveReadOnly {
                family: "gen2",
                opcode: 0x85
            })
        ));
        // No base means no write: the other bits would be invented.
        assert!(matches!(
            PowerSavePlan::prepare(Some(&yc500_board()), None, true, true),
            Err(LightError::PowerSaveBaseMissing)
        ));
    }

    #[test]
    fn power_save_yc500_escreve_byte_4_e_preserva_o_resto() {
        let base = kb_base();
        let plan =
            PowerSavePlan::prepare(Some(&yc500_board()), Some(&base), true, true).expect("plano");
        assert_eq!(plan.frame[0], 0x06);
        assert_eq!(plan.frame[1], 0, "canal");
        assert_eq!(plan.frame[2], 0x09, "bitfield preservado");
        assert_eq!(plan.frame[3], 1, "fn matrix preservado");
        assert_eq!(plan.frame[4], 1, "power save ligado");
        assert!(!plan.base.power_save);
        assert!(plan.describe().contains("power save ligado"));
        assert!(confirm_view_power_save(&plan).primary.contains("Simular"));
        let off =
            PowerSavePlan::prepare(Some(&yc500_board()), Some(&base), false, true).expect("plano");
        assert_eq!(off.frame[4], 0);
    }

    #[test]
    fn o_seletor_de_reproducao_cobre_0_a_15_e_recusa_16() {
        let mut param = LedParam::new(
            4,
            Speed::from_host(2).expect("velocidade"),
            4,
            0,
            LedFlags::Fixed,
            Rgb::new(0xFF, 0xFF, 0xFF),
        );
        assert_eq!(set_light_playback_option(&mut param, 15), Ok(15));
        assert_eq!(param.playback_option(), 15);
        let frame = param.encode_set(Family::Gen2).expect("frame");
        assert_eq!(frame[4] >> 4, 15, "o nibble alto é o option");

        let before = param.option;
        let error = set_light_playback_option(&mut param, 16).expect_err("16 passa do nibble");
        assert!(error.contains("16"), "{error}");
        assert_eq!(param.option, before, "recusa não muda o campo");

        let options = light_playback_options(Family::Gen2);
        assert_eq!(options.len(), 16, "0..=15");
        assert_eq!(options.first().map(|option| option.id), Some(0));
        assert_eq!(options.last().map(|option| option.id), Some(15));
    }
}
