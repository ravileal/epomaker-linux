#!/usr/bin/env bash
# Screenshots of the window, all from the local fixtures — no HID is opened.
#
# Each shot starts the binary on its own Xvfb display, waits for the first
# frame and grabs the root window with ImageMagick's `import`. The startup
# flags (EPOMAKER_GUI_DEMO / _TAB / _ADVANCED / _SELECT / _CONFIRM) exist so a
# screenshot is reproducible: same screen, same dialogs, every run.
#
# usage: scripts/screenshots.sh [outdir]
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${EPOMAKER_GUI_BIN:-$here/../../target/debug/epomaker-gui}"
out="${1:-$here/screenshots}"
display="${SCREENSHOT_DISPLAY:-:97}"
size="1440x960x24"

mkdir -p "$out"
if [ ! -x "$bin" ]; then
  echo "binary not found: $bin (run: cargo build -p epomaker-gui)" >&2
  exit 1
fi

pkill -x "Xvfb" >/dev/null 2>&1 || true
Xvfb "$display" -screen 0 "$size" >/tmp/xvfb-screenshots.log 2>&1 &
xvfb_pid=$!
trap 'kill "$xvfb_pid" 2>/dev/null || true; pkill -x epomaker-gui >/dev/null 2>&1 || true' EXIT
sleep 2

shot() {
  local name="$1"; shift
  env DISPLAY="$display" "$@" "$bin" >/tmp/epomaker-gui-shot.log 2>&1 &
  local app_pid=$!
  # First frames are enough: the demo never waits on hardware.
  sleep 5
  # Fill the virtual screen: without a window manager the 1360x900 window
  # would leave a black root strip on the right and bottom.
  local win
  win="$(DISPLAY="$display" xdotool search --name 'EPOMAKER' 2>/dev/null | head -1)"
  if [ -n "$win" ]; then
    DISPLAY="$display" xdotool windowsize "$win" 1440 960 2>/dev/null || true
    DISPLAY="$display" xdotool windowmove "$win" 0 0 2>/dev/null || true
  fi
  # Park the pointer in the corner: no key hover, no tooltip in the shot.
  DISPLAY="$display" xdotool mousemove 3 3 2>/dev/null || true
  sleep 2
  DISPLAY="$display" import -window root "$out/$name.png"
  kill "$app_pid" >/dev/null 2>&1 || true
  wait "$app_pid" 2>/dev/null || true
  echo "  $out/$name.png"
}

shot_scrolled() {
  local name="$1"; shift
  env DISPLAY="$display" "$@" "$bin" >/tmp/epomaker-gui-shot.log 2>&1 &
  local app_pid=$!
  sleep 5
  local win
  win="$(DISPLAY="$display" xdotool search --name 'EPOMAKER' 2>/dev/null | head -1)"
  if [ -n "$win" ]; then
    DISPLAY="$display" xdotool windowsize "$win" 1440 960 2>/dev/null || true
    DISPLAY="$display" xdotool windowmove "$win" 0 0 2>/dev/null || true
  fi
  # Rola o conteúdo até os comandos simples.
  DISPLAY="$display" xdotool mousemove 900 700 2>/dev/null || true
  DISPLAY="$display" xdotool click --repeat 14 --delay 40 5 2>/dev/null || true
  sleep 1
  DISPLAY="$display" xdotool mousemove 3 3 2>/dev/null || true
  sleep 1
  DISPLAY="$display" import -window root "$out/$name.png"
  kill "$app_pid" >/dev/null 2>&1 || true
  wait "$app_pid" 2>/dev/null || true
  echo "  $out/$name.png"
}

echo "escrevendo em $out"
# Fixtures determinísticas para a aba Tela (o repo não guarda binários).
fixtures="$out/fixtures"
mkdir -p "$fixtures/anim"
# Containers for the Configurações locais shot: the repo's own acceptance
# backups, copied into the fixture dir so the page lists real files without
# reading the user's home.
mkdir -p "$fixtures/backups"
for name in epomaker-accept.backup.epbak epomaker-accept.backup.json; do
  if [ -f "$here/../../$name" ]; then
    cp "$here/../../$name" "$fixtures/backups/$name"
  fi
