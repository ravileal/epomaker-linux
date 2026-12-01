//! `royuan-codec` — duas famílias (yc500 e gen2) que colidem em opcodes.
//!
//! As fixtures vêm do JavaScript do vendor citado nos testes da própria crate
//! (`app_v4/resources/app/dist/js/a44a7b2b.js` para yc500, `1ce4de03.js` para
//! gen2) e das linhas de `re/vendor/bundle.pretty.js` anotadas em cada encoder.

use royuan_codec::keymap::{
    decode_single_slot_gen2, encode_gen2_fn_page_vendor, encode_single_slot_gen2,
    encode_single_slot_yc500,
};
use royuan_codec::led::{decode_sledparam, encode_sledparam};
use royuan_codec::{
    checksum_bit7, checksum_bit8, frame::frame_with, ChecksumSlot, Family, KeySlot, KeymapPage,
    LayerKind, LedFlags, LedParam, Macro, MacroPage, MacroStep, Os, ReceiverStatus, Rgb, Speed,
};

use crate::{Harness, FamilyReport};

const YC500_LED: &[&str] = &[
    "app_v4/resources/app/dist/js/a44a7b2b.js (setLightSetting)",
    "docs/RE-MAP.md:137",
];
const GEN2_LED: &[&str] = &[
    "app_v4/resources/app/dist/js/1ce4de03.js (setLightSetting)",
    "docs/RE-MAP.md:137",
];
const KEYMAP: &[&str] = &["royuan-codec/src/keymap.rs:260-360 (layout documentado)"];
const MACRO: &[&str] = &["royuan-codec/src/macro_blob.rs:1-20 (layout documentado)"];
const FRAME: &[&str] = &["royuan-codec/src/frame.rs:14-64 (checksum do protocolo)"];

const IMPLEMENTED: &[&str] = &[
    "SET_KEYMATRIX.yc500",
    "SET_KEYMATRIX.gen2",
    "SET_FN.yc500",
    "SET_FN.gen2-vendor",
    "SET_MACRO.yc500",
    "SET_MACRO.gen2",
    "SET_LEDPARAM.yc500",
    "SET_LEDPARAM.gen2",
    "GET_LEDPARAM",
    "SET_SLEDPARAM",
    "GET_SLEDPARAM",
    "SINGLE_SLOT.yc500",
    "SINGLE_SLOT.gen2",
    "RECEIVER_STATUS",
    "KEY_SLOT",
    "CHECKSUM",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("royuan-codec", IMPLEMENTED);

    keymap_pages(&mut h);
    macros(&mut h);
    lighting(&mut h);
    single_slots(&mut h);
    status_and_slots(&mut h);
    checksums(&mut h);

    // Comandos que existem na tabela de opcodes mas não têm encoder/decoder
    // tipado nesta crate: o chamador teria de montar o frame à mão.
    for (cmd, why) in [
        ("GET_KEYMATRIX", "só o opcode (0x89/0x8A) existe; não há leitor tipado"),
        ("GET_FN", "só o opcode 0x90 existe; não há leitor tipado"),
        ("GET_MACRO", "só o opcode 0x8B existe; não há leitor tipado"),
        ("SET_PROFILE/GET_PROFILE", "opcode 0x05/0x04 (yc500) e 0x85/0x84; sem frame builder"),
        ("SET_DEBOUNCE/GET_DEBOUNCE", "opcode 0x11/0x91; offset do valor difere por família e não há encoder"),
        ("SET_SLEEPTIME/GET_SLEEPTIME", "opcode 0x12/0x92; sem encoder"),
        ("SET_KBOPTION/GET_KBOPTION", "bitfield yc500 vs campos gen2; sem encoder"),
        ("SET_USERPIC/GET_USERPIC", "opcode 0x0C/0x8C; payload de imagem não modelado"),
        ("SET_AUTOOS/GET_AUTOOS", "opcode 0x17/0x97; sem encoder"),
        ("IDENTIFY", "opcode 0x8F; sem resposta interpretada"),
        ("GET_REVISION", "opcode 0x80; gen2 responde zeros no cabo"),
        ("RESET_MOUSE", "opcode 0x02/0x01; sem frame builder"),
        ("SET/GET_REPORT_RATE", "0x03/0x83 só no gen2; sem encoder"),
    ] {
        h.gap(cmd, why);
    }

    h.finish()
}

