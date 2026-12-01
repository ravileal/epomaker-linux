#!/usr/bin/env bash
# score.sh — o número não pode andar sozinho.
#
# Roda os testes do workspace, roda a régua (tools/ruler.py) e compara o
# resultado com tools/ruler-snapshot.json. Sai diferente de zero se um teste
# falhar ou se o número geral cair contra o snapshot.
#
#   tools/score.sh            # mede e compara (primeira vez: cria o snapshot)
#   tools/score.sh --update   # mede e grava o snapshot novo (só após melhora real)
#
# Funciona de qualquer diretório: tudo é resolvido a partir de BASH_SOURCE.
set -uo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$SCRIPT_DIR/.." && pwd)
RULER="$ROOT/tools/ruler.py"
SNAPSHOT="$ROOT/tools/ruler-snapshot.json"

UPDATE=0
for arg in "$@"; do
    case "$arg" in
        -u|--update) UPDATE=1 ;;
        -h|--help)
            cat <<'USAGE'
score.sh — o número não pode andar sozinho.

Roda os testes do workspace, roda a régua (tools/ruler.py) e compara o
resultado com tools/ruler-snapshot.json. Sai diferente de zero se um teste
falhar ou se o número geral cair contra o snapshot.

  tools/score.sh            # mede e compara (primeira vez: cria o snapshot)
  tools/score.sh --update   # mede e grava o snapshot novo (só após melhora real)

Funciona de qualquer diretório: tudo é resolvido a partir de BASH_SOURCE.
USAGE
            exit 0
            ;;
        *)
            echo "score: argumento desconhecido: $arg" >&2
            exit 2
            ;;
    esac
done

CARGO=${CARGO:-$(command -v cargo || true)}
if [ -z "$CARGO" ] && [ -x "$HOME/.cargo/bin/cargo" ]; then
    CARGO="$HOME/.cargo/bin/cargo"
fi
if [ -z "$CARGO" ]; then
    echo "score: cargo não encontrado (nem no PATH, nem em ~/.cargo/bin)" >&2
    exit 3
fi
PYTHON=${PYTHON:-$(command -v python3 || true)}
if [ -z "$PYTHON" ]; then
    echo "score: python3 não encontrado" >&2
    exit 3
fi
if [ ! -f "$RULER" ]; then
    echo "score: régua ausente: $RULER" >&2
    exit 3
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/epomaker-score.XXXXXX")
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

TEST_LOG="$WORK/tests.log"
RULER_JSON="$WORK/ruler.json"
RULER_ERR="$WORK/ruler.err"

# --- 1. testes do workspace -------------------------------------------------
echo "== testes =="
( cd "$ROOT" && "$CARGO" test --workspace --no-fail-fast ) >"$TEST_LOG" 2>&1
TEST_RC=$?

read -r PASSED FAILED < <(awk '
    /^test result:/ {
        for (i = 1; i <= NF; i++) {
            if ($i == "passed;") p += $(i - 1)
            if ($i == "failed;") f += $(i - 1)
        }
    }
    END { printf "%d %d\n", p + 0, f + 0 }
' "$TEST_LOG")

if [ "$TEST_RC" -eq 0 ] && [ "$FAILED" -eq 0 ] && [ "$PASSED" -gt 0 ]; then
    echo "   $PASSED passaram, 0 falharam"
else
    echo "   $PASSED passaram, $FAILED falharam (cargo saiu com $TEST_RC)"
    grep -E '^test .* FAILED|^error(\[|:)' "$TEST_LOG" | head -20
    echo "   log completo: $(grep -c . "$TEST_LOG") linhas — rode 'cargo test --workspace' para ver"
fi

# --- 2. régua ---------------------------------------------------------------
echo "== régua =="
if [ "$UPDATE" -eq 1 ] || [ ! -f "$SNAPSHOT" ]; then
    MODE=new
    "$PYTHON" "$RULER" --json --save "$SNAPSHOT" >"$RULER_JSON" 2>"$RULER_ERR"
    RULER_RC=$?
else
    MODE=compare
    "$PYTHON" "$RULER" --json --compare "$SNAPSHOT" >"$RULER_JSON" 2>"$RULER_ERR"
    RULER_RC=$?
fi

# Tabela legível: a formatação é da régua, não deste script.
"$PYTHON" "$RULER"

case "$MODE" in
    new)
        if [ "$RULER_RC" -eq 0 ]; then
            echo "   snapshot criado em tools/ruler-snapshot.json (baseline desta medição)"
        fi
        ;;
    compare)
        if [ -s "$RULER_ERR" ]; then
            sed 's/^/   /' "$RULER_ERR"
        fi
        ;;
esac

read -r IMPL CONF PHYS OVERALL < <(
    "$PYTHON" - "$RULER_JSON" <<'PY'
import json, sys
totals = json.load(open(sys.argv[1], encoding="utf-8"))["totals"]
print(
    f'{totals["implementation"] * 100:.1f}',
    f'{totals["conformance"] * 100:.1f}',
    f'{totals["physical"] * 100:.1f}',
    f'{totals["overall"] * 100:.1f}',
)
PY
)

# --- 3. veredito ------------------------------------------------------------
echo "== veredito =="
echo "   $PASSED testes ok · implementação $IMPL% · conformidade $CONF% · física $PHYS% · geral $OVERALL%"

STATUS=0
if [ "$TEST_RC" -ne 0 ] || [ "$FAILED" -ne 0 ]; then
    echo "   FALHOU: teste vermelho; o número não vale." >&2
    STATUS=1
fi
if [ "$RULER_RC" -eq 2 ]; then
    echo "   FALHOU: a régua não conseguiu medir (artefato de entrada faltando ou inconsistente)." >&2
    STATUS=1
elif [ "$RULER_RC" -ne 0 ]; then
    echo "   FALHOU: o score caiu contra tools/ruler-snapshot.json." >&2
    STATUS=1
fi
if [ "$STATUS" -eq 0 ]; then
    echo "   ok: nada regrediu."
fi
exit "$STATUS"
