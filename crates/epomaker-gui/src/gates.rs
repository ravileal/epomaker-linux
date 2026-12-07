//! Every reason a write can be refused, in one place.
//!
//! These are pure functions: they take the state as arguments and return a
//! [`Refusal`] with the operator-facing reason. No egui, no HID, no thread —
//! which is what lets each reason be tested on its own.
//!
//! The `execute_*` paths all call [`can_send`], so a new write path cannot skip
//! the advanced switch, the single-flight slot or the layer provenance.

use crate::app::{Job, Source};
use crate::device::BoardInfo;

use rust_i18n::t;

/// Why a write is refused before any thread or HID call exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A real write was asked while the "avançado" switch is off.
    AdvancedOff,
    /// Another job still owns the single worker slot.
    JobBusy(String),
    /// No board is selected, so there is nothing to write to.
    NoBoard,
    /// The macro editor is a fixture; it was not read from the board.
    MacroNotFromDevice,
    /// The layer on screen is not the selected profile, or was never read.
    LayerMissing(u8),
    LayerForOtherProfile { shown: u8, selected: u8 },
    /// The placeholder capture is on screen, not a board read.
    LayerNotFromDevice,
    SlotOutOfLayer(u8),
}

impl Refusal {
    /// O código do nosso catálogo para esta recusa. O motivo continua sendo a
    /// frase medida; o código só o classifica.
    pub(crate) fn code(&self) -> crate::notice::NoticeCode {
        use crate::notice::NoticeCode;
        match self {
            Refusal::AdvancedOff => NoticeCode::AdvancedOff,
            Refusal::JobBusy(_) => NoticeCode::Busy,
            Refusal::NoBoard => NoticeCode::NoBoard,
            Refusal::MacroNotFromDevice
            | Refusal::LayerMissing(_)
            | Refusal::LayerForOtherProfile { .. }
            | Refusal::LayerNotFromDevice => NoticeCode::Layer,
            Refusal::SlotOutOfLayer(_) => NoticeCode::InvalidValue,
        }
    }

    /// Canonical pt-BR message. The screens paint
    /// [`Refusal::message_localized`]; this stays as the pinned reference
    /// text the localized keys mirror.
    #[allow(dead_code)]
    pub(crate) fn message(&self) -> String {
        match self {
            Refusal::AdvancedOff => {
                "escrita real recusada: ligue o switch \"avançado\" (este caminho nunca foi \
                 provado no hardware); nada foi enviado"
                    .to_string()
            }
            Refusal::JobBusy(label) => {
                format!("\"{label}\" ainda está em andamento; espere terminar antes de escrever")
            }
            Refusal::NoBoard => "nenhuma placa selecionada".to_string(),
            Refusal::MacroNotFromDevice => {
                "leia o slot da placa antes de gravar: este editor é um exemplo local, não uma \
                 macro lida do dispositivo"
                    .to_string()
            }
            Refusal::LayerMissing(profile) => format!(
                "perfil {} ainda não lido: clique em \"Ler da placa\" antes de escrever",
                profile + 1
            ),
            Refusal::LayerForOtherProfile { shown, selected } => format!(
                "a grade em tela é do perfil {}, mas o perfil selecionado é {}; leia a camada \
                 do perfil {} antes de escrever",
                shown + 1,
                selected + 1,
                selected + 1
            ),
            Refusal::LayerNotFromDevice => {
                "a grade em tela é a captura embutida, não uma leitura desta placa; clique em \
                 \"Ler da placa\" antes de escrever"
                    .to_string()
            }
            Refusal::SlotOutOfLayer(slot) => {
                format!("tecla {slot} está fora da camada (0..127); nada a escrever")
            }
        }
    }

    /// [`Refusal::message`] in the current locale — the form the screens
    /// paint. The canonical message stays for the tests that pin it and
    /// for callers outside the migrated owner paths.
    pub(crate) fn message_localized(&self) -> String {
        match self {
            Refusal::AdvancedOff => t!("gates.refusal.advanced_off").into_owned(),
            Refusal::JobBusy(label) => {
                t!("gates.refusal.job_busy", label = label.as_str()).into_owned()
            }
            Refusal::NoBoard => t!("gates.refusal.no_board").into_owned(),
            Refusal::MacroNotFromDevice => {
                t!("gates.refusal.macro_not_from_device").into_owned()
            }
            Refusal::LayerMissing(profile) => t!(
                "gates.refusal.layer_missing",
                profile = profile + 1
            )
            .into_owned(),
            Refusal::LayerForOtherProfile { shown, selected } => t!(
                "gates.refusal.layer_other_profile",
                shown = shown + 1,
                selected = selected + 1
            )
            .into_owned(),
            Refusal::LayerNotFromDevice => {
                t!("gates.refusal.layer_not_from_device").into_owned()
            }
            Refusal::SlotOutOfLayer(slot) => {
                t!("gates.refusal.slot_out_of_layer", slot = slot).into_owned()
            }
        }
    }
}

