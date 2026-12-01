//! `SET_LEDPARAM` / `GET_LEDPARAM` — the backlight packet.
//!
//! ```text
//! [op, mode, speed, brightness, (option<<4)|flags, R, G, B, ck8]
//! ```
//!
//! Three quirks live here and nowhere else:
//!
//! * **Speed is inverted.** The host scale is 0..4. yc500 transmits 1..5
//!   (`5 - host`), gen2 transmits 0..4 (`4 - host`), so host 4 is the fastest
//!   wire value in gen2 and host 0 the slowest in yc500.
//! * **White is not white.** `0xFFFFFF` is sent as `0xFAFAFA` and mapped back on
//!   read.
//! * **The flags nibble is per board.** 7 is a fixed colour and 8 is rainbow on
//!   most boards; a minority swap them, so [`LedFlags::Other`] carries a raw
//!   code and the inversion is *not* modelled by family.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{checksum_bit8, frame_with, Report};
use crate::opcodes::Family;

/// The value `0xFFFFFF` is replaced with on the wire.
pub const WHITE_WIRE: u32 = 0x00FA_FAFA;

/// A 24-bit colour.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const WHITE: Rgb = Rgb {
        r: 0xFF,
        g: 0xFF,
        b: 0xFF,
    };
    /// Below this the firmware renders the key unlit.
    pub const UNLIT_MAX: Rgb = Rgb { r: 8, g: 8, b: 8 };

    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_u32(self) -> u32 {
        (self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32
    }

    pub fn from_u32(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
        }
    }

    /// The three bytes actually transmitted: white becomes `0xFAFAFA`.
    pub fn wire_bytes(self) -> [u8; 3] {
        let value = if self == Rgb::WHITE {
            WHITE_WIRE
        } else {
            self.to_u32()
        };
        let rgb = Rgb::from_u32(value & 0x00FF_FFFF);
        [rgb.r, rgb.g, rgb.b]
    }

    /// The colour a read-back byte triple stands for: `0xFAFAFA` is white.
    pub fn from_wire(r: u8, g: u8, b: u8) -> Self {
        if u32::from_be_bytes([0, r, g, b]) == WHITE_WIRE {
            Rgb::WHITE
        } else {
            Rgb::new(r, g, b)
        }
    }

    pub fn is_unlit(self) -> bool {
        self.r < Self::UNLIT_MAX.r && self.g < Self::UNLIT_MAX.g && self.b < Self::UNLIT_MAX.b
    }
}

/// Speed on the host's 0..4 scale, which each family transmits differently.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed(u8);

impl Speed {
    pub const SLOWEST: Speed = Speed(0);
    pub const FASTEST: Speed = Speed(4);

    pub fn from_host(value: u8) -> Result<Self, Error> {
        if value > 4 {
            return Err(Error::Range {
                what: "host speed",
                value: value as u16,
                max: 4,
            });
        }
        Ok(Self(value))
    }

    pub fn host(self) -> u8 {
        self.0
    }

    /// The byte that goes on the wire: yc500 `5 - host` (1..5), gen2 `4 - host`
    /// (0..4).
    pub fn wire(self, family: Family) -> u8 {
        match family {
            Family::Yc500 => 5 - self.0,
            Family::Gen2 => 4 - self.0,
        }
    }

    /// Invert a wire byte back to the host scale.
    pub fn from_wire(family: Family, value: u8) -> Result<Self, Error> {
        let host = match family {
            Family::Yc500 => {
                if !(1..=5).contains(&value) {
                    return Err(Error::Range {
                        what: "yc500 wire speed",
                        value: value as u16,
                        max: 5,
                    });
                }
                5 - value
            }
            Family::Gen2 => {
                if value > 4 {
                    return Err(Error::Range {
                        what: "gen2 wire speed",
                        value: value as u16,
                        max: 4,
                    });
                }
                4 - value
            }
        };
        Self::from_host(host)
    }
}

/// Byte 4's low nibble.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LedFlags {
    /// `7` — paint the colour the packet carried.
    Fixed,
    /// `8` — the board walks its own colour table.
    Rainbow,
    /// A raw nibble, including the boards that swap 7 and 8.
    Other(u8),
}

impl LedFlags {
    pub fn code(self) -> u8 {
        match self {
            LedFlags::Fixed => 7,
            LedFlags::Rainbow => 8,
            LedFlags::Other(v) => v & 0x0F,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code & 0x0F {
            7 => LedFlags::Fixed,
            8 => LedFlags::Rainbow,
            other => LedFlags::Other(other),
        }
    }
}

/// A decoded/encoded backlight state.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedParam {
    pub mode: u8,
    pub speed: Speed,
    pub brightness: u8,
    /// Mode-specific nibble: a direction, or the USERPIC slot for mode 13.
    pub option: u8,
    pub flags: LedFlags,
    pub rgb: Rgb,
}

