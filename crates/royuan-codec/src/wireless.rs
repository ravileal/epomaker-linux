//! 2.4 GHz / Bluetooth connection management on the gen2 and yc500 keyboards.
//!
//! # What the vendor actually ships
//!
//! There is **no** opcode that switches the link. Searching the three gen2 and
//! yc500 classes for `wireless`, `pair`, `2.4G`, `8K`, `connect`, `BT` and
//! `ENABLE` returns nothing:
//!
//! * `re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js` (gen2) — zero hits; the
//!   only radio command is `FEA_CMD_GET_RF_VERSION` `0x80` (`:67`, sent by
//!   `getRFVersion` at `:137-145`).
//! * `re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js` (yc500) — zero hits;
//!   `getRFVersion` is an empty body (`:432`) and `getDongleUSBVersion` /
//!   `getDongleRFVersion` are empty too (`:435-436`). The yc500 base never sends
//!   `0x80`.
//! * `re/analysis/he65v2/js/raw/yc500_a44a7b2b.pretty.js` (yc500 extension) —
//!   zero hits.
//!
//! The connection choice is a **keymap function**: the vendor's special-key
//! table carries tag `0x0E` and four bytes,
//!
//! | name | slot | meaning |
//! |---|---|---|
//! | `BLUETOOTH1`…`BLUETOOTH5` | `[0x0E, 0, 0x00..0x04, 0]` | Bluetooth channel 1..5 |
//! | `24G device` | `[0x0E, 0, 0x05, 0]` | 2.4 GHz link |
//! | `WIRED` | `[0x0E, 0, 0x06, 0]` | wired link |
//! | `DeviceLoop (wired-BT-24G)` | `[0x0E, 0, 0xFF, 0]` | cycle the three links |
//! | `24G Match` | `[0x0E, 1, 0, 0]` | pairing / re-link, 2.4 GHz |
//! | `BT Match` | `[0x0E, 1, 1, 0]` | pairing / re-link, Bluetooth |
//!
//! Source: `re/analysis/js/index.beauty.js:9196-9205` (the `s0` table) and the
//! raw chunk `app_v4/.../index.e985458e.js@197708-197927`. `configToMatrix`
//! (`index.beauty.js:98868`, `case "ConfigFunction": i = [...s0[t.key]]`) puts
//! those four bytes into the keymap slot verbatim, so writing one is an ordinary
//! single-slot keymap write — [`crate::keymap::encode_single_slot_gen2`] or
//! [`crate::keymap::encode_single_slot_yc500`] with [`crate::keymap::KeySlot::Raw`].
//! Reading a layer back gives tag `0x0E`, which [`ConnectionFunction::decode`]
//! names for the GUI and the extractors.
//!
//! # What does not exist on these boards
//!
//! * A `SET_CHANNEL` frame: [`encode_channel_switch`] validates the channel and
//!   then refuses with [`WirelessError::NoCommand`]; it never invents an opcode.
//! * Clear binding: `SET_CLEAR_BINDING` `0x6E` is the CH585 **mouse**
//!   (`82819faf.js@1513`, `[0x6E, 0xAA, 0x55, bt, 24g]`). The gen2/yc500
//!   classes have no equivalent.
//! * 8K: `SET_24G_TRUE_8K` `0x0D` / `GET_24G_TRUE_8K` `0x8D` are the CH585 mouse
//!   (`960b540a.js@485` / `@883`). Keyboard 8K is a mouse-only feature;
//!   [`encode_true_8k`] refuses it with the measured reason.
//! * `SET_WIRELESS_SYNC` `0x01`: declared once in the Pan1080 class
//!   (`re/analysis/js/cfde61d29.js:15`) and **never sent** — the file has no
//!   second occurrence, so there is no frame to copy.
//!
//! None of the `0x0E` bytes above was proved on hardware: they are read from the
//! vendor's table, not from a capture. Treat every write as IMPLEMENTADO NAO
//! TESTADO until a board confirms that the key actually switches the link.
//!
//! # Status
//!
//! `0x8F` (GET_DEVICE_INFO) carries a `connectionMode` byte at frame index 5
//! (payload index 4): `bundle.pretty.js:41509` reads it into `connectionMode`
//! and no code path ever reads that field again. The value is therefore
//! exposed raw by [`ConnectionStatus`]; this module refuses to name codes the
//! vendor itself does not name. The 2.4 GHz dongle link status is the separate
//! `0xF7` frame, already modelled in [`crate::receiver`].

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{frame_with, seal, ChecksumSlot, Report};
use crate::opcodes::Family;
use crate::read::{DeviceInfo, ReadCommand};

