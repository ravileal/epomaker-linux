//! A tela de recuo por arma (压枪) do mouse CH585.
//!
//! O backend existe: [`ch585_codec::recoil`] monta a tabela de 16 slots
//! (`枪械1..16`, `maxGun = 16`) em páginas de 56 bytes com triplas
//! `delay,x,y`, lê com `0x89` e grava com `0x09`; e
//! [`ch585_codec::buttons::ButtonFunction::Recoil`] liga a tabela a um botão
//! pela função de botão tipo `22`, bytes `[0x16, método, arma, 0]`, método 4
//! (sensível), 6 (segurar) ou 7 (alternar).
//!
//! ## O limite de 74 tiros é do leitor, não da GUI
//!
//! A escrita aceita 85 triplas (buffer de 256 bytes), mas a leitura do
//! fornecedor só busca 4 páginas — 74 tiros. Um tiro que a placa não devolve
//! não pode ser conferido, então esta tela limita o rascunho a
//! [`MAX_BULLETS`] (74) e **recusa** o 75º com [`RecoilEditError::TooManyBullets`]
//! em vez de cortar em silêncio. O que a tela mostra é exatamente o que a
//! releitura consegue provar.
//!
//! ## O que a tela faz
//!
//! * escolhe o slot (1..=16), o método (sensível/segurar/alternar) e, se o
//!   operador quiser ligar a tabela a um botão, o botão (1..=16);
//! * lista os tiros com atraso e deslocamento x/y editáveis e arrastáveis
//!   (arrastar a alça da linha muda a ordem);
//! * desenha a curva acumulada `(x, y)` como prévia;
//! * monta o plano (`0x09` por página + `SET_BUTTON` quando há botão) e o
//!   envia só pelo diálogo de confirmação, pelo [`crate::writeflow`] — GET,
//!   SET, GET e comparação.
//!
//! Sem mouse CH585 selecionado a tela não finge um dispositivo: mostra o
//! estado vazio e não monta plano nenhum.

use ch585_codec::buttons::{self, ButtonFunction, RecoilMethod};
use ch585_codec::recoil::{self, Bullet, Gun};
use ch585_codec::REPORT_LEN;

use crate::prelude::*;
use crate::remap_page::BUTTONS;
use crate::writeflow::WriteFlow;

/// Tiros que a tela aceita por arma: o que a leitura do fornecedor devolve
/// (4 páginas × 56 bytes / 3).
pub const MAX_BULLETS: usize = recoil::MAX_BULLETS_READ;

/// Slots de arma do codec (`maxGun = 16`).
pub const GUN_SLOTS: u8 = recoil::GUN_SLOTS;

/// Atraso de um tiro recém-criado, em ms.
pub const DEFAULT_DELAY_MS: u8 = 50;

/// Rótulo PT-BR do método, para os botões da tela.
pub fn method_label(method: RecoilMethod) -> &'static str {
    match method {
        RecoilMethod::Sensitive => "sensível",
        RecoilMethod::Hold => "segurar",
        RecoilMethod::Toggle => "alternar",
    }
}

/// Os três métodos, na ordem em que a tela os mostra.
pub const METHODS: [RecoilMethod; 3] = [
    RecoilMethod::Sensitive,
    RecoilMethod::Hold,
    RecoilMethod::Toggle,
];

/// Rótulo PT-BR do slot, 1-based como a UI do fornecedor (`枪械N`).
pub fn gun_label(index: u8) -> String {
    format!("Arma {}", index + 1)
}

/// Uma edição recusada pelo rascunho. Tipada: a tela mostra o motivo exato e
/// não arredonda para o valor vizinho.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoilEditError {
    /// O 75º tiro: a leitura só devolve 74.
    TooManyBullets {
        /// Quantos tiros se tentou ter.
        got: usize,
        /// O teto (74).
        max: usize,
    },
    /// Slot de arma fora de 0..=15.
    GunOutOfRange(u8),
    /// Método fora de 4/6/7.
    MethodOutOfRange(u8),
    /// Atraso fora de 1..=255 ms.
    DelayOutOfRange {
        /// Linha do tiro.
        row: usize,
        /// Valor recusado.
        value: i32,
    },
    /// Deslocamento fora de -127..=127.
    OffsetOutOfRange {
        /// Linha do tiro.
        row: usize,
        /// `"x"` ou `"y"`.
        axis: &'static str,
        /// Valor recusado.
        value: i32,
    },
    /// Linha que não existe no rascunho.
    RowOutOfRange(usize),
    /// O codec recusou montar o plano.
    Codec(String),
}

impl std::fmt::Display for RecoilEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecoilEditError::TooManyBullets { got, max } => write!(
                f,
                "{got} tiros não cabem: a leitura do fornecedor devolve no máximo {max} por \
                 arma, e um tiro além disso não voltaria na conferência"
            ),
            RecoilEditError::GunOutOfRange(index) => write!(
                f,
                "arma {index} fora de 0..={}: o mouse expõe {GUN_SLOTS} slots (armas 1..16)",
                GUN_SLOTS - 1
            ),
            RecoilEditError::MethodOutOfRange(code) => write!(
                f,
                "método {code} não é recuo: só 4 (sensível), 6 (segurar) e 7 (alternar)"
            ),
            RecoilEditError::DelayOutOfRange { row, value } => {
                write!(f, "tiro {row}: atraso {value} ms fora de 1..=255")
            }
            RecoilEditError::OffsetOutOfRange { row, axis, value } => {
                write!(f, "tiro {row}: {axis} = {value} fora de -127..=127")
            }
            RecoilEditError::RowOutOfRange(row) => write!(f, "tiro {row} não existe"),
            RecoilEditError::Codec(reason) => write!(f, "o codec recusou o plano: {reason}"),
        }
    }
}

impl std::error::Error for RecoilEditError {}

/// O rascunho de uma arma: slot, método e a lista de tiros.
///
/// Nunca toca o dispositivo; é o que a tela edita e o que o plano copia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoilDraft {
    gun: u8,
    method: RecoilMethod,
    bullets: Vec<Bullet>,
}

impl Default for RecoilDraft {
    fn default() -> Self {
        Self {
            gun: 0,
            method: RecoilMethod::Sensitive,
            bullets: Vec::new(),
        }
    }
}

impl RecoilDraft {
    pub fn new() -> Self {
        Self::default()
    }

    /// Slot 0..=15.
    pub fn gun(&self) -> u8 {
        self.gun
    }

    pub fn method(&self) -> RecoilMethod {
        self.method
    }

    pub fn bullets(&self) -> &[Bullet] {
        &self.bullets
    }

    /// Troca o slot; o plano de leitura da arma anterior deixa de valer, então
    /// quem guarda `loaded_gun` confere o índice.
    pub fn set_gun(&mut self, index: u8) -> Result<(), RecoilEditError> {
        if index >= GUN_SLOTS {
            return Err(RecoilEditError::GunOutOfRange(index));
        }
        self.gun = index;
        Ok(())
    }

