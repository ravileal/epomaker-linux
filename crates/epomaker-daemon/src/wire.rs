//! O canal cru de 64 bytes que os ajustes de configuração e o mouse usam.
//!
//! Os métodos de keymap/iluminação falam com o teclado pelo trait `Keyboard`
//! do `epomaker-ops`, que só conhece páginas de keymap e `LEDPARAM`. Perfil,
//! settings, Fn, macro e mouse são **frames avulsos**: um `GET` que devolve um
//! bloco e um `SET` sem resposta. Este módulo é a fronteira mínima para esses
//! frames, com duas implementações — o transporte HID real e a fonte simulada
//! que os testes de integração usam.
//!
//! A regra de confirmação não mora aqui: `Wire` só envia o que já foi
//! autorizado pelo serviço, depois do token conferido.

use epomaker_hid::Transport;

use crate::rpc::RpcError;

/// Payload do feature report, sem o report ID (que é 0 nas duas famílias).
pub type Report = [u8; 64];

/// Um canal de feature reports de 64 bytes, nos dois sentidos.
pub trait Wire {
    /// Envia um pedido de leitura e devolve o que a placa respondeu.
    ///
    /// O eco (resposta byte a byte igual ao pedido) **não** é filtrado aqui:
    /// quem decide o que ele significa é o chamador, que conhece o opcode.
    fn exchange(&mut self, request: &Report, settle_ms: u64) -> Result<Report, RpcError>;

    /// Envia um frame de escrita, dormindo a cadência do vendor.
    fn send(
        &mut self,
        frame: &Report,
        gap_before_ms: u64,
        gap_after_ms: u64,
    ) -> Result<(), RpcError>;
}

/// O transporte HID real, com a cadência de escrita do vendor.
pub struct HidWire {
    transport: Transport,
}

impl HidWire {
    pub fn open(vendor_id: u16, product_id: u16) -> Result<Self, RpcError> {
        Transport::open(vendor_id, product_id)
            .map(|transport| Self { transport })
            .map_err(|error| {
                RpcError::device(format!(
                    "não consigo abrir o HID de {vendor_id:04x}:{product_id:04x}: {error}"
                ))
            })
    }
}

impl Wire for HidWire {
    fn exchange(&mut self, request: &Report, settle_ms: u64) -> Result<Report, RpcError> {
        self.transport
            .exchange_raw(*request, settle_ms)
            .map_err(|error| RpcError::device(format!("transporte HID: {error}")))
    }

    fn send(
        &mut self,
        frame: &Report,
        gap_before_ms: u64,
        gap_after_ms: u64,
    ) -> Result<(), RpcError> {
        sleep_ms(gap_before_ms);
        self.transport
            .send(frame)
            .map_err(|error| RpcError::device(format!("transporte HID: {error}")))?;
        sleep_ms(gap_after_ms);
        Ok(())
    }
}

pub fn sleep_ms(ms: u64) {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// `aa bb cc` — o mesmo formato de hex que o resto do projeto imprime.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Um frame no formato curto (os oito bytes de cabeçalho), para o plano.
pub fn head_hex(frame: &Report) -> String {
    hex(&frame[..8])
}

/// Um frame inteiro, para o plano de DPI/LED, que carregam corpo.
pub fn body_hex(frame: &Report) -> String {
    hex(&frame[..16])
}

/// `true` quando a resposta é o próprio pedido (eco da hidraw/vendor).
pub fn is_echo(reply: &Report, request: &Report) -> bool {
    reply == request
}

/// Lê um frame e trata eco como "comando não entendido" tipado, sem retry.
pub fn read_checked(
    wire: &mut dyn Wire,
    request: &Report,
    command: &'static str,
) -> Result<Report, RpcError> {
    let reply = wire.exchange(request, crate::royuan_api::READ_SETTLE_MS)?;
    if is_echo(&reply, request) {
        return Err(RpcError::unsupported(format!(
            "0x{:02x} {command}: a placa devolveu o próprio pedido (eco) — \
             comando não entendido nesta placa; nada foi reenviado",
            request[0]
        )));
    }
    Ok(reply)
}
