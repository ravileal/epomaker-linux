//! Captura e persistência do estado completo antes de qualquer escrita.
//!
//! O backup é a única coisa que torna a escrita reversível, então ele é
//! verificado duas vezes: na captura (toda página tem de vir inteira) e em
//! [`crate::apply::apply`] (o arquivo em disco tem de ser exatamente este
//! backup, e o teclado ainda tem de estar nesse estado).

use std::fs;
use std::path::Path;

use royuan_codec::keymap::SLOT_LEN;
use royuan_codec::{Family, KeySlot, LayerKind, LedParam};
use serde::{Deserialize, Serialize};

use crate::error::OpError;
use crate::keyboard::{
    layer_tag, lighting_bytes, page_count, page_len, Keyboard, Page, Slot, PROFILES,
};
use crate::plan::Plan;
use crate::profile::BoardProfile;

/// Versão do formato em disco.
pub const SCHEMA: u32 = 1;

/// Uma página como foi lida.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageDump {
    pub layer: LayerKind,
    pub profile: u8,
    pub page: u8,
    pub bytes: Vec<u8>,
}

impl PageDump {
    pub fn at(&self) -> Page {
        Page::new(self.layer, self.profile, self.page)
    }
}

/// Estado completo: todos os perfis, as duas camadas, todas as páginas, luz.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    pub schema: u32,
    /// Escopo de protocolo usado (slug de variante ou `protocol_id`).
    pub scope: String,
    /// Variante representativa que definiu os opcodes.
    pub variant: String,
    pub family: Family,
    pub note: String,
    pub pages: Vec<PageDump>,
    pub lighting: LedParam,
}

