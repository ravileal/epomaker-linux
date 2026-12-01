//! O caminho por região para as duas famílias ROYUAN.
//!
//! Até aqui o ROYUAN só tinha o caminho de páginas de [`crate::write_path`]:
//! oito perfis, duas camadas, `LEDPARAM` — e nada de cor por tecla. O modelo de
//! regiões de `epomaker-ops` já descreve seis regiões para yc500 e gen2,
//! incluindo `per_key_lighting`, mas a CLI não tinha um backend ROYUAN que o
//! implementasse sobre HID real: só o dublê de teste [`epomaker_ops::RegionSim`].
//!
//! Este módulo preenche esse buraco. Ele fala o fio diretamente (feature
//! reports de 64 bytes, sem `hidapi` no meio) atrás do trait [`FrameIo`], o que
//! deixa cada frame — inclusive os de cor por tecla — verificável com um
//! dublê de firmware, sem hardware.
//!
//! Regiões e fontes:
//!
//! * `identity` — `IDENTIFY` (0x8F), oito bytes;
//! * `keymap_layers` — páginas em bloco de `GET_KEYMATRIX`/`GET_FN`
//!   (`0x89`/`0x90` no yc500, `0x8A`/`0x90` no gen2), reescritas com
//!   `SET_KEYMATRIX`/`SET_FN` na mesma ordem perfil→camada→página;
//! * `lighting` — `LEDPARAM` (`0x87`/`0x07`), sete bytes;
//! * `macros` — `GET_MACRO` (0x8B) responde 64 bytes crus por `[slot, página]`,
//!   páginas 0..3; a escrita devolve páginas de 56 em `SET_MACRO` (`0x16` no
//!   yc500, `0x0B` no gen2), `re/analysis/he65v2/web/_src/PROTOCOL.md`
//!   ("Macros", 50 slots × 256 bytes);
//! * `per_key_lighting` — `LOAD_CUSTOM_LAYER` (0x8C) lê sete páginas de 56 e
//!   `SAVE_CUSTOM_LAYER` (0x0C) devolve as mesmas, com o cabeçalho v1/v2 que
//!   `royuan_codec::per_key` já codifica (126 teclas × 3 bytes = 378);
//! * `settings` — o bloco de opções como a placa o devolve
//!   (`GET_KBOPTION`, `0x86` no yc500, `0x89` no gen2) mais o debounce
//!   (`GET_DEBOUNCE`, `0x91`/`0x86`), oito bytes: seis do bloco de opções
//!   (o que cabe antes do checksum no byte 7), o debounce e uma reserva. A
//!   escrita devolve os seis bytes em `SET_KBOPTION` e o debounce no byte que a
//!   família documenta (2 no yc500, 1 no gen2). Os temporizadores de sleep
//!   ficam fora de propósito — a leitura devolve campos em offsets diferentes
//!   dos da escrita (`PROTOCOL.md`, "Sleep timers") e um restore cego poderia
//!   zerar temporizadores que não foram lidos.
//!
//! Toda leitura recusa o eco do próprio pedido (a assinatura de placa surda) e
//! todo frame de escrita passa pelo checksum `0xFF - sum` do `royuan_codec`.
//!
//! # Escrita por slot no gen2
//!
//! Reescrever a região inteira são 160 páginas (8 perfis × 2 camadas × 10
//! páginas) e foi o que deixou a HE65 V2 surda: o fornecedor nunca lê resposta
//! depois de um `SET` e ritma cada transferência com 10 ms. Por isso
//! [`RoyuanRegion::write_keymap`] lê o keymap atual, compara com o alvo e, se
//! no máximo [`SLOT_WRITE_LIMIT`] slots de quatro bytes mudam, manda só esses
//! com o frame de slot único medido (`0x0A` base, `0x10` Fn). Acima do teto, ou
//! quando a leitura falha, a região inteira volta pelo caminho de página.
//! Os dois caminhos dormem 10 ms antes de cada transferência e 100 ms depois da
//! última, e nenhum espera resposta. A espera é injetável para os testes.

use std::time::Duration;

use epomaker_hid::{packet, Transport, REPORT_LEN};
use epomaker_ops::{
    page_count, page_len, BoardFamily, OpError, RegionBackend, RegionKind, PROFILES,
};
use royuan_codec::macro_blob::{MACRO_BYTES, MACRO_SLOTS};
use royuan_codec::per_key::{
    decode_layers, encode_layer_read, encode_layer_write, LayerHeader, LAYER_BYTES,
};
use royuan_codec::{frame, ChecksumSlot, Family, KeymapPage, LayerKind, LedParam, Os, Speed};

