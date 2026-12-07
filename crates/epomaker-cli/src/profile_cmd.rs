//! `profile` — o perfil ativo pela CLI, e o núcleo que `settings` e `lighting`
//! reaproveitam.
//!
//! O codec já modelava `GET_PROFILE`/`SET_PROFILE`, o bloco de configuração e o
//! `GET/SET_LEDPARAM`; nada disso era alcançável. As três fábricas de frame
//! vivem aqui em comum porque as três escrevem do mesmo jeito — e é a escrita
//! que dói nesta placa.
//!
//! # O que foi medido (HE65 V2, `3151:5030`, gen2)
//!
//! * `0x87` (`GET_LEDPARAM`) responde: `04 02 04 08 ff ff ff` — modo 4,
//!   velocidade 2, brilho 4, nibble de flags 8 (rainbow), cor branca.
//! * `0x89` (`GET_KBOPTION`) e `0x8C` (por tecla) **devolvem o próprio pedido**.
//!   Nesta família isso é "comando não entendido", não "transporte falhou":
//!   reenviar não muda nada e só gasta a paciência da placa.
//! * `0x84` (`GET_PROFILE`) também devolveu o próprio pedido na leitura feita
//!   com esta CLI. Isso é o que uma resposta de **valor 0** produz: um frame
//!   Bit7 com o byte 0 e o checksum de 7 bytes é, byte a byte, o pedido. A
//!   hidraw não permite separar "perfil 0" de "não suportado", então o comando
//!   diz as duas possibilidades e **não** reenvia. Consequência prática: o
//!   "antes" de uma escrita tolera esse eco (fica "indeterminado"), mas a
//!   conferência depois da escrita não — sem leitura conclusiva, a escrita
//!   não é dada como boa.
//! * Escrita é **um** frame, sem resposta. Dez milissegundos antes e cem
//!   depois, como o `vendorSleep` do app.
//! * Uma rajada de leituras imediatamente antes de uma escrita ensurdece a
//!   placa até o replug. Por isso o caminho de escrita lê **um** valor antes
//!   (o "antes" que o relatório exige), nunca a keymap.
//!
//! # Regras que os três comandos compartilham
//!
//! 1. Sem `--yes` nada é enviado: o plano sai em hex e o comando termina 0.
//! 2. `--plan` vence `--yes`.
//! 3. Toda escrita é marcada [`UNVERIFIED`] no plano: os frames vêm do codec
//!    (citados linha a linha no JS do vendor), não de uma captura nesta placa.
//! 4. Um opcode que responde com eco vira [`CfgError::Unsupported`] — tipado,
//!    com a razão medida — e **não** é reenviado.
//! 5. A leitura de volta é comparada; divergência aborta com
//!    [`CfgError::Mismatch`].

use epomaker_hid::{packet, Transport, REPORT_LEN};
use royuan_codec::{
    config,
    opcodes::Family,
    read::{decode_profile, KbOption, SleepTime},
};

use crate::error::CliError;

/// Maior perfil que a wire addressa (byte 1 do frame, 0..=7).
pub const PROFILE_MAX: u8 = 7;

/// Pausa antes de cada escrita: o app manda um frame depois de `commonMsg`, e a
/// rajada de leituras colada antes dele é o que ensurdece a placa.
pub const WRITE_GAP_BEFORE_MS: u64 = 10;
/// Pausa depois da escrita antes de reler — o `vendorSleep` de 100 ms.
pub const WRITE_GAP_AFTER_MS: u64 = 100;
/// Espera de uma leitura isolada. Uma só, nunca uma rajada.
pub const READ_SETTLE_MS: u64 = 30;

/// Marca que todo plano de escrita carrega enquanto o caminho não for provado
/// em bancada.
pub fn unverified() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.common.unverified")
}

pub fn help() -> std::borrow::Cow<'static, str> {
    rust_i18n::t!("cli.help.profile")
}

/// O que o comando fez, para o `main` escolher o código de saída.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Opcodes que responderam com eco (não suportados), já anunciados.
    pub unsupported: Vec<u8>,
    /// Frames de escrita realmente enviados.
    pub writes: usize,
}

