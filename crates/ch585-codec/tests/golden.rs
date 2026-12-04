//! Golden fixtures da Onda C: cada comando comparado byte a byte com o frame
//! que o vendor monta, tirado do chunk citado em `tests/golden/onda_c.json`.
//!
//! A fixture guarda os 64 bytes **já selados**; o checksum foi recalculado com
//! a regra `Bit7` (`frame[7] = 0xFF - soma(frame[0..7])`), porque o chunk só
//! monta o cabeçalho e entrega ao `sendMsg`. Os frames de 63 bytes (RLW), 1
//! (poll BT) e 2 (aviso de tamanho) não têm checksum.
//!
//! Isto prova o **frame**, não o efeito: nenhum destes bytes foi enviado a uma
//! placa. Status de todos: `IMPLEMENTADO NÃO TESTADO`.

use ch585_codec::{
    audio, magnetic, mouse_basic, pan1080, recoil, receiver, relay, report_rate::PollingRate, rlw,
    Error, Frame,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    name: String,
    family: String,
    source: String,
    command: String,
    len: usize,
    bytes: String,
}

#[derive(Deserialize)]
struct Fixtures {
    entries: Vec<Fixture>,
}

fn fixtures() -> Fixtures {
    serde_json::from_str(include_str!("golden/onda_c.json")).expect("fixture JSON")
}

fn decode_hex(hex: &str) -> Vec<u8> {
    assert!(hex.len() % 2 == 0, "hex ímpar: {hex}");
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn matrix() -> [u8; mouse_basic::MATRIX_LEN] {
    let mut out = [0u8; mouse_basic::MATRIX_LEN];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = i as u8;
    }
    out
}

fn page() -> [u8; 56] {
    let mut out = [0u8; 56];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = i as u8;
    }
    out
}

fn frame(result: Result<Frame, Error>, name: &str) -> Vec<u8> {
    result
        .unwrap_or_else(|err| panic!("{name}: {err}"))
        .report()
        .to_vec()
}

fn bytes<T: AsRef<[u8]>>(result: Result<T, Error>, name: &str) -> Vec<u8> {
    result
        .unwrap_or_else(|err| panic!("{name}: {err}"))
        .as_ref()
        .to_vec()
}

fn image_request() -> receiver::ImageRequest {
    receiver::ImageRequest {
        current_frame: 1,
        frame_num: 4,
        frame_delay: 5,
        data_len: 64_800,
        rect: receiver::Rect {
            left: 10,
            top: 20,
            right: 245,
            bottom: 135,
        },
        extra: 0,
    }
}

/// Frames de `setGun` para 19 tiros na arma 5 — 57 bytes, duas páginas.
fn recoil_frames() -> Vec<Frame> {
    let bullets: Vec<recoil::Bullet> = (0..19)
        .map(|i| {
            let index = i as i16;
            recoil::Bullet::new((index + 1) as u8, index as i8, -index as i8).unwrap()
        })
        .collect();
    recoil::write(recoil::Gun::new(5).unwrap(), &bullets).expect("setGun")
}

fn recoil_frame(page: usize) -> Vec<u8> {
    recoil_frames()[page].report().to_vec()
}

fn option0() -> pan1080::MouseOption0 {
    pan1080::MouseOption0 {
        profile: 1,
        report_rate: PollingRate::Hz1000,
        debounce: 4,
        flags: pan1080::OptionFlags {
            light_on: true,
            wheel_light_on: false,
            smooth: false,
            led_select: false,
            power_save: true,
        },
        button_change: 1,
        wheel_to_button: 10,
        button_to_wheel: 10,
        light: [0u8; 8],
        logo_light: [0u8; 8],
        sleep: [120, 1680, 120, 1680],
        x_sensitivity: 100,
        y_sensitivity: 100,
        lift_cut_off: 0,
        angle_snap: false,
        battery_colors: [[255, 0, 0], [0, 255, 0]],
        fps: false,
        charging_switch: false,
    }
}

