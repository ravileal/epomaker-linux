//! Recuo por arma do mouse CH585 (`SET_RECOIL_MACRO 0x09` / `GET_RECOIL_MACRO
//! 0x89`) — a tabela de 16 slots que o vendor chama de 压枪键 ("tecla de
//! recuo") e o leiaute de página de 56 bytes com triplas `delay,x,y`.
//!
//! ## O que o vendor chama de "arma"
//!
//! Não existe catálogo de armas no bundle. O que existe é **16 slots
//! numerados**, `maxGun = 16` (`re/analysis/js/index.beauty.js:101347`), e a UI
//! os rotula como 枪械1…枪械16 — o texto do remapeamento monta
//! `… + "_枪械" + (t.gunIndex + 1)` (`index.beauty.js:88997`). O slot é o
//! índice, não um nome de fuzil: qualquer tabela "AK47/M416" seria invenção.
//!
//! O mesmo controlador preenche os 16 slots com `dev.getGun(i)`
//! (`index.beauty.js:101356-101362`), e a escrita é
//! `dev.setGun(values, gunIndex)` (`index.beauty.js:101706`).
//!
//! ## Frame de escrita (uma página)
//!
//! `_setGun`, `960b540a.js@6645` (`Set_设置压枪宏 = 9`, `960b540a.js@700`):
//!
//! ```text
//! [0x09, arma, página, len, último, 0, 0, checksum, 56 B de triplas]
//! ```
//!
//! O byte 1 é o **índice da arma** (`i[1] = e`, o argumento `gunIndex`), não o
//! perfil. A página vai em `i[2]`, `len` em `i[3]`, o marcador de última página
//! em `i[4]`. O `_setGun` gemeo do Pan1080 tem o mesmo leiaute
//! (`fde61d29.js@10420`, `FEA_CMD_SET_CONTROLRECOIL = 96`, `fde61d29.js@2290`).
//!
//! ## O algoritmo de páginas do vendor (e as duas esquisitices)
//!
//! `setGun` copia os tiros num buffer de **256 bytes** (`new
//! Uint8Array(256)`, `960b540a.js@7223`), o que dá no máximo 85 triplas, e
//! `_setGun` grava só as páginas até a última não-vazia. O `len` do
//! cabeçalho é `ceil(último byte não-zero da última página / 3) * 3`: múltiplo
//! de 3 nas páginas pares, e **`+1` na última página de uma escrita com mais de
//! uma página** (`n[3]=s>1&&r<s-1?56:r===0?c:c+1`, `960b540a.js@6645`). O
//! `+1` é do fornecedor; [`write`] reproduz byte a byte em vez de "corrigir".
//!
//! Duas consequências que quem for usar isto precisa saber:
//!
//! 1. **Escrita cabe 85 triplas, leitura só 74.** `getGun` lê **4** páginas
//!    (`for(let n=0;n<4;n++)`, `960b540a.js@7395`) = 224 bytes = 74 triplas e
//!    sobra 2 bytes. Os 11 tiros finais de uma escrita cheia não voltam.
//! 2. **O leitor do vendor começa na tripla 0 do relatório cru**, ou seja,
//!    lê o eco `[0x89, arma, página, …]` como se fosse um tiro
//!    (`buffToBulletValue`, `960b540a.js@6426`, chamado em
//!    `960b540a.js@7395`). O corpo começa no índice 8 — é onde
//!    `getAllParams0` lê (`960b540a.js` `t[8]`, e o mesmo vale para
//!    `getMacro`, que lê o `repeatCount` do corpo). [`parse`] lê do corpo
//!    (`report[8..]`) e trata o resto como lixo — a única leitura compatível
//!    com o leiaute do frame. É uma divergência **deliberada** com o vendor,
//!    documentada aqui e coberta por teste.
//!
//! ## O que falta para o botão
//!
//! O vínculo botão→recuo **existe** e não é macro: é uma função de botão
//! própria, tipo `22` (0x16), com o índice da arma no byte 2 —
//! `[22, método, arma, 0]`, método 4 (灵敏/Sensitive), 6 (开关持续/Hold) ou 7
//! (开关切换/Toggle) (`index.beauty.js:98927`). Ver
//! [`crate::buttons::ButtonFunction::Recoil`].
//!
//! Status: `IMPLEMENTADO NÃO TESTADO` — nenhum frame foi enviado a uma placa.

use crate::error::Error;
use crate::frame::{Frame, Report, BODY_OFFSET, REPORT_LEN};

