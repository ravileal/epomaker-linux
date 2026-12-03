//! The Screen screen: image, animation and the simple commands.

#[allow(unused_imports)]
use crate::prelude::*;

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
}


impl Default for ScreenImageForm {
    fn default() -> Self {
        Self {
            path: String::new(),
            format: PixelFormat::Rgb565,
            preview: None,
            error: None,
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
    pub(crate) geometry: Option<(u32, u32)>,
    pub(crate) error: Option<String>,
}


impl Default for ScreenAnimationForm {
    fn default() -> Self {
        Self {
            dir: String::new(),
            delay_ms: 40,
            format: PixelFormat::Rgb565,
            files: Vec::new(),
            geometry: None,
            error: None,
        }
    }
}


/// The "Comandos simples" card state.
pub(crate) struct ScreenSimpleForm {
    pub(crate) language: ScreenLanguage,
    pub(crate) brightness: u8,
    pub(crate) effect: u8,
}


impl Default for ScreenSimpleForm {
    fn default() -> Self {
        Self {
            language: ScreenLanguage::English,
            brightness: 60,
            effect: 0,
        }
    }
}


#[derive(Default)]
pub(crate) struct ScreenForm {
    pub(crate) image: ScreenImageForm,
    pub(crate) animation: ScreenAnimationForm,
    pub(crate) simple: ScreenSimpleForm,
}



/// How many pages the dialog samples (first + last, no overlap).
pub(crate) fn sample_count(plan: &ScreenPlan) -> usize {
    plan.first.len() + plan.last.len()
}

pub(crate) struct ScreenPage {
    pub(crate) screen_form: ScreenForm,
    pub(crate) screen_outcome: Option<ScreenOutcome>,
}

impl Default for ScreenPage {
    fn default() -> Self {
        Self {
            screen_form: ScreenForm::default(),
            screen_outcome: None,
        }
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
    /// Screenshot/startup path: decode inline so the deterministic flags can
    /// open the confirmation dialog without waiting for a worker.
    pub(crate) fn decode_screen_image_now(&mut self) {
        let form = &mut self.pages.screen.screen_form.image;
        form.preview = None;
        form.error = None;
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some("escolha um arquivo PNG ou JPEG".to_string());
            return;
        }
        match screen::load_image(std::path::Path::new(&path))
            .and_then(|loaded| screen::panel_for(loaded.width, loaded.height).map(|_| loaded))
        {
            Ok(loaded) => {
                form.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                })
            }
            Err(error) => form.error = Some(error),
        }
    }
    /// Screenshot/startup path for the animation dialog: plan inline.
    pub(crate) fn plan_screen_animation_now(&mut self) {
        let Some(board) = self.board() else {
            return;
        };
        let form = &self.pages.screen.screen_form.animation;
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
        let path = form.path.trim().to_string();
        if path.is_empty() {
            form.error = Some("escolha um arquivo PNG ou JPEG".to_string());
            return;
        }
        if self.job.is_some() {
            form.error = Some("espere o job atual terminar antes de decodificar".to_string());
            return;
        }
        let (tx, rx) = channel();
        let file = PathBuf::from(path.clone());
        std::thread::spawn(move || {
            let result = screen::load_image(&file)
                .and_then(|loaded| screen::panel_for(loaded.width, loaded.height).map(|_| loaded));
            let _ = tx.send(Msg::ScreenLoaded(result.map(|loaded| (path, loaded))));
        });
        if let Err(error) = self.start("decodificando a imagem da tela", rx) {
            self.note(false, error);
        }
    }
    /// List the animation directory in natural order and check that every
    /// frame shares the first frame's published geometry.
    pub(crate) fn reload_screen_animation(&mut self) {
        let form = &mut self.pages.screen.screen_form.animation;
        form.files.clear();
        form.geometry = None;
        form.error = None;
        let dir = form.dir.trim().to_string();
        if dir.is_empty() {
            form.error = Some("escolha um diretório com PNG/JPEG numerados".to_string());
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
                    form.error = Some(format!(
                        "{}: {}x{} e o primeiro quadro é {}x{}; todos os quadros precisam \
                         da mesma geometria",
                        path.display(),
                        dimensions.0,
                        dimensions.1,
                        first.0,
                        first.1
                    ));
                    return;
                }
                Some(_) => {}
            }
        }
        form.files = files;
        form.geometry = geometry;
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
            return;
        }
        let Some(preview) = self.pages.screen.screen_form.image.preview.as_ref() else {
            self.note(false, "carregue um arquivo antes de enviar");
            return;
        };
        if preview.path != self.pages.screen.screen_form.image.path.trim() {
            self.note(
                false,
                "o caminho mudou depois de carregar; clique em Carregar para o preview                  voltar a bater com o arquivo",
            );
            return;
        }
        let loaded = preview.loaded.clone();
        if let Some(declared) = self.screen_panel() {
            if u32::from(declared.width) != loaded.width
                || u32::from(declared.height) != loaded.height
            {
                self.note(
                    false,
                    format!(
                        "a placa declara {}x{}; a imagem é {}x{}; nada foi enviado",
                        declared.width, declared.height, loaded.width, loaded.height
                    ),
                );
                return;
            }
        }
        let format = self.pages.screen.screen_form.image.format;
        let origin = self.pages.screen.screen_form.image.path.trim().to_string();
        match screen::plan_for_pixels(
            board.vendor_id,
            board.product_id,
            &board.model,
            loaded.width,
            loaded.height,
            &loaded.rgb,
            format,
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
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
            return;
        }
        let form = &self.pages.screen.screen_form.animation;
        if form.files.is_empty() {
            self.note(false, "liste um diretório de quadros antes de enviar");
            return;
        }
        if let (Some(declared), Some((width, height))) = (self.screen_panel(), form.geometry) {
            if u32::from(declared.width) != width || u32::from(declared.height) != height {
                self.note(
                    false,
                    format!(
                        "a placa declara {}x{}; os quadros são {width}x{height}; nada foi enviado",
                        declared.width, declared.height
                    ),
                );
                return;
            }
        }
        let format = form.format;
        let delay_ms = form.delay_ms;
        let dir = form.dir.trim().to_string();
        if self.job.is_some() {
            self.note(false, "espere o job atual terminar antes de planejar");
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
            let result = screen::plan_for_animation_with(
                vid,
                pid,
                &model,
                std::path::Path::new(&dir),
                format,
                delay_ms,
                dry_run,
                control,
            )
            .map_err(|error| error.into_message());
            let _ = tx.send(Msg::ScreenPlanned(result));
        });
        if let Err(error) =
            self.start_cancellable("planejando a animação (0 quadros)", rx, Some(token))
        {
            self.note(false, error);
        }
    }
    pub(crate) fn open_confirm_for_simple(&mut self, command: SimpleCommand) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if board.screen.is_none() {
            self.note(
                false,
                board
                    .screen_reason
                    .clone()
                    .unwrap_or_else(|| "o catálogo não declara tela para esta placa".to_string()),
            );
            return;
        }
        if !self.advanced {
            self.note(false, "a aba Tela está atrás do switch \"avançado\"");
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
    pub(crate) fn execute_screen_plan(&mut self, plan: ScreenPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Screen,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.note(false, refusal.message());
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
                    self.note(
                        true,
                        format!(
                            "dry-run: planilha de {} página(s) montada, nada foi enviado à tela",
                            plan.total_pages
                        ),
                    );
                }
                Err(error) => self.note(false, error),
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
            format!(
                "enviando {} página(s) de tela ({} ms entre elas)",
                plan.total_pages, plan.page_gap_ms
            ),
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
                "Tela do dispositivo",
                Some("nenhuma placa selecionada"),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Selecione uma placa: a aba só oferece o que o catálogo declara \
                             para o par USB resolvido.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            return;
        };

        if board.screen.is_none() {
            widgets::card(
                ui,
                &theme,
                "Tela do dispositivo",
                Some("medido no catálogo desta placa"),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(widgets::strong(&theme, &board.model, theme.type_scale.body));
                        widgets::pill(ui, &theme, "sem tela declarada", PillTone::Danger);
                    });
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            board
                                .screen_reason
                                .clone()
                                .unwrap_or_else(|| "o catálogo não declara tela".to_string()),
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                    ui.add_space(theme.spacing.sm);
                    ui.label(
                        RichText::new(
                            "Por isso esta aba não oferece imagem, animação nem comando: \
                             nenhum botão aparece, em vez de um botão que talvez pinte uma \
                             tela que a placa não tem. O mesmo vale para o painel OLED e a \
                             cor de tela do `screen-sync`, que continuam só na CLI.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                    );
                },
            );
            return;
        }

        let screen_info = board.screen.clone().expect("verificado acima");
        let geometry = board.screen_geometry().unwrap_or_else(|| "—".to_string());
        widgets::card(
            ui,
            &theme,
            "Tela do dispositivo",
            Some(&format!("{} · {geometry}", board.model)),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04x}:{:04x}", board.vendor_id, board.product_id))
                            .monospace()
                            .size(theme.type_scale.mono)
                            .color(p.text_muted),
                    );
                    widgets::pill(ui, &theme, "não verificado em hardware", PillTone::Danger);
                });
                ui.add_space(theme.spacing.sm);
                ui.label(
                    RichText::new(format!(
                        "confiança: {} · {}",
                        confidence_label(screen_info.confidence),
                        screen_info.source
                    ))
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.label(
                    RichText::new(
                        "Caminho do app: imagem 0x25 (RGB565) ou 0x29 (RGB888), cabeçalho \
                         [cmd, quadro, total, delay, página LE16, len, ck], 56 B por página, \
                         5 ms entre páginas. Os bytes vêm do codec (sonix-codec/src/screen.rs); \
                         nenhum frame foi confirmado numa placa real.",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
            },
        );
        ui.add_space(theme.spacing.xl);

        if !self.advanced {
            widgets::card(
                ui,
                &theme,
                "Atrás do switch \"avançado\"",
                Some("não verificado em hardware"),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Esta aba envia frames de tela que nenhuma bancada confirmou. \
                             Ligue \"avançado\" no topo para liberar a imagem, a animação e os \
                             comandos simples; sem o switch, só a explicação aparece.",
                        )
                        .size(theme.type_scale.small)
                        .color(p.warn),
                    );
                },
            );
            return;
        }

        let mut action: Option<ScreenUiAction> = None;
        let busy = self.job.is_some();

        // ------------------------------------------------------- imagem
        self.ensure_screen_texture(ui.ctx());
        let form = &mut self.pages.screen.screen_form.image;
        widgets::card(
            ui,
            &theme,
            "Imagem na tela",
            Some("arquivo → páginas de 56 B na camada 1"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("arquivo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.path)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(!busy, egui::Button::new("Escolher arquivo…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickImage);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.path.trim().is_empty(),
                            egui::Button::new("Carregar"),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadImage);
                    }
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, "RGB565 (0x25)");
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888 (0x29)");
                });
                if let Some(error) = &form.error {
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
                                RichText::new(format!(
                                    "{}×{} pixels · {} B de RGB",
                                    loaded.width,
                                    loaded.height,
                                    loaded.rgb.len()
                                ))
                                .size(theme.type_scale.small)
                                .color(p.text),
                            );
                            if let Ok(panel) = screen::panel_for(loaded.width, loaded.height) {
                                ui.label(
                                    RichText::new(format!(
                                        "{} páginas em RGB565 · {} em RGB888 (56 B/página)",
                                        screen::pages_for(panel, PixelFormat::Rgb565),
                                        screen::pages_for(panel, PixelFormat::Rgb888)
                                    ))
                                    .size(theme.type_scale.small)
                                    .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "formato escolhido: {} → {} páginas",
                                        if form.format == PixelFormat::Rgb565 {
                                            "rgb565"
                                        } else {
                                            "rgb888"
                                        },
                                        screen::pages_for(panel, form.format)
                                    ))
                                    .size(theme.type_scale.small)
                                    .color(p.info),
                                );
                            }
                        });
                    });
                    let can = !busy;
                    if ui
                        .add_enabled(can, egui::Button::new("Enviar imagem…"))
                        .on_disabled_hover_text("espere o envio atual terminar")
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmImage);
                    }
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------------ animação
        let form = &mut self.pages.screen.screen_form.animation;
        widgets::card(
            ui,
            &theme,
            "Animação",
            Some("diretório de quadros, ordem natural dos nomes"),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("pasta")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.dir)
                            .desired_width((ui.available_width() - 150.0).max(120.0)),
                    );
                    if ui
                        .add_enabled(!busy, egui::Button::new("Escolher pasta…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::PickAnimation);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && !form.dir.trim().is_empty(),
                            egui::Button::new("Listar quadros"),
                        )
                        .clicked()
                    {
                        action = Some(ScreenUiAction::LoadAnimation);
                    }
                    ui.label(
                        RichText::new("delay por quadro (ms)")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut form.delay_ms)
                            .range(1..=255)
                            .speed(1.0),
                    );
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb565, "RGB565");
                    ui.selectable_value(&mut form.format, PixelFormat::Rgb888, "RGB888");
                });
                if let Some(error) = &form.error {
                    ui.label(
                        RichText::new(error)
                            .size(theme.type_scale.small)
                            .color(p.danger),
                    );
                }
                if !form.files.is_empty() {
                    let count = form.files.len();
                    ui.label(
                        RichText::new(format!(
                            "{count} quadro(s), na ordem em que serão enviados:"
                        ))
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
                                    RichText::new(format!(
                                        "quadro {index:>2} · {}",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    ))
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
                                RichText::new(format!(
                                    "{width}×{height} · {} páginas por quadro · {pages} páginas \
                                     no total · delay {} ms",
                                    screen::pages_for(panel, form.format),
                                    form.delay_ms
                                ))
                                .size(theme.type_scale.small)
                                .color(p.info),
                            );
                        }
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Enviar animação…"))
                        .clicked()
                    {
                        action = Some(ScreenUiAction::ConfirmAnimation);
                    }
                }
            },
        );
        ui.add_space(theme.spacing.xl);

        // ------------------------------------------------ comandos simples
        let simple = &mut self.pages.screen.screen_form.simple;
        widgets::card(
            ui,
            &theme,
            "Comandos simples",
            Some("um frame de 64 B por comando"),
            |ui| {
                egui::Grid::new("tela-comandos")
                    .num_columns(4)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("relógio").size(theme.type_scale.small));
                        ui.label(
                            RichText::new("hora local no frame 0x28")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar relógio…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clock));
                        }
                        ui.end_row();

                        ui.label(RichText::new("limpar").size(theme.type_scale.small));
                        ui.label(
                            RichText::new("0xAC, confere o ack AC AA AA 55 55")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        ui.label("");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Limpar tela…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Clear));
                        }
                        ui.end_row();

                        ui.label(RichText::new("idioma").size(theme.type_scale.small));
                        egui::ComboBox::from_id_salt("tela-idioma")
                            .selected_text(screen::language_label(simple.language))
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for language in [
                                    ScreenLanguage::Chinese,
                                    ScreenLanguage::English,
                                    ScreenLanguage::Japanese,
                                ] {
                                    ui.selectable_value(
                                        &mut simple.language,
                                        language,
                                        screen::language_label(language),
                                    );
                                }
                            });
                        ui.label("0x27");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar idioma…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Language(
                                simple.language,
                            )));
                        }
                        ui.end_row();

                        ui.label(RichText::new("brilho").size(theme.type_scale.small));
                        ui.add(egui::Slider::new(&mut simple.brightness, 0..=100));
                        ui.label("0x2E");
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar brilho…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(
                                SimpleCommand::Brightness(simple.brightness),
                            ));
                        }
                        ui.end_row();

                        ui.label(RichText::new("efeito").size(theme.type_scale.small));
                        ui.add(
                            egui::DragValue::new(&mut simple.effect)
                                .range(0..=255)
                                .speed(1.0),
                        );
                        ui.label(
                            RichText::new("0x2B · byte cru, sem vocabulário publicado")
                                .size(theme.type_scale.small)
                                .color(p.text_muted),
                        );
                        if ui
                            .add_enabled(!busy, egui::Button::new("Enviar efeito…"))
                            .clicked()
                        {
                            action = Some(ScreenUiAction::ConfirmSimple(SimpleCommand::Effect(
                                simple.effect,
                            )));
                        }
                        ui.end_row();
                    });
            },
        );

        if let Some(outcome) = &self.pages.screen.screen_outcome {
            let (ok, _) = screen_note(outcome);
            ui.add_space(theme.spacing.xl);
            widgets::card(
                ui,
                &theme,
                "Último envio",
                Some(if outcome.simulated {
                    "simulado — nada foi enviado"
                } else if ok {
                    "enviado e confirmado"
                } else {
                    "enviado sem confirmação"
                }),
                |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} página(s) · {} ms{}",
                            outcome.sent,
                            outcome.elapsed_ms,
                            outcome
                                .ack
                                .as_ref()
                                .map(|ack| format!(" · {ack}"))
                                .unwrap_or_default()
                        ))
                        .size(theme.type_scale.small)
                        .color(if outcome.simulated {
                            p.info
                        } else if ok {
                            p.text
                        } else {
                            p.danger
                        }),
                    );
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
            Some(ScreenUiAction::LoadAnimation) => self.reload_screen_animation(),
            Some(ScreenUiAction::ConfirmImage) => self.open_confirm_for_screen_image(),
            Some(ScreenUiAction::ConfirmAnimation) => self.open_confirm_for_screen_animation(),
            Some(ScreenUiAction::ConfirmSimple(command)) => self.open_confirm_for_simple(command),
            None => {}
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
        std::mem::swap(&mut app.pages.screen, self);
        app.screen_tab(ui);
        std::mem::swap(&mut app.pages.screen, self);
        None
    }
}