/// Um erro que diz o que aconteceu com a placa.
#[derive(Debug)]
pub enum CfgError {
    /// O opcode voltou como eco: não é falha de transporte, é ausência de
    /// suporte nesta placa. Não há retry.
    Unsupported {
        opcode: u8,
        #[allow(dead_code)]
        command: &'static str,
        message: String,
    },
    /// A placa aceitou o frame e o estado lido não é o escrito.
    Mismatch {
        command: &'static str,
        expected: String,
        found: String,
    },
    /// Transporte ou resposta fora do layout.
    Hw(String),
    /// Uso errado: nada foi aberto nem enviado.
    Usage(String),
}

impl std::fmt::Display for CfgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CfgError::Unsupported { message, .. } => write!(f, "{message}"),
            CfgError::Mismatch {
                command,
                expected,
                found,
            } => write!(
                f,
                "{}",
                rust_i18n::t!(
                    "cli.profile.read_back_does_not_match_on",
                    a0 = command,
                    a1 = expected,
                    a2 = found
                )
            ),
            CfgError::Hw(text) => write!(f, "{text}"),
            CfgError::Usage(text) => write!(f, "{text}"),
        }
    }
}

impl std::error::Error for CfgError {}

impl CfgError {
    /// A mensagem tipada de opcode não suportado, com a razão medida.
    pub fn unsupported(opcode: u8, command: &'static str) -> Self {
        Self::Unsupported {
            opcode,
            command,
            message: rust_i18n::t!(
                "cli.profile.0x_not_supported_on_this_board",
                a0 = format!("{:02x}", opcode),
                a1 = command
            )
            .to_string(),
        }
    }
}

impl From<CfgError> for CliError {
    fn from(error: CfgError) -> Self {
        CliError::Usage(error.to_string())
    }
}

/// O canal mínimo destes comandos: um frame de cada vez, sem sessão.
pub trait Board {
    /// Envia uma leitura e devolve a resposta (eco incluso).
    fn read(
        &mut self,
        request: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], CfgError>;

    /// Envia um frame de escrita, dormindo `gap_before_ms` antes e
    /// `gap_after_ms` depois. Nenhuma resposta é esperada.
    fn write(
        &mut self,
        frame: &[u8; REPORT_LEN],
        gap_before_ms: u64,
        gap_after_ms: u64,
    ) -> Result<(), CfgError>;
}

/// O transporte HID real, com a cadência de escrita do vendor.
pub struct HidBoard {
    transport: Transport,
}

impl HidBoard {
    pub fn open(vid: u16, pid: u16) -> Result<Self, CfgError> {
        Transport::open(vid, pid)
            .map(|transport| Self { transport })
            .map_err(|error| {
                CfgError::Hw(
                    rust_i18n::t!(
                        "cli.profile.cannot_open_the_hid_of",
                        a0 = format!("{:04x}", vid),
                        a1 = format!("{:04x}", pid),
                        a2 = error
                    )
                    .to_string(),
                )
            })
    }
}

impl Board for HidBoard {
    fn read(
        &mut self,
        request: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], CfgError> {
        self.transport
            .exchange_raw(*request, settle_ms)
            .map_err(|error| CfgError::Hw(error.to_string()))
    }

    fn write(
        &mut self,
        frame: &[u8; REPORT_LEN],
        gap_before_ms: u64,
        gap_after_ms: u64,
    ) -> Result<(), CfgError> {
        std::thread::sleep(std::time::Duration::from_millis(gap_before_ms));
        self.transport
            .send(frame)
            .map_err(|error| CfgError::Hw(error.to_string()))?;
        std::thread::sleep(std::time::Duration::from_millis(gap_after_ms));
        Ok(())
    }
}

/// Uma placa que não existe: qualquer frame no caminho de plano vira erro em
/// vez de tocar o aparelho.
pub struct ClosedBoard;

impl Board for ClosedBoard {
    fn read(
        &mut self,
        request: &[u8; REPORT_LEN],
        _settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], CfgError> {
        Err(CfgError::Hw(
            rust_i18n::t!(
                "cli.profile.plan_path_tried_to_read_0x",
                a0 = format!("{:02x}", request[0])
            )
            .to_string(),
        ))
    }

