# epomaker-music

Áudio do sistema → 21 níveis → os 64 bytes de ritmo que o teclado espera
(`52 59 0d 00 …`), sem serviço residente: abre o monitor do sink, analisa,
entrega os frames ao callback e sai.

A crate **não abre HID**. Ela produz o relatório de 64 bytes; a escrita no
dispositivo é fiação da CLI.

Fonte do formato: desassemblagem de `iot_manager_rs.exe`
([`re/analysis/features-stream/REPORT.md`](../../re/analysis/features-stream/REPORT.md) §2).
Nada aqui foi inventado: layout, curva e quantização saíram do binário do
fornecedor.

## Frame

| offset | bytes | significado |
| --- | --- | --- |
| 0 | `52 59` | ASCII `RY` (`or $0x5952` em `0x14007d908`) |
| 2 | `0d 00` | palavra de comando `0x000D`, little-endian (`movw $0xd,0x178`) |
| 4..8 | `00 00 00 00` | header zerado (`alloc_zeroed(4)`) |
| 8..29 | 21 níveis | cada um `roundf(clamp(v,0,1)*6)`, faixa 0..=6 |
| 29 | `00` | terminador da normalização de 22 bytes |
| 30..64 | `00` | preenchimento até 64 bytes |

Sem sequência de início além de `RY`, sem contador por frame, sem checksum: um
relatório por mensagem. O report id (6 ou 0) e o transporte ficam para a CLI.

### Curva dos níveis

Medida em `0x1402adb30` (`features/music_rhythm.rs`):

```text
avg   = soma(bandas) / 21
floor = clamp(avg * 0.42, 0.012, 0.18)
head  = min(peak * 0.65, floor + 1.0)
x     = clamp((v - floor) / (head - floor), 0, 1)
y     = powf(x, 1.22)
nível = roundf(y * 6)        // 0..=6
```

Constantes em `.rdata`: `0x1404fa170 = 0.42`, `0x1404fa174 = 0.012`,
`0x1404fa178 = 0.18`, `0x1404fa17c = 0.65`, `0x1404fa180 = 1.22`.

É um auto-ganho por frame: a banda mais forte sempre chega perto de 6 e as
vizinhas caem. Silêncio digital cai num caso degenerado (`head = 0 < floor`) em
que a divisão crua daria `x = 1`; a crate trata span ≤ 0 como `x = 0`, então
silêncio fica apagado. A passada de suavização com `0.55` que existe depois no
binário **não** é aplicada: o frame medido usa direto os 21 valores.

## Análise

| parâmetro | valor | por quê |
| --- | --- | --- |
| taxa | 48 kHz (do servidor) | taxa padrão do sink nesta máquina |
| janela | Hann periódica, 2048 amostras | 42,7 ms; ganho coerente 0,5 |
| hop | 1024 (50 % de sobreposição) | 21,3 ms por frame = 46,9 fps |
| bandas | 21, log-espaçadas 40 Hz..16 kHz | ~1/3 de oitava por banda |
| valor da banda | maior bin dentro da faixa | imune a vazamento entre bins |
| escala | `2·|X| / Σw`, senoide de fundo de escala = 1,0 | mesma unidade da curva |

O vetor interno de 42 floats do fornecedor é preservado em
`Analysis::model_42()` (21 normalizados + 21 picos), embora só os 21 primeiros
vão ao frame.

## Captura de áudio

O `parec` desta máquina é o motor de referência: ele é um invólucro fino sobre
`libpulse-simple`. A crate linka `libpulse-simple` direto (menor latência, sem
subprocesso, sem cópia por pipe) e mantém o binário `parec` como fallback de
runtime.

| backend | quando | como |
| --- | --- | --- |
| `pulse` (nativo) | socket presente | `pa_simple_new` em `$PULSE_SERVER` ou `$XDG_RUNTIME_DIR/pulse/native`, formato `F32le`, `fragsize = hop·4` |
| `parec` | sem socket / sem libpulse em runtime | `parec --raw --format=float32le --rate=48000 --channels=1 --latency-msec=30` |
| `auto` (padrão) | sempre | testa o socket e o binário; se a abertura nativa falhar, tenta o `parec` antes de desistir |

Detecção medida nesta máquina (CachyOS, dez/2026):

