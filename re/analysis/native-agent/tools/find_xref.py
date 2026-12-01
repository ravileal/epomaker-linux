#!/usr/bin/env python3
"""Find string locations + code xrefs in the four iot_manager binaries."""
import sys
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pe import PE  # noqa: E402

BASE = '/home/ravi/projects/epomaker-linux/re/vendor/app_v4/resources/app/iot_manager'
BINS = ['iot_manager_rs.exe', 'common_hid_rs.exe',
        'keyboard_monitor_service.exe', 'rhythm_service.exe']

needles = sys.argv[1:]

for b in BINS:
    p = PE(os.path.join(BASE, b))
    for n in needles:
        rva, hits = p.callers_of_string(n.encode())
        if rva is None:
            continue
        print(f'{b} | {n!r} | rva=0x{rva:x} | off=0x{p.rva2off(rva):x} | xrefs={len(hits)}')
        for a, op, modrm, tgt in hits[:12]:
            print(f'    code rva=0x{a:x} op={op:02x} tgt=0x{tgt:x}')