fn keymap_pages(h: &mut Harness) {
    let payload = [0xAAu8; 56];

    // yc500: [0x09, profile, 0xF8, 1, page, 0, 0, ck] + 56 bytes.
    let yc500 = KeymapPage::yc500(LayerKind::Base, 0, 0, &payload)
        .encode()
        .expect("yc500 page");
    let mut expected = vec![0x09, 0x00, 0xF8, 0x01, 0x00, 0x00, 0x00, 0xFD];
    expected.extend_from_slice(&payload);
    let decoded = KeymapPage::decode(Family::Yc500, &yc500).expect("decode yc500");
    h.exact(
        "SET_KEYMATRIX.yc500",
        KEYMAP,
        &expected,
        &yc500,
        decoded.page == 0 && decoded.payload == payload && decoded.layer == LayerKind::Base,
        "página 0 do keymap yc500, 56 bytes em 8",
    );

    // gen2: [0x0A, profile, 0xFF, page, len, last, os, ck].
    let gen2 = KeymapPage::gen2(0, 0, Os::Win, false, &payload)
        .encode()
        .expect("gen2 page");
    let mut expected = vec![0x0A, 0x00, 0xFF, 0x00, 0x38, 0x00, 0x00, 0xBE];
    expected.extend_from_slice(&payload);
    let decoded = KeymapPage::decode(Family::Gen2, &gen2).expect("decode gen2");
    h.exact(
        "SET_KEYMATRIX.gen2",
        KEYMAP,
        &expected,
        &gen2,
        !decoded.last && decoded.os == Os::Win && decoded.payload == payload,
        "página 0 do keymap gen2, comprimento em 4",
    );

    // Fn layer yc500 uses opcode 0x10, same body.
    let fny = KeymapPage::yc500(LayerKind::Fn, 0, 0, &payload)
        .encode()
        .expect("yc500 fn page");
    let mut expected = vec![0x10, 0x00, 0xF8, 0x01, 0x00, 0x00, 0x00, 0xF6];
    expected.extend_from_slice(&payload);
    let decoded = KeymapPage::decode(Family::Yc500, &fny).expect("decode fn");
    h.exact(
        "SET_FN.yc500",
        KEYMAP,
        &expected,
        &fny,
        decoded.layer == LayerKind::Fn && decoded.payload == payload,
        "camada Fn yc500 muda só o opcode para 0x10",
    );

    // The vendor's own Fn page shifts the 0xFF sentinel to byte 3.
    let fnv = encode_gen2_fn_page_vendor(0, 0, false, &payload).expect("vendor fn page");
    let mut expected = vec![0x10, 0x00, 0x00, 0xFF, 0x00, 0x38, 0x00, 0xB8];
    expected.extend_from_slice(&payload);
    h.exact(
        "SET_FN.gen2-vendor",
        KEYMAP,
        &expected,
        &fnv,
        fnv[1] == 0 && fnv[3] == 0xFF && fnv[5] == 56,
        "forma do módulo Fn do vendor: 0x10, sentinela em 3",
    );
}

