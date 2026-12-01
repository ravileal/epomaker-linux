//! Iluminação — efeito com cor (`0x07`/`0x08`), lista de efeitos (`0x0A`/`0x02`)
//! e camada custom por tecla (`0x09`).
//!
//! Evidência: `re/vendor/hid-manager.pretty.js` linhas 681-707 (lista), 708-735
//! (leitura do efeito), 738-745 (escrita do efeito), 746-755 (número da camada
//! custom), 758-786 (leitura da camada custom) e 788-806 (escrita da camada
//! custom). As constantes de comando estão em 648-662:
//! `a = 2` (lista lateral), `o = 7` (efeito principal), `s = 8` (efeito
//! lateral), `c = 9` (camada custom), `l = 10` (lista principal).
//!
//! Nenhum pacote de iluminação é paginado, exceto a camada custom, que tem 396
//! bytes (132 teclas RGB) em 8 páginas de 54.

use crate::frame::{Command, Error, Packet};

/// Bytes por cor na camada custom (R, G, B).
pub const COLOR_LEN: usize = 3;
/// Teclas endereçáveis na camada custom (`new Uint8Array(396)` / 3).
pub const CUSTOM_KEYS: usize = 132;
/// Tamanho da camada custom inteira.
pub const CUSTOM_BYTES: usize = CUSTOM_KEYS * COLOR_LEN; // 396
/// Bytes por página da camada custom (`r[4] = 54`).
pub const CUSTOM_PAGE_BYTES: usize = 54;
/// Teclas por página da camada custom: 18 × 3 bytes.
pub const CUSTOM_KEYS_PER_PAGE: usize = CUSTOM_PAGE_BYTES / COLOR_LEN;
/// Páginas da camada custom: `for (let e = 0; e < 8; e++)`.
pub const CUSTOM_PAGES: usize = 8;
/// Sub-comando de leitura da camada custom: `128` (camada 0) e `129` (camada 1).
pub const CUSTOM_READ_BASE: u8 = 0x80;
/// Sub-comando que pede o número da camada custom em uso (`e[1] = 32`).
pub const SUB_CUSTOM_NUMBER: u8 = 32;
/// Comprimento declarado em `[4]` na escrita do efeito (`n[4] = 14`).
pub const EFFECT_DECLARED_LEN: u8 = 14;
/// Bytes de payload do efeito: 12 campos lidos + `timer`.
pub const EFFECT_PAYLOAD_LEN: usize = 13;

/// Qual das duas luzes o comando endereça.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Luz principal do teclado.
    Main,
    /// Luz lateral (`isMusicRhythm`, `sideLight`).
    Side,
}

impl Side {
    /// Comando da lista de efeitos: `0x0A` principal, `0x02` lateral.
    pub const fn list_command(self) -> Command {
        match self {
            Side::Main => Command::LightingList,
            Side::Side => Command::SideLightList,
        }
    }

    /// Comando do efeito: `0x07` principal, `0x08` lateral.
    pub const fn effect_command(self) -> Command {
        match self {
            Side::Main => Command::LightingEffect,
            Side::Side => Command::SideLightEffect,
        }
    }
}

/// Cor RGB de 8 bits por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    /// Vermelho.
    pub r: u8,
    /// Verde.
    pub g: u8,
    /// Azul.
    pub b: u8,
}

impl Color {
    /// Cor a partir dos três canais.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Color { r, g, b }
    }

    /// Os três bytes, na ordem em que vão no pacote.
    pub const fn to_bytes(self) -> [u8; COLOR_LEN] {
        [self.r, self.g, self.b]
    }

    /// Lê três bytes na ordem do pacote.
    pub const fn from_bytes(bytes: [u8; COLOR_LEN]) -> Self {
        Color::new(bytes[0], bytes[1], bytes[2])
    }
}

