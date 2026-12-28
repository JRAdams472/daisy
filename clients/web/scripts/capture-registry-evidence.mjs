// Captures measurement-registry (#42) browser evidence: registry-driven human
// names, kind tags, unified defaults, and validation warnings. All data is
// synthetic registry content — no real measurements exist in this project.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '42-measurement-registry');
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

  // Open the Setup panel (measurements live in the left sidebar).
  await clickButton('Setup');
  await waitFor(`document.querySelectorAll('.measurement-row').length > 0`, 'measurement rows');

  // 01: fresh-state registry-driven panel on the default skirt block.
  await sleep(400);
  log.states.freshSkirt = await domFacts();
  log.captures.push(await screenshot('01-measurement-panel-registry.png'));

  // 02: switch to the bodice block — construction-only standHeight must not
  // appear as a measurement row in a fresh profile.
  await clickElement(`[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Bodice block'))`, 'bodice starter');
  await sleep(800);
  await waitFor(`document.querySelectorAll('.measurement-row').length > 0`, 'bodice measurement rows');
  log.states.freshBodice = await domFacts();
  log.captures.push(await screenshot('02-bodice-measurement-panel.png'));

  // 03: validation warnings — seed a profile carrying an unregistered key and
  // a key unused by the active pattern, then reload.
  await evaluate(`(() => {
    const seeded = [{
      id: 'profile-evidence',
      name: 'Evidence profile',
      values: {
        waist: 680, hip: 940, hipDepth: 200, waistToKnee: 550, skirtLength: 600,
        sleeveLength: 585, dartStrength: 70,
        bogusUnregisteredKey: 100,
      },
    }];
    localStorage.setItem('daisy:measurement-profiles:v1', JSON.stringify(seeded));
    return true;
  })()`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`document.querySelectorAll('canvas').length > 0`, 'seeded reload');
  await sleep(800);
  const expanded = await evaluate(`document.querySelector('button[aria-expanded="true"]') !== null`);
  if (!expanded) await clickButton('Setup');
  await waitFor(`document.querySelectorAll('.measurement-row').length > 0`, 'seeded measurement rows');
  await sleep(400);
  // Switch to the bodice so seeded keys it does not consume surface as unused.
  await clickElement(`[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Bodice block'))`, 'bodice starter');
  await sleep(700);
  log.states.seededWarnings = await domFacts();
  // Scroll the sidebar so the validation warnings are visible in the capture.
  await evaluate(`(() => {
    const sidebar = document.querySelector('.left-sidebar');
    if (sidebar) sidebar.scrollTop = sidebar.scrollHeight;
    return true;
  })()`);
  await sleep(250);
  log.captures.push(await screenshot('03-validation-warnings.png'));

  writeFileSync(path.join(outDir, 'capture-log.json'), JSON.stringify(log, null, 2));
  console.log(JSON.stringify({
    captures: log.captures.map((c) => path.basename(c)),
    freshSkirtRows: log.states.freshSkirt.rows.length,
    bodiceHasStandHeight: log.states.freshBodice.rows.some((r) => r.label === 'standHeight'),
    seededWarningCount: log.states.seededWarnings.warnings.length,
  }, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
