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
        Ok(_) => "o codec montou um frame de troca de canal (não deveria existir)".to_string(),
        Err(error) => error.to_string(),
    }
}

/// `SET_24G_TRUE_8K` é do mouse CH585: teclado gen2/yc500 recebe a recusa
/// medida do codec, sem opcode nenhum.
pub(crate) fn true_8k_refusal(family: royuan_codec::Family) -> String {
    match wireless::encode_true_8k(family, true) {
        Ok(_) => "o codec montou um frame de 8K (não deveria existir)".to_string(),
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
        return Err(format!(
            "tecla {slot} fora da camada (0..={}); nada a escrever",
            SLOTS_PER_LAYER - 1
        ));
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
            return Err(format!("perfil {profile}: o fio endereça 0..=7"));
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
            None => format!("outra função ({})", frame::hex(&self.before)),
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
        Some(Ok(code)) => format!("0x8F devolveu o byte de conexão {code}, cru"),
        Some(Err(error)) => format!("0x8F não respondeu: {error}"),
        None => "0x8F ainda não foi lido nesta sessão".to_string(),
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
            "o receptor 2.4G não detectou o pareado",
            "o pareamento do receptor 2.4G",
        ),
        wireless::Pairing::Bluetooth => ("Bluetooth não detectado", "o pareamento Bluetooth"),
    };
    let read = match read {
        None => {
            return Some(PairingNote {
                headline: "pareado não verificado: leia o slot desta tecla".to_string(),
                detail: format!(
                    "sem os quatro bytes gravados não há como dizer se esta tecla dispara {what}; \
                     {} — o byte sozinho não é prova de nada.",
                    status_text(status)
                ),
                tone: LinkTone::Unverified,
            })
        }
        Some(bytes) => bytes,
    };
    let held = ConnectionFunction::decode(read);
    let holds_wanted = held == Some(ConnectionFunction::Pair(pairing));
    if holds_wanted {
        return Some(PairingNote {
            headline: "pareamento gravado nesta tecla".to_string(),
            detail: format!(
                "os bytes {} são {what}; {} e o fornecedor não nomeia nenhum valor, então esta \
                 GUI não afirma que o pareado foi detectado — pressione a tecla e observe o LED \
                 do receptor.",
                frame::hex(&wanted),
                status_text(status)
            ),
            tone: LinkTone::InSlot,
        });
    }
    let held_text = match held {
        Some(function) => format!(
            "está gravada como {} ({})",
            function.label(),
            frame::hex(&read)
        ),
        None => format!("guarda {}, que não é função 0x0E", frame::hex(&read)),
    };
    Some(PairingNote {
        headline: headline.to_string(),
        detail: format!(
            "esta tecla {held_text}, não como {what} ({}); enquanto o slot não tiver esses \
             bytes, a tecla não inicia o pareamento e o receptor não tem o que detectar. {}.",
            frame::hex(&wanted),
            status_text(status)
        ),
        tone: LinkTone::Missing,
    })
}

