//! Launch the window: `epomaker-gui [--demo]`.
//!
//! `--demo` starts on the embedded real capture instead of the live board; it
//! is the same thing the window's "Captura real" entry does, just at startup —
//! handy for screenshots and for looking at the grid with no keyboard attached.

use eframe::egui;

fn main() -> eframe::Result<()> {
    if std::env::args().skip(1).any(|arg| arg == "--demo") {
        std::env::set_var("EPOMAKER_GUI_DEMO", "1");
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 900.0])
            .with_min_inner_size([1024.0, 680.0])
            .with_title("EPOMAKER — configuração (slot único verificado)"),
        ..Default::default()
    };
    eframe::run_native(
        "epomaker-gui",
        options,
        Box::new(|cc| Ok(Box::new(epomaker_gui::GuiApp::new(cc)))),
    )
}
