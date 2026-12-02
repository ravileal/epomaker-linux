//! `royuan-codec` — duas famílias (yc500 e gen2) que colidem em opcodes.
//!
//! As fixtures vêm do JavaScript do vendor citado nos testes da própria crate
//! (`app_v4/resources/app/dist/js/a44a7b2b.js` para yc500, `1ce4de03.js` para
//! gen2) e das linhas de `re/vendor/bundle.pretty.js` anotadas em cada encoder.

use royuan_codec::config::{
    decode_auto_os, decode_revision, encode_reset, encode_revision, encode_set_auto_os,
    encode_set_debounce, encode_set_kboption, encode_set_profile, encode_set_report_rate,
    encode_set_sleeptime,
};
use royuan_codec::fn_layer::{encode_fn_page, fn_read_frames, FnLayer};
use royuan_codec::keymap::{
    decode_single_slot_gen2, encode_gen2_fn_page_vendor, encode_single_slot_gen2,
    encode_single_slot_yc500,
};
use royuan_codec::led::{decode_sledparam, encode_sledparam};
use royuan_codec::macro_blob::{
    encode_macro_read, join_macro_pages, macro_page_is_terminal, Macro, MacroStep,
};
use royuan_codec::read::{
    decode_debounce, decode_profile, join_matrix, keymap_page_frame, DeviceInfo, Framing, KbOption,
    MatrixPage, ReportRate, SleepTime, Target,
};
use royuan_codec::userpic::{
    encode_userpic_read, image_bytes, join_userpic_pages, join_userpic_read, userpic_pages,
    validate_image, UserPicPage, USERPIC_GEN2_BYTES, USERPIC_PAGES, USERPIC_YC500_BYTES,
};
use royuan_codec::{
    checksum_bit7, checksum_bit8, frame::frame_with, ChecksumSlot, Family, KeySlot, KeymapPage,
    LayerKind, LedFlags, LedParam, MacroPage, Os, ReceiverStatus, Rgb, Speed,
};

use crate::{FamilyReport, Harness};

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

// Cite each vendor shape by the line the reader can open. gen2 comes from the
// base class the HE65 V2 inherits; yc500 from its older base plus the app bundle.
const BASE_LINE_120: &str = "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:120-126 (reset)";
const BASE_LINE_128: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:128-135 (getUSBVersion)";
const BASE_LINE_137: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:137-144 (getRFVersion)";
const BASE_LINE_167: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:167-171 (setCurrentProfile)";
const BASE_LINE_171: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:171-176 (getCurrentProfile)";
const BASE_LINE_179: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:179-180 (setDeBounce)";
const BASE_LINE_181: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:181-186 (getDeBounce)";
const BASE_LINE_187: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:187-196 (setSleepTime)";
const BASE_LINE_199: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:199-214 (getSleepTime)";
const BASE_LINE_566: &str = "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:566-573 (getMacro)";
const BASE_LINE_643: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:643-653 (_getKeyMatrix)";
const BASE_LINE_1230: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1230-1233 (setKBOption)";
const BASE_LINE_1237: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1234-1263 (getKBOption)";
const BASE_LINE_1338: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1338-1345 (_getFnKeyMatrix)";
const BASE_LINE_1407: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1382-1409 (setReportRate)";
const BASE_LINE_1410: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1410-1431 (getReportRate)";
const BASE_LINE_1432: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:1432-1443 (setAutoOsen/getAutoOsen)";
const BASE_LINE_216: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:216-225 (_setLightPic, 0x0C)";
const BASE_LINE_238: &str =
    "re/analysis/he65v2/js/raw/base_1ce4de03.pretty.js:238-248 (_getLightPic, 0x8C)";

const YCBASE_LINE_37: &str =
    "re/analysis/he65v2/js/raw/yc500_a44a7b2b.pretty.js:37-47 (setSleepTime)";
