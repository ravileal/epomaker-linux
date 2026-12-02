//! `uhid-vendor` — impersonate a 3151:5030 HE65 V2 so a vendor app can be
//! observed without a board.
//!
//! ```text
//! uhid-vendor [--vid HEX] [--pid HEX] [--iface N] [--listener-iface N]
//!             [--phys-host STR] [--log ARQUIVO] [--seconds N] [--no-listener]
//! ```
//!
//! Two UHID devices are published, mirroring the real board's topology:
//!
//! | device   | descriptor                                  | phys            | vendor filter it satisfies |
//! |----------|---------------------------------------------|-----------------|----------------------------|
//! | config   | `06 ff ff 09 02 … 95 40 … b1 02 c0`         | `<host>/input2` | usage page 0xFFFF, usage 2, interface 2, feature 64 |
//! | listener | `06 ff ff 09 01 … 85 05 … 81 02 c0`         | `<host>/input1` | usage page 0xFFFF, usage 1, interface 1, input |
//!
//! The `phys` string matters: Wine's winebus hidraw backend parses the
//! `/inputN` suffix out of `HID_PHYS` and reports it as the HID device's
//! `interface_number`, which is exactly what `common_hid_rs.exe` filters on.
//! The host part is a fake USB path — the device is virtual, but the shape has
//! to look like a USB device or winebus never matches the filter.
//!
//! Every feature report the host writes is logged to `--log` (JSON lines, one
//! object per report, UTC timestamp with milliseconds, full 64-byte hex) and
//! answered by [`He65Firmware`]. On exit a one-line summary goes to stderr and
//! to the log as `{"event":"summary",…}`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use uhid_sim::descriptor::{he65_config_descriptor, he65_vendor_listener_descriptor, BUS_USB};
use uhid_sim::he65::{He65Firmware, Snapshot, Stats};
use uhid_sim::log::{line, Logger};
use uhid_sim::sysfs;
use uhid_sim::{Server, UhidDevice, VERSION};

const DEFAULT_VENDOR_ID: u16 = 0x3151;
const DEFAULT_PRODUCT_ID: u16 = 0x5030;
const DEFAULT_CONFIG_INTERFACE: u8 = 2;
const DEFAULT_LISTENER_INTERFACE: u8 = 1;
/// A USB path shape winebus accepts; the bus address is deliberately unused.
const DEFAULT_PHYS_HOST: &str = "usb-0000:00:14.0-9";

const USAGE: &str = "\
uhid-vendor — placa HE65 V2 falsa (3151:5030) em /dev/uhid, para observar o app do fornecedor

USO
  uhid-vendor [--vid HEX] [--pid HEX] [--iface N] [--listener-iface N]
              [--phys-host STR] [--log ARQUIVO] [--seconds N] [--no-listener]

  Publica a coleção de configuração (usage page 0xFFFF, usage 2, feature de 64
  bytes, report id 0) na interface 2 e, por padrão, a coleção de escuta do
  fornecedor (usage 1, input) na interface 1 — as duas interfaces que o filtro
  do common_hid_rs.exe pede. Cada feature report recebido é gravado no log com
  timestamp e os 64 bytes, e respondido pelo firmware HE65 falso.

  --iface N            interface anunciada pela coleção de configuração (2)
  --listener-iface N   interface anunciada pela coleção de escuta (1)
  --phys-host STR      prefixo do HID_PHYS; o /inputN é acrescentado
  --log ARQUIVO        log JSONL (padrão: frames.jsonl no diretório atual)
  --seconds N          encerra sozinho depois de N segundos (0 = até Ctrl-C)
  --no-listener        publica só a coleção de configuração
";

static SIGNAL: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: libc::c_int) {
    SIGNAL.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as *const () as usize;
        action.sa_flags = 0; // no SA_RESTART: the sleep loop must see the flag
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
    }
}

