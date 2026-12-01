//! Comando `0x21` — bloco de trigger/magnetic axis e travel test.
//!
//! Evidência: `bundle.pretty.js` 106344-106545 (config/chave/reset/calibração)
//! e 105762-105802 (travel test). O sub-comando de trigger vai em `[4] = 24`
//! (0x18) e o seletor seguinte em `[5]`.

use crate::frame::{Command, Error, Packet};

/// Sub-bloco de trigger em `[4]` (`0x18`).
pub const SUB_BLOCK: u8 = 0x18;

/// `[5] = 4` — configuração global (unidade e faixa).
pub const SUB_CONFIG: u8 = 4;
/// `[5] = 5` — leitura por chave (linha/coluna da matriz).
pub const SUB_KEY: u8 = 5;
/// `[5] = 6` — restaura o curso de fábrica.
pub const SUB_RESET: u8 = 6;
/// `[5] = 8` — inicia (`[6]=0`) / para (`[6]=1`) a calibração.
pub const SUB_CALIBRATION: u8 = 8;
/// `[5] = 9` — salva o resultado da calibração.
pub const SUB_SAVE_CALIBRATION: u8 = 9;

/// `[5] = 2` no bloco `0x18` — inicia o travel test (`travel_test_start`).
pub const SUB_TRAVEL_START: u8 = 2;
/// `[5] = 3` no bloco `0x18` — para o travel test (`travel_test_stop`).
pub const SUB_TRAVEL_STOP: u8 = 3;

/// Colunas da matriz (passo de `matrixIndex`, `e / 22`, `e % 22`).
pub const MATRIX_COLS: usize = 22;
/// Linhas endereçáveis no travel test (`t.row < 8`).
pub const MATRIX_ROWS_TRAVEL: usize = 8;
/// Linhas endereçáveis no bloco de trigger/bitmask (`e >= 8` corta).
pub const MATRIX_ROWS_TRIGGER: usize = MATRIX_ROWS_TRAVEL;
/// Linhas cobertas pelo bitmap de Fn lock (bits 0..5 de cada byte).
pub const MATRIX_ROWS: usize = 6;

/// `[4] = 1` — canal de leitura do report rate.
pub const SUB_RATE_READ: u8 = 1;
/// `[4] = 0` — canal de escrita do report rate.
pub const SUB_RATE_WRITE: u8 = 0;
/// `[5] = 9` — seletor de report rate neste bloco.
pub const RATE_SELECTOR: u8 = 9;

/// Configuração global de trigger (`rlw_trigger_config`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerConfig {
    /// Byte `[7]` da resposta: unidade bruta (0 é tratado como 10 → 0,10 mm).
    pub unit_raw: u8,
    /// `[9] << 8 | [6]`: curso máximo em unidades.
    pub max_travel_raw: u16,
    /// `[10]`: curso mínimo em unidades.
    pub min_travel_raw: u8,
}

impl TriggerConfig {
    /// Interpreta um payload de resposta de trigger (linhas 106358-106362).
    ///
    /// O payload começa em `[5]`, então `payload[0]` é o eco do seletor (`4`),
    /// `payload[2]` é `[7]`, `payload[1]`/`payload[4]` são `[6]`/`[9]` e
    /// `payload[5]` é `[10]`.
    pub fn decode(payload: &[u8]) -> Result<Self, Error> {
        if payload.len() < 6 {
            return Err(Error::BufferTooShort {
                need: 6,
                got: payload.len(),
            });
        }
        Ok(TriggerConfig {
            unit_raw: payload[2],
            max_travel_raw: u16::from_be_bytes([payload[4], payload[1]]),
            min_travel_raw: payload[5],
        })
    }

    /// Unidade em mm (`(raw == 0 ? 10 : raw) / 100`).
    pub fn unit_mm(&self) -> f32 {
        let raw = if self.unit_raw == 0 { 10 } else { self.unit_raw };
        raw as f32 / 100.0
    }

    /// Fator cru ↔ mm (`1 / unit_mm`).
    pub fn scale(&self) -> f32 {
        1.0 / self.unit_mm()
    }
}

