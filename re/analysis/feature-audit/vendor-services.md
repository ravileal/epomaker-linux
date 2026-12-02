# Vendor side services — what each one is for, and what it costs on Linux

Scope (read-only): `re/vendor/app_v4/resources/app/iot_manager/` —
`iot_manager_rs.exe`, `common_hid_rs.exe`, `keyboard_monitor_service.exe`,
`rhythm_service.exe`, `screen_capture_service.exe`, `system_info_hid_rs.exe`,
`HidSharp.dll`, `LibreHardwareMonitorLib.dll`, `ManagedLibreHardwareMonitor.dll`,
`ManagedLibreHardwareMonitorWrapper.dll`, `Newtonsoft.Json.dll` — plus the JS that
drives them (`re/vendor/bundle.pretty.js`, `re/vendor/app_v4/resources/app/dist/js/*`,
notably `index.e985458e.js`, `4790de3e.js`, `a44a7b2b.js`).

Method: `strings -a -t x`, `objdump -p` (imports/exports), PE section walk,
`Uint8Array`/proto decoding read straight out of the JS bundles. Nothing was executed.
Offsets are file offsets in the PE unless written `file:line` (JS) or `+N` (character
offset inside a minified one-line JS file).

Note: `re/vendor/index.beauty.js` does not exist in this tree. The npm/Electron bundle
is `re/vendor/bundle.pretty.js` (153 100 lines) and the running app is
`re/vendor/app_v4/resources/app/dist/js/` (1 681 chunks, minified). Everything below
that needed JS evidence was read from those two.

---

## 0. The correction to the previous audit (read first)

`re/analysis/native-agent/REPORT.md` concluded the four Rust daemons are pure
transport and that `ControlDeviceLight` carries "opaque bytes". Half of that is wrong in
a way that matters for the feature audit:

* `ControlDeviceLight` does **not** carry LED bytes. Its message is
  `iot_manager.ControlDeviceLightInfo{ devicePath, light, session_id }`, where `light`
  is an **enum** `DeviceLight { MUSIC=0, SCREEN=1, OTHER=2 }`
  (`index.e985458e.js:370`, proto field-name blob confirmed in the binary at
  `iot_manager_rs.exe@0x4ded28` … `ControlDeviceLightInfolight`). The JS decoder reads
  that field as `int32` (`case 2:r.light=t.int32()`), i.e. protobuf wire type 0
  (varint), which rules out the "bytes" reading. The call is a *mode switch*: "this
  keyboard now renders what the music analyser / the screen grabber produces".
* The producer of the frames is `iot_manager` itself, which has real feature modules:
  `src\features\music_rhythm.rs`, `src\features\screen_light.rs`,
  `src\features\system_info_sync.rs` (`iot_manager_rs.exe@0x4d4dc0`, `0x4d4e40`,
  `0x4d4ec8`) and gRPC clients for the three side services
  (`src\io_client\{rhythm_client,screen_client,system_info_client}.rs`, `0x4d51d8`).

So the four daemons remain transport, but `iot_manager` is not: it is the renderer that
turns FFT bins / screen thumbnails / sensor JSON into HID writes. Which exact opcode it
uses for those writes is **not confirmed** here (see §9).

Ports and service identity, from the binaries and from JS:

| process | port | gRPC-Web service | who starts it |
|---|---|---|---|
| `common_hid_rs.exe` | 3838 | `hid.HidService` (`Write`, `GetFeatureReport`, `SendFeatureReport`, `ListenToReports`, `StartDeviceMonitoring`) | `iot_manager` at boot; killed by JS before start |
| `rhythm_service.exe` | 3839 | `rhythm_analysis.RhythmAnalysisService` | `iot_manager` (`ServiceType.RHYTHM=0`) **and** JS `startPlugin()` |
| `screen_capture_service.exe` | 3840 | `screen.ScreenService` | `iot_manager` (`SCREEN_CAPTURE=1`) **and** JS `startPlugin()` |
| `system_info_hid_rs.exe` | 3850 | `systeminfo.SystemInfoService/GetSystemInfo` | `iot_manager` (`SYSTEM_INFO=2`); JS `startService(2)` |
| `keyboard_monitor_service.exe` | 3834 | `keyboard.KeyboardService/SubscribeKeyEvents` | `iot_manager` (`KEYBOARD_MONITOR=3`); no JS caller found |

