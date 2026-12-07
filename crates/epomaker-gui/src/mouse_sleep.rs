//! Mouse sleep / standby, the two CH585 timers the Settings tab was missing.
//!
//! The frames are the codec's (`ch585_codec::mouse_basic`): `0x06` SET 2.4G
//! sleep, `0x07` SET Bluetooth sleep, `0x86`/`0x87` the matching GETs. The wire
//! unit is seconds (`setWirelessSleepSeconds(t*60)` in the vendor UI); the
//! supplier's own control accepts `0..=65535`, and 0 means "never sleep". The
//! page edits minutes and shows the seconds it will send — the conversion is
//! explicit, not hidden.
//!
//! The write flow is the shared one: read the channel before, send one frame,
//! read it back, compare. Dry-run never touches [`MouseIo`].

use ch585_codec::mouse_basic;
use ch585_codec::Report;

use rust_i18n::t;

use crate::confirm::{ConfirmView, Confirmed};
use crate::frame::hex;
use crate::mouse::MouseIo;
use crate::writeflow::{self, TextMismatch, Verdict, WriteFlow};

/// Largest value the supplier's control accepts, in seconds.
pub const SLEEP_MAX_SECONDS: u16 = 65_535;
/// Seconds in the minute the page edits in.
pub const SECONDS_PER_MINUTE: u16 = 60;
/// Largest minute value the page offers (`65535 / 60`).
pub const SLEEP_MAX_MINUTES: u16 = SLEEP_MAX_SECONDS / SECONDS_PER_MINUTE;

/// Which of the two timers a plan changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepChannel {
    /// 2.4 GHz dongle link.
    Wireless,
    /// Bluetooth link.
    Bluetooth,
}

impl SleepChannel {
    pub fn label_pt(self) -> String {
        match self {
            SleepChannel::Wireless => t!("mouse_sleep.channel.wireless").into_owned(),
            SleepChannel::Bluetooth => t!("mouse_sleep.channel.bluetooth").into_owned(),
        }
    }

    /// `GET` frame (`0x86` / `0x87`).
    pub fn query(self) -> Result<Report, String> {
        let frame = match self {
            SleepChannel::Wireless => mouse_basic::get_sleep_24g(),
            SleepChannel::Bluetooth => mouse_basic::get_sleep_bt(),
        };
        frame
            .map(|frame| frame.into_report())
            .map_err(|error| error.to_string())
    }

    /// `SET` frame (`0x06` / `0x07`), value as u16 LE.
    pub fn frame(self, seconds: u16) -> Result<Report, String> {
        let frame = match self {
            SleepChannel::Wireless => mouse_basic::set_sleep_24g(seconds),
            SleepChannel::Bluetooth => mouse_basic::set_sleep_bt(seconds),
        };
        frame
            .map(|frame| frame.into_report())
            .map_err(|error| error.to_string())
    }

    /// `GET` opcode the reply must echo.
    pub fn opcode(self) -> u8 {
        match self {
            SleepChannel::Wireless => 0x86,
            SleepChannel::Bluetooth => 0x87,
        }
    }
}

/// Both timers, as one read produced them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MouseSleepValues {
    /// Seconds before the 2.4G link sleeps; 0 = never.
    pub wireless: u16,
    /// Seconds before the Bluetooth link sleeps; 0 = never.
    pub bluetooth: u16,
}

impl MouseSleepValues {
    /// Read both channels, one `GET` each. An echoed `GET` is reported as the
    /// reason for that channel, not as a value.
    pub fn read(io: &mut dyn MouseIo) -> Result<MouseSleepValues, String> {
        let wireless = read_channel(io, SleepChannel::Wireless)?;
        let bluetooth = read_channel(io, SleepChannel::Bluetooth)?;
        Ok(MouseSleepValues {
            wireless,
            bluetooth,
        })
    }

    pub fn seconds(&self, channel: SleepChannel) -> u16 {
        match channel {
            SleepChannel::Wireless => self.wireless,
            SleepChannel::Bluetooth => self.bluetooth,
        }
    }

    /// `mm:ss`/seconds line for the card.
    pub fn label(&self, channel: SleepChannel) -> String {
        label_seconds(self.seconds(channel))
    }
}