    fn write(
        &mut self,
        frame: &[u8; REPORT_LEN],
        _gap_before_ms: u64,
        _gap_after_ms: u64,
    ) -> Result<(), CfgError> {
        Err(CfgError::Hw(
            rust_i18n::t!(
                "cli.profile.plan_path_tried_to_write_0x",
                a0 = format!("{:02x}", frame[0])
            )
            .to_string(),
        ))
    }
}

// ---------------------------------------------------------------------------
// Helpers compartilhados
// ---------------------------------------------------------------------------

/// Um frame em hex, separado por espaço, como o resto da CLI imprime.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `--flag valor` ou `--flag=valor`.
pub fn option_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    if let Some(index) = args.iter().position(|arg| arg == name) {
        return args.get(index + 1).map(String::as_str);
    }
    let prefix = format!("{name}=");
    args.iter().find_map(|arg| arg.strip_prefix(&prefix))
}

pub fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

pub fn parse_id(text: &str) -> Option<u16> {
    let text = text.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(text, 16).ok()
}

/// Uma leitura que trata o eco como "não suportada" tipado, sem retry.
pub fn read_checked(
    board: &mut dyn Board,
    request: &[u8; REPORT_LEN],
    command: &'static str,
) -> Result<[u8; REPORT_LEN], CfgError> {
    let reply = board.read(request, READ_SETTLE_MS)?;
    if reply == *request {
        return Err(CfgError::unsupported(request[0], command));
    }
    Ok(reply)
}

/// `GET_PROFILE` de uma família, devolvido como número de perfil.
pub fn read_profile(board: &mut dyn Board, family: Family) -> Result<u8, CfgError> {
    let request = packet(family.profile_get(), &[]);
    let reply = read_checked(board, &request, "GET_PROFILE")?;
    decode_profile(&reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.profile.get_profile_outside_the_layout", a0 = error).to_string(),
        )
    })
}

/// `GET` de um bloco de configuração, decodificado pelo codec da família.
pub fn read_debounce(board: &mut dyn Board, family: Family) -> Result<u8, CfgError> {
    let request = packet(family.debounce_get(), &[]);
    let reply = read_checked(board, &request, "GET_DEBOUNCE")?;
    royuan_codec::read::decode_debounce(family, &reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.profile.get_debounce_outside_the_layout", a0 = error).to_string(),
        )
    })
}

pub fn read_sleeptime(board: &mut dyn Board, family: Family) -> Result<SleepTime, CfgError> {
    let request = packet(family.sleep_get(), &[]);
    let reply = read_checked(board, &request, "GET_SLEEPTIME")?;
    SleepTime::decode(&reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.profile.get_sleeptime_outside_the_layout", a0 = error).to_string(),
        )
    })
}

pub fn read_auto_os(board: &mut dyn Board, family: Family) -> Result<bool, CfgError> {
    let request = packet(family.auto_os_get(), &[]);
    let reply = read_checked(board, &request, "GET_AUTOOS")?;
    config::decode_auto_os(&reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.profile.get_autoos_outside_the_layout", a0 = error).to_string(),
        )
    })
}

pub fn read_kboption(board: &mut dyn Board, family: Family) -> Result<KbOption, CfgError> {
    let request = packet(family.options_get(), &[]);
    let reply = read_checked(board, &request, "GET_KBOPTION")?;
    KbOption::decode(&reply).map_err(|error| {
        CfgError::Hw(
            rust_i18n::t!("cli.extras.get_kboption_outside_the_layout", a0 = error).to_string(),
        )
    })
}

/// A linha de cadência que todo plano de escrita imprime.
pub fn cadence_line() -> String {
    rust_i18n::t!(
        "cli.profile.cadence_ms_before_1_frame_ms",
        a0 = WRITE_GAP_BEFORE_MS,
        a1 = WRITE_GAP_AFTER_MS
    )
    .to_string()
}

// ---------------------------------------------------------------------------
// `profile`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Args {
    pub vid: u16,
    pub pid: u16,
    pub set: Option<u8>,
    pub plan_only: bool,
    pub yes: bool,
}

