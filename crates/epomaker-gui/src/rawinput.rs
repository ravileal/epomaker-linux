//! Raw input nodes (Linux evdev), read-only.
//!
//! The two test screens answer one question the protocol pages cannot: what
//! does the board actually report while a key is pressed? The answer is not a
//! 64-byte feature report and not on the vendor collection — it is the kernel's
//! input stream (`/sys/class/input`, `/dev/input/event*`), which the desktop
//! already parses for every keystroke.
//!
//! Everything here is observation:
//!
//! * the node is opened `O_RDONLY | O_NONBLOCK`, never grabbed, never written;
//! * no frame is built, so there is no route to the board in this module;
//! * the raw event carries the keycode, the value and the kernel timestamp —
//!   the layer is **not** in the event, so the UI shows the profile that is
//!   selected in the strip and says so;
//! * with no board, no node, or no permission the state is an explicit empty
//!   state with the reason, never a fabricated event.
//!
//! The sysfs root is a parameter ([`enumerate_at`]) so the discovery and the
//! decoding are tested against a synthetic tree, with no hardware involved.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

/// `EV_KEY` from `linux/input-event-codes.h`.
pub const EV_KEY: u16 = 1;
/// `EV_REL`.
pub const EV_REL: u16 = 2;
/// One `struct input_event` on a 64-bit Linux target: `timeval` (16) + type
/// (2) + code (2) + value (4).
pub const RECORD_LEN: usize = 24;
/// Most recent events a panel keeps. Enough to see the burst of one keypress,
/// small enough to repaint every frame without copying a log.
pub const MAX_EVENTS: usize = 200;

const SYSFS_INPUT: &str = "/sys/class/input";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Keyboard,
    Mouse,
}

impl InputKind {
    pub fn label_pt(self) -> &'static str {
        match self {
            InputKind::Keyboard => "teclado",
            InputKind::Mouse => "mouse",
        }
    }
}

/// One `/dev/input/eventN` node the kernel exposes, as far as the catalogue
/// needs it: which USB pair it belongs to, what kind of device it is and the
/// path to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputNode {
    pub path: PathBuf,
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub kind: InputKind,
}

impl InputNode {
    pub fn usb(&self) -> String {
        format!("{:04x}:{:04x}", self.vendor, self.product)
    }
}

/// One event as the table shows it. `layer` is the profile the window had
/// selected when the batch was drained — the kernel event itself has no layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEvent {
    /// `true` for `EV_REL` (mouse motion/wheel), `false` for `EV_KEY`.
    pub relative: bool,
    pub code: u16,
    pub value: i32,
    /// Physical-key name (US positions) or axis name; `None` when the code is
    /// outside the table, which the UI prints as the raw code, not a guess.
    pub label: Option<&'static str>,
    /// 1-based profile shown in the strip.
    pub layer: u8,
    /// `hh:mm:ss.mmm` from the kernel timestamp (UTC).
    pub at: String,
    /// The same timestamp as epoch milliseconds, so the counters can measure a
    /// gap without parsing the display string.
    pub at_ms: i64,
    /// `true` when the row came from the simulation mode, not from evdev. The
    /// table marks it, so a synthetic row is never read as a real key.
    pub synthetic: bool,
}

impl RawEvent {
    /// `Pressionada` / `Liberada` / `Repetição` for keys; signed delta for a
    /// relative axis.
    pub fn action_pt(&self) -> String {
        if self.relative {
            format!("{:+#}", self.value)
        } else {
            match self.value {
                1 => "pressionada".to_string(),
                0 => "liberada".to_string(),
                2 => "repetição".to_string(),
                other => format!("valor {other}"),
            }
        }
    }

    pub fn name_pt(&self) -> String {
        match self.label {
            Some(label) => label.to_string(),
            None if self.relative => format!("eixo 0x{:02x}", self.code),
            None => format!("tecla 0x{:03x}", self.code),
        }
    }
}

/// Parse a sysfs hex id (`3151`, `0x3151`, trailing newline tolerated).
pub fn parse_hex_u16(text: &str) -> Option<u16> {
    let text = text.trim();
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    u16::from_str_radix(text, 16).ok()
}

