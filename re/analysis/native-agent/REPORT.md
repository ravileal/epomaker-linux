# Native agent layer — what the four Rust daemons actually carry

Scope: `re/vendor/app_v4/resources/app/iot_manager/{iot_manager_rs,common_hid_rs,keyboard_monitor_service,rhythm_service}.exe`
(PE32+ x86-64, Rust, MSVC toolchain, 22.5 MB total). Static analysis only: `objdump -d`,
`strings -a -t x`, a hand-written PE parser (`tools/pe.py`, section/RVA/string/xref), a
byte-immediate scanner (`tools/byte_imm.py`). Binaries were not executed. No symbols
(`nm`: "no symbols"), no PDB, no COFF symbol table.

## 0. Verdict (read this first)

The four binaries are a **transport layer, not a protocol implementation**. They know
`F6/F7/8F/FE`, the BLE `0x55` envelope, and a 64/65-byte report size; they know **no**
keyboard/mouse command opcode, no `led_param`, no `pairing`, no `dongle3`, no `rgb_bar`,
no `pcdriver`, no `sonix`, no `ch585`, no `yc500`, no `xhc416`-specific command table.

Of the 11 JS-visible commands that lack a payload, the native layer supplies **2 partially**
(the `0x97`/`0x99` wireless mirroring and envelope) and **9 nothing**. It additionally
supplies **4 transport commands with exact bytes** that the JS enumeration does not pin
down (BLE `0x55` envelope with 65-byte/kind-6 request, `F6 <type>` with its 3-value table,
`F7`↔`77` relay mirroring, `FE 08` two-step), plus one plausible (`0x8F` identify prefix).

The payload of every LED / RGB / pairing command is therefore built in JS and arrives at
the daemon as an opaque `bytes` field (`iot_manager.IotManager/ControlDeviceLight`,
`ControlDeviceLightInfo{light: bytes}`) — the daemon has nothing to encode it with.

## 1. Architecture evidence (why there are no opcode tables)

| Fact | Evidence |
|---|---|
| `iot_manager` is a gRPC supervisor + device I/O loop, not a keyboard driver | module paths `src\io_ry_device\{ry_device,ry_dongle,ry_vendor,ry_hid_ble,ry_office,ry_xhc416,codec}.rs`, `src\io_hid\{hid_client,hid_normal,device_connect}.rs`, `.rdata` @ 0x4d4190 / 0x4d4c40 / 0x4e5b68 |
| HID access is delegated to `common_hid_rs.exe` on 127.0.0.1:3838 | `/hid.HidService/{Write,GetFeatureReport,SendFeatureReport,ListenToReports}` @ 0x4d3eb8..0x4d3fa8 |
| Light payload is opaque to the daemon | `/iot_manager.IotManager/ControlDeviceLight` @ 0x4f8830; proto field name `light` inside `ControlDeviceLightInfo` @ 0x4ded28 |
| Music/rhythm does no colour math natively | `iot_manager` is a *client* of `rhythm_service` (`[RhythmClient] … RHYTHM GRPC Get Stream` @ 0x4d5280..): FFT bands (`num_bands, fft_size, gain, tilt_factor, attack_frames`, 0x352610) go straight to the UI |
| No dynamic plugin loading | the only `LoadLibraryA` site (0x140488764) loads `dbghelp.dll` (0x566d10) for backtraces; "light plugin" is an in-process trait object selected per device type |
| No checksum is appended by the daemon | every frame builder examined stores only caller bytes and a length; the only checksum-ish strings in the corpus belong to sled ("read a message with a bad checksum with header"), not HID |

Device type is a 3-valued enum at `0xe8(%dev)`: `0` = wired, `1` = 2.4 GHz dongle,
`2` = BLE. Two independent places branch on it identically (0x140072710, 0x140076bc0).

## 2. Frames actually present in the native code

