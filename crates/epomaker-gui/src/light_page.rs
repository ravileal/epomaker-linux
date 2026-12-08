//! The lighting screen (`灯光设置`): the three sub-tabs of the official app —
//! **Light** (the 5×4 vendor effect grid, brightness, speed, play mode, colour),
//! **Light Edit** (the advanced fields: option nibble, flags, side light, power
//! save and per-key paint) and **My Works** (the create-only effect library).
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
//!   never a remapped mode. [`LightPlan::send`] goes through the session's one
//!   worker slot: `SET_LEDPARAM 0x07` followed by a `GET_LEDPARAM 0x87` read-back
//!   in the same transport; dry-run opens no HID and reports a simulated verdict;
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
//! * "Shining" (`炫彩`) is the `SET_LEDPARAM` flags nibble 8, not an effect
//!   mode; "Cor personalizada" is flags 7 plus the RGB the packet carries;
//! * [`LightPlan::read_state`] still refuses `GET_LEDPARAM` (0x87), so the main
//!   "estado atual" is shown as *not read*, never as a guess;
//! * `0x8C` (ecoa nas duas variantes → **recurso indisponível**): medido em
//!   hardware em 2026-12-05 na HE65 V2 real (`3151:5030`, device id 3417), o
//!   `LOAD_CUSTOM_LAYER` (`0x8C`) devolveu o pedido **byte a byte — eco** — nas
//!   duas variantes de cabeçalho (v2 `8c 00 <página>` e v1 `8c 00 ff <página>`,
//!   camadas 0 e 1), enquanto o mesmo canal respondeu a `0x07` (modo 4 · Wave,
//!   velocidade 2/4, brilho 4) e a `0x8F` (device id 3417). **Nenhuma escrita
//!   foi enviada.** Nesta firmware a camada por tecla não é legível, então o
//!   editor por tecla e o `Plano por tecla` dependem de uma leitura que responda;
//!   quando ela falha com eco, o estado do recurso é *indisponível nesta
//!   firmware*, o teclado fica com a lavagem do efeito e nenhum plano nem
//!   escrita é oferecido;
//! * a decisão é pelo **resultado da leitura**, nunca pela família: se uma
//!   firmware futura devolver os 378 bytes, o editor e o plano voltam a
//!   funcionar sozinhos, sem mudar texto de código. A escrita
//!   (`SAVE_CUSTOM_LAYER`, `0x0C`) segue sem prova em hardware: é o frame do
//!   codec e só é oferecida depois de uma leitura bem-sucedida.
//!
//! The single card of the `Light` tab is the official layout: the keyboard on
//! top at the original's width (about 835 px in 1440×960), a divider, then
//! `Light Effect` (the 5×4 vendor grid) on the left and `Light Edit` (colour,
//! brightness, speed, play mode) on the right, with the one `Confirmar` and the
//! disabled `AI` badge in the card footer. `Restaurar padrão` sits in its own
//! right-aligned row inside the card, and the per-key section lives in the
//! `Light Edit` tab. Every sub-tab scrolls in the same `ScrollArea`, so the
//! taller content stays reachable at 1440×960.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::effectlib;
use rust_i18n::t;
use crate::perkey_layer::{self, KeyLayer, LayerError, LayerPlan};
use crate::widgets::canvas;
use royuan_codec::effects::{self, Effect as CodecEffect, SledEffect};
use royuan_codec::kboption::{self, Yc500KbOption};
use royuan_codec::led::{mode_name, LedFlags, LedParam, Rgb, SledParam, Speed, LED_OPTION_MAX};
use royuan_codec::per_key;
use royuan_codec::{Family, REPORT_LEN};

/// Distinct effects the codec's union table carries in either family.
pub const EFFECT_COUNT: u8 = 26;
/// The `SET_LEDPARAM` flags nibble that makes the board walk its own colour
/// table. It is a **flag**, not a mode: the vendor's "random colour" brush sets
/// this nibble instead of switching the effect.
pub const RANDOM_COLOR_FLAG: u8 = 8;
/// Host speed scale: 0 is the slowest, 4 the fastest; the wire inverts it.
pub const SPEED_MAX: u8 = 4;
/// Brightness is a raw byte on the wire **for the side light**; the main
/// backlight uses the vendor's 0..=4 level scale below.
pub const BRIGHTNESS_MAX: u8 = 255;
/// Teto do nível de brilho do fornecedor: 0 é `Escuro`, 4 é `Brilho`.
pub const BRIGHTNESS_LEVEL_MAX: u8 = 4;
/// A escala 0..=4 do `Light Brightness` → byte do fio do `SET_LEDPARAM`.
///
/// O registro do dispositivo declara `defaultLightValues.lightBright: 4` e a
/// tabela de luz da placa dá `亮度_max` (brightness max) por modelo; nas duas
/// famílias ROYUAN desta tela o byte vai **direto**, 0..=4
/// (`re/analysis/he65v2/web/_src/PROTOCOL.md`: "Brightness direct, 0..4 on most
/// boards"). A tabela escrita aqui é o contrato da tela: ela nomeia os cinco
/// níveis e prova que nenhum byte cru (0..=255) chega ao frame. Uma leitura
/// fora de 0..=4 não é encaixada em nenhum nível — vira `None` e a tela mostra
/// o byte como veio.
pub const BRIGHTNESS_LEVELS: [u8; 5] = [0, 1, 2, 3, 4];
/// O byte do fio para um nível da escala do fornecedor, recusando 5+.
pub fn brightness_byte(level: u8) -> Result<u8, LightError> {
    if level > BRIGHTNESS_LEVEL_MAX {
        return Err(LightError::FieldRange {
            field: LightField::Brightness,
            value: u16::from(level),
            max: BRIGHTNESS_LEVEL_MAX,
        });
    }
    Ok(BRIGHTNESS_LEVELS[usize::from(level)])
}
/// O nível 0..=4 de um byte lido do fio; `None` quando o byte está fora da
/// escala (nunca um clamp silencioso).
pub fn brightness_level(byte: u8) -> Option<u8> {
    BRIGHTNESS_LEVELS
        .iter()
        .position(|candidate| *candidate == byte)
        .map(|index| index as u8)
}
/// O nome que a tela mostra para um nível; os extremos são as palavras do
/// fornecedor (`暗` / `亮` → Escuro / Brilho).
pub fn brightness_name(level: u8) -> String {
    match level {
        0 => t!("light.brightness_name.dark").into_owned(),
        1 => t!("light.brightness_name.low").into_owned(),
        2 => t!("light.brightness_name.medium").into_owned(),
        3 => t!("light.brightness_name.high").into_owned(),
        4 => t!("light.brightness_name.bright").into_owned(),
        _ => t!("light.brightness_name.out_of_scale").into_owned(),
    }
}

// ---------------------------------------------------------------------------
// Effect preview
//
// There is no key→LED map, so the effect cannot be drawn on the key geometry:
// key positions are not LED indices, and pretending they are would show a
// preview the board cannot produce. What *is* honest is a colour/speed sample:
// the same flags, RGB, brightness and speed the frame will carry, sampled over
// time on a plain strip.

/// Swatches in the effect sample strip.
pub const EFFECT_PREVIEW_SAMPLES: usize = 32;

/// Whether the mode moves on its own (the sample animates only for these).
pub fn effect_is_animated(effect: u8) -> bool {
    matches!(
        effect,
        2 | 3 | 4 | 5 | 6 | 7 | 9 | 10 | 11 | 12 | 14 | 15 | 16 | 17 | 18 | 19 | 23 | 24
    )
}

/// The strip the preview paints: `samples` RGB triples for the draft at time
/// `t`. Random colour walks the hue wheel across the strip; a moving effect
/// pulses the configured RGB; a static one is flat. Brightness 0 is black, so
/// the sample never shows light the frame would not carry.
pub fn effect_preview_strip(
    effect: u8,
    rgb: [u8; 3],
    random: bool,
    speed: u8,
    brightness: u8,
    t: f32,
    samples: usize,
) -> Vec<[u8; 3]> {
    let count = samples.max(1);
    if effect == 0 {
        return vec![[0, 0, 0]; count];
    }
    let level = f32::from(brightness.min(BRIGHTNESS_LEVEL_MAX)) / f32::from(BRIGHTNESS_LEVEL_MAX);
    if level <= 0.0 {
        return vec![[0, 0, 0]; count];
    }
    let speed = f32::from(speed.min(SPEED_MAX)) / f32::from(SPEED_MAX);
    let moving = random || effect_is_animated(effect);
    let phase = if moving {
        (t * (0.20 + 0.80 * speed)).rem_euclid(1.0)
    } else {
        0.0
    };
    let base = canvas::Hs::from_rgb(rgb);
    (0..count)
        .map(|index| {
            let k = index as f32 / count as f32;
            let colour = if random {
                canvas::Hs {
                    h: (base.h + (phase + k) * 360.0).rem_euclid(360.0),
                    s: 1.0,
                    v: level,
                }
            } else if moving {
                let pulse =
                    0.55 + 0.45 * (((phase + k) * std::f32::consts::TAU).sin() * 0.5 + 0.5);
                canvas::Hs {
                    h: base.h,
                    s: base.s,
                    v: level * pulse,
                }
            } else {
                canvas::Hs {
                    h: base.h,
                    s: base.s,
                    v: level,
                }
            };
            colour.to_rgb()
        })
        .collect()
}

/// What the sample says it is: the mode name plus speed and brightness levels.
pub fn effect_preview_label(effect: u8, speed: u8, brightness: u8) -> String {
    let mode = mode_name(effect)
        .map(|name| name.to_string())
        .unwrap_or_else(|| t!("light.preview.unknown_mode").into_owned());
    t!(
        "light.preview.label",
        mode = mode,
        speed = speed.min(SPEED_MAX),
        speed_max = SPEED_MAX,
        brightness = brightness.min(BRIGHTNESS_LEVEL_MAX),
        brightness_max = BRIGHTNESS_LEVEL_MAX
    )
    .into_owned()
}

/// The honest limit of the preview: per-key animation needs the key→LED map.
pub fn effect_preview_note() -> String {
    t!("light.preview.note").into_owned()
}

/// The vendor's “Ultimate Lighting Atmosphere” has no peer among the 26 codec
/// identities, and the screen must not invent one.
///
/// The sentence lives in the bundle as a marketing card
/// (`5789724e.js`, `极致光效氛围`), not in the `Effect` table: every mode the
/// wire accepts is a `Light*` key in
/// [`royuan_codec::effects::Effect::ALL`](royuan_codec::effects::Effect), and
/// none of them is an atmosphere/ambient mode. This function is the single
/// place the absence is declared, so a future codec addition can change it
/// without a UI edit.
pub fn atmosphere_effect() -> Option<royuan_codec::effects::Effect> {
    royuan_codec::effects::Effect::ALL
        .iter()
        .copied()
        .find(|effect| effect.key().to_ascii_lowercase().contains("atmos"))
}

/// The note the lighting page shows for the atmosphere card.
pub fn atmosphere_note() -> String {
    match atmosphere_effect() {
        Some(effect) => t!(
            "light.atmosphere.mapped",
            key = effect.key(),
            id = effect.id(Family::Gen2)
        )
        .into_owned(),
        None => t!("light.atmosphere.none").into_owned(),
    }
}

/// The layout the per-key preview draws: the model geometry the keyboard page
/// selected, or `None` when that index is not an extracted table (then the
/// HE65 fixed grid stays, with a note).
pub fn preview_layout(index: usize) -> Option<&'static crate::layouts::Layout> {
    crate::layouts::LAYOUTS.get(index)
}

/// What the preview says about its geometry.
pub fn preview_geometry_note(layout: Option<&crate::layouts::Layout>) -> String {
    match layout {
        Some(layout) => t!(
            "light.preview.geometry_model",
            model = layout.model,
            count = layout.keys.len(),
            width = layout.width as u32,
            height = layout.height as u32
        )
        .into_owned(),
        None => t!("light.preview.geometry_none").into_owned(),
    }
}

/// A grade do fornecedor, na ordem em que o app oficial desenha os 20 botões
/// (`shots/02-lighting.png`, aba Light Settings › Light), 5 colunas × 4 linhas.
///
/// Os nomes são os rótulos ingleses do vendor; [`effect_cell`] os resolve pela
/// identidade do codec ([`CodecEffect::from_label`] normaliza caixa e espaços).
pub const VENDOR_EFFECT_GRID: [&str; 20] = [
    "Wave",
    "Ripple",
    "Starlight",
    "Stream",
    "Shadow",
    "Mountain Wave",
    "Sine Wave",
    "Color Spring",
    "Traceless Snowstep",
    "Flower Wave",
    "Kill Two Birds",
    "Circle Wave",
    "Colorful Cross",
    "Snow Fall",
    "Meteor",
    "Always On",
    "Dynamic Breathing",
    "Spectrum Cycle",
    "Custom",
    "Music Follow",
];

/// Quantas colunas a grade do fornecedor desenha; 20 nomes / 5 = 4 linhas.
pub const VENDOR_GRID_COLUMNS: usize = 5;

/// Altura fixa de toda célula da grade. Nenhum rótulo de efeito muda este
/// valor: o texto quebra em até duas linhas dentro dele.
pub const VENDOR_CELL_HEIGHT: f32 = 34.0;

/// Espaçamento entre células, igual nos dois eixos.
pub const VENDOR_GRID_SPACING: f32 = 6.0;

/// Um retângulo da grade 5×4. `selected` é o ÚNICO campo que a seleção muda;
/// `rect` depende só da origem e da largura da coluna.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectCellBox {
    pub rect: Rect,
    pub selected: bool,
}

/// Largura de uma célula para uma coluna de `width`: a conta é feita uma vez,
/// arredondada para baixo, e vale para as 20.
pub fn vendor_cell_width(width: f32) -> f32 {
    let columns = VENDOR_GRID_COLUMNS as f32;
    ((width - VENDOR_GRID_SPACING * (columns - 1.0)) / columns)
        .floor()
        .max(1.0)
}

/// Os 20 retângulos fixos da grade do fornecedor.
///
/// A largura de célula é calculada UMA vez como
/// `(largura - 4 · espaçamento) / 5`, arredondada para baixo; todas as 20 têm
/// a mesma altura ([`VENDOR_CELL_HEIGHT`]). Nome do efeito, seleção e hover não
/// entram nesta conta — é o contrato que o teste de geometria confere.
pub fn vendor_grid_boxes(
    origin: egui::Pos2,
    width: f32,
    cells: &[EffectCell],
    selected: Option<u8>,
) -> Vec<EffectCellBox> {
    let cell_w = vendor_cell_width(width);
    cells
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let row = (index / VENDOR_GRID_COLUMNS) as f32;
            let column = (index % VENDOR_GRID_COLUMNS) as f32;
            let min = origin
                + egui::vec2(
                    column * (cell_w + VENDOR_GRID_SPACING),
                    row * (VENDOR_CELL_HEIGHT + VENDOR_GRID_SPACING),
                );
            EffectCellBox {
                rect: Rect::from_min_size(min, egui::vec2(cell_w, VENDOR_CELL_HEIGHT)),
                selected: selected.is_some() && cell.id == selected,
            }
        })
        .collect()
}

/// Tamanho total do bloco da grade, para reservar o espaço antes de desenhar.
pub fn vendor_grid_size(cell_w: f32) -> Vec2 {
    let columns = VENDOR_GRID_COLUMNS as f32;
    let rows = (VENDOR_EFFECT_GRID.len() / VENDOR_GRID_COLUMNS) as f32;
    Vec2::new(
        columns * cell_w + (columns - 1.0) * VENDOR_GRID_SPACING,
        rows * VENDOR_CELL_HEIGHT + (rows - 1.0) * VENDOR_GRID_SPACING,
    )
}

/// O job de texto de uma célula: quebra no máximo em duas linhas e elide o
/// resto com `…`. A largura só recorta o texto; a caixa continua fixa.
fn effect_label_job(
    text: &str,
    font: FontId,
    ink: Color32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, max_width);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job
}

/// Os títulos do cartão, na ordem em que a tela os desenha. A coluna da
/// esquerda usa o rótulo do original (`Light Effect`) e a da direita é
/// `Cor e brilho`: `Light Edit` fica só na aba, sem título duplicado.
/// `Cor da tecla` mora na aba `Light Edit`; `Restaurar padrão` é o link no
/// rodapé do cartão.
pub fn light_tab_sections() -> [String; 4] {
    [
        t!("light.section.effect_grid").into_owned(),
        t!("light.section.color_brightness").into_owned(),
        t!("light.section.key_color").into_owned(),
        t!("light.section.restore_default").into_owned(),
    ]
}

/// Por que o selo circular `AI` fica desabilitado. O fornecedor tem "AI灯效
/// (Beta)" e renderiza o efeito no servidor dele; esta GUI não tem gerador, e
/// um selo que não gera nada prometeria o que não faz.
pub fn light_ai_reason() -> String {
    t!("light.ai.reason").into_owned()
}
/// O rótulo curto do selo desabilitado: não parece o botão mais ativo da tela.
pub fn light_ai_disabled_note() -> String {
    t!("light.ai.disabled_note").into_owned()
}

/// Corpo do keycap no esquema escuro do original: amostrado em `#3E3E3E` na
/// captura (`02-lighting.png`), não a lavagem mint que a primeira versão
/// pintava. A cor do efeito não entra no corpo da tecla.
pub const LIGHT_KEYCAP_BODY: Color32 = Color32::from_rgb(62, 62, 62);
/// Legenda do keycap: lavanda clara sobre o charcoal (o original usa texto
/// quase branco com um toque de lilás).
pub const LIGHT_KEYCAP_LEGEND: Color32 = Color32::from_rgb(0xE6, 0xE1, 0xF5);

/// Por que `Restaurar padrão` continua recusando — a recusa não some, ela passa
/// a morar no rodapé direito, com o motivo acessível no botão.
pub fn light_restore_refusal() -> String {
    t!("light.restore.refusal").into_owned()
}

/// O que ainda falta na camada por tecla: prova na placa, não mapa. É aviso, e
/// aviso não bloqueia o plano nem o diálogo.
pub fn light_layer_hw_warning() -> String {
    t!("light.layer.hw_warning").into_owned()
}

/// O motivo medido da recusa da leitura `0x8C` nesta firmware. A frase é a
/// mesma que a CLI imprime: o frame volta como eco, não como camada.
pub fn layer_echo_reason() -> String {
    t!("light.layer.echo_reason").into_owned()
}

/// O estado do recurso quando a leitura `0x8C` só devolve o próprio pedido.
/// Não é "planeje e confirme": sem leitura não existe base, plano nem escrita.
pub fn layer_unavailable_state() -> String {
    t!("light.layer.unavailable_firmware").into_owned()
}

/// `true` quando a mensagem de erro da leitura é a do eco (`0x8C` devolveu o
/// pedido byte a byte). A decisão é pelo texto do resultado, não pela família:
/// o mesmo código serve a qualquer firmware que um dia responda ou não.
pub fn is_echo_refusal(reason: &str) -> bool {
    reason.contains("ECO")
        || reason.contains("eco do pedido")
        || reason.contains("voltou como eco")
}

/// O que a última leitura da camada por tecla disse sobre o recurso.
///
/// Derivado de [`LightPage::layer_reading`] / [`LightPage::layer_error`], nunca
/// da família: `Available` só existe quando a placa devolveu os 378 bytes, e um
/// resultado `Unavailable` bloqueia o editor e o plano até uma leitura nova
/// responder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerAvailability {
    /// Nenhuma leitura nesta sessão: o editor ainda não tem base.
    Unread,
    /// A leitura devolveu a camada inteira: o editor e o plano funcionam.
    Available,
    /// A leitura falhou; `reason` é a mensagem do fio e `echo` diz se ela é a
    /// recusa medida (o frame volta como eco) ou outra falha.
    Unavailable { reason: String, echo: bool },
}

impl LayerAvailability {
    /// O editor por tecla (cor, aplicar, pintar) só com uma leitura que
    /// respondeu.
    pub fn edit_enabled(&self) -> bool {
        matches!(self, LayerAvailability::Available)
    }

    /// O `Confirmar cor da tecla` (em `Light Edit`) exige placa **e** uma
    /// leitura bem-sucedida. Quando `false`, o botão é desenhado desabilitado e
    /// não há caminho de escrita.
    pub fn plan_enabled(&self, board_present: bool) -> bool {
        board_present && self.edit_enabled()
    }

    /// O rótulo do estado do recurso. O caso medido é
    /// [`layer_unavailable_state()`], não uma promessa de plano.
    pub fn state_label(&self) -> String {
        match self {
            LayerAvailability::Unread => t!("light.layer.state_unread").into_owned(),
            LayerAvailability::Available => t!("light.layer.state_read").into_owned(),
            LayerAvailability::Unavailable { echo: true, .. } => layer_unavailable_state(),
            LayerAvailability::Unavailable { echo: false, .. } => {
                t!("light.layer.state_unavailable_session").into_owned()
            }
        }
    }

    /// A frase que a tela mostra no lugar de "leia a camada antes do plano".
    pub fn state_line(&self) -> String {
        match self {
            LayerAvailability::Unread => t!("light.layer.line_unread").into_owned(),
            LayerAvailability::Available => t!("light.layer.line_read").into_owned(),
            LayerAvailability::Unavailable { echo: true, .. } => t!(
                "light.layer.line_state_reason",
                state = layer_unavailable_state(),
                reason = layer_echo_reason()
            )
            .into_owned(),
            LayerAvailability::Unavailable { reason, echo: false } => t!(
                "light.layer.line_state_reason",
                state = t!("light.layer.state_unavailable_session").into_owned(),
                reason = reason
            )
            .into_owned(),
        }
    }

    /// Por que o plano (e qualquer escrita) não pode ser montado agora, ou
    /// `None` quando pode. É esta recusa que o clique do botão usa antes de
    /// tocar no codec: sem leitura não existe base.
    pub fn plan_refusal(&self) -> Option<String> {
        match self {
            LayerAvailability::Available => None,
            LayerAvailability::Unread => Some(t!("light.layer.refusal_unread").into_owned()),
            LayerAvailability::Unavailable { echo: true, .. } => Some(
                t!(
                    "light.layer.refusal_echo",
                    state = layer_unavailable_state(),
                    reason = layer_echo_reason()
                )
                .into_owned(),
            ),
            LayerAvailability::Unavailable { reason, echo: false } => Some(
                t!("light.layer.refusal_failed", reason = reason).into_owned(),
            ),
        }
    }

    /// O aviso de um clique no teclado desenhado quando ainda não há pintura
    /// por tecla: só a lavagem do efeito.
    pub fn key_paint_notice(&self) -> String {
        match self {
            LayerAvailability::Unavailable { echo: true, .. } => t!(
                "light.layer.paint_notice_echo",
                state = layer_unavailable_state(),
                reason = layer_echo_reason()
            )
            .into_owned(),
            other => t!(
                "light.layer.paint_notice_other",
                line = other.state_line()
            )
            .into_owned(),
        }
    }
}

/// O que um clique no teclado desenhado encontrou.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyTouch {
    /// A tecla tem LED na tabela medida: este é o índice da camada.
    Led(u8),
    /// A tecla não tem LED medido; o nome vai para o aviso.
    NoLed(&'static str),
}

/// Altura do rodapé do cartão: o único `Confirmar` e o selo `AI`, na mesma
/// linha. `Restaurar padrão` mora logo abaixo, ainda dentro do cartão, como no
/// original.
pub const LIGHT_FOOTER_HEIGHT: f32 = 34.0;
/// Altura da linha do `Restaurar padrão`, dentro do cartão, abaixo do rodapé.
pub const LIGHT_RESTORE_HEIGHT: f32 = 26.0;
/// Vão entre as duas colunas — a divisória vertical cai no meio dele.
pub const LIGHT_COLUMN_GAP: f32 = 22.0;
/// Fração da largura útil que `Light Effect` ocupa; o original mede 60:40.
pub const LIGHT_EFFECT_RATIO: f32 = 0.58;
/// Altura que as duas colunas precisam: quatro células de 34 px, os vãos e a
/// coluna direita inteira (cor, dois níveis e modo). O editor por tecla saiu
/// daqui e vive em `Light Edit`, então a coluna encurtou; o respiro extra no
/// pé mantém o select de "Modo de reprodução" acima da divisória do rodapé.
pub const LIGHT_COLUMNS_MIN_HEIGHT: f32 = 252.0;
/// Fração da largura útil que o teclado desenhado ocupa. Em 1440×960 a área
/// útil é 1119 px, então 0,746 × 1119 = 835 px — a largura do teclado do
/// original (o nosso estava preso em 640 px). A altura sai da proporção do
/// SVG do fornecedor (746×236), nunca de um número solto.
pub const LIGHT_KEYBOARD_WIDTH_RATIO: f32 = 0.746;
/// Teto de segurança para janelas muito largas: o teclado para de crescer em
/// 1000 px, senão em tela 4K ele engole o cartão inteiro.
pub const LIGHT_KEYBOARD_MAX_WIDTH: f32 = 1000.0;
/// A área útil do cartão na janela de 1440×960, medida na captura do original:
/// 1440 − 265 (rail) − 32 (margens) − 24 (padding do cartão) de largura, e a
/// altura que sobra entre o cabeçalho da página e a barra de status.
pub const LIGHT_CONTENT_AT_1440: Vec2 = Vec2::new(1119.0, 659.0);

