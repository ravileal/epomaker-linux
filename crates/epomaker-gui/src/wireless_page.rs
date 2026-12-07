//! O cartão de conexão (2.4G/Bluetooth) dentro das Ajustes.
//!
//! O fornecedor **não tem** comando de troca de canal: escolher link, parear e
//! trocar para 2.4G é uma **função de tecla** com tag `0x0E`
//! ([`royuan_codec::wireless::table`]), gravada por um slot write comum. Este
//! módulo monta esse slot write com os frames do codec (0x0A no gen2, 0x13 no
//! yc500), mostra o frame exato no diálogo de confirmação de sempre e relê o
//! slot para comparar. Nada aqui inventa um opcode: `SET_CONNECTION_CHANNEL` e
//! `SET_24G_TRUE_8K` continuam recusados com a mensagem medida do codec.
//!
//! A leitura de estado é o `0x8F` GET_DEVICE_INFO: o byte de conexão
//! ([`royuan_codec::wireless::ConnectionStatus`]) é mostrado **cru**, porque o
//! fornecedor o lê e nunca o interpreta.

#[allow(unused_imports)]
use rust_i18n::t;

use crate::prelude::*;
use royuan_codec::keymap::{self, LayerKind, SLOTS_PER_LAYER};
use royuan_codec::wireless::{self, ConnectionFunction};

/// Uma linha da tabela `0x0E` escolhida no seletor, mais o 8K (que não existe).
pub(crate) fn choices() -> Vec<ConnectionFunction> {
    wireless::table()
        .into_iter()
        .map(|(function, _)| function)
        .collect()
}

/// Bytes do slot para a função escolhida, ou a recusa do codec (canal 6, por
/// exemplo) antes de qualquer frame existir.
pub(crate) fn slot_bytes(function: ConnectionFunction) -> Result<[u8; 4], String> {
    function.encode().map_err(|error| error.to_string())
}

/// `SET_CONNECTION_CHANNEL` não existe no gen2/yc500: a recusa é a do codec,
/// depois de validar o canal (a mensagem cita a tabela `0x0E`).
pub(crate) fn channel_switch_refusal(family: royuan_codec::Family, channel: u8) -> String {
    match wireless::encode_channel_switch(family, channel) {
        Ok(_) => t!("wireless.error.channel_switch_built").into_owned(),
        Err(error) => error.to_string(),
    }
}

/// `SET_24G_TRUE_8K` é do mouse CH585: teclado gen2/yc500 recebe a recusa
/// medida do codec, sem opcode nenhum.
pub(crate) fn true_8k_refusal(family: royuan_codec::Family) -> String {
    match wireless::encode_true_8k(family, true) {
        Ok(_) => t!("wireless.error.true_8k_built").into_owned(),
        Err(error) => error.to_string(),
    }
}

/// O frame de slot write da família, com os quatro bytes `0x0E` no payload.
pub(crate) fn slot_frame(
    family: royuan_codec::Family,
    profile: u8,
    slot: u8,
    value: [u8; 4],
) -> Result<[u8; epomaker_hid::REPORT_LEN], String> {
    if slot as usize >= SLOTS_PER_LAYER {
        return Err(t!(
            "wireless.error.slot_out_of_layer",
            slot = slot,
            max = SLOTS_PER_LAYER - 1
        )
        .into_owned());
    }
    let report = match family {
        royuan_codec::Family::Gen2 => {
            keymap::encode_single_slot_gen2(profile, slot, Os::Win, true, KeySlot::Raw(value))
        }
        royuan_codec::Family::Yc500 => {
            keymap::encode_single_slot_yc500(LayerKind::Base, profile, slot, KeySlot::Raw(value))
        }
    };
    report.map_err(|error| error.to_string())
}

/// `GET_KEYMATRIX` page request of the family: `0x8A` gen2, `0x89` yc500.
pub(crate) fn page_frame(
    family: royuan_codec::Family,
    profile: u8,
    page: u8,
) -> Result<[u8; epomaker_hid::REPORT_LEN], String> {
    royuan_codec::read::build(
        family.keymap_get(),
        &[profile, 0xFF, page, 0, 0, 0],
        royuan_codec::read::Framing::Classic,
    )
    .map_err(|error| error.to_string())
}

