//! Editor de imagem/animação por tecla: o desenho de cada LED, em quadros.
//!
//! O fornecedor tem uma tela `图片/动画` em que cada tecla acende com a cor
//! pintada no editor, e a arte vira uma imagem do painel (ou uma animação de
//! vários quadros). Este módulo é o miolo dessa tela, sem `egui` e sem HID:
//!
//! * [`PerKeyArt`] guarda os quadros, o atraso de cada um e a cor de cada
//!   tecla da grade medida do HE65 V2 (`keygrid::KEYS`);
//! * [`PerKeyArt::render`] rasteriza um quadro na geometria publicada do
//!   painel (320×172, 240×240, 394×142), com a mesma proporção do SVG;
//! * [`PerKeyArt::plan`] entrega os quadros ao encoder de imagem que já
//!   existe (`sonix-codec` via [`crate::screen`]) e devolve um [`ScreenPlan`]
//!   que passa pelo diálogo e pelo writeflow de sempre.
//!
//! Regras que o modelo impõe antes de qualquer byte:
//!
//! * o atraso por quadro é `1..=255 ms` — `0` no fio significa imagem estática,
//!   então zero é recusado, não "sem atraso";
//! * um quadro sozinho não pode ser removido (a arte nunca fica vazia);
//! * sem painel publicado pela placa, [`PerKeyArt::plan`] devolve o motivo em
//!   vez de inventar uma geometria.

use rust_i18n::t;

use crate::keygrid::{GridKey, KEYS, SVG_HEIGHT, SVG_WIDTH};
use crate::screen::{self, PixelFormat, ScreenPanel, ScreenPlan};

/// Maior atraso que o byte 3 do frame aceita.
pub const MAX_DELAY_MS: u8 = 255;
/// Menor atraso válido de um quadro (0 = imagem estática no fio).
pub const MIN_DELAY_MS: u8 = 1;
/// Atraso com que um quadro novo nasce.
pub const DEFAULT_DELAY_MS: u8 = 50;
/// Tetos de memória do editor: o painel medido aceita 50 quadros; 64 dá
/// margem sem deixar a prévia alocar sem limite.
pub const MAX_FRAMES: usize = 64;
/// Camadas por quadro: o mesmo número que o preset do painel publica
/// (`ScreenPanel::layers == 5`).
pub const MAX_LAYERS: usize = 5;

/// O que o traço livre faz por baixo do cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Pinta a cor escolhida na camada ativa.
    #[default]
    Brush,
    /// Torna o pixel transparente na camada ativa (a camada de baixo aparece).
    Eraser,
}

impl Tool {
    pub const ALL: [Tool; 2] = [Tool::Brush, Tool::Eraser];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Brush => "Pincel",
            Tool::Eraser => "Borracha",
        }
    }

    /// Localized form of [`Tool::label`] for the screen.
    pub fn label_localized(self) -> String {
        match self {
            Tool::Brush => t!("perkey.tool.brush").into_owned(),
            Tool::Eraser => t!("perkey.tool.eraser").into_owned(),
        }
    }
}

/// Uma camada do quadro: uma cor (ou nada) por tecla, e a visibilidade.
///
/// `None` é transparência, não preto: a composição deixa a camada de baixo
/// aparecer. É o que torna a borracha útil — ela apaga o pixel da camada ativa
/// em vez de pintar por cima das outras.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    /// Uma cor por tecla, na ordem de [`KEYS`].
    pub cells: Vec<Option<[u8; 3]>>,
    /// Camada oculta não entra na composição (mas continua guardada).
    pub visible: bool,
}

impl Layer {
    /// Camada vazia e visível.
    pub fn empty() -> Self {
        Self {
            cells: vec![None; KEYS.len()],
            visible: true,
        }
    }

    /// Cor de uma posição da grade, se esta camada pintou alguma.
    pub fn at(&self, index: usize) -> Option<[u8; 3]> {
        self.cells.get(index).copied().flatten()
    }

    /// Quantas posições esta camada pintou (as demais são transparentes).
    pub fn filled(&self) -> usize {
        self.cells.iter().filter(|cell| cell.is_some()).count()
    }
}

/// Um quadro: camadas empilhadas, mais o atraso de exibição.
///
/// A ordem é a mesma do painel: a camada 0 é o fundo, a última fica por cima.
/// A tela do fornecedor admite até cinco camadas (o preset do painel publica
/// `layers: 5`); [`MAX_LAYERS`] repete esse teto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerKeyFrame {
    /// Camadas, de baixo para cima. Nunca vazia.
    pub layers: Vec<Layer>,
    /// Camada que recebe o pincel e a borracha.
    pub active: usize,
    /// Atraso em ms, sempre `1..=255`.
    pub delay_ms: u8,
}

impl PerKeyFrame {
    /// Quadro apagado (uma camada vazia) com o atraso padrão.
    pub fn blank() -> Self {
        Self {
            layers: vec![Layer::empty()],
            active: 0,
            delay_ms: DEFAULT_DELAY_MS,
        }
    }

