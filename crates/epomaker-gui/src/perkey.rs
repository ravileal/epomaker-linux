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

use crate::keygrid::{GridKey, KEYS, SVG_HEIGHT, SVG_WIDTH};
use crate::screen::{self, PixelFormat, ScreenPanel, ScreenPlan};

/// Maior atraso que o byte 3 do frame aceita.
pub const MAX_DELAY_MS: u8 = 255;
/// Menor atraso válido de um quadro (0 = imagem estática no fio).
pub const MIN_DELAY_MS: u8 = 1;
/// Atraso com que um quadro novo nasce.
pub const DEFAULT_DELAY_MS: u8 = 40;
/// Tetos de memória do editor: o painel medido aceita 50 quadros; 64 dá
/// margem sem deixar a prévia alocar sem limite.
pub const MAX_FRAMES: usize = 64;

/// Um quadro: uma cor RGB por tecla da grade, mais o atraso de exibição.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerKeyFrame {
    /// Uma cor por tecla, na ordem de [`KEYS`]. `[0, 0, 0]` é apagado.
    pub cells: Vec<[u8; 3]>,
    /// Atraso em ms, sempre `1..=255`.
    pub delay_ms: u8,
}

impl PerKeyFrame {
    /// Quadro apagado com o atraso padrão.
    pub fn blank() -> Self {
        Self {
            cells: vec![[0, 0, 0]; KEYS.len()],
            delay_ms: DEFAULT_DELAY_MS,
        }
    }

    /// Índice da tecla na grade para um slot de keymap, se ele for desenhado.
    pub fn cell_of(slot: u8) -> Option<usize> {
        KEYS.iter().position(|key| key.slot == slot)
    }

    /// Cor de um slot, quando ele está na grade.
    pub fn color(&self, slot: u8) -> Option<[u8; 3]> {
        Self::cell_of(slot).and_then(|index| self.cells.get(index).copied())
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

    /// Pinta uma tecla pelo slot do keymap. `false` quando o slot não está na
    /// grade medida (nada é inventado para slot fora do desenho).
    pub fn paint(&mut self, slot: u8, color: [u8; 3]) -> bool {
        match PerKeyFrame::cell_of(slot) {
            Some(index) => {
                self.frames[self.current].cells[index] = color;
                true
            }
            None => false,
        }
    }

    /// Pinta vários slots de uma vez (o traço livre entrega uma lista).
    pub fn paint_slots(&mut self, slots: &[u8], color: [u8; 3]) -> usize {
        slots
            .iter()
            .filter(|slot| self.paint(**slot, color))
            .count()
    }

    /// Apaga o quadro atual, mantendo o atraso.
    pub fn clear_frame(&mut self) {
        let delay = self.frames[self.current].delay_ms;
        self.frames[self.current] = PerKeyFrame {
            cells: vec![[0, 0, 0]; KEYS.len()],
            delay_ms: delay,
        };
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
        for (cell, key) in frame.cells.iter().zip(KEYS.iter()) {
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
            for cell in &frame.cells {
                eat(cell[0]);
                eat(cell[1]);
                eat(cell[2]);
            }
        }
        hash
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
        let panel = panel.ok_or_else(|| {
            "a placa detectada não publica tela: nada foi montado, e nenhuma geometria \
             foi inventada"
                .to_string()
        })?;
        let frames = self.frames_for_plan(panel);
        screen::plan_for_frames(
            vendor_id,
            product_id,
            model,
            u32::from(panel.width),
            u32::from(panel.height),
            &frames,
            format,
            format!(
                "editor por tecla · {} quadro(s) · grade medida HE65 V2",
                frames.len()
            ),
            dry_run,
        )
    }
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
}
