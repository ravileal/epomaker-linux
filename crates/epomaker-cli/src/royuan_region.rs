//! O caminho por região para as duas famílias ROYUAN.
//!
//! Até aqui o ROYUAN só tinha o caminho de páginas de [`crate::write_path`]:
//! oito perfis, duas camadas, `LEDPARAM` — e nada de cor por tecla. O modelo de
//! regiões de `epomaker-ops` já descreve sete regiões para yc500 e gen2,
//! incluindo `per_key_lighting`, mas a CLI não tinha um backend ROYUAN que o
//! implementasse sobre HID real: só o dublê de teste [`epomaker_ops::RegionSim`].
//!
//! Este módulo preenche esse buraco. Ele fala o fio diretamente (feature
//! reports de 64 bytes, sem `hidapi` no meio) atrás do trait [`FrameIo`], o que
//! deixa cada frame — inclusive os de cor por tecla — verificável com um
//! dublê de firmware, sem hardware.
//!
//! Regiões e fontes:
//!
//! * `identity` — `IDENTIFY` (0x8F), oito bytes;
//! * `keymap_layers` — páginas em bloco de `GET_KEYMATRIX`/`GET_FN`
//!   (`0x89`/`0x90` no yc500, `0x8A`/`0x90` no gen2), reescritas com
//!   `SET_KEYMATRIX`/`SET_FN` na mesma ordem perfil→camada→página;
//! * `lighting` — `LEDPARAM` (`0x87`/`0x07`), sete bytes;
//! * `macros` — `GET_MACRO` (0x8B) responde 64 bytes crus por `[slot, página]`,
//!   páginas 0..3; a escrita devolve páginas de 56 em `SET_MACRO` (`0x16` no
//!   yc500, `0x0B` no gen2), `re/analysis/he65v2/web/_src/PROTOCOL.md`
//!   ("Macros", 50 slots × 256 bytes). Cada slot são cinco páginas de escrita:
//!   quatro de 56 e a última com os 32 bytes que sobram — o `len` do cabeçalho
//!   é o tamanho real, e nenhum byte fora da região é inventado. Na HE65 V2
//!   esta placa só responde à leitura quando o control endpoint está livre: a
//!   primeira página depois da rajada de escrita volta como eco do pedido e a
//!   leitura é repetida com espera; ver [`RoyuanRegion::read_macros`];
//! * `per_key_lighting` — `LOAD_CUSTOM_LAYER` (0x8C) lê sete páginas de 56 e
//!   `SAVE_CUSTOM_LAYER` (0x0C) devolve as mesmas, com o cabeçalho v1/v2 que
//!   `royuan_codec::per_key` já codifica (126 teclas × 3 bytes = 378);
//! * `settings` — o bloco de opções como a placa o devolve
//!   (`GET_KBOPTION`, `0x86` no yc500, `0x89` no gen2) mais o debounce
//!   (`GET_DEBOUNCE`, `0x91`/`0x86`), oito bytes: seis do bloco de opções
//!   (o que cabe antes do checksum no byte 7), o debounce e uma reserva. A
//!   escrita devolve os seis bytes em `SET_KBOPTION` e o debounce no byte que a
//!   família documenta (2 no yc500, 1 no gen2). Os temporizadores de sleep
//!   ficam fora de propósito — a leitura devolve campos em offsets diferentes
//!   dos da escrita (`PROTOCOL.md`, "Sleep timers") e um restore cego poderia
//!   zerar temporizadores que não foram lidos.
//!
//! * `magnetic` — o bloco do ponto de acionamento por tecla do **gen2**:
//!   `GET_MULTI_MAGNETISM` (`0xE5`) por `[sub, 1, página]`, 38 páginas de 64
//!   bytes na tabela do protocolo ([`epomaker_ops::MAGNETIC_SUBS`]), guardadas
//!   **como vieram**; a escrita é `SET_MULTI_MAGNETISM` (`0x65`) com o mesmo
//!   `[sub, 1, página, último]` e o payload da página em 56 bytes, como o
//!   fornecedor pagina (`setMultiMagnetismInfo`, `base_1ce4de03.pretty.js`
//!   `1025-1040`). Nada é interpretado: o restore reescreve as mesmas páginas
//!   e a conferência é byte a byte. O tamanho é o medido na leitura (2432 no
//!   teto); a região é opcional no arquivo, então uma placa que não responde
//!   ao `0xE5` fica sem ela em vez de ganhar um bloco inventado.
//!
//! Toda leitura classifica a resposta em três vias — `RESPOSTA`, `RESPOSTA_VAZIA`
//! e `ECO` ([`crate::read_plan::ReplyClass`]) — em vez da regra antiga "frame
//! idêntico ao pedido = não suportado". Medido na HE65 V2 (`3151:5030`,
//! 2026-12-02): `0x84` `GET_PROFILE`, `0x86` `GET_DEBOUNCE`, `0x89`
//! `GET_KBOPTION` e `0x91` `GET_SLEEPTIME` respondem; o "eco" de antes era
//! checksum inválido nos frames de sonda e a resposta de valor 0, que a placa
//! devolve copiando o pedido (`89 01 … 75` → `89 00 … 75`). Só `0x8C` e `0x97`
//! devolvem o pedido inteiro. Todo frame de escrita passa pelo checksum
//! `0xFF - sum` do `royuan_codec`.
//!
//! # Geometria por família
//!
//! A geometria global de oito perfis × duas camadas × dez páginas de 56 é a da
//! **escrita** do yc500, não a da HE65 V2. O gen2 tem quatro perfis (`layer: 4`
//! no registro do modelo), lê a camada com **oito reports inteiros de 64
//! bytes** (`8a perfil ff página`, `n < 8`) e grava em dez páginas de 56 com 8
//! na última. Escrever os perfis 4..7 commitava fora do bloco do keymap
//! (`save` apaga `base + perfil << 12`), e é o que deixou a placa surda.
//!
//! A camada Fn do gen2 **não** entra: `GET_FN` (0x90) volta eco nessa placa e a
//! deixa surda, então não há leitura medida. Ela é declarada fora do keymap
//! gen2 ([`epomaker_ops::GEN2_KEYMAP_LAYERS`]) em vez de preenchida de zeros —
//! zeros faziam todo slot Fn parecer alterado e empurravam o diff para o
//! caminho de 160 frames.
//!
//! # Escrita por slot no gen2
//!
//! O fornecedor escreve **um perfil, camada base, dez frames**, com o bit de
//! commit (byte 5) só no último frame do lote — é ele que dispara o save de
//! flash adiado. Nosso caminho faz o mesmo: se o estado é conhecido (a última
//! leitura, que o backup já fez) e no máximo [`SLOT_WRITE_LIMIT`] slots de
//! quatro bytes mudam, manda só esses, um frame cada, commit no último. Acima
//! do teto, reescreve só as camadas que diferem, um lote de dez páginas por
//! perfil, commit na página 9.
//!
//! Nenhum dos dois caminhos lê antes de escrever: a leitura inteira
//! imediatamente antes do primeiro `SET` (80 GETs) é o que estola o control
//! endpoint. Quando o estado não é conhecido, o caminho de página grava sem
//! diff. Toda leitura de keymap espaça as páginas em [`READ_SPACING_MS`], e os
//! dois caminhos de escrita dormem 10 ms antes de cada transferência e 100 ms
//! depois do último frame do lote. Nenhum espera resposta.

use std::time::Duration;

use epomaker_hid::{packet, Transport, REPORT_LEN};
use epomaker_ops::{
    page_count, page_len, royuan_keymap_bytes, BoardFamily, OpError, RegionBackend, RegionKind,
    MAGNETIC_PAGE_BYTES, MAGNETIC_SUBS, ROYUAN_MAGNETIC,
};
use royuan_codec::macro_blob::{MACRO_BYTES, MACRO_SLOTS};
use royuan_codec::per_key::{
    decode_layers, encode_layer_read, encode_layer_write, LayerHeader, LAYER_BYTES,
};
use royuan_codec::{frame, ChecksumSlot, Family, KeymapPage, LayerKind, LedParam, Os, Speed};

use crate::read_plan::{classify_reply, ReplyClass};

/// Espera padrão entre enviar e ler, igual à do transporte da CLI.
pub const SETTLE_MS: u64 = 20;
/// Pausa do fornecedor antes de cada transferência de escrita (`SEND_TIME`).
pub const WRITE_PRE_MS: u64 = 10;
/// Pausa do fornecedor depois da última transferência de um lote.
pub const WRITE_POST_MS: u64 = 100;
/// Espaçamento mínimo entre duas leituras de página do keymap.
///
/// Uma rajada de `0x8A` sem pausa estola o control endpoint e a placa só volta
/// com replug; o hub do fornecedor chega a 100 ms por página. 30 ms é o piso
/// medido como seguro para uma leitura página a página.
pub const READ_SPACING_MS: u64 = 30;
/// Acima disto, o diff deixa de valer a pena e a camada inteira é reescrita.
///
/// O frame de slot único grava um slot por transferência; 32 slots são 32
/// frames curtos. Uma camada cheia passa disso, e aí a página inteira (uma
/// transferência por página) sai mais barata e é o caminho já medido.
pub const SLOT_WRITE_LIMIT: usize = 32;
/// Bytes de um slot de keymap.
const SLOT_BYTES: usize = royuan_codec::keymap::SLOT_LEN;
/// Bytes úteis por página em bloco (escrita).
const BULK_PAYLOAD: usize = 56;
/// Offset do payload dentro do feature report.
const BULK_OFFSET: usize = 8;
/// Páginas de macro que a leitura devolve por slot (64 bytes crus cada).
const MACRO_READ_PAGES: usize = MACRO_BYTES / REPORT_LEN;
/// Espera antes de repetir uma leitura de macro que voltou eco.
///
/// Medido na HE65 V2: a primeira leitura logo depois da rajada de escrita
/// devolve o próprio pedido e a placa volta a responder segundos depois — o
/// atraso é o save de flash dos 50 slots. As repetições esperam 250, 500 e
/// 1000 ms.
pub const MACRO_ECHO_RETRY_MS: u64 = 250;
/// Repetições depois do primeiro eco (o total é `1 + MACRO_ECHO_RETRIES`).
pub const MACRO_ECHO_RETRIES: u32 = 3;
/// Páginas de macro que a escrita envia por slot.
///
/// 256 bytes em páginas de 56 dão cinco páginas: quatro de 56 e a última com
/// os 32 que sobram (`ceil(256/56) = 5`). O `len` do cabeçalho é o tamanho
/// real de cada uma — 56, 56, 56, 56, 32 —, nunca 56 fixo.
const MACRO_WRITE_PAGES: usize = MACRO_BYTES.div_ceil(BULK_PAYLOAD);
/// Bytes que a última página de um slot carrega (`256 - 4*56`).
const MACRO_LAST_PAGE_BYTES: usize = MACRO_BYTES - (MACRO_WRITE_PAGES - 1) * BULK_PAYLOAD;
/// Bytes do bloco de opções (`settings`).
const SETTINGS_BYTES: usize = 8;
/// `GET_MULTI_MAGNETISM`: o bloco magnético por sub-índice e página.
pub const MAGNETIC_OPCODE_GET: u8 = 0xE5;
/// `SET_MULTI_MAGNETISM`: a escrita do mesmo bloco (`0xE5 ^ 0x80`).
pub const MAGNETIC_OPCODE_SET: u8 = 0x65;
/// Nonce do byte 1 nos GETs de configuração.
///
/// O pedido do fornecedor de um GET é só o opcode; o byte 1 nunca é campo de
/// entrada. Medido na HE65 V2 (`3151:5030`, 2026-12-02): `89 01 00 00 00 00 00
/// 75` volta `89 00 00 00 00 00 00 75` — payload `01` virou `00` e o checksum
/// ficou igual. Com o nonce, resposta de valor 0 deixa de ser confundida com
/// eco: o payload zerado difere do pedido.
pub const SETTINGS_NONCE: u8 = 0x01;
/// Segundo nonce, usado só quando o primeiro volta idêntico ao pedido.
///
/// Um valor que coincide com o nonce (perfil 1 com nonce 1) devolve um frame
/// byte-idêntico ao pedido, indistinguível de eco. Repetir a sonda com outro
/// nonce separa os dois: eco devolve o novo pedido inteiro; a resposta devolve
/// o valor de novo (agora diferente do pedido).
pub const SETTINGS_NONCE_ALT: u8 = 0x02;