/// Test one bit on the sysfs capability bitmap.
///
/// The kernel prints the bitmap most-significant word first, comma separated,
/// so the least significant 64 bits are the **last** field: `bit 30` in
/// `"2,40000000"` lives in the second word. Getting this order backwards would
/// classify every keyboard as a mouse.
pub fn capability_has(words: &str, bit: usize) -> bool {
    let parts: Vec<&str> = words.trim().split(',').filter(|part| !part.is_empty()).collect();
    let word = bit / 64;
    let index = match parts.len().checked_sub(1 + word) {
        Some(index) => index,
        None => return false,
    };
    let value = u64::from_str_radix(parts[index].trim(), 16).unwrap_or(0);
    value & (1u64 << (bit % 64)) != 0
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|text| text.trim().to_string())
}

fn id_at(device: &Path, field: &str) -> Option<u16> {
    read_trimmed(&device.join("id").join(field)).and_then(|text| parse_hex_u16(&text))
}

/// A node is a mouse when the kernel reports `REL_X`; a keyboard when it has
/// the usual key bits. A device with neither is not a test target.
pub fn classify(key_caps: &str, rel_caps: &str) -> Option<InputKind> {
    if capability_has(rel_caps, 0) {
        return Some(InputKind::Mouse);
    }
    for bit in [1usize, 28, 30, 57] {
        if capability_has(key_caps, bit) {
            return Some(InputKind::Keyboard);
        }
    }
    None
}

/// Scan `<root>/event*` and describe every node with an id and a kind.
///
/// Pure filesystem reading: no device is opened. A node whose sysfs entry is
/// half-written is skipped, not guessed.
pub fn enumerate_at(root: &Path) -> Result<Vec<InputNode>, String> {
    let entries = fs::read_dir(root).map_err(|error| {
        format!(
            "não consigo listar {}: {error} (o núcleo expõe os nós em /sys/class/input)",
            root.display()
        )
    })?;
    let mut nodes = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !file_name.starts_with("event") {
            continue;
        }
        let device = entry.path().join("device");
        let Some(vendor) = id_at(&device, "vendor") else {
            continue;
        };
        let Some(product) = id_at(&device, "product") else {
            continue;
        };
        let key_caps = read_trimmed(&device.join("capabilities").join("key")).unwrap_or_default();
        let rel_caps = read_trimmed(&device.join("capabilities").join("rel")).unwrap_or_default();
        let Some(kind) = classify(&key_caps, &rel_caps) else {
            continue;
        };
        let name = read_trimmed(&device.join("name")).unwrap_or_else(|| file_name.to_string());
        nodes.push(InputNode {
            path: PathBuf::from("/dev/input").join(file_name.as_ref()),
            name,
            vendor,
            product,
            kind,
        });
    }
    nodes.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(nodes)
}

/// The real system tree.
pub fn enumerate() -> Result<Vec<InputNode>, String> {
    enumerate_at(Path::new(SYSFS_INPUT))
}

/// Nodes of the selected board and the requested kind. Exact USB pair only: a
/// shared vendor id is not enough to call a node "the board".
pub fn matches_board(
    nodes: &[InputNode],
    vendor: u16,
    product: u16,
    kind: InputKind,
) -> Vec<InputNode> {
    nodes
        .iter()
        .filter(|node| node.kind == kind && node.vendor == vendor && node.product == product)
        .cloned()
        .collect()
}

