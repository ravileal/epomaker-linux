# Features stream — the exact music-rhythm and screen-colour frames

Scope: `re/vendor/app_v4/resources/app/iot_manager/iot_manager_rs.exe` (PE32+, 7 361 928 bytes,
6 sections, image base `0x140000000`). Read-only static work: `objdump -d`, a section/`RUNTIME_FUNCTION`
parser (`re/analysis/capture/../notes`, this file), pointer scans and rip-relative xref building over
the full 1 267 632-instruction listing. Nothing was executed against a board.

Conventions used below: `0x1400xxxxx` = virtual address in the loaded image (`.text` is
VMA `0x140001000`), `0xNNNNNN` in a string table = **file offset** in the PE, `@0x…` after a
section name = VA. Section map used for every conversion:

| section | VMA | file offset | size |
|---|---|---|---|
| `.text` | `0x140001000` | `0x400` | `0x4d0638` |
| `.rdata` | `0x1404d2000` | `0x4d0c00` | `0x1b3408` |
| `.data` | `0x140686000` | `0x684200` | `0x2a00` |

---

## 0. Verdict (read this first)

| path | device write | frame on the wire |
|---|---|---|
| **music rhythm** | `iot_manager` renders the FFT bands itself and pushes a 64-byte output report | `52 59` + u16 `0x000D` + **4 zero bytes** + **21 level bytes** + `00` (26-byte body), zero-padded to 64 |
| **screen colour** | same 64-byte output report, other dispatcher | 2-byte command word `0x1400` + **3 bytes R,G,B** (alpha-premultiplied), then checksum/pad |

Both go through `hid.HidService/Write` **with report id 6** when the device's transport kind
(`[dev+0xe8]`) equals 2, and through `hid.HidService/SendFeatureReport` **with report id 0**
otherwise (`0x14007d870` for the first, `0x140076a00` for the second).

The two hints in the brief are **refuted for this binary**: `iot_manager_rs.exe` contains **no**
byte-immediate store of `0x35`, `0x3C` or `0xAA` anywhere in `.text`
(`movb $imm` histogram over the whole listing: 17 728 stores, 54 distinct values, none of them
`0xaa`; `movw $imm` 1 394 stores, none `0x35`/`0x3c`; the literal pair `aa 35` occurs 5 times and
`aa 3c` 13 times, all of them inside instruction bytes of `.text`, none in `.rodata`/`.rdata`).
`SET_MUSIC_DATA 0x35` and `SET_MUSIC_DATA_24G_64_BYTE 0x3C` are the **direct-WebHID** vocabulary of
`bundle.pretty.js` (`fI` at `bundle.pretty.js:102192`, `dI` at `:102138`), a different transport from
the IOT one this daemon implements. §5 shows that the IOT frame *carries the same body* as `fI`, which
is why the hint looks right at a glance.

---

## 1. How the two features reach the device (call chain, proven)

```
rhythm_service.exe (:3839) --gRPC StreamData{spectrum_data[]}--> iot_manager
    features/music_rhythm.rs  banner "--- [MusicRhythm] Starting music rhythm feature... ---"
                              string @file 0x4d4d78, code ref 0x14009fc95
    per-frame core            0x1402adb30  (0xe58 bytes, 868 instrs; refs music_rhythm.rs
                              lines 75,76,77,94,97,100,127,158,222,225,235,240,244 via the
                              (file,len,line,col) tuples at .rdata 0x1404fae28+0x18*k)
    sink (trait object)       store/resend at 0x1400a223b; the sink method is an indirect
                              `call *0x18(vtable+0x10)` (0x14009fda1), so no direct call graph

screen_capture_service.exe (:3840) --gRPC ThumbnailResponse{pixels}--> iot_manager
    features/screen_light.rs  banner @file 0x4d4df8, code ref 0x1400a3ffe
    per-frame convert         0x1400a8b4e .. 0x1400a8bda  (RGBA → one RGB triple)
    sink                      0x1400a8be0 (dispatch on the global at 0x140686050 == 2)

both features loop over devices with `imul $0xb8,%r10,%rbx` (stride 0xb8 = the per-device struct):
music @0x1400a018b, screen @0x1400a454d
```

The sink is a `dyn` object, which is why the earlier audit saw "opaque byte stores": the per-device
writers are reached through a vtable, and the frame bodies are built inside the *device dispatch*
functions, not inside `features/*.rs`.

Three concrete writers exist, one per protocol family, all sharing the same command-struct shape
`{len@0, ptr@8, cap@0x10, u32@0x18, u16 opcode@0x20, u8 flag@0x22, dev@0x28}`:

| writer | family | builder it calls |
|---|---|---|
| `0x140077b40` (0x13f1) | "RY"/XHC family (`RYXHC413` log string @file 0x4dbe00) | `0x14007d870`, second instantiation `0x140105a10` |
| `0x1400703c0` (0x11eb) | legacy feature-report family | `0x140076a00` |
| `0x1400528a0` (0x1125) | third family | same builder family, own instantiations |

---

## 2. Music rhythm frame — exact bytes

### 2.1 Body layout (proven, instruction by instruction)

Built in `0x140077b40`, block `0x140078943 … 0x140078d10`:

```asm
; r15 = &{?, ptr@8, len@0x10}  (the per-frame f32 vector produced by 0x1402adb30)
140078943  mov 0x10(%r15),%rbx        ; n = number of f32 values  (42 in the internal model)
14007894e  lea 0x100(%r13),%rdi       ; destination Vec<u8>
140078974  mov $1,%edx / mov %rbx,%rcx / call 0x140328b90   ; alloc(n, 1)
1400789e0  movups (%r15,%r13,4),%xmm0 ; 4 f32 at a time
1400789e8  maxps  %xmm0,%xmm1         ; xmm1 = max(v, 0)
1400789ef  minps  %xmm1,%xmm8         ; min(.., 1.0)          [const 0x1404d3530 = 1.0]
1400789f3  mulps  %xmm11,%xmm8        ; * 6.0                 [const 0x1404d3540 = 6.0]
140078a00  call   0x1404bc07b        ; roundf()   (IAT slot 0x1404d20d0, api-ms-win-crt-math)
140078a42  cvttss2si %xmm0,%eax       ; → level byte
140078af8  cvttss2si %xmm0,%eax / mov %al,(%r14,%r12,1)   ; scalar tail
```

so each LED level is **`roundf(clamp(v,0,1) * 6.0)` ∈ {0,…,6}** — a 7-step quantisation, not 0..255.
The same quantiser (same three constants `1.0 / 6.0 / 255.0` at `0x1404d3524`, `0x1404d3528`,
`0x1404d352c`) is used by the second f32→u8 converter at `0x1402b7690` (`0x1402b7766…0x1402b77ab`),
so 0..6 is the product's level scale, not a one-off.
(`0x1404bc07b` is `roundf`, `0x1404bc081` is `powf`, `0x1404bc087` is `floorf`; resolved through the
IAT, not guessed.)

Then the payload is assembled:

```asm
140078c47  mov $0x16,%ebx              ; 22-byte body
140078c5c  call 0x140328bc0            ; alloc_zeroed(4, 1)  → the 4 header bytes are 0x00
140078c7a  movq $0x4,0x140(%r12)       ; body length starts at 4
140078c9a..0x140078cb4                 ; extend_from_slice(levels, 22)   → len 26
140078ce2  movw $0xd,0x178(%r12)       ; <<< command word 0x000D
140078d10  call 0x14007d870            ; build + send
```

and the level vector itself is normalised to exactly 22 bytes just before
(`0x140078b54 … 0x140078bdf`: zero-fill up to index 20, write `0x00` at index 21, truncate if longer;
the bounds check is `cmp $0x14,%r14 / ja` at `0x140078bbd`).

### 2.2 Full report

```
offset  bytes                     meaning
0       52 59                     ASCII "RY"  (0x5952 OR'd at 0x14007d901)
2       0D 00                     command word 0x000D, little-endian
4..7    00 00 00 00               header slot (JS uses idx, n, r, i here — see §5)
8..28   21 level bytes            each roundf(clamp(v,0,1)*6), 0..6
29      00                        terminator written by the 22-byte normalisation
30..63  00 …                      zero pad to 64 bytes
```

26 bytes of body + 4 bytes of `RY`/command header = 30 used, 34 zero. Report length 64
(`movl $0x40,0xc0(%r13)` at `0x14007d9f4`), payload limit 60 (`cmp $0x3c,%r14` at `0x14007d92e`).

### 2.3 What the numbers mean (the visualiser, `0x1402adb30`)

* sum of all bands (`addss` chain `0x1402adeb0…0x1402adf0b`), peak (`maxss` chain `0x1402adf20…`),
  `avg = sum/n`.
* `floor  = clamp(avg * 0.42, 0.012, 0.18)` — constants `0x1404fa170 = 0.42`, `0x1404fa174 = 0.012`,
  `0x1404fa178 = 0.18` (`0x1402ae08a … 0x1402ae0aa`).
