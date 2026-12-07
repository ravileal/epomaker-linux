//! O assistente de clique L/R e o vínculo macro→botão do mouse CH585.
//!
//! O vocabulário é o do backend, não um dialeto da GUI:
//!
//! * clique esquerdo/direito é [`ch585_codec::buttons::ButtonFunction::Left`] /
//!   [`ch585_codec::buttons::ButtonFunction::Right`] — `01 00 F0 00` e
//!   `01 00 F1 00` (keymapper `rN`, `re/vendor/bundle.pretty.js:80466-80470`);
//! * macro por botão é [`ch585_codec::buttons::ButtonFunction::Macro`] —
//!   `09 modo idLo idHi` (`:80516-80540`), com o id limitado ao bloco de macros
//!   (`macro_slots::MACRO_ID_MAX = 63`) e o modo a `0..=2` (`Qk`).
//!
//! Tudo passa por `buttons::set_button`, que valida perfil e índice antes de
//! montar o `SET_BUTTON`. Quando o backend recusa, o erro é tipado
//! ([`ClickBindError`] / [`MacroBindError`]) e carrega o motivo do codec; nada
//! é arredondado para a função vizinha nem para "desabilitado".
//!
//! ## Recuo por arma (弹方案) mudou de lugar
//!
//! A tabela de recuo (16 slots, páginas `0x09`/`0x89`, até 74 tiros por arma) e
//! o vínculo botão→recuo (função tipo 22, `[0x16, método, arma, 0]`) agora têm
//! tela própria na aba **Recuo**. Esta aba grava uma função por botão e não
//! monta a tabela: [`recoil_pointer_note`] diz isso ao operador, sem repetir a
//! lacuna que já foi fechada.

use rust_i18n::t;

use ch585_codec::buttons::{self, ButtonFunction, RemapError};
use ch585_codec::macro_slots::MACRO_ID_MAX;
use ch585_codec::REPORT_LEN;

/// Lado do clique que o assistente vincula.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClickSide {
    /// `ButtonFunction::Left` — `01 00 F0 00`.
    #[default]
    Left,
    /// `ButtonFunction::Right` — `01 00 F1 00`.
    Right,
}

impl ClickSide {
    /// Os dois lados, na ordem em que o assistente os mostra.
    pub const ALL: [ClickSide; 2] = [ClickSide::Left, ClickSide::Right];

    /// Rótulo para o botão do assistente.
    pub fn label(self) -> String {
        match self {
            ClickSide::Left => t!("click_assist.side.left").into_owned(),
            ClickSide::Right => t!("click_assist.side.right").into_owned(),
        }
    }

    /// A função do backend que este lado representa.
    pub fn function(self) -> ButtonFunction {
        match self {
            ClickSide::Left => ButtonFunction::Left,
            ClickSide::Right => ButtonFunction::Right,
        }
    }

    /// O outro lado, para um toggle de dois estados.
    pub fn other(self) -> ClickSide {
        match self {
            ClickSide::Left => ClickSide::Right,
            ClickSide::Right => ClickSide::Left,
        }
    }
}

/// Falha ao montar um bind de clique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickBindError {
    /// O índice do botão é 0..=15 (`GET_ALL_BUTTONS` tem 16 teclas).
    ButtonOutOfRange(u8),
    /// O próprio codec recusou o frame (perfil fora de 0..=7, etc.).
    Refused {
        /// Lado que se tentou vincular.
        side: String,
        /// Mensagem do backend, sem reescrita.
        reason: String,
    },
}

impl std::fmt::Display for ClickBindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClickBindError::ButtonOutOfRange(index) => {
                write!(
                    f,
                    "{}",
                    t!("click_assist.error.button_out_of_range", index = index)
                )
            }
            ClickBindError::Refused { side, reason } => {
                write!(
                    f,
                    "{}",
                    t!(
                        "click_assist.error.bind_refused",
                        side = side,
                        reason = reason
                    )
                )
            }
        }
    }
}

impl std::error::Error for ClickBindError {}

