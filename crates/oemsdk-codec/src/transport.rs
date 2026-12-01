//! A fronteira com o hardware: um trait de dois verbos, e o protocolo em cima
//! dele.
//!
//! O vendor usa *output report* de report ID 8 com 16 bytes
//! (`sendReport(8, new Uint8Array(e))` — `re/vendor/bundle.pretty.js:76827`) e
//! escuta *input report* de report ID 8 (`:76928`). Esses dois verbos são o
//! trait inteiro — nada de `hidapi` aqui.
//!
//! ## Dispositivo direto versus atrás do dongle
//!
//! Não existe campo de "alvo" no frame: o mesmo frame de 16 bytes vai para o
//! mouse no cabo ou para o receptor 2.4G, e quem decide é **qual interface HID**
//! o chamador abriu. Os registros de modelo do vendor fixam isso com
//! `usagePage`/`usage` diferentes:
//!
//! * Nex Pro com cabo: `usagePage: 65285` (0xFF05), `usage: 0`
//!   (`:80066`).
//! * Nex Pro atrás do dongle: `usagePage: 65282` (0xFF02), `usage: 2`
//!   (`:80081`).
//!
//! O pareamento da interface com o registro é por `model.usagePage === t &&
//! model.usage === n` (`:21525`). Quem abre o HID escolhe o `usage_page`; o
//! codec só sabe que está falando com *alguma* interface daquele VID/PID.
//!
//! Comandos que só o receptor responde (`GetDongleVersion`, `SetDongleRGB`,
//! `GetDongleRGB`, `SetLongRange`, `GetLongRange`, `DongleEnterPair`,
//! `GetPairState`) continuam sendo frames normais; o vendor os chama pelo mesmo
//! `sendCommand`. A diferença de comportamento observável é que, com o receptor
//! ativo e o mouse dormindo, o vendor **curto-circuita** todo comando que não
//! esteja na lista branca `sj` (`:76733`). Aqui isso é política do chamador:
//! este crate não guarda cache de estado.

use crate::buttons::Button;
use crate::dpi::{self, Color, Sensor, Slot};
use crate::error::Error;
use crate::frame::{Frame, Request, Response};
use crate::lighting::{DpiLight, DongleRgb};
use crate::opcodes::Cmd;
use crate::rate::{mirrored_bytes, Rate};
use crate::regs;
use crate::status::{
    self, Battery, Identity, Online, Pairing, Profile, StatusPush, Version,
};
use crate::tuning::{self, SensorMode};

/// Um canal de 16 bytes nos dois sentidos (report ID 8 no vendor).
///
/// Implementações reais ficam fora deste crate (HID do sistema, um dongle TCP
/// de teste, um gravador de fixtures); o codec só conhece estes dois verbos.
pub trait Transport {
    /// Envia um frame de 16 bytes (output report 8).
    fn send(&mut self, frame: &Frame) -> Result<(), Error>;

    /// Lê o próximo frame de 16 bytes (input report 8).
    fn recv(&mut self) -> Result<Frame, Error>;
}

/// Fala o protocolo OEM SDK sobre um [`Transport`].
pub struct Device<T: Transport> {
    transport: T,
    sensor: Sensor,
}

impl<T: Transport> Device<T> {
    /// Mouse com o sensor do Nex Pro (`sensorType: 'PAW3395'`, `:77453`).
    pub fn new(transport: T) -> Device<T> {
        Device {
            transport,
            sensor: Sensor::Paw3395,
        }
    }

    /// Troca a tabela de DPI (o vendor escolhe por `mouseConfig.sensorType`).
    pub fn with_sensor(mut self, sensor: Sensor) -> Device<T> {
        self.sensor = sensor;
        self
    }

    /// Sensor em uso.
    pub fn sensor(&self) -> Sensor {
        self.sensor
    }