    pub fn set_method(&mut self, method: RecoilMethod) {
        self.method = method;
    }

    /// Método pelo byte do fio: só 4/6/7 são recuo (`index.beauty.js:98821`).
    pub fn set_method_code(&mut self, code: u8) -> Result<(), RecoilEditError> {
        let method = RecoilMethod::from_code(code)
            .ok_or(RecoilEditError::MethodOutOfRange(code))?;
        self.method = method;
        Ok(())
    }

    /// Acrescenta um tiro. O 75º volta como erro, não como corte silencioso.
    pub fn push_bullet(&mut self, delay_ms: u8, x: i8, y: i8) -> Result<usize, RecoilEditError> {
        if self.bullets.len() >= MAX_BULLETS {
            return Err(RecoilEditError::TooManyBullets {
                got: self.bullets.len() + 1,
                max: MAX_BULLETS,
            });
        }
        let bullet = Bullet::new(delay_ms, x, y)
            .map_err(|error| RecoilEditError::Codec(error.to_string()))?;
        self.bullets.push(bullet);
        Ok(self.bullets.len() - 1)
    }

    /// Um tiro neutro, com o atraso padrão.
    pub fn push_default(&mut self) -> Result<usize, RecoilEditError> {
        self.push_bullet(DEFAULT_DELAY_MS, 0, 0)
    }

    pub fn insert_bullet(
        &mut self,
        row: usize,
        delay_ms: u8,
        x: i8,
        y: i8,
    ) -> Result<usize, RecoilEditError> {
        if row > self.bullets.len() {
            return Err(RecoilEditError::RowOutOfRange(row));
        }
        if self.bullets.len() >= MAX_BULLETS {
            return Err(RecoilEditError::TooManyBullets {
                got: self.bullets.len() + 1,
                max: MAX_BULLETS,
            });
        }
        let bullet = Bullet::new(delay_ms, x, y)
            .map_err(|error| RecoilEditError::Codec(error.to_string()))?;
        self.bullets.insert(row, bullet);
        Ok(row)
    }

    pub fn remove_bullet(&mut self, row: usize) -> Result<Bullet, RecoilEditError> {
        if row >= self.bullets.len() {
            return Err(RecoilEditError::RowOutOfRange(row));
        }
        Ok(self.bullets.remove(row))
    }

    /// Move um tiro de posição (o arrasto da linha).
    pub fn move_bullet(&mut self, from: usize, to: usize) -> Result<usize, RecoilEditError> {
        if from >= self.bullets.len() {
            return Err(RecoilEditError::RowOutOfRange(from));
        }
        if to >= self.bullets.len() {
            return Err(RecoilEditError::RowOutOfRange(to));
        }
        if from == to {
            return Ok(to);
        }
        let bullet = self.bullets.remove(from);
        self.bullets.insert(to, bullet);
        Ok(to)
    }

    /// Edita um tiro, com a faixa da UI do fornecedor
    /// (`delay` 1..=255, `x`/`y` -127..=127).
    pub fn set_bullet(
        &mut self,
        row: usize,
        delay_ms: i32,
        x: i32,
        y: i32,
    ) -> Result<(), RecoilEditError> {
        if row >= self.bullets.len() {
            return Err(RecoilEditError::RowOutOfRange(row));
        }
        if !(1..=255).contains(&delay_ms) {
            return Err(RecoilEditError::DelayOutOfRange {
                row,
                value: delay_ms,
            });
        }
        if !(-127..=127).contains(&x) {
            return Err(RecoilEditError::OffsetOutOfRange { row, axis: "x", value: x });
        }
        if !(-127..=127).contains(&y) {
            return Err(RecoilEditError::OffsetOutOfRange { row, axis: "y", value: y });
        }
        self.bullets[row] = Bullet {
            delay_ms: delay_ms as u8,
            x: x as i8,
            y: y as i8,
        };
        Ok(())
    }

    /// Substitui a lista inteira, como veio de uma leitura. Mais de 74 não
    /// cabe na conferência: o excedente é recusado, não aparado.
    pub fn replace_all(&mut self, bullets: Vec<Bullet>) -> Result<(), RecoilEditError> {
        if bullets.len() > MAX_BULLETS {
            return Err(RecoilEditError::TooManyBullets {
                got: bullets.len(),
                max: MAX_BULLETS,
            });
        }
        self.bullets = bullets;
        Ok(())
    }

    pub fn clear(&mut self) {
        self.bullets.clear();
    }

    /// Soma dos atrasos: a duração da rajada, em ms.
    pub fn total_delay_ms(&self) -> u32 {
        self.bullets.iter().map(|bullet| u32::from(bullet.delay_ms)).sum()
    }

    /// A curva acumulada `(x, y)` de cada tiro — a prévia que a tela desenha.
    pub fn curve_points(&self) -> Vec<(f32, f32)> {
        let mut x = 0i32;
        let mut y = 0i32;
        let mut points = Vec::with_capacity(self.bullets.len() + 1);
        points.push((0.0, 0.0));
        for bullet in &self.bullets {
            x += i32::from(bullet.x);
            y += i32::from(bullet.y);
            points.push((x as f32, y as f32));
        }
        points
    }

    /// Monta o plano de envio. Sem placa: os frames são calculados do codec e
    /// nenhum IO é aberto — é o que os testes exercitam.
    pub fn plan(
        &self,
        vendor_id: u16,
        product_id: u16,
        model: impl Into<String>,
        profile: u8,
        button: Option<u8>,
        dry_run: bool,
    ) -> Result<RecoilPlan, RecoilPlanError> {
        let gun = Gun::new(self.gun).map_err(|_| RecoilPlanError::GunOutOfRange(self.gun))?;
        let frames = recoil::write(gun, &self.bullets)
            .map_err(|error| RecoilPlanError::Codec(error.to_string()))?;
        let pages: Vec<[u8; REPORT_LEN]> = frames.iter().map(|frame| *frame.report()).collect();
        let button_frame = match button {
            Some(index) => {
                if usize::from(index) >= BUTTONS {
                    return Err(RecoilPlanError::ButtonOutOfRange(index));
                }
                let function = ButtonFunction::Recoil {
                    gun: self.gun,
                    method: self.method,
                };
                let frame = buttons::set_button(profile, index, &function)
                    .map_err(|error| RecoilPlanError::Codec(error.to_string()))?;
                Some(*frame.report())
            }
            None => None,
        };
        Ok(RecoilPlan {
            vendor_id,
            product_id,
            model: model.into(),
            profile,
            gun: self.gun,
            method: self.method,
            button,
            bullets: self.bullets.clone(),
            before: None,
            pages,
            button_frame,
            dry_run,
        })
    }
}

/// Falha ao montar um plano de recuo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoilPlanError {
    GunOutOfRange(u8),
    ButtonOutOfRange(u8),
    Codec(String),
}

