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
    provider, restore_region_backup, restore_region_backup_report, BoardFamily, RegionBackend,
    RegionBackup, RegionIdentity, RegionKind, RegionRestore,
};
use royuan_codec::per_key::{LayerHeader, LAYER_BYTES, PAGE_BYTES};
use royuan_codec::{Family, LayerKind, LedFlags, LedParam, Rgb, Speed};

const VID: u16 = 0x3151;
const PID_YC500: u16 = 0x5038;
const PID_GEN2: u16 = 0x5041;

/// Captura de hardware da HE65 V2 (schema 2), não incluída no repo público.
const REAL_SCHEMA2_CAPTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/he65v2-schema2.epbk"
);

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
    /// A placa medida que grava macro e não deixa reler: todo `GET_MACRO` volta
    /// como eco do pedido (o hidraw devolve o último buffer de saída).
    macro_echo: bool,
    /// A placa medida que reescreve o preenchimento do slot de macro: ao gravar,
    /// o que estava depois do terminador `0x00 0x00` vira `0x00` e o `0xFF` do
    /// backup não volta (mesma medição do `macro_echo`, outra face dela).
    macro_normalize_filler: bool,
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
            macro_echo: false,
            macro_normalize_filler: false,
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
                if self.macro_echo {
                    return Some(*frame);
                }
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
                // O byte 3 é o tamanho real do payload da página: 56 nas cheias
                // e 32 na última, porque 256 não é múltiplo de 56. A placa não
                // inventa bytes — uma página que declare mais do que o slot
                // ainda tem seria a sobra de zeros que corrompia a região.
                let len = frame[3] as usize;
                assert!(
                    len <= PAGE_BYTES && start + len <= (slot + 1) * 256,
                    "página {page} do slot {slot} declara {len} bytes; o slot acaba em {}",
                    (slot + 1) * 256
                );
                self.macros[start..start + len].copy_from_slice(&frame[8..8 + len]);
                if self.macro_normalize_filler {
                    // Medição na HE65 V2: o firmware não guarda o 0xFF de
                    // preenchimento — depois do terminador do slot, o que
                    // volta é 0x00.
                    let slot_start = slot * 256;
                    let slot_end = slot_start + 256;
                    let used = epomaker_ops::region::macro_slot_content_len(
                        &self.macros[slot_start..slot_end],
                    );
                    for byte in &mut self.macros[slot_start + used..slot_end] {
                        if *byte == 0xFF {
                            *byte = 0x00;
                        }
                    }
                }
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
            // Medido na HE65 V2: 0x84 (perfil) e 0x91 (sleep) respondem. A
            // placa copia o pedido e sobrescreve o payload, então o perfil 0
            // volta como RESPOSTA_VAZIA (mesmo checksum, payload zerado).
            op if op == self.family.profile_get() => {
                let mut reply = *frame;
                reply[1] = 0;
                Some(reply)
            }
            op if op == self.family.sleep_get() => {
                let mut reply = *frame;
                reply[1..4].copy_from_slice(&[0x0C, 0x1E, 0x78]);
                Some(reply)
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
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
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
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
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
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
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
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    // A ida e volta página→bloco é a mesma do codec; se o backend trocasse a
    // ordem, o teste com o dublê acima já falharia. Aqui só se confere que o
    // bloco sintético cobre os 378 bytes em 7 páginas de 56.
    assert_eq!(LAYER_BYTES, 378);
    assert_eq!(PAGE_BYTES, 56);
    assert_eq!((LAYER_BYTES + PAGE_BYTES - 1) / PAGE_BYTES, 7);
}

// ------------------------------------------------- leitura de macro em eco

