//! Nex LITE (`b6a4:4000` no cabo, `b6a4:4001` atrás do receptor) — o protocolo
//! que vive dentro do WASM do SDK do fornecedor.
//!
//! # De onde isto vem
//!
//! O chunk `assets/yxt-mouse-sdk-Q4YuY2ji.js` carrega um módulo WebAssembly
//! embutido como `data:application/wasm;base64,…`
//! (`re/vendor/yxt-mouse-sdk.pretty.js:996-999`, logo depois de
//! `new WebAssembly.Instance(e, n), R = t.exports`). O bundle traz *nomes de
//! depuração*: as funções exportadas chamam-se `transWriteDpiValueData`,
//! `transWritePollingRateData`, `transWriteLedInfoData`, `getConnectInfo`,
//! `analyseConnectInfoData`, `verifyReadData` — ou seja, o framing não é opaco,
//! só estava dentro do `.wasm`.
//!
//! O módulo extraído está em `fixtures/yxt-mouse-sdk.wasm` (140.474 bytes,
//! magic `\0asm\x01\0\0\0`); sai do próprio bundle com
//! `base64 -d` sobre a string que começa em `AGFzbQ` (a única corrida de
//! base64 longa do chunk, 187.300 caracteres). Os offsets de função citados
//! abaixo são posições nesse arquivo.
//!
//! Os bytes deste módulo foram obtidos **executando o SDK original** sob node
//! com um `HidDevice` falso (o harness está em
//! `crates/oemsdk-codec/fixtures/nex_lite_capture.mjs`): o SDK monta o frame,
//! chama `sendFeatureReport(H.feature_rptid, …)` (`:1030`) e o harness grava o
//! buffer. Cada constante abaixo é o valor que o SDK realmente emitiu, não uma
//! leitura de documentação.
//!
//! # O frame
//!
//! 8 bytes de cabeçalho + payload, enviados como **feature report**
//! (`:1025-1030`, `sendFeatureReport`), report ID 6
//! (`ApplyDef.feature_rptid == 6`, lido de `getApplyDef()`).
//!
//! | offset | valor | prova |
//! |---|---|---|
//! | 0..=1 | `00 00` | todo frame capturado |
//! | 2 | comando | `Cmd` |
//! | 3 | `00` | todo frame capturado |
//! | 4 | registrador/subcomando | `REG_*` |
//! | 5..=6 | endereço u16 **little-endian** | LED `19 00` = tabela de cor (25); macro `00 03` = 768 |
//! | 7 | tamanho do payload | `14` no DPI, `01` na taxa |
//! | 8.. | payload | — |
//!
//! Não há checksum: `verifyReadData` (`fixtures/yxt-mouse-sdk.wasm`, corpo da função
//! `@0x12A80`) confere só o eco do comando, o eco do registrador e um byte de
//! status — nunca uma soma. Os frames capturados terminam em zeros de
//! preenchimento e o dispositivo é quem completa até o tamanho do report.
//!
//! # A resposta
//!
//! O dispositivo devolve um frame deslocado de um byte: o eco do comando vai
//! em `[3]` **com o bit 7 ligado** (`cmd | 0x80`), o eco do registrador em
//! `[5]`, um byte de status em `[8]` (o SDK exige que seja diferente de zero) e
//! o payload a partir de `[9]`. É exatamente o que `verifyReadData` testa:
//! `reply[8] != 0 && reply[3] == (request[2] | 0x80) && reply[5] == request[4]`
//! (corpo `@0x12A80`; o laço de comparação está em `f112`).
//!
//! Os pedidos de leitura usam o mesmo cabeçalho com o bit 7 ligado no comando
//! (`Cmd::read_byte`): ler DPI manda `00 00 86 …`, ler a taxa `00 00 83 …`.
//!
//! # Bateria e estado
//!
//! `getConnectInfo` devolve um pedido de 11 bytes
//! (`00 00 81 00 00 00 00 03 00 00 00`, capturado) e a resposta carrega três
//! bytes em `[9..=11]` = `(conn_status, battery_level, chip_type)`.
//! `analyseConnectInfoData` (corpo `@0x132FA`) é quem fatia isso, e o
//! `connect()` do SDK usa `i[2]` como chip (`:1443-1447`): com
//! `battery=77, chip=6` o SDK devolve `{"battery_level":77,"conn_status":1}`.
//!
//! # A normalização de LED, transcrita
//!
//! O SDK não manda para o WASM os valores crus da UI: `transWriteLedInfoData`
//! (corpo `@0x1260E`) desembrulha a struct e chama `f56` (corpo `@0x9520`), que
//! monta o payload de 25 bytes **e** o endereço. Nada é saturado; as contas são
//! em `u8`/`u16`, então valores fora de faixa dão a volta:
//!
//! | entrada | faixa aceita pelo vendor | no fio |
//! |---|---|---|
//! | `light_mode` | qualquer `u8` (o JS não valida) | **endereço** = `((light_mode + 1) & 0x3f) * 25`, não vai no payload |
//! | `speed` | 0..=6 | `payload[0] = speed + 1` |
//! | `direct` | 0..=1 | `payload[1] = direct` |
//! | `bright` | 0..=5 | `payload[2] = 5 - bright` (invertido) |
//! | `color_en` | 0/1 por zona | `payload[3] = máscara & 0x7f` |
//! | `color_*` | 0..=255 | sete triplas `(g, r, b)` |
//!
//! Ou seja: `bright` 5 vira 0 e `speed` 6 vira 7 porque as duas contas são
//! `5 - bright` e `speed + 1`; `light_mode` não entra no payload, ele escolhe a
//! tabela de cor (modo 0 → endereço 25, modo 1 → 50, …). Como o multiplicador é
//! `(light_mode + 1) & 0x3f`, só existem 63 endereços distintos: `light_mode`
//! 63 e 255 caem no endereço 0, o mesmo do byte de estado da luz.
//!
//! O byte de estado da luz (comando 0x09, endereço 0) tem outra regra:
//! `transWriteLightModeData` (corpo `@0xfbbb`) → `f282` → `f140` (corpo
//! `@0x10c75`) grava `(estado_lido & 0xc0) | 0x01` para `light` e
//! `(estado_lido & 0xbf) | (economia << 6)` para `powerSaving`. O `light_mode`
//! que o chamador passa é **ignorado** nesse caminho: a varredura de 0..=255
//! contra quatro estados lidos produziu sempre o mesmo byte — ver
//! [`Device::set_light_on`] e [`power_saving_byte`].
//!
//! A prova é a varredura `fixtures/nex_lite_led_sweep.json`, gerada por
//! `fixtures/nex_lite_led_sweep.mjs` rodando o SDK original: 924 combinações de
//! `led_info` (11 `light_mode` × 6 `bright` × 7 `speed` × 2 `direct`), 1024
//! escritas do byte de luz (256 `light_mode` × 4 estados lidos) e 10 de
//! economia de energia. Os testes comparam o frame inteiro, sem expectativa
//! escrita à mão.
//!
//! # O que continua fora
//!
//! * Se o firmware honra as tabelas de cor de `light_mode` > 0: o SDK só emite
//!   endereço 25 nas chamadas da UI; os outros endereços saem da aritmética do
//!   WASM, não de uma captura de dispositivo real.
//! * O que `bright` significa fisicamente (0 é o mais forte na tabela, já que
//!   vira 5 no fio) e como desligar a luz: o vendor nunca escreve um byte de
//!   "desligada", só `(estado & 0xc0) | 1`.
//! * A faixa aceita de DPI é 50..=26000 em passos de 50 (varredura completa,
//!   520 valores, sem buracos) — fora disso o vendor devolve frame vazio e o
//!   SDK lança `unsupported dpi value`.

use crate::error::Error;

/// Report ID do feature report usado nos dois sentidos
/// (`ApplyDef.feature_rptid`, `getApplyDef()`; `sendFeatureReport(H.feature_rptid, …)`
/// — `re/vendor/yxt-mouse-sdk.pretty.js:1030`).
pub const REPORT_ID: u8 = 0x06;

/// Bytes de cabeçalho antes do payload.
pub const HEADER_LEN: usize = 8;

/// Offset do payload na resposta do dispositivo.
pub const REPLY_PAYLOAD_OFFSET: usize = 9;

/// `ApplyDef.begin_address` — offset onde o SDK começa a ler blocos de EEPROM
/// (`getApplyDef()`, valor 9 com qualquer chip de 0 a 16).
pub const BEGIN_ADDRESS: u8 = 9;

/// `ApplyDef.eep_page_len` — tamanho de página de EEPROM, 32.
pub const EEP_PAGE_LEN: u8 = 32;

/// Passo de DPI do sensor: o vendor grava `dpi / 50 - 1` em u16 LE.
pub const DPI_STEP: u16 = 50;

/// Menor DPI aceito (grava 0).
pub const DPI_MIN: u16 = 50;

/// Maior DPI aceito (grava 519). Acima disso o encoder devolve frame vazio.
pub const DPI_MAX: u16 = 26_000;

/// Slots de DPI.
pub const DPI_SLOTS: usize = 8;

/// Zonas de LED endereçáveis na tabela de cor. São sete: o byte de máscara é
/// `en & 0x7f` e o oitavo slot nunca é transmitido.
pub const LED_ZONES: usize = 7;

/// Endereço da tabela de cor de LED dentro do comando [`Cmd::Led`] para
/// `light_mode` 0 — `((0 + 1) & 0x3f) * 25`.
pub const LED_COLOR_ADDR: u16 = 0x0019;

/// Tamanho da tabela de cor de um `light_mode`: 4 bytes de cabeçalho e sete
/// triplas. É também o passo entre uma tabela e a seguinte.
pub const LED_COLOR_SLOT_LEN: u16 = 25;

/// Endereço da tabela de cor do `light_mode` pedido.
///
/// O WASM (`f56`, corpo `@0x9520`) calcula `((light_mode + 1) & 0x3f) * 25` em
/// `u16`: o modo 0 mora em 25, o 1 em 50, e `light_mode` 63 ou 255 caem em 0
/// (o byte de estado da luz). Só existem 63 tabelas distintas.
pub fn led_color_addr(light_mode: u8) -> u16 {
    u16::from(light_mode.wrapping_add(1) & 0x3f) * LED_COLOR_SLOT_LEN
}

/// Byte de "luz ligada" a partir do estado lido do dispositivo.
///
/// É o que `f140` (corpo `@0x10c75`, caminho `light` de
/// `transWriteLightModeData`) grava: `(read & 0xc0) | 0x01`. O `light_mode` que
/// o chamador passa não entra — o SDK manda 1 nos bits 0..=5 para qualquer
/// valor, e a varredura de 0..=255 confirma isso.
pub fn light_on_byte(read: u8) -> u8 {
    (read & 0xc0) | 0x01
}

/// Byte de economia de energia a partir do estado lido do dispositivo.
///
/// Mesmo `f140`, caminho `powerSaving`: `(read & 0xbf) | (on << 6)` — só o bit
/// 6 muda, o bit 7 do estado lido é preservado.
pub fn power_saving_byte(read: u8, on: bool) -> u8 {
    (read & 0xbf) | (u8::from(on) << 6)
}

