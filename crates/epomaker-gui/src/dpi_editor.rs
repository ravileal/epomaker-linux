//! Faixa e passo de DPI do **registro do modelo + sensor**, com `dpiStepRanges`.
//!
//! O motor é [`royuan_codec::dpi::DpiSetting`]. A tela antiga prendia o DPI num
//! `50..=12000` fixo e num passo de 50; o fornecedor usa três fatos:
//!
//! * a **faixa** vem do registro (`dpi.min` / `dpi.max`), limitada pelo
//!   register global `50..=52000`;
//! * o **passo base** é `dpi.delt` (default `50`);
//! * o passo de um valor é `base × s`, onde `s` depende do sensor e da posição
//!   do valor na faixa ([`royuan_codec::dpi::Sensor::multiplier`]);
//! * um `dpiStepRanges` do modelo, quando existe, vence dentro do seu balde.
//!
//! Este módulo só traduz registro → [`DpiSetting`] e valida/snap; nenhum frame.

use royuan_codec::dpi::{
    DpiError, DpiSetting, DpiStepRange, Sensor, DPI_DEFAULT_STEP, DPI_GLOBAL_MAX, DPI_GLOBAL_MIN,
};
use rust_i18n::t;

/// O reset de DPI do fornecedor (`重置所有DPI`) reescreve a lista pelo
/// `defaultDPI` do modelo. O nosso registro embarcado não tem esse campo no
/// `ModelConfig`, então a frase abaixo é a declaração única — a mesma que o
/// painel do sensor mostra como "mantido, com motivo".
pub const DPI_DEFAULT_NOT_PUBLISHED: &str =
    "o reset do fornecedor reescreve a lista pelo `defaultDPI` do modelo, e o registro deste \
     par não publica essa lista";

/// O que o reset de DPI fez, ou por que não fez.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DpiReset {
    /// A lista voltou ao `defaultDPI` do modelo, cada estágio validado na
    /// faixa/passo do sensor.
    Applied { stages: Vec<u16> },
    /// Sem lista publicada (ou lista inválida): nada é inventado.
    Declared { reason: String },
}

impl DpiReset {
    pub fn is_applied(&self) -> bool {
        matches!(self, DpiReset::Applied { .. })
    }

    /// A lista `defaultDPI` quando ela existe. `None` é a declaração da
    /// lacuna, não uma lista vazia.
    pub fn stages(&self) -> Option<&[u16]> {
        match self {
            DpiReset::Applied { stages } => Some(stages),
            DpiReset::Declared { .. } => None,
        }
    }

