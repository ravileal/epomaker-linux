# Impersonating the HE65 V2 (3151:5030) so the vendor app talks to us

**Verdict.** The vendor stack does connect to the fake and does send its identify
request, and it gets the real board's answer back — that much is captured and
proven at the USB layer. Everything after the identify is blocked by the vendor
daemon itself: `common_hid_rs.exe` stops serving its gRPC API the moment the
identify exchange completes (`status: The service is currently unavailable`),
so no keymap page read, no slot write, no second frame ever leaves the app. One
unique vendor frame was captured (`8f 00 00 00 00 00 00 70`), twice, from two
independent runs.

Two devices were built for this and both are in `crates/uhid-sim`:

| binary | what it is | outcome |
|---|---|---|
| `uhid-vendor` | UHID (virtual) device: usage page `0xFFFF`, usage 2 and 1, report id 0, 64-byte feature | **cannot match**: Wine reports `interface_number = -1` for every UHID device, the vendor filter demands 2 |
| `usb-hid-gadget` | real USB device on `dummy_hcd` + FunctionFS, 3 HID interfaces, `MI_02` | **matches**: Wine enumerates `HID\VID_3151&PID_5030&MI_02`, the vendor sends identify and receives the answer |

`frames_captured = 2` records — the same identify frame, once per run (1 unique frame).

## 1. Why the UHID device can never match

The vendor's filter is applied inside `common_hid_rs.exe` against `hidapi`'s
`HidDeviceInfo`, which on Windows carries `interface_number` parsed out of the
HID device interface path (`&mi_XX`). Wine builds that path from the parent
enumerator:

```
+hid: hidraw_device_create dev … node "/dev/hidraw7", desc {vid 3151, pid 5030, version 0409,
      interface 2, is_hidraw 1, bus_type 1, bus_id 00030000},   <-- real board
+hid: hidraw_device_create dev … node "/dev/hidraw9", desc {vid 3151, pid 5030, version 0000,
      interface 2, is_hidraw 1, bus_type 1, bus_id ffffffff},   <-- UHID fake
+hid: get_device_usb_info Failed to get USB udev device.
+hid: bus_create_hid_device desc {… interface 2 …}, parent L"hidraw"
```

A UHID device is `/sys/devices/virtual/misc/uhid/…` with no USB parent, so
`get_device_usb_info()` fails, the parent id degenerates to `hidraw`, and the
HID child is named `HID\VID_3151&PID_5030\…` — no `&MI_02` — so hidapi reports
`interface_number = -1`. The device path for the real board is
`HID\VID_3151&PID_5030&MI_02\…`, i.e. `interface_number = 2`.

The vendor's own filter table (decoded from the `AddDeviceFilter` protobuf in
`re/analysis/capture/grpc-2.jsonl`, 548 entries) always carries
`interface_number` — the distribution is `1 → 260`, `2 → 211`, `-1 → 62`,
`0 → 15` — and the two `3151:5030` entries are exactly:

```
{ device_type: Vendor,   vid 12625, pid 20528, usage 1, usage_page 65535, interface 1 }
{ device_type: Keyboard, vid 12625, pid 20528, usage 2, usage_page 65535, interface 2 }
```

So a virtual node that reports `-1` is invisible to this app, no matter how
faithful its report descriptor is. udev properties (`ID_BUS`, `ID_USB_INTERFACE_NUM`,
`ID_PATH`) were tried on the UHID node and changed nothing: Wine asks for a real
USB *parent* device, not for properties.

## 2. The gadget that does match

`usb-hid-gadget` creates a `dummy_hcd` gadget through FunctionFS. It publishes
three HID interfaces, so the kernel assigns `bInterfaceNumber` 0/1/2:

| interface | descriptor | endpoint | kernel node |
|---|---|---|---|
| 0 | boot keyboard | IN 0x81 | `/dev/hidraw9` |
| 1 | `06 ff ff 09 01 … 85 05 … 81 02 c0` (vendor listener, RID 5, 31-byte input) | IN 0x82 | `/dev/hidraw10` |
| 2 | `06 ff ff 09 02 a1 01 … 95 40 75 08 b1 02 c0` (config, RID 0, 64-byte feature) | IN 0x83 | `/dev/hidraw11` |

Kernel confirms the topology and the host-side round trip:

```
hid-generic 0003:3151:5030.0412: hiddev103,hidraw11: USB HID v1.11 Device
  [EPOMAKER HE65 V2] on usb-dummy_hcd.0-1/input2
```

```
$ HIDIOCSFEATURE(65) 8f 00 00 00 00 00 00 70 …
$ HIDIOCGFEATURE(65) -> 00 8f 59 0d 00 00 00 00 09 …
```