```text
PulseAudio (on PipeWire 1.6.12), protocolo 35
pactl get-default-sink  → alsa_output.pci-0000_09_00.4.analog-stereo
socket                  → /run/user/1000/pulse/native
parec                   → /usr/bin/parec (pipewire-pulse 1:1.6.12)
libpulse                → 17.0 (pkg-config 17.0-134-g77d25)
```

`cpal` foi descartado **nesta máquina**: o host Linux dele fala ALSA, e um
capture ALSA `default` é o microfone, não o monitor do sink. Capturar monitor
por cpal exigiria o plugin ALSA `pulse` mais `PULSE_SOURCE` no ambiente — ou
seja, libpulse com passos extras e latência pior.

Dispositivo padrão: `@DEFAULT_MONITOR@` (monitor do sink padrão, resolvido pelo
servidor). Nomes explícitos saem de `pactl list short sources`, por exemplo
`alsa_output.pci-0000_09_00.4.analog-stereo.monitor`.

## API

```rust
use epomaker_music::{run_capture, CaptureConfig, Frame};

// Um frame por hop, até o stream acabar (Ctrl-C no processo).
run_capture("@DEFAULT_MONITOR@", |bytes: &[u8; 64]| {
    // a escrita HID fica na CLI
    println!("{}", Frame::from_bytes(*bytes).to_hex());
})?;

// Com limite e geometria explícita:
let mut cfg = CaptureConfig::for_device("@DEFAULT_MONITOR@");
cfg.max_frames = Some(200);          // ou cfg.max_duration
let stats = epomaker_music::run_capture_with(&cfg, |_frame| {})?;

// Frame a partir de níveis conhecidos:
let bytes = Frame::from_levels(&[0u8; 21]);
assert_eq!(&bytes[..4], &[0x52, 0x59, 0x0d, 0x00]);
```

`run_capture` devolve `CaptureStats` (frames, backend, tempo de leitura,
tempo de análise média/p99/máx) — é o que o comando usa para relatar e sair.

## Testes

Todos determinísticos, sem dispositivo de áudio:

```sh
cargo test -p epomaker-music
```

* frame byte a byte contra vetor de níveis conhecido (literal escrito à mão);
* silêncio → 21 zeros e frame só com header;
* senoide de 1 kHz acende a banda de 1 kHz e apaga as bandas a 2–4 de distância;
* 100 Hz acende banda baixa, 8 kHz acende banda alta;
* fundo de escala (1.0) satura em 6; ruído a −66 dBFS fica apagado;
* curva conferida em vetor graduado (0.0..2.0 passo 0.1) e no ramo `floor+1`;
* determinismo: duas execuções sobre o mesmo sinal dão análises idênticas.

## Medições

Comando (release, esta máquina):

```sh
cargo run -p epomaker-music --release --example measure
cargo run -p epomaker-music --release --example measure -- --live --seconds 5
cargo run -p epomaker-music --release --example measure -- --live --seconds 5 --backend parec
```

| medida | valor |
| --- | --- |
| custo por bloco (FFT 2048 + bandas + curva + frame) | 8,6 µs médio, p99 ≈ 10 µs |
| teto de frames sintéticos | ≈ 115 000 fps |
| latência de captura por bloco (hop 1024 @ 48 kHz) | 21,33 ms |
| latência total de um bloco | ≈ 21,34 ms (21,33 de áudio + 0,009 de análise) |
| taxa em tempo real (hop 1024) | 46,9 fps |
| taxa medida ao vivo (`pulse`, 5 s) | 46,3 fps, leitura 21,5 ms/bloco, análise 13 µs |
| taxa medida ao vivo (`parec`, 5 s) | 46,5 fps, leitura 21,4 ms/bloco, análise 14 µs |

O teto sintético é o custo de computação; o teto real é o hop: o servidor
entrega 1024 amostras a cada 21,3 ms e `pa_simple_read` bloqueia exatamente
isso. Para mais frames por segundo, reduza o hop — abaixo de 512 amostras a
resolução de 23 Hz por bin começa a engolir as bandas graves.

## Limites conhecidos

* A taxa do frame de ritmo do fornecedor é definida pelo serviço gRPC
  (`rhythm_service`), não pelo `iot_manager`; 46,9 fps é escolha nossa, não
  reprodução de um número medido.
* Se o vetor interno de 42 floats é `[21 níveis | 21 picos]` ou 21 duplicados
  não está provado; só os 21 primeiros vão ao dispositivo.
* A ordem dos canais no downmix é média simples; o frame é mono por natureza.
