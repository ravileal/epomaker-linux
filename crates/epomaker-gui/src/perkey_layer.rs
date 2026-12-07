//! A camada de cor por tecla do HE65 V2: tabela medida, rascunho e plano.
//!
//! A recusa antiga desta GUI — "o registro não traz o mapa tecla→LED" — está
//! vencida. `royuan_codec::led_map::HE65_V2_SLOTS` é a tabela medida do `0x8A`
//! (58 entradas: 54 teclas do bloco de 65 %, uma macro e três ações de mouse) e
//! o índice do LED **é** o slot do keymap: a camada grava `3 × slot`.
//!
//! # Como uma tecla vira uma tripla
//!
//! O desenho do teclado vem da geometria do fornecedor ([`crate::keygrid::KEYS`],
//! 66 teclas com o uso HID medido pela captura do keymap); a camada fala
//! slots do `0x8A`. As duas tabelas foram medidas por leituras diferentes e os
//! números não coincidem slot a slot — por isso o casamento **não** é o número:
//! é o uso HID, conferido pelo nome. [`led_slot_for_key`] só devolve uma entrada
//! quando as duas fontes concordam no uso **e** no nome (`Digit1` ↔ `1`,
//! `KeyQ` ↔ `Q`, sem tirar nada de fora). Um LED que a tabela mede mas o desenho
//! não tem (a macro e as três ações de mouse) fica fora; uma tecla desenhada
//! que a tabela não mede (Esc, Fn, G, W, T, Z, 8, `\`, `.`, Enter, Alt esquerdo
//! e direito) continua no teclado com a cor do efeito em lavagem, mas não é
//! editável e diz o motivo: [`NO_LED_REASON`].
//!
//! # O plano
//!
//! [`LayerPlan`] monta os sete frames `SAVE_CUSTOM_LAYER` (`0x0C`) com
//! [`royuan_codec::per_key::encode_layer_write`], a partir de uma **base lida**
//! da placa (`LOAD_CUSTOM_LAYER`, `0x8C`). Sem a leitura o plano é recusado:
//! gravar só a tripla da tecla escolhida exige os outros 375 bytes reais, e
//! inventá-los apagaria os LEDs que ninguém tocou.

use std::collections::BTreeMap;
use std::ops::Range;

use royuan_codec::led_map::{self, LedSlot, SlotKind, HE65_V2_SLOTS};
use royuan_codec::per_key::{self, LayerHeader, LAYER_BYTES};
use royuan_codec::{Family, Rgb, REPORT_LEN};

use rust_i18n::t;

use crate::keygrid::GridKey;

/// Por que uma tecla desenhada não pode receber cor própria.
pub const NO_LED_REASON: &str = "esta tecla não tem LED na tabela medida do HE65 V2; sem índice \
                                 medido ela fica com a cor do efeito e não é editável";

/// Localized form of [`NO_LED_REASON`] for screens that draw it.
pub fn no_led_reason_localized() -> String {
    t!("perkey.layer.no_led_reason").into_owned()
}

/// O nome da tecla sem o prefixo do SVG (`Digit1` → `1`, `KeyQ` → `Q`).
pub fn normalised_name(name: &str) -> &str {
    name.strip_prefix("Digit")
        .or_else(|| name.strip_prefix("Key"))
        .unwrap_or(name)
}

