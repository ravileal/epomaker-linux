//! Magnetic mouse: the live travel check and the "press to the bottom" wizard.
//!
//! Both read the same read-only evdev stream the mouse test screen already
//! opens — no grab, no write, no HID. The two answers are deliberately apart:
//!
//! * **Travel time** is measurable: the kernel timestamps the press and the
//!   release, so the hold in milliseconds is real. **Travel in millimetres is
//!   not**: evdev delivers a button bit, not the analog depth the board
//!   reports in `MagneticParams`, so no millimetre figure is ever derived here.
//! * **The press-to-bottom wizard** only gates progress on a real press and a
//!   minimum hold; it sends nothing. The `0x40`/`0x41` calibration frames stay
//!   behind the existing confirmation in [`crate::mouse_magnetic`].
//!
//! The wizard's dot is local (it appears when the hold reaches the threshold),
//! and the page says so: the vendor's dot is its own indicator, not a reply we
//! can read without a capture of the acknowledgement.

use rust_i18n::t;

use crate::mouse_diagram::MousePart;
use crate::rawinput::RawEvent;

/// Shortest hold the wizard accepts, in milliseconds. The vendor asks the
/// operator to hold "until the dot appears"; 250 ms is long enough to be a
/// deliberate bottom-out and short enough not to tire the hand.
pub const WIZARD_MIN_HOLD_MS: i64 = 250;

/// One measured press: from the press edge to the release edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TravelSample {
    pub part: MousePart,
    pub press_ms: i64,
    pub release_ms: i64,
    /// `release_ms - press_ms`, never negative.
    pub hold_ms: i64,
}

/// The two-button live travel check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TravelLive {
    /// Samples in arrival order, both buttons mixed.
    pub samples: Vec<TravelSample>,
    /// Button currently held: (part, press timestamp).
    pub open: Option<(MousePart, i64)>,
    /// Events ignored because they are not a left/right button edge.
    pub ignored: u32,
}

impl TravelLive {
    /// Feed one evdev event. Only `EV_KEY` edges of the left/right buttons
    /// count; auto-repeat (`value == 2`) and relative axes are ignored.
    pub fn observe(&mut self, event: &RawEvent) {
        if event.relative || event.value == 2 {
            self.ignored += 1;
            return;
        }
        let Some(part) = MousePart::from_evdev(event.code) else {
            self.ignored += 1;
            return;
        };
        if !matches!(part, MousePart::Left | MousePart::Right) {
            self.ignored += 1;
            return;
        }
        match event.value {
            1 => {
                // A second press before a release replaces the open sample and
                // is counted as ignored, so a lost release never yields a
                // negative or invented hold.
                if self.open.replace((part, event.at_ms)).is_some() {
                    self.ignored += 1;
                }
            }
            0 => {
                let Some((pressed, press_ms)) = self.open.take() else {
                    self.ignored += 1;
                    return;
                };
                if pressed != part {
                    // Release of the other button with a press of this one
                    // open: keep the open press, count the stray release.
                    self.open = Some((pressed, press_ms));
                    self.ignored += 1;
                    return;
                }
                self.samples.push(TravelSample {
                    part,
                    press_ms,
                    release_ms: event.at_ms,
                    hold_ms: (event.at_ms - press_ms).max(0),
                });
            }
            _ => self.ignored += 1,
        }
    }

    /// Hold times for one button, in order.
    pub fn holds(&self, part: MousePart) -> Vec<i64> {
        self.samples
            .iter()
            .filter(|sample| sample.part == part)
            .map(|sample| sample.hold_ms)
            .collect()
    }

    /// `(count, min, max, mean)` for one button, or `None` with no sample.
    pub fn summary(&self, part: MousePart) -> Option<(usize, i64, i64, i64)> {
        let holds = self.holds(part);
        if holds.is_empty() {
            return None;
        }
        let sum: i64 = holds.iter().sum();
        Some((
            holds.len(),
            *holds.iter().min().unwrap(),
            *holds.iter().max().unwrap(),
            sum / holds.len() as i64,
        ))
    }

    /// Line for the card. Millimetres are declared absent, not estimated.
    pub fn line(&self, part: MousePart) -> String {
        match self.summary(part) {
            Some((count, min, max, mean)) => t!(
                "magnetic.live.summary",
                part = part_name(part),
                count = count,
                min = min,
                max = max,
                mean = mean
            )
            .into_owned(),
            None => t!(
                "magnetic.live.summary_none",
                part = part_name(part)
            )
            .into_owned(),
        }
    }
}

fn part_name(part: MousePart) -> String {
    match part {
        MousePart::Left => t!("magnetic.live.button_left").into_owned(),
        MousePart::Right => t!("magnetic.live.button_right").into_owned(),
        _ => t!("magnetic.live.button_generic").into_owned(),
    }
}

