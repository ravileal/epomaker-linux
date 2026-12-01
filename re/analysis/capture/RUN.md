# Vendor app under Wine — capture run (gen2 HE65 V2 / G84 HE, 3151:5030)

Result: **the official app installs and runs under Wine, recognises the board, and then
its own HID service dies at the first feature-report call — before one protocol byte is
written.** No vendor frame was captured; the capture logs prove the gap, not the protocol.

## 1. What worked

| step | result |
|---|---|
| isolated prefix | `re/analysis/capture/prefix` (fresh `wineboot -i`, ~840 MB after install) |
| installer | `EPOMAKER_v4_setup_3.2.31_WIN2026109.exe` is NSIS; **`/S` worked on the first try** (never needed `/silent`, `/verysilent`, `/quiet`) |
| install location | `C:\users\ravi\AppData\Local\Programs\EPOMAKER Driver v4\EPOMAKER Driver v4.exe` (325 MB) |
| display | host has no `$DISPLAY`; `xvfb-run -a -s "-screen 0 1600x1000x24"` was enough (installed `xorg-server-xvfb`) |
| app start | Electron renders; splash `Welcome To EPOMAKER Driver / Searching for Devices... / V: 3.2.31` |
| vendor daemons | `iot_manager_rs.exe` (gRPC-Web on 127.0.0.1:6015) and `common_hid_rs.exe` (gRPC on 127.0.0.1:3838) both start |
| board discovery | the vendor stack **does** find the keyboard and creates its device object (see §3) |
| board health | our own tool never lost the board; reads and the post-capture backup answered normally |

Wine never got a real X display from the host, and `wineboot` hung once when it tried to
offer Gecko/Mono — fixed by `WINEDLLOVERRIDES="mscoree,mshtml="` and a clean prefix.

## 2. What did not work

