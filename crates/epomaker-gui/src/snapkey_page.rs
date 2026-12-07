//! The SnapKey / MDS editor: two physical keys bound into one logical key.
//!
//! The codec owns the bytes ([`royuan_codec::snap_key`]); this module owns the
//! form and picks the one wire path the board supports:
//!
//! * **keymap** — two `0x0A` slot writes carrying tag `0x16` (SnapKey) or
//!   `0x17` (MDS), each with the shared group number;
//! * **magnetic `0x65`** — four `SET_MULTI_MAGNETISM` frames (mode A, mode B,
//!   A→B, B→A) built by [`MagneticSnap`]. MDS has no magnetic encoding, so the
//!   plan is refused with the codec's own reason instead of inventing a mode.
//!
//! A key that already belongs to a group cannot join another one: the vendor
//! makes the user press *Restore Key* first. [`binding_from_layer`] returns
//! [`SnapKeyError::GroupMember`] for exactly that case, and the screen offers
//! the Restore Key slot as the next step.
//!
//! The plan is shown in the one confirmation dialog before anything is sent;
//! the execution path re-runs the shared gates and reports the path it used.

#[allow(unused_imports)]
use crate::prelude::*;
use royuan_codec::keycodes::AdvancedKey;
use royuan_codec::snap_key::{BoundKey, KeyGroup, KeyGroupBinding};
use royuan_codec::Report;

/// The largest matrix index the pair may name (same bound as the magnetic
/// block, `HE65_V2_KEYS` minus one).
pub const SNAPKEY_MAX_INDEX: u8 = 127;

/// Which wire path the plan will use. The screen always names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapPath {
    /// Two keymap slots (`0x0A`), tag `0x16`/`0x17`.
    Keymap,
    /// Four `SET_MULTI_MAGNETISM 0x65` frames, sub 7/7/9/9.
    Magnetic,
}

impl SnapPath {
    pub fn label(self) -> &'static str {
        match self {
            SnapPath::Keymap => "keymap (2 slots 0x0A)",
            SnapPath::Magnetic => "magnético 0x65 (4 frames)",
        }
    }
}

/// Why a group cannot be built. The variants are typed so the screen prints a
/// reason instead of parsing a string back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapKeyError {
    /// Both members are the same matrix position.
    SameKey { index: u8 },
    /// A member names a slot the layer on screen does not have.
    KeyOutOfLayer { index: u8, slots: usize },
    /// The key already belongs to a group; the vendor demands Restore Key.
    GroupMember {
        index: u8,
        group: &'static str,
        number: u8,
    },
    /// The slot is not a plain HID key, so it has no single keycode to bind.
    NotPlainKey { index: u8, label: String },
    /// A group is exactly two members, never one or three.
    NotTwoMembers { found: usize },
    /// The form has not picked both keys yet.
    Incomplete,
    /// MDS on a magnetic board: the codec refuses, with its measured reason.
    MdsMagnetic(String),
    /// Any other refusal the codec produced (equal keycodes, ranges).
    Codec(String),
}

impl std::fmt::Display for SnapKeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SnapKeyError::SameKey { index } => write!(
                f,
                "as duas posições são a mesma tecla ({index}); um grupo precisa de duas teclas diferentes"
            ),
            SnapKeyError::KeyOutOfLayer { index, slots } => write!(
                f,
                "tecla {index} não existe na camada lida ({slots} posições)"
            ),
            SnapKeyError::GroupMember {
                index,
                group,
                number,
            } => write!(
                f,
                "a tecla {index} já pertence ao grupo {group} {number}; use Restore Key nela \
                 primeiro — o fornecedor não deixa uma tecla entrar em dois grupos"
            ),
            SnapKeyError::NotPlainKey { index, label } => write!(
                f,
                "a tecla {index} não é uma tecla HID simples ({label}); defina uma tecla \
                 comum antes de entrar no grupo"
            ),
            SnapKeyError::NotTwoMembers { found } => write!(
                f,
                "um grupo tem exatamente duas teclas; este tem {found}"
            ),
            SnapKeyError::Incomplete => {
                write!(f, "escolha as duas teclas do layout antes de montar o grupo")
            }
            SnapKeyError::MdsMagnetic(reason) => {
                write!(f, "MDS indisponível na placa magnética: {reason}")
            }
            SnapKeyError::Codec(reason) => write!(f, "o codec recusou o grupo: {reason}"),
        }
    }
}

