//! Command IDs and the small enums that ride inside them.
//!
//! Source of truth: QMK `quantum/via.h` (`enum via_command_id`,
//! `enum via_keyboard_value_id`, `enum via_channel_id`) and
//! <https://www.caniusevia.com/docs/specification>. The vendor bundle
//! (`re/vendor/bundle.pretty.js`) uses the same IDs for the ten QMK/VIA
//! EPOMAKER models, so nothing here is reverse-engineered.

use crate::error::Error;

/// Returned in byte 0 when the firmware does not know the command or value.
///
/// QMK rewrites the command byte in place before echoing the buffer, so an
/// `0xFF` first byte is the only negative answer the protocol has.
pub const UNHANDLED_ID: u8 = 0xFF;

/// The 21 command IDs of the VIA raw-HID protocol.
///
/// Values are wire constants: never renumber them. `0x01..=0x15` is the
/// complete set understood by QMK `raw_hid_receive()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum CommandId {
    /// `0x01` — reply carries the 16-bit protocol version, big-endian.
    GetProtocolVersion = 0x01,
    /// `0x02` — reply carries a keyboard value selected by value ID.
    GetKeyboardValue = 0x02,
    /// `0x03` — write a keyboard value; no reply payload.
    SetKeyboardValue = 0x03,
    /// `0x04` — read one dynamic-keymap slot.
    GetKeycode = 0x04,
    /// `0x05` — write one dynamic-keymap slot.
    SetKeycode = 0x05,
    /// `0x06` — wipe the dynamic keymap back to the compiled defaults.
    ResetKeymap = 0x06,
    /// `0x07` — write a channel-scoped custom value.
    CustomSet = 0x07,
    /// `0x08` — read a channel-scoped custom value.
    CustomGet = 0x08,
    /// `0x09` — persist the current custom-value state.
    CustomSave = 0x09,
    /// `0x0A` — invalidate the EEPROM magic and reload defaults.
    EepromReset = 0x0A,
    /// `0x0B` — reboot into the bootloader. No reply, device disappears.
    BootloaderJump = 0x0B,
    /// `0x0C` — number of macros; reply is one byte.
    MacroGetCount = 0x0C,
    /// `0x0D` — macro buffer size in bytes; reply is big-endian `u16`.
    MacroGetBufferSize = 0x0D,
    /// `0x0E` — read up to 28 bytes of the macro buffer.
    MacroGetBuffer = 0x0E,
    /// `0x0F` — write up to 28 bytes of the macro buffer.
    MacroSetBuffer = 0x0F,
    /// `0x10` — clear every macro.
    MacroReset = 0x10,
    /// `0x11` — number of dynamic-keymap layers; reply is one byte.
    GetLayerCount = 0x11,
    /// `0x12` — read up to 28 bytes of the raw keymap buffer.
    GetBuffer = 0x12,
    /// `0x13` — write up to 28 bytes of the raw keymap buffer.
    SetBuffer = 0x13,
    /// `0x14` — read one encoder slot.
    GetEncoder = 0x14,
    /// `0x15` — write one encoder slot.
    SetEncoder = 0x15,
}

impl CommandId {
    /// Every command, in ID order.
    pub const ALL: [CommandId; 21] = [
        CommandId::GetProtocolVersion,
        CommandId::GetKeyboardValue,
        CommandId::SetKeyboardValue,
        CommandId::GetKeycode,
        CommandId::SetKeycode,
        CommandId::ResetKeymap,
        CommandId::CustomSet,
        CommandId::CustomGet,
        CommandId::CustomSave,
        CommandId::EepromReset,
        CommandId::BootloaderJump,
        CommandId::MacroGetCount,
        CommandId::MacroGetBufferSize,
        CommandId::MacroGetBuffer,
        CommandId::MacroSetBuffer,
        CommandId::MacroReset,
        CommandId::GetLayerCount,
        CommandId::GetBuffer,
        CommandId::SetBuffer,
        CommandId::GetEncoder,
        CommandId::SetEncoder,
    ];

