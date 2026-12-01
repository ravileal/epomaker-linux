// Harness de captura do protocolo Nex LITE.
//
// Roda o SDK *original* do fornecedor (assets/yxt-mouse-sdk-Q4YuY2ji.js, hoje em
// re/vendor/yxt-mouse-sdk.pretty.js) sob node, com um HidDevice falso que só
// grava o que chega em `sendFeatureReport`. Os bytes que ele imprime são os
// mesmos que os testes de `src/nex_lite.rs` fixam — é assim que as constantes
// do codec têm prova.
//
// Uso:
//   node fixtures/nex_lite_capture.mjs ../../re/vendor/yxt-mouse-sdk.pretty.js
//
// O bundle importa `./rolldown-runtime-BM3B8y3U.js` por caminho relativo, então
// copie os dois arquivos para o mesmo diretório antes de rodar (o script faz
// isso sozinho num diretório temporário).
//
// Notas que o harness revela:
//   * o transporte é feature report, não output report: `sendFeatureReport(
//     ApplyDef.feature_rptid, data)` — report ID 6;
//   * o SDK só grava depois de ler o estado atual (`Z(device)`), por isso o
//     device falso precisa responder às leituras — `reply()` abaixo monta a
//     resposta que `verifyReadData` aceita;
//   * `connect()` pega o chip em `analyseConnectInfoData()[2]`, ou seja
//     `reply[11]`; sem isso `calculateDpi` fica no chip 0 e o encoder de DPI
//     devolve frame vazio (`unsupported dpi value`).

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const sdkPath = process.argv[2];
if (!sdkPath) {
  console.error('uso: node fixtures/nex_lite_capture.mjs <caminho do yxt-mouse-sdk.pretty.js>');
  process.exit(2);
}

const runtime = path.join(path.dirname(path.resolve(sdkPath)), 'rolldown-runtime-BM3B8y3U.js');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'yxt-'));
fs.copyFileSync(sdkPath, path.join(tmp, 'sdk.mjs'));
fs.copyFileSync(runtime, path.join(tmp, 'rolldown-runtime-BM3B8y3U.js'));

const { default: YxtMouseSDK } = await import(pathToFileURL(path.join(tmp, 'sdk.mjs')).href);

const hex = (bytes) => Array.from(bytes).map((b) => b.toString(16).padStart(2, '0')).join(' ');

/** Resposta no formato que `verifyReadData` aceita: eco do comando com bit 7,
 *  eco do registrador em [5], status != 0 em [8], payload em [9]. */
function reply(request, payload) {
  const out = new Uint8Array(64);
  out[3] = request[2] | 0x80;
  out[5] = request[4];
  out[8] = 1;
  out.set(payload, 9);
  return out;
}

function fakeDevice(handler) {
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
      return new DataView(handler(this.sent.at(-1).data).buffer);
    },
    addEventListener() {},
    removeEventListener() {},
  };
}

const sdk = new YxtMouseSDK();
// Estado de luz que o SDK lê antes de gravar: light_mode byte, bright, speed,
// direct, color_en, r, g, b.
let lightState = [0x01, 0x03, 0x02, 0x00, 0x01, 0xff, 0x00, 0x80];
const device = fakeDevice((request) => {
  const cmd = request[2];
  if (cmd === 0x81) return reply(request, [0x01, 0x37, 0x06]); // conn, bateria, chip
  if (cmd === 0x89) return reply(request, lightState);
  return reply(request, []);
});
sdk.device.device = device;

const dump = (label) => {
  const last = device.sent.at(-1);
  const bytes = last.data;
  console.log(`${label}: report ${last.id} :: ${hex(bytes.slice(0, bytes[7] + 8))}`);
  device.sent.length = 0;
};

await sdk.device.connect(device);
dump('connect request');

await sdk.adv.setDpiValue({
  current_dpi: 0,
  dpi_value: [400, 800, 1600, 3200, 6400, 12000, 22000, 26000],
  dpi_en: [1, 1, 1, 1, 0, 0, 0, 0],
});
dump('dpi write');

for (const hz of [125, 250, 500, 1000]) {
  await sdk.adv.setPollingRate(hz);
  dump(`polling ${hz} Hz`);
}

await sdk.led.setLedInfo({
  speed: 6,
  direct: 1,
  bright: 5,
  color_en: Array(8).fill(1),
  color_r: Array(8).fill(1),
  color_g: Array(8).fill(2),
  color_b: Array(8).fill(3),
});
dump('led colors');

await sdk.led.setLightMode({
  light_mode: 1,
  bright: 3,
  speed: 2,
  direct: 0,
  color_en: 1,
  color_r: 255,
  color_g: 0,
  color_b: 128,
});
dump('light mode (0x09 addr 0)');

fs.rmSync(tmp, { recursive: true, force: true });