pub fn parse(args: &[String]) -> Result<Args, CfgError> {
    #[allow(non_snake_case)]
    let USAGE = rust_i18n::t!("cli.usage.profile");
    let vid = args.first().and_then(|arg| parse_id(arg));
    let pid = args.get(1).and_then(|arg| parse_id(arg));
    let (Some(vid), Some(pid)) = (vid, pid) else {
        return Err(CfgError::Usage(USAGE.to_string()));
    };
    let set = match option_value(args, "--set") {
        Some(text) => match text.parse::<u8>() {
            Ok(value) => Some(value),
            Err(_) => {
                return Err(CfgError::Usage(
                    rust_i18n::t!(
                        "cli.profile.set_is_not_a_profile_number",
                        a0 = format!("{:?}", text),
                        a1 = PROFILE_MAX
                    )
                    .to_string(),
                ))
            }
        },
        None => None,
    };
    if let Some(value) = set {
        if value > PROFILE_MAX {
            return Err(CfgError::Usage(
                rust_i18n::t!(
                    "cli.mouse.profile_outside_0_frame_byte_1",
                    a0 = value,
                    a1 = PROFILE_MAX
                )
                .to_string(),
            ));
        }
    }
    Ok(Args {
        vid,
        pid,
        set,
        plan_only: has(args, "--plan"),
        yes: has(args, "--yes"),
    })
}

/// `epomaker profile VID PID [--set N] [--plan|--yes]`.
pub fn run(
    vid: u16,
    pid: u16,
    family: Family,
    set: Option<u8>,
    plan_only: bool,
    yes: bool,
) -> Result<Outcome, CfgError> {
    // O plano não abre o HID: uma placa fechada que recusaria qualquer frame.
    if plan_only || (set.is_some() && !yes) {
        let mut closed = ClosedBoard;
        return run_with_board(&mut closed, family, set, plan_only, yes);
    }
    let mut board = HidBoard::open(vid, pid)?;
    run_with_board(&mut board, family, set, plan_only, yes)
}

fn run_with_board(
    board: &mut dyn Board,
    family: Family,
    set: Option<u8>,
    plan_only: bool,
    yes: bool,
) -> Result<Outcome, CfgError> {
    let mut outcome = Outcome::default();
    match set {
        None => {
            if plan_only {
                println!(
                    "{}",
                    rust_i18n::t!(
                        "cli.profile.plan_with_no_set_there_is",
                        a0 = format!("{:02x}", family.profile_get()),
                        a1 = READ_SETTLE_MS
                    )
                );
                return Ok(outcome);
            }
            let current = read_profile(board, family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.profile.active_profile", a0 = current)
            );
            Ok(outcome)
        }
        Some(target) => {
            if plan_only || !yes {
                print_plan(family, target);
                return Ok(outcome);
            }
            // O "antes" é tolerante: um eco aqui (perfil 0 é byte-idêntico ao
            // pedido) não impede a escrita — quem decide é a conferência.
            match read_profile(board, family) {
                Ok(current) => println!(
                    "{}",
                    rust_i18n::t!("cli.profile.profile_before", a0 = current)
                ),
                Err(CfgError::Unsupported { message, .. }) => {
                    println!(
                        "{}",
                        rust_i18n::t!("cli.profile.profile_before_undetermined", a0 = message)
                    )
                }
                Err(other) => return Err(other),
            }
            let frame = config::encode_set_profile(family, target)
                .map_err(|error| CfgError::Usage(error.to_string()))?;
            println!(
                "{}",
                rust_i18n::t!("cli.common.frame_3", a0 = hex(&frame[..8]))
            );
            board.write(&frame, WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS)?;
            outcome.writes += 1;
            let after = read_profile(board, family)?;
            println!(
                "{}",
                rust_i18n::t!("cli.profile.read_back_profile", a0 = after)
            );
            if after != target {
                return Err(CfgError::Mismatch {
                    command: "SET_PROFILE",
                    expected: rust_i18n::t!("cli.profile.profile", a0 = target).to_string(),
                    found: rust_i18n::t!("cli.profile.profile", a0 = after).to_string(),
                });
            }
            println!(
                "{}",
                rust_i18n::t!("cli.profile.verdict_the_profile_changed_in_the")
            );
            Ok(outcome)
        }
    }
}

