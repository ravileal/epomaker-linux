# epomaker-screen

Tela → uma cor → o report de cor de tela (`0x1400`) do `iot_manager` do
fornecedor. Só biblioteca: **não abre HID** e não deixa serviço rodando — quem
chama captura, monta o frame e sai.

## API

```rust
use epomaker_screen::{capture_average_color, Frame, Monitor, Rgb};

let rgb: Rgb = capture_average_color(Monitor::primary())?;   // captura + média
let frame = Frame::from_color(rgb);                          // 64 bytes
assert_eq!(frame.len(), 64);
```

Para um processo que manda vários frames (um por vez, sem daemon):

```rust
let mut grabber = epomaker_screen::Grabber::open()?;
loop {
    let capture = grabber.grab(Monitor::primary())?;
    let frame = Frame::from_color(capture.average_color());
    // escrever `frame.as_bytes()` no HID é responsabilidade de outro crate
}
```

## Frame (64 bytes; 65 no transporte `kind 2`)

| offset | bytes | sentido |
|---|---|---|
| 0..2 | `14 01` | palavra de comando `0x0114` (opcode `0x1400` relido um byte à frente + flag `0x01`) |
| 2..5 | `R G B` | cor premultiplicada por alpha, clampada em 0..255 |
| 7 | `cs` | `0xFF - soma(bytes 0..7)` (modo Bit7; no modo Bit8 vai em `[8]`) |
| 8..64 | `00` | preenchimento |

Com `TransportKind::Kind2` o builder do fornecedor prefixa `0x55` e desloca o
buffer inteiro: 65 bytes, checksum em `[8]` — o valor **não** é recalculado,
só desliza junto (é o que o binário faz com `memmove` + `movb $0x55`).

Vermelho puro (`FF 00 00`):

```text
14 01 FF 00 00 00 00 EB 00 ... 00        (64 bytes, kind < 2, report id 0)
55 14 01 FF 00 00 00 00 EB 00 ... 00     (65 bytes, kind 2, report id 6)
```

## Captura

Ordem de escolha, em runtime:

1. `EPOMAKER_SCREEN_BACKEND=portal|x11` força um backend;
2. sessão Wayland **e** portal com a interface `ScreenCast` → portal (ashpd +
   PipeWire, um buffer por chamada, sessão fechada no fim);
3. caso contrário (ou se o portal falhar no meio) → X11 `XShmGetImage`
   (MIT-SHM), com `GetImage` como último recurso.

`ScreenCapture::backend()` diz qual foi usado. `detect_backend()` responde sem
capturar e sem abrir diálogo.

Limites conhecidos:

* o portal de desktop exige consentimento do usuário (`Start` abre o diálogo) e
  não permite reaproveitar sessão sem persistência — cada `grab` pede de novo;
* no XWayland o root window do X11 só contém janelas X11; num Xorg real ele é a
  tela inteira. Numa sessão Wayland sem portal ScreenCast, a captura X11
  funciona mas devolve o root vazio (preto).

## Reduções

* `ScreenFrame::average_color()` — média dos canais com peso de alpha
  (`Σ c·a / Σ a`), que é a média das cores já premultiplicadas pelo fornecedor.
* `ScreenFrame::mosaic_21x6()` — matriz 21×6, `Mosaic::USED_BY_CURRENT_FRAME ==
  false`: a build atual manda **uma** cor por resposta, o mosaico não é
  expandido por tecla.
* `Rgb::premultiplied(alpha)` — reproduz `min(c * a/255, 255)` truncado do
  binário, para quem captura com alpha.

## Testes e medição

```sh
cargo test -p epomaker-screen
EPOMAKER_SCREEN_BACKEND=x11 cargo run --release -p epomaker-screen \
    --example capture_rate -- 5 0
```

Medido nesta máquina (KDE Wayland, XWayland 2560×1440, release): **83,3 fps**
de captura + cor média por frame (417 frames em 5,008 s), com
`capture_rate -- 5 0`.
