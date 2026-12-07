//! Prancheta de pixels da TELA — distinta da grade de LEDs do editor por tecla.
//!
//! O editor por tecla ([`crate::perkey`]) pinta *teclas* na grade medida: um
//! retângulo por keycap. Esta prancheta pinta **pixels** na resolução que o
//! catálogo da placa publica (320×172, 240×240, 394×142): pincel, borracha,
//! balde, seleção de quadro e navegação de quadros, como a prancheta da aba
//! Light/Device Screen do fornecedor.
//!
//! Duas regras de honestidade, as mesmas do resto da aba Tela:
//!
//! * **resolução só do registro**: [`ScreenCanvas::from_panel`] recebe o painel
//!   que a placa declara. Sem painel publicado não existe canvas — a tela diz
//!   que a resolução não é conhecida em vez de desenhar em 320×172 por conta
//!   própria;
//! * **nada no fio sem confirmação**: [`ScreenCanvas::plan`] monta o
//!   [`ScreenPlan`] do encoder de imagem que já existe; quem envia é o diálogo
//!   de sempre. A prancheta nunca abre HID.
//!
//! O balde preenche a região contígua da mesma cor, o quadro nunca fica sem
//! pixels (limpar devolve preto) e a arte nunca fica sem quadro: "limpar todos"
//! passa por [`ClearAllGuard`], que só limpa depois de armado.

use std::path::Path;

use rust_i18n::t;

use crate::prancheta_import::{ImportRefusal, ImportedFrame};
use crate::screen::{self, PixelFormat, ScreenPanel, ScreenPlan};

/// Atraso mínimo de um quadro (0 no fio significa imagem estática).
pub const MIN_DELAY_MS: u8 = 1;
/// Maior atraso que o byte do frame aceita.
pub const MAX_DELAY_MS: u8 = 255;
/// Atraso com que um quadro novo nasce.
pub const DEFAULT_DELAY_MS: u8 = 50;
/// Teto de quadros da prancheta (o painel publica 50; 64 dá margem).
pub const MAX_FRAMES: usize = 64;
/// Limite de caracteres do nome de uma obra de tela: o mesmo do
/// [`crate::screen_artlib`] (48), para o import não aceitar um nome que o
/// salvamento recusaria depois.
pub const MAX_WORK_NAME_CHARS: usize = crate::screen_artlib::MAX_NAME_CHARS;
/// Teto de pixels de um quadro, o mesmo do importador de tela.
pub const MAX_PIXELS: u64 = 4_000_000;
/// Nenhum lado acima disto.
pub const MAX_SIDE: u32 = 8_192;
/// O aviso que continua em toda a aba Tela.
pub const UNVERIFIED_WARNING: &str = "não verificado em hardware";

/// A file stem for the PNG export: letters, digits, `-` and `_` survive; every
/// other run becomes `-`. An empty name falls back to `prancheta`, so an
/// untitled draft still exports to a predictable file instead of `.png`.
pub fn export_file_stem(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            out.push(character);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "prancheta".to_string()
    } else {
        trimmed.to_string()
    }
}

/// O que o clique/arrasto faz na prancheta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Pinta a cor escolhida no pixel.
    #[default]
    Brush,
    /// Devolve o pixel a preto (o painel apagado).
    Eraser,
    /// Preenche a região contígua da mesma cor.
    Bucket,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Brush, Tool::Eraser, Tool::Bucket];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Brush => "Pincel",
            Tool::Eraser => "Borracha",
            Tool::Bucket => "Balde",
        }
    }

    /// Localized form of [`Tool::label`] for the screen.
    pub fn label_localized(self) -> String {
        match self {
            Tool::Brush => t!("screen.tool.brush").into_owned(),
            Tool::Eraser => t!("screen.tool.eraser").into_owned(),
            Tool::Bucket => t!("screen.tool.bucket").into_owned(),
        }
    }
}

/// Por que a prancheta não pôde ser criada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasError {
    /// A placa não publica resolução de tela: não se desenha nada.
    UnknownResolution,
    /// Geometria recusada por zero, lado grande ou pixels demais.
    Resolution { width: u32, height: u32 },
    /// O painel declara mais quadros do que a prancheta guarda.
    Frames { frames: usize, max: usize },
}

impl std::fmt::Display for CanvasError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CanvasError::UnknownResolution => write!(
                formatter,
                "{}",
                t!("screen.canvas_error.unknown_resolution")
            ),
            CanvasError::Resolution { width, height } => write!(
                formatter,
                "{}",
                t!(
                    "screen.canvas_error.resolution_invalid",
                    width = width,
                    height = height,
                    max_side = MAX_SIDE,
                    max_pixels = MAX_PIXELS
                )
            ),
            CanvasError::Frames { frames, max } => write!(
                formatter,
                "{}",
                t!(
                    "screen.canvas_error.frames_declared",
                    frames = frames,
                    max = max
                )
            ),
        }
    }
}

impl std::error::Error for CanvasError {}

/// Um quadro pintado: RGB de 3 bytes por pixel, linha a linha, e o atraso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasFrame {
    /// `width * height * 3` bytes, RGB, sem padding.
    pub pixels: Vec<u8>,
    /// Atraso em ms, sempre `1..=255`.
    pub delay_ms: u8,
}

impl CanvasFrame {
    pub fn blank(width: u16, height: u16) -> Self {
        Self {
            pixels: vec![0u8; usize::from(width) * usize::from(height) * 3],
            delay_ms: DEFAULT_DELAY_MS,
        }
    }
}

/// Retrato serializável de um quadro (pixels crus + atraso).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasFrameSnapshot {
    pub pixels: Vec<u8>,
    pub delay_ms: u8,
}

/// Retrato serializável da prancheta inteira.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasSnapshot {
    pub frames: Vec<CanvasFrameSnapshot>,
}

/// Confirmação de "limpar todos os quadros".
///
/// O botão só arma; a limpeza exige um segundo gesto. Sem isso, um clique
/// acidental apagaria a obra inteira.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClearAllGuard {
    armed: bool,
}

impl ClearAllGuard {
    pub fn new() -> Self {
        Self { armed: false }
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    pub fn arm(&mut self) {
        self.armed = true;
    }

    pub fn cancel(&mut self) {
        self.armed = false;
    }

    /// Consome a armação; `true` quando a limpeza pode acontecer.
    fn take(&mut self) -> bool {
        let armed = self.armed;
        self.armed = false;
        armed
    }
}

/// Por que o preenchimento/geração automática de quadros não produziu nada.
///
/// Erros tipados, como o resto da prancheta: a UI mostra o motivo e nunca
/// inventa um quadro vazio para "funcionar".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoFrameError {
    /// O auto-preencher precisa de um quadro seguinte; gerar animação, de dois.
    NeedsTwoFrames,
    /// A prancheta já está no teto de [`MAX_FRAMES`].
    Full,
    /// Gerar zero quadros não é um pedido válido.
    ZeroRequested,
}

impl std::fmt::Display for AutoFrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AutoFrameError::NeedsTwoFrames => write!(
                formatter,
                "{}",
                t!("screen.auto_frame.needs_two")
            ),
            AutoFrameError::Full => {
                write!(
                    formatter,
                    "{}",
                    t!("screen.auto_frame.full", max = MAX_FRAMES)
                )
            }
            AutoFrameError::ZeroRequested => {
                write!(formatter, "{}", t!("screen.auto_frame.zero_requested"))
            }
        }
    }
}

impl std::error::Error for AutoFrameError {}

/// Mistura dois quadros pixel a pixel (`t` em `0..=1`) e mantém o atraso do
/// primeiro. Não muda nenhum dos originais.
fn interpolate_at(left: &CanvasFrame, right: &CanvasFrame, t: f64) -> CanvasFrame {
    let len = left.pixels.len().min(right.pixels.len());
    let t = t.clamp(0.0, 1.0);
    let mut pixels = Vec::with_capacity(left.pixels.len());
    for index in 0..len {
        let a = f64::from(left.pixels[index]);
        let b = f64::from(right.pixels[index]);
        pixels.push((a + (b - a) * t).round().clamp(0.0, 255.0) as u8);
    }
    // Comprimentos diferentes não acontecem entre quadros da mesma prancheta,
    // mas se acontecerem o resto fica preto em vez de cortar a imagem.
    pixels.resize(left.pixels.len().max(right.pixels.len()), 0);
    CanvasFrame {
        pixels,
        delay_ms: left.delay_ms,
    }
}

