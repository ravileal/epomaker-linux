//! `ruilianwei-codec` — 睿联威 (RLW), 14 comandos `0x02..0x25`.
//!
//! A evidência é o próprio bundle do vendor (`re/vendor/bundle.pretty.js`), com
//! as faixas de linha anotadas em cada módulo da crate; o SDK por trás é
//! `hid-manager.pretty.js` (`[SDK]`).

use ruilianwei_codec::advanced_key::{AdvancedSlot, SlotType};
use ruilianwei_codec::fn_lock::FnLockBitmap;
use ruilianwei_codec::keymap::{KeyLayer, KeyMapping, Layer};
use ruilianwei_codec::lighting::{Color, CustomIndex, CustomLayer, Effect, LightingList, Side};
use ruilianwei_codec::macro_slot;
use ruilianwei_codec::report_rate::{self, ReportRate};
use ruilianwei_codec::socd::{self, SocdSlot};
use ruilianwei_codec::{adc, profile, shaft, socd as socd_mod};

use crate::{FamilyReport, Harness};

const SDK: &[&str] = &["re/vendor/bundle.pretty.js (faixas citadas no módulo)"];
const SDK_HID: &[&str] = &["re/vendor/hid-manager.pretty.js (SDK 1.1.6)"];

const IMPLEMENTED: &[&str] = &[
    "0x01 initSupport",
    "0x02 SIDE_LIGHT_LIST",
    "0x07 LIGHTING_EFFECT",
    "0x08 SIDE_LIGHT_EFFECT",
    "0x09 CUSTOM_LIGHTING",
    "0x0A LIGHTING_LIST",
    "0x0D initProduct",
    "0x0E FN_LOCK",
    "0x14 SETTINGS",
    "0x18 KEYMAP",
    "0x19 MACRO",
    "0x21 REPORT_RATE",
    "0x21 PROFILE",
    "0x21 TRIGGER",
    "0x21 TRIGGER.reset",
    "0x21 calibration",
    "0x21 travel test",
    "0x22 ADVANCED_KEY",
    "0x23 ADC",
    "0x24 SOCD",
    "0x25 SHAFT",
];

pub fn run() -> FamilyReport {
    let mut h = Harness::new("ruilianwei-codec", IMPLEMENTED);

    identify(&mut h);
    lighting(&mut h);
    keymap_macro(&mut h);
    rgb_trigger(&mut h);
    trigger_blocks(&mut h);
    engine(&mut h);

    h.finish()
}

/// `0x01`/`0x0D` — o primeiro par da sessão (`initSupport`/`initProduct`).
///
/// Os opcodes são constantes do módulo do SDK (`i = 1` em
/// `re/vendor/hid-manager.pretty.js:651`, `d = 13` em `:658`); o corpo de cada
/// um está em `:1314-1340` (produto) e `:1341-1410` (suporte).
fn identify(h: &mut Harness) {
    use ruilianwei_codec::identify::{
        init_product_request, init_support_request, ProductInfo, SupportMap,
    };

    const SDK_INIT: &[&str] = &[
        "re/vendor/hid-manager.pretty.js:651,658 (opcodes i=1, d=13)",
        "re/vendor/hid-manager.pretty.js:1314-1340 (initProduct)",
    ];
    const SDK_SUPPORT: &[&str] = &[
        "re/vendor/hid-manager.pretty.js:651 (opcode i=1)",
        "re/vendor/hid-manager.pretty.js:1341-1410 (initSupport)",
    ];

    // 0x0D — requisição de 63 bytes com só o opcode; resposta CSV.
    let request = init_product_request();
    let text = b"RLW,HE60,1,x,y,V1_1_6";
    let mut reply = [0u8; 63];
    reply[4] = text.len() as u8;
    reply[5..5 + text.len()].copy_from_slice(text);
    let product = ProductInfo::decode(&reply).expect("produto");
    h.exact(
        "0x0D initProduct",
        SDK_INIT,
        &[0x0D],
        request.as_slice(),
        product.firmware_version() == Some("1.1.6")
            && product.infos[0] == "RLW"
            && product.raw.starts_with("RLW,HE60"),
        "requisição = opcode só; resposta [3]=status, [4]=len, string em [5..], campo 5 sem V e com .",
    );

    // 0x01 — requisição de 63 bytes com só o opcode; 18 bytes de flags.
    let request = init_support_request();
    let mut reply = [0u8; 63];
    reply[1] = 3; // isModeChange
    reply[10] = 7; // triMode
    reply[5] = 1; // lockKeyEnable
    reply[5 + 9] = 1; // isSocd
    reply[5 + 12] = 0b0000_0011; // DKS com mouse + luz custom
    reply[5 + 15] = 0b0000_1001; // performanceValue 9, lockAltTab, lockWin
    let support = SupportMap::decode(&reply).expect("suporte");
    h.exact(
        "0x01 initSupport",
        SDK_SUPPORT,
        &[0x01],
        request.as_slice(),
        support.lock_key_enable()
            && support.is_socd()
            && support.dks_mouse()
            && support.custom_light()
            && support.lock_alt_tab()
            && support.lock_win()
            && support.tri_mode() == 7
            && support.mode_change() == 3,
        "18 bytes de flags em [5..23]; triMode = [10] e isModeChange = [1]",
    );
}