/// `0 s (desligado)` or `12 min (720 s)`.
pub fn label_seconds(seconds: u16) -> String {
    if seconds == 0 {
        return t!("mouse_sleep.seconds_off").into_owned();
    }
    let minutes = seconds / SECONDS_PER_MINUTE;
    let rest = seconds % SECONDS_PER_MINUTE;
    if rest == 0 {
        t!(
            "mouse_sleep.minutes_seconds",
            minutes = minutes,
            seconds = seconds
        )
        .into_owned()
    } else {
        t!("mouse_sleep.seconds", seconds = seconds).into_owned()
    }
}

/// The model's declared sleep range, or the supplier-wide range when the
/// record publishes none. The editor starts from this, so a 30 s sleep is
/// refused by a model that starts at 60 s instead of being snapped in silence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepEditor {
    pub min: u16,
    pub max: u16,
    /// Where the model says the value starts (`sleepTimers.*.sleep.default`).
    pub default_seconds: u16,
    /// `true` when the bounds came from the model record, not from the global
    /// `0..=65535`.
    pub from_model: bool,
}

impl SleepEditor {
    /// Editor bounds for a channel: the record's range when it publishes one,
    /// else the supplier-wide range with `from_model = false`.
    pub fn for_model(bounds: Option<crate::device::SleepBounds>) -> Self {
        match bounds {
            Some(bounds) => Self {
                min: bounds.min,
                max: bounds.max,
                default_seconds: bounds.default_seconds,
                from_model: true,
            },
            None => Self {
                min: 0,
                max: SLEEP_MAX_SECONDS,
                default_seconds: 0,
                from_model: false,
            },
        }
    }

    /// Clamp an edited value into the bounds; 0 stays 0 only when the model
    /// allows it.
    pub fn clamp(&self, seconds: u16) -> u16 {
        seconds.clamp(self.min, self.max.max(self.min))
    }

    /// One line for the field: the range and where it came from.
    pub fn range_line(&self) -> String {
        t!(
            "mouse_sleep.range",
            min = self.min,
            max = self.max,
            origin = if self.from_model {
                if crate::debug::enabled() {
                    "publicada pelo modelo em sleepTimers".to_string()
                } else {
                    t!("mouse_sleep.range_from_model").into_owned()
                }
            } else {
                t!("mouse_sleep.range_not_published").into_owned()
            }
        )
        .into_owned()
    }
}

/// Turn a minute value from the UI into wire seconds.
pub fn minutes_to_seconds(minutes: u16) -> u16 {
    minutes
        .saturating_mul(SECONDS_PER_MINUTE)
        .min(SLEEP_MAX_SECONDS)
}

/// Turn wire seconds into whole minutes for the editor.
pub fn seconds_to_minutes(seconds: u16) -> u16 {
    seconds / SECONDS_PER_MINUTE
}

fn read_channel(io: &mut dyn MouseIo, channel: SleepChannel) -> Result<u16, String> {
    let request = channel.query()?;
    let reply = io.read(&request)?;
    if reply == request {
        return Err(t!(
            "mouse_sleep.echo",
            opcode = format!("{:02x}", channel.opcode()),
            channel = channel.label_pt()
        )
        .into_owned());
    }
    mouse_basic::parse_sleep(channel.opcode(), &reply).map_err(|error| error.to_string())
}

/// One committed sleep change.
#[derive(Clone, Debug)]
pub struct MouseSleepPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub channel: SleepChannel,
    /// Wire value, seconds.
    pub seconds: u16,
    /// Value the read returned before the edit.
    pub before: Option<u16>,
    pub dry_run: bool,
}

