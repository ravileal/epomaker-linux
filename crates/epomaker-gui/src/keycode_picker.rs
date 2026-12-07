//! O catálogo de keycodes de firmware do editor de teclas.
//!
//! O editor do keymap sempre ofereceu HID básico (usage `0x04..=0xE7`) e as
//! consumer usages de mídia. O fornecedor grava também 116 chaves que só o
//! firmware entende — luz, perfil, troca de dispositivo, mouse, OLED — com o
//! próprio tag no byte 0 do slot. Este módulo expõe as 126 entradas de
//! [`royuan_codec::keycodes`] como catálogo pesquisável, com a faixa de cada
//! categoria e recusa tipada para um código fora dela.
//!
//! Nada aqui inventa valor: a lista é a tabela do codec, byte a byte, e a
//! validação é a mesma [`royuan_codec::keycodes::validate`] que o CLI usa antes
//! de montar o frame.
//!
//! ## O que a busca cobre
//!
//! Nome canônico e apelidos do fornecedor (inclusive os em chinês), sem
//! diferenciar maiúsculas nem espaços. `volume` acha `Volume Up`/`Volume Down`;
//! `鼠标左键` acha `Mouse Left`; `bluetooth` acha as cinco. A ordem é a da
//! tabela (categoria, depois nome), então o resultado não dança entre buscas.

use royuan_codec::keycodes::{self, Category, Keycode, KeycodeError};
use royuan_codec::keymap::KeySlot;

use rust_i18n::t;

use crate::usage::UsageCode;

/// Quantas entradas o catálogo tem — o número que a tela mostra.
pub const CATALOG_LEN: usize = keycodes::KEYCODES.len();

/// The three firmware keys that switch the onboard profile. The keymap editor
/// offers them as a shortcut next to the full catalogue: they are ordinary
/// four-byte firmware keycodes (`0x08` tag), so they go through the same
/// `UsageCode::Keycode` path and the same single-slot write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSwitch {
    /// `Profile+` — `0x08 00 01 00`.
    Up,
    /// `Profile-` — `0x08 00 02 00`.
    Down,
    /// `Profile+ loop` — `0x08 00 03 00`.
    Cycle,
}

impl ProfileSwitch {
    pub const ALL: [ProfileSwitch; 3] =
        [ProfileSwitch::Up, ProfileSwitch::Down, ProfileSwitch::Cycle];

    pub fn label(self) -> &'static str {
        match self {
            ProfileSwitch::Up => "perfil +",
            ProfileSwitch::Down => "perfil −",
            ProfileSwitch::Cycle => "perfil (ciclo)",
        }
    }

    /// Localized form of [`ProfileSwitch::label`] for the screen.
    pub fn label_localized(self) -> String {
        match self {
            ProfileSwitch::Up => t!("picker.profile_up").into_owned(),
            ProfileSwitch::Down => t!("picker.profile_down").into_owned(),
            ProfileSwitch::Cycle => t!("picker.profile_cycle").into_owned(),
        }
    }

    /// The catalogue name, exactly as `royuan_codec::keycodes` publishes it.
    pub fn keycode(self) -> Option<&'static Keycode> {
        let name = match self {
            ProfileSwitch::Up => "Profile+",
            ProfileSwitch::Down => "Profile-",
            ProfileSwitch::Cycle => "Profile+ loop",
        };
        keycodes::lookup(name).ok()
    }

    /// The editor value, or `None` if the catalogue ever drops the name.
    pub fn choice(self) -> Option<UsageCode> {
        self.keycode().map(UsageCode::Keycode)
    }
}
/// The firmware's own Fn key (`0x0A 0x01 0x00 0x00`): a firmware function, not
/// a HID usage. The vendor's key list writes it like any other keycode, but its
/// row is separate from the HID/consumer catalogue, so the editor offers it as
/// its own shortcut instead of hiding it inside the firmware list.
pub fn fn_key() -> Option<&'static Keycode> {
    keycodes::lookup("Fn").ok()
}

/// The editor value for that key.
pub fn fn_choice() -> Option<UsageCode> {
    fn_key().map(UsageCode::Keycode)
}

