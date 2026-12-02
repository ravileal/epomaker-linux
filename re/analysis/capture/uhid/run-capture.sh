#!/usr/bin/env bash
# One impersonation session: fake HE65 V2 in /dev/uhid, vendor app under Wine.
#
# Usage: run-capture.sh [seconds] [tag] [extra uhid-vendor args…]
#
#   seconds   how long the app runs (default 90)
#   tag       output suffix: frames.<tag>.jsonl, app.<tag>.log, vendor.<tag>.out
#
# Everything lands next to this script. The fake is destroyed on exit; the
# vendor app is killed with SIGKILL after the timeout (Electron ignores TERM
# while the splash is up).
set -uo pipefail
HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$HERE/../../../.." && pwd)
SECS=${1:-90}
TAG=${2:-session}
shift 2 2>/dev/null || true

BIN="$ROOT/target/debug/uhid-vendor"
export WINEPREFIX=${WINEPREFIX:-$ROOT/re/analysis/capture/prefix}
export WINEDLLOVERRIDES="mscoree,mshtml="
export LIBGL_ALWAYS_SOFTWARE=1
export WINEDEBUG=${WINEDEBUG:-+plugplay}
APP="$WINEPREFIX/drive_c/users/ravi/AppData/Local/Programs/EPOMAKER Driver v4/EPOMAKER Driver v4.exe"

FRAMES="$HERE/frames.$TAG.jsonl"
LOG="$HERE/app.$TAG.log"
VOUT="$HERE/vendor.$TAG.out"

pkill -f 'uhid-ven[d]or' 2>/dev/null
wineserver -k 2>/dev/null
sleep 2

"$BIN" --log "$FRAMES" --seconds $((SECS + 60)) "$@" >"$VOUT" 2>&1 &
VENDOR_PID=$!

for _ in $(seq 1 100); do
  grep -q 'pronto' "$VOUT" 2>/dev/null && break
  sleep 0.1
done
sleep 1
echo "--- fake ---"
cat "$VOUT"

start=$(date +%s)
timeout --signal=KILL "$SECS" xvfb-run -a -s "-screen 0 1600x1000x24" \
  wine "$APP" >"$LOG" 2>&1
rc=$?
end=$(date +%s)
echo "--- app rc=$rc wall=$((end - start))s ---"

kill "$VENDOR_PID" 2>/dev/null
wait "$VENDOR_PID" 2>/dev/null

echo "--- vendor tail ---"
tail -3 "$VOUT"
echo "--- frames ---"
frames=$(grep -c '"set-report"' "$FRAMES" 2>/dev/null || echo 0)
gets=$(grep -c '"get-report"' "$FRAMES" 2>/dev/null || echo 0)
created=$(grep -c 'Device is created' "$LOG" 2>/dev/null || echo 0)
echo "set-report=$frames get-report=$gets 'Device is created'=$created"
grep -E 'HID Filters|Device is created|Failed to' "$LOG" | tail -12
