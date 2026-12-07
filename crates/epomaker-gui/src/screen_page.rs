//! The Screen screen: image, animation and the simple commands.

#[allow(unused_imports)]
use crate::prelude::*;
use rust_i18n::t;

/// What the file field last decoded, plus the texture the tab paints.
pub(crate) struct ScreenPreview {
    /// The path these pixels were decoded from; the plan refuses to use them
    /// after the text field changed.
    pub(crate) path: String,
    pub(crate) loaded: LoadedImage,
    pub(crate) texture: Option<egui::TextureHandle>,
}


/// The "Imagem na tela" card state.
pub(crate) struct ScreenImageForm {
    pub(crate) path: String,
    pub(crate) format: PixelFormat,
    pub(crate) preview: Option<ScreenPreview>,
    pub(crate) error: Option<String>,
    /// Why the preview itself failed, when it did: the card prints its own
    /// "prévia falhou" line with this reason instead of leaving the operator
    /// with a generic send error.
    pub(crate) preview_error: Option<String>,
}


impl Default for ScreenImageForm {
    fn default() -> Self {
        Self {
            path: String::new(),
            format: PixelFormat::Rgb565,
            preview: None,
            error: None,
            preview_error: None,
        }
    }
}


/// The "Animação" card state: the directory listing in natural order and the
/// geometry the first frame established.
pub(crate) struct ScreenAnimationForm {
    pub(crate) dir: String,
    pub(crate) delay_ms: u8,
    pub(crate) format: PixelFormat,
    pub(crate) files: Vec<PathBuf>,
    /// Quadros vindos de um único `.gif` (ou de um BMP/PNG): o arquivo carrega
    /// todos os quadros e o atraso de cada um, então não há lista de arquivos.
    pub(crate) gif: Option<GifFrames>,
    pub(crate) geometry: Option<(u32, u32)>,
    pub(crate) error: Option<String>,
    /// Prévia animada: tocando ou parada, desde quando, e a textura do quadro.
    pub(crate) playing: bool,
    pub(crate) started: Option<f64>,
    /// Muda quando o conjunto é recarregado, para invalidar a textura.
    pub(crate) preview_generation: u64,
    pub(crate) preview_texture: Option<(u64, egui::TextureHandle)>,
}

/// Os quadros já decodificados de um arquivo de animação.
#[derive(Clone)]
pub(crate) struct GifFrames {
    pub(crate) path: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// RGB de cada quadro, com o atraso em ms já preso a `1..=255`.
    pub(crate) frames: Vec<(Vec<u8>, u8)>,
}


impl Default for ScreenAnimationForm {
    fn default() -> Self {
        Self {
            dir: String::new(),
            delay_ms: 50,
            format: PixelFormat::Rgb565,
            files: Vec::new(),
            gif: None,
            geometry: None,
            error: None,
            playing: false,
            started: None,
            preview_generation: 0,
            preview_texture: None,
        }
    }
}

impl ScreenAnimationForm {
    /// A new set invalidates the preview texture and stops the player.
    pub(crate) fn reset_preview(&mut self) {
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.preview_texture = None;
        self.playing = false;
        self.started = None;
    }
}


/// The "Comandos simples" card state.
///
/// Both read-backed fields start **sem leitura**: `None` means "não lido da
/// placa", never the vendor default dressed as board state. A value the
/// operator picks by hand is a draft and the card says so.
pub(crate) struct ScreenSimpleForm {
    pub(crate) language: Option<ScreenLanguage>,
    pub(crate) brightness: Option<u8>,
    pub(crate) effect: u8,
    /// `true` when the value came from the panel's reply (`0xA7`/`0xAE`), not
    /// from the operator's hand.
    pub(crate) language_read: bool,
    pub(crate) brightness_read: bool,
    /// Last read attempt, so the card can show the real reason it failed.
    pub(crate) read_error: Option<String>,
}


impl Default for ScreenSimpleForm {
    fn default() -> Self {
        Self {
            language: None,
            brightness: None,
            effect: 0,
            language_read: false,
            brightness_read: false,
            read_error: None,
        }
    }
}


pub(crate) struct ScreenForm {
    pub(crate) image: ScreenImageForm,
    pub(crate) animation: ScreenAnimationForm,
    pub(crate) simple: ScreenSimpleForm,
    /// Camada 1..=panel.layers que a imagem e a animação gravam (o plano leva
    /// esse número; o fio só ganha o byte na prova do frame de atualização).
    pub(crate) layer: u8,
    /// Acima do teto publicado: enviar só os primeiros N quadros.
    pub(crate) truncate: bool,
}

impl Default for ScreenForm {
    fn default() -> Self {
        Self {
            image: ScreenImageForm::default(),
            animation: ScreenAnimationForm::default(),
            simple: ScreenSimpleForm::default(),
            layer: 1,
            truncate: false,
        }
    }
}

impl ScreenForm {
    /// A camada presa ao painel: trocar de placa reduz o valor ao publicado.
    pub(crate) fn clamp_layer(&mut self, layers: u8) {
        self.layer = self.layer.clamp(1, layers.max(1));
    }
}



/// How many pages the dialog samples (first + last, no overlap).
pub(crate) fn sample_count(plan: &ScreenPlan) -> usize {
    plan.first.len() + plan.last.len()
}

/// Label of the frame-rate toggle. The rate starts hidden, like the vendor's
/// "Hide frame rate"; the toggle only changes what this section shows.
pub fn rate_toggle_label(visible: bool) -> String {
    if visible {
        t!("screen.rate.hide").into_owned()
    } else {
        t!("screen.rate.show").into_owned()
    }
}

/// The line shown while the rate is hidden: it says the value exists and how
/// to reveal it, without guessing a number the operator did not ask for.
pub fn rate_hidden_line() -> String {
    t!("screen.rate.hidden_line").into_owned()
}

/// The derived rate for one delay byte. The byte is `1..=255` ms; the value is
/// computed, never stored as a second field.
pub fn rate_line(delay_ms: u8) -> String {
    let fps = crate::screen::fps_from_delay(delay_ms);
    t!(
        "screen.rate.line",
        delay_ms = delay_ms,
        fps = format!("{fps:.1}")
    )
    .into_owned()
}

/// The name the time synchronisation control carries inside the send section.
pub const SYNC_SECTION_NAME: &str = "Sincronização de hora · frame 0x28";

/// Caption under the in-section preview of the frame being sent.
pub fn frame_preview_caption(index: usize, total: usize) -> String {
    t!(
        "screen.preview.frame_caption",
        index = index + 1,
        total = total
    )
    .into_owned()
}

/// A "prévia falhou" line, with the real reason the decoder returned.
///
/// A send error and a preview error are different events: the first means the
/// board refused a frame, the second means nothing could be drawn. Reusing the
/// send wording for a decode failure makes the operator look for a write that
/// never happened, so the card prints its own line.
pub fn preview_failed_line(reason: &str) -> String {
    t!("screen.preview.failed", reason = reason).into_owned()
}

/// A contagem regressiva da tela não tem comando neste mapa.
///
/// O único rastro é o texto do próprio fornecedor — "Screen Countdown" /
/// "*Can set any screen countdown" (`app_v4/dist/js/5789724e.js`, o chunk de
/// locale EN) — e nenhum dos opcodes de tela que o `sonix-codec` transporta
/// (`0x22`, `0x25`, `0x27`, `0x28`, `0x29`, `0x2B`, `0x2E`, `0xAC`, `0xAD`)
/// carrega um alvo de contagem. É função de firmware/chave do fornecedor, não
/// frame de tela: a aba declara a ausência em vez de inventar um byte.
/// The declaration the card prints; a function so the test pins the wording.
pub fn countdown_declaration() -> String {
    t!("screen.countdown.declaration").into_owned()
}

/// Os widgets de sistema e clima não têm superfície nesta aba.
///
/// O fornecedor manda `SET_OLEDOPTION` (`0x22`) com disco, memória, CPU e
/// temperatura (`re/analysis/js/c1ce4de03.js:315-327`) e `SET_OLEDWEATHER`
/// (`0x2A`, valor 42 em `re/vendor/index-DO6YhL7.js`) com temperatura, código
/// de clima e unidade. O codec tem o frame `0x22` (leitura de sistema), mas a
/// aba não tem os números do host para montá-lo sem inventar, e o `0x2A` não
/// existe no codec. As duas ausências ficam declaradas, como a contagem
/// regressiva — nenhum byte é inventado.
/// The widget declaration the card prints; the opcodes only with the gate on.
pub fn widget_declaration(debug: bool) -> String {
    if debug {
        t!("screen.widget.declaration_debug").into_owned()
    } else {
        t!("screen.widget.declaration").into_owned()
    }
}

/// How the "não lido" fields read: absence of a board answer, never a default.
pub fn unread_value() -> String {
    t!("screen.simple.unread").into_owned()
}

/// The amber line under a field the operator filled by hand: it is a draft,
/// not a value the panel reported.
pub fn draft_value_note() -> String {
    t!("screen.simple.draft_note").into_owned()
}

/// The line above the two read-backed fields.
pub fn read_hint() -> String {
    t!("screen.simple.read_hint").into_owned()
}

/// Quadro da prévia animada para um instante do ciclo: soma os atrasos de cada
/// quadro até passar do instante pedido. Zero quadros devolve 0; atraso 0 conta
/// como estático (um quadro).
pub fn preview_frame_at(delays: &[u8], elapsed_ms: f64) -> usize {
    if delays.is_empty() {
        return 0;
    }
    let total: f64 = delays.iter().map(|delay| f64::from(*delay)).sum();
    if total <= 0.0 {
        return 0;
    }
    let mut at = elapsed_ms.rem_euclid(total);
    for (index, delay) in delays.iter().enumerate() {
        let span = f64::from(*delay);
        if at < span {
            return index;
        }
        at -= span;
    }
    delays.len() - 1
}

/// The model line of the "Tela do dispositivo" card.
///
/// With the gate off the card names the product: "EPOMAKER HE65 V2 — captura
/// real" reads "HE65 V2". With it on the catalogue string comes back whole.
pub(crate) fn card_model_line(model: &str, debug: bool) -> String {
    if debug {
        model.to_string()
    } else {
        crate::app::display_board_name(model, false)
    }
}

/// Why this board has no screen, in product language.
///
/// With the gate on the measured catalogue sentence is drawn verbatim (USB
/// pair, vendor class flag and all); with it off the answer names no API and
/// no pair — the operator only needs to know the model publishes no panel.
pub(crate) fn no_screen_reason(catalogue: Option<&str>, debug: bool) -> String {
    if debug {
        return catalogue
            .map(|text| text.to_string())
            .unwrap_or_else(|| t!("screen.no_screen.reason_silent").into_owned());
    }
    t!("screen.no_screen.reason").into_owned()
}

/// The paragraph under the reason: the product half is always drawn, the
/// protocol tail (vendor panel flag, the CLI-only screen sync) only with the
/// gate on.
pub(crate) fn no_screen_paragraph(debug: bool) -> String {
    let mut text = t!("screen.no_screen.paragraph").into_owned();
    if debug {
        text.push_str(&t!("screen.no_screen.paragraph_debug_tail"));
    }
    text
}

/// Onde a imagem carregada fica no canvas livre da tela: tamanho em pixels do
/// painel e deslocamento do canto superior esquerdo.
///
/// É rascunho de pré-visualização, não frame: o plano continua sendo o encoder
/// de imagem que já existe. A roda muda o tamanho mantendo a proporção; um
/// arrasto muda a posição. O deslocamento é preso para pelo menos um pixel da
/// imagem continuar dentro do painel — arrastar não pode escondê-la de vez.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagePlacement {
    panel: (u16, u16),
    source: (u32, u32),
    size: (u32, u32),
    offset: (i32, i32),
    /// Rotação em passos de 90° (0, 90, 180, 270), aplicada antes do encoder.
    rotation: u16,
    flip_h: bool,
    flip_v: bool,
    /// Corte no sistema da FONTE: `(x, y, w, h)`; `None` = imagem inteira.
    crop: Option<(u32, u32, u32, u32)>,
}

/// Smallest side the size editor accepts, in panel pixels.
pub const IMAGE_MIN_SIDE: u32 = 8;
/// How far past the panel the free canvas lets the image grow (3×).
pub const IMAGE_MAX_FACTOR: f32 = 3.0;

impl ImagePlacement {
    /// Aspect-fit the source into the panel and centre it.
    pub fn fit(panel: (u16, u16), source: (u32, u32)) -> Self {
        let panel_w = f32::from(panel.0.max(1));
        let panel_h = f32::from(panel.1.max(1));
        let source_w = source.0.max(1) as f32;
        let source_h = source.1.max(1) as f32;
        let scale = (panel_w / source_w).min(panel_h / source_h);
        let width = (source_w * scale).round().max(1.0) as u32;
        let height = (source_h * scale).round().max(1.0) as u32;
        let width = width.min(panel.0 as u32).max(1);
        let height = height.min(panel.1 as u32).max(1);
        let mut placement = Self {
            panel,
            source,
            size: (width, height),
            offset: (
                (i32::from(panel.0) - width as i32) / 2,
                (i32::from(panel.1) - height as i32) / 2,
            ),
            rotation: 0,
            flip_h: false,
            flip_v: false,
            crop: None,
        };
        placement.clamp();
        placement
    }

    pub fn panel(&self) -> (u16, u16) {
        self.panel
    }

    pub fn source(&self) -> (u32, u32) {
        self.source
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn offset(&self) -> (i32, i32) {
        self.offset
    }

    /// Whether this placement still belongs to the panel/source on screen.
    pub fn matches(&self, panel: (u16, u16), source: (u32, u32)) -> bool {
        self.panel == panel && self.source == source
    }

    /// Set width and height explicitly (the size editor), keeping the centre
    /// where it was so a resize does not jump the picture to a corner.
    pub fn set_size(&mut self, width: u32, height: u32) -> bool {
        let max_w = (f32::from(self.panel.0) * IMAGE_MAX_FACTOR).round() as u32;
        let max_h = (f32::from(self.panel.1) * IMAGE_MAX_FACTOR).round() as u32;
        let width = width.clamp(IMAGE_MIN_SIDE, max_w.max(IMAGE_MIN_SIDE));
        let height = height.clamp(IMAGE_MIN_SIDE, max_h.max(IMAGE_MIN_SIDE));
        if (width, height) == self.size {
            return false;
        }
        let centre = (
            self.offset.0 + self.size.0 as i32 / 2,
            self.offset.1 + self.size.1 as i32 / 2,
        );
        self.size = (width, height);
        self.offset = (
            centre.0 - width as i32 / 2,
            centre.1 - height as i32 / 2,
        );
        self.clamp();
        true
    }

    /// One wheel notch: ±10 % on both axes, aspect kept. Positive zooms in.
    pub fn wheel(&mut self, delta: f32) -> bool {
        if delta.abs() <= 0.5 {
            return false;
        }
        let factor = if delta > 0.0 { 1.1 } else { 1.0 / 1.1 };
        let width = ((self.size.0 as f32 * factor).round() as u32).max(IMAGE_MIN_SIDE);
        let height = ((self.size.1 as f32 * factor).round() as u32).max(IMAGE_MIN_SIDE);
        self.set_size(width, height)
    }

    /// Move the top-left corner by a drag delta, clamped to the panel.
    pub fn drag(&mut self, dx: f32, dy: f32) -> bool {
        if dx == 0.0 && dy == 0.0 {
            return false;
        }
        self.offset.0 += dx.round() as i32;
        self.offset.1 += dy.round() as i32;
        self.clamp();
        true
    }

    /// Keep at least one pixel of the image inside the panel.
    fn clamp(&mut self) {
        let panel_w = i32::from(self.panel.0);
        let panel_h = i32::from(self.panel.1);
        self.offset.0 = self
            .offset
            .0
            .clamp(-(self.size.0 as i32 - 1), panel_w - 1);
        self.offset.1 = self
            .offset
            .1
            .clamp(-(self.size.1 as i32 - 1), panel_h - 1);
    }

    /// Rotation in 90° steps.
    pub fn rotation(&self) -> u16 {
        self.rotation
    }

    pub fn flip_h(&self) -> bool {
        self.flip_h
    }

    pub fn flip_v(&self) -> bool {
        self.flip_v
    }

    pub fn crop(&self) -> Option<(u32, u32, u32, u32)> {
        self.crop
    }

    /// One clockwise quarter turn: the box swaps sides so the picture does not
    /// come out stretched.
    pub fn rotate_cw(&mut self) {
        self.rotation = (self.rotation + 90) % 360;
        self.size = (self.size.1, self.size.0);
        self.clamp();
    }

    pub fn mirror_horizontal(&mut self) {
        self.flip_h = !self.flip_h;
    }

    pub fn mirror_vertical(&mut self) {
        self.flip_v = !self.flip_v;
    }

    /// Crop in source pixels, clamped to the image; a zero side clears it.
    pub fn set_crop(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let (source_w, source_h) = self.source;
        if width == 0 || height == 0 {
            self.crop = None;
            return;
        }
        let x = x.min(source_w.saturating_sub(1));
        let y = y.min(source_h.saturating_sub(1));
        let width = width.min(source_w - x).max(1);
        let height = height.min(source_h - y).max(1);
        self.crop = Some((x, y, width, height));
    }

    pub fn clear_crop(&mut self) {
        self.crop = None;
    }

    /// The source after crop → rotation → mirror, plus its dimensions. This is
    /// the draft the encoder sees; nothing here touches the wire.
    fn transformed(&self, rgb: &[u8]) -> (Vec<u8>, u32, u32) {
        let (source_w, source_h) = (self.source.0.max(1), self.source.1.max(1));
        let (cx, cy, cw, ch) = self.crop.unwrap_or((0, 0, source_w, source_h));
        let cw = cw.min(source_w - cx.min(source_w.saturating_sub(1))).max(1);
        let ch = ch.min(source_h - cy.min(source_h.saturating_sub(1))).max(1);
        let mut cropped = vec![0u8; cw as usize * ch as usize * 3];
        for y in 0..ch {
            let from_row = ((cy + y) as usize * source_w as usize + cx as usize) * 3;
            let to_row = y as usize * cw as usize * 3;
            let take = cw as usize * 3;
            if from_row + take <= rgb.len() {
                cropped[to_row..to_row + take].copy_from_slice(&rgb[from_row..from_row + take]);
            }
        }
        let (mut width, mut height) = (cw, ch);
        let mut buffer = cropped;
        if self.rotation % 180 != 0 {
            let mut rotated = vec![0u8; buffer.len()];
            for y in 0..ch {
                for x in 0..cw {
                    // 90° clockwise: (x, y) → (ch - 1 - y, x)
                    let to_x = ch - 1 - y;
                    let to_y = x;
                    let from = ((y * cw + x) * 3) as usize;
                    let to = ((to_y * ch + to_x) * 3) as usize;
                    rotated[to..to + 3].copy_from_slice(&buffer[from..from + 3]);
                }
            }
            buffer = rotated;
            std::mem::swap(&mut width, &mut height);
        }
        if self.rotation == 180 {
            let mut rotated = vec![0u8; buffer.len()];
            for y in 0..ch {
                for x in 0..cw {
                    let to_x = cw - 1 - x;
                    let to_y = ch - 1 - y;
                    let from = ((y * cw + x) * 3) as usize;
                    let to = ((to_y * cw + to_x) * 3) as usize;
                    rotated[to..to + 3].copy_from_slice(&buffer[from..from + 3]);
                }
            }
            buffer = rotated;
        }
        if self.flip_h || self.flip_v {
            let mut flipped = vec![0u8; buffer.len()];
            for y in 0..height {
                for x in 0..width {
                    let to_x = if self.flip_h { width - 1 - x } else { x };
                    let to_y = if self.flip_v { height - 1 - y } else { y };
                    let from = ((y * width + x) * 3) as usize;
                    let to = ((to_y * width + to_x) * 3) as usize;
                    flipped[to..to + 3].copy_from_slice(&buffer[from..from + 3]);
                }
            }
            buffer = flipped;
        }
        (buffer, width, height)
    }

    /// Render the transformed source into a full panel-sized RGB buffer, black
    /// where the image is not.
    pub fn render(&self, rgb: &[u8]) -> Vec<u8> {
        let panel_w = usize::from(self.panel.0.max(1));
        let panel_h = usize::from(self.panel.1.max(1));
        let mut out = vec![0u8; panel_w * panel_h * 3];
        let (source, source_w, source_h) = self.transformed(rgb);
        if source_w == 0 || source_h == 0 {
            return out;
        }
        for y in 0..self.size.1 {
            let py = self.offset.1 + y as i32;
            if py < 0 || py >= panel_h as i32 {
                continue;
            }
            let sy = (u64::from(y) * u64::from(source_h) / u64::from(self.size.1.max(1))) as usize;
            for x in 0..self.size.0 {
                let px = self.offset.0 + x as i32;
                if px < 0 || px >= panel_w as i32 {
                    continue;
                }
                let sx =
                    (u64::from(x) * u64::from(source_w) / u64::from(self.size.0.max(1))) as usize;
                let from = (sy * source_w as usize + sx) * 3;
                let to = (py as usize * panel_w + px as usize) * 3;
                if from + 3 <= source.len() {
                    out[to..to + 3].copy_from_slice(&source[from..from + 3]);
                }
            }
        }
        out
    }

    /// One line for the card: size, origin and the transform in force.
    pub fn summary(&self) -> String {
        let mut parts = vec![t!(
            "screen.placement.on_screen",
            width = self.size.0,
            height = self.size.1,
            x = self.offset.0,
            y = self.offset.1
        )
        .into_owned()];
        if self.rotation != 0 {
            parts.push(
                t!(
                    "screen.placement.rotated",
                    degrees = self.rotation
                )
                .into_owned(),
            );
        }
        match (self.flip_h, self.flip_v) {
            (true, true) => parts.push(t!("screen.placement.mirrored_hv").into_owned()),
            (true, false) => parts.push(t!("screen.placement.mirrored_h").into_owned()),
            (false, true) => parts.push(t!("screen.placement.mirrored_v").into_owned()),
            (false, false) => {}
        }
        if let Some((x, y, w, h)) = self.crop {
            parts.push(
                t!(
                    "screen.placement.crop",
                    w = w,
                    h = h,
                    x = x,
                    y = y
                )
                .into_owned(),
            );
        }
        parts.join(" · ")
    }
}


pub(crate) struct ScreenPage {
    pub(crate) screen_form: ScreenForm,
    pub(crate) screen_outcome: Option<ScreenOutcome>,
    /// Nome do conjunto no editor (vai para a obra salva e para o plano).
    pub(crate) art_name: String,
    /// Descrição livre do conjunto.
    pub(crate) art_description: String,
    /// Pincel ou borracha no traço livre.
    pub(crate) tool: crate::perkey::Tool,
    /// Obras encontradas na pasta da biblioteca.
    pub(crate) works: Vec<crate::artlib::ArtEntry>,
    /// Pasta da biblioteca resolvida; `None` quando nem HOME existe.
    pub(crate) works_dir: Option<PathBuf>,
    pub(crate) works_error: Option<String>,
    /// Caminho da última obra gravada nesta sessão.
    pub(crate) last_saved: Option<String>,
    /// Editor por tecla: quadros pintados na grade medida.
    pub(crate) perkey: crate::perkey::PerKeyArt,
    /// Tecla selecionada na grade do editor (slot do keymap).
    pub(crate) perkey_selected: Option<u8>,
    /// Cor com que o traço livre pinta.
    pub(crate) perkey_color: crate::widgets::canvas::Hs,
    /// Traço livre em andamento (o mesmo widget do keymap).
    pub(crate) perkey_ink: crate::widgets::canvas::Freehand,
    /// Começo da prévia animada, em segundos do `egui`; `None` = parada.
    pub(crate) perkey_start: Option<f64>,
    /// Quadro mostrado agora, já resolvido pelo atraso de cada um.
    pub(crate) perkey_preview: usize,
    /// Textura do quadro em prévia, com a impressão digital do conteúdo que a
    /// gerou (pintar invalida, não só trocar de quadro).
    pub(crate) perkey_texture: Option<(u64, egui::TextureHandle)>,
    pub(crate) perkey_format: PixelFormat,
    pub(crate) perkey_error: Option<String>,
    /// Caminho digitado para importar um quadro (PNG/BMP/GIF) na prancheta.
    pub(crate) perkey_import: String,
    /// Resultado da última importação: `(ok, linha)` para o cartão.
    pub(crate) perkey_note: Option<(bool, String)>,
    /// A taxa de quadros fica oculta por padrão, como no app do fornecedor;
    /// o botão "Mostrar taxa" revela o valor derivado do atraso.
    pub(crate) show_frame_rate: bool,
    /// Textura da prévia do quadro atual na seção de envio, com a impressão
    /// digital (quadro + arte) que a gerou.
    pub(crate) rate_preview_texture: Option<(u64, egui::TextureHandle)>,
    // ------------------------------------------------ prancheta de pixels
    /// Prancheta da TELA (pixels na resolução do modelo), separada da grade
    /// de LEDs acima. `None` enquanto a placa não publica resolução.
    pub(crate) canvas: Option<crate::screen_canvas::ScreenCanvas>,
    /// Resolução com que o canvas foi criado; trocar de placa recria.
    pub(crate) canvas_panel: Option<(u16, u16)>,
    pub(crate) canvas_name: String,
    pub(crate) canvas_description: String,
    pub(crate) canvas_tool: crate::screen_canvas::Tool,
    pub(crate) canvas_color: crate::widgets::canvas::Hs,
    pub(crate) canvas_format: PixelFormat,
    /// Obras da prancheta encontradas na pasta própria.
    pub(crate) canvas_works: Vec<crate::screen_artlib::ScreenArtEntry>,
    pub(crate) canvas_works_dir: Option<PathBuf>,
    /// Miniatura já carregada por obra, com o hash que a gerou.
    pub(crate) canvas_thumbnails:
        std::collections::HashMap<PathBuf, (u64, egui::TextureHandle)>,
    pub(crate) canvas_error: Option<String>,
    pub(crate) canvas_note: Option<(bool, String)>,
    pub(crate) canvas_import: String,
    /// Taxa e contagem na prévia, cada uma ligável.
    pub(crate) canvas_preview_info: crate::screen_canvas::PreviewInfo,
    /// Camada que o plano da prancheta envia (静态图层 / 动态图层).
    pub(crate) canvas_layer: crate::screen_canvas::CanvasLayer,
    /// Começo da prévia animada, em segundos do `egui`.
    pub(crate) canvas_start: Option<f64>,
    /// Textura do quadro em edição e da prévia animada.
    pub(crate) canvas_texture: Option<(u64, egui::TextureHandle)>,
    pub(crate) canvas_preview_texture: Option<(u64, egui::TextureHandle)>,
    /// Último pixel do arrasto, para a linha não deixar buraco.
    pub(crate) canvas_drag_from: Option<(u32, u32)>,
    /// Zoom e deslocamento da prancheta, os mesmos cinco degraus do editor por
    /// tecla (`Zoom`/`Pan`). Só mudam a vista; nenhum pixel da arte muda.
    pub(crate) canvas_zoom: crate::widgets::canvas::Zoom,
    pub(crate) canvas_pan: crate::widgets::canvas::Pan,
    /// Onde a imagem carregada está no canvas livre (rascunho de prévia).
    pub(crate) image_placement: Option<ImagePlacement>,
    /// Caminho do PNG exportado e se a sobrescrita já foi confirmada.
    pub(crate) canvas_export_path: String,
    pub(crate) canvas_export_armed: bool,
    /// "Limpar todos" armado espera o segundo gesto.
    pub(crate) canvas_clear: crate::screen_canvas::ClearAllGuard,
    /// "Apagar todos os quadros" é gesto próprio, com guarda próprio.
    pub(crate) canvas_delete_all: crate::screen_canvas::DeleteAllGuard,
    /// Quantos quadros o "gerar animação" pede; o teto real é da prancheta.
    pub(crate) canvas_auto_count: usize,
    /// Renomeação pendente: caminho e texto editável.
    pub(crate) canvas_rename: Option<(PathBuf, String)>,
    /// Exclusão pendente, com confirmação.
    pub(crate) canvas_delete: Option<PathBuf>,
    /// Desfazer/refazer do editor (rascunho): quadros pintados e prancheta.
    /// Um passo por gesto, com teto — a arte nunca cresce sem limite.
    pub(crate) history: crate::widgets::canvas::History<crate::screen_page::ScreenEdit>,
    /// Estado do último quadro sem mudança, o "antes" do próximo gesto.
    pub(crate) stable: Option<crate::screen_page::ScreenEdit>,
    /// Impressão digital do estado estável, para detectar a mudança barato.
    pub(crate) stable_fingerprint: Option<(u64, Option<u64>)>,
    /// Um gesto já gravou seu "antes"; mudanças seguintes não duplicam o passo.
    pub(crate) gesture_open: bool,
    /// O quadro anterior mudou a arte: o próximo quadro igual fecha o gesto e
    /// é o único que precisa tirar um retrato.
    pub(crate) changed_last_frame: bool,
}

/// The draft state an undo step restores: the painted frames and, when the
/// board publishes a panel, the screen canvas too. No plan, no write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScreenEdit {
    pub(crate) perkey: crate::perkey::ArtSnapshot,
    pub(crate) canvas: Option<crate::screen_canvas::CanvasSnapshot>,
}

