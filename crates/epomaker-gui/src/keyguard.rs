//! The advanced-key guard: a key that is DKS, MT, TGL, SnapKey or MDS owns its
//! whole slot, so editing its travel (curso) on top of that binding is refused
//! until the key is restored — the vendor app's "Restore key first".
//!
//! The guard reads the *keymap layer* that is already loaded and returns a typed
//! refusal naming the key and the function. It never writes: the restore button
//! only puts the vendor's `0x0A 0x02` restore value into the keymap draft, which
//! the Teclado tab confirms like any other slot.
//!
//! Why a slot can carry these functions at all: DKS (`0x0B`), MT (`0x0C`) and
//! TGL (`0x08` with byte 2 = `0x04`) decode as `KeySlot::Raw`; SnapKey (`0x16`)
//! and MDS (`0x17`) have their own variants. [`AdvancedFunction::from_slot`]
//! reads all five through the codec's own `AdvancedKey::decode`, so the guard
//! and the advanced editor agree on what a slot holds.

use royuan_codec::keycodes::AdvancedKey;
use royuan_codec::keymap::KeySlot;

use rust_i18n::t;

/// A slot that owns the key instead of acting as a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvancedFunction {
    Dks,
    Mt,
    Tgl,
    SnapKey,
    Mds,
}

