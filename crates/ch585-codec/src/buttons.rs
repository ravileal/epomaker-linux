//! Teclas do mouse: `SET_BUTTON` (0x00) e `GET_ALL_BUTTONS` (0x81).
//!
//! ## O frame de escrita
//!
//! `setButton` (`re/vendor/bundle.pretty.js:75313`) monta literalmente
//!
//! ```text
//! [0x00, keyNo, 0, 0, 0, 0, 0, 0, k0, k1, k2, k3]
//! ```
//!
//! — opcode em `[0]`, índice da tecla em `[1]`, seis zeros até o checksum em
//! `[7]`, e o código de 4 bytes no corpo a partir de `[8]`
//! (`AA = 4` em `:75280`, `kA = 16` em `:75279`). O `profile` que o método
//! recebe é validado (`validateProfile`, `:75549`) mas **não** entra no frame: a
//! troca de perfil é um `SET_PROFILE` separado (`Xk.setProfile`, `:73875`). Por
//! isso o encoder aqui aceita o perfil só para validar e documenta que ele não
//! vai ao fio.
//!
//! ## O código de 4 bytes
//!
//! Quem monta o código é o objeto `$k` (`:74110`):
//!
//! | função | bytes | significado |
//! |---|---|---|
//! | `disabled()` (`:74119`) | `00 00 00 00` | tecla desligada |
//! | `normal(code)` (`:74111`) | `00 00 code 00` | tecla de teclado comum |
//! | `combination(list)` (`:74114`) | `00 k0 k1 k2` | até três códigos, zero à direita |
//! | `mouseAction(code)` (`:74128`) | `01 00 code 00` | ação de mouse (240..=245) |
//! | `macro(id, mode)` (`:74122`) | `09 mode idLo idHi` | macro `id`, modo `Qk` |
//! | `fireKey(target, delay, repeat)` (`:74125`) | `0B target delay repeat` | fire key |
//!
//! O leitor de volta (`decodeAction`, `:75407`) reconhece exatamente
//! `n === 0` (combinação), `n === 9` (macro) e `n === 11` (fire key); para os
//! outros tipos o vendor devolve `action: undefined`. Aqui o tipo desconhecido
//! vira [`Error::Unsupported`] com o número do tipo, nunca um palpite.
//!
//! ## O frame de leitura
//!
//! `[0x81, profile, 1]` (`getAllButtonsRaw`, `:75447`), resposta com 16 teclas de
//! 4 bytes a partir do índice 0 — o mesmo layout de `MA`/`n.slice(0, jA)`
//! (`:75283`, `:75372-75377`).
//!
//! ## Ler uma tecla só: `0x80` não existe no fio
//!
//! `Kk.GET_BUTTON = 128` está na tabela (`:73822`), mas **nenhum chunk o
//! envia**. O `getButton(profile, keyNo)` da classe `NA` é literalmente
//! `await this.getAllButtons(e)` seguido de `buttons[keyNo]`
//! (`:75347-75362`): a leitura de uma tecla é a leitura das 16, e o índice
//! escolhe a fatia. [`query_one`] e [`parse_one`] reproduzem esse caminho, e é
//! por isso que o frame de [`query_one`] começa com `0x81` e não com `0x80` —
//! montar `0x80` seria inventar um comando que o vendor não tem.
//!
//! ## Reset
//!
//! Não existe `RESET_BUTTONS`: `resetButton` reescreve o padrão da tecla
//! (`:75347`) e `resetAllButtons` faz isso para as 16 em sequência
//! (`:75487-75506`). [`reset_all`] devolve os 16 frames, um por tecla.

use crate::error::Error;
use crate::frame::Frame;
use crate::opcodes::Opcode;

/// Teclas no bloco: `kA = 16` — `re/vendor/bundle.pretty.js:75260`.
pub const KEY_COUNT: usize = 16;

/// Bytes por tecla: `AA = 4` — `re/vendor/bundle.pretty.js:75261`.
pub const KEYCODE_LEN: usize = 4;