/// O ponto médio entre dois quadros: o quadro que "auto-preencher" insere.
fn interpolate_frames(left: &CanvasFrame, right: &CanvasFrame) -> CanvasFrame {
    interpolate_at(left, right, 0.5)
}

/// O que a prévia mostra abaixo do quadro: taxa e contagem, cada uma ligável.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewInfo {
    pub show_rate: bool,
    pub show_count: bool,
}

impl Default for PreviewInfo {
    fn default() -> Self {
        Self {
            show_rate: true,
            show_count: true,
        }
    }
}

impl PreviewInfo {
    pub fn toggle_rate(&mut self) {
        self.show_rate = !self.show_rate;
    }

    pub fn toggle_count(&mut self) {
        self.show_count = !self.show_count;
    }

    /// A linha da prévia, respeitando os dois interruptores.
    pub fn label(&self, index: usize, total: usize, delay_ms: u8) -> String {
        let mut parts = Vec::new();
        if self.show_count {
            parts.push(
                t!(
                    "screen.preview.frame_of",
                    index = index + 1,
                    total = total.max(1)
                )
                .into_owned(),
            );
        }
        if self.show_rate {
            parts.push(
                t!(
                    "screen.preview.rate_line",
                    fps = format!("{:.1}", screen::fps_from_delay(delay_ms)),
                    delay = delay_ms
                )
                .into_owned(),
            );
        }
        if parts.is_empty() {
            t!("screen.preview.word").into_owned()
        } else {
            parts.join(" · ")
        }
    }
}

/// A camada da prancheta, como o fornecedor a nomeia: `静态图层` (uma imagem
/// parada) e `动态图层` (a sequência animada).
///
/// A camada escolhe **o que sai no plano**, não um segundo buffer: a estática
/// usa o primeiro quadro, a dinâmica usa a sequência inteira. Por isso não
/// existe "desenhar na camada X" separado — o mesmo rascunho alimenta as duas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CanvasLayer {
    /// `静态图层`: o quadro 1 vai como imagem, sem animação.
    #[default]
    Static,
    /// `动态图层`: todos os quadros, com o atraso de cada um.
    Dynamic,
}

impl CanvasLayer {
    pub const ALL: [CanvasLayer; 2] = [CanvasLayer::Static, CanvasLayer::Dynamic];

    pub fn label(self) -> &'static str {
        match self {
            CanvasLayer::Static => "Estática",
            CanvasLayer::Dynamic => "Dinâmica",
        }
    }

    /// Localized form of [`CanvasLayer::label`] for the screen.
    pub fn label_localized(self) -> String {
        match self {
            CanvasLayer::Static => t!("screen.canvas_layer.static_label").into_owned(),
            CanvasLayer::Dynamic => t!("screen.canvas_layer.dynamic_label").into_owned(),
        }
    }

    pub fn vendor_label(self) -> &'static str {
        match self {
            CanvasLayer::Static => "静态图层",
            CanvasLayer::Dynamic => "动态图层",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            CanvasLayer::Static => {
                "uma imagem parada: só o quadro 1 vai no plano; o atraso não vale"
            }
            CanvasLayer::Dynamic => {
                "a sequência inteira, com o atraso de cada quadro; exige ao menos dois quadros"
            }
        }
    }

    /// Localized form of [`CanvasLayer::hint`] for the screen.
    pub fn hint_localized(self) -> String {
        match self {
            CanvasLayer::Static => t!("screen.canvas_layer.static_hint").into_owned(),
            CanvasLayer::Dynamic => t!("screen.canvas_layer.dynamic_hint").into_owned(),
        }
    }
}

/// Por que uma camada não tem dados de quadro para mostrar ou enviar.
///
/// A recusa é própria da prancheta: sem quadro nenhum ela não inventa um quadro
/// preto para "funcionar". Com um quadro só, a camada dinâmica não recusa — o
/// encoder já manda isso como imagem estática, e a tela diz que vai assim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerError {
    /// "Apagar todos os quadros" deixou a obra sem quadro.
    NoFrames { layer: CanvasLayer },
}

impl std::fmt::Display for LayerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayerError::NoFrames { layer } => write!(
                formatter,
                "{}",
                t!(
                    "screen.layer_error.no_frames",
                    layer = layer.label_localized()
                )
            ),
        }
    }
}

impl std::error::Error for LayerError {}

/// Confirmação de "apagar todos os quadros" — gesto próprio, separado do
/// "limpar todos", que apaga os pixels e mantém um quadro.
///
/// Dois tipos distintos de propósito: um guarda armado para limpar não serve
/// para apagar a obra inteira, e o inverso também não.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteAllGuard {
    armed: bool,
}

impl DeleteAllGuard {
    pub fn new() -> Self {
        Self { armed: false }
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    pub fn arm(&mut self) {
        self.armed = true;
    }

    pub fn cancel(&mut self) {
        self.armed = false;
    }

    fn take(&mut self) -> bool {
        let armed = self.armed;
        self.armed = false;
        armed
    }
}

/// Por que a importação de arquivo foi recusada, sem pintar nada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenImportError {
    /// O decodificador recusou formato, tamanho ou bytes.
    Refused(ImportRefusal),
    /// O arquivo tem mais quadros do que a prancheta guarda.
    Frames { frames: usize, max: usize },
    /// Nenhum quadro para pintar.
    Empty,
    /// Nome da obra acima do limite (o mesmo do `screen_artlib`).
    Name { chars: usize, max: usize },
    /// Índice de quadro fora da faixa que a prancheta tem.
    Index { index: usize, frames: usize },
}

impl std::fmt::Display for ScreenImportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScreenImportError::Refused(refusal) => write!(formatter, "{refusal}"),
            ScreenImportError::Frames { frames, max } => write!(
                formatter,
                "{}",
                t!("prancheta.refusal.frames", frames = frames, max = max)
            ),
            ScreenImportError::Empty => {
                write!(formatter, "{}", t!("screen.import_error.empty"))
            }
            ScreenImportError::Name { chars, max } => write!(
                formatter,
                "{}",
                t!(
                    "screen.import_error.name_too_long",
                    chars = chars,
                    max = max
                )
            ),
            ScreenImportError::Index { index, frames } => write!(
                formatter,
                "{}",
                t!(
                    "screen.import_error.index_out_of_range",
                    index = index,
                    frames = frames
                )
            ),
        }
    }
}

impl std::error::Error for ScreenImportError {}

/// Why a PNG export was refused, without painting or writing anything else.
///
/// Typed so the screen can tell "already exists" (arm the overwrite gesture)
/// from the other refusals without matching on the localized display text:
/// the arm/confirm flow must work in every locale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportPngError {
    /// The path does not carry a `.png` extension.
    NotPng(std::path::PathBuf),
    /// The path exists and `overwrite` was not armed.
    AlreadyExists(std::path::PathBuf),
    /// No frame at this 1-based index.
    FrameMissing(usize),
    /// The frame buffer does not match the panel size.
    InconsistentSize,
    /// The image encoder refused the destination (preformatted `path: error`).
    Io(String),
    /// A multi-frame export stopped here; `written` frames already went out.
    Partial {
        frame: usize,
        written: usize,
        source: Box<ExportPngError>,
    },
    /// There is no sketch to export from.
    NoCanvas,
}

impl ExportPngError {
    /// `true` when the refusal is the overwrite guard, directly or wrapped as
    /// the frame where a multi-frame export stopped.
    pub fn is_already_exists(&self) -> bool {
        match self {
            ExportPngError::AlreadyExists(_) => true,
            ExportPngError::Partial { source, .. } => source.is_already_exists(),
            _ => false,
        }
    }
}

impl std::fmt::Display for ExportPngError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportPngError::NotPng(path) => write!(
                formatter,
                "{}",
                t!(
                    "screen.export.not_png",
                    path = path.display().to_string()
                )
            ),
            ExportPngError::AlreadyExists(path) => write!(
                formatter,
                "{}",
                t!(
                    "screen.export.already_exists",
                    path = path.display().to_string()
                )
            ),
            ExportPngError::FrameMissing(frame) => write!(
                formatter,
                "{}",
                t!("screen.export.frame_missing", frame = frame)
            ),
            ExportPngError::InconsistentSize => {
                write!(formatter, "{}", t!("screen.export.inconsistent_size"))
            }
            ExportPngError::Io(message) => {
                write!(formatter, "{}", t!("screen.export.io_failed", error = message))
            }
            ExportPngError::Partial {
                frame,
                written,
                source,
            } => write!(
                formatter,
                "{}",
                t!(
                    "screen.export.partial",
                    frame = frame,
                    error = source.to_string(),
                    written = written
                )
            ),
            ExportPngError::NoCanvas => {
                write!(formatter, "{}", t!("screen.canvas.not_created"))
            }
        }
    }
}

