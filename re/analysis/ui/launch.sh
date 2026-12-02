#!/usr/bin/env bash
# Launch vendor app under Xvfb :73 with Chromium remote debugging on 9445.
set -uo pipefail
HERE=/home/ravi/projects/epomaker-linux/re/analysis/ui
export WINEPREFIX=/home/ravi/projects/epomaker-linux/re/analysis/capture/prefix
export WINEDLLOVERRIDES="mscoree,mshtml="
export LIBGL_ALWAYS_SOFTWARE=1
export WINEDEBUG=-all
export DISPLAY=:73
exec wine "C:\\users\\ravi\\AppData\\Local\\Programs\\EPOMAKER Driver v4\\EPOMAKER Driver v4.exe" \
  --remote-debugging-port=9445 --no-sandbox >"$HERE/app.log" 2>&1