Wine sees a USB parent this time, and `wineusb` creates the interface nodes the
filter names:

```
HID\VID_3151&PID_5030&MI_01\2&…   HID\VID_3151&PID_5030&MI_02\2&…
```

For the capture the real board's hidraw nodes were hidden from Wine
(`mount --bind /dev/null /dev/hidraw5|6|7`, host-side input untouched) so the
only matchable `3151:5030` was the fake.

## 3. Frames the app sent

`frames.usb.jsonl`, two runs, identical content:

| # | ts (UTC) | direction | bytes (64, report id 0) | our answer |
|---|---|---|---|---|
| 1 | 2026-12-01T23:56:11.949Z | SET_REPORT, value `0x0300` (Feature), index 2, len 64 | `8f 00 00 00 00 00 00 70` + 56×`00` | `8f 59 0d 00 00 00 00 09` + 56×`00` |
| 2 | 2026-12-01T23:56:12.000Z | GET_REPORT, value `0x0300`, index 2, len 64 | — | `8f 59 0d 00 00 00 00 09` + 56×`00` |
| 3 | 2026-12-01T23:57:30.953Z | SET_REPORT (second run) | `8f 00 00 00 00 00 00 70` | same |
| 4 | 2026-12-01T23:57:31.003Z | GET_REPORT (second run) | — | same |

Wine's own trace of the same exchange (run with `WINEDEBUG=+hid`):

```
HidD_SetFeature file …, report_len 65.
hid_internal_dispatch write feature report id 0 length 64:
  00000000  8f 00 00 00 00 00 00 70 00 …
hid_internal_dispatch read feature report id 0 length 64:
  00000000  8f 59 0d 00 00 00 00 09 00 …
```

That is the whole vendor traffic. No `8a` page read, no `0a` slot write, no LED
frame — because the HID service dies between the identify answer and the next
request (section 5).

## 4. Vendor frame vs our frame, per action on connect

| action (as the app performs it) | vendor frame | our frame | verdict |
|---|---|---|---|
| device add, Vendor filter (usage 1, iface 1) | none (input listener only) | we publish the collection; 32-byte keepalive input reports every 250 ms | matches, no feature traffic expected |
| device add, Keyboard filter (usage 2, iface 2) | none | collection published | matches (`MI_02`) |
| identify: `SET_REPORT` | `8f 00 00 00 00 00 00 70` | answered with the real board's bytes `8f 59 0d 00 00 00 00 09` | **byte-exact, captured** |
| identify: `GET_REPORT` (the answer) | — | `8f 59 0d 00 00 00 00 09` | **byte-exact, captured** |
| keymap page read | *never sent* | would answer `8a <profile> ff <page> <len> <last> 00 <ck>` + 56 bytes | not reached (app blocked itself) |
| slot write | *never sent* | would echo the frame back as status | not reached |
| LEDPARAM read/write | *never sent* | `87 …` / echo | not reached |
| unknown opcode | — | neutral frame (opcode kept, payload zero, valid checksum) so a future session keeps going | untested against the app |

Note on the checksum: the real identify answer ends in `09`, while
`0xFF - sum(bytes 0..7)` would be `0A`. Our fake reproduces the board's byte
(`09`) instead of "fixing" it — that is why the capture matches the hardware.

## 5. What the app does that we do not (and why the session ends)

The app's connect sequence is short and finished: filter match → identify
(`SET` then `GET`) → **then its own daemon stops answering**. The client logs:

```
🚀 HID Filters: IotDeviceFilter { device_type: Keyboard, …, interface_number: Some(2), … }
❌ HID GRPC Failed to Get Feature Report: status: 'The service is currently unavailable'
❌ HID GRPC Failed to Send Feature Report: status: 'The service is currently unavailable'
```

Facts around that line:

* `common_hid_rs.exe` stays alive but never serves another call (checked at 28 s:
  the process is there, every RPC returns UNAVAILABLE). It is a hang, not an exit.
* The same happens with the physical board, and also before any USB traffic is
  possible there — i.e. it is not caused by our descriptors or by Wine's HID
  layer. It is the vendor's own HID service, and it survives the identify only
  as far as the USB round trip.
* Wine delivered both halves of the exchange (trace above), so the transport is
  not the blocker at that point.

What the app therefore does *not* reach, and what we cannot compare yet:

* no keymap page read (`8A`), so the "profile/page" ordering (read base layer
  first, then Fn, then LEDPARAM) is still unverified;
