//! The keyboard settings screen's logic: profile, debounce, sleep timers,
//! auto-OS and the KB option block — one frame per change.
//!
//! The frames are the codec's (`royuan-codec::config` / `royuan-codec::read`),
//! the same ones `epomaker settings` and `epomaker profile` send. The GUI adds
//! the gate: nothing leaves without a [`ConfirmedSetting`], and every write
//! reads the block before, sends one frame, sleeps 10/100 ms, reads again and
//! compares the decoded value.
//!
//! Measured on the HE65 V2: `0x84`, `0x86`, `0x89` and `0x91` answer now, so a
//! field whose `GET` returns the request itself is reported as unsupported for
//! that board and its write is refused (without a readable "before" there is no
//! honest "after" to compare).

use rust_i18n::t;

use royuan_codec::config;
use royuan_codec::opcodes::{Family, Os};
use royuan_codec::read::{self, Framing, KbOption, SleepTime};
use royuan_codec::REPORT_LEN;

use crate::confirm::{ConfirmView, Confirmed};
use crate::frame::hex;
use crate::writeflow::{self, TextMismatch, Verdict, WriteFlow};

/// What a settings row is, independent of the value it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Profile,
    Debounce,
    Sleep,
    AutoOs,
    KbOption,
    ReportRate,
}

/// One of the settings the tab exposes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingKnob {
    Profile(u8),
    Debounce(u8),
    SleepTime(SleepTime),
    AutoOs(bool),
    KbOption(KbOption),
    /// `SET_REPORT 0x03` — gen2 only.
    ReportRate(read::ReportRate),
}

impl SettingKnob {
    pub fn kind(&self) -> SettingKind {
        match self {
            SettingKnob::Profile(_) => SettingKind::Profile,
            SettingKnob::Debounce(_) => SettingKind::Debounce,
            SettingKnob::SleepTime(_) => SettingKind::Sleep,
            SettingKnob::AutoOs(_) => SettingKind::AutoOs,
            SettingKnob::KbOption(_) => SettingKind::KbOption,
            SettingKnob::ReportRate(_) => SettingKind::ReportRate,
        }
    }

    pub fn label(&self) -> String {
        match self {
            SettingKnob::Profile(profile) => {
                t!("settings.knob_label.profile", profile = profile + 1).into_owned()
            }
            SettingKnob::Debounce(ms) => {
                t!("settings.knob_label.debounce", ms = ms).into_owned()
            }
            SettingKnob::SleepTime(sleep) => t!(
                "settings.knob_label.sleeptime",
                bt = sleep.time_bt,
                wireless = sleep.time_24,
                rest_bt = sleep.deep_bt,
                rest_24g = sleep.deep_24
            )
            .into_owned(),
            SettingKnob::AutoOs(on) => t!(
                "settings.knob_label.auto_os",
                state = if *on {
                    t!("common.on").into_owned()
                } else {
                    t!("common.off").into_owned()
                }
            )
            .into_owned(),
            SettingKnob::KbOption(option) => t!(
                "settings.knob_label.kboption",
                os = format!("{:?}", option.system),
                fn_index = option.fn_index,
                anti = option.anti_mistouch,
                rt = option.rt_stab,
                wasd = option.wasd_swap
            )
            .into_owned(),
            SettingKnob::ReportRate(rate) => {
                t!("settings.knob_label.report_rate", hz = rate.hz()).into_owned()
            }
        }
    }

    pub fn field_name(&self) -> String {
        match self {
            SettingKnob::Profile(_) => t!("settings.field.profile_active").into_owned(),
            SettingKnob::Debounce(_) => t!("mouse.field.debounce").into_owned(),
            SettingKnob::SleepTime(_) => t!("settings.field.sleeptime").into_owned(),
            SettingKnob::AutoOs(_) => t!("settings.field.auto_os").into_owned(),
            SettingKnob::KbOption(_) => t!("settings.field.kb_option").into_owned(),
            SettingKnob::ReportRate(_) => t!("settings.field.report_rate").into_owned(),
        }
    }

