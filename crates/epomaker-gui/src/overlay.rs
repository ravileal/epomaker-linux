//! O painel estático de espera e o painel curto de erro.
//!
//! O app oficial cobre a tela com frases de espera durante cada operação
//! ("Inicializando o dispositivo, aguarde…", "Lendo a configuração do
//! dispositivo, aguarde…", "Inicialização concluída, transferindo…") e mostra
//! um aviso quando a operação falha. Esta janela fazia as duas coisas só na
//! linha de status, no pé da tela — quem estava olhando o centro do painel não
//! via nada.
//!
//! Aqui a espera vira um [`Notice`] de uma linha ([`Notice::waiting`]) e o
//! aviso de erro é o mesmo `Notice` que já foi publicado na barra. Dois painéis
//! **estáticos**: sem animação, sem fila, sem tempo de vida. O de espera existe
//! enquanto o [`crate::app::Job`] existe; o de erro fica até o operador fechar
//! ou até o próximo evento.
//!
//! Este módulo não abre transporte, não monta frame e não escreve nada: recebe
//! o rótulo do trabalho e devolve texto.

use rust_i18n::t;


use crate::notice::{Domain, Notice, WaitStep};

/// A etapa que o rótulo do trabalho descreve.
///
/// Os rótulos são os que o próprio app passa ao `start`/`start_cancellable`
/// ("lendo 8 páginas do mapa de teclas", "enviando um frame do mouse", …). A
/// classificação é por prefixo, e o que não casa cai em [`WaitStep::Working`] —
/// nunca inventa uma etapa mais específica do que o rótulo diz.
pub fn step_for_label(label: &str) -> WaitStep {
    let label = label.to_ascii_lowercase();
    let first = label.split_whitespace().next().unwrap_or("");
    match first {
        "procurando" | "enumerando" | "searching" | "enumerating" | "buscando" => {
            WaitStep::Connecting
        }
        "lendo" | "capturando" | "abrindo" | "reading" | "capturing" | "opening" | "leyendo"
        | "abriendo" => WaitStep::ReadingConfig,
        "planejando" | "dividindo" | "transferindo" | "planning" | "splitting" | "transferring"
        | "planificando" | "dividiendo" | "transfiriendo" => WaitStep::Transferring,
        "decodificando" | "carregando" | "importando" | "decoding" | "loading" | "importing"
        | "cargando" => WaitStep::Loading,
        _ => WaitStep::Working,
    }
}

/// O aviso de espera de um trabalho em curso.
pub fn wait_notice(domain: Domain, label: &str) -> Notice {
    Notice::waiting_with(domain, step_for_label(label), label)
}

/// A linha de erro que merece o painel curto, ou `None` quando o aviso é
/// sucesso/espera.
///
/// Só recusa, divergência, falha de IO e cancelamento abrem o painel: pintar
/// um sucesso no meio da tela repetiria a barra sem necessidade.
pub fn error_line(notice: &Notice) -> Option<String> {
    let (ok, text) = notice.line();
    if ok {
        None
    } else {
        Some(text)
    }
}

/// Desenha o painel de espera no topo do centro da janela.
///
/// Devolve `true` quando o operador pediu para cancelar; quem chama decide o
/// que fazer com o pedido (o cancelamento já existe em [`crate::app::GuiApp`]).
pub fn draw_wait(
    ctx: &egui::Context,
    theme: &crate::theme::Theme,
    notice: &Notice,
    progress: Option<(usize, usize)>,
    cancellable: bool,
) -> bool {
    let p = theme.palette;
    let mut cancel = false;
    egui::Area::new(egui::Id::new("overlay-espera"))
        .anchor(egui::Align2::CENTER_TOP, egui::Vec2::new(0.0, 56.0))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.surface_raised)
                .stroke(egui::Stroke::new(1.0_f32, p.border))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let step = match &notice.kind {
                            crate::notice::NoticeKind::Waiting { step, .. } => *step,
                            _ => WaitStep::Working,
                        };
                        ui.label(
                            egui::RichText::new(step.title())
                                .size(theme.type_scale.body)
                                .color(p.text),
                        );
                    });
                    let detail = match &notice.kind {
                        crate::notice::NoticeKind::Waiting { detail, step } => match detail {
                            Some(detail) => format!("{} · {detail}", step.detail()),
                            None => step.detail().to_string(),
                        },
                        _ => String::new(),
                    };
                    if !detail.is_empty() {
                        ui.label(
                            egui::RichText::new(detail)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    }
                    if let Some((done, total)) = progress {
                        let fraction = if total == 0 {
                            0.0
                        } else {
                            (done as f32 / total as f32).clamp(0.0, 1.0)
                        };
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .text(format!("{done}/{total}"))
                                .desired_width(380.0),
                        );
                    }
                    if cancellable {
                        ui.add_space(theme.spacing.xs);
                        if ui.button(t!("common.cancel").into_owned()).clicked() {
                            cancel = true;
                        }
                    }
                });
        });
    cancel
}