    /// A linha que a tela publica depois do reset.
    pub fn describe(&self) -> String {
        match self {
            DpiReset::Applied { stages } => t!(
                "dpi.reset_applied",
                count = stages.len(),
                stages = stages
                    .iter()
                    .map(|stage| stage.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
                origin = if crate::debug::enabled() {
                    "`defaultDPI` do modelo".to_string()
                } else {
                    t!("dpi.reset_origin_clean").into_owned()
                }
            )
            .into_owned(),
            DpiReset::Declared { reason } => t!("dpi.reset_declared", reason = reason).into_owned(),
        }
    }
}

/// A lista `defaultDPI` que o registro publica para o par.
///
/// Hoje é sempre `None`: o `ModelConfig` do registro embarcado não carrega esse
/// campo (o fornecedor guarda a lista no registro do modelo, fora do
/// `inventory.json`). A função existe para a tela perguntar ao registro — e não
/// escrever a lista na mão — e já tem o tipo do dia em que o campo entrar.
pub fn published_default_dpi(_vendor_id: u16, _product_id: u16) -> Option<Vec<u32>> {
    None
}

/// Aplica o reset só quando a lista publicada existe e cabe na faixa/passo.
///
/// Um estágio fora do passo é recusado com o motivo, sem grampear em silêncio:
/// o vendor reescreve a lista inteira, e uma lista "corrigida" gravaria DPI que
/// o operador não pediu.
pub fn reset_dpi(defaults: Option<&[u32]>, scope: &DpiScope) -> DpiReset {
    let Some(defaults) = defaults else {
        let reason = if crate::debug::enabled() {
            t!("dpi.none_invented", reason = DPI_DEFAULT_NOT_PUBLISHED).into_owned()
        } else {
            t!("dpi.none_invented", reason = t!("dpi.not_published_clean")).into_owned()
        };
        return DpiReset::Declared { reason };
    };
    if defaults.is_empty() {
        return DpiReset::Declared {
            reason: if crate::debug::enabled() {
                "o `defaultDPI` do modelo veio vazio; nada foi aplicado".to_string()
            } else {
                t!("dpi.empty_clean").into_owned()
            },
        };
    }
    let mut stages = Vec::with_capacity(defaults.len());
    for (index, value) in defaults.iter().enumerate() {
        match scope.validate(*value) {
            Ok(_step) => stages.push((*value).min(u32::from(u16::MAX)) as u16),
            Err(error) => {
                return DpiReset::Declared {
                    reason: t!(
                        "dpi.stage_refused",
                        index = index,
                        value = value,
                        error = error.to_string()
                    )
                    .into_owned(),
                }
            }
        }
    }
    DpiReset::Applied { stages }
}

/// Aplica um reset já validado ao bloco em rascunho, preservando a cor de cada
/// estágio que já existia. Devolve quantos estágios entraram; um `Declared`
/// devolve 0 e não toca no bloco.
pub fn apply_reset(block: &mut ch585_codec::dpi::DpiBlock, reset: &DpiReset) -> usize {
    let Some(stages) = reset.stages() else {
        return 0;
    };
    let count = stages.len().min(ch585_codec::dpi::SLOT_COUNT);
    for (index, value) in stages.iter().take(count).enumerate() {
        let rgb = block.slots[index].rgb;
        block.slots[index] = ch585_codec::dpi::DpiSlot::symmetric(*value, rgb);
    }
    for slot in block.slots.iter_mut().skip(count) {
        *slot = ch585_codec::dpi::DpiSlot::default();
    }
    block.count = count as u8;
    block.current = block.current.min(block.count.saturating_sub(1));
    count
}

/// A faixa e o passo efetivos de um mouse, prontos para a tela.
#[derive(Clone, Debug, PartialEq)]
pub struct DpiScope {
    pub setting: DpiSetting,
    /// Quantos baldes `dpiStepRanges` o modelo declarou (para a legenda).
    pub ranges_declared: usize,
    /// O passo base veio do registro (`dpi.delt`) ou do default?
    pub step_from_record: bool,
}

impl DpiScope {
    pub fn min(&self) -> u32 {
        self.setting.min
    }

    pub fn max(&self) -> u32 {
        self.setting.max
    }

    /// O passo que `dpi` usa neste modelo/sensor.
    pub fn step_for(&self, dpi: u32) -> u32 {
        self.setting.step_for(dpi)
    }

    /// O snap do vendor (`round(dpi / step) * step`).
    pub fn snap(&self, dpi: u32) -> u32 {
        self.setting.snap(dpi)
    }

    /// Aceita só o que está na faixa do registro e no passo do sensor/balde.
    pub fn validate(&self, dpi: u32) -> Result<u32, DpiError> {
        self.setting.validate(dpi)
    }

    /// Valida uma lista de estágios, devolvendo o índice do primeiro recusado.
    pub fn validate_stages(&self, stages: &[u16]) -> Result<(), (usize, u32, DpiError)> {
        for (index, stage) in stages.iter().enumerate() {
            if let Err(error) = self.validate(u32::from(*stage)) {
                return Err((index, u32::from(*stage), error));
            }
        }
        Ok(())
    }