/// Espera padrão entre enviar e ler, igual à do transporte da CLI.
pub const SETTLE_MS: u64 = 20;
/// Pausa do fornecedor antes de cada transferência de escrita (`SEND_TIME`).
pub const WRITE_PRE_MS: u64 = 10;
/// Pausa do fornecedor depois da última transferência de uma escrita.
pub const WRITE_POST_MS: u64 = 100;
/// Acima disto, o diff deixa de valer a pena e a região inteira é reescrita.
///
/// O frame de slot único grava um slot por transferência; 32 slots são 32
/// frames curtos. Uma camada cheia passa disso, e aí a página inteira (uma
/// transferência por página) sai mais barata e é o caminho já medido.
pub const SLOT_WRITE_LIMIT: usize = 32;
/// Bytes de um slot de keymap.
const SLOT_BYTES: usize = royuan_codec::keymap::SLOT_LEN;
/// Bytes úteis por página em bloco.
const BULK_PAYLOAD: usize = 56;
/// Offset do payload dentro do feature report.
const BULK_OFFSET: usize = 8;
/// Páginas de macro que a leitura devolve por slot (64 bytes crus cada).
const MACRO_READ_PAGES: usize = MACRO_BYTES / REPORT_LEN;
/// Páginas de macro que a escrita envia por slot (56 bytes úteis cada).
const MACRO_WRITE_PAGES: usize = (MACRO_BYTES + BULK_PAYLOAD - 1) / BULK_PAYLOAD;
/// Bytes do bloco de opções (`settings`).
const SETTINGS_BYTES: usize = 8;

/// O mínimo que o backend precisa do fio: enviar um report e ler outro.
///
/// `epomaker_hid::Transport` implementa; os testes usam um firmware falso. É o
/// mesmo desenho de `epomaker_hw::FeatureTransport`, mas local, porque este
/// módulo precisa de `exchange` com settle e de escritas sem resposta.
pub trait FrameIo {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String>;

    /// Envia, espera e lê. Um `Err` é timeout/transporte — nunca "sem resposta".
    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        self.send_frame(frame)?;
        std::thread::sleep(Duration::from_millis(settle_ms));
        self.recv_frame()
    }
}

impl FrameIo for Transport {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.send(frame).map_err(|error| error.to_string())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
        self.recv().map_err(|error| error.to_string())
    }
}

/// Backend de regiões de uma placa ROYUAN sobre um canal de feature reports.
pub struct RoyuanRegion<IO: FrameIo> {
    io: IO,
    family: Family,
    settle_ms: u64,
    reads: usize,
    writes: usize,
    pre_write: Duration,
    post_write: Duration,
    /// Quem dorme entre as transferências de escrita. O padrão é
    /// `std::thread::sleep`; os testes injetam um gravador e rodam sem espera.
    sleeper: Box<dyn FnMut(Duration)>,
}

impl RoyuanRegion<Transport> {
    /// Abre a coleção do fornecedor para uma placa ROYUAN.
    pub fn open(vendor_id: u16, product_id: u16, family: Family) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self::new(transport, family))
    }
}

impl<IO: FrameIo> RoyuanRegion<IO> {
    pub fn new(io: IO, family: Family) -> Self {
        Self {
            io,
            family,
            settle_ms: SETTLE_MS,
            reads: 0,
            writes: 0,
            pre_write: Duration::from_millis(WRITE_PRE_MS),
            post_write: Duration::from_millis(WRITE_POST_MS),
            sleeper: Box::new(std::thread::sleep),
        }
    }

    /// Ajusta a espera entre enviar e ler (testes com firmware lento).
    pub fn with_settle(mut self, settle_ms: u64) -> Self {
        self.settle_ms = settle_ms;
        self
    }

    /// Troca o ritmo das escritas (o padrão é o do fornecedor: 10 ms antes de
    /// cada transferência e 100 ms depois da última).
    pub fn with_pacing(mut self, before: Duration, after: Duration) -> Self {
        self.pre_write = before;
        self.post_write = after;
        self
    }