/// One step of the "press each button to the bottom" wizard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardStep {
    Left,
    Right,
    Done,
}

impl WizardStep {
    pub fn part(self) -> Option<MousePart> {
        match self {
            WizardStep::Left => Some(MousePart::Left),
            WizardStep::Right => Some(MousePart::Right),
            WizardStep::Done => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WizardStep::Left => "1/2 · pressione o botão esquerdo até o fundo e segure",
            WizardStep::Right => "2/2 · pressione o botão direito até o fundo e segure",
            WizardStep::Done => "os dois botões passaram pelo fundo; nada foi enviado",
        }
    }

    /// Localized form of [`WizardStep::label`] for the screen.
    pub fn label_localized(self) -> String {
        match self {
            WizardStep::Left => t!("magnetic.wizard.left").into_owned(),
            WizardStep::Right => t!("magnetic.wizard.right").into_owned(),
            WizardStep::Done => t!("magnetic.wizard.done").into_owned(),
        }
    }
}

/// State of the two-button wizard. Pure: `observe` takes evdev edges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BottomWizard {
    step: WizardStep,
    /// Press timestamp of the button being held, if any.
    holding: Option<i64>,
    /// Short releases counted for the current button ("you may press buttons
    /// repeatedly"); shown so the operator knows the press registered.
    retries: u32,
    /// Total holds accepted, 0..=2.
    completed: u32,
}

impl Default for BottomWizard {
    fn default() -> Self {
        Self {
            step: WizardStep::Left,
            holding: None,
            retries: 0,
            completed: 0,
        }
    }
}

impl BottomWizard {
    pub fn step(&self) -> WizardStep {
        self.step
    }

    /// `0..=2` — one point per button that reached the bottom.
    pub fn progress(&self) -> u32 {
        self.completed
    }

    pub fn is_done(&self) -> bool {
        self.step == WizardStep::Done
    }

    pub fn retries(&self) -> u32 {
        self.retries
    }

    /// True while the expected button is down and the dot should be lit.
    pub fn dot_lit(&self, now_ms: i64) -> bool {
        self.holding
            .is_some_and(|since| now_ms - since >= WIZARD_MIN_HOLD_MS)
    }

    /// Feed one event. A release before the threshold keeps the same step and
    /// counts a retry; a hold that reaches it advances to the next button.
    pub fn observe(&mut self, event: &RawEvent) {
        if event.relative || event.value == 2 {
            return;
        }
        let Some(expected) = self.step.part() else {
            return;
        };
        if MousePart::from_evdev(event.code) != Some(expected) {
            return;
        }
        match event.value {
            1 => {
                if self.holding.is_none() {
                    self.holding = Some(event.at_ms);
                }
            }
            0 => {
                let Some(since) = self.holding.take() else {
                    return;
                };
                if event.at_ms - since >= WIZARD_MIN_HOLD_MS {
                    self.completed += 1;
                    self.retries = 0;
                    self.step = match self.step {
                        WizardStep::Left => WizardStep::Right,
                        WizardStep::Right => WizardStep::Done,
                        WizardStep::Done => WizardStep::Done,
                    };
                } else {
                    self.retries += 1;
                }
            }
            _ => {}
        }
    }

    /// The line under the wizard: progress plus the honest note that the dot
    /// is local and no frame leaves this card.
    pub fn line(&self) -> String {
        t!(
            "magnetic.wizard.line",
            step = self.step.label_localized(),
            progress = self.progress(),
            ms = WIZARD_MIN_HOLD_MS
        )
        .into_owned()
    }
}

/// The page-side driver: one read-only RawPanel plus the two pure observers.
///
/// The panel is the same one the mouse test screen uses; opening it here does
/// not grab the device, and closing it drops the reader.
pub struct LiveMag {
    pub panel: crate::rawinput::RawPanel,
    pub live: TravelLive,
    pub wizard: BottomWizard,
    pub open: bool,
    consumed: usize,
}

impl Default for LiveMag {
    fn default() -> Self {
        Self {
            panel: crate::rawinput::RawPanel::new(crate::rawinput::InputKind::Mouse),
            live: TravelLive::default(),
            wizard: BottomWizard::default(),
            open: false,
            consumed: 0,
        }
    }
}

impl LiveMag {
    /// Scan and start reading the pair's evdev nodes. Read-only.
    pub fn start(&mut self, vendor_id: u16, product_id: u16) -> Result<(), String> {
        self.panel.clear();
        self.panel.scan(vendor_id, product_id);
        if self.panel.nodes.is_empty() {
            return Err(t!(
                "magnetic.live.no_evdev_node",
                pair = format!("{vendor_id:04x}:{product_id:04x}")
            )
            .into_owned());
        }
        self.panel.start()?;
        self.live = TravelLive::default();
        self.wizard = BottomWizard::default();
        self.consumed = 0;
        self.open = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.panel.stop();
        self.open = false;
    }

