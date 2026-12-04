//! Golden byte a byte dos dezesseis comandos de envio.
//!
//! Cada vetor foi escrito à mão a partir do frame que o vendor monta: os bytes
//! do cabeçalho/corpo são copiados da linha citada em [`COMMANDS`] e o
//! checksum segue `a[7] = 0xFF - soma(a[0..7])` (`index.e985458e.js:1@1712105`).
//! Nada é calculado pelo próprio crate: se o builder regredir, o teste falha.
//!
//! `sent` é o que o `___encodeCmd` entrega ao transporte (piso de 9 bytes,
//! 24 no `SET_DOWNCOUNT`, 64 nos blocos); `report` é o buffer de 64 bytes.
//!
//! Isto prova o frame, não o efeito. Status: `IMPLEMENTADO NÃO TESTADO`.

use pan1080_codec::{
    get_device_is_boot, get_keymap, get_mouse_option0, get_mouse_option1, get_oled_version,
    get_recoil, get_version, set_downcount, set_dpi_table, set_key_simple, set_keymap_page,
    set_macro_page, set_mouse_option0, set_profile, set_recoil_page, set_report_rate, DpiSlot,
    Frame, MouseOption0, OptionFlags, PollingRate, SleepTimers,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn assert_frame(frame: Result<Frame, pan1080_codec::Error>, sent: &str, name: &str) {
    let frame = frame.unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(hex(frame.sent()), sent, "{name}: bytes enviados");
    assert_eq!(
        frame.sent().len(),
        sent.len() / 2,
        "{name}: comprimento enviado"
    );
    // O report de 64 bytes é o frame curto seguido de zeros.
    let mut padded = frame.sent().to_vec();
    padded.resize(64, 0);
    assert_eq!(hex(frame.report()), hex(&padded), "{name}: report de 64 B");
    frame
        .verify()
        .unwrap_or_else(|error| panic!("{name}: {error}"));
}

fn page(step: u8) -> [u8; 56] {
    let mut out = [0u8; 56];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(step);
    }
    out
}

#[test]
fn set_report_rate_1000_profile_0() {
    // 0x04, perfil 0, código 1 (1000 Hz); checksum 0xFF-(4+0+1)=0xFA.
    assert_frame(
        set_report_rate(0, PollingRate::Hz1000),
        "04000100000000fa00",
        "rate 1000 p0",
    );
}

#[test]
fn set_report_rate_8000_profile_7() {
    // Código 0x81 (129) é o 8k do _encodeReportRate; 0xFF-(4+7+129)=0x73.
    assert_frame(
        set_report_rate(7, PollingRate::Hz8000),
        "040781000000007300",
        "rate 8000 p7",
    );
}

#[test]
fn set_profile_3() {
    assert_frame(set_profile(3), "05030000000000f700", "profile 3");
}

#[test]
fn set_keymap_page_profile_2_page_1() {
    // [0x09, 2, 64, 0, 1] + 56 bytes 00..37; checksum 0xFF-(9+2+64+1)=0xB3.
    let mut expected = String::from(
        "09024000010000b3000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f\
         202122232425262728292a2b2c2d2e2f3031323334353637",
    );
    expected.retain(|c| c != ' ');
    assert_frame(
        set_keymap_page(2, 1, &page(1)),
        &expected,
        "keymap p2 page1",
    );
}

#[test]
fn set_macro_page_profile_1_page_4_last() {
    // [0x16, 1, 4, 56, 1] + 56 bytes 0,2,4,...,110.
    let mut expected = String::from(
        "16010438010000ab00020406080a0c0e10121416181a1c1e20222426282a2c2e30323436383a3c3e40\
         424446484a4c4e50525456585a5c5e60626466686a6c6e",
    );
    expected.retain(|c| c != ' ');
    assert_frame(
        set_macro_page(1, 4, &page(2), true),
        &expected,
        "macro p1 page4 last",
    );
}

#[test]
fn set_key_simple_profile_0_index_7() {
    // [0x50, 0, 7] e a função 01 04 00 00 em 8..12.
    assert_frame(
        set_key_simple(0, 7, [0x01, 0x04, 0x00, 0x00]),
        "50000700000000a80104000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        "key simple p0 idx7",
    );
}