* capture sessions produced **zero `HIDIOCSFEATURE` ioctls**. Three runs, all with
  `tools/capture-vendor.sh --filter 3151:5030`:

  | log | timeout | wall clock | HIDIOCSFEATURE | HIDIOCGFEATURE | ioctls seen |
  |---|---|---|---|---|---|
  | `session1.strace` | 90 s | 2026-12-01T22:49:36Z → 22:51:07Z | 0 | 0 | 15 RDESC / 30 RDESCSIZE / 30 VERSION |
  | `run2.strace` | 120 s | 2026-12-01T23:02:33Z → 23:04:35Z | 0 | 0 | 15 RDESC / 30 RDESCSIZE / 30 VERSION |
  | `run3.strace` | 180 s | 2026-12-01T23:06:04Z → 23:09:06Z | 0 | 0 | 15 RDESC / 30 RDESCSIZE / 30 VERSION |

  Every `hidraw` line is descriptor enumeration (Wine's winebus probing each interface),
  never a report. `hidraw5/6/7` = the three collections of 3151:5030.
* `--keep-copy` / `--no-copy` made no difference; the copy runs from `Z:\…`, resources resolve.
* the UI never leaves `Searching for Devices...` (checked at 45 s, 55 s, 90 s and through
  Chromium's own remote-debugging page in a fourth run).
* running `iot_manager_rs.exe` alone reproduces the failure without Electron, so the UI is
  not the culprit.

## 3. Where the vendor stack stops (the actual finding)

`iot_manager_rs.exe` run alone (`re/analysis/capture/iot-manager-direct.log`) gets this far:

```
✅ HID GRPC Connected
✅ HID Update Filters Success; Total: 547
✅ Start Device Monitoring Success!  -Client ID: 1
Attempting to start gRPC-Web server on 127.0.0.1:6015
🚀 HID Filters: IotDeviceFilter { device_type: Vendor,   vendor_id: 12625, product_id: 20528,
     usage: 1, usage_page: 65535, interface_number: Some(1), reports: [report_count: 0, Input] }
🚀 (3151|5030) Vendor Device is created and started to listen
🚀 HID Filters: IotDeviceFilter { device_type: Keyboard, vendor_id: 12625, product_id: 20528,
     usage: 2, usage_page: 65535, interface_number: Some(2),
     reports: [IotReport { report_id: 0, report_count: 64, report_type: Feature }] }
❌ HID GRPC Failed to Get Feature Report: status: 'The service is currently unavailable'
❌ HID GRPC Failed to Send Feature Report: status: 'The service is currently unavailable'
❌ HID GRPC Failed to Send Feature Report: status: 'The service is currently unavailable'
```

Timestamps of those failures come from the gRPC metadata in the same log:
`Tue, 01 Dec 2026 23:09:24 GMT` (get) and `23:09:26`/`23:09:27 GMT` (sends).

So the vendor's *intent* is exactly our transport: report id 0, 64-byte **feature** report,
usage page `0xFFFF`, usage 2, interface 2 — the same collection our codec uses. Its first
`GetFeatureReport` (the identify step) is answered by its own HID service with `UNAVAILABLE`,
i.e. `common_hid_rs.exe` stops serving when it is asked to touch the device.

Facts narrowing the cause:

* `common_hid_rs.exe` run alone stays up and listens on 3838 (`common-hid-direct.log`:
  `开始监听 HID 设备事件 (Windows)... / 正在监听 HID 设备插拔...`), so it is not a startup crash.
* it opens every `hidraw` node `O_RDWR` and closes them; it never issues a feature ioctl.
* the vendor's HID filter list (13 kB protobuf, 547 entries) **does** contain
  `vid 0x3151 / pid 0x5030` twice and `pid 0x5038` twice — the board is not being filtered out.
* `hidraw7`'s report descriptor is `06 ff ff 09 02 a1 01 … 95 40 75 08 b1 02` = usage page
  0xFFFF, usage 2, 64-byte feature — the exact collection the vendor filter names.
* under `strace`, `iot_manager` panics at `src/main.rs:91`
  (`Failed to start common_hid_rs.exe: "Failed to connect to CommonHid: transport error"`)
  because ptrace slows the child past the supervisor's connect deadline; that is why the
  strace-based capture can never even reach the phase where the app tries to talk.

Conclusion: the block is inside `common_hid_rs.exe` (Rust + `hidapi-rs`) when hidapi talks to
a vendor-defined collection through Wine's winebus/HID stack. Nothing on the wire is
affected, and nothing about the protocol can be learned until that call returns.

## 4. Frame list

Empty. No vendor feature report reached `/dev/hidraw5|6|7` in any session, so there is no
timestamped frame to list. The raw evidence is in `session1.strace`, `run2.strace`,
`run3.strace` (grep `HIDIOC` → 75 descriptor ioctls each, zero report ioctls).

## 5. Our frame vs vendor frame, per action

| action | our frame (gen2) | vendor frame observed | verdict |
|---|---|---|---|
| identify | `8f 00 00 00 00 00 00 70` | none emitted (GetFeatureReport returned UNAVAILABLE) | vendor tried, never reached the wire |
| keymap read, profile 1, page 0 | `8a 01 ff 00 00 00 00 75` | none | not reached |
| keymap write, profile 1, slot 3 | `0a 01 03 00 00 01 00 f0` + `04 00 00 00` | none | not reached |
| LED param write | `07 …` cksum at byte 8 | none | not reached |
| relay `F6`/`F7`/`FE 08` | per `re/analysis/native-agent/REPORT.md` | none (no dongle attached; wired 3151:5030 only) | not exercised |

Transport-level agreement is nevertheless confirmed by the vendor's own filter print: report
id 0, 64-byte feature report, usage page `0xFFFF`, usage 2 — identical to
`crates/epomaker-hid` (`REPORT_LEN`, report id prefix). The payload bytes remain unverified.

## 6. Safety / state verification

* pre-capture: `./target/debug/epomaker backup 0x3151 0x5030 --family gen2 --allow-partial --out proofs/pre-capture.epbk`
  → 6 regions, 4 supported (`per_key_lighting` and `settings` echo, unsupported on this board),
  identity `3151:5030 EPOMAKER G84 HE [ROYUAN gen2]`, 184.1 KB.
* post-capture: `./target/debug/epomaker keymap-read 0x3151 0x5030` → full keymap, all slots
  answer (`re/analysis/capture/keymap-after.txt`), plus a second backup
  `proofs/post-capture.epbk`.
* `./target/debug/epomaker diff proofs/pre-capture.epbk proofs/post-capture.epbk` →
  `nenhuma mudança semântica / 0 mudança(s) em 6 região(ões)`. **No restore was needed.**
* our tool never wrote during the capture window: only read-only backups/reads, before and
  after. The vendor app itself never got as far as a write.

## 7. Artifacts

| file | what |
|---|---|
| `session1.strace`, `run2.strace`, `run3.strace` | strace of the app, 90/120/180 s, no report ioctls |
| `iot-manager-direct.log`, `iot-direct2.log` | `iot_manager_rs.exe` alone: filter dump, device creation, UNAVAILABLE |
| `common-hid-direct.log` | `common_hid_rs.exe` alone: starts, listens on 3838, no device I/O |
| `iot.strace`, `iot2.strace`, `iot*.out` | supervisor under ptrace: connect-timeout panic at main.rs:91 |
| `grpc-2.jsonl`, `grpc-hook*.json` | renderer gRPC capture (AddDeviceFilter body with 3151:5030), CDP |
| `winebus.log`, `app-stdout*.log` | app stdout/errors |
| `keymap-after.txt` | post-session keymap read |
| `*.sh`, `cdp-*.py` | the harnesses used (`session.sh` is the one-shot capture) |

Reproduction:

```bash
# install (once)
chmod +x re/analysis/capture/wine-run.sh
re/analysis/capture/wine-run.sh 420 wine \
  re/vendor/epomaker_win/EPOMAKER_v4_setup_3.2.31_WIN2026109.exe /S

# capture attempt
re/analysis/capture/session.sh 120 run4          # strace + xvfb-run + parse
tools/capture-vendor.sh --parse-only --filter 3151:5030 --summary re/analysis/capture/run4.strace

# the daemon-only reproduction that shows the real failure
re/analysis/capture/iot-direct.sh 30 /tmp/iot.log
```

## 8. What would unblock it

Run `common_hid_rs.exe` under a Windows VM (or Wine + a debugger on the child) and catch the
panic/abort that follows the first `GetFeatureReport` on usage page `0xFFFF`/usage 2. On a
real Windows host the same app should emit `8f …` within a second of the device appearing;
that log is the missing artifact.