* `head   = min(peak * 0.65, floor + 1.0)` — `0x1404fa17c = 0.65` (`0x1402ae0ae … 0x1402ae0cb`).
* per value: `x = clamp((v - floor)/(head - floor), 0, 1)`, then `powf(x, 1.22)`
  (`0x1402ae1ad/0x1402ae1c0/0x1402ae1d3/0x1402ae1e3`, exponent `0x1404fa180 = 1.22`).
* a neighbour-smoothing pass with `0.55` (`0x1404fa208`) follows at `0x1402ae430…0x1402ae4fe`.
* the working vector is allocated 42 f32 (`0xa8` bytes, `0x1402adbbc`) — the frame that goes out
  uses the first 21 of them.

### 2.4 Rate

The write is driven by the gRPC `StreamData` message arrival — there is no timer, `sleep` or
`interval` in the feature or in the writer. `rhythm_service`'s hop is not in this binary, so the
frame rate is **not established statically**; the only numbers around are the JS watchdog
(stop after 3 s without a message) and the 5 s re-init in the app.

---

## 3. Screen colour frame — exact bytes

### 3.1 RGBA → one RGB triple (proven)

`features/screen_light.rs`, block `0x1400a8b46 … 0x1400a8bda`:

```asm
1400a8b46  cmpq $0x4,0x248(%r9)      ; the pixel record must be exactly 4 bytes (RGBA)
1400a8b54  mov 0x240(%r9),%rax       ; &pixel
1400a8b5b  movzbl 0x3(%rax),%ecx     ; A
1400a8b5f  cvtsi2ss %ecx,%xmm1 / divss 255.0,%xmm1     ; a = A/255      [0x1404d352c = 255.0]
1400a8b6f  movzbl (%rax),%ecx        ; R  (0x1400a8b8f G, 0x1400a8bac B)
1400a8b76  mulss %xmm1,%xmm2         ; R*a   (premultiplied)
1400a8b87  minss %xmm4,%xmm2         ; clamp 0..255
1400a8b8b  cvttss2si %xmm2,%ecx      ; → r
1400a8bcb  mov %cl,0x230(%r9)        ; r   at obj+0x230
1400a8bd2  mov %al,0x231(%r9)        ; g   at obj+0x231
1400a8bd9  mov %dl,0x232(%r9)        ; b   at obj+0x232
```

One colour per `ThumbnailResponse` (the 21×6 mosaic is *not* expanded per key in this build — the
feature keeps a single ambient colour, alpha-premultiplied and clamped).

### 3.2 Frame assembly (proven)

Writer `0x1400703c0`, block `0x140070d9f … 0x140070e5f`:

```asm
140070da1  xor %r14d,%r14d / xor %r15d,%r15d / xor %ebx,%ebx
140070db2  movzbl (%rax),%r14d        ; r  (bounds-checked: len<2 → g=0, len<3 → b=0)
140070dc3  movzbl 0x1(%rax),%ebx      ; g
140070dd0  movzbl 0x2(%rax),%r15d     ; b
140070dda  mov $0x3,%ecx / mov $0x1,%edx / call 0x140328b90    ; alloc(3,1)
140070df2  mov %r14b,(%rax)           ; r
140070df5  mov %bl,0x1(%rax)          ; g
140070df8  mov %r15b,0x2(%rax)        ; b
140070dfc  movq $0x3,0x140(%r12)      ; body length 3
140070e28  movw $0x1400,0x160(%r12)   ; <<< command word 0x1400
140070e33  movb $0x1,0x162(%r12)      ; flag byte 0x01
140070e5f  call 0x140076a00           ; build + send
```

### 3.3 Full report (`0x140076a00`, legacy feature-report family)

```
0       00 14        command word 0x1400, little-endian (as stored; see §6 for the byte-order caveat)
2..4    R G B        the premultiplied colour
5..     00           zero fill
7       cs           checksum when mode=Bit7:  0xFF - (sum of bytes 0..6)      [0x1401832a0]
8       cs           checksum when mode=Bit8:  0xFF - (sum of bytes 0..7)
…       00 …         zero pad
63      (end)        report length 64
```

