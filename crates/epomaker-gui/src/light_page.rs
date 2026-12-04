//! The lighting screen (`灯光设置`): effect, speed, brightness, colour, presets
//! and per-key paint.
//!
//! Everything this page can offer is assembled from the codec the CLI already
//! uses — [`royuan_codec::led::LedParam`] for the `SET_LEDPARAM` frame and
//! [`royuan_codec::per_key`] for the 3-bytes-per-LED colour layer — and then
//! handed to the one confirmation dialog. The page itself writes nothing:
//!
//! * the plan carries the exact 64-byte report, built by the codec;
//! * [`LightPlan::send`] refuses with a typed error, because this GUI's session
//!   has no `SET_LEDPARAM` transport route (only `epomaker lighting --yes` has
//!   one today). Nothing is invented and nothing is sent;
//! * [`LightPlan::read_state`] refuses the same way for `GET_LEDPARAM` (0x87),
//!   so the "estado atual" is shown as *not read*, never as a guess;
//! * a per-key plan is refused before it exists: the registry has no key→LED
//!   map, and [`royuan_codec::per_key::Layout`] must not be fabricated.
//!
//! The refusal is the honest coverage: the fields, the frame, the ranges and
//! the per-key geometry are real; the missing piece is one session function
//! this front does not own.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::widgets::canvas;
use royuan_codec::led::{mode_name, LedFlags, LedParam, Rgb, Speed};
use royuan_codec::per_key;
use std::collections::{BTreeMap, BTreeSet};

/// Modes the vendor effect list publishes (`mode=N` in `epomaker lighting`).
pub const EFFECT_COUNT: u8 = 26;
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

/// One effect mode, with the label this screen shows.
///
/// The name comes from [`royuan_codec::led::mode_name`], so a mode the codec
/// does not know can never appear here with an invented name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    pub mode: u8,
    pub pt: &'static str,
}

/// The 26 modes, in wire order, with PT-BR labels.
pub const EFFECTS: &[Effect] = &[
    Effect { mode: 0, pt: "Desligado" },
    Effect { mode: 1, pt: "Estático" },
    Effect { mode: 2, pt: "Respiração" },
    Effect { mode: 3, pt: "Espectro" },
    Effect { mode: 4, pt: "Onda" },
    Effect { mode: 5, pt: "Ondulação" },
    Effect { mode: 6, pt: "Pontos estelares" },
    Effect { mode: 7, pt: "Fluxo" },
    Effect { mode: 8, pt: "Sombra de tecla" },
    Effect { mode: 9, pt: "Camadas" },
    Effect { mode: 10, pt: "Senoide" },
    Effect { mode: 11, pt: "Mola" },
    Effect { mode: 12, pt: "Néon" },
    Effect { mode: 13, pt: "Figura do usuário" },
    Effect { mode: 14, pt: "Radiante" },
    Effect { mode: 15, pt: "Laço" },
    Effect { mode: 16, pt: "Grade de cores" },
    Effect { mode: 17, pt: "Neve" },
    Effect { mode: 18, pt: "Meteoro" },
    Effect { mode: 19, pt: "Neve silenciosa" },
    Effect { mode: 20, pt: "Segue música" },
    Effect { mode: 21, pt: "Cor da tela" },
    Effect { mode: 22, pt: "Segue música 2" },
    Effect { mode: 23, pt: "Trem" },
    Effect { mode: 24, pt: "Sem fim" },
    Effect { mode: 25, pt: "Cor do usuário" },
];

/// A named starting point: the operator copies it into the form, then confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub effect: u8,
    pub speed: u8,
    pub brightness: u8,
    pub rgb: [u8; 3],
    pub rainbow: bool,
}

