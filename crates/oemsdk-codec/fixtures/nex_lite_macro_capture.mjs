// Harness de captura do bloco de macro do Nex LITE.
//
// Roda o SDK original do fornecedor sob node, com um HidDevice falso, e imprime
// todo frame que o SDK manda em `sendFeatureReport` ao gravar um macro. É a
// mesma técnica de `nex_lite_capture.mjs` (DPI, taxa, LED), estendida ao único
// caminho que aquela fixture não cobria: `key.setKeyFunc` com `keyFunc =
// macroKey`, que monta o bloco por `transWriteMacroDataAll` dentro do WASM.
//
// Uso:
//   node fixtures/nex_lite_macro_capture.mjs ../../re/vendor/yxt-mouse-sdk.pretty.js
//
// O SDK valida os campos antes de chamar o WASM (`J.macro` em
// yxt-mouse-sdk.pretty.js:1316-1345): keyID/macroID 0..11, rptType 0..2,
// rptTimes 1..65535, macSta 0|1, macVal 2000..2175, offsets ±32767,
// macDly 1..600000, randomDelay 5..100.
//
// O objeto que chega ao WASM é o struct `MacroData` do Rust (nomes literais na
// seção de dados do wasm: `MacroDatarptTyperptTimesnummacroKey` e
// `MacroKeyDatamacStamacValdpiValxOffsetyOffsetmacDly`) — `num` e `dpiVal` são
// obrigatórios; sem eles a serialização falha e o blob sai vazio.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const sdkPath = process.argv[2];
if (!sdkPath) {
  console.error('uso: node fixtures/nex_lite_macro_capture.mjs <caminho do yxt-mouse-sdk.pretty.js>');
  process.exit(2);
}

const runtime = path.join(path.dirname(path.resolve(sdkPath)), 'rolldown-runtime-BM3B8y3U.js');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yxt-macro-'));
fs.copyFileSync(sdkPath, path.join(tmp, 'sdk.mjs'));
fs.copyFileSync(runtime, path.join(tmp, 'rolldown-runtime-BM3B8y3U.js'));

const { default: YxtMouseSDK } = await import(pathToFileURL(path.join(tmp, 'sdk.mjs')).href);

const hex = (bytes) => Array.from(bytes).map((b) => b.toString(16).padStart(2, '0')).join(' ');

function reply(request, payload) {
  const out = new Uint8Array(64);
  out[3] = request[2] | 0x80;
  out[5] = request[4];
  out[8] = 1;
  out.set(payload, 9);
  return out;
}

function fakeDevice() {
  return {
    opened: true,
    collections: [{ featureReports: [{ reportId: 6, items: [{ reportCount: 64 }] }] }],
    sent: [],
    async open() { this.opened = true; },
    async close() { this.opened = false; },
    async sendFeatureReport(id, data) {
      this.sent.push({ id, data: Array.from(data) });
      return data.length;
    },
    async receiveFeatureReport() {
      const last = this.sent.at(-1);
      const cmd = last.data[2];
      if (cmd === 0x81) return new DataView(reply(last.data, [0x01, 0x37, 0x06]).buffer);
      return new DataView(reply(last.data, []).buffer);
    },
    addEventListener() {},
    removeEventListener() {},
  };
}

const sdk = new YxtMouseSDK();
const device = fakeDevice();
sdk.device.device = device;
await sdk.device.connect(device);
device.sent.length = 0;

const key = (macSta, macVal, macDly, xOffset = 0, yOffset = 0, dpiVal = 0) => ({
  macSta, macVal, dpiVal, xOffset, yOffset, macDly,
});

const base = () => ({
  rptType: 0,
  rptTimes: 1,
  num: 3,
  macroKey: [key(1, 2000, 20), key(0, 2000, 30), key(1, 2026, 40)],
});

async function capture(label, macro, keyID = 0, macroID = 0) {
  device.sent.length = 0;
  await sdk.key.setKeyFunc(keyID, 0, {
    keyFunc: 151, // K.macroKey
    macroID,
    macro,
    assinMacroOpen: false,
    randomOpen: false,
    randomDelay: 5,
  });
  const keyFrame = device.sent[0];
  const pages = device.sent.slice(1);
  const blob = [];
  for (const page of pages) blob.push(...page.data.slice(8, 8 + page.data[7]));
  console.log(`\n## ${label}`);
  console.log(`keydata: ${hex(keyFrame.data.slice(0, keyFrame.data[7] + 8))}`);
  console.log(`páginas: ${pages.length} × ${pages.map((p) => p.data[7]).join(',')}`);
  console.log(`blob (${blob.length}): ${hex(blob)}`);
}

await capture('base keyID=0 macroID=0', base());

for (const patch of [
  ['rptTimes=2', (m) => { m.rptTimes = 2; return m; }],
  ['rptType=1', (m) => { m.rptType = 1; return m; }],
  ['event0 macDly=21', (m) => { m.macroKey[0].macDly = 21; return m; }],
  ['event1 macSta=1', (m) => { m.macroKey[1].macSta = 1; return m; }],
  ['event2 macVal=2027', (m) => { m.macroKey[2].macVal = 2027; return m; }],
  ['event0 x=3 y=-2', (m) => { m.macroKey[0].xOffset = 3; m.macroKey[0].yOffset = -2; return m; }],
  ['num=2', (m) => { m.num = 2; return m; }],
]) {
  await capture(patch[0], patch[1](base()));
}

await capture('base keyID=1 macroID=2', base(), 1, 2);

// Blob grande: 40 eventos, para ver o corte de página.
const many = { rptType: 0, rptTimes: 1, num: 40, macroKey: [] };
for (let i = 0; i < 40; i += 1) many.macroKey.push(key(i % 2, 2000 + (i % 26), 10 + i));
await capture('40 eventos', many);

fs.rmSync(tmp, { recursive: true, force: true });
