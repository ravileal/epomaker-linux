//! DPI: bloco de 8 slots em 56 bytes a partir do índice 8.
//!
//! Leiaute lido de `bA`/`xA` (`re/vendor/bundle.pretty.js:74848` e `:74872`):
//!
//! ```text
//! byte 0    eco do opcode (GET_SENSOR_DPI 0x90 / SET_SENSOR_DPI 0x10)
//! byte 1    perfil (no SET; no GET o vendor ignora)
//! byte 2    slot atual (0..=7)
//! byte 3    quantidade de slots ativos (1..=8)
//! bytes 4..8 no SET: 4..6 zero, 7 = checksum
//! bytes 8..24   X de cada slot, u16 LE   (8 + 2i)
//! bytes 24..40  Y de cada slot, u16 LE   (24 + 2i)
//! bytes 40..64  RGB de cada slot         (40 + 3i)
//! ```
//!
//! `bA` lê exatamente esses offsets (`_A = 8`, `vA = 24`, `yA = 40` em
//! `re/vendor/bundle.pretty.js:74844`), e `xA` escreve os mesmos.

use crate::error::Error;
use crate::frame::{Frame, Report, BODY_OFFSET, MAX_BODY_LEN, REPORT_LEN};
use crate::opcodes::Opcode;

/// Slots no bloco: `for (let e = 0; e < 8; e++)` — `bundle.pretty.js:74850`.
pub const SLOT_COUNT: usize = 8;

/// Índice do primeiro X dentro do bloco de corpo.
const X_OFFSET: usize = 0;
/// Índice do primeiro Y dentro do bloco de corpo: 24 - 8.
const Y_OFFSET: usize = 16;
/// Índice do primeiro RGB dentro do bloco de corpo: 40 - 8.
const RGB_OFFSET: usize = 32;

/// Faixa de DPI de um modelo. `Ck` (EPOMAKER Click) usa 50..12000 passo 50
/// (`re/vendor/bundle.pretty.js:72582`); EM3 usa 32000, EM5 16000, EM5 PRO
/// 40000 — por isso a faixa é parâmetro, não constante.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DpiRange {
    pub min: u16,
    pub max: u16,
    pub step: u16,
}

impl DpiRange {
    /// Faixa do EPOMAKER Click / Click Lite (`bundle.pretty.js:72582`).
    pub const CH585_CLICK: DpiRange = DpiRange {
        min: 50,
        max: 12_000,
        step: 50,
    };

    /// Valida um valor contra a faixa e o passo.
    pub fn validate(&self, value: u16) -> Result<(), Error> {
        if value < self.min || value > self.max {
            return Err(Error::DpiOutOfRange {
                value,
                min: self.min,
                max: self.max,
            });
        }
        if self.step != 0 && !value.is_multiple_of(self.step) {
            return Err(Error::DpiStep {
                value,
                step: self.step,
            });
        }
        Ok(())
    }
}

/// Um slot de DPI.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct DpiSlot {
    /// Eixo X (o vendor grava o mesmo valor em X e Y).
    pub x: u16,
    /// Eixo Y.
    pub y: u16,
    /// Cor do slot na UI do vendor (não é LED do mouse).
    pub rgb: [u8; 3],
}

impl DpiSlot {
    /// Slot simétrico (X == Y), que é o que a UI do vendor envia.
    pub fn symmetric(dpi: u16, rgb: [u8; 3]) -> DpiSlot {
        DpiSlot {
            x: dpi,
            y: dpi,
            rgb,
        }
    }

    /// `true` quando o slot não é usado (zeros).
    pub fn is_empty(&self) -> bool {
        self.x == 0 && self.y == 0 && self.rgb == [0, 0, 0]
    }
}

/// O bloco completo: slot atual, quantidade e 8 slots.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DpiBlock {
    /// Slot selecionado, 0..=7 (`t[2] = SA(e.currentDpi, 0, 7)`).
    pub current: u8,
    /// Quantos slots estão ativos, 1..=8 (`t[3] = SA(e.dpiMax, 1, 8)`).
    pub count: u8,
    /// Os oito slots; os que excedem `count` devem ficar zerados.
    pub slots: [DpiSlot; SLOT_COUNT],
}

impl DpiBlock {
    /// Bloco vazio com um slot ativo.
    pub fn new() -> DpiBlock {
        DpiBlock {
            current: 0,
            count: 1,
            slots: [DpiSlot::default(); SLOT_COUNT],
        }
    }

