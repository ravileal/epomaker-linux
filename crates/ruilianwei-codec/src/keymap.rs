//! Comando `0x18` — keymap de duas camadas, 132 teclas de 4 bytes.
//!
//! Evidência: `re/vendor/hid-manager.pretty.js` linhas 2239-2256 (leitura por
//! `getLayoutKey`), 2257-2300 (remontagem de `_fetchAllKeyData`), 2473-2497
//! (`_buildAllKeyData`, o blob de 528 bytes) e 2498-2515 (`_sendKeyData`, a
//! paginação de 56 bytes). O blob inteiro tem 528 bytes = 132 teclas × 4; o
//! índice de cada tecla é o `matrixIndex = linha * 22 + coluna` já documentado.
//!
//! Leitura e escrita usam páginas **diferentes**: ler traz 14 teclas por
//! página com `[1] = 0x80 | camada`, escrever manda 56 bytes crus por página
//! com `[1] = camada`. A décima página é curta dos dois lados (24 bytes, 6
//! teclas) porque 528 não é múltiplo de 56.

use crate::frame::{Command, Error, Packet};

/// Camada padrão (`getLayoutKey('default')`).
pub const LAYER_DEFAULT: u8 = 0;
/// Camada Fn (`getLayoutKey('fn')`).
pub const LAYER_FN: u8 = 2;
/// Bit de leitura do sub-comando: `n[1] = 0x80 | camada` — 128 e 130.
pub const SUB_READ: u8 = 0x80;
/// Teclas no blob (`new ArrayBuffer(528)` dividido por 4).
pub const KEYS: usize = 132;
/// Bytes por tecla no blob.
pub const KEY_LEN: usize = 4;
/// Tamanho do blob de uma camada inteira.
pub const LAYER_BYTES: usize = KEYS * KEY_LEN; // 528
/// Bytes por página (`i = r % 56`, `Math.floor(r / 56)`).
pub const PAGE_BYTES: usize = 56;
/// Teclas por página: 14 na leitura (`Math.floor(o / 4)` com `o = 56`).
pub const KEYS_PER_PAGE: usize = PAGE_BYTES / KEY_LEN;
/// Páginas de uma camada: `ceil(528 / 56)`.
pub const PAGES: usize = 10;
/// `code1` de uma tecla comum (o vendor usa 0; 1 marca passthrough de `KeyFn`).
pub const CODE1_NORMAL: u8 = 0;
/// `code1` de uma tecla com macro; `code3` guarda o id da macro.
pub const CODE1_MACRO: u8 = 16;
/// `code1` de tecla de mouse — os bytes 1 e 2 saem trocados no pacote.
pub const CODE1_MOUSE: u8 = 18;
/// `code1` de combinação de até 3 teclas.
pub const CODE1_COMBINATION: u8 = 19;
/// `code1` de tecla avançada (DKS/MT/TGL/RS); `code3` guarda o slot.
pub const CODE1_ADVANCED_KEY: u8 = 23;

/// Camada de keymap endereçável pelo firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    /// Camada base.
    Default,
    /// Camada Fn.
    Fn,
}

impl Layer {
    /// Índice usado em `[1]` na escrita (`0` ou `2`).
    pub const fn index(self) -> u8 {
        match self {
            Layer::Default => LAYER_DEFAULT,
            Layer::Fn => LAYER_FN,
        }
    }

    /// Sub-comando de leitura: `0x80 | índice` (128 ou 130).
    pub const fn read_sub(self) -> u8 {
        SUB_READ | self.index()
    }

    /// Converte o índice de escrita de volta para a camada.
    pub const fn from_index(value: u8) -> Result<Self, Error> {
        match value {
            LAYER_DEFAULT => Ok(Layer::Default),
            LAYER_FN => Ok(Layer::Fn),
            other => Err(Error::UnknownLayer(other)),
        }
    }

