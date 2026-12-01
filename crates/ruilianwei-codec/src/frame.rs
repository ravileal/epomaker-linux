//! Enquadramento (framing) dos pacotes RLW.
//!
//! Todo o tráfego RLW exposto pelo bundle do vendor é uma sequência de 63 bytes
//! (`new Uint8Array(63)`) com cabeçalho fixo de 5 bytes:
//!
//! ```text
//! [0]      comando
//! [1]      sub-comando / op de leitura (0x80 | idx em alguns comandos)
//! [2..4]   página (big-endian, 16 bits)  — em 0x23 carrega o índice de linha do ADC
//! [4]      comprimento do payload (0..58) — em alguns comandos é flag/ID
//! [5..63]  payload (até 58 bytes)
//! ```
//!
//! A resposta usa o mesmo cabeçalho: `[0]` ecoa o comando, `[1]` ecoa o
//! sub-comando, `[2..4]` ecoa a página, `[4]` é o comprimento e `[5..]` o dado.
//!
//! Nenhum checksum é calculado em nenhum ponto do caminho RLW do bundle; o
//! `255 - (sum & 0xFF)` que aparece em outras pilhas (linhas 70037, 70538,
//! 73662 de `bundle.pretty.js`) não é usado aqui.

use core::fmt;

/// Comprimento de um pacote RLW, como escrito pelo vendor (`Uint8Array(63)`).
pub const PACKET_LEN: usize = 63;
/// Bytes de cabeçalho antes do payload.
pub const HEADER_LEN: usize = 5;
/// Payload máximo por pacote.
pub const MAX_PAYLOAD: usize = PACKET_LEN - HEADER_LEN; // 58

/// ID de report declarado para os quatro teclados RLW.
pub const REPORT_ID: u8 = 1;
/// Usage page do vendor (0xFF1B).
pub const USAGE_PAGE: u16 = 0xFF1B;
/// Usage do vendor.
pub const USAGE: u16 = 145;

/// Comandos RLW estabelecidos a partir do bundle do vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Command {
    /// `initSupport` — bitmap de capacidades em 18 bytes
    /// (`re/vendor/hid-manager.pretty.js:1341-1401`; opcode `i = 1` em `:651`).
    InitSupport = 0x01,
    /// `getLightingList(true)` — lista de efeitos da luz lateral.
    SideLightList = 0x02,
    /// `getLightingConfig` / `setLightingConfig` com `side = false` — efeito principal.
    LightingEffect = 0x07,
    /// `getLightingConfig` / `setLightingConfig` com `side = true` — efeito lateral.
    SideLightEffect = 0x08,
    /// `getCustomLightValue`, `setCustomLighting`, `getCustomNumber` — cor por tecla.
    CustomLighting = 0x09,
    /// `getLightingList(false)` — lista de efeitos da luz principal.
    LightingList = 0x0A,
    /// `initProduct` — string de produto separada por vírgulas
    /// (`re/vendor/hid-manager.pretty.js:1314-1340`; opcode `d = 13` em `:658`).
    InitProduct = 0x0D,
    /// `rlw_fn_lock_diagnostic` — leitura do bitmap de teclas bloqueadas na camada Fn.
    FnLock = 0x0E,
    /// `rlw_factory_reset`, `rlw_set_win_lock` — bloco de opções gerais.
    Settings = 0x14,
    /// `getLayoutKey`, `setKeyMapping`, `setFnKeyMapping` — keymap das duas camadas.
    Keymap = 0x18,
    /// `rlw_macro_read_*`, `rlw_macro_write_*`, `rlw_macro_delete_*`.
    Macro = 0x19,
    /// `rlw_*_report_rate`, `rlw_trigger_*`, `rlw_set_trigger_mode*`,
    /// `rlw_start_calibration`, `rlw_stop_calibration`, `rlw_save_calibration`,
    /// `travel_test_start`, `travel_test_stop`.
    RgbAndTrigger = 0x21,
    /// `rlw_adv_key_read`, `rlw_adv_key_write_*` — 40 slots de tecla avançada.
    AdvancedKey = 0x22,
    /// `rlw_open_adc`, `rlw_close_adc` + notificação `adcData`.
    Adc = 0x23,
    /// `rlw_socd_read`, `rlw_socd_write_page*`, `rlw_socd_power_read`,
    /// `rlw_socd_power_write`.
    Socd = 0x24,
    /// `rlw_switch_list`, `rlw_switch_read`, `rlw_switch_write_page*`.
    Shaft = 0x25,
}

