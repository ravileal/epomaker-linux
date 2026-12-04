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
//!
//! ## A tela 改键设置: funções de botão
//!
//! A aba de remapeamento do vendor (`Mouse_改键设置`, exportado em
//! `re/vendor/app_v4/resources/app/dist/js/57ab9305.js:120`) oferece dois
//! vocabulários. O primeiro é a lista de botões/atalhos de mouse `_e`
//! (`57ab9305.js:1`): 鼠标左键, 鼠标右键, 滚轮向上, 滚轮向下,
//! 鼠标滚轮点击, 鼠标前进, 鼠标后退, 鼠标Dpi, DPI加, DPI减, 我的电脑,
//! Print Screen, WIN_D, AI Assistant, 切换灯光模式. O segundo é o painel
//! `功能` (`57ab9305.js:92`): fn, 上一曲, 下一曲, 停止, 静音, 音量加,
//! 音量减, 播放器, 计算器, 邮件, 我的电脑, 搜索, 主页, 亮度加, 亮度减,
//! 刷新, 放大, 缩小, dpi+, dpi-, dpi_loop, Profile加, Profile减,
//! profile_loop (mais 倒计时 e 枪械切换 quando o modelo declara), ao lado do
//! bloco 禁用按键.
//!
//! Quem traduz função → quatro bytes é o keymapper `rN`
//! (`re/vendor/bundle.pretty.js:80451-80575`); o inverso é `eN`
//! (`:80345-80407`). A tabela (os bytes são os do corpo de `SET_BUTTON`):
//!
//! | função | bytes | evidência |
//! |---|---|---|
//! | desabilitar (`noFunc`) | `00 00 00 00` | `:80458-80460` |
//! | esquerdo (`leftClick`) | `01 00 F0 00` | `:80464-80466` |
//! | direito (`rightClick`) | `01 00 F1 00` | `:80468-80470` |
//! | meio (`middleClick`) | `01 00 F2 00` | `:80472-80474` |
//! | voltar (`backward`) | `01 00 F3 00` | `:80476-80478` |
//! | avançar (`forward`) | `01 00 F4 00` | `:80480-80482` |
//! | roda para cima (`upScroll`) | `01 00 F5 01` | `:80484-80486` |
//! | roda para baixo (`downScroll`) | `01 00 F5 FF` | `:80488-80490` |
//! | DPI ciclo (`dpiLoop`) | `14 00 00 00` | `:80492-80494` |
//! | DPI + (`dpiPlus`) | `14 00 01 00` | `:80496-80498` |
//! | DPI − (`dpiLess`) | `14 00 02 00` | `:80500-80502` |
//! | perfil ciclo (`profileLoop`) | `08 00 03 00` | `:80504-80506` |
//! | perfil + (`profilePlus`) | `08 00 01 00` | `:80508-80510` |
//! | perfil − (`profileLess`) | `08 00 02 00` | `:80512-80514` |
//! | macro (`macroKey`) | `09 modo idLo idHi` | `:80516-80540` |
//! | atalho (`combineKey`, ≤3 códigos) | `00 k0 k1 k2` | `:80542-80563` |
//! | mídia (`HM`) | `03 00 lo hi` | `:80368-80370`, `:80567-80572` |
//! | código de sistema cru | `FF 00 lo hi` | `:80567-80569` |
//!
//! Note a assimetria do próprio vendor: o ciclo de DPI grava subcódigo 0 e o
//! ciclo de perfil grava 3 (`:80494` vs `:80506`), enquanto a leitura trata
//! "1 = mais, 2 = menos, resto = ciclo" (`:80360-80366`). Os bytes são copiados
//! como estão, sem "corrigir" o fornecedor.
//!
//! ## O grupo 22: recuo por arma e troca de arma
//!
//! `22` (0x16) não está em `Zk` (`re/vendor/bundle.pretty.js:74096`) nem em
//! `PM` (`:80259`): é do keymapper novo, e três famílias dividem o primeiro
//! byte — recuo, SnapKey e troca de arma:
//!
//! | função | bytes | evidência |
//! |---|---|---|
//! | 压枪 / 灵敏 (recuo da arma N) | `16 04 N 00` | `index.beauty.js:98927` |
//! | 开关压枪（持续） (arma N) | `16 06 N 00` | `index.beauty.js:98927` |
//! | 开关压枪（切换） (arma N) | `16 07 N 00` | `index.beauty.js:98927` |
//! | 枪械切换加 | `16 01 00 00` | `index.beauty.js:10404` |
//! | 枪械切换减 | `16 02 00 00` | `index.beauty.js:10405` |
//! | 枪械切换（循环） | `16 03 00 00` | `index.beauty.js:10406` |
//!
//! O recuo **não** aponta para id de macro: o byte 2 é o índice da arma
//! (`gunIndex`, 0..=15) e o byte 1 o método —
//! `i = [22, method === "normal" ? 4 : method === "switch_keep" ? 6 : 7,
//! t.gunIndex, 0]` (`index.beauty.js:98927`). A leitura reconhece só
//! `s[1]` 4/6/7 (`index.beauty.js:98821`); fora disso o mesmo `22` cai em
//! `ConfigSnap` (`index.beauty.js:98830`). Ou seja: **o fabricante não
//! distingue troca de arma de SnapKey na volta** — `16 01 00 00` volta como
//! SnapKey número 1. Os bytes são idênticos; o nome é que não sobrevive.
//!
//! A tabela antiga de funções (`Bk`, `index.beauty.js:10401`) também tem
//! `压枪: [22, 5, 0, 0]` — método 5, que o decodificador **não** trata como
//! recuo. Esse caminho (a lista "功能") grava a arma 0 fixa; o caminho com arma
//! é o `ConfigControlRecoil` acima. [`ButtonFunction::decode`] devolve
//! `16 05 ..` como [`ButtonFunction::Raw`], sem fingir que é recuo.
//!
//! ## Por que uma camada separada de [`Action`]
//!
//! `Action` reproduz `$k` (`:74110`): só 0/1/9/11, e `decode` recusa o resto
//! como `Error::Unsupported`. O keymapper da tela é mais largo — tem 3 (mídia),
//! 8 (perfil), 20 (DPI) e 255 (sistema) — e é ele que a escrita da tela usa.
//! [`ButtonFunction`] modela esse vocabulário inteiro, e qualquer código que
//! nem `rN`/`eN` descrevem fica em [`ButtonFunction::Raw`], byte a byte: a
//! leitura do mapa nunca "adivinha" nem perde o que estava gravado.
//!
//! ## O alvo da tecla de tiro: teclado e mouse, até a roda
//!
//! A tecla de tiro guarda o alvo no byte 1 do corpo
//! (`$k.fireKey`, `re/vendor/bundle.pretty.js:74125`), e o campo que a tela
//! usa para montar a lista de alvos é `targetKeyTypes`: em todos os modelos
//! de mouse do bundle ele é `[H.NORMAL, H.EXTENDED, H.MOUSE]`
//! (`:72580`, `:72867`, `:73131`, `:73386`, `:73644`, `:81951`, `:148119`).
//! O seletor filtra a tabela de teclas por esses tipos e lê `tableCode`
//! (`:149578-149585`); ao escolher, grava `bytes[2]` da entrada escolhida no
//! alvo (`:149601-149604`).
//!
//! As entradas `H.MOUSE` da tabela são exatamente sete, com
//! `bytes = [1, 0, 240..245, arg]` (`:40051-40089`):
//!
//! | tecla | bytes | alvo |
//! |---|---|---|
//! | Mouse Left | `01 00 F0 00` | `F0` |
//! | Mouse Right | `01 00 F1 00` | `F1` |
//! | Mouse Middle | `01 00 F2 00` | `F2` |
//! | Mouse Back | `01 00 F3 00` | `F3` |
//! | Mouse Forward | `01 00 F4 00` | `F4` |
//! | Mouse Scroll Up | `01 00 F5 01` | `F5` |
//! | Mouse Scroll Down | `01 00 F5 FF` | `F5` |
//!
//! Ou seja: **voltar, avançar e roda são alvos oferecidos pela própria tela**
//! (`F3`, `F4`, `F5`) — o topo da faixa é `0xF5`, e não `0xF2`. O `0xF6` não
//! aparece em `H.MOUSE` nenhum do bundle (`Mouse Scroll Left`/`Right` só
//! existem na enumeração de códigos de `:28087`, fora da tabela de alvos).
//!
//! A volta confirma os três: `decodeAction` devolve `target: e[1]` sem faixa
//! nenhuma (`:75431-75436`), e a tela rotula o alvo procurando a entrada cujo
//! `bytes[2]` bate (`:149586-149590`) — logo `0B F3 ..` é lido como
//! `Mouse Back`, não como valor inválido.
//!
//! O único ponto que diz o contrário é o guarda de escrita da família `NA`,
//! `if (r < 4 || r > 242) throw` (`:75538`, repetido em `:74403`): ele é
//! **mais estreito que o seletor que alimenta** (a própria tela oferece `F3`
//! e depois vê o erro) e não existe na família antiga, que grava
//! `value: [11, s, 间隔, 次数]` com `s = Fn[选中的鼠标按键][2]`
//! (`re/analysis/js/index.beauty.js:89753-89766`), onde
//! `Fn[Back] = [1,0,243,0]`, `Fn[Forward] = [1,0,244,0]` e
//! `Fn[SCROLLUP] = [1,0,245,1]` (`:10522-10549`). O fio é o mesmo
//! `[11, alvo, intervalo, repetições]`; o que a família nova recusa por
//! engano, a antiga grava.
//!
//! Por isso este codec aceita [`FIRE_TARGET_MIN`]`..=`[`FIRE_TARGET_MAX`]
//! (`0x04..=0xF5`) em [`parse_function`], e segue recusando fora disso com
//! [`RemapError::FireKeyOutOfRange`]. Nota de leitura: no botão de mouse a
//! direção da roda mora no byte 3 (`01 00 F5 01` sobe, `01 00 F5 FF` desce),
//! mas na tecla de tiro o byte 3 é a contagem de repetições — um alvo `F5`
//! não carrega a direção, e os bytes são preservados como o usuário os deu.
//!
//! ## SET_ALL_BUTTONS: o bloco inteiro são 16 frames
//!
//! Nesta classe (`NA`, `:75290`) `setAllButtons` **não** monta um frame
//! `0x01`: ela valida os 64 bytes e chama `setButton` dezesseis vezes
//! (`:75467-75485`). O `0x01` de um frame só existe na outra família
//! (`CommonMSCH585`, duas páginas de 56 bytes, `960b540a.js@2352`, já em
//! [`crate::mouse_basic::set_all_buttons`]). [`set_all_buttons`] devolve os 16
//! `SET_BUTTON`, que é o que este caminho estabelece.

