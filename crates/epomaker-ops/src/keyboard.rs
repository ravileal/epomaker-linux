//! A superfície mínima que um teclado precisa expor.
//!
//! Esta crate **nunca** fala com `hidapi`. Tudo o que ela sabe fazer com
//! hardware passa por [`Keyboard`], e um transporte real (o `epomaker-hid`)
//! implementa esses seis métodos. Consequência prática: o orquestrador inteiro
//! roda contra [`crate::sim::SimulatedKeyboard`] em teste, sem `/dev/hidraw`.

use std::fmt;

use royuan_codec::keymap::{
    BULK_PAYLOAD, GEN2_BULK_PAGES, LAYER_BYTES, SLOTS_PER_LAYER, SLOT_LEN, YC500_BULK_PAGES,
};
use royuan_codec::{Family, KeySlot, LayerKind, LedParam};

use crate::error::OpError;

/// Perfis de keymap que o protocolo endereça (byte 1 do frame, 0..=7).
pub const PROFILES: u8 = 8;

/// Quantas páginas de 56 bytes uma camada ocupa nesta família.
pub fn page_count(family: Family) -> u8 {
    match family {
        Family::Yc500 => YC500_BULK_PAGES,
        Family::Gen2 => GEN2_BULK_PAGES,
    }
}

/// Bytes úteis de uma página. A décima página do gen2 carrega só 8.
pub fn page_len(family: Family, page: u8) -> usize {
    match family {
        Family::Yc500 => BULK_PAYLOAD,
        Family::Gen2 => {
            let start = page as usize * BULK_PAYLOAD;
            LAYER_BYTES.saturating_sub(start).min(BULK_PAYLOAD)
        }
    }
}

/// Identificador estável de camada, para ordenar mapas sem exigir `Ord` no tipo.
pub fn layer_tag(layer: LayerKind) -> u8 {
    match layer {
        LayerKind::Base => 0,
        LayerKind::Fn => 1,
    }
}

fn layer_name(layer: LayerKind) -> &'static str {
    match layer {
        LayerKind::Base => "base",
        LayerKind::Fn => "Fn",
    }
}

/// Uma página de keymap: `(camada, perfil, índice da página)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub layer: LayerKind,
    pub profile: u8,
    pub page: u8,
}

impl Page {
    pub fn new(layer: LayerKind, profile: u8, page: u8) -> Self {
        Self {
            layer,
            profile,
            page,
        }
    }

    /// Ordem canônica: perfil, camada, página.
    pub fn key(self) -> (u8, u8, u8) {
        (self.profile, layer_tag(self.layer), self.page)
    }
}

impl fmt::Display for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "página {} do perfil {} (camada {})",
            self.page,
            self.profile,
            layer_name(self.layer)
        )
    }
}

/// Um slot de keymap: `(camada, perfil, slot)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub layer: LayerKind,
    pub profile: u8,
    pub slot: u8,
}

impl Slot {
    pub fn new(layer: LayerKind, profile: u8, slot: u8) -> Self {
        Self {
            layer,
            profile,
            slot,
        }
    }

    /// Offset em bytes dentro da camada (slot × 4).
    pub fn offset(self) -> usize {
        self.slot as usize * SLOT_LEN
    }

    /// Em que página/offset o slot cai nesta família, ou por que não cai.
    ///
    /// O yc500 só transmite 9 páginas = 504 dos 512 bytes: os slots 126 e 127
    /// existem no firmware e **não** têm caminho de escrita nem de leitura, o
    /// que os torna impossíveis de fazer backup — logo, impossíveis de escrever
    /// com segurança.
    pub fn locate(self, family: Family) -> Result<(Page, usize), OpError> {
        if self.slot as usize >= SLOTS_PER_LAYER {
            return Err(OpError::Unaddressable {
                region: self.to_string(),
                reason: format!("a camada tem {SLOTS_PER_LAYER} slots"),
            });
        }
        if self.profile >= PROFILES {
            return Err(OpError::Unaddressable {
                region: self.to_string(),
                reason: format!("o protocolo endereça {PROFILES} perfis (0..=7)"),
            });
        }
        let offset = self.offset();
        let page = (offset / BULK_PAYLOAD) as u8;
        let within = offset % BULK_PAYLOAD;
        if page >= page_count(family) {
            return Err(OpError::Unaddressable {
                region: self.to_string(),
                reason: format!(
                    "{} transmite {} páginas ({} de {} bytes), o slot começa na página {}",
                    family.name(),
                    page_count(family),
                    page as usize * BULK_PAYLOAD,
                    LAYER_BYTES,
                    page
                ),
            });
        }
        Ok((Page::new(self.layer, self.profile, page), within))
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "slot {} do perfil {} (camada {})",
            self.slot,
            self.profile,
            layer_name(self.layer)
        )
    }
}

/// As quatro operações cujo opcode difere entre famílias (e que já colidem na
/// tabela do fornecedor: `0x09` é `SET_KEYMATRIX` no yc500 e `SET_KBOPTION` no
/// gen2).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Op {
    KeymapPage,
    KeymapSlot,
    FnPage,
    LedParam,
}

impl Op {
    pub const ALL: [Op; 4] = [Op::KeymapPage, Op::KeymapSlot, Op::FnPage, Op::LedParam];

    pub fn name(self) -> &'static str {
        match self {
            Op::KeymapPage => "READ_KEYMAP_PAGE/SET_KEYMATRIX",
            Op::KeymapSlot => "SET_KEYMATRIX (slot único)",
            Op::FnPage => "SET_FN",
            Op::LedParam => "SET_LEDPARAM",
        }
    }
}