/// Endereço do byte de estado de luz dentro do comando [`Cmd::Led`].
pub const LED_STATE_ADDR: u16 = 0x0000;

/// Registrador de tempo de suspensão dentro de [`Cmd::Sys`].
pub const REG_SLEEP_TIME: u8 = 0x03;

/// Registrador de debounce dentro de [`Cmd::Misc`].
pub const REG_DEBOUNCE: u8 = 0x02;

/// Registrador de acordar ao mover dentro de [`Cmd::Misc`].
pub const REG_MOVE_WAKE_UP: u8 = 0x06;

/// Registrador de altura de liftoff dentro de [`Cmd::Sys`].
pub const REG_LOD: u8 = 0x06;

/// Registrador de modo de cena dentro de [`Cmd::Sys`].
pub const REG_SCENE: u8 = 0x08;

/// Comandos do firmware, pelo byte que vai no offset 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Cmd {
    /// Ajustes do sistema (suspensão, liftoff, cena): `0x02`.
    Sys = 0x02,
    /// Taxa de report: `0x03`.
    Rate = 0x03,
    /// Tabela de DPI: `0x06`.
    Dpi = 0x06,
    /// Cor por estágio de DPI: `0x07`.
    DpiColor = 0x07,
    /// Bloco de LED (cor por zona e estado da luz): `0x09`.
    Led = 0x09,
    /// Ajustes diversos (debounce, acordar ao mover): `0x0a`.
    Misc = 0x0a,
    /// Informações de conexão/bateria: `0x81` (só leitura).
    ConnectInfo = 0x81,
}

impl From<Cmd> for u8 {
    fn from(cmd: Cmd) -> u8 {
        cmd as u8
    }
}

impl Cmd {
    /// Byte do comando como ele aparece no frame.
    pub fn byte(self) -> u8 {
        self as u8
    }

    /// Byte do comando em um pedido de leitura (bit 7 ligado).
    pub fn read_byte(self) -> u8 {
        self as u8 | 0x80
    }
}

/// Um frame pronto para `sendFeatureReport`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame(Vec<u8>);

impl Frame {
    /// Cabeçalho + payload, sem preenchimento. O transporte completa até o
    /// tamanho do report (o vendor usa `max(reportCount)` do descritor —
    /// `G(device)`, `re/vendor/yxt-mouse-sdk.pretty.js:1040-1050`).
    pub fn encode(cmd: impl Into<u8>, reg: u8, addr: u16, payload: &[u8]) -> Result<Frame, Error> {
        if payload.len() > u8::MAX as usize {
            return Err(Error::PayloadTooLong {
                got: payload.len(),
                max: u8::MAX as usize,
            });
        }
        let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
        out.extend_from_slice(&[0x00, 0x00, cmd.into(), 0x00, reg]);
        out.extend_from_slice(&addr.to_le_bytes());
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        Ok(Frame(out))
    }

    /// Bytes do frame (cabeçalho + payload).
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Consome o frame devolvendo os bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// Resposta do dispositivo, já validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply<'a> {
    /// Byte de status (`reply[8]`), sempre diferente de zero.
    pub status: u8,
    /// Payload a partir de `reply[9]`.
    pub payload: &'a [u8],
}

impl<'a> Reply<'a> {
    /// Confere o que `verifyReadData` confere: tamanho mínimo, status não nulo,
    /// eco do comando com bit 7 e eco do registrador.
    pub fn parse(request: &Frame, bytes: &'a [u8]) -> Result<Reply<'a>, Error> {
        let req = request.as_bytes();
        if bytes.len() < REPLY_PAYLOAD_OFFSET {
            return Err(Error::ShortResponse {
                got: bytes.len(),
                need: REPLY_PAYLOAD_OFFSET,
            });
        }
        let expected = req[2] | 0x80;
        if bytes[3] != expected {
            return Err(Error::UnexpectedCmd {
                expected,
                found: bytes[3],
            });
        }
        if bytes[5] != req[4] {
            return Err(Error::NotSupported(
                "resposta com registrador diferente do pedido",
            ));
        }
        if bytes[8] == 0 {
            return Err(Error::Unsupported);
        }
        Ok(Reply {
            status: bytes[8],
            payload: &bytes[REPLY_PAYLOAD_OFFSET..],
        })
    }
}

/// Um canal de feature report. O vendor usa WebHID (`sendFeatureReport` /
/// `receiveFeatureReport`, `re/vendor/yxt-mouse-sdk.pretty.js:1030`, `:1035`);
/// aqui o codec só conhece estes dois verbos.
pub trait FeatureTransport {
    /// Envia o feature report `report_id` com `data` (o chamador preenche até o
    /// tamanho do report).
    fn send_feature(&mut self, report_id: u8, data: &[u8]) -> Result<(), Error>;

    /// Lê o feature report `report_id` inteiro.
    fn recv_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, Error>;
}

/// Estado de conexão/bateria devolvido pelo comando [`Cmd::ConnectInfo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectInfo {
    /// `reply[9]`: estado de conexão (0 desconectado, 1 conectado, nos testes).
    pub conn_status: u8,
    /// `reply[10]`: nível de bateria em porcentagem.
    pub battery_level: u8,
    /// `reply[11]`: id de chip que o SDK passa para `updateChipType`.
    pub chip: u8,
}

/// Tabela de DPI: oito estágios, um corrente, um flag de habilitado por estágio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiConfig {
    /// Estágio corrente, 0..=7 (o frame grava `current + 1`).
    pub current: u8,
    /// DPI por estágio, múltiplo de 50 entre 50 e 26000.
    pub values: [u16; DPI_SLOTS],
    /// Estágio habilitado.
    pub enabled: [bool; DPI_SLOTS],
}

impl DpiConfig {
    /// Payload de 20 bytes: máscara, corrente+1, oito u16 LE, dois bytes zero.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.current as usize >= DPI_SLOTS {
            return Err(Error::SlotIndex {
                field: "current",
                value: self.current,
                min: 0,
                max: DPI_SLOTS as u8 - 1,
            });
        }
        let mut payload = Vec::with_capacity(20);
        payload.push(
            self.enabled
                .iter()
                .enumerate()
                .fold(0u8, |acc, (i, on)| acc | if *on { 1 << i } else { 0 }),
        );
        payload.push(self.current + 1);
        for value in &self.values {
            if *value < DPI_MIN || *value > DPI_MAX || *value % DPI_STEP != 0 {
                return Err(Error::DpiOutOfRange {
                    value: *value,
                    min: DPI_MIN,
                    max: DPI_MAX,
                });
            }
            payload.extend_from_slice(&(*value / DPI_STEP - 1).to_le_bytes());
        }
        payload.extend_from_slice(&[0x00, 0x00]);
        Ok(payload)
    }

    /// Lê o payload de 20 bytes de uma resposta.
    pub fn decode(payload: &[u8]) -> Result<DpiConfig, Error> {
        if payload.len() < 18 {
            return Err(Error::ShortResponse {
                got: payload.len(),
                need: 18,
            });
        }
        let mask = payload[0];
        let mut values = [0u16; DPI_SLOTS];
        let mut enabled = [false; DPI_SLOTS];
        for i in 0..DPI_SLOTS {
            let raw = u16::from_le_bytes([payload[2 + i * 2], payload[3 + i * 2]]);
            values[i] = (raw + 1) * DPI_STEP;
            enabled[i] = mask & (1 << i) != 0;
        }
        Ok(DpiConfig {
            current: payload[1].saturating_sub(1),
            values,
            enabled,
        })
    }
}

/// Uma cor RGB de zona de LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    /// Vermelho.
    pub r: u8,
    /// Verde.
    pub g: u8,
    /// Azul.
    pub b: u8,
}

/// Tabela de cor por zona de LED (comando 0x09, endereço [`LED_COLOR_ADDR`]).
///
/// O payload tem 25 bytes: `[speed + 1, direct, 5 - bright, en & 0x7f]` e sete
/// triplas `(g, r, b)` — a ordem é verde, vermelho, azul, não RGB. O oitavo
/// slot existe na API do SDK mas não é transmitido (a máscara é de 7 bits), e
/// a brilho vai **invertido** (`5 - bright`, com `bright` em 0..=5).
///
/// `bright` e `speed` aqui são os valores da API do vendor, não os do fio: é o
/// próprio WASM (`f56`, corpo `@0x9520`) que soma 1 na velocidade e inverte o
/// brilho, e é por isso que a varredura do SDK mostra `speed: 6 → 7` e
/// `bright: 5 → 0`. O `light_mode` não entra no payload — ele só escolhe o
/// endereço, via [`led_color_addr`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedColors {
    /// Velocidade 0..=6 (gravada como `speed + 1`).
    pub speed: u8,
    /// Direção 0..=1.
    pub direct: u8,
    /// Brilho 0..=5 (gravado como `5 - bright`).
    pub bright: u8,
    /// Sete zonas; `enabled[i]` liga a máscara.
    pub enabled: [bool; LED_ZONES],
    /// Cor por zona.
    pub colors: [Rgb; LED_ZONES],
}

impl LedColors {
    /// Payload de 25 bytes.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.speed > 6 {
            return Err(Error::Level {
                field: "speed",
                value: self.speed,
                min: 0,
                max: 6,
            });
        }
        if self.direct > 1 {
            return Err(Error::Level {
                field: "direct",
                value: self.direct,
                min: 0,
                max: 1,
            });
        }
        if self.bright > 5 {
            return Err(Error::Level {
                field: "bright",
                value: self.bright,
                min: 0,
                max: 5,
            });
        }
        let mut payload = Vec::with_capacity(25);
        payload.extend_from_slice(&[self.speed + 1, self.direct, 5 - self.bright]);
        payload.push(
            self.enabled
                .iter()
                .enumerate()
                .fold(0u8, |acc, (i, on)| acc | if *on { 1 << i } else { 0 }),
        );
        for color in &self.colors {
            payload.extend_from_slice(&[color.g, color.r, color.b]);
        }
        Ok(payload)
    }

    /// Lê o payload de 25 bytes de uma resposta.
    pub fn decode(payload: &[u8]) -> Result<LedColors, Error> {
        if payload.len() < 25 {
            return Err(Error::ShortResponse {
                got: payload.len(),
                need: 25,
            });
        }
        let mask = payload[3];
        let mut enabled = [false; LED_ZONES];
        let mut colors = [Rgb::default(); LED_ZONES];
        for i in 0..LED_ZONES {
            enabled[i] = mask & (1 << i) != 0;
            let base = 4 + i * 3;
            colors[i] = Rgb {
                g: payload[base],
                r: payload[base + 1],
                b: payload[base + 2],
            };
        }
        Ok(LedColors {
            speed: payload[0].saturating_sub(1),
            direct: payload[1],
            bright: 5u8.saturating_sub(payload[2]),
            enabled,
            colors,
        })
    }
}