use crate::error::Error;
use crate::frame::Frame;
use crate::opcodes::Opcode;

/// Teclas no bloco: `kA = 16` — `re/vendor/bundle.pretty.js:75260`.
pub const KEY_COUNT: usize = 16;

/// Bytes por tecla: `AA = 4` — `re/vendor/bundle.pretty.js:75261`.
pub const KEYCODE_LEN: usize = 4;

/// Bytes do bloco inteiro: `jA = kA * AA = 64` — `:75262`.
pub const BLOCK_LEN: usize = KEY_COUNT * KEYCODE_LEN;

/// Menor alvo aceito pela tecla de tiro: `0x04` (`re/vendor/bundle.pretty.js:75538`).
pub const FIRE_TARGET_MIN: u8 = 0x04;

/// Maior alvo aceito pela tecla de tiro: `0xF5` — a roda.
///
/// O seletor da tela monta os alvos de `targetKeyTypes: [NORMAL, EXTENDED,
/// MOUSE]` (`:72580`) e as entradas de mouse vão de `F0` a `F5`
/// (`Mouse Back` = `F3`, `Mouse Forward` = `F4`, roda = `F5`,
/// `:40069-40089`). `F6` não é alvo em nenhum modelo.
pub const FIRE_TARGET_MAX: u8 = 0xF5;

/// Códigos de ação do primeiro byte (`Zk`, `re/vendor/bundle.pretty.js:74096-74105`).
///
/// Só os que têm construtor em `$k` são modelados; os demais existem no enum e
/// não têm escritor no caminho do mouse.
pub mod kind {
    /// `Zk.NORMAL` — 0.
    pub const NORMAL: u8 = 0;
    /// `Zk.MOUSE_ACTION` — 1.
    pub const MOUSE_ACTION: u8 = 1;
    /// `Zk.MULTIMEDIA` — 3. Sem construtor em `$k`, mas o keymapper da tela
    /// (`rN`, `re/vendor/bundle.pretty.js:80567-80572`) monta `[3, 0, lo, hi]`.
    pub const MULTIMEDIA: u8 = 3;
    /// `PM.PROFILE` — 8 (`re/vendor/bundle.pretty.js:80261`). Sem construtor em
    /// `$k`; só existe em `rN` (`:80504-80514`).
    pub const PROFILE: u8 = 8;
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
    /// `PM.DPI` — 20 (`re/vendor/bundle.pretty.js:80261`). Sem construtor em
    /// `$k`; só existe em `rN` (`:80492-80502`).
    pub const DPI: u8 = 20;
    /// Grupo 22 dos keymappers novos: recuo (`04`/`06`/`07`), troca de arma
    /// (`01`/`02`/`03`) e SnapKey (`index.beauty.js:98821-98840`,
    /// `:98926-98929`). Não está em `Zk` nem em `PM`.
    pub const ADVANCED: u8 = 22;
    /// O `default:` de `rN` (`:80567-80569`) grava código de sistema cru neste
    /// primeiro byte.
    pub const SYSTEM: u8 = 255;
}

/// Método do recuo por arma (byte 1 do grupo 22).
///
/// Os três vêm do `ConfigControlRecoil`:
/// `i = [22, method === "normal" ? 4 : method === "switch_keep" ? 6 : 7,
/// t.gunIndex, 0]` (`re/analysis/js/index.beauty.js:98927`). Os rótulos em
/// chinês e inglês são os da tela (`57ab9305.js` — 灵敏 / 开关（持续） /
/// 开关（切换）; `5789724e.js` — "Sensitive" / "Switch (Hold)" /
/// "Switch (Toggle)").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoilMethod {
    /// 压枪 / 灵敏 — byte 1 = 4.
    Sensitive,
    /// 开关压枪（持续） — byte 1 = 6.
    Hold,
    /// 开关压枪（切换） — byte 1 = 7.
    Toggle,
}

impl RecoilMethod {
    /// O byte 1 do grupo 22.
    pub fn code(self) -> u8 {
        match self {
            RecoilMethod::Sensitive => 4,
            RecoilMethod::Hold => 6,
            RecoilMethod::Toggle => 7,
        }
    }

    /// Inverso de [`RecoilMethod::code`]; só 4/6/7 são recuo
    /// (`index.beauty.js:98821`).
    pub fn from_code(code: u8) -> Option<RecoilMethod> {
        match code {
            4 => Some(RecoilMethod::Sensitive),
            6 => Some(RecoilMethod::Hold),
            7 => Some(RecoilMethod::Toggle),
            _ => None,
        }
    }

    /// Rótulo em português para o relatório do CLI.
    pub fn label(self) -> &'static str {
        match self {
            RecoilMethod::Sensitive => "recuo (sensível)",
            RecoilMethod::Hold => "recuo (segurar)",
            RecoilMethod::Toggle => "recuo (alternar)",
        }
    }
}

/// Direção da troca de arma (byte 1 do grupo 22, valores 1/2/3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GunStep {
    /// 枪械切换加 — byte 1 = 1 (`index.beauty.js:10404`).
    Plus,
    /// 枪械切换减 — byte 1 = 2 (`index.beauty.js:10405`).
    Minus,
    /// 枪械切换（循环） — byte 1 = 3 (`index.beauty.js:10406`).
    Cycle,
}

impl GunStep {
    /// O byte 1 do grupo 22.
    pub fn code(self) -> u8 {
        match self {
            GunStep::Plus => 1,
            GunStep::Minus => 2,
            GunStep::Cycle => 3,
        }
    }