/// Desenha o painel curto de erro. Devolve `true` quando foi fechado.
///
/// Sem contagem regressiva e sem animação: o texto é o mesmo `Notice` já
/// publicado na barra, e o painel some no clique de "Fechar" ou quando outro
/// evento o substitui.
pub fn draw_error(ctx: &egui::Context, theme: &crate::theme::Theme, line: &str) -> bool {
    let p = theme.palette;
    let mut dismissed = false;
    egui::Area::new(egui::Id::new("overlay-erro"))
        .anchor(egui::Align2::CENTER_TOP, egui::Vec2::new(0.0, 56.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.surface_raised)
                .stroke(egui::Stroke::new(1.0_f32, p.danger))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.horizontal(|ui| {
                        crate::widgets::pill(ui, theme, &t!("overlay.warning").into_owned(), crate::widgets::PillTone::Danger);
                        ui.label(
                            egui::RichText::new(line)
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button(t!("overlay.close").into_owned()).clicked() {
                            dismissed = true;
                        }
                    });
                });
        });
    dismissed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_job_label_maps_to_the_vendor_step_it_describes() {
        assert_eq!(
            step_for_label("procurando placas HID"),
            WaitStep::Connecting
        );
        assert_eq!(
            step_for_label("lendo 8 páginas do mapa de teclas"),
            WaitStep::ReadingConfig
        );
        assert_eq!(
            step_for_label("capturando regiões"),
            WaitStep::ReadingConfig
        );
        assert_eq!(
            step_for_label("enviando um frame do mouse"),
            WaitStep::Working
        );
        assert_eq!(
            step_for_label("planejando a animação (0 quadros)"),
            WaitStep::Transferring
        );
        assert_eq!(
            step_for_label("decodificando a imagem da tela"),
            WaitStep::Loading
        );
        // Um rótulo desconhecido não inventa etapa: fica no genérico.
        assert_eq!(step_for_label("trabalho curto"), WaitStep::Working);
        // Maiúscula no início não muda a classe.
        assert_eq!(step_for_label("Lendo o arquivo"), WaitStep::ReadingConfig);
    }

    #[test]
    fn a_waiting_notice_keeps_the_job_label_as_the_detail() {
        let notice = wait_notice(Domain::Keymap, "lendo 8 páginas do mapa de teclas");
        let (ok, text) = notice.line();
        assert!(ok, "{text}");
        assert!(text.contains("Lendo a configuração do dispositivo"), "{text}");
        assert!(text.contains("lendo 8 páginas do mapa de teclas"), "{text}");
        assert!(text.contains("teclado"), "a área vem do domínio: {text}");
    }

    #[test]
    fn only_a_failure_opens_the_short_error_panel() {
        let success = Notice::landed(Domain::Keymap, 1);
        assert_eq!(error_line(&success), None);
        let wait = Notice::waiting(Domain::Screen, WaitStep::Loading);
        assert_eq!(error_line(&wait), None, "espera não é erro");

        let refusal = Notice::refused(
            Domain::Settings,
            crate::notice::NoticeCode::AdvancedOff,
            "ligue o switch",
        );
        let line = error_line(&refusal).expect("recusa abre o painel");
        assert!(line.contains("recusado"), "{line}");
        assert!(line.contains("E-ADV-01"), "{line}");

        let failed = Notice::io_failed(Domain::Mouse, "HID caiu");
        assert!(error_line(&failed).is_some(), "falha de IO abre o painel");
    }
}
