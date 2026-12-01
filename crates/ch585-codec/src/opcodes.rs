//! Opcodes da família CH585 8 kHz, com o nome que o próprio vendor usa.
//!
//! Duas tabelas do bundle descrevem estes comandos:
//!
//! * `Gk` (SET_*) — `re/vendor/bundle.pretty.js:73818`.
//! * `Kk` (GET_*) — `re/vendor/bundle.pretty.js:73821`.
//!
//! Os valores aqui são exatamente os dessas tabelas. Os três opcodes de
//! transporte do dongle (`F6`/`F7`/`FC`) não estão em `Gk`/`Kk`: são literais
//! dentro da máquina de estados do canal de recepção
//! (`re/vendor/bundle.pretty.js:45204`, `:45328`, `:45408`).
//!
//! ## Por que não usar `protocol-variants` aqui
//!
//! A variante `dongle-ch585` (`crates/protocol-variants/src/data.rs:635`)
//! descreve a tabela `FEA_CMD_*` que o *dongle* expõe para tela/LED — 12 nomes
//! (`data.rs:642-654`), nenhum deles DPI ou report rate. Os comandos de mouse
//! vêm de `Gk`/`Kk`, que o extrator de opcodes do app v4 não vê (eles só
//! existem no bundle do hub). O que as duas fontes concordam está checado em
//! teste: os três opcodes de LED do receptor (`SET_LEDPARAM`=25,
//! `SET_RESERT`=26, `GET_LEDPARAM`=153).

/// Opcode de um comando CH585 (byte 0 do frame).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Opcode {
    /// `Gk.SET_PROFILE` — `re/vendor/bundle.pretty.js:73819`.
    SetProfile = 0x02,
    /// `Gk.SET_MACRO` — `re/vendor/bundle.pretty.js:73819`. É também o
    /// `setMacro: 3` passado ao protocolo de macro em
    /// `re/vendor/bundle.pretty.js:76017`.
    SetMacro = 0x03,
    /// `Gk.SET_POLLING_RATE` — `re/vendor/bundle.pretty.js:73819`.
    SetPollingRate = 0x08,
    /// `Gk.RESET_MOUSE` — `re/vendor/bundle.pretty.js:73819`.
    ResetMouse = 0x0E,
    /// `Gk.SET_SENSOR_DPI` — `re/vendor/bundle.pretty.js:73819`.
    SetSensorDpi = 0x10,
    /// `Gk.SET_LED_PARAM` — `re/vendor/bundle.pretty.js:73819`. Só o número é
    /// conhecido; o leiaute do payload não.
    SetLedParam = 0x17,
    /// `Gk.SET_RECEIVER_LED` — `re/vendor/bundle.pretty.js:73819`. No dongle
    /// aparece como `FEA_CMD_SET_LEDPARAM`=25 (`protocol-variants`,
    /// `data.rs:650`). Payload desconhecido.
    SetReceiverLed = 0x19,
    /// `Gk.RESET_RECEIVER_LED` — `re/vendor/bundle.pretty.js:73819`. No dongle
    /// é `FEA_CMD_SET_RESERT`=26 (`protocol-variants`, `data.rs:653`).
    ResetReceiverLed = 0x1A,
    /// `Gk.ENTER_BOOTLOADER` — `re/vendor/bundle.pretty.js:73820`, usado com a
    /// mágica `55 AA 55 AA` em `re/vendor/bundle.pretty.js:75241`.
    EnterBootloader = 0x7F,
    /// `Kk.GET_PROFILE` — `re/vendor/bundle.pretty.js:73822`.
    GetProfile = 0x82,
    /// `Kk.GET_MACRO` — `re/vendor/bundle.pretty.js:73822`; é o `getMacro: 131`
    /// de `re/vendor/bundle.pretty.js:76018`.
    GetMacro = 0x83,
    /// `Kk.GET_POLLING_RATE` — `re/vendor/bundle.pretty.js:73822`.
    GetPollingRate = 0x88,
    /// `Kk.GET_BATTERY` — `re/vendor/bundle.pretty.js:73822`. Atenção: existe
    /// um `Yk.GET_BATTERY = 131` na tabela antiga (`bundle.pretty.js:73842`)
    /// que o caminho v2 **não** usa.
    GetBattery = 0x8A,
    /// `Kk.GET_VERSION_ID` — `re/vendor/bundle.pretty.js:73822`. Devolve
    /// device id, modo, tipo e contagem de campos.
    GetVersionId = 0x8F,
    /// `Kk.GET_SENSOR_DPI` — `re/vendor/bundle.pretty.js:73822`.
    GetSensorDpi = 0x90,
    /// `Kk.GET_LED_PARAM` — `re/vendor/bundle.pretty.js:73822`. Payload
    /// desconhecido.
    GetLedParam = 0x97,
    /// `Kk.GET_RECEIVER_LED` — `re/vendor/bundle.pretty.js:73822`. No dongle é
    /// `FEA_CMD_GET_LEDPARAM`=153 (`protocol-variants`, `data.rs:645`).
    GetReceiverLed = 0x99,
    /// Travamento de alvo do dongle: `[0xF6, target]` —
    /// `re/vendor/bundle.pretty.js:45408` (`ensureTargetLocked`).
    LockTarget = 0xF6,
    /// Poll do frame de status do dongle: `[0xF7]` —
    /// `re/vendor/bundle.pretty.js:45204`.
    PollStatus = 0xF7,
    /// Busca da resposta pendente: `[0xFC]` —
    /// `re/vendor/bundle.pretty.js:45328`.
    FetchResponse = 0xFC,
}