    /// "Reset DPI" como o vendor o faz: reescreve o bloco com
    /// `dpiConfig.resetValues`, preservando slot desligado e o slot atual.
    ///
    /// O algoritmo está na tela de ponteiro (`re/vendor/bundle.pretty.js:
    /// 149812-149870`):
    ///
    /// 1. `resetValues` só vale se tiver exatamente `dpiMax` entradas e todas
    ///    couberem na faixa do modelo (`ce`, `:149812-149820`).
    /// 2. Lê o bloco atual e, para cada slot `t < dpiMax`, mantém o slot quando
    ///    ele está vazio **e** não é o slot atual, ou quando não há valor de
    ///    reset; senão grava `x = y = resetValues[t]` (`:149843-149852`).
    /// 3. `currentDpi = resetCurrentDpi` quando é um índice válido
    ///    (`:149853-149856`).
    ///
    /// Os valores por modelo vêm de `mouseConfig.dpiConfig` — no EM5 PRO
    /// `[800, 1600, 3600, 8000, 12000, 40000]` com `resetCurrentDpi: 1`
    /// (`:73778-73784`).
    pub fn reset(
        current: &DpiBlock,
        reset_values: &[u16],
        reset_current: Option<u8>,
        range: &DpiRange,
    ) -> Result<DpiBlock, Error> {
        let count = usize::from(current.count);
        if reset_values.len() != count {
            return Err(Error::SlotCountOutOfRange(current.count));
        }
        for value in reset_values {
            range.validate(*value)?;
        }
        let kept_current = reset_current
            .filter(|c| (*c as usize) < count)
            .unwrap_or(current.current);
        let mut out = *current;
        for (i, value) in reset_values.iter().enumerate() {
            let slot = current.slots[i];
            let keep = slot.x == 0 && i != usize::from(kept_current);
            if keep {
                continue;
            }
            out.slots[i] = DpiSlot::symmetric(*value, slot.rgb);
        }
        out.current = kept_current;
        Ok(out)
    }

    /// Valida índices e, opcionalmente, cada slot ativo contra a faixa.
    ///
    /// O vendor **não** valida na escrita (só satura `current` e `count` com
    /// `SA`); aqui a validação é explícita para que um DPI fora de passo nunca
    /// chegue ao fio.
    pub fn validate(&self, range: Option<&DpiRange>) -> Result<(), Error> {
        if self.current > (SLOT_COUNT as u8 - 1) {
            return Err(Error::SlotOutOfRange(self.current));
        }
        if self.count == 0 || self.count > SLOT_COUNT as u8 {
            return Err(Error::SlotCountOutOfRange(self.count));
        }
        if let Some(range) = range {
            for slot in self.slots.iter().take(self.count as usize) {
                if slot.is_empty() {
                    continue;
                }
                range.validate(slot.x)?;
                range.validate(slot.y)?;
            }
        }
        Ok(())
    }

    /// Serializa os 56 bytes de corpo (X, Y, RGB), na ordem do vendor.
    pub fn body(&self) -> [u8; MAX_BODY_LEN] {
        let mut out = [0u8; MAX_BODY_LEN];
        for (i, slot) in self.slots.iter().enumerate() {
            let x = X_OFFSET + i * 2;
            out[x] = slot.x as u8;
            out[x + 1] = (slot.x >> 8) as u8;
            let y = Y_OFFSET + i * 2;
            out[y] = slot.y as u8;
            out[y + 1] = (slot.y >> 8) as u8;
            let c = RGB_OFFSET + i * 3;
            out[c..c + 3].copy_from_slice(&slot.rgb);
        }
        out
    }

    /// Lê os 56 bytes de corpo (`bA`).
    pub fn from_body(body: &[u8]) -> Result<DpiBlock, Error> {
        if body.len() < MAX_BODY_LEN {
            return Err(Error::BodyTooShort { got: body.len() });
        }
        let word = |off: usize| -> u16 { body[off] as u16 | ((body[off + 1] as u16) << 8) };
        let mut slots = [DpiSlot::default(); SLOT_COUNT];
        for (i, slot) in slots.iter_mut().enumerate() {
            let x = X_OFFSET + i * 2;
            let y = Y_OFFSET + i * 2;
            let c = RGB_OFFSET + i * 3;
            *slot = DpiSlot {
                x: word(x),
                y: word(y),
                rgb: [body[c], body[c + 1], body[c + 2]],
            };
        }
        Ok(DpiBlock {
            current: 0,
            count: SLOT_COUNT as u8,
            slots,
        })
    }
}

impl Default for DpiBlock {
    fn default() -> Self {
        DpiBlock::new()
    }
}

/// Comando `GET_SENSOR_DPI` para um perfil: `[0x90, profile]` —
/// `re/vendor/bundle.pretty.js:75910`.
pub fn query(profile: u8) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Frame::command(Opcode::GetSensorDpi, &[profile])
}

/// Comando `SET_SENSOR_DPI`: `[0x10, profile, cur, count, 0, 0, 0, ck,
/// ...56 bytes]` — `re/vendor/bundle.pretty.js:75940`.
pub fn set(profile: u8, block: &DpiBlock, range: Option<&DpiRange>) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    block.validate(range)?;
    Frame::with_body(
        Opcode::SetSensorDpi,
        &[profile, block.current, block.count],
        &block.body(),
    )
}

/// Decodifica a resposta de `GET_SENSOR_DPI` (64 bytes).
///
/// Confere o eco do opcode — o vendor faz o mesmo com `zA`
/// (`re/vendor/bundle.pretty.js:75894`) e devolve erro em vez de aceitar um
/// frame de status residual.
pub fn parse(report: &Report) -> Result<DpiBlock, Error> {
    if report.len() != REPORT_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    let frame = Frame::from_report(*report);
    frame.expect_opcode(Opcode::GetSensorDpi)?;
    let mut block = DpiBlock::from_body(&report[BODY_OFFSET..])?;
    block.current = report[2];
    block.count = report[3];
    block.validate(None)?;
    Ok(block)
}
