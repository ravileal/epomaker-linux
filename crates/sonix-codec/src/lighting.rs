//! LEDPARAM: mode, speed, brightness, colour.
//!
//! Same 20 modes, two layouts.
//!
//! **Family A** — a 16-byte payload that sits at bytes 8–23 of the `AA` frame
//! (`docs/PROTOCOL.md:117-140`):
//!
//! ```text
//! 0 mode | 1 r | 2 g | 3 b | 4 driverSetting=FF | 5-7 secondary RGB
//! 8 colorMode | 9 brightness | 10 speed | 11 direction | 12 effectModeType
//! 13 pad | 14 AA | 15 55
//! ```
//!
//! **Family B** — a 64-byte raw data packet
//! (`docs/MACOS-800A.md:61-67`, `legacy.rs:61-88`):
//!
//! ```text
//! 0 mode | 1-3 r,g,b | 8 rainbow flag | 9 brightness | 10 speed
//! 11 direction | 14 55 | 15 AA
//! ```
//!
//! Off and Static do not exist as bytes on family B: the vendor encodes Off as
//! SingleOn with brightness 0 and Static as Breath with speed 0
//! (`docs/MACOS-800A.md:64-65`).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::frame::{ControlFrame, Trailer, PACKET_LEN};
use crate::profile::Profile;

/// Bytes of the family-A `SET_LED_EFFECT` payload.
///
/// `docs/PROTOCOL.md:140` — "This 16-byte payload sits at bytes 8–23 of the
/// 64-byte outer frame".
pub const WEB_LED_PAYLOAD_LEN: usize = 16;

/// Highest brightness and speed step the firmware accepts.
///
/// `docs/PROTOCOL.md:131-132` and `docs/MACOS-800A.md:63` — both are 0–5.
pub const MAX_BRIGHTNESS: u8 = 5;

/// Highest speed step, identical to [`MAX_BRIGHTNESS`] by protocol.
pub const MAX_SPEED: u8 = 5;

/// `driverSetting` byte the official family-A driver hard-codes.
///
/// `docs/PROTOCOL.md:126` — "hardcoded to 0xFF by the official driver".
pub const WEB_DRIVER_SETTING: u8 = 0xFF;

/// A colour, RGB order as it appears on the wire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// Construct from components.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Off.
    pub const BLACK: Self = Self::new(0, 0, 0);

    /// White.
    pub const WHITE: Self = Self::new(255, 255, 255);

    /// Pitch of the colour components.
    pub const fn as_array(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }
}

/// Direction byte: 0 = left, 1 = down, 2 = up, 3 = right.
///
/// `docs/PROTOCOL.md:133` — "0=L, 1=D, 2=U, 3=R (matches gohv enum)"; family B
/// only documents 0/1 (`ai-docs/hid-protocol.md:347`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    /// Left-to-right.
    #[default]
    Left = 0,
    /// Top-to-bottom.
    Down = 1,
    /// Bottom-to-top.
    Up = 2,
    /// Right-to-left.
    Right = 3,
}

impl Direction {
    /// Decode a raw direction byte.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Left),
            1 => Some(Self::Down),
            2 => Some(Self::Up),
            3 => Some(Self::Right),
            _ => None,
        }
    }
}

/// The 20 lighting modes plus the custom slot.
///
/// `ai-docs/hid-protocol.md:360-385` (names and IDs, `FUN_0042b2f0` +
/// `1033.lan`) and `docs/PROTOCOL.md:122` (0x00–0x13, 20 modes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LedMode {
    /// LED off (0).
    Off = 0,
    /// Static (1).
    Static = 1,
    /// SingleOn (2) — also how family B encodes "off".
    SingleOn = 2,
    /// SingleOff (3).
    SingleOff = 3,
    /// Glittering (4).
    Glittering = 4,
    /// Falling (5).
    Falling = 5,
    /// Colourful (6).
    Colourful = 6,
    /// Breath (7) — also how family B encodes "static".
    Breath = 7,
    /// Spectrum (8).
    Spectrum = 8,
    /// Outward (9).
    Outward = 9,
    /// Scrolling (10).
    Scrolling = 10,
    /// Rolling (11).
    Rolling = 11,
    /// Rotating (12).
    Rotating = 12,
    /// Explode (13).
    Explode = 13,
    /// Launch (14).
    Launch = 14,
    /// Ripples (15).
    Ripples = 15,
    /// Flowing (16).
    Flowing = 16,
    /// Pulsating (17).
    Pulsating = 17,
    /// Tilt (18).
    Tilt = 18,
    /// Shuttle (19).
    Shuttle = 19,
}

