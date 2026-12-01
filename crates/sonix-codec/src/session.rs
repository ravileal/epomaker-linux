//! Family-B session driver: START → preamble → data → COMMIT → FINISH.
//!
//! `docs/MACOS-800A.md:148-154`:
//!
//! > Every setting (effect, sleep, clock, custom mode, colour bank) is one
//! > session: START (04 18), the command preamble, its data packets, SAVE
//! > (04 02, flag 0), END (04 F0). Command replies must echo `04 <command>`
//! > with status 1 in byte 3; data replies echo their bytes and are not
//! > checked. END is sent after a failure too.
//!
//! `04 02` is named COMMIT and `04 F0` FINISH here, because what they do
//! inside the firmware is not established (`legacy.rs:153-161`: "adamauthor
//! and vespovios call them SAVE and END/FINISH; gha-projects … calls `04 F0`
//! 'save to flash' and `04 02` a commit with a checksum").

use crate::ack::ControlAck;
use crate::error::{Error, Result};
use crate::frame::{ControlFrame, PACKET_LEN};
use crate::transport::{HidTransport, Pacing};

/// Session begin. `legacy.rs:153`.
pub const CMD_START: u8 = 0x18;

/// Session commit / apply. `legacy.rs:159`.
pub const CMD_COMMIT: u8 = 0x02;

/// Session finish. `legacy.rs:160`.
pub const CMD_FINISH: u8 = 0xF0;

/// START flag for settings; the RGB sessions use 0.
///
/// `docs/MACOS-800A.md:157-160` — settings use 1, per-key RGB sessions use 0
/// ("the only flag verified for them").
pub const FLAG_SETTINGS: u16 = 1;

/// START/FINISH flag for the per-key RGB and image sessions.
pub const FLAG_RGB_AND_IMAGE: u16 = 0;

/// One feature-report exchange with pacing and a drained reply.
pub struct FeatureSession<'a, T: HidTransport> {
    transport: &'a mut T,
    pacing: Pacing,
}

impl<'a, T: HidTransport> FeatureSession<'a, T> {
    /// Wrap a transport. `pacing` should come from
    /// [`Pacing::for_profile`](crate::transport::Pacing::for_profile).
    pub fn new(transport: &'a mut T, pacing: Pacing) -> Self {
        Self { transport, pacing }
    }

    /// Pacing in force.
    pub const fn pacing(&self) -> Pacing {
        self.pacing
    }

    /// Borrow the underlying transport. Needed for the LCD page endpoint,
    /// which is a different interface from the control one but shares the same
    /// pacing budget.
    pub fn transport_mut(&mut self) -> &mut T {
        self.transport
    }

    /// Send one packet, wait, read the reply. The reply length is not
    /// enforced: some transports return a short prefix for data packets.
    ///
    /// `legacy.rs:127-139` — sleep 35 ms, `send_feature_report`, sleep 50 ms,
    /// `get_feature_report`.
    pub fn exchange(&mut self, packet: &[u8; PACKET_LEN]) -> Result<[u8; PACKET_LEN]> {
        self.transport.sleep_ms(self.pacing.pre_write_ms);
        self.transport.set_feature_report(packet)?;
        self.transport.sleep_ms(self.pacing.post_write_ms);
        let mut reply = [0u8; PACKET_LEN];
        let n = self.transport.get_feature_report(&mut reply)?;
        if n == 0 {
            return Err(Error::Transport(
                "feature read returned 0 bytes after a write".into(),
            ));
        }
        Ok(reply)
    }

    /// START with the busy retry loop.
    ///
    /// `legacy.rs:172-185`: up to [`Pacing::start_attempts`] attempts, 300 ms
    /// apart, treating an all-zero report or `04 18 00 FF` as busy.
    pub fn start(&mut self, flag: u16) -> Result<()> {
        let packet = ControlFrame::new(CMD_START, 0, flag).into_bytes();
        let mut attempts = 0;
        loop {
            attempts += 1;
            let reply = self.exchange(&packet)?;
            if ControlAck::looks_busy(&reply) {
                if attempts >= self.pacing.start_attempts {
                    return Err(Error::Busy { attempts });
                }
                self.transport.sleep_ms(self.pacing.start_retry_ms);
                continue;
            }
            return ControlAck::parse(&reply)?.require(CMD_START);
        }
    }

