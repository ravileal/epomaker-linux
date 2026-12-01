//! O adaptador: `epomaker_ops::Keyboard` sobre feature reports reais.
//!
//! Cada método monta **um** frame de 64 bytes com `royuan-codec`, envia pelo
//! [`FeatureTransport`] e, nas leituras, exige o eco do opcode. As escritas
//! usam os encoders documentados:
//!
//! * yc500: slot único `0x13` (base) / `0x15` (Fn); página `0x09`/`0x10`.
//! * gen2: slot único via `SET_KEYMATRIX` `0x0A` (base) / `SET_FN` `0x10` (Fn);
//!   página `0x0A`/`0x10`, com o sentinela `0xFF` e o commit na última página.
//!
//! Leitura de página usa `GET_KEYMATRIX`/`GET_FN` com o mesmo cabeçalho da
//! escrita (perfil e sentinela) e 56 bytes úteis no offset 8 — o formato que o
//! doc do fornecedor descreve para as páginas em bloco. A confirmação em
//! hardware do eco do GET é o único ponto que o dublê não cobre.
//!
//! Nada aqui escolhe opcode: [`HidKeyboard::open`] resolve os seis comandos em
//! `protocol_variants` e recusa quando a resolução é ambígua.

use epomaker_hid::REPORT_LEN;
use epomaker_ops::keyboard::Keyboard;
use epomaker_ops::{page_count, page_len, OpError, Page, Slot, PROFILES};
use royuan_codec::frame::{place_payload, seal, ChecksumSlot};
use royuan_codec::keymap::{encode_single_slot_gen2, encode_single_slot_yc500, SLOTS_PER_LAYER};
use royuan_codec::{Family, KeySlot, KeymapPage, LayerKind, LedParam, Os};

use crate::error::HwError;
use crate::opcodes::{scope_for, HidOpcodes};
use crate::transport::FeatureTransport;

#[cfg(test)]
use std::collections::VecDeque;

/// Bytes úteis de uma página em bloco.
const PAGE_PAYLOAD: usize = 56;
/// Offset do payload dentro do feature report.
const BULK_OFFSET: usize = 8;

/// Opcode de escrita de **um slot** nesta família/camada.
///
/// É a mesma decisão que [`HidKeyboard::write_keymap_slot`] toma — exposta para
/// que a CLI imprima exatamente o que vai sair no fio.
pub fn slot_write_opcode(family: Family, layer: LayerKind) -> u8 {
    match family {
        Family::Yc500 => match layer {
            LayerKind::Base => 0x13,
            // Escrita de slot único da camada Fn no yc500.
            LayerKind::Fn => 0x15,
        },
        Family::Gen2 => match layer {
            LayerKind::Base => family.keymap_set(),
            LayerKind::Fn => family.fn_set(),
        },
    }
}

/// Um teclado ROYUAN real atrás de um transporte de feature reports.
pub struct HidKeyboard<T: FeatureTransport> {
    transport: T,
    family: Family,
    opcodes: HidOpcodes,
}

impl HidKeyboard<epomaker_hid::Transport> {
    /// Abre a coleção de configuração do registro do fornecedor.
    ///
    /// Passos, todos antes de qualquer frame: o par USB tem de estar no
    /// catálogo; o stack tem de ser yc500/gen2; o registro tem de declarar
    /// usage page/usage; e os seis opcodes têm de resolver para a tabela da
    /// família. Qualquer falha é um erro nomeado.
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, HwError> {
        let registry = epomaker_registry::Registry::embedded();
        let records = registry.by_usb_ids(vendor_id, product_id);
        let record = records.first().ok_or(HwError::NotInCatalog {
            vendor_id,
            product_id,
        })?;
        let family = match record.family() {
            epomaker_registry::Family::RoyuanYc500 => Family::Yc500,
            epomaker_registry::Family::RoyuanGen2 => Family::Gen2,
            other => {
                return Err(HwError::UnsupportedStack {
                    vendor_id,
                    product_id,
                    stack: format!("{other:?}"),
                })
            }
        };
        let usage_page = record.usage_page.ok_or(HwError::MissingCollection {
            vendor_id,
            product_id,
        })?;
        let usage = record.usage.ok_or(HwError::MissingCollection {
            vendor_id,
            product_id,
        })?;
        let scope = scope_for(family);
        let opcodes = HidOpcodes::resolve(scope)?;
        opcodes.verify_family(scope, family)?;
        let transport =
            epomaker_hid::Transport::open_collection(vendor_id, product_id, usage_page, usage)?;
        Ok(Self {
            transport,
            family,
            opcodes,
        })
    }
}