/// Cor por estágio de DPI (comando 0x07), oito triplas `(g, r, b)`.
pub fn encode_dpi_colors(colors: &[Rgb; DPI_SLOTS]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(24);
    for color in colors {
        payload.extend_from_slice(&[color.g, color.r, color.b]);
    }
    payload
}

/// Lê as oito triplas `(g, r, b)` de uma resposta de cor de DPI.
pub fn decode_dpi_colors(payload: &[u8]) -> Result<[Rgb; DPI_SLOTS], Error> {
    if payload.len() < 24 {
        return Err(Error::ShortResponse {
            got: payload.len(),
            need: 24,
        });
    }
    let mut colors = [Rgb::default(); DPI_SLOTS];
    for (i, color) in colors.iter_mut().enumerate() {
        let base = i * 3;
        *color = Rgb {
            g: payload[base],
            r: payload[base + 1],
            b: payload[base + 2],
        };
    }
    Ok(colors)
}

/// Taxa de report: o byte é `1000 / hz`. Só as quatro taxas que o SDK aceita
/// para este perfil (`pollingRate.values = [125, 250, 500, 1000]`, lista
/// `X.pollingRate` validada antes de chamar o WASM).
pub fn encode_rate(hz: u32) -> Result<u8, Error> {
    match hz {
        125 => Ok(8),
        250 => Ok(4),
        500 => Ok(2),
        1000 => Ok(1),
        other => Err(Error::UnsupportedRate { hz: other }),
    }
}

/// Hz a partir do byte gravado.
pub fn decode_rate(code: u8) -> Result<u32, Error> {
    match code {
        8 => Ok(125),
        4 => Ok(250),
        2 => Ok(500),
        1 => Ok(1000),
        other => Err(Error::UnknownRateCode(other)),
    }
}

/// Comando de **escrita** do registro de função de uma tecla (`0x04`), com o
/// endereço `keyID * 4` e quatro bytes de payload.
pub const CMD_KEY_RECORD: u8 = 0x04;

/// Comando de **leitura** do registro de função (`0x84`).
pub const CMD_KEY_RECORD_READ: u8 = 0x84;

/// Comando de **escrita** de uma página do bloco de macro (`0x08`), com o
/// `macroID` no registrador e o deslocamento em `addr`.
pub const CMD_MACRO_BLOCK: u8 = 0x08;

/// Comando de **leitura** de uma página do bloco de macro (`0x88`).
pub const CMD_MACRO_BLOCK_READ: u8 = 0x88;

/// Código de função de tecla que o SDK emite para `keyFunc = macroKey`
/// (`K.macroKey = 151`, `re/vendor/yxt-mouse-sdk.pretty.js:1097`).
///
/// O byte do fio **não** é 151: o WASM grava `0x0a` em `payload[0]`
/// (`keyFunc = 151` → `0a 00 00 05`, capturado em
/// `fixtures/nex_lite_macro_capture.mjs`).
pub const KEY_FUNC_MACRO_WIRE: u8 = 0x0a;

/// Chaves e macros vão de 0 a 11 (`J.keyID`/`J.macroID`,
/// `re/vendor/yxt-mouse-sdk.pretty.js:1291-1310`).
pub const MACRO_SLOTS: u8 = 12;

/// Cada registro de função de tecla tem 4 bytes: o endereço é `keyID * 4`, na
/// escrita e na leitura (capturado: `keyID = 5` → `addr = 0x0014`).
pub const KEY_RECORD_STRIDE: u16 = 4;

/// Menor código de ação que cabe num evento: `K.funcA = 2000`.
pub const MACRO_VAL_MIN: u16 = 2000;

/// Maior código de ação: `K.macroKeyXYOffset = 2175`.
pub const MACRO_VAL_MAX: u16 = 2175;

/// `K.macroKeyDPI = 2174`: o evento carrega um `u16` com o estágio de DPI.
pub const MACRO_VAL_DPI: u16 = 2174;

/// `K.macroKeyXYOffset = 2175`: o evento carrega dois `i16` de deslocamento.
pub const MACRO_VAL_XY: u16 = 2175;

/// Código de fio de cada ação, indexado por `macVal - `[`MACRO_VAL_MIN`].
///
/// **Não é aritmética**: o SDK mapeia 2000..=2160 para `0x04..=0xa4`,
/// 2161..=2173 para `0xe0..=0xec` e as duas ações especiais para `0xfa`
/// (DPI) e `0xfe` (deslocamento). A tabela inteira foi capturada, valor por
/// valor, em `fixtures/nex_lite_macro_codes.mjs` → `nex_lite_macro_codes.json`
/// (176 entradas, uma chamada ao SDK por valor).
#[rustfmt::skip]
pub const MACRO_WIRE_CODES: [u8; 176] = [
    0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13,
    0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23,
    0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33,
    0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43,
    0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0x53,
    0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, 0x5d, 0x5e, 0x5f, 0x60, 0x61, 0x62, 0x63,
    0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x73,
    0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f, 0x80, 0x81, 0x82, 0x83,
    0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f, 0x90, 0x91, 0x92, 0x93,
    0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d, 0x9e, 0x9f, 0xa0, 0xa1, 0xa2, 0xa3,
    0xa4, 0xe0, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xeb, 0xec, 0xfa, 0xfe,
];

/// Byte do fio para uma ação, ou erro se ela não existe na tabela do vendor.
pub fn wire_code(mac_val: u16) -> Result<u8, Error> {
    let index = mac_val
        .checked_sub(MACRO_VAL_MIN)
        .filter(|index| usize::from(*index) < MACRO_WIRE_CODES.len())
        .ok_or(Error::MacroRange {
            field: "macVal",
            value: i64::from(mac_val),
            min: i64::from(MACRO_VAL_MIN),
            max: i64::from(MACRO_VAL_MAX),
        })?;
    Ok(MACRO_WIRE_CODES[usize::from(index)])
}

/// Ação correspondente a um byte do fio.
pub fn mac_val_of(code: u8) -> Result<u16, Error> {
    MACRO_WIRE_CODES
        .iter()
        .position(|candidate| *candidate == code)
        .map(|index| MACRO_VAL_MIN + index as u16)
        .ok_or(Error::MacroBlock("código de ação desconhecido"))
}

/// Atraso máximo de um evento (`J.macro.macroKey.macDly`, `:1341-1345`).
pub const MACRO_DELAY_MAX: u32 = 600_000;

/// Atraso máximo que ainda cabe no formulário curto de um byte.
pub const MACRO_DELAY_SHORT: u32 = 127;

/// Cabeçalho do bloco: `rptTimes` (u16 LE) e o comprimento do corpo (u16 LE,
/// já sem os quatro bytes de cabeçalho).
pub const MACRO_HEADER_LEN: usize = 4;

/// Um evento de macro, como `MacroKeyData` no SDK
/// (`MacroKeyDatamacStamacValdpiValxOffsetyOffsetmacDly`, nomes na seção de
/// dados do WASM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MacroEvent {
    /// Pressiona (`true`) ou solta (`false`). Os eventos de DPI e de
    /// deslocamento **não** carregam este bit no fio.
    pub mac_sta: bool,
    /// Código da ação: 2000..=2175 (`K.funcA`..`K.macroKeyXYOffset`).
    pub mac_val: u16,
    /// Estágio de DPI, usado só quando `mac_val == `[`MACRO_VAL_DPI`].
    pub dpi_val: u16,
    /// Deslocamento de X, usado só quando `mac_val == `[`MACRO_VAL_XY`].
    pub x_offset: i16,
    /// Deslocamento de Y, usado só quando `mac_val == `[`MACRO_VAL_XY`].
    pub y_offset: i16,
    /// Atraso em milissegundos, 1..=600000.
    pub mac_dly: u32,
}

impl MacroEvent {
    /// Código de função simples (tecla/mouse), sem DPI nem deslocamento.
    pub fn key(mac_val: u16, mac_dly: u32) -> MacroEvent {
        MacroEvent {
            mac_val,
            mac_dly,
            ..MacroEvent::default()
        }
    }

    /// Código de função simples, com o bit de pressionar/soltar.
    pub fn key_with(mac_sta: bool, mac_val: u16, mac_dly: u32) -> MacroEvent {
        MacroEvent {
            mac_sta,
            ..MacroEvent::key(mac_val, mac_dly)
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if !(MACRO_VAL_MIN..=MACRO_VAL_MAX).contains(&self.mac_val) {
            return Err(Error::MacroRange {
                field: "macVal",
                value: i64::from(self.mac_val),
                min: i64::from(MACRO_VAL_MIN),
                max: i64::from(MACRO_VAL_MAX),
            });
        }
        if self.mac_dly == 0 || self.mac_dly > MACRO_DELAY_MAX {
            return Err(Error::MacroRange {
                field: "macDly",
                value: i64::from(self.mac_dly),
                min: 1,
                max: i64::from(MACRO_DELAY_MAX),
            });
        }
        for (field, value) in [("xOffset", self.x_offset), ("yOffset", self.y_offset)] {
            if !(-32_767..=32_767).contains(&value) {
                return Err(Error::MacroRange {
                    field,
                    value: i64::from(value),
                    min: -32_767,
                    max: 32_767,
                });
            }
        }
        Ok(())
    }

    /// Atraso no formulário curto (`flags | dly`) ou longo (`flags`, `ff`,
    /// três bytes LE).
    fn write_delay(out: &mut Vec<u8>, flags: u8, mac_dly: u32) {
        if mac_dly <= MACRO_DELAY_SHORT {
            out.push(flags | mac_dly as u8);
        } else {
            out.push(flags);
            out.push(0xff);
            out.extend_from_slice(&mac_dly.to_le_bytes()[..3]);
        }
    }

    fn write_into(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        self.validate()?;
        out.push(wire_code(self.mac_val)?);
        match self.mac_val {
            MACRO_VAL_DPI => {
                out.extend_from_slice(&self.dpi_val.to_le_bytes());
                MacroEvent::write_delay(out, 0, self.mac_dly);
            }
            MACRO_VAL_XY => {
                // O vendor põe o atraso **antes** de X e Y e o marcador `ff`
                // **depois** dos dois (`fe 00 fb ff 06 00 ff 2c 01 00`).
                if self.mac_dly <= MACRO_DELAY_SHORT {
                    out.push(self.mac_dly as u8);
                } else {
                    out.push(0);
                }
                out.extend_from_slice(&self.x_offset.to_le_bytes());
                out.extend_from_slice(&self.y_offset.to_le_bytes());
                if self.mac_dly > MACRO_DELAY_SHORT {
                    out.push(0xff);
                    out.extend_from_slice(&self.mac_dly.to_le_bytes()[..3]);
                }
            }
            _ => MacroEvent::write_delay(out, if self.mac_sta { 0x80 } else { 0 }, self.mac_dly),
        }
        Ok(())
    }

    /// Lê um evento do começo de `bytes`, devolvendo o evento e quantos bytes
    /// ele ocupou.
    pub fn decode_from(bytes: &[u8]) -> Result<(MacroEvent, usize), Error> {
        let code = *bytes
            .first()
            .ok_or(Error::MacroBlock("evento truncado: falta o código"))?;
        let mac_val = mac_val_of(code)?;
        let mut event = MacroEvent {
            mac_val,
            ..MacroEvent::default()
        };
        // Os três leiautes que o vendor emite, na ordem em que ele os escreve.
        let (flags, used) = match mac_val {
            MACRO_VAL_DPI => {
                if bytes.len() < 4 {
                    return Err(Error::MacroBlock("evento de DPI truncado"));
                }
                event.dpi_val = u16::from_le_bytes([bytes[1], bytes[2]]);
                (bytes[3], 4)
            }
            MACRO_VAL_XY => {
                if bytes.len() < 6 {
                    return Err(Error::MacroBlock("evento de deslocamento truncado"));
                }
                event.x_offset = i16::from_le_bytes([bytes[2], bytes[3]]);
                event.y_offset = i16::from_le_bytes([bytes[4], bytes[5]]);
                (bytes[1], 6)
            }
            _ => {
                if bytes.len() < 2 {
                    return Err(Error::MacroBlock("evento truncado: falta o atraso"));
                }
                event.mac_sta = bytes[1] & 0x80 != 0;
                (bytes[1], 2)
            }
        };
        // Atraso: `flags & 0x7f` quando não é zero, senão `ff` + três bytes.
        let low = flags & 0x7f;
        let mut at = used;
        if low == 0 {
            // No evento de deslocamento o `ff` vem depois de X e Y.
            let marker = *bytes
                .get(at)
                .ok_or(Error::MacroBlock("atraso longo truncado: falta o `ff`"))?;
            if marker != 0xff {
                return Err(Error::MacroBlock("atraso longo sem o marcador `ff`"));
            }
            at += 1;
            let raw = bytes
                .get(at..at + 3)
                .ok_or(Error::MacroBlock("atraso longo truncado"))?;
            event.mac_dly = u32::from(raw[0]) | u32::from(raw[1]) << 8 | u32::from(raw[2]) << 16;
            at += 3;
        } else {
            event.mac_dly = u32::from(low);
        }
        Ok((event, at))
    }
}

/// O bloco de macro de um slot: `rptTimes` mais a lista de eventos.
///
/// `rptType` **não** está no bloco: ele viaja no registro de função da tecla
/// (`payload[1]` do frame `0x04`). [`Macro::decode`] devolve `0` nesse campo e
/// quem leu o registro preenche.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Macro {
    /// Tipo de repetição, 0..=2 (`J.macro.rptType`). Só usado no frame de
    /// chave; não entra no bloco.
    pub rpt_type: u8,
    /// Quantas vezes o macro repete, 1..=65535.
    pub rpt_times: u16,
    /// Eventos, na ordem de execução.
    pub events: Vec<MacroEvent>,
}