Report length is 64 when `[dev+0xe8] < 2` and **65** when it is `>= 2`
(`mov $0x41,%r13d / sbb $0,%r13d` at `0x140076a84`, report id `mov $0x6,%ecx / cmovb %eax,%ecx`
at `0x140076a79`). In the 65-byte case a `0x55` byte is **prepended** to the report
(`memmove(buf+1, buf, len)` at `0x140076bfa` then `movb $0x55,(%rbx)` at `0x140076bff`), which also
shifts the checksum from index 7 to index 8 — exactly the Bit7/Bit8 pair of the JS `___encodeCmd`
(`index.e985458e.js`, `___encodeCmd=(t,i)=>{…a[7]=255-(n&255)…a[8]=255-(n&255)}`), and the `0x55`
response header checked by `CF()` in `bundle.pretty.js:101330`.

The checksum helper is `0x1401832a0`: pad the body to ≥9 bytes, then `!sum` at `[7]` (mode 0) or `[8]`
(mode 1) — `psadbw` + `add` chain at `0x1401832cc … 0x1401833ea`, matching the JS byte-for-byte.

---

## 4. Transport wrapper ("RY", `0x14007d870` and its clone `0x140105a10`)

```asm
14007d8d5  mov $0x40,%ecx / mov $1,%edx / call 0x140328b90   ; alloc(64, 1)
14007d901  mov 0x50(%r13),%ecx
14007d905  shl $0x10,%ecx
14007d908  or  $0x5952,%ecx           ; "RY" | (cmd u16 << 16)
14007d91a  mov %ecx,(%rax)            ; bytes 0..3
14007d91c  movq $0x4,0x68(%r13)       ; write cursor = 4
14007d944  call memcpy                ; body at +4
14007d9ad  call memset                ; zero fill to 64
14007d9be  movb $0x0,(%rcx)           ; NUL terminator
14007d9c8  cmpb $0x2,0xe8(%r15)       ; transport kind
14007da01  movb $0x6,0xc8(%r13)       ;   ==2 → report id 6
14007da1c  call 0x140091210           ;         hid.HidService/Write
14007da38  movb $0x0,0xc8(%r13)       ;   !=2 → report id 0
14007da53  call 0x14008a9d0           ;         hid.HidService/SendFeatureReport
```

`0x140091210` is the tonic `Write` client (its `/hid.HidService/Write` path literal lives at
`.rdata` `0x1404d53a8`, referenced once at `0x1400919c1`); `0x14008a9d0` is `SendFeatureReport`
(`/hid.HidService/SendFeatureReport` at `0x1404d5358`, ref `0x14008b16f`). The request is
`{device_path, data, report_id, report_len}` built at `0x14007d9d0…0x14007da09`.

So: *one* 64-byte report per frame, no sequencing header, no per-frame counter (the `u32` at
cmd+0x18 is always 0). Ordering is guaranteed only by the single async send loop per device.

---

## 5. Why the `0x35` hint looked right (and where it actually lives)

`fI` (`bundle.pretty.js:102192`, `setMusicDataV1`) builds the **direct WebHID** report:

```
s[0]=0xAA  s[1]=0x35  s[2]=0  s[3]=n  s[4]=r  s[5]=i  s[6..26]=21 values  s[31]=sum(s[0..30])&0xFF
```

The IOT body found in §2 is the **same block from `s[2]` onward**: 4 header bytes (`idx,n,r,i`, all
zero here) + 21 level bytes. That is the structural match the brief was pointing at, but the daemon
re-wraps it as `52 59 0D 00 …` and sends it as an output report with id 6 — there is no `0xAA`
prefix and no trailing sum checksum anywhere in `iot_manager_rs.exe`.

`dI` (`bundle.pretty.js:102138`) is the 2.4 GHz variant: RGB → RGB565 via
`EF = (r&248)<<8 | (g&252)<<3 | (b&248)>>3` (`bundle.pretty.js:101371`) and `DF` splits it into 2
bytes, chunked with a 4-byte `[0xAA, 0x3C, n, r]` header. That packing is **not** in the daemon
either: the daemon sends 1 byte per LED for music and 3 bytes for screen.

---

## 6. Confidence

