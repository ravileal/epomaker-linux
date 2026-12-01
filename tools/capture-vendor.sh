#!/usr/bin/env bash
# capture-vendor.sh — captura os feature reports HID que o app oficial EPOMAKER
# manda no fio, sem Windows e sem root.
#
# Roda o .exe sob wine como filho do strace, que decodifica os buffers de
# HIDIOCSFEATURE, e filtra do log só os frames endereçados a hidraw.
#
#   tools/capture-vendor.sh [opções] <app.exe> <log>
#   tools/capture-vendor.sh --parse-only [opções] <log>
#   tools/capture-vendor.sh --self-test
#
# Ver re/analysis/capture/README.md para o roteiro de UI e a tabela de frames.

set -euo pipefail

VERSION="1.0"
PROG=${0##*/}
SCRIPT_DIR=$(cd -- "$(dirname -- "$(readlink -f -- "${BASH_SOURCE[0]}")")" && pwd)
FIXTURES=${CAPTURE_FIXTURES:-$SCRIPT_DIR/../re/analysis/capture/fixtures}

# --------------------------------------------------------------------------
# mensagens

log()  { printf '%s: %s\n' "$PROG" "$*" >&2; }
die()  { local msg=$1 code=${2:-1}; log "$msg"; exit "$code"; }

usage() {
  cat <<'EOF'
capture-vendor.sh — capture the HID feature reports the vendor app sends,
without Windows and without root.

USAGE
  capture-vendor.sh [OPTIONS] <app.exe> <log>
  capture-vendor.sh --parse-only [OPTIONS] <log>
  capture-vendor.sh --self-test

MODES
  (default)        run the exe under wine+strace, then parse <log>
  --parse-only     do not run wine; parse an existing strace log
  --self-test      run the parser against the bundled synthetic fixture

OPTIONS
  --filter VID:PID   keep only frames for that device (hex, e.g. 3151:5030).
                     A hidraw node ("hidraw7") is accepted as a shortcut.
  --summary          group frames by opcode (first byte) and print counts
                     instead of the frame list
  --with-reads       also print HIDIOCGFEATURE replies (default: writes only)
  --no-writes        trace ioctl only; Electron/Chromium emits a flood of
                     write() lines, so use this for long interactive sessions
  --timeout SECS     stop the app after SECS (default: run until it exits)
  --wine-prefix DIR  WINEPREFIX to use (default: wine's own, usually ~/.wine)
  --no-copy          run the exe in place; may write next to itself
  --keep-copy        keep the temporary app copy for inspection
  --force            overwrite an existing log file
  -h, --help         this help

SAFETY
  * never runs as root, never calls sudo, never uses usbmon
  * copies the app to a temp dir by default so the vendor tree stays untouched
  * refuses to start if another wine process already holds a hidraw node
  * the self-test never touches wine or /dev/hidraw

EXIT
  0 ok · 2 usage · 3 parse/log problem · 4 no frames captured · 5 preflight
EOF
}

# --------------------------------------------------------------------------
# parser embutido — um só código para parse, resolução de filtro e resumo.
# chamado como: py_parser <mode> [args]

py_parser() {
  python3 - "$@" <<'PY'
import glob
import os
import re
import sys
import datetime

MEANING = {
    0x01: "COMMUNICATION_START",
    0x02: "COMMUNICATION_END",
    0x07: "SET_LEDPARAM (cksum byte 8)",
    0x87: "GET_LEDPARAM",
    0x08: "SET_SLEDPARAM",
    0x88: "GET_SLEDPARAM",
    0x09: "SET_KBOPTION (gen2 bitfield write)",
    0x0A: "SET_KEY / keymap write",
    0x8A: "GET_KEYMATRIX / keymap read",
    0x8F: "GET_DEVICE_INFO / identify",
    0xF6: "receiver SELECT (dongle)",
    0xF7: "receiver STATUS (dongle)",
    0xFC: "receiver RELEASE (dongle)",
    0xAA: "vendor 0xAA pager prefix",
    0x55: "Bluetooth output-report prefix",
    0x0F: "SET_FACTORY_RESET",
}


def die(msg, code=2):
    print("capture-vendor: " + msg, file=sys.stderr)
    sys.exit(code)


def hidraw_map():
    """hidraw node -> 'vid:pid', from sysfs, overridable for tests."""
    out = {}
    for uevent in glob.glob("/sys/class/hidraw/hidraw*/device/uevent"):
        node = os.path.basename(os.path.dirname(os.path.dirname(uevent)))
        try:
            with open(uevent, errors="ignore") as fh:
                for line in fh:
                    if line.startswith("HID_ID="):
                        parts = line.strip().split("=", 1)[1].split(":")
                        if len(parts) == 3:
                            out[node] = "%04x:%04x" % (int(parts[1], 16),
                                                       int(parts[2], 16))
        except OSError:
            continue
    for item in os.environ.get("CAPTURE_HIDRAW_MAP", "").split(","):
        if "=" in item:
            node, vidpid = item.split("=", 1)
            out[node.strip()] = vidpid.strip().lower()
    return out


def resolve_filter(spec):
    s = spec.strip().lower().replace("0x", "")
    if ":" in s:
        vid, pid = s.split(":", 1)
        try:
            want = "%04x:%04x" % (int(vid, 16), int(pid, 16))
        except ValueError:
            die("bad --filter %r: expected VID:PID in hex" % spec)
        nodes = {n for n, v in hidraw_map().items() if v == want}
        if not nodes:
            known = ", ".join("%s=%s" % kv for kv in sorted(hidraw_map().items()))
            die("no hidraw node for %s (known: %s)" % (want, known or "none"), 3)
        return nodes
    if s.startswith("hidraw"):
        return {s}
    if s.isdigit():
        return {"hidraw" + s}
    die("bad --filter %r: expected VID:PID or a hidraw node" % spec)


def unescape(s):
    out = bytearray()
    i = 0
    simple = {"n": 10, "r": 13, "t": 9, "0": 0, "\\": 92, '"': 34, "'": 39,
              "a": 7, "b": 8, "f": 12, "v": 11}
    while i < len(s):
        c = s[i]
        if c != "\\":
            out.extend(c.encode("utf-8", "replace"))
            i += 1
            continue
        i += 1
        if i >= len(s):
            break
        e = s[i]
        if e == "x" and i + 2 < len(s) + 1:
            out.append(int(s[i + 1:i + 3], 16))
            i += 3
        elif e in simple:
            out.append(simple[e])
            i += 1
        else:
            out.extend(e.encode("utf-8", "replace"))
            i += 1
    return bytes(out)


def iso(ts):
    dt = datetime.datetime.fromtimestamp(float(ts), datetime.timezone.utc)
    return dt.strftime("%Y-%m-%dT%H:%M:%S.%fZ")


PFX = r"^(?:(?P<pid>\d+)\s+)?(?P<ts>\d+\.\d+)\s+"
REQ = r"(?P<req>HIDIOC[SG]FEATURE\(\d+\)|_IOC\([^)]*\)|0x[0-9a-fA-F]+)"
IOCTL_RE = re.compile(
    PFX + r"ioctl\((?P<fd>\d+)(?:<(?P<path>[^>]*)>)?,\s*" + REQ +
    r",\s*(?P<args>.*?)\)\s*=\s*(?P<ret>-?\d+)(?:\s+(?P<err>[A-Z][A-Z0-9]+))?")
WRITE_RE = re.compile(
    PFX + r'write\((?P<fd>\d+)(?:<(?P<path>[^>]*)>)?,\s*'
    r'"(?P<buf>(?:[^"\\]|\\.)*)",\s*(?P<n>\d+)\)\s*=\s*(?P<ret>-?\d+)'
    r'(?:\s+(?P<err>[A-Z][A-Z0-9]+))?')
STRING_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')


def classify(req):
    if "HIDIOCSFEATURE" in req:
        return "set", int(req[req.index("(") + 1:req.index(")")])
    if "HIDIOCGFEATURE" in req:
        return "get", int(req[req.index("(") + 1:req.index(")")])
    if req.lower().startswith("0x"):
        n = int(req, 16)
        if (n >> 8) & 0xff != 0x48:
            return None, 0
        nr = n & 0xff
        size = (n >> 16) & 0x3fff
        return ("set" if nr == 6 else "get" if nr == 7 else None), size
    m = re.search(r"_IOC\(([^,]*),\s*(?:'H'|0x48),\s*(0x[0-9a-fA-F]+|\d+),\s*(\d+)\)", req)
    if not m:
        return None, 0
    nr = int(m.group(2), 0)
    return ("set" if nr == 6 else "get" if nr == 7 else None), int(m.group(3))


def node_of(path):
    if not path:
        return ""
    return os.path.basename(path.split()[0])


def normalize(buf, kind, req_size):
    note = []
    if len(buf) == 65 and buf[0] == 0:
        buf = buf[1:]          # report id 0, the wire frame is the 64 after it
    if len(buf) not in (64, 65):
        note.append("len=%d" % len(buf))
    return buf, note


def parse_file(path):
    if not os.path.isfile(path):
        die("no such log: %s" % path, 3)
    recs, pointer_only, unparsed = [], 0, 0
    with open(path, errors="replace") as fh:
        for line in fh:
            m = IOCTL_RE.match(line)
            if m:
                kind, size = classify(m.group("req"))
                if kind is None:
                    continue
                strings = STRING_RE.findall(m.group("args"))
                if not strings:
                    pointer_only += 1
                    continue
                if kind == "get":
                    buf = unescape(strings[1]) if len(strings) > 1 else None
                else:
                    buf = unescape(strings[0])
                if buf is None:
                    unparsed += 1
                    continue
                buf, note = normalize(buf, kind, size)
                recs.append({
                    "ts": m.group("ts"),
                    "node": node_of(m.group("path")),
                    "kind": kind,
                    "payload": buf,
                    "ret": int(m.group("ret")),
                    "err": m.group("err") or "",
                    "note": note,
                })
                continue
            m = WRITE_RE.match(line)
            if m:
                path = m.group("path") or ""
                if "hidraw" not in path:
                    continue        # stdout, files, pipes: not our bus
                recs.append({
                    "ts": m.group("ts"),
                    "node": node_of(path),
                    "kind": "write",
                    "payload": unescape(m.group("buf")),
                    "ret": int(m.group("ret")),
                    "err": m.group("err") or "",
                    "note": [],
                })
    return recs, pointer_only, unparsed


def dedupe(recs):
    out = []
    for r in recs:
        if out and out[-1]["payload"] == r["payload"] and out[-1]["kind"] == r["kind"]:
            out[-1]["count"] += 1
            out[-1]["last_ts"] = r["ts"]
        else:
            r = dict(r)
            r["count"] = 1
            out.append(r)
    return out


def render(r):
    tag = "x%d" % r["count"] if r["count"] > 1 else ""
    if r["kind"] == "write":
        tag = (tag + " [write]").strip()
    elif r["kind"] == "get":
        tag = (tag + " [get]").strip()
    if r["ret"] < 0:
        tag = (tag + " ! " + (r["err"] or str(r["ret"]))).strip()
    if r["note"]:
        tag = (tag + " " + " ".join(r["note"])).strip()
    base = "%s  %s" % (iso(r["ts"]), r["payload"].hex())
    return base + ("  # " + tag if tag else "")


def cmd_parse(argv):
    filt = None
    summary = False
    with_reads = False
    pos = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--filter":
            filt = argv[i + 1]; i += 2
        elif a.startswith("--filter="):
            filt = a.split("=", 1)[1]; i += 1
        elif a == "--summary":
            summary = True; i += 1
        elif a == "--with-reads":
            with_reads = True; i += 1
        elif a == "--":
            pos.extend(argv[i + 1:]); break
        elif a.startswith("-"):
            die("unknown parser option %r" % a, 2)
        else:
            pos.append(a); i += 1
    if len(pos) != 1:
        die("parser needs exactly one log path", 2)

    nodes = resolve_filter(filt) if filt else None
    recs, pointer_only, unparsed = parse_file(pos[0])

    missing_path = 0
    kept = []
    for r in recs:
        if r["kind"] == "get" and not with_reads:
            continue
        if nodes is not None:
            if not r["node"]:
                missing_path += 1
                continue
            if r["node"] not in nodes:
                continue
        kept.append(r)

    if nodes is not None and missing_path:
        die("%d matching ioctl lines have no fd path; the log was not captured "
            "with strace -y" % missing_path, 3)

    rows = dedupe(kept)
    raw = len(kept)

    if summary:
        if not rows:
            print("no frames")
            return 4
        by_op = {}
        for r in rows:
            op = r["payload"][0] if r["payload"] else 0
            slot = by_op.setdefault(op, {"n": 0, "distinct": set()})
            slot["n"] += r["count"]
            slot["distinct"].add(r["payload"])
        print("%-6s %6s %9s  %s" % ("opcode", "frames", "distinct", "command"))
        for op in sorted(by_op):
            slot = by_op[op]
            print("0x%02x   %6d %9d  %s" % (op, slot["n"], len(slot["distinct"]),
                                           MEANING.get(op, "?")))
        print("total: %d frames (%d raw), %d opcodes"
              % (sum(s["n"] for s in by_op.values()), raw, len(by_op)))
    else:
        for r in rows:
            print(render(r))
        if not rows:
            print("no frames", file=sys.stderr)

    if pointer_only:
        print("capture-vendor: %d ioctl lines had no decoded buffer — rerun "
              "strace with -v (and -s 4096)" % pointer_only, file=sys.stderr)
    if unparsed:
        print("capture-vendor: %d read ioctls had no reply buffer" % unparsed,
              file=sys.stderr)

    return 0 if rows else 4


def main():
    if len(sys.argv) < 2:
        die("parser: missing mode", 2)
    mode, argv = sys.argv[1], sys.argv[2:]
    if mode == "parse":
        sys.exit(cmd_parse(argv))
    if mode == "resolve":
        print("\n".join(sorted(resolve_filter(argv[0]))))
        return
    die("unknown parser mode %r" % mode, 2)


main()
PY
}

# --------------------------------------------------------------------------
# self-test: parser x fixture sintética, sem wine e sem hidraw

selftest() {
  local fx="$FIXTURES/synthetic-strace.log"
  local exp="$FIXTURES/expected"
  local tmp rc=0 pass=0 fail=0

  [ -f "$fx" ] || die "missing fixture: $fx (set CAPTURE_FIXTURES?)"
  [ -d "$exp" ] || die "missing expected dir: $exp"

  tmp=$(mktemp -d "${TMPDIR:-/tmp}/capture-vendor-selftest.XXXXXX")
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" EXIT

  # fixture has two nodes; map them without touching real hardware/sysfs
  export CAPTURE_HIDRAW_MAP="hidraw7=3151:5030,hidraw9=3151:5038"

  check() {
    local name=$1 want=$2 got=$3
    if diff -u "$want" "$got" >"$tmp/diff" 2>&1; then
      printf '[PASS] %s\n' "$name"
      pass=$((pass + 1))
    else
      printf '[FAIL] %s\n' "$name"
      sed 's/^/       /' "$tmp/diff" | head -20
      fail=$((fail + 1))
    fi
  }

  rc=0; py_parser parse "$fx" >"$tmp/frames.txt" 2>"$tmp/err" || rc=$?
  [ "$rc" -eq 0 ] || { printf '[FAIL] parser exited %d\n' "$rc"; sed 's/^/       /' "$tmp/err"; fail=$((fail + 1)); }
  check "parse: frames, timestamps, dedupe" "$exp/frames.txt" "$tmp/frames.txt"

  rc=0; py_parser parse "$fx" --filter 3151:5030 >"$tmp/frames-filtered.txt" 2>"$tmp/err" || rc=$?
  [ "$rc" -eq 0 ] || { printf '[FAIL] filtered parse exited %d\n' "$rc"; sed 's/^/       /' "$tmp/err"; fail=$((fail + 1)); }
  check "parse: --filter 3151:5030 drops the dongle" "$exp/frames-3151-5030.txt" "$tmp/frames-filtered.txt"

  rc=0; py_parser parse "$fx" --summary >"$tmp/summary.txt" 2>"$tmp/err" || rc=$?
  [ "$rc" -eq 0 ] || { printf '[FAIL] summary exited %d\n' "$rc"; sed 's/^/       /' "$tmp/err"; fail=$((fail + 1)); }
  check "parse: --summary groups by opcode" "$exp/summary.txt" "$tmp/summary.txt"

  rc=0; py_parser parse "$fx" --with-reads >"$tmp/frames-reads.txt" 2>"$tmp/err" || rc=$?
  [ "$rc" -eq 0 ] || { printf '[FAIL] --with-reads exited %d\n' "$rc"; sed 's/^/       /' "$tmp/err"; fail=$((fail + 1)); }
  check "parse: --with-reads adds GET replies" "$exp/frames-with-reads.txt" "$tmp/frames-reads.txt"

  # an unknown VID:PID must fail loudly, not silently produce an empty capture
  if py_parser parse "$fx" --filter dead:beef >"$tmp/unknown.out" 2>"$tmp/unknown.err"; then
    printf '[FAIL] --filter dead:beef should have failed\n'
    fail=$((fail + 1))
  else
    if grep -q "no hidraw node for dead:beef" "$tmp/unknown.err"; then
      printf '[PASS] --filter with unknown VID:PID fails loudly\n'
      pass=$((pass + 1))
    else
      printf '[FAIL] unknown filter failed with the wrong message\n'
      sed 's/^/       /' "$tmp/unknown.err"
      fail=$((fail + 1))
    fi
  fi

  printf 'self-test: %d/%d passed (synthetic fixture, no wine, no /dev/hidraw)\n' \
    "$pass" "$((pass + fail))"
  [ "$fail" -eq 0 ]
}

# --------------------------------------------------------------------------
# preflight e exclusividade

is_wine_process() {
  local pid=$1 cmd
  cmd=$(tr '\0' ' ' <"/proc/$pid/cmdline" 2>/dev/null) || true
  case "$cmd" in *wine*|*Wine*|*.exe*) return 0 ;; esac
  cmd=$(cat "/proc/$pid/comm" 2>/dev/null) || true
  case "$cmd" in *wine*|*wineserver*) return 0 ;; esac
  return 1
}

