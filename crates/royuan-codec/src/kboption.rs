//! The yc500 keyboard-option bitfield: `SET_KBOPTION 0x06` / `GET_KBOPTION 0x86`.
//!
//! gen2 spells the same idea as five decoded fields on `0x09`/`0x89`
//! ([`crate::read::KbOption`]). The yc500 pairs are a *different* layout and a
//! different set of bits, and until now the crate refused the write on purpose
//! because the old base class had `setKBOption = async t => !1`.
//!
//! The newer yc500 branch does implement it (`a44a7b2b.js@2495`):
//!
//! ```text
//! i[0] = 0x06
//! i[1] = channel
//! i[2] = winKeyLock
//!      | 0
//!      | system << 2          // system is 0 win / 1 mac
//!      | wasdSwap << 3
//!      | ledOff << 4
//!      | sLedOff << 5
//!      | keyboardMode << 6
//!      | keyboardLock << 7
//! i[3] = keyboardFnKeyMatrix
//! i[4] = powerSaveMode
//! ```
//!
//! and the getter (`a44a7b2b.js@2926`) reads the same three bytes back:
//! `winKeyLockControl = !!(s & 1)`, `system = s & 2 ? "mac" : "win"`,
//! `wasdKeyAndArrowKeyExchange = !!(s & 8)`, `ledOff = !!(s & 16)`,
//! `sLedOff = !!(s & 32)`, `keyboardMode = !!(s & 64)`,
//! `keyboardLockControl = !!(s & 128)`, plus `i[3] & 1` and `!!i[4]`.
//!
//! Bit 1 of the bitfield is written as a constant `0` and never read, so this
//! module refuses to model it: [`Yc500KbOption::bitfield`] always clears it, and
//! [`Yc500KbOption::decode`] rejects a reply that sets it instead of silently
//! dropping the difference between "what we sent" and "what we read back".
//!
//! The `GET` request carries the channel in byte 1 (`e[1] = t`), so decode takes
//! the reply only — the channel is not echoed back into a field.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::Report;
use crate::opcodes::Family;
use crate::read::{build, Framing};

/// The bitfield of byte 2 that is always zero on write (`| 0`).
pub const UNUSED_BIT: u8 = 0x02;
/// Bit 0: Win-key lock.
pub const BIT_WIN_LOCK: u8 = 0x01;
/// Value 4: `system << 2` with system = 1 — the OS is macOS. The vendor's
/// decoder spells it `system: s & 2 ? "mac" : "win"`, but the *encoder* shifts
/// by two, so the wire bit is 0x04 and 0x02 is the always-zero slot.
pub const BIT_MAC: u8 = 0x04;

/// The whole yc500 option block.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Yc500KbOption {
    /// Byte 1 of both frames: which channel (2.4 GHz / BT slot) to address.
    pub channel: u8,
    /// Bit 0 of byte 2.
    pub win_key_lock: bool,
    /// Bit 2 (`0x02`) of byte 2 — `true` means macOS.
    pub mac: bool,
    /// Bit 3 (`0x08`).
    pub wasd_swap: bool,
    /// Bit 4 (`0x10`).
    pub led_off: bool,
    /// Bit 5 (`0x20`).
    pub sled_off: bool,
    /// Bit 6 (`0x40`).
    pub keyboard_mode: bool,
    /// Bit 7 (`0x80`).
    pub keyboard_lock: bool,
    /// Byte 3; the getter only looks at bit 0, the setter writes the whole byte.
    pub fn_matrix: bool,
    /// Byte 4, written as-is and read as `!!r`.
    pub power_save: bool,
}

impl Default for Yc500KbOption {
    fn default() -> Self {
        Self {
            channel: 0,
            win_key_lock: false,
            mac: false,
            wasd_swap: false,
            led_off: false,
            sled_off: false,
            keyboard_mode: false,
            keyboard_lock: false,
            fn_matrix: false,
            power_save: false,
        }
    }
}

impl Yc500KbOption {
    /// Byte 2 as the vendor ORs it together.
    pub fn bitfield(&self) -> u8 {
        let mut value = 0u8;
        value |= u8::from(self.win_key_lock) * BIT_WIN_LOCK;
        value |= u8::from(self.mac) * 0x04;
        value |= u8::from(self.wasd_swap) * 0x08;
        value |= u8::from(self.led_off) * 0x10;
        value |= u8::from(self.sled_off) * 0x20;
        value |= u8::from(self.keyboard_mode) * 0x40;
        value |= u8::from(self.keyboard_lock) * 0x80;
        value
    }

