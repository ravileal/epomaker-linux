//! `profile-copy` e `via-export`: as duas operações de perfil que a CLI não
//! alcançava.
//!
//! # `profile-copy`
//!
//! Copia a keymap base de um perfil para outro **numa única sessão**: lê os oito
//! reports de 64 B do perfil de origem (`0x8A`, a geometria de leitura do gen2),
//! reescreve a camada no destino com o bulk de dez páginas de 56 B (`0x0A`,
//! commit na última) e confere relendo o destino byte a byte.
//!
//! A regra da casa vale aqui de forma literal: uma rajada de leitura colada
//! numa escrita ensurdece a placa até o replug. Por isso o caminho é plano
//! primeiro, as leituras da origem são espaçadas em 30 ms (o piso medido em
//! `royuan_region::READ_SPACING_MS`), há 300 ms de pouso antes do primeiro frame
//! de escrita, e **nada** do perfil de destino é lido antes de escrever.
//!
//! Só o gen2: o yc500 transmite 504 dos 512 bytes da camada (os slots 126 e 127
//! não têm caminho de leitura nem de escrita), então copiar "a camada" nele
//! deixaria dois slots do destino em estado indefinido — recusa tipada em vez de
//! escrita parcial.
//!
//! # `via-export`
//!
//! Lê a keymap dinâmica de uma das dez placas QMK/VIA e grava um JSON que o VIA
//! abre: a definição oficial do `via-registry` (byte a byte a do vendor) mais um
//! `keymap` de camadas na ordem dos slots físicos do layout. Não é escrita no
//! dispositivo: o arquivo de saída não exige `--yes`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use epomaker_hid::{packet, REPORT_LEN};
use royuan_codec::keymap::{GEN2_BULK_PAGES, GEN2_READ_PAGES, LAYER_BYTES};
use royuan_codec::{Family, LayerKind, Os};
use serde_json::json;
use via_codec::{Geometry, Plan, Report, Request, Response};
use via_registry::{Definition, DefinitionEntry};

use crate::profile_cmd::{
    has, hex, option_value, parse_id, unverified, Board, CfgError, ClosedBoard, HidBoard, Outcome,
    WRITE_GAP_AFTER_MS,
};

/// Pausa entre duas leituras de página da keymap: o piso medido como seguro
/// (`royuan_region::READ_SPACING_MS`, 30 ms).
pub const READ_SPACING_MS: u64 = 30;
/// Espera de uma única leitura, como no resto dos comandos de configuração.
pub const READ_SETTLE_MS: u64 = 20;
/// Pausa de pouso entre a última leitura da origem e a primeira escrita.
///
/// Não é cadência do vendor: é a margem que separa a rajada de leitura da
/// escrita. O app nunca lê a keymap antes de escrever; nós precisamos ler (é a
/// origem da cópia), então a rajada termina e a placa descansa antes do `0x0A`.
pub const WRITE_LANDING_MS: u64 = 300;

pub fn copy_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.profile_copy")
}

pub fn export_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.via_export")
}

/// Erro do caminho VIA: diz o que a placa respondeu, sem inventar.
#[derive(Debug)]
pub enum ViaError {
    Usage(String),
    Registry(String),
    Unexpected {
        command: &'static str,
        detail: String,
    },
    Unhandled {
        command: &'static str,
    },
    ZeroLayers,
    Hid {
        vid: u16,
        pid: u16,
        reason: String,
    },
    ShortReply {
        got: usize,
    },
    Codec(via_codec::Error),
    Io {
        path: String,
        reason: String,
    },
}

impl std::fmt::Display for ViaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViaError::Usage(text) => write!(f, "{text}"),
            ViaError::Registry(reason) => write!(
                f,
                "{}",
                rust_i18n::t!("cli.profile_ops.invalid_official_definition", a0 = reason)
            ),
            ViaError::Unexpected { command, detail } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.profile_ops.unexpected_reply_to",
                    a0 = command,
                    a1 = detail
                )
            ),
            ViaError::Unhandled { command } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.profile_ops.the_board_does_not_know_0xff", a0 = command)
            ),
            ViaError::ZeroLayers => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!("cli.profile_ops.zero_layer_keymap_nothing_to_export")
                )
            }
            ViaError::Hid { vid, pid, reason } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.profile_ops.hid",
                    a0 = format!("{vid:04x}"),
                    a1 = format!("{pid:04x}"),
                    a2 = reason
                )
            ),
            ViaError::ShortReply { got } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.profile_ops.short_via_reply_bytes_minimum_32", a0 = got)
            ),
            ViaError::Codec(error) => write!(f, "{error}"),
            ViaError::Io { path, reason } => write!(
                f,
                "{}",
                rust_i18n::t!("cli.error.io_at", a0 = path, a1 = reason)
            ),
        }
    }
}