impl std::error::Error for ExportPngError {}

/// Valida o nome de uma obra de tela pelo mesmo limite do `screen_artlib`
/// (48 caracteres, sem linha em branco). Nome vazio também é recusado aqui:
/// quem ainda não nomeou a obra não chama esta função.
pub fn check_work_name(name: &str) -> Result<(), ScreenImportError> {
    let chars = name.chars().count();
    if name.trim().is_empty() {
        return Err(ScreenImportError::Name {
            chars: 0,
            max: MAX_WORK_NAME_CHARS,
        });
    }
    crate::screen_artlib::validate_name(name).map_err(|_| ScreenImportError::Name {
        chars,
        max: MAX_WORK_NAME_CHARS,
    })
}

/// A prancheta: geometria publicada, quadros e o quadro em edição.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenCanvas {
    width: u16,
    height: u16,
    max_frames: usize,
    frames: Vec<CanvasFrame>,
    current: usize,
    /// Retrato de antes de "limpar todos"/"apagar todos", para o botão
    /// "Restaurar quadro". `None` = nunca houve limpeza nesta obra.
    last_clear: Option<CanvasSnapshot>,
}

impl ScreenCanvas {
    /// Cria a prancheta a partir do painel que a placa publica.
    ///
    /// `None` é o estado honesto de resolução desconhecida: nenhum bitmap é
    /// alocado e a tela explica o motivo. É o único construtor público — não
    /// existe `new(320, 172)` que fabrique uma geometria sem o registro.
    pub fn from_panel(panel: Option<ScreenPanel>) -> Result<Self, CanvasError> {
        let Some(panel) = panel else {
            return Err(CanvasError::UnknownResolution);
        };
        let width = u32::from(panel.width);
        let height = u32::from(panel.height);
        let pixels = u64::from(width).saturating_mul(u64::from(height));
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || pixels > MAX_PIXELS {
            return Err(CanvasError::Resolution { width, height });
        }
        let max_frames = usize::from(panel.max_frames).min(MAX_FRAMES);
        if max_frames == 0 {
            return Err(CanvasError::Frames { frames: 0, max: MAX_FRAMES });
        }
        Ok(Self {
            width: panel.width,
            height: panel.height,
            max_frames,
            frames: vec![CanvasFrame::blank(panel.width, panel.height)],
            current: 0,
            last_clear: None,
        })
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// "Apagar todos os quadros" pode deixar a obra sem quadro: é a recusa da
    /// camada ([`LayerError::NoFrames`]) que diz o que fazer, nunca um quadro
    /// preto inventado.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn selected(&self) -> usize {
        self.current
    }

    pub fn frames(&self) -> &[CanvasFrame] {
        &self.frames
    }

    /// Quadro em edição. Só chame com a obra não vazia (`is_empty`/`frame_at`).
    pub fn current(&self) -> &CanvasFrame {
        &self.frames[self.current]
    }

    /// Índice do quadro em edição; fora da faixa é preso ao último. Obra vazia
    /// fica em 0 sem inventar quadro.
    pub fn select(&mut self, index: usize) {
        if self.frames.is_empty() {
            self.current = 0;
            return;
        }
        self.current = index.min(self.frames.len() - 1);
    }

    /// Quadro por índice, com recusa tipada em vez de pânico — é o que a faixa
    /// de seleção usa depois de "apagar todos".
    pub fn frame_at(&self, index: usize) -> Result<&CanvasFrame, ScreenImportError> {
        self.frames
            .get(index)
            .ok_or(ScreenImportError::Index {
                index,
                frames: self.frames.len(),
            })
    }

    fn pixel_at(&self, x: u32, y: u32) -> Option<usize> {
        if x >= u32::from(self.width) || y >= u32::from(self.height) {
            return None;
        }
        Some((y as usize * usize::from(self.width) + x as usize) * 3)
    }

    /// Pinta um pixel da camada única. `false` fora da tela (ou obra vazia).
    pub fn paint(&mut self, x: u32, y: u32, color: [u8; 3]) -> bool {
        let Some(at) = self.pixel_at(x, y) else {
            return false;
        };
        let Some(frame) = self.frames.get_mut(self.current) else {
            return false;
        };
        frame.pixels[at..at + 3].copy_from_slice(&color);
        true
    }

    /// Apaga um pixel (preto, o painel apagado). `false` fora da tela.
    pub fn erase(&mut self, x: u32, y: u32) -> bool {
        self.paint(x, y, [0, 0, 0])
    }

    fn color_at(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        let at = self.pixel_at(x, y)?;
        let pixels = &self.frames.get(self.current)?.pixels;
        Some([pixels[at], pixels[at + 1], pixels[at + 2]])
    }

    /// Balde: preenche a região contígua que tem exatamente a cor do pixel
    /// clicado. Cor igual à nova não muda nada (`false`). Fora da tela também.
    pub fn bucket_fill(&mut self, x: u32, y: u32, color: [u8; 3]) -> bool {
        if self.frames.is_empty() {
            return false;
        }
        let Some(target) = self.color_at(x, y) else {
            return false;
        };
        if target == color {
            return false;
        }
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let mut visited = vec![false; width * height];
        let mut stack = vec![(x as usize, y as usize)];
        let mut changed = false;
        while let Some((cx, cy)) = stack.pop() {
            let index = cy * width + cx;
            if visited[index] {
                continue;
            }
            visited[index] = true;
            let at = index * 3;
            let pixels = &self.frames[self.current].pixels;
            if pixels[at..at + 3] != target {
                continue;
            }
            let frame = &mut self.frames[self.current];
            frame.pixels[at..at + 3].copy_from_slice(&color);
            changed = true;
            if cx > 0 {
                stack.push((cx - 1, cy));
            }
            if cx + 1 < width {
                stack.push((cx + 1, cy));
            }
            if cy > 0 {
                stack.push((cx, cy - 1));
            }
            if cy + 1 < height {
                stack.push((cx, cy + 1));
            }
        }
        changed
    }

    /// Aplica a ferramenta a um pixel (o balde só no clique, não no arrasto).
    pub fn apply(&mut self, tool: Tool, x: u32, y: u32, color: [u8; 3]) -> bool {
        match tool {
            Tool::Brush => self.paint(x, y, color),
            Tool::Eraser => self.erase(x, y),
            Tool::Bucket => self.bucket_fill(x, y, color),
        }
    }

    /// Pinta (ou apaga) a linha entre dois pixels, para o arrasto não deixar
    /// buracos quando o ponteiro pula.
    pub fn stroke_line(
        &mut self,
        tool: Tool,
        from: (u32, u32),
        to: (u32, u32),
        color: [u8; 3],
    ) -> usize {
        if matches!(tool, Tool::Bucket) {
            return usize::from(self.apply(tool, to.0, to.1, color));
        }
        let (mut x0, mut y0) = (i64::from(from.0), i64::from(from.1));
        let (x1, y1) = (i64::from(to.0), i64::from(to.1));
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut error = dx + dy;
        let mut painted = 0;
        loop {
            if x0 >= 0 && y0 >= 0 {
                if self.apply(tool, x0 as u32, y0 as u32, color) {
                    painted += 1;
                }
            }
            if x0 == x1 && y0 == y1 {
                break;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x0 += sx;
            }
            if twice <= dx {
                error += dx;
                y0 += sy;
            }
        }
        painted
    }

    /// Quadro novo apagado logo depois do atual, selecionado. `None` no teto.
    pub fn add_frame(&mut self) -> Option<usize> {
        if self.frames.len() >= self.max_frames {
            return None;
        }
        // Obra apagada: o primeiro quadro volta no índice 0.
        if self.frames.is_empty() {
            self.frames.push(CanvasFrame::blank(self.width, self.height));
            self.current = 0;
            return Some(0);
        }
        let at = self.current + 1;
        self.frames
            .insert(at, CanvasFrame::blank(self.width, self.height));
        self.current = at;
        Some(at)
    }

    /// Cópia do quadro atual logo depois dele, selecionada. `None` no teto.
    pub fn duplicate_frame(&mut self) -> Option<usize> {
        if self.frames.is_empty() {
            return self.add_frame();
        }
        if self.frames.len() >= self.max_frames {
            return None;
        }
        let at = self.current + 1;
        let copy = self.frames[self.current].clone();
        self.frames.insert(at, copy);
        self.current = at;
        Some(at)
    }

