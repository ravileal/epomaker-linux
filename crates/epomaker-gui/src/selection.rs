//! Multi-key selection over the keymap grid.
//!
//! The editor used to hold one slot per click. The vendor app selects several
//! keys with Shift and with a dragged rectangle, and every edit then lands on
//! the whole group. This module owns that set — it only records *which* slots
//! are selected; nothing here touches the draft or the board, so a wider
//! selection cannot become a second write path.
//!
//! Rules kept here so the page cannot drift from them:
//!
//! * a plain click replaces the set; Shift+click adds or removes one key;
//! * a rectangle replaces the set, or adds to it when Shift is held;
//! * the primary slot is always a member, and a set that loses its primary
//!   picks the lowest remaining member instead of a slot that is not selected.

use std::collections::BTreeSet;

use eframe::egui::{Pos2, Rect};

use crate::keygrid::{self, Metrics};
use crate::layouts::Cap;

/// The slots selected in the keymap grid, plus the one the editor shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    slots: BTreeSet<u8>,
    primary: Option<u8>,
}

impl Selection {
    /// Empty set with no primary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Select exactly `slot`.
    pub fn set(&mut self, slot: u8) {
        self.slots.clear();
        self.slots.insert(slot);
        self.primary = Some(slot);
    }

    /// Shift+click: add `slot`, or remove it when it was already selected.
    /// Removing the primary hands the cursor to the lowest remaining member.
    pub fn toggle(&mut self, slot: u8) -> bool {
        if self.slots.remove(&slot) {
            if self.primary == Some(slot) {
                self.primary = self.slots.iter().next().copied();
            }
            false
        } else {
            self.slots.insert(slot);
            self.primary = Some(slot);
            true
        }
    }

    /// Add every slot of a rectangle. Returns how many were added.
    pub fn extend(&mut self, slots: impl IntoIterator<Item = u8>) -> usize {
        let mut added = 0;
        for slot in slots {
            if self.slots.insert(slot) {
                added += 1;
            }
        }
        if self.primary.is_none() {
            self.primary = self.slots.iter().next().copied();
        }
        added
    }

    /// Replace the set with `slots`; the first one (reading order) becomes the
    /// primary. An empty rectangle clears the selection.
    pub fn replace(&mut self, slots: impl IntoIterator<Item = u8>) {
        self.slots = slots.into_iter().collect();
        self.primary = self.slots.iter().next().copied();
    }

    /// Drop everything.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.primary = None;
    }

    /// “Selecionar todas”: every slot the layer addresses, in ascending order,
    /// with the primary at the first one. `len` is the slot count of the loaded
    /// layer (128 on every board this crate knows), so a shorter layer never
    /// selects a slot it cannot address.
    pub fn select_all(&mut self, len: usize) -> usize {
        let len = len.min(crate::keygrid::SLOT_COUNT);
        self.replace(0..len as u8);
        self.len()
    }

    /// Keep only slots the layer still has (a re-read can shrink the grid).
    pub fn retain_below(&mut self, len: usize) {
        self.slots.retain(|slot| usize::from(*slot) < len);
        if self.primary.is_some_and(|slot| usize::from(slot) >= len) {
            self.primary = self.slots.iter().next().copied();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn contains(&self, slot: u8) -> bool {
        self.slots.contains(&slot)
    }

    /// The slot the slot editor binds to: a member of the set, never a slot
    /// that is not selected.
    pub fn primary(&self) -> Option<u8> {
        self.primary.filter(|slot| self.slots.contains(slot))
    }

    /// Slots in ascending order, so every bulk write walks the same list.
    pub fn slots(&self) -> impl Iterator<Item = u8> + '_ {
        self.slots.iter().copied()
    }
}

