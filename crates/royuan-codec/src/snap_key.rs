//! SnapKey / MDS — two physical keys bound into one logical key.
//!
//! # What the vendor actually sends
//!
//! There is no “two-key frame”. A binding is **two key-slot entries that share a
//! group number**, one entry per participating key, on the *same* profile and
//! son-profile:
//!
//! | binding | slot bytes | tag |
//! |---|---|---|
//! | SnapKey (alternate) | `[0x16, number, keycode, 0x00]` | `22` |
//! | MDS (last key wins) | `[0x17, number, keycode, 0x00]` | `23` |
//!
//! `encodeConfigToMatrix` / `configToMatrix` (`index.e985458e.js`, beautified
//! `re/analysis/js/index.beauty.js:98918` and `:98921`):
//!
//! ```js
//! case "ConfigSnap": i = [22, t.number, t.keyCode, 0];
//! case "ConfigMDS":  i = [23, t.number, t.keyCode, 0];
//! ```
//!
//! The decoder mirrors it (`index.beauty.js:98830`): tag `22` → `ConfigSnap`
//! with `number = s[1]`, `keyCode = s[2]`; tag `23` → `ConfigMDS`. The UI builds
//! the pair in `同步到设备_高级键_SnapKey` (`index.beauty.js:95820`): it allocates
//! `number = max(existing numbers of that type) + 1`, then emits **one config per
//! key**, both with that same `number` and with `keyCode` = the key's own HID
//! code. The link is *the shared number*, not a pointer inside the slot.
//!
//! So: SnapKey/MDS is a **button-function config** (keymap slot), not a keycode
//! and not a page command.
//!
//! # The magnetic path uses sub-commands 7 and 9
//!
//! On a magnetic board (`1ce4de03.js`, beautified
//! `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js`) the pair is not written
//! as keymap slots but through `SET_MULTI_MAGNETISM` (`0x65`) per-key
//! sub-commands:
//!
//! * **sub 7 — key mode** (`_magnetismModesOptionToNum`, `:973`): `snap = 7`,
//!   ORed with `0x80` when the key is a “fire” (rapid-trigger) key. The value is
//!   one byte and is written for **each** key of the pair.
//! * **sub 9 — bound key** (`setSnapKeySimple`, `:1223-1226`): one byte holding
//!   the *matrix index* of the other key. It is written **reciprocally**: A→B and
//!   then B→A, and only the last frame carries `last = 1`.
//!
//! `setSnapKeySimple` in full (4 frames, in this order):
//!
//! ```text
//! sub 7, key A, mode 7 (|0x80 if fire)
//! sub 7, key B, mode 7 (|0x80 if fire)
//! sub 9, key A, partner index B
//! sub 9, key B, partner index A, last = 1
//! ```
//!
//! **MDS has no magnetic encoding.** The vendor keeps `mdsKeys` only as UI state
//! and forces it back to `[]` on every read
//! (`index.beauty.js:99153`: `this.dj.磁轴.mdsKeys = ae([])`), and the magnetic
//! mode converter has no `mds` case at all (`base_1ce4de03.pretty.js:973` lists
//! only `normal/dks/mt/tgl_hold/tgl_dots/snap`). [`MagneticSnap::from_binding`]
//! therefore refuses [`KeyGroup::Mds`] instead of inventing a mode number.
//!
//! # “Restore key first”
//!
//! The vendor refuses to overwrite a key that is already a group member; the
//! user must press *Restore Key* first. The wire side of that is simply: write
//! the plain key back (a `combo` slot in the vendor UI, `index.beauty.js:95820`)
//! before the key can join another group. This module models the check as
//! [`KeyGroupBinding::new`] refusing a pair whose members are the same key, and
//! documents the restore requirement; clearing a group is a normal slot write,
//! not a new opcode.
//!
//! # Ranges
//!
//! * `number` (group id): `0..=255` — the vendor allocates `max + 1` over the
//!   existing groups of the same type.
//! * `keycode`: the key's HID code, `1..=255`. `0` is the “no key” sentinel and
//!   is refused rather than written as a dead member.
//! * `index` (matrix row, magnetic sub 9): `0..=127`, the same bound the rest of
//!   the magnetic block uses (`HE65_V2_KEYS`).

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{checksum_bit7, Report, REPORT_LEN};
use crate::keymap::KeySlot;
use crate::magnetic::{MAGNETIC_HEADER_LEN, MAGNETIC_SET_OPCODE};