    /// Linha da tela: faixa, passo do valor e origem do passo.
    pub fn describe(&self, dpi: u32) -> String {
        let step = self.step_for(dpi);
        let origin = if self.ranges_declared > 0 {
            if crate::debug::enabled() {
                "dpiStepRanges do modelo".to_string()
            } else {
                t!("dpi.origin_ranges_clean").into_owned()
            }
        } else if self.step_from_record {
            t!("dpi.origin_record").into_owned()
        } else {
            t!("dpi.origin_default").into_owned()
        };
        t!(
            "dpi.scope_describe",
            min = self.min(),
            max = self.max(),
            dpi = dpi,
            step = step,
            origin = origin
        )
        .into_owned()
    }
}

/// Traduz o registro do mouse num [`DpiSetting`].
///
/// * `sensor` é o nome que o catálogo declara (`PAW3311`, …); vazio/desconhecido
///   vira [`Sensor::Other`], cujo passo usa o split do registro;
/// * `min`/`max` são `dpi.min`/`dpi.max`; `0` ou fora da faixa global é
///   grampeado para `50`/`52000` em vez de recusar o mouse inteiro;
/// * `base_step` é `dpi.delt`; `0`/ausente cai no default `50`;
/// * `ranges` é `dpiStepRanges`, aceito e sobreposto ao passo base.
pub fn scope_from_record(
    sensor: Option<&str>,
    min: u32,
    max: u32,
    base_step: Option<u32>,
    ranges: Vec<DpiStepRange>,
) -> Result<DpiScope, DpiError> {
    let sensor = match sensor {
        Some(name) if !name.trim().is_empty() => Sensor::parse(name).unwrap_or(Sensor::Other),
        _ => Sensor::Other,
    };
    let min = min.max(DPI_GLOBAL_MIN);
    let max = if max == 0 {
        DPI_GLOBAL_MAX
    } else {
        max.min(DPI_GLOBAL_MAX).max(min)
    };
    let step_from_record = base_step.is_some_and(|step| step > 0);
    let base_step = base_step
        .filter(|step| *step > 0)
        .unwrap_or(DPI_DEFAULT_STEP);
    let mut setting = DpiSetting::new(sensor, min, max, base_step)?;
    setting = setting.with_ranges(ranges)?;
    let ranges_declared = setting.ranges.len();
    Ok(DpiScope {
        setting,
        ranges_declared,
        step_from_record,
    })
}

/// Atalho para o default do fornecedor (`50..=52000`, passo 50) de um sensor.
pub fn default_scope(sensor: Option<&str>) -> DpiScope {
    let sensor = sensor.and_then(Sensor::parse).unwrap_or(Sensor::Other);
    DpiScope {
        setting: DpiSetting::vendor_default(sensor),
        ranges_declared: 0,
        step_from_record: false,
    }
}

/// Os baldes de um `dpiStepRanges` declarado como pares `(min, max, step)`.
///
/// A ordem não importa: [`DpiSetting::with_ranges`] ordena e recusa sobreposição.
pub fn ranges_from_pairs(pairs: &[(u32, u32, u32)]) -> Vec<DpiStepRange> {
    pairs
        .iter()
        .map(|(min, max, step)| DpiStepRange {
            min: *min,
            max: *max,
            step: *step,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faixa_vem_do_registro_e_e_grampeada_no_register_global() {
        let scope = scope_from_record(Some("PAW3311"), 100, 12_000, Some(50), Vec::new()).unwrap();
        assert_eq!(scope.min(), 100);
        assert_eq!(scope.max(), 12_000);
        assert!(scope.step_from_record);
        assert!(scope.validate(99).is_err());
        assert!(scope.validate(12_001).is_err());
        assert!(scope.validate(400).is_ok());

        // Um registro sem faixa (0) cai no teto global, nunca em 0.
        let wide = scope_from_record(None, 0, 0, None, Vec::new()).unwrap();
        assert_eq!(wide.min(), DPI_GLOBAL_MIN);
        assert_eq!(wide.max(), DPI_GLOBAL_MAX);
        // Um registro acima do register global é grampeado.
        let capped = scope_from_record(None, 50, 99_000, Some(50), Vec::new()).unwrap();
        assert_eq!(capped.max(), DPI_GLOBAL_MAX);
    }

    #[test]
    fn o_passo_do_sensor_cresce_com_a_posicao_do_dpi() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let scope = scope_from_record(Some("PAW3311"), 50, 12_000, Some(50), Vec::new()).unwrap();
        assert_eq!(scope.step_for(8_000), 50);
        assert_eq!(scope.step_for(11_000), 100);
        assert_eq!(scope.step_for(12_000), 200);
        assert!(scope.validate(11_050).is_err(), "passo 100");
        assert!(scope.validate(11_000).is_ok());
        assert!(scope.describe(11_000).contains("passo em 11000 = 100"));
    }

    #[test]
    fn dpi_step_ranges_vence_o_passo_base_dentro_do_balde() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ranges = ranges_from_pairs(&[(50, 10_000, 50), (10_000, 52_000, 100)]);
        let scope = scope_from_record(Some("PAW3955"), 50, 40_000, Some(50), ranges).unwrap();
        assert_eq!(scope.ranges_declared, 2);
        assert_eq!(scope.step_for(9_950), 50);
        // 10.000 é o início do segundo balde (o primeiro é [min, max)).
        assert_eq!(scope.step_for(10_000), 100);
        assert!(scope.validate(10_050).is_err());
        assert!(scope.validate(10_100).is_ok());
        crate::debug::pin_for_test(true);
        assert!(scope.describe(10_100).contains("dpiStepRanges"));
        crate::debug::pin_for_test(false);
        let clean = scope.describe(10_100);
        assert!(!clean.contains("dpiStepRanges"), "{clean}");
        crate::debug::unpin_for_test();
    }

    #[test]
    fn baldes_sobrepostos_ou_invertidos_sao_recusados() {
        let overlap = ranges_from_pairs(&[(50, 2_000, 50), (1_500, 3_000, 100)]);
        assert!(matches!(
            scope_from_record(None, 50, 12_000, Some(50), overlap),
            Err(DpiError::OverlappingRanges { .. })
        ));
        let inverted = ranges_from_pairs(&[(3_000, 2_000, 50)]);
        assert!(matches!(
            scope_from_record(None, 50, 12_000, Some(50), inverted),
            Err(DpiError::BadRange { .. })
        ));
    }

    #[test]
    fn snap_arredonda_para_o_passo_do_valor_e_a_lista_de_estagios_e_validada() {
        let scope = scope_from_record(Some("PAW3311"), 50, 12_000, Some(50), Vec::new()).unwrap();
        assert_eq!(scope.snap(11_020), 11_000);
        assert_eq!(scope.snap(11_080), 11_100);
        assert!(scope.validate_stages(&[800, 1_600, 8_000]).is_ok());
        let (index, value, error) = scope.validate_stages(&[800, 11_050]).unwrap_err();
        assert_eq!(index, 1);
        assert_eq!(value, 11_050);
        assert!(matches!(error, DpiError::OffStep { .. }));
    }

    #[test]
    fn o_default_do_fornecedor_aceita_50_e_52000_sem_registro() {
        let scope = default_scope(None);
        assert_eq!(scope.min(), DPI_GLOBAL_MIN);
        assert_eq!(scope.max(), DPI_GLOBAL_MAX);
        assert!(scope.validate(50).is_ok());
        assert!(scope.validate(52_000).is_ok());
        assert!(scope.validate(49).is_err());
    }

    #[test]
    fn the_reset_writes_the_published_stages_and_keeps_each_colour() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let scope = default_scope(Some("PAW3395"));
        let reset = reset_dpi(Some(&[800, 1_600]), &scope);
        let mut block = ch585_codec::dpi::DpiBlock::new();
        block.slots[0] = ch585_codec::dpi::DpiSlot::symmetric(400, [1, 2, 3]);
        let applied = apply_reset(&mut block, &reset);
        assert_eq!(applied, 2);
        assert_eq!(block.count, 2);
        assert_eq!(block.slots[0].x, 800);
        assert_eq!(block.slots[0].rgb, [1, 2, 3]);
        assert_eq!(block.slots[1].x, 1_600);
        let declared = reset_dpi(None, &scope);
        assert_eq!(apply_reset(&mut block, &declared), 0);
        assert_eq!(block.count, 2, "declarar a lacuna não zera o bloco");
    }