    pub fn get_opcode(&self, family: Family) -> Option<u8> {
        match self {
            SettingKnob::Profile(_) => Some(family.profile_get()),
            SettingKnob::Debounce(_) => Some(family.debounce_get()),
            SettingKnob::SleepTime(_) => Some(family.sleep_get()),
            SettingKnob::AutoOs(_) => Some(family.auto_os_get()),
            SettingKnob::KbOption(_) => Some(family.options_get()),
            SettingKnob::ReportRate(_) => family.report_rate().map(|(_, get)| get),
        }
    }

    pub fn set_opcode(&self, family: Family) -> Option<u8> {
        match self {
            SettingKnob::Profile(_) => Some(family.profile_set()),
            SettingKnob::Debounce(_) => Some(family.debounce_set()),
            SettingKnob::SleepTime(_) => Some(family.sleep_set()),
            SettingKnob::AutoOs(_) => Some(family.auto_os_set()),
            SettingKnob::KbOption(_) => Some(family.options_set()),
            SettingKnob::ReportRate(_) => family.report_rate().map(|(set, _)| set),
        }
    }

    /// Encode the exact 64-byte `SET` frame, refusing what the wire cannot say.
    pub fn frame(&self, family: Family) -> Result<[u8; REPORT_LEN], String> {
        let report = match self {
            SettingKnob::Profile(profile) => {
                if *profile > 7 {
                    return Err(
                        t!("wireless.error.profile_out_of_range", profile = profile)
                            .into_owned(),
                    );
                }
                config::encode_set_profile(family, *profile)
            }
            SettingKnob::Debounce(ms) => {
                if *ms == 0 {
                    return Err(t!("mouse.error_debounce_range").into_owned());
                }
                config::encode_set_debounce(family, *ms)
            }
            SettingKnob::SleepTime(sleep) => config::encode_set_sleeptime(family, sleep),
            SettingKnob::AutoOs(on) => config::encode_set_auto_os(*on),
            SettingKnob::KbOption(option) => {
                if option.fn_index > 3 {
                    return Err(t!(
                        "settings.error.fn_index_out_of_range",
                        index = option.fn_index
                    )
                    .into_owned());
                }
                config::encode_set_kboption(family, option)
            }
            SettingKnob::ReportRate(rate) => config::encode_set_report_rate(family, *rate),
        };
        report.map_err(|error| error.to_string())
    }
}

/// `GET` frame for a field, in the family's own opcode.
pub fn query_frame(family: Family, knob: &SettingKnob) -> Result<[u8; REPORT_LEN], String> {
    let opcode = knob.get_opcode(family).ok_or_else(|| {
        t!(
            "settings.error.no_report_rate_command",
            field = knob.field_name()
        )
        .into_owned()
    })?;
    read::build(opcode, &[], Framing::Classic).map_err(|error| error.to_string())
}

/// A decoded settings value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingValue {
    Profile(u8),
    Byte(u8),
    Sleep(SleepTime),
    Flag(bool),
    KbOption(KbOption),
    Rate(read::ReportRate),
}

impl SettingValue {
    pub fn label(&self) -> String {
        match self {
            SettingValue::Profile(profile) => {
                t!("settings.value.profile", profile = profile + 1).into_owned()
            }
            // O único campo byte do modelo é o debounce: o rótulo leva a
            // unidade para o "antes" do diálogo não sair como "antes 4".
            SettingValue::Byte(value) => format!("{value} ms"),
            SettingValue::Sleep(sleep) => t!(
                "settings.value.sleep",
                bt = sleep.time_bt,
                wireless = sleep.time_24,
                rest_bt = sleep.deep_bt,
                rest_24g = sleep.deep_24
            )
            .into_owned(),
            SettingValue::Flag(on) => {
                if *on {
                    t!("common.on").into_owned()
                } else {
                    t!("common.off").into_owned()
                }
            }
            SettingValue::KbOption(option) => t!(
                "settings.value.kboption",
                os = format!("{:?}", option.system),
                fn_index = option.fn_index,
                anti = option.anti_mistouch,
                rt = option.rt_stab,
                wasd = option.wasd_swap
            )
            .into_owned(),
            SettingValue::Rate(rate) => format!("{} Hz", rate.hz()),
        }
    }
}