impl LedMode {
    /// Decode a mode byte, rejecting anything above 19.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Off),
            1 => Some(Self::Static),
            2 => Some(Self::SingleOn),
            3 => Some(Self::SingleOff),
            4 => Some(Self::Glittering),
            5 => Some(Self::Falling),
            6 => Some(Self::Colourful),
            7 => Some(Self::Breath),
            8 => Some(Self::Spectrum),
            9 => Some(Self::Outward),
            10 => Some(Self::Scrolling),
            11 => Some(Self::Rolling),
            12 => Some(Self::Rotating),
            13 => Some(Self::Explode),
            14 => Some(Self::Launch),
            15 => Some(Self::Ripples),
            16 => Some(Self::Flowing),
            17 => Some(Self::Pulsating),
            18 => Some(Self::Tilt),
            19 => Some(Self::Shuttle),
            _ => None,
        }
    }

    /// Raw mode byte.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// One complete lighting parameter set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedParam {
    /// Effect.
    pub mode: LedMode,
    /// Primary colour.
    pub rgb: Rgb,
    /// Secondary colour, family A only (`docs/PROTOCOL.md:127-129`).
    pub secondary: Rgb,
    /// Family A `colorMode`: 0 = mono, >0 = variant such as rainbow
    /// (`docs/PROTOCOL.md:130`). Family B transmits it as a boolean at byte 8.
    pub color_mode: u8,
    /// 0–5.
    pub brightness: u8,
    /// 0–5.
    pub speed: u8,
    /// Effect direction.
    pub direction: Direction,
    /// Family A `effectModeType`; 0 for single-colour effects.
    pub effect_mode_type: u8,
}

impl Default for LedParam {
    fn default() -> Self {
        Self {
            mode: LedMode::Static,
            rgb: Rgb::WHITE,
            secondary: Rgb::BLACK,
            color_mode: 0,
            brightness: MAX_BRIGHTNESS,
            speed: 0,
            direction: Direction::Left,
            effect_mode_type: 0,
        }
    }
}

/// Result of [`LedParam::encode`]: which buffer the profile needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedEncoding {
    /// Family A: 16-byte `SET_LED_EFFECT` payload, to be placed at frame
    /// bytes 8..24.
    Web([u8; WEB_LED_PAYLOAD_LEN]),
    /// Family B: a ready 64-byte data packet.
    Feature([u8; PACKET_LEN]),
}

impl LedParam {
    /// Validate the steps the firmware range-checks.
    pub fn validate(&self) -> Result<()> {
        if self.brightness > MAX_BRIGHTNESS {
            return Err(Error::OutOfRange {
                field: "brightness",
                value: u32::from(self.brightness),
                max: u32::from(MAX_BRIGHTNESS),
            });
        }
        if self.speed > MAX_SPEED {
            return Err(Error::OutOfRange {
                field: "speed",
                value: u32::from(self.speed),
                max: u32::from(MAX_SPEED),
            });
        }
        Ok(())
    }

    /// Family-B substitution: Off becomes SingleOn/Brightness 0, Static becomes
    /// Breath with speed 0. Everything else passes through with speed clamped
    /// to 5 by [`Self::validate`].
    ///
    /// `legacy.rs:68-74`.
    pub fn normalized_for(&self, profile: Profile) -> Self {
        match profile {
            Profile::WebAa55 => *self,
            Profile::FeatureFf13 => match self.mode {
                LedMode::Off => Self {
                    mode: LedMode::SingleOn,
                    speed: 0,
                    brightness: 0,
                    ..*self
                },
                LedMode::Static => Self {
                    mode: LedMode::Breath,
                    speed: 0,
                    ..*self
                },
                _ => *self,
            },
        }
    }

