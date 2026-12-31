// #71 seam-bending evidence: captures the bodice accurate drape after the
// cross-piece bending-continuity fix - front and rotated views plus the
// solver diagnostics line. Output: target/seam-bending-evidence/.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'target', 'seam-bending-evidence');
mkdirSync(outDir, { recursive: true });

const chromePath = process.env.CHROME_PATH ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe';
const port = 9341;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-bodice-probe-'));
const chrome = spawn(chromePath, [
  '--headless=new', '--no-first-run', '--no-default-browser-check',
  `--remote-debugging-port=${port}`, '--remote-allow-origins=*',
  `--user-data-dir=${profile}`, '--window-size=1440,1000', 'about:blank',
], { stdio: 'ignore' });

function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }
async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} ${response.status}`);
  return response.json();
}
async function waitForEndpoint() {
  for (let i = 0; i < 80; i++) {
    try { return await fetchJson(`http://127.0.0.1:${port}/json/list`); } catch { await sleep(100); }
  }
  throw new Error('no endpoint');
}
class Cdp {
  constructor(ws) {
    this.nextId = 1; this.pending = new Map(); this.ws = ws;
    ws.addEventListener('message', (event) => {
      const m = JSON.parse(event.data);
      if (!m.id) return;
      const p = this.pending.get(m.id);
      if (!p) return;
      this.pending.delete(m.id);
      if (m.error) p.reject(new Error(m.error.message)); else p.resolve(m.result);
    });
  }
  send(method, params = {}) {
    const id = this.nextId++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
}
async function connect(url) {
  const ws = new WebSocket(url);
  await new Promise((res, rej) => {
    ws.addEventListener('open', res, { once: true });
    ws.addEventListener('error', rej, { once: true });
  });
  return new Cdp(ws);
}

async function main() {
  await waitForEndpoint();
  const targets = await fetchJson(`http://127.0.0.1:${port}/json/list`);
  const pageTarget = targets.find((t) => t.type === 'page');
  const page = await connect(pageTarget.webSocketDebuggerUrl);
  await page.send('Page.enable');
  await page.send('Runtime.enable');
  const evaluate = async (expression) => {
    const result = await page.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? 'eval failed');
    return result.result?.value;
  };
  const waitFor = async (expression, label, timeoutMs = 30000) => {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      if (await evaluate(expression)) return;
      await sleep(200);
    }
    throw new Error(`timeout: ${label}`);
  };
  const screenshot = async (name) => {
    const result = await page.send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(path.join(outDir, name), Buffer.from(result.data, 'base64'));
    console.log('captured', name);
  };
  const clickElement = async (expression, label) => {
    const rect = await evaluate(`(() => {
      const el = ${expression};
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    })()`);
    if (!rect) throw new Error(`${label} not found`);
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: rect.x, y: rect.y });
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
  };
  const clickButton = async (text) => {
    const enc = JSON.stringify(text);
    await clickElement(`[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === ${enc})`, text);
  };

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'board', 30000);
  await evaluate(`localStorage.clear()`);
  await sleep(400);

  // Load the bodice block starter pattern.
  await clickElement(`[...document.querySelectorAll('button.starter-card')].find((b) => b.textContent.includes('Bodice block'))`, 'bodice starter');
  await sleep(1500);

  // Fast preview.
  await clickButton('3D Preview');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Approximate geometric preview')`, 'fast preview', 30000);
  await waitFor(`!!document.querySelector('.viewer3d-host canvas')`, 'viewer canvas');
  await sleep(1500);
  await screenshot('bodice-fast-front.png');

  // Rotate to see the side seam region.
  const canvasRect = await evaluate(`(() => {
    const c = document.querySelector('.viewer3d-host canvas');
    const r = c.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  })()`);
  await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x, y: canvasRect.y });
  await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: canvasRect.x, y: canvasRect.y, button: 'left', clickCount: 1 });
  for (let step = 0; step < 20; step++) {
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x + step * 10, y: canvasRect.y + step * 2, button: 'left' });
    await sleep(40);
  }
  await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: canvasRect.x + 200, y: canvasRect.y + 40, button: 'left', clickCount: 1 });
  await sleep(800);
  await screenshot('bodice-fast-rotated.png');

  // Fast preview seam diagnostics if exposed.
  const seamDiag = await evaluate(`document.querySelector('.preview3d-diagnostics')?.textContent ?? '(no diagnostics element)'`);
  writeFileSync(path.join(outDir, 'fast-diagnostics.txt'), seamDiag);

  // Accurate drape.
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').match(/complete|did not reach|failed/)`, 'accurate finished', 300000);
  await sleep(1500);
  const status = await evaluate(`document.querySelector('.preview3d-status')?.textContent ?? ''`);
  const diag = await evaluate(`document.querySelector('.preview3d-diagnostics')?.textContent ?? '(none)'`);
  writeFileSync(path.join(outDir, 'accurate-diagnostics.txt'), `STATUS: ${status}\n\n${diag}`);
  await screenshot('bodice-accurate-front.png');
  // rotate again
  await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x, y: canvasRect.y });
  await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: canvasRect.x, y: canvasRect.y, button: 'left', clickCount: 1 });
  for (let step = 0; step < 20; step++) {
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x + step * 10, y: canvasRect.y + step * 2, button: 'left' });
    await sleep(40);
  }
  await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: canvasRect.x + 200, y: canvasRect.y + 40, button: 'left', clickCount: 1 });
  await sleep(800);
  await screenshot('bodice-accurate-rotated.png');
  console.log('STATUS:', status);
  console.log('done');
}

main().catch((e) => { console.error(e); process.exitCode = 1; }).finally(() => chrome.kill());