    /// Wire byte.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Short name used in logs and in the README table.
    pub const fn name(self) -> &'static str {
        match self {
            CommandId::GetProtocolVersion => "GET_PROTOCOL_VERSION",
            CommandId::GetKeyboardValue => "GET_KEYBOARD_VALUE",
            CommandId::SetKeyboardValue => "SET_KEYBOARD_VALUE",
            CommandId::GetKeycode => "DYNAMIC_KEYMAP_GET_KEYCODE",
            CommandId::SetKeycode => "DYNAMIC_KEYMAP_SET_KEYCODE",
            CommandId::ResetKeymap => "DYNAMIC_KEYMAP_RESET",
            CommandId::CustomSet => "CUSTOM_SET",
            CommandId::CustomGet => "CUSTOM_GET",
            CommandId::CustomSave => "CUSTOM_SAVE",
            CommandId::EepromReset => "EEPROM_RESET",
            CommandId::BootloaderJump => "BOOTLOADER_JUMP",
            CommandId::MacroGetCount => "MACRO_GET_COUNT",
            CommandId::MacroGetBufferSize => "MACRO_GET_BUFFER_SIZE",
            CommandId::MacroGetBuffer => "MACRO_GET_BUFFER",
            CommandId::MacroSetBuffer => "MACRO_SET_BUFFER",
            CommandId::MacroReset => "MACRO_RESET",
            CommandId::GetLayerCount => "GET_LAYER_COUNT",
            CommandId::GetBuffer => "DYNAMIC_KEYMAP_GET_BUFFER",
            CommandId::SetBuffer => "DYNAMIC_KEYMAP_SET_BUFFER",
            CommandId::GetEncoder => "DYNAMIC_KEYMAP_GET_ENCODER",
            CommandId::SetEncoder => "DYNAMIC_KEYMAP_SET_ENCODER",
        }
    }

    /// Whether the host waits for a reply with meaning.
    ///
    /// QMK always echoes the 32-byte buffer back via `raw_hid_send()`, even for
    /// write commands, but VIA does not read those echoes back as answers. The
    /// distinction matters for timeouts: a write is done when the report is
    /// accepted, not when a reply arrives.
    pub const fn expects_reply(self) -> bool {
        !matches!(
            self,
            CommandId::SetKeyboardValue
                | CommandId::SetKeycode
                | CommandId::ResetKeymap
                | CommandId::CustomSet
                | CommandId::CustomSave
                | CommandId::EepromReset
                | CommandId::BootloaderJump
                | CommandId::MacroSetBuffer
                | CommandId::MacroReset
                | CommandId::SetBuffer
                | CommandId::SetEncoder
        )
    }

    /// Whether the command mutates device state (and therefore needs an
    /// explicit save step to survive a power cycle, for the EEPROM-backed ones).
    pub const fn is_write(self) -> bool {
        matches!(
            self,
            CommandId::SetKeyboardValue
                | CommandId::SetKeycode
                | CommandId::ResetKeymap
                | CommandId::CustomSet
                | CommandId::CustomSave
                | CommandId::EepromReset
                | CommandId::BootloaderJump
                | CommandId::MacroSetBuffer
                | CommandId::MacroReset
                | CommandId::SetBuffer
                | CommandId::SetEncoder
        )
    }
}

impl TryFrom<u8> for CommandId {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0x01 => CommandId::GetProtocolVersion,
            0x02 => CommandId::GetKeyboardValue,
            0x03 => CommandId::SetKeyboardValue,
            0x04 => CommandId::GetKeycode,
            0x05 => CommandId::SetKeycode,
            0x06 => CommandId::ResetKeymap,
            0x07 => CommandId::CustomSet,
            0x08 => CommandId::CustomGet,
            0x09 => CommandId::CustomSave,
            0x0A => CommandId::EepromReset,
            0x0B => CommandId::BootloaderJump,
            0x0C => CommandId::MacroGetCount,
            0x0D => CommandId::MacroGetBufferSize,
            0x0E => CommandId::MacroGetBuffer,
            0x0F => CommandId::MacroSetBuffer,
            0x10 => CommandId::MacroReset,
            0x11 => CommandId::GetLayerCount,
            0x12 => CommandId::GetBuffer,
            0x13 => CommandId::SetBuffer,
            0x14 => CommandId::GetEncoder,
            0x15 => CommandId::SetEncoder,
            other => return Err(Error::UnknownCommand(other)),
        })
    }
}

impl From<CommandId> for u8 {
    fn from(cmd: CommandId) -> u8 {
        cmd.as_u8()
    }
}

/// Selector for `GET_KEYBOARD_VALUE` / `SET_KEYBOARD_VALUE`.
///
/// QMK `enum via_keyboard_value_id`. IDs 1–4 are the ones every VIA keyboard
/// must answer; 5 and 6 arrived later (`device_indication` is write-only,
/// `keycodes_version` is read-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum KeyboardValueId {
    /// `0x01` — milliseconds since boot, big-endian `u32`.
    Uptime = 0x01,
    /// `0x02` — layout-option bitfield, big-endian `u32`.
    LayoutOptions = 0x02,
    /// `0x03` — packed switch-matrix rows starting at a row offset.
    SwitchMatrixState = 0x03,
    /// `0x04` — `VIA_FIRMWARE_VERSION`, big-endian `u32`.
    FirmwareVersion = 0x04,
    /// `0x05` — flash the LEDs that identify this device (write-only).
    DeviceIndication = 0x05,
    /// `0x06` — QMK keycodes version as BCD, big-endian `u32`.
    KeycodesVersion = 0x06,
}

