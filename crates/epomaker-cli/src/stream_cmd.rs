//! `music`, `screen-sync` e `oled-panel`: as três bibliotecas da onda 3
//! ligadas como subcomandos que rodam e saem.
//!
//! Nada aqui vira serviço residente: cada comando abre a captura, envia os
//! frames enquanto o prazo durar e termina. A captura de áudio usa uma thread
//! auxiliar só para casar o modelo push de `epomaker-music` com o laço pull
//! deste módulo; ela morre com o processo, como o `parec`.
//!
//! # Disciplina de escrita
//!
//! * sem `--yes` (ou com `--plan`, que vence) o comando captura **um** frame,
//!   imprime o hex e a configuração detectada e sai: o HID não é aberto;
//! * com `--yes` cada iteração envia exatamente um frame de 64 bytes;
//! * falha de captura aborta antes de qualquer escrita — nunca um frame de
//!   zeros no lugar de um sensor que não respondeu;
//! * os três carregam a etiqueta [`UNVERIFIED`]: o frame de ritmo `52 59 0d` e
//!   o de cor `14 01` vêm do caminho do `iot_manager` e nunca foram vistos
//!   numa HE65 V2 3151:5030.

use std::fmt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Etiqueta obrigatória em tudo que estes comandos imprimem.
pub fn unverified() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.common.unverified")
}

/// Tamanho do relatório de feature que os três frames ocupam.
pub const FRAME_LEN: usize = 64;

/// Taxa nominal da captura de áudio: 48 kHz / hop 1024.
pub const MUSIC_NOMINAL_FPS: f64 = 48_000.0 / 1_024.0;

pub fn music_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.music")
}

/// Fonte Pulse que o servidor resolve para o monitor do sink padrão.
pub const MUSIC_DEFAULT_DEVICE: &str = epomaker_music::DEFAULT_MONITOR;

/// Um parâmetro do `Configure` do serviço de ritmo do fornecedor.
///
/// Mesma tabela de `crates/epomaker-daemon/src/music.rs::SPECS`, cuja origem
/// é `re/analysis/feature-audit/vendor-services.md:117-122`
/// (`4790de3e.js@44277` para as faixas, `@46930` para os padrões).
#[derive(Clone, Copy, Debug)]
pub struct MusicParam {
    /// Flag da CLI.
    pub flag: &'static str,
    /// Nome do campo no `Configuration` do fornecedor.
    pub field: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// `attack_frames` é `int32`; os outros são `float`.
    pub integer: bool,
}

pub const MUSIC_PARAMS: [MusicParam; 7] = [
    MusicParam {
        flag: "--gain",
        field: "gain",
        min: 1.0,
        max: 20.0,
        default: 10.0,
        integer: false,
    },
    MusicParam {
        flag: "--tilt",
        field: "tilt_factor",
        min: 0.0,
        max: 2.0,
        default: 0.5,
        integer: false,
    },
    MusicParam {
        flag: "--contrast",
        field: "contrast_factor",
        min: 0.5,
        max: 4.0,
        default: 2.0,
        integer: false,
    },
    MusicParam {
        flag: "--release",
        field: "release_factor",
        min: 0.5,
        max: 0.99,
        default: 0.85,
        integer: false,
    },
    MusicParam {
        flag: "--min-db",
        field: "min_db",
        min: -80.0,
        max: -20.0,
        default: -60.0,
        integer: false,
    },
    MusicParam {
        flag: "--max-db",
        field: "max_db",
        min: -20.0,
        max: 20.0,
        default: 0.0,
        integer: false,
    },
    MusicParam {
        flag: "--attack-frames",
        field: "attack_frames",
        min: 1.0,
        max: 20.0,
        default: 5.0,
        integer: true,
    },
];

/// Configuração do ritmo validada a partir das flags.
#[derive(Clone, Debug, PartialEq)]
pub struct RhythmConfig {
    /// Fonte Pulse pedida (ou o marcador de monitor padrão).
    pub audio_device_id: String,
    pub gain: f64,
    pub tilt_factor: f64,
    pub contrast_factor: f64,
    pub release_factor: f64,
    pub min_db: f64,
    pub max_db: f64,
    pub attack_frames: u32,
}

impl Default for RhythmConfig {
    fn default() -> Self {
        let mut config = Self {
            audio_device_id: MUSIC_DEFAULT_DEVICE.to_string(),
            gain: 0.0,
            tilt_factor: 0.0,
            contrast_factor: 0.0,
            release_factor: 0.0,
            min_db: 0.0,
            max_db: 0.0,
            attack_frames: 0,
        };
        for param in MUSIC_PARAMS {
            match param.field {
                "gain" => config.gain = param.default,
                "tilt_factor" => config.tilt_factor = param.default,
                "contrast_factor" => config.contrast_factor = param.default,
                "release_factor" => config.release_factor = param.default,
                "min_db" => config.min_db = param.default,
                "max_db" => config.max_db = param.default,
                "attack_frames" => config.attack_frames = param.default as u32,
                _ => unreachable!("MUSIC_PARAMS só tem os sete campos acima"),
            }
        }
        config
    }
}

impl RhythmConfig {
    /// Objeto com os nomes do protocolo do fornecedor.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "audio_device_id": self.audio_device_id,
            "gain": self.gain,
            "tilt_factor": self.tilt_factor,
            "contrast_factor": self.contrast_factor,
            "release_factor": self.release_factor,
            "min_db": self.min_db,
            "max_db": self.max_db,
            "attack_frames": self.attack_frames,
        })
    }

    /// Linha curta para o relatório de texto.
    pub fn describe(&self) -> String {
        rust_i18n::t!(
            "cli.stream.gain_tilt_contrast_release_min_db",
            a0 = self.gain,
            a1 = self.tilt_factor,
            a2 = self.contrast_factor,
            a3 = self.release_factor,
            a4 = self.min_db,
            a5 = self.max_db,
            a6 = self.attack_frames
        )
        .to_string()
    }
}

/// Recusa tipada da configuração de ritmo e da escolha de dispositivo.
#[derive(Clone, Debug, PartialEq)]
pub enum MusicConfigError {
    /// O número está fora da faixa do fornecedor.
    OutOfRange {
        param: &'static str,
        value: f64,
        min: f64,
        max: f64,
    },
    /// A flag não recebeu um número.
    NotNumeric { param: &'static str, value: String },
    /// `attack_frames` recebeu um valor fracionário.
    NotInteger { param: &'static str, value: String },
    /// O nome não está entre as fontes que o servidor de som listou.
    UnknownDevice {
        requested: String,
        available: Vec<String>,
    },
    /// Não há como listar as fontes (binário ausente, servidor fora do ar).
    DeviceList(String),
}

impl fmt::Display for MusicConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MusicConfigError::OutOfRange {
                param,
                value,
                min,
                max,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.stream.outside_the_vendor_range_nothing_was",
                    a0 = param,
                    a1 = value,
                    a2 = min,
                    a3 = max
                )
            ),
            MusicConfigError::NotNumeric { param, value } => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.invalid_expected_a_number",
                        a0 = param,
                        a1 = value
                    )
                )
            }
            MusicConfigError::NotInteger { param, value } => {
                write!(
                    f,
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.invalid_expected_an_integer",
                        a0 = param,
                        a1 = value
                    )
                )
            }
            MusicConfigError::UnknownDevice {
                requested,
                available,
            } => {
                let list = if available.is_empty() {
                    rust_i18n::t!("cli.stream.no_listed_source").to_string()
                } else {
                    available.join(", ")
                };
                write!(
                    f,
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.audio_device_is_not_in_the",
                        a0 = requested,
                        a1 = list
                    )
                )
            }
            MusicConfigError::DeviceList(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for MusicConfigError {}

/// Aplica as flags de ritmo sobre os padrões do fornecedor.
pub fn rhythm_config_from_args(args: &[String]) -> Result<RhythmConfig, MusicConfigError> {
    let mut config = RhythmConfig::default();
    for param in MUSIC_PARAMS {
        if !has(args, param.flag) {
            continue;
        }
        let Some(text) = flag_value(args, param.flag) else {
            return Err(MusicConfigError::NotNumeric {
                param: param.flag,
                value: "<faltando>".to_string(),
            });
        };
        let number: f64 = text.parse().map_err(|_| MusicConfigError::NotNumeric {
            param: param.flag,
            value: text.clone(),
        })?;
        if !number.is_finite() {
            return Err(MusicConfigError::NotNumeric {
                param: param.flag,
                value: text,
            });
        }
        if param.integer && number.fract() != 0.0 {
            return Err(MusicConfigError::NotInteger {
                param: param.flag,
                value: text,
            });
        }
        if number < param.min || number > param.max {
            return Err(MusicConfigError::OutOfRange {
                param: param.flag,
                value: number,
                min: param.min,
                max: param.max,
            });
        }
        match param.field {
            "gain" => config.gain = number,
            "tilt_factor" => config.tilt_factor = number,
            "contrast_factor" => config.contrast_factor = number,
            "release_factor" => config.release_factor = number,
            "min_db" => config.min_db = number,
            "max_db" => config.max_db = number,
            "attack_frames" => config.attack_frames = number as u32,
            _ => unreachable!("MUSIC_PARAMS só tem os sete campos acima"),
        }
    }
    Ok(config)
}

/// Campos que ficaram no padrão do fornecedor (para o relatório).
pub fn rhythm_defaults(args: &[String]) -> Vec<&'static str> {
    MUSIC_PARAMS
        .iter()
        .filter(|param| flag_value(args, param.flag).is_none())
        .map(|param| param.field)
        .collect()
}