/// Slots de recuo por dispositivo (`maxGun = 16`,
/// `re/analysis/js/index.beauty.js:101347`).
pub const GUN_SLOTS: u8 = 16;

/// Bytes úteis por página (64 do relatório menos 8 de cabeçalho).
pub const PAGE_LEN: usize = 56;

/// Buffer da escrita: `new Uint8Array(256)` (`960b540a.js@7223`).
pub const BUFFER_LEN: usize = 256;

/// Páginas de escrita: `ceil(256 / 56)` (`960b540a.js@6645`).
pub const WRITE_PAGES: u8 = 5;

/// Páginas de leitura: `for(let n=0;n<4;n++)` (`960b540a.js@7395`).
pub const READ_PAGES: u8 = 4;

/// Tiros que cabem no buffer de escrita (256 / 3).
pub const MAX_BULLETS: usize = BUFFER_LEN / 3;

/// Tiros que a leitura do vendor recupera (4 × 56 / 3).
pub const MAX_BULLETS_READ: usize = (READ_PAGES as usize * PAGE_LEN) / 3;

/// Opcode de escrita (`Set_设置压枪宏 = 9`, `960b540a.js@700`).
pub const OPCODE_SET: u8 = 0x09;

/// Opcode de leitura (`Get_获取压枪宏 = 137`, `960b540a.js@275`).
pub const OPCODE_GET: u8 = 0x89;

/// Um slot de recuo, 0..=15. Construir só por [`Gun::new`] ou [`Gun::ALL`],
/// para o índice não sair da tabela sem erro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Gun(u8);

impl Gun {
    /// Os 16 slots que o controlador do vendor percorre
    /// (`index.beauty.js:101356`).
    pub const ALL: [Gun; GUN_SLOTS as usize] = [
        Gun(0),
        Gun(1),
        Gun(2),
        Gun(3),
        Gun(4),
        Gun(5),
        Gun(6),
        Gun(7),
        Gun(8),
        Gun(9),
        Gun(10),
        Gun(11),
        Gun(12),
        Gun(13),
        Gun(14),
        Gun(15),
    ];

    /// Slot a partir do índice. 16..=255 é [`Error::GunOutOfRange`].
    pub fn new(index: u8) -> Result<Gun, Error> {
        if index >= GUN_SLOTS {
            return Err(Error::GunOutOfRange(index));
        }
        Ok(Gun(index))
    }

    /// Índice 0..=15, o byte 1 do frame.
    pub fn index(self) -> u8 {
        self.0
    }

    /// Rótulo em inglês: o i18n do vendor traduz 枪械 como "No gun selected"
    /// e a UI numera 1..16 (`5789724e.js`, `index.beauty.js:88997`).
    pub fn label_en(self) -> String {
        format!("Gun {}", self.0 + 1)
    }

    /// Rótulo em chinês, igual ao que a tela do fornecedor monta.
    pub fn label_zh(self) -> String {
        format!("枪械{}", self.0 + 1)
    }
}

/// Uma tripla `delay,x,y` da tabela de recuo.
///
/// `delay` é o intervalo em ms (a UI limita a 1..=255) e `x`/`y` são o
/// deslocamento em -127..=127 (`57ab9305.js` — os três inputs da linha de
/// tiro usam esses `range`). No fio `x`/`y` vão como byte em complemento de
/// dois; [`Bullet::bytes`] e [`Bullet::from_bytes`] fazem a conversão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bullet {
    /// Intervalo até o próximo tiro, em ms (1..=255).
    pub delay_ms: u8,
    /// Deslocamento horizontal, -127..=127.
    pub x: i8,
    /// Deslocamento vertical, -127..=127.
    pub y: i8,
}

impl Bullet {
    /// Valida o intervalo que a UI do vendor impõe (`delay` 1..=255).
    pub fn new(delay_ms: u8, x: i8, y: i8) -> Result<Bullet, Error> {
        if delay_ms == 0 {
            return Err(Error::ValueOutOfRange {
                field: "bullet delay",
                value: 0,
                min: 1,
                max: 255,
            });
        }
        if x == i8::MIN || y == i8::MIN {
            return Err(Error::ValueOutOfRange {
                field: "bullet x/y",
                value: -128,
                min: -127,
                max: 127,
            });
        }
        Ok(Bullet { delay_ms, x, y })
    }