impl KeyboardValueId {
    pub const ALL: [KeyboardValueId; 6] = [
        KeyboardValueId::Uptime,
        KeyboardValueId::LayoutOptions,
        KeyboardValueId::SwitchMatrixState,
        KeyboardValueId::FirmwareVersion,
        KeyboardValueId::DeviceIndication,
        KeyboardValueId::KeycodesVersion,
    ];

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Can be read with `GET_KEYBOARD_VALUE`.
    pub const fn is_readable(self) -> bool {
        !matches!(self, KeyboardValueId::DeviceIndication)
    }

    /// Can be written with `SET_KEYBOARD_VALUE`.
    pub const fn is_writable(self) -> bool {
        matches!(
            self,
            KeyboardValueId::LayoutOptions | KeyboardValueId::DeviceIndication
        )
    }

    /// Number of data bytes the firmware returns for this value, where the
    /// protocol fixes it. `None` means "depends on the matrix width"
    /// ([`KeyboardValueId::SwitchMatrixState`]).
    pub const fn reply_len(self) -> Option<usize> {
        match self {
            KeyboardValueId::Uptime
            | KeyboardValueId::LayoutOptions
            | KeyboardValueId::FirmwareVersion
            | KeyboardValueId::KeycodesVersion => Some(4),
            KeyboardValueId::DeviceIndication => Some(1),
            KeyboardValueId::SwitchMatrixState => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            KeyboardValueId::Uptime => "uptime",
            KeyboardValueId::LayoutOptions => "layout_options",
            KeyboardValueId::SwitchMatrixState => "switch_matrix_state",
            KeyboardValueId::FirmwareVersion => "firmware_version",
            KeyboardValueId::DeviceIndication => "device_indication",
            KeyboardValueId::KeycodesVersion => "keycodes_version",
        }
    }
}

impl TryFrom<u8> for KeyboardValueId {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0x01 => KeyboardValueId::Uptime,
            0x02 => KeyboardValueId::LayoutOptions,
            0x03 => KeyboardValueId::SwitchMatrixState,
            0x04 => KeyboardValueId::FirmwareVersion,
            0x05 => KeyboardValueId::DeviceIndication,
            0x06 => KeyboardValueId::KeycodesVersion,
            other => return Err(Error::UnknownKeyboardValue(other)),
        })
    }
}

/// The `channel_id` byte that scopes `CUSTOM_GET` / `CUSTOM_SET` / `CUSTOM_SAVE`.
///
/// Channel 0 is the keyboard's own namespace (that is where vendor menus and
/// the VIA "dynamic name" live); QMK reserves 1–5 for its core lighting and
/// audio modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum ChannelId {
    /// `0` — keyboard-defined custom values.
    Custom = 0,
    /// `1` — `via_qmk_backlight_*`.
    Backlight = 1,
    /// `2` — `via_qmk_rgblight_*`.
    Rgblight = 2,
    /// `3` — `via_qmk_rgb_matrix_*`.
    RgbMatrix = 3,
    /// `4` — `via_qmk_audio_*`.
    Audio = 4,
    /// `5` — `via_qmk_led_matrix_*`.
    LedMatrix = 5,
}

impl ChannelId {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Protocol versions.
///
/// The vendor bundle requires **9** (`0x0009`) as the minimum before it will
/// talk to a board; QMK current ships `0x000D`. We accept anything at or above
/// 9 because every command in this crate exists since 9 except
/// `keycodes_version` (6), which degrades to `UNHANDLED`.
pub mod protocol {
    /// Oldest protocol this crate speaks, per the vendor bundle.
    pub const MIN_SUPPORTED: u16 = 0x0009;
    /// Version QMK shipped when the ID range 1..=21 was frozen.
    pub const QMK_BASELINE: u16 = 0x0009;
}

/// Check a version reported by `GET_PROTOCOL_VERSION`.
pub fn check_protocol(version: u16) -> Result<u16, Error> {
    if version < protocol::MIN_SUPPORTED {
        return Err(Error::ProtocolTooOld {
            version,
            minimum: protocol::MIN_SUPPORTED,
        });
    }
    Ok(version)
}