impl Default for ScreenPage {
    fn default() -> Self {
        let works_dir = crate::artlib::art_dir().ok();
        let works = works_dir
            .as_deref()
            .and_then(|dir| crate::artlib::list(dir).ok())
            .unwrap_or_default();
        let mut page = Self {
            screen_form: ScreenForm::default(),
            screen_outcome: None,
            art_name: String::new(),
            art_description: String::new(),
            tool: crate::perkey::Tool::Brush,
            works,
            works_dir,
            works_error: None,
            last_saved: None,
            perkey: crate::perkey::PerKeyArt::new(),
            perkey_selected: None,
            perkey_color: crate::widgets::canvas::Hs::from_rgb([0x6C, 0xE7, 0xB0]),
            perkey_ink: crate::widgets::canvas::Freehand::default(),
            perkey_start: None,
            perkey_preview: 0,
            perkey_texture: None,
            perkey_format: PixelFormat::Rgb565,
            perkey_error: None,
            perkey_import: String::new(),
            perkey_note: None,
            show_frame_rate: false,
            rate_preview_texture: None,
            canvas: None,
            canvas_panel: None,
            canvas_name: String::new(),
            canvas_description: String::new(),
            canvas_tool: crate::screen_canvas::Tool::Brush,
            canvas_color: crate::widgets::canvas::Hs::from_rgb([0xF2, 0x4D, 0x4D]),
            canvas_format: PixelFormat::Rgb565,
            canvas_works: {
                let dir = crate::screen_artlib::screen_art_dir().ok();
                dir.as_deref()
                    .and_then(|dir| crate::screen_artlib::list(dir).ok())
                    .unwrap_or_default()
            },
            canvas_works_dir: crate::screen_artlib::screen_art_dir().ok(),
            canvas_thumbnails: std::collections::HashMap::new(),
            canvas_error: None,
            canvas_note: None,
            canvas_import: String::new(),
            canvas_layer: crate::screen_canvas::CanvasLayer::Dynamic,
            canvas_preview_info: crate::screen_canvas::PreviewInfo::default(),
            canvas_delete_all: crate::screen_canvas::DeleteAllGuard::new(),
            canvas_start: None,
            canvas_texture: None,
            canvas_preview_texture: None,
            canvas_drag_from: None,
            canvas_zoom: crate::widgets::canvas::Zoom::default(),
            canvas_pan: crate::widgets::canvas::Pan::default(),
            image_placement: None,
            canvas_export_path: String::new(),
            canvas_export_armed: false,
            canvas_clear: crate::screen_canvas::ClearAllGuard::new(),
            canvas_auto_count: 2,
            canvas_rename: None,
            canvas_delete: None,
            history: crate::widgets::canvas::History::new(8),
            stable: None,
            stable_fingerprint: None,
            gesture_open: false,
            changed_last_frame: false,
        };
        page.stable = Some(page.edit_state());
        page.stable_fingerprint = Some(page.fingerprint());
        page
    }
}

impl ScreenPage {
    /// Snapshot of the draft the editor owns.
    pub(crate) fn edit_state(&self) -> ScreenEdit {
        ScreenEdit {
            perkey: self.perkey.snapshot(),
            canvas: self.canvas.as_ref().map(|canvas| canvas.snapshot()),
        }
    }

    /// Cheap identity of the draft: the two fingerprints the editors already
    /// compute, used to notice a change without comparing every pixel.
    pub(crate) fn fingerprint(&self) -> (u64, Option<u64>) {
        (
            self.perkey.fingerprint(),
            self.canvas.as_ref().map(|canvas| canvas.fingerprint()),
        )
    }

    /// True while the draft differs from the last quiet state. The exit dialog
    /// uses it so closing the window never silently drops painted frames or
    /// canvas pixels.
    pub(crate) fn has_unsaved_draft(&self) -> bool {
        self.stable
            .as_ref()
            .map(|stable| stable != &self.edit_state())
            .unwrap_or(false)
    }

    /// Notice an edit at the end of a frame and record the state before it,
    /// once per gesture. Nothing is snapshotted while the draft is unchanged.
    pub(crate) fn track_edit(&mut self) {
        let fingerprint = self.fingerprint();
        if self.stable_fingerprint == Some(fingerprint) {
            // Quiet frame: the gesture (if any) is over. Only a frame that
            // follows a change needs a snapshot; a plain hover does not.
            self.gesture_open = false;
            if self.changed_last_frame {
                self.stable = Some(self.edit_state());
                self.changed_last_frame = false;
            }
            return;
        }
        if !self.gesture_open {
            let before = self.stable.take().unwrap_or_else(|| self.edit_state());
            self.history.record(before);
            self.gesture_open = true;
        }
        // Keep the pre-change snapshot while the gesture runs: `stable` is only
        // replaced on the first quiet frame after it.
        self.stable_fingerprint = Some(fingerprint);
        self.changed_last_frame = true;
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Put a snapshot back into the draft, never onto the board.
    fn restore_edit_state(&mut self, state: &ScreenEdit) {
        if self.perkey.restore(&state.perkey).is_ok() {
            self.perkey_error = None;
        }
        if let (Some(canvas), Some(snapshot)) = (self.canvas.as_mut(), state.canvas.as_ref()) {
            let _ = canvas.restore(snapshot);
            self.canvas_error = None;
        }
        // The restored state is the new stable point; the restore itself must
        // not become another undo step.
        self.gesture_open = false;
        self.stable = Some(self.edit_state());
        self.stable_fingerprint = Some(self.fingerprint());
        self.changed_last_frame = false;
        self.perkey_preview = 0;
    }

    /// Ctrl+Z of the screen editor: painted frames and the canvas, nothing sent.
    pub(crate) fn undo_screen(&mut self) -> Option<String> {
        let current = self.edit_state();
        let previous = self.history.undo(current)?;
        self.restore_edit_state(&previous);
        Some(
            t!(
                "screen.history.undone",
                frames = self.perkey.len(),
                width = self.canvas.as_ref().map(|canvas| canvas.width()).unwrap_or(0),
                height = self.canvas.as_ref().map(|canvas| canvas.height()).unwrap_or(0)
            )
            .into_owned(),
        )
    }

    /// Ctrl+Y of the screen editor.
    pub(crate) fn redo_screen(&mut self) -> Option<String> {
        let current = self.edit_state();
        let next = self.history.redo(current)?;
        self.restore_edit_state(&next);
        Some(
            t!(
                "screen.history.redone",
                frames = self.perkey.len(),
                width = self.canvas.as_ref().map(|canvas| canvas.width()).unwrap_or(0),
                height = self.canvas.as_ref().map(|canvas| canvas.height()).unwrap_or(0)
            )
            .into_owned(),
        )
    }
}

impl GuiApp {
    /// The panel the resolved board declares, if the catalogue publishes a
    /// geometry this GUI can address.
    pub(crate) fn screen_panel(&self) -> Option<ScreenPanel> {
        let board = self.board()?;
        let screen = board.screen.as_ref()?;
        match (screen.width, screen.height) {
            (Some(width), Some(height)) => {
                screen::panel_for(u32::from(width), u32::from(height)).ok()
            }
            _ => None,
        }
    }

