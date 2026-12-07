//! Um aviso de resultado por plano executado.
//!
//! Toda escrita confirmada termina numa única linha da barra de status. A
//! linha sempre diz três coisas: qual área mudou, quantos frames saíram e o
//! que a leitura de volta respondeu. Um read-back diferente do plano é
//! `Diverged`, nunca sucesso; uma recusa carrega o motivo e um código do nosso
//! catálogo; uma falha de transporte é `IoFailed`.
//!
//! O catálogo é nosso: [`NoticeCode`] não reutiliza código de fornecedor,
//! porque o vendor não publica um. Cada código nomeia uma condição que este
//! app sabe reconhecer, e a mensagem correspondente é a que aparece na linha.

use rust_i18n::t;


use crate::gates::Refusal;

/// A área que o plano mudou. É o sujeito da frase de status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Keymap,
    Macro,
    /// A camada Fn é somente leitura nesta GUI; o rótulo existe para que um
    /// aviso futuro não invente outro nome.
    Fn,
    Light,
    Sled,
    PowerSave,
    Wireless,
    MagneticKeys,
    MouseMagnetic,
    MouseCalibration,
    /// Curso do teclado (`0x1C`/`0x1E`).
    Calibration,
    Screen,
    Recoil,
    Remap,
    Mouse,
    Settings,
    Backup,
}

impl Domain {
    /// O nome que a barra de status usa, em PT-BR.
    pub fn label(self) -> String {
        match self {
            Domain::Keymap => t!("notice.domain.keymap").into_owned(),
            Domain::Macro => t!("notice.domain.macro").into_owned(),
            Domain::Fn => t!("notice.domain.fn_layer").into_owned(),
            Domain::Light => t!("notice.domain.light").into_owned(),
            Domain::Sled => t!("notice.domain.sled").into_owned(),
            Domain::PowerSave => t!("notice.domain.power_save").into_owned(),
            Domain::Wireless => t!("notice.domain.wireless").into_owned(),
            Domain::MagneticKeys => t!("notice.domain.magnetic_keys").into_owned(),
            Domain::MouseMagnetic => t!("notice.domain.mouse_magnetic").into_owned(),
            Domain::MouseCalibration => t!("notice.domain.mouse_calibration").into_owned(),
            Domain::Calibration => t!("notice.domain.calibration").into_owned(),
            Domain::Screen => t!("notice.domain.screen").into_owned(),
            Domain::Recoil => t!("notice.domain.recoil").into_owned(),
            Domain::Remap => t!("notice.domain.remap").into_owned(),
            Domain::Mouse => t!("notice.domain.mouse").into_owned(),
            Domain::Settings => t!("notice.domain.settings").into_owned(),
            Domain::Backup => t!("notice.domain.backup").into_owned(),
        }
    }
}

/// O catálogo pequeno de códigos das nossas mensagens de erro.
///
/// Não há código de fornecedor aqui: cada entrada é uma condição que o nosso
/// código distingue antes ou depois do frame. O código vai entre colchetes no
/// fim da linha de status, para o operador poder citá-lo num relato.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoticeCode {
    /// A escrita real exige o switch "avançado" (caminho não provado).
    AdvancedOff,
    /// O slot único de trabalho ainda está ocupado.
    Busy,
    /// Não há placa selecionada.
    NoBoard,
    /// A camada em tela não é uma leitura desta placa/perfil.
    Layer,
    /// A placa ou a família não expõe o comando.
    Unsupported,
    /// Um valor ou slot está fora da faixa que o modelo aceita.
    InvalidValue,
    /// O transporte falhou (HID não abriu, não respondeu ou caiu).
    Transport,
    /// A placa respondeu, mas o valor lido difere do plano.
    ReadBack,
    /// O comando não tem leitura de volta; o envio não foi confirmado.
    NoReadBack,
    /// Falha ao gravar ou ler um arquivo local (backup/restauração).
    File,
    /// O operador interrompeu o envio.
    Canceled,
}

impl NoticeCode {
    /// Todos os códigos, na ordem do catálogo. O teste fixa o tamanho.
    pub const ALL: [NoticeCode; 11] = [
        NoticeCode::AdvancedOff,
        NoticeCode::Busy,
        NoticeCode::NoBoard,
        NoticeCode::Layer,
        NoticeCode::Unsupported,
        NoticeCode::InvalidValue,
        NoticeCode::Transport,
        NoticeCode::ReadBack,
        NoticeCode::NoReadBack,
        NoticeCode::File,
        NoticeCode::Canceled,
    ];

