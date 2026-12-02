//! The kernel side: `/dev/uhid`, the `UHID_*` event protocol, and the server
//! loop that answers it.
//!
//! The ABI is the one in `linux/uhid.h` for this kernel (7.x): the events are
//! packed, the union starts at byte 4, `UHID_GET_REPORT` carries only
//! `(id, rnum, rtype)` and its reply carries the report bytes. Feature reports
//! travel with the report ID as byte 0 of the raw buffer, which is why the
//! firmware answers 65 bytes (`0x00` + the 64-byte frame) and the request is
//! parsed from byte 1.
//!
//! [`Server`] owns the read loop. It is non-blocking plus `poll(2)`, so
//! [`Server::shutdown`] is a flag write and a `UHID_DESTROY`, never a signal
//! that has to interrupt a stuck `read`.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde_json::json;

use crate::descriptor::REPORT_LEN;
use crate::handler::Handler;
use crate::log::{hex, line, SharedLogger};

/// `UHID_DESTROY`.
pub const DESTROY: u32 = 1;
/// `UHID_START`.
pub const START: u32 = 2;
/// `UHID_STOP`.
pub const STOP: u32 = 3;
/// `UHID_OPEN`.
pub const OPEN: u32 = 4;
/// `UHID_CLOSE`.
pub const CLOSE: u32 = 5;
/// `UHID_OUTPUT`.
pub const OUTPUT: u32 = 6;
/// `UHID_GET_REPORT`.
pub const GET_REPORT: u32 = 9;
/// `UHID_GET_REPORT_REPLY`.
pub const GET_REPORT_REPLY: u32 = 10;
/// `UHID_CREATE2`.
pub const CREATE2: u32 = 11;
/// `UHID_INPUT2`.
pub const INPUT2: u32 = 12;
/// `UHID_SET_REPORT`.
pub const SET_REPORT: u32 = 13;
/// `UHID_SET_REPORT_REPLY`.
pub const SET_REPORT_REPLY: u32 = 14;

/// `UHID_FEATURE_REPORT`.
pub const FEATURE_REPORT: u8 = 0;
/// `UHID_OUTPUT_REPORT`.
pub const OUTPUT_REPORT: u8 = 1;

/// `UHID_DATA_MAX`.
pub const DATA_MAX: usize = 4096;
/// `sizeof(struct uhid_create2_req)`.
pub const CREATE2_LEN: usize = 4372;
/// `sizeof(struct uhid_event)`: type plus the largest union member.
pub const EVENT_SIZE: usize = 4 + CREATE2_LEN;

// Offsets inside the packed event, union starting at byte 4.
const CREATE2_RD_SIZE: usize = 260;
const CREATE2_BUS: usize = 262;
const CREATE2_VENDOR: usize = 264;
const CREATE2_PRODUCT: usize = 268;
const CREATE2_VERSION: usize = 272;
const CREATE2_COUNTRY: usize = 276;
const CREATE2_RD_DATA: usize = 280;

/// One event read from `/dev/uhid`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    Stop,
    Open,
    Close,
    Destroy,
    Output {
        size: usize,
        rtype: u8,
        data: Vec<u8>,
    },
    GetReport {
        id: u32,
        rnum: u8,
        rtype: u8,
    },
    SetReport {
        id: u32,
        rnum: u8,
        rtype: u8,
        data: Vec<u8>,
    },
    Other(u32),
}

fn u32_at(buf: &[u8], offset: usize) -> io::Result<u32> {
    let bytes = buf
        .get(offset..offset + 4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "event truncado (u32)"))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn u16_at(buf: &[u8], offset: usize) -> io::Result<u16> {
    let bytes = buf
        .get(offset..offset + 2)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "event truncado (u16)"))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u8_at(buf: &[u8], offset: usize) -> io::Result<u8> {
    buf.get(offset)
        .copied()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "event truncado (u8)"))
}

/// Parse one kernel event.
pub fn parse_event(buf: &[u8]) -> io::Result<Event> {
    let event_type = u32_at(buf, 0)?;
    Ok(match event_type {
        START => Event::Start,
        STOP => Event::Stop,
        OPEN => Event::Open,
        CLOSE => Event::Close,
        DESTROY => Event::Destroy,
        OUTPUT => {
            let size = u16_at(buf, 4 + DATA_MAX)? as usize;
            let rtype = u8_at(buf, 4 + DATA_MAX + 2)?;
            let data = buf
                .get(4..4 + size.min(DATA_MAX))
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "output truncado"))?
                .to_vec();
            Event::Output { size, rtype, data }
        }
        GET_REPORT => Event::GetReport {
            id: u32_at(buf, 4)?,
            rnum: u8_at(buf, 8)?,
            rtype: u8_at(buf, 9)?,
        },
        SET_REPORT => {
            let id = u32_at(buf, 4)?;
            let rnum = u8_at(buf, 8)?;
            let rtype = u8_at(buf, 9)?;
            let size = u16_at(buf, 10)? as usize;
            if size > DATA_MAX {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "SET_REPORT maior que UHID_DATA_MAX",
                ));
            }
            let data = buf
                .get(12..12 + size)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "set truncado"))?
                .to_vec();
            Event::SetReport {
                id,
                rnum,
                rtype,
                data,
            }
        }
        other => Event::Other(other),
    })
}