    /// Remove o quadro atual; o último não sai (a arte nunca fica vazia).
    pub fn remove_frame(&mut self) -> bool {
        if self.frames.len() <= 1 {
            return false;
        }
        self.frames.remove(self.current);
        if self.current >= self.frames.len() {
            self.current = self.frames.len() - 1;
        }
        true
    }

    /// "Auto-preencher quadro": insere um quadro intermediário entre o atual e
    /// o seguinte, interpolando pixel a pixel, e o seleciona.
    ///
    /// É o `自动补帧` do fornecedor, tratado como **rascunho**: só mexe nos
    /// quadros da prancheta; nada é planejado nem enviado. Precisa de um quadro
    /// seguinte (é ele que dá o alvo da interpolação) e de espaço no teto.
    pub fn auto_fill_frame(&mut self) -> Result<usize, AutoFrameError> {
        if self.current + 1 >= self.frames.len() {
            return Err(AutoFrameError::NeedsTwoFrames);
        }
        if self.frames.len() >= self.max_frames {
            return Err(AutoFrameError::Full);
        }
        let at = self.current + 1;
        let left = self.frames[self.current].clone();
        let right = self.frames[at].clone();
        let mixed = interpolate_frames(&left, &right);
        self.frames.insert(at, mixed);
        self.current = at;
        Ok(at)
    }

    /// "Gerar animação de N quadros": cria `count` quadros intermediários entre
    /// o **primeiro** e o **último** quadro da arte, igualmente espaçados, e os
    /// insere antes do último.
    ///
    /// É o `自动生成帧动画` do fornecedor, em rascunho. Precisa de pelo menos
    /// dois quadros (a nota do fornecedor é "gerar animação exige ao menos dois
    /// quadros"); devolve quantos entraram de fato, que pode ser menor que o
    /// pedido quando o teto corta.
    pub fn auto_generate_frames(&mut self, count: usize) -> Result<usize, AutoFrameError> {
        if count == 0 {
            return Err(AutoFrameError::ZeroRequested);
        }
        if self.frames.len() < 2 {
            return Err(AutoFrameError::NeedsTwoFrames);
        }
        let room = self.max_frames.saturating_sub(self.frames.len());
        let inserted = count.min(room);
        if inserted == 0 {
            return Err(AutoFrameError::Full);
        }
        let first = self.frames[0].clone();
        let last = self.frames[self.frames.len() - 1].clone();
        let delay = first.delay_ms;
        let mut generated = Vec::with_capacity(inserted);
        for step in 1..=inserted {
            let t = step as f64 / (inserted + 1) as f64;
            let mut frame = interpolate_at(&first, &last, t);
            frame.delay_ms = delay;
            generated.push(frame);
        }
        let at = self.frames.len() - 1;
        self.frames.splice(at..at, generated);
        self.current = at;
        Ok(inserted)
    }

    /// Move um quadro e mantém a seleção nele.
    pub fn move_frame(&mut self, from: usize, to: usize) -> bool {
        if from >= self.frames.len() || to >= self.frames.len() || from == to {
            return false;
        }
        let frame = self.frames.remove(from);
        self.frames.insert(to, frame);
        self.current = to;
        true
    }

    /// Ajusta o atraso ao byte do fio, `1..=255`.
    pub fn set_delay(&mut self, index: usize, ms: u16) -> Option<u8> {
        let frame = self.frames.get_mut(index)?;
        let applied = ms.clamp(u16::from(MIN_DELAY_MS), u16::from(MAX_DELAY_MS)) as u8;
        frame.delay_ms = applied;
        Some(applied)
    }

    /// Um atraso para a sequência inteira: é o que a classe LCD publica
    /// (`isSupportPerFrameDelay:false`). Devolve `true` quando algum quadro mudou.
    pub fn set_uniform_delay(&mut self, ms: u16) -> bool {
        let applied = ms.clamp(u16::from(MIN_DELAY_MS), u16::from(MAX_DELAY_MS)) as u8;
        let mut changed = false;
        for frame in &mut self.frames {
            if frame.delay_ms != applied {
                frame.delay_ms = applied;
                changed = true;
            }
        }
        changed
    }

    /// Apaga o quadro atual (preto), mantendo o atraso.
    pub fn clear_frame(&mut self) {
        let Some(frame) = self.frames.get_mut(self.current) else {
            return;
        };
        let delay = frame.delay_ms;
        frame.pixels.fill(0);
        frame.delay_ms = delay;
    }

    /// "Limpar todos os quadros", com confirmação: só limpa com o guarda
    /// armado, e deixa **um** quadro apagado (a obra nunca fica sem quadro).
    /// O retrato de antes fica em `last_clear` para "Restaurar quadro".
    /// Devolve `true` quando limpou.
    pub fn clear_all(&mut self, guard: &mut ClearAllGuard) -> bool {
        if !guard.take() {
            return false;
        }
        self.last_clear = Some(self.snapshot());
        self.frames = vec![CanvasFrame::blank(self.width, self.height)];
        self.current = 0;
        true
    }

    /// "Apagar todos os quadros": gesto próprio e guarda próprio, que deixa a
    /// obra **sem** quadro (a recusa da camada passa a valer). Diferente de
    /// "limpar todos", que apaga os pixels e mantém um quadro.
    pub fn delete_all_frames(&mut self, guard: &mut DeleteAllGuard) -> bool {
        if !guard.take() {
            return false;
        }
        self.last_clear = Some(self.snapshot());
        self.frames.clear();
        self.current = 0;
        true
    }

    /// "Restaurar quadro" depois de limpar/apagar tudo. `false` sem retrato ou
    /// quando ele não cabe — nada muda nesse caso.
    pub fn restore_cleared(&mut self) -> bool {
        let Some(snapshot) = self.last_clear.clone() else {
            return false;
        };
        match self.restore(&snapshot) {
            Ok(()) => {
                self.last_clear = None;
                true
            }
            Err(_) => false,
        }
    }

    /// Há retrato de antes da última limpeza para restaurar?
    pub fn can_restore_cleared(&self) -> bool {
        self.last_clear.is_some()
    }

    /// Os quadros que a camada `layer` entrega ao plano, ou a recusa própria.
    pub fn frames_for_layer(
        &self,
        layer: CanvasLayer,
    ) -> Result<Vec<(Vec<u8>, u8)>, LayerError> {
        if self.frames.is_empty() {
            return Err(LayerError::NoFrames { layer });
        }
        match layer {
            CanvasLayer::Static => {
                let frame = &self.frames[0];
                Ok(vec![(frame.pixels.clone(), frame.delay_ms)])
            }
            // Um quadro só viaja como imagem (o encoder decide pelo número de
            // quadros); a camada não recusa o que o fio aceita.
            CanvasLayer::Dynamic => Ok(self.frames_for_plan()),
        }
    }

    /// RGB do quadro `index`, para textura/planejamento.
    pub fn frame_rgb(&self, index: usize) -> Option<&[u8]> {
        self.frames.get(index).map(|frame| frame.pixels.as_slice())
    }

    /// Todos os quadros prontos para o encoder de imagem, na ordem.
    pub fn frames_for_plan(&self) -> Vec<(Vec<u8>, u8)> {
        self.frames
            .iter()
            .map(|frame| (frame.pixels.clone(), frame.delay_ms))
            .collect()
    }