/// One prepared link/pair write: a single keymap slot.
#[derive(Clone, Debug)]
pub struct WirelessPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: royuan_codec::Family,
    pub function: ConnectionFunction,
    pub profile: u8,
    pub slot: u8,
    /// Slot as read from the board before the edit.
    pub before: [u8; 4],
    /// The four `0x0E` bytes.
    pub after: [u8; 4],
    /// The exact 64-byte slot-write frame.
    pub frame: [u8; epomaker_hid::REPORT_LEN],
    pub dry_run: bool,
}

impl WirelessPlan {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        family: royuan_codec::Family,
        function: ConnectionFunction,
        profile: u8,
        slot: u8,
        before: [u8; 4],
        dry_run: bool,
    ) -> Result<WirelessPlan, String> {
        if profile > 7 {
            return Err(
                t!("wireless.error.profile_out_of_range", profile = profile).into_owned(),
            );
        }
        let after = slot_bytes(function)?;
        let frame = slot_frame(family, profile, slot, after)?;
        Ok(WirelessPlan {
            vendor_id,
            product_id,
            model: model.into(),
            family,
            function,
            profile,
            slot,
            before,
            after,
            frame,
            dry_run,
        })
    }

    pub fn function_label(&self) -> String {
        self.function.label()
    }

    pub fn before_label(&self) -> String {
        match ConnectionFunction::decode(self.before) {
            Some(function) => function.label(),
            None => t!(
                "wireless.plan.other_function",
                hex = frame::hex(&self.before)
            )
            .into_owned(),
        }
    }

    pub fn after_label(&self) -> String {
        self.function.label()
    }

    pub fn frame_hex(&self) -> String {
        frame::hex(&self.frame)
    }

    pub fn frame_head_hex(&self) -> String {
        frame::hex(&self.frame[..12])
    }

    pub fn is_noop(&self) -> bool {
        self.before == self.after
    }

    /// The confirmation token; [`execute`] accepts only this.
    pub fn confirm(self) -> Confirmed<WirelessPlan> {
        Confirmed::new(self, ConfirmView::default())
    }
}

/// Proof the operator answered the dialog.
pub type ConfirmedWireless = Confirmed<WirelessPlan>;

impl<'io> writeflow::WriteFlow<dyn frame::SlotIo + 'io> for WirelessPlan {
    type Before = [u8; 4];
    type ReadBack = [u8; 4];
    type Mismatch = writeflow::SlotMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, _io: &mut (dyn frame::SlotIo + 'io)) -> Result<[u8; 4], String> {
        Ok(self.before)
    }

    fn send_all(&self, io: &mut (dyn frame::SlotIo + 'io)) -> Result<usize, (usize, String)> {
        io.send(&self.frame).map(|_| 1).map_err(|error| (0, error))
    }

    fn reread(&self, io: &mut (dyn frame::SlotIo + 'io)) -> Result<[u8; 4], String> {
        io.read_back(self.profile, self.slot)
    }

    fn compare(&self, got: &[u8; 4]) -> Verdict<writeflow::SlotMismatch> {
        if *got == self.after {
            Verdict::Landed
        } else {
            Verdict::Mismatch(writeflow::SlotMismatch {
                expected: self.after,
                got: *got,
            })
        }
    }

    fn simulated(&self) -> (Option<[u8; 4]>, Option<[u8; 4]>) {
        (Some(self.before), None)
    }
}

/// One write: the plan already carries the before, one frame, one slot read.
pub fn execute(io: &mut dyn frame::SlotIo, accepted: &ConfirmedWireless) -> frame::Outcome {
    let flow = writeflow::run(accepted.plan(), io);
    frame::Outcome {
        verdict: flow.verdict,
        sent: flow.sent,
        read_back: flow.read_back,
    }
}

/// The panel's own state; it lives beside the settings view.
pub(crate) struct WirelessPanel {
    /// Index into [`choices`].
    pub(crate) choice: usize,
    pub(crate) profile: u8,
    pub(crate) slot: u8,
    /// `(profile, slot, bytes)` of the last slot read; the plan needs it.
    pub(crate) before: Option<(u8, u8, [u8; 4])>,
    /// Last `0x8F` answer: the connection byte, raw.
    pub(crate) status: Option<Result<u8, String>>,
    pub(crate) last: Option<(WirelessPlan, frame::Outcome)>,
}

impl Default for WirelessPanel {
    fn default() -> Self {
        Self {
            choice: 0,
            profile: 0,
            slot: 0,
            before: None,
            status: None,
            last: None,
        }
    }
}

impl WirelessPanel {
    pub(crate) fn function(&self) -> ConnectionFunction {
        choices()
            .get(self.choice)
            .copied()
            .unwrap_or(ConnectionFunction::Link(wireless::Link::Wireless24G))
    }

    /// The bytes the operator is about to write, validated before any frame.
    pub(crate) fn bytes(&self) -> Result<[u8; 4], String> {
        slot_bytes(self.function())
    }

    /// The slot read must be the one on screen; otherwise there is no honest
    /// "before" for the dialog.
    pub(crate) fn before_for(&self, profile: u8, slot: u8) -> Option<[u8; 4]> {
        self.before
            .filter(|(p, s, _)| *p == profile && *s == slot)
            .map(|(_, _, bytes)| bytes)
    }
}

/// How bad the pairing picture looks. Deliberately a UI tone, not a device
/// error code: the board's `0x8F` byte has no vendor meaning to copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTone {
    /// The slot read shows this key is not the pairing key: the receiver has
    /// nothing to detect.
    Missing,
    /// The pairing bytes are in the slot; the byte is still unproven.
    InSlot,
    /// No slot read: nothing can be said yet.
    Unverified,
}

/// The card's own words about pairing, built only from what was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingNote {
    pub headline: String,
    pub detail: String,
    pub tone: LinkTone,
}

