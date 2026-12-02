//! O device simulado do canal cru: teclado ROYUAN e mouse CH585 em memória.
//!
//! É o dublê de teste do [`crate::wire::Wire`]. Ele não tenta ser o
//! `SimulatedKeyboard` do `epomaker-ops` (que serve o keymap/iluminação):
//! interpreta exatamente os frames de perfil, settings, Fn, macro e mouse, e
//! mantém o estado entre requisições, para que um `apply` possa ser lido de
//! volta.
//!
//! Os valores iniciais são **não zero** de propósito. `GET_PROFILE` de perfil
//! 0 devolve, byte a byte, o próprio pedido (é a ambiguidade da hidraw
//! documentada na CLI); semear perfil 1 evita que o simulado confunda uma
//! leitura real com um eco.

use royuan_codec::keymap::KeySlot;
use royuan_codec::macro_edit::{Macro, MacroBlock};
use royuan_codec::opcodes::Family;
use royuan_codec::read::SleepTime;

use crate::rpc::RpcError;
use crate::wire::{Report, Wire};

/// Um device simulado: teclado ou mouse.
pub enum SimWire {
    Keyboard(SimKeyboard),
    Mouse(SimMouse),
}

impl SimWire {
    pub fn keyboard(family: Family) -> Self {
        SimWire::Keyboard(SimKeyboard::new(family))
    }

    pub fn mouse() -> Self {
        SimWire::Mouse(SimMouse::new())
    }

    pub fn is_mouse(&self) -> bool {
        matches!(self, SimWire::Mouse(_))
    }
}

impl Wire for SimWire {
    fn exchange(&mut self, request: &Report, _settle_ms: u64) -> Result<Report, RpcError> {
        match self {
            SimWire::Keyboard(state) => state.exchange(request),
            SimWire::Mouse(state) => state.exchange(request),
        }
    }

    fn send(
        &mut self,
        frame: &Report,
        gap_before_ms: u64,
        gap_after_ms: u64,
    ) -> Result<(), RpcError> {
        crate::wire::sleep_ms(gap_before_ms);
        let result = match self {
            SimWire::Keyboard(state) => state.send(frame),
            SimWire::Mouse(state) => state.send(frame),
        };
        crate::wire::sleep_ms(gap_after_ms);
        result
    }
}

fn reply(op: u8, fields: &[u8]) -> Report {
    let mut frame = [0u8; 64];
    frame[0] = op;
    let count = fields.len().min(63);
    frame[1..1 + count].copy_from_slice(&fields[..count]);
    frame[7] = epomaker_hid::checksum_bit7(&frame);
    frame
}

fn reply_with_body(op: u8, header: &[u8], body: &[u8]) -> Report {
    let mut frame = [0u8; 64];
    frame[0] = op;
    let count = header.len().min(7);
    frame[1..1 + count].copy_from_slice(&header[..count]);
    let body_len = body.len().min(56);
    frame[8..8 + body_len].copy_from_slice(&body[..body_len]);
    frame[7] = epomaker_hid::checksum_bit7(&frame);
    frame
}

// ===================================================================== teclado

pub struct SimKeyboard {
    family: Family,
    profile: u8,
    debounce: u8,
    sleep: SleepTime,
    autoos: bool,
    /// `[os, fn, anti, rt/25, wasd]` como o bloco do vendor.
    kboption: [u8; 5],
    fn_pages: [[u8; 64]; 8],
    macros: Vec<[u8; 256]>,
}

impl SimKeyboard {
    pub fn new(family: Family) -> Self {
        let mut state = Self {
            family,
            profile: 1,
            debounce: 5,
            sleep: SleepTime::vendor_default(),
            autoos: true,
            kboption: [0, 3, 0, 4, 0],
            fn_pages: [[0u8; 64]; 8],
            macros: vec![[0u8; 256]; 50],
        };
        state.seed_fn_layer();
        state.seed_macro();
        state
    }

    fn seed_fn_layer(&mut self) {
        // Dois slots ligados, em páginas diferentes; o resto é transparente.
        let a = KeySlot::Hid { usage: 0x04 }.encode();
        self.fn_pages[0][16..20].copy_from_slice(&a);
        let consumer = KeySlot::Consumer { usage: 0x00E9 }.encode();
        self.fn_pages[1][0..4].copy_from_slice(&consumer);
    }

    fn seed_macro(&mut self) {
        let text = r#"macro(3) name="Demo" repeat=1: press(A) delay(50) release(A)"#;
        if let Ok((index, mac)) = Macro::parse_text(text) {
            if index < self.macros.len() {
                let mut block = MacroBlock::new();
                if block.replace(index, mac).is_ok() {
                    if let Ok(bytes) = block.slot_bytes(index) {
                        self.macros[index] = bytes;
                    }
                }
            }
        }
    }

