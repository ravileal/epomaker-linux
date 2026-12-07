//! Readable view of a macro slot stored as a blob in the sealed backup.
//!
//! The `.epbak` keeps each macro as an opaque hexadecimal blob
//! (`epomaker_backup::MacroSlot`), because the container must not interpret
//! bytecode it cannot verify. That is the right storage rule, but it makes a
//! restored macro invisible. This module decodes the same bytes with the codec
//! the editor already uses (`royuan_codec::macro_edit::Macro`), so the page can
//! show the loop count (`repeat`) and every step with its delay.
//!
//! What is **not** recoverable: the macro's name. The vendor stores it next to
//! the blob in its own local object (`ALL_MACROS`); the wire blob carries only
//! `repeat` and the records. The projection therefore reports `name: None` and
//! says so instead of borrowing a name from the editor's draft.

use epomaker_backup::MacroSlot;
use royuan_codec::macro_edit::{key_name, Macro, MacroEvent};
use rust_i18n::t;

/// One decoded step: a key transition or a delay, with the millisecond offset
/// the codec produced when reading the blob.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadableStep {
    /// Milliseconds accumulated before this step, from the blob's delays.
    pub at_ms: u32,
    pub text: String,
}

/// A macro slot as the page can show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadableMacro {
    pub index: u8,
    /// Loop count (`repeat`), straight from the blob header.
    pub repeat: u16,
    pub steps: Vec<ReadableStep>,
    /// Total delay carried by the steps, in milliseconds.
    pub total_delay_ms: u32,
    /// Always `None`: the blob has no name field. Kept explicit so the page
    /// cannot substitute the editor's label by accident.
    pub name: Option<String>,
}

impl ReadableMacro {
    /// One line for the backup page: loop, step count, total delay, and the
    /// declaration that the name lives outside the blob.
    pub fn line(&self) -> String {
        let name = match &self.name {
            Some(name) => name.clone(),
            None => t!("macro_read.no_name").into_owned(),
        };
        t!(
            "macro_read.line",
            index = self.index,
            name = name,
            repeat = self.repeat,
            steps = self.steps.len(),
            total_delay = self.total_delay_ms
        )
        .into_owned()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Decode one slot. An empty slot is a valid empty macro, not an error; a
/// truncated or malformed blob returns the codec's reason verbatim.
pub fn read_slot(slot: &MacroSlot) -> Result<ReadableMacro, String> {
    let bytes = slot.bytes().map_err(|error| error.to_string())?;
    if bytes.is_empty() || slot.is_empty() {
        return Ok(ReadableMacro {
            index: slot.index,
            repeat: 0,
            steps: Vec::new(),
            total_delay_ms: 0,
            name: None,
        });
    }
    let mac = Macro::decode(&bytes, String::new()).map_err(|error| error.to_string())?;
    let mut at = 0u32;
    let mut total_delay = 0u32;
    let mut steps = Vec::new();
    for event in &mac.events {
        match event {
            MacroEvent::Key {
                usage,
                down,
                delay_ms,
                ..
            } => {
                steps.push(ReadableStep {
                    at_ms: at,
                    text: format!(
                        "{} {}",
                        if *down { "press" } else { "release" },
                        key_name(*usage)
                    ),
                });
                if *delay_ms > 0 {
                    at = at.saturating_add(u32::from(*delay_ms));
                    total_delay = total_delay.saturating_add(u32::from(*delay_ms));
                    steps.push(ReadableStep {
                        at_ms: at,
                        text: format!("delay {delay_ms} ms"),
                    });
                }
            }
            MacroEvent::Delay { ms } => {
                at = at.saturating_add(u32::from(*ms));
                total_delay = total_delay.saturating_add(u32::from(*ms));
                steps.push(ReadableStep {
                    at_ms: at,
                    text: format!("delay {ms} ms"),
                });
            }
        }
    }
    Ok(ReadableMacro {
        index: slot.index,
        repeat: mac.repeat,
        steps,
        total_delay_ms: total_delay,
        name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use royuan_codec::macro_edit::{Macro, MacroEvent};

    fn sample() -> MacroSlot {
        let mut mac = Macro::new("Copiar", 2);
        mac.events = vec![
            MacroEvent::Key {
                usage: 0x06,
                mods: 0,
                down: true,
                delay_ms: 30,
            },
            MacroEvent::Key {
                usage: 0x06,
                mods: 0,
                down: false,
                delay_ms: 0,
            },
        ];
        let bytes = mac.encode_slot().expect("codifica");
        MacroSlot::from_bytes(3, &bytes).expect("slot")
    }

    #[test]
    fn the_blob_reveals_loop_steps_and_delays_but_never_a_name() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let readable = read_slot(&sample()).unwrap();
        assert_eq!(readable.index, 3);
        assert_eq!(readable.repeat, 2, "repeat vem do cabeçalho");
        assert_eq!(readable.total_delay_ms, 30);
        assert_eq!(readable.name, None, "o blob não carrega nome");
        assert!(readable.steps.iter().any(|step| step.text == "press C"));
        assert!(readable
            .steps
            .iter()
            .any(|step| step.text.contains("delay 30")));
        let line = readable.line();
        assert!(line.contains("loop 2"));
        assert!(line.contains("sem nome no blob"));
    }

    #[test]
    fn an_empty_slot_is_an_empty_macro_not_a_failure() {
        let slot = MacroSlot::from_bytes(0, &[]).unwrap();
        let readable = read_slot(&slot).unwrap();
        assert!(readable.is_empty());
        assert_eq!(readable.repeat, 0);
        assert_eq!(readable.total_delay_ms, 0);
    }
}
