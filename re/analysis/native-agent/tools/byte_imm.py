#!/usr/bin/env python3
"""Scan objdump listings for BYTE-immediate instructions (movb/cmpb/orb/andb/xorb/testb
and mov $imm8,%r8b / %al..) whose immediate is in a chosen set."""
import re
import sys

FILES = {
    'iot': 'raw/iot_manager.dis.txt',
    'hid': 'raw/common_hid_rs.dis.txt',
    'kbd': 'raw/keyboard_monitor_service.dis.txt',
    'rhy': 'raw/rhythm_service.dis.txt',
}

BYTE_RE = re.compile(
    r'^\s*(?:movb|cmpb|orb|andb|xorb|testb|addb|subb)\s+\$0x([0-9a-f]+),'
    r'|^\s*mov\s+\$0x([0-9a-f]+),%(?:al|bl|cl|dl|sil|dil|bpl|spl|r8b|r9b|r10b|r11b|r12b|r13b|r14b|r15b)\b'
)

def text_of(ln):
    return ln.split('\t', 1)[1] if '\t' in ln else ''

def scan(path, values, ctx):
    lines = open(path, encoding='utf-8', errors='replace').read().splitlines()
    out = []
    for i, ln in enumerate(lines):
        ins = text_of(ln)
        m = BYTE_RE.match(ins)
        if not m:
            continue
        v = m.group(1) or m.group(2)
        if int(v, 16) not in values:
            continue
        lo = max(0, i - ctx)
        hi = min(len(lines), i + ctx + 1)
        out.append((i + 1, lines[lo:hi]))
    return out

if __name__ == '__main__':
    vals = {int(x, 16) for x in sys.argv[1].split(',')}
    files = sys.argv[2].split(',') if len(sys.argv) > 2 else list(FILES)
    ctx = int(sys.argv[3]) if len(sys.argv) > 3 else 3
    for f in files:
        h = scan(FILES[f], vals, ctx)
        print(f'##### {f}: {len(h)} hits')
        for lineno, block in h:
            print(f'--- line {lineno}')
            for b in block:
                print('   ', b)