/// As cinco categorias, na ordem em que a tabela as agrupa.
pub const CATEGORIES: [Category; 5] = [
    Category::Hid,
    Category::System,
    Category::Consumer,
    Category::Mouse,
    Category::Firmware,
];

/// Localized category label for the screen filters.
pub fn category_label_localized(category: Category) -> String {
    match category {
        Category::Hid => t!("picker.category.hid").into_owned(),
        Category::System => t!("picker.category.system").into_owned(),
        Category::Consumer => t!("picker.category.consumer").into_owned(),
        Category::Mouse => t!("picker.category.mouse").into_owned(),
        Category::Firmware => t!("picker.category.firmware").into_owned(),
    }
}

/// Rótulo em PT-BR da categoria, para os filtros da tela.
pub fn category_label(category: Category) -> &'static str {
    match category {
        Category::Hid => "HID",
        Category::System => "sistema",
        Category::Consumer => "consumer",
        Category::Mouse => "mouse",
        Category::Firmware => "firmware",
    }
}

/// A faixa que a categoria aceita, como o codec a imprime.
pub fn category_range(category: Category) -> &'static str {
    category.range()
}

/// A categoria dona do tag no byte 0, quando existe.
pub fn category_of_tag(tag: u8) -> Option<Category> {
    CATEGORIES
        .into_iter()
        .find(|category| category.tags().contains(&tag))
}

/// Busca por nome ou apelido, opcionalmente presa a uma categoria.
///
/// Consulta vazia devolve o catálogo inteiro (filtrado pela categoria), o que
/// deixa a lista navegável sem digitar nada.
pub fn search(query: &str, category: Option<Category>) -> Vec<&'static Keycode> {
    let needle = query.trim().to_lowercase();
    keycodes::KEYCODES
        .iter()
        .filter(|keycode| category.is_none_or(|wanted| keycode.category == wanted))
        .filter(|keycode| {
            needle.is_empty()
                || keycode.name.to_lowercase().contains(&needle)
                || keycode
                    .aliases
                    .iter()
                    .any(|alias| alias.to_lowercase().contains(&needle))
        })
        .collect()
}

/// O que a busca por nome ou por bytes devolveu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Uma entrada nomeada da tabela.
    Named(&'static Keycode),
    /// Bytes válidos que a tabela não nomeia (HID/consumer crus): o slot é
    /// guardado como veio, sem batizar o valor.
    Plain(KeySlot),
}

impl Picked {
    /// Os quatro bytes do slot que este valor grava.
    pub fn bytes(self) -> [u8; 4] {
        match self {
            Picked::Named(keycode) => keycode.bytes,
            Picked::Plain(slot) => slot.encode(),
        }
    }

    /// Rótulo para a lista e para o diálogo de confirmação.
    pub fn label(self) -> String {
        match self {
            Picked::Named(keycode) => keycode.name.to_string(),
            Picked::Plain(slot) => crate::usage::slot_label(slot),
        }
    }

    /// A categoria do tag, quando alguma a possui.
    pub fn category(self) -> Option<Category> {
        category_of_tag(self.bytes()[0])
    }
}

/// Uma recusa do seletor, tipada — nunca uma string solta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickError {
    /// O nome (ou apelido) não existe na tabela.
    UnknownName(String),
    /// Os bytes caem fora da faixa que o tag aceita.
    OutOfRange {
        /// Os quatro bytes recusados.
        bytes: [u8; 4],
        /// O tag do byte 0.
        tag: u8,
        /// O motivo, como o codec o escreve.
        reason: String,
    },
    /// O código numérico do fornecedor não corresponde a nenhuma entrada.
    UnknownValue(u32),
    /// Outra recusa do codec, com a mensagem dele sem reescrita.
    Codec(String),
}