/// Decode a `GET` reply into the field's value.
pub fn parse_value(
    family: Family,
    knob: &SettingKnob,
    reply: &[u8; REPORT_LEN],
) -> Result<SettingValue, String> {
    let decode = |value: Result<SettingValue, royuan_codec::Error>| {
        value.map_err(|error| error.to_string())
    };
    match knob {
        SettingKnob::Profile(_) => decode(
            read::decode_profile(reply).map(SettingValue::Profile),
        ),
        SettingKnob::Debounce(_) => decode(
            read::decode_debounce(family, reply).map(SettingValue::Byte),
        ),
        SettingKnob::SleepTime(_) => {
            decode(SleepTime::decode(reply).map(SettingValue::Sleep))
        }
        SettingKnob::AutoOs(_) => {
            decode(config::decode_auto_os(reply).map(SettingValue::Flag))
        }
        SettingKnob::KbOption(_) => {
            decode(KbOption::decode(reply).map(SettingValue::KbOption))
        }
        SettingKnob::ReportRate(_) => match read::decode_report_rate(reply) {
            Ok(Some(rate)) => Ok(SettingValue::Rate(rate)),
            Ok(None) => Err(
                t!("settings.error.rate_index_not_in_table").into_owned(),
            ),
            Err(error) => Err(error.to_string()),
        },
    }
}

/// The value a plan must read back.
pub fn expected_value(knob: &SettingKnob) -> SettingValue {
    match knob {
        SettingKnob::Profile(profile) => SettingValue::Profile(*profile),
        SettingKnob::Debounce(ms) => SettingValue::Byte(*ms),
        SettingKnob::SleepTime(sleep) => SettingValue::Sleep(sleep.clone()),
        SettingKnob::AutoOs(on) => SettingValue::Flag(*on),
        SettingKnob::KbOption(option) => SettingValue::KbOption(option.clone()),
        SettingKnob::ReportRate(rate) => SettingValue::Rate(*rate),
    }
}

/// One committed setting change.
#[derive(Clone, Debug)]
pub struct SettingPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub family: Family,
    pub knob: SettingKnob,
    /// The exact 64-byte feature report.
    pub frame: [u8; REPORT_LEN],
    /// Value the tab showed before the edit.
    pub before: Option<SettingValue>,
    pub dry_run: bool,
}

impl SettingPlan {
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        family: Family,
        knob: SettingKnob,
        before: Option<SettingValue>,
        dry_run: bool,
    ) -> Result<SettingPlan, String> {
        let frame = knob.frame(family)?;
        Ok(SettingPlan {
            vendor_id,
            product_id,
            model: model.into(),
            family,
            knob,
            frame,
            before,
            dry_run,
        })
    }

    /// The confirmation token; [`execute`] accepts only this.
    pub fn confirm(self) -> ConfirmedSetting {
        Confirmed::new(self, ConfirmView::default())
    }

    pub fn frame_hex(&self) -> String {
        hex(&self.frame)
    }

    pub fn header_hex(&self) -> String {
        hex(&self.frame[..14])
    }
}

/// Proof the operator answered the dialog: the shared generic token.
pub type ConfirmedSetting = Confirmed<SettingPlan>;

/// What a settings write did: the shared verdict plus the values around it.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub before: Option<SettingValue>,
    pub read_back: Option<SettingValue>,
}

/// The hardware slice a settings write needs.
pub trait SettingIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String>;
    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
}

fn read_field(
    io: &mut dyn SettingIo,
    family: Family,
    knob: &SettingKnob,
) -> Result<SettingValue, String> {
    let request = query_frame(family, knob)?;
    let reply = io.read(&request)?;
    if reply == request {
        return Err(t!(
            "settings.error.echo_reply",
            opcode = format!("{:02x}", request[0]),
            field = knob.field_name()
        )
        .into_owned());
    }
    parse_value(family, knob, &reply)
}

impl<'io> WriteFlow<dyn SettingIo + 'io> for SettingPlan {
    type Before = SettingValue;
    type ReadBack = SettingValue;
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, io: &mut (dyn SettingIo + 'io)) -> Result<SettingValue, String> {
        read_field(io, self.family, &self.knob)
    }

