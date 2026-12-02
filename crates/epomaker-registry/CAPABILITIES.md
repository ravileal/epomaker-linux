# Per-model capabilities

One record per catalogue row (`data/capabilities.json`), for the 14 capabilities the
catalogue did not model. Every value carries its vendor source and one of three
confidences: **vendor_record** (a per-model vendor record), **class_inference** (the
config class the row instantiates, shared by every model of that class) or **unknown**
(nothing on disk answers it).

## Sources

| Source | What it contributes |
|---|---|
| `re/vendor/bundle.pretty.js` | the 49 config classes the 59 records instantiate: `oledConfig`, `sledConfig`, `magneticAxisConfig.triggerKeyStroke`, `macroConfig.maxMacros`, `otherSettingsConfig.reportRateOptions`, `mouseConfig.sensorType/dpiConfig`, `keyboardOption` flags |
| `re/vendor/index-DOA6YhL7.js` | the same bundle minified (line numbers in `bundle.pretty.js` are the readable citation) |
| `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:365` (`N7=[...]`, 632 records) | per-model `layer`, `other.knobKeyCodes`, `other.travelSetting` (travel/deadzone/firePress/fireLift), `other.isSwitchReplaceable` + `supportedSwitchTypes`, `other.screen`, `keyboardLanguageType` |
| `crates/epomaker-registry/data/inventory.json` | USB ids, `wirelessVid/Pid`, `connectionMode`, Chinese prose (knob, BT, screen, magnetic) |
| `crates/epomaker-registry/data/model-config.json` | class chain, used as fallback for the G84 HE whose `kD` body lives outside the HUB chunk |
| `crates/ruilianwei-codec/src/` | the only NKRO control (6KRO/NKRO toggle) and the 1k/500/250/125 Hz report-rate divisor |

Only **12 of the 59 rows** have a desktop-app record, matched by `productNum` → `id`;
that is why layer count, per-model travel ranges and hot-swap types stop at 12 rows.

## Count per capability

| Capability | vendor_record | class_inference | unknown | rows with a value |
|---|---|---|---|---|
| Keymap layers (`layers`) | 12 | 0 | 47 | 12 / 59 |
| Screen (panel + size) (`screen`) | 0 | 5 | 54 | 5 / 59 |
| Per-key RGB matrix (LED count) (`rgb_matrix_size`) | 0 | 0 | 59 | 0 / 59 |
| Knob / dial (`knob`) | 15 | 0 | 44 | 15 / 59 |
| Bluetooth radio (`bluetooth`) | 3 | 0 | 56 | 3 / 59 |
| Battery (`battery`) | 0 | 30 | 29 | 30 / 59 |
| Dongle / receiver pairing (`dongle`) | 20 | 0 | 39 | 20 / 59 |
| Rapid trigger + sub-lift (`rapid_trigger`) | 6 | 12 | 41 | 18 / 59 |
| Macro slots (`macro_count`) | 0 | 57 | 2 | 57 / 59 |
| NKRO (`nkro`) | 0 | 4 | 55 | 4 / 59 |
| Polling-rate options (`polling_hz`) | 0 | 26 | 33 | 26 / 59 |
| Sensor model / DPI ceiling (`sensor`) | 0 | 16 | 43 | 16 / 59 |
| Display language switch (`display_language`) | 0 | 5 | 54 | 5 / 59 |
| Hot-swap switch type (`hot_swap`) | 12 | 0 | 47 | 12 / 59 |
| **total cells** | **68** | **155** | **603** | **223 / 826** |

## Values the vendor publishes that the catalogue had lost