fn status_text(status: Option<&Result<u8, String>>) -> String {
    match status {
        Some(Ok(code)) => {
            t!("wireless.status.byte_line", code = code).into_owned()
        }
        Some(Err(error)) => t!("wireless.status.error_line", error = error).into_owned(),
        None => t!("wireless.status.unread_line").into_owned(),
    }
}

/// What this panel can honestly say about a pairing key.
///
/// The `0x8F` byte is read by the vendor and never interpreted, so it is never
/// turned into "paired"/"not paired". What *is* checkable is the slot: a key
/// that does not carry `0x0E 0x01 <target> 0` cannot start a pairing, which is
/// exactly the case that reads as "the receiver never saw the paired device".
/// `None` for a link function — this note is about pairing only.
pub fn pairing_note(
    function: ConnectionFunction,
    read: Option<[u8; 4]>,
    status: Option<&Result<u8, String>>,
) -> Option<PairingNote> {
    let ConnectionFunction::Pair(pairing) = function else {
        return None;
    };
    let wanted = ConnectionFunction::Pair(pairing).encode().ok()?;
    let (headline, what) = match pairing {
        wireless::Pairing::Wireless24G => (
            t!("wireless.pairing.24g_headline").into_owned(),
            t!("wireless.pairing.24g_what").into_owned(),
        ),
        wireless::Pairing::Bluetooth => (
            t!("wireless.pairing.bt_headline").into_owned(),
            t!("wireless.pairing.bt_what").into_owned(),
        ),
    };
    let read = match read {
        None => {
            return Some(PairingNote {
                headline: t!("wireless.pairing.unverified_headline").into_owned(),
                detail: t!(
                    "wireless.pairing.unverified_detail",
                    what = what,
                    status = status_text(status)
                )
                .into_owned(),
                tone: LinkTone::Unverified,
            })
        }
        Some(bytes) => bytes,
    };
    let held = ConnectionFunction::decode(read);
    let holds_wanted = held == Some(ConnectionFunction::Pair(pairing));
    if holds_wanted {
        return Some(PairingNote {
            headline: t!("wireless.pairing.in_slot_headline").into_owned(),
            detail: t!(
                "wireless.pairing.in_slot_detail",
                bytes = frame::hex(&wanted),
                what = what,
                status = status_text(status)
            )
            .into_owned(),
            tone: LinkTone::InSlot,
        });
    }
    let held_text = match held {
        Some(function) => t!(
            "wireless.pairing.held_as",
            label = function.label(),
            hex = frame::hex(&read)
        )
        .into_owned(),
        None => t!(
            "wireless.pairing.held_other",
            hex = frame::hex(&read)
        )
        .into_owned(),
    };
    Some(PairingNote {
        headline,
        detail: t!(
            "wireless.pairing.missing_detail",
            held = held_text,
            what = what,
            bytes = frame::hex(&wanted),
            status = status_text(status)
        )
        .into_owned(),
        tone: LinkTone::Missing,
    })
}

