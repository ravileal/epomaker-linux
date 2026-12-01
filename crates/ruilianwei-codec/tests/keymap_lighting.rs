//! Keymap, iluminação e perfil pela [`Transport`], sem hardware.
//!
//! Cada fixture vem de uma linha do SDK recuperado
//! (`re/vendor/hid-manager.pretty.js`), citada no comentário do teste.

use ruilianwei_codec::frame::{Command, Error, Response};
use ruilianwei_codec::keymap::{
    KeyLayer, KeyMapping, Layer, LayerAssembler, KEY_LEN, PAGES,
};
use ruilianwei_codec::lighting::{
    custom_number_request, decode_custom_number, Color, CustomAssembler, CustomIndex, CustomLayer,
    Effect, LightingList, Side,
};
use ruilianwei_codec::profile::{self, ProfileSource};
use ruilianwei_codec::transport::{LoopbackTransport, Transport};

fn blank(len: u8) -> Vec<u8> {
    let mut buf = vec![0u8; 63];
    buf[4] = len;
    buf
}

/// Transforma um pacote de escrita na resposta de leitura correspondente.
///
/// O firmware ecoa `[1] = 0x80 | camada` na leitura ([SDK] 2263-2264) e recebe
/// o índice cru na escrita ([SDK] 2505); o resto do pacote é idêntico.
fn read_reply(layer: Layer, page: &KeyLayer, number: u16) -> Vec<u8> {
    let packet = page.write_page(number).unwrap();
    let mut buf = packet.as_slice().to_vec();
    buf[1] = layer.read_sub();
    buf
}

#[test]
fn keymap_completo_ida_e_volta_pela_transport() {
    // Blob de 528 bytes montado como `_buildAllKeyData` ([SDK] 2474-2496):
    // `r[4*n] = code1`, `r[4*n+1] = hidCode`.
    let mut original = KeyLayer::new(Layer::Default);
    original.set(0, KeyMapping::keyboard(0x04)).unwrap(); // A
    original.set(22, KeyMapping::keyboard(0x05)).unwrap(); // B, linha 1 coluna 0
    original.set(23, KeyMapping::advanced_key(5)).unwrap(); // avançada do slot 5
    original.set(131, KeyMapping::mouse(0x01, 0x00)).unwrap(); // último índice

    let mut link = LoopbackTransport::new();
    for page in 0..PAGES as u16 {
        link.push_response(read_reply(Layer::Default, &original, page));
    }

    // 1. Pedido de leitura: `[0]=24, [1]=128` ([SDK] 2242).
    link.send(&original.read_request()).unwrap();
    let sent = link.last_sent().unwrap();
    assert_eq!(sent.len(), 64); // report ID 1 + 63
    assert_eq!(&sent[..3], &[1, 0x18, 128]);

    // 2. O dispositivo devolve 10 páginas; a última tem 24 bytes (6 teclas).
    let mut assembler = LayerAssembler::new(Layer::Default);
    let mut buf = [0u8; 64];
    let mut sizes = Vec::new();
    for _ in 0..PAGES {
        let got = link.read_feature_report(&mut buf).unwrap();
        assert!(assembler.push(&buf[..got]));
        sizes.push(buf[4]);
    }
    assert_eq!(&sizes[..9], &[56; 9]);
    assert_eq!(sizes[9], 24);
    assert!(assembler.is_complete());
    assert_eq!(assembler.into_layer(), original);

    // 3. Escrita de volta: 10 páginas, `[1]=0` ([SDK] 2505).
    let mut link = LoopbackTransport::new();
    let packets = original.write_packets();
    assert_eq!(packets.len(), PAGES);
    for packet in &packets {
        link.send(packet).unwrap();
    }
    assert_eq!(link.sent.len(), PAGES);
    assert_eq!(&link.sent[0][..6], &[1, 0x18, 0, 0, 0, 56]);
    assert_eq!(&link.sent[9][..6], &[1, 0x18, 0, 0, 9, 24]);

    // 4. Escrita de uma tecla: só a página que a contém.
    let mut link = LoopbackTransport::new();
    link.send(&original.set_slot_packet(23, KeyMapping::keyboard(0x06)).unwrap())
        .unwrap();
    assert_eq!(link.sent.len(), 1);
    assert_eq!(&link.sent[0][..6], &[1, 0x18, 0, 0, 1, 56]);
    // Tecla 23 → offset (23 - 14) * 4 = 36 na página 1; payload começa em [6]
    // porque [0] é o report ID.
    assert_eq!(&link.sent[0][6 + 36..6 + 40], &[0x00, 0x06, 0x00, 0x00]);
}

