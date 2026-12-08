//! Os três comandos de configuração pelo binário: ajuda, plano em hex e a
//! recusa de um par USB ambíguo antes de qualquer frame.
//!
//! Nada aqui abre HID: o plano não toca no dispositivo, e a ambiguidade de
//! família é resolvida no catálogo. Por isso roda sem bancada.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN).env("EPOMAKER_LANG", "pt-BR")
        .args(args)
        .output()
        .expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn os_tres_comandos_documentam_o_uso() {
    for (command, usage) in [
        (
            "profile",
            "epomaker profile VID PID [--set N] [--plan|--yes] [--family F]",
        ),
        (
            "settings",
            "epomaker settings VID PID [--get] [--set CHAVE=VALOR ...]",
        ),
        (
            "lighting",
            "epomaker lighting VID PID [--get]",
        ),
    ] {
        let (code, out, err) = run(&[command, "--help"]);
        assert_eq!(code, 0, "{command} --help: {err}");
        assert!(out.contains(usage), "{command}: {out}");
        assert!(
            out.contains("NÃO VERIFICADO EM HARDWARE"),
            "{command} não marca a escrita como não verificada: {out}"
        );
    }
}

#[test]
fn o_plano_imprime_o_frame_e_nao_escreve() {
    let (code, out, err) = run(&[
        "profile", "3151", "5030", "--set", "1", "--plan", "--family", "gen2",
    ]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(
        out.contains("frame     : 04 01 00 00 00 00 00 fa"),
        "{out}"
    );
    assert!(out.contains("dry-run: nada foi enviado"), "{out}");

    let (code, out, err) = run(&[
        "settings",
        "3151",
        "5030",
        "--set",
        "debounce=5",
        "--autoos=1",
        "--plan",
        "--family",
        "gen2",
    ]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("frame: 06 05 00 00 00 00 00 f4"), "{out}");
    assert!(out.contains("frame: 17 01 00 00 00 00 00 e7"), "{out}");
    assert!(out.contains("dry-run: nada foi enviado"), "{out}");

    let (code, out, err) = run(&[
        "lighting",
        "3151",
        "5030",
        "--set",
        "mode=4,speed=2,brightness=4,r=ff,g=ff,b=ff,flags=8",
        "--plan",
        "--family",
        "gen2",
    ]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("frame     : 07 04 02 04 08 fa fa fa f8"), "{out}");
    assert!(out.contains("dry-run: nada foi enviado"), "{out}");
}

#[test]
fn um_par_ambiguo_e_recusado_antes_de_qualquer_frame() {
    // 39ab:9016 tem duas famílias no catálogo (yc500, gen2) e nenhum
    // dispositivo HID correspondente: a recusa não depende de hardware conectado.
    let (code, out, err) = run(&["profile", "39ab", "9016", "--set", "1", "--plan"]);
    assert_eq!(code, 1, "{out}\n{err}");
    assert!(err.contains("mais de uma família"), "{err}");
    assert!(out.is_empty(), "nada foi impresso como plano: {out}");
}