impl std::error::Error for ViaError {}

impl From<via_codec::Error> for ViaError {
    fn from(error: via_codec::Error) -> Self {
        ViaError::Codec(error)
    }
}

impl From<CfgError> for ViaError {
    fn from(error: CfgError) -> Self {
        ViaError::Usage(error.to_string())
    }
}

// ---------------------------------------------------------------------------
// profile-copy
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CopyArgs {
    pub vid: u16,
    pub pid: u16,
    pub from: u8,
    pub to: u8,
    pub plan_only: bool,
    pub yes: bool,
}

/// Perfis que a leitura gen2 endereça (`0x8A`, quatro blocos).
pub const GEN2_PROFILES: u8 = 4;

pub fn parse_copy(args: &[String]) -> Result<CopyArgs, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.profile_copy");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let from = option_value(args, "--from")
        .ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!("cli.profile_ops.from_n_is_required", a0 = USAGE).to_string(),
            )
        })?
        .parse::<u8>()
        .map_err(|_| {
            CfgError::Usage(rust_i18n::t!("cli.profile_ops.from_n_is_not_a_profile").to_string())
        })?;
    let to = option_value(args, "--to")
        .ok_or_else(|| {
            CfgError::Usage(
                rust_i18n::t!("cli.profile_ops.to_m_is_required", a0 = USAGE).to_string(),
            )
        })?
        .parse::<u8>()
        .map_err(|_| {
            CfgError::Usage(rust_i18n::t!("cli.profile_ops.to_m_is_not_a_profile").to_string())
        })?;
    if from >= GEN2_PROFILES || to >= GEN2_PROFILES {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.profile_ops.profile_outside_0_gen2_addresses_profiles",
                a0 = from,
                a1 = to,
                a2 = GEN2_PROFILES - 1,
                a3 = GEN2_PROFILES
            )
            .to_string(),
        ));
    }
    if from == to {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.profile_ops.from_and_to_are_the_same",
                a0 = from,
                a1 = to
            )
            .to_string(),
        ));
    }
    Ok(CopyArgs {
        vid,
        pid,
        from,
        to,
        plan_only: has(args, "--plan"),
        yes: has(args, "--yes"),
    })
}

fn page_request(profile: u8, page: u8) -> [u8; REPORT_LEN] {
    packet(0x8A, &[profile, 0xFF, page, 0, 0, 0])
}

/// Lê a camada base inteira de um perfil: oito reports de 64 B, espaçados.
pub fn read_layer(board: &mut dyn Board, profile: u8) -> Result<Vec<u8>, CfgError> {
    let mut out = Vec::with_capacity(LAYER_BYTES);
    for page in 0..GEN2_READ_PAGES {
        if page > 0 {
            std::thread::sleep(Duration::from_millis(READ_SPACING_MS));
        }
        let request = page_request(profile, page);
        let reply = board.read(&request, READ_SETTLE_MS)?;
        if reply == request {
            return Err(CfgError::unsupported(0x8A, "GET_KEYMATRIX"));
        }
        out.extend_from_slice(&reply[..REPORT_LEN]);
    }
    Ok(out)
}

/// Os dez frames de escrita de uma camada no perfil de destino, na ordem.
pub fn write_frames(profile: u8, layer: &[u8]) -> Result<Vec<[u8; REPORT_LEN]>, CfgError> {
    royuan_codec::keymap::encode_layer(Family::Gen2, LayerKind::Base, profile, Os::Win, layer)
        .map_err(|error| {
            CfgError::Usage(
                rust_i18n::t!("cli.profile_ops.gen2_bulk_did_not_encode_the", a0 = error)
                    .to_string(),
            )
        })
}