#[test]
fn keymap_fora_da_matriz_e_recusado_antes_de_sair() {
    let mut layer = KeyLayer::new(Layer::Fn);
    assert_eq!(
        layer.set(132, KeyMapping::keyboard(0x04)),
        Err(Error::KeyIndexOutOfRange { got: 132, max: 131 })
    );
    assert_eq!(
        layer.set_slot_packet(132, KeyMapping::keyboard(0x04)),
        Err(Error::KeyIndexOutOfRange { got: 132, max: 131 })
    );
    // Nada é enviado quando o índice é inválido: o erro acontece no codec.
    let mut link = LoopbackTransport::new();
    if let Ok(packet) = layer.set_slot_packet(132, KeyMapping::keyboard(0x04)) {
        link.send(&packet).unwrap();
    }
    assert!(link.sent.is_empty());
    assert_eq!(Command::Keymap as u8, 0x18);
}

#[test]
fn efeito_de_iluminacao_pela_transport() {
    // [SDK] 740 — ordem dos campos de `setConfig`.
    let effect = Effect {
        mode: 10, // custom
        brightness: 2,
        speed: 1,
        foreground: Color::new(0, 255, 0),
        background: Color::new(0, 0, 32),
        direction: 3,
        full_color: 0,
        power: 0,
        timer: 5,
    };
    let mut link = LoopbackTransport::new();
    link.send(&effect.write_packet(Side::Main)).unwrap();
    let sent = link.last_sent().unwrap();
    assert_eq!(&sent[..6], &[1, 0x07, 0x00, 0x00, 0x00, 14]);
    assert_eq!(
        &sent[6..19],
        &[10, 2, 1, 0, 255, 0, 0, 0, 32, 3, 0, 0, 5]
    );

    // Leitura do efeito: `[1]=1`, 12 campos de volta ([SDK] 710-733).
    let mut reply = blank(12);
    reply[0] = 0x07;
    reply[1] = 1;
    reply[5..17].copy_from_slice(&[10, 2, 1, 0, 255, 0, 0, 0, 32, 3, 0, 0]);
    link.push_response(reply);
    let raw = link.query(&Effect::read_request(Side::Main)).unwrap();
    assert_eq!(&link.sent.last().unwrap()[..3], &[1, 0x07, 1]);
    let parsed = Response::parse(&raw).unwrap();
    let read_back = Effect::decode(parsed.payload()).unwrap();
    assert_eq!(read_back.mode, 10);
    assert_eq!(read_back.foreground, Color::new(0, 255, 0));
    assert_eq!(read_back.background, Color::new(0, 0, 32));
    assert_eq!(read_back.timer, 0); // a leitura não devolve o timer
}

#[test]
fn lista_de_efeitos_separa_modos_dos_tetos() {
    // [SDK] 697-702 — `i.slice(0, r - 4)` e os dois últimos bytes.
    let mut reply = blank(8);
    reply[0] = 0x0A;
    reply[1] = 1;
    reply[5..13].copy_from_slice(&[1, 2, 3, 10, 0, 0, 3, 4]);
    let mut link = LoopbackTransport::new();
    link.push_response(reply);
    let raw = link.query(&LightingList::read_request(Side::Main)).unwrap();
    let list = LightingList::decode(Side::Main, Response::parse(&raw).unwrap().payload()).unwrap();
    assert_eq!(list.modes, vec![1, 2, 3, 10]);
    assert_eq!(list.max_brightness, 4);
    assert_eq!(list.max_speed, 3);
    assert_eq!(&link.sent.last().unwrap()[..3], &[1, 0x0A, 1]);
}