fn print_plan(family: Family, target: u8) {
    let frame = config::encode_set_profile(family, target).expect("perfil 0..=7 sempre codifica");
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile.plan_profile_change_1_write_frame",
            a0 = family.name()
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile.read_1_get_profile_0x_the",
            a0 = format!("{:02x}", family.profile_get())
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile.write_set_profile_0x_with_profile",
            a0 = format!("{:02x}", family.profile_set()),
            a1 = target
        )
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile.read_2_get_profile_0x_the",
            a0 = format!("{:02x}", family.profile_get())
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.frame_2", a0 = hex(&frame[..8]))
    );
    println!("  {}", cadence_line());
    println!(
        "{}",
        rust_i18n::t!("cli.common.no_keymap_is_read_before_the")
    );
    println!(
        "{}",
        rust_i18n::t!(
            "cli.profile.the_frame_comes_from_the_codec",
            a0 = unverified()
        )
    );
    println!(
        "{}",
        rust_i18n::t!("cli.common.dry_run_nothing_was_sent_use")
    );
}

// ---------------------------------------------------------------------------
// Placa falsa, para os testes dos três comandos
// ---------------------------------------------------------------------------

#[cfg(test)]
pub mod fake {
    use super::*;
    use royuan_codec::frame::{checksum_bit8, frame_with, seal, ChecksumSlot};
    use royuan_codec::{LedFlags, LedParam, Rgb, Speed};

    /// Uma HE65 V2 em memória, com os defaults medidos.
    ///
    /// O `0x87` medido na HE65 V2 devolve `04 02 04 08 ff ff ff`, e é esse o
    /// estado de iluminação aqui. Perfil 1, debounce 5, 120/120/1680/1680 min e
    /// auto-OS ligado: valores **não zero** de propósito, porque a resposta de
    /// um valor 0 é, byte a byte, o próprio pedido — a placa falsa reproduz a
    /// mesma ambiguidade da hidraw (ver a doc do módulo).
    ///
    /// `0x89` entra na lista de ecos por padrão: é o que a placa mede. Use
    /// [`FakeBoard::kboption_supported`] para o caminho feliz desse bloco.
    #[derive(Debug)]
    pub struct FakeBoard {
        pub family: Family,
        pub profile: u8,
        pub debounce: u8,
        pub sleep: SleepTime,
        pub autoos: bool,
        pub kboption: [u8; 5],
        pub lighting: LedParam,
        /// Opcodes que respondem com o próprio pedido (não suportados).
        pub echoes: Vec<u8>,
        /// A partir desta leitura (1-based), toda leitura vira eco. Serve para
        /// provar que o eco da conferência aborta sem retry.
        pub echo_after_read: Option<usize>,
        /// Aceita a escrita e não muda o estado, para provar a conferência.
        pub ignore_writes: bool,
        pub reads: Vec<[u8; REPORT_LEN]>,
        pub writes: Vec<([u8; REPORT_LEN], u64, u64)>,
        pub keymap_reads: usize,
    }

    impl Default for FakeBoard {
        fn default() -> Self {
            Self::he65_v2()
        }
    }

    impl FakeBoard {
        pub fn he65_v2() -> Self {
            Self {
                family: Family::Gen2,
                profile: 1,
                debounce: 5,
                sleep: SleepTime::vendor_default(),
                autoos: true,
                kboption: [0, 3, 0, 4, 0],
                lighting: LedParam::new(
                    4,
                    Speed::from_host(2).expect("velocidade"),
                    4,
                    0,
                    LedFlags::Rainbow,
                    Rgb::WHITE,
                ),
                echoes: vec![0x89],
                echo_after_read: None,
                ignore_writes: false,
                reads: Vec::new(),
                writes: Vec::new(),
                keymap_reads: 0,
            }
        }

        pub fn echoing(mut self, opcode: u8) -> Self {
            if !self.echoes.contains(&opcode) {
                self.echoes.push(opcode);
            }
            self
        }

        /// Uma placa que entende `GET/SET_KBOPTION` (a HE65 V2 medida não
        /// entende: `0x89` volta como eco).
        pub fn kboption_supported(mut self) -> Self {
            self.echoes.retain(|opcode| *opcode != 0x89);
            self.kboption = [0, 3, 0, 4, 0];
            self
        }

        pub fn read_opcodes(&self) -> Vec<u8> {
            self.reads.iter().map(|request| request[0]).collect()
        }