    /// Build the option from the three raw bytes the wire carries.
    pub fn from_bytes(channel: u8, bitfield: u8, fn_matrix: u8, power_save: u8) -> Self {
        Self {
            channel,
            win_key_lock: bitfield & BIT_WIN_LOCK != 0,
            mac: bitfield & BIT_MAC != 0,
            wasd_swap: bitfield & 0x08 != 0,
            led_off: bitfield & 0x10 != 0,
            sled_off: bitfield & 0x20 != 0,
            keyboard_mode: bitfield & 0x40 != 0,
            keyboard_lock: bitfield & 0x80 != 0,
            fn_matrix: fn_matrix & 1 != 0,
            power_save: power_save != 0,
        }
    }
}

/// `SET_KBOPTION` (`0x06`) — yc500 only.
pub fn encode_set(family: Family, option: &Yc500KbOption) -> Result<Report, Error> {
    if family != Family::Yc500 {
        return Err(Error::Refused(
            "gen2 SET_KBOPTION is 0x09 with five decoded fields; this bitfield is the yc500 0x06 shape (power save on gen2 is only the GET_LEDONOFF 0x85 read)".to_string(),
        ));
    }
    let fields = [
        option.channel,
        option.bitfield(),
        u8::from(option.fn_matrix),
        u8::from(option.power_save),
    ];
    build(family.options_set(), &fields, Framing::Classic)
}

/// `GET_KBOPTION` (`0x86`) request: `[channel]`.
pub fn encode_get(family: Family, channel: u8) -> Result<Report, Error> {
    if family != Family::Yc500 {
        return Err(Error::Refused(
            "gen2 GET_KBOPTION is 0x89 with no channel byte; 0x86 is the yc500 pair".to_string(),
        ));
    }
    build(family.options_get(), &[channel], Framing::Classic)
}

/// gen2's power-save / LED-on-off read: `GET_LEDONOFF 0x85`
/// (`1ce4de03.js`, `getKbPowerSaveMode`; byte 1 is `1` when saving).
pub const GEN2_LED_ON_OFF: u8 = 0x85;

/// The gen2 read frame for power-save state.
pub fn gen2_power_save_request() -> Report {
    crate::frame::seal(
        crate::frame::frame_with(GEN2_LED_ON_OFF, &[]),
        crate::frame::ChecksumSlot::Byte7,
    )
}

/// Decode the gen2 `0x85` reply: byte 1 `== 1` means power save is on.
pub fn decode_gen2_power_save(reply: &[u8]) -> Result<bool, Error> {
    crate::frame::expect(reply, GEN2_LED_ON_OFF)?;
    Ok(reply[1] == 1)
}

/// Build the `SET_KBOPTION` frame that flips **only** the power-save byte,
/// keeping every other bit of `base` untouched.
///
/// Power save has no opcode of its own: the vendor writes it as `i[4]` of the
/// yc500 `0x06` block (`a44a7b2b.js`, `setOldKBOption`). gen2 only exposes the
/// read (`0x85`) — its `setKbPowerSaveMode` is `async t => !1` in the vendor
/// class — so the write is refused there instead of sent with the wrong shape.
pub fn encode_power_save(
    family: Family,
    base: &Yc500KbOption,
    enabled: bool,
) -> Result<Report, Error> {
    let mut next = *base;
    next.power_save = enabled;
    encode_set(family, &next)
}

/// `0x86` reply: bitfield at byte 2, matrix at 3, power-save at 4.
pub fn decode_get(reply: &[u8], channel: u8) -> Result<Yc500KbOption, Error> {
    let (_, base) = crate::read::classify_echo(reply, 0x86)?;
    let f = crate::read::field(reply, base + 1, 3)?;
    if f[0] & UNUSED_BIT != 0 {
        return Err(Error::Header {
            index: base + 1,
            got: f[0],
            expected: f[0] & !UNUSED_BIT,
        });
    }
    Ok(Yc500KbOption::from_bytes(channel, f[0], f[1], f[2]))
}