impl Macro {
    /// Bloco pronto para as páginas de 32 bytes: cabeçalho + eventos.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.rpt_type > 2 {
            return Err(Error::MacroRange {
                field: "rptType",
                value: i64::from(self.rpt_type),
                min: 0,
                max: 2,
            });
        }
        if self.rpt_times == 0 {
            return Err(Error::MacroRange {
                field: "rptTimes",
                value: 0,
                min: 1,
                max: i64::from(u16::MAX),
            });
        }
        let mut body = Vec::new();
        for event in &self.events {
            event.write_into(&mut body)?;
        }
        let body_len = u16::try_from(body.len())
            .map_err(|_| Error::MacroBlock("corpo do macro passa de 65535 bytes"))?;
        let mut out = Vec::with_capacity(MACRO_HEADER_LEN + body.len());
        out.extend_from_slice(&self.rpt_times.to_le_bytes());
        out.extend_from_slice(&body_len.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Interpreta o bloco. O comprimento declarado no cabeçalho manda: bytes
    /// além dele são padding da última página e são ignorados.
    pub fn decode(bytes: &[u8]) -> Result<Macro, Error> {
        if bytes.len() < MACRO_HEADER_LEN {
            return Err(Error::MacroBlock("bloco menor que o cabeçalho de 4 bytes"));
        }
        let rpt_times = u16::from_le_bytes([bytes[0], bytes[1]]);
        let body_len = usize::from(u16::from_le_bytes([bytes[2], bytes[3]]));
        let body = bytes
            .get(MACRO_HEADER_LEN..MACRO_HEADER_LEN + body_len)
            .ok_or(Error::MacroBlock(
                "bloco mais curto que o comprimento declarado",
            ))?;
        let mut events = Vec::new();
        let mut at = 0;
        while at < body.len() {
            let (event, used) = MacroEvent::decode_from(&body[at..])?;
            if used == 0 {
                return Err(Error::MacroBlock("evento de tamanho zero"));
            }
            events.push(event);
            at += used;
        }
        Ok(Macro {
            rpt_type: 0,
            rpt_times,
            events,
        })
    }
}

/// O vínculo entre uma tecla (0..=11) e um macro (0..=11), com os dois
/// interruptores que o vendor chama de `assinMacroOpen` e `randomOpen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroBinding {
    /// `keyID`, 0..=11.
    pub key_id: u8,
    /// `macroID`, 0..=11.
    pub macro_id: u8,
    /// `assinMacroOpen`: bit 7 do `payload[1]` do frame de chave.
    pub assin: bool,
    /// `randomOpen`: bit 7 do `payload[3]`.
    pub random: bool,
    /// Atraso aleatório em ms, 5..=100 (o SDK valida sempre, com ou sem
    /// `randomOpen`).
    pub random_delay: u8,
}

impl Default for MacroBinding {
    fn default() -> MacroBinding {
        MacroBinding {
            key_id: 0,
            macro_id: 0,
            assin: false,
            random: false,
            random_delay: 5,
        }
    }
}

impl MacroBinding {
    fn validate(&self) -> Result<(), Error> {
        for (field, value) in [("keyID", self.key_id), ("macroID", self.macro_id)] {
            if value >= MACRO_SLOTS {
                return Err(Error::MacroRange {
                    field,
                    value: i64::from(value),
                    min: 0,
                    max: i64::from(MACRO_SLOTS) - 1,
                });
            }
        }
        if !(5..=100).contains(&self.random_delay) {
            return Err(Error::MacroRange {
                field: "randomDelay",
                value: i64::from(self.random_delay),
                min: 5,
                max: 100,
            });
        }
        Ok(())
    }

    /// Frame `0x04` que amarra a tecla ao macro: `addr = keyID * 4`,
    /// payload `[0a, rptType | assin<<7, macroID, randomDelay | random<<7]`.
    pub fn key_frame(&self, mac: &Macro) -> Result<Frame, Error> {
        self.validate()?;
        if mac.rpt_type > 2 {
            return Err(Error::MacroRange {
                field: "rptType",
                value: i64::from(mac.rpt_type),
                min: 0,
                max: 2,
            });
        }
        let payload = [
            KEY_FUNC_MACRO_WIRE,
            mac.rpt_type | if self.assin { 0x80 } else { 0 },
            self.macro_id,
            self.random_delay | if self.random { 0x80 } else { 0 },
        ];
        Frame::encode(
            CMD_KEY_RECORD,
            0,
            u16::from(self.key_id) * KEY_RECORD_STRIDE,
            &payload,
        )
    }

    /// Frames `0x08` com o bloco fatiado em páginas de [`EEP_PAGE_LEN`]:
    /// `reg = macroID`, `addr = deslocamento`.
    pub fn block_frames(&self, block: &[u8]) -> Result<Vec<Frame>, Error> {
        self.validate()?;
        let mut frames = Vec::new();
        for (index, chunk) in block.chunks(usize::from(EEP_PAGE_LEN)).enumerate() {
            let offset = (index * usize::from(EEP_PAGE_LEN)) as u16;
            frames.push(Frame::encode(
                CMD_MACRO_BLOCK,
                self.macro_id,
                offset,
                chunk,
            )?);
        }
        Ok(frames)
    }
}

/// Pedido de leitura de uma página do bloco (`0x88`).
///
/// O vendor põe o `macroID` no **endereço**, somado ao deslocamento
/// (`transReadMacroPage(macroID, offset)` → `addr = macroID + offset`,
/// capturado: `macroID = 2`, páginas em `0x0002`, `0x0022`, `0x0042`).
pub fn macro_page_request(macro_id: u8, offset: u16) -> Result<Frame, Error> {
    if macro_id >= MACRO_SLOTS {
        return Err(Error::MacroRange {
            field: "macroID",
            value: i64::from(macro_id),
            min: 0,
            max: i64::from(MACRO_SLOTS) - 1,
        });
    }
    Frame::encode(
        CMD_MACRO_BLOCK_READ,
        0,
        u16::from(macro_id) + offset,
        &[0u8; EEP_PAGE_LEN as usize],
    )
}

/// Fala o protocolo Nex LITE sobre um [`FeatureTransport`].
pub struct Device<T: FeatureTransport> {
    transport: T,
}

impl<T: FeatureTransport> Device<T> {
    /// Envolve um transporte.
    pub fn new(transport: T) -> Device<T> {
        Device { transport }
    }

    /// Transporte de baixo.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Transporte de baixo, mutável.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Consome o `Device` devolvendo o transporte.
    pub fn into_transport(self) -> T {
        self.transport
    }

    /// Envia o frame e lê a resposta, conferindo o que `U(device, req)` confere
    /// (`re/vendor/yxt-mouse-sdk.pretty.js:1013-1023`).
    pub fn query(&mut self, frame: &Frame, reply_len: usize) -> Result<Vec<u8>, Error> {
        self.transport.send_feature(REPORT_ID, frame.as_bytes())?;
        let bytes = self.transport.recv_feature(REPORT_ID, reply_len)?;
        Reply::parse(frame, &bytes)?;
        Ok(bytes)
    }

    /// Envia sem ler resposta.
    pub fn send_only(&mut self, frame: &Frame) -> Result<(), Error> {
        self.transport.send_feature(REPORT_ID, frame.as_bytes())
    }

    // ---- estado ---------------------------------------------------------

    /// Pedido de informações de conexão (11 bytes, o mesmo que
    /// `getConnectInfo` monta).
    pub fn connect_info_request() -> Frame {
        Frame::encode(Cmd::ConnectInfo, 0, 0, &[0, 0, 0]).expect("payload fixo de 3 bytes")
    }

    /// Lê conexão, bateria e chip. O `connect()` do SDK faz o mesmo e usa
    /// `i[2]` como chip (`:1443-1447`).
    pub fn connect_info(&mut self) -> Result<ConnectInfo, Error> {
        let frame = Self::connect_info_request();
        let bytes = self.query(&frame, 32)?;
        let payload = &bytes[REPLY_PAYLOAD_OFFSET..];
        if payload.len() < 3 {
            return Err(Error::ShortResponse {
                got: payload.len(),
                need: 3,
            });
        }
        Ok(ConnectInfo {
            conn_status: payload[0],
            battery_level: payload[1],
            chip: payload[2],
        })
    }

    // ---- DPI ------------------------------------------------------------