/// O caso medido na HE65 V2: a placa grava os macros e, na conferência, todo
/// `GET_MACRO` volta como eco do pedido. O restore **não pode abortar** — e
/// também não pode dizer que conferiu o que não leu.
#[test]
fn a_macro_read_that_echoes_is_unverifiable_and_does_not_abort_the_restore() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (royuan, pid) = family_board(BoardFamily::RoyuanGen2);
    let mut backend = RoyuanRegion::new(FakeBoard::new(royuan, pid), royuan).with_sleeper(|_| {});
    let prov = provider(BoardFamily::RoyuanGen2);
    let backup = RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "alvo").unwrap();
    let macro_target = backup.region(RegionKind::Macros).unwrap().bytes.clone();
    let keymap_target = backend.io().keymap.clone();

    // Edição simulada e, então, a placa que só grava: `0x8b` sempre volta eco.
    backend.io_mut().keymap[0..4].copy_from_slice(&[0x99, 0x99, 0x99, 0x99]);
    backend.io_mut().macro_echo = true;
    let macro_sets_before = backend
        .io()
        .seen
        .iter()
        .filter(|op| **op == royuan.macro_set())
        .count();

    let report = restore_region_backup_report(&mut backend, prov.as_ref(), &backup)
        .expect("eco na conferência não aborta o restore");

    // 1) macros: escrita saiu, leitura de volta não veio, motivo medido.
    let macros = report.line(RegionKind::Macros).expect("linha dos macros");
    match &macros.outcome {
        RegionRestore::Unverifiable { reason } => {
            assert!(
                reason.contains("leitura de conferência falhou"),
                "{reason}"
            );
            assert!(reason.contains("0x8b slot 0 página 0"), "{reason}");
            assert!(reason.contains("voltou como eco do pedido"), "{reason}");
        }
        other => panic!("macros deveria ser não conferível, veio {other:?}"),
    }
    assert_eq!(macros.bytes, 50 * 256);
    assert_eq!(
        macros.writes, 250,
        "5 páginas de 56 × 50 slots: a escrita não foi enfraquecida"
    );
    assert_eq!(
        backend
            .io()
            .seen
            .iter()
            .filter(|op| **op == royuan.macro_set())
            .count()
            - macro_sets_before,
        250,
        "os 250 frames de SET_MACRO saíram mesmo com a releitura em eco"
    );
    assert_eq!(
        backend.io().macros,
        macro_target,
        "o firmware falso recebeu o blob do backup"
    );

    // 2) keymap: restaurado **e** conferido.
    assert_eq!(
        report.line(RegionKind::KeymapLayers).unwrap().outcome,
        RegionRestore::Restored
    );
    assert_eq!(backend.io().keymap, keymap_target, "a tecla editada voltou");

    // 3) o resto seguiu o mesmo caminho do restore completo.
    assert_eq!(
        report.line(RegionKind::Lighting).unwrap().outcome,
        RegionRestore::Restored
    );
    assert_eq!(
        report.line(RegionKind::PerKeyLighting).unwrap().outcome,
        RegionRestore::Restored
    );
    assert_eq!(
        report.line(RegionKind::Settings).unwrap().outcome,
        RegionRestore::Restored
    );
    assert_eq!(
        report.line(RegionKind::Identity).unwrap().outcome,
        RegionRestore::Verified,
        "identidade é somente leitura: conferida, não restaurada"
    );

    // 4) o relatório distingue restaurado, pulado e não conferível — e o
    //    veredito não afirma sucesso.
    assert_eq!(report.restored(), 4, "keymap, luz, per-key e settings");
    assert_eq!(report.skipped(), 0);
    assert_eq!(report.unverifiable().len(), 1);
    assert!(!report.is_complete());
    let rendered = report.render().join("\n");
    assert!(rendered.contains("macros           NÃO CONFERIDA"), "{rendered}");
    assert!(
        rendered.contains("keymap_layers    restaurada e conferida"),
        "{rendered}"
    );
    let verdict = report.verdict();
    assert!(verdict.contains("macros"), "{verdict}");
    assert!(verdict.contains("NÃO conferida"), "{verdict}");
    assert!(verdict.contains("restore parcial"), "{verdict}");
    assert!(!verdict.contains("restore completo"), "{verdict}");
}

// ------------------------------- preenchimento de macro normalizado

