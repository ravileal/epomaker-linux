//! # epomaker-ops
//!
//! Orquestrador de escrita **reversível** para teclados EPOMAKER/ROYUAN.
//!
//! Escrever num teclado ROYUAN é uma operação sem confirmação: o frame de
//! `SET_KEYMATRIX` não tem ACK, o firmware aplica o que chegar, e o mesmo número
//! de opcode pode significar outra coisa em outra família (`0x09` é
//! `SET_KEYMATRIX` no yc500 e `SET_KBOPTION` no gen2). Esta crate não inventa um
//! protocolo novo: ela impõe uma **ordem** em volta do que já existe.
//!
//! ## A invariante
//!
//! ```text
//! t0  Backup::capture     lê todos os perfis, as duas camadas, todas as
//!                         páginas e a iluminação; leitura curta ou falha
//!                         aborta aqui, sem escrever nada
//! t1  Backup::save        grava JSON e relê o arquivo (digest igual ou erro)
//! t2  apply               exige o arquivo em disco e o mesmo digest
//! t3  apply               re-resolve a variante em protocol-variants;
//!                         Ambiguous → erro, nenhum byte escrito
//! t4  apply               compara a tabela do perfil com a do dispositivo;
//!                         família diferente → erro, nenhum byte escrito
//! t5  apply               exige que o teclado esteja no estado do backup
//!                         (ou já no alvo) — senão, backup desatualizado
//! t6  apply               escreve os slots do plano
//! t7  apply               relê cada página tocada + LEDPARAM e compara com o
//!                         backup já corrigido pelo plano
//! t8  apply               divergiu → restore da região tocada, releitura de
//!                         confirmação, e erro nomeando região e byte
//! ```
//!
//! O que o chamador ganha: ou a escrita se aplica e se confirma, ou o teclado
//! volta ao estado do backup e ele recebe um erro que diz exatamente onde a
//! leitura de volta discordou.
//!
//! ## Limites conhecidos
//!
//! Esta crate **não** faz: handshake de identificação de modelo, cadência do
//! relay 2.4 GHz, atualização de firmware e nem backup de macro/userpic. Ver
//! `README.md`.
//!
//! ## Exemplo
//!
//! ```no_run
//! use std::path::Path;
//! use epomaker_ops::{apply, Backup, BoardProfile, Plan, SimulatedKeyboard, Slot};
//! use royuan_codec::{KeySlot, LayerKind};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let profile = BoardProfile::open("yc500")?;
//! let mut keyboard = SimulatedKeyboard::new(profile.family());
//!
//! let backup = Backup::capture(&mut keyboard, &profile, "antes do remap")?;
//! let file = Path::new("/tmp/epomaker-backup.json");
//! backup.save(file)?;
//!
//! let plan = Plan::new().and_slot(
//!     Slot::new(LayerKind::Base, 0, 12),
//!     KeySlot::Hid { usage: 0x04 },
//! );
//! let applied = apply(&mut keyboard, &profile, &plan, &backup, file)?;
//! println!("{} escritas, {} páginas conferidas", applied.writes, applied.pages_verified);
//! # Ok(())
//! # }
//! ```

pub mod apply;
pub mod backup;
pub mod error;
pub mod keyboard;
pub mod plan;
pub mod profile;
pub mod region;
pub mod region_sim;
pub mod sim;

pub use apply::{apply, restore, Applied, Divergence};
pub use backup::{Backup, PageDump, SCHEMA};
pub use error::OpError;
pub use keyboard::{
    check_compatible, layer_tag, page_count, page_len, read_image, wire_shape, Keyboard, Op,
    Opcodes, Page, Shape, Slot, PROFILES,
};
pub use plan::{Plan, PlanOp, Touched};
pub use profile::BoardProfile;
pub use region::{
    diff_region_backups, provider, region_matrix, render_capture_plan, render_restore_plan,
    render_restore_plan_selected, restore_region_backup, restore_region_backup_report,
    restore_region_backup_selected, restore_region_backup_selected_report, specs_for,
    BoardFamily, OpDirection, RegionBackend, RegionBackup, RegionChange, RegionDump, RegionIdentity,
    RegionKind, RegionOpcode, RegionProvider, RegionRestore, RegionRestoreLine, RegionSpec,
    RegionStatus, RestoreReport, FAMILIES, REGIONS,
    REGION_SCHEMA, REGION_SCHEMA_MIN, PER_KEY_NO_LAYOUT, ROYUAN_PER_KEY, royuan_per_key_spec_for_layout,
    royuan_keymap_bytes, royuan_layer_bytes, royuan_layers, royuan_profiles, GEN2_PROFILES,
    GEN2_KEYMAP_LAYERS, GEN2_READ_PAGES, ROYUAN_KEYMAP_GEN2,
    MAGNETIC_PAGES, MAGNETIC_PAGE_BYTES, MAGNETIC_SUBS, ROYUAN_MAGNETIC,
};
pub use region_sim::{RegionFault, RegionSim};
pub use sim::{Fault, SimulatedKeyboard};