done
# A minimal schema-3 region backup, so the shot shows a recognised container
# and the import card. It carries only the identity region: enough to verify
# the schema and the format label, not a fabricated keyboard state.
cat > "$fixtures/backups/3151-5030-fixture.json" <<'JSON'
{
  "schema": 3,
  "family": "royuan-gen2",
  "scope": "gen2",
  "identity": {
    "vendor_id": 12625,
    "product_id": 20528,
    "model": "EPOMAKER HE65 V2"
  },
  "note": "fixture local para a captura de tela (sem HID)",
  "regions": [
    {
      "kind": "identity",
      "status": "supported",
      "bytes": [51, 49, 53, 49]
    }
  ]
}
JSON
im=""
if command -v magick >/dev/null 2>&1; then im=magick; elif command -v convert >/dev/null 2>&1; then im=convert; fi
if [ -n "$im" ]; then
  "$im" -size 320x172 gradient:'#0f766e-#0b1020' -gravity center -pointsize 30 \
    -fill '#ffffff' -annotate +0+0 'EPOMAKER\nTELA 320x172' "$fixtures/tela-demo.png" 2>/dev/null || true
  for pair in "frame1:#134e4a" "frame2:#1e3a8a" "frame10:#7c2d12"; do
    name="${pair%%:*}"; color="${pair##*:}"
    "$im" -size 320x172 "xc:$color" -gravity center -pointsize 48 \
      -fill '#ffffff' -annotate +0+0 "$name" "$fixtures/anim/$name.png" 2>/dev/null || true
  done
fi
shot 01-teclado               EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_CHOICE=3a
shot 02-teclado-avancado      EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_EDITOR_TAB=avancado
shot 03-confirmacao-slot      EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_CONFIRM=slot
shot 04-macro                 EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=macro EPOMAKER_GUI_ADVANCED=1
shot 05-fn                    EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=fn EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_FN_DEMO=1
shot 06-mouse                 EPOMAKER_GUI_MOUSE_DEMO=1 EPOMAKER_GUI_TAB=mouse EPOMAKER_GUI_ADVANCED=1
shot 07-confirmacao-mouse     EPOMAKER_GUI_MOUSE_DEMO=1 EPOMAKER_GUI_TAB=mouse EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_CONFIRM=mouse
shot 08-ajustes               EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=settings EPOMAKER_GUI_ADVANCED=1
shot 09-confirmacao-ajuste    EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=settings EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_CONFIRM=settings
shot 10-backup                EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=backup
shot 11-tela                  EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=tela
shot 17-tela-sem-painel       EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1
shot 18-tela                  EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_SCREEN_IMAGE="$fixtures/tela-demo.png"
shot 19-confirmacao-tela-imagem EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_SCREEN_IMAGE="$fixtures/tela-demo.png" EPOMAKER_GUI_CONFIRM=screen-image
shot 20-tela-animacao         EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_SCREEN_ANIMATION="$fixtures/anim"
shot 21-confirmacao-tela-animacao EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_SCREEN_ANIMATION="$fixtures/anim" EPOMAKER_GUI_CONFIRM=screen-animation
shot_scrolled 22-tela-comandos EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_SCREEN_IMAGE="$fixtures/tela-demo.png"
shot 23-tela-avancado-desligado EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela
shot 24-confirmacao-tela-relogio EPOMAKER_GUI_SCREEN_DEMO=1 EPOMAKER_GUI_TAB=tela EPOMAKER_GUI_ADVANCED=1 EPOMAKER_GUI_CONFIRM=screen-clock
shot 12-sobre                 EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=sobre EPOMAKER_GUI_ADVANCED=1
shot 13-key-scheme           EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_SUB=key-scheme
shot 14-functions            EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_SUB=functions
shot 15-dual-key             EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_SELECT=41 EPOMAKER_GUI_SUB=dual-key
shot 16-magnetic-switch      EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_EDITOR_TAB=magnetic
shot 25-magnetic-editor      EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_EDITOR_TAB=magnetic
shot 26-confirmacao-magnetic EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_EDITOR_TAB=magnetic EPOMAKER_GUI_CONFIRM=magnetic
shot 27-teste-teclado       EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=keytest
shot 28-teste-mouse         EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=mousetest
shot 29-configuracoes-locais EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=local EPOMAKER_BACKUP_DIR="$fixtures/backups"
shot_scrolled 30-configuracoes-locais-importar EPOMAKER_GUI_DEMO=1 EPOMAKER_GUI_TAB=local EPOMAKER_BACKUP_DIR="$fixtures/backups"
echo "pronto"