| # | Command | Bytes (exact) | Where | Confidence |
|---|---|---|---|---|
| F1 | BLE envelope | `55` + caller payload; request struct carries capacity **65 (0x41)** = 1 prefix byte + 64-byte report and I/O kind **6** (output report), where feature builders carry capacity **64 (0x40)** and kind **0** | 0x14005a15b (write 0x55 at [0], memcpy payload at [1]), 0x14005a1dc (0x41), 0x1400727fb (`cmpb $0x2,0xe8` → kind 6 only for BLE) + 0x140072833 (0x41); 0x140076bff (guarded by `cmpb $0x2,0xe8(%r15)`); 0x140240d80 | proven |
| F2 | set device type `0xF6` | `F6 <t>`, len **2**, feature report **64 (0x40)**; `t` = byte of the constant `0x000D050A` selected by device type: 0→`0A`, 1→`05`, 2→`0D` | 0x14006c03c (`movb $0xf6,0x28`), 0x14006c031 (`mov $0xd050a,%eax; shr %cl`), 0x14006c040 (second byte), 0x14006c04b (len 2), 0x14006c05f (0x40) | proven bytes; message " Failed to set device type!" at 0x4d478b (no xref — reached via tracing metadata) |
| F3 | dongle relay poll `0xF7` / BLE mirror `0x77` | first byte `F7` when type==1, `77` when type==2; reply is matched on the same first byte and on `reply[1] != 0` | select: 0x14007268b, 0x140072722, 0x140072b0e (`mov $0xf7,%al` / `mov $0x77,%bl`); matcher: 0x1400725e5 (`cmpb $0xf7,(%r9)`), 0x140072625 (`cmpb $0x77`), flag 0x1400726b7, 0x140072b26 | proven |
| F4 | receiver control `0xFE` | two-step: `FE 08` (len 2) then `FE 08 08 00 01` + 5 more bytes, len **10** | 0x14006619b (`movb $0xfe,0x8c0`), 0x1400661a2 (`08`), 0x140066173 (`movw $0x8,0x8c2` → [2]=08, [3]=00), len 2 @ 0x1400661b0; then 0x140066227 (`movb $0x1,0x8c3`), len 0x0A @ 0x140066255, 64-byte report @ 0x1400661cd. Duplicate monomorphisation: 0x140066922. Tail bytes [4..9] are buffer content, not provably zeroed | proven bytes; semantics unknown |
| F5 | identify `0x8F` | frame starts `8F 00`, followed by `00/01` and `01` fields in the same struct; 20-byte (0x14) buffer field | 0x140074486 (`movw $0x8f00,0x98`), 0x140074490, 0x14007447b (`0x14`); second copy 0x140074541 (`movb $0x8f,0x92`, `movw $0x100,0x94`, `movb $0x1,0x96`); dup 0x140236e24/0x140236edf | plausible (opcode proven, contiguous layout not) |

Reply-side field map recovered from the relay reply parser (0x14006ccf6..0x14006cd56),
for a reply buffer of length ≥7:

| index | test / use |
|---|---|
| [1] | `== 1` → flag bit (stored twice, 0xc and 0x14 of the result struct) |
| [2] | numeric byte → 0x8 |
| [3] | numeric byte → 0x10 |
| [4] | `== 0` → flag 0xd |
| [5] | `== 0` → flag 0x15 |
| [6] | `== 1` → flag 0xe and 0x16 |

This is the only place in the four binaries where a *received* frame is decomposed by
index. It is a status/flag reply, not a command payload.

Sizes: `0x40` (64) is stored as the report size by every feature builder
(0x1400648cf, 0x140064b54, 0x1400661cd, 0x14006c05f, 0x14006cb48, 0x14006e4ee, …);
`0x41` (65) appears only where the BLE request is built with I/O kind 6 (0x1400532b2,
0x140053528, 0x140054d95, 0x14005a1dc, 0x140072833).

Loose end, recorded but not explained: one BLE init path emits three 1-byte writes,
`56`, `0C`, `0E` (0x140053228, 0x140053245, 0x14005325f), each as its own 1-byte
request before the 65-byte frame at 0x1400532b2. No receiver evidence exists for it,
so it is listed as an observation, not a command.

## 3. Correlation with the JS enumeration