    /// Injeta quem dorme — os testes gravam as pausas em vez de esperá-las.
    pub fn with_sleeper<F>(mut self, sleeper: F) -> Self
    where
        F: FnMut(Duration) + 'static,
    {
        self.sleeper = Box::new(sleeper);
        self
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    /// Devolve o canal (testes leem o estado do firmware falso depois).
    pub fn into_inner(self) -> IO {
        self.io
    }

    /// O canal, por referência (inspeção do dublê em teste).
    pub fn io(&self) -> &IO {
        &self.io
    }

    pub fn io_mut(&mut self) -> &mut IO {
        &mut self.io
    }

    // ------------------------------------------------------------- primitivas

    /// `GET`: envia e exige uma resposta que não seja o nosso próprio frame.
    fn get(
        &mut self,
        opcode: u8,
        payload: &[u8],
        region: &str,
    ) -> Result<[u8; REPORT_LEN], OpError> {
        let request = packet(opcode, payload);
        let reply = self
            .io
            .exchange(&request, self.settle_ms)
            .map_err(|reason| OpError::ReadFailed {
                region: region.to_string(),
                reason,
            })?;
        self.reads += 1;
        if reply == request {
            return Err(OpError::ReadFailed {
                region: region.to_string(),
                reason: format!("0x{opcode:02x} voltou como eco do pedido; a placa não respondeu"),
            });
        }
        Ok(reply)
    }

    /// `SET`: um frame e nenhuma resposta esperada.
    fn put(&mut self, frame: [u8; REPORT_LEN], region: &str) -> Result<(), OpError> {
        self.io
            .send_frame(&frame)
            .map_err(|reason| OpError::WriteFailed {
                region: region.to_string(),
                reason,
            })?;
        self.writes += 1;
        Ok(())
    }

    fn family_scope(&self) -> BoardFamily {
        BoardFamily::from_royuan(self.family)
    }

    // --------------------------------------------------------------- leituras

    fn read_identity(&mut self) -> Result<Vec<u8>, OpError> {
        let reply = self.get(self.family.identify(), &[], "identity")?;
        Ok(reply[..8].to_vec())
    }

    fn read_keymap(&mut self) -> Result<Vec<u8>, OpError> {
        let region = "keymap_layers";
        let mut out = Vec::with_capacity(royuan_keymap_len(self.family));
        // Medido na HE65 V2: 0x90 (GET_FN) volta eco nessa placa e a deixa surda.
        // Ler só a camada base até o 0x90 ter resposta medida; a camada Fn entra
        // como zeros e quem for escrever precisa reconhecê-la como desconhecida.
        let layers: &[LayerKind] = match self.family {
            Family::Gen2 => &[LayerKind::Base],
            Family::Yc500 => &[LayerKind::Base, LayerKind::Fn],
        };
        let base_len: usize = (0..page_count(self.family))
            .map(|page| page_len(self.family, page))
            .sum();
        for profile in 0..PROFILES {
            for layer in layers {
                for page in 0..page_count(self.family) {
                    let len = page_len(self.family, page);
                    let opcode = match layer {
                        LayerKind::Base => self.family.keymap_get(),
                        LayerKind::Fn => self.family.fn_get(),
                    };
                    let reply = self
                        .get(opcode, &page_header(self.family, profile, page, len), region)
                        .map_err(|error| OpError::ReadFailed {
                            region: format!("{region} (perfil {profile}, página {page})"),
                            reason: error.to_string(),
                        })?;
                    out.extend_from_slice(&reply[BULK_OFFSET..BULK_OFFSET + len]);
                }
            }
            if layers.len() == 1 {
                out.extend(std::iter::repeat_n(0u8, base_len));
            }
        }
        Ok(out)
    }

    fn read_lighting(&mut self) -> Result<Vec<u8>, OpError> {
        let reply = self.get(self.family.ledparam_get(), &[], "lighting")?;
        let value = LedParam::decode(self.family, &reply).map_err(|error| OpError::ReadFailed {
            region: "lighting".to_string(),
            reason: error.to_string(),
        })?;
        Ok(epomaker_ops::keyboard::lighting_bytes(value, self.family).to_vec())
    }

    fn read_macros(&mut self) -> Result<Vec<u8>, OpError> {
        let opcode = self.family.macro_get();
        let mut out = Vec::with_capacity(MACRO_SLOTS as usize * MACRO_BYTES);
        for slot in 0..MACRO_SLOTS {
            for page in 0..MACRO_READ_PAGES {
                let request = packet(opcode, &[slot, page as u8]);
                let reply = self
                    .io
                    .exchange(&request, self.settle_ms)
                    .map_err(|reason| OpError::ReadFailed {
                        region: "macros".to_string(),
                        reason,
                    })?;
                self.reads += 1;
                // A resposta de macro é o blob cru (sem eco de opcode); só o
                // eco literal do nosso pedido é recusado.
                if reply == request {
                    return Err(OpError::ReadFailed {
                        region: "macros".to_string(),
                        reason: format!(
                            "0x{opcode:02x} slot {slot} página {page} voltou como eco do pedido"
                        ),
                    });
                }
                out.extend_from_slice(&reply);
            }
        }
        Ok(out)
    }

    fn read_per_key(&mut self) -> Result<Vec<u8>, OpError> {
        let header = LayerHeader::for_family(self.family);
        let requests =
            encode_layer_read(self.family, header, 0).map_err(|error| OpError::ReadFailed {
                region: "per_key_lighting".to_string(),
                reason: error.to_string(),
            })?;
        let mut replies = Vec::with_capacity(requests.len());
        for request in requests {
            let reply = self
                .io
                .exchange(&request, self.settle_ms)
                .map_err(|reason| OpError::ReadFailed {
                    region: "per_key_lighting".to_string(),
                    reason,
                })?;
            self.reads += 1;
            if reply == request {
                return Err(OpError::ReadFailed {
                    region: "per_key_lighting".to_string(),
                    reason: "0x8c voltou como eco do pedido; a placa não respondeu".to_string(),
                });
            }
            replies.push(reply);
        }
        let bytes = decode_layers(header, &replies).map_err(|error| OpError::ReadFailed {
            region: "per_key_lighting".to_string(),
            reason: error.to_string(),
        })?;
        debug_assert_eq!(bytes.len(), LAYER_BYTES);
        Ok(bytes)
    }

    fn read_settings(&mut self) -> Result<Vec<u8>, OpError> {
        let reply = self.get(self.family.options_get(), &[], "settings")?;
        // Seis bytes do bloco de opções cabem antes do checksum (byte 7); o
        // debounce vem do seu próprio GET, e o oitavo byte é reserva.
        let mut bytes = reply[1..7].to_vec();
        let debounce = self.get(self.family.debounce_get(), &[], "settings")?;
        bytes.push(debounce[debounce_value_index(self.family)]);
        bytes.push(0);
        Ok(bytes)
    }

    // --------------------------------------------------------------- escritas

    /// Dorme o ritmo do fornecedor: 10 ms antes de cada transferência.
    fn pace_before_transfer(&mut self) {
        let duration = self.pre_write;
        (self.sleeper)(duration);
    }

    /// Dorme o ritmo do fornecedor: 100 ms depois da última transferência.
    fn pace_after_last(&mut self) {
        let duration = self.post_write;
        (self.sleeper)(duration);
    }

    /// Slots que diferem entre o que a placa devolveu e o alvo.
    ///
    /// Devolve `None` quando passam de `limit` — aí o chamador volta para a
    /// página inteira. A varredura é por camada e por slot de 4 bytes, na mesma
    /// ordem do blob (`perfil → camada → slot`).
    fn differing_slots(
        &self,
        current: &[u8],
        target: &[u8],
        limit: usize,
    ) -> Option<Vec<SlotChange>> {
        let per_layer = royuan_keymap_len(self.family) / (PROFILES as usize * 2);
        let mut changes = Vec::new();
        for profile in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                let layer_tag = match layer {
                    LayerKind::Base => 0usize,
                    LayerKind::Fn => 1usize,
                };
                let start = (profile as usize * 2 + layer_tag) * per_layer;
                let old = &current[start..start + per_layer];
                let new = &target[start..start + per_layer];
                for slot in 0..per_layer / SLOT_BYTES {
                    let at = slot * SLOT_BYTES;
                    if old[at..at + SLOT_BYTES] == new[at..at + SLOT_BYTES] {
                        continue;
                    }
                    if changes.len() == limit {
                        return None;
                    }
                    let mut value = [0u8; SLOT_BYTES];
                    value.copy_from_slice(&new[at..at + SLOT_BYTES]);
                    changes.push(SlotChange {
                        profile,
                        layer,
                        slot: slot as u8,
                        value,
                    });
                }
            }
        }
        Some(changes)
    }

    /// O frame de slot único do gen2: `0a perfil slot 00 00 01 00 ck` na
    /// camada base e `10 fnSys perfil slot 00 01 00 ck` na Fn, com o valor de
    /// quatro bytes no offset 8 — o frame do `setKeyConfigSimple` medido na
    /// HE65 V2 (`re/analysis/keymap-write/REPORT.md`).
    fn slot_frame(&self, change: &SlotChange) -> Result<[u8; REPORT_LEN], OpError> {
        let (opcode, fields) = match change.layer {
            LayerKind::Base => (
                self.family.keymap_set(),
                [change.profile, change.slot, 0, 0, 1, 0],
            ),
            // `SET_FN`: o cabeçalho do fornecedor é `[0x10, fnSys, perfil, slot]`
            // (`setFnKeyConfigSimple`), com `fnSys = 0` para Windows. O commit
            // fica no byte 5 e o `os` no 6, como na camada base.
            LayerKind::Fn => (
                self.family.fn_set(),
                [0, change.profile, change.slot, 0, 1, 0],
            ),
        };
        let mut report = frame::frame_with(opcode, &fields);
        frame::place_payload(&mut report, BULK_OFFSET, &change.value).map_err(|error| {
            OpError::WriteFailed {
                region: "keymap_layers".to_string(),
                reason: error.to_string(),
            }
        })?;
        Ok(frame::seal(report, ChecksumSlot::Byte7))
    }

    /// Escreve só os slots que mudaram, um frame cada, sem esperar resposta.
    fn write_slots(&mut self, changes: &[SlotChange], region: &str) -> Result<(), OpError> {
        if changes.is_empty() {
            return Ok(());
        }
        for change in changes {
            let report = self.slot_frame(change)?;
            self.pace_before_transfer();
            self.put(report, region)?;
        }
        self.pace_after_last();
        Ok(())
    }

    fn write_keymap(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "keymap_layers";
        let expected = royuan_keymap_len(self.family);
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!("{expected} bytes esperados, {} recebidos", bytes.len()),
            });
        }
        // Só o gen2 tem o frame de slot único medido (`0x0A` base / `0x10` Fn).
        // Lê o estado atual, faz o diff e, se poucos slots mudam, manda só eles.
        // Leitura falha ou diff grande caem na página inteira, como antes.
        if self.family == Family::Gen2 {
            if let Ok(current) = self.read_keymap() {
                if current.len() == expected {
                    if let Some(changes) = self.differing_slots(&current, bytes, SLOT_WRITE_LIMIT) {
                        return self.write_slots(&changes, region);
                    }
                }
            }
        }
        self.write_keymap_pages(bytes)
    }

    /// Caminho antigo: uma página em bloco por transferência, região inteira.
    fn write_keymap_pages(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "keymap_layers";
        let mut offset = 0usize;
        for profile in 0..PROFILES {
            for layer in [LayerKind::Base, LayerKind::Fn] {
                for page in 0..page_count(self.family) {
                    let len = page_len(self.family, page);
                    let payload = &bytes[offset..offset + len];
                    offset += len;
                    let mut report = match self.family {
                        Family::Yc500 => KeymapPage::yc500(layer, profile, page, payload),
                        Family::Gen2 => {
                            let last = page == page_count(self.family) - 1;
                            let mut page_report =
                                KeymapPage::gen2(profile, page, Os::Win, last, payload);
                            page_report.layer = layer;
                            page_report
                        }
                    }
                    .encode()
                    .map_err(|error| OpError::WriteFailed {
                        region: region.to_string(),
                        reason: error.to_string(),
                    })?;
                    // O opcode do frame vem da família; a tabela é a mesma do
                    // provedor de regiões.
                    let want = match layer {
                        LayerKind::Base => self.family.keymap_set(),
                        LayerKind::Fn => self.family.fn_set(),
                    };
                    if report[0] != want {
                        report[0] = want;
                        report = frame::seal(report, ChecksumSlot::Byte7);
                    }
                    self.pace_before_transfer();
                    self.put(report, region)?;
                }
            }
        }
        self.pace_after_last();
        Ok(())
    }

    fn write_lighting(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "lighting";
        if bytes.len() != 7 {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!("7 bytes esperados, {} recebidos", bytes.len()),
            });
        }
        let speed =
            Speed::from_wire(self.family, bytes[1]).map_err(|error| OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            })?;
        let value = LedParam::new(
            bytes[0],
            speed,
            bytes[2],
            bytes[3] >> 4,
            royuan_codec::LedFlags::from_code(bytes[3]),
            royuan_codec::Rgb::from_wire(bytes[4], bytes[5], bytes[6]),
        );
        let report = value
            .encode_set(self.family)
            .map_err(|error| OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            })?;
        self.put(report, region)
    }

    fn write_macros(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "macros";
        let expected = MACRO_SLOTS as usize * MACRO_BYTES;
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!("{expected} bytes esperados, {} recebidos", bytes.len()),
            });
        }
        let opcode = self.family.macro_set();
        for slot in 0..MACRO_SLOTS {
            let slot_bytes = &bytes[slot as usize * MACRO_BYTES..(slot as usize + 1) * MACRO_BYTES];
            for page in 0..MACRO_WRITE_PAGES {
                let start = page * BULK_PAYLOAD;
                let len = (MACRO_BYTES - start).min(BULK_PAYLOAD);
                let last = page + 1 == MACRO_WRITE_PAGES;
                let fields = [
                    opcode,
                    slot,
                    page as u8,
                    BULK_PAYLOAD as u8,
                    u8::from(last),
                    0,
                    0,
                ];
                let mut report = frame::frame_with(opcode, &fields[1..]);
                frame::place_payload(&mut report, BULK_OFFSET, &slot_bytes[start..start + len])
                    .map_err(|error| OpError::WriteFailed {
                        region: region.to_string(),
                        reason: error.to_string(),
                    })?;
                let report = frame::seal(report, ChecksumSlot::Byte7);
                self.put(report, region)?;
            }
        }
        Ok(())
    }

    fn write_per_key(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "per_key_lighting";
        if bytes.len() != LAYER_BYTES {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!("{LAYER_BYTES} bytes esperados, {} recebidos", bytes.len()),
            });
        }
        let header = LayerHeader::for_family(self.family);
        let frames = encode_layer_write(self.family, header, 0, bytes).map_err(|error| {
            OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            }
        })?;
        for report in frames {
            self.put(report, region)?;
        }
        Ok(())
    }

    fn write_settings(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "settings";
        if bytes.len() != SETTINGS_BYTES {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!(
                    "{SETTINGS_BYTES} bytes esperados, {} recebidos",
                    bytes.len()
                ),
            });
        }
        // O bloco de opções vai em dois frames: os seis bytes que cabem antes do
        // checksum em `SET_KBOPTION`, e o debounce no seu próprio `SET`,
        // no byte que a família documenta (2 no yc500, 1 no gen2).
        let options = frame::frame_with(self.family.options_set(), &bytes[..6]);
        self.put(frame::seal(options, ChecksumSlot::Byte7), region)?;

        let mut debounce = [0u8; REPORT_LEN];
        debounce[0] = self.family.debounce_set();
        debounce[debounce_value_index(self.family)] = bytes[6];
        self.put(frame::seal(debounce, ChecksumSlot::Byte7), region)
    }
}

