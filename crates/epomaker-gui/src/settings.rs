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

use royuan_codec::config;
use royuan_codec::opcodes::{Family, Os};
use royuan_codec::read::{self, Framing, KbOption, SleepTime};
use royuan_codec::REPORT_LEN;

use crate::frame::hex;

/// What a settings row is, independent of the value it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Profile,
    Debounce,
    Sleep,
    AutoOs,
    KbOption,
}

/// One of the four settings the tab exposes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingKnob {
    Profile(u8),
    Debounce(u8),
    SleepTime(SleepTime),
    AutoOs(bool),
    KbOption(KbOption),
}

impl SettingKnob {
    pub fn kind(&self) -> SettingKind {
        match self {
            SettingKnob::Profile(_) => SettingKind::Profile,
            SettingKnob::Debounce(_) => SettingKind::Debounce,
            SettingKnob::SleepTime(_) => SettingKind::Sleep,
            SettingKnob::AutoOs(_) => SettingKind::AutoOs,
            SettingKnob::KbOption(_) => SettingKind::KbOption,
        }
    }

    pub fn label(&self) -> String {
        match self {
            SettingKnob::Profile(profile) => format!("perfil ativo := {}", profile + 1),
            SettingKnob::Debounce(ms) => format!("debounce := {ms} ms"),
            SettingKnob::SleepTime(sleep) => format!(
                "sleeptime := {}/{}/{}/{} min",
                sleep.time_bt, sleep.time_24, sleep.deep_bt, sleep.deep_24
            ),
            SettingKnob::AutoOs(on) => {
                format!("auto-OS := {}", if *on { "ligado" } else { "desligado" })
            }
            SettingKnob::KbOption(option) => format!(
                "kboption := os {:?} · fn {} · anti {} · rt {} ms · wasd {}",
                option.system,
                option.fn_index,
                option.anti_mistouch,
                option.rt_stab,
                option.wasd_swap
            ),
        }
    }

    pub fn field_name(&self) -> &'static str {
        match self {
            SettingKnob::Profile(_) => "perfil ativo",
            SettingKnob::Debounce(_) => "debounce",
            SettingKnob::SleepTime(_) => "sleeptime",
            SettingKnob::AutoOs(_) => "auto-OS",
            SettingKnob::KbOption(_) => "KB option",
        }
    }

    pub fn get_opcode(&self, family: Family) -> u8 {
        match self {
            SettingKnob::Profile(_) => family.profile_get(),
            SettingKnob::Debounce(_) => family.debounce_get(),
            SettingKnob::SleepTime(_) => family.sleep_get(),
            SettingKnob::AutoOs(_) => family.auto_os_get(),
            SettingKnob::KbOption(_) => family.options_get(),
        }
    }

    pub fn set_opcode(&self, family: Family) -> u8 {
        match self {
            SettingKnob::Profile(_) => family.profile_set(),
            SettingKnob::Debounce(_) => family.debounce_set(),
            SettingKnob::SleepTime(_) => family.sleep_set(),
            SettingKnob::AutoOs(_) => family.auto_os_set(),
            SettingKnob::KbOption(_) => family.options_set(),
        }
    }

    /// Encode the exact 64-byte `SET` frame, refusing what the wire cannot say.
    pub fn frame(&self, family: Family) -> Result<[u8; REPORT_LEN], String> {
        let report = match self {
            SettingKnob::Profile(profile) => {
                if *profile > 7 {
                    return Err(format!("perfil {profile}: o fio endereça 0..=7"));
                }
                config::encode_set_profile(family, *profile)
            }
            SettingKnob::Debounce(ms) => {
                if *ms == 0 {
                    return Err("debounce: 1..=255 ms".to_string());
                }
                config::encode_set_debounce(family, *ms)
            }
            SettingKnob::SleepTime(sleep) => config::encode_set_sleeptime(family, sleep),
            SettingKnob::AutoOs(on) => config::encode_set_auto_os(*on),
            SettingKnob::KbOption(option) => {
                if option.fn_index > 3 {
                    return Err(format!(
                        "KB option: índice Fn {} fora de 0..=3",
                        option.fn_index
                    ));
                }
                config::encode_set_kboption(family, option)
            }
        };
        report.map_err(|error| error.to_string())
    }
}

/// `GET` frame for a field, in the family's own opcode.
pub fn query_frame(family: Family, knob: &SettingKnob) -> Result<[u8; REPORT_LEN], String> {
    let opcode = match knob {
        SettingKnob::Profile(_) => family.profile_get(),
        SettingKnob::Debounce(_) => family.debounce_get(),
        SettingKnob::SleepTime(_) => family.sleep_get(),
        SettingKnob::AutoOs(_) => family.auto_os_get(),
        SettingKnob::KbOption(_) => family.options_get(),
    };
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
}