/// Os quatro GETs de configuração, cada um com o seu veredito.
///
/// O blob da região `settings` só tem oito bytes (seis do `KBOPTION`, o
/// debounce e uma reserva), então perfil e temporizadores não cabem nele. Ler
/// os quatro mesmo assim prova que eles respondem e é o que impede o relatório
/// de chamar de "não suportada" uma placa que está respondendo valor 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRegisters {
    /// Perfil ativo (`GET_PROFILE`, 0x84 no gen2) — byte 1 da resposta.
    pub profile: u8,
    /// Seis bytes do bloco de opções (`GET_KBOPTION`), bytes 1..7.
    pub options: [u8; 6],
    /// Debounce em ms (`GET_DEBOUNCE`) — byte 1 no gen2, 2 no yc500.
    pub debounce: u8,
    /// Payload cru do `GET_SLEEPTIME`, bytes 1..7 (os offsets dependem da
    /// família e da escrita; aqui não se interpreta).
    pub sleep: [u8; 6],
    /// Veredito de cada leitura, na ordem em que os frames saíram.
    pub verdicts: [(&'static str, ReplyClass); 4],
}

impl SettingsRegisters {
    /// Uma linha por veredito, para relatório: `GET_PROFILE RESPOSTA`.
    pub fn render_verdicts(&self) -> Vec<String> {
        self.verdicts
            .iter()
            .map(|(name, class)| format!("{name} {}", class.label()))
            .collect()
    }
}

/// Perfis que a família endereça (4 no gen2, 8 no yc500).
pub fn royuan_profiles(family: Family) -> usize {
    epomaker_ops::royuan_profiles(family)
}

/// Camadas capturadas por família (só a base no gen2; a Fn não tem leitura).
pub fn royuan_layers(family: Family) -> usize {
    epomaker_ops::royuan_layers(family)
}

/// Bytes de uma camada (504 no yc500, 512 no gen2).
pub fn royuan_layer_bytes(family: Family) -> usize {
    epomaker_ops::royuan_layer_bytes(family)
}

/// Tamanho do blob de keymap de uma família ROYUAN.
///
/// yc500: 8 perfis × 2 camadas × 504 = 8064. gen2: 4 perfis × 1 camada × 512 =
/// 2048 — a geometria real da placa, não o teto de oito perfis.
pub fn royuan_keymap_len(family: Family) -> usize {
    royuan_keymap_bytes(family)
}

/// Páginas que a leitura do keymap percorre por camada.
///
/// gen2: oito reports de 64 bytes inteiros (a leitura e a escrita têm formas
/// diferentes de propósito). yc500: as nove páginas de 56.
fn read_pages(family: Family) -> u8 {
    match family {
        Family::Gen2 => royuan_codec::keymap::GEN2_READ_PAGES,
        Family::Yc500 => page_count(family),
    }
}

/// Bytes que cada página de leitura entrega.
fn read_page_bytes(family: Family) -> usize {
    match family {
        Family::Gen2 => REPORT_LEN,
        Family::Yc500 => BULK_PAYLOAD,
    }
}

/// O mínimo que o backend precisa do fio: enviar um report e ler outro.
///
/// `epomaker_hid::Transport` implementa; os testes usam um firmware falso. É o
/// mesmo desenho de `epomaker_hw::FeatureTransport`, mas local, porque este
/// módulo precisa de `exchange` com settle e de escritas sem resposta.
pub trait FrameIo {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String>;

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String>;

    /// Envia, espera e lê. Um `Err` é timeout/transporte — nunca "sem resposta".
    fn exchange(
        &mut self,
        frame: &[u8; REPORT_LEN],
        settle_ms: u64,
    ) -> Result<[u8; REPORT_LEN], String> {
        self.send_frame(frame)?;
        std::thread::sleep(Duration::from_millis(settle_ms));
        self.recv_frame()
    }
}

impl FrameIo for Transport {
    fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.send(frame).map_err(|error| error.to_string())
    }

    fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
        self.recv().map_err(|error| error.to_string())
    }
}

/// Backend de regiões de uma placa ROYUAN sobre um canal de feature reports.
pub struct RoyuanRegion<IO: FrameIo> {
    io: IO,
    family: Family,
    settle_ms: u64,
    reads: usize,
    writes: usize,
    pre_write: Duration,
    post_write: Duration,
    /// Espaço entre páginas de uma leitura de keymap.
    read_gap: Duration,
    /// Última imagem de keymap conhecida (a que o backup leu, ou a que a
    /// própria escrita acabou de deixar). É dela que sai o diff — nunca de uma
    /// leitura logo antes do primeiro `SET`.
    known: Option<Vec<u8>>,
    /// Quem dorme entre as transferências. O padrão é `std::thread::sleep`; os
    /// testes injetam um gravador e rodam sem espera.
    sleeper: Box<dyn FnMut(Duration)>,
}

impl RoyuanRegion<Transport> {
    /// Abre a coleção do fornecedor para uma placa ROYUAN.
    pub fn open(vendor_id: u16, product_id: u16, family: Family) -> Result<Self, String> {
        let transport =
            Transport::open(vendor_id, product_id).map_err(|error| error.to_string())?;
        Ok(Self::new(transport, family))
    }
}

impl<IO: FrameIo> RoyuanRegion<IO> {
    pub fn new(io: IO, family: Family) -> Self {
        Self {
            io,
            family,
            settle_ms: SETTLE_MS,
            reads: 0,
            writes: 0,
            pre_write: Duration::from_millis(WRITE_PRE_MS),
            post_write: Duration::from_millis(WRITE_POST_MS),
            read_gap: Duration::from_millis(READ_SPACING_MS),
            known: None,
            sleeper: Box::new(std::thread::sleep),
        }
    }

    /// Ajusta a espera entre enviar e ler (testes com firmware lento).
    pub fn with_settle(mut self, settle_ms: u64) -> Self {
        self.settle_ms = settle_ms;
        self
    }

    /// Troca o ritmo das escritas (o padrão é o do fornecedor: 10 ms antes de
    /// cada transferência e 100 ms depois da última).
    pub fn with_pacing(mut self, before: Duration, after: Duration) -> Self {
        self.pre_write = before;
        self.post_write = after;
        self
    }

    /// Troca o espaço entre páginas de leitura do keymap.
    pub fn with_read_spacing(mut self, gap: Duration) -> Self {
        self.read_gap = gap;
        self
    }