fn macros(h: &mut Harness) {
    let payload = vec![0xAAu8; 56];
    let page = MacroPage {
        family: Family::Yc500,
        slot: 2,
        page: 0,
        last: false,
        payload: payload.clone(),
    };
    let frame = page.encode().expect("macro yc500");
    let mut expected = vec![0x16, 0x02, 0x00, 0x38, 0x00, 0x00, 0x00, 0xAF];
    expected.extend_from_slice(&payload);
    let decoded = MacroPage::decode(Family::Yc500, &frame).expect("decode macro yc500");
    h.exact(
        "SET_MACRO.yc500",
        MACRO,
        &expected,
        &frame,
        decoded.slot == 2 && decoded.payload == payload && !decoded.last,
        "página 0 do slot 2 de macro, opcode 0x16",
    );

    let page = MacroPage {
        family: Family::Gen2,
        slot: 2,
        page: 0,
        last: false,
        payload: payload.clone(),
    };
    let frame = page.encode().expect("macro gen2");
    let mut expected = vec![0x0B, 0x02, 0x00, 0x38, 0x00, 0x00, 0x00, 0xBA];
    expected.extend_from_slice(&payload);
    let decoded = MacroPage::decode(Family::Gen2, &frame).expect("decode macro gen2");
    h.exact(
        "SET_MACRO.gen2",
        MACRO,
        &expected,
        &frame,
        decoded.slot == 2 && decoded.payload == payload,
        "mesmo corpo, opcode 0x0B no gen2",
    );

    // Blob semantics: repeat + key down/up survive a round-trip.
    let mac = Macro::new(
        1,
        vec![
            MacroStep::Key { code: 0x04, down: true, delay_ms: 0 },
            MacroStep::Key { code: 0x04, down: false, delay_ms: 10 },
        ],
    );
    let blob = mac.encode_padded().expect("macro blob");
    let back = Macro::decode(&blob).expect("decode blob");
    let ok = back == mac && blob[..2] == [1, 0];
    h.record(
        "SET_MACRO.blob",
        &["royuan-codec/src/macro_blob.rs:60-120 (layout do blob)"],
        blob.len() == 256 && blob[..2] == [1, 0],
        ok,
        "blob de 256 bytes: repetição u16 LE e passos de tecla",
    );
}

fn lighting(h: &mut Harness) {
    let param = LedParam::new(
        1,
        Speed::from_host(0).expect("speed"),
        4,
        0,
        LedFlags::Fixed,
        Rgb::WHITE,
    );

    let frame = param.encode_set(Family::Yc500).expect("led yc500");
    let expected = [0x07, 0x01, 0x05, 0x04, 0x07, 0xFA, 0xFA, 0xFA, 0xF9];
    let decoded = LedParam::decode(Family::Yc500, &frame).expect("decode led yc500");
    h.exact(
        "SET_LEDPARAM.yc500",
        YC500_LED,
        &expected,
        &frame,
        decoded == param,
        "branco fixo, brilho 4; velocidade invertida (5)",
    );

    let frame = param.encode_set(Family::Gen2).expect("led gen2");
    let expected = [0x07, 0x01, 0x04, 0x04, 0x07, 0xFA, 0xFA, 0xFA, 0xFA];
    let decoded = LedParam::decode(Family::Gen2, &frame).expect("decode led gen2");
    h.exact(
        "SET_LEDPARAM.gen2",
        GEN2_LED,
        &expected,
        &frame,
        decoded == param,
        "mesmo estado, velocidade não invertida (4)",
    );

    // GET is a bare opcode; the reply uses the same field layout.
    let request = LedParam::request(Family::Yc500);
    let mut reply = [0u8; 64];
    reply[..9].copy_from_slice(&[0x87, 0x01, 0x05, 0x04, 0x07, 0xFA, 0xFA, 0xFA, 0]);
    let decoded = LedParam::decode(Family::Yc500, &reply).expect("decode get led");
    h.exact(
        "GET_LEDPARAM",
        YC500_LED,
        &[0x87],
        &request,
        decoded == param,
        "pedido é só 0x87; a resposta repete o layout do SET",
    );

    let frame = encode_sledparam(Family::Yc500, 1, 2, 3, 0, LedFlags::Fixed, Rgb::WHITE);
    let expected = [0x08, 0x01, 0x02, 0x03, 0x07, 0xFA, 0xFA, 0xFA, 0xFC];
    let mut reply = frame;
    reply[0] = 0x88;
    let decoded = decode_sledparam(Family::Yc500, &reply).expect("decode sled");
    h.exact(
        "SET_SLEDPARAM",
        YC500_LED,
        &expected,
        &frame,
        decoded.0 == 1 && decoded.1 == 2 && decoded.2 == 3 && decoded.5 == Rgb::WHITE,
        "edge light: mesma estrutura, velocidade literal",
    );
    h.exact(
        "GET_SLEDPARAM",
        YC500_LED,
        &[0x88],
        &frame_with(Family::Yc500.sledparam_get(), &[]),
        decoded.0 == 1,
        "pedido de leitura do edge light é o opcode 0x88",
    );
}

