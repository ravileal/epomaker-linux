//! `epomaker-gui` — the desktop face of the proven part of this workspace.
//!
//! The window shows what the board really reports, edits one slot at a time
//! with the frame `epomaker slot-write` proved on the HE65 V2, and keeps every
//! unverified write path (whole keymap, lighting, macros, settings) marked as
//! such and disabled behind an "avançado" switch.
//!
//! Layout of the crate:
//!
//! * [`layout`] — the measured slot order and the 65% geometry, verified
//!   against an embedded real capture.
//! * [`usage`] — the curated HID/consumer catalog and slot labels.
//! * [`frame`] — the single-slot frame, the plan, and [`frame::perform`], the
//!   pure write/read-back/compare step (dry-run sends nothing).
//! * [`device`] — registry + HID discovery, resolved to a board list.
//! * [`session`] — the only hardware-touching code: page reads, the live slot
//!   write, region backup/restore.
//! * [`app`] — the egui window.

pub mod app;
pub mod device;
pub mod fnpage;
pub mod frame;
pub mod keygrid;
pub mod layout;
pub mod macros;
pub mod mouse;
pub mod screen;
pub mod session;
pub mod settings;
pub mod theme;
pub mod usage;
pub mod widgets;

pub use app::GuiApp;
pub use frame::WritePlan;
pub use macros::{ConfirmedMacro, MacroRow, MacroWritePlan};
pub use mouse::{ConfirmedMouse, MousePlan};
pub use settings::{ConfirmedSetting, SettingPlan};
