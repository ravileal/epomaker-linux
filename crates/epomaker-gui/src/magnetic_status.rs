//! O catálogo de status do fornecedor, traduzido para as falhas que este app
//! realmente tem — sem inventar código.
//!
//! O bundle do app v4 publica cinco nomes de status no painel de mensagens:
//!
//! | nome do fornecedor | onde está | o que é |
//! |---|---|---|
//! | `Invalid parameter` (`INVALID_PARAMS`, 无效参数) | `5789724e.js` (i18n), usado quando `validate()` falha (`42006696.js`) | recusa **antes** de qualquer frame |
//! | `Execution failed` (执行失败) | `5789724e.js` (i18n) | o comando saiu e não produziu efeito |
//! | `Unknown error` (`UNKNOWN_ERROR`) | `5789724e.js` (i18n), `42006696.js` | resposta que o app não reconhece |
//! | `Prompt` (提示) | `5789724e.js` (i18n) | mensagem informativa — **não** é erro |
//! | `Warning` (警告) | `5789724e.js` (i18n) | aviso que pede confirmação — **não** é erro |
//!
//! Nenhum deles é um código de fio: são textos do painel de status, sem opcode
//! e sem tabela numérica no bundle. Este módulo mantém essa distinção — as
//! linhas carregam o rótulo do fornecedor e a nossa mensagem PT-BR, e nenhum
//! número é associado a elas.
//!
//! A tradução aponta para as falhas reais do bloco magnético
//! ([`royuan_codec::magnetic::MagneticError`]): valor fora da faixa/grid é o
//! `Invalid parameter`; transporte que falhou é o `Execution failed`; página,
//! checksum ou eco que não decodificam são o `Unknown error`.

use egui::{RichText, Ui};
use rust_i18n::t;

use crate::theme::Theme;
use crate::widgets::{self, PillTone};
use crate::writeflow::Verdict;

/// O peso da mensagem, como o fornecedor a pinta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Vermelho: falha.
    Error,
    /// Amarelo: aviso que pede confirmação.
    Warning,
    /// Neutro: informação.
    Info,
}

impl Tone {
    pub fn pill(self) -> PillTone {
        match self {
            Tone::Error => PillTone::Danger,
            Tone::Warning => PillTone::Warn,
            Tone::Info => PillTone::Muted,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tone::Error => "erro",
            Tone::Warning => "aviso",
            Tone::Info => "informativo",
        }
    }

    /// Localized form of [`Tone::label`] for the status line.
    pub fn label_localized(self) -> String {
        match self {
            Tone::Error => t!("magnetic.status.tone_error").into_owned(),
            Tone::Warning => t!("magnetic.status.tone_warning").into_owned(),
            Tone::Info => t!("magnetic.status.tone_info").into_owned(),
        }
    }
}

/// Uma linha do catálogo: o nome do fornecedor e o nosso significado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// O texto em inglês do bundle.
    pub vendor: &'static str,
    /// A chave em chinês, para achar no bundle.
    pub vendor_cn: &'static str,
    /// Erro, aviso ou informativo.
    pub tone: Tone,
    /// O que acontece neste app quando essa mensagem aparece.
    pub pt: &'static str,
}

/// As cinco mensagens, na ordem em que o painel do fornecedor as mostra.
///
/// Nenhuma linha tem código numérico: o bundle não publica um.
pub const CATALOGUE: [Row; 5] = [
    Row {
        vendor: "Invalid parameter",
        vendor_cn: "INVALID_PARAMS",
        tone: Tone::Error,
        pt: "pedido recusado antes de sair: o valor está fora da faixa ou do grid do \
             fornecedor (ex.: 0xE5 aceita 0,10..=4,00 mm). Nada foi enviado.",
    },
    Row {
        vendor: "Execution failed",
        vendor_cn: "执行失败",
        tone: Tone::Error,
        pt: "o frame saiu e a placa não aplicou: trate como não gravado até a releitura \
             dizer o contrário.",
    },
    Row {
        vendor: "Unknown error",
        vendor_cn: "UNKNOWN_ERROR",
        tone: Tone::Error,
        pt: "a placa respondeu algo que o codec não reconhece (eco, checksum ou página \
             fora de ordem); nada está confirmado.",
    },
    Row {
        vendor: "Prompt",
        vendor_cn: "提示",
        tone: Tone::Info,
        pt: "mensagem informativa, não é falha: aqui vira a linha de status do app.",
    },
    Row {
        vendor: "Warning",
        vendor_cn: "警告",
        tone: Tone::Warning,
        pt: "aviso que pede confirmação (ex.: teclas não soltas, deadzone 0): aqui é a \
             linha amarela antes do diálogo.",
    },
];