        pub fn write_count(&self) -> usize {
            self.writes.len()
        }

        pub fn written(&self) -> Vec<[u8; REPORT_LEN]> {
            self.writes.iter().map(|(frame, _, _)| *frame).collect()
        }
    }

    impl Board for FakeBoard {
        fn read(
            &mut self,
            request: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], CfgError> {
            self.reads.push(*request);
            let nth = self.reads.len();
            if self.echoes.contains(&request[0])
                || matches!(self.echo_after_read, Some(cut) if nth > cut)
            {
                return Ok(*request);
            }
            let reply = match request[0] {
                0x84 => seal(frame_with(0x84, &[self.profile]), ChecksumSlot::Byte7),
                0x86 => seal(frame_with(0x86, &[self.debounce]), ChecksumSlot::Byte7),
                0x91 => {
                    let mut frame = frame_with(0x91, &[]);
                    frame[8..10].copy_from_slice(&self.sleep.time_bt.to_le_bytes());
                    frame[10..12].copy_from_slice(&self.sleep.time_24.to_le_bytes());
                    frame[12..14].copy_from_slice(&self.sleep.deep_bt.to_le_bytes());
                    frame[14..16].copy_from_slice(&self.sleep.deep_24.to_le_bytes());
                    seal(frame, ChecksumSlot::Byte7)
                }
                0x97 => seal(
                    frame_with(0x97, &[u8::from(self.autoos)]),
                    ChecksumSlot::Byte7,
                ),
                0x89 => seal(frame_with(0x89, &self.kboption), ChecksumSlot::Byte7),
                0x87 => {
                    let [r, g, b] = self.lighting.rgb.wire_bytes();
                    let mut frame = frame_with(
                        0x87,
                        &[
                            self.lighting.mode,
                            self.lighting.speed.wire(self.family),
                            self.lighting.brightness,
                            (self.lighting.option << 4) | self.lighting.flags.code(),
                            r,
                            g,
                            b,
                            0,
                        ],
                    );
                    frame[8] = checksum_bit8(&frame);
                    frame
                }
                0x8A | 0x90 | 0x32 | 0x33 => {
                    self.keymap_reads += 1;
                    [0u8; REPORT_LEN]
                }
                other => {
                    return Err(CfgError::Hw(format!(
                        "a placa falsa não conhece a leitura 0x{other:02x}"
                    )))
                }
            };
            Ok(reply)
        }