impl Backup {
    /// Lê tudo antes de deixar qualquer escrita acontecer.
    ///
    /// Qualquer leitura que falhe, ou que devolva menos bytes que a página
    /// desta família, aborta a captura: um backup com buraco não é backup.
    pub fn capture<K: Keyboard + ?Sized>(
        keyboard: &mut K,
        profile: &BoardProfile,
        note: &str,
    ) -> Result<Self, OpError> {
        let family = profile.family();
        let mut pages = Vec::with_capacity(PROFILES as usize * 2 * page_count(family) as usize);
        for profile_index in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                for index in 0..page_count(family) {
                    let at = Page::new(layer, profile_index, index);
                    let bytes = match layer {
                        LayerKind::Base => keyboard.read_keymap_page(at),
                        LayerKind::Fn => keyboard.read_fn_page(at),
                    }
                    .map_err(|e| OpError::ReadFailed {
                        region: at.to_string(),
                        reason: e.to_string(),
                    })?;
                    let expected = page_len(family, index);
                    if bytes.len() != expected {
                        return Err(OpError::ShortRead {
                            region: at.to_string(),
                            got: bytes.len(),
                            expected,
                        });
                    }
                    pages.push(PageDump {
                        layer,
                        profile: profile_index,
                        page: index,
                        bytes,
                    });
                }
            }
        }
        let lighting = keyboard.read_ledparam()?;
        Ok(Self {
            schema: SCHEMA,
            scope: profile.scope().to_string(),
            variant: profile.variant().to_string(),
            family,
            note: note.to_string(),
            pages,
            lighting,
        })
    }

    /// Grava em disco e relê para provar que o arquivo existe e é este backup.
    pub fn save(&self, path: &Path) -> Result<(), OpError> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| OpError::Json(e.to_string()))?;
        fs::write(path, &json).map_err(|e| OpError::Io {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;
        let read_back = Self::load(path)?;
        if read_back.digest() != self.digest() {
            return Err(OpError::Io {
                path: path.display().to_string(),
                reason: "o arquivo relido não é o backup gravado".to_string(),
            });
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, OpError> {
        let raw = fs::read(path).map_err(|e| OpError::BackupUnreadable {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;
        serde_json::from_slice(&raw).map_err(|e| OpError::BackupUnreadable {
            path: path.display().to_string(),
            reason: e.to_string(),
        })
    }

    /// Identidade estável do conteúdo (FNV-1a 64 sobre o JSON canônico).
    pub fn digest(&self) -> u64 {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    pub fn page(&self, at: Page) -> Option<&[u8]> {
        self.pages
            .iter()
            .find(|p| p.layer == at.layer && p.profile == at.profile && p.page == at.page)
            .map(|p| p.bytes.as_slice())
    }

    /// Valor de um slot reconstruído a partir das páginas guardadas.
    pub fn slot_value(&self, at: Slot, family: Family) -> Result<KeySlot, OpError> {
        let (page, offset) = at.locate(family)?;
        let bytes = self.page(page).ok_or_else(|| OpError::ShortRead {
            region: page.to_string(),
            got: 0,
            expected: page_len(family, page.page),
        })?;
        let end = offset + SLOT_LEN;
        if bytes.len() < end {
            return Err(OpError::ShortRead {
                region: page.to_string(),
                got: bytes.len(),
                expected: end,
            });
        }
        let mut slot = [0u8; SLOT_LEN];
        slot.copy_from_slice(&bytes[offset..end]);
        Ok(KeySlot::decode(slot))
    }

    /// Imagem canônica do estado guardado: páginas em ordem perfil→camada→página
    /// mais os 7 bytes de luz. É o que se compara byte a byte.
    pub fn image(&self) -> Vec<u8> {
        let mut ordered: Vec<&PageDump> = self.pages.iter().collect();
        ordered.sort_by_key(|p| p.at().key());
        let mut out = Vec::new();
        for page in ordered {
            out.extend_from_slice(&page.bytes);
        }
        out.extend_from_slice(&lighting_bytes(self.lighting, self.family));
        out
    }

    /// Confere que o backup cobre exatamente a grade que este perfil exige.
    pub fn verify_complete(&self, profile: &BoardProfile) -> Result<(), OpError> {
        let family = profile.family();
        if self.family != family {
            return Err(OpError::OpcodeDivergence {
                scope: profile.scope().to_string(),
                detail: format!(
                    "backup é de {} e o perfil fala {}",
                    self.family.name(),
                    family.name()
                ),
            });
        }
        let expected_pages = PROFILES as usize * 2 * page_count(family) as usize;
        if self.pages.len() != expected_pages {
            return Err(OpError::ShortRead {
                region: format!("backup {}", self.scope),
                got: self.pages.len(),
                expected: expected_pages,
            });
        }
        for profile_index in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                for index in 0..page_count(family) {
                    let at = Page::new(layer, profile_index, index);
                    let want = page_len(family, index);
                    match self.page(at) {
                        None => {
                            return Err(OpError::ShortRead {
                                region: at.to_string(),
                                got: 0,
                                expected: want,
                            })
                        }
                        Some(bytes) if bytes.len() != want => {
                            return Err(OpError::ShortRead {
                                region: at.to_string(),
                                got: bytes.len(),
                                expected: want,
                            })
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// O backup com o plano já aplicado: é o estado *esperado* depois da
    /// escrita, e contra ele que a leitura de volta é comparada.
    pub fn patched(&self, plan: &Plan) -> Result<Self, OpError> {
        let mut out = self.clone();
        for (at, value) in plan.slots() {
            let (page, offset) = at.locate(self.family)?;
            let dump = out
                .pages
                .iter_mut()
                .find(|p| p.layer == page.layer && p.profile == page.profile && p.page == page.page)
                .ok_or_else(|| OpError::ShortRead {
                    region: page.to_string(),
                    got: 0,
                    expected: page_len(self.family, page.page),
                })?;
            dump.bytes[offset..offset + SLOT_LEN].copy_from_slice(&value.encode());
        }
        if let Some(lighting) = plan.lighting() {
            out.lighting = lighting;
        }
        Ok(out)
    }

    /// Nome legível da região que contém um offset da imagem canônica.
    pub fn region_at(&self, family: Family, offset: usize) -> String {
        let mut base = 0usize;
        for profile_index in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                for index in 0..page_count(family) {
                    let len = page_len(family, index);
                    if offset < base + len {
                        return Page::new(layer, profile_index, index).to_string();
                    }
                    base += len;
                }
            }
        }
        format!("iluminação (offset {offset})")
    }

    /// Ordem canônica das páginas tocadas por um plano.
    pub fn touched_pages(plan: &Plan, family: Family) -> Result<Vec<Page>, OpError> {
        let mut pages = Vec::new();
        for (at, _) in plan.slots() {
            let (page, _) = at.locate(family)?;
            if !pages.contains(&page) {
                pages.push(page);
            }
        }
        pages.sort_by_key(|p| p.key());
        Ok(pages)
    }

    /// Offset canônico (na imagem) do primeiro byte de uma página.
    pub fn page_offset(family: Family, at: Page) -> usize {
        let mut base = 0usize;
        for profile_index in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                for index in 0..page_count(family) {
                    if profile_index == at.profile
                        && layer_tag(layer) == layer_tag(at.layer)
                        && index == at.page
                    {
                        return base;
                    }
                    base += page_len(family, index);
                }
            }
        }
        base
    }
}
