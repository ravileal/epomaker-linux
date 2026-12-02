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
use std::process::ExitCode;
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Etiqueta obrigatória em tudo que estes comandos imprimem.
pub const UNVERIFIED: &str = "NÃO VERIFICADO EM HARDWARE";

/// Tamanho do relatório de feature que os três frames ocupam.
pub const FRAME_LEN: usize = 64;

/// Taxa nominal da captura de áudio: 48 kHz / hop 1024.
pub const MUSIC_NOMINAL_FPS: f64 = 48_000.0 / 1_024.0;

pub const MUSIC_HELP: &str = "\
epomaker music VID PID [--family F] [--duration S] [--device SINK] [--fps N]
                       [--plan|--yes] [--json]

Captura o monitor do sink (Pulse/PipeWire via libpulse-simple, ou parec),
analisa 2048 amostras com hop 1024 e envia um frame de ritmo de 64 bytes
(52 59 0d 00 ...) por iteração, até --duration ou Ctrl-C.

  --family F     rótulo de família no relatório (yc500|gen2|via|ruilianwei)
  --duration S   tempo total em segundos (padrão: até Ctrl-C)
  --device SINK  fonte Pulse; padrão @DEFAULT_MONITOR@ (monitor do sink atual)
  --fps N        teto de frames por segundo (padrão: sem teto, ~46.9 fps)
  --plan         mostra o primeiro frame e a configuração, sem abrir o HID
  --yes          abre o HID e escreve os frames
  --json         resumo final em uma linha JSON

Sem --yes nada é escrito: um frame é capturado, impresso em hex, e o comando
sai. NÃO VERIFICADO EM HARDWARE: o frame 52 59 0D vem do caminho do
iot_manager e nunca foi confirmado numa HE65 V2 3151:5030.
";

pub const SCREEN_HELP: &str = "\
epomaker screen-sync VID PID [--monitor N] [--fps N] [--duration S]
                             [--plan|--yes]

Captura a tela (portal ScreenCast quando a sessão é Wayland, senão X11
MIT-SHM), reduz a cor média e envia o frame de cor de tela de 64 bytes
(14 01 RR GG BB ...), uma vez por iteração, até --duration ou Ctrl-C.
Relata qual backend capturou e a taxa efetiva.

  --monitor N    índice do monitor; 0 = primário (padrão)
  --fps N        teto de frames por segundo (padrão: 10)
  --duration S   tempo total em segundos (padrão: até Ctrl-C)
  --plan         mostra a cor, o frame e o backend, sem abrir o HID
  --yes          abre o HID e escreve os frames

Sem --yes nada é escrito. NÃO VERIFICADO EM HARDWARE: a palavra 0x0114
(bytes 14 01) e o checksum vêm do caminho do iot_manager e nunca foram
confirmados numa HE65 V2 3151:5030.
";

pub const OLED_HELP: &str = "\
epomaker oled-panel VID PID [--family F] [--mount /] [--once|--interval S]
                            [--plan|--yes] [--json]

Lê CPU, RAM, disco, rede e temperatura do kernel, monta o frame 0x22 do
painel OLED de sistema e envia. --once mede uma vez e sai; --interval repete
até Ctrl-C.

  --family F     rótulo de família no relatório (yc500|gen2|via|ruilianwei)
  --mount PATH   ponto de montagem medido por statvfs (padrão: /)
  --once         uma medição e sai (padrão quando --interval não é dado)
  --interval S   segundos entre medições; repete até Ctrl-C
  --plan         mostra o painel e o frame, sem abrir o HID
  --yes          abre o HID e escreve o frame
  --json         resumo em uma linha JSON