Evidence for the ports: `common_hid_rs.exe@0x221630` `127.0.0.1:3838`;
`rhythm_service.exe@0x3604a0` `127.0.0.1:3839`; `screen_capture_service.exe@0x29c650`
`127.0.0.1:3840`; `system_info_hid_rs.exe@0x1660b8` `127.0.0.1:3850gRPC`;
`keyboard_monitor_service.exe@0x313e30` `127.0.0.1:3834`. The supervisor's own client
table is in `iot_manager_rs.exe`: `http://127.0.0.1:3838` @0x4d4ca0, `:3839` @0x4d4ce8,
`:3840` @0x4d4d18, `:3850` @0x4d4d48, and the launch list
`rhythm_service.exescreen_capture_service.exesystem_info_hid_rs.exekeyboard_monitor_service.execommon_hid_rs.exe`
@0x4d51d8.

How the supervisor starts them (`Process::Command`-style, PID tracked, killed later):
`Required service ` @0x4d50d4, ` started.` @0x4d5108, `Failed to start service .`
@0x4d5150, `Process with PID  not found.` @0x4d5038, `Failed to kill process ` @0x4d5078,
`Failed to stop service with PID ` @0x4da218. The JS side that also spawns the two
media services uses Electron `app.getAppPath()` and
`Xn.openExe(path, {detached:false, startLogListener:false})`
(`4790de3e.js+24292` for rhythm, `+34970` for screen), and kills leftovers by port:
`killPortsForElectron` over `[3814, 3838, 3839, 3840, 3850]` (`index.e985458e.js:371`).

The service/feature enums, verbatim (`index.e985458e.js:370`):

```
ServiceType  { RHYTHM=0, SCREEN_CAPTURE=1, SYSTEM_INFO=2, KEYBOARD_MONITOR=3, COMMON_HID=4 }
FeatureType  { MUSIC_RHYTHM=0, SCREEN_LIGHT=1, SYSTEM_INFO_SYNC=2 }
DeviceLight  { MUSIC=0, SCREEN=1, OTHER=2 }
```

---

## 1. `rhythm_service.exe` — audio → FFT bands

**Purpose.** Capture what the machine is *playing* (not the microphone), run an FFT, and
stream normalised band levels as floats. It is the whole of "music rhythm" / "music
follow" lighting.

**How it is started.** `iot_manager` service #0, or JS `startPlugin()` (above). It is a
`tonic` + `tonic-web` gRPC-Web server: `Rhythm Analysis Service with gRPC-Web listening on `
@0x3604c8, default `127.0.0.1:3839` @0x3604a0. (The "Port  is already in use. Trying
port  instead." fallback belongs to the supervisor, `iot_manager_rs.exe@0x4d3de0`, not
to this service.)

**RPC surface** (`rhythm_service.exe@0x369338`, method table in JS at
`4790de3e.js+21998`):

| method | request | response |
|---|---|---|
| `ListAudioDevices` | `{}` | `{ devices:[{id,name,…}] }` |
| `GetConfiguration` | `{}` | `Configuration` |
| `Configure` | `Configuration` | `{success}` |
| `StreamData` (server streaming) | `{}` | `StreamDataResponse{ spectrum_data: repeated float }` |

`Configuration` field names and numbers, straight out of the wire descriptor
(`rhythm_service.exe@0x352610`, mirrored in JS `4790de3e.js+17951`):

```
1 audio_device_id (string)   2 num_bands (uint32)   3 fft_size (uint32)
4 gain (float)               5 tilt_factor         6 contrast_factor
7 release_factor             8 min_db              9 max_db
10 attack_frames (int32)
```

