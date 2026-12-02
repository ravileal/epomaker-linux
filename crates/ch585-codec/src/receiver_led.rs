//! LED do receptor 2.4 GHz: `SET_RECEIVER_LED` (0x19) e `GET_RECEIVER_LED`
//! (0x99).
//!
//! O caminho do **mouse** não tem protocolo de LED nesta família — o gerente
//! CH585 devolve `null` em `getLEDProtocol()` (`re/vendor/bundle.pretty.js:76046`)
//! —, mas o **receptor** tem, e o bundle o implementa por inteiro na classe do
//! receptor EM5 PRO (`re/vendor/bundle.pretty.js:76309`):
//!
//! * `getLighting()` → `Fk(153)` e `Ik(...)` — leitura e decodificação
//!   (`:73667-73676`, `:76354-76358`).
//! * `setLighting(e)` → `Lk(e)` — montagem do frame de escrita (`:73680-73685`).
//! * O construtor do frame é o mesmo `Fk(op, cabeçalho, corpo)`
//!   (`:73658-73665`) que preenche 64 bytes, põe `[0] = op`, `[7] = 255 - soma(0..7)`
//!   e o corpo a partir de 8 — exatamente o [`crate::frame::Frame`] desta crate.
//!
//! | índice | campo | faixa no vendor |
//! |---|---|---|
//! | 8 | `enabled` invertido (`0` = ligado, `1` = desligado) | `0`/`1` |
//! | 9 | modo | `0..=5` |
//! | 10 | velocidade | `0..=4` |
//! | 11 | brilho | `0..=4` |
//! | 12 | `option` | `0..=255` |
//! | 13..=15 | R, G, B | `0..=255` |
//!
//! O `RESET_RECEIVER_LED` (0x1A) continua sem leiaute: nenhum caminho do bundle
//! monta esse frame — ver [`crate::unsupported`].

use crate::error::Error;
use crate::frame::{Frame, Report, CHECKSUM_INDEX, REPORT_LEN};
use crate::opcodes::Opcode;

/// Primeiro índice do corpo no **pedido** de escrita (o corpo começa em 8).
pub const FIELD_ENABLED: usize = 8;
/// Índice do modo no pedido de escrita.
pub const FIELD_MODE: usize = 9;
/// Índice da velocidade no pedido de escrita.
pub const FIELD_SPEED: usize = 10;
/// Índice do brilho no pedido de escrita.
pub const FIELD_BRIGHTNESS: usize = 11;
/// Índice de `option` no pedido de escrita.
pub const FIELD_OPTION: usize = 12;
/// Primeiro índice do RGB no pedido de escrita.
pub const FIELD_RGB: usize = 13;

// A **resposta** é assimétrica: o vendor lê os campos a partir do índice 1
// (`Ik`: `e[1]`…`e[8]`; `getMouseLightParam`: `t[1]`…`t[8]`), não do 8 como no
// pedido. Reproduzir a assimetria é fidelidade, não descuido.
/// Índice de `enabled` na resposta.
pub const REPLY_ENABLED: usize = 1;
/// Índice do modo na resposta.
pub const REPLY_MODE: usize = 2;
/// Índice da velocidade na resposta.
pub const REPLY_SPEED: usize = 3;
/// Índice do brilho na resposta.
pub const REPLY_BRIGHTNESS: usize = 4;
/// Índice de `option` na resposta.
pub const REPLY_OPTION: usize = 5;
/// Primeiro índice do RGB na resposta.
pub const REPLY_RGB: usize = 6;

/// Maior modo aceito pelo vendor (`e[2] > 5` recusa — `:73670`).
pub const MODE_MAX: u8 = 5;
/// Maior velocidade aceita (`e[3] > 4` recusa).
pub const SPEED_MAX: u8 = 4;
/// Maior brilho aceito (`e[4] > 4` recusa).
pub const BRIGHTNESS_MAX: u8 = 4;

/// Estado do LED do receptor, como `Ik`/`Lk` o tratam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReceiverLed {
    /// `true` quando o vendor manda `0` no byte 8 (`enabled: e[1] === 0`).
    pub enabled: bool,
    /// Modo de efeito, 0..=5.
    pub mode: u8,
    /// Velocidade, 0..=4.
    pub speed: u8,
    /// Brilho, 0..=4.
    pub brightness: u8,
    /// Byte `option` (o vendor não restringe além de `u8`).
    pub option: u8,
    /// Cor R, G, B.
    pub rgb: [u8; 3],
}

