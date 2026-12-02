//! `usb-hid-gadget` — a real USB HID device built from `dummy_hcd` + FunctionFS.
//!
//! Why this exists: a UHID device is a *virtual* HID node. Wine's winebus
//! enumerates it as `WINEBUS\VID_…` with no USB parent, and `hidapi` then
//! reports `interface_number = -1`. The vendor filter (`interface_number: 2`)
//! never matches, so the app never sends a frame. A gadget on `dummy_hcd` is a
//! genuine USB device: `wineusb` creates `USB\VID_3151&PID_5030&MI_02`, winebus
//! hangs the HID collection under it, and `hidapi` reports interface 2.
//!
//! The device publishes three HID interfaces, mirroring the HE65 V2 topology:
//!
//! | interface | collection                        | endpoints |
//! |-----------|-----------------------------------|-----------|
//! | 0         | boot keyboard (`01:06`)           | IN 0x81   |
//! | 1         | vendor listener (`FFFF:1`, RID 5) | IN 0x82   |
//! | 2         | config (`FFFF:2`, RID 0, 64-byte feature) | none |
//!
//! Interface 2 is the one the vendor configurator talks to: feature reports
//! arrive as class `SET_REPORT` control transfers on endpoint 0, are answered
//! by [`He65Firmware`], and are logged to `--log` with a UTC timestamp and the
//! full 64 bytes. `GET_REPORT` returns whatever the last request staged.
//!
//! Requires root (configfs, functionfs mount, UDC bind) and the `dummy_hcd`
//! module. Everything it creates is removed on exit.
//!
//! Diagnostic switches (tests and capture experiments, not normal use):
//!
//! * `GADGET_ONLY=<n>` — publish only interface *n*;
//! * `GADGET_NO_HID=1` — drop the HID class descriptor block;
//! * `GADGET_MUTE_LISTENER=1` — keep interface 1 in place but make it
//!   vendor-specific (class 0xFF), so the vendor's listener filter cannot match
//!   while `bInterfaceNumber` 2 keeps pointing at the configuration collection;
//! * `GADGET_SHIFT=1` — answer `GET_REPORT` with a report-ID-prefixed buffer.
//!
//! The last two exist because the vendor daemon stops answering gRPC right after
//! the identify exchange; both were tried and neither changed the outcome (see
//! `re/analysis/capture/uhid/REPORT.md`).

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use uhid_sim::he65::{He65Firmware, Stats};
use uhid_sim::handler::{Handler, REPORT_LEN};
use uhid_sim::log::{line, hex, Logger};

const VENDOR_ID: u16 = 0x3151;
const PRODUCT_ID: u16 = 0x5030;
const CONFIG_IFACE: u8 = 2;

/// FunctionFS event types. The UAPI enum has no explicit values, so BIND is 0
/// (a 1-based table silently ignores every event, including SETUP).
const FFS_BIND: u32 = 0;
const FFS_ENABLE: u32 = 2;
const FFS_DISABLE: u32 = 3;
const FFS_SETUP: u32 = 4;
const FFS_SUSPEND: u32 = 5;
const FFS_RESUME: u32 = 6;

// This kernel's UAPI (linux/usb/functionfs.h) numbers the magics as
// DESCRIPTORS=1, STRINGS=2, DESCRIPTORS_V2=3; older kernels used V2=2 and
// STRINGS=3. A wrong magic is rejected with EINVAL before any parsing, so the
// value is a flag (`--magic 2`) rather than a guess.
const FFS_DESCRIPTORS_MAGIC_V2: u32 = 3;
const FFS_HAS_FS_DESC: u32 = 1;
// In this kernel STRINGS_MAGIC is 2 (see the note on the descriptors magic).
const FFS_STRINGS_MAGIC: u32 = 2;

static SIGNAL: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: libc::c_int) {
    SIGNAL.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as *const () as usize;
        action.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
    }
}

// ---------------------------------------------------------------------------
// Descriptors
// ---------------------------------------------------------------------------

/// Boot keyboard: 8 modifier bits, 1 reserved byte, 6 key codes.
fn keyboard_report_descriptor() -> Vec<u8> {
    vec![
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, // Usage Page (Generic Desktop), Usage (Keyboard)
        0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, // modifiers
        0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, //
        0x95, 0x01, 0x75, 0x08, 0x81, 0x01, // reserved
        0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65,
        0x81, 0x00, // six keys
        0xC0,
    ]
}