impl From<RemapError> for ClickBindError {
    fn from(error: RemapError) -> Self {
        match error {
            RemapError::ButtonOutOfRange(index) => ClickBindError::ButtonOutOfRange(index),
            other => ClickBindError::Refused {
                side: t!("click_assist.bind.click").into_owned(),
                reason: other.to_string(),
            },
        }
    }
}

/// O frame `SET_BUTTON` de um clique L/R no botão `index`.
///
/// É a única porta: valida o índice, escolhe a função do codec e deixa o
/// `buttons::set_button` montar os 64 bytes. Um índice 16 volta como
/// [`ClickBindError::ButtonOutOfRange`], não como frame de outro botão.
pub fn click_bind(profile: u8, index: u8, side: ClickSide) -> Result<[u8; REPORT_LEN], ClickBindError> {
    buttons::set_button(profile, index, &side.function())
        .map(|frame| *frame.report())
        .map_err(ClickBindError::from)
}

/// Falha ao vincular uma macro a um botão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroBindError {
    /// Id acima do bloco de macros (`MACRO_ID_MAX = 63`).
    MacroIdOutOfRange(u16),
    /// Modo fora de `0..=2` (`Qk.REPEAT`/`ALWAYS`/`RELEASE`).
    MacroModeOutOfRange(u8),
    /// O codec recusou perfil/índice ao montar o frame.
    Refused { reason: String },
}

impl std::fmt::Display for MacroBindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MacroBindError::MacroIdOutOfRange(id) => write!(
                f,
                "{}",
                t!(
                    "click_assist.error.macro_id_out_of_range",
                    id = id,
                    max = MACRO_ID_MAX
                )
            ),
            MacroBindError::MacroModeOutOfRange(mode) => write!(
                f,
                "{}",
                t!("click_assist.error.macro_mode_out_of_range", mode = mode)
            ),
            MacroBindError::Refused { reason } => {
                write!(
                    f,
                    "{}",
                    t!("click_assist.error.macro_refused", reason = reason)
                )
            }
        }
    }
}

impl std::error::Error for MacroBindError {}

/// A função `Macro` validada contra o bloco de macros.
///
/// `ButtonFunction::Macro` carrega um id de 16 bits, mas só 0..=63 existem no
/// armazenamento (`MACRO_BYTES`/`MACRO_ID_MAX`). Recusar aqui evita gravar um
/// botão que aponta para uma macro que o próprio app não consegue escrever.
pub fn macro_function(id: u16, mode: u8) -> Result<ButtonFunction, MacroBindError> {
    if id > u16::from(MACRO_ID_MAX) {
        return Err(MacroBindError::MacroIdOutOfRange(id));
    }
    if mode > 2 {
        return Err(MacroBindError::MacroModeOutOfRange(mode));
    }
    Ok(ButtonFunction::Macro { id, mode })
}

/// O frame `SET_BUTTON` de uma macro no botão `index`.
pub fn macro_bind(
    profile: u8,
    index: u8,
    id: u16,
    mode: u8,
) -> Result<[u8; REPORT_LEN], MacroBindError> {
    let function = macro_function(id, mode)?;
    buttons::set_button(profile, index, &function)
        .map(|frame| *frame.report())
        .map_err(|error| MacroBindError::Refused {
            reason: error.to_string(),
        })
}

/// Onde fica o recuo por arma, e o que esta aba não faz.
///
/// A lacuna que existia ("não há tela por arma") foi fechada na aba Recuo;
/// este texto só evita que o operador procure a tabela no lugar errado.
/// The vendor calls the feature `弹方案` (recoil plan) and its slots `枪械1..16`
/// (guns 1–16); both names stay in this comment and in the codec, because the
/// drawn note is PT-BR and the embedded face has no Han glyphs.
pub const RECOIL_POINTER_NOTE: &str = "Recuo por arma tem tela própria na aba Recuo: \
    16 slots (armas 1..16), método 4 (sensível) / 6 (segurar) / 7 (alternar), até \
    74 tiros por arma — o limite é a leitura de 0x89, 4 páginas — e o vínculo botão→recuo \
    pela função 22 [16, método, arma, 0]. Esta aba grava uma função por botão; a tabela \
    em si se edita na aba Recuo.";

