//! O único lugar do harness que abre `/dev/hidraw`.
//!
//! [`epomaker_ops::Keyboard`] tem seis métodos; aqui eles são traduzidos para
//! frames de feature report de 64 bytes via [`epomaker_hid`]. Nada de protocolo
//! novo é inventado: os requests de página têm o mesmo cabeçalho que
//! `royuan-codec` documenta para o SET (`[profile, sentinela, ...]`), com o
//! opcode de GET no byte 0; as escritas usam os encoders do codec.
//!
//! ## Direto ou pelo dongle
//!
//! Com fio, o teclado responde ao GET ecoando o opcode. Atrás de um receptor
//! 2.4 GHz, o dongle responde os próprios opcodes (`0xF7`/`0xF6`/`0xFC`) e
//! retransmite o resto quando o alvo é selecionado — por isso identificação e
//! escrita passam por [`epomaker_hid::Relay`] quando a placa só existe no
//! receptor. Um SET não tem resposta: pelo relay isso aparece como `NoReply`
//! depois de o frame já ter sido enviado, e é tratado como sucesso **somente**
//! nesse caso — a prova real é sempre a leitura de volta.

use epomaker_hid::{op, Error as HidError, Relay, Transport, REPORT_LEN};
use epomaker_ops::{Opcodes, OpError, Op, Page, Shape, Keyboard, Slot};
use royuan_codec::keymap::{KeymapPage, BULK_OFFSET};
use royuan_codec::{Family, KeySlot, LayerKind, LedParam, Os, Report};

use crate::board::ResolvedBoard;
use crate::identify::{Identify, IdentifyReply};

/// Como o teclado está ligado ao host.
enum Link {
    Direct(Transport),
    Relay(Relay),
}

/// Um teclado real, com a família que ele declarou.
pub struct HidKeyboard {
    link: Link,
    family: Family,
    /// Quanto esperar entre um SET e a leitura de volta.
    settle_ms: u64,
    /// `true` quando o caminho é o receptor.
    relayed: bool,
}

impl HidKeyboard {
    /// Abre a coleção de configuração do dispositivo com fio.
    pub fn open_direct(board: &ResolvedBoard) -> Result<Self, HidError> {
        let transport = Transport::open_collection(
            board.vendor_id,
            board.product_id,
            board.usage_page,
            board.usage,
        )?;
        Ok(Self {
            link: Link::Direct(transport),
            family: board.family,
            settle_ms: 20,
            relayed: false,
        })
    }

    /// Abre o receptor 2.4 GHz do mesmo `vid:pid`.
    pub fn open_relay(board: &ResolvedBoard) -> Result<Self, HidError> {
        Ok(Self {
            link: Link::Relay(Relay::open(board.vendor_id, board.product_id)?),
            family: board.family,
            settle_ms: 60,
            relayed: true,
        })
    }

    /// Abre direto e cai para o relay quando a coleção de configuração não
    /// existe com fio (o caso de um teclado que só aparece pelo dongle).
    pub fn open_auto(board: &ResolvedBoard) -> Result<Self, HidError> {
        match Self::open_direct(board) {
            Ok(device) => Ok(device),
            Err(_) => Self::open_relay(board),
        }
    }

    pub fn relayed(&self) -> bool {
        self.relayed
    }

    pub fn set_settle_ms(&mut self, settle_ms: u64) {
        self.settle_ms = settle_ms;
    }

    fn get(&self, opcode: u8, fields: &[u8]) -> Result<Report, OpError> {
        match &self.link {
            Link::Direct(transport) => transport
                .get(opcode, fields)
                .map_err(|error| OpError::Transport(error.to_string())),
            Link::Relay(relay) => relay
                .get(opcode, fields)
                .map_err(|error| OpError::Transport(error.to_string())),
        }
    }

    fn set(&self, frame: Report) -> Result<(), OpError> {
        match &self.link {
            Link::Direct(transport) => transport
                .command(frame, false, self.settle_ms)
                .map(|_| ())
                .map_err(|error| OpError::Transport(error.to_string())),
            Link::Relay(relay) => {
                let opcode = frame[0];
                match relay.exchange(frame, opcode) {
                    Ok(_) => Ok(()),
                    // Um SET não tem resposta: o relay devolve NoReply depois de
                    // já ter enviado o frame. A confirmação é a leitura de volta.
                    Err(HidError::NoReply { .. }) => Ok(()),
                    Err(error) => Err(OpError::Transport(error.to_string())),
                }
            }
        }
    }

    /// Cabeçalho de um GET de página, na forma da família.
    fn page_fields(&self, at: Page, len: usize) -> Vec<u8> {
        page_fields(self.family, at, len)
    }

    fn read_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        let len = epomaker_ops::page_len(self.family, at.page);
        let opcode = match at.layer {
            LayerKind::Base => self.family.keymap_get(),
            LayerKind::Fn => self.family.fn_get(),
        };
        let reply = self.get(opcode, &self.page_fields(at, len))?;
        let end = BULK_OFFSET + len;
        if reply.len() < end {
            return Err(OpError::ShortRead {
                region: at.to_string(),
                got: reply.len().saturating_sub(BULK_OFFSET),
                expected: len,
            });
        }
        Ok(reply[BULK_OFFSET..end].to_vec())
    }
}

impl Opcodes for HidKeyboard {
    fn family(&self) -> Family {
        self.family
    }

    fn shape(&self, op: Op, layer: LayerKind) -> Shape {
        epomaker_ops::wire_shape(self.family, op, layer)
    }
}