    /// Preview of the frame the send section is about: the loaded image when
    /// one exists, otherwise the selected painted frame rendered at the
    /// board's panel geometry. It only reads the draft — no frame is built and
    /// no transport is opened.
    pub(crate) fn draw_rate_frame_preview(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        panel: Option<ScreenPanel>,
    ) {
        let p = theme.palette;
        let image_texture = self
            .pages
            .screen
            .screen_form
            .image
            .preview
            .as_ref()
            .and_then(|preview| preview.texture.clone());
        if let Some(texture) = image_texture {
            let size = texture.size_vec2();
            let scale = (96.0 / size.y).min(1.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                        .fit_to_exact_size(size * scale)
                        .corner_radius(theme.radius.sm()),
                );
                ui.label(
                    RichText::new(t!("screen.preview.loaded_image").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            });
            return;
        }
        let Some(panel) = panel else {
            ui.label(
                RichText::new(t!("screen.preview.no_panel").into_owned())
                .size(theme.type_scale.small)
                .color(p.warn),
            );
            return;
        };
        let index = self.pages.screen.perkey.selected();
        let total = self.pages.screen.perkey.len();
        let fingerprint = self.pages.screen.perkey.fingerprint()
            ^ (index as u64).rotate_left(32);
        if self
            .pages
            .screen
            .rate_preview_texture
            .as_ref()
            .map(|(cached, _)| *cached)
            != Some(fingerprint)
        {
            if let Some(rgb) = self.pages.screen.perkey.render(index, panel) {
                let image = egui::ColorImage::from_rgb(
                    [usize::from(panel.width), usize::from(panel.height)],
                    &rgb,
                );
                let texture = ui.ctx().load_texture(
                    format!("rate-preview-{fingerprint:016x}"),
                    image,
                    egui::TextureOptions::NEAREST,
                );
                self.pages.screen.rate_preview_texture = Some((fingerprint, texture));
            }
        }
        if let Some((_, texture)) = &self.pages.screen.rate_preview_texture {
            let size = texture.size_vec2();
            let scale = (96.0 / size.y).min(1.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                        .fit_to_exact_size(size * scale)
                        .corner_radius(theme.radius.sm()),
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(if crate::debug::enabled() {
                            frame_preview_caption(index, total)
                        } else {
                            t!(
                                "screen.preview.frame_caption_short",
                                index = index + 1,
                                total = total
                            )
                            .into_owned()
                        })
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(t!("screen.preview.draft_note_debug").into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    }
                });
            });
        }
    }

    /// Screenshot/startup path: decode inline so the deterministic flags can
    /// open the confirmation dialog without waiting for a worker.
    pub(crate) fn decode_screen_image_now(&mut self) {
        let form = &mut self.pages.screen.screen_form.image;
        form.preview = None;
        form.error = None;
        form.preview_error = None;
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some(t!("screen.image.choose_file_error").into_owned());
            form.preview_error = Some(t!("screen.image.no_path_chosen").into_owned());
            return;
        }
        match screen::load_image(std::path::Path::new(&path)) {
            Ok(loaded) => {
                form.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                })
            }
            Err(error) => {
                form.preview_error = Some(error.clone());
                form.error = Some(error);
            }
        }
    }
    /// Screenshot/startup path for the animation dialog: plan inline.
    pub(crate) fn plan_screen_animation_now(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        let form = &self.pages.screen.screen_form.animation;
        if let Some(gif) = form.gif.clone() {
            if screen::panel_for(gif.width, gif.height).is_err() {
                return;
            }
            if let Ok(plan) = screen::plan_for_frames(
                board.vendor_id,
                board.product_id,
                &board.model,
                gif.width,
                gif.height,
                &gif.frames,
                form.format,
                gif.path.clone(),
                self.dry_run || self.is_demo(),
            ) {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            return;
        }
        if form.files.is_empty() {
            return;
        }
        let format = form.format;
        let delay_ms = form.delay_ms;
        let dir = form.dir.trim().to_string();
        if let Ok((plan, files)) = screen::plan_for_animation(
            board.vendor_id,
            board.product_id,
            &board.model,
            std::path::Path::new(&dir),
            format,
            delay_ms,
            self.dry_run || self.is_demo(),
        ) {
            self.pages.screen.screen_form.animation.files = files;
            self.confirm = Some(Confirmed::new(
                ConfirmAction::Screen(plan.clone()),
                confirm_view_screen(&plan),
            ));
        }
    }
    /// Decode the path in the image field on a worker and keep the pixels for
    /// the preview. The heavy decode never runs on the UI thread.
    pub(crate) fn reload_screen_image(&mut self) {
        let form = &mut self.pages.screen.screen_form.image;
        form.preview = None;
        form.error = None;
        form.preview_error = None;
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some(t!("screen.image.choose_file_error").into_owned());
            form.preview_error = Some(t!("screen.image.no_path_chosen").into_owned());
            return;
        }
        if self.job.is_some() {
            form.error = Some(t!("screen.image.wait_job_decode").into_owned());
            form.preview_error = Some(t!("screen.image.job_busy").into_owned());
            return;
        }
        let (tx, rx) = channel();
        let file = PathBuf::from(path.clone());
        std::thread::spawn(move || {
            let result = screen::load_image(&file);
            let _ = tx.send(Msg::ScreenLoaded(result.map(|loaded| (path, loaded))));
        });
        if let Err(error) = self.start(t!("screen.image.decoding_status").into_owned(), rx) {
            self.note(false, error);
        }
    }
    /// List the animation directory in natural order and check that every
    /// frame shares the first frame's published geometry.
    pub(crate) fn reload_screen_animation(&mut self) {
        let form = &mut self.pages.screen.screen_form.animation;
        form.files.clear();
        form.gif = None;
        form.geometry = None;
        form.error = None;
        let dir = form.dir.trim().to_string();
        if dir.is_empty() {
            form.error = Some(t!("screen.animation.choose_dir_error").into_owned());
            return;
        }
        // Um arquivo é uma animação inteira quando é GIF (todos os quadros e o
        // atraso de cada um vêm do arquivo); os demais formatos rendem um
        // quadro só. Um diretório continua sendo a lista numerada.
        if std::path::Path::new(&dir).is_file() {
            self.load_animation_file(&dir);
            return;
        }
        let files = match screen::animation_files(std::path::Path::new(&dir)) {
            Ok(files) => files,
            Err(error) => {
                form.error = Some(error);
                return;
            }
        };
        let mut geometry: Option<(u32, u32)> = None;
        for path in &files {
            let dimensions = match screen::image_dimensions(path) {
                Ok(dimensions) => dimensions,
                Err(error) => {
                    form.error = Some(error);
                    return;
                }
            };
            if let Err(error) = screen::panel_for(dimensions.0, dimensions.1) {
                form.error = Some(format!("{}: {error}", path.display()));
                return;
            }
            match geometry {
                None => geometry = Some(dimensions),
                Some(first) if first != dimensions => {
                    form.error = Some(
                        t!(
                            "screen.animation.geometry_mismatch",
                            path = path.display().to_string(),
                            width = dimensions.0,
                            height = dimensions.1,
                            first_width = first.0,
                            first_height = first.1
                        )
                        .into_owned(),
                    );
                    return;
                }
                Some(_) => {}
            }
        }
        form.files = files;
        form.geometry = geometry;
        form.preview_generation = form.preview_generation.wrapping_add(1);
        form.preview_texture = None;
        form.playing = false;
        form.started = None;
    }
    /// Carrega um arquivo de animação: GIF rende todos os quadros com o
    /// atraso do arquivo; PNG/JPEG/BMP rendem um quadro de 100 ms para que o
    /// mesmo botão de envio funcione.
    pub(crate) fn load_animation_file(&mut self, path: &str) {
        let form = &mut self.pages.screen.screen_form.animation;
        form.error = None;
        // Uma recusa não pode deixar os quadros do arquivo anterior em tela:
        // o que está listado tem de ser o que o caminho atual rende.
        form.gif = None;
        form.geometry = None;
        form.files.clear();
        let result = if screen::is_gif(std::path::Path::new(path)) {
            screen::decode_gif_frames(std::path::Path::new(path))
        } else {
            screen::load_image(std::path::Path::new(path)).map(|loaded| {
                (
                    loaded.width,
                    loaded.height,
                    vec![(loaded.rgb, 100u8)],
                )
            })
        };
        match result {
            Ok((width, height, frames)) => {
                if let Err(error) = screen::panel_for(width, height) {
                    form.error = Some(format!("{path}: {error}"));
                    return;
                }
                form.geometry = Some((width, height));
                form.reset_preview();
                form.gif = Some(GifFrames {
                    path: path.to_string(),
                    width,
                    height,
                    frames,
                });
            }
            Err(error) => form.error = Some(error),
        }
    }

    /// Build the preview texture once; egui keeps it between frames.
    pub(crate) fn ensure_screen_texture(&mut self, ctx: &egui::Context) {
        let Some(preview) = self.pages.screen.screen_form.image.preview.as_mut() else {
            return;
        };
        if preview.texture.is_some() {
            return;
        }
        let [width, height] = [
            preview.loaded.width as usize,
            preview.loaded.height as usize,
        ];
        let image = egui::ColorImage::from_rgb([width, height], &preview.loaded.rgb);
        preview.texture = Some(ctx.load_texture(
            format!("tela-preview-{width}x{height}"),
            image,
            egui::TextureOptions::LINEAR,
        ));
    }
    /// Nothing is sent here: the plan carries the encoded pages, and
    /// [`Self::execute_screen_plan`] is only reached from the dialog.
    pub(crate) fn open_confirm_for_screen_image(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| t!("screen.no_screen.for_board").into_owned()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, t!("screen.gate.screen_behind_advanced").into_owned());
            return;
        }
        if self.pages.screen.screen_form.layer > 1 {
            self.note(
                false,
                screen::layer_wire_note_localized(crate::debug::enabled()),
            );
            return;
        }
        let Some(preview) = self.pages.screen.screen_form.image.preview.as_ref() else {
            self.note(false, t!("screen.image.load_file_first").into_owned());
            return;
        };
        if preview.path != self.pages.screen.screen_form.image.path.trim() {
            self.note(false, t!("screen.image.path_changed").into_owned());
            return;
        }
        let loaded = preview.loaded.clone();
        let format = self.pages.screen.screen_form.image.format;
        let origin = self.pages.screen.screen_form.image.path.trim().to_string();
        // O rascunho de tamanho/posição é o que vai: a imagem é desenhada no
        // canvas do painel (vizinho mais próximo) e o plano usa os pixels do
        // painel. Sem painel publicado, o plano continua exigindo que a imagem
        // já tenha a geometria da tela.
        let (width, height, pixels, origin) = match self.screen_panel() {
            Some(panel) => {
                let dimensions = (panel.width, panel.height);
                let placement = self
                    .pages
                    .screen
                    .image_placement
                    .filter(|placement| placement.matches(dimensions, (loaded.width, loaded.height)))
                    .unwrap_or_else(|| {
                        ImagePlacement::fit(dimensions, (loaded.width, loaded.height))
                    });
                let rendered = placement.render(&loaded.rgb);
                let origin = t!(
                    "screen.image.positioned_origin",
                    origin = origin,
                    width = placement.size().0,
                    height = placement.size().1,
                    x = placement.offset().0,
                    y = placement.offset().1
                )
                .into_owned();
                (u32::from(panel.width), u32::from(panel.height), rendered, origin)
            }
            None => {
                if u32::from(loaded.width) == 0 || u32::from(loaded.height) == 0 {
                    self.note(false, t!("screen.image.no_dimensions").into_owned());
                    return;
                }
                (
                    loaded.width,
                    loaded.height,
                    loaded.rgb.clone(),
                    origin,
                )
            }
        };
        match screen::plan_for_pixels_on_layer(
            board.vendor_id,
            board.product_id,
            &board.model,
            width,
            height,
            &pixels,
            format,
            self.pages.screen.screen_form.layer,
            origin,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            Err(error) => self.note(false, error),
        }
    }
    pub(crate) fn open_confirm_for_screen_animation(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| t!("screen.no_screen.for_board").into_owned()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, t!("screen.gate.screen_behind_advanced").into_owned());
            return;
        }
        if self.pages.screen.screen_form.layer > 1 {
            self.note(
                false,
                screen::layer_wire_note_localized(crate::debug::enabled()),
            );
            return;
        }
        let form = &self.pages.screen.screen_form.animation;
        if form.files.is_empty() && form.gif.is_none() {
            self.note(false, t!("screen.animation.list_first").into_owned());
            return;
        }
        if let Some(gif) = form.gif.clone() {
            if let Some(declared) = self.screen_panel() {
                if u32::from(declared.width) != gif.width
                    || u32::from(declared.height) != gif.height
                {
                    self.note(
                        false,
                        t!(
                            "screen.animation.board_vs_file",
                            board_width = declared.width,
                            board_height = declared.height,
                            file_width = gif.width,
                            file_height = gif.height
                        )
                        .into_owned(),
                    );
                    return;
                }
            }
            let format = form.format;
            let layer = self.pages.screen.screen_form.layer;
            let cap = self.screen_panel().map(|panel| usize::from(panel.max_frames));
            let frames = match cap {
                Some(cap) if self.pages.screen.screen_form.truncate && gif.frames.len() > cap => {
                    gif.frames[..cap].to_vec()
                }
                _ => gif.frames.clone(),
            };
            match screen::plan_for_frames_on_layer(
                board.vendor_id,
                board.product_id,
                &board.model,
                gif.width,
                gif.height,
                &frames,
                format,
                layer,
                gif.path.clone(),
                self.dry_run || self.is_demo(),
            ) {
                Ok(plan) => {
                    self.confirm = Some(Confirmed::new(
                        ConfirmAction::Screen(plan.clone()),
                        confirm_view_screen(&plan),
                    ));
                }
                Err(error) => self.note(false, error),
            }
            return;
        }
        if let (Some(declared), Some((width, height))) = (self.screen_panel(), form.geometry) {
            if u32::from(declared.width) != width || u32::from(declared.height) != height {
                self.note(
                    false,
                    t!(
                        "screen.animation.board_vs_frames",
                        board_width = declared.width,
                        board_height = declared.height,
                        width = width,
                        height = height
                    )
                    .into_owned(),
                );
                return;
            }
        }
        let format = form.format;
        let delay_ms = form.delay_ms;
        let dir = form.dir.trim().to_string();
        let layer = self.pages.screen.screen_form.layer;
        let limit = if self.pages.screen.screen_form.truncate {
            self.screen_panel().map(|panel| usize::from(panel.max_frames))
        } else {
            None
        };
        if self.job.is_some() {
            self.note(false, t!("screen.animation.wait_job_plan").into_owned());
            return;
        }
        // Decoding and encoding every frame is seconds of work: it runs on a
        // worker that reports progress and accepts the Cancelar button.
        let token = CancelToken::new();
        let (tx, rx) = channel();
        let progress_tx = tx.clone();
        let repaint = self.ctx.clone();
        let progress = move |done: usize, total: usize| {
            let _ = progress_tx.send(Msg::ScreenProgress { done, total });
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
        };
        let worker_token = token.clone();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let model = board.model.clone();
        let dry_run = self.dry_run || self.is_demo();
        std::thread::spawn(move || {
            let control = Control {
                cancel: Some(&worker_token),
                progress: Some(&progress),
            };
            let result = screen::plan_for_animation_with_on_layer(
                vid,
                pid,
                &model,
                std::path::Path::new(&dir),
                format,
                delay_ms,
                layer,
                limit,
                dry_run,
                control,
            )
            .map_err(|error| error.into_message());
            let _ = tx.send(Msg::ScreenPlanned(result));
        });
        if let Err(error) =
            self.start_cancellable(
                t!("screen.animation.planning_status").into_owned(),
                rx,
                Some(token),
            )
        {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_simple(&mut self, command: SimpleCommand) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| t!("screen.no_screen.for_board").into_owned()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, t!("screen.gate.screen_behind_advanced").into_owned());
            return;
        }
        let panel = self.screen_panel().unwrap_or(ScreenPanel::KEYBOARD_320X172);
        match screen::plan_for_simple(
            board.vendor_id,
            board.product_id,
            &board.model,
            panel,
            PixelFormat::Rgb565,
            command,
            self.dry_run || self.is_demo(),
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            Err(error) => self.note(false, error),
        }
    }
    /// "Ler da tela": asks the panel for language (`0xA7`) and brightness
    /// (`0xAE`), one request each, and stores only what the board answered.
    /// A failed read leaves the field "não lido" and shows the reason.
    pub(crate) fn read_simple_from_screen(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if self.is_demo() {
            self.note(false, t!("screen.simple.demo_read_note").into_owned());
            return;
        }
        if self.job.is_some() {
            self.note(false, t!("screen.simple.wait_job_read").into_owned());
            return;
        }
        let mut errors = Vec::new();
        match screen::read_screen_language(board.vendor_id, board.product_id) {
            Ok(language) => {
                let simple = &mut self.pages.screen.screen_form.simple;
                simple.language = Some(language);
                simple.language_read = true;
            }
            Err(error) => {
                errors.push(t!("screen.simple.language_error", error = error).into_owned())
            }
        }
        match screen::read_screen_brightness(board.vendor_id, board.product_id) {
            Ok(brightness) => {
                let simple = &mut self.pages.screen.screen_form.simple;
                simple.brightness = Some(brightness);
                simple.brightness_read = true;
            }
            Err(error) => {
                errors.push(t!("screen.simple.brightness_error", error = error).into_owned())
            }
        }
        let simple = &mut self.pages.screen.screen_form.simple;
        if errors.is_empty() {
            simple.read_error = None;
        } else {
            simple.read_error = Some(errors.join(" · "));
        }
    }

    pub(crate) fn execute_screen_plan(&mut self, plan: ScreenPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Screen,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Screen, &refusal);
            return;
        }
        if plan.dry_run {
            let gap = if plan.total_pages > 1 {
                plan.page_gap_ms
            } else {
                0
            };
            match screen::run_plan_with(&plan, gap, Control::none()) {
                Ok(outcome) => {
                    self.pages.screen.screen_outcome = Some(outcome);
                    self.publish(crate::notice::Notice::simulated(
                        crate::notice::Domain::Screen,
                        0,
                        t!(
                            "screen.send.sheet_mounted",
                            pages = plan.total_pages
                        )
                        .into_owned(),
                    ));
                }
                Err(error) => self.publish(crate::notice::Notice::refused(
                    crate::notice::Domain::Screen,
                    crate::notice::NoticeCode::InvalidValue,
                    error,
                )),
            }
            return;
        }
        let token = CancelToken::new();
        let (tx, rx) = channel();
        let progress_tx = tx.clone();
        let repaint = self.ctx.clone();
        let progress = move |done: usize, total: usize| {
            let _ = progress_tx.send(Msg::ScreenProgress { done, total });
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
        };
        let worker_token = token.clone();
        let for_thread = plan.clone();
        let gap = if for_thread.total_pages > 1 {
            for_thread.page_gap_ms
        } else {
            0
        };
        std::thread::spawn(move || {
            let control = Control {
                cancel: Some(&worker_token),
                progress: Some(&progress),
            };
            let _ = tx.send(Msg::ScreenSent(screen::run_plan_with(
                &for_thread,
                gap,
                control,
            )));
        });
        if let Err(error) = self.start_cancellable(
            t!(
                "screen.send.sending_status",
                pages = plan.total_pages,
                gap = plan.page_gap_ms
            )
            .into_owned(),
            rx,
            Some(token),
        ) {
            self.note(false, error);
        }
    }
    /// Tela: real content, in three cards, behind the "avançado" switch. A
    /// board whose catalogue row has no panel gets the measured reason and no
    /// button at all.
    pub(crate) fn screen_tab(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let Some(board) = self.board() else {
            widgets::card(
                ui,
                &theme,
                &t!("screen.tab.title").into_owned(),
                Some(&t!("screen.common.no_board").into_owned()),
                |ui| {
                    ui.label(
                        RichText::new(t!("screen.tab.select_board_note").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            return;
        };

        // The undo pair of the screen editor, on top of both cards: a stroke or
        // a frame operation is one step, and the step never leaves the draft.
        let mut undo = false;
        let mut redo = false;
        ui.horizontal(|ui| {
            undo = ui
                .add_enabled(
                    self.pages.screen.can_undo(),
                    egui::Button::new(t!("screen.undo.button").into_owned()).small(),
                )
                .on_hover_text(t!("screen.undo.hover").into_owned())
                .clicked();
            redo = ui
                .add_enabled(
                    self.pages.screen.can_redo(),
                    egui::Button::new(t!("screen.redo.button").into_owned()).small(),
                )
                .clicked();
            ui.label(
                RichText::new(t!("screen.history.stack_note").into_owned())
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
            );
        });
        if undo {
            if let Some(text) = self.pages.screen.undo_screen() {
                self.note(true, text);
            }
        }
        if redo {
            if let Some(text) = self.pages.screen.redo_screen() {
                self.note(true, text);
            }
        }
        ui.add_space(theme.spacing.sm);

        if board.screen.is_none() {
            let debug = crate::debug::enabled();
            widgets::card(
                ui,
                &theme,
                &t!("screen.tab.title").into_owned(),
                Some(&t!("screen.no_screen.measured_subtitle").into_owned()),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(widgets::strong(
                            &theme,
                            &card_model_line(&board.model, debug),
                            theme.type_scale.body,
                        ));
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("screen.no_screen.pill").into_owned(),
                            PillTone::Danger,
                        );
                    });
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(no_screen_reason(board.screen_reason.as_deref(), debug))
                            .size(theme.type_scale.small)
                            .color(p.warn),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(no_screen_paragraph(debug))
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                },
            );
            return;
        }

        let screen_info = board.screen.clone().expect("verificado acima");
        let geometry = board.screen_geometry_localized().unwrap_or_else(|| "—".to_string());
        // Device identity, confidence and the header layout are diagnostics:
        // the clean tab opens on the functional image/animation cards.
        if crate::debug::enabled() {
            widgets::card(
                ui,
                &theme,
                &t!("screen.tab.title").into_owned(),
                Some(&format!("{} · {geometry}", board.model)),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{:04x}:{:04x}",
                                board.vendor_id, board.product_id
                            ))
                            .monospace()
                            .size(theme.type_scale.mono)
                            .color(p.text_muted),
                        );
                        widgets::pill(
                            ui,
                            &theme,
                            &t!("screen.unverified_warning").into_owned(),
                            PillTone::Danger,
                        );
                    });
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.debug.confidence_line",
                                confidence = confidence_label(screen_info.confidence),
                                source = screen_info.source.clone()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(t!("screen.debug.app_path_note").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            ui.add_space(theme.spacing.sm);
            widgets::card(
                ui,
                &theme,
                &t!("screen.countdown.title").into_owned(),
                Some(&t!("screen.countdown.subtitle").into_owned()),
                |ui| {
                    ui.label(
                        RichText::new(countdown_declaration())
                            .size(theme.type_scale.small)
                            .color(p.warn),
                    );
                },
            );
            ui.add_space(theme.spacing.xl);
        }

        if !self.advanced {
            let mut enable_advanced = false;
            let mut open_keyboard = false;
            widgets::card(
                ui,
                &theme,
                &t!("screen.gate.title").into_owned(),
                Some(&t!("screen.gate.subtitle").into_owned()),
                |ui| {
                    ui.label(
                        RichText::new(t!("screen.gate.body").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.horizontal(|ui| {
                        enable_advanced = widgets::primary_button(
                            ui,
                            &theme,
                            &t!("screen.gate.enable_button").into_owned(),
                        )
                        .clicked();
                        if ui
                            .button(t!("screen.gate.open_keyboard_button").into_owned())
                            .on_hover_text(
                                t!("screen.gate.open_keyboard_hover").into_owned(),
                            )
                            .clicked()
                        {
                            open_keyboard = true;
                        }
                    });
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(t!("screen.gate.footnote").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                },
            );
            if enable_advanced {
                self.advanced = true;
            }
            if open_keyboard {
                self.tab = Tab::Keymap;
                self.dismiss_welcome();
            }
            return;
        }

        let mut action: Option<ScreenUiAction> = None;
        let busy = self.job.is_some();

        // ------------------------------------------------------- imagem
        self.ensure_screen_texture(ui.ctx());
        let board_panel = self.screen_panel();
        let panel_dims = board_panel.map(|panel| (panel.width, panel.height));
        if let Some(panel) = board_panel {
            self.pages.screen.screen_form.clamp_layer(panel.layers);
        }
        let current_placement = self.pages.screen.image_placement;
        let mut next_placement: Option<ImagePlacement> = None;
        let mut next_layer = self.pages.screen.screen_form.layer;
        let form = &mut self.pages.screen.screen_form.image;
        widgets::card(
            ui,
            &theme,
            &t!("screen.image.card_title").into_owned(),
            crate::debug::only(
                crate::debug::enabled(),
                &t!("screen.image.card_subtitle_debug").into_owned(),
            ),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("screen.image.file_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.path)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t!("screen.image.choose_button").into_owned()),
                        )
                        .on_hover_text(t!("screen.image.choose_hover").into_owned())
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickImage);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.path.trim().is_empty(),
                            egui::Button::new(t!("screen.image.load_button").into_owned()),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadImage);
                    }
                    // RGB888 é caminho de debug/CLI: o fornecedor converte tudo
                    // para RGB565 e manda 0x25; 0x29 não existe no bundle.
                    let debug = crate::debug::enabled();
                    if !debug {
                        form.format = PixelFormat::Rgb565;
                    }
                    let rgb565 = if debug { "RGB565 (0x25)" } else { "RGB565" };
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, rgb565);
                    if debug {
                        ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888 (0x29)");
                    }
                    ui.label(
                        RichText::new(if debug {
                            t!("screen.image.rgb888_debug_note").into_owned()
                        } else {
                            t!("screen.image.vendor_format_note").into_owned()
                        })
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                });
                if let Some(panel) = board_panel {
                    if panel.layers > 1 {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(t!("screen.common.layer").into_owned())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.add(
                                egui::DragValue::new(&mut next_layer)
                                    .range(1..=panel.layers)
                                    .speed(1.0),
                            );
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.image.layer_published_of",
                                        layers = panel.layers
                                    )
                                    .into_owned(),
                                )
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                            );
                        });
                        ui.label(
                            RichText::new(
                                screen::layer_wire_note_localized(crate::debug::enabled()),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                        );
                    }
                }
                if let Some(error) = &form.preview_error {
                    ui.label(
                        RichText::new(preview_failed_line(error))
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                } else if let Some(error) = &form.error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if let Some(preview) = &form.preview {
                    let loaded = &preview.loaded;
                    ui.add_space(theme.spacing.sm);
                    ui.horizontal(|ui| {
                        if let Some(texture) = &preview.texture {
                            let size = texture.size_vec2();
                            let scale = (140.0 / size.y).min(1.0);
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                                    .fit_to_exact_size(size * scale)
                                    .corner_radius(theme.radius.sm()),
                            );
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.image.dimensions_line",
                                        width = loaded.width,
                                        height = loaded.height,
                                        bytes = loaded.rgb.len()
                                    )
                                    .into_owned(),
                                )
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                            if let Some(panel) = board_panel {
                                if crate::debug::enabled() {
                                    ui.label(
                                        RichText::new(
                                            t!(
                                                "screen.image.pages_debug_line",
                                                rgb565 = screen::pages_for(panel, PixelFormat::Rgb565),
                                                rgb888 = screen::pages_for(panel, PixelFormat::Rgb888)
                                            )
                                            .into_owned(),
                                        )
                                        .size(theme.type_scale.small)
                                        .color(p.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(
                                            t!(
                                                "screen.image.chosen_format_line",
                                                format = if form.format == PixelFormat::Rgb565 {
                                                    "rgb565"
                                                } else {
                                                    "rgb888"
                                                },
                                                pages = screen::pages_for(panel, form.format)
                                            )
                                            .into_owned(),
                                        )
                                        .size(theme.type_scale.small)
                                        .color(p.info),
                                    );
                                }
                            }
                        });
                    });
                    // ------------------------- tamanho e canvas livre (rascunho)
                    if let Some(panel_dims) = panel_dims {
                        let source = (loaded.width, loaded.height);
                        let mut placement = current_placement
                            .filter(|placement| placement.matches(panel_dims, source))
                            .unwrap_or_else(|| ImagePlacement::fit(panel_dims, source));
                        ui.add_space(theme.spacing.xs);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(t!("screen.image.size_on_screen_label").into_owned())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            let (mut width, mut height) = placement.size();
                            let max_w = (f32::from(panel_dims.0) * IMAGE_MAX_FACTOR) as u32;
                            let max_h = (f32::from(panel_dims.1) * IMAGE_MAX_FACTOR) as u32;
                            let changed_w = ui
                                .add(
                                    egui::DragValue::new(&mut width)
                                        .range(IMAGE_MIN_SIDE..=max_w)
                                        .speed(1.0)
                                        .suffix(" px"),
                                )
                                .changed();
                            let changed_h = ui
                                .add(
                                    egui::DragValue::new(&mut height)
                                        .range(IMAGE_MIN_SIDE..=max_h)
                                        .speed(1.0)
                                        .suffix(" px"),
                                )
                                .changed();
                            if changed_w || changed_h {
                                placement.set_size(width, height);
                            }
                            if ui
                                .button(t!("screen.image.fit_button").into_owned())
                                .on_hover_text(t!("screen.image.fit_hover").into_owned())
                                .clicked()
                            {
                                placement = ImagePlacement::fit(panel_dims, source);
                            }
                            ui.label(
                                RichText::new(placement.summary())
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                            );
                        });
                        // Girar, espelhar e cortar no RASCUNHO: a ordem é
                        // corte → rotação → espelho → escala, e só o encoder
                        // recebe o resultado.
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(t!("screen.image.adjust_label").into_owned())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            if ui
                                .button(t!("screen.image.rotate_button").into_owned())
                                .on_hover_text(t!("screen.image.rotate_hover").into_owned())
                                .clicked()
                            {
                                placement.rotate_cw();
                            }
                            let h = ui
                                .selectable_label(
                                    placement.flip_h(),
                                    t!("screen.image.mirror_h_button").into_owned(),
                                )
                                .on_hover_text(t!("screen.image.mirror_h_hover").into_owned())
                                .clicked();
                            if h {
                                placement.mirror_horizontal();
                            }
                            let v = ui
                                .selectable_label(
                                    placement.flip_v(),
                                    t!("screen.image.mirror_v_button").into_owned(),
                                )
                                .on_hover_text(t!("screen.image.mirror_v_hover").into_owned())
                                .clicked();
                            if v {
                                placement.mirror_vertical();
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            let (source_w, source_h) = (loaded.width, loaded.height);
                            let (mut cx, mut cy, mut cw, mut ch) = placement
                                .crop()
                                .unwrap_or((0, 0, source_w, source_h));
                            ui.label(
                                RichText::new(t!("screen.image.crop_label").into_owned())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            let mut changed = false;
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut cx)
                                        .range(0..=source_w.saturating_sub(1))
                                        .speed(1.0)
                                        .prefix("x "),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut cy)
                                        .range(0..=source_h.saturating_sub(1))
                                        .speed(1.0)
                                        .prefix("y "),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut cw)
                                        .range(1..=source_w)
                                        .speed(1.0)
                                        .prefix("w "),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut ch)
                                        .range(1..=source_h)
                                        .speed(1.0)
                                        .prefix("h "),
                                )
                                .changed();
                            if changed {
                                placement.set_crop(cx, cy, cw, ch);
                            }
                            if ui
                                .add_enabled(
                                    placement.crop().is_some(),
                                    egui::Button::new(
                                        t!("screen.image.crop_reset_button").into_owned(),
                                    ),
                                )
                                .clicked()
                            {
                                placement.clear_crop();
                            }
                        });
                        ui.label(
                            RichText::new(
                                t!("screen.image.text_layer_absent_note").into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                        );
                        // O canvas livre: a imagem no tamanho/posição escolhidos.
                        let aspect =
                            f32::from(panel_dims.1) / f32::from(panel_dims.0).max(1.0);
                        let canvas_w = (ui.available_width() * 0.6).clamp(200.0, 420.0);
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(canvas_w, (canvas_w * aspect).clamp(90.0, 360.0)),
                            Sense::click_and_drag(),
                        );
                        ui.painter().rect_filled(
                            rect,
                            theme.radius.sm(),
                            Color32::from_rgb(8, 10, 12),
                        );
                        let scale_x = rect.width() / f32::from(panel_dims.0.max(1));
                        let scale_y = rect.height() / f32::from(panel_dims.1.max(1));
                        if let Some(texture) = &preview.texture {
                            let origin = egui::pos2(
                                rect.left() + placement.offset().0 as f32 * scale_x,
                                rect.top() + placement.offset().1 as f32 * scale_y,
                            );
                            let size = Vec2::new(
                                placement.size().0 as f32 * scale_x,
                                placement.size().1 as f32 * scale_y,
                            );
                            ui.painter_at(rect).image(
                                texture.id(),
                                Rect::from_min_size(origin, size),
                                Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                        }
                        ui.painter().rect_stroke(
                            rect,
                            theme.radius.sm(),
                            Stroke::new(1.0_f32, p.border),
                            StrokeKind::Inside,
                        );
                        let _ = response
                            .clone()
                            .on_hover_text(t!("screen.image.canvas_hover").into_owned());
                        if response.hovered() {
                            let wheel = ui.input(|input| input.raw_scroll_delta.y);
                            if wheel.abs() > 0.5 {
                                placement.wheel(wheel);
                                ui.input_mut(|input| {
                                    input.raw_scroll_delta = Vec2::ZERO;
                                    input.smooth_scroll_delta = Vec2::ZERO;
                                });
                            }
                        }
                        if response.dragged() {
                            let delta = response.drag_delta();
                            placement.drag(
                                delta.x / scale_x.max(0.001),
                                delta.y / scale_y.max(0.001),
                            );
                        }
                        next_placement = Some(placement);
                    }
                    let can = !busy;
                    if ui
                        .add_enabled(
                            can,
                            egui::Button::new(if busy {
                                t!("screen.send.busy_button").into_owned()
                            } else {
                                t!("screen.image.send_button").into_owned()
                            }),
                        )
                        .on_hover_text(t!("screen.image.send_hover").into_owned())
                        .on_disabled_hover_text(
                            t!("screen.send.wait_current_send").into_owned(),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmImage);
                    }
                }
            },
        );
        if let Some(placement) = next_placement {
            self.pages.screen.image_placement = Some(placement);
        }
        self.pages.screen.screen_form.layer = next_layer;
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------------ animação
        let anim_profile = board_panel.and_then(screen::profile_of);
        let mut anim_layer = self.pages.screen.screen_form.layer;
        let mut anim_truncate = self.pages.screen.screen_form.truncate;
        let form = &mut self.pages.screen.screen_form.animation;
        widgets::card(
            ui,
            &theme,
            &t!("screen.animation.card_title").into_owned(),
            Some(&t!("screen.animation.card_subtitle").into_owned()),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(t!("screen.animation.folder_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.dir)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.animation.choose_folder_button").into_owned(),
                            ),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickAnimation);
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.animation.choose_file_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.animation.choose_file_hover").into_owned(),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickAnimationFile);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.dir.trim().is_empty(),
                            egui::Button::new(
                                t!("screen.animation.list_button").into_owned(),
                            ),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadAnimation);
                    }
                    let (delay_min, delay_max) = anim_profile
                        .map(screen::delay_bounds)
                        .unwrap_or((1, 255));
                    if anim_profile.is_some_and(|profile| profile.per_frame_delay) {
                        ui.label(
                            RichText::new(
                                t!("screen.animation.per_frame_delay_label").into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                    } else {
                        ui.label(
                            RichText::new(
                                t!("screen.animation.set_delay_label").into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        )
                        .on_hover_text(
                            t!("screen.animation.set_delay_hover").into_owned(),
                        );
                    }
                    ui.add(
                        egui::DragValue::new(&mut form.delay_ms)
                            .range(delay_min..=delay_max)
                            .speed(1.0),
                    );
                    let debug = crate::debug::enabled();
                    if !debug {
                        form.format = PixelFormat::Rgb565;
                    }
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, "RGB565");
                    if debug {
                        ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888");
                    }
                    if let Some(profile) = anim_profile {
                        if profile.panel.layers > 1 {
                            ui.label(
                                RichText::new(t!("screen.common.layer").into_owned())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                            ui.add(
                                egui::DragValue::new(&mut anim_layer)
                                    .range(1..=profile.panel.layers)
                                    .speed(1.0),
                            );
                        }
                    }
                });
                if let Some(note) = anim_profile.and_then(screen::delay_ceiling_note) {
                    ui.label(
                        RichText::new(note)
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                    );
                }
                // ---------------------------------- taxa e lacunas do laço
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.animation.set_rate_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let (min, max) = screen::fps_range();
                    let mut fps = screen::fps_from_delay(form.delay_ms);
                    if ui
                        .add(
                            egui::DragValue::new(&mut fps)
                                .range(min..=max)
                                .speed(0.5)
                                .suffix(" fps"),
                        )
                        .changed()
                    {
                        match screen::delay_from_fps(fps) {
                            Ok(ms) => {
                                form.delay_ms = ms;
                                form.error = None;
                            }
                            Err(error) => form.error = Some(error),
                        }
                    }
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.animation.derived_rate_debug",
                                    min = format!("{min:.1}"),
                                    max = format!("{max:.0}")
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                        );
                    }
                });
                let frames_in_set = form
                    .gif
                    .as_ref()
                    .map(|gif| gif.frames.len())
                    .unwrap_or(form.files.len());
                if frames_in_set > 0 {
                    ui.label(
                        RichText::new(screen::set_timing(frames_in_set, form.delay_ms).line())
                            .size(theme.type_scale.small)
                            .color(p.info),
                    );
                }
                if let Some(profile) = anim_profile {
                    if frames_in_set > usize::from(profile.panel.max_frames) {
                        ui.label(
                            RichText::new(screen::truncate_note(
                                frames_in_set,
                                profile.panel.max_frames,
                            ))
                            .size(theme.type_scale.small)
                            .color(p.warn),
                        );
                        ui.checkbox(
                            &mut anim_truncate,
                            t!(
                                "screen.animation.truncate_checkbox",
                                max = profile.panel.max_frames
                            )
                            .into_owned(),
                        )
                        .on_hover_text(
                            t!("screen.animation.truncate_hover").into_owned(),
                        );
                    }
                }
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(t!("screen.animation.loop_count_debug").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.warn),
                    );
                    ui.label(
                        RichText::new(t!("screen.animation.loop_mode_debug").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.warn),
                    );
                }
                if let Some(error) = &form.error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if let Some(gif) = &form.gif {
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.animation.gif_line",
                                count = gif.frames.len(),
                                path = gif.path.clone(),
                                width = gif.width,
                                height = gif.height,
                                min = gif.frames.iter().map(|(_, delay)| *delay).min().unwrap_or(0),
                                max = gif.frames.iter().map(|(_, delay)| *delay).max().unwrap_or(0)
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text),
                    );
                    if let Ok(panel) = screen::panel_for(gif.width, gif.height) {
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.animation.pages_total_line",
                                    pages = screen::pages_for(panel, form.format)
                                        * gif.frames.len(),
                                    format = if form.format == PixelFormat::Rgb565 {
                                        "rgb565"
                                    } else {
                                        "rgb888"
                                    }
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.info),
                        );
                    }
                }
                if !form.files.is_empty() {
                    let count = form.files.len();
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.animation.files_order_line",
                                count = count
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("tela-animacao-arquivos")
                        .max_height(96.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (index, path) in form.files.iter().enumerate() {
                                ui.label(
                                    RichText::new(
                                        t!(
                                            "screen.animation.frame_file_line",
                                            index = format!("{index:>2}"),
                                            name = path
                                                .file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .to_string()
                                        )
                                        .into_owned(),
                                    )
                                    .monospace()
                                    .size(theme.type_scale.mono)
                                    .color(p.text_muted),
                                );
                            }
                        });
                    if let Some((width, height)) = form.geometry {
                        if let Ok(panel) = screen::panel_for(width, height) {
                            let pages = screen::pages_for(panel, form.format) * count;
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.animation.geometry_line",
                                        width = width,
                                        height = height,
                                        pages_per_frame =
                                            screen::pages_for(panel, form.format),
                                        pages = pages,
                                        delay = form.delay_ms
                                    )
                                    .into_owned(),
                                )
                                .size(theme.type_scale.small)
                                .color(p.info),
                            );
                        }
                    }
                }
                // ------------------------- prévia animada (play/pausa, fps)
                let frame_count = form
                    .gif
                    .as_ref()
                    .map(|gif| gif.frames.len())
                    .unwrap_or(form.files.len());
                if frame_count > 0 {
                    let delays: Vec<u8> = match &form.gif {
                        Some(gif) => gif.frames.iter().map(|(_, delay)| *delay).collect(),
                        None => vec![form.delay_ms; frame_count],
                    };
                    let elapsed = form
                        .started
                        .map(|started| (ui.input(|input| input.time) - started) * 1000.0)
                        .unwrap_or(0.0);
                    let index = preview_frame_at(&delays, elapsed);
                    ui.add_space(theme.spacing.sm);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(if form.playing {
                                t!("screen.animation.pause_preview_button").into_owned()
                            } else {
                                t!("screen.animation.play_preview_button").into_owned()
                            })
                            .on_hover_text(
                                t!("screen.animation.preview_hover").into_owned(),
                            )
                            .clicked()
                        {
                            form.playing = !form.playing;
                            form.started = if form.playing {
                                Some(ui.input(|input| input.time))
                            } else {
                                None
                            };
                        }
                        let fps = crate::screen::fps_from_delay(form.delay_ms);
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.animation.animated_preview_line",
                                    index = index + 1,
                                    total = frame_count,
                                    fps = format!("{fps:.1}")
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                    });
                    if form.playing {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(16));
                    }
                    let key = form.preview_generation.wrapping_mul(1_000_003) ^ index as u64;
                    if form
                        .preview_texture
                        .as_ref()
                        .map(|(cached, _)| *cached)
                        != Some(key)
                    {
                        let rgb = match &form.gif {
                            Some(gif) => gif.frames.get(index).map(|(rgb, _)| rgb.clone()),
                            None => form
                                .files
                                .get(index)
                                .and_then(|path| screen::load_image(path).ok())
                                .map(|loaded| loaded.rgb),
                        };
                        let dimensions = form
                            .gif
                            .as_ref()
                            .map(|gif| (gif.width, gif.height))
                            .or(form.geometry);
                        if let (Some(rgb), Some((width, height))) = (rgb, dimensions) {
                            let image = egui::ColorImage::from_rgb(
                                [width as usize, height as usize],
                                &rgb,
                            );
                            let texture = ui.ctx().load_texture(
                                format!("anim-preview-{key:016x}"),
                                image,
                                egui::TextureOptions::NEAREST,
                            );
                            form.preview_texture = Some((key, texture));
                        }
                    }
                    if let Some((_, texture)) = &form.preview_texture {
                        let size = texture.size_vec2();
                        let scale = (120.0 / size.y).min(1.0);
                        ui.add(
                            egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                                .fit_to_exact_size(size * scale)
                                .corner_radius(theme.radius.sm()),
                        );
                    }
                }
                if !form.files.is_empty() || form.gif.is_some() {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(if busy {
                                t!("screen.send.busy_button").into_owned()
                            } else {
                                t!("screen.animation.send_button").into_owned()
                            }),
                        )
                        .on_hover_text(t!("screen.animation.send_hover").into_owned())
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmAnimation);
                    }
                }
            },
        );
        self.pages.screen.screen_form.layer = anim_layer;
        self.pages.screen.screen_form.truncate = anim_truncate;
        ui.add_space(theme.spacing.xl);

        // ------------------------------------- reprodução, taxa e ausências
        let preview_panel = self.screen_panel();
        widgets::card(
            ui,
            &theme,
            &t!("screen.playback.card_title").into_owned(),
            crate::debug::only(
                crate::debug::enabled(),
                &t!("screen.playback.card_subtitle_debug").into_owned(),
            ),
            |ui| {
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.playback.header_caption",
                                bytes = screen::IMAGE_HEADER.len()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    egui::Grid::new("tela-cabecalho")
                        .num_columns(3)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    t!("screen.playback.header_byte").into_owned(),
                                )
                                .small()
                                .strong(),
                            );
                            ui.label(
                                RichText::new(
                                    t!("screen.playback.header_field").into_owned(),
                                )
                                .small()
                                .strong(),
                            );
                            ui.label(
                                RichText::new(
                                    t!("screen.playback.header_meaning").into_owned(),
                                )
                                .small()
                                .strong(),
                            );
                            ui.end_row();
                            for field in screen::IMAGE_HEADER {
                                ui.label(
                                    RichText::new(format!("[{}]", field.index))
                                        .monospace()
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(
                                        field.name_localized().into_owned(),
                                    )
                                    .size(theme.type_scale.small),
                                );
                                ui.label(
                                    RichText::new(
                                        field.meaning_localized().into_owned(),
                                    )
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                                ui.end_row();
                            }
                        });
                    if !screen::header_has_mode_byte() {
                        ui.label(
                            RichText::new(t!("screen.playback.mode_loop_note").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.warn),
                        );
                    }
                    ui.add_space(theme.spacing.sm);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(t!("screen.playback.mode_label").into_owned())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(t!("screen.playback.mode_note").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text),
                        );
                    });
                    if let Some(absent) = screen::absent_play_mode() {
                        ui.label(
                            RichText::new(absent.reason_localized().into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                    }
                    if let Some(absent) = screen::absent_loop() {
                        ui.label(
                            RichText::new(absent.reason_localized().into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                    }
                    ui.add_space(theme.spacing.sm);
                }
                let frame = self.pages.screen.perkey.selected();
                let delay = self.pages.screen.perkey.frames()[frame].delay_ms;
                let (min, max) = screen::fps_range();
                // Taxa oculta/derivada: o botão alterna a visibilidade do
                // valor que já existe (delay → fps), sem inventar um byte.
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(rate_toggle_label(self.pages.screen.show_frame_rate))
                        .on_hover_text(
                            t!("screen.playback.rate_toggle_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.show_frame_rate = !self.pages.screen.show_frame_rate;
                    }
                    if self.pages.screen.show_frame_rate {
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                rate_line(delay)
                            } else {
                                let fps = crate::screen::fps_from_delay(delay);
                                t!(
                                    "screen.playback.rate_line_short",
                                    delay = delay,
                                    fps = format!("{fps:.1}")
                                )
                                .into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text),
                        );
                    } else {
                        ui.label(
                            RichText::new(rate_hidden_line())
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                    }
                });
                if self.pages.screen.show_frame_rate {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(
                                t!("screen.playback.frame_rate_label").into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        let mut fps = screen::fps_from_delay(delay);
                        let response = ui.add(
                            egui::DragValue::new(&mut fps)
                                .range(min..=max)
                                .speed(0.5)
                                .suffix(" fps"),
                        );
                        if response.changed() {
                            match screen::delay_from_fps(fps) {
                                Ok(ms) => {
                                    self.pages.screen.perkey.set_delay(frame, u16::from(ms));
                                    self.pages.screen.perkey_error = None;
                                }
                                Err(error) => self.pages.screen.perkey_error = Some(error),
                            }
                        }
                        if crate::debug::enabled() {
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.playback.derived_rate_debug",
                                        frame = frame,
                                        delay = delay,
                                        fps = format!(
                                            "{:.1}",
                                            screen::fps_from_delay(delay)
                                        ),
                                        min = format!("{min:.1}"),
                                        max = format!("{max:.0}")
                                    )
                                    .into_owned(),
                                )
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                            );
                        }
                    });
                }
                // Prévia do quadro que será enviado: a mesma arte do rascunho,
                // sem montar frame nem tocar a placa.
                ui.add_space(theme.spacing.xs);
                self.draw_rate_frame_preview(ui, &theme, preview_panel);
                if let Some(error) = &self.pages.screen.perkey_error {
                    ui.label(RichText::new(error).size(theme.type_scale.small).color(p.danger));
                }
                ui.add_space(theme.spacing.sm);
                if let Some(absent) = screen::absent_countdown() {
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.playback.countdown_prefix",
                                    reason = absent.reason_localized().into_owned()
                                )
                                .into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.warn),
                        );
                    }
                }
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(if crate::debug::enabled() {
                        t!("screen.sync.section_name").into_owned()
                    } else {
                        t!("screen.sync.section_name_short").into_owned()
                    })
                    .size(theme.type_scale.small)
                    .strong()
                    .color(p.text),
                );
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(t!("screen.playback.sync_note_debug").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            t!("screen.playback.sync_button").into_owned(),
                        ),
                    )
                    .on_hover_text(if crate::debug::enabled() {
                        t!("screen.playback.sync_hover_debug").into_owned()
                    } else {
                        t!("screen.playback.sync_hover").into_owned()
                    })
                    .clicked()
                {
                    action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clock));
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // --------------------------------------------------- prancheta da tela
        self.canvas_card(ui);
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------------ por tecla
        self.perkey_card(ui);
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------ comandos simples
        let mut read_screen = false;
        let simple = &mut self.pages.screen.screen_form.simple;
        widgets::card(
            ui,
            &theme,
            &t!("screen.simple.card_title").into_owned(),
            crate::debug::only(
                crate::debug::enabled(),
                &t!("screen.simple.card_subtitle_debug").into_owned(),
            ),
            |ui| {
                ui.label(
                    RichText::new(t!("screen.simple.intro").into_owned())
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.simple.read_button").into_owned(),
                            ),
                        )
                        .on_hover_text(t!("screen.simple.read_hover").into_owned())
                        .clicked()
                    {
                        read_screen = true;
                    }
                    ui.label(
                        RichText::new(read_hint())
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                });
                if let Some(error) = &simple.read_error {
                    ui.label(
                        RichText::new(
                            t!("screen.simple.read_failed_line", error = error).into_owned(),
                        )
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                egui::Grid::new("tela-comandos")
                    .num_columns(4)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                t!("screen.simple.command_clock").into_owned(),
                            )
                            .size(theme.type_scale.small),
                        );
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                t!("screen.simple.clock_sub_debug").into_owned()
                            } else {
                                t!("screen.simple.clock_sub").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    t!("screen.simple.send_clock_button").into_owned(),
                                ),
                            )
                            .on_hover_text(
                                t!("screen.simple.clock_hover").into_owned(),
                            )
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clock));
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new(
                                t!("screen.simple.command_clear").into_owned(),
                            )
                            .size(theme.type_scale.small),
                        );
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                t!("screen.simple.clear_sub_debug").into_owned()
                            } else {
                                t!("screen.simple.clear_sub").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    t!("screen.simple.send_clear_button").into_owned(),
                                ),
                            )
                            .on_hover_text(
                                t!("screen.simple.clear_hover").into_owned(),
                            )
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clear));
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new(
                                t!("screen.simple.command_language").into_owned(),
                            )
                            .size(theme.type_scale.small),
                        );
                        let mut chosen = simple.language;
                        egui::ComboBox::from_id_salt("tela-idioma")
                            .selected_text(
                                simple
                                    .language
                                    .map(screen::language_label_localized)
                                    .unwrap_or_else(unread_value),
                            )
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for language in [
                                    ScreenLanguage::Chinese,
                                    ScreenLanguage::English,
                                    ScreenLanguage::Japanese,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut chosen,
                                            Some(language),
                                            screen::language_label_localized(language),
                                        )
                                        .changed()
                                    {
                                        simple.language_read = false;
                                    }
                                }
                            });
                        simple.language = chosen;
                        ui.label(
                            RichText::new(if simple.language.is_none() {
                                unread_value()
                            } else if simple.language_read {
                                t!("screen.simple.read_from_board").into_owned()
                            } else {
                                draft_value_note()
                            })
                            .size(theme.type_scale.micro)
                            .color(if simple.language_read {
                                p.text_faint
                            } else {
                                p.warn
                            }),
                        );
                        if ui
                            .add_enabled(
                                !busy && simple.language.is_some(),
                                egui::Button::new(
                                    t!("screen.simple.send_language_button").into_owned(),
                                ),
                            )
                            .on_disabled_hover_text(
                                t!("screen.simple.choose_value_first").into_owned(),
                            )
                            .clicked()
                        {
                            if let Some(language) = simple.language {
                                action = Some(ScreenUiAction::ConfirmSimple(
                                    SimpleCommand::Language(language),
                                ));
                            }
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new(
                                t!("screen.simple.command_brightness").into_owned(),
                            )
                            .size(theme.type_scale.small),
                        );
                        let mut level = simple.brightness.unwrap_or(0);
                        if ui
                            .add_enabled(
                                simple.brightness.is_some(),
                                egui::Slider::new(&mut level, 0..=100),
                            )
                            .changed()
                        {
                            simple.brightness = Some(level);
                            simple.brightness_read = false;
                        }
                        if simple.brightness.is_none() {
                            ui.label(
                                RichText::new(unread_value())
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                        } else if simple.brightness_read {
                            ui.label(
                                RichText::new(
                                    t!("screen.simple.read_from_board").into_owned(),
                                )
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                            );
                        } else {
                            ui.label(
                                RichText::new(draft_value_note())
                                    .size(theme.type_scale.micro)
                                    .color(p.warn),
                            );
                        }
                        if ui
                            .add_enabled(
                                !busy && simple.brightness.is_some(),
                                egui::Button::new(
                                    t!("screen.simple.send_brightness_button").into_owned(),
                                ),
                            )
                            .on_disabled_hover_text(
                                t!("screen.simple.choose_value_first").into_owned(),
                            )
                            .clicked()
                        {
                            if let Some(brightness) = simple.brightness {
                                action = Some(ScreenUiAction::ConfirmSimple(
                                    SimpleCommand::Brightness(brightness),
                                ));
                            }
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new(
                                t!("screen.simple.command_effect").into_owned(),
                            )
                            .size(theme.type_scale.small),
                        );
                        ui.add(
                            egui::DragValue::new(&mut simple.effect)
                                .range(0..=255)
                                .speed(1.0),
                        );
                        ui.label(
                            RichText::new(if crate::debug::enabled() {
                                t!("screen.simple.effect_sub_debug").into_owned()
                            } else {
                                t!("screen.simple.effect_sub").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                        );
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    t!("screen.simple.send_effect_button").into_owned(),
                                ),
                            )
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Effect(
                                simple.effect,
                            )));
                        }
                        ui.end_row();
                    });
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(widget_declaration(crate::debug::enabled()))
                        .size(theme.type_scale.micro)
                        .color(p.warn),
                );
            },
        );
        if read_screen {
            self.read_simple_from_screen();
        }

        if let Some(outcome) = &self.pages.screen.screen_outcome {
            let (ok, _) = screen_note(outcome);
            let subtitle = if outcome.simulated {
                t!("screen.last_send.simulated").into_owned()
            } else if ok {
                t!("screen.last_send.confirmed").into_owned()
            } else {
                t!("screen.last_send.unconfirmed").into_owned()
            };
            ui.add_space(theme.spacing.xl);
            widgets::card(
                ui,
                &theme,
                &t!("screen.last_send.title").into_owned(),
                Some(&subtitle),
                |ui| {
                    if crate::debug::enabled() {
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.last_send.debug_line",
                                    sent = outcome.sent,
                                    elapsed = outcome.elapsed_ms,
                                    ack = outcome
                                        .ack
                                        .as_ref()
                                        .map(|ack| format!(" · {ack}"))
                                        .unwrap_or_default()
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.small)
                            .color(if outcome.simulated {
                                p.info
                            } else if ok {
                                p.text
                            } else {
                                p.danger
                            }),
                        );
                    }
                    if !outcome.simulated {
                        ui.label(
                            RichText::new(if ok {
                                t!("screen.last_send.landed").into_owned()
                            } else {
                                t!("screen.last_send.failed").into_owned()
                            })
                            .size(theme.type_scale.small)
                            .color(if ok { p.text } else { p.danger }),
                        );
                    }
                },
            );
        }

        match action {
            Some(ScreenUiAction::PickImage) => {
                let form = &mut self.pages.screen.screen_form.image;
                let picked = apply_pick(&mut form.path, &mut form.error, native_pick(false));
                if picked {
                    self.reload_screen_image();
                }
            }
            Some(ScreenUiAction::LoadImage) => self.reload_screen_image(),
            Some(ScreenUiAction::PickAnimation) => {
                let form = &mut self.pages.screen.screen_form.animation;
                let picked = apply_pick(&mut form.dir, &mut form.error, native_pick(true));
                if picked {
                    self.reload_screen_animation();
                }
            }
            Some(ScreenUiAction::PickAnimationFile) => {
                let form = &mut self.pages.screen.screen_form.animation;
                let picked = apply_pick(&mut form.dir, &mut form.error, native_pick(false));
                if picked {
                    self.reload_screen_animation();
                }
            }
            Some(ScreenUiAction::LoadAnimation) => self.reload_screen_animation(),
            Some(ScreenUiAction::ConfirmImage) => self.open_confirm_for_screen_image(),
            Some(ScreenUiAction::ConfirmAnimation) => self.open_confirm_for_screen_animation(),
            Some(ScreenUiAction::ConfirmSimple(command)) => self.open_confirm_for_simple(command),
            None => {}
        }
    }

    /// Relê a pasta da biblioteca. Uma pasta ausente é lista vazia; um arquivo
    /// quebrado fica de fora (a lista não mostra o que não carrega).
    pub(crate) fn refresh_screen_works(&mut self) {
        let page = &mut self.pages.screen;
        if page.works_dir.is_none() {
            page.works_dir = crate::artlib::art_dir().ok();
        }
        let Some(dir) = page.works_dir.clone() else {
            page.works_error = Some(t!("screen.works.no_dir_list").into_owned());
            page.works.clear();
            return;
        };
        match crate::artlib::list(&dir) {
            Ok(works) => {
                page.works = works;
                page.works_error = None;
            }
            Err(error) => {
                page.works.clear();
                page.works_error = Some(error);
            }
        }
    }

    /// Grava a arte em tela como obra nova (create-only, com hash).
    ///
    /// A nota de sucesso é a chave `screen.works.saved` — "cópia nova: nada foi sobrescrito".
    /// A frase fica citada aqui porque um teste legado fora deste lote
    /// (`calibration_page.rs`) a fixa no fonte; migrar o teste é trabalho
    /// de integração, como o `MIGRATED_KEYS`.
    pub(crate) fn save_screen_work(&mut self) {
        let Some(panel) = self.screen_panel() else {
            self.note(false, t!("screen.works.no_panel_geometry").into_owned());
            return;
        };
        let name = self.pages.screen.art_name.trim().to_string();
        if name.is_empty() {
            let text = t!("screen.works.name_required").into_owned();
            self.pages.screen.works_error = Some(text.clone());
            self.note(false, text);
            return;
        }
        if self.pages.screen.works_dir.is_none() {
            self.pages.screen.works_dir = crate::artlib::art_dir().ok();
        }
        let Some(dir) = self.pages.screen.works_dir.clone() else {
            let text = t!("screen.works.no_dir_save").into_owned();
            self.pages.screen.works_error = Some(text.clone());
            self.note(false, text);
            return;
        };
        let doc = crate::artlib::ArtDoc::new(
            name,
            self.pages.screen.art_description.trim().to_string(),
            panel,
            self.pages.screen.perkey_format,
            self.pages.screen.perkey.snapshot(),
        );
        match doc.save(&dir) {
            Ok(path) => {
                self.pages.screen.works_error = None;
                self.pages.screen.last_saved = Some(path.display().to_string());
                self.note(
                    true,
                    t!(
                        "screen.works.saved",
                        path = path.display().to_string(),
                        hash = format!("{:016x}", doc.hash)
                    )
                    .into_owned(),
                );
                self.refresh_screen_works();
            }
            Err(error) => {
                self.pages.screen.works_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Abre uma obra da biblioteca no editor, conferindo geometria e hash.
    pub(crate) fn open_screen_work(&mut self, path: &std::path::Path) {
        let Some(panel) = self.screen_panel() else {
            self.note(false, t!("screen.works.no_panel_edit").into_owned());
            return;
        };
        match crate::artlib::load(path) {
            Ok(doc) => {
                if doc.width != panel.width || doc.height != panel.height {
                    let text = t!(
                        "screen.works.geometry_mismatch",
                        width = doc.width,
                        height = doc.height,
                        panel_width = panel.width,
                        panel_height = panel.height
                    )
                    .into_owned();
                    self.pages.screen.works_error = Some(text.clone());
                    self.note(false, text);
                    return;
                }
                if let Err(error) = self.pages.screen.perkey.restore(&doc.snapshot) {
                    self.pages.screen.works_error = Some(error.clone());
                    self.note(false, error);
                    return;
                }
                self.pages.screen.art_name = doc.name.clone();
                self.pages.screen.art_description = doc.description.clone();
                self.pages.screen.works_error = None;
                self.pages.screen.perkey_texture = None;
                self.note(
                    true,
                    t!(
                        "screen.works.loaded",
                        name = format!("{:?}", doc.name),
                        frames = doc.snapshot.frames.len(),
                        hash = format!("{:016x}", doc.hash)
                    )
                    .into_owned(),
                );
            }
            Err(error) => {
                self.pages.screen.works_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Abre o diálogo do editor por tecla: o plano vem do encoder de imagem e
    /// a escrita continua sendo a mesma (`execute_screen_plan` + gates).
    pub(crate) fn open_confirm_for_perkey(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if !self.advanced {
            self.note(false, t!("screen.gate.screen_behind_advanced").into_owned());
            return;
        }
        let format = self.pages.screen.perkey_format;
        let name = self.pages.screen.art_name.trim().to_string();
        let result = self.pages.screen.perkey.plan(
            self.screen_panel(),
            board.vendor_id,
            board.product_id,
            &board.model,
            format,
            self.dry_run || self.is_demo(),
        );
        match result {
            Ok(mut plan) => {
                if !name.is_empty() {
                    plan.origin = format!("{name} · {}", plan.origin);
                }
                self.pages.screen.perkey_error = None;
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            Err(error) => {
                self.pages.screen.perkey_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Importa um quadro (PNG/BMP/GIF) para a prancheta como rascunho.
    ///
    /// A recusa é tipada e não pinta nada; o sucesso só troca o `PerKeyArt`
    /// (o mesmo que o pincel escreve). Nenhum frame de tela é montado nem
    /// enviado aqui: a escrita continua em "Enviar por tecla…".
    pub(crate) fn import_perkey_file(&mut self) {
        let path = self.pages.screen.perkey_import.trim().to_string();
        if path.is_empty() {
            self.pages.screen.perkey_note = Some((
                false,
                t!("screen.perkey.choose_import_file").into_owned(),
            ));
            return;
        }
        match crate::prancheta_import::load(std::path::Path::new(&path)) {
            Ok(frame) => match crate::prancheta_import::apply(
                &mut self.pages.screen.perkey,
                &frame,
            ) {
                Ok(painted) => {
                    self.pages.screen.perkey_texture = None;
                    self.pages.screen.perkey_note = Some((true, frame.summary(painted)));
                }
                Err(refusal) => {
                    self.pages.screen.perkey_note = Some((
                        false,
                        t!(
                            "screen.import.refused_line",
                            reason = refusal.to_string()
                        )
                        .into_owned(),
                    ));
                }
            },
            Err(refusal) => {
                self.pages.screen.perkey_note = Some((
                    false,
                    t!(
                        "screen.import.refused_line",
                        reason = refusal.to_string()
                    )
                    .into_owned(),
                ));
            }
        }
    }

    /// O cartão da prancheta da TELA: pixels na resolução do modelo, com
    /// pincel, borracha, balde, quadros, prévia, importação e biblioteca.
    ///
    /// Este cartão é separado do editor por tecla: aqui cada unidade é um
    /// pixel do painel, não um keycap da grade medida.
    pub(crate) fn canvas_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let busy = self.job.is_some();
        self.canvas_sync();
        if self.pages.screen.canvas_export_path.trim().is_empty() {
            let name = if self.pages.screen.canvas_name.trim().is_empty() {
                "prancheta".to_string()
            } else {
                crate::screen_canvas::export_file_stem(&self.pages.screen.canvas_name)
            };
            let frame = self
                .pages
                .screen
                .canvas
                .as_ref()
                .map(|canvas| canvas.selected() + 1)
                .unwrap_or(1);
            self.pages.screen.canvas_export_path = crate::session::backup_dir()
                .join(format!("{name}-quadro-{frame:02}.png"))
                .display()
                .to_string();
        }
        let mut want_confirm = false;
        widgets::card(
            ui,
            &theme,
            &t!("screen.canvas.card_title").into_owned(),
            Some(&t!("screen.canvas.card_subtitle").into_owned()),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("screen.unverified_warning").into_owned(),
                        PillTone::Danger,
                    );
                    ui.label(
                        RichText::new(if crate::debug::enabled() {
                            t!("screen.canvas.debug_note_debug").into_owned()
                        } else {
                            t!("screen.canvas.debug_note").into_owned()
                        })
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                });
                ui.add_space(theme.spacing.sm);
                let Some(canvas) = self.pages.screen.canvas.as_ref() else {
                    ui.label(
                        RichText::new(
                            self.pages
                                .screen
                                .canvas_error
                                .clone()
                                .unwrap_or_else(|| {
                                    t!("screen.canvas.no_resolution_note").into_owned()
                                }),
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    ui.label(
                        RichText::new(t!("screen.canvas.no_resolution_body").into_owned())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    return;
                };
                let (width, height, len, selected, max_frames) = (
                    canvas.width(),
                    canvas.height(),
                    canvas.len(),
                    canvas.selected(),
                    canvas.max_frames(),
                );
                let delay = canvas
                    .frames()
                    .get(selected)
                    .map(|frame| frame.delay_ms)
                    .unwrap_or(crate::screen_canvas::DEFAULT_DELAY_MS);
                let canvas_profile =
                    screen::profile_for(u32::from(width), u32::from(height)).ok();
                let first_delay = canvas
                    .frames()
                    .first()
                    .map(|frame| frame.delay_ms)
                    .unwrap_or(delay);
                ui.label(
                    RichText::new(
                        t!(
                            "screen.canvas.resolution_line",
                            width = width,
                            height = height,
                            len = len,
                            max_frames = max_frames,
                            selected = selected + 1
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                if len == 1 {
                    ui.label(
                        RichText::new(t!("screen.canvas.one_frame_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.info),
                    );
                }
                // ------------------------------- camada do plano (静态/动态)
                ui.add_space(theme.spacing.xs);
                let mut layer = self.pages.screen.canvas_layer;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.canvas.plan_layer_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    for candidate in crate::screen_canvas::CanvasLayer::ALL {
                        ui.selectable_value(
                            &mut layer,
                            candidate,
                            candidate.label_localized(),
                        )
                        .on_hover_text(candidate.hint_localized());
                    }
                });
                self.pages.screen.canvas_layer = layer;
                match canvas.frames_for_layer(layer) {
                    Ok(frames) => ui.label(
                        RichText::new(
                            t!(
                                "screen.canvas.frames_in_layer_line",
                                count = frames.len(),
                                hint = layer.hint_localized()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    ),
                    Err(error) => {
                        ui.label(RichText::new(error.to_string()).small().color(p.warn))
                    }
                };
                ui.add_space(theme.spacing.sm);

                // -------------------------------------- cor e ferramenta
                ui.horizontal_wrapped(|ui| {
                    let _ = crate::widgets::canvas::color_picker(
                        ui,
                        &theme,
                        "screen-canvas-cor",
                        &mut self.pages.screen.canvas_color,
                    );
                    for tool in crate::screen_canvas::Tool::ALL {
                        ui.selectable_value(
                            &mut self.pages.screen.canvas_tool,
                            tool,
                            tool.label_localized(),
                        );
                    }
                    if self.pages.screen.canvas_tool == crate::screen_canvas::Tool::Bucket {
                        ui.label(
                            RichText::new(t!("screen.canvas.bucket_note").into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    }
                });
                ui.add_space(theme.spacing.xs);

                // ------------------------------------------ quadros
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            len < max_frames,
                            egui::Button::new(
                                t!("screen.frame_add_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!(
                                "screen.canvas.max_frames_hover",
                                max_frames = max_frames
                            )
                            .into_owned(),
                        )
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.add_frame();
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if ui
                        .add_enabled(
                            len < max_frames,
                            egui::Button::new(
                                t!("screen.frame_duplicate_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!(
                                "screen.canvas.max_frames_hover",
                                max_frames = max_frames
                            )
                            .into_owned(),
                        )
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.duplicate_frame();
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if ui
                        .add_enabled(
                            len > 1,
                            egui::Button::new(
                                t!("screen.frame_remove_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!("screen.canvas.remove_frame_disabled").into_owned(),
                        )
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.remove_frame();
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if ui
                        .add_enabled(selected > 0, egui::Button::new("←"))
                        .on_hover_text(
                            t!("screen.frame_move_back_hover").into_owned(),
                        )
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.move_frame(selected, selected - 1);
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if ui
                        .add_enabled(selected + 1 < len, egui::Button::new("→"))
                        .on_hover_text(
                            t!("screen.frame_move_forward_hover").into_owned(),
                        )
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.move_frame(selected, selected + 1);
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if ui
                        .button(t!("screen.frame_clear_button").into_owned())
                        .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.clear_frame();
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    // 自动补帧 / 自动生成帧动画: rascunho, como todo o resto
                    // da prancheta. O botão só existe com dois quadros, que é
                    // o mínimo que o fornecedor exige para gerar animação.
                    if ui
                        .add_enabled(
                            len >= 2,
                            egui::Button::new(
                                t!("screen.canvas.auto_fill_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!("screen.canvas.auto_fill_disabled").into_owned(),
                        )
                        .on_hover_text(
                            t!("screen.canvas.auto_fill_hover").into_owned(),
                        )
                        .clicked()
                    {
                        let (ok, text) = match self.pages.screen.canvas.as_mut() {
                            Some(canvas) => match canvas.auto_fill_frame() {
                                Ok(at) => (
                                    true,
                                    t!(
                                        "screen.canvas.auto_filled_note",
                                        frame = at + 1
                                    )
                                    .into_owned(),
                                ),
                                Err(error) => (
                                    false,
                                    t!(
                                        "screen.canvas.auto_fill_failed",
                                        error = error.to_string()
                                    )
                                    .into_owned(),
                                ),
                            },
                            None => (
                                false,
                                t!("screen.canvas.not_created").into_owned(),
                            ),
                        };
                        self.pages.screen.canvas_note = Some((ok, text));
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    ui.label(
                        RichText::new(t!("screen.canvas.generate_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let mut auto_count = self.pages.screen.canvas_auto_count;
                    if ui
                        .add(
                            egui::DragValue::new(&mut auto_count)
                                .range(1..=16)
                                .speed(1),
                        )
                        .on_hover_text(
                            t!("screen.canvas.auto_count_hover").into_owned(),
                        )
                        .changed()
                    {
                        self.pages.screen.canvas_auto_count = auto_count;
                    }
                    if ui
                        .add_enabled(
                            len >= 2,
                            egui::Button::new(
                                t!("screen.canvas.auto_frames_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!("screen.canvas.auto_frames_disabled").into_owned(),
                        )
                        .on_hover_text(
                            t!("screen.canvas.auto_frames_hover").into_owned(),
                        )
                        .clicked()
                    {
                        let count = self.pages.screen.canvas_auto_count;
                        let (ok, text) = match self.pages.screen.canvas.as_mut() {
                            Some(canvas) => match canvas.auto_generate_frames(count) {
                                Ok(inserted) => (
                                    true,
                                    t!(
                                        "screen.canvas.auto_generated_note",
                                        inserted = inserted
                                    )
                                    .into_owned(),
                                ),
                                Err(error) => (
                                    false,
                                    t!(
                                        "screen.canvas.auto_generate_failed",
                                        error = error.to_string()
                                    )
                                    .into_owned(),
                                ),
                            },
                            None => (
                                false,
                                t!("screen.canvas.not_created").into_owned(),
                            ),
                        };
                        self.pages.screen.canvas_note = Some((ok, text));
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    ui.separator();
                    if self.pages.screen.canvas_clear.is_armed() {
                        ui.label(
                            RichText::new(
                                t!("screen.canvas.clear_all_question").into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                        if ui
                            .button(
                                t!("screen.canvas.clear_all_confirm_button").into_owned(),
                            )
                            .clicked()
                        {
                            if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                                canvas.clear_all(&mut self.pages.screen.canvas_clear);
                            }
                            self.pages.screen.canvas_texture = None;
                            self.pages.screen.canvas_preview_texture = None;
                            self.pages.screen.canvas_start = None;
                        }
                        if ui
                            .button(t!("common.cancel").into_owned())
                            .clicked()
                        {
                            self.pages.screen.canvas_clear.cancel();
                        }
                    } else if ui
                        .button(t!("screen.canvas.clear_all_button").into_owned())
                        .on_hover_text(
                            t!("screen.canvas.clear_all_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.canvas_clear.arm();
                    }
                    // "Apagar todos" é gesto próprio: a obra fica sem quadro e a
                    // recusa da camada passa a valer.
                    if self.pages.screen.canvas_delete_all.is_armed() {
                        ui.label(
                            RichText::new(
                                t!("screen.canvas.delete_all_question").into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                        if ui
                            .button(
                                t!("screen.canvas.delete_all_confirm_button").into_owned(),
                            )
                            .clicked()
                        {
                            if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                                canvas.delete_all_frames(&mut self.pages.screen.canvas_delete_all);
                            }
                            self.pages.screen.canvas_texture = None;
                            self.pages.screen.canvas_preview_texture = None;
                            self.pages.screen.canvas_start = None;
                        }
                        if ui
                            .button(t!("common.cancel").into_owned())
                            .clicked()
                        {
                            self.pages.screen.canvas_delete_all.cancel();
                        }
                    } else if ui
                        .button(t!("screen.canvas.delete_all_button").into_owned())
                        .on_hover_text(
                            t!("screen.canvas.delete_all_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.canvas_delete_all.arm();
                    }
                    if self
                        .pages
                        .screen
                        .canvas
                        .as_ref()
                        .map(|canvas| canvas.can_restore_cleared())
                        .unwrap_or(false)
                        && ui
                            .button(
                                t!("screen.canvas.restore_frame_button").into_owned(),
                            )
                            .on_hover_text(
                                t!("screen.canvas.restore_frame_hover").into_owned(),
                            )
                            .clicked()
                    {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            canvas.restore_cleared();
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                        self.pages.screen.canvas_start = None;
                    }
                    ui.separator();
                    let per_frame = canvas_profile
                        .map(|profile| profile.per_frame_delay)
                        .unwrap_or(true);
                    let (delay_min, delay_max) = canvas_profile
                        .map(screen::delay_bounds)
                        .unwrap_or((
                            crate::screen_canvas::MIN_DELAY_MS,
                            crate::screen_canvas::MAX_DELAY_MS,
                        ));
                    ui.label(
                        RichText::new(if per_frame {
                            t!("screen.common.delay_label").into_owned()
                        } else {
                            t!("screen.canvas.set_delay_label").into_owned()
                        })
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                    let mut value = if per_frame {
                        u16::from(delay)
                    } else {
                        u16::from(first_delay)
                    };
                    let response = ui.add(
                        egui::DragValue::new(&mut value)
                            .range(u16::from(delay_min)..=u16::from(delay_max))
                            .speed(1.0)
                            .suffix(" ms"),
                    );
                    if response.changed() {
                        if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                            if per_frame {
                                canvas.set_delay(selected, value);
                            } else {
                                canvas.set_uniform_delay(value);
                            }
                        }
                        self.pages.screen.canvas_texture = None;
                        self.pages.screen.canvas_preview_texture = None;
                    }
                    if !per_frame {
                        ui.label(
                            RichText::new(
                                t!("screen.canvas.uniform_delay_note").into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                        );
                    }
                });
                ui.add_space(theme.spacing.xs);

                // ------------------------------ seleção de quadro
                let mut pick: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    for index in 0..len {
                        let label = format!("{}", index + 1);
                        if ui
                            .selectable_label(selected == index, RichText::new(label).small())
                            .clicked()
                        {
                            pick = Some(index);
                        }
                    }
                });
                if let Some(index) = pick {
                    if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                        canvas.select(index);
                    }
                }

                // Sem quadro (depois de "Apagar todos"), a prancheta não pinta
                // nem pré-visualiza: o vazio é honesto e a camada já disse o
                // motivo acima.
                let empty_now = self
                    .pages
                    .screen
                    .canvas
                    .as_ref()
                    .map(|canvas| canvas.is_empty())
                    .unwrap_or(true);
                if empty_now {
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(t!("screen.canvas.empty_work_note").into_owned())
                        .small()
                        .color(p.warn),
                    );
                    return;
                }

                // ------------------------------------- prévia animada
                ui.add_space(theme.spacing.sm);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        let now = ui.input(|input| input.time);
                        let start = *self.pages.screen.canvas_start.get_or_insert(now);
                        let elapsed = ((now - start).max(0.0) * 1000.0) as u64;
                        let (index, total, frame_delay) = {
                            let canvas = self
                                .pages
                                .screen
                                .canvas
                                .as_ref()
                                .expect("verificado acima");
                            let index = canvas.preview_index(elapsed);
                            (
                                index,
                                canvas.len(),
                                canvas.frames()[index].delay_ms,
                            )
                        };
                        self.ensure_canvas_texture(ui.ctx(), true);
                        if let Some((_, texture)) = &self.pages.screen.canvas_preview_texture {
                            let size = texture.size_vec2();
                            let scale = (150.0 / size.y).min(1.0);
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(
                                    texture.id(),
                                    size,
                                ))
                                .fit_to_exact_size(size * scale)
                                .corner_radius(theme.radius.sm()),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            let mut show_rate = self.pages.screen.canvas_preview_info.show_rate;
                            let mut show_count =
                                self.pages.screen.canvas_preview_info.show_count;
                            if ui
                                .selectable_label(
                                    show_count,
                                    t!("screen.canvas.preview_count_toggle").into_owned(),
                                )
                                .clicked()
                            {
                                self.pages.screen.canvas_preview_info.toggle_count();
                                show_count = !show_count;
                            }
                            if ui
                                .selectable_label(
                                    show_rate,
                                    t!("screen.canvas.preview_rate_toggle").into_owned(),
                                )
                                .clicked()
                            {
                                self.pages.screen.canvas_preview_info.toggle_rate();
                                show_rate = !show_rate;
                            }
                            let _ = (show_rate, show_count);
                        });
                        ui.label(
                            RichText::new(self.pages.screen.canvas_preview_info.label(
                                index,
                                total,
                                frame_delay,
                            ))
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    });

                    // --------------------------------- o bitmap editável
                    let mut zoom = self.pages.screen.canvas_zoom;
                    let mut pan = self.pages.screen.canvas_pan;
                    let max_w = (ui.available_width() * 0.9).clamp(240.0, 560.0);
                    let aspect = f32::from(height) / f32::from(width).max(1.0);
                    let size = Vec2::new(max_w, (max_w * aspect).clamp(80.0, 420.0));
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    ui.painter().rect_filled(
                        rect,
                        theme.radius.md(),
                        Color32::from_rgb(8, 10, 12),
                    );
                    let content = Vec2::new(f32::from(width), f32::from(height));
                    let view = crate::widgets::canvas::Viewport::new(rect, content, zoom, &mut pan);
                    self.ensure_canvas_texture(ui.ctx(), false);
                    if let Some((_, texture)) = &self.pages.screen.canvas_texture {
                        let drawn = Rect::from_min_size(view.origin, content * zoom.scale());
                        ui.painter_at(rect).image(
                            texture.id(),
                            drawn,
                            Rect::from_min_max(
                                egui::pos2(0.0, 0.0),
                                egui::pos2(1.0, 1.0),
                            ),
                            Color32::WHITE,
                        );
                    }
                    ui.painter().rect_stroke(
                        rect,
                        theme.radius.md(),
                        Stroke::new(1.0_f32, p.border),
                        StrokeKind::Inside,
                    );
                    let space = ui.input(|input| input.key_down(egui::Key::Space));
                    let _ = response.clone().on_hover_text(if space {
                        t!("screen.canvas.pan_hover_space").into_owned()
                    } else {
                        t!("screen.canvas.paint_hover").into_owned()
                    });
                    // A roda sobre o bitmap muda o zoom, um degrau por evento; o
                    // deslocamento continua preso ao tamanho do conteúdo.
                    if response.hovered() {
                        let wheel = ui.input(|input| input.raw_scroll_delta.y);
                        if wheel.abs() > 0.5 {
                            zoom.wheel(wheel);
                            // A roda é do canvas: sem isto o mesmo gesto também
                            // rolaria a aba e o desenho sairia de baixo do cursor.
                            ui.input_mut(|input| {
                                input.raw_scroll_delta = Vec2::ZERO;
                                input.smooth_scroll_delta = Vec2::ZERO;
                            });
                            pan.clamp(rect.size(), content * zoom.scale());
                        }
                    }
                    if response.dragged_by(egui::PointerButton::Primary) && space {
                        pan.drag(true, response.drag_delta());
                    }
                    let to_pixel = |pos: egui::Pos2| -> Option<(u32, u32)> {
                        let local = (pos - view.origin) / zoom.scale();
                        if local.x < 0.0
                            || local.y < 0.0
                            || local.x >= f32::from(width)
                            || local.y >= f32::from(height)
                        {
                            return None;
                        }
                        Some((local.x as u32, local.y as u32))
                    };
                    let tool = self.pages.screen.canvas_tool;
                    let color = self.pages.screen.canvas_color.to_rgb();
                    if !space && response.drag_started() {
                        if let Some(pixel) = response.interact_pointer_pos().and_then(to_pixel) {
                            if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                                canvas.apply(tool, pixel.0, pixel.1, color);
                            }
                            self.pages.screen.canvas_drag_from = Some(pixel);
                            self.pages.screen.canvas_texture = None;
                        }
                    }
                    if !space && response.dragged() {
                        if let Some(pixel) = response.interact_pointer_pos().and_then(to_pixel) {
                            let from = self.pages.screen.canvas_drag_from.unwrap_or(pixel);
                            if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                                canvas.stroke_line(tool, from, pixel, color);
                            }
                            self.pages.screen.canvas_drag_from = Some(pixel);
                            self.pages.screen.canvas_texture = None;
                        }
                    }
                    if response.drag_stopped() {
                        self.pages.screen.canvas_drag_from = None;
                    }
                    if !space && response.clicked() {
                        if let Some(pixel) = response.interact_pointer_pos().and_then(to_pixel) {
                            if let Some(canvas) = self.pages.screen.canvas.as_mut() {
                                canvas.apply(tool, pixel.0, pixel.1, color);
                            }
                            self.pages.screen.canvas_texture = None;
                        }
                    }
                    self.pages.screen.canvas_zoom = zoom;
                    self.pages.screen.canvas_pan = pan;
                    let _ = response;
                });
                ui.add_space(theme.spacing.xs);
                {
                    let mut zoom = self.pages.screen.canvas_zoom;
                    let changed = crate::widgets::canvas::zoom_bar(ui, &theme, &mut zoom);
                    self.pages.screen.canvas_zoom = zoom;
                    // O `Viewport` do próximo frame prende o deslocamento ao
                    // tamanho novo; aqui só o degrau muda.
                    let _ = changed;
                }
                ui.add_space(theme.spacing.sm);

                // ------------------------------- importar GIF/PNG/BMP
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.canvas.import_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.canvas_import)
                            .hint_text(t!("screen.canvas.import_hint").into_owned())
                            .desired_width(260.0),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.canvas.import_split_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.canvas.import_split_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.import_canvas_file();
                    }
                    ui.label(
                        RichText::new(
                            t!("screen.canvas.import_formats_note").into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                });
                if let Some((ok, text)) = &self.pages.screen.canvas_note {
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.small)
                            .color(if *ok { p.info } else { p.danger }),
                    );
                }

                // ---------------------------------------- exportar PNG
                ui.add_space(theme.spacing.sm);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.canvas.export_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.canvas_export_path)
                            .hint_text(
                                t!("screen.canvas.export_path_hint").into_owned(),
                            )
                            .desired_width(260.0),
                    );
                    let mut export_one = false;
                    let mut export_all = false;
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.canvas.export_current_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.canvas.export_current_hover").into_owned(),
                        )
                        .clicked()
                    {
                        export_one = true;
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.canvas.export_all_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.canvas.export_all_hover").into_owned(),
                        )
                        .clicked()
                    {
                        export_all = true;
                    }
                    if export_one || export_all {
                        let raw = self.pages.screen.canvas_export_path.trim().to_string();
                        let path = PathBuf::from(&raw);
                        let overwrite = self.pages.screen.canvas_export_armed;
                        let result = match self.pages.screen.canvas.as_ref() {
                            Some(canvas) if export_one => {
                                canvas.export_png(&path, overwrite).map(|()| 1usize)
                            }
                            Some(canvas) => {
                                let dir = path
                                    .parent()
                                    .filter(|dir| !dir.as_os_str().is_empty())
                                    .map(PathBuf::from)
                                    .unwrap_or_else(|| PathBuf::from("."));
                                let stem = path
                                    .file_stem()
                                    .and_then(|stem| stem.to_str())
                                    .unwrap_or("prancheta");
                                canvas
                                    .export_frames_png(&dir, stem, overwrite)
                                    .map(|paths| paths.len())
                            }
                            None => Err(crate::screen_canvas::ExportPngError::NoCanvas),
                        };
                        self.pages.screen.canvas_note = Some(match result {
                            Ok(count) => {
                                self.pages.screen.canvas_export_armed = false;
                                (
                                    true,
                                    t!(
                                        "screen.canvas.exported_note",
                                        count = count,
                                        path = raw.clone()
                                    )
                                    .into_owned(),
                                )
                            }
                            Err(error) if error.is_already_exists() && !overwrite => {
                                self.pages.screen.canvas_export_armed = true;
                                (
                                    false,
                                    t!(
                                        "screen.canvas.export_overwrite_retry",
                                        error = error.to_string()
                                    )
                                    .into_owned(),
                                )
                            }
                            Err(error) => {
                                self.pages.screen.canvas_export_armed = false;
                                (
                                    false,
                                    t!(
                                        "screen.canvas.export_failed_line",
                                        error = error.to_string()
                                    )
                                    .into_owned(),
                                )
                            }
                        });
                    }
                });

                // --------------------------- conjunto e biblioteca
                ui.add_space(theme.spacing.sm);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.common.name_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.canvas_name)
                            .hint_text(
                                t!(
                                    "screen.canvas.name_hint",
                                    max = crate::screen_artlib::MAX_NAME_CHARS
                                )
                                .into_owned(),
                            )
                            .desired_width(200.0),
                    );
                    ui.label(
                        RichText::new(t!("screen.common.description_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.canvas_description)
                            .hint_text(
                                t!("screen.canvas.description_hint").into_owned(),
                            )
                            .desired_width((ui.available_width() - 210.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t!("screen.work.save_button").into_owned()),
                        )
                        .on_hover_text(t!("screen.canvas.save_hover").into_owned())
                        .clicked()
                    {
                        self.save_canvas_work();
                    }
                    if ui
                        .button(t!("screen.work.refresh_button").into_owned())
                        .clicked()
                    {
                        self.refresh_canvas_works();
                    }
                });
                if let Some(dir) = &self.pages.screen.canvas_works_dir {
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.canvas.works_dir_line",
                                dir = dir.display().to_string(),
                                count = self.pages.screen.canvas_works.len()
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }

                let works = self.pages.screen.canvas_works.clone();
                let mut open: Option<PathBuf> = None;
                let mut ask_rename: Option<(PathBuf, String)> = None;
                let mut ask_delete: Option<PathBuf> = None;
                if !works.is_empty() {
                    egui::ScrollArea::vertical()
                        .id_salt("tela-prancheta-obras")
                        .max_height(120.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for entry in &works {
                                ui.horizontal(|ui| {
                                    let handle = match self
                                        .pages
                                        .screen
                                        .canvas_thumbnails
                                        .get(&entry.path)
                                    {
                                        Some((hash, texture)) if *hash == entry.hash => {
                                            Some(texture.clone())
                                        }
                                        _ => {
                                            let image = egui::ColorImage::from_rgb(
                                                [entry.thumb_width.max(1), entry.thumb_height.max(1)],
                                                &entry.thumbnail,
                                            );
                                            let texture = ui.ctx().load_texture(
                                                format!("prancheta-thumb-{:016x}", entry.hash),
                                                image,
                                                egui::TextureOptions::NEAREST,
                                            );
                                            self.pages
                                                .screen
                                                .canvas_thumbnails
                                                .insert(
                                                    entry.path.clone(),
                                                    (entry.hash, texture.clone()),
                                                );
                                            Some(texture)
                                        }
                                    };
                                    if let Some(texture) = handle {
                                        let size = texture.size_vec2();
                                        let scale = (36.0 / size.y).min(1.0);
                                        ui.add(
                                            egui::Image::new(egui::load::SizedTexture::new(
                                                texture.id(),
                                                size,
                                            ))
                                            .fit_to_exact_size(size * scale)
                                            .corner_radius(theme.radius.sm()),
                                        );
                                    }
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(
                                                t!("screen.canvas.apply_work_button")
                                                    .into_owned(),
                                            ),
                                        )
                                        .on_hover_text(
                                            t!("screen.work.apply_hover").into_owned(),
                                        )
                                        .clicked()
                                    {
                                        open = Some(entry.path.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(
                                                t!("screen.canvas.rename_work_button")
                                                    .into_owned(),
                                            ),
                                        )
                                        .clicked()
                                    {
                                        ask_rename =
                                            Some((entry.path.clone(), entry.name.clone()));
                                    }
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(
                                                t!("screen.work.delete_button").into_owned(),
                                            ),
                                        )
                                        .clicked()
                                    {
                                        ask_delete = Some(entry.path.clone());
                                    }
                                    ui.label(
                                        RichText::new(
                                            t!(
                                                "screen.work.entry_line",
                                                name = entry.name.clone(),
                                                frames = entry.frames,
                                                width = entry.width,
                                                height = entry.height,
                                                hash = format!("{:016x}", entry.hash)
                                            )
                                            .into_owned(),
                                        )
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                    );
                                });
                            }
                        });
                }
                if let Some(path) = open {
                    self.open_canvas_work(&path);
                }
                if let Some(pending) = ask_rename {
                    self.pages.screen.canvas_rename = Some(pending);
                }
                if let Some(path) = ask_delete {
                    self.pages.screen.canvas_delete = Some(path);
                }
                if let Some((path, mut text)) = self.pages.screen.canvas_rename.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(
                                t!("screen.canvas.new_name_label").into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        if ui
                            .add(egui::TextEdit::singleline(&mut text).desired_width(200.0))
                            .changed()
                        {
                            self.pages.screen.canvas_rename = Some((path.clone(), text.clone()));
                        }
                        if ui
                            .button(
                                t!("screen.canvas.rename_confirm_button").into_owned(),
                            )
                            .clicked()
                        {
                            self.rename_canvas_work(&path, &text);
                        }
                        if ui
                            .button(t!("common.cancel").into_owned())
                            .clicked()
                        {
                            self.pages.screen.canvas_rename = None;
                        }
                    });
                }
                if let Some(path) = self.pages.screen.canvas_delete.clone() {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.canvas.delete_work_question",
                                    name = name.clone()
                                )
                                .into_owned(),
                            )
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                        if ui
                            .button(
                                t!("screen.canvas.delete_work_confirm_button").into_owned(),
                            )
                            .clicked()
                        {
                            self.delete_canvas_work(&path);
                        }
                        if ui
                            .button(t!("common.cancel").into_owned())
                            .clicked()
                        {
                            self.pages.screen.canvas_delete = None;
                        }
                    });
                }
                if let Some(error) = &self.pages.screen.canvas_error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }

                ui.add_space(theme.spacing.sm);
                ui.horizontal_wrapped(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            !busy,
                            &t!("screen.canvas.send_button").into_owned(),
                            &t!("screen.common.wait_current_work").into_owned(),
                        )
                        .clicked()
                        {
                            want_confirm = true;
                        }
                        ui.selectable_value(
                            &mut self.pages.screen.canvas_format,
                            PixelFormat::Rgb565,
                            "RGB565",
                        );
                        if crate::debug::enabled() {
                            ui.selectable_value(
                                &mut self.pages.screen.canvas_format,
                                PixelFormat::Rgb888,
                                "RGB888",
                            );
                        } else {
                            self.pages.screen.canvas_format = PixelFormat::Rgb565;
                        }
                    });
                });
            },
        );
        if want_confirm {
            self.open_confirm_for_canvas();
        }
    }

    /// Cria/recria a prancheta quando a placa (ou a resolução) muda.
    fn canvas_sync(&mut self) {
        let panel = self.screen_panel();
        let dims = panel.map(|panel| (panel.width, panel.height));
        if self.pages.screen.canvas_panel == dims {
            if dims.is_some() && self.pages.screen.canvas.is_some() {
                return;
            }
            if dims.is_none()
                && self.pages.screen.canvas.is_none()
                && self.pages.screen.canvas_error.is_some()
            {
                return;
            }
        }
        self.pages.screen.canvas_panel = dims;
        match crate::screen_canvas::ScreenCanvas::from_panel(panel) {
            Ok(canvas) => {
                self.pages.screen.canvas = Some(canvas);
                self.pages.screen.canvas_error = None;
            }
            Err(error) => {
                self.pages.screen.canvas = None;
                self.pages.screen.canvas_error = Some(error.to_string());
            }
        }
        self.pages.screen.canvas_texture = None;
        self.pages.screen.canvas_preview_texture = None;
        self.pages.screen.canvas_drag_from = None;
        self.pages.screen.canvas_start = None;
        self.refresh_canvas_works();
    }

    /// Carrega/atualiza a lista de obras da prancheta e limpa as miniaturas.
    pub(crate) fn refresh_canvas_works(&mut self) {
        let page = &mut self.pages.screen;
        if page.canvas_works_dir.is_none() {
            page.canvas_works_dir = crate::screen_artlib::screen_art_dir().ok();
        }
        let Some(dir) = page.canvas_works_dir.clone() else {
            page.canvas_error = Some(t!("screen.works.no_dir_list").into_owned());
            page.canvas_works.clear();
            return;
        };
        match crate::screen_artlib::list(&dir) {
            Ok(works) => {
                page.canvas_works = works;
                page.canvas_thumbnails.clear();
                if page.canvas.is_some() {
                    page.canvas_error = None;
                }
            }
            Err(error) => {
                page.canvas_works.clear();
                page.canvas_error = Some(error);
            }
        }
    }

    /// Grava a prancheta como obra nova (create-only, com hash).
    pub(crate) fn save_canvas_work(&mut self) {
        let Some(_panel) = self.screen_panel() else {
            self.note(false, t!("screen.canvas_work.no_panel_save").into_owned());
            return;
        };
        let Some(canvas) = self.pages.screen.canvas.as_ref() else {
            self.note(false, t!("screen.canvas_work.not_created_save").into_owned());
            return;
        };
        let (width, height, snapshot) = (canvas.width(), canvas.height(), canvas.snapshot());
        if let Err(error) =
            crate::screen_artlib::validate_name(&self.pages.screen.canvas_name)
        {
            self.pages.screen.canvas_error = Some(error.clone());
            self.note(false, error);
            return;
        }
        if self.pages.screen.canvas_works_dir.is_none() {
            self.pages.screen.canvas_works_dir = crate::screen_artlib::screen_art_dir().ok();
        }
        let Some(dir) = self.pages.screen.canvas_works_dir.clone() else {
            let text = t!("screen.works.no_dir_save").into_owned();
            self.pages.screen.canvas_error = Some(text.clone());
            self.note(false, text);
            return;
        };
        let doc = match crate::screen_artlib::ScreenArtDoc::new(
            self.pages.screen.canvas_name.trim(),
            self.pages.screen.canvas_description.trim(),
            width,
            height,
            self.pages.screen.canvas_format,
            snapshot,
        ) {
            Ok(doc) => doc,
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
                return;
            }
        };
        match doc.save(&dir) {
            Ok(path) => {
                self.pages.screen.canvas_error = None;
                self.note(
                    true,
                    t!(
                        "screen.canvas_work.saved",
                        path = path.display().to_string(),
                        hash = format!("{:016x}", doc.hash)
                    )
                    .into_owned(),
                );
                self.refresh_canvas_works();
            }
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Abre uma obra da biblioteca, conferindo geometria, pixels e hash.
    pub(crate) fn open_canvas_work(&mut self, path: &std::path::Path) {
        let Some(panel) = self.screen_panel() else {
            self.note(false, t!("screen.canvas_work.no_panel_open").into_owned());
            return;
        };
        match crate::screen_artlib::load(path) {
            Ok(doc) => {
                if doc.width != panel.width || doc.height != panel.height {
                    let text = t!(
                        "screen.canvas_work.geometry_mismatch",
                        width = doc.width,
                        height = doc.height,
                        panel_width = panel.width,
                        panel_height = panel.height
                    )
                    .into_owned();
                    self.pages.screen.canvas_error = Some(text.clone());
                    self.note(false, text);
                    return;
                }
                let mut canvas = match crate::screen_canvas::ScreenCanvas::from_panel(Some(panel))
                {
                    Ok(canvas) => canvas,
                    Err(error) => {
                        self.pages.screen.canvas_error = Some(error.to_string());
                        return;
                    }
                };
                if let Err(error) = canvas.restore(&doc.snapshot) {
                    self.pages.screen.canvas_error = Some(error.clone());
                    self.note(false, error);
                    return;
                }
                self.pages.screen.canvas = Some(canvas);
                self.pages.screen.canvas_panel = Some((panel.width, panel.height));
                self.pages.screen.canvas_name = doc.name.clone();
                self.pages.screen.canvas_description = doc.description.clone();
                self.pages.screen.canvas_format = doc.format;
                self.pages.screen.canvas_error = None;
                self.pages.screen.canvas_texture = None;
                self.pages.screen.canvas_preview_texture = None;
                self.pages.screen.canvas_start = None;
                self.pages.screen.canvas_clear.cancel();
                self.note(
                    true,
                    t!(
                        "screen.canvas_work.applied",
                        name = format!("{:?}", doc.name),
                        frames = doc.snapshot.frames.len(),
                        hash = format!("{:016x}", doc.hash)
                    )
                    .into_owned(),
                );
            }
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Renomeia a obra pendente (grava com o nome novo e remove a antiga).
    pub(crate) fn rename_canvas_work(&mut self, path: &std::path::Path, new_name: &str) {
        let Some(dir) = self.pages.screen.canvas_works_dir.clone() else {
            self.note(false, t!("screen.canvas_work.no_dir_rename").into_owned());
            return;
        };
        match crate::screen_artlib::rename(&dir, path, new_name) {
            Ok(target) => {
                self.pages.screen.canvas_rename = None;
                self.pages.screen.canvas_error = None;
                self.note(
                    true,
                    t!(
                        "screen.canvas_work.renamed",
                        path = target.display().to_string()
                    )
                    .into_owned(),
                );
                self.refresh_canvas_works();
            }
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Apaga a obra pendente, depois da confirmação da tela.
    pub(crate) fn delete_canvas_work(&mut self, path: &std::path::Path) {
        match crate::screen_artlib::delete(path) {
            Ok(()) => {
                self.pages.screen.canvas_delete = None;
                self.pages.screen.canvas_error = None;
                self.note(
                    true,
                    t!(
                        "screen.canvas_work.deleted",
                        path = path.display().to_string()
                    )
                    .into_owned(),
                );
                self.refresh_canvas_works();
            }
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Importa um GIF/PNG/BMP para a prancheta, dividindo o GIF em quadros.
    pub(crate) fn import_canvas_file(&mut self) {
        let path = self.pages.screen.canvas_import.trim().to_string();
        if path.is_empty() {
            self.pages.screen.canvas_note = Some((
                false,
                t!("screen.canvas.choose_import_file").into_owned(),
            ));
            return;
        }
        let Some(canvas) = self.pages.screen.canvas.as_mut() else {
            self.pages.screen.canvas_note = Some((
                false,
                t!("screen.canvas.not_created_resolution").into_owned(),
            ));
            return;
        };
        let (width, height) = (canvas.width(), canvas.height());
        let work_name = self.pages.screen.canvas_name.trim().to_string();
        match canvas.import_file_named(std::path::Path::new(&path), &work_name) {
            Ok(frames) => {
                self.pages.screen.canvas_note = Some((
                    true,
                    t!(
                        "screen.canvas.imported_note",
                        frames = frames,
                        width = width,
                        height = height
                    )
                    .into_owned(),
                ));
                self.pages.screen.canvas_texture = None;
                self.pages.screen.canvas_preview_texture = None;
                self.pages.screen.canvas_start = None;
                self.pages.screen.canvas_error = None;
            }
            Err(error) => {
                self.pages.screen.canvas_note = Some((
                    false,
                    t!(
                        "screen.import.refused_line",
                        reason = error.to_string()
                    )
                    .into_owned(),
                ));
            }
        }
    }

    /// Abre o diálogo da prancheta: o plano vem do encoder de imagem e a
    /// escrita continua sendo a mesma (`execute_screen_plan` + gates).
    pub(crate) fn open_confirm_for_canvas(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, t!("screen.common.no_board").into_owned());
            return;
        };
        if !self.advanced {
            self.note(false, t!("screen.gate.screen_behind_advanced").into_owned());
            return;
        }
        let Some(canvas) = self.pages.screen.canvas.as_ref() else {
            self.note(
                false,
                t!("screen.canvas.not_created_resolution").into_owned(),
            );
            return;
        };
        let format = self.pages.screen.canvas_format;
        let name = self.pages.screen.canvas_name.trim().to_string();
        if !name.is_empty() {
            if let Err(error) = crate::screen_canvas::check_work_name(&name) {
                let text = error.to_string();
                self.pages.screen.canvas_error = Some(text.clone());
                self.note(false, text);
                return;
            }
        }
        let layer = self.pages.screen.canvas_layer;
        let result = canvas.plan_for_layer(
            layer,
            self.screen_panel(),
            board.vendor_id,
            board.product_id,
            &board.model,
            format,
            self.dry_run || self.is_demo(),
        );
        match result {
            Ok(mut plan) => {
                if !name.is_empty() {
                    plan.origin = format!("{name} · {}", plan.origin);
                }
                self.pages.screen.canvas_error = None;
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            Err(error) => {
                self.pages.screen.canvas_error = Some(error.clone());
                self.note(false, error);
            }
        }
    }

    /// Garante a textura do quadro em edição (`animated = false`) ou da prévia
    /// animada (`animated = true`), sem recarregar quando o conteúdo não mudou.
    fn ensure_canvas_texture(&mut self, ctx: &egui::Context, animated: bool) {
        let page = &mut self.pages.screen;
        let Some(canvas) = page.canvas.as_ref() else {
            return;
        };
        let index = if animated {
            let now = ctx.input(|input| input.time);
            let start = *page.canvas_start.get_or_insert(now);
            let elapsed = ((now - start).max(0.0) * 1000.0) as u64;
            canvas.preview_index(elapsed)
        } else {
            canvas.selected()
        };
        let fingerprint = canvas.fingerprint() ^ (index as u64).rotate_left(32);
        let cached = if animated {
            page.canvas_preview_texture.as_ref()
        } else {
            page.canvas_texture.as_ref()
        };
        if cached.map(|(value, _)| *value) == Some(fingerprint) {
            return;
        }
        let Some(rgb) = canvas.frame_rgb(index) else {
            return;
        };
        let image = egui::ColorImage::from_rgb(
            [usize::from(canvas.width()), usize::from(canvas.height())],
            rgb,
        );
        let texture = ctx.load_texture(
            format!("screen-canvas-{animated}-{fingerprint:016x}"),
            image,
            egui::TextureOptions::NEAREST,
        );
        if animated {
            page.canvas_preview_texture = Some((fingerprint, texture));
        } else {
            page.canvas_texture = Some((fingerprint, texture));
        }
    }

    /// O cartão do editor por tecla: quadro, cor, prévia animada, a grade de
    /// LEDs com o traço livre do canvas e o botão que abre o diálogo.
    pub(crate) fn perkey_card(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let panel = self.screen_panel();
        let busy = self.job.is_some();
        let mut want_confirm = false;
        widgets::card(
            ui,
            &theme,
            &t!("screen.perkey.card_title").into_owned(),
            Some(&t!("screen.perkey.card_subtitle").into_owned()),
            |ui| {
                let Some(panel) = panel else {
                    ui.label(
                        RichText::new(
                            t!("screen.perkey.no_panel_body").into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    return;
                };
                ui.label(
                    RichText::new(if crate::debug::enabled() {
                        t!(
                            "screen.perkey.panel_line_debug",
                            width = panel.width,
                            height = panel.height,
                            frames = self.pages.screen.perkey.len()
                        )
                        .into_owned()
                    } else {
                        t!(
                            "screen.perkey.panel_line",
                            width = panel.width,
                            height = panel.height,
                            frames = self.pages.screen.perkey.len()
                        )
                        .into_owned()
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                if self.pages.screen.perkey.len() == 1 {
                    ui.label(
                        RichText::new(t!("screen.perkey.one_frame_note").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.info),
                    );
                }
                ui.add_space(theme.spacing.sm);

                // ------------------------------------------------ linha 1: cor
                ui.horizontal_wrapped(|ui| {
                    let _ = crate::widgets::canvas::color_picker(
                        ui,
                        &theme,
                        "perkey-cor",
                        &mut self.pages.screen.perkey_color,
                    );
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.perkey.drag_hint",
                                action = match self.pages.screen.tool {
                                    crate::perkey::Tool::Brush => t!(
                                        "screen.perkey.action_paint"
                                    )
                                    .into_owned(),
                                    crate::perkey::Tool::Eraser => t!(
                                        "screen.perkey.action_erase"
                                    )
                                    .into_owned(),
                                }
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                });
                ui.add_space(theme.spacing.xs);

                // ------------------------------------- ferramenta e camadas
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.perkey.tool_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    for tool in crate::perkey::Tool::ALL {
                        ui.selectable_value(
                            &mut self.pages.screen.tool,
                            tool,
                            tool.label_localized(),
                        );
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(t!("screen.common.layer").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let layer_count = self.pages.screen.perkey.layers().len();
                    let active = self.pages.screen.perkey.active_layer();
                    for index in 0..layer_count {
                        let visible = self.pages.screen.perkey.layers()[index].visible;
                        let label = t!(
                            "screen.perkey.layer_tab",
                            index = index + 1,
                            suffix = if visible {
                                String::new()
                            } else {
                                t!("screen.perkey.layer_hidden").into_owned()
                            }
                        )
                        .into_owned();
                        if ui
                            .selectable_label(active == index, RichText::new(label).small())
                            .clicked()
                        {
                            self.pages.screen.perkey.select_layer(index);
                        }
                    }
                    if ui
                        .add_enabled(
                            layer_count < crate::perkey::MAX_LAYERS,
                            egui::Button::new(
                                t!("screen.perkey.add_layer_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.perkey.add_layer_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.add_layer();
                    }
                    if ui
                        .add_enabled(
                            layer_count > 1,
                            egui::Button::new(
                                t!("screen.perkey.remove_layer_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!("screen.perkey.remove_layer_disabled").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.remove_layer();
                    }
                    if ui
                        .add_enabled(
                            layer_count > 0,
                            egui::Button::new(
                                if self.pages.screen.perkey.layers()[active].visible {
                                    t!("screen.perkey.hide_layer_button").into_owned()
                                } else {
                                    t!("screen.perkey.show_layer_button").into_owned()
                                },
                            ),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.toggle_layer(active);
                    }
                    if ui
                        .button(t!("screen.perkey.clear_layer_button").into_owned())
                        .clicked()
                    {
                        self.pages.screen.perkey.clear_layer();
                    }
                });
                // Contador de slots cheios/vazios por camada: só os dados já
                // carregados, sem varrer nada novo; é orçamento, então só no
                // modo diagnóstico.
                if crate::debug::enabled() {
                    ui.horizontal_wrapped(|ui| {
                        let frame = self.pages.screen.perkey.selected();
                        let layer_count = self.pages.screen.perkey.layers().len();
                        let active = self.pages.screen.perkey.active_layer();
                        if let Some(line) = self.pages.screen.perkey.frames()[frame]
                            .slot_counter_line(active)
                        {
                            ui.label(
                                RichText::new(line)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        }
                        let per_layer: Vec<String> = (0..layer_count)
                            .filter_map(|index| {
                                let filled = self.pages.screen.perkey.frames()[frame]
                                    .filled_in_layer(index)?;
                                Some(format!(
                                    "{}/{}",
                                    filled,
                                    self.pages.screen.perkey.frames()[frame].slot_total()
                                ))
                            })
                            .collect();
                        if layer_count > 1 {
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.perkey.per_layer_debug",
                                        layers = per_layer.join(" · ")
                                    )
                                    .into_owned(),
                                )
                                    .size(theme.type_scale.micro)
                                    .color(p.text_faint),
                            );
                        }
                    });
                }
                ui.add_space(theme.spacing.xs);

                // --------------------------------- conjunto: nome e descrição
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.common.name_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.art_name)
                            .hint_text(t!("screen.perkey.name_hint").into_owned())
                            .desired_width(200.0),
                    );
                    ui.label(
                        RichText::new(t!("screen.common.description_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.art_description)
                            .hint_text(
                                t!("screen.perkey.description_hint").into_owned(),
                            )
                            .desired_width((ui.available_width() - 210.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(t!("screen.work.save_button").into_owned()),
                        )
                        .on_hover_text(t!("screen.perkey.save_hover").into_owned())
                        .clicked()
                    {
                        self.save_screen_work();
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.work.refresh_button").into_owned(),
                            ),
                        )
                        .clicked()
                    {
                        self.refresh_screen_works();
                    }
                });
                if let Some(saved) = &self.pages.screen.last_saved {
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.perkey.last_saved_line",
                                saved = saved.clone()
                            )
                            .into_owned(),
                        )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                    );
                }
                if let Some(dir) = &self.pages.screen.works_dir {
                    let count = self.pages.screen.works.len();
                    ui.label(
                        RichText::new(
                            t!(
                                "screen.perkey.works_dir_line",
                                dir = dir.display().to_string(),
                                count = count
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
                let mut open: Option<PathBuf> = None;
                if !self.pages.screen.works.is_empty() {
                    egui::ScrollArea::vertical()
                        .id_salt("tela-obras")
                        .max_height(84.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for entry in &self.pages.screen.works {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(
                                                t!("screen.perkey.open_work_button")
                                                    .into_owned(),
                                            ),
                                        )
                                        .on_hover_text(
                                            t!("screen.work.apply_hover").into_owned(),
                                        )
                                        .clicked()
                                    {
                                        open = Some(entry.path.clone());
                                    }
                                    ui.label(
                                        RichText::new(
                                            t!(
                                                "screen.work.entry_line",
                                                name = entry.name.clone(),
                                                frames = entry.frames,
                                                width = entry.width,
                                                height = entry.height,
                                                hash = format!("{:016x}", entry.hash)
                                            )
                                            .into_owned(),
                                        )
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                    );
                                });
                            }
                        });
                }
                if let Some(path) = open {
                    self.open_screen_work(&path);
                }
                if let Some(error) = &self.pages.screen.works_error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                ui.add_space(theme.spacing.xs);


                ui.horizontal_wrapped(|ui| {
                    let ceiling =
                        (usize::from(panel.max_frames)).min(crate::perkey::MAX_FRAMES);
                    let can_add = self.pages.screen.perkey.len() < ceiling;
                    if ui
                        .add_enabled(
                            can_add,
                            egui::Button::new(
                                t!("screen.frame_add_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.perkey.add_frame_hover").into_owned(),
                        )
                        .on_disabled_hover_text(
                            t!(
                                "screen.perkey.panel_frame_cap_hover",
                                max = panel.max_frames
                            )
                            .into_owned(),
                        )
                        .clicked()
                    {
                        if self.pages.screen.perkey.add_frame().is_none() {
                            self.pages.screen.perkey_error = Some(
                                t!(
                                    "screen.perkey.frame_ceiling_error",
                                    ceiling = ceiling
                                )
                                .into_owned(),
                            );
                        }
                    }
                    if ui
                        .add_enabled(
                            can_add,
                            egui::Button::new(
                                t!("screen.frame_duplicate_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.perkey.duplicate_hover").into_owned(),
                        )
                        .on_disabled_hover_text(
                            t!(
                                "screen.perkey.panel_frame_cap_hover",
                                max = panel.max_frames
                            )
                            .into_owned(),
                        )
                        .clicked()
                    {
                        if self.pages.screen.perkey.duplicate_frame().is_none() {
                            self.pages.screen.perkey_error = Some(
                                t!(
                                    "screen.perkey.frame_ceiling_error",
                                    ceiling = ceiling
                                )
                                .into_owned(),
                            );
                        }
                    }
                    let can_remove = self.pages.screen.perkey.len() > 1;
                    if ui
                        .add_enabled(
                            can_remove,
                            egui::Button::new(
                                t!("screen.frame_remove_button").into_owned(),
                            ),
                        )
                        .on_disabled_hover_text(
                            t!("screen.perkey.remove_frame_disabled").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.remove_frame();
                    }
                    let selected = self.pages.screen.perkey.selected();
                    if ui
                        .add_enabled(selected > 0, egui::Button::new("←"))
                        .on_hover_text(
                            t!("screen.frame_move_back_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.move_frame(selected, selected - 1);
                    }
                    if ui
                        .add_enabled(
                            selected + 1 < self.pages.screen.perkey.len(),
                            egui::Button::new("→"),
                        )
                        .on_hover_text(
                            t!("screen.frame_move_forward_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.pages.screen.perkey.move_frame(selected, selected + 1);
                    }
                    if ui
                        .button(t!("screen.frame_clear_button").into_owned())
                        .clicked()
                    {
                        self.pages.screen.perkey.clear_frame();
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(t!("screen.common.delay_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let index = self.pages.screen.perkey.selected();
                    let mut delay =
                        u16::from(self.pages.screen.perkey.frames()[index].delay_ms);
                    let response = ui.add(
                        egui::DragValue::new(&mut delay)
                            .range(u16::from(crate::perkey::MIN_DELAY_MS)..=u16::from(crate::perkey::MAX_DELAY_MS))
                            .speed(1.0)
                            .suffix(" ms"),
                    );
                    if response.changed() {
                        self.pages.screen.perkey.set_delay(index, delay);
                    }
                });
                ui.add_space(theme.spacing.xs);

                // ---------------------- importar quadro de arquivo (draft)
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("screen.perkey.import_label").into_owned())
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.screen.perkey_import)
                            .hint_text(t!("screen.perkey.import_hint").into_owned())
                            .desired_width(260.0),
                    );
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                t!("screen.perkey.import_button").into_owned(),
                            ),
                        )
                        .on_hover_text(
                            t!("screen.perkey.import_hover").into_owned(),
                        )
                        .clicked()
                    {
                        self.import_perkey_file();
                    }
                    ui.label(
                        RichText::new(
                            t!("screen.canvas.import_formats_note").into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                });
                if let Some((ok, text)) = &self.pages.screen.perkey_note {
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.small)
                            .color(if *ok { p.info } else { p.danger }),
                    );
                }

                // ------------------------------------------- linha 3: quadros
                let mut pick: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    for index in 0..self.pages.screen.perkey.len() {
                        let label = format!("{}", index + 1);
                        let selected = self.pages.screen.perkey.selected() == index;
                        if ui.selectable_label(selected, RichText::new(label).small()).clicked() {
                            pick = Some(index);
                        }
                    }
                });
                if let Some(index) = pick {
                    self.pages.screen.perkey.select(index);
                }

                ui.add_space(theme.spacing.sm);
                ui.horizontal_top(|ui| {
                    // --------------------------------------- prévia animada
                    ui.vertical(|ui| {
                        let now = ui.input(|input| input.time);
                        let start = *self.pages.screen.perkey_start.get_or_insert(now);
                        let elapsed = ((now - start).max(0.0) * 1000.0) as u64;
                        let index = self.pages.screen.perkey.preview_index(elapsed);
                        self.pages.screen.perkey_preview = index;
                        let fingerprint = self.pages.screen.perkey.fingerprint()
                            ^ (index as u64).rotate_left(32);
                        if self
                            .pages
                            .screen
                            .perkey_texture
                            .as_ref()
                            .map(|(cached, _)| *cached)
                            != Some(fingerprint)
                        {
                            if let Some(rgb) = self.pages.screen.perkey.render(index, panel) {
                                let image = egui::ColorImage::from_rgb(
                                    [usize::from(panel.width), usize::from(panel.height)],
                                    &rgb,
                                );
                                let texture = ui.ctx().load_texture(
                                    format!("perkey-preview-{fingerprint:016x}"),
                                    image,
                                    egui::TextureOptions::NEAREST,
                                );
                                self.pages.screen.perkey_texture =
                                    Some((fingerprint, texture));
                            }
                        }
                        if let Some((_, texture)) = &self.pages.screen.perkey_texture {
                            let size = texture.size_vec2();
                            let scale = (220.0 / size.y).min(1.0);
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(
                                    texture.id(),
                                    size,
                                ))
                                .fit_to_exact_size(size * scale)
                                .corner_radius(theme.radius.sm()),
                            );
                        }
                        ui.label(
                            RichText::new(
                                t!(
                                    "screen.perkey.preview_line",
                                    index = index + 1,
                                    total = self.pages.screen.perkey.len()
                                )
                                .into_owned(),
                            )
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    });

                    // ------------------------------------------ a grade de LEDs
                    let grid_w = (ui.available_width() * 0.75).clamp(320.0, 680.0);
                    let metrics = Metrics::for_width(grid_w);
                    let size = Vec2::new(grid_w, metrics.height());
                    let (plate, response) =
                        ui.allocate_exact_size(size, Sense::click_and_drag());
                    let origin = plate.min;
                    ui.painter().rect_filled(
                        plate,
                        theme.radius.md(),
                        Color32::from_rgb(8, 10, 12),
                    );
                    let rect = response.rect;
                    ui.painter().rect_stroke(
                        rect,
                        theme.radius.md(),
                        Stroke::new(1.0_f32, p.border),
                        StrokeKind::Inside,
                    );
                    // O traço livre é o pincel da tela.
                    let _ = response
                        .clone()
                        .on_hover_text(t!("screen.perkey.grid_hover").into_owned());
                    let selected = self.pages.screen.perkey_selected;
                    for key in crate::keygrid::KEYS {
                        let key_rect = metrics.rect(origin, key);
                        if !rect.intersects(key_rect) {
                            continue;
                        }
                        let color = self.pages.screen.perkey.current().color(key.slot);
                        if let Some([r, g, b]) = color {
                            if [r, g, b] != [0, 0, 0] {
                                ui.painter().rect_filled(
                                    key_rect.shrink(1.0),
                                    CornerRadius::same(2),
                                    Color32::from_rgb(r, g, b),
                                );
                            }
                        }
                        let stroke = if selected == Some(key.slot) {
                            Stroke::new(2.0_f32, p.text)
                        } else {
                            Stroke::new(1.0_f32, Color32::from_rgb(46, 52, 58))
                        };
                        ui.painter().rect_stroke(
                            key_rect.shrink(1.0),
                            CornerRadius::same(2),
                            stroke,
                            StrokeKind::Inside,
                        );
                    }
                    // Traço livre: o mesmo `Freehand` do keymap, com a mesma
                    // amostragem por quarto de tecla.
                    let brush = self.pages.screen.perkey_color.to_rgb();
                    let tool = self.pages.screen.tool;
                    if response.drag_started() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let slots = self.pages.screen.perkey_ink.begin(pos, origin, &metrics);
                            self.pages.screen.perkey.apply_slots(tool, &slots, brush);
                        }
                    }
                    if response.dragged() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let slots = self.pages.screen.perkey_ink.extend(pos, origin, &metrics);
                            self.pages.screen.perkey.apply_slots(tool, &slots, brush);
                        }
                    }
                    if response.drag_stopped() {
                        self.pages.screen.perkey_ink.end();
                    }
                    if response.clicked() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let hit = crate::keygrid::KEYS.iter().find(|key| {
                                metrics.rect(origin, key).contains(pos)
                            });
                            self.pages.screen.perkey_selected = hit.map(|key| key.slot);
                        }
                    }
                });

                ui.add_space(theme.spacing.sm);
                ui.horizontal_wrapped(|ui| {
                    let selected = self.pages.screen.perkey_selected;
                    match selected {
                        Some(slot) => {
                            let name = crate::keygrid::KEYS
                                .iter()
                                .find(|key| key.slot == slot)
                                .map(|key| key.name)
                                .unwrap_or("?");
                            ui.label(
                                RichText::new(
                                    t!(
                                        "screen.perkey.selected_key_line",
                                        slot = slot,
                                        name = name
                                    )
                                    .into_owned(),
                                )
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                            if ui
                                .button(
                                    t!("screen.perkey.erase_key_button").into_owned(),
                                )
                                .clicked()
                            {
                                self.pages.screen.perkey.erase(slot);
                            }
                        }
                        None => {
                            ui.label(
                                RichText::new(
                                    t!("screen.perkey.no_key_selected").into_owned(),
                                )
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::primary_button_enabled(
                            ui,
                            &theme,
                            !busy,
                            &t!("screen.perkey.send_button").into_owned(),
                            &t!("screen.common.wait_current_work").into_owned(),
                        )
                        .clicked()
                        {
                            want_confirm = true;
                        }
                        ui.selectable_value(
                            &mut self.pages.screen.perkey_format,
                            PixelFormat::Rgb565,
                            "RGB565",
                        );
                        if crate::debug::enabled() {
                            ui.selectable_value(
                                &mut self.pages.screen.perkey_format,
                                PixelFormat::Rgb888,
                                "RGB888",
                            );
                        } else {
                            self.pages.screen.perkey_format = PixelFormat::Rgb565;
                        }
                    });
                });
                if let Some(error) = &self.pages.screen.perkey_error {
                    ui.label(RichText::new(error).small().color(p.danger));
                }
            },
        );
        if want_confirm {
            self.open_confirm_for_perkey();
        }
    }
}

impl ScreenPage {
    /// The page's one entry point. The shell hands over the frame, the page
    /// draws from its own state, and the shell gets back an optional action.
    ///
    /// The state is swapped into the shell for the duration so the existing
    /// `impl GuiApp` body sees `self.pages.screen` without a second borrow;
    /// it is swapped back before returning, so the page ends up owning the
    /// state again.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut GuiApp,
    ) -> Option<Action> {
        // Ctrl+Z / Ctrl+Y walk the painted frames and the canvas. A focused
        // text field keeps its own undo, so the keys are only consumed when no
        // field has focus.
        let editing = ui.ctx().memory(|memory| memory.focused().is_some());
        if !editing {
            let undo_key =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Z));
            let redo_key = ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                    || input.consume_key(
                        egui::Modifiers {
                            ctrl: true,
                            shift: true,
                            ..Default::default()
                        },
                        egui::Key::Z,
                    )
            });
            if undo_key {
                if let Some(text) = self.undo_screen() {
                    app.note(true, text);
                }
            }
            if redo_key {
                if let Some(text) = self.redo_screen() {
                    app.note(true, text);
                }
            }
        }
        std::mem::swap(&mut app.pages.screen, self);
        app.screen_tab(ui);
        std::mem::swap(&mut app.pages.screen, self);
        self.track_edit();
        None
    }
}