impl<T: FeatureTransport> HidKeyboard<T> {
    /// Monta o adaptador sobre um transporte já aberto (teste ou relay).
    pub fn with_transport(transport: T, family: Family, opcodes: HidOpcodes) -> Self {
        Self {
            transport,
            family,
            opcodes,
        }
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn opcodes(&self) -> &HidOpcodes {
        &self.opcodes
    }

    /// Escrita de uma página inteira do keymap base.
    ///
    /// O trait [`Keyboard`] só exige slot único, mas o fluxo em bloco do
    /// fornecedor existe nas duas famílias e é o que `encode_layer` produz; a
    /// CLI não o usa hoje, e ele fica exposto para o caminho de restore em
    /// lote sem inventar um segundo adaptador.
    pub fn write_keymap_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        if at.layer != LayerKind::Base {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: "write_keymap_page só escreve a camada base".to_string(),
            });
        }
        self.write_page(at, payload)
    }

    fn check_page(&self, at: Page) -> Result<usize, OpError> {
        if at.profile >= PROFILES {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: format!("o protocolo endereça {PROFILES} perfis"),
            });
        }
        if at.page >= page_count(self.family) {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: format!(
                    "{} transmite {} páginas",
                    self.family.name(),
                    page_count(self.family)
                ),
            });
        }
        Ok(page_len(self.family, at.page))
    }

    /// Pedido de página: mesmo cabeçalho da escrita, opcode de GET.
    fn page_request(&self, opcode: u8, at: Page, len: usize) -> [u8; REPORT_LEN] {
        let fields: Vec<u8> = match self.family {
            Family::Yc500 => vec![at.profile, 0xF8, 1, at.page],
            // Medido na HE65 V2: byte 4 é o `son`, não o tamanho; mandar `len`
            // ali faz a placa parar de responder até replug.
            Family::Gen2 => {
                let _ = len;
                vec![at.profile, 0xFF, at.page, 0, 0, 0]
            }
        };
        epomaker_hid::packet(opcode, &fields)
    }

    fn send(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), OpError> {
        self.transport
            .send_frame(frame)
            .map_err(|e| OpError::Transport(e.to_string()))
    }

    fn read_page(&mut self, at: Page, layer: LayerKind) -> Result<Vec<u8>, OpError> {
        let len = self.check_page(at)?;
        if len > PAGE_PAYLOAD {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: "página maior que o payload do report".to_string(),
            });
        }
        let opcode = match layer {
            LayerKind::Base => self.opcodes.get_keymap,
            LayerKind::Fn => self.opcodes.get_fn,
        };
        let frame = self.page_request(opcode, at, len);
        self.send(&frame)?;
        let reply = self
            .transport
            .recv_frame()
            .map_err(|e| OpError::ReadFailed {
                region: at.to_string(),
                reason: e.to_string(),
            })?;
        if reply[0] != opcode {
            return Err(OpError::ReadFailed {
                region: at.to_string(),
                reason: format!("a resposta ecoou {:#04x}, esperado {opcode:#04x}", reply[0]),
            });
        }
        Ok(reply[BULK_OFFSET..BULK_OFFSET + len].to_vec())
    }

    fn write_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        if at.profile >= PROFILES {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: format!("o protocolo endereça {PROFILES} perfis"),
            });
        }
        if at.slot as usize >= SLOTS_PER_LAYER {
            return Err(OpError::Unaddressable {
                region: at.to_string(),
                reason: format!("a camada tem {SLOTS_PER_LAYER} slots"),
            });
        }
        // O yc500 não transmite os slots 126/127: recusa antes do frame.
        at.locate(self.family)?;

        let frame = match (self.family, at.layer) {
            (Family::Yc500, layer) => encode_single_slot_yc500(layer, at.profile, at.slot, value)
                .map_err(|e| OpError::Transport(e.to_string()))?,
            (Family::Gen2, LayerKind::Base) => {
                encode_single_slot_gen2(at.profile, at.slot, Os::Win, true, value)
                    .map_err(|e| OpError::Transport(e.to_string()))?
            }
            (Family::Gen2, LayerKind::Fn) => {
                // `SET_FN` com o mesmo cabeçalho de slot único; o byte 5 pede
                // aplicação imediata, como o fluxo do fornecedor.
                // SET_FN: o cabeçalho do fornecedor é [0x10, fnSys, perfil, slot]
                // (setFnKeyConfigSimple), e o byte 5 é o commit imediato.
                let fields = [0, at.profile, at.slot, 0, 1, 0, 0];
                let mut frame = royuan_codec::frame::frame_with(self.opcodes.set_fn, &fields);
                place_payload(&mut frame, BULK_OFFSET, &value.encode())
                    .map_err(|e| OpError::Transport(e.to_string()))?;
                seal(frame, ChecksumSlot::Byte7)
            }
        };
        // O fornecedor dorme 10 ms antes de cada transferência de escrita e não
        // espera resposta: sem isso o endpoint recusa o SET_FEATURE.
        std::thread::sleep(std::time::Duration::from_millis(10));
        self.send(&frame)
    }

    fn write_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        let expected = self.check_page(at)?;
        if payload.len() != expected {
            return Err(OpError::WriteFailed {
                region: at.to_string(),
                reason: format!("página de {expected} bytes recebeu {}", payload.len()),
            });
        }
        let report = match self.family {
            Family::Yc500 => KeymapPage::yc500(at.layer, at.profile, at.page, payload),
            Family::Gen2 => {
                let last = at.page == page_count(self.family) - 1;
                let mut page = KeymapPage::gen2(at.profile, at.page, Os::Win, last, payload);
                page.layer = at.layer;
                page
            }
        };
        let frame = report
            .encode()
            .map_err(|e| OpError::Transport(e.to_string()))?;
        // O opcode de página vem da família; confere contra a tabela resolvida.
        let want = match at.layer {
            LayerKind::Base => self.opcodes.set_keymap,
            LayerKind::Fn => self.opcodes.set_fn,
        };
        if frame[0] != want {
            return Err(OpError::WriteFailed {
                region: at.to_string(),
                reason: format!("opcode {:#04x} divergiu de {want:#04x}", frame[0]),
            });
        }
        self.send(&frame)?;
        Ok(())
    }

    fn send_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        let frame = value
            .encode_set(self.family)
            .map_err(|e| OpError::Transport(e.to_string()))?;
        if frame[0] != self.opcodes.set_ledparam {
            return Err(OpError::WriteFailed {
                region: "iluminação".to_string(),
                reason: format!(
                    "opcode {:#04x} divergiu de {:#04x}",
                    frame[0], self.opcodes.set_ledparam
                ),
            });
        }
        self.send(&frame)
    }
}

