// Varredura do `led_info` do SDK Nex LITE — a prova de que a normalização que o
// crate aplica é a mesma que o WASM do fornecedor aplica.
//
// Roda o SDK *original* (re/vendor/yxt-mouse-sdk.pretty.js) sob node com um
// HidDevice falso, chama `sdk.led.setLedInfo`, `sdk.led.setLightMode` e
// `sdk.led.setSmartPowerSaving` para *todos* os valores das faixas aceitas e
// grava o frame que o SDK emitiu em `nex_lite_led_sweep.json`. O teste de
// `src/nex_lite.rs` lê esse JSON e compara byte a byte; nenhuma expectativa é
// escrita à mão.
//
// Uso (do diretório do crate):
//   node fixtures/nex_lite_led_sweep.mjs [caminho do sdk] [saida.json]
//
// O que a varredura cobre:
//   * `led_info` — light_mode 0..=8 mais 63 e 255, bright 0..=5, speed 0..=6,
//     direct 0..=1 → 756 combinações, e o endereço sai dessa combinação;
//   * `light` — o byte de estado (comando 0x09, endereço 0) para light_mode
//     0..=255 contra quatro estados lidos do dispositivo;
//   * `powerSaving` — 0/1 contra quatro estados lidos;
//   * recusas — bright 6..=255, speed 7..=255, direct 2..=255, color_en 2..=255
//     e leitura de estado zero, para saber exatamente o que o SDK barra antes
//     de chegar no WASM.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const sdkPath = process.argv[2] ?? path.join(here, '../../../re/vendor/yxt-mouse-sdk.pretty.js');
const outPath = process.argv[3] ?? path.join(here, 'nex_lite_led_sweep.json');

const runtime = path.join(path.dirname(path.resolve(sdkPath)), 'rolldown-runtime-BM3B8y3U.js');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yxt-sweep-'));
fs.copyFileSync(sdkPath, path.join(tmp, 'sdk.mjs'));
fs.copyFileSync(runtime, path.join(tmp, 'rolldown-runtime-BM3B8y3U.js'));

// O SDK fala no console a cada escrita; a varredura são milhares de escritas.
const realLog = console.log;
console.log = () => {};
const { default: YxtMouseSDK } = await import(pathToFileURL(path.join(tmp, 'sdk.mjs')).href);

const hex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join(' ');

/** Resposta no formato que `verifyReadData` aceita. */
function reply(request, payload) {
  const out = new Uint8Array(64);
  out[3] = request[2] | 0x80;
  out[5] = request[4];
  out[8] = 1;
  out.set(payload, 9);
  return out;
}

let lightState = [0x01, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];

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
      const request = this.sent.at(-1).data;
      const cmd = request[2];
      if (cmd === 0x81) return new DataView(reply(request, [0x01, 0x37, 0x06]).buffer);
      if (cmd === 0x89) return new DataView(reply(request, lightState).buffer);
      return new DataView(reply(request, []).buffer);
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

const takeFrame = () => {
  const last = device.sent.at(-1);
  device.sent.length = 0;
  if (!last) return null;
  const bytes = last.data;
  return hex(bytes.slice(0, bytes[7] + 8));
};

const ledInfo = [];
const lightMode = [];
const powerSaving = [];
const rejected = [];

const colorR = [0, 17, 34, 51, 68, 85, 102, 119];
const colorG = [1, 18, 35, 52, 69, 86, 103, 120];
const colorB = [2, 19, 36, 53, 70, 87, 104, 121];
const colorEn = [1, 0, 1, 0, 1, 0, 1, 0];

const ledPayload = (light_mode, bright, speed, direct) => ({
  light_mode,
  bright,
  speed,
  direct,
  color_en: colorEn,
  color_r: colorR,
  color_g: colorG,
  color_b: colorB,
});

// ---- led_info: a tabela de 25 bytes (comando 0x09) -------------------------
for (const lm of [...Array(9).keys(), 63, 255]) {
  for (let bright = 0; bright <= 5; bright++) {
    for (let speed = 0; speed <= 6; speed++) {
      for (const direct of [0, 1]) {
        await sdk.led.setLedInfo(ledPayload(lm, bright, speed, direct));
        ledInfo.push({ light_mode: lm, bright, speed, direct, frame: takeFrame() });
      }
    }
  }
}

// ---- light: o byte de estado (comando 0x09, endereço 0) --------------------
const lightStates = [0x01, 0x45, 0x80, 0xc1];
for (const state of lightStates) {
  lightState = [state, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];
  for (let lm = 0; lm <= 255; lm++) {
    await sdk.led.setLightMode(ledPayload(lm, 3, 2, 0));
    lightMode.push({ read: state, light_mode: lm, frame: takeFrame() });
  }
}

// ---- powerSaving: bit 6 do mesmo byte --------------------------------------
for (const state of [...lightStates, 0xff]) {
  lightState = [state, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];
  for (const on of [false, true]) {
    await sdk.led.setSmartPowerSaving(on);
    powerSaving.push({ read: state, power_saving: on ? 1 : 0, frame: takeFrame() });
  }
}

lightState = [0x01, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];

// ---- o que o SDK recusa antes de chegar no WASM ---------------------------
const probe = async (mutate) => {
  const args = ledPayload(1, 3, 3, 1);
  mutate(args);
  try {
    await sdk.led.setLedInfo(args);
    takeFrame();
    return null;
  } catch (e) {
    return String(e.message ?? e);
  }
};

for (const field of ['bright', 'speed', 'direct']) {
  const from = field === 'bright' ? 6 : field === 'speed' ? 7 : 2;
  for (let v = from; v <= 255; v++) {
    if ((await probe((a) => { a[field] = v; })) === null) throw new Error(`SDK aceitou ${field}=${v}`);
  }
  rejected.push({ field, first: from, last: 255, error: await probe((a) => { a[field] = from; }) });
}
for (let v = 2; v <= 255; v++) {
  if ((await probe((a) => { a.color_en = v; })) === null) throw new Error(`SDK aceitou color_en=${v}`);
}
rejected.push({ field: 'color_en', first: 2, last: 255, error: await probe((a) => { a.color_en = 2; }) });

// estado de luz zero: `Z(device)` devolve 0 e o SDK considera falha de leitura
lightState = [0x00, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];
for (const call of ['setLightMode', 'setSmartPowerSaving']) {
  try {
    await (call === 'setLightMode' ? sdk.led.setLightMode(ledPayload(1, 3, 2, 0)) : sdk.led.setSmartPowerSaving(true));
    throw new Error(`SDK aceitou ${call} com estado 0`);
  } catch (e) {
    rejected.push({ field: `light_state_zero:${call}`, first: 0, last: 0, error: String(e.message ?? e) });
  }
  device.sent.length = 0;
}

const doc = {
  source: {
    sdk: 're/vendor/yxt-mouse-sdk.pretty.js',
    chunk: 'assets/yxt-mouse-sdk-Q4YuY2ji.js',
    captured_by: 'fixtures/nex_lite_led_sweep.mjs',
  },
  report_offset: 8,
  colors: { color_en: colorEn, color_r: colorR, color_g: colorG, color_b: colorB },
  led_info: ledInfo,
  light_mode: lightMode,
  power_saving: powerSaving,
  rejected,
};
fs.writeFileSync(outPath, JSON.stringify(doc, null, 1) + '\n');
console.log = realLog;
console.log(`led_info ${ledInfo.length}, light ${lightMode.length}, power saving ${powerSaving.length}, rejected ${rejected.length} -> ${outPath}`);
fs.rmSync(tmp, { recursive: true, force: true });