| claim | confidence | why |
|---|---|---|
| music body = 4 zero + 21 levels (0..6) + 0x00 | **proven** | alloc_zeroed(4) + extend(22) at `0x140078c51…0x140078cb4`, normalisation at `0x140078b54…0x140078bbd` |
| music level = `roundf(clamp(v,0,1)*6)` | **proven** | `0x1400789e8…0x140078a42`, IAT-resolved `roundf` |
| music command word = `0x000D` | **proven** | `movw $0xd,0x178(%r12)` at `0x140078ce2`, immediately before the builder call |
| screen body = 3 bytes R,G,B premultiplied | **proven** | `0x1400a8b5b…0x1400a8bd9` + `0x140070df2` |
| screen command word = `0x1400` | **proven as stored**; **plausible** as 0x14+0x01 on the wire | `movw $0x1400,0x160` + `movb $1,0x162` at `0x140070e28/0x140070e33`; the legacy builder copies a u16 from cmd+0x21 (`0x140076abc`), i.e. bytes `14 01` — the same word, one byte shifted. Capture decides. |
| `RY` magic + u16 command at bytes 0..3 | **proven** | `shl $0x10 / or $0x5952` then a 32-bit store at `0x14007d901…0x14007d91a` |
| Write(id 6) vs SendFeatureReport(id 0) by `[dev+0xe8]==2` | **proven** | `0x14007d9c8…0x14007da53`, `0x140076a79…0x140076c52` |
| checksum `0xFF-sum` at [7]/[8] | **proven** | `0x1401832cc…0x1401833ea`, same as `___encodeCmd` |
| frame rate | **not established** | no timer in the writers; driven by gRPC message arrival |
| which family sends music vs screen on a real board | **not established** | both features dispatch through `dyn` and the family table is runtime; §2/§3 show one writer of each shape |

---

## 7. Not confirmed / how to close it with a capture

1. **Byte order of the screen command word** (`00 14` vs `14 01` on the wire). Capture one
   screen-colour frame and read bytes 0..2.
2. **Which of the three writers runs for a given keyboard.** Take the VID/PID, find
   `[dev+0xe8]` (transport kind: 0/1/2) and the family discriminant in the `AddDeviceFilter`
   reply (the capability blob already captured in `re/analysis/capture/grpc-2.jsonl`).
3. **Frame rate** for both streams and whether the daemon drops frames when the HID write is slow.
4. Whether the 42-element internal vector is `[21 levels | 21 peaks]` or a duplicated 21 (the wire
   only ever takes the first 21).

Capture recipe (no vendor binary needed on the target):

```sh
# 1. one music frame and one screen frame, 64 bytes each, on the keyboard's control endpoint
sudo modprobe usbmon
sudo cat /sys/kernel/debug/usb/usbmon/1u > /tmp/usbmon.log &
# 2. in the vendor app: enable "music follow" (effect 100) → 10 s of music; then "screen colour"
# 3. filter: reports whose payload starts 52 59 (music) or has 00 14 + 3 colour bytes (screen)
grep -E '52 59 0d 00|00 14 .. .. ..' /tmp/usbmon.log
```

Expected music report: `52 59 0d 00 00 00 00 00 <21 levels 0..6> 00 00 …` (64 bytes, report id 6).
Expected screen report: `00 14 <r> <g> <b> 00 00 <cs> 00 …` (64 bytes) or
`55 00 14 <r> <g> <b> 00 00 <cs> …` (65 bytes) for transport kind 2.

Cross-check without hardware: the rhythm service already speaks gRPC on `:3839`; feed a known
spectrum (`{0.0 × 21}`, then `{1.0 × 21}`) and the level bytes must come out `00` and `06`.

---

## 8. Reproduction

```sh
cd re/vendor/app_v4/resources/app/iot_manager
objdump -d --no-show-raw-insn iot_manager_rs.exe > /tmp/iot.dis     # 1 267 632 instructions

# the two feature banners and the file/line tables
strings -a -t x iot_manager_rs.exe | grep -E 'features\\(music_rhythm|screen_light)\.rs'

# the frame bodies (music: level quantiser; screen: RGBA premultiply)
grep -n -A40 '1400789e0:' /tmp/iot.dis        # roundf(clamp(v,0,1)*6)
grep -n -A30 '1400a8b54:' /tmp/iot.dis        # alpha premultiply → 0x230/0x231/0x232

# the command words
grep -n 'movw.*\$0x[0-9a-f]*,0x1[0-9a-f][0-9a-f](%r' /tmp/iot.dis | grep -E '0xd|0x1400'

# the transport wrapper
grep -n -B4 -A20 'or.*\$0x5952' /tmp/iot.dis    # "RY" header + 64-byte report + report id 6

# the refutation: no 0xAA / 0x35 / 0x3C immediates anywhere
grep -c 'movb   \$0xaa' /tmp/iot.dis   # 0
grep -c 'movb   \$0x35' /tmp/iot.dis   # 0
grep -c 'movb   \$0x3c' /tmp/iot.dis   # 0

# IAT names used above (roundf / powf / floorf / memcpy / memset)
objdump -p iot_manager_rs.exe | sed -n '/api-ms-win-crt-math/,+8p'
```