/// `0x21 [4]=0x18 [5]=2/3/8/9` — travel test e calibração.
///
/// As quatro requisições são literais do bundle: travel test em
/// `re/vendor/bundle.pretty.js:105783-105798`, calibração em
/// `:106546-106584`.
fn trigger_blocks(h: &mut Harness) {
    use ruilianwei_codec::trigger::{
        calibration_request, save_calibration_request, travel_test_request,
    };

    const TRAVEL: &[&str] = &["re/vendor/bundle.pretty.js:105783-105798 (travel_test_start/stop)"];
    const CALIBRATION: &[&str] = &["re/vendor/bundle.pretty.js:106546-106584 (start/stop/save)"];
    const BLOCK: &[&str] = &["re/vendor/bundle.pretty.js:106531-106584 (bloco 0x21 [4]=0x18)"];

    // Start: bitmask de 6 linhas × 22 colunas a partir do byte 6.
    // `s[6 + e % 22] |= 1 << Math.floor(e / 22)` — `:105791`.
    let start = travel_test_request(false, &[0, 25]);
    h.exact(
        "0x21 travel test",
        TRAVEL,
        &[0x21, 0x00, 0x00, 0x00, 0x18, 0x02, 0x01, 0x00, 0x00, 0x02],
        start.as_slice(),
        // 0 → coluna 0/linha 0; 25 → coluna 3/linha 1.
        start.as_slice()[6] == 0b0000_0001
            && start.as_slice()[9] == 0b0000_0010
            && travel_test_request(true, &[]).as_slice()[5] == 0x03,
        "start 0x02 + bitmask, stop 0x03 sem payload",
    );

    // Calibração: [4]=0x18, [5]=8, [6]=0 inicia e 1 para; [5]=9 salva.
    let begin = calibration_request(true);
    let stop = calibration_request(false);
    let save = save_calibration_request();
    h.exact(
        "0x21 calibration",
        CALIBRATION,
        &[0x21, 0x00, 0x00, 0x00, 0x18, 0x08, 0x00],
        begin.as_slice(),
        stop.as_slice()[6] == 0x01 && save.as_slice()[5] == 0x09,
        "inicia com [6]=0, para com [6]=1, salva com [5]=9",
    );
    h.record(
        "0x21 TRIGGER.reset",
        BLOCK,
        ruilianwei_codec::trigger::reset_request().as_slice()[5] == 0x06,
        ruilianwei_codec::trigger::config_request().as_slice()[5] == 0x04,
        "reset = [5]=6, leitura de config global = [5]=4",
    );
}

