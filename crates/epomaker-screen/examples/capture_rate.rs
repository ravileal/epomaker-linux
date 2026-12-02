//! Mede a taxa sustentada de captura → cor média, num processo que sai ao fim.
//!
//! ```sh
//! cargo run --release -p epomaker-screen --example capture_rate -- 5
//! EPOMAKER_SCREEN_BACKEND=x11 cargo run --release -p epomaker-screen --example capture_rate -- 5 0
//! ```
//!
//! Cada iteração é um `grab` completo (captura + redução); a conexão X11 é
//! reaproveitada, como faria um comando que manda um frame por vez.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use epomaker_screen::{Grabber, Frame, Monitor, Rgb};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let seconds: f64 = args.next().and_then(|v| v.parse().ok()).unwrap_or(5.0);
    let monitor = Monitor::index(args.next().and_then(|v| v.parse().ok()).unwrap_or(0));

    let mut grabber = match Grabber::open() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("falha ao abrir captura: {e}");
            return ExitCode::FAILURE;
        }
    };

    let duration = Duration::from_secs_f64(seconds.max(0.1));
    let red = Frame::from_color(Rgb::new(255, 0, 0));
    println!("vermelho puro ({} bytes): {red}", red.len());

    let started = Instant::now();
    let mut frames = 0u64;
    let mut last = Rgb::BLACK;
    let mut backend = grabber.backend();

    while started.elapsed() < duration {
        match grabber.grab(monitor) {
            Ok(capture) => {
                backend = capture.backend();
                last = capture.average_color();
                frames += 1;
            }
            Err(e) => {
                eprintln!("captura falhou depois de {frames} frames: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    let elapsed = started.elapsed().as_secs_f64();
    println!("backend: {backend}");
    println!(
        "{frames} frames em {elapsed:.3}s = {:.1} fps (captura + cor média, release)",
        frames as f64 / elapsed
    );
    println!("última cor média: {last}");
    ExitCode::SUCCESS
}