    /// Inverso de [`GunStep::code`].
    pub fn from_code(code: u8) -> Option<GunStep> {
        match code {
            1 => Some(GunStep::Plus),
            2 => Some(GunStep::Minus),
            3 => Some(GunStep::Cycle),
            _ => None,
        }
    }

    /// Rótulo em português.
    pub fn label(self) -> &'static str {
        match self {
            GunStep::Plus => "+",
            GunStep::Minus => "−",
            GunStep::Cycle => "(ciclo)",
        }
    }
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

// ---------------------------------------------------------------------------
// Remapeamento da tela 改键设置
// ---------------------------------------------------------------------------

/// Falha ao montar ou ler um remapeamento de botão.
///
/// O erro de função desconhecida é tipado e carrega o texto que o usuário
/// digitou: nada é arredondado para "desabilitado" nem para a função vizinha.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemapError {
    /// O índice do botão é 0..=15 (`validateKeyNo`, `:75552`).
    #[error("botão {0} fora de 0..=15")]
    ButtonOutOfRange(u8),
    /// O perfil é 0..=7 (`validateProfile`, `:75547`).
    #[error("perfil {0} fora de 0..=7")]
    ProfileOutOfRange(u8),
    /// A função não está na tabela do vendor (`rN`, `:80451-80575`).
    #[error("função de botão desconhecida: {0:?}; veja `epomaker mouse remap --help`")]
    UnknownFunction(String),
    /// Um código HID 0 é "vazio" no fio (`$k.normal(0)` = desabilitado).
    #[error("código de tecla {0} fora de 1..=255")]
    KeyCodeOutOfRange(u32),
    /// A UI e o keymapper recusam mais de três códigos
    /// (`combination supports up to 3 entries`, `:75521`).
    #[error("atalho com mais de 3 códigos: o vendor recusa (bundle.pretty.js:75521)")]
    ShortcutTooLong(usize),
    /// Menos de um código diferente de zero.
    #[error("atalho vazio: informe ao menos um código diferente de zero")]
    EmptyShortcut,
    /// Modo de macro 0..=2 (`Qk`, `:74106-74110`).
    #[error("modo de macro {0} fora de 0..=2 (repeat, always, release)")]
    MacroModeOutOfRange(u8),
    /// Alvo da tecla de tiro 0x04..=0xF5.
    ///
    /// O topo é a roda: `targetKeyTypes` inclui `H.MOUSE` e a tabela oferece
    /// `F3` (Mouse Back), `F4` (Mouse Forward) e `F5` (roda)
    /// (`re/vendor/bundle.pretty.js:40069-40089`). O guarda `> 242` de
    /// `setFireKey` (`:75538`) é mais estreito que o próprio seletor.
    #[error("alvo da tecla de tiro {0} fora de 0x04..=0xF5 (voltar/avançar/roda são 0xF3..=0xF5)")]
    FireKeyOutOfRange(u32),
    /// A arma do recuo é 0..=15 (`maxGun = 16`,
    /// `re/analysis/js/index.beauty.js:101347`).
    #[error("arma de recuo {0} fora de 0..=15")]
    RecoilGunOutOfRange(u8),
    /// Campo numérico que não é número.
    #[error("campo {field}: {text:?} não é um número")]
    BadNumber {
        /// Nome do campo.
        field: &'static str,
        /// Texto recebido.
        text: String,
    },
    /// Relatório menor que o bloco de 16 × 4.
    #[error("relatório de {0} bytes não tem as 16 teclas (64 bytes)")]
    ReportLength(usize),
    /// Falha do próprio framing CH585.
    #[error("codec CH585: {0}")]
    Codec(#[from] Error),
}

/// Uma função de botão da tela 改键设置, no vocabulário de `rN`
/// (`re/vendor/bundle.pretty.js:80451`).
///
/// Cada variante é um caso do `switch` do vendor; [`ButtonFunction::Raw`]
/// guarda o que nenhum dos dois keymappers descreve, para o mapa poder ser lido
/// e reescrito sem perda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonFunction {
    /// 鼠标左键 — `01 00 F0 00` (`:80466`).
    Left,
    /// 鼠标右键 — `01 00 F1 00` (`:80470`).
    Right,
    /// 鼠标滚轮点击 (meio) — `01 00 F2 00` (`:80474`).
    Middle,
    /// 鼠标后退 — `01 00 F3 00` (`:80478`).
    Back,
    /// 鼠标前进 — `01 00 F4 00` (`:80482`).
    Forward,
    /// 滚轮向上 — `01 00 F5 01` (`:80486`).
    ScrollUp,
    /// 滚轮向下 — `01 00 F5 FF` (`:80490`).
    ScrollDown,
    /// dpi_loop — `14 00 00 00` (`:80494`).
    DpiCycle,
    /// DPI加 / dpi+ — `14 00 01 00` (`:80498`).
    DpiUp,
    /// DPI减 / dpi- — `14 00 02 00` (`:80502`).
    DpiDown,
    /// profile_loop — `08 00 03 00` (`:80506`).
    ProfileCycle,
    /// Profile加 — `08 00 01 00` (`:80510`).
    ProfileUp,
    /// Profile减 — `08 00 02 00` (`:80514`).
    ProfileDown,
    /// 禁用按键 (`noFunc`) — `00 00 00 00` (`:80460`).
    Disabled,
    /// Tecla de teclado comum — `00 00 code 00` (`:80542-80563`).
    Key {
        /// Código HID, 1..=255.
        code: u8,
    },
    /// 组合键: até três códigos, zero à direita — `00 k0 k1 k2` (`:80542-80563`).
    Shortcut([u8; KEYCODE_LEN - 1]),
    /// Macro — `09 modo idLo idHi` (`:80516-80540`).
    Macro {
        /// Id de 16 bits, little-endian nos bytes 2 e 3.
        id: u16,
        /// [`macro_mode::REPEAT`], [`macro_mode::ALWAYS`] ou
        /// [`macro_mode::RELEASE`].
        mode: u8,
    },
    /// 上一曲/下一曲/静音/... (`HM`, `:80368-80370`) — `03 00 lo hi`.
    Media {
        /// Código de mídia de 16 bits, little-endian nos bytes 2 e 3.
        code: u16,
    },
    /// Código de sistema cru — `FF 00 lo hi` (`:80567-80569`).
    System {
        /// Código de 16 bits, little-endian nos bytes 2 e 3.
        code: u16,
    },
    /// 火力键 — `0B alvo intervalo repetições` (`:75541`, `$k.fireKey`).
    FireKey {
        /// Código alvo, 0x04..=0xF5 — teclas 0x04..=0xEF, botões de mouse
        /// 0xF0..=0xF2, voltar/avançar/roda 0xF3..=0xF5.
        target: u8,
        /// Intervalo em ms, 1..=255.
        delay_ms: u8,
        /// Repetições; 0 = segurar.
        repeat: u8,
    },
    /// 压枪 por arma — `16 método arma 00` (`index.beauty.js:98927`).
    ///
    /// O byte 2 é o índice da arma, não um id de macro: a tabela de recuo tem
    /// 16 slots e é gravada por `0x09` (ver [`crate::recoil`]).
    Recoil {
        /// Slot da arma, 0..=15.
        gun: u8,
        /// Método (灵敏度 / 持续 / 切换).
        method: RecoilMethod,
    },
    /// 枪械切换 — `16 01|02|03 00 00` (`index.beauty.js:10404-10406`).
    ///
    /// O vendor lê estes bytes de volta como SnapKey (mesmo primeiro byte `22`),
    /// então o nome só existe na escrita; os bytes são preservados.
    GunSwitch {
        /// Direção da troca.
        step: GunStep,
    },
    /// Ação de mouse fora de 240..=245 — preservada byte a byte (o padrão de
    /// fábrica tem `F9`, `:kick`, `01 00 F9 01`).
    OtherMouse {
        /// Código do byte 2.
        code: u8,
        /// Byte 3 (press/release).
        arg: u8,
    },
    /// Qualquer código que `rN`/`eN` não descrevem (p.ex. tipo 10 SPECIAL, que
    /// aparece na matriz padrão). Guardado como veio.
    Raw([u8; KEYCODE_LEN]),
}