/// A outra face da mesma medição: a placa grava o conteúdo do macro e reescreve
/// o preenchimento do slot (`0xFF` → `0x00`), recusando guardar o `0xFF` de
/// volta. O restore não pode chamar isso de falha nem de restauração byte a
/// byte: o conteúdo está conferido, o preenchimento é o que o firmware sabe
/// guardar.
#[test]
fn a_macro_write_that_only_normalizes_the_filler_is_reported_as_content_verified() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let (royuan, pid) = family_board(BoardFamily::RoyuanGen2);
    let mut backend = RoyuanRegion::new(FakeBoard::new(royuan, pid), royuan).with_sleeper(|_| {});

    // Região como a placa a entrega antes da primeira escrita: um macro curto no
    // slot 0 e os outros 49 slots intocados, cheios de 0xFF.
    let mut macros = vec![0xFFu8; 50 * 256];
    macros[..6].copy_from_slice(&[0x05, 0x00, 0x04, 0x81, 0x00, 0x00]);
    backend.io_mut().macros = macros;

    let prov = provider(BoardFamily::RoyuanGen2);
    let backup = RegionBackup::capture(&mut backend, prov.as_ref(), identity(), "alvo").unwrap();
    let target = backup.region(RegionKind::Macros).unwrap().bytes.clone();

    backend.io_mut().macro_normalize_filler = true;
    let report = restore_region_backup_report(&mut backend, prov.as_ref(), &backup)
        .expect("preenchimento normalizado pelo firmware não é falha de restore");

    // 250 bytes no slot 0 (256 − 6 de conteúdo) e 49 slots inteiros.
    let filler = (256 - 6) + 49 * 256;
    let line = report.line(RegionKind::Macros).expect("linha dos macros");
    assert_eq!(
        line.outcome,
        RegionRestore::FillerNormalized {
            bytes: filler,
            first_offset: 6,
        }
    );
    assert_eq!(
        line.bytes,
        target.len(),
        "a linha continua dizendo o tamanho da região"
    );
    assert!(line.writes > 0, "os frames de SET_MACRO saíram");
    assert_eq!(
        report.filler_normalized(),
        vec![(RegionKind::Macros, filler)]
    );
    assert!(report.is_complete());
    assert_eq!(report.unverifiable().len(), 0);

    // O conteúdo do slot 0 está na placa; só o preenchimento virou 0x00.
    let stored = backend.io().macros.clone();
    assert_eq!(&stored[..6], &target[..6]);
    assert!(
        stored[6..].iter().all(|byte| *byte == 0x00),
        "preenchimento 0x00"
    );

    let rendered = report.render().join("\n");
    assert!(
        rendered.contains(
            "macros           conteúdo idêntico, preenchimento normalizado pelo firmware (0xFF -> 0x00)"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(&format!("{filler} byte(s) de preenchimento")),
        "{rendered}"
    );
    assert!(rendered.contains("primeiro em 6"), "{rendered}");
    let verdict = report.verdict();
    assert!(verdict.contains("preenchimento normalizado"), "{verdict}");
    assert!(verdict.contains("restore completo"), "{verdict}");

    // E o caminho antigo continua devolvendo sucesso: o CLI sai com 0.
    assert_eq!(
        restore_region_backup(&mut backend, prov.as_ref(), &backup).unwrap(),
        5,
        "keymap, luz, macros, per-key e settings"
    );
}

// ------------------------------------------- geometria da escrita de macro
//
// A região é 50 slots × 256 bytes = 12 800, e 256 não é múltiplo de 56: cinco
// páginas de 56 dão 280 de espaço de endereço. A quinta página leva só os 32
// bytes que existem (224..256) e declara `len = 32`; o que sobra não é
// preenchido com zero, porque o zero cairia em `slot*256+256..280`, dentro do
// slot seguinte. Os testes abaixo decodificam os frames com a mesma régua da
// placa: página `p` do slot `s` começa em `s*256 + p*56`, e `len` (byte 3) diz
// quantos bytes aquela página carrega.