/// Uma fonte de captura exposta pelo servidor de som.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioSource {
    pub index: u32,
    pub name: String,
    pub driver: String,
    pub state: String,
}

impl AudioSource {
    /// Monitores de sink são os que carregam o que a máquina toca; microfones
    /// também são fontes válidas para o `Configure`, então não são escondidos.
    pub fn is_monitor(&self) -> bool {
        self.name.ends_with(".monitor")
    }
}

/// Lê a saída de `pactl list short sources` (colunas separadas por TAB).
pub fn parse_pactl_sources(stdout: &str) -> Vec<AudioSource> {
    stdout
        .lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 2 {
                return None;
            }
            let index = cols[0].trim().parse::<u32>().ok()?;
            Some(AudioSource {
                index,
                name: cols[1].trim().to_string(),
                driver: cols
                    .get(2)
                    .map(|value| value.trim().to_string())
                    .unwrap_or_default(),
                state: cols
                    .get(4)
                    .map(|value| value.trim().to_string())
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// Enumera as fontes pelo que a stack já tem: o `pactl` que acompanha
/// PulseAudio/PipeWire. `epomaker-music/src/capture.rs:38` já documenta
/// `pactl list short sources` como a forma de listar; não entra dependência
/// nova (nada de libpulse de introspecção no CLI).
pub fn list_audio_sources() -> Result<Vec<AudioSource>, MusicConfigError> {
    match Command::new("pactl")
        .args(["list", "short", "sources"])
        .output()
    {
        Ok(output) if output.status.success() => Ok(parse_pactl_sources(&String::from_utf8_lossy(
            &output.stdout,
        ))),
        Ok(output) => Err(MusicConfigError::DeviceList(
            rust_i18n::t!(
                "cli.stream.pactl_list_short_sources_failed",
                a0 = output.status,
                a1 = String::from_utf8_lossy(&output.stderr).trim()
            )
            .to_string(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(MusicConfigError::DeviceList(
                rust_i18n::t!("cli.stream.audio_enumeration_absent_pactl_is_not")
                    .into_owned()
                    .to_string(),
            ))
        }
        Err(error) => Err(MusicConfigError::DeviceList(
            rust_i18n::t!("cli.stream.cannot_run_pactl", a0 = error).to_string(),
        )),
    }
}

/// Resolve `--device`: o marcador de monitor padrão é sempre aceito; um nome
/// explícito tem de estar na lista que o servidor de som devolveu.
pub fn resolve_music_device(
    requested: &str,
    probe: Result<Vec<AudioSource>, MusicConfigError>,
) -> Result<String, MusicConfigError> {
    if requested == MUSIC_DEFAULT_DEVICE {
        return Ok(requested.to_string());
    }
    match probe {
        Ok(sources) => {
            if sources.iter().any(|source| source.name == requested) {
                Ok(requested.to_string())
            } else {
                Err(MusicConfigError::UnknownDevice {
                    requested: requested.to_string(),
                    available: sources.iter().map(|source| source.name.clone()).collect(),
                })
            }
        }
        Err(error) => Err(MusicConfigError::DeviceList(
            rust_i18n::t!("cli.stream.cannot_validate", a0 = requested, a1 = error).to_string(),
        )),
    }
}

pub fn screen_sync_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.screen_sync")
}

pub fn oled_help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.oled_panel")
}

/// Falhas dos três comandos de streaming.
#[derive(Debug)]
pub enum StreamError {
    /// A captura falhou ou acabou antes do primeiro frame.
    Capture(String),
    /// A escrita no HID falhou.
    Send(String),
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StreamError::Capture(message) => {
                write!(f, "{}", rust_i18n::t!("cli.stream.capture", a0 = message))
            }
            StreamError::Send(message) => {
                write!(f, "{}", rust_i18n::t!("cli.perkey.write", a0 = message))
            }
        }
    }
}

impl std::error::Error for StreamError {}

/// Para onde os frames vão. O caminho real é [`HidSink`]; os testes usam um
/// contador e o plano simplesmente não tem sink.
pub trait FrameSink {
    /// Descrição do destino, para o relatório.
    fn describe(&self) -> String;
    /// Envia exatamente um frame de 64 bytes.
    fn send_frame(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), StreamError>;
    /// Frames entregues ao dispositivo até agora.
    fn sent(&self) -> u64;
}

/// Destino HID real: relatório de feature de 64 bytes, report id 0.
pub struct HidSink {
    transport: epomaker_hid::Transport,
    usb: String,
    sent: u64,
}

impl HidSink {
    /// Abre a coleção de vendor (`0xFFFF/2`) do par USB.
    pub fn open(vid: u16, pid: u16) -> Result<Self, StreamError> {
        let transport = epomaker_hid::Transport::open(vid, pid).map_err(|error| {
            StreamError::Send(
                rust_i18n::t!(
                    "cli.stream.cannot_open_hid_vendor_collection_0xffff",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid),
                    a2 = error
                )
                .to_string(),
            )
        })?;
        Ok(Self {
            transport,
            usb: format!("{vid:04x}:{pid:04x}"),
            sent: 0,
        })
    }
}

impl FrameSink for HidSink {
    fn describe(&self) -> String {
        rust_i18n::t!(
            "cli.stream.hid_64_byte_feature_report_report",
            a0 = self.usb
        )
        .to_string()
    }

    fn send_frame(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), StreamError> {
        self.transport.send(frame).map_err(|error| {
            StreamError::Send(
                rust_i18n::t!("cli.stream.hid", a0 = self.usb, a1 = error).to_string(),
            )
        })?;
        self.sent += 1;
        Ok(())
    }

    fn sent(&self) -> u64 {
        self.sent
    }
}

/// De onde os frames vêm. `None` é o fim normal do fluxo; `Err` é falha de
/// captura e aborta o laço antes de qualquer escrita.
pub trait FrameSource {
    fn next_frame(&mut self) -> Result<Option<[u8; FRAME_LEN]>, StreamError>;
    /// Backend/descrição da fonte, para o relatório.
    fn backend(&self) -> String;
}

/// Teto e prazo do laço de envio.
#[derive(Clone, Debug, Default)]
pub struct StreamConfig {
    /// Frames por segundo, como teto. `None` = o ritmo da captura.
    pub fps: Option<f64>,
    /// Prazo total. `None` = até Ctrl-C.
    pub duration: Option<Duration>,
    /// Para depois de N frames (o plano usa 1; `--once` também).
    pub max_frames: Option<u64>,
}

