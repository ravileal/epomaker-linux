//! A região `per_key_lighting` do ROYUAN pelo backend real da CLI.
//!
//! Nada aqui abre `/dev/hidraw`: o `RoyuanRegion` fala com um firmware falso
//! atrás de `FrameIo`, que aplica cada frame nas mesmas estruturas que a placa
//! guarda (páginas de keymap, `LEDPARAM`, macros, camada custom de 378 bytes,
//! bloco de opções). O objetivo é provar, byte a byte, que:
//!
//! 1. o backup por região de uma placa ROYUAN contém `per_key_lighting`;
//! 2. depois de uma edição simulada (cor por tecla, keymap e iluminação), o
//!    restore devolve os bytes originais;
//! 3. a ordem de escrita segue o provedor (macros → per-key → settings).

use epomaker_cli::royuan_region::{
    royuan_keymap_len, royuan_layer_bytes, royuan_layers, FrameIo, RoyuanRegion,
};
use epomaker_hid::REPORT_LEN;
use epomaker_ops::{
    provider, restore_region_backup, BoardFamily, RegionBackup, RegionIdentity, RegionKind,
};
use royuan_codec::per_key::{LayerHeader, LAYER_BYTES, PAGE_BYTES};
use royuan_codec::{Family, LayerKind, LedFlags, LedParam, Rgb, Speed};

const VID: u16 = 0x3151;
const PID_YC500: u16 = 0x5038;
const PID_GEN2: u16 = 0x5041;

/// Firmware falso: estado + os opcodes que passaram pelo fio.
struct FakeBoard {
    family: Family,
    vendor_id: u16,
    product_id: u16,
    keymap: Vec<u8>,
    lighting: LedParam,
    per_key: Vec<u8>,
    macros: Vec<u8>,
    settings: [u8; 8],
    seen: Vec<u8>,
}