    /// Drain new events into both observers. `true` when anything arrived.
    pub fn poll(&mut self) -> bool {
        if !self.open {
            return false;
        }
        let arrived = self.panel.drain();
        let fresh: Vec<RawEvent> = self
            .panel
            .events
            .get(self.consumed..)
            .unwrap_or(&[])
            .to_vec();
        for event in &fresh {
            self.live.observe(event);
            self.wizard.observe(event);
        }
        self.consumed = self.panel.events.len();
        arrived
    }

    /// Reset the counters without closing the node.
    pub fn reset(&mut self) {
        self.live = TravelLive::default();
        self.wizard = BottomWizard::default();
        self.consumed = self.panel.events.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(code: u16, value: i32, at_ms: i64) -> RawEvent {
        RawEvent {
            code,
            label: None,
            value,
            at_ms,
            at: String::new(),
            relative: false,
            layer: 1,
            synthetic: false,
        }
    }

    #[test]
    fn travel_time_is_measured_and_millimetres_are_declared_absent() {
        let mut live = TravelLive::default();
        live.observe(&event(0x110, 1, 1_000));
        live.observe(&event(0x110, 0, 1_042));
        live.observe(&event(0x111, 1, 2_000));
        live.observe(&event(0x111, 0, 2_131));
        assert_eq!(live.holds(MousePart::Left), vec![42]);
        assert_eq!(live.holds(MousePart::Right), vec![131]);
        assert_eq!(live.summary(MousePart::Left), Some((1, 42, 42, 42)));
        let line = live.line(MousePart::Right);
        assert!(line.contains("131 ms"));
        assert!(line.contains("mm não é derivável do evdev"));
        assert!(!line.contains("mm)"), "nenhum milímetro inventado: {line}");
    }

    #[test]
    fn a_lost_release_never_produces_a_negative_hold_and_stray_edges_are_counted() {
        let mut live = TravelLive::default();
        live.observe(&event(0x110, 1, 100));
        live.observe(&event(0x110, 1, 150)); // segunda pressão sem release
        live.observe(&event(0x110, 0, 260));
        assert_eq!(live.holds(MousePart::Left), vec![110]);
        assert!(live.samples.iter().all(|sample| sample.hold_ms >= 0));
        assert!(live.ignored >= 1);

        live.observe(&event(0x111, 0, 300)); // release sem press
        assert_eq!(live.holds(MousePart::Right), Vec::<i64>::new());
        assert!(live.ignored >= 2);

        // Eixo relativo e auto-repeat não entram.
        let mut wheel = event(0x00, 1, 400);
        wheel.relative = true;
        live.observe(&wheel);
        live.observe(&event(0x110, 2, 450));
        assert_eq!(live.samples.len(), 1);
    }

    #[test]
    fn the_wizard_walks_left_then_right_and_needs_a_real_hold() {
        let mut wizard = BottomWizard::default();
        assert_eq!(wizard.step(), WizardStep::Left);
        assert_eq!(wizard.progress(), 0);

        // Solta cedo: não avança, conta tentativa.
        wizard.observe(&event(0x110, 1, 1_000));
        wizard.observe(&event(0x110, 0, 1_100));
        assert_eq!(wizard.step(), WizardStep::Left);
        assert_eq!(wizard.retries(), 1);
        assert_eq!(wizard.progress(), 0);

        // Segura o suficiente: ponto acende e avança.
        wizard.observe(&event(0x110, 1, 2_000));
        assert!(!wizard.dot_lit(2_100));
        assert!(wizard.dot_lit(2_000 + WIZARD_MIN_HOLD_MS));
        wizard.observe(&event(0x110, 0, 2_400));
        assert_eq!(wizard.step(), WizardStep::Right);
        assert_eq!(wizard.progress(), 1);
        assert_eq!(wizard.retries(), 0);

        // Botão errado não conta.
        wizard.observe(&event(0x110, 1, 3_000));
        wizard.observe(&event(0x110, 0, 3_400));
        assert_eq!(wizard.progress(), 1);

        wizard.observe(&event(0x111, 1, 4_000));
        wizard.observe(&event(0x111, 0, 4_300));
        assert_eq!(wizard.step(), WizardStep::Done);
        assert_eq!(wizard.progress(), 2);
        assert!(wizard.is_done());

        let line = wizard.line();
        assert!(line.contains("2/2"));
        assert!(line.contains("ponto local"));
        assert!(line.contains("nada é enviado"));
    }
}