/// O que o laço realmente fez.
#[derive(Clone, Debug)]
pub struct StreamReport {
    pub frames: u64,
    pub elapsed: Duration,
    pub effective_fps: f64,
    pub first_frame: Option<[u8; FRAME_LEN]>,
    pub backend: String,
}

/// Envia frames da fonte para o sink, respeitando `fps` como intervalo mínimo
/// entre envios e parando no prazo ou em `max_frames`.
pub fn pump(
    sink: &mut dyn FrameSink,
    source: &mut dyn FrameSource,
    config: &StreamConfig,
) -> Result<StreamReport, StreamError> {
    let interval = config
        .fps
        .and_then(|fps| (fps.is_finite() && fps > 0.0).then(|| Duration::from_secs_f64(1.0 / fps)));
    let started = Instant::now();
    let deadline = config.duration.map(|limit| started + limit);
    let mut frames = 0u64;
    let mut first_frame = None;
    let mut first_send: Option<Instant> = None;
    let mut last_send: Option<Instant> = None;

    loop {
        if let Some(max) = config.max_frames {
            if frames >= max {
                break;
            }
        }
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            break;
        }
        let Some(frame) = source.next_frame()? else {
            break;
        };

        if let (Some(interval), Some(last)) = (interval, last_send) {
            let due = last + interval;
            let now = Instant::now();
            if due > now {
                let wait = due - now;
                if deadline.is_some_and(|limit| now + wait >= limit) {
                    break;
                }
                std::thread::sleep(wait);
            }
        }
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            break;
        }

        sink.send_frame(&frame)?;
        frames += 1;
        first_frame.get_or_insert(frame);
        let now = Instant::now();
        first_send.get_or_insert(now);
        last_send = Some(now);
    }

    let elapsed = started.elapsed();
    // Taxa do fluxo: frames por segundo entre a primeira e a última escrita.
    // Medir desde o início do laço inflaria a média com o primeiro frame em
    // t=0 (um laço de 0,6 s a 25 fps daria "26,7 fps" mesmo sem furar o teto).
    let effective_fps = match (frames, first_send, last_send) {
        (frames, Some(first), Some(last)) if frames >= 2 => {
            let span = last.duration_since(first).as_secs_f64();
            if span > 0.0 {
                (frames - 1) as f64 / span
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    Ok(StreamReport {
        frames,
        elapsed,
        effective_fps,
        first_frame,
        backend: source.backend(),
    })
}

/// Caminho do plano: puxa **um** frame e devolve, sem sink e sem abrir HID.
pub fn plan_frame(source: &mut dyn FrameSource) -> Result<[u8; FRAME_LEN], StreamError> {
    source.next_frame()?.ok_or_else(|| {
        StreamError::Capture(
            rust_i18n::t!("cli.stream.the_capture_ended_before_the_first").to_string(),
        )
    })
}

// ---------------------------------------------------------------------------
// Fontes
// ---------------------------------------------------------------------------

enum MusicEvent {
    Frame([u8; FRAME_LEN]),
    Done,
    Failed(String),
}

/// Fonte de ritmo: a thread chama `run_capture_with` e empurra os frames por um
/// canal de capacidade 1, descartando amostras velhas se o laço estiver
/// ocupado (é um stream em tempo real, não uma fila).
pub struct MusicSource {
    rx: Receiver<MusicEvent>,
    backend: Arc<Mutex<Option<String>>>,
    detected: String,
    device: String,
    _handle: Option<JoinHandle<()>>,
}

impl MusicSource {
    pub fn open(device: &str, duration: Option<Duration>) -> Result<Self, StreamError> {
        let mut config = epomaker_music::CaptureConfig::for_device(device);
        // O laço para no prazo; a captura recebe um respiro para o último hop.
        config.max_duration = duration.map(|limit| limit + Duration::from_millis(200));
        let device_name = config.device.clone();
        let detected = epomaker_music::Backend::detect().as_str().to_string();
        let backend = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&backend);
        let (tx, rx) = sync_channel::<MusicEvent>(1);
        let handle = std::thread::Builder::new()
            .name("epomaker-music-capture".to_string())
            .spawn(move || {
                let frames = tx.clone();
                let result = epomaker_music::run_capture_with(&config, move |bytes| {
                    let _ = frames.try_send(MusicEvent::Frame(*bytes));
                });
                if let Ok(stats) = &result {
                    if let Ok(mut label) = shared.lock() {
                        *label = Some(
                            rust_i18n::t!(
                                "cli.stream.hz_hop",
                                a0 = stats.backend,
                                a1 = stats.sample_rate,
                                a2 = stats.hop
                            )
                            .to_string(),
                        );
                    }
                }
                let _ = tx.send(match result {
                    Ok(_) => MusicEvent::Done,
                    Err(error) => MusicEvent::Failed(error.to_string()),
                });
            })
            .map_err(|error| {
                StreamError::Capture(
                    rust_i18n::t!("cli.stream.cannot_start_audio_capture", a0 = error).to_string(),
                )
            })?;
        Ok(Self {
            rx,
            backend,
            detected,
            device: device_name,
            _handle: Some(handle),
        })
    }
}

impl FrameSource for MusicSource {
    fn next_frame(&mut self) -> Result<Option<[u8; FRAME_LEN]>, StreamError> {
        match self.rx.recv() {
            Ok(MusicEvent::Frame(bytes)) => Ok(Some(bytes)),
            Ok(MusicEvent::Done) | Err(_) => Ok(None),
            Ok(MusicEvent::Failed(message)) => Err(StreamError::Capture(
                rust_i18n::t!("cli.stream.no_audio_on", a0 = self.device, a1 = message).to_string(),
            )),
        }
    }

    fn backend(&self) -> String {
        let label = match self.backend.lock() {
            Ok(value) => value.clone().unwrap_or_else(|| {
                rust_i18n::t!("cli.stream.detected", a0 = self.detected).to_string()
            }),
            Err(_) => rust_i18n::t!("cli.data.unknown").to_string(),
        };
        if self.device == epomaker_music::DEFAULT_MONITOR {
            rust_i18n::t!("cli.stream.default_sink_monitor", a0 = label).to_string()
        } else {
            rust_i18n::t!("cli.stream.text", a0 = self.device, a1 = label).to_string()
        }
    }
}

/// Fonte de cor de tela: uma sessão [`epomaker_screen::Grabber`] reaproveitada
/// entre grabs; o portal abre/fecha sozinho a cada captura.
pub struct ScreenSource {
    grabber: epomaker_screen::Grabber,
    monitor: epomaker_screen::Monitor,
    backend: String,
    last_color: Option<epomaker_screen::Rgb>,
}

impl ScreenSource {
    pub fn open(monitor: epomaker_screen::Monitor) -> Result<Self, StreamError> {
        let grabber = epomaker_screen::Grabber::open().map_err(|error| {
            StreamError::Capture(rust_i18n::t!("cli.stream.no_screen", a0 = error).to_string())
        })?;
        let backend = grabber.backend().to_string();
        Ok(Self {
            grabber,
            monitor,
            backend,
            last_color: None,
        })
    }

    /// Cor média do último frame capturado.
    pub fn last_color(&self) -> Option<epomaker_screen::Rgb> {
        self.last_color
    }
}

impl FrameSource for ScreenSource {
    fn next_frame(&mut self) -> Result<Option<[u8; FRAME_LEN]>, StreamError> {
        let capture = self.grabber.grab(self.monitor).map_err(|error| {
            StreamError::Capture(rust_i18n::t!("cli.stream.no_screen", a0 = error).to_string())
        })?;
        let rgb = capture.average_color();
        self.backend = capture.backend().to_string();
        self.last_color = Some(rgb);

        let frame = epomaker_screen::Frame::from_color(rgb);
        let bytes = frame.as_bytes();
        if bytes.len() != FRAME_LEN {
            return Err(StreamError::Capture(
                rust_i18n::t!(
                    "cli.stream.screen_frame_with_bytes_expected",
                    a0 = bytes.len(),
                    a1 = FRAME_LEN
                )
                .to_string(),
            ));
        }
        let mut out = [0u8; FRAME_LEN];
        out.copy_from_slice(bytes);
        Ok(Some(out))
    }

    fn backend(&self) -> String {
        self.backend.clone()
    }
}

/// Fonte do painel: uma amostra do kernel por iteração.
pub struct SensorsSource {
    mount: PathBuf,
    window: Duration,
}

impl SensorsSource {
    pub fn open(mount: PathBuf, window: Duration) -> Self {
        Self { mount, window }
    }
}

impl FrameSource for SensorsSource {
    fn next_frame(&mut self) -> Result<Option<[u8; FRAME_LEN]>, StreamError> {
        let sample = epomaker_sensors::sample(&self.mount, self.window);
        Ok(Some(sensor_frame(&sample)?))
    }

    fn backend(&self) -> String {
        rust_i18n::t!(
            "cli.stream.kernel_proc_hwmon_statvfs",
            a0 = self.mount.display()
        )
        .to_string()
    }
}

/// Monta o frame `0x22`, recusando um painel em que nenhuma fonte respondeu —
/// zeros silenciosos escondem um sensor quebrado.
pub fn sensor_frame(sample: &epomaker_sensors::Sample) -> Result<[u8; FRAME_LEN], StreamError> {
    let no_sources = sample.disk.is_none()
        && sample.memory.is_none()
        && sample.net.is_none()
        && sample.cpu_usage_percent.is_none();
    if no_sources {
        let detail = if sample.problems.is_empty() {
            rust_i18n::t!("cli.stream.the_sources_did_not_answer").to_string()
        } else {
            sample.problems.join("; ")
        };
        return Err(StreamError::Capture(
            rust_i18n::t!("cli.stream.no_sensor_no_panel_metric_could", a0 = detail).to_string(),
        ));
    }
    Ok(sample.frame())
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

pub fn music_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{}", music_help());
        return ExitCode::SUCCESS;
    }
    if has(args, "--list-devices") {
        let json = has(args, "--json");
        return match list_audio_sources() {
            Ok(sources) => {
                if json {
                    print_json(&serde_json::json!({
                        "command": "music",
                        "list_devices": true,
                        "count": sources.len(),
                        "devices": sources.iter().map(|source| serde_json::json!({
                            "index": source.index,
                            "name": source.name,
                            "driver": source.driver,
                            "state": source.state,
                            "monitor": source.is_monitor(),
                        })).collect::<Vec<_>>(),
                    }));
                } else {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.stream.audio_sources", a0 = sources.len())
                    );
                    for source in &sources {
                        println!(
                            "{:>4}  {}{}  [{}]",
                            source.index,
                            source.name,
                            if source.is_monitor() {
                                rust_i18n::t!("cli.stream.monitor_2").into_owned()
                            } else {
                                String::new()
                            },
                            source.state
                        );
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{}", rust_i18n::t!("cli.stream.music", a0 = error));
                ExitCode::FAILURE
            }
        };
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_music_vid_pid_family")
        );
        return ExitCode::from(2);
    };
    let fps = match parse_fps(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let duration = match parse_duration(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let family = match family_label(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let mut rhythm = match rhythm_config_from_args(args) {
        Ok(config) => config,
        Err(error) => return usage_fail(&error.to_string()),
    };
    let defaults = rhythm_defaults(args);
    let device = if has(args, "--device") {
        match flag_value(args, "--device") {
            Some(requested) => match resolve_music_device(&requested, list_audio_sources()) {
                Ok(device) => device,
                Err(error) => return usage_fail(&error.to_string()),
            },
            None => return usage_fail(&rust_i18n::t!("cli.stream.device_with_no_value_use_a")),
        }
    } else {
        MUSIC_DEFAULT_DEVICE.to_string()
    };
    rhythm.audio_device_id = device.clone();
    let plan = is_plan(args);
    let json = has(args, "--json");

    if plan {
        let mut source = match MusicSource::open(&device, None) {
            Ok(source) => source,
            Err(error) => return capture_fail("music", error),
        };
        let frame = match plan_frame(&mut source) {
            Ok(frame) => frame,
            Err(error) => return capture_fail("music", error),
        };
        let backend = source.backend();
        if json {
            print_json(&serde_json::json!({
                "command": "music",
                "usb": format!("{vid:04x}:{pid:04x}"),
                "verified": false,
                "label": unverified().into_owned(),
                "plan": true,
                "family": family,
                "device": device,
                "backend": backend,
                "fps": fps,
                "duration_s": duration.map(|value| value.as_secs_f64()),
                "rhythm": rhythm.to_json(),
                "rhythm_defaults": defaults,
                "rhythm_applied_to_frame": false,
                "frame": hex(&frame),
            }));
        } else {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.music_2",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid),
                    a2 = unverified()
                )
            );
            println!("{}", rust_i18n::t!("cli.stream.family", a0 = family));
            println!("{}", rust_i18n::t!("cli.stream.sink", a0 = backend));
            println!(
                "{}",
                rust_i18n::t!("cli.stream.rhythm", a0 = rhythm.describe())
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.target_fps",
                    a0 = fps_label(fps, MUSIC_NOMINAL_FPS)
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.duration", a0 = duration_label(duration))
            );
            println!("{}", rust_i18n::t!("cli.stream.frame", a0 = hex(&frame)));
            println!(
                "{}",
                rust_i18n::t!("cli.stream.levels", a0 = levels_line(&frame))
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.target_hid_64_b_feature_report",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid)
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.plan_one_frame_per_iteration_nothing")
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.note_parameters_validated_in_the_vendor")
            );
        }
        return ExitCode::SUCCESS;
    }

    let mut sink = match HidSink::open(vid, pid) {
        Ok(sink) => sink,
        Err(error) => return send_fail("music", error),
    };
    let mut source = match MusicSource::open(&device, duration) {
        Ok(source) => source,
        Err(error) => return capture_fail("music", error),
    };
    if !json {
        println!(
            "{}",
            rust_i18n::t!("cli.stream.target", a0 = sink.describe())
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.rhythm", a0 = rhythm.describe())
        );
    }
    let config = StreamConfig {
        fps,
        duration,
        max_frames: None,
    };
    match pump(&mut sink, &mut source, &config) {
        Ok(report) => {
            if json {
                print_json(&serde_json::json!({
                    "command": "music",
                    "usb": format!("{vid:04x}:{pid:04x}"),
                    "verified": false,
                    "label": unverified().into_owned(),
                    "plan": false,
                    "family": family,
                    "device": device,
                    "backend": report.backend,
                    "frames": report.frames,
                    "elapsed_s": report.elapsed.as_secs_f64(),
                    "effective_fps": (report.frames >= 2).then_some(report.effective_fps),
                    "first_frame": report.first_frame.map(|frame| hex(&frame)),
                    "rhythm": rhythm.to_json(),
                    "rhythm_defaults": defaults,
                    "rhythm_applied_to_frame": false,
                }));
            } else {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.music_2",
                        a0 = format!("{:04x}", vid),
                        a1 = format!("{:04x}", pid),
                        a2 = unverified()
                    )
                );
                println!("{}", rust_i18n::t!("cli.stream.sink", a0 = report.backend));
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.target_fps",
                        a0 = fps_label(fps, MUSIC_NOMINAL_FPS)
                    )
                );
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.first_frame",
                        a0 = hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
                    )
                );
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.sent_sink_confirmed",
                        a0 = rate_text(&report),
                        a1 = sink.sent()
                    )
                );
                println!(
                    "{}",
                    rust_i18n::t!("cli.stream.warning_write_52_59_0d_is", a0 = unverified())
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => stream_fail("music", error),
    }
}