fn print_copy_plan(args: &CopyArgs) {
    // A camada de zeros dá o cabeçalho e o checksum exatos de cada frame: o
    // checksum cobre só os bytes 0..6, então não depende do payload.
    let zero = vec![0u8; LAYER_BYTES];
    let frames = write_frames(args.to, &zero).expect("camada de zeros sempre codifica");
    let read = page_request(args.from, 0);
    println!(
        "{}",
        rust_i18n::t!("cli.profile_ops.plan_profile_copy_gen2_nothing_was")
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.source_profile_0x8a_reads_b_ms",
            a0 = args.from,
            a1 = GEN2_READ_PAGES,
            a2 = LAYER_BYTES,
            a3 = READ_SPACING_MS
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.target_profile_0x0a_writes_56_b",
            a0 = args.to,
            a1 = GEN2_BULK_PAGES
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.check_0x8a_reads_of_profile_compared",
            a0 = GEN2_READ_PAGES,
            a1 = args.to
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.profile_ops.read_1_8", a0 = hex(&read[..8]))
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.write_1",
            a0 = frames.len(),
            a1 = hex(&frames[0][..8])
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.write",
            a0 = frames.len(),
            a1 = frames.len(),
            a2 = hex(&frames[frames.len() - 1][..8])
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.landing_ms_between_the_last_read",
            a0 = WRITE_LANDING_MS
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.cadence_10_ms_before_each_frame",
            a0 = WRITE_GAP_AFTER_MS
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.the_frames_come_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
}

/// Executa o plano com uma placa (falsa nos testes). Devolve o que foi escrito e
/// o que foi lido, para o relatório.
pub fn run_copy_with_board(board: &mut dyn Board, args: &CopyArgs) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    if args.plan_only || !args.yes {
        print_copy_plan(args);
        return Ok(outcome);
    }

    let source = read_layer(board, args.from)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.source_profile_read_b_pages_ms",
            a0 = args.from,
            a1 = source.len(),
            a2 = GEN2_READ_PAGES,
            a3 = READ_SPACING_MS
        )
    );

    let frames = write_frames(args.to, &source)?;
    let started = Instant::now();
    for (index, frame) in frames.iter().enumerate() {
        let before = if index == 0 {
            WRITE_LANDING_MS
        } else {
            crate::profile_cmd::WRITE_GAP_BEFORE_MS
        };
        let after = if index + 1 == frames.len() {
            WRITE_GAP_AFTER_MS
        } else {
            0
        };
        board.write(frame, before, after)?;
        outcome.writes += 1;
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.target_profile_written_pages_in_s",
            a0 = args.to,
            a1 = frames.len(),
            a2 = format!("{:.1}", started.elapsed().as_secs_f64())
        )
    );

    let written = read_layer(board, args.to)?;
    if written != source {
        let offset = written
            .iter()
            .zip(&source)
            .position(|(got, want)| got != want)
            .unwrap_or(0);
        return Err(CfgError::Mismatch {
            command: "profile-copy",
            expected: rust_i18n::t!(
                "cli.profile_ops.byte",
                a0 = format!("{:04x}", offset),
                a1 = format!("{:02x}", source[offset])
            )
            .to_string(),
            found: rust_i18n::t!(
                "cli.profile_ops.byte",
                a0 = format!("{:04x}", offset),
                a1 = format!("{:02x}", written[offset])
            )
            .to_string(),
        });
    }
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.verdict_profile_is_byte_for_byte",
            a0 = args.to,
            a1 = args.from,
            a2 = written.len()
        )
    );
    Ok(outcome)
}

pub fn run_copy(vid: u16, pid: u16, family: Family, args: &CopyArgs) -> Result<Outcome, CfgError> {
    if family != Family::Gen2 {
        return Err(CfgError::Usage(
            rust_i18n::t!(
                "cli.profile_ops.profile_copy_only_covers_gen2_transmits",
                a0 = family.name()
            )
            .to_string(),
        ));
    }
    if args.plan_only || !args.yes {
        let mut closed = ClosedBoard;
        return run_copy_with_board(&mut closed, args);
    }
    let mut board = HidBoard::open(vid, pid)?;
    run_copy_with_board(&mut board, args)
}

// ---------------------------------------------------------------------------
// via-export
// ---------------------------------------------------------------------------

/// O fio do VIA: um report de 32 B entra, outro sai.
pub trait ViaLink {
    fn exchange(&mut self, request: Report) -> Result<Report, ViaError>;
}

/// O canal real: usage page `0xFF60`, usage `0x61`, report id 0.
///
/// A conversão para o buffer do hidapi é 33 bytes (id + 32), não 65: no VIA o
/// feature report tem 32 bytes de payload, e mandar 65 faria o kernel recusar o
/// `HIDIOCSFEATURE` por tamanho.
pub struct HidVia {
    device: hidapi::HidDevice,
    vid: u16,
    pid: u16,
}

impl HidVia {
    pub fn open(vid: u16, pid: u16) -> Result<Self, ViaError> {
        let api = hidapi::HidApi::new().map_err(|error| ViaError::Hid {
            vid,
            pid,
            reason: error.to_string(),
        })?;
        let info = api
            .device_list()
            .find(|device| {
                device.vendor_id() == vid
                    && device.product_id() == pid
                    && device.usage_page() == via_codec::RAW_USAGE_PAGE
                    && device.usage() == via_codec::RAW_USAGE
            })
            .ok_or(ViaError::Hid {
                vid,
                pid,
                reason: rust_i18n::t!(
                    "cli.profile_ops.no_interface_on_usage_page",
                    a0 = format!("{:04x}", via_codec::RAW_USAGE_PAGE),
                    a1 = via_codec::RAW_USAGE
                )
                .to_string(),
            })?;
        let device = info.open_device(&api).map_err(|error| ViaError::Hid {
            vid,
            pid,
            reason: error.to_string(),
        })?;
        Ok(Self { device, vid, pid })
    }
}