| Capability | What the vendor actually says |
|---|---|
| Keymap layers | 12 rows: ten at 4 layers, the two HE75 V2 at 2 (app DB `layer`) |
| Screen | five OLED panels with a size: RT85 320×172, Glyph 394×142, RT100 Pro 240×240, RT75 240×240, Phantom 64 240×240; three of them (RT75, Phantom 64, EM5 PRO) also name a screen in prose |
| Knob | 15 rows: 3 from `knobKeyCodes` (HE65 V2, HE75 V2 TMR, HE75 V2), 12 from prose (Phantom 81 V4/98/21/81 V2/81 V3, Breeze 75, Cybrix 29, Galaxy100, Split70, Split65, Cybrix 16, LOOP 75) |
| Bluetooth | 3 tri-mode rows: Luma100 (BT ×5), Jade75, LOOP 75 |
| Battery | 30 rows: the 13 mouse rows with an explicit `isSupportBattery`, plus every row with a 2.4G id, a receiver mode or a BT radio |
| Dongle | 20 rows: 12 with `wirelessVid`, 8 more with `connectionMode=receiver` |
| Rapid trigger | 18 magnetic rows; 6 carry per-model ranges (`travelSetting`), HE75 Mag alone carries `firePress`/`fireLift` (sub-lift) |
| Macros | 57 rows: 15 slots by default, 16 on the ten QMK boards, 10 on the four Ruilianwei boards |
| NKRO | 4 rows: HE60 Lite and the three HE30 PRO rows, 6KRO/NKRO toggle |
| Polling | 26 rows: 13 keyboards with 8000…125 Hz, the CH585 mice with their own table |
| Sensor/DPI | 16 rows: PAW3311 ≤12000 (4 rows), PAW3950 ≤42000 (2), PAW3395 ≤52000 (2), plus 8 rows with a DPI ceiling but no sensor name |
| Display language | 5 rows: the OLED boards inherit `isSupportLanguage=true` |
| Hot-swap | 12 rows: `isSwitchReplaceable` plus the switch list the vendor names (up to 7 switch types on the HE65 V2) |

## What stays unknown, per capability

### Keymap layers (`layers`) — 47 unknown

Why: the desktop-app DB carries `layer` only for the 12 rows it has; the config class never states a layer count.

EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, KiiBOOM Cybrix 29, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Screen (panel + size) (`screen`) — 54 unknown

Why: the class only knows an OLED flag and its pixel size; the other rows have neither a flag nor a size.

KiiBOOM Cybrix30, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Per-key RGB matrix (LED count) (`rgb_matrix_size`) — 59 unknown

Why: the vendor stores a layout *symbol* (`lightLayout`), never an LED count; no VIA asset carries an rgb_matrix block.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Knob / dial (`knob`) — 44 unknown

Why: `knobKeyCodes` exists only in the desktop-app DB (3 rows); the HUB class has no knob flag and `model-config.json` knob=false is an extractor artefact.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER G84 HE, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 64, KiiBOOM Phantom 68, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Luma84, Epomaker Luma100, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM Moonshadow V2.

### Bluetooth radio (`bluetooth`) — 56 unknown

Why: no BT flag anywhere — only the catalogue prose of three tri-mode boards names it.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM LOOP 65, KiiBOOM Moonshadow V2.

### Battery (`battery`) — 29 unknown

Why: no per-model battery flag; `batteryConfig.isSupportBattery` defaults to true for every keyboard, so it cannot be used as evidence.

EPOMAKER Glyph, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER Click, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM LOOP 65, KiiBOOM Moonshadow V2.

### Dongle / receiver pairing (`dongle`) — 39 unknown

Why: `wirelessVid`/`wirelessPid` exist for 12 rows and `connectionMode=receiver` for 8 more.

EPOMAKER Glyph, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM5, Epomaker Nex Pro, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Rapid trigger + sub-lift (`rapid_trigger`) — 41 unknown

Why: only magnetic boards can have it; per-model travel/fire ranges exist for 6 rows.

EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Macro slots (`macro_count`) — 2 unknown

Why: every class carries `macroConfig.maxMacros` (15 default, 16 for QMK, 10 for Ruilianwei) except the two unnamed rows.

<unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>.

### NKRO (`nkro`) — 55 unknown

Why: the bundle has no NKRO flag; only the Ruilianwei `settings` module exposes a 6KRO/NKRO toggle.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Polling-rate options (`polling_hz`) — 33 unknown

Why: the yc500 base defines no report-rate command at all; classes that flip `supportReportRate` list the options.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, KiiBOOM Cybrix 29, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Sensor model / DPI ceiling (`sensor`) — 43 unknown