/// The dialog rows for one link change.
pub(crate) fn confirm_view(plan: &WirelessPlan) -> ConfirmView {
    let primary = if plan.dry_run {
        confirm_send_label(true).to_string()
    } else {
        "Enviar 1 slot".to_string()
    };
    ConfirmView::new(format!("{} — conexão (tag 0x0E)", plan.model), primary)
        .row(
            "placa",
            format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
        )
        .row("família", plan.family.name().to_string())
        .row("função", plan.function_label())
        .row("bytes 0x0E", frame::hex(&plan.after))
        .row(
            "slot",
            format!("perfil {} · tecla {}", plan.profile + 1, plan.slot),
        )
        .row("antes", plan.before_label())
        .row("depois", plan.after_label())
        .frame_caption("frame exato (um slot, 64 bytes):".to_string())
        .frame(plan.frame_hex())
        .hint(
            "10 ms antes · 100 ms depois · releitura da página pela GET_KEYMATRIX da família \
         para comparar os quatro bytes"
                .to_string(),
        )
        .warning(
            "Não verificado em hardware: os bytes 0x0E vêm da tabela do fornecedor, não de uma \
         captura; a tecla só troca o link se o firmware desta placa honrar a função."
                .to_string(),
        )
        .dry_run(plan.dry_run)
        .dry_run_note("dry-run ligado: este slot NÃO será enviado".to_string())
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
            self.note(false, refusal.message());
            return;
        }
        if self.is_demo() {
            self.note(
                false,
                "modo demo: não há HID para ler o slot; a escrita aqui só simula",
            );
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let result = session::read_keymap_slot(vid, pid, family, profile, slot)
                .map(|bytes| (profile, slot, bytes));
            let _ = tx.send(Msg::WirelessSlot(result));
        });
        if let Err(error) = self.start(format!("lendo o slot {slot} (GET_KEYMATRIX)"), rx) {
            self.note(false, error);
        }
    }

    /// `0x8F` GET_DEVICE_INFO: the connection byte, raw.
    pub(crate) fn wireless_read_status(&mut self, board: &BoardInfo) {
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        if self.is_demo() {
            self.note(
                false,
                "modo demo: sem HID não há 0x8F para ler; nenhum status foi inventado",
            );
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::WirelessStatus(session::read_wireless_status(vid, pid)));
        });
        if let Err(error) = self.start("lendo o status de conexão (0x8F)", rx) {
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
            self.note(
                false,
                "leia este slot antes de escrever: sem o antes lido a escrita fica travada",
            );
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
                        format!("a tecla {} já é {}", plan.slot, plan.after_label()),
                    );
                    return;
                }
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Wireless(plan.clone()),
                    confirm_view(&plan),
                ));
            }
            Err(error) => self.note(false, format!("não dá para escrever: {error}")),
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
                format!("plano da tecla {slot} ({after}) montado"),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_wireless(&accepted).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::WirelessSent(result));
        });
        if let Err(error) = self.start("enviando um slot de conexão (0x0E)", rx) {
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

        widgets::card(
            ui,
            &theme,
            "Conexão (2.4G / Bluetooth)",
            if crate::debug::enabled() {
                Some("o link é uma função de tecla 0x0E, não um comando: um slot write")
            } else {
                None
            },
            |ui| {
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(
                            "O fornecedor não tem SET_CONNECTION_CHANNEL. Canal 1-5, 2.4G, wired e \
                             o ciclo são funções 0x0E gravadas numa tecla; o pareamento 24G/BT usa o \
                             modo 1 da mesma tabela. A leitura de estado é o 0x8F, com o byte de \
                             conexão mostrado cru.",
                        )
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                }
                ui.label(
                    RichText::new(format!(
                        "se a inicialização falhar: {}",
                        crate::discovery::INIT_FAILURE_ACTION
                    ))
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("função").small().color(p.text_muted));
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
                    ui.label(RichText::new("perfil").small().color(p.text_muted));
                    let mut shown = i32::from(panel.profile) + 1;
                    if ui
                        .add(
                            egui::DragValue::new(&mut shown)
                                .range(1..=8)
                                .speed(1)
                                .prefix("perfil "),
                        )
                        .changed()
                    {
                        panel.profile = (shown - 1).clamp(0, 7) as u8;
                    }
                    ui.label(RichText::new("tecla").small().color(p.text_muted));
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
                                RichText::new(format!("bytes 0x0E: {}", frame::hex(&bytes)))
                                    .monospace()
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            ),
                            Err(error) => ui.label(
                                RichText::new(format!("recusado: {error}"))
                                    .size(theme.type_scale.micro)
                                    .color(p.danger),
                            ),
                        };
                        let before_text = match panel.before_for(panel.profile, panel.slot) {
                            Some(bytes) => format!("antes: {}", frame::hex(&bytes)),
                            None => "antes: — (leia o slot)".to_string(),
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
                        .add_enabled(can_read, egui::Button::new("Ler slot"))
                        .on_disabled_hover_text(if self.is_demo() {
                            "modo demonstração: sem a placa conectada"
                        } else {
                            "espere o trabalho atual terminar"
                        })
                        .clicked()
                    {
                        want_read_slot = true;
                    }
                    let can_status = !self.is_demo() && self.job.is_none();
                    if ui
                        .add_enabled(
                            can_status,
                            egui::Button::new(if debug { "Ler status (0x8F)" } else { "Ler status" }),
                        )
                        .on_disabled_hover_text(if self.is_demo() {
                            "modo demonstração: sem a placa conectada"
                        } else {
                            "espere o trabalho atual terminar"
                        })
                        .clicked()
                    {
                        want_status = true;
                    }
                    let ready = self.advanced && self.job.is_none();
                    let label = if self.dry_run || self.is_demo() {
                        "Preparar (simular)"
                    } else {
                        "Preparar escrita…"
                    };
                    if ui
                        .add_enabled(ready, egui::Button::new(label))
                        .on_disabled_hover_text(if debug {
                            "ligue o switch \"avançado\": os bytes 0x0E nunca foram provados no \
                             hardware"
                        } else {
                            "ligue o switch \"avançado\" para preparar esta troca"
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
                        let name = status.label().map(str::to_string).unwrap_or_else(|| {
                            "o fornecedor lê este byte e nunca o interpreta; sem nome \
                                 inventado"
                                .to_string()
                        });
                        ui.label(
                            RichText::new(if debug {
                                format!(
                                    "status 0x8F: byte de conexão {} · {name}",
                                    status.mode_code()
                                )
                            } else {
                                format!("conexão atual: {name}")
                            })
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                    Some(Err(error)) => {
                        ui.label(
                            RichText::new(if debug {
                                format!("0x8F não respondeu: {error}")
                            } else {
                                "a leitura de status não respondeu nesta sessão".to_string()
                            })
                                .size(theme.type_scale.micro)
                                .color(p.warn),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new("status: ainda não lido nesta sessão")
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
                    ui.add_enabled(false, egui::Checkbox::new(&mut off, "8K real no 2.4 GHz"))
                        .on_disabled_hover_text(true_8k_refusal(family));
                    widgets::pill(ui, &theme, "ausente", PillTone::Muted);
                });
                ui.label(
                    RichText::new(if debug {
                        true_8k_refusal(family)
                    } else {
                        "8K real no 2.4 GHz: este modelo não oferece; o controle fica \
                         visível e desligado"
                            .to_string()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.warn),
                );
                ui.label(
                    RichText::new(if debug {
                        channel_switch_refusal(family, 1)
                    } else {
                        "troca de canal por tecla: este modelo não oferece".to_string()
                    })
                    .size(theme.type_scale.micro)
                    .color(p.text_faint),
                );

                if let Some((plan, outcome)) = &panel.last {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "última troca preparada · {} · tecla {}",
                            plan.after_label(),
                            plan.slot
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                    let (colour, text) = match &outcome.verdict {
                        Verdict::Simulated => {
                            (p.accent_text, "simulado: nada foi enviado".to_string())
                        }
                        Verdict::Landed => (
                            p.ok,
                            "read-back confere: a tecla tem os bytes 0x0E".to_string(),
                        ),
                        Verdict::Mismatch(mismatch) => (
                            p.danger,
                            format!(
                                "não confere: esperado {}, lido {}",
                                frame::hex(&mismatch.expected),
                                frame::hex(&mismatch.got)
                            ),
                        ),
                        Verdict::Canceled => (p.warn, "cancelado; nada confirmado".to_string()),
                        Verdict::Failed(error) => (p.danger, format!("falhou: {error}")),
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