    #[test]
    fn dpi_reset_only_applies_a_published_default_list_and_declares_the_hole() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let scope = scope_from_record(Some("PAW3311"), 50, 12_000, Some(50), Vec::new()).unwrap();
        // O registro embarcado não publica `defaultDPI`: declara, não inventa.
        assert!(published_default_dpi(0x3151, 0x503A).is_none());
        crate::debug::pin_for_test(true);
        let declared = reset_dpi(None, &scope);
        assert!(!declared.is_applied());
        assert!(
            declared.describe().contains("defaultDPI"),
            "{}",
            declared.describe()
        );
        crate::debug::unpin_for_test();
        // Lista publicada e válida: aplica os estágios, sem grampear.
        let applied = reset_dpi(Some(&[800, 1_600, 3_200]), &scope);
        assert_eq!(
            applied,
            DpiReset::Applied {
                stages: vec![800, 1_600, 3_200]
            }
        );
        assert!(applied.describe().contains("nada foi enviado"));
        // Fora do passo: recusa com índice e valor, nada aplicado.
        let off = reset_dpi(Some(&[800, 1_675]), &scope);
        assert!(!off.is_applied());
        crate::debug::pin_for_test(true);
        assert!(
            off.describe().contains("defaultDPI[1]"),
            "{}",
            off.describe()
        );
        crate::debug::unpin_for_test();
        crate::debug::pin_for_test(true);
        assert!(reset_dpi(Some(&[]), &scope).describe().contains("vazio"));
        crate::debug::unpin_for_test();
        // Uma única frase sustenta o painel do sensor e o reset.
        assert_eq!(
            crate::mouse_page::sensor_restore_kept_reason(crate::mouse::Field::Dpi),
            DPI_DEFAULT_NOT_PUBLISHED
        );
    }
}