/// The dialog rows for one link change.
pub(crate) fn confirm_view(plan: &WirelessPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        t!("wireless.confirm.send_one_slot").into_owned()
    };
    ConfirmView::new(
        t!("wireless.confirm.title", model = plan.model.clone()).into_owned(),
        primary,
    )
    .row(
        t!("app.row_board").into_owned(),
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row(
        t!("light.row.family").into_owned(),
        plan.family.name().to_string(),
    )
    .row(
        t!("wireless.confirm.function_label").into_owned(),
        plan.function_label(),
    )
    .row("bytes 0x0E", frame::hex(&plan.after))
    .row(
        "slot",
        t!(
            "wireless.confirm.slot_line",
            profile = plan.profile + 1,
            slot = plan.slot
        )
        .into_owned(),
    )
    .row(t!("confirm.before").into_owned(), plan.before_label())
    .row(t!("confirm.after").into_owned(), plan.after_label())
    .frame_caption(t!("wireless.confirm.frame_caption").into_owned())
    .frame(plan.frame_hex())
    .hint(t!("wireless.confirm.hint").into_owned())
    .warning(t!("wireless.confirm.warning").into_owned())
    .dry_run(plan.dry_run)
    .dry_run_note(t!("wireless.confirm.dry_run_note").into_owned())
}

