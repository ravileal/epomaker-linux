//! O orquestrador: a ordem exata que torna a escrita reversível.
//!
//! Nada aqui abre dispositivo. O que esta função faz é *coordenar* — e a ordem
//! é a invariante: backup em disco → variante resolvida → escrita → leitura de
//! volta → comparação → restore + erro nomeado.

use std::fmt;
use std::path::Path;

use royuan_codec::{Family, LayerKind};

use crate::backup::Backup;
use crate::error::OpError;
use crate::keyboard::{
    check_compatible, layer_tag, lighting_bytes, read_image, Keyboard, Page, Slot,
};
use crate::plan::{Plan, Touched};
use crate::profile::BoardProfile;

/// Um ponto onde a leitura de volta discordou do esperado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    pub region: String,
    pub expected: Vec<u8>,
    pub got: Vec<u8>,
}

impl Divergence {
    pub fn first_diff(&self) -> Option<usize> {
        first_diff(&self.expected, &self.got)
    }

    /// Frase curta que nomeia a região e o primeiro byte que divergiu.
    pub fn describe(&self) -> String {
        match self.first_diff() {
            None => format!("{}: idêntico", self.region),
            Some(index) => {
                let expected = self.expected.get(index).copied();
                let got = self.got.get(index).copied();
                let count = self
                    .expected
                    .iter()
                    .zip(self.got.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                format!(
                    "{}: {} byte(s) diferentes, primeiro no offset {} (esperado {}, lido {})",
                    self.region,
                    count.max(1),
                    index,
                    expected
                        .map(|b| format!("{b:#04x}"))
                        .unwrap_or_else(|| "fim".to_string()),
                    got.map(|b| format!("{b:#04x}"))
                        .unwrap_or_else(|| "fim".to_string())
                )
            }
        }
    }
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.describe())
    }
}

/// O que uma escrita bem-sucedida produziu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Escritas enviadas ao dispositivo.
    pub writes: usize,
    /// Slots tocados.
    pub slots: usize,
    /// Páginas relidas e conferidas.
    pub pages_verified: usize,
    /// Se a iluminação fez parte do plano.
    pub lighting: bool,
}

/// Devolve a região tocada ao estado do backup e **confere** a devolução.
///
/// Idempotente por construção: os valores escritos vêm sempre do backup, então
/// repetir não muda mais nada.
pub fn restore<K: Keyboard>(
    keyboard: &mut K,
    profile: &BoardProfile,
    backup: &Backup,
    touched: &Touched,
) -> Result<usize, OpError> {
    let family = profile.family();
    let mut writes = 0usize;

    let mut slots = touched.slots.clone();
    slots.sort_by_key(|s| (s.profile, layer_tag(s.layer), s.slot));
    slots.dedup();

    for at in &slots {
        let value = backup.slot_value(*at, family)?;
        keyboard
            .write_keymap_slot(*at, value)
            .map_err(|e| OpError::RestoreFailed {
                region: at.to_string(),
                reason: e.to_string(),
            })?;
        writes += 1;
    }
    if touched.lighting {
        keyboard
            .write_ledparam(backup.lighting)
            .map_err(|e| OpError::RestoreFailed {
                region: "iluminação".to_string(),
                reason: e.to_string(),
            })?;
        writes += 1;
    }

    for page in pages_of(&slots, family)? {
        let got = read_page(keyboard, page)?;
        let want = backup.page(page).ok_or_else(|| OpError::RestoreFailed {
            region: page.to_string(),
            reason: "página ausente no backup".to_string(),
        })?;
        if got != want {
            return Err(OpError::RestoreFailed {
                region: page.to_string(),
                reason: Divergence {
                    region: page.to_string(),
                    expected: want.to_vec(),
                    got,
                }
                .describe(),
            });
        }
    }
    if touched.lighting {
        let got = keyboard.read_ledparam()?;
        if got != backup.lighting {
            return Err(OpError::RestoreFailed {
                region: "iluminação".to_string(),
                reason: "LEDPARAM não voltou ao valor do backup".to_string(),
            });
        }
    }
    Ok(writes)
}