/// Pure gate for the unverified write paths.
///
/// `dry_run` is always allowed — it builds a plan and sends nothing. A real
/// write needs the advanced switch on, even if the dialog was opened while it
/// was on and the operator turned it off with the non-modal window open.
pub(crate) fn gate_write(advanced: bool, dry_run: bool) -> Result<(), Refusal> {
    if advanced || dry_run {
        Ok(())
    } else {
        Err(Refusal::AdvancedOff)
    }
}

/// Single-flight gate: one worker at a time, owned by `self.job`.
pub(crate) fn gate_idle(job: Option<&Job>) -> Result<(), Refusal> {
    match job {
        Some(job) => Err(Refusal::JobBusy(job.label.clone())),
        None => Ok(()),
    }
}

/// A macro may only be written when the slot it edits came from a board read.
pub(crate) fn gate_macro_source(source: Option<&Source>) -> Result<(), Refusal> {
    if matches!(source, Some(Source::Device)) {
        Ok(())
    } else {
        Err(Refusal::MacroNotFromDevice)
    }
}

/// What the grid on screen claims about itself, without exposing the whole
/// `LayerView` to the gate module.
pub(crate) trait LayerSnapshot {
    fn source(&self) -> &Source;
    fn profile(&self) -> u8;
}

/// The layer drawn on screen must be the selected profile, and it must exist.
pub(crate) fn gate_layer(layer: Option<&dyn LayerSnapshot>, profile: u8) -> Result<(), Refusal> {
    let Some(layer) = layer else {
        return Err(Refusal::LayerMissing(profile));
    };
    if layer.profile() != profile {
        return Err(Refusal::LayerForOtherProfile {
            shown: layer.profile(),
            selected: profile,
        });
    }
    Ok(())
}

/// A real (non-dry-run) slot write needs the bytes to have come from the board.
pub(crate) fn gate_layer_provenance(layer: Option<&dyn LayerSnapshot>, dry_run: bool) -> Result<(), Refusal> {
    if dry_run {
        return Ok(());
    }
    match layer {
        Some(layer) if *layer.source() == Source::Device => Ok(()),
        _ => Err(Refusal::LayerNotFromDevice),
    }
}

/// Which write path is about to run; the kind decides which gates apply.
#[derive(Clone, Copy)]
pub(crate) enum PlanKind<'a> {
    /// One slot of the keymap: the one path proved on the HE65 V2.
    Slot {
        layer: Option<&'a dyn LayerSnapshot>,
        profile: u8,
    },
    Macro {
        source: Option<&'a Source>,
    },
    Mouse,
    Setting,
    Screen,
    Restore,
    /// The magnetic block (0x65): gen2 only, never proved on hardware.
    Magnetic,
    /// The magnetic calibration control (`0x1C`/`0x1E`): changes the board.
    Calibration,
    /// One mouse button (`SET_BUTTON 0x00`), through the shared write engine.
    Remap,
    /// One recoil table (`SET_RECOIL_MACRO 0x09` + the `SET_BUTTON` bind).
    Recoil,
    /// A camada de cor por tecla (`SAVE_CUSTOM_LAYER 0x0C`, sete páginas).
    PerKey,
    /// The side light (`SET_SLEDPARAM 0x08`): per-family effect ids.
    Sled,
    /// The yc500 power-save byte (`SET_KBOPTION 0x06`, byte 4).
    PowerSave,
    /// Uma função de conexão `0x0E` gravada num slot (link ou pareamento).
    Wireless,
    /// Um grupo SnapKey/MDS: dois slots do keymap, ou os quatro frames `0x65`
    /// de uma placa magnética. Nunca foi provado no hardware.
    SnapKey,
}

impl PlanKind<'_> {
    /// The proven slot write is the only path allowed with the switch off.
    fn needs_advanced(&self) -> bool {
        !matches!(self, PlanKind::Slot { .. })
    }
}