    fn exchange(&mut self, request: &Report) -> Result<Report, RpcError> {
        let op = request[0];
        match op {
            op if op == self.family.profile_get() => Ok(reply(op, &[self.profile])),
            op if op == self.family.debounce_get() => Ok(reply(op, &[self.debounce])),
            op if op == self.family.sleep_get() => {
                let mut frame = [0u8; 64];
                frame[0] = op;
                frame[8..10].copy_from_slice(&self.sleep.time_bt.to_le_bytes());
                frame[10..12].copy_from_slice(&self.sleep.time_24.to_le_bytes());
                frame[12..14].copy_from_slice(&self.sleep.deep_bt.to_le_bytes());
                frame[14..16].copy_from_slice(&self.sleep.deep_24.to_le_bytes());
                frame[7] = epomaker_hid::checksum_bit7(&frame);
                Ok(frame)
            }
            op if op == self.family.auto_os_get() => Ok(reply(op, &[u8::from(self.autoos)])),
            op if op == self.family.options_get() => Ok(reply(op, &self.kboption)),
            0x90 => {
                let page = request[4] as usize;
                Ok(*self
                    .fn_pages
                    .get(page)
                    .ok_or_else(|| RpcError::invalid_params("página Fn fora de 0..7"))?)
            }
            0x8B => {
                let slot = request[1] as usize;
                let page = request[2] as usize;
                let bytes = self
                    .macros
                    .get(slot)
                    .ok_or_else(|| RpcError::invalid_params("slot de macro fora de 0..49"))?;
                let mut frame = [0u8; 64];
                let start = page * 64;
                if start + 64 <= bytes.len() {
                    frame.copy_from_slice(&bytes[start..start + 64]);
                }
                Ok(frame)
            }
            other => Err(RpcError::device(format!(
                "simulador: leitura 0x{other:02x} não implementada"
            ))),
        }
    }

    fn send(&mut self, frame: &Report) -> Result<(), RpcError> {
        let op = frame[0];
        match op {
            op if op == self.family.profile_set() => self.profile = frame[1].min(7),
            op if op == self.family.debounce_set() => self.debounce = frame[1].max(1),
            0x11 => {
                let word = |at: usize| u16::from_le_bytes([frame[at], frame[at + 1]]);
                self.sleep = SleepTime {
                    time_bt: word(8),
                    time_24: word(10),
                    deep_bt: word(12),
                    deep_24: word(14),
                };
            }
            0x17 => self.autoos = frame[1] == 1,
            0x09 => self.kboption.copy_from_slice(&frame[1..6]),
            op if op == self.family.macro_set() => {
                let slot = frame[1] as usize;
                let bytes = self
                    .macros
                    .get_mut(slot)
                    .ok_or_else(|| RpcError::invalid_params("slot de macro fora de 0..49"))?;
                let (page, len) = match self.family {
                    Family::Gen2 => (frame[2] as usize, (frame[3] as usize).min(56)),
                    Family::Yc500 => (frame[4] as usize, 56),
                };
                let start = page * 56;
                if start + len > bytes.len() {
                    return Err(RpcError::invalid_params("página de macro fora do slot"));
                }
                bytes[start..start + len].copy_from_slice(&frame[8..8 + len]);
            }
            other => {
                return Err(RpcError::device(format!(
                    "simulador: escrita 0x{other:02x} não implementada"
                )))
            }
        }
        Ok(())
    }
}

// ======================================================================= mouse

pub struct SimMouse {
    profile: u8,
    dpi_profiles: [ch585_codec::DpiBlock; 8],
    polling: ch585_codec::PollingRate,
    key_response: ch585_codec::KeyResponse,
    motion_sync: bool,
    angle_tune: i8,
    always_fire: u8,
    lift_cutoff: u8,
    debounce: u8,
    wheel_release: u8,
    line_correction: bool,
    ripple: bool,
    kill_mode: bool,
    receiver_led: ch585_codec::ReceiverLed,
}

impl Default for SimMouse {
    fn default() -> Self {
        Self::new()
    }
}

impl SimMouse {
    pub fn new() -> Self {
        let mut dpi = ch585_codec::DpiBlock::new();
        dpi.count = 3;
        dpi.current = 0;
        for (index, value) in [800u16, 1600, 3200].iter().enumerate() {
            dpi.slots[index] = ch585_codec::dpi::DpiSlot::symmetric(*value, [index as u8, 0, 0]);
        }
        Self {
            profile: 1,
            dpi_profiles: [dpi; 8],
            polling: ch585_codec::PollingRate::Hz1000,
            key_response: ch585_codec::KeyResponse::Extreme,
            motion_sync: true,
            angle_tune: -5,
            always_fire: 60,
            lift_cutoff: 1,
            debounce: 4,
            wheel_release: 120,
            line_correction: true,
            ripple: true,
            kill_mode: true,
            receiver_led: ch585_codec::ReceiverLed {
                enabled: true,
                mode: 1,
                speed: 2,
                brightness: 3,
                option: 0,
                rgb: [0xff, 0x80, 0x00],
            },
        }
    }