impl LedParam {
    pub fn new(mode: u8, speed: Speed, brightness: u8, option: u8, flags: LedFlags, rgb: Rgb) -> Self {
        Self {
            mode,
            speed,
            brightness,
            option,
            flags,
            rgb,
        }
    }

    /// `SET_LEDPARAM` packet: 9-byte command, checksum at byte 8.
    pub fn encode_set(&self, family: Family) -> Result<Report, Error> {
        if self.option > 0x0F {
            return Err(Error::Range {
                what: "option nibble",
                value: self.option as u16,
                max: 15,
            });
        }
        let [r, g, b] = self.rgb.wire_bytes();
        let fields = [
            self.mode,
            self.speed.wire(family),
            self.brightness,
            (self.option << 4) | self.flags.code(),
            r,
            g,
            b,
            // byte 8 is the checksum slot; the placeholder is overwritten below
            0,
        ];
        let report = frame_with(family.ledparam_set(), &fields);
        Ok(report_with_bit8(report))
    }

    /// Parse a `GET_LEDPARAM` reply (or a looped-back `SET_LEDPARAM` frame).
    pub fn decode(family: Family, report: &[u8]) -> Result<Self, Error> {
        crate::frame::expect_either(report, family.ledparam_get(), family.ledparam_set())?;
        let option = report[4] >> 4;
        let flags = LedFlags::from_code(report[4]);
        Ok(Self {
            mode: report[1],
            speed: Speed::from_wire(family, report[2])?,
            brightness: report[3],
            option,
            flags,
            rgb: Rgb::from_wire(report[5], report[6], report[7]),
        })
    }

    /// A `GET_LEDPARAM` request frame (bare opcode).
    pub fn request(family: Family) -> Report {
        frame_with(family.ledparam_get(), &[])
    }
}

fn report_with_bit8(mut report: Report) -> Report {
    report[8] = checksum_bit8(&report);
    report
}

/// Wire mode names shared by both families' device classes.
pub fn mode_name(mode: u8) -> Option<&'static str> {
    Some(match mode {
        0 => "off",
        1 => "static",
        2 => "breathing",
        3 => "spectrum",
        4 => "wave",
        5 => "ripple",
        6 => "star dots",
        7 => "flow",
        8 => "key shadow",
        9 => "layers",
        10 => "sine",
        11 => "spring",
        12 => "neon",
        13 => "user picture",
        14 => "radiant",
        15 => "loop",
        16 => "colour grid",
        17 => "snowfall",
        18 => "meteor",
        19 => "silent snow",
        20 => "music follow",
        21 => "screen colour",
        22 => "music follow 2",
        23 => "train",
        24 => "endless",
        25 => "user colour",
        _ => return None,
    })
}

/// `GET 0x87` flags nibble 0..6 is a preset colour that overrides RGB.
pub fn preset_colour(index: u8) -> Option<Rgb> {
    Some(match index {
        0 => Rgb::new(0xFF, 0x00, 0x00),
        1 => Rgb::new(0xFF, 0x7F, 0x00),
        2 => Rgb::new(0xFF, 0xFF, 0x00),
        3 => Rgb::new(0x00, 0xFF, 0x00),
        4 => Rgb::new(0x00, 0xFF, 0xFF),
        5 => Rgb::new(0x00, 0x00, 0xFF),
        6 => Rgb::new(0xFF, 0x00, 0xFF),
        _ => return None,
    })
}

/// `SET_SLEDPARAM` shares the byte layout but never inverts speed.
pub const SLED_MODE_OFF: u8 = 0;
pub const SLED_MODE_STATIC: u8 = 1;
pub const SLED_MODE_BREATHING: u8 = 2;
pub const SLED_MODE_NEON: u8 = 3;
pub const SLED_MODE_WAVE: u8 = 4;
pub const SLED_MODE_SNAKE: u8 = 5;

/// Encode a `SET_SLEDPARAM` frame: same layout, speed sent verbatim.
pub fn encode_sledparam(
    family: Family,
    mode: u8,
    speed: u8,
    brightness: u8,
    option: u8,
    flags: LedFlags,
    rgb: Rgb,
) -> Report {
    let [r, g, b] = rgb.wire_bytes();
    let fields = [
        mode,
        speed,
        brightness,
        (option & 0x0F) << 4 | flags.code(),
        r,
        g,
        b,
        0,
    ];
    report_with_bit8(frame_with(family.sledparam_set(), &fields))
}

/// Parse the edge-light reply: same layout as the backlight, speed verbatim.
pub fn decode_sledparam(family: Family, report: &[u8]) -> Result<(u8, u8, u8, u8, LedFlags, Rgb), Error> {
    crate::frame::expect(report, family.sledparam_get())?;
    Ok((
        report[1],
        report[2],
        report[3],
        report[4] >> 4,
        LedFlags::from_code(report[4]),
        Rgb::from_wire(report[5], report[6], report[7]),
    ))
}

/// How many report bytes a lighting command uses.
pub const LED_FRAME_USED: usize = 9;