fn lighting(h: &mut Harness) {
    // 0x02 — lista de efeitos da luz lateral.
    let request = LightingList::read_request(Side::Side);
    let payload = [1u8, 2, 3, 10, 0, 0, 4, 3];
    let list = LightingList::decode(Side::Side, &payload).expect("lista lateral");
    h.exact(
        "0x02 SIDE_LIGHT_LIST",
        SDK,
        &[0x02, 0x01],
        request.as_slice(),
        list.modes == vec![1, 2, 3, 10] && list.max_speed == 4 && list.max_brightness == 3,
        "leitura da lista: [0]=0x02, [1]=1; últimos 4 bytes são tetos",
    );

    // 0x07 — efeito principal.
    let effect = Effect {
        mode: 10,
        brightness: 4,
        speed: 3,
        foreground: Color::new(255, 0, 0),
        background: Color::new(0, 0, 32),
        direction: 0,
        full_color: 1,
        power: 0,
        timer: 0,
    };
    let packet = effect.write_packet(Side::Main);
    let expected = [
        0x07, 0x00, 0x00, 0x00, 0x0E, 10, 4, 3, 255, 0, 0, 0, 0, 32, 0, 1, 0, 0,
    ];
    let decoded = Effect::decode(&packet.as_slice()[5..18]).expect("efeito");
    h.exact(
        "0x07 LIGHTING_EFFECT",
        SDK_HID,
        &expected,
        packet.as_slice(),
        decoded == effect,
        "setConfig: 13 bytes em 5, comprimento 14 em 4",
    );

    // 0x08 — efeito lateral, mesmo payload.
    let packet = effect.write_packet(Side::Side);
    let mut expected = expected.to_vec();
    expected[0] = 0x08;
    h.exact(
        "0x08 SIDE_LIGHT_EFFECT",
        SDK_HID,
        &expected,
        packet.as_slice(),
        Effect::decode(&packet.as_slice()[5..18]).expect("efeito lateral") == effect,
        "0x08 troca só o comando do efeito principal",
    );

    // 0x09 — cor por tecla: página 0 leva 54 bytes (18 teclas).
    let mut layer = CustomLayer::new(CustomIndex::First);
    layer.set(0, Color::new(255, 0, 0)).expect("tecla 0");
    let packet = layer.write_page(0).expect("página 0");
    let mut expected = vec![0x09, 0x00, 0x00, 0x00, 54, 255, 0, 0];
    expected.extend(std::iter::repeat(0).take(51));
    h.exact(
        "0x09 CUSTOM_LIGHTING",
        SDK_HID,
        &expected,
        packet.as_slice(),
        layer.get(0).expect("get") == Color::new(255, 0, 0),
        "396 bytes em 8 páginas de 54; dados a partir de 5",
    );
    h.record(
        "0x09 CUSTOM_LIGHTING.read",
        SDK_HID,
        layer.read_request().as_slice()[..2] == [0x09, 0x80],
        layer.index() == CustomIndex::First,
        "leitura usa 0x80|índice, escrita usa o índice cru",
    );

    // 0x0A — lista principal.
    let packet = LightingList::read_request(Side::Main);
    h.exact(
        "0x0A LIGHTING_LIST",
        SDK,
        &[0x0A, 0x01],
        packet.as_slice(),
        LightingList::decode(Side::Main, &[1, 2, 3, 10, 0, 0, 4, 3])
            .expect("lista")
            .supports(10),
        "mesma forma da lista lateral, comando 0x0A",
    );
}