const MACRO_SLOTS: usize = 50;
const MACRO_SLOT_BYTES: usize = 256;
const MACRO_PAGE_BYTES: usize = 56;
const MACRO_PAGES_PER_SLOT: usize = 5;
const MACRO_REGION_BYTES: usize = MACRO_SLOTS * MACRO_SLOT_BYTES;

/// Canal de escrita puro: guarda cada frame e não responde nada (a escrita de
/// macro não espera resposta).
#[derive(Default)]
struct MacroSpy {
    frames: Vec<[u8; REPORT_LEN]>,
}

impl FrameIo for MacroSpy {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.frames.push(*frame);
        Ok(())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
        Err("SET_MACRO não espera resposta".to_string())
    }
}

fn macro_frames(block: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    let mut region = RoyuanRegion::new(MacroSpy::default(), Family::Gen2).with_sleeper(|_| {});
    region
        .write_region(RegionKind::Macros, block)
        .expect("a escrita de macro aceita a região inteira");
    region.into_inner().frames
}

/// Decodifica os frames de `SET_MACRO` com a régua da placa, recusando qualquer
/// página que declare mais bytes do que o slot ainda tem.
fn decode_macro_frames(frames: &[[u8; REPORT_LEN]]) -> Vec<u8> {
    let mut out = vec![0u8; MACRO_REGION_BYTES];
    let mut seen = vec![[false; MACRO_PAGES_PER_SLOT]; MACRO_SLOTS];
    for frame in frames {
        assert_eq!(frame[0], 0x0B, "opcode SET_MACRO do gen2");
        let slot = frame[1] as usize;
        let page = frame[2] as usize;
        let len = frame[3] as usize;
        assert!(slot < MACRO_SLOTS, "slot {slot} fora da região");
        assert!(page < MACRO_PAGES_PER_SLOT, "página {page} fora do slot");
        assert!(
            len <= MACRO_PAGE_BYTES,
            "página {page} do slot {slot} declara {len} bytes; o máximo é {MACRO_PAGE_BYTES}"
        );
        assert_eq!(
            frame[4],
            u8::from(page + 1 == MACRO_PAGES_PER_SLOT),
            "o flag de commit vai só na última página do slot"
        );
        assert_eq!((frame[5], frame[6]), (0, 0), "bytes 5 e 6 reservados");
        let checksum = 0xFFu8.wrapping_sub(frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b)));
        assert_eq!(frame[7], checksum, "checksum 0xFF - soma(0..=6)");

        let start = slot * MACRO_SLOT_BYTES + page * MACRO_PAGE_BYTES;
        let slot_end = (slot + 1) * MACRO_SLOT_BYTES;
        assert!(
            start + len <= slot_end,
            "página {page} do slot {slot} declara {len} bytes em {start}, \
             passa dos {MACRO_SLOT_BYTES} do slot: a sobra cairia em {slot_end}..{}",
            slot_end + (start + len - slot_end)
        );
        assert!(!seen[slot][page], "página {page} do slot {slot} repetida");
        seen[slot][page] = true;
        out[start..start + len].copy_from_slice(&frame[8..8 + len]);
    }
    for (slot, pages) in seen.iter().enumerate() {
        assert!(
            pages.iter().all(|page| *page),
            "o slot {slot} não recebeu as {MACRO_PAGES_PER_SLOT} páginas"
        );
    }
    out
}