    /// Quadro visível em `elapsed_ms`, respeitando o atraso de cada um.
    pub fn preview_index(&self, elapsed_ms: u64) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        let total: u64 = self
            .frames
            .iter()
            .map(|frame| u64::from(frame.delay_ms.max(1)))
            .sum();
        if total == 0 {
            return 0;
        }
        let mut left = elapsed_ms % total;
        for (index, frame) in self.frames.iter().enumerate() {
            let delay = u64::from(frame.delay_ms.max(1));
            if left < delay {
                return index;
            }
            left -= delay;
        }
        self.frames.len() - 1
    }

    /// Impressão digital do conteúdo (pixels e atrasos), para invalidar a
    /// textura da prévia sem recomputar todo o bitmap.
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |byte: u8| {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        };
        for frame in &self.frames {
            eat(frame.delay_ms);
            for byte in &frame.pixels {
                eat(*byte);
            }
        }
        hash
    }

    /// Escreve o quadro selecionado como PNG.
    ///
    /// A extensão é exigida `.png`: salvar um bitmap da tela como outro formato
    /// não é o que o botão promete, e `save` adivinharia pela extensão. Um
    /// arquivo existente só é sobrescrito com `overwrite` — a exportação não
    /// apaga trabalho anterior sem o segundo gesto do operador.
    pub fn export_png(&self, path: &Path, overwrite: bool) -> Result<(), ExportPngError> {
        self.export_png_frame(self.selected(), path, overwrite)
    }

    /// Write one frame by index; [`ScreenCanvas::export_png`] is the selected
    /// frame's shorthand.
    fn export_png_frame(
        &self,
        index: usize,
        path: &Path,
        overwrite: bool,
    ) -> Result<(), ExportPngError> {
        let png = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.eq_ignore_ascii_case("png"))
            .unwrap_or(false);
        if !png {
            return Err(ExportPngError::NotPng(path.to_path_buf()));
        }
        if path.exists() && !overwrite {
            return Err(ExportPngError::AlreadyExists(path.to_path_buf()));
        }
        let frame = self
            .frames
            .get(index)
            .ok_or(ExportPngError::FrameMissing(index + 1))?;
        let width = u32::from(self.width);
        let height = u32::from(self.height);
        let buffer = image::RgbImage::from_raw(width, height, frame.pixels.clone())
            .ok_or(ExportPngError::InconsistentSize)?;
        buffer
            .save_with_format(path, image::ImageFormat::Png)
            .map_err(|error| {
                ExportPngError::Io(format!("{}: {error}", path.display()))
            })
    }

    /// Exporta todos os quadros como `prefixo-01.png`, `prefixo-02.png`…
    ///
    /// Um nome de arquivo por quadro, na ordem da animação. Qualquer falha
    /// devolve o motivo e o conjunto que já foi gravado, para a tela não dizer
    /// "exportado" quando só metade saiu.
    pub fn export_frames_png(
        &self,
        dir: &Path,
        prefix: &str,
        overwrite: bool,
    ) -> Result<Vec<std::path::PathBuf>, ExportPngError> {
        let prefix = export_file_stem(prefix);
        let mut written = Vec::with_capacity(self.frames.len());
        for index in 0..self.frames.len() {
            let path = dir.join(format!("{prefix}-{:02}.png", index + 1));
            if let Err(error) = self.export_png_frame(index, &path, overwrite) {
                return Err(ExportPngError::Partial {
                    frame: index + 1,
                    written: written.len(),
                    source: Box::new(error),
                });
            }
            written.push(path);
        }
        Ok(written)
    }

    pub fn snapshot(&self) -> CanvasSnapshot {
        CanvasSnapshot {
            frames: self
                .frames
                .iter()
                .map(|frame| CanvasFrameSnapshot {
                    pixels: frame.pixels.clone(),
                    delay_ms: frame.delay_ms,
                })
                .collect(),
        }
    }

    /// Reconstrói a prancheta de um retrato, validando tudo antes de trocar
    /// qualquer quadro: contagem, tamanho dos pixels e atraso.
    pub fn restore(&mut self, snapshot: &CanvasSnapshot) -> Result<(), String> {
        if snapshot.frames.is_empty() {
            return Err(t!("screen.canvas_restore.no_frames").into_owned());
        }
        if snapshot.frames.len() > self.max_frames {
            return Err(t!(
                "screen.canvas_restore.too_many_frames",
                count = snapshot.frames.len(),
                max = self.max_frames
            )
            .into_owned());
        }
        let expected = usize::from(self.width) * usize::from(self.height) * 3;
        let mut frames = Vec::with_capacity(snapshot.frames.len());
        for (index, frame) in snapshot.frames.iter().enumerate() {
            if frame.pixels.len() != expected {
                return Err(t!(
                    "screen.canvas_restore.frame_rgb_size",
                    index = index,
                    bytes = frame.pixels.len(),
                    expected = expected,
                    width = self.width,
                    height = self.height
                )
                .into_owned());
            }
            if frame.delay_ms < MIN_DELAY_MS || frame.delay_ms > MAX_DELAY_MS {
                return Err(t!(
                    "screen.canvas_restore.frame_delay_out_of_range",
                    index = index,
                    delay = frame.delay_ms,
                    min = MIN_DELAY_MS,
                    max = MAX_DELAY_MS
                )
                .into_owned());
            }
            frames.push(CanvasFrame {
                pixels: frame.pixels.clone(),
                delay_ms: frame.delay_ms,
            });
        }
        self.frames = frames;
        self.current = 0;
        Ok(())
    }

    /// Divide um GIF (ou lê PNG/BMP como um quadro) e pinta os quadros na
    /// prancheta, redimensionando cada um para a resolução do painel.
    ///
    /// A recusa é tipada e não pinta nada. Importar substitui a sequência
    /// inteira: um GIF de N quadros vira N quadros, como no editor por tecla.
    pub fn import_file(&mut self, path: &Path) -> Result<usize, ScreenImportError> {
        let imported = crate::prancheta_import::load(path).map_err(ScreenImportError::Refused)?;
        self.import_frames(&imported)
    }

    /// Importa com o nome da obra validado **antes** de ler o arquivo: nome
    /// acima de [`MAX_WORK_NAME_CHARS`] é recusado sem tocar em disco. Nome
    /// vazio é permitido (a obra ainda não foi nomeada).
    pub fn import_file_named(
        &mut self,
        path: &Path,
        name: &str,
    ) -> Result<usize, ScreenImportError> {
        if !name.trim().is_empty() {
            check_work_name(name)?;
        }
        self.import_file(path)
    }

    /// Pinta quadros já decodificados, redimensionados para o painel.
    pub fn import_frames(
        &mut self,
        imported: &ImportedFrame,
    ) -> Result<usize, ScreenImportError> {
        if imported.frames.is_empty() {
            return Err(ScreenImportError::Empty);
        }
        if imported.frames.len() > self.max_frames {
            return Err(ScreenImportError::Frames {
                frames: imported.frames.len(),
                max: self.max_frames,
            });
        }
        let mut frames = Vec::with_capacity(imported.frames.len());
        for (rgb, delay) in &imported.frames {
            let scaled = scale_rgb(
                rgb,
                imported.width,
                imported.height,
                u32::from(self.width),
                u32::from(self.height),
            );
            frames.push(CanvasFrame {
                pixels: scaled,
                delay_ms: (*delay).clamp(MIN_DELAY_MS, MAX_DELAY_MS),
            });
        }
        if frames.iter().any(|frame| frame.pixels.len() != usize::from(self.width) * usize::from(self.height) * 3) {
            return Err(ScreenImportError::Empty);
        }
        self.frames = frames;
        self.current = 0;
        Ok(self.frames.len())
    }

    /// Monta o plano pelo encoder de imagem de sempre. `panel` é o que a placa
    /// publica; `None` é estado vazio honesto, sem byte montado.
    pub fn plan(
        &self,
        panel: Option<ScreenPanel>,
        vendor_id: u16,
        product_id: u16,
        model: &str,
        format: PixelFormat,
        dry_run: bool,
    ) -> Result<ScreenPlan, String> {
        let panel = self.checked_panel(panel)?;
        if self.frames.is_empty() {
            return Err(LayerError::NoFrames {
                layer: CanvasLayer::Dynamic,
            }
            .to_string());
        }
        let frames = self.frames_for_plan();
        self.plan_with_frames(
            panel,
            frames,
            vendor_id,
            product_id,
            model,
            format,
            dry_run,
            t!(
                "screen.canvas_plan.origin_frames",
                count = self.frames.len()
            )
            .into_owned(),
        )
    }

    /// Plano da **camada** escolhida: a estática envia o quadro 1 como imagem e
    /// a dinâmica envia a sequência. Sem dados de quadro, a recusa é a da
    /// camada, com o motivo — nunca um plano vazio.
    pub fn plan_for_layer(
        &self,
        layer: CanvasLayer,
        panel: Option<ScreenPanel>,
        vendor_id: u16,
        product_id: u16,
        model: &str,
        format: PixelFormat,
        dry_run: bool,
    ) -> Result<ScreenPlan, String> {
        let panel = self.checked_panel(panel)?;
        let frames = self
            .frames_for_layer(layer)
            .map_err(|error| error.to_string())?;
        self.plan_with_frames(
            panel,
            frames,
            vendor_id,
            product_id,
            model,
            format,
            dry_run,
            t!(
                "screen.canvas_plan.origin_layer",
                layer = layer.label_localized(),
                width = self.width,
                height = self.height
            )
            .into_owned(),
        )
    }

    /// Geometria do painel contra a da prancheta; recusa antes de montar byte.
    fn checked_panel(&self, panel: Option<ScreenPanel>) -> Result<ScreenPanel, String> {
        let panel = panel
            .ok_or_else(|| t!("screen.canvas_plan.no_panel").into_owned())?;
        if panel.width != self.width || panel.height != self.height {
            return Err(t!(
                "screen.canvas_plan.geometry_mismatch",
                width = self.width,
                height = self.height,
                panel_width = panel.width,
                panel_height = panel.height
            )
            .into_owned());
        }
        Ok(panel)
    }

    fn plan_with_frames(
        &self,
        panel: ScreenPanel,
        frames: Vec<(Vec<u8>, u8)>,
        vendor_id: u16,
        product_id: u16,
        model: &str,
        format: PixelFormat,
        dry_run: bool,
        origin: String,
    ) -> Result<ScreenPlan, String> {
        screen::plan_for_frames(
            vendor_id,
            product_id,
            model,
            u32::from(panel.width),
            u32::from(panel.height),
            &frames,
            format,
            origin,
            dry_run,
        )
    }
}

