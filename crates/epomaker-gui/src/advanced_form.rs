//! The "Teclas avançadas" form: layer, target and time in, four bytes out.
//!
//! The vendor's Advanced Key Settings page writes parameterised keycodes —
//! DKS (tap/hold), MT (hold/tap), TGL (layer switch), Fn Lock, Restore Key,
//! System Key and Extended — as one 4-byte slot each. The codec owns the
//! layouts ([`royuan_codec::keycodes::AdvancedKey`]); this module is the form
//! state and the validation in front of it, so the screen never has to spell a
//! byte itself and every refusal is a named variant instead of a loose string.
//!
//! Nothing here sends: [`AdvancedForm::bytes`] yields the slot value, the
//! caller stores it in the selected key's draft through
//! [`crate::usage::UsageCode::Advanced`], and the existing confirmation dialog
//! remains the only path to the board.

use royuan_codec::keycodes::{self, AdvancedKey, KeycodeError, Target};
use rust_i18n::t;

/// Lowest layer index the vendor accepts (its `Switch to layer 1`).
pub(crate) const LAYER_MIN: u32 = 0;
/// Highest layer index (its `Switch to layer 4`).
pub(crate) const LAYER_MAX: u32 = 3;
/// Shortest window/hold the vendor accepts.
pub(crate) const TIME_MIN_MS: u32 = 10;
/// Longest window/hold the vendor accepts.
pub(crate) const TIME_MAX_MS: u32 = 1000;
/// The time field moves in 10 ms steps, like the byte it fills.
pub(crate) const TIME_STEP_MS: u32 = 10;

/// The seven advanced key kinds, in the codec's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdvancedKind {
    Dks,
    Mt,
    Tgl,
    FnLock,
    RestoreKey,
    SystemKey,
    Extended,
}

impl AdvancedKind {
    pub(crate) const ALL: [AdvancedKind; 7] = [
        AdvancedKind::Dks,
        AdvancedKind::Mt,
        AdvancedKind::Tgl,
        AdvancedKind::FnLock,
        AdvancedKind::RestoreKey,
        AdvancedKind::SystemKey,
        AdvancedKind::Extended,
    ];

    /// The canonical pt-BR label. Stable text: the coverage extractor cites
    /// it; the screen draws [`AdvancedKind::label_localized`].
    #[allow(dead_code)]
    pub(crate) fn label(self) -> &'static str {
        match self {
            AdvancedKind::Dks => "DKS (toque + retenção)",
            AdvancedKind::Mt => "MT (hold/tap)",
            AdvancedKind::Tgl => "TGL (troca de camada)",
            AdvancedKind::FnLock => "Fn Lock",
            AdvancedKind::RestoreKey => "Restore Key",
            AdvancedKind::SystemKey => "System Key",
            AdvancedKind::Extended => "Extended (HID estendido)",
        }
    }

    /// Localized form of [`AdvancedKind::label`] for the screen (the
    /// advanced-kind tooltip in keyboard.rs draws this).
    pub(crate) fn label_localized(self) -> String {
        match self {
            AdvancedKind::Dks => t!("editor.advanced.kind.dks").into_owned(),
            AdvancedKind::Mt => t!("editor.advanced.kind.mt").into_owned(),
            AdvancedKind::Tgl => t!("editor.advanced.kind.tgl").into_owned(),
            AdvancedKind::FnLock => t!("editor.advanced.kind.fn_lock").into_owned(),
            AdvancedKind::RestoreKey => t!("editor.advanced.kind.restore_key").into_owned(),
            AdvancedKind::SystemKey => t!("editor.advanced.kind.system_key").into_owned(),
            AdvancedKind::Extended => t!("editor.advanced.kind.extended").into_owned(),
        }
    }

    /// Localized form of [`AdvancedKind::target_hint`] for the field hint.
    pub(crate) fn target_hint_localized(self) -> String {
        match self {
            AdvancedKind::SystemKey => t!("editor.advanced.hint.system").into_owned(),
            AdvancedKind::Extended => t!("editor.advanced.hint.extended").into_owned(),
            _ => t!("editor.advanced.hint.default").into_owned(),
        }
    }

    /// Whether the form shows the layer field.
    pub(crate) fn needs_layer(self) -> bool {
        matches!(
            self,
            AdvancedKind::Dks | AdvancedKind::Mt | AdvancedKind::Tgl
        )
    }

    /// Whether the form shows the target field.
    pub(crate) fn needs_target(self) -> bool {
        matches!(
            self,
            AdvancedKind::Dks
                | AdvancedKind::Mt
                | AdvancedKind::SystemKey
                | AdvancedKind::Extended
        )
    }

    /// Whether the form shows the time field.
    pub(crate) fn needs_time(self) -> bool {
        matches!(self, AdvancedKind::Dks | AdvancedKind::Mt)
    }

    /// What the target field expects, per kind. Canonical pt-BR kept
    /// for the tests; the form draws `target_hint_localized`.
    #[allow(dead_code)]
    pub(crate) fn target_hint(self) -> &'static str {
        match self {
            AdvancedKind::SystemKey => "System Power, System Sleep, System Wake ou 0x81",
            AdvancedKind::Extended => "usage HID (A, Tab…) ou byte 0x04-0xE7",
            _ => "nome do catálogo (A, Fn, Volume Up) ou byte 0x01-0xE7",
        }
    }
}

