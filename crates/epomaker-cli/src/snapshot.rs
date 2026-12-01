//! `snapshot` — read every documented GET command from a board and dump JSON.
//!
//! This is the read half of the codec layer: it does not need to know the model.
//! The command list comes from the vendor's own command table, the transport is
//! chosen at runtime (direct feature report, or the 2.4 GHz relay), and anything
//! the firmware refuses is reported as such instead of guessed.

use std::time::Duration;

use epomaker_hid::{packet, Relay, Transport, REPORT_LEN};

/// One GET probe and its outcome.
pub struct Probe {
    pub name: String,
    pub opcode: u8,
    pub ok: bool,
    pub reply: Option<[u8; REPORT_LEN]>,
    pub error: Option<String>,
}

/// Run every GET command of the vendor table against a board.
///
/// `candidates` is `(name, opcode)` ordered as the vendor declares them. The
/// transport is tried direct first and falls back to the relay once, so a
/// wireless dongle costs one failed direct attempt instead of one per command.
pub fn run(vendor_id: u16, product_id: u16, candidates: &[(String, u8)]) -> Vec<Probe> {
    let direct = Transport::open(vendor_id, product_id).ok();
    let relay = if direct.is_none() {
        Relay::open(vendor_id, product_id).ok()
    } else {
        None
    };

    let mut out = Vec::with_capacity(candidates.len());
    for (name, opcode) in candidates {
        let mut probe = Probe {
            name: name.clone(),
            opcode: *opcode,
            ok: false,
            reply: None,
            error: None,
        };
        if let Some(t) = &direct {
            let request = packet(*opcode, &[]);
            match t.command(request, true, 20) {
                Ok(Some(reply)) if reply[0] == *opcode && reply != request => {
                    probe.ok = true;
                    probe.reply = Some(reply);
                }
                // A read that returns our own frame is not an answer: the board
                // ignored the opcode and hidapi handed back the last write.
                Ok(Some(_)) => probe.error = Some("echo only".into()),
                Ok(None) => probe.error = Some("no echo".into()),
                Err(e) => probe.error = Some(e.to_string()),
            }
        } else if let Some(r) = &relay {
            match r.exchange(packet(*opcode, &[]), *opcode) {
                Ok(reply) => {
                    probe.ok = true;
                    probe.reply = Some(reply);
                }
                Err(e) => probe.error = Some(e.to_string()),
            }
            std::thread::sleep(Duration::from_millis(20));
        } else {
            probe.error = Some("device not open".into());
        }
        out.push(probe);
    }
    out
}

/// Render probes as JSON without pulling a serializer into the CLI.
pub fn to_json(vendor_id: u16, product_id: u16, probes: &[Probe]) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str(&format!("  \"vendorId\": {vendor_id},\n"));
    s.push_str(&format!("  \"productId\": {product_id},\n"));
    let ok = probes.iter().filter(|p| p.ok).count();
    s.push_str(&format!("  \"answered\": {ok},\n"));
    s.push_str(&format!("  \"probed\": {},\n", probes.len()));
    s.push_str("  \"commands\": [\n");
    for (i, p) in probes.iter().enumerate() {
        s.push_str("    {");
        s.push_str(&format!("\"name\": \"{}\", ", p.name));
        s.push_str(&format!("\"opcode\": {}, ", p.opcode));
        s.push_str(&format!("\"ok\": {}, ", p.ok));
        match &p.reply {
            Some(r) => s.push_str(&format!("\"reply\": \"{}\"", hex(&r[..16]))),
            None => s.push_str("\"reply\": null"),
        }
        if let Some(e) = &p.error {
            s.push_str(&format!(", \"error\": \"{}\"", e.replace('"', "'")));
        }
        s.push('}');
        if i + 1 < probes.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("  ]\n}\n");
    s
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