/// Look one row up by the vendor's English label.
pub fn row(vendor: &str) -> Option<&'static Row> {
    CATALOGUE.iter().find(|row| row.vendor == vendor)
}

/// A falha real deste app que a mensagem do fornecedor descreve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OurFailure {
    /// Recusado antes de qualquer frame (o `Invalid parameter`).
    RefusedBeforeSend(String),
    /// O frame saiu e o transporte falhou (o `Execution failed`).
    Transport(String),
    /// A resposta não decodifica (o `Unknown error`).
    Undecodable(String),
}

impl OurFailure {
    /// O rótulo do fornecedor que corresponde a esta falha. Nunca um número.
    pub fn vendor_label(&self) -> &'static str {
        match self {
            OurFailure::RefusedBeforeSend(_) => "Invalid parameter",
            OurFailure::Transport(_) => "Execution failed",
            OurFailure::Undecodable(_) => "Unknown error",
        }
    }

    pub fn tone(&self) -> Tone {
        Tone::Error
    }

    /// A mensagem em PT-BR, com a causa real e o rótulo do fornecedor entre
    /// parênteses (para quem comparar com o app oficial).
    pub fn message(&self) -> String {
        let cause = match self {
            OurFailure::RefusedBeforeSend(cause)
            | OurFailure::Transport(cause)
            | OurFailure::Undecodable(cause) => cause,
        };
        let action = match self {
            OurFailure::RefusedBeforeSend(_) => {
                t!("magnetic.status.action_refused").into_owned()
            }
            OurFailure::Transport(_) => {
                t!("magnetic.status.action_transport").into_owned()
            }
            OurFailure::Undecodable(_) => {
                t!("magnetic.status.action_undecodable").into_owned()
            }
        };
        t!(
            "magnetic.status.message",
            tone = self.tone().label_localized(),
            vendor = self.vendor_label(),
            cause = cause,
            action = action
        )
        .into_owned()
    }
}

/// Classify a codec error into the vendor's three error kinds.
pub fn from_magnetic_error(error: &royuan_codec::magnetic::MagneticError) -> OurFailure {
    use royuan_codec::magnetic::MagneticError;
    match error {
        MagneticError::Range { .. }
        | MagneticError::NotFinite { .. }
        | MagneticError::KeyCount { .. }
        | MagneticError::Index { .. }
        | MagneticError::Duplicate { .. }
        | MagneticError::Unsupported { .. }
        | MagneticError::Overflow { .. }
        | MagneticError::UnsetKey { .. }
        | MagneticError::Empty => OurFailure::RefusedBeforeSend(error.to_string()),
        MagneticError::Opcode { .. }
        | MagneticError::Mode { .. }
        | MagneticError::Checksum { .. }
        | MagneticError::PageOrder { .. }
        | MagneticError::MissingLast { .. }
        | MagneticError::ShortPayload { .. }
        | MagneticError::DecodedRange { .. } => OurFailure::Undecodable(error.to_string()),
    }
}

/// The line the outcome block should show for a magnetic write's verdict.
pub fn line_for_verdict(
    verdict: &Verdict<crate::writeflow::TextMismatch>,
) -> Option<(Tone, String)> {
    match verdict {
        Verdict::Failed(error) => {
            Some((Tone::Error, OurFailure::Transport(error.clone()).message()))
        }
        Verdict::Mismatch(mismatch) => Some((
            Tone::Error,
            OurFailure::Undecodable(
                t!(
                    "magnetic.status.mismatch_cause",
                    expected = mismatch.expected,
                    got = mismatch.got
                )
                .into_owned(),
            )
            .message(),
        )),
        Verdict::Canceled => Some((
            Tone::Info,
            t!("magnetic.status.cancelled").into_owned(),
        )),
        Verdict::Landed | Verdict::Simulated => None,
    }
}

