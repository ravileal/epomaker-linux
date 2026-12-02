#!/usr/bin/env bash
# Probe: does Wine's winebus see the fake HE65? Prints the device struct it
# builds (vid/pid/interface/is_hidraw) and the "creating … with usages" line.
# Usage: probe-winebus.sh <log> [seconds]
set -uo pipefail
HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$HERE/../../../.." && pwd)
LOG=${1:-$HERE/winebus-probe.log}
SECS=${2:-60}
BIN="$ROOT/target/debug/uhid-vendor"

export WINEPREFIX=${WINEPREFIX:-$ROOT/re/analysis/capture/prefix}
export WINEDLLOVERRIDES="mscoree,mshtml="
export WINEDEBUG="+winebus"
export LIBGL_ALWAYS_SOFTWARE=1

pkill -f 'uhid-ven[d]or' 2>/dev/null
wineserver -k 2>/dev/null
sleep 2

"$BIN" --log "$HERE/frames.jsonl" --seconds "$SECS" >"$HERE/uhid-vendor.out" 2>&1 &
VENDOR_PID=$!
for _ in $(seq 1 60); do
  [ -e /dev/hidraw9 ] || [ -e /dev/hidraw10 ] && break
  grep -q 'pronto' "$HERE/uhid-vendor.out" 2>/dev/null && break
  sleep 0.1
done
sleep 1

timeout --signal=KILL 45 xvfb-run -a -s "-screen 0 1280x800x24" \
  wine cmd /c exit >"$LOG" 2>&1

grep -E '3151|5030|hidraw|usages' "$LOG" | tail -20
echo "--- vendor ---"
cat "$HERE/uhid-vendor.out"
kill "$VENDOR_PID" 2>/dev/null
wait "$VENDOR_PID" 2>/dev/null