/// Slot tag of a SnapKey member (vendor `ConfigSnap`, decimal 22).
pub const SLOT_TAG_SNAP: u8 = 0x16;
/// Slot tag of an MDS member (vendor `ConfigMDS`, decimal 23).
pub const SLOT_TAG_MDS: u8 = 0x17;

/// `SET_MULTI_MAGNETISM` sub-command that carries the per-key mode.
pub const MAGNETISM_SUB_KEY_MODE: u8 = 7;
/// `SET_MULTI_MAGNETISM` sub-command that carries the paired key's index.
pub const MAGNETISM_SUB_BOUND_KEY: u8 = 9;
/// `_magnetismModesOptionToNum("snap")` (`base_1ce4de03.pretty.js:973`).
pub const MAGNETISM_MODE_SNAP: u8 = 7;
/// Bit ORed into the mode byte for a rapid-trigger (“fire”) key.
pub const MAGNETISM_MODE_FIRE: u8 = 0x80;

/// Which of the two behaviours a group implements.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyGroup {
    /// `ConfigSnap` / tag `0x16` / magnetic mode `7` — the two keys alternate.
    Snap,
    /// `ConfigMDS` / tag `0x17` — the last key pressed wins. Keymap only.
    Mds,
}

impl KeyGroup {
    pub fn tag(self) -> u8 {
        match self {
            KeyGroup::Snap => SLOT_TAG_SNAP,
            KeyGroup::Mds => SLOT_TAG_MDS,
        }
    }

    pub fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            SLOT_TAG_SNAP => Some(KeyGroup::Snap),
            SLOT_TAG_MDS => Some(KeyGroup::Mds),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            KeyGroup::Snap => "SnapKey",
            KeyGroup::Mds => "MDS",
        }
    }

    /// The vendor's own behavioural description.
    pub fn behaviour(self) -> &'static str {
        match self {
            KeyGroup::Snap => "alternate the two keys' values",
            KeyGroup::Mds => "last key pressed wins",
        }
    }

    /// Magnetic boards only carry SnapKey (see the module docs).
    pub fn magnetic_mode(self) -> Option<u8> {
        match self {
            KeyGroup::Snap => Some(MAGNETISM_MODE_SNAP),
            KeyGroup::Mds => None,
        }
    }
}

/// One member of a group: which key, and the code it emits.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BoundKey {
    /// The key's HID code as carried in slot byte 2.
    pub keycode: u8,
    /// The key's matrix row (magnetic sub 9), `0..=127`.
    pub index: u8,
}

impl BoundKey {
    pub fn new(keycode: u8, index: u8) -> Result<Self, Error> {
        if keycode == 0 {
            return Err(Error::Refused(
                "SnapKey/MDS member has keycode 0; 0 is the no-key sentinel the vendor skips"
                    .to_string(),
            ));
        }
        if index > 127 {
            return Err(Error::Range {
                what: "SnapKey key index",
                value: index as u16,
                max: 127,
            });
        }
        Ok(Self { keycode, index })
    }
}

/// A validated SnapKey/MDS group: exactly two distinct keys and one group id.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyGroupBinding {
    pub group: KeyGroup,
    /// Shared group id (`number` in the vendor's config), `0..=255`.
    pub number: u8,
    pub first: BoundKey,
    pub second: BoundKey,
}

impl KeyGroupBinding {
    pub fn new(
        group: KeyGroup,
        number: u8,
        first: BoundKey,
        second: BoundKey,
    ) -> Result<Self, Error> {
        if first == second {
            return Err(Error::Refused(format!(
                "{} needs two different keys; both members are keycode {:#04x} at index {}",
                group.name(),
                first.keycode,
                first.index
            )));
        }
        Ok(Self {
            group,
            number,
            first,
            second,
        })
    }

    /// The two keymap slots, in member order: `(matrix index, slot)`.
    pub fn slots(&self) -> [(u8, KeySlot); 2] {
        let slot = |key: BoundKey| match self.group {
            KeyGroup::Snap => KeySlot::SnapKey {
                number: self.number,
                keycode: key.keycode,
            },
            KeyGroup::Mds => KeySlot::Mds {
                number: self.number,
                keycode: key.keycode,
            },
        };
        [
            (self.first.index, slot(self.first)),
            (self.second.index, slot(self.second)),
        ]
    }