    /// O identificador estável que aparece na linha de status.
    pub fn code(self) -> &'static str {
        match self {
            NoticeCode::AdvancedOff => "E-ADV-01",
            NoticeCode::Busy => "E-BUSY-02",
            NoticeCode::NoBoard => "E-BOARD-03",
            NoticeCode::Layer => "E-LAYER-04",
            NoticeCode::Unsupported => "E-UNSUP-05",
            NoticeCode::InvalidValue => "E-VAL-06",
            NoticeCode::Transport => "E-IO-07",
            NoticeCode::ReadBack => "E-RB-08",
            NoticeCode::NoReadBack => "E-NORB-09",
            NoticeCode::File => "E-FILE-10",
            NoticeCode::Canceled => "E-CAN-11",
        }
    }

    /// A condição em uma frase curta; é o texto do catálogo, não do vendor.
    pub fn message(self) -> String {
        match self {
            NoticeCode::AdvancedOff => {
                t!("notice.code.advanced_off").into_owned()
            }
            NoticeCode::Busy => t!("notice.code.busy").into_owned(),
            NoticeCode::NoBoard => t!("device.none_selected").into_owned(),
            NoticeCode::Layer => t!("notice.code.layer").into_owned(),
            NoticeCode::Unsupported => t!("notice.code.unsupported").into_owned(),
            NoticeCode::InvalidValue => t!("notice.code.invalid_value").into_owned(),
            NoticeCode::Transport => t!("notice.code.transport").into_owned(),
            NoticeCode::ReadBack => t!("notice.code.read_back").into_owned(),
            NoticeCode::NoReadBack => t!("notice.code.no_read_back").into_owned(),
            NoticeCode::File => t!("notice.code.file").into_owned(),
            NoticeCode::Canceled => t!("notice.code.canceled").into_owned(),
        }
    }
}

/// Uma etapa curta de espera, com o vocabulário do fornecedor em PT-BR.
///
/// O app oficial cobre a lista com frases de espera ("Detected device, auto
/// connecting, please wait...", "Reading device configuration, please wait...",
/// "Initialization Complete, Transferring..."). Aqui a mesma frase vira um
/// [`Notice`] de uma linha, desenhado num painel estático — não há toast
/// animado, nem fila de mensagens: a etapa some quando o trabalho termina.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WaitStep {
    /// "Detected device, auto connecting, please wait..."
    Connecting,
    /// "Initializing device, please wait..."
    Initializing,
    /// "Reading device configuration, please wait..."
    ReadingConfig,
    /// "Initialization Complete, Transferring..."
    Transferring,
    /// "Please wait..." de carregamento de arquivo/imagem.
    Loading,
    /// Trabalho curto que não tem frase própria no fornecedor.
    Working,
}

impl WaitStep {
    /// Todas as etapas, na ordem do catálogo. O teste fixa o tamanho.
    pub const ALL: [WaitStep; 6] = [
        WaitStep::Connecting,
        WaitStep::Initializing,
        WaitStep::ReadingConfig,
        WaitStep::Transferring,
        WaitStep::Loading,
        WaitStep::Working,
    ];

    /// A frase em PT-BR, a mesma em toda a janela.
    pub fn title(self) -> String {
        match self {
            WaitStep::Connecting => t!("notice.wait.connecting").into_owned(),
            WaitStep::Initializing => t!("notice.wait.initializing").into_owned(),
            WaitStep::ReadingConfig => t!("notice.wait.reading_config").into_owned(),
            WaitStep::Transferring => t!("notice.wait.transferring").into_owned(),
            WaitStep::Loading => t!("notice.wait.loading").into_owned(),
            WaitStep::Working => t!("notice.wait.working").into_owned(),
        }
    }

