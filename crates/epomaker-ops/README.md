# epomaker-ops

Orquestrador de escrita **reversível** para teclados EPOMAKER/ROYUAN.

Escrever num teclado ROYUAN não tem confirmação: o frame de `SET_KEYMATRIX` sai
sem ACK, o firmware aplica o que chegar, e o mesmo número de opcode pode
significar outra coisa em outra família — `0x09` é `SET_KEYMATRIX` no yc500 e
`SET_KBOPTION` no gen2. Uma escrita errada não dá erro: grava num registrador
vivo do teclado.

Esta crate não inventa protocolo. Ela impõe uma **ordem** em volta do que já
existe (`royuan-codec` para os bytes, `protocol-variants` para os opcodes) e uma
regra única: *nada é escrito sem backup verificado, e toda escrita é conferida
lendo de volta; se a leitura discordar, o teclado volta ao estado do backup e o
chamador recebe um erro que diz exatamente o que divergiu.*

Nada aqui abre `/dev/hidraw`. Todo acesso a hardware passa pela trait
`Keyboard`, implementada por um transporte real (`epomaker-hid`) ou pelo dublê
de teste `SimulatedKeyboard`.

---

## A invariante, como linha do tempo

```
t0  Backup::capture
      lê 8 perfis × 2 camadas × N páginas + LEDPARAM
      qualquer leitura que falhe, ou que venha com menos bytes que a página
      desta família, aborta aqui — nada foi escrito

t1  Backup::save(path)
      grava JSON e RELÊ o arquivo; digest diferente = erro

t2  apply: backup obrigatório
      o arquivo existe?
      o arquivo em disco é ESTE backup (digest FNV-1a)?
      o backup cobre a grade inteira (8 × 2 × N páginas, cada uma no tamanho
      certo)?
      ── falha em qualquer um: retorna erro, zero bytes escritos

t3  apply: variante resolvida
      re-resolve os seis comandos em protocol-variants
      Ambiguous → erro com candidatos, zero bytes escritos

t4  apply: perfil compatível com o dispositivo
      compara família e, operação por operação, opcode + sentinela de cabeçalho
      yc500 falando com gen2 → erro com os dois opcodes, zero bytes escritos

t5  apply: plano endereçável
      todo slot do plano tem que existir no fio desta família
      (no yc500 os slots 126 e 127 não são transmitidos → recusa)

t6  apply: estado de partida
      o teclado tem que estar no estado do backup, ou já no estado alvo
      (repetir a mesma escrita é seguro; qualquer outro estado → backup vencido)

t7  apply: escreve
      uma escrita por slot, mais uma para a iluminação se o plano a inclui

t8  apply: leitura de volta
      relê cada página tocada + LEDPARAM
      compara byte a byte contra o backup já corrigido pelo plano

t9  apply: divergiu
      restaura a região tocada a partir do backup
      relê e confirma a restauração
      devolve erro nomeando região, offset e os dois valores
```

Depois de `t9` bem-sucedido, o teclado está byte a byte no estado do backup — é
o que o teste `apos_falha_o_estado_e_byte_a_byte_o_do_backup` compara, numa
imagem canônica de 8 × 2 × N páginas + 7 bytes de luz.

## Como usar

```rust
use epomaker_ops::{apply, Backup, BoardProfile, Plan, Slot, SimulatedKeyboard};
use royuan_codec::{KeySlot, LayerKind};

let profile = BoardProfile::open("yc500")?;          // slug de variante ou family id
let mut kb = SimulatedKeyboard::new(profile.family()); // transporte real no lugar deste

let backup = Backup::capture(&mut kb, &profile, "antes do remap")?;
backup.save("/tmp/backup.json".as_ref())?;

let plan = Plan::new().and_slot(
    Slot::new(LayerKind::Base, 0, 12),
    KeySlot::Hid { usage: 0x04 },
);
let done = apply(&mut kb, &profile, &plan, &backup, "/tmp/backup.json".as_ref())?;
assert_eq!(done.writes, 1);
```

`BoardProfile::open("nao-e-teclado")` falha; `open_requiring(scope, &[...])`
permite exigir comandos extras e é assim que a ambiguidade apareceria no fluxo
de um handshake.

## Mapa dos módulos

| módulo | papel |
|---|---|
| `keyboard` | trait `Keyboard` (6 operações), endereçamento slot→página→offset, `Shape`/`Opcodes`, `check_compatible`, `read_image` |
| `profile` | `BoardProfile`: resolve a variante em `protocol-variants` e **deduz** a família comparando os números com as tabelas de `royuan-codec` |
| `backup` | `Backup::capture/save/load`, digest, `verify_complete`, `image`, `patched` |
| `plan` | `Plan`/`PlanOp` e `Touched` (a região que o restore devolve) |
| `apply` | `apply`, `restore`, `Applied`, `Divergence` |
| `sim` | `SimulatedKeyboard` + `Fault` (DropWrite, CorruptWrite, ShortPage, StaleReadBack, ForeignOpcode, ReadError) |
| `error` | `OpError`, com região e estado em toda variante |

## O que os testes provam

23 testes de integração + 1 doc-test (`cargo test`):