impl<T: FeatureTransport> Keyboard for HidKeyboard<T> {
    fn family(&self) -> Family {
        self.family
    }

    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at, LayerKind::Base)
    }

    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        self.write_slot(at, value)
    }

    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at, LayerKind::Fn)
    }

    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        self.write_page(at, payload)
    }

    fn read_ledparam(&mut self) -> Result<LedParam, OpError> {
        let opcode = self.opcodes.get_ledparam;
        let frame = epomaker_hid::packet(opcode, &[]);
        self.send(&frame)?;
        let reply = self
            .transport
            .recv_frame()
            .map_err(|e| OpError::ReadFailed {
                region: "iluminação".to_string(),
                reason: e.to_string(),
            })?;
        if reply[0] != opcode {
            return Err(OpError::ReadFailed {
                region: "iluminação".to_string(),
                reason: format!("a resposta ecoou {:#04x}, esperado {opcode:#04x}", reply[0]),
            });
        }
        LedParam::decode(self.family, &reply).map_err(|e| OpError::ReadFailed {
            region: "iluminação".to_string(),
            reason: e.to_string(),
        })
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        self.send_ledparam(value)
    }
}

// ---------------------------------------------------------------------- testes

/// Transporte dublê: guarda o que saiu e devolve respostas enfileiradas.
#[cfg(test)]
#[derive(Default)]
struct MockTransport {
    sent: Vec<[u8; REPORT_LEN]>,
    replies: VecDeque<[u8; REPORT_LEN]>,
}