impl std::fmt::Display for RecoilPlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecoilPlanError::GunOutOfRange(index) => {
                write!(f, "arma {index} fora de 0..={}", GUN_SLOTS - 1)
            }
            RecoilPlanError::ButtonOutOfRange(index) => {
                write!(f, "botão {index} fora de 0..={}", BUTTONS - 1)
            }
            RecoilPlanError::Codec(reason) => write!(f, "o codec recusou: {reason}"),
        }
    }
}

impl std::error::Error for RecoilPlanError {}

/// O que o recuo precisa do dispositivo: quatro páginas de leitura, uma
/// escrita por página e o mapa de 16 botões para o vínculo.
pub trait RecoilIo {
    /// `GET_RECOIL_MACRO 0x89` de uma página (0..=3).
    fn read_page(&mut self, gun: u8, page: u8) -> Result<[u8; REPORT_LEN], String>;
    /// `SET_RECOIL_MACRO 0x09` de uma página.
    fn write_page(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
    /// `GET_ALL_BUTTONS 0x81`.
    fn read_buttons(&mut self, profile: u8) -> Result<[ButtonFunction; BUTTONS], String>;
    /// `SET_BUTTON 0x00` do vínculo botão→recuo.
    fn write_button(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;
}

/// O plano de envio de uma arma, pronto para o diálogo e para o writeflow.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoilPlan {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: String,
    pub profile: u8,
    pub gun: u8,
    pub method: RecoilMethod,
    /// Botão que recebe o vínculo tipo 22, quando o operador escolheu um.
    pub button: Option<u8>,
    pub bullets: Vec<Bullet>,
    /// O que a placa devolveu na leitura, quando houve uma.
    pub before: Option<Vec<Bullet>>,
    /// Frames `0x09`, um por página.
    pub pages: Vec<[u8; REPORT_LEN]>,
    /// `SET_BUTTON` do vínculo, quando há botão.
    pub button_frame: Option<[u8; REPORT_LEN]>,
    pub dry_run: bool,
}

impl RecoilPlan {
    /// Frames na ordem de envio, em hexa, para o diálogo.
    pub fn frame_hexes(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .pages
            .iter()
            .enumerate()
            .map(|(page, frame)| format!("0x09 p{page}: {}", hex(frame)))
            .collect();
        if let Some(frame) = &self.button_frame {
            lines.push(format!("SET_BUTTON: {}", hex(frame)));
        }
        lines
    }