is_descendant() {
  local pid=$1 parent
  while [ -n "$pid" ] && [ "$pid" != "0" ] && [ "$pid" != "1" ]; do
    [ "$pid" = "$$" ] && return 0
    parent=$(awk '{print $4}' "/proc/$pid/stat" 2>/dev/null) || return 1
    [ -n "$parent" ] || return 1
    pid=$parent
  done
  return 1
}

check_exclusive() {
  local nodes=("$@") node fd link pid cmd holders=0
  for node in "${nodes[@]}"; do
    [ -e "$node" ] || continue
    for fd in /proc/[0-9]*/fd/*; do
      link=$(readlink "$fd" 2>/dev/null) || continue
      [ "$link" = "$node" ] || continue
      pid=${fd#/proc/}; pid=${pid%%/*}
      [ "$pid" = "$$" ] && continue
      if is_descendant "$pid"; then continue; fi
      if is_wine_process "$pid"; then
        cmd=$(tr '\0' ' ' <"/proc/$pid/cmdline" 2>/dev/null | cut -c1-140) || cmd="?"
        log "refusing: wine pid $pid already holds $node ($cmd)"
        holders=$((holders + 1))
      else
        log "warning: pid $pid holds $node and is not wine; close it if the capture is empty"
      fi
    done
  done
  [ "$holders" -eq 0 ] || die "another wine process is already talking to ${nodes[*]}" 5
}

preflight() {
  command -v python3 >/dev/null || die "python3 not found" 5
  command -v strace  >/dev/null || die "strace not found (install it: pacman -S strace / apt install strace)" 5
  command -v wine    >/dev/null || die "wine not found" 5
  if [ -r /proc/sys/kernel/yama/ptrace_scope ] &&
     [ "$(cat /proc/sys/kernel/yama/ptrace_scope)" = "3" ]; then
    die "yama ptrace_scope=3 blocks tracing even your own children" 5
  fi
}

# --------------------------------------------------------------------------
# main

main() {
  local mode=capture
  local filter="" summary=0 with_reads=0 timeout_s=0 with_writes=1
  local wine_prefix="" copy_app=1 keep_copy=0 force=0
  local -a pos=()

  while [ $# -gt 0 ]; do
    case "$1" in
      --parse-only) mode=parse ;;
      --self-test)  mode=selftest ;;
      --filter)     [ $# -ge 2 ] || die "--filter needs a value" 2; filter=$2; shift ;;
      --filter=*)   filter=${1#*=} ;;
      --summary)    summary=1 ;;
      --with-reads) with_reads=1 ;;
      --no-writes)  with_writes=0 ;;
      --timeout)    [ $# -ge 2 ] || die "--timeout needs a value" 2; timeout_s=$2; shift ;;
      --timeout=*)  timeout_s=${1#*=} ;;
      --wine-prefix) [ $# -ge 2 ] || die "--wine-prefix needs a path" 2; wine_prefix=$2; shift ;;
      --wine-prefix=*) wine_prefix=${1#*=} ;;
      --no-copy)    copy_app=0 ;;
      --keep-copy)  keep_copy=1 ;;
      --force)      force=1 ;;
      -h|--help)    usage; exit 0 ;;
      --)           shift; pos+=("$@"); break ;;
      -*)           die "unknown option $1 (see --help)" 2 ;;
      *)            pos+=("$1") ;;
    esac
    shift
  done

  case "$timeout_s" in
    ''|*[!0-9]*) die "--timeout must be a whole number of seconds" 2 ;;
  esac

  case "$mode" in
    selftest)
      selftest
      exit $?
      ;;
    parse)
      [ "${#pos[@]}" -eq 1 ] || { usage >&2; die "--parse-only takes exactly one log path" 2; }
      local pargs=(parse "${pos[0]}")
      if [ -n "$filter" ]; then pargs+=(--filter "$filter"); fi
      if [ "$summary" = 1 ]; then pargs+=(--summary); fi
      if [ "$with_reads" = 1 ]; then pargs+=(--with-reads); fi
      local prc=0
      py_parser "${pargs[@]}" || prc=$?
      exit "$prc"
      ;;
    capture)
      [ "${#pos[@]}" -eq 2 ] || { usage >&2; die "expected: <app.exe> <log>" 2; }
      ;;
  esac

  local exe=${pos[0]} logfile=${pos[1]}
  [ -f "$exe" ] || die "no such exe: $exe" 2
  [ -d "$(dirname -- "$logfile")" ] || die "log directory does not exist: $(dirname -- "$logfile")" 2
  if [ -e "$logfile" ] && [ "$force" = 0 ]; then
    die "log already exists: $logfile (pass --force to overwrite)" 2
  fi

  preflight

  local -a watch_nodes=()
  if [ -n "$filter" ]; then
    local resolved
    resolved=$(py_parser resolve "$filter")
    while IFS= read -r n; do
      [ -n "$n" ] && watch_nodes+=("/dev/$n")
    done <<<"$resolved"
  else
    for n in /dev/hidraw*; do [ -e "$n" ] && watch_nodes+=("$n"); done
  fi
  if [ "${#watch_nodes[@]}" -eq 0 ]; then
    log "no hidraw node present; capture will only prove the app ran"
  fi

  check_exclusive "${watch_nodes[@]}"

  # --- app copy: the vendor tree must not change -------------------------
  local src_dir run_dir exe_to_run copy_root="" size_mb
  src_dir=$(cd -- "$(dirname -- "$exe")" && pwd)
  exe_to_run=$exe
  if [ "$copy_app" = 1 ]; then
    case "$src_dir" in
      /|"$HOME") die "refusing to copy $src_dir wholesale; use --no-copy" 2 ;;
    esac
    size_mb=$(du -sm "$src_dir" 2>/dev/null | awk '{print $1}') || size_mb="?"
    log "copying $src_dir (~${size_mb} MB) to a temp dir (vendor tree stays read-only)"
    copy_root=$(mktemp -d "${TMPDIR:-/tmp}/capture-vendor-app.XXXXXX")
    cp -a --reflink=auto "$src_dir/." "$copy_root/"
    run_dir=$copy_root
    exe_to_run="$run_dir/$(basename -- "$exe")"
    if [ "$keep_copy" = 0 ]; then
      # shellcheck disable=SC2064
      trap "rm -rf '$copy_root'" EXIT
    else
      log "app copy kept at $copy_root"
    fi
  else
    run_dir=$src_dir
    [ -w "$src_dir" ] || log "warning: $src_dir is not writable; the app may fail to save its state"
  fi

  if [ -n "$wine_prefix" ]; then
    export WINEPREFIX=$wine_prefix
    mkdir -p "$wine_prefix"
  fi
  export WINEDEBUG=${WINEDEBUG:--all}

  # --- trace -------------------------------------------------------------
  # -v is mandatory: without it strace prints the ioctl buffer as a pointer.
  local trace_expr="ioctl,write"
  if [ "$with_writes" = 0 ]; then trace_expr="ioctl"; fi
  local -a trace_cmd=(strace -f -ttt -y -v -e "trace=$trace_expr" -x -s 4096 -o "$logfile" wine "$exe_to_run")
  log "tracing: ${trace_cmd[*]}"

  local rc=0 pid watcher=""
  if [ "$timeout_s" -gt 0 ] 2>/dev/null; then
    # job control gives the background job its own process group, so the
    # timeout can take strace *and* every wine child down together.
    set -m
    ( cd "$run_dir" && exec "${trace_cmd[@]}" ) &
    pid=$!
    set +m
    ( sleep "$timeout_s"
      kill -TERM -"$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
      sleep 3
      kill -KILL -"$pid" 2>/dev/null || true ) &
    watcher=$!
    wait "$pid" || rc=$?
    kill "$watcher" 2>/dev/null || true
  else
    ( cd "$run_dir" && exec "${trace_cmd[@]}" ) || rc=$?
  fi
  [ "$rc" -eq 0 ] || log "app/strace exited $rc (frames are still parsed)"

  [ -s "$logfile" ] || die "strace wrote nothing to $logfile" 3

  local -a pargs=(parse "$logfile")
  if [ -n "$filter" ]; then pargs+=(--filter "$filter"); fi
  if [ "$summary" = 1 ]; then pargs+=(--summary); fi
  if [ "$with_reads" = 1 ]; then pargs+=(--with-reads); fi
  local prc=0
  py_parser "${pargs[@]}" || prc=$?
  if [ "$prc" -eq 4 ]; then
    log "no HIDIOCSFEATURE frames in $logfile — did the app open the board? see re/analysis/capture/README.md"
  fi
  exit "$prc"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