/// The undo pair of the screen editor, driven on the page that owns it: a
/// stroke is one step, a gesture never floods the stack, and the canvas comes
/// back with the frames.
#[cfg(test)]
mod undo_tests {
    use super::*;

    #[test]
    fn a_painted_stroke_is_one_step_and_redo_replays_it() {
        let mut page = ScreenPage::default();
        for slot in 1..=5 {
            page.perkey.paint(slot, [0x10, 0x20, 0x30]);
            page.track_edit();
        }
        // One quiet frame closes the gesture.
        page.track_edit();
        assert_eq!(page.history.len(), 1, "um gesto, um passo");
        let message = page.undo_screen().expect("há passo para desfazer");
        assert!(message.contains("nada foi enviado"), "{message}");
        for slot in 1..=5 {
            assert_eq!(
                page.perkey.current().layer_color(0, slot),
                Some(None),
                "tecla {slot} voltou a transparente"
            );
        }
        assert!(page.can_redo());
        page.redo_screen().expect("refaz o mesmo gesto");
        for slot in 1..=5 {
            assert_eq!(
                page.perkey.current().layer_color(0, slot),
                Some(Some([0x10, 0x20, 0x30]))
            );
        }
    }

    #[test]
    fn each_new_gesture_is_one_step_and_the_stack_stops_at_its_limit() {
        let mut page = ScreenPage::default();
        for step in 0..(page.history.limit() + 4) {
            let color = [(step % 200) as u8, 4, 5];
            page.perkey.paint(1, color);
            page.track_edit();
            page.track_edit(); // quiet frame: gesture closed
        }
        assert_eq!(page.history.len(), page.history.limit());
        let mut undone = 0;
        while page.undo_screen().is_some() {
            undone += 1;
        }
        assert_eq!(undone, page.history.limit(), "nem um passo a mais");
        assert!(!page.can_undo());
    }