/// Vendor listener: usage page 0xFFFF, usage 1, report ID 5, 31-byte input.
fn listener_report_descriptor() -> Vec<u8> {
    vec![
        0x06, 0xFF, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x05, 0x09, 0x01, 0x15, 0x00, 0x26, 0xFF,
        0x00, 0x75, 0x08, 0x95, 0x1F, 0x81, 0x02, 0xC0,
    ]
}

/// Configuration collection: usage page 0xFFFF, usage 2, 64-byte feature,
/// report ID 0 — byte for byte what the HE65 V2 publishes on interface 2.
fn config_report_descriptor() -> Vec<u8> {
    vec![
        0x06, 0xFF, 0xFF, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x02, 0x15, 0x80, 0x25, 0x7F, 0x95, 0x40,
        0x75, 0x08, 0xB1, 0x02, 0xC0,
    ]
}

struct Descriptors {
    count: u32,
    /// Interface + HID + endpoint descriptors only. FunctionFS rejects device
    /// and configuration descriptors here: the gadget's configfs attributes
    /// produce them (idVendor, bNumInterfaces, wTotalLength).
    set: Vec<u8>,
    reports: [Vec<u8>; 3],
}

fn descriptors() -> Descriptors {
    let reports = [
        keyboard_report_descriptor(),
        listener_report_descriptor(),
        config_report_descriptor(),
    ];
    // interface, endpoints, subclass, protocol
    let ifaces: [(u8, u8, u8, u8); 3] = [
        (0, 1, 1, 1), // boot keyboard
        (1, 1, 0, 0), // vendor listener
        (2, 1, 0, 0), // configuration collection (feature only + a dummy IN ep)
    ];
    let only: Option<u8> = std::env::var("GADGET_ONLY").ok().and_then(|v| v.parse().ok());
    // Test switch: interface 1 stays in place (so numbering is unchanged) but
    // stops being HID, which keeps the vendor from matching its listener.
    let mute_listener = std::env::var("GADGET_MUTE_LISTENER").is_ok();
    let no_hid = std::env::var("GADGET_NO_HID").is_ok();
    let mut count = 0u32;
    let mut set = Vec::new();
    for (number, endpoints, subclass, protocol) in ifaces {
        if let Some(only) = only {
            if number != only {
                continue;
            }
        }
        let report_len = reports[number as usize].len() as u16;
        let (class, subclass, protocol) = if mute_listener && number == 1 {
            (0xFFu8, 0x00u8, 0x00u8)
        } else {
            (0x03u8, subclass, protocol)
        };
        set.extend_from_slice(&[
            0x09, 0x04, // Interface descriptor (USB_DT_INTERFACE)
            number,
            0x00, // alt setting
            endpoints,
            class,
            subclass,
            protocol,
            0x00, // iInterface
        ]);
        count += 1;
        if class != 0x03 {
            if endpoints >= 1 {
                let packet = if number == 0 { 0x08u8 } else { 0x20 };
                set.extend_from_slice(&[
                    0x07, 0x05,
                    0x80 | (number + 1),
                    0x03,
                    packet, 0x00,
                    0x0A,
                ]);
                count += 1;
            }
            continue;
        }
        if !no_hid {
        set.extend_from_slice(&[
            0x09, 0x21, // HID descriptor
            0x11, 0x01, // bcdHID 1.11
            0x00, // country
            0x01, // one report descriptor
            0x22, // report descriptor type
            (report_len & 0xFF) as u8,
            (report_len >> 8) as u8,
        ]);
        count += 1;
        }
        if endpoints >= 1 {
            let packet = if number == 0 { 0x08u8 } else { 0x20 };
            set.extend_from_slice(&[
                0x07, 0x05, // Endpoint, 7 bytes
                0x80 | (number + 1), // IN, endpoint number
                0x03, // interrupt
                packet, 0x00, // wMaxPacketSize
                0x0A, // bInterval
            ]);
            count += 1;
        }
    }
    Descriptors { set, reports, count }
}

// ---------------------------------------------------------------------------
// FunctionFS plumbing
// ---------------------------------------------------------------------------

fn write_file(path: &Path, value: &str) -> io::Result<()> {
    fs::write(path, value)
}