impl std::error::Error for SnapKeyError {}

/// Build a validated group from two matrix positions of the layer on screen.
///
/// Each member must currently be a plain HID key: a group member is refused
/// with the restore-first reason, and any other slot (macro, combo, mouse,
/// consumer) has no single keycode to write into byte 2.
pub fn binding_from_layer(
    group: KeyGroup,
    number: u8,
    first: u8,
    second: u8,
    slots: &[KeySlot],
) -> Result<KeyGroupBinding, SnapKeyError> {
    if first == second {
        return Err(SnapKeyError::SameKey { index: first });
    }
    let member = |index: u8| -> Result<BoundKey, SnapKeyError> {
        let slot = slots
            .get(index as usize)
            .ok_or(SnapKeyError::KeyOutOfLayer {
                index,
                slots: slots.len(),
            })?;
        match *slot {
            KeySlot::SnapKey { number, .. } => Err(SnapKeyError::GroupMember {
                index,
                group: "SnapKey",
                number,
            }),
            KeySlot::Mds { number, .. } => Err(SnapKeyError::GroupMember {
                index,
                group: "MDS",
                number,
            }),
            KeySlot::Hid { usage } => {
                BoundKey::new(usage, index).map_err(|error| SnapKeyError::Codec(error.to_string()))
            }
            other => Err(SnapKeyError::NotPlainKey {
                index,
                label: crate::usage::slot_label(other),
            }),
        }
    };
    let first_key = member(first)?;
    let second_key = member(second)?;
    KeyGroupBinding::new(group, number, first_key, second_key)
        .map_err(|error| SnapKeyError::Codec(error.to_string()))
}

/// Rebuild a group from the whole layer: exactly two members must carry the
/// requested group number, one or three are refused.
pub fn group_from_layer(
    group: KeyGroup,
    number: u8,
    entries: &[(u8, KeySlot)],
) -> Result<KeyGroupBinding, SnapKeyError> {
    let found = entries
        .iter()
        .filter(|(_, slot)| match (*slot, group) {
            (KeySlot::SnapKey { number: n, .. }, KeyGroup::Snap) => n == number,
            (KeySlot::Mds { number: n, .. }, KeyGroup::Mds) => n == number,
            _ => false,
        })
        .count();
    if found != 2 {
        return Err(SnapKeyError::NotTwoMembers { found });
    }
    KeyGroupBinding::decode(group, number, entries)
        .map_err(|error| SnapKeyError::Codec(error.to_string()))
}

/// A committed group, with the exact path and frames the dialog shows.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapKeyPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub profile: u8,
    pub group: KeyGroup,
    pub binding: KeyGroupBinding,
    pub path: SnapPath,
    /// The two slots as they were read before the write, `(index, bytes)`.
    pub before: [(u8, [u8; 4]); 2],
    /// Two `0x0A` frames or the four `0x65` frames.
    pub frames: Vec<Report>,
    pub dry_run: bool,
    /// The catalogue's magnetic flag, kept so the dialog can say which path it
    /// picked and why.
    pub magnetic_board: bool,
}