/// Leitura por chave (`rlw_trigger_key_{i}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerKey {
    /// Índice na matriz.
    pub index: u16,
    /// `[6]`: 0 = curso simples; 12 = RT simétrico; 13 = RT assimétrico.
    pub mode: u8,
    /// `[11] << 8 | [7]`.
    pub travel: u16,
    /// `[13] << 8 | [9]`.
    pub interval1: u16,
    /// `[14] << 8 | [10]`.
    pub interval2: u16,
}

impl TriggerKey {
    /// Decodifica a resposta (payload em `[5]`; ver 106382-106388).
    pub fn decode(index: u16, payload: &[u8]) -> Result<Self, Error> {
        if payload.len() < 10 {
            return Err(Error::BufferTooShort {
                need: 10,
                got: payload.len(),
            });
        }
        // payload[1] = [6], payload[2] = [7], payload[4] = [9],
        // payload[5] = [10], payload[6] = [11], payload[8] = [13], payload[9] = [14]
        Ok(TriggerKey {
            index,
            mode: payload[1],
            travel: u16::from_be_bytes([payload[6], payload[2]]),
            interval1: u16::from_be_bytes([payload[8], payload[4]]),
            interval2: u16::from_be_bytes([payload[9], payload[5]]),
        })
    }

    /// Pacote de leitura desta chave (`[6]=linha`, `[7]=coluna`).
    pub fn read_request(index: u16) -> Result<Packet, Error> {
        if index as usize >= MATRIX_COLS * MATRIX_ROWS_TRAVEL {
            return Err(Error::SlotOutOfRange {
                got: ((index as usize) / MATRIX_COLS) as u8,
                max: (MATRIX_ROWS_TRAVEL - 1) as u8,
            });
        }
        let mut p = Packet::new(Command::RgbAndTrigger, 0);
        p.bytes_mut()[4] = SUB_BLOCK;
        p.bytes_mut()[5] = SUB_KEY;
        p.bytes_mut()[6] = (index as usize / MATRIX_COLS) as u8;
        p.bytes_mut()[7] = (index as usize % MATRIX_COLS) as u8;
        Ok(p)
    }
}

/// Escrita em lote de trigger (`rlw_set_trigger_mode{mode}`).
///
/// Reproduz `buildSetTriggerTask` (106502-106523): o bloco de 31 bytes começa
/// em `[5]`, com bitmask de 22 colunas nos bytes 1..23, e valores de 16 bits
/// espalhados em `[23..31]` (metade baixa antes, metade alta depois).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetTrigger {
    /// `[0]` do bloco: 0, 12 ou 13.
    pub mode: u8,
    /// Índices de matriz que recebem este perfil.
    pub indexes: Vec<u16>,
    /// Curso (unidades de 0,01 mm).
    pub travel: u16,
    /// Intervalo 1 (RT press).
    pub interval1: u16,
    /// Intervalo 2 (RT release).
    pub interval2: u16,
}

/// Bytes do bloco de trigger dentro do pacote (31 bytes).
pub const TRIGGER_BLOCK_LEN: usize = 31;

impl SetTrigger {
    /// Deriva o modo a partir do tipo de eixo e das sensibilidades.
    ///
    /// `modeOf` (106524-106526): eixo magnético com RT assimétrico → 13,
    /// simétrico → 12, sem RT → 0.
    pub fn mode_from_rt(axis_type: u8, press_rt: f32, release_rt: f32) -> u8 {
        if axis_type != 1 {
            return 0;
        }
        if (press_rt - release_rt).abs() > 0.001 {
            13
        } else {
            12
        }
    }

    /// Codifica o bloco de 31 bytes.
    pub fn block(&self) -> [u8; TRIGGER_BLOCK_LEN] {
        let mut t = [0u8; TRIGGER_BLOCK_LEN];
        t[0] = self.mode;
        for &index in &self.indexes {
            if index == 0xFFFF {
                continue;
            }
            let row = (index as usize) / MATRIX_COLS;
            let col = (index as usize) % MATRIX_COLS;
            // O vendor checa `e >= 8 || r >= 22` antes de ligar o bit.
            if row >= MATRIX_ROWS_TRAVEL || col >= MATRIX_COLS {
                continue;
            }
            t[col + 1] |= 1 << row;
        }
        let travel_lo = (self.travel & 0xFF) as u8;
        let travel_hi = (self.travel >> 8) as u8;
        t[23] = travel_lo;
        t[24] = travel_lo;
        t[25] = (self.interval1 & 0xFF) as u8;
        t[26] = (self.interval2 & 0xFF) as u8;
        t[27] = travel_hi;
        t[28] = travel_hi;
        t[29] = (self.interval1 >> 8) as u8;
        t[30] = (self.interval2 >> 8) as u8;
        t
    }