/// Byte onde o valor de debounce mora no frame, por família.
fn debounce_value_index(family: Family) -> usize {
    match family {
        Family::Yc500 => 2,
        Family::Gen2 => 1,
    }
}

/// Um slot que difere entre o que a placa devolveu e o alvo da escrita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SlotChange {
    profile: u8,
    layer: LayerKind,
    slot: u8,
    /// Os quatro bytes que vão para o offset 8 do frame.
    value: [u8; SLOT_BYTES],
}

impl<IO: FrameIo> RegionBackend for RoyuanRegion<IO> {
    fn family(&self) -> BoardFamily {
        self.family_scope()
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
        match kind {
            RegionKind::Identity => self.read_identity(),
            RegionKind::KeymapLayers => self.read_keymap(),
            RegionKind::Lighting => self.read_lighting(),
            RegionKind::Macros => self.read_macros(),
            RegionKind::PerKeyLighting => self.read_per_key(),
            RegionKind::Settings => self.read_settings(),
        }
    }

    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
        match kind {
            // Identidade é somente leitura: o provedor não declara opcode de
            // escrita, então a invariante não a reescreve.
            RegionKind::Identity => Ok(()),
            RegionKind::KeymapLayers => self.write_keymap(bytes),
            RegionKind::Lighting => self.write_lighting(bytes),
            RegionKind::Macros => self.write_macros(bytes),
            RegionKind::PerKeyLighting => self.write_per_key(bytes),
            RegionKind::Settings => self.write_settings(bytes),
        }
    }

    fn writes(&self) -> usize {
        self.writes
    }
}

