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

pub mod about_page;
pub mod advanced_form;
pub mod app;
pub mod artlib;
pub mod backup_page;
pub mod calibration_page;
pub mod cjk;
pub mod click_assist;
pub mod clicksound;
pub mod combo_editor;
pub mod confirm;
pub mod debug;
pub mod device;
pub mod discovery;
pub mod dks_editor;
pub mod dpi_editor;
pub mod effectlib;
pub mod events;
pub mod fn_page;
pub mod fnpage;
rust_i18n::i18n!("locales", fallback = "pt-BR");

pub mod frame;
pub mod gates;
pub mod i18n;
pub mod inputstats;
pub mod keyboard;
pub mod keycode_picker;
pub mod keygrid;
pub mod keyguard;
pub mod keyscheme;
pub mod keytest_page;
pub mod layout;
pub mod layout_builtin;
pub mod layouts;
pub mod light_page;
pub mod local_save;
pub mod localschemas;
pub mod localsettings_page;
pub mod localstore;
pub mod macro_page;
pub mod macro_read;
pub mod macros;
pub mod mag_live;
pub mod magnetic_page;
pub mod magnetic_status;
pub mod mouse;
pub mod mouse_diagram;
pub mod mouse_guide;
pub mod mouse_magnetic;
pub mod mouse_page;
pub mod model_limits;
pub mod mouse_sleep;
pub mod mousetest_page;
pub mod notice;
pub mod overlay;
pub mod perkey;
pub mod perkey_layer;
pub mod prancheta_import;
pub mod prelude;
pub mod profile_presets;
pub mod qualitative;
pub mod rawinput;
pub mod rawtest_page;
pub mod recoil_page;
pub mod remap_page;
pub mod screen;
pub mod screen_artlib;
pub mod screen_canvas;
pub mod screen_page;
pub mod selection;
pub mod session;
pub mod settings;
pub mod settings_page;
pub mod simulation;
pub mod snapkey_page;
pub mod switch_catalog;
pub mod switch_type;
pub mod sysmenu;
pub mod theme;
pub mod usage;
pub mod wakeup_page;
pub mod widgets;
pub mod wireless_page;
pub mod writeflow;

pub use app::GuiApp;
pub use calibration_page::{CalibrationOutcome, CalibrationPlan};
pub use frame::WritePlan;
pub use macros::{ConfirmedMacro, MacroRow, MacroWritePlan};
pub use magnetic_page::{ConfirmedMagnetic, MagneticPlan};
pub use mouse::{ConfirmedMouse, MousePlan};
pub use recoil_page::{RecoilOutcome, RecoilPlan};
pub use remap_page::{RemapOutcome, RemapPlan};
pub use settings::{ConfirmedSetting, SettingPlan};