impl SnapKeyPlan {
    /// Build from two matrix positions; `fire` marks rapid-trigger keys on the
    /// magnetic path (ignored on the keymap path, which has no such bit).
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        board: &BoardInfo,
        profile: u8,
        group: KeyGroup,
        number: u8,
        first: u8,
        second: u8,
        fire: [bool; 2],
        slots: &[KeySlot],
        dry_run: bool,
    ) -> Result<Self, SnapKeyError> {
        let binding = binding_from_layer(group, number, first, second, slots)?;
        Self::from_binding(board, profile, binding, fire, slots, dry_run)
    }

    /// Build from an already validated group.
    pub fn from_binding(
        board: &BoardInfo,
        profile: u8,
        binding: KeyGroupBinding,
        fire: [bool; 2],
        slots: &[KeySlot],
        dry_run: bool,
    ) -> Result<Self, SnapKeyError> {
        let member_bytes = |index: u8| -> [u8; 4] {
            slots
                .get(index as usize)
                .copied()
                .unwrap_or(KeySlot::None)
                .encode()
        };
        let before = [
            (binding.first.index, member_bytes(binding.first.index)),
            (binding.second.index, member_bytes(binding.second.index)),
        ];
        let magnetic_board = board.is_magnetic();
        let (path, frames) = if magnetic_board {
            // `from_binding` is what refuses MDS, with the codec's measured
            // reason (the vendor forces mdsKeys to [] on every read).
            let mut snap = binding
                .to_magnetic()
                .map_err(|error| SnapKeyError::MdsMagnetic(error.to_string()))?;
            snap.first_fire = fire[0];
            snap.second_fire = fire[1];
            let frames = snap
                .encode()
                .map_err(|error| SnapKeyError::Codec(error.to_string()))?;
            (SnapPath::Magnetic, frames)
        } else {
            let mut frames = Vec::with_capacity(2);
            for (index, slot) in binding.slots() {
                let bytes = slot
                    .encode_checked()
                    .map_err(|error| SnapKeyError::Codec(error.to_string()))?;
                frames.push(crate::frame::slot_frame(profile, index, bytes, true));
            }
            (SnapPath::Keymap, frames)
        };
        Ok(Self {
            vendor_id: board.vendor_id,
            product_id: board.product_id,
            model: board.model.clone(),
            profile,
            group: binding.group,
            binding,
            path,
            before,
            frames,
            dry_run,
            magnetic_board,
        })
    }

    /// The two keymap slots the plan writes, `(index, bytes)`.
    pub fn slots_after(&self) -> [(u8, [u8; 4]); 2] {
        let [a, b] = self.binding.slots();
        [(a.0, a.1.encode()), (b.0, b.1.encode())]
    }

    pub fn frame_hexes(&self) -> Vec<String> {
        self.frames.iter().map(|frame| crate::frame::hex(frame)).collect()
    }

    /// One sentence naming the path, the keys and the frame count.
    pub fn describe(&self) -> String {
        let a = self.binding.first.index;
        let b = self.binding.second.index;
        match self.path {
            SnapPath::Keymap => format!(
                "caminho keymap — 2 frames 0x0A (tag 0x{:02x} no perfil {}, teclas {a} e {b})",
                self.group.tag(),
                self.profile + 1
            ),
            SnapPath::Magnetic => format!(
                "caminho magnético 0x65 — {} frames (sub 7,7,9,9; teclas {a} e {b})",
                self.frames.len()
            ),
        }
    }

    /// Why this board takes the magnetic path (or not), for the dialog.
    pub fn path_note(&self) -> String {
        match (self.path, self.magnetic_board) {
            (SnapPath::Magnetic, _) => {
                "placa magnética: o par vai por SET_MULTI_MAGNETISM 0x65; o keymap não é tocado"
                    .to_string()
            }
            (SnapPath::Keymap, true) => {
                "placa magnética, mas MDS só existe no keymap; nenhum frame 0x65 é enviado"
                    .to_string()
            }
            (SnapPath::Keymap, false) => {
                "placa não magnética: o par vai como dois slots do keymap".to_string()
            }
        }
    }
}

/// What the worker reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapVerdict {
    /// Both keymap slots read back exactly.
    Landed,
    /// A slot answered with different bytes.
    Diverged { expected: String, got: String },
    /// The magnetic path has no read-back; the vendor does not read the pair.
    Unconfirmed { reason: String },
    /// Dry-run: nothing left the process.
    Simulated,
}

/// The result of one group write.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapKeyOutcome {
    pub sent: usize,
    pub path: SnapPath,
    pub verdict: SnapVerdict,
    pub read_back: Vec<[u8; 4]>,
}

impl SnapKeyOutcome {
    pub fn simulated(plan: &SnapKeyPlan) -> Self {
        Self {
            sent: 0,
            path: plan.path,
            verdict: SnapVerdict::Simulated,
            read_back: Vec::new(),
        }
    }
}

/// The editor state: group kind, shared number, the two picked positions.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapKeyForm {
    pub group: KeyGroup,
    pub number: u8,
    pub first: Option<u8>,
    pub second: Option<u8>,
    pub fire_first: bool,
    pub fire_second: bool,
    /// Last refusal, already printed for the screen.
    pub error: Option<String>,
    /// Last sent plan and its outcome.
    pub last: Option<(SnapKeyPlan, SnapKeyOutcome)>,
}

impl Default for SnapKeyForm {
    fn default() -> Self {
        Self {
            group: KeyGroup::Snap,
            number: 0,
            first: None,
            second: None,
            fire_first: false,
            fire_second: false,
            error: None,
            last: None,
        }
    }
}