The UI sends defaults once if the service has no stored configuration:
`numBands:32, fftSize:512, gain 10, tilt 0.5, contrast 2, release 0.85, minDb −60,
maxDb 0, attackFrames 5` (`4790de3e.js+46930`). The slider ranges sit next to it:
`j={backgroundScale:{0..100,def 100}, gain:{1..20,step 1,def 10}, tilt:{0..2,def .5},
contrast:{.5..4,def 2}, release:{.5...99,def .85}, minDb:{−80..−20,def −60},
maxDb:{−20..20,def 0}, attackFrames:{1..20,def 5}}` (`4790de3e.js+44277`).

**What it needs from the OS.** A **loopback** capture device. Proof is the WASAPI
fallback chain: `cpal-0.16.0\src\host\wasapi\stream.rs` and
`cpal-0.16.0\src\host\wasapi\device.rs` in the strings, plus
`Failed to get default input config: , falling back to output` @0x356608, the literal
` (Loopback)` @0x356570 (it appends the WASAPI loopback suffix to a render endpoint
name), `Building audio stream for device: ` @0x3565a0, `Attempting to build stream:  channels, buffer_size: `
and `No suitable audio device found for name: `. Imports `ole32.dll`/`oleaut32.dll` only
(COM for MMDevice) — no ALSA, no WASAPI-exclusive tricks beyond cpal.

**What it feeds and at what rate.** One `StreamDataResponse` per analysis block, each a
`repeated float` of band magnitudes (`4790de3e.js+21570`: field 1, `T:2` = float,
`LengthDelimited`). The UI re-orders them for the physical layout before drawing:
`t.slice(0,29)`, `t.slice(29,33).reverse()`, `t.slice(33,37).reverse()`
(`drawSpectrum`, `4790de3e.js+9420`) — i.e. the renderer expects **37** values even
though the default `num_bands` is 32; the 29+4+4 split is a keyboard-shaped mapping
(29 main row + 2×4 mirrored ends). Exact frame rate is set by the audio callback and the
internal hop, and is **not confirmed** from static strings; the only proven timing in
this path is the JS watchdog (`stop()` after 3 s without a message, `4790de3e.js+25114`)
and the 5 s re-init of the music feature in the app (`index.e985458e.js:490`,
`setInterval(… ,1e3*5)`).

**Device commands.** For IOT devices the frames never leave `iot_manager`
(`features/music_rhythm.rs`, banner `--- [MusicRhythm] Starting music rhythm feature... ---`
@0x4d4d78; client logs `[RhythmClient]  RHYTHM GRPC Get Stream Success` @0x4d5312).
For direct-HID devices the same app has a JS sender with a known shape:
32-byte report `[0xAA, 0x35(SET_MUSIC_DATA), idx, n, r, i, 21 × value, (sum of [0..30]) & 0xFF]`
(`bundle.pretty.js:102192`, function `fI`, exposed as `setMusicDataV1` at
`bundle.pretty.js:102907`) and the 2.4 GHz variant `SET_MUSIC_DATA_24G_64_BYTE = 60 (0x3C)`
with 2 bytes per LED (`bundle.pretty.js:102138`, `dI`/`setMusicData`). Opcode table at
`bundle.pretty.js:101392-101410` (`SET_MUSIC_DATA: 53`, `SET_CUSTOM_LED_DATA: 36`,
`GET_ALL_LIGHTS_RGB: 51`, `CLEAR_LED_DATA: 54`).

**Can it exist on Linux?** Yes, almost line for line: the service is portable Rust
except cpal's WASAPI host, and `cpal` already has ALSA/Pulse back-ends. Loopback is a
naming problem, not a code problem — on PulseAudio it is the `*.monitor` source, on
PipeWire the `Monitor of <sink>` node (or a `pw-loopback`). FFT is an in-tree crate
(`rustfft`/`realfft` strings: `BluesteinsAvx`, `GoodThomasAlgorithmSmall`), gRPC stays
tonic. Effort: **low**, ~3–5 days including the device-selection UI.