    /// Índice da tecla na grade para um slot de keymap, se ele for desenhado.
    pub fn cell_of(slot: u8) -> Option<usize> {
        KEYS.iter().position(|key| key.slot == slot)
    }

    /// Composição das camadas visíveis, de baixo para cima. O primeiro pixel
    /// pintado de cima vence; o que ninguém pintou fica preto (o fundo do
    /// painel).
    pub fn cells(&self) -> Vec<[u8; 3]> {
        let mut out = vec![[0u8, 0, 0]; KEYS.len()];
        for layer in self.layers.iter().filter(|layer| layer.visible) {
            for (index, cell) in layer.cells.iter().enumerate() {
                if let Some(color) = cell {
                    out[index] = *color;
                }
            }
        }
        out
    }

    /// Cor final de um slot na composição, de baixo para cima. Sem alocar: a
    /// grade pinta 66 teclas por quadro e `cells()` monta um vetor completo.
    pub fn color(&self, slot: u8) -> Option<[u8; 3]> {
        let index = Self::cell_of(slot)?;
        let mut out = [0u8, 0, 0];
        for layer in self.layers.iter().filter(|layer| layer.visible) {
            if let Some(color) = layer.cells.get(index).copied().flatten() {
                out = color;
            }
        }
        Some(out)
    }

    /// Cor que uma camada específica guarda num slot — `Some(None)` quando a
    /// camada existe e está transparente ali, `None` quando o slot ou a camada
    /// não existem.
    pub fn layer_color(&self, layer: usize, slot: u8) -> Option<Option<[u8; 3]>> {
        let index = Self::cell_of(slot)?;
        self.layers.get(layer).and_then(|layer| layer.cells.get(index).copied())
    }

    /// Total de slots que a grade mede (o denominador do contador).
    pub fn slot_total(&self) -> usize {
        KEYS.len()
    }

    /// Slots cheios de uma camada: `Some(cheios)` quando a camada existe.
    /// Transparência não conta como slot cheio.
    pub fn filled_in_layer(&self, layer: usize) -> Option<usize> {
        self.layers.get(layer).map(Layer::filled)
    }

    /// `"camada 2 · 12 de 66 slots"` — o contador que o editor mostra ao lado
    /// da camada selecionada, montado só com os dados já carregados.
    pub fn slot_counter_line(&self, layer: usize) -> Option<String> {
        let filled = self.filled_in_layer(layer)?;
        Some(
            t!(
                "perkey.frame.slot_counter",
                layer = layer + 1,
                filled = filled,
                total = self.slot_total()
            )
            .into_owned(),
        )
    }
}

/// A arte completa: quadros em ordem de reprodução.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerKeyArt {
    frames: Vec<PerKeyFrame>,
    current: usize,
}

impl Default for PerKeyArt {
    fn default() -> Self {
        Self::new()
    }
}

impl PerKeyArt {
    /// Uma arte com um quadro apagado.
    pub fn new() -> Self {
        Self {
            frames: vec![PerKeyFrame::blank()],
            current: 0,
        }
    }

    /// Quadros, em ordem.
    pub fn frames(&self) -> &[PerKeyFrame] {
        &self.frames
    }

    /// Quadro em edição.
    pub fn current(&self) -> &PerKeyFrame {
        &self.frames[self.current]
    }

    /// Quadro em edição, mutável.
    pub fn current_mut(&mut self) -> &mut PerKeyFrame {
        &mut self.frames[self.current]
    }

    /// Índice do quadro em edição.
    pub fn selected(&self) -> usize {
        self.current
    }

    /// Quantos quadros existem.
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Sempre há ao menos um quadro; existe para o `clippy`.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Seleciona um quadro; índice fora da faixa é preso ao último.
    pub fn select(&mut self, index: usize) {
        self.current = index.min(self.frames.len() - 1);
    }

    /// Insere um quadro apagado depois do atual e o seleciona.
    ///
    /// `None` no teto de [`MAX_FRAMES`]: o editor avisa em vez de crescer sem
    /// limite.
    pub fn add_frame(&mut self) -> Option<usize> {
        if self.frames.len() >= MAX_FRAMES {
            return None;
        }
        let at = self.current + 1;
        self.frames.insert(at, PerKeyFrame::blank());
        self.current = at;
        Some(at)
    }

    /// Duplica o quadro atual logo depois dele e seleciona a cópia.
    pub fn duplicate_frame(&mut self) -> Option<usize> {
        if self.frames.len() >= MAX_FRAMES {
            return None;
        }
        let at = self.current + 1;
        let copy = self.frames[self.current].clone();
        self.frames.insert(at, copy);
        self.current = at;
        Some(at)
    }

    /// Remove o quadro atual. O último quadro não sai: a arte nunca fica sem
    /// nada para enviar. Devolve `true` quando removeu.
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