/// Onde cada bloco do cartão único é desenhado. É função pura, então o encaixe
/// em 1440×960 é verificado sem abrir janela — e o desenho usa os mesmos
/// retângulos que o teste confere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingLayout {
    /// O teclado desenhado, centralizado no topo.
    pub keyboard: Rect,
    /// A divisória horizontal logo abaixo do teclado.
    pub divider_y: f32,
    /// A coluna esquerda (`Light Effect`).
    pub left: Rect,
    /// A coluna direita (`Light Edit`).
    pub right: Rect,
    /// Rodapé do cartão: o único `Confirmar` e o selo `AI`.
    pub actions: Rect,
    /// A linha do `Restaurar padrão`, abaixo do rodapé e ainda dentro do cartão.
    pub restore: Rect,
    /// A divisória que separa as colunas do rodapé.
    pub footer_divider_y: f32,
    /// Onde o cartão termina.
    pub bottom: f32,
}

/// Reparte a área útil em teclado, duas colunas e rodapé. O teclado cresce até
/// [`LIGHT_KEYBOARD_WIDTH_RATIO`] da largura útil (835 px em 1440×960) e a
/// altura sai da proporção do SVG; o rodapé fica sempre na base, então uma
/// janela mais baixa encurta as colunas em vez de empurrar o rodapé para fora.
pub fn lighting_layout(area: Rect) -> LightingLayout {
    let kb_w = (area.width() * LIGHT_KEYBOARD_WIDTH_RATIO)
        .clamp(240.0, LIGHT_KEYBOARD_MAX_WIDTH)
        .min(area.width());
    let kb_h = (kb_w * keygrid::SVG_HEIGHT / keygrid::SVG_WIDTH).min(area.height() * 0.45);
    // O cartão ocupa a altura que precisa, não a altura toda: abaixo dele a
    // página ainda tem as cartas de protocolo do modo diagnóstico. Numa
    // janela mais baixa ele encolhe.
    let needed = kb_h
        + 8.0
        + 8.0
        + LIGHT_COLUMNS_MIN_HEIGHT
        + LIGHT_FOOTER_HEIGHT
        + LIGHT_RESTORE_HEIGHT
        + 8.0;
    let area = Rect::from_min_size(area.min, Vec2::new(area.width(), area.height().min(needed)));
    let keyboard = Rect::from_min_size(
        egui::pos2(area.center().x - kb_w * 0.5, area.top()),
        Vec2::new(kb_w, kb_h),
    );
    let divider_y = keyboard.bottom() + 8.0;
    let footer_top =
        (area.bottom() - LIGHT_RESTORE_HEIGHT - LIGHT_FOOTER_HEIGHT).max(divider_y + 8.0);
    let columns = Rect::from_min_max(
        egui::pos2(area.left(), divider_y + 8.0),
        egui::pos2(area.right(), (footer_top - 8.0).max(divider_y + 9.0)),
    );
    let left_w = ((columns.width() - LIGHT_COLUMN_GAP) * LIGHT_EFFECT_RATIO).max(240.0);
    let left = Rect::from_min_max(
        columns.min,
        egui::pos2(columns.left() + left_w, columns.bottom()),
    );
    let right = Rect::from_min_max(
        egui::pos2(left.right() + LIGHT_COLUMN_GAP, columns.top()),
        columns.max,
    );
    let actions = Rect::from_min_max(
        egui::pos2(area.left(), footer_top),
        egui::pos2(area.right(), footer_top + LIGHT_FOOTER_HEIGHT),
    );
    let restore = Rect::from_min_max(
        egui::pos2(area.left() + 24.0, actions.bottom()),
        egui::pos2(area.right() - 24.0, area.bottom()),
    );
    LightingLayout {
        keyboard,
        divider_y,
        left,
        right,
        actions,
        restore,
        footer_divider_y: footer_top - 5.0,
        bottom: area.bottom(),
    }
}

/// `true` quando a área comporta o cartão inteiro: duas colunas com altura
/// suficiente, lado a lado, e o rodapé embaixo delas.
pub fn lighting_fits(area: Rect) -> bool {
    let layout = lighting_layout(area);
    layout.left.height() >= LIGHT_COLUMNS_MIN_HEIGHT
        && layout.right.height() >= LIGHT_COLUMNS_MIN_HEIGHT
        && layout.right.width() >= 300.0
        && !layout.left.intersects(layout.right)
        && layout.actions.top() >= layout.left.bottom()
        && layout.bottom <= area.bottom() + 0.5
}

/// Um botão da grade: o rótulo do vendor, a identidade do codec que ele nomeia
/// e o id de fio na família atual — ou o motivo de estar desabilitado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectCell {
    pub vendor: &'static str,
    pub effect: Option<CodecEffect>,
    pub id: Option<u8>,
    /// `Some(motivo)` quando o botão aparece desabilitado; nunca escondido.
    pub disabled: Option<String>,
}

impl EffectCell {
    /// Whether the button can be pressed for this family.
    pub fn available(&self) -> bool {
        self.disabled.is_none() && self.id.is_some()
    }

    /// The button's two lines: the vendor's name and the PT-BR label. A cell
    /// with no identity shows `—`, never a raw `id N` placeholder — the raw id
    /// lives only in the tooltip, after the names.
    pub fn label(&self) -> String {
        format!(
            "{}\n{}",
            self.vendor,
            self.effect
                .map(effect_name)
                .unwrap_or_else(|| "—".to_string())
        )
    }

    /// The tooltip: human name first, then the wire id and the codec key.
    pub fn hover(&self) -> String {
        match (self.effect, self.id) {
            (Some(effect), Some(id)) => format!(
                "{} — {} · id {} ({})",
                self.vendor,
                effect_name(effect),
                id,
                effect.key()
            ),
            _ => self
                .disabled
                .clone()
                .unwrap_or_else(|| format!("{}: sem id nesta família", self.vendor)),
        }
    }

    /// The product tooltip: the two names only, with no wire id or codec key.
    /// The diagnostic [`Self::hover`] stays behind the debug gate.
    pub fn product_hover(&self) -> String {
        match self.effect {
            Some(effect) => format!("{} — {}", self.vendor, effect_name(effect)),
            None => t!("light.cell.unavailable_board", vendor = self.vendor).into_owned(),
        }
    }

    /// Resolve a cell from the identity **and** the id that would go on the
    /// wire, so a table that hands over the wrong family's id (for example the
    /// base id 25 of `LightUserColor`, which yc500 sends as 66) is caught here
    /// and drawn disabled instead of sending a byte the board never accepts.
    pub fn resolve(
        family: Family,
        vendor: &'static str,
        effect: Option<CodecEffect>,
        id: Option<u8>,
    ) -> Self {
        let Some(effect) = effect else {
            return Self {
                vendor,
                effect: None,
                id: None,
                disabled: Some(
                    t!("light.cell.not_codec_identity", vendor = vendor).into_owned(),
                ),
            };
        };
        let Some(id) = id else {
            return Self {
                vendor,
                effect: Some(effect),
                id: None,
                disabled: Some(
                    t!("light.cell.no_wire_id", effect = effect.en()).into_owned(),
                ),
            };
        };
        if !CodecEffect::accepts(family, id) {
            return Self {
                vendor,
                effect: Some(effect),
                id: None,
                disabled: Some(
                    t!(
                        "light.cell.id_not_in_table",
                        effect = effect.en(),
                        id = id,
                        family = family.name(),
                        range = effects::mode_range(family)
                    )
                    .into_owned(),
                ),
            };
        }
        Self {
            vendor,
            effect: Some(effect),
            id: Some(id),
            disabled: None,
        }
    }
}

/// One vendor-grid button, resolved for `family`.
pub fn effect_cell(family: Family, vendor: &'static str) -> EffectCell {
    // The 18th button of the vendor grid is `LightNeon`, whose English label is
    // exactly `Spectrum Cycle` (`re/vendor/bundle.pretty.js:3957`,
    // `spectrumCycle: \`Spectrum Cycle\``; the `LightNeon` key carries the same
    // label). `LightDazzing` is a *different* key — `Colorful Cross`, id 16 —
    // so resolving by label must never let the two collide. The explicit pin
    // keeps that map stable even if the catalog normalisation changes.
    let effect = if vendor == "Spectrum Cycle" {
        Some(CodecEffect::SpectrumCycle)
    } else {
        CodecEffect::from_label(vendor)
    };
    match effect {
        Some(effect) => EffectCell::resolve(family, vendor, Some(effect), Some(effect.id(family))),
        None => EffectCell::resolve(family, vendor, None, None),
    }
}

/// The 20 vendor buttons, in the official app's order, for one family.
pub fn vendor_grid(family: Family) -> Vec<EffectCell> {
    VENDOR_EFFECT_GRID
        .iter()
        .map(|vendor| effect_cell(family, vendor))
        .collect()
}

/// The three sub-tabs of the official screen (`Light` / `Light Edit` /
/// `My Works`), in that order. They are drawn before any board check, so the
/// empty screen still shows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightTab {
    #[default]
    Light,
    Edit,
    Works,
}

impl LightTab {
    pub const ALL: [LightTab; 3] = [LightTab::Light, LightTab::Edit, LightTab::Works];

    pub fn title(self) -> String {
        match self {
            LightTab::Light => t!("light.tab.light").into_owned(),
            LightTab::Edit => t!("light.tab.edit").into_owned(),
            LightTab::Works => t!("light.tab.works").into_owned(),
        }
    }

    pub fn hint(self) -> String {
        match self {
            LightTab::Light => t!("light.tab.hint_light").into_owned(),
            LightTab::Edit => t!("light.tab.hint_edit").into_owned(),
            LightTab::Works => t!("light.tab.hint_works").into_owned(),
        }
    }
}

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
/// when a name is published it is used here, and the clean UI falls back to
/// `Padrão` instead of showing the index. The debug UI keeps the index and the
/// family because that is the diagnostic reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightPlaybackOption {
    pub id: u8,
    pub label: String,
}

/// Product names for the playback nibble, by (`family`, option).
///
/// The vendor does **not** keep a static table: the selector is filled from
/// `option_arr`, built at runtime as `option_arr: L.options ?? []` from the
/// model's light-type entry (`re/analysis/js/index.beauty.js`, `灯光设置`), and
/// those entries carry effect *options* (direction/pattern: `向右`, `向左`,
/// `图案1`, `upright`/`separate`/`intersect` for `LightMusicFollow2`), never a
/// nibble→play-mode name list. The HE65 V2 light modules
/// (`re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`) encode `option << 4`
/// for `LightMusicFollow2/3` and `LightUserPicture` without naming the values.
/// The `Music` the original screenshot shows is that runtime `option_arr`
/// value; no bundle file proves which nibble it belongs to, so the table stays
/// empty and the clean UI says `Padrão` instead of inventing a name. A family
/// whose names become provable adds its rows here — the clean UI never shows
/// the raw index in place of a name.
pub const LIGHT_PLAYBACK_NAMES: &[(&str, u8, &str)] = &[];

/// The product name of a playback option, when the model publishes one.
pub fn playback_product_name(family: Family, option: u8) -> Option<&'static str> {
    LIGHT_PLAYBACK_NAMES
        .iter()
        .find(|(name, id, _)| *name == family.name() && *id == option)
        .map(|(_, _, label)| *label)
}

/// The label of one playback mode: the product name in the clean UI (or
/// `Padrão` when no name is published); the index and the family only with the
/// debug flag on.
pub fn playback_option_label(
    family: Family,
    option: u8,
    product: Option<&str>,
    debug: bool,
) -> String {
    if debug {
        format!("opção {option} · {}", family.name())
    } else {
        product
            .map(|name| name.to_string())
            .unwrap_or_else(|| t!("light.playback.default").into_owned())
    }
}

/// The entries the `灯光播放模式` selector offers.
///
/// With debug on, all 16 nibbles with the family suffix (the diagnostic
/// reading). With it off, only modes that have a product name; when the model
/// publishes none, a single `Padrão` entry — never `opção N`.
pub fn light_playback_options(family: Family, debug: bool) -> Vec<LightPlaybackOption> {
    let mut options: Vec<LightPlaybackOption> = (0..=LED_OPTION_MAX)
        .filter_map(|id| {
            let product = playback_product_name(family, id);
            if debug || product.is_some() {
                Some(LightPlaybackOption {
                    id,
                    label: playback_option_label(family, id, product, debug),
                })
            } else {
                None
            }
        })
        .collect();
    if options.is_empty() {
        options.push(LightPlaybackOption {
            id: 0,
            label: t!("light.playback.default").into_owned(),
        });
    }
    options
}

/// Set the playback option through the codec, refusing 16+ instead of letting
/// the nibble shift truncate it into a different index.
pub fn set_light_playback_option(param: &mut LedParam, option: u8) -> Result<u8, String> {
    param
        .set_option(option)
        .map_err(|error| {
            t!("light.playback.refused", option = option, error = error).into_owned()
        })?;
    Ok(param.playback_option())
}

/// Direção da tecla de ciclo de efeito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectDirection {
    /// Próximo efeito (`Effect Inc`, `0x0D 01 01 00`).
    Next,
    /// Efeito anterior (`Effect Dec`, `0x0D 01 02 00`).
    Previous,
}

impl EffectDirection {
    pub fn label(self) -> &'static str {
        match self {
            EffectDirection::Next => "próximo efeito",
            EffectDirection::Previous => "efeito anterior",
        }
    }

    /// O nome canônico na tabela do codec.
    pub fn keycode_name(self) -> &'static str {
        match self {
            EffectDirection::Next => "Effect Inc",
            EffectDirection::Previous => "Effect Dec",
        }
    }
}

/// A tecla que cicla o modo de luz, lida da tabela do codec.
///
/// O fornecedor tem as duas direções como keycodes de firmware (`0x0D 01 01` e
/// `0x0D 01 02`); esta tela só **nomeia** os dois e manda atribuir no keymap.
/// Nenhum byte é escrito aqui — quem grava é o slot de tecla do Remapeamento,
/// com o `writeflow` de sempre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectCycleKey {
    pub direction: EffectDirection,
    /// Nome canônico na tabela (`Effect Inc` / `Effect Dec`).
    pub name: &'static str,
    /// Os quatro bytes do slot, exatamente os da tabela.
    pub bytes: [u8; 4],
}

impl EffectCycleKey {
    /// `0D 01 01 00` no formato que a CLI e o mapa mostram.
    pub fn wire(&self) -> String {
        format!(
            "{:02X} {:02X} {:02X} {:02X}",
            self.bytes[0], self.bytes[1], self.bytes[2], self.bytes[3]
        )
    }

    /// A linha do cartão.
    pub fn describe(&self) -> String {
        format!(
            "{} · {} · `{}` (atribuir na aba Teclado; esta tela não escreve keymap)",
            self.direction.label(),
            self.name,
            self.wire()
        )
    }
}

/// As duas teclas de ciclo, resolvidas por NOME na tabela do codec.
///
/// Um nome que sumisse da tabela viraria `Err` com o motivo — nunca um byte
/// inventado para a tela continuar bonita.
pub fn effect_cycle_keys() -> Result<[EffectCycleKey; 2], String> {
    let mut out = [EffectCycleKey {
        direction: EffectDirection::Next,
        name: "",
        bytes: [0; 4],
    }; 2];
    for (slot, direction) in out.iter_mut().zip([
        EffectDirection::Next,
        EffectDirection::Previous,
    ]) {
        let name = direction.keycode_name();
        let keycode = royuan_codec::keycodes::lookup(name)
            .map_err(|error| format!("{name}: a tabela de keycodes não tem esta entrada ({error})"))?;
        *slot = EffectCycleKey {
            direction,
            name: keycode.name,
            bytes: keycode.bytes,
        };
    }
    Ok(out)
}

/// One effect from the codec's per-family table, with the PT-BR label this
/// screen shows. Both the id and the effect come from
/// [`royuan_codec::effects::Effect::table`]; no literal here can add a mode the
/// board does not accept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectOption {
    pub id: u8,
    pub effect: CodecEffect,
    pub label: String,
}

impl EffectOption {
    /// The literal pair the PT label alone does not carry: the vendor's
    /// English name, the codec key and the wire id. Never a bare `id N`.
    pub fn pair_label(&self) -> String {
        format!(
            "{} · {} · id {}",
            self.effect.en(),
            self.effect.key(),
            self.id
        )
    }
}

/// PT-BR label for one codec variant. A new variant in the codec is a compile
/// error here, so the screen can never silently drop an effect.
pub fn effect_name(effect: CodecEffect) -> String {
    match effect {
        CodecEffect::Off => t!("effect.name.off").into_owned(),
        CodecEffect::AlwaysOn => t!("effect.name.always_on").into_owned(),
        CodecEffect::Breathing => t!("effect.name.breathing").into_owned(),
        CodecEffect::SpectrumCycle => t!("effect.name.spectrum_cycle").into_owned(),
        CodecEffect::Wave => t!("effect.name.wave").into_owned(),
        CodecEffect::Ripple => t!("effect.name.ripple").into_owned(),
        CodecEffect::Starlight => t!("effect.name.starlight").into_owned(),
        CodecEffect::Stream => t!("effect.name.stream").into_owned(),
        CodecEffect::Shadow => t!("effect.name.shadow").into_owned(),
        CodecEffect::MountainWave => t!("effect.name.mountain_wave").into_owned(),
        CodecEffect::SineWave => t!("effect.name.sine_wave").into_owned(),
        CodecEffect::ColorSpring => t!("effect.name.color_spring").into_owned(),
        CodecEffect::FlowerWave => t!("effect.name.flower_wave").into_owned(),
        CodecEffect::Custom => t!("effect.name.custom").into_owned(),
        CodecEffect::KillTwoBirds => t!("effect.name.kill_two_birds").into_owned(),
        CodecEffect::CircleWave => t!("effect.name.circle_wave").into_owned(),
        CodecEffect::ColorfulCross => t!("effect.name.colorful_cross").into_owned(),
        CodecEffect::SnowFall => t!("effect.name.snow_fall").into_owned(),
        CodecEffect::Meteor => t!("effect.name.meteor").into_owned(),
        CodecEffect::TracelessSnowstep => t!("effect.name.traceless_snowstep").into_owned(),
        CodecEffect::MusicFollow3 => t!("effect.name.music_follow_3").into_owned(),
        CodecEffect::LightShadow => t!("effect.name.light_shadow").into_owned(),
        CodecEffect::MusicFollow2 => t!("effect.name.music_follow_2").into_owned(),
        CodecEffect::Train => t!("effect.name.train").into_owned(),
        CodecEffect::Endless => t!("effect.name.endless").into_owned(),
        CodecEffect::UserColor => t!("effect.name.user_color").into_owned(),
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
            label: effect_name(effect),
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

/// Five presets, all inside the ranges the fields accept. Brightness is the
/// vendor's 0..=4 level ([`BRIGHTNESS_LEVELS`]), not a raw byte.
pub const PRESETS: &[Preset] = &[
    Preset { name: "Branco fixo", effect: 1, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], random_color: false },
    Preset { name: "Respiração azul", effect: 2, speed: 2, brightness: 2, rgb: [0x00, 0x00, 0xFF], random_color: false },
    Preset { name: "Onda aleatória", effect: 4, speed: 2, brightness: 4, rgb: [0xFF, 0xFF, 0xFF], random_color: true },
    Preset { name: "Estrelas", effect: 6, speed: 1, brightness: 3, rgb: [0xFF, 0xFF, 0xFF], random_color: true },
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
    ("Custom Color", "Cor personalizada"),
    ("Shining", "Shining"),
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
    ("Light Edit", "Avançado"),
    ("My Works", "Minhas obras"),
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
            LightField::Brightness => BRIGHTNESS_LEVEL_MAX,
            LightField::Red | LightField::Green | LightField::Blue => COLOUR_MAX,
            LightField::Option => OPTION_MAX,
        }
    }

    pub fn max(self) -> u8 {
        self.max_for(Family::Gen2)
    }

    pub fn label(self) -> String {
        match self {
            LightField::Effect => t!("light.field.effect").into_owned(),
            LightField::Speed => t!("light.field.speed").into_owned(),
            LightField::Brightness => t!("light.field.brightness").into_owned(),
            LightField::Option => t!("light.field.option").into_owned(),
            LightField::Red => "R".to_string(),
            LightField::Green => "G".to_string(),
            LightField::Blue => "B".to_string(),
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
    /// The drawn key has no LED in the measured table, so it cannot be painted.
    KeyWithoutLed { name: &'static str },
    /// The per-key layer's own refusal (base missing, slot outside the table).
    Layer(LayerError),
}

impl std::fmt::Display for LightError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LightError::NoBoard => write!(f, "{}", t!("device.none_selected")),
            LightError::FamilyUnsupported(family) => write!(
                f,
                "{}",
                t!("light.error.family_unsupported", family = family)
            ),
            LightError::FieldRange { field, value, max } => write!(
                f,
                "{}",
                t!(
                    "light.error.field_range",
                    field = field.label(),
                    value = value,
                    max = max
                )
            ),
            LightError::Codec(error) => {
                write!(f, "{}", t!("light.error.codec_refused", error = error))
            }
            LightError::EffectRefused {
                id,
                family,
                allowed,
            } => write!(
                f,
                "{}",
                t!(
                    "light.error.effect_refused",
                    id = id,
                    family = family,
                    allowed = allowed
                )
            ),
            LightError::SledRefused { effect, family } => write!(
                f,
                "{}",
                t!(
                    "light.error.sled_refused",
                    effect = effect,
                    family = family
                )
            ),
            LightError::SledIdRefused {
                id,
                family,
                allowed,
            } => write!(
                f,
                "{}",
                t!(
                    "light.error.sled_id_refused",
                    id = id,
                    family = family,
                    allowed = allowed
                )
            ),
            LightError::SledBrightnessOutOfRange {
                value,
                min,
                max,
                model,
            } => write!(
                f,
                "{}",
                t!(
                    "light.error.sled_brightness_range",
                    value = value,
                    min = min,
                    max = max,
                    model = model
                )
            ),
            LightError::PowerSaveReadOnly { family, opcode } => write!(
                f,
                "{}",
                t!(
                    "light.error.power_save_read_only",
                    family = family,
                    opcode = format!("{opcode:02x}")
                )
            ),
            LightError::PowerSaveBaseMissing => {
                write!(f, "{}", t!("light.error.power_save_base_missing"))
            }
            LightError::NoEnginePath { operation, opcode } => write!(
                f,
                "{}",
                t!(
                    "light.error.no_engine_path",
                    operation = operation,
                    opcode = format!("{opcode:02x}")
                )
            ),
            LightError::NoReadPath { opcode } => write!(
                f,
                "{}",
                t!(
                    "light.error.no_read_path",
                    opcode = format!("{opcode:02x}")
                )
            ),
            LightError::KeySelectionEmpty => {
                write!(f, "{}", t!("light.error.key_selection_empty"))
            }
            LightError::KeyCountOutOfRange { value, max } => write!(
                f,
                "{}",
                t!("light.error.key_count_range", value = value, max = max)
            ),
            LightError::KeyWithoutLed { name } => write!(
                f,
                "{}: {}",
                perkey_layer::legend(name),
                perkey_layer::NO_LED_REASON
            ),
            LightError::Layer(error) => write!(f, "{error}"),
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
    /// The per-key colour layer: own colour per measured LED, plus the
    /// selected key. Keyed by the LED index of `HE65_V2_SLOTS`, never by a
    /// guessed position.
    pub layer: KeyLayer,
    /// Colour the per-key editor applies to the selected key.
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
            layer: KeyLayer::default(),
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
        let brightness = brightness_byte(self.brightness)?;
        let flags = if self.random_color {
            // Shining (炫彩) is this nibble, never a mode of its own.
            LedFlags::from_code(RANDOM_COLOR_FLAG)
        } else {
            LedFlags::Fixed
        };
        Ok(LedParam::new(
            self.effect,
            speed,
            brightness,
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

    /// Pinta a tecla em edição com [`LightDraft::key_colour`]. `Err` quando a
    /// tecla não tem LED medido — nada é gravado num índice inventado.
    pub fn paint_selected(&mut self) -> Result<(), u8> {
        let Some(slot) = self.layer.selected() else {
            return Ok(());
        };
        self.layer.set(slot, self.key_colour)
    }

    /// A cor que o teclado desenha: a cor própria da tecla quando o rascunho
    /// tem uma, senão a lavagem do efeito. O segundo valor diz qual das duas.
    pub fn colour_of(&self, slot: u8) -> ([u8; 3], bool) {
        match self.layer.colour(slot) {
            Some(rgb) => (rgb, true),
            None => (self.rgb, false),
        }
    }
}

/// Um clique da grade vira um campo validado do rascunho. `None` (hover, sem
/// clique) não muda nada; um id ausente da tabela da família é uma recusa
/// tipada do [`LightDraft::set_field`] e também não escreve no rascunho.
fn apply_picked_effect(
    draft: &mut LightDraft,
    family: Family,
    picked: Option<u8>,
) -> Option<Result<u8, LightError>> {
    picked.map(|id| draft.set_field(family, LightField::Effect, u16::from(id)))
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

    /// Send the plan on the session's worker slot: `SET_LEDPARAM` then a
    /// `GET_LEDPARAM` read-back in the same transport. A dry-run opens no HID.
    pub fn send(&self) -> Result<LightOutcome, String> {
        crate::session::send_lighting(self)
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
            Err(_) => t!(
                "light.plan.mode_out_of_table",
                mode = self.param.mode
            )
            .into_owned(),
        }
    }

    /// The sentence the dialog and the status line share.
    pub fn describe(&self) -> String {
        t!(
            "light.plan.describe",
            effect = self.effect_text(),
            speed = self.param.speed.host(),
            level = brightness_level(self.param.brightness).unwrap_or(255),
            level_name = brightness_level(self.param.brightness)
                .map(brightness_name)
                .unwrap_or_else(|| t!("light.brightness_name.out_of_scale").into_owned()),
            byte = self.param.brightness,
            colour = format!(
                "{:02x}{:02x}{:02x}",
                self.param.rgb.r, self.param.rgb.g, self.param.rgb.b
            ),
            flags = self.param.flags.code()
        )
        .into_owned()
    }
}

/// What the global-effect send produced. `before` and `after` are the two
/// `0x87` readings around the one `0x07` frame, absent when the board echoed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightOutcome {
    pub sent: bool,
    pub before: Option<LedParam>,
    pub after: Option<LedParam>,
    pub verdict: LightVerdict,
}

impl LightOutcome {
    /// A dry-run outcome: no transport was opened.
    pub fn simulated(plan: &LightPlan) -> Self {
        Self {
            sent: false,
            before: plan.before,
            after: None,
            verdict: LightVerdict::Simulated,
        }
    }

    /// The verdict with the two readings the operator can compare.
    pub fn describe(&self) -> String {
        let before = self.before.map(param_line).unwrap_or_else(|| {
            t!("light.confirm.before_unread").into_owned()
        });
        let after = self.after.map(param_line).unwrap_or_else(|| {
            t!("light.verdict.unverified").into_owned()
        });
        let verdict = match &self.verdict {
            LightVerdict::Simulated => t!("light.verdict.simulated").into_owned(),
            LightVerdict::Verified => t!("light.verdict.verified").into_owned(),
            LightVerdict::Unverified => t!("light.verdict.unverified").into_owned(),
            LightVerdict::Mismatch { expected, got } => t!(
                "light.verdict.mismatch",
                expected = expected,
                got = got
            )
            .into_owned(),
        };
        t!(
            "light.outcome.line",
            verdict = verdict,
            before = before,
            after = after
        )
        .into_owned()
    }
}

/// One reading in the outcome line, using the dialog's own mode/brightness row.
fn param_line(param: LedParam) -> String {
    t!(
        "light.confirm.before_mode_line",
        mode = param.mode,
        brightness = param.brightness
    )
    .into_owned()
}

impl LayerPlan {
    /// O plano a partir da página: a placa dá o par USB, o modelo e a família; o
    /// rascunho dá as triplas; a leitura da camada é a base obrigatória.
    pub fn prepare_for(
        board: Option<&BoardInfo>,
        draft: &LightDraft,
        base: Option<&[u8]>,
        dry_run: bool,
    ) -> Result<Self, LightError> {
        let (vendor_id, product_id, model, family) = LightPlan::context(board)?;
        Self::prepare(
            vendor_id,
            product_id,
            &model,
            family,
            &draft.layer,
            base,
            dry_run,
        )
        .map_err(LightError::Layer)
    }
}

/// The dialog for the seven per-key pages.
pub(crate) fn confirm_view_layer(plan: &LayerPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        t!("light.confirm.simulate").into_owned()
    } else {
        t!("light.confirm.send_pages").into_owned()
    };
    let mut view = ConfirmView::new(
        t!("light.confirm.layer_title", model = plan.model).into_owned(),
        primary,
    )
    .row(
        t!("light.row.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("light.row.keys").into_owned(), plan.changed_line())
    .row(
        t!("light.row.layer").into_owned(),
        t!("light.confirm.layer_bytes", count = plan.layer.len()).into_owned(),
    )
    .row(
        t!("light.row.pages").into_owned(),
        t!(
            "light.confirm.pages_of",
            pages = plan.pages(),
            total = per_key::PAGE_BYTES,
            last = per_key::LAYER_LAST
        )
        .into_owned(),
    )
    .frame_caption(t!("light.confirm.layer_frame_caption").into_owned())
    .frame(plan.first_page_hex())
    .hint(t!("light.confirm.layer_hint").into_owned())
    .warning(t!("light.confirm.layer_warning").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("light.confirm.dry_pages_note").into_owned());
    if plan.dry_run {
        view = view.note(t!("light.confirm.dry_pages_simulate_note").into_owned());
    }
    view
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
                .on_hover_text(
                    t!("light.colour.palette_hover", index = index).into_owned(),
                )
                .clicked()
            {
                *rgb = value;
                picked = true;
            }
        }
    });
    picked
}

