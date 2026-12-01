# Sessão de hardware — roteiro medido

Regras que vieram de duas placas deixadas surdas em 1/dez:

1. **Eco não é resposta.** Um feature report lido depois de uma escrita que o aparelho
   ignorou devolve o próprio frame. `get()` e `snapshot` já recusam isso.
2. **Nunca mande opcode de outra família.** `0x09` é leitura de keymap no yc500 e
   `SET_KBOPTION` — escrita de bitfield — no gen2. Foi isso que travou a HE65 V2.
3. **A placa precisa de ~25 s após enumerar** antes de falar. Antes disso ela ecoa.
4. **Rajada mata a janela.** Uma sonda por vez, com pausa, e aborto no primeiro timeout.

## Sequência (HE65 V2, 3151:5030, gen2)

```sh
# 1. enumeração e descritor — não toca no aparelho
epomaker discover

# 2. liveness: só 0x8F, e só depois do settle
sleep 25
epomaker identify 0x3151 0x5030
#    esperado: deviceID 0x0D59, bytes [7]=09 [8]=04 ainda desconhecidos

# 3. varredura de leitura com o read plan do gen2 (allowlist + aborto automático)
epomaker probe-sweep 0x3151 0x5030 --settle-ms 30000 --gap-ms 800 \
    --stop-on-deaf --out /tmp/sweep-he65.json

# 4. se algum GET respondeu: backup completo (não escreve)
epomaker backup 0x3151 0x5030 --out ~/he65.backup.json

# 5. prova física: um slot reversível, read-back, restore, snapshot final
epomaker-accept run --yes --require-hardware --vid 0x3151 --pid 0x5030
epomaker-accept verify --require-hardware epomaker-accept.proof.json
```

## Sinais e o que fazer

| sintoma | leitura | ação |
|---|---|---|
| reply idêntico ao pedido | eco | não insista; passe ao próximo candidato do plano |
| `ioctl (SFEATURE): Connection timed out` | placa surda | **replug** — nenhum frame resolve |
| `Connection timed out` só em `GET` | opcode existe mas não aceita aquele payload | tente o próximo candidato |
| timeout em todas as interfaces | placa em estado de sessão quebrado | replug e **uma** sonda |

## O que ainda não está provado

- Se o `0xAA`-prefixado é o enquadramento desta família (metade dos comandos do vendor usa).
- Se `0x84/0x86/0x89/0x91/0x83` precisam de payload (a varredura atual manda frame vazio).
- O significado de `[7]=09 [8]=04` na resposta do identify: candidatos são contagem de perfis
  e revisão de firmware; nenhuma fonte confirma.
- Se o firmware honra as tabelas de `light_mode > 0` (o SDK só escreve no endereço 25).
