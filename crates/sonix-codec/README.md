# sonix-codec

Wire-format codecs for **Sonix SN32F2xx** keyboards sold as Epomaker / Ajazz /
Aula boards — the `0x0C45:0x8009` and `0x0C45:0x800A` devices that the parent
`epomaker-linux` registry does not cover (AK820 Pro ANSI, Aula / Epomaker
F108 Pro, AK980-class boards).

This crate **never opens a HID device**. It encodes and decodes bytes, and every
sequence is driven through the `HidTransport` trait that the caller implements
(hidapi, libusb, gousb, a pcap replay, a test double). That is what makes the
protocol verifiable without hardware, and it is why the test suite runs on CI.

```
cargo test          # 107 tests, no hardware, no /dev/hidraw access
```

## Why detection is by usage page and not by PID

`0C45:800A` is used by at least two incompatible command sets. From
`aksclx/ak820pro-modder` `docs/PROTOCOL.md:12-13`: "Commands must be selected by
endpoint profile, not PID or OS alone", and `docs/MACOS-800A.md:25-26`: "A
device counts as this profile only if it exposes FF13 and no FF67."

`InterfaceDescriptor` therefore has **no VID/PID field**. Classifying by PID is
not discouraged in this crate — it is unrepresentable.

| Rule | Result |
|---|---|
| `0xFF13` present, `0xFF67` absent | `Profile::FeatureFf13` — control on `0xFF13`, screen data on `0xFF68` |
| `0xFF67` present (even alongside `0xFF13`) | `Profile::WebAa55` — control on the first of `0xFF68/0xFF80/0xFF60/0xFF00/0xFF01/0xFF1B`, TFT on `0xFF67` |
| Neither | `Error::UnknownProfile`, listing the pages that were seen |
| `0xFF67` but no control page | `Error::AmbiguousProfile` — never guessed |

`PIDS_OBSERVED` exists for logs only; no function accepts a PID.

## Two framings

| | Family B (`FeatureFf13`) | Family A (`WebAa55`) |
|---|---|---|
| Control report | 64-byte feature report, report ID 0 | 64-byte frame, report ID 0 |
| Framing | `04 <cmd> <sub>`, LE u16 at bytes 8–9 | `0xAA`, cmd at 1, len at 2, addr LE at 3–4, last flag at 6 |
| Payload per frame | 64 (or none, for raw packets) | 56 |
| Reply | echoes `04 <cmd>`, status 1 at byte 3 | `0x55` magic, cmd echo, len, addr |
| Screen data | 4096-byte pages, interrupt EP OUT, ack `01 5a 02 00` | 4096-byte chunks on a 4104-byte output report, 8-byte header `AA 50 … 50 06`, ack cmd 65 |
| Pacing | 35 ms before each write, 50 ms before each read | 10 ms between chunks |

USB control-tuple constants (`transport::ControlRequest`) are exactly the ones
in `parsiya/f108-pro` `ai-docs/hid-protocol.md:229-236`:

```
SET_REPORT  bmRequestType 0x21  bRequest 0x09  wValue 0x0300  wIndex <iface>  len 64
GET_REPORT  bmRequestType 0xA1  bRequest 0x01  wValue 0x0300  wIndex <iface>  len 64
```

## Feature matrix

`●` implemented and tested · `◐` encoder present but not exposed as supported ·
`—` not implemented

| Feature | Family B (`0xFF13`) | Family A (`AA/55`) | Notes |
|---|---|---|---|
| LEDPARAM (mode/speed/brightness/colour) | ● | ● | 20 modes; Off→SingleOn/brightness 0 and Static→Breath/speed 0 on B |
| Per-key colour bank | ● 576 B, 9 raw 64-B reports | ● 512 B, 10 × 56-B pages | second delimiter order per board |
| Per-key colour, 96-key map | ● 384 B → 7 × 56-B pages | ● same plan | pacing mandatory |
| LCD/TFT upload | ● 240×135, 4096-B pages, ack-gated | ● 128×128, 4096-B chunks, cmd-65 ack | |
| Keymap write | ● 576-B raw table (ANSI) | ● 512 B, 10 frames | B slot order published for ANSI; ISO refused with `Error::AnsiOnly` |
| ACK decoding | ● control ack + page ack | ● response frame | |
| Device info | — | ● 48-byte `GET_DEVICE_INFO` | B has no decoded equivalent |
| Battery | ● `20 01`, FF = wired/full | ● byte 17 of device info | |
| Clock / sleep timer | — | — | layouts documented upstream, not encoded here |
| Macros | — | — | |
| Bootloader / DFU | — | — | **not implemented for any profile** |
| 2.4 GHz / Bluetooth transport | ● `05` lighting / `09` macro, 32- or 64-B receiver | ● same | single-packet order; macro chunk on the 32-B receiver refused (sources contradict) |