impl ButtonFunction {
    /// Os quatro bytes que vão no corpo de `SET_BUTTON`.
    pub fn encode(&self) -> [u8; KEYCODE_LEN] {
        match *self {
            ButtonFunction::Left => [kind::MOUSE_ACTION, 0, 240, 0],
            ButtonFunction::Right => [kind::MOUSE_ACTION, 0, 241, 0],
            ButtonFunction::Middle => [kind::MOUSE_ACTION, 0, 242, 0],
            ButtonFunction::Back => [kind::MOUSE_ACTION, 0, 243, 0],
            ButtonFunction::Forward => [kind::MOUSE_ACTION, 0, 244, 0],
            ButtonFunction::ScrollUp => [kind::MOUSE_ACTION, 0, 245, 1],
            ButtonFunction::ScrollDown => [kind::MOUSE_ACTION, 0, 245, 255],
            ButtonFunction::DpiCycle => [kind::DPI, 0, 0, 0],
            ButtonFunction::DpiUp => [kind::DPI, 0, 1, 0],
            ButtonFunction::DpiDown => [kind::DPI, 0, 2, 0],
            ButtonFunction::ProfileCycle => [kind::PROFILE, 0, 3, 0],
            ButtonFunction::ProfileUp => [kind::PROFILE, 0, 1, 0],
            ButtonFunction::ProfileDown => [kind::PROFILE, 0, 2, 0],
            ButtonFunction::Disabled => [kind::NORMAL, 0, 0, 0],
            ButtonFunction::Key { code } => [kind::NORMAL, 0, code, 0],
            ButtonFunction::Shortcut(keys) => [kind::NORMAL, keys[0], keys[1], keys[2]],
            ButtonFunction::Macro { id, mode } => [
                kind::MACRO,
                mode,
                (id & 0xFF) as u8,
                ((id >> 8) & 0xFF) as u8,
            ],
            ButtonFunction::Media { code } => [
                kind::MULTIMEDIA,
                0,
                (code & 0xFF) as u8,
                ((code >> 8) & 0xFF) as u8,
            ],
            ButtonFunction::System { code } => [
                kind::SYSTEM,
                0,
                (code & 0xFF) as u8,
                ((code >> 8) & 0xFF) as u8,
            ],
            ButtonFunction::FireKey {
                target,
                delay_ms,
                repeat,
            } => [kind::FIRE_KEY, target, delay_ms.max(1), repeat],
            ButtonFunction::Recoil { gun, method } => {
                [kind::ADVANCED, method.code(), gun, 0]
            }
            ButtonFunction::GunSwitch { step } => [kind::ADVANCED, step.code(), 0, 0],
            ButtonFunction::OtherMouse { code, arg } => [kind::MOUSE_ACTION, 0, code, arg],
            ButtonFunction::Raw(bytes) => bytes,
        }
    }

    /// O inverso de [`ButtonFunction::encode`], como `eN` (`:80345-80407`).
    ///
    /// Nunca falha: o que a tabela não descreve volta em
    /// [`ButtonFunction::Raw`], não como erro e não como palpite.
    pub fn decode(bytes: &[u8; KEYCODE_LEN]) -> ButtonFunction {
        let [k0, k1, k2, k3] = *bytes;
        match k0 {
            kind::NORMAL => {
                if k1 == 0 && k2 == 0 && k3 == 0 {
                    ButtonFunction::Disabled
                } else if k1 == 0 && k3 == 0 {
                    // `$k.normal(code)` e uma combinação de um só código têm
                    // os mesmos bytes; o vendor chama isso de tecla única.
                    ButtonFunction::Key { code: k2 }
                } else {
                    ButtonFunction::Shortcut([k1, k2, k3])
                }
            }
            kind::MOUSE_ACTION => match k2 {
                240 => ButtonFunction::Left,
                241 => ButtonFunction::Right,
                242 => ButtonFunction::Middle,
                243 => ButtonFunction::Back,
                244 => ButtonFunction::Forward,
                245 if k3 == 255 => ButtonFunction::ScrollDown,
                245 => ButtonFunction::ScrollUp,
                code => ButtonFunction::OtherMouse { code, arg: k3 },
            },
            kind::DPI => match k2 {
                1 => ButtonFunction::DpiUp,
                2 => ButtonFunction::DpiDown,
                _ => ButtonFunction::DpiCycle,
            },
            kind::PROFILE => match k2 {
                1 => ButtonFunction::ProfileUp,
                2 => ButtonFunction::ProfileDown,
                _ => ButtonFunction::ProfileCycle,
            },
            kind::MACRO => ButtonFunction::Macro {
                id: u16::from_le_bytes([k2, k3]),
                mode: k1,
            },
            kind::FIRE_KEY => ButtonFunction::FireKey {
                target: k1,
                delay_ms: k2,
                repeat: k3,
            },
            kind::MULTIMEDIA => ButtonFunction::Media {
                code: u16::from_le_bytes([k2, k3]),
            },
            kind::SYSTEM => ButtonFunction::System {
                code: u16::from_le_bytes([k2, k3]),
            },
            kind::ADVANCED => {
                // Recuo primeiro, como o vendor (`index.beauty.js:98821`):
                // `s[0] === 22 && (s[1] === 4 || s[1] === 6 || s[1] === 7)`.
                if let Some(method) = RecoilMethod::from_code(k1) {
                    // O vendor ignora o byte 3; aqui ele só vale zero para não
                    // perder um byte que o vendor nunca escreve.
                    if k3 == 0 && k2 < crate::recoil::GUN_SLOTS {
                        ButtonFunction::Recoil { gun: k2, method }
                    } else {
                        ButtonFunction::Raw(*bytes)
                    }
                } else if k3 == 0 && k2 == 0 {
                    // `16 01|02|03 00 00` — 枪械切换 (`index.beauty.js:10404`).
                    match GunStep::from_code(k1) {
                        Some(step) => ButtonFunction::GunSwitch { step },
                        None => ButtonFunction::Raw(*bytes),
                    }
                } else {
                    // SnapKey (`22 grupo código 00`, `index.beauty.js:98830`).
                    ButtonFunction::Raw(*bytes)
                }
            }
            _ => ButtonFunction::Raw(*bytes),
        }
    }