impl ReceiverLed {
    /// Frame `SET_RECEIVER_LED` (`Lk`): corpo `[!enabled, mode, speed, bright,
    /// option, r, g, b]` a partir do índice 8.
    pub fn encode(&self) -> Result<Frame, Error> {
        check("mode", self.mode, MODE_MAX)?;
        check("speed", self.speed, SPEED_MAX)?;
        check("brightness", self.brightness, BRIGHTNESS_MAX)?;
        let body = [
            if self.enabled { 0 } else { 1 },
            self.mode,
            self.speed,
            self.brightness,
            self.option,
            self.rgb[0],
            self.rgb[1],
            self.rgb[2],
        ];
        Frame::with_body(Opcode::SetReceiverLed, &[], &body)
    }

    /// Interpreta a resposta de `GET_RECEIVER_LED` (`Ik`).
    ///
    /// Recusa o eco do próprio pedido, como o vendor faz (`:73668`), e as
    /// faixas que ele checa (`:73669`).
    pub fn decode(report: &Report) -> Result<ReceiverLed, Error> {
        if *report == get_request().into_report() {
            return Err(Error::BadStatusFrame("eco do pedido de LED do receptor"));
        }
        if report[0] != Opcode::GetReceiverLed.wire() {
            return Err(Error::UnexpectedOpcode {
                expected: Opcode::GetReceiverLed.wire(),
                found: report[0],
            });
        }
        if report[REPLY_ENABLED] > 1 {
            return Err(Error::ReceiverLedOutOfRange {
                field: "enabled",
                value: report[REPLY_ENABLED],
                min: 0,
                max: 1,
            });
        }
        check("mode", report[REPLY_MODE], MODE_MAX)?;
        check("speed", report[REPLY_SPEED], SPEED_MAX)?;
        check("brightness", report[REPLY_BRIGHTNESS], BRIGHTNESS_MAX)?;
        Ok(ReceiverLed {
            enabled: report[REPLY_ENABLED] == 0,
            mode: report[REPLY_MODE],
            speed: report[REPLY_SPEED],
            brightness: report[REPLY_BRIGHTNESS],
            option: report[REPLY_OPTION],
            rgb: [
                report[REPLY_RGB],
                report[REPLY_RGB + 1],
                report[REPLY_RGB + 2],
            ],
        })
    }
}

fn check(field: &'static str, value: u8, max: u8) -> Result<(), Error> {
    if value > max {
        return Err(Error::ReceiverLedOutOfRange {
            field,
            value,
            min: 0,
            max,
        });
    }
    Ok(())
}

/// Pedido de leitura do LED do receptor (`Fk(153)`): só opcode e checksum.
pub fn get_request() -> Frame {
    let mut bytes = [0u8; REPORT_LEN];
    bytes[0] = Opcode::GetReceiverLed.wire();
    bytes[CHECKSUM_INDEX] = crate::frame::checksum(&bytes);
    Frame::from_report(bytes)
}

/// `RESET_RECEIVER_LED` (0x1A), exatamente como o dongle CH585 do app v4 o
/// manda: `sendMsg(new Uint8Array([26]), Bit7)`
/// (`re/vendor/app_v4/resources/app/dist/js/80abe9f8.js`, membro
/// `FEA_CMD_SET_RESERT=26`; o codificador `___encodeCmd` só preenche até nove
/// bytes e **não** calcula soma — `index.e985458e.js`).
///
/// É o único comando desta família cujo byte 7 fica **zerado**: todos os
/// outros carregam `255 - soma(0..7)`. Reproduzir o zero é fidelidade ao
/// vendor, não um checksum esquecido; [`crate::frame::verify`] recusaria este
/// frame de propósito.
pub fn reset_request() -> Frame {
    let mut bytes = [0u8; REPORT_LEN];
    bytes[0] = Opcode::ResetReceiverLed.wire();
    Frame::from_report(bytes)
}