/// A two-choice control with real button chrome, like the original's
/// `Shining` / `Custom Color`: the selected one is mint with `p.text` ink
/// (7,4:1), the other is a sunken grey button. Both use the same width.
pub fn choice_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let p = theme.palette;
    let (fill, stroke, ink) = if selected {
        (p.accent, p.accent, p.text)
    } else {
        (p.surface_sunken, p.border, p.text_muted)
    };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(theme.type_scale.small)
                .color(ink),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(theme.radius.sm())
        .min_size(Vec2::new(width, 26.0)),
    )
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
            LightVerdict::Simulated => t!("light.verdict.simulated").into_owned(),
            LightVerdict::Verified => t!("light.verdict.verified").into_owned(),
            LightVerdict::Unverified => t!("light.verdict.unverified").into_owned(),
            LightVerdict::Mismatch { expected, got } => t!(
                "light.verdict.mismatch",
                expected = expected,
                got = got
            )
            .into_owned(),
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
        t!(
            "light.sled.describe",
            key = self.param.effect.key(),
            en = self.param.effect.en(),
            speed = self.param.speed,
            brightness = self.param.brightness,
            option = self.param.option,
            mode = if self.param.dazzle {
                t!("light.sled.dazzle").into_owned()
            } else {
                t!("light.sled.fixed_colour").into_owned()
            },
            colour = format!(
                "{:02x}{:02x}{:02x}",
                self.param.rgb.r, self.param.rgb.g, self.param.rgb.b
            )
        )
        .into_owned()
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

/// The per-key colour layer as read from the board (`LOAD_CUSTOM_LAYER 0x8C`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerReading {
    pub family: Family,
    /// The 378 bytes the board returned.
    pub layer: Vec<u8>,
    pub note: String,
}

impl LayerReading {
    /// Quantas triplas não são preto — o que a placa já tem pintado.
    pub fn painted(&self) -> usize {
        self.layer
            .chunks_exact(3)
            .filter(|triple| triple != &[0, 0, 0])
            .count()
    }

    pub fn describe(&self) -> String {
        t!(
            "light.layer_reading.describe",
            keys = per_key::LAYER_KEYS,
            painted = self.painted(),
            bytes = self.layer.len()
        )
        .into_owned()
    }
}

/// What a per-key layer send produced. `after` is the read-back layer, absent
/// when the board did not answer the second read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerOutcome {
    pub sent: bool,
    pub after: Option<Vec<u8>>,
    pub verdict: LightVerdict,
}

impl LayerOutcome {
    /// A dry-run outcome: no transport was opened.
    pub fn simulated() -> Self {
        Self {
            sent: false,
            after: None,
            verdict: LightVerdict::Simulated,
        }
    }

    pub fn describe(&self) -> String {
        match &self.verdict {
            LightVerdict::Simulated => t!("light.verdict.simulated").into_owned(),
            LightVerdict::Verified => t!("light.verdict.verified_triple").into_owned(),
            LightVerdict::Unverified => {
                t!("light.verdict.unverified_second_read").into_owned()
            }
            LightVerdict::Mismatch { expected, got } => t!(
                "light.verdict.mismatch",
                expected = expected,
                got = got
            )
            .into_owned(),
        }
    }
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

/// Shown wherever a light write is paused because the board is in power save.
pub fn power_save_edit_lock() -> String {
    t!("light.power_save.lock").into_owned()
}

/// Reason a light write is paused, from the last power-save reading alone.
///
/// Only a reading that says the mode is on locks anything: a desired-but-not-
/// written switch or a failed read is not a state of the board, and inventing
/// a lock from it would block editing for no measured reason.
pub fn power_save_lock(reading: Option<&PowerSaveReading>) -> Option<String> {
    match reading {
        Some(reading) if reading.power_save => Some(power_save_edit_lock()),
        _ => None,
    }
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
        t!(
            "light.power_save.describe",
            state = if self.enabled {
                t!("light.state.on").into_owned()
            } else {
                t!("light.state.off").into_owned()
            }
        )
        .into_owned()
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
            LightVerdict::Simulated => t!("light.verdict.simulated").into_owned(),
            LightVerdict::Verified => t!("light.verdict.verified").into_owned(),
            LightVerdict::Unverified => t!("light.verdict.unverified").into_owned(),
            LightVerdict::Mismatch { expected, got } => t!(
                "light.verdict.mismatch",
                expected = expected,
                got = got
            )
            .into_owned(),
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
    /// Read the per-key colour layer (`LOAD_CUSTOM_LAYER 0x8C`).
    ReadLayer,
    /// Build the per-key layer plan and open the confirmation.
    PlanLayer,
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
    /// Which of the three official sub-tabs is open. Drawn before the board
    /// check, so an empty screen still shows `Light / Light Edit / My Works`.
    pub(crate) tab: LightTab,
    pub(crate) draft: LightDraft,
    /// Last state read from a board in this session, when one exists.
    pub(crate) reading: Option<LedParam>,
    /// Why the last read did not produce a state.
    pub(crate) read_error: Option<LightError>,
    /// The last plan the dialog accepted (dry-run or refused).
    pub(crate) last_plan: Option<LightPlan>,
    /// The last global-effect outcome: verdict plus the two `0x87` readings.
    pub(crate) last_outcome: Option<LightOutcome>,
    /// A local note for the shell's status line.
    pub(crate) notice: Option<(bool, String)>,
    /// HS state of the global colour field, kept next to the RGB it produces.
    pub(crate) colour_hs: canvas::Hs,
    /// HS state of the per-key colour field.
    pub(crate) key_hs: canvas::Hs,
    /// The per-key layer as last read from the board, and why a read failed.
    pub(crate) layer_reading: Option<LayerReading>,
    pub(crate) layer_error: Option<String>,
    pub(crate) layer_outcome: Option<LayerOutcome>,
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
    /// `My Works`: the effect library on disk, the name/note of a new work and
    /// the two-step rename/delete targets.
    pub(crate) works: Vec<effectlib::EffectEntry>,
    pub(crate) works_loaded: bool,
    pub(crate) works_error: Option<String>,
    pub(crate) work_name: String,
    pub(crate) work_note: String,
    pub(crate) work_rename: Option<(std::path::PathBuf, String)>,
    pub(crate) work_delete: Option<std::path::PathBuf>,
    /// Index of the extracted model geometry the per-key preview draws. The
    /// keyboard page owns the same index; `show_light` copies it here.
    pub(crate) geometry: usize,
}

impl Default for LightPage {
    fn default() -> Self {
        let draft = LightDraft::default();
        Self {
            tab: LightTab::Light,
            colour_hs: canvas::Hs::from_rgb(draft.rgb),
            key_hs: canvas::Hs::from_rgb(draft.key_colour),
            draft,
            reading: None,
            read_error: None,
            last_plan: None,
            last_outcome: None,
            notice: None,
            layer_reading: None,
            layer_error: None,
            layer_outcome: None,
            sled_hs: canvas::Hs::from_rgb([0xFF, 0xFF, 0xFF]),
            sled: SledDraft::default(),
            sled_reading: None,
            sled_outcome: None,
            sled_error: None,
            power_save: None,
            power_save_error: None,
            power_save_desired: false,
            power_save_outcome: None,
            works: Vec::new(),
            works_loaded: false,
            works_error: None,
            work_name: String::new(),
            work_note: String::new(),
            work_rename: None,
            work_delete: None,
            geometry: crate::keyboard::default_layout_index(),
        }
    }
}

impl LightPage {
    pub(crate) fn take_notice(&mut self) -> Option<(bool, String)> {
        self.notice.take()
    }

    /// O estado do recurso por tecla, decidido **só** pelo resultado da última
    /// leitura: bytes devolvidos → disponível; erro → indisponível com o motivo.
    /// A família nunca decide — uma firmware futura que responda reabre o
    /// editor sem mudar este código.
    pub(crate) fn layer_availability(&self) -> LayerAvailability {
        if self.layer_reading.is_some() {
            return LayerAvailability::Available;
        }
        match &self.layer_error {
            Some(reason) => LayerAvailability::Unavailable {
                reason: reason.clone(),
                echo: is_echo_refusal(reason),
            },
            None => LayerAvailability::Unread,
        }
    }

    /// A cor própria de um LED, quando o desenho pode mostrá-la. Sem leitura
    /// bem-sucedida não há pintura por tecla: o teclado fica com a lavagem do
    /// efeito, nunca com um rascunho que a placa não confirmou.
    pub(crate) fn layer_paint(&self, slot: u8) -> Option<[u8; 3]> {
        if self.layer_availability().edit_enabled() {
            self.draft.layer.colour(slot)
        } else {
            None
        }
    }

    /// Um clique no teclado desenhado. Com a camada legível, seleciona o LED
    /// medido e devolve o convite a pintar; sem leitura, devolve só o motivo e
    /// não muda a seleção — nada de prometer pintura por tecla.
    pub(crate) fn touch_led(&mut self, slot: u8) -> (bool, String) {
        let availability = self.layer_availability();
        if !availability.edit_enabled() {
            return (false, availability.key_paint_notice());
        }
        let Some(key) = perkey_layer::key_for_led_slot(slot) else {
            return (false, perkey_layer::NO_LED_REASON.to_string());
        };
        self.draft.layer.select(Some(slot));
        if self.draft.layer.colour(slot).is_none() {
            self.draft.key_colour = self.draft.colour_of(slot).0;
        }
        (
            true,
            t!(
                "light.key.selected_hint",
                key = perkey_layer::legend(key.name)
            )
            .into_owned(),
        )
    }

    /// Monta o plano da camada para um clique em `Plano por tecla`. A primeira
    /// condição é a leitura: `Unavailable`/`Unread` devolvem a recusa com o
    /// motivo medido e **nenhum** frame é montado.
    pub(crate) fn layer_plan_request(
        &self,
        board: Option<&BoardInfo>,
        dry_run: bool,
    ) -> Result<LayerPlan, String> {
        if let Some(refusal) = self.layer_availability().plan_refusal() {
            return Err(refusal);
        }
        let base = self.layer_reading.as_ref().map(|reading| reading.layer.as_slice());
        LayerPlan::prepare_for(board, &self.draft, base, dry_run).map_err(|error| error.to_string())
    }

    /// Draw the form. Returns the shell request instead of touching the shell,
    /// so the page never borrows the app twice.
    ///
    /// The three official sub-tabs are drawn **before** the board check: an
    /// empty screen keeps its `Light / Light Edit / My Works` navigation and
    /// each tab explains what it would do with a board.
    pub(crate) fn body(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        app_dry_run: bool,
    ) -> Option<LightRequest> {
        let mut request = None;
        self.tab_bar(ui, theme);
        ui.add_space(8.0);
        match self.tab {
            LightTab::Light => self.light_tab(ui, theme, board, app_dry_run, &mut request),
            LightTab::Edit => self.edit_tab(ui, theme, board, app_dry_run, &mut request),
            LightTab::Works => self.works_tab(ui, theme, board),
        }
        request
    }

    /// The three sub-tabs, always on screen. The active one keeps the text
    /// colour and gets a teal underline; no filled pill, which is what the
    /// original draws and what the clean UI reads as one row of labels.
    fn tab_bar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let width = ui.available_width();
        let bar = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                for tab in LightTab::ALL {
                    let selected = self.tab == tab;
                    let text = RichText::new(tab.title())
                        .size(theme.type_scale.button)
                        .color(if selected { p.text } else { p.text_muted });
                    let response = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                    if selected {
                        // Sublinhado teal de 2 px, do tamanho exato do rótulo.
                        let rect = response.rect;
                        ui.painter().line_segment(
                            [
                                egui::pos2(rect.left(), rect.bottom() + 3.0),
                                egui::pos2(rect.right(), rect.bottom() + 3.0),
                            ],
                            Stroke::new(2.0_f32, p.accent),
                        );
                    }
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        self.tab = tab;
                    }
                    response.on_hover_text(tab.hint());
                }
            })
            .response
            .rect;
        // A hairline under the whole strip, como no original; a aba ativa fica
        // acima dela com o próprio sublinhado.
        let y = bar.bottom() + 6.0;
        ui.painter().line_segment(
            [egui::pos2(bar.left(), y), egui::pos2(bar.left() + width, y)],
            Stroke::new(1.0_f32, p.border),
        );
    }

    /// The board line shared by Light and Light Edit. Returns the ROYUAN family
    /// when this page can build a `SET_LEDPARAM` frame for the board.
    fn board_header(
        &self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        app_dry_run: bool,
    ) -> Option<Family> {
        let p = theme.palette;
        let family = Self::family_of(board);
        let debug = crate::debug::enabled();
        // A linha "placa · HE65 V2" saiu da UI limpa: ela repetia o cartão de
        // dispositivo e empurrava o teclado para baixo. O USB, a família e o
        // opcode continuam existindo — atrás da flag de diagnóstico.
        if debug {
            ui.horizontal(|ui| {
                match board {
                    Some(board) => {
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
                    }
                    None => {
                        widgets::pill(ui, theme, "nenhuma placa", PillTone::Warn);
                    }
                }
                if app_dry_run || self.draft.dry_run {
                    widgets::pill(ui, theme, "dry-run", PillTone::Info);
                }
            });
            ui.add_space(theme.spacing.sm);
        }
        // Só o ESTADO que impede a escrita aparece na UI limpa, e com o motivo:
        // sem placa ou sem família ROYUAN, os controles ficam desabilitados e a
        // linha diz por quê. Com placa e família, nada ocupa o topo.
        match (board, family) {
            (None, _) => {
                ui.label(
                    RichText::new(t!("light.board.none_selected_hint").into_owned())
                        .small()
                        .color(p.warn),
                );
                ui.add_space(4.0);
            }
            (Some(_), None) => {
                ui.label(
                    RichText::new(if debug {
                        "Esta placa não fala gen2/yc500: o SET_LEDPARAM 0x07 é da família ROYUAN e \
                         não é montado aqui."
                            .to_string()
                    } else {
                        t!("light.board.family_unsupported_clean").into_owned()
                    })
                    .small()
                    .color(p.warn),
                );
                ui.add_space(4.0);
            }
            _ => {}
        }
        family
    }

    fn family_of(board: Option<&BoardInfo>) -> Option<Family> {
        board.and_then(|board| board.family_key.and_then(royuan_family))
    }

    /// The `Light` tab: **one** card, the keyboard on top, a divider, then the
    /// official two columns — `Light Effect` (5×4 vendor grid) and `Light Edit`
    /// (cor, brilho, velocidade, modo) — and, inside the card's footer, the
    /// single `Confirmar` plus the disabled `AI` badge. `Restaurar padrão` sits
    /// in its own right-aligned row at the card's foot, 24 px from the edge.
    /// The geometry comes from [`lighting_layout`], so the 1440×960 fit is
    /// testable without a window.
    fn light_tab(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        app_dry_run: bool,
        request: &mut Option<LightRequest>,
    ) {
        let p = theme.palette;
        let family = self.board_header(ui, theme, board, app_dry_run);
        let field_family = family.unwrap_or(Family::Gen2);

        // O diagnóstico vem antes do cartão: com a flag ligada a página é
        // ferramenta; com ela desligada, estas cartas não existem.
        if crate::debug::enabled() {
            widgets::card(
                ui,
                theme,
                "Tecla de próximo/anterior de efeito",
                Some("0x0D 01 01 / 0x0D 01 02 · ciclo do modo de luz no teclado"),
                |ui| match effect_cycle_keys() {
                    Ok(keys) => {
                        for key in keys {
                            ui.label(
                                RichText::new(key.describe())
                                    .size(theme.type_scale.small)
                                    .color(p.text),
                            );
                        }
                        ui.label(
                            RichText::new(
                                "Atribuir é no Remapeamento/Teclado, na tabela de keycodes; o \
                                 plano e o writeflow de lá são o único caminho de escrita.",
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                    Err(error) => {
                        ui.label(
                            RichText::new(format!("teclas de ciclo: {error}"))
                                .size(theme.type_scale.small)
                                .color(p.warn),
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
                                format!("preset “{}” copiado para o formulário", preset.name),
                            ));
                        }
                    }
                });
            });
            ui.add_space(theme.spacing.sm);
            widgets::card(
                ui,
                theme,
                "Estado atual",
                Some("GET_LEDPARAM 0x87"),
                |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Ler estado da placa").clicked() {
                            *request = Some(LightRequest::Read);
                        }
                        match (&self.reading, &self.read_error) {
                            (Some(param), _) => {
                                ui.label(
                                    RichText::new(format!(
                                        "lido: modo {} · velocidade {}/4 · brilho {}",
                                        param.mode,
                                        param.speed.host(),
                                        param.brightness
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
                    // O diagnóstico da camada por tecla continua declarado na
                    // página: a geometria do `0x0C`/`0x8C` é o que o desenho
                    // por tecla usa. Só existe com a flag ligada.
                    ui.label(
                        RichText::new(layer_geometry())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                },
            );
        }

        widgets::card_frame(theme).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let body = ui.available_rect_before_wrap();
            let layout = lighting_layout(body);
            // Reserve the whole card at once: the mouse of the scoped areas is
            // placed absolutely, and nothing below the footer may be pushed.
            ui.allocate_exact_size(
                Vec2::new(body.width(), layout.bottom - body.top()),
                Sense::hover(),
            );

            // ---- teclado -------------------------------------------------
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(layout.keyboard),
                |ui| {
                    if let Some(touch) = self.lighting_keyboard(ui, theme) {
                        match touch {
                            KeyTouch::NoLed(name) => {
                                self.notice = Some((
                                    false,
                                    format!(
                                        "{}: {}",
                                        perkey_layer::legend(name),
                                        perkey_layer::NO_LED_REASON
                                    ),
                                ));
                            }
                            KeyTouch::Led(clicked) => {
                                let (ok, text) = self.touch_led(clicked);
                                self.notice = Some((ok, text));
                            }
                        }
                    }
                },
            );

            // ---- divisória ----------------------------------------------
            ui.painter().line_segment(
                [
                    egui::pos2(body.left(), layout.divider_y),
                    egui::pos2(body.right(), layout.divider_y),
                ],
                Stroke::new(1.0_f32, p.border),
            );

            // ---- coluna esquerda: a grade do fornecedor ------------------
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(layout.left),
                |ui| self.light_effect_column(ui, theme, family, layout.left.width()),
            );

            // ---- divisória vertical -------------------------------------
            let mid = (layout.left.right() + layout.right.left()) * 0.5;
            ui.painter().line_segment(
                [
                    egui::pos2(mid, layout.left.top()),
                    egui::pos2(mid, layout.left.bottom()),
                ],
                Stroke::new(1.0_f32, p.border),
            );

            // ---- coluna direita: os controles ---------------------------
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(layout.right),
                |ui| self.light_edit_column(ui, theme, field_family),
            );

            // ---- rodapé do cartão: um Confirmar e o selo AI --------------
            ui.painter().line_segment(
                [
                    egui::pos2(body.left(), layout.footer_divider_y),
                    egui::pos2(body.right(), layout.footer_divider_y),
                ],
                Stroke::new(1.0_f32, p.border),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(layout.actions), |ui| {
                self.light_footer(ui, theme, family, app_dry_run, request)
            });

            // ---- restaurar padrão: linha própria, dentro do cartão -------
            ui.scope_builder(egui::UiBuilder::new().max_rect(layout.restore), |ui| {
                self.restore_button(ui, theme)
            });
        });
    }

    /// O teclado do topo: keycaps charcoal do original e a cor do efeito (ou a
    /// cor própria do LED, quando a camada foi lida) numa faixa de LED na base
    /// de cada tecla — o corpo nunca recebe a cor do efeito. Devolve o LED
    /// clicado, que é o índice medido da tabela do `0x8A`.
    fn lighting_keyboard(&mut self, ui: &mut egui::Ui, theme: &Theme) -> Option<KeyTouch> {
        let p = theme.palette;
        let rect = ui.max_rect();
        let metrics = Metrics::for_width(rect.width());
        let painter = ui.painter_at(rect);
        let wash = self.effect_wash();
        let wash = Color32::from_rgb(wash[0], wash[1], wash[2]);
        let mut clicked = None;
        for key in keygrid::KEYS {
            let key_rect = metrics.rect(rect.min, key);
            let slot = perkey_layer::led_slot_for_key(key);
            let own = slot.and_then(|slot| self.layer_paint(slot.slot));
            let selected = slot
                .map(|slot| self.draft.layer.selected() == Some(slot.slot))
                .unwrap_or(false);
            // Corpo charcoal; a cor do efeito/camada vai para o LED, não para o cap.
            painter.rect_filled(key_rect, theme.radius.sm(), LIGHT_KEYCAP_BODY);
            let led = match own {
                Some(rgb) => Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                None => wash,
            };
            let led_rect = Rect::from_min_max(
                egui::pos2(key_rect.left() + 4.0, key_rect.bottom() - 6.0),
                egui::pos2(key_rect.right() - 4.0, key_rect.bottom() - 2.5),
            );
            painter.rect_filled(led_rect, 1.5, led);
            let stroke = if selected {
                Stroke::new(2.0_f32, p.accent)
            } else if slot.is_none() {
                Stroke::new(1.0_f32, p.border)
            } else {
                Stroke::new(1.0_f32, p.key_border_idle)
            };
            painter.rect_stroke(key_rect, theme.radius.sm(), stroke, StrokeKind::Inside);
            painter.text(
                key_rect.center(),
                Align2::CENTER_CENTER,
                perkey_layer::legend(key.name),
                metrics.legend(),
                LIGHT_KEYCAP_LEGEND,
            );
            if let Some(slot) = slot {
                let response = ui.interact(
                    key_rect,
                    ui.id().with(("luz-tecla", slot.slot)),
                    Sense::click(),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    clicked = Some(KeyTouch::Led(slot.slot));
                }
                response.on_hover_text(
                    t!(
                        "light.key.led_hover",
                        label = perkey_layer::legend(key.name),
                        slot = slot.slot,
                        suffix = if own.is_some() {
                            t!("light.key.own_colour_suffix").into_owned()
                        } else {
                            String::new()
                        }
                    )
                    .into_owned(),
                );
            } else {
                let response = ui.interact(
                    key_rect,
                    ui.id().with(("luz-sem-led", key.slot)),
                    Sense::click(),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
                }
                if response.clicked() {
                    clicked = Some(KeyTouch::NoLed(key.name));
                }
                response.on_hover_text(perkey_layer::NO_LED_REASON);
            }
        }
        // O knob do canto: hardware, sem LED na camada.
        let knob = keygrid::knob();
        if knob.r > 0.0 {
            let knob_rect = metrics.knob_rect(rect.min, &knob);
            painter.circle_filled(knob_rect.center(), knob_rect.width() * 0.5, LIGHT_KEYCAP_BODY);
            painter.circle_stroke(
                knob_rect.center(),
                knob_rect.width() * 0.5,
                Stroke::new(1.0_f32, p.key_border_idle),
            );
        }
        clicked
    }