/// Bytes do bloco inteiro: `jA = kA * AA = 64` — `:75262`.
pub const BLOCK_LEN: usize = KEY_COUNT * KEYCODE_LEN;

/// Códigos de ação do primeiro byte (`Zk`, `re/vendor/bundle.pretty.js:74096-74105`).
///
/// Só os que têm construtor em `$k` são modelados; os demais existem no enum e
/// não têm escritor no caminho do mouse.
pub mod kind {
    /// `Zk.NORMAL` — 0.
    pub const NORMAL: u8 = 0;
    /// `Zk.MOUSE_ACTION` — 1.
    pub const MOUSE_ACTION: u8 = 1;
    /// `Zk.MULTIMEDIA` — 3. Sem construtor em `$k`.
    pub const MULTIMEDIA: u8 = 3;
    /// `Zk.MACRO` — 9.
    pub const MACRO: u8 = 9;
    /// `Zk.SPECIAL` — 10. Sem construtor em `$k`.
    pub const SPECIAL: u8 = 10;
    /// `Zk.FIRE_KEY` — 11.
    pub const FIRE_KEY: u8 = 11;
    /// `Zk.LED` — 13. Sem construtor em `$k`.
    pub const LED: u8 = 13;
    /// `Zk.BLUETOOTH` — 14. Sem construtor em `$k`.
    pub const BLUETOOTH: u8 = 14;
}

/// Modos de repetição da macro (`Qk`, `re/vendor/bundle.pretty.js:74106-74110`).
pub mod macro_mode {
    /// `Qk.REPEAT` — 0.
    pub const REPEAT: u8 = 0;
    /// `Qk.ALWAYS` — 1.
    pub const ALWAYS: u8 = 1;
    /// `Qk.RELEASE` — 2.
    pub const RELEASE: u8 = 2;
}

/// Ações que o botão esquerdo usa por padrão (`DA = [1, 0, 240, 0]` — `:75256`).
pub const DEFAULT_LEFT: [u8; KEYCODE_LEN] = [kind::MOUSE_ACTION, 0, 240, 0];

/// Ação de uma tecla, no vocabulário que `$k` sabe montar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// `$k.disabled()` — `00 00 00 00`.
    Disabled,
    /// `$k.normal(code)` — `00 00 code 00`.
    Normal {
        /// Código HID de teclado.
        code: u8,
    },
    /// `$k.combination(list)` — `00 k0 k1 k2`, até três códigos.
    ///
    /// A UI recusa mais de três entradas no total, contando modificadores
    /// (`i.length > 3` → erro, `:75536-75538`).
    Combination([u8; 3]),
    /// `$k.mouseAction(code)` — `01 00 code 00`.
    MouseAction {
        /// Código da ação (240..=245 nos padrões do vendor: `FM`..`BM`,
        /// `:74066-74071`).
        code: u8,
    },
    /// `$k.macro(id, mode)` — `09 mode idLo idHi`.
    Macro {
        /// Id da macro, 16 bits little-endian nos bytes 2 e 3.
        id: u16,
        /// Modo: [`macro_mode::REPEAT`], [`macro_mode::ALWAYS`] ou
        /// [`macro_mode::RELEASE`].
        mode: u8,
    },
    /// `$k.fireKey(target, delayMs, repeat)` — `0B target delay repeat`.
    FireKey {
        /// Código alvo.
        target: u8,
        /// Intervalo em ms, 1..=255 (`Math.max(1, Math.min(255, t))`).
        delay_ms: u8,
        /// Repetições; 0 = segurar.
        repeat: u8,
    },
}

