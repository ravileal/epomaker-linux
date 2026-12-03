//! The absolute blocklist, as data. **No frame builder lives here.**
//!
//! The ireversible commands — flash erase, bootloader entry, MCU reset, factory
//! reset and panel flash — are listed so that any code path which *reads* an
//! opcode can name the refusal instead of falling through to a builder. There is
//! deliberately no `encode_*` function in this module: a table entry is not a
//! frame, and nothing in this crate turns one into bytes.
//!
//! Where an old builder still exists for a refused opcode (`SET_RESERT` on
//! `0x01`/`0x02` in [`crate::config::encode_reset`], the `0x32` LED pager getter
//! in [`crate::opcodes::Family::led_data`]), the entry records *why* new code
//! must not reach it; it does not grant permission.
//!
//! | opcode | name | why it is refused |
//! |---|---|---|
//! | `0x01` (gen2) / `0x02` (yc500) | `SET_RESERT` | factory reset: erases the configuration |
//! | `0x02` (gen2, shared) | MCU reset | the board disappears mid-write |
//! | `0xD6` | factory reset (WANGBA) | erases the configuration |
//! | `0xAC` / `0x2C` | flash chip erase | erases the panel/receiver flash |
//! | `0x7F` / `0xF8` / `0x30` / `0xBA` | bootloader entry / OTA | a wrong byte bricks the board |
//! | `0xB0`–`0xB2` | TFT/OLED flash | same |
//! | `0x31` / `0x32` | flash pager write/read | same |
//!
//! Sources: `base_1ce4de03.pretty.js:44-86` and `b50099e8.js@305`/`@546` for
//! the OTA handshake. The same opcodes appear in the Sonix panel service; that
//! duplication is a second line of defence, not a re-export.

use crate::opcodes::Family;

/// One refused command.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The family the entry applies to.
    pub family: Family,
    /// The opcode as it would appear in byte 0.
    pub opcode: u8,
    /// The vendor's own name for it, when the table has one.
    pub name: &'static str,
    /// Why no builder may exist for it.
    pub reason: &'static str,
}

/// Every refused opcode, by family.
pub const REFUSALS: &[Refusal] = &[
    Refusal {
        family: Family::Gen2,
        opcode: 0x01,
        name: "FEA_CMD_SET_RESERT",
        reason: "factory reset: erases the configuration; nothing new may send it",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x02,
        name: "FEA_CMD_SET_RESERT",
        reason: "factory reset: erases the configuration; nothing new may send it",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x02,
        name: "MCU reset",
        reason: "resets the MCU: the board disappears in the middle of a write",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x02,
        name: "MCU reset",
        reason: "resets the MCU: the board disappears in the middle of a write",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xD6,
        name: "SET_WANGBA_RESET",
        reason: "factory reset of the WANGBA branch: erases the configuration",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xD6,
        name: "SET_WANGBA_RESET",
        reason: "factory reset of the WANGBA branch: erases the configuration",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xAC,
        name: "FEA_CMD_SET_FLASHCHIPERASSE",
        reason: "flash chip erase: wipes the panel/receiver flash",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xAC,
        name: "FEA_CMD_SET_FLASHCHIPERASSE",
        reason: "flash chip erase: wipes the panel/receiver flash",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x2C,
        name: "flash erase",
        reason: "flash erase: wipes the configuration block",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x2C,
        name: "flash erase",
        reason: "flash erase: wipes the configuration block",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x7F,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x7F,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xF8,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xF8,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x30,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x30,
        name: "bootloader entry",
        reason: "bootloader: a wrong byte leaves the board unresponsive",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xBA,
        name: "OTA_0xBA",
        reason: "firmware upgrade handshake: out of scope by decision",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xBA,
        name: "OTA_0xBA",
        reason: "firmware upgrade handshake: out of scope by decision",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xB0,
        name: "TFT flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xB0,
        name: "TFT flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xB1,
        name: "OLED flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xB1,
        name: "OLED flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0xB2,
        name: "panel flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0xB2,
        name: "panel flash",
        reason: "panel flash: a wrong page leaves the screen blank until reflashed",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x31,
        name: "flash pager write",
        reason: "flash pager: writes the configuration block by address",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x31,
        name: "flash pager write",
        reason: "flash pager: writes the configuration block by address",
    },
    Refusal {
        family: Family::Gen2,
        opcode: 0x32,
        name: "GET_LED_DATA flash pager",
        reason: "flash pager: addressed reads of the LED/flash block",
    },
    Refusal {
        family: Family::Yc500,
        opcode: 0x32,
        name: "GET_LED_DATA flash pager",
        reason: "flash pager: addressed reads of the LED/flash block",
    },
];

/// Is this `(family, opcode)` pair on the blocklist?
pub fn refusal(family: Family, opcode: u8) -> Option<&'static Refusal> {
    REFUSALS
        .iter()
        .find(|entry| entry.family == family && entry.opcode == opcode)
}

/// Every refusal that applies to a family, for the CLI's help text.
pub fn for_family(family: Family) -> impl Iterator<Item = &'static Refusal> {
    REFUSALS.iter().filter(move |entry| entry.family == family)
}