/// O segundo leiaute do mesmo par 0x19/0x99, o do dongle CH585 do app v4.
///
/// `setMouseLightParam` (`80abe9f8.js`) grava `[8]=!open`, `[9]=modo`,
/// `[10]=4 - speed`, `[11]=brilho`, `[12]=(option << 4) | efeito` (`7` normal,
/// `8` dazzle), `[13..15]=RGB`; `getMouseLightParam` desfaz exatamente isso.
/// O hub usa o mesmo opcode com `[10]=speed` e `[12]=option` crus
/// ([`ReceiverLed`]). São dois firmwares, dois leiautes — o chamador escolhe o
/// que o dongle dele fala.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DongleReceiverLed {
    /// `true` quando o vendor manda `0` no byte 8.
    pub open: bool,
    /// Modo 0..=5 (`LightOff`..`LightSnake`).
    pub mode: u8,
    /// Velocidade 0..=4, gravada **invertida** (`4 - speed`).
    pub speed: u8,
    /// Brilho 0..=4.
    pub brightness: u8,
    /// Metade alta do byte 12: `option` do efeito (0..=15, `option << 4`).
    pub option: u8,
    /// Metade baixa do byte 12: `7` normal, `8` dazzle.
    pub effect: u8,
    /// Cor R, G, B.
    pub rgb: [u8; 3],
}

/// `MAXSPEED` do dongle CH585 (`80abe9f8.js`).
pub const DONGLE_MAX_SPEED: u8 = 4;
/// Efeito "normal" no byte 12 (`this.NORMAL = 7`).
pub const DONGLE_NORMAL: u8 = 7;
/// Efeito "dazzle" no byte 12 (`this.DAZZLE = 8`).
pub const DONGLE_DAZZLE: u8 = 8;

impl DongleReceiverLed {
    /// Frame `SET_RECEIVER_LED` no leiaute do app v4.
    pub fn encode(&self) -> Result<Frame, Error> {
        check("mode", self.mode, MODE_MAX)?;
        check("speed", self.speed, DONGLE_MAX_SPEED)?;
        check("brightness", self.brightness, BRIGHTNESS_MAX)?;
        check("option", self.option, 15)?;
        if self.effect != DONGLE_NORMAL && self.effect != DONGLE_DAZZLE {
            return Err(Error::ReceiverLedOutOfRange {
                field: "effect",
                value: self.effect,
                min: DONGLE_NORMAL,
                max: DONGLE_DAZZLE,
            });
        }
        let body = [
            if self.open { 0 } else { 1 },
            self.mode,
            DONGLE_MAX_SPEED - self.speed,
            self.brightness,
            (self.option << 4) | self.effect,
            self.rgb[0],
            self.rgb[1],
            self.rgb[2],
        ];
        Frame::with_body(Opcode::SetReceiverLed, &[], &body)
    }

