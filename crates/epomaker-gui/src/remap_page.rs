//! A tela `改键设置` do mouse: os 16 botões do CH585, a função de cada um e o
//! frame `SET_BUTTON` que a escrita envia.
//!
//! O vocabulário é o do backend (`ch585_codec::buttons`): `ButtonFunction`
//! cobre o keymapper `rN`/`eN` inteiro, `parse_function` traduz o texto que a
//! CLI também aceita e `parse_map` lê os 64 bytes de `GET_ALL_BUTTONS`. A
//! escrita passa pelo [`writeflow`]: lê o mapa, envia um `SET_BUTTON`, relê e
//! compara — o mesmo motor das outras telas.
//!
//! Sem mouse CH585 selecionado a tela é um estado vazio honesto: nada de mapa
//! de exemplo se passando por leitura.

use crate::click_assist::{self, ClickSide};
#[allow(unused_imports)]
use crate::prelude::*;
use crate::writeflow::TextMismatch;
use ch585_codec::buttons::{self, ButtonFunction};
use royuan_codec::keycodes::{self, Category, Keycode};

/// As cinco abas do `改键设置` do fornecedor (`组合键`, `键方案`, `弹方案`,
/// `功能`, `其他`).
///
/// Cada uma é **moldura de navegação**, não uma segunda tela de escrita: a aba
/// aponta para a superfície que já existe ([`RemapSurface`]) e o único caminho
/// de escrita continua sendo o `RemapPlan` + confirmação desta página.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemapSection {
    /// `组合键` — par de teclas do cartão SnapKey (aba Teclado).
    Combo,
    /// `键方案` — a tabela dos 16 botões desta tela.
    #[default]
    Scheme,
    /// `弹方案` — a aba Recuo.
    Recoil,
    /// `功能` — o seletor de função desta tela.
    Function,
    /// `其他` — restaurar tecla e teclas avançadas (aba Teclado).
    Other,
}

/// A superfície real para onde uma aba do Remapeamento leva.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemapSurface {
    /// Grupo de duas teclas no cartão SnapKey (aba Teclado).
    SnapKeyPair,
    /// A tabela de botões desta página.
    ButtonTable,
    /// A aba Recuo (`recoil_page`).
    RecoilTab,
    /// O seletor de função desta página.
    FunctionSelector,
    /// Restaurar tecla + teclas avançadas, no cartão SnapKey/teclado.
    RestoreAndAdvanced,
}

impl RemapSurface {
    /// Nome da superfície, como a faixa de abas mostra.
    pub fn label(self) -> &'static str {
        match self {
            RemapSurface::SnapKeyPair => "cartão SnapKey (aba Teclado): grupo de duas teclas",
            RemapSurface::ButtonTable => "tabela dos 16 botões desta tela",
            RemapSurface::RecoilTab => "aba Recuo: 16 slots de arma",
            RemapSurface::FunctionSelector => "seletor de função desta tela",
            RemapSurface::RestoreAndAdvanced => {
                "aba Teclado: restaurar tecla e teclas avançadas"
            }
        }
    }
}

impl RemapSection {
    /// A aba lateral para onde a moldura navega, quando a superfície não é
    /// esta página. `None` = a superfície é a própria tabela/seletor daqui.
    pub(crate) fn nav_target(self) -> Option<Tab> {
        match self {
            RemapSection::Combo | RemapSection::Other => Some(Tab::Keymap),
            RemapSection::Recoil => Some(Tab::Recoil),
            RemapSection::Scheme | RemapSection::Function => None,
        }
    }

    /// As cinco abas, na ordem do fornecedor.
    pub const ALL: [RemapSection; 5] = [
        RemapSection::Combo,
        RemapSection::Scheme,
        RemapSection::Recoil,
        RemapSection::Function,
        RemapSection::Other,
    ];

    /// Rótulo em português (o da faixa de abas).
    pub fn label(self) -> &'static str {
        match self {
            RemapSection::Combo => "Combinação",
            RemapSection::Scheme => "Remapeamento",
            RemapSection::Recoil => "Recuo",
            RemapSection::Function => "Funções",
            RemapSection::Other => "Outros",
        }
    }

    /// O rótulo do fornecedor, para a paridade ficar legível na tela.
    pub fn vendor_label(self) -> &'static str {
        match self {
            RemapSection::Combo => "组合键",
            RemapSection::Scheme => "键方案",
            RemapSection::Recoil => "弹方案",
            RemapSection::Function => "功能",
            RemapSection::Other => "其他",
        }
    }

    /// A superfície real que esta aba mostra ou para onde navega.
    pub fn surface(self) -> RemapSurface {
        match self {
            RemapSection::Combo => RemapSurface::SnapKeyPair,
            RemapSection::Scheme => RemapSurface::ButtonTable,
            RemapSection::Recoil => RemapSurface::RecoilTab,
            RemapSection::Function => RemapSurface::FunctionSelector,
            RemapSection::Other => RemapSurface::RestoreAndAdvanced,
        }
    }

    /// Uma frase que diz o que a aba entrega e por que ela não escreve aqui.
    pub fn hint(self) -> &'static str {
        match self {
            RemapSection::Combo => {
                "a aba de combinação é o SnapKey: duas teclas viram uma. A superfície é o cartão \
                 SnapKey da aba Teclado, que monta o plano `0x16`/`0x17` e confirma no mesmo \
                 diálogo; esta moldura não escreve nada por conta própria."
            }
            RemapSection::Scheme => {
                "a aba de esquema é a tabela dos 16 botões desta tela: escolher a função e \
                 confirmar abre o único plano SET_BUTTON."
            }
            RemapSection::Recoil => {
                "a aba de recuo é o recuo por arma: a superfície é a aba Recuo (16 slots, plano \
                 0x09 + SET_BUTTON tipo 22), com o mesmo writeflow."
            }
            RemapSection::Function => {
                "a aba de função é o vocabulário que esta tela já aplica ao botão selecionado \
                 (clique, DPI, perfil, troca de arma, macro, munição); escolher aqui preenche o \
                 rascunho, e só o Confirmar monta o frame."
            }
            RemapSection::Other => {
                "a aba de outros é o que sobra: restaurar tecla (apagar a config do slot, sem \
                 opcode próprio) e as teclas avançadas ficam no cartão SnapKey/teclado; \
                 microfone não existe no ch585-codec."
            }
        }
    }
}

/// Quantos botões o firmware expõe em `GET_ALL_BUTTONS`.
pub const BUTTONS: usize = buttons::KEY_COUNT;
/// O maior índice válido (lista de 16: 0..=15).
pub const LAST_BUTTON: u8 = (BUTTONS - 1) as u8;

/// Como a tela pede o alvo: pelo botão (linha da tabela) ou pela função que já
/// está nele. O fornecedor mostra o mesmo pedido em uma frase —
/// "Please select the function or button to configure" — e as duas entradas
/// levam ao mesmo rascunho/Confirmar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickMode {
    /// Primeiro o botão, depois a função.
    #[default]
    ByButton,
    /// Primeiro a função; a tela lista os botões que já a usam.
    ByFunction,
}

impl PickMode {
    pub fn label(self) -> &'static str {
        match self {
            PickMode::ByButton => "configurar por botão",
            PickMode::ByFunction => "configurar por função",
        }
    }

    pub fn toggled(self) -> PickMode {
        match self {
            PickMode::ByButton => PickMode::ByFunction,
            PickMode::ByFunction => PickMode::ByButton,
        }
    }
}

/// A frase do seletor, citada do fornecedor.
pub const PICK_HINT: &str = "selecione a função ou o botão a configurar";

/// Índices cujo valor atual é `function`. A ordem sobe (0..15), a mesma da
/// tabela; função ausente devolve lista vazia, não um botão inventado.
pub fn buttons_using(map: &[ButtonFunction; BUTTONS], function: ButtonFunction) -> Vec<usize> {
    map.iter()
        .enumerate()
        .filter(|(_, current)| **current == function)
        .map(|(index, _)| index)
        .collect()
}

/// As funções prontas que a tela oferece no seletor, na ordem do fornecedor.
/// O texto de cada uma vem de [`ButtonFunction::label`], o mesmo do CLI.
pub fn presets() -> Vec<ButtonFunction> {
    vec![
        ButtonFunction::Left,
        ButtonFunction::Right,
        ButtonFunction::Middle,
        ButtonFunction::Back,
        ButtonFunction::Forward,
        ButtonFunction::ScrollUp,
        ButtonFunction::ScrollDown,
        ButtonFunction::DpiCycle,
        ButtonFunction::DpiUp,
        ButtonFunction::DpiDown,
        ButtonFunction::ProfileCycle,
        ButtonFunction::ProfileUp,
        ButtonFunction::ProfileDown,
        // 枪械切换 (Gun Switch) — `16 01|02|03 00 00`, presente no
        // ch585-codec (`ButtonFunction::GunSwitch`).
        ButtonFunction::GunSwitch {
            step: ch585_codec::buttons::GunStep::Plus,
        },
        ButtonFunction::GunSwitch {
            step: ch585_codec::buttons::GunStep::Minus,
        },
        ButtonFunction::GunSwitch {
            step: ch585_codec::buttons::GunStep::Cycle,
        },
        ButtonFunction::Disabled,
    ]
}

/// O microfone **não existe** no `ch585-codec`: nem o keymapper do bundle
/// (`rN`/`eN`) nem a tabela de funções publicam um código de microfone. A tela
/// declara a ausência; não monta um byte "parecido".
pub const MICROPHONE_ABSENT: &str =
    "Microfone: ausente — o ch585-codec não modela função de microfone (nenhum código em \
     rN/eN nem na tabela do fornecedor), então este app não oferece o controle.";

/// Nome do botão pela posição, sem inventar a função que ele tem.
pub fn button_name(index: usize) -> String {
    format!("botão {index}")
}

/// Valida o índice antes de qualquer frame: 0 e 15 entram, 16 não.
pub fn check_index(index: u8) -> Result<(), String> {
    if index <= LAST_BUTTON {
        Ok(())
    } else {
        Err(format!(
            "botão {index} fora de faixa: o mouse expõe {BUTTONS} botões (0..={LAST_BUTTON})"
        ))
    }
}

/// Menor código HID aceito como alvo da tecla de tiro (`$k.fireKey`).
pub const FIRE_TARGET_MIN: u8 = 0x04;
/// Maior código HID aceito como alvo da tecla de tiro (`0xF2`, como o vendor).
pub const FIRE_TARGET_MAX: u8 = 0xF2;

