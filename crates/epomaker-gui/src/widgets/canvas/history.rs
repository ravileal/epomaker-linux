//! Bounded undo/redo for the editors.
//!
//! The stack stores the state **before** a change, so `undo(current)` hands back
//! what to restore and keeps `current` for `redo`. The limit is a hard cap: an
//! editor cannot grow without bound just because someone dragged a slider for a
//! minute, and the cap is what the tests pin.

use std::collections::VecDeque;

/// How many steps the editors keep by default. Deep enough for a real session,
/// small enough that a whole layer can be snapshotted per step.
pub const DEFAULT_LIMIT: usize = 32;

/// An undo/redo pair of stacks with one shared limit.
#[derive(Clone, Debug, PartialEq)]
pub struct History<T> {
    undo: VecDeque<T>,
    redo: Vec<T>,
    limit: usize,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}

impl<T> History<T> {
    /// An empty history that never keeps more than `limit` undo steps.
    pub fn new(limit: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// The step limit.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Remember the state a change is about to leave behind.
    ///
    /// A fresh edit invalidates the redo branch, exactly like a text editor: the
    /// future that was undone is no longer reachable once the past changes.
    pub fn record(&mut self, before: T) {
        self.undo.push_back(before);
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
        self.redo.clear();
    }

    /// Step back: returns the state to restore, keeping `current` for redo.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo.pop_back()?;
        self.redo.push(current);
        Some(previous)
    }

    /// Step forward again.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push_back(current);
        Some(next)
    }

    /// Whether there is a step to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is a step to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Steps currently held in the undo stack (never more than [`Self::limit`]).
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// True when nothing can be undone.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// Forget everything, e.g. when a new layer is read from the board.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_the_same_path() {
        let mut history = History::new(8);
        history.record(1);
        history.record(2);
        assert_eq!(history.len(), 2);
        // Current is 3; undo goes to 2, then 1, then stops.
        assert_eq!(history.undo(3), Some(2));
        assert_eq!(history.undo(2), Some(1));
        assert!(!history.can_undo());
        assert_eq!(history.undo(1), None);
        // Redo returns 2, then 3, then stops.
        assert_eq!(history.redo(1), Some(2));
        assert_eq!(history.redo(2), Some(3));
        assert!(!history.can_redo());
        assert_eq!(history.redo(3), None);
    }

    #[test]
    fn the_stack_never_grows_past_its_limit() {
        let mut history = History::new(3);
        for step in 0..10 {
            history.record(step);
        }
        assert_eq!(history.len(), 3, "o limite é um teto, não uma sugestão");
        // The three newest steps survive: 7, 8, 9.
        assert_eq!(history.undo(10), Some(9));
        assert_eq!(history.undo(9), Some(8));
        assert_eq!(history.undo(8), Some(7));
        assert_eq!(history.undo(7), None, "7 é o passo mais antigo guardado");
    }

    #[test]
    fn a_new_edit_drops_the_redo_branch() {
        let mut history = History::new(4);
        history.record("a");
        history.record("b");
        assert_eq!(history.undo("c"), Some("b"));
        assert!(history.can_redo());
        history.record("x");
        assert!(
            !history.can_redo(),
            "o futuro desfeito não sobrevive a uma edição nova"
        );
        assert_eq!(history.undo("y"), Some("x"));
    }

    #[test]
    fn a_zero_limit_still_keeps_one_step() {
        let mut history = History::new(0);
        assert_eq!(history.limit(), 1);
        history.record(1);
        history.record(2);
        assert_eq!(history.len(), 1);
        assert_eq!(history.undo(3), Some(2));
    }

    #[test]
    fn clear_forgets_both_directions() {
        let mut history = History::new(4);
        history.record(1);
        let _ = history.undo(2);
        history.clear();
        assert!(!history.can_undo() && !history.can_redo());
    }
}