impl Keyboard for HidKeyboard {
    fn family(&self) -> Family {
        self.family
    }

    fn read_keymap_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at)
    }

    fn write_keymap_slot(&mut self, at: Slot, value: KeySlot) -> Result<(), OpError> {
        let frame = match self.family {
            Family::Yc500 => {
                royuan_codec::keymap::encode_single_slot_yc500(at.layer, at.profile, at.slot, value)
            }
            Family::Gen2 => royuan_codec::keymap::encode_single_slot_gen2(
                at.profile,
                at.slot,
                Os::Win,
                true,
                value,
            ),
        }
        .map_err(|error| OpError::WriteFailed {
            region: at.to_string(),
            reason: error.to_string(),
        })?;
        self.set(frame)
    }

    fn read_fn_page(&mut self, at: Page) -> Result<Vec<u8>, OpError> {
        self.read_page(at)
    }

    fn write_fn_page(&mut self, at: Page, payload: &[u8]) -> Result<(), OpError> {
        let last = at.page + 1 == epomaker_ops::page_count(self.family);
        let frame = match self.family {
            Family::Yc500 => KeymapPage::yc500(LayerKind::Fn, at.profile, at.page, payload),
            Family::Gen2 => {
                let mut page = KeymapPage::gen2(at.profile, at.page, Os::Win, last, payload);
                page.layer = LayerKind::Fn;
                page
            }
        }
        .encode()
        .map_err(|error| OpError::WriteFailed {
            region: at.to_string(),
            reason: error.to_string(),
        })?;
        self.set(frame)
    }

    fn read_ledparam(&mut self) -> Result<LedParam, OpError> {
        let reply = self.get(self.family.ledparam_get(), &[])?;
        LedParam::decode(self.family, &reply).map_err(|error| OpError::Transport(error.to_string()))
    }

    fn write_ledparam(&mut self, value: LedParam) -> Result<(), OpError> {
        let frame = value
            .encode_set(self.family)
            .map_err(|error| OpError::Transport(error.to_string()))?;
        self.set(frame)
    }
}

impl Identify for HidKeyboard {
    fn identify(&mut self) -> Result<IdentifyReply, String> {
        let reply = self
            .get(op::IDENTIFY, &[])
            .map_err(|error| error.to_string())?;
        if reply[0] != op::IDENTIFY {
            return Err(format!(
                "a resposta ao 0x8f veio com o opcode {:#04x}",
                reply[0]
            ));
        }
        Ok(IdentifyReply {
            opcode: op::IDENTIFY,
            via: if self.relayed { "relay" } else { "direct" },
            bytes: reply[..REPORT_LEN.min(8)].to_vec(),
        })
    }
}

/// Cabeçalho de um GET de página, na forma documentada por família.
///
/// yc500: `[profile, 0xF8, 1, page]`; gen2: `[profile, 0xFF, page, len, last, os]`.
/// É o mesmo cabeçalho que o SET usa, com o opcode de GET no byte 0 — é isso que
/// faz o firmware reconhecer a pergunta como a mesma região da escrita.
pub fn page_fields(family: Family, at: Page, len: usize) -> Vec<u8> {
    match family {
        Family::Yc500 => vec![at.profile, Family::Yc500.bulk_sentinel(), 1, at.page],
        Family::Gen2 => vec![
            at.profile,
            Family::Gen2.bulk_sentinel(),
            at.page,
            len as u8,
            u8::from(at.page + 1 == epomaker_ops::page_count(Family::Gen2)),
            Os::Win.code(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_ops::page_len;

    /// O request de página tem de ter o mesmo cabeçalho documentado para o SET:
    /// se ele diverge, o firmware responde outra coisa (ou nada).
    #[test]
    fn the_yc500_page_request_matches_the_documented_header() {
        let at = Page::new(LayerKind::Base, 3, 4);
        let fields = page_fields(Family::Yc500, at, page_len(Family::Yc500, 4));
        assert_eq!(fields, vec![3, 0xF8, 1, 4]);
    }

    #[test]
    fn the_gen2_request_carries_len_and_the_last_flag() {
        let last = Page::new(LayerKind::Base, 0, 9);
        let fields = page_fields(Family::Gen2, last, page_len(Family::Gen2, 9));
        assert_eq!(fields[0], 0);
        assert_eq!(fields[1], 0xFF);
        assert_eq!(fields[2], 9);
        assert_eq!(fields[3], 8, "a décima página carrega 8 bytes");
        assert_eq!(fields[4], 1, "a página 9 é a última do gen2");
        assert_eq!(fields[5], Os::Win.code());

        let middle = page_fields(Family::Gen2, Page::new(LayerKind::Base, 0, 2), 56);
        assert_eq!(middle[4], 0);
    }

    #[test]
    fn a_page_request_fits_a_feature_report_with_the_checksum_slot_free() {
        for family in [Family::Yc500, Family::Gen2] {
            let fields = page_fields(family, Page::new(LayerKind::Fn, 7, 8), 56);
            assert!(fields.len() <= 6, "cabeçalho não pode invadir o byte 7");
            let frame = epomaker_hid::packet(family.keymap_get(), &fields);
            assert_eq!(frame.len(), REPORT_LEN);
            assert_eq!(frame[0], family.keymap_get());
            let sum: u8 = frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
            assert_eq!(sum.wrapping_add(frame[7]), 0xFF);
        }
    }
}