    /// The two 4-byte slots, byte-exact.
    pub fn encode(&self) -> [[u8; 4]; 2] {
        let [a, b] = self.slots();
        [a.1.encode(), b.1.encode()]
    }

    /// Rebuild a group from the slots of one layer/profile.
    ///
    /// `entries` may be the whole layer; only slots of `group` carrying
    /// `number` are used, and there must be exactly two of them.
    pub fn decode(
        group: KeyGroup,
        number: u8,
        entries: &[(u8, KeySlot)],
    ) -> Result<Self, Error> {
        let mut members: Vec<BoundKey> = Vec::new();
        for (index, slot) in entries {
            let keycode = match (*slot, group) {
                (KeySlot::SnapKey { number: n, keycode }, KeyGroup::Snap) if n == number => keycode,
                (KeySlot::Mds { number: n, keycode }, KeyGroup::Mds) if n == number => keycode,
                _ => continue,
            };
            members.push(BoundKey::new(keycode, *index)?);
        }
        match members.as_slice() {
            [first, second] => Self::new(group, number, *first, *second),
            other => Err(Error::Refused(format!(
                "{} group {number} has {} member(s); a group is exactly two",
                group.name(),
                other.len()
            ))),
        }
    }

    /// Convert to the magnetic writer, refusing MDS (no wire encoding exists).
    pub fn to_magnetic(&self) -> Result<MagneticSnap, Error> {
        MagneticSnap::from_binding(self)
    }
}

/// A SnapKey pair as the magnetic board stores it: mode (sub 7) + partner
/// index (sub 9), written reciprocally.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MagneticSnap {
    /// Matrix index of the first key (the wire carries no keycode here).
    pub first_index: u8,
    /// Matrix index of the second key.
    pub second_index: u8,
    /// The key is a rapid-trigger key, so its sub-7 mode byte gets `| 0x80`.
    pub first_fire: bool,
    pub second_fire: bool,
}

impl MagneticSnap {
    pub fn new(first: u8, second: u8) -> Result<Self, Error> {
        for index in [first, second] {
            if index > 127 {
                return Err(Error::Range {
                    what: "SnapKey key index",
                    value: index as u16,
                    max: 127,
                });
            }
        }
        if first == second {
            return Err(Error::Refused(
                "SnapKey needs two different keys; both members are the same key".to_string(),
            ));
        }
        Ok(Self {
            first_index: first,
            second_index: second,
            first_fire: false,
            second_fire: false,
        })
    }

    pub fn from_binding(binding: &KeyGroupBinding) -> Result<Self, Error> {
        if binding.group != KeyGroup::Snap {
            return Err(Error::Refused(
                "MDS has no magnetic encoding: the vendor forces 磁轴.mdsKeys to [] on read \
                 (index.beauty.js:99153) and its mode table has no 'mds' entry \
                 (base_1ce4de03.pretty.js:973)"
                    .to_string(),
            ));
        }
        Self::new(binding.first.index, binding.second.index)
    }

    fn mode_byte(group: KeyGroup, fire: bool) -> Result<u8, Error> {
        let mode = group.magnetic_mode().ok_or_else(|| {
            Error::Refused("MDS has no magnetic mode number".to_string())
        })?;
        Ok(if fire { mode | MAGNETISM_MODE_FIRE } else { mode })
    }

    /// The four `0x65` frames, in the vendor's order:
    /// mode A, mode B, A→B, B→A (last).
    pub fn encode(&self) -> Result<Vec<Report>, Error> {
        let mode_a = Self::mode_byte(KeyGroup::Snap, self.first_fire)?;
        let mode_b = Self::mode_byte(KeyGroup::Snap, self.second_fire)?;
        Ok(vec![
            magnetic_frame(MAGNETISM_SUB_KEY_MODE, self.first_index, false, &[mode_a])?,
            magnetic_frame(MAGNETISM_SUB_KEY_MODE, self.second_index, false, &[mode_b])?,
            magnetic_frame(
                MAGNETISM_SUB_BOUND_KEY,
                self.first_index,
                false,
                &[self.second_index],
            )?,
            magnetic_frame(
                MAGNETISM_SUB_BOUND_KEY,
                self.second_index,
                true,
                &[self.first_index],
            )?,
        ])
    }