    /// Converte o sub-comando de leitura (128/130) na camada.
    pub const fn from_read_sub(sub: u8) -> Result<Self, Error> {
        Layer::from_index(sub & !SUB_READ)
    }
}

/// Uma tecla do keymap: os 4 bytes `[code1, hidCode, code3, code4]`.
///
/// A serialização não é a identidade: `code1 == 16` (macro) zera o byte 3, e
/// `code1 == 18` (mouse) troca os bytes 1 e 2 — é o que o vendor faz em
/// `i === 18 ? (r[4 * n] = i, r[4 * n + 1] = c, r[4 * n + 2] = s, ...)`
/// (linha 2494).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyMapping {
    /// Primeiro byte: tipo da tecla (0/1 comum, 16 macro, 18 mouse, 19 combo, 23 avançada).
    pub code1: u8,
    /// Código HID da tecla (byte 1, ou byte 2 quando `code1 == 18`).
    pub hid_code: u8,
    /// Terceiro campo: id da macro (16), slot (23), segunda tecla (19), ou `code3` do mouse.
    pub code3: u8,
    /// Quarto campo: usado por combinação e mouse.
    pub code4: u8,
}

impl KeyMapping {
    /// Tecla vazia (4 bytes zero).
    pub const EMPTY: KeyMapping = KeyMapping {
        code1: 0,
        hid_code: 0,
        code3: 0,
        code4: 0,
    };

    /// Monta a partir dos quatro campos crus.
    pub const fn raw(code1: u8, hid_code: u8, code3: u8, code4: u8) -> Self {
        KeyMapping {
            code1,
            hid_code,
            code3,
            code4,
        }
    }

    /// Tecla de teclado comum, só com o código HID.
    pub const fn keyboard(hid_code: u8) -> Self {
        KeyMapping::raw(CODE1_NORMAL, hid_code, 0, 0)
    }

    /// Tecla que dispara a macro `macro_id` (`[SDK]` 2492-2493).
    pub const fn macro_slot(macro_id: u8) -> Self {
        KeyMapping::raw(CODE1_MACRO, 0, macro_id, 0)
    }

    /// Tecla que aponta para o slot de tecla avançada `slot` (`[SDK]` 2264-2270).
    pub const fn advanced_key(slot: u8) -> Self {
        KeyMapping::raw(CODE1_ADVANCED_KEY, slot, 0, 0)
    }

    /// Combinação de até três códigos HID (`[SDK]` 2417-2419).
    pub const fn combination(first: u8, second: u8, third: u8) -> Self {
        KeyMapping::raw(CODE1_COMBINATION, first, second, third)
    }

    /// Tecla de mouse: `hid_code` é o botão, `code3` o modificador.
    pub const fn mouse(button: u8, code3: u8) -> Self {
        KeyMapping::raw(CODE1_MOUSE, button, code3, 0)
    }

    /// `true` quando os quatro bytes são zero.
    pub const fn is_empty(self) -> bool {
        self.code1 == 0 && self.hid_code == 0 && self.code3 == 0 && self.code4 == 0
    }

    /// Serializa nos 4 bytes do blob, aplicando as duas regras do vendor.
    pub const fn to_bytes(self) -> [u8; KEY_LEN] {
        match self.code1 {
            CODE1_MACRO => [CODE1_MACRO, self.hid_code, self.code3, 0],
            CODE1_MOUSE => [CODE1_MOUSE, self.code3, self.hid_code, self.code4],
            _ => [self.code1, self.hid_code, self.code3, self.code4],
        }
    }

    /// Lê os 4 bytes do blob, desfazendo a troca do mouse e o zero da macro.
    pub const fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        match bytes[0] {
            CODE1_MACRO => KeyMapping::raw(CODE1_MACRO, bytes[1], bytes[2], 0),
            CODE1_MOUSE => KeyMapping::raw(CODE1_MOUSE, bytes[2], bytes[1], bytes[3]),
            _ => KeyMapping::raw(bytes[0], bytes[1], bytes[2], bytes[3]),
        }
    }
}

