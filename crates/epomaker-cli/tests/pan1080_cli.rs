//! `epomaker pan1080 VID PID` — resolução de família e plano, sem HID.
//!
//! O comando existe para provar o que o codec desbloqueia sem tocar em
//! hardware: o par USB resolve para `Family::Pan1080`, o modelo aparece com o
//! `productNum` do catálogo e o plano de leitura sai com os frames já selados.
//! Se algum dia isso abrir HID, o teste falha no `open:` do stderr.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn pan1080(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .arg("pan1080")
        .args(args)
        .output()
        .expect("rodar epomaker pan1080");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn the_single_row_pan1080_pair_resolves_and_prints_the_plan() {
    // productNum 2658 = mouse_pan1080_lw101_3395_8k_8k, o único registro do
    // par 3151:5035 no catálogo.
    let (code, out, err) = pan1080(&["3151", "5035"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("família Pan1080"), "{out}");
    assert!(out.contains("productNum 2658"), "{out}");
    assert!(out.contains("mouse_pan1080_lw101_3395_8k_8k"), "{out}");
    assert!(out.contains("16 comandos com builder de envio"), "{out}");
    assert!(out.contains("0x02 FEA_CMD_SET_RESERT"), "{out}");
    assert!(out.contains("0xd6 FEA_CMD_SET_WANGBA_RESET"), "{out}");
    // O plano tem os sete GETs e o frame selado de cada um.
    assert!(out.contains("0xf7 GET_DEVICE_IS_BOOT"), "{out}");
    assert!(out.contains("f7 00 00 00 00 00 00 08 00"), "{out}");
    assert!(out.contains("0x80 FEA_CMD_GET_REV"), "{out}");
    assert!(out.contains("80 00 00 00 00 00 00 7f 00"), "{out}");
    assert!(out.contains("0xe0 FEA_CMD_GET_CONTROLRECOIL"), "{out}");
    assert!(out.contains("nenhum frame saiu"), "{out}");
    assert!(!err.contains("open:"), "o plano não pode abrir HID: {err}");
}

#[test]
fn a_shared_pair_can_be_narrowed_by_the_product_num() {
    // 3151:4026 tem 44 linhas pan1080; o productNum 3053 é o AJ159 PRO.
    let (code, out, err) = pan1080(&["3151", "4026", "--device-id", "3053"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(
        out.contains("mouse_pan1080_g62_3395_1k_8k"),
        "a linha do productNum 3053: {out}"
    );
    assert_eq!(
        out.matches("modelo:").count(),
        1,
        "um productNum escolhe uma linha: {out}"
    );
    assert!(out.contains("productNum 3053"), "{out}");
}

#[test]
fn a_pair_from_another_family_is_refused_by_name() {
    // 3151:5009 é gen2 + yc500; nada de Pan1080.
    let (code, out, err) = pan1080(&["3151", "5009"]);
    assert_ne!(code, 0, "{out}\n{err}");
    assert!(err.contains("não é Pan1080"), "{err}");
    assert!(
        err.contains("RoyuanGen2") && err.contains("RoyuanYc500"),
        "as famílias do par aparecem na recusa: {err}"
    );
    assert!(out.is_empty(), "nada é impresso quando recusa: {out}");
}

#[test]
fn a_pair_shared_with_another_family_needs_the_product_num() {
    // 3151:5032 tem 17 linhas pan1080/pan1076 e uma de outra família; sem
    // productNum o par não é uma resposta só.
    let (code, out, err) = pan1080(&["3151", "5032"]);
    assert_ne!(code, 0, "{out}\n{err}");
    assert!(err.contains("mais de uma família"), "{err}");
    assert!(err.contains("--device-id"), "{err}");

    // productNum 2666 = mouse_pan1076_m11_3311.
    let (code, out, err) = pan1080(&["3151", "5032", "--device-id", "2666"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("mouse_pan1076_m11_3311"), "{out}");
    assert_eq!(out.matches("modelo:").count(), 1, "{out}");
}

#[test]
fn a_pair_outside_the_catalogue_is_refused() {
    let (code, _out, err) = pan1080(&["0bad", "0bad"]);
    assert_ne!(code, 0);
    assert!(err.contains("não está no catálogo"), "{err}");
}