    /// Interpreta a resposta de `getMouseLightParam` (`0x99`).
    pub fn decode(report: &Report) -> Result<DongleReceiverLed, Error> {
        if *report == get_request().into_report() {
            return Err(Error::BadStatusFrame("eco do pedido de LED do receptor"));
        }
        if report[0] != Opcode::GetReceiverLed.wire() {
            return Err(Error::UnexpectedOpcode {
                expected: Opcode::GetReceiverLed.wire(),
                found: report[0],
            });
        }
        if report[REPLY_ENABLED] > 1 {
            return Err(Error::ReceiverLedOutOfRange {
                field: "open",
                value: report[REPLY_ENABLED],
                min: 0,
                max: 1,
            });
        }
        check("mode", report[REPLY_MODE], MODE_MAX)?;
        let packed = report[REPLY_OPTION];
        let effect = packed & 0x0f;
        if effect != DONGLE_NORMAL && effect != DONGLE_DAZZLE {
            return Err(Error::ReceiverLedOutOfRange {
                field: "effect",
                value: effect,
                min: DONGLE_NORMAL,
                max: DONGLE_DAZZLE,
            });
        }
        Ok(DongleReceiverLed {
            open: report[REPLY_ENABLED] == 0,
            mode: report[REPLY_MODE],
            speed: DONGLE_MAX_SPEED.saturating_sub(report[REPLY_SPEED]),
            brightness: report[REPLY_BRIGHTNESS],
            option: packed >> 4,
            effect,
            rgb: [
                report[REPLY_RGB],
                report[REPLY_RGB + 1],
                report[REPLY_RGB + 2],
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::hex;

    /// O frame que `Fk(25, [], [0, 3, 2, 4, 7, 255, 128, 0])` monta.
    #[test]
    fn set_frame_matches_the_vendor_builder() {
        let led = ReceiverLed {
            enabled: true,
            mode: 3,
            speed: 2,
            brightness: 4,
            option: 7,
            rgb: [0xFF, 0x80, 0x00],
        };
        let report = led.encode().unwrap().into_report();
        assert_eq!(
            hex(&report[..16]),
            "19 00 00 00 00 00 00 e6 00 03 02 04 07 ff 80 00"
        );
        assert!(report[16..].iter().all(|b| *b == 0));
    }

    #[test]
    fn get_request_is_opcode_and_checksum_only() {
        let report = get_request().into_report();
        assert_eq!(report[0], 0x99);
        assert_eq!(report[CHECKSUM_INDEX], 0x66);
        assert!(report[1..CHECKSUM_INDEX].iter().all(|b| *b == 0));
        assert!(report[8..].iter().all(|b| *b == 0));
    }

    #[test]
    fn response_decodes_like_the_vendor() {
        let mut report = [0u8; REPORT_LEN];
        report[..9].copy_from_slice(&[0x99, 0, 3, 2, 4, 7, 0xFF, 0x80, 0x00]);
        let led = ReceiverLed::decode(&report).unwrap();
        assert_eq!(
            led,
            ReceiverLed {
                enabled: true,
                mode: 3,
                speed: 2,
                brightness: 4,
                option: 7,
                rgb: [0xFF, 0x80, 0x00],
            }
        );
    }

    #[test]
    fn disabled_flag_is_inverted_on_the_wire() {
        let led = ReceiverLed {
            enabled: false,
            ..ReceiverLed::default()
        };
        assert_eq!(led.encode().unwrap().report()[FIELD_ENABLED], 1);
    }

    #[test]
    fn out_of_range_fields_are_refused() {
        for led in [
            ReceiverLed {
                mode: 6,
                ..ReceiverLed::default()
            },
            ReceiverLed {
                speed: 5,
                ..ReceiverLed::default()
            },
            ReceiverLed {
                brightness: 5,
                ..ReceiverLed::default()
            },
        ] {
            assert!(matches!(
                led.encode(),
                Err(Error::ReceiverLedOutOfRange { .. })
            ));
        }
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x99;
        report[REPLY_ENABLED] = 2;
        assert!(matches!(
            ReceiverLed::decode(&report),
            Err(Error::ReceiverLedOutOfRange {
                field: "enabled",
                ..
            })
        ));
    }

    #[test]
    fn echo_of_the_request_is_refused() {
        let echo = get_request().into_report();
        assert!(matches!(
            ReceiverLed::decode(&echo),
            Err(Error::BadStatusFrame(_))
        ));
        let mut wrong = [0u8; REPORT_LEN];
        wrong[0] = 0x98;
        assert!(matches!(
            ReceiverLed::decode(&wrong),
            Err(Error::UnexpectedOpcode { .. })
        ));
    }

    /// `setMouseLightParam` do app v4 (`80abe9f8.js`).
    #[test]
    fn dongle_layout_inverts_speed_and_packs_option() {
        let led = DongleReceiverLed {
            open: true,
            mode: 2,
            speed: 1,
            brightness: 3,
            option: 5,
            effect: DONGLE_NORMAL,
            rgb: [10, 20, 30],
        };
        let report = led.encode().unwrap().into_report();
        assert_eq!(
            hex(&report[..16]),
            "19 00 00 00 00 00 00 e6 00 02 03 03 57 0a 14 1e"
        );

        let mut back = [0u8; REPORT_LEN];
        back[..9].copy_from_slice(&[0x99, 0, 2, 3, 3, 0x57, 10, 20, 30]);
        assert_eq!(DongleReceiverLed::decode(&back).unwrap(), led);
        assert_eq!(DongleReceiverLed::decode(&back).unwrap().speed, 1);
    }

    #[test]
    fn dongle_layout_refuses_an_unknown_effect() {
        let led = DongleReceiverLed {
            effect: 9,
            ..DongleReceiverLed::default()
        };
        assert!(matches!(
            led.encode(),
            Err(Error::ReceiverLedOutOfRange {
                field: "effect",
                ..
            })
        ));
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x99;
        report[REPLY_OPTION] = 0x05;
        assert!(matches!(
            DongleReceiverLed::decode(&report),
            Err(Error::ReceiverLedOutOfRange {
                field: "effect",
                ..
            })
        ));
    }

    /// O reset é o único frame da família sem checksum: o vendor manda um array
    /// de um byte e o codificador dele não soma nada.
    #[test]
    fn reset_is_a_single_opcode_with_a_zero_checksum() {
        let report = reset_request().into_report();
        assert_eq!(report[0], 0x1A);
        assert!(report[1..].iter().all(|b| *b == 0));
        assert!(
            crate::frame::verify(&report).is_err(),
            "o zero é fiel ao vendor"
        );
    }
}