impl Command {
    /// Converte o byte de comando de volta para o enum.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Command::InitSupport),
            0x02 => Some(Command::SideLightList),
            0x07 => Some(Command::LightingEffect),
            0x08 => Some(Command::SideLightEffect),
            0x09 => Some(Command::CustomLighting),
            0x0A => Some(Command::LightingList),
            0x0D => Some(Command::InitProduct),
            0x0E => Some(Command::FnLock),
            0x14 => Some(Command::Settings),
            0x18 => Some(Command::Keymap),
            0x19 => Some(Command::Macro),
            0x21 => Some(Command::RgbAndTrigger),
            0x22 => Some(Command::AdvancedKey),
            0x23 => Some(Command::Adc),
            0x24 => Some(Command::Socd),
            0x25 => Some(Command::Shaft),
            _ => None,
        }
    }

    /// Nome da tarefa usada pelo vendor para este comando.
    pub const fn vendor_task(self) -> &'static str {
        match self {
            Command::InitSupport => "initSupport",
            Command::SideLightList => "getLightingList(side)",
            Command::LightingEffect => "getLightingConfig/setLightingConfig(main)",
            Command::SideLightEffect => "getLightingConfig/setLightingConfig(side)",
            Command::CustomLighting => "getCustomLightValue/setCustomLighting/getCustomNumber",
            Command::LightingList => "getLightingList(main)",
            Command::InitProduct => "initProduct",
            Command::FnLock => "rlw_fn_lock_diagnostic",
            Command::Settings => "rlw_factory_reset/rlw_set_win_lock",
            Command::Keymap => "getLayoutKey/setKeyMapping/setFnKeyMapping",
            Command::Macro => "rlw_macro_*",
            Command::RgbAndTrigger => "rlw_trigger_*/rlw_*_report_rate",
            Command::AdvancedKey => "rlw_adv_key_*",
            Command::Adc => "rlw_open_adc/rlw_close_adc",
            Command::Socd => "rlw_socd_*",
            Command::Shaft => "rlw_switch_*",
        }
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:02X} ({})", *self as u8, self.vendor_task())
    }
}

/// Erros de codificação/decodificação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Pacote menor que o mínimo necessário.
    BufferTooShort {
        /// Bytes necessários.
        need: usize,
        /// Bytes disponíveis.
        got: usize,
    },
    /// Payload maior que 58 bytes.
    PayloadTooLong {
        /// Máximo aceito.
        max: usize,
        /// Recebido.
        got: usize,
    },
    /// Lista de passos acima do limite do firmware.
    TooManySteps {
        /// Máximo aceito.
        max: usize,
        /// Recebido.
        got: usize,
    },
    /// Índice de slot fora do intervalo.
    SlotOutOfRange {
        /// Índice recebido.
        got: u8,
        /// Máximo válido.
        max: u8,
    },
    /// Tipo de tecla avançada desconhecido.
    UnknownKeyType(u8),
    /// Comando não reconhecido.
    UnknownCommand(u8),
    /// Página fora do intervalo do bloco.
    PageOutOfRange {
        /// Página recebida.
        got: u16,
        /// Último índice válido.
        max: u16,
    },
    /// Valor de enumeração do vendor desconhecido.
    UnknownValue(u8),
    /// Comprimento de campo diferente do esperado pelo layout.
    InvalidLength {
        /// Esperado.
        expected: usize,
        /// Recebido.
        got: usize,
    },
    /// `matrixIndex` fora da matriz de 132 teclas.
    KeyIndexOutOfRange {
        /// Índice recebido.
        got: u16,
        /// Último índice válido.
        max: u16,
    },
    /// Camada de keymap desconhecida (só existem 0 e 2).
    UnknownLayer(u8),
    /// Índice de perfil fora do intervalo do modelo.
    ProfileOutOfRange {
        /// Índice recebido.
        got: u8,
        /// Último índice válido.
        max: u8,
    },
    /// Pacote de outro comando onde se esperava este.
    UnexpectedCommand {
        /// Comando esperado.
        expected: u8,
        /// Comando recebido.
        got: u8,
    },
    /// O dispositivo respondeu com status diferente de zero.
    ///
    /// `initProduct` usa `[3]` como status: `r[3] === 0` é sucesso, e o SDK
    /// repete até três vezes antes de desistir
    /// (`re/vendor/hid-manager.pretty.js:1323-1339`).
    DeviceStatus(u8),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BufferTooShort { need, got } => {
                write!(f, "buffer curto: precisa de {need} bytes, tem {got}")
            }
            Error::PayloadTooLong { max, got } => {
                write!(f, "payload grande demais: máximo {max}, recebido {got}")
            }
            Error::TooManySteps { max, got } => {
                write!(f, "passos demais: máximo {max}, recebido {got}")
            }
            Error::SlotOutOfRange { got, max } => {
                write!(f, "slot {got} fora do intervalo 0..={max}")
            }
            Error::UnknownKeyType(v) => write!(f, "tipo de tecla avançada desconhecido: {v}"),
            Error::UnknownCommand(v) => write!(f, "comando desconhecido: 0x{v:02X}"),
            Error::PageOutOfRange { got, max } => {
                write!(f, "página {got} fora do intervalo 0..={max}")
            }
            Error::UnknownValue(v) => write!(f, "valor de enumeração desconhecido: {v}"),
            Error::InvalidLength { expected, got } => {
                write!(
                    f,
                    "comprimento inválido: esperado {expected}, recebido {got}"
                )
            }
            Error::KeyIndexOutOfRange { got, max } => {
                write!(f, "matrixIndex {got} fora da matriz 0..={max}")
            }
            Error::UnknownLayer(v) => write!(f, "camada de keymap desconhecida: {v}"),
            Error::ProfileOutOfRange { got, max } => {
                write!(f, "perfil {got} fora do intervalo 0..={max}")
            }
            Error::UnexpectedCommand { expected, got } => {
                write!(
                    f,
                    "comando inesperado: esperado 0x{expected:02X}, veio 0x{got:02X}"
                )
            }
            Error::DeviceStatus(code) => write!(f, "dispositivo respondeu status 0x{code:02X}"),
        }
    }
}