---

## 2. `screen_capture_service.exe` — screen → 21×6 thumbnail stream

**Purpose.** Grab a rectangle of a chosen monitor and return a tiny downscaled RGBA
thumbnail (21×6 by default) that becomes the "screen colour" light effect.

**How it is started.** `iot_manager` service #1, or JS `startPlugin()` at
`4790de3e.js+34970`. Banner `Screen Capture Service with gRPC-Web listening on `
@0x29c730, `Initializing screen capture service...` @0x29c580,
`Screen capture service initialized successfully` @0x29c5e0, port 3840 @0x29c650.
gRPC-Web service `screen.ScreenService` @0x290c38 with `ListScreens` + `StreamScreenThumbnails`.

**RPC surface.**

```
screen.Screen        { id, name, width, height, is_primary }            // 4790de3e.js+30040
StreamScreenThumbnailsRequest { screen_id, x, y, width, height,
                                thumbnail_width, thumbnail_height }      // +27049
ThumbnailResponse    { pixels: bytes }                                  // +28650 (T:12 = bytes)
```

**OS need: desktop duplication, not GDI.** Imports are exactly `dxgi.dll`
(`CreateDXGIFactory1`) and `d3d11.dll` (`D3D11CreateDevice`) — `objdump -p` shows no
`gdi32.dll`, no `user32.dll`, therefore no `BitBlt`/`PrintWindow`. It uses DXGI Desktop
Duplication through COM vtables and `rayon` for the downscale (rayon-core strings).
That combination is Windows-only by construction.

**What it feeds.** Each `ThumbnailResponse` is a raw pixel buffer; the JS treats it as
4 bytes/pixel RGBA, premultiplies by alpha and flattens to RGB triples:
`const [r,g,b,a]=…; C=a/255; …` (`4790de3e.js+33208`, inside
`startStreamScreenThumbnails`) storing into `outputs`. Canvas is `COLUMNS=21, ROWS=6`,
`GAP=2` (`+33152`), and the preview redraws every **30 ms** (`setInterval(… ,30)` at
`+35599`). Aspect-ratio crop is chosen before the call (`li(width,height,ratio)` at
`+34298`, ratio table 1:1, 4:3, 16:9, 16:10, 1.37:1, 1.85:1, 2.35:1, "original" at
`+33938`).

**Device commands.** Indirect: `iot_manager` runs `features/screen_light.rs`
(`--- [ScreenLight] Starting screen light feature... ---` @0x4d4df8, client logs
`[ScreenClient]  SCREEN GRPC Get Stream Success` @0x4d55a2) and writes the frames. The
mode is armed from JS with `controlFeature(SCREEN_LIGHT=1, true)` +
`controlDeviceLight(devicePath, DeviceLight.SCREEN)` (`index.e985458e.js:490`,
`startLight`), and torn down with both features false + `DeviceLight.OTHER`
(`stopLight`, same line). Capture rate is whatever the service pushes per frame; the
only proven cadence is the 30 ms render timer above. The per-frame write opcode is
**not confirmed** (see §9).

**Can it exist on Linux?** Yes, with a different capture backend and a real permission
model: `xdg-desktop-portal` ScreenCast (PipeWire node + `ashpd`/`zbus`) on Wayland and
X11, or the older XShm path on X11 only. Both give frames you must convert to RGBA and
scale to 21×6 — the arithmetic in the service is trivial compared to the platform
plumbing, and on Wayland the portal shows a "share this screen" dialog per session.
Effort: **medium**, ~5–8 days (portal handshake, session restore, multi-monitor
selection, HDR/colour-order sanity).

---

## 3. `system_info_hid_rs.exe` + the LibreHardwareMonitor wrappers — sensors → OLED text

**Purpose.** Produce one JSON tree of hardware sensors (CPU/GPU/RAM/disk/net) and hand
it to the app, which pushes the handful of numbers the keyboard's OLED/LCD can display.
This is the only place in the vendor stack that reads temperatures.

**Chain (proven by imports).**