    /// Injeta quem dorme — os testes gravam as pausas em vez de esperá-las.
    pub fn with_sleeper<F>(mut self, sleeper: F) -> Self
    where
        F: FnMut(Duration) + 'static,
    {
        self.sleeper = Box::new(sleeper);
        self
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    /// Devolve o canal (testes leem o estado do firmware falso depois).
    pub fn into_inner(self) -> IO {
        self.io
    }

    /// O canal, por referência (inspeção do dublê em teste).
    pub fn io(&self) -> &IO {
        &self.io
    }

    pub fn io_mut(&mut self) -> &mut IO {
        &mut self.io
    }

    // ------------------------------------------------------------- primitivas

    /// Envia um frame e conta a leitura; um `Err` é transporte, nunca
    /// "sem resposta".
    fn exchange(
        &mut self,
        request: &[u8; REPORT_LEN],
        region: &str,
    ) -> Result<[u8; REPORT_LEN], OpError> {
        let reply = self
            .io
            .exchange(request, self.settle_ms)
            .map_err(|reason| OpError::ReadFailed {
                region: region.to_string(),
                reason,
            })?;
        self.reads += 1;
        Ok(reply)
    }

    /// `GET`: envia e classifica a resposta em três vias.
    ///
    /// Só `ECO` é falha — `RESPOSTA` e `RESPOSTA_VAZIA` (valor 0 legítimo) são
    /// resposta. A regra antiga, "frame idêntico ao pedido = não suportado",
    /// transformava a resposta de valor 0 em opcode inexistente.
    fn get(
        &mut self,
        opcode: u8,
        payload: &[u8],
        region: &str,
    ) -> Result<[u8; REPORT_LEN], OpError> {
        let request = packet(opcode, payload);
        let reply = self.exchange(&request, region)?;
        match classify_reply(&request, &reply) {
            ReplyClass::Echo => Err(OpError::ReadFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.0x_came_back_echo_the_frame",
                    a0 = format!("{:02x}", opcode)
                )
                .to_string(),
            }),
            ReplyClass::Answer | ReplyClass::EmptyAnswer => Ok(reply),
        }
    }

    /// `GET` de configuração com nonce no byte 1.
    ///
    /// Devolve o frame e o veredito. Só quando o primeiro nonce volta
    /// byte-idêntico ao pedido é que uma segunda sonda com outro nonce é feita:
    /// um eco devolve o novo pedido inteiro; um valor que calhava de ser igual
    /// ao nonce (perfil 1 com nonce 1) devolve o valor e vira `RESPOSTA`.
    fn get_classified(
        &mut self,
        opcode: u8,
        region: &str,
    ) -> Result<([u8; REPORT_LEN], ReplyClass), OpError> {
        let request = packet(opcode, &[SETTINGS_NONCE]);
        let reply = self.exchange(&request, region)?;
        let class = classify_reply(&request, &reply);
        if class != ReplyClass::Echo {
            return Ok((reply, class));
        }
        let alt = packet(opcode, &[SETTINGS_NONCE_ALT]);
        let reply = self.exchange(&alt, region)?;
        let class = classify_reply(&alt, &reply);
        if class == ReplyClass::Echo {
            return Err(OpError::ReadFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.0x_came_back_echo_frame_identical",
                    a0 = format!("{:02x}", opcode),
                    a1 = format!("{:02x}", SETTINGS_NONCE),
                    a2 = format!("{:02x}", SETTINGS_NONCE_ALT)
                )
                .to_string(),
            });
        }
        Ok((reply, class))
    }

    /// `SET`: um frame e nenhuma resposta esperada.
    fn put(&mut self, frame: [u8; REPORT_LEN], region: &str) -> Result<(), OpError> {
        self.io
            .send_frame(&frame)
            .map_err(|reason| OpError::WriteFailed {
                region: region.to_string(),
                reason,
            })?;
        self.writes += 1;
        Ok(())
    }

    fn family_scope(&self) -> BoardFamily {
        BoardFamily::from_royuan(self.family)
    }

    // --------------------------------------------------------------- leituras

    fn read_identity(&mut self) -> Result<Vec<u8>, OpError> {
        let reply = self.get(self.family.identify(), &[], "identity")?;
        Ok(reply[..8].to_vec())
    }

    /// Lê o keymap na geometria de **leitura** de cada família.
    ///
    /// gen2: quatro perfis, camada base, oito reports de 64 bytes por camada
    /// (512 bytes). yc500: oito perfis, duas camadas, nove páginas de 56.
    /// Todas as páginas são espaçadas em `read_gap`; a última imagem lida fica
    /// guardada como estado conhecido, que é o que o diff usa depois.
    fn read_keymap(&mut self) -> Result<Vec<u8>, OpError> {
        let region = "keymap_layers";
        let family = self.family;
        let mut out = Vec::with_capacity(royuan_keymap_len(family));
        let page_bytes = read_page_bytes(family);
        let layers: &[LayerKind] = match royuan_layers(family) {
            1 => &[LayerKind::Base],
            _ => &[LayerKind::Base, LayerKind::Fn],
        };
        for profile in 0..royuan_profiles(family) {
            for layer in layers {
                for page in 0..read_pages(family) {
                    if !(profile == 0 && matches!(layer, LayerKind::Base) && page == 0) {
                        let gap = self.read_gap;
                        (self.sleeper)(gap);
                    }
                    let opcode = match layer {
                        LayerKind::Base => family.keymap_get(),
                        LayerKind::Fn => family.fn_get(),
                    };
                    let len = page_len(family, page).min(page_bytes);
                    let reply = self
                        .get(
                            opcode,
                            &page_header(family, profile as u8, page, len),
                            region,
                        )
                        .map_err(|error| OpError::ReadFailed {
                            region: rust_i18n::t!(
                                "cli.royuan_region.profile_page",
                                a0 = region,
                                a1 = profile,
                                a2 = page
                            )
                            .to_string(),
                            reason: error.to_string(),
                        })?;
                    match family {
                        // O gen2 devolve o report inteiro: 8 × 64 = 512.
                        Family::Gen2 => out.extend_from_slice(&reply[..page_bytes]),
                        Family::Yc500 => {
                            out.extend_from_slice(&reply[BULK_OFFSET..BULK_OFFSET + len])
                        }
                    }
                }
            }
        }
        debug_assert_eq!(out.len(), royuan_keymap_len(family));
        self.known = Some(out.clone());
        Ok(out)
    }

    fn read_lighting(&mut self) -> Result<Vec<u8>, OpError> {
        let reply = self.get(self.family.ledparam_get(), &[], "lighting")?;
        let value = LedParam::decode(self.family, &reply).map_err(|error| OpError::ReadFailed {
            region: "lighting".to_string(),
            reason: error.to_string(),
        })?;
        Ok(epomaker_ops::keyboard::lighting_bytes(value, self.family).to_vec())
    }

    /// Lê os macros na forma que a placa responde, página a página.
    ///
    /// O frame é `[0x8B, slot, página, 0, 0, 0, 0, ck]` — e para `slot 0,
    /// página 0` são exatamente os oito bytes do pedido sem payload,
    /// `8b 00 00 00 00 00 00 74`, o mesmo frame de
    /// `epomaker raw 0x3151 0x5030 0x8b`. O payload de slot/página **não** é o
    /// que esta placa recusa: a captura leu os 12 800 bytes com este frame, e
    /// o backend de conferência usa o mesmo (4 páginas de 64 por slot, 50
    /// slots), então o blob remontado é idêntico ao do backup.
    ///
    /// O que a placa recusa é a **primeira leitura logo depois da rajada de
    /// escrita de macro**: o control endpoint devolve o último buffer de saída
    /// — o nosso próprio pedido — em vez da página, e segundos depois responde
    /// normal. Por isso as páginas são espaçadas por `read_gap` e um eco é
    /// repetido com espera crescente. Eco que sobrevive às tentativas é erro
    /// de leitura nomeando o slot e a página; nunca vira página aceita.
    ///
    /// Byte a byte, o pedido de slot 0/página 0 é `8b 00 00 00 00 00 00 74` e
    /// o frame medido como respondido é `8b 00 00 00 00 00 00 75`: o único byte
    /// que difere é o checksum (0x74 = `0xFF - soma`, o do codec; 0x75 = a
    /// soma dos oito bytes dando zero). Esta placa **não** valida esse byte: a
    /// captura leu 12 800 bytes com 0x74. Trocar a convenção por 0x75 seria
    /// palpite contra a única leitura medida que funcionou.
    fn read_macros(&mut self) -> Result<Vec<u8>, OpError> {
        let mut out = Vec::with_capacity(MACRO_SLOTS as usize * MACRO_BYTES);
        for slot in 0..MACRO_SLOTS {
            for page in 0..MACRO_READ_PAGES as u8 {
                let first = slot == 0 && page == 0;
                let reply = self.macro_page(slot, page, first)?;
                out.extend_from_slice(&reply);
            }
        }
        Ok(out)
    }

    /// Um `GET_MACRO` com espera entre páginas e repetição no eco.
    ///
    /// O primeiro login é o único que não espera: o `read_gap` existe para
    /// espaçar a rajada, não para atrasar o começo.
    fn macro_page(&mut self, slot: u8, page: u8, first: bool) -> Result<[u8; REPORT_LEN], OpError> {
        let opcode = self.family.macro_get();
        let request = packet(opcode, &[slot, page]);
        if !first {
            let gap = self.read_gap;
            (self.sleeper)(gap);
        }
        let mut attempt = 0u32;
        loop {
            let reply = self.exchange(&request, "macros")?;
            // A resposta de macro é o blob cru (sem eco de opcode); só o eco
            // literal do nosso pedido é recusado — RESPOSTA e RESPOSTA_VAZIA
            // (página toda zero) são páginas.
            if classify_reply(&request, &reply).is_answer() {
                return Ok(reply);
            }
            if attempt >= MACRO_ECHO_RETRIES {
                let extra = if MACRO_ECHO_RETRIES == 1 {
                    rust_i18n::t!("cli.royuan_region.1_new_attempt").to_string()
                } else {
                    rust_i18n::t!("cli.royuan_region.new_attempts", a0 = MACRO_ECHO_RETRIES)
                        .to_string()
                };
                return Err(OpError::ReadFailed {
                    region: "macros".to_string(),
                    reason: rust_i18n::t!(
                        "cli.royuan_region.0x_slot_page_came_back_as",
                        a0 = format!("{:02x}", opcode),
                        a1 = slot,
                        a2 = page,
                        a3 = extra,
                        a4 = MACRO_ECHO_RETRY_MS
                    )
                    .to_string(),
                });
            }
            let wait = MACRO_ECHO_RETRY_MS << attempt;
            (self.sleeper)(Duration::from_millis(wait));
            attempt += 1;
        }
    }

    fn read_per_key(&mut self) -> Result<Vec<u8>, OpError> {
        let header = LayerHeader::for_family(self.family);
        let requests =
            encode_layer_read(self.family, header, 0).map_err(|error| OpError::ReadFailed {
                region: "per_key_lighting".to_string(),
                reason: error.to_string(),
            })?;
        let mut replies = Vec::with_capacity(requests.len());
        for request in requests {
            let reply = self.exchange(&request, "per_key_lighting")?;
            if !classify_reply(&request, &reply).is_answer() {
                return Err(OpError::ReadFailed {
                    region: "per_key_lighting".to_string(),
                    reason: rust_i18n::t!("cli.royuan_region.0x8c_came_back_echo_frame_byte")
                        .into_owned()
                        .to_string(),
                });
            }
            replies.push(reply);
        }
        let bytes = decode_layers(header, &replies).map_err(|error| OpError::ReadFailed {
            region: "per_key_lighting".to_string(),
            reason: error.to_string(),
        })?;
        debug_assert_eq!(bytes.len(), LAYER_BYTES);
        Ok(bytes)
    }

    /// Lê o bloco magnético **cru**, página por página, como o fornecedor.
    ///
    /// `0xE5` leva `[sub, 1, página]` (`n[1]=t, n[2]=1, n[3]=a`,
    /// `base_1ce4de03.pretty.js:833-836`) e devolve o report inteiro; o
    /// fornecedor concatena os 64 bytes sem cortar cabeçalho
    /// (`_getMulitMagnetismCMD`, `831-841`). Aqui é a mesma coisa: o blob é a
    /// concatenação das páginas, na ordem `MAGNETIC_SUBS` → página, guardadas
    /// **como vieram**. Nada é interpretado, nada é reordenado.
    ///
    /// O tamanho vem da tabela do protocolo (não é chute): 11 sub-índices, 38
    /// páginas de 64 = 2432 no teto. Eco no `0xE5` (a placa não tem o bloco)
    /// é erro de leitura: quem decide se a região entra no arquivo é o modelo
    /// de regiões, e a região medida fica ausente em vez de zerada.
    ///
    /// Só o gen2: o yc500 não tem leitura medida desta crate.
    fn read_magnetic(&mut self) -> Result<Vec<u8>, OpError> {
        let region = "magnetic";
        if self.family != Family::Gen2 {
            return Err(OpError::UnsupportedRegion {
                region: region.to_string(),
                reason: rust_i18n::t!("cli.royuan_region.the_measured_magnetic_block_is_gen2")
                    .to_string(),
            });
        }
        let mut out = Vec::with_capacity(ROYUAN_MAGNETIC);
        let mut first = true;
        for (sub, pages) in MAGNETIC_SUBS {
            for page in 0..pages {
                if !first {
                    let gap = self.read_gap;
                    (self.sleeper)(gap);
                }
                first = false;
                let reply = self
                    .get(MAGNETIC_OPCODE_GET, &[sub, 1, page], region)
                    .map_err(|error| OpError::ReadFailed {
                        region: rust_i18n::t!(
                            "cli.royuan_region.sub_page",
                            a0 = region,
                            a1 = sub,
                            a2 = page
                        )
                        .to_string(),
                        reason: error.to_string(),
                    })?;
                // Os 64 bytes como vieram: a página de leitura ocupa o report
                // inteiro (layout `Bare`), inclusive os bytes que parecem
                // cabeçalho — não há cabeçalho para descartar.
                out.extend_from_slice(&reply);
            }
        }
        debug_assert_eq!(out.len(), ROYUAN_MAGNETIC);
        Ok(out)
    }

    /// Reescreve o bloco magnético com a geometria de escrita do fornecedor.
    ///
    /// `SET_MULTI_MAGNETISM` (`0x65`) leva `[0x65, sub, 1, página, último]`,
    /// zeros nos bytes 5..8 e o payload em 56 bytes a partir do offset 8
    /// (`setMultiMagnetismInfo`, `1025-1040`: `d[0]=0x65, d[1]=sub, d[2]=1`,
    /// depois `d[3]=R, d[4]=último` e `new Uint8Array([...d, ...Y])` com
    /// `g.slice(R*56, (R+1)*56)`). O bloco é fatiado em 56 bytes por página,
    /// dentro de cada sub-índice, com o flag de último na última fatia — o
    /// mesmo caminho que o macro usa, e nenhum byte fora do bloco é inventado.
    ///
    /// A leitura é de 64 bytes por página e a escrita de 56: são as duas
    /// geometrias do mesmo bloco no protocolo, e por isso o blob é gravado
    /// fatiado, não página a página.
    fn write_magnetic(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "magnetic";
        if self.family != Family::Gen2 {
            return Err(OpError::UnsupportedRegion {
                region: region.to_string(),
                reason: rust_i18n::t!("cli.royuan_region.the_measured_magnetic_block_is_gen2")
                    .to_string(),
            });
        }
        if bytes.is_empty()
            || bytes.len() > ROYUAN_MAGNETIC
            || bytes.len() % MAGNETIC_PAGE_BYTES != 0
        {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.magnetic_block_of_bytes_is_not",
                    a0 = bytes.len(),
                    a1 = MAGNETIC_PAGE_BYTES,
                    a2 = ROYUAN_MAGNETIC
                )
                .to_string(),
            });
        }
        let mut offset = 0usize;
        for (sub, pages) in MAGNETIC_SUBS {
            if offset >= bytes.len() {
                break;
            }
            let take = (pages as usize * MAGNETIC_PAGE_BYTES).min(bytes.len() - offset);
            let sub_bytes = &bytes[offset..offset + take];
            offset += take;
            let total = sub_bytes.len().div_ceil(BULK_PAYLOAD);
            for (page, chunk) in sub_bytes.chunks(BULK_PAYLOAD).enumerate() {
                let last = page + 1 == total;
                let mut report =
                    frame::frame_with(MAGNETIC_OPCODE_SET, &[sub, 1, page as u8, u8::from(last)]);
                frame::place_payload(&mut report, BULK_OFFSET, chunk).map_err(|error| {
                    OpError::WriteFailed {
                        region: region.to_string(),
                        reason: error.to_string(),
                    }
                })?;
                let report = frame::seal(report, ChecksumSlot::Byte7);
                self.pace_before_transfer();
                self.put(report, region)?;
            }
        }
        debug_assert_eq!(offset, bytes.len(), "o bloco cobriu os sub-índices");
        self.pace_after_batch();
        Ok(())
    }

    /// Lê os quatro GETs de configuração com a classificação de três vias.
    ///
    /// O blob da região só carrega o `KBOPTION` (seis bytes) e o debounce; o
    /// perfil (`0x84`) e os temporizadores (`0x91`) não têm byte reservado, mas
    /// são lidos de qualquer forma — é a leitura deles que prova que a placa
    /// responde e que um valor zero é resposta, não eco.
    pub fn read_settings_registers(&mut self) -> Result<SettingsRegisters, OpError> {
        let (options, options_class) =
            self.get_classified(self.family.options_get(), "settings (GET_KBOPTION)")?;
        let mut option_bytes = [0u8; 6];
        option_bytes.copy_from_slice(&options[1..7]);

        let (debounce, debounce_class) =
            self.get_classified(self.family.debounce_get(), "settings (GET_DEBOUNCE)")?;

        let (profile, profile_class) =
            self.get_classified(self.family.profile_get(), "settings (GET_PROFILE)")?;

        let (sleep, sleep_class) =
            self.get_classified(self.family.sleep_get(), "settings (GET_SLEEPTIME)")?;
        let mut sleep_bytes = [0u8; 6];
        sleep_bytes.copy_from_slice(&sleep[1..7]);

        Ok(SettingsRegisters {
            profile: profile[1],
            options: option_bytes,
            debounce: debounce[debounce_value_index(self.family)],
            sleep: sleep_bytes,
            verdicts: [
                ("GET_KBOPTION", options_class),
                ("GET_DEBOUNCE", debounce_class),
                ("GET_PROFILE", profile_class),
                ("GET_SLEEPTIME", sleep_class),
            ],
        })
    }

    fn read_settings(&mut self) -> Result<Vec<u8>, OpError> {
        let values = self.read_settings_registers()?;
        // Seis bytes do bloco de opções cabem antes do checksum (byte 7); o
        // debounce vem do seu próprio GET, e o oitavo byte é reserva — perfil
        // e temporizadores não são escritos por esta região, então guardá-los
        // aqui faria um backup antigo (byte 7 = 0) divergir na releitura.
        let mut bytes = values.options.to_vec();
        bytes.push(values.debounce);
        bytes.push(0);
        Ok(bytes)
    }

    // --------------------------------------------------------------- escritas

    /// Dorme o ritmo do fornecedor: 10 ms antes de cada transferência.
    fn pace_before_transfer(&mut self) {
        let duration = self.pre_write;
        (self.sleeper)(duration);
    }

    /// Dorme o ritmo do fornecedor: 100 ms depois do último frame do lote.
    ///
    /// É o `vendorSleep` depois do commit, quando o save de flash adiado está
    /// rodando; o próximo lote não pode começar no meio do erase.
    fn pace_after_batch(&mut self) {
        let duration = self.post_write;
        (self.sleeper)(duration);
    }

    /// Slots que diferem entre o estado conhecido e o alvo.
    ///
    /// Só percorre as camadas que a família expõe (`royuan_layers`): no gen2 a
    /// Fn não existe, então ela não entra no diff e não pode empurrar a escrita
    /// para o caminho de página. Devolve `None` quando as mudanças passam de
    /// `limit`.
    fn differing_slots(
        &self,
        current: &[u8],
        target: &[u8],
        limit: usize,
    ) -> Option<Vec<SlotChange>> {
        let per_layer = royuan_layer_bytes(self.family);
        let layers = royuan_layers(self.family);
        let mut changes = Vec::new();
        for profile in 0..royuan_profiles(self.family) {
            for layer_tag in 0..layers {
                let layer = if layer_tag == 0 {
                    LayerKind::Base
                } else {
                    LayerKind::Fn
                };
                let start = (profile * layers + layer_tag) * per_layer;
                let old = &current[start..start + per_layer];
                let new = &target[start..start + per_layer];
                for slot in 0..per_layer / SLOT_BYTES {
                    let at = slot * SLOT_BYTES;
                    if old[at..at + SLOT_BYTES] == new[at..at + SLOT_BYTES] {
                        continue;
                    }
                    if changes.len() == limit {
                        return None;
                    }
                    let mut value = [0u8; SLOT_BYTES];
                    value.copy_from_slice(&new[at..at + SLOT_BYTES]);
                    changes.push(SlotChange {
                        profile: profile as u8,
                        layer,
                        slot: slot as u8,
                        value,
                    });
                }
            }
        }
        Some(changes)
    }

    /// O frame de slot único do gen2: `0a perfil slot 00 00 commit 00 ck` na
    /// camada base e `10 fnSys perfil slot 00 commit 00 ck` na Fn, com o valor
    /// de quatro bytes no offset 8 — o frame do `setKeyConfigSimple` medido na
    /// HE65 V2 (`re/analysis/keymap-write/REPORT.md`).
    ///
    /// `commit` é o byte 5: o fornecedor o levanta **só no último frame do
    /// lote**, porque ele inicia um save de flash adiado.
    fn slot_frame(&self, change: &SlotChange, commit: bool) -> Result<[u8; REPORT_LEN], OpError> {
        let flag = u8::from(commit);
        let (opcode, fields) = match change.layer {
            LayerKind::Base => (
                self.family.keymap_set(),
                [change.profile, change.slot, 0, 0, flag, 0],
            ),
            // `SET_FN`: o cabeçalho do fornecedor é `[0x10, fnSys, perfil, slot]`
            // (`setFnKeyConfigSimple`), com `fnSys = 0` para Windows.
            LayerKind::Fn => (
                self.family.fn_set(),
                [0, change.profile, change.slot, 0, flag, 0],
            ),
        };
        let mut report = frame::frame_with(opcode, &fields);
        frame::place_payload(&mut report, BULK_OFFSET, &change.value).map_err(|error| {
            OpError::WriteFailed {
                region: "keymap_layers".to_string(),
                reason: error.to_string(),
            }
        })?;
        Ok(frame::seal(report, ChecksumSlot::Byte7))
    }

    /// Escreve só os slots que mudaram, um frame cada, sem esperar resposta.
    ///
    /// O commit vai no último frame — num lote de um frame, nele mesmo, que é
    /// o caso provado na placa.
    fn write_slots(&mut self, changes: &[SlotChange], region: &str) -> Result<(), OpError> {
        if changes.is_empty() {
            return Ok(());
        }
        let last = changes.len() - 1;
        for (index, change) in changes.iter().enumerate() {
            let report = self.slot_frame(change, index == last)?;
            self.pace_before_transfer();
            self.put(report, region)?;
        }
        self.pace_after_batch();
        Ok(())
    }

    fn write_keymap(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "keymap_layers";
        let expected = royuan_keymap_len(self.family);
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.bytes_expected_received",
                    a0 = expected,
                    a1 = bytes.len()
                )
                .to_string(),
            });
        }
        // Nada de leitura aqui: o estado vem da última leitura (o backup já a
        // fez) ou da escrita anterior. Ler o keymap inteiro antes do primeiro
        // SET é o que estola o endpoint.
        let known = self.known.clone().filter(|image| image.len() == expected);
        if self.family == Family::Gen2 {
            if let Some(current) = known.as_deref() {
                if let Some(changes) = self.differing_slots(current, bytes, SLOT_WRITE_LIMIT) {
                    self.write_slots(&changes, region)?;
                    self.known = Some(bytes.to_vec());
                    return Ok(());
                }
            }
        }
        self.write_keymap_pages(bytes, known.as_deref())?;
        self.known = Some(bytes.to_vec());
        Ok(())
    }

    /// Caminho de página: um lote por camada, commit só na última página.
    ///
    /// No gen2 o lote é um perfil, camada base, dez páginas — exatamente a
    /// chamada do fornecedor (`setKeyConfig(perfil)`). Camadas iguais ao
    /// estado conhecido são puladas, o que evita um erase de flash por perfil
    /// quando só um mudou.
    fn write_keymap_pages(&mut self, bytes: &[u8], baseline: Option<&[u8]>) -> Result<(), OpError> {
        let region = "keymap_layers";
        let layer_len = royuan_layer_bytes(self.family);
        let layers = royuan_layers(self.family);
        let mut offset = 0usize;
        for profile in 0..royuan_profiles(self.family) as u8 {
            for layer_tag in 0..layers {
                let layer = if layer_tag == 0 {
                    LayerKind::Base
                } else {
                    LayerKind::Fn
                };
                let payload = &bytes[offset..offset + layer_len];
                let unchanged = baseline
                    .map(|image| &image[offset..offset + layer_len] == payload)
                    .unwrap_or(false);
                offset += layer_len;
                if unchanged {
                    continue;
                }
                for page in 0..page_count(self.family) {
                    let start = page as usize * BULK_PAYLOAD;
                    let len = page_len(self.family, page);
                    let last = page + 1 == page_count(self.family);
                    let report = page_frame(
                        self.family,
                        layer,
                        profile,
                        page,
                        last,
                        &payload[start..start + len],
                    )?;
                    self.pace_before_transfer();
                    self.put(report, region)?;
                }
                // A página 9 carrega o commit: espera o save antes do próximo
                // lote.
                self.pace_after_batch();
            }
        }
        Ok(())
    }

    fn write_lighting(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "lighting";
        if bytes.len() != 7 {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.7_bytes_expected_received",
                    a0 = bytes.len()
                )
                .to_string(),
            });
        }
        let speed =
            Speed::from_wire(self.family, bytes[1]).map_err(|error| OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            })?;
        let value = LedParam::new(
            bytes[0],
            speed,
            bytes[2],
            bytes[3] >> 4,
            royuan_codec::LedFlags::from_code(bytes[3]),
            royuan_codec::Rgb::from_wire(bytes[4], bytes[5], bytes[6]),
        );
        let report = value
            .encode_set(self.family)
            .map_err(|error| OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            })?;
        self.pace_before_transfer();
        self.put(report, region)?;
        self.pace_after_batch();
        Ok(())
    }

    /// Escreve o bloco de macros com a geometria real da região.
    ///
    /// 12 800 bytes = 50 slots × 256, cinco páginas de 56 por slot: quatro
    /// cheias (0, 56, 112, 168) e a última com os 32 bytes que sobram em 224.
    /// O cabeçalho é `[0x0B, slot, página, len, último, 0, 0]` e o byte 3 leva o
    /// tamanho **real** do payload daquela página — 56 nas quatro primeiras, 32
    /// na última — nunca 56 fixo com o resto zerado.
    ///
    /// A última página não é completada com zeros até 56: 256 não é múltiplo de
    /// 56, então os 24 bytes que faltam cairiam em `slot*256+256..280`, o
    /// começo do slot seguinte (e, no slot 49, em 12 800..12 824, já fora da
    /// região). O vendor pode zerar porque reescreve todos os slots em ordem e
    /// a página 0 do slot seguinte desfaz a sobra; um restore que grava só os
    /// slots que mudaram não tem essa garantia — foi assim que uma sobra de
    /// zeros virou corrupção medida. Aqui o payload de cada página é
    /// exatamente `bytes[base..base+len]`: nenhum byte inventado, nenhum
    /// preenchimento dentro da região.
    ///
    /// O preenchimento em si não tem volta: medido na HE65 V2 (3151:5030,
    /// gen2), o firmware zera o `0xFF` que sobra depois do terminador
    /// `0x00 0x00` do slot e não aceita guardar o `0xFF` de volta — reenviar o
    /// backup e reler devolveu `0x00` em 1392 bytes (o primeiro em 1336, slot 5
    /// byte 56), com o conteúdo batendo exatamente. A escrita continua mandando
    /// o que o arquivo tem (nada é inventado aqui); quem separa conteúdo de
    /// preenchimento é a conferência
    /// ([`epomaker_ops::region::compare_region_readback`]).
    fn write_macros(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "macros";
        let expected = MACRO_SLOTS as usize * MACRO_BYTES;
        if bytes.len() != expected {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.bytes_expected_received",
                    a0 = expected,
                    a1 = bytes.len()
                )
                .to_string(),
            });
        }
        let opcode = self.family.macro_set();
        for slot in 0..MACRO_SLOTS {
            let slot_bytes = &bytes[slot as usize * MACRO_BYTES..(slot as usize + 1) * MACRO_BYTES];
            for page in 0..MACRO_WRITE_PAGES {
                let start = page * BULK_PAYLOAD;
                let last = page + 1 == MACRO_WRITE_PAGES;
                let len = if last {
                    MACRO_LAST_PAGE_BYTES
                } else {
                    BULK_PAYLOAD
                };
                debug_assert!(
                    if last {
                        start + len == MACRO_BYTES
                    } else {
                        len == BULK_PAYLOAD && start + len <= MACRO_BYTES
                    },
                    "as {MACRO_WRITE_PAGES} páginas cobrem o slot exatamente, sem sobra"
                );
                let fields = [opcode, slot, page as u8, len as u8, u8::from(last), 0, 0];
                let mut report = frame::frame_with(opcode, &fields[1..]);
                frame::place_payload(&mut report, BULK_OFFSET, &slot_bytes[start..start + len])
                    .map_err(|error| OpError::WriteFailed {
                        region: region.to_string(),
                        reason: error.to_string(),
                    })?;
                let report = frame::seal(report, ChecksumSlot::Byte7);
                self.pace_before_transfer();
                self.put(report, region)?;
            }
        }
        self.pace_after_batch();
        Ok(())
    }

    fn write_per_key(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "per_key_lighting";
        if bytes.len() != LAYER_BYTES {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.bytes_expected_received",
                    a0 = LAYER_BYTES,
                    a1 = bytes.len()
                )
                .to_string(),
            });
        }
        let header = LayerHeader::for_family(self.family);
        let frames = encode_layer_write(self.family, header, 0, bytes).map_err(|error| {
            OpError::WriteFailed {
                region: region.to_string(),
                reason: error.to_string(),
            }
        })?;
        for report in frames {
            self.pace_before_transfer();
            self.put(report, region)?;
        }
        self.pace_after_batch();
        Ok(())
    }

    fn write_settings(&mut self, bytes: &[u8]) -> Result<(), OpError> {
        let region = "settings";
        if bytes.len() != SETTINGS_BYTES {
            return Err(OpError::WriteFailed {
                region: region.to_string(),
                reason: rust_i18n::t!(
                    "cli.royuan_region.bytes_expected_received",
                    a0 = SETTINGS_BYTES,
                    a1 = bytes.len()
                )
                .to_string(),
            });
        }
        // O bloco de opções vai em dois frames: os seis bytes que cabem antes do
        // checksum em `SET_KBOPTION`, e o debounce no seu próprio `SET`,
        // no byte que a família documenta (2 no yc500, 1 no gen2).
        let options = frame::frame_with(self.family.options_set(), &bytes[..6]);
        self.pace_before_transfer();
        self.put(frame::seal(options, ChecksumSlot::Byte7), region)?;

        let mut debounce = [0u8; REPORT_LEN];
        debounce[0] = self.family.debounce_set();
        debounce[debounce_value_index(self.family)] = bytes[6];
        self.pace_before_transfer();
        self.put(frame::seal(debounce, ChecksumSlot::Byte7), region)?;
        self.pace_after_batch();
        Ok(())
    }
}

