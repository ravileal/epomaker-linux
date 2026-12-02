#!/usr/bin/env bash
# Daemon-only session: iot_manager_rs.exe (which spawns common_hid_rs.exe) with
# the fake HE65 V2 present. Prints the filter/creation lines this daemon logs.
#
# Usage: iot-capture.sh [seconds] [tag] [extra uhid-vendor args…]
set -uo pipefail
HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$HERE/../../../.." && pwd)
SECS=${1:-40}
TAG=${2:-iot}
shift 2 2>/dev/null || true

BIN="$ROOT/target/debug/uhid-vendor"
export WINEPREFIX=${WINEPREFIX:-$ROOT/re/analysis/capture/prefix}
export WINEDLLOVERRIDES="mscoree,mshtml="
export LIBGL_ALWAYS_SOFTWARE=1
export WINEDEBUG=${WINEDEBUG:-+plugplay}
IOT="$WINEPREFIX/drive_c/users/ravi/AppData/Roaming/EPOMAKER Driver v4/iot_manager"

FRAMES="$HERE/frames.$TAG.jsonl"
LOG="$HERE/iot.$TAG.log"
VOUT="$HERE/vendor.$TAG.out"

pkill -f 'uhid-ven[d]or' 2>/dev/null
pkill -f 'iot_manager_rs|common_hid_rs' 2>/dev/null
wineserver -k 2>/dev/null
sleep 2

"$BIN" --log "$FRAMES" --seconds $((SECS + 60)) "$@" >"$VOUT" 2>&1 &
VENDOR_PID=$!
for _ in $(seq 1 100); do
  grep -q 'pronto' "$VOUT" 2>/dev/null && break
  sleep 0.1
done
sleep 1
cat "$VOUT"

cd "$IOT" || exit 1
timeout --signal=KILL "$SECS" xvfb-run -a -s "-screen 0 1280x800x24" \
  wine iot_manager_rs.exe >"$LOG" 2>&1
rc=$?

kill "$VENDOR_PID" 2>/dev/null
wait "$VENDOR_PID" 2>/dev/null

echo "--- iot rc=$rc ---"
grep -vE "plugplay|lsfg-vk|fixme" "$LOG" | tail -25
echo "--- frames ---"
echo "set-report=$(grep -c '"set-report"' "$FRAMES" 2>/dev/null || echo 0) get-report=$(grep -c '"get-report"' "$FRAMES" 2>/dev/null || echo 0)"