impl Opcode {
    /// Valor no byte 0.
    pub const fn wire(self) -> u8 {
        self as u8
    }

    /// Opcode a partir do byte 0, se conhecido.
    pub const fn from_wire(value: u8) -> Option<Opcode> {
        Some(match value {
            0x02 => Opcode::SetProfile,
            0x03 => Opcode::SetMacro,
            0x08 => Opcode::SetPollingRate,
            0x0E => Opcode::ResetMouse,
            0x10 => Opcode::SetSensorDpi,
            0x17 => Opcode::SetLedParam,
            0x19 => Opcode::SetReceiverLed,
            0x1A => Opcode::ResetReceiverLed,
            0x7F => Opcode::EnterBootloader,
            0x82 => Opcode::GetProfile,
            0x83 => Opcode::GetMacro,
            0x88 => Opcode::GetPollingRate,
            0x8A => Opcode::GetBattery,
            0x8F => Opcode::GetVersionId,
            0x90 => Opcode::GetSensorDpi,
            0x97 => Opcode::GetLedParam,
            0x99 => Opcode::GetReceiverLed,
            0xF6 => Opcode::LockTarget,
            0xF7 => Opcode::PollStatus,
            0xFC => Opcode::FetchResponse,
            _ => return None,
        })
    }

    /// Nome do membro na tabela do vendor (`SET_SENSOR_DPI`, ...). Os três
    /// opcodes de transporte devolvem o rótulo usado no log do canal.
    pub const fn vendor_name(self) -> &'static str {
        match self {
            Opcode::SetProfile => "SET_PROFILE",
            Opcode::SetMacro => "SET_MACRO",
            Opcode::SetPollingRate => "SET_POLLING_RATE",
            Opcode::ResetMouse => "RESET_MOUSE",
            Opcode::SetSensorDpi => "SET_SENSOR_DPI",
            Opcode::SetLedParam => "SET_LED_PARAM",
            Opcode::SetReceiverLed => "SET_RECEIVER_LED",
            Opcode::ResetReceiverLed => "RESET_RECEIVER_LED",
            Opcode::EnterBootloader => "ENTER_BOOTLOADER",
            Opcode::GetProfile => "GET_PROFILE",
            Opcode::GetMacro => "GET_MACRO",
            Opcode::GetPollingRate => "GET_POLLING_RATE",
            Opcode::GetBattery => "GET_BATTERY",
            Opcode::GetVersionId => "GET_VERSION_ID",
            Opcode::GetSensorDpi => "GET_SENSOR_DPI",
            Opcode::GetLedParam => "GET_LED_PARAM",
            Opcode::GetReceiverLed => "GET_RECEIVER_LED",
            Opcode::LockTarget => "F6 (target lock)",
            Opcode::PollStatus => "F7 (status poll)",
            Opcode::FetchResponse => "FC (fetch response)",
        }
    }

    /// `Gk`, `Kk` ou `"transport"` — de onde o número foi lido.
    pub const fn vendor_table(self) -> &'static str {
        match self {
            Opcode::SetProfile
            | Opcode::SetMacro
            | Opcode::SetPollingRate
            | Opcode::ResetMouse
            | Opcode::SetSensorDpi
            | Opcode::SetLedParam
            | Opcode::SetReceiverLed
            | Opcode::ResetReceiverLed
            | Opcode::EnterBootloader => "Gk",
            Opcode::GetProfile
            | Opcode::GetMacro
            | Opcode::GetPollingRate
            | Opcode::GetBattery
            | Opcode::GetVersionId
            | Opcode::GetSensorDpi
            | Opcode::GetLedParam
            | Opcode::GetReceiverLed => "Kk",
            Opcode::LockTarget | Opcode::PollStatus | Opcode::FetchResponse => "transport",
        }
    }

    /// `true` para os comandos que devolvem payload (o vendor os enfileira com
    /// `waitForResponse: !0`).
    pub const fn expects_response(self) -> bool {
        matches!(
            self,
            Opcode::GetProfile
                | Opcode::GetMacro
                | Opcode::GetPollingRate
                | Opcode::GetBattery
                | Opcode::GetVersionId
                | Opcode::GetSensorDpi
                | Opcode::PollStatus
        )
    }
}