Sem --yes nada é escrito. Falha de leitura de todas as fontes aborta com
mensagem clara em vez de enviar um painel de zeros. NÃO VERIFICADO EM
HARDWARE: o frame 0x22 nunca foi confirmado numa HE65 V2 3151:5030.
";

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
            StreamError::Capture(message) => write!(f, "captura: {message}"),
            StreamError::Send(message) => write!(f, "escrita: {message}"),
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
            StreamError::Send(format!(
                "não consigo abrir o HID {vid:04x}:{pid:04x} (coleção de vendor 0xffff/2): {error}"
            ))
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
        format!(
            "HID {}, relatório de feature de 64 bytes, report id 0",
            self.usb
        )
    }

    fn send_frame(&mut self, frame: &[u8; FRAME_LEN]) -> Result<(), StreamError> {
        self.transport
            .send(frame)
            .map_err(|error| StreamError::Send(format!("HID {}: {error}", self.usb)))?;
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
        StreamError::Capture("a captura terminou antes do primeiro frame".to_string())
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
                        *label = Some(format!(
                            "{} ({} Hz, hop {})",
                            stats.backend, stats.sample_rate, stats.hop
                        ));
                    }
                }
                let _ = tx.send(match result {
                    Ok(_) => MusicEvent::Done,
                    Err(error) => MusicEvent::Failed(error.to_string()),
                });
            })
            .map_err(|error| {
                StreamError::Capture(format!("não consigo iniciar a captura de áudio: {error}"))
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
            Ok(MusicEvent::Failed(message)) => Err(StreamError::Capture(format!(
                "sem áudio em {}: {message}",
                self.device
            ))),
        }
    }

    fn backend(&self) -> String {
        let label = match self.backend.lock() {
            Ok(value) => value
                .clone()
                .unwrap_or_else(|| format!("{} (detectado)", self.detected)),
            Err(_) => "desconhecido".to_string(),
        };
        if self.device == epomaker_music::DEFAULT_MONITOR {
            format!("monitor do sink padrão [{label}]")
        } else {
            format!("{} [{label}]", self.device)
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
        let grabber = epomaker_screen::Grabber::open()
            .map_err(|error| StreamError::Capture(format!("sem tela: {error}")))?;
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
        let capture = self
            .grabber
            .grab(self.monitor)
            .map_err(|error| StreamError::Capture(format!("sem tela: {error}")))?;
        let rgb = capture.average_color();
        self.backend = capture.backend().to_string();
        self.last_color = Some(rgb);

        let frame = epomaker_screen::Frame::from_color(rgb);
        let bytes = frame.as_bytes();
        if bytes.len() != FRAME_LEN {
            return Err(StreamError::Capture(format!(
                "frame de tela com {} bytes, esperava {FRAME_LEN}",
                bytes.len()
            )));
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
        format!("kernel: /proc, hwmon, statvfs({})", self.mount.display())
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
            "as fontes não responderam".to_string()
        } else {
            sample.problems.join("; ")
        };
        return Err(StreamError::Capture(format!(
            "sem sensor: nenhuma métrica do painel pôde ser lida ({detail}); \
             recusando enviar um frame 0x22 de zeros"
        )));
    }
    Ok(sample.frame())
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

pub fn music_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{MUSIC_HELP}");
        return ExitCode::SUCCESS;
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "usage: epomaker music VID PID [--family F] [--duration S] [--device SINK] \
             [--fps N] [--plan|--yes] [--json]"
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
    let device =
        flag_value(args, "--device").unwrap_or_else(|| epomaker_music::DEFAULT_MONITOR.to_string());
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
                "label": UNVERIFIED,
                "plan": true,
                "family": family,
                "device": device,
                "backend": backend,
                "fps": fps,
                "duration_s": duration.map(|value| value.as_secs_f64()),
                "frame": hex(&frame),
            }));
        } else {
            println!("music {vid:04x}:{pid:04x} — {UNVERIFIED}");
            println!("família   : {family}");
            println!("sink      : {backend}");
            println!("fps alvo  : {}", fps_label(fps, MUSIC_NOMINAL_FPS));
            println!("duração   : {}", duration_label(duration));
            println!("frame     : {}", hex(&frame));
            println!("níveis    : {}", levels_line(&frame));
            println!(
                "destino   : HID {vid:04x}:{pid:04x}, relatório de feature de 64 B, report id 0"
            );
            println!(
                "plano     : um frame por iteração; nada foi enviado (use --yes para escrever)"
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
        println!("destino   : {}", sink.describe());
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
                    "label": UNVERIFIED,
                    "plan": false,
                    "family": family,
                    "device": device,
                    "backend": report.backend,
                    "frames": report.frames,
                    "elapsed_s": report.elapsed.as_secs_f64(),
                    "effective_fps": (report.frames >= 2).then_some(report.effective_fps),
                    "first_frame": report.first_frame.map(|frame| hex(&frame)),
                }));
            } else {
                println!("music {vid:04x}:{pid:04x} — {UNVERIFIED}");
                println!("sink      : {}", report.backend);
                println!("fps alvo  : {}", fps_label(fps, MUSIC_NOMINAL_FPS));
                println!(
                    "primeiro frame: {}",
                    hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
                );
                println!(
                    "enviado   : {} (sink confirmou {})",
                    rate_text(&report),
                    sink.sent()
                );
                println!("aviso     : escrita {UNVERIFIED} — 52 59 0D é o frame do iot_manager, não confirmado nesta placa");
            }
            ExitCode::SUCCESS
        }
        Err(error) => stream_fail("music", error),
    }
}

