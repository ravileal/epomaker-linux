//! O frame de cor de tela (`0x1400`), byte a byte.
//!
//! # De onde vem este layout
//!
//! `re/analysis/features-stream/REPORT.md` §3 prova, por desassembleagem de
//! `iot_manager_rs.exe`, que o escritor legado (`0x1400703c0`) monta:
//!
//! ```text
//! 140070e28  movw $0x1400,0x160(%r12)   ; opcode guardado no registro de comando
//! 140070e33  movb $0x1,0x162(%r12)      ; flag 0x01 no byte seguinte
//! 140070e5f  call 0x140076a00           ; builder legado
//! ```
//!
//! e o builder (`0x140076a00`) lê a palavra de volta **um byte deslocada**:
//!
//! ```text
//! 140076abc  movzwl 0x51(%r14),%ecx     ; u16 a partir de cmd+0x21
//! 140076acd  mov    %cx,(%rax)          ; report[0..2]
//! ```
//!
//! Como `0x1400` está em little-endian (`00 14`) e a flag `0x01` vem logo
//! depois, o u16 relido é `0x0114` — na memória do report isso são os bytes
//! `14 01`. Por isso a constante [`WIRE_WORD`] não é `0x1400`: `0x1400` é o
//! valor *armazenado*, e a palavra que sai no fio é `0x0114` (opcode no byte
//! baixo, flag no byte alto).
//!
//! O corpo tem 3 bytes (R, G, B já premultiplicados), o checksum é o
//! complemento de um (`0xFF - soma`) em `[7]` ou `[8]` conforme o modo
//! (`0x1401832a0`: soma dos bytes 0..7 e `not` em `[7]`; soma dos bytes 0..8 e
//! `not` em `[8]`), e o report completo tem 64 bytes. Quando o transporte é
//! `kind >= 2`, o mesmo builder prefixa `0x55` (`memmove(buf+1, buf, len)` em
//! `0x140076bfa` + `movb $0x55,(%rbx)` em `0x140076bff`), o que empurra o
//! checksum para `[8]` e resulta em 65 bytes. O checksum **não** é recalculado
//! depois do prefixo: ele é calculado sobre o buffer deslocado, então continua
//! valendo `0xFF - soma(report[1..8])`.
//!
//! Nada aqui abre HID: [`Frame`] é só o buffer.

use std::fmt;

use crate::color::Rgb;

/// Opcode de cor de tela como fica armazenado no registro de comando do
/// fornecedor (`movw $0x1400`).
pub const CMD_SCREEN_COLOR: u16 = 0x1400;

/// Flag que acompanha o opcode no registro de comando (`movb $0x1`).
pub const FLAG_SCREEN_COLOR: u8 = 0x01;

/// Palavra que o builder legado escreve em `report[0..2]`: o opcode `0x1400`
/// relido um byte à frente (`0x14`) com a flag (`0x01`) no byte alto.
/// Em little-endian isso aparece como `14 01` — o layout do REPORT §3.
pub const WIRE_WORD: u16 = (CMD_SCREEN_COLOR >> 8) | ((FLAG_SCREEN_COLOR as u16) << 8);

/// Tamanho do report na família de feature-report (`[dev+0xe8] < 2`).
pub const REPORT_LEN: usize = 64;

/// Byte de prefixo do transporte `kind 2` (Write com report id 6).
pub const TRANSPORT_PREFIX: u8 = 0x55;

/// Maior frame possível (64 + o prefixo `0x55`).
pub const MAX_FRAME_LEN: usize = REPORT_LEN + 1;

/// Onde o checksum mora e qual soma ele cobre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChecksumMode {
    /// Soma dos bytes `0..7`, complemento em `[7]` (modo padrão do binário).
    #[default]
    Bit7,
    /// Soma dos bytes `0..8`, complemento em `[8]`.
    Bit8,
}

impl ChecksumMode {
    /// Índice do byte de checksum dentro do report de 64 bytes.
    pub const fn index(self) -> usize {
        match self {
            ChecksumMode::Bit7 => 7,
            ChecksumMode::Bit8 => 8,
        }
    }
}

/// Como o report é entregue ao dispositivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportKind {
    /// `[dev+0xe8] < 2`: `SendFeatureReport` com report id 0, 64 bytes.
    Legacy,
    /// `[dev+0xe8] >= 2`: `Write` com report id 6, prefixo `0x55`, 65 bytes.
    Kind2,
}

impl TransportKind {
    /// Report id usado na chamada HID (a fiação é de outro crate; aqui é só
    /// informação).
    pub const fn report_id(self) -> u8 {
        match self {
            TransportKind::Legacy => 0,
            TransportKind::Kind2 => 6,
        }
    }
}

/// Report de cor de tela pronto para ir ao dispositivo.
///
/// Criado por [`Frame::from_color`]; nunca abre HID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    bytes: [u8; MAX_FRAME_LEN],
    len: usize,
    checksum_index: usize,
}

impl Frame {
    /// Frame de 64 bytes para o transporte legado (report id 0, checksum em `[7]`).
    ///
    /// Esta é a forma usada pela API pública de uma cor por resposta.
    pub fn from_color(rgb: Rgb) -> Self {
        Self::build(rgb, TransportKind::Legacy, ChecksumMode::Bit7)
    }

    /// Frame para o transporte indicado.
    pub fn from_color_for(rgb: Rgb, transport: TransportKind) -> Self {
        Self::build(rgb, transport, ChecksumMode::Bit7)
    }