/// Aplica o plano **somente** com backup verificado, e desfaz em caso de
/// divergência.
///
/// Ordem (violá-la é o bug que esta crate existe para prevenir):
/// 1. o arquivo de backup existe e é exatamente este backup;
/// 2. o backup cobre toda a grade de páginas desta família;
/// 3. a variante de protocolo resolve de novo, e não é ambígua;
/// 4. o perfil fala a mesma tabela de opcodes do dispositivo;
/// 5. todo slot do plano é endereçável nesta família;
/// 6. o teclado está no estado do backup (ou já no alvo);
/// 7. escreve;
/// 8. relê e compara;
/// 9. ao divergir: restaura a região tocada, confere a restauração e devolve um
///    erro que nomeia a região e o byte.
pub fn apply<K: Keyboard>(
    keyboard: &mut K,
    profile: &BoardProfile,
    plan: &Plan,
    backup: &Backup,
    backup_file: &Path,
) -> Result<Applied, OpError> {
    if plan.is_empty() {
        return Err(OpError::Transport(
            "plano vazio: nada a escrever, nada a arriscar".to_string(),
        ));
    }

    // 1. backup obrigatório, e o arquivo tem de ser este backup
    if !backup_file.exists() {
        return Err(OpError::BackupMissing {
            path: backup_file.display().to_string(),
        });
    }
    let on_disk = Backup::load(backup_file)?;
    if on_disk.digest() != backup.digest() {
        return Err(OpError::BackupDiffers {
            path: backup_file.display().to_string(),
            on_disk: on_disk.digest(),
            in_memory: backup.digest(),
        });
    }

    // 2. backup inteiro
    backup.verify_complete(profile)?;

    // 3. variante de protocolo: resolvida de novo, ambígua é recusa
    profile.recheck()?;

    // 4. o dispositivo tem de falar a mesma tabela
    let device_family = keyboard.family();
    check_compatible(profile, &device_family)?;

    // 5. plano endereçável
    let family = profile.family();
    let mut touched = Touched::default();
    for (at, _) in plan.slots() {
        at.locate(family)?;
        touched.slots.push(at);
    }
    touched.lighting = plan.lighting().is_some();
    let target = backup.patched(plan)?;

    // 6. estado de partida: o do backup, ou já o alvo (repetir é seguro)
    let pre = read_image(keyboard, family)?;
    let backup_image = backup.image();
    if pre != backup_image && pre != target.image() {
        let offset = first_diff(&pre, &backup_image).unwrap_or(0);
        return Err(OpError::BackupStale {
            region: backup.region_at(family, offset),
        });
    }

    // 7. escreve
    let mut writes = 0usize;
    for (at, value) in plan.slots() {
        keyboard
            .write_keymap_slot(at, value)
            .map_err(|e| OpError::WriteFailed {
                region: at.to_string(),
                reason: e.to_string(),
            })?;
        writes += 1;
    }
    if let Some(lighting) = plan.lighting() {
        keyboard
            .write_ledparam(lighting)
            .map_err(|e| OpError::WriteFailed {
                region: "iluminação".to_string(),
                reason: e.to_string(),
            })?;
        writes += 1;
    }

    // 8. relê e compara
    let mut divergences = Vec::new();
    let pages = Backup::touched_pages(plan, family)?;
    for page in &pages {
        let got = read_page(keyboard, *page)?;
        let want = target.page(*page).ok_or_else(|| OpError::ReadFailed {
            region: page.to_string(),
            reason: "página ausente no alvo".to_string(),
        })?;
        if got.as_slice() != want {
            divergences.push(Divergence {
                region: page.to_string(),
                expected: want.to_vec(),
                got,
            });
        }
    }
    if plan.lighting().is_some() {
        let got = keyboard.read_ledparam()?;
        if got != target.lighting {
            divergences.push(Divergence {
                region: "iluminação".to_string(),
                expected: lighting_bytes(target.lighting, family).to_vec(),
                got: lighting_bytes(got, family).to_vec(),
            });
        }
    }

    // 9. divergiu: restaura a região tocada e nomeia o que divergiu
    if !divergences.is_empty() {
        let summary = divergences
            .iter()
            .map(|d| d.describe())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(match restore(keyboard, profile, backup, &touched) {
            Ok(undone) => OpError::Diverged {
                divergences: summary,
                restored: true,
                writes_undone: undone,
                restore_error: None,
            },
            Err(e) => OpError::Diverged {
                divergences: summary,
                restored: false,
                writes_undone: 0,
                restore_error: Some(e.to_string()),
            },
        });
    }

    Ok(Applied {
        writes,
        slots: touched.slots.len(),
        pages_verified: pages.len(),
        lighting: touched.lighting,
    })
}

fn read_page<K: Keyboard>(keyboard: &mut K, page: Page) -> Result<Vec<u8>, OpError> {
    let got = match page.layer {
        LayerKind::Base => keyboard.read_keymap_page(page),
        LayerKind::Fn => keyboard.read_fn_page(page),
    }
    .map_err(|e| OpError::ReadFailed {
        region: page.to_string(),
        reason: e.to_string(),
    })?;
    Ok(got)
}

fn pages_of(slots: &[Slot], family: Family) -> Result<Vec<Page>, OpError> {
    let mut pages: Vec<Page> = Vec::new();
    for at in slots {
        let (page, _) = at.locate(family)?;
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    pages.sort_by_key(|p| p.key());
    Ok(pages)
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}