const YCBASE_LINE_170: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:169-170 (setDeBounce)";
const YCBASE_LINE_171: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:171-174 (getDeBounce)";
const YCBASE_LINE_286: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:283-287 (setCurrentProfile)";
const YCBASE_LINE_302: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:302-311 (_getFnKeyMatrix)";
const YCBASE_LINE_416: &str = "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:416-419 (reset)";
const YCBASE_LINE_177: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:177-188 (_setLightPic, 0x0C)";
const YCBASE_LINE_202: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:202-211 (_getLightPic, 0x8C)";
const YCBASE_LINE_318: &str =
    "re/analysis/he65v2/js/raw/ycbase_f756a515.pretty.js:318-319 (setKBOption = async t => !1; getKBOption vazio)";

/// The C++ implementation of the same upload, once the report ID is discounted.
const OPENRGB_USERPIC: &str = "https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/RoyuanKeyboardController/RoyuanKeyboardController.cpp:445-490 (SetUserPic: 7 quadros, 0x0C, 0xFF, len 56/42 + hi 1)";
/// This repository's protocol notes: the two headers and the totals 384/378.
const PROTOCOL_USERPIC: &str =
    "re/analysis/he65v2/web/_src/PROTOCOL.md:567-593 (SET_USERPIC por família; GET não reflete a escrita)";

const IMPLEMENTED: &[&str] = &[
    "SET_KEYMATRIX.yc500",
    "SET_KEYMATRIX.gen2",
    "SET_FN.yc500",
    "SET_FN.gen2-vendor",
    "SET_MACRO.yc500",
    "SET_MACRO.gen2",
    "SET_MACRO.blob",
    "SET_LEDPARAM.yc500",
    "SET_LEDPARAM.gen2",
    "GET_LEDPARAM",
    "SET_SLEDPARAM",
    "GET_SLEDPARAM",
    "SET_USERPIC/GET_USERPIC",
    "SINGLE_SLOT.yc500",
    "SINGLE_SLOT.gen2",
    "RECEIVER_STATUS",
    "KEY_SLOT",
    "CHECKSUM",
    "IDENTIFY",
    "GET_KEYMATRIX",
    "GET_FN.gen2",
    "GET_FN.yc500",
    "GET_MACRO",
    "GET_PROFILE",
    "SET_PROFILE.gen2",
    "SET_PROFILE.yc500",
    "GET_DEBOUNCE.gen2",
    "GET_DEBOUNCE.yc500",
    "SET_DEBOUNCE.gen2",
    "SET_DEBOUNCE.yc500",
    "GET_KBOPTION",
    "SET_KBOPTION.gen2",
    "GET_SLEEPTIME",
    "SET_SLEEPTIME.gen2",
    "SET_SLEEPTIME.yc500",
    "GET_REPORT",
    "SET_REPORT.gen2",
    "GET_REVISION",
    "AUTOOS",
    "RESET",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("royuan-codec", IMPLEMENTED);

    keymap_pages(&mut h);
    macros(&mut h);
    lighting(&mut h);
    single_slots(&mut h);
    status_and_slots(&mut h);
    checksums(&mut h);
    hardware_identity(&mut h);
    keymap_read(&mut h);
    fn_read(&mut h);
    macro_read(&mut h);
    settings(&mut h);
    revision_and_reset(&mut h);
    userpic(&mut h);

    // A única lacuna que sobra é do próprio vendor: a base yc500 anula o
    // comando. O vetor abaixo prova a recusa tipada em vez de inventar bytes,
    // então ela é *encerrada*, não aberta.
    h.closed(
        "SET_KBOPTION.yc500",
        "o vendor não implementa: setKBOption = async t => !1 e getKBOption vazio \
         (ycbase_f756a515.pretty.js:318-319); a crate recusa com Error::Layout em vez de \
         inventar um layout que essa família nunca lê",
    );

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
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 0,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 10,
            },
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

    // A resposta real da HE65 V2 ao `0x87` (captura de 2026-11-30):
    // `87 04 02 04 08 ff ff ff` — modo 4 (onda), velocidade 2, brilho 4,
    // option 0, flags 8 (arco-íris), RGB branco.
    let mut measured = [0u8; 64];
    measured[..8].copy_from_slice(&[0x87, 0x04, 0x02, 0x04, 0x08, 0xFF, 0xFF, 0xFF]);
    let measured_param =
        LedParam::decode(Family::Gen2, &measured).expect("resposta medida do 0x87");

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
        decoded == param
            && measured_param.mode == 4
            && measured_param.speed.host() == 2
            && measured_param.brightness == 4
            && measured_param.option == 0
            && measured_param.flags == LedFlags::Rainbow
            && measured_param.rgb == Rgb::WHITE,
        "pedido é só 0x87; a resposta medida (87 04 02 04 08 ff ff ff) decodifica modo/velocidade/brilho/flags/RGB",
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
        (
            KeySlot::Consumer { usage: 0x00E9 },
            [0x03, 0x00, 0xE9, 0x00],
        ),
        (
            KeySlot::Macro {
                mode: royuan_codec::MacroMode::Repeat,
                index: 7,
            },
            [0x09, 0x00, 0x07, 0x00],
        ),
        (
            KeySlot::Special(royuan_codec::Special::Fn),
            [0x0A, 0x01, 0x00, 0x00],
        ),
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
        checksum_bit7(&frame) == 0x5F && checksum_bit8(&frame) == 0x5E && sealed[7] == 0x5F,
        royuan_codec::frame::verify(&sealed, ChecksumSlot::Byte7).is_ok(),
        "bit7 cobre 0..6; bit8 cobre 0..7 e vale no SET_LEDPARAM",
    );
}