/// Physical key names (US positions: evdev codes do not know the active
/// layout). `None` means "not in the table", and the UI shows the raw code.
pub fn key_name(code: u16) -> Option<&'static str> {
    Some(match code {
        1 => "Esc",
        2 => "1",
        3 => "2",
        4 => "3",
        5 => "4",
        6 => "5",
        7 => "6",
        8 => "7",
        9 => "8",
        10 => "9",
        11 => "0",
        12 => "-",
        13 => "=",
        14 => "Backspace",
        15 => "Tab",
        16 => "Q",
        17 => "W",
        18 => "E",
        19 => "R",
        20 => "T",
        21 => "Y",
        22 => "U",
        23 => "I",
        24 => "O",
        25 => "P",
        26 => "[",
        27 => "]",
        28 => "Enter",
        29 => "Ctrl esquerdo",
        30 => "A",
        31 => "S",
        32 => "D",
        33 => "F",
        34 => "G",
        35 => "H",
        36 => "J",
        37 => "K",
        38 => "L",
        39 => ";",
        40 => "'",
        41 => "`",
        42 => "Shift esquerdo",
        43 => "\\",
        44 => "Z",
        45 => "X",
        46 => "C",
        47 => "V",
        48 => "B",
        49 => "N",
        50 => "M",
        51 => ",",
        52 => ".",
        53 => "/",
        54 => "Shift direito",
        55 => "Num *",
        56 => "Alt esquerdo",
        57 => "Espaço",
        58 => "Caps Lock",
        59 => "F1",
        60 => "F2",
        61 => "F3",
        62 => "F4",
        63 => "F5",
        64 => "F6",
        65 => "F7",
        66 => "F8",
        67 => "F9",
        68 => "F10",
        69 => "Num Lock",
        70 => "Scroll Lock",
        71 => "Num 7",
        72 => "Num 8",
        73 => "Num 9",
        74 => "Num -",
        75 => "Num 4",
        76 => "Num 5",
        77 => "Num 6",
        78 => "Num +",
        79 => "Num 1",
        80 => "Num 2",
        81 => "Num 3",
        82 => "Num 0",
        83 => "Num .",
        86 => "<",
        87 => "F11",
        88 => "F12",
        96 => "Num Enter",
        97 => "Ctrl direito",
        98 => "Num /",
        99 => "Print Screen",
        100 => "Alt direito",
        102 => "Home",
        103 => "Seta cima",
        104 => "Page Up",
        105 => "Seta esquerda",
        106 => "Seta direita",
        107 => "End",
        108 => "Seta baixo",
        109 => "Page Down",
        110 => "Insert",
        111 => "Delete",
        113 => "Mudo",
        114 => "Volume -",
        115 => "Volume +",
        116 => "Power",
        119 => "Pause",
        125 => "Meta esquerdo",
        126 => "Meta direito",
        127 => "Menu",
        // Mouse buttons (BTN_*), same EV_KEY space.
        0x110 => "Botão esquerdo",
        0x111 => "Botão direito",
        0x112 => "Botão do meio",
        0x113 => "Botão 4 (lateral)",
        0x114 => "Botão 5 (extra)",
        0x115 => "Botão voltar",
        0x116 => "Botão avançar",
        _ => return None,
    })
}

/// Relative axis names (`EV_REL`).
pub fn rel_name(code: u16) -> Option<&'static str> {
    Some(match code {
        0 => "X",
        1 => "Y",
        6 => "Roda horizontal",
        8 => "Roda",
        11 => "Roda (alta resolução)",
        12 => "Roda horizontal (alta resolução)",
        _ => return None,
    })
}

/// The evdev symbol the raw table shows next to the number, so the operator
/// does not have to translate `0x110` by hand. Only the codes the kernel names
/// for pointer input; anything else stays numeric.
pub fn evdev_symbol(code: u16, relative: bool) -> Option<&'static str> {
    if relative {
        return Some(match code {
            0 => "REL_X",
            1 => "REL_Y",
            6 => "REL_HWHEEL",
            8 => "REL_WHEEL",
            11 => "REL_WHEEL_HI_RES",
            12 => "REL_HWHEEL_HI_RES",
            _ => return None,
        });
    }
    Some(match code {
        0x110 => "BTN_LEFT",
        0x111 => "BTN_RIGHT",
        0x112 => "BTN_MIDDLE",
        0x113 => "BTN_SIDE",
        0x114 => "BTN_EXTRA",
        0x115 => "BTN_FORWARD",
        0x116 => "BTN_BACK",
        0x117 => "BTN_TASK",
        _ => return None,
    })
}

/// `hh:mm:ss.mmm` from an epoch timestamp, UTC.
pub fn clock_label(seconds: i64, micros: i64) -> String {
    let day = seconds.rem_euclid(86_400);
    let millis = (micros.rem_euclid(1_000_000)) / 1_000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        day / 3_600,
        (day % 3_600) / 60,
        day % 60,
        millis
    )
}