fn keymap_macro(h: &mut Harness) {
    // 0x0E — bitmap de teclas bloqueadas na Fn.
    let mut packet = [0u8; 63];
    packet[0] = 0x0E;
    packet[4] = 22;
    packet[5] = 0b0000_0101; // linhas 0 e 2, coluna 0
    let bitmap = FnLockBitmap::decode(&packet).expect("fn lock");
    h.exact(
        "0x0E FN_LOCK",
        SDK,
        &[0x0E, 0x00, 0x00, 0x00, 22, 0x05],
        &packet[..6],
        bitmap.locked == vec![0, 44] && !bitmap.is_empty(),
        "cada byte é uma coluna; bits 0..5 são linhas × 22",
    );

    // 0x14 — reset de fábrica e Win Lock.
    let reset = ruilianwei_codec::settings::factory_reset_request();
    let state = ruilianwei_codec::settings::WinLock {
        lock_win: true,
        lock_shift_tab: false,
        lock_alt_tab: true,
        lock_alt_f4: true,
        is_6key_mode: true,
    };
    let lock = ruilianwei_codec::settings::win_lock_request(&state);
    let lock_bytes = [
        0x14, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01,
        0x01, 0x00, 0x00, 0x01,
    ];
    h.exact(
        "0x14 SETTINGS",
        SDK,
        &[0x14, 0x00, 0x00, 0x00, 0x01, 0x01],
        reset.as_slice(),
        true,
        "reset de fábrica marca [4]=1 e [5]=1",
    );
    h.exact(
        "0x14 SETTINGS.win-lock",
        SDK,
        &lock_bytes,
        lock.as_slice(),
        lock.as_slice()[12] == 1 && lock.as_slice()[14] == 1 && lock.as_slice()[18] == 1,
        "travas em 12..15 e modo 6 teclas em 18",
    );

    // 0x18 — keymap: leitura e primeira página de escrita.
    let mut layer = KeyLayer::new(Layer::Default);
    layer.set(0, KeyMapping::keyboard(0x04)).expect("tecla 0");
    let read = layer.read_request();
    let page = layer.write_page(0).expect("página 0");
    let mut expected = vec![0x18, 0x00, 0x00, 0x00, 56, 0x00, 0x04, 0x00, 0x00];
    expected.extend(std::iter::repeat(0).take(52));
    h.exact(
        "0x18 KEYMAP",
        SDK_HID,
        &[0x18, 0x80],
        read.as_slice(),
        layer.get(0).expect("get") == KeyMapping::keyboard(0x04),
        "leitura 0x80|camada; escrita leva a camada crua em [1]",
    );
    h.exact(
        "0x18 KEYMAP.write",
        SDK_HID,
        &expected,
        page.as_slice(),
        page.as_slice()[4] == 56 && page.as_slice()[5..9] == [0x00, 0x04, 0x00, 0x00],
        "528 bytes em 10 páginas de 56; A = [code1=0, hid=4]",
    );

    // 0x19 — macro: leitura de um slot e primeira página de escrita.
    let data = [0x11u8; 256];
    let packets = macro_slot::write_packets_raw(3, &data);
    let read = macro_slot::MacroSlot::read_request(3).expect("leitura macro");
    h.exact(
        "0x19 MACRO",
        SDK,
        &[0x19, 0x83],
        read.as_slice(),
        packets.len() == 5,
        "leitura usa 0x80|slot; escrita usa o slot cru em [1]",
    );
    let mut expected = vec![0x19, 0x03, 0x00, 0x00, 58];
    expected.extend_from_slice(&[0x11u8; 58]);
    h.exact(
        "0x19 MACRO.write",
        SDK,
        &expected,
        packets[0].as_slice(),
        packets[4].as_slice()[4] == 24 && packets.iter().all(|p| p.as_slice()[0] == 0x19),
        "256 bytes em 5 páginas de 58; a última leva 24",
    );

    // Delete: [1]=3, [4]=id.
    let delete = macro_slot::MacroSlot::delete_request(7);
    h.exact(
        "0x19 MACRO.delete",
        SDK,
        &[0x19, 0x03, 0x00, 0x00, 0x07],
        delete.as_slice(),
        delete.as_slice()[4] == 7,
        "exclusão sem payload: id em [4]",
    );
}

fn rgb_trigger(h: &mut Harness) {
    let read = report_rate::read_request();
    h.exact(
        "0x21 REPORT_RATE",
        SDK,
        &[0x21, 0x00, 0x00, 0x00, 0x01, 0x09],
        read.as_slice(),
        report_rate::decode(&[0, 2]).expect("divisor 2") == ReportRate::Hz500,
        "leitura [4]=1, seletor 9 em [5]; divisor 2 = 500 Hz",
    );
    let write = report_rate::write_request(ReportRate::Hz125);
    h.exact(
        "0x21 REPORT_RATE.write",
        SDK,
        &[0x21, 0x00, 0x00, 0x00, 0x00, 0x09, 0x01, 0x08],
        write.as_slice(),
        write.as_slice()[7] == 8 && ReportRate::from_divider(8) == Some(ReportRate::Hz125),
        "escrita [4]=0, seletor 9, divisor em [7] (8 = 125 Hz)",
    );

    let query = profile::query_request();
    h.exact(
        "0x21 PROFILE",
        SDK_HID,
        &[0x21, 0x00, 0x00, 0x00, 0x00, 0x11],
        query.as_slice(),
        profile::decode(&[0x21, 0, 0, 0, 0, 0x12, 3])
            .expect("perfil")
            .index
            == 3,
        "consulta [5]=0x11; notificação 0x12 devolve o índice",
    );
    let set = profile::set_request(3).expect("set profile");
    h.exact(
        "0x21 PROFILE.set",
        SDK_HID,
        &[0x21, 0x00, 0x00, 0x00, 0x00, 0x12, 0x03],
        set.as_slice(),
        set.as_slice()[6] == 3,
        "troca [5]=0x12, índice em [6]",
    );

    let payload = [4u8, 0x0A, 0x0A, 0x00, 0x01, 0x03];
    let trigger = ruilianwei_codec::trigger::TriggerConfig::decode(&payload).expect("trigger");
    h.record(
        "0x21 TRIGGER",
        SDK,
        trigger.unit_raw == 0x0A && trigger.max_travel_raw == 0x010A,
        (trigger.unit_mm() - 0.10).abs() < f32::EPSILON && trigger.min_travel_raw == 3,
        "curso máximo big-endian invertido: [9]<<8 | [6]",
    );
}