// ---------------------------------------------------------------------------
// Hardware-measured shapes
// ---------------------------------------------------------------------------

/// `0x8F` — the one read the HE65 V2 actually answers, in its real bytes.
///
/// Capture (`2026-11-30`, gen2 `3151:5030`): `8f 59 0d 00 00 00 00 09 04` —
/// echo, device ID LE32 at bytes 1..4 = `0x0D59` = 3417 (the HE65 V2's
/// `productNum`), connection mode 0, device type 0, firmware 4.9.
fn hardware_identity(h: &mut Harness) {
    let request = royuan_codec::read::encode_device_info(Framing::Classic).expect("identify");
    let reply = [0x8Fu8, 0x59, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x09, 0x04];
    let info = DeviceInfo::decode(&reply).expect("measured identify reply decodes");
    h.exact(
        "IDENTIFY",
        &[BASE_LINE_128],
        &[0x8F, 0, 0, 0, 0, 0, 0, 0x70],
        &request,
        info.device_id == 0x0D59
            && info.device_id == 3417
            && info.firmware_major == 4
            && info.firmware_minor == 9
            && info.firmware_code() == 0x0409,
        "deviceID LE32 em 1..4 = 0x0D59; firmware 4.9; eco em 0",
    );
}

/// `GET_KEYMATRIX` — the vendor page frame with the `son` byte.
fn keymap_read(h: &mut Harness) {
    // `8a <profile> ff <page> <son> 00 00 <ck>` (`643-653`); son = 2 is the
    // third magnetic sub-profile of the layer.
    let target = Target::for_son_profile(0, 2);
    let frame = keymap_page_frame(target, 0).expect("page 0");

    let mut joined_ok = true;
    let mut pages = Vec::new();
    for page in 0..8u8 {
        let mut reply = [0u8; 64];
        reply[0] = page;
        reply[1] = 0xA0 + page;
        pages.push(MatrixPage::decode(page, &reply).expect("matrix page"));
    }
    let image = join_matrix(&pages).expect("join eight pages");
    joined_ok &= image.len() == 512 && image[7 * 64] == 7 && image[7 * 64 + 1] == 0xA7;

    h.exact(
        "GET_KEYMATRIX",
        &[BASE_LINE_643],
        &[0x8A, 0x00, 0xFF, 0x00, 0x02, 0, 0, 0x74],
        &frame,
        joined_ok && frame[3] == 0 && frame[4] == 2,
        "oito páginas de 64 bytes, son em 4; o conjunto remonta 512 bytes",
    );
}

