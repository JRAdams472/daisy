// #58 mirror-centre continuity: after-fix accurate-drape evidence.
// Captures bodice and skirt accurate drapes at equilibrium, front and back
// views, against a running dev server on :5173. Before-state counterparts
// are docs/evidence/n10-client/10-accurate-complete-bodice.png and the
// numerical pre-fix measurements recorded in the issue.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '58-mirror-centre-continuity');
mkdirSync(outDir, { recursive: true });

const chromePath = process.env.CHROME_PATH ?? (
  process.platform === 'win32'
    ? 'C:/Program Files/Google/Chrome/Application/chrome.exe'
    : process.platform === 'darwin'
      ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
      : 'google-chrome'
);
if (!existsSync(chromePath) && process.platform === 'win32') {
  throw new Error(`Chrome not found at ${chromePath}; set CHROME_PATH`);
}

const port = 9344;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-n58-chrome-'));
const chrome = spawn(chromePath, [
  '--headless=new',
  '--disable-gpu',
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
      if (message.error) pending.reject(new Error(`${message.error.message}: ${message.error.data ?? ''}`));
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
  const version = await fetchJson(`http://127.0.0.1:${port}/json/version`);
  const browser = await connect(version.webSocketDebuggerUrl);
  void browser;

  const targets = await fetchJson(`http://127.0.0.1:${port}/json/list`);
  const pageTarget = targets.find((target) => target.type === 'page');
  if (!pageTarget) throw new Error('No Chrome page target found');
  const page = await connect(pageTarget.webSocketDebuggerUrl);
  await page.send('Page.enable');
  await page.send('Runtime.enable');

  const evaluate = async (expression) => {
    const result = await page.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (result.exceptionDetails) {
      const detail = result.exceptionDetails.exception?.description ?? result.exceptionDetails.text ?? 'evaluation failed';
      throw new Error(`${detail} :: ${expression.slice(0, 90)}`);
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
  const log = { captures: [], diagnostics: {} };
  const screenshot = async (name) => {
    const result = await page.send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(path.join(outDir, name), Buffer.from(result.data, 'base64'));
    return name;
  };
  const clickElement = async (expression, label) => {
    const rect = await evaluate(`(() => {
      const element = ${expression};
      if (!element) return null;
      const r = element.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    if (!rect) throw new Error(`element not found: ${label}`);
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
  };
  const clickButton = async (text) => {
    const encoded = JSON.stringify(text);
    await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.trim() === ${encoded})`, `${text} button`);
  };
  const dragCanvas = async (dx) => {
    // Orbit rotation: drag horizontally across the viewer canvas.
    const rect = await evaluate(`(() => {
      const canvas = document.querySelector('.viewer3d-host canvas');
      if (!canvas) return null;
      const r = canvas.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    if (!rect) throw new Error('viewer canvas not found');
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: rect.x, y: rect.y, button: 'left', clickCount: 1 });
    const steps = 24;
    for (let i = 1; i <= steps; i++) {
      await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: rect.x + (dx * i) / steps, y: rect.y, button: 'left' });
      await sleep(30);
    }
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: rect.x + dx, y: rect.y, button: 'left', clickCount: 1 });
    await sleep(400);
  };

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`location.href.includes('5173') && document.readyState === 'complete'`, 'navigation');
  await waitFor(`!!document.querySelector('canvas')`, 'board render', 30000);
  await evaluate(`localStorage.clear()`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'rendered board');
  await sleep(600);

  const captureGarment = async (starterText, slug) => {
    await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.includes(${JSON.stringify(starterText)}))`, `${starterText} starter`);
    await sleep(2500);
    await clickButton('3D Preview');
    await waitFor(`!!document.querySelector('.viewer3d-host canvas')`, 'viewer canvas');
    await sleep(1000);
    await clickButton('Run accurate drape');
    await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Accurate drape complete')`, `${slug} accurate complete`, 300000);
    await sleep(1200);
    log.captures.push(await screenshot(`${slug}-accurate-front-after.png`));
    log.diagnostics[`${slug}`] = await evaluate(`document.querySelector('.preview3d-diagnostics')?.textContent ?? ''`);
    // Rotate roughly 180 degrees for the back view.
    await dragCanvas(520);
    await sleep(600);
    log.captures.push(await screenshot(`${slug}-accurate-back-after.png`));
    // Rotate back for the next garment.
    await dragCanvas(-520);
    await sleep(400);
  };

  await captureGarment('Bodice block', 'bodice');
  await captureGarment('Skirt block', 'skirt');

  writeFileSync(path.join(outDir, 'capture-log.json'), JSON.stringify(log, null, 2));
  console.log(JSON.stringify({ captures: log.captures.length, outDir }, null, 2));
  chrome.kill();
  process.exit(0);
}

main().catch((error) => {
  console.error(error);
  chrome.kill();
  process.exit(1);
});