impl SnapKeyForm {
    pub fn set_first(&mut self, slot: u8) {
        self.first = Some(slot);
        self.error = None;
    }

    pub fn set_second(&mut self, slot: u8) {
        self.second = Some(slot);
        self.error = None;
    }

    /// The plan for the current picks, or the typed refusal.
    pub fn build(
        &self,
        board: &BoardInfo,
        profile: u8,
        slots: &[KeySlot],
        dry_run: bool,
    ) -> Result<SnapKeyPlan, SnapKeyError> {
        let (Some(first), Some(second)) = (self.first, self.second) else {
            return Err(SnapKeyError::Incomplete);
        };
        SnapKeyPlan::build(
            board,
            profile,
            self.group,
            self.number,
            first,
            second,
            [self.fire_first, self.fire_second],
            slots,
            dry_run,
        )
    }
}

/// The key label the picker shows: matrix position plus what the slot holds.
pub fn picked_label(slots: &[KeySlot], index: u8) -> String {
    match slots.get(index as usize) {
        Some(slot) => format!("tecla {index} · {}", crate::usage::slot_label(*slot)),
        None => format!("tecla {index} (fora da camada lida)"),
    }
}

/// The group membership behind a restore-first refusal, if any.
pub fn group_member(slots: &[KeySlot], index: u8) -> Option<(&'static str, u8)> {
    match slots.get(index as usize) {
        Some(KeySlot::SnapKey { number, .. }) => Some(("SnapKey", *number)),
        Some(KeySlot::Mds { number, .. }) => Some(("MDS", *number)),
        _ => None,
    }
}

/// The `0x0A` frame that restores one key (the vendor's Restore Key), as the
/// draft value the Teclado tab confirms like any other slot.
pub fn restore_key_bytes() -> [u8; 4] {
    AdvancedKey::RestoreKey
        .encode()
        .unwrap_or([0x0A, 0x02, 0x00, 0x00])
}

fn pick_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    index: &mut Option<u8>,
    selected: Option<u8>,
    slots: &[KeySlot],
) -> bool {
    let p = theme.palette;
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(title)
                .size(theme.type_scale.small)
                .color(p.text_muted),
        );
        match *index {
            Some(value) => {
                ui.label(
                    RichText::new(picked_label(slots, value))
                        .monospace()
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                if let Some((group, number)) = group_member(slots, value) {
                    ui.label(
                        RichText::new(format!(
                            "já é do grupo {group} {number}: restaure antes"
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.warn),
                    );
                }
            }
            None => {
                ui.label(
                    RichText::new("nenhuma tecla escolhida")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            }
        }
        if ui
            .add_enabled(selected.is_some(), egui::Button::new("usar selecionada"))
            .on_disabled_hover_text("selecione a tecla no teclado acima")
            .clicked()
        {
            if let Some(slot) = selected {
                *index = Some(slot);
                clicked = true;
            }
        }
    });
    clicked
}

impl GuiApp {
    /// The SnapKey/MDS card inside the "Teclas avançadas" tab.
    pub(crate) fn snapkey_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        ui.label(
            RichText::new("SnapKey / MDS — grupo de duas teclas")
                .font(FontId::new(
                    theme.type_scale.heading,
                    FontFamily::Name(theme.fonts.strong.into()),
                ))
                .color(p.text),
        );
        ui.label(
            RichText::new(
                "duas teclas do layout viram uma só: SnapKey alterna os valores, MDS deixa a \
                 última pressionada vencer. O codec recusa duas teclas iguais, e uma tecla que \
                 já está num grupo precisa de Restore Key antes.",
            )
            .size(theme.type_scale.small)
            .color(p.text_muted),
        );

