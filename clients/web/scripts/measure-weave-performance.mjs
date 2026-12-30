// #34 weave rendering performance probe. Measures achieved frame times in
// the real client with weave enabled vs disabled on the same accurate
// artifact. Runs against the dev server on http://localhost:5173.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '34-fabric-rendering');
mkdirSync(outDir, { recursive: true });

const chromePath = process.env.CHROME_PATH ?? (
  process.platform === 'win32'
    ? 'C:/Program Files/Google/Chrome/Application/chrome.exe'
    : 'google-chrome'
);
if (!existsSync(chromePath) && process.platform === 'win32') {
  throw new Error(`Chrome not found at ${chromePath}; set CHROME_PATH`);
}

const port = 9339;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-n34-perf-'));
const chrome = spawn(chromePath, [
  '--headless=new',
  '--no-first-run',
  '--no-default-browser-check',
  `--remote-debugging-port=${port}`,
  '--remote-allow-origins=*',
  `--user-data-dir=${profile}`,
  '--window-size=1440,1000',
  'about:blank',
], { stdio: 'ignore' });

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} returned ${response.status}`);
  return response.json();
}
async function waitForEndpoint() {
  for (let i = 0; i < 80; i++) {
    try {
      return await fetchJson(`http://127.0.0.1:${port}/json/list`);
    } catch {
      await sleep(100);
    }
  }
  throw new Error('Chrome DevTools endpoint did not start');
}
class Cdp {
  constructor(ws) {
    this.nextId = 1;
    this.pending = new Map();
    this.ws = ws;
    ws.addEventListener('message', (event) => {
      const message = JSON.parse(event.data);
      if (!message.id) return;
      const pending = this.pending.get(message.id);
      if (!pending) return;
      this.pending.delete(message.id);
      if (message.error) pending.reject(new Error(message.error.message));
      else pending.resolve(message.result);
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
  await new Promise((resolve, reject) => {
    ws.addEventListener('open', resolve, { once: true });
    ws.addEventListener('error', reject, { once: true });
  });
  return new Cdp(ws);
}

async function main() {
  await waitForEndpoint();
  const targets = await fetchJson(`http://127.0.0.1:${port}/json/list`);
  const pageTarget = targets.find((target) => target.type === 'page');
  const page = await connect(pageTarget.webSocketDebuggerUrl);
  await page.send('Page.enable');
  await page.send('Runtime.enable');
  const evaluate = async (expression) => {
    const result = await page.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) {
      throw new Error(result.exceptionDetails.exception?.description ?? 'evaluation failed');
    }
    return result.result?.value;
  };
  const waitFor = async (expression, label, timeoutMs = 30000) => {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      if (await evaluate(expression)) return;
      await sleep(150);
    }
    throw new Error(`timed out waiting for ${label}`);
  };
  const clickElement = async (expression, label) => {
    const rect = await evaluate(`(() => {
      const element = ${expression};
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    if (!rect) throw new Error(`${label} not found`);
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: rect.x, y: rect.y });
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
  };
  const clickButton = async (text) => {
    const encoded = JSON.stringify(text);
    await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.trim() === ${encoded})`, `${text} button`);
  };

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'board', 30000);
  await sleep(500);

  await clickButton('3D Preview');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Approximate geometric preview')`, 'fast preview');
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Accurate drape complete')`, 'accurate complete', 300000);
  await sleep(1000);

  // Frame-time probe: count frames over a fixed window while continuously
  // orbiting the camera (drag input), first with weave enabled, then disabled.
  const measureFrames = async (label) => {
    await evaluate(`(() => {
      window.__frames = 0;
      window.__frameTimes = [];
      let last = performance.now();
      const tick = () => {
        const now = performance.now();
        window.__frameTimes.push(now - last);
        last = now;
        window.__frames += 1;
        if (window.__frames < 240) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
      return true;
    })()`);
    // Orbit-drag while measuring so the rasterizer stays under load.
    const canvasRect = await evaluate(`(() => {
      const canvas = document.querySelector('.viewer3d-host canvas');
      const rect = canvas.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x, y: canvasRect.y });
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: canvasRect.x, y: canvasRect.y, button: 'left', clickCount: 1 });
    for (let step = 0; step < 40; step++) {
      await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: canvasRect.x + step * 6, y: canvasRect.y, button: 'left' });
      await sleep(90);
    }
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: canvasRect.x + 240, y: canvasRect.y, button: 'left', clickCount: 1 });
    await waitFor(`(window.__frames ?? 0) >= 240`, `${label} frame window`, 20000);
    const times = await evaluate(`window.__frameTimes.slice(20)`);
    times.sort((a, b) => a - b);
    const median = times[Math.floor(times.length / 2)];
    const p95 = times[Math.floor(times.length * 0.95)];
    return { label, frames: times.length, medianMs: median, p95Ms: p95 };
  };

  const weaveOn = await measureFrames('weave-on');
  // Disable weave detail.
  await clickElement(`[...document.querySelectorAll('input[type="checkbox"]')].find((input) => input.parentElement?.textContent?.includes('Weave detail'))`, 'weave detail checkbox');
  await sleep(800);
  const weaveOff = await measureFrames('weave-off');

  const result = {
    weaveOn,
    weaveOff,
    deltaMedianMs: weaveOn.medianMs - weaveOff.medianMs,
    capturedAt: new Date().toISOString(),
    note: 'headless SwiftShader CPU rasterizer — relative cost evidence, not absolute GPU frame times',
  };
  writeFileSync(path.join(outDir, 'weave-performance.json'), JSON.stringify(result, null, 2));
  console.log(JSON.stringify(result, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
