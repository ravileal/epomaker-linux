//! The one switch between the clean operator UI and the diagnostic UI.
//!
//! The default window is the product: functional controls only. Every
//! diagnostic surface — protocol opcodes, hex frames, byte budgets, capture
//! notes, the model-detection panel — is drawn only when this gate is on.
//!
//! The gate has three entries, in this order of precedence at startup:
//!
//! * `EPOMAKER_GUI_DEBUG=1` (or `true`/`yes`/`on`);
//! * the `--debug` argument (mapped to the variable above by `main`);
//! * the "Diagnóstico" item in the "Mais" menu, which flips the live value in
//!   memory for the rest of the session.
//!
//! [`GuiApp`](crate::app::GuiApp) owns the live boolean and publishes it here
//! once per frame, so page modules that draw without a `&GuiApp` can ask
//! [`enabled`]. Tests never read the global: they use the pure helpers
//! ([`visible_surfaces`], [`only`], [`text`]) with an explicit flag.

use std::sync::atomic::{AtomicBool, Ordering};

static LIVE: AtomicBool = AtomicBool::new(false);

/// A diagnostic surface this gate owns. The sample is the exact string the
/// operator sees when the gate is on; the test uses it to prove the list is
/// the same one the pages draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub id: &'static str,
    pub sample: &'static str,
}

/// Every diagnostic surface wired to the gate. One row per drawn thing, so a
/// new diagnostic block has to be declared here to be tested.
pub const SURFACES: &[Surface] = &[
    Surface { id: "status-pills", sample: "não verificado em hardware" },
    Surface { id: "status-pills", sample: "avançado ligado" },
    Surface { id: "status-pills", sample: "dry-run" },
    Surface { id: "menu-dry-run-pill", sample: "dry-run" },
    Surface { id: "device-card-capture", sample: "captura real" },
    Surface { id: "title-capture", sample: "HE65 V2 — captura real" },
    Surface { id: "footer-event-counter", sample: "1 evento(s)" },
    Surface { id: "capture-note", sample: "modo captura real: o mapa de teclas vem de uma leitura da placa (perfil 1), nenhum HID foi aberto" },
    Surface { id: "page-protocol-subtitle", sample: "frame 0x07 montado pelo codec" },
    Surface { id: "custom-layer-paragraph", sample: "o transporte devolve só o bloco do keymap (0x80, 128 slots de 4 bytes)" },
    Surface { id: "keymap-capture-warning", sample: "captura real: confirmar aqui só simula, porque nenhum HID está aberto" },
    Surface { id: "keymap-geometry-caption", sample: "66 teclas + knob · geometria do SVG (746×236)" },
    Surface { id: "settings-proven-line", sample: "0x84 · 0x86 · 0x89 · 0x91 responderam nesta placa" },
    Surface { id: "settings-protocol-paragraph", sample: "um frame por escrita, 10/100 ms, releitura e comparação" },
    Surface { id: "settings-source-note", sample: "fonte: fixture local (exemplo, não lido da placa)" },
    Surface { id: "settings-row-opcode", sample: "0x04 SET_PROFILE" },
    Surface { id: "settings-row-before", sample: "antes: perfil 1 · exemplo local" },
    Surface { id: "model-detection", sample: "Detecção do modelo" },
    Surface { id: "switch-catalogue", sample: "146 switches no catálogo" },
    Surface { id: "lod-table", sample: "Tabela do mouse · DPI, polling, motion sync, LOD" },
    Surface { id: "macro-budget", sample: "orçamento do fornecedor" },
    Surface { id: "frame-hex", sample: "frame 0x07 montado pelo código" },
];

/// The diagnostic legends one page declares, and the page that owns them.
///
/// A legend is an exact substring of what the page draws in diagnostic mode.
/// The sweep test paints every page twice and fails if any declared legend is
/// still on screen with the gate off — so a new protocol note has to be
/// declared here *and* gated to pass.
pub struct PageLegends {
    /// Page id, the same key the sweep test uses (`"iluminacao"`, …).
    pub page: &'static str,
    /// Exact text the diagnostic mode draws and the clean mode must not.
    pub legends: &'static [&'static str],
}