    /// Move o quadro `from` para a posição `to` e mantém a seleção no quadro
    /// movido. `false` quando os índices não existem ou não mudam nada.
    pub fn move_frame(&mut self, from: usize, to: usize) -> bool {
        if from >= self.frames.len() || to >= self.frames.len() || from == to {
            return false;
        }
        let frame = self.frames.remove(from);
        self.frames.insert(to, frame);
        self.current = to;
        true
    }

    /// Ajusta o atraso de um quadro ao byte do fio: `1..=255`, com o valor
    /// aplicado de volta para a tela nunca mostrar um número que não sai.
    pub fn set_delay(&mut self, index: usize, ms: u16) -> Option<u8> {
        let frame = self.frames.get_mut(index)?;
        let applied = ms.clamp(u16::from(MIN_DELAY_MS), u16::from(MAX_DELAY_MS)) as u8;
        frame.delay_ms = applied;
        Some(applied)
    }

    /// Camadas do quadro em edição, de baixo para cima.
    pub fn layers(&self) -> &[Layer] {
        &self.frames[self.current].layers
    }

    /// Camada que o pincel e a borracha alcançam.
    pub fn active_layer(&self) -> usize {
        self.frames[self.current].active
    }

    /// Seleciona uma camada; índice fora da faixa é preso ao último.
    pub fn select_layer(&mut self, index: usize) {
        let frame = &mut self.frames[self.current];
        frame.active = index.min(frame.layers.len() - 1);
    }

    /// Empilha uma camada vazia acima da ativa e a seleciona. `None` no teto
    /// de [`MAX_LAYERS`] — o mesmo teto que o painel publica.
    pub fn add_layer(&mut self) -> Option<usize> {
        let frame = &mut self.frames[self.current];
        if frame.layers.len() >= MAX_LAYERS {
            return None;
        }
        let at = frame.active + 1;
        frame.layers.insert(at, Layer::empty());
        frame.active = at;
        Some(at)
    }

    /// Remove a camada ativa. A última camada não sai: o quadro sempre tem uma
    /// superfície para pintar. Devolve `true` quando removeu.
    pub fn remove_layer(&mut self) -> bool {
        let frame = &mut self.frames[self.current];
        if frame.layers.len() <= 1 {
            return false;
        }
        frame.layers.remove(frame.active);
        if frame.active >= frame.layers.len() {
            frame.active = frame.layers.len() - 1;
        }
        true
    }

    /// Liga/desliga a visibilidade de uma camada. `false` para índice que não
    /// existe.
    pub fn toggle_layer(&mut self, index: usize) -> bool {
        match self.frames[self.current].layers.get_mut(index) {
            Some(layer) => {
                layer.visible = !layer.visible;
                true
            }
            None => false,
        }
    }

    /// Pinta uma tecla pelo slot do keymap na camada ativa. `false` quando o
    /// slot não está na grade medida (nada é inventado para slot fora do
    /// desenho).
    pub fn paint(&mut self, slot: u8, color: [u8; 3]) -> bool {
        match PerKeyFrame::cell_of(slot) {
            Some(index) => {
                let frame = &mut self.frames[self.current];
                frame.layers[frame.active].cells[index] = Some(color);
                true
            }
            None => false,
        }
    }

    /// Apaga um slot da camada ativa (borracha): o pixel volta a ser
    /// transparente e a camada de baixo aparece. `false` para slot fora da
    /// grade.
    pub fn erase(&mut self, slot: u8) -> bool {
        match PerKeyFrame::cell_of(slot) {
            Some(index) => {
                let frame = &mut self.frames[self.current];
                frame.layers[frame.active].cells[index] = None;
                true
            }
            None => false,
        }
    }

    /// Aplica a ferramenta a vários slots de uma vez (o traço livre entrega
    /// uma lista). Devolve quantos slots estavam na grade.
    pub fn apply_slots(&mut self, tool: Tool, slots: &[u8], color: [u8; 3]) -> usize {
        slots
            .iter()
            .filter(|slot| match tool {
                Tool::Brush => self.paint(**slot, color),
                Tool::Eraser => self.erase(**slot),
            })
            .count()
    }

    /// Pinta vários slots de uma vez na camada ativa.
    pub fn paint_slots(&mut self, slots: &[u8], color: [u8; 3]) -> usize {
        self.apply_slots(Tool::Brush, slots, color)
    }

    /// Apaga a camada ativa, mantendo o atraso e as outras camadas.
    pub fn clear_layer(&mut self) {
        let frame = &mut self.frames[self.current];
        frame.layers[frame.active] = Layer::empty();
    }

    /// Apaga todas as camadas do quadro atual, mantendo o atraso e a camada
    /// ativa (uma camada vazia sobra).
    pub fn clear_frame(&mut self) {
        let frame = &mut self.frames[self.current];
        let delay = frame.delay_ms;
        let active = frame.active;
        frame.layers = vec![Layer::empty()];
        frame.active = active.min(frame.layers.len() - 1);
        frame.delay_ms = delay;
    }