/// Decode one buffer of `input_event` records.
///
/// Only `EV_KEY` and `EV_REL` become rows: `EV_SYN` is framing, `EV_MSC` is a
/// duplicate of the keycode. A trailing partial record is ignored rather than
/// reinterpreted.
pub fn parse_records(bytes: &[u8], layer: u8) -> Vec<RawEvent> {
    let mut events = Vec::new();
    for chunk in bytes.chunks_exact(RECORD_LEN) {
        let seconds = i64::from_ne_bytes(chunk[0..8].try_into().unwrap());
        let micros = i64::from_ne_bytes(chunk[8..16].try_into().unwrap());
        let kind = u16::from_ne_bytes(chunk[16..18].try_into().unwrap());
        let code = u16::from_ne_bytes(chunk[18..20].try_into().unwrap());
        let value = i32::from_ne_bytes(chunk[20..24].try_into().unwrap());
        match kind {
            EV_KEY => events.push(RawEvent {
                relative: false,
                code,
                value,
                label: key_name(code),
                layer,
                at: clock_label(seconds, micros),
                at_ms: seconds.saturating_mul(1_000) + micros / 1_000,
                synthetic: false,
            }),
            EV_REL => events.push(RawEvent {
                relative: true,
                code,
                value,
                label: rel_name(code),
                layer,
                at: clock_label(seconds, micros),
                at_ms: seconds.saturating_mul(1_000) + micros / 1_000,
                synthetic: false,
            }),
            _ => {}
        }
    }
    events
}

/// One read-only listener over the evdev nodes of one board.
///
/// The thread polls every fd with a 200 ms deadline, so `stop` never waits on a
/// blocking read; the handle is joined in [`Drop`].
pub struct RawReader {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl RawReader {
    /// Open every path and start polling. Returns the node error when **none**
    /// could be opened; partial success is reported through the events channel
    /// only.
    pub fn spawn(paths: &[PathBuf], layer: u8, sink: Sender<Vec<RawEvent>>) -> Result<Self, String> {
        let mut fds = Vec::new();
        let mut errors = Vec::new();
        for path in paths {
            match open_readonly(path) {
                Ok(fd) => fds.push(fd),
                Err(error) => errors.push(format!("{}: {error}", path.display())),
            }
        }
        if fds.is_empty() {
            let reason = if errors.is_empty() {
                "nenhum nó evdev selecionado".to_string()
            } else {
                errors.join("; ")
            };
            return Err(reason);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let join = std::thread::spawn(move || {
            let mut buf = [0u8; RECORD_LEN * 32];
            let mut polls: Vec<libc::pollfd> = fds
                .iter()
                .map(|fd| libc::pollfd {
                    fd: *fd,
                    events: libc::POLLIN,
                    revents: 0,
                })
                .collect();
            while !flag.load(Ordering::Relaxed) {
                let ready = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, 200) };
                if ready < 0 {
                    continue;
                }
                if ready == 0 {
                    continue;
                }
                let mut batch = Vec::new();
                let mut dead = false;
                for poll in polls.iter() {
                    if poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                        // A node that went away must not make poll spin: stop
                        // the whole reader and let the page say the node closed.
                        dead = true;
                        break;
                    }
                    if poll.revents & libc::POLLIN == 0 {
                        continue;
                    }
                    let read = unsafe {
                        libc::read(
                            poll.fd,
                            buf.as_mut_ptr() as *mut libc::c_void,
                            buf.len(),
                        )
                    };
                    if read > 0 {
                        batch.extend(parse_records(&buf[..read as usize], layer));
                    }
                }
                if !batch.is_empty() && sink.send(batch).is_err() {
                    break;
                }
                if dead {
                    break;
                }
            }
            for fd in fds {
                unsafe { libc::close(fd) };
            }
        });
        Ok(Self {
            stop,
            join: Some(join),
        })
    }

    /// Ask the thread to finish; joins it so a page swap cannot leave a reader
    /// holding the node.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for RawReader {
    fn drop(&mut self) {
        self.stop();
    }
}

fn open_readonly(path: &Path) -> Result<libc::c_int, String> {
    use std::os::unix::ffi::OsStrExt;
    let cpath = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "caminho com byte nulo".to_string())?;
    let fd = unsafe {
        libc::open(
            cpath.as_ptr(),
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // `EVIOCGRAB` is deliberately absent: the desktop keeps its keyboard.
    Ok(fd)
}

/// Wall clock in epoch milliseconds, for the live counters.
pub fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as i64)
        .unwrap_or(0)
}