/// Recusa `matrixIndex` fora da matriz de 132 teclas.
fn check_index(index: u16) -> Result<usize, Error> {
    let index = index as usize;
    if index >= KEYS {
        return Err(Error::KeyIndexOutOfRange {
            got: index as u16,
            max: (KEYS - 1) as u16,
        });
    }
    Ok(index)
}

/// Página que contém um `matrixIndex` (14 teclas por página).
pub fn page_of(index: u16) -> Result<u16, Error> {
    Ok((check_index(index)? / KEYS_PER_PAGE) as u16)
}

/// Os 528 bytes de uma camada, com acesso por `matrixIndex`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLayer {
    layer: Layer,
    data: [u8; LAYER_BYTES],
}

impl KeyLayer {
    /// Camada zerada.
    pub fn new(layer: Layer) -> Self {
        KeyLayer {
            layer,
            data: [0u8; LAYER_BYTES],
        }
    }

    /// Camada a partir dos 528 bytes crus.
    pub fn from_bytes(layer: Layer, data: [u8; LAYER_BYTES]) -> Self {
        KeyLayer { layer, data }
    }

    /// Camada desta instância.
    pub fn layer(&self) -> Layer {
        self.layer
    }

    /// Bytes crus da camada.
    pub fn raw(&self) -> &[u8; LAYER_BYTES] {
        &self.data
    }

    /// Tecla em `index` (vazia devolve [`KeyMapping::EMPTY`]).
    pub fn get(&self, index: u16) -> Result<KeyMapping, Error> {
        let base = check_index(index)? * KEY_LEN;
        let mut bytes = [0u8; KEY_LEN];
        bytes.copy_from_slice(&self.data[base..base + KEY_LEN]);
        Ok(KeyMapping::from_bytes(bytes))
    }

    /// Grava uma tecla; recusa `matrixIndex >= 132`.
    pub fn set(&mut self, index: u16, key: KeyMapping) -> Result<(), Error> {
        let base = check_index(index)? * KEY_LEN;
        self.data[base..base + KEY_LEN].copy_from_slice(&key.to_bytes());
        Ok(())
    }

    /// Requisição de leitura da camada: `[0]=0x18`, `[1]=0x80|camada`.
    pub fn read_request(&self) -> Packet {
        Packet::new(Command::Keymap, self.layer.read_sub())
    }

    /// Pacote de uma página: `[1]=camada`, `[2..4]=página`, `[4]=len`, dados em `[5..]`.
    pub fn write_page(&self, page: u16) -> Result<Packet, Error> {
        let page_index = page as usize;
        if page_index >= PAGES {
            return Err(Error::PageOutOfRange {
                got: page,
                max: (PAGES - 1) as u16,
            });
        }
        let start = page_index * PAGE_BYTES;
        let end = core::cmp::min(start + PAGE_BYTES, LAYER_BYTES);
        let mut packet = Packet::new(Command::Keymap, self.layer.index());
        packet.set_page(page);
        packet.write_payload(&self.data[start..end])?;
        Ok(packet)
    }

    /// As 10 páginas da camada; a última leva 24 bytes.
    pub fn write_packets(&self) -> Vec<Packet> {
        (0..PAGES as u16)
            .map(|page| self.write_page(page).expect("página dentro de 0..10"))
            .collect()
    }

    /// Escrita de uma tecla só: a página que a contém, com o resto preservado.
    ///
    /// O firmware não tem comando de slot único — a menor unidade é a página
    /// de 14 teclas —, então esta é a forma correta de gravar uma tecla sem
    /// apagar as vizinhas: parte-se da camada atual e manda-se uma página.
    pub fn set_slot_packet(&self, index: u16, key: KeyMapping) -> Result<Packet, Error> {
        let mut copy = self.clone();
        copy.set(index, key)?;
        copy.write_page(page_of(index)?)
    }
}