```
system_info_hid_rs.exe (Rust)  --LoadLibrary/GetProcAddress-->
ManagedLibreHardwareMonitorWrapper.dll (C++/CLI, 4 exports)
   CreateHardwareMonitor / UpdateHardwareMonitor / DestroyHardwareMonitor / GetSystemInfo
     --> ManagedLibreHardwareMonitor.dll (managed shim: IHardware/ISensor walker)
       --> LibreHardwareMonitorLib.dll  (ADL/NVAPI/S.M.A.R.T./WMI backends)
         --> HidSharp.dll (HID device back-ends used by LHM)
         --> Newtonsoft.Json.dll (serialisation of the sensor tree)
```

Evidence: `objdump -p system_info_hid_rs.exe` lists
`DLL Name: ManagedLibreHardwareMonitorWrapper.dll` with imports `CreateHardwareMonitor`
(ord 0), `UpdateHardwareMonitor` (ord 3), `DestroyHardwareMonitor` (ord 1),
`GetSystemInfo`; `objdump -p ManagedLibreHardwareMonitorWrapper.dll` shows an export
table of exactly 4 entries; `system_info_hid_rs.exe@0x1669d0` carries
`D:\code\system_info_hid_rs\target\release\...\out/systeminfo.rs` and
`@0x166938` `/systeminfo.SystemInfoService/GetSystemInfo`. The wrapper's own strings
include the C++/CLI loader diagnostics ("The C++ module failed to load during
appdomain initialization") and `VCRUNTIME140.dll`, i.e. it is a mixed-mode assembly, not
pure IL. The shim's PDB path is
`D:\code\LibreHardwareMonitorLibCplusBridge\LibreHardwareMonitorAPI\ManagedLibreHardwareMonitor\…`,
and its type surface is `IHardware`/`ISensor`, `Sensors`, `SubHardware`, `VisitHardware`,
`VisitSensor`, `ProcessSubHardware`, `IsCpuEnabled`, `IsGpuEnabled`.

**Which sensors are read.** LHM's enum values are used unmodified on the wire, and the
JS filters on them (`index.e985458e.js:490`):

| what | filter seen in JS | LHM meaning |
|---|---|---|
| CPU/GPU/board/disk temperature | `SensorType===4` | Temperature |
| CPU/GPU load | `SensorType===5` | Load |
| CPU/GPU clock | `SensorType===3` | Clock |
| CPU/GPU power | `SensorType===2` | Power |
| RAM used/total | `SensorType===12` (`SensorName==="Memory Used"`) | Data |
| net up/down | `SensorType===14` (`SensorName==="Upload…"`) | Throughput |

Sensor *names* present in `LibreHardwareMonitorLib.dll` (UTF-16 strings) confirm the
source: `CPU Package`, `CPU Total`, `Core Max`, `GPU Core`, `GPU Hot Spot`, `GPU Fan`,
`Chassis Fan #1..#6`, `Core #1..#16 (Effective)`. Backends present: `AtiAdlxx`
(`ADL2_Overdrive5_Temperature_Get`, `ADL2_Overdrive5_FanSpeed_Get`,
`ADL_PMLOG_TEMPERATURE_EDGE`), `NvApi`, `smart`.
Hardware classes are filtered as `HardwareType` 0 (board), 2 (CPU), 3 (RAM), 6 (GPU),
7 (storage), 8 (network) — the 6/7/8 values do **not** match current LHM (where 6 is
GpuIntel), so the wrapper appears to renumber; the mapping is **partially confirmed**
(values observed, enum definition not disassembled).

**What it feeds.** `SystemInfoReply { json: string }` — one JSON blob, the LHM tree
serialised with Newtonsoft (`HardwareType`, `Sensors[{SensorName, SensorType, Value}]`,
`SubHardware[]` — exactly the property names in `ManagedLibreHardwareMonitor.dll`).
Consumer is the OLED: `getSystemInfo()` parses the JSON, keeps
`diskSpaceTotal/diskSpceAvailable`, `netWorkTotalUp/Down`, `cpuTemperater`, `memTotal/memUsed`,
`cpuUsage`, and calls `this.dev.setOLEDSysInfo(n)` (`index.e985458e.js:490`).

**Polling rate and gate.** 3 000 ms, only while
`屏幕设置.是否开启系统信息同步` ("screen settings → enable system-info sync") is on;
turning it off stops the service by PID (`stopService(processId)`, same line).

**The device command (payload shape proven).** `FEA_CMD_SET_OLEDOPTION = 34 (0x22)`,
64-byte feature report, Bit7 checksum, fields at fixed offsets — `a44a7b2b.js+14485`,
`FEA_CMD_SET_OLEDOPTION=34` at `+14459`:

```
[0]=0x22  [8..9] disk free GB (LE16)   [10..11] disk total GB
[12..13] RAM used GB (LE16)            [14..15] RAM total GB
[16] CPU usage %                       [17] CPU temp °C
[18..19] net up GB (LE16)              [20..21] net down GB (LE16)
```

Because the app only ever sends `cpuTemperater` (one byte, °C), the keyboard-side
display is a coarse integer. GPU temperature, power and clock are pulled into the same
model (`current_GPU信息`) but never sent; whether any panel renders them was not traced
here (**não confirmado**). **Fan speed is not even read**: the model has
`风扇转速Index`/`风扇转速` slots, but no assignment exists anywhere
(`grep` for `风扇转速=` returns 0 hits) and `setOLEDSysInfo` has no fan field. So the
premise "peripheral colour sync with system temperature" is **not confirmed for
lighting**: no code path connects a sensor value to `ControlDeviceLight` or to
`SET_LEDPARAM`; the only sensor→device path is the OLED integer block above. What *is*
real is temperature **text on the keyboard screen**, not a temperature-driven colour
effect.

**Can it exist on Linux?** Yes, and cheaper than the Windows stack: hwmon
(`/sys/class/hwmon/*/temp*_input`, `fan*_input`) covers CPU/board/disk on almost all
boards, `nvml-wrapper` covers NVIDIA GPU temp/power/fan, `amdgpu` hwmon covers AMD, and
`sysinfo` covers RAM/network/disk. The OLED payload is already known (0x22 layout
above), so no LHM port is required — only a small sensor aggregator that prints the same
JSON. Effort: **low-medium**, ~4–6 days (sensor naming per vendor, per-board fan
mapping, and the same 3 s loop).

---

## 4. `keyboard_monitor_service.exe` — global key/mouse hook

**Purpose.** A global low-level input hook that streams key/mouse events to whoever
subscribes; in this stack it is the source for press-reactive behaviour that must work
when the app is not focused.

**Evidence.** `keyboard.KeyboardService/SubscribeKeyEvents` @0x31c848, port 3834
@0x313e30, `gRPC and gRPC-Web server listening on ` @0x313ec0, and the Win32 hook
imports `SetWindowsHookExA` / `CallNextHookEx` from `user32.dll`
(`objdump -p`, ord 0x2ad / 0x18) with the error enum
`EventTapErrorLoopSourceErrorMissingDisplayErrorKeyboardErrorKeyHookErrorMouseHookErrorSimulateErrorIoError`
@0x31f058 (the `Simulate*` variants show it also injects). Source path
`D:\code\keyboard_monitor_service\…\out/keyboard.rs`
(the `-1586991f…` build hash appears twice, i.e. it is a debug build shipped in
production).

**What it feeds.** Only the gRPC stream; **no JS consumer exists** in either bundle
(`grep -r SubscribeKeyEvents *.js` → 0). `iot_manager` knows the executable name
(@0x4d51d8) and can start it as `ServiceType.KEYBOARD_MONITOR=3`, but its own strings
contain no `KeyboardService` client. So: purpose proven, consumer **not confirmed**.

**Can it exist on Linux?** Partly. Reading `/dev/input/event*` (evdev) gives real global
keys on X11 and Wayland, but needs the `input` group or a udev rule, and cannot see
keystrokes injected into another compositor's secure path. Simulating input (the enum's
`SimulateError` suggests it also injects) needs `/dev/uinput`, again group-gated.
Effort: **low**, ~2–3 days, mostly packaging permissions.