/// Configuração de efeito (uma por luz).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    /// Índice do efeito na lista do dispositivo (`i[0]`).
    pub mode: u8,
    /// Brilho (`i[1]`), teto em `max_brightness` da lista.
    pub brightness: u8,
    /// Velocidade (`i[2]`), teto em `max_speed` da lista.
    pub speed: u8,
    /// Cor de frente (`i[3..6]`).
    pub foreground: Color,
    /// Cor de fundo (`i[6..9]`).
    pub background: Color,
    /// Direção da animação (`i[9]`).
    pub direction: u8,
    /// Modo "cor completa" (`i[10]`).
    pub full_color: u8,
    /// 0 = ligado, 1 = desligado — `openLighting` grava 0, `closedLighting` grava 1.
    pub power: u8,
    /// Só existe na escrita (`n[17]`); a leitura não devolve este campo.
    pub timer: u8,
}

impl Default for Effect {
    /// Os mesmos defaults de `new x` no vendor (linha 814-815):
    /// modo 2, brilho 4, velocidade 3, frente vermelha, fundo preto.
    fn default() -> Self {
        Effect {
            mode: 2,
            brightness: 4,
            speed: 3,
            foreground: Color::new(255, 0, 0),
            background: Color::new(0, 0, 0),
            direction: 0,
            full_color: 1,
            power: 0,
            timer: 0,
        }
    }
}

impl Effect {
    /// Requisição de leitura do efeito: `[0]=comando`, `[1]=1`.
    pub fn read_request(side: Side) -> Packet {
        Packet::new(side.effect_command(), 1)
    }

    /// Payload de 13 bytes, na ordem de `setConfig` (`[SDK]` 740).
    pub const fn to_payload(self) -> [u8; EFFECT_PAYLOAD_LEN] {
        [
            self.mode,
            self.brightness,
            self.speed,
            self.foreground.r,
            self.foreground.g,
            self.foreground.b,
            self.background.r,
            self.background.g,
            self.background.b,
            self.direction,
            self.full_color,
            self.power,
            self.timer,
        ]
    }

    /// Decodifica a resposta: 12 campos a partir de `[5]` (`[SDK]` 711-733).
    ///
    /// O `timer` não volta na leitura; fica em 0.
    pub fn decode(payload: &[u8]) -> Result<Self, Error> {
        if payload.len() < 12 {
            return Err(Error::BufferTooShort {
                need: 12,
                got: payload.len(),
            });
        }
        Ok(Effect {
            mode: payload[0],
            brightness: payload[1],
            speed: payload[2],
            foreground: Color::new(payload[3], payload[4], payload[5]),
            background: Color::new(payload[6], payload[7], payload[8]),
            direction: payload[9],
            full_color: payload[10],
            power: payload[11],
            timer: 0,
        })
    }

    /// Pacote de escrita: `[1]=0`, `[4]=14`, 13 bytes de payload (`[SDK]` 740).
    pub fn write_packet(self, side: Side) -> Packet {
        let mut packet = Packet::new(side.effect_command(), 0);
        let payload = self.to_payload();
        let bytes = packet.bytes_mut();
        bytes[4] = EFFECT_DECLARED_LEN;
        bytes[5..5 + EFFECT_PAYLOAD_LEN].copy_from_slice(&payload);
        packet
    }
}

/// Lista de efeitos suportados + tetos de brilho e velocidade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightingList {
    /// De qual luz veio a lista.
    pub side: Side,
    /// Índices de efeito aceitos pelo firmware.
    pub modes: Vec<u8>,
    /// Os dois bytes antes dos tetos, que o vendor nunca lê (`[SDK]` 697-702).
    pub reserved: [u8; 2],
    /// Teto de velocidade (`i[len - 2]`).
    pub max_speed: u8,
    /// Teto de brilho (`i[len - 1]`).
    pub max_brightness: u8,
}

impl LightingList {
    /// Requisição: `[0]=comando`, `[1]=1` (`[SDK]` 683).
    pub fn read_request(side: Side) -> Packet {
        Packet::new(side.list_command(), 1)
    }