/// A refusal of the form, typed — the screen prints it, never parses it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AdvancedFormError {
    LayerOutOfRange { value: i64 },
    TimeOutOfRange { value: i64 },
    TimeNotStepped { value: i64 },
    EmptyTarget,
    UnknownTarget(String),
    UnrepresentableTarget(&'static str),
    TargetOutOfRange {
        field: &'static str,
        value: u32,
        range: &'static str,
    },
    Codec(String),
}

impl std::fmt::Display for AdvancedFormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdvancedFormError::LayerOutOfRange { value } => write!(
                f,
                "{}",
                t!(
                    "editor.advanced.err_layer_range",
                    value = value,
                    min = LAYER_MIN,
                    max = LAYER_MAX
                )
            ),
            AdvancedFormError::TimeOutOfRange { value } => write!(
                f,
                "{}",
                t!(
                    "editor.advanced.err_time_range",
                    value = value,
                    min = TIME_MIN_MS,
                    max = TIME_MAX_MS
                )
            ),
            AdvancedFormError::TimeNotStepped { value } => write!(
                f,
                "{}",
                t!(
                    "editor.advanced.err_time_step",
                    value = value,
                    step = TIME_STEP_MS
                )
            ),
            AdvancedFormError::EmptyTarget => {
                write!(f, "{}", t!("editor.advanced.err_empty_target"))
            }
            AdvancedFormError::UnknownTarget(name) => write!(
                f,
                "{}",
                t!(
                    "editor.advanced.err_unknown_target",
                    name = name,
                    count = keycodes::KEYCODES.len()
                )
            ),
            AdvancedFormError::UnrepresentableTarget(name) => write!(
                f,
                "{}",
                t!("editor.advanced.err_unrepresentable", name = name)
            ),
            AdvancedFormError::TargetOutOfRange {
                field,
                value,
                range,
            } => write!(
                f,
                "{}",
                t!(
                    "editor.advanced.err_target_range",
                    value = format!("{value:#04x}"),
                    field = field,
                    range = range
                )
            ),
            AdvancedFormError::Codec(reason) => {
                write!(f, "{}", t!("editor.advanced.err_codec", reason = reason))
            }
        }
    }
}

impl std::error::Error for AdvancedFormError {}

impl From<KeycodeError> for AdvancedFormError {
    fn from(error: KeycodeError) -> Self {
        match error {
            KeycodeError::AdvancedOutOfRange {
                field,
                value,
                range,
            } => AdvancedFormError::TargetOutOfRange {
                field,
                value,
                range,
            },
            KeycodeError::UnrepresentableTarget(name) => {
                AdvancedFormError::UnrepresentableTarget(name)
            }
            other => AdvancedFormError::Codec(other.to_string()),
        }
    }
}

/// The three fields of the form plus the last refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdvancedForm {
    pub(crate) kind: AdvancedKind,
    pub(crate) layer: u32,
    pub(crate) target: String,
    pub(crate) time_ms: u32,
    /// Last refusal, already printed for the screen.
    pub(crate) error: Option<String>,
    /// Last value the form accepted, for the "usar esta tecla" note.
    pub(crate) accepted: Option<[u8; 4]>,
}

impl Default for AdvancedForm {
    fn default() -> Self {
        Self {
            kind: AdvancedKind::Dks,
            layer: 0,
            target: "A".to_string(),
            time_ms: 200,
            error: None,
            accepted: None,
        }
    }
}

