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
        }
    }

    /// Ajusta a espera entre enviar e ler (testes com firmware lento).
    pub fn with_settle(mut self, settle_ms: u64) -> Self {
        self.settle_ms = settle_ms;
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

    fn write_keymap(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "keymap_layers";
        let expected = royuan_keymap_len(self.family);
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: format!("{expected} bytes esperados, {} recebidos", bytes.len()),
            });
        }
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
                    self.put(report, region)?;
                }
            }
        }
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
}
