//! Snapshot: todo GET documentado, com o status de cada um.
//!
//! A diferença entre isto e [`epomaker_ops::read_image`] é que a imagem aborta no
//! primeiro erro, enquanto o snapshot **conta** os GETs que não responderam. É
//! esse número que o gate de recusa usa: uma placa que deixa 6 páginas em branco
//! não é uma placa que se pode fotografar, e escrever sem fotografia é o que este
//! binário existe para impedir.
//!
//! Cada região é lida até `1 + retries` vezes. Se ainda faltarem regiões e o
//! número de buracos estiver dentro do limite configurado, uma segunda passada
//! completa é feita — ruído de HID costuma ser transitório, e uma segunda
//! passada é mais barata do que recusar um teclado bom. Buraco que sobrevive às
//! duas passadas é recusa.

use std::time::Instant;

use epomaker_ops::keyboard::lighting_bytes;
use epomaker_ops::{page_count, page_len, Keyboard, Page, PROFILES};
use royuan_codec::{Family, LayerKind, LedParam};

/// Quantas vezes reler e quantos buracos tolerar antes de recusar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Relê a mesma região até `1 + retries` vezes.
    pub retries: u8,
    /// Buracos tolerados depois das passadas. `0` é o padrão: o backup exige o
    /// estado inteiro, então qualquer buraco permanente já é motivo de recusa.
    pub max_unanswered: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            retries: 1,
            max_unanswered: 0,
        }
    }
}

/// O resultado de um GET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GetEntry {
    /// Região legível (`página 3 do perfil 2 (camada Fn)`).
    pub region: String,
    /// Opcode que o GET enviou.
    pub opcode: u8,
    pub answered: bool,
    pub bytes: usize,
    pub expected: usize,
    /// Quantas tentativas esta região custou no total.
    pub attempts: u8,
    pub micros: u64,
    pub error: Option<String>,
}

impl GetEntry {
    fn new(region: String, opcode: u8, expected: usize) -> Self {
        Self {
            region,
            opcode,
            answered: false,
            bytes: 0,
            expected,
            attempts: 0,
            micros: 0,
            error: None,
        }
    }
}

/// Uma página que respondeu, guardada com a identidade dela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPage {
    pub layer: LayerKind,
    pub profile: u8,
    pub page: u8,
    pub bytes: Vec<u8>,
}

impl StoredPage {
    pub fn at(&self) -> Page {
        Page::new(self.layer, self.profile, self.page)
    }
}

/// O estado fotografado: entradas de GET, páginas boas e a imagem canônica.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub entries: Vec<GetEntry>,
    pub pages: Vec<StoredPage>,
    pub lighting: Option<LedParam>,
    /// Imagem na ordem canônica (perfil → camada → página, depois a luz).
    /// Vazia quando falta alguma região.
    pub image: Vec<u8>,
    /// Regiões que não responderam em nenhuma passada.
    pub unanswered: Vec<String>,
    /// Quantas passadas completas foram feitas (1 ou 2).
    pub passes: u8,
    pub micros: u64,
}

impl Snapshot {
    /// `true` quando toda a grade documentada respondeu.
    pub fn complete(&self) -> bool {
        self.unanswered.is_empty() && self.lighting.is_some()
    }

    /// GETs que responderam.
    pub fn answered(&self) -> usize {
        self.entries.iter().filter(|entry| entry.answered).count()
    }

    /// GETs tentados (a grade inteira, mais a luz).
    pub fn gets(&self) -> usize {
        self.entries.len()
    }

    /// Total de tentativas, incluindo as que falharam.
    pub fn attempts(&self) -> usize {
        self.entries.iter().map(|entry| entry.attempts as usize).sum()
    }

    pub fn page(&self, at: Page) -> Option<&[u8]> {
        self.pages
            .iter()
            .find(|page| page.layer == at.layer && page.profile == at.profile && page.page == at.page)
            .map(|page| page.bytes.as_slice())
    }

    /// SHA-256 da imagem canônica (hex). Vazia quando o snapshot está incompleto.
    pub fn sha256(&self) -> String {
        if self.image.is_empty() {
            String::new()
        } else {
            epomaker_backup::hash::sha256_hex(&self.image)
        }
    }

    /// Igualdade byte a byte com a imagem de outro snapshot.
    ///
    /// Compara as imagens **e** a lista de buracos: dois snapshots vazios não
    /// são "iguais", são dois fracassos.
    pub fn same_state(&self, other: &Self) -> bool {
        !self.image.is_empty() && !other.image.is_empty() && self.image == other.image
    }
}