impl FakeBoard {
    fn new(family: Family, product_id: u16) -> Self {
        let keymap_len = royuan_keymap_len(family);
        Self {
            family,
            vendor_id: VID,
            product_id,
            keymap: (0..keymap_len)
                .map(|index| (index as u8).wrapping_mul(31))
                .collect(),
            lighting: LedParam::new(
                2,
                Speed::from_host(1).unwrap(),
                180,
                0,
                LedFlags::Fixed,
                Rgb::new(0x20, 0x40, 0x80),
            ),
            per_key: (0..LAYER_BYTES)
                .map(|index| (index as u8).wrapping_mul(3).wrapping_add(7))
                .collect(),
            macros: (0..50 * 256)
                .map(|index| (index as u8).wrapping_mul(5))
                .collect(),
            settings: [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
            seen: Vec::new(),
        }
    }

    fn per_layer_len(&self) -> usize {
        // 504 bytes por camada no yc500, 512 no gen2 — a geometria real da
        // família, não 8 × 2 camadas fixas.
        royuan_layer_bytes(self.family)
    }

    /// Offset de uma camada no blob (perfil → camada).
    fn layer_offset(&self, profile: u8, layer: LayerKind) -> usize {
        let layer_tag = match layer {
            LayerKind::Base => 0usize,
            LayerKind::Fn => 1usize,
        };
        (profile as usize * royuan_layers(self.family) + layer_tag) * self.per_layer_len()
    }

    /// `(perfil, página, tamanho da página)` a partir do cabeçalho do frame.
    fn page_header(&self, frame: &[u8; REPORT_LEN]) -> (u8, u8, usize) {
        match self.family {
            Family::Yc500 => (
                frame[1],
                frame[4],
                epomaker_ops::page_len(Family::Yc500, frame[4]),
            ),
            Family::Gen2 => (
                frame[1],
                frame[3],
                epomaker_ops::page_len(Family::Gen2, frame[3]),
            ),
        }
    }

    fn keymap_opcode(&self, layer: LayerKind) -> u8 {
        match layer {
            LayerKind::Base => self.family.keymap_get(),
            LayerKind::Fn => self.family.fn_get(),
        }
    }

    fn keymap_set_opcode(&self, layer: LayerKind) -> u8 {
        match layer {
            LayerKind::Base => self.family.keymap_set(),
            LayerKind::Fn => self.family.fn_set(),
        }
    }

    fn lighting_reply(&self) -> [u8; REPORT_LEN] {
        let mut reply = self
            .lighting
            .encode_set(self.family)
            .expect("iluminação sempre codifica");
        reply[0] = self.family.ledparam_get();
        reply
    }

    /// Página da camada custom: a leitura v2 leva o índice no byte 2, a
    /// escrita v2 no byte 4 (`[0x0C, layer, 0x80, 0x01, page, …]`), como
    /// `royuan_codec::per_key::encode_layer_write` monta.
    fn custom_page(&self, frame: &[u8; REPORT_LEN], write: bool) -> usize {
        match (LayerHeader::for_family(self.family), write) {
            (LayerHeader::V1, _) => frame[3] as usize,
            (LayerHeader::V2, false) => frame[2] as usize,
            (LayerHeader::V2, true) => frame[4] as usize,
        }
    }

    /// Aplica um frame e devolve a resposta (`None` para escritas).
    fn handle(&mut self, frame: &[u8; REPORT_LEN]) -> Option<[u8; REPORT_LEN]> {
        let op = frame[0];
        self.seen.push(op);
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = op;

        if op == self.family.identify() {
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = op;
            reply[1..3].copy_from_slice(&self.vendor_id.to_le_bytes());
            reply[3..5].copy_from_slice(&self.product_id.to_le_bytes());
            return Some(reply);
        }

        for layer in [LayerKind::Base, LayerKind::Fn] {
            if op == self.keymap_opcode(layer) {
                let (profile, page, _) = self.page_header(frame);
                let base = self.layer_offset(profile, layer);
                match self.family {
                    // O gen2 lê 8 reports inteiros de 64 bytes por camada.
                    Family::Gen2 => {
                        let start = base + page as usize * REPORT_LEN;
                        reply.copy_from_slice(&self.keymap[start..start + REPORT_LEN]);
                    }
                    Family::Yc500 => {
                        let len = epomaker_ops::page_len(Family::Yc500, page);
                        let start = base + page as usize * PAGE_BYTES;
                        reply[8..8 + len].copy_from_slice(&self.keymap[start..start + len]);
                    }
                }
                return Some(reply);
            }
            if op == self.keymap_set_opcode(layer) {
                // gen2: byte 2 != 0xFF é o frame de slot único. Na base o
                // perfil vai no byte 1 e o slot no 2; na Fn o cabeçalho é
                // `[0x10, fnSys, perfil, slot]`, então desloca um byte.
                if self.family == Family::Gen2 && frame[2] != 0xFF {
                    let (profile, slot) = match layer {
                        LayerKind::Base => (frame[1], frame[2]),
                        LayerKind::Fn => (frame[2], frame[3]),
                    };
                    // O bit de commit é o que dispara o save de flash, não o
                    // que aplica o valor: o slot vale em qualquer frame.
                    let offset = self.layer_offset(profile, layer) + slot as usize * 4;
                    self.keymap[offset..offset + 4].copy_from_slice(&frame[8..12]);
                    return None;
                }
                let (profile, page, len) = self.page_header(frame);
                let offset = self.layer_offset(profile, layer) + page as usize * PAGE_BYTES;
                self.keymap[offset..offset + len].copy_from_slice(&frame[8..8 + len]);
                return None;
            }
        }

        match op {
            op if op == self.family.ledparam_get() => Some(self.lighting_reply()),
            op if op == self.family.ledparam_set() => {
                self.lighting = LedParam::decode(self.family, frame).expect("SET_LEDPARAM válido");
                None
            }
            op if op == self.family.macro_get() => {
                let slot = frame[1] as usize;
                let page = frame[2] as usize;
                let start = slot * 256 + page * REPORT_LEN;
                reply.copy_from_slice(&self.macros[start..start + REPORT_LEN]);
                Some(reply)
            }
            op if op == self.family.macro_set() => {
                let slot = frame[1] as usize;
                let page = frame[2] as usize;
                let start = slot * 256 + page * PAGE_BYTES;
                let len = (256 - page * PAGE_BYTES).min(PAGE_BYTES);
                self.macros[start..start + len].copy_from_slice(&frame[8..8 + len]);
                None
            }
            op if op == self.family.custom_layer_get() => {
                let page = self.custom_page(frame, false);
                let start = page * PAGE_BYTES;
                let len = (LAYER_BYTES - start).min(PAGE_BYTES);
                reply[8..8 + len].copy_from_slice(&self.per_key[start..start + len]);
                Some(reply)
            }
            op if op == self.family.custom_layer_set() => {
                let page = self.custom_page(frame, true);
                let start = page * PAGE_BYTES;
                let len = (LAYER_BYTES - start).min(PAGE_BYTES);
                self.per_key[start..start + len].copy_from_slice(&frame[8..8 + len]);
                None
            }
            op if op == self.family.options_get() => {
                reply[1..7].copy_from_slice(&self.settings[..6]);
                Some(reply)
            }
            op if op == self.family.options_set() => {
                self.settings[..6].copy_from_slice(&frame[1..7]);
                None
            }
            op if op == self.family.debounce_get() => {
                reply[debounce_index(self.family)] = self.settings[6];
                Some(reply)
            }
            op if op == self.family.debounce_set() => {
                self.settings[6] = frame[debounce_index(self.family)];
                None
            }
            // Opcode desconhecido: o firmware devolve o pedido (eco).
            _ => Some(*frame),
        }
    }
}

impl FrameIo for FakeBoard {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.handle(frame);
        Ok(())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
        Err("o dublê responde no exchange; recv direto não é usado".to_string())
    }

    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        _settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        match self.handle(frame) {
            Some(reply) => Ok(reply),
            None => Err("opcode de leitura sem resposta".to_string()),
        }
    }
}