        let board = self.board();
        let magnetic = board.as_ref().is_some_and(|board| board.is_magnetic());
        let profile = self.profile;
        let slots: Vec<KeySlot> = self
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer.slots.clone())
            .unwrap_or_default();
        let selected = self.pages.keyboard.selected_slot;
        let mut form = self.pages.keyboard.snapkey.clone();

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("grupo")
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.selectable_value(&mut form.group, KeyGroup::Snap, "SnapKey (alterna)");
            ui.selectable_value(&mut form.group, KeyGroup::Mds, "MDS (última vence)");
            ui.label(
                RichText::new("número")
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            ui.add(egui::DragValue::new(&mut form.number).range(0..=255).speed(1));
        });
        ui.label(
            RichText::new(format!(
                "{} — {}",
                form.group.name(),
                form.group.behaviour()
            ))
            .size(theme.type_scale.micro)
            .color(p.text_muted),
        );

        if pick_row(ui, &theme, "1ª tecla", &mut form.first, selected, &slots) {
            form.error = None;
        }
        if pick_row(ui, &theme, "2ª tecla", &mut form.second, selected, &slots) {
            form.error = None;
        }

        if magnetic {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(if crate::debug::enabled() {
                        "rapid trigger (fire) no 0x65"
                    } else {
                        "rapid trigger (fire) nesta tecla"
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.checkbox(&mut form.fire_first, "1ª");
                ui.checkbox(&mut form.fire_second, "2ª");
            });
        }

        ui.label(
            RichText::new(if crate::debug::enabled() {
                if magnetic {
                    "placa magnética: SnapKey vai por 0x65; MDS fica indisponível com o motivo do codec"
                } else {
                    "placa não magnética: o grupo vai por dois slots do keymap (0x0A)"
                }
            } else if magnetic {
                "placa magnética: SnapKey usa a via magnética; MDS fica indisponível nesta placa"
            } else {
                "placa não magnética: o grupo ocupa dois valores de tecla"
            })
            .size(theme.type_scale.small)
            .color(if magnetic { p.warn } else { p.text_muted }),
        );

        // The restore-first escape hatch: offer the Restore Key slot for the
        // offending key, still written through the normal confirmed slot path.
        let restore = form
            .first
            .and_then(|index| group_member(&slots, index).map(|member| (index, member)))
            .or_else(|| {
                form.second
                    .and_then(|index| group_member(&slots, index).map(|member| (index, member)))
            });
        let mut prepare_restore = false;
        if let Some((index, (group, number))) = restore {
            ui.label(
                RichText::new(format!(
                    "Restore key first: a tecla {index} ainda está no grupo {group} {number}. \
                     Restaure-a antes de montar outro grupo."
                ))
                .size(theme.type_scale.small)
                .color(p.danger),
            );
            if ui
                .button(format!("Preparar Restore Key para a tecla {index}"))
                .on_hover_text(
                    "põe [0a 02 00 00] no rascunho da tecla; confirme na aba Teclado para \
                     restaurá-la antes do novo grupo",
                )
                .clicked()
            {
                prepare_restore = true;
            }
        }
        if prepare_restore {
            if let Some((index, _)) = restore {
                self.pages.keyboard.snapkey = form.clone();
                self.pages.keyboard.selected_slot = Some(index);
                self.pages.keyboard.choice = UsageCode::Advanced(restore_key_bytes());
                self.note(
                    true,
                    format!(
                        "tecla {index} preparada com Restore Key (0a 02 00 00); confirme na aba \
                         Teclado para restaurar antes de criar o grupo"
                    ),
                );
            }
            return;
        }

        let plan = match board.as_ref() {
            Some(board) => form.build(board, profile, &slots, self.dry_run || self.is_demo()),
            None => Err(SnapKeyError::Codec("nenhuma placa selecionada".to_string())),
        };
        form.error = plan.as_ref().err().map(ToString::to_string);

        match &plan {
            Ok(plan) => {
                ui.label(
                    RichText::new(plan.describe())
                        .strong()
                        .size(theme.type_scale.body)
                        .color(p.accent_text),
                );
                ui.label(
                    RichText::new(plan.path_note())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                for (index, line) in plan.frame_hexes().iter().enumerate() {
                    ui.label(
                        RichText::new(format!("frame {index}: {line}"))
                            .monospace()
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                    );
                }
            }
            Err(error) => {
                ui.label(
                    RichText::new(error.to_string())
                        .size(theme.type_scale.small)
                        .color(p.danger),
                );
            }
        }

        let can_write = plan.is_ok() && board.is_some();
        let mut want_write = false;
        if ui
            .add_enabled(
                can_write,
                egui::Button::new("Gravar grupo…"),
            )
            .on_hover_text("mostra os frames e o caminho; o Confirmar decide o envio")
            .on_disabled_hover_text("escolha duas teclas válidas e uma placa")
            .clicked()
        {
            want_write = true;
        }
        self.pages.keyboard.snapkey = form;

        if want_write {
            if let (Ok(plan), Some(_)) = (plan, board) {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::SnapKey(plan.clone()),
                    confirm_view_snapkey(&plan),
                ));
            }
        }

        if let Some((plan, outcome)) = self.pages.keyboard.snapkey.last.clone() {
            ui.add_space(4.0);
            let (ok, text) = match &outcome.verdict {
                SnapVerdict::Landed => (true, format!("{} · leitura de volta confere", plan.describe())),
                SnapVerdict::Diverged { expected, got } => (
                    false,
                    format!("{} · divergiu: esperado {expected}, lido {got}", plan.describe()),
                ),
                SnapVerdict::Unconfirmed { reason } => {
                    (false, format!("{} · sem confirmação — {reason}", plan.describe()))
                }
                SnapVerdict::Simulated => {
                    (true, format!("{} · dry-run, nada enviado", plan.describe()))
                }
            };
            ui.label(
                RichText::new(text)
                    .size(theme.type_scale.small)
                    .color(if ok { p.ok } else { p.danger }),
            );
        }
    }

    /// Run a confirmed group plan: gate, dry-run or one worker.
    pub(crate) fn execute_snapkey_plan(&mut self, plan: SnapKeyPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::SnapKey,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Keymap, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = SnapKeyOutcome::simulated(&plan);
            self.pages.keyboard.snapkey.last = Some((plan.clone(), outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Keymap,
                0,
                plan.describe(),
            ));
            return;
        }
        let (tx, rx) = channel();
        let worker = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_snapkey(&worker).map(|outcome| (outcome, worker));
            let _ = tx.send(Msg::SnapKeySent(result));
        });
        if let Err(error) = self.start("gravando o grupo SnapKey/MDS", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Keymap,
                error,
            ));
        }
    }
}

