#![allow(unused_imports)]
//! One import surface for every page module.
//!
//! The pages are `impl GuiApp` blocks next to their own state struct; this
//! module keeps their headers identical, so moving a method between pages is
//! a copy, not a hunt for missing `use` lines.

pub(crate) use crate::app::*;
pub(crate) use crate::confirm::{self, confirm_send_label, ConfirmView, Confirmed};
pub(crate) use crate::device::{self, BoardInfo, MouseInfo};
pub(crate) use crate::fnpage;
pub(crate) use crate::frame::{self, Outcome, WritePlan};
pub(crate) use crate::gates::{self, gate_idle, gate_layer, gate_macro_source, gate_write, Refusal};
pub(crate) use crate::keygrid::{self, KeyLook, KeyVisual, Metrics};
pub(crate) use crate::layout;
pub(crate) use crate::macros::{self, MacroDraft, MacroOutcome, MacroRow, MacroWritePlan};
pub(crate) use crate::mouse::{
    self, Field, MouseContext, MouseEdit, MouseOutcome, MousePlan, MouseSnapshot, MouseValue,
    DPI_PALETTE,
};
pub(crate) use crate::screen::{
    self, CancelToken, Control, LoadedImage, PixelFormat, ScreenLanguage, ScreenOutcome, ScreenPanel,
    ScreenPlan, SimpleCommand,
};
pub(crate) use crate::session::{self, BackupSummary, FnReadResult, MacroReadReport, RestorePreview};
pub(crate) use crate::settings::{
    self, SettingKnob, SettingOutcome, SettingPlan, SettingValue, SettingsSnapshot,
};
pub(crate) use crate::theme::Theme;
pub(crate) use crate::usage::{self, UsageCode};
pub(crate) use crate::widgets::{self, Icon, PillTone};
pub(crate) use crate::writeflow::{self, Verdict};

pub(crate) use ch585_codec::dpi::{DpiBlock, DpiSlot, SLOT_COUNT as DPI_SLOTS};
pub(crate) use ch585_codec::performance::KeyResponse;
pub(crate) use ch585_codec::receiver_led::ReceiverLed;
pub(crate) use ch585_codec::report_rate::PollingRate;
pub(crate) use ch585_codec::sensor::SensorProfile;
pub(crate) use eframe::egui;
pub(crate) use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};
pub(crate) use epomaker_ops::{RegionRestore, RestoreReport};
pub(crate) use royuan_codec::keymap::KeySlot;
pub(crate) use royuan_codec::macro_edit::{Macro, MacroBlock};
pub(crate) use royuan_codec::read::{KbOption, SleepTime};
pub(crate) use royuan_codec::Os;
pub(crate) use std::path::PathBuf;
pub(crate) use std::sync::mpsc::{channel, Receiver, TryRecvError};
pub(crate) use std::time::Duration;
