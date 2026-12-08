//! The worker messages and the single action queue.
//!
//! `handle` is the only place a `Msg` turns into state: it updates the page
//! that owns the data, says what happened, and never spawns a second job.
//! `poll` drains the one receiver and frees the slot when the worker ends.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::calibration_page::{CalibrationKind, MAX_RT_STAB_MS};
use crate::fn_page::FnLayerView;
use crate::keyboard::{LayerView, WriteReport};
use crate::mouse_page::{mouse_field_name_pt, set_snapshot_value};
use crate::prelude::*;
use crate::screen_page::ScreenPreview;
use crate::settings_page::set_settings_snapshot_value;

impl GuiApp {
    pub(crate) fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Boards(Ok(boards)) => {
                self.note(
                    true,
                    t!("events.boards_found", count = boards.len()).into_owned(),
                );
                self.discovery_phase = crate::discovery::DiscoveryPhase::from_boards(&boards);
                self.boards = boards;
                if self.boards.is_empty() {
                    self.enter_demo();
                } else if self.selection.is_none() {
                    self.select_device(0);
                }
            }
            Msg::Boards(Err(error)) => {
                self.discovery_phase = crate::discovery::DiscoveryPhase::Failed {
                    reason: error.clone(),
                };
                self.note(
                    false,
                    t!("events.discovery_failed", error = error).into_owned(),
                );
            }
            Msg::Layer(Ok((profile, bytes))) => {
                self.profile = profile;
                self.pages.keyboard.layer =
                    Some(LayerView::from_bytes(Source::Device, profile, &bytes));
                self.pages.keyboard.selected_slot = None;
                if self.pages.keyboard.custom_layer.attempted {
                    self.pages.keyboard.custom_layer.source = Some(Source::Device);
                    self.pages.keyboard.custom_layer.reason = None;
                }
                self.note_board_answer();
                self.note(
                    true,
                    t!("events.profile_read", profile = profile + 1).into_owned(),
                );
            }
            Msg::Layer(Err(error)) => {
                if self.pages.keyboard.custom_layer.attempted {
                    self.pages.keyboard.custom_layer.source = None;
                    self.pages.keyboard.custom_layer.reason = Some(error.clone());
                }
                self.note(false, t!("events.read_failed", error = error).into_owned())
            }
            Msg::Written(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                        layer.original[plan.slot as usize] = KeySlot::decode(plan.after);
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Keymap,
                        outcome.sent,
                        t!("events.key_confirmed", slot = plan.slot).into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Keymap,
                        outcome.sent,
                        t!(
                            "events.key_value",
                            slot = plan.slot,
                            value = frame::hex(&mismatch.expected)
                        )
                        .into_owned(),
                        t!(
                            "events.key_value",
                            slot = plan.slot,
                            value = frame::hex(&mismatch.got)
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Keymap,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Keymap,
                        outcome.sent,
                    ));
                }
                self.pages.keyboard.last_write = Some(WriteReport { plan, outcome });
            }
            Msg::Written(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Keymap,
                    error,
                ));
            }
            Msg::SnapKeySent(Ok((outcome, plan))) => {
                let frames = outcome.sent;
                match &outcome.verdict {
                    crate::snapkey_page::SnapVerdict::Landed => {
                        // A keymap group is two ordinary slot values: mirror
                        // them in the draft so the grid shows what landed.
                        if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                            for (index, slot) in plan.binding.slots() {
                                if let Some(cell) = layer.slots.get_mut(index as usize) {
                                    *cell = slot;
                                }
                                if let Some(original) = layer.original.get_mut(index as usize) {
                                    *original = slot;
                                }
                            }
                        }
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::Keymap,
                            frames,
                            plan.describe(),
                        ));
                    }
                    crate::snapkey_page::SnapVerdict::Diverged { expected, got } => {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::Keymap,
                            frames,
                            expected.clone(),
                            got.clone(),
                        ));
                    }
                    crate::snapkey_page::SnapVerdict::Unconfirmed { reason } => {
                        self.publish(crate::notice::Notice::unconfirmed(
                            crate::notice::Domain::Keymap,
                            frames,
                            t!(
                                "events.describe_reason",
                                describe = plan.describe(),
                                reason = reason
                            )
                            .into_owned(),
                        ));
                    }
                    crate::snapkey_page::SnapVerdict::Simulated => {
                        self.publish(crate::notice::Notice::simulated(
                            crate::notice::Domain::Keymap,
                            0,
                            plan.describe(),
                        ));
                    }
                }
                self.pages.keyboard.snapkey.last = Some((plan, outcome));
            }
            Msg::SnapKeySent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Keymap,
                    error,
                ));
            }
            Msg::Macros(Ok(report)) => {
                let count = report.rows.len();
                let empty = report.empty_slots;
                let echoed = report.echoed_pages;
                let skipped = report.skipped.len();
                self.pages.macro_page.macro_rows = report.rows;
                self.pages.macro_page.macro_skipped = report.skipped;
                self.pages.macro_page.macro_echoed_pages = echoed;
                self.pages.macro_page.macro_empty_slots = empty;
                self.pages.macro_page.macro_source = Some(Source::Device);
                self.pages.macro_page.macro_editor = None;
                self.note(
                    true,
                    t!(
                        "events.macros_read",
                        count = count,
                        empty = empty,
                        echoed = echoed,
                        skipped = skipped
                    )
                    .into_owned(),
                );
            }
            Msg::Macros(Err(error)) => self.note(
                false,
                t!("events.macros_read_failed", error = error).into_owned(),
            ),
            Msg::MacroWritten(Ok((outcome, plan))) => {
                {
                    let slot = plan.slot;
                    let landed = outcome.verdict == Verdict::Landed;
                    if landed {
                        self.upsert_macro_row(slot);
                        // O conjunto é o "scheme" global do fornecedor: o slot
                        // conferido entra nele, não é um arquivo por macro.
                        let slots = self.pages.macro_page.macro_rows.len();
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::Macro,
                            outcome.sent,
                            t!(
                                "events.bytes_compared",
                                scheme = crate::macro_page::scheme_saved(slot, slots),
                                bytes = outcome.compared
                            )
                            .into_owned(),
                        ));
                    } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::Macro,
                            outcome.sent,
                            t!(
                                "events.byte_value",
                                offset = mismatch.offset,
                                value = format!("{:02x}", mismatch.expected)
                            )
                            .into_owned(),
                            t!(
                                "events.byte_value",
                                offset = mismatch.offset,
                                value = format!("{:02x}", mismatch.got)
                            )
                            .into_owned(),
                        ));
                    } else if let Verdict::Failed(error) = &outcome.verdict {
                        self.publish(crate::notice::Notice::io_failed(
                            crate::notice::Domain::Macro,
                            error.clone(),
                        ));
                    } else {
                        self.publish(crate::notice::Notice::canceled(
                            crate::notice::Domain::Macro,
                            outcome.sent,
                        ));
                    }
                    self.pages.macro_page.macro_outcome = Some((slot, outcome));
                }
            }
            Msg::MacroWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Macro,
                    error,
                ));
            }
            Msg::Fn(Ok(result)) => {
                if result.answered {
                    self.note_board_answer();
                    self.pages.fn_page.fn_layer = Some(FnLayerView {
                        image: result.image,
                        echoed_pages: result.echoed_pages,
                        pages: result.pages,
                        profile: result.profile,
                        os: result.os,
                        fixture: false,
                    });
                    match &result.reason {
                        Some(reason) => self.note(false, reason.clone()),
                        None => self.note(
                            true,
                            t!("events.fn_read_ok", profile = result.profile + 1).into_owned(),
                        ),
                    }
                } else {
                    self.pages.fn_page.fn_layer = None;
                    self.pages.fn_page.fn_reason = result.reason.clone();
                    self.probe_sleep(result.pages, result.echoed_pages, 0);
                    self.note(
                        false,
                        result
                            .reason
                            .unwrap_or_else(|| t!("events.fn_no_answer").into_owned()),
                    );
                }
            }
            Msg::Fn(Err(error)) => {
                self.pages.fn_page.fn_layer = None;
                self.pages.fn_page.fn_reason = Some(error.clone());
                self.note(
                    false,
                    t!("events.fn_read_failed", error = error).into_owned(),
                );
            }
            Msg::Mouse(Ok(snapshot)) => {
                // A placa respondeu: é daqui que o cartão tira o "conectado".
                self.note_board_answer();
                let unsupported = snapshot.unsupported.len();
                let answered = mouse::Field::ALL.len() - unsupported;
                self.ensure_mouse_view();
                if let Some(view) = self.pages.mouse.mouse_view.as_mut() {
                    view.draft.apply_snapshot(&snapshot);
                    view.loaded = snapshot.clone();
                    view.source = Source::Device;
                    view.refused = snapshot.refused.clone();
                    view.unsupported = snapshot.unsupported.clone();
                }
                let text = t!(
                    "events.mouse_read_summary",
                    answered = answered,
                    total = mouse::Field::ALL.len(),
                    unsupported = unsupported
                )
                .into_owned();
                self.note(unsupported == 0, text);
            }
            Msg::Mouse(Err(error)) => self.note(
                false,
                t!("events.mouse_read_failed", error = error).into_owned(),
            ),
            Msg::MouseWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    self.ensure_mouse_view();
                    if let Some(view) = self.pages.mouse.mouse_view.as_mut() {
                        view.draft.set_value(plan.field, &plan.expected);
                        set_snapshot_value(&mut view.loaded, plan.field, &plan.expected);
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Mouse,
                        outcome.sent,
                        t!(
                            "events.field_now",
                            field = mouse_field_name_pt(plan.field),
                            value = plan.expected.label()
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Mouse,
                        outcome.sent,
                        t!(
                            "events.field_value",
                            field = mouse_field_name_pt(plan.field),
                            value = mismatch.expected
                        )
                        .into_owned(),
                        t!(
                            "events.field_value",
                            field = mouse_field_name_pt(plan.field),
                            value = mismatch.got
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Mouse,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Mouse,
                        outcome.sent,
                    ));
                }
                self.pages.mouse.last_mouse = Some((plan, outcome));
            }
            Msg::MouseWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Mouse,
                    error,
                ));
            }
            Msg::MouseMagnetic(Ok(reading)) => {
                let draft = reading.draft();
                self.pages.mouse_magnetic.reading = Some(reading.clone());
                self.pages.mouse_magnetic.draft = Some(draft);
                self.pages.mouse_magnetic.empty_reason = None;
                self.note(
                    true,
                    t!(
                        "events.mouse_magnetic_read",
                        pairs = reading.describe_pairs(),
                        label = reading.label()
                    )
                    .into_owned(),
                );
            }
            Msg::MouseMagnetic(Err(error)) => {
                self.pages.mouse_magnetic.clear();
                self.pages.mouse_magnetic.empty_reason = Some(error.clone());
                self.note(
                    false,
                    t!("events.mouse_magnetic_failed", error = error).into_owned(),
                );
            }
            Msg::MouseMagneticWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(draft) = outcome.read_back {
                        self.pages.mouse_magnetic.draft = Some(draft);
                        if let Some(reading) = self.pages.mouse_magnetic.reading.as_mut() {
                            let params = crate::mouse_magnetic::params_from_draft(&draft);
                            reading.params = params.normalized();
                        }
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::MouseMagnetic,
                        outcome.sent,
                        t!("events.magnetic_9f_matches").into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::MouseMagnetic,
                        outcome.sent,
                        mismatch.expected.clone(),
                        mismatch.got.clone(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::MouseMagnetic,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::MouseMagnetic,
                        outcome.sent,
                    ));
                }
                self.pages.mouse_magnetic.last = Some((plan, outcome));
            }
            Msg::MouseMagneticWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::MouseMagnetic,
                    error,
                ));
            }
            Msg::MouseCalibrationSent(Ok((action, outcome))) => {
                if outcome.dry_run {
                    self.publish(crate::notice::Notice::simulated(
                        crate::notice::Domain::MouseCalibration,
                        0,
                        t!("events.calibration_assembled", action = action.label()).into_owned(),
                    ));
                } else {
                    // Não existe GET do byte calibrado: o envio não pode ser
                    // pintado como sucesso confirmado.
                    self.publish(crate::notice::Notice::unconfirmed(
                        crate::notice::Domain::MouseCalibration,
                        outcome.sent,
                        t!(
                            "events.calibration_no_readback",
                            action = action.label(),
                            frame = outcome.frame_hex
                        )
                        .into_owned(),
                    ));
                }
                self.pages.mouse_magnetic.last_cal = Some((action, outcome));
            }
            Msg::MouseCalibrationSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::MouseCalibration,
                    error,
                ));
            }
            Msg::Settings(Ok(snapshot)) => {
                self.note_board_answer();
                let unsupported = snapshot.unsupported.len();
                self.ensure_settings_view();
                if let Some(view) = self.pages.settings.settings_view.as_mut() {
                    view.draft.apply_snapshot(&snapshot);
                    view.loaded = snapshot.clone();
                    view.source = Source::Device;
                    view.refused = snapshot.refused.clone();
                    view.unsupported = snapshot.unsupported.clone();
                }
                self.note(
                    unsupported == 0,
                    t!("events.settings_read_summary", unsupported = unsupported).into_owned(),
                );
            }
            Msg::Settings(Err(error)) => self.note(
                false,
                t!("events.settings_read_failed", error = error).into_owned(),
            ),
            Msg::SettingWritten(Ok((outcome, plan))) => {
                let expected = settings::expected_value(&plan.knob);
                if outcome.verdict == Verdict::Landed {
                    self.ensure_settings_view();
                    if let Some(view) = self.pages.settings.settings_view.as_mut() {
                        view.draft.set_value(&plan.knob, &expected);
                        set_settings_snapshot_value(&mut view.loaded, plan.knob.kind(), &expected);
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                        t!(
                            "events.field_now",
                            field = plan.knob.field_name(),
                            value = expected.label()
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                        t!(
                            "events.field_value",
                            field = plan.knob.field_name(),
                            value = mismatch.expected
                        )
                        .into_owned(),
                        t!(
                            "events.field_value",
                            field = plan.knob.field_name(),
                            value = mismatch.got
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Settings,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                    ));
                }
                self.pages.settings.last_setting = Some((plan, outcome));
            }
            Msg::SettingWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Settings,
                    error,
                ));
            }
            Msg::SettingBatchWritten(Ok(results)) => {
                let total = results.len();
                let mut landed = 0;
                let mut diverged: Option<crate::writeflow::TextMismatch> = None;
                let mut frames = 0;
                for (plan, outcome) in results {
                    let expected = settings::expected_value(&plan.knob);
                    frames += outcome.sent;
                    if outcome.verdict == Verdict::Landed {
                        landed += 1;
                        self.ensure_settings_view();
                        if let Some(view) = self.pages.settings.settings_view.as_mut() {
                            view.draft.set_value(&plan.knob, &expected);
                            set_settings_snapshot_value(
                                &mut view.loaded,
                                plan.knob.kind(),
                                &expected,
                            );
                        }
                    } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                        if diverged.is_none() {
                            diverged = Some(mismatch.clone());
                        }
                    }
                }
                // Um preset é um plano só: a barra recebe uma linha, não uma
                // por campo. A divergência do primeiro campo que não voltou
                // basta para o resultado ser falha.
                if let Some(mismatch) = diverged {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Settings,
                        frames,
                        t!(
                            "events.preset_field_mismatch",
                            total = total,
                            expected = mismatch.expected
                        )
                        .into_owned(),
                        mismatch.got.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Settings,
                        frames,
                        t!("events.preset_checked", landed = landed, total = total).into_owned(),
                    ));
                }
            }
            Msg::SettingBatchWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Settings,
                    error,
                ));
            }
            Msg::MouseSleep(Ok(values)) => {
                // O frame carrega segundos; a tela edita segundos. Nenhuma
                // conversão para minutos no caminho de leitura.
                self.note_board_answer();
                self.pages.settings.sleep_24_seconds = values.wireless;
                self.pages.settings.sleep_bt_seconds = values.bluetooth;
                self.note(
                    true,
                    t!(
                        "events.sleep_read",
                        wireless = values.label(crate::mouse_sleep::SleepChannel::Wireless),
                        bluetooth = values.label(crate::mouse_sleep::SleepChannel::Bluetooth)
                    )
                    .into_owned(),
                );
                self.pages.settings.sleep_values = Some(values);
            }
            Msg::MouseSleep(Err(error)) => self.note(
                false,
                t!("events.sleep_read_failed", error = error).into_owned(),
            ),
            Msg::MouseSleepWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(values) = self.pages.settings.sleep_values.as_mut() {
                        match plan.channel {
                            crate::mouse_sleep::SleepChannel::Wireless => {
                                values.wireless = plan.seconds
                            }
                            crate::mouse_sleep::SleepChannel::Bluetooth => {
                                values.bluetooth = plan.seconds
                            }
                        }
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                        t!(
                            "events.sleep_now",
                            channel = plan.channel.label_pt(),
                            seconds = plan.seconds
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                        t!(
                            "events.channel_seconds",
                            channel = plan.channel.label_pt(),
                            value = mismatch.expected
                        )
                        .into_owned(),
                        t!(
                            "events.channel_seconds",
                            channel = plan.channel.label_pt(),
                            value = mismatch.got
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Settings,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Settings,
                        outcome.sent,
                    ));
                }
                self.pages.settings.last_sleep = Some((outcome, plan));
            }
            Msg::MouseSleepWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Settings,
                    error,
                ));
            }
            Msg::LayerRead(Ok(reading)) => {
                self.pages.light.layer_error = None;
                self.note(true, reading.describe());
                self.pages.light.layer_reading = Some(reading);
            }
            Msg::LayerRead(Err(error)) => {
                self.pages.light.layer_reading = None;
                self.pages.light.layer_error = Some(error.clone());
                // Sem leitura não há base: um rascunho pintado seria promessa de
                // uma camada que a placa não entregou. O teclado volta à lavagem
                // do efeito e o plano por tecla fica indisponível.
                self.pages.light.draft.layer.clear_all();
                self.pages.light.draft.layer.select(None);
                self.note(
                    false,
                    t!("events.perkey_read_failed", error = error).into_owned(),
                );
            }
            Msg::LayerSent(Ok((outcome, plan))) => {
                let pages = plan.pages();
                match &outcome.verdict {
                    crate::light_page::LightVerdict::Verified => {
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::Light,
                            pages,
                            plan.describe(),
                        ))
                    }
                    crate::light_page::LightVerdict::Simulated => {
                        self.publish(crate::notice::Notice::simulated(
                            crate::notice::Domain::Light,
                            pages,
                            t!("events.perkey_plan_assembled").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Unverified => {
                        self.publish(crate::notice::Notice::unconfirmed(
                            crate::notice::Domain::Light,
                            pages,
                            t!("events.perkey_sent_no_readback").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Mismatch { expected, got } => {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::Light,
                            pages,
                            expected.clone(),
                            got.clone(),
                        ))
                    }
                }
                self.pages.light.layer_outcome = Some(outcome);
            }
            Msg::LayerSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Light,
                    error,
                ));
            }
            // The global-effect handler lives with the rest of the app state
            // (app.rs); this arm only routes the worker's single result.
            Msg::LightSent(result) => self.handle_light_sent(result),
            Msg::SledRead(Ok(reading)) => {
                let present = reading.param.is_some();
                self.pages.light.sled_error = if present {
                    None
                } else {
                    Some(reading.note.clone())
                };
                self.note(present, reading.note.clone());
                self.pages.light.sled_reading = Some(reading);
            }
            Msg::SledRead(Err(error)) => {
                self.pages.light.sled_reading = None;
                self.pages.light.sled_error = Some(error.clone());
                self.note(
                    false,
                    t!("events.sled_read_failed", error = error).into_owned(),
                );
            }
            Msg::SledSent(Ok((outcome, plan))) => {
                let frames = usize::from(outcome.sent);
                match &outcome.verdict {
                    crate::light_page::LightVerdict::Verified => {
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::Sled,
                            frames,
                            plan.describe(),
                        ))
                    }
                    crate::light_page::LightVerdict::Simulated => {
                        self.publish(crate::notice::Notice::simulated(
                            crate::notice::Domain::Sled,
                            frames,
                            t!("events.sled_plan_assembled").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Unverified => {
                        self.publish(crate::notice::Notice::unconfirmed(
                            crate::notice::Domain::Sled,
                            frames,
                            t!("events.sled_sent_no_readback").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Mismatch { expected, got } => {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::Sled,
                            frames,
                            expected.clone(),
                            got.clone(),
                        ))
                    }
                }
                self.pages.light.sled_outcome = Some(outcome);
            }
            Msg::SledSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Sled,
                    error,
                ));
            }
            Msg::PowerSaveRead(Ok(reading)) => {
                self.pages.light.power_save_desired = reading.power_save;
                let text = t!(
                    "events.power_save_read",
                    state = if reading.power_save {
                        t!("events.power_on").into_owned()
                    } else {
                        t!("events.power_off").into_owned()
                    },
                    opcode = format!("0x{:02x}", reading.opcode),
                    suffix = if reading.read_only {
                        t!("events.power_save_readonly_suffix").into_owned()
                    } else {
                        String::new()
                    }
                )
                .into_owned();
                self.pages.light.power_save_error = None;
                self.pages.light.power_save = Some(reading);
                self.note(true, text);
            }
            Msg::PowerSaveRead(Err(error)) => {
                self.pages.light.power_save = None;
                self.pages.light.power_save_error = Some(error.clone());
                self.note(
                    false,
                    t!("events.power_save_read_failed", error = error).into_owned(),
                );
            }
            Msg::PowerSaveSent(Ok((outcome, plan))) => {
                let frames = usize::from(outcome.sent);
                match &outcome.verdict {
                    crate::light_page::LightVerdict::Verified => {
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::PowerSave,
                            frames,
                            plan.describe(),
                        ))
                    }
                    crate::light_page::LightVerdict::Simulated => {
                        self.publish(crate::notice::Notice::simulated(
                            crate::notice::Domain::PowerSave,
                            frames,
                            t!("events.power_save_plan_assembled").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Unverified => {
                        self.publish(crate::notice::Notice::unconfirmed(
                            crate::notice::Domain::PowerSave,
                            frames,
                            t!("events.power_save_sent_no_readback").into_owned(),
                        ))
                    }
                    crate::light_page::LightVerdict::Mismatch { expected, got } => {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::PowerSave,
                            frames,
                            expected.clone(),
                            got.clone(),
                        ))
                    }
                }
                self.pages.light.power_save_outcome = Some(outcome);
            }
            Msg::PowerSaveSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::PowerSave,
                    error,
                ));
            }
            Msg::MagneticRead(Ok(reading)) => {
                let present = reading.fields.len();
                let refused = reading.refused.len();
                self.pages.magnetic.reading = Some(reading.clone());
                self.pages.magnetic.draft = Some(reading.block.clone());
                self.pages.magnetic.field = reading.fields.first().copied();
                self.pages.magnetic.selected.clear();
                let text = if present == 0 {
                    t!("events.magnetic_read_none", refused = refused).into_owned()
                } else {
                    t!(
                        "events.magnetic_read_ok",
                        present = present,
                        refused = refused
                    )
                    .into_owned()
                };
                self.note(present > 0, text);
            }
            Msg::MagneticRead(Err(error)) => {
                self.pages.magnetic.reading = None;
                self.pages.magnetic.draft = None;
                self.note(
                    false,
                    t!("events.magnetic_read_failed", error = error).into_owned(),
                );
            }
            Msg::MagneticWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(block) = &outcome.read_back {
                        if let Some(reading) = self.pages.magnetic.reading.as_mut() {
                            reading.block = block.clone();
                            reading.fields = reading
                                .model
                                .fields()
                                .into_iter()
                                .filter(|field| {
                                    block.keys.iter().any(|key| key.get(*field).is_some())
                                })
                                .collect();
                        }
                        self.pages.magnetic.draft = Some(block.clone());
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::MagneticKeys,
                        outcome.sent,
                        t!("events.magnetic_block_matches").into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::MagneticKeys,
                        outcome.sent,
                        mismatch.expected.clone(),
                        mismatch.got.clone(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::MagneticKeys,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::MagneticKeys,
                        outcome.sent,
                    ));
                }
                self.pages.magnetic.last = Some((plan, outcome));
            }
            Msg::MagneticWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::MagneticKeys,
                    error,
                ));
            }
            Msg::CalibrationRead(Ok(reading)) => {
                let present = reading.fields.len();
                let refused = reading.refused.len();
                self.pages.calibration.reading = Some(reading);
                self.pages.calibration.read_error = None;
                let text = if present == 0 {
                    t!("events.travel_read_none", refused = refused).into_owned()
                } else {
                    t!(
                        "events.travel_read_ok",
                        present = present,
                        refused = refused
                    )
                    .into_owned()
                };
                self.note(present > 0, text);
            }
            Msg::CalibrationRead(Err(error)) => {
                self.pages.calibration.reading = None;
                self.pages.calibration.read_error = Some(error.clone());
                self.note(
                    false,
                    t!("events.travel_read_failed", error = error).into_owned(),
                );
            }
            Msg::CalibrationSent(Ok((outcome, plan))) => {
                let kind = plan.kind;
                // A varredura não tem leitura de volta: um envio real não é
                // sucesso confirmado, é "saiu e a placa não confirma".
                if outcome.simulated {
                    self.publish(crate::notice::Notice::simulated(
                        crate::notice::Domain::Calibration,
                        0,
                        outcome.note.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::unconfirmed(
                        crate::notice::Domain::Calibration,
                        outcome.sent,
                        t!("events.travel_sent_no_confirm", kind = kind.label()).into_owned(),
                    ));
                }
                // O assistente só avança quando a varredura daquela fase saiu.
                match kind {
                    CalibrationKind::Min => {
                        self.pages.calibration.assistant.min_sent();
                    }
                    CalibrationKind::Max => {
                        self.pages.calibration.assistant.max_sent();
                    }
                }
                let note = outcome.note.clone();
                self.pages.calibration.last = Some((plan, outcome));
                self.pages.calibration.progress.finish(note);
            }
            Msg::CalibrationSent(Err(error)) => {
                self.pages
                    .calibration
                    .progress
                    .finish(t!("events.failed_colon", error = error).into_owned());
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Calibration,
                    error,
                ));
            }
            Msg::CalibrationSettings(Ok(snapshot)) => match snapshot.kboption.clone() {
                Some(option) => {
                    self.pages.calibration.rt_stab = option.rt_stab.min(MAX_RT_STAB_MS);
                    self.pages.calibration.anti_touch = option.anti_mistouch;
                    self.pages.calibration.kboption = Some(option);
                    self.pages.calibration.control_error = None;
                    self.note(true, t!("events.kboption_read_ok").into_owned());
                }
                None => {
                    self.pages.calibration.kboption = None;
                    let text = snapshot
                        .unsupported
                        .first()
                        .cloned()
                        .unwrap_or_else(|| t!("events.kboption_no_block").into_owned());
                    self.pages.calibration.control_error = Some(text.clone());
                    self.note(false, text);
                }
            },
            Msg::CalibrationSettings(Err(error)) => {
                self.pages.calibration.kboption = None;
                self.pages.calibration.control_error = Some(error.clone());
                self.note(
                    false,
                    t!("events.kboption_read_failed", error = error).into_owned(),
                );
            }
            Msg::MagnetSent(Ok((outcome, plan))) => {
                if outcome.simulated {
                    self.publish(crate::notice::Notice::simulated(
                        crate::notice::Domain::MagneticKeys,
                        0,
                        outcome.note.clone(),
                    ));
                } else if let Some(mode) = outcome.read_back {
                    // Verde só quando o 0x9D devolve o modo pedido; um modo
                    // diferente é divergência, nunca sucesso.
                    let confirmed = match &plan.action {
                        crate::calibration_page::MagnetAction::Mode(wanted) => *wanted == mode,
                        _ => true,
                    };
                    if confirmed {
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::MagneticKeys,
                            outcome.sent,
                            t!("events.mode_returns", mode = mode.name()).into_owned(),
                        ));
                    } else {
                        self.publish(crate::notice::Notice::diverged(
                            crate::notice::Domain::MagneticKeys,
                            outcome.sent,
                            t!("events.mode_value", mode = plan.action.label()).into_owned(),
                            t!("events.mode_value", mode = mode.name()).into_owned(),
                        ));
                    }
                } else {
                    self.publish(crate::notice::Notice::unconfirmed(
                        crate::notice::Domain::MagneticKeys,
                        outcome.sent,
                        t!("events.stream_no_readback").into_owned(),
                    ));
                }
                self.pages.calibration.last_magnet = Some((plan, outcome));
            }
            Msg::MagnetSent(Err(error)) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::MagneticKeys,
                    error,
                ));
            }
            Msg::RemapRead(Ok(map)) => {
                self.pages.remap.load(map);
                self.note(true, t!("events.remap_read_ok").into_owned());
            }
            Msg::RemapRead(Err(error)) => {
                self.pages.remap.error = Some(error.clone());
                self.note(
                    false,
                    t!("events.buttons_read_failed", error = error).into_owned(),
                );
            }
            Msg::RemapWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(map) = self.pages.remap.map.as_mut() {
                        map[plan.index as usize] = plan.after[plan.index as usize];
                    }
                    if let Some(drafts) = self.pages.remap.drafts.as_mut() {
                        drafts[plan.index as usize] = plan.after[plan.index as usize];
                    }
                    self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Remap,
                        outcome.sent,
                        t!(
                            "events.field_now",
                            field = crate::remap_page::button_name(plan.index as usize),
                            value = plan.after_label()
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Remap,
                        outcome.sent,
                        t!(
                            "events.field_value",
                            field = crate::remap_page::button_name(plan.index as usize),
                            value = mismatch.expected
                        )
                        .into_owned(),
                        t!(
                            "events.field_value",
                            field = crate::remap_page::button_name(plan.index as usize),
                            value = mismatch.got
                        )
                        .into_owned(),
                    ));
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Remap,
                        error.clone(),
                    ));
                } else {
                    self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Remap,
                        outcome.sent,
                    ));
                }
                self.pages.remap.last = Some((plan, outcome));
            }
            Msg::RemapWritten(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Remap,
                    error,
                ));
            }
            Msg::WirelessSlot(Ok((profile, slot, bytes))) => {
                let panel = &mut self.pages.settings.wireless;
                panel.before = Some((profile, slot, bytes));
                let label = royuan_codec::wireless::ConnectionFunction::decode(bytes)
                    .map(|function| function.label())
                    .unwrap_or_else(|| {
                        t!("events.other_function", hex = frame::hex(&bytes)).into_owned()
                    });
                self.note(
                    true,
                    t!(
                        "events.wireless_slot_read",
                        profile = profile + 1,
                        slot = slot,
                        label = label,
                        bytes = frame::hex(&bytes)
                    )
                    .into_owned(),
                );
            }
            Msg::WirelessSlot(Err(error)) => {
                self.note(
                    false,
                    t!("events.slot_read_failed", error = error).into_owned(),
                );
            }
            Msg::WirelessStatus(Ok(code)) => {
                self.pages.settings.wireless.status = Some(Ok(code));
                let label = royuan_codec::wireless::ConnectionStatus { code }
                    .label()
                    .map(str::to_string)
                    .unwrap_or_else(|| t!("events.wireless_status_no_name").into_owned());
                self.note(
                    true,
                    t!("events.wireless_status_read", code = code, label = label).into_owned(),
                );
            }
            Msg::WirelessStatus(Err(error)) => {
                self.pages.settings.wireless.status = Some(Err(error.clone()));
                self.note(
                    false,
                    t!("events.wireless_status_failed", error = error).into_owned(),
                );
            }
            Msg::WirelessSent(Ok((outcome, plan))) => {
                match &outcome.verdict {
                    Verdict::Landed => self.publish(crate::notice::Notice::landed_with(
                        crate::notice::Domain::Wireless,
                        outcome.sent,
                        t!(
                            "events.key_now_loads",
                            slot = plan.slot,
                            label = plan.after_label()
                        )
                        .into_owned(),
                    )),
                    Verdict::Mismatch(mismatch) => self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Wireless,
                        outcome.sent,
                        t!(
                            "events.key_value",
                            slot = plan.slot,
                            value = frame::hex(&mismatch.expected)
                        )
                        .into_owned(),
                        t!(
                            "events.key_value",
                            slot = plan.slot,
                            value = frame::hex(&mismatch.got)
                        )
                        .into_owned(),
                    )),
                    Verdict::Failed(error) => self.publish(crate::notice::Notice::io_failed(
                        crate::notice::Domain::Wireless,
                        error.clone(),
                    )),
                    Verdict::Simulated => self.publish(crate::notice::Notice::simulated(
                        crate::notice::Domain::Wireless,
                        outcome.sent,
                        t!("events.key_plan_assembled", slot = plan.slot).into_owned(),
                    )),
                    Verdict::Canceled => self.publish(crate::notice::Notice::canceled(
                        crate::notice::Domain::Wireless,
                        outcome.sent,
                    )),
                }
                self.pages.settings.wireless.last = Some((plan, outcome));
            }
            Msg::WirelessSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Wireless,
                    error,
                ));
            }
            Msg::RecoilRead(Ok((gun, bullets))) => {
                match self.pages.recoil.apply_read(gun, bullets) {
                    Ok(()) => self.note(
                        true,
                        t!(
                            "events.recoil_read_ok",
                            gun = crate::recoil_page::gun_label(gun),
                            shots = self.pages.recoil.draft.bullets().len()
                        )
                        .into_owned(),
                    ),
                    Err(error) => self.note(
                        false,
                        t!("events.recoil_read_refused", error = error).into_owned(),
                    ),
                }
            }
            Msg::RecoilRead(Err(error)) => {
                self.pages.recoil.last_error = Some(error.clone());
                self.note(
                    false,
                    t!("events.recoil_read_failed", error = error).into_owned(),
                );
            }
            Msg::RecoilWritten(Ok((outcome, plan))) => {
                let gun = crate::recoil_page::gun_label(plan.gun);
                match &outcome.verdict {
                    Verdict::Landed => {
                        self.pages.recoil.source = Some(Source::Device);
                        self.pages.recoil.loaded_gun = Some(plan.gun);
                        self.pages.recoil.last_error = None;
                        self.publish(crate::notice::Notice::landed_with(
                            crate::notice::Domain::Recoil,
                            outcome.sent,
                            t!(
                                "events.recoil_written",
                                gun = gun,
                                pages = plan.pages.len(),
                                shots = plan.bullets.len()
                            )
                            .into_owned(),
                        ));
                    }
                    Verdict::Simulated => {
                        self.publish(crate::notice::Notice::simulated(
                            crate::notice::Domain::Recoil,
                            outcome.sent,
                            t!("events.gun_plan_assembled", gun = gun).into_owned(),
                        ));
                    }
                    Verdict::Mismatch(mismatch) => self.publish(crate::notice::Notice::diverged(
                        crate::notice::Domain::Recoil,
                        outcome.sent,
                        t!("events.gun_value", gun = gun, value = mismatch.expected).into_owned(),
                        t!("events.gun_value", gun = gun, value = mismatch.got).into_owned(),
                    )),
                    Verdict::Failed(error) => {
                        self.publish(crate::notice::Notice::io_failed(
                            crate::notice::Domain::Recoil,
                            error.clone(),
                        ));
                    }
                    Verdict::Canceled => {
                        self.publish(crate::notice::Notice::canceled(
                            crate::notice::Domain::Recoil,
                            outcome.sent,
                        ));
                    }
                }
                self.pages.recoil.last = Some((plan, outcome));
            }
            Msg::RecoilWritten(Err(error)) => {
                self.pages.recoil.last_error = Some(error.clone());
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Recoil,
                    error,
                ));
            }
            Msg::ScreenSent(Ok(outcome)) => {
                let (ok, text) = screen_note(&outcome);
                self.note(ok, text);
                self.pages.screen.screen_outcome = Some(outcome);
            }
            Msg::ScreenSent(Err(error)) => {
                self.publish(crate::notice::Notice::io_failed(
                    crate::notice::Domain::Screen,
                    error,
                ));
            }
            Msg::ScreenLoaded(Ok((path, loaded))) => {
                self.pages.screen.screen_form.image.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                });
                self.pages.screen.screen_form.image.error = None;
                self.pages.screen.screen_form.image.preview_error = None;
                self.note(true, t!("events.screen_decoded").into_owned());
            }
            Msg::ScreenLoaded(Err(error)) => {
                self.pages.screen.screen_form.image.preview_error = Some(error.clone());
                self.pages.screen.screen_form.image.error = Some(error.clone());
                self.note(false, error);
            }
            Msg::ScreenPlanned(Ok((plan, files))) => {
                self.pages.screen.screen_form.animation.files = files;
                let total = plan.total_pages;
                self.note(
                    true,
                    t!("events.screen_animation_planned", total = total).into_owned(),
                );
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Screen(plan.clone()),
                    confirm_view_screen(&plan),
                ));
            }
            Msg::ScreenPlanned(Err(error)) => {
                self.note(false, error);
            }
            Msg::ScreenProgress { .. } => {
                // Progress is consumed by `poll`, which keeps the job alive
                // and only updates its label.
            }
            Msg::BackedUp(Ok(summary)) => {
                let supported = summary.supported;
                let total = summary.total();
                let path = summary.path.display().to_string();
                self.publish(crate::notice::Notice::saved(
                    crate::notice::Domain::Backup,
                    supported,
                    t!("events.backup_regions_noun").into_owned(),
                    t!(
                        "events.backup_path_summary",
                        path = path,
                        supported = supported,
                        total = total
                    )
                    .into_owned(),
                ));
                self.pages.backup.backup = Some(summary);
            }
            Msg::BackedUp(Err(error)) => self.publish(crate::notice::Notice::file_failed(
                crate::notice::Domain::Backup,
                error,
            )),
            Msg::Previewed(Ok(preview)) => {
                self.note(
                    true,
                    t!("events.restore_plan_read", path = preview.path.display()).into_owned(),
                );
                self.pages.backup.preview = Some(preview);
            }
            Msg::Previewed(Err(error)) => self.publish(crate::notice::Notice::file_failed(
                crate::notice::Domain::Backup,
                t!("events.backup_unreadable", error = error).into_owned(),
            )),
            Msg::Restored(Ok(report)) => {
                // Um plano de restauração é um aviso só: a contagem das
                // regiões conferidas, não uma linha por região.
                let verified = report.verified();
                let unverified = report.unverifiable().len();
                let skipped = report.skipped();
                self.publish(crate::notice::Notice::restored(
                    crate::notice::Domain::Backup,
                    verified,
                    unverified,
                    if skipped > 0 {
                        t!("events.regions_skipped", skipped = skipped).into_owned()
                    } else {
                        t!("events.no_region_skipped").into_owned()
                    },
                ));
                self.pages.backup.restore_report = Some(report);
            }
            Msg::Restored(Err(error)) => self.publish(crate::notice::Notice::file_failed(
                crate::notice::Domain::Backup,
                t!("events.restore_failed", error = error).into_owned(),
            )),
        }
    }
    pub(crate) fn poll(&mut self, ctx: Option<&egui::Context>) {
        let Some(mut job) = self.job.take() else {
            return;
        };
        loop {
            match job.rx.try_recv() {
                Ok(Msg::ScreenProgress { done, total }) => {
                    job.progress = Some((done, total));
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                    continue;
                }
                Ok(msg) => {
                    self.handle(msg);
                    return;
                }
                Err(TryRecvError::Empty) => {
                    self.job = Some(job);
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    // A worker that died mid-scan must not leave the panel
                    // spinning "conectando" forever.
                    if matches!(
                        self.discovery_phase,
                        crate::discovery::DiscoveryPhase::Scanning
                    ) {
                        self.discovery_phase = crate::discovery::DiscoveryPhase::Failed {
                            reason: t!("events.worker_enum_no_answer").into_owned(),
                        };
                    }
                    self.pages
                        .calibration
                        .progress
                        .finish(t!("events.worker_no_answer").into_owned());
                    self.note(
                        false,
                        t!("events.worker_no_answer_label", label = job.label).into_owned(),
                    );
                    return;
                }
            }
        }
    }
}