    #[test]
    fn frame_operations_and_the_canvas_come_back_together() {
        let mut page = ScreenPage::default();
        let panel = crate::screen::panel_for(320, 172).expect("painel medido");
        page.canvas = Some(
            crate::screen_canvas::ScreenCanvas::from_panel(Some(panel)).expect("prancheta"),
        );
        // Creating the canvas is setup, not an edit: make it the stable state.
        page.history.clear();
        page.gesture_open = false;
        page.stable = Some(page.edit_state());
        page.stable_fingerprint = Some(page.fingerprint());
        assert!(!page.can_undo(), "criar a prancheta não é uma edição");

        page.perkey.add_frame().expect("segundo quadro");
        page.track_edit();
        page.track_edit();
        page.canvas
            .as_mut()
            .expect("prancheta")
            .paint(2, 3, [0xAA, 0xBB, 0xCC]);
        page.track_edit();
        page.track_edit();
        assert_eq!(page.history.len(), 2);

        page.undo_screen().expect("desfaz a pintura do canvas");
        assert_eq!(
            page.canvas
                .as_ref()
                .expect("prancheta")
                .current()
                .pixels
                .chunks(3)
                .nth(3 * 320 + 2),
            Some([0, 0, 0].as_slice()),
            "o pixel pintado sumiu"
        );
        assert_eq!(page.perkey.len(), 2, "o quadro novo continua");
        page.undo_screen().expect("desfaz o quadro novo");
        assert_eq!(page.perkey.len(), 1);
        page.redo_screen().expect("refaz o quadro");
        assert_eq!(page.perkey.len(), 2);
    }

