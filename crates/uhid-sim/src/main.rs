//! `uhid-kbd` — start the virtual board and serve the kernel until Ctrl-C.
//!
//! ```text
//! uhid-kbd [--vid VID] [--pid PID] [--family yc500|gen2] [--name NOME]
//!          [--log ARQUIVO] [--force] [--describe]
//! ```
//!
//! The default identity is the yc500 test board used by the harness
//! (`0x3151:0x5054`, EPOMAKER HE75 V2 in the vendor registry). Any other
//! registry record works with `--vid/--pid`; the family is read from the
//! registry, never from the USB ID.
//!
//! An ID that already belongs to attached hardware is refused: two HID devices
//! with the same `vid:pid` are indistinguishable to a `vid:pid`-based opener,
//! and pretending otherwise would poison the acceptance proof.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use epomaker_registry::{Family as CatalogFamily, Registry};
use royuan_codec::Family;
use serde_json::json;
use uhid_sim::descriptor::{
    report_descriptor, summarize, BUS_USB, VENDOR_USAGE, VENDOR_USAGE_PAGE,
};
use uhid_sim::log::{line, Logger};
use uhid_sim::sysfs;
use uhid_sim::{Behaviour, FakeFirmware, Server, UhidDevice, VERSION};

/// The yc500 board the acceptance harness is tested against.
const DEFAULT_VENDOR_ID: u16 = 0x3151;
const DEFAULT_PRODUCT_ID: u16 = 0x5054;

const USAGE: &str = "\
uhid-kbd — teclado virtual ROYUAN em /dev/uhid

USO
  uhid-kbd [--vid HEX] [--pid HEX] [--family yc500|gen2] [--name NOME]
           [--settle-ms N] [--deaf-after N] [--log ARQUIVO] [--force] [--describe]

  O dispositivo aparece como um hidraw normal (usage page 0xFFFF, usage 2,
  feature/output de 64 bytes) mais uma coleção de teclado boot. Sem flags, usa
  a placa de teste yc500 0x3151:0x5054 (EPOMAKER HE75 V2 no catálogo).

  --settle-ms N  janela pós-enumeração em que a placa devolve o próprio pedido
                 em vez de responder (a HE65 V2 real só responde ~25 s depois)
  --deaf-after N depois de N quadros a placa fica surda: todo GET volta como
                 eco do pedido, até destruir e recriar o dispositivo
  --describe     imprime o resumo do report descriptor e sai
  --force        permite um vid:pid que já pertence a hardware anexado
  --log          grava o log JSONL no arquivo (padrão: stdout)

O processo atende GET_REPORT/SET_REPORT com um firmware ROYUAN falso (0x8F,
páginas de keymap yc500 e gen2, escrita de slot, LEDPARAM, camada Fn), mantém o
estado em memória e destrói o dispositivo no Ctrl-C.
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
    family: Option<Family>,
    name: Option<String>,
    log: Option<PathBuf>,
    force: bool,
    describe: bool,
    settle_ms: u64,
    deaf_after: Option<usize>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            vendor_id: DEFAULT_VENDOR_ID,
            product_id: DEFAULT_PRODUCT_ID,
            family: None,
            name: None,
            log: None,
            force: false,
            describe: false,
            settle_ms: 0,
            deaf_after: None,
        }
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

fn parse_family(raw: &str) -> Result<Family, String> {
    match raw {
        "yc500" | "royuan-yc500" => Ok(Family::Yc500),
        "gen2" | "royuan-gen2" => Ok(Family::Gen2),
        other => Err(format!(
            "família desconhecida: {other:?} (use yc500 ou gen2)"
        )),
    }
}

fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut config = Config::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--vid" => {
                index += 1;
                let raw = args.get(index).ok_or("--vid exige um valor")?;
                config.vendor_id = parse_u16(raw, "--vid")?;
            }
            "--pid" => {
                index += 1;
                let raw = args.get(index).ok_or("--pid exige um valor")?;
                config.product_id = parse_u16(raw, "--pid")?;
            }
            "--family" => {
                index += 1;
                let raw = args.get(index).ok_or("--family exige um valor")?;
                config.family = Some(parse_family(raw)?);
            }
            "--name" => {
                index += 1;
                config.name = Some(args.get(index).ok_or("--name exige um valor")?.to_string());
            }
            "--log" => {
                index += 1;
                config.log = Some(PathBuf::from(
                    args.get(index).ok_or("--log exige um caminho")?,
                ));
            }
            "--force" => config.force = true,
            "--describe" => config.describe = true,
            "--settle-ms" => {
                index += 1;
                let raw = args.get(index).ok_or("--settle-ms exige um valor")?;
                config.settle_ms = raw
                    .parse::<u64>()
                    .map_err(|_| format!("--settle-ms espera milissegundos, veio {raw:?}"))?;
            }
            "--deaf-after" => {
                index += 1;
                let raw = args.get(index).ok_or("--deaf-after exige um valor")?;
                config.deaf_after = Some(
                    raw.parse::<usize>()
                        .map_err(|_| format!("--deaf-after espera um número de quadros, veio {raw:?}"))?,
                );
            }
            other => return Err(format!("flag desconhecida: {other}")),
        }
        index += 1;
    }
    Ok(config)
}

