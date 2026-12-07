//! Os limites que o bloco do modelo publica, em um lugar só.
//!
//! O registro resolve um par USB para vários modelos — cinco compartilham
//! `3151:5030` — e cada um traz o seu próprio bloco de configuração no app do
//! fornecedor. Três números desse bloco decidem o que a tela pode oferecer, e
//! nenhum deles é um valor de fio que dê para ler da placa: eles são do modelo,
//! não do aparelho.
//!
//! * `keyDebounceMax` — teto do controle de debounce (`10` no bloco 240×240
//!   OLED). O app do fornecedor limita o slider a esse número, não a 255.
//! * `profileCount` — quantos perfis onboard existem (`3` no mesmo bloco). A
//!   régua não oferece um perfil que o modelo não tem.
//! * `systemSwitchPhysicalOnly` / `supportSystemSwitch` — a troca Win/Mac por
//!   software está desligada nesse bloco: quem troca é o atalho Fn do teclado.
//!
//! A tabela é curta de propósito e cita a origem. Um par fora dela devolve
//! `None`, e a tela volta ao que o registro publica em vez de herdar o limite de
//! outro modelo.

use rust_i18n::t;

/// Os limites do modelo, com a linha de origem que a tela cita no diagnóstico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelLimits {
    pub vendor_id: u16,
    pub product_id: u16,
    /// `otherSettingsConfig.keyDebounceMax`.
    pub key_debounce_max: u8,
    /// `keyMappingConfig.profileCount`.
    pub profile_count: u8,
    /// `keyMappingConfig.supportSystemSwitch`: falso quando o modelo só troca
    /// de SO pelo atalho físico.
    pub system_switch: bool,
    /// Onde o bloco está no app do fornecedor.
    pub source: &'static str,
}

impl ModelLimits {
    /// O teto do debounce como faixa do controle: `1..=max`. Zero nunca é um
    /// debounce válido no fio.
    pub fn debounce_range(&self) -> std::ops::RangeInclusive<u8> {
        1..=self.key_debounce_max.max(1)
    }

    /// A frase que acompanha a troca de SO quando o modelo não aceita fazê-la
    /// por software: o caminho que existe é o atalho do próprio teclado.
    pub const SYSTEM_SWITCH_PHYSICAL_HINT: &str = "este modelo troca Win/Mac pelo \
        atalho Fn do próprio teclado; a troca por software não está disponível";

    /// [`ModelLimits::SYSTEM_SWITCH_PHYSICAL_HINT`] in the current locale.
    pub fn system_switch_hint_localized() -> String {
        t!("model_limits.system_switch_hint").into_owned()
    }

    /// A frase do teto, quando o valor pedido passa dele.
    pub fn debounce_ceiling_line(&self) -> String {
        t!("model_limits.debounce_ceiling", max = self.key_debounce_max).into_owned()
    }

    /// The source line in the current locale. The table holds one known
    /// block; an unknown source text passes through untouched.
    pub fn source_localized(&self) -> String {
        if self.source == "bloco do modelo OLED 240 por 240 do app do fornecedor" {
            t!("model_limits.source_oled").into_owned()
        } else {
            self.source.to_string()
        }
    }
}

/// O bloco 240×240 OLED do HE65 V2 (`3151:5030`) no app do fornecedor:
/// `keyDebounceMax = 10`, `profileCount = 3` e `systemSwitchPhysicalOnly = !0`.
pub const HE65_V2_OLED: ModelLimits = ModelLimits {
    vendor_id: 0x3151,
    product_id: 0x5030,
    key_debounce_max: 10,
    profile_count: 3,
    system_switch: false,
    source: "bloco do modelo OLED 240 por 240 do app do fornecedor",
};

/// Todo bloco de modelo que esta GUI conhece.
pub const LIMITS: &[ModelLimits] = &[HE65_V2_OLED];

/// Os limites do par, quando o bloco do modelo é conhecido.
pub fn for_pair(vendor_id: u16, product_id: u16) -> Option<&'static ModelLimits> {
    LIMITS
        .iter()
        .find(|limits| limits.vendor_id == vendor_id && limits.product_id == product_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_he65_block_publishes_ten_ms_and_three_profiles() {
        let limits = for_pair(0x3151, 0x5030).expect("o par da bancada tem bloco");
        assert_eq!(limits.key_debounce_max, 10);
        assert_eq!(limits.profile_count, 3);
        assert!(!limits.system_switch, "o HE65 V2 só troca de SO pelo Fn");
        assert_eq!(limits.debounce_range(), 1..=10);
        assert!(limits.debounce_ceiling_line().contains("10 ms"));
        assert!(ModelLimits::SYSTEM_SWITCH_PHYSICAL_HINT.contains("Fn"));
    }

    #[test]
    fn an_unknown_pair_gets_no_borrowed_limit() {
        assert!(for_pair(0x1234, 0x0001).is_none());
    }

    #[test]
    fn the_source_names_the_model_block() {
        let limits = for_pair(0x3151, 0x5030).unwrap();
        assert!(limits.source.contains("modelo"));
        assert!(!limits.source.contains("0x"));
    }
}