    /// Os três bytes do fio (`delay`, `x`, `y`).
    pub fn bytes(&self) -> [u8; 3] {
        [self.delay_ms, self.x as u8, self.y as u8]
    }

    /// Inverso de [`Bullet::bytes`], sem julgar o conteúdo: a leitura do
    /// dispositivo pode devolver `delay = 0` se o firmware gravou assim.
    pub fn from_bytes(bytes: [u8; 3]) -> Bullet {
        Bullet {
            delay_ms: bytes[0],
            x: bytes[1] as i8,
            y: bytes[2] as i8,
        }
    }
}

/// Uma página crua do bloco de recuo: `len` é o que vai no byte 3.
fn page_frame(gun: Gun, page: u8, len: u8, payload: &[u8], last: bool) -> Result<Frame, Error> {
    if page >= WRITE_PAGES {
        return Err(Error::PageOutOfRange {
            page,
            max: WRITE_PAGES - 1,
        });
    }
    if payload.len() > PAGE_LEN {
        return Err(Error::PayloadOverflow {
            got: payload.len(),
            max: PAGE_LEN,
        });
    }
    Frame::with_raw_opcode(
        OPCODE_SET,
        &[gun.index(), page, len, u8::from(last)],
        payload,
    )
}

/// Monta uma página crua com `len = payload.len()`.
///
/// Atalho para quem já tem os 56 bytes prontos. A escrita completa — com a
/// paginação e o `len` que o vendor calcula — é [`write`].
pub fn page(gun: Gun, page: u8, payload: &[u8], last: bool) -> Result<Frame, Error> {
    let len = u8::try_from(payload.len()).expect("payload ≤ 56");
    page_frame(gun, page, len, payload, last)
}

/// `getGun` (`0x89`): `[0x89, arma, página]` — `960b540a.js@7395`.
pub fn read(gun: Gun, page: u8) -> Result<Frame, Error> {
    if page >= READ_PAGES {
        return Err(Error::PageOutOfRange {
            page,
            max: READ_PAGES - 1,
        });
    }
    Frame::with_raw_opcode(OPCODE_GET, &[gun.index(), page], &[])
}

/// `setGun`: grava a tabela de uma arma, página a página, como o vendor faz.
///
/// O algoritmo é `setGun` + `_setGun` de `960b540a.js@6645`, incluindo o
/// `len` da última página (`u + 1` quando há mais de uma). Devolve os frames na
/// ordem de envio. Uma arma vazia gera **um** frame de 56 zeros com `len = 0` e
/// `último = 1` — é o que o vendor manda para limpar o slot.
pub fn write(gun: Gun, bullets: &[Bullet]) -> Result<Vec<Frame>, Error> {
    if bullets.len() > MAX_BULLETS {
        return Err(Error::TooManyBullets {
            got: bullets.len(),
            max: MAX_BULLETS,
        });
    }
    let mut buffer = [0u8; BUFFER_LEN];
    for (index, bullet) in bullets.iter().enumerate() {
        buffer[index * 3..index * 3 + 3].copy_from_slice(&bullet.bytes());
    }

    // `let n = Math.ceil(t.length / 56); let s = 1;` — páginas não-vazias.
    let mut used = 1usize;
    for page in 0..BUFFER_LEN.div_ceil(PAGE_LEN) {
        if buffer[page * PAGE_LEN..((page + 1) * PAGE_LEN).min(BUFFER_LEN)]
            .iter()
            .any(|byte| *byte != 0)
        {
            used = page + 1;
        }
    }

    // `let a = 0; r.map((c, l) => { c !== 0 && (a = l + 1) });`
    let mut tail = [0u8; PAGE_LEN];
    let start = (used - 1) * PAGE_LEN;
    let end = (used * PAGE_LEN).min(BUFFER_LEN);
    tail[..end - start].copy_from_slice(&buffer[start..end]);
    let last_nonzero = tail
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte != 0)
        .map(|(index, _)| index + 1)
        .max()
        .unwrap_or(0);
    // `const u = Math.ceil(a / 3) * 3;`
    let useful = last_nonzero.div_ceil(3) * 3;

    let mut frames = Vec::with_capacity(used);
    for page in 0..used {
        let len = if used > 1 && page < used - 1 {
            PAGE_LEN as u8
        } else if page == 0 {
            useful as u8
        } else {
            (useful + 1) as u8
        };
        let mut payload = [0u8; PAGE_LEN];
        let start = page * PAGE_LEN;
        let end = (start + PAGE_LEN).min(BUFFER_LEN);
        payload[..end - start].copy_from_slice(&buffer[start..end]);
        frames.push(page_frame(gun, page as u8, len, &payload, page == used - 1)?);
    }
    Ok(frames)
}