pub fn screen_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{SCREEN_HELP}");
        return ExitCode::SUCCESS;
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "usage: epomaker screen-sync VID PID [--monitor N] [--fps N] [--duration S] \
             [--plan|--yes]"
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
        println!("screen-sync {vid:04x}:{pid:04x} — {UNVERIFIED}");
        println!("monitor   : {}", monitor.index);
        println!("backend   : {}", source.backend());
        println!("fps alvo  : {}", fps_label(fps, 0.0));
        println!("duração   : {}", duration_label(duration));
        println!("cor média : {color}");
        println!("frame     : {}", hex(&frame));
        println!("destino   : HID {vid:04x}:{pid:04x}, relatório de feature de 64 B, report id 0");
        println!("plano     : um frame por captura; nada foi enviado (use --yes para escrever)");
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
    println!("destino   : {}", sink.describe());
    let config = StreamConfig {
        fps,
        duration,
        max_frames: None,
    };
    match pump(&mut sink, &mut source, &config) {
        Ok(report) => {
            println!("screen-sync {vid:04x}:{pid:04x} — {UNVERIFIED}");
            println!("backend   : {}", report.backend);
            println!("monitor   : {}", monitor.index);
            println!("fps alvo  : {}", fps_label(fps, 0.0));
            if let Some(color) = source.last_color() {
                println!("última cor: {}", color.to_hex());
            }
            println!(
                "primeiro frame: {}",
                hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
            );
            println!(
                "enviado   : {} (sink confirmou {})",
                rate_text(&report),
                sink.sent()
            );
            println!("aviso     : escrita {UNVERIFIED} — 14 01 é o frame do iot_manager, não confirmado nesta placa");
            ExitCode::SUCCESS
        }
        Err(error) => stream_fail("screen-sync", error),
    }
}

pub fn oled_cmd(args: &[String]) -> ExitCode {
    if has(args, "--help") || has(args, "-h") {
        print!("{OLED_HELP}");
        return ExitCode::SUCCESS;
    }
    let Some((vid, pid)) = ids(args) else {
        eprintln!(
            "usage: epomaker oled-panel VID PID [--family F] [--mount /] [--once|--interval S] \
             [--plan|--yes] [--json]"
        );
        return ExitCode::from(2);
    };
    let once = has(args, "--once");
    let interval = match parse_interval(args) {
        Ok(value) => value,
        Err(message) => return usage_fail(&message),
    };
    if once && interval.is_some() {
        return usage_fail(
            "--once e --interval se contradizem: um mede uma vez, o outro repete; escolha um",
        );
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
                    StreamError::Capture(format!("frame 0x22 inválido: {error}")),
                )
            }
        };
        if json {
            print_json(&serde_json::json!({
                "command": "oled-panel",
                "usb": format!("{vid:04x}:{pid:04x}"),
                "verified": false,
                "label": UNVERIFIED,
                "plan": true,
                "family": family,
                "mount": mount,
                "panel": panel,
                "frame": hex(&frame),
            }));
        } else {
            println!("oled-panel {vid:04x}:{pid:04x} — {UNVERIFIED}");
            println!("família   : {family}");
            println!("montagem  : {mount}");
            print_panel(&panel);
            println!("frame     : {}", hex(&frame));
            println!(
                "destino   : HID {vid:04x}:{pid:04x}, relatório de feature de 64 B, report id 0"
            );
            println!(
                "plano     : um frame 0x22 por medição; nada foi enviado (use --yes para escrever)"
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
        println!("destino   : {}", sink.describe());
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
                    "label": UNVERIFIED,
                    "plan": false,
                    "family": family,
                    "mount": mount,
                    "frames": report.frames,
                    "elapsed_s": report.elapsed.as_secs_f64(),
                    "effective_fps": (report.frames >= 2).then_some(report.effective_fps),
                    "first_frame": report.first_frame.map(|frame| hex(&frame)),
                }));
            } else {
                println!("oled-panel {vid:04x}:{pid:04x} — {UNVERIFIED}");
                println!("família   : {family}");
                println!("montagem  : {mount}");
                println!(
                    "primeiro frame: {}",
                    hex(&report.first_frame.unwrap_or([0; FRAME_LEN]))
                );
                println!(
                    "enviado   : {} (sink confirmou {})",
                    rate_text(&report),
                    sink.sent()
                );
                println!("aviso     : escrita {UNVERIFIED} — o frame 0x22 nunca foi confirmado nesta placa");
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
        "disco     : {} GiB livres de {} GiB",
        panel.disk_available_gb, panel.disk_total_gb
    );
    println!(
        "RAM       : {} GiB usados de {} GiB",
        panel.mem_used_gb, panel.mem_total_gb
    );
    println!(
        "CPU       : {} % a {} °C",
        panel.cpu_usage_percent, panel.cpu_temperature_c
    );
    println!(
        "rede      : {} GiB enviados, {} GiB recebidos (desde o boot)",
        panel.net_up_gb, panel.net_down_gb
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
        (Some(fps), 0.0) => format!("{fps:.0} fps"),
        (Some(fps), nominal) => format!("{fps:.0} fps (captura nominal {nominal:.1} fps)"),
        (None, 0.0) => "sem teto".to_string(),
        (None, nominal) => format!("sem teto (captura nominal {nominal:.1} fps)"),
    }
}