    /// Rasteriza um quadro na geometria do painel, em RGB de 3 bytes.
    ///
    /// A grade mantém a proporção do SVG medido (746×236) e é centrada no
    /// painel; o que sobra fica preto, como o fundo do editor. Nenhuma tecla é
    /// esticada para "preencher" o painel.
    pub fn render(&self, index: usize, panel: ScreenPanel) -> Option<Vec<u8>> {
        let frame = self.frames.get(index)?;
        let width = usize::from(panel.width);
        let height = usize::from(panel.height);
        let mut rgb = vec![0u8; width * height * 3];
        let scale = (panel.width as f32 / SVG_WIDTH).min(panel.height as f32 / SVG_HEIGHT);
        let offset_x = (panel.width as f32 - SVG_WIDTH * scale) * 0.5;
        let offset_y = (panel.height as f32 - SVG_HEIGHT * scale) * 0.5;
        for (cell, key) in frame.cells().iter().zip(KEYS.iter()) {
            fill_key(&mut rgb, width, height, key, *cell, scale, offset_x, offset_y);
        }
        Some(rgb)
    }

    /// Todos os quadros prontos para o encoder, na ordem de reprodução.
    pub fn frames_for_plan(&self, panel: ScreenPanel) -> Vec<(Vec<u8>, u8)> {
        self.frames
            .iter()
            .enumerate()
            .filter_map(|(index, frame)| {
                self.render(index, panel)
                    .map(|rgb| (rgb, frame.delay_ms))
            })
            .collect()
    }

    /// Impressão digital do conteúdo (quadros, cores e atrasos).
    ///
    /// A prévia guarda a textura entre quadros do `egui`; sem isto, pintar a
    /// tecla mudaria o modelo e a textura antiga continuaria na tela até o
    /// índice da animação mudar.
    pub fn fingerprint(&self) -> u64 {
        // FNV-1a, só para detectar mudança: não é hash criptográfico.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |byte: u8| {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        };
        for frame in &self.frames {
            eat(frame.delay_ms);
            for layer in &frame.layers {
                eat(u8::from(layer.visible));
                for cell in &layer.cells {
                    match cell {
                        None => eat(0),
                        Some([r, g, b]) => {
                            eat(1);
                            eat(*r);
                            eat(*g);
                            eat(*b);
                        }
                    }
                }
            }
        }
        hash
    }

    /// Retrato neutro da arte, para a biblioteca em disco: sem `egui`, sem
    /// HID, só os quadros e as camadas.
    pub fn snapshot(&self) -> ArtSnapshot {
        ArtSnapshot {
            frames: self
                .frames
                .iter()
                .map(|frame| FrameSnapshot {
                    layers: frame
                        .layers
                        .iter()
                        .map(|layer| LayerSnapshot {
                            cells: layer.cells.clone(),
                            visible: layer.visible,
                        })
                        .collect(),
                    active: frame.active,
                    delay_ms: frame.delay_ms,
                })
                .collect(),
        }
    }

    /// Reconstrói a arte de um retrato, validando o contrato antes de trocar
    /// qualquer quadro: contagem de teclas, atraso `1..=255`, camadas
    /// `1..=MAX_LAYERS` e quadro `1..=MAX_FRAMES`. Um retrato inválido não
    /// deixa a arte pela metade.
    pub fn restore(&mut self, snapshot: &ArtSnapshot) -> Result<(), String> {
        if snapshot.frames.is_empty() {
            return Err(t!("perkey.restore.empty").into_owned());
        }
        if snapshot.frames.len() > MAX_FRAMES {
            return Err(t!(
                "perkey.restore.too_many_frames",
                count = snapshot.frames.len(),
                max = MAX_FRAMES
            )
            .into_owned());
        }
        let mut frames = Vec::with_capacity(snapshot.frames.len());
        for (index, frame) in snapshot.frames.iter().enumerate() {
            if frame.delay_ms < MIN_DELAY_MS || frame.delay_ms > MAX_DELAY_MS {
                return Err(t!(
                    "perkey.restore.delay_out",
                    index = index,
                    delay = frame.delay_ms,
                    min = MIN_DELAY_MS,
                    max = MAX_DELAY_MS
                )
                .into_owned());
            }
            if frame.layers.is_empty() || frame.layers.len() > MAX_LAYERS {
                return Err(t!(
                    "perkey.restore.layers_out",
                    index = index,
                    count = frame.layers.len(),
                    max = MAX_LAYERS
                )
                .into_owned());
            }
            let mut layers = Vec::with_capacity(frame.layers.len());
            for (layer_index, layer) in frame.layers.iter().enumerate() {
                if layer.cells.len() != KEYS.len() {
                    return Err(t!(
                        "perkey.restore.cells_out",
                        index = index,
                        layer = layer_index,
                        count = layer.cells.len(),
                        total = KEYS.len()
                    )
                    .into_owned());
                }
                layers.push(Layer {
                    cells: layer.cells.clone(),
                    visible: layer.visible,
                });
            }
            frames.push(PerKeyFrame {
                active: frame.active.min(layers.len() - 1),
                layers,
                delay_ms: frame.delay_ms,
            });
        }
        self.frames = frames;
        self.current = 0;
        Ok(())
    }