/// The one confirmation view for a group: path, keys and every frame.
pub fn confirm_view_snapkey(plan: &SnapKeyPlan) -> ConfirmView {
    let mut view = ConfirmView::new(
        format!("{} — {}", plan.model, plan.group.name()),
        confirm_send_label(plan.dry_run),
    )
    .row(
        "placa",
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row("perfil", format!("{}", plan.profile + 1))
    .row("grupo", plan.group.name())
    .row("numero", plan.number().to_string())
    .row("comportamento", plan.group.behaviour())
    .row("caminho", plan.path.label())
    .row(
        "teclas",
        format!(
            "{} e {}",
            plan.binding.first.index, plan.binding.second.index
        ),
    )
    .row(
        "antes",
        format!(
            "{:02x} {:02x} {:02x} {:02x} · {:02x} {:02x} {:02x} {:02x}",
            plan.before[0].1[0],
            plan.before[0].1[1],
            plan.before[0].1[2],
            plan.before[0].1[3],
            plan.before[1].1[0],
            plan.before[1].1[1],
            plan.before[1].1[2],
            plan.before[1].1[3]
        ),
    )
    .frame_caption(format!(
        "{} frame(s) — {}",
        plan.frames.len(),
        plan.path_note()
    ));
    for (index, line) in plan.frame_hexes().iter().enumerate() {
        view = view.frame(format!("{index}: {line}"));
    }
    view = view.hint(if matches!(plan.path, SnapPath::Magnetic) {
        "o caminho 0x65 não tem leitura de volta: o envio fica \"sem confirmação\""
    } else {
        "depois dos dois slots o app relê as duas teclas e compara"
    });
    if matches!(plan.path, SnapPath::Magnetic) {
        view = view.warning("caminho magnético 0x65: nunca foi provado no hardware desta GUI");
    }
    if plan.dry_run {
        view = view.dry_run_note("dry-run ligado: nenhum frame 0x0A/0x65 será enviado");
    }
    view
}

impl SnapKeyPlan {
    /// The shared group number, for the dialog row.
    pub fn number(&self) -> u8 {
        self.binding.number
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots_with(pairs: &[(usize, u8)]) -> Vec<KeySlot> {
        let mut slots = vec![KeySlot::None; 128];
        for (index, usage) in pairs {
            slots[*index] = KeySlot::Hid { usage: *usage };
        }
        slots
    }

    fn keymap_board() -> BoardInfo {
        let mut board = crate::app::demo_board();
        board.magnetic = false;
        board
    }

    fn group(group: KeyGroup, number: u8, a: u8, b: u8, slots: &[KeySlot]) -> KeyGroupBinding {
        binding_from_layer(group, number, a, b, slots).expect("grupo válido")
    }

    #[test]
    fn the_same_position_twice_is_refused() {
        let slots = slots_with(&[(4, 0x04), (5, 0x05)]);
        let error = binding_from_layer(KeyGroup::Snap, 1, 4, 4, &slots)
            .expect_err("mesma tecla");
        assert!(matches!(error, SnapKeyError::SameKey { index: 4 }), "{error}");
        assert!(error.to_string().contains("duas teclas diferentes"), "{error}");
    }

    #[test]
    fn the_codec_itself_refuses_two_identical_members() {
        let key = BoundKey::new(0x04, 4).expect("tecla válida");
        let error = KeyGroupBinding::new(KeyGroup::Snap, 1, key, key)
            .expect_err("o codec recusa dois membros idênticos");
        assert!(error.to_string().contains("two different keys"), "{error}");
        // Duas posições diferentes que emitem o mesmo código continuam
        // válidas: o que identifica o membro é a posição, não o keycode.
        let slots = slots_with(&[(4, 0x04), (5, 0x04)]);
        assert!(binding_from_layer(KeyGroup::Snap, 1, 4, 5, &slots).is_ok());
    }

    #[test]
    fn a_key_already_in_a_group_demands_restore_first() {
        let mut slots = slots_with(&[(4, 0x04), (5, 0x05)]);
        slots[4] = KeySlot::SnapKey {
            number: 9,
            keycode: 0x04,
        };
        let error = binding_from_layer(KeyGroup::Mds, 1, 4, 5, &slots)
            .expect_err("já pertence a um grupo");
        assert!(
            matches!(
                error,
                SnapKeyError::GroupMember {
                    index: 4,
                    group: "SnapKey",
                    number: 9
                }
            ),
            "{error}"
        );
        let text = error.to_string();
        assert!(text.contains("Restore Key"), "{text}");
        assert!(text.contains("não deixa uma tecla entrar em dois grupos"), "{text}");
        assert_eq!(group_member(&slots, 4), Some(("SnapKey", 9)));
    }

    #[test]
    fn a_group_with_one_or_three_members_is_refused() {
        let one = [(0u8, KeySlot::SnapKey { number: 2, keycode: 4 })];
        assert_eq!(
            group_from_layer(KeyGroup::Snap, 2, &one),
            Err(SnapKeyError::NotTwoMembers { found: 1 })
        );

        let three = [
            (0u8, KeySlot::SnapKey { number: 2, keycode: 4 }),
            (1u8, KeySlot::SnapKey { number: 2, keycode: 5 }),
            (2u8, KeySlot::SnapKey { number: 2, keycode: 6 }),
        ];
        assert_eq!(
            group_from_layer(KeyGroup::Snap, 2, &three),
            Err(SnapKeyError::NotTwoMembers { found: 3 })
        );
        let two = [
            (0u8, KeySlot::SnapKey { number: 2, keycode: 4 }),
            (1u8, KeySlot::SnapKey { number: 2, keycode: 5 }),
        ];
        assert!(group_from_layer(KeyGroup::Snap, 2, &two).is_ok());
    }

    #[test]
    fn the_keymap_path_writes_two_slots_and_the_magnetic_path_four_65_frames() {
        let slots = slots_with(&[(12, 0x04), (13, 0x05)]);
        let binding = group(KeyGroup::Snap, 3, 12, 13, &slots);

        let keymap = SnapKeyPlan::from_binding(
            &keymap_board(),
            0,
            binding,
            [false, false],
            &slots,
            false,
        )
        .expect("plano keymap");
        assert_eq!(keymap.path, SnapPath::Keymap);
        assert_eq!(keymap.frames.len(), 2);
        assert_eq!(keymap.frames[0][0], 0x0A, "slot write");
        assert_eq!(&keymap.frames[0][8..12], &[0x16, 3, 0x04, 0x00]);
        assert_eq!(&keymap.frames[1][8..12], &[0x16, 3, 0x05, 0x00]);
        assert!(keymap.describe().contains("caminho keymap"), "{}", keymap.describe());

        let magnetic =
            SnapKeyPlan::from_binding(&crate::app::demo_board(), 0, binding, [false, false], &slots, false)
                .expect("plano magnético");
        assert_eq!(magnetic.path, SnapPath::Magnetic);
        assert_eq!(magnetic.frames.len(), 4);
        assert_eq!(&magnetic.frames[0][..5], &[0x65, 7, 0, 12, 0]);
        assert_eq!(&magnetic.frames[1][..5], &[0x65, 7, 0, 13, 0]);
        assert_eq!(&magnetic.frames[2][..5], &[0x65, 9, 0, 12, 0]);
        assert_eq!(&magnetic.frames[3][..5], &[0x65, 9, 0, 13, 1]);
        assert!(magnetic.describe().contains("caminho magnético 0x65"));
        assert!(magnetic.describe().contains("4 frames"), "{}", magnetic.describe());
    }

    #[test]
    fn mds_on_a_magnetic_board_is_refused_with_the_codec_reason() {
        let slots = slots_with(&[(12, 0x04), (13, 0x05)]);
        let binding = group(KeyGroup::Mds, 3, 12, 13, &slots);
        let error = SnapKeyPlan::from_binding(
            &crate::app::demo_board(),
            0,
            binding,
            [false, false],
            &slots,
            false,
        )
        .expect_err("MDS não tem bytes no 0x65");
        assert!(matches!(error, SnapKeyError::MdsMagnetic(_)), "{error}");
        let text = error.to_string();
        assert!(text.contains("MDS indisponível na placa magnética"), "{text}");
        assert!(text.contains("MDS has no magnetic encoding"), "{text}");
        // The same group is writable on a non-magnetic board (keymap).
        let keymap =
            SnapKeyPlan::from_binding(&keymap_board(), 0, binding, [false, false], &slots, false)
                .expect("MDS pelo keymap");
        assert_eq!(keymap.path, SnapPath::Keymap);
        assert_eq!(&keymap.frames[0][8..12], &[0x17, 3, 0x04, 0x00]);
    }

    #[test]
    fn the_fire_bit_only_reaches_the_magnetic_mode_byte() {
        let slots = slots_with(&[(12, 0x04), (13, 0x05)]);
        let binding = group(KeyGroup::Snap, 3, 12, 13, &slots);
        let plan = SnapKeyPlan::from_binding(
            &crate::app::demo_board(),
            0,
            binding,
            [true, false],
            &slots,
            false,
        )
        .expect("plano magnético");
        assert_eq!(plan.frames[0][8], 7 | 0x80);
        assert_eq!(plan.frames[1][8], 7);
    }

    #[test]
    fn a_non_hid_slot_cannot_join_a_group() {
        let mut slots = slots_with(&[(4, 0x04)]);
        slots[5] = KeySlot::Macro {
            mode: royuan_codec::keymap::MacroMode::Repeat,
            index: 1,
        };
        let error = binding_from_layer(KeyGroup::Snap, 1, 4, 5, &slots)
            .expect_err("macro não é tecla simples");
        assert!(matches!(error, SnapKeyError::NotPlainKey { index: 5, .. }), "{error}");
        assert!(error.to_string().contains("não é uma tecla HID simples"), "{error}");
    }

    #[test]
    fn restore_key_is_the_vendor_slot_and_the_form_needs_both_keys() {
        assert_eq!(restore_key_bytes(), [0x0A, 0x02, 0x00, 0x00]);
        let form = SnapKeyForm::default();
        let slots = slots_with(&[(4, 0x04), (5, 0x05)]);
        let error = form
            .build(&keymap_board(), 0, &slots, true)
            .expect_err("faltam as duas teclas");
        assert_eq!(error, SnapKeyError::Incomplete);
    }

    #[test]
    fn the_card_paints_over_the_demo_capture_without_a_board() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = crate::app::GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.enter_demo();
        app.pages.keyboard.snapkey.first = Some(1);
        app.pages.keyboard.snapkey.second = Some(2);
        app.pages.keyboard.snapkey.group = KeyGroup::Mds;
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            egui::CentralPanel::default().show(&ctx, |ui| app.snapkey_editor(ui));
            let _ = ctx.end_pass();
        }
        // The HE65 V2 demo board is magnetic, so MDS is refused with the
        // codec's reason rather than silently taking the keymap path.
        let text = app
            .pages
            .keyboard
            .snapkey
            .error
            .clone()
            .unwrap_or_default();
        assert!(text.contains("MDS indisponível"), "{text}");
    }
}