/// `GET_FN` — gen2 and yc500 disagree on the header, so both get a vector.
fn fn_read(h: &mut Harness) {
    let mut replies = Vec::new();
    for page in 0..8u8 {
        let mut reply = [0u8; 64];
        reply[0] = page;
        reply[1] = 0xA0 + page;
        replies.push(reply);
    }
    let refs: Vec<&[u8]> = replies.iter().map(|r| &r[..]).collect();
    let layer = FnLayer::decode(Family::Gen2, 0, Os::Win, &refs).expect("eight fn pages");
    let pages = fn_read_frames(Family::Gen2, 0, Os::Win).expect("fn frames");

    let gen2 = encode_fn_page(Family::Gen2, 0, Os::Win, 0, Framing::Classic).expect("fn gen2");
    h.exact(
        "GET_FN.gen2",
        &[BASE_LINE_1338],
        &[0x90, 0x00, 0x00, 0xFF, 0x00, 0, 0, 0x70],
        &gen2,
        layer.answered() && layer.image.len() == 512 && layer.echoed_pages == 0 && pages[7][4] == 7,
        "gen2: [os, perfil, 0xFF, página]; oito páginas viram 512 bytes",
    );

    let yc500 = encode_fn_page(Family::Yc500, 0, Os::Mac, 0, Framing::Classic).expect("fn yc500");
    h.exact(
        "GET_FN.yc500",
        &[YCBASE_LINE_302],
        &[0x90, 0x00, 0x00, 0, 0, 0, 0, 0x6F],
        &yc500,
        yc500[1] == 0 && yc500[2] == 0 && yc500[3] == 0,
        "yc500: [perfil, página], sem byte de OS nem sentinela 0xFF",
    );
}

/// `GET_MACRO` — four pages of 64 bytes, bare data, vendor stop condition.
fn macro_read(h: &mut Harness) {
    let frame = encode_macro_read(Family::Gen2, 2, 0, Framing::Classic).expect("macro read");
    let blob = Macro::new(
        2,
        vec![
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 0,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 5,
            },
        ],
    )
    .encode_padded()
    .expect("blob");
    let pages: Vec<&[u8]> = blob.chunks(64).collect();
    let read = join_macro_pages(2, &pages).expect("join macro pages");
    let terminal = macro_page_is_terminal(pages[3]);

    h.exact(
        "GET_MACRO",
        &[BASE_LINE_566],
        &[0x8B, 0x02, 0x00, 0, 0, 0, 0, 0x72],
        &frame,
        read.answered()
            && read.bytes.len() == 256
            && terminal
            && read.macro_blob().map(|m| m.repeat == 2).unwrap_or(false),
        "quatro páginas de 64 bytes, terminador de quatro zeros, 256 bytes ao todo",
    );
}