/// O rótulo curto que cabe na tecla desenhada. Sem glifo fora da fonte
/// embutida: só ASCII e as palavras que o resto da interface já usa.
///
/// O desenho do cartão de luz segue o original: `Backspace` por extenso, as
/// quatro setas como glifos e a barra de espaço sem texto (a tecla larga se
/// explica pelo tamanho). A fonte proporcional cai para a face do egui quando
/// o subset latino não tem o glifo, então `↑ ↓ ← →` desenham.
pub fn legend(name: &'static str) -> &'static str {
    match name {
        "Escape" => "Esc",
        "Backspace" => "Backspace",
        "CapsLock" => "Caps",
        "ShiftLeft" | "ShiftRight" => "Shift",
        "ControlLeft" => "Ctrl",
        "MetaLeft" => "Win",
        "AltLeft" | "AltRight" => "Alt",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Delete" => "Del",
        "Enter" => "Enter",
        "Space" => "",

        "Tab" => "Tab",
        "Fn" => "Fn",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Minus" => "-",
        "Equal" => "=",
        _ => normalised_name(name),
    }
}

/// O slot da camada medido para uma tecla do desenho.
///
/// `None` quando a tabela do `0x8A` não mede a tecla **ou** quando uso e nome
/// discordam — as duas condições são o casamento, então uma tabela trocada não
/// faz a cor cair na tecla errada em silêncio.
pub fn led_slot_for_key(key: &GridKey) -> Option<&'static LedSlot> {
    // 0x0A é o G na HID e o marcador "especial" do Fn na captura. Sem saber
    // qual dos dois o slot guarda, nenhum dos dois é endereçável.
    if key.usage == 0x0A {
        return None;
    }
    let slot = led_map::slot_for_usage(key.usage)?;
    if slot.kind != SlotKind::Key {
        return None;
    }
    (normalised_name(key.name) == slot.label).then_some(slot)
}

/// A tecla desenhada de um slot medido.
pub fn key_for_led_slot(index: u8) -> Option<&'static GridKey> {
    crate::keygrid::KEYS
        .iter()
        .find(|key| led_slot_for_key(key).is_some_and(|slot| slot.slot == index))
}

/// As teclas do desenho que a tabela medida endereça.
pub fn editable_keys() -> Vec<(&'static GridKey, &'static LedSlot)> {
    crate::keygrid::KEYS
        .iter()
        .filter_map(|key| led_slot_for_key(key).map(|slot| (key, slot)))
        .collect()
}

/// As teclas do desenho que a tabela medida não endereça (o motivo é
/// [`NO_LED_REASON`]), na ordem do desenho.
pub fn keys_without_led() -> Vec<&'static GridKey> {
    crate::keygrid::KEYS
        .iter()
        .filter(|key| led_slot_for_key(key).is_none())
        .collect()
}

/// Os três bytes de uma tripla na camada, se o slot existe e cabe nos 378.
pub fn triple_range(slot: u8) -> Option<Range<usize>> {
    if slot as usize >= per_key::LAYER_KEYS {
        return None;
    }
    led_map::byte_range(slot).filter(|range| range.end <= LAYER_BYTES)
}

/// A entrada medida de um slot, seja tecla, macro ou ação de mouse.
pub fn measured_slot(slot: u8) -> Option<&'static LedSlot> {
    HE65_V2_SLOTS.iter().find(|entry| entry.slot == slot)
}

/// O rascunho da camada: a cor própria de cada LED, por slot medido.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyLayer {
    colours: BTreeMap<u8, [u8; 3]>,
    selected: Option<u8>,
}

impl KeyLayer {
    /// As cores próprias, por slot.
    pub fn colours(&self) -> &BTreeMap<u8, [u8; 3]> {
        &self.colours
    }

    /// Quantos LEDs têm cor própria.
    pub fn len(&self) -> usize {
        self.colours.len()
    }

    /// `true` quando nenhum LED foi pintado.
    pub fn is_empty(&self) -> bool {
        self.colours.is_empty()
    }

    /// A cor de um slot, quando este rascunho a define.
    pub fn colour(&self, slot: u8) -> Option<[u8; 3]> {
        self.colours.get(&slot).copied()
    }

    /// O LED selecionado no teclado.
    pub fn selected(&self) -> Option<u8> {
        self.selected
    }

    /// Seleciona (ou limpa, com `None`) a tecla em edição. Só aceita slot da
    /// tabela medida: um índice que ela não mede não vira seleção.
    pub fn select(&mut self, slot: Option<u8>) -> bool {
        match slot {
            None => {
                self.selected = None;
                true
            }
            Some(slot) => {
                if measured_slot(slot).is_none() || triple_range(slot).is_none() {
                    return false;
                }
                self.selected = Some(slot);
                true
            }
        }
    }

    /// Pinta um LED. `Err(slot)` quando a tabela medida não tem esse índice —
    /// nada é gravado num LED que ninguém mediu.
    pub fn set(&mut self, slot: u8, rgb: [u8; 3]) -> Result<(), u8> {
        if measured_slot(slot).is_none() || triple_range(slot).is_none() {
            return Err(slot);
        }
        self.colours.insert(slot, rgb);
        Ok(())
    }