    /// Grava a tabela de DPI (comando 0x06).
    pub fn set_dpi(&mut self, config: &DpiConfig) -> Result<(), Error> {
        let frame = Frame::encode(Cmd::Dpi, 0, 0, &config.encode()?)?;
        self.send_only(&frame)
    }

    /// Lê a tabela de DPI (comando 0x86, payload de 20 bytes zerados no pedido).
    pub fn get_dpi(&mut self) -> Result<DpiConfig, Error> {
        let frame = Frame::encode(Cmd::Dpi.read_byte(), 0, 0, &[0u8; 20])?;
        let bytes = self.query(&frame, 32)?;
        DpiConfig::decode(&bytes[REPLY_PAYLOAD_OFFSET..])
    }

    /// Grava a cor por estágio de DPI (comando 0x07).
    pub fn set_dpi_colors(&mut self, colors: &[Rgb; DPI_SLOTS]) -> Result<(), Error> {
        let frame = Frame::encode(Cmd::DpiColor, 0, 0, &encode_dpi_colors(colors))?;
        self.send_only(&frame)
    }

    /// Lê a cor por estágio de DPI (comando 0x87).
    pub fn get_dpi_colors(&mut self) -> Result<[Rgb; DPI_SLOTS], Error> {
        let frame = Frame::encode(Cmd::DpiColor.read_byte(), 0, 0, &[0u8; 24])?;
        let bytes = self.query(&frame, 32)?;
        decode_dpi_colors(&bytes[REPLY_PAYLOAD_OFFSET..])
    }

    // ---- taxa -----------------------------------------------------------

    /// Grava a taxa de report (comando 0x03).
    pub fn set_polling_rate(&mut self, hz: u32) -> Result<(), Error> {
        let frame = Frame::encode(Cmd::Rate, 0, 0, &[encode_rate(hz)?])?;
        self.send_only(&frame)
    }

    /// Lê a taxa de report (comando 0x83).
    pub fn get_polling_rate(&mut self) -> Result<u32, Error> {
        let frame = Frame::encode(Cmd::Rate.read_byte(), 0, 0, &[0u8; 1])?;
        let bytes = self.query(&frame, 32)?;
        decode_rate(bytes[REPLY_PAYLOAD_OFFSET])
    }

    // ---- LED ------------------------------------------------------------

    /// Grava a tabela de cor de LED (comando 0x09, endereço 0x0019) — o
    /// `light_mode` 0.
    pub fn set_led_colors(&mut self, colors: &LedColors) -> Result<(), Error> {
        self.set_led_colors_for(0, colors)
    }

    /// Grava a tabela de cor do `light_mode` pedido (comando 0x09, endereço
    /// [`led_color_addr`]).
    pub fn set_led_colors_for(&mut self, light_mode: u8, colors: &LedColors) -> Result<(), Error> {
        let frame = Frame::encode(Cmd::Led, 0, led_color_addr(light_mode), &colors.encode()?)?;
        self.send_only(&frame)
    }

    /// Lê a tabela de cor de LED (comando 0x89, mesmo endereço).
    pub fn get_led_colors(&mut self) -> Result<LedColors, Error> {
        self.get_led_colors_for(0)
    }

    /// Lê a tabela de cor do `light_mode` pedido (comando 0x89).
    pub fn get_led_colors_for(&mut self, light_mode: u8) -> Result<LedColors, Error> {
        let frame = Frame::encode(
            Cmd::Led.read_byte(),
            0,
            led_color_addr(light_mode),
            &[0u8; 25],
        )?;
        let bytes = self.query(&frame, 32)?;
        LedColors::decode(&bytes[REPLY_PAYLOAD_OFFSET..])
    }

    /// Liga a luz do jeito do vendor: lê o estado (comando 0x89, endereço 0) e
    /// grava `(lido & 0xc0) | 0x01`.
    ///
    /// É o caminho `setLightMode` do SDK, que ignora o `light_mode` recebido
    /// (ver [`light_on_byte`]). Se o estado lido for 0 o vendor considera a
    /// leitura falha e lança `set light mode failed`; aqui isso vira
    /// [`Error::Unsupported`], a mesma recusa que o resto do módulo usa.
    pub fn set_light_on(&mut self) -> Result<(), Error> {
        let read = self.get_light()?;
        if read == 0 {
            return Err(Error::Unsupported);
        }
        let frame = Frame::encode(Cmd::Led, 0, LED_STATE_ADDR, &[light_on_byte(read)])?;
        self.send_only(&frame)
    }

    /// Liga/desliga a luz e a economia de energia (comando 0x09, endereço 0),
    /// byte a byte — a API crua, para valores que a varredura não cobre.
    ///
    /// O byte gravado é [`power_saving_byte`]: `(raw & 0xbf) | (economia << 6)`.
    /// Passe `raw` como o byte que `get_light` devolveu e a economia como flag:
    /// `0x01` (ligada) → `0x41`, `0x45` → `0x45` (bit 7 e bits 0..=5 intactos,
    /// bit 6 é a flag), `0x80` → `0xc0`. O caminho de alto nível é
    /// [`Device::set_light_on`].
    pub fn set_light(&mut self, raw_low: u8, power_saving: bool) -> Result<(), Error> {
        let byte = power_saving_byte(raw_low, power_saving);
        let frame = Frame::encode(Cmd::Led, 0, LED_STATE_ADDR, &[byte])?;
        self.send_only(&frame)
    }

    /// Lê o byte de estado de luz (comando 0x89, endereço 0).
    pub fn get_light(&mut self) -> Result<u8, Error> {
        let frame = Frame::encode(Cmd::Led.read_byte(), 0, LED_STATE_ADDR, &[0u8; 1])?;
        let bytes = self.query(&frame, 32)?;
        Ok(bytes[REPLY_PAYLOAD_OFFSET])
    }

    // ---- ajustes --------------------------------------------------------

    /// Tempo até suspender, em minutos (1..=30). O frame grava segundos em u16
    /// LE: 5 min → `2c 01`.
    pub fn set_sleep_time(&mut self, minutes: u8) -> Result<(), Error> {
        if !(1..=30).contains(&minutes) {
            return Err(Error::Level {
                field: "sleep_time",
                value: minutes,
                min: 1,
                max: 30,
            });
        }
        let frame = Frame::encode(
            Cmd::Sys,
            REG_SLEEP_TIME,
            0,
            &(u16::from(minutes) * 60).to_le_bytes(),
        )?;
        self.send_only(&frame)
    }

    /// Debounce em milissegundos (1..=20), um byte.
    pub fn set_debounce(&mut self, ms: u8) -> Result<(), Error> {
        if !(1..=20).contains(&ms) {
            return Err(Error::Level {
                field: "debounce",
                value: ms,
                min: 1,
                max: 20,
            });
        }
        let frame = Frame::encode(Cmd::Misc, REG_DEBOUNCE, 0, &[ms])?;
        self.send_only(&frame)
    }

    /// Acordar ao mover: 0 ou 1.
    pub fn set_move_wake_up(&mut self, on: bool) -> Result<(), Error> {
        let frame = Frame::encode(Cmd::Misc, REG_MOVE_WAKE_UP, 0, &[u8::from(on)])?;
        self.send_only(&frame)
    }

    /// Altura de liftoff: 1 ou 2, gravada como `(level - 1) * 2` (1 → 0, 2 → 2).
    pub fn set_lod(&mut self, level: u8) -> Result<(), Error> {
        if !(1..=2).contains(&level) {
            return Err(Error::Level {
                field: "lod",
                value: level,
                min: 1,
                max: 2,
            });
        }
        let frame = Frame::encode(Cmd::Sys, REG_LOD, 0, &[(level - 1) * 2])?;
        self.send_only(&frame)
    }

    /// Modo de cena 0..=2, gravado como `(mode << 4) | 1` (0 → 0x01, 1 → 0x11,
    /// 2 → 0x21).
    pub fn set_scene_mode(&mut self, mode: u8) -> Result<(), Error> {
        if mode > 2 {
            return Err(Error::Level {
                field: "scene_mode",
                value: mode,
                min: 0,
                max: 2,
            });
        }
        let frame = Frame::encode(Cmd::Sys, REG_SCENE, 0, &[mode << 4 | 0x01])?;
        self.send_only(&frame)
    }

    // ---- macro ----------------------------------------------------------

    /// Grava o macro: primeiro o registro da tecla (`0x04`, `addr = keyID *
    /// 4`), depois o bloco em páginas de 32 bytes (`0x08`, `reg = macroID`).
    ///
    /// É a ordem de `key.setKeyFunc` com `keyFunc = macroKey`
    /// (`re/vendor/yxt-mouse-sdk.pretty.js:1594-1620`), capturada em
    /// `fixtures/nex_lite_macro_capture.mjs`.
    pub fn set_macro(&mut self, binding: &MacroBinding, mac: &Macro) -> Result<(), Error> {
        let key = binding.key_frame(mac)?;
        let block = mac.encode()?;
        let pages = binding.block_frames(&block)?;
        self.send_only(&key)?;
        for page in pages {
            self.send_only(&page)?;
        }
        Ok(())
    }

    /// Frames que [`Device::set_macro`] mandaria, sem transporte — o mesmo que
    /// a captura do SDK registra.
    pub fn macro_frames(binding: &MacroBinding, mac: &Macro) -> Result<Vec<Frame>, Error> {
        let mut frames = vec![binding.key_frame(mac)?];
        frames.extend(binding.block_frames(&mac.encode()?)?);
        Ok(frames)
    }