    /// O nome da função em português, como o relatório do CLI a imprime.
    pub fn label(&self) -> String {
        match *self {
            ButtonFunction::Left => "botão esquerdo".to_string(),
            ButtonFunction::Right => "botão direito".to_string(),
            ButtonFunction::Middle => "botão do meio".to_string(),
            ButtonFunction::Back => "voltar".to_string(),
            ButtonFunction::Forward => "avançar".to_string(),
            ButtonFunction::ScrollUp => "roda para cima".to_string(),
            ButtonFunction::ScrollDown => "roda para baixo".to_string(),
            ButtonFunction::DpiCycle => "DPI (ciclo)".to_string(),
            ButtonFunction::DpiUp => "DPI +".to_string(),
            ButtonFunction::DpiDown => "DPI −".to_string(),
            ButtonFunction::ProfileCycle => "perfil (ciclo)".to_string(),
            ButtonFunction::ProfileUp => "perfil +".to_string(),
            ButtonFunction::ProfileDown => "perfil −".to_string(),
            ButtonFunction::Disabled => "desabilitado".to_string(),
            ButtonFunction::Key { code } => format!("tecla 0x{code:02X}"),
            ButtonFunction::Shortcut(keys) => format!(
                "atalho {}",
                keys.iter()
                    .filter(|code| **code != 0)
                    .map(|code| format!("0x{code:02X}"))
                    .collect::<Vec<_>>()
                    .join("+")
            ),
            ButtonFunction::Macro { id, mode } => format!("macro {id} (modo {mode})"),
            ButtonFunction::Media { code } => format!("mídia 0x{code:04X}"),
            ButtonFunction::System { code } => format!("sistema 0x{code:04X}"),
            ButtonFunction::FireKey {
                target,
                delay_ms,
                repeat,
            } => format!("tecla de tiro 0x{target:02X} ({delay_ms} ms × {repeat})"),
            ButtonFunction::Recoil { gun, method } => {
                format!("{} da arma {}", method.label(), gun + 1)
            }
            ButtonFunction::GunSwitch { step } => format!("troca de arma {}", step.label()),
            ButtonFunction::OtherMouse { code, arg } => {
                format!("ação de mouse 0x{code:02X}/{arg}")
            }
            ButtonFunction::Raw(bytes) => format!(
                "não mapeada ({})",
                bytes
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        }
    }
}

fn check_button(key: u8) -> Result<(), RemapError> {
    if key as usize >= KEY_COUNT {
        return Err(RemapError::ButtonOutOfRange(key));
    }
    Ok(())
}

/// Função de botão a partir do texto da CLI (`forward`, `dpi+`, `macro:3`,
/// `shortcut:0xE0,0x04`, `key:0x05`, `fire:0x05:50:3`, ...).
///
/// O que não está na tabela é [`RemapError::UnknownFunction`] com o texto
/// original — nunca a função vizinha.
pub fn parse_function(text: &str) -> Result<ButtonFunction, RemapError> {
    let raw = text.trim();
    let lower = raw.to_ascii_lowercase();
    let (head, tail) = match lower.split_once(':').or_else(|| lower.split_once('=')) {
        Some((head, tail)) => (head, Some(tail)),
        None => (lower.as_str(), None),
    };
    match head {
        "left" | "esquerdo" | "botao-esquerdo" | "botão esquerdo" | "botao esquerdo"
        | "mouse-left" => Ok(ButtonFunction::Left),
        "right" | "direito" | "botao-direito" | "botão direito" | "botao direito"
        | "mouse-right" => Ok(ButtonFunction::Right),
        "middle" | "meio" | "botão do meio" | "botao do meio" | "scroll-click"
        | "mouse-middle" => Ok(ButtonFunction::Middle),
        "back" | "voltar" | "mouse-back" => Ok(ButtonFunction::Back),
        "forward" | "avancar" | "avanc" | "avançar" | "mouse-forward" => {
            Ok(ButtonFunction::Forward)
        }
        "scroll-up" | "roda-cima" | "roda-para-cima" => Ok(ButtonFunction::ScrollUp),
        "scroll-down" | "roda-baixo" | "roda-para-baixo" => Ok(ButtonFunction::ScrollDown),
        "dpi" | "dpi-loop" | "dpi_loop" | "dpi-cycle" => Ok(ButtonFunction::DpiCycle),
        "dpi+" | "dpi-plus" | "dpi-mais" => Ok(ButtonFunction::DpiUp),
        "dpi-" | "dpi-minus" | "dpi-menos" => Ok(ButtonFunction::DpiDown),
        "profile" | "perfil" | "profile-loop" | "profile_loop" => {
            Ok(ButtonFunction::ProfileCycle)
        }
        "profile+" | "perfil+" | "profile-plus" => Ok(ButtonFunction::ProfileUp),
        "profile-" | "perfil-" | "profile-minus" => Ok(ButtonFunction::ProfileDown),
        "disabled" | "disable" | "desabilitar" | "desabilitado" | "none" | "off" => {
            Ok(ButtonFunction::Disabled)
        }
        "key" | "tecla" => {
            let code = number(tail, "key")?;
            if !(1..=255).contains(&code) {
                return Err(RemapError::KeyCodeOutOfRange(code));
            }
            Ok(ButtonFunction::Key { code: code as u8 })
        }
        "shortcut" | "atalho" | "combo" => {
            let tail = tail.ok_or(RemapError::EmptyShortcut)?;
            let mut codes = [0u8; KEYCODE_LEN - 1];
            let mut count = 0usize;
            for part in tail.split([',', '+']).filter(|part| !part.trim().is_empty()) {
                let code = number(Some(part), "shortcut")?;
                if !(1..=255).contains(&code) {
                    return Err(RemapError::KeyCodeOutOfRange(code));
                }
                if count == codes.len() {
                    return Err(RemapError::ShortcutTooLong(count + 1));
                }
                codes[count] = code as u8;
                count += 1;
            }
            if count == 0 {
                return Err(RemapError::EmptyShortcut);
            }
            Ok(ButtonFunction::Shortcut(codes))
        }
        "macro" => {
            let tail = tail.ok_or_else(|| RemapError::BadNumber {
                field: "macro",
                text: raw.to_string(),
            })?;
            let mut parts = tail.split(':');
            let id = number(parts.next(), "macro id")?;
            if id > u16::MAX as u32 {
                return Err(RemapError::BadNumber {
                    field: "macro id",
                    text: id.to_string(),
                });
            }
            let mode = match parts.next() {
                None => macro_mode::REPEAT,
                Some(text) => match text.trim() {
                    "repeat" | "repetir" | "0" => macro_mode::REPEAT,
                    "always" | "sempre" | "1" => macro_mode::ALWAYS,
                    "release" | "soltar" | "2" => macro_mode::RELEASE,
                    other => {
                        let value = other.parse::<u8>().map_err(|_| RemapError::BadNumber {
                            field: "macro modo",
                            text: other.to_string(),
                        })?;
                        if value > macro_mode::RELEASE {
                            return Err(RemapError::MacroModeOutOfRange(value));
                        }
                        value
                    }
                },
            };
            if mode > macro_mode::RELEASE {
                return Err(RemapError::MacroModeOutOfRange(mode));
            }
            Ok(ButtonFunction::Macro {
                id: id as u16,
                mode,
            })
        }
        "media" | "midia" => {
            let code = number(tail, "media")?;
            if code > u16::MAX as u32 {
                return Err(RemapError::BadNumber {
                    field: "media",
                    text: code.to_string(),
                });
            }
            Ok(ButtonFunction::Media { code: code as u16 })
        }
        "system" | "sistema" => {
            let code = number(tail, "system")?;
            if code > u16::MAX as u32 {
                return Err(RemapError::BadNumber {
                    field: "system",
                    text: code.to_string(),
                });
            }
            Ok(ButtonFunction::System { code: code as u16 })
        }
        "recoil" | "recuo" | "gun" | "arma" => {
            let tail = tail.ok_or_else(|| RemapError::BadNumber {
                field: "recoil",
                text: raw.to_string(),
            })?;
            let mut parts = tail.split(':');
            let gun = number(parts.next(), "recoil arma")?;
            if gun >= u32::from(crate::recoil::GUN_SLOTS) {
                return Err(RemapError::RecoilGunOutOfRange(gun as u8));
            }
            let method = match parts.next() {
                None => RecoilMethod::Sensitive,
                Some(text) => match text.trim() {
                    "sensitive" | "normal" | "press" | "sensivel" | "sensível" | "压枪"
                    | "灵敏" => RecoilMethod::Sensitive,
                    "hold" | "keep" | "switch_keep" | "segurar" | "持续" => RecoilMethod::Hold,
                    "toggle" | "switch_toggle" | "alternar" | "切换" => RecoilMethod::Toggle,
                    other => {
                        return Err(RemapError::BadNumber {
                            field: "recoil método",
                            text: other.to_string(),
                        })
                    }
                },
            };
            Ok(ButtonFunction::Recoil {
                gun: gun as u8,
                method,
            })
        }
        "gun+" | "gun-plus" | "arma+" | "gun-switch+" => {
            Ok(ButtonFunction::GunSwitch { step: GunStep::Plus })
        }
        "gun-" | "gun-minus" | "arma-" | "gun-switch-" => {
            Ok(ButtonFunction::GunSwitch { step: GunStep::Minus })
        }
        "gun-loop" | "gun-cycle" | "arma-ciclo" | "gun-switch-loop" => {
            Ok(ButtonFunction::GunSwitch { step: GunStep::Cycle })
        }
        "fire" | "firekey" | "fire-key" | "tiro" => {
            let tail = tail.ok_or_else(|| RemapError::BadNumber {
                field: "fire",
                text: raw.to_string(),
            })?;
            let mut parts = tail.split(':');
            let target = number(parts.next(), "fire alvo")?;
            if !(u32::from(FIRE_TARGET_MIN)..=u32::from(FIRE_TARGET_MAX)).contains(&target) {
                return Err(RemapError::FireKeyOutOfRange(target));
            }
            let delay = match parts.next() {
                Some(text) => number(Some(text), "fire intervalo")?,
                None => 1,
            };
            if !(1..=255).contains(&delay) {
                return Err(RemapError::BadNumber {
                    field: "fire intervalo",
                    text: delay.to_string(),
                });
            }
            let repeat = match parts.next() {
                Some(text) => number(Some(text), "fire repetições")?,
                None => 0,
            };
            if repeat > 255 {
                return Err(RemapError::BadNumber {
                    field: "fire repetições",
                    text: repeat.to_string(),
                });
            }
            Ok(ButtonFunction::FireKey {
                target: target as u8,
                delay_ms: delay as u8,
                repeat: repeat as u8,
            })
        }
        _ => Err(RemapError::UnknownFunction(raw.to_string())),
    }
}

/// Número decimal ou `0x` hexadecimal.
fn number(text: Option<&str>, field: &'static str) -> Result<u32, RemapError> {
    let text = text.ok_or_else(|| RemapError::BadNumber {
        field,
        text: String::new(),
    })?;
    let text = text.trim();
    let parsed = match text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
    {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => text.parse::<u32>(),
    };
    parsed.map_err(|_| RemapError::BadNumber {
        field,
        text: text.to_string(),
    })
}

/// `SET_BUTTON` de uma função, com perfil e índice validados antes do fio.
///
/// Mesmo leiaute de [`set_key`] — `[0x00, keyNo, 0,0,0,0,0,0, k0..k3]`
/// (`:75316-75318`) —, mas aceitando o vocabulário inteiro da tela 改键设置.
pub fn set_button(profile: u8, key: u8, function: &ButtonFunction) -> Result<Frame, RemapError> {
    if profile > 7 {
        return Err(RemapError::ProfileOutOfRange(profile));
    }
    check_button(key)?;
    // O índice da arma só tem validação de faixa aqui: `ButtonFunction::encode`
    // devolve quatro bytes e não pode falhar, então quem grava confere antes do
    // fio (`maxGun = 16`, `index.beauty.js:101347`).
    if let ButtonFunction::Recoil { gun, .. } = function {
        if *gun >= crate::recoil::GUN_SLOTS {
            return Err(RemapError::RecoilGunOutOfRange(*gun));
        }
    }
    let code = function.encode();
    Frame::with_body(Opcode::SetButton, &[key, 0, 0, 0, 0, 0], &code).map_err(RemapError::Codec)
}

/// `setAllButtons`: os 16 `SET_BUTTON`, na ordem das teclas.
///
/// O vendor não tem frame único de `SET_ALL_BUTTONS` nesta classe
/// (`:75467-75485`); a forma paginada de `0x01` é de outra família
/// ([`crate::mouse_basic::set_all_buttons`]).
pub fn set_all_buttons(
    profile: u8,
    functions: &[ButtonFunction; KEY_COUNT],
) -> Result<Vec<Frame>, RemapError> {
    let mut out = Vec::with_capacity(KEY_COUNT);
    for (key, function) in functions.iter().enumerate() {
        out.push(set_button(profile, key as u8, function)?);
    }
    Ok(out)
}

/// Lê as 16 funções de uma resposta de `GET_ALL_BUTTONS`.
///
/// Mesma fatia do vendor (`data.slice(0, jA)`, `:75363-75380`), mas sem
/// recusar o que `decodeAction` não entende: o que `rN`/`eN` não descrevem
/// volta em [`ButtonFunction::Raw`], então o mapa sempre pode ser mostrado.
pub fn parse_map(report: &[u8]) -> Result<[ButtonFunction; KEY_COUNT], RemapError> {
    if report.len() < BLOCK_LEN {
        return Err(RemapError::ReportLength(report.len()));
    }
    let mut out = [ButtonFunction::Disabled; KEY_COUNT];
    for (index, slot) in out.iter_mut().enumerate() {
        let at = index * KEYCODE_LEN;
        let mut bytes = [0u8; KEYCODE_LEN];
        bytes.copy_from_slice(&report[at..at + KEYCODE_LEN]);
        *slot = ButtonFunction::decode(&bytes);
    }
    Ok(out)
}

#[cfg(test)]
mod remap_tests {
    use super::*;