impl GuiApp {
    /// Hand the frame to the keyboard page and take its state back.
    pub(crate) fn show_keyboard(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.keyboard);
        let _ = page.ui(ui, self);
        self.pages.keyboard = page;
    }

    /// Hand the frame to the macro_page page and take its state back.
    pub(crate) fn show_macro_page(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.macro_page);
        let _ = page.ui(ui, self);
        self.pages.macro_page = page;
    }

    /// Hand the frame to the fn_page page and take its state back.
    pub(crate) fn show_fn_page(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.fn_page);
        let _ = page.ui(ui, self);
        self.pages.fn_page = page;
    }

    /// Hand the frame to the mouse page and take its state back.
    pub(crate) fn show_mouse(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.mouse);
        let _ = page.ui(ui, self);
        self.pages.mouse = page;
    }

    /// Hand the frame to the button-remap page and take its state back.
    pub(crate) fn show_remap(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.remap);
        let _ = page.ui(ui, self);
        self.pages.remap = page;
    }

    /// Hand the frame to the calibration page and take its state back.
    pub(crate) fn show_calibration(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.calibration);
        let _ = page.ui(ui, self);
        self.pages.calibration = page;
    }

    /// Hand the frame to the settings page and take its state back.
    pub(crate) fn show_settings(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.settings);
        let _ = page.ui(ui, self);
        self.pages.settings = page;
    }

    /// Hand the frame to the screen page and take its state back.
    pub(crate) fn show_screen(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.screen);
        let _ = page.ui(ui, self);
        self.pages.screen = page;
    }

    /// Hand the frame to the backup page and take its state back.
    pub(crate) fn show_backup(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.backup);
        let _ = page.ui(ui, self);
        self.pages.backup = page;
    }

    /// Hand the frame to the keyboard raw test and take its state back.
    pub(crate) fn show_keytest(&mut self, ui: &mut egui::Ui) {
        let (polling_hz, dpi, pointer_read) = self.pointer_summary();
        let ctx = crate::rawtest_page::RawTestContext {
            has_board: self.board().is_some(),
            demo: self.is_demo(),
            vendor: self.board().map(|board| board.vendor_id).unwrap_or(0),
            product: self.board().map(|board| board.product_id).unwrap_or(0),
            profile: self.profile,
            theme: self.theme,
            polling_hz,
            dpi,
            pointer_read,
        };
        let mut page = std::mem::take(&mut self.pages.keytest);
        page.ui(ui, &ctx);
        self.pages.keytest = page;
    }

    /// Hand the frame to the mouse raw test and take its state back.
    pub(crate) fn show_mousetest(&mut self, ui: &mut egui::Ui) {
        let (polling_hz, dpi, pointer_read) = self.pointer_summary();
        let ctx = crate::rawtest_page::RawTestContext {
            has_board: self.board().is_some(),
            demo: self.is_demo(),
            vendor: self.board().map(|board| board.vendor_id).unwrap_or(0),
            product: self.board().map(|board| board.product_id).unwrap_or(0),
            profile: self.profile,
            theme: self.theme,
            polling_hz,
            dpi,
            pointer_read,
        };
        let mut page = std::mem::take(&mut self.pages.mousetest);
        page.ui(ui, &ctx);
        self.pages.mousetest = page;
    }

    /// Hand the frame to the local settings page and take its state back.
    pub(crate) fn show_localsettings(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.localsettings);
        let _ = page.ui(ui, self);
        self.pages.localsettings = page;
    }

    /// Hand the frame to the about page and take its state back.
    pub(crate) fn show_about(&mut self, ui: &mut egui::Ui) {
        let mut page = std::mem::take(&mut self.pages.about);
        let _ = page.ui(ui, self);
        self.pages.about = page;
    }
}