        fn write(
            &mut self,
            frame: &[u8; REPORT_LEN],
            gap_before_ms: u64,
            gap_after_ms: u64,
        ) -> Result<(), CfgError> {
            self.writes.push((*frame, gap_before_ms, gap_after_ms));
            if self.ignore_writes {
                return Ok(());
            }
            match frame[0] {
                0x04 => self.profile = frame[1],
                0x06 => self.debounce = frame[1],
                0x11 => {
                    let word = |at: usize| u16::from_le_bytes([frame[at], frame[at + 1]]);
                    self.sleep = SleepTime {
                        time_bt: word(8),
                        time_24: word(10),
                        deep_bt: word(12),
                        deep_24: word(14),
                    };
                }
                0x17 => self.autoos = frame[1] == 1,
                0x09 => self.kboption.copy_from_slice(&frame[1..6]),
                0x07 => {
                    self.lighting = LedParam::decode(self.family, frame)
                        .map_err(|error| CfgError::Hw(error.to_string()))?
                }
                other => {
                    return Err(CfgError::Hw(format!(
                        "a placa falsa não conhece a escrita 0x{other:02x}"
                    )))
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeBoard;
    use super::*;

    #[test]
    fn o_plano_nao_envia_nem_le_nada() {
        let mut board = FakeBoard::he65_v2();
        let outcome = run_with_board(&mut board, Family::Gen2, Some(1), false, false)
            .expect("plano é sempre Ok");
        assert_eq!(board.reads.len(), 0, "o plano não lê");
        assert_eq!(board.write_count(), 0, "o plano não escreve");
        assert_eq!(outcome.writes, 0);
    }

    #[test]
    fn o_plano_completa_com_uma_placa_fechada() {
        // A prova de que o caminho de plano não toca o dispositivo: a placa
        // fechada recusa qualquer frame, e o plano ainda assim termina Ok.
        let mut closed = ClosedBoard;
        assert!(run_with_board(&mut closed, Family::Gen2, Some(2), true, true).is_ok());
        assert!(run_with_board(&mut closed, Family::Gen2, Some(2), false, false).is_ok());
    }

    #[test]
    fn o_get_do_perfil_envia_um_frame_e_nao_escreve() {
        let mut board = FakeBoard::he65_v2();
        let outcome =
            run_with_board(&mut board, Family::Gen2, None, false, false).expect("leitura");
        assert_eq!(board.read_opcodes(), vec![0x84]);
        assert_eq!(board.write_count(), 0);
        assert_eq!(outcome.unsupported, Vec::<u8>::new());
        assert_eq!(board.keymap_reads, 0);
    }

    #[test]
    fn a_troca_de_perfil_envia_um_frame_e_confere() {
        let mut board = FakeBoard::he65_v2();
        let outcome = run_with_board(&mut board, Family::Gen2, Some(2), false, true)
            .expect("troca de perfil");
        assert_eq!(board.write_count(), 1, "um frame por mudança");
        let frame = board.written()[0];
        assert_eq!(frame[0], 0x04);
        assert_eq!(frame[1], 2);
        assert_eq!(frame[7], 0xF9, "checksum do perfil 2");
        let (_, before, after) = board.writes[0];
        assert_eq!((before, after), (WRITE_GAP_BEFORE_MS, WRITE_GAP_AFTER_MS));
        assert_eq!(board.profile, 2);
        assert_eq!(outcome.writes, 1);
        assert_eq!(board.keymap_reads, 0, "nunca lê a keymap antes de escrever");
    }

    #[test]
    fn o_eco_do_perfil_nao_e_repetido_nem_confirma_a_escrita() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
                                                                   // GET_PROFILE ecoando nas duas pontas: o "antes" fica indeterminado
                                                                   // (tolerado), a escrita sai uma vez, e a conferência ecoa de novo — o
                                                                   // comando aborta sem repetir nada.
        let mut board = FakeBoard::he65_v2().echoing(0x84);
        let error = run_with_board(&mut board, Family::Gen2, Some(1), false, true)
            .expect_err("eco na conferência é erro tipado");
        match &error {
            CfgError::Unsupported {
                opcode, message, ..
            } => {
                assert_eq!(*opcode, 0x84);
                assert!(message.contains("não suportada nesta placa"), "{message}");
                assert!(
                    message.contains("0x8C"),
                    "a razão medida aparece: {message}"
                );
            }
            other => panic!("esperava Unsupported, veio {other:?}"),
        }
        assert_eq!(board.reads.len(), 2, "um antes, um depois, nenhum retry");
        assert_eq!(board.write_count(), 1, "a escrita foi tentada uma vez");
    }

    #[test]
    fn a_conferencia_que_ecoa_aborta_sem_retry() {
        let mut board = FakeBoard::he65_v2();
        board.echo_after_read = Some(1); // o antes responde; o depois ecoa
        let error = run_with_board(&mut board, Family::Gen2, Some(2), false, true)
            .expect_err("sem leitura conclusiva a escrita não é dada como boa");
        assert!(matches!(error, CfgError::Unsupported { opcode: 0x84, .. }));
        assert_eq!(board.reads.len(), 2, "um antes, um depois, nenhum retry");
        assert_eq!(board.write_count(), 1);
    }

    #[test]
    fn leitura_de_volta_divergente_aborta() {
        epomaker_cli::i18n::set(epomaker_cli::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = FakeBoard::he65_v2();
        board.ignore_writes = true;
        let error = run_with_board(&mut board, Family::Gen2, Some(3), false, true)
            .expect_err("divergência aborta");
        match &error {
            CfgError::Mismatch {
                command,
                expected,
                found,
            } => {
                assert_eq!(*command, "SET_PROFILE");
                assert_eq!(expected, "perfil 3");
                assert_eq!(found, "perfil 1");
            }
            other => panic!("esperava Mismatch, veio {other:?}"),
        }
        assert!(error.to_string().contains("não confere"));
        assert_eq!(board.write_count(), 1, "a escrita foi tentada uma vez");
    }
}
