use ruilianwei_codec::macro_slot::{MacroSlot, MacroStep};
use ruilianwei_codec::{LoopbackTransport, Transport};

fn main() {
    let mut link = LoopbackTransport::new();
    let slot = MacroSlot {
        macro_index: 0,
        play_mode: 1,
        loop_count: 2,
        steps: vec![
            MacroStep { code: 4, step_type: 0, state: 1, interval: 10 },
            MacroStep { code: 5, step_type: 0, state: 0, interval: 0 },
        ],
    };

    for packet in slot.write_packets(0).unwrap() {
        link.send(&packet).unwrap();
    }
    assert_eq!(link.sent.len(), 5);
    assert_eq!(link.sent[0].len(), 64);
    println!("ok: {} pacotes de {} bytes", link.sent.len(), link.sent[0].len());
}
