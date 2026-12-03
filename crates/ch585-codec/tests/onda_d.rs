//! Golden da Onda D: os três comandos de mouse que faltavam.
//!
//! Fontes, todas no chunk do app v4 (`re/vendor/app_v4/resources/app/dist/js/
//! 960b540a.js`, linha 1 minificada, offsets de caractere):
//!
//! * `Set_24G真8K = 13` na tabela (`@883`) e o pedido `[13, t?1:0]` em
//!   `set24G真8K` (`@11054`).
//! * `Get_24G真8K = 141` na tabela (`@485`) e `[141]` em `get24G真8K`
//!   (`@11443`), que lê `t[1] === 1`.
//! * `Get_获取所有按键 = 129` e `_getKeyMatrix`: `e[0]=129, e[1]=perfil, e[2]=1`
//!   (`@2642`) — o pedido que o `getButton` de tecla única usa por baixo.
//! * `defaultMatrix` (`@950`): 64 bytes reais = 16 teclas × 4, o bloco que a
//!   resposta de `0x81` carrega.
//!
//! Os frames de comando foram selados com a regra `Bit7`
//! (`frame[7] = 0xFF - soma(frame[0..7])`), porque o chunk entrega o array ao
//! `sendMsg` e o `buildPacket` sela. As respostas de `0x8D` são vetores
//! sintéticos montados a partir da comparação do vendor (`t[1] === 1`), não de
//! uma captura: o chunk prova a leitura, não o valor que o firmware devolve.
//!
//! Status: `IMPLEMENTADO NÃO TESTADO` — nenhum frame foi enviado a uma placa.

use ch585_codec::buttons::{self, Action, KEY_COUNT};
use ch585_codec::opcodes::Opcode;
use ch585_codec::{mouse_basic, performance, Error, Frame};

fn decode_hex(hex: &str) -> [u8; 64] {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(clean.len(), 128, "fixture tem de ser 64 bytes");
    let mut out = [0u8; 64];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).expect("hex");
    }
    out
}

fn assert_frame(frame: Result<Frame, Error>, expected: &str) {
    let frame = frame.expect("frame");
    assert_eq!(frame.report(), &decode_hex(expected));
    frame.verify_checksum().expect("checksum Bit7");
}

/// 56 zeros: o corpo de um frame de 64 bytes (8 de cabeçalho).
const ZEROS: &str = "00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                     00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                     00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
                     00 00 00 00 00 00 00 00";

// ---------------------------------------------------------------- 0x0D / 0x8D

#[test]
fn set_true_8k_on_is_0d_01_sealed() {
    assert_frame(
        performance::set_true_8k(true),
        &format!("0d 01 00 00 00 00 00 f1 {ZEROS}"),
    );
}

#[test]
fn set_true_8k_off_is_0d_00_sealed() {
    assert_frame(
        performance::set_true_8k(false),
        &format!("0d 00 00 00 00 00 00 f2 {ZEROS}"),
    );
}

#[test]
fn get_true_8k_is_8d_sealed() {
    assert_frame(
        performance::get_true_8k(),
        &format!("8d 00 00 00 00 00 00 72 {ZEROS}"),
    );
}

#[test]
fn true_8k_reply_reads_byte_one_with_equality() {
    // `get24G真8K`: `if(t!==void 0) return t[1]===1`.
    let mut report = [0u8; 64];
    report[0] = 0x8D;
    report[1] = 1;
    assert_eq!(performance::parse_true_8k(&report), Ok(true));

    report[1] = 0;
    assert_eq!(performance::parse_true_8k(&report), Ok(false));

    // O vendor compara com 1, não com "diferente de zero".
    report[1] = 2;
    assert_eq!(performance::parse_true_8k(&report), Ok(false));
    report[1] = 0xFF;
    assert_eq!(performance::parse_true_8k(&report), Ok(false));
}

#[test]
fn true_8k_reply_requires_the_echo() {
    let mut report = [0u8; 64];
    report[0] = 0x8C;
    report[1] = 1;
    assert_eq!(
        performance::parse_true_8k(&report),
        Err(Error::UnexpectedOpcode {
            expected: 0x8D,
            found: 0x8C,
        })
    );
}

#[test]
fn true_8k_opcodes_are_present_and_named() {
    assert_eq!(Opcode::from_wire(0x0D), Some(Opcode::Set24gTrue8k));
    assert_eq!(Opcode::from_wire(0x8D), Some(Opcode::Get24gTrue8k));
    assert_eq!(Opcode::Set24gTrue8k.vendor_name(), "SET_24G_TRUE_8K");
    assert_eq!(Opcode::Get24gTrue8k.vendor_name(), "GET_24G_TRUE_8K");
    assert_eq!(Opcode::Set24gTrue8k.vendor_table(), "Gk");
    assert_eq!(Opcode::Get24gTrue8k.vendor_table(), "Kk");
    assert!(!Opcode::Set24gTrue8k.expects_response());
    assert!(Opcode::Get24gTrue8k.expects_response());
}