impl AdvancedFunction {
    /// The name the refusal prints.
    pub fn label(self) -> &'static str {
        match self {
            AdvancedFunction::Dks => "DKS",
            AdvancedFunction::Mt => "MT",
            AdvancedFunction::Tgl => "TGL",
            AdvancedFunction::SnapKey => "SnapKey",
            AdvancedFunction::Mds => "MDS",
        }
    }

    /// What the slot holds, if it is one of the five functions.
    pub fn from_slot(slot: KeySlot) -> Option<Self> {
        match slot {
            KeySlot::SnapKey { .. } => Some(AdvancedFunction::SnapKey),
            KeySlot::Mds { .. } => Some(AdvancedFunction::Mds),
            KeySlot::Raw(bytes) => match AdvancedKey::decode(bytes) {
                Ok(AdvancedKey::Dks { .. }) => Some(AdvancedFunction::Dks),
                Ok(AdvancedKey::Mt { .. }) => Some(AdvancedFunction::Mt),
                Ok(AdvancedKey::Tgl { .. }) => Some(AdvancedFunction::Tgl),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Which per-key edit is being attempted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTarget {
    /// Travel / actuation point (curso), including lift and RT on that key.
    Travel,
}

impl EditTarget {
    pub fn label(self) -> &'static str {
        match self {
            EditTarget::Travel => "travel (curso)",
        }
    }

    /// [`EditTarget::label`] in the current locale.
    pub fn label_localized(self) -> String {
        match self {
            EditTarget::Travel => t!("keyguard.target.travel").into_owned(),
        }
    }
}

/// The typed refusal the page shows; the restore button is part of the answer,
/// not a separate suggestion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardRefusal {
    /// The keymap layer is not loaded, so the guard cannot tell what the key
    /// holds. Refusing is the safe side: no edit on an unverified key.
    LayerMissing,
    /// The slot holds a function that owns the key.
    AdvancedKey {
        slot: u8,
        function: AdvancedFunction,
        target: EditTarget,
    },
    /// The slot is outside the loaded layer.
    OutOfLayer { slot: u16 },
}

impl GuardRefusal {
    pub fn message(self) -> String {
        match self {
            GuardRefusal::LayerMissing => "leia o mapa de teclas antes de editar o curso: sem a \
                 camada carregada não dá para saber se a tecla é DKS/MT/TGL/SnapKey/MDS"
                .to_string(),
            GuardRefusal::AdvancedKey {
                slot,
                function,
                target,
            } => format!(
                "tecla {slot} é {}: editar {} sobre ela é recusado; restaure a tecla primeiro \
                 (o fornecedor faz o mesmo)",
                function.label(),
                target.label()
            ),
            GuardRefusal::OutOfLayer { slot } => {
                format!("tecla {slot} fora da camada carregada; nada foi editado")
            }
        }
    }

    /// [`GuardRefusal::message`] in the current locale.
    pub fn message_localized(self) -> String {
        match self {
            GuardRefusal::LayerMissing => {
                t!("keyguard.message.layer_missing").into_owned()
            }
            GuardRefusal::AdvancedKey {
                slot,
                function,
                target,
            } => t!(
                "keyguard.message.advanced_key",
                slot = slot,
                function = function.label(),
                target = target.label_localized()
            )
            .into_owned(),
            GuardRefusal::OutOfLayer { slot } => {
                t!("keyguard.message.out_of_layer", slot = slot).into_owned()
            }
        }
    }

    /// The slot the restore button belongs to, when there is one.
    pub fn slot(self) -> Option<u8> {
        match self {
            GuardRefusal::AdvancedKey { slot, .. } => Some(slot),
            GuardRefusal::OutOfLayer { slot } => u8::try_from(slot).ok(),
            GuardRefusal::LayerMissing => None,
        }
    }
}

/// Label of the button that answers the refusal.
pub const RESTORE_LABEL: &str = "Restaurar a tecla";

/// [`RESTORE_LABEL`] in the current locale.
pub fn restore_label_localized() -> String {
    t!("keyguard.restore_label").into_owned()
}

/// The vendor's restore value, as a draft slot (`0x0A 0x02 0x00 0x00`).
pub fn restore_slot() -> KeySlot {
    KeySlot::decode([0x0A, 0x02, 0x00, 0x00])
}

/// Check one per-key edit against the loaded keymap layer.
pub fn guard(
    slots: Option<&[KeySlot]>,
    slot: u16,
    target: EditTarget,
) -> Result<(), GuardRefusal> {
    let Some(slots) = slots else {
        return Err(GuardRefusal::LayerMissing);
    };
    let index = usize::from(u8::try_from(slot).unwrap_or(u8::MAX));
    let Some(value) = slots.get(index).copied() else {
        return Err(GuardRefusal::OutOfLayer { slot });
    };
    match AdvancedFunction::from_slot(value) {
        Some(function) => Err(GuardRefusal::AdvancedKey {
            slot: u8::try_from(slot).unwrap_or(0),
            function,
            target,
        }),
        None => Ok(()),
    }
}

/// Check a bulk edit: one advanced key in the set refuses the whole set, naming
/// the first one found so the operator knows where to start.
pub fn guard_many(
    slots: Option<&[KeySlot]>,
    keys: &[u16],
    target: EditTarget,
) -> Result<(), GuardRefusal> {
    for key in keys {
        guard(slots, *key, target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::keycodes::Target;

    fn layer() -> Vec<KeySlot> {
        let mut slots = vec![KeySlot::Hid { usage: 0x04 }; 8];
        slots[2] = KeySlot::SnapKey { number: 1, keycode: 0x04 };
        slots[3] = KeySlot::Mds { number: 1, keycode: 0x05 };
        slots[4] = KeySlot::decode(
            AdvancedKey::Dks { layer: 0, target: Target::hid(0x04).unwrap(), window_ms: 200 }
                .encode()
                .unwrap(),
        );
        slots[5] = KeySlot::decode(
            AdvancedKey::Mt { layer: 1, target: Target::hid(0x05).unwrap(), hold_ms: 180 }
                .encode()
                .unwrap(),
        );
        slots[6] = KeySlot::decode(AdvancedKey::Tgl { layer: 2 }.encode().unwrap());
        slots
    }

    #[test]
    fn each_of_the_five_functions_is_named_from_its_slot_bytes() {
        let slots = layer();
        assert_eq!(AdvancedFunction::from_slot(slots[2]), Some(AdvancedFunction::SnapKey));
        assert_eq!(AdvancedFunction::from_slot(slots[3]), Some(AdvancedFunction::Mds));
        assert_eq!(AdvancedFunction::from_slot(slots[4]), Some(AdvancedFunction::Dks));
        assert_eq!(AdvancedFunction::from_slot(slots[5]), Some(AdvancedFunction::Mt));
        assert_eq!(AdvancedFunction::from_slot(slots[6]), Some(AdvancedFunction::Tgl));
        // A plain HID key is not advanced.
        assert_eq!(AdvancedFunction::from_slot(slots[0]), None);
    }

    #[test]
    fn editing_travel_on_an_advanced_key_is_refused_with_its_name() {
        let slots = layer();
        let refusal = guard(Some(&slots), 4, EditTarget::Travel).unwrap_err();
        assert_eq!(
            refusal,
            GuardRefusal::AdvancedKey {
                slot: 4,
                function: AdvancedFunction::Dks,
                target: EditTarget::Travel
            }
        );
        let message = refusal.message();
        assert!(message.contains("tecla 4 é DKS"));
        assert!(message.contains("restaure a tecla primeiro"));
        assert_eq!(refusal.slot(), Some(4));
        // A plain key passes.
        assert!(guard(Some(&slots), 0, EditTarget::Travel).is_ok());
    }

    #[test]
    fn no_layer_and_out_of_range_are_refused_instead_of_waved_through() {
        assert_eq!(
            guard(None, 0, EditTarget::Travel).unwrap_err(),
            GuardRefusal::LayerMissing
        );
        let slots = layer();
        assert_eq!(
            guard(Some(&slots), 40, EditTarget::Travel).unwrap_err(),
            GuardRefusal::OutOfLayer { slot: 40 }
        );
        // A bulk edit carrying one advanced key refuses the set.
        assert!(guard_many(Some(&slots), &[0, 1, 5], EditTarget::Travel).is_err());
        assert!(guard_many(Some(&slots), &[0, 1, 7], EditTarget::Travel).is_ok());
    }

    #[test]
    fn the_restore_button_value_is_the_vendors_restore_key() {
        assert_eq!(restore_slot().encode(), [0x0A, 0x02, 0x00, 0x00]);
        assert_eq!(RESTORE_LABEL, "Restaurar a tecla");
    }
}