/// Profile, debounce, keyboard options, sleep timers, report rate and auto-OS.
fn settings(h: &mut Harness) {
    // --- profile ---------------------------------------------------------
    let request = royuan_codec::read::encode_profile(Framing::Classic).expect("profile");
    let mut reply = [0u8; 64];
    reply[..2].copy_from_slice(&[0x84, 0x02]);
    h.exact(
        "GET_PROFILE",
        &[BASE_LINE_171],
        &[0x84, 0, 0, 0, 0, 0, 0, 0x7B],
        &request,
        decode_profile(&reply).expect("profile reply") == 2,
        "pedido 0x84 nu; resposta traz o perfil em 1",
    );

    let gen2 = encode_set_profile(Family::Gen2, 2).expect("set profile gen2");
    h.exact(
        "SET_PROFILE.gen2",
        &[BASE_LINE_167],
        &[0x04, 0x02, 0, 0, 0, 0, 0, 0xF9],
        &gen2,
        gen2[0] == Family::Gen2.profile_set() && gen2[1] == 2,
        "gen2: 0x04 mais um byte de perfil",
    );

    let yc500 = encode_set_profile(Family::Yc500, 2).expect("set profile yc500");
    h.exact(
        "SET_PROFILE.yc500",
        &[YCBASE_LINE_286],
        &[0x05, 0x02, 0, 0, 0, 0, 0, 0xF8],
        &yc500,
        yc500[0] == Family::Yc500.profile_set() && yc500[1] == 2,
        "yc500: 0x05 mais um byte de perfil",
    );

    // --- debounce --------------------------------------------------------
    let gen2 = royuan_codec::read::encode_debounce(Framing::Classic).expect("debounce");
    let mut reply = [0u8; 64];
    reply[..2].copy_from_slice(&[0x86, 0x0C]);
    h.exact(
        "GET_DEBOUNCE.gen2",
        &[BASE_LINE_181],
        &[0x86, 0, 0, 0, 0, 0, 0, 0x79],
        &gen2,
        decode_debounce(Family::Gen2, &reply).expect("debounce gen2") == 12,
        "gen2: pedido 0x86, valor em 1",
    );

    let mut reply = [0u8; 64];
    reply[..3].copy_from_slice(&[0x91, 0x00, 0x0C]);
    h.exact(
        "GET_DEBOUNCE.yc500",
        &[YCBASE_LINE_171],
        &[0x91, 0, 0, 0, 0, 0, 0, 0x6E],
        &royuan_codec::read::build(Family::Yc500.debounce_get(), &[], Framing::Classic)
            .expect("bare yc500 debounce request"),
        decode_debounce(Family::Yc500, &reply).expect("debounce yc500") == 12,
        "yc500: opcode 0x91 e valor em 2, não em 1",
    );

    let gen2 = encode_set_debounce(Family::Gen2, 12).expect("set debounce gen2");
    h.exact(
        "SET_DEBOUNCE.gen2",
        &[BASE_LINE_179],
        &[0x06, 0x0C, 0, 0, 0, 0, 0, 0xED],
        &gen2,
        gen2[1] == 12,
        "gen2: valor em 1",
    );

    let yc500 = encode_set_debounce(Family::Yc500, 12).expect("set debounce yc500");
    h.exact(
        "SET_DEBOUNCE.yc500",
        &[YCBASE_LINE_170],
        &[0x11, 0x00, 0x0C, 0, 0, 0, 0, 0xE2],
        &yc500,
        yc500[1] == 0 && yc500[2] == 12,
        "yc500: [0x11, 0, valor]",
    );

    // --- keyboard options ------------------------------------------------
    let request = royuan_codec::read::encode_kboption(Framing::Classic).expect("kboption");
    let mut reply = [0u8; 64];
    reply[..6].copy_from_slice(&[0x89, 0x01, 0x02, 0x01, 0x03, 0x01]);
    let option = KbOption::decode(&reply).expect("kboption reply");
    h.exact(
        "GET_KBOPTION",
        &[BASE_LINE_1237],
        &[0x89, 0, 0, 0, 0, 0, 0, 0x76],
        &request,
        option.system == Os::Mac
            && option.fn_index == 2
            && option.anti_mistouch
            && option.rt_stab == 75
            && option.wasd_swap,
        "cinco campos em 1..6: OS, Fn, anti-toque, RT/25, WASD",
    );

    let set = encode_set_kboption(Family::Gen2, &option).expect("set kboption");
    h.exact(
        "SET_KBOPTION.gen2",
        &[BASE_LINE_1230],
        &[0x09, 0x01, 0x02, 0x01, 0x03, 0x01, 0x00, 0xEE],
        &set,
        set[1] == Os::Mac.vendor_byte() && set[4] == 3,
        "gen2: os em 1 (mac=1), fn em 2, anti em 3, rt/25 em 4, wasd em 5",
    );

    // yc500: o próprio vendor anula o comando, então o único byte honesto é
    // nenhum. O vetor prova a recusa tipada, não um layout inventado.
    let refused = encode_set_kboption(Family::Yc500, &option);
    h.record(
        "SET_KBOPTION.yc500",
        &[YCBASE_LINE_318],
        refused.is_err(),
        matches!(refused, Err(royuan_codec::Error::Layout(_))),
        "setKBOption do yc500 é `async t => !1`: recusa com Error::Layout em vez de enviar bytes",
    );

    // --- sleep timers ----------------------------------------------------
    let request = royuan_codec::read::encode_sleeptime(Framing::Classic).expect("sleeptime");
    let mut reply = [0u8; 64];
    reply[0] = 0x91;
    reply[8..10].copy_from_slice(&120u16.to_le_bytes());
    reply[10..12].copy_from_slice(&60u16.to_le_bytes());
    reply[12..14].copy_from_slice(&1680u16.to_le_bytes());
    reply[14..16].copy_from_slice(&1680u16.to_le_bytes());
    let sleep = SleepTime::decode(&reply).expect("sleeptime reply");
    h.exact(
        "GET_SLEEPTIME",
        &[BASE_LINE_199],
        &[0x91, 0, 0, 0, 0, 0, 0, 0x6E],
        &request,
        sleep.time_bt == 120 && sleep.time_24 == 60 && sleep.deep_bt == 1680,
        "quatro LE16 em 8..16; 120/60 min e 28 h de sono profundo",
    );

    let sleep = SleepTime {
        time_bt: 120,
        time_24: 60,
        deep_bt: 1680,
        deep_24: 1680,
    };
    let gen2 = encode_set_sleeptime(Family::Gen2, &sleep).expect("set sleeptime gen2");
    let mut expected = vec![0x11, 0, 0, 0, 0, 0, 0, 0xEE];
    expected.extend_from_slice(&[0x78, 0x00, 0x3C, 0x00, 0x90, 0x06, 0x90, 0x06]);
    h.exact(
        "SET_SLEEPTIME.gen2",
        &[BASE_LINE_187],
        &expected,
        &gen2,
        gen2[8] == 0x78 && gen2[15] == 0x06,
        "quatro LE16 em 8..16, fora do alcance do checksum de 0..6",
    );

    let yc500 = encode_set_sleeptime(Family::Yc500, &sleep).expect("set sleeptime yc500");
    let mut expected = vec![0x12, 0, 0, 0, 0, 0, 0, 0xED];
    expected.extend_from_slice(&[0x78, 0x00, 0x3C, 0x00, 0x90, 0x06, 0x90, 0x06]);
    h.exact(
        "SET_SLEEPTIME.yc500",
        &[YCBASE_LINE_37],
        &expected,
        &yc500,
        yc500[0] == 0x12 && yc500[8] == 0x78,
        "mesmos offsets, opcode 0x12",
    );

    // --- report rate -----------------------------------------------------
    let request = royuan_codec::read::encode_report_rate(Framing::Classic).expect("report rate");
    let mut reply = [0u8; 64];
    reply[..3].copy_from_slice(&[0x83, 0x00, 0x03]);
    let rate = royuan_codec::read::decode_report_rate(&reply).expect("rate reply");
    h.exact(
        "GET_REPORT",
        &[BASE_LINE_1410],
        &[0x83, 0, 0, 0, 0, 0, 0, 0x7C],
        &request,
        rate == Some(ReportRate::Hz1000),
        "índice 3 em 2 = 1000 Hz",
    );

    let set = encode_set_report_rate(Family::Gen2, ReportRate::Hz1000).expect("set rate");
    h.exact(
        "SET_REPORT.gen2",
        &[BASE_LINE_1407],
        &[0x03, 0x00, 0x03, 0, 0, 0, 0, 0xF9],
        &set,
        set[1] == 0 && set[2] == 3,
        "gen2: índice em 2, byte 1 sempre zero",
    );

    // --- auto-OS ---------------------------------------------------------
    let on = encode_set_auto_os(true).expect("auto os on");
    let off = encode_set_auto_os(false).expect("auto os off");
    let mut reply = [0u8; 64];
    reply[..2].copy_from_slice(&[0x97, 0x01]);
    let decoded = decode_auto_os(&reply).expect("auto os reply");
    h.exact(
        "AUTOOS",
        &[BASE_LINE_1432],
        &[0x17, 0x01, 0, 0, 0, 0, 0, 0xE7],
        &on,
        decoded && off[1] == 0 && off[7] == 0xE8,
        "0x17 com um byte; a resposta 0x97 devolve 1 quando ligado",
    );
}