    /// Parse the four frames back, checking order, opcode, checksum, mode and
    /// reciprocity.
    pub fn decode(frames: &[Report]) -> Result<Self, Error> {
        if frames.len() != 4 {
            return Err(Error::Payload(frames.len()));
        }
        for frame in frames {
            verify_magnetic(frame)?;
        }
        let sub = |i: usize| frames[i][1];
        let key = |i: usize| frames[i][3];
        let payload = |i: usize| frames[i][MAGNETIC_HEADER_LEN];
        let last = |i: usize| frames[i][4];

        if sub(0) != MAGNETISM_SUB_KEY_MODE
            || sub(1) != MAGNETISM_SUB_KEY_MODE
            || sub(2) != MAGNETISM_SUB_BOUND_KEY
            || sub(3) != MAGNETISM_SUB_BOUND_KEY
        {
            return Err(Error::Refused(format!(
                "magnetic SnapKey frames must be subs 7,7,9,9; got {},{},{},{}",
                sub(0),
                sub(1),
                sub(2),
                sub(3)
            )));
        }
        let mode_a = payload(0) & !MAGNETISM_MODE_FIRE;
        let mode_b = payload(1) & !MAGNETISM_MODE_FIRE;
        if mode_a != MAGNETISM_MODE_SNAP || mode_b != MAGNETISM_MODE_SNAP {
            return Err(Error::Refused(format!(
                "magnetic SnapKey mode must be 7 (or 0x87); got {:#04x}/{:#04x}",
                payload(0),
                payload(1)
            )));
        }
        // Reciprocity: A's partner is B and B's partner is A.
        if payload(2) != key(1) || payload(3) != key(0) {
            return Err(Error::Refused(format!(
                "SnapKey partner indexes are not reciprocal: A({}) -> {}, B({}) -> {}",
                key(0),
                payload(2),
                key(1),
                payload(3)
            )));
        }
        if last(0) != 0 || last(1) != 0 || last(2) != 0 || last(3) != 1 {
            return Err(Error::Refused(
                "magnetic SnapKey commit flag must be 0,0,0,1".to_string(),
            ));
        }
        let mut snap = MagneticSnap::new(key(0), key(1))?;
        snap.first_fire = payload(0) & MAGNETISM_MODE_FIRE != 0;
        snap.second_fire = payload(1) & MAGNETISM_MODE_FIRE != 0;
        Ok(snap)
    }
}

fn magnetic_frame(sub: u8, key_index: u8, last: bool, payload: &[u8]) -> Result<Report, Error> {
    if key_index > 127 {
        return Err(Error::Range {
            what: "magnetic key index",
            value: key_index as u16,
            max: 127,
        });
    }
    if MAGNETIC_HEADER_LEN + payload.len() > REPORT_LEN {
        return Err(Error::Payload(payload.len()));
    }
    let mut frame = [0u8; REPORT_LEN];
    frame[0] = MAGNETIC_SET_OPCODE;
    frame[1] = sub;
    frame[2] = 0; // single-key write, not a page
    frame[3] = key_index;
    frame[4] = u8::from(last);
    frame[MAGNETIC_HEADER_LEN..MAGNETIC_HEADER_LEN + payload.len()].copy_from_slice(payload);
    frame[7] = checksum_bit7(&frame);
    Ok(frame)
}