fn open_uhid(path: &Path) -> io::Result<OwnedFd> {
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "caminho com NUL"))?;
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn write_all(fd: RawFd, mut buf: &[u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let written = unsafe { libc::write(fd, buf.as_ptr() as *const libc::c_void, buf.len()) };
        if written < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if written == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "write devolveu 0"));
        }
        buf = &buf[written as usize..];
    }
    Ok(())
}

fn read_some(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        let read = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if read < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        return Ok(read as usize);
    }
}

fn poll_readable(fd: RawFd, timeout_ms: i32) -> io::Result<bool> {
    let mut pollfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let ready = unsafe { libc::poll(&mut pollfd, 1, timeout_ms) };
    if ready < 0 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::Interrupted {
            return Ok(false);
        }
        return Err(error);
    }
    Ok(ready > 0 && (pollfd.revents & libc::POLLIN) != 0)
}

/// A created UHID device.
pub struct UhidDevice {
    fd: Arc<OwnedFd>,
    vendor_id: u16,
    product_id: u16,
}

impl UhidDevice {
    /// Open `/dev/uhid`, publish the descriptor and wait for `UHID_START`.
    pub fn create(
        descriptor: &[u8],
        name: &str,
        vendor_id: u16,
        product_id: u16,
        bus: u16,
        phys: &str,
    ) -> io::Result<Self> {
        if descriptor.len() > DATA_MAX {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "descriptor maior que HID_MAX_DESCRIPTOR_SIZE",
            ));
        }
        let fd = open_uhid(Path::new("/dev/uhid"))?;
        let mut event = vec![0u8; EVENT_SIZE];
        event[0..4].copy_from_slice(&CREATE2.to_le_bytes());
        copy_str(&mut event[4..4 + 128], name);
        copy_str(&mut event[4 + 128..4 + 192], phys);
        event[CREATE2_RD_SIZE..CREATE2_RD_SIZE + 2]
            .copy_from_slice(&(descriptor.len() as u16).to_le_bytes());
        event[CREATE2_BUS..CREATE2_BUS + 2].copy_from_slice(&bus.to_le_bytes());
        event[CREATE2_VENDOR..CREATE2_VENDOR + 4]
            .copy_from_slice(&(u32::from(vendor_id)).to_le_bytes());
        event[CREATE2_PRODUCT..CREATE2_PRODUCT + 4]
            .copy_from_slice(&(u32::from(product_id)).to_le_bytes());
        event[CREATE2_VERSION..CREATE2_VERSION + 4].copy_from_slice(&1u32.to_le_bytes());
        event[CREATE2_COUNTRY..CREATE2_COUNTRY + 4].copy_from_slice(&0u32.to_le_bytes());
        event[CREATE2_RD_DATA..CREATE2_RD_DATA + descriptor.len()].copy_from_slice(descriptor);
        write_all(fd.as_raw_fd(), &event)?;

        let device = Self {
            fd: Arc::new(fd),
            vendor_id,
            product_id,
        };
        device.wait_start()?;
        Ok(device)
    }

    pub fn vendor_id(&self) -> u16 {
        self.vendor_id
    }

    pub fn product_id(&self) -> u16 {
        self.product_id
    }

    fn wait_start(&self) -> io::Result<()> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut buf = vec![0u8; EVENT_SIZE];
        loop {
            if std::time::Instant::now() > deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "o kernel não respondeu UHID_START em 5 s",
                ));
            }
            if !poll_readable(self.fd.as_raw_fd(), 250)? {
                continue;
            }
            let n = read_some(self.fd.as_raw_fd(), &mut buf)?;
            if n < 4 {
                continue;
            }
            match parse_event(&buf[..n])? {
                Event::Start => return Ok(()),
                Event::Destroy | Event::Stop => {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "o kernel destruiu o dispositivo antes do START",
                    ))
                }
                _ => continue,
            }
        }
    }

    fn read_event(&self, buf: &mut [u8]) -> io::Result<Event> {
        let n = read_some(self.fd.as_raw_fd(), buf)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "uhid fechou"));
        }
        if n < 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "evento curto"));
        }
        parse_event(&buf[..n])
    }

    fn reply_get(&self, id: u32, data: &[u8]) -> io::Result<()> {
        if data.len() > DATA_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "reply grande"));
        }
        let mut event = vec![0u8; 12 + data.len()];
        event[0..4].copy_from_slice(&GET_REPORT_REPLY.to_le_bytes());
        event[4..8].copy_from_slice(&id.to_le_bytes());
        event[8..10].copy_from_slice(&0u16.to_le_bytes());
        event[10..12].copy_from_slice(&(data.len() as u16).to_le_bytes());
        event[12..].copy_from_slice(data);
        write_all(self.fd.as_raw_fd(), &event)
    }

    fn reply_set(&self, id: u32, err: u16) -> io::Result<()> {
        let mut event = vec![0u8; 10];
        event[0..4].copy_from_slice(&SET_REPORT_REPLY.to_le_bytes());
        event[4..8].copy_from_slice(&id.to_le_bytes());
        event[8..10].copy_from_slice(&err.to_le_bytes());
        write_all(self.fd.as_raw_fd(), &event)
    }

    /// Send a boot-keyboard input report (8 bytes). Unused by the harness, but
    /// it is what makes the node a real keyboard for every other consumer.
    pub fn send_input(&self, report: &[u8; 8]) -> io::Result<()> {
        let mut event = vec![0u8; 6 + report.len()];
        event[0..4].copy_from_slice(&INPUT2.to_le_bytes());
        event[4..6].copy_from_slice(&(report.len() as u16).to_le_bytes());
        event[6..].copy_from_slice(report);
        write_all(self.fd.as_raw_fd(), &event)
    }

    /// `UHID_DESTROY`. Idempotent from the userspace side.
    pub fn destroy(&self) -> io::Result<()> {
        let mut event = vec![0u8; 4];
        event[0..4].copy_from_slice(&DESTROY.to_le_bytes());
        write_all(self.fd.as_raw_fd(), &event)
    }
}