/// Frame de uma página de keymap, com o commit explícito.
///
/// O gen2 aceita `last` em qualquer página; o yc500 só na 9 (o próprio codec
/// recusa o contrário), e é por isso que o commit sai do construtor da família
/// e não de `last`.
fn page_frame(
    family: Family,
    layer: LayerKind,
    profile: u8,
    page: u8,
    last: bool,
    payload: &[u8],
) -> Result<[u8; REPORT_LEN], OpError> {
    let page_report = match family {
        Family::Yc500 => KeymapPage::yc500(layer, profile, page, payload),
        Family::Gen2 => {
            let mut report = KeymapPage::gen2(profile, page, Os::Win, last, payload);
            report.layer = layer;
            report
        }
    };
    page_report.encode().map_err(|error| OpError::WriteFailed {
        region: "keymap_layers".to_string(),
        reason: error.to_string(),
    })
}

/// Byte onde o valor de debounce mora no frame, por família.
fn debounce_value_index(family: Family) -> usize {
    match family {
        Family::Yc500 => 2,
        Family::Gen2 => 1,
    }
}

/// Um slot que difere entre o estado conhecido e o alvo da escrita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SlotChange {
    profile: u8,
    layer: LayerKind,
    slot: u8,
    /// Os quatro bytes que vão para o offset 8 do frame.
    value: [u8; SLOT_BYTES],
}