    /// O que a etapa está fazendo, em uma linha curta.
    pub fn detail(self) -> String {
        match self {
            WaitStep::Connecting => t!("notice.wait_detail.connecting").into_owned(),
            WaitStep::Initializing => t!("notice.wait_detail.initializing").into_owned(),
            WaitStep::ReadingConfig => t!("notice.wait_detail.reading_config").into_owned(),
            WaitStep::Transferring => t!("notice.wait_detail.transferring").into_owned(),
            WaitStep::Loading => t!("notice.wait_detail.loading").into_owned(),
            WaitStep::Working => t!("notice.wait_detail.working").into_owned(),
        }
    }

    /// A frase original do fornecedor, para citar a origem do vocabulário.
    pub fn vendor_text(self) -> &'static str {
        match self {
            WaitStep::Connecting => "Detected device, auto connecting, please wait...",
            WaitStep::Initializing => "Initializing device, please wait...",
            WaitStep::ReadingConfig => "Reading device configuration, please wait...",
            WaitStep::Transferring => "Initialization Complete, Transferring...",
            WaitStep::Loading => "Please wait...",
            WaitStep::Working => "Please wait...",
        }
    }
}

/// O desfecho de um plano, já classificado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// O trabalho começou: a etapa de espera, sem desfecho ainda.
    Waiting {
        step: WaitStep,
        detail: Option<String>,
    },
    /// O read-back bateu com o plano.
    Landed { frames: usize, detail: Option<String> },
    /// O read-back respondeu, mas difere do plano.
    Diverged { frames: usize, expected: String, got: String },
    /// O frame saiu e o comando não tem como confirmar.
    Unconfirmed { frames: usize, reason: String },
    /// A escrita foi recusada antes de qualquer frame.
    Refused { code: NoticeCode, reason: String },
    /// O transporte falhou antes ou depois de parte dos frames.
    IoFailed { code: NoticeCode, reason: String },
    /// O operador parou o envio no meio.
    Canceled { frames: usize },
    /// Dry-run: o plano foi montado e nada saiu.
    Simulated { frames: usize, detail: String },
    /// Um arquivo local foi gravado (backup).
    Saved { items: usize, noun: String, detail: String },
    /// Itens apagados de uma biblioteca local (esquema, obra), com a confirmação
    /// que o gesto exigiu.
    Deleted { items: usize, noun: String, detail: String },
    /// Uma restauração terminou; só é verde quando todas as regiões conferem.
    Restored { verified: usize, unverified: usize, detail: String },
}

/// Um aviso completo: a área e o desfecho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub domain: Domain,
    pub kind: NoticeKind,
}

impl Notice {
    /// O aviso de espera de uma etapa, para o painel estático.
    pub fn waiting(domain: Domain, step: WaitStep) -> Self {
        Self {
            domain,
            kind: NoticeKind::Waiting { step, detail: None },
        }
    }