/// The single gate every `execute_*` path runs before spawning.
///
/// Order matters: the advanced switch is the first refusal the operator sees,
/// then the single-flight slot, then the path-specific provenance.
pub(crate) fn can_send(
    board: Option<&BoardInfo>,
    plan: PlanKind<'_>,
    dry_run: bool,
    advanced: bool,
    job: Option<&Job>,
) -> Result<(), Refusal> {
    if plan.needs_advanced() {
        gate_write(advanced, dry_run)?;
    }
    if board.is_none() {
        return Err(Refusal::NoBoard);
    }
    gate_idle(job)?;
    match plan {
        PlanKind::Slot { layer, profile } => {
            gate_layer(layer, profile)?;
            gate_layer_provenance(layer, dry_run)
        }
        PlanKind::Macro { source } => gate_macro_source(source),
        PlanKind::Mouse
        | PlanKind::Setting
        | PlanKind::Screen
        | PlanKind::Restore
        | PlanKind::Magnetic
        | PlanKind::Calibration
        | PlanKind::Remap
        | PlanKind::Recoil
        | PlanKind::PerKey
        | PlanKind::Sled
        | PlanKind::PowerSave
        | PlanKind::Wireless
        | PlanKind::SnapKey => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct FakeLayer {
        source: Source,
        profile: u8,
    }

    impl LayerSnapshot for FakeLayer {
        fn source(&self) -> &Source {
            &self.source
        }
        fn profile(&self) -> u8 {
            self.profile
        }
    }

    fn layer(source: Source, profile: u8) -> FakeLayer {
        FakeLayer { source, profile }
    }

    fn board() -> BoardInfo {
        crate::app::demo_board()
    }

    #[test]
    fn advanced_off_refuses_a_real_write_and_allows_a_simulation() {
        assert_eq!(gate_write(false, false), Err(Refusal::AdvancedOff));
        assert!(gate_write(false, true).is_ok());
        assert!(gate_write(true, false).is_ok());
    }

    #[test]
    fn a_running_job_refuses_with_its_own_label() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = crate::app::GuiApp::for_test();
        let (_tx, rx) = std::sync::mpsc::channel();
        app.job = Some(crate::app::Job {
            label: "lendo".to_string(),
            rx,
            cancel: None,
            progress: None,
        });
        assert_eq!(
            gate_idle(app.job.as_ref()),
            Err(Refusal::JobBusy("lendo".to_string()))
        );
        assert!(gate_idle(None).is_ok());
    }

    #[test]
    fn a_macro_fixture_is_refused_and_a_device_read_is_allowed() {
        assert_eq!(gate_macro_source(None), Err(Refusal::MacroNotFromDevice));
        assert_eq!(
            gate_macro_source(Some(&Source::Capture)),
            Err(Refusal::MacroNotFromDevice)
        );
        assert!(gate_macro_source(Some(&Source::Device)).is_ok());
    }

    #[test]
    fn a_missing_layer_names_the_profile_it_wanted() {
        assert_eq!(gate_layer(None, 2), Err(Refusal::LayerMissing(2)));
    }

    #[test]
    fn a_layer_from_another_profile_names_both() {
        let shown = layer(Source::Device, 0);
        assert_eq!(
            gate_layer(Some(&shown), 1),
            Err(Refusal::LayerForOtherProfile {
                shown: 0,
                selected: 1
            })
        );
    }

    #[test]
    fn a_capture_layer_only_serves_a_simulation() {
        let capture = layer(Source::Capture, 0);
        assert!(gate_layer(Some(&capture), 0).is_ok());
        assert_eq!(
            gate_layer_provenance(Some(&capture), false),
            Err(Refusal::LayerNotFromDevice)
        );
        assert!(gate_layer_provenance(Some(&capture), true).is_ok());
        let device = layer(Source::Device, 0);
        assert!(gate_layer_provenance(Some(&device), false).is_ok());
    }

    #[test]
    fn the_composed_gate_refuses_each_reason_in_order() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let board = board();
        let capture = layer(Source::Capture, 0);
        let device = layer(Source::Device, 0);
        let slot = PlanKind::Slot {
            layer: Some(&device),
            profile: 0,
        };
        // The proven slot write does not need the switch.
        assert!(can_send(Some(&board), slot, false, false, None).is_ok());
        // A real write from the capture is refused.
        let capture_slot = PlanKind::Slot {
            layer: Some(&capture),
            profile: 0,
        };
        assert_eq!(
            can_send(Some(&board), capture_slot, false, false, None),
            Err(Refusal::LayerNotFromDevice)
        );
        // An unverified path needs the switch.
        assert_eq!(
            can_send(Some(&board), PlanKind::Mouse, false, false, None),
            Err(Refusal::AdvancedOff)
        );
        // No board is a refusal of its own.
        assert_eq!(
            can_send(None, PlanKind::Mouse, true, false, None),
            Err(Refusal::NoBoard)
        );
        // A busy job is refused even with everything else in order.
        let mut app = crate::app::GuiApp::for_test();
        let (_tx, rx) = std::sync::mpsc::channel();
        app.job = Some(crate::app::Job {
            label: "ocupado".to_string(),
            rx,
            cancel: None,
            progress: None,
        });
        assert_eq!(
            can_send(Some(&board), slot, false, true, app.job.as_ref()),
            Err(Refusal::JobBusy("ocupado".to_string()))
        );
    }
}