Why: only the mouse classes declare `sensorType`; the EM3/EM5/EM5 PRO/Nex LITE classes give a DPI ceiling but no sensor name.

KiiBOOM Cybrix30, EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Display language switch (`display_language`) — 54 unknown

Why: a display language needs a panel; the five OLED rows inherit `isSupportLanguage=true`.

KiiBOOM Cybrix30, EPOMAKER G84 HE, EPOMAKER HE65 V2 TMR, EPOMAKER HE75 V2 TMR, EPOMAKER HE75 V2, EPOMAKER HE75 Mag, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, EPOMAKER HE60 Wireless, EPOMAKER HE60 Wireless, EPOMAKER G84 HE JIS, EPOMAKER HE108, KiiBOOM Cybrix 29, EPOMAKER HE68 Lite, EPOMAKER HE68 Mag, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

### Hot-swap switch type (`hot_swap`) — 47 unknown

Why: `isSwitchReplaceable` + `supportedSwitchTypes` live in the desktop-app DB (12 rows).

EPOMAKER RT85, EPOMAKER Glyph, EPOMAKER RT100 Pro, EPOMAKER RT75, EPOMAKER HE75 Mag, KiiBOOM Phantom 81 V4, KiiBOOM Phantom 64, KiiBOOM Phantom 98, KiiBOOM Phantom 68, KiiBOOM Phantom 21, KiiBOOM Phantom 81 V2, KiiBOOM Phantom 81 V3, KiiBOOM Breeze 75, KiiBOOM Cybrix 29, EPOMAKER TH80 V2, <unnamed 0x3151:0x5048>, <unnamed 0x3151:0x504a>, EPOMAKER EM5 PRO, EPOMAKER EM5 PRO, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click Lite, EPOMAKER Click, EPOMAKER Click, EPOMAKER Click, EPOMAKER EM3, EPOMAKER EM3, EPOMAKER EM5, EPOMAKER EM5, Epomaker Nex Pro, Epomaker Nex Pro, EPOMAKER Nex LITE, EPOMAKER Nex LITE, HE60 Lite, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, EPOMAKER HE30 PRO, Epomaker Galaxy100, Epomaker Split70, Epomaker Luma84, Epomaker Luma100, EPOMAKER Split65, Kiiboom Cybrix 16, KiiBOOM Jade75, KiiBOOM LOOP 65, KiiBOOM LOOP 75, KiiBOOM Moonshadow V2.

## Data-quality notes

- **Polling on the Ruilianwei boards.** The class (CL/ML) offers 1000/2000/4000/8000 Hz,
  but `ruilianwei-codec` documents a 1k/500/250/125 Hz divisor. The value recorded here
  is the class option list; it stays optimistic until an HE30 PRO answers.
- **Sensor ceiling vs sensor spec.** `mouseConfig.dpiConfig.range.max` is the config-UI
  ceiling (42000 for PAW3950, 52000 for PAW3395); the codec sensor table caps the same
  sensors at 30000 and 26000 DPI. The recorded number is the vendor UI limit.
- **Click / Click Lite polling.** Two CH585 rows keep `isSupport8KPolling` and the table
  they inherit disagree (Ek lists 8000 Hz, Ck stops at 1000 Hz) while the prose says 8K
  for both; the per-class value is recorded and the disagreement kept visible here.
- **`sleepBT` is not a Bluetooth flag.** 346 app records carry BT sleep timers, including
  boards with no BT radio, so it was not used as evidence.
- **`supportsShaftType` is not hot-swap.** It is the magnetic shaft calibration list;
  hot-swap comes only from `isSwitchReplaceable` in the app DB.
- **Two rows are unnamed and classless** (`3151:5048`, `3151:504a`): every capability is
  unknown because the vendor publishes ids only.
- **QMK/VIA layers are runtime, not catalogue data.** VIA reports the layer count at
  runtime (`GET_LAYER_COUNT 0x11`); the ten VIA boards therefore keep `layers: unknown`
  here rather than a guessed number, and only the profile count is a vendor value.
- **`model-config.json` `knob`** is false for 58 rows because the HUB bundle has no such
  flag; the real source is `other.knobKeyCodes`, which is what this table uses.