    /// Espera com um detalhe do plano em curso (contagem, nome do arquivo).
    pub fn waiting_with(domain: Domain, step: WaitStep, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Waiting {
                step,
                detail: Some(detail.into()),
            },
        }
    }

    pub fn landed(domain: Domain, frames: usize) -> Self {
        Self {
            domain,
            kind: NoticeKind::Landed { frames, detail: None },
        }
    }

    pub fn landed_with(domain: Domain, frames: usize, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Landed {
                frames,
                detail: Some(detail.into()),
            },
        }
    }

    pub fn diverged(
        domain: Domain,
        frames: usize,
        expected: impl Into<String>,
        got: impl Into<String>,
    ) -> Self {
        Self {
            domain,
            kind: NoticeKind::Diverged {
                frames,
                expected: expected.into(),
                got: got.into(),
            },
        }
    }

    pub fn unconfirmed(domain: Domain, frames: usize, reason: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Unconfirmed {
                frames,
                reason: reason.into(),
            },
        }
    }

    pub fn refused(domain: Domain, code: NoticeCode, reason: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Refused {
                code,
                reason: reason.into(),
            },
        }
    }

    /// A recusa de um gate já traz o motivo que o operador leu; o código vem
    /// do tipo, não de uma string.
    pub(crate) fn refused_gate(domain: Domain, refusal: &Refusal) -> Self {
        Self::refused(domain, refusal.code(), refusal.message_localized())
    }

    pub fn io_failed(domain: Domain, reason: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::IoFailed {
                code: NoticeCode::Transport,
                reason: reason.into(),
            },
        }
    }

    pub fn file_failed(domain: Domain, reason: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::IoFailed {
                code: NoticeCode::File,
                reason: reason.into(),
            },
        }
    }

    pub fn canceled(domain: Domain, frames: usize) -> Self {
        Self {
            domain,
            kind: NoticeKind::Canceled { frames },
        }
    }

    pub fn simulated(domain: Domain, frames: usize, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Simulated {
                frames,
                detail: detail.into(),
            },
        }
    }

    pub fn saved(domain: Domain, items: usize, noun: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Saved {
                items,
                noun: noun.into(),
                detail: detail.into(),
            },
        }
    }

    /// O aviso de uma exclusão confirmada, com o que saiu da biblioteca.
    pub fn deleted(domain: Domain, items: usize, noun: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Deleted {
                items,
                noun: noun.into(),
                detail: detail.into(),
            },
        }
    }

    pub fn restored(domain: Domain, verified: usize, unverified: usize, detail: impl Into<String>) -> Self {
        Self {
            domain,
            kind: NoticeKind::Restored {
                verified,
                unverified,
                detail: detail.into(),
            },
        }
    }

    /// `(ok, texto)` — exatamente o par que a barra de status já consome.
    /// `ok` só é verdadeiro quando o read-back confirmou ou quando nada saiu
    /// de propósito (dry-run); "enviado sem leitura de volta" não é sucesso.
    pub fn line(&self) -> (bool, String) {
        let area = self.domain.label();
        match &self.kind {
            NoticeKind::Waiting { step, detail } => {
                let text = match detail {
                    Some(detail) => t!(
                        "notice.waiting_detail",
                        area = area,
                        title = step.title(),
                        detail = detail
                    )
                    .into_owned(),
                    None => t!(
                        "notice.waiting",
                        area = area,
                        title = step.title()
                    )
                    .into_owned(),
                };
                (true, text)
            }
            NoticeKind::Landed { frames, detail } => {
                let text = match detail {
                    Some(detail) => t!(
                        "notice.landed_detail",
                        area = area,
                        sent = sent(*frames),
                        detail = detail
                    )
                    .into_owned(),
                    None => t!(
                        "notice.landed",
                        area = area,
                        sent = sent(*frames)
                    )
                    .into_owned(),
                };
                (true, text)
            }
            NoticeKind::Diverged {
                frames,
                expected,
                got,
            } => (
                false,
                t!(
                    "notice.diverged",
                    area = area,
                    sent = sent(*frames),
                    expected = expected,
                    got = got,
                    code = NoticeCode::ReadBack.code()
                )
                .into_owned(),
            ),
            NoticeKind::Unconfirmed { frames, reason } => (
                false,
                t!(
                    "notice.unconfirmed",
                    area = area,
                    sent = sent(*frames),
                    reason = reason,
                    code = NoticeCode::NoReadBack.code()
                )
                .into_owned(),
            ),
            NoticeKind::Refused { code, reason } => (
                false,
                t!(
                    "notice.refused",
                    area = area,
                    reason = reason,
                    code = code.code()
                )
                .into_owned(),
            ),
            NoticeKind::IoFailed { code, reason } => (
                false,
                t!(
                    "notice.io_failed",
                    area = area,
                    reason = reason,
                    code = code.code()
                )
                .into_owned(),
            ),
            NoticeKind::Canceled { frames } => (
                false,
                t!(
                    "notice.canceled",
                    area = area,
                    sent = if *frames == 0 {
                        t!("notice.no_frame_sent").into_owned()
                    } else {
                        sent(*frames)
                    },
                    code = NoticeCode::Canceled.code()
                )
                .into_owned(),
            ),
            NoticeKind::Simulated { frames, detail } => {
                let prefix = if *frames == 0 {
                    String::new()
                } else {
                    t!(
                        "notice.simulated_frames",
                        frames = *frames
                    )
                    .into_owned()
                };
                (
                    true,
                    t!(
                        "notice.simulated",
                        area = area,
                        prefix = prefix,
                        detail = detail
                    )
                    .into_owned(),
                )
            }
            NoticeKind::Saved {
                items,
                noun,
                detail,
            } => (
                true,
                t!(
                    "notice.saved",
                    area = area,
                    items = items,
                    noun = noun,
                    detail = detail
                )
                .into_owned(),
            ),
            NoticeKind::Deleted {
                items,
                noun,
                detail,
            } => (
                true,
                t!(
                    "notice.deleted",
                    area = area,
                    items = items,
                    noun = noun,
                    detail = detail
                )
                .into_owned(),
            ),
            NoticeKind::Restored {
                verified,
                unverified,
                detail,
            } => {
                if *unverified == 0 {
                    (
                        true,
                        t!(
                            "notice.restored_ok",
                            area = area,
                            verified = verified,
                            detail = detail
                        )
                        .into_owned(),
                    )
                } else {
                    (
                        false,
                        t!(
                            "notice.restored_partial",
                            area = area,
                            unverified = unverified,
                            detail = detail,
                            code = NoticeCode::ReadBack.code()
                        )
                        .into_owned(),
                    )
                }
            }
        }
    }
}