    /// Lê o bloco do macro `macro_id`: a primeira página (`0x88`, `addr =
    /// macroID`) diz o comprimento no cabeçalho; as demais vêm em páginas de
    /// [`EEP_PAGE_LEN`] até fechar.
    ///
    /// O `rptType` do bloco devolvido é `0`: ele não viaja no bloco, e sim no
    /// registro da tecla, que este método não lê.
    pub fn get_macro(&mut self, macro_id: u8) -> Result<Macro, Error> {
        let first = macro_page_request(macro_id, 0)?;
        let bytes = self.query(&first, 32)?;
        let page = &bytes[REPLY_PAYLOAD_OFFSET..];
        if page.len() < MACRO_HEADER_LEN {
            return Err(Error::ShortResponse {
                got: page.len(),
                need: MACRO_HEADER_LEN,
            });
        }
        let total = usize::from(u16::from_le_bytes([page[2], page[3]])) + MACRO_HEADER_LEN;
        let mut block = page.to_vec();
        block.truncate(total.min(block.len()));
        let mut offset = usize::from(EEP_PAGE_LEN);
        while block.len() < total {
            let request = macro_page_request(macro_id, offset as u16)?;
            let bytes = self.query(&request, 32)?;
            let page = &bytes[REPLY_PAYLOAD_OFFSET..];
            if page.is_empty() {
                return Err(Error::MacroBlock("página vazia antes do fim do bloco"));
            }
            let want = (total - block.len()).min(page.len());
            block.extend_from_slice(&page[..want]);
            offset += usize::from(EEP_PAGE_LEN);
        }
        Macro::decode(&block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Transporte de mentira que grava o que foi enviado e devolve respostas
    /// roteirizadas.
    #[derive(Default)]
    struct Recorder {
        sent: Vec<Vec<u8>>,
        replies: Vec<Vec<u8>>,
    }

    impl FeatureTransport for Recorder {
        fn send_feature(&mut self, _report_id: u8, data: &[u8]) -> Result<(), Error> {
            self.sent.push(data.to_vec());
            Ok(())
        }

        fn recv_feature(&mut self, _report_id: u8, _len: usize) -> Result<Vec<u8>, Error> {
            if self.replies.is_empty() {
                return Err(Error::ShortResponse { got: 0, need: 9 });
            }
            Ok(self.replies.remove(0))
        }
    }

    /// Resposta sintética com status 1 e payload no offset 9.
    fn reply(request: &Frame, payload: &[u8]) -> Vec<u8> {
        let req = request.as_bytes();
        let mut out = vec![0u8; REPLY_PAYLOAD_OFFSET];
        out[3] = req[2] | 0x80;
        out[5] = req[4];
        out[8] = 1;
        out.extend_from_slice(payload);
        out.resize(out.len().max(64), 0);
        out
    }

    // ---- frames dourados (capturados do SDK do fornecedor) ---------------

    #[test]
    fn dpi_frame_matches_vendor_bytes() {
        let cfg = DpiConfig {
            current: 0,
            values: [400, 800, 1600, 3200, 6400, 12000, 22000, 26000],
            enabled: [true, true, true, true, false, false, false, false],
        };
        let frame = Frame::encode(Cmd::Dpi, 0, 0, &cfg.encode().unwrap()).unwrap();
        assert_eq!(
            hex(frame.as_bytes()),
            "00 00 06 00 00 00 00 14 0f 01 07 00 0f 00 1f 00 3f 00 7f 00 ef 00 b7 01 07 02 00 00"
        );
    }

    #[test]
    fn dpi_minimum_is_zero_on_the_wire() {
        let cfg = DpiConfig {
            current: 0,
            values: [50; DPI_SLOTS],
            enabled: [true, false, false, false, false, false, false, false],
        };
        let frame = Frame::encode(Cmd::Dpi, 0, 0, &cfg.encode().unwrap()).unwrap();
        assert_eq!(
            hex(frame.as_bytes()),
            "00 00 06 00 00 00 00 14 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"
        );
    }

    #[test]
    fn dpi_round_trips_through_the_wire_format() {
        let cfg = DpiConfig {
            current: 3,
            values: [500, 1000, 1500, 2000, 2500, 3000, 3500, 4000],
            enabled: [true, false, true, false, true, false, true, false],
        };
        let payload = cfg.encode().unwrap();
        assert_eq!(payload[0], 0x55);
        assert_eq!(payload[1], 4);
        assert_eq!(DpiConfig::decode(&payload).unwrap(), cfg);
    }

    #[test]
    fn dpi_rejects_off_step_and_out_of_range() {
        let mut cfg = DpiConfig {
            current: 0,
            values: [800; DPI_SLOTS],
            enabled: [true; DPI_SLOTS],
        };
        cfg.values[0] = 1234;
        assert!(matches!(
            cfg.encode(),
            Err(Error::DpiOutOfRange { value: 1234, .. })
        ));
        cfg.values[0] = 30_000;
        assert!(cfg.encode().is_err());
        cfg.values[0] = 0;
        assert!(cfg.encode().is_err());
    }

    #[test]
    fn polling_rate_frames_match_vendor_bytes() {
        for (hz, byte) in [(125u32, "08"), (250, "04"), (500, "02"), (1000, "01")] {
            let frame = Frame::encode(Cmd::Rate, 0, 0, &[encode_rate(hz).unwrap()]).unwrap();
            assert_eq!(
                hex(frame.as_bytes()),
                format!("00 00 03 00 00 00 00 01 {byte}")
            );
            assert_eq!(decode_rate(encode_rate(hz).unwrap()).unwrap(), hz);
        }
        assert!(matches!(
            encode_rate(2000),
            Err(Error::UnsupportedRate { hz: 2000 })
        ));
    }

    #[test]
    fn led_frame_matches_vendor_bytes() {
        let colors = LedColors {
            speed: 6,
            direct: 1,
            bright: 5,
            enabled: [true; LED_ZONES],
            colors: [
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
                Rgb { r: 1, g: 2, b: 3 },
            ],
        };
        let frame = Frame::encode(Cmd::Led, 0, LED_COLOR_ADDR, &colors.encode().unwrap()).unwrap();
        assert_eq!(
            hex(frame.as_bytes()),
            "00 00 09 00 00 19 00 19 07 01 00 7f 02 01 03 02 01 03 02 01 03 02 01 03 02 01 03 02 01 03 02 01 03"
        );
    }

    #[test]
    fn led_brightness_is_inverted_on_the_wire() {
        let mut colors = LedColors {
            speed: 0,
            direct: 0,
            bright: 0,
            enabled: [true; LED_ZONES],
            colors: [Rgb { r: 1, g: 2, b: 3 }; LED_ZONES],
        };
        let payload = colors.encode().unwrap();
        assert_eq!(&payload[..4], &[0x01, 0x00, 0x05, 0x7f]);
        colors.bright = 5;
        assert_eq!(colors.encode().unwrap()[2], 0x00);
        // Brilho 6 não existe: a lista do SDK é 0..=5.
        colors.bright = 6;
        assert!(colors.encode().is_err());
    }

    #[test]
    fn led_enable_mask_is_seven_bits() {
        let mut colors = LedColors {
            speed: 0,
            direct: 0,
            bright: 5,
            enabled: [false; LED_ZONES],
            colors: [Rgb::default(); LED_ZONES],
        };
        colors.enabled[6] = true;
        let payload = colors.encode().unwrap();
        assert_eq!(payload[3], 0x40);
        // A zona 6 cai no fim do bloco: 4 de cabeçalho + 6 triplas.
        assert_eq!(&payload[4 + 18..4 + 21], &[0x00, 0x00, 0x00]);
        colors.enabled[6] = false;
        assert_eq!(colors.encode().unwrap()[3], 0x00);
    }

    #[test]
    fn led_round_trips() {
        let colors = LedColors {
            speed: 3,
            direct: 0,
            bright: 2,
            enabled: [true, false, true, false, true, false, true],
            colors: (0..LED_ZONES)
                .map(|i| Rgb {
                    r: i as u8,
                    g: (i as u8) * 2,
                    b: (i as u8) * 3,
                })
                .collect::<Vec<_>>()
                .try_into()
                .unwrap(),
        };
        assert_eq!(
            LedColors::decode(&colors.encode().unwrap()).unwrap(),
            colors
        );
    }

    #[test]
    fn dpi_colors_are_stored_green_first() {
        let colors = [Rgb { r: 1, g: 2, b: 3 }; DPI_SLOTS];
        let payload = encode_dpi_colors(&colors);
        assert_eq!(hex(&payload[..6]), "02 01 03 02 01 03");
        assert_eq!(decode_dpi_colors(&payload).unwrap(), colors);
        let frame = Frame::encode(Cmd::DpiColor, 0, 0, &payload).unwrap();
        assert_eq!(&hex(frame.as_bytes())[..23], "00 00 07 00 00 00 00 18");
    }

    #[test]
    fn sys_and_misc_frames_match_vendor_bytes() {
        let cases: [(&str, Cmd, u8, u16, Vec<u8>); 5] = [
            (
                "sleep 5 min",
                Cmd::Sys,
                REG_SLEEP_TIME,
                0,
                (5u16 * 60).to_le_bytes().to_vec(),
            ),
            ("debounce 8 ms", Cmd::Misc, REG_DEBOUNCE, 0, vec![8]),
            ("move wake up", Cmd::Misc, REG_MOVE_WAKE_UP, 0, vec![1]),
            ("lod 2", Cmd::Sys, REG_LOD, 0, vec![2]),
            ("scene 1", Cmd::Sys, REG_SCENE, 0, vec![0x11]),
        ];
        let expected = [
            "00 00 02 00 03 00 00 02 2c 01",
            "00 00 0a 00 02 00 00 01 08",
            "00 00 0a 00 06 00 00 01 01",
            "00 00 02 00 06 00 00 01 02",
            "00 00 02 00 08 00 00 01 11",
        ];
        for (i, (name, cmd, reg, addr, payload)) in cases.iter().enumerate() {
            let frame = Frame::encode(*cmd, *reg, *addr, payload).unwrap();
            assert_eq!(hex(frame.as_bytes()), expected[i], "{name}");
        }
    }

    #[test]
    fn light_state_bit_six_is_power_saving() {
        let mut transport = Recorder::default();
        let mut device = Device::new(transport);
        device.set_light(0x01, false).unwrap();
        device.set_light(0x01, true).unwrap();
        transport = device.into_transport();
        assert_eq!(hex(&transport.sent[0]), "00 00 09 00 00 00 00 01 01");
        assert_eq!(hex(&transport.sent[1]), "00 00 09 00 00 00 00 01 41");
    }

    #[test]
    fn connect_info_request_matches_vendor_bytes() {
        let frame = Device::<Recorder>::connect_info_request();
        assert_eq!(hex(frame.as_bytes()), "00 00 81 00 00 00 00 03 00 00 00");
    }

    #[test]
    fn connect_info_decodes_status_battery_and_chip() {
        let request = Device::<Recorder>::connect_info_request();
        let mut transport = Recorder::default();
        transport.replies.push(reply(&request, &[1, 77, 6]));
        let mut device = Device::new(transport);
        let info = device.connect_info().unwrap();
        assert_eq!(
            info,
            ConnectInfo {
                conn_status: 1,
                battery_level: 77,
                chip: 6
            }
        );
        assert_eq!(
            hex(&device.transport().sent[0]),
            "00 00 81 00 00 00 00 03 00 00 00"
        );
    }

    #[test]
    fn read_requests_carry_the_high_bit() {
        let dpi = Frame::encode(Cmd::Dpi.read_byte(), 0, 0, &[0u8; 20]).unwrap();
        assert_eq!(&hex(dpi.as_bytes())[..8], "00 00 86");
        let rate = Frame::encode(Cmd::Rate.read_byte(), 0, 0, &[0u8; 1]).unwrap();
        assert_eq!(hex(rate.as_bytes()), "00 00 83 00 00 00 00 01 00");
        let led = Frame::encode(Cmd::Led.read_byte(), 0, LED_COLOR_ADDR, &[0u8; 25]).unwrap();
        assert_eq!(&hex(led.as_bytes())[..23], "00 00 89 00 00 19 00 19");
    }

    /// Prova a ordem do endereço: leitura de página de macro em 768 manda
    /// `00 00 88 00 00 00 03 20` — `0x0300` little-endian em `[5..=6]`
    /// (capturado de `transReadMacroPage`, corpo `@0x11D56` no wasm).
    #[test]
    fn address_is_little_endian_on_the_wire() {
        let frame = Frame::encode(0x88u8, 0, 768, &[0u8; 32]).unwrap();
        assert_eq!(&hex(frame.as_bytes())[..23], "00 00 88 00 00 00 03 20");
        let frame = Frame::encode(0x88u8, 0, 32, &[0u8; 32]).unwrap();
        assert_eq!(&hex(frame.as_bytes())[..23], "00 00 88 00 00 20 00 20");
    }

    #[test]
    fn get_polling_rate_decodes_the_reply() {
        let request = Frame::encode(Cmd::Rate.read_byte(), 0, 0, &[0u8; 1]).unwrap();
        let mut transport = Recorder::default();
        transport.replies.push(reply(&request, &[0x04]));
        let mut device = Device::new(transport);
        assert_eq!(device.get_polling_rate().unwrap(), 250);
    }

    #[test]
    fn reply_validation_rejects_bad_echo_and_zero_status() {
        let request = Device::<Recorder>::connect_info_request();
        let good = reply(&request, &[1, 50, 6]);
        assert!(Reply::parse(&request, &good).is_ok());

        let mut bad_cmd = good.clone();
        bad_cmd[3] = 0x01;
        assert!(matches!(
            Reply::parse(&request, &bad_cmd),
            Err(Error::UnexpectedCmd { .. })
        ));

        let mut zero_status = good.clone();
        zero_status[8] = 0;
        assert!(matches!(
            Reply::parse(&request, &zero_status),
            Err(Error::Unsupported)
        ));

        assert!(matches!(
            Reply::parse(&request, &[0u8; 4]),
            Err(Error::ShortResponse { .. })
        ));
    }

    #[test]
    fn ranges_are_validated_before_sending() {
        let transport = Recorder::default();
        let mut device = Device::new(transport);
        assert!(device.set_sleep_time(0).is_err());
        assert!(device.set_sleep_time(31).is_err());
        assert!(device.set_debounce(0).is_err());
        assert!(device.set_debounce(21).is_err());
        assert!(device.set_lod(0).is_err());
        assert!(device.set_lod(3).is_err());
        assert!(device.set_scene_mode(3).is_err());
    }

    #[test]
    fn hardware_facing_paths_send_the_expected_frames() {
        let mut transport = Recorder::default();
        transport.replies.push(Vec::new());
        let mut device = Device::new(transport);
        device.set_polling_rate(1000).unwrap();
        device.set_scene_mode(2).unwrap();
        device.set_move_wake_up(false).unwrap();
        let transport = device.into_transport();
        assert_eq!(hex(&transport.sent[0]), "00 00 03 00 00 00 00 01 01");
        assert_eq!(hex(&transport.sent[1]), "00 00 02 00 08 00 00 01 21");
        assert_eq!(hex(&transport.sent[2]), "00 00 0a 00 06 00 00 01 00");
    }

    // ---- varredura do SDK do fornecedor -----------------------------------
    //
    // `fixtures/nex_lite_led_sweep.json` sai de `fixtures/nex_lite_led_sweep.mjs`
    // rodando o SDK original; nenhum destes valores foi escrito à mão.

    fn sweep() -> serde_json::Value {
        serde_json::from_str(include_str!("../fixtures/nex_lite_led_sweep.json"))
            .expect("fixture da varredura do SDK")
    }

    fn byte_at(value: &serde_json::Value, key: &str) -> u8 {
        u8::try_from(value[key].as_u64().expect("inteiro")).expect("cabe em u8")
    }

    fn channels(value: &serde_json::Value, key: &str) -> Vec<u8> {
        value[key]
            .as_array()
            .expect("array de canais")
            .iter()
            .map(|v| u8::try_from(v.as_u64().unwrap()).unwrap())
            .collect()
    }

    /// 924 combinações de `light_mode`/`bright`/`speed`/`direct`: o frame que o
    /// crate monta tem que ser byte a byte o que o SDK emitiu, endereço incluso.
    #[test]
    fn led_info_sweep_matches_the_vendor_frame_for_frame() {
        let doc = sweep();
        let colors = &doc["colors"];
        // `color_en` tem oito entradas na API, mas o WASM lê só as sete
        // primeiras (o laço de `f56` para em 7) — a oitava nunca vai ao fio.
        let enabled: Vec<bool> = channels(colors, "color_en")
            .iter()
            .take(LED_ZONES)
            .map(|v| *v != 0)
            .collect();
        let red = channels(colors, "color_r");
        let green = channels(colors, "color_g");
        let blue = channels(colors, "color_b");
        let entries = doc["led_info"].as_array().expect("lista led_info");
        assert_eq!(entries.len(), 924);

        let mut checked = 0;
        for entry in entries {
            let light_mode = byte_at(entry, "light_mode");
            let bright = byte_at(entry, "bright");
            let speed = byte_at(entry, "speed");
            let direct = byte_at(entry, "direct");
            let led = LedColors {
                speed,
                direct,
                bright,
                enabled: enabled.clone().try_into().unwrap(),
                colors: (0..LED_ZONES)
                    .map(|i| Rgb {
                        r: red[i],
                        g: green[i],
                        b: blue[i],
                    })
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap(),
            };
            let frame = Frame::encode(
                Cmd::Led,
                0,
                led_color_addr(light_mode),
                &led.encode().unwrap(),
            )
            .unwrap();
            assert_eq!(
                hex(frame.as_bytes()),
                entry["frame"].as_str().unwrap(),
                "light_mode={light_mode} bright={bright} speed={speed} direct={direct}"
            );
            checked += 1;
        }
        assert_eq!(checked, 924);
    }

    /// O endereço da tabela anda de 25 em 25 com o `light_mode` e dá a volta em
    /// 63 — provado pela varredura, não pela fórmula.
    #[test]
    fn led_tables_are_one_address_per_light_mode() {
        let doc = sweep();
        let mut seen = std::collections::BTreeMap::new();
        for entry in doc["led_info"].as_array().unwrap() {
            let frame = entry["frame"].as_str().unwrap();
            let low = u8::from_str_radix(&frame[15..17], 16).unwrap();
            let high = u8::from_str_radix(&frame[18..20], 16).unwrap();
            let addr = u16::from(low) | (u16::from(high) << 8);
            seen.insert(byte_at(entry, "light_mode"), addr);
        }
        for (mode, addr) in &seen {
            assert_eq!(*addr, led_color_addr(*mode), "light_mode {mode}");
        }
        assert_eq!(seen[&0], 25);
        assert_eq!(seen[&1], 50);
        assert_eq!(seen[&8], 225);
        assert_eq!(seen[&63], 0);
        assert_eq!(seen[&255], 0);
    }

    /// 256 `light_mode` × 4 estados lidos: o SDK ignora o modo pedido e grava
    /// `(lido & 0xc0) | 1`.
    #[test]
    fn light_switch_byte_matches_the_vendor_sweep() {
        let doc = sweep();
        let entries = doc["light_mode"].as_array().expect("lista light_mode");
        assert_eq!(entries.len(), 1024);
        let mut per_state: std::collections::BTreeMap<u8, std::collections::BTreeSet<u8>> =
            std::collections::BTreeMap::new();
        for entry in entries {
            let read = byte_at(entry, "read");
            let frame = entry["frame"].as_str().unwrap();
            assert_eq!(&frame[..23], "00 00 09 00 00 00 00 01");
            let byte = u8::from_str_radix(&frame[24..26], 16).unwrap();
            assert_eq!(byte, light_on_byte(read), "lido 0x{read:02x}");
            per_state.entry(read).or_default().insert(byte);
        }
        // Um único byte por estado lido, qualquer que seja o light_mode pedido.
        for (read, bytes) in &per_state {
            assert_eq!(bytes.len(), 1, "estado 0x{read:02x} variou");
            assert_eq!(*bytes.iter().next().unwrap(), light_on_byte(*read));
        }
    }

    #[test]
    fn power_saving_byte_matches_the_vendor_sweep() {
        let doc = sweep();
        let entries = doc["power_saving"].as_array().expect("lista power_saving");
        assert_eq!(entries.len(), 10);
        for entry in entries {
            let read = byte_at(entry, "read");
            let on = byte_at(entry, "power_saving") != 0;
            let frame = entry["frame"].as_str().unwrap();
            let byte = u8::from_str_radix(&frame[24..26], 16).unwrap();
            assert_eq!(
                byte,
                power_saving_byte(read, on),
                "lido 0x{read:02x} on={on}"
            );
        }
        assert_eq!(power_saving_byte(0x45, true), 0x45);
        assert_eq!(power_saving_byte(0x45, false), 0x05);
        assert_eq!(power_saving_byte(0x80, true), 0xc0);
        assert_eq!(power_saving_byte(0xff, false), 0xbf);
    }

    /// As fronteiras que o SDK recusa antes de chegar no WASM continuam sendo
    /// recusadas aqui, com o mesmo primeiro valor fora de faixa.
    #[test]
    fn sweep_rejections_match_the_vendor_boundaries() {
        let doc = sweep();
        for entry in doc["rejected"].as_array().unwrap() {
            let field = entry["field"].as_str().unwrap();
            let first = byte_at(entry, "first");
            let mut led = LedColors {
                speed: 3,
                direct: 1,
                bright: 3,
                enabled: [true; LED_ZONES],
                colors: [Rgb::default(); LED_ZONES],
            };
            match field {
                "bright" => {
                    assert_eq!(first, 6);
                    led.bright = first;
                    assert!(led.encode().is_err());
                }
                "speed" => {
                    assert_eq!(first, 7);
                    led.speed = first;
                    assert!(led.encode().is_err());
                }
                "direct" => {
                    assert_eq!(first, 2);
                    led.direct = first;
                    assert!(led.encode().is_err());
                }
                _ => {}
            }
        }
    }

    /// Estado de luz zero: o SDK trata como falha de leitura e não escreve.
    #[test]
    fn set_light_on_refuses_a_zero_state_like_the_sdk() {
        let request = Frame::encode(Cmd::Led.read_byte(), 0, LED_STATE_ADDR, &[0u8; 1]).unwrap();
        let mut transport = Recorder::default();
        transport.replies.push(reply(&request, &[0x00]));
        let mut device = Device::new(transport);
        assert!(matches!(device.set_light_on(), Err(Error::Unsupported)));
        assert!(device
            .transport()
            .sent
            .iter()
            .all(|frame| frame[2] != Cmd::Led.byte()));
    }

    #[test]
    fn set_light_on_reads_then_writes_the_vendor_byte() {
        let request = Frame::encode(Cmd::Led.read_byte(), 0, LED_STATE_ADDR, &[0u8; 1]).unwrap();
        for (state, expected) in [
            (0x01u8, "00 00 09 00 00 00 00 01 01"),
            (0x80, "00 00 09 00 00 00 00 01 81"),
        ] {
            let mut transport = Recorder::default();
            transport.replies.push(reply(&request, &[state]));
            let mut device = Device::new(transport);
            device.set_light_on().unwrap();
            let transport = device.into_transport();
            assert_eq!(hex(&transport.sent[1]), expected);
        }
    }

    #[test]
    fn set_led_colors_for_uses_the_light_mode_address() {
        let led = LedColors {
            speed: 3,
            direct: 1,
            bright: 3,
            enabled: [true; LED_ZONES],
            colors: [Rgb { r: 1, g: 2, b: 3 }; LED_ZONES],
        };
        let mut transport = Recorder::default();
        let mut device = Device::new(transport);
        device.set_led_colors_for(8, &led).unwrap();
        device.set_led_colors(&led).unwrap();
        transport = device.into_transport();
        assert_eq!(&hex(&transport.sent[0])[..23], "00 00 09 00 00 e1 00 19");
        assert_eq!(&hex(&transport.sent[1])[..23], "00 00 09 00 00 19 00 19");
    }

    // ---- macro: bytes dourados do SDK ------------------------------------

    /// A macro que a fixture capturou: A down/up e 1 down.
    fn captured_macro() -> Macro {
        Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![
                MacroEvent::key_with(true, 2000, 20),
                MacroEvent::key_with(false, 2000, 30),
                MacroEvent::key_with(true, 2026, 40),
            ],
        }
    }

    #[test]
    fn macro_block_matches_the_vendor_blob() {
        let block = captured_macro().encode().unwrap();
        assert_eq!(hex(&block), "01 00 06 00 04 94 04 1e 1e a8");
    }

    #[test]
    fn macro_key_frame_matches_the_vendor_bytes() {
        let binding = MacroBinding {
            key_id: 1,
            macro_id: 2,
            assin: false,
            random: false,
            random_delay: 5,
        };
        let frames = Device::<Recorder>::macro_frames(&binding, &captured_macro()).unwrap();
        assert_eq!(
            hex(frames[0].as_bytes()),
            "00 00 04 00 00 04 00 04 0a 00 02 05"
        );
        assert_eq!(hex(&frames[1].as_bytes()[..8]), "00 00 08 00 02 00 00 0a");
    }

    #[test]
    fn macro_wire_codes_match_the_capture() {
        // Ancoras da tabela capturada valor por valor (176 entradas).
        for (value, code) in [
            (2000u16, 0x04u8),
            (2025, 0x1d),
            (2100, 0x68),
            (2160, 0xa4),
            (2161, 0xe0),
            (2169, 0xe8),
            (2173, 0xec),
            (2174, 0xfa),
            (2175, 0xfe),
        ] {
            assert_eq!(wire_code(value).unwrap(), code, "wire_code({value})");
            assert_eq!(mac_val_of(code).unwrap(), value, "mac_val_of({code:#04x})");
        }
        assert!(wire_code(1999).is_err());
        assert!(wire_code(2176).is_err());
        assert!(mac_val_of(0x03).is_err());
    }

    #[test]
    fn macro_flags_land_in_the_vendor_bits() {
        let macro_ = captured_macro();
        let binding = MacroBinding {
            assin: true,
            random: true,
            random_delay: 60,
            ..MacroBinding::default()
        };
        assert_eq!(
            hex(binding.key_frame(&macro_).unwrap().as_bytes()),
            "00 00 04 00 00 00 00 04 0a 80 00 bc"
        );
        let zero = MacroBinding {
            random_delay: 99,
            ..MacroBinding::default()
        };
        assert_eq!(
            hex(zero.key_frame(&macro_).unwrap().as_bytes()),
            "00 00 04 00 00 00 00 04 0a 00 00 63"
        );
    }

    #[test]
    fn macro_pages_split_at_32_like_the_vendor() {
        // O blob de 40 eventos que o harness capturou: 84 bytes → 32 + 32 + 20.
        let mut events = Vec::new();
        for i in 0..40u16 {
            events.push(MacroEvent::key_with(
                i % 2 == 1,
                2000 + (i % 26),
                10 + u32::from(i),
            ));
        }
        let mac = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events,
        };
        let block = mac.encode().unwrap();
        assert_eq!(block.len(), 84);
        assert_eq!(hex(&block[..12]), "01 00 50 00 04 0a 05 8b 06 0c 07 8d");
        let binding = MacroBinding {
            key_id: 11,
            macro_id: 5,
            ..MacroBinding::default()
        };
        let frames = Device::<Recorder>::macro_frames(&binding, &mac).unwrap();
        assert_eq!(frames.len(), 4, "chave + três páginas");
        assert_eq!(
            hex(frames[0].as_bytes()),
            "00 00 04 00 00 2c 00 04 0a 00 05 05"
        );
        assert_eq!(hex(&frames[1].as_bytes()[..8]), "00 00 08 00 05 00 00 20");
        assert_eq!(hex(&frames[2].as_bytes()[..8]), "00 00 08 00 05 20 00 20");
        assert_eq!(hex(&frames[3].as_bytes()[..8]), "00 00 08 00 05 40 00 14");
    }