/// Slots whose caps intersect a dragged rectangle.
///
/// The rectangle is in screen points; `origin` is the canvas origin and
/// `metrics` the scale in effect, so a rectangle drawn at 2× selects the same
/// keys a rectangle drawn at 1× would. Caps the keymap does not address (a
/// drawn key with no slot) are skipped: the selection only ever holds writable
/// slots.
pub fn keys_in_rect(
    rect: Rect,
    origin: Pos2,
    metrics: &Metrics,
    caps: &[Cap],
) -> Vec<u8> {
    let rect = Rect::from_two_pos(rect.min, rect.max);
    let mut out = Vec::new();
    for cap in caps {
        let cap_rect = metrics.cap_rect(origin, cap);
        if !cap_rect.intersects(rect) {
            continue;
        }
        if let Some(slot) = keygrid::slot_for_name(cap.name) {
            if !out.contains(&slot) {
                out.push(slot);
            }
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::Cap;
    use eframe::egui::Vec2;

    fn cap(name: &'static str, x: f32) -> Cap {
        Cap {
            name,
            legend: name,
            x,
            y: 0.0,
            w: 40.0,
            h: 40.0,
            rot: 0.0,
        }
    }

    #[test]
    fn a_plain_click_replaces_the_whole_set() {
        let mut selection = Selection::new();
        selection.set(7);
        selection.extend([13, 19]);
        assert_eq!(selection.len(), 3);
        selection.set(25);
        assert_eq!(selection.slots().collect::<Vec<_>>(), vec![25]);
        assert_eq!(selection.primary(), Some(25));
    }

    #[test]
    fn shift_click_adds_and_removes_one_key() {
        let mut selection = Selection::new();
        selection.set(7);
        assert!(selection.toggle(13));
        assert_eq!(selection.len(), 2);
        assert_eq!(selection.primary(), Some(13));
        assert!(!selection.toggle(13));
        assert_eq!(selection.len(), 1);
        assert_eq!(selection.primary(), Some(7));
        // Removing the last member leaves no primary at all.
        assert!(!selection.toggle(7));
        assert!(selection.is_empty());
        assert_eq!(selection.primary(), None);
    }

    #[test]
    fn a_rectangle_selects_only_the_caps_it_touches() {
        let caps = [cap("Escape", 0.0), cap("Digit1", 46.0), cap("Digit2", 92.0)];
        let metrics = Metrics::for_width(746.0);
        let origin = Pos2::ZERO;
        // Covers Escape and Digit1, stops before Digit2.
        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(90.0, 50.0));
        let slots = keys_in_rect(rect, origin, &metrics, &caps);
        assert_eq!(slots, vec![1, 7]);
        // A cap the keymap does not address contributes no slot.
        let unknown = [cap("NotAKey", 0.0)];
        assert!(keys_in_rect(rect, origin, &metrics, &unknown).is_empty());
    }

    #[test]
    fn the_primary_never_points_outside_the_set_and_bulk_order_is_stable() {
        let mut selection = Selection::new();
        selection.replace([61, 13, 7]);
        assert_eq!(selection.slots().collect::<Vec<_>>(), vec![7, 13, 61]);
        assert_eq!(selection.primary(), Some(7));
        selection.retain_below(20);
        assert_eq!(selection.slots().collect::<Vec<_>>(), vec![7, 13]);
        assert_eq!(selection.primary(), Some(7));
        selection.retain_below(10);
        assert_eq!(selection.slots().collect::<Vec<_>>(), vec![7]);
    }

    #[test]
    fn select_all_covers_every_addressable_slot_and_stops_at_the_last() {
        let mut selection = Selection::new();
        assert_eq!(selection.select_all(128), 128);
        assert_eq!(selection.slots().count(), 128);
        assert_eq!(selection.primary(), Some(0));
        assert!(selection.contains(127));
        assert!(selection.contains(126));
        // A shorter layer never selects a slot it cannot address.
        assert_eq!(selection.select_all(64), 64);
        assert_eq!(selection.slots().max(), Some(63));
        // An empty layer clears the set instead of keeping a stale primary.
        assert_eq!(selection.select_all(0), 0);
        assert!(selection.is_empty());
        assert_eq!(selection.primary(), None);
    }
}