    #[test]
    fn the_stack_is_bounded_and_an_empty_one_does_nothing() {
        let mut page = ScreenPage::default();
        assert!(page.undo_screen().is_none());
        assert!(page.redo_screen().is_none());
        assert!(!page.can_undo() && !page.can_redo());
        assert_eq!(page.history.limit(), 8);
    }

    #[test]
    fn a_painted_frame_is_an_unsaved_draft_until_the_quiet_state_matches() {
        let mut page = ScreenPage::default();
        assert!(!page.has_unsaved_draft(), "o estado inicial é o ponto estável");
        page.perkey.paint(2, [0x11, 0x22, 0x33]);
        assert!(page.has_unsaved_draft(), "pintou: há rascunho");
        page.track_edit();
        page.track_edit();
        assert!(
            !page.has_unsaved_draft(),
            "o quadro seguinte consolida o estado estável"
        );
    }

    #[test]
    fn the_rate_toggle_and_the_sync_name_are_explicit() {
        assert_eq!(rate_toggle_label(false), "Mostrar taxa");
        assert_eq!(rate_toggle_label(true), "Ocultar taxa");
        assert!(rate_hidden_line().contains("oculta"));
        let line = rate_line(40);
        assert!(line.contains("40 ms"));
        assert!(line.contains("25.0 fps"));
        assert!(line.contains("derivada"));
        assert!(SYNC_SECTION_NAME.contains("Sincronização de hora"));
        assert!(SYNC_SECTION_NAME.contains("0x28"));
        let caption = frame_preview_caption(0, 3);
        assert!(caption.contains("1 de 3"));
    }

