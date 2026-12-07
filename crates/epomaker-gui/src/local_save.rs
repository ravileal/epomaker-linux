//! Local settings policy: save method, apply-immediately, toasts, the unsaved
//! scheme prompt and name collisions.
//!
//! The vendor's Settings screen has two independent switches:
//!
//! * `保存方式: 自动保存` — with it on, a settings change is written to the
//!   *local scheme* by itself; off, the operator presses save;
//! * `立即应用到键盘` — with it on, a change is sent to the board as soon as
//!   it is valid; off, the confirm button is the only sender.
//!
//! This module models both as decisions, not as a second write path. The
//! immediate mode never bypasses dry-run, the advanced switch or a busy job:
//! those gates are answered here, in one place, and the page renders the
//! answer.
//!
//! It also carries the two one-line messages the vendor shows after saving
//! ("Saved successfully…" / "save scheme failed") and the prompt shown when a
//! scheme has unsaved changes: sync or cancel.

use rust_i18n::t;

use crate::localschemas::NAME_LIMIT;

/// How the local scheme library saves a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SaveMethod {
    /// Write the JSON after every change (the vendor's 自动保存 on).
    #[default]
    Auto,
    /// Keep the change in memory until the operator presses save.
    Manual,
}

impl SaveMethod {
    pub fn label_pt(self) -> String {
        match self {
            SaveMethod::Auto => t!("localsave.save_method.auto").into_owned(),
            SaveMethod::Manual => t!("localsave.save_method.manual").into_owned(),
        }
    }

    pub fn toggled(self) -> SaveMethod {
        match self {
            SaveMethod::Auto => SaveMethod::Manual,
            SaveMethod::Manual => SaveMethod::Auto,
        }
    }

    /// Whether a change should call `SchemaStore::autosave` straight away.
    pub fn autosaves(self) -> bool {
        self == SaveMethod::Auto
    }
}

/// Whether a valid change goes to the board without the extra confirm click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ApplyMode {
    /// One confirmation per write, the existing flow.
    #[default]
    Confirm,
    /// Send as soon as the plan validates — still behind dry-run/advanced/job.
    Immediate,
}

impl ApplyMode {
    pub fn label_pt(self) -> String {
        match self {
            ApplyMode::Confirm => t!("localsave.apply_mode.confirm").into_owned(),
            ApplyMode::Immediate => t!("localsave.apply_mode.immediate").into_owned(),
        }
    }

    pub fn toggled(self) -> ApplyMode {
        match self {
            ApplyMode::Confirm => ApplyMode::Immediate,
            ApplyMode::Immediate => ApplyMode::Confirm,
        }
    }
}

/// What the page should do with a validated plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyDecision {
    /// Dry-run: show the simulation, send nothing.
    Simulated,
    /// The advanced switch is off: the page stays read-only.
    Gated,
    /// A job is already running: single-flight wins.
    Busy,
    /// Immediate mode with every gate open: send the validated plan.
    SendAfterValidation,
    /// Ask for the confirmation dialog, as always.
    NeedsConfirm,
}

impl ApplyDecision {
    pub fn sends(self) -> bool {
        self == ApplyDecision::SendAfterValidation
    }

    /// One line the page prints next to the switch.
    pub fn line(self) -> String {
        match self {
            ApplyDecision::Simulated => t!("localsave.decision.simulated").into_owned(),
            ApplyDecision::Gated => t!("localsave.decision.gated").into_owned(),
            ApplyDecision::Busy => t!("localsave.decision.busy").into_owned(),
            ApplyDecision::SendAfterValidation => {
                t!("localsave.decision.send_after_validation").into_owned()
            }
            ApplyDecision::NeedsConfirm => t!("localsave.decision.needs_confirm").into_owned(),
        }
    }
}

/// Resolve a plan under the current mode and the gates that always win.
pub fn apply_decision(
    mode: ApplyMode,
    dry_run: bool,
    advanced: bool,
    job_running: bool,
) -> ApplyDecision {
    if dry_run {
        return ApplyDecision::Simulated;
    }
    if !advanced {
        return ApplyDecision::Gated;
    }
    if job_running {
        return ApplyDecision::Busy;
    }
    match mode {
        ApplyMode::Immediate => ApplyDecision::SendAfterValidation,
        ApplyMode::Confirm => ApplyDecision::NeedsConfirm,
    }
}