pub fn screen_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{}", screen_sync_help());
        return ExitCode::SUCCESS;
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_screen_sync_vid_pid")
        );
        return ExitCode::from(2);
    };
    let fps = match parse_fps(args) {
        Ok(Some(value)) => Some(value),
        Ok(None) => Some(10.0),
        Err(message) => return usage_fail(&message),
    };
    let duration = match parse_duration(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let monitor = match parse_usize(args, "--monitor", 0) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let plan = is_plan(args);
    let monitor = epomaker_screen::Monitor::index(monitor);

    if plan {
        let mut source = match ScreenSource::open(monitor) {
            Ok(source) => source,
            Err(error) => return capture_fail("screen-sync", error),
        };
        let frame = match plan_frame(&mut source) {
            Ok(frame) => frame,
            Err(error) => return capture_fail("screen-sync", error),
        };
        let color = source
            .last_color()
            .map(|rgb| rgb.to_hex())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{}",
            rust_i18n::t!(
                "cli.stream.screen_sync",
                a0 = format!("{:04x}", vid),
                a1 = format!("{:04x}", pid),
                a2 = unverified()
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.monitor", a0 = monitor.index)
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.backend", a0 = source.backend())
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.target_fps", a0 = fps_label(fps, 0.0))
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.duration", a0 = duration_label(duration))
        );
        println!("{}", rust_i18n::t!("cli.stream.average_colour", a0 = color));
        println!("{}", rust_i18n::t!("cli.stream.frame", a0 = hex(&frame)));
        println!(
            "{}",
            rust_i18n::t!(
                "cli.stream.target_hid_64_b_feature_report",
                a0 = format!("{:04x}", vid),
                a1 = format!("{:04x}", pid)
            )
        );
        println!(
            "{}",
            rust_i18n::t!("cli.stream.plan_one_frame_per_capture_nothing")
        );
        return ExitCode::SUCCESS;
    }

    let mut sink = match HidSink::open(vid, pid) {
        Ok(sink) => sink,
        Err(error) => return send_fail("screen-sync", error),
    };
    let mut source = match ScreenSource::open(monitor) {
        Ok(source) => source,
        Err(error) => return capture_fail("screen-sync", error),
    };
    println!(
        "{}",
        rust_i18n::t!("cli.stream.target", a0 = sink.describe())
    );
    let config = StreamConfig {
        fps,
        duration,
        max_frames: None,
    };
    match pump(&mut sink, &mut source, &config) {
        Ok(report) => {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.screen_sync",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid),
                    a2 = unverified()
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.backend", a0 = report.backend)
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.monitor", a0 = monitor.index)
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.target_fps", a0 = fps_label(fps, 0.0))
            );
            if let Some(color) = source.last_color() {
                println!(
                    "{}",
                    rust_i18n::t!("cli.stream.last_colour", a0 = color.to_hex())
                );
            }
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.first_frame",
                    a0 = hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
                )
            );
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.sent_sink_confirmed",
                    a0 = rate_text(&report),
                    a1 = sink.sent()
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.warning_write_14_01_is_the", a0 = unverified())
            );
            ExitCode::SUCCESS
        }
        Err(error) => stream_fail("screen-sync", error),
    }
}

