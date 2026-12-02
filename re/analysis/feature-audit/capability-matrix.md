# Capability matrix — which board supports what

**Scope.** Every capability flag that can be extracted per model from the
catalogue and the vendor records, for all 59 records in
`crates/epomaker-registry/data/inventory.json` (48 distinct
model/class pairs; the difference is direct + receiver rows of the same mouse,
two HE60 Wireless USB pairs and three HE30 PRO pairs).

**Why a per-model table.** A feature existing in the driver does not mean a
board has it. Our catalogue stores no capability data beyond the config class,
the USB ids and a Chinese description, so the matrix below merges three sources
and marks anything the catalogue cannot answer.

## Sources and how each cell was filled

| Source | What it contributes |
|---|---|
| `crates/epomaker-registry/data/inventory.json` | USB ids, `configClass`, `wirelessVid/Pid` (12 rows), `connectionMode` (16 rows), prose description |
| `crates/epomaker-registry/data/model-config.json` | class-derived `magneticAxis`, `oled`, `sled`, `knob`, `profileCount`, `maxDKSKeys`, macro strategy |
| `re/vendor/index-DOA6YhL7.js` (HUB bundle, `AD=OD([...])`) | the 59 device records and the config class each one instantiates (`config:new XX`); the class bodies carry the flags |
| `re/vendor/app_v4/.../js/index.e985458e.js` (desktop app, `N7=[...]`) | 632 vendor device records with `layer`, `magnetism`, `other.knobKeyCodes`, `other.screen`, `other.travelSetting`, `other.sleepBT`, `sideLightLayout`, `keyboardLanguageType` |
| `crates/via-registry/assets/*.json` | VIA matrix geometry and key count for the ten QMK boards |
| `crates/*-codec/` | what each protocol family can express at all (family sections below) |

Matching between catalogue and the desktop-app record is by `productNum` → `id`.
Only **12 of the 59 rows** have such a record, so 47 rows carry class-level flags
but no per-model layer/screen/knob/travel data. That is the main reason for the
`—` cells.

## Legend

| Mark | Meaning |
|---|---|
| `Y` | present, from a vendor record or config class |
| `N` | explicitly absent in the config class |
| `—` | not modelled / no data — **not** "no" |
| `Y*` | inferred: the stack supports it, but the per-model flag is missing |
| `8K (desc)` | stated in the catalogue prose only, not in a flag |
| `declared` | the prose mentions a screen, but no size or flag exists |
| `?` | the family has the capability but this model's value is unknown |

`Profiles` is the onboard profile count; `Layers` is the keymap layer count from
the desktop-app record. They are different things and they do differ (HE75 V2:
4 profiles, 2 layers). `VIA matrix` is rows × cols / keys.

## Per-model matrix

#### RoyuanYc500

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| KiiBOOM Cybrix30 | PE | 4 | 4 | N | — | — | Y | — | N | Y | Y | — | Y* | Y | Y* | 15 | — | — | n/a | — | — |
| EPOMAKER RT85 | OE | 4 | — | Y | — | — | Y | — | Y | N | Y | — | Y* | Y | — | 15 | — | — | n/a | Y | — |
| EPOMAKER Glyph | AE | 4 | — | Y | — | — | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | Y | — |
| EPOMAKER RT100 Pro | jE | 4 | — | Y | — | — | Y | — | N | N | Y | — | Y* | Y | — | 15 | — | — | n/a | Y | — |
| EPOMAKER RT75 | ME | 3 | — | Y | declared | — | Y | — | N | N | Y | — | Y* | Y | — | 15 | — | — | n/a | Y | — |
| EPOMAKER HE75 V2 TMR | $E | 4 | 2 | N | — | Y | Y | — | Y | Y | Y | — | Y* | Y | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE75 V2 | QE | 4 | 2 | N | — | Y | Y | — | Y | Y | Y | — | Y* | Y | Y | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE75 Mag | IE | 4 | 4 | N | — | — | Y | — | N | Y | Y | — | Y* | Y | Y | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE60 Wireless | XE | 4 | 4 | N | — | — | Y | — | N | Y | Y | — | Y* | Y | Y* | 15 | — | — | n/a | — | — |
| EPOMAKER HE60 Wireless | XE | 4 | 4 | N | — | — | Y | — | N | Y | Y | — | Y* | Y | Y* | 15 | — | — | n/a | — | — |
| EPOMAKER G84 HE JIS | FE | 4 | 4 | N | — | — | Y | — | Y | Y | Y | — | Y* | Y | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE108 | eD | 4 | 4 | N | — | — | Y | — | N | Y | Y | — | Y* | Y | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE68 Lite | qE | 4 | 4 | N | — | — | Y | — | Y | Y | — | — | — | — | Y | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE68 Mag | YE | 4 | 4 | N | — | — | Y | — | N | Y | — | — | — | — | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER TH80 V2 | kE | 4 | — | N | — | — | Y | — | Y | N | Y | — | Y* | Y | — | 15 | — | — | n/a | — | — |
| <unnamed 3151:5048> | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | n/a | — | — |
| <unnamed 3151:504a> | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | — | n/a | — | — |
| EPOMAKER Click Lite | yk | 8 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | — | PAW3311 ≤12000 | — | — |
| EPOMAKER Click | Ek | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K | PAW3950 ≤30000 | — | — |
| EPOMAKER Click | Ek | 8 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K | PAW3950 ≤30000 | — | — |