/// Lifetime of one toast, in milliseconds.
pub const TOAST_TTL_MS: i64 = 4_000;

/// A toast is the one-line confirmation the vendor shows after a save; it is
/// not the write receipt. `ok = false` renders in the danger colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub ok: bool,
    pub text: String,
    pub born_ms: i64,
}

impl Toast {
    pub fn age_ms(&self, now_ms: i64) -> i64 {
        (now_ms - self.born_ms).max(0)
    }

    pub fn alive(&self, now_ms: i64) -> bool {
        self.age_ms(now_ms) < TOAST_TTL_MS
    }
}

/// A tiny stack that survives a repaint and drops expired items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
}

impl Toasts {
    pub fn push(&mut self, ok: bool, text: impl Into<String>, now_ms: i64) -> u64 {
        let text = text.into();
        // Repetir o mesmo aviso em menos de 2,4 s não empilha duas vezes: o
        // segundo clique no salvar não deve parecer dois fatos.
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|toast| toast.ok == ok && toast.text == text)
        {
            existing.born_ms = now_ms;
            return existing.id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Toast {
            id,
            ok,
            text,
            born_ms: now_ms,
        });
        id
    }

    /// Drop everything older than the TTL. Returns how many were dropped.
    pub fn expire(&mut self, now_ms: i64) -> usize {
        let before = self.items.len();
        self.items.retain(|toast| toast.alive(now_ms));
        before - self.items.len()
    }

    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// The success line, verbatim in meaning to the vendor's
/// "Saved successfully. You can view it in local configurations".
pub fn saved_line(name: &str) -> String {
    t!("localsave.saved_line", name = name).into_owned()
}

/// The failure line, carrying the file error instead of a generic failure.
pub fn save_failed_line(error: &str) -> String {
    t!("localsave.save_failed_line", error = error).into_owned()
}

/// The prompt the vendor shows when keys are edited with unsaved changes:
/// "The current scheme is unsaved. Please sync or cancel modifications before
/// setting keys". We apply it to switching schemes, where a draft would be
/// lost.
pub const UNSAVED_PROMPT: &str =
    "o esquema atual tem mudanças não salvas: sincronize (grava e continua) ou cancele \
     (descarta a troca e mantém o rascunho)";

/// What the operator chose in the unsaved prompt.
/// Localized form of [`UNSAVED_PROMPT`] for the screen.
pub fn unsaved_prompt() -> String {
    t!("localsave.unsaved_prompt").into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedChoice {
    /// Write the dirty library, then continue.
    Sync,
    /// Keep the dirty draft where it is and do not switch.
    Cancel,
}

/// What happened after the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedResult {
    /// The library was saved and the caller may continue.
    Synced,
    /// Nothing was written; the caller must stay on the current scheme.
    Canceled,
    /// There was nothing dirty: continue without a prompt.
    Clean,
}

/// Decide whether a switch needs the prompt at all, and what the choice means.
pub fn resolve_unsaved(dirty: bool, choice: Option<UnsavedChoice>) -> UnsavedResult {
    if !dirty {
        return UnsavedResult::Clean;
    }
    match choice {
        Some(UnsavedChoice::Sync) => UnsavedResult::Synced,
        Some(UnsavedChoice::Cancel) | None => UnsavedResult::Canceled,
    }
}

