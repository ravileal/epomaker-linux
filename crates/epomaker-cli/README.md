# `epomaker` — uso do caminho de escrita (PT-BR)

O binário `epomaker` continua read-only por padrão. Os quatro comandos abaixo
formam o caminho **reversível**: capturam o estado inteiro antes de qualquer
frame, imprimem o plano primeiro e só escrevem quando o chamador passa
`--yes`. Sem a flag, todo comando roda em modo `--plan`, mostra os opcodes
exatos que enviaria e sai com sucesso sem tocar no teclado.

Backup, diff e plano não escrevem no teclado. `restore` e `apply` exigem um
arquivo de backup em disco para a placa conectada; `restore` também recusa um
arquivo cuja identidade (VID/PID/família) não seja a da placa.

## 1. Capturar o estado antes de mexer

```bash
epomaker backup 3151 5038 --out ~/backups/he108-antes.epbk
```

Grava o arquivo pedido e uma cópia no diretório convencional
(`~/.local/share/epomaker/backups/3151-5038.epbk`, ou
`$EPOMAKER_BACKUP_DIR`), imprime o caminho e um resumo por seção
(identidade, páginas, slots, perfis e a cor atual).

## 2. Ver o que mudou entre dois backups

```bash
epomaker diff ~/backups/he108-antes.epbk ~/backups/he108-depois.epbk
```

Lista as mudanças semânticas (perfil, camada, slot, valor dos dois lados) e
fecha com as contagens: total, slots, macros, iluminação e se a identidade
difere.

## 3. Restaurar um backup — plano primeiro

```bash
epomaker restore ~/backups/he108-antes.epbk --plan
```

Lê o estado atual (só GET), compara com o arquivo e imprime cada escrita com o
opcode correspondente (`0x13`/`0x15` para slot no yc500, `0x0A`/`0x10` no
gen2, `0x07` para `SET_LEDPARAM`) e os GETs de conferência
(`0x89`/`0x8A`, `0x90`, `0x87`). Nada é enviado.

Para aplicar de verdade, com a invariante completa (backup de segurança em
disco → escrita → releitura → restore automático em divergência):

```bash
epomaker restore ~/backups/he108-antes.epbk --yes
```

## 4. Remapear uma tecla — plano primeiro

```bash
epomaker apply --keymap base:12:hid:04 --plan
```

`CAMADA` é `base` ou `fn`; `INDICE` vai de 0 a 127; `VALOR` aceita
`hid:04`, `consumer:00E9`, `macro:1,3` ou `raw:0A010000`. Opções:
`--profile 0..7` (padrão 0) e `--backup PATH` (padrão: o arquivo convencional
da placa). O plano mostra o opcode de escrita e o GET usado na releitura.

```bash
epomaker apply --keymap fn:3:consumer:00E9 --plan
epomaker apply --keymap base:12:hid:04 --yes
```

`apply` recusa quando não existe backup em disco para a placa, e a recusa
acontece antes de qualquer frame.

## Regras que o código garante

- Sem `--yes`, o contador de escritas do dispositivo fica em zero; o teste
  `apply_sem_yes_nao_escreve_nada` prova isso contra o simulador.
- O plano é montado a partir da tabela resolvida em `protocol-variants`; uma
  resolução ambígua é erro de abertura, não um palpite.
- `restore` confere a identidade do arquivo contra a placa antes de ler
  qualquer página.
- Toda escrita real grava o estado anterior em
  `3151-5038.pre-write.ops.json` e usa a invariante de `epomaker-ops`
  (escrita → releitura → restore em divergência).