/// A cor da lavagem: a cor personalizada (ou o branco do Shining), atenuada
    /// pelo nível de brilho. Não é a distribuição real por tecla — é o que o
    /// efeito faz no quadro inteiro.
    fn effect_wash(&self) -> [u8; 3] {
        let level = u16::from(self.draft.brightness.min(BRIGHTNESS_LEVEL_MAX)) + 1;
        let max = u16::from(BRIGHTNESS_LEVEL_MAX) + 1;
        let dim = |channel: u8| ((u16::from(channel) * level) / max) as u8;
        if self.draft.random_color {
            [dim(0x9F), dim(0xFF), dim(0xF0)]
        } else {
            [
                dim(self.draft.rgb[0]),
                dim(self.draft.rgb[1]),
                dim(self.draft.rgb[2]),
            ]
        }
    }

    /// Coluna esquerda: `Light Effect`, a grade 5×4 do fornecedor.
    fn light_effect_column(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        family: Option<Family>,
        width: f32,
    ) {
        let p = theme.palette;
        // Um único título, no rótulo do original: nada de "Efeito de luz" com
        // "Light Effect" como subtítulo.
        ui.label(
            RichText::new(light_tab_sections()[0].clone())
                .size(theme.type_scale.heading)
                .color(p.text),
        );
        ui.add_space(theme.spacing.sm);
        let resolved = family.unwrap_or(Family::Gen2);
        let picked = self.effect_grid(ui, theme, family, width);
        if let Some(result) = apply_picked_effect(&mut self.draft, resolved, picked) {
            match result {
                Ok(id) => {
                    self.notice = Some((
                        true,
                        format!("{}: {}", LightField::Effect.label(), effect_label(resolved, id)),
                    ));
                }
                Err(error) => self.notice = Some((false, error.to_string())),
            }
        }
        if crate::debug::enabled() {
            ui.label(
                RichText::new(
                    "O rótulo do fornecedor resolve para a identidade do codec; um efeito que a \
                     família não tiver aparece desabilitado com o motivo. As identidades fora \
                     desta grade continuam em Light Edit.",
                )
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
    }

    /// Coluna direita: `Cor e brilho`, na ordem do original — cor, brilho,
    /// velocidade e modo. O editor por tecla saiu daqui: ele é diagnóstico de
    /// camada e vive na aba `Light Edit`.
    fn light_edit_column(&mut self, ui: &mut egui::Ui, theme: &Theme, family: Family) {
        let p = theme.palette;
        // A coluna direita é a mais alta do cartão; o espaçamento vertical é o
        // do original (linhas curtas, sem respiro grande) para tudo caber.
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(
            RichText::new(light_tab_sections()[1].clone())
                .size(theme.type_scale.heading)
                .color(p.text),
        );
        ui.add_space(theme.spacing.sm);

        // Cor: Shining (flags 8) ou a cor do pacote (flags 7 + RGB). Dois
        // botões do mesmo tamanho, com chrome de botão — o ativo é mint com
        // tinta `p.text`; o inativo é cinza.
        ui.label(RichText::new(t!("light.colour.label").into_owned()).small().color(p.text_muted));
        let button_w = ((ui.available_width() - 8.0) * 0.5).max(90.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if choice_button(ui, theme, &t!("light.colour.shining").into_owned(), self.draft.random_color, button_w).clicked() {
                self.draft.random_color = true;
            }
            if choice_button(ui, theme, &t!("light.colour.custom").into_owned(), !self.draft.random_color, button_w)
                .clicked()
            {
                self.draft.random_color = false;
            }
        });
        if !self.draft.random_color {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                ui.painter().rect_filled(
                    rect,
                    theme.radius.sm(),
                    Color32::from_rgb(
                        self.draft.rgb[0],
                        self.draft.rgb[1],
                        self.draft.rgb[2],
                    ),
                );
                // O seletor completo abre em popup: na coluna ele empurraria o
                // resto do cartão para fora da dobra.
                ui.menu_button(t!("light.colour.menu").into_owned(), |ui| {
                    let mut hs = self.colour_hs;
                    if canvas::color_picker(ui, theme, "cor-global", &mut hs).changed() {
                        self.colour_hs = hs;
                        self.draft.rgb = hs.to_rgb();
                    }
                    // A paleta fica no popup: na linha visível os 7 swatches
                    // estouravam a coluna e cobriam Brilho/Velocidade/Modo.
                    colour_swatches(ui, theme, &mut self.draft.rgb);
                });
            });
        }

        // Brilho 0..4: título centralizado, extremos separados em palavra e
        // número, sem valor dentro da trilha.
        self.level_slider(
            ui,
            theme,
            &t!("light.slider.brightness").into_owned(),
            &t!("light.slider.dark").into_owned(),
            &t!("light.slider.bright").into_owned(),
            self.draft.brightness,
            "luz-brilho",
            |draft, value| draft.set_field(family, LightField::Brightness, u16::from(value)),
        );

        // Velocidade 0..4, host 0 = mais lento.
        self.level_slider(
            ui,
            theme,
            &t!("light.slider.speed").into_owned(),
            &t!("light.slider.slow").into_owned(),
            &t!("light.slider.fast").into_owned(),
            self.draft.speed,
            "luz-velocidade",
            |draft, value| draft.set_field(family, LightField::Speed, u16::from(value)),
        );

        // Modo de reprodução: o dropdown, último item do original.
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t!("light.playback.label").into_owned())
                    .small()
                    .color(p.text_muted),
            );
            let debug = crate::debug::enabled();
            let options = light_playback_options(family, debug);
            let current = options
                .iter()
                .find(|option| option.id == self.draft.option)
                .map(|option| option.label.clone())
                .unwrap_or_else(|| {
                    playback_option_label(
                        family,
                        self.draft.option,
                        playback_product_name(family, self.draft.option),
                        debug,
                    )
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
                if let Err(error) =
                    self.draft
                        .set_field(family, LightField::Option, u16::from(picked))
                {
                    self.notice = Some((false, error.to_string()));
                }
            }
        });
    }

    /// Um nível 0..4 no desenho do original: título centralizado em cima,
    /// extremos separados à esquerda e à direita (palavra e número em duas
    /// linhas) e nenhum valor dentro da trilha.
    #[allow(clippy::too_many_arguments)]
    fn level_slider(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        title: &str,
        low: &str,
        high: &str,
        value: u8,
        salt: &str,
        apply: impl FnOnce(&mut LightDraft, u8) -> Result<u8, LightError>,
    ) {
        let p = theme.palette;
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).small().color(p.text_muted));
        });
        let max = BRIGHTNESS_LEVEL_MAX.to_string();
        let mut level = value.min(BRIGHTNESS_LEVEL_MAX);
        let mut changed = None;
        ui.horizontal(|ui| {
            let extreme = |ui: &mut egui::Ui, word: &str, number: &str| {
                ui.allocate_ui_with_layout(
                    Vec2::new(46.0, 32.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(word)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(number)
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    },
                );
            };
            extreme(ui, low, "0");
            let width = (ui.available_width() - 52.0).clamp(80.0, 420.0);
            ui.spacing_mut().slider_width = width;
            let response = ui
                .push_id(salt, |ui| {
                    ui.add(
                        egui::Slider::new(&mut level, 0..=BRIGHTNESS_LEVEL_MAX).show_value(false),
                    )
                })
                .inner;
            if response.changed() {
                changed = Some(level);
            }
            extreme(ui, high, &max);
        });
        if let Some(level) = changed {
            if let Err(error) = apply(&mut self.draft, level) {
                self.notice = Some((false, error.to_string()));
            }
        }
    }

    /// `Cor da tecla` (na aba `Light Edit`): o editor da tecla selecionada no
    /// teclado, mais a leitura da camada (`0x8C`) que o plano precisa como base.
    /// A contagem "54 de 66" só aparece com a flag de diagnóstico; na UI limpa
    /// ficam o estado e o motivo medido.
    fn key_editor(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        request: &mut Option<LightRequest>,
    ) {
        let p = theme.palette;
        let availability = self.layer_availability();
        let editable = availability.edit_enabled();
        let lock = power_save_lock(self.power_save.as_ref());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(board.is_some(), egui::Button::new(t!("light.key_editor.read_board").into_owned()))
                .on_disabled_hover_text(t!("light.key_editor.read_needs_board").into_owned())
                .on_hover_text(layer_echo_reason())
                .clicked()
            {
                *request = Some(LightRequest::ReadLayer);
            }
            let plan_enabled = availability.plan_enabled(board.is_some()) && lock.is_none();
            let plan_hint = match (lock, availability.plan_refusal()) {
                (Some(reason), _) => reason.to_string(),
                (None, Some(refusal)) => refusal,
                (None, None) => light_layer_hw_warning().to_string(),
            };
            if ui
                .add_enabled(plan_enabled, egui::Button::new(t!("light.key_editor.confirm_key_colour").into_owned()))
                .on_disabled_hover_text(plan_hint)
                .on_hover_text(t!("light.key_editor.confirm_hint").into_owned())
                .clicked()
            {
                *request = Some(LightRequest::PlanLayer);
            }
            if editable {
                if let Some(reading) = &self.layer_reading {
                    ui.label(
                        RichText::new(reading.describe())
                            .size(theme.type_scale.micro)
                            .color(p.ok),
                    );
                }
            }
        });
        if editable {
            match self.draft.layer.selected() {
                Some(slot) => {
                    let key = perkey_layer::key_for_led_slot(slot);
                    let label = key.map(|key| perkey_layer::legend(key.name)).unwrap_or("—");
                    let own = self.draft.layer.colour(slot);
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        let colour = own
                            .map(|rgb| Color32::from_rgb(rgb[0], rgb[1], rgb[2]))
                            .unwrap_or(Color32::from_gray(220));
                        ui.painter().rect_filled(rect, theme.radius.sm(), colour);
                        ui.painter().rect_stroke(
                            rect,
                            theme.radius.sm(),
                            Stroke::new(1.0_f32, p.border),
                            StrokeKind::Inside,
                        );
                        ui.label(RichText::new(t!("light.key_editor.selected_line", label = label, slot = slot).into_owned()).small());
                        if own.is_some() && ui.small_button(t!("light.key_editor.clear").into_owned()).clicked() {
                            self.draft.layer.clear(slot);
                        }
                    });
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        ui.painter().rect_filled(
                            rect,
                            theme.radius.sm(),
                            Color32::from_rgb(
                                self.draft.key_colour[0],
                                self.draft.key_colour[1],
                                self.draft.key_colour[2],
                            ),
                        );
                        ui.menu_button(t!("light.colour.menu").into_owned(), |ui| {
                            let mut hs = self.key_hs;
                            if canvas::color_picker(ui, theme, "cor-tecla", &mut hs).changed() {
                                self.key_hs = hs;
                                self.draft.key_colour = hs.to_rgb();
                            }
                        });
                        if widgets::primary_button(ui, theme, &t!("light.key_editor.apply").into_owned()).clicked() {
                            match self.draft.paint_selected() {
                                Ok(()) => {
                                    self.draft.layer.select(Some(slot));
                                    self.notice = Some((
                                        true,
                                        t!("light.key_editor.applied", label = label).into_owned(),
                                    ));
                                }
                                Err(bad) => {
                                    self.notice = Some((
                                        false,
                                        t!("light.key_editor.led_out_of_table", slot = bad).into_owned(),
                                    ));
                                }
                            }
                        }
                    });
                    colour_swatches(ui, theme, &mut self.draft.key_colour);
                }
                None => {
                    ui.label(
                        RichText::new(t!("light.key_editor.click_hint").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
            }
        } else {
            // Sem leitura bem-sucedida não há editor: só o motivo medido. O
            // teclado continua desenhado com a lavagem do efeito.
            ui.label(
                RichText::new(availability.state_line())
                    .size(theme.type_scale.small)
                    .color(p.warn),
            );
        }
        if let Some(outcome) = &self.layer_outcome {
            ui.label(
                RichText::new(t!("light.last_send", outcome = outcome.describe()).into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
        }
        if crate::debug::enabled() {
            ui.label(
                RichText::new(layer_geometry())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
            ui.label(
                RichText::new(format!(
                    "{} pintada(s) · {} de {} teclas com LED medido",
                    self.draft.layer.len(),
                    perkey_layer::editable_keys().len(),
                    keygrid::KEYS.len()
                ))
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
            ui.label(
                RichText::new(light_layer_hw_warning())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        }
    }

    /// Rodapé do cartão: a prévia declarada à esquerda e, à direita, o único
    /// `Confirmar` e o selo `AI`. Não existe mais `Plano`/`Plano por tecla`
    /// aqui — a aplicação é um Confirmar só, e o plano por tecla mora em
    /// `Light Edit`.
    fn light_footer(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        family: Option<Family>,
        app_dry_run: bool,
        request: &mut Option<LightRequest>,
    ) {
        let p = theme.palette;
        let lock = power_save_lock(self.power_save.as_ref());
        let dry = app_dry_run || self.draft.dry_run;
        let enabled = family.is_some() && lock.is_none();
        let hint = match lock {
            Some(reason) => reason,
            None if family.is_none() => t!("light.footer.need_royuan_board").into_owned(),
            None => t!("light.footer.opens_dialog").into_owned(),
        };
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let note = if let Some(outcome) = &self.last_outcome {
                t!("light.last_send", outcome = outcome.describe()).into_owned()
            } else if dry {
                t!("light.footer.preview_dry").into_owned()
            } else {
                t!("light.footer.preview_live").into_owned()
            };
            ui.label(
                RichText::new(note)
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.ai_badge(ui, theme);
                ui.add_space(10.0);
                let button = egui::Button::new(
                    RichText::new(t!("common.confirm").into_owned())
                        .size(theme.type_scale.button)
                        .color(Color32::BLACK),
                )
                .fill(p.accent)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(theme.radius.sm())
                .min_size(Vec2::new(104.0, 28.0));
                let response = ui
                    .add_enabled(enabled, button)
                    .on_disabled_hover_text(&hint)
                    .on_hover_text(&hint);
                if response.clicked() {
                    *request = Some(LightRequest::Plan);
                }
            });
        });
    }

    /// O selo circular `AI` do canto do cartão: desenhado como no original,
    /// mas **desabilitado** e com opacidade/outline de disabled. O fornecedor
    /// gera o efeito no servidor dele ("AI灯效 (Beta)"); nós não temos gerador,
    /// então o selo não promete geração — o hover diz "em breve" e o clique não
    /// faz nada.
    fn ai_badge(&self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        let painter = ui.painter();
        painter.circle_filled(
            egui::pos2(rect.center().x - 3.0, rect.center().y + 2.0),
            13.0,
            p.surface_sunken,
        );
        painter.circle_stroke(
            egui::pos2(rect.center().x - 3.0, rect.center().y + 2.0),
            13.0,
            Stroke::new(1.0_f32, p.border_strong),
        );
        painter.circle_filled(
            egui::pos2(rect.center().x + 3.0, rect.center().y - 2.0),
            13.0,
            p.surface_sunken,
        );
        painter.circle_stroke(
            egui::pos2(rect.center().x + 3.0, rect.center().y - 2.0),
            13.0,
            Stroke::new(1.0_f32, p.border),
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "AI",
            egui::FontId::proportional(theme.type_scale.small),
            p.text_muted,
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        }
        response.on_hover_text(
            t!(
                "light.ai.hover",
                note = light_ai_disabled_note(),
                reason = light_ai_reason()
            )
            .into_owned(),
        );
    }

    /// `Restaurar padrão` no rodapé direito, **dentro** do cartão, com o ícone
    /// circular do original. Continua recusando — não existe frame de reset
    /// provado — e o motivo completo fica no hover e no aviso do clique.
    fn restore_button(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let response = ui
                .add(
                    egui::Button::new(
                        RichText::new(light_tab_sections()[3].clone())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    )
                    .frame(false),
                )
                .on_hover_text(light_restore_refusal());
            // Ícone circular de reset, desenhado (sem glifo emprestado).
            let rect = Rect::from_center_size(
                egui::pos2(response.rect.left() - 10.0, response.rect.center().y),
                Vec2::splat(14.0),
            );
            ui.painter()
                .circle_stroke(rect.center(), 6.0, Stroke::new(1.2_f32, p.text_muted));
            ui.painter().line_segment(
                [
                    egui::pos2(rect.center().x + 1.0, rect.top() + 1.0),
                    egui::pos2(rect.center().x + 6.0, rect.top() + 2.0),
                ],
                Stroke::new(1.2_f32, p.text_muted),
            );
            if response.clicked() {
                self.notice = Some((false, light_restore_refusal().to_string()));
            }
        });
    }

    /// The 5×4 vendor grid. Returns the wire id the operator clicked, or
    /// `None`. A cell without a family (or without an identity in it) is drawn
    /// disabled and explains itself on hover.
    fn effect_grid(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        family: Option<Family>,
        width: f32,
    ) -> Option<u8> {
        let p = theme.palette;
        let resolved = family.unwrap_or(Family::Gen2);
        let mut cells: Vec<EffectCell> = vendor_grid(resolved);
        if family.is_none() {
            for cell in &mut cells {
                cell.id = None;
                cell.disabled = Some(
                    t!("light.grid.no_board_reason").into_owned(),
                );
            }
        }
        // A geometria sai da largura da coluna e de mais nada: a mesma conta
        // para as 20 células, uma vez por quadro. O texto não participa dela.
        let cell_w = vendor_cell_width(width);
        let (block, _) = ui.allocate_exact_size(vendor_grid_size(cell_w), Sense::hover());
        let boxes = vendor_grid_boxes(
            block.min,
            width,
            &cells,
            if family.is_some() {
                Some(self.draft.effect)
            } else {
                None
            },
        );
        let font = FontId::proportional(theme.type_scale.micro);
        let mut picked = None;
        for (index, (cell, cell_box)) in cells.iter().zip(&boxes).enumerate() {
            let rect = cell_box.rect;
            let response = ui.interact(rect, ui.id().with(("luz-grade", index)), Sense::click());
            if response.hovered() {
                ui.ctx().set_cursor_icon(if cell.available() {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::NotAllowed
                });
            }
            // Hover e seleção mudam só COR e BORDA. A caixa não se mexe.
            // O selecionado é o do original, mas a tinta é a de contraste:
            // `p.text` sobre o mint (7,4:1), nunca branco (1,4:1) nem o
            // `accent_text` (3,3:1).
            let fill = if cell_box.selected {
                p.accent
            } else if response.hovered() && cell.available() {
                p.key_bg_hover
            } else {
                p.surface_raised
            };
            let stroke = if cell_box.selected {
                Stroke::new(2.0_f32, p.accent_hover)
            } else if response.hovered() {
                Stroke::new(1.5_f32, p.border_strong)
            } else {
                Stroke::new(1.0_f32, p.border)
            };
            let ink = if !cell.available() {
                p.text_faint
            } else if cell_box.selected {
                p.text
            } else {
                p.text_muted
            };
            ui.painter()
                .rect_filled(rect, theme.radius.sm(), fill);
            ui.painter()
                .rect_stroke(rect, theme.radius.sm(), stroke, StrokeKind::Inside);
            // Até duas linhas com reticências, dentro do retângulo fixo: o
            // galley é recortado, nunca estica a célula.
            let text_width = (rect.width() - 8.0).max(1.0);
            let job = effect_label_job(cell.vendor, font.clone(), ink, text_width);
            // Alinhamento é manual (galley esquerda + centro da caixa): o
            // `halign` do LayoutJob produz min.x negativo e desloca o texto.
            let galley = ui.painter().layout_job(job);
            let text_pos = rect.center() - galley.size() * 0.5;
            ui.painter().galley(text_pos, galley, ink);
            let response = match &cell.disabled {
                Some(reason) => response.on_hover_text(reason),
                None => response.on_hover_text(if crate::debug::enabled() {
                    cell.hover()
                } else {
                    cell.product_hover()
                }),
            };
            if response.clicked() && cell.available() {
                picked = cell.id;
            }
        }
        picked
    }

    /// Light Edit: everything that is not on the official front card — the
    /// complete codec effect table, the option nibble, flags, side light,
    /// power save and the per-key paint with its refusal.
    fn edit_tab(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        board: Option<&BoardInfo>,
        app_dry_run: bool,
        request: &mut Option<LightRequest>,
    ) {
        let p = theme.palette;
        let family = self.board_header(ui, theme, board, app_dry_run);
        let field_family = family.unwrap_or(Family::Gen2);
        let sled_range = sled_limits(board);
        if !sled_range.accepts(self.sled.brightness) {
            self.sled.brightness = self.sled.brightness.clamp(sled_range.min, sled_range.max);
        }

        widgets::card(
            ui,
            theme,
            &t!("light.edit.effect_card_title").into_owned(),
            Some(&t!("light.edit.effect_card_subtitle").into_owned()),
            |ui| {
                let enabled = family.is_some();
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt("luz-efeito")
                        .width(320.0)
                        .selected_text(match CodecEffect::from_id(
                            field_family,
                            self.draft.effect,
                        ) {
                            Ok(effect) => t!(
                                "light.edit.effect_selected",
                                label = effect_name(effect),
                                key = effect.key(),
                                id = self.draft.effect
                            )
                            .into_owned(),
                            Err(_) => effect_label(field_family, self.draft.effect),
                        })
                        .show_ui(ui, |ui| {
                            for option in effect_options(field_family) {
                                if ui
                                    .selectable_label(
                                        self.draft.effect == option.id,
                                        format!("{} · {}", option.label, option.pair_label()),
                                    )
                                    .clicked()
                                {
                                    if let Err(error) = self.draft.set_field(
                                        field_family,
                                        LightField::Effect,
                                        u16::from(option.id),
                                    ) {
                                        self.notice = Some((false, error.to_string()));
                                    }
                                }
                            }
                        });
                });
                if !self.draft.effect_valid(field_family) {
                    ui.label(
                        RichText::new(
                            t!(
                                "light.edit.mode_not_in_family",
                                mode = self.draft.effect,
                                family = field_family.name()
                            )
                            .into_owned(),
                        )
                        .small()
                        .color(p.warn),
                    );
                }
                if !VENDOR_EFFECT_GRID
                    .iter()
                    .any(|vendor| effect_cell(field_family, vendor).id == Some(self.draft.effect))
                {
                    ui.label(
                        RichText::new(
                            t!("light.edit.mode_not_in_grid").into_owned(),
                        )
                        .small()
                        .color(p.text_faint),
                    );
                }
            },
        );
        ui.add_space(theme.spacing.sm);

        widgets::card(
            ui,
            theme,
            &t!("light.edit.advanced_title").into_owned(),
            crate::debug::only(crate::debug::enabled(), "opção 0..15 e flags do byte 4"),
            |ui| {
                ui.horizontal(|ui| {
                    let mut field = canvas::NumberField::new(
                        i64::from(self.draft.option),
                        0,
                        i64::from(OPTION_MAX),
                    );
                    if canvas::number_field(ui, theme, "luz-opcao", &mut field, &t!("light.edit.option_field").into_owned())
                        .changed()
                    {
                        if let Err(error) = self.draft.set_field(
                            field_family,
                            LightField::Option,
                            u16::try_from(field.value).unwrap_or(0),
                        ) {
                            self.notice = Some((false, error.to_string()));
                        }
                    }
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(
                                "nibble alto do byte 4: direção do efeito, ou o slot USERPIC no modo 13",
                            )
                            .small()
                            .color(p.text_muted),
                        );
                    }
                });
                let shining_label = if crate::debug::enabled() {
                    "Flags: Shining (8) — desligado grava 7 e usa o RGB".to_string()
                } else {
                    t!("light.edit.shining_switch_clean").into_owned()
                };
                widgets::switch(ui, theme, &mut self.draft.random_color, &shining_label);
            },
        );
        ui.add_space(theme.spacing.sm);

        if let Some(family) = family {
            let sled_title = if crate::debug::enabled() {
                "Luz lateral (SET_SLEDPARAM 0x08)".to_string()
            } else {
                t!("light.sled.title").into_owned()
            };
            widgets::card(ui, theme, &sled_title,
                crate::debug::only(
                    crate::debug::enabled(),
                    "tabela própria por família; os ids divergem",
                ),
                |ui| {
                    let table = SledEffect::table(family);
                    let selected_text = if crate::debug::enabled() {
                        format!(
                            "{:02} · {}",
                            table
                                .iter()
                                .find(|(_, effect)| *effect == self.sled.effect)
                                .map(|(id, _)| *id)
                                .unwrap_or(255),
                            self.sled.effect.en()
                        )
                    } else {
                        self.sled.effect.en().to_string()
                    };
                    egui::ComboBox::from_id_salt("luz-lateral-efeito")
                        .width(300.0)
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            for (id, effect) in table {
                                let label = if crate::debug::enabled() {
                                    format!("{id:02} · {} ({})", effect.en(), effect.key())
                                } else {
                                    effect.en().to_string()
                                };
                                if ui
                                    .selectable_label(self.sled.effect == effect, label)
                                    .clicked()
                                {
                                    self.sled.effect = effect;
                                }
                            }
                        });
                    ui.add(
                        egui::Slider::new(&mut self.sled.speed, 0..=SPEED_MAX)
                            .text(t!("light.sled.speed_label").into_owned()),
                    );
                    ui.add(
                        egui::Slider::new(
                            &mut self.sled.brightness,
                            sled_range.min..=sled_range.max,
                        )
                        .text(t!("light.sled.brightness_label", min = sled_range.min, max = sled_range.max).into_owned()),
                    );
                    if crate::debug::enabled() {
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
                    }
                    ui.horizontal(|ui| {
                        let mut field = canvas::NumberField::new(
                            i64::from(self.sled.option),
                            0,
                            i64::from(OPTION_MAX),
                        );
                        if canvas::number_field(ui, theme, "sled-opcao", &mut field, &t!("light.field.option").into_owned())
                            .changed()
                        {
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
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(sled_option_note(self.sled.effect))
                                .small()
                                .color(p.text_muted),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(t!("light.sled.step_speed_down").into_owned()).clicked() {
                            self.sled.speed = sled_step_speed(self.sled.speed, false);
                        }
                        if ui.small_button(t!("light.sled.step_speed_up").into_owned()).clicked() {
                            self.sled.speed = sled_step_speed(self.sled.speed, true);
                        }
                        if ui.small_button(t!("light.sled.step_colour_down").into_owned()).clicked() {
                            self.sled.rgb = sled_step_colour(self.sled.rgb, false);
                        }
                        if ui.small_button(t!("light.sled.step_colour_up").into_owned()).clicked() {
                            self.sled.rgb = sled_step_colour(self.sled.rgb, true);
                        }
                        if ui.small_button(t!("light.sled.step_option_down").into_owned()).clicked() {
                            self.sled.option = sled_step_option(self.sled.option, false);
                        }
                        if ui.small_button(t!("light.sled.step_option_up").into_owned()).clicked() {
                            self.sled.option = sled_step_option(self.sled.option, true);
                        }
                    });
                    widgets::switch(
                        ui,
                        theme,
                        &mut self.sled.dazzle,
                        &t!("light.sled.dazzle_switch").into_owned(),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(if crate::debug::enabled() {
                                "Ler luz lateral (0x88)".to_string()
                            } else {
                                t!("light.sled.read").into_owned()
                            })
                            .clicked()
                        {
                            *request = Some(LightRequest::ReadSled);
                        }
                        let lock = power_save_lock(self.power_save.as_ref());
                        if ui
                            .add_enabled(
                                lock.is_none(),
                                egui::Button::new(t!("light.sled.plan_button").into_owned()),
                            )
                            .on_disabled_hover_text(lock.unwrap_or_default())
                            .clicked()
                        {
                            *request = Some(LightRequest::PlanSled);
                        }
                    });
                    if let Some(reading) = &self.sled_reading {
                        match reading.param {
                            Some(param) => {
                                let colour = if crate::debug::enabled() {
                                    format!(
                                        "{:02x}{:02x}{:02x}",
                                        param.rgb.r, param.rgb.g, param.rgb.b
                                    )
                                } else {
                                    format!("r{} g{} b{}", param.rgb.r, param.rgb.g, param.rgb.b)
                                };
                                ui.label(
                                    RichText::new(
                                        t!(
                                            "light.sled.reading_line",
                                            effect = param.effect.key(),
                                            speed = param.speed,
                                            brightness = param.brightness,
                                            colour = colour
                                        )
                                        .into_owned(),
                                    )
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
                            RichText::new(t!("light.last_send", outcome = outcome.describe()).into_owned())
                                .small()
                                .color(p.text_muted),
                        );
                    }
                },
            );
        } else {
            ui.label(
                RichText::new(if crate::debug::enabled() {
                    "Luz lateral, power save e o plano 0x07 precisam de uma placa gen2/yc500 \
                     selecionada; sem ela, nada é montado."
                    .to_string()
                } else {
                    t!("light.edit.no_board_clean").into_owned()
                })
                .small()
                .color(p.warn),
            );
        }
        ui.add_space(theme.spacing.sm);

        widgets::card(
            ui,
            theme,
            &t!("light.power_save").into_owned(),
            crate::debug::only(
                crate::debug::enabled(),
                "yc500 escreve em SET_KBOPTION 0x06 · gen2 só lê GET_LEDONOFF 0x85",
            ),
            |ui| {
                ui.horizontal(|ui| {
                    if ui.button(t!("light.power_save.read_state").into_owned()).clicked() {
                        *request = Some(LightRequest::ReadPowerSave);
                    }
                    if let Some(reading) = &self.power_save {
                        let line = if crate::debug::enabled() {
                            format!(
                                "{} — lido de 0x{:02x}{}",
                                if reading.power_save { "ligado" } else { "desligado" },
                                reading.opcode,
                                if reading.read_only { " (somente leitura)" } else { "" }
                            )
                        } else {
                            t!(
                                "light.power_save.state_line",
                                state = if reading.power_save {
                                    t!("light.state.on").into_owned()
                                } else {
                                    t!("light.state.off").into_owned()
                                },
                                suffix = if reading.read_only {
                                    t!("light.power_save.read_only_suffix").into_owned()
                                } else {
                                    String::new()
                                }
                            )
                            .into_owned()
                        };
                        ui.label(RichText::new(line).small().color(p.ok));
                    } else if let Some(error) = &self.power_save_error {
                        ui.label(RichText::new(error).small().color(p.warn));
                    }
                });
                match family {
                    Some(family) if power_save_read_only(family) => {
                        let mut shown = self
                            .power_save
                            .as_ref()
                            .map(|reading| reading.power_save)
                            .unwrap_or(false);
                        ui.add_enabled(
                            false,
                            egui::Checkbox::new(
                                &mut shown,
                                if crate::debug::enabled() {
                                    "Power save (somente leitura no gen2)".to_string()
                                } else {
                                    t!("light.power_save.readonly_checkbox").into_owned()
                                },
                            ),
                        );
                        if crate::debug::enabled() {
                            ui.label(
                                RichText::new(
                                    "O gen2 publica apenas GET_LEDONOFF 0x85; o setter do vendor é um \
                                     stub, então nenhum controle de escrita é oferecido.",
                                )
                                .small()
                                .color(p.text_muted),
                            );
                        }
                        if power_save_lock(self.power_save.as_ref()).is_some() {
                            ui.label(
                                RichText::new(
                                    t!(
                                        "light.power_save.gen2_lock_extra",
                                        lock = power_save_edit_lock()
                                    )
                                    .into_owned(),
                                )
                                .small()
                                .color(p.warn),
                            );
                        }
                    }
                    Some(_) => {
                        let base_ready = self
                            .power_save
                            .as_ref()
                            .and_then(|reading| reading.base.as_ref())
                            .is_some();
                        if let Some(reason) = power_save_lock(self.power_save.as_ref()) {
                            ui.label(
                                RichText::new(reason)
                                    .size(theme.type_scale.small)
                                    .color(p.warn),
                            );
                            if crate::debug::enabled() {
                                ui.label(
                                    RichText::new(
                                        "Sair do modo prepara o mesmo SET_KBOPTION 0x06 com o byte 4 \
                                         desligado; o resto do bloco vem da última leitura.",
                                    )
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                                );
                            }
                            let can_exit = base_ready;
                            if ui
                                .add_enabled(
                                    can_exit,
                                    egui::Button::new(t!("light.power_save.exit_button").into_owned()),
                                )
                                .on_disabled_hover_text(t!("light.power_save.read_before_write").into_owned())
                                .clicked()
                            {
                                self.power_save_desired = false;
                                *request = Some(LightRequest::PlanPowerSave);
                            }
                        }
                        widgets::switch(ui, theme, &mut self.power_save_desired, &t!("light.power_save").into_owned());
                        if !base_ready {
                            ui.label(
                                RichText::new(if crate::debug::enabled() {
                                    "leia o bloco KB option (0x86) antes: a escrita muda só o byte \
                                     4 e preserva os outros bits"
                                    .to_string()
                                } else {
                                    t!("light.power_save.read_first").into_owned()
                                })
                                .small()
                                .color(p.warn),
                            );
                        }
                        if ui
                            .add_enabled(base_ready, egui::Button::new(t!("light.power_save.plan_button").into_owned()))
                            .clicked()
                        {
                            *request = Some(LightRequest::PlanPowerSave);
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(t!("light.power_save.no_board").into_owned())
                                .small()
                                .color(p.warn),
                        );
                    }
                }
                if let Some(outcome) = &self.power_save_outcome {
                    ui.label(
                        RichText::new(t!("light.last_send", outcome = outcome.describe()).into_owned())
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
            &light_tab_sections()[2],
            Some(&t!("light.edit.key_section_subtitle").into_owned()),
            |ui| self.key_editor(ui, theme, board, request),
        );
    }

    /// My Works: the effect library. Every row carries a drawn thumbnail, the
    /// effect identity, a two-step rename and a two-step delete; saving is
    /// create-only with the hash recomputed by [`effectlib`].
    fn works_tab(&mut self, ui: &mut egui::Ui, theme: &Theme, board: Option<&BoardInfo>) {
        let p = theme.palette;
        let family = Self::family_of(board);
        if self.works.is_empty() && self.works_error.is_none() && !self.works_loaded {
            self.reload_works();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(t!("light.works.name_label").into_owned()).small().color(p.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.work_name)
                    .hint_text(t!("light.works.name_hint").into_owned())
                    .desired_width(180.0),
            );
            ui.label(RichText::new(t!("light.works.note_label").into_owned()).small().color(p.text_muted));
            ui.add(
                egui::TextEdit::singleline(&mut self.work_note)
                    .hint_text(t!("light.works.note_hint").into_owned())
                    .desired_width(240.0),
            );
            if ui
                .add_enabled(family.is_some(), egui::Button::new(t!("light.works.save_new").into_owned()))
                .clicked()
            {
                self.save_work(family);
            }
            if ui.button(t!("light.works.refresh").into_owned()).clicked() {
                self.reload_works();
            }
        });
        match effectlib::work_dir() {
            Ok(dir) => {
                ui.label(
                    RichText::new(t!("light.works.folder", path = dir.display()).into_owned())
                        .small()
                        .color(p.text_faint),
                );
            }
            Err(error) => {
                self.works_error = Some(error);
            }
        }
        if let Some(error) = &self.works_error {
            ui.label(RichText::new(error).small().color(p.warn));
        }
        ui.add_space(theme.spacing.sm);
        if self.works.is_empty() {
            ui.label(
                RichText::new(
                    t!("light.works.empty").into_owned(),
                )
                .small()
                .color(p.text_muted),
            );
            return;
        }
        let entries = self.works.clone();
        for entry in entries {
            let mut apply = false;
            let mut rename = false;
            let mut delete = false;
            ui.horizontal(|ui| {
                work_thumbnail(ui, theme, &entry);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&entry.name).strong());
                    ui.label(
                        RichText::new(
                            t!(
                                "light.works.entry_line",
                                identity = entry.identity_label(family),
                                speed = entry.speed,
                                brightness = entry.brightness,
                                brightness_name = brightness_name(entry.brightness),
                                mode = if entry.random_color {
                                    t!("light.works.mode_shining").into_owned()
                                } else {
                                    t!("light.works.mode_custom_colour").into_owned()
                                },
                                hash = format!("{:016x}", entry.hash)
                            )
                            .into_owned(),
                        )
                        .small()
                        .color(p.text_muted),
                    );
                    if !entry.note.is_empty() {
                        ui.label(RichText::new(&entry.note).small().color(p.text_faint));
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(family.is_some(), egui::Button::new(t!("light.works.apply").into_owned()))
                    .clicked()
                {
                    apply = true;
                }
                if ui.button(t!("light.works.rename").into_owned()).clicked() {
                    rename = true;
                }
                if ui.button(t!("light.works.delete").into_owned()).clicked() {
                    delete = true;
                }
                if family.is_none() {
                    ui.label(
                        RichText::new(t!("light.works.apply_needs_board").into_owned())
                            .small()
                            .color(p.text_faint),
                    );
                }
            });
            if apply {
                self.apply_work(&entry, family);
            }
            if rename {
                self.work_rename = Some((entry.path.clone(), entry.name.clone()));
            }
            if delete {
                self.work_delete = Some(entry.path.clone());
            }
            if self
                .work_rename
                .as_ref()
                .map(|(path, _)| *path == entry.path)
                .unwrap_or(false)
            {
                let mut commit = None;
                let mut cancel = false;
                if let Some((path, name)) = self.work_rename.as_mut() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t!("light.works.new_name").into_owned()).small().color(p.text_muted));
                        ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                        if ui.button(t!("light.works.rename").into_owned()).clicked() {
                            commit = Some((path.clone(), name.clone()));
                        }
                        if ui.button(t!("common.cancel").into_owned()).clicked() {
                            cancel = true;
                        }
                    });
                }
                if cancel {
                    self.work_rename = None;
                }
                if let Some((path, name)) = commit {
                    match effectlib::work_dir().and_then(|dir| effectlib::rename(&dir, &path, &name))
                    {
                        Ok(new_path) => {
                            self.work_rename = None;
                            self.notice = Some((
                                true,
                                t!("light.works.renamed", path = new_path.display()).into_owned(),
                            ));
                            self.reload_works();
                        }
                        Err(error) => {
                            self.works_error = Some(error);
                        }
                    }
                }
            }
            if self
                .work_delete
                .as_ref()
                .map(|path| *path == entry.path)
                .unwrap_or(false)
            {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("light.works.delete_confirm", name = entry.name).into_owned())
                            .small()
                            .color(p.warn),
                    );
                    if ui.button(t!("light.works.delete_forever").into_owned()).clicked() {
                        match effectlib::delete(&entry.path) {
                            Ok(()) => {
                                self.work_delete = None;
                                self.notice =
                                    Some((true, t!("light.works.deleted", name = entry.name).into_owned()));
                                self.reload_works();
                            }
                            Err(error) => self.works_error = Some(error),
                        }
                    }
                    if ui.button(t!("common.cancel").into_owned()).clicked() {
                        self.work_delete = None;
                    }
                });
            }
            ui.separator();
        }
    }

    fn reload_works(&mut self) {
        self.works_loaded = true;
        match effectlib::work_dir().and_then(|dir| effectlib::list(&dir)) {
            Ok(entries) => {
                self.works = entries;
                self.works_error = None;
            }
            Err(error) => {
                self.works = Vec::new();
                self.works_error = Some(error);
            }
        }
    }

    /// Save the current form as a new work. Refused without a board, without a
    /// name, or when the id is not an identity of the current family.
    fn save_work(&mut self, family: Option<Family>) {
        let Some(family) = family else {
            self.works_error = Some(
                t!("light.works.save_no_board").into_owned(),
            );
            return;
        };
        let name = self.work_name.trim();
        if name.is_empty() {
            self.works_error = Some(t!("light.works.save_no_name").into_owned());
            return;
        }
        let effect = match CodecEffect::from_id(family, self.draft.effect) {
            Ok(effect) => effect,
            Err(error) => {
                self.works_error = Some(error.to_string());
                return;
            }
        };
        let doc = effectlib::EffectDoc::new(
            name,
            self.work_note.trim(),
            effect,
            self.draft.speed,
            self.draft.brightness,
            self.draft.option,
            self.draft.rgb,
            self.draft.random_color,
        );
        match effectlib::work_dir().and_then(|dir| doc.save(&dir)) {
            Ok(path) => {
                self.notice = Some((true, t!("light.works.saved", path = path.display()).into_owned()));
                self.works_error = None;
                self.reload_works();
            }
            Err(error) => self.works_error = Some(error),
        }
    }

    /// Apply a saved work to the form, resolving the stored identity to the
    /// family's wire id (refusing when that family does not carry it).
    fn apply_work(&mut self, entry: &effectlib::EffectEntry, family: Option<Family>) {
        let Some(family) = family else {
            self.works_error = Some(t!("light.works.apply_no_board").into_owned());
            return;
        };
        let id = entry.effect.id(family);
        if !CodecEffect::accepts(family, id) {
            self.works_error = Some(
                t!(
                    "light.works.apply_not_in_family",
                    effect = entry.effect.en(),
                    id = id,
                    family = family.name()
                )
                .into_owned(),
            );
            return;
        }
        self.draft.effect = id;
        self.draft.speed = entry.speed;
        self.draft.brightness = entry.brightness;
        self.draft.option = entry.option;
        self.draft.rgb = entry.rgb;
        self.draft.random_color = entry.random_color;
        self.colour_hs = canvas::Hs::from_rgb(entry.rgb);
        self.works_error = None;
        self.notice = Some((true, t!("light.works.applied", name = entry.name).into_owned()));
        self.tab = LightTab::Light;
    }
}