/// Remonta as páginas de leitura nos 528 bytes da camada.
///
/// Alimente com **respostas de leitura** (o firmware ecoa `[1] = 0x80|camada`),
/// não com os pacotes de escrita, que levam o índice cru em `[1]`.
///
/// Reproduz `_fetchAllKeyData` (`[SDK]` 2257-2300): descarta pacotes cujo `[1]`
/// não é `0x80|camada` (linha 2264), lê `floor([4]/4)` teclas de 4 bytes a
/// partir de `[5]` e calcula `índice = 14 * página + t` (linha 2269).
#[derive(Debug, Clone)]
pub struct LayerAssembler {
    layer: Layer,
    data: [u8; LAYER_BYTES],
    pages_seen: u16,
}

impl LayerAssembler {
    /// Acumulador zerado para uma camada.
    pub fn new(layer: Layer) -> Self {
        LayerAssembler {
            layer,
            data: [0u8; LAYER_BYTES],
            pages_seen: 0,
        }
    }

    /// Absorve uma resposta. `false` = página inválida ou de outra camada.
    pub fn push(&mut self, packet: &[u8]) -> bool {
        if packet.len() < 5 {
            return false;
        }
        if packet[1] != self.layer.read_sub() {
            return false;
        }
        let page = u16::from_be_bytes([packet[2], packet[3]]) as usize;
        if page >= PAGES {
            return false;
        }
        let keys = (packet[4] as usize) / KEY_LEN;
        for slot in 0..keys {
            let index = page * KEYS_PER_PAGE + slot;
            if index >= KEYS {
                break;
            }
            let src = 5 + slot * KEY_LEN;
            if src + KEY_LEN > packet.len() {
                break;
            }
            let dst = index * KEY_LEN;
            self.data[dst..dst + KEY_LEN].copy_from_slice(&packet[src..src + KEY_LEN]);
        }
        self.pages_seen |= 1 << page;
        true
    }

    /// Máscara de páginas já recebidas (bit `n` = página `n`).
    pub fn pages_seen(&self) -> u16 {
        self.pages_seen
    }

    /// `true` quando a última página (9) chegou — é o critério do vendor.
    pub fn saw_last_page(&self) -> bool {
        self.pages_seen & (1 << (PAGES - 1)) != 0
    }

    /// `true` quando as 10 páginas chegaram.
    pub fn is_complete(&self) -> bool {
        self.pages_seen == (1 << PAGES) - 1
    }

    /// Bytes acumulados até agora.
    pub fn raw(&self) -> &[u8; LAYER_BYTES] {
        &self.data
    }