fn verify_magnetic(frame: &Report) -> Result<(), Error> {
    if frame[0] != MAGNETIC_SET_OPCODE {
        return Err(Error::Opcode {
            got: frame[0],
            expected: MAGNETIC_SET_OPCODE,
        });
    }
    if frame[2] != 0 {
        return Err(Error::Header {
            index: 2,
            got: frame[2],
            expected: 0,
        });
    }
    let expected = checksum_bit7(frame);
    if frame[7] != expected {
        return Err(Error::Checksum {
            found: frame[7],
            expected,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(keycode: u8, index: u8) -> BoundKey {
        BoundKey::new(keycode, index).expect("valid key")
    }

    #[test]
    fn snap_slot_bytes_are_tag_22_number_then_keycode() {
        let binding =
            KeyGroupBinding::new(KeyGroup::Snap, 3, key(0x04, 12), key(0x05, 13)).unwrap();
        assert_eq!(
            binding.encode(),
            [[0x16, 3, 0x04, 0x00], [0x16, 3, 0x05, 0x00]]
        );
    }

    #[test]
    fn mds_slot_bytes_are_tag_23() {
        let binding =
            KeyGroupBinding::new(KeyGroup::Mds, 0, key(0x04, 0), key(0x05, 1)).unwrap();
        assert_eq!(
            binding.encode(),
            [[0x17, 0, 0x04, 0x00], [0x17, 0, 0x05, 0x00]]
        );
    }

    #[test]
    fn identical_keys_are_refused() {
        let err = KeyGroupBinding::new(KeyGroup::Snap, 1, key(0x04, 7), key(0x04, 7))
            .expect_err("same key twice must be refused");
        assert!(err.to_string().contains("two different keys"), "{err}");
    }

    #[test]
    fn an_invalid_key_is_refused() {
        assert!(BoundKey::new(0, 0).is_err(), "keycode 0 is the no-key sentinel");
        assert!(BoundKey::new(0x04, 128).is_err(), "index 128 is out of range");
        assert!(BoundKey::new(0x04, 127).is_ok());
    }

    #[test]
    fn a_group_roundtrips_through_its_slots() {
        for group in [KeyGroup::Snap, KeyGroup::Mds] {
            let binding =
                KeyGroupBinding::new(group, 9, key(0xE0, 40), key(0x04, 41)).unwrap();
            let entries: Vec<(u8, KeySlot)> = binding
                .slots()
                .iter()
                .map(|(index, slot)| (*index, *slot))
                .collect();
            // Decode from a layer that also carries unrelated entries.
            let mut layer = entries.clone();
            layer.push((0, KeySlot::Hid { usage: 0x04 }));
            layer.push((1, KeySlot::Macro {
                mode: crate::keymap::MacroMode::Repeat,
                index: 0,
            }));
            let back = KeyGroupBinding::decode(group, 9, &layer).unwrap();
            assert_eq!(back, binding);
        }
    }

    #[test]
    fn a_group_with_one_member_or_three_is_refused() {
        let single = [(0u8, KeySlot::SnapKey { number: 2, keycode: 4 })];
        assert!(KeyGroupBinding::decode(KeyGroup::Snap, 2, &single).is_err());

        let three = [
            (0u8, KeySlot::SnapKey { number: 2, keycode: 4 }),
            (1u8, KeySlot::SnapKey { number: 2, keycode: 5 }),
            (2u8, KeySlot::SnapKey { number: 2, keycode: 6 }),
        ];
        assert!(KeyGroupBinding::decode(KeyGroup::Snap, 2, &three).is_err());
    }

    #[test]
    fn magnetic_snap_writes_four_frames_in_vendor_order() {
        let snap = MagneticSnap::new(10, 11).unwrap();
        let frames = snap.encode().unwrap();
        assert_eq!(frames.len(), 4);
        assert_eq!(&frames[0][..5], &[0x65, 7, 0, 10, 0]);
        assert_eq!(frames[0][8], 7);
        assert_eq!(&frames[1][..5], &[0x65, 7, 0, 11, 0]);
        assert_eq!(frames[1][8], 7);
        assert_eq!(&frames[2][..5], &[0x65, 9, 0, 10, 0]);
        assert_eq!(frames[2][8], 11);
        assert_eq!(&frames[3][..5], &[0x65, 9, 0, 11, 1]);
        assert_eq!(frames[3][8], 10);
        for frame in &frames {
            assert_eq!(frame[7], checksum_bit7(frame));
        }
    }

    #[test]
    fn magnetic_snap_roundtrips_and_keeps_the_fire_bit() {
        let mut snap = MagneticSnap::new(10, 11).unwrap();
        snap.second_fire = true;
        let frames = snap.encode().unwrap();
        assert_eq!(frames[1][8], 7 | MAGNETISM_MODE_FIRE);
        let back = MagneticSnap::decode(&frames).unwrap();
        assert_eq!(back, snap);
    }

    #[test]
    fn magnetic_mds_is_refused_because_the_read_side_forces_it_empty() {
        let binding = KeyGroupBinding::new(KeyGroup::Mds, 1, key(4, 0), key(5, 1)).unwrap();
        let err = binding.to_magnetic().expect_err("MDS has no magnetic bytes");
        assert!(err.to_string().contains("MDS has no magnetic"), "{err}");
    }

    #[test]
    fn a_tampered_magnetic_pair_is_refused() {
        let snap = MagneticSnap::new(10, 11).unwrap();
        let mut frames = snap.encode().unwrap();
        frames[2][8] = 12; // A points at a third key
        assert!(MagneticSnap::decode(&frames).is_err());
    }
}