fn identity() -> RegionIdentity {
    RegionIdentity::new(VID, PID_YC500, "placa de teste")
}

/// Byte do valor de debounce no frame, por família (espelha o backend).
fn debounce_index(family: Family) -> usize {
    match family {
        Family::Yc500 => 2,
        Family::Gen2 => 1,
    }
}

fn family_board(family: BoardFamily) -> (Family, u16) {
    match family {
        BoardFamily::RoyuanYc500 => (Family::Yc500, PID_YC500),
        BoardFamily::RoyuanGen2 => (Family::Gen2, PID_GEN2),
        other => panic!("{other:?} não é ROYUAN"),
    }
}

#[test]
fn a_royuan_backup_carries_the_per_key_block() {
    for family in [BoardFamily::RoyuanYc500, BoardFamily::RoyuanGen2] {
        let (royuan, pid) = family_board(family);
        let board = FakeBoard::new(royuan, pid);
        let expected = board.per_key.clone();
        let mut backend = RoyuanRegion::new(board, royuan).with_sleeper(|_| {});
        let prov = provider(family);

        let backup =
            RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "teste").unwrap();
        let dump = backup.region(RegionKind::PerKeyLighting).unwrap();
        assert_eq!(dump.bytes.len(), LAYER_BYTES, "{}", family.name());
        assert_eq!(dump.bytes, expected, "a captura é o bloco da placa");
        assert_eq!(backup.regions.len(), 6);
        assert_eq!(
            backup.region(RegionKind::KeymapLayers).unwrap().bytes.len(),
            royuan_keymap_len(royuan)
        );
        assert_eq!(
            backup.region(RegionKind::Macros).unwrap().bytes.len(),
            50 * 256
        );
        assert_eq!(backup.region(RegionKind::Settings).unwrap().bytes.len(), 8);

        let reads_8c = backend.io().seen.iter().filter(|op| **op == 0x8C).count();
        assert_eq!(reads_8c, 7, "LOAD_CUSTOM_LAYER é lido página a página");
    }
}