#### RoyuanGen2

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| EPOMAKER G84 HE | kD | 4 | 4 | N | — | — | Y | — | Y | Y | Y | — | Y* | Y | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE65 V2 TMR | ZE | 4 | 4 | N | — | Y | Y | — | N | Y | Y | — | Y* | Y | Y* | 15 | — | 8K–125 | n/a | — | — |
| EPOMAKER HE75 Mag | LE | 4 | — | N | — | — | Y | — | N | Y | — | — | — | — | Y* | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 81 V4 | RE | 3 | — | N | — | Y | Y | — | N | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 64 | zE | 3 | — | Y | declared | — | Y | — | N | N | — | — | — | — | — | 15 | — | — | n/a | Y | — |
| KiiBOOM Phantom 98 | BE | 8 | — | N | — | Y | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 68 | VE | 4 | — | N | — | — | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 21 | HE | 8 | — | N | — | Y | Y | — | N | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 81 V2 | UE | 3 | — | N | — | Y | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Phantom 81 V3 | GE | 3 | — | N | — | Y | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Breeze 75 | WE | 3 | — | N | — | Y | Y | — | Y | N | — | — | — | — | — | 15 | — | — | n/a | — | — |
| KiiBOOM Cybrix 29 | KE | 4 | — | N | — | Y | Y | — | N | Y | — | — | — | — | Y* | 15 | — | — | n/a | — | — |

#### RoyuanCh585

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| EPOMAKER EM5 PRO | Wk | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K | ? | — | — |
| EPOMAKER EM5 PRO | Wk | 8 | — | N | declared | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K | ? | — | — |
| EPOMAKER Click Lite | yk | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K (desc) | PAW3311 ≤12000 | — | — |
| EPOMAKER Click | Ck | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K (desc) | PAW3311 ≤12000 | — | — |
| EPOMAKER Click | Ck | 8 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K (desc) | PAW3311 ≤12000 | — | — |
| EPOMAKER EM3 | Ak | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K (desc) | ? | — | — |
| EPOMAKER EM3 | Ak | 8 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K (desc) | ? | — | — |
| EPOMAKER EM5 | Pk | 8 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K (desc) | ? | — | — |
| EPOMAKER EM5 | Pk | 8 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K (desc) | ? | — | — |

#### Ruilianwei

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| HE60 Lite | CL | 1 | — | N | — | — | Y | — | N | Y | — | — | — | — | Y | 10 | 6KRO toggle | 8K–125 | n/a | — | — |
| EPOMAKER HE30 PRO | ML | 1 | — | N | — | — | Y | — | Y | Y | — | — | — | — | Y | 10 | 6KRO toggle | 8K–125 | n/a | — | — |
| EPOMAKER HE30 PRO | ML | 1 | — | N | — | — | Y | — | Y | Y | — | — | — | — | Y | 10 | 6KRO toggle | 8K–125 | n/a | — | — |
| EPOMAKER HE30 PRO | ML | 1 | — | N | — | — | Y | — | Y | Y | — | — | — | — | Y | 10 | 6KRO toggle | 8K–125 | n/a | — | — |