    fn send_all(&self, io: &mut (dyn SettingIo + 'io)) -> Result<usize, (usize, String)> {
        io.write(&self.frame).map(|_| 1).map_err(|error| (0, error))
    }

    fn reread(&self, io: &mut (dyn SettingIo + 'io)) -> Result<SettingValue, String> {
        read_field(io, self.family, &self.knob)
    }

    fn compare(&self, got: &SettingValue) -> Verdict<TextMismatch> {
        let expected = expected_value(&self.knob);
        if *got == expected {
            Verdict::Landed
        } else {
            Verdict::Mismatch(TextMismatch {
                expected: expected.label(),
                got: got.label(),
            })
        }
    }

    fn simulated(&self) -> (Option<SettingValue>, Option<SettingValue>) {
        (self.before.clone(), None)
    }
}

/// One write: read before, one frame, read back, compare.
pub fn execute(io: &mut dyn SettingIo, accepted: &ConfirmedSetting) -> SettingOutcome {
    let plan = accepted.plan();
    let flow = writeflow::run(plan, io);
    SettingOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// Everything one "Ler" pass produced.
#[derive(Clone, Debug, Default)]
pub struct SettingsSnapshot {
    pub profile: Option<u8>,
    pub debounce: Option<u8>,
    pub sleep: Option<SleepTime>,
    pub auto_os: Option<bool>,
    pub kboption: Option<KbOption>,
    /// Report rate, gen2 only; `None` when unread or unsupported.
    pub report_rate: Option<read::ReportRate>,
    /// Blocks the board refused, so their write stays locked.
    pub refused: Vec<SettingKind>,
    pub unsupported: Vec<String>,
}

impl SettingsSnapshot {
    /// Read all four blocks, one `GET` each; an echo marks that field
    /// unsupported without aborting the others.
    pub fn read(io: &mut dyn SettingIo, family: Family) -> SettingsSnapshot {
        let mut out = SettingsSnapshot::default();
        let probes: [SettingKnob; 6] = [
            SettingKnob::Profile(0),
            SettingKnob::Debounce(1),
            SettingKnob::SleepTime(SleepTime::vendor_default()),
            SettingKnob::AutoOs(false),
            SettingKnob::KbOption(default_kboption()),
            SettingKnob::ReportRate(read::ReportRate::Hz1000),
        ];
        for knob in probes {
            match read_field(io, family, &knob) {
                Ok(SettingValue::Profile(profile)) => out.profile = Some(profile),
                Ok(SettingValue::Byte(ms)) => out.debounce = Some(ms),
                Ok(SettingValue::Sleep(sleep)) => out.sleep = Some(sleep),
                Ok(SettingValue::Flag(on)) => out.auto_os = Some(on),
                Ok(SettingValue::KbOption(option)) => out.kboption = Some(option),
                Ok(SettingValue::Rate(rate)) => out.report_rate = Some(rate),
                Err(error) => {
                    out.refused.push(knob.kind());
                    out.unsupported.push(error);
                }
            }
        }
        out
    }
}

/// Map the catalogue's `polling_hz` values onto the codec's `ReportRate`.
///
/// The registry is the range: a board that lists only 125..1000 never gets an
/// 8000 Hz option, and a pair with no `polling_hz` value gets an empty list
/// (the tab then says the catalogue does not publish a range).
pub fn rates_from_hz(values: &[u16]) -> Vec<read::ReportRate> {
    use read::ReportRate;
    let mut out = Vec::new();
    for rate in [
        ReportRate::Hz8000,
        ReportRate::Hz4000,
        ReportRate::Hz2000,
        ReportRate::Hz1000,
        ReportRate::Hz500,
        ReportRate::Hz250,
        ReportRate::Hz125,
    ] {
        if values.contains(&(rate.hz() as u16)) {
            out.push(rate);
        }
    }
    out
}

/// The rates the embedded catalogue publishes for a USB pair.
pub fn rates_for_pair(vendor_id: u16, product_id: u16) -> Vec<read::ReportRate> {
    let registry = epomaker_registry::Registry::embedded();
    let mut values: Vec<u16> = Vec::new();
    for row in registry.capabilities_for_usb(vendor_id, product_id) {
        let Some(list) = row.polling_hz.value.as_ref() else {
            continue;
        };
        for hz in list {
            if !values.contains(hz) {
                values.push(*hz);
            }
        }
    }
    rates_from_hz(&values)
}

/// A neutral KB option for the read probe (the value is unused).
pub fn default_kboption() -> KbOption {
    KbOption {
        system: Os::Win,
        fn_index: 0,
        anti_mistouch: false,
        rt_stab: 0,
        wasd_swap: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(knob: SettingKnob) -> Result<SettingPlan, String> {
        SettingPlan::prepare(
            0x3151,
            0x5030,
            "EPOMAKER HE65 V2",
            Family::Gen2,
            knob,
            None,
            false,
        )
    }

    #[test]
    fn the_profile_frame_is_the_gen2_set_profile() {
        let plan = plan(SettingKnob::Profile(2)).unwrap();
        assert_eq!(&plan.frame[..2], &[0x04, 0x02]);
        let sum: u8 = plan.frame[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(plan.frame[7]), 0xFF);
    }

    #[test]
    fn the_debounce_frame_puts_the_value_in_byte_one_for_gen2() {
        let plan = plan(SettingKnob::Debounce(8)).unwrap();
        assert_eq!(&plan.frame[..2], &[0x06, 0x08]);
        assert_eq!(plan.frame[0], 0x06);
    }

    #[test]
    fn the_sleep_frame_carries_four_le16_at_8() {
        let sleep = SleepTime {
            time_bt: 60,
            time_24: 120,
            deep_bt: 180,
            deep_24: 240,
        };
        let plan = plan(SettingKnob::SleepTime(sleep)).unwrap();
        assert_eq!(plan.frame[0], 0x11);
        assert_eq!(u16::from_le_bytes([plan.frame[8], plan.frame[9]]), 60);
        assert_eq!(u16::from_le_bytes([plan.frame[10], plan.frame[11]]), 120);
        assert_eq!(u16::from_le_bytes([plan.frame[12], plan.frame[13]]), 180);
        assert_eq!(u16::from_le_bytes([plan.frame[14], plan.frame[15]]), 240);
    }

    #[test]
    fn the_kboption_frame_is_the_five_field_gen2_block() {
        let option = KbOption {
            system: Os::Mac,
            fn_index: 2,
            anti_mistouch: true,
            rt_stab: 50,
            wasd_swap: true,
        };
        let plan = plan(SettingKnob::KbOption(option)).unwrap();
        assert_eq!(plan.frame[0], 0x09);
        assert_eq!(&plan.frame[1..6], &[1, 2, 1, 2, 1]);
    }

    #[test]
    fn the_auto_os_frame_is_one_byte() {
        let plan = plan(SettingKnob::AutoOs(true)).unwrap();
        assert_eq!(&plan.frame[..2], &[0x17, 1]);
    }

    #[test]
    fn out_of_range_values_never_become_frames() {
        let error = plan(SettingKnob::Profile(8)).expect_err("perfil 8");
        assert!(error.contains("0..=7"), "{error}");

        let error = plan(SettingKnob::Debounce(0)).expect_err("debounce 0");
        assert!(error.contains("1..=255"), "{error}");

        let mut option = default_kboption();
        option.fn_index = 4;
        let error = plan(SettingKnob::KbOption(option.clone())).expect_err("fn 4");
        assert!(error.contains("0..=3"), "{error}");

        option.fn_index = 0;
        option.rt_stab = 30;
        let error = plan(SettingKnob::KbOption(option)).expect_err("rt fora do passo");
        assert!(!error.is_empty());

        // Report rate is gen2-only: yc500 must refuse instead of borrowing 0x03.
        let error = SettingPlan::prepare(
            0x3151,
            0x5030,
            "yc500",
            Family::Yc500,
            SettingKnob::ReportRate(read::ReportRate::Hz1000),
            None,
            false,
        )
        .expect_err("yc500 sem report rate");
        assert!(error.contains("report-rate"), "{error}");
    }

    #[test]
    fn the_report_rate_frame_puts_the_index_in_byte_two() {
        let plan = plan(SettingKnob::ReportRate(read::ReportRate::Hz1000)).unwrap();
        assert_eq!(&plan.frame[..3], &[0x03, 0x00, 0x03]);
        let query = query_frame(Family::Gen2, &SettingKnob::ReportRate(read::ReportRate::Hz500))
            .unwrap();
        assert_eq!(query[0], 0x83);
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = 0x83;
        reply[2] = read::ReportRate::Hz4000.index();
        assert_eq!(
            parse_value(
                Family::Gen2,
                &SettingKnob::ReportRate(read::ReportRate::Hz1000),
                &reply
            )
            .unwrap(),
            SettingValue::Rate(read::ReportRate::Hz4000)
        );
        // A yc500 query names the missing command instead of sending 0x83.
        assert!(query_frame(Family::Yc500, &SettingKnob::ReportRate(read::ReportRate::Hz1000))
            .unwrap_err()
            .contains("gen2"));
    }

    #[test]
    fn the_catalogue_range_filters_the_rates_the_tab_offers() {
        let all = rates_from_hz(&[125, 250, 500, 1000, 2000, 4000, 8000]);
        assert_eq!(all.len(), 7);
        assert_eq!(all[0], read::ReportRate::Hz8000);
        assert_eq!(all[6], read::ReportRate::Hz125);
        let standard = rates_from_hz(&[125, 250, 500, 1000]);
        assert_eq!(standard.len(), 4);
        assert!(!standard.contains(&read::ReportRate::Hz8000));
        assert!(rates_from_hz(&[]).is_empty());
        // The HE65 pair publishes the full range in the embedded registry.
        let pair = rates_for_pair(0x3151, 0x5030);
        assert_eq!(pair.len(), 7, "{pair:?}");
        assert!(pair.contains(&read::ReportRate::Hz8000));
        assert!(rates_for_pair(0xFFFF, 0xFFFF).is_empty());
    }

    #[test]
    fn the_yc500_debounce_keeps_the_value_in_byte_two() {
        let plan = SettingPlan::prepare(
            0x3151,
            0x5030,
            "yc500",
            Family::Yc500,
            SettingKnob::Debounce(6),
            None,
            false,
        )
        .unwrap();
        assert_eq!(plan.frame[0], 0x11);
        assert_eq!(plan.frame[1], 0);
        assert_eq!(plan.frame[2], 6);
    }

    /// A map of opcode → reply, with writes applied.
    struct FakeSettings {
        sent: Vec<[u8; REPORT_LEN]>,
        reads: usize,
        profile: u8,
        debounce: u8,
        sleep: SleepTime,
        auto_os: bool,
        rate_index: u8,
        echo: Option<u8>,
    }

    impl FakeSettings {
        fn new() -> Self {
            Self {
                sent: Vec::new(),
                reads: 0,
                profile: 0,
                debounce: 4,
                sleep: SleepTime::vendor_default(),
                auto_os: false,
                rate_index: read::ReportRate::Hz1000.index(),
                // Measured on the HE65 V2: GET_KBOPTION 0x89 answers with the
                // request itself, so the mock reproduces that.
                echo: Some(0x89),
            }
        }

        fn reply(&self, opcode: u8) -> [u8; REPORT_LEN] {
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = opcode;
            match opcode {
                0x84 => reply[1] = self.profile,
                0x86 => reply[1] = self.debounce,
                0x91 => {
                    reply[8..10].copy_from_slice(&self.sleep.time_bt.to_le_bytes());
                    reply[10..12].copy_from_slice(&self.sleep.time_24.to_le_bytes());
                    reply[12..14].copy_from_slice(&self.sleep.deep_bt.to_le_bytes());
                    reply[14..16].copy_from_slice(&self.sleep.deep_24.to_le_bytes());
                }
                0x97 => reply[1] = u8::from(self.auto_os),
                0x83 => reply[2] = self.rate_index,
                _ => {}
            }
            reply
        }
    }

    impl SettingIo for FakeSettings {
        fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
            self.reads += 1;
            if self.echo == Some(request[0]) {
                return Ok(*request);
            }
            Ok(self.reply(request[0]))
        }

        fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            match frame[0] {
                0x04 => self.profile = frame[1],
                0x06 => self.debounce = frame[1],
                0x11 => {
                    self.sleep = SleepTime {
                        time_bt: u16::from_le_bytes([frame[8], frame[9]]),
                        time_24: u16::from_le_bytes([frame[10], frame[11]]),
                        deep_bt: u16::from_le_bytes([frame[12], frame[13]]),
                        deep_24: u16::from_le_bytes([frame[14], frame[15]]),
                    };
                }
                0x17 => self.auto_os = frame[1] == 1,
                0x03 => self.rate_index = frame[2],
                other => return Err(format!("mock recusa SET 0x{other:02x}")),
            }
            self.sent.push(*frame);
            Ok(())
        }
    }

    #[test]
    fn a_setting_write_needs_the_confirmation_token_and_sends_one_frame() {
        let plan = plan(SettingKnob::Profile(2)).unwrap();
        let mut io = FakeSettings::new();
        let outcome = execute(&mut io, &plan.confirm());
        assert_eq!(outcome.sent, 1);
        assert_eq!(io.sent.len(), 1);
        assert_eq!(outcome.before, Some(SettingValue::Profile(0)));
        assert_eq!(outcome.read_back, Some(SettingValue::Profile(2)));
        assert_eq!(outcome.verdict, Verdict::Landed);
    }

    #[test]
    fn a_dry_run_setting_sends_nothing() {
        let mut plan = plan(SettingKnob::Debounce(8)).unwrap();
        plan.dry_run = true;
        let mut io = FakeSettings::new();
        let outcome = execute(&mut io, &plan.clone().confirm());
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
        assert!(!plan.frame_hex().is_empty());
    }

    #[test]
    fn an_echoed_get_refuses_the_write_and_sends_nothing() {
        let _locale_guard = crate::i18n::locale_test_lock();
        crate::i18n::set(crate::i18n::Locale::PtBr);
        let plan = plan(SettingKnob::AutoOs(true)).unwrap();
        let mut io = FakeSettings::new();
        io.echo = Some(0x97);
        let outcome = execute(&mut io, &plan.confirm());
        assert_eq!(outcome.sent, 0);
        assert_eq!(io.sent.len(), 0);
        match outcome.verdict {
            Verdict::Failed(error) => assert!(error.contains("eco"), "{error}"),
            other => panic!("esperava Failed, veio {other:?}"),
        }
    }

    #[test]
    fn a_stubborn_board_is_a_mismatch_not_a_success() {
        struct Stubborn(FakeSettings);
        impl SettingIo for Stubborn {
            fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
                self.0.read(request)
            }
            fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
                Ok(())
            }
        }
        let plan = plan(SettingKnob::Debounce(8)).unwrap();
        let mut io = Stubborn(FakeSettings::new());
        let outcome = execute(&mut io, &plan.confirm());
        assert!(matches!(outcome.verdict, Verdict::Mismatch(_)));
        assert_eq!(outcome.sent, 1);
    }