fn copy_str(target: &mut [u8], value: &str) {
    let bytes = value.as_bytes();
    let n = bytes.len().min(target.len().saturating_sub(1));
    target[..n].copy_from_slice(&bytes[..n]);
}

/// The firmware loop, in its own thread.
pub struct Server {
    device: Arc<UhidDevice>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Server {
    /// Spawn the loop. The device must already be `START`ed.
    ///
    /// Any [`Handler`] works: the ROYUAN state machine used by the harness, or
    /// the HE65 impersonator that only logs and answers the handful of frames a
    /// vendor app sends. The handler owns its own request/answer staging.
    pub fn spawn<H>(device: UhidDevice, mut handler: H, logger: SharedLogger) -> io::Result<Self>
    where
        H: Handler + 'static,
    {
        let device = Arc::new(device);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_device = Arc::clone(&device);
        let thread_stop = Arc::clone(&stop);
        let join = std::thread::Builder::new()
            .name("uhid-firmware".to_string())
            .spawn(move || {
                let mut buf = vec![0u8; EVENT_SIZE];
                loop {
                    if thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if !poll_readable(thread_device.fd.as_raw_fd(), 200).unwrap_or(false) {
                        continue;
                    }
                    let event = match thread_device.read_event(&mut buf) {
                        Ok(event) => event,
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                        Err(error) => {
                            let mut logger = logger.lock().expect("log");
                            let mut line = line("error");
                            line["detail"] = json!(error.to_string());
                            logger.write(line);
                            break;
                        }
                    };
                    match event {
                        Event::GetReport { id, rnum, rtype } => {
                            let started = std::time::Instant::now();
                            let answer = handler.answer_get(rnum, rtype);
                            {
                                let mut logger = logger.lock().expect("log");
                                let mut line = line("get-report");
                                line["report_id"] = json!(rnum);
                                line["report_type"] = json!(rtype);
                                line["reply_opcode"] = json!(answer[1]);
                                line["reply_len"] = json!(answer.len() - 1);
                                line["reply"] = json!(hex(&answer[1..]));
                                line["latency_us"] = json!(started.elapsed().as_micros() as u64);
                                logger.write(line);
                            }
                            if let Err(error) = thread_device.reply_get(id, &answer) {
                                let mut logger = logger.lock().expect("log");
                                let mut line = line("error");
                                line["detail"] = json!(format!("reply_get: {error}"));
                                logger.write(line);
                                break;
                            }
                        }
                        Event::SetReport {
                            id,
                            rnum,
                            rtype,
                            data,
                        } => {
                            // hidraw hands the feature buffer over with the
                            // report ID in byte 0 (65 bytes for a 64-byte
                            // report). Strip it when present.
                            let frame: &[u8] = if data.len() == REPORT_LEN + 1 && data[0] == rnum {
                                &data[1..]
                            } else {
                                &data[..data.len().min(REPORT_LEN)]
                            };
                            let started = std::time::Instant::now();
                            let handled = handler.handle(frame);
                            {
                                let mut logger = logger.lock().expect("log");
                                let mut line = line("set-report");
                                line["report_id"] = json!(rnum);
                                line["report_type"] = json!(rtype);
                                line["raw_len"] = json!(data.len());
                                line["opcode"] = json!(handled.opcode);
                                line["action"] = json!(handled.action);
                                line["ok"] = json!(handled.ok);
                                line["request"] = json!(hex(frame));
                                if let Some(reply) = handled.reply {
                                    line["reply"] = json!(hex(&reply));
                                }
                                line["detail"] = json!(handled.detail);
                                line["latency_us"] = json!(started.elapsed().as_micros() as u64);
                                logger.write(line);
                            }
                            if let Err(error) = thread_device.reply_set(id, 0) {
                                let mut logger = logger.lock().expect("log");
                                let mut line = line("error");
                                line["detail"] = json!(format!("reply_set: {error}"));
                                logger.write(line);
                                break;
                            }
                        }
                        Event::Output { size, rtype, data } => {
                            let mut logger = logger.lock().expect("log");
                            let mut line = line("output-report");
                            line["size"] = json!(size);
                            line["report_type"] = json!(rtype);
                            line["data"] = json!(hex(&data));
                            logger.write(line);
                        }
                        other => {
                            let mut logger = logger.lock().expect("log");
                            let mut line = line("event");
                            line["kind"] = json!(format!("{other:?}"));
                            logger.write(line);
                            if matches!(other, Event::Destroy | Event::Stop) {
                                break;
                            }
                        }
                    }
                }
                let _ = thread_device.destroy();
            })?;
        Ok(Self {
            device,
            stop,
            join: Some(join),
        })
    }

    pub fn device(&self) -> &Arc<UhidDevice> {
        &self.device
    }

    /// The flag the main thread can poll.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// `false` once the firmware thread has ended.
    pub fn is_running(&self) -> bool {
        self.join
            .as_ref()
            .map(|join| !join.is_finished())
            .unwrap_or(false)
    }

    /// Destroy the device and join the loop.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.device.destroy();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Shared mutex helper used by the main binary.
pub fn shared(logger: crate::log::Logger) -> SharedLogger {
    Arc::new(Mutex::new(logger))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_event_size_matches_the_kernel_struct() {
        // create2: 128 + 64 + 64 + 2 + 2 + 4*4 + 4096 = 4372.
        assert_eq!(CREATE2_LEN, 128 + 64 + 64 + 2 + 2 + 16 + 4096);
        assert_eq!(EVENT_SIZE, 4376);
    }

    #[test]
    fn a_get_report_event_is_parsed_at_the_documented_offsets() {
        let mut buf = vec![0u8; EVENT_SIZE];
        buf[0..4].copy_from_slice(&GET_REPORT.to_le_bytes());
        buf[4..8].copy_from_slice(&7u32.to_le_bytes());
        buf[8] = 0;
        buf[9] = FEATURE_REPORT;
        assert_eq!(
            parse_event(&buf).expect("parse"),
            Event::GetReport {
                id: 7,
                rnum: 0,
                rtype: FEATURE_REPORT
            }
        );
    }

    #[test]
    fn a_set_report_event_carries_id_report_number_type_and_data() {
        let mut buf = vec![0u8; EVENT_SIZE];
        buf[0..4].copy_from_slice(&SET_REPORT.to_le_bytes());
        buf[4..8].copy_from_slice(&9u32.to_le_bytes());
        buf[8] = 0;
        buf[9] = FEATURE_REPORT;
        buf[10..12].copy_from_slice(&65u16.to_le_bytes());
        buf[12] = 0;
        buf[13] = 0x8F;
        buf[14] = 0xAA;
        match parse_event(&buf).expect("parse") {
            Event::SetReport {
                id,
                rnum,
                rtype,
                data,
            } => {
                assert_eq!(id, 9);
                assert_eq!(rnum, 0);
                assert_eq!(rtype, FEATURE_REPORT);
                assert_eq!(data.len(), 65);
                assert_eq!(&data[..3], &[0x00, 0x8F, 0xAA]);
            }
            other => panic!("veio {other:?}"),
        }
    }
}