    /// Decodifica `[5..5+len]`: os `len-4` primeiros bytes são os modos e os
    /// quatro últimos são `reservado[2] + maxSpeed + maxBrightness`.
    ///
    /// O app ainda concatena `100` (ritmo de música) e `10` (custom) na lista
    /// principal — isso é do app, não do firmware (`[SDK]` 690-691).
    pub fn decode(side: Side, payload: &[u8]) -> Result<Self, Error> {
        if payload.len() < 4 {
            return Err(Error::BufferTooShort {
                need: 4,
                got: payload.len(),
            });
        }
        let len = payload.len();
        Ok(LightingList {
            side,
            modes: payload[..len - 4].to_vec(),
            reserved: [payload[len - 4], payload[len - 3]],
            max_speed: payload[len - 2],
            max_brightness: payload[len - 1],
        })
    }

    /// `true` quando o efeito pedido está na lista.
    pub fn supports(&self, mode: u8) -> bool {
        self.modes.contains(&mode)
    }
}

/// Camada de cor por tecla: `layer0`/`layer1` do store do vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CustomIndex {
    /// `layer0`, lida com `[1]=128`, escrita com `[1]=0`.
    First,
    /// `layer1`, lida com `[1]=129`, escrita com `[1]=1`.
    Second,
}

impl CustomIndex {
    /// Índice cru usado na escrita (`r[1] = t`).
    pub const fn index(self) -> u8 {
        match self {
            CustomIndex::First => 0,
            CustomIndex::Second => 1,
        }
    }

    /// Sub-comando de leitura (`0x80 | índice` → 128/129).
    pub const fn read_sub(self) -> u8 {
        CUSTOM_READ_BASE | self.index()
    }

    /// Converte o índice de escrita de volta.
    pub const fn from_index(value: u8) -> Result<Self, Error> {
        match value {
            0 => Ok(CustomIndex::First),
            1 => Ok(CustomIndex::Second),
            other => Err(Error::UnknownValue(other)),
        }
    }

    /// Converte o sub-comando de leitura (128/129).
    pub const fn from_read_sub(sub: u8) -> Result<Self, Error> {
        if sub & CUSTOM_READ_BASE == 0 {
            return Err(Error::UnknownValue(sub));
        }
        CustomIndex::from_index(sub & !CUSTOM_READ_BASE)
    }
}

/// Os 396 bytes de uma camada custom, com acesso por `matrixIndex`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomLayer {
    index: CustomIndex,
    data: [u8; CUSTOM_BYTES],
}

fn check_key(index: u16) -> Result<usize, Error> {
    let index = index as usize;
    if index >= CUSTOM_KEYS {
        return Err(Error::KeyIndexOutOfRange {
            got: index as u16,
            max: (CUSTOM_KEYS - 1) as u16,
        });
    }
    Ok(index)
}

impl CustomLayer {
    /// Camada zerada (preto em todas as teclas).
    pub fn new(index: CustomIndex) -> Self {
        CustomLayer {
            index,
            data: [0u8; CUSTOM_BYTES],
        }
    }

    /// A partir dos 396 bytes crus.
    pub fn from_bytes(index: CustomIndex, data: [u8; CUSTOM_BYTES]) -> Self {
        CustomLayer { index, data }
    }

    /// Qual camada é esta.
    pub fn index(&self) -> CustomIndex {
        self.index
    }

    /// Bytes crus.
    pub fn raw(&self) -> &[u8; CUSTOM_BYTES] {
        &self.data
    }

    /// Cor de uma tecla.
    pub fn get(&self, key: u16) -> Result<Color, Error> {
        let base = check_key(key)? * COLOR_LEN;
        Ok(Color::new(self.data[base], self.data[base + 1], self.data[base + 2]))
    }

    /// Pinta uma tecla; recusa `matrixIndex >= 132`.
    pub fn set(&mut self, key: u16, color: Color) -> Result<(), Error> {
        let base = check_key(key)? * COLOR_LEN;
        self.data[base..base + COLOR_LEN].copy_from_slice(&color.to_bytes());
        Ok(())
    }

    /// Requisição de leitura da camada: `[0]=9`, `[1]=128|índice` (`[SDK]` 761).
    pub fn read_request(&self) -> Packet {
        Packet::new(Command::CustomLighting, self.index.read_sub())
    }

