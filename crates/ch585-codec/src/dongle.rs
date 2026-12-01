//! Caminho do dongle: `F6` trava alvo, `F7` poll de status, `FC` busca a
//! resposta.
//!
//! Quando o mouse está atrás do receptor 2.4G o vendor não manda o comando
//! direto: ele usa uma máquina de estados (`PS`, `re/vendor/bundle.pretty.js:
//! 45089`) porque o dongle só aceita um comando por vez e anuncia quando pode.
//! A sequência, em ordem, é:
//!
//! 1. `[0xF6, target]` — trava o alvo (`ensureTargetLocked`, `:45408`). Para o
//!    mouse o alvo é `5` (`pk`, `:72303`).
//! 2. `[0xF7]` + leitura — frame de status; `byte5 == 1` significa canal
//!    livre/último envio concluído (`:45258`), `byte4 == 1` significa mouse
//!    offline (`offlineByteIndex: 4`, `:72303`).
//! 3. o comando de negócio, 64 bytes como no caminho direto.
//! 4. `[0xF7]` + leitura até `byte0 == 1 && byte5 == 1` (dados prontos).
//! 5. `[0xFC]` + leitura — a resposta de 64 bytes (`:45328`).
//!
//! O frame de status (`OS`, `:45078`) tem este leiaute, pelos rótulos do
//! próprio log do vendor (`:45222-45227`):
//!
//! ```text
//! byte 0  data ready
//! byte 1  bateria do teclado (%)
//! byte 2  bateria do mouse (%)
//! byte 3  teclado offline (0/1)
//! byte 4  mouse offline (0/1)
//! byte 5  envio concluído (0/1)
//! byte 9  tensão válida
//! byte 10 bateria do dongle (%)
//! ```

use crate::error::Error;
use crate::frame::{Frame, Report, REPORT_LEN};
use crate::opcodes::Opcode;
use crate::transport::Transport;

/// Alvo do mouse no `F6`: `target: 5` — `re/vendor/bundle.pretty.js:72307`.
pub const TARGET_MOUSE: u8 = 5;

/// Índice do byte "mouse offline" no frame de status:
/// `offlineByteIndex: 4` — `re/vendor/bundle.pretty.js:72308`.
pub const OFFLINE_INDEX_MOUSE: usize = 4;

/// Índice que diz se o canal está livre: `e[5] === 1` —
/// `re/vendor/bundle.pretty.js:45258`.
pub const SEND_DONE_INDEX: usize = 5;

/// Índice de "dados prontos": `e[0] === 1` — `re/vendor/bundle.pretty.js:45317`.
pub const DATA_READY_INDEX: usize = 0;

/// Frame de status decodificado.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct DongleStatus {
    pub data_ready: bool,
    pub keyboard_battery: u8,
    pub mouse_battery: u8,
    pub keyboard_offline: bool,
    pub mouse_offline: bool,
    pub send_done: bool,
    pub voltage_valid: bool,
    pub dongle_battery: u8,
}

impl DongleStatus {
    /// Decodifica e valida o frame.
    ///
    /// A validação é a mesma de `OS` (`re/vendor/bundle.pretty.js:45078`):
    /// nada de frame todo zero, bytes 3/4/5 só 0 ou 1, baterias ≤ 100.
    pub fn parse(bytes: &[u8]) -> Result<DongleStatus, Error> {
        if bytes.len() < 6 {
            return Err(Error::BadStatusFrame("menos de 6 bytes"));
        }
        if bytes.iter().all(|b| *b == 0) {
            return Err(Error::BadStatusFrame("frame todo zero"));
        }
        if ![3, 4, 5].iter().all(|i| bytes[*i] <= 1) {
            return Err(Error::BadStatusFrame("bytes 3/4/5 fora de 0/1"));
        }
        if ![1, 2].iter().all(|i| bytes[*i] <= 100) {
            return Err(Error::BadStatusFrame("bateria acima de 100"));
        }
        Ok(DongleStatus {
            data_ready: bytes[DATA_READY_INDEX] != 0,
            keyboard_battery: bytes[1],
            mouse_battery: bytes[2],
            keyboard_offline: bytes[3] != 0,
            mouse_offline: bytes[OFFLINE_INDEX_MOUSE] != 0,
            send_done: bytes[SEND_DONE_INDEX] != 0,
            voltage_valid: bytes.get(9).copied().unwrap_or(0) != 0,
            dongle_battery: bytes.get(10).copied().unwrap_or(0),
        })
    }