impl std::fmt::Display for PickError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PickError::UnknownName(name) => {
                write!(
                    f,
                    "{}",
                    t!(
                        "picker.error.unknown_name",
                        name = name,
                        count = CATALOG_LEN
                    )
                )
            }
            PickError::OutOfRange { bytes, tag, reason } => {
                let range = category_of_tag(*tag)
                    .map(|category| category_range(category).to_string())
                    .unwrap_or_else(|| t!("picker.error.unknown_tag").into_owned());
                write!(
                    f,
                    "{}",
                    t!(
                        "picker.error.out_of_range",
                        b0 = format!("{:02x}", bytes[0]),
                        b1 = format!("{:02x}", bytes[1]),
                        b2 = format!("{:02x}", bytes[2]),
                        b3 = format!("{:02x}", bytes[3]),
                        reason = reason,
                        tag = format!("{tag:#04x}"),
                        range = range
                    )
                )
            }
            PickError::UnknownValue(value) => write!(
                f,
                "{}",
                t!(
                    "picker.error.unknown_value",
                    value = format!("{value:#010x}")
                )
            ),
            PickError::Codec(reason) => {
                write!(f, "{}", t!("picker.error.codec", reason = reason))
            }
        }
    }
}

impl std::error::Error for PickError {}

impl From<KeycodeError> for PickError {
    fn from(error: KeycodeError) -> Self {
        match error {
            KeycodeError::UnknownName(name) => PickError::UnknownName(name),
            KeycodeError::UnknownValue(value) => PickError::UnknownValue(value),
            KeycodeError::OutOfRange {
                tag,
                b1,
                b2,
                b3,
                reason,
            } => PickError::OutOfRange {
                bytes: [tag, b1, b2, b3],
                tag,
                reason: reason.to_string(),
            },
            // The crate's keycode table also names advanced/parameterised keys;
            // a failure that is not a name and not a byte range keeps the
            // codec's own message instead of being folded into a cousin.
            other => PickError::Codec(other.to_string()),
        }
    }
}

/// Procura uma entrada pelo nome ou apelido.
pub fn pick_name(name: &str) -> Result<Picked, PickError> {
    keycodes::lookup(name)
        .map(Picked::Named)
        .map_err(PickError::from)
}

/// Valida quatro bytes e devolve a entrada nomeada, ou o slot cru quando os
/// bytes são válidos mas o catálogo não lhes dá nome.
pub fn pick_bytes(bytes: [u8; 4]) -> Result<Picked, PickError> {
    keycodes::validate(bytes).map_err(PickError::from)?;
    Ok(match keycodes::by_bytes(bytes) {
        Some(keycode) => Picked::Named(keycode),
        None => Picked::Plain(KeySlot::decode(bytes)),
    })
}

/// O nome que a tabela dá a um slot, quando dá algum.
pub fn name_for_slot(slot: KeySlot) -> Option<&'static Keycode> {
    keycodes::by_bytes(slot.encode())
}