/// O que uma família põe no fio para uma operação: opcode e, nas páginas em
/// bloco, o sentinela do cabeçalho (`0xF8` yc500 / `0xFF` gen2).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub opcode: u8,
    pub sentinel: Option<u8>,
}

/// Forma de fio de uma operação, direto da tabela de `royuan-codec`.
pub fn wire_shape(family: Family, op: Op, layer: LayerKind) -> Shape {
    match op {
        Op::KeymapPage => Shape {
            opcode: match layer {
                LayerKind::Base => family.keymap_set(),
                LayerKind::Fn => family.fn_set(),
            },
            sentinel: Some(family.bulk_sentinel()),
        },
        Op::KeymapSlot => Shape {
            opcode: match family {
                // yc500 tem comando dedicado de slot único (0x13 base / 0x15 Fn);
                // o gen2 reusa o comando de página com o byte de slot.
                Family::Yc500 => family
                    .single_slot_set(layer.is_fn())
                    .expect("yc500 tem escrita de slot único"),
                Family::Gen2 => match layer {
                    LayerKind::Base => family.keymap_set(),
                    LayerKind::Fn => family.fn_set(),
                },
            },
            sentinel: None,
        },
        Op::FnPage => Shape {
            opcode: family.fn_set(),
            sentinel: Some(family.bulk_sentinel()),
        },
        Op::LedParam => Shape {
            opcode: family.ledparam_set(),
            sentinel: None,
        },
    }
}

/// Quem sabe dizer que forma de fio usa — perfil de placa ou dispositivo.
pub trait Opcodes {
    fn family(&self) -> Family;
    fn shape(&self, op: Op, layer: LayerKind) -> Shape;
}

impl Opcodes for Family {
    fn family(&self) -> Family {
        *self
    }

    fn shape(&self, op: Op, layer: LayerKind) -> Shape {
        wire_shape(*self, op, layer)
    }
}

/// Recusa um perfil e um dispositivo que não falam a mesma tabela.
///
/// Roda **antes** de qualquer escrita; é o que transforma "yc500 mandou 0x09
/// para um gen2" de corrupção silenciosa em erro.
pub fn check_compatible(profile: &dyn Opcodes, device: &dyn Opcodes) -> Result<(), OpError> {
    if profile.family() != device.family() {
        let shape = wire_shape(profile.family(), Op::KeymapPage, LayerKind::Base);
        let other = wire_shape(device.family(), Op::KeymapPage, LayerKind::Base);
        return Err(OpError::WrongFamily {
            op: Op::KeymapPage.name(),
            profile: profile.family().name().to_string(),
            profile_op: shape.opcode,
            device: device.family().name().to_string(),
            device_op: other.opcode,
        });
    }
    for op in Op::ALL {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            let want = profile.shape(op, layer);
            let got = device.shape(op, layer);
            if want != got {
                return Err(OpError::WrongFamily {
                    op: op.name(),
                    profile: profile.family().name().to_string(),
                    profile_op: want.opcode,
                    device: device.family().name().to_string(),
                    device_op: got.opcode,
                });
            }
        }
    }
    Ok(())
}

/// As seis operações que os dois teclados precisam. Nada além disso.
pub trait Keyboard {
    /// Família que o dispositivo realmente fala (não a que o host supõe).
    fn family(&self) -> Family;

    /// Uma página do keymap base, `page_len(family, page)` bytes.
    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, OpError>;

    /// Grava um slot do keymap base.
    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError>;

    /// Uma página da camada Fn.
    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, OpError>;

    /// Grava uma página inteira da camada Fn (o Fn não tem escrita por slot em
    /// nenhuma das duas famílias).
    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError>;

    /// `GET_LEDPARAM`.
    fn read_ledparam(&mut self) -> Result<LedParam, OpError>;

    /// `SET_LEDPARAM`.
    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError>;
}

/// Os 7 bytes de `LEDPARAM` que importam para comparar estado.
pub fn lighting_bytes(value: LedParam, family: Family) -> [u8; 7] {
    let [r, g, b] = value.rgb.wire_bytes();
    [
        value.mode,
        value.speed.wire(family),
        value.brightness,
        (value.option << 4) | value.flags.code(),
        r,
        g,
        b,
    ]
}

/// Lê o estado inteiro (todos os perfis, as duas camadas, todas as páginas) e
/// devolve a imagem canônica de bytes: páginas na ordem perfil→camada→página,
/// depois os 7 bytes de iluminação.
///
/// É a definição operacional de "estado do teclado" usada pelo backup e pelo
/// teste de igualdade byte a byte.
pub fn read_image<K: Keyboard + ?Sized>(k: &mut K, family: Family) -> Result<Vec<u8>, OpError> {
    let mut out = Vec::new();
    for profile in 0..PROFILES {
        for layer in [LayerKind::Base, LayerKind::Fn] {
            for page in 0..page_count(family) {
                let at = Page::new(layer, profile, page);
                let bytes = match layer {
                    LayerKind::Base => k.read_keymap_page(at),
                    LayerKind::Fn => k.read_fn_page(at),
                }?;
                let expected = page_len(family, page);
                if bytes.len() != expected {
                    return Err(OpError::ShortRead {
                        region: at.to_string(),
                        got: bytes.len(),
                        expected,
                    });
                }
                out.extend_from_slice(&bytes);
            }
        }
    }
    let lighting = k.read_ledparam()?;
    out.extend_from_slice(&lighting_bytes(lighting, family));
    Ok(out)
}