#### QmkVia

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Epomaker Galaxy100 | vU | 5 | — | N | — | Y | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 6×19/101k |
| Epomaker Split70 | kU | 4 | — | N | — | Y | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 10×9/72k |
| Epomaker Luma84 | AU | 5 | — | N | — | — | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 6×16/84k |
| Epomaker Luma100 | VU | 5 | — | N | — | — | Y | — | N | — | Y | Y | Y* | Y | — | 16 | — | — | n/a | — | 6×19/100k |
| EPOMAKER Split65 | jU | 4 | — | N | — | Y | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 12×9/69k |
| Kiiboom Cybrix 16 | SU | 4 | — | N | — | Y | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 5×4/19k |
| KiiBOOM Jade75 | CU | 4 | — | N | — | — | Y | — | N | — | Y | Y | Y* | Y | — | 16 | — | — | n/a | — | 6×15/80k |
| KiiBOOM LOOP 65 | FU | 4 | — | N | — | — | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 5×15/70k |
| KiiBOOM LOOP 75 | RU | 4 | — | N | — | Y | Y | — | N | — | Y | Y | Y* | Y | — | 16 | — | — | n/a | — | 6×15/86k |
| KiiBOOM Moonshadow V2 | IU | 4 | — | N | — | — | Y | — | N | — | — | — | — | — | — | 16 | — | — | n/a | — | 6×15/82k |

#### OemSdk

| Model | cfg | Profiles | Layers | OLED | Screen | Knob | RGB/LED | RGB matrix | SLED | Mag/HE | 2.4G | BT | Batt | Dongle | RT | Macros | NKRO | Poll | DPI | Lang | VIA matrix |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Epomaker Nex Pro | kj | 4 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | 8K | PAW3395 ≤26000 | — | — |
| Epomaker Nex Pro | kj | 4 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | 8K | PAW3395 ≤26000 | — | — |
| EPOMAKER Nex LITE | LN | 3 | — | N | — | — | single-zone | — | N | N | — | — | — | — | — | 15 | — | — | ? | — | — |
| EPOMAKER Nex LITE | LN | 3 | — | N | — | — | single-zone | — | N | N | Y | — | Y* | Y | — | 15 | — | — | ? | — | — |

## Per-family capability (from the codecs)

### RoyuanYc500 — 20 catalogue rows (gen1, 容园 v1)

`royuan-codec` (yc500 side) can express: keymap pages (128 slots, 4-byte slots),
Fn layer, macros (read/write, 15 slots), per-key and SLED LED parameters,
profile switch, debounce, sleep timers (four values incl. BT/2.4G deep sleep),
auto-OS, firmware revision, factory reset and the OLED user-picture pages.
It cannot express: report rate — the yc500 base defines no `SET_REPORT` at all —
and it has no NKRO command; `SET_KBOPTION` is a vendor no-op on this family, so
nothing sends it. There is no TFT text, no BT radio control and no battery read.

Unverifiable per model here: keymap layer count, screen size, knob (only the two
HE75 V2 rows have it, from the app record), BT and battery. Only 10 of the 20
rows match a vendor per-model record.

### RoyuanGen2 — 12 catalogue rows (YC500 V2 / `ZE`, `kD`)

Same `royuan-codec`, gen2 side, plus what yc500 lacks: `SET_REPORT` with the
8K/4K/2K/1K/500/250/125 Hz table, the five-field `SET_KBOPTION` (OS, Fn index,
anti-mistouch, RT stabiliser, WASD swap), ten keymap pages and a different
user-picture header. Still no NKRO command and no TFT text.

The HE65 V2 is the only record whose whole vendor surface is verified end to
end: layer 4, magnetic, SLED off, OLED off, knob yes,
`Ry5088_MLCY_EPOMAKERHE65Pro`, class `ZE`, 4 profiles, report rate yes. The G84
HE also has a desktop-app record (layer 4, magnetic, SLED on, no knob). The
other 10 rows have class-level flags but no per-model vendor record, so layer
count, screen, knob and BT stay unverified (the Phantom prose names a screen on
the 64 and knobs on five models, without a size or a flag our catalogue can
carry).

### RoyuanCh585 — 9 catalogue rows (5 mouse models)

`ch585-codec` expresses DPI blocks and slots (with a DPI range that is
validated, not guessed), polling rate up to 8 kHz under a policy, macro slots,
the dongle transport (`F6`/`F7`/`FC` wrap), receiver LED, battery query and
version info. It does not carry a keyboard keymap or a full lighting model:
the mouse LED payload is explicitly unsupported in the crate.