#[test]
fn the_8k_true_bit_is_not_inside_set_all_params_0() {
    // `setAllParams0` (`@9859`) escreve 8..27 e 40; nenhum desses bytes é o
    // bit de 8K real. Com todos os campos neutros só sobram os códigos de
    // report rate (offset 7 do corpo e a lista 12..20) — se o builder
    // carregasse um bit escondido de 8K, ele apareceria fora desses índices.
    let frame = mouse_basic::set_all_params_0(&mouse_basic::AllParams0::neutral()).expect("frame");
    assert_eq!(frame.opcode(), 0x1F);
    let written: Vec<usize> = frame
        .body()
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte != 0)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        written,
        vec![7, 12, 13, 14, 15, 16, 17, 18, 19],
        "só a taxa (125 Hz = código 8) aparece no frame neutro"
    );
}

// ------------------------------------------------------------------ GET_BUTTON

#[test]
fn single_key_read_sends_get_all_buttons_not_0x80() {
    // `getButton(profile, keyNo)` = `getAllButtons` + índice; o pedido é
    // `[129, perfil, 1]` (`_getKeyMatrix`, `@2642`), nunca `0x80`.
    assert_frame(
        buttons::query_one(3, 7),
        &format!("81 03 01 00 00 00 00 7a {ZEROS}"),
    );
    let one = buttons::query_one(3, 7).expect("frame");
    let all = buttons::query_all(3).expect("frame");
    assert_eq!(one.report(), all.report());
    assert_eq!(one.opcode(), Opcode::GetAllButtons.wire());
    assert_eq!(Opcode::GetButton.wire(), 0x80, "0x80 existe só na tabela Kk");
}

#[test]
fn single_key_read_validates_profile_and_key() {
    assert_eq!(
        buttons::query_one(8, 0).unwrap_err(),
        Error::ProfileOutOfRange(8)
    );
    assert_eq!(
        buttons::query_one(0, KEY_COUNT as u8).unwrap_err(),
        Error::KeyOutOfRange(KEY_COUNT as u8)
    );
    assert!(buttons::query_one(7, (KEY_COUNT - 1) as u8).is_ok());
}

/// `defaultMatrix` do chunk (`@950`): o bloco de 16 teclas que a resposta de
/// `0x81` carrega, byte a byte do vendor.
const DEFAULT_MATRIX_HEX: &str = "\
01 00 f0 00 01 00 f1 00 01 00 f2 00 01 00 f4 00 \
01 00 f3 00 14 00 00 00 0a 05 00 00 00 00 00 00 \
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \
01 00 f9 01 01 00 f9 ff 01 00 f5 01 01 00 f5 ff";

#[test]
fn single_key_decode_slices_the_16_key_block() {
    let block = decode_hex(DEFAULT_MATRIX_HEX);
    assert_eq!(
        buttons::parse_one(&block, 0).unwrap(),
        Action::MouseAction { code: 240 }
    );
    assert_eq!(
        buttons::parse_one(&block, 1).unwrap(),
        Action::MouseAction { code: 241 }
    );
    assert_eq!(
        buttons::parse_one(&block, 3).unwrap(),
        Action::MouseAction { code: 244 }
    );
    assert_eq!(
        buttons::parse_one(&block, 4).unwrap(),
        Action::MouseAction { code: 243 }
    );
    // As quatro teclas com o código no byte 3 (249/245, press e release).
    assert_eq!(
        buttons::parse_one(&block, 12).unwrap(),
        Action::MouseAction { code: 249 }
    );
    assert_eq!(
        buttons::parse_one(&block, 15).unwrap(),
        Action::MouseAction { code: 245 }
    );
}

#[test]
fn single_key_decode_refuses_what_the_vendor_cannot_decode() {
    // Tecla 5 = tipo 20 e tecla 6 = tipo 10: o `decodeAction` do vendor
    // devolve `action: undefined` para as duas (`:75407`), então aqui viram
    // erro tipado, não palpite. O bloco inteiro também falha por isso.
    let block = decode_hex(DEFAULT_MATRIX_HEX);
    assert!(matches!(
        buttons::parse_one(&block, 5),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        buttons::parse_one(&block, 6),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        buttons::parse_all(&block),
        Err(Error::Unsupported(_))
    ));
    // Fora da tabela de 16 é recusado antes de fatiar.
    assert_eq!(
        buttons::parse_one(&block, 16).unwrap_err(),
        Error::KeyOutOfRange(16)
    );
    assert_eq!(
        buttons::parse_one(&[0u8; 63], 15).unwrap_err(),
        Error::ReportLength(63)
    );
}

#[test]
fn get_all_buttons_still_round_trips() {
    // O caminho antigo não muda: 0x81 continua montando o mesmo frame.
    assert_eq!(
        buttons::query_all(2).expect("frame").report(),
        &decode_hex(&format!("81 02 01 00 00 00 00 7b {ZEROS}"))
    );
    // E o bloco de 16 continua legível nas teclas que o vendor decodifica.
    let block = decode_hex(DEFAULT_MATRIX_HEX);
    assert_eq!(
        buttons::parse_one(&block, 0).unwrap(),
        Action::MouseAction { code: 240 }
    );
}