/// The two test screens' shared state: which nodes belong to the board, which
/// one is being read, and the last events.
pub struct RawPanel {
    pub kind: InputKind,
    pub nodes: Vec<InputNode>,
    pub selected: Option<PathBuf>,
    pub scanned: bool,
    pub error: Option<String>,
    pub events: Vec<RawEvent>,
    /// 1-based profile stamped on new events.
    pub pending_layer: u8,
    reader: Option<RawReader>,
    rx: Option<Receiver<Vec<RawEvent>>>,
}

impl RawPanel {
    pub fn new(kind: InputKind) -> Self {
        Self {
            kind,
            nodes: Vec::new(),
            selected: None,
            scanned: false,
            error: None,
            events: Vec::new(),
            pending_layer: 1,
            reader: None,
            rx: None,
        }
    }

    /// Look for the board's nodes. Scanning is filesystem-only; nothing is
    /// opened until [`RawPanel::start`].
    pub fn scan(&mut self, vendor: u16, product: u16) {
        self.scanned = true;
        self.error = None;
        match enumerate() {
            Ok(nodes) => {
                self.nodes = matches_board(&nodes, vendor, product, self.kind);
                self.selected = self.nodes.first().map(|node| node.path.clone());
                if self
                    .nodes
                    .iter()
                    .all(|node| self.selected.as_ref() != Some(&node.path))
                {
                    self.selected = None;
                }
            }
            Err(error) => {
                self.nodes.clear();
                self.selected = None;
                self.error = Some(error);
            }
        }
    }