    /// Encode the 16-byte family-A payload.
    ///
    /// `docs/PROTOCOL.md:119-138`; the trailer is `AA 55` at 14–15, which
    /// `docs/PROTOCOL.md:136` calls out because it is inverted relative to the
    /// rest of the family.
    pub fn encode_web(&self) -> Result<[u8; WEB_LED_PAYLOAD_LEN]> {
        self.validate()?;
        if self.mode == LedMode::Off {
            // "When mode=0 (off), the R/G/B, colorful, brightness, speed and
            // direction fields are NOT populated (left as zero)."
            // ai-docs/hid-protocol.md:353-354.
            let mut out = [0u8; WEB_LED_PAYLOAD_LEN];
            Trailer::web_lighting().write_at(&mut out, 14)?;
            return Ok(out);
        }
        let mut out = [0u8; WEB_LED_PAYLOAD_LEN];
        out[0] = self.mode.as_u8();
        out[1..4].copy_from_slice(&self.rgb.as_array());
        out[4] = WEB_DRIVER_SETTING;
        out[5..8].copy_from_slice(&self.secondary.as_array());
        out[8] = self.color_mode;
        out[9] = self.brightness;
        out[10] = self.speed;
        out[11] = self.direction as u8;
        out[12] = self.effect_mode_type;
        out[13] = 0;
        Trailer::web_lighting().write_at(&mut out, 14)?;
        Ok(out)
    }

    /// Decode a 16-byte family-A payload (round-trip counterpart).
    pub fn decode_web(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < WEB_LED_PAYLOAD_LEN {
            return Err(Error::ShortBuffer {
                needed: WEB_LED_PAYLOAD_LEN,
                got: bytes.len(),
            });
        }
        let mode = LedMode::from_u8(bytes[0]).ok_or(Error::OutOfRange {
            field: "mode",
            value: u32::from(bytes[0]),
            max: 19,
        })?;
        Ok(Self {
            mode,
            rgb: Rgb::new(bytes[1], bytes[2], bytes[3]),
            secondary: Rgb::new(bytes[5], bytes[6], bytes[7]),
            color_mode: bytes[8],
            brightness: bytes[9],
            speed: bytes[10],
            direction: Direction::from_u8(bytes[11]).unwrap_or_default(),
            effect_mode_type: bytes[12],
        })
    }

    /// Encode the 64-byte family-B data packet, applying the Off/Static
    /// substitution first.
    ///
    /// `legacy.rs:61-88`: mode at 0, RGB at 1–3, rainbow flag at 8, brightness
    /// at 9, speed at 10, direction at 11, trailer at 14–15.
    pub fn encode_feature(&self) -> Result<[u8; PACKET_LEN]> {
        self.validate()?;
        let p = self.normalized_for(Profile::FeatureFf13);
        let mut out = ControlFrame::zeroed();
        out.set(0, p.mode.as_u8())?;
        out.set(1, p.rgb.r)?;
        out.set(2, p.rgb.g)?;
        out.set(3, p.rgb.b)?;
        out.set(8, u8::from(p.color_mode != 0))?;
        out.set(9, p.brightness)?;
        out.set(10, p.speed)?;
        out.set(11, p.direction as u8)?;
        Trailer::feature_lighting().write_at(&mut out.0, 14)?;
        Ok(out.into_bytes())
    }

    /// Decode a family-B data packet. The substitution is not reversed: a
    /// packet carrying Breath/0 decodes as Breath, because the device cannot
    /// tell the two apart either.
    pub fn decode_feature(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < PACKET_LEN {
            return Err(Error::ShortBuffer {
                needed: PACKET_LEN,
                got: bytes.len(),
            });
        }
        let mode = LedMode::from_u8(bytes[0]).ok_or(Error::OutOfRange {
            field: "mode",
            value: u32::from(bytes[0]),
            max: 19,
        })?;
        Ok(Self {
            mode,
            rgb: Rgb::new(bytes[1], bytes[2], bytes[3]),
            secondary: Rgb::BLACK,
            color_mode: u8::from(bytes[8] != 0),
            brightness: bytes[9],
            speed: bytes[10],
            direction: Direction::from_u8(bytes[11]).unwrap_or_default(),
            effect_mode_type: 0,
        })
    }