`re/analysis/js/opcodes.json`: 9-byte frames, `frame[7] = 255-(sum[0..6])` (Bit7) or
`frame[8]` (Bit8), 128 distinct opcode values. The native layer confirms the *envelope*
(9-byte frame padded into a 64-byte feature report; 0x55 + 65 bytes for BT) and nothing
above it.

| Command | Family | Evidence | Confidence | Bytes where derivable | Live check |
|---|---|---|---|---|---|
| SET_LEDPARAM `0x17` | CH585 | opcode absent from all four binaries (no `movb/cmpb $0x17`, no `0x17` byte store in .text; no "led" strings) | none | — | send `17 …` (Bit7 cksum) as 64-byte feature report, report ID 0, and diff the LED; repeat over the dongle with `0x97` |
| SET_LEDPARAM `0x97` | CH585 (2.4 GHz) | F3 proves the daemon maps one relay opcode to `op & 0x7F` for BLE (`F7`→`77`) and keeps the high bit on 2.4 GHz; `0x97` is `0x17 + 0x80`, the same relation, and the daemon forwards it untouched | plausible | `97 …` first byte, 9-byte frame, `frame[7]=0xFF-(sum[0..6]&0xFF)`, inside 64-byte report | send `97 …` through the dongle and read back `87/97` echo + observe LED change; compare with `0x17` sent wired |
| SET_LEDPARAM `0x19` | CH585 | same as `0x17`: byte absent | none | — | same probe with `19`, Bit7 and Bit8 checksum variants |
| `0x1A` | CH585 | byte absent (only appears as the integer 26 in unrelated code) | none | — | sweep `1A` with zero payload and watch for a non-echo reply |
| GET_LEDPARAM `0x99` | CH585 (2.4 GHz) | mirror argument as `0x97`; reply layout unknown | plausible | `99 …`, checksum `frame[7]` | call `99` and expect `04 02 04 08 ff ff ff`-style body like the gen2 `0x87` answer |
| CH585 pairing / DongleEnterPair | CH585 | zero hits for `pair` outside memchr (`packedpair.rs`); no `DongleEnterPair`, no `0x05/0x06` OEM opcodes | none | — | send OEM `05` (DongleEnterPair) and `06` (GetPairState) 16-byte Nex frames from JS and watch the dongle LED blink |
| OEM PCDriverStatus (`XA`=2) | Nex/OEM SDK | OEM SDK is 16-byte `cmd,0,addrHI,addrLO,len,payload,crc` frames built entirely in JS (`tj`/`nj`/`rj` in bundle.pretty.js @76680); no such bytes or names in the daemons | none | (JS: `crc=(85-sum[0..14]&255)-8&255` at [15]) | already executable from JS; confirm on hardware that cmd 2 returns status, then mirror the 16-byte frame in Rust |
| SetDongleRGBBar (24) | Nex/OEM SDK | as above; no `rgb`, `bar`, `dongle3` strings | none | — | send cmd 24 with 10-byte payload `[idx,r,g,b,…]` variants and observe the bar |
| SetDongle3RGB (44) | Nex/OEM SDK | as above | none | — | cmd 44, sweep payload length 3..10, watch the 3-zone bar |
| Sonix 2.4 GHz | Sonix SN32F2xx | no `sonix`/`sn32`/`0c45`/`ff13` anywhere; no `0xAA` byte store in .text | none | — | hold for the SN32 path: capture with usbmon while the Windows app drives an AK820 Pro dongle |
| Sonix BLE | Sonix SN32F2xx | only the generic BT envelope (F1) applies; Sonix legacy uses 0xFF13 feature/output reports, absent here | none | — | capture BLE output reports (`0x55`-prefixed 65-byte) and check whether Sonix uses the same envelope at all |

Counting rule: 16 rows above = 4 proven (F1–F4) + 3 plausible (F5, `0x97`, `0x99`) +
9 none. Rows counted as "proven" require exact bytes and a length in the binary;
"plausible" requires the first byte plus a transport rule that pins the envelope.

## 4. What the binaries do NOT contain (negative evidence)