---

## 5. `common_hid_rs.exe` — already covered, kept for completeness

`hid.HidService` on 3838: `Write`, `GetFeatureReport`, `SendFeatureReport`,
`ListenToReports`, `ListenManyReports`, `StartDeviceMonitoring`, `LockDevice`,
`UnlockDevice`, `KillProcessOnPort` (`0x21d820`, `0x21e248`). It owns the raw HID handle
so that `iot_manager` can be restarted without losing the device; feature payloads stay
opaque to it. Nothing to add to the transport verdict in
`re/analysis/native-agent/REPORT.md`.

---

## 6. What the JS does with all of this (the actual features)

Three lighting modes and one screen widget exist in the bundle, and each maps to exactly
one side service:

| UI feature | how it is armed | service |
|---|---|---|
| "Music rhythm" (`lighting.effects.musicRhythm`, effect id **100**, `bundle.pretty.js:104673`; mode names `LightMusicFollow` / `LightMusicFollow2` / `LightMusicFollow3`) | `startLight()` → `controlFeature(MUSIC_RHYTHM,true)` + `controlDeviceLight(dev, MUSIC)` (`index.e985458e.js:490`) | `rhythm_service` |
| "Screen colour" (`LightScreenColor`, a light *type* in the device LED config, `index.e985458e.js:490`; also effect name at `royuan-codec` side `crates/royuan-codec/src/led.rs:273`) | `startLight()` → `controlFeature(SCREEN_LIGHT,true)` + `controlDeviceLight(dev, SCREEN)` | `screen_capture_service` |
| OLED system info | settings toggle → `startService(2)` + 3 s `getSystemInfo()` + `setOLEDSysInfo` (0x22) | `system_info_hid_rs` + LHM |
| press-reactive effects (not in this build's UI) | — | `keyboard_monitor_service` (no caller) |

`stopLight()` is symmetric: both features off and `controlDeviceLight(dev, OTHER)`
restores the firmware's own effect engine.

---

## 7. Linux feasibility, summarised

| need | Windows mechanism | Linux equivalent | risk |
|---|---|---|---|
| loopback audio | WASAPI loopback via cpal | Pulse `*.monitor` source / PipeWire "Monitor of …" (cpal already supports both) | low |
| screen pixels | DXGI Desktop Duplication + D3D11 | xdg-desktop-portal ScreenCast over PipeWire (`ashpd`), or XShm on X11 | medium (portal consent, Wayland-only limits) |
| sensors | LHM → ADL/NVAPI/WMI | hwmon + `nvml-wrapper` + `sysinfo` | low-medium (per-board naming) |
| global keys | `SetWindowsHookExA` | evdev read (group-gated), `/dev/uinput` to inject | low |
| IPC | gRPC-Web on localhost | identical (tonic + tonic-web) | none |

The daemons themselves port; the platform edges (capture, sensors, hooks) are three
small adapters behind the same protos. Nothing here needs Wine.

---

## 8. Summary table

| Service | Feature it powers | Device commands involved | existe no nosso projeto? | Honest effort to reproduce on Linux |
|---|---|---|---|---|
| `rhythm_service.exe` (`rhythm_analysis.RhythmAnalysisService`, :3839) | Music-rhythm / music-follow lighting (effect 100, `LightMusicFollow*`) | Producer only (FFT floats). Device side: `ControlDeviceLight(DeviceLight.MUSIC)` + `ControlFeature(MUSIC_RHYTHM)`; direct-HID equivalent `SET_MUSIC_DATA` 0x35 (32-byte, 21 vals) / `SET_MUSIC_DATA_24G_64_BYTE` 0x3C | no (only the mode names 20/22 in `royuan-codec/src/led.rs:272-274`) | 3–5 days; cpal + PipeWire monitor + same tonic service |
| `screen_capture_service.exe` (`screen.ScreenService`, :3840) | Screen-colour lighting (`LightScreenColor`) | `ControlDeviceLight(DeviceLight.SCREEN)` + `ControlFeature(SCREEN_LIGHT)`; frame opcode inside `iot_manager` **não confirmado** | no (mode name 21 only) | 5–8 days; portal/PipeWire capture + 21×6 downscale |
| `system_info_hid_rs.exe` + `ManagedLibreHardwareMonitor{,Wrapper}.dll` + `LibreHardwareMonitorLib.dll` (`systeminfo`, :3850) | OLED/LCD system-info panel (CPU %, CPU temp, RAM, disk, net) | `FEA_CMD_SET_OLEDOPTION` **0x22**, 64-byte feature report, fields [8..21] | no (OLED area is metadata only) | 4–6 days; hwmon + nvml + sysinfo, payload already known |
| `keyboard_monitor_service.exe` (`keyboard.KeyboardService`, :3834) | Press-reactive / global hotkey source | none proven (consumer not found) | no | 2–3 days; evdev + uinput, permissions work |
| `common_hid_rs.exe` (`hid.HidService`, :3838) | Shared HID transport for every feature above | none of its own; forwards opaque reports | partially — our HID layer exists in `epomaker-hid`, but no shared daemon | 1–2 days if a broker is wanted; not needed for parity |
| `HidSharp.dll` | HID back-end used inside LHM | — | no | n/a (not needed once LHM is dropped) |
| `Newtonsoft.Json.dll` | Serialises the sensor tree to `SystemInfoReply.json` | — | no (`serde_json` would replace it) | n/a |

---

## 9. Not confirmed (kept explicit)

* The **opcode and payload** `iot_manager` writes for streamed music/screen frames. The
  feature modules exist and the mode switch is proven, but the byte stores for the
  per-frame write were not located: the previous audit's byte-immediate scan covered
  only `0x17/0x19/0x1A/0x97/0x99` and the code paths here are reached through tracing
  metadata (no string xrefs). Needs a `usbmon` capture while a real board runs music or
  screen mode.
* The **frame rate** of those writes (audio hop and screen frame pacing are inside the
  binaries; only the JS 30 ms render timer and the 3 s sensor poll are proven).
* Why the rhythm renderer wants **37** bands while the default `num_bands` is 32.
* `HardwareType` 6/7/8 in the wrapper (GPU/disk/net) — values observed, enum not
  disassembled; current LHM uses 6 for GpuIntel.
* Who consumes `keyboard_monitor_service` (no JS caller, no `iot_manager` client string).
* Whether any build of this app maps a **sensor value to an LED colour**: not found in
  either bundle; treat "temperature-driven lighting" as unproven for this vendor app.
* `docs/FEATURE-MATRIX.md` referenced by the task does not exist in this tree
  (`docs/` has ARCHITECTURE, EVIDENCE, HW-SESSION, IMPL-PLAN, RE-MAP).

## 10. Reproduction

```sh
cd re/vendor/app_v4/resources/app/iot_manager
strings -a -t x rhythm_service.exe | grep -E "127\.0\.0\.1|Loopback|Configuration"
strings -a -t x screen_capture_service.exe | grep -E "/screen\.|listening on"
objdump -p screen_capture_service.exe | grep -iE "dll name|DXGI|D3D11"   # no gdi32/user32
objdump -p system_info_hid_rs.exe | grep -iE "Managed|HardwareMonitor|GetSystemInfo"
objdump -p ManagedLibreHardwareMonitorWrapper.dll | sed -n '/Export/,+12p'
strings -a -el LibreHardwareMonitorLib.dll | grep -xE "CPU Package|GPU Core|GPU Hot Spot|GPU Fan"
cd re/vendor && grep -n "MUSIC_RHYTHM\|SCREEN_LIGHT\|ControlDeviceLight" \
  app_v4/resources/app/dist/js/index.e985458e.js | cut -c1-160
```
