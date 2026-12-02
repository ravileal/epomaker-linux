#!/usr/bin/env bash
# Run the vendor HID daemon in a mount namespace where the real HE65 V2 is
# invisible to Wine, so the only 3151:5030 the vendor stack can see is our fake.
#
# The board is the user's typing keyboard: nothing here touches it on the host.
# Inside the namespace /dev/null is bind-mounted over its hidraw nodes (5, 6, 7
# on this machine) and over its /dev/bus/usb node, so wineusb/winebus open a
# character device that answers no ioctl and skip it.
#
# Usage: sudo -n bash isolate.sh <seconds> <tag> [extra uhid-vendor args…]
set -uo pipefail
HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd -- "$HERE/../../../.." && pwd)
SECS=${SECS:-${1:-40}}
TAG=${TAG:-${2:-iso}}
shift 2 2>/dev/null || true

if [ -z "${IN_NS:-}" ]; then
  [ "$(id -u)" -eq 0 ] || { echo "precisa de root para montar o namespace (sudo -n)" >&2; exit 1; }
  export IN_NS=1
  exec unshare -m --propagation private env IN_NS=1 SECS="$SECS" TAG="$TAG" \
    EXTRA="$*" bash "${BASH_SOURCE[0]}"
fi

WINEPREFIX=${WINEPREFIX:-$ROOT/re/analysis/capture/prefix}
IOT="$WINEPREFIX/drive_c/users/ravi/AppData/Roaming/EPOMAKER Driver v4/iot_manager"
FRAMES="$HERE/frames.$TAG.jsonl"
LOG="$HERE/iot.$TAG.log"
VOUT="$HERE/vendor.$TAG.out"

fail=0
for h in /sys/class/hidraw/hidraw*; do
  uevent="$h/device/uevent"
  grep -q 'HID_ID=0003:00003151:00005030' "$uevent" 2>/dev/null || continue
  readlink -f "$h/device" | grep -q '/uhid/' && continue
  node="/dev/$(basename "$h")"
  mount --bind /dev/null "$node" && echo "oculto: $node" || fail=1
done
# Hide the whole USB bus inside the namespace: wineusb then sees no USB device
# at all, which is cleaner than blinding its /dev/bus/usb node (that spins on
# EIO). The board's hidraw nodes go too, so only the fake can match 3151:5030.
# Hide the whole USB bus inside the namespace. Blinding /dev/bus/usb is not
# enough: wineusb enumerates through libudev/sysfs, so the sysfs tree has to
# disappear too. Only the fake (a hidraw device) survives.
mount -t tmpfs tmpfs /sys/bus/usb/devices && echo "oculto: /sys/bus/usb/devices (tmpfs)" || fail=1
[ "$fail" -eq 0 ] || { echo "mount --bind falhou" >&2; exit 1; }
echo "--- vinho só vê a placa falsa ---"

# The fake must exist before winebus enumerates: start it as ravi, then wine.
# USER/LOGNAME matter: Wine picks its profile directory (`C:\users\ravi`) from
# them, and a root-owned profile would start from an empty HID filter DB.
setpriv --reuid=1000 --regid=1000 --init-groups env HOME=/home/ravi USER=ravi LOGNAME=ravi \
  "$ROOT/target/debug/uhid-vendor" --log "$FRAMES" --seconds $((SECS + 120)) ${EXTRA:-} \
  >"$VOUT" 2>&1 &
VENDOR_PID=$!
for _ in $(seq 1 100); do
  grep -q 'pronto' "$VOUT" 2>/dev/null && break
  sleep 0.1
done
sleep 1
cat "$VOUT"

cd "$IOT" || exit 1
setpriv --reuid=1000 --regid=1000 --init-groups env HOME=/home/ravi USER=ravi LOGNAME=ravi \
  WINEPREFIX="$WINEPREFIX" WINEDLLOVERRIDES="mscoree,mshtml=" \
  LIBGL_ALWAYS_SOFTWARE=1 WINEDEBUG="${WINEDEBUG:-+plugplay}" \
  timeout --signal=KILL "$SECS" xvfb-run -a -s "-screen 0 1280x800x24" \
  wine iot_manager_rs.exe >"$LOG" 2>&1
rc=$?

kill "$VENDOR_PID" 2>/dev/null
wait "$VENDOR_PID" 2>/dev/null

echo "--- iot rc=$rc ---"
grep -vE "plugplay|lsfg-vk|fixme" "$LOG" | tail -25
echo "--- frames ---"
echo "set-report=$(grep -c '"set-report"' "$FRAMES" 2>/dev/null || echo 0) get-report=$(grep -c '"get-report"' "$FRAMES" 2>/dev/null || echo 0)"