fn mount_ffs(mountpoint: &Path) -> io::Result<()> {
    fs::create_dir_all(mountpoint)?;
    let source = std::ffi::CString::new("hid").unwrap();
    let target = std::ffi::CString::new(mountpoint.as_os_str().to_str().unwrap()).unwrap();
    let fstype = std::ffi::CString::new("functionfs").unwrap();
    let rc = unsafe {
        libc::mount(
            source.as_ptr(),
            target.as_ptr(),
            fstype.as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn umount(path: &Path) -> io::Result<()> {
    let target = std::ffi::CString::new(path.as_os_str().to_str().unwrap()).unwrap();
    let rc = unsafe { libc::umount2(target.as_ptr(), libc::MNT_DETACH) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Gadget {
    root: PathBuf,
    ffs: PathBuf,
    udc: String,
    bound: bool,
}

impl Gadget {
    fn create(root: &Path, ffs: &Path, udc: &str) -> io::Result<Self> {
        if root.exists() {
            // configfs dirs cannot be removed with unlink of their attribute
            // files; unbind, drop the function link and rmdir bottom-up.
            let _ = write_file(&root.join("UDC"), "");
            let _ = umount(ffs);
            let _ = fs::remove_file(root.join("configs/c.1/ffs.hid"));
            for dir in [
                "configs/c.1/strings/0x409",
                "configs/c.1/strings",
                "configs/c.1",
                "functions/ffs.hid",
                "functions",
                "strings/0x409",
                "strings",
                "os_desc",
                "webusb",
            ] {
                let _ = fs::remove_dir(root.join(dir));
            }
            let _ = fs::remove_dir(root);
        }
        fs::create_dir_all(root.join("configs/c.1"))?;
        fs::create_dir_all(root.join("functions/ffs.hid"))?;
        fs::create_dir_all(root.join("strings/0x409"))?;
        fs::create_dir_all(root.join("configs/c.1/strings/0x409"))?;
        write_file(&root.join("idVendor"), &format!("{VENDOR_ID:#06x}"))?;
        write_file(&root.join("idProduct"), &format!("{PRODUCT_ID:#06x}"))?;
        write_file(&root.join("bcdDevice"), "0x0409")?;
        write_file(&root.join("bcdUSB"), "0x0110")?;
        // dummy_hcd enumerates at high speed, and a gadget with only FS
        // descriptors then answers "no configurations". Force full speed.
        let _ = write_file(&root.join("max_speed"), "full-speed");
        write_file(&root.join("strings/0x409/manufacturer"), "EPOMAKER")?;
        write_file(&root.join("strings/0x409/product"), "HE65 V2")?;
        write_file(&root.join("strings/0x409/serialnumber"), "FAKE31515030")?;
        write_file(&root.join("configs/c.1/strings/0x409/configuration"), "HID")?;
        write_file(&root.join("configs/c.1/MaxPower"), "250")?;
        let link = root.join("configs/c.1/ffs.hid");
        if !link.exists() {
            symlink(root.join("functions/ffs.hid"), &link)?;
        }
        mount_ffs(ffs)?;
        Ok(Self {
            root: root.to_path_buf(),
            ffs: ffs.to_path_buf(),
            udc: udc.to_string(),
            bound: false,
        })
    }

    fn bind(&mut self) -> io::Result<()> {
        write_file(&self.root.join("UDC"), &self.udc)?;
        self.bound = true;
        Ok(())
    }

    fn destroy(&mut self) {
        if self.bound {
            let _ = write_file(&self.root.join("UDC"), "");
        }
        let _ = umount(&self.ffs);
        let _ = fs::remove_file(self.root.join("configs/c.1/ffs.hid"));
        let _ = fs::remove_dir(self.root.join("configs/c.1/strings/0x409"));
        let _ = fs::remove_dir(self.root.join("configs/c.1"));
        let _ = fs::remove_dir(self.root.join("functions/ffs.hid"));
        let _ = fs::remove_dir(self.root.join("strings/0x409"));
        let _ = fs::remove_dir(&self.root);
    }
}

/// The (empty) strings block. FunctionFS only leaves `FFS_READ_STRINGS` once
/// this write lands, and `ffs_ready()` — which the UDC bind needs — runs after
/// that. All strings come from configfs, so the block carries no values.
fn empty_strings_blob() -> Vec<u8> {
    let mut blob = Vec::with_capacity(16);
    blob.extend_from_slice(&FFS_STRINGS_MAGIC.to_le_bytes());
    blob.extend_from_slice(&16u32.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes()); // str_count
    blob.extend_from_slice(&0u32.to_le_bytes()); // lang_count
    blob
}

fn descriptor_blob(descs: &Descriptors, magic: u32) -> Vec<u8> {
    // Header: magic, length, flags, fs_count = 16 bytes.
    let mut blob = Vec::with_capacity(16 + descs.set.len());
    // fs_count is the number of *descriptors*: 3 interfaces + 3 HID descriptor
    // blocks + 2 interrupt endpoints.
    let fs_count = descs.count;
    blob.extend_from_slice(&magic.to_le_bytes());
    blob.extend_from_slice(&((16 + descs.set.len()) as u32).to_le_bytes());
    blob.extend_from_slice(&FFS_HAS_FS_DESC.to_le_bytes());
    blob.extend_from_slice(&fs_count.to_le_bytes());
    blob.extend_from_slice(&descs.set);
    blob
}

fn write_all(fd: i32, buf: &[u8]) -> io::Result<()> {
    let mut rest = buf;
    while !rest.is_empty() {
        let n = unsafe { libc::write(fd, rest.as_ptr() as *const libc::c_void, rest.len()) };
        if n < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if error.kind() == io::ErrorKind::WouldBlock {
                std::thread::sleep(std::time::Duration::from_millis(2));
                continue;
            }
            return Err(error);
        }
        rest = &rest[n as usize..];
    }
    Ok(())
}

fn read_some(fd: i32, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        return Ok(n as usize);
    }
}

fn open_ep0(path: &Path) -> io::Result<i32> {
    let c = std::ffi::CString::new(path.as_os_str().to_str().unwrap()).unwrap();
    let fd = unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

#[derive(Debug, Clone, Copy)]
struct Setup {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
}

fn parse_setup(bytes: &[u8]) -> Setup {
    Setup {
        request_type: bytes[0],
        request: bytes[1],
        value: u16::from_le_bytes([bytes[2], bytes[3]]),
        index: u16::from_le_bytes([bytes[4], bytes[5]]),
        length: u16::from_le_bytes([bytes[6], bytes[7]]),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "usb-hid-gadget — HE65 V2 falsa como dispositivo USB real (dummy_hcd + FunctionFS)\n\n\
             USO\n  sudo usb-hid-gadget [--log ARQUIVO] [--seconds N] [--udc dummy_udc.0]\n\
             \n\
             Publica 3 interfaces HID (0: teclado boot, 1: vendor listener, 2: config\n\
             0xFFFF/2 feature de 64 bytes) e responde os feature reports da interface 2\n\
             como a placa real. Grava cada quadro no log JSONL.\n"
        );
        return;
    }
    let mut log = PathBuf::from("frames.usb.jsonl");
    let mut seconds = 0u64;
    let mut udc = "dummy_udc.0".to_string();
    let mut no_strings = false;
    let mut magic = FFS_DESCRIPTORS_MAGIC_V2;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--log" => {
                index += 1;
                log = PathBuf::from(&args[index]);
            }
            "--seconds" => {
                index += 1;
                seconds = args[index].parse().unwrap_or(0);
            }
            "--udc" => {
                index += 1;
                udc = args[index].clone();
            }
            "--no-strings" => no_strings = true,
            "--magic" => {
                index += 1;
                magic = args[index].parse().unwrap_or(FFS_DESCRIPTORS_MAGIC_V2);
            }
            other => {
                eprintln!("flag desconhecida: {other}");
                std::process::exit(2);
            }
        }
        index += 1;
    }
    install_signal_handlers();

    let logger = match Logger::file(&log) {
        Ok(logger) => Arc::new(Mutex::new(logger)),
        Err(error) => {
            eprintln!("usb-hid-gadget: log {}: {error}", log.display());
            std::process::exit(1);
        }
    };
    let stats = Arc::new(Stats::default());
    let mut firmware = He65Firmware::with_stats(Arc::clone(&stats));

    let root = PathBuf::from("/sys/kernel/config/usb_gadget/he65fake");
    let ffs = PathBuf::from("/dev/ffs-he65");
    let descs = descriptors();
    let mut gadget = match Gadget::create(&root, &ffs, &udc) {
        Ok(gadget) => gadget,
        Err(error) => {
            eprintln!("usb-hid-gadget: criar gadget: {error}");
            std::process::exit(1);
        }
    };
    let ep0_path = ffs.join("ep0");
    let ep0 = match open_ep0(&ep0_path) {
        Ok(fd) => fd,
        Err(error) => {
            eprintln!("usb-hid-gadget: abrir {}: {error}", ep0_path.display());
            gadget.destroy();
            std::process::exit(1);
        }
    };
    let blob = descriptor_blob(&descs, magic);
    if let Err(error) = write_all(ep0, &blob) {
        eprintln!(
            "usb-hid-gadget: descritores: {error} (blob {} bytes, head {})",
            blob.len(),
            hex(&blob[..16])
        );
        gadget.destroy();
        std::process::exit(1);
    }
    if let Err(error) = write_all(ep0, &empty_strings_blob()) {
        eprintln!("usb-hid-gadget: blocos de strings: {error}");
    }
    if let Err(error) = gadget.bind() {
        eprintln!("usb-hid-gadget: bind UDC {udc}: {error}");
        gadget.destroy();
        std::process::exit(1);
    }
    {
        let mut log = logger.lock().expect("log");
        log.write(json!({
            "event": "gadget",
            "udc": udc,
            "vendor_id": format!("{VENDOR_ID:04x}"),
            "product_id": format!("{PRODUCT_ID:04x}"),
            "interfaces": 3,
            "config_interface": CONFIG_IFACE,
            "descriptors": hex(&blob),
        }));
    }
    eprintln!("usb-hid-gadget: enumerado em {udc} — 3151:5030 com 3 interfaces");

    let started = Instant::now();
    let mut pending: Option<[u8; REPORT_LEN + 1]> = None;
    let mut event_buf = [0u8; 16];
    let mut ep_files: Vec<i32> = Vec::new();
    let mut listener_in: Option<i32> = None;
    let mut last_keepalive = Instant::now();

    while !SIGNAL.load(Ordering::SeqCst) {
        if seconds > 0 && started.elapsed() >= Duration::from_secs(seconds) {
            break;
        }
        // The vendor keeps a blocking read open on the listener interface.
        // Without an occasional input report that read never returns and the
        // daemon's runtime stops serving gRPC.
        if last_keepalive.elapsed() >= Duration::from_millis(250) {
            if let Some(fd) = listener_in {
                let mut report = [0u8; 32];
                report[0] = 0x05; // report ID of the listener collection
                let _ = write_all(fd, &report);
            }
            last_keepalive = Instant::now();
        }
        let n = match read_some(ep0, &mut event_buf) {
            Ok(0) => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(error) => {
                eprintln!("usb-hid-gadget: ep0: {error}");
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        if n < 12 {
            continue;
        }
        let kind = u32::from_le_bytes([event_buf[8], event_buf[9], event_buf[10], event_buf[11]]);
        match kind {
            FFS_BIND => {}
            FFS_ENABLE => {
                for (name, addr) in [("ep1in", "ep1"), ("ep2in", "ep2"), ("ep3in", "ep3")] {
                    let path = ffs.join(name);
                    if let Ok(fd) = open_ep0(&path) {
                        if addr == "ep2" {
                            listener_in = Some(fd);
                        }
                        ep_files.push(fd);
                    }
                }
                let mut log = logger.lock().expect("log");
                let mut line = line("enable");
                line["detail"] = json!("configurado pelo host");
                log.write(line);
            }
            FFS_DISABLE => {
                for fd in ep_files.drain(..) {
                    unsafe { libc::close(fd) };
                }
            }
            FFS_SETUP => {
                let setup = parse_setup(&event_buf[..8]);
                handle_setup(
                    ep0,
                    &setup,
                    &descs,
                    &mut firmware,
                    &mut pending,
                    &logger,
                    no_strings,
                );
            }
            FFS_SUSPEND | FFS_RESUME => {}
            _ => {}
        }
    }

    for fd in ep_files.drain(..) {
        unsafe { libc::close(fd) };
    }
    unsafe { libc::close(ep0) };
    gadget.destroy();

    let snapshot = stats.snapshot();
    {
        let mut log = logger.lock().expect("log");
        log.write(json!({
            "event": "summary",
            "frames": snapshot.frames,
            "feature_reads": snapshot.gets,
            "unknown_opcodes": snapshot.unknown,
            "elapsed_ms": started.elapsed().as_millis() as u64,
        }));
    }
    eprintln!(
        "usb-hid-gadget: encerrado — {} feature report(s), {} leitura(s)",
        snapshot.frames, snapshot.gets
    );
}

#[allow(clippy::too_many_arguments)]
fn handle_setup(
    ep0: i32,
    setup: &Setup,
    descs: &Descriptors,
    firmware: &mut He65Firmware,
    pending: &mut Option<[u8; REPORT_LEN + 1]>,
    logger: &Arc<Mutex<Logger>>,
    no_strings: bool,
) {
    const DIR_IN: u8 = 0x80;
    const TYPE_STANDARD: u8 = 0x00;
    const TYPE_CLASS: u8 = 0x20;
    let kind = setup.request_type & 0x60;
    let is_in = setup.request_type & DIR_IN != 0;
    let mut reply: Vec<u8> = Vec::new();

    // Data stage helpers -----------------------------------------------------
    let mut out_data: Vec<u8> = Vec::new();
    if !is_in && setup.length > 0 {
        let mut buf = vec![0u8; setup.length as usize];
        match read_some(ep0, &mut buf) {
            Ok(n) => buf.truncate(n),
            Err(_) => return,
        }
        out_data = buf;
    }

    if kind == TYPE_STANDARD {
        match setup.request {
            0x06 => {
                // GET_DESCRIPTOR
                let dtype = (setup.value >> 8) as u8;
                let index = (setup.value & 0xFF) as u8;
                reply = match dtype {
                    // Device and configuration descriptors are the composite
                    // layer's job; FunctionFS never sees those requests.
                    0x01 | 0x02 => Vec::new(),
                    0x03 => {
                        if no_strings || index == 0 {
                            vec![0x04, 0x03, 0x09, 0x04]
                        } else {
                            let value = match index {
                                1 => "EPOMAKER",
                                2 => "HE65 V2",
                                _ => "FAKE31515030",
                            };
                            let utf16: Vec<u8> = value
                                .encode_utf16()
                                .flat_map(|unit| unit.to_le_bytes())
                                .collect();
                            let mut d = vec![(2 + utf16.len()) as u8, 0x03];
                            d.extend_from_slice(&utf16);
                            d
                        }
                    }
                    0x22 => {
                        let iface = (setup.index as usize).min(2);
                        descs.reports[iface].clone()
                    }
                    _ => Vec::new(),
                };
                reply.truncate(setup.length as usize);
            }
            0x08 => reply = vec![0x01],           // GET_CONFIGURATION
            0x00 => reply = vec![0x00, 0x00],     // GET_STATUS
            0x0A => reply = vec![0x00],           // GET_INTERFACE
            _ => {}
        }
    } else if kind == TYPE_CLASS {
        match setup.request {
            0x01 => {
                // GET_REPORT (feature)
                let answer = if let Some(pending) = pending.take() {
                    pending
                } else {
                    firmware.answer_get(0, 0)
                };
                // Report ID 0: the kernel adds the id byte itself, so the
                // control transfer must carry the 64-byte report only.
                reply = answer[1..].to_vec();
                if std::env::var("GADGET_SHIFT").is_ok() {
                    // Test switch: hidapi on Windows returns id+report for
                    // report 0; if the caller indexes buf[1], shift right.
                    reply.insert(0, 0x00);
                    reply.pop();
                }
                reply.truncate(setup.length as usize);
                let mut log = logger.lock().expect("log");
                let mut line = line("get-report");
                line["report_id"] = json!(0);
                line["reply"] = json!(hex(&reply));
                log.write(line);
            }
            0x09 => {
                // SET_REPORT (feature)
                let frame: &[u8] = if out_data.len() == REPORT_LEN + 1 {
                    &out_data[1..]
                } else {
                    &out_data[..out_data.len().min(REPORT_LEN)]
                };
                let handled = firmware.handle(frame);
                {
                    let mut log = logger.lock().expect("log");
                    let mut entry = line("set-report");
                    entry["opcode"] = json!(handled.opcode);
                    entry["action"] = json!(handled.action);
                    entry["ok"] = json!(handled.ok);
                    entry["raw_len"] = json!(out_data.len());
                    entry["request"] = json!(hex(frame));
                    if let Some(answer) = handled.reply {
                        entry["reply"] = json!(hex(&answer));
                        let mut staged = [0u8; REPORT_LEN + 1];
                        staged[1..].copy_from_slice(&answer);
                        *pending = Some(staged);
                    }
                    entry["detail"] = json!(handled.detail);
                    log.write(entry);
                }
            }
            0x02 => reply = vec![0x00], // GET_IDLE
            0x03 => reply = vec![0x01], // GET_PROTOCOL
            _ => {}
        }
    }

    {
        let mut log = logger.lock().expect("log");
        let mut entry = line("setup");
        entry["request_type"] = json!(format!("{:#04x}", setup.request_type));
        entry["request"] = json!(format!("{:#04x}", setup.request));
        entry["value"] = json!(format!("{:#06x}", setup.value));
        entry["index"] = json!(setup.index);
        entry["length"] = json!(setup.length);
        entry["reply_len"] = json!(reply.len());
        log.write(entry);
    }

    if is_in {
        if !reply.is_empty() {
            let _ = write_all(ep0, &reply);
        }
        if setup.length as usize > reply.len() {
            let _ = write_all(ep0, &[]);
        }
    } else {
        let _ = write_all(ep0, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Count descriptors in a FunctionFS set the way the kernel does: by
    /// bLength, starting at each descriptor header.
    fn count_descriptors(set: &[u8]) -> usize {
        let mut index = 0;
        let mut count = 0;
        while index < set.len() {
            let length = set[index] as usize;
            assert!(length >= 2, "descriptor com bLength {length}");
            index += length;
            count += 1;
        }
        assert_eq!(index, set.len(), "descriptor set desalinhado");
        count
    }

    #[test]
    fn the_descriptor_set_is_three_hid_interfaces_with_three_endpoints() {
        let descs = descriptors();
        assert_eq!(count_descriptors(&descs.set), 9);
        assert_eq!(descs.count, 9);
        let blob = descriptor_blob(&descs, 3);
        assert_eq!(u32::from_le_bytes(blob[4..8].try_into().unwrap()) as usize, blob.len());
        assert_eq!(u32::from_le_bytes(blob[12..16].try_into().unwrap()), 9);
    }

    #[test]
    fn the_config_interface_is_interface_two_with_the_real_report_descriptor() {
        let descs = descriptors();
        // Walk to interface 2 and check its HID descriptor points at 20 bytes
        // and that the report descriptor is the HE65 V2 configuration one.
        let mut index = 0;
        let mut found = false;
        while index < descs.set.len() {
            let length = descs.set[index] as usize;
            if descs.set[index + 1] == 0x04 && descs.set[index + 2] == CONFIG_IFACE {
                assert_eq!(descs.set[index + 5], 0x03, "classe HID");
                let report_len =
                    u16::from_le_bytes([descs.set[index + 16], descs.set[index + 17]]) as usize;
                assert_eq!(report_len, descs.reports[2].len());
                assert_eq!(
                    descs.reports[2],
                    vec![
                        0x06, 0xFF, 0xFF, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x02, 0x15, 0x80, 0x25,
                        0x7F, 0x95, 0x40, 0x75, 0x08, 0xB1, 0x02, 0xC0
                    ]
                );
                found = true;
            }
            index += length;
        }
        assert!(found, "interface {CONFIG_IFACE} ausente");
    }

    #[test]
    fn the_listener_interface_uses_report_id_five_and_31_byte_inputs() {
        let descs = descriptors();
        assert_eq!(
            descs.reports[1],
            vec![
                0x06, 0xFF, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x05, 0x09, 0x01, 0x15, 0x00,
                0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x1F, 0x81, 0x02, 0xC0
            ]
        );
    }

    #[test]
    fn the_empty_strings_block_is_well_formed_and_lets_ffs_become_active() {
        let blob = empty_strings_blob();
        assert_eq!(blob.len(), 16);
        assert_eq!(u32::from_le_bytes(blob[4..8].try_into().unwrap()) as usize, 16);
        assert_eq!(u32::from_le_bytes(blob[8..12].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(blob[12..16].try_into().unwrap()), 0);
    }
}