    /// Quadro visível em `elapsed_ms` desde o começo da prévia, respeitando o
    /// atraso de cada quadro. Com atrasos `[100, 200, 100]`: 0..99 → 0,
    /// 100..299 → 1, 300..399 → 2, 400 → 0.
    pub fn preview_index(&self, elapsed_ms: u64) -> usize {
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

    /// Monta o plano pelo encoder de imagem existente.
    ///
    /// `panel` é o que a placa publica; `None` é estado vazio honesto, com o
    /// motivo na mensagem e nenhum byte montado.
    pub fn plan(
        &self,
        panel: Option<ScreenPanel>,
        vendor_id: u16,
        product_id: u16,
        model: &str,
        format: PixelFormat,
        dry_run: bool,
    ) -> Result<ScreenPlan, String> {
        let panel = panel
            .ok_or_else(|| t!("perkey.plan.no_panel").into_owned())?;
        let frames = self.frames_for_plan(panel);
        screen::plan_for_frames(
            vendor_id,
            product_id,
            model,
            u32::from(panel.width),
            u32::from(panel.height),
            &frames,
            format,
            t!("perkey.plan.describe", count = frames.len()).into_owned(),
            dry_run,
        )
    }
}

/// Uma camada num retrato: as células e a visibilidade, sem nada de `egui`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSnapshot {
    pub cells: Vec<Option<[u8; 3]>>,
    pub visible: bool,
}

/// Um quadro num retrato.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameSnapshot {
    pub layers: Vec<LayerSnapshot>,
    pub active: usize,
    pub delay_ms: u8,
}

/// A arte inteira num retrato serializável.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtSnapshot {
    pub frames: Vec<FrameSnapshot>,
}