/// O ponteiro do recuo com o portão de diagnóstico aplicado: desligado, o
/// mesmo destino sem o opcode e sem o número da função.
pub fn recoil_pointer_note(debug: bool) -> String {
    if debug {
        return t!("click_assist.recoil_pointer_debug").into_owned();
    }
    t!("click_assist.recoil_pointer_clean").into_owned()
}

#[cfg(test)]
mod tests {
    use rust_i18n::t;

    use super::*;

    #[test]
    fn a_click_bind_uses_the_codec_bytes_and_refuses_an_index_outside_the_block() {
        let left = click_bind(0, 0, ClickSide::Left).expect("botão 0");
        assert_eq!(&left[..2], &[0x00, 0x00], "SET_BUTTON 0x00 no botão 0");
        assert_eq!(&left[8..12], &[0x01, 0x00, 0xF0, 0x00], "clique esquerdo");
        let right = click_bind(0, 15, ClickSide::Right).expect("botão 15");
        assert_eq!(&right[..2], &[0x00, 0x0F]);
        assert_eq!(&right[8..12], &[0x01, 0x00, 0xF1, 0x00], "clique direito");
        assert_eq!(
            click_bind(0, 16, ClickSide::Left).unwrap_err(),
            ClickBindError::ButtonOutOfRange(16)
        );
        assert_eq!(
            click_bind(8, 0, ClickSide::Left).unwrap_err(),
            ClickBindError::Refused {
                side: t!("click_assist.bind.click").into_owned(),
                reason: "perfil 8 fora de 0..=7".to_string(),
            }
        );
        assert_eq!(ClickSide::Left.other(), ClickSide::Right);
        assert!(ClickSide::Left.label().contains("esquerdo"));
    }

    #[test]
    fn a_macro_bind_uses_mode_and_id_and_refuses_out_of_range() {
        let frame = macro_bind(0, 4, 7, 1).expect("macro 7 no botão 4");
        assert_eq!(&frame[..2], &[0x00, 0x04]);
        assert_eq!(&frame[8..12], &[0x09, 0x01, 0x07, 0x00], "modo 1 / id 7");
        assert_eq!(
            macro_function(0, 0).expect("id mínimo"),
            ButtonFunction::Macro { id: 0, mode: 0 }
        );
        assert_eq!(
            macro_function(u16::from(MACRO_ID_MAX), 2).expect("id máximo"),
            ButtonFunction::Macro {
                id: u16::from(MACRO_ID_MAX),
                mode: 2
            }
        );
        assert_eq!(
            macro_function(u16::from(MACRO_ID_MAX) + 1, 0).unwrap_err(),
            MacroBindError::MacroIdOutOfRange(u16::from(MACRO_ID_MAX) + 1)
        );
        assert_eq!(
            macro_function(0, 3).unwrap_err(),
            MacroBindError::MacroModeOutOfRange(3)
        );
        assert_eq!(
            macro_bind(8, 0, 0, 0).unwrap_err(),
            MacroBindError::Refused {
                reason: "perfil 8 fora de 0..=7".to_string()
            }
        );
    }

    #[test]
    fn the_recoil_note_points_at_the_screen_and_names_the_new_limit() {
        let note = recoil_pointer_note(true);
        let clean = recoil_pointer_note(false);
        assert!(note.contains("0x89"));
        assert!(!clean.contains("0x89"), "{clean}");
        assert!(clean.contains("aba Recuo"));
        assert!(note.contains("aba Recuo"), "{note}");
        assert!(note.contains("armas 1..16"), "{note}");
        assert!(note.contains("74 tiros"), "{note}");
        assert!(note.contains("função 22"), "{note}");
        assert!(note.contains("[16, método, arma, 0]"), "{note}");
        // A lacuna antiga não é mais anunciada como aberta.
        assert!(!note.contains("não existe"), "{note}");
    }
}