    /// Frame com controle explícito de modo de checksum e transporte.
    pub fn build(rgb: Rgb, transport: TransportKind, checksum: ChecksumMode) -> Self {
        let mut bytes = [0u8; MAX_FRAME_LEN];
        bytes[0..2].copy_from_slice(&WIRE_WORD.to_le_bytes());
        bytes[2] = rgb.r;
        bytes[3] = rgb.g;
        bytes[4] = rgb.b;

        let cs_index = checksum.index();
        let mut sum: u8 = 0;
        for byte in &bytes[..cs_index] {
            sum = sum.wrapping_add(*byte);
        }
        bytes[cs_index] = !sum;

        let len = match transport {
            TransportKind::Legacy => REPORT_LEN,
            TransportKind::Kind2 => {
                bytes.copy_within(0..REPORT_LEN, 1);
                bytes[0] = TRANSPORT_PREFIX;
                REPORT_LEN + 1
            }
        };

        // O prefixo desloca tudo em um byte, inclusive o checksum que já foi
        // calculado (o binário não recalcula depois do memmove).
        let checksum_index = cs_index + (len - REPORT_LEN);

        Frame { bytes, len, checksum_index }
    }

    /// Bytes exatos do report (64 ou 65).
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// Tamanho em bytes.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Um frame nunca é vazio; existe para satisfazer o `clippy`.
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// Deslocamento da palavra de comando (`0` ou `1` quando prefixado).
    const fn body_offset(&self) -> usize {
        self.len - REPORT_LEN
    }

    /// A palavra de comando como está no fio (`0x0114`, bytes `14 01`).
    pub fn command_word(&self) -> u16 {
        let o = self.body_offset();
        u16::from_le_bytes([self.bytes[o], self.bytes[o + 1]])
    }

    /// A flag que acompanha o comando (`0x01`).
    pub fn flag(&self) -> u8 {
        (self.command_word() >> 8) as u8
    }

    /// A cor embutida no corpo.
    pub fn rgb(&self) -> Rgb {
        let o = self.body_offset();
        Rgb::new(self.bytes[o + 2], self.bytes[o + 3], self.bytes[o + 4])
    }

    /// Índice do checksum neste frame (7 ou 8; desloca com o prefixo).
    pub fn checksum_index(&self) -> usize {
        self.checksum_index
    }

    /// Valor do checksum embutido.
    pub fn checksum(&self) -> u8 {
        self.bytes[self.checksum_index()]
    }

    /// Hex separado por espaço, para log/diff.
    pub fn to_hex(&self) -> String {
        self.as_bytes()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Frame {{ len: {}, rgb: {}, bytes: [{}] }}",
            self.len,
            self.rgb(),
            self.to_hex()
        )
    }
}

impl fmt::Display for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_is_byte_exact() {
        let frame = Frame::from_color(Rgb::new(0xFF, 0x00, 0x00));
        assert_eq!(frame.len(), 64);
        assert_eq!(&frame.as_bytes()[..8], &[0x14, 0x01, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xEB]);
        assert!(frame.as_bytes()[8..].iter().all(|b| *b == 0));
    }

    #[test]
    fn black_and_white_extremes() {
        let black = Frame::from_color(Rgb::BLACK);
        assert_eq!(&black.as_bytes()[..8], &[0x14, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0xEA]);

        let white = Frame::from_color(Rgb::WHITE);
        assert_eq!(&white.as_bytes()[..8], &[0x14, 0x01, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0xED]);
    }

    #[test]
    fn kind2_prefixes_0x55_and_shifts_checksum() {
        let frame = Frame::from_color_for(Rgb::new(0xFF, 0x00, 0x00), TransportKind::Kind2);
        assert_eq!(frame.len(), 65);
        assert_eq!(
            &frame.as_bytes()[..9],
            &[0x55, 0x14, 0x01, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xEB]
        );
        assert_eq!(frame.checksum_index(), 8);
    }

    #[test]
    fn bit8_mode_checksums_at_index_8() {
        let frame = Frame::build(Rgb::new(0xFF, 0, 0), TransportKind::Legacy, ChecksumMode::Bit8);
        assert_eq!(frame.checksum_index(), 8);
        assert_eq!(frame.as_bytes()[7], 0x00);
        assert_eq!(frame.as_bytes()[8], 0xEB);
    }

    #[test]
    fn partial_alpha_premultiplies_before_encoding() {
        let colour = Rgb::new(200, 100, 50).premultiplied(128);
        assert_eq!(colour, Rgb::new(100, 50, 25));

        let frame = Frame::from_color(colour);
        assert_eq!(&frame.as_bytes()[..5], &[0x14, 0x01, 100, 50, 25]);

        // 0x14 + 0x01 + 100 + 50 + 25 = 196 (0xC4) -> checksum 0x3B
        assert_eq!(frame.as_bytes()[7], 0x3B);
    }

    #[test]
    fn checksum_is_ones_complement_of_low_byte_sum() {
        for rgb in [Rgb::new(1, 2, 3), Rgb::new(0xAA, 0xBB, 0xCC), Rgb::new(255, 255, 255)] {
            let frame = Frame::from_color(rgb);
            let sum = frame.as_bytes()[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
            assert_eq!(frame.as_bytes()[7], !sum);
            assert_eq!(frame.command_word(), 0x0114);
            assert_eq!(frame.flag(), 0x01);
            assert_eq!(frame.rgb(), rgb);
        }
    }

    #[test]
    fn display_shows_whole_report() {
        let frame = Frame::from_color(Rgb::new(1, 2, 3));
        let hex = frame.to_hex();
        assert!(hex.starts_with("14 01 01 02 03 00 00 E4"));
        assert_eq!(hex.split(' ').count(), 64);
    }
}