/// As teclas de jogo que o painel de munição oferece, com o código HID.
pub const FIRE_PRESETS: [(u8, &str); 12] = [
    (0x04, "A"),
    (0x05, "B"),
    (0x06, "C"),
    (0x07, "D"),
    (0x08, "E"),
    (0x09, "F"),
    (0x14, "Q"),
    (0x15, "R"),
    (0x16, "S"),
    (0x1B, "X"),
    (0x1D, "Z"),
    (0x2C, "Espaço"),
];

/// Os botões do mouse que a munição aceita como alvo.
///
/// O fornecedor não limita o alvo a teclas: `fireKeyConfig.targetKeyTypes` é
/// `[H.NORMAL, H.EXTENDED, H.MOUSE]` (`re/vendor/bundle.pretty.js:72580`) e o
/// seletor grava `bytes[2]` da linha escolhida (`:149578-149590`). Na tabela
/// `Ib`, o esquerdo/direito/meio são `01 00 F0/F1/F2 00`, então os três cabem
/// na faixa `0x04..=0xF2` que o codec já valida. Voltar/avançar/roda
/// (`F3`/`F4`/`F5`) ficam fora dessa faixa e o codec os recusaria — a tela
/// não os oferece, em vez de mandar um alvo que viraria erro.
pub const FIRE_MOUSE_PRESETS: [(u8, &str); 3] = [
    (0xF0, "botão esquerdo (mouse)"),
    (0xF1, "botão direito (mouse)"),
    (0xF2, "botão do meio (mouse)"),
];

/// A prova do alvo de mouse, citada para o comportamento não parecer invenção.
pub const FIRE_MOUSE_EVIDENCE: &str = "targetKeyTypes inclui H.MOUSE \
     (bundle.pretty.js:72580) e o alvo é o bytes[2] da tabela \
     (bundle.pretty.js:149578-149590): Mouse Left/Right/Middle = 01 00 F0/F1/F2 00";

/// Nome do alvo, seja tecla de jogo ou botão do mouse.
pub fn fire_target_name(target: u8) -> String {
    FIRE_PRESETS
        .iter()
        .chain(FIRE_MOUSE_PRESETS.iter())
        .find(|(code, _)| *code == target)
        .map(|(_, name)| (*name).to_string())
        .unwrap_or_else(|| format!("0x{target:02X}"))
}

/// A trava do fornecedor: pelo menos um botão tem de continuar sendo o
/// esquerdo.
///
/// Texto original: "At least one button must stay bound to Mouse Left. Assign
/// another button to Left first." (`bundle.pretty.js:4871`). Sem a trava, um
/// clique errado deixa o mouse sem botão esquerdo e o operador não consegue
/// nem confirmar o próximo frame.
pub const LEFT_LOCK_MESSAGE: &str = "pelo menos um botão tem de continuar como mouse \
     esquerdo; vincule outro botão ao esquerdo antes de mudar este (trava do fornecedor, \
     bundle.pretty.js:4871)";

/// Quantos botões estão no mouse esquerdo.
pub fn left_button_count(map: &[ButtonFunction; BUTTONS]) -> usize {
    map.iter()
        .filter(|function| **function == ButtonFunction::Left)
        .count()
}

/// Recusa a mudança que deixaria o mapa sem nenhum botão esquerdo.
///
/// Só é recusado o caso em que `index` é o ÚLTIMO esquerdo: transformar outro
/// botão em esquerdo primeiro libera a troca. `next == Left` nunca é recusado.
pub fn check_left_button_lock(
    map: &[ButtonFunction; BUTTONS],
    index: usize,
    next: ButtonFunction,
) -> Result<(), String> {
    if next == ButtonFunction::Left
        || map.get(index).copied() != Some(ButtonFunction::Left)
        || left_button_count(map) > 1
    {
        return Ok(());
    }
    Err(LEFT_LOCK_MESSAGE.to_string())
}

/// Como um keycode do catálogo vira função de botão, sem mover byte.
///
/// * HID (`00 00 code 00`) → [`ButtonFunction::Key`]; os combos de dois usages
///   (`00 00 E3 2E`) → [`ButtonFunction::Shortcut`], cujo `encode` devolve
///   exatamente os mesmos quatro bytes;
/// * consumer (`03 00 lo hi`) → [`ButtonFunction::Media`] com o código de 16
///   bits little-endian;
/// * mouse (`01 00 F0 00`) → [`ButtonFunction::decode`], que já conhece os sete
///   botões do keymapper;
/// * sistema/firmware → [`ButtonFunction::Raw`], preservado byte a byte. O
///   `ButtonFunction::System` do botão é `FF 00 lo hi`, outro vocabulário: os
///   códigos de sistema do catálogo são `02 xx 00 00` e converter mudaria os
///   bytes, então eles viajam crus.
///
/// O teste percorre as 191 entradas e exige `encode() == keycode.bytes`: é essa
/// igualdade que prova que a grade não inventa função.
pub fn function_for_keycode(keycode: &Keycode) -> ButtonFunction {
    match keycode.category {
        Category::Hid => {
            let [_, first, second, third] = keycode.bytes;
            if first == 0 && second == 0 && third == 0 {
                ButtonFunction::Disabled
            } else if first == 0 && third == 0 {
                ButtonFunction::Key { code: second }
            } else {
                ButtonFunction::Shortcut([first, second, third])
            }
        }
        Category::Consumer => ButtonFunction::Media {
            code: u16::from_le_bytes([keycode.bytes[2], keycode.bytes[3]]),
        },
        Category::Mouse => ButtonFunction::decode(&keycode.bytes),
        Category::System | Category::Firmware => ButtonFunction::Raw(keycode.bytes),
    }
}

/// Um nome que o operador reconhece, sem perder o valor de volta.
pub fn function_label(function: ButtonFunction) -> String {
    let bytes = function.encode();
    if let Some(keycode) = keycodes::KEYCODES.iter().find(|entry| entry.bytes == bytes) {
        return keycode.name.to_string();
    }
    function.label()
}

/// The label the clean UI prints for a button function.
///
/// The codec names the fire key by its HID target ("tecla de tiro 0x04
/// (50 ms × 50)"); with the gate off the interval and the repeat stay and the
/// usage code goes.
pub(crate) fn display_function_label(function: ButtonFunction, debug: bool) -> String {
    let label = function_label(function);
    if debug {
        return label;
    }
    if let ButtonFunction::FireKey {
        delay_ms, repeat, ..
    } = function
    {
        return format!("tecla de tiro ({delay_ms} ms × {repeat})");
    }
    label
}

/// A grade completa do catálogo, cada entrada com a função de botão que os
/// mesmos quatro bytes representam.
pub fn keycode_buttons() -> Vec<(&'static Keycode, ButtonFunction)> {
    keycodes::KEYCODES
        .iter()
        .map(|keycode| (keycode, function_for_keycode(keycode)))
        .collect()
}

/// Rótulo curto da categoria, o mesmo que a grade do keymap usa.
pub fn kind_label(keycode: &Keycode) -> &'static str {
    crate::keycode_picker::category_label(keycode.category)
}

/// Os quatro grupos de preset rápido que o seletor do fornecedor agrupa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuickPreset {
    /// Play/Pause, faixas, stop, mudo e volume.
    #[default]
    Media,
    /// Brilho: ciclo, mais e menos (`0D 02 xx 00`).
    Brightness,
    /// Calculadora (`03 00 92 01`).
    Calculator,
    /// Correio (`03 00 8A 01`).
    Mail,
}

impl QuickPreset {
    pub const ALL: [QuickPreset; 4] = [
        QuickPreset::Media,
        QuickPreset::Brightness,
        QuickPreset::Calculator,
        QuickPreset::Mail,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QuickPreset::Media => "mídia",
            QuickPreset::Brightness => "brilho",
            QuickPreset::Calculator => "calculadora",
            QuickPreset::Mail => "correio",
        }
    }

    /// Os nomes do catálogo que este grupo oferece, na ordem da tabela.
    pub fn names(self) -> Vec<&'static str> {
        match self {
            QuickPreset::Media => vec![
                "Play/ Pause",
                "Scan Next Track",
                "Scan Previous Track",
                "Stop",
                "Mute",
                "Volume Up",
                "Volume Down",
            ],
            QuickPreset::Brightness => {
                vec!["Brightness Loop", "Brightness Inc", "Brightness Dec"]
            }
            QuickPreset::Calculator => vec!["Calculator"],
            QuickPreset::Mail => vec!["Mail"],
        }
    }

    /// As entradas resolvidas contra o catálogo do codec. Um nome que sumisse
    /// da tabela falha aqui, em vez de virar botão vazio na tela.
    pub fn entries(self) -> Result<Vec<(&'static Keycode, ButtonFunction)>, String> {
        self.names()
            .into_iter()
            .map(|name| {
                keycodes::lookup(name)
                    .map(|keycode| (keycode, function_for_keycode(keycode)))
                    .map_err(|_| format!("preset {}: {name} não está no catálogo", self.label()))
            })
            .collect()
    }
}

/// A tecla de tiro ("munição") como `ButtonFunction::FireKey`.
///
/// É o único jeito de o backend de botão exprimir repetição: `fire` no CLI,
/// `0B alvo intervalo repetições` no fio. Os limites são os que o parser do
/// codec aplica; recusar aqui evita um plano que o `encode` mudaria em
/// silêncio (ele prende `delay 0` para 1, o que não é o que o operador pediu).
pub fn fire_key(target: u8, delay_ms: u8, repeat: u8) -> Result<ButtonFunction, String> {
    if !(FIRE_TARGET_MIN..=FIRE_TARGET_MAX).contains(&target) {
        return Err(format!(
            "tecla de tiro 0x{target:02X} fora de 0x{FIRE_TARGET_MIN:02X}..=0x{FIRE_TARGET_MAX:02X}:              o botão não vira plano"
        ));
    }
    if delay_ms == 0 {
        return Err("intervalo 0 ms: use 1..=255 (0 é preso a 1 no fio)".to_string());
    }
    Ok(ButtonFunction::FireKey {
        target,
        delay_ms,
        repeat,
    })
}

/// `true` quando a função é a tecla de tiro.
pub fn is_fire_key(function: ButtonFunction) -> bool {
    matches!(function, ButtonFunction::FireKey { .. })
}

/// O rascunho do painel de munição, por botão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireDraft {
    /// Código HID do alvo.
    pub target: u8,
    /// Intervalo em ms, `1..=255`.
    pub delay_ms: u8,
    /// Repetições; 0 = segurar.
    pub repeat: u8,
}