/// A free name for a new scheme: `base`, then `base (2)`, `base (3)`… always
/// inside the 20-character limit. Comparison is case-sensitive and ignores
/// surrounding spaces, like the store's own name check.
pub fn unique_name(base: &str, existing: &[String]) -> String {
    let base = base.trim();
    let owned_default;
    let base = if base.is_empty() {
        owned_default = t!("localsave.default_scheme_name").into_owned();
        owned_default.as_str()
    } else {
        base
    };
    let taken = |candidate: &str| {
        existing
            .iter()
            .any(|name| name.trim().eq_ignore_ascii_case(candidate))
    };
    if !taken(base) {
        return truncate(base);
    }
    for suffix in 2..=u32::MAX {
        let tail = format!(" ({suffix})");
        let keep = NAME_LIMIT.saturating_sub(tail.chars().count());
        let stem: String = base.chars().take(keep).collect();
        let candidate = format!("{stem}{tail}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    // Inalcançável com u32, mas o compilador exige um retorno.
    truncate(base)
}

fn truncate(name: &str) -> String {
    name.chars().take(NAME_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_save_method_decides_whether_a_change_autosaves() {
        assert!(SaveMethod::Auto.autosaves());
        assert!(!SaveMethod::Manual.autosaves());
        assert_eq!(SaveMethod::Auto.toggled(), SaveMethod::Manual);
        assert_eq!(SaveMethod::Manual.toggled(), SaveMethod::Auto);
        assert!(SaveMethod::Manual.label_pt().contains("manual"));
    }

    #[test]
    fn immediate_never_bypasses_dry_run_advanced_or_a_running_job() {
        for mode in [ApplyMode::Confirm, ApplyMode::Immediate] {
            assert_eq!(
                apply_decision(mode, true, true, false),
                ApplyDecision::Simulated,
                "dry-run vence o modo"
            );
            assert_eq!(
                apply_decision(mode, false, false, false),
                ApplyDecision::Gated
            );
            assert_eq!(apply_decision(mode, false, true, true), ApplyDecision::Busy);
        }
        assert_eq!(
            apply_decision(ApplyMode::Immediate, false, true, false),
            ApplyDecision::SendAfterValidation
        );
        assert_eq!(
            apply_decision(ApplyMode::Confirm, false, true, false),
            ApplyDecision::NeedsConfirm
        );
        assert!(ApplyDecision::SendAfterValidation.sends());
        assert!(!ApplyDecision::NeedsConfirm.sends());
    }

    #[test]
    fn a_toast_says_success_or_failure_and_expires() {
        let mut toasts = Toasts::default();
        let ok = toasts.push(true, saved_line("Jogo"), 1_000);
        let bad = toasts.push(false, save_failed_line("disco cheio"), 1_000);
        assert_ne!(ok, bad);
        assert_eq!(toasts.items().len(), 2);
        assert!(toasts.items()[0].ok);
        assert!(!toasts.items()[1].ok);

        // O mesmo aviso de novo não duplica; só rejuvenesce.
        let same = toasts.push(true, saved_line("Jogo"), 2_000);
        assert_eq!(same, ok);
        assert_eq!(toasts.items().len(), 2);
        assert_eq!(toasts.items()[0].born_ms, 2_000);

        assert_eq!(toasts.expire(2_000 + TOAST_TTL_MS), 2);
        assert!(toasts.is_empty());
    }

    #[test]
    fn the_unsaved_prompt_only_appears_with_a_dirty_draft() {
        assert_eq!(resolve_unsaved(false, None), UnsavedResult::Clean);
        assert_eq!(
            resolve_unsaved(true, Some(UnsavedChoice::Sync)),
            UnsavedResult::Synced
        );
        assert_eq!(
            resolve_unsaved(true, Some(UnsavedChoice::Cancel)),
            UnsavedResult::Canceled
        );
        assert_eq!(
            resolve_unsaved(true, None),
            UnsavedResult::Canceled,
            "sem escolha nada é gravado"
        );
        assert!(UNSAVED_PROMPT.contains("sincronize"));
        assert!(UNSAVED_PROMPT.contains("cancele"));
    }

    #[test]
    fn a_colliding_scheme_name_gets_a_suffix_inside_the_limit() {
        let existing = vec!["Jogo".to_string(), "Jogo (2)".to_string()];
        assert_eq!(unique_name("Jogo", &existing), "Jogo (3)");
        assert_eq!(unique_name("jogo", &existing), "jogo (3)", "colisão sem caixa");
        assert_eq!(unique_name("Novo", &existing), "Novo");

        let long = "A".repeat(NAME_LIMIT);
        let mut names = vec![long.clone()];
        let second = unique_name(&long, &names);
        assert!(second.chars().count() <= NAME_LIMIT);
        assert!(second.ends_with(" (2)"));
        names.push(second.clone());
        let third = unique_name(&long, &names);
        assert!(third.chars().count() <= NAME_LIMIT);
        assert!(third.ends_with(" (3)"));
        assert_ne!(second, third);
    }
}