    #[test]
    fn macro_delay_form_switches_at_127() {
        let short = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent::key_with(true, 2000, 127)],
        };
        assert_eq!(hex(&short.encode().unwrap()), "01 00 02 00 04 ff");
        let long = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent::key_with(false, 2000, 128)],
        };
        assert_eq!(
            hex(&long.encode().unwrap()),
            "01 00 06 00 04 00 ff 80 00 00"
        );
        let big = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent::key_with(true, 2000, 600_000)],
        };
        assert_eq!(hex(&big.encode().unwrap()), "01 00 06 00 04 80 ff c0 27 09");
    }

    #[test]
    fn macro_dpi_and_offset_events_match_the_vendor() {
        let dpi = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent {
                mac_val: MACRO_VAL_DPI,
                dpi_val: 7,
                mac_dly: 20,
                ..MacroEvent::default()
            }],
        };
        assert_eq!(hex(&dpi.encode().unwrap()), "01 00 04 00 fa 07 00 14");
        let xy = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent {
                mac_val: MACRO_VAL_XY,
                x_offset: -5,
                y_offset: 6,
                mac_dly: 300,
                ..MacroEvent::default()
            }],
        };
        assert_eq!(
            hex(&xy.encode().unwrap()),
            "01 00 0a 00 fe 00 fb ff 06 00 ff 2c 01 00"
        );
    }

    #[test]
    fn macro_round_trips_through_the_vendor_layout() {
        let mac = Macro {
            rpt_type: 0,
            rpt_times: 300,
            events: vec![
                MacroEvent::key_with(true, 2169, 1),
                MacroEvent::key_with(false, 2173, 128),
                MacroEvent {
                    mac_val: MACRO_VAL_DPI,
                    dpi_val: 3,
                    mac_dly: 127,
                    ..MacroEvent::default()
                },
                MacroEvent {
                    mac_val: MACRO_VAL_XY,
                    x_offset: 12,
                    y_offset: -34,
                    mac_dly: 70_000,
                    ..MacroEvent::default()
                },
            ],
        };
        let block = mac.encode().unwrap();
        let decoded = Macro::decode(&block).unwrap();
        assert_eq!(decoded.rpt_times, 300);
        assert_eq!(decoded.events.len(), 4);
        assert_eq!(decoded.events[0], MacroEvent::key_with(true, 2169, 1));
        assert_eq!(decoded.events[1], MacroEvent::key_with(false, 2173, 128));
        assert_eq!(decoded.events[2].dpi_val, 3);
        assert_eq!(decoded.events[2].mac_dly, 127);
        assert_eq!(decoded.events[3].x_offset, 12);
        assert_eq!(decoded.events[3].y_offset, -34);
        assert_eq!(decoded.events[3].mac_dly, 70_000);
        assert_eq!(decoded.encode().unwrap(), block);
    }

    #[test]
    fn macro_refuses_out_of_range_fields() {
        let bad = Macro {
            rpt_type: 3,
            rpt_times: 1,
            events: vec![],
        };
        assert!(matches!(
            bad.encode(),
            Err(Error::MacroRange {
                field: "rptType",
                ..
            })
        ));
        let zero_times = Macro {
            rpt_type: 0,
            rpt_times: 0,
            events: vec![],
        };
        assert!(matches!(
            zero_times.encode(),
            Err(Error::MacroRange {
                field: "rptTimes",
                ..
            })
        ));
        let bad_val = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent::key(1999, 20)],
        };
        assert!(matches!(
            bad_val.encode(),
            Err(Error::MacroRange {
                field: "macVal",
                ..
            })
        ));
        let bad_delay = Macro {
            rpt_type: 0,
            rpt_times: 1,
            events: vec![MacroEvent::key(2000, 600_001)],
        };
        assert!(matches!(
            bad_delay.encode(),
            Err(Error::MacroRange {
                field: "macDly",
                ..
            })
        ));
        let bad_binding = MacroBinding {
            macro_id: 12,
            ..MacroBinding::default()
        };
        assert!(matches!(
            bad_binding.key_frame(&captured_macro()),
            Err(Error::MacroRange {
                field: "macroID",
                ..
            })
        ));
        let bad_random = MacroBinding {
            random_delay: 4,
            ..MacroBinding::default()
        };
        assert!(matches!(
            bad_random.key_frame(&captured_macro()),
            Err(Error::MacroRange {
                field: "randomDelay",
                ..
            })
        ));
    }

    #[test]
    fn macro_decode_refuses_a_corrupt_block() {
        assert!(matches!(
            Macro::decode(&[0x01, 0x00, 0x00]),
            Err(Error::MacroBlock(_))
        ));
        // Comprimento declarado 6, corpo de 2 bytes.
        assert!(matches!(
            Macro::decode(&[0x01, 0x00, 0x06, 0x00, 0x04, 0x94]),
            Err(Error::MacroBlock(_))
        ));
        // Código de ação fora da faixa (code 3 → 1999).
        assert!(matches!(
            Macro::decode(&[0x01, 0x00, 0x02, 0x00, 0x03, 0x14]),
            Err(Error::MacroBlock(_))
        ));
        // Atraso longo sem o marcador ff.
        assert!(matches!(
            Macro::decode(&[0x01, 0x00, 0x06, 0x00, 0x04, 0x00, 0x01, 0x02, 0x03]),
            Err(Error::MacroBlock(_))
        ));
    }

    #[test]
    fn get_macro_reads_pages_until_the_declared_length() {
        let mac = captured_macro();
        let block = mac.encode().unwrap();
        let mut transport = Recorder::default();
        transport
            .replies
            .push(reply(&macro_page_request(0, 0).unwrap(), &block));
        let mut device = Device::new(transport);
        let read = device.get_macro(0).unwrap();
        assert_eq!(read.events, mac.events);
        assert_eq!(read.rpt_times, mac.rpt_times);
        let transport = device.into_transport();
        assert_eq!(hex(&transport.sent[0][..8]), "00 00 88 00 00 00 00 20");
    }

    #[test]
    fn macro_page_request_adds_the_offset_to_the_macro_id() {
        assert_eq!(
            hex(&macro_page_request(2, 0).unwrap().as_bytes()[..7]),
            "00 00 88 00 00 02 00"
        );
        assert_eq!(
            hex(&macro_page_request(2, 32).unwrap().as_bytes()[..7]),
            "00 00 88 00 00 22 00"
        );
        assert!(matches!(
            macro_page_request(12, 0),
            Err(Error::MacroRange {
                field: "macroID",
                ..
            })
        ));
    }
}