impl std::error::Error for Error {}

/// Um pacote RLW de 63 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet {
    buf: [u8; PACKET_LEN],
}

impl Packet {
    /// Cria um pacote zerado com comando e sub-comando.
    pub fn new(command: Command, sub: u8) -> Self {
        let mut buf = [0u8; PACKET_LEN];
        buf[0] = command as u8;
        buf[1] = sub;
        Packet { buf }
    }

    /// Cria um pacote a partir do buffer cru (para testes com fixture do vendor).
    pub const fn from_raw(buf: [u8; PACKET_LEN]) -> Self {
        Packet { buf }
    }

    /// Bytes do pacote.
    pub fn bytes(&self) -> &[u8; PACKET_LEN] {
        &self.buf
    }

    /// Bytes do pacote como slice.
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// Bytes do pacote, mutáveis (para campos fora do payload, ex. `[4]`).
    pub fn bytes_mut(&mut self) -> &mut [u8; PACKET_LEN] {
        &mut self.buf
    }

    /// Comando do pacote.
    pub fn command(&self) -> Option<Command> {
        Command::from_u8(self.buf[0])
    }

    /// Sub-comando em `[1]`.
    pub fn sub(&self) -> u8 {
        self.buf[1]
    }

    /// Página em `[2..4]` (big-endian).
    pub fn page(&self) -> u16 {
        u16::from_be_bytes([self.buf[2], self.buf[3]])
    }

    /// Define a página em `[2..4]` (big-endian).
    pub fn set_page(&mut self, page: u16) {
        let be = page.to_be_bytes();
        self.buf[2] = be[0];
        self.buf[3] = be[1];
    }

    /// Comprimento declarado em `[4]`.
    pub fn len(&self) -> u8 {
        self.buf[4]
    }

    /// `true` quando o comprimento declarado é zero.
    pub fn is_empty(&self) -> bool {
        self.buf[4] == 0
    }

    /// Payload cru `[5..63]`.
    pub fn payload(&self) -> &[u8] {
        &self.buf[HEADER_LEN..]
    }

    /// Payload mutável `[5..63]`.
    pub fn payload_mut(&mut self) -> &mut [u8] {
        &mut self.buf[HEADER_LEN..]
    }