fn option0() -> MouseOption0 {
    MouseOption0 {
        profile: 1,
        report_rate: PollingRate::Hz1000,
        debounce: 4,
        flags: OptionFlags {
            light_on: true,
            wheel_light_on: false,
            smooth: false,
            led_select: false,
            power_save: true,
        },
        button_change: 1,
        wheel_to_button: 10,
        button_to_wheel: 10,
        light: [0x11, 0, 0, 0, 0, 0, 0, 0],
        logo_light: [0u8; 8],
        sleep: SleepTimers {
            time_bt: 120,
            deep_time_bt: 1680,
            time_24: 120,
            deep_time_24: 1680,
        },
        x_sensitivity: 100,
        y_sensitivity: 100,
        lift_cut_off: 0,
        angle_snap: false,
        battery_colors: [[0xAA, 0xBB, 0xCC], [0x11, 0x22, 0x33]],
        fps: true,
        charging_switch: true,
    }
}

#[test]
fn set_mouse_option0_reproduces_the_fps_overwrite() {
    // Bloco 0x53: perfil 1, rate 1, debounce 4, flags 0x0011, botões 1/10/10,
    // 255/8 em 17/18, luz 0x11 em 24, sleep 120/1680/120/1680 em 40..48,
    // sensibilidade 100/100 em 50/51, lift 0 e snap 0 em 52/53, cores
    // AA BB CC | 11 22 33 em 54..60 — e o FPS sobrescreve o AA com 01.
    let mut expected = String::from(
        "53000000000000ac010104001100010a0aff0800000000001100000000000000000000000000\
         0000780090067800900600006464000001bbcc11223301000000",
    );
    expected.retain(|c| c != ' ');
    assert_frame(set_mouse_option0(&option0()), &expected, "option0 p1");

    let frame = set_mouse_option0(&option0()).expect("option0");
    assert_eq!(frame.report()[54], 1, "o R da primeira cor é o flag de FPS");
    assert_eq!(frame.report()[55], 0xBB, "G da primeira cor sobrevive");
}

#[test]
fn set_dpi_table_profile_0_current_2() {
    // [0x54, 0, 2, 2]; X 800=0x0320 e 1600=0x0640 em 8/10; Y 800 e 1200 em
    // 24/26; RGB ff0000 e 00ff00 em 40/43.
    let mut expected = String::from(
        "54000202000000a7200340060000000000000000000000002003b004000000000000000000000000ff000000ff00000000000000000000000000000000000000",
    );
    expected.retain(|c| c != ' ');
    let slots = [
        DpiSlot {
            x: 800,
            y: 800,
            rgb: [0xFF, 0x00, 0x00],
        },
        DpiSlot {
            x: 1600,
            y: 1200,
            rgb: [0x00, 0xFF, 0x00],
        },
    ];
    assert_frame(set_dpi_table(0, 2, &slots), &expected, "dpi p0 current2");
}

#[test]
fn set_downcount_30_is_a_24_byte_frame() {
    // 24 bytes, valor 30 no 8; o checksum cobre só 0x55, então é 0xAA para
    // qualquer valor.
    assert_frame(
        set_downcount(30),
        "55000000000000aa1e000000000000000000000000000000",
        "downcount 30",
    );
}

#[test]
fn set_recoil_page_profile_0_page_0() {
    // [0x60, 0, 0, 3, 0] + 01 02 03; checksum 0xFF-(0x60+3)=0x9C.
    let mut expected = String::from(
        "600000030000009c0102030000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    );
    expected.retain(|c| c != ' ');
    assert_frame(
        set_recoil_page(0, 0, &[1, 2, 3], false),
        &expected,
        "recoil p0 page0",
    );
}

#[test]
fn the_seven_get_frames() {
    assert_frame(get_version(), "800000000000007f00", "get 0x80");
    assert_frame(get_oled_version(), "ad0000000000005200", "get 0xAD");
    assert_frame(get_keymap(5), "d00500000000002a00", "get 0xD0");
    assert_frame(get_mouse_option0(), "d30000000000002c00", "get 0xD3");
    assert_frame(get_mouse_option1(4), "d40400000000002700", "get 0xD4");
    assert_frame(get_recoil(1, 3), "e00103000000001b00", "get 0xE0");
    assert_frame(get_device_is_boot(), "f70000000000000800", "get 0xF7");
}