    /// A tabela de `rN` byte a byte, na ordem da doc do módulo.
    const TABLE: [(&str, [u8; KEYCODE_LEN]); 23] = [
        ("desabilitar", [0x00, 0x00, 0x00, 0x00]),
        ("esquerdo", [0x01, 0x00, 0xF0, 0x00]),
        ("direito", [0x01, 0x00, 0xF1, 0x00]),
        ("meio", [0x01, 0x00, 0xF2, 0x00]),
        ("voltar", [0x01, 0x00, 0xF3, 0x00]),
        ("avançar", [0x01, 0x00, 0xF4, 0x00]),
        ("roda cima", [0x01, 0x00, 0xF5, 0x01]),
        ("roda baixo", [0x01, 0x00, 0xF5, 0xFF]),
        ("dpi ciclo", [0x14, 0x00, 0x00, 0x00]),
        ("dpi +", [0x14, 0x00, 0x01, 0x00]),
        ("dpi -", [0x14, 0x00, 0x02, 0x00]),
        ("perfil ciclo", [0x08, 0x00, 0x03, 0x00]),
        ("perfil +", [0x08, 0x00, 0x01, 0x00]),
        ("perfil -", [0x08, 0x00, 0x02, 0x00]),
        ("macro", [0x09, 0x01, 0x07, 0x00]),
        ("atalho", [0x00, 0xE0, 0x05, 0x00]),
        ("mídia", [0x03, 0x00, 0xE9, 0x00]),
        ("recuo sensível arma 3", [0x16, 0x04, 0x03, 0x00]),
        ("recuo segurar arma 15", [0x16, 0x06, 0x0F, 0x00]),
        ("recuo alternar arma 0", [0x16, 0x07, 0x00, 0x00]),
        ("troca de arma +", [0x16, 0x01, 0x00, 0x00]),
        ("troca de arma -", [0x16, 0x02, 0x00, 0x00]),
        ("troca de arma ciclo", [0x16, 0x03, 0x00, 0x00]),
    ];

    fn from_table(name: &str) -> ButtonFunction {
        match name {
            "desabilitar" => ButtonFunction::Disabled,
            "esquerdo" => ButtonFunction::Left,
            "direito" => ButtonFunction::Right,
            "meio" => ButtonFunction::Middle,
            "voltar" => ButtonFunction::Back,
            "avançar" => ButtonFunction::Forward,
            "roda cima" => ButtonFunction::ScrollUp,
            "roda baixo" => ButtonFunction::ScrollDown,
            "dpi ciclo" => ButtonFunction::DpiCycle,
            "dpi +" => ButtonFunction::DpiUp,
            "dpi -" => ButtonFunction::DpiDown,
            "perfil ciclo" => ButtonFunction::ProfileCycle,
            "perfil +" => ButtonFunction::ProfileUp,
            "perfil -" => ButtonFunction::ProfileDown,
            "macro" => ButtonFunction::Macro { id: 7, mode: 1 },
            "atalho" => ButtonFunction::Shortcut([0xE0, 0x05, 0x00]),
            "mídia" => ButtonFunction::Media { code: 0x00E9 },
            "recuo sensível arma 3" => ButtonFunction::Recoil {
                gun: 3,
                method: RecoilMethod::Sensitive,
            },
            "recuo segurar arma 15" => ButtonFunction::Recoil {
                gun: 15,
                method: RecoilMethod::Hold,
            },
            "recuo alternar arma 0" => ButtonFunction::Recoil {
                gun: 0,
                method: RecoilMethod::Toggle,
            },
            "troca de arma +" => ButtonFunction::GunSwitch { step: GunStep::Plus },
            "troca de arma -" => ButtonFunction::GunSwitch { step: GunStep::Minus },
            "troca de arma ciclo" => ButtonFunction::GunSwitch { step: GunStep::Cycle },
            other => panic!("nome fora da tabela: {other}"),
        }
    }

    #[test]
    fn a_tabela_do_vendor_bate_byte_a_byte() {
        for (name, bytes) in TABLE {
            assert_eq!(from_table(name).encode(), bytes, "{name}");
            assert_eq!(ButtonFunction::decode(&bytes), from_table(name), "{name}");
        }
    }