* no slot write, so the "write then read-back" ordering is unverified;
* no second identify, no version/handshake frame beyond `8F`;
* the Vendor listener interface is never written by the app (it only listens),
  so the relay `F6`/`F7`/`FE 08` paths stay untested.

Missing handshakes are *not* the reason for the stop: there is no frame the app
sent that we failed to answer. The stop is upstream of the protocol, inside the
vendor daemon.

## 6. Fallbacks tried, in the order the task asked

| attempt | result |
|---|---|
| UHID fake (`uhid-vendor`) + full Electron app | app runs, no daemon log in its stdout, 0 frames |
| UHID fake + `iot_manager_rs.exe` (daemon only) | 0 frames — device never matches (`interface_number = -1`) |
| UHID fake isolated from the real board (mount namespace) | filters load (547), no device matches, 0 frames |
| udev properties to make the UHID node look USB | rejected by Wine: it needs a USB *parent*, not properties |
| `WINEDLLOVERRIDES=mscoree,mshtml` (needed for `wineboot`, as in `RUN.md`) | no effect on HID matching |
| **real USB gadget on `dummy_hcd` + FunctionFS** (`usb-hid-gadget`) | **device matches `MI_02`; vendor identify captured and answered** |
| same, daemon only | same: identify captured, then the daemon's gRPC goes UNAVAILABLE |
| gadget with interface 1 muted (not HID, so the Vendor listener cannot match; `GADGET_MUTE_LISTENER=1`) | identify still sent and answered, daemon still dies → the hang is not the listener thread |
| gadget answering `GET_REPORT` with a report-ID-prefixed buffer (`GADGET_SHIFT=1`, in case the caller indexes `buf[1]`) | identical failure → not a reply-layout problem |

## 7. Reproduction

```bash
# 1. build
cargo build -p uhid-sim --bins            # uhid-vendor, usb-hid-gadget

# 2. real USB fake (root: configfs + functionfs + UDC)
sudo modprobe libcomposite dummy_hcd
sudo ./target/debug/usb-hid-gadget --log re/analysis/capture/uhid/frames.usb.jsonl --seconds 600

# 3. hide the physical board from Wine only (typing is unaffected: hidraw ≠ evdev)
for n in 5 6 7; do sudo mount --bind /dev/null /dev/hidraw$n; done

# 4. run the vendor daemon (or the full app) in the capture prefix
cd "re/analysis/capture/prefix/drive_c/users/ravi/AppData/Roaming/EPOMAKER Driver v4/iot_manager"
WINEPREFIX=… WINEDLLOVERRIDES="mscoree,mshtml" WINEDEBUG=+hid \
  xvfb-run -a wine iot_manager_rs.exe

# 5. restore
for n in 5 6 7; do sudo umount /dev/hidraw$n; done
sudo pkill -f usb-hid-gadget; sudo modprobe -r dummy_hcd
```

The UHID path (kept for protocol work that does not involve Wine):

```bash
./target/debug/uhid-vendor --log frames.jsonl --seconds 600
```

`crates/uhid-sim/tests` plus `cargo test -p uhid-sim` cover the HE65 handler
(identify bytes, page reads, slot writes, neutral unknown opcode, counters) and
the existing ROYUAN firmware.

## 8. Artifacts

| file | what |
|---|---|
| `frames.usb.jsonl` | every control transfer the gadget saw, with UTC timestamps: `created`, `enable`, `setup`, `set-report`, `get-report`, `summary` |
| `iot.usb1.log`, `iot.usb2.log` | daemon runs against the gadget: filters, "Vendor Device is created", the UNAVAILABLE sequence |
| `frames.mute.jsonl`, `iot.mute.log` | interface 1 muted: identify still captured, daemon still dies |
| `frames.shift.jsonl`, `iot.shift.log` | report-ID-prefixed reply: identical failure |
| `app.usb1.log` | full Electron app against the gadget |
| `iot.gadget1.log` | first successful daemon run (gadget, real board still visible) |
| `../grpc-2.jsonl` | the 548-entry filter table this report decodes |
| `run-capture.sh`, `iot-capture.sh`, `isolate.sh`, `probe-winebus.sh` | the harnesses used |

## 9. Where this leaves the protocol work

The transport question is answered: a fake board can be made to look exactly
like the physical one to this app, and the app will happily send its identify
and read the answer. Everything else is stuck behind the vendor daemon's own
crash/hang after that exchange — the same failure that blocked the first
capture, so it is not a limitation of the fake. The next lever is not on the
device side: it is to keep `common_hid_rs.exe` alive across the identify
(Windows VM, or a debugger on the child) and then rerun `usb-hid-gadget`, which
is already able to answer `8A`, `0A`, `87` and unknown opcodes.