/// The label for a mode in one family, falling back to the codec's wire name
/// for an id that belongs to the other family's table.
pub fn effect_label(family: Family, id: u8) -> String {
    if let Some(option) = effect_options(family)
        .into_iter()
        .find(|option| option.id == id)
    {
        return option.label;
    }
    match mode_name(id) {
        Some(name) => t!(
            "light.effect.out_of_family",
            id = format!("{id:02}"),
            name = name
        )
        .into_owned(),
        None => t!("light.effect.out_of_table", id = format!("{id:02}")).into_owned(),
    }
}

/// A drawn thumbnail for one saved effect: the colour dimmed to the saved
/// brightness, or the seven-swatch palette stripes when the work is Shining.
/// No image file is stored — the preview is painted from the document.
fn work_thumbnail(ui: &mut egui::Ui, theme: &Theme, entry: &effectlib::EffectEntry) {
    let p = theme.palette;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(76.0, 30.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let scale = |channel: u8| -> u8 {
        (u16::from(channel) * (u16::from(entry.brightness) + 1) / (u16::from(BRIGHTNESS_LEVEL_MAX) + 1))
            as u8
    };
    if entry.random_color {
        let stripe = rect.width() / 7.0;
        for (index, (_, colour)) in palette().iter().enumerate() {
            let stripe_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left() + stripe * index as f32, rect.top()),
                Vec2::new(stripe, rect.height()),
            );
            painter.rect_filled(
                stripe_rect,
                0.0,
                Color32::from_rgb(scale(colour.r), scale(colour.g), scale(colour.b)),
            );
        }
    } else {
        painter.rect_filled(
            rect,
            theme.radius.sm(),
            Color32::from_rgb(
                scale(entry.rgb[0]),
                scale(entry.rgb[1]),
                scale(entry.rgb[2]),
            ),
        );
    }
    painter.rect_stroke(
        rect,
        theme.radius.sm(),
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );
    let legend: String = entry.effect.en().chars().take(12).collect();
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        legend,
        egui::FontId::proportional(9.0),
        if entry.brightness >= 3 {
            Color32::from_black_alpha(200)
        } else {
            Color32::from_white_alpha(220)
        },
    );
}