`Profile::capabilities()` returns this table as booleans so a UI can gate
controls instead of matching on strings.

## Exact constants and where they came from

Every constant in the source carries its upstream `file:line`. The load-bearing
ones:

| Constant | Value | Upstream |
|---|---|---|
| `PACKET_LEN` | 64 | `ai-docs/hid-protocol.md:157-170` |
| `HEADER_LEN`, `PAYLOAD_PER_PACKET` | 8, 56 | `protocol.rs:22`, `docs/HANDOFF.md:171` |
| `USAGE_PAGE_CONTROL_FEATURE` | `0xFF13` | `docs/MACOS-800A.md:15` |
| `USAGE_PAGE_TFT_BULK` | `0xFF67` | `docs/PROTOCOL.md:24`, `device.rs:81` |
| `USAGE_PAGE_TFT_DATA` | `0xFF68` | `docs/MACOS-800A.md:16` |
| `WEB_TFT_REPORT_LEN` | 4104 | `docs/PROTOCOL.md:203-204` |
| `WEB_TFT_CHUNK_MAGIC` | `0x0650` | `docs/PROTOCOL.md:194-200` (0.7.0-beta shipped `0x064F`) |
| `WEB_TFT_ACK_CMD` | 65 | `docs/PROTOCOL.md:205` |
| `CMD_IMAGE_HEADER` | `0x72`, slot at 2, pages at 8–9 | `ai-docs/hid-protocol.md:555` |
| `PageAck::MAGIC` | `01 5A 02 00` | `ai-docs/hid-protocol.md:571` |
| `LCD_PAGE_ACK_TIMEOUT_MS` | 300 | `ai-docs/lcd-upload-investigation.md:79` |
| `FEATURE_FRAME_BYTES` | 64 800 (240×135×2) | `ai-docs/hid-protocol.md:530` |
| `WEB_TFT_FRAME_BYTES` | 32 768 (128×128×2) | `docs/PROTOCOL.md:165` |
| `FEATURE_MAX_FRAMES` | 141 | `ai-docs/lcd-upload-investigation.md:391-397` |
| `WEB_KEYMAP_BYTES` / `FEATURE_KEYMAP_BYTES` | 512 / 576 | `per_key_rgb.rs:15-21`, `docs/MACOS-800A.md:237` |
| `FEATURE_BANK_BYTES` / blocks | 576 / 9 | `docs/PER-KEY-RGB.md:63`, `legacy_rgb.rs:167-176` |
| `KEY_96_MAP_BYTES` / pages | 384 / 7 | 96 × 4, chunked at 56 (`docs/HANDOFF.md:171-172`) |
| `PageType::Macro` | 6 | `docs/PROTOCOL.md:302-311` (4 is `SYSTEM_KEY`) |
| `Pacing::FEATURE_VENDOR` | 35 / 50 / 300 ms, 10 attempts | `ai-docs/hid-protocol.md:245`, `docs/MACOS-800A.md:57-59`, `legacy.rs:160-178` |
| `BATTERY_QUERY` | `20 01`, no `04` prefix | `legacy.rs:299-303` |

## Pacing is not optional

- Family B: 35 ms before every feature write is the vendor's `cmd_delaytime`
  (`config.xml`), and `docs/MACOS-800A.md:58-59` records the final `04 02`
  being refused or ignored without it. A START answered `FF` or with an
  all-zero report is retried every 300 ms for up to ten attempts; after a
  session that ended without COMMIT the keyboard refuses everything for ~2 s.
- `04 02` (COMMIT) must precede `04 F0` (FINISH): FINISH straight after data
  answers `FF` and leaves the keyboard unusable for ~2 s. `FeatureSession`
  always attempts FINISH, including after a failure.
- Per-key colour pages are paced individually; the upstreams both recorded a
  SAVE rejected when only one side of the delay was applied.
- LCD pages need no extra delay beyond the transport's own, but every page must
  be acknowledged before the next one is written.

## What is missing

- **Bootloader / DFU.** Nothing here enters or talks to the ISP path. PID
  `0x7140` is hidden behind pins under the spacebar; `PID_BOOTLOADER` is
  exported so callers can *exclude* it. `capabilities().bootloader` is false for
  every profile.