impl ViaLink for HidVia {
    fn exchange(&mut self, request: Report) -> Result<Report, ViaError> {
        let wire = request.to_wire();
        self.device
            .send_feature_report(&wire)
            .map_err(|error| ViaError::Hid {
                vid: self.vid,
                pid: self.pid,
                reason: error.to_string(),
            })?;
        std::thread::sleep(Duration::from_millis(20));
        let mut buffer = [0u8; via_codec::WIRE_LEN];
        let got = self
            .device
            .get_feature_report(&mut buffer)
            .map_err(|error| ViaError::Hid {
                vid: self.vid,
                pid: self.pid,
                reason: error.to_string(),
            })?;
        if got < via_codec::REPORT_LEN {
            return Err(ViaError::ShortReply { got });
        }
        Report::from_wire(&buffer[..via_codec::REPORT_LEN]).map_err(ViaError::Codec)
    }
}

#[derive(Debug, Clone)]
pub struct ExportArgs {
    pub vid: u16,
    pub pid: u16,
    pub out: PathBuf,
}

pub fn parse_export(args: &[String]) -> Result<ExportArgs, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.via_export");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    if let Some(family) = option_value(args, "--family") {
        if family != "via" && family != "qmk" {
            return Err(CfgError::Usage(
                rust_i18n::t!("cli.profile_ops.family_does_not_apply_to_via", a0 = family)
                    .to_string(),
            ));
        }
    }
    let out = option_value(args, "--out").ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!("cli.profile_ops.out_file_json_is_required", a0 = USAGE).to_string(),
        )
    })?;
    Ok(ExportArgs {
        vid,
        pid,
        out: PathBuf::from(out),
    })
}