/// The catalogue card under the magnetic table: the five vendor messages and
/// what each one means here. Diagnostic only: the vendor's message names and
/// the wire vocabulary belong behind the gate.
pub fn card(ui: &mut Ui, theme: &Theme, last: Option<(Tone, String)>) {
    if !crate::debug::enabled() {
        return;
    }
    let p = theme.palette;
    widgets::card(
        ui,
        theme,
        "Status do fornecedor",
        Some("os cinco nomes do painel, sem código de fio inventado"),
        |ui| {
            ui.label(
                RichText::new(
                    "O bundle do app v4 só publica estes nomes como texto de mensagem: não há \
                     opcode nem tabela numérica de status. Por isso cada linha traz o rótulo do \
                     fornecedor e o que ele significa nas falhas reais deste app.",
                )
                .size(theme.type_scale.micro)
                .color(p.text_muted),
            );
            ui.add_space(4.0);
            egui::Grid::new("magnetic-status-catalogo")
                .num_columns(3)
                .spacing([14.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    for header in ["fornecedor", "peso", "aqui"] {
                        ui.label(RichText::new(header).small().strong().color(p.text_muted));
                    }
                    ui.end_row();
                    for row in CATALOGUE {
                        ui.label(
                            RichText::new(format!(
                                "{}{}",
                                row.vendor,
                                crate::cjk::vendor(row.vendor_cn)
                            ))
                            .small()
                            .monospace(),
                        );
                        widgets::pill(ui, theme, row.tone.label(), row.tone.pill());
                        ui.label(
                            RichText::new(row.pt)
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                        ui.end_row();
                    }
                });
            if let Some((tone, text)) = last {
                ui.add_space(6.0);
                let colour = match tone {
                    Tone::Error => p.danger,
                    Tone::Warning => p.warn,
                    Tone::Info => p.text_muted,
                };
                ui.label(
                    RichText::new(text)
                        .size(theme.type_scale.micro)
                        .color(colour),
                );
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_has_the_five_vendor_messages() {
        assert_eq!(CATALOGUE.len(), 5);
        for vendor in [
            "Invalid parameter",
            "Execution failed",
            "Unknown error",
            "Prompt",
            "Warning",
        ] {
            assert!(row(vendor).is_some(), "{vendor} ausente");
        }
    }

    #[test]
    fn prompt_and_warning_are_not_errors() {
        assert_eq!(row("Prompt").expect("Prompt").tone, Tone::Info);
        assert_eq!(row("Warning").expect("Warning").tone, Tone::Warning);
    }

    #[test]
    fn a_refusal_before_send_maps_to_invalid_parameter() {
        let failure = OurFailure::RefusedBeforeSend("0.05 mm fora de 0.10..=4.00".to_string());
        assert_eq!(failure.vendor_label(), "Invalid parameter");
        let message = failure.message();
        assert!(message.contains("Invalid parameter"), "{message}");
        assert!(message.contains("nada foi enviado"), "{message}");
    }

    #[test]
    fn a_transport_failure_maps_to_execution_failed() {
        let failure = OurFailure::Transport("0xE5 timeout".to_string());
        assert_eq!(failure.vendor_label(), "Execution failed");
        assert!(failure.message().contains("Execution failed"));
    }

    #[test]
    fn a_garbled_reply_maps_to_unknown_error() {
        let failure = OurFailure::Undecodable("checksum".to_string());
        assert_eq!(failure.vendor_label(), "Unknown error");
        assert!(failure.message().contains("Unknown error"));
    }

    #[test]
    fn a_range_error_from_the_codec_is_a_refusal_not_a_board_failure() {
        let error = royuan_codec::magnetic::MagneticError::NotFinite {
            field: "travel",
            value: f32::NAN,
        };
        assert!(matches!(
            from_magnetic_error(&error),
            OurFailure::RefusedBeforeSend(_)
        ));
    }

    #[test]
    fn a_checksum_error_from_the_codec_is_undecodable() {
        let error = royuan_codec::magnetic::MagneticError::Checksum {
            found: 0x00,
            expected: 0x7F,
        };
        assert!(matches!(
            from_magnetic_error(&error),
            OurFailure::Undecodable(_)
        ));
    }

    #[test]
    fn nothing_in_the_catalogue_carries_a_wire_code() {
        // Se algum dia alguém quiser um número, este teste obriga a discutir:
        // a struct Row não tem campo de código e o bundle não publica um.
        for row in CATALOGUE {
            assert!(!row.pt.contains("0x0"), "{}", row.vendor);
        }
    }
}