impl<IO: FrameIo> RegionBackend for RoyuanRegion<IO> {
    fn family(&self) -> BoardFamily {
        self.family_scope()
    }

    fn read_region(&mut self, kind: RegionKind) -> Result<Vec<u8>, OpError> {
        match kind {
            RegionKind::Identity => self.read_identity(),
            RegionKind::KeymapLayers => self.read_keymap(),
            RegionKind::Lighting => self.read_lighting(),
            RegionKind::Macros => self.read_macros(),
            RegionKind::PerKeyLighting => self.read_per_key(),
            RegionKind::Settings => self.read_settings(),
            RegionKind::Magnetic => self.read_magnetic(),
        }
    }

    fn write_region(&mut self, kind: RegionKind, bytes: &[u8]) -> Result<(), OpError> {
        match kind {
            // Identidade é somente leitura: o provedor não declara opcode de
            // escrita, então a invariante não a reescreve.
            RegionKind::Identity => Ok(()),
            RegionKind::KeymapLayers => self.write_keymap(bytes),
            RegionKind::Lighting => self.write_lighting(bytes),
            RegionKind::Macros => self.write_macros(bytes),
            RegionKind::PerKeyLighting => self.write_per_key(bytes),
            RegionKind::Settings => self.write_settings(bytes),
            RegionKind::Magnetic => self.write_magnetic(bytes),
        }
    }

    /// A placa gen2 expõe o bloco magnético; o yc500 não tem a leitura medida.
    fn supports_region(&self, kind: RegionKind) -> bool {
        if kind == RegionKind::Magnetic {
            return self.family == Family::Gen2;
        }
        true
    }

    /// Nenhuma região ROYUAN é lida logo antes da escrita.
    ///
    /// Ler o keymap (4 perfis × 8 páginas) ou os 50 slots de macro (200 GETs)
    /// imediatamente antes do primeiro `SET` é a rajada que deixou a HE65 V2
    /// surda. A imagem de desfazer é o próprio alvo: o restore é idempotente e
    /// converge para ele, e a conferência pós-escrita aborta nomeando a região
    /// se algo divergir.
    fn undo_image(&mut self, _kind: RegionKind, target: &[u8]) -> Result<Vec<u8>, OpError> {
        Ok(target.to_vec())
    }

    /// Restore completo reescreve o keymap inteiro, sem pular pelo cache.
    fn begin_replay(&mut self, kind: RegionKind) {
        if kind == RegionKind::KeymapLayers {
            self.known = None;
        }
    }

    fn writes(&self) -> usize {
        self.writes
    }
}

/// Cabeçalho de leitura de uma página em bloco.
///
/// `len` só existe no yc500; no gen2 o byte 4 é o seletor `son`, não o tamanho.
/// Medido na HE65 V2: mandar `len` ali faz a placa parar de responder até replug,
/// enquanto `8a perfil ff pagina son 00 00` devolve a página inteira.
fn page_header(family: Family, profile: u8, page: u8, len: usize) -> [u8; 6] {
    match family {
        Family::Yc500 => [profile, 0xF8, 1, page, 0, 0],
        Family::Gen2 => {
            let _ = len;
            [profile, 0xFF, page, 0, 0, 0]
        }
    }
}