/// Redimensiona um RGB com vizinho mais próximo para a resolução do painel.
fn scale_rgb(source: &[u8], source_w: u32, source_h: u32, target_w: u32, target_h: u32) -> Vec<u8> {
    let target_len = target_w as usize * target_h as usize * 3;
    if source_w == 0 || source_h == 0 || source.len() < source_w as usize * source_h as usize * 3 {
        return vec![0u8; target_len];
    }
    if source_w == target_w && source_h == target_h {
        return source[..target_len.min(source.len())].to_vec();
    }
    let mut out = vec![0u8; target_len];
    for y in 0..target_h {
        let sy = (u64::from(y) * u64::from(source_h) / u64::from(target_h)) as usize;
        for x in 0..target_w {
            let sx = (u64::from(x) * u64::from(source_w) / u64::from(target_w)) as usize;
            let from = (sy * source_w as usize + sx) * 3;
            let to = (y as usize * target_w as usize + x as usize) * 3;
            out[to..to + 3].copy_from_slice(&source[from..from + 3]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_backup::screen_import::ScreenFormat;

    fn panel() -> ScreenPanel {
        ScreenPanel::KEYBOARD_320X172
    }

    fn canvas() -> ScreenCanvas {
        ScreenCanvas::from_panel(Some(panel())).expect("painel publicado")
    }

    #[test]
    fn unknown_resolution_creates_no_canvas_and_paints_nothing() {
        let error = ScreenCanvas::from_panel(None).expect_err("sem painel não há desenho");
        assert_eq!(error, CanvasError::UnknownResolution);
        assert!(error.to_string().contains("não publica resolução"));
        assert!(error.to_string().contains("inventada"));
        // Uma resolução fora do contrato também é recusada antes de alocar.
        let panel = ScreenPanel::new(9_000, 10, 10, 1).expect("painel cru aceita 9000");
        assert!(matches!(
            ScreenCanvas::from_panel(Some(panel)),
            Err(CanvasError::Resolution { .. })
        ));
    }

    #[test]
    fn the_brush_changes_the_frame_and_the_eraser_returns_it_to_black() {
        let mut canvas = canvas();
        assert!(canvas.paint(4, 3, [10, 20, 30]));
        assert_eq!(canvas.color_at(4, 3), Some([10, 20, 30]));
        assert!(canvas.erase(4, 3));
        assert_eq!(canvas.color_at(4, 3), Some([0, 0, 0]));
        // Fora da tela nada é inventado.
        assert!(!canvas.paint(u32::from(canvas.width()), 0, [1, 2, 3]));
        assert!(!canvas.paint(0, u32::from(canvas.height()), [1, 2, 3]));
        // O arrasto pinta a linha entre os dois pixels, sem buraco.
        let painted = canvas.stroke_line(Tool::Brush, (0, 0), (9, 9), [7, 8, 9]);
        assert_eq!(painted, 10);
        assert_eq!(canvas.color_at(0, 0), Some([7, 8, 9]));
        assert_eq!(canvas.color_at(9, 9), Some([7, 8, 9]));
    }

    #[test]
    fn the_bucket_fills_only_the_contiguous_region_of_the_same_colour() {
        let mut canvas = canvas();
        // Quadro apagado: o balde pinta a tela inteira de uma cor.
        assert!(canvas.bucket_fill(0, 0, [0x11, 0x22, 0x33]));
        let total = usize::from(canvas.width()) * usize::from(canvas.height());
        assert!(canvas
            .current()
            .pixels
            .chunks_exact(3)
            .all(|pixel| pixel == [0x11, 0x22, 0x33]));
        // Uma parede de cima a baixo separa duas regiões: só a região tocada
        // muda.
        for y in 0..u32::from(canvas.height()) {
            canvas.paint(5, y, [0, 0, 0]);
        }
        assert!(canvas.bucket_fill(0, 0, [9, 9, 9]));
        assert_eq!(canvas.color_at(0, 0), Some([9, 9, 9]));
        assert_eq!(canvas.color_at(6, 0), Some([0x11, 0x22, 0x33]));
        assert_eq!(canvas.color_at(5, 0), Some([0, 0, 0]), "a parede não muda");
        assert_eq!(canvas.current().pixels.len(), total * 3);
        // Cor igual não muda nada.
        assert!(!canvas.bucket_fill(0, 0, [9, 9, 9]));
    }

    #[test]
    fn frames_never_go_empty_and_clear_all_needs_confirmation() {
        let mut canvas = canvas();
        canvas.paint(1, 1, [1, 2, 3]);
        canvas.add_frame().expect("quadro novo");
        assert_eq!(canvas.len(), 2);
        canvas.paint(1, 1, [4, 5, 6]);
        let mut guard = ClearAllGuard::new();
        // Sem armar, limpar não faz nada.
        assert!(!canvas.clear_all(&mut guard));
        assert_eq!(canvas.len(), 2);
        assert_eq!(canvas.color_at(1, 1), Some([4, 5, 6]));
        // Armado, limpa e deixa exatamente um quadro apagado.
        guard.arm();
        assert!(guard.is_armed());
        assert!(canvas.clear_all(&mut guard));
        assert_eq!(canvas.len(), 1, "a obra nunca fica sem quadro");
        assert_eq!(canvas.selected(), 0);
        assert_eq!(canvas.color_at(1, 1), Some([0, 0, 0]));
        assert!(!guard.is_armed(), "o guarda é consumido");
        // O último quadro também não sai pelo botão de remover.
        assert!(!canvas.remove_frame());
        // Cancelar desarma sem limpar.
        guard.arm();
        guard.cancel();
        assert!(!canvas.clear_all(&mut guard));
    }

    /// Um GIF89a de 1×1 com `frames` imagens, 100 ms cada.
    fn tiny_gif(frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&[0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00]);
        out.extend_from_slice(&[0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF]);
        for _ in 0..frames {
            out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00]);
            out.extend_from_slice(&[0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
            out.extend_from_slice(&[0x02, 0x02, 0x44, 0x01, 0x00]);
        }
        out.push(0x3B);
        out
    }

    #[test]
    fn a_real_gif_file_is_split_into_its_frames_on_import() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("epomaker-gui-canvas-{}.gif", std::process::id()));
        std::fs::write(&path, tiny_gif(3)).expect("escreve gif");
        let mut canvas = canvas();
        let frames = canvas.import_file(&path).expect("gif válido");
        assert_eq!(frames, 3, "três imagens no arquivo viram três quadros");
        assert_eq!(canvas.len(), 3);
        assert!(canvas.frames().iter().all(|frame| frame.delay_ms == 100));
        // O quadro é redimensionado para a resolução do painel, não para 1×1.
        assert_eq!(
            canvas.frames()[0].pixels.len(),
            usize::from(canvas.width()) * usize::from(canvas.height()) * 3
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_gif_with_three_frames_becomes_three_screen_frames() {
        let mut canvas = canvas();
        let width = 4u32;
        let height = 2u32;
        let frames = vec![
            (vec![0x10u8; (width * height * 3) as usize], 40),
            (vec![0x20u8; (width * height * 3) as usize], 80),
            (vec![0x30u8; (width * height * 3) as usize], 120),
        ];
        let imported = ImportedFrame {
            format: ScreenFormat::Gif,
            width,
            height,
            frames,
        };
        let painted = canvas.import_frames(&imported).expect("três quadros");
        assert_eq!(painted, 3);
        assert_eq!(canvas.len(), 3);
        assert_eq!(canvas.frames()[1].delay_ms, 80);
        // Redimensionado para a resolução do painel, não para 4×2.
        assert_eq!(
            canvas.frames()[0].pixels.len(),
            usize::from(canvas.width()) * usize::from(canvas.height()) * 3
        );
        assert_eq!(canvas.color_at(0, 0), Some([0x10, 0x10, 0x10]));
        canvas.select(2);
        assert_eq!(canvas.color_at(0, 0), Some([0x30, 0x30, 0x30]));
        // Mais quadros do que a prancheta guarda: recusa tipada, nada pintado.
        let too_many = ImportedFrame {
            format: ScreenFormat::Gif,
            width,
            height,
            frames: vec![(vec![0u8; 24], 10); canvas.max_frames() + 1],
        };
        assert_eq!(
            canvas.import_frames(&too_many),
            Err(ScreenImportError::Frames {
                frames: canvas.max_frames() + 1,
                max: canvas.max_frames()
            })
        );
        assert_eq!(canvas.len(), 3, "a recusa não troca os quadros");
    }

    #[test]
    fn the_preview_label_hides_and_shows_rate_and_count() {
        let mut info = PreviewInfo::default();
        assert!(info.show_rate && info.show_count);
        let full = info.label(1, 5, 40);
        assert!(full.contains("quadro 2 de 5"), "{full}");
        assert!(full.contains("25.0 fps"), "{full}");
        info.toggle_rate();
        let no_rate = info.label(1, 5, 40);
        assert!(no_rate.contains("quadro 2 de 5"), "{no_rate}");
        assert!(!no_rate.contains("fps"), "{no_rate}");
        info.toggle_count();
        assert_eq!(info.label(1, 5, 40), "prévia");
        info.toggle_count();
        assert!(info.label(1, 5, 40).contains("quadro 2 de 5"));
    }

    #[test]
    fn the_preview_follows_each_frame_delay() {
        let mut canvas = canvas();
        canvas.set_delay(0, 100).expect("atraso");
        canvas.add_frame().expect("quadro");
        canvas.set_delay(1, 200).expect("atraso");
        assert_eq!(canvas.preview_index(0), 0);
        assert_eq!(canvas.preview_index(99), 0);
        assert_eq!(canvas.preview_index(100), 1);
        assert_eq!(canvas.preview_index(299), 1);
        assert_eq!(canvas.preview_index(300), 0);
    }

    #[test]
    fn the_plan_is_the_image_encoder_and_sends_nothing_without_confirmation() {
        let mut canvas = canvas();
        canvas.paint(0, 0, [255, 0, 0]);
        canvas.add_frame().expect("quadro");
        canvas.paint(0, 0, [0, 255, 0]);
        let plan = canvas
            .plan(Some(panel()), 0x3151, 0x5030, "RT85", PixelFormat::Rgb565, true)
            .expect("plano");
        assert!(plan.dry_run);
        assert_eq!(plan.frames, 2);
        assert_eq!(plan.kind, screen::ScreenKind::Animation);
        // O diálogo é o único caminho para a placa; o dry-run não envia nada.
        let view = crate::app::confirm_view_screen(&plan);
        assert!(view.dry_run);
        let outcome = screen::run_plan_with(&plan, 0, screen::Control::none())
            .expect("dry-run não abre HID");
        assert!(outcome.simulated);
        assert_eq!(outcome.sent, 0);
        // Mudar um pixel invalida a textura da prévia.
        let before = canvas.fingerprint();
        canvas.paint(1, 1, [1, 1, 1]);
        assert_ne!(canvas.fingerprint(), before);
        // Sem painel, nenhum plano e a mesma frase honesta.
        let error = canvas
            .plan(None, 0x3151, 0x5030, "RT85", PixelFormat::Rgb565, true)
            .expect_err("sem painel");
        assert!(error.contains("não publica tela"), "{error}");
    }

    #[test]
    fn auto_fill_inserts_the_midpoint_between_the_current_and_next_frame() {
        let mut canvas = canvas();
        // Quadro 0 preto; pintar um pixel de branco e duplicar como quadro 1.
        canvas.paint(0, 0, [200, 200, 200]);
        canvas.duplicate_frame().expect("cópia");
        canvas.clear_frame();
        canvas.select(0);
        assert_eq!(canvas.len(), 2);
        let at = canvas.auto_fill_frame().expect("há um quadro seguinte");
        assert_eq!(at, 1);
        assert_eq!(canvas.len(), 3);
        assert_eq!(canvas.selected(), 1);
        // O intermediário fica entre os dois: 100 é o meio de 200 e 0.
        assert_eq!(canvas.color_at(0, 0), Some([100, 100, 100]));
        // Os originais não mudam.
        assert_eq!(canvas.frames()[0].pixels[0], 200);
        assert_eq!(canvas.frames()[2].pixels[0], 0);

        // O último quadro não tem seguinte: recusa tipada, arte intacta.
        canvas.select(canvas.len() - 1);
        assert_eq!(
            canvas.auto_fill_frame(),
            Err(AutoFrameError::NeedsTwoFrames)
        );
        assert_eq!(canvas.len(), 3);
    }

    #[test]
    fn auto_generate_spaces_n_frames_between_first_and_last_and_respects_the_ceiling() {
        let mut art = canvas();
        art.paint(0, 0, [0, 0, 0]);
        art.add_frame().expect("segundo quadro");
        art.paint(0, 0, [250, 250, 250]);
        assert_eq!(art.len(), 2);
        let inserted = art.auto_generate_frames(3).expect("dois quadros de base");
        assert_eq!(inserted, 3);
        assert_eq!(art.len(), 5);
        // 250 em quatro passos: 62,5 → 63; 125; 187,5 → 188.
        let values: Vec<u8> = art.frames().iter().map(|frame| frame.pixels[0]).collect();
        assert_eq!(values, vec![0, 63, 125, 188, 250]);
        // Nenhum pedido inválido inventa quadro.
        assert_eq!(art.auto_generate_frames(0), Err(AutoFrameError::ZeroRequested));
        let mut single = canvas();
        assert_eq!(
            single.auto_generate_frames(2),
            Err(AutoFrameError::NeedsTwoFrames)
        );
        // No teto, a geração não entra e diz por quê.
        let mut full = canvas();
        while full.len() < full.max_frames() {
            full.add_frame().expect("espaço");
        }
        assert_eq!(full.auto_generate_frames(4), Err(AutoFrameError::Full));
        assert_eq!(full.len(), full.max_frames());
    }

    #[test]
    fn the_layer_chooses_what_the_plan_sends_and_refuses_without_frame_data() {
        let mut canvas = canvas();
        canvas.paint(0, 0, [1, 2, 3]);
        // As duas camadas do fornecedor, na ordem da tela.
        assert_eq!(
            CanvasLayer::ALL,
            [CanvasLayer::Static, CanvasLayer::Dynamic]
        );
        assert_eq!(CanvasLayer::Static.vendor_label(), "静态图层");
        assert_eq!(CanvasLayer::Dynamic.vendor_label(), "动态图层");
        // Um quadro só: a dinâmica entrega o mesmo quadro (o encoder manda como
        // imagem); a estática entrega o quadro 1.
        assert_eq!(
            canvas
                .frames_for_layer(CanvasLayer::Dynamic)
                .expect("um quadro também serve à dinâmica")
                .len(),
            1
        );
        let static_frames = canvas
            .frames_for_layer(CanvasLayer::Static)
            .expect("um quadro basta para a estática");
        assert_eq!(static_frames.len(), 1);
        assert_eq!(&static_frames[0].0[..3], &[1, 2, 3]);
        // Dois quadros: a dinâmica entrega a sequência inteira.
        canvas.add_frame().expect("quadro");
        assert_eq!(
            canvas
                .frames_for_layer(CanvasLayer::Dynamic)
                .expect("sequência")
                .len(),
            2
        );
        // O plano também segue a camada: imagem na estática, animação na dinâmica.
        let still = canvas
            .plan_for_layer(
                CanvasLayer::Static,
                Some(panel()),
                0x3151,
                0x5030,
                "RT85",
                PixelFormat::Rgb565,
                true,
            )
            .expect("plano estático");
        assert_eq!(still.kind, screen::ScreenKind::Image);
        assert_eq!(still.frames, 1);
        let animated = canvas
            .plan_for_layer(
                CanvasLayer::Dynamic,
                Some(panel()),
                0x3151,
                0x5030,
                "RT85",
                PixelFormat::Rgb565,
                true,
            )
            .expect("plano dinâmico");
        assert_eq!(animated.kind, screen::ScreenKind::Animation);
        assert_eq!(animated.frames, 2);
        assert!(animated.origin.contains("Dinâmica"), "{}", animated.origin);
    }

    #[test]
    fn delete_all_is_its_own_gesture_and_restore_brings_the_frames_back() {
        let mut canvas = canvas();
        canvas.paint(0, 0, [9, 9, 9]);
        canvas.add_frame().expect("quadro");
        canvas.paint(1, 1, [7, 7, 7]);
        let before = canvas.snapshot();
        // Guarda de "limpar" não serve para "apagar": o gesto é outro.
        let mut delete = DeleteAllGuard::new();
        assert!(!canvas.delete_all_frames(&mut delete), "sem armar não apaga");
        assert_eq!(canvas.len(), 2);
        delete.arm();
        assert!(delete.is_armed());
        assert!(canvas.delete_all_frames(&mut delete));
        assert!(!delete.is_armed(), "o guarda é consumido");
        // A obra fica sem quadro: a recusa é própria, não um quadro inventado.
        assert!(canvas.is_empty());
        assert_eq!(canvas.selected(), 0);
        assert_eq!(
            canvas.frames_for_layer(CanvasLayer::Static),
            Err(LayerError::NoFrames {
                layer: CanvasLayer::Static
            })
        );
        assert!(canvas
            .plan_for_layer(
                CanvasLayer::Static,
                Some(panel()),
                0x3151,
                0x5030,
                "RT85",
                PixelFormat::Rgb565,
                true,
            )
            .unwrap_err()
            .contains("sem dados de quadro"));
        assert!(!canvas.paint(0, 0, [1, 1, 1]));
        assert_eq!(canvas.preview_index(50), 0);
        // Restaurar devolve exatamente o retrato de antes.
        assert!(canvas.can_restore_cleared());
        assert!(canvas.restore_cleared());
        assert_eq!(canvas.snapshot(), before);
        assert!(!canvas.can_restore_cleared(), "o retrato é consumido");
        // "Limpar todos" também deixa retrato: restaurar volta ao mesmo estado.
        let mut clear = ClearAllGuard::new();
        clear.arm();
        assert!(canvas.clear_all(&mut clear));
        assert_eq!(canvas.len(), 1, "limpar mantém um quadro");
        assert!(canvas.can_restore_cleared());
        assert!(canvas.restore_cleared());
        assert_eq!(canvas.snapshot(), before);
        // Um quadro novo volta na obra vazia, sem índice inventado.
        let mut delete = DeleteAllGuard::new();
        delete.arm();
        assert!(canvas.delete_all_frames(&mut delete));
        assert_eq!(canvas.add_frame(), Some(0));
        assert_eq!(canvas.len(), 1);
    }

    #[test]
    fn the_import_refuses_a_long_name_before_reading_and_frame_index_is_typed() {
        let mut canvas = canvas();
        let long = "a".repeat(MAX_WORK_NAME_CHARS + 1);
        let missing = Path::new("/caminho/que/nao/existe.gif");
        // Nome acima do limite: recusa antes de tocar no disco.
        assert_eq!(
            canvas.import_file_named(missing, &long),
            Err(ScreenImportError::Name {
                chars: MAX_WORK_NAME_CHARS + 1,
                max: MAX_WORK_NAME_CHARS
            })
        );
        // O limite é o mesmo do salvamento: 48 entra, 49 não.
        assert!(check_work_name("Obra").is_ok());
        assert!(check_work_name(&"a".repeat(MAX_WORK_NAME_CHARS)).is_ok());
        assert!(check_work_name("   ").is_err());
        // Índice fora da faixa é recusa tipada, nunca pânico.
        assert_eq!(
            canvas.frame_at(1),
            Err(ScreenImportError::Index {
                index: 1,
                frames: 1
            })
        );
        assert!(canvas.frame_at(0).is_ok());
        // Nome vazio não bloqueia o import (a obra ainda não foi nomeada).
        assert!(matches!(
            canvas.import_file_named(missing, "  "),
            Err(ScreenImportError::Refused(_))
        ));
    }

    #[test]
    fn a_snapshot_round_trips_and_refuses_a_wrong_size() {
        let mut canvas = canvas();
        canvas.paint(2, 2, [1, 2, 3]);
        canvas.add_frame().expect("quadro");
        canvas.set_delay(1, 77).expect("atraso");
        let snapshot = canvas.snapshot();
        let mut other = canvas.clone();
        other.clear_frame();
        other.restore(&snapshot).expect("retrato válido");
        assert_eq!(other.snapshot(), snapshot);
        assert_eq!(other.frames()[1].delay_ms, 77);
        // Célula a menos: recusa sem trocar a arte.
        let mut bad = snapshot.clone();
        bad.frames[0].pixels.pop();
        assert!(other.restore(&bad).is_err());
        assert_eq!(other.snapshot(), snapshot);
        let mut empty = snapshot.clone();
        empty.frames.clear();
        assert!(other.restore(&empty).is_err());
    }

    fn export_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-export-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("pasta de exportação");
        dir
    }

    #[test]
    fn export_png_writes_the_selected_frame_with_the_panel_size() {
        let dir = export_dir("um");
        let mut canvas = canvas();
        canvas.paint(0, 0, [0x11, 0x22, 0x33]);
        canvas.add_frame().expect("segundo quadro");
        canvas.paint(1, 1, [0x44, 0x55, 0x66]);
        assert_eq!(canvas.selected(), 1, "o plano exporta o quadro selecionado");
        let path = dir.join("quadro.png");
        canvas.export_png(&path, false).expect("PNG gravado");
        assert!(path.exists());
        let decoded = image::open(&path).expect("PNG legível").to_rgb8();
        assert_eq!(decoded.dimensions(), (320, 172));
        // O pixel do quadro 2, não o do quadro 1.
        assert_eq!(decoded.get_pixel(1, 1).0, [0x44, 0x55, 0x66]);
        assert_eq!(decoded.get_pixel(0, 0).0, [0, 0, 0]);
        // Extensão errada não vira PNG disfarçado.
        let bmp = dir.join("quadro.bmp");
        let error = canvas.export_png(&bmp, false).expect_err("só .png");
        assert!(error.to_string().contains(".png"), "{error}");
        assert!(!bmp.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn export_png_refuses_to_overwrite_without_the_second_gesture() {
        let dir = export_dir("dois");
        let mut canvas = canvas();
        canvas.paint(0, 0, [1, 2, 3]);
        let path = dir.join("obra.png");
        canvas.export_png(&path, false).expect("primeira gravação");
        let error = canvas.export_png(&path, false).expect_err("não sobrescreve");
        assert!(error.is_already_exists(), "{error}");
        assert!(error.to_string().contains("já existe"), "{error}");
        // O conteúdo antigo continua lá até o operador confirmar.
        canvas.paint(0, 0, [9, 9, 9]);
        canvas.export_png(&path, true).expect("sobrescrita confirmada");
        let decoded = image::open(&path).expect("PNG relido").to_rgb8();
        assert_eq!(decoded.get_pixel(0, 0).0, [9, 9, 9]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn export_frames_png_numbers_every_frame_and_stops_on_a_refusal() {
        let dir = export_dir("todos");
        let mut canvas = canvas();
        canvas.add_frame().expect("segundo quadro");
        assert_eq!(canvas.len(), 2);
        let written = canvas
            .export_frames_png(&dir, "minha obra!", false)
            .expect("dois PNGs");
        assert_eq!(written.len(), 2);
        assert!(written[0].ends_with("minha-obra-01.png"), "{written:?}");
        assert!(written[1].ends_with("minha-obra-02.png"), "{written:?}");
        // Sem confirmar, o segundo conjunto é recusado no primeiro arquivo.
        let error = canvas
            .export_frames_png(&dir, "minha obra!", false)
            .expect_err("arquivos já existem");
        assert!(error.is_already_exists(), "{error}");
        let text = error.to_string();
        assert!(text.contains("já existe") && text.contains("já gravados: 0"), "{text}");
        // Nome vazio tem um prefixo previsível em vez de começar por `.`.
        assert_eq!(export_file_stem("  ***  "), "prancheta");
        assert_eq!(export_file_stem("A_B-1"), "A_B-1");
        let _ = std::fs::remove_dir_all(dir);
    }
}