/// Nomes dos keycodes que o export usa.
///
/// Só a faixa HID Keyboard/Keypad (`0x04..=0xE7`) tem nome QMK estável derivado
/// do próprio valor; fora dela o número vai em hex, sem inventar um `KC_...`
/// que o firmware não conhece. `KC_NO` e `KC_TRNS` são os dois estruturais.
pub fn keycode_name(raw: u16) -> String {
    const BASIC: [&str; 112] = [
        "KC_A", "KC_B", "KC_C", "KC_D", "KC_E", "KC_F", "KC_G", "KC_H", "KC_I", "KC_J", "KC_K",
        "KC_L", "KC_M", "KC_N", "KC_O", "KC_P", "KC_Q", "KC_R", "KC_S", "KC_T", "KC_U", "KC_V",
        "KC_W", "KC_X", "KC_Y", "KC_Z", "KC_1", "KC_2", "KC_3", "KC_4", "KC_5", "KC_6", "KC_7",
        "KC_8", "KC_9", "KC_0", "KC_ENT", "KC_ESC", "KC_BSPC", "KC_TAB", "KC_SPC", "KC_MINS",
        "KC_EQL", "KC_LBRC", "KC_RBRC", "KC_BSLS", "KC_NUHS", "KC_SCLN", "KC_QUOT", "KC_GRV",
        "KC_COMM", "KC_DOT", "KC_SLSH", "KC_CAPS", "KC_F1", "KC_F2", "KC_F3", "KC_F4", "KC_F5",
        "KC_F6", "KC_F7", "KC_F8", "KC_F9", "KC_F10", "KC_F11", "KC_F12", "KC_PSCR", "KC_SLCK",
        "KC_PAUS", "KC_INS", "KC_HOME", "KC_PGUP", "KC_DEL", "KC_END", "KC_PGDN", "KC_RGHT",
        "KC_LEFT", "KC_DOWN", "KC_UP", "KC_NUM", "KC_PSLS", "KC_PAST", "KC_PMNS", "KC_PPLS",
        "KC_PENT", "KC_P1", "KC_P2", "KC_P3", "KC_P4", "KC_P5", "KC_P6", "KC_P7", "KC_P8", "KC_P9",
        "KC_P0", "KC_PDOT", "KC_NUBS", "KC_APP", "KC_PWR", "KC_PEQL", "KC_F13", "KC_F14", "KC_F15",
        "KC_F16", "KC_F17", "KC_F18", "KC_F19", "KC_F20", "KC_F21", "KC_F22", "KC_F23", "KC_F24",
    ];
    const MODS: [&str; 8] = [
        "KC_LCTL", "KC_LSFT", "KC_LALT", "KC_LGUI", "KC_RCTL", "KC_RSFT", "KC_RALT", "KC_RGUI",
    ];
    match raw {
        0x0000 => "KC_NO".to_string(),
        0x0001 => "KC_TRNS".to_string(),
        0x0004..=0x0073 => BASIC[(raw - 0x0004) as usize].to_string(),
        0x00E0..=0x00E7 => MODS[(raw - 0x00E0) as usize].to_string(),
        other => format!("0x{other:04X}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSummary {
    pub model: &'static str,
    pub usb: String,
    pub layers: u8,
    pub rows: u8,
    pub cols: u8,
    pub keys_per_layer: usize,
    pub chunks: usize,
    pub path: PathBuf,
}

/// Monta o JSON de saída: a definição oficial mais o `keymap` lido.
pub fn export_json(
    entry: &DefinitionEntry,
    definition: &Definition,
    geometry: &Geometry,
    blob: &[u8],
    layers: u8,
) -> Result<String, ViaError> {
    let mut root: serde_json::Value = serde_json::from_str(entry.json).map_err(|error| {
        ViaError::Registry(rust_i18n::t!("cli.profile_ops.embedded_json", a0 = error).to_string())
    })?;
    let object = root.as_object_mut().ok_or_else(|| {
        ViaError::Registry(
            rust_i18n::t!("cli.profile_ops.the_definition_is_not_an_object").to_string(),
        )
    })?;
    object.insert("version".to_string(), json!(1));
    object.insert("layout_options".to_string(), json!(0));
    object.insert("layers".to_string(), json!(layers));

    let mut layers_json = Vec::with_capacity(usize::from(layers));
    for layer in 0..layers {
        let mut row = Vec::with_capacity(definition.key_count());
        for position in definition.positions() {
            let keycode = geometry
                .keycode_at(blob, layer, position.row, position.col)
                .map_err(ViaError::Codec)?;
            row.push(json!(keycode_name(keycode.raw())));
        }
        layers_json.push(json!(row));
    }
    object.insert("keymap".to_string(), json!(layers_json));
    serde_json::to_string_pretty(&root).map_err(|error| {
        ViaError::Registry(rust_i18n::t!("cli.profile_ops.serialisation", a0 = error).to_string())
    })
}

fn roundtrip(
    link: &mut dyn ViaLink,
    request: Request,
    command: &'static str,
) -> Result<Report, ViaError> {
    let report = request.encode()?;
    let reply = link.exchange(report)?;
    match Response::decode(&reply) {
        Ok(Response::Unhandled) => Err(ViaError::Unhandled { command }),
        Ok(_) => Ok(reply),
        Err(error) => Err(ViaError::Unexpected {
            command,
            detail: error.to_string(),
        }),
    }
}

/// Lê a keymap e escreve o arquivo. Devolve o resumo do que foi lido.
pub fn export(
    entry: &DefinitionEntry,
    link: &mut dyn ViaLink,
    out: &Path,
) -> Result<ExportSummary, ViaError> {
    let definition = entry
        .parse()
        .map_err(|problem| ViaError::Registry(problem.to_string()))?;

    let version_reply = roundtrip(
        link,
        Request::get_protocol_version(),
        "GET_PROTOCOL_VERSION",
    )?;
    let version = match Response::decode(&version_reply)? {
        Response::ProtocolVersion { version } => version,
        other => {
            return Err(ViaError::Unexpected {
                command: "GET_PROTOCOL_VERSION",
                detail: format!("{other:?}"),
            })
        }
    };
    via_codec::check_protocol(version)?;
    println!(
        "{}",
        rust_i18n::t!("cli.profile_ops.protocol", a0 = version)
    );

    let layers_reply = roundtrip(link, Request::GetLayerCount, "GET_LAYER_COUNT")?;
    let layers = match Response::decode(&layers_reply)? {
        Response::LayerCount { count } => count,
        other => {
            return Err(ViaError::Unexpected {
                command: "GET_LAYER_COUNT",
                detail: format!("{other:?}"),
            })
        }
    };
    if layers == 0 {
        return Err(ViaError::ZeroLayers);
    }

    let geometry = definition.geometry(layers)?;
    let plan = Plan::keymap(&geometry)?;
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile_ops.geometry_layers_x_28_b_reports",
            a0 = layers,
            a1 = geometry.rows(),
            a2 = geometry.cols(),
            a3 = plan.chunk_count()
        )
    );

    let mut replies = Vec::with_capacity(plan.chunk_count());
    for request in plan.read_requests() {
        let report = request.encode()?;
        let reply = link.exchange(report)?;
        if let Ok(Response::Unhandled) = Response::decode(&reply) {
            return Err(ViaError::Unhandled {
                command: "DYNAMIC_KEYMAP_GET_BUFFER",
            });
        }
        replies.push(reply);
    }
    let blob = plan.assemble(&replies)?;
    let json = export_json(entry, &definition, &geometry, &blob, layers)?;

    // Reabrir antes de gravar: nunca entregar ao VIA um arquivo que o próprio
    // parser do registry não lê.
    let reparsed = Definition::parse(&json).map_err(|problem| {
        ViaError::Registry(
            rust_i18n::t!("cli.profile_ops.the_export_does_not_reopen", a0 = problem).to_string(),
        )
    })?;
    if reparsed.usb() != definition.usb() || reparsed.matrix() != definition.matrix() {
        return Err(ViaError::Registry(
            rust_i18n::t!("cli.profile_ops.the_export_did_not_preserve_the").to_string(),
        ));
    }
    if reparsed.positions() != definition.positions() {
        return Err(ViaError::Registry(
            rust_i18n::t!("cli.profile_ops.the_export_did_not_preserve_the_2").to_string(),
        ));
    }

    std::fs::write(out, &json).map_err(|error| ViaError::Io {
        path: out.display().to_string(),
        reason: error.to_string(),
    })?;

    Ok(ExportSummary {
        model: entry.model,
        usb: format!("{:04x}:{:04x}", entry.vendor_id, entry.product_id),
        layers,
        rows: definition.matrix().rows,
        cols: definition.matrix().cols,
        keys_per_layer: definition.key_count(),
        chunks: plan.chunk_count(),
        path: out.to_path_buf(),
    })
}

