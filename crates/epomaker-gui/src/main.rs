//! Launch the window: `epomaker-gui [--demo] [--mouse-demo]
//! [--tab keymap|macro|fn|mouse|keytest|mousetest|settings|backup|local|advanced]
//! [--advanced]`.
//!
//! `--demo` starts on the embedded real capture instead of the live board; it
//! is the same thing the window's "Captura real" entry does, just at startup —
//! handy for screenshots and for looking at the grid with no keyboard attached.
//! `--mouse-demo` starts on the local CH585 fixture, which is the only way to
//! reach the mouse screen with no mouse plugged in (values stay labelled as a
//! fixture). `--tab` opens straight on one screen and `--advanced` starts with
//! the unverified paths unlocked, so a screenshot shows the same screen every
//! time.

use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut tab: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => std::env::set_var("EPOMAKER_GUI_DEMO", "1"),
            "--mouse-demo" | "--board=mouse" => std::env::set_var("EPOMAKER_GUI_MOUSE_DEMO", "1"),
            "--board" => {
                if args.next().as_deref() == Some("mouse") {
                    std::env::set_var("EPOMAKER_GUI_MOUSE_DEMO", "1");
                }
            }
            "--advanced" => std::env::set_var("EPOMAKER_GUI_ADVANCED", "1"),
            // The same gate the "Mais" menu flips in memory: protocol
            // opcodes, hex frames and the diagnostic panels.
            "--debug" => std::env::set_var("EPOMAKER_GUI_DEBUG", "1"),
            "--tab" => {
                if let Some(value) = args.next() {
                    tab = Some(value);
                }
            }
            other => {
                if let Some(value) = other.strip_prefix("--tab=") {
                    tab = Some(value.to_string());
                }
            }
        }
    }
    if let Some(tab) = tab {
        std::env::set_var("EPOMAKER_GUI_TAB", tab);
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/epomaker-gui.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1440.0, 960.0])
        .with_min_inner_size([1024.0, 680.0])
        .with_app_id("epomaker-gui")
        .with_title("EPOMAKER — configuração (slot único verificado)");
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "epomaker-gui",
        options,
        Box::new(|cc| Ok(Box::new(epomaker_gui::GuiApp::new(cc)))),
    )
}