    /// Transporte de baixo.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Transporte de baixo, mutável.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Consome o `Device` devolvendo o transporte.
    pub fn into_transport(self) -> T {
        self.transport
    }

    /// Envia o pedido e espera a resposta com o eco do comando conferido —
    /// exatamente o que `sendCommand(frame, true, 0)` faz em todo ponto de uso
    /// do vendor (`:76783`, chamado sempre com o segundo argumento `!0`).
    pub fn query(&mut self, request: Request) -> Result<Response, Error> {
        let frame = request.encode()?;
        self.transport.send(&frame)?;
        let reply = self.transport.recv()?;
        Response::parse_echo(&reply, request.cmd)
    }

    /// Envia sem esperar resposta (só para comandos cujo eco não interessa).
    pub fn send_only(&mut self, request: Request) -> Result<(), Error> {
        let frame = request.encode()?;
        self.transport.send(&frame)
    }

    // ---- flash ----------------------------------------------------------

    /// `readPage(addr, len)` (`:77602`): `len` de 1 a 10, `addr + len` dentro
    /// dos 256 bytes de configuração, payload do pedido com `len` zeros.
    pub fn read_page(&mut self, addr: u16, len: usize) -> Result<Vec<u8>, Error> {
        if len == 0 || len > crate::frame::MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                got: len,
                max: crate::frame::MAX_PAYLOAD,
            });
        }
        if addr as usize + len > regs::CONFIG_SPACE {
            return Err(Error::AddrOutOfRange { addr, len });
        }
        let request = Request::with_payload(Cmd::ReadFlashData, addr, vec![0u8; len]);
        let response = self.query(request)?;
        if response.addr != addr || response.len as usize != len {
            return Err(Error::AddrMismatch {
                expected: addr,
                found: response.addr,
            });
        }
        Ok(response.payload)
    }

    /// `writePage(addr, bytes)` (`:77633`): 1 a 10 bytes por frame.
    pub fn write_page(&mut self, addr: u16, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() || bytes.len() > crate::frame::MAX_PAYLOAD {
            return Err(Error::PayloadTooLong {
                got: bytes.len(),
                max: crate::frame::MAX_PAYLOAD,
            });
        }
        if addr as usize + bytes.len() > regs::CONFIG_SPACE {
            return Err(Error::AddrOutOfRange {
                addr,
                len: bytes.len(),
            });
        }
        self.query(Request::with_payload(Cmd::WriteFlashData, addr, bytes))?;
        Ok(())
    }

    /// `writeByteMirrored(reg, value)` (`:77645`): grava `[valor, 85 - valor]`.
    pub fn write_byte_mirrored(&mut self, reg: u16, value: u8) -> Result<(), Error> {
        self.write_page(reg, &mirrored_bytes(value))
    }

    /// Um byte de registrador. O vendor lê do cache de 256 bytes preenchido por
    /// `loadAllFlash` (`:77650`); aqui é uma leitura de 1 byte, que é o mesmo
    /// comando (`ReadFlashData`) com `len = 1`.
    pub fn read_byte(&mut self, reg: u16) -> Result<u8, Error> {
        Ok(self.read_page(reg, 1)?[0])
    }

    /// `readRange(addr, len)` (`:77675`): em blocos de 10 bytes, sem o limite de
    /// 256 (os blocos de atalho começam em 256 e os macros em 768).
    pub fn read_range(&mut self, addr: u16, len: usize) -> Result<Vec<u8>, Error> {
        if addr as usize + len > u16::MAX as usize {
            return Err(Error::AddrOverflow { addr, len });
        }
        let mut out = Vec::with_capacity(len);
        let mut done = 0usize;
        while done < len {
            let chunk = (len - done).min(crate::frame::MAX_PAYLOAD);
            let page = self.read_page_range(addr + done as u16, chunk)?;
            out.extend_from_slice(&page);
            done += chunk;
        }
        Ok(out)
    }

    /// `writeRange(addr, bytes)` (`:77701`): em blocos de 10 bytes.
    pub fn write_range(&mut self, addr: u16, bytes: &[u8]) -> Result<(), Error> {
        if addr as usize + bytes.len() > u16::MAX as usize {
            return Err(Error::AddrOverflow {
                addr,
                len: bytes.len(),
            });
        }
        let mut done = 0usize;
        while done < bytes.len() {
            let chunk = (bytes.len() - done).min(crate::frame::MAX_PAYLOAD);
            self.write_page_any(addr + done as u16, &bytes[done..done + chunk])?;
            done += chunk;
        }
        Ok(())
    }

    /// Uma página de leitura sem o limite de 256 (usada por [`Device::read_range`]).
    fn read_page_range(&mut self, addr: u16, len: usize) -> Result<Vec<u8>, Error> {
        let request = Request::with_payload(Cmd::ReadFlashData, addr, vec![0u8; len]);
        let response = self.query(request)?;
        if response.addr != addr {
            return Err(Error::AddrMismatch {
                expected: addr,
                found: response.addr,
            });
        }
        Ok(response.payload)
    }

    /// Uma página de escrita sem o limite de 256.
    fn write_page_any(&mut self, addr: u16, bytes: &[u8]) -> Result<(), Error> {
        self.query(Request::with_payload(Cmd::WriteFlashData, addr, bytes))?;
        Ok(())
    }

    // ---- estado ---------------------------------------------------------

    /// `DeviceOnLine` (`:79883`).
    pub fn online(&mut self) -> Result<Online, Error> {
        let response = self.query(Request::new(Cmd::DeviceOnLine))?;
        Online::parse(&response)
    }

    /// `BatteryLevel` (`:78691`).
    pub fn battery(&mut self) -> Result<Battery, Error> {
        let response = self.query(Request::new(Cmd::BatteryLevel))?;
        Battery::parse(&response)
    }

    /// `EncryptionData` com 8 bytes aleatórios (`readEncryptionData`, `:79819`).
    pub fn identity(&mut self, nonce: [u8; 8]) -> Result<Identity, Error> {
        // O vendor preenche o payload com `crypto.getRandomValues` ou
        // `Math.random` (`:79821`); aqui o chamador traz os 8 bytes, porque
        // este crate não depende de fonte de aleatoriedade.
        let response = self.query(Request::with_payload(Cmd::EncryptionData, 0, nonce))?;
        Identity::parse(&response)
    }

    /// `ReadVersionID` (`:79832`).
    pub fn firmware(&mut self) -> Result<Version, Error> {
        let response = self.query(Request::new(Cmd::ReadVersionID))?;
        Version::parse(&response)
    }

    /// `GetDongleVersion` (`:79844`).
    ///
    /// O vendor tem um caso especial: byte 1 da resposta == 1 significa
    /// "dongle 1.0" e ele nem lê major/minor (`:79849`).
    pub fn dongle_version(&mut self) -> Result<Version, Error> {
        let response = self.query(Request::new(Cmd::GetDongleVersion))?;
        if response.status == 1 {
            return Ok(Version { major: 1, minor: 0 });
        }
        Version::parse(&response)
    }

    /// `GetCurrentConfig` (`:78596`).
    pub fn profile(&mut self) -> Result<Profile, Error> {
        let response = self.query(Request::new(Cmd::GetCurrentConfig))?;
        Profile::parse(&response)
    }

    /// `SetCurrentConfig` (`:78541`) com perfil 0..=3.
    pub fn set_profile(&mut self, profile: u8) -> Result<(), Error> {
        if profile >= regs::PROFILES {
            return Err(Error::ProfileOutOfRange(profile));
        }
        self.query(Request::with_payload(
            Cmd::SetCurrentConfig,
            0,
            [profile],
        ))?;
        Ok(())
    }

    /// `ClearSetting` (`resetMouse`, `:78615`).
    pub fn reset(&mut self) -> Result<(), Error> {
        self.query(Request::new(Cmd::ClearSetting))?;
        Ok(())
    }

    /// `DongleEnterPair` com o `cid` lido de `EncryptionData` (`enterPair`,
    /// `:78712`).
    ///
    /// O vendor **não** usa o montador normal aqui: ele escreve
    /// `n[0] = DongleEnterPair`, `n[4] = 2` e `n[7] = cid`, isto é, declara um
    /// payload de 2 bytes nos índices 5 e 6 e grava o `cid` no índice 7, dois
    /// bytes depois do fim do payload declarado. Reproduzimos o frame literal
    /// (`05 00 00 00 02 00 00 <cid> …`), e não a forma "canônica", porque é
    /// esse o frame que o app manda e o dongle aceita.
    pub fn enter_pair(&mut self, cid: u8) -> Result<(), Error> {
        let mut frame = [0u8; crate::frame::FRAME_LEN];
        frame[0] = Cmd::DongleEnterPair.as_u8();
        frame[4] = 2;
        frame[7] = cid;
        let frame = crate::frame::seal(frame);
        self.transport.send(&frame)?;
        let reply = self.transport.recv()?;
        Response::parse_echo(&reply, Cmd::DongleEnterPair)?;
        Ok(())
    }

    /// `GetPairState` (`:78737`).
    pub fn pair_state(&mut self) -> Result<Pairing, Error> {
        let response = self.query(Request::new(Cmd::GetPairState))?;
        Pairing::parse(&response)
    }

    /// `GetLongRange` (`:78774`).
    pub fn long_range(&mut self) -> Result<bool, Error> {
        let response = self.query(Request::new(Cmd::GetLongRange))?;
        status::parse_long_range(&response)
    }

    /// `SetLongRange` (`:78797`): payload de 10 bytes, byte 0 = ligado.
    pub fn set_long_range(&mut self, enabled: bool) -> Result<(), Error> {
        let mut payload = [0u8; 10];
        payload[0] = tuning::bool_byte(enabled);
        self.query(Request::with_payload(Cmd::SetLongRange, 0, payload))?;
        Ok(())
    }

    /// `GetDongleRGB` (`:78814`): só o modo, no byte 5.
    pub fn dongle_led_mode(&mut self) -> Result<u8, Error> {
        let response = self.query(Request::new(Cmd::GetDongleRgb))?;
        status::parse_dongle_led_mode(&response)
    }

    /// `SetDongleRGB` (`:78833`) com o payload que o vendor monta: modo e as
    /// três triplas em vermelho.
    pub fn set_dongle_led_mode(&mut self, mode: u8) -> Result<(), Error> {
        let payload = DongleRgb::vendor_default(mode).payload();
        self.query(Request::with_payload(Cmd::SetDongleRgb, 0, payload))?;
        Ok(())
    }

    /// Interpreta um push `StatusChanged` (`:77009`).
    pub fn status_push(response: &Response) -> Result<StatusPush, Error> {
        StatusPush::parse(response)
    }

    // ---- report rate ----------------------------------------------------

    /// Byte cru do report rate (`QA.ReportRate`).
    pub fn polling_rate(&mut self) -> Result<Rate, Error> {
        Rate::from_code(self.read_byte(regs::REPORT_RATE)?)
    }

    /// Grava o report rate; recusa qualquer taxa fora de `Lj`.
    pub fn set_polling_rate(&mut self, rate: Rate) -> Result<(), Error> {
        self.write_byte_mirrored(regs::REPORT_RATE, rate.code())
    }

    // ---- DPI ------------------------------------------------------------

    /// Slot de DPI `index` (0..=7).
    pub fn dpi_slot(&mut self, index: u8) -> Result<Slot, Error> {
        if index >= regs::DPI_SLOTS {
            return Err(Error::SlotOutOfRange(index));
        }
        let bytes = self.read_page(regs::dpi_value_offset(index), 4)?;
        dpi::decode_slot(self.sensor, &bytes)
    }

    /// Grava só o registro de DPI do slot.
    pub fn set_dpi_slot(&mut self, index: u8, slot: Slot) -> Result<(), Error> {
        if index >= regs::DPI_SLOTS {
            return Err(Error::SlotOutOfRange(index));
        }
        let bytes = dpi::encode_slot(self.sensor, slot.x, slot.y)?;
        self.write_page(regs::dpi_value_offset(index), &bytes)
    }

    /// Cor do slot `index`.
    pub fn dpi_color(&mut self, index: u8) -> Result<Color, Error> {
        if index >= regs::DPI_SLOTS {
            return Err(Error::SlotOutOfRange(index));
        }
        let bytes = self.read_page(regs::dpi_color_offset(index), 4)?;
        dpi::decode_color(&bytes)
    }

    /// Grava a cor do slot.
    pub fn set_dpi_color(&mut self, index: u8, color: Color) -> Result<(), Error> {
        if index >= regs::DPI_SLOTS {
            return Err(Error::SlotOutOfRange(index));
        }
        self.write_page(regs::dpi_color_offset(index), &dpi::encode_color(color))
    }

    /// `writeSlot` (`:78214`): DPI e cor do mesmo slot.
    pub fn set_dpi_slot_full(
        &mut self,
        index: u8,
        slot: Slot,
        color: Color,
    ) -> Result<(), Error> {
        self.set_dpi_slot(index, slot)?;
        self.set_dpi_color(index, color)
    }

    /// `currentDpi` (índice 0..=7, `QA.CurrentDpi`).
    pub fn current_dpi(&mut self) -> Result<u8, Error> {
        self.read_byte(regs::CURRENT_DPI)
    }

    /// Grava `currentDpi`.
    pub fn set_current_dpi(&mut self, index: u8) -> Result<(), Error> {
        if index >= regs::DPI_SLOTS {
            return Err(Error::SlotIndex {
                field: "currentDpi",
                value: index,
                min: 0,
                max: regs::DPI_SLOTS - 1,
            });
        }
        self.write_byte_mirrored(regs::CURRENT_DPI, index)
    }

    /// `dpiMax` (1..=8, `QA.MaxDpi`).
    pub fn max_dpi(&mut self) -> Result<u8, Error> {
        self.read_byte(regs::MAX_DPI)
    }

    /// Grava `dpiMax`.
    pub fn set_max_dpi(&mut self, count: u8) -> Result<(), Error> {
        if !(1..=regs::DPI_SLOTS).contains(&count) {
            return Err(Error::SlotIndex {
                field: "dpiMax",
                value: count,
                min: 1,
                max: regs::DPI_SLOTS,
            });
        }
        self.write_byte_mirrored(regs::MAX_DPI, count)
    }

    // ---- iluminação -----------------------------------------------------

    /// `getDpiLight` (`:78149`).
    pub fn dpi_light(&mut self) -> Result<DpiLight, Error> {
        let mode = self.read_byte(regs::DPI_LIGHT_MODE)?;
        let brightness = self.read_byte(regs::DPI_LIGHT_BRIGHTNESS)?;
        let speed = self.read_byte(regs::DPI_LIGHT_SPEED)?;
        let switch = self.read_byte(regs::DPI_LIGHT_SWITCH)?;
        Ok(DpiLight {
            mode,
            brightness_level: DpiLight::level_from_brightness_byte(brightness),
            speed_level: DpiLight::level_from_speed_byte(speed),
            enabled: tuning::byte_to_bool(switch),
        })
    }

    /// `setDpiLight` (`:78168`), gravando os quatro registradores na ordem do
    /// vendor: modo, brilho, velocidade, chave.
    pub fn set_dpi_light(&mut self, light: DpiLight) -> Result<(), Error> {
        let mode = light.mode_byte()?;
        let brightness = light.brightness_byte()?;
        let speed = light.speed_byte()?;
        self.write_byte_mirrored(regs::DPI_LIGHT_MODE, mode)?;
        self.write_byte_mirrored(regs::DPI_LIGHT_BRIGHTNESS, brightness)?;
        self.write_byte_mirrored(regs::DPI_LIGHT_SPEED, speed)?;
        self.write_byte_mirrored(
            regs::DPI_LIGHT_SWITCH,
            tuning::bool_byte(light.enabled),
        )
    }

    // ---- desempenho e sensor --------------------------------------------

    /// Debounce em ms (`QA.DebounceTime`).
    pub fn debounce(&mut self) -> Result<u8, Error> {
        self.read_byte(regs::DEBOUNCE_TIME)
    }

    /// Grava o debounce (`debounceMs must be 0..255`, `:78255`).
    pub fn set_debounce(&mut self, ms: u8) -> Result<(), Error> {
        self.write_byte_mirrored(regs::DEBOUNCE_TIME, tuning::debounce_byte(ms))
    }

    /// Sleep sem fio, em segundos (byte × 10).
    pub fn sleep_seconds(&mut self) -> Result<u32, Error> {
        Ok(tuning::byte_to_seconds(self.read_byte(regs::SLEEP_TIME)?))
    }

    /// Grava o sleep; o vendor arredonda para baixo e recusa acima de 2550 s
    /// (`:78344`).
    pub fn set_sleep_seconds(&mut self, seconds: u32) -> Result<(), Error> {
        let byte = tuning::seconds_to_byte(seconds)?;
        self.write_byte_mirrored(regs::SLEEP_TIME, byte)
    }

    /// Always-fire ligado (`QA.PerformanceState`).
    pub fn always_fire(&mut self) -> Result<bool, Error> {
        Ok(tuning::byte_to_bool(
            self.read_byte(regs::PERFORMANCE_STATE)?,
        ))
    }

    /// Liga/desliga o always-fire.
    pub fn set_always_fire(&mut self, enabled: bool) -> Result<(), Error> {
        self.write_byte_mirrored(
            regs::PERFORMANCE_STATE,
            tuning::bool_byte(enabled),
        )
    }

    /// Tempo do always-fire, em segundos (byte × 10).
    pub fn always_fire_seconds(&mut self) -> Result<u32, Error> {
        Ok(tuning::byte_to_seconds(
            self.read_byte(regs::PERFORMANCE_TIME)?,
        ))
    }

    /// Grava o tempo do always-fire (`exceeds max (2550s)`, `:78333`).
    pub fn set_always_fire_seconds(&mut self, seconds: u32) -> Result<(), Error> {
        let byte = tuning::seconds_to_byte(seconds)?;
        self.write_byte_mirrored(regs::PERFORMANCE_TIME, byte)
    }

    /// LOD (`QA.LOD`).
    pub fn lod(&mut self) -> Result<u8, Error> {
        self.read_byte(regs::LOD)
    }

    /// Grava o LOD aceitando os três valores da UI (1, 2, 3).
    pub fn set_lod(&mut self, value: u8) -> Result<(), Error> {
        self.write_byte_mirrored(regs::LOD, tuning::lod_byte(value)?)
    }

    /// Motion sync (`QA.MotionSync`).
    pub fn motion_sync(&mut self) -> Result<bool, Error> {
        Ok(tuning::byte_to_bool(self.read_byte(regs::MOTION_SYNC)?))
    }

    /// Liga/desliga motion sync.
    pub fn set_motion_sync(&mut self, enabled: bool) -> Result<(), Error> {
        self.write_byte_mirrored(regs::MOTION_SYNC, tuning::bool_byte(enabled))
    }

    /// Ripple control (`QA.Ripple`).
    pub fn ripple(&mut self) -> Result<bool, Error> {
        Ok(tuning::byte_to_bool(self.read_byte(regs::RIPPLE)?))
    }

    /// Liga/desliga ripple control.
    pub fn set_ripple(&mut self, enabled: bool) -> Result<(), Error> {
        self.write_byte_mirrored(regs::RIPPLE, tuning::bool_byte(enabled))
    }

    /// Correção de ângulo (`QA.AngleCorrection`).
    pub fn angle_correction(&mut self) -> Result<bool, Error> {
        Ok(tuning::byte_to_bool(
            self.read_byte(regs::ANGLE_CORRECTION)?,
        ))
    }

    /// Liga/desliga a correção de ângulo.
    pub fn set_angle_correction(&mut self, enabled: bool) -> Result<(), Error> {
        self.write_byte_mirrored(
            regs::ANGLE_CORRECTION,
            tuning::bool_byte(enabled),
        )
    }

    /// Sensor a 20 000 fps (`QA.SensorFPS20K`).
    pub fn fps_20k(&mut self) -> Result<bool, Error> {
        Ok(tuning::byte_to_bool(
            self.read_byte(regs::SENSOR_FPS_20K)?,
        ))
    }

    /// Liga/desliga o modo 20 kfps.
    pub fn set_fps_20k(&mut self, enabled: bool) -> Result<(), Error> {
        self.write_byte_mirrored(regs::SENSOR_FPS_20K, tuning::bool_byte(enabled))
    }

    /// Modo do sensor, LP ou HP (`QA.SensorMode`).
    pub fn sensor_mode(&mut self) -> Result<SensorMode, Error> {
        SensorMode::from_u8(self.read_byte(regs::SENSOR_MODE)?)
    }

    /// Grava o modo do sensor (`must be 0 (LP) or 1 (HP)`).
    pub fn set_sensor_mode(&mut self, mode: SensorMode) -> Result<(), Error> {
        self.write_byte_mirrored(regs::SENSOR_MODE, mode.as_u8())
    }

    /// Angle tune: ângulo em graus e o estado da chave (`QA.AngleTune` +
    /// `QA.AngleTuneState`).
    pub fn angle_tune(&mut self) -> Result<(i8, bool), Error> {
        let angle = tuning::angle_from_byte(self.read_byte(regs::ANGLE_TUNE)?);
        let enabled = tuning::byte_to_bool(self.read_byte(regs::ANGLE_TUNE_STATE)?);
        Ok((angle, enabled))
    }

    /// Grava o ângulo e, como o vendor, liga o `AngleTuneState` quando ele não
    /// está ligado (`:78456`).
    pub fn set_angle_tune(&mut self, angle: i8) -> Result<(), Error> {
        self.write_byte_mirrored(regs::ANGLE_TUNE, tuning::angle_to_byte(angle))?;
        if !tuning::byte_to_bool(self.read_byte(regs::ANGLE_TUNE_STATE)?) {
            self.write_byte_mirrored(regs::ANGLE_TUNE_STATE, 1)?;
        }
        Ok(())
    }

    // ---- teclas ---------------------------------------------------------

    /// Uma tecla (0..=11) — `getButton` (`:79168`).
    pub fn button(&mut self, index: u8) -> Result<Button, Error> {
        let offset = Button::offset(index)?;
        let bytes = self.read_page(offset, 4)?;
        Button::decode(&bytes)
    }

    /// Grava uma tecla — `setButton` (`:79183`).
    pub fn set_button(&mut self, index: u8, button: Button) -> Result<(), Error> {
        let offset = Button::offset(index)?;
        self.write_page(offset, &button.encode())
    }

    /// As 12 teclas — `getAllButtons` (`:79219`).
    pub fn buttons(&mut self) -> Result<Vec<Button>, Error> {
        let mut out = Vec::with_capacity(regs::BUTTONS as usize);
        for index in 0..regs::BUTTONS {
            out.push(self.button(index)?);
        }
        Ok(out)
    }
}