/// Dublê compartilhado: o adaptador recebe `Box<dyn FeatureTransport>` e o
/// teste continua enxergando o que saiu.
#[cfg(test)]
#[derive(Clone, Default)]
struct SharedMock {
    sent: std::sync::Arc<std::sync::Mutex<Vec<[u8; REPORT_LEN]>>>,
}

#[cfg(test)]
impl FeatureTransport for SharedMock {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), HwError> {
        self.sent.lock().expect("mock").push(*frame);
        Ok(())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], HwError> {
        Err(HwError::NoReply { opcode: 0 })
    }
}

#[cfg(test)]
impl MockTransport {
    fn with_reply(mut self, reply: [u8; REPORT_LEN]) -> Self {
        self.replies.push_back(reply);
        self
    }
}

#[cfg(test)]
impl FeatureTransport for MockTransport {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), HwError> {
        self.sent.push(*frame);
        Ok(())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], HwError> {
        self.replies
            .pop_front()
            .ok_or(HwError::NoReply { opcode: 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyboard(family: Family) -> HidKeyboard<MockTransport> {
        let scope = scope_for(family);
        HidKeyboard::with_transport(
            MockTransport::default(),
            family,
            HidOpcodes::resolve(scope).unwrap(),
        )
    }

    fn hid(usage: u8) -> KeySlot {
        KeySlot::Hid { usage }
    }

    #[test]
    fn yc500_slot_write_uses_0x13_and_payload_at_8() {
        let mut k = keyboard(Family::Yc500);
        k.write_keymap_slot(Slot::new(LayerKind::Base, 2, 7), hid(0x04))
            .unwrap();
        let sent = &k.transport.sent;
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][0], 0x13);
        assert_eq!((sent[0][1], sent[0][2]), (2, 7));
        assert_eq!(&sent[0][8..12], &hid(0x04).encode());
        // checksum Bit7
        let sum: u8 = sent[0][..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(sent[0][7]), 0xFF);
    }

    #[test]
    fn yc500_fn_slot_write_uses_0x15() {
        let mut k = keyboard(Family::Yc500);
        k.write_keymap_slot(Slot::new(LayerKind::Fn, 0, 3), hid(0x05))
            .unwrap();
        assert_eq!(k.transport.sent[0][0], 0x15);
    }

    #[test]
    fn gen2_slot_write_uses_keymap_set_with_slot_byte() {
        let mut k = keyboard(Family::Gen2);
        k.write_keymap_slot(Slot::new(LayerKind::Base, 1, 9), hid(0x04))
            .unwrap();
        let sent = &k.transport.sent;
        assert_eq!(sent[0][0], 0x0A);
        assert_eq!((sent[0][1], sent[0][2]), (1, 9));
        assert_eq!(sent[0][5], 1, "aplicação imediata");
        assert_eq!(&sent[0][8..12], &hid(0x04).encode());
    }

    #[test]
    fn gen2_fn_slot_write_uses_set_fn() {
        let mut k = keyboard(Family::Gen2);
        k.write_keymap_slot(Slot::new(LayerKind::Fn, 0, 4), hid(0x06))
            .unwrap();
        // Cabeçalho do fornecedor para SET_FN: [0x10, fnSys, perfil, slot, 0, commit, os]
        // (setFnKeyConfigSimple). O perfil vai no byte 2 e o slot no byte 3.
        let frame = &k.transport.sent[0];
        assert_eq!(frame[0], 0x10);
        assert_eq!(frame[1], 0, "fnSys");
        assert_eq!(frame[2], 0, "perfil");
        assert_eq!(frame[3], 4, "slot");
        assert_eq!(frame[5], 1, "commit imediato");
        assert_eq!(slot_write_opcode(Family::Gen2, LayerKind::Fn), 0x10);
    }

    #[test]
    fn read_page_sends_get_keymap_and_extracts_payload() {
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x89;
        for (i, byte) in reply[8..8 + PAGE_PAYLOAD].iter_mut().enumerate() {
            *byte = i as u8;
        }
        let mock = MockTransport::default().with_reply(reply);
        let mut k =
            HidKeyboard::with_transport(mock, Family::Yc500, HidOpcodes::resolve("yc500").unwrap());
        let bytes = k
            .read_keymap_page(Page::new(LayerKind::Base, 3, 1))
            .unwrap();
        assert_eq!(bytes.len(), PAGE_PAYLOAD);
        assert_eq!(bytes[0], 0);
        assert_eq!(bytes[55], 55);
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x89);
        assert_eq!((sent[1], sent[2], sent[3], sent[4]), (3, 0xF8, 1, 1));
    }

    #[test]
    fn gen2_read_fn_page_uses_0x90_and_ff_header() {
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x90;
        let mock = MockTransport::default().with_reply(reply);
        let mut k = HidKeyboard::with_transport(
            mock,
            Family::Gen2,
            HidOpcodes::resolve("rongyuan-v1").unwrap(),
        );
        k.read_fn_page(Page::new(LayerKind::Fn, 0, 2)).unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x90);
        assert_eq!((sent[1], sent[2], sent[3]), (0, 0xFF, 2));
    }

    #[test]
    fn reply_with_wrong_opcode_is_a_read_failure() {
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x10;
        let mock = MockTransport::default().with_reply(reply);
        let mut k =
            HidKeyboard::with_transport(mock, Family::Yc500, HidOpcodes::resolve("yc500").unwrap());
        let err = k
            .read_keymap_page(Page::new(LayerKind::Base, 0, 0))
            .unwrap_err();
        assert!(matches!(err, OpError::ReadFailed { .. }), "{err:?}");
    }

    #[test]
    fn write_fn_page_encodes_the_bulk_page_for_each_family() {
        let mut k = keyboard(Family::Yc500);
        let payload = vec![0x11u8; PAGE_PAYLOAD];
        k.write_fn_page(Page::new(LayerKind::Fn, 0, 0), &payload)
            .unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x10);
        assert_eq!((sent[1], sent[2], sent[3], sent[4]), (0, 0xF8, 1, 0));
        assert_eq!(&sent[8..64], &payload[..]);

        let mut k = keyboard(Family::Gen2);
        let last = vec![0x22u8; 8];
        k.write_fn_page(Page::new(LayerKind::Fn, 0, 9), &last)
            .unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x10);
        assert_eq!(sent[5], 1, "última página faz commit");
        assert_eq!(&sent[8..16], &last[..]);
    }

    #[test]
    fn short_page_payload_is_refused_before_sending() {
        let mut k = keyboard(Family::Yc500);
        let err = k
            .write_fn_page(Page::new(LayerKind::Fn, 0, 0), &[0u8; 10])
            .unwrap_err();
        assert!(matches!(err, OpError::WriteFailed { .. }), "{err:?}");
        assert!(k.transport.sent.is_empty());
    }

    #[test]
    fn yc500_untransmitted_slot_is_refused_before_sending() {
        let mut k = keyboard(Family::Yc500);
        let err = k
            .write_keymap_slot(Slot::new(LayerKind::Base, 0, 126), hid(0x04))
            .unwrap_err();
        assert!(matches!(err, OpError::Unaddressable { .. }), "{err:?}");
        assert!(k.transport.sent.is_empty());
    }

    #[test]
    fn ledparam_read_and_write_use_0x87_and_0x07() {
        let param = LedParam::new(
            2,
            royuan_codec::Speed::from_host(1).unwrap(),
            200,
            3,
            royuan_codec::LedFlags::Fixed,
            royuan_codec::Rgb::new(0x20, 0x40, 0x80),
        );
        let mut k = keyboard(Family::Yc500);
        k.write_ledparam(param).unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x07);
        let sum: u8 = sent[..8].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(sent[8]), 0xFF);

        let reply = param.encode_set(Family::Yc500).unwrap();
        let mut reply = reply;
        reply[0] = 0x87;
        let mock = MockTransport::default().with_reply(reply);
        let mut k =
            HidKeyboard::with_transport(mock, Family::Yc500, HidOpcodes::resolve("yc500").unwrap());
        let read = k.read_ledparam().unwrap();
        assert_eq!(read, param);
        assert_eq!(k.transport.sent[0][0], 0x87);
    }

    #[test]
    fn write_keymap_page_uses_the_family_bulk_header() {
        let mut k = keyboard(Family::Yc500);
        let payload = vec![0x33u8; PAGE_PAYLOAD];
        k.write_keymap_page(Page::new(LayerKind::Base, 0, 0), &payload)
            .unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x09);
        assert_eq!((sent[1], sent[2], sent[3], sent[4]), (0, 0xF8, 1, 0));

        let mut k = keyboard(Family::Gen2);
        k.write_keymap_page(Page::new(LayerKind::Base, 0, 9), &[0x44u8; 8])
            .unwrap();
        let sent = &k.transport.sent[0];
        assert_eq!(sent[0], 0x0A);
        assert_eq!(sent[2], 0xFF);
        assert_eq!(sent[5], 1, "última página faz commit");
    }

    #[test]
    fn boxed_trait_object_drives_the_same_mapping() {
        let mock = SharedMock::default();
        let sent = mock.sent.clone();
        let mut k = HidKeyboard::with_transport(
            Box::new(mock) as Box<dyn FeatureTransport>,
            Family::Yc500,
            HidOpcodes::resolve("yc500").unwrap(),
        );
        k.write_keymap_slot(Slot::new(LayerKind::Base, 0, 1), hid(0x07))
            .unwrap();
        let sent = sent.lock().expect("mock");
        assert_eq!(sent[0][0], 0x13);
        assert_eq!(&sent[0][8..12], &hid(0x07).encode());
    }

    #[test]
    fn open_refuses_a_known_non_royuan_stack() {
        let registry = epomaker_registry::Registry::embedded();
        for device in registry.devices() {
            if matches!(
                device.family(),
                epomaker_registry::Family::RoyuanYc500 | epomaker_registry::Family::RoyuanGen2
            ) {
                continue;
            }
            let candidates = registry.by_usb_ids(device.vendor_id, device.product_id);
            if candidates
                .first()
                .map(|first| first.family() != device.family())
                .unwrap_or(true)
            {
                continue;
            }
            match HidKeyboard::open(device.vendor_id, device.product_id) {
                Err(HwError::UnsupportedStack { .. }) => return,
                Err(other) => panic!(
                    "{:04x}:{:04x} ({:?}) deveria recusar o stack, veio {other:?}",
                    device.vendor_id,
                    device.product_id,
                    device.family()
                ),
                Ok(_) => panic!(
                    "{:04x}:{:04x} ({:?}) abriu como se fosse ROYUAN",
                    device.vendor_id,
                    device.product_id,
                    device.family()
                ),
            }
        }
        panic!("o catálogo não tem nenhum registro não-ROYUAN?");
    }

    #[test]
    fn open_refuses_a_device_outside_the_catalog() {
        match HidKeyboard::open(0xdead, 0xbeef) {
            Err(HwError::NotInCatalog {
                vendor_id,
                product_id,
            }) => {
                assert_eq!((vendor_id, product_id), (0xdead, 0xbeef));
            }
            Err(other) => panic!("esperava NotInCatalog, veio {other:?}"),
            Ok(_) => panic!("abriu um dispositivo que não está no catálogo"),
        }
    }

    #[test]
    fn out_of_range_page_is_refused() {
        let mut k = keyboard(Family::Yc500);
        let err = k
            .read_keymap_page(Page::new(LayerKind::Base, 0, 9))
            .unwrap_err();
        assert!(matches!(err, OpError::Unaddressable { .. }), "{err:?}");
        assert!(k.transport.sent.is_empty());
    }
}