    /// Devolve um LED à cor do efeito.
    pub fn clear(&mut self, slot: u8) {
        self.colours.remove(&slot);
    }

    /// Devolve todos os LEDs à cor do efeito.
    pub fn clear_all(&mut self) {
        self.colours.clear();
    }

    /// Slots alterados, em ordem — o diff que o diálogo mostra.
    pub fn changed(&self) -> Vec<u8> {
        self.colours.keys().copied().collect()
    }

    /// A camada de 378 bytes: a base lida com as triplas deste rascunho por
    /// cima. A base é obrigatória e é o que impede a escrita de apagar os LEDs
    /// que ninguém tocou.
    pub fn apply(&self, base: &[u8]) -> Result<Vec<u8>, LayerError> {
        if base.len() != LAYER_BYTES {
            return Err(LayerError::WrongBase {
                found: base.len(),
            });
        }
        let mut layer = base.to_vec();
        for (slot, rgb) in &self.colours {
            let range = triple_range(*slot).ok_or(LayerError::UnknownSlot(*slot))?;
            layer[range].copy_from_slice(rgb);
        }
        Ok(layer)
    }
}

/// Por que um plano de camada não existe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerError {
    /// Nenhuma tecla pintada: o plano não tem o que mudar.
    NoKeys,
    /// A camada da placa não foi lida nesta sessão.
    BaseMissing,
    /// A leitura existe mas não tem o tamanho da camada.
    WrongBase { found: usize },
    /// O slot não está na tabela medida.
    UnknownSlot(u8),
    /// O codec recusou paginar ou endereçar a camada.
    Codec(String),
}

impl std::fmt::Display for LayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayerError::NoKeys => {
                write!(f, "{}", t!("perkey.layer.err_no_keys"))
            }
            LayerError::BaseMissing => {
                write!(f, "{}", t!("perkey.layer.err_base_missing"))
            }
            LayerError::WrongBase { found } => write!(
                f,
                "{}",
                t!(
                    "perkey.layer.err_wrong_base",
                    found = found,
                    expected = LAYER_BYTES
                )
            ),
            LayerError::UnknownSlot(slot) => write!(
                f,
                "{}",
                t!("perkey.layer.err_unknown_slot", slot = slot)
            ),
            LayerError::Codec(error) => {
                write!(f, "{}", t!("perkey.layer.err_codec", error = error))
            }
        }
    }
}

/// O plano da camada: sete páginas `0x0C` prontas para o diálogo e o writeflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: Family,
    /// Os 378 bytes que sairiam no fio.
    pub layer: Vec<u8>,
    /// As triplas alteradas e suas cores novas, em ordem de slot.
    pub changed: Vec<(u8, [u8; 3])>,
    /// As sete páginas de 64 bytes do `SAVE_CUSTOM_LAYER`.
    pub frames: Vec<[u8; REPORT_LEN]>,
    pub dry_run: bool,
}

