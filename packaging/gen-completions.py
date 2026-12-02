#!/usr/bin/env python3
"""Generate bash/zsh completions for `epomaker` from the binary's own --help.

The subcommand list is not written by hand: it is parsed from the USAGE block
that `epomaker --help` prints. A small set of commands exists in the CLI
dispatcher but is missing from that text (variants, snapshot, keymap-read,
slot-write); each one is probed here and only emitted if the binary recognises
it (i.e. does not answer "unknown command"), so nothing is invented.

Usage:
    python3 packaging/gen-completions.py [path-to-epomaker]

Without an argument it uses target/release/epomaker next to the repository.
Output is written to packaging/completions/epomaker.bash and
packaging/completions/_epomaker.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
OUT = HERE / "completions"

# Commands the dispatcher accepts but the USAGE text omits. Every entry is
# verified against the binary before it is added (see probe_extra).
EXTRA_CANDIDATES = ["variants", "snapshot", "keymap-read", "slot-write"]
EXTRA_DESC = {
    "variants": "list protocol variants, their collisions and resolve one name",
    "snapshot": "read every named GET for a board into one report",
    "keymap-read": "read the keymap pages in one HID session",
    "slot-write": "write one keymap slot and read it back",
}

GLOBAL_FLAGS = ["--help", "-h"]
FAMILIES = ["yc500", "gen2", "via", "ruilianwei"]
# Nested words for the one subcommand that takes them. The dispatcher in
# crates/epomaker-cli/src/main.rs (`variants` -> variants_cmd) is the source.
NESTED = {"variants": ["collisions", "resolve"]}


def binary() -> Path:
    if len(sys.argv) > 1:
        return Path(sys.argv[1]).resolve()
    return ROOT / "target" / "release" / "epomaker"


def help_text(bin_path: Path) -> str:
    proc = subprocess.run([str(bin_path), "--help"], capture_output=True, text=True)
    if proc.returncode != 0:
        sys.exit(f"gen-completions: `{bin_path} --help` failed: {proc.stderr.strip()}")
    return proc.stdout


def parse_help(text: str) -> "list[tuple[str, str, list[str]]]":
    """Return [(name, description, flags)] parsed from the USAGE block."""
    lines = text.splitlines()
    entries: list[tuple[str, str, list[str]]] = []
    entry_re = re.compile(r"^ {4}epomaker ([a-z][a-z0-9-]*)\b(.*)$")
    i = 0
    while i < len(lines):
        m = entry_re.match(lines[i])
        if not m:
            i += 1
            continue
        name = m.group(1)
        flags: "list[str]" = []
        options_text = [m.group(0)]
        desc_parts: "list[str]" = []
        j = i + 1
        while j < len(lines):
            line = lines[j]
            if not line.strip():
                break
            indent = len(line) - len(line.lstrip())
            if indent <= 4 or entry_re.match(line):
                break
            if 18 <= indent <= 33:
                options_text.append(line)
            elif indent >= 34:
                desc_parts.append(line.strip())
            else:
                break
            j += 1
        for chunk in options_text:
            flags.extend(re.findall(r"--[a-z][a-z0-9-]*", chunk))
        desc = " ".join(desc_parts).strip()
        desc = desc.split(". ")[0].rstrip(".")
        for idx, (seen, seen_desc, seen_flags) in enumerate(entries):
            if seen == name:
                entries[idx] = (seen, seen_desc, sorted(set(seen_flags) | set(flags)))
                break
        else:
            entries.append((name, desc, sorted(set(flags))))
        i = j
    return entries


def probe_extra(bin_path: Path, candidates: "list[str]") -> "list[tuple[str, str, list[str]]]":
    extra: "list[tuple[str, str, list[str]]]" = []
    for name in candidates:
        proc = subprocess.run([str(bin_path), name, "--help"], capture_output=True, text=True)
        blob = proc.stdout + proc.stderr
        if "unknown command" in blob or "unknown subcommand" in blob.replace("--help", ""):
            # variants answers `unknown subcommand: --help` but is still real;
            # the marker only rejects a command the dispatcher does not know at
            # all, which prints `unknown command: <name>`.
            if f"unknown command: {name}" in blob:
                continue
        flags = sorted(set(re.findall(r"--[a-z][a-z0-9-]*", blob)))
        desc = EXTRA_DESC.get(name, name)
        extra.append((name, desc, flags))
    return extra


def bash(entries: "list[tuple[str, str, list[str]]]") -> str:
    names = " ".join(name for name, _, _ in entries)
    cases = []
    for name, _, flags in entries:
        words = " ".join(f for f in flags if f not in ("-h",))
        words = " ".join(dict.fromkeys(words.split()))
        nested = NESTED.get(name)
        if nested:
            cases.append(
                f'        {name})\n'
                f'            if (( COMP_CWORD == 2 )); then\n'
                f'                COMPREPLY=( $(compgen -W "{" ".join(nested)}" -- "$cur") )\n'
                f'            else\n'
                f'                COMPREPLY=( $(compgen -W "{words}" -- "$cur") )\n'
                f'            fi\n'
                f'            return 0 ;;'
            )
        else:
            cases.append(f'        {name}) COMPREPLY=( $(compgen -W "{words}" -- "$cur") ); return 0 ;;')
    case_block = "\n".join(cases)
    return f"""# bash completion for epomaker — generated by packaging/gen-completions.py
