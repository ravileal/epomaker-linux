//! Identificação (0x8F) como capacidade separada do keymap.
//!
//! O `0x8F` é o único comando que responde "quem é você" nas duas famílias, e é
//! ele que o `probe` imprime. Fica num trait próprio porque [`epomaker_ops::Keyboard`]
//! só descreve keymap e luz — identificar não é ler nem escrever estado.

use epomaker_ops::Keyboard;

use crate::audit::Audited;
use royuan_codec::{Family, KeySlot, LayerKind, LedParam};

use epomaker_ops::OpError;

/// A resposta de identificação, com o caminho que ela percorreu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentifyReply {
    /// Opcode enviado (0x8F).
    pub opcode: u8,
    /// `direct`, `relay` ou `simulated`.
    pub via: &'static str,
    /// Bytes da resposta como chegaram.
    pub bytes: Vec<u8>,
}

/// Quem sabe responder ao `0x8F`.
pub trait Identify {
    fn identify(&mut self) -> Result<IdentifyReply, String>;
}

impl<K: Identify> Identify for Audited<K> {
    fn identify(&mut self) -> Result<IdentifyReply, String> {
        self.inner_mut().identify()
    }
}

/// Resposta sintética do teclado em memória.
///
/// Os bytes imitam o formato do `0x8F` (opcode + `vid` + `pid`), mas são
/// derivados da família do dublê — o proof marca `via: "simulated"` para que
/// ninguém confunda isto com uma placa real.
impl Identify for epomaker_ops::SimulatedKeyboard {
    fn identify(&mut self) -> Result<IdentifyReply, String> {
        let family = self.family();
        let mut bytes = vec![0x8F, 0x31, 0x51];
        match family {
            Family::Yc500 => bytes.extend_from_slice(&[0x50, 0x38, 0x01, 0x00, 0x00]),
            Family::Gen2 => bytes.extend_from_slice(&[0x40, 0x15, 0x02, 0x00, 0x00]),
        }
        Ok(IdentifyReply {
            opcode: 0x8F,
            via: "simulated",
            bytes,
        })
    }
}

/// Dublê que registra a tentativa e falha: usado para provar que o harness
/// recusa escrever sem identidade.
#[derive(Clone, Debug)]
pub struct Unidentifiable<K>(pub K);

impl<K: Keyboard> Keyboard for Unidentifiable<K> {
    fn family(&self) -> Family {
        self.0.family()
    }
    fn read_keymap_page(&mut self, at: epomaker_ops::Page) -> Result<Vec<u8>, OpError> {
        self.0.read_keymap_page(at)
    }
    fn write_keymap_slot(&mut self, at: epomaker_ops::Slot, value: KeySlot) -> Result<(), OpError> {
        self.0.write_keymap_slot(at, value)
    }
    fn read_fn_page(&mut self, at: epomaker_ops::Page) -> Result<Vec<u8>, OpError> {
        self.0.read_fn_page(at)
    }
    fn write_fn_page(&mut self, at: epomaker_ops::Page, payload: &[u8]) -> Result<(), OpError> {
        self.0.write_fn_page(at, payload)
    }
    fn read_ledparam(&mut self) -> Result<LedParam, OpError> {
        self.0.read_ledparam()
    }
    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        self.0.write_ledparam(value)
    }
}

impl<K> Identify for Unidentifiable<K> {
    fn identify(&mut self) -> Result<IdentifyReply, String> {
        Err("o firmware não respondeu ao 0x8F".to_string())
    }
}

/// Marca uma camada como texto (`base`/`Fn`) para o proof.
pub fn layer_name(layer: LayerKind) -> &'static str {
    match layer {
        LayerKind::Base => "base",
        LayerKind::Fn => "Fn",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_simulated_reply_names_the_opcode_and_the_family() {
        let mut keyboard = epomaker_ops::SimulatedKeyboard::new(Family::Yc500);
        let reply = keyboard.identify().expect("resposta simulada");
        assert_eq!(reply.opcode, 0x8F);
        assert_eq!(reply.via, "simulated");
        assert_eq!(reply.bytes[0], 0x8F);
        assert_eq!(reply.bytes[1..3], [0x31, 0x51]);
    }

    #[test]
    fn the_unidentifiable_wrapper_fails_loudly() {
        let mut wrapped = Unidentifiable(epomaker_ops::SimulatedKeyboard::new(Family::Yc500));
        assert!(wrapped.identify().is_err());
    }
}