    /// Encode for whichever profile was resolved.
    pub fn encode(&self, profile: Profile) -> Result<LedEncoding> {
        match profile {
            Profile::WebAa55 => Ok(LedEncoding::Web(self.encode_web()?)),
            Profile::FeatureFf13 => Ok(LedEncoding::Feature(self.encode_feature()?)),
        }
    }
}

/// Command byte for `SET_LED_EFFECT` on family A.
///
/// `docs/PROTOCOL.md:109` — "**`SET_LED_EFFECT`** | **35 (`0x23`)**".
pub const WEB_CMD_SET_LED_EFFECT: u8 = 0x23;

/// Command byte for `GET_LED_EFFECT` on family A (the read, which is a
/// different byte from the write — a documented foot-gun).
///
/// `docs/PROTOCOL.md:101` — "**`GET_LED_EFFECT`** | **19 (0x13)**".
pub const WEB_CMD_GET_LED_EFFECT: u8 = 0x13;

/// Family-B lighting preamble command (`04 13`, value 1).
///
/// `docs/MACOS-800A.md:62` — "Lighting uses `18(value=1)`, `13(value=1)`, mode
/// data".
pub const FEATURE_CMD_LIGHTING: u8 = 0x13;

/// Build the family-A frame for a lighting write.
///
/// `docs/PROTOCOL.md:140` — payload sits at bytes 8..24; `contentSize` is 16.
pub fn web_lighting_frame(param: &LedParam) -> Result<crate::frame::WebFrame> {
    let payload = param.encode_web()?;
    crate::frame::WebFrame::new(WEB_CMD_SET_LED_EFFECT, payload.len() as u8, 0, &payload, true)
}