    /// Start reading; with no explicit selection every matching node is read.
    pub fn start(&mut self) -> Result<(), String> {
        self.stop();
        let paths: Vec<PathBuf> = match &self.selected {
            Some(path) => vec![path.clone()],
            None => self.nodes.iter().map(|node| node.path.clone()).collect(),
        };
        if paths.is_empty() {
            return Err("nenhum nó desta placa para escutar".to_string());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let layer = self.events.last().map(|event| event.layer).unwrap_or(1);
        self.reader = Some(RawReader::spawn(&paths, layer, tx)?);
        self.rx = Some(rx);
        Ok(())
    }

    pub fn set_layer(&mut self, layer: u8) {
        // New events carry the selected profile; already-drained rows keep the
        // profile they were observed under.
        self.pending_layer = layer;
    }

    pub fn stop(&mut self) {
        if let Some(reader) = self.reader.as_mut() {
            reader.stop();
        }
        self.reader = None;
        self.rx = None;
    }

    pub fn is_listening(&self) -> bool {
        self.reader.is_some()
    }

    /// Drain the channel into the visible log. Returns `true` when at least one
    /// event arrived, so the caller can repaint immediately.
    pub fn drain(&mut self) -> bool {
        let mut received = false;
        let mut disconnected = false;
        if let Some(rx) = self.rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(mut batch) => {
                        for event in batch.drain(..) {
                            self.events.push(RawEvent {
                                layer: self.pending_layer,
                                ..event
                            });
                        }
                        received = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if self.events.len() > MAX_EVENTS {
            let extra = self.events.len() - MAX_EVENTS;
            self.events.drain(0..extra);
        }
        if disconnected && self.reader.is_some() {
            self.stop();
            self.error = Some("o nó evdev fechou; a placa saiu ou perdeu a permissão".to_string());
        }
        received
    }

    /// The honest empty state: the reason there is nothing to show, in order of
    /// what the operator can fix. `None` means there is a log to render.
    pub fn empty_reason(&self, has_board: bool, demo: bool) -> Option<String> {
        if demo {
            return Some(
                "Modo demonstração: nenhum dispositivo aberto nesta sessão, então não há \
                 eventos ao vivo para escutar. Conecte a placa, selecione-a no painel e \
                 volte aqui."
                    .to_string(),
            );
        }
        if !has_board {
            return Some(
                "Nenhuma placa selecionada: escolha um dispositivo no painel. Esta página lê o nó \
                 evdev do par USB da placa; sem placa não há o que escutar."
                    .to_string(),
            );
        }
        if let Some(error) = &self.error {
            return Some(error.clone());
        }
        if !self.scanned {
            return Some(
                "Clique em \"Procurar\" para listar os nós evdev desta placa. A varredura lê só o \
                 sysfs; nenhum dispositivo é aberto até você mandar escutar."
                    .to_string(),
            );
        }
        if self.nodes.is_empty() {
            return Some(format!(
                "Nenhum nó evdev {} com o par USB desta placa. O nó só existe quando a placa está \
                 enumerada e o seu usuário consegue ler /dev/input (grupo input); no modo 2.4G o \
                 kernel expõe o receptor, com outro par USB.",
                self.kind.label_pt()
            ));
        }
        if self.events.is_empty() {
            return Some(match self.kind {
                InputKind::Keyboard => {
                    "Escutando: nenhum evento ainda. Pressione e solte uma tecla na placa — o \
                     evento cru aparece aqui."
                        .to_string()
                }
                InputKind::Mouse => {
                    "Escutando: nenhum evento ainda. Mexa o mouse ou clique num botão — o evento \
                     cru aparece aqui."
                        .to_string()
                }
            });
        }
        None
    }

    /// Drop everything observed so far. Never touches the board.
    pub fn clear(&mut self) {
        self.events.clear();
    }

    /// Forget the node list and the log, for a different board. The listener is
    /// stopped first; nothing here opens a device.
    pub fn reset(&mut self) {
        self.stop();
        self.nodes.clear();
        self.selected = None;
        self.scanned = false;
        self.error = None;
        self.events.clear();
    }
}

impl Default for RawPanel {
    fn default() -> Self {
        Self::new(InputKind::Keyboard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-rawinput-{}-{tag}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn node_at(root: &Path, event: &str, name: &str, vendor: &str, product: &str, rel: bool) {
        let device = root.join(event).join("device");
        fs::create_dir_all(device.join("id")).unwrap();
        fs::create_dir_all(device.join("capabilities")).unwrap();
        fs::write(device.join("name"), format!("{name}\n")).unwrap();
        fs::write(device.join("id").join("vendor"), format!("{vendor}\n")).unwrap();
        fs::write(device.join("id").join("product"), format!("{product}\n")).unwrap();
        if rel {
            fs::write(device.join("capabilities").join("rel"), "103\n").unwrap();
            fs::write(device.join("capabilities").join("key"), "7f0f000000000000\n").unwrap();
        } else {
            fs::write(device.join("capabilities").join("key"), "1000000000007ff\n").unwrap();
            fs::write(device.join("capabilities").join("rel"), "\n").unwrap();
        }
    }

    #[test]
    fn sysfs_ids_parse_with_or_without_the_prefix() {
        assert_eq!(parse_hex_u16("3151\n"), Some(0x3151));
        assert_eq!(parse_hex_u16("0x5030"), Some(0x5030));
        assert_eq!(parse_hex_u16("nope"), None);
    }

    #[test]
    fn the_bitmap_is_read_least_significant_word_last() {
        // Bit 30 in the low word.
        assert!(capability_has("2,40000000", 30));
        assert!(!capability_has("2,40000000", 31));
        // `0x2000000500007ff` sets bits 0..10, 28, 30 and 57.
        assert!(capability_has("2000000500007ff", 57));
        assert!(capability_has("2000000500007ff", 30));
        assert!(capability_has("2000000500007ff", 28));
        assert!(capability_has("2000000500007ff", 10));
        assert!(!capability_has("2000000500007ff", 11));
        // A bit beyond the printed words is absent, not an error.
        assert!(!capability_has("2000000500007ff", 200));
    }

    #[test]
    fn classify_wants_rel_x_for_a_mouse_and_key_bits_for_a_keyboard() {
        assert_eq!(classify("7f0f000000000000", "103"), Some(InputKind::Mouse));
        assert_eq!(classify("1000000000007ff", ""), Some(InputKind::Keyboard));
        assert_eq!(classify("", ""), None);
    }

    #[test]
    fn enumeration_reads_the_synthetic_tree_and_sorts_by_path() {
        let root = scratch("enumerate");
        node_at(&root, "event3", "EPOMAKER HE65 V2", "3151", "5030", false);
        node_at(&root, "event1", "EPOMAKER Mouse", "3151", "5047", true);
        // A node with no id is skipped, not guessed.
        fs::create_dir_all(root.join("event9").join("device")).unwrap();
        let nodes = enumerate_at(&root).expect("o diretório de teste existe");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].path, PathBuf::from("/dev/input/event1"));
        assert_eq!(nodes[0].kind, InputKind::Mouse);
        assert_eq!(nodes[1].name, "EPOMAKER HE65 V2");
        assert_eq!(nodes[1].usb(), "3151:5030");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_scan_requires_the_exact_usb_pair_and_kind() {
        let keyboard = InputNode {
            path: PathBuf::from("/dev/input/event3"),
            name: "HE65".into(),
            vendor: 0x3151,
            product: 0x5030,
            kind: InputKind::Keyboard,
        };
        let other = InputNode {
            path: PathBuf::from("/dev/input/event4"),
            name: "outro".into(),
            vendor: 0x3151,
            product: 0x5032,
            kind: InputKind::Keyboard,
        };
        let nodes = vec![keyboard, other];
        assert_eq!(matches_board(&nodes, 0x3151, 0x5030, InputKind::Keyboard).len(), 1);
        assert!(matches_board(&nodes, 0x3151, 0x5030, InputKind::Mouse).is_empty());
        assert!(matches_board(&nodes, 0x3151, 0x9999, InputKind::Keyboard).is_empty());
    }

    #[test]
    fn the_key_table_names_letters_modifiers_arrows_and_mouse_buttons() {
        assert_eq!(key_name(30), Some("A"));
        assert_eq!(key_name(1), Some("Esc"));
        assert_eq!(key_name(103), Some("Seta cima"));
        assert_eq!(key_name(0x110), Some("Botão esquerdo"));
        assert_eq!(key_name(999), None);
        assert_eq!(rel_name(0), Some("X"));
        assert_eq!(rel_name(8), Some("Roda"));
    }

    fn record(kind: u16, code: u16, value: i32, seconds: i64, micros: i64) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(RECORD_LEN);
        bytes.extend_from_slice(&seconds.to_ne_bytes());
        bytes.extend_from_slice(&micros.to_ne_bytes());
        bytes.extend_from_slice(&kind.to_ne_bytes());
        bytes.extend_from_slice(&code.to_ne_bytes());
        bytes.extend_from_slice(&value.to_ne_bytes());
        bytes
    }

    #[test]
    fn records_decode_key_and_axis_and_skip_the_sync_framing() {
        let mut bytes = record(EV_KEY, 30, 1, 0, 0);
        bytes.extend_from_slice(&record(EV_KEY, 30, 0, 0, 0));
        bytes.extend_from_slice(&record(0, 0, 0, 0, 0));
        bytes.extend_from_slice(&record(EV_REL, 8, -1, 0, 0));
        let events = parse_records(&bytes, 3);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].name_pt(), "A");
        assert_eq!(events[0].action_pt(), "pressionada");
        assert_eq!(events[0].layer, 3);
        assert_eq!(events[1].action_pt(), "liberada");
        assert_eq!(events[2].name_pt(), "Roda");
        assert_eq!(events[2].action_pt(), "-1");
    }