impl LayerPlan {
    /// Monta o plano de uma base lida. `dry_run` não muda o frame: muda só se o
    /// writeflow abre a placa.
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: &str,
        family: Family,
        draft: &KeyLayer,
        base: Option<&[u8]>,
        dry_run: bool,
    ) -> Result<Self, LayerError> {
        if draft.is_empty() {
            return Err(LayerError::NoKeys);
        }
        let base = base.ok_or(LayerError::BaseMissing)?;
        let layer = draft.apply(base)?;
        let frames = per_key::encode_layer_write(family, LayerHeader::for_family(family), 0, &layer)
            .map_err(|error| LayerError::Codec(error.to_string()))?;
        Ok(Self {
            vendor_id,
            product_id,
            model: model.to_string(),
            family,
            layer,
            changed: draft
                .colours()
                .iter()
                .map(|(slot, rgb)| (*slot, *rgb))
                .collect(),
            frames,
            dry_run,
        })
    }

    /// Quantas páginas o frame tem (sempre [`per_key::LAYER_PAGES`]).
    pub fn pages(&self) -> usize {
        self.frames.len()
    }

    /// A primeira página em hex, para o diálogo.
    pub fn first_page_hex(&self) -> String {
        self.frames
            .first()
            .map(|frame| crate::frame::hex(&frame[..]))
            .unwrap_or_default()
    }

    /// O diff em uma linha: `3 teclas · Q, W, E`.
    pub fn changed_line(&self) -> String {
        let names: Vec<&str> = self
            .changed
            .iter()
            .map(|(slot, _)| measured_slot(*slot).map(|entry| entry.label).unwrap_or("—"))
            .collect();
        t!(
            "perkey.layer.changed_line",
            count = self.changed.len(),
            names = names.join(", ")
        )
        .into_owned()
    }

    /// A frase do diálogo e da linha de status.
    pub fn describe(&self) -> String {
        t!(
            "perkey.layer.describe",
            changed = self.changed_line(),
            pages = self.pages(),
            bytes = per_key::PAGE_BYTES,
            last = per_key::LAYER_LAST
        )
        .into_owned()
    }

    /// Os bytes de uma tripla, como o fio os leva.
    pub fn triple_of(&self, slot: u8) -> Option<[u8; 3]> {
        let range = triple_range(slot)?;
        let bytes = self.layer.get(range)?;
        Some([bytes[0], bytes[1], bytes[2]])
    }

    /// A cor de um slot como [`Rgb`], para reusar o codec.
    pub fn rgb_of(&self, slot: u8) -> Option<Rgb> {
        self.triple_of(slot).map(|[r, g, b]| Rgb::new(r, g, b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keygrid::KEYS;

    fn base(fill: u8) -> Vec<u8> {
        vec![fill; LAYER_BYTES]
    }

    /// A tabela medida e a geometria só se casam por uso **e** nome; toda
    /// tecla que casa tem tripla dentro dos 378 bytes.
    #[test]
    fn every_editable_key_maps_to_a_triple_inside_the_layer() {
        let pairs = editable_keys();
        assert_eq!(pairs.len(), 54, "a tabela medida endereça 54 teclas do bloco");
        let mut slots = Vec::new();
        for (key, slot) in &pairs {
            assert_eq!(normalised_name(key.name), slot.label);
            assert_eq!(slot.kind, SlotKind::Key);
            let range = triple_range(slot.slot).expect("tripla na camada");
            assert_eq!(range.len(), 3);
            assert!(range.end <= LAYER_BYTES);
            slots.push(slot.slot);
        }
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), pairs.len(), "dois desenhos no mesmo LED");
    }

    /// Sem casamento por número: o slot do desenho **não** é o índice do LED.
    #[test]
    fn the_join_is_by_usage_and_not_by_raw_index() {
        let q = KEYS.iter().find(|key| key.name == "KeyQ").expect("Q");
        let slot = led_slot_for_key(q).expect("Q medida");
        assert_ne!(slot.slot, q.slot, "os dois espaços de slot não coincidem");
        assert_eq!(key_for_led_slot(slot.slot).map(|key| key.name), Some("KeyQ"));
        // O marcador 0x0A do Fn não vira o G nem o Fn.
        let g = KEYS.iter().find(|key| key.name == "KeyG").expect("G");
        assert!(led_slot_for_key(g).is_none());
        let escaped = KEYS.iter().find(|key| key.name == "Escape").expect("Esc");
        assert!(led_slot_for_key(escaped).is_none());
    }

    #[test]
    fn the_keys_outside_the_measured_table_are_named() {
        let missing: Vec<&str> = keys_without_led().iter().map(|key| key.name).collect();
        assert_eq!(missing.len(), KEYS.len() - 54);
        for expected in ["Escape", "KeyG", "Enter", "KeyW", "KeyT", "KeyZ", "AltLeft"] {
            assert!(missing.contains(&expected), "falta {expected}: {missing:?}");
        }
        assert!(!NO_LED_REASON.contains("slot "), "o motivo é texto de produto");
    }

    #[test]
    fn the_draft_only_paints_measured_leds() {
        let mut draft = KeyLayer::default();
        assert!(draft.is_empty());
        let q = led_slot_for_key(KEYS.iter().find(|key| key.name == "KeyQ").unwrap())
            .unwrap()
            .slot;
        assert_eq!(draft.set(q, [1, 2, 3]), Ok(()));
        assert_eq!(draft.colour(q), Some([1, 2, 3]));
        assert_eq!(draft.len(), 1);
        // 126 é o primeiro slot fora da camada e 4 é um buraco da matriz.
        assert_eq!(draft.set(126, [1, 2, 3]), Err(126));
        assert_eq!(draft.set(4, [1, 2, 3]), Err(4));
        assert!(!draft.select(Some(4)));
        assert!(draft.select(Some(q)));
        assert_eq!(draft.selected(), Some(q));
        draft.clear(q);
        assert!(draft.is_empty());
    }

    /// O plano tem sete páginas e a única tripla alterada é a da tecla.
    #[test]
    fn the_plan_is_seven_pages_with_one_triple_changed() {
        let mut draft = KeyLayer::default();
        let q = led_slot_for_key(KEYS.iter().find(|key| key.name == "KeyQ").unwrap())
            .unwrap()
            .slot;
        draft.set(q, [0xAA, 0xBB, 0xCC]).expect("LED medido");
        let plan = LayerPlan::prepare(0x3151, 0x5030, "HE65 V2", Family::Gen2, &draft, Some(&base(0x11)), true)
            .expect("plano");
        assert_eq!(plan.pages(), per_key::LAYER_PAGES);
        assert_eq!(plan.pages(), 7);
        assert_eq!(plan.frames[0][0], 0x0C, "SAVE_CUSTOM_LAYER");
        assert_eq!(plan.frames.len(), 7);
        let range = triple_range(q).unwrap();
        let mut changed = Vec::new();
        for (index, (before, after)) in base(0x11).iter().zip(plan.layer.iter()).enumerate() {
            if before != after {
                changed.push(index);
            }
        }
        assert_eq!(changed, range.clone().collect::<Vec<_>>(), "só a tripla da tecla mudou");
        assert_eq!(&plan.layer[range.clone()], &[0xAA, 0xBB, 0xCC]);
        assert_eq!(plan.changed, vec![(q, [0xAA, 0xBB, 0xCC])]);
        assert!(plan.describe().contains("7 páginas"));
        // O payload da página 0 é o começo da camada: a tripla do slot q está
        // em 3q, então a página certa também carrega os bytes.
        let page = (range.start / per_key::PAGE_BYTES) as usize;
        let offset = 8 + range.start % per_key::PAGE_BYTES;
        assert_eq!(
            &plan.frames[page][offset..offset + 3],
            &[0xAA, 0xBB, 0xCC],
            "a tripla está no payload da página {page}"
        );
        assert_eq!(plan.triple_of(q), Some([0xAA, 0xBB, 0xCC]));
    }

    #[test]
    fn a_plan_without_a_read_is_refused_instead_of_zeroing_the_rest() {
        let mut draft = KeyLayer::default();
        let q = led_slot_for_key(KEYS.iter().find(|key| key.name == "KeyQ").unwrap())
            .unwrap()
            .slot;
        draft.set(q, [9, 9, 9]).expect("LED medido");
        assert_eq!(
            LayerPlan::prepare(0x3151, 0x5030, "HE65 V2", Family::Gen2, &draft, None, true).err(),
            Some(LayerError::BaseMissing)
        );
        assert_eq!(
            LayerPlan::prepare(0x3151, 0x5030, "HE65 V2", Family::Gen2, &draft, Some(&[0; 10]), true)
                .err(),
            Some(LayerError::WrongBase { found: 10 })
        );
        let empty = KeyLayer::default();
        assert_eq!(
            LayerPlan::prepare(0x3151, 0x5030, "HE65 V2", Family::Gen2, &empty, Some(&base(0)), true)
                .err(),
            Some(LayerError::NoKeys)
        );
    }

    #[test]
    fn an_unmeasured_slot_is_refused_by_the_layer_math() {
        assert_eq!(triple_range(126), None);
        // 4 é um buraco da matriz: tem offset na camada, mas não tem entrada
        // medida, e é a tabela que decide o que é editável.
        assert_eq!(triple_range(4), Some(12..15));
        assert!(measured_slot(4).is_none());
        let slot = measured_slot(80).expect("ação de mouse medida");
        assert_eq!(slot.kind, SlotKind::Mouse);
        assert_eq!(triple_range(80), Some(240..243));
        assert!(measured_slot(4).is_none());
    }
}