impl Default for FireDraft {
    fn default() -> Self {
        Self {
            target: 0x04,
            delay_ms: 50,
            repeat: 50,
        }
    }
}

impl FireDraft {
    /// A função pronta, ou o motivo exato.
    pub fn function(self) -> Result<ButtonFunction, String> {
        fire_key(self.target, self.delay_ms, self.repeat)
    }
}

/// Um mapa de exemplo para o modo fixture: nunca é lido de uma placa e a tela
/// diz isso em toda linha.
pub fn fixture_map() -> [ButtonFunction; BUTTONS] {
    let mut map = [ButtonFunction::Disabled; BUTTONS];
    for (index, function) in [
        ButtonFunction::Left,
        ButtonFunction::Right,
        ButtonFunction::Middle,
        ButtonFunction::Back,
        ButtonFunction::Forward,
        ButtonFunction::ScrollUp,
        ButtonFunction::ScrollDown,
        ButtonFunction::DpiCycle,
        ButtonFunction::DpiUp,
        ButtonFunction::DpiDown,
        ButtonFunction::ProfileCycle,
        ButtonFunction::ProfileDown,
        ButtonFunction::ProfileUp,
    ]
    .into_iter()
    .enumerate()
    {
        map[index] = function;
    }
    map
}

/// O frame que a escrita do botão `index` enviaria.
pub fn set_frame(profile: u8, index: u8, function: &ButtonFunction) -> Result<[u8; 64], String> {
    check_index(index)?;
    buttons::set_button(profile, index, function)
        .map(|frame| *frame.report())
        .map_err(|error| error.to_string())
}

/// Um remapeamento pronto: o mapa antes, o mapa depois, o único frame e o
/// índice que ele toca.
#[derive(Clone, Debug, PartialEq)]
pub struct RemapPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub profile: u8,
    pub before: [ButtonFunction; BUTTONS],
    pub after: [ButtonFunction; BUTTONS],
    pub index: u8,
    pub frame: [u8; 64],
    pub dry_run: bool,
    /// `true` quando o mapa de base é um exemplo local, não uma leitura.
    pub fixture: bool,
}

impl RemapPlan {
    /// Monta o plano de um único botão. O índice e a função passam pelo codec
    /// antes de existir frame; função igual à atual não vira plano.
    pub fn prepare(
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        profile: u8,
        before: [ButtonFunction; BUTTONS],
        index: u8,
        function: ButtonFunction,
        dry_run: bool,
        fixture: bool,
    ) -> Result<RemapPlan, String> {
        check_index(index)?;
        let current = before
            .get(index as usize)
            .copied()
            .ok_or_else(|| format!("botão {index} fora do mapa de {BUTTONS}"))?;
        if current == function {
            return Err(format!(
                "{} já está em {}; nada a escrever",
                button_name(index as usize),
                function.label()
            ));
        }
        let frame = set_frame(profile, index, &function)?;
        let mut after = before;
        after[index as usize] = function;
        Ok(RemapPlan {
            vendor_id,
            product_id,
            model: model.into(),
            profile,
            before,
            after,
            index,
            frame,
            dry_run,
            fixture,
        })
    }

    pub fn frame_hex(&self) -> String {
        frame::hex(&self.frame)
    }

    pub fn frame_head_hex(&self) -> String {
        frame::hex(&self.frame[..14])
    }

    pub fn before_label(&self) -> String {
        self.before[self.index as usize].label()
    }

    pub fn after_label(&self) -> String {
        self.after[self.index as usize].label()
    }

    /// `true` quando a base é um exemplo local: nunca vira escrita real.
    pub fn forced_simulation(&self) -> bool {
        self.fixture
    }
}

/// O canal mínimo do remapeamento: ler as 16 funções e enviar um `SET_BUTTON`.
pub trait RemapIo {
    fn read_map(&mut self, profile: u8) -> Result<[ButtonFunction; BUTTONS], String>;
    fn write(&mut self, frame: &[u8; 64]) -> Result<(), String>;
}

impl<'io> writeflow::WriteFlow<dyn RemapIo + 'io> for RemapPlan {
    type Before = [ButtonFunction; BUTTONS];
    type ReadBack = [ButtonFunction; BUTTONS];
    type Mismatch = TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, io: &mut (dyn RemapIo + 'io)) -> Result<Self::Before, String> {
        io.read_map(self.profile)
    }