    /// Send a preamble and require its ack.
    pub fn preamble(&mut self, packet: &[u8; PACKET_LEN]) -> Result<()> {
        let reply = self.exchange(packet)?;
        ControlAck::parse(&reply)?.require(packet[1])
    }

    /// Send one data packet. Replies echo the data and carry no status, so
    /// nothing is validated (`docs/MACOS-800A.md:152-153`).
    pub fn data(&mut self, packet: &[u8; PACKET_LEN]) -> Result<()> {
        self.exchange(packet).map(|_| ())
    }

    /// COMMIT (`04 02`) and require its ack.
    pub fn commit(&mut self) -> Result<()> {
        let reply = self.exchange(&ControlFrame::new(CMD_COMMIT, 0, 0).into_bytes())?;
        ControlAck::parse(&reply)?.require(CMD_COMMIT)
    }

    /// FINISH (`04 F0`) and require its ack.
    pub fn finish(&mut self, flag: u16) -> Result<()> {
        let reply = self.exchange(&ControlFrame::new(CMD_FINISH, 0, flag).into_bytes())?;
        ControlAck::parse(&reply)?.require(CMD_FINISH)
    }

    /// A complete session. FINISH is attempted even when the body failed, and
    /// its own ack must also be good — that is what makes the *next* command
    /// land instead of being refused for ~2 s.
    pub fn transaction(
        &mut self,
        flag: u16,
        preamble: &[u8; PACKET_LEN],
        data: &[[u8; PACKET_LEN]],
    ) -> Result<()> {
        let body = (|| {
            self.start(flag)?;
            self.preamble(preamble)?;
            for packet in data {
                self.data(packet)?;
            }
            self.commit()
        })();
        let finished = self.finish(flag);
        body.and(finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Records every write and every requested delay, and answers from a
    /// scripted queue.
    #[derive(Default)]
    pub(crate) struct MockTransport {
        pub written: Vec<[u8; PACKET_LEN]>,
        pub delays: Vec<u32>,
        pub replies: VecDeque<[u8; PACKET_LEN]>,
        pub default_status: u8,
    }

    impl MockTransport {
        pub(crate) fn with_acks() -> Self {
            Self {
                default_status: 1,
                ..Self::default()
            }
        }
        pub(crate) fn push(&mut self, reply: [u8; PACKET_LEN]) {
            self.replies.push_back(reply);
        }
        /// Ack echoing whatever command byte was just written.
        fn echo_ack(packet: &[u8; PACKET_LEN], status: u8) -> [u8; PACKET_LEN] {
            let mut r = [0u8; PACKET_LEN];
            r[0] = 0x04;
            r[1] = packet[1];
            r[2] = packet[2];
            r[3] = status;
            r
        }
    }

    impl HidTransport for MockTransport {
        fn set_feature_report(&mut self, report: &[u8]) -> Result<()> {
            let mut p = [0u8; PACKET_LEN];
            p.copy_from_slice(&report[..PACKET_LEN.min(report.len())]);
            self.written.push(p);
            Ok(())
        }
        fn get_feature_report(&mut self, buf: &mut [u8]) -> Result<usize> {
            let reply = match self.replies.pop_front() {
                Some(r) => r,
                None => {
                    let last = *self.written.last().unwrap();
                    Self::echo_ack(&last, self.default_status)
                }
            };
            buf[..PACKET_LEN].copy_from_slice(&reply);
            Ok(PACKET_LEN)
        }
        fn sleep_ms(&mut self, ms: u32) {
            self.delays.push(ms);
        }
    }

    #[test]
    fn transaction_sends_the_documented_order() {
        let mut t = MockTransport::with_acks();
        let mut s = FeatureSession::new(&mut t, Pacing::FEATURE_VENDOR);
        let preamble = ControlFrame::new(0x13, 0, 1).into_bytes();
        let mode = ControlFrame::new(0x80, 0, 0).into_bytes();
        s.transaction(FLAG_SETTINGS, &preamble, &[mode]).unwrap();

        let cmds: Vec<(u8, u8, u16)> = t
            .written
            .iter()
            .map(|p| (p[1], p[2], u16::from_le_bytes([p[8], p[9]])))
            .collect();
        assert_eq!(
            cmds,
            vec![
                (0x18, 0, 1),  // START flag 1
                (0x13, 0, 1),  // preamble
                (0x80, 0, 0),  // mode data
                (0x02, 0, 0),  // COMMIT
                (0xF0, 0, 1),  // FINISH uses the session flag
            ]
        );
        // 35 before + 50 after each of the five exchanges.
        assert_eq!(t.delays, vec![35, 50, 35, 50, 35, 50, 35, 50, 35, 50]);
    }

    #[test]
    fn rgb_sessions_use_flag_zero() {
        let mut t = MockTransport::with_acks();
        let mut s = FeatureSession::new(&mut t, Pacing::FEATURE_VENDOR);
        s.start(FLAG_RGB_AND_IMAGE).unwrap();
        s.finish(FLAG_RGB_AND_IMAGE).unwrap();
        assert_eq!(t.written[0][8], 0);
        assert_eq!(t.written[0][9], 0);
        assert_eq!(t.written[1][8], 0);
    }

    #[test]
    fn finish_is_sent_even_when_commit_is_refused() {
        let mut t = MockTransport::with_acks();
        // START, preamble ok, data ok, COMMIT rejected.
        for packet in [
            ControlFrame::new(CMD_START, 0, 1).into_bytes(),
            ControlFrame::new(0x13, 0, 1).into_bytes(),
            ControlFrame::new(0x80, 0, 0).into_bytes(),
            ControlFrame::new(CMD_COMMIT, 0, 0).into_bytes(),
        ] {
            let mut r = [0u8; PACKET_LEN];
            r[0] = 0x04;
            r[1] = packet[1];
            r[3] = if packet[1] == CMD_COMMIT { 0xFF } else { 1 };
            t.push(r);
        }
        let mut s = FeatureSession::new(&mut t, Pacing::FEATURE_VENDOR);
        let preamble = ControlFrame::new(0x13, 0, 1).into_bytes();
        let data = ControlFrame::new(0x80, 0, 0).into_bytes();
        let err = s
            .transaction(FLAG_SETTINGS, &preamble, &[data])
            .unwrap_err();
        assert_eq!(
            err,
            Error::Rejected {
                command: CMD_COMMIT,
                status: 0xFF
            }
        );
        let last = *s.transport_mut().written.last().unwrap();
        assert_eq!(last[1], CMD_FINISH, "FINISH must still be attempted");
    }

    #[test]
    fn busy_start_is_retried_then_accepted() {
        let mut t = MockTransport::with_acks();
        let mut busy = [0u8; PACKET_LEN];
        busy[0] = 0x04;
        busy[1] = CMD_START;
        busy[3] = 0xFF;
        t.push(busy);
        t.push([0u8; PACKET_LEN]);
        let mut s = FeatureSession::new(&mut t, Pacing::FEATURE_VENDOR);
        s.start(FLAG_SETTINGS).unwrap();
        // Three START writes: busy, empty, accepted.
        assert_eq!(t.written.len(), 3);
        assert_eq!(t.delays, vec![35, 50, 300, 35, 50, 300, 35, 50]);
    }

    #[test]
    fn busy_start_gives_up_after_the_configured_attempts() {
        let mut t = MockTransport::with_acks();
        for _ in 0..3 {
            let mut busy = [0u8; PACKET_LEN];
            busy[0] = 0x04;
            busy[1] = CMD_START;
            busy[3] = 0xFF;
            t.push(busy);
        }
        let pacing = Pacing {
            start_attempts: 3,
            ..Pacing::FEATURE_VENDOR
        };
        let mut s = FeatureSession::new(&mut t, pacing);
        assert_eq!(s.start(FLAG_SETTINGS), Err(Error::Busy { attempts: 3 }));
        assert_eq!(t.written.len(), 3);
    }

    #[test]
    fn zero_length_feature_read_is_a_transport_error() {
        struct Silent;
        impl HidTransport for Silent {
            fn set_feature_report(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn get_feature_report(&mut self, _: &mut [u8]) -> Result<usize> {
                Ok(0)
            }
            fn sleep_ms(&mut self, _: u32) {}
        }
        let mut t = Silent;
        let mut s = FeatureSession::new(&mut t, Pacing::FEATURE_VENDOR);
        assert!(matches!(
            s.exchange(&ControlFrame::new(0x18, 0, 1).into_bytes()),
            Err(Error::Transport(_))
        ));
    }
}