impl Action {
    /// Os quatro bytes do fio.
    pub fn encode(&self) -> [u8; KEYCODE_LEN] {
        match *self {
            Action::Disabled => [kind::NORMAL, 0, 0, 0],
            Action::Normal { code } => [kind::NORMAL, 0, code, 0],
            Action::Combination(keys) => [kind::NORMAL, keys[0], keys[1], keys[2]],
            Action::MouseAction { code } => [kind::MOUSE_ACTION, 0, code, 0],
            Action::Macro { id, mode } => [
                kind::MACRO,
                mode,
                (id & 0xFF) as u8,
                ((id >> 8) & 0xFF) as u8,
            ],
            Action::FireKey {
                target,
                delay_ms,
                repeat,
            } => [kind::FIRE_KEY, target, delay_ms.max(1), repeat],
        }
    }

    /// Lê os quatro bytes. `n === 0` é combinação ou tecla normal — o vendor
    /// não distingue: `$k.normal` põe o código no byte 2, então um único código
    /// fora do byte 1 é a mesma coisa que uma combinação de um elemento.
    pub fn decode(bytes: &[u8]) -> Result<Action, Error> {
        if bytes.len() < KEYCODE_LEN {
            return Err(Error::BodyTooShort { got: bytes.len() });
        }
        let (k0, k1, k2, k3) = (bytes[0], bytes[1], bytes[2], bytes[3]);
        let action = match k0 {
            kind::NORMAL => {
                if k1 == 0 && k2 == 0 && k3 == 0 {
                    Action::Disabled
                } else {
                    Action::Combination([k1, k2, k3])
                }
            }
            kind::MOUSE_ACTION => Action::MouseAction { code: k2 },
            kind::MACRO => Action::Macro {
                id: u16::from_le_bytes([k2, k3]),
                mode: k1,
            },
            kind::FIRE_KEY => Action::FireKey {
                target: k1,
                delay_ms: k2,
                repeat: k3,
            },
            other => {
                return Err(Error::Unsupported(match other {
                    kind::MULTIMEDIA => {
                        "tipo 3 (MULTIMEDIA) existe no enum Zk mas $k não tem construtor: os quatro bytes de uma tecla de mídia não aparecem em lugar nenhum do bundle"
                    }
                    kind::SPECIAL => {
                        "tipo 10 (SPECIAL) existe no enum Zk mas $k não tem construtor: o payload não é montado pelo caminho do mouse"
                    }
                    kind::LED => {
                        "tipo 13 (LED) existe no enum Zk mas $k não tem construtor: não há bytes de tecla de LED no bundle"
                    }
                    kind::BLUETOOTH => {
                        "tipo 14 (BLUETOOTH) existe no enum Zk mas $k não tem construtor: não há bytes de tecla de Bluetooth no bundle"
                    }
                    _ => {
                        "tipo de tecla desconhecido: $k (re/vendor/bundle.pretty.js:74110) não o monta"
                    }
                }))
            }
        };
        Ok(action)
    }
}

fn check_key(key: u8) -> Result<(), Error> {
    if key as usize >= KEY_COUNT {
        return Err(Error::KeyOutOfRange(key));
    }
    Ok(())
}

/// `SET_BUTTON` de uma tecla.
///
/// O perfil é validado como o vendor faz (`Profile must be 0-7`, `:74992`) e
/// **não** vai no frame: `setButton` só usa `keyNo` e o código
/// (`:75460-75473`).
pub fn set_key(profile: u8, key: u8, action: &Action) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    check_key(key)?;
    let code = action.encode();
    Frame::with_body(Opcode::SetButton, &[key, 0, 0, 0, 0, 0], &code)
}

/// `GET_ALL_BUTTONS`: `[0x81, profile, 1]` — `:75530-75545`.
pub fn query_all(profile: u8) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    Frame::command(Opcode::GetAllButtons, &[profile, 1])
}