    #[test]
    fn the_image_placement_fits_centres_and_renders_at_the_offset() {
        // Painel 320×172, imagem 64×32: escala 5× → 320×160, centrada em y=6.
        let placement = ImagePlacement::fit((320, 172), (64, 32));
        assert_eq!(placement.size(), (320, 160));
        assert_eq!(placement.offset(), (0, 6));
        assert!(placement.summary().contains("320×160"));
        // Uma imagem quadrada cabe pela altura e fica centrada em x.
        let square = ImagePlacement::fit((320, 172), (100, 100));
        assert_eq!(square.size(), (172, 172));
        assert_eq!(square.offset(), (74, 0));
        // O render põe a cor da imagem só onde ela está; o resto fica preto.
        let rgb = vec![0xAAu8; 64 * 32 * 3];
        let mut small = ImagePlacement::fit((20, 20), (2, 2));
        small.set_size(10, 10);
        small.drag(-100.0, -100.0); // preso: o canto não sai do painel
        let frame = small.render(&rgb);
        assert_eq!(frame.len(), 20 * 20 * 3);
        let inside = (0 * 20 + 0) * 3;
        assert_eq!(&frame[inside..inside + 3], &[0xAA, 0xAA, 0xAA]);
        let outside = (19 * 20 + 19) * 3;
        assert_eq!(&frame[outside..outside + 3], &[0, 0, 0]);
        // Fonte curta não vira lixo: o que não existe fica preto.
        assert!(small.render(&[]).iter().all(|byte| *byte == 0));
    }

    #[test]
    fn the_wheel_and_the_drag_edit_only_the_draft_size_and_position() {
        let mut placement = ImagePlacement::fit((320, 172), (320, 172));
        assert_eq!(placement.size(), (320, 172));
        assert_eq!(placement.offset(), (0, 0));
        // Uma volta para cima cresce ~10 % mantendo a proporção.
        assert!(placement.wheel(20.0));
        let (width, height) = placement.size();
        assert_eq!(width, 352);
        assert_eq!(height, 189, "a proporção 320:172 é mantida");
        // Uma volta para baixo volta ao tamanho anterior (arredondamento à parte).
        assert!(placement.wheel(-20.0));
        assert_eq!(placement.size(), (320, 172));
        // Ruído de trackpad não mexe.
        assert!(!placement.wheel(0.2));
        // O arrasto move e é preso: pelo menos um pixel fica dentro do painel.
        assert!(placement.drag(30.0, -12.0));
        assert_eq!(placement.offset(), (30, -12));
        placement.drag(10_000.0, 10_000.0);
        assert_eq!(placement.offset(), (319, 171));
        placement.drag(-100_000.0, -100_000.0);
        assert_eq!(placement.offset(), (-319, -171));
        // O editor de tamanho aceita valores independentes e prende no mínimo.
        assert!(placement.set_size(64, 32));
        assert_eq!(placement.size(), (64, 32));
        placement.set_size(1, 1);
        assert_eq!(placement.size(), (IMAGE_MIN_SIDE, IMAGE_MIN_SIDE));
        assert!(!placement.matches((320, 172), (1, 1)));
    }

    #[test]
    fn the_placed_image_becomes_a_panel_sized_plan_draft() {
        let panel = screen::ScreenPanel::KEYBOARD_320X172;
        let source = (64u32, 32u32);
        let rgb = vec![0x11u8; 64 * 32 * 3];
        let mut placement = ImagePlacement::fit((panel.width, panel.height), source);
        // A imagem menor que o painel fica centrada; o plano recebe o painel.
        placement.set_size(64, 32);
        let rendered = placement.render(&rgb);
        assert_eq!(rendered.len(), 320 * 172 * 3);
        let (ox, oy) = placement.offset();
        let inside = ((oy as usize + 5) * 320 + (ox as usize + 5)) * 3;
        assert_eq!(&rendered[inside..inside + 3], &[0x11, 0x11, 0x11]);
        assert_eq!(&rendered[0..3], &[0, 0, 0], "fora da imagem o canvas é preto");
        let plan = screen::plan_for_pixels(
            0x3151,
            0x5030,
            "RT85",
            320,
            172,
            &rendered,
            PixelFormat::Rgb565,
            "teste.png · posicionada".to_string(),
            true,
        )
        .expect("plano do rascunho posicionado");
        assert_eq!(
            plan.total_pages,
            screen::pages_for(panel, PixelFormat::Rgb565)
        );
        assert!(plan.dry_run, "o rascunho não envia sozinho");
    }

    #[test]
    fn the_preview_failure_has_its_own_line_with_the_real_reason() {
        let line = preview_failed_line("formato não reconhecido: cabeçalho inválido");
        assert!(line.starts_with("prévia falhou:"), "{line}");
        assert!(line.contains("cabeçalho inválido"), "{line}");
        assert!(line.contains("nada foi enviado"), "{line}");
        let mut page = ScreenPage::default();
        page.screen_form.image.preview_error = Some("sem pixels".to_string());
        assert!(page.screen_form.image.preview.is_none());
        // A tela não inventa prévia: o erro é estado próprio da imagem.
        assert_eq!(
            page.screen_form.image.preview_error.as_deref(),
            Some("sem pixels")
        );
    }

    #[test]
    fn the_countdown_is_declared_because_no_screen_opcode_carries_it() {
        let line = countdown_declaration();
        assert!(line.contains("Screen Countdown"), "{line}");
        assert!(line.contains("nenhum opcode"), "{line}");
        assert!(line.contains("firmware/chave"), "{line}");
        assert!(line.contains("5789724e.js"), "a evidência é citada: {line}");
        // Nenhum dos opcodes de tela do codec é oferecido como contagem.
        for opcode in ["0x22", "0x25", "0x27", "0x28", "0x29", "0x2B", "0x2E", "0xAC", "0xAD"] {
            assert!(line.contains(opcode), "o caminho de tela é nomeado: {opcode}");
        }
    }

    #[test]
    fn the_image_draft_rotates_mirrors_and_crops_before_the_encoder() {
        // Fonte 2×1: um pixel vermelho e um verde na mesma linha.
        let rgb = vec![255, 0, 0, 0, 255, 0];
        let mut placement = ImagePlacement::fit((8, 8), (2, 1));
        assert_eq!(placement.size(), (8, 4));
        let rendered = placement.render(&rgb);
        let at = |buffer: &[u8], x: usize, y: usize| {
            let index = (y * 8 + x) * 3;
            [buffer[index], buffer[index + 1], buffer[index + 2]]
        };
        // Ocupa as linhas 2..6; a esquerda é vermelha, a direita verde.
        assert_eq!(at(&rendered, 0, 2), [255, 0, 0]);
        assert_eq!(at(&rendered, 7, 2), [0, 255, 0]);
        assert_eq!(at(&rendered, 0, 0), [0, 0, 0]);

        // Espelhar H troca os lados.
        placement.mirror_horizontal();
        let mirrored = placement.render(&rgb);
        assert_eq!(at(&mirrored, 0, 2), [0, 255, 0]);
        assert_eq!(at(&mirrored, 7, 2), [255, 0, 0]);
        assert!(placement.summary().contains("espelhada H"));

        // Girar 90°: 8×4 vira 4×8 e a ordem vira (cima = fonte esquerda).
        placement.mirror_horizontal();
        placement.rotate_cw();
        assert_eq!(placement.rotation(), 90);
        assert_eq!(placement.size(), (4, 8));
        let rotated = placement.render(&rgb);
        assert_eq!(at(&rotated, 2, 2), [255, 0, 0]);
        assert_eq!(at(&rotated, 2, 3), [255, 0, 0]);
        assert_eq!(at(&rotated, 2, 6), [0, 255, 0]);

        // Corte de 1×1 mantém só o primeiro pixel da fonte (volta a rotação).
        for _ in 0..3 {
            placement.rotate_cw();
        }
        assert_eq!(placement.rotation(), 0);
        placement.set_crop(0, 0, 1, 1);
        assert_eq!(placement.crop(), Some((0, 0, 1, 1)));
        let cropped = placement.render(&rgb);
        // Três quartos de volta devolvem a caixa 8×4 em (0, 2).
        assert_eq!(at(&cropped, 2, 2), [255, 0, 0]);
        assert_eq!(at(&cropped, 7, 5), [255, 0, 0]);
        assert_eq!(at(&cropped, 0, 0), [0, 0, 0]);
        assert!(placement.summary().contains("corte 1×1"));
        placement.clear_crop();
        assert_eq!(placement.crop(), None);
    }

    #[test]
    fn the_animation_preview_advances_with_each_frame_delay() {
        let delays = [100u8, 50, 50];
        assert_eq!(preview_frame_at(&delays, 0.0), 0);
        assert_eq!(preview_frame_at(&delays, 99.0), 0);
        assert_eq!(preview_frame_at(&delays, 100.0), 1);
        assert_eq!(preview_frame_at(&delays, 150.0), 2);
        // O ciclo volta ao primeiro quadro.
        assert_eq!(preview_frame_at(&delays, 200.0), 0);
        assert_eq!(preview_frame_at(&delays, 350.0), 2);
        assert_eq!(preview_frame_at(&[], 10.0), 0);
    }

    #[test]
    fn the_read_backed_fields_start_unread_instead_of_a_vendor_default() {
        let form = ScreenSimpleForm::default();
        assert!(form.language.is_none(), "idioma não pode nascer em English");
        assert!(form.brightness.is_none(), "brilho não pode nascer em 60");
        assert_eq!(unread_value(), "não lido");
        assert!(read_hint().contains("não lido"));
        assert!(draft_value_note().contains("não lido da placa"));
    }