/// Keymap slot tag the vendor uses for a connection function.
pub const CONNECTION_TAG: u8 = 0x0E;

/// First Bluetooth channel the vendor table knows (`BLUETOOTH1`).
pub const CHANNEL_MIN: u8 = 1;
/// Last Bluetooth channel the vendor table knows (`BLUETOOTH5`).
pub const CHANNEL_MAX: u8 = 5;

/// Mode byte 0: select a link (Bluetooth channel, 2.4 GHz, wired, cycle).
pub const MODE_LINK: u8 = 0;
/// Mode byte 1: pairing / re-link.
pub const MODE_PAIR: u8 = 1;

/// Target byte of the `24G device` row.
pub const TARGET_24G: u8 = 5;
/// Target byte of the `WIRED` row.
pub const TARGET_WIRED: u8 = 6;
/// Target byte of the `DeviceLoop (wired-BT-24G)` row.
pub const TARGET_CYCLE: u8 = 0xFF;

/// Target byte of `24G Match`.
pub const PAIR_24G: u8 = 0;
/// Target byte of `BT Match`.
pub const PAIR_BT: u8 = 1;

/// A link selectable from a key.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    /// One of the five Bluetooth channels, 1..=5.
    Bluetooth { channel: u8 },
    /// The 2.4 GHz receiver.
    Wireless24G,
    /// Cable.
    Wired,
    /// Cycle wired → Bluetooth → 2.4 GHz on each press.
    Cycle,
}

impl Link {
    /// The byte the vendor puts in slot byte 2.
    pub fn target(self) -> Result<u8, WirelessError> {
        match self {
            Link::Bluetooth { channel } => validate_channel(channel).map(|ch| ch - 1),
            Link::Wireless24G => Ok(TARGET_24G),
            Link::Wired => Ok(TARGET_WIRED),
            Link::Cycle => Ok(TARGET_CYCLE),
        }
    }

    /// Human label, the vendor's own wording where it has one.
    pub fn label(self) -> String {
        match self {
            Link::Bluetooth { channel } => format!("bluetooth {channel}"),
            Link::Wireless24G => "2.4g".to_string(),
            Link::Wired => "wired".to_string(),
            Link::Cycle => "cycle (wired-bt-2.4g)".to_string(),
        }
    }
}

/// A pairing action selectable from a key.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pairing {
    /// `24G Match`.
    Wireless24G,
    /// `BT Match`.
    Bluetooth,
}

impl Pairing {
    pub fn target(self) -> u8 {
        match self {
            Pairing::Wireless24G => PAIR_24G,
            Pairing::Bluetooth => PAIR_BT,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Pairing::Wireless24G => "pair 2.4g",
            Pairing::Bluetooth => "pair bluetooth",
        }
    }
}

/// A `tag 0x0E` keymap function.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionFunction {
    Link(Link),
    Pair(Pairing),
}

impl ConnectionFunction {
    /// The four keymap bytes, validated.
    pub fn encode(self) -> Result<[u8; 4], WirelessError> {
        match self {
            ConnectionFunction::Link(link) => Ok([CONNECTION_TAG, MODE_LINK, link.target()?, 0]),
            ConnectionFunction::Pair(pair) => {
                Ok([CONNECTION_TAG, MODE_PAIR, pair.target(), 0])
            }
        }
    }