/// Lê a grade inteira e devolve o que respondeu, com o que não respondeu à vista.
pub fn capture<K: Keyboard + ?Sized>(keyboard: &mut K, family: Family, policy: &Policy) -> Snapshot {
    let mut regions: Vec<Page> = Vec::new();
    for profile in 0..PROFILES {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            for page in 0..page_count(family) {
                regions.push(Page::new(layer, profile, page));
            }
        }
    }

    let mut entries: Vec<GetEntry> = regions
        .iter()
        .map(|at| {
            GetEntry::new(
                at.to_string(),
                match at.layer {
                    LayerKind::Base => family.keymap_get(),
                    LayerKind::Fn => family.fn_get(),
                },
                page_len(family, at.page),
            )
        })
        .collect();
    let mut bytes: Vec<Option<Vec<u8>>> = vec![None; regions.len()];
    let mut lighting: Option<LedParam> = None;
    let mut lighting_entry = GetEntry::new("iluminação (GET_LEDPARAM)".to_string(), family.ledparam_get(), 7);
    let started = Instant::now();
    let mut passes: u8 = 0;

    for pass in 0..2u8 {
        passes += 1;
        let mut missing = 0usize;

        for (index, at) in regions.iter().enumerate() {
            if bytes[index].is_some() {
                continue;
            }
            let expected = entries[index].expected;
            read_page(keyboard, *at, expected, policy.retries, &mut entries[index], &mut bytes[index]);
            if bytes[index].is_none() {
                missing += 1;
            }
        }
        if lighting.is_none() {
            read_lighting(keyboard, policy.retries, &mut lighting_entry, &mut lighting);
            if lighting.is_none() {
                missing += 1;
            }
        }

        if missing == 0 {
            break;
        }
        // Recusa cedo quando o buraco já é maior do que o limite: a segunda
        // passada é uma cortesia para ruído transitório, não um laço infinito.
        if pass == 0 && missing > policy.max_unanswered {
            break;
        }
    }

    entries.push(lighting_entry.clone());

    let pages: Vec<StoredPage> = regions
        .iter()
        .zip(bytes.iter())
        .filter_map(|(at, bytes)| {
            bytes.as_ref().map(|bytes| StoredPage {
                layer: at.layer,
                profile: at.profile,
                page: at.page,
                bytes: bytes.clone(),
            })
        })
        .collect();

    let unanswered: Vec<String> = entries
        .iter()
        .filter(|entry| !entry.answered)
        .map(|entry| entry.region.clone())
        .collect();

    let mut image = Vec::new();
    if unanswered.is_empty() {
        if let Some(lighting) = lighting {
            for page in &pages {
                image.extend_from_slice(&page.bytes);
            }
            image.extend_from_slice(&lighting_bytes(lighting, family));
        }
    }

    Snapshot {
        entries,
        pages,
        lighting,
        image,
        unanswered,
        passes,
        micros: started.elapsed().as_micros() as u64,
    }
}

fn read_page<K: Keyboard + ?Sized>(
    keyboard: &mut K,
    at: Page,
    expected: usize,
    retries: u8,
    entry: &mut GetEntry,
    slot: &mut Option<Vec<u8>>,
) {
    let budget = retries.saturating_add(1);
    while entry.attempts < budget {
        entry.attempts += 1;
        let started = Instant::now();
        let result = match at.layer {
            LayerKind::Base => keyboard.read_keymap_page(at),
            LayerKind::Fn => keyboard.read_fn_page(at),
        };
        entry.micros += started.elapsed().as_micros() as u64;
        match result {
            Ok(got) if got.len() == expected => {
                entry.answered = true;
                entry.bytes = got.len();
                entry.error = None;
                *slot = Some(got);
                return;
            }
            Ok(got) => {
                entry.bytes = got.len();
                entry.error = Some(format!("leitura curta: {} de {} bytes", got.len(), expected));
            }
            Err(error) => {
                entry.error = Some(error.to_string());
            }
        }
    }
}

fn read_lighting<K: Keyboard + ?Sized>(
    keyboard: &mut K,
    retries: u8,
    entry: &mut GetEntry,
    slot: &mut Option<LedParam>,
) {
    let budget = retries.saturating_add(1);
    while entry.attempts < budget {
        entry.attempts += 1;
        let started = Instant::now();
        let result = keyboard.read_ledparam();
        entry.micros += started.elapsed().as_micros() as u64;
        match result {
            Ok(value) => {
                entry.answered = true;
                entry.bytes = 7;
                entry.error = None;
                *slot = Some(value);
                return;
            }
            Err(error) => entry.error = Some(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::{Fault, SimulatedKeyboard};

    #[test]
    fn clean_board_answers_every_get_in_one_pass() {
        let mut keyboard = SimulatedKeyboard::new(Family::Yc500);
        let snapshot = capture(&mut keyboard, Family::Yc500, &Policy::default());
        assert!(snapshot.complete());
        assert_eq!(snapshot.gets(), snapshot.answered());
        assert_eq!(snapshot.passes, 1);
        // 8 perfis × 2 camadas × 9 páginas + a luz.
        assert_eq!(snapshot.gets(), 8 * 2 * 9 + 1);
        assert_eq!(snapshot.image.len(), 8 * 2 * 9 * 56 + 7);
    }

    #[test]
    fn a_transient_read_error_is_absorbed_by_the_retry() {
        let mut keyboard = SimulatedKeyboard::new(Family::Yc500);
        keyboard.inject(Fault::ReadError);
        let snapshot = capture(&mut keyboard, Family::Yc500, &Policy::default());
        assert!(snapshot.complete(), "um erro transitório não pode virar buraco");
    }

    #[test]
    fn a_persistent_hole_is_reported_with_its_region() {
        let mut keyboard = SimulatedKeyboard::new(Family::Yc500);
        keyboard.inject(Fault::ReadError);
        keyboard.inject(Fault::ReadError);
        let policy = Policy {
            retries: 1,
            max_unanswered: 0,
        };
        let snapshot = capture(&mut keyboard, Family::Yc500, &policy);
        assert!(!snapshot.complete());
        assert_eq!(snapshot.unanswered.len(), 1);
        assert!(snapshot.image.is_empty());
        assert!(snapshot.unanswered[0].contains("página"));
    }

    #[test]
    fn short_read_is_a_hole_and_not_a_page() {
        let mut keyboard = SimulatedKeyboard::new(Family::Yc500);
        keyboard.inject(Fault::ShortPage);
        keyboard.inject(Fault::ShortPage);
        let snapshot = capture(&mut keyboard, Family::Yc500, &Policy::default());
        assert_eq!(snapshot.unanswered.len(), 1);
        assert!(snapshot
            .entries
            .iter()
            .any(|entry| entry.error.as_deref().is_some_and(|error| error.contains("leitura curta"))));
    }
}