/// Five presets, all inside the ranges the fields accept.
pub const PRESETS: &[Preset] = &[
    Preset { name: "Branco fixo", effect: 1, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], rainbow: false },
    Preset { name: "Respiração azul", effect: 2, speed: 2, brightness: 128, rgb: [0x00, 0x00, 0xFF], rainbow: false },
    Preset { name: "Onda arco-íris", effect: 4, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], rainbow: true },
    Preset { name: "Estrelas", effect: 6, speed: 1, brightness: 200, rgb: [0xFF, 0xFF, 0xFF], rainbow: true },
    Preset { name: "Desligado", effect: 0, speed: 0, brightness: 0, rgb: [0x00, 0x00, 0x00], rainbow: false },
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
    pub fn max(self) -> u8 {
        match self {
            LightField::Effect => EFFECT_COUNT - 1,
            LightField::Speed => SPEED_MAX,
            LightField::Brightness | LightField::Red | LightField::Green | LightField::Blue => {
                COLOUR_MAX
            }
            LightField::Option => OPTION_MAX,
        }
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
    pub rainbow: bool,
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
            rainbow: true,
            dry_run: true,
            selected: BTreeSet::new(),
            key_colours: BTreeMap::new(),
            key_colour: [0x6C, 0xE7, 0xB0],
        }
    }
}

impl LightDraft {
    /// Validate one field and store it. `max + 1` is a typed refusal, not a
    /// clamp: a clamped value would send a colour the operator never chose.
    pub fn set_field(&mut self, field: LightField, value: u16) -> Result<u8, LightError> {
        let max = field.max();
        if value > u16::from(max) {
            return Err(LightError::FieldRange {
                field,
                value,
                max,
            });
        }
        let byte = value as u8;
        match field {
            LightField::Effect => self.effect = byte,
            LightField::Speed => self.speed = byte,
            LightField::Brightness => self.brightness = byte,
            LightField::Option => self.option = byte,
            LightField::Red => self.rgb[0] = byte,
            LightField::Green => self.rgb[1] = byte,
            LightField::Blue => self.rgb[2] = byte,
        }
        Ok(byte)
    }