    #[test]
    fn the_snapshot_reads_the_four_measured_opcodes() {
        let mut io = FakeSettings::new();
        let snapshot = SettingsSnapshot::read(&mut io, Family::Gen2);
        assert_eq!(snapshot.profile, Some(0));
        assert_eq!(snapshot.debounce, Some(4));
        assert_eq!(snapshot.auto_os, Some(false));
        assert!(snapshot.sleep.is_some());
        assert_eq!(snapshot.kboption, None);
        assert_eq!(snapshot.report_rate, Some(read::ReportRate::Hz1000));
        assert_eq!(snapshot.unsupported.len(), 1, "0x89 não respondido no mock");
        assert_eq!(snapshot.refused, vec![SettingKind::KbOption]);
        assert!(!snapshot.refused.contains(&SettingKind::Debounce));
    }

    #[test]
    fn the_query_frame_uses_the_family_opcode() {
        let gen2 = query_frame(Family::Gen2, &SettingKnob::Debounce(4)).unwrap();
        assert_eq!(gen2[0], 0x86);
        let yc = query_frame(Family::Yc500, &SettingKnob::Debounce(4)).unwrap();
        assert_eq!(yc[0], 0x91);
        let sleep = query_frame(Family::Yc500, &SettingKnob::SleepTime(SleepTime::vendor_default())).unwrap();
        assert_eq!(sleep[0], 0x92);
    }
}