    /// Pacote completo (63 bytes) com o bloco em `[5]`.
    pub fn packet(&self) -> Packet {
        let mut p = Packet::new(Command::RgbAndTrigger, 0);
        p.bytes_mut()[4] = SUB_BLOCK;
        p.bytes_mut()[5..5 + TRIGGER_BLOCK_LEN].copy_from_slice(&self.block());
        p
    }
}

/// Pacote de leitura da configuração global de trigger.
pub fn config_request() -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_BLOCK;
    p.bytes_mut()[5] = SUB_CONFIG;
    p
}

/// Pacote de reset do curso (`rlw_reset_trigger`).
pub fn reset_request() -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_BLOCK;
    p.bytes_mut()[5] = SUB_RESET;
    p
}

/// Pacote de início/parada de calibração (`rlw_start_calibration` / `_stop_`).
pub fn calibration_request(start: bool) -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_BLOCK;
    p.bytes_mut()[5] = SUB_CALIBRATION;
    p.bytes_mut()[6] = if start { 0 } else { 1 };
    p
}

/// Pacote de gravação da calibração (`rlw_save_calibration`).
pub fn save_calibration_request() -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_BLOCK;
    p.bytes_mut()[5] = SUB_SAVE_CALIBRATION;
    p
}

/// Pacote de travel test (`travel_test_start` / `travel_test_stop`).
///
/// No start, `keys` vira o bitmask de 6 linhas × 22 colunas nos bytes 6..28
/// (106790-106792). O stop é um pacote só com `[4]=24, [5]=3`.
pub fn travel_test_request(stop: bool, keys: &[u16]) -> Packet {
    let mut p = Packet::new(Command::RgbAndTrigger, 0);
    p.bytes_mut()[4] = SUB_BLOCK;
    p.bytes_mut()[5] = if stop {
        SUB_TRAVEL_STOP
    } else {
        SUB_TRAVEL_START
    };
    if !stop {
        for &key in keys {
            if (key as usize) < MATRIX_ROWS_TRAVEL * MATRIX_COLS {
                let row = (key as usize) / MATRIX_COLS;
                let col = (key as usize) % MATRIX_COLS;
                p.bytes_mut()[6 + col] |= 1 << row;
            }
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leitura_de_config_global_e_exatamente_0x21_0x00_0x00_0x18_0x04() {
        let p = config_request();
        assert_eq!(p.as_slice()[..6], [0x21, 0x00, 0x00, 0x00, 0x18, 0x04]);
        assert!(p.as_slice()[6..].iter().all(|&b| b == 0));
    }

    #[test]
    fn leitura_por_chave_usa_linha_e_coluna() {
        // índice 25 → linha 1, coluna 3
        let p = TriggerKey::read_request(25).unwrap();
        assert_eq!(p.as_slice()[..8], [0x21, 0, 0, 0, 0x18, 5, 1, 3]);
        // índice 5 → linha 0, coluna 5
        let p = TriggerKey::read_request(5).unwrap();
        assert_eq!(p.as_slice()[..8], [0x21, 0, 0, 0, 0x18, 5, 0, 5]);
    }

    #[test]
    fn config_decodifica_unidade_e_faixa() {
        // payload: [eco=4, max_lo, unit, ?, max_hi, min]
        let payload = [4u8, 0x2C, 1, 0, 0x01, 10];
        let cfg = TriggerConfig::decode(&payload).unwrap();
        assert_eq!(cfg.unit_raw, 1);
        assert!((cfg.unit_mm() - 0.01).abs() < f32::EPSILON);
        assert_eq!(cfg.max_travel_raw, 300); // 0x012C
        assert_eq!(cfg.min_travel_raw, 10);
    }

    #[test]
    fn unidade_zero_vira_dez_centesimos() {
        let cfg = TriggerConfig {
            unit_raw: 0,
            max_travel_raw: 320,
            min_travel_raw: 10,
        };
        assert!((cfg.unit_mm() - 0.10).abs() < f32::EPSILON);
    }

    #[test]
    fn trigger_key_decodifica_campos_espalhados() {
        // modo=12, travel=0x0190 (400), i1=0x0014, i2=0x001E
        let payload = [5u8, 12, 0x90, 0, 0x14, 0x1E, 0x01, 0, 0x00, 0x00];
        let key = TriggerKey::decode(7, &payload).unwrap();
        assert_eq!(key.index, 7);
        assert_eq!(key.mode, 12);
        assert_eq!(key.travel, 0x0190);
        assert_eq!(key.interval1, 0x0014);
        assert_eq!(key.interval2, 0x001E);
    }

    #[test]
    fn set_trigger_bate_com_build_set_trigger_task() {
        let t = SetTrigger {
            mode: 12,
            indexes: vec![0, 22],
            travel: 150,
            interval1: 20,
            interval2: 30,
        };
        let block = t.block();
        assert_eq!(block[0], 12);
        assert_eq!(block[1], 0b0000_0011); // coluna 0: linhas 0 e 1
        assert_eq!(block[2], 0);
        assert_eq!(block[23], 150);
        assert_eq!(block[24], 150);
        assert_eq!(block[25], 20);
        assert_eq!(block[26], 30);
        assert_eq!(block[27], 0);
        assert_eq!(block[30], 0);

        let p = t.packet();
        assert_eq!(p.as_slice()[..6], [0x21, 0, 0, 0, 0x18, 12]);
        assert_eq!(p.as_slice()[28], 150);
        assert_eq!(p.as_slice()[5 + 30], 0);
    }

    #[test]
    fn set_trigger_com_valores_de_16_bits() {
        let t = SetTrigger {
            mode: 13,
            indexes: vec![1],
            travel: 0x0123,
            interval1: 0x0456,
            interval2: 0x0789,
        };
        let block = t.block();
        assert_eq!((block[23], block[27]), (0x23, 0x01));
        assert_eq!((block[25], block[29]), (0x56, 0x04));
        assert_eq!((block[26], block[30]), (0x89, 0x07));
    }

    #[test]
    fn modo_deriva_do_rt() {
        assert_eq!(SetTrigger::mode_from_rt(0, 0.0, 0.0), 0);
        assert_eq!(SetTrigger::mode_from_rt(1, 0.2, 0.2), 12);
        assert_eq!(SetTrigger::mode_from_rt(1, 0.2, 0.3), 13);
    }

    #[test]
    fn calibracao_inicia_com_0_e_para_com_1() {
        assert_eq!(calibration_request(true).as_slice()[4..7], [0x18, 8, 0]);
        assert_eq!(calibration_request(false).as_slice()[4..7], [0x18, 8, 1]);
        assert_eq!(save_calibration_request().as_slice()[4..6], [0x18, 9]);
        assert_eq!(reset_request().as_slice()[4..6], [0x18, 6]);
    }

    #[test]
    fn bitmask_aceita_oito_linhas() {
        // 132 = linha 6, coluna 0 (o vendor só corta em e >= 8)
        let t = SetTrigger {
            mode: 0,
            indexes: vec![132, 154],
            travel: 0,
            interval1: 0,
            interval2: 0,
        };
        let block = t.block();
        assert_eq!(block[1], 0b1100_0000);
        let p = travel_test_request(false, &[132]);
        assert_eq!(p.as_slice()[6], 0b0100_0000);
    }

    #[test]
    fn travel_test_monta_bitmask() {
        let p = travel_test_request(false, &[0, 25]);
        assert_eq!(p.as_slice()[..6], [0x21, 0, 0, 0, 0x18, 2]);
        assert_eq!(p.as_slice()[6], 0b0000_0001); // coluna 0, linha 0
        assert_eq!(p.as_slice()[9], 0b0000_0010); // coluna 3, linha 1
        let stop = travel_test_request(true, &[]);
        assert_eq!(stop.as_slice()[..6], [0x21, 0, 0, 0, 0x18, 3]);
    }
}