/// Preenche o retângulo de uma tecla no bitmap RGB, em coordenadas do painel.
fn fill_key(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    key: &GridKey,
    color: [u8; 3],
    scale: f32,
    offset_x: f32,
    offset_y: f32,
) {
    // Um respiro de meio pixel por lado: a grade do SVG tem 6 px de vão, e o
    // pixel do painel é maior que ele em alguns painéis.
    let x0 = ((offset_x + key.x * scale).round() as i64).clamp(0, width as i64) as usize;
    let x1 = ((offset_x + key.right() * scale).round() as i64).clamp(0, width as i64) as usize;
    let y0 = ((offset_y + key.y * scale).round() as i64).clamp(0, height as i64) as usize;
    let y1 = ((offset_y + key.bottom() * scale).round() as i64).clamp(0, height as i64) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let at = (y * width + x) * 3;
            rgb[at..at + 3].copy_from_slice(&color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keygrid::KEYS;

    fn panel() -> ScreenPanel {
        ScreenPanel::KEYBOARD_320X172
    }

    fn art_with_frames(delays: &[u8]) -> PerKeyArt {
        let mut art = PerKeyArt::new();
        for (index, delay) in delays.iter().enumerate() {
            if index > 0 {
                art.add_frame().expect("quadro novo");
            }
            art.set_delay(index, u16::from(*delay)).expect("atraso");
        }
        art
    }

    #[test]
    fn the_frame_delay_is_clamped_to_one_and_255() {
        let mut art = PerKeyArt::new();
        assert_eq!(art.set_delay(0, 0), Some(1), "0 no fio é estático");
        assert_eq!(art.frames()[0].delay_ms, 1);
        assert_eq!(art.set_delay(0, 255), Some(255));
        assert_eq!(art.set_delay(0, 300), Some(255), "acima do byte, prende");
        assert_eq!(art.frames()[0].delay_ms, MAX_DELAY_MS);
        assert_eq!(art.set_delay(9, 40), None, "quadro inexistente não muda");
        // Um quadro só é imagem estática no fio: o codec exige atraso 0, e o
        // plano não inventa um delay que o contrato recusa.
        let plan = art
            .plan(Some(panel()), 0x3151, 0x5030, "HE65 V2", PixelFormat::Rgb565, true)
            .expect("plano");
        assert_eq!(plan.kind, screen::ScreenKind::Image);
        assert_eq!(plan.packets[0][3], 0, "quadro único = imagem estática");
        assert_eq!(plan.frames, 1);
    }

    /// O contador de slots vem só do que está carregado: a camada cheia conta
    /// as posições pintadas, a vazia zera, e o denominador é a grade medida.
    #[test]
    fn the_slot_counter_counts_painted_positions_per_layer() {
        let mut art = PerKeyArt::new();
        assert_eq!(art.current().slot_total(), KEYS.len());
        assert_eq!(
            art.current().filled_in_layer(0),
            Some(0),
            "quadro apagado não tem slot cheio"
        );
        assert!(art.paint(1, [255, 0, 0]));
        assert!(art.paint(2, [0, 255, 0]));
        assert_eq!(art.current().filled_in_layer(0), Some(2));
        let line = art.current().slot_counter_line(0).expect("camada 0");
        assert_eq!(line, format!("camada 1 · 2 de {} slots", KEYS.len()));

        // Uma segunda camada começa vazia; pintar nela não muda a contagem da
        // primeira.
        let second = art.add_layer().expect("camada");
        assert_eq!(art.current().filled_in_layer(second), Some(0));
        assert_eq!(art.current().filled_in_layer(0), Some(2));
        assert!(art.current().filled_in_layer(9).is_none(), "camada inexistente");
        assert!(art.current().slot_counter_line(9).is_none());

        // Apagar devolve o slot à transparência e o contador cai.
        art.select_layer(0);
        art.erase(1);
        assert_eq!(art.current().filled_in_layer(0), Some(1));
    }

    #[test]
    fn frames_are_added_duplicated_removed_and_reordered() {
        let mut art = PerKeyArt::new();
        assert_eq!(art.len(), 1);
        let red = [255, 0, 0];
        assert!(art.paint(1, red));
        let copy = art.duplicate_frame().expect("duplicar");
        assert_eq!(copy, 1);
        assert_eq!(art.len(), 2);
        assert_eq!(art.frames()[1].color(1), Some(red), "a cópia herda a cor");
        let added = art.add_frame().expect("adicionar");
        assert_eq!(added, 2);
        assert_eq!(art.frames()[2].color(1), Some([0, 0, 0]), "novo nasce apagado");
        // Reordenar move o conteúdo junto e segue o quadro movido. A ordem
        // era [pintado, cópia pintada, apagado]; mover o primeiro para o fim
        // deixa [cópia pintada, apagado, pintado].
        assert!(art.move_frame(0, 2));
        assert_eq!(art.selected(), 2);
        assert_eq!(art.frames()[2].color(1), Some(red));
        assert_eq!(art.frames()[1].color(1), Some([0, 0, 0]), "o apagado subiu");
        assert!(!art.move_frame(0, 0), "mover para o mesmo lugar não muda nada");
        assert!(!art.move_frame(0, 9), "índice fora da faixa é recusado");
        // Remover o atual; o último quadro sozinho não sai.
        assert!(art.remove_frame());
        assert_eq!(art.len(), 2);
        assert!(art.remove_frame());
        assert_eq!(art.len(), 1);
        assert!(!art.remove_frame(), "a arte nunca fica sem quadro");
        assert_eq!(art.selected(), 0);
    }

    #[test]
    fn the_editor_stops_at_the_memory_ceiling() {
        let mut art = PerKeyArt::new();
        while art.len() < MAX_FRAMES {
            assert!(art.add_frame().is_some());
        }
        assert_eq!(art.len(), MAX_FRAMES);
        assert!(art.add_frame().is_none(), "tetos de memória do editor");
        assert!(art.duplicate_frame().is_none());
    }

    #[test]
    fn the_preview_follows_each_frame_delay() {
        let art = art_with_frames(&[100, 200, 100]);
        assert_eq!(art.preview_index(0), 0);
        assert_eq!(art.preview_index(99), 0);
        assert_eq!(art.preview_index(100), 1);
        assert_eq!(art.preview_index(299), 1);
        assert_eq!(art.preview_index(300), 2);
        assert_eq!(art.preview_index(399), 2);
        assert_eq!(art.preview_index(400), 0, "a prévia volta ao primeiro quadro");
        assert_eq!(art.preview_index(700), 2, "e recomeça o ciclo no tempo certo");
    }

    #[test]
    fn the_render_paints_the_key_and_leaves_the_gap_black() {
        let mut art = PerKeyArt::new();
        let key = KEYS[0];
        assert!(art.paint(key.slot, [0x12, 0x34, 0x56]));
        let rgb = art.render(0, panel()).expect("quadro");
        assert_eq!(rgb.len(), 320 * 172 * 3);
        let scale = (320.0_f32 / SVG_WIDTH).min(172.0_f32 / SVG_HEIGHT);
        let ox = (320.0_f32 - SVG_WIDTH * scale) * 0.5;
        let oy = (172.0_f32 - SVG_HEIGHT * scale) * 0.5;
        let cx = ((ox + (key.x + key.w * 0.5) * scale) as usize).min(319);
        let cy = ((oy + (key.y + key.h * 0.5) * scale) as usize).min(171);
        let at = (cy * 320 + cx) * 3;
        assert_eq!(&rgb[at..at + 3], &[0x12, 0x34, 0x56]);
        // O vão entre a primeira e a segunda tecla não recebe tinta.
        let gap_x = ((ox + (key.right() + 2.0) * scale) as usize).min(319);
        let gap = (cy * 320 + gap_x) * 3;
        assert_eq!(&rgb[gap..gap + 3], &[0, 0, 0]);
        assert!(art.render(9, panel()).is_none(), "quadro inexistente");
    }

    #[test]
    fn a_slot_outside_the_measured_grid_is_refused() {
        let mut art = PerKeyArt::new();
        assert!(art.paint(1, [1, 2, 3]));
        // 0 não é slot desenhado (a matriz começa em 1) e 127 não tem tecla.
        assert!(!art.paint(0, [1, 2, 3]));
        assert!(!art.paint(127, [1, 2, 3]));
        assert_eq!(art.paint_slots(&[1, 0, 7], [9, 9, 9]), 2);
    }

    #[test]
    fn without_a_published_panel_there_is_no_plan() {
        let art = PerKeyArt::new();
        let error = art
            .plan(None, 0x3151, 0x5030, "HE65 V2", PixelFormat::Rgb565, true)
            .expect_err("sem painel não há plano");
        assert!(error.contains("não publica tela"), "{error}");
        assert!(error.contains("inventada"), "{error}");
    }

    #[test]
    fn painting_changes_the_preview_fingerprint() {
        let mut art = art_with_frames(&[40, 40]);
        let before = art.fingerprint();
        assert!(art.paint(1, [1, 2, 3]));
        assert_ne!(art.fingerprint(), before, "pintar invalida a textura");
        art.select(1);
        let frame_two = art.fingerprint();
        assert!(art.set_delay(1, 41).is_some());
        assert_ne!(art.fingerprint(), frame_two, "mudar o atraso invalida");
        assert_eq!(art.fingerprint(), art.clone().fingerprint(), "estável");
    }

    #[test]
    fn the_confirmed_dry_run_plan_shows_the_dialog_and_sends_nothing() {
        let art = art_with_frames(&[40, 60]);
        let plan = art
            .plan(Some(panel()), 0x3151, 0x5030, "HE65 V2", PixelFormat::Rgb565, true)
            .expect("plano");
        assert!(plan.dry_run, "o editor herda o dry-run padrão");
        let view = crate::app::confirm_view_screen(&plan);
        assert!(view.dry_run, "o diálogo avisa que nada sai");
        assert_eq!(view.primary, crate::confirm::confirm_send_label(true));
        let outcome = screen::run_plan_with(&plan, 0, screen::Control::none())
            .expect("dry-run não abre HID");
        assert!(outcome.simulated);
        assert_eq!(outcome.sent, 0, "nenhuma página foi enviada");
    }

    #[test]
    fn the_plan_is_the_existing_image_encoder_with_one_page_per_frame() {
        let mut art = art_with_frames(&[40, 125]);
        assert!(art.paint(1, [255, 0, 0]));
        let plan = art
            .plan(Some(panel()), 0x3151, 0x5030, "HE65 V2", PixelFormat::Rgb565, true)
            .expect("plano");
        assert_eq!(plan.frames, 2);
        assert_eq!(plan.kind, screen::ScreenKind::Animation);
        assert_eq!(plan.panel.width, 320);
        assert_eq!(plan.delay_ms, 40, "o diálogo mostra o atraso do 1º quadro");
        let per_frame = screen::pages_for(panel(), PixelFormat::Rgb565);
        assert_eq!(plan.total_pages, per_frame * 2);
        // Cabeçalho do codec: cmd, quadro, total de quadros, delay.
        assert_eq!(plan.packets[0][1], 0);
        assert_eq!(plan.packets[0][2], 2);
        assert_eq!(plan.packets[0][3], 40);
        assert_eq!(plan.packets[per_frame][1], 1);
        assert_eq!(plan.packets[per_frame][3], 125, "atraso por quadro no fio");
        assert!(plan.dry_run);
    }

    // ------------------------------------------------------- pincel, borracha, camadas

    #[test]
    fn the_brush_paints_and_the_eraser_reveals_the_layer_below() {
        let mut art = PerKeyArt::new();
        let slot = KEYS[0].slot;
        // Camada de fundo vermelha.
        assert!(art.paint(slot, [255, 0, 0]));
        assert_eq!(art.current().color(slot), Some([255, 0, 0]));
        // Segunda camada por cima, azul.
        assert_eq!(art.add_layer(), Some(1));
        assert_eq!(art.active_layer(), 1);
        assert!(art.paint(slot, [0, 0, 255]));
        assert_eq!(art.current().color(slot), Some([0, 0, 255]), "o topo vence");
        // A borracha apaga só a camada ativa: o vermelho de baixo reaparece.
        assert!(art.erase(slot));
        assert_eq!(art.current().color(slot), Some([255, 0, 0]));
        assert_eq!(
            art.current().layer_color(1, slot),
            Some(None),
            "a camada de cima ficou transparente, não preta"
        );
        // A ferramenta aplica o traço inteiro de uma vez. Na camada ativa (topo)
        // o pixel já foi apagado; a borracha de novo não alcança a de baixo.
        let slots = [slot, KEYS[1].slot];
        assert_eq!(art.apply_slots(Tool::Eraser, &slots, [9, 9, 9]), 2);
        assert_eq!(art.current().color(slot), Some([255, 0, 0]), "o fundo continua");
        // Apagar o fundo também deixa o pixel preto (nada pintado embaixo).
        art.select_layer(0);
        assert!(art.erase(slot));
        assert_eq!(art.current().color(slot), Some([0, 0, 0]));
    }

    #[test]
    fn a_hidden_layer_leaves_the_composition_but_stays_in_the_frame() {
        let mut art = PerKeyArt::new();
        let slot = KEYS[0].slot;
        assert!(art.paint(slot, [10, 20, 30]));
        assert!(art.toggle_layer(0));
        assert_eq!(art.layers()[0].visible, false);
        assert_eq!(art.current().color(slot), Some([0, 0, 0]), "oculta não compõe");
        let rgb = art.render(0, panel()).expect("quadro");
        assert_eq!(rgb.len(), 320 * 172 * 3);
        assert!(rgb.chunks_exact(3).all(|pixel| pixel == [0, 0, 0]));
        // Voltar a mostrar devolve o desenho, sem repintar.
        assert!(art.toggle_layer(0));
        assert_eq!(art.current().color(slot), Some([10, 20, 30]));
        assert!(!art.toggle_layer(9), "camada inexistente não muda nada");
    }

    #[test]
    fn layers_stop_at_the_panel_ceiling_and_the_last_one_never_leaves() {
        let mut art = PerKeyArt::new();
        while art.layers().len() < MAX_LAYERS {
            assert!(art.add_layer().is_some());
        }
        assert_eq!(art.layers().len(), MAX_LAYERS);
        assert!(art.add_layer().is_none(), "teto de camadas do painel");
        assert_eq!(art.active_layer(), MAX_LAYERS - 1);
        while art.layers().len() > 1 {
            assert!(art.remove_layer());
        }
        assert!(!art.remove_layer(), "o quadro nunca fica sem camada");
        assert_eq!(art.layers().len(), 1);
        assert_eq!(art.active_layer(), 0);
    }

    #[test]
    fn clearing_a_layer_keeps_the_others_and_clearing_the_frame_keeps_the_delay() {
        let mut art = PerKeyArt::new();
        let slot = KEYS[0].slot;
        art.paint(slot, [1, 2, 3]);
        art.add_layer().expect("camada");
        art.paint(slot, [4, 5, 6]);
        art.set_delay(0, 77).expect("atraso");
        art.clear_layer();
        assert_eq!(art.current().color(slot), Some([1, 2, 3]), "só o topo saiu");
        art.select_layer(0);
        art.clear_layer();
        assert_eq!(art.current().color(slot), Some([0, 0, 0]));
        art.paint(slot, [7, 8, 9]);
        art.clear_frame();
        assert_eq!(art.current().color(slot), Some([0, 0, 0]));
        assert_eq!(art.layers().len(), 1);
        assert_eq!(art.frames()[0].delay_ms, 77, "limpar não muda o atraso");
    }

    #[test]
    fn a_snapshot_restores_the_frames_and_refuses_an_invalid_one() {
        let mut art = art_with_frames(&[30, 90]);
        art.select(0);
        let slot = KEYS[2].slot;
        art.paint(slot, [12, 34, 56]);
        art.add_layer().expect("camada");
        art.paint(slot, [200, 100, 50]);
        art.toggle_layer(0); // fundo oculto
        let snapshot = art.snapshot();
        assert_eq!(snapshot.frames.len(), 2);
        assert_eq!(snapshot.frames[0].layers.len(), 2);
        assert!(!snapshot.frames[0].layers[0].visible);

        let mut other = PerKeyArt::new();
        other.restore(&snapshot).expect("retrato válido");
        assert_eq!(other.snapshot(), snapshot);
        assert_eq!(other.current().color(slot), Some([200, 100, 50]));
        assert_eq!(other.frames()[1].delay_ms, 90);

        // Atraso 0 não entra: no fio ele significa imagem estática.
        let mut bad = snapshot.clone();
        bad.frames[0].delay_ms = 0;
        let error = other.restore(&bad).expect_err("atraso 0 é recusado");
        assert!(error.contains("fora de"), "{error}");
        assert_eq!(other.snapshot(), snapshot, "recusa não troca a arte");

        // Célula a menos: o retrato não bate com a grade medida.
        let mut bad = snapshot.clone();
        bad.frames[0].layers[0].cells.pop();
        let error = other.restore(&bad).expect_err("célula a menos");
        assert!(error.contains("células"), "{error}");

        let mut empty = snapshot.clone();
        empty.frames.clear();
        assert!(other.restore(&empty).is_err());
    }
}
