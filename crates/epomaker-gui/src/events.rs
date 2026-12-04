//! The worker messages and the single action queue.
//!
//! `handle` is the only place a `Msg` turns into state: it updates the page
//! that owns the data, says what happened, and never spawns a second job.
//! `poll` drains the one receiver and frees the slot when the worker ends.

#[allow(unused_imports)]
use crate::prelude::*;
use crate::fn_page::FnLayerView;
use crate::calibration_page::{CalibrationKind, MAX_RT_STAB_MS};
use crate::keyboard::{LayerView, WriteReport};
use crate::mouse_page::{mouse_field_name_pt, set_snapshot_value};
use crate::screen_page::ScreenPreview;
use crate::settings_page::set_settings_snapshot_value;

impl GuiApp {
    pub(crate) fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Boards(Ok(boards)) => {
                self.note(true, format!("{} placa(s) encontrada(s)", boards.len()));
                self.boards = boards;
                if self.boards.is_empty() {
                    self.enter_demo();
                } else if self.selection.is_none() {
                    self.select_device(0);
                }
            }
            Msg::Boards(Err(error)) => self.note(false, format!("descoberta falhou: {error}")),
            Msg::Layer(Ok((profile, bytes))) => {
                self.profile = profile;
                self.pages.keyboard.layer = Some(LayerView::from_bytes(Source::Device, profile, &bytes));
                self.pages.keyboard.selected_slot = None;
                self.note(
                    true,
                    format!("perfil {} lido da placa (512 bytes)", profile + 1),
                );
            }
            Msg::Layer(Err(error)) => self.note(false, format!("leitura falhou: {error}")),
            Msg::Written(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(layer) = self.pages.keyboard.layer.as_mut() {
                        layer.original[plan.slot as usize] = KeySlot::decode(plan.after);
                    }
                    self.note(true, format!("tecla {} confirmado por leitura", plan.slot));
                } else {
                    self.note(
                        false,
                        format!("tecla {}: a leitura de volta não confere", plan.slot),
                    );
                }
                self.pages.keyboard.last_write = Some(WriteReport { plan, outcome });
            }
            Msg::Written(Err(error)) => {
                self.note(false, format!("escrita falhou: {error}"));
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
                    format!(
                        "{count} macro(s) lido(s) de 50 slots, {empty} livre(s); \
                         {echoed} página(s) voltaram como eco, {skipped} macro(s) não decodificaram"
                    ),
                );
            }
            Msg::Macros(Err(error)) => {
                self.note(false, format!("leitura de macros falhou: {error}"))
            }
            Msg::MacroWritten(Ok((outcome, plan))) => {
                {
                    let slot = plan.slot;
                    let landed = outcome.verdict == Verdict::Landed;
                    if landed {
                        self.upsert_macro_row(slot);
                        // O conjunto é o "scheme" global do fornecedor: o slot
                        // conferido entra nele, não é um arquivo por macro.
                        let slots = self.pages.macro_page.macro_rows.len();
                        self.note(
                            true,
                            format!(
                                "{} ({} bytes comparados)",
                                crate::macro_page::scheme_saved(slot, slots),
                                outcome.compared
                            ),
                        );
                    } else if let Verdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("macro {slot} falhou: {error}"));
                    } else {
                        self.note(false, format!("macro {slot}: a releitura não confere"));
                    }
                    self.pages.macro_page.macro_outcome = Some((slot, outcome));
                }
            }
            Msg::MacroWritten(Err(error)) => {
                self.note(false, format!("escrita de macro falhou: {error}"));
            }
            Msg::Fn(Ok(result)) => {
                if result.answered {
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
                            format!(
                                "0x90 respondeu às 8 páginas; camada Fn do perfil {} lida",
                                result.profile + 1
                            ),
                        ),
                    }
                } else {
                    self.pages.fn_page.fn_layer = None;
                    self.pages.fn_page.fn_reason = result.reason.clone();
                    self.note(
                        false,
                        result
                            .reason
                            .unwrap_or_else(|| "0x90 não respondeu".to_string()),
                    );
                }
            }
            Msg::Fn(Err(error)) => {
                self.pages.fn_page.fn_layer = None;
                self.pages.fn_page.fn_reason = Some(error.clone());
                self.note(false, format!("leitura Fn falhou: {error}"));
            }
            Msg::Mouse(Ok(snapshot)) => {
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
                let text = format!(
                    "{answered} de {} ajustes do mouse responderam ({unsupported} recusado(s) com eco)",
                    mouse::Field::ALL.len()
                );
                self.note(unsupported == 0, text);
            }
            Msg::Mouse(Err(error)) => self.note(false, format!("leitura do mouse falhou: {error}")),
            Msg::MouseWritten(Ok((outcome, plan))) => {
                {
                    if outcome.verdict == Verdict::Landed {
                        self.ensure_mouse_view();
                        if let Some(view) = self.pages.mouse.mouse_view.as_mut() {
                            view.draft.set_value(plan.field, &plan.expected);
                            set_snapshot_value(&mut view.loaded, plan.field, &plan.expected);
                        }
                        self.note(
                            true,
                            format!(
                                "{}: leitura de volta confere ({})",
                                mouse_field_name_pt(plan.field),
                                plan.expected.label()
                            ),
                        );
                    } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                        self.note(
                            false,
                            format!(
                                "{}: a leitura de volta não confere — esperado {}, lido {}",
                                mouse_field_name_pt(plan.field),
                                mismatch.expected,
                                mismatch.got
                            ),
                        );
                    } else if let Verdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("{}: {error}", mouse_field_name_pt(plan.field)));
                    }
                    self.pages.mouse.last_mouse = Some((plan, outcome));
                }
            }
            Msg::MouseWritten(Err(error)) => {
                self.note(false, format!("escrita do mouse falhou: {error}"));
            }
            Msg::MouseMagnetic(Ok(reading)) => {
                let draft = reading.draft();
                self.pages.mouse_magnetic.reading = Some(reading.clone());
                self.pages.mouse_magnetic.draft = Some(draft);
                self.pages.mouse_magnetic.empty_reason = None;
                self.note(
                    true,
                    format!(
                        "eixo magnético lido (0x9F): {} · {}",
                        reading.describe_pairs(),
                        reading.label()
                    ),
                );
            }
            Msg::MouseMagnetic(Err(error)) => {
                self.pages.mouse_magnetic.clear();
                self.pages.mouse_magnetic.empty_reason = Some(error.clone());
                self.note(false, format!("eixo magnético: {error}"));
            }
            Msg::MouseMagneticWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(draft) = outcome.read_back {
                        self.pages.mouse_magnetic.draft = Some(draft);
                        if let Some(reading) = self.pages.mouse_magnetic.reading.as_mut() {
                            let params =
                                crate::mouse_magnetic::params_from_draft(&draft);
                            reading.params = params.normalized();
                        }
                    }
                    self.note(
                        true,
                        format!(
                            "eixo magnético: {} frame(s) enviados, o 0x9F confere nos cinco níveis",
                            outcome.sent
                        ),
                    );
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.note(
                        false,
                        format!(
                            "eixo magnético: a leitura de volta não confere — {}",
                            mismatch.got
                        ),
                    );
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.note(false, format!("eixo magnético: {error}"));
                }
                self.pages.mouse_magnetic.last = Some((plan, outcome));
            }
            Msg::MouseMagneticWritten(Err(error)) => {
                self.note(false, format!("escrita do eixo magnético falhou: {error}"));
            }
            Msg::MouseCalibrationSent(Ok((action, outcome))) => {
                let text = if outcome.dry_run {
                    format!("dry-run: calibração não enviada · {}", outcome.frame_hex)
                } else {
                    format!("calibração enviada ({} frame), sem releitura", outcome.sent)
                };
                self.note(true, text);
                self.pages.mouse_magnetic.last_cal = Some((action, outcome));
            }
            Msg::MouseCalibrationSent(Err(error)) => {
                self.note(false, format!("calibração do eixo magnético falhou: {error}"));
            }
            Msg::Settings(Ok(snapshot)) => {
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
                    format!("ajustes lidos; {unsupported} campo(s) recusado(s) com eco"),
                );
            }
            Msg::Settings(Err(error)) => {
                self.note(false, format!("leitura dos ajustes falhou: {error}"))
            }
            Msg::SettingWritten(Ok((outcome, plan))) => {
                {
                    let expected = settings::expected_value(&plan.knob);
                    if outcome.verdict == Verdict::Landed {
                        self.ensure_settings_view();
                        if let Some(view) = self.pages.settings.settings_view.as_mut() {
                            view.draft.set_value(&plan.knob, &expected);
                            set_settings_snapshot_value(
                                &mut view.loaded,
                                plan.knob.kind(),
                                &expected,
                            );
                        }
                        self.note(
                            true,
                            format!(
                                "{}: leitura de volta confere ({})",
                                plan.knob.field_name(),
                                expected.label()
                            ),
                        );
                    } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                        self.note(
                            false,
                            format!(
                                "{}: a leitura de volta não confere — esperado {}, lido {}",
                                plan.knob.field_name(),
                                mismatch.expected,
                                mismatch.got
                            ),
                        );
                    } else if let Verdict::Failed(error) = &outcome.verdict {
                        self.note(false, format!("{}: {error}", plan.knob.field_name()));
                    }
                    self.pages.settings.last_setting = Some((plan, outcome));
                }
            }
            Msg::SettingWritten(Err(error)) => {
                self.note(false, format!("escrita de ajuste falhou: {error}"));
            }
            Msg::SettingBatchWritten(Ok(results)) => {
                let total = results.len();
                let mut landed = 0;
                let mut failed = 0;
                for (plan, outcome) in results {
                    let expected = settings::expected_value(&plan.knob);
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
                        failed += 1;
                        self.note(
                            false,
                            format!(
                                "preset · {}: esperado {}, lido {}",
                                plan.knob.field_name(),
                                mismatch.expected,
                                mismatch.got
                            ),
                        );
                    } else if let Verdict::Failed(error) = &outcome.verdict {
                        failed += 1;
                        self.note(false, format!("preset · {}: {error}", plan.knob.field_name()));
                    }
                }
                self.note(
                    failed == 0,
                    format!("preset: {landed} de {total} ajuste(s) com releitura conferida"),
                );
            }
            Msg::SettingBatchWritten(Err(error)) => {
                self.note(false, format!("preset falhou: {error}"));
            }
            Msg::MouseSleep(Ok(values)) => {
                self.pages.settings.sleep_24_minutes =
                    crate::mouse_sleep::seconds_to_minutes(values.wireless);
                self.pages.settings.sleep_bt_minutes =
                    crate::mouse_sleep::seconds_to_minutes(values.bluetooth);
                self.note(
                    true,
                    format!(
                        "sleeps lidos: 2.4G {} · BT {}",
                        values.label(crate::mouse_sleep::SleepChannel::Wireless),
                        values.label(crate::mouse_sleep::SleepChannel::Bluetooth)
                    ),
                );
                self.pages.settings.sleep_values = Some(values);
            }
            Msg::MouseSleep(Err(error)) => {
                self.note(false, format!("leitura dos sleeps falhou: {error}"))
            }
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
                    self.note(
                        true,
                        format!("{}: releitura confere ({} s)", plan.channel.label_pt(), plan.seconds),
                    );
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.note(
                        false,
                        format!(
                            "{}: esperado {}, lido {}",
                            plan.channel.label_pt(),
                            mismatch.expected,
                            mismatch.got
                        ),
                    );
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.note(false, format!("{}: {error}", plan.channel.label_pt()));
                }
                self.pages.settings.last_sleep = Some((outcome, plan));
            }
            Msg::MouseSleepWritten(Err(error)) => {
                self.note(false, format!("escrita do sleep falhou: {error}"))
            }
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
                self.note(false, format!("leitura da luz lateral falhou: {error}"));
            }
            Msg::SledSent(Ok((outcome, plan))) => {
                let ok = matches!(
                    &outcome.verdict,
                    crate::light_page::LightVerdict::Verified
                        | crate::light_page::LightVerdict::Simulated
                );
                let text = format!("luz lateral: {} — {}", plan.describe(), outcome.describe());
                self.pages.light.sled_outcome = Some(outcome);
                self.note(ok, text);
            }
            Msg::SledSent(Err(error)) => {
                self.note(false, format!("envio da luz lateral falhou: {error}"));
            }
            Msg::PowerSaveRead(Ok(reading)) => {
                self.pages.light.power_save_desired = reading.power_save;
                let text = format!(
                    "power save {} — lido de 0x{:02x}{}",
                    if reading.power_save { "ligado" } else { "desligado" },
                    reading.opcode,
                    if reading.read_only { " (somente leitura no gen2)" } else { "" }
                );
                self.pages.light.power_save_error = None;
                self.pages.light.power_save = Some(reading);
                self.note(true, text);
            }
            Msg::PowerSaveRead(Err(error)) => {
                self.pages.light.power_save = None;
                self.pages.light.power_save_error = Some(error.clone());
                self.note(false, format!("leitura de power save falhou: {error}"));
            }
            Msg::PowerSaveSent(Ok((outcome, plan))) => {
                let ok = matches!(
                    &outcome.verdict,
                    crate::light_page::LightVerdict::Verified
                        | crate::light_page::LightVerdict::Simulated
                );
                let text = format!("power save: {} — {}", plan.describe(), outcome.describe());
                self.pages.light.power_save_outcome = Some(outcome);
                self.note(ok, text);
            }
            Msg::PowerSaveSent(Err(error)) => {
                self.note(false, format!("envio de power save falhou: {error}"));
            }
            Msg::MagneticRead(Ok(reading)) => {
                let present = reading.fields.len();
                let refused = reading.refused.len();
                self.pages.magnetic.reading = Some(reading.clone());
                self.pages.magnetic.draft = Some(reading.block.clone());
                self.pages.magnetic.field = reading.fields.first().copied();
                self.pages.magnetic.selected.clear();
                let text = if present == 0 {
                    format!(
                        "o bloco magnético não devolveu campo nenhum ({refused} recusado(s)); \
                         nada a editar nesta placa"
                    )
                } else {
                    format!(
                        "{present} campo(s) magnético(s) lido(s); {refused} recusado(s) com o \
                         motivo medido"
                    )
                };
                self.note(present > 0, text);
            }
            Msg::MagneticRead(Err(error)) => {
                self.pages.magnetic.reading = None;
                self.pages.magnetic.draft = None;
                self.note(false, format!("leitura magnética falhou: {error}"));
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
                    self.note(
                        true,
                        format!(
                            "chaves magnéticas: {} página(s) enviadas, leitura de volta confere",
                            outcome.sent
                        ),
                    );
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.note(
                        false,
                        format!(
                            "chaves magnéticas: a leitura de volta não confere — {}",
                            mismatch.got
                        ),
                    );
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.note(false, format!("chaves magnéticas: {error}"));
                }
                self.pages.magnetic.last = Some((plan, outcome));
            }
            Msg::MagneticWritten(Err(error)) => {
                self.note(false, format!("escrita magnética falhou: {error}"));
            }
            Msg::CalibrationRead(Ok(reading)) => {
                let present = reading.fields.len();
                let refused = reading.refused.len();
                self.pages.calibration.reading = Some(reading);
                self.pages.calibration.read_error = None;
                let text = if present == 0 {
                    format!(
                        "a leitura de curso não devolveu campo nenhum ({refused} recusado(s)); \
                         nada a calibrar nesta placa"
                    )
                } else {
                    format!(
                        "{present} campo(s) de curso lido(s); {refused} recusado(s) com o \
                         motivo medido"
                    )
                };
                self.note(present > 0, text);
            }
            Msg::CalibrationRead(Err(error)) => {
                self.pages.calibration.reading = None;
                self.pages.calibration.read_error = Some(error.clone());
                self.note(false, format!("leitura de curso falhou: {error}"));
            }
            Msg::CalibrationSent(Ok((outcome, plan))) => {
                let kind = plan.kind;
                self.note(true, outcome.note.clone());
                if !outcome.simulated {
                    self.note(
                        true,
                        format!(
                            "{} enviado ({} frame(s)); a placa não confirma — confira o curso \
                             no teclado",
                            kind.label(),
                            outcome.sent
                        ),
                    );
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
                    .finish(format!("falhou: {error}"));
                self.note(false, format!("calibração falhou: {error}"));
            }
            Msg::CalibrationSettings(Ok(snapshot)) => {
                match snapshot.kboption.clone() {
                    Some(option) => {
                        self.pages.calibration.rt_stab = option.rt_stab.min(MAX_RT_STAB_MS);
                        self.pages.calibration.anti_touch = option.anti_mistouch;
                        self.pages.calibration.kboption = Some(option);
                        self.pages.calibration.control_error = None;
                        self.note(
                            true,
                            "bloco KBOPTION lido (0x89): RT stab e anti-toque agora têm um \
                             'antes' para comparar",
                        );
                    }
                    None => {
                        self.pages.calibration.kboption = None;
                        let text = snapshot
                            .unsupported
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "0x89 não devolveu o bloco KBOPTION".to_string());
                        self.pages.calibration.control_error = Some(text.clone());
                        self.note(false, text);
                    }
                }
            }
            Msg::CalibrationSettings(Err(error)) => {
                self.pages.calibration.kboption = None;
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, format!("leitura do KBOPTION falhou: {error}"));
            }
            Msg::MagnetSent(Ok((outcome, plan))) => {
                let simulated = outcome.simulated;
                let note = outcome.note.clone();
                // Verde só quando é dry-run ou quando a leitura de volta
                // confirma o que foi pedido; um modo divergente é falha.
                let confirmed = match (&plan.action, outcome.read_back) {
                    (crate::calibration_page::MagnetAction::Mode(wanted), Some(got)) => {
                        *wanted == got
                    }
                    _ => true,
                };
                self.note(simulated || confirmed, note.clone());
                if let Some(mode) = outcome.read_back {
                    if confirmed {
                        self.note(
                            true,
                            format!(
                                "leitura de volta pelo 0x9D confirma o modo {}",
                                mode.name()
                            ),
                        );
                    } else {
                        self.note(
                            false,
                            format!(
                                "leitura de volta pelo 0x9D devolveu {} — a escrita não confere",
                                mode.name()
                            ),
                        );
                    }
                }
                if !simulated && outcome.read_back.is_none() {
                    self.note(
                        true,
                        "frame enviado; o stream 0x1B não tem leitura de volta nesta família"
                            .to_string(),
                    );
                }
                self.pages.calibration.last_magnet = Some((plan, outcome));
            }
            Msg::MagnetSent(Err(error)) => {
                self.pages.calibration.control_error = Some(error.clone());
                self.note(false, format!("controle magnético falhou: {error}"));
            }
            Msg::RemapRead(Ok(map)) => {
                self.pages.remap.load(map);
                self.note(
                    true,
                    "16 funções dos botões lidas por 0x81; a escrita relê e compara",
                );
            }
            Msg::RemapRead(Err(error)) => {
                self.pages.remap.error = Some(error.clone());
                self.note(false, format!("leitura dos botões falhou: {error}"));
            }
            Msg::RemapWritten(Ok((outcome, plan))) => {
                if outcome.verdict == Verdict::Landed {
                    if let Some(map) = self.pages.remap.map.as_mut() {
                        map[plan.index as usize] = plan.after[plan.index as usize];
                    }
                    if let Some(drafts) = self.pages.remap.drafts.as_mut() {
                        drafts[plan.index as usize] = plan.after[plan.index as usize];
                    }
                    self.note(
                        true,
                        format!(
                            "{}: leitura de volta confere ({})",
                            crate::remap_page::button_name(plan.index as usize),
                            plan.after_label()
                        ),
                    );
                } else if let Verdict::Mismatch(mismatch) = &outcome.verdict {
                    self.note(
                        false,
                        format!(
                            "{}: a leitura de volta não confere — esperado {}, lido {}",
                            crate::remap_page::button_name(plan.index as usize),
                            mismatch.expected,
                            mismatch.got
                        ),
                    );
                } else if let Verdict::Failed(error) = &outcome.verdict {
                    self.note(
                        false,
                        format!("{}: {error}", crate::remap_page::button_name(plan.index as usize)),
                    );
                }
                self.pages.remap.last = Some((plan, outcome));
            }
            Msg::RemapWritten(Err(error)) => {
                self.note(false, format!("escrita do botão falhou: {error}"));
            }
            Msg::WirelessSlot(Ok((profile, slot, bytes))) => {
                let panel = &mut self.pages.settings.wireless;
                panel.before = Some((profile, slot, bytes));
                let label = royuan_codec::wireless::ConnectionFunction::decode(bytes)
                    .map(|function| function.label())
                    .unwrap_or_else(|| format!("outra função ({})", frame::hex(&bytes)));
                self.note(
                    true,
                    format!(
                        "perfil {} tecla {slot} lida: {label} · bytes {}",
                        profile + 1,
                        frame::hex(&bytes)
                    ),
                );
            }
            Msg::WirelessSlot(Err(error)) => {
                self.note(false, format!("leitura do slot falhou: {error}"));
            }
            Msg::WirelessStatus(Ok(code)) => {
                self.pages.settings.wireless.status = Some(Ok(code));
                let label = royuan_codec::wireless::ConnectionStatus { code }
                    .label()
                    .unwrap_or("sem nome no fornecedor");
                self.note(
                    true,
                    format!("status 0x8F lido: byte de conexão {code} ({label})"),
                );
            }
            Msg::WirelessStatus(Err(error)) => {
                self.pages.settings.wireless.status = Some(Err(error.clone()));
                self.note(false, format!("status 0x8F falhou: {error}"));
            }
            Msg::WirelessSent(Ok((outcome, plan))) => {
                match &outcome.verdict {
                    Verdict::Landed => self.note(
                        true,
                        format!(
                            "tecla {}: leitura de volta confere, a função {} está no slot",
                            plan.slot,
                            plan.after_label()
                        ),
                    ),
                    Verdict::Mismatch(mismatch) => self.note(
                        false,
                        format!(
                            "tecla {}: a leitura de volta não confere — esperado {}, lido {}",
                            plan.slot,
                            frame::hex(&mismatch.expected),
                            frame::hex(&mismatch.got)
                        ),
                    ),
                    Verdict::Failed(error) => {
                        self.note(false, format!("tecla {}: {error}", plan.slot))
                    }
                    Verdict::Simulated => self.note(true, "dry-run: nada foi enviado"),
                    Verdict::Canceled => self.note(true, "cancelado; nada confirmado"),
                }
                self.pages.settings.wireless.last = Some((plan, outcome));
            }
            Msg::WirelessSent(Err(error)) => {
                self.note(false, format!("escrita do slot de conexão falhou: {error}"));
            }
            Msg::RecoilRead(Ok((gun, bullets))) => {
                match self.pages.recoil.apply_read(gun, bullets) {
                    Ok(()) => self.note(
                        true,
                        format!(
                            "{}: {} tiros lidos por 0x89 (máximo que a leitura devolve: 74)",
                            crate::recoil_page::gun_label(gun),
                            self.pages.recoil.draft.bullets().len()
                        ),
                    ),
                    Err(error) => self.note(false, format!("leitura do recuo recusada: {error}")),
                }
            }
            Msg::RecoilRead(Err(error)) => {
                self.pages.recoil.last_error = Some(error.clone());
                self.note(false, format!("leitura do recuo falhou: {error}"));
            }
            Msg::RecoilWritten(Ok((outcome, plan))) => {
                let gun = crate::recoil_page::gun_label(plan.gun);
                match &outcome.verdict {
                    Verdict::Landed => {
                        self.pages.recoil.source = Some(Source::Device);
                        self.pages.recoil.loaded_gun = Some(plan.gun);
                        self.pages.recoil.last_error = None;
                        self.note(
                            true,
                            format!(
                                "{gun}: {} página(s) e releitura conferem ({} tiros)",
                                plan.pages.len(),
                                plan.bullets.len()
                            ),
                        );
                    }
                    Verdict::Simulated => {
                        self.note(true, format!("{gun}: dry-run, nenhum frame foi enviado"));
                    }
                    Verdict::Mismatch(mismatch) => self.note(
                        false,
                        format!(
                            "{gun}: a releitura não confere — esperado {}, lido {}",
                            mismatch.expected, mismatch.got
                        ),
                    ),
                    Verdict::Failed(error) => {
                        self.note(false, format!("{gun}: {error}"));
                    }
                    Verdict::Canceled => {
                        self.note(false, format!("{gun}: envio interrompido; nada confirmado"));
                    }
                }
                self.pages.recoil.last = Some((plan, outcome));
            }
            Msg::RecoilWritten(Err(error)) => {
                self.pages.recoil.last_error = Some(error.clone());
                self.note(false, format!("escrita do recuo falhou: {error}"));
            }
            Msg::ScreenSent(Ok(outcome)) => {
                let (ok, text) = screen_note(&outcome);
                self.note(ok, text);
                self.pages.screen.screen_outcome = Some(outcome);
            }
            Msg::ScreenSent(Err(error)) => {
                self.note(false, format!("envio de tela falhou: {error}"));
            }
            Msg::ScreenLoaded(Ok((path, loaded))) => {
                self.pages.screen.screen_form.image.preview = Some(ScreenPreview {
                    path,
                    loaded,
                    texture: None,
                });
                self.pages.screen.screen_form.image.error = None;
                self.note(true, "imagem decodificada no worker; preview pronto");
            }
            Msg::ScreenLoaded(Err(error)) => {
                self.pages.screen.screen_form.image.error = Some(error.clone());
                self.note(false, error);
            }
            Msg::ScreenPlanned(Ok((plan, files))) => {
                self.pages.screen.screen_form.animation.files = files;
                let total = plan.total_pages;
                self.note(
                    true,
                    format!("animação planejada no worker: {total} página(s) de 64 B"),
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
                self.note(
                    true,
                    format!(
                        "backup gravado: {} ({} de {} regiões suportadas)",
                        summary.path.display(),
                        summary.supported,
                        summary.total()
                    ),
                );
                self.pages.backup.backup = Some(summary);
            }
            Msg::BackedUp(Err(error)) => self.note(false, format!("backup falhou: {error}")),
            Msg::Previewed(Ok(preview)) => {
                self.note(
                    true,
                    format!("plano de restauração lido de {}", preview.path.display()),
                );
                self.pages.backup.preview = Some(preview);
            }
            Msg::Previewed(Err(error)) => self.note(false, format!("backup ilegível: {error}")),
            Msg::Restored(Ok(report)) => {
                for (ok, text) in restore_notes(&report) {
                    self.note(ok, text);
                }
                if !report.is_complete() {
                    self.note(
                        false,
                        format!(
                            "restauração parcial: {} região(ões) não conferida(s) — veja a aba Backup",
                            report.unverifiable().len()
                        ),
                    );
                } else {
                    self.note(
                        true,
                        format!(
                            "restauração completa: {} região(ões) conferida(s){}",
                            report.verified(),
                            if report.skipped() > 0 {
                                format!(", {} pulada(s)", report.skipped())
                            } else {
                                String::new()
                            }
                        ),
                    );
                }
                self.pages.backup.restore_report = Some(report);
            }
            Msg::Restored(Err(error)) => self.note(false, format!("restauração falhou: {error}")),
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
                    self.pages
                        .calibration
                        .progress
                        .finish("worker terminou sem resposta");
                    self.note(
                        false,
                        format!("{}: worker terminou sem resposta", job.label),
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
        let ctx = crate::rawtest_page::RawTestContext {
            has_board: self.board().is_some(),
            demo: self.is_demo(),
            vendor: self.board().map(|board| board.vendor_id).unwrap_or(0),
            product: self.board().map(|board| board.product_id).unwrap_or(0),
            profile: self.profile,
            theme: self.theme,
        };
        let mut page = std::mem::take(&mut self.pages.keytest);
        page.ui(ui, &ctx);
        self.pages.keytest = page;
    }

    /// Hand the frame to the mouse raw test and take its state back.
    pub(crate) fn show_mousetest(&mut self, ui: &mut egui::Ui) {
        let ctx = crate::rawtest_page::RawTestContext {
            has_board: self.board().is_some(),
            demo: self.is_demo(),
            vendor: self.board().map(|board| board.vendor_id).unwrap_or(0),
            product: self.board().map(|board| board.product_id).unwrap_or(0),
            profile: self.profile,
            theme: self.theme,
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