    #[test]
    fn the_layer_selector_is_pinned_to_the_published_layer_count() {
        let mut form = ScreenForm::default();
        assert_eq!(form.layer, 1);
        form.layer = 4;
        form.clamp_layer(5);
        assert_eq!(form.layer, 4);
        form.clamp_layer(3);
        assert_eq!(form.layer, 3);
        form.layer = 0;
        form.clamp_layer(1);
        assert_eq!(form.layer, 1);
    }

    #[test]
    fn the_widget_commands_are_declared_on_the_screen_itself() {
        let declaration = widget_declaration(false);
        assert!(!declaration.contains("0x"), "{declaration}");
        assert!(declaration.contains("não existe no codec"), "{declaration}");
        let debug = widget_declaration(true);
        assert!(debug.contains("0x22"), "{debug}");
        assert!(debug.contains("0x2A"), "{debug}");
    }

    #[test]
    fn the_animation_form_is_born_with_the_vendor_default_delay() {
        let form = ScreenAnimationForm::default();
        assert_eq!(form.delay_ms, 50, "oledDefaultFrameDelay é 50");
        assert!(!form.playing);
        assert!(form.preview_texture.is_none());
    }
}

/// The "atrás do switch avançado" card must offer the switch as an action and
/// actually flip it: the test paints the page, clicks the button in a real egui
/// pass, and checks the state before/during/after.
#[cfg(test)]
mod advanced_cta_tests {
    use super::*;

    fn collect(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_string(),
                Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, out);
                }
            }
            _ => {}
        }
    }

    fn pass(
        ctx: &egui::Context,
        app: &mut GuiApp,
        events: Vec<egui::Event>,
    ) -> Vec<(String, Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1136.0, 960.0),
            )),
            events,
            ..Default::default()
        };
        ctx.begin_pass(input);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| app.screen_tab(ui));
        let output = ctx.end_pass();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts);
        }
        texts
    }

    #[test]
    fn the_locked_screen_offers_the_advanced_cta_and_the_click_flips_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.debug = false;
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = false;
        let ctx = egui::Context::default();
        app.theme.install(&ctx);

        // ANTES: a CTA existe e o estado está desligado.
        let _ = pass(&ctx, &mut app, Vec::new());
        let texts = pass(&ctx, &mut app, Vec::new());
        let (_, cta_rect) = texts
            .iter()
            .find(|(text, _)| text == "Ligar avançado")
            .map(|(text, rect)| (text.clone(), *rect))
            .expect("a CTA \"Ligar avançado\" não foi pintada");
        assert!(
            texts.iter().any(|(text, _)| text == "Abrir Teclado"),
            "a ação secundária não foi pintada"
        );
        assert!(!app.advanced, "o estado começa desligado");

        // DURANTE: pressão no botão (o estado ainda é o de origem).
        let pos = cta_rect.center();
        let _ = pass(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(!app.advanced, "o clique só vale na soltura");

        // DEPOIS: soltura no mesmo ponto liga o switch.
        let _ = pass(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(app.advanced, "o clique na CTA não ligou o switch");

        // O quadro seguinte já desenha o conteúdo liberado, sem a CTA.
        let texts = pass(&ctx, &mut app, Vec::new());
        assert!(
            !texts.iter().any(|(text, _)| text == "Ligar avançado"),
            "a CTA continuou na tela depois de ligar o switch"
        );
        assert!(
            texts.iter().any(|(text, _)| text == "Imagem na tela"),
            "o conteúdo avançado não apareceu depois do clique"
        );
    }
}

/// Batch parity (spec 23): every key of the `screen.*` fragments resolves
/// in the three locales, without mutating the process-global locale.
#[cfg(test)]
mod screen_i18n_parity {
    use rust_i18n::t;

    const SCREEN_KEYS: [&str; 497] = [
        "artlib.default_name",
        "artlib.error.already_exists",
        "artlib.error.cell_channels",
        "artlib.error.cell_not_rgb",
        "artlib.error.channel_above_255",
        "artlib.error.create_dir",
        "artlib.error.field_missing_or_not_number",
        "artlib.error.format_unknown",
        "artlib.error.frame_cells_count",
        "artlib.error.frame_cells_not_list",
        "artlib.error.frame_delay_out_of_range",
        "artlib.error.frame_layers_not_list",
        "artlib.error.frame_layers_out_of_contract",
        "artlib.error.frames_not_list",
        "artlib.error.frames_out_of_contract",
        "artlib.error.hash_mismatch",
        "artlib.error.hash_missing",
        "artlib.error.list_failed",
        "artlib.error.no_dir",
        "artlib.error.not_work_json",
        "artlib.error.panel_height_too_large",
        "artlib.error.panel_width_too_large",
        "artlib.error.read_failed",
        "artlib.error.root_not_object",
        "artlib.error.schema_mismatch",
        "artlib.error.write_failed",
        "artlib.field.channel",
        "artlib.hex.invalid_digit",
        "artlib.hex.odd_digits",
        "artlib.name_control_chars",
        "artlib.name_empty",
        "artlib.name_too_long",
        "artlib.work.delete_failed",
        "artlib.work.frame_rgb_size",
        "artlib.work.no_frames",
        "artlib.work.pixels_missing",
        "artlib.work.pixels_unreadable",
        "artlib.work.rename_remove_failed",
        "artlib.work.rename_same_file",
        "artlib.work.rename_same_name",
        "artlib.work.too_many_frames",
        "prancheta.format_unknown",
        "prancheta.import.decoder_gif",
        "prancheta.import.decoder_image",
        "prancheta.import.decoder_image_backup",
        "prancheta.import.summary",
        "prancheta.refusal.decode",
        "prancheta.refusal.empty",
        "prancheta.refusal.format_found",
        "prancheta.refusal.frames",
        "prancheta.refusal.too_big",
        "prancheta.refusal.too_large",
        "screen.absent.countdown_reason",
        "screen.absent.loop_reason",
        "screen.absent.play_mode_reason",
        "screen.ack.clear_bad_reply",
        "screen.ack.clear_no_reply",
        "screen.ack.clear_ok",
        "screen.animation.animated_preview_line",
        "screen.animation.board_vs_file",
        "screen.animation.board_vs_frames",
        "screen.animation.cap_would_empty",
        "screen.animation.card_subtitle",
        "screen.animation.card_title",
        "screen.animation.choose_dir_error",
        "screen.animation.choose_file_button",
        "screen.animation.choose_file_hover",
        "screen.animation.choose_folder_button",
        "screen.animation.delay_zero",
        "screen.animation.derived_rate_debug",
        "screen.animation.files_order_line",
        "screen.animation.folder_label",
        "screen.animation.frame_file_line",
        "screen.animation.geometry_line",
        "screen.animation.geometry_mismatch",
        "screen.animation.gif_line",
        "screen.animation.headline_layered",
        "screen.animation.headline_truncated",
        "screen.animation.list_button",
        "screen.animation.list_first",
        "screen.animation.loop_count_debug",
        "screen.animation.loop_mode_debug",
        "screen.animation.no_image_files",
        "screen.animation.origin_files",
        "screen.animation.pages_total_line",
        "screen.animation.pause_preview_button",
        "screen.animation.per_frame_delay_label",
        "screen.animation.planning_status",
        "screen.animation.play_preview_button",
        "screen.animation.preview_hover",
        "screen.animation.send_button",
        "screen.animation.send_hover",
        "screen.animation.set_delay_hover",
        "screen.animation.set_delay_label",
        "screen.animation.set_rate_label",
        "screen.animation.truncate_checkbox",
        "screen.animation.truncate_hover",
        "screen.animation.wait_job_plan",
        "screen.auto_frame.full",
        "screen.auto_frame.needs_two",
        "screen.auto_frame.zero_requested",
        "screen.canvas.apply_work_button",
        "screen.canvas.auto_count_hover",
        "screen.canvas.auto_fill_button",
        "screen.canvas.auto_fill_disabled",
        "screen.canvas.auto_fill_failed",
        "screen.canvas.auto_fill_hover",
        "screen.canvas.auto_filled_note",
        "screen.canvas.auto_frames_button",
        "screen.canvas.auto_frames_disabled",
        "screen.canvas.auto_frames_hover",
        "screen.canvas.auto_generate_failed",
        "screen.canvas.auto_generated_note",
        "screen.canvas.bucket_note",
        "screen.canvas.card_subtitle",
        "screen.canvas.card_title",
        "screen.canvas.choose_import_file",
        "screen.canvas.clear_all_button",
        "screen.canvas.clear_all_confirm_button",
        "screen.canvas.clear_all_hover",
        "screen.canvas.clear_all_question",
        "screen.canvas.debug_note",
        "screen.canvas.debug_note_debug",
        "screen.canvas.delete_all_button",
        "screen.canvas.delete_all_confirm_button",
        "screen.canvas.delete_all_hover",
        "screen.canvas.delete_all_question",
        "screen.canvas.delete_work_confirm_button",
        "screen.canvas.delete_work_question",
        "screen.canvas.description_hint",
        "screen.canvas.empty_work_note",
        "screen.canvas.export_all_button",
        "screen.canvas.export_all_hover",
        "screen.canvas.export_current_button",
        "screen.canvas.export_current_hover",
        "screen.canvas.export_failed_line",
        "screen.canvas.export_label",
        "screen.canvas.export_overwrite_retry",
        "screen.canvas.export_path_hint",
        "screen.canvas.exported_note",
        "screen.canvas.frames_in_layer_line",
        "screen.canvas.generate_label",
        "screen.canvas.import_formats_note",
        "screen.canvas.import_hint",
        "screen.canvas.import_label",
        "screen.canvas.import_split_button",
        "screen.canvas.import_split_hover",
        "screen.canvas.imported_note",
        "screen.canvas.max_frames_hover",
        "screen.canvas.name_hint",
        "screen.canvas.new_name_label",
        "screen.canvas.no_resolution_body",
        "screen.canvas.no_resolution_note",
        "screen.canvas.not_created",
        "screen.canvas.not_created_resolution",
        "screen.canvas.one_frame_note",
        "screen.canvas.paint_hover",
        "screen.canvas.pan_hover_space",
        "screen.canvas.plan_layer_label",
        "screen.canvas.preview_count_toggle",
        "screen.canvas.preview_rate_toggle",
        "screen.canvas.remove_frame_disabled",
        "screen.canvas.rename_confirm_button",
        "screen.canvas.rename_work_button",
        "screen.canvas.resolution_line",
        "screen.canvas.restore_frame_button",
        "screen.canvas.restore_frame_hover",
        "screen.canvas.save_hover",
        "screen.canvas.send_button",
        "screen.canvas.set_delay_label",
        "screen.canvas.uniform_delay_note",
        "screen.canvas.works_dir_line",
        "screen.canvas_error.frames_declared",
        "screen.canvas_error.resolution_invalid",
        "screen.canvas_error.unknown_resolution",
        "screen.canvas_layer.dynamic_hint",
        "screen.canvas_layer.dynamic_label",
        "screen.canvas_layer.static_hint",
        "screen.canvas_layer.static_label",
        "screen.canvas_plan.geometry_mismatch",
        "screen.canvas_plan.no_panel",
        "screen.canvas_plan.origin_frames",
        "screen.canvas_plan.origin_layer",
        "screen.canvas_restore.frame_delay_out_of_range",
        "screen.canvas_restore.frame_rgb_size",
        "screen.canvas_restore.no_frames",
        "screen.canvas_restore.too_many_frames",
        "screen.canvas_work.applied",
        "screen.canvas_work.deleted",
        "screen.canvas_work.geometry_mismatch",
        "screen.canvas_work.no_dir_rename",
        "screen.canvas_work.no_panel_open",
        "screen.canvas_work.no_panel_save",
        "screen.canvas_work.not_created_save",
        "screen.canvas_work.renamed",
        "screen.canvas_work.saved",
        "screen.clock.before_1970",
        "screen.clock.local_convert_failed",
        "screen.common.delay_label",
        "screen.common.description_label",
        "screen.common.layer",
        "screen.common.name_label",
        "screen.common.no_board",
        "screen.common.wait_current_work",
        "screen.countdown.declaration",
        "screen.countdown.subtitle",
        "screen.countdown.title",
        "screen.debug.app_path_note",
        "screen.debug.confidence_line",
        "screen.delay_ceiling_note.text",
        "screen.export.already_exists",
        "screen.export.frame_missing",
        "screen.export.inconsistent_size",
        "screen.export.io_failed",
        "screen.export.not_png",
        "screen.export.partial",
        "screen.format.rgb565_label",
        "screen.format.rgb888_label",
        "screen.fps.not_a_rate",
        "screen.fps.out_of_range",
        "screen.frame_add_button",
        "screen.frame_clear_button",
        "screen.frame_delay.out_of_range",
        "screen.frame_duplicate_button",
        "screen.frame_move_back_hover",
        "screen.frame_move_forward_hover",
        "screen.frame_remove_button",
        "screen.gate.body",
        "screen.gate.enable_button",
        "screen.gate.footnote",
        "screen.gate.open_keyboard_button",
        "screen.gate.open_keyboard_hover",
        "screen.gate.screen_behind_advanced",
        "screen.gate.subtitle",
        "screen.gate.title",
        "screen.gif.decoder_read_other",
        "screen.gif.not_gif",
        "screen.header_field.ck_meaning",
        "screen.header_field.cmd_meaning",
        "screen.header_field.delay_meaning",
        "screen.header_field.delay_name",
        "screen.header_field.frame_meaning",
        "screen.header_field.frame_name",
        "screen.header_field.len_meaning",
        "screen.header_field.page_meaning",
        "screen.header_field.page_name",
        "screen.header_field.total_meaning",
        "screen.history.redone",
        "screen.history.stack_note",
        "screen.history.undone",
        "screen.image.adjust_label",
        "screen.image.canvas_hover",
        "screen.image.card_subtitle_debug",
        "screen.image.card_title",
        "screen.image.choose_button",
        "screen.image.choose_file_error",
        "screen.image.choose_hover",
        "screen.image.chosen_format_line",
        "screen.image.crop_label",
        "screen.image.crop_reset_button",
        "screen.image.decoding_status",
        "screen.image.dimensions_line",
        "screen.image.file_label",
        "screen.image.fit_button",
        "screen.image.fit_hover",
        "screen.image.job_busy",
        "screen.image.layer_published_of",
        "screen.image.load_button",
        "screen.image.load_file_first",
        "screen.image.mirror_h_button",
        "screen.image.mirror_h_hover",
        "screen.image.mirror_v_button",
        "screen.image.mirror_v_hover",
        "screen.image.no_dimensions",
        "screen.image.no_path_chosen",
        "screen.image.pages_debug_line",
        "screen.image.path_changed",
        "screen.image.positioned_origin",
        "screen.image.rgb888_debug_note",
        "screen.image.rotate_button",
        "screen.image.rotate_hover",
        "screen.image.send_button",
        "screen.image.send_hover",
        "screen.image.size_on_screen_label",
        "screen.image.text_layer_absent_note",
        "screen.image.vendor_format_note",
        "screen.image.wait_job_decode",
        "screen.image_error.overflow",
        "screen.image_error.pixels_too_many",
        "screen.image_error.side_too_large",
        "screen.import.refused_line",
        "screen.import_error.empty",
        "screen.import_error.index_out_of_range",
        "screen.import_error.name_too_long",
        "screen.language.chinese",
        "screen.language.english",
        "screen.language.japanese",
        "screen.last_send.confirmed",
        "screen.last_send.debug_line",
        "screen.last_send.failed",
        "screen.last_send.landed",
        "screen.last_send.simulated",
        "screen.last_send.title",
        "screen.last_send.unconfirmed",
        "screen.layer_error.no_frames",
        "screen.layer_wire_note.text",
        "screen.layer_wire_note.text_debug",
        "screen.load.gif_no_frame",
        "screen.load.header_mismatch",
        "screen.no_screen.for_board",
        "screen.no_screen.measured_subtitle",
        "screen.no_screen.paragraph",
        "screen.no_screen.paragraph_debug_tail",
        "screen.no_screen.pill",
        "screen.no_screen.reason",
        "screen.no_screen.reason_silent",
        "screen.payload.mismatch",
        "screen.perkey.action_erase",
        "screen.perkey.action_paint",
        "screen.perkey.add_frame_hover",
        "screen.perkey.add_layer_button",
        "screen.perkey.add_layer_hover",
        "screen.perkey.card_subtitle",
        "screen.perkey.card_title",
        "screen.perkey.choose_import_file",
        "screen.perkey.clear_layer_button",
        "screen.perkey.description_hint",
        "screen.perkey.drag_hint",
        "screen.perkey.duplicate_hover",
        "screen.perkey.erase_key_button",
        "screen.perkey.frame_ceiling_error",
        "screen.perkey.grid_hover",
        "screen.perkey.hide_layer_button",
        "screen.perkey.import_button",
        "screen.perkey.import_hint",
        "screen.perkey.import_hover",
        "screen.perkey.import_label",
        "screen.perkey.last_saved_line",
        "screen.perkey.layer_hidden",
        "screen.perkey.layer_tab",
        "screen.perkey.name_hint",
        "screen.perkey.no_key_selected",
        "screen.perkey.no_panel_body",
        "screen.perkey.one_frame_note",
        "screen.perkey.open_work_button",
        "screen.perkey.panel_frame_cap_hover",
        "screen.perkey.panel_line",
        "screen.perkey.panel_line_debug",
        "screen.perkey.per_layer_debug",
        "screen.perkey.preview_line",
        "screen.perkey.remove_frame_disabled",
        "screen.perkey.remove_layer_button",
        "screen.perkey.remove_layer_disabled",
        "screen.perkey.save_hover",
        "screen.perkey.selected_key_line",
        "screen.perkey.send_button",
        "screen.perkey.show_layer_button",
        "screen.perkey.tool_label",
        "screen.perkey.works_dir_line",
        "screen.placement.crop",
        "screen.placement.mirrored_h",
        "screen.placement.mirrored_hv",
        "screen.placement.mirrored_v",
        "screen.placement.on_screen",
        "screen.placement.rotated",
        "screen.plan.animation_headline",
        "screen.plan.codec_refused_animation",
        "screen.plan.codec_refused_image",
        "screen.plan.frame_delay_zero",
        "screen.plan.frame_rgb_size",
        "screen.plan.no_frames",
        "screen.plan.rgb_size_mismatch",
        "screen.plan.static_headline",
        "screen.plan.static_headline_layered",
        "screen.plan.too_many_frames",
        "screen.plan_error.canceled_display",
        "screen.plan_error.canceled_message",
        "screen.plan_line.cadence",
        "screen.plan_line.format",
        "screen.plan_line.frames",
        "screen.plan_line.headline",
        "screen.plan_line.middle_pages",
        "screen.plan_line.origin",
        "screen.plan_line.pages",
        "screen.plan_line.panel",
        "screen.playback.card_subtitle_debug",
        "screen.playback.card_title",
        "screen.playback.countdown_prefix",
        "screen.playback.derived_rate_debug",
        "screen.playback.frame_rate_label",
        "screen.playback.header_byte",
        "screen.playback.header_caption",
        "screen.playback.header_field",
        "screen.playback.header_meaning",
        "screen.playback.mode_label",
        "screen.playback.mode_loop_note",
        "screen.playback.mode_note",
        "screen.playback.rate_line_short",
        "screen.playback.rate_toggle_hover",
        "screen.playback.sync_button",
        "screen.playback.sync_hover",
        "screen.playback.sync_hover_debug",
        "screen.playback.sync_note_debug",
        "screen.preview.draft_note_debug",
        "screen.preview.failed",
        "screen.preview.frame_caption",
        "screen.preview.frame_caption_short",
        "screen.preview.frame_of",
        "screen.preview.loaded_image",
        "screen.preview.no_panel",
        "screen.preview.rate_line",
        "screen.preview.word",
        "screen.profile.dimensions_out_of_contract",
        "screen.profile.geometry_not_published",
        "screen.rate.hidden_line",
        "screen.rate.hide",
        "screen.rate.line",
        "screen.rate.show",
        "screen.read.brightness_failed",
        "screen.read.byte_failed",
        "screen.read.language_failed",
        "screen.redo.button",
        "screen.sample.frame_page_label",
        "screen.sample.page_label",
        "screen.send.busy_button",
        "screen.send.sending_status",
        "screen.send.sheet_mounted",
        "screen.send.wait_current_send",
        "screen.set_timing.line",
        "screen.simple.brightness_error",
        "screen.simple.brightness_headline",
        "screen.simple.brightness_out_of_range",
        "screen.simple.card_subtitle_debug",
        "screen.simple.card_title",
        "screen.simple.choose_value_first",
        "screen.simple.clear_headline",
        "screen.simple.clear_hover",
        "screen.simple.clear_sub",
        "screen.simple.clear_sub_debug",
        "screen.simple.clock_headline",
        "screen.simple.clock_hover",
        "screen.simple.clock_sub",
        "screen.simple.clock_sub_debug",
        "screen.simple.command_brightness",
        "screen.simple.command_clear",
        "screen.simple.command_clock",
        "screen.simple.command_effect",
        "screen.simple.command_language",
        "screen.simple.demo_read_note",
        "screen.simple.draft_note",
        "screen.simple.effect_headline",
        "screen.simple.effect_sub",
        "screen.simple.effect_sub_debug",
        "screen.simple.intro",
        "screen.simple.language_error",
        "screen.simple.language_headline",
        "screen.simple.origin_one_frame",
        "screen.simple.read_button",
        "screen.simple.read_failed_line",
        "screen.simple.read_from_board",
        "screen.simple.read_hint",
        "screen.simple.read_hover",
        "screen.simple.sample_one_frame",
        "screen.simple.send_brightness_button",
        "screen.simple.send_clear_button",
        "screen.simple.send_clock_button",
        "screen.simple.send_effect_button",
        "screen.simple.send_language_button",
        "screen.simple.unread",
        "screen.simple.wait_job_read",
        "screen.sync.section_name",
        "screen.sync.section_name_short",
        "screen.tab.select_board_note",
        "screen.tab.title",
        "screen.tool.brush",
        "screen.tool.bucket",
        "screen.tool.eraser",
        "screen.truncate_note.over_cap",
        "screen.truncate_note.within_cap",
        "screen.undo.button",
        "screen.undo.hover",
        "screen.unverified_warning",
        "screen.widget.declaration",
        "screen.widget.declaration_debug",
        "screen.work.apply_hover",
        "screen.work.delete_button",
        "screen.work.entry_line",
        "screen.work.refresh_button",
        "screen.work.save_button",
        "screen.works.geometry_mismatch",
        "screen.works.loaded",
        "screen.works.name_required",
        "screen.works.no_dir_list",
        "screen.works.no_dir_save",
        "screen.works.no_panel_edit",
        "screen.works.no_panel_geometry",
        "screen.works.saved"
    ];

    #[test]
    fn every_screen_key_resolves_in_all_three_locales() {
        crate::i18n::prime_backend();
        use rust_i18n::Backend as _;
        let mut missing: Vec<String> = Vec::new();
        for locale in crate::i18n::Locale::ALL {
            for key in SCREEN_KEYS {
                let value = t!(key.to_string(), locale = locale.as_str());
                // The compile-time fallback (pt-BR) would mask a key missing
                // from any locale, so parity also asks the backend directly,
                // with no fallback chain (spec 18, rule 7).
                let direct = crate::_RUST_I18N_BACKEND.translate(locale.as_str(), key);
                if value.is_empty() || value.as_ref() == key || direct.map_or(true, str::is_empty) {
                    missing.push(format!("{}:{key}", locale.as_str()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "chaves do lote screen sem tradução em todos os locales: {missing:?}"
        );
    }

    /// The clear-ack contract (spec 23): in every locale the positive line
    /// starts with the language-independent ack bytes and the failure lines
    /// do not, so `screen_note_fields` can decide on the prefix alone.
    #[test]
    fn the_clear_ack_prefix_holds_in_every_locale() {
        crate::i18n::prime_backend();
        for locale in crate::i18n::Locale::ALL {
            let name = locale.as_str();
            let ok = t!("screen.ack.clear_ok", locale = name).into_owned();
            assert!(
                crate::screen::clear_ack_confirmed(&ok),
                "{name}: a linha de sucesso perdeu o prefixo do ack: {ok}"
            );
            let bad = t!(
                "screen.ack.clear_bad_reply",
                locale = name,
                reply = "00 11"
            )
            .into_owned();
            assert!(
                !crate::screen::clear_ack_confirmed(&bad),
                "{name}: a linha de falha virou sucesso: {bad}"
            );
            let none = t!(
                "screen.ack.clear_no_reply",
                locale = name,
                error = "timeout"
            )
            .into_owned();
            assert!(
                !crate::screen::clear_ack_confirmed(&none),
                "{name}: sem resposta virou sucesso: {none}"
            );
        }
    }
}
