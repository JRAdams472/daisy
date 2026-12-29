// Captures measurement-file import (#46) browser evidence: the synthetic
// .vit fixture is imported through the real file input (CDP file injection),
// producing a new profile plus the deterministic unsupported report. All
// fixture content is synthetic — no real measurements exist in this project.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '46-measurement-import');
mkdirSync(outDir, { recursive: true });
const fixturePath = path.join(repo, 'data', 'measurements', 'samples', 'synthetic-demo.vit');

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

const port = 9347;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-import-chrome-'));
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
  await page.send('DOM.enable');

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

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1100, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`document.readyState === 'complete'`, 'navigation');
  await evaluate(`localStorage.clear()`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas')`, 'board render', 30000);
  await waitFor(`[...document.querySelectorAll('button')].some((button) => button.textContent.trim() === 'Import measurements file')`, 'import button');
  await sleep(600);

  const captures = [];
  captures.push(await screenshot('01-import-button.png'));

  // Inject the synthetic fixture into the hidden file input through CDP.
  const doc = await page.send('DOM.getDocument', { depth: -1 });
  const inputNode = await evaluate(`(() => {
    const input = document.querySelector('input[accept=".vit,.xml,text/xml"]');
    if (!input) return null;
    input.setAttribute('data-import-input', '');
    return true;
  })()`);
  if (!inputNode) throw new Error('measurement import file input not found');
  const query = await page.send('DOM.querySelector', { nodeId: doc.root.nodeId, selector: '[data-import-input]' });
  await page.send('DOM.setFileInputFiles', { files: [fixturePath], nodeId: query.nodeId });

  await waitFor(`document.body.textContent.includes('Unsupported entries')`, 'import report', 15000);
  await waitFor(`[...document.querySelectorAll('select')].some((select) => [...select.options].some((option) => option.textContent === 'Imported measurements' && option.selected))`, 'imported profile selected', 15000);
  await evaluate(`document.querySelector('[aria-label="measurement import report"]')?.scrollIntoView({ block: 'center' })`);
  await sleep(400);
  captures.push(await screenshot('02-import-report.png'));
  await evaluate(`document.querySelector('input[aria-label="waist measurement"]')?.scrollIntoView({ block: 'center' })`);

  // Verify the imported values appear in the measurement rows (waist 70 cm).
  const waistValue = await evaluate(`document.querySelector('input[aria-label="waist measurement"]')?.value`);
  const states = { waistValue };
  // Verify no personal metadata anywhere in the visible DOM.
  const leaked = await evaluate(`['Fictionalfamily','Fictionalperson','1985-05-05','fictional@example.invalid','Fictional private label','Fictional private description','Fictional notes field'].filter((fragment) => document.body.textContent.includes(fragment))`);
  states.leakedFragments = leaked;
  captures.push(await screenshot('03-imported-profile-values.png'));

  console.log(JSON.stringify({ captures: captures.map((c) => path.basename(c)), ...states }, null, 2));
  if (leaked.length > 0) throw new Error(`personal metadata leaked into the DOM: ${leaked.join(', ')}`);
  if (waistValue !== '70.0 cm') throw new Error(`imported waist not applied; saw ${waistValue}`);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