#[test]
fn camada_custom_paginada_pela_transport() {
    // [SDK] 798 — `r[4] = 54`, dados a partir de `[5]`, 8 páginas.
    let mut layer = CustomLayer::new(CustomIndex::First);
    layer.set(0, Color::new(255, 0, 0)).unwrap();
    layer.set(17, Color::new(0, 0, 255)).unwrap(); // fecha a página 0
    layer.set(18, Color::new(0, 255, 0)).unwrap(); // abre a página 1
    layer.set(131, Color::new(1, 2, 3)).unwrap(); // última tecla

    let mut link = LoopbackTransport::new();
    for packet in layer.write_packets() {
        link.send(&packet).unwrap();
    }
    assert_eq!(link.sent.len(), 8);
    assert_eq!(&link.sent[0][..6], &[1, 0x09, 0, 0, 0, 54]);
    assert_eq!(&link.sent[0][6..12], &[255, 0, 0, 0, 0, 0]);
    assert_eq!(&link.sent[0][6 + 51..6 + 54], &[0, 0, 255]); // tecla 17
    assert_eq!(&link.sent[1][6..9], &[0, 255, 0]); // tecla 18
    assert_eq!(link.sent[7][5], 54); // última página cheia de zeros
    assert_eq!(&link.sent[7][6 + 15..6 + 18], &[1, 2, 3]); // tecla 131 = 7*18 + 5

    // Leitura: `[1]=128` e remontagem em `índice = 18 * página + e` ([SDK] 761-777).
    let mut link = LoopbackTransport::new();
    for page in 0..8u8 {
        let mut reply = blank(54);
        reply[0] = 0x09;
        reply[1] = 128;
        reply[3] = page;
        let start = page as usize * 54;
        let end = (start + 54).min(396);
        reply[5..5 + (end - start)].copy_from_slice(&layer.raw()[start..end]);
        link.push_response(reply);
    }
    link.send(&layer.read_request()).unwrap();
    assert_eq!(&link.last_sent().unwrap()[..3], &[1, 0x09, 128]);
    let mut assembler = CustomAssembler::new(CustomIndex::First);
    let mut buf = [0u8; 64];
    for _ in 0..8 {
        let got = link.read_feature_report(&mut buf).unwrap();
        assert!(assembler.push(&buf[..got]));
    }
    assert!(assembler.is_complete());
    assert_eq!(assembler.into_layer(), layer);
    assert_eq!(layer.get(131).unwrap(), Color::new(1, 2, 3));
}

#[test]
fn numero_da_camada_custom_pela_transport() {
    let mut reply = blank(1);
    reply[0] = 0x09;
    reply[1] = 1; // camada 1 em uso
    let mut link = LoopbackTransport::new();
    link.push_response(reply);
    let raw = link.query(&custom_number_request()).unwrap();
    assert_eq!(&link.sent.last().unwrap()[..3], &[1, 0x09, 32]);
    assert_eq!(decode_custom_number(&raw).unwrap(), CustomIndex::Second);
}

#[test]
fn perfil_consulta_e_troca_pela_transport() {
    // [SDK] 1566 e 1622 — `t[5] = 17` consulta, `n[5] = 18, n[6] = índice` troca.
    let mut link = LoopbackTransport::new();
    link.send(&profile::query_request()).unwrap();
    // `[5]` do pacote = `[6]` do report de 64 bytes; `[5]` é o comprimento.
    assert_eq!(&link.last_sent().unwrap()[..8], &[1, 0x21, 0, 0, 0, 0, 0x11, 0]);

    link.send(&profile::set_request(3).unwrap()).unwrap();
    assert_eq!(&link.last_sent().unwrap()[..9], &[1, 0x21, 0, 0, 0, 0, 0x12, 3, 0]);

    // O firmware responde por notificação ([SDK] 117-131), fora do matcher.
    let mut reply = blank(2);
    reply[0] = 0x21;
    reply[5] = 0x12;
    reply[6] = 3;
    let parsed = profile::decode(&reply).unwrap();
    assert_eq!(parsed.index, 3);
    assert_eq!(parsed.source, ProfileSource::SetEcho);
    assert!(profile::set_request(4).is_err());
}

#[test]
fn comandos_novos_tem_byte_estavel_e_round_trip_na_fixture() {
    assert_eq!(Command::SideLightList as u8, 0x02);
    assert_eq!(Command::LightingEffect as u8, 0x07);
    assert_eq!(Command::SideLightEffect as u8, 0x08);
    assert_eq!(Command::CustomLighting as u8, 0x09);
    assert_eq!(Command::LightingList as u8, 0x0A);
    assert_eq!(Command::Keymap as u8, 0x18);
    for raw in [0x02, 0x07, 0x08, 0x09, 0x0A, 0x18] {
        assert_eq!(Command::from_u8(raw).map(|c| c as u8), Some(raw));
    }

    // Fixture de 4 bytes: tecla macro 7 com HID de A, e o mesmo ida e volta.
    let key = KeyMapping::raw(16, 0x04, 7, 0);
    let mut layer = KeyLayer::new(Layer::Default);
    layer.set(0, key).unwrap();
    assert_eq!(&layer.raw()[..KEY_LEN], &[16, 0x04, 7, 0]);
    assert_eq!(layer.get(0).unwrap(), key);
}