/// A região `macros` da captura real da HE65 V2 (schema 2).
fn real_macro_region() -> Vec<u8> {
    let text = std::fs::read_to_string(REAL_SCHEMA2_CAPTURE).expect("captura real da HE65 V2");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("captura em JSON");
    let region = doc["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .find(|region| region["kind"] == "macros")
        .expect("região macros");
    region["bytes"]
        .as_array()
        .expect("bytes da região")
        .iter()
        .map(|byte| byte.as_u64().expect("byte") as u8)
        .collect()
}

fn assert_round_trip(block: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    let frames = macro_frames(block);
    assert_eq!(
        frames.len(),
        MACRO_SLOTS * MACRO_PAGES_PER_SLOT,
        "50 slots × 5 páginas"
    );
    let decoded = decode_macro_frames(&frames);
    let diff: Vec<usize> = (0..block.len())
        .filter(|index| decoded[*index] != block[*index])
        .collect();
    assert!(
        diff.is_empty(),
        "{} bytes divergem; primeiro em {} ({:#04x} no backup, {:#04x} no que a placa gravaria)",
        diff.len(),
        diff[0],
        block[diff[0]],
        decoded[diff[0]]
    );
    frames
}

#[test]
fn the_real_schema2_backup_round_trips_through_macro_frames() {
    if !std::path::Path::new(REAL_SCHEMA2_CAPTURE).is_file() {
        eprintln!(
            "AVISO: captura de hardware {REAL_SCHEMA2_CAPTURE} não está incluída no repo público; teste pulado"
        );
        return;
    }
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let source = real_macro_region();
    assert_eq!(source.len(), MACRO_REGION_BYTES, "12 800 bytes = 50 × 256");
    // A área usada desta captura termina no slot 3; do byte 1024 até o fim o
    // firmware preencheu com 0xFF. Era exatamente essa cauda que o restore
    // transformava em 0x00.
    assert!(
        source[4 * MACRO_SLOT_BYTES..].iter().all(|byte| *byte == 0xFF),
        "o filler de macro não usado é 0xFF"
    );

    let frames = assert_round_trip(&source);

    // E a última página de cada slot carrega 32 bytes, não 56 com 24 zeros.
    for slot in 0..MACRO_SLOTS {
        let last = frames[slot * MACRO_PAGES_PER_SLOT + MACRO_PAGES_PER_SLOT - 1];
        assert_eq!(last[1] as usize, slot);
        assert_eq!(last[3], 32, "slot {slot}: a quinta página tem 32 bytes");
        assert!(
            last[8 + 32..].iter().all(|byte| *byte == 0),
            "slot {slot}: nada é copiado para fora dos 32 bytes"
        );
    }
}

#[test]
fn the_whole_12800_byte_block_round_trips_through_frames() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    // Todo valor de byte, inclusive os zeros legítimos de um macro curto.
    let source: Vec<u8> = (0..MACRO_REGION_BYTES)
        .map(|index| (index as u8).wrapping_mul(37).wrapping_add((index / 7) as u8))
        .collect();
    assert_round_trip(&source);
}

#[test]
fn a_block_that_ends_in_ff_filler_survives_unchanged() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let mut source = vec![0xFFu8; MACRO_REGION_BYTES];
    // Dois slots usados, um deles com zeros de verdade no meio do macro.
    for (index, byte) in source.iter_mut().enumerate().take(2 * MACRO_SLOT_BYTES) {
        *byte = (index as u8).wrapping_mul(13).wrapping_add(5);
    }
    source[300..312].fill(0);

    let frames = assert_round_trip(&source);

    // Nenhum payload inventa zero onde o backup tem 0xFF: a cauda do slot 3 em
    // diante continua 0xFF byte a byte.
    let decoded = decode_macro_frames(&frames);
    assert_eq!(&decoded[2 * MACRO_SLOT_BYTES..], &source[2 * MACRO_SLOT_BYTES..]);
    assert!(decoded[3 * MACRO_SLOT_BYTES..].iter().all(|byte| *byte == 0xFF));
}

#[test]
fn the_last_frame_of_the_region_stops_at_12800() {
    epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr);
    let frames = macro_frames(&vec![0xFFu8; MACRO_REGION_BYTES]);
    let last = frames.last().expect("250 frames");
    let slot = last[1] as usize;
    let page = last[2] as usize;
    assert_eq!((slot, page), (MACRO_SLOTS - 1, MACRO_PAGES_PER_SLOT - 1));
    let start = slot * MACRO_SLOT_BYTES + page * MACRO_PAGE_BYTES;
    assert_eq!(
        start + last[3] as usize,
        MACRO_REGION_BYTES,
        "a última página termina exatamente no fim da região; nada é escrito depois"
    );
}