pub const PAGE_LEGENDS: &[PageLegends] = &[
    PageLegends {
        page: "iluminacao",
        legends: &[
            "0x07 SET_LEDPARAM",
            "Tecla de próximo/anterior de efeito",
            "0x0D 01 01 / 0x0D 01 02",
            "GET_LEDPARAM 0x87",
            "126 LEDs × 3 bytes",
            "Ler luz lateral (0x88)",
        ],
    },
    PageLegends {
        page: "tela",
        legends: &[
            "Tela do dispositivo",
            "Caminho do app: imagem 0x25",
            "Sincronização de hora · frame 0x28",
            "0x2B · byte cru, sem vocabulário publicado",
        ],
    },
    PageLegends {
        page: "calibracao",
        legends: &[
            "valores publicados no app v4",
            "0x09 byte 4 (25 ms)",
            "varredura 0x1C/0x1E do bloco",
            "Faixas físicas: travel/lift/RT",
        ],
    },
    PageLegends {
        page: "remapeamento",
        legends: &["frame SET_BUTTON", "GET_ALL_BUTTONS 0x81"],
    },
    PageLegends {
        page: "recuo",
        legends: &[
            "4 páginas (74 tiros)",
            "dry-run ligado: o plano não será enviado",
        ],
    },
    PageLegends {
        page: "fn",
        legends: &["GET_FN 0x90", "Ler camada Fn (0x90)"],
    },
    PageLegends {
        page: "backup",
        legends: &["API de regiões (schema 2)"],
    },
    PageLegends {
        page: "local",
        legends: &["dry-run padrão"],
    },
    PageLegends {
        page: "macro",
        legends: &[
            "frames de página (1 · header [0x0B",
            "0b 00 00 38",
            "Modo de reprodução (byte 1 do slot 0x09)",
            "slot 09",
            "Press to Play é o alias do modo press (`MacroMode",
        ],
    },
    PageLegends {
        page: "sobre",
        legends: &[
            "os detalhes técnicos que a sidebar não mostra",
            "leitura do keymap (8 páginas de 64 bytes)",
        ],
    },
];

/// The legends a page declared, or an empty slice for an unknown id.
pub fn legends_for(page: &str) -> &'static [&'static str] {
    PAGE_LEGENDS
        .iter()
        .find(|entry| entry.page == page)
        .map(|entry| entry.legends)
        .unwrap_or(&[])
}

/// The live gate, as last published by the shell.
pub fn enabled() -> bool {
    #[cfg(test)]
    if let Some(value) = TEST_GATE.with(std::cell::Cell::get) {
        return value;
    }
    LIVE.load(Ordering::Relaxed)
}

/// Publish the shell's decision for the current frame.
pub fn set_enabled(on: bool) {
    #[cfg(test)]
    TEST_GATE.with(|cell| cell.set(None));
    LIVE.store(on, Ordering::Relaxed);
}

#[cfg(test)]
thread_local! {
    /// A per-thread override so a test that paints a page reads the value it
    /// chose, while the rest of the suite runs in parallel with the gate off.
    static TEST_GATE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Test-only: pin the gate for this thread's paints.
#[cfg(test)]
pub fn pin_for_test(on: bool) {
    TEST_GATE.with(|cell| cell.set(Some(on)));
}

/// Test-only: drop the thread's pin and fall back to the process value.
#[cfg(test)]
pub fn unpin_for_test() {
    TEST_GATE.with(|cell| cell.set(None));
}

/// Startup decision: the environment variable or the `--debug` argument.
pub fn from_env() -> bool {
    from_values(std::env::var("EPOMAKER_GUI_DEBUG").ok().as_deref())
}

/// Pure form of [`from_env`], used by the test.
pub fn from_values(value: Option<&str>) -> bool {
    let from_var = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            !matches!(
                value.to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            )
        })
        .unwrap_or(false);
    from_var || std::env::args().any(|arg| arg == "--debug")
}

/// The diagnostic surfaces the gate lets through: all of them when on, none
/// when off. This is the list the regression test pins.
pub fn visible_surfaces(debug: bool) -> &'static [Surface] {
    if debug {
        SURFACES
    } else {
        &[]
    }
}

/// Draw `item` only when the gate is on.
#[inline]
pub fn only<T>(debug: bool, item: T) -> Option<T> {
    if debug {
        Some(item)
    } else {
        None
    }
}

/// The replacement text for a diagnostic string: the string itself with the
/// gate on, nothing at all with it off.
#[inline]
pub fn text(debug: bool, value: impl Into<String>) -> String {
    if debug {
        value.into()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_off_draws_no_diagnostic_surface() {
        assert!(visible_surfaces(false).is_empty());
        assert_eq!(only(false, "x"), None);
        assert_eq!(text(false, "captura real"), "");
    }

    #[test]
    fn flag_on_brings_every_surface_back() {
        let on = visible_surfaces(true);
        assert_eq!(on.len(), SURFACES.len());
        assert!(on.iter().any(|s| s.id == "settings-row-opcode"));
        assert!(on.iter().all(|s| !s.sample.is_empty()));
        assert_eq!(only(true, "x"), Some("x"));
        assert_eq!(text(true, "captura real"), "captura real");
    }

    #[test]
    fn the_environment_spelling_is_not_ambiguous() {
        for on in ["1", "true", "yes", "on", "2"] {
            assert!(from_values(Some(on)), "{on}");
        }
        for off in ["", "0", "false", "no", "off"] {
            assert!(!from_values(Some(off)), "{off:?}");
        }
        assert!(!from_values(None));
    }
}