#[derive(Clone, Debug)]
struct Config {
    vendor_id: u16,
    product_id: u16,
    config_interface: u8,
    listener_interface: u8,
    phys_host: String,
    log: PathBuf,
    seconds: u64,
    listener: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            vendor_id: DEFAULT_VENDOR_ID,
            product_id: DEFAULT_PRODUCT_ID,
            config_interface: DEFAULT_CONFIG_INTERFACE,
            listener_interface: DEFAULT_LISTENER_INTERFACE,
            phys_host: DEFAULT_PHYS_HOST.to_string(),
            log: PathBuf::from("frames.jsonl"),
            seconds: 0,
            listener: true,
        }
    }
}

impl Config {
    fn config_phys(&self) -> String {
        format!("{}/input{}", self.phys_host, self.config_interface)
    }

    fn listener_phys(&self) -> String {
        format!("{}/input{}", self.phys_host, self.listener_interface)
    }

    /// `(label, descriptor, phys, interface)` for every device to publish.
    fn devices(&self) -> Vec<(&'static str, Vec<u8>, String, u8)> {
        let mut devices = vec![(
            "config",
            he65_config_descriptor(),
            self.config_phys(),
            self.config_interface,
        )];
        if self.listener {
            devices.push((
                "listener",
                he65_vendor_listener_descriptor(),
                self.listener_phys(),
                self.listener_interface,
            ));
        }
        devices
    }
}

fn parse_u16(raw: &str, flag: &str) -> Result<u16, String> {
    let trimmed = raw.trim();
    let parsed = if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u16::from_str_radix(hex, 16)
    } else {
        trimmed.parse::<u16>()
    };
    parsed.map_err(|_| format!("{flag} espera um id USB (0x3151 ou 12625), veio {raw:?}"))
}

fn parse_u8(raw: &str, flag: &str) -> Result<u8, String> {
    raw.trim()
        .parse::<u8>()
        .map_err(|_| format!("{flag} espera um número de interface (0-255), veio {raw:?}"))
}

fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut config = Config::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--vid" => {
                index += 1;
                config.vendor_id =
                    parse_u16(args.get(index).ok_or("--vid exige um valor")?, "--vid")?;
            }
            "--pid" => {
                index += 1;
                config.product_id =
                    parse_u16(args.get(index).ok_or("--pid exige um valor")?, "--pid")?;
            }
            "--iface" => {
                index += 1;
                config.config_interface =
                    parse_u8(args.get(index).ok_or("--iface exige um valor")?, "--iface")?;
            }
            "--listener-iface" => {
                index += 1;
                config.listener_interface = parse_u8(
                    args.get(index).ok_or("--listener-iface exige um valor")?,
                    "--listener-iface",
                )?;
            }
            "--phys-host" => {
                index += 1;
                config.phys_host = args
                    .get(index)
                    .ok_or("--phys-host exige um valor")?
                    .to_string();
            }
            "--log" => {
                index += 1;
                config.log = PathBuf::from(args.get(index).ok_or("--log exige um caminho")?);
            }
            "--seconds" => {
                index += 1;
                let raw = args.get(index).ok_or("--seconds exige um valor")?;
                config.seconds = raw
                    .parse::<u64>()
                    .map_err(|_| format!("--seconds espera segundos, veio {raw:?}"))?;
            }
            "--no-listener" => config.listener = false,
            other => return Err(format!("flag desconhecida: {other}")),
        }
        index += 1;
    }
    Ok(config)
}

/// One published device, kept alive for the run.
struct Published {
    label: &'static str,
    phys: String,
    interface: u8,
    node: Option<PathBuf>,
    server: Server,
}