    fn send_all(&self, io: &mut (dyn RemapIo + 'io)) -> Result<usize, (usize, String)> {
        io.write(&self.frame).map(|_| 1).map_err(|error| (0, error))
    }

    fn reread(&self, io: &mut (dyn RemapIo + 'io)) -> Result<Self::ReadBack, String> {
        io.read_map(self.profile)
    }

    fn compare(&self, got: &Self::ReadBack) -> Verdict<TextMismatch> {
        if got[self.index as usize] == self.after[self.index as usize] {
            Verdict::Landed
        } else {
            Verdict::Mismatch(TextMismatch {
                expected: self.after_label(),
                got: got[self.index as usize].label(),
            })
        }
    }

    fn simulated(&self) -> (Option<Self::Before>, Option<Self::ReadBack>) {
        (Some(self.before), Some(self.after))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemapOutcome {
    pub verdict: Verdict<TextMismatch>,
    pub sent: usize,
    pub before: Option<[ButtonFunction; BUTTONS]>,
    pub read_back: Option<[ButtonFunction; BUTTONS]>,
}

/// Roda o mesmo motor: antes, frame, releitura, comparação.
pub fn execute(io: &mut dyn RemapIo, plan: &RemapPlan) -> RemapOutcome {
    let flow = writeflow::run(plan, io);
    RemapOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// `NullIo` só existe para o dry-run; o motor não o chama quando simula.
impl RemapIo for crate::writeflow::NullIo {
    fn read_map(&mut self, _profile: u8) -> Result<[ButtonFunction; BUTTONS], String> {
        Err("NullIo: leitura simulada não abre o dispositivo".to_string())
    }

    fn write(&mut self, _frame: &[u8; 64]) -> Result<(), String> {
        Err("NullIo: escrita simulada não abre o dispositivo".to_string())
    }
}

/// O diálogo do remapeamento: antes/depois e o frame exato do botão.
pub(crate) fn confirm_view_remap(plan: &RemapPlan) -> ConfirmView {
    let mut view = ConfirmView::new(
        format!(
            "{} — remapeamento de botão ({})",
            plan.model,
            button_name(plan.index as usize)
        ),
        if plan.dry_run {
            confirm_send_label(true).to_string()
        } else {
            "Enviar frame".to_string()
        },
    )
    .row(
        "placa",
        format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id),
    )
    .row("perfil", format!("{}", plan.profile + 1))
    .row("botão", format!("{} de {BUTTONS}", plan.index))
    .row("antes", plan.before_label())
    .row("depois", plan.after_label())
    .frame_caption("frame SET_BUTTON (64 bytes, feature report):")
    .frame(plan.frame_hex())
    .hint(
        "GET_ALL_BUTTONS 0x81 antes · um SET_BUTTON 0x00 · 10 ms antes · 100 ms depois · \
         0x81 de novo e comparação",
    )
    .dry_run(plan.dry_run)
    .dry_run_note("dry-run ligado: este frame NÃO será enviado")
    .warning(
        "Não verificado em hardware: o frame vem do keymapper do fornecedor \
         (ch585-codec/buttons.rs), não de uma escrita provada neste mouse.",
    );
    if plan.forced_simulation() {
        view = view.note("O mapa em tela é um exemplo local (fixture): este plano só simula.");
    }
    view
}

pub(crate) struct RemapPage {
    /// A aba do fornecedor em foco (moldura de navegação das cinco abas).
    pub section: RemapSection,
    /// O mapa lido da placa. `None` = nada lido nesta sessão.
    pub map: Option<[ButtonFunction; BUTTONS]>,
    /// Cópia editável do mapa; só existe depois de uma leitura/fixture.
    pub drafts: Option<[ButtonFunction; BUTTONS]>,
    pub source: Source,
    pub selected: usize,
    pub input: String,
    pub error: Option<String>,
    pub last: Option<(RemapPlan, RemapOutcome)>,
    /// Rascunho da tecla de tiro ("munição") do botão selecionado.
    pub fire: FireDraft,
    /// Lado escolhido no assistente de clique L/R.
    pub click_side: ClickSide,
    /// Id da macro no vínculo macro→botão (0..=63).
    pub macro_id: u16,
    /// Modo da macro: 0 repeat, 1 always, 2 release.
    pub macro_mode: u8,
    /// Seletor função/botão do fornecedor.
    pub pick_mode: PickMode,
    /// Busca da grade completa de keycodes.
    pub keycode_query: String,
}

impl Default for RemapPage {
    fn default() -> Self {
        Self {
            section: RemapSection::Scheme,
            map: None,
            drafts: None,
            source: Source::Device,
            selected: 0,
            input: String::new(),
            error: None,
            last: None,
            fire: FireDraft::default(),
            click_side: ClickSide::Left,
            macro_id: 0,
            macro_mode: 0,
            pick_mode: PickMode::default(),
            keycode_query: String::new(),
        }
    }
}

impl RemapPage {
    pub(crate) fn fixture(&mut self) {
        let map = fixture_map();
        self.map = Some(map);
        self.drafts = Some(map);
        self.source = Source::Capture;
        self.error = None;
        self.input = map[0].label();
    }

    pub(crate) fn load(&mut self, map: [ButtonFunction; BUTTONS]) {
        self.map = Some(map);
        self.drafts = Some(map);
        self.source = Source::Device;
        self.error = None;
        self.selected = self.selected.min(BUTTONS - 1);
        self.input = map[self.selected].label();
    }

    pub(crate) fn clear(&mut self) {
        self.map = None;
        self.drafts = None;
        self.source = Source::Device;
        self.error = None;
        self.last = None;
    }

    pub(crate) fn selected_draft(&self) -> Option<ButtonFunction> {
        self.drafts
            .and_then(|drafts| drafts.get(self.selected).copied())
    }

    pub(crate) fn select(&mut self, index: usize) {
        self.selected = index.min(BUTTONS - 1);
        let function = self
            .drafts
            .and_then(|drafts| drafts.get(self.selected).copied());
        self.input = function
            .map(|function| function.label())
            .unwrap_or_default();
        // O painel de munição abre no que o botão já tem, quando é uma tecla
        // de tiro; fora isso fica o último rascunho.
        if let Some(ButtonFunction::FireKey {
            target,
            delay_ms,
            repeat,
        }) = function
        {
            self.fire = FireDraft {
                target,
                delay_ms,
                repeat,
            };
        }
        // O painel macro abre no vínculo que o botão já tem, quando é uma
        // macro; fora isso mantém o último id/modo escolhido.
        if let Some(ButtonFunction::Macro { id, mode }) = function {
            self.macro_id = id;
            self.macro_mode = mode;
        }
    }

    /// A única porta de edição do rascunho do botão.
    ///
    /// Toda escolha da tela (seletor, grade de keycodes, preset, munição,
    /// macro, clique) passa por aqui, então a trava do botão esquerdo não pode
    /// ser contornada por um caminho esquecido. Um índice fora da tabela e uma
    /// função que deixaria o mouse sem esquerdo voltam como erro nomeado; o
    /// rascunho não muda.
    pub(crate) fn assign(&mut self, index: usize, function: ButtonFunction) -> Result<(), String> {
        if index >= BUTTONS {
            return Err(format!(
                "botão {index} fora de faixa: o mouse expõe {BUTTONS} botões"
            ));
        }
        let drafts = self
            .drafts
            .as_mut()
            .ok_or_else(|| "leia os botões do mouse antes de escolher uma função".to_string())?;
        check_left_button_lock(drafts, index, function)?;
        drafts[index] = function;
        self.input = function_label(function);
        self.error = None;
        Ok(())
    }

    /// Entry point, same swap the other pages use.
    pub(crate) fn ui(&mut self, ui: &mut egui::Ui, app: &mut GuiApp) -> Option<Action> {
        std::mem::swap(&mut app.pages.remap, self);
        app.remap_tab(ui);
        std::mem::swap(&mut app.pages.remap, self);
        None
    }
}

/// CTA de Recuo/Remapeamento sem mouse: um cartão diz o que falta e leva à aba
/// Mouse com a fixture CH585. Devolve `true` no clique.
pub(crate) fn mouse_fixture_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    detail: Option<&str>,
) -> bool {
    let mut open = false;
    widgets::card(ui, theme, "Esta tela precisa de um mouse CH585", None, |ui| {
        ui.label(
            RichText::new(detail.unwrap_or(
                "O recuo por arma e o remapeamento de botões são do mouse CH585. Abra a aba \
                 Mouse com a fixture CH585: nada é lido da placa e toda escrita continua \
                 simulação.",
            ))
            .size(theme.type_scale.small)
            .color(theme.palette.text_muted),
        );
        ui.add_space(theme.spacing.sm);
        if ui.button("Abrir Mouse (fixture CH585)").clicked() {
            open = true;
        }
    });
    open
}

impl GuiApp {
    pub(crate) fn ensure_remap_view(&mut self) {
        if self.pages.remap.map.is_some() {
            return;
        }
        if self.is_demo() {
            self.pages.remap.fixture();
        }
    }

    /// `Ler do mouse` — `GET_ALL_BUTTONS 0x81` no worker.
    pub(crate) fn read_remap_board(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(
                false,
                "esta placa não é um mouse CH585; não há 16 botões a ler",
            );
            return;
        }
        if self.is_demo() {
            self.ensure_remap_view();
            self.note(
                true,
                "remapeamento: mapa de exemplo local (fixture), nenhum HID foi aberto; \
                 toda escrita aqui é dry-run",
            );
            return;
        }
        if let Err(refusal) = gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message_localized());
            return;
        }
        let (tx, rx) = channel();
        let (vid, pid) = (board.vendor_id, board.product_id);
        let profile = self
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::RemapRead(session::read_button_map(vid, pid, profile)));
        });
        if let Err(error) = self.start("lendo as 16 funções dos botões (0x81)", rx) {
            self.note(false, error);
        }
    }

    /// Builds the plan for one button and opens the one dialog.
    pub(crate) fn open_confirm_for_remap(&mut self) {
        let Some(board) = self.board() else {
            self.note(false, "nenhuma placa selecionada");
            return;
        };
        if !board.is_mouse() {
            self.note(false, "esta placa não é um mouse CH585");
            return;
        }
        let Some(before) = self.pages.remap.map else {
            self.note(
                false,
                "leia os botões do mouse antes de remapear: sem o mapa lido não há \"antes\"",
            );
            return;
        };
        let Some(function) = self.pages.remap.selected_draft() else {
            self.note(false, "selecione um botão e uma função antes de confirmar");
            return;
        };
        let index = self.pages.remap.selected as u8;
        // Última linha de defesa: mesmo que um rascunho antigo tenha sido
        // editado por outro caminho, a escrita não deixa o mouse sem esquerdo.
        if let Some(drafts) = self.pages.remap.drafts {
            if let Err(message) = check_left_button_lock(&drafts, index as usize, function) {
                self.note(false, message);
                return;
            }
        }
        let profile = self
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        let fixture = self.pages.remap.source == Source::Capture;
        let dry_run = self.dry_run || self.is_demo();
        match RemapPlan::prepare(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            profile,
            before,
            index,
            function,
            dry_run,
            fixture,
        ) {
            Ok(plan) => {
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Remap(plan.clone()),
                    confirm_view_remap(&plan),
                ));
            }
            Err(error) => self.note(false, error),
        }
    }

    /// The only place a remap confirmation becomes work.
    pub(crate) fn execute_remap_write(&mut self, plan: RemapPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Remap,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Remap, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = execute(&mut writeflow::NullIo, &plan);
            let button = crate::remap_page::button_name(plan.index as usize);
            self.pages.remap.last = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Remap,
                0,
                format!("plano de {button} montado"),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result =
                session::write_remap(&for_thread).map(|outcome| (outcome, for_thread.clone()));
            let _ = tx.send(Msg::RemapWritten(result));
        });
        if let Err(error) = self.start("enviando um SET_BUTTON", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Remap,
                error,
            ));
        }
    }

    /// A faixa das cinco abas do fornecedor. Aba de superfície externa navega
    /// direto para ela; as duas internas só trocam o foco.
    fn remap_section_strip(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        ui.horizontal_wrapped(|ui| {
            for section in RemapSection::ALL {
                let selected = self.pages.remap.section == section;
                // O rótulo do fornecedor fica em `vendor_label()` e no teste; a
                // faixa mostra o PT porque a fonte embarcada não tem CJK (o
                // glifo sairia como caixa vazia).
                let label = section.label();
                let response = ui
                    .selectable_label(selected, RichText::new(label).small())
                    .on_hover_text(section.hint());
                if response.clicked() {
                    self.pages.remap.section = section;
                    if let Some(tab) = section.nav_target() {
                        self.tab = tab;
                    }
                }
            }
        });
        ui.label(
            RichText::new(format!(
                "superfície desta aba: {}",
                self.pages.remap.section.surface().label()
            ))
            .size(theme.type_scale.micro)
            .color(p.text_muted),
        );
    }

    /// Cartão das abas cuja superfície é outra tela: diz onde ela está e leva
    /// até lá. Nenhum campo aqui escreve; o caminho de escrita é o de sempre.
    fn remap_pointer_section(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let section = self.pages.remap.section;
        let surface = section.surface();
        widgets::card(
            ui,
            &theme,
            section.label(),
            Some(section.surface().label()),
            |ui| {
                ui.label(
                    RichText::new(section.hint())
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                ui.add_space(theme.spacing.xs);
                ui.label(
                    RichText::new(format!("superfície real: {}", surface.label()))
                        .size(theme.type_scale.small)
                        .color(p.text),
                );
                if section == RemapSection::Other && crate::debug::enabled() {
                    ui.label(
                        RichText::new(format!(
                            "restaurar tecla: slot `{}` (apaga a config do slot; o fornecedor não \
                             tem opcode próprio de restore)",
                            frame::hex(&crate::snapkey_page::restore_key_bytes())
                        ))
                        .monospace()
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
                if crate::debug::enabled() {
                    ui.label(
                        RichText::new(MICROPHONE_ABSENT)
                            .size(theme.type_scale.micro)
                            .color(p.warn),
                    );
                }
                if let Some(tab) = section.nav_target() {
                    ui.add_space(theme.spacing.xs);
                    let open_label = match tab {
                        Tab::Recoil => "Abrir a aba Recuo",
                        _ => "Abrir o cartão SnapKey no Teclado",
                    };
                    if widgets::primary_button_enabled(
                        ui,
                        &theme,
                        true,
                        open_label,
                        "leva à superfície onde a escrita já existe",
                    )
                    .clicked()
                    {
                        self.tab = tab;
                    }
                }
            },
        );
    }

    /// `功能`: o vocabulário de função que a tabela já aplica. Clicar escolhe a
    /// função no rascunho do botão selecionado e volta para `键方案`, onde o
    /// único Confirmar monta o frame — esta aba não tem escritor próprio.
    fn remap_function_section(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let debug = crate::debug::enabled();
        let profile = self
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        let current = self.pages.remap.selected;
        let selected = self.pages.remap.selected_draft();
        let mut apply: Option<ButtonFunction> = None;
        widgets::card(
            ui,
            &theme,
            "Funções",
            Some("vocabulário do backend, aplicado ao botão em foco"),
            |ui| {
                ui.label(
                    RichText::new(format!(
                        "botão em foco: {} · escolher uma função preenche o rascunho e volta \
                         para a tabela; nada é enviado sem o Confirmar de lá",
                        button_name(current)
                    ))
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.add_space(theme.spacing.xs);
                egui::Grid::new("tabela-funcoes-remapeamento")
                    .num_columns(3)
                    .spacing([12.0, 3.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for header in [
                            "função",
                            if debug { "frame SET_BUTTON" } else { "" },
                            "",
                        ] {
                            ui.label(
                                RichText::new(header).small().strong().color(p.text_muted),
                            );
                        }
                        ui.end_row();
                        for function in presets() {
                            let active = selected == Some(function);
                            ui.label(
                                RichText::new(function.label())
                                    .small()
                                    .color(if active { p.text } else { p.text_muted }),
                            );
                            if debug {
                                let frame_text = set_frame(profile, current as u8, &function)
                                    .map(|frame| frame::hex(&frame[..10]))
                                    .unwrap_or_else(|error| error);
                                ui.label(
                                    RichText::new(format!("{frame_text} …"))
                                        .monospace()
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                            } else {
                                ui.label("");
                            }
                            if ui
                                .add_enabled(!active, egui::Button::new("usar"))
                                .on_disabled_hover_text("o botão já está nessa função")
                                .on_hover_text(
                                    "preenche o rascunho e volta para a tabela; o frame só sai \
                                     no Confirmar",
                                )
                                .clicked()
                            {
                                apply = Some(function);
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(theme.spacing.sm);
                ui.separator();
                if debug {
                    ui.label(
                        RichText::new("presets rápidos (bytes do fornecedor, no botão em foco)")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                }
                let mut preset_error: Option<String> = None;
                for preset in QuickPreset::ALL {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(preset.label())
                                .size(theme.type_scale.small)
                                .color(p.text),
                        );
                        match preset.entries() {
                            Ok(entries) => {
                                for (keycode, function) in entries {
                                    if ui
                                        .small_button(kind_label(keycode))
                                        .on_hover_text(format!(
                                            "{} · {}",
                                            keycode.name,
                                            frame::hex(&function.encode())
                                        ))
                                        .clicked()
                                    {
                                        apply = Some(function);
                                    }
                                }
                            }
                            Err(error) => preset_error = Some(error),
                        }
                    });
                }
                if let Some(error) = &preset_error {
                    ui.label(RichText::new(error).small().color(p.danger));
                }
                ui.add_space(theme.spacing.sm);
                ui.separator();
                ui.label(
                    RichText::new(
                        "grade completa de keycodes: as 191 entradas do catálogo do codec, com \
                         busca por nome ou apelido (inclusive o nome chinês)",
                    )
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("busca")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pages.remap.keycode_query)
                            .hint_text("volume · calculadora · mouse left")
                            .desired_width(220.0),
                    );
                });
                let found = crate::keycode_picker::search(&self.pages.remap.keycode_query, None);
                ui.label(
                    RichText::new(format!("{} entrada(s) na grade", found.len()))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                );
                egui::ScrollArea::vertical()
                    .id_salt("grade-keycodes-remapeamento")
                    .max_height(190.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for keycode in found {
                                let function = function_for_keycode(keycode);
                                let picked = selected == Some(function);
                                let hover = format!(
                                    "{} · {} · {}",
                                    keycode.name,
                                    kind_label(keycode),
                                    frame::hex(&function.encode())
                                );
                                if ui
                                    .selectable_label(
                                        picked,
                                        RichText::new(keycode.name).small(),
                                    )
                                    .on_hover_text(hover)
                                    .clicked()
                                {
                                    apply = Some(function);
                                }
                            }
                        });
                    });
            },
        );
        if let Some(function) = apply {
            if let Err(message) = self.pages.remap.assign(current, function) {
                self.pages.remap.error = Some(message);
            }
            self.pages.remap.section = RemapSection::Scheme;
        }
    }

    /// CTA de Recuo/Remapeamento: abre a aba Mouse e carrega a fixture CH585.
    /// A transição fica num método só para o teste medir antes/depois.
    pub(crate) fn open_mouse_fixture(&mut self) {
        self.tab = Tab::Mouse;
        self.enter_mouse_demo();
    }

    /// The tab body.
    pub(crate) fn remap_tab(&mut self, ui: &mut egui::Ui) {
        // The CH585 fixture fills the page when the tab is opened in demo mode.
        self.ensure_remap_view();
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(if debug {
                "Remapeamento de botões: os 16 botões do mouse, a função de cada um \
                 e o frame SET_BUTTON que sai. Cada escrita: GET_ALL_BUTTONS 0x81, um frame, \
                 0x81 de novo e comparação."
            } else {
                "Remapeamento de botões: os 16 botões do mouse e a função de cada um. Cada \
                 escrita relê o mapa antes e depois e compara."
            })
            .small()
            .color(p.text_muted),
        );
        ui.add_space(6.0);
        self.remap_section_strip(ui, &theme);
        ui.add_space(6.0);

        let Some(board) = self.board() else {
            if mouse_fixture_card(ui, &theme, None) {
                self.open_mouse_fixture();
            }
            return;
        };
        if !board.is_mouse() {
            let detail = format!(
                "{} ({}) está selecionado e o catálogo não o resolve como mouse CH585, então \
                 não há 16 botões para remapear. Abra a aba Mouse com a fixture CH585: nada é \
                 lido da placa e toda escrita continua simulação.",
                board.model,
                board.usb()
            );
            if mouse_fixture_card(ui, &theme, Some(&detail)) {
                self.open_mouse_fixture();
            }
            return;
        }

        ui.label(
            RichText::new(
                "Selecione o botão e a função a configurar; o plano só é montado depois da \
                 confirmação, e a releitura confere o que a placa devolveu.",
            )
            .small()
            .color(p.text_muted),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if widgets::primary_button_enabled(
                ui,
                &theme,
                !self.is_demo() && self.job.is_none(),
                "Ler do mouse",
                if self.is_demo() {
                    "modo fixture: o mapa em tela já é o exemplo local; não há HID para ler"
                } else {
                    "uma leitura já está em andamento"
                },
            )
            .clicked()
            {
                self.read_remap_board();
            }
            if self.pages.remap.source == Source::Capture && debug {
                ui.label(
                    RichText::new("mapa de exemplo local (fixture): nenhum HID aberto")
                        .small()
                        .color(p.warn),
                );
            }
        });
        if let Some(error) = &self.pages.remap.error {
            ui.label(RichText::new(error).small().color(p.danger));
        }
        ui.add_space(6.0);

        // A aba cuja superfície é outra tela não duplica o escritor: mostra
        // onde a superfície está e leva até ela.
        if matches!(
            self.pages.remap.section,
            RemapSection::Combo | RemapSection::Recoil | RemapSection::Other
        ) {
            self.remap_pointer_section(ui, &theme);
            return;
        }

        let Some(drafts) = self.pages.remap.drafts else {
            ui.label(
                RichText::new(
                    "Nenhum mapa nesta sessão. Clique em \"Ler do mouse\" para ver as 16 \
                     funções; sem leitura, não existe \"antes\" para a escrita.",
                )
                .color(p.text_muted),
            );
            return;
        };

        if self.pages.remap.section == RemapSection::Function {
            self.remap_function_section(ui, &theme);
            return;
        }

        let profile = self
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .map(|view| view.draft.onboard_profile)
            .unwrap_or(0);
        let mut select: Option<usize> = None;
        egui::Grid::new("tabela-botoes")
            .num_columns(4)
            .spacing([10.0, 3.0])
            .striped(true)
            .show(ui, |ui| {
                for header in [
                    "botão",
                    "função atual",
                    if debug { "frame SET_BUTTON" } else { "" },
                    "",
                ] {
                    ui.label(RichText::new(header).small().strong().color(p.text_muted));
                }
                ui.end_row();
                for index in 0..BUTTONS {
                    let function = drafts[index];
                    let selected = self.pages.remap.selected == index;
                    let name = button_name(index);
                    if ui
                        .selectable_label(selected, RichText::new(&name).small())
                        .clicked()
                    {
                        select = Some(index);
                    }
                    ui.label(
                        RichText::new(display_function_label(function, debug))
                            .small()
                            .color(p.text),
                    );
                    if debug {
                        let frame_text = set_frame(profile, index as u8, &function)
                            .map(|frame| frame::hex(&frame[..10]))
                            .unwrap_or_else(|error| error);
                        ui.label(
                            RichText::new(format!("{frame_text} …"))
                                .monospace()
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                        );
                    } else {
                        ui.label("");
                    }
                    let dirty = self
                        .pages
                        .remap
                        .map
                        .map(|map| map[index] != function)
                        .unwrap_or(false);
                    if dirty {
                        widgets::pill(ui, &theme, "alterado", PillTone::Warn);
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        if let Some(index) = select {
            self.pages.remap.select(index);
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(PICK_HINT)
                    .small()
                    .color(p.text_muted),
            );
            let mode = self.pages.remap.pick_mode;
            for candidate in [PickMode::ByButton, PickMode::ByFunction] {
                if ui
                    .selectable_label(mode == candidate, RichText::new(candidate.label()).small())
                    .clicked()
                {
                    self.pages.remap.pick_mode = candidate;
                }
            }
        });
        if self.pages.remap.pick_mode == PickMode::ByFunction {
            let current_function = self
                .pages
                .remap
                .drafts
                .as_ref()
                .and_then(|drafts| drafts.get(self.pages.remap.selected))
                .copied();
            let using = current_function
                .and_then(|function| {
                    self.pages
                        .remap
                        .drafts
                        .as_ref()
                        .map(|drafts| buttons_using(drafts, function))
                })
                .unwrap_or_default();
            ui.label(
                RichText::new(if using.is_empty() {
                    "nenhum botão usa a função do rascunho atual".to_string()
                } else {
                    format!(
                        "botões que já usam esta função: {}",
                        using
                            .iter()
                            .map(|index| button_name(*index))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .size(theme.type_scale.micro)
                .color(p.text_faint),
            );
        }
        let current = self.pages.remap.selected;
        ui.label(
            RichText::new(if debug {
                format!(
                    "{} · escolha a função (vocabulário do backend) ou digite o nome da CLI",
                    button_name(current)
                )
            } else {
                format!("{} · escolha a função para este botão", button_name(current))
            })
            .small()
            .color(p.text_muted),
        );
        ui.horizontal(|ui| {
            let selected_label = self
                .pages
                .remap
                .selected_draft()
                .map(|function| display_function_label(function, debug))
                .unwrap_or_else(|| "—".to_string());
            egui::ComboBox::from_id_salt("funcao-botao")
                .selected_text(RichText::new(selected_label).small())
                .width(190.0)
                .show_ui(ui, |ui| {
                    for function in presets() {
                        let picked = self.pages.remap.selected_draft() == Some(function);
                        if ui
                            .selectable_label(
                                picked,
                                RichText::new(display_function_label(function, debug)).small(),
                            )
                            .clicked()
                        {
                            if let Err(message) = self.pages.remap.assign(current, function) {
                                self.pages.remap.error = Some(message);
                            }
                        }
                    }
                });
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.pages.remap.input)
                    .hint_text(if debug {
                        "forward · dpi+ · macro:3 · shortcut:0xE0,0x04"
                    } else {
                        "forward · dpi+ · macro:3"
                    })
                    .desired_width(230.0),
            );
            if response.changed() {
                let text = self.pages.remap.input.clone();
                match buttons::parse_function(&text) {
                    Ok(function) => {
                        if let Err(message) = self.pages.remap.assign(current, function) {
                            self.pages.remap.error = Some(message);
                        }
                    }
                    Err(error) => {
                        self.pages.remap.error = Some(format!("função {text:?}: {error}"));
                    }
                }
            }
        });
        if debug {
            ui.label(
                RichText::new(MICROPHONE_ABSENT)
                    .size(theme.type_scale.micro)
                    .color(p.warn),
            );
        }
        let Some(selected) = self.pages.remap.drafts.map(|drafts| drafts[current]) else {
            return;
        };
        if debug {
            ui.label(
                RichText::new(match set_frame(profile, current as u8, &selected) {
                    Ok(frame) => format!("frame exato: {}", frame::hex(&frame)),
                    Err(error) => format!("sem frame: {error}"),
                })
                .monospace()
                .size(theme.type_scale.micro)
                .color(p.text_muted),
            );
        }
        ui.add_space(6.0);
        let changed = self
            .pages
            .remap
            .map
            .map(|map| map[current] != selected)
            .unwrap_or(false);
        let enabled = changed && self.job.is_none();
        if widgets::primary_button_enabled(
            ui,
            &theme,
            enabled,
            &format!("Aplicar no {}…", button_name(current)),
            if !changed {
                "o botão já está nessa função; escolha outra"
            } else {
                "espere o trabalho atual terminar"
            },
        )
        .clicked()
        {
            self.open_confirm_for_remap();
        }

        // -------------------------------------------------- jogo: munição
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Munição e recuo (jogo)")
                        .size(theme.type_scale.small)
                        .color(p.text)
                        .strong(),
                );
                ui.label(
                    RichText::new(if debug {
                        "Munição: tecla de tiro do vocabulário do backend — o botão passa a \
                         repetir a tecla escolhida a cada intervalo, como `fire:0x04:50:50` \
                         no CLI. Não é um macro: o frame é o `ButtonFunction::FireKey`."
                    } else {
                        "Munição: o botão passa a repetir a tecla escolhida a cada intervalo, \
                         pelo número de repetições configurado."
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                let fire = &mut self.pages.remap.fire;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("tecla alvo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    let target_label = fire_target_name(fire.target);
                    egui::ComboBox::from_id_salt("fire-alvo")
                        .selected_text(RichText::new(target_label).small())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for (code, name) in FIRE_PRESETS {
                                let label = if debug {
                                    format!("{name} · 0x{code:02X}")
                                } else {
                                    name.to_string()
                                };
                                ui.selectable_value(&mut fire.target, code, label);
                            }
                            ui.separator();
                            if debug {
                                ui.label(
                                    RichText::new("botões do mouse (targetKeyTypes H.MOUSE)")
                                        .size(theme.type_scale.micro)
                                        .color(p.text_muted),
                                );
                            }
                            for (code, name) in FIRE_MOUSE_PRESETS {
                                let label = if debug {
                                    format!("{name} · 0x{code:02X}")
                                } else {
                                    name.to_string()
                                };
                                ui.selectable_value(&mut fire.target, code, label);
                            }
                        });
                    ui.label(
                        RichText::new("intervalo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut fire.delay_ms)
                            .range(1..=255)
                            .speed(1.0)
                            .suffix(" ms"),
                    );
                    ui.label(
                        RichText::new("repetições")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut fire.repeat)
                            .range(0..=255)
                            .speed(1.0),
                    );
                    ui.label(
                        RichText::new("0 = segurar")
                            .size(theme.type_scale.micro)
                            .color(p.text_faint),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    match self.pages.remap.fire.function() {
                        Ok(function) => {
                            ui.label(
                                RichText::new(if debug {
                                    format!(
                                        "{} · frame {}",
                                        function.label(),
                                        set_frame(profile, current as u8, &function)
                                            .map(|frame| frame::hex(&frame[..10]))
                                            .unwrap_or_else(|error| error)
                                    )
                                } else {
                                    display_function_label(function, debug)
                                })
                                .monospace()
                                .size(theme.type_scale.micro)
                                .color(p.text_muted),
                            );
                        }
                        Err(error) => {
                            ui.label(
                                RichText::new(error)
                                    .size(theme.type_scale.small)
                                    .color(p.danger),
                            );
                        }
                    }
                    if ui.button("Usar neste botão").clicked() {
                        match self.pages.remap.fire.function() {
                            Ok(function) => {
                                if let Err(message) = self.pages.remap.assign(current, function) {
                                    self.pages.remap.error = Some(message);
                                }
                            }
                            Err(error) => self.pages.remap.error = Some(error),
                        }
                    }
                });
                ui.add_space(4.0);
                if debug {
                    ui.label(
                        RichText::new(format!(
                            "alvo do mouse: {FIRE_MOUSE_EVIDENCE}; voltar/avançar/roda (F3–F5) \
                             ficam fora de 0x04..=0xF2 e não são oferecidos"
                        ))
                        .size(theme.type_scale.micro)
                        .color(p.text_faint),
                    );
                }
                ui.label(
                    RichText::new(click_assist::recoil_pointer_note(crate::debug::enabled()))
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
            });

        // -------------------------------------------------- clique L/R
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Assistente de clique L/R")
                        .size(theme.type_scale.small)
                        .color(p.text)
                        .strong(),
                );
                ui.label(
                    RichText::new(if debug {
                        "Vincula o clique esquerdo ou direito a um dos 16 botões (teclas) do \
                         mouse. O frame é o do backend: `ButtonFunction::Left` = \
                         `01 00 F0 00`, `ButtonFunction::Right` = `01 00 F1 00` \
                         (keymapper rN). O botão escolhido na tabela acima é o alvo."
                    } else {
                        "Vincula o clique esquerdo ou direito a um dos 16 botões (teclas) do \
                         mouse. O botão escolhido na tabela acima é o alvo."
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                let mut side = self.pages.remap.click_side;
                ui.horizontal(|ui| {
                    for candidate in ClickSide::ALL {
                        let selected = side == candidate;
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(150.0, 38.0), Sense::click());
                        let fill = if selected { p.accent } else { p.surface };
                        ui.painter().rect_filled(rect, theme.radius.md(), fill);
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            candidate.label(),
                            FontId::new(theme.type_scale.small, FontFamily::Proportional),
                            if selected { p.accent_text } else { p.text },
                        );
                        if response.clicked() {
                            side = candidate;
                        }
                    }
                });
                match click_assist::click_bind(profile, current as u8, side) {
                    Ok(frame) => {
                        ui.label(
                            RichText::new(if debug {
                                format!(
                                    "{} no {} · frame {}",
                                    side.label(),
                                    button_name(current),
                                    frame::hex(&frame[..12])
                                )
                            } else {
                                format!("{} no {}", side.label(), button_name(current))
                            })
                            .monospace()
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                    Err(error) => {
                        ui.label(
                            RichText::new(error.to_string())
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                    }
                }
                let bind = ui.button(format!(
                    "Vincular {} ao {}",
                    side.label(),
                    button_name(current)
                ));
                if bind.clicked() {
                    match click_assist::click_bind(profile, current as u8, side) {
                        Ok(_) => {
                            if let Err(message) = self.pages.remap.assign(current, side.function())
                            {
                                self.pages.remap.error = Some(message);
                            }
                        }
                        Err(error) => self.pages.remap.error = Some(error.to_string()),
                    }
                }
                self.pages.remap.click_side = side;
            });

        // -------------------------------------------------- macro por botão
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_sunken)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(theme.radius.md())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(crate::cjk::text("Macro por botão (键方案)"))
                        .size(theme.type_scale.small)
                        .color(p.text)
                        .strong(),
                );
                ui.label(
                    RichText::new(if debug {
                        format!(
                            "O vínculo botão→macro existe no codec: `ButtonFunction::Macro` grava \
                             `09 modo idLo idHi` (keymapper rN). O id é o da macro da aba Macro, \
                             limitado a 0..={} (macro_slots::MACRO_ID_MAX); o modo é 0 repeat, \
                             1 always ou 2 release. Id/modo fora da faixa é recusado com erro \
                             tipado, nunca arredondado.",
                            ch585_codec::macro_slots::MACRO_ID_MAX
                        )
                    } else {
                        format!(
                            "Liga o botão a uma macro criada na aba Macro, com id de 0 a {}. O \
                             modo é repeat (repete enquanto segura), always ou release (dispara ao \
                             soltar); id ou modo fora da faixa é recusado.",
                            ch585_codec::macro_slots::MACRO_ID_MAX
                        )
                    })
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
                );
                let mut id = self.pages.remap.macro_id;
                let mut mode = self.pages.remap.macro_mode;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("macro id")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    ui.add(
                        egui::DragValue::new(&mut id)
                            .range(0..=u16::from(ch585_codec::macro_slots::MACRO_ID_MAX))
                            .speed(1.0),
                    );
                    ui.label(
                        RichText::new("modo")
                            .size(theme.type_scale.small)
                            .color(p.text_muted),
                    );
                    egui::ComboBox::from_id_salt("macro-modo")
                        .selected_text(match mode {
                            0 => "repeat",
                            1 => "always",
                            2 => "release",
                            _ => "fora de faixa",
                        })
                        .show_ui(ui, |ui| {
                            for (value, label) in [(0u8, "repeat"), (1, "always"), (2, "release")] {
                                ui.selectable_value(&mut mode, value, label);
                            }
                        });
                });
                let preview = click_assist::macro_function(id, mode).and_then(|_| {
                    click_assist::macro_bind(profile, current as u8, id, mode)
                        .map_err(|error| error)
                });
                match preview {
                    Ok(frame) => {
                        ui.label(
                            RichText::new(if debug {
                                format!(
                                    "macro {id} ({}) no {} · frame {}",
                                    match mode {
                                        0 => "repeat",
                                        1 => "always",
                                        _ => "release",
                                    },
                                    button_name(current),
                                    frame::hex(&frame[..12])
                                )
                            } else {
                                format!(
                                    "macro {id} ({}) no {}",
                                    match mode {
                                        0 => "repeat",
                                        1 => "always",
                                        _ => "release",
                                    },
                                    button_name(current)
                                )
                            })
                            .monospace()
                            .size(theme.type_scale.micro)
                            .color(p.text_muted),
                        );
                    }
                    Err(error) => {
                        ui.label(
                            RichText::new(error.to_string())
                                .size(theme.type_scale.small)
                                .color(p.danger),
                        );
                    }
                }
                if ui
                    .button(format!("Vincular macro ao {}", button_name(current)))
                    .clicked()
                {
                    match click_assist::macro_function(id, mode) {
                        Ok(function) => {
                            if let Err(message) = self.pages.remap.assign(current, function) {
                                self.pages.remap.error = Some(message);
                            }
                        }
                        Err(error) => self.pages.remap.error = Some(error.to_string()),
                    }
                }
                self.pages.remap.macro_id = id;
                self.pages.remap.macro_mode = mode;
            });

        if let Some((plan, outcome)) = &self.pages.remap.last {
            ui.add_space(8.0);
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "último remapeamento · {} · antes {} → depois {}",
                    button_name(plan.index as usize),
                    plan.before_label(),
                    plan.after_label()
                ))
                .small()
                .color(p.text_muted),
            );
            match &outcome.verdict {
                Verdict::Simulated => {
                    ui.label(
                        RichText::new("dry-run: nada foi enviado; este é o frame que sairia")
                            .color(p.accent_text),
                    );
                }
                Verdict::Landed => {
                    ui.label(
                        RichText::new("read-back confere: o mouse aceitou a função").color(p.ok),
                    );
                }
                Verdict::Mismatch(mismatch) => {
                    ui.label(
                        RichText::new(format!(
                            "a leitura de volta não confere — esperado {}, lido {}",
                            mismatch.expected, mismatch.got
                        ))
                        .color(p.danger),
                    );
                }
                Verdict::Canceled => {
                    ui.label(RichText::new("cancelado; nada foi confirmado").color(p.text_muted));
                }
                Verdict::Failed(error) => {
                    ui.label(RichText::new(format!("falhou: {error}")).color(p.danger));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_cta_moves_from_the_empty_state_to_the_fixture() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.tab = Tab::Recoil;
        // ANTES: sem mouse, sem fixture CH585, nenhum mapa.
        assert_ne!(app.tab, Tab::Mouse);
        assert!(!matches!(app.selection, Some(Selection::MouseDemo)));
        assert!(app.pages.mouse.mouse_view.is_none());
        assert!(app.pages.remap.drafts.is_none());
        // CTA: abre Mouse e carrega a fixture CH585.
        app.open_mouse_fixture();
        // DEPOIS: aba Mouse, fixture carregada, escrita em simulação.
        assert_eq!(app.tab, Tab::Mouse);
        assert!(matches!(app.selection, Some(Selection::MouseDemo)));
        assert!(app.is_demo());
        let view = app.pages.mouse.mouse_view.as_ref().expect("fixture");
        assert_eq!(view.source, Source::Capture);
        assert!(app.dry_run, "a fixture não pode liberar escrita real");
    }

    #[test]
    fn the_empty_states_do_not_send_the_operator_to_a_missing_selector() {
        let remap = include_str!("remap_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(!remap.contains("seletor de dispositivo"), "beco sem saída");
        assert!(
            remap.contains("Abrir Mouse (fixture CH585)"),
            "CTA da fixture ausente"
        );
        let recoil = include_str!("recoil_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(!recoil.contains("seletor de dispositivo"), "beco sem saída");
        assert!(
            recoil.contains("mouse_fixture_card("),
            "Recuo não usa o cartão com CTA"
        );
    }

    #[test]
    fn the_function_selector_lists_the_buttons_that_already_use_it() {
        let mut map = fixture_map();
        map[2] = ButtonFunction::DpiUp;
        map[7] = ButtonFunction::DpiUp;
        let using = buttons_using(&map, ButtonFunction::DpiUp);
        assert!(using.contains(&2));
        assert!(using.contains(&7));
        assert!(using.iter().all(|index| map[*index] == ButtonFunction::DpiUp));
        assert_eq!(using.len(), 3, "o fixture já tinha um DpiUp");
        assert!(buttons_using(&map, ButtonFunction::Left).is_empty()
            || buttons_using(&map, ButtonFunction::Left)
                .iter()
                .all(|index| map[*index] == ButtonFunction::Left));
        assert_eq!(PickMode::ByButton.toggled(), PickMode::ByFunction);
        assert_eq!(PickMode::ByFunction.toggled(), PickMode::ByButton);
        assert!(PICK_HINT.contains("função ou o botão"));
    }

    fn plan(index: u8, function: ButtonFunction) -> RemapPlan {
        RemapPlan::prepare(
            0x3151,
            0x503A,
            "EPOMAKER EM5 PRO",
            0,
            fixture_map(),
            index,
            function,
            true,
            true,
        )
        .expect("plano de teste")
    }

    #[test]
    fn the_index_range_is_checked_at_zero_fifteen_and_sixteen() {
        let left = ButtonFunction::Left;
        assert!(set_frame(0, 0, &left).is_ok(), "0 é um botão válido");
        assert!(
            set_frame(0, 15, &ButtonFunction::Disabled).is_ok(),
            "15 é o último"
        );
        let error = set_frame(0, 16, &ButtonFunction::Disabled)
            .expect_err("16 não existe no bloco de 16 botões");
        assert!(error.contains("fora de faixa"), "{error}");
        assert!(check_index(0).is_ok());
        assert!(check_index(15).is_ok());
        assert!(check_index(16).is_err());
        assert_eq!(LAST_BUTTON, 15);
        assert_eq!(BUTTONS, 16);
    }

    #[test]
    fn a_plan_carries_one_frame_and_the_exact_before_after() {
        let plan = plan(15, ButtonFunction::Forward);
        assert_eq!(plan.before[15], ButtonFunction::Disabled);
        assert_eq!(plan.after[15], ButtonFunction::Forward);
        assert_eq!(plan.before_label(), "desabilitado");
        assert_eq!(plan.after_label(), "avançar");
        // O frame é o SET_BUTTON: opcode 0x00, índice no byte 1 e o corpo em 8..12.
        let head = plan.frame_head_hex();
        assert!(head.starts_with("00 0f 00 00 00 00 00"), "{head}");
        let body = plan.frame[8..12].to_vec();
        assert_eq!(body, ButtonFunction::Forward.encode());
        assert_eq!(plan.dry_run, true, "o plano de teste nasce em dry-run");
    }

    #[test]
    fn a_button_that_already_has_the_function_does_not_become_a_plan() {
        let error = RemapPlan::prepare(
            0x3151,
            0x503A,
            "EM5 PRO",
            0,
            fixture_map(),
            0,
            ButtonFunction::Left,
            true,
            true,
        )
        .expect_err("função igual não escreve");
        assert!(error.contains("já está"), "{error}");
    }

    #[test]
    fn the_same_write_engine_simulates_without_touching_the_device() {
        let plan = plan(3, ButtonFunction::Forward);
        let outcome = execute(&mut writeflow::NullIo, &plan);
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(outcome.sent, 0, "dry-run não envia");
        assert_eq!(outcome.before, Some(plan.before));
        assert_eq!(outcome.read_back, Some(plan.after));
        let view = confirm_view_remap(&plan);
        assert!(view.dry_run);
        assert_eq!(view.primary, "Simular (nada é enviado)");
        assert!(view.frames.iter().any(|line| line.starts_with("00 03")));
        assert!(view.warning.unwrap_or_default().contains("Não verificado"));
    }

    #[test]
    fn the_fire_key_is_the_backend_vocabulary_and_checks_its_own_bounds() {
        // 0x04 (A) e 0xF2 são os extremos que o parser do codec aceita.
        let fire = fire_key(0x04, 50, 50).expect("alvo mínimo");
        assert!(is_fire_key(fire));
        assert_eq!(
            fire.encode(),
            [0x0B, 0x04, 50, 50],
            "火力键 = 0B alvo int rep"
        );
        assert!(fire.label().contains("tiro"));
        assert!(fire_key(0xF2, 255, 0).is_ok());
        let low = fire_key(0x03, 50, 50).expect_err("abaixo do alvo mínimo");
        assert!(low.contains("fora de"), "{low}");
        let high = fire_key(0xF3, 50, 50).expect_err("acima do alvo máximo");
        assert!(high.contains("fora de"), "{high}");
        let zero = fire_key(0x04, 0, 50).expect_err("0 ms não é atraso");
        assert!(zero.contains("1..=255"), "{zero}");
        // O rascunho é a mesma porta: nada de um segundo caminho de validação.
        let draft = FireDraft {
            target: 0x1D,
            delay_ms: 30,
            repeat: 0,
        };
        assert_eq!(
            draft.function().expect("draft"),
            ButtonFunction::FireKey {
                target: 0x1D,
                delay_ms: 30,
                repeat: 0,
            }
        );
        assert!(FireDraft {
            target: 0x01,
            delay_ms: 30,
            repeat: 0
        }
        .function()
        .is_err());
    }

    #[test]
    fn a_fire_key_plan_lands_on_the_index_it_was_built_for() {
        for index in [0u8, 15] {
            let plan = RemapPlan::prepare(
                0x3151,
                0x503A,
                "EM5 PRO",
                0,
                fixture_map(),
                index,
                fire_key(0x04, 50, 50).expect("fire"),
                true,
                true,
            )
            .expect("plano de tiro");
            assert_eq!(plan.index, index);
            // O frame carrega o índice do botão no byte 1 e o corpo do
            // `FireKey` em 8..12 — o mesmo leiaute do SET_BUTTON.
            assert_eq!(plan.frame[1], index);
            assert_eq!(
                plan.frame[8..12].to_vec(),
                vec![0x0B, 0x04, 50, 50],
                "botão {index}"
            );
        }
        // 16 continua não sendo um botão, mesmo com a função de jogo.
        assert!(RemapPlan::prepare(
            0x3151,
            0x503A,
            "EM5 PRO",
            0,
            fixture_map(),
            16,
            fire_key(0x04, 50, 50).expect("fire"),
            true,
            true,
        )
        .is_err());
    }

    #[test]
    fn a_button_can_be_a_key_a_macro_or_a_function_through_the_same_keymapper() {
        use crate::click_assist::macro_function;

        // A keyboard key: the existing `rN` path writes the HID code.
        let key = buttons::parse_function("key:0x04").expect("tecla A");
        let key_plan = plan(7, key);
        assert_eq!(key_plan.frame[1], 7, "índice do botão no SET_BUTTON");
        assert_eq!(key_plan.frame[8..12].to_vec(), key.encode());
        assert!(key_plan.after_label().to_lowercase().contains("tecla"));

        // A macro: `09 modo idLo idHi`, id inside MACRO_ID_MAX.
        let macro_key = macro_function(7, 1).expect("macro 7");
        let macro_plan = plan(8, macro_key);
        assert_eq!(macro_plan.frame[1], 8);
        assert_eq!(macro_plan.frame[8..12].to_vec(), [0x09, 0x01, 0x07, 0x00]);
        assert!(macro_plan.after_label().contains("macro 7"));

        // A plain function from the vendor vocabulary still uses the same frame.
        let profile_plan = plan(9, ButtonFunction::ProfileUp);
        assert_eq!(profile_plan.frame[8..12].to_vec(), [0x08, 0x00, 0x01, 0x00]);
    }

    #[test]
    fn the_empty_state_names_the_missing_mouse_instead_of_inventing_a_map() {
        let page = RemapPage::default();
        assert!(page.map.is_none());
        assert!(page.drafts.is_none());
        assert!(page.selected_draft().is_none());
        let mut fixture = RemapPage::default();
        fixture.fixture();
        assert_eq!(fixture.source, Source::Capture);
        assert_eq!(
            fixture.map.expect("mapa de exemplo")[0],
            ButtonFunction::Left
        );
    }

    #[test]
    fn the_gun_switch_presets_use_the_ch585_bytes_and_the_microphone_is_absent() {
        let gun: Vec<ButtonFunction> = presets()
            .into_iter()
            .filter(|function| matches!(function, ButtonFunction::GunSwitch { .. }))
            .collect();
        assert_eq!(gun.len(), 3, "as três direções do Gun Switch");
        for (function, step) in gun.iter().zip([
            ch585_codec::buttons::GunStep::Plus,
            ch585_codec::buttons::GunStep::Minus,
            ch585_codec::buttons::GunStep::Cycle,
        ]) {
            assert_eq!(*function, ButtonFunction::GunSwitch { step });
            assert_eq!(
                function.encode(),
                [0x16, step.code(), 0x00, 0x00],
                "枪械切换 usa o grupo 22"
            );
        }
        assert!(MICROPHONE_ABSENT.contains("ausente"));
        assert!(
            !presets()
                .iter()
                .any(|function| function.label().to_lowercase().contains("microfone")),
            "o microfone não pode aparecer como preset se o codec não o tem"
        );
    }

    #[test]
    fn the_keycode_grid_round_trips_every_catalogue_entry_to_the_same_bytes() {
        let all = keycode_buttons();
        assert_eq!(all.len(), keycodes::KEYCODES.len(), "a grade é o catálogo inteiro");
        assert_eq!(all.len(), 191);
        for (keycode, function) in all {
            assert_eq!(
                function.encode(),
                keycode.bytes,
                "{} mudou de bytes ao virar função de botão",
                keycode.name
            );
        }
        // Os três caminhos que a grade usa, um exemplo de cada.
        let enter = keycodes::lookup("Enter").expect("Enter");
        assert_eq!(function_for_keycode(enter), ButtonFunction::Key { code: 0x28 });
        let calculator = keycodes::lookup("Calculator").expect("Calculator");
        assert_eq!(
            function_for_keycode(calculator),
            ButtonFunction::Media { code: 0x0192 }
        );
        let mouse_left = keycodes::lookup("Mouse Left").expect("Mouse Left");
        assert_eq!(function_for_keycode(mouse_left), ButtonFunction::Left);
        // Um código de firmware continua cru, mas com os bytes do fornecedor.
        let brightness = keycodes::lookup("Brightness Inc").expect("brilho");
        assert_eq!(
            function_for_keycode(brightness),
            ButtonFunction::Raw([0x0D, 0x02, 0x01, 0x00])
        );
        // O nome exibido volta do byte, não de uma tabela paralela.
        assert_eq!(function_label(ButtonFunction::Media { code: 0x018A }), "Mail");
        assert_eq!(function_label(ButtonFunction::Key { code: 0x29 }), "Esc");
    }

    #[test]
    fn the_fire_target_accepts_mouse_buttons_inside_the_codec_envelope() {
        for (code, name) in FIRE_MOUSE_PRESETS {
            let function = fire_key(code, 40, 2).expect("alvo de mouse na faixa");
            assert_eq!(function.encode(), [0x0B, code, 40, 2]);
            assert!(is_fire_key(function));
            assert!(fire_target_name(code).contains("mouse"), "{name}");
        }
        // F3/F4/F5 estão fora do teto do codec: recusa nomeada, sem palpite.
        for code in [0xF3u8, 0xF4, 0xF5] {
            let error = fire_key(code, 40, 2).expect_err("fora da faixa do codec");
            assert!(error.contains("fora de"), "{error}");
        }
        // Teclas e mouse convivem no mesmo nomeador.
        assert_eq!(fire_target_name(0x04), "A");
        assert_eq!(fire_target_name(0xF1), "botão direito (mouse)");
        assert!(FIRE_MOUSE_EVIDENCE.contains("H.MOUSE"));
    }

    #[test]
    fn the_quick_presets_use_the_vendor_bytes_for_media_brightness_calc_and_mail() {
        let one = |preset: QuickPreset, name: &str| {
            preset
                .entries()
                .expect("preset no catálogo")
                .into_iter()
                .find(|(keycode, _)| keycode.name == name)
                .map(|(_, function)| function)
                .unwrap_or_else(|| panic!("{name} ausente em {}", preset.label()))
        };
        assert_eq!(
            one(QuickPreset::Calculator, "Calculator").encode(),
            [0x03, 0x00, 0x92, 0x01]
        );
        assert_eq!(
            one(QuickPreset::Mail, "Mail").encode(),
            [0x03, 0x00, 0x8A, 0x01]
        );
        assert_eq!(
            one(QuickPreset::Media, "Volume Up").encode(),
            [0x03, 0x00, 0xE9, 0x00]
        );
        assert_eq!(
            one(QuickPreset::Brightness, "Brightness Inc").encode(),
            [0x0D, 0x02, 0x01, 0x00]
        );
        // Todos os grupos resolvem sem nome inventado.
        for preset in QuickPreset::ALL {
            let entries = preset.entries().expect("grupo resolvido");
            assert!(!entries.is_empty(), "{}", preset.label());
            for (keycode, function) in entries {
                assert_eq!(function.encode(), keycode.bytes, "{}", keycode.name);
            }
        }
        assert_eq!(QuickPreset::ALL.len(), 4);
    }

    #[test]
    fn the_keycode_search_finds_names_and_chinese_aliases() {
        let all = crate::keycode_picker::search("", None);
        assert_eq!(all.len(), keycodes::KEYCODES.len());
        let mouse = crate::keycode_picker::search("鼠标左键", None);
        assert!(mouse.iter().any(|keycode| keycode.name == "Mouse Left"));
        let volume = crate::keycode_picker::search("volume", None);
        assert!(volume.len() >= 2, "volume acha Volume Up e Down");
        let mail = crate::keycode_picker::search("邮件", None);
        assert!(mail.iter().any(|keycode| keycode.name == "Mail"));
        assert!(crate::keycode_picker::search("coisa que não existe", None).is_empty());
    }

    #[test]
    fn the_left_button_lock_refuses_the_only_left_and_allows_the_swap_after() {
        let mut map = fixture_map();
        assert_eq!(left_button_count(&map), 1, "o fixture tem um esquerdo");
        let error = check_left_button_lock(&map, 0, ButtonFunction::Right)
            .expect_err("o último esquerdo não sai");
        assert!(error.contains("pelo menos um"), "{error}");
        assert!(error.contains("bundle.pretty.js:4871"), "a fonte é citada");
        // Virar esquerdo nunca é recusado; depois disso o outro pode sair.
        assert!(check_left_button_lock(&map, 1, ButtonFunction::Left).is_ok());
        map[1] = ButtonFunction::Left;
        assert_eq!(left_button_count(&map), 2);
        assert!(check_left_button_lock(&map, 0, ButtonFunction::Right).is_ok());
        // Índice fora do mapa não é esquerdo: nada a travar.
        assert!(check_left_button_lock(&map, 99, ButtonFunction::Right).is_ok());

        // A porta de edição aplica a mesma trava e não muda o rascunho.
        let mut page = RemapPage::default();
        page.fixture();
        let error = page.assign(0, ButtonFunction::Right).expect_err("trava");
        assert!(error.contains("pelo menos um"), "{error}");
        assert_eq!(page.drafts.expect("rascunho")[0], ButtonFunction::Left);
        page.assign(1, ButtonFunction::Left).expect("esquerdo no botão 1");
        page.assign(0, ButtonFunction::Right).expect("agora pode trocar");
        assert_eq!(page.drafts.expect("rascunho")[0], ButtonFunction::Right);
        assert_eq!(left_button_count(&page.drafts.expect("rascunho")), 1);
    }

    #[test]
    fn the_five_vendor_tabs_are_a_frame_over_surfaces_that_already_exist() {
        assert_eq!(RemapSection::ALL.len(), 5);
        let vendors: Vec<&str> = RemapSection::ALL
            .iter()
            .map(|section| section.vendor_label())
            .collect();
        assert_eq!(vendors, vec!["组合键", "键方案", "弹方案", "功能", "其他"]);
        // Cada aba aponta para uma superfície real e distinta.
        let surfaces: Vec<RemapSurface> = RemapSection::ALL
            .iter()
            .map(|section| section.surface())
            .collect();
        assert_eq!(
            surfaces,
            vec![
                RemapSurface::SnapKeyPair,
                RemapSurface::ButtonTable,
                RemapSurface::RecoilTab,
                RemapSurface::FunctionSelector,
                RemapSurface::RestoreAndAdvanced,
            ]
        );
        // Combo/Recoil/Other levam a outra aba; Scheme/Function são desta tela.
        assert_eq!(RemapSection::Combo.nav_target(), Some(Tab::Keymap));
        assert_eq!(RemapSection::Recoil.nav_target(), Some(Tab::Recoil));
        assert_eq!(RemapSection::Other.nav_target(), Some(Tab::Keymap));
        assert_eq!(RemapSection::Scheme.nav_target(), None);
        assert_eq!(RemapSection::Function.nav_target(), None);
        // Toda aba tem rótulo próprio e uma frase que nomeia a superfície.
        for section in RemapSection::ALL {
            assert!(!section.label().is_empty());
            assert!(!section.hint().is_empty());
            assert!(
                !section.surface().label().is_empty(),
                "superfície sem nome: {section:?}"
            );
        }
        // A moldura não inventa opcode: a única escrita continua sendo o frame
        // SET_BUTTON que a tabela já monta, e é a função que o muda.
        let one = set_frame(0, 3, &ButtonFunction::Forward).expect("frame do botão 3");
        let two = set_frame(0, 3, &ButtonFunction::Right).expect("frame do botão 3");
        assert_ne!(one, two, "a função é o que muda o frame");
    }
}