/// The dialog for the one frame.
pub(crate) fn confirm_view_light(plan: &LightPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        t!("light.confirm.simulate").into_owned()
    } else {
        t!("light.confirm.send_frame").into_owned()
    };
    let mut view = ConfirmView::new(
        t!("light.confirm.light_title", model = plan.model).into_owned(),
        primary,
    )
    .row(
        t!("light.row.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("light.row.effect").into_owned(), plan.effect_text())
    .row(
        t!("light.row.speed").into_owned(),
        format!("{}/4", plan.param.speed.host()),
    )
    .row(
        t!("light.row.brightness").into_owned(),
        t!(
            "light.confirm.brightness_level_line",
            name = brightness_level(plan.param.brightness)
                .map(brightness_name)
                .unwrap_or_else(|| t!("light.brightness_name.out_of_scale").into_owned()),
            level = plan.param.brightness
        )
        .into_owned(),
    )
    .row(
        t!("light.row.colour").into_owned(),
        format!(
            "{:02x} {:02x} {:02x}",
            plan.param.rgb.r, plan.param.rgb.g, plan.param.rgb.b
        ),
    )
    .row(
        t!("light.row.flags").into_owned(),
        plan.param.flags.code().to_string(),
    )
    .row(
        t!("light.row.before").into_owned(),
        match &plan.before {
            Some(before) => t!(
                "light.confirm.before_mode_line",
                mode = before.mode,
                brightness = before.brightness
            )
            .into_owned(),
            None => t!("light.confirm.before_unread").into_owned(),
        },
    )
    .frame_caption(t!("light.confirm.light_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("light.confirm.light_hint").into_owned())
    .warning(t!("light.confirm.light_warning").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("light.confirm.dry_frame_note").into_owned());
    view = view.note(if plan.dry_run {
        t!("light.confirm.light_note_dry").into_owned()
    } else {
        t!("light.confirm.light_note_live").into_owned()
    });
    view
}

/// The dialog for the side-light frame.
pub(crate) fn confirm_view_sled(plan: &SledPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        t!("light.confirm.simulate").into_owned()
    } else {
        t!("light.confirm.send_frame").into_owned()
    };
    let mut view = ConfirmView::new(
        t!("light.confirm.sled_title", model = plan.model).into_owned(),
        primary,
    )
    .row(
        t!("light.row.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("light.row.family").into_owned(), plan.family.name().to_string())
    .row(
        t!("light.row.effect").into_owned(),
        format!(
            "{} · {}",
            plan.param.effect.en(),
            plan.param.effect.key()
        ),
    )
    .row(
        t!("light.row.wire_id").into_owned(),
        plan.param
            .effect
            .id(plan.family)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| t!("light.confirm.no_wire_id").into_owned()),
    )
    .row(
        t!("light.row.speed").into_owned(),
        plan.param.speed.to_string(),
    )
    .row(
        t!("light.row.brightness").into_owned(),
        plan.param.brightness.to_string(),
    )
    .row(
        t!("light.field.option").into_owned(),
        plan.param.option.to_string(),
    )
    .row(
        t!("light.row.dazzle").into_owned(),
        if plan.param.dazzle {
            t!("light.state.yes").into_owned()
        } else {
            t!("light.state.no").into_owned()
        },
    )
    .row(
        t!("light.row.colour").into_owned(),
        format!(
            "{:02x} {:02x} {:02x}",
            plan.param.rgb.r, plan.param.rgb.g, plan.param.rgb.b
        ),
    )
    .frame_caption(t!("light.confirm.sled_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("light.confirm.sled_hint").into_owned())
    .warning(t!("light.confirm.sled_warning").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("light.confirm.dry_frame_note").into_owned());
    if plan.dry_run {
        view = view.note(t!("light.confirm.simulate_frame_note").into_owned());
    }
    view
}

/// The dialog for the yc500 power-save frame.
pub(crate) fn confirm_view_power_save(plan: &PowerSavePlan) -> ConfirmView {
    let primary = if plan.dry_run {
        t!("light.confirm.simulate").into_owned()
    } else {
        t!("light.confirm.send_frame").into_owned()
    };
    let mut view = ConfirmView::new(
        t!("light.confirm.power_save_title", model = plan.model).into_owned(),
        primary,
    )
    .row(
        t!("light.row.board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(t!("light.row.family").into_owned(), plan.family.name().to_string())
    .row(
        t!("light.row.power_save").into_owned(),
        if plan.enabled {
            t!("light.power_save.enable").into_owned()
        } else {
            t!("light.power_save.disable").into_owned()
        },
    )
    .row(
        t!("light.row.preserved_bits").into_owned(),
        t!(
            "light.confirm.preserved_bits_line",
            byte2 = format!("{:02x}", plan.base.bitfield()),
            fn_hex = format!("{:01x}", u8::from(plan.base.fn_matrix)),
            channel = plan.base.channel
        )
        .into_owned(),
    )
    .frame_caption(t!("light.confirm.power_save_frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("light.confirm.power_save_hint").into_owned())
    .warning(t!("light.confirm.power_save_warning").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("light.confirm.dry_frame_note").into_owned());
    if plan.dry_run {
        view = view.note(t!("light.confirm.simulate_frame_note").into_owned());
    }
    view
}

impl GuiApp {
    /// The tab's one entry point.
    pub(crate) fn show_light(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let board = self.board();
        let app_dry = self.dry_run || self.is_demo();
        self.pages.light.geometry = self.pages.keyboard.layout;
        let request = {
            let page = &mut self.pages.light;
            let dry = app_dry;
            // Cada sub-aba ocupa a MESMA área da página. No app só uma é
            // desenhada por quadro, então isto não muda a tela; na varredura de
            // diagnóstico (que desenha as três em sequência no mesmo `Ui`)
            // garante que o conteúdo de `Light Edit` não seja cortado pelo que
            // a aba anterior já consumiu.
            //
            // A área começa onde o cabeçalho da página terminou, não no topo do
            // painel: `max_rect()` fazia a barra de sub-abas (Light / Light Edit
            // / My Works) ser pintada por cima do título "Iluminação".
            //
            // `new_child` and not `scope_builder`: the child paints in the area
            // without advancing the parent cursor, so the diagnostic sweep that
            // draws the three sub-tabs in one `Ui` puts all of them in the same
            // box (with `scope_builder` the second tab started below the first
            // and its labels were clipped away).
            let area = egui::Rect::from_min_max(ui.cursor().min, ui.max_rect().max);
            let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    ui.set_width(ui.available_width());
                    page.body(ui, &theme, board.as_ref(), dry)
                })
                .inner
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
                    self.note(true, t!("light.exec.read_done", mode = param.mode).into_owned());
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
            LightRequest::ReadLayer => {
                let Some(board) = board else {
                    self.note(false, LightError::NoBoard.to_string());
                    return;
                };
                let Some(family) = board.family_key.and_then(royuan_family) else {
                    self.note(
                        false,
                        LightError::FamilyUnsupported(board.family.clone()).to_string(),
                    );
                    return;
                };
                if self.is_demo() {
                    self.note(
                        false,
                        t!("light.exec.demo_layer_read").into_owned(),
                    );
                    return;
                }
                if let Err(refusal) = gate_idle(self.job.as_ref()) {
                    self.note(false, refusal.message_localized());
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = session::read_per_key_layer(board.vendor_id, board.product_id, family);
                    let _ = tx.send(Msg::LayerRead(result));
                });
                if let Err(error) = self.start(t!("light.exec.reading_layer").into_owned(), rx)
                {
                    self.note(false, error);
                }
            }
            LightRequest::PlanLayer => {
                match self.pages.light.layer_plan_request(board.as_ref(), app_dry) {
                    Ok(plan) => {
                        self.pages.light.layer_outcome = None;
                        self.confirm = Some(Confirmed::new(
                            ConfirmAction::PerKey(plan.clone()),
                            confirm_view_layer(&plan),
                        ));
                    }
                    Err(text) => self.note(false, text),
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
                    self.note(false, t!("light.exec.demo_sled_read").into_owned());
                    return;
                }
                if let Err(refusal) = gate_idle(self.job.as_ref()) {
                    self.note(false, refusal.message_localized());
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = session::read_sled(board.vendor_id, board.product_id, family);
                    let _ = tx.send(Msg::SledRead(result));
                });
                if let Err(error) = self.start(t!("light.exec.reading_sled").into_owned(), rx) {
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
                    self.note(false, t!("light.exec.demo_power_save_read").into_owned());
                    return;
                }
                if let Err(refusal) = gate_idle(self.job.as_ref()) {
                    self.note(false, refusal.message_localized());
                    return;
                }
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = session::read_power_save(board.vendor_id, board.product_id, family);
                    let _ = tx.send(Msg::PowerSaveRead(result));
                });
                if let Err(error) = self.start(t!("light.exec.reading_power_save").into_owned(), rx) {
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
    /// stored and reported; a real send goes through the one worker slot,
    /// `SET_LEDPARAM 0x07` then a `GET_LEDPARAM 0x87` read-back in one session.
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
            let outcome = LightOutcome::simulated(&plan);
            self.pages.light.last_plan = Some(plan.clone());
            self.pages.light.last_outcome = Some(outcome.clone());
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Light,
                0,
                outcome.describe(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = worker.send().map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::LightSent(result));
        });
        if let Err(error) = self.start(t!("light.exec.sending_light").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Light,
                error,
            ));
        }
    }

    /// The per-key layer confirmation. Dry-run reports the plan and sends
    /// nothing; a real send opens the board on the worker slot, writes the seven
    /// pages through the region backend and reads the layer back.
    pub(crate) fn execute_layer_plan(&mut self, plan: LayerPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::PerKey,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Light, &refusal);
            return;
        }
        if plan.dry_run {
            self.pages.light.layer_outcome = Some(LayerOutcome::simulated());
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Light,
                plan.pages(),
                t!("light.exec.plan_layer_mounted", plan = plan.describe()).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_per_key_layer(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::LayerSent(result));
        });
        if let Err(error) = self.start(t!("light.exec.sending_layer").into_owned(), rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Light,
                error,
            ));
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
                t!("light.exec.plan_sled_mounted", plan = plan.describe()).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_sled(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::SledSent(result));
        });
        if let Err(error) = self.start(t!("light.exec.sending_sled").into_owned(), rx) {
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
                t!("light.exec.plan_power_save_mounted", plan = plan.describe()).into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::send_power_save(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::PowerSaveSent(result));
        });
        if let Err(error) = self.start(t!("light.exec.sending_power_save").into_owned(), rx) {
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
    use rust_i18n::t;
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
        assert_eq!(LightField::Brightness.max(), BRIGHTNESS_LEVEL_MAX);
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
        let labels: BTreeSet<String> = effect_options(Family::Gen2)
            .iter()
            .map(|option| option.label.clone())
            .collect();
        assert_eq!(labels.len(), EFFECT_COUNT as usize);
    }

    // ------------------------------------------------------------------ frame
    #[test]
    fn o_frame_do_plano_e_o_set_ledparam_do_codec() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        assert!(plan.describe().contains("brilho nível 4/4 (Brilho)"));
        assert!(plan.describe().contains("byte do fio 4"));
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
            LayerPlan::prepare_for(None, &draft(), Some(&[0u8; per_key::LAYER_BYTES]), true).err(),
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
        assert_eq!(plan.frames.len(), 1, "o plano global é um frame só");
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
    fn enviar_plano_tem_rota_de_escrita() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let dry = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        let live = LightPlan::prepare(Some(&demo_board()), &draft(), None, false).expect("plano");
        let dry_result = dry.send();
        assert!(
            dry_result.is_ok(),
            "dry-run da rota 0x07 não pode ser recusa: {dry_result:?}"
        );
        assert!(
            matches!(
                &dry_result,
                Ok(LightOutcome {
                    sent: false,
                    verdict: LightVerdict::Simulated,
                    ..
                })
            ),
            "dry-run deve devolver veredito simulado: {dry_result:?}"
        );
        let live_result = format!("{:?}", live.send());
        assert!(
            !live_result.contains("NoEnginePath"),
            "a rota 0x07 não pode devolver NoEnginePath: {live_result}"
        );
    }

    #[test]
    fn modal_do_efeito_global_diz_codec_e_releitura() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let live = LightPlan::prepare(Some(&demo_board()), &draft(), None, false).expect("plano");
        let view = confirm_view_light(&live);
        let warning = view.warning.unwrap_or_default();
        assert!(warning.contains("codec"), "{warning}");
        assert!(warning.contains("releitura"), "{warning}");
        assert!(!warning.contains("sem rota"), "{warning}");
        assert!(!warning.contains("plano é simulado"), "{warning}");
        assert!(view.primary.contains("Enviar"), "{}", view.primary);
        assert!(!view.primary.contains("Simular"), "{}", view.primary);

        let dry = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        let dry_view = confirm_view_light(&dry);
        assert!(dry_view.primary.contains("Simular"), "{}", dry_view.primary);
        assert!(
            dry_view.primary.contains("nada é enviado"),
            "{}",
            dry_view.primary
        );
        let note = dry_view.note.unwrap_or_default();
        assert!(note.contains("nada é enviado"), "{note}");
    }

    #[test]
    fn envio_global_cobre_antes_durante_e_depois() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut app = GuiApp::for_test();
        app.advanced = true;
        app.dry_run = false;
        app.boards = vec![demo_board()];
        app.selection = Some(Selection::Device(0));
        let board = app.board();
        let plan = LightPlan::prepare(board.as_ref(), &draft(), None, false).expect("plano");

        // ANTES: nada enviado, nenhum veredito, aviso sem rota fora do modal.
        assert!(app.job.is_none());
        assert!(app.pages.light.last_outcome.is_none());
        let warning = confirm_view_light(&plan).warning.unwrap_or_default();
        assert!(!warning.contains("sem rota"), "{warning}");

        // DURANTE: rótulo de envio no slot único, veredito ainda ausente.
        app.execute_light_plan(plan.clone());
        let label = app.job.as_ref().map(|job| job.label.clone()).unwrap_or_default();
        assert!(label.contains("efeito global"), "{label}");
        assert!(app.pages.light.last_outcome.is_none());

        // DEPOIS: before/after e veredito publicados; nenhum aviso de sem rota.
        let outcome = LightOutcome {
            sent: true,
            before: Some(plan.param),
            after: Some(plan.param),
            verdict: LightVerdict::Verified,
        };
        let line = outcome.describe();
        assert!(line.contains("leitura de volta confere"), "{line}");
        assert!(line.contains("antes") && line.contains("depois"), "{line}");
        assert!(line.contains("modo"), "{line}");
        app.handle(Msg::LightSent(Ok((outcome.clone(), plan.clone()))));
        assert_eq!(app.pages.light.last_outcome, Some(outcome));
        let (ok, status) = app.status.last().cloned().expect("linha de status");
        assert!(ok && status.contains("leitura de volta confere"), "{status}");
        assert!(!status.contains("sem rota"), "{status}");
    }

    #[test]
    fn todos_os_vereditos_do_envio_global_e_a_falha_de_hid_publicam_linha() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        for verdict in [
            LightVerdict::Simulated,
            LightVerdict::Verified,
            LightVerdict::Unverified,
            LightVerdict::Mismatch {
                expected: "07".into(),
                got: "08".into(),
            },
        ] {
            let mut app = GuiApp::for_test();
            let outcome = LightOutcome {
                sent: !matches!(verdict, LightVerdict::Simulated),
                before: None,
                after: None,
                verdict: verdict.clone(),
            };
            app.handle(Msg::LightSent(Ok((outcome.clone(), plan.clone()))));
            let (ok, text) = app.status.last().cloned().expect("status");
            assert_eq!(
                ok,
                matches!(verdict, LightVerdict::Simulated | LightVerdict::Verified),
                "{text}"
            );
            assert_eq!(app.pages.light.last_outcome, Some(outcome));
            assert!(!text.contains("sem rota"), "{text}");
        }
        let mut app = GuiApp::for_test();
        app.handle(Msg::LightSent(Err("0x87: eco".into())));
        let (ok, text) = app.status.last().cloned().expect("status");
        assert!(!ok && text.contains("0x87: eco"), "{text}");
        assert!(app.pages.light.last_outcome.is_none());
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

    fn demo_layer_base() -> Vec<u8> {
        vec![0x11; per_key::LAYER_BYTES]
    }

    fn q_slot() -> u8 {
        let key = keygrid::KEYS
            .iter()
            .find(|key| key.name == "KeyQ")
            .expect("Q no desenho");
        perkey_layer::led_slot_for_key(key).expect("Q na tabela medida").slot
    }

    /// A tecla clicada vira o slot **da tabela medida**, não o índice do
    /// desenho: os dois espaços de slot não coincidem.
    #[test]
    fn a_tecla_selecionada_mapeia_para_o_slot_da_tabela() {
        let key = keygrid::KEYS
            .iter()
            .find(|key| key.name == "KeyQ")
            .expect("Q no desenho");
        let slot = perkey_layer::led_slot_for_key(key).expect("Q medida");
        assert_eq!(slot.label, "Q");
        assert_ne!(slot.slot, key.slot, "slot do desenho ≠ índice do LED");

        let mut form = draft();
        assert!(form.layer.select(Some(slot.slot)));
        form.key_colour = [0x00, 0x00, 0xFF];
        assert_eq!(form.paint_selected(), Ok(()));
        assert_eq!(form.colour_of(slot.slot), ([0x00, 0x00, 0xFF], true));
        // Um LED que a tabela não mede não vira seleção nem cor.
        assert!(!form.layer.select(Some(4)));
        assert_eq!(form.layer.set(4, [1, 2, 3]), Err(4));
    }

    /// O plano da camada: sete páginas `0x0C`, só a tripla da tecla alterada, e
    /// recusado sem a leitura da placa.
    #[test]
    fn o_plano_por_tecla_monta_sete_paginas_e_muda_so_a_tripla_da_tecla() {
        let mut form = draft();
        let slot = q_slot();
        form.layer.select(Some(slot));
        form.key_colour = [0xFF, 0x00, 0x00];
        form.paint_selected().expect("LED medido");
        let base = demo_layer_base();
        let plan = LayerPlan::prepare_for(Some(&demo_board()), &form, Some(&base), true)
            .expect("plano com base lida");
        assert_eq!(plan.pages(), per_key::LAYER_PAGES);
        assert_eq!(plan.frames[0][0], 0x0C, "SAVE_CUSTOM_LAYER");
        let range = perkey_layer::triple_range(slot).expect("tripla");
        let changed: Vec<usize> = base
            .iter()
            .zip(plan.layer.iter())
            .enumerate()
            .filter(|(_, (before, after))| before != after)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(changed, range.collect::<Vec<_>>());
        assert_eq!(plan.triple_of(slot), Some([0xFF, 0x00, 0x00]));
        assert!(plan.describe().contains("7 páginas"));

        // Sem leitura, o plano recusa: os outros 375 bytes não são inventados.
        match LayerPlan::prepare_for(Some(&demo_board()), &form, None, true) {
            Err(LightError::Layer(LayerError::BaseMissing)) => {}
            other => panic!("esperava base ausente, veio {other:?}"),
        }
        // Sem tecla pintada, nem plano.
        match LayerPlan::prepare_for(Some(&demo_board()), &draft(), Some(&base), true) {
            Err(LightError::Layer(LayerError::NoKeys)) => {}
            other => panic!("esperava nenhuma tecla, veio {other:?}"),
        }
    }

    /// O diálogo da camada: sete páginas, o diff das teclas e o aviso de que a
    /// escrita ainda não foi provada na placa (aviso, não bloqueio).
    #[test]
    fn o_dialogo_da_camada_mostra_as_sete_paginas_e_o_aviso() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut form = draft();
        let slot = q_slot();
        form.layer.select(Some(slot));
        form.key_colour = [0xFF, 0x00, 0x00];
        form.paint_selected().expect("LED medido");
        let plan = LayerPlan::prepare_for(Some(&demo_board()), &form, Some(&demo_layer_base()), true)
            .expect("plano");
        let view = confirm_view_layer(&plan);
        assert!(view.dry_run, "o plano herda o dry-run");
        assert!(view.primary.contains("Simular"));
        let rows = view
            .rows
            .iter()
            .map(|(label, value)| format!("{label} {value}"))
            .collect::<Vec<_>>()
            .join(" · ");
        assert!(rows.contains("Q"), "o diff nomeia a tecla: {rows}");
        assert!(rows.contains("378 bytes"), "{rows}");
        assert!(
            view.warning.unwrap_or_default().contains("Não verificado"),
            "o aviso de hardware é aviso, não bloqueio"
        );
        assert!(plan.describe().contains("7 páginas"));
    }

    /// A mensagem medida do erro de eco que a sessão entrega à página.
    const ECHO_ERROR: &str = "0x8C: leitura falhou em per_key_lighting: 0x8c voltou ECO: frame \
                              idêntico ao pedido byte a byte; a placa não respondeu";

    fn page_with_echo() -> LightPage {
        let mut page = LightPage::default();
        page.layer_error = Some(ECHO_ERROR.to_string());
        page
    }

    fn page_answered() -> LightPage {
        let mut page = LightPage::default();
        page.layer_reading = Some(LayerReading {
            family: Family::Gen2,
            layer: demo_layer_base(),
            note: "camada por tecla lida da placa (0x8C)".to_string(),
        });
        page
    }

    /// Leitura com ECO: o recurso fica **indisponível nesta firmware**, o botão
    /// fica desabilitado com o motivo medido e o teclado não pinta por tecla.
    #[test]
    fn leitura_com_eco_deixa_o_recurso_indisponivel_e_o_botao_desabilitado() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut page = page_with_echo();
        let availability = page.layer_availability();
        assert!(is_echo_refusal(ECHO_ERROR));
        assert_eq!(
            availability,
            LayerAvailability::Unavailable {
                reason: ECHO_ERROR.to_string(),
                echo: true,
            }
        );
        assert!(!availability.edit_enabled(), "o editor por tecla fica fechado");
        assert!(
            !availability.plan_enabled(true),
            "o plano fica desabilitado mesmo com a placa selecionada"
        );
        assert_eq!(availability.state_label(), layer_unavailable_state());
        let line = availability.state_line();
        assert!(line.contains("indisponível nesta firmware"), "{line}");
        assert!(
            line.contains("a placa não responde à leitura da camada por tecla"),
            "{line}"
        );
        assert!(line.contains("o frame volta como eco"), "{line}");
        assert!(!line.contains("leia a camada antes do plano"), "{line}");
        let refusal = availability.plan_refusal().expect("há recusa");
        assert!(refusal.contains("nada foi enviado"), "{refusal}");

        // Um rascunho pintado não aparece no teclado: só a lavagem do efeito.
        let slot = q_slot();
        page.draft.layer.set(slot, [1, 2, 3]).expect("LED medido");
        assert_eq!(page.layer_paint(slot), None, "nada de pintura por tecla");

        // Clicar a tecla não seleciona nem promete cor: devolve o motivo.
        let (ok, notice) = page.touch_led(slot);
        assert!(!ok);
        assert!(notice.contains("o frame volta como eco"), "{notice}");
        assert_eq!(page.draft.layer.selected(), None);
    }

    /// Leitura que responde: o editor e o plano por tecla voltam sozinhos — a
    /// decisão é pelo resultado, não pela família.
    #[test]
    fn leitura_que_responde_habilita_o_editor_e_o_plano() {
        let mut page = page_answered();
        let availability = page.layer_availability();
        assert_eq!(availability, LayerAvailability::Available);
        assert!(availability.edit_enabled());
        assert!(availability.plan_enabled(true));
        assert!(!availability.plan_enabled(false), "sem placa ainda não há plano");
        assert_eq!(availability.plan_refusal(), None);

        let slot = q_slot();
        let (ok, notice) = page.touch_led(slot);
        assert!(ok, "{notice}");
        assert_eq!(page.draft.layer.selected(), Some(slot));
        page.draft.key_colour = [0x12, 0x34, 0x56];
        page.draft.paint_selected().expect("LED medido");
        assert_eq!(page.layer_paint(slot), Some([0x12, 0x34, 0x56]));

        let plan = page
            .layer_plan_request(Some(&demo_board()), true)
            .expect("plano com leitura que respondeu");
        assert_eq!(plan.pages(), per_key::LAYER_PAGES);
        assert_eq!(plan.frames[0][0], 0x0C, "SAVE_CUSTOM_LAYER");
    }

    /// Sem leitura que responda não existe plano nem caminho de escrita.
    #[test]
    fn com_a_leitura_falhando_nenhum_plano_ou_escrita_e_oferecido() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // ECO: a recusa nomeia a firmware e não monta frame nenhum.
        let mut page = page_with_echo();
        let slot = q_slot();
        page.draft.layer.set(slot, [9, 9, 9]).expect("LED medido");
        let refusal = page
            .layer_plan_request(Some(&demo_board()), false)
            .expect_err("leitura com eco não monta plano");
        assert!(refusal.contains("indisponível nesta firmware"), "{refusal}");
        assert!(refusal.contains("o frame volta como eco"), "{refusal}");

        // Sem leitura nenhuma: a recusa é a antiga, que ainda vale quando a
        // placa não foi lida nesta sessão.
        let unread = LightPage::default();
        let refusal = unread
            .layer_plan_request(Some(&demo_board()), false)
            .expect_err("sem leitura não há plano");
        assert!(refusal.contains("leia a camada antes do plano"), "{refusal}");

        // Falha de transporte não é eco: o motivo difere, o bloqueio é o mesmo.
        let mut page = LightPage::default();
        page.layer_error = Some("0x8C: leitura falhou em per_key_lighting: timeout".to_string());
        let availability = page.layer_availability();
        assert!(!availability.edit_enabled());
        assert!(!availability.plan_enabled(true));
        assert_eq!(
            availability.state_label(),
            "indisponível nesta sessão",
            "sem ECO não se culpa a firmware"
        );
        assert!(!is_echo_refusal("0x8C: leitura falhou em per_key_lighting: timeout"));
    }

    /// O slider é 0..4 e o byte do frame é o nível: nenhum byte cru passa.
    #[test]
    fn o_slider_de_brilho_manda_o_byte_do_nivel() {
        for level in 0..=BRIGHTNESS_LEVEL_MAX {
            let mut form = draft();
            form.set_field(Family::Gen2, LightField::Brightness, u16::from(level))
                .expect("0..=4");
            assert_eq!(brightness_byte(form.brightness), Ok(level));
            let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
            assert_eq!(plan.param.brightness, level, "byte do fio = nível");
            assert_eq!(plan.frames[0][3], level);
        }
        let mut form = draft();
        assert!(form
            .set_field(
                Family::Gen2,
                LightField::Brightness,
                u16::from(BRIGHTNESS_LEVEL_MAX) + 1
            )
            .is_err());
    }

    /// A tecla que a tabela não mede continua no desenho, mas não é editável e
    /// diz o motivo.
    #[test]
    fn a_tecla_fora_da_tabela_medida_recusa_com_motivo() {
        let key: &'static keygrid::GridKey = keygrid::KEYS
            .iter()
            .find(|key| key.name == "Enter")
            .expect("Enter no desenho");
        assert!(perkey_layer::led_slot_for_key(key).is_none());
        let error = LightError::KeyWithoutLed { name: key.name };
        assert!(error.to_string().contains("tabela medida"));
        assert!(!perkey_layer::NO_LED_REASON.contains("0x"));
    }

    /// O cartão único cabe em 1440×960: teclado no topo, divisória, duas colunas
    /// lado a lado e o rodapé embaixo, sem sobreposição.
    #[test]
    fn o_cartao_cabe_em_1440_por_960_com_duas_colunas() {
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), LIGHT_CONTENT_AT_1440);
        assert!(lighting_fits(area), "a área útil da janela precisa comportar o cartão");
        let layout = lighting_layout(area);
        assert!(
            layout.keyboard.bottom() <= layout.divider_y,
            "a divisória fica abaixo do teclado"
        );
        assert!(
            layout.left.top() > layout.divider_y,
            "as colunas começam abaixo da divisória"
        );
        assert!(!layout.left.intersects(layout.right), "as colunas não se sobrepõem");
        assert!(layout.right.left() > layout.left.right(), "esquerda antes da direita");
        assert!(
            layout.left.width() > layout.right.width(),
            "a grade do fornecedor é a coluna larga"
        );
        assert!(layout.left.height() >= LIGHT_COLUMNS_MIN_HEIGHT);
        assert!(layout.right.height() >= LIGHT_COLUMNS_MIN_HEIGHT);
        assert!(layout.actions.top() >= layout.left.bottom(), "rodapé abaixo das colunas");
        assert!(
            layout.actions.right() >= layout.right.right() - 0.5,
            "o rodapé (Confirmar + AI) vai até a borda direita do cartão"
        );
        assert!(layout.bottom <= area.bottom(), "nada passa do rodapé");
        // O teclado cresceu para a proporção do original e começa no topo do
        // cartão: 0,746 × 1119 ≈ 835 px, sem linha de placa acima.
        let kb_w = layout.keyboard.width();
        assert!(
            (kb_w - 835.0).abs() <= 2.0,
            "teclado deve medir 835 px em 1440, mediu {kb_w}"
        );
        assert_eq!(layout.keyboard.top(), area.top(), "o teclado começa no topo");
        // A mesma função numa janela mais estreita continua com duas colunas.
        let narrow = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(900.0, 636.0));
        let layout = lighting_layout(narrow);
        assert!(!layout.left.intersects(layout.right));
        assert!(layout.right.width() >= 240.0);
        assert!(
            layout.keyboard.width() > 600.0,
            "em 900 px o teclado não volta ao teto antigo de 640: {}",
            layout.keyboard.width()
        );
    }

    // ------------------------------------------------------- shell cleanup
    #[derive(Clone, Debug)]
    enum Paint {
        Rect {
            rect: Rect,
            fill: Color32,
        },
        Text {
            rect: Rect,
            text: String,
            color: Color32,
        },
    }

    fn walk_paint(shape: &egui::Shape, out: &mut Vec<Paint>) {
        match shape {
            egui::Shape::Rect(rect) => out.push(Paint::Rect {
                rect: rect.rect,
                fill: rect.fill,
            }),
            egui::Shape::Text(text) => {
                let color = text.override_text_color.unwrap_or_else(|| {
                    text.galley
                        .job
                        .sections
                        .last()
                        .map(|section| section.format.color)
                        .unwrap_or(text.fallback_color)
                });
                out.push(Paint::Text {
                    rect: Rect::from_min_size(text.pos, text.galley.size()),
                    text: text.galley.text().to_string(),
                    color,
                });
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    walk_paint(shape, out);
                }
            }
            _ => {}
        }
    }

    fn paint_light(app: &mut GuiApp) -> Vec<Paint> {
        use egui::{CentralPanel, RawInput};
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut input = RawInput::default();
        input.screen_rect = Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(1440.0, 960.0),
        ));
        let mut output = None;
        for _ in 0..2 {
            ctx.begin_pass(input.clone());
            CentralPanel::default().show(&ctx, |ui| {
                ui.set_width(1119.0);
                app.show_light(ui);
            });
            output = Some(ctx.end_pass());
        }
        let mut paints = Vec::new();
        for clipped in &output.unwrap().shapes {
            walk_paint(&clipped.shape, &mut paints);
        }
        paints
    }

    fn card_rect(paints: &[Paint], contains: egui::Pos2) -> Rect {
        paints
            .iter()
            .filter_map(|paint| match paint {
                Paint::Rect { rect, fill }
                    if *fill == Color32::WHITE
                        && rect.height() > 300.0
                        && rect.contains(contains) =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
            .expect("o cartão branco não foi pintado")
    }

    /// "Shining" and the selected "Wave" cell carry `p.text`, whose contrast
    /// over the mint fill is at least 4,5:1 (7,4:1) — never white (1,4:1) and
    /// never `accent_text` (3,3:1).
    #[test]
    fn o_selecionado_da_iluminacao_usa_tinta_de_contraste() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Light;
        app.pages.light.tab = LightTab::Light;
        let paints = paint_light(&mut app);
        let accent = Theme::official().palette.accent;
        let shining = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { text, color, .. } if text == "Shining" => Some(*color),
                _ => None,
            })
            .expect("o botão Shining não foi pintado");
        assert!(
            crate::theme::contrast_ratio(shining, accent) >= 4.5,
            "Shining {shining:?} sobre o mint {accent:?} abaixo de 4,5:1"
        );
        let wave = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { text, color, .. } if text.starts_with("Wave") => Some(*color),
                _ => None,
            })
            .expect("a célula Wave não foi pintada");
        assert!(
            crate::theme::contrast_ratio(wave, accent) >= 4.5,
            "a célula ativa Wave {wave:?} sobre o mint {accent:?} abaixo de 4,5:1"
        );
    }

    /// "Restaurar padrão" is inside the card, right-aligned, and the
    /// "Modo de reprodução" line stays above the footer divider.
    #[test]
    fn restaurar_padrao_fica_dentro_do_cartao_e_o_modo_acima_do_rodape() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Light;
        app.pages.light.tab = LightTab::Light;
        let paints = paint_light(&mut app);
        let restore = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { rect, text, .. } if *text == light_tab_sections()[3] => Some(*rect),
                _ => None,
            })
            .expect("Restaurar padrão não foi pintado");
        let mode = paints
            .iter()
            .find_map(|paint| match paint {
                Paint::Text { rect, text, .. } if text == "Modo de reprodução" => Some(*rect),
                _ => None,
            })
            .expect("Modo de reprodução não foi pintado");
        let card = card_rect(&paints, restore.center());
        assert!(
            card.contains_rect(restore),
            "Restaurar padrão {restore:?} saiu do cartão {card:?}"
        );
        assert!(
            restore.right() <= card.right() - 20.0,
            "Restaurar padrão perdeu a margem de 24 px: {restore:?} / {card:?}"
        );
        let footer_top = card.bottom() - (LIGHT_FOOTER_HEIGHT + LIGHT_RESTORE_HEIGHT);
        assert!(
            mode.bottom() <= footer_top + 1.0,
            "Modo de reprodução termina em {:.1}, na divisória do rodapé {footer_top:.1}",
            mode.bottom()
        );
    }

    /// Custom Color keeps the visible row to the 18 px square plus `Cor...`.
    /// With the popup closed the preset swatches must not be painted at all:
    /// before the fix they overflowed the column onto Brilho/Velocidade/Modo.
    #[test]
    fn paleta_custom_color_fica_no_popup_e_nao_pinta_a_coluna() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Light;
        app.pages.light.tab = LightTab::Light;
        app.pages.light.draft.random_color = false;
        let paints = paint_light(&mut app);

        // O padding do tema dá 48×32 px ao botão de 18 px: a paleta pintada
        // na linha visível aparece como retângulo curto com cor da paleta.
        let fills: Vec<Color32> = palette()
            .iter()
            .map(|(_, rgb)| Color32::from_rgb(rgb.r, rgb.g, rgb.b))
            .collect();
        let swatches: Vec<Rect> = paints
            .iter()
            .filter_map(|paint| match paint {
                Paint::Rect { rect, fill }
                    if fills.contains(fill) && rect.width() <= 80.0 && rect.height() <= 40.0 =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .collect();
        assert!(swatches.is_empty(), "swatches fora do popup: {swatches:?}");

        let menu = t!("light.colour.menu").into_owned();
        assert!(
            paints
                .iter()
                .any(|paint| matches!(paint, Paint::Text { text, .. } if *text == menu)),
            "o botão {menu} saiu da linha visível"
        );
        for label in ["Brilho", "Velocidade", "Modo de reprodução"] {
            assert!(
                paints
                    .iter()
                    .any(|paint| matches!(paint, Paint::Text { text, .. } if text == label)),
                "o rótulo {label} desapareceu"
            );
        }
    }

    // -------------------------------------------------------- page defaults
    #[test]
    fn a_aba_nasce_em_dry_run() {
        let _locale_guard = crate::i18n::locale_test_lock();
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
                    labels.insert(option.label.clone()),
                    "rótulo repetido: {}",
                    option.label
                );
                assert_eq!(effect_label(family, option.id), option.label);
                // O par literal vai junto do rótulo PT: fornecedor + codec + id.
                let pair = option.pair_label();
                assert_eq!(
                    pair,
                    format!("{} · {} · id {}", option.effect.en(), option.effect.key(), option.id)
                );
                assert!(pair.contains("id "), "{pair}");
                assert!(
                    !pair.starts_with("id "),
                    "o id nunca aparece sozinho: {pair}"
                );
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
            .all(|option| !option.label.to_lowercase().contains("aleat")));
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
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

        let options = light_playback_options(Family::Gen2, true);
        assert_eq!(options.len(), 16, "0..=15 no modo diagnóstico");
        assert_eq!(options.first().map(|option| option.id), Some(0));
        assert_eq!(options.last().map(|option| option.id), Some(15));
    }

    #[test]
    fn modo_de_reproducao_limpo_mostra_o_nome_ou_padrao_e_nao_a_familia() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // Sem debug, nenhum rótulo carrega a família nem o índice cru.
        let clean = light_playback_options(Family::Gen2, false);
        assert_eq!(clean.len(), 1, "sem nome publicado, só o padrão");
        assert_eq!(clean[0].id, 0);
        assert_eq!(clean[0].label, "Padrão");
        for family in [Family::Gen2, Family::Yc500] {
            for option in light_playback_options(family, false) {
                assert!(
                    !option.label.contains(family.name()) && !option.label.contains("opção"),
                    "rótulo limpo vazou diagnóstico: {}",
                    option.label
                );
            }
        }
        // Nome do produto, quando o registro publicar, tem precedência.
        assert_eq!(
            playback_option_label(Family::Gen2, 0, Some("Ciclo suave"), false),
            "Ciclo suave"
        );
        assert_eq!(
            playback_option_label(Family::Gen2, 7, None, false),
            "Padrão",
            "registro sem nome cai no padrão, nunca em “opção 7”"
        );
        // Com debug, volta o rótulo atual com a família.
        assert_eq!(
            playback_option_label(Family::Gen2, 0, None, true),
            "opção 0 · gen2"
        );
        assert_eq!(
            playback_option_label(Family::Yc500, 3, Some("Ciclo suave"), true),
            "opção 3 · yc500",
            "o modo diagnóstico é o índice e a família, como antes"
        );
        let debug = light_playback_options(Family::Yc500, true);
        assert_eq!(debug.len(), 16);
        assert_eq!(debug[0].label, "opção 0 · yc500");
    }

    // ------------------------------------------------- grade do fornecedor
    #[test]
    fn a_grade_do_fornecedor_tem_vinte_botoes_em_cinco_por_quatro() {
        assert_eq!(VENDOR_EFFECT_GRID.len(), 20);
        assert_eq!(VENDOR_EFFECT_GRID.len() % VENDOR_GRID_COLUMNS, 0);
        assert_eq!(VENDOR_EFFECT_GRID.len() / VENDOR_GRID_COLUMNS, 4);
        assert_eq!(VENDOR_EFFECT_GRID[0], "Wave");
        assert_eq!(VENDOR_EFFECT_GRID[19], "Music Follow");
        let names: BTreeSet<&str> = VENDOR_EFFECT_GRID.iter().copied().collect();
        assert_eq!(names.len(), 20, "nenhum botão se repete");
        for family in [Family::Gen2, Family::Yc500] {
            let grid = vendor_grid(family);
            assert_eq!(grid.len(), 20);
            for cell in &grid {
                assert!(
                    cell.available(),
                    "{} deveria existir no {}: {:?}",
                    cell.vendor,
                    family.name(),
                    cell.disabled
                );
            }
        }
    }

    #[test]
    fn a_geometria_da_grade_e_identica_com_e_sem_selecao() {
        let cells = vendor_grid(Family::Gen2);
        let origin = egui::pos2(17.0, 23.0);
        let width = 640.0;
        let none = vendor_grid_boxes(origin, width, &cells, None);
        let wave = vendor_grid_boxes(origin, width, &cells, Some(4));
        let cross = vendor_grid_boxes(origin, width, &cells, Some(16));
        assert_eq!(none.len(), 20);
        assert_eq!(wave.len(), 20);
        assert_eq!(cross.len(), 20);

        // Nenhuma seleção muda posição ou tamanho: só o flag `selected`.
        for index in 0..20 {
            assert_eq!(
                none[index].rect, wave[index].rect,
                "seleção de Wave mexeu na célula {index}"
            );
            assert_eq!(
                none[index].rect, cross[index].rect,
                "seleção de Colorful Cross mexeu na célula {index}"
            );
            assert_eq!(none[index].rect.size(), wave[index].rect.size());
            assert!(!none[index].selected, "sem seleção, nada marcado");
        }
        assert!(wave[0].selected, "Wave é a primeira célula (id 4)");
        assert!(cross[12].selected, "Colorful Cross é a 13ª (id 16)");
        assert_eq!(wave.iter().filter(|b| b.selected).count(), 1);
        assert_eq!(cross.iter().filter(|b| b.selected).count(), 1);

        // Cinco colunas alinhadas: o x de cada coluna é o mesmo nas 4 linhas.
        let cell_w = vendor_cell_width(width);
        assert!(cell_w >= 1.0);
        for column in 0..VENDOR_GRID_COLUMNS {
            let x = none[column].rect.min.x;
            for row in 1..4 {
                assert_eq!(
                    none[row * VENDOR_GRID_COLUMNS + column].rect.min.x,
                    x,
                    "coluna {column} desalinhou na linha {row}"
                );
            }
        }
        // 20 caixas do mesmo tamanho, dentro da largura da coluna.
        for cell in &none {
            assert_eq!(cell.rect.width(), cell_w);
            assert_eq!(cell.rect.height(), VENDOR_CELL_HEIGHT);
        }
        assert!(none[19].rect.max.x <= origin.x + width + 0.01);
        let block = vendor_grid_size(cell_w);
        assert!((block.x - (none[19].rect.max.x - origin.x)).abs() < 0.01);
        // Altura do bloco é a mesma independente da seleção.
        assert_eq!(
            vendor_grid_boxes(origin, width, &cells, Some(22))[19].rect.max.y,
            none[19].rect.max.y
        );
    }

    #[test]
    fn clique_na_grade_valida_pela_tabela_da_familia_e_nao_escreve_id_recusado() {
        // ANTES: Wave (id 4) é o efeito selecionado.
        let mut form = draft();
        form.effect = 4;
        let before = form.clone();
        assert_eq!(
            CodecEffect::from_id(Family::Gen2, 4).expect("Wave no gen2"),
            CodecEffect::Wave
        );

        // DURANTE: passar o mouse (sem clique) não tem id e não mexe no draft.
        assert_eq!(apply_picked_effect(&mut form, Family::Gen2, None), None);
        assert_eq!(form, before, "hover não pode trocar o efeito");
        assert_eq!(form.effect, 4, "Wave continua selecionado durante o hover");

        // DEPOIS: clique em Ripple (id 5) aplica o id e o publica como Ok.
        assert_eq!(
            apply_picked_effect(&mut form, Family::Gen2, Some(5)),
            Some(Ok(5))
        );
        assert_eq!(form.effect, 5);
        assert_ne!(form.effect, before.effect, "Wave saiu da seleção");
        assert_eq!(
            CodecEffect::from_id(Family::Gen2, 5).expect("Ripple no gen2"),
            CodecEffect::Ripple
        );
        assert!(form.param(Family::Gen2).is_ok());

        // Um id fora da tabela é recusa tipada: nada é escrito no draft.
        let mut form = draft();
        form.effect = 4;
        let before = form.clone();
        assert!(CodecEffect::from_id(Family::Yc500, 25).is_err());
        assert_eq!(
            apply_picked_effect(&mut form, Family::Yc500, Some(25)),
            Some(Err(LightError::EffectRefused {
                id: 25,
                family: "yc500",
                allowed: effects::mode_range(Family::Yc500),
            }))
        );
        assert_eq!(form, before, "id recusado não pode mudar o draft");
        assert_eq!(form.effect, 4, "Wave permanece após a recusa");

        // O id 66 só existe no yc500: a mesma grade recusa na outra família.
        let mut yc500 = draft();
        assert_eq!(
            apply_picked_effect(&mut yc500, Family::Yc500, Some(66)),
            Some(Ok(66))
        );
        assert_eq!(yc500.effect, 66);
        assert!(CodecEffect::from_id(Family::Gen2, 66).is_err());
        let unchanged = yc500.clone();
        assert!(matches!(
            apply_picked_effect(&mut yc500, Family::Gen2, Some(66)),
            Some(Err(LightError::EffectRefused { id: 66, .. }))
        ));
        assert_eq!(yc500, unchanged, "66 não entra no draft gen2");
    }

    #[test]
    fn a_coluna_da_grade_aplica_o_id_clicado_e_a_aba_light_tem_scroll() {
        let source = include_str!("light_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        // A coluna esquerda não pode descartar o que `effect_grid` devolveu.
        let column = source
            .split("fn light_effect_column(")
            .nth(1)
            .unwrap_or("")
            .split("/// Coluna direita")
            .next()
            .unwrap_or("");
        assert!(
            column.contains("apply_picked_effect"),
            "a coluna ainda descarta o id clicado"
        );
        assert!(
            !column.contains("let _ = self.effect_grid"),
            "o picked da grade voltou a ser descartado"
        );
        let helper = source
            .split("fn apply_picked_effect(")
            .nth(1)
            .unwrap_or("");
        assert!(
            helper.contains("LightField::Effect"),
            "o helper precisa validar pelo campo Effect"
        );
        assert!(
            helper.contains("set_field(family"),
            "o helper precisa passar pela validação do draft"
        );

        // A aba principal também rola: uma única ScrollArea para toda sub-aba.
        let show_light = source
            .split("pub(crate) fn show_light(")
            .nth(1)
            .unwrap_or("")
            .split("if let Some((ok, text)) = self.pages.light.take_notice()")
            .next()
            .unwrap_or("");
        assert!(
            show_light.contains("ScrollArea::vertical()")
                && show_light.contains(".auto_shrink([false, false])"),
            "a aba Light precisa da ScrollArea com auto_shrink([false, false])"
        );
        assert!(
            !show_light.contains("page.tab != LightTab::Light"),
            "a ScrollArea não pode ser desligada na aba principal"
        );
    }

    #[test]
    fn o_rotulo_da_celula_elide_em_no_maximo_duas_linhas_sem_estourar_a_caixa() {
        let ctx = egui::Context::default();
        let font = FontId::proportional(11.0);
        let mut narrow_rows = 0;
        let mut narrow_elided = false;
        let mut narrow_width = 0.0;
        let mut wide_rows = 0;
        let mut wide_height = 0.0;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let narrow = ctx.fonts(|f| {
                f.layout_job(effect_label_job(
                    "Traceless Snowstep",
                    font.clone(),
                    Color32::BLACK,
                    40.0,
                ))
            });
            narrow_rows = narrow.rows.len();
            narrow_elided = narrow.elided;
            narrow_width = narrow.rect.width();
            let wide = ctx.fonts(|f| {
                f.layout_job(effect_label_job(
                    "Traceless Snowstep",
                    font.clone(),
                    Color32::BLACK,
                    114.0,
                ))
            });
            wide_rows = wide.rows.len();
            wide_height = wide.rect.height();
        });
        assert!(narrow_rows <= 2, "nunca mais de duas linhas: {narrow_rows}");
        assert!(narrow_elided, "o que não cabe é elidido com …");
        assert!(narrow_width <= 40.5, "o texto respeita a largura: {narrow_width}");
        assert!(wide_rows <= 2, "nunca mais de duas linhas: {wide_rows}");
        assert!(
            wide_height <= VENDOR_CELL_HEIGHT,
            "duas linhas cabem na altura fixa: {wide_height} > {VENDOR_CELL_HEIGHT}"
        );
    }

    #[test]
    fn cada_nome_do_vendor_vira_a_identidade_do_codec() {
        let expected = [
            ("Wave", CodecEffect::Wave, 4),
            ("Ripple", CodecEffect::Ripple, 5),
            ("Starlight", CodecEffect::Starlight, 6),
            ("Stream", CodecEffect::Stream, 7),
            ("Shadow", CodecEffect::Shadow, 8),
            ("Mountain Wave", CodecEffect::MountainWave, 9),
            ("Sine Wave", CodecEffect::SineWave, 10),
            ("Color Spring", CodecEffect::ColorSpring, 11),
            ("Traceless Snowstep", CodecEffect::TracelessSnowstep, 19),
            ("Flower Wave", CodecEffect::FlowerWave, 12),
            ("Kill Two Birds", CodecEffect::KillTwoBirds, 14),
            ("Circle Wave", CodecEffect::CircleWave, 15),
            ("Colorful Cross", CodecEffect::ColorfulCross, 16),
            ("Snow Fall", CodecEffect::SnowFall, 17),
            ("Meteor", CodecEffect::Meteor, 18),
            ("Always On", CodecEffect::AlwaysOn, 1),
            ("Dynamic Breathing", CodecEffect::Breathing, 2),
            ("Spectrum Cycle", CodecEffect::SpectrumCycle, 3),
            ("Custom", CodecEffect::Custom, 13),
            ("Music Follow", CodecEffect::MusicFollow2, 22),
        ];
        assert_eq!(expected.len(), VENDOR_EFFECT_GRID.len());
        for (vendor, effect, id) in expected {
            let cell = effect_cell(Family::Gen2, vendor);
            assert_eq!(cell.effect, Some(effect), "{vendor}");
            assert_eq!(cell.id, Some(id), "{vendor}");
            assert!(cell.available(), "{vendor}");
            // As 20 identidades desta grade ficam abaixo de 66, então o id do
            // yc500 é o mesmo do gen2.
            assert_eq!(effect_cell(Family::Yc500, vendor).id, Some(id), "{vendor}");
        }
    }

    #[test]
    fn o_decimo_oitavo_botao_e_spectrum_cycle_e_nao_o_dazzling_16() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // O 18º botão (índice 17) é `LightNeon` = "Spectrum Cycle", id 3.
        // `LightDazzing` = "Colorful Cross" é outro efeito, id 16, na 13ª casa.
        for family in [Family::Gen2, Family::Yc500] {
            let grid = vendor_grid(family);
            let spectrum = &grid[17];
            assert_eq!(spectrum.vendor, "Spectrum Cycle");
            assert_eq!(spectrum.effect, Some(CodecEffect::SpectrumCycle));
            assert_eq!(spectrum.id, Some(3));
            assert_eq!(
                spectrum.effect.expect("identidade").key(),
                "LightNeon",
                "o key do vendor para o Spectrum Cycle é LightNeon"
            );
            assert_ne!(spectrum.id, Some(16), "16 é o LightDazzing");
            assert!(spectrum.label().contains("Espectro"), "{}", spectrum.label());
            assert!(!spectrum.label().contains("LightDazzing"));
            assert!(!spectrum.label().contains("id "));
            assert!(
                spectrum.hover().starts_with("Spectrum Cycle — Espectro"),
                "{}",
                spectrum.hover()
            );

            let cross = &grid[12];
            assert_eq!(cross.vendor, "Colorful Cross");
            assert_eq!(cross.id, Some(16));
            assert_eq!(cross.effect.expect("identidade").key(), "LightDazzing");
        }
    }

    #[test]
    fn nenhum_dos_vinte_botoes_cai_em_label_de_id_sem_nome() {
        for family in [Family::Gen2, Family::Yc500] {
            let grid = vendor_grid(family);
            for (index, cell) in grid.iter().enumerate() {
                assert!(
                    cell.available(),
                    "botão {} ({}) sem identidade: {:?}",
                    index + 1,
                    cell.vendor,
                    cell.disabled
                );
                let label = cell.label();
                assert!(
                    !label.contains("id "),
                    "botão {} caiu no rótulo técnico: {label}",
                    index + 1
                );
                let pt = label.split('\n').nth(1).unwrap_or_default();
                assert!(
                    !pt.is_empty() && pt != "—",
                    "botão {} sem nome PT-BR: {label}",
                    index + 1
                );
                // O tooltip mantém o id, mas depois dos nomes legíveis.
                assert!(cell.hover().contains("· id "), "{}", cell.hover());
                // O tooltip do produto não carrega id nem key do codec.
                let product = cell.product_hover();
                assert!(product.starts_with(cell.vendor), "{product}");
                assert!(!product.contains("id "), "tooltip limpo vazou id: {product}");
            }
        }
    }

    /// O contrato de rótulos do cartão único, na ordem do original: a coluna
    /// esquerda com o rótulo do fornecedor, a direita com `Cor e brilho`
    /// (distinta da aba `Light Edit`), a seção por tecla e o link de restaurar.
    #[test]
    fn a_aba_light_usa_os_rotulos_do_original() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert_eq!(light_tab_sections()[0], "Light Effect");
        assert_eq!(light_tab_sections()[1], "Cor e brilho");
        assert_eq!(light_tab_sections()[2], "Cor da tecla");
        assert_eq!(light_tab_sections()[3], "Restaurar padrão");
        // "Light Edit" é só a aba; nenhuma coluna repete esse rótulo.
        assert_eq!(LightTab::Edit.title(), "Light Edit");
        assert_ne!(light_tab_sections()[1], LightTab::Edit.title());
        assert_eq!(
            light_tab_sections()
                .iter()
                .filter(|title| **title == "Light Edit")
                .count(),
            0,
            "título duplicado entre aba e coluna"
        );
        // Nenhum título tem o par PT/EN: cada coluna é UMA string.
        for title in light_tab_sections() {
            assert!(!title.contains(" / "), "{title}");
        }
        // A nota da pasta das obras também não usa jargão de gravação.
        let source = include_str!("light_page.rs");
        assert!(!source.contains("\"pasta: {} (create-only, com hash)\""));
    }

    /// O selo AI não promete geração: o motivo diz que não há gerador.
    #[test]
    fn o_selo_ai_diz_que_nao_ha_gerador() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(light_ai_reason().contains("não tem gerador"), "{}", light_ai_reason());
        assert!(light_ai_reason().contains("AI"));
        // Restaurar continua recusando, agora com o motivo no link do rodapé.
        assert!(light_restore_refusal().contains("Nada foi enviado"));
    }

    /// O desenho do cartão segue o original: corpo charcoal e legenda clara;
    /// a cor do efeito vai para o LED, nunca para o corpo.
    #[test]
    fn o_keycap_e_charcoal_com_legenda_clara() {
        assert_eq!(LIGHT_KEYCAP_BODY, Color32::from_rgb(62, 62, 62));
        let luma = |c: Color32| 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
        assert!(luma(LIGHT_KEYCAP_LEGEND) > 200.0, "legenda clara");
        assert!(luma(LIGHT_KEYCAP_BODY) < 80.0, "corpo escuro");
    }

    /// As legendas do teclado do original: `Backspace` por extenso, setas como
    /// glifo e a spacebar sem texto.
    #[test]
    fn as_legendas_do_teclado_seguem_o_original() {
        assert_eq!(perkey_layer::legend("Backspace"), "Backspace");
        assert_eq!(perkey_layer::legend("ArrowUp"), "↑");
        assert_eq!(perkey_layer::legend("ArrowDown"), "↓");
        assert_eq!(perkey_layer::legend("ArrowLeft"), "←");
        assert_eq!(perkey_layer::legend("ArrowRight"), "→");
        assert_eq!(perkey_layer::legend("Space"), "");
        // O resto continua com o rótulo curto de sempre.
        assert_eq!(perkey_layer::legend("Escape"), "Esc");
        assert_eq!(perkey_layer::legend("Digit1"), "1");
    }

    /// Item 10: não há nome de nibble provado no bundle, então a UI limpa diz
    /// `Padrão` e a tabela continua vazia — sem inventar "Music" num índice.
    #[test]
    fn o_modo_de_reproducao_nao_inventa_nome_sem_prova() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(LIGHT_PLAYBACK_NAMES.is_empty());
        assert_eq!(playback_product_name(Family::Gen2, 0), None);
        assert_eq!(playback_option_label(Family::Gen2, 0, None, false), "Padrão");
        // Com debug, o índice e a família aparecem para diagnóstico.
        assert!(playback_option_label(Family::Gen2, 0, None, true).contains("opção 0"));
        // E o seletor limpo oferece UMA entrada, nunca "opção N".
        let options = light_playback_options(Family::Gen2, false);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].label, "Padrão");
    }

    /// O diálogo carrega a nota de prévia que saiu da barra da UI limpa.
    #[test]
    fn a_nota_de_previa_vive_no_dialogo() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let plan = LightPlan::prepare(Some(&demo_board()), &draft(), None, true).expect("plano");
        let view = confirm_view_light(&plan);
        let note = view.note.unwrap_or_default();
        assert!(note.contains("prévia"), "{note}");
        assert!(note.contains("nada é enviado"), "{note}");
    }

    #[test]
    fn efeito_indisponivel_aparece_desabilitado_com_motivo() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // Um rótulo que o i18n do vendor mostra mas que não é identidade do
        // codec: o botão continua desenhado, desabilitado, com o motivo.
        let unknown = effect_cell(Family::Gen2, "Waterfall");
        assert!(!unknown.available());
        assert_eq!(unknown.id, None);
        assert!(
            unknown
                .disabled
                .as_deref()
                .unwrap_or_default()
                .contains("não é uma identidade do codec"),
            "{:?}",
            unknown.disabled
        );
        // Id de outra família: 25 é a base do LightUserColor, que o yc500
        // manda como 66. A célula desabilita em vez de remapear o byte.
        let stale = EffectCell::resolve(
            Family::Yc500,
            "Light Effect Edit",
            Some(CodecEffect::UserColor),
            Some(25),
        );
        assert!(!stale.available());
        assert!(
            stale
                .disabled
                .as_deref()
                .unwrap_or_default()
                .contains("não existe na tabela do yc500"),
            "{:?}",
            stale.disabled
        );
        // A mesma identidade com o id certo (66) fica disponível.
        let right = effect_cell(Family::Yc500, "Light Effect Edit");
        assert!(right.available());
        assert_eq!(right.id, Some(66));
    }

    // ------------------------------------------------------------- brightness
    #[test]
    fn brilho_zero_a_quatro_vira_o_byte_do_fio() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        for level in 0..=BRIGHTNESS_LEVEL_MAX {
            let byte = brightness_byte(level).expect("nível válido");
            assert_eq!(byte, level, "no gen2/yc500 o byte do fio é o próprio nível");
            assert_eq!(brightness_level(byte), Some(level));
            assert_eq!(BRIGHTNESS_LEVELS[usize::from(level)], byte);
        }
        assert_eq!(brightness_level(5), None, "byte fora da escala não vira nível");
        assert!(matches!(
            brightness_byte(5),
            Err(LightError::FieldRange {
                field: LightField::Brightness,
                value: 5,
                max: 4
            })
        ));
        assert_eq!(brightness_name(0), "Escuro");
        assert_eq!(brightness_name(4), "Brilho");
        // O frame carrega o byte convertido pela tabela, não um valor cru.
        for level in 0..=4 {
            let mut form = draft();
            form.brightness = level;
            let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
            assert_eq!(plan.param.brightness, level);
            assert_eq!(plan.frames[0][3], level);
        }
        // Um valor fora da escala posto à força no rascunho é recusado no
        // plano, nunca truncado para 0..4.
        let mut form = draft();
        form.brightness = 7;
        assert!(matches!(
            LightPlan::prepare(Some(&demo_board()), &form, None, true),
            Err(LightError::FieldRange {
                field: LightField::Brightness,
                value: 7,
                max: 4
            })
        ));
    }

    // ------------------------------------------------------------------- cor
    #[test]
    fn shining_e_cor_personalizada_trocam_o_flag() {
        let mut form = draft();
        form.random_color = true;
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.param.flags.code(), RANDOM_COLOR_FLAG);
        assert_eq!(plan.frames[0][4] & 0x0F, 8);
        form.random_color = false;
        form.rgb = [0x12, 0x34, 0x56];
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.param.flags.code(), 7);
        assert_eq!(&plan.frames[0][5..8], &[0x12, 0x34, 0x56]);
        assert_eq!(plan.frames[0][4] & 0x0F, 7);
        // Shining é flag, não modo: o id do efeito não muda ao trocar a cor.
        form.random_color = true;
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.param.mode, form.effect);
    }

    // ------------------------------------------------------------------ abas
    #[test]
    fn as_tres_sub_abas_existem_mesmo_com_a_tela_vazia() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        use egui::{CentralPanel, RawInput};
        assert_eq!(LightTab::ALL.len(), 3);
        let titles: Vec<String> = LightTab::ALL.iter().map(|tab| tab.title()).collect();
        assert_eq!(titles, ["Light", "Light Edit", "My Works"]);

        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.tab = Tab::Light;
        app.selection = None;
        for _ in 0..2 {
            ctx.begin_pass(RawInput::default());
            CentralPanel::default().show(&ctx, |ui| app.show_light(ui));
            let _ = ctx.end_pass();
        }
        assert_eq!(app.pages.light.tab, LightTab::Light);
        // Cada aba desenha sem placa e continua selecionada; nenhuma some.
        for tab in LightTab::ALL {
            app.pages.light.tab = tab;
            ctx.begin_pass(RawInput::default());
            CentralPanel::default().show(&ctx, |ui| app.show_light(ui));
            let _ = ctx.end_pass();
            assert_eq!(app.pages.light.tab, tab, "a aba {} sumiu", tab.title());
        }
        assert!(app.confirm.is_none(), "nenhuma aba abre confirmação sozinha");

        // Com a fixture (gen2) as três abas também desenham, agora com o id de
        // fio resolvido e a grade habilitada.
        app.selection = Some(Selection::Demo);
        for tab in LightTab::ALL {
            app.pages.light.tab = tab;
            for _ in 0..2 {
                ctx.begin_pass(RawInput::default());
                CentralPanel::default().show(&ctx, |ui| app.show_light(ui));
                let _ = ctx.end_pass();
            }
            assert_eq!(app.pages.light.tab, tab, "a aba {} sumiu com placa", tab.title());
        }
        assert!(app.confirm.is_none(), "desenhar as abas não abre confirmação");
    }

    // --------------------------------------------------------- my works
    #[test]
    fn a_biblioteca_grava_aplica_renomeia_e_apaga() {
        use crate::effectlib;
        fn scratch(tag: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "epomaker-gui-light-page-works-{}-{tag}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("scratch");
            dir
        }
        let dir = scratch("cycle");
        let doc = effectlib::EffectDoc::new(
            "Onda mint",
            "teste",
            CodecEffect::Wave,
            2,
            4,
            1,
            [0x6C, 0xE7, 0xB0],
            false,
        );
        let path = doc.save(&dir).expect("grava");
        assert!(path.exists());
        let entries = effectlib::list(&dir).expect("lista");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].effect, CodecEffect::Wave);

        // Aplicar resolve a identidade para o id da família.
        let mut page = LightPage::default();
        page.apply_work(&entries[0], Some(Family::Gen2));
        assert_eq!(page.draft.effect, 4);
        assert_eq!(page.draft.brightness, 4);
        assert_eq!(page.draft.rgb, [0x6C, 0xE7, 0xB0]);
        assert_eq!(page.tab, LightTab::Light);

        let renamed = effectlib::rename(&dir, &path, "Onda nova").expect("renomeia");
        assert!(!path.exists());
        let entries = effectlib::list(&dir).expect("lista");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Onda nova");
        effectlib::delete(&renamed).expect("apaga");
        assert!(effectlib::list(&dir).expect("lista").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn power_save_locks_writes_only_from_a_reading_that_says_on() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut page = LightPage::default();
        assert!(power_save_lock(page.power_save.as_ref()).is_none());
        // A desired switch that was never written is not a board state.
        page.power_save_desired = true;
        assert!(power_save_lock(page.power_save.as_ref()).is_none());
        page.power_save = Some(PowerSaveReading {
            family: Family::Yc500,
            power_save: true,
            base: None,
            read_only: false,
            opcode: 0x86,
        });
        let reason = power_save_lock(page.power_save.as_ref()).expect("bloqueia");
        assert!(reason.contains("power save ativo"));
        assert!(reason.contains("edição fica bloqueada"));
        // The gen2 reading is read-only, so the lock never offers a write there.
        page.power_save = Some(PowerSaveReading {
            family: Family::Gen2,
            power_save: true,
            base: None,
            read_only: true,
            opcode: 0x85,
        });
        assert!(power_save_lock(page.power_save.as_ref()).is_some());
        assert!(power_save_read_only(Family::Gen2));
    }

    /// Os dois níveis são sliders 0..4 com os extremos nomeados, como no
    /// original — e o valor do slider é o byte que vai ao frame.
    #[test]
    fn brightness_and_speed_are_four_step_sliders_with_named_ends() {
        let source = include_str!("light_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(source.contains("egui::Slider::new(&mut level, 0..=BRIGHTNESS_LEVEL_MAX"));
        assert!(
            source.contains(".show_value(false)"),
            "o valor não pode ficar dentro da trilha"
        );
        assert!(!source.contains(".show_value(true)"));
        for label in [
            "\"light.slider.dark\"",
            "\"light.slider.bright\"",
            "\"light.slider.slow\"",
            "\"light.slider.fast\"",
        ] {
            assert!(source.contains(label), "falta o extremo {label}");
        }
        // O extremo é só a palavra: nada de repetir o título ("Brilho/4").
        for stale in ["Escuro/0", "Brilho/4", "Lento/0", "Rápido/4"] {
            assert!(!source.contains(stale), "extremo antigo {stale} continua");
        }
        let mut form = draft();
        form.set_field(Family::Gen2, LightField::Speed, 3).expect("0..=4");
        let plan = LightPlan::prepare(Some(&demo_board()), &form, None, true).expect("plano");
        assert_eq!(plan.param.speed.host(), 3, "velocidade 3 no fio é 3 no host");
    }

    #[test]
    fn effect_preview_is_a_deterministic_strip_scaled_by_brightness() {
        let a = effect_preview_strip(4, [0xFF, 0x00, 0x00], false, 2, 4, 0.30, 16);
        let b = effect_preview_strip(4, [0xFF, 0x00, 0x00], false, 2, 4, 0.30, 16);
        assert_eq!(a, b, "mesma entrada, mesma amostra");
        assert_eq!(a.len(), 16);

        let dark = effect_preview_strip(4, [0xFF, 0x00, 0x00], false, 2, 0, 0.30, 8);
        assert!(dark.iter().all(|rgb| *rgb == [0, 0, 0]), "brilho 0 é preto");

        // The hue wheel walks across the strip only for random colour.
        let rainbow = effect_preview_strip(4, [0xFF, 0xFF, 0xFF], true, 4, 4, 0.50, 12);
        assert_ne!(rainbow.first(), rainbow.last());
        let fixed = effect_preview_strip(1, [0x20, 0x40, 0x80], false, 2, 4, 0.90, 8);
        assert!(fixed.iter().all(|rgb| *rgb == fixed[0]), "modo estático é plano");
    }

    #[test]
    fn effect_preview_names_itself_and_states_the_key_map_limit() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let label = effect_preview_label(4, 2, 4);
        assert!(label.contains("wave"));
        assert!(label.contains("velocidade 2/4"));
        assert!(label.contains("brilho 4/4"));
        let note = effect_preview_note();
        assert!(note.contains("mapa tecla→LED"));
        assert!(note.contains("não é desenhada"));
        // The sample never pretends to be a per-key animation.
        assert!(note.contains("amostra"));
    }

    #[test]
    fn the_effect_cycle_keys_come_from_the_codec_table() {
        let keys = effect_cycle_keys().expect("a tabela publica as duas direções");
        assert_eq!(keys[0].direction, EffectDirection::Next);
        assert_eq!(keys[0].name, "Effect Inc");
        assert_eq!(keys[0].bytes, [0x0D, 0x01, 0x01, 0x00]);
        assert_eq!(keys[1].direction, EffectDirection::Previous);
        assert_eq!(keys[1].name, "Effect Dec");
        assert_eq!(keys[1].bytes, [0x0D, 0x01, 0x02, 0x00]);
        // Os bytes vêm da tabela do codec, não de um literal desta tela.
        for key in keys {
            let from_table = royuan_codec::keycodes::lookup(key.name).expect("entrada");
            assert_eq!(from_table.bytes, key.bytes);
            assert!(key.wire().starts_with("0D 01"), "{}", key.wire());
            assert!(key.describe().contains("não escreve keymap"));
        }
        assert_eq!(EffectDirection::Next.label(), "próximo efeito");
        assert_ne!(
            EffectDirection::Next.label(),
            EffectDirection::Previous.label()
        );
    }

    #[test]
    fn atmosphere_has_no_peer_among_the_26_and_the_note_says_why() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert!(
            atmosphere_effect().is_none(),
            "nenhuma das 26 identidades do codec é atmosfera"
        );
        let note = atmosphere_note();
        assert!(note.contains("texto de marketing"));
        assert!(note.contains("26"));
        assert!(note.contains("não inventa"));

        // Evidence: the sentence is a marketing card, not an Effect key.
        let all: Vec<&str> = CodecEffect::ALL.iter().map(|effect| effect.key()).collect();
        assert_eq!(all.len(), 26);
        assert!(!all.iter().any(|key| key.to_ascii_lowercase().contains("atmos")));
    }

    #[test]
    fn the_preview_uses_the_model_geometry_when_one_exists() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let layout = preview_layout(0).expect("tabela extraída");
        let note = preview_geometry_note(Some(layout));
        assert!(note.contains(&layout.model));
        assert!(note.contains(&layout.keys.len().to_string()));

        let missing = preview_geometry_note(preview_layout(usize::MAX));
        assert!(missing.contains("grade fixa do HE65 V2"));
        assert!(missing.contains("nota"));
    }

    /// Every key of this batch's fragments resolves in all three locales,
    /// asked straight from the backend with an explicit locale (no global
    /// locale mutation, so parallel tests keep their pt-BR).
    #[test]
    fn light_keys_resolve_in_all_three_locales() {
        const LIGHT_KEYS: &[&str] = &[
            "light.brightness_name.dark",
            "light.brightness_name.low",
            "light.brightness_name.medium",
            "light.brightness_name.high",
            "light.brightness_name.bright",
            "light.brightness_name.out_of_scale",
            "effect.name.off",
            "effect.name.always_on",
            "effect.name.breathing",
            "effect.name.spectrum_cycle",
            "effect.name.wave",
            "effect.name.ripple",
            "effect.name.starlight",
            "effect.name.stream",
            "effect.name.shadow",
            "effect.name.mountain_wave",
            "effect.name.sine_wave",
            "effect.name.color_spring",
            "effect.name.flower_wave",
            "effect.name.custom",
            "effect.name.kill_two_birds",
            "effect.name.circle_wave",
            "effect.name.colorful_cross",
            "effect.name.snow_fall",
            "effect.name.meteor",
            "effect.name.traceless_snowstep",
            "effect.name.music_follow_3",
            "effect.name.light_shadow",
            "effect.name.music_follow_2",
            "effect.name.train",
            "effect.name.endless",
            "effect.name.user_color",
            "light.preview.label",
            "light.preview.unknown_mode",
            "light.preview.note",
            "light.preview.geometry_model",
            "light.preview.geometry_none",
            "light.atmosphere.mapped",
            "light.atmosphere.none",
            "light.section.effect_grid",
            "light.section.color_brightness",
            "light.section.key_color",
            "light.section.restore_default",
            "light.ai.disabled_note",
            "light.ai.reason",
            "light.ai.hover",
            "light.restore.refusal",
            "light.layer.hw_warning",
            "light.layer.echo_reason",
            "light.layer.unavailable_firmware",
            "light.layer.state_unread",
            "light.layer.state_read",
            "light.layer.state_unavailable_session",
            "light.layer.line_unread",
            "light.layer.line_read",
            "light.layer.line_state_reason",
            "light.layer.refusal_unread",
            "light.layer.refusal_echo",
            "light.layer.refusal_failed",
            "light.layer.paint_notice_echo",
            "light.layer.paint_notice_other",
            "light.cell.no_wire_id",
            "light.cell.id_not_in_table",
            "light.cell.not_codec_identity",
            "light.cell.unavailable_board",
            "light.tab.light",
            "light.tab.edit",
            "light.tab.works",
            "light.tab.hint_light",
            "light.tab.hint_edit",
            "light.tab.hint_works",
            "light.playback.default",
            "light.playback.label",
            "light.playback.refused",
            "light.field.effect",
            "light.field.speed",
            "light.field.brightness",
            "light.field.option",
            "light.error.family_unsupported",
            "light.error.field_range",
            "light.error.codec_refused",
            "light.error.effect_refused",
            "light.error.sled_refused",
            "light.error.sled_id_refused",
            "light.error.sled_brightness_range",
            "light.error.power_save_read_only",
            "light.error.power_save_base_missing",
            "light.error.no_engine_path",
            "light.error.no_read_path",
            "light.error.key_selection_empty",
            "light.error.key_count_range",
            "light.plan.mode_out_of_table",
            "light.plan.describe",
            "light.confirm.simulate",
            "light.confirm.send_frame",
            "light.confirm.send_pages",
            "light.confirm.dry_frame_note",
            "light.row.board",
            "light.row.keys",
            "light.row.layer",
            "light.row.pages",
            "light.row.effect",
            "light.row.speed",
            "light.row.brightness",
            "light.row.colour",
            "light.row.flags",
            "light.row.before",
            "light.row.family",
            "light.row.wire_id",
            "light.row.dazzle",
            "light.row.power_save",
            "light.row.preserved_bits",
            "light.confirm.layer_title",
            "light.confirm.layer_bytes",
            "light.confirm.pages_of",
            "light.confirm.layer_frame_caption",
            "light.confirm.layer_hint",
            "light.confirm.layer_warning",
            "light.confirm.dry_pages_note",
            "light.confirm.dry_pages_simulate_note",
            "light.colour.palette_hover",
            "light.sled.describe",
            "light.sled.dazzle",
            "light.sled.fixed_colour",
            "light.verdict.simulated",
            "light.verdict.verified",
            "light.verdict.unverified",
            "light.verdict.mismatch",
            "light.verdict.verified_triple",
            "light.verdict.unverified_second_read",
            "light.layer_reading.describe",
            "light.power_save.describe",
            "light.state.on",
            "light.state.off",
            "light.state.yes",
            "light.state.no",
            "light.power_save.enable",
            "light.power_save.disable",
            "light.power_save.lock",
            "light.board.none_selected_hint",
            "light.board.family_unsupported_clean",
            "light.key.selected_hint",
            "light.key.led_hover",
            "light.key.own_colour_suffix",
            "light.colour.label",
            "light.colour.menu",
            "light.colour.shining",
            "light.colour.custom",
            "light.slider.brightness",
            "light.slider.speed",
            "light.slider.dark",
            "light.slider.bright",
            "light.slider.slow",
            "light.slider.fast",
            "light.key_editor.read_board",
            "light.key_editor.read_needs_board",
            "light.key_editor.confirm_key_colour",
            "light.key_editor.confirm_hint",
            "light.key_editor.selected_line",
            "light.key_editor.clear",
            "light.key_editor.apply",
            "light.key_editor.applied",
            "light.key_editor.led_out_of_table",
            "light.key_editor.click_hint",
            "light.last_send",
            "light.outcome.line",
            "light.footer.need_royuan_board",
            "light.footer.opens_dialog",
            "light.footer.preview_dry",
            "light.footer.preview_live",
            "light.edit.effect_card_title",
            "light.edit.effect_card_subtitle",
            "light.edit.effect_selected",
            "light.edit.mode_not_in_family",
            "light.edit.mode_not_in_grid",
            "light.edit.advanced_title",
            "light.edit.option_field",
            "light.edit.shining_switch_clean",
            "light.edit.no_board_clean",
            "light.edit.key_section_subtitle",
            "light.sled.title",
            "light.sled.speed_label",
            "light.sled.brightness_label",
            "light.sled.step_speed_down",
            "light.sled.step_speed_up",
            "light.sled.step_colour_down",
            "light.sled.step_colour_up",
            "light.sled.step_option_down",
            "light.sled.step_option_up",
            "light.sled.dazzle_switch",
            "light.sled.read",
            "light.sled.plan_button",
            "light.sled.reading_line",
            "light.power_save",
            "light.power_save.read_state",
            "light.power_save.state_line",
            "light.power_save.read_only_suffix",
            "light.power_save.readonly_checkbox",
            "light.power_save.gen2_lock_extra",
            "light.power_save.exit_button",
            "light.power_save.read_before_write",
            "light.power_save.read_first",
            "light.power_save.plan_button",
            "light.power_save.no_board",
            "light.works.name_label",
            "light.works.name_hint",
            "light.works.note_label",
            "light.works.note_hint",
            "light.works.save_new",
            "light.works.refresh",
            "light.works.folder",
            "light.works.empty",
            "light.works.entry_line",
            "light.works.mode_shining",
            "light.works.mode_custom_colour",
            "light.works.apply",
            "light.works.rename",
            "light.works.delete",
            "light.works.apply_needs_board",
            "light.works.new_name",
            "light.works.renamed",
            "light.works.delete_confirm",
            "light.works.delete_forever",
            "light.works.deleted",
            "light.works.save_no_board",
            "light.works.save_no_name",
            "light.works.saved",
            "light.works.apply_no_board",
            "light.works.apply_not_in_family",
            "light.works.applied",
            "light.exec.read_done",
            "light.exec.demo_layer_read",
            "light.exec.reading_layer",
            "light.exec.demo_sled_read",
            "light.exec.reading_sled",
            "light.exec.demo_power_save_read",
            "light.exec.reading_power_save",
            "light.exec.plan_light_mounted",
            "light.exec.no_route_unexpected",
            "light.exec.plan_layer_mounted",
            "light.exec.sending_layer",
            "light.exec.plan_sled_mounted",
            "light.exec.sending_sled",
            "light.exec.sending_light",
            "light.exec.plan_power_save_mounted",
            "light.exec.sending_power_save",
            "light.confirm.light_title",
            "light.confirm.brightness_level_line",
            "light.confirm.before_mode_line",
            "light.confirm.before_unread",
            "light.confirm.light_frame_caption",
            "light.confirm.light_hint",
            "light.confirm.light_warning",
            "light.confirm.light_note_dry",
            "light.confirm.light_note_live",
            "light.confirm.sled_title",
            "light.confirm.no_wire_id",
            "light.confirm.sled_frame_caption",
            "light.confirm.sled_hint",
            "light.confirm.sled_warning",
            "light.confirm.simulate_frame_note",
            "light.confirm.power_save_title",
            "light.confirm.preserved_bits_line",
            "light.confirm.power_save_frame_caption",
            "light.confirm.power_save_hint",
            "light.confirm.power_save_warning",
            "light.grid.no_board_reason",
            "light.effect.out_of_family",
            "light.effect.out_of_table",
            "effect.error.no_home",
            "effect.error.create_dir",
            "effect.error.already_exists",
            "effect.error.write_failed",
            "effect.error.field_missing_or_not_number",
            "effect.error.above_255",
            "effect.error.above_max",
            "effect.error.rgb_not_list",
            "effect.error.rgb_channels",
            "effect.error.read_failed",
            "effect.error.not_work_json",
            "effect.error.root_not_object",
            "effect.error.schema_mismatch",
            "effect.error.hash_missing",
            "effect.error.hash_mismatch",
            "effect.error.effect_missing",
            "effect.error.effect_unknown",
            "effect.error.list_failed",
            "effect.error.empty_name",
            "effect.error.rename_failed",
            "effect.error.old_file_left",
            "effect.error.delete_failed",
            "effect.identity.with_id",
            "effect.identity.without_id",
            "effect.default_name",
        ];
        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in LIGHT_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                // The compile-time fallback (pt-BR) would mask a key missing
                // from any locale, so parity also asks the backend directly.
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty() || value.as_ref() == *key || direct.map_or(true, str::is_empty) {
                    missing.push(format!("{}:{key}", locale.as_str()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote light sem tradução em todos os locales: {missing:?}"
        );
    }

}