    fn exchange(&mut self, request: &Report) -> Result<Report, RpcError> {
        let op = request[0];
        match op {
            // GET_PROFILE
            0x82 => Ok(reply(op, &[self.profile])),
            // GET_SENSOR_DPI
            0x90 => {
                let profile = (request[1] as usize).min(7);
                let block = self.dpi_profiles[profile];
                Ok(reply_with_body(
                    op,
                    &[request[1], block.current, block.count],
                    &block.body(),
                ))
            }
            // GET_POLLING_RATE
            0x88 => Ok(reply(op, &[self.polling.code()])),
            // GET_KEY_RESPONSE
            0x8C => Ok(reply(op, &[self.key_response.byte()])),
            // GET_MOTION_SYNC
            0x94 => Ok(reply(op, &[u8::from(self.motion_sync)])),
            // GET_ANGLE_TUNE
            0x98 => Ok(reply(op, &[self.angle_tune as u8])),
            // GET_DOWNCOUNT (always fire)
            0x8B => Ok(reply(op, &[self.always_fire])),
            // GET_LIFT_CUTOFF
            0x91 => Ok(reply(op, &[self.lift_cutoff])),
            // GET_DEBOUNCE
            0x84 => Ok(reply(op, &[self.debounce])),
            // GET_WHEEL_RELEASE_TIME
            0x85 => Ok(reply(op, &[self.wheel_release])),
            // GET_LINE_CORRECTION
            0x92 => Ok(reply(op, &[u8::from(self.line_correction)])),
            // GET_RIPPLE_CONTROL
            0x93 => Ok(reply(op, &[u8::from(self.ripple)])),
            // GET_FPS_20000 (kill mode)
            0x95 => Ok(reply(op, &[u8::from(self.kill_mode)])),
            // GET_RECEIVER_LED
            0x99 => {
                let led = self.receiver_led;
                // O byte 7 desta resposta é o verde, não um checksum: o
                // leiaute de `Ik` é `[op, !enabled, mode, speed, bright,
                // option, r, g, b]`.
                let mut frame = [0u8; 64];
                frame[0] = op;
                frame[1] = u8::from(!led.enabled);
                frame[2] = led.mode;
                frame[3] = led.speed;
                frame[4] = led.brightness;
                frame[5] = led.option;
                frame[6..9].copy_from_slice(&led.rgb);
                Ok(frame)
            }
            other => Err(RpcError::device(format!(
                "simulador de mouse: leitura 0x{other:02x} não implementada"
            ))),
        }
    }

    fn send(&mut self, frame: &Report) -> Result<(), RpcError> {
        match frame[0] {
            0x02 => self.profile = frame[1].min(7),
            0x10 => {
                let profile = (frame[1] as usize).min(7);
                let mut block = ch585_codec::DpiBlock::from_body(&frame[8..])
                    .map_err(|error| RpcError::device(error.to_string()))?;
                block.current = frame[2];
                block.count = frame[3];
                self.dpi_profiles[profile] = block;
            }
            0x08 => {
                self.polling = ch585_codec::PollingRate::from_code(frame[1])
                    .ok_or_else(|| RpcError::invalid_params("código de polling inválido"))?;
            }
            0x0C => self.key_response = ch585_codec::KeyResponse::from_byte(frame[1]),
            0x14 => self.motion_sync = frame[1] != 0,
            0x18 => self.angle_tune = frame[1] as i8,
            0x0B => self.always_fire = frame[1].max(1),
            0x11 => self.lift_cutoff = frame[1],
            0x04 => self.debounce = frame[1].max(1),
            0x05 => self.wheel_release = frame[1].max(1),
            0x12 => self.line_correction = frame[1] != 0,
            0x13 => self.ripple = frame[1] != 0,
            0x15 => self.kill_mode = frame[1] != 0,
            0x19 => {
                self.receiver_led = ch585_codec::ReceiverLed {
                    enabled: frame[8] == 0,
                    mode: frame[9],
                    speed: frame[10],
                    brightness: frame[11],
                    option: frame[12],
                    rgb: [frame[13], frame[14], frame[15]],
                };
            }
            other => {
                return Err(RpcError::device(format!(
                    "simulador de mouse: escrita 0x{other:02x} não implementada"
                )))
            }
        }
        Ok(())
    }
}