fn definition_for(vid: u16, pid: u16) -> Result<&'static DefinitionEntry, CfgError> {
    via_registry::for_usb_id(vid, pid).ok_or_else(|| {
        CfgError::Usage(
            rust_i18n::t!(
                "cli.profile_ops.is_not_among_via_registry_s",
                a0 = format!("{:04x}", vid),
                a1 = format!("{:04x}", pid),
                a2 = via_registry::definitions()
                    .iter()
                    .map(|board| format!(
                        "{} ({:04x}:{:04x})",
                        board.model, board.vendor_id, board.product_id
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .to_string(),
        )
    })
}

pub fn run_export(args: &ExportArgs) -> Result<ExportSummary, ViaError> {
    let entry = definition_for(args.vid, args.pid).map_err(ViaError::from)?;
    let mut link = HidVia::open(args.vid, args.pid)?;
    export(entry, &mut link, &args.out)
}

fn via_fail(error: ViaError) -> ExitCode {
    eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
    ExitCode::FAILURE
}

pub fn export_cli(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{}", export_help());
        return ExitCode::SUCCESS;
    }
    let parsed = match parse_export(args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{}", rust_i18n::t!("cli.error.error", a0 = error));
            return ExitCode::from(2);
        }
    };
    match run_export(&parsed) {
        Ok(summary) => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.profile_ops.exported",
                    a0 = summary.model,
                    a1 = format!("{:04x}", parsed.vid),
                    a2 = format!("{:04x}", parsed.pid),
                    a3 = summary.path.display()
                )
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.profile_ops.format_layers_x_matrix_keys_per",
                    a0 = summary.layers,
                    a1 = summary.rows,
                    a2 = summary.cols,
                    a3 = summary.keys_per_layer,
                    a4 = summary.chunks
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.profile_ops.check_the_file_reopens_through_the")
            );
            println!(
                "{}",
                rust_i18n::t!("cli.profile_ops.note_was_not_opened_in_the")
            );
            ExitCode::SUCCESS
        }
        Err(error) => via_fail(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use epomaker_hid::REPORT_LEN as LEN;
    use serde_json::Value;
    use via_codec::{Keycode, Simulator};

    // --- placa falsa do gen2 ------------------------------------------------

    /// Um gen2 em memória com quatro perfis de 512 B.
    struct FakeGen2 {
        profiles: Vec<Vec<u8>>,
        reads: Vec<[u8; LEN]>,
        writes: Vec<[u8; LEN]>,
    }

    impl FakeGen2 {
        fn new() -> Self {
            let mut profiles = Vec::new();
            for profile in 0..GEN2_PROFILES {
                let mut layer = vec![0u8; LAYER_BYTES];
                for (slot, chunk) in layer.chunks_mut(4).enumerate() {
                    chunk[1] = profile;
                    chunk[2] = slot as u8;
                }
                profiles.push(layer);
            }
            Self {
                profiles,
                reads: Vec::new(),
                writes: Vec::new(),
            }
        }

        fn args(from: u8, to: u8, yes: bool) -> CopyArgs {
            CopyArgs {
                vid: 0x3151,
                pid: 0x5030,
                from,
                to,
                plan_only: false,
                yes,
            }
        }
    }

    impl Board for FakeGen2 {
        fn read(&mut self, request: &[u8; LEN], _settle_ms: u64) -> Result<[u8; LEN], CfgError> {
            self.reads.push(*request);
            if request[0] != 0x8A {
                return Err(CfgError::Hw(format!(
                    "a placa falsa não conhece a leitura 0x{:02x}",
                    request[0]
                )));
            }
            let profile = request[1] as usize;
            let page = request[3] as usize;
            if profile >= self.profiles.len() {
                return Ok(*request);
            }
            let start = page * LEN;
            let mut reply = [0u8; LEN];
            reply.copy_from_slice(&self.profiles[profile][start..start + LEN]);
            Ok(reply)
        }

        fn write(
            &mut self,
            frame: &[u8; LEN],
            _gap_before_ms: u64,
            _gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            self.writes.push(*frame);
            if frame[0] != 0x0A {
                return Err(CfgError::Hw(format!(
                    "a placa falsa não conhece a escrita 0x{:02x}",
                    frame[0]
                )));
            }
            let profile = frame[1] as usize;
            let page = frame[3] as usize;
            let len = frame[4] as usize;
            let start = page * 56;
            self.profiles[profile][start..start + len].copy_from_slice(&frame[8..8 + len]);
            Ok(())
        }
    }

    #[test]
    fn o_plano_do_profile_copy_nao_le_nem_escreve() {
        let mut board = FakeGen2::new();
        let args = FakeGen2::args(1, 3, false);
        let outcome = run_copy_with_board(&mut board, &args).expect("plano");
        assert!(board.reads.is_empty(), "o plano não lê");
        assert!(board.writes.is_empty(), "o plano não escreve");
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn o_plano_completa_com_uma_placa_fechada() {
        let mut closed = ClosedBoard;
        let args = FakeGen2::args(0, 2, false);
        assert!(run_copy_with_board(&mut closed, &args).is_ok());
    }

    #[test]
    fn a_copia_le_origem_escreve_destino_e_confere() {
        let mut board = FakeGen2::new();
        let source = board.profiles[1].clone();
        let args = FakeGen2::args(1, 3, true);
        let outcome = run_copy_with_board(&mut board, &args).expect("cópia");

        assert_eq!(outcome.writes, usize::from(GEN2_BULK_PAGES));
        assert_eq!(board.writes.len(), 10);
        assert_eq!(board.writes[0][0], 0x0A);
        assert_eq!(board.writes[0][1], 3, "perfil de destino no byte 1");
        assert_eq!(board.writes[0][3], 0, "primeira página");
        assert_eq!(board.writes[0][5], 0, "só a última commita");
        assert_eq!(board.writes[9][3], 9);
        assert_eq!(board.writes[9][5], 1, "commit na última página");
        assert_eq!(
            board.profiles[3], source,
            "o destino é byte a byte a origem"
        );
        assert_eq!(board.profiles[1], source, "a origem não muda");

        // 8 leituras da origem, 10 escritas, 8 leituras da conferência.
        assert_eq!(board.reads.len(), 16);
        assert!(board.reads.iter().all(|request| request[0] == 0x8A));
        assert_eq!(
            board.reads[..8].iter().map(|r| r[1]).collect::<Vec<_>>(),
            vec![1; 8]
        );
        assert_eq!(
            board.reads[8..].iter().map(|r| r[1]).collect::<Vec<_>>(),
            vec![3; 8]
        );
        // Nenhuma leitura do perfil de destino antes da primeira escrita.
        assert_eq!(
            board.reads[8][1], 3,
            "a primeira leitura do destino é a conferência"
        );
    }

    #[test]
    fn a_conferencia_divergente_aborta() {
        struct Deaf(FakeGen2);
        impl Board for Deaf {
            fn read(&mut self, request: &[u8; LEN], settle: u64) -> Result<[u8; LEN], CfgError> {
                let mut reply = self.0.read(request, settle)?;
                reply[0] ^= 0xFF;
                Ok(reply)
            }
            fn write(
                &mut self,
                frame: &[u8; LEN],
                before: u64,
                after: u64,
            ) -> Result<(), CfgError> {
                self.0.write(frame, before, after)
            }
        }
        let mut board = Deaf(FakeGen2::new());
        let args = FakeGen2::args(1, 2, true);
        let error = run_copy_with_board(&mut board, &args).expect_err("divergência aborta");
        assert!(matches!(
            error,
            CfgError::Mismatch {
                command: "profile-copy",
                ..
            }
        ));
        assert_eq!(board.0.writes.len(), 10);
    }

    #[test]
    fn o_parse_do_profile_copy_recusa_mesmo_perfil_e_fora_da_faixa() {
        let same = vec![
            "3151".into(),
            "5030".into(),
            "--from".into(),
            "1".into(),
            "--to".into(),
            "1".into(),
        ];
        assert!(parse_copy(&same).is_err());

        let out = vec![
            "3151".into(),
            "5030".into(),
            "--from".into(),
            "0".into(),
            "--to".into(),
            "4".into(),
        ];
        assert!(parse_copy(&out).is_err());
    }

    // --- placa falsa do VIA ------------------------------------------------

    struct SimLink {
        sim: Simulator,
        commands: Vec<u8>,
    }

    impl SimLink {
        fn new(geometry: Geometry, blob: &[u8]) -> Self {
            let mut sim = Simulator::new(geometry);
            sim.set_keymap(blob);
            Self {
                sim,
                commands: Vec::new(),
            }
        }
    }

    impl ViaLink for SimLink {
        fn exchange(&mut self, request: Report) -> Result<Report, ViaError> {
            self.commands.push(request.byte(0));
            Ok(self.sim.handle(&request))
        }
    }

    fn luma84() -> &'static DefinitionEntry {
        via_registry::entry("Luma84").expect("Luma84 no registry")
    }

    fn luma_blob(geometry: &Geometry) -> Vec<u8> {
        let mut keycodes = vec![Keycode::NO; geometry.total_keycodes()];
        keycodes[0] = Keycode(0x04); // KC_A em (0,0) da camada 0
        keycodes[1] = Keycode(0x05); // KC_B em (0,1)
        keycodes[geometry.keycodes_per_layer()] = Keycode(0x04); // camada 1
        geometry.encode_keymap(&keycodes).expect("blob")
    }

    fn temp_out(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "epomaker-via-export-{}-{name}.json",
            std::process::id()
        ))
    }

    #[test]
    fn o_export_reabre_e_valida_contra_o_layout_oficial() {
        let entry = luma84();
        let official = entry.parse().expect("definição oficial");
        let geometry = official.geometry(3).expect("geometria");
        let blob = luma_blob(&geometry);
        let mut link = SimLink::new(geometry, &blob);
        let out = temp_out("roundtrip");

        let summary = export(entry, &mut link, &out).expect("export");
        assert_eq!(summary.layers, 3);
        assert_eq!(summary.keys_per_layer, official.key_count());

        let text = std::fs::read_to_string(&out).expect("arquivo escrito");
        let _ = std::fs::remove_file(&out);
        let reopened = Definition::parse(&text).expect("o export reabre");
        assert_eq!(reopened.usb(), official.usb());
        assert_eq!(reopened.matrix(), official.matrix());
        assert_eq!(reopened.positions(), official.positions());
        assert!(reopened.check(official.usb()).is_ok());

        let value: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(value["layers"], 3);
        assert_eq!(value["version"], 1);
        let layers = value["keymap"].as_array().expect("keymap");
        assert_eq!(layers.len(), 3);
        for layer in layers {
            assert_eq!(
                layer.as_array().expect("camada").len(),
                official.key_count()
            );
        }
        // O slot físico (0,0) é a primeira entrada e carrega o KC_A lido.
        assert_eq!(layers[0][0], "KC_A");
        assert_eq!(layers[0][1], "KC_B");
        assert_eq!(layers[1][0], "KC_A");

        // Só leituras: 0x01, 0x11 e 0x12.
        assert_eq!(link.commands[0], 0x01);
        assert_eq!(link.commands[1], 0x11);
        assert!(link.commands[2..].iter().all(|command| *command == 0x12));
        assert!(!link.commands.iter().any(|command| *command == 0x13));
    }

    #[test]
    fn o_export_recusa_par_fora_do_registry() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let error = definition_for(0x1234, 0x5678)
            .err()
            .expect("fora do registry");
        assert!(error.to_string().contains("Luma84"), "{error}");
        assert!(
            error.to_string().contains("não está entre as dez"),
            "{error}"
        );
    }

    #[test]
    fn nomes_de_keycode_nao_inventam_a_faixa_quantum() {
        assert_eq!(keycode_name(0x0000), "KC_NO");
        assert_eq!(keycode_name(0x0001), "KC_TRNS");
        assert_eq!(keycode_name(0x0004), "KC_A");
        assert_eq!(keycode_name(0x0028), "KC_ENT");
        assert_eq!(keycode_name(0x00E0), "KC_LCTL");
        assert_eq!(keycode_name(0x0100), "0x0100");
    }

    #[test]
    fn o_parse_do_via_export_exige_out_e_recusa_familia_errada() {
        let no_out = vec!["342d".into(), "e4d2".into()];
        assert!(parse_export(&no_out).is_err());

        let bad_family = vec![
            "342d".into(),
            "e4d2".into(),
            "--out".into(),
            "/tmp/x.json".into(),
            "--family".into(),
            "gen2".into(),
        ];
        assert!(parse_export(&bad_family).is_err());

        let ok = vec![
            "342d".into(),
            "e4d2".into(),
            "--out".into(),
            "/tmp/x.json".into(),
            "--family".into(),
            "via".into(),
        ];
        assert!(parse_export(&ok).is_ok());
    }
}