impl GuiApp {
    /// Read one keymap slot so the panel has a real "before".
    pub(crate) fn wireless_read_slot(
        &mut self,
        board: &BoardInfo,
        family: royuan_codec::Family,
        profile: u8,
        slot: u8,
    ) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        if self.is_demo() {
            self.note(false, t!("wireless.read.demo_note").into_owned());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_keymap_slot(vid, pid, family, profile, slot)
                .map(|bytes| (profile, slot, bytes));
            let _ = tx.send(Msg::WirelessSlot(result));
        });
        if let Err(error) = self
            .start(t!("wireless.read.slot_status", slot = slot).into_owned(), rx)
        {
            self.note(false, error);
        }
    }

    /// `0x8F` GET_DEVICE_INFO: the connection byte, raw.
    pub(crate) fn wireless_read_status(&mut self, board: &BoardInfo) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        if self.is_demo() {
            self.note(false, t!("wireless.status.demo_note").into_owned());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::WirelessStatus(session::read_wireless_status(vid, pid)));
        });
        if let Err(error) =
            self.start(t!("wireless.status.read_status").into_owned(), rx)
        {
            self.note(false, error);
        }
    }

    /// Build the slot plan and open the one dialog.
    pub(crate) fn wireless_open_confirm(
        &mut self,
        board: &BoardInfo,
        family: royuan_codec::Family,
    ) {
        let panel = &self.pages.settings.wireless;
        let (profile, slot) = (panel.profile, panel.slot);
        let Some(before) = panel.before_for(profile, slot) else {
            self.note(false, t!("wireless.plan.read_before_note").into_owned());
            return;
        };
        let function = panel.function();
        let dry_run = self.dry_run || self.is_demo();
        match WirelessPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            family,
            function,
            profile,
            slot,
            before,
            dry_run,
        ) {
            Ok(plan) => {
                if plan.is_noop() {
                    self.note(
                        true,
                        t!(
                            "wireless.plan.noop_note",
                            slot = plan.slot,
                            label = plan.after_label()
                        )
                        .into_owned(),
                    );
                    return;
                }
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Wireless(plan.clone()),
                    confirm_view(&plan),
                ));
            }
            Err(error) => self.note(
                false,
                t!("wireless.plan.cannot_write", error = error).into_owned(),
            ),
        }
    }

    pub(crate) fn wireless_execute(&mut self, plan: WirelessPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Wireless,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Wireless, &refusal);
            return;
        }
        let accepted = plan.clone().confirm();
        if plan.dry_run {
            let outcome = execute(&mut writeflow::NullIo, &accepted);
            let slot = plan.slot;
            let after = plan.after_label();
            self.pages.settings.wireless.last = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Wireless,
                0,
                t!(
                    "wireless.plan.simulated_notice",
                    slot = slot,
                    label = after
                )
                .into_owned(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_wireless(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::WirelessSent(result));
        });
        if let Err(error) =
            self.start(t!("wireless.plan.sending_status").into_owned(), rx)
        {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Wireless,
                error,
            ));
        }
    }

    /// The card inside the Settings tab. Drawn even with the advanced switch
    /// off — the reads are GETs and the write buttons say why they are locked.
    pub(crate) fn wireless_card(
        &mut self,
        ui: &mut egui::Ui,
        board: &BoardInfo,
        family: royuan_codec::Family,
    ) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let mut panel = std::mem::take(&mut self.pages.settings.wireless);
        let mut want_read_slot = false;
        let mut want_status = false;
        let mut want_plan = false;
        let subtitle_debug = if crate::debug::enabled() {
            Some(t!("wireless.card.subtitle_debug").into_owned())
        } else {
            None
        };

        widgets::card(
            ui,
            &theme,
            &t!("wireless.card.title").into_owned(),
            subtitle_debug.as_deref(),
            |ui| {
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(t!("wireless.card.debug_intro").into_owned())
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                }
                ui.label(
                    RichText::new(
                        t!(
                            "wireless.card.init_failure_line",
                            action = crate::discovery::init_failure_action()
                        )
                        .into_owned(),
                    )
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t!("wireless.confirm.function_label").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    let current = panel.function().label();
                    egui::ComboBox::from_id_salt("wireless-funcao")
                        .selected_text(RichText::new(current).small())
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            for (index, function) in choices().iter().enumerate() {
                                let bytes = if crate::debug::enabled() {
                                    function
                                        .encode()
                                        .map(|bytes| format!("  ·  {}", frame::hex(&bytes)))
                                        .unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                ui.selectable_value(
                                    &mut panel.choice,
                                    index,
                                    format!("{}{bytes}", function.label()),
                                );
                            }
                        });
                    ui.label(
                        RichText::new(t!("magnetic.confirm.row_profile").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    let mut shown = i32::from(panel.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=8)
                                .speed(1)
                                .prefix(t!("mouse.profile_prefix").into_owned()),
                        )
                        .changed()
                    {
                        panel.profile = (shown - 1).clamp(0, 7) as u8;
                    }
                    ui.label(
                        RichText::new(t!("magnetic.table.key").into_owned())
                            .small()
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut panel.slot)
                            .range(0..=(royuan_codec::keymap::SLOTS_PER_LAYER - 1) as u8)
                            .speed(1),
                    );
                });
                // The wire preview (payload bytes, read-back and the codec's
                // refusal) is diagnostic: it is drawn only with the gate on.
                if debug {
                    ui.horizontal_wrapped(|ui| {
                        match panel.bytes() {
                            Ok(bytes) => ui.label(
                                RichText::new(
                                    t!(
                                        "wireless.card.bytes_line",
                                        hex = frame::hex(&bytes)
                                    )
                                    .into_owned(),
                                )
                                    .monospace()
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            ),
                            Err(error) => ui.label(
                                RichText::new(
                                    t!(
                                        "wireless.card.refused_line",
                                        error = error
                                    )
                                    .into_owned(),
                                )
                                    .size(theme.type_scale.micro)
                                    .color(p.danger),
                            ),
                        };
                        let before_text = match panel.before_for(panel.profile, panel.slot) {
                            Some(bytes) => t!(
                                "wireless.card.before_bytes",
                                hex = frame::hex(&bytes)
                            )
                            .into_owned(),
                            None => t!("wireless.card.before_unread").into_owned(),
                        };
                        ui.label(
                            RichText::new(before_text)
                                .monospace()
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    });
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let can_read = !self.is_demo() && self.job.is_none();
                    if ui
                        .add_enabled(
                            can_read,
                            egui::Button::new(t!("wireless.card.read_slot_button").into_owned()),
                        )
                        .on_disabled_hover_text(if self.is_demo() {
                            t!("wireless.card.demo_disabled_hover").into_owned()
                        } else {
                            t!("magnetic.gate.busy").into_owned()
                        })
                        .clicked()
                    {
                        want_read_slot = true;
                    }
                    let can_status = !self.is_demo() && self.job.is_none();
                    if ui
                        .add_enabled(
                            can_status,
                            egui::Button::new(if debug {
                                t!("wireless.card.read_status_debug").into_owned()
                            } else {
                                t!("wireless.card.read_status_clean").into_owned()
                            }),
                        )
                        .on_disabled_hover_text(if self.is_demo() {
                            t!("wireless.card.demo_disabled_hover").into_owned()
                        } else {
                            t!("magnetic.gate.busy").into_owned()
                        })
                        .clicked()
                    {
                        want_status = true;
                    }
                    let ready = self.advanced && self.job.is_none();
                    let label = if self.dry_run || self.is_demo() {
                        t!("wireless.card.prepare_simulate").into_owned()
                    } else {
                        t!("wireless.card.prepare_write").into_owned()
                    };
                    if ui
                        .add_enabled(ready, egui::Button::new(label))
                        .on_disabled_hover_text(if debug {
                            t!("wireless.card.prepare_disabled_debug").into_owned()
                        } else {
                            t!("wireless.card.prepare_disabled_clean").into_owned()
                        })
                        .clicked()
                    {
                        want_plan = true;
                    }
                });
                ui.add_space(4.0);
                match &panel.status {
                    Some(Ok(code)) => {
                        let status = wireless::ConnectionStatus { code: *code };
                        let name = status
                            .label()
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                t!("wireless.card.byte_unnamed").into_owned()
                            });
                        ui.label(
                            RichText::new(if debug {
                                t!(
                                    "wireless.card.device_status_line",
                                    code = status.mode_code(),
                                    name = name
                                )
                                .into_owned()
                            } else {
                                t!(
                                    "wireless.card.current_connection_line",
                                    name = name
                                )
                                .into_owned()
                            })
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                    Some(Err(error)) => {
                        ui.label(
                            RichText::new(if debug {
                                t!("wireless.status.error_line", error = error)
                                    .into_owned()
                            } else {
                                t!("wireless.card.status_failed_clean").into_owned()
                            })
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(t!("wireless.card.status_unread").into_owned())
                                .size(theme.type_scale.micro)
                                .color(p.text_faint),
                        );
                    }
                }
                if let Some(note) = pairing_note(
                    panel.function(),
                    panel.before_for(panel.profile, panel.slot),
                    panel.status.as_ref(),
                ) {
                    ui.add_space(4.0);
                    let colour = match note.tone {
                        LinkTone::Missing => p.warn,
                        LinkTone::InSlot => p.text_muted,
                        LinkTone::Unverified => p.text_faint,
                    };
                    ui.label(
                        RichText::new(&note.headline)
                            .size(theme.type_scale.small)
                            .color(colour)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(&note.detail)
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                }
                ui.add_space(4.0);
                // 8K: control present, refusal from the codec in the tooltip.
                ui.horizontal_wrapped(|ui| {
                    let mut off = false;
                    ui.add_enabled(
                        false,
                        egui::Checkbox::new(
                            &mut off,
                            t!("wireless.card.true_8k_label").into_owned(),
                        ),
                    )
                        .on_disabled_hover_text(true_8k_refusal(family));
                    widgets::pill(
                        ui,
                        &theme,
                        &t!("about.device.absent").into_owned(),
                        PillTone::Muted,
                    );
                });
                ui.label(
                    RichText::new(if debug {
                        true_8k_refusal(family)
                    } else {
                        t!("wireless.card.true_8k_clean_note").into_owned()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.warn),
                );
                ui.label(
                    RichText::new(if debug {
                        channel_switch_refusal(family, 1)
                    } else {
                        t!("wireless.card.channel_clean_note").into_owned()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );

                if let Some((plan, outcome)) = &panel.last {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.label(
                        RichText::new(
                            t!(
                                "wireless.card.last_change_line",
                                label = plan.after_label(),
                                slot = plan.slot
                            )
                            .into_owned(),
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                    let (colour, text) = match &outcome.verdict {
                        Verdict::Simulated => (
                            p.accent_text,
                            t!("wireless.card.verdict_simulated").into_owned(),
                        ),
                        Verdict::Landed => (
                            p.ok,
                            t!("wireless.card.verdict_landed").into_owned(),
                        ),
                        Verdict::Mismatch(mismatch) => (
                            p.danger,
                            t!(
                                "wireless.card.verdict_mismatch",
                                expected = frame::hex(&mismatch.expected),
                                got = frame::hex(&mismatch.got)
                            )
                            .into_owned(),
                        ),
                        Verdict::Canceled => (
                            p.warn,
                            t!("wireless.card.verdict_canceled").into_owned(),
                        ),
                        Verdict::Failed(error) => (
                            p.danger,
                            t!("common.failed", error = error).into_owned(),
                        ),
                    };
                    ui.label(
                        RichText::new(text)
                            .size(theme.type_scale.micro)
                            .color(colour),
                    );
                }
            },
        );

        self.pages.settings.wireless = panel;
        if want_read_slot {
            let panel = &self.pages.settings.wireless;
            self.wireless_read_slot(board, family, panel.profile, panel.slot);
        }
        if want_status {
            self.wireless_read_status(board);
        }
        if want_plan {
            self.wireless_open_confirm(board, family);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockIo {
        sent: Vec<[u8; epomaker_hid::REPORT_LEN]>,
        answer: [u8; 4],
        reads: usize,
    }

    impl MockIo {
        fn new(answer: [u8; 4]) -> Self {
            Self {
                sent: Vec::new(),
                answer,
                reads: 0,
            }
        }
    }

    impl frame::SlotIo for MockIo {
        fn send(&mut self, frame: &[u8; epomaker_hid::REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            Ok(())
        }

        fn read_back(&mut self, _profile: u8, _slot: u8) -> Result<[u8; 4], String> {
            self.reads += 1;
            Ok(self.answer)
        }
    }

    fn plan(
        family: royuan_codec::Family,
        function: ConnectionFunction,
        dry_run: bool,
    ) -> WirelessPlan {
        WirelessPlan::prepare(
            0x3151,
            0x5030,
            "HE65 V2",
            family,
            function,
            2,
            9,
            [0x00, 0x04, 0x00, 0x00],
            dry_run,
        )
        .expect("plano válido")
    }

    #[test]
    fn the_choices_are_the_ten_rows_of_the_codec_table() {
        let choices = choices();
        assert_eq!(choices.len(), 10, "a tabela 0x0E tem dez linhas");
        assert!(choices.contains(&ConnectionFunction::Link(wireless::Link::Cycle)));
        assert!(choices.contains(&ConnectionFunction::Pair(wireless::Pairing::Bluetooth)));
        for function in choices {
            assert_eq!(function.encode().expect("linha válida")[0], 0x0E);
        }
    }

    #[test]
    fn a_channel_outside_one_to_five_is_refused_before_any_frame() {
        let error = slot_bytes(ConnectionFunction::Link(wireless::Link::Bluetooth {
            channel: 6,
        }))
        .expect_err("canal 6 não existe");
        assert!(error.contains("1..=5"), "{error}");
        assert_eq!(
            slot_bytes(ConnectionFunction::Link(wireless::Link::Bluetooth {
                channel: 5
            }))
            .expect("canal 5"),
            [0x0E, 0, 4, 0]
        );
    }

    #[test]
    fn the_gen2_plan_is_the_codec_slot_write_with_the_0e_bytes() {
        let plan = plan(
            royuan_codec::Family::Gen2,
            ConnectionFunction::Link(wireless::Link::Wireless24G),
            false,
        );
        assert_eq!(plan.frame[0], 0x0A, "gen2 SET_KEYMATRIX");
        assert_eq!(plan.frame[1], 2, "perfil");
        assert_eq!(plan.frame[2], 9, "tecla");
        assert_eq!(plan.frame[5], 1, "commit");
        assert_eq!(&plan.frame[8..12], &[0x0E, 0x00, 0x05, 0x00]);
        assert_eq!(plan.after_label(), "2.4g");
    }

    #[test]
    fn the_yc500_plan_uses_0x13_and_the_pairing_mode() {
        let plan = plan(
            royuan_codec::Family::Yc500,
            ConnectionFunction::Pair(wireless::Pairing::Bluetooth),
            false,
        );
        assert_eq!(plan.frame[0], 0x13, "yc500 slot write da camada base");
        assert_eq!(&plan.frame[8..12], &[0x0E, 0x01, 0x01, 0x00]);
    }

    #[test]
    fn the_8k_control_never_builds_a_frame() {
        let message = true_8k_refusal(royuan_codec::Family::Gen2);
        assert!(message.contains("CH585"), "{message}");
        assert!(message.contains("8K"), "{message}");
        let yc = true_8k_refusal(royuan_codec::Family::Yc500);
        assert!(yc.contains("CH585"), "{yc}");
    }

    #[test]
    fn the_channel_switch_refusal_quotes_the_vendor_table() {
        let message = channel_switch_refusal(royuan_codec::Family::Gen2, 3);
        assert!(message.contains("0x0E"), "{message}");
        assert!(message.contains("SET_CONNECTION_CHANNEL"), "{message}");
    }

    #[test]
    fn a_dry_run_sends_nothing() {
        let plan = plan(
            royuan_codec::Family::Gen2,
            ConnectionFunction::Link(wireless::Link::Bluetooth { channel: 3 }),
            true,
        );
        let accepted = plan.confirm();
        let mut io = MockIo::new([0x0E, 0, 2, 0]);
        let outcome = execute(&mut io, &accepted);
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(outcome.sent, 0);
        assert!(io.sent.is_empty());
        assert_eq!(io.reads, 0);
    }

    #[test]
    fn a_read_back_with_other_bytes_is_a_mismatch_not_a_success() {
        let plan = plan(
            royuan_codec::Family::Gen2,
            ConnectionFunction::Link(wireless::Link::Wired),
            false,
        );
        let accepted = plan.confirm();
        let mut io = MockIo::new([0x00, 0x04, 0x00, 0x00]);
        let outcome = execute(&mut io, &accepted);
        assert_eq!(io.sent.len(), 1);
        assert!(
            matches!(outcome.verdict, Verdict::Mismatch(_)),
            "{:?}",
            outcome.verdict
        );
    }

    #[test]
    fn a_matching_read_back_lands() {
        let plan = plan(
            royuan_codec::Family::Gen2,
            ConnectionFunction::Link(wireless::Link::Cycle),
            false,
        );
        let accepted = plan.confirm();
        let mut io = MockIo::new([0x0E, 0x00, 0xFF, 0x00]);
        let outcome = execute(&mut io, &accepted);
        assert_eq!(outcome.verdict, Verdict::Landed);
        assert_eq!(outcome.sent, 1);
    }

    #[test]
    fn the_status_byte_is_exposed_raw_without_a_vendor_name() {
        let mut reply = [0u8; epomaker_hid::REPORT_LEN];
        reply[0] = 0x8F;
        reply[5] = 0x07;
        let status = wireless::decode_status(&reply).expect("0x8F decodifica");
        assert_eq!(status.mode_code(), 7);
        assert_eq!(status.label(), None, "o fornecedor não nomeia o byte");
    }

    #[test]
    fn the_page_frame_follows_the_family_keymap_get() {
        assert_eq!(
            page_frame(royuan_codec::Family::Gen2, 0, 1).expect("página")[0],
            0x8A
        );
        assert_eq!(
            page_frame(royuan_codec::Family::Yc500, 0, 1).expect("página")[0],
            0x89
        );
    }

    #[test]
    fn a_slot_without_the_pairing_bytes_says_the_receiver_did_not_see_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        // 2.4G pairing chosen, slot holds an ordinary key.
        let note = pairing_note(
            ConnectionFunction::Pair(wireless::Pairing::Wireless24G),
            Some([0x04, 0x00, 0x00, 0x00]),
            Some(&Ok(0x07)),
        )
        .expect("pairing tem nota");
        assert_eq!(note.tone, LinkTone::Missing);
        assert_eq!(note.headline, "o receptor 2.4G não detectou o pareado");
        assert!(note.detail.contains("não é função 0x0E"));
        assert!(note.detail.contains("byte de conexão 7"));

        // BT pairing chosen, slot holds the 2.4G pairing bytes: still wrong key.
        let note = pairing_note(
            ConnectionFunction::Pair(wireless::Pairing::Bluetooth),
            Some([0x0E, 0x01, 0x00, 0x00]),
            None,
        )
        .expect("pairing tem nota");
        assert_eq!(note.tone, LinkTone::Missing);
        assert_eq!(note.headline, "Bluetooth não detectado");
        assert!(note.detail.contains("pair 2.4g"));
        assert!(note.detail.contains("0e 01 01 00"));
    }

    #[test]
    fn the_pairing_bytes_in_the_slot_do_not_get_a_fabricated_status() {
        let note = pairing_note(
            ConnectionFunction::Pair(wireless::Pairing::Bluetooth),
            Some([0x0E, 0x01, 0x01, 0x00]),
            Some(&Ok(0x8F)),
        )
        .expect("pairing tem nota");
        assert_eq!(note.tone, LinkTone::InSlot);
        assert!(note.headline.contains("pareamento gravado"));
        assert!(note.detail.contains("não nomeia nenhum valor"));
        assert!(!note.detail.contains("pareado com sucesso"));
    }

    #[test]
    fn without_a_slot_read_the_note_admits_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let note = pairing_note(
            ConnectionFunction::Pair(wireless::Pairing::Wireless24G),
            None,
            Some(&Err("timeout".to_string())),
        )
        .expect("pairing tem nota");
        assert_eq!(note.tone, LinkTone::Unverified);
        assert!(note.headline.contains("leia o slot"));
        assert!(note.detail.contains("timeout"));
    }

    #[test]
    fn a_link_function_has_no_pairing_note() {
        assert!(pairing_note(
            ConnectionFunction::Link(wireless::Link::Wireless24G),
            Some([0x0E, 0x00, 0x05, 0x00]),
            None,
        )
        .is_none());
    }
}
