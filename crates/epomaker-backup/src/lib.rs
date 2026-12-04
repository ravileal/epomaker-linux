//! # epomaker-backup
//!
//! Backup versionado + diff semântico + plano de restauração para teclados
//! EPOMAKER, cobrindo as três famílias de protocolo do repo (`royuan-codec`,
//! `via-codec`, `sonix-codec`) com **um** formato de arquivo.
//!
//! ```text
//! EPOMAKER-BACKUP 1                  ← linha de enquadramento: magic + schema
//! { ... corpo JSON ... }             ← identidade, perfis/camadas/slots, macros, luz
//! SHA256 <64 hex>                    ← hash do corpo exato (detecta truncamento)
//! ```
//!
//! O que o crate faz:
//!
//! * [`container::encode`] / [`container::decode`] — grava e lê o arquivo,
//!   confere o hash global e o hash de cada seção, e aplica a migração v0 → v1.
//! * [`diff::diff`] — mudanças semânticas (slot, macro, iluminação, identidade)
//!   em ordem estável, com [resumo](diff::DiffSummary).
//! * [`plan::plan_restore`] — as operações **necessárias**, na ordem segura
//!   (slot a slot, camada inteira, macro, luz, commit no fim), idempotente.
//!
//! O que ele não faz, de propósito: **não abre HID**. O crate não conhece
//! `hidapi`, não tem `unsafe` e não fala com nenhum dispositivo — é formato,
//! comparação e plano. Quem executa o plano é outra camada.
//!
//! ## Exemplo
//!
//! ```
//! use epomaker_backup::{
//!     decode, diff, encode, plan_restore, BackupFile, DeviceIdentity, LayerKind,
//!     ProtocolVariant, RestorePolicy, Slot,
//! };
//!
//! let mut file = BackupFile::new(DeviceIdentity::new(
//!     0x3151,
//!     0x5038,
//!     "EPOMAKER HE108",
//!     ProtocolVariant::RoyuanYc500,
//! ))
//! .with_timestamp(1_700_000_000);
//! file.set_slot(0, LayerKind::Base, 0, Slot::from_hid(0x04)).unwrap();
//!
//! let text = encode(&file).unwrap();
//! let back = decode(&text).unwrap();
//!
//! assert!(diff(&file, &back).is_empty());
//! assert!(plan_restore(&back, &file, &RestorePolicy::strict())
//!     .unwrap()
//!     .is_empty());
//! ```
//!
//! ## Ordem de leitura
//!
//! 1. [`model`] — o que cada campo significa e por que o slot é cru.
//! 2. [`container`] — o enquadramento e a política de integridade.
//! 3. [`migrate`] — a única migração e por que não há downgrade.
//! 4. [`mod@diff`] — as mudanças e a ordem estável.
//! 5. [`mod@plan`] — a ordem de escrita segura e a idempotência.

#![forbid(unsafe_code)]

pub mod container;
pub mod defaults;
pub mod diff;
pub mod error;
pub mod export;
pub mod gif_decode;
pub mod hash;
pub mod image_store;
pub mod layer;
pub mod localstate;
pub mod macro_balance;
pub mod migrate;
pub mod model;
pub mod plan;
pub mod screen_image;
pub mod screen_import;
pub mod slot;

pub use container::{
    decode, decode_bytes, decode_with_report, encode, encode_bytes, DecodeReport, HASH_PREFIX, MAGIC,
};
pub use defaults::{
    BrandDefaults, CatalogueDefaults, FactoryDefaults, LightDefaults, MacroDefaults,
    MagneticDefaults, MouseDpiDefaults, ScreenDefaults, SettingsDefaults, SideLightDefaults,
    SleepDefaults, DEFAULT_FIELDS, SET_IDS,
};
pub use diff::{diff, summarize, Change, ChangeKind, DiffSummary};
pub use error::{Error, Result};
pub use export::{
    export, export_all, export_macros, export_profile, write_create_new, write_export,
};
pub use gif_decode::{GifError, GifFrame, GifImage};
pub use image_store::{
    ImageStore, StoreError, StoredImage, MAX_IMAGE_BYTES, SCREEN_TREE, SHARE_TREE, TREES,
};
pub use layer::{implemented, implemented_items, out_of_scope, LayerItem, Reason, Status};
pub use localstate::{
    DeviceLocalConfig, GunTable, LanguagePref, LocalState, LocalStateError, Preferences, RtStab,
    DEVICES_DIR, LANGUAGE_CODES, MAX_GUN_BULLETS, MAX_RT_STAB_MS,
};
pub use macro_balance::{
    check_all as check_macro_balance, MacroBalanceError, MacroBalanceKind, PRESS_FLAG,
};
pub use migrate::{migrate_to, Migration};
pub use model::{
    BackupFile, DeviceIdentity, ExportScope, Integrity, Layer, LayerKind, LightingEntry,
    LightingState, MacroName, MacroSlot, MagneticKey, MagneticProfile, MagneticSettings, Profile,
    ProtocolVariant, ScreenArtifacts, ScreenAsset, ScreenTree, ValidationIssue, ValidationPolicy,
    ValidationReport, MACRO_MAX_BYTES, MACRO_NAME_MAX_CHARS, MAX_PROFILES, OPTIONAL_SECTIONS,
    SCHEMA_VERSION, SCREEN_NAME_MAX_CHARS, SECTIONS, SLOTS_PER_LAYER,
};
pub use plan::{is_safe_order, plan_restore, Op, RestorePolicy, DEFAULT_PER_KEY_LIMIT};
pub use screen_image::{
    check_file_bytes, check_frame_delay, check_frames, check_geometry, check_layers,
    ImageLimitError, Panel, MAX_FRAMES, MAX_LAYERS, MAX_PIXELS, MAX_SIDE, MEASURED_PANELS,
};
pub use screen_import::{
    check_layer, check_name, decode_frames, load_for_panel, ScreenArt, ScreenDecodeError,
    ScreenFormat, ScreenFrame, MAX_NAME_CHARS,
};
pub use slot::Slot;