/// The family as the vendor registry classified this record.
fn family_for(vendor_id: u16, product_id: u16) -> Result<Family, String> {
    let registry = Registry::embedded();
    let records = registry.by_usb_ids(vendor_id, product_id);
    if records.is_empty() {
        return Err(format!(
            "{vendor_id:04x}:{product_id:04x} não está no catálogo do fornecedor; \
             passe um vid:pid que exista (o UHID só cria placas que o harness consegue resolver)"
        ));
    }
    for record in records {
        match record.family() {
            CatalogFamily::RoyuanYc500 => return Ok(Family::Yc500),
            CatalogFamily::RoyuanGen2 => return Ok(Family::Gen2),
            _ => continue,
        }
    }
    Err(format!(
        "{vendor_id:04x}:{product_id:04x} está no catálogo, mas em uma pilha que o firmware \
         falso não fala (só royuan yc500 e gen2)"
    ))
}

fn describe() -> i32 {
    let descriptor = report_descriptor();
    let collections = summarize(&descriptor);
    let value = json!({
        "descriptor_bytes": descriptor.len(),
        "hex": descriptor.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        "collections": collections.iter().map(|collection| json!({
            "usage_page": collection.usage_page,
            "usage": collection.usage,
            "feature_bytes": collection.feature_bytes,
            "output_bytes": collection.output_bytes,
            "input_bytes": collection.input_bytes,
        })).collect::<Vec<_>>(),
        "vendor_collection": format!("{VENDOR_USAGE_PAGE:#06x}/{VENDOR_USAGE}"),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
    );
    0
}

fn run(config: Config) -> i32 {
    let family = match config.family {
        Some(family) => family,
        None => match family_for(config.vendor_id, config.product_id) {
            Ok(family) => family,
            Err(detail) => {
                eprintln!("uhid-kbd: {detail}");
                return 3;
            }
        },
    };

    if let Some(existing) = sysfs::conflicting_hidraw(config.vendor_id, config.product_id) {
        if !config.force {
            eprintln!(
                "uhid-kbd: {:04x}:{:04x} já pertence a {} ({}) e um opener por vid:pid não \
                 distingue os dois; use outro registro do catálogo (ex.: --vid 0x3151 --pid 0x5054) \
                 ou --force",
                config.vendor_id,
                config.product_id,
                existing.path.display(),
                existing.sysfs.display()
            );
            return 2;
        }
        eprintln!(
            "uhid-kbd: aviso — {:04x}:{:04x} também existe em {} (--force)",
            config.vendor_id,
            config.product_id,
            existing.path.display()
        );
    }

    let descriptor = report_descriptor();
    let name = config.name.clone().unwrap_or_else(|| {
        format!(
            "uhid-kbd {:04x}:{:04x} ({})",
            config.vendor_id,
            config.product_id,
            family.name()
        )
    });

    let device = match UhidDevice::create(
        &descriptor,
        &name,
        config.vendor_id,
        config.product_id,
        BUS_USB,
        "uhid-kbd/virtual",
    ) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("uhid-kbd: não foi possível criar o dispositivo em /dev/uhid: {error}");
            return 1;
        }
    };

    let mut logger = match &config.log {
        Some(path) => match Logger::file(path) {
            Ok(logger) => logger,
            Err(error) => {
                eprintln!(
                    "uhid-kbd: não foi possível abrir {}: {error}",
                    path.display()
                );
                return 1;
            }
        },
        None => Logger::stdout(),
    };

    let node = {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(node) = sysfs::uhid_hidraw(config.vendor_id, config.product_id) {
                break Some(node);
            }
            if Instant::now() > deadline {
                break None;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    };

    logger.write(json!({
        "event": "created",
        "tool_version": VERSION,
        "vendor_id": format!("{:04x}", config.vendor_id),
        "product_id": format!("{:04x}", config.product_id),
        "family": family.name(),
        "name": name,
        "descriptor_bytes": descriptor.len(),
        "vendor_collection": format!("{VENDOR_USAGE_PAGE:#06x}/{VENDOR_USAGE}"),
        "settle_ms": config.settle_ms,
        "deaf_after": config.deaf_after,
        "node": node.as_ref().map(|node| node.path.display().to_string()),
        "sysfs": node.as_ref().map(|node| node.sysfs.display().to_string()),
    }));

    let firmware = FakeFirmware::with_behaviour(
        family,
        config.vendor_id,
        config.product_id,
        Behaviour {
            settle_ms: config.settle_ms,
            deaf_after: config.deaf_after,
        },
    );
    let logger = uhid_sim::uhid::shared(logger);
    let mut server = match Server::spawn(device, firmware, logger.clone()) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("uhid-kbd: não foi possível iniciar o servidor: {error}");
            return 1;
        }
    };

    eprintln!(
        "uhid-kbd: {:04x}:{:04x} ({}) em {} — Ctrl-C para destruir",
        config.vendor_id,
        config.product_id,
        family.name(),
        node.as_ref()
            .map(|node| node.path.display().to_string())
            .unwrap_or_else(|| "/dev/hidraw? (nó não encontrado em 3 s)".to_string())
    );

    install_signal_handlers();
    while !SIGNAL.load(Ordering::SeqCst) && server.is_running() {
        std::thread::sleep(Duration::from_millis(100));
    }

    let _ = server.shutdown();
    {
        let mut logger = logger.lock().expect("log");
        logger.write(json!({
            "event": "destroyed",
            "vendor_id": format!("{:04x}", config.vendor_id),
            "product_id": format!("{:04x}", config.product_id),
        }));
        let mut line = line("bye");
        line["reason"] = json!(if SIGNAL.load(Ordering::SeqCst) {
            "signal"
        } else {
            "device"
        });
        logger.write(line);
    }
    eprintln!("uhid-kbd: dispositivo destruído");
    0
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
            eprintln!("uhid-kbd: {detail}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let code = if config.describe {
        describe()
    } else {
        run(config)
    };
    std::process::exit(code);
}
