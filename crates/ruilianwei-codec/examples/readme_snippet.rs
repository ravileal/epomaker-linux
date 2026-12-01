use ruilianwei_codec::keymap::{KeyLayer, KeyMapping, Layer};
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

    // Keymap: uma tecla só manda a página de 14 que a contém.
    let mut layer = KeyLayer::new(Layer::Default);
    layer.set(0, KeyMapping::keyboard(0x04)).unwrap();
    let page = layer.set_slot_packet(0, KeyMapping::keyboard(0x05)).unwrap();
    link.send(&page).unwrap();
    assert_eq!(&link.sent.last().unwrap()[1..6], &[0x18, 0, 0, 0, 56]);
    println!("ok: tecla 0 trocada em uma página de 56 bytes");

    // Camada inteira: 10 páginas, a última com 24 bytes.
    let full = layer.write_packets();
    assert_eq!(full.len(), 10);
    assert_eq!(full[9].len(), 24);
    println!("ok: keymap completo em {} páginas", full.len());
}
