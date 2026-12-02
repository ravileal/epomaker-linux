# packaging — instalação e acesso ao HID sem root

Esta pasta reúne tudo que leva o projeto para uma máquina real:
`install.sh` (build release + instalação com manifesto e `--uninstall`),
`70-epomaker.rules` (regra udev), `epomaker.1` (manual) e `completions/`
(bash e zsh, geradas por `gen-completions.py` a partir do `--help` do
binário). O passo a passo — dependências, prefixo, primeiro uso e
solução de problemas — está em [`../docs/INSTALL.md`](../docs/INSTALL.md).

```sh
./install.sh                              # /usr/local
./install.sh --prefix "$HOME/.local"      # instalação de usuário
sudo ./install.sh --uninstall             # remove pelo manifesto
```

O restante deste arquivo é a regra udev em detalhe. O `epomaker` fala com o
teclado por `/dev/hidrawN`. Sem regra de udev, esse nó
sai `root:root 0600` e toda leitura termina em `Permission denied`. Esta pasta
traz a regra que libera **somente os VID/PID do catálogo** (`crates/epomaker-registry/data/*.json`,
incluindo os receptores sem fio), não o hidraw inteiro.

## O que a regra faz

Para cada par do catálogo, no nó `hidraw`:

| Item | Efeito |
|---|---|
| `MODE="0660"` + `GROUP="plugdev"` | nó `root:plugdev`, leitura e escrita para o grupo |
| `TAG+="uaccess"` | o systemd-logind dá ACL `rw` ao usuário da sessão ativa |
| `TAG+="epomaker"` | etiqueta de auditoria, aparece no `udevadm info` |

`uaccess` cobre quem está logado no seat (caso normal do desktop) e o grupo
`plugdev` cobre sessão sem logind, SSH e serviço. Os dois juntos evitam a
pergunta "por que funciona no terminal e não no sistema?".

## Instalação

```sh
sudo install -m 0644 packaging/70-epomaker.rules /etc/udev/rules.d/70-epomaker.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw --action=change
```

O `trigger` reaplica a regra aos nós que já existem; sem ele, só um replug do
cabo reflete a mudança. O número `70` importa: regras posteriores (`80-*`,
`99-*`) podem sobrescrever `MODE`/`GROUP`; se outra regra local reivindicar o
mesmo nó, renomeie a nossa para `79-epomaker.rules`.

## Verificação

Sintaxe, antes de instalar:

```sh
udevadm verify packaging/70-epomaker.rules
```

Nó real (troque `hidraw5` pelo do teclado — `udevadm info -q property -n /dev/hidraw5 | grep ID_MODEL_ID`):

```sh
ls -l /dev/hidraw5
udevadm info -q property -n /dev/hidraw5 | grep -E 'ID_VENDOR_ID|ID_MODEL_ID|TAGS'
getfacl /dev/hidraw5 2>/dev/null | grep "user:$USER"
```

Esperado: `crw-rw----+ root plugdev`, `TAGS=:uaccess:epomaker:seat:`, e a ACL
`user:<você>:rw-`.

Simulação sem tocar no dispositivo (o udev lê a regra instalada e mostra o que
aplicaria):

```sh
udevadm test "$(udevadm info -q path -n /dev/hidraw5)" 2>&1 | grep -E '70-epomaker|MODE|GROUP|TAGS|epomaker'
```

A saída traz `Reading rules file: /etc/udev/rules.d/70-epomaker.rules`, uma
linha `GROUP="plugdev": Set group ID: …` e outra `MODE="0660": Set mode: 0660`
com o número da linha da regra, e fecha com `Current Tags: uaccess, epomaker,
seat`.

Teste de ponta a ponta, com a placa conectada:

```sh
epomaker identify 3151 5030
```

O `udevadm verify` avisa que `plugdev` não é um grupo de sistema ("device node
ownership by non-system accounts is deprecated"). O aviso não é erro e a regra
continua válida: o `TAG+="uaccess"` é o caminho suportado, o grupo é o reforço
pedido pela instalação em Debian/Ubuntu.

## Se o grupo `plugdev` não existir

Arch, CachyOS, Fedora e openSUSE não criam `plugdev` por padrão (Debian/Ubuntu
criam). O `TAG+="uaccess"` já resolve a sessão gráfica sozinho; o grupo é o
reforço. Para criá-lo:

```sh
getent group plugdev || sudo groupadd -r plugdev
sudo usermod -aG plugdev "$USER"
```

`usermod` só vale em sessões novas: saia e entre de novo (ou `newgrp plugdev`).
Confira com `id -nG | grep plugdev`. Se preferir não criar grupo nenhum,
remova `GROUP="plugdev"` da regra: `MODE="0660"` cai em `root:root` e quem
manda passa a ser só a ACL do `uaccess`.

Se o grupo existe mas o nó continua `root:root`, verifique se a linha 70 está
sendo lida (`udevadm test` mostra cada arquivo aplicado) e se uma regra
posterior não reescreveu `MODE`/`GROUP`.

## Regenerar a lista depois de mudar o catálogo

```sh
python3 - <<'PY'
import json, pathlib
pairs = set()

def walk(node):
    if isinstance(node, dict):
        v, p = node.get("vendorId"), node.get("productId")
        if isinstance(v, int) and isinstance(p, int):
            pairs.add((v, p))
        v, p = node.get("wirelessVid"), node.get("wirelessPid")
        if isinstance(v, int) and isinstance(p, int):
            pairs.add((v, p))
        for value in node.values():
            walk(value)
    elif isinstance(node, list):
        for value in node:
            walk(value)

for path in pathlib.Path("crates/epomaker-registry/data").glob("*.json"):
    walk(json.loads(path.read_text()))

by_vendor = {}
for v, p in sorted(pairs):
    by_vendor.setdefault(v, []).append(p)
for v, products in by_vendor.items():
    ids = "|".join(f"{p:04x}" for p in sorted(products))
    print(f'SUBSYSTEM=="hidraw", ATTRS{{idVendor}}=="{v:04x}", ATTRS{{idProduct}}=="{ids}", '
          'MODE="0660", GROUP="plugdev", TAG+="uaccess", TAG+="epomaker"')
PY
```

## Desinstalar

```sh
sudo rm /etc/udev/rules.d/70-epomaker.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw --action=change
```