- **No command names**: 0 occurrences of `led_param|ledparam|receiver_led|pairing|rgb_bar|dongle3|pcdriver|sonix|sn32|ch585|yc500|ry5088|ruilian|rlw` in 104k strings across the four binaries.
- **No opcode byte stores**: of 17728 byte-store immediates in `iot_manager` only `0x55` (3), `0x8F` (2), `0xF6` (1), `0xFE` (3) are protocol bytes (`0x56` appears twice in the BLE init path, see loose end); `0xF9..0xFF` at 0x140354cde..0x140354df3 are a variable-length integer (protobuf-style) encoder, not HID. `common_hid_rs`, `keyboard_monitor_service` and `rhythm_service` contain **no** protocol byte at all (their high-byte stores are `0x7B/0x7D/0x80/0xFF` discriminants and masks), and `0xAA` is stored nowhere in any of the four.
- **No `0x17 / 0x19 / 0x1A / 0x97 / 0x99`** as byte immediate in any `.text`.
- **No `0xFC` / `0xF1` HID write**: the single `0xFC` store (0x140354d5b) is part of the same protobuf-style varint encoder; the relay `FC` step documented for the dongle is JS-side only.
- **No checksum routine**: nothing computes `255-(sum&0xFF)` over a frame; the daemon does not append a check byte.
- **No VID/PID**: filters arrive at runtime (`AddDeviceFilter{vendor_id,product_id,usage,usage_page,interface_number}`, proto fields @ 0x4dfe70).
- **No string xrefs for the log messages** (`F7 wait read timeout!` @ 0x4d46bb, `24G Dongle Receive Vendor Commond:` @ 0x4d449c, `Failed to set device type!` @ 0x4d478b): they are reached through tracing metadata structs in `.rdata`, which is why `strings`-only analysis found the byte values but never the code.

## 5. Live verification plan (generic, applies to every row)

1. `epomaker scan` to bind the config collection (`ffff/02`, usage 2, 64-byte feature, report ID 0); note the device type (wired / 24G / BLE) because F2 and F3 branch on it.
2. For a *feature* path: build the 9-byte frame, pad to 64, `HIDIOCSFEATURE`, then `HIDIOCGFEATURE` — echo of the opcode is **not** a reply (measured earlier on the HE65 V2), require a differing body.
3. For the *dongle* path: send `F7` padded, poll until `reply[1] != 0`, then `F6` with `[10]`, then the keyboard frame, then `F7` until `reply[0] == 1`, then `FC` — exactly the JS relay, now for the CH585 opcodes.
4. For BLE: prepend `0x55`, send 65 bytes as output report, collect the reply from input reports (F1).
5. For `0xF6` (F2): send `F6 0A`, `F6 05`, `F6 0D` in turn and watch which one the device accepts (a rejected type shows up as a timeout, per " Failed to set device type!"). **Do this on a device you can re-flash**: `F6` writes a device-type register.
6. For the OEM SDK (Nex) rows: everything is already in JS (`nj`, 16-byte frame, crc at [15]); re-verify on hardware rather than from these binaries.
7. Always capture with `usbmon`/Wireshark alongside, so the claim is the wire bytes, not the intended bytes.

## 6. Reproduction

```sh
cd re/vendor/app_v4/resources/app/iot_manager
objdump -d --no-show-raw-insn iot_manager_rs.exe > /tmp/iot.dis
strings -a -t x -n 5 iot_manager_rs.exe > /tmp/iot.str
# byte immediates that matter
grep -nE 'movb +\$0x(55|8f|f6|fe)|cmpb +\$0xf7|mov +\$0x(77|f7),%' /tmp/iot.dis
python3 re/analysis/native-agent/tools/byte_imm.py 97,17,99,19,1a ./raw
python3 re/analysis/native-agent/tools/find_xref.py "F7 wait read timeout!"
```

Artifacts kept: `raw/strings_*.txt`, `raw/*.dis.txt`, `tools/pe.py` (PE + RIP-xref),
`tools/byte_imm.py`, `tools/find_xref.py`.