/// Offset de um slot no blob de keymap (perfil → camada → slot).
///
/// Recusa o que a família não endereça: perfil acima do que a placa tem (4 no
/// gen2), slot acima dos 128 da camada e a camada Fn do gen2, que não tem
/// leitura medida e por isso não faz parte do blob.
pub fn royuan_slot_offset(
    family: Family,
    profile: u8,
    layer: LayerKind,
    slot: u16,
) -> Result<usize, OpError> {
    let profiles = royuan_profiles(family);
    if profile as usize >= profiles {
        return Err(OpError::Unaddressable {
            region: rust_i18n::t!("cli.profile.profile", a0 = profile).to_string(),
            reason: rust_i18n::t!(
                "cli.royuan_region.addresses_profiles",
                a0 = family.name(),
                a1 = profiles
            )
            .to_string(),
        });
    }
    if slot as usize >= royuan_codec::keymap::SLOTS_PER_LAYER {
        return Err(OpError::Unaddressable {
            region: rust_i18n::t!("cli.royuan_region.slot", a0 = slot).to_string(),
            reason: rust_i18n::t!(
                "cli.royuan_region.the_layer_has_slots",
                a0 = royuan_codec::keymap::SLOTS_PER_LAYER
            )
            .to_string(),
        });
    }
    let layers = royuan_layers(family);
    let layer_tag = match layer {
        LayerKind::Base => 0usize,
        LayerKind::Fn if layers > 1 => 1usize,
        LayerKind::Fn => {
            return Err(OpError::Unaddressable {
                region: rust_i18n::t!("cli.royuan_region.slot_of_the_fn_layer", a0 = slot)
                    .to_string(),
                reason: rust_i18n::t!("cli.royuan_region.get_fn_0x90_echoes_on_the")
                    .into_owned()
                    .to_string(),
            })
        }
    };
    let per_layer = royuan_layer_bytes(family);
    // As páginas são contíguas: o slot `s` começa no byte `4s` da camada. No
    // yc500 a camada tem 504 bytes (9 × 56), então os slots 126 e 127 não
    // cabem — mesma razão pela qual o protocolo não os transmite.
    let offset = (profile as usize * layers + layer_tag) * per_layer
        + slot as usize * royuan_codec::keymap::SLOT_LEN;
    if slot as usize * royuan_codec::keymap::SLOT_LEN + royuan_codec::keymap::SLOT_LEN > per_layer {
        return Err(OpError::Unaddressable {
            region: rust_i18n::t!("cli.royuan_region.slot", a0 = slot).to_string(),
            reason: rust_i18n::t!(
                "cli.royuan_region.the_layer_has_bytes_this_slot",
                a0 = family.name(),
                a1 = per_layer
            )
            .to_string(),
        });
    }
    Ok(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_len_follows_the_real_geometry() {
        // yc500 continua com 8 perfis × 2 camadas × 504.
        assert_eq!(royuan_keymap_len(Family::Yc500), 8064);
        assert_eq!(
            royuan_keymap_len(Family::Yc500),
            epomaker_ops::region::ROYUAN_KEYMAP_YC500
        );
        // gen2: 4 perfis, camada base, 512 bytes — não 8 × 2 × 512.
        assert_eq!(royuan_keymap_len(Family::Gen2), 2048);
        assert_eq!(
            royuan_keymap_len(Family::Gen2),
            epomaker_ops::region::ROYUAN_KEYMAP_GEN2
        );
        assert_eq!(royuan_profiles(Family::Gen2), 4);
        assert_eq!(royuan_layers(Family::Gen2), 1);
        assert_eq!(royuan_layer_bytes(Family::Gen2), 512);
    }

    #[test]
    fn slot_offset_addresses_profile_layer_and_slot() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
                                                     // Cada slot tem quatro bytes; o primeiro slot da camada Fn do perfil 1
                                                     // começa depois de um keymap inteiro de perfil mais a camada base.
        let per_layer = royuan_layer_bytes(Family::Yc500);
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 0).unwrap(),
            0
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 1).unwrap(),
            4
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 1, LayerKind::Base, 0).unwrap(),
            per_layer * 2
        );
        assert_eq!(
            royuan_slot_offset(Family::Yc500, 0, LayerKind::Fn, 0).unwrap(),
            per_layer
        );
        assert!(royuan_slot_offset(Family::Yc500, 0, LayerKind::Base, 200).is_err());

        // gen2: o perfil 4 não existe e a Fn não é capturada.
        assert_eq!(
            royuan_slot_offset(Family::Gen2, 3, LayerKind::Base, 0).unwrap(),
            3 * 512
        );
        let above = royuan_slot_offset(Family::Gen2, 4, LayerKind::Base, 0).unwrap_err();
        assert!(format!("{above}").contains("4 perfis"), "{above}");
        let fn_layer = royuan_slot_offset(Family::Gen2, 0, LayerKind::Fn, 0).unwrap_err();
        assert!(format!("{fn_layer}").contains("Fn"), "{fn_layer}");
    }

    #[test]
    fn the_page_header_matches_each_family_layout() {
        assert_eq!(page_header(Family::Yc500, 2, 3, 56), [2, 0xF8, 1, 3, 0, 0]);
        assert_eq!(page_header(Family::Gen2, 2, 7, 64), [2, 0xFF, 7, 0, 0, 0]);
    }

    // ------------------------------------------------- escrita por slot (gen2)

    use std::cell::RefCell;
    use std::rc::Rc;

    /// Firmware falso do keymap: responde as páginas lidas e anota todo frame
    /// enviado. `send_frame` nunca responde — uma escrita que esperasse réplica
    /// falharia aqui, como na placa.
    struct KeymapBoard {
        keymap: Vec<u8>,
        family: Family,
        sent: Vec<[u8; REPORT_LEN]>,
        /// Opcode de cada frame que passou pelo fio, na ordem.
        trace: Vec<u8>,
        fail_reads: bool,
    }

    impl KeymapBoard {
        fn new(family: Family, keymap: Vec<u8>) -> Self {
            Self {
                family,
                keymap,
                sent: Vec::new(),
                trace: Vec::new(),
                fail_reads: false,
            }
        }

        fn reads(&self) -> usize {
            self.trace
                .iter()
                .filter(|op| **op == self.family.keymap_get() || **op == self.family.fn_get())
                .count()
        }

        fn handle(&mut self, frame: &[u8; REPORT_LEN]) -> Option<[u8; REPORT_LEN]> {
            if self.fail_reads {
                return None;
            }
            let op = frame[0];
            if op != self.family.keymap_get() && op != self.family.fn_get() {
                return None;
            }
            let layer_tag = if op == self.family.keymap_get() { 0 } else { 1 };
            let (profile, page) = match self.family {
                Family::Gen2 => (frame[1] as usize, frame[3] as usize),
                Family::Yc500 => (frame[1] as usize, frame[4] as usize),
            };
            let per_layer = royuan_layer_bytes(self.family);
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = op;
            match self.family {
                // O gen2 devolve o report inteiro: 8 páginas de 64 por camada.
                Family::Gen2 => {
                    let start = profile * per_layer + page * REPORT_LEN;
                    reply.copy_from_slice(&self.keymap[start..start + REPORT_LEN]);
                }
                Family::Yc500 => {
                    let len = page_len(self.family, page as u8);
                    let start = (profile * 2 + layer_tag) * per_layer + page * BULK_PAYLOAD;
                    reply[BULK_OFFSET..BULK_OFFSET + len]
                        .copy_from_slice(&self.keymap[start..start + len]);
                }
            }
            Some(reply)
        }
    }

    impl FrameIo for KeymapBoard {
        fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            self.trace.push(frame[0]);
            Ok(())
        }

        fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
            Err("o dublê responde no exchange".to_string())
        }

        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.trace.push(frame[0]);
            self.handle(frame)
                .ok_or_else(|| "leitura sem resposta".to_string())
        }
    }

    fn put_slot(
        bytes: &mut [u8],
        family: Family,
        profile: u8,
        layer: LayerKind,
        slot: u16,
        value: [u8; 4],
    ) {
        let at = royuan_slot_offset(family, profile, layer, slot).unwrap();
        bytes[at..at + 4].copy_from_slice(&value);
    }

    fn empty_keymap(family: Family) -> Vec<u8> {
        vec![0u8; royuan_keymap_len(family)]
    }

    fn write(region: &mut RoyuanRegion<KeymapBoard>, target: &[u8]) {
        region
            .write_region(RegionKind::KeymapLayers, target)
            .unwrap();
    }

    fn hid(usage: u8) -> [u8; 4] {
        [0x00, 0x00, usage, 0x00]
    }

    /// Semeia o estado conhecido do backend lendo a placa uma vez (é o que o
    /// backup faz antes de qualquer escrita).
    fn prime(region: &mut RoyuanRegion<KeymapBoard>) {
        let image = region
            .read_region(RegionKind::KeymapLayers)
            .expect("leitura inicial");
        assert_eq!(image.len(), royuan_keymap_len(Family::Gen2));
    }

    #[test]
    fn the_gen2_read_batch_is_eight_pages_of_64_bytes_per_profile() {
        let family = Family::Gen2;
        let board = KeymapBoard::new(
            family,
            (0..royuan_keymap_len(family))
                .map(|index| (index as u8).wrapping_mul(7))
                .collect(),
        );
        let expected = board.keymap.clone();
        let mut region = RoyuanRegion::new(board, family).with_sleeper(|_| {});
        let image = region.read_region(RegionKind::KeymapLayers).unwrap();

        assert_eq!(image, expected, "a leitura remonta o blob da placa");
        // 4 perfis × 1 camada × 8 páginas.
        assert_eq!(region.reads(), 32);
        assert_eq!(region.io().reads(), 32);
    }

    #[test]
    fn keymap_reads_are_spaced_by_the_measured_gap() {
        let family = Family::Gen2;
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, empty_keymap(family)), family)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));

        let _ = region.read_region(RegionKind::KeymapLayers).unwrap();
        let gaps = log.borrow();
        assert_eq!(
            gaps.len(),
            31,
            "uma pausa entre páginas, não antes da primeira"
        );
        assert!(gaps.iter().all(|ms| *ms >= 30), "{gaps:?}");
    }

    #[test]
    fn a_one_slot_diff_sends_exactly_one_frame() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let reads_before = region.io().reads();
        let sent_before = region.io().sent.len();
        write(&mut region, &target);

        let sent = &region.io().sent[sent_before..];
        assert_eq!(sent.len(), 1, "só o slot que mudou vai pro fio");
        let mut expected = [0u8; REPORT_LEN];
        expected[..12].copy_from_slice(&[
            0x0a, 0x00, 0x0c, 0x00, 0x00, 0x01, 0x00, 0xe8, 0x00, 0x00, 0x0a, 0x00,
        ]);
        assert_eq!(
            sent[0], expected,
            "frame do setKeyConfigSimple, byte a byte"
        );
        assert_eq!(
            region.io().reads(),
            reads_before,
            "nenhuma leitura entre o estado conhecido e o frame"
        );
    }

    #[test]
    fn a_two_slot_diff_commits_only_on_the_last_frame() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));
        put_slot(&mut target, family, 0, LayerKind::Base, 40, hid(0x35));

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let before = region.io().sent.len();
        write(&mut region, &target);

        let sent = &region.io().sent[before..];
        assert_eq!(sent.len(), 2);
        assert_eq!((sent[0][0], sent[0][1], sent[0][2]), (0x0a, 0, 12));
        assert_eq!((sent[1][0], sent[1][1], sent[1][2]), (0x0a, 0, 40));
        assert_eq!(&sent[0][8..12], &hid(0x0A));
        assert_eq!(&sent[1][8..12], &hid(0x35));
        assert_eq!(
            (sent[0][5], sent[1][5]),
            (0, 1),
            "commit só no último frame do lote"
        );
        for frame in sent {
            frame::verify(frame, ChecksumSlot::Byte7).unwrap();
        }
    }

    #[test]
    fn an_edited_key_is_written_as_one_uncommitted_batch_of_one() {
        // O caso medido na placa hoje: slot 12 do perfil 0, um frame, commit 1.
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        put_slot(
            &mut target,
            family,
            0,
            LayerKind::Base,
            12,
            [0x00, 0x00, 0x0a, 0x00],
        );

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let before = region.io().sent.len();
        write(&mut region, &target);

        let sent = &region.io().sent[before..];
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][0], 0x0a);
        assert_eq!(sent[0][5], 1);
        assert_eq!(&sent[0][8..12], &[0x00, 0x00, 0x0a, 0x00]);
    }

    #[test]
    fn the_gen2_page_batch_for_one_profile_is_ten_frames_with_commit_on_the_last() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        // 40 slots > 32: o diff deixa de valer a pena e a camada vai por página.
        for slot in 0..40u16 {
            put_slot(
                &mut target,
                family,
                0,
                LayerKind::Base,
                slot,
                hid(slot as u8),
            );
        }

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let before = region.io().sent.len();
        write(&mut region, &target);

        let sent = &region.io().sent[before..];
        assert_eq!(sent.len(), 10, "um perfil, camada base, 10 páginas");
        assert!(
            sent.iter().all(|frame| frame[2] == 0xFF),
            "o caminho de página usa o sentinela 0xFF"
        );
        assert!(
            sent.iter().all(|frame| frame[1] == 0),
            "só o perfil 0, o único que mudou"
        );
        assert_eq!(
            &sent[0][3..7],
            &[0, 56, 0, 0],
            "página 0, 56 bytes, sem commit"
        );
        let commits: Vec<u8> = sent.iter().map(|frame| frame[5]).collect();
        assert_eq!(
            commits,
            vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            "commit só na última página do lote"
        );
        assert_eq!((sent[9][3], sent[9][4]), (9, 8), "página 9 leva 8 bytes");
        for frame in sent {
            frame::verify(frame, ChecksumSlot::Byte7).unwrap();
        }
    }

    #[test]
    fn the_gen2_page_path_never_addresses_a_profile_above_three() {
        let family = Family::Gen2;
        let mut target = empty_keymap(family);
        for profile in 0..4u8 {
            for slot in 0..40u16 {
                put_slot(&mut target, family, profile, LayerKind::Base, slot, hid(1));
            }
        }
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, empty_keymap(family)), family)
            .with_sleeper(|_| {});
        write(&mut region, &target);

        let sent = &region.io().sent;
        assert_eq!(
            sent.len(),
            4 * 10,
            "4 perfis × 10 páginas, nunca 8 × 2 × 10"
        );
        assert!(
            sent.iter().all(|frame| frame[1] < 4),
            "nenhum frame endereça perfil 4..7"
        );
        let commits: Vec<u8> = sent.iter().map(|frame| frame[5]).collect();
        assert_eq!(commits.iter().filter(|flag| **flag == 1).count(), 4);
        assert_eq!(commits[9], 1);
        assert_eq!(commits[19], 1);
        assert_eq!(commits[29], 1);
        assert_eq!(commits[39], 1);
    }

    #[test]
    fn no_read_happens_before_a_gen2_write() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let trace_start = region.io().trace.len();
        write(&mut region, &target);

        let trace = &region.io().trace[trace_start..];
        assert!(
            trace.iter().all(|op| *op != family.keymap_get()),
            "nenhuma leitura de keymap entre o estado conhecido e a escrita"
        );
        assert_eq!(trace.iter().filter(|op| **op == 0x0a).count(), 1);
    }

    #[test]
    fn a_write_never_needs_a_read_even_when_the_board_refuses_reads() {
        let family = Family::Gen2;
        let mut target = empty_keymap(family);
        put_slot(&mut target, family, 2, LayerKind::Base, 7, hid(0x04));

        let mut board = KeymapBoard::new(family, empty_keymap(family));
        board.fail_reads = true;
        let mut region = RoyuanRegion::new(board, family).with_sleeper(|_| {});
        // Sem estado conhecido: vai por página, sem ler nada.
        write(&mut region, &target);

        assert_eq!(region.reads(), 0, "a escrita não leu nada");
        // Só o perfil 2 mudou; sem baseline conhecido a escrita cobre os 4.
        assert_eq!(region.io().sent.len(), 4 * 10);
        assert_eq!(region.io().sent[19][1], 1, "perfil 1 tem seu próprio lote");
    }

    #[test]
    fn the_fn_layer_never_enters_the_gen2_diff() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        // Alvo com a camada base inteira igual e um único slot alterado. Na
        // geometria antiga a Fn zerada fazia todos os slots Fn "mudarem" e o
        // diff estourava o teto.
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 3, hid(0x05));

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let before = region.io().sent.len();
        write(&mut region, &target);

        let sent = &region.io().sent[before..];
        assert_eq!(
            sent.len(),
            1,
            "um único frame de slot, não o caminho de página"
        );
        assert_eq!((sent[0][0], sent[0][1], sent[0][2]), (0x0a, 0, 3));
        // E a região não declara Fn: nenhum frame 0x10 sai para o gen2.
        assert!(region.io().sent.iter().all(|frame| frame[0] != 0x10));

        let spec = epomaker_ops::specs_for(BoardFamily::RoyuanGen2)
            .into_iter()
            .find(|spec| spec.kind == RegionKind::KeymapLayers)
            .unwrap();
        assert!(
            spec.opcodes
                .iter()
                .all(|op| op.code != 0x90 && op.code != 0x10),
            "o gen2 não declara GET_FN/SET_FN"
        );
        assert_eq!(spec.len, 2048, "o blob não reserva bytes para a camada Fn");
    }

    #[test]
    fn the_vendor_pacing_wraps_the_slot_path() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        put_slot(&mut target, family, 0, LayerKind::Base, 12, hid(0x0A));

        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, current), family)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64))
            .with_read_spacing(Duration::from_millis(30));
        // A leitura de preparação registra os 30 ms; a escrita, o par 10/100.
        let _ = region.read_region(RegionKind::KeymapLayers).unwrap();
        log.borrow_mut().clear();
        write(&mut region, &target);

        assert_eq!(*log.borrow(), vec![10, 100], "10 ms antes, 100 ms depois");
    }

    #[test]
    fn the_vendor_pacing_wraps_each_page_batch() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut target = current.clone();
        for slot in 0..40u16 {
            put_slot(
                &mut target,
                family,
                0,
                LayerKind::Base,
                slot,
                hid(slot as u8),
            );
        }

        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, current), family)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));
        let _ = region.read_region(RegionKind::KeymapLayers).unwrap();
        log.borrow_mut().clear();
        write(&mut region, &target);

        let delays = log.borrow();
        assert_eq!(
            delays.len(),
            11,
            "10 transferências + a pausa final do lote"
        );
        assert!(delays[..10].iter().all(|ms| *ms == 10));
        assert_eq!(*delays.last().unwrap(), 100, "uma pausa de 100 ms por lote");
        assert_eq!(delays.iter().filter(|ms| **ms == 100).count(), 1);
    }

    #[test]
    fn an_unchanged_region_writes_nothing() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, current.clone()), family)
            .with_sleeper(|_| {});
        prime(&mut region);
        write(&mut region, &current);
        let writes = region.writes();
        assert_eq!(writes, 0);
    }

    #[test]
    fn a_restore_does_not_read_the_keymap_before_writing() {
        // O fluxo do restore: undo_image do keymap devolve o alvo, sem GET.
        let family = Family::Gen2;
        let current: Vec<u8> = (0..royuan_keymap_len(family))
            .map(|index| (index as u8).wrapping_mul(3))
            .collect();
        let mut region = RoyuanRegion::new(KeymapBoard::new(family, current.clone()), family)
            .with_sleeper(|_| {});
        let target = current.clone();
        let undo = region
            .undo_image(RegionKind::KeymapLayers, &target)
            .unwrap();
        assert_eq!(undo, target);
        assert_eq!(region.reads(), 0, "nenhum GET para montar o desfazer");
    }

    #[test]
    fn a_full_replay_rewrites_every_profile_even_when_the_cache_says_equal() {
        let family = Family::Gen2;
        let current = empty_keymap(family);
        // Um slot alterado no alvo: com cache, seria um frame; num replay
        // completo (restore), o arquivo manda e todos os perfis são reescritos.
        let mut target = current.clone();
        put_slot(&mut target, family, 2, LayerKind::Base, 9, hid(0x2A));

        let mut region =
            RoyuanRegion::new(KeymapBoard::new(family, current), family).with_sleeper(|_| {});
        prime(&mut region);
        let before = region.io().sent.len();
        region.begin_replay(RegionKind::KeymapLayers);
        write(&mut region, &target);

        let sent = &region.io().sent[before..];
        assert_eq!(sent.len(), 4 * 10, "restore reproduz os quatro perfis");
        assert_eq!(sent[19][5], 1, "commit no fim de cada lote de perfil");
        assert_eq!(sent[39][5], 1);
        assert_eq!(sent.iter().filter(|frame| frame[5] == 1).count(), 4);
    }

    // ------------------------------------------------------- leitura de macro

    /// Firmware falso de macros: guarda os 12 800 bytes e devolve cada página.
    /// `echo_left` simula a placa medida: as primeiras N leituras devolvem o
    /// próprio pedido, como o hidraw faz quando o endpoint não atualizou.
    struct MacroBoard {
        blob: Vec<u8>,
        sent: Vec<[u8; REPORT_LEN]>,
        echo_left: usize,
    }

    impl MacroBoard {
        fn new(blob: Vec<u8>) -> Self {
            Self {
                blob,
                sent: Vec::new(),
                echo_left: 0,
            }
        }
    }

    impl FrameIo for MacroBoard {
        fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            Ok(())
        }

        fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
            Err("o dublê responde no exchange".to_string())
        }

        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.sent.push(*frame);
            if self.echo_left > 0 {
                self.echo_left -= 1;
                return Ok(*frame);
            }
            if frame[0] != 0x8B {
                return Err(format!("opcode {:#04x} sem resposta", frame[0]));
            }
            let slot = frame[1] as usize;
            let page = frame[2] as usize;
            let start = slot * MACRO_BYTES + page * REPORT_LEN;
            let mut reply = [0u8; REPORT_LEN];
            reply.copy_from_slice(&self.blob[start..start + REPORT_LEN]);
            Ok(reply)
        }
    }

    fn macro_blob() -> Vec<u8> {
        (0..MACRO_SLOTS as usize * MACRO_BYTES)
            .map(|index| (index as u8).wrapping_mul(11))
            .collect()
    }

    #[test]
    fn the_macro_read_frame_is_the_one_the_board_answers() {
        // O frame do `backup`/conferência é `8b slot page 00 00 00 00 ck`. Para
        // slot 0, página 0 ele é byte a byte o pedido sem payload — o mesmo de
        // `epomaker raw 0x3151 0x5030 0x8b`, que esta placa responde.
        assert_eq!(
            packet(0x8B, &[0, 0]),
            packet(0x8B, &[]),
            "slot 0/página 0 não acrescenta payload nenhum ao pedido"
        );
        assert_eq!(
            &packet(0x8B, &[0, 0])[..8],
            &[0x8b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x74],
            "o frame medido, byte a byte"
        );

        let blob = macro_blob();
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(MacroBoard::new(blob.clone()), Family::Gen2)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));
        let read = region.read_region(RegionKind::Macros).unwrap();

        assert_eq!(read, blob, "o blob remontado é o da placa");
        assert_eq!(region.reads(), 200, "50 slots × 4 páginas de 64");
        // O primeiro frame no fio é o do `raw`; o de slot 1/página 2 só troca os
        // bytes de slot, página e o checksum.
        assert_eq!(&region.io().sent[0][..8], &[0x8b, 0, 0, 0, 0, 0, 0, 0x74]);
        assert_eq!(&region.io().sent[6][..8], &[0x8b, 1, 2, 0, 0, 0, 0, 0x71]);
        // E a rajada é espaçada como a do keymap: 199 pausas, nunca antes da
        // primeira página.
        let gaps = log.borrow();
        assert_eq!(gaps.len(), 199, "uma pausa entre páginas");
        assert!(gaps.iter().all(|ms| *ms >= 30), "{gaps:?}");
    }

    #[test]
    fn a_macro_page_that_echoes_is_retried_before_it_counts_as_a_failure() {
        // A placa medida: a primeira leitura depois da rajada de escrita volta
        // eco e volta a responder no instante seguinte.
        let blob = macro_blob();
        let mut board = MacroBoard::new(blob.clone());
        board.echo_left = 2;
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut region = RoyuanRegion::new(board, Family::Gen2)
            .with_sleeper(move |delay| sink.borrow_mut().push(delay.as_millis() as u64));

        let read = region.read_region(RegionKind::Macros).unwrap();
        assert_eq!(read, blob);
        assert_eq!(
            region.reads(),
            202,
            "duas tentativas a mais, e o blob inteiro"
        );
        let waits = log.borrow();
        assert_eq!(
            &waits[..2],
            &[MACRO_ECHO_RETRY_MS, MACRO_ECHO_RETRY_MS * 2],
            "espera crescente antes de repetir"
        );
    }

    #[test]
    fn a_macro_read_that_only_echoes_is_a_read_failure_with_the_measured_reason() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = MacroBoard::new(macro_blob());
        board.echo_left = usize::MAX;
        let mut region = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        let error = region.read_region(RegionKind::Macros).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("0x8b slot 0 página 0"), "{text}");
        assert!(text.contains("voltou como eco do pedido"), "{text}");
        assert!(text.contains("3 novas tentativas"), "{text}");
        assert_eq!(
            region.reads(),
            1 + MACRO_ECHO_RETRIES as usize,
            "desiste na primeira página: não percorre os 200 frames"
        );
    }

    // ---------------------------------------- GETs de configuração (três vias)

    /// Firmware falso dos quatro GETs de configuração.
    ///
    /// Como a placa medida, ele copia o pedido e sobrescreve só os bytes de
    /// payload — o checksum do pedido fica igual. `echoing` lista os opcodes
    /// que devolvem o pedido inteiro (não implementados).
    struct SettingsBoard {
        family: Family,
        options: [u8; 6],
        debounce: u8,
        profile: u8,
        sleep: [u8; 6],
        echoing: Vec<u8>,
        sent: Vec<[u8; REPORT_LEN]>,
    }

    impl SettingsBoard {
        fn new(family: Family) -> Self {
            Self {
                family,
                options: [0u8; 6],
                debounce: 0,
                profile: 0,
                sleep: [0u8; 6],
                echoing: Vec::new(),
                sent: Vec::new(),
            }
        }

        fn reply(&self, request: &[u8; REPORT_LEN]) -> [u8; REPORT_LEN] {
            let op = request[0];
            if self.echoing.contains(&op) {
                return *request;
            }
            let mut reply = *request;
            match op {
                op if op == self.family.options_get() => reply[1..7].copy_from_slice(&self.options),
                op if op == self.family.debounce_get() => {
                    reply[debounce_value_index(self.family)] = self.debounce
                }
                op if op == self.family.profile_get() => reply[1] = self.profile,
                op if op == self.family.sleep_get() => reply[1..7].copy_from_slice(&self.sleep),
                _ => return *request,
            }
            reply
        }

        fn frames_for(&self, opcode: u8) -> usize {
            self.sent.iter().filter(|frame| frame[0] == opcode).count()
        }
    }

    impl FrameIo for SettingsBoard {
        fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            Ok(())
        }

        fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
            Err("o dublê responde no exchange".to_string())
        }

        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            let reply = self.reply(frame);
            self.sent.push(*frame);
            Ok(reply)
        }
    }

    #[test]
    fn a_zero_value_register_is_an_empty_answer_not_an_echo() {
        let mut region =
            RoyuanRegion::new(SettingsBoard::new(Family::Gen2), Family::Gen2).with_sleeper(|_| {});
        let values = region.read_settings_registers().unwrap();

        assert_eq!(values.profile, 0);
        assert_eq!(values.options, [0u8; 6]);
        assert_eq!(values.debounce, 0);
        assert_eq!(values.sleep, [0u8; 6]);
        for (name, class) in values.verdicts {
            assert_eq!(class, ReplyClass::EmptyAnswer, "{name}");
            assert!(class.is_answer(), "{name}: valor 0 é resposta");
        }
        // O blob da região continua com a reserva zerada.
        let blob = region.read_region(RegionKind::Settings).unwrap();
        assert_eq!(blob, vec![0u8; SETTINGS_BYTES]);
    }

    #[test]
    fn the_four_registers_answer_with_their_own_values() {
        let mut board = SettingsBoard::new(Family::Gen2);
        board.profile = 2;
        board.debounce = 4;
        board.options = [1, 2, 3, 4, 5, 6];
        board.sleep = [0x0C, 0x1E, 0x78, 0x3C, 0, 0];
        let mut region = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        // Primeiro o blob da região, depois os registradores sozinhos — assim
        // a contagem de frames não soma as duas leituras.
        let blob = region.read_region(RegionKind::Settings).unwrap();
        assert_eq!(blob, vec![1, 2, 3, 4, 5, 6, 4, 0]);
        region.io_mut().sent.clear();

        let values = region.read_settings_registers().unwrap();
        assert_eq!(values.profile, 2);
        assert_eq!(values.options, [1, 2, 3, 4, 5, 6]);
        assert_eq!(values.debounce, 4);
        assert_eq!(values.sleep, [0x0C, 0x1E, 0x78, 0x3C, 0, 0]);
        for (name, class) in values.verdicts {
            assert_eq!(class, ReplyClass::Answer, "{name}");
        }
        // Uma sonda por registrador: nenhum retry quando a resposta difere.
        for opcode in [
            Family::Gen2.options_get(),
            Family::Gen2.debounce_get(),
            Family::Gen2.profile_get(),
            Family::Gen2.sleep_get(),
        ] {
            assert_eq!(region.io().frames_for(opcode), 1, "0x{opcode:02x}");
        }
    }

    #[test]
    fn a_register_that_echoes_is_eco_and_fails_the_region() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut board = SettingsBoard::new(Family::Gen2);
        board.echoing.push(Family::Gen2.profile_get());
        let mut region = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        let error = region.read_settings_registers().unwrap_err();
        let text = error.to_string();
        assert!(text.contains("0x84 voltou ECO"), "{text}");
        assert!(text.contains("duas sondas"), "{text}");
        assert_eq!(
            region.io().frames_for(Family::Gen2.profile_get()),
            2,
            "uma sonda por nonce, e desiste"
        );
        // As leituras anteriores (opções e debounce) responderam normalmente.
        assert_eq!(region.io().frames_for(Family::Gen2.options_get()), 1);
    }

    #[test]
    fn a_value_that_equals_the_nonce_is_rescued_by_the_second_probe() {
        // Perfil 1 com nonce 1: o frame de resposta é byte-idêntico ao pedido.
        // A segunda sonda (nonce 2) devolve o mesmo valor e o veredito vira
        // RESPOSTA — o opcode não é chamado de não suportado.
        let mut board = SettingsBoard::new(Family::Gen2);
        board.profile = SETTINGS_NONCE;
        let mut region = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        let values = region.read_settings_registers().unwrap();
        assert_eq!(values.profile, 1);
        assert_eq!(values.verdicts[2].0, "GET_PROFILE");
        assert_eq!(values.verdicts[2].1, ReplyClass::Answer);
        assert_eq!(region.io().frames_for(Family::Gen2.profile_get()), 2);
    }
    // ------------------------------------------------------- bloco magnético

    /// Firmware falso do bloco magnético: guarda as 38 páginas de 64 bytes
    /// (sub → página) e aplica as escritas de 56 bytes na mesma estrutura.
    struct MagneticBoard {
        /// Bloco cru, na ordem `MAGNETIC_SUBS` → página, 64 bytes cada.
        block: Vec<u8>,
        /// Eco em toda leitura `0xE5` (placa sem o bloco medida).
        echo_reads: bool,
        /// Todo frame que passou pelo fio.
        sent: Vec<[u8; REPORT_LEN]>,
    }

    impl MagneticBoard {
        fn new() -> Self {
            let block: Vec<u8> = (0..ROYUAN_MAGNETIC)
                .map(|index| (index as u8).wrapping_mul(53).wrapping_add(0x40))
                .collect();
            Self {
                block,
                echo_reads: false,
                sent: Vec::new(),
            }
        }

        /// Offset do começo de um sub-índice no bloco.
        fn sub_offset(sub: u8) -> usize {
            let mut offset = 0usize;
            for (candidate, pages) in MAGNETIC_SUBS {
                if candidate == sub {
                    return offset;
                }
                offset += pages as usize * MAGNETIC_PAGE_BYTES;
            }
            panic!("sub {sub} não está na tabela do protocolo");
        }

        fn pages_of(sub: u8) -> usize {
            MAGNETIC_SUBS
                .iter()
                .find(|(candidate, _)| *candidate == sub)
                .map(|(_, pages)| *pages as usize)
                .unwrap()
        }

        fn frames_for(&self, opcode: u8) -> usize {
            self.sent.iter().filter(|frame| frame[0] == opcode).count()
        }

        fn handle(&mut self, frame: &[u8; REPORT_LEN]) -> Option<[u8; REPORT_LEN]> {
            if frame[0] == Family::Gen2.identify() {
                let mut reply = [0u8; REPORT_LEN];
                reply[0] = frame[0];
                reply[1..3].copy_from_slice(&0x3151u16.to_le_bytes());
                reply[3..5].copy_from_slice(&0x5041u16.to_le_bytes());
                return Some(reply);
            }
            match frame[0] {
                MAGNETIC_OPCODE_GET => {
                    if self.echo_reads {
                        return Some(*frame);
                    }
                    let sub = frame[1];
                    let page = frame[3] as usize;
                    assert!(page < Self::pages_of(sub), "página fora do sub");
                    let start = Self::sub_offset(sub) + page * MAGNETIC_PAGE_BYTES;
                    let mut reply = [0u8; REPORT_LEN];
                    reply.copy_from_slice(&self.block[start..start + MAGNETIC_PAGE_BYTES]);
                    Some(reply)
                }
                MAGNETIC_OPCODE_SET => {
                    let sub = frame[1];
                    let page = frame[3] as usize;
                    let last = frame[4];
                    let start = Self::sub_offset(sub) + page * BULK_PAYLOAD;
                    let end = (Self::sub_offset(sub) + Self::pages_of(sub) * MAGNETIC_PAGE_BYTES)
                        .min(start + BULK_PAYLOAD);
                    assert!(start < end, "a escrita não pode sair do bloco do sub {sub}");
                    let len = end - start;
                    self.block[start..start + len]
                        .copy_from_slice(&frame[BULK_OFFSET..BULK_OFFSET + len]);
                    // O flag de último é do fornecedor: só a última fatia do
                    // sub o levanta.
                    let total = (Self::pages_of(sub) * MAGNETIC_PAGE_BYTES).div_ceil(BULK_PAYLOAD);
                    assert_eq!(
                        last,
                        u8::from(page + 1 == total),
                        "sub {sub} página {page}: flag de último errado"
                    );
                    None
                }
                _ => None,
            }
        }
    }

    impl FrameIo for MagneticBoard {
        fn send_frame(&mut self, frame: &[u8; REPORT_LEN]) -> Result<(), String> {
            self.sent.push(*frame);
            self.handle(frame);
            Ok(())
        }

        fn recv_frame(&mut self) -> Result<[u8; REPORT_LEN], String> {
            Err("o dublê responde no exchange".to_string())
        }

        fn exchange(
            &mut self,
            frame: &[u8; REPORT_LEN],
            _settle_ms: u64,
        ) -> Result<[u8; REPORT_LEN], String> {
            self.sent.push(*frame);
            self.handle(frame)
                .ok_or_else(|| "leitura magnética sem resposta".to_string())
        }
    }

    #[test]
    fn the_magnetic_block_is_read_page_by_page_as_it_came() {
        let board = MagneticBoard::new();
        let expected = board.block.clone();
        let mut backend = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        let bytes = backend
            .read_region(RegionKind::Magnetic)
            .expect("o 0xE5 responde");
        assert_eq!(bytes.len(), ROYUAN_MAGNETIC);
        assert_eq!(bytes.len(), 38 * 64, "38 páginas de 64 bytes");
        assert_eq!(bytes, expected, "os bytes vão como vieram, sem reordenar");
        assert_eq!(
            backend.io().frames_for(MAGNETIC_OPCODE_GET),
            38,
            "uma leitura por página da tabela"
        );
        // Nada de escrita durante a captura.
        assert_eq!(backend.io().frames_for(MAGNETIC_OPCODE_SET), 0);
    }

    #[test]
    fn a_magnetic_restore_rewrites_the_same_pages_byte_for_byte() {
        let prov = epomaker_ops::provider(BoardFamily::RoyuanGen2);
        let identity = epomaker_ops::RegionIdentity::new(0x3151, 0x5041, "magnética");
        let mut backend =
            RoyuanRegion::new(MagneticBoard::new(), Family::Gen2).with_sleeper(|_| {});
        // Captura tolerante: este dublê só responde identidade e o bloco
        // magnético; as outras regiões ficam registradas como não suportadas
        // sem derrubar a captura do bloco.
        let backup = epomaker_ops::RegionBackup::capture_tolerant(
            &mut backend,
            prov.as_ref(),
            identity,
            "antes",
        )
        .expect("captura com o bloco");
        let target = backup.region(RegionKind::Magnetic).unwrap().bytes.clone();
        assert_eq!(target.len(), ROYUAN_MAGNETIC);

        // Edição simulada: um byte em cada página.
        for page in 0..38 {
            backend.io_mut().block[page * MAGNETIC_PAGE_BYTES + 5] ^= 0x77;
        }
        assert_ne!(backend.io().block, target);

        let report =
            epomaker_ops::restore_region_backup_report(&mut backend, prov.as_ref(), &backup)
                .expect("o restore magnético completa");
        let line = report.line(RegionKind::Magnetic).expect("linha magnética");
        assert_eq!(line.outcome, epomaker_ops::RegionRestore::Restored);
        assert_eq!(line.bytes, ROYUAN_MAGNETIC);
        assert!(line.writes > 0);
        assert_eq!(backend.io().block, target, "páginas iguais, byte a byte");
        assert_eq!(
            backend.io().frames_for(MAGNETIC_OPCODE_SET),
            50,
            "soma de ceil(páginas*64/56) por sub: 3+5*5+10+3+3+3+3"
        );
        assert_eq!(report.unverifiable().len(), 0);
        assert_eq!(report.restored(), 1, "só a magnética tinha blob no backup");
    }

    #[test]
    fn a_board_that_echoes_the_magnetic_read_leaves_the_region_out() {
        let prov = epomaker_ops::provider(BoardFamily::RoyuanGen2);
        let identity = epomaker_ops::RegionIdentity::new(0x3151, 0x5041, "sem bloco");
        let mut board = MagneticBoard::new();
        board.echo_reads = true;
        let mut backend = RoyuanRegion::new(board, Family::Gen2).with_sleeper(|_| {});

        let backup = epomaker_ops::RegionBackup::capture_tolerant(
            &mut backend,
            prov.as_ref(),
            identity,
            "sem bloco",
        )
        .expect("eco na região medida não derruba a captura");
        assert!(
            backup.region(RegionKind::Magnetic).is_none(),
            "sem resposta não há bloco: nada de zeros"
        );
        assert_eq!(backup.regions.len(), 6);

        let report =
            epomaker_ops::restore_region_backup_report(&mut backend, prov.as_ref(), &backup)
                .expect("restore das outras regiões");
        assert!(
            report.line(RegionKind::Magnetic).is_none(),
            "região fora do manifesto não vira linha de restore"
        );
        // As cinco regiões que o dublê não responde foram registradas como não
        // suportadas e são puladas — a magnética nem entra na conta.
        assert_eq!(report.skipped(), 5);
        assert_eq!(backend.io().frames_for(MAGNETIC_OPCODE_SET), 0);
    }

    #[test]
    fn the_magnetic_write_carries_sub_page_and_last_at_the_vendor_offset() {
        crate::i18n::set(crate::i18n::Locale::PtBr); // pin: afirma texto pt-BR (spec 26-6)
        let mut backend =
            RoyuanRegion::new(MagneticBoard::new(), Family::Gen2).with_sleeper(|_| {});
        let target = backend.read_region(RegionKind::Magnetic).unwrap();
        backend
            .write_region(RegionKind::Magnetic, &target)
            .expect("o bloco do próprio backup é gravável");

        let frames: Vec<[u8; REPORT_LEN]> = backend
            .io()
            .sent
            .iter()
            .copied()
            .filter(|frame| frame[0] == MAGNETIC_OPCODE_SET)
            .collect();
        assert_eq!(frames.len(), 50);
        let first = frames[0];
        // Sub 7 (modo por tecla) tem 2 páginas de 64 = 3 fatias de 56: o flag
        // de último só vai na terceira.
        assert_eq!(&first[..6], &[MAGNETIC_OPCODE_SET, 7, 1, 0, 0, 0]);
        assert_eq!(&frames[2][..6], &[MAGNETIC_OPCODE_SET, 7, 1, 2, 1, 0]);
        assert_eq!(
            &first[BULK_OFFSET..BULK_OFFSET + BULK_PAYLOAD],
            &target[..BULK_PAYLOAD],
            "o payload começa no offset 8, como o fornecedor monta"
        );
        // Checksum do byte 7: 0xFF - soma(0..=6).
        let sum: u8 = first[..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(sum.wrapping_add(first[7]), 0xFF);

        // A escrita recusa blob que não é sequência de páginas do plano.
        let error = backend
            .write_region(RegionKind::Magnetic, &[0u8; 8])
            .expect_err("8 bytes não é bloco magnético");
        assert!(error.to_string().contains("não é uma sequência de páginas"));
    }

    #[test]
    fn the_yc500_does_not_claim_the_magnetic_block() {
        let board = MagneticBoard::new();
        let mut backend = RoyuanRegion::new(board, Family::Yc500).with_sleeper(|_| {});
        assert!(!backend.supports_region(RegionKind::Magnetic));
        assert!(backend.read_region(RegionKind::Magnetic).is_err());
        let error = backend
            .write_region(RegionKind::Magnetic, &[0u8; 64])
            .expect_err("yc500 não tem o bloco medido");
        assert!(error.to_string().contains("gen2"));
    }
}