    /// Conveniência: o canal está livre e o mouse está acordado.
    pub fn channel_ready(&self) -> bool {
        self.send_done && !self.mouse_offline
    }
}

/// `[0xF6, target]` — `re/vendor/bundle.pretty.js:45408`.
pub fn lock_target(target: u8) -> Frame {
    Frame::command(Opcode::LockTarget, &[target]).expect("payload de 1 byte")
}

/// `[0xF7]` — `re/vendor/bundle.pretty.js:45204`.
pub fn poll_status() -> Frame {
    Frame::command(Opcode::PollStatus, &[]).expect("comando sem payload")
}

/// `[0xFC]` — `re/vendor/bundle.pretty.js:45328`.
pub fn fetch_response() -> Frame {
    Frame::command(Opcode::FetchResponse, &[]).expect("comando sem payload")
}

/// Quantas vezes esperar o `F7` antes de desistir. O vendor espera em laço com
/// orçamento de tempo (`pS = 1200` ms, `_S = 5e3` ms, `xS = 2` rodadas —
/// `re/vendor/bundle.pretty.js:45054`); aqui o orçamento é em número de polls,
/// porque o crate não conhece o relógio.
pub const DEFAULT_MAX_POLLS: usize = 32;

/// Adaptador que faz um [`Transport`] direto falar com o mouse **atrás do
/// dongle**.
///
/// `Dongle<T>` é um `Transport`: quem usa [`crate::Device`] não precisa saber
/// se o mouse está ligado por cabo ou pelo receptor de 8 kHz.
pub struct Dongle<T: Transport> {
    inner: T,
    target: u8,
    locked: bool,
    max_polls: usize,
}

impl<T: Transport> Dongle<T> {
    /// Envolve um transporte direto com o alvo do mouse (`5`).
    pub fn new(inner: T) -> Dongle<T> {
        Dongle {
            inner,
            target: TARGET_MOUSE,
            locked: false,
            max_polls: DEFAULT_MAX_POLLS,
        }
    }

    /// Outro alvo de `F6` (o teclado do mesmo receptor, por exemplo).
    pub fn with_target(inner: T, target: u8) -> Dongle<T> {
        Dongle {
            inner,
            target,
            locked: false,
            max_polls: DEFAULT_MAX_POLLS,
        }
    }

    /// Orçamento de polls de status.
    pub fn with_max_polls(mut self, max_polls: usize) -> Dongle<T> {
        self.max_polls = max_polls.max(1);
        self
    }

    /// Acesso ao transporte de baixo.
    pub fn inner(&self) -> &T {
        &self.inner
    }

    /// Acesso mutável ao transporte de baixo.
    pub fn inner_mut(&mut self) -> &mut T {
        &mut self.inner
    }

    /// O alvo travado some quando o dongle é re-inserido; força um `F6` novo.
    pub fn forget_target(&mut self) {
        self.locked = false;
    }

    fn read_status(&mut self) -> Result<DongleStatus, Error> {
        self.inner.send(&poll_status())?;
        let report = self.inner.recv()?;
        DongleStatus::parse(&report)
    }

    fn ensure_locked(&mut self) -> Result<(), Error> {
        if self.locked {
            return Ok(());
        }
        self.inner.send(&lock_target(self.target))?;
        // O vendor não lê resposta do F6: o sucesso é o envio.
        self.locked = true;
        Ok(())
    }

    fn wait_channel_ready(&mut self) -> Result<(), Error> {
        for _ in 0..self.max_polls {
            let status = self.read_status()?;
            if status.mouse_offline {
                return Err(Error::MouseOffline);
            }
            if status.send_done {
                return Ok(());
            }
        }
        Err(Error::ChannelNotReady(self.max_polls))
    }

    fn wait_data_ready(&mut self) -> Result<(), Error> {
        for _ in 0..self.max_polls {
            let status = self.read_status()?;
            if status.mouse_offline {
                return Err(Error::MouseOffline);
            }
            if status.data_ready && status.send_done {
                return Ok(());
            }
        }
        Err(Error::ChannelNotReady(self.max_polls))
    }
}

impl<T: Transport> Transport for Dongle<T> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.ensure_locked()?;
        self.wait_channel_ready()?;
        self.inner.send(frame)
    }

    fn recv(&mut self) -> Result<Report, Error> {
        self.wait_data_ready()?;
        self.inner.send(&fetch_response())?;
        let report = self.inner.recv()?;
        if report.len() != REPORT_LEN {
            return Err(Error::ReportLength(report.len()));
        }
        Ok(report)
    }
}