impl MouseSleepPlan {
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        channel: SleepChannel,
        seconds: u16,
        before: Option<u16>,
        dry_run: bool,
    ) -> Result<MouseSleepPlan, String> {
        if seconds > SLEEP_MAX_SECONDS {
            return Err(t!(
                "mouse_sleep.out_of_range",
                channel = channel.label_pt(),
                seconds = seconds,
                max = SLEEP_MAX_SECONDS
            )
            .into_owned());
        }
        Ok(MouseSleepPlan {
            vendor_id,
            product_id,
            model: model.into(),
            channel,
            seconds,
            before,
            dry_run,
        })
    }

    pub fn confirm(self) -> ConfirmedMouseSleep {
        let view = ConfirmView::new(
            t!(
                "mouse_sleep.confirm_title",
                channel = self.channel.label_pt(),
                value = label_seconds(self.seconds)
            )
            .into_owned(),
            t!("common.confirm").into_owned(),
        )
        .row(
            t!("confirm.board").into_owned(),
            format!(
                "{:04x}:{:04x} {}",
                self.vendor_id, self.product_id, self.model
            ),
        )
        .row(
            t!("confirm.before").into_owned(),
            self.before
                .map(label_seconds)
                .unwrap_or_else(|| t!("common.not_read").into_owned()),
        )
        .row(
            t!("confirm.after").into_owned(),
            label_seconds(self.seconds),
        )
        .frame_caption(
            t!(
                "mouse_sleep.frame_caption",
                channel = self.channel.label_pt(),
                seconds = self.seconds
            )
            .into_owned(),
        )
        .frame(self.frame_hex())
        .hint(t!("mouse_sleep.hint").into_owned())
        .dry_run(self.dry_run);
        Confirmed::new(self, view)
    }

    pub fn frame(&self) -> Result<Report, String> {
        self.channel.frame(self.seconds)
    }

    pub fn frame_hex(&self) -> String {
        self.frame().map(|frame| hex(&frame)).unwrap_or_default()
    }
}

/// Proof the operator accepted: the shared token.
pub type ConfirmedMouseSleep = Confirmed<MouseSleepPlan>;

impl<'io> WriteFlow<dyn MouseIo + 'io> for MouseSleepPlan {
    type Before = u16;
    type ReadBack = u16;
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, io: &mut (dyn MouseIo + 'io)) -> Result<u16, String> {
        read_channel(io, self.channel)
    }