/// `REVISION` and the factory reset.
fn revision_and_reset(h: &mut Harness) {
    let request = encode_revision(Family::Gen2, Framing::Classic).expect("revision");
    let mut reply = [0u8; 64];
    reply[..3].copy_from_slice(&[0x80, 0x09, 0x04]);
    let word = decode_revision(&reply).expect("revision reply");
    h.exact(
        "GET_REVISION",
        &[BASE_LINE_137],
        &[0x80, 0, 0, 0, 0, 0, 0, 0x7F],
        &request,
        word == 0x0409,
        "LE16 em 1..3 (e[2] << 8 | e[1]); zero significa 'sem resposta'",
    );

    let gen2 = encode_reset(Family::Gen2);
    let yc500 = encode_reset(Family::Yc500);
    h.exact(
        "RESET",
        &[BASE_LINE_120, YCBASE_LINE_416],
        &[0x01, 0, 0, 0, 0, 0, 0, 0xFE],
        &gen2,
        yc500[0] == 0x02 && yc500[7] == 0xFD && yc500[1..7].iter().all(|b| *b == 0),
        "gen2 0x01 / yc500 0x02, resto zero, checksum em 7",
    );
}

/// `SET_USERPIC` / `GET_USERPIC` (`0x0C` / `0x8C`) — the per-key colour picture.
///
/// Same opcode in both famílias, header and total size different: 378 bytes
/// (126 chaves) no gen2, 384 (128 chaves) no yc500. O C++ do OpenRGB reproduz o
/// cabeçalho gen2 byte a byte (`RoyuanKeyboardController.cpp:445-490`).
fn userpic(h: &mut Harness) {
    let image: Vec<u8> = (0..USERPIC_GEN2_BYTES).map(|i| (i % 251) as u8).collect();
    let pages = userpic_pages(Family::Gen2, 0, &image).expect("userpic gen2");

    // Página 0: [0x0C, slot, 0xFF, page, 56, 0] + 56 bytes em 8.
    let mut expected = vec![0x0C, 0x00, 0xFF, 0x00, 0x38, 0x00, 0x00, 0xBC];
    expected.extend_from_slice(&image[..56]);
    let decoded = UserPicPage::decode(Family::Gen2, &pages[0]).expect("decode userpic p0");
    let refs: Vec<&[u8]> = pages.iter().map(|f| &f[..]).collect();
    let joined = join_userpic_pages(Family::Gen2, &refs).expect("join userpic");
    h.exact(
        "SET_USERPIC/GET_USERPIC",
        &[BASE_LINE_216, PROTOCOL_USERPIC, OPENRGB_USERPIC],
        &expected,
        &pages[0],
        decoded.page == 0
            && decoded.slot == 0
            && decoded.payload == image[..56]
            && joined == image
            && pages.len() == USERPIC_PAGES as usize,
        "página 0 de 7 (378 bytes = 126 chaves × RGB), header [0x0C, slot, 0xFF, page, len, 0]; as 7 páginas remontam a imagem",
    );

    // Página 6: comprimento literal 42 (`378 - 56 * 6`) e flag 1 no byte 5.
    let mut expected = vec![0x0C, 0x00, 0xFF, 0x06, 0x2A, 0x01, 0x00, 0xC3];
    expected.extend_from_slice(&image[336..]);
    let last = UserPicPage::decode(Family::Gen2, &pages[6]).expect("decode userpic p6");
    h.exact(
        "SET_USERPIC.page6",
        &[BASE_LINE_216, OPENRGB_USERPIC],
        &expected,
        &pages[6],
        last.is_last() && last.payload.len() == 42 && pages[6][3] == 6,
        "última página: 0x2A no byte 4 e 1 no byte 5 (LE16 298), 42 bytes úteis",
    );

    // yc500: outro cabeçalho e outra imagem (384 = 128 chaves × 3).
    let image500: Vec<u8> = (0..USERPIC_YC500_BYTES).map(|i| (i % 253) as u8).collect();
    let pages500 = userpic_pages(Family::Yc500, 0, &image500).expect("userpic yc500");
    let mut expected = vec![0x0C, 0x00, 0x80, 0x01, 0x00, 0x00, 0x00, 0x72];
    expected.extend_from_slice(&image500[..56]);
    let refs500: Vec<&[u8]> = pages500.iter().map(|f| &f[..]).collect();
    let joined500 = join_userpic_pages(Family::Yc500, &refs500).expect("join userpic yc500");
    h.exact(
        "SET_USERPIC.yc500",
        &[YCBASE_LINE_177, PROTOCOL_USERPIC],
        &expected,
        &pages500[0],
        joined500 == image500 && pages500[6][4] == 6 && pages500[6][5] == 0,
        "yc500: [0x0C, 0, 384 lo, 384 hi, page, 0] — 384 bytes em 128 chaves",
    );

    // GET: seis páginas (0x8C, slot, 0xFF, page) e leitura que não devolve o que
    // foi escrito: com eco, seis páginas dão 336 bytes, não 378.
    let request = encode_userpic_read(Family::Gen2, 0, 0).expect("read userpic p0");
    let mut pages_read: Vec<[u8; 64]> = Vec::new();
    for page in 0..6usize {
        let mut reply = [0u8; 64];
        reply[..4].copy_from_slice(&[0x8C, 0x00, 0xFF, page as u8]);
        reply[8..].copy_from_slice(&image512_slice(&image, page));
        pages_read.push(reply);
    }
    let refs_read: Vec<&[u8]> = pages_read.iter().map(|r| &r[..]).collect();
    let read = join_userpic_read(0, &refs_read).expect("join userpic read");
    h.exact(
        "GET_USERPIC",
        &[BASE_LINE_238, YCBASE_LINE_202, PROTOCOL_USERPIC],
        &[0x8C, 0x00, 0xFF, 0x00, 0, 0, 0, 0x74],
        &request,
        read.pages.len() == 6
            && read.echoed_pages == 6
            && read.bytes.len() == 336
            && read.bytes == image[..336]
            && encode_userpic_read(Family::Yc500, 0, 5)
                .expect("yc500 read p5")
                .starts_with(&[0x8C, 0x00, 0x05]),
        "pedido é [0x8C, slot, 0xFF, page]; seis respostas com eco dão 336 bytes — a cauda de 42 nunca é lida",
    );

    // Recusa tipada do tamanho: o gen2 aceita 378 exatos.
    let wrong = validate_image(Family::Gen2, &vec![0u8; 384]);
    h.record(
        "SET_USERPIC.size",
        &[BASE_LINE_216, PROTOCOL_USERPIC],
        matches!(
            wrong,
            Err(royuan_codec::Error::UserPicLength {
                got: 384,
                expected: 378,
                ..
            })
        ),
        image_bytes(Family::Gen2) == 378 && image_bytes(Family::Yc500) == 384,
        "378 recusado para 384 bytes (e vice-versa): erro tipado, não padding",
    );
}

/// 56 bytes da imagem a partir da página pedida, com zero além do fim.
fn image512_slice(image: &[u8], page: usize) -> [u8; 56] {
    let mut out = [0u8; 56];
    let start = page * 56;
    let end = (start + 56).min(image.len());
    out[..end - start].copy_from_slice(&image[start..end]);
    out
}