- **Family-B keymap, macros, clock, sleep, device info.** The `04 11` / `04 27`
  576-byte table now has a published **ANSI** order: `key_index == light_index`,
  144 slots of 4 bytes, slot position `key_index × 4`
  (`gha-projects/ak820-mac docs/PROTOCOL.md:78-113`;
  `parsiya/f108-pro ai-docs/key-map.md:5-16,20-160`). `encode_ansi_keymap`
  writes it from key names and `Profile::FeatureFf13.capabilities().keymap` is
  true for ANSI. **ISO has no table** (`docs/MACOS-800A.md:139`) and is refused
  with `Error::AnsiOnly`, not shifted. Macros, clock and device info stay as
  before.
- **The 384-byte / seven-page per-key map is derived, not captured.** 384 = 96
  keys × 4 bytes and the page split follows the documented 56-byte chunking
  rule, but no upstream publishes a capture of a 96-key board.
- **The colour-bank delimiter disagrees between boards.** `legacy_rgb.rs:88`
  (AK820 ANSI) writes `AA 55` at 574–575; `pkg/aula/perkey.go:224-225` (F108
  Pro) writes `55 AA`. Both are hardware-confirmed on their own hardware, so
  `BankFlavour` makes it a parameter instead of picking a winner.
- **Family-B image slot is a parameter, not a fact.** Slot 1, 2 and 3 are all
  used by community tools; 3 was acknowledged but did not persist on one ANSI
  800A (`docs/MACOS-800A.md:117-127`). `DEFAULT_IMAGE_SLOT` is 1.
- **Family-A TFT ack is unverified.** `docs/PROTOCOL.md:206` says whether the
  cmd-65 ack arrives on `0xFF67` at all is not hardware-verified, so
  `execute_web` takes an `expect_ack` flag and there is a pacing fallback.
- **Family-B ISO layouts** have no LED index table. The ANSI table is the only
  verified one.
- **No hardware validation of this crate.** Every fixture is a byte string from
  upstream documentation or captures. Nothing here has been executed against a
  keyboard, by design.
- **Wireless.** The 2.4 GHz path is now modelled as its own single-packet
  protocol in `src/wireless.rs`: report ID 0, order `05` (lighting) / `09`
  (macro), length, chunk, body from byte 4
  (`parsiya/f108-pro ai-docs/hid-protocol.md:399-419`,
  `ai-docs/macro-protocol.md:165-188`,
  `gha-projects/ak820-mac docs/receptor-24g.md:29-40`). The 32-byte `0xFDFD`
  receiver has a byte-31 sum and only 27 body bytes, so a 28-byte macro chunk is
  refused there instead of truncated; the 64-byte `0xF108` receiver has no sum
  and carries the chunk. Bluetooth is still a separate HID stack and is not
  modelled.

## Layout

```
src/profile.rs       descriptor → profile, capabilities
src/transport.rs     HidTransport trait, control-request constants, pacing
src/wireless.rs      2.4 GHz single packet (05 lighting / 09 macro), both receivers
src/frame.rs         both framings, trailer orders, chunk maths
src/session.rs       START → preamble → data → COMMIT → FINISH, busy retry
src/lighting.rs      LEDPARAM encode/decode for both profiles
src/keymap.rs        slot encoding, 512-B page write, 576-B raw table
src/perkey.rs        colour maps, 384-B 7-page plan, 576-B bank, pacing
src/lcd.rs           stream encoders, page plans, ack-gated executors
src/ack.rs           control ack, page ack, response frames
src/device_info.rs   48-byte device info, family-B battery
tests/upstream_vectors.rs   full-packet fixtures from both repos
```

## Attribution and licence

MIT. See `LICENSE`.

Protocol knowledge, byte layouts and the capture fixtures are adapted from two
MIT-licensed projects; no code was copied verbatim, but the constants are
theirs and are cited at every definition:

- **wsclx/ak820pro-modder** (MIT, © 2026 wsclx) — `docs/PROTOCOL.md`,
  `docs/MACOS-800A.md`, `docs/PER-KEY-RGB.md`, `docs/HANDOFF.md`,
  `crates/ak820-protocol/src/{protocol,legacy,legacy_rgb,legacy_tft,device,capabilities}.rs`.
  The feature-report profile, the 576-byte bank, the ANSI LED transitions and
  the `04 72` image sequence originate there.
- **parsiya/f108-pro** (MIT, © 2026 Parsia "CryptoGangsta" Hakimian) —
  `ai-docs/hid-protocol.md`, `ai-docs/lcd-upload-investigation.md`,
  `ai-docs/device-info.md`, `pkg/aula/{device,lighting,perkey,lcd,transport}.go`.
  The 64-byte feature report on interface 3, the 4096-byte interrupt page
  transport, the `01 5a 02 00` ack and the 240×135 panel format originate there.

This crate is a standalone package (`[workspace]` in `Cargo.toml`) so that it
stays MIT and reusable even though the tree it lives in is GPL-3.0-or-later.
Combining the two is fine; the reverse is not.