    #[test]
    fn a_ida_e_volta_preserva_o_que_o_vendor_nao_descreve() {
        // Tipo 10 (SPECIAL) existe na matriz padrão e não tem caso em `rN`.
        let raw = [0x0A, 0x05, 0x00, 0x00];
        assert_eq!(ButtonFunction::decode(&raw), ButtonFunction::Raw(raw));
        assert_eq!(ButtonFunction::Raw(raw).encode(), raw);
        // Ação de mouse fora de 240..245 (`F9` da matriz padrão) mantém o byte 3.
        let other = [0x01, 0x00, 0xF9, 0x01];
        assert_eq!(
            ButtonFunction::decode(&other),
            ButtonFunction::OtherMouse {
                code: 0xF9,
                arg: 0x01
            }
        );
        assert_eq!(
            ButtonFunction::OtherMouse {
                code: 0xF9,
                arg: 0x01
            }
            .encode(),
            other
        );
        // Sistema cru.
        let system = [0xFF, 0x00, 0x10, 0x00];
        assert_eq!(
            ButtonFunction::decode(&system),
            ButtonFunction::System { code: 0x0010 }
        );
        assert_eq!(ButtonFunction::System { code: 0x0010 }.encode(), system);
    }

    #[test]
    fn o_indice_do_botao_vai_de_0_a_15() {
        for key in [0u8, 1, 15] {
            let frame = set_button(0, key, &ButtonFunction::Left).expect("índice válido");
            assert_eq!(frame.opcode(), Opcode::SetButton.wire());
            assert_eq!(frame.report()[1], key, "o índice vai no byte 1");
            assert_eq!(&frame.report()[8..12], &[0x01, 0x00, 0xF0, 0x00]);
        }
        assert_eq!(
            set_button(0, 16, &ButtonFunction::Left).err().unwrap(),
            RemapError::ButtonOutOfRange(16)
        );
        assert_eq!(
            set_button(0, 255, &ButtonFunction::Disabled).err().unwrap(),
            RemapError::ButtonOutOfRange(255)
        );
        assert_eq!(
            set_button(8, 0, &ButtonFunction::Disabled).err().unwrap(),
            RemapError::ProfileOutOfRange(8)
        );
    }

    #[test]
    fn a_funcao_valida_vira_frame_e_a_invalida_e_recusada_com_tipo() {
        let frame = set_button(2, 4, &ButtonFunction::Forward).expect("frame");
        assert_eq!(&frame.report()[..2], &[0x00, 0x04]);
        assert_eq!(&frame.report()[8..12], &[0x01, 0x00, 0xF4, 0x00]);

        // Nome fora da tabela: erro tipado com o texto original, sem fallback.
        assert_eq!(
            parse_function("teleporte").unwrap_err(),
            RemapError::UnknownFunction("teleporte".to_string())
        );
        // Código de tecla 0 é "vazio" no fio: recusado.
        assert_eq!(
            parse_function("key:0").unwrap_err(),
            RemapError::KeyCodeOutOfRange(0)
        );
        // Quatro códigos num atalho: o vendor recusa.
        assert_eq!(
            parse_function("shortcut:224,225,226,227").unwrap_err(),
            RemapError::ShortcutTooLong(4)
        );
    }

    #[test]
    fn o_parse_aceita_o_vocabulario_da_tela() {
        let cases = [
            ("left", ButtonFunction::Left),
            ("botão esquerdo", ButtonFunction::Left),
            ("forward", ButtonFunction::Forward),
            ("avançar", ButtonFunction::Forward),
            ("scroll-down", ButtonFunction::ScrollDown),
            ("dpi+", ButtonFunction::DpiUp),
            ("dpi-", ButtonFunction::DpiDown),
            ("profile", ButtonFunction::ProfileCycle),
            ("perfil+", ButtonFunction::ProfileUp),
            ("disabled", ButtonFunction::Disabled),
            ("key:0x05", ButtonFunction::Key { code: 5 }),
            (
                "shortcut:0xE0,0x04",
                ButtonFunction::Shortcut([0xE0, 0x04, 0x00]),
            ),
            (
                "macro:7:always",
                ButtonFunction::Macro {
                    id: 7,
                    mode: macro_mode::ALWAYS,
                },
            ),
            (
                "fire:0x05:50:3",
                ButtonFunction::FireKey {
                    target: 5,
                    delay_ms: 50,
                    repeat: 3,
                },
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_function(text).expect(text), expected, "{text}");
            // Todo valor parseado reescreve os mesmos bytes da tabela.
            assert_eq!(
                ButtonFunction::decode(&expected.encode()),
                expected,
                "{text}"
            );
        }
        assert_eq!(
            parse_function("fire:0x03").unwrap_err(),
            RemapError::FireKeyOutOfRange(3)
        );
        assert_eq!(
            parse_function("macro:1:9").unwrap_err(),
            RemapError::MacroModeOutOfRange(9)
        );
        assert!(parse_function("shortcut:").is_err());
    }

    /// O alvo da munição vai de `0x04` até a roda (`0xF5`): a tela oferece
    /// voltar/avançar/roda porque `targetKeyTypes` inclui `H.MOUSE`, cujas
    /// entradas são `F3`/`F4`/`F5` (`re/vendor/bundle.pretty.js:40069-40089`),
    /// e o seletor grava `bytes[2]` no alvo (`:149601-149604`). O `0xF2`
    /// anterior era o guarda de `setFireKey` (`:75538`), mais estreito que o
    /// seletor que ele alimenta.
    #[test]
    fn o_alvo_da_tecla_de_tiro_vai_ate_a_roda_e_para_antes_do_f6() {
        for (text, target, bytes) in [
            ("fire:0xF2:50:3", 0xF2u8, [0x0B, 0xF2, 50, 3]),
            ("fire:0xF3:50:3", 0xF3, [0x0B, 0xF3, 50, 3]),
            ("fire:0xF4:50:3", 0xF4, [0x0B, 0xF4, 50, 3]),
            ("fire:245:50:3", 0xF5, [0x0B, 0xF5, 50, 3]),
        ] {
            let function = parse_function(text).expect(text);
            let expected = ButtonFunction::FireKey {
                target,
                delay_ms: 50,
                repeat: 3,
            };
            assert_eq!(function, expected, "{text}");
            assert_eq!(function.encode(), bytes, "{text}");
            // Ida e volta: os quatro bytes voltam à mesma função.
            assert_eq!(ButtonFunction::decode(&bytes), expected, "{text}");
        }

        // `F6` não é alvo em modelo nenhum do bundle: erro tipado, não vizinho.
        let high = parse_function("fire:0xF6").expect_err("0xF6 fora da faixa");
        assert_eq!(high, RemapError::FireKeyOutOfRange(0xF6));
        assert_eq!(
            high.to_string(),
            "alvo da tecla de tiro 246 fora de 0x04..=0xF5 (voltar/avançar/roda são 0xF3..=0xF5)"
        );
        // O piso continua `0x04`.
        assert_eq!(
            parse_function("fire:0x03").unwrap_err(),
            RemapError::FireKeyOutOfRange(0x03)
        );

        // A faixa vem das constantes públicas, não de número solto no parser.
        assert_eq!((FIRE_TARGET_MIN, FIRE_TARGET_MAX), (0x04, 0xF5));
    }

    /// A roda como alvo vira `SET_BUTTON` com os bytes exatos, sem reescrever o
    /// byte 3 — que na tecla de tiro é repetição, não a direção da roda.
    #[test]
    fn a_roda_como_alvo_vira_frame_sem_trocar_bytes() {
        let fire = parse_function("fire:0xF5:20:10").expect("alvo da roda");
        let frame = set_button(1, 7, &fire).expect("frame");
        assert_eq!(frame.opcode(), Opcode::SetButton.wire());
        assert_eq!(&frame.report()[..2], &[0x00, 0x07]);
        assert_eq!(&frame.report()[8..12], &[0x0B, 0xF5, 20, 10]);
    }