    /// Pacote de uma página: `[1]=índice`, `[2..4]=página`, `[4]=54` (`[SDK]` 798).
    ///
    /// O vendor manda sempre 54 bytes, mesmo na última página, que só tem 18
    /// bytes de dado real (396 = 7 * 54 + 18).
    pub fn write_page(&self, page: u16) -> Result<Packet, Error> {
        let page_index = page as usize;
        if page_index >= CUSTOM_PAGES {
            return Err(Error::PageOutOfRange {
                got: page,
                max: (CUSTOM_PAGES - 1) as u16,
            });
        }
        let mut packet = Packet::new(Command::CustomLighting, self.index.index());
        packet.set_page(page);
        let start = page_index * CUSTOM_PAGE_BYTES;
        let end = core::cmp::min(start + CUSTOM_PAGE_BYTES, CUSTOM_BYTES);
        packet.write_payload(&self.data[start..end])?;
        packet.bytes_mut()[4] = CUSTOM_PAGE_BYTES as u8;
        Ok(packet)
    }

    /// As 8 páginas da camada.
    pub fn write_packets(&self) -> Vec<Packet> {
        (0..CUSTOM_PAGES as u16)
            .map(|page| self.write_page(page).expect("página dentro de 0..8"))
            .collect()
    }
}

/// Requisição do número da camada custom em uso (`[0]=9`, `[1]=32`).
pub fn custom_number_request() -> Packet {
    Packet::new(Command::CustomLighting, SUB_CUSTOM_NUMBER)
}

/// Lê o número da camada custom de uma resposta de [`custom_number_request`].
///
/// `[SDK]` 746-755: o matcher é `e[0] === 9 && e[1] !== 128 && e[1] !== 129` e o
/// valor sai de `[1]`. `[INFERIDO]`: o firmware responde `[1] = camada` (0/1) em
/// vez de ecoar o pedido `32`; se ecoasse, o matcher devolveria 32.
pub fn decode_custom_number(packet: &[u8]) -> Result<CustomIndex, Error> {
    if packet.len() < 2 {
        return Err(Error::BufferTooShort {
            need: 2,
            got: packet.len(),
        });
    }
    if packet[0] != Command::CustomLighting as u8 {
        return Err(Error::UnexpectedCommand {
            expected: Command::CustomLighting as u8,
            got: packet[0],
        });
    }
    CustomIndex::from_index(packet[1])
}

/// Remonta as 8 páginas de leitura na camada custom.
///
/// `[SDK]` 758-777: `n = página`, `r = [4]`, três bytes por tecla,
/// `índice = 18 * página + e`; `complete` quando chegam 8 páginas (linha 785).
#[derive(Debug, Clone)]
pub struct CustomAssembler {
    index: CustomIndex,
    data: [u8; CUSTOM_BYTES],
    pages_seen: u8,
}

impl CustomAssembler {
    /// Acumulador zerado.
    pub fn new(index: CustomIndex) -> Self {
        CustomAssembler {
            index,
            data: [0u8; CUSTOM_BYTES],
            pages_seen: 0,
        }
    }

    /// Absorve uma resposta. `false` = página inválida.
    pub fn push(&mut self, packet: &[u8]) -> bool {
        if packet.len() < 5 {
            return false;
        }
        let page = u16::from_be_bytes([packet[2], packet[3]]) as usize;
        if page >= CUSTOM_PAGES {
            return false;
        }
        let colors = (packet[4] as usize) / COLOR_LEN;
        for slot in 0..colors {
            let key = page * CUSTOM_KEYS_PER_PAGE + slot;
            if key >= CUSTOM_KEYS {
                break;
            }
            let src = 5 + slot * COLOR_LEN;
            if src + COLOR_LEN > packet.len() {
                break;
            }
            let dst = key * COLOR_LEN;
            self.data[dst..dst + COLOR_LEN].copy_from_slice(&packet[src..src + COLOR_LEN]);
        }
        self.pages_seen |= 1 << page;
        true
    }

    /// Máscara de páginas recebidas.
    pub fn pages_seen(&self) -> u8 {
        self.pages_seen
    }