/// Lê os tiros de uma resposta de `0x89`.
pub fn parse_page(report: &Report) -> Result<Vec<Bullet>, Error> {
    parse(core::slice::from_ref(report))
}

/// Lê a tabela de uma arma a partir das respostas de `0x89`, na ordem das
/// páginas.
///
/// Usa o corpo (`report[8..]`) de cada resposta e para na primeira tripla
/// `00 00 00`. Os dois bytes que sobram de 4 × 56 (`224 = 74 × 3 + 2`) são
/// ignorados quando são zero, e viram [`Error::Malformed`] se não forem —
/// o vendor os leria como um tiro truncado (`buffToBulletValue`,
/// `960b540a.js@6426`).
pub fn parse(reports: &[Report]) -> Result<Vec<Bullet>, Error> {
    let mut body = Vec::with_capacity(reports.len() * PAGE_LEN);
    for report in reports {
        if report.len() != REPORT_LEN {
            return Err(Error::ReportLength(report.len()));
        }
        Frame::from_report(*report).expect_opcode_raw(OPCODE_GET)?;
        body.extend_from_slice(&report[BODY_OFFSET..]);
    }

    let mut bullets = Vec::new();
    let (chunks, remainder) = body.as_slice().as_chunks::<3>();
    for chunk in chunks {
        if chunk == &[0, 0, 0] {
            return Ok(bullets);
        }
        bullets.push(Bullet::from_bytes(*chunk));
    }
    if remainder.iter().any(|byte| *byte != 0) {
        return Err(Error::Malformed(
            "recuo: os bytes finais do corpo não formam uma tripla completa",
        ));
    }
    Ok(bullets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(frame: &Frame) -> String {
        frame
            .report()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn armas_sao_dezesseis_e_o_indice_fora_da_tabela_e_erro() {
        assert_eq!(Gun::ALL.len(), 16);
        for (index, gun) in Gun::ALL.iter().enumerate() {
            assert_eq!(gun.index() as usize, index);
            assert_eq!(gun.label_zh(), format!("枪械{}", index + 1));
            assert_eq!(gun.label_en(), format!("Gun {}", index + 1));
        }
        assert_eq!(Gun::new(16).unwrap_err(), Error::GunOutOfRange(16));
        assert_eq!(Gun::new(255).unwrap_err(), Error::GunOutOfRange(255));
    }

    #[test]
    fn tiro_valida_delay_e_deslocamento() {
        assert!(Bullet::new(1, -127, 127).is_ok());
        assert_eq!(
            Bullet::new(0, 0, 0).unwrap_err(),
            Error::ValueOutOfRange {
                field: "bullet delay",
                value: 0,
                min: 1,
                max: 255
            }
        );
        assert_eq!(Bullet::new(50, 0, 0).unwrap().bytes(), [50, 0, 0]);
        assert_eq!(Bullet::from_bytes([50, 0xFF, 0x80]).x, -1);
        assert_eq!(Bullet::from_bytes([50, 0xFF, 0x80]).y, -128);
    }

    /// Vetor do algoritmo do vendor (porta independente em
    /// `vendor_reference.py`, `960b540a.js@6645`): lista vazia, arma 0.
    #[test]
    fn golden_arma_vazia_e_um_frame_de_len_zero() {
        let frames = write(Gun::new(0).unwrap(), &[]).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(
            hex(&frames[0]),
            "09000000010000f5000000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000000"
        );
    }

    /// Um tiro de 50 ms em `x=y=0`, arma 3: `len = 3`, último = 1.
    #[test]
    fn golden_um_tiro_arma_3() {
        let bullets = [Bullet::new(50, 0, 0).unwrap()];
        let frames = write(Gun::new(3).unwrap(), &bullets).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(
            hex(&frames[0]),
            "09030003010000ef320000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000000"
        );
    }

    /// 19 tiros = 57 bytes: duas páginas; a primeira com `len = 56`,
    /// a última com o `u + 1` do vendor (3 + 1 = 4).
    #[test]
    fn golden_duas_paginas_reproduz_o_len_mais_um() {
        let bullets: Vec<Bullet> = (0..19)
            .map(|i| {
                let index = i as i16;
                Bullet::new((index + 1) as u8, index as i8, -index as i8).unwrap()
            })
            .collect();
        let frames = write(Gun::new(5).unwrap(), &bullets).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(
            hex(&frames[0]),
            "09050038000000b90100000201ff0302fe0403fd0504fc0605fb0706fa0807f9\
             0908f80a09f70b0af60c0bf50d0cf40e0df30f0ef2100ff11110f01211ef1312"
        );
        assert_eq!(
            hex(&frames[1]),
            "09050104010000ebee0000000000000000000000000000000000000000000000\
             0000000000000000000000000000000000000000000000000000000000000000"
        );
        // O `len` do vendor não é o tamanho real do resto: 1 byte útil, len 4.
        assert_eq!(frames[1].header()[2], 4);
    }

    #[test]
    fn escrita_recusa_arma_pagina_e_tiro_demais() {
        let gun = Gun::new(1).unwrap();
        assert_eq!(
            write(gun, &[Bullet::new(1, 0, 0).unwrap(); MAX_BULLETS + 1]).unwrap_err(),
            Error::TooManyBullets {
                got: MAX_BULLETS + 1,
                max: MAX_BULLETS
            }
        );
        assert_eq!(
            page(gun, WRITE_PAGES, &[0; PAGE_LEN], true).unwrap_err(),
            Error::PageOutOfRange {
                page: 5,
                max: 4
            }
        );
        assert_eq!(
            read(gun, READ_PAGES).unwrap_err(),
            Error::PageOutOfRange { page: 4, max: 3 }
        );
    }

    #[test]
    fn leitura_tira_o_corpo_e_para_no_terminador() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = OPCODE_GET;
        report[1] = 2;
        report[2] = 0;
        report[8..14].copy_from_slice(&[50, 0xFF, 0x01, 60, 0x00, 0xFE]);
        // resto zero = terminador
        let bullets = parse_page(&report).unwrap();
        assert_eq!(
            bullets,
            vec![
                Bullet {
                    delay_ms: 50,
                    x: -1,
                    y: 1
                },
                Bullet {
                    delay_ms: 60,
                    x: 0,
                    y: -2
                }
            ]
        );
    }

    #[test]
    fn leitura_recusa_eco_errado_e_tripla_truncada() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x89;
        assert!(parse_page(&report).is_ok());
        report[0] = 0x09;
        assert_eq!(
            parse_page(&report).unwrap_err(),
            Error::UnexpectedOpcode {
                expected: 0x89,
                found: 0x09
            }
        );

        // 4 páginas cheias: 224 bytes; se os 2 últimos não forem zero, não é
        // uma tripla e a leitura recusa em vez de inventar um tiro.
        let mut pages = [[0u8; REPORT_LEN]; 4];
        for page in pages.iter_mut() {
            page[0] = 0x89;
            for byte in &mut page[8..] {
                *byte = 7;
            }
        }
        pages[3][62] = 0x11;
        pages[3][63] = 0x22;
        assert_eq!(
            parse(&pages).unwrap_err(),
            Error::Malformed("recuo: os bytes finais do corpo não formam uma tripla completa")
        );
    }

    #[test]
    fn escrita_e_leitura_fazem_ida_e_volta_ate_74_tiros() {
        let bullets: Vec<Bullet> = (0..MAX_BULLETS_READ)
            .map(|i| Bullet::new((i % 255 + 1) as u8, (i as i8) % 100, -(i as i8) % 100).unwrap())
            .collect();
        let frames = write(Gun::new(7).unwrap(), &bullets).unwrap();
        assert!(frames.len() >= READ_PAGES as usize);
        let reports: Vec<Report> = frames
            .iter()
            .enumerate()
            .take(READ_PAGES as usize)
            .map(|(page, frame)| {
                // A resposta de `0x89` repete o pedido no cabeçalho e traz o
                // mesmo corpo da página de escrita.
                let mut report = [0u8; REPORT_LEN];
                report[0] = OPCODE_GET;
                report[1] = 7;
                report[2] = page as u8;
                report[BODY_OFFSET..].copy_from_slice(frame.body());
                report
            })
            .collect();
        // O buffer tem 256 bytes; a leitura de 4 páginas chega a 222 bytes
        // úteis (74 triplas), então o último tiro pode não voltar inteiro.
        let read_back = parse(&reports).unwrap();
        assert_eq!(read_back, bullets[..read_back.len()].to_vec());
        assert!(read_back.len() >= MAX_BULLETS_READ - 1);
    }
}
