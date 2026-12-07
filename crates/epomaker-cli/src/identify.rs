//! `identify` — decode the `0x8F` answer without lying about it.
//!
//! Two layouts are known:
//!
//! * **echoed** — the reply starts with `0x8F` and the device id is a little
//!   endian `u32` in bytes 1..5; this is what the ROYUAN app-mode boards and the
//!   fake firmware do.
//! * **foreign** — the reply starts with something else (`0x59` on the EPOMAKER
//!   HE65 V2, measured: internal id `0x0D59`, i.e. `59 0D` in the first two
//!   bytes). The old code threw this away because it demanded the opcode echo;
//!   here it is accepted and decoded as far as the evidence goes.
//!
//! The echo of our own request is still refused — that is not an answer, it is
//! the board telling us it did not refresh the feature-report buffer.

use epomaker_hid::{op, packet, REPORT_LEN};

/// Why a reply is not usable as an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Byte-for-byte our own request: the device ignored `0x8F`.
    Echo,
}

/// Which layout the reply followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// First byte is the opcode (`0x8F`); documented field positions apply.
    EchoedOpcode,
    /// First byte is not the opcode; only the id hypothesis below is justified.
    Foreign,
}

/// The decoded identity, with everything else left explicitly unknown.
#[derive(Debug, Clone)]
pub struct Identified {
    pub layout: Layout,
    /// First byte of the reply, whatever it is.
    pub first_byte: u8,
    /// `u32` LE at bytes 1..5 — only for [`Layout::EchoedOpcode`].
    pub device_id: Option<u32>,
    /// `u16` LE at bytes 0..2 — only for [`Layout::Foreign`] (HE65 V2: `0x0D59`).
    pub internal_id: Option<u16>,
    /// Non-zero bytes outside the decoded fields, with their offsets.
    pub unknown: Vec<(usize, u8)>,
    /// Bytes the reply actually carries (last non-zero index + 1).
    pub length: usize,
}

impl Identified {
    /// Human-readable lines, one field per line.
    pub fn render(&self) -> Vec<String> {
        let mut out = Vec::new();
        match self.layout {
            Layout::EchoedOpcode => {
                out.push(
                    rust_i18n::t!(
                        "cli.identify.identify_opcode_echoes_the_request",
                        a0 = format!("{:02x}", self.first_byte)
                    )
                    .to_string(),
                );
            }
            Layout::Foreign => {
                out.push(
                    rust_i18n::t!(
                        "cli.identify.identify_opcode_does_not_echo_the",
                        a0 = format!("{:02x}", self.first_byte)
                    )
                    .to_string(),
                );
            }
        }
        if let Some(id) = self.device_id {
            out.push(
                rust_i18n::t!(
                    "cli.identify.device_id_0x",
                    a0 = id,
                    a1 = format!("{id:08x}")
                )
                .to_string(),
            );
        }
        if let Some(id) = self.internal_id {
            out.push(
                rust_i18n::t!(
                    "cli.identify.internal_id_0x_u16_le_in",
                    a0 = id,
                    a1 = format!("{id:04x}")
                )
                .to_string(),
            );
        }
        if self.device_id.is_none() && self.internal_id.is_none() {
            out.push(rust_i18n::t!("cli.identify.device_id_unknown").into());
        }
        if self.unknown.is_empty() {
            out.push(rust_i18n::t!("cli.identify.remaining_fields_no_non_zero_byte").into());
        } else {
            let listed: Vec<String> = self
                .unknown
                .iter()
                .map(|(offset, byte)| format!("[{offset}]={byte:02x}"))
                .collect();
            out.push(
                rust_i18n::t!(
                    "cli.identify.remaining_fields_unknown",
                    a0 = listed.join(" ")
                )
                .to_string(),
            );
        }
        out
    }
}

/// Decode `reply` to the request `packet(op::IDENTIFY, &[])`, refusing the echo.
///
/// `request` is passed in so the echo check is exact: a reply that differs in
/// one byte is an answer, even if its first byte is not the opcode.
pub fn decode(reply: &[u8; REPORT_LEN], request: &[u8; REPORT_LEN]) -> Result<Identified, Refusal> {
    if reply == request {
        return Err(Refusal::Echo);
    }
    let length = reply
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|index| index + 1)
        .unwrap_or(0);

    let (layout, device_id, internal_id, decoded) = if reply[0] == op::IDENTIFY {
        (
            Layout::EchoedOpcode,
            Some(u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]])),
            None,
            5usize,
        )
    } else {
        (
            Layout::Foreign,
            None,
            Some(u16::from_le_bytes([reply[0], reply[1]])),
            2usize,
        )
    };

    let unknown = reply
        .iter()
        .enumerate()
        .skip(decoded)
        .take(length.saturating_sub(decoded))
        .filter(|(_, byte)| **byte != 0)
        .map(|(offset, byte)| (offset, *byte))
        .collect();

    Ok(Identified {
        layout,
        first_byte: reply[0],
        device_id,
        internal_id,
        unknown,
        length,
    })
}

/// Convenience: the request frame `0x8F` with no payload.
pub fn request() -> [u8; REPORT_LEN] {
    packet(op::IDENTIFY, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_layout_decodes_the_u32_device_id() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let request = request();
        let mut reply = request;
        // id 0x0d59 in little endian at 1..5, then a firmware byte.
        reply[1] = 0x59;
        reply[2] = 0x0D;
        reply[3] = 0x00;
        reply[4] = 0x00;
        reply[5] = 0x07;
        reply[7] = 0x00;
        let decoded = decode(&reply, &request).expect("não é eco");
        assert_eq!(decoded.layout, Layout::EchoedOpcode);
        assert_eq!(decoded.device_id, Some(0x0D59));
        assert_eq!(decoded.internal_id, None);
        assert_eq!(decoded.unknown, vec![(5, 0x07)]);
        let text = decoded.render().join("\n");
        assert!(text.contains("device id"));
        assert!(text.contains("desconhecidos ([5]=07)"));
    }

    #[test]
    fn a_reply_that_does_not_echo_is_accepted_and_labelled_unknown() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let request = request();
        // HE65 V2: 0x8F comes back starting 59 0D.
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x59;
        reply[1] = 0x0D;
        reply[2] = 0x02;
        let decoded = decode(&reply, &request).expect("não ecoa, mas é resposta");
        assert_eq!(decoded.layout, Layout::Foreign);
        assert_eq!(decoded.first_byte, 0x59);
        assert_eq!(decoded.internal_id, Some(0x0D59));
        assert_eq!(decoded.device_id, None);
        assert_eq!(decoded.unknown, vec![(2, 0x02)]);
        let text = decoded.render().join("\n");
        assert!(text.contains("não ecoa o pedido"));
        assert!(text.contains("0x0d59"));
        assert!(text.contains("desconhecidos"));
    }

    #[test]
    fn our_own_frame_is_still_refused() {
        let request = request();
        assert!(matches!(decode(&request, &request), Err(Refusal::Echo)));
    }

    #[test]
    fn a_reply_identical_except_for_the_checksum_is_an_answer() {
        let request = request();
        let mut reply = request;
        reply[7] ^= 0x01;
        let decoded = decode(&reply, &request).expect("difere do pedido");
        assert_eq!(decoded.layout, Layout::EchoedOpcode);
        assert_eq!(decoded.device_id, Some(0));
    }
}