    /// `true` quando as 8 páginas chegaram — é o `complete` do vendor (linha 785).
    pub fn is_complete(&self) -> bool {
        self.pages_seen == 0xFF
    }

    /// Fecha o acumulador.
    pub fn into_layer(self) -> CustomLayer {
        CustomLayer {
            index: self.index,
            data: self.data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efeito_principal_usa_0x07_e_lateral_0x08() {
        // [SDK] 648-662 — `o = 7`, `s = 8`; [SDK] 710 e 740 usam `t ? s : o`.
        assert_eq!(Effect::read_request(Side::Main).as_slice()[..2], [0x07, 1]);
        assert_eq!(Effect::read_request(Side::Side).as_slice()[..2], [0x08, 1]);
        assert_eq!(Side::Main.effect_command() as u8, 0x07);
        assert_eq!(Side::Side.effect_command() as u8, 0x08);
    }

    #[test]
    fn escrito_do_efeito_bate_byte_a_byte_com_setconfig() {
        // [SDK] 740 — `n[0] = t ? s : o, n[1] = 0, n[2] = 0, n[3] = 0, n[4] = 14,
        // n[5] = e.mode, n[6] = e.brightness, n[7] = e.speed, n[8..10] = fg,
        // n[11..13] = bg, n[14] = e.direction, n[15] = e.fullColor,
        // n[16] = e.power, n[17] = e.timer`
        let effect = Effect::default();
        let packet = effect.write_packet(Side::Main);
        assert_eq!(&packet.as_slice()[..5], &[0x07, 0x00, 0x00, 0x00, 14]);
        assert_eq!(
            &packet.as_slice()[5..18],
            &[2, 4, 3, 255, 0, 0, 0, 0, 0, 0, 1, 0, 0]
        );
    }

    #[test]
    fn leitura_do_efeito_mapeia_os_12_campos() {
        // [SDK] 711-733 — ordem mode, brightness, speed, fg.rgb, bg.rgb,
        // direction, fullColor, power.
        let payload = [2u8, 5, 3, 10, 20, 30, 40, 50, 60, 1, 0, 1, 0];
        let effect = Effect::decode(&payload).unwrap();
        assert_eq!(effect.mode, 2);
        assert_eq!(effect.brightness, 5);
        assert_eq!(effect.foreground, Color::new(10, 20, 30));
        assert_eq!(effect.background, Color::new(40, 50, 60));
        assert_eq!(effect.direction, 1);
        assert_eq!(effect.power, 1);
        assert_eq!(effect.timer, 0);
    }

    #[test]
    fn round_trip_do_efeito() {
        let effect = Effect {
            mode: 10,
            brightness: 2,
            speed: 1,
            foreground: Color::new(1, 2, 3),
            background: Color::new(4, 5, 6),
            direction: 2,
            full_color: 0,
            power: 1,
            timer: 0,
        };
        let payload = effect.to_payload();
        assert_eq!(Effect::decode(&payload).unwrap(), effect);
    }

    #[test]
    fn lista_principal_e_lateral_tem_comandos_proprios() {
        // [SDK] 683 — `t[0] = e ? a : l, t[1] = 1` com `a = 2` e `l = 10`.
        assert_eq!(LightingList::read_request(Side::Main).as_slice()[..2], [0x0A, 1]);
        assert_eq!(LightingList::read_request(Side::Side).as_slice()[..2], [0x02, 1]);
    }

    #[test]
    fn lista_separa_modos_dos_tetos() {
        // [SDK] 697-702 — `o = i.slice(0, r - 4)`, `maxBrightness = i[r-1]`,
        // `maxSpeed = i[r-2]`.
        let payload = [1u8, 2, 3, 10, 0, 0, 3, 4];
        let list = LightingList::decode(Side::Main, &payload).unwrap();
        assert_eq!(list.modes, vec![1, 2, 3, 10]);
        assert_eq!(list.reserved, [0, 0]);
        assert_eq!(list.max_speed, 3);
        assert_eq!(list.max_brightness, 4);
        assert!(list.supports(10));
        assert!(!list.supports(7));
    }

    #[test]
    fn lista_curta_demais_e_recusada() {
        assert!(matches!(
            LightingList::decode(Side::Main, &[1, 2, 3]),
            Err(Error::BufferTooShort { need: 4, got: 3 })
        ));
    }

    #[test]
    fn camada_custom_le_com_128_e_129() {
        // [SDK] 761 — `n[0] = c, n[1] = e === 0 ? 128 : 129`.
        assert_eq!(CustomLayer::new(CustomIndex::First).read_request().as_slice()[..2], [0x09, 128]);
        assert_eq!(CustomLayer::new(CustomIndex::Second).read_request().as_slice()[..2], [0x09, 129]);
        assert_eq!(CustomIndex::from_read_sub(129).unwrap(), CustomIndex::Second);
    }

    #[test]
    fn escrita_da_camada_custom_bate_com_setcustomlighting() {
        // [SDK] 798 — `r[0] = c, r[1] = t, r[2] = e >> 8 & 255, r[3] = 255 & e,
        // r[4] = 54`, dados a partir de `[5]`.
        let mut layer = CustomLayer::new(CustomIndex::Second);
        layer.set(0, Color::new(255, 0, 0)).unwrap();
        layer.set(18, Color::new(0, 255, 0)).unwrap();
        let packets = layer.write_packets();
        assert_eq!(packets.len(), CUSTOM_PAGES);
        let first = packets[0].as_slice();
        assert_eq!(&first[..5], &[0x09, 0x01, 0x00, 0x00, 54]);
        assert_eq!(&first[5..8], &[255, 0, 0]);
        // Tecla 18 abre a página 1 (18 = 18 * 1 + 0).
        assert_eq!(&packets[1].as_slice()[5..8], &[0, 255, 0]);
        // A última página é preenchida com zeros além dos 18 bytes reais.
        let last = packets[7].as_slice();
        assert_eq!(last[4], 54);
        assert_eq!(last[2..4], [0, 7]);
    }

    #[test]
    fn tecla_fora_da_matriz_e_recusada_na_camada_custom() {
        let mut layer = CustomLayer::new(CustomIndex::First);
        assert_eq!(
            layer.set(132, Color::new(1, 2, 3)),
            Err(Error::KeyIndexOutOfRange { got: 132, max: 131 })
        );
        assert_eq!(layer.get(500), Err(Error::KeyIndexOutOfRange { got: 500, max: 131 }));
        assert_eq!(layer.write_page(8), Err(Error::PageOutOfRange { got: 8, max: 7 }));
    }

    #[test]
    fn round_trip_da_camada_custom() {
        let mut original = CustomLayer::new(CustomIndex::First);
        original.set(0, Color::new(1, 2, 3)).unwrap();
        original.set(131, Color::new(7, 8, 9)).unwrap();
        let mut assembler = CustomAssembler::new(CustomIndex::First);
        for packet in original.write_packets() {
            assert!(assembler.push(packet.as_slice()));
        }
        assert!(assembler.is_complete());
        assert_eq!(assembler.pages_seen(), 0xFF);
        let read_back = assembler.into_layer();
        assert_eq!(read_back.get(0).unwrap(), Color::new(1, 2, 3));
        assert_eq!(read_back.get(131).unwrap(), Color::new(7, 8, 9));
        assert_eq!(read_back, original);
    }

    #[test]
    fn numero_da_camada_custom_vem_do_byte_1() {
        // [SDK] 748-752 — `e[0] = c, e[1] = 32`, matcher `e[1] !== 128 && e[1] !== 129`.
        assert_eq!(custom_number_request().as_slice()[..2], [0x09, 32]);
        assert_eq!(decode_custom_number(&[0x09, 1]).unwrap(), CustomIndex::Second);
        assert_eq!(decode_custom_number(&[0x09, 0]).unwrap(), CustomIndex::First);
        assert!(matches!(
            decode_custom_number(&[0x0A, 0]),
            Err(Error::UnexpectedCommand { .. })
        ));
    }
}