fn duration_label(duration: Option<Duration>) -> String {
    match duration {
        Some(value) => format!("{:.2} s", value.as_secs_f64()),
        None => "até Ctrl-C".to_string(),
    }
}

fn rate_text(report: &StreamReport) -> String {
    if report.frames >= 2 {
        format!(
            "{} frame(s) em {:.2} s — taxa efetiva {:.1} fps",
            report.frames,
            report.elapsed.as_secs_f64(),
            report.effective_fps
        )
    } else {
        format!(
            "{} frame(s) em {:.2} s — taxa não medida (frame único)",
            report.frames,
            report.elapsed.as_secs_f64()
        )
    }
}

fn print_json(value: &serde_json::Value) {
    match serde_json::to_string(value) {
        Ok(line) => println!("{line}"),
        Err(error) => eprintln!("json: {error}"),
    }
}

fn stream_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!("{command}: {error}");
    ExitCode::FAILURE
}

fn capture_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!("{command}: {error}; nada foi enviado");
    ExitCode::FAILURE
}

fn send_fail(command: &str, error: StreamError) -> ExitCode {
    eprintln!("{command}: {error}; nada foi enviado");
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
    const WITH_VALUE: [&str; 7] = [
        "--family",
        "--duration",
        "--device",
        "--fps",
        "--monitor",
        "--mount",
        "--interval",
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
            _ => Err(format!(
                "--fps inválido: `{text}` (use um número maior que zero)"
            )),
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
            _ => Err(format!(
                "--duration inválido: `{text}` (use segundos, maior que zero)"
            )),
        },
    }
}

fn parse_interval(args: &[String]) -> Result<Option<f64>, String> {
    match flag_value(args, "--interval") {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(seconds) if seconds.is_finite() && seconds > 0.0 => Ok(Some(seconds)),
            _ => Err(format!(
                "--interval inválido: `{text}` (use segundos, maior que zero)"
            )),
        },
    }
}

fn parse_usize(args: &[String], name: &str, default: usize) -> Result<usize, String> {
    match flag_value(args, name) {
        None => Ok(default),
        Some(text) => text
            .parse::<usize>()
            .map_err(|_| format!("{name} inválido: `{text}` (use um inteiro ≥ 0)")),
    }
}

fn family_label(args: &[String]) -> Result<String, String> {
    match flag_value(args, "--family") {
        None => Ok("não declarada (os frames não mudam com a família)".to_string()),
        Some(text) => match epomaker_ops::BoardFamily::parse(&text) {
            Some(family) => Ok(format!("{} (rótulo; os frames não mudam)", family.label())),
            None => Err(format!(
                "--family desconhecida: `{text}`; use yc500, gen2, via ou ruilianwei"
            )),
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