fn wait_for_node(vendor_id: u16, product_id: u16, phys: &str, deadline: Instant) -> Option<PathBuf> {
    loop {
        if let Some(node) = sysfs::uhid_hidraws(vendor_id, product_id)
            .into_iter()
            .find(|node| node.phys.as_deref() == Some(phys))
        {
            return Some(node.path);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn run(config: Config) -> i32 {
    install_signal_handlers();

    let logger = match Logger::file(&config.log) {
        Ok(logger) => logger,
        Err(error) => {
            eprintln!(
                "uhid-vendor: não foi possível abrir {}: {error}",
                config.log.display()
            );
            return 1;
        }
    };
    let logger = Arc::new(Mutex::new(logger));
    let stats = Arc::new(Stats::default());

    let mut published: Vec<Published> = Vec::new();
    for (label, descriptor, phys, interface) in config.devices() {
        let name = format!(
            "HE65 V2 ({label}, {:04x}:{:04x})",
            config.vendor_id, config.product_id
        );
        let device = match UhidDevice::create(
            &descriptor,
            &name,
            config.vendor_id,
            config.product_id,
            BUS_USB,
            &phys,
        ) {
            Ok(device) => device,
            Err(error) => {
                eprintln!(
                    "uhid-vendor: não foi possível criar a coleção {label} em /dev/uhid: {error}"
                );
                teardown(&mut published);
                return 1;
            }
        };
        let server = match Server::spawn(
            device,
            He65Firmware::with_stats(Arc::clone(&stats)),
            Arc::clone(&logger),
        ) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("uhid-vendor: servidor da coleção {label}: {error}");
                teardown(&mut published);
                return 1;
            }
        };
        let node = wait_for_node(
            config.vendor_id,
            config.product_id,
            &phys,
            Instant::now() + Duration::from_secs(2),
        );
        {
            let mut log = logger.lock().expect("log");
            log.write(json!({
                "event": "created",
                "tool_version": VERSION,
                "collection": label,
                "vendor_id": format!("{:04x}", config.vendor_id),
                "product_id": format!("{:04x}", config.product_id),
                "phys": phys,
                "interface": interface,
                "descriptor_hex": descriptor.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                "node": node.as_ref().map(|path| path.display().to_string()),
            }));
        }
        published.push(Published {
            label,
            phys,
            interface,
            node,
            server,
        });
    }

    for device in &published {
        eprintln!(
            "uhid-vendor: {} (interface {}) em {} — {}",
            device.label,
            device.interface,
            device
                .node
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "hidraw? (não resolvido em 2 s)".to_string()),
            device.phys
        );
    }
    eprintln!(
        "uhid-vendor: pronto — {:04x}:{:04x} falsa, log em {}",
        config.vendor_id,
        config.product_id,
        config.log.display()
    );

    let started = Instant::now();
    while !SIGNAL.load(Ordering::SeqCst) {
        if config.seconds > 0 && started.elapsed() >= Duration::from_secs(config.seconds) {
            break;
        }
        if published.iter().all(|device| !device.server.is_running()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    teardown(&mut published);

    let Snapshot {
        frames,
        gets,
        unknown,
        echoed,
    } = stats.snapshot();
    {
        let mut log = logger.lock().expect("log");
        log.write(json!({
            "event": "summary",
            "frames": frames,
            "feature_reads": gets,
            "unknown_opcodes": unknown,
            "status_echoes": echoed,
            "elapsed_ms": started.elapsed().as_millis() as u64,
        }));
        let mut bye = line("bye");
        bye["frames"] = json!(frames);
        bye["reason"] = json!(if SIGNAL.load(Ordering::SeqCst) { "signal" } else { "device" });
        log.write(bye);
    }
    eprintln!(
        "uhid-vendor: encerrado — {frames} feature report(s), {gets} leitura(s), {unknown} opcode(s) desconhecido(s)"
    );
    0
}

fn teardown(published: &mut Vec<Published>) {
    for device in published.iter_mut() {
        let _ = device.server.shutdown();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        std::process::exit(0);
    }
    let config = match parse_args(&args) {
        Ok(config) => config,
        Err(detail) => {
            eprintln!("uhid-vendor: {detail}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    std::process::exit(run(config));
}