/// Lê as 16 teclas da resposta de `GET_ALL_BUTTONS`.
///
/// O vendor fatia `data[0..64]` em 16 grupos de 4 e **não** descarta cabeçalho:
/// `n = t.data.slice(0, jA)` e depois `n.slice(t * 4, t * 4 + 4)`
/// (`re/vendor/bundle.pretty.js:75271-75277`). Essa é a única leitura possível:
/// 16 × 4 = 64 ocupa o relatório inteiro, e o corpo depois do cabeçalho
/// (índices 8..64) tem só 56 bytes, onde cabem 14 teclas. O `MA` do vendor
/// (`:75264-75269`) trata `[0x81, perfil, 0…]` como eco obsoleto do pedido —
/// ou seja, o eco e o bloco de teclas ocupam a mesma região, um ou outro.
pub fn parse_all(report: &[u8]) -> Result<[Action; KEY_COUNT], Error> {
    if report.len() < BLOCK_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    let mut out = [Action::Disabled; KEY_COUNT];
    for (i, slot) in out.iter_mut().enumerate() {
        let at = i * KEYCODE_LEN;
        *slot = Action::decode(&report[at..at + KEYCODE_LEN])?;
    }
    Ok(out)
}

/// Leitura de **uma** tecla: o frame é o de `GET_ALL_BUTTONS`.
///
/// O vendor não tem um pedido de tecla única no fio. `getButton(profile,
/// keyNo)` (`re/vendor/bundle.pretty.js:75347-75362`) chama `getAllButtons` e
/// devolve `buttons[keyNo]`; o `0x80` de `Kk` nunca é enviado. Este builder
/// reproduce o caminho real — inclusive o `[0x81, profile, 1]` do
/// [`query_all`] — e valida a tecla em 0..=15 antes, como
/// `validateKeyNo` (`:75379-75386`).
pub fn query_one(profile: u8, key: u8) -> Result<Frame, Error> {
    if profile > 7 {
        return Err(Error::ProfileOutOfRange(profile));
    }
    check_key(key)?;
    query_all(profile)
}

/// Extrai a tecla `key` de uma resposta de `GET_ALL_BUTTONS`.
///
/// Mesma fatia do vendor — `n.slice(key * 4, key * 4 + 4)`
/// (`:75372-75377`) — sobre os 64 bytes do relatório, com o índice conferido
/// antes de fatiar.
pub fn parse_one(report: &[u8], key: u8) -> Result<Action, Error> {
    check_key(key)?;
    let at = key as usize * KEYCODE_LEN;
    if report.len() < at + KEYCODE_LEN {
        return Err(Error::ReportLength(report.len()));
    }
    Action::decode(&report[at..at + KEYCODE_LEN])
}

/// `true` quando o relatório é o eco do pedido, não o bloco de teclas.
///
/// É o teste de `MA` (`re/vendor/bundle.pretty.js:75283-75288`): `[0]` é o
/// opcode, `[1]` é o perfil pedido e todo o resto é zero. O vendor reenvia o
/// pedido nesse caso (`:75364-75370`).
pub fn is_stale_echo(report: &[u8], profile: u8) -> bool {
    report.len() >= BLOCK_LEN
        && report[0] == Opcode::GetAllButtons.wire()
        && report[1] == profile
        && report[2..BLOCK_LEN].iter().all(|b| *b == 0)
}

/// `resetAllButtons` como lista de frames: um `SET_BUTTON` por tecla com o
/// padrão do modelo.
///
/// O vendor não tem um comando de reset de teclas: ele percorre as 16 e chama
/// `resetButton` (`:75502-75526`), que reescreve o `defaultKeymap`
/// (`:75487-75496`). Aqui a mesma coisa, sem abrir HID.
pub fn reset_all(
    profile: u8,
    defaults: &[[u8; KEYCODE_LEN]; KEY_COUNT],
) -> Result<Vec<Frame>, Error> {
    let mut out = Vec::with_capacity(KEY_COUNT);
    for (key, code) in defaults.iter().enumerate() {
        out.push(set_key(profile, key as u8, &Action::decode(code)?)?);
    }
    Ok(out)
}

/// `resetButton` de uma tecla só (`:75487-75496`).
pub fn reset_key(profile: u8, key: u8, default: &[u8; KEYCODE_LEN]) -> Result<Frame, Error> {
    set_key(profile, key, &Action::decode(default)?)
}