impl AdvancedForm {
    /// The descriptor the three fields describe, or a typed refusal.
    pub(crate) fn build(&self) -> Result<AdvancedKey, AdvancedFormError> {
        build_advanced(
            self.kind,
            i64::from(self.layer),
            &self.target,
            i64::from(self.time_ms),
        )
    }

    /// The four bytes the slot will hold.
    pub(crate) fn bytes(&self) -> Result<[u8; 4], AdvancedFormError> {
        self.build()?.encode().map_err(AdvancedFormError::from)
    }

    /// The exact frame the confirmation will send for this profile/slot.
    /// Only the tests ask for the hex string; the dialog builds the plan and the
    /// frame carries its own hex.
    #[cfg(test)]
    pub(crate) fn frame_hex(
        &self,
        profile: u8,
        slot: u8,
    ) -> Result<String, AdvancedFormError> {
        let bytes = self.bytes()?;
        Ok(crate::frame::hex(&crate::frame::slot_frame(
            profile, slot, bytes, true,
        )))
    }

    /// Accept the form: keep the bytes, clear the refusal. A refusal keeps the
    /// previous accepted value out of the draft.
    pub(crate) fn accept(&mut self) -> Result<[u8; 4], AdvancedFormError> {
        match self.bytes() {
            Ok(bytes) => {
                self.error = None;
                self.accepted = Some(bytes);
                Ok(bytes)
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.accepted = None;
                Err(error)
            }
        }
    }
}

/// Build one [`AdvancedKey`] from raw form values.
pub(crate) fn build_advanced(
    kind: AdvancedKind,
    layer: i64,
    target_text: &str,
    time_ms: i64,
) -> Result<AdvancedKey, AdvancedFormError> {
    let layer = check_layer(layer)?;
    match kind {
        AdvancedKind::Tgl => Ok(AdvancedKey::Tgl { layer }),
        AdvancedKind::FnLock => Ok(AdvancedKey::FnLock),
        AdvancedKind::RestoreKey => Ok(AdvancedKey::RestoreKey),
        AdvancedKind::Dks => Ok(AdvancedKey::Dks {
            layer,
            target: resolve_target(kind, target_text)?,
            window_ms: check_time(time_ms)?,
        }),
        AdvancedKind::Mt => Ok(AdvancedKey::Mt {
            layer,
            target: resolve_target(kind, target_text)?,
            hold_ms: check_time(time_ms)?,
        }),
        AdvancedKind::SystemKey => Ok(AdvancedKey::SystemKey {
            code: resolve_target(kind, target_text)?.code(),
        }),
        AdvancedKind::Extended => Ok(AdvancedKey::Extended {
            usage: resolve_target(kind, target_text)?.code(),
        }),
    }
}

fn check_layer(value: i64) -> Result<u8, AdvancedFormError> {
    if (i64::from(LAYER_MIN)..=i64::from(LAYER_MAX)).contains(&value) {
        Ok(value as u8)
    } else {
        Err(AdvancedFormError::LayerOutOfRange { value })
    }
}

fn check_time(value: i64) -> Result<u16, AdvancedFormError> {
    if !(i64::from(TIME_MIN_MS)..=i64::from(TIME_MAX_MS)).contains(&value) {
        return Err(AdvancedFormError::TimeOutOfRange { value });
    }
    if value % i64::from(TIME_STEP_MS) != 0 {
        return Err(AdvancedFormError::TimeNotStepped { value });
    }
    Ok(value as u16)
}