    #[test]
    fn a_partial_trailing_record_is_ignored_not_reinterpreted() {
        let mut bytes = record(EV_KEY, 30, 1, 0, 0);
        bytes.extend_from_slice(&[0u8; 5]);
        assert_eq!(parse_records(&bytes, 1).len(), 1);
    }

    #[test]
    fn the_timestamp_wraps_at_midnight_and_keeps_milliseconds() {
        assert_eq!(clock_label(0, 0), "00:00:00.000");
        assert_eq!(clock_label(86_400 + 3_661, 250_000), "01:01:01.250");
        assert_eq!(clock_label(1_700_000_000, 999_999), {
            // 1_700_000_000 % 86400 = 22:13:20 UTC
            "22:13:20.999"
        });
    }

    #[test]
    fn the_empty_state_explains_what_is_missing_in_order() {
        let mut panel = RawPanel::new(InputKind::Mouse);
        let reason = panel.empty_reason(false, false).unwrap();
        assert!(reason.contains("Nenhuma placa selecionada"));
        let reason = panel.empty_reason(true, true).unwrap();
        assert!(reason.contains("Modo demonstração"));
        panel.scanned = true;
        let reason = panel.empty_reason(true, false).unwrap();
        assert!(reason.contains("Nenhum nó evdev mouse"));
        assert!(panel.empty_reason(true, false).unwrap().contains("grupo input"));
    }
}