/// Constrói o frame pelo nome da fixture. Nome desconhecido é falha, não skip.
fn build(name: &str) -> Vec<u8> {
    use magnetic::Side;
    match name {
        // CH585 · mouse — bloco magnético/háptico (`82819faf.js`)
        "mag_top_cal_100" => frame(magnetic::set_top_calibration(100), name),
        "mag_bottom_cal_7" => frame(magnetic::set_bottom_calibration(7), name),
        "release_travel_left_12" => frame(magnetic::set_release_travel(Side::Left, 12), name),
        "release_travel_right_13" => frame(magnetic::set_release_travel(Side::Right, 13), name),
        "release_travel_both_14" => frame(magnetic::set_release_travel(Side::Both, 14), name),
        "press_travel_left_9" => frame(magnetic::set_press_travel(Side::Left, 9), name),
        "rt_interval_right_5" => frame(magnetic::set_rt_interval(Side::Right, 5), name),
        "rt_enable_both_on" => frame(magnetic::set_rt_enable(Side::Both, true), name),
        "key_travel_0x46" => frame(magnetic::set_key_travel(), name),
        "level_auto_report_on" => frame(magnetic::set_level_auto_report(true), name),
        "haptic_left_60" => frame(magnetic::set_haptic_strength(Side::Left, 60), name),
        "clear_binding_both" => frame(magnetic::clear_binding(true, true), name),
        "get_top_cal_0xc0" => frame(magnetic::get_top_calibration(), name),
        "get_bottom_cal_0xc1" => frame(magnetic::get_bottom_calibration(), name),
        "get_release_travel_0xc2" => frame(magnetic::get_release_travel(), name),
        "get_press_travel_0xc3" => frame(magnetic::get_press_travel(), name),
        "get_rt_interval_0xc4" => frame(magnetic::get_rt_interval(), name),
        "get_rt_enable_0xc5" => frame(magnetic::get_rt_enable(), name),
        "get_haptic_strength_0xc8" => frame(magnetic::get_haptic_strength(), name),

        // CH585 · mouse — básicos (`960b540a.js`)
        "all_buttons_page0" => {
            let frames = mouse_basic::set_all_buttons(2, &matrix())
                .unwrap_or_else(|err| panic!("{name}: {err}"));
            frames[0].report().to_vec()
        }
        "all_buttons_page1" => {
            let frames = mouse_basic::set_all_buttons(2, &matrix())
                .unwrap_or_else(|err| panic!("{name}: {err}"));
            frames[1].report().to_vec()
        }
        "sleep_24g_300" => frame(mouse_basic::set_sleep_24g(300), name),
        "sleep_bt_600" => frame(mouse_basic::set_sleep_bt(600), name),
        "get_sleep_24g_0x86" => frame(mouse_basic::get_sleep_24g(), name),
        "get_sleep_bt_0x87" => frame(mouse_basic::get_sleep_bt(), name),
        "recoil_set_page0" => frame(mouse_basic::set_recoil_page(3, 0, &page(), true), name),
        "recoil_get_page0" => frame(mouse_basic::get_recoil(3, 0), name),
        "recoil_write_19_page0" => recoil_frame(0),
        "recoil_write_19_page1" => recoil_frame(1),
        "all_params0_set" => {
            let mut params = mouse_basic::AllParams0::neutral();
            params.profile = 3;
            params.debounce = 8;
            params.scroll_up_time = 5;
            params.sleep_24g = 300;
            params.sleep_bt = 600;
            params.report_rate = PollingRate::Hz1000;
            params.silent_height = 2;
            params.line_repair = true;
            params.wave_repair = false;
            params.motion_sync = true;
            params.rates = [
                PollingRate::Hz125,
                PollingRate::Hz250,
                PollingRate::Hz500,
                PollingRate::Hz1000,
                PollingRate::Hz2000,
                PollingRate::Hz4000,
                PollingRate::Hz8000,
                PollingRate::Hz125,
            ];
            params.key_latency = 3;
            frame(mouse_basic::set_all_params_0(&params), name)
        }
        "all_params0_get" => frame(mouse_basic::get_all_params_0(), name),

        // CH585 · receptor (`cfb90a2fd.js`, `80abe9f8.js`)
        "tft_lcd_get_0xa5" => frame(receiver::get_tft_lcd_data(&image_request()), name),
        "screen_24bit_get_0xa9" => frame(receiver::get_screen_24bit_data(&image_request()), name),
        "screen_menu_on_0x2f" => frame(receiver::set_screen_menu(true, 30), name),
        "usb_version_0xf0" => frame(receiver::get_usb_version(), name),
        "rf_version_0xfb" => frame(receiver::get_rf_version(), name),

        // Pan1080 (`fde61d29.js`)
        "pan_report_1000" => frame(pan1080::set_report_rate(1, PollingRate::Hz1000), name),
        "pan_profile_3" => frame(pan1080::set_profile(3), name),
        "pan_keymap_page0" => frame(pan1080::set_keymap_page(1, 0, &page()), name),
        "pan_macro_page0" => frame(pan1080::set_macro_page(1, 0, &page(), true), name),
        "pan_key_simple" => frame(
            pan1080::set_key_simple(2, 5, [0x0B, 0xF1, 0x14, 0x02]),
            name,
        ),
        "pan_option0_set" => frame(pan1080::set_mouse_option0(&option0()), name),
        "pan_option1_set" => {
            let slots = [
                pan1080::PanDpiSlot {
                    x: 800,
                    y: 800,
                    rgb: [255, 0, 0],
                },
                pan1080::PanDpiSlot {
                    x: 1600,
                    y: 1600,
                    rgb: [0, 255, 0],
                },
            ];
            frame(pan1080::set_mouse_option1(1, 0, &slots), name)
        }
        "pan_recoil_page0" => frame(pan1080::set_recoil_page(1, 0, &page(), true), name),
        "pan_get_version_0x80" => frame(pan1080::get_version_0x80(), name),
        "pan_get_keymap_0xd0" => frame(pan1080::get_keymap(1), name),
        "pan_get_option0_0xd3" => frame(pan1080::get_mouse_option0(), name),
        "pan_get_option1_0xd4" => frame(pan1080::get_mouse_option1(3), name),
        "pan_get_recoil_0xe0" => frame(pan1080::get_recoil(1, 0), name),
        "pan_get_boot_0xf7" => frame(pan1080::get_device_is_boot(), name),

        // 睿联威 (`hid-manager.pretty.js`)
        "rlw_deadband_read" => rlw::dead_band_read().to_vec(),
        "rlw_deadband_write" => {
            let payload: Vec<u8> = (0..58).map(|v| v as u8).collect();
            bytes(rlw::dead_band_write(0, &payload), name)
        }

        // Transporte 24G (`index.e985458e.js`)
        "relay_status_poll_bt" => relay::status_poll_bt().to_vec(),
        "relay_notice_send_len_56" => relay::notice_send_len(56).to_vec(),

        // Áudio A5 5A (`51139f2c.js`)
        "audio_who_am_i" => bytes(audio::who_am_i(), name),
        "audio_set_volume_50" => bytes(audio::set_volume(50), name),

        other => panic!("fixture sem builder: {other}"),
    }
}