pub fn oled_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{}", oled_help());
        return ExitCode::SUCCESS;
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "{}",
            rust_i18n::t!("cli.usage.usage_epomaker_oled_panel_vid_pid")
        );
        return ExitCode::from(2);
    };
    let once = has(args, "--once");
    let interval = match parse_interval(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    if once && interval.is_some() {
        return usage_fail(&rust_i18n::t!(
            "cli.stream.once_and_interval_contradict_each_other"
        ));
    }
    let family = match family_label(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    let mount = flag_value(args, "--mount").unwrap_or_else(|| "/".to_string());
    let plan = is_plan(args);
    let json = has(args, "--json");
    // Sem --once nem --interval, mede uma vez: nada fica residente.
    let max_frames = if once || interval.is_none() {
        Some(1)
    } else {
        None
    };
    let fps = interval.and_then(|seconds| (seconds > 0.0).then(|| 1.0 / seconds));
    let window = interval
        .map(|seconds| Duration::from_secs_f64(seconds).min(Duration::from_millis(250)))
        .unwrap_or_else(|| Duration::from_millis(250));

    if plan {
        let mut source = SensorsSource::open(PathBuf::from(&mount), window);
        let frame = match plan_frame(&mut source) {
            Ok(frame) => frame,
            Err(error) => return capture_fail("oled-panel", error),
        };
        let panel = match epomaker_sensors::Panel::decode(&frame) {
            Ok(panel) => panel,
            Err(error) => {
                return capture_fail(
                    "oled-panel",
                    StreamError::Capture(
                        rust_i18n::t!("cli.stream.invalid_0x22_frame", a0 = error).to_string(),
                    ),
                )
            }
        };
        if json {
            print_json(&serde_json::json!({
                "command": "oled-panel",
                "usb": format!("{vid:04x}:{pid:04x}"),
                "verified": false,
                "label": unverified().into_owned(),
                "plan": true,
                "family": family,
                "mount": mount,
                "panel": panel,
                "frame": hex(&frame),
            }));
        } else {
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.oled_panel",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid),
                    a2 = unverified()
                )
            );
            println!("{}", rust_i18n::t!("cli.stream.family", a0 = family));
            println!("{}", rust_i18n::t!("cli.stream.mount", a0 = mount));
            print_panel(&panel);
            println!("{}", rust_i18n::t!("cli.stream.frame", a0 = hex(&frame)));
            println!(
                "{}",
                rust_i18n::t!(
                    "cli.stream.target_hid_64_b_feature_report",
                    a0 = format!("{:04x}", vid),
                    a1 = format!("{:04x}", pid)
                )
            );
            println!(
                "{}",
                rust_i18n::t!("cli.stream.plan_one_0x22_frame_per_measurement")
            );
        }
        return ExitCode::SUCCESS;
    }

    let mut sink = match HidSink::open(vid, pid) {
        Ok(sink) => sink,
        Err(error) => return send_fail("oled-panel", error),
    };
    let mut source = SensorsSource::open(PathBuf::from(&mount), window);
    if !json {
        println!(
            "{}",
            rust_i18n::t!("cli.stream.target", a0 = sink.describe())
        );
    }
    let config = StreamConfig {
        fps,
        duration: None,
        max_frames,
    };
    match pump(&mut sink, &mut source, &config) {
        Ok(report) => {
            if json {
                print_json(&serde_json::json!({
                    "command": "oled-panel",
                    "usb": format!("{vid:04x}:{pid:04x}"),
                    "verified": false,
                    "label": unverified().into_owned(),
                    "plan": false,
                    "family": family,
                    "mount": mount,
                    "frames": report.frames,
                    "elapsed_s": report.elapsed.as_secs_f64(),
                    "effective_fps": (report.frames >= 2).then_some(report.effective_fps),
                    "first_frame": report.first_frame.map(|frame| hex(&frame)),
                }));
            } else {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.oled_panel",
                        a0 = format!("{:04x}", vid),
                        a1 = format!("{:04x}", pid),
                        a2 = unverified()
                    )
                );
                println!("{}", rust_i18n::t!("cli.stream.family", a0 = family));
                println!("{}", rust_i18n::t!("cli.stream.mount", a0 = mount));
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.first_frame",
                        a0 = hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
                    )
                );
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.sent_sink_confirmed",
                        a0 = rate_text(&report),
                        a1 = sink.sent()
                    )
                );
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.stream.warning_write_the_0x22_frame_was",
                        a0 = unverified()
                    )
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => stream_fail("oled-panel", error),
    }
}

// ---------------------------------------------------------------------------
// Saída e parsing
// ---------------------------------------------------------------------------

fn print_panel(panel: &epomaker_sensors::Panel) {
    println!(
        "{}",
        rust_i18n::t!(
            "cli.stream.disk_gib_free_of_gib",
            a0 = panel.disk_available_gb,
            a1 = panel.disk_total_gb
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.stream.ram_gib_used_of_gib",
            a0 = panel.mem_used_gb,
            a1 = panel.mem_total_gb
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.stream.cpu_at_c",
            a0 = panel.cpu_usage_percent,
            a1 = panel.cpu_temperature_c
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.stream.network_gib_sent_gib_received_since",
            a0 = panel.net_up_gb,
            a1 = panel.net_down_gb
        )
    );
}