Unverifiable per model: the sensor and therefore the DPI ceiling for the EM3,
EM5 and EM5 PRO (the class declares no `sensorType`; only the Click rows name
PAW3311/PAW3950). Polling shows 8 kHz from the catalogue prose for four models
whose class flag says `isSupport8KPolling:false`, so the flag and the prose
disagree and the row keeps both (8K (desc) vs 8K).

### Ruilianwei — 4 catalogue rows (HE60 Lite, HE30 PRO ×3)

`ruilianwei-codec` is the richest HE stack we have: identification with a
capability bitmap, keymap (2 layers × 132 keys), 10 macro slots, trigger module
(travel, rapid trigger, calibration, travel test), profile select (up to 4 on
the HE30 PRO), 40 advanced-key slots (DKS/MT/TGL/RS), ADC stream, SOCD, per-key
shaft type, lighting, and a 6-key/NKRO toggle in `settings`. Report rate is by
divisor: 1000/500/250/125 Hz.

Conflict to resolve: the config class offers an 8K–125 option list and the table
shows `8K–125`, but the codec's `report_rate` module documents only
1000/500/250/125 Hz. One of the two is wrong; until a real HE30 PRO answers, the
polling cell is optimistic.

Unverifiable: which of the three HE30 PRO rows is a distinct board (same
`ML` class, three USB pairs), and whether HE60 Lite has the screen/knob/none of
the above — no vendor device record exists for any of the four rows.

### QmkVia — 10 catalogue rows

`via-codec` covers the public VIA protocol completely: dynamic keymap
(layers × rows × cols), macro buffer and macro count, layer count
(`GET_LAYER_COUNT 0x11`), encoder slots (`GET_ENCODER 0x14`), layout options,
switch-matrix state, firmware/keycodes version and bootloader jump. The ten
`via-registry/assets/*.json` files give the matrix geometry (6×15 for LOOP 75 and
Moonshadow, 12×9 for Split65, etc.) and the key count, which is the `VIA matrix`
column.

Not expressible through VIA, and therefore not verifiable from the bundle:
per-key RGB (VIA lighting rides a custom channel this crate does not implement),
OLED, battery, BT and polling rate — those are firmware features. VIA does
report the layer count at runtime, so the `Profiles` column here is the vendor
class value (4–5), not a firmware fact.

Three of the ten are tri-mode in prose (Luma100 BT ×5, Jade75 BT/2.4G/USB,
LOOP 75 BT/2.4G/USB); the other seven show `—` for 2.4G and BT because nothing
in the VIA asset or the catalogue says otherwise.

### OemSdk — 4 catalogue rows (Nex Pro ×2, Nex LITE ×2)

`oemsdk-codec` splits in two. The Nex Pro speaks the native 16-byte frame
(report ID 8) over a flash register map: DPI slots (PAW3395, up to 26000),
polling rate, battery, per-button macros, fire key, lighting, pairing and angle
tuning. The Nex LITE goes through the vendor's WASM SDK with its own 8-byte
header (report ID 6, commands 0x02/0x03/0x06/0x07/0x09/0x0a/0x81); the crate
reproduces the framing but the semantics above that layer are the SDK's.

Unverifiable: the Nex LITE sensor and DPI ceiling (no `sensorType` in the class,
`?` in the table), and whether the LITE exposes 8 kHz — the class says no and
the catalogue prose says nothing.

## Count of models per capability