    /// O cabeçalho de uma página, útil para o resumo.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

fn hex(frame: &[u8; REPORT_LEN]) -> String {
    frame
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// O que a releitura trouxe: a tabela e, quando o plano ligou um botão, a
/// função que o botão passou a ter.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoilReadBack {
    pub bullets: Vec<Bullet>,
    pub button: Option<ButtonFunction>,
}

fn read_table(io: &mut (dyn RecoilIo + '_), gun: u8) -> Result<Vec<Bullet>, String> {
    let mut reports = Vec::with_capacity(recoil::READ_PAGES as usize);
    for page in 0..recoil::READ_PAGES {
        reports.push(io.read_page(gun, page).map_err(|error| {
            format!("0x89 arma {} página {page}: {error}", gun + 1)
        })?);
    }
    recoil::parse(&reports).map_err(|error| format!("0x89 arma {}: {error}", gun + 1))
}

impl<'io> WriteFlow<dyn RecoilIo + 'io> for RecoilPlan {
    type Before = Vec<Bullet>;
    type ReadBack = RecoilReadBack;
    type Mismatch = writeflow::TextMismatch;

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    fn read_before(&self, io: &mut (dyn RecoilIo + 'io)) -> Result<Vec<Bullet>, String> {
        read_table(io, self.gun)
    }

    fn send_all(&self, io: &mut (dyn RecoilIo + 'io)) -> Result<usize, (usize, String)> {
        let mut sent = 0;
        for (page, frame) in self.pages.iter().enumerate() {
            io.write_page(frame)
                .map_err(|error| (sent, format!("0x09 página {page}: {error}")))?;
            sent += 1;
        }
        if let Some(frame) = &self.button_frame {
            io.write_button(frame)
                .map_err(|error| (sent, format!("SET_BUTTON do recuo: {error}")))?;
            sent += 1;
        }
        Ok(sent)
    }

    fn reread(&self, io: &mut (dyn RecoilIo + 'io)) -> Result<RecoilReadBack, String> {
        let bullets = read_table(io, self.gun)?;
        let button = match self.button {
            Some(index) => {
                let map = io.read_buttons(self.profile)?;
                Some(
                    *map.get(usize::from(index))
                        .ok_or_else(|| format!("0x81: o mapa não tem o botão {index}"))?,
                )
            }
            None => None,
        };
        Ok(RecoilReadBack { bullets, button })
    }

    fn compare(&self, got: &RecoilReadBack) -> Verdict<writeflow::TextMismatch> {
        if got.bullets != self.bullets {
            let expected = format!(
                "{} tiros, {} ms",
                self.bullets.len(),
                self.bullets.iter().map(|b| u32::from(b.delay_ms)).sum::<u32>()
            );
            let read = format!(
                "{} tiros, {} ms",
                got.bullets.len(),
                got.bullets.iter().map(|b| u32::from(b.delay_ms)).sum::<u32>()
            );
            return Verdict::Mismatch(writeflow::TextMismatch { expected, got: read });
        }
        if let Some(index) = self.button {
            let expected = ButtonFunction::Recoil {
                gun: self.gun,
                method: self.method,
            };
            if got.button != Some(expected) {
                return Verdict::Mismatch(writeflow::TextMismatch {
                    expected: format!("{} com {} na arma {}", expected.label(), method_label(self.method), self.gun + 1),
                    got: got
                        .button
                        .map(|function| function.label())
                        .unwrap_or_else(|| format!("botão {index} sem leitura")),
                });
            }
        }
        Verdict::Landed
    }

    fn simulated(&self) -> (Option<Vec<Bullet>>, Option<RecoilReadBack>) {
        (self.before.clone(), None)
    }
}

/// O que uma escrita de recuo produziu.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoilOutcome {
    pub verdict: Verdict<writeflow::TextMismatch>,
    pub sent: usize,
    pub before: Option<Vec<Bullet>>,
    pub read_back: Option<RecoilReadBack>,
}

/// Roda o plano pelo motor de escrita. Um dry-run não chama o IO.
pub fn execute(io: &mut dyn RecoilIo, plan: &RecoilPlan) -> RecoilOutcome {
    let flow = writeflow::run(plan, io);
    RecoilOutcome {
        verdict: flow.verdict,
        sent: flow.sent,
        before: flow.before,
        read_back: flow.read_back,
    }
}

/// O estado da tela: rascunho, procedência da leitura e o arrasto da linha.
#[derive(Default)]
pub struct RecoilPage {
    pub draft: RecoilDraft,
    /// De onde veio a lista em tela: `Device` só depois de um `0x89`.
    pub source: Option<Source>,
    /// Qual arma foi lida; trocar de arma invalida o rascunho.
    pub loaded_gun: Option<u8>,
    pub selected_row: Option<usize>,
    pub drag: Option<DragRow>,
    /// Botão que recebe o vínculo tipo 22 (0..=15).
    pub bind_button: Option<u8>,
    pub last_error: Option<String>,
    pub last: Option<(RecoilPlan, RecoilOutcome)>,
}

/// O arrasto de uma linha da tabela.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragRow {
    pub from: usize,
    pub start_y: f32,
    pub row_h: f32,
}

impl RecoilPage {
    /// Aplica uma leitura do dispositivo.
    pub fn apply_read(&mut self, gun: u8, bullets: Vec<Bullet>) -> Result<(), RecoilEditError> {
        self.draft.set_gun(gun)?;
        self.draft.replace_all(bullets)?;
        self.source = Some(Source::Device);
        self.loaded_gun = Some(gun);
        self.last_error = None;
        Ok(())
    }

    /// A lista em tela veio desta arma e desta placa?
    pub fn read_matches(&self) -> bool {
        self.source == Some(Source::Device) && self.loaded_gun == Some(self.draft.gun())
    }
}

/// A visão da confirmação: o que o operador está aceitando, frame a frame.
pub fn confirm_view_recoil(plan: &RecoilPlan) -> ConfirmView {
    let mut view = ConfirmView::new(
        format!(
            "{} · {} · {}",
            plan.model,
            gun_label(plan.gun),
            method_label(plan.method)
        ),
        confirm_send_label(plan.dry_run),
    )
    .row("placa", format!("{:04x}:{:04x}", plan.vendor_id, plan.product_id))
    .row("arma", format!("{} (índice {})", gun_label(plan.gun), plan.gun))
    .row(
        "método",
        format!(
            "{} (byte {})",
            method_label(plan.method),
            plan.method.code()
        ),
    )
    .row(
        "botão",
        match plan.button {
            Some(index) => format!("botão {} · função 22 [16, {}, {}, 0]", index + 1, plan.method.code(), plan.gun),
            None => "sem vínculo de botão".to_string(),
        },
    )
    .row(
        "tiros",
        format!("{} de {MAX_BULLETS} · {} ms", plan.bullets.len(), plan.total_delay_ms()),
    )
    .row("páginas 0x09", plan.pages.len().to_string())
    .frame_caption("frames exatos, na ordem de envio")
    .hint("leitura: 0x89 em 4 páginas, 74 tiros; releitura e comparação depois do envio")
    .warning(
        "caminho de recuo nunca confirmado em hardware: 0x09/0x89 e SET_BUTTON tipo 22 \
         ficam atrás do switch \"avançado\" e o plano nasce em dry-run",
    )
    .dry_run(plan.dry_run);
    for line in plan.frame_hexes() {
        view = view.frame(line);
    }
    view
}

impl RecoilPlan {
    /// Duração total da rajada, em ms.
    pub fn total_delay_ms(&self) -> u32 {
        self.bullets.iter().map(|bullet| u32::from(bullet.delay_ms)).sum()
    }
}

/// O que a tela pediu neste quadro; aplicado depois dos fechamentos, para o
/// empréstimo do rascunho e o shell não se cruzarem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecoilUiAction {
    Read,
    Review,
}

impl GuiApp {
    /// A tela de recuo por arma.
    ///
    /// Sem mouse CH585 selecionado não há dispositivo para ler nem para
    /// escrever: a página diz isso e para — não inventa tabela.
    pub(crate) fn show_recoil(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let p = theme.palette;
        let debug = crate::debug::enabled();
        ui.label(
            RichText::new(if debug {
                "A tabela do fornecedor tem 16 slots (armas 1..16). Cada tiro é uma tripla \
                 atraso/x/y; a curva abaixo é a prévia acumulada. O 75º tiro é recusado porque \
                 a leitura de 0x89 só devolve 4 páginas (74 tiros) — o que não volta não pode \
                 ser conferido."
            } else {
                "A tabela do fornecedor tem 16 slots (armas 1..16). Cada tiro é uma tripla \
                 atraso/x/y; a curva abaixo é a prévia acumulada. O limite de 74 tiros é o que \
                 a placa consegue devolver na conferência."
            })
            .small()
            .color(p.text_muted),
        );
        ui.add_space(theme.spacing.sm);

        let Some(board) = self.board() else {
            ui.add_space(theme.spacing.md);
            ui.label(
                RichText::new("Nenhum dispositivo selecionado")
                    .strong()
                    .color(p.text),
            );
            ui.label(
                RichText::new(
                    "A tela de recuo só monta plano para um mouse CH585 lido da placa. \
                     Selecione o mouse no painel de dispositivos; sem ele nada é lido, nada é \
                     enviado e nenhum frame é inventado.",
                )
                .small()
                .color(p.text_muted),
            );
            return;
        };
        if !board.is_mouse() {
            ui.add_space(theme.spacing.md);
            ui.label(
                RichText::new("Sem mouse presente")
                    .strong()
                    .color(p.warn),
            );
            ui.label(
                RichText::new(format!(
                    "{} ({}) está selecionado, e o catálogo não o resolve como mouse CH585 — \
                     a tabela de recuo é do mouse. Nada a ler: esta tela não empresta o \
                     rascunho de outro dispositivo.",
                    board.model,
                    board.usb()
                ))
                .small()
                .color(p.text_muted),
            );
            return;
        }

        let dry_run = self.dry_run || self.is_demo();
        let busy = self.job.is_some();
        let mut action: Option<RecoilUiAction> = None;

        {
            let page = &mut self.pages.recoil;

            // ------------------------------------------------ slot e método
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new("Arma")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let mut gun = page.draft.gun();
                egui::ComboBox::from_id_salt("recoil-arma")
                    .selected_text(gun_label(gun))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for index in 0..GUN_SLOTS {
                            ui.selectable_value(&mut gun, index, gun_label(index));
                        }
                    });
                if gun != page.draft.gun() {
                    // Trocar de arma não apaga a lista: o rascunho é local, e a
                    // leitura de outra arma deixa de valer sozinha.
                    if let Err(error) = page.draft.set_gun(gun) {
                        page.last_error = Some(error.to_string());
                    }
                }

                ui.add_space(16.0);
                ui.label(
                    RichText::new("Método")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                let mut method = page.draft.method();
                for option in METHODS {
                    ui.selectable_value(&mut method, option, method_label(option));
                }
                if method != page.draft.method() {
                    page.draft.set_method(method);
                }

                ui.add_space(16.0);
                ui.label(
                    RichText::new("Botão do recuo")
                        .size(theme.type_scale.small)
                        .color(p.text_muted),
                );
                egui::ComboBox::from_id_salt("recoil-botao")
                    .selected_text(match page.bind_button {
                        Some(index) => format!("botão {}", index + 1),
                        None => "sem vínculo".to_string(),
                    })
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut page.bind_button, None, "sem vínculo");
                        for index in 0..BUTTONS as u8 {
                            ui.selectable_value(
                                &mut page.bind_button,
                                Some(index),
                                format!("botão {}", index + 1),
                            );
                        }
                    });
                if page.bind_button.is_some() && debug {
                    ui.label(
                        RichText::new(format!(
                            "grava a função 22 [{}, {}, {}, 0]",
                            0x16,
                            page.draft.method().code(),
                            page.draft.gun()
                        ))
                        .monospace()
                        .size(theme.type_scale.micro)
                        .color(p.text_muted),
                    );
                }
            });
            ui.add_space(theme.spacing.sm);

            // ------------------------------------------------ procedência
            let read_matches = page.read_matches();
            ui.horizontal_wrapped(|ui| {
                let (text, tone) = match (page.source.clone(), page.loaded_gun) {
                    (Some(Source::Device), Some(gun)) if gun == page.draft.gun() => (
                        format!("{} lida da placa", gun_label(gun)),
                        p.text,
                    ),
                    (Some(Source::Device), Some(gun)) => (
                        format!(
                            "a tabela em tela é da {}; a {} selecionada não foi lida",
                            gun_label(gun),
                            gun_label(page.draft.gun())
                        ),
                        p.warn,
                    ),
                    _ => (
                        "rascunho local: leia a placa antes de gravar".to_string(),
                        p.warn,
                    ),
                };
                ui.label(RichText::new(text).size(theme.type_scale.small).color(tone));
            });
            ui.add_space(theme.spacing.xs);

            // ------------------------------------------------ lista de tiros
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} de {MAX_BULLETS} tiros · {} ms",
                        page.draft.bullets().len(),
                        page.draft.total_delay_ms()
                    ))
                    .strong()
                    .color(if page.draft.bullets().len() >= MAX_BULLETS {
                        p.warn
                    } else {
                        p.text
                    }),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_add = page.draft.bullets().len() < MAX_BULLETS && !busy;
                    if ui
                        .add_enabled(can_add, egui::Button::new("+ tiro"))
                        .on_hover_text(format!(
                            "acrescenta um tiro de {DEFAULT_DELAY_MS} ms; o limite é {MAX_BULLETS}"
                        ))
                        .clicked()
                    {
                        if let Err(error) = page.draft.push_default() {
                            page.last_error = Some(error.to_string());
                        }
                    }
                    if ui
                        .add_enabled(!page.draft.bullets().is_empty(), egui::Button::new("Limpar"))
                        .clicked()
                    {
                        page.draft.clear();
                        page.selected_row = None;
                    }
                });
            });
                if page.draft.bullets().len() >= MAX_BULLETS {
                    ui.label(
                        RichText::new(if debug {
                            format!(
                                "limite atingido: {MAX_BULLETS} é o máximo que a leitura de 0x89 \
                                 devolve por arma; um tiro a mais não voltaria na conferência"
                            )
                        } else {
                            format!(
                                "limite atingido: {MAX_BULLETS} tiros é o máximo por arma; um \
                                 tiro a mais não voltaria na conferência"
                            )
                        })
                        .small()
                        .color(p.warn),
                    );
                }

            let mut remove: Option<usize> = None;
            if page.draft.bullets().is_empty() {
                ui.add_space(theme.spacing.sm);
                ui.label(
                    RichText::new(if debug {
                        "Nenhum tiro nesta arma. Use \"+ tiro\" ou \"Ler da placa\" — uma arma \
                         vazia grava um frame de zeros, que limpa o slot."
                    } else {
                        "Nenhum tiro nesta arma. Use \"+ tiro\" ou \"Ler da placa\" — uma arma \
                         vazia apaga o slot."
                    })
                    .small()
                    .color(p.text_muted),
                );
            } else {
                egui::Grid::new("recoil-tiros")
                    .num_columns(6)
                    .spacing([10.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for header in ["#", "arrastar", "atraso (ms)", "x", "y", ""] {
                            ui.label(
                                RichText::new(header)
                                    .size(theme.type_scale.micro)
                                    .color(p.text_muted),
                            );
                        }
                        ui.end_row();
                        let row_h = 24.0;
                        for row in 0..page.draft.bullets().len() {
                            let bullet = page.draft.bullets()[row];
                            let selected = page.selected_row == Some(row);
                            let number = RichText::new(format!("{}", row + 1))
                                .monospace()
                                .size(theme.type_scale.small);
                            if ui
                                .add(egui::Label::new(number).sense(Sense::click()))
                                .clicked()
                            {
                                page.selected_row = Some(row);
                            }
                            let handle = ui.add(
                                egui::Label::new(
                                    RichText::new("☰")
                                        .monospace()
                                        .size(theme.type_scale.body)
                                        .color(if selected { p.accent } else { p.text_muted }),
                                )
                                .sense(Sense::drag()),
                            );
                            if handle.drag_started() {
                                page.selected_row = Some(row);
                                page.drag = Some(DragRow {
                                    from: row,
                                    start_y: ui
                                        .input(|input| input.pointer.interact_pos())
                                        .map(|pos| pos.y)
                                        .unwrap_or(handle.rect.center().y),
                                    row_h,
                                });
                            }
                            let mut delay = i32::from(bullet.delay_ms);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut delay)
                                        .range(1..=255)
                                        .speed(0.5)
                                        .suffix(" ms"),
                                )
                                .changed()
                            {
                                if let Err(error) =
                                    page.draft.set_bullet(row, delay, bullet.x.into(), bullet.y.into())
                                {
                                    page.last_error = Some(error.to_string());
                                }
                            }
                            let mut x = i32::from(bullet.x);
                            if ui
                                .add(egui::DragValue::new(&mut x).range(-127..=127).speed(0.5))
                                .changed()
                            {
                                if let Err(error) =
                                    page.draft.set_bullet(row, bullet.delay_ms.into(), x, bullet.y.into())
                                {
                                    page.last_error = Some(error.to_string());
                                }
                            }
                            let mut y = i32::from(bullet.y);
                            if ui
                                .add(egui::DragValue::new(&mut y).range(-127..=127).speed(0.5))
                                .changed()
                            {
                                if let Err(error) =
                                    page.draft.set_bullet(row, bullet.delay_ms.into(), bullet.x.into(), y)
                                {
                                    page.last_error = Some(error.to_string());
                                }
                            }
                            if ui
                                .add(egui::Button::new("✕").small())
                                .on_hover_text("remove este tiro")
                                .clicked()
                            {
                                remove = Some(row);
                            }
                            ui.end_row();
                        }
                    });
            }
            if let Some(row) = remove {
                if let Err(error) = page.draft.remove_bullet(row) {
                    page.last_error = Some(error.to_string());
                }
                page.selected_row = None;
                page.drag = None;
            }

            // ------------------------------------------------ arrasto da linha
            if let Some(drag) = page.drag {
                let count = page.draft.bullets().len();
                let pointer_down = ui.input(|input| input.pointer.any_down());
                if pointer_down && count > 0 {
                    if let Some(pos) = ui.input(|input| input.pointer.interact_pos()) {
                        let steps = ((pos.y - drag.start_y) / drag.row_h).round() as i32;
                        let target = (drag.from as i32 + steps).clamp(0, count as i32 - 1) as usize;
                        if target != drag.from {
                            if page.draft.move_bullet(drag.from, target).is_ok() {
                                page.selected_row = Some(target);
                                page.drag = Some(DragRow {
                                    from: target,
                                    start_y: drag.start_y
                                        + (target as f32 - drag.from as f32) * drag.row_h,
                                    row_h: drag.row_h,
                                });
                            }
                        }
                    }
                } else {
                    page.drag = None;
                }
            }

            // ------------------------------------------------ prévia da curva
            ui.add_space(theme.spacing.sm);
            ui.label(
                RichText::new("Curva acumulada (x, y)")
                    .size(theme.type_scale.small)
                    .color(p.text_muted),
            );
            let points = page.draft.curve_points();
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width().min(760.0).max(320.0), 170.0),
                Sense::hover(),
            );
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, theme.radius.sm(), p.surface_raised);
            for fraction in [0.25_f32, 0.5, 0.75] {
                let x = rect.left() + rect.width() * fraction;
                let y = rect.top() + rect.height() * fraction;
                painter.line_segment(
                    [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                    Stroke::new(1.0_f32, p.border),
                );
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    Stroke::new(1.0_f32, p.border),
                );
            }
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
            for (x, y) in &points {
                min_x = min_x.min(*x);
                max_x = max_x.max(*x);
                min_y = min_y.min(*y);
                max_y = max_y.max(*y);
            }
            if (max_x - min_x).abs() < 1.0 {
                min_x -= 10.0;
                max_x += 10.0;
            }
            if (max_y - min_y).abs() < 1.0 {
                min_y -= 10.0;
                max_y += 10.0;
            }
            let pad = 14.0;
            let project = |x: f32, y: f32| {
                egui::pos2(
                    rect.left() + pad + (x - min_x) / (max_x - min_x) * (rect.width() - 2.0 * pad),
                    rect.bottom()
                        - pad
                        - (y - min_y) / (max_y - min_y) * (rect.height() - 2.0 * pad),
                )
            };
            for pair in points.windows(2) {
                painter.line_segment(
                    [project(pair[0].0, pair[0].1), project(pair[1].0, pair[1].1)],
                    Stroke::new(2.0_f32, p.accent),
                );
            }
            for (index, (x, y)) in points.iter().enumerate() {
                let radius = if index == 0 || index + 1 == points.len() { 3.5 } else { 2.0 };
                painter.circle_filled(project(*x, *y), radius, p.accent);
            }
            painter.text(
                egui::pos2(rect.left() + pad, rect.top() + 4.0),
                Align2::LEFT_TOP,
                format!("x {min_x:.0}..{max_x:.0} · y {min_y:.0}..{max_y:.0}"),
                FontId::proportional(10.0),
                p.text_muted,
            );

            // ------------------------------------------------ plano e erros
            if let Some(error) = &page.last_error {
                ui.label(RichText::new(error).small().color(p.danger));
            }
            if let Some((plan, outcome)) = &page.last {
                let (ok, text) = match &outcome.verdict {
                    Verdict::Landed => (
                        true,
                        format!(
                            "último envio: {} página(s) e releitura conferem",
                            plan.pages.len()
                        ),
                    ),
                    Verdict::Simulated => (
                        true,
                        "último envio: simulado, nada saiu".to_string(),
                    ),
                    Verdict::Mismatch(mismatch) => (
                        false,
                        format!(
                            "último envio: releitura não confere (esperado {}, lido {})",
                            mismatch.expected, mismatch.got
                        ),
                    ),
                    Verdict::Failed(error) => (false, format!("último envio falhou: {error}")),
                    Verdict::Canceled => (false, "último envio cancelado".to_string()),
                };
                ui.label(RichText::new(text).small().color(if ok { p.text_muted } else { p.danger }));
            }

            ui.add_space(theme.spacing.sm);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Ler da placa"))
                    .on_hover_text(if debug {
                        "0x89 nas 4 páginas desta arma (74 tiros)"
                    } else {
                        "lê os tiros desta arma para a tabela (até 74)"
                    })
                    .clicked()
                {
                    action = Some(RecoilUiAction::Read);
                }
                let can_review = !busy && (dry_run || read_matches);
                if ui
                    .add_enabled(can_review, egui::Button::new("Revisar envio…"))
                    .on_hover_text(if debug {
                        "monta os frames 0x09 (e o SET_BUTTON, se houver botão) para o diálogo"
                    } else {
                        "monta o plano completo (e o vínculo do botão, se houver) para o diálogo"
                    })
                    .clicked()
                {
                    action = Some(RecoilUiAction::Review);
                }
                if !read_matches && !dry_run {
                    ui.label(
                        RichText::new("leia esta arma da placa antes de gravar")
                            .small()
                            .color(p.warn),
                    );
                }
                if dry_run && debug {
                    ui.label(
                        RichText::new("dry-run ligado: o plano não será enviado")
                            .small()
                            .color(p.text_muted),
                    );
                }
            });
        }

        match action {
            Some(RecoilUiAction::Read) => self.recoil_read(board),
            Some(RecoilUiAction::Review) => self.recoil_review(&board),
            None => {}
        }
    }

    /// Lê a tabela da arma selecionada numa linha de trabalho só.
    fn recoil_read(&mut self, board: BoardInfo) {
        if let Err(refusal) = gates::gate_idle(self.job.as_ref()) {
            self.note(false, refusal.message());
            return;
        }
        let gun = self.pages.recoil.draft.gun();
        let (tx, rx) = channel();
        let vendor_id = board.vendor_id;
        let product_id = board.product_id;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::RecoilRead(session::read_recoil(
                vendor_id, product_id, gun,
            )));
        });
        if let Err(error) = self.start("lendo a tabela de recuo", rx) {
            self.note(false, error);
        }
    }

    /// Monta o plano e abre o único diálogo de confirmação.
    fn recoil_review(&mut self, board: &BoardInfo) {
        let page = &self.pages.recoil;
        let dry_run = self.dry_run || self.is_demo();
        let gun = page.draft.gun();
        match page.draft.plan(
            board.vendor_id,
            board.product_id,
            board.model.clone(),
            self.profile,
            page.bind_button,
            dry_run,
        ) {
            Ok(mut plan) => {
                plan.before = if page.read_matches() {
                    Some(page.draft.bullets().to_vec())
                } else {
                    None
                };
                self.confirm = Some(Confirmed::new(
                    ConfirmAction::Recoil(plan.clone()),
                    confirm_view_recoil(&plan),
                ));
                if !plan.dry_run && plan.before.is_none() {
                    self.note(
                        false,
                        format!(
                            "{}: a lista em tela é um rascunho, não uma leitura desta placa; \
                             o plano foi montado mas a gravação real exige ler a arma antes",
                            gun_label(gun)
                        ),
                    );
                }
            }
            Err(error) => self.note(false, format!("não dá para montar o plano: {error}")),
        }
    }

    /// Aplica o plano aceito: dry-run sem IO, escrita real na linha de trabalho.
    pub(crate) fn execute_recoil_write(&mut self, plan: RecoilPlan) {
        let board = self.board();
        if let Err(refusal) = gates::can_send(
            board.as_ref(),
            gates::PlanKind::Recoil,
            plan.dry_run,
            self.advanced,
            self.job.as_ref(),
        ) {
            self.publish_refusal(crate::notice::Domain::Recoil, &refusal);
            return;
        }
        if plan.dry_run {
            let outcome = crate::recoil_page::execute(&mut writeflow::NullIo, &plan);
            let pages = plan.pages.len();
            let gun = crate::recoil_page::gun_label(plan.gun);
            self.pages.recoil.last = Some((plan, outcome));
            self.publish(crate::notice::Notice::simulated(
                crate::notice::Domain::Recoil,
                0,
                format!("plano de {gun} montado ({pages} página(s))"),
            ));
            return;
        }
        let (tx, rx) = channel();
        let for_thread = plan.clone();
        std::thread::spawn(move || {
            let result = session::write_recoil(&for_thread).map(|outcome| (outcome, for_thread));
            let _ = tx.send(Msg::RecoilWritten(result));
        });
        if let Err(error) = self.start("enviando a tabela de recuo", rx) {
            self.publish(crate::notice::Notice::io_failed(
                crate::notice::Domain::Recoil,
                error,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(frame: &[u8; REPORT_LEN]) -> [u8; REPORT_LEN] {
        let mut report = *frame;
        report[0] = recoil::OPCODE_GET;
        report
    }

    /// Um IO falso que guarda a tabela e o mapa de botões, com resposta de
    /// `0x89` montada a partir das páginas de escrita.
    struct FakeRecoil {
        pages: Vec<[u8; REPORT_LEN]>,
        buttons: [ButtonFunction; BUTTONS],
        writes: usize,
        /// Página/offset/valor que a placa grava errado depois do SET.
        corrupt: Option<(usize, usize, u8)>,
    }

    impl FakeRecoil {
        fn empty() -> Self {
            // Uma resposta de 0x89: o eco do pedido no cabeçalho e o corpo a
            // partir do byte 8. Sem o opcode, `parse` recusa a página.
            let mut page = [0u8; REPORT_LEN];
            page[0] = recoil::OPCODE_GET;
            Self {
                pages: vec![page; recoil::READ_PAGES as usize],
                buttons: [ButtonFunction::Disabled; BUTTONS],
                writes: 0,
                corrupt: None,
            }
        }
    }

    impl RecoilIo for FakeRecoil {
        fn read_page(&mut self, _gun: u8, page: u8) -> Result<[u8; REPORT_LEN], String> {
            self.pages
                .get(usize::from(page))
                .copied()
                .ok_or_else(|| format!("página {page} não existe"))
        }
        fn write_page(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            let page = usize::from(frame[2]);
            if page >= self.pages.len() {
                return Err(format!("página {page} fora do buffer"));
            }
            self.pages[page] = synthetic(frame);
            if let Some((at, offset, value)) = self.corrupt {
                if at == page {
                    self.pages[page][offset] = value;
                }
            }
            self.writes += 1;
            Ok(())
        }
        fn read_buttons(&mut self, _profile: u8) -> Result<[ButtonFunction; BUTTONS], String> {
            Ok(self.buttons)
        }
        fn write_button(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            let index = usize::from(frame[1]);
            if index >= BUTTONS {
                return Err(format!("botão {index} fora do mapa"));
            }
            let mut body = [0u8; 4];
            body.copy_from_slice(&frame[8..12]);
            self.buttons[index] = ButtonFunction::decode(&body);
            self.writes += 1;
            Ok(())
        }
    }

    fn draft_with(count: usize) -> RecoilDraft {
        let mut draft = RecoilDraft::new();
        for index in 0..count {
            draft
                .push_bullet((index % 255 + 1) as u8, 0, 1)
                .expect("dentro do limite");
        }
        draft
    }

    #[test]
    fn o_limite_de_74_tiros_vem_da_leitura_e_o_75_e_recusado() {
        assert_eq!(MAX_BULLETS, 74);
        assert_eq!(MAX_BULLETS, recoil::MAX_BULLETS_READ);
        // A escrita crua aceita mais; a tela não pode, porque não conferiria.
        assert!(recoil::MAX_BULLETS > MAX_BULLETS);

        let mut draft = draft_with(MAX_BULLETS);
        assert_eq!(draft.bullets().len(), 74);
        assert_eq!(
            draft.push_bullet(10, 0, 0).unwrap_err(),
            RecoilEditError::TooManyBullets { got: 75, max: 74 }
        );
        assert_eq!(draft.bullets().len(), 74, "a recusa não corta nem muda a lista");

        assert_eq!(
            draft.replace_all(vec![Bullet::new(1, 0, 0).unwrap(); 75]).unwrap_err(),
            RecoilEditError::TooManyBullets { got: 75, max: 74 }
        );

        let plan = draft
            .plan(0x3151, 0x5030, "demo", 0, None, true)
            .expect("plano de 74 tiros");
        assert!(plan.pages.len() >= recoil::READ_PAGES as usize);
        assert!(plan.pages.len() <= recoil::WRITE_PAGES as usize);
    }

    #[test]
    fn os_metodos_validos_sao_4_6_e_7_e_o_resto_e_recusado() {
        let mut draft = RecoilDraft::new();
        for (code, method) in [
            (4u8, RecoilMethod::Sensitive),
            (6, RecoilMethod::Hold),
            (7, RecoilMethod::Toggle),
        ] {
            draft.set_method_code(code).expect("método de recuo");
            assert_eq!(draft.method(), method);
            assert_eq!(draft.method().code(), code);
        }
        for code in [0u8, 1, 5, 8, 255] {
            assert_eq!(
                draft.set_method_code(code).unwrap_err(),
                RecoilEditError::MethodOutOfRange(code)
            );
            assert_eq!(draft.method(), RecoilMethod::Toggle, "a recusa não troca o método");
        }
        assert_eq!(method_label(RecoilMethod::Sensitive), "sensível");
        assert_eq!(method_label(RecoilMethod::Hold), "segurar");
        assert_eq!(method_label(RecoilMethod::Toggle), "alternar");
        assert_eq!(METHODS.map(|m| m.code()), [4, 6, 7]);
    }

    #[test]
    fn o_bind_de_botao_usa_a_funcao_tipo_22_com_o_metodo_e_a_arma() {
        let mut draft = draft_with(3);
        draft.set_gun(2).unwrap();
        draft.set_method_code(6).unwrap();
        let plan = draft
            .plan(0x3151, 0x5030, "demo", 1, Some(4), true)
            .expect("plano com botão");
        let frame = plan.button_frame.expect("SET_BUTTON");
        assert_eq!(frame[0], 0x00, "SET_BUTTON");
        assert_eq!(frame[1], 4, "o botão escolhido");
        assert_eq!(&frame[8..12], &[0x16, 6, 2, 0], "tipo 22, hold, arma 2");
        assert_eq!(
            RecoilPlan::frame_hexes(&plan).len(),
            plan.pages.len() + 1
        );
        // O plano sem botão não carrega frame de botão.
        let plain = draft
            .plan(0x3151, 0x5030, "demo", 1, None, true)
            .expect("plano sem botão");
        assert!(plain.button_frame.is_none());

        assert_eq!(
            draft
                .plan(0x3151, 0x5030, "demo", 1, Some(16), true)
                .unwrap_err(),
            RecoilPlanError::ButtonOutOfRange(16)
        );
        assert_eq!(
            RecoilDraft::new().set_gun(16).unwrap_err(),
            RecoilEditError::GunOutOfRange(16)
        );
    }

    #[test]
    fn o_plano_sem_placa_monta_os_frames_e_o_dry_run_nao_abre_io() {
        let mut draft = draft_with(3);
        draft.set_method_code(7).unwrap();
        let plan = draft
            .plan(0x3151, 0x5030, "exemplo local", 0, Some(0), true)
            .expect("plano sem placa");
        assert!(plan.dry_run);
        assert_eq!(plan.pages.len(), 1);
        assert_eq!(plan.pages[0][0], recoil::OPCODE_SET);
        assert_eq!(plan.pages[0][1], 0, "arma 0");
        // Sem IO nenhum: o NullIo recusa toda chamada, então um dry-run que
        // tocasse o dispositivo falharia em vez de fingir sucesso.
        let outcome = execute(&mut writeflow::NullIo, &plan);
        assert_eq!(outcome.verdict, Verdict::Simulated);
        assert_eq!(outcome.sent, 0);
    }

    #[test]
    fn a_ida_e_volta_pelo_fluxo_confere_tabela_e_botao() {
        let mut draft = draft_with(4);
        draft.set_gun(1).unwrap();
        draft.set_method_code(4).unwrap();
        let mut plan = draft
            .plan(0x3151, 0x5030, "demo", 0, Some(3), false)
            .expect("plano");
        plan.before = Some(Vec::new());
        let mut io = FakeRecoil::empty();
        let outcome = execute(&mut io, &plan);
        assert_eq!(outcome.verdict, Verdict::Landed, "{:?}", outcome.verdict);
        assert_eq!(outcome.sent, plan.pages.len() + 1);
        assert_eq!(
            io.buttons[3],
            ButtonFunction::Recoil {
                gun: 1,
                method: RecoilMethod::Sensitive
            }
        );

        // Um tiro diferente na placa vira Mismatch, nunca sucesso.
        let mut stubborn = FakeRecoil::empty();
        stubborn.corrupt = Some((0, 8, 9));
        stubborn.buttons = io.buttons;
        let outcome = execute(&mut stubborn, &plan);
        assert!(matches!(outcome.verdict, Verdict::Mismatch(_)), "{:?}", outcome.verdict);
    }

    #[test]
    fn a_edicao_de_um_tiro_respeita_as_faixas_da_ui_do_fornecedor() {
        let mut draft = draft_with(2);
        draft.set_bullet(0, 1, -127, 127).expect("extremos");
        assert_eq!(
            draft.bullets()[0],
            Bullet { delay_ms: 1, x: -127, y: 127 }
        );
        assert_eq!(
            draft.set_bullet(0, 0, 0, 0).unwrap_err(),
            RecoilEditError::DelayOutOfRange { row: 0, value: 0 }
        );
        assert_eq!(
            draft.set_bullet(0, 50, 128, 0).unwrap_err(),
            RecoilEditError::OffsetOutOfRange { row: 0, axis: "x", value: 128 }
        );
        assert_eq!(
            draft.set_bullet(2, 50, 0, 0).unwrap_err(),
            RecoilEditError::RowOutOfRange(2)
        );
        assert_eq!(draft.total_delay_ms(), 1 + 2);
        assert_eq!(draft.curve_points().len(), 3);
        assert_eq!(draft.curve_points()[0], (0.0, 0.0));
    }

    #[test]
    fn arrastar_a_linha_move_o_tiro_sem_perder_nenhum() {
        let mut draft = draft_with(3);
        draft.set_bullet(0, 10, 0, 0).unwrap();
        draft.set_bullet(1, 20, 0, 0).unwrap();
        draft.set_bullet(2, 30, 0, 0).unwrap();
        draft.move_bullet(0, 2).expect("move");
        let delays: Vec<u8> = draft.bullets().iter().map(|b| b.delay_ms).collect();
        assert_eq!(delays, vec![20, 30, 10]);
        assert_eq!(draft.move_bullet(0, 5).unwrap_err(), RecoilEditError::RowOutOfRange(5));
        assert_eq!(draft.bullets().len(), 3);
        assert_eq!(draft.remove_bullet(0).unwrap().delay_ms, 20);
        assert_eq!(draft.bullets().len(), 2);
    }

    #[test]
    fn a_tela_so_considera_a_leitura_valida_para_a_mesma_arma() {
        let mut page = RecoilPage::default();
        assert!(!page.read_matches(), "nada lido ainda");
        page.apply_read(3, vec![Bullet::new(50, 0, 1).unwrap()])
            .expect("leitura da arma 3");
        assert!(page.read_matches());
        page.draft.set_gun(4).unwrap();
        assert!(!page.read_matches(), "trocar de arma invalida a leitura");
        assert_eq!(
            page.apply_read(16, Vec::new()).unwrap_err(),
            RecoilEditError::GunOutOfRange(16)
        );
    }

    /// A tela tem de sobreviver a um quadro sem janela, tanto no estado vazio
    /// (sem dispositivo) quanto com a fixture CH585 — e não pode abrir o
    /// diálogo nem enviar nada por conta própria.
    #[test]
    fn a_tela_desenha_sem_placa_e_com_a_fixture_do_mouse() {
        use egui::{CentralPanel, RawInput};

        let ctx = egui::Context::default();
        let theme = crate::theme::Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        app.tab = Tab::Recoil;

        // Estado vazio: nenhuma placa selecionada.
        app.selection = None;
        for _ in 0..2 {
            ctx.begin_pass(RawInput::default());
            CentralPanel::default().show(&ctx, |ui| app.show_recoil(ui));
            let _ = ctx.end_pass();
        }
        assert!(app.confirm.is_none(), "o estado vazio não abre confirmação");

        // Com a fixture do mouse: o editor desenha a lista e a curva.
        app.selection = Some(Selection::MouseDemo);
        app.pages.recoil.draft.push_default().expect("um tiro");
        app.pages.recoil.draft.push_bullet(40, 2, -1).expect("segundo tiro");
        for _ in 0..2 {
            ctx.begin_pass(RawInput::default());
            CentralPanel::default().show(&ctx, |ui| app.show_recoil(ui));
            let _ = ctx.end_pass();
        }
        assert!(app.confirm.is_none(), "a tela não monta plano sem pedir");
        assert_eq!(app.pages.recoil.draft.bullets().len(), 2);
    }
}
