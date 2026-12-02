//! Uma captura, uma cor, um frame — e sai. Sem serviço residente, sem HID.
//!
//! ```sh
//! cargo run -p epomaker-screen --example capture_once
//! cargo run -p epomaker-screen --example capture_once -- --backend x11
//! cargo run -p epomaker-screen --example capture_once -- --monitor 1
//! ```

use std::process::ExitCode;

use epomaker_screen::{detect_backend, Grabber, Frame, Monitor, Rgb};

fn main() -> ExitCode {
    let mut monitor = Monitor::primary();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--monitor" => {
                if let Some(v) = args.next().and_then(|v| v.parse().ok()) {
                    monitor = Monitor::index(v);
                }
            }
            "--backend" => {
                if let Some(v) = args.next() {
                    std::env::set_var("EPOMAKER_SCREEN_BACKEND", v);
                }
            }
            other => {
                eprintln!("argumento desconhecido: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    match std::env::var("EPOMAKER_SCREEN_BACKEND") {
        Ok(forced) => println!("backend forçado: {forced}"),
        Err(_) => println!("backend detectado: {}", detect_backend()),
    }

    let mut grabber = match Grabber::open() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("falha ao abrir captura: {e}");
            return ExitCode::FAILURE;
        }
    };

    let capture = match grabber.grab(monitor) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("falha na captura: {e}");
            return ExitCode::FAILURE;
        }
    };

    let frame = capture.frame();
    let rgb = capture.average_color();
    println!("backend usado: {}", capture.backend());
    println!(
        "frame: {}x{} stride {} formato {}",
        frame.width(),
        frame.height(),
        frame.stride(),
        frame.format().as_str()
    );
    println!("cor média: {rgb} ({}, {}, {})", rgb.r, rgb.g, rgb.b);
    println!("report ({} bytes): {}", Frame::from_color(rgb).len(), Frame::from_color(rgb));

    let red = Frame::from_color(Rgb::new(255, 0, 0));
    println!("vermelho puro ({} bytes): {red}", red.len());

    ExitCode::SUCCESS
}