fn levels_line(frame: &[u8; FRAME_LEN]) -> String {
    let music = epomaker_music::Frame::from_bytes(*frame);
    music
        .levels()
        .iter()
        .map(|level| level.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn fps_label(fps: Option<f64>, nominal: f64) -> String {
    match (fps, nominal) {
        (Some(fps), 0.0) => rust_i18n::t!("cli.stream.fps", a0 = format!("{:.0}", fps)).to_string(),
        (Some(fps), nominal) => rust_i18n::t!(
            "cli.stream.fps_nominal_capture_fps",
            a0 = format!("{:.0}", fps),
            a1 = format!("{:.1}", nominal)
        )
        .to_string(),
        (None, 0.0) => rust_i18n::t!("cli.stream.no_ceiling").to_string(),
        (None, nominal) => rust_i18n::t!(
            "cli.stream.no_ceiling_nominal_capture_fps",
            a0 = format!("{:.1}", nominal)
        )
        .to_string(),
    }
}

fn duration_label(duration: Option<Duration>) -> String {
    match duration {
        Some(value) => {
            rust_i18n::t!("cli.mouse.s", a0 = format!("{:.2}", value.as_secs_f64())).to_string()
        }
        None => rust_i18n::t!("cli.stream.until_ctrl_c").to_string(),
    }
}

fn rate_text(report: &StreamReport) -> String {
    if report.frames >= 2 {
        rust_i18n::t!(
            "cli.stream.frame_s_in_s_effective_rate",
            a0 = report.frames,
            a1 = format!("{:.2}", report.elapsed.as_secs_f64()),
            a2 = format!("{:.1}", report.effective_fps)
        )
        .to_string()
    } else {
        rust_i18n::t!(
            "cli.stream.frame_s_in_s_rate_not",
            a0 = report.frames,
            a1 = format!("{:.2}", report.elapsed.as_secs_f64())
        )
        .to_string()
    }
}

fn print_json(value: &serde_json::Value) {
    match serde_json::to_string(value) {
        Ok(line) => println!("{line}"),
        Err(error) => eprintln!("{}", rust_i18n::t!("cli.stream.json", a0 = error)),
    }
}

fn stream_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!(
        "{}",
        rust_i18n::t!("cli.common.text", a0 = command, a1 = error)
    );
    ExitCode::FAILURE
}

fn capture_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!(
        "{}",
        rust_i18n::t!("cli.stream.nothing_was_sent", a0 = command, a1 = error)
    );
    ExitCode::FAILURE
}

fn send_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!(
        "{}",
        rust_i18n::t!("cli.stream.nothing_was_sent", a0 = command, a1 = error)
    );
    ExitCode::FAILURE
}

fn usage_fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}

/// `--plan` vence `--yes`: o plano nunca abre o dispositivo.
fn is_plan(args: &[String]) -> bool {
    has(args, "--plan") || !has(args, "--yes")
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

/// Os dois primeiros tokens que não são flag nem valor de flag.
fn ids(args: &[String]) -> Option<(u16, u16)> {
    const WITH_VALUE: [&str; 14] = [
        "--family",
        "--duration",
        "--device",
        "--fps",
        "--monitor",
        "--mount",
        "--interval",
        "--gain",
        "--tilt",
        "--contrast",
        "--release",
        "--min-db",
        "--max-db",
        "--attack-frames",
    ];
    let mut found = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if WITH_VALUE.contains(&arg.as_str()) {
            index += 2;
            continue;
        }
        if arg.starts_with("--") {
            index += 1;
            continue;
        }
        if let Some(id) = parse_id(arg) {
            found.push(id);
        }
        index += 1;
    }
    match found.as_slice() {
        [vid, pid, ..] => Some((*vid, *pid)),
        _ => None,
    }
}

fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(text, 16).ok()
}

fn parse_fps(args: &[String]) -> Result<Option<f64>, String> {
    match flag_value(args, "--fps") {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(fps) if fps.is_finite() && fps > 0.0 => Ok(Some(fps)),
            _ => Err(
                rust_i18n::t!("cli.stream.fps_invalid_use_a_number_greater", a0 = text).to_string(),
            ),
        },
    }
}

fn parse_duration(args: &[String]) -> Result<Option<Duration>, String> {
    match flag_value(args, "--duration") {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(seconds) if seconds.is_finite() && seconds > 0.0 => {
                Ok(Some(Duration::from_secs_f64(seconds)))
            }
            _ => Err(rust_i18n::t!(
                "cli.stream.duration_invalid_use_seconds_greater_than",
                a0 = text
            )
            .to_string()),
        },
    }
}

fn parse_interval(args: &[String]) -> Result<Option<f64>, String> {
    match flag_value(args, "--interval") {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(seconds) if seconds.is_finite() && seconds > 0.0 => Ok(Some(seconds)),
            _ => Err(rust_i18n::t!(
                "cli.stream.interval_invalid_use_seconds_greater_than",
                a0 = text
            )
            .to_string()),
        },
    }
}

fn parse_usize(args: &[String], name: &str, default: usize) -> Result<usize, String> {
    match flag_value(args, name) {
        None => Ok(default),
        Some(text) => text.parse::<usize>().map_err(|_| {
            rust_i18n::t!("cli.stream.invalid_use_an_integer_0", a0 = name, a1 = text).to_string()
        }),
    }
}