fn engine(h: &mut Harness) {
    // 0x22 — tecla avançada.
    let slot = AdvancedSlot::empty(5);
    let packet = slot.encode().expect("slot avançado");
    let decoded = AdvancedSlot::decode(&packet.as_slice()[5..55]).expect("decode slot");
    h.exact(
        "0x22 ADVANCED_KEY",
        SDK,
        &[0x22, 0x05, 0x00, 0x00, 50, 0x00],
        packet.as_slice(),
        decoded.slot_type() == Some(SlotType::Empty),
        "leitura 0x80; escrita usa o índice em [1], tipo em [5], 50 bytes",
    );

    // 0x23 — stream de ADC.
    let open = adc::open_request();
    let close = adc::close_request();
    let mut notification = [0u8; 63];
    notification[0] = 0x23;
    notification[3] = 2;
    notification[5..7].copy_from_slice(&[0x01, 0x02]);
    let block = adc::AdcBlock::from_notification(&notification).expect("adc");
    h.exact(
        "0x23 ADC",
        SDK,
        &[0x23, 0x00, 0x00, 0x00, 0x00, 0x01],
        open.as_slice(),
        block.row == 2 && block.values[0] == 0x0102 && close.as_slice()[5] == 0,
        "abre [5]=1 / fecha [5]=0; notificação: linha em [3], canais BE em 5",
    );

    // 0x24 — SOCD, incluindo o defeito (b) corrigido.
    let read = socd::read_request();
    let payload = [0u8; 40];
    let page0 = socd::decode_page(0, &payload).expect("página 0");
    let page1 = socd::decode_page(1, &payload).expect("página 1");
    let rejected = socd::decode_page(300, &payload);
    h.exact(
        "0x24 SOCD",
        SDK,
        &[0x24, 0x01],
        read.as_slice(),
        page0[0].index == 0
            && page1[9].index == 19
            && matches!(
                rejected,
                Err(ruilianwei_codec::Error::PageOutOfRange { got: 300, max: 1 })
            ),
        "20 slots em 2 páginas; página fora de 0..=1 é recusada",
    );

    let mut slots = [SocdSlot::empty(0); socd::PAGE_SLOTS];
    slots[0] = SocdSlot {
        index: 0,
        state: 1,
        model: 2,
        key_code1: 4,
        key_code2: 5,
    };
    let write = socd::write_page(0, &slots);
    let mut expected = vec![0x24, 0x00, 0x00, 0x00, 40, 1, 2, 4, 5];
    for _ in 1..socd::PAGE_SLOTS {
        expected.extend_from_slice(&[7, 255, 255, 255]);
    }
    h.exact(
        "0x24 SOCD.write",
        SDK,
        &expected,
        write.as_slice(),
        write.as_slice()[4] == 40 && write.as_slice()[5..9] == [1, 2, 4, 5],
        "página 0: slot ativo [1,modelo,k1,k2], vazio = 7 FF FF FF",
    );

    let power_read = socd_mod::power_read_request();
    let power_write = socd_mod::power_write_request(true);
    h.exact(
        "0x24 SOCD.power",
        SDK,
        &[0x24, 0x02],
        power_read.as_slice(),
        socd_mod::decode_power(&[1]).unwrap()
            && power_write.as_slice()[..4] == [0x24, 0x03, 0x00, 0x01],
        "leitura [1]=2; escrita [1]=3, liga em [3]",
    );

    // 0x25 — tipo de eixo.
    let list = shaft::list_request();
    let read = shaft::read_request(0);
    let write = shaft::write_page(0, &[1, 2, 3]).expect("shaft page");
    h.exact(
        "0x25 SHAFT",
        SDK,
        &[0x25, 0x00],
        list.as_slice(),
        read.as_slice()[..4] == [0x25, 0x02, 0x00, 0x00],
        "lista [1]=0; leitura [1]=2 com página BE",
    );
    h.exact(
        "0x25 SHAFT.write",
        SDK,
        &[0x25, 0x01, 0x00, 0x00, 0x03, 0x01, 0x02, 0x03],
        write.as_slice(),
        write.as_slice()[4] == 3,
        "escrita [1]=1, dados em 5; 132 bytes em 3 páginas de 58",
    );
}