# from `epomaker --help`; do not edit by hand, regenerate instead.
_epomaker() {{
    local cur prev cmd
    COMPREPLY=()
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"

    if (( COMP_CWORD == 1 )); then
        COMPREPLY=( $(compgen -W "{names}" -- "$cur") )
        return 0
    fi

    cmd="${{COMP_WORDS[1]}}"

    case "$prev" in
        --out|--backup|--log|--socket|--mount|-o)
            if declare -F _filedir >/dev/null 2>&1; then
                _filedir
            else
                COMPREPLY=( $(compgen -f -- "$cur") )
            fi
            return 0
            ;;
        --family)
            COMPREPLY=( $(compgen -W "{' '.join(FAMILIES)}" -- "$cur") )
            return 0
            ;;
    esac

    case "$cmd" in
{case_block}
        *)
            COMPREPLY=( $(compgen -W "{names}" -- "$cur") )
            return 0
            ;;
    esac
}}
complete -F _epomaker epomaker
"""


def zsh(entries: "list[tuple[str, str, list[str]]]") -> str:
    cmd_rows = []
    for name, desc, _ in entries:
        desc = re.sub(r"[^A-Za-z0-9 ,.()/+_-]", " ", desc)
        desc = " ".join(desc.split()[:9]).strip()
        if len(desc) > 58:
            desc = desc[:58].rsplit(" ", 1)[0]
        cmd_rows.append(f"        '{name}:{desc}'")
    cases = []
    for name, _, flags in entries:
        specs = []
        for flag in flags:
            if flag in ("-h",):
                continue
            if flag == "--family":
                specs.append("            '--family[protocol family]:family:(yc500 gen2 via ruilianwei)' \\")
            elif flag in ("--out", "--backup", "--log", "--socket", "--mount"):
                specs.append(f"            '{flag}[path]:file:_files' \\")
            else:
                specs.append(f"            '{flag}' \\")
        if name in NESTED:
            specs.append(f"            '1: :({NESTED[name]})' \\")
        if not specs:
            specs = ["            '*: :' \\"]
        cases.append(f"        {name})\n            _arguments -s \\\n" + "\n".join(specs) + "\n            ;;")
    return f"""#compdef epomaker
# zsh completion for epomaker — generated by packaging/gen-completions.py
# from `epomaker --help`; do not edit by hand, regenerate instead.
_epomaker() {{
    local -a commands
    commands=(
{chr(10).join(cmd_rows)}
    )

    if (( CURRENT == 2 )); then
        _describe -t commands 'epomaker command' commands
        return
    fi

    case "$words[2]" in
{chr(10).join(cases)}
    esac
}}
_epomaker "$@"
"""


def main() -> None:
    bin_path = binary()
    if not bin_path.is_file():
        sys.exit(f"gen-completions: binary not found: {bin_path} (build with --release first)")
    entries = parse_help(help_text(bin_path))
    if not entries:
        sys.exit("gen-completions: no subcommands parsed from --help")
    known = {name for name, _, _ in entries}
    entries += [e for e in probe_extra(bin_path, EXTRA_CANDIDATES) if e[0] not in known]

    # Global flags are valid after any subcommand; merge them in once.
    merged = []
    for name, desc, flags in entries:
        merged.append((name, desc, sorted(set(flags) | set(GLOBAL_FLAGS))))

    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "epomaker.bash").write_text(bash(merged), encoding="utf-8")
    (OUT / "_epomaker").write_text(zsh(merged), encoding="utf-8")
    print(f"gen-completions: {len(merged)} subcommands -> {OUT}/epomaker.bash, {OUT}/_epomaker")
    for name, _, flags in merged:
        print(f"  {name:<12} {' '.join(flags)}")


if __name__ == "__main__":
    main()