/// Lê um código de 4 bytes em hexa: `0a 01 00 00`, `0a010000` ou com `0x`.
pub fn parse_hex_bytes(text: &str) -> Option<[u8; 4]> {
    let digits: String = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != ':')
        .collect();
    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 4];
    for (index, chunk) in digits.as_bytes().chunks(2).enumerate() {
        bytes[index] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_catalogo_cobre_a_tabela_de_keycodes_nas_cinco_categorias() {
        assert_eq!(CATALOG_LEN, keycodes::KEYCODES.len());
        assert_eq!(search("", None).len(), CATALOG_LEN);
        let counts: Vec<usize> = CATEGORIES
            .iter()
            .map(|category| search("", Some(*category)).len())
            .collect();
        assert_eq!(counts.iter().sum::<usize>(), CATALOG_LEN);
        assert!(
            counts.iter().all(|count| *count > 0),
            "categoria vazia: {counts:?}"
        );
        for category in CATEGORIES {
            assert!(category_of_tag(category.tags()[0]).is_some());
            assert!(!category_range(category).is_empty());
        }
    }

    #[test]
    fn a_busca_por_nome_e_por_apelido_nao_diferencia_caixa_nem_espaco() {
        let volume = search("VOLUME", None);
        let names: Vec<&str> = volume.iter().map(|keycode| keycode.name).collect();
        assert_eq!(names, vec!["Volume Down", "Volume Up"]);

        let chines = search("鼠标左键", None);
        assert_eq!(chines.len(), 1);
        assert_eq!(chines[0].name, "Mouse Left");

        let bluetooth = search("bluetooth", Some(Category::Firmware));
        // Cinco BLUETOOTH1..5 mais o "BT Match" (apelido "Bluetooth pairing").
        assert_eq!(bluetooth.len(), 6);
        assert_eq!(
            bluetooth
                .iter()
                .filter(|keycode| keycode.name.starts_with("BLUETOOTH"))
                .count(),
            5
        );
        assert!(bluetooth.iter().all(|keycode| keycode.tag() == 0x0E));

        // O filtro de categoria não deixa passar entrada de outro tag.
        assert!(search("volume", Some(Category::Mouse)).is_empty());
        // Busca vazia com categoria é a categoria inteira, na ordem da tabela.
        assert_eq!(search(" ", Some(Category::System)).len(), 3);
    }

    #[test]
    fn a_faixa_acompanha_o_tag_e_a_recusa_e_tipada() {
        assert_eq!(
            pick_bytes([0x0A, 0x01, 0x00, 0x00]).expect("Fn"),
            Picked::Named(keycodes::lookup("Fn").unwrap())
        );
        // 0x0A aceita 0x01..=0x18; 0x19 está fora e volta como erro tipado.
        let refused = pick_bytes([0x0A, 0x19, 0x00, 0x00]).unwrap_err();
        match &refused {
            PickError::OutOfRange { bytes, tag, reason } => {
                assert_eq!(*bytes, [0x0A, 0x19, 0x00, 0x00]);
                assert_eq!(*tag, 0x0A);
                assert!(reason.contains("0x01-0x18"), "{reason}");
            }
            other => panic!("esperava OutOfRange, veio {other:?}"),
        }
        let text = refused.to_string();
        assert!(text.contains("Faixa do tag 0x0a"), "{text}");
        assert!(text.contains("0x0A:01-18"), "{text}");

        assert_eq!(
            pick_name("fn").expect("nome minúsculo"),
            Picked::Named(keycodes::lookup("Fn").unwrap())
        );
        assert_eq!(
            pick_name("não existe").unwrap_err(),
            PickError::UnknownName("não existe".to_string())
        );
        // Bytes válidos sem nome no catálogo continuam aceitos, como slot cru.
        let plain = pick_bytes([0x00, 0x00, 0x04, 0x00]).expect("HID A");
        assert_eq!(plain, Picked::Plain(KeySlot::Hid { usage: 0x04 }));
        assert_eq!(plain.bytes(), [0x00, 0x00, 0x04, 0x00]);
    }

    #[test]
    fn the_profile_switch_keys_are_in_the_catalogue_and_encode_their_bytes() {
        for (switch, bytes) in [
            (ProfileSwitch::Up, [0x08, 0x00, 0x01, 0x00]),
            (ProfileSwitch::Down, [0x08, 0x00, 0x02, 0x00]),
            (ProfileSwitch::Cycle, [0x08, 0x00, 0x03, 0x00]),
        ] {
            let keycode = switch.keycode().expect("keycode publicado");
            assert_eq!(keycode.bytes, bytes, "{}", switch.label());
            let choice = switch.choice().expect("escolha do editor");
            assert_eq!(choice.bytes(), bytes);
            // The same value the keymap writer puts in a slot.
            assert_eq!(choice.to_slot().encode(), bytes);
            assert_eq!(choice.short(), keycode.name);
            assert!(switch.label().contains("perfil"));
        }
        assert_eq!(ProfileSwitch::ALL.len(), 3);
    }

    #[test]
    fn o_codigo_de_quatro_bytes_e_lido_em_hexa_e_o_slot_volta_ao_nome() {
        assert_eq!(
            parse_hex_bytes("0a 01 00 00"),
            Some([0x0A, 0x01, 0x00, 0x00])
        );
        assert_eq!(
            parse_hex_bytes("0x0a010000"),
            Some([0x0A, 0x01, 0x00, 0x00])
        );
        assert_eq!(parse_hex_bytes("0a 01 00"), None);
        assert_eq!(parse_hex_bytes("zz 01 00 00"), None);

        let fn_key = keycodes::lookup("Fn").unwrap();
        assert_eq!(name_for_slot(fn_key.slot()).map(|k| k.name), Some("Fn"));
        assert_eq!(
            name_for_slot(KeySlot::Raw([0x0A, 0x19, 0, 0])).map(|k| k.name),
            None
        );
    }
}
