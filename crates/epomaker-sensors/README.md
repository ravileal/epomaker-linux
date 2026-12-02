# epomaker-sensors

Linux system metrics packed into the `0x22` (`SET_OLEDOPTION`) system-info
panel, byte for byte what the vendor's Windows `system_info_hid_rs.exe` sends.
No HID: the crate hands back 64 bytes and the caller writes them.

## Sources

| panel field | Linux source | notes |
|---|---|---|
| disk available / total | `statvfs(3)` | `f_bavail` / `f_blocks` × `f_frsize`; reserved blocks count as used |
| RAM used / total | `/proc/meminfo` | used = `MemTotal - MemAvailable`, the `free -b` definition |
| CPU usage | `/proc/stat` | busy fraction of the delta between two reads, 0..=100 |
| CPU temperature | hwmon `coretemp` / `k10temp` / `zenpower` | `Tctl` > `Tdie` > `Package id 0` > `Tccd1`; other drivers ignored |
| network out / in | `/proc/net/dev` | cumulative since boot, only hardware uplinks (`device` in sysfs) |
| GPU temperature / utilization | NVML (`nvml` feature) | **not** in the frame: the vendor layout has no GPU byte |

Bridges, veth pairs, Docker links, WireGuard and tun interfaces are excluded
from the network sum: on a host that runs containers, counting them would
double the traffic that already crosses the physical NIC. A host whose only
uplink is a tunnel therefore reports the network fields as unavailable rather
than as the tunnel's own counters.

## Honesty rules

* A metric that cannot be read is packed as `0` and named in
  `Sample::unavailable()`. The JSON report carries the same list.
* `MemAvailable` missing is an error, not a `MemFree + Buffers + Cached`
  approximation that reads low.
* A motherboard or `acpitz` sensor is never used as a stand-in for the CPU
  package temperature; a machine with no CPU hwmon driver reports the
  temperature as unavailable.
* Counters that did not advance (window shorter than one jiffy) yield no CPU
  reading instead of a fake `0 %`.
* Values outside a plausible range (e.g. a temperature in the millions) are
  dropped, not clamped into a believable number.

## Library

```rust
use std::time::Duration;

let sample = epomaker_sensors::sample(std::path::Path::new("/"), Duration::from_millis(250));
let frame: [u8; 64] = sample.frame();
assert_eq!(frame[0], 0x22);
```

`Sample` keeps the raw figures (`f32` percent, `u64` bytes) next to the packed
`Panel`, so a UI can show the exact byte counts while the keyboard gets GiB.

## Inspect without hardware

```
cargo run -p epomaker-sensors -- --json
cargo run -p epomaker-sensors --features nvml -- --json --mount /home --interval-ms 500
```

Human output by default; `--json` prints `panel`, `frame_hex`, `unavailable`,
`metrics` and any read problems.

## Frame layout

| byte | field |
|---|---|
| 0 | `0x22` |
| 7 | `0xFF - (bytes 0..=6)` |
| 8..10 | disk available, LE u16 GiB |
| 10..12 | disk total, LE u16 GiB |
| 12..14 | RAM used, LE u16 GiB |
| 14..16 | RAM total, LE u16 GiB |
| 16 | CPU usage, u8 % |
| 17 | CPU temperature, u8 °C |
| 18..20 | network out, LE u16 GiB |
| 20..22 | network in, LE u16 GiB |

Bytes 1..6 and 22..63 are zero. GiB values round half up like the vendor's
`Math.round(bytes / 1024³)` and saturate at `u16::MAX`.

Tests: `tests/snapshot.rs` pins the literal 64 bytes, `tests/capture.rs`
replays a real capture from this machine (`tests/data/`).
