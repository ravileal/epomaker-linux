#!/usr/bin/env python3
"""Minimal PE parser + RIP-relative xref scanner (no external deps)."""
import struct
import sys

class PE:
    def __init__(self, path):
        self.path = path
        with open(path, 'rb') as f:
            self.data = f.read()
        d = self.data
        pe = struct.unpack_from('<I', d, 0x3c)[0]
        assert d[pe:pe+4] == b'PE\0\0', 'not PE'
        nsec = struct.unpack_from('<H', d, pe + 6)[0]
        optsz = struct.unpack_from('<H', d, pe + 20)[0]
        opt = pe + 24
        magic = struct.unpack_from('<H', d, opt)[0]
        self.image_base = struct.unpack_from('<Q', d, opt + 24)[0] if magic == 0x20b else struct.unpack_from('<I', d, opt + 28)[0]
        self.entry = struct.unpack_from('<I', d, opt + 16)[0]
        sec = opt + optsz
        self.sections = []
        for i in range(nsec):
            o = sec + i * 40
            name = d[o:o+8].rstrip(b'\0').decode('latin1')
            vsize, va, rawsize, raw = struct.unpack_from('<IIII', d, o + 8)
            chars = struct.unpack_from('<I', d, o + 36)[0]
            self.sections.append(dict(name=name, vsize=vsize, rva=va, rawsize=rawsize,
                                      raw=raw, chars=chars))
        self.dirs = []
        ndirs = struct.unpack_from('<I', d, opt + 108)[0]
        for i in range(ndirs):
            self.dirs.append(struct.unpack_from('<II', d, opt + 112 + i * 8))

    def sec_of_rva(self, rva):
        for s in self.sections:
            if s['rva'] <= rva < s['rva'] + max(s['vsize'], s['rawsize']):
                return s
        return None

    def off2rva(self, off):
        for s in self.sections:
            if s['raw'] <= off < s['raw'] + s['rawsize']:
                return off - s['raw'] + s['rva']
        return None

    def rva2off(self, rva):
        s = self.sec_of_rva(rva)
        if not s:
            return None
        delta = rva - s['rva']
        if delta >= s['rawsize']:
            return None
        return s['raw'] + delta

    def read_at_rva(self, rva, n):
        o = self.rva2off(rva)
        if o is None:
            return b''
        return self.data[o:o+n]

    def text(self):
        s = next(s for s in self.sections if s['name'] == '.text')
        return s['rva'], s['raw'], s['rawsize']

    def string_at(self, rva, maxlen=300):
        b = self.read_at_rva(rva, maxlen)
        out = bytearray()
        for c in b:
            if c == 0 or c < 9 or (13 < c < 32) or c > 126:
                break
            out.append(c)
        return out.decode('latin1')

    def xrefs(self, target_rva, window=0):
        """Find RIP-relative references (lea/mov/etc, disp32) to target_rva in .text."""
        rva, raw, size = self.text()
        d = self.data[raw:raw + size]
        hits = []
        for i in range(len(d) - 7):
            # REX.W 8D /r  (lea) or REX.W 8B /r (mov) with modrm mod=00 rm=101
            b0 = d[i]
            if b0 not in (0x48, 0x4c, 0x49, 0x4d):
                continue
            op = d[i+1]
            modrm = d[i+2]
            if (modrm & 0xc7) != 0x05:
                continue
            disp = struct.unpack_from('<i', d, i+3)[0]
            insn_end_rva = rva + i + 7
            tgt = insn_end_rva + disp
            if abs(tgt - target_rva) <= window:
                hits.append((rva + i, op, modrm, tgt))
        return hits

    def callers_of_string(self, s_bytes):
        """Locate a NUL-terminated string in .rdata, return (rva, xrefs)."""
        idx = self.data.find(s_bytes + b'\0')
        if idx < 0:
            return None, []
        rva = self.off2rva(idx)
        if rva is None:
            return None, []
        return rva, self.xrefs(rva)

if __name__ == '__main__':
    p = PE(sys.argv[1])
    print(p.image_base, p.entry)
    for s in p.sections:
        print(s['name'], hex(s['rva']), hex(s['raw']), s['rawsize'])
    print('dirs', [(i, hex(a), b) for i, (a, b) in enumerate(p.dirs) if a])