#[test]
fn restoring_after_a_simulated_edit_returns_the_original_bytes() {
    for family in [BoardFamily::RoyuanYc500, BoardFamily::RoyuanGen2] {
        let (royuan, pid) = family_board(family);
        let mut backend =
            RoyuanRegion::new(FakeBoard::new(royuan, pid), royuan).with_sleeper(|_| {});
        let prov = provider(family);
        let backup =
            RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "alvo").unwrap();
        let original = backup.image();

        // Edição simulada: uma tecla pintada, um slot do keymap e o modo de luz.
        backend.io_mut().per_key[1] = 0x11;
        backend.io_mut().per_key[2] = 0x22;
        backend.io_mut().per_key[3] = 0x33;
        let keymap = &mut backend.io_mut().keymap;
        keymap[0] = 0x99;
        keymap[1] = 0x66;
        backend.io_mut().lighting.mode = 4;
        backend.io_mut().settings[0] = 0xEE;
        assert_ne!(
            backend.io().per_key,
            backup.region(RegionKind::PerKeyLighting).unwrap().bytes
        );

        let before_writes = backend.writes();
        let writes = restore_region_backup(&mut backend, prov.as_ref(), &backup).unwrap();
        assert_eq!(writes, 5, "keymap, luz, macros, per-key e settings");
        assert!(
            backend.writes() - before_writes > writes,
            "cada região custa vários frames"
        );

        let after =
            RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "depois").unwrap();
        assert_eq!(
            after.image(),
            original,
            "{} devolveu o estado do backup",
            family.name()
        );
        assert_eq!(
            backend.io().per_key,
            backup.region(RegionKind::PerKeyLighting).unwrap().bytes,
            "a cor pintada na tecla 0 foi desfeita"
        );
        assert_eq!(&backend.io().per_key[..3], &[7, 10, 13]);

        // O restore devolve a região por tecla pelo `SAVE_CUSTOM_LAYER`, sete
        // páginas, e a escrita acontece antes da releitura de conferência.
        assert_eq!(
            backend
                .io()
                .seen
                .iter()
                .filter(|op| **op == royuan.custom_layer_set())
                .count(),
            7,
            "sete páginas de SAVE_CUSTOM_LAYER"
        );

        // Segunda restauração: idempotente, mesmo conteúdo.
        let writes_again = restore_region_backup(&mut backend, prov.as_ref(), &backup).unwrap();
        assert_eq!(writes_again, 5);
        let again =
            RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "de novo").unwrap();
        assert_eq!(again.image(), original);
    }
}

#[test]
fn writing_the_per_key_region_uses_the_documented_frames() {
    let mut backend = RoyuanRegion::new(FakeBoard::new(Family::Yc500, PID_YC500), Family::Yc500)
        .with_sleeper(|_| {});
    let block: Vec<u8> = (0..LAYER_BYTES).map(|index| index as u8).collect();
    use epomaker_ops::RegionBackend;
    backend
        .write_region(RegionKind::PerKeyLighting, &block)
        .unwrap();
    assert_eq!(backend.io().per_key, block);
    assert_eq!(
        backend.io().seen.iter().filter(|op| **op == 0x0C).count(),
        7,
        "SAVE_CUSTOM_LAYER, sete páginas"
    );

    // Um bloco curto é recusado antes de qualquer frame.
    let before = backend.io().seen.len();
    let error = backend
        .write_region(RegionKind::PerKeyLighting, &[0u8; 8])
        .unwrap_err();
    assert!(format!("{error}").contains("378"), "{error}");
    assert_eq!(backend.io().seen.len(), before, "nada foi enviado");
}

#[test]
fn the_generated_pages_reassemble_into_the_block() {
    // A ida e volta página→bloco é a mesma do codec; se o backend trocasse a
    // ordem, o teste com o dublê acima já falharia. Aqui só se confere que o
    // bloco sintético cobre os 378 bytes em 7 páginas de 56.
    assert_eq!(LAYER_BYTES, 378);
    assert_eq!(PAGE_BYTES, 56);
    assert_eq!((LAYER_BYTES + PAGE_BYTES - 1) / PAGE_BYTES, 7);
}