    fn send_all(&self, io: &mut (dyn MouseIo + 'io)) -> Result<usize, (usize, String)> {
        let frame = self.frame().map_err(|error| (0, error))?;
        io.write(&frame).map(|_| 1).map_err(|error| (0, error))
    }

    fn reread(&self, io: &mut (dyn MouseIo + 'io)) -> Result<u16, String> {
        read_channel(io, self.channel)
    }

    fn compare(&self, got: &u16) -> Verdict<TextMismatch> {
        if *got == self.seconds {
            Verdict::Landed
        } else {
            Verdict::Mismatch(TextMismatch {
                expected: label_seconds(self.seconds),
                got: label_seconds(*got),
            })
        }
    }

    fn simulated(&self) -> (Option<u16>, Option<u16>) {
        (self.before, None)
    }
}

/// One write: read before, one frame, read back, compare.
pub fn execute(io: &mut dyn MouseIo, accepted: &ConfirmedMouseSleep) -> SleepOutcome {
    let plan = accepted.plan();
    let flow = writeflow::run(plan, io);
    SleepOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// What a sleep write did.
#[derive(Clone, Debug, PartialEq)]
pub struct SleepOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub before: Option<u16>,
    pub read_back: Option<u16>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_uses_the_model_range_and_says_when_it_does_not_have_one() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let model = crate::device::SleepBounds {
            min: 60,
            max: 3_600,
            default_seconds: 300,
        };
        let editor = SleepEditor::for_model(Some(model));
        assert!(editor.from_model);
        assert_eq!(editor.clamp(5), 60);
        assert_eq!(editor.clamp(90), 90);
        assert_eq!(editor.clamp(9_000), 3_600);
        assert!(editor.range_line().contains("60..=3600"));
        assert!(editor.range_line().contains("publicada pelo modelo"));

        let open = SleepEditor::for_model(None);
        assert!(!open.from_model);
        assert_eq!(open.min, 0);
        assert_eq!(open.max, SLEEP_MAX_SECONDS);
        assert!(open.range_line().contains("não publica faixa"));
    }

    use ch585_codec::REPORT_LEN;

    struct FakeMouse {
        wireless: u16,
        bluetooth: u16,
        sent: Vec<Report>,
        reads: usize,
        echo: Option<u8>,
    }

    impl FakeMouse {
        fn new() -> Self {
            Self {
                wireless: 600,
                bluetooth: 900,
                sent: Vec::new(),
                reads: 0,
                echo: None,
            }
        }
    }

    impl MouseIo for FakeMouse {
        fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
            self.reads += 1;
            let opcode = request[0];
            if self.echo == Some(opcode) {
                return Ok(*request);
            }
            let value = match opcode {
                0x86 => self.wireless,
                0x87 => self.bluetooth,
                _ => 0,
            };
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = opcode;
            let [lo, hi] = value.to_le_bytes();
            reply[1] = lo;
            reply[2] = hi;
            Ok(reply)
        }

        fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            let value = u16::from_le_bytes([frame[1], frame[2]]);
            match frame[0] {
                0x06 => self.wireless = value,
                0x07 => self.bluetooth = value,
                other => return Err(format!("frame inesperado 0x{other:02x}")),
            }
            self.sent.push(*frame);
            Ok(())
        }
    }

    fn plan(channel: SleepChannel, seconds: u16) -> MouseSleepPlan {
        MouseSleepPlan::prepare(
            0x3151,
            0x503a,
            "EPOMAKER EM5 PRO",
            channel,
            seconds,
            Some(600),
            false,
        )
        .unwrap()
    }

    #[test]
    fn the_frames_are_the_codec_bytes_with_a_little_endian_u16() {
        let wireless = plan(SleepChannel::Wireless, 720).frame().unwrap();
        assert_eq!(
            &wireless[..3],
            &[0x06, 720u16.to_le_bytes()[0], 720u16.to_le_bytes()[1]]
        );
        let bluetooth = plan(SleepChannel::Bluetooth, 60).frame().unwrap();
        assert_eq!(&bluetooth[..3], &[0x07, 60, 0]);
        assert_eq!(SleepChannel::Wireless.query().unwrap()[0], 0x86);
        assert_eq!(SleepChannel::Bluetooth.query().unwrap()[0], 0x87);
    }

    #[test]
    fn minutes_and_seconds_convert_both_ways_without_overflow() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        assert_eq!(minutes_to_seconds(12), 720);
        assert_eq!(seconds_to_minutes(720), 12);
        assert_eq!(
            minutes_to_seconds(SLEEP_MAX_MINUTES + 100),
            SLEEP_MAX_SECONDS
        );
        assert_eq!(label_seconds(0), "0 s (desligado)");
        assert_eq!(label_seconds(720), "12 min (720 s)");
        assert_eq!(label_seconds(90), "90 s");
    }

    #[test]
    fn reading_returns_both_timers() {
        let mut io = FakeMouse::new();
        let values = MouseSleepValues::read(&mut io).unwrap();
        assert_eq!(values.wireless, 600);
        assert_eq!(values.bluetooth, 900);
        assert_eq!(values.label(SleepChannel::Wireless), "10 min (600 s)");
        // An echoed GET names the channel instead of inventing a value.
        io.echo = Some(0x87);
        let error = MouseSleepValues::read(&mut io).unwrap_err();
        assert!(error.contains("eco"), "{error}");
        assert!(error.contains("Bluetooth"), "{error}");
    }

    #[test]
    fn a_write_reads_back_and_confirms_one_frame() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let mut io = FakeMouse::new();
        let accepted = plan(SleepChannel::Wireless, 1800).confirm();
        let outcome = execute(&mut io, &accepted);
        assert_eq!(outcome.sent, 1);
        assert_eq!(io.sent.len(), 1);
        assert_eq!(outcome.before, Some(600));
        assert_eq!(outcome.read_back, Some(1800));
        assert_eq!(outcome.verdict, Verdict::Landed);
        assert_eq!(io.bluetooth, 900, "o outro canal não é tocado");
    }

    #[test]
    fn a_dry_run_sends_nothing_and_a_stubborn_board_is_a_mismatch() {
        let mut io = FakeMouse::new();
        let mut dry = plan(SleepChannel::Bluetooth, 120);
        dry.dry_run = true;
        let outcome = execute(&mut io, &dry.clone().confirm());
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
        assert!(!dry.frame_hex().is_empty());

        struct Stubborn(FakeMouse);
        impl MouseIo for Stubborn {
            fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
                self.0.read(request)
            }
            fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
        }
        let mut io = Stubborn(FakeMouse::new());
        assert!(matches!(
            execute(&mut io, &plan(SleepChannel::Wireless, 60).confirm()).verdict,
            Verdict::Mismatch(_)
        ));
    }
}