| teste | invariante |
|---|---|
| `apply_sem_backup_em_disco_e_recusado` | `t2` — sem arquivo de backup, nenhuma escrita chega ao fio |
| `apply_com_backup_adulterado_e_recusado` | `t2` — arquivo com outro digest é recusado |
| `captura_recusa_leitura_curta` / `..._com_erro` | `t0` — 55 de 56 bytes aborta o backup |
| `backup_cobre_a_grade_inteira` | `t0`/`t1` — 144 páginas (yc500) ou 160 (gen2), round-trip em disco, imagem igual ao que o teclado devolve |
| `escrita_perdida_e_detectada_e_restaurada` | `t7`–`t9` — escrita descartada é vista na releitura, restore roda, erro nomeia página e offset |
| `escrita_corrompida_muda_o_estado_e_o_restore_desfaz` | o restore desfaz uma mutação **real** (o teste confirma que a corrupção mudou o estado antes de restaurar) |
| `leitura_de_volta_obsoleta_e_detectada_e_restaurada` | `t8` — cache do firmware não engana o orquestrador |
| `opcode_de_yc500_num_gen2_e_recusado_antes_de_qualquer_byte` | `t4` — perfil yc500 contra dispositivo gen2, `writes() == 0`, erro com `0x09`/`0x0a` |
| `variante_ambigua_e_recusada` | `t3` — `GET_RF_VERSION` 128 vs 197 não é escolhido no chute |
| `escopo_que_nao_e_teclado_e_recusado` | dongle e escopo inexistente não viram perfil |
| `tabela_das_variantes_bate_com_o_codec` | as 10 variantes de teclado fecham com uma das duas famílias de `royuan-codec` |
| `apos_falha_o_estado_e_byte_a_byte_o_do_backup` | `t9` — plano em duas páginas com duas falhas volta ao byte do backup |
| `backup_desatualizado_e_recusado_antes_de_escrever` | `t6` — teclado mudou desde a captura, nada é escrito |
| `restore_e_idempotente` | rodar o restore duas vezes deixa o mesmo estado |
| `aplicar_o_mesmo_plano_duas_vezes_nao_muda_nada` | segunda aplicação converge para o mesmo byte |
| `enderecamento_de_slot_respeita_a_familia` | slot 127 existe no gen2 (página 9, offset 4) e não no yc500 |
| `iluminacao_entra_no_plano_e_no_read_back` | LEDPARAM é conferido e restaurado como o keymap |
| `plano_vazio_e_recusado` | plano vazio não é "sucesso", é erro |

## O backup em disco

JSON com esquema versionado (`schema: 1`): escopo, variante, família, uma
entrada por página (`camada`, `perfil`, `página`, `bytes`) e o `LEDPARAM`
tipado. `save` relê o arquivo e compara o digest FNV-1a do conteúdo; `apply`
recalcula o mesmo digest e recusa qualquer arquivo que não seja exatamente o
backup em memória. Não há hash criptográfico: o objetivo é detectar troca
acidental, não adversário.

## O que NÃO está coberto

1. **Handshake / identificação de modelo.** Nada aqui descobre qual placa está
   do outro lado. O escopo de protocolo entra por parâmetro, e a família é
   deduzida dos opcodes resolvidos. `IDENTIFY` (0x8F), `GET_SKU` (0xD0) e a
   leitura de revisão ficam de fora — inclusive porque `FEA_CMD_GET_RF_VERSION`
   é justamente onde a família RongYuan se divide (128 vs 197), o que faria
   `open_requiring` recusar o perfil.
2. **Cadência do relay 2.4 GHz.** `RelayTarget`, `ReceiverStatus`, o intervalo
   entre frames e a troca de canal não são modelados; o `Keyboard` é síncrono e
   assume que cada operação completa antes da próxima.
3. **Firmware.** Nada de bootloader, `SET_FLASHCHIPERASSE`, atualização de
   firmware ou verificação de versão. Uma escrita interrompida por queda de
   energia durante um flash de firmware está fora do escopo.
4. **Macro e USERPIC.** O backup cobre keymap (base + Fn) e LEDPARAM. Blobs de
   macro (`SET_MACRO`, 256 bytes por slot) e imagens (`SET_USERPIC`) não são
   capturados, então também não são reversíveis por esta crate.
5. **Troca de perfil ativo.** Escrever num perfil que não é o corrente exige
   `SET_PROFILE` (0x05 yc500 / 0x04 gen2); o plano assume que o perfil alvo já
   está selecionado. `GET_PROFILE`/`SET_PROFILE` não estão no conjunto
   obrigatório de resolução.
6. **Divergência de cabeçalho da camada Fn no gen2.** O documento publica
   `[perfil, 0xFF, página, len, last, os]` e o módulo do fornecedor usa
   `[perfil, 0, 0xFF, página, len, last, 0]` (`encode_gen2_fn_page_vendor` no
   `royuan-codec`). Aqui a comparação de compatibilidade usa opcode (0x10 nas
   duas famílias) e sentinela grosseiro; as duas formas de cabeçalho não são
   distinguidas.
7. **Nibble de flags de LED por placa.** `LedFlags` 7/8 é invertido em minoria
   das placas e a inversão não é modelada por família — o valor lido é gravado
   como está, sem reinterpretação.
8. **Transporte real.** A crate não abre dispositivo nenhum. Quem implementa
   `Keyboard` (com o report de 64 bytes, report ID 0 e o checksum Bit7/Bit8)
   precisa garantir que uma escrita devolvida como `Ok` realmente saiu.
9. **Atomicidade do arquivo de backup.** `save` grava e relê, mas não usa
   `rename` atômico nem `fsync`; um crash no meio da gravação pode deixar um
   JSON truncado — que `load` recusa (o erro é seguro, o arquivo é que se
   perde).
10. **Slots 126 e 127 do yc500.** Existem no firmware e não têm caminho de fio:
    não entram no backup, portanto não podem ser escritos com segurança —
    `Slot::locate` recusa.

## Build

Crate autônoma (declara `[workspace]` vazio), fora dos membros do workspace da
raiz:

```
cd re/impl2/ops
cargo test
```