/// Cabeçalho de leitura de uma página em bloco.
///
/// `len` só existe no yc500; no gen2 o byte 4 é o seletor `son`, não o tamanho.
/// Medido na HE65 V2: mandar `len` ali faz a placa parar de responder até replug,
/// enquanto `8a perfil ff pagina son 00 00` devolve a página inteira.
fn page_header(family: Family, profile: u8, page: u8, len: usize) -> [u8; 6] {
    match family {
        Family::Yc500 => [profile, 0xF8, 1, page, 0, 0],
        Family::Gen2 => {
            let _ = len;
            [profile, 0xFF, page, 0, 0, 0]
        }
    }
}

/// Tamanho do blob de keymap de uma família ROYUAN.
pub fn royuan_keymap_len(family: Family) -> usize {
    PROFILES as usize
        * 2
        * (0..page_count(family))
            .map(|page| page_len(family, page))
            .sum::<usize>()
}

/// Offset de um slot no blob de keymap (perfil → camada → slot).
pub fn royuan_slot_offset(
    family: Family,
    profile: u8,
    layer: LayerKind,
    slot: u16,
) -> Result<usize, OpError> {
    if profile >= PROFILES {
        return Err(OpError::Unaddressable {
            region: format!("perfil {profile}"),
            reason: format!("o protocolo endereça {PROFILES} perfis"),
        });
    }
    if slot as usize >= royuan_codec::keymap::SLOTS_PER_LAYER {
        return Err(OpError::Unaddressable {
            region: format!("slot {slot}"),
            reason: format!(
                "a camada tem {} slots",
                royuan_codec::keymap::SLOTS_PER_LAYER
            ),
        });
    }
    let per_layer = royuan_keymap_len(family) / (PROFILES as usize * 2);
    let layer_tag = match layer {
        LayerKind::Base => 0usize,
        LayerKind::Fn => 1usize,
    };
    // As páginas são contíguas: o slot `s` começa no byte `4s` da camada. No
    // yc500 a camada tem 504 bytes (9 × 56), então os slots 126 e 127 não
    // cabem — mesma razão pela qual o protocolo não os transmite.
    let offset = (profile as usize * 2 + layer_tag) * per_layer
        + slot as usize * royuan_codec::keymap::SLOT_LEN;
    if offset + royuan_codec::keymap::SLOT_LEN > royuan_keymap_len(family) {
        return Err(OpError::Unaddressable {
            region: format!("slot {slot}"),
            reason: format!(
                "a camada {} tem {per_layer} bytes; este slot cai fora",
                family.name()
            ),
        });
    }
    Ok(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_len_matches_the_region_provider() {
        assert_eq!(
            royuan_keymap_len(Family::Yc500),
            epomaker_ops::region::ROYUAN_KEYMAP_YC500
        );
        assert_eq!(
            royuan_keymap_len(Family::Gen2),
            epomaker_ops::region::ROYUAN_KEYMAP_GEN2
        );
    }

    #[test]
    fn slot_offset_addresses_profile_layer_and_slot() {
        // Cada slot tem quatro bytes; o primeiro slot da camada Fn do perfil 1
        // começa depois de um keymap inteiro de perfil mais a camada base.
        let per_layer = royuan_keymap_len(Family::Yc500) / (PROFILES as usize * 2);
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 0).unwrap(),
            0
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 1).unwrap(),
            4
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 1, LayerKind::Base, 0).unwrap(),
            per_layer * 2
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Fn, 0).unwrap(),
            per_layer
        );
        assert!(royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 200).is_err());
    }

    #[test]
    fn the_page_header_matches_each_family_layout() {
        assert_eq!(page_header(Family::Yc500, 2, 3, 56), [2, 0xF8, 1, 3, 0, 0]);
        assert_eq!(page_header(Family::Gen2, 2, 9, 8), [2, 0xFF, 9, 0, 0, 0]);
    }

    // ------------------------------------------------- escrita por slot (gen2)

    use std::cell::RefCell;
    use std::rc::Rc;

    /// Firmware falso do keymap: responde as páginas lidas e anota todo frame
    /// enviado. `send_frame` nunca responde — uma escrita que esperasse réplica
    /// falharia aqui, como na placa.
    struct KeymapBoard {
        keymap: Vec<u8>,
        sent: Vec<[u8; REPORT_LEN]>,
        fail_reads: bool,
    }

    impl KeymapBoard {
        fn new(keymap: Vec<u8>) -> Self {
            Self {
                keymap,
                sent: Vec::new(),
                fail_reads: false,
            }
        }

        fn handle(&mut self, frame: &[u8; REPORT_LEN]) -> Option<[u8; REPORT_LEN]> {
            if self.fail_reads || frame[0] != Family::Gen2.keymap_get() {
                return None;
            }
            let profile = frame[1] as usize;
            let page = frame[3] as usize;
            let len = page_len(Family::Gen2, page as u8);
            let per_layer = royuan_keymap_len(Family::Gen2) / (PROFILES as usize * 2);
            // O backend só lê a camada base no gen2 (0x90 volta eco).
            let start = profile * 2 * per_layer + page * BULK_PAYLOAD;
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = frame[0];
            reply[BULK_OFFSET..BULK_OFFSET + len].copy_from_slice(&self.keymap[start..start + len]);
            Some(reply)
        }
    }

    impl FrameIo for KeymapBoard {
        fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            Ok(())
        }

        fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
            Err("o dublê responde no exchange".to_string())
        }

        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.handle(frame)
                .ok_or_else(|| "leitura sem resposta".to_string())
        }
    }

    fn slot_value(family: Family, profile: u8, layer: LayerKind, slot: u16) -> usize {
        royuan_slot_offset(family, profile, layer, slot).unwrap()
    }

    fn put_slot(
        bytes: &mut [u8],
        family: Family,
        profile: u8,
        layer: LayerKind,
        slot: u16,
        value: [u8; 4],
    ) {
        let at = slot_value(family, profile, layer, slot);
        bytes[at..at + 4].copy_from_slice(&value);
    }

    fn empty_keymap() -> Vec<u8> {
        vec![0u8; royuan_keymap_len(Family::Gen2)]
    }

    fn write(region: &mut RoyuanRegion<KeymapBoard>, target: &[u8]) {
        region
            .write_region(RegionKind::KeymapLayers, target)
            .unwrap();
    }

    fn hid(usage: u8) -> [u8; 4] {
        [0x00, 0x00, usage, 0x00]
    }

    #[test]
    fn a_one_slot_diff_sends_exactly_the_vendor_slot_frame() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family).with_sleeper(|_| {});
        write(&mut region, &target);
        let sent = &region.io().sent;

        assert_eq!(sent.len(), 1, "só o slot que mudou vai pro fio");
        let mut expected = [0u8; REPORT_LEN];
        expected[..12].copy_from_slice(&[
            0x0a, 0x00, 0x0c, 0x00, 0x00, 0x01, 0x00, 0xe8, 0x00, 0x00, 0x0a, 0x00,
        ]);
        assert_eq!(
            sent[0], expected,
            "frame do setKeyConfigSimple, byte a byte"
        );
        assert_eq!(region.writes(), 1);
    }

    #[test]
    fn a_two_slot_diff_sends_two_frames_and_no_page() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));
        put_slot(&mut target, family, 3, LayerKind::Base, 40, hid(0x35));

        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family).with_sleeper(|_| {});
        write(&mut region, &target);
        let sent = &region.io().sent;

        assert_eq!(sent.len(), 2);
        assert_eq!((sent[0][0], sent[0][1], sent[0][2]), (0x0a, 0, 12));
        assert_eq!((sent[1][0], sent[1][1], sent[1][2]), (0x0a, 3, 40));
        assert_eq!(&sent[0][8..12], &hid(0x0A));
        assert_eq!(&sent[1][8..12], &hid(0x35));
        assert!(
            sent.iter().all(|frame| frame[2] != 0xFF),
            "nenhuma página em bloco"
        );
        for frame in sent {
            frame::verify(frame, ChecksumSlot::Byte7).unwrap();
            assert_eq!(frame[5], 1, "commit imediato");
        }
    }

    #[test]
    fn an_fn_slot_uses_the_set_fn_header() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        put_slot(&mut target, family, 2, LayerKind::Fn, 5, hid(0x06));

        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family).with_sleeper(|_| {});
        write(&mut region, &target);
        let sent = &region.io().sent;

        assert_eq!(sent.len(), 1);
        let frame = &sent[0];
        assert_eq!((frame[0], frame[1], frame[2], frame[3]), (0x10, 0, 2, 5));
        assert_eq!(frame[5], 1, "commit imediato");
        assert_eq!(&frame[8..12], &hid(0x06));
        frame::verify(frame, ChecksumSlot::Byte7).unwrap();
    }

    #[test]
    fn a_whole_region_change_falls_back_to_page_frames() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        // 40 slots > 32: o diff deixa de valer a pena.
        for slot in 0..40u16 {
            put_slot(
                &mut target,
                family,
                0,
                LayerKind::Base,
                slot,
                hid(slot as u8),
            );
        }

        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family).with_sleeper(|_| {});
        write(&mut region, &target);
        let sent = &region.io().sent;

        assert_eq!(sent.len(), 8 * 2 * 10, "8 perfis × 2 camadas × 10 páginas");
        assert!(
            sent.iter().all(|frame| frame[2] == 0xFF),
            "o caminho de página usa o sentinela 0xFF"
        );
        assert_eq!(sent[0][0], 0x0a);
        assert_eq!(
            &sent[0][3..7],
            &[0, 56, 0, 0],
            "página 0, 56 bytes, sem commit"
        );
        let last_of_layer = &sent[9];
        assert_eq!(
            (last_of_layer[3], last_of_layer[4], last_of_layer[5]),
            (9, 8, 1)
        );
    }

    #[test]
    fn a_failed_read_falls_back_to_page_frames() {
        let family = Family::Gen2;
        let mut target = empty_keymap();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let mut board = KeymapBoard::new(empty_keymap());
        board.fail_reads = true;
        let mut region = RoyuanRegion::new(board, family).with_sleeper(|_| {});
        write(&mut region, &target);

        assert_eq!(region.io().sent.len(), 8 * 2 * 10);
        assert!(region.io().sent.iter().all(|frame| frame[2] == 0xFF));
    }

    #[test]
    fn the_vendor_pacing_wraps_the_slot_path() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));
        write(&mut region, &target);

        assert_eq!(*log.borrow(), vec![10, 100], "10 ms antes, 100 ms depois");
    }

    #[test]
    fn the_vendor_pacing_wraps_the_page_path() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut target = current.clone();
        for slot in 0..40u16 {
            put_slot(
                &mut target,
                family,
                0,
                LayerKind::Base,
                slot,
                hid(slot as u8),
            );
        }

        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(KeymapBoard::new(current), family)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));
        write(&mut region, &target);

        let delays = log.borrow();
        assert_eq!(delays.len(), 8 * 2 * 10 + 1);
        assert!(delays[..delays.len() - 1].iter().all(|ms| *ms == 10));
        assert_eq!(*delays.last().unwrap(), 100, "uma única pausa de 100 ms");
        assert_eq!(delays.iter().filter(|ms| **ms == 100).count(), 1);
    }

    #[test]
    fn an_unchanged_region_writes_nothing() {
        let family = Family::Gen2;
        let current = empty_keymap();
        let mut region =
            RoyuanRegion::new(KeymapBoard::new(current.clone()), family).with_sleeper(|_| {});
        write(&mut region, &current);
        assert!(region.io().sent.is_empty());
        assert_eq!(region.writes(), 0);
    }
}