    /// The codec parameter this draft stands for.
    pub fn param(&self) -> Result<LedParam, LightError> {
        let speed = Speed::from_host(self.speed).map_err(|error| LightError::Codec(error.to_string()))?;
        let flags = if self.rainbow {
            LedFlags::Rainbow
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
        self.rainbow = preset.rainbow;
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
        let param = draft.param()?;
        let frame = param
            .encode_set(family)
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

    /// Mode plus the codec's own wire name.
    pub fn effect_text(&self) -> String {
        match mode_name(self.param.mode) {
            Some(name) => format!("{} ({})", self.param.mode, name),
            None => format!("{} (modo desconhecido)", self.param.mode),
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

/// What the page asks the shell to do after the frame is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightRequest {
    /// Try to read the current state (refused with a typed reason today).
    Read,
    /// Build the one-frame global plan and open the confirmation.
    Plan,
    /// Build a per-key plan (refused: no key→LED map).
    PlanPerKey,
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

        if family.is_none() {
            ui.label(
                RichText::new(
                    "Esta placa não fala gen2/yc500: o SET_LEDPARAM 0x07 é da família ROYUAN e \
                     não é montado aqui.",
                )
                .small()
                .color(p.warn),
            );
            return None;
        }

        widgets::card(
            ui,
            theme,
            "Efeito",
            Some("os 26 modos do vendor, na ordem do fio"),
            |ui| {
                egui::ComboBox::from_id_salt("luz-efeito")
                    .width(280.0)
                    .selected_text(effect_label(self.draft.effect))
                    .show_ui(ui, |ui| {
                        for effect in EFFECTS {
                            ui.selectable_value(
                                &mut self.draft.effect,
                                effect.mode,
                                format!("{:02} · {}", effect.mode, effect.pt),
                            );
                        }
                    });
                ui.add_space(4.0);
                ui.add(
                    egui::Slider::new(&mut self.draft.speed, 0..=SPEED_MAX)
                        .text("Velocidade (0 lento · 4 rápido)"),
                );
                ui.add(
                    egui::Slider::new(&mut self.draft.brightness, 0..=BRIGHTNESS_MAX)
                        .text("Brilho (0–255)"),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Opção (nibble de modo: direção ou slot da figura)")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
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
            widgets::switch(ui, theme, &mut self.draft.rainbow, "Arco-íris (flags 8)");
            ui.label(
                RichText::new(
                    "Com arco-íris ligado a placa percorre a própria tabela de cores; o RGB do \
                     pacote só vale com flags 7 (cor fixa).",
                )
                .small()
                .color(p.text_muted),
            );
        });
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

/// The label for a mode, falling back to the codec's wire name.
pub fn effect_label(mode: u8) -> String {
    match EFFECTS.iter().find(|effect| effect.mode == mode) {
        Some(effect) => effect.pt.to_string(),
        None => mode_name(mode).unwrap_or("desconhecido").to_string(),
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
            self.note(false, refusal.message());
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        if self.board().is_none() {
            self.note(false, LightError::NoBoard.to_string());
            return;
        }
        if plan.dry_run {
            self.pages.light.last_plan = Some(plan.clone());
            self.note(
                true,
                format!("dry-run: plano de iluminação montado ({}); nenhum frame foi enviado", plan.describe()),
            );
            return;
        }
        match plan.send() {
            Ok(()) => self.note(false, "SET_LEDPARAM não deveria ter rota nesta GUI"),
            Err(error) => {
                self.pages.light.last_plan = Some(plan);
                self.note(false, error.to_string());
            }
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

    // ---------------------------------------------------------------- ranges
    #[test]
    fn cada_campo_aceita_zero_um_maximo_e_recusa_maximo_mais_um() {
        for field in [
            LightField::Effect,
            LightField::Speed,
            LightField::Brightness,
            LightField::Option,
            LightField::Red,
            LightField::Green,
            LightField::Blue,
        ] {
            let max = u16::from(field.max());
            for value in [0u16, 1, max] {
                let mut form = draft();
                assert_eq!(
                    form.set_field(field, value),
                    Ok(value as u8),
                    "{} aceita {value}",
                    field.label()
                );
            }
            let mut form = draft();
            assert_eq!(
                form.set_field(field, max + 1),
                Err(LightError::FieldRange {
                    field,
                    value: max + 1,
                    max: field.max()
                }),
                "{} recusa {}",
                field.label(),
                max + 1
            );
        }
    }

    #[test]
    fn os_limites_sao_os_do_fio() {
        assert_eq!(LightField::Effect.max(), 25);
        assert_eq!(LightField::Speed.max(), 4);
        assert_eq!(LightField::Brightness.max(), 255);
        assert_eq!(LightField::Option.max(), 15);
        assert_eq!(EFFECTS.len(), EFFECT_COUNT as usize);
        assert_eq!(
            crate::light_page::EFFECTS.last().map(|effect| effect.mode),
            Some(25)
        );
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
        form.set_field(LightField::Speed, 4).expect("máximo");
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.frames[0][2], 0, "host 4 vira 0 na gen2");
        form.set_field(LightField::Speed, 0).expect("mínimo");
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
                (LightField::Effect, u16::from(preset.effect)),
                (LightField::Speed, u16::from(preset.speed)),
                (LightField::Brightness, u16::from(preset.brightness)),
                (LightField::Red, u16::from(preset.rgb[0])),
                (LightField::Green, u16::from(preset.rgb[1])),
                (LightField::Blue, u16::from(preset.rgb[2])),
            ] {
                assert!(
                    value <= u16::from(field.max()),
                    "preset {} tem {} fora da faixa",
                    preset.name,
                    field.label()
                );
            }
            LightPlan::prepare(Some(&demo_board()), &form, None, true)
                .unwrap_or_else(|error| panic!("preset {} não monta: {error}", preset.name));
        }
    }

    #[test]
    fn todo_modo_do_vendor_tem_rotulo_unico_e_nome_no_codec() {
        let mut labels = BTreeSet::new();
        for effect in EFFECTS {
            assert!(mode_name(effect.mode).is_some(), "modo {} sem nome", effect.mode);
            assert!(labels.insert(effect.pt), "rótulo repetido: {}", effect.pt);
            assert_eq!(effect_label(effect.mode), effect.pt);
        }
        assert_eq!(labels.len(), EFFECT_COUNT as usize);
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
}
