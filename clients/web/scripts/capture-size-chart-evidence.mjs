// Captures size-chart (#43) browser evidence: the chart-driven size selector,
// create-profile-from-size seeding (size 8 vs size 16 produce different bodies
// from chart data, not per-pattern defaults), and cross-garment consistency of
// the size-12 body. All data is synthetic chart content — no real measurements
// exist in this project.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '43-size-chart');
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
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-reg-chrome-'));
const chrome = spawn(chromePath, [
  '--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check',
  `--remote-debugging-port=${port}`, '--remote-allow-origins=*',
  `--user-data-dir=${profile}`, '--window-size=1440,1100', 'about:blank',
], { stdio: 'ignore' });

function sleep(ms) { return new Promise((resolve) => setTimeout(resolve, ms)); }
async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} returned ${response.status}`);
  return response.json();
}
async function waitForEndpoint() {
  for (let i = 0; i < 80; i++) {
    try { return await fetchJson(`http://127.0.0.1:${port}/json/list`); } catch { await sleep(100); }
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
  if (!pageTarget) throw new Error('No Chrome page target found');
  const page = await connect(pageTarget.webSocketDebuggerUrl);
  await page.send('Page.enable');
  await page.send('Runtime.enable');

  const evaluate = async (expression) => {
    const result = await page.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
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
  const screenshot = async (name) => {
    const result = await page.send('Page.captureScreenshot', { format: 'png' });
    const file = path.join(outDir, name);
    writeFileSync(file, Buffer.from(result.data, 'base64'));
    return file;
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

  const domFacts = async () => evaluate(`(() => {
    const rows = [...document.querySelectorAll('.measurement-row')].map((row) => ({
      label: row.querySelector('span')?.textContent?.trim() ?? '',
      instruction: row.querySelector('span')?.getAttribute('title') ?? '',
      value: row.querySelector('input')?.value ?? '',
      tags: [...row.querySelectorAll('.measurement-kind-tag, .measurement-unused-tag')].map((t) => t.textContent.trim()),
    }));
    const warnings = [...document.querySelectorAll('.panel-warning, .error-text, [class*="warning"]')]
      .map((el) => el.textContent.trim()).filter((t) => t.length > 0);
    return { rows, warnings };
  })()`);

  const log = { captures: [], states: {} };

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1100, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`location.href.includes('5173') && document.readyState === 'complete'`, 'first navigation');
  await waitFor(`!!document.querySelector('canvas')`, 'first board render', 30000);
  await evaluate(`localStorage.clear()`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'rendered board');
  await sleep(600);

  const sizeSelectExpr = `document.querySelector('select[aria-label="Size for new profile"]')`;
  const sizeFacts = async () => evaluate(`(() => {
    const select = ${sizeSelectExpr};
    const rows = [...document.querySelectorAll('.measurement-row')].map((row) => ({
      label: row.querySelector('span')?.textContent?.trim() ?? '',
      value: row.querySelector('input')?.value ?? '',
    }));
    const profileSelect = [...document.querySelectorAll('label.field-label select')][0];
    return {
      sizeOptions: select ? [...select.options].map((o) => o.value) : [],
      selectedSize: select?.value ?? null,
      rows,
      activeProfileName: document.querySelector('label.field-label input')?.value ?? '',
      profileCount: profileSelect ? profileSelect.options.length : 0,
    };
  })()`);
  const createWithSize = async (size) => {
    await evaluate(`(() => {
      const select = ${sizeSelectExpr};
      select.value = ${JSON.stringify(size)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    })()`);
    await sleep(250);
    await clickButton('New');
    await sleep(500);
  };

  await clickButton('Setup');
  await waitFor(`document.querySelectorAll('.measurement-row').length > 0`, 'measurement rows');
  await sleep(400);

  // 01: fresh panel showing the size selector with the chart sizes.
  log.states.initial = await sizeFacts();
  log.captures.push(await screenshot('01-size-selector.png'));

  // 02: create a Size 8 profile — values come from chart data.
  await createWithSize('8');
  log.states.size8 = await sizeFacts();
  log.captures.push(await screenshot('02-created-size-8.png'));

  // 03: create a Size 16 profile — visibly different seeded body.
  await createWithSize('16');
  log.states.size16 = await sizeFacts();
  log.captures.push(await screenshot('03-created-size-16.png'));

  // 04: cross-garment consistency — create Size 12 on the bodice, then switch
  // to the skirt block; the same profile values drive both garments.
  await createWithSize('12');
  log.states.size12Bodice = await sizeFacts();
  await clickElement(`[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Skirt block'))`, 'skirt starter');
  await sleep(900);
  log.states.size12Skirt = await sizeFacts();
  log.captures.push(await screenshot('04-size-12-cross-garment.png'));

  writeFileSync(path.join(outDir, 'capture-log.json'), JSON.stringify(log, null, 2));
  console.log(JSON.stringify({
    captures: log.captures.map((c) => path.basename(c)),
    sizeOptions: log.states.initial.sizeOptions,
    size8Waist: log.states.size8.rows.find((r) => r.label.includes('Waist'))?.value,
    size16Waist: log.states.size16.rows.find((r) => r.label.includes('Waist'))?.value,
    size12WaistBodice: log.states.size12Bodice.rows.find((r) => r.label.includes('Waist'))?.value,
    size12WaistSkirt: log.states.size12Skirt.rows.find((r) => r.label.includes('Waist'))?.value,
    profileCount: log.states.size16.profileCount,
  }, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
