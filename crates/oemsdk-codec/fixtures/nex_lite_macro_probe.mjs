// Sonda diferencial do bloco de macro: varia um campo por vez e imprime o blob.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const sdkPath = process.argv[2];
const runtime = path.join(path.dirname(path.resolve(sdkPath)), 'rolldown-runtime-BM3B8y3U.js');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yxt-probe2-'));
fs.copyFileSync(sdkPath, path.join(tmp, 'sdk.mjs'));
fs.copyFileSync(runtime, path.join(tmp, 'rolldown-runtime-BM3B8y3U.js'));
const { default: YxtMouseSDK } = await import(pathToFileURL(path.join(tmp, 'sdk.mjs')).href);

const hex = (b) => Array.from(b).map((x) => x.toString(16).padStart(2, '0')).join(' ');
function reply(req, payload) {
  const out = new Uint8Array(64);
  out[3] = req[2] | 0x80; out[5] = req[4]; out[8] = 1; out.set(payload, 9);
  return out;
}
const device = {
  opened: true,
  collections: [{ featureReports: [{ reportId: 6, items: [{ reportCount: 64 }] }] }],
  sent: [],
  async open() {}, async close() {},
  async sendFeatureReport(id, data) { this.sent.push(Array.from(data)); return data.length; },
  async receiveFeatureReport() {
    const last = this.sent.at(-1);
    return new DataView(reply(last, last[2] === 0x81 ? [1, 0x37, 6] : []).buffer);
  },
  addEventListener() {}, removeEventListener() {},
};
const sdk = new YxtMouseSDK();
sdk.device.device = device;
await sdk.device.connect(device);

const K = (macSta, macVal, macDly, xOffset = 0, yOffset = 0, dpiVal = 0) =>
  ({ macSta, macVal, dpiVal, xOffset, yOffset, macDly });

async function blob(macro, keyID = 0, macroID = 0) {
  device.sent.length = 0;
  await sdk.key.setKeyFunc(keyID, 0, {
    keyFunc: 151, macroID, macro, assinMacroOpen: false, randomOpen: false, randomDelay: 5,
  });
  const out = [];
  for (const frame of device.sent.slice(1)) out.push(...frame.slice(8, 8 + frame[7]));
  return out;
}

const one = (patch = {}) => ({ rptType: 0, rptTimes: 1, num: 1, macroKey: [{ ...K(0, 2000, 20), ...patch }] });

const cases = [];
for (const dly of [100, 127, 128, 129, 200, 255, 256, 300, 1000, 32767, 65535, 65536, 600000]) {
  cases.push([`dly=${dly}`, one({ macDly: dly })]);
}
for (const val of [2000, 2100, 2172, 2173, 2174, 2175]) {
  cases.push([`val=${val}`, one({ macVal: val })]);
}
cases.push(['val=2174 dpiVal=7', one({ macVal: 2174, dpiVal: 7 })]);
cases.push(['val=2175 x=1 y=2', one({ macVal: 2175, xOffset: 1, yOffset: 2 })]);
cases.push(['val=2175 x=-1 y=-2', one({ macVal: 2175, xOffset: -1, yOffset: -2 })]);
cases.push(['val=2175 x=300 y=-400', one({ macVal: 2175, xOffset: 300, yOffset: -400 })]);
cases.push(['sta=1 dly=20', one({ macSta: 1, macDly: 20 })]);
cases.push(['sta=1 dly=300', one({ macSta: 1, macDly: 300 })]);
cases.push(['rptTimes=300', { rptType: 0, rptTimes: 300, num: 1, macroKey: [K(0, 2000, 20)] }]);
cases.push(['num=0', { rptType: 0, rptTimes: 1, num: 0, macroKey: [] }]);

for (const [label, macro] of cases) {
  const bytes = await blob(macro);
  console.log(`${label.padEnd(26)} ${bytes.length.toString().padStart(3)}  ${hex(bytes)}`);
}
fs.rmSync(tmp, { recursive: true, force: true });