/// "1 frame enviado" / "3 frames enviados".
fn sent(frames: usize) -> String {
    if frames == 1 {
        t!("notice.sent_one").into_owned()
    } else {
        t!(
            "notice.sent_other",
            frames = frames
        )
        .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landed_write_counts_frames_and_says_the_read_back_matched() {
        let (ok, text) = Notice::landed(Domain::Keymap, 1).line();
        assert!(ok, "{text}");
        assert!(text.contains("teclado"), "{text}");
        assert!(text.contains("1 frame enviado"), "{text}");
        assert!(text.contains("leitura de volta confere"), "{text}");
        assert!(!text.contains("E-"), "sucesso não carrega código de erro: {text}");
    }

    #[test]
    fn a_read_back_divergence_is_red_and_names_both_values() {
        let (ok, text) = Notice::diverged(Domain::Keymap, 1, "0a 00 00 00", "09 00 00 00").line();
        assert!(!ok, "divergência não é sucesso: {text}");
        assert!(text.contains("divergiu"), "{text}");
        assert!(text.contains("0a 00 00 00"), "{text}");
        assert!(text.contains("09 00 00 00"), "{text}");
        assert!(text.contains(NoticeCode::ReadBack.code()), "{text}");
        assert!(!text.contains("confere"), "não pode afirmar conferência: {text}");
    }

    #[test]
    fn a_refusal_carries_the_reason_and_the_catalog_code() {
        let (ok, text) = Notice::refused(
            Domain::Settings,
            NoticeCode::AdvancedOff,
            "escrita real recusada: ligue o switch",
        )
        .line();
        assert!(!ok, "{text}");
        assert!(text.contains("recusado"), "{text}");
        assert!(text.contains("escrita real recusada"), "{text}");
        assert!(text.contains("E-ADV-01"), "{text}");
    }

    #[test]
    fn an_io_failure_is_distinct_from_a_refusal() {
        let (ok, text) = Notice::io_failed(Domain::Screen, "HID fechou no meio").line();
        assert!(!ok, "{text}");
        assert!(text.contains("falha de IO"), "{text}");
        assert!(text.contains("HID fechou no meio"), "{text}");
        assert!(text.contains(NoticeCode::Transport.code()), "{text}");
        assert!(!text.contains("recusado"), "{text}");
    }

    #[test]
    fn a_command_without_read_back_is_not_painted_as_success() {
        let (ok, text) = Notice::unconfirmed(
            Domain::MouseCalibration,
            1,
            "o firmware não devolve o byte calibrado",
        )
        .line();
        assert!(!ok, "sem read-back não é sucesso: {text}");
        assert!(text.contains("sem confirmação"), "{text}");
        assert!(text.contains("E-NORB-09"), "{text}");
        assert!(!text.contains("confere"), "{text}");
    }

    #[test]
    fn a_dry_run_says_nothing_left_the_process() {
        let (ok, text) = Notice::simulated(Domain::Sled, 1, "frame de luz lateral montado").line();
        assert!(ok, "dry-run é seguro: {text}");
        assert!(text.contains("dry-run"), "{text}");
        assert!(text.contains("1 frame enviado montado(s)") || text.contains("montado"), "{text}");
        assert!(text.contains("nada foi enviado"), "{text}");
        assert!(!text.contains("confere"), "{text}");
    }

    #[test]
    fn a_cancel_is_not_a_success_and_says_how_much_left() {
        let (ok, text) = Notice::canceled(Domain::Screen, 2).line();
        assert!(!ok, "{text}");
        assert!(text.contains("cancelado"), "{text}");
        assert!(text.contains("2 frames enviados"), "{text}");
        assert!(text.contains("E-CAN-11"), "{text}");
    }

    #[test]
    fn a_partial_restore_is_red_and_a_complete_one_is_green() {
        let (ok, text) =
            Notice::restored(Domain::Backup, 3, 1, "1 região pulada").line();
        assert!(!ok, "{text}");
        assert!(text.contains("restauração parcial"), "{text}");
        assert!(text.contains("1 região(ões) sem confirmação"), "{text}");

        let (ok, text) = Notice::restored(Domain::Backup, 4, 0, "arquivo lido").line();
        assert!(ok, "{text}");
        assert!(text.contains("restauração conferida"), "{text}");
    }

    #[test]
    fn a_waiting_step_is_a_static_line_in_the_vendor_vocabulary() {
        let (ok, text) = Notice::waiting(Domain::Settings, WaitStep::ReadingConfig).line();
        assert!(ok, "{text}");
        assert!(text.contains("Lendo a configuração do dispositivo"), "{text}");
        assert!(text.contains("aguarde"), "{text}");
        assert!(!text.contains("E-"), "espera não é erro: {text}");
        assert!(!text.contains("dry-run"), "{text}");

        let (_, text) =
            Notice::waiting_with(Domain::Screen, WaitStep::Transferring, "12 página(s)").line();
        assert!(text.contains("transferindo"), "{text}");
        assert!(text.contains("12 página(s)"), "{text}");
    }

    #[test]
    fn every_waiting_step_has_a_portuguese_line_and_the_vendor_source() {
        assert_eq!(WaitStep::ALL.len(), 6);
        let mut titles = std::collections::HashSet::new();
        for step in WaitStep::ALL {
            assert!(!step.title().is_empty(), "{step:?}");
            assert!(!step.detail().is_empty(), "{step:?}");
            assert!(
                !step.vendor_text().is_empty(),
                "a origem do vocabulário precisa ser citável: {step:?}"
            );
            assert!(titles.insert(step.title()), "frase repetida: {step:?}");
        }
        assert!(WaitStep::Connecting.title().contains("aguarde"));
        assert!(WaitStep::Initializing.vendor_text().contains("Initializing device"));
        assert!(WaitStep::Transferring.vendor_text().contains("Transferring"));
    }

    #[test]
    fn a_confirmed_delete_says_what_left_the_library() {
        let (ok, text) = Notice::deleted(
            Domain::Settings,
            1,
            "esquema",
            "\"Meu esquema\" saiu da biblioteca local",
        )
        .line();
        assert!(ok, "{text}");
        assert!(text.contains("apagado(s)"), "{text}");
        assert!(text.contains("esquema"), "{text}");
        assert!(text.contains("biblioteca local"), "{text}");
        assert!(!text.contains("E-"), "sucesso não carrega código: {text}");
    }

    #[test]
    fn the_catalog_is_small_unique_and_every_entry_has_a_message() {
        assert_eq!(NoticeCode::ALL.len(), 11, "catálogo pequeno por contrato");
        let mut codes = std::collections::HashSet::new();
        for code in NoticeCode::ALL {
            assert!(codes.insert(code.code()), "código repetido: {}", code.code());
            assert!(!code.code().is_empty());
            assert!(!code.message().is_empty());
        }
    }

    #[test]
    fn every_domain_has_its_own_portuguese_label() {
        let domains = [
            Domain::Keymap,
            Domain::Macro,
            Domain::Fn,
            Domain::Light,
            Domain::Sled,
            Domain::PowerSave,
            Domain::Wireless,
            Domain::MagneticKeys,
            Domain::MouseMagnetic,
            Domain::MouseCalibration,
            Domain::Calibration,
            Domain::Screen,
            Domain::Recoil,
            Domain::Remap,
            Domain::Mouse,
            Domain::Settings,
            Domain::Backup,
        ];
        let mut labels = std::collections::HashSet::new();
        for domain in domains {
            assert!(!domain.label().is_empty());
            assert!(labels.insert(domain.label()), "rótulo repetido: {}", domain.label());
        }
    }
}
