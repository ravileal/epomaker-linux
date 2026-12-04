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
    /// `Gk.SET_BUTTON` — `re/vendor/bundle.pretty.js:73819`. Grava a função de
    /// **uma** tecla: `[0x00, keyNo, 0×6, k0, k1, k2, k3]`
    /// (`setButton`, `:75313`).
    SetButton = 0x00,
    /// `Gk.SET_ALL_BUTTONS` — `:73819`. Existe na tabela, mas o caminho do
    /// mouse **nunca** o usa: `setAllButtons` faz um `setButton` por tecla
    /// (`:75487-75506`). Ver [`crate::buttons::reset_all`].
    SetAllButtons = 0x01,
    /// `Gk.SET_PROFILE` — `re/vendor/bundle.pretty.js:73819`.
    SetProfile = 0x02,
    /// `Gk.SET_MACRO` — `re/vendor/bundle.pretty.js:73819`. É também o
    /// `setMacro: 3` passado ao protocolo de macro em
    /// `re/vendor/bundle.pretty.js:76017`.
    SetMacro = 0x03,
    /// `Gk.SET_DEBOUNCE` — `:73819`. `[0x04, ms]` (`sendByte`, `:75696-75699`).
    SetDebounce = 0x04,
    /// `Gk.SET_WHEEL_RELEASE_TIME` — `:73819`. `[0x05, ms]` com 1..=255
    /// (`setWheelButtonReleaseTime`, `:75705-75707`). É a "emulação de roda"
    /// (`滚轮模拟`): o campo se chama `wheelSimulateMs` na camada v2-real.
    SetWheelReleaseTime = 0x05,
    /// `Gk.SET_POLLING_RATE` — `re/vendor/bundle.pretty.js:73819`.
    SetPollingRate = 0x08,
    /// `Gk.RESET_MOUSE` — `re/vendor/bundle.pretty.js:73819`.
    ResetMouse = 0x0E,
    /// `Gk.SET_DOWNCOUNT` — `:73819`. `[0x0B, segundos]`, o "Always Fire" do
    /// EM5 PRO: `setDownCount` limita a 1..=255 (`:75768-75770`) e a UI lê o
    /// mesmo byte como `seconds` (`getDownCount`, `:75763`).
    SetDowncount = 0x0B,
    /// `Gk.SET_KEY_RESPONSE` — `:73819`. `[0x0C, modo]` com 1 = Extreme e
    /// 0 = Stable (`setKeyResponseMode`, `:75777-75779`).
    SetKeyResponse = 0x0C,
    /// `Set_24G真8K` — `960b540a.js:1@883` (tabela `Set_24G真8K=13`).
    /// `[0x0D, 1|0]` (`set24G真8K`, `960b540a.js:1@11054`).
    ///
    /// Liga o **8K real** no 2.4 GHz, que é outro bit: `SET_ALL_PARAMS_0`
    /// (`0x1F`) não o carrega — o laço de `setAllParams0` só escreve os bytes 8
    /// a 27 e o 40, e não há 8K verdadeiro entre eles. Esta é a única origem
    /// do bit.
    Set24gTrue8k = 0x0D,
    /// `Gk.SET_SENSOR_DPI` — `re/vendor/bundle.pretty.js:73819`.
    SetSensorDpi = 0x10,
    /// `Gk.SET_LIFT_CUTOFF` — `:73819`. `[0x11, índice]` com índice 0..=2
    /// (`setLiftCutoff` valida `[0,1,2].includes(e)` — `:76178-76184`); o mm
    /// de cada índice vem de `liftCutoffLevels` do sensor (`:48784-48790`).
    SetLiftCutoff = 0x11,
    /// `Gk.SET_LINE_CORRECTION` — `:73819`. `[0x12, 1|0]` (`sendBool`,
    /// `:75834-75835`).
    SetLineCorrection = 0x12,
    /// `Gk.SET_RIPPLE_CONTROL` — `:73819`. `[0x13, 1|0]` (`:75840-75841`).
    SetRippleControl = 0x13,
    /// `Gk.SET_MOTION_SYNC` — `:73819`. `[0x14, 1|0]` (`:76188-76190`).
    SetMotionSync = 0x14,
    /// `Gk.SET_FPS_20000` — `:73819`. `[0x15, 1|0]` (`:76194-76196`). No EM5
    /// PRO a UI chama este mesmo bit de **Kill Mode**
    /// (`performancePresentation.fps20K.labelKey = mouse.em5Pro.killMode`,
    /// `:73750-73757`).
    SetFps20000 = 0x15,
    /// `Gk.SET_LED_PARAM` — `re/vendor/bundle.pretty.js:73819`. Só o número é
    /// conhecido; o leiaute do payload não.
    SetLedParam = 0x17,
    /// `Gk.SET_ANGLE_TUNE` — `:73819`. `[0x18, byte assinado em complemento de
    /// dois]`, aceito em −90..=90 (`setAngleTune`, `:76215-76223`).
    SetAngleTune = 0x18,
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
    /// `Kk.GET_BUTTON` — `:73822`. Existe na tabela e **não tem chamador** em
    /// nenhum chunk: `getButton(profile, keyNo)` da classe `NA` começa com
    /// `await this.getAllButtons(e)` e devolve `buttons[keyNo]`
    /// (`:75347-75362`). Por isso o caminho de leitura de uma tecla em
    /// [`crate::buttons::query_one`] monta `0x81`, não `0x80` — um builder de
    /// `0x80` emitiria um comando que o próprio vendor não envia.
    GetButton = 0x80,
    /// `Kk.GET_ALL_BUTTONS` — `:73822`. `[0x81, profile, 1]` (`:75447-75449`) e
    /// a resposta carrega 16 teclas de 4 bytes a partir do índice 0.
    GetAllButtons = 0x81,
    /// `Kk.GET_PROFILE` — `re/vendor/bundle.pretty.js:73822`.
    GetProfile = 0x82,
    /// `Kk.GET_MACRO` — `re/vendor/bundle.pretty.js:73822`; é o `getMacro: 131`
    /// de `re/vendor/bundle.pretty.js:76018`.
    GetMacro = 0x83,
    /// `Kk.GET_DEBOUNCE` — `:73822`; resposta: byte 1 = ms (`queryByte`,
    /// `:75691-75695`).
    GetDebounce = 0x84,
    /// `Kk.GET_WHEEL_RELEASE_TIME` — `:73822`; resposta: byte 1 = ms
    /// (`:75700`).
    GetWheelReleaseTime = 0x85,
    /// `Kk.GET_POLLING_RATE` — `re/vendor/bundle.pretty.js:73822`.
    GetPollingRate = 0x88,
    /// `Kk.GET_BATTERY` — `re/vendor/bundle.pretty.js:73822`. Atenção: existe
    /// um `Yk.GET_BATTERY = 131` na tabela antiga (`bundle.pretty.js:73842`)
    /// que o caminho v2 **não** usa.
    GetBattery = 0x8A,
    /// `Kk.GET_DOWNCOUNT` — `:73822`; resposta: byte 1 = segundos (`:75763`).
    GetDowncount = 0x8B,
    /// `Kk.GET_KEY_RESPONSE` — `:73822`; resposta: byte 1 = modo
    /// (`:75772-75774`).
    GetKeyResponse = 0x8C,
    /// `Get_24G真8K` — `960b540a.js:1@485` (tabela `Get_24G真8K=141`).
    /// `[0x8D]`; a resposta traz `[1] = 1|0` (`get24G真8K`,
    /// `960b540a.js:1@11443`, `t[1]===1`).
    Get24gTrue8k = 0x8D,
    /// `Kk.GET_VERSION_ID` — `re/vendor/bundle.pretty.js:73822`. Devolve
    /// device id, modo, tipo e contagem de campos.
    GetVersionId = 0x8F,
    /// `Kk.GET_SENSOR_DPI` — `re/vendor/bundle.pretty.js:73822`.
    GetSensorDpi = 0x90,
    /// `Kk.GET_LIFT_CUTOFF` — `:73822`; resposta: byte 1 = índice do LOD
    /// (`query(145, 'level')`, `:76175-76177`).
    GetLiftCutoff = 0x91,
    /// `Kk.GET_LINE_CORRECTION` — `:73822`; resposta: byte 1 ≠ 0 = ligado
    /// (`queryBool`, `:75865-75870`).
    GetLineCorrection = 0x92,
    /// `Kk.GET_RIPPLE_CONTROL` — `:73822`; resposta: byte 1 ≠ 0 = ligado.
    GetRippleControl = 0x93,
    /// `Kk.GET_MOTION_SYNC` — `:73822`; resposta: byte 1 ≠ 0 = ligado
    /// (`:76185-76187`).
    GetMotionSync = 0x94,
    /// `Kk.GET_FPS_20000` — `:73822`; resposta: byte 1 ≠ 0 = ligado
    /// (`:76191-76193`).
    GetFps20000 = 0x95,
    /// `Kk.GET_LED_PARAM` — `re/vendor/bundle.pretty.js:73822`. Payload
    /// desconhecido.
    GetLedParam = 0x97,
    /// `Kk.GET_ANGLE_TUNE` — `:73822`; resposta: byte 1 = ângulo em
    /// complemento de dois (`query(152, 'encoded')`, `:76197-76202`).
    GetAngleTune = 0x98,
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
            0x00 => Opcode::SetButton,
            0x01 => Opcode::SetAllButtons,
            0x02 => Opcode::SetProfile,
            0x03 => Opcode::SetMacro,
            0x04 => Opcode::SetDebounce,
            0x05 => Opcode::SetWheelReleaseTime,
            0x08 => Opcode::SetPollingRate,
            0x0B => Opcode::SetDowncount,
            0x0C => Opcode::SetKeyResponse,
            0x0D => Opcode::Set24gTrue8k,
            0x0E => Opcode::ResetMouse,
            0x10 => Opcode::SetSensorDpi,
            0x11 => Opcode::SetLiftCutoff,
            0x12 => Opcode::SetLineCorrection,
            0x13 => Opcode::SetRippleControl,
            0x14 => Opcode::SetMotionSync,
            0x15 => Opcode::SetFps20000,
            0x17 => Opcode::SetLedParam,
            0x18 => Opcode::SetAngleTune,
            0x19 => Opcode::SetReceiverLed,
            0x1A => Opcode::ResetReceiverLed,
            0x7F => Opcode::EnterBootloader,
            0x80 => Opcode::GetButton,
            0x81 => Opcode::GetAllButtons,
            0x82 => Opcode::GetProfile,
            0x83 => Opcode::GetMacro,
            0x84 => Opcode::GetDebounce,
            0x85 => Opcode::GetWheelReleaseTime,
            0x88 => Opcode::GetPollingRate,
            0x8A => Opcode::GetBattery,
            0x8B => Opcode::GetDowncount,
            0x8C => Opcode::GetKeyResponse,
            0x8D => Opcode::Get24gTrue8k,
            0x8F => Opcode::GetVersionId,
            0x90 => Opcode::GetSensorDpi,
            0x91 => Opcode::GetLiftCutoff,
            0x92 => Opcode::GetLineCorrection,
            0x93 => Opcode::GetRippleControl,
            0x94 => Opcode::GetMotionSync,
            0x95 => Opcode::GetFps20000,
            0x97 => Opcode::GetLedParam,
            0x98 => Opcode::GetAngleTune,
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
            Opcode::SetButton => "SET_BUTTON",
            Opcode::SetAllButtons => "SET_ALL_BUTTONS",
            Opcode::SetProfile => "SET_PROFILE",
            Opcode::SetMacro => "SET_MACRO",
            Opcode::SetDebounce => "SET_DEBOUNCE",
            Opcode::SetWheelReleaseTime => "SET_WHEEL_RELEASE_TIME",
            Opcode::SetPollingRate => "SET_POLLING_RATE",
            Opcode::SetDowncount => "SET_DOWNCOUNT",
            Opcode::SetKeyResponse => "SET_KEY_RESPONSE",
            Opcode::Set24gTrue8k => "SET_24G_TRUE_8K",
            Opcode::ResetMouse => "RESET_MOUSE",
            Opcode::SetSensorDpi => "SET_SENSOR_DPI",
            Opcode::SetLiftCutoff => "SET_LIFT_CUTOFF",
            Opcode::SetLineCorrection => "SET_LINE_CORRECTION",
            Opcode::SetRippleControl => "SET_RIPPLE_CONTROL",
            Opcode::SetMotionSync => "SET_MOTION_SYNC",
            Opcode::SetFps20000 => "SET_FPS_20000",
            Opcode::SetLedParam => "SET_LED_PARAM",
            Opcode::SetAngleTune => "SET_ANGLE_TUNE",
            Opcode::SetReceiverLed => "SET_RECEIVER_LED",
            Opcode::ResetReceiverLed => "RESET_RECEIVER_LED",
            Opcode::EnterBootloader => "ENTER_BOOTLOADER",
            Opcode::GetButton => "GET_BUTTON",
            Opcode::GetAllButtons => "GET_ALL_BUTTONS",
            Opcode::GetProfile => "GET_PROFILE",
            Opcode::GetMacro => "GET_MACRO",
            Opcode::GetDebounce => "GET_DEBOUNCE",
            Opcode::GetWheelReleaseTime => "GET_WHEEL_RELEASE_TIME",
            Opcode::GetPollingRate => "GET_POLLING_RATE",
            Opcode::GetBattery => "GET_BATTERY",
            Opcode::GetDowncount => "GET_DOWNCOUNT",
            Opcode::GetKeyResponse => "GET_KEY_RESPONSE",
            Opcode::Get24gTrue8k => "GET_24G_TRUE_8K",
            Opcode::GetVersionId => "GET_VERSION_ID",
            Opcode::GetSensorDpi => "GET_SENSOR_DPI",
            Opcode::GetLiftCutoff => "GET_LIFT_CUTOFF",
            Opcode::GetLineCorrection => "GET_LINE_CORRECTION",
            Opcode::GetRippleControl => "GET_RIPPLE_CONTROL",
            Opcode::GetMotionSync => "GET_MOTION_SYNC",
            Opcode::GetFps20000 => "GET_FPS_20000",
            Opcode::GetLedParam => "GET_LED_PARAM",
            Opcode::GetAngleTune => "GET_ANGLE_TUNE",
            Opcode::GetReceiverLed => "GET_RECEIVER_LED",
            Opcode::LockTarget => "F6 (target lock)",
            Opcode::PollStatus => "F7 (status poll)",
            Opcode::FetchResponse => "FC (fetch response)",
        }
    }

    /// `Gk`, `Kk` ou `"transport"` — de onde o número foi lido.
    pub const fn vendor_table(self) -> &'static str {
        match self {
            Opcode::SetButton
            | Opcode::SetAllButtons
            | Opcode::SetProfile
            | Opcode::SetMacro
            | Opcode::SetDebounce
            | Opcode::SetWheelReleaseTime
            | Opcode::SetPollingRate
            | Opcode::SetDowncount
            | Opcode::SetKeyResponse
            | Opcode::Set24gTrue8k
            | Opcode::ResetMouse
            | Opcode::SetSensorDpi
            | Opcode::SetLiftCutoff
            | Opcode::SetLineCorrection
            | Opcode::SetRippleControl
            | Opcode::SetMotionSync
            | Opcode::SetFps20000
            | Opcode::SetLedParam
            | Opcode::SetAngleTune
            | Opcode::SetReceiverLed
            | Opcode::ResetReceiverLed
            | Opcode::EnterBootloader => "Gk",
            Opcode::GetButton
            | Opcode::GetAllButtons
            | Opcode::GetProfile
            | Opcode::GetMacro
            | Opcode::GetDebounce
            | Opcode::GetWheelReleaseTime
            | Opcode::GetPollingRate
            | Opcode::GetBattery
            | Opcode::GetDowncount
            | Opcode::GetKeyResponse
            | Opcode::Get24gTrue8k
            | Opcode::GetVersionId
            | Opcode::GetSensorDpi
            | Opcode::GetLiftCutoff
            | Opcode::GetLineCorrection
            | Opcode::GetRippleControl
            | Opcode::GetMotionSync
            | Opcode::GetFps20000
            | Opcode::GetLedParam
            | Opcode::GetAngleTune
            | Opcode::GetReceiverLed => "Kk",
            Opcode::LockTarget | Opcode::PollStatus | Opcode::FetchResponse => "transport",
        }
    }

    /// `true` para os comandos que devolvem payload (o vendor os enfileira com
    /// `waitForResponse: !0`).
    pub const fn expects_response(self) -> bool {
        matches!(
            self,
            Opcode::GetButton
                | Opcode::GetAllButtons
                | Opcode::GetProfile
                | Opcode::GetMacro
                | Opcode::GetDebounce
                | Opcode::GetWheelReleaseTime
                | Opcode::GetPollingRate
                | Opcode::GetBattery
                | Opcode::GetDowncount
                | Opcode::GetKeyResponse
                | Opcode::Get24gTrue8k
                | Opcode::GetVersionId
                | Opcode::GetSensorDpi
                | Opcode::GetLiftCutoff
                | Opcode::GetLineCorrection
                | Opcode::GetRippleControl
                | Opcode::GetMotionSync
                | Opcode::GetFps20000
                | Opcode::GetAngleTune
                | Opcode::PollStatus
        )
    }
}