fn family_label(args: &[String]) -> Result<String, String> {
    match flag_value(args, "--family") {
        None => Ok(rust_i18n::t!("cli.stream.undeclared_frames_do_not_change_with").to_string()),
        Some(text) => match epomaker_ops::BoardFamily::parse(&text) {
            Some(family) => Ok(rust_i18n::t!(
                "cli.stream.label_the_frames_do_not_change",
                a0 = family.label()
            )
            .to_string()),
            None => Err(
                rust_i18n::t!("cli.cli.family_unknown_use_yc500_gen2_via", a0 = text).to_string(),
            ),
        },
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn music_args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn source(name: &str) -> AudioSource {
        AudioSource {
            index: 42,
            name: name.to_string(),
            driver: "PipeWire".to_string(),
            state: "RUNNING".to_string(),
        }
    }

    #[test]
    fn music_defaults_are_the_vendor_defaults() {
        let config = rhythm_config_from_args(&music_args(&[])).expect("sem flags é válido");
        assert_eq!(config.audio_device_id, MUSIC_DEFAULT_DEVICE);
        assert_eq!(config.gain, 10.0);
        assert_eq!(config.tilt_factor, 0.5);
        assert_eq!(config.contrast_factor, 2.0);
        assert_eq!(config.release_factor, 0.85);
        assert_eq!(config.min_db, -60.0);
        assert_eq!(config.max_db, 0.0);
        assert_eq!(config.attack_frames, 5);
        assert_eq!(rhythm_defaults(&music_args(&[])).len(), MUSIC_PARAMS.len());
    }

    #[test]
    fn every_music_flag_accepts_its_minimum_and_maximum() {
        for param in MUSIC_PARAMS {
            for bound in [param.min, param.max] {
                let text = if param.integer {
                    format!("{}", bound as i64)
                } else {
                    format!("{bound}")
                };
                let config = rhythm_config_from_args(&music_args(&[param.flag, &text]))
                    .unwrap_or_else(|error| panic!("{} = {bound}: {error}", param.flag));
                let stored = match param.field {
                    "gain" => config.gain,
                    "tilt_factor" => config.tilt_factor,
                    "contrast_factor" => config.contrast_factor,
                    "release_factor" => config.release_factor,
                    "min_db" => config.min_db,
                    "max_db" => config.max_db,
                    "attack_frames" => config.attack_frames as f64,
                    _ => unreachable!(),
                };
                assert!(
                    (stored - bound).abs() < 1e-9,
                    "{} = {bound}, guardado {stored}",
                    param.flag
                );
            }
        }
    }

    #[test]
    fn every_music_flag_rejects_each_side_of_its_range() {
        for param in MUSIC_PARAMS {
            let delta = if param.integer { 1.0 } else { 0.5 };
            for outside in [param.min - delta, param.max + delta] {
                let text = if param.integer {
                    format!("{}", outside as i64)
                } else {
                    format!("{outside}")
                };
                let error = rhythm_config_from_args(&music_args(&[param.flag, &text]))
                    .expect_err("fora da faixa deve ser recusado");
                match error {
                    MusicConfigError::OutOfRange {
                        param: flag,
                        min,
                        max,
                        ..
                    } => {
                        assert_eq!(flag, param.flag);
                        assert_eq!(min, param.min);
                        assert_eq!(max, param.max);
                    }
                    other => panic!("{}: esperava OutOfRange, veio {other:?}", param.flag),
                }
            }
        }
    }

    #[test]
    fn attack_frames_rejects_a_fraction_and_non_numbers_are_typed() {
        let error = rhythm_config_from_args(&music_args(&["--attack-frames", "5.5"]))
            .expect_err("fracionário deve ser recusado");
        assert_eq!(
            error,
            MusicConfigError::NotInteger {
                param: "--attack-frames",
                value: "5.5".to_string()
            }
        );
        let error = rhythm_config_from_args(&music_args(&["--gain", "muito"]))
            .expect_err("texto não é número");
        assert_eq!(
            error,
            MusicConfigError::NotNumeric {
                param: "--gain",
                value: "muito".to_string()
            }
        );
    }

    #[test]
    fn a_flag_without_a_value_is_typed_not_silently_defaulted() {
        let error = rhythm_config_from_args(&music_args(&["--gain"]))
            .expect_err("flag sem valor não pode cair no padrão");
        assert_eq!(
            error,
            MusicConfigError::NotNumeric {
                param: "--gain",
                value: "<faltando>".to_string()
            }
        );
    }

    #[test]
    fn music_ids_ignore_flag_values() {
        // `12` e `-80` são hex-parseáveis; sem pular os valores das flags o
        // comando confundiria a configuração com VID/PID.
        let args = music_args(&["--gain", "12", "--min-db", "-80", "3151", "5030"]);
        assert_eq!(ids(&args), Some((0x3151, 0x5030)));
    }

    #[test]
    fn default_monitor_resolves_without_listing() {
        let resolved = resolve_music_device(MUSIC_DEFAULT_DEVICE, Ok(Vec::new()))
            .expect("@DEFAULT_MONITOR@ é sempre aceito");
        assert_eq!(resolved, MUSIC_DEFAULT_DEVICE);
    }

    #[test]
    fn known_source_resolves_and_unknown_source_is_refused_with_the_list() {
        let sources = vec![
            source("alsa_output.pci-0000_09_00.4.analog-stereo.monitor"),
            source("alsa_input.usb-webcam.analog-stereo"),
        ];
        assert!(resolve_music_device(&sources[0].name, Ok(sources.clone())).is_ok());
        let error = resolve_music_device("alsa_output.nao-existe.monitor", Ok(sources))
            .expect_err("nome fora da lista");
        match error {
            MusicConfigError::UnknownDevice {
                requested,
                available,
            } => {
                assert_eq!(requested, "alsa_output.nao-existe.monitor");
                assert_eq!(available.len(), 2);
                assert!(available[0].ends_with(".monitor"));
            }
            other => panic!("esperava UnknownDevice, veio {other:?}"),
        }
    }

    #[test]
    fn explicit_device_is_refused_when_listing_is_unavailable() {
        let error = resolve_music_device(
            "alsa_output.x.monitor",
            Err(MusicConfigError::DeviceList(
                "pactl não está no PATH".to_string(),
            )),
        )
        .expect_err("sem listagem não há como validar");
        match error {
            MusicConfigError::DeviceList(reason) => {
                assert!(reason.contains("pactl não está no PATH"), "{reason}");
                assert!(reason.contains("alsa_output.x.monitor"), "{reason}");
            }
            other => panic!("esperava DeviceList, veio {other:?}"),
        }
    }

    #[test]
    fn pactl_source_listing_is_parsed() {
        let stdout = "51\talsa_output.pci-0000_09_00.4.analog-stereo.monitor\tPipeWire\ts32le 2ch 48000Hz\tSUSPENDED\n\
                      50\talsa_input.usb-webcam.analog-stereo\tPipeWire\ts16le 2ch 48000Hz\tRUNNING\n\
                      \n";
        let sources = parse_pactl_sources(stdout);
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].index, 51);
        assert!(sources[0].is_monitor());
        assert_eq!(sources[0].state, "SUSPENDED");
        assert!(!sources[1].is_monitor());
    }

    struct CountingSink {
        frames: Vec<[u8; FRAME_LEN]>,
        at: Vec<Instant>,
        sent: u64,
        fail_after: Option<u64>,
    }

    impl CountingSink {
        fn new() -> Self {
            Self {
                frames: Vec::new(),
                at: Vec::new(),
                sent: 0,
                fail_after: None,
            }
        }
    }

    impl FrameSink for CountingSink {
        fn describe(&self) -> String {
            "placa falsa (contador)".to_string()
        }

        fn send_frame(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), StreamError> {
            if let Some(limit) = self.fail_after {
                if self.sent >= limit {
                    return Err(StreamError::Send("falha injetada".to_string()));
                }
            }
            self.frames.push(*frame);
            self.at.push(Instant::now());
            self.sent += 1;
            Ok(())
        }

        fn sent(&self) -> u64 {
            self.sent
        }
    }

    /// Fonte sintética: entrega os itens na ordem e termina.
    struct ScriptedSource {
        items: Vec<Result<[u8; FRAME_LEN], StreamError>>,
        index: usize,
    }

    impl ScriptedSource {
        fn frames(frames: Vec<[u8; FRAME_LEN]>) -> Self {
            Self {
                items: frames.into_iter().map(Ok).collect(),
                index: 0,
            }
        }

        fn then_error(frames: Vec<[u8; FRAME_LEN]>, message: &str) -> Self {
            let mut items: Vec<Result<[u8; FRAME_LEN], StreamError>> =
                frames.into_iter().map(Ok).collect();
            items.push(Err(StreamError::Capture(message.to_string())));
            Self { items, index: 0 }
        }
    }

    impl FrameSource for ScriptedSource {
        fn next_frame(&mut self) -> Result<Option<[u8; FRAME_LEN]>, StreamError> {
            match self.items.get(self.index) {
                Some(Ok(frame)) => {
                    self.index += 1;
                    Ok(Some(*frame))
                }
                Some(Err(error)) => Err(StreamError::Capture(format!("{error}"))),
                None => Ok(None),
            }
        }

        fn backend(&self) -> String {
            "fonte sintética".to_string()
        }
    }

    fn tone_frame(level: u8) -> [u8; FRAME_LEN] {
        let mut levels = [0u8; epomaker_music::LEVEL_COUNT];
        levels.fill(level.min(epomaker_music::LEVEL_MAX));
        epomaker_music::Frame::from_levels(&levels)
    }

    #[test]
    fn one_iteration_sends_exactly_one_frame() {
        let frames: Vec<[u8; FRAME_LEN]> = (0..5).map(|i| tone_frame(i as u8 % 7)).collect();
        let mut source = ScriptedSource::frames(frames.clone());
        let mut sink = CountingSink::new();
        let config = StreamConfig::default();

        let report = pump(&mut sink, &mut source, &config).expect("laço");

        assert_eq!(report.frames, 5);
        assert_eq!(sink.sent(), 5);
        assert_eq!(
            sink.frames, frames,
            "cada iteração entrega o frame da vez, sem repetir"
        );
        assert_eq!(report.first_frame, Some(frames[0]));
    }

    #[test]
    fn plan_pulls_one_frame_and_never_sends() {
        let mut source = ScriptedSource::frames(vec![tone_frame(3), tone_frame(4)]);
        let frame = plan_frame(&mut source).expect("primeiro frame");
        assert_eq!(frame, tone_frame(3));

        // O caminho do plano não constrói sink nenhum; a fonte ainda tem o
        // segundo frame e nada foi consumido além do primeiro.
        let mut sink = CountingSink::new();
        assert_eq!(sink.sent(), 0);
        assert!(sink.frames.is_empty());
        // E o laço de envio de um frame só (`--once`) para no primeiro.
        let mut one = ScriptedSource::frames(vec![tone_frame(3), tone_frame(4)]);
        let report = pump(
            &mut sink,
            &mut one,
            &StreamConfig {
                max_frames: Some(1),
                ..StreamConfig::default()
            },
        )
        .expect("laço de um frame");
        assert_eq!(report.frames, 1);
        assert_eq!(sink.sent(), 1);
    }

    #[test]
    fn fps_caps_the_effective_rate() {
        let frames: Vec<[u8; FRAME_LEN]> = (0..200).map(|_| tone_frame(2)).collect();
        let mut source = ScriptedSource::frames(frames);
        let mut sink = CountingSink::new();
        let config = StreamConfig {
            fps: Some(25.0),
            duration: Some(Duration::from_millis(600)),
            max_frames: None,
        };

        let report = pump(&mut sink, &mut source, &config).expect("laço limitado");

        assert_eq!(report.frames, sink.sent());
        assert!(
            (5..=16).contains(&report.frames),
            "25 fps por 0,6 s deveria dar ~15 frames, veio {}",
            report.frames
        );
        // O teto é o intervalo mínimo entre escritas; a média no fim inclui o
        // primeiro frame em t=0, então checa-se o espaçamento, não a média.
        for pair in sink.at.windows(2) {
            let gap = pair[1].duration_since(pair[0]);
            assert!(
                gap >= Duration::from_millis(36),
                "duas escritas a {gap:?} de distância violam o teto de 25 fps"
            );
        }
        assert!(
            report.elapsed >= Duration::from_millis(500),
            "o laço terminou cedo demais: {:?}",
            report.elapsed
        );
    }

    #[test]
    fn a_capture_error_aborts_without_sending_a_zero_frame() {
        let mut source = ScriptedSource::then_error(vec![tone_frame(5)], "sem áudio de teste");
        let mut sink = CountingSink::new();

        let error = pump(&mut sink, &mut source, &StreamConfig::default())
            .expect_err("o erro de captura tem de abortar");

        match error {
            StreamError::Capture(message) => assert!(message.contains("sem áudio")),
            other => panic!("erro inesperado: {other:?}"),
        }
        assert_eq!(sink.sent(), 1, "só o frame bom foi enviado");
        assert!(
            sink.frames.iter().all(|frame| *frame != [0u8; FRAME_LEN]),
            "nenhum frame de zeros pode substituir a captura que falhou"
        );
    }

    #[test]
    fn a_plan_with_a_failing_capture_reports_the_reason() {
        let mut source = ScriptedSource::then_error(vec![], "sem tela neste teste");
        let error = plan_frame(&mut source).expect_err("plano sem captura tem de falhar");
        assert!(format!("{error}").contains("sem tela"));
    }

    fn blank_sample() -> epomaker_sensors::Sample {
        epomaker_sensors::Sample {
            cpu_usage_percent: None,
            cpu_temperature_c: None,
            cpu_temperature_source: None,
            memory: None,
            disk: None,
            net: None,
            problems: vec!["nenhum /proc de teste".to_string()],
        }
    }

    #[test]
    fn a_panel_with_no_source_is_refused_instead_of_zeroed() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let error =
            sensor_frame(&blank_sample()).expect_err("painel sem fonte tem de ser recusado");
        let text = format!("{error}");
        assert!(text.contains("sem sensor"), "{text}");
        assert!(text.contains("zeros"), "{text}");
    }

    #[test]
    fn a_panel_with_at_least_one_source_is_packed() {
        let mut sample = blank_sample();
        sample.memory = Some(epomaker_sensors::memory::Memory {
            total_bytes: 16 * 1024 * 1024 * 1024,
            available_bytes: 6 * 1024 * 1024 * 1024,
            used_bytes: 10 * 1024 * 1024 * 1024,
        });
        let frame = sensor_frame(&sample).expect("memória basta para um painel útil");
        assert_eq!(frame[0], epomaker_sensors::CMD_SET_OLED_OPTION);
        let panel = epomaker_sensors::Panel::decode(&frame).expect("checksum");
        assert_eq!(panel.mem_total_gb, 16);
        assert_eq!(panel.mem_used_gb, 10);
    }

    /// Placa falsa de verdade: o `uhid-sim` atrás de `/dev/uhid`, aberto pelo
    /// mesmo `Transport` do caminho real. Prova que `HidSink` entrega um frame
    /// por iteração e que o plano não entrega nada.
    #[test]
    fn a_fake_board_receives_one_frame_per_iteration_and_nothing_in_plan() {
        if std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/uhid")
            .is_err()
        {
            eprintln!("pulando: /dev/uhid não pôde ser aberto");
            return;
        }

        use uhid_sim::descriptor::{report_descriptor, BUS_USB};
        use uhid_sim::handler::{Handled, Handler, REPORT_LEN};
        use uhid_sim::log::Logger;
        use uhid_sim::sysfs;
        use uhid_sim::{Server, UhidDevice};

        const VID: u16 = 0x3151;
        const PID: u16 = 0x50b1;

        struct CountBoard {
            frames: Arc<AtomicU64>,
            last: Arc<Mutex<[u8; REPORT_LEN]>>,
        }

        impl Handler for CountBoard {
            fn handle(&mut self, frame: &[u8]) -> Handled {
                let mut last = self.last.lock().expect("trava");
                let n = frame.len().min(REPORT_LEN);
                last[..n].copy_from_slice(&frame[..n]);
                self.frames.fetch_add(1, Ordering::SeqCst);
                Handled::applied(frame[0], "count", "frame de teste")
            }

            fn answer_get(&mut self, _report: u8, _kind: u8) -> [u8; REPORT_LEN + 1] {
                [0u8; REPORT_LEN + 1]
            }
        }

        let device = UhidDevice::create(
            &report_descriptor(),
            "stream test",
            VID,
            PID,
            BUS_USB,
            "uhid-kbd/stream",
        )
        .expect("criar dispositivo UHID");

        let deadline = Instant::now() + Duration::from_secs(5);
        while sysfs::uhid_hidraw(VID, PID).is_none() {
            assert!(
                Instant::now() < deadline,
                "hidraw do dispositivo UHID não apareceu"
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        let frames = Arc::new(AtomicU64::new(0));
        let last = Arc::new(Mutex::new([0u8; REPORT_LEN]));
        let board = CountBoard {
            frames: Arc::clone(&frames),
            last: Arc::clone(&last),
        };
        let log =
            std::env::temp_dir().join(format!("epomaker-stream-uhid-{}.jsonl", std::process::id()));
        let mut server = Server::spawn(
            device,
            board,
            uhid_sim::uhid::shared(Logger::file(&log).expect("log")),
        )
        .expect("firmware");

        let mut sink = {
            let mut opened = None;
            for _ in 0..50 {
                match HidSink::open(VID, PID) {
                    Ok(sink) => {
                        opened = Some(sink);
                        break;
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(40)),
                }
            }
            opened.expect("hidapi deveria enxergar o hidraw virtual")
        };

        // Plano: puxa um frame, não abre sink, a placa não vê nada.
        let mut planned = ScriptedSource::frames(vec![tone_frame(1)]);
        let first = plan_frame(&mut planned).expect("frame do plano");
        assert_eq!(first, tone_frame(1));
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            frames.load(Ordering::SeqCst),
            0,
            "o plano não pode escrever"
        );

        let sent: Vec<[u8; FRAME_LEN]> = (0..3).map(|i| tone_frame(i + 1)).collect();
        let mut source = ScriptedSource::frames(sent.clone());
        let report = pump(&mut sink, &mut source, &StreamConfig::default()).expect("pump");

        assert_eq!(report.frames, 3);
        assert_eq!(frames.load(Ordering::SeqCst), 3, "um frame por iteração");
        assert_eq!(*last.lock().expect("trava"), sent[2]);

        let _ = server.shutdown();
        let _ = std::fs::remove_file(&log);
    }
}
