# Repositório de pacotes (APT/RPM)

A cada release publicada, o workflow `.github/workflows/publish-packages-repo.yml`
baixa os assets `.deb` e `.rpm` da release, monta um repositório de pacotes e
publica em GitHub Pages (branch `gh-pages`).

- Página: <https://ravileal.github.io/epomaker-linux/>
- APT: <https://ravileal.github.io/epomaker-linux/apt>
- RPM: <https://ravileal.github.io/epomaker-linux/rpm>

**Aviso:** os pacotes ainda **não são assinados**. As instruções abaixo usam
`[trusted=yes]` (APT) e `gpgcheck=0` (RPM) para aceitar o repositório sem
assinatura. Quando a assinatura for adicionada, este documento será atualizado.

## APT (Debian/Ubuntu)

```sh
echo "deb [trusted=yes] https://ravileal.github.io/epomaker-linux/apt stable main" | sudo tee /etc/apt/sources.list.d/epomaker-linux.list
sudo apt-get update
sudo apt-get install epomaker-cli epomaker-gui
```

Para remover a fonte:

```sh
sudo rm /etc/apt/sources.list.d/epomaker-linux.list
sudo apt-get update
```

## RPM (Fedora/RHEL/openSUSE)

```sh
sudo tee /etc/yum.repos.d/epomaker-linux.repo <<'REPO'
[epomaker-linux]
name=epomaker-linux
baseurl=https://ravileal.github.io/epomaker-linux/rpm
enabled=1
gpgcheck=0
repo_gpgcheck=0
REPO

sudo dnf install epomaker-cli epomaker-gui
```

Para remover a fonte:

```sh
sudo rm /etc/yum.repos.d/epomaker-linux.repo
```

## Publicação manual

O workflow também pode ser disparado manualmente via `workflow_dispatch`
informando a `tag` da release (ex.: `release-1.2.3`).
