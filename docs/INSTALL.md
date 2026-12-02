# Instalação

Este guia cobre compilar, instalar, liberar o acesso ao hidraw e usar o
`epomaker` pela primeira vez. O projeto não publica pacote de distro: o
instalador é o `packaging/install.sh`, e ele mesmo compila.

## Pré-requisitos

Ferramentas:

| Dependência | Para quê | Debian/Ubuntu | Arch/CachyOS | Fedora |
|---|---|---|---|---|
| rustc + cargo | compilar | `rustup` ou `cargo` | `rustup` ou `rust` | `rustup` ou `cargo` |
| pkg-config | achar as libs | `pkg-config` | `pkgconf` | `pkgconf` |
| libudev | abrir o hidraw | `libudev-dev` | `systemd-libs` | `systemd-devel` |
| libpulse | `music` (captura de áudio) | `libpulse-dev` | `libpulse` | `pulseaudio-libs-devel` |
| libpipewire-0.3 | `screen-sync` (captura de tela) | `libpipewire-0.3-dev` | `pipewire` | `pipewire-devel` |
| ImageMagick (opcional) | conversões de imagem | `imagemagick` | `imagemagick` | `ImageMagick` |

O `install.sh` confere tudo antes de compilar e diz o que falta. O ImageMagick
é opcional: só entra se existir, e a ausência dele não bloqueia nada.

## Compilar

Pelo instalador (recomendado), com o build que ele usa por padrão:

```sh
./packaging/install.sh --prefix "$HOME/.local"
```

Ou só compilar, sem instalar:

```sh
CARGO_BUILD_JOBS=3 nice -n 15 cargo build --release --bin epomaker
```

Os seis binários que o instalador leva são `epomaker` (CLI), `epomakerd`
(serviço local via socket Unix), `epomaker-gui` (janela egui),
`epomaker-sensors` (métricas do painel sem teclado), `epomaker-accept`
(aceitação/provas) e `uhid-kbd` (teclado virtual em `/dev/uhid`, para testes).
A compilação completa do workspace, com testes, é `cargo test --workspace`.

## Instalar

```sh
sudo ./packaging/install.sh
```

Rodando com `sudo`, o build acontece como root e deixa `target/` com dono
root. Se quiser os artefatos de volta para o seu usuário:
`sudo chown -R "$USER": target`. Alternativa sem root no build: compile como
usuário (`--no-build` depois) e rode só a cópia com sudo.

Sem argumentos o prefixo é `/usr/local`. O que vai para o disco:

| Destino | Conteúdo |
|---|---|
| `/usr/local/bin/` | os seis binários |
| `/etc/udev/rules.d/70-epomaker.rules` | acesso ao hidraw sem root |
| `/usr/local/share/man/man1/epomaker.1` | manual (`man epomaker`) |
| `/usr/local/share/bash-completion/completions/epomaker` | completions do bash |
| `/usr/local/share/zsh/site-functions/_epomaker` | completions do zsh |
| `/usr/local/share/doc/epomaker/` | este guia e o README |
| `/usr/local/share/epomaker/installed-files.txt` | manifesto do que foi instalado |

O script é idempotente: rodar de novo sobrescreve os mesmos arquivos e
reescreve o manifesto. Com `--prefix` fora de `/usr` e `/usr/local`, a regra
udev vai para `PREFIX/etc/udev/rules.d` em vez de `/etc`, para o prefixo ficar
autocontido (útil para testar sem tocar no sistema):

```sh
./packaging/install.sh --prefix /tmp/epomaker-prefix
```

Remover:

```sh
sudo ./packaging/install.sh --uninstall            # usa o manifesto
sudo ./packaging/install.sh --uninstall --prefix /tmp/epomaker-prefix
```

O `--uninstall` lê o manifesto, apaga só o que ele lista e recarrega o udev
quando a regra estava em `/etc`. Sobra nada de estado escondido.

## Permissões (udev)

O teclado aparece como `/dev/hidrawN`. Sem regra, o nó é `root:root 0600` e
toda leitura termina em `Permission denied`. A regra instalada cobre apenas os
VID/PID do catálogo, não o hidraw inteiro:

```sh
sudo install -m 0644 packaging/70-epomaker.rules /etc/udev/rules.d/70-epomaker.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw --action=change
```

Ela aplica `MODE="0660"`, `GROUP="plugdev"` e `TAG+="uaccess"`. O `uaccess`
dá ACL ao usuário da sessão gráfica, que é o caso normal; o grupo é o reforço
para SSH e serviço. Em Arch, CachyOS, Fedora e openSUSE o grupo `plugdev` não
existe por padrão; o `uaccess` já resolve sozinho. Para criar o grupo mesmo
assim:

```sh
getent group plugdev || sudo groupadd -r plugdev
sudo usermod -aG plugdev "$USER"    # só vale em sessão nova
```

Confira o nó com a placa conectada:

```sh
ls -l /dev/hidraw*
udevadm info -q property -n /dev/hidrawN | grep -E 'ID_VENDOR_ID|ID_MODEL_ID|TAGS'
getfacl /dev/hidrawN 2>/dev/null | grep "user:$USER"
```

Esperado: `crw-rw----+ root plugdev`, `TAGS=:uaccess:epomaker:seat:` e uma
linha `user:<você>:rw-`. O número `70` importa: uma regra posterior (`80-*`,
`99-*`) pode reescrever `MODE`/`GROUP`; se acontecer, renomeie a nossa para
`79-epomaker.rules`.

## Primeiro uso

Conecte a placa por cabo (ou o receptor 2.4 GHz) e confirme que o kernel vê o
dispositivo:

```sh
lsusb | grep -iE 'epomaker|royuan'
./packaging/install.sh --help        # lista o que o instalador faz
epomaker discover
```

`discover` cruza cada interface HID com o catálogo embutido e mostra modelo,
família de protocolo e capacidades. Se ele listar a placa, o caminho está
aberto.

Identifique a placa pelo par VID/PID que o `discover` mostrou:

```sh
epomaker identify 3151 5030
```

O `identify` usa o frame `0x8F`; num receptor sem fio ele passa pelo fluxo de
relay. Resposta que é só o eco do próprio pedido não conta como leitura, e o
comando diz isso.

Antes de qualquer escrita, faça backup:

```sh
epomaker backup 3151 5030 --out ~/teclado.json
```

O backup captura todas as regiões, inclusive cor por tecla, e grava o arquivo.
Ele imprime o plano e não escreve na placa. Para conferir o que mudaria entre
dois backups:

```sh
epomaker diff ~/teclado-antes.json ~/teclado-depois.json
```

Leitura é o padrão. Escrita nunca acontece sem `--yes`, e `--plan` sempre vence
`--yes` (mostra as regiões e os opcodes e não escreve). O caminho de escrita
provado em placa é um slot por vez:

```sh
epomaker keymap-read 3151 5030 --profile 0 --son 0
epomaker slot-write 3151 5030 --slot 12 --value 00000500 --yes --restore 00000000
```

`slot-write` manda um frame, espera 100 ms, relê a página e recusa se o valor
não chegou ao firmware. O manual completo está em `man epomaker`.

## Solução de problemas

**A placa ficou surda (para de responder).** Sintoma: `identify` ou
`probe-sweep` estoura o tempo, ou toda resposta volta igual ao pedido (eco).
Isso acontece depois de uma rajada de GETs ou de um frame com o byte de
comprimento errado. A saída é física: desconecte e reconecte o cabo (ou tire e
ponha o receptor). Não existe comando de recuperação; `0x01` é reset de
fábrica e apaga a configuração, não abre sessão.

**`Permission denied` ao abrir o hidraw.** A regra udev não está instalada, não
foi recarregada, ou o nó foi aberto antes da regra. Instale a regra, rode
`udevadm control --reload-rules` e `udevadm trigger --subsystem-match=hidraw
--action=change`, e reconecte a placa. Confira com `ls -l /dev/hidrawN`: deve
aparecer `root plugdev` e o `+` de ACL.

**`discover` não acha nada, mas o `lsusb` mostra a placa.** Pode ser um modelo
fora do catálogo ou uma interface que o kernel não expôs como hidraw. Rode
`epomaker scan` para ver todas as interfaces e `epomaker catalog` para conferir
se o VID/PID está no catálogo embutido.

**Família ambígua.** Se o mesmo par VID/PID resolve para mais de uma família, o
comando recusa antes de ler ou escrever. Passe `--family` com uma das opções
reais: `yc500`, `gen2`, `via` ou `ruilianwei`.

**Completions não aparecem.** O bash precisa do pacote `bash-completion`
carregado; o arquivo instalado é lido no próximo shell. No zsh, confirme que
`/usr/local/share/zsh/site-functions` está no `$fpath` (o padrão do zsh já
inclui). Para regenerar a partir do binário atual:

```sh
python3 packaging/gen-completions.py
```

**Build falha em `libudev`/`libpulse`/`libpipewire`.** Falta o pacote de
desenvolvimento da tabela de pré-requisitos. Rode o `install.sh` de novo: ele
nomeia a biblioteca que faltou antes de chamar o cargo.