fn single_slots(h: &mut Harness) {
    let value = KeySlot::Hid { usage: 0x04 };
    let frame = encode_single_slot_yc500(LayerKind::Base, 0, 5, value).expect("yc500 slot");
    let mut expected = vec![0x13, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0xE7];
    expected.extend_from_slice(&[0x00, 0x00, 0x04, 0x00]);
    let decoded = KeySlot::decode([frame[8], frame[9], frame[10], frame[11]]);
    h.exact(
        "SINGLE_SLOT.yc500",
        KEYMAP,
        &expected,
        &frame,
        decoded == value,
        "escrita de um slot: [profile, slot, …], valor em 8..12",
    );

    let frame = encode_single_slot_gen2(0, 5, Os::Win, true, value).expect("gen2 slot");
    let mut expected = vec![0x0A, 0x00, 0x05, 0x00, 0x00, 0x01, 0x00, 0xEF];
    expected.extend_from_slice(&[0x00, 0x00, 0x04, 0x00]);
    let (profile, slot, os, apply, decoded) =
        decode_single_slot_gen2(&frame).expect("decode gen2 slot");
    h.exact(
        "SINGLE_SLOT.gen2",
        KEYMAP,
        &expected,
        &frame,
        profile == 0 && slot == 5 && os == Os::Win && apply && decoded == value,
        "gen2: apply em 5, os em 6, valor em 8..12",
    );
}

fn status_and_slots(h: &mut Harness) {
    let reply = [1u8, 85, 60, 0, 0, 1, 2, 0, 1];
    let status = ReceiverStatus::decode(&reply).expect("status");
    h.record(
        "RECEIVER_STATUS",
        &["royuan-codec/src/receiver.rs:1-45 (layout do status 0xF7)"],
        status.reply_pending && status.keyboard_battery == 85 && status.mouse_battery == 60,
        status.keyboard_online
            && status.mouse_online
            && status.accepts_relay
            && !status.rf_boot
            && status.target == Some(royuan_codec::RelayTarget::Mouse),
        "status do receptor: baterias, online, alvo",
    );

    let cases = [
        (KeySlot::Consumer { usage: 0x00E9 }, [0x03, 0x00, 0xE9, 0x00]),
        (KeySlot::Macro { mode: royuan_codec::MacroMode::Repeat, index: 7 }, [0x09, 0x00, 0x07, 0x00]),
        (KeySlot::Special(royuan_codec::Special::Fn), [0x0A, 0x01, 0x00, 0x00]),
        (KeySlot::MouseButton { button: 1 }, [0x01, 0x01, 0x00, 0x00]),
    ];
    let mut ok = true;
    for (slot, bytes) in cases {
        ok &= slot.encode() == bytes && KeySlot::decode(bytes) == slot;
    }
    h.record(
        "KEY_SLOT",
        &["royuan-codec/src/keymap.rs:130-190 (tags de slot)"],
        ok,
        ok,
        "quatro tags de slot codificam e decodificam de volta",
    );
}

fn checksums(h: &mut Harness) {
    let mut frame = [0u8; 64];
    frame[0] = 0x8F;
    frame[1] = 0x11;
    frame[7] = 0x01;
    let sealed = royuan_codec::frame::seal(frame_with(0x8F, &[0x11]), ChecksumSlot::Byte7);
    h.record(
        "CHECKSUM",
        FRAME,
        checksum_bit7(&frame) == 0x5F
            && checksum_bit8(&frame) == 0x5E
            && sealed[7] == 0x5F,
        royuan_codec::frame::verify(&sealed, ChecksumSlot::Byte7).is_ok(),
        "bit7 cobre 0..6; bit8 cobre 0..7 e vale no SET_LEDPARAM",
    );
}