/// The one-byte target: a catalog name first, then a hex byte.
///
/// Name first on purpose: `F1` is a keycode name, not the byte `0xF1` (which
/// is outside every target range). A hex byte is only read when the catalog
/// has no such name.
fn resolve_target(
    kind: AdvancedKind,
    text: &str,
) -> Result<Target, AdvancedFormError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AdvancedFormError::EmptyTarget);
    }
    if let Ok(keycode) = keycodes::lookup(text) {
        let target = match kind {
            AdvancedKind::SystemKey => match keycode.bytes {
                [0x02, code, 0x00, 0x00] => Target::system(code),
                _ => return Err(AdvancedFormError::UnrepresentableTarget(keycode.name)),
            },
            AdvancedKind::Extended => match keycode.bytes {
                [0x00, 0x00, usage, 0x00] => Target::hid(usage),
                _ => return Err(AdvancedFormError::UnrepresentableTarget(keycode.name)),
            },
            _ => Target::from_keycode(keycode),
        };
        return target.map_err(AdvancedFormError::from);
    }
    // O catálogo básico do editor (A, Tab, F1…) é a segunda fonte de nome: a
    // tabela de 126 keycodes só nomeia o vocabulário de firmware, não as
    // usages HID comuns.
    if let Some((label, usage)) = crate::usage::CATALOG.iter().find_map(|option| {
        match option.code {
            crate::usage::UsageCode::Hid(usage) if option.label.eq_ignore_ascii_case(text) => {
                Some((option.label, usage))
            }
            _ => None,
        }
    }) {
        let target = match kind {
            AdvancedKind::SystemKey => {
                return Err(AdvancedFormError::UnrepresentableTarget(label))
            }
            AdvancedKind::Extended => Target::hid(usage),
            _ => Target::new(usage),
        };
        return target.map_err(AdvancedFormError::from);
    }
    let Some(byte) = parse_hex_byte(text) else {
        return Err(AdvancedFormError::UnknownTarget(text.to_string()));
    };
    let target = match kind {
        AdvancedKind::SystemKey => Target::system(byte),
        AdvancedKind::Extended => Target::hid(byte),
        _ => Target::new(byte),
    };
    target.map_err(AdvancedFormError::from)
}

/// `0x41` / `41` → one byte. Anything else is `None`.
fn parse_hex_byte(text: &str) -> Option<u8> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if digits.len() != 2 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u8::from_str_radix(digits, 16).ok()
}

/// Short label of an advanced slot, for the key cap and the slot bar.
pub(crate) fn short_label(bytes: [u8; 4]) -> String {
    match AdvancedKey::decode(bytes) {
        Ok(key) => describe(&key),
        Err(_) => t!(
            "editor.advanced.short_fallback",
            b0 = format!("{:02x}", bytes[0]),
            b1 = format!("{:02x}", bytes[1]),
            b2 = format!("{:02x}", bytes[2]),
            b3 = format!("{:02x}", bytes[3])
        )
        .into_owned(),
    }
}

/// Label with the four bytes, for the editor list and the detail panel.
pub(crate) fn full_label(bytes: [u8; 4]) -> String {
    t!(
        "editor.advanced.full_label",
        label = short_label(bytes),
        b0 = format!("{:02x}", bytes[0]),
        b1 = format!("{:02x}", bytes[1]),
        b2 = format!("{:02x}", bytes[2]),
        b3 = format!("{:02x}", bytes[3])
    )
    .into_owned()
}