/// Build the family-B preamble packet (`04 13`, value 1).
pub fn feature_lighting_preamble() -> [u8; PACKET_LEN] {
    ControlFrame::new(FEATURE_CMD_LIGHTING, 0, 1).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_payload_matches_the_documented_field_order() {
        let p = LedParam {
            mode: LedMode::Static,
            rgb: Rgb::new(255, 0, 0),
            brightness: 5,
            ..LedParam::default()
        };
        let raw = p.encode_web().unwrap();
        assert_eq!(
            raw,
            [
                0x01, 0xFF, 0x00, 0x00, // mode, R, G, B
                0xFF, 0x00, 0x00, 0x00, // driverSetting, secondary RGB
                0x00, 0x05, 0x00, 0x00, // colorMode, brightness, speed, direction
                0x00, 0x00, // effectModeType, padding
                0xAA, 0x55, // checkCodeL, checkCodeH (high byte first)
            ]
        );
    }

    #[test]
    fn web_off_zeroes_every_parameter_but_keeps_the_trailer() {
        let p = LedParam {
            mode: LedMode::Off,
            brightness: 5,
            speed: 5,
            ..LedParam::default()
        };
        let raw = p.encode_web().unwrap();
        assert_eq!(&raw[..14], &[0u8; 14][..]);
        assert_eq!(&raw[14..], &[0xAA, 0x55]);
    }

    #[test]
    fn web_frame_places_the_payload_at_byte_eight() {
        let p = LedParam {
            mode: LedMode::Breath,
            rgb: Rgb::new(1, 2, 3),
            brightness: 3,
            speed: 4,
            direction: Direction::Down,
            ..LedParam::default()
        };
        let frame = web_lighting_frame(&p).unwrap();
        let b = frame.as_bytes();
        assert_eq!(b[0], 0xAA);
        assert_eq!(b[1], 0x23);
        assert_eq!(b[2], 16);
        assert_eq!(&b[8..16], &[0x07, 1, 2, 3, 0xFF, 0, 0, 0]);
        assert_eq!(&b[16..18], &[0x00, 0x03]);
        assert_eq!(&b[22..24], &[0xAA, 0x55]);
        assert_eq!(b[24], 0);
    }

    #[test]
    fn feature_static_becomes_breath_at_speed_zero() {
        let p = LedParam {
            mode: LedMode::Static,
            rgb: Rgb::new(0, 255, 0),
            brightness: 5,
            speed: 4,
            ..LedParam::default()
        };
        let raw = p.encode_feature().unwrap();
        assert_eq!(raw[0], 7, "Static is Breath on this firmware");
        assert_eq!(&raw[1..4], &[0, 255, 0]);
        assert_eq!(raw[9], 5);
        assert_eq!(raw[10], 0, "speed forced to zero for the static stand-in");
        assert_eq!(&raw[14..16], &[0x55, 0xAA]);
    }

    #[test]
    fn feature_off_becomes_single_on_with_brightness_zero() {
        let p = LedParam {
            mode: LedMode::Off,
            brightness: 5,
            ..LedParam::default()
        };
        let raw = p.encode_feature().unwrap();
        assert_eq!(raw[0], 2);
        assert_eq!(raw[9], 0);
    }

    #[test]
    fn feature_rainbow_flag_is_boolean_not_multistate() {
        let p = LedParam {
            mode: LedMode::Spectrum,
            color_mode: 7,
            ..LedParam::default()
        };
        assert_eq!(p.encode_feature().unwrap()[8], 1);
        assert_eq!(p.encode_web().unwrap()[8], 7);
    }

    #[test]
    fn web_payload_round_trips() {
        let p = LedParam {
            mode: LedMode::Rolling,
            rgb: Rgb::new(12, 34, 56),
            secondary: Rgb::new(78, 90, 123),
            color_mode: 2,
            brightness: 4,
            speed: 3,
            direction: Direction::Right,
            effect_mode_type: 9,
        };
        let raw = p.encode_web().unwrap();
        assert_eq!(LedParam::decode_web(&raw).unwrap(), p);
    }

    #[test]
    fn feature_packet_round_trips_after_normalisation() {
        let p = LedParam {
            mode: LedMode::Falling,
            rgb: Rgb::new(200, 100, 50),
            color_mode: 1,
            brightness: 2,
            speed: 1,
            direction: Direction::Down,
            ..LedParam::default()
        };
        let raw = p.encode_feature().unwrap();
        assert_eq!(LedParam::decode_feature(&raw).unwrap(), p);
    }

    #[test]
    fn out_of_range_steps_are_refused_before_sending() {
        let p = LedParam {
            brightness: 6,
            ..LedParam::default()
        };
        assert_eq!(
            p.encode_feature(),
            Err(Error::OutOfRange {
                field: "brightness",
                value: 6,
                max: 5
            })
        );
        let q = LedParam {
            speed: 9,
            ..LedParam::default()
        };
        assert!(q.encode_web().is_err());
    }

    #[test]
    fn decode_rejects_unknown_modes_and_short_buffers() {
        let mut raw = [0u8; WEB_LED_PAYLOAD_LEN];
        raw[0] = 20;
        assert!(matches!(
            LedParam::decode_web(&raw),
            Err(Error::OutOfRange { field: "mode", value: 20, max: 19 })
        ));
        assert!(matches!(
            LedParam::decode_web(&[0u8; 4]),
            Err(Error::ShortBuffer { .. })
        ));
    }

    #[test]
    fn encode_dispatches_on_profile() {
        let p = LedParam::default();
        assert!(matches!(
            p.encode(Profile::WebAa55).unwrap(),
            LedEncoding::Web(_)
        ));
        assert!(matches!(
            p.encode(Profile::FeatureFf13).unwrap(),
            LedEncoding::Feature(_)
        ));
    }

    #[test]
    fn preamble_is_04_13_with_value_one() {
        let p = feature_lighting_preamble();
        assert_eq!(&p[..3], &[0x04, 0x13, 0x00]);
        assert_eq!(&p[8..10], &[1, 0]);
    }
}