impl SettingValue {
    pub fn label(&self) -> String {
        match self {
            SettingValue::Profile(profile) => format!("perfil {}", profile + 1),
            SettingValue::Byte(value) => format!("{value}"),
            SettingValue::Sleep(sleep) => format!(
                "{}/{}/{}/{} min",
                sleep.time_bt, sleep.time_24, sleep.deep_bt, sleep.deep_24
            ),
            SettingValue::Flag(on) => {
                if *on {
                    "ligado".to_string()
                } else {
                    "desligado".to_string()
                }
            }
            SettingValue::KbOption(option) => format!(
                "{:?} · fn {} · anti {} · rt {} · wasd {}",
                option.system,
                option.fn_index,
                option.anti_mistouch,
                option.rt_stab,
                option.wasd_swap
            ),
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
        ConfirmedSetting { plan: self }
    }

    pub fn frame_hex(&self) -> String {
        hex(&self.frame)
    }

    pub fn header_hex(&self) -> String {
        hex(&self.frame[..14])
    }
}

/// Proof the operator answered the dialog.
#[derive(Clone, Debug)]
pub struct ConfirmedSetting {
    plan: SettingPlan,
}

impl ConfirmedSetting {
    pub fn plan(&self) -> &SettingPlan {
        &self.plan
    }
}

/// What a settings write did.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingVerdict {
    Simulated,
    Landed,
    Mismatch { expected: String, got: String },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingOutcome {
    pub verdict: SettingVerdict,
    pub sent: usize,
    pub before: Option<SettingValue>,
    pub read_back: Option<SettingValue>,
}

/// The hardware slice a settings write needs.
pub trait SettingIo {
    fn read(&mut self, request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String>;
    fn write(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
}

/// Refuses everything: dry-run must fail loudly if it ever touches hardware.
pub struct NullSettingIo;

impl SettingIo for NullSettingIo {
    fn read(&mut self, _request: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
    fn write(&mut self, _frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        Err("dry-run não abre o dispositivo".to_string())
    }
}

fn read_field(
    io: &mut dyn SettingIo,
    family: Family,
    knob: &SettingKnob,
) -> Result<SettingValue, String> {
    let request = query_frame(family, knob)?;
    let reply = io.read(&request)?;
    if reply == request {
        return Err(format!(
            "0x{:02x} {} voltou como eco: não suportada nesta placa (nada foi reenviado)",
            request[0],
            knob.field_name()
        ));
    }
    parse_value(family, knob, &reply)
}

/// One write: read before, one frame, read back, compare.
pub fn execute(io: &mut dyn SettingIo, accepted: &ConfirmedSetting) -> SettingOutcome {
    let plan = accepted.plan();
    if plan.dry_run {
        return SettingOutcome {
            verdict: SettingVerdict::Simulated,
            sent: 0,
            before: plan.before.clone(),
            read_back: None,
        };
    }
    let before = match read_field(io, plan.family, &plan.knob) {
        Ok(value) => value,
        Err(error) => {
            return SettingOutcome {
                verdict: SettingVerdict::Failed(error),
                sent: 0,
                before: None,
                read_back: None,
            }
        }
    };
    if let Err(error) = io.write(&plan.frame) {
        return SettingOutcome {
            verdict: SettingVerdict::Failed(error),
            sent: 0,
            before: Some(before),
            read_back: None,
        };
    }
    match read_field(io, plan.family, &plan.knob) {
        Ok(actual) => {
            let expected = expected_value(&plan.knob);
            let verdict = if actual == expected {
                SettingVerdict::Landed
            } else {
                SettingVerdict::Mismatch {
                    expected: expected.label(),
                    got: actual.label(),
                }
            };
            SettingOutcome {
                verdict,
                sent: 1,
                before: Some(before),
                read_back: Some(actual),
            }
        }
        Err(error) => SettingOutcome {
            verdict: SettingVerdict::Failed(error),
            sent: 1,
            before: Some(before),
            read_back: None,
        },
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
    /// Blocks the board refused, so their write stays locked.
    pub refused: Vec<SettingKind>,
    pub unsupported: Vec<String>,
}

impl SettingsSnapshot {
    /// Read all four blocks, one `GET` each; an echo marks that field
    /// unsupported without aborting the others.
    pub fn read(io: &mut dyn SettingIo, family: Family) -> SettingsSnapshot {
        let mut out = SettingsSnapshot::default();
        let probes: [SettingKnob; 5] = [
            SettingKnob::Profile(0),
            SettingKnob::Debounce(1),
            SettingKnob::SleepTime(SleepTime::vendor_default()),
            SettingKnob::AutoOs(false),
            SettingKnob::KbOption(default_kboption()),
        ];
        for knob in probes {
            match read_field(io, family, &knob) {
                Ok(SettingValue::Profile(profile)) => out.profile = Some(profile),
                Ok(SettingValue::Byte(ms)) => out.debounce = Some(ms),
                Ok(SettingValue::Sleep(sleep)) => out.sleep = Some(sleep),
                Ok(SettingValue::Flag(on)) => out.auto_os = Some(on),
                Ok(SettingValue::KbOption(option)) => out.kboption = Some(option),
                Err(error) => {
                    out.refused.push(knob.kind());
                    out.unsupported.push(error);
                }
            }
        }
        out
    }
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
        assert_eq!(outcome.verdict, SettingVerdict::Landed);
    }

    #[test]
    fn a_dry_run_setting_sends_nothing() {
        let mut plan = plan(SettingKnob::Debounce(8)).unwrap();
        plan.dry_run = true;
        let mut io = FakeSettings::new();
        let outcome = execute(&mut io, &plan.clone().confirm());
        assert_eq!(outcome.verdict, SettingVerdict::Simulated);
        assert_eq!(io.sent.len(), 0);
        assert_eq!(io.reads, 0);
        assert!(!plan.frame_hex().is_empty());
    }

    #[test]
    fn an_echoed_get_refuses_the_write_and_sends_nothing() {
        let plan = plan(SettingKnob::AutoOs(true)).unwrap();
        let mut io = FakeSettings::new();
        io.echo = Some(0x97);
        let outcome = execute(&mut io, &plan.confirm());
        assert_eq!(outcome.sent, 0);
        assert_eq!(io.sent.len(), 0);
        match outcome.verdict {
            SettingVerdict::Failed(error) => assert!(error.contains("eco"), "{error}"),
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
        assert!(matches!(outcome.verdict, SettingVerdict::Mismatch { .. }));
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