fn describe(key: &AdvancedKey) -> String {
    match *key {
        AdvancedKey::Dks {
            layer,
            target,
            window_ms,
        } => t!(
            "editor.advanced.describe_dks",
            layer = layer,
            target = format!("{:#04x}", target.code()),
            window = window_ms
        )
        .into_owned(),
        AdvancedKey::Mt {
            layer,
            target,
            hold_ms,
        } => t!(
            "editor.advanced.describe_mt",
            layer = layer,
            target = format!("{:#04x}", target.code()),
            hold = hold_ms
        )
        .into_owned(),
        AdvancedKey::Tgl { layer } => {
            t!("editor.advanced.describe_tgl", layer = layer).into_owned()
        }
        AdvancedKey::FnLock => "Fn Lock".to_string(),
        AdvancedKey::RestoreKey => "Restore Key".to_string(),
        AdvancedKey::SystemKey { code } => format!("System Key {code:#04x}"),
        AdvancedKey::Extended { usage } => format!("Extended usage {usage:#04x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_variante_monta_os_quatro_bytes_do_codec() {
        let cases = [
            (AdvancedKind::Dks, 0, "A", 200, [0x0B, 0x00, 0x04, 20]),
            (AdvancedKind::Mt, 3, "Fn", 10, [0x0C, 0x03, 0x01, 1]),
            (AdvancedKind::Tgl, 2, "", 0, [0x08, 0x00, 0x04, 2]),
            (AdvancedKind::FnLock, 0, "", 0, [0x0A, 0x0D, 0x00, 0x00]),
            (
                AdvancedKind::RestoreKey,
                0,
                "",
                0,
                [0x0A, 0x02, 0x00, 0x00],
            ),
            (
                AdvancedKind::SystemKey,
                0,
                "System Sleep",
                0,
                [0x02, 0x82, 0x00, 0x00],
            ),
            (
                AdvancedKind::Extended,
                0,
                "Tab",
                0,
                [0x00, 0x00, 0x2B, 0x00],
            ),
        ];
        for (kind, layer, target, time_ms, expected) in cases {
            let key = build_advanced(kind, layer, target, time_ms)
                .unwrap_or_else(|error| panic!("{} recusou: {error}", kind.label()));
            assert_eq!(key.encode().expect("encode"), expected, "{}", kind.label());
        }
    }

    #[test]
    fn fora_de_faixa_e_recusa_tipada_e_nao_byte_inventado() {
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 4, "A", 200).unwrap_err(),
            AdvancedFormError::LayerOutOfRange { value: 4 }
        );
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "A", 5).unwrap_err(),
            AdvancedFormError::TimeOutOfRange { value: 5 }
        );
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "A", 1005).unwrap_err(),
            AdvancedFormError::TimeOutOfRange { value: 1005 }
        );
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "A", 205).unwrap_err(),
            AdvancedFormError::TimeNotStepped { value: 205 }
        );
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "  ", 200).unwrap_err(),
            AdvancedFormError::EmptyTarget
        );
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "nao-existe", 200).unwrap_err(),
            AdvancedFormError::UnknownTarget("nao-existe".to_string())
        );
        // Mission Control (Mac) is a two-usage combo: refused, not truncated.
        assert_eq!(
            build_advanced(AdvancedKind::Dks, 0, "Mission Control (Mac)", 200).unwrap_err(),
            AdvancedFormError::UnrepresentableTarget("Mission Control (Mac)")
        );
        // System Key only takes 0x81-0x83, even when the name is a HID key.
        assert_eq!(
            build_advanced(AdvancedKind::SystemKey, 0, "A", 0).unwrap_err(),
            AdvancedFormError::UnrepresentableTarget("A")
        );
        let refused = build_advanced(AdvancedKind::Extended, 0, "0x00", 0).unwrap_err();
        assert!(refused.to_string().contains("0x04-0xE7"), "{refused}");
    }

    #[test]
    fn nome_do_catalogo_vem_antes_do_byte_em_hexa() {
        // F1 é nome (usage 0x3A), não o byte 0xF1.
        let key = build_advanced(AdvancedKind::Extended, 0, "F1", 0).expect("F1");
        assert_eq!(key.encode().expect("encode"), [0x00, 0x00, 0x3A, 0x00]);
        // 0x41 é byte quando não há nome "0x41".
        let key = build_advanced(AdvancedKind::Dks, 0, "0x41", 10).expect("0x41");
        assert_eq!(key.encode().expect("encode"), [0x0B, 0x00, 0x41, 1]);
        // 0xF1 passa da faixa de alvo e volta tipado.
        let refused = build_advanced(AdvancedKind::Dks, 0, "0xF1", 10).unwrap_err();
        assert!(
            matches!(refused, AdvancedFormError::TargetOutOfRange { field: "target", .. }),
            "{refused:?}"
        );
    }

    #[test]
    fn o_formulario_aceita_e_recusa_sem_deixar_byte_no_rascunho() {
        let mut form = AdvancedForm::default();
        let bytes = form.accept().expect("padrão é válido");
        assert_eq!(bytes, [0x0B, 0x00, 0x04, 20]);
        assert_eq!(form.accepted, Some(bytes));
        assert!(form.error.is_none());

        form.time_ms = 7;
        assert!(form.accept().is_err());
        assert!(form.accepted.is_none());
        assert!(form.error.as_deref().unwrap_or("").contains("7 ms"));

        // A prévia do frame é o mesmo frame do plano de gravação.
        form.time_ms = 200;
        let frame = form.frame_hex(0, 5).expect("frame");
        let expected = crate::frame::hex(&crate::frame::slot_frame(
            0,
            5,
            [0x0B, 0x00, 0x04, 20],
            true,
        ));
        assert_eq!(frame, expected);
    }

    #[test]
    fn os_rotulos_do_slot_descrevem_o_valor_lido() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // The labels are localized now; pin pt-BR (spec 18, rule 7).
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert_eq!(short_label([0x0B, 0x01, 0x05, 10]), "DKS camada 1, alvo 0x05, 100 ms");
        assert_eq!(short_label([0x08, 0x00, 0x04, 3]), "TGL camada 3");
        assert_eq!(short_label([0x0A, 0x0D, 0x00, 0x00]), "Fn Lock");
        assert!(full_label([0x0C, 0x00, 0x04, 20]).contains("0c 00 04 14"));
        // Bytes que não são tecla avançada continuam legíveis, sem pânico.
        assert!(short_label([0x05, 0x01, 0x00, 0x00]).starts_with("avançada"));
    }
}