#[test]
fn golden_fixtures_cover_every_family_and_every_entry_builds() {
    let fixtures = fixtures();
    assert_eq!(fixtures.entries.len(), 56, "Onda C: 56 fixtures");
    let mut families = std::collections::BTreeSet::new();
    for entry in &fixtures.entries {
        families.insert(entry.family.clone());
        assert!(!entry.source.is_empty(), "{} sem arquivo:offset", entry.name);
        assert!(
            entry.source.contains(".js"),
            "{}: fonte {source} não cita chunk",
            entry.name,
            source = entry.source
        );
        assert!(!entry.command.is_empty());
        assert_eq!(decode_hex(&entry.bytes).len(), entry.len);
    }
    assert_eq!(families.len(), 6, "seis famílias: {families:?}");
}

#[test]
fn every_golden_frame_is_byte_identical_to_the_vendor() {
    let fixtures = fixtures();
    let mut checked = 0;
    for entry in &fixtures.entries {
        let expected = decode_hex(&entry.bytes);
        let produced = build(&entry.name);
        assert_eq!(
            produced, expected,
            "{} ({}, {}): frame divergiu\nesperado: {}\nproduzido: {}",
            entry.name,
            entry.command,
            entry.source,
            hex(&expected),
            hex(&produced)
        );
        checked += 1;
    }
    assert_eq!(checked, 56);
}