    /// O vínculo botão→recuo do vendor: tipo 22, método 4/6/7, arma no byte 2
    /// (`index.beauty.js:98927`). Não é macro: nenhum byte de id de macro.
    #[test]
    fn o_recuo_do_vendor_e_tipo_22_com_arma_no_byte_2() {
        let frame = set_button(
            0,
            5,
            &ButtonFunction::Recoil {
                gun: 3,
                method: RecoilMethod::Sensitive,
            },
        )
        .expect("frame de recuo");
        assert_eq!(&frame.report()[..2], &[0x00, 0x05]);
        assert_eq!(&frame.report()[8..12], &[0x16, 0x04, 0x03, 0x00]);

        for (method, code) in [
            (RecoilMethod::Sensitive, 0x04u8),
            (RecoilMethod::Hold, 0x06),
            (RecoilMethod::Toggle, 0x07),
        ] {
            assert_eq!(method.code(), code);
            assert_eq!(RecoilMethod::from_code(code), Some(method));
            let bytes = ButtonFunction::Recoil { gun: 15, method }.encode();
            assert_eq!(bytes, [0x16, code, 0x0F, 0x00]);
            assert_eq!(
                ButtonFunction::decode(&bytes),
                ButtonFunction::Recoil { gun: 15, method }
            );
        }
    }

    #[test]
    fn a_arma_do_recuo_vale_de_0_a_15_e_o_resto_e_erro() {
        assert_eq!(
            parse_function("recoil:16").unwrap_err(),
            RemapError::RecoilGunOutOfRange(16)
        );
        assert_eq!(
            set_button(
                0,
                0,
                &ButtonFunction::Recoil {
                    gun: 16,
                    method: RecoilMethod::Sensitive
                }
            )
            .unwrap_err(),
            RemapError::RecoilGunOutOfRange(16)
        );
        assert!(parse_function("recoil:15:hold").is_ok());
        assert_eq!(
            parse_function("recoil:3:teleporte").unwrap_err(),
            RemapError::BadNumber {
                field: "recoil método",
                text: "teleporte".to_string()
            }
        );
    }

    #[test]
    fn a_troca_de_arma_e_o_resto_do_grupo_22_ficam_preservados() {
        // 枪械切换 — `16 01|02|03 00 00` (`index.beauty.js:10404-10406`).
        for (step, code) in [
            (GunStep::Plus, 0x01u8),
            (GunStep::Minus, 0x02),
            (GunStep::Cycle, 0x03),
        ] {
            let bytes = ButtonFunction::GunSwitch { step }.encode();
            assert_eq!(bytes, [0x16, code, 0x00, 0x00]);
            assert_eq!(
                ButtonFunction::decode(&bytes),
                ButtonFunction::GunSwitch { step }
            );
        }

        // A tabela antiga (`Bk`, `index.beauty.js:10401`) grava 压枪 como
        // `22 05 00 00`; o decodificador do vendor não chama isso de recuo e
        // aqui volta cru, sem inventar arma.
        let legacy = [0x16, 0x05, 0x00, 0x00];
        assert_eq!(ButtonFunction::decode(&legacy), ButtonFunction::Raw(legacy));

        // SnapKey de verdade (`22 grupo código 00`, `index.beauty.js:98830`):
        // grupo 4 com código 7 é SnapKey no vendor, mas o decodificador dele
        // come recuo primeiro — nós também, e o byte 3 != 0 volta cru.
        let snap = [0x16, 0x01, 0x07, 0x00];
        assert_eq!(ButtonFunction::decode(&snap), ButtonFunction::Raw(snap));
        let odd = [0x16, 0x04, 0x03, 0x09];
        assert_eq!(ButtonFunction::decode(&odd), ButtonFunction::Raw(odd));
        // Arma fora de 0..=15 num frame lido: cru, não "arma 200".
        let bad_gun = [0x16, 0x04, 0xC8, 0x00];
        assert_eq!(
            ButtonFunction::decode(&bad_gun),
            ButtonFunction::Raw(bad_gun)
        );
    }

    #[test]
    fn o_parse_aceita_o_vocabulario_de_recuo() {
        let cases = [
            (
                "recoil:3",
                ButtonFunction::Recoil {
                    gun: 3,
                    method: RecoilMethod::Sensitive,
                },
            ),
            (
                "recuo:15:toggle",
                ButtonFunction::Recoil {
                    gun: 15,
                    method: RecoilMethod::Toggle,
                },
            ),
            (
                "arma:0:segurar",
                ButtonFunction::Recoil {
                    gun: 0,
                    method: RecoilMethod::Hold,
                },
            ),
            ("gun+", ButtonFunction::GunSwitch { step: GunStep::Plus }),
            ("arma-", ButtonFunction::GunSwitch { step: GunStep::Minus }),
            (
                "gun-loop",
                ButtonFunction::GunSwitch { step: GunStep::Cycle },
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_function(text).expect(text), expected, "{text}");
            assert_eq!(
                ButtonFunction::decode(&expected.encode()),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn o_bloco_inteiro_sao_dezesseis_set_button() {
        let mut functions = [ButtonFunction::Disabled; KEY_COUNT];
        functions[0] = ButtonFunction::Left;
        functions[15] = ButtonFunction::Macro { id: 3, mode: 0 };
        let frames = set_all_buttons(1, &functions).expect("bloco");
        assert_eq!(frames.len(), KEY_COUNT);
        for (key, frame) in frames.iter().enumerate() {
            assert_eq!(frame.opcode(), Opcode::SetButton.wire());
            assert_eq!(frame.report()[1], key as u8);
            assert_eq!(&frame.report()[8..12], &functions[key].encode());
        }
    }

    #[test]
    fn a_leitura_do_bloco_devolve_as_dezesseis_funcoes() {
        let mut report = [0u8; BLOCK_LEN];
        let mut functions = [ButtonFunction::Disabled; KEY_COUNT];
        for (index, function) in functions.iter_mut().enumerate() {
            // Índice 0 esquerdo; 1 direito; 15 macro; o resto desabilitado.
            *function = match index {
                0 => ButtonFunction::Left,
                1 => ButtonFunction::Right,
                15 => ButtonFunction::Macro { id: 9, mode: 2 },
                _ => ButtonFunction::Disabled,
            };
            report[index * KEYCODE_LEN..(index + 1) * KEYCODE_LEN]
                .copy_from_slice(&function.encode());
        }
        assert_eq!(parse_map(&report).expect("mapa"), functions);
        assert_eq!(
            parse_map(&[0u8; BLOCK_LEN - 1]).unwrap_err(),
            RemapError::ReportLength(BLOCK_LEN - 1)
        );
    }

    #[test]
    fn o_mapa_aceita_a_matriz_padrao_do_vendor_sem_perder_byte() {
        // `defaultMatrix` (`57ab9305.js@950`), a mesma matriz dos testes de
        // `parse_one`: tem tipo 20 (DPI), tipo 10 (SPECIAL) e F9/F5.
        const HEX: [u8; BLOCK_LEN] = [
            0x01, 0x00, 0xF0, 0x00, 0x01, 0x00, 0xF1, 0x00, 0x01, 0x00, 0xF2, 0x00, 0x01, 0x00,
            0xF4, 0x00, 0x01, 0x00, 0xF3, 0x00, 0x14, 0x00, 0x00, 0x00, 0x0A, 0x05, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0xF9, 0x01, 0x01, 0x00, 0xF9, 0xFF,
            0x01, 0x00, 0xF5, 0x01, 0x01, 0x00, 0xF5, 0xFF,
        ];
        let map = parse_map(&HEX).expect("matriz padrão");
        assert_eq!(map[0], ButtonFunction::Left);
        assert_eq!(map[3], ButtonFunction::Forward);
        assert_eq!(map[4], ButtonFunction::Back);
        assert_eq!(map[5], ButtonFunction::DpiCycle);
        assert_eq!(map[6], ButtonFunction::Raw([0x0A, 0x05, 0x00, 0x00]));
        assert_eq!(
            map[12],
            ButtonFunction::OtherMouse {
                code: 0xF9,
                arg: 0x01
            }
        );
        assert_eq!(map[14], ButtonFunction::ScrollUp);
        assert_eq!(map[15], ButtonFunction::ScrollDown);
    }
}