    /// Fecha o acumulador numa camada.
    pub fn into_layer(self) -> KeyLayer {
        KeyLayer {
            layer: self.layer,
            data: self.data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Camada mínima: tecla 0 = A (HID 0x04), tecla 1 = B (HID 0x05).
    ///
    /// Bytes saem de `_buildAllKeyData` (2474 e 2495): o blob é um
    /// `ArrayBuffer(528)` com `r[4*n] = code1, r[4*n+1] = hidCode`.
    fn fixture_default_layer() -> KeyLayer {
        let mut layer = KeyLayer::new(Layer::Default);
        layer.set(0, KeyMapping::keyboard(0x04)).unwrap();
        layer.set(1, KeyMapping::keyboard(0x05)).unwrap();
        layer
    }

    /// Resposta de leitura de uma página: o firmware ecoa `[1] = 0x80 | camada`
    /// (`[SDK]` 2263-2264), enquanto a escrita manda o índice cru (`[SDK]` 2505).
    fn read_reply(layer: Layer, page: &KeyLayer, number: u16) -> Vec<u8> {
        let packet = page.write_page(number).unwrap();
        let mut buf = packet.as_slice().to_vec();
        buf[1] = layer.read_sub();
        buf
    }

    #[test]
    fn leitura_pede_128_na_camada_padrao_e_130_na_fn() {
        // [SDK] 2242 — `n[0] = 24, n[1] = e === \`default\` ? 128 : 130`
        let default = fixture_default_layer().read_request();
        assert_eq!(default.as_slice()[..2], [0x18, 128]);
        let mut fn_layer = KeyLayer::new(Layer::Fn);
        fn_layer.set(22, KeyMapping::keyboard(0x29)).unwrap();
        assert_eq!(fn_layer.read_request().as_slice()[..2], [0x18, 130]);
        assert_eq!(Layer::from_read_sub(130).unwrap(), Layer::Fn);
        assert_eq!(Layer::from_index(2).unwrap().index(), LAYER_FN);
    }

    #[test]
    fn primeira_pagina_bate_com_o_blob_do_vendor() {
        // [SDK] 2505-2508 — `o[0] = 24, o[1] = t, o[2] = r >> 8 & 255, o[3] = 255 & r`
        // e `o[4] = c - s` com `s = 56 * r`, dados a partir de `[5]`.
        let packets = fixture_default_layer().write_packets();
        let first = packets[0].as_slice();
        assert_eq!(&first[..5], &[0x18, 0x00, 0x00, 0x00, 0x38]); // 56 bytes
        assert_eq!(&first[5..13], &[0x00, 0x04, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00]);
        assert!(first[13..].iter().all(|b| *b == 0));
    }

    #[test]
    fn ultima_pagina_e_curta_dos_dois_lados() {
        // 528 = 9 * 56 + 24 → página 9 declara 24 bytes (6 teclas).
        let layer = fixture_default_layer();
        let packets = layer.write_packets();
        assert_eq!(packets.len(), PAGES);
        assert_eq!(packets[9].page(), 9);
        assert_eq!(packets[9].len(), 24);
        assert_eq!(packets[9].as_slice()[2..4], [0, 9]);
        // A tecla 131 (última da matriz) mora no byte 20 da página 9.
        let mut tail = layer.clone();
        tail.set(131, KeyMapping::keyboard(0x2C)).unwrap();
        let page9 = tail.write_page(9).unwrap();
        assert_eq!(&page9.payload()[20..24], &[0x00, 0x2C, 0x00, 0x00]);
    }

    #[test]
    fn pagina_fora_do_bloco_e_recusada() {
        let layer = fixture_default_layer();
        assert_eq!(
            layer.write_page(10),
            Err(Error::PageOutOfRange { got: 10, max: 9 })
        );
    }

    #[test]
    fn matrix_index_fora_da_matriz_e_recusado() {
        let mut layer = fixture_default_layer();
        assert_eq!(
            layer.set(132, KeyMapping::keyboard(0x04)),
            Err(Error::KeyIndexOutOfRange { got: 132, max: 131 })
        );
        assert_eq!(
            layer.get(600),
            Err(Error::KeyIndexOutOfRange { got: 600, max: 131 })
        );
        assert_eq!(
            layer.set_slot_packet(1000, KeyMapping::keyboard(0x04)),
            Err(Error::KeyIndexOutOfRange { got: 1000, max: 131 })
        );
        assert_eq!(page_of(132), Err(Error::KeyIndexOutOfRange { got: 132, max: 131 }));
        assert_eq!(page_of(131).unwrap(), 9);
        assert_eq!(page_of(14).unwrap(), 1);
    }

    #[test]
    fn mouse_troca_os_bytes_1_e_2() {
        // [SDK] 2494 — `i === 18 ? (r[4 * n] = i, r[4 * n + 1] = c, r[4 * n + 2] = s, r[4 * n + 3] = l)`
        let key = KeyMapping::mouse(0x01, 0x00); // botão esquerdo
        assert_eq!(key.to_bytes(), [18, 0, 1, 0]);
        assert_eq!(KeyMapping::from_bytes([18, 0, 1, 0]), key);
        // Leitura ([SDK] 2270-2273 + 2318): `findFixedKeyByHid(18, c, {key:'code3', value:s})`
        let read = KeyMapping::from_bytes([18, 0x02, 0x01, 0x00]);
        assert_eq!((read.hid_code, read.code3), (0x01, 0x02));
    }

    #[test]
    fn macro_zera_o_quarto_byte() {
        // [SDK] 2491-2493 — `i === 16` grava `[i, s, macroId, 0]`.
        let key = KeyMapping::raw(CODE1_MACRO, 0x04, 7, 9);
        assert_eq!(key.to_bytes(), [16, 0x04, 7, 0]);
        assert_eq!(KeyMapping::from_bytes([16, 0x04, 7, 0]).code3, 7);
    }

    #[test]
    fn tecla_avancada_guarda_o_slot_no_segundo_byte() {
        // [SDK] 2264-2270 — `o === 23` procura `advancedKeys.list` por `s = e[4t+6]`.
        assert_eq!(KeyMapping::advanced_key(5).to_bytes(), [23, 5, 0, 0]);
        assert_eq!(KeyMapping::combination(0x04, 0x05, 0x06).to_bytes(), [19, 4, 5, 6]);
    }

    #[test]
    fn round_trip_de_pagina_inteira() {
        let original = fixture_default_layer();
        let mut assembler = LayerAssembler::new(Layer::Default);
        for page in 0..PAGES as u16 {
            assert!(assembler.push(&read_reply(Layer::Default, &original, page)));
        }
        assert!(assembler.is_complete());
        assert!(assembler.saw_last_page());
        assert_eq!(assembler.pages_seen(), 0x03FF);
        let read_back = assembler.into_layer();
        assert_eq!(read_back, original);
        assert_eq!(read_back.get(0).unwrap(), KeyMapping::keyboard(0x04));
        assert_eq!(read_back.get(2).unwrap(), KeyMapping::EMPTY);
    }

    #[test]
    fn pagina_de_outra_camada_e_descartada() {
        // [SDK] 2263-2264 — `let t = r ? 128 : 130; if (e[1] !== t) return;`
        let mut assembler = LayerAssembler::new(Layer::Fn);
        let fn_layer = {
            let mut layer = KeyLayer::new(Layer::Fn);
            layer.set(22, KeyMapping::keyboard(0x29)).unwrap();
            layer
        };
        let mut wrong = read_reply(Layer::Fn, &fn_layer, 1);
        wrong[1] = Layer::Default.read_sub(); // veio da camada padrão
        assert!(!assembler.push(&wrong));
        assert_eq!(assembler.pages_seen(), 0);
        // A tecla 22 mora na página 1 (22 / 14).
        assert!(assembler.push(&read_reply(Layer::Fn, &fn_layer, 1)));
        assert_eq!(assembler.into_layer().get(22).unwrap().hid_code, 0x29);
    }

    #[test]
    fn escrita_de_uma_tecla_preserva_as_vizinhas_da_pagina() {
        let layer = {
            let mut layer = KeyLayer::new(Layer::Default);
            layer.set(14, KeyMapping::keyboard(0x04)).unwrap();
            layer.set(15, KeyMapping::keyboard(0x05)).unwrap();
            layer
        };
        let packet = layer
            .set_slot_packet(15, KeyMapping::keyboard(0x06))
            .unwrap();
        assert_eq!(packet.as_slice()[..5], [0x18, 0x00, 0x00, 0x01, 56]);
        // Tecla 14 (offset 0) intacta, tecla 15 (offset 4) trocada.
        assert_eq!(&packet.payload()[..8], &[0x00, 0x04, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00]);
    }

    #[test]
    fn camada_fn_escreve_com_indice_2() {
        // [SDK] 2505 — `o[1] = t`, chamado com 2 por `setFnKeyValue` (2450).
        let layer = KeyLayer::new(Layer::Fn);
        assert_eq!(layer.write_page(0).unwrap().as_slice()[..2], [0x18, 0x02]);
    }
}
