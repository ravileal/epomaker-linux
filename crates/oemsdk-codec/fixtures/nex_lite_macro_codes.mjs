// Captura o código de fio de cada ação de macro (2000..=2175), um por vez.
// Cada evento isolado é curto, então o blob é `rptTimes + len + (code, delay)`.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const sdkPath = process.argv[2];
const runtime = path.join(path.dirname(path.resolve(sdkPath)), 'rolldown-runtime-BM3B8y3U.js');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yxt-codes-'));
fs.copyFileSync(sdkPath, path.join(tmp, 'sdk.mjs'));
fs.copyFileSync(runtime, path.join(tmp, 'rolldown-runtime-BM3B8y3U.js'));
const { default: S } = await import(pathToFileURL(path.join(tmp, 'sdk.mjs')).href);

const reply = (r, p) => { const o = new Uint8Array(64); o[3] = r[2] | 0x80; o[5] = r[4]; o[8] = 1; o.set(p, 9); return o; };
const dev = {
  opened: true, collections: [{ featureReports: [{ reportId: 6, items: [{ reportCount: 64 }] }] }], sent: [],
  async open() {}, async close() {},
  async sendFeatureReport(i, d) { this.sent.push(Array.from(d)); return d.length; },
  async receiveFeatureReport() { const l = this.sent.at(-1); return new DataView(reply(l, l[2] === 0x81 ? [1, 0x37, 6] : []).buffer); },
  addEventListener() {}, removeEventListener() {},
};
const sdk = new S(); sdk.device.device = dev; await sdk.device.connect(dev);

async function blobFor(value) {
  dev.sent.length = 0;
  await sdk.key.setKeyFunc(0, 0, {
    keyFunc: 151, macroID: 0,
    macro: {
      rptType: 0, rptTimes: 1, num: 1,
      macroKey: [{ macSta: 0, macVal: value, dpiVal: 0, xOffset: 0, yOffset: 0, macDly: 5 }],
    },
    assinMacroOpen: false, randomOpen: false, randomDelay: 5,
  });
  const out = [];
  for (const f of dev.sent.slice(1)) out.push(...f.slice(8, 8 + f[7]));
  return out;
}

const codes = [];
for (let value = 2000; value <= 2175; value += 1) {
  const blob = await blobFor(value);
  // header de 4, depois code (1) + delay curto (1) — exceto 2174/2175.
  if (blob[4] === undefined) { console.log(`// SEM CÓDIGO ${value}: len=${blob.length}`); codes.push(null); } else { codes.push(blob[4]); }
}
const table = Object.fromEntries(codes.map((code, index) => [2000 + index, code]));
fs.writeFileSync(
  path.join(path.dirname(path.resolve(process.argv[1])), 'nex_lite_macro_codes.json'),
  `${JSON.stringify(table, null, 2)}\n`,
);
console.log(`len=${codes.length}`);
console.log(codes.map((c) => `0x${c.toString(16).padStart(2, '0')}`).join(', '));
fs.rmSync(tmp, { recursive: true, force: true });
