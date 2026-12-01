//! O plano de escrita: o que o chamador quer que mude.

use royuan_codec::{KeySlot, LedParam};

use crate::keyboard::Slot;

/// Uma mudança pretendida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanOp {
    /// Grava um slot de keymap (base ou Fn).
    Slot { at: Slot, value: KeySlot },
    /// Troca o estado de iluminação inteiro.
    Lighting(LedParam),
}

/// Lista ordenada de mudanças. Escrever é sempre um [`Plan`], nunca um efeito
/// solto, porque o restore precisa saber exatamente que região tocar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    ops: Vec<PlanOp>,
}

impl Plan {
    pub fn new() -> Self {
        Self { ops: Vec::new() }
    }

    pub fn and_slot(mut self, at: Slot, value: KeySlot) -> Self {
        self.ops.push(PlanOp::Slot { at, value });
        self
    }

    pub fn and_lighting(mut self, value: LedParam) -> Self {
        self.ops.push(PlanOp::Lighting(value));
        self
    }

    pub fn ops(&self) -> &[PlanOp] {
        &self.ops
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn slots(&self) -> impl Iterator<Item = (Slot, KeySlot)> + '_ {
        self.ops.iter().filter_map(|op| match op {
            PlanOp::Slot { at, value } => Some((*at, *value)),
            PlanOp::Lighting(_) => None,
        })
    }

    pub fn lighting(&self) -> Option<LedParam> {
        self.ops.iter().find_map(|op| match op {
            PlanOp::Lighting(v) => Some(*v),
            PlanOp::Slot { .. } => None,
        })
    }
}

/// A região que o plano vai tocar — o que o restore tem de devolver.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    pub slots: Vec<Slot>,
    pub lighting: bool,
}

impl Touched {
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty() && !self.lighting
    }
}