| Capability | Rows with it | Where it comes from |
|---|---|---|
| Onboard profiles | 57 rows with a count (4 profiles × 28, 8 profiles × 14, 3 profiles × 8, 1 profiles × 4, 5 profiles × 3) | config class `keyMappingConfig.profileCount` |
| Keymap layers | 12 rows (10 × 4 layers, 2 × 2 layers) | desktop-app device DB `layer` |
| OLED | 5 (EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, KiiBOOM Phantom 64) | class `oledConfig.isSupportOLED` |
| Screen (TFT/segment) | 3 declared, 0 with a size (EPOMAKER RT75, KiiBOOM Phantom 64, EPOMAKER EM5 PRO) | catalogue prose only |
| Knob/dial | 15 | app DB `knobKeyCodes` (3), prose (11), HE65 override (1) |
| RGB/LED | 41 keyboards + 16 single-zone mice | class `ledConfig` |
| RGB matrix size | 0 | nowhere — not modelled |
| Side LED (SLED) | 16 | class `sledConfig.isSupportSLED` |
| Magnetic/HE switches | 18 | class `magneticAxisConfig.isSupportMagneticAxis` |
| Wireless 2.4G | 25 | `wirelessVid/Pid`, `wirelessForm`, `connectionMode`, prose |
| Bluetooth | 3 (Epomaker Luma100, KiiBOOM Jade75, KiiBOOM LOOP 75) | prose only |
| Battery | 25 (inferred from wireless) | no per-model flag |
| Dongle/receiver | 25 (same set as 2.4G) | `wirelessVid/Pid`, `connectionMode` |
| Rapid trigger / sub-lift | 18 magnetic rows (7 with an explicit travel/fire flag, 11 inferred from the magnetic stack) | app DB `travelSetting`, class `rtSensitivity`/`travelTest` |
| Macro slots | 57 rows (16 × 10, 15 × 43, 10 × 4) | class `macroConfig.maxMacros`; 15 is the base default |
| NKRO | 4 rows — 6KRO toggle only (EPOMAKER HE30 PRO, HE60 Lite) | RuiLianwei `settings` module |
| Polling rate | 26 rows (13 × 8K–125 keyboards, 6 × 8K mice, 7 × 8K stated only in prose) | class `otherSettingsConfig.supportReportRate`, `mouseConfig.isSupport8KPolling` |
| DPI | 8 rows (4 × PAW3311 ≤12000, 2 × PAW3950 ≤30000, 2 × PAW3395 ≤26000); 8 unknown; 43 n/a | class `mouseConfig.sensorType` + codec sensor table |
| Display language | 5 (the OLED/screen boards) | class `oledConfig.isSupportLanguage`, app DB `screen.canSwitchLanguage` |

## Capabilities our catalogue does not model

These exist in the vendor records or in the codecs but have no field in
`inventory.json` / `model-config.json`, so no consumer of the registry can ask
for them:

1. layer count (keymap layers, distinct from onboard profiles)
2. screen presence / size / type
3. per-key RGB matrix size
4. knob/dial (except the HE65 V2 override)
5. Bluetooth radio
6. battery
7. dongle / receiver pairing
8. rapid trigger and sub-lift per model
9. macro count
10. NKRO
11. polling-rate options
12. DPI / sensor model
13. display language
14. hot-swappable switch type

Two of these are outright broken rather than merely absent:

- **`knob`** — `model-config.json` reports `knob: false` for 58 rows because
  `isSupportKnob` does not exist in the HUB bundle; the only `true` comes from
  `record-overrides.json` for the HE65 V2. The real source is
  `other.knobKeyCodes` in the desktop-app record, which covers 3 of our rows and
  60+ vendor boards.
- **`wireless`** — `re/tools/extract_models.py` has an `isSupportWireless…`
  regex, but the bundle contains no such flag, and the extracted value is never
  written to `model-config.json`. Wireless presence today is only inferable from
  `wirelessVid/Pid` (12 rows) or `connectionMode` (16 rows).

Recommended fields to add per record: `layers`, `screen{kind,w,h,language}`,
`knob`, `rgb{per_key,matrix_size,side}`, `switch{type,hot_swap}`,
`wireless{radio_2g4,bt,battery,dongle}`, `rt{sublift,fire_press_mm,fire_lift_mm}`,
`macros{count,max_actions}`, `nkro`, `polling_hz[]`, `dpi{sensor,max}`, `language`.

## Data-quality notes

- `docs/FEATURE-MATRIX.md` does not exist in this tree; this report is the only
  per-model capability document.
- Two rows are unnamed and empty (`3151:5048`, `3151:504a`, device ids 20552 and
  20554) — they carry ids only, and every capability cell is `—`.
- The `RGB matrix` column is empty for all 59 rows: the vendor stores a layout
  *symbol* (`lightLayout: b`), never a count of LEDs, and no VIA asset carries a
  `rgb_matrix` block. Per-key RGB size cannot be recovered from what is on disk.
- `Click` appears three times with two different classes (`Ek` 8K and `Ck`
  8K-not-declared) and `Click Lite` twice; the class flag and the prose disagree
  on whether the CH585 mice poll at 8 kHz.
- Polling for yc500 boards is `—` by protocol, not by missing data: the yc500
  family has no report-rate command.