    /// Escreve o payload e ajusta o comprimento em `[4]`.
    pub fn write_payload(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() > MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                max: MAX_PAYLOAD,
                got: data.len(),
            });
        }
        self.buf[HEADER_LEN..HEADER_LEN + data.len()].copy_from_slice(data);
        self.buf[4] = data.len() as u8;
        Ok(())
    }

    /// Monta a feature report de 64 bytes: report ID + pacote.
    ///
    /// O vendor nunca monta esse buffer: passa os 63 bytes para
    /// `device.sendReport(1, pacote)` e deixa o ID como argumento
    /// (`hid-manager.pretty.js:14`). Este helper existe para o caminho do
    /// `hidraw`, que recebe os 64 bytes com o ID na frente.
    pub fn to_feature_report(&self) -> [u8; PACKET_LEN + 1] {
        let mut report = [0u8; PACKET_LEN + 1];
        report[0] = REPORT_ID;
        report[1..].copy_from_slice(&self.buf);
        report
    }
}

/// Resposta do dispositivo, já separada em cabeçalho e payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Response<'a> {
    /// Byte 0: comando ecoado.
    pub command: u8,
    /// Byte 1: sub-comando ecoado.
    pub sub: u8,
    /// Bytes 2..4: página ecoada (big-endian).
    pub page: u16,
    /// Byte 4: comprimento do payload.
    pub len: u8,
    payload: &'a [u8],
}

impl<'a> Response<'a> {
    /// Interpreta um pacote de resposta.
    ///
    /// Aceita buffers de 63 bytes (pacote do SDK) ou maiores; usa apenas o
    /// cabeçalho mais o comprimento declarado.
    pub fn parse(buf: &'a [u8]) -> Result<Self, Error> {
        if buf.len() < HEADER_LEN {
            return Err(Error::BufferTooShort {
                need: HEADER_LEN,
                got: buf.len(),
            });
        }
        let len = buf[4] as usize;
        let end = HEADER_LEN + len;
        if buf.len() < end {
            return Err(Error::BufferTooShort {
                need: end,
                got: buf.len(),
            });
        }
        Ok(Response {
            command: buf[0],
            sub: buf[1],
            page: u16::from_be_bytes([buf[2], buf[3]]),
            len: buf[4],
            payload: &buf[HEADER_LEN..end],
        })
    }

    /// Payload da resposta (já recortado pelo comprimento declarado).
    pub fn payload(&self) -> &'a [u8] {
        self.payload
    }

    /// Verifica se a resposta pertence ao comando esperado.
    pub fn is_for(&self, command: Command) -> bool {
        self.command == command as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cabecalho_de_requisicao_bate_com_o_vendor() {
        // bundle.pretty.js:105940 — `n[0] = 25, n[1] = 128 | e`
        let mut p = Packet::new(Command::Macro, 0x80 | 3);
        p.set_page(0);
        assert_eq!(p.bytes()[0], 0x19);
        assert_eq!(p.bytes()[1], 0x83);
        assert_eq!(p.page(), 0);
        assert!(p.is_empty());
        assert_eq!(p.bytes().len(), 63);
    }

    #[test]
    fn write_payload_marca_o_comprimento() {
        let mut p = Packet::new(Command::Shaft, 1);
        p.set_page(0);
        p.write_payload(&[1, 2, 3]).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(&p.payload()[..3], &[1, 2, 3]);
    }

    #[test]
    fn payload_longo_demais_e_rejeitado() {
        let mut p = Packet::new(Command::Shaft, 1);
        let big = [0u8; MAX_PAYLOAD + 1];
        assert_eq!(
            p.write_payload(&big),
            Err(Error::PayloadTooLong {
                max: MAX_PAYLOAD,
                got: MAX_PAYLOAD + 1
            })
        );
    }

    #[test]
    fn parse_de_resposta_usa_o_comprimento_declarado() {
        let mut buf = [0u8; 63];
        buf[0] = 0x0E;
        buf[4] = 22;
        for (i, slot) in buf[5..27].iter_mut().enumerate() {
            *slot = i as u8;
        }
        let r = Response::parse(&buf).unwrap();
        assert_eq!(r.command, 0x0E);
        assert_eq!(r.len, 22);
        assert_eq!(r.payload().len(), 22);
        assert!(r.is_for(Command::FnLock));
    }

    #[test]
    fn feature_report_prefixa_o_report_id() {
        let p = Packet::new(Command::FnLock, 0);
        let report = p.to_feature_report();
        assert_eq!(report.len(), 64);
        assert_eq!(report[0], REPORT_ID);
        assert_eq!(report[1], 0x0E);
    }
}