    /// Name a slot, or `None` when it is not a connection function.
    ///
    /// Only the ten rows the vendor table carries decode; any other `0x0E`
    /// slot stays `None` instead of being guessed.
    pub fn decode(slot: [u8; 4]) -> Option<Self> {
        let [tag, mode, target, reserved] = slot;
        if tag != CONNECTION_TAG || reserved != 0 {
            return None;
        }
        match mode {
            MODE_LINK => match target {
                0..=4 => Some(ConnectionFunction::Link(Link::Bluetooth {
                    channel: target + 1,
                })),
                TARGET_24G => Some(ConnectionFunction::Link(Link::Wireless24G)),
                TARGET_WIRED => Some(ConnectionFunction::Link(Link::Wired)),
                TARGET_CYCLE => Some(ConnectionFunction::Link(Link::Cycle)),
                _ => None,
            },
            MODE_PAIR => match target {
                PAIR_24G => Some(ConnectionFunction::Pair(Pairing::Wireless24G)),
                PAIR_BT => Some(ConnectionFunction::Pair(Pairing::Bluetooth)),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn label(self) -> String {
        match self {
            ConnectionFunction::Link(link) => link.label(),
            ConnectionFunction::Pair(pair) => pair.label().to_string(),
        }
    }
}

/// Build a connection function from the raw `(mode, target)` pair, refusing
/// modes and targets the vendor table does not contain.
pub fn encode_from_parts(mode: u8, target: u8) -> Result<[u8; 4], WirelessError> {
    match mode {
        MODE_LINK => {
            let link = match target {
                0..=4 => Link::Bluetooth {
                    channel: target + 1,
                },
                TARGET_24G => Link::Wireless24G,
                TARGET_WIRED => Link::Wired,
                TARGET_CYCLE => Link::Cycle,
                other => return Err(WirelessError::TargetOutOfRange { mode, got: other }),
            };
            ConnectionFunction::Link(link).encode()
        }
        MODE_PAIR => {
            let pair = match target {
                PAIR_24G => Pairing::Wireless24G,
                PAIR_BT => Pairing::Bluetooth,
                other => return Err(WirelessError::TargetOutOfRange { mode, got: other }),
            };
            ConnectionFunction::Pair(pair).encode()
        }
        other => Err(WirelessError::ModeOutOfRange { got: other }),
    }
}

/// `[0x0E, 0, channel - 1, 0]` for a Bluetooth channel, `1..=5`.
pub fn channel_function(channel: u8) -> Result<[u8; 4], WirelessError> {
    ConnectionFunction::Link(Link::Bluetooth { channel }).encode()
}

/// `[0x0E, 1, 0|1, 0]`.
pub fn pairing_function(pairing: Pairing) -> [u8; 4] {
    [CONNECTION_TAG, MODE_PAIR, pairing.target(), 0]
}

/// The five Bluetooth channels, in order.
pub fn channels() -> impl Iterator<Item = u8> {
    CHANNEL_MIN..=CHANNEL_MAX
}

/// Every connection function the vendor table carries, in table order.
///
/// Ten rows: five Bluetooth channels, 2.4 GHz, wired, cycle, and the two
/// pairing actions. This is the golden set the bundle test pins.
pub fn table() -> Vec<(ConnectionFunction, [u8; 4])> {
    let mut rows = Vec::with_capacity(10);
    for function in [
        ConnectionFunction::Link(Link::Wireless24G),
        ConnectionFunction::Link(Link::Bluetooth { channel: 1 }),
        ConnectionFunction::Link(Link::Bluetooth { channel: 2 }),
        ConnectionFunction::Link(Link::Bluetooth { channel: 3 }),
        ConnectionFunction::Link(Link::Bluetooth { channel: 4 }),
        ConnectionFunction::Link(Link::Bluetooth { channel: 5 }),
        ConnectionFunction::Link(Link::Wired),
        ConnectionFunction::Link(Link::Cycle),
        ConnectionFunction::Pair(Pairing::Wireless24G),
        ConnectionFunction::Pair(Pairing::Bluetooth),
    ] {
        rows.push((function, function.encode().expect("table rows are valid")));
    }
    rows
}

/// `SET_CHANNEL` — **does not exist** on gen2 or yc500.
///
/// The channel is chosen by writing a key function, not by a command frame.
/// This function exists so a caller that asks for the command gets a typed
/// refusal after the channel is validated (a bad channel is a usage error, a
/// good one is a board limitation).
pub fn encode_channel_switch(family: Family, channel: u8) -> Result<Report, WirelessError> {
    validate_channel(channel)?;
    Err(WirelessError::NoCommand {
        family: family.name(),
        command: "SET_CONNECTION_CHANNEL",
        reason: "a placa nao tem frame de troca de canal: o fornecedor troca o link \
                 gravando uma funcao 0x0E na keymap (BLUETOOTH1..5 / 24G device / WIRED)",
    })
}

/// `SET_24G_TRUE_8K` — **CH585 mouse only** (`0x0D`, `960b540a.js@883`).
///
/// Refused for both keyboard families with the measured reason; no opcode is
/// emitted.
pub fn encode_true_8k(family: Family, _on: bool) -> Result<Report, WirelessError> {
    Err(WirelessError::NoCommand {
        family: family.name(),
        command: "SET_24G_TRUE_8K",
        reason: "8K real no 2.4 GHz existe so no mouse CH585 (0x0D/0x8D); \
                 as classes gen2 e yc500 nao tem 8K nem metodo de dongle",
    })
}

/// `0x8F` GET_DEVICE_INFO request, checksummed like every read.
pub fn status_request() -> Report {
    seal(
        frame_with(ReadCommand::DeviceInfo.opcode(), &[]),
        ChecksumSlot::Byte7,
    )
}

/// The connection byte of a `0x8F` reply.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ConnectionStatus {
    /// Frame index 5 (payload index 4) — the vendor's `connectionMode`.
    pub code: u8,
}

impl ConnectionStatus {
    /// The raw code, always available.
    pub fn mode_code(self) -> u8 {
        self.code
    }

    /// A name for the code, or `None`.
    ///
    /// Always `None` today: the vendor parses the byte into `connectionMode`
    /// and never reads it (`bundle.pretty.js:41509`), so no value has evidence.
    /// Callers print the number instead of inventing "wired"/"2.4G"/"bluetooth".
    pub fn label(self) -> Option<&'static str> {
        None
    }
}

/// Decode the `0x8F` reply, keeping the connection byte raw.
pub fn decode_status(reply: &[u8]) -> Result<ConnectionStatus, Error> {
    let info = DeviceInfo::decode(reply)?;
    Ok(ConnectionStatus {
        code: info.connection_mode,
    })
}

/// Why a wireless request cannot be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WirelessError {
    #[error(
        "canal Bluetooth {got} fora de 1..=5: a tabela do fornecedor tem cinco canais \
         (0x0E 0x00 0x00..0x04)"
    )]
    ChannelOutOfRange { got: u8 },

    #[error(
        "modo de conexao {got:#04x} nao existe: 0 = link (canal/2.4G/wired/ciclo), \
         1 = pareamento"
    )]
    ModeOutOfRange { got: u8 },

    #[error("alvo {got} nao existe no modo {mode} (0 = 0..=4/5/6/255, 1 = 0..=1)")]
    TargetOutOfRange { mode: u8, got: u8 },

    #[error("{family} nao tem {command}: {reason}")]
    NoCommand {
        family: &'static str,
        command: &'static str,
        reason: &'static str,
    },
}

impl From<WirelessError> for Error {
    fn from(error: WirelessError) -> Self {
        Error::Refused(error.to_string())
    }
}

fn validate_channel(channel: u8) -> Result<u8, WirelessError> {
    if (CHANNEL_MIN..=CHANNEL_MAX).contains(&channel) {
        Ok(channel)
    } else {
        Err(WirelessError::ChannelOutOfRange { got: channel })
    }
}
