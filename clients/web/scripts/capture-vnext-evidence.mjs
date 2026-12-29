// Captures schema-vNext piece-metadata (#44) browser evidence: the demo
// pattern exercising all five features rendered on the board, plus a real
// print PDF produced through the browser download path. All data is
// synthetic demo content — no real measurements exist in this project.
import { existsSync, mkdirSync, writeFileSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { PDFDocument } from 'pdf-lib';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', '44-piece-metadata');
const downloadDir = path.join(outDir, 'downloads');
mkdirSync(downloadDir, { recursive: true });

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

const port = 9346;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-vnext-chrome-'));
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
  const version = await fetchJson(`http://127.0.0.1:${port}/json/version`);
  const browser = await connect(version.webSocketDebuggerUrl);
  await browser.send('Browser.setDownloadBehavior', {
    behavior: 'allow',
    downloadPath: downloadDir,
    eventsEnabled: true,
  });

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

  // Seed the project autosave envelope with the vNext demo pattern.
  const demo = JSON.parse(readFileSync(path.join(repo, 'data/patterns/samples/vnext-demo.json'), 'utf8'));
  const envelope = {
    kind: 'daisy-project',
    version: 1,
    pattern: demo,
    pointDeltas: {},
    activeProfileId: 'profile-default',
    units: 'metric',
    serverPatternId: null,
    serverPattern: null,
    serverDelta: null,
    updatedAt: new Date().toISOString(),
  };

  const log = { captures: [], states: {} };
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1100, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`document.readyState === 'complete'`, 'first navigation');
  await waitFor(`!!document.querySelector('canvas')`, 'first board render', 30000);
  await evaluate(`localStorage.clear()`);
  await evaluate(`localStorage.setItem('daisy:project-autosave:v1', ${JSON.stringify(JSON.stringify(envelope))})`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas')`, 'demo board render', 30000);
  await sleep(900);

  // 01: the board showing the demo piece — custom notch geometry, internal
  // marking paths, the reversed outer seam closing the boundary.
  log.states.boardReady = await evaluate(`document.body.textContent.includes('Demo back') || document.body.textContent.includes('vNext')`);
  log.captures.push(await screenshot('01-board-vnext-demo.png'));

  // 02: print PDF through the browser download path — the production output
  // carrying notch geometry, internal paths, fold notation, and the label.
  for (const entry of readdirSync(downloadDir)) rmSync(path.join(downloadDir, entry), { force: true });
  await clickButton('Download PDF');
  let pdfPath = null;
  for (let i = 0; i < 80; i++) {
    const finished = readdirSync(downloadDir).filter((name) => name.endsWith('.pdf'));
    if (finished.length > 0) {
      pdfPath = path.join(downloadDir, finished[0]);
      break;
    }
    await sleep(100);
  }
  if (!pdfPath) throw new Error('browser did not download the exported PDF');
  const pdfBytes = readFileSync(pdfPath);
  if (pdfBytes.subarray(0, 5).toString('latin1') !== '%PDF-') throw new Error('downloaded file is not a PDF');
  const pdf = await PDFDocument.load(pdfBytes);
  log.states.pdfPages = pdf.getPageCount();
  // Keep the PDF as committed evidence.
  const evidencePdf = path.join(outDir, 'vnext-print.pdf');
  writeFileSync(evidencePdf, pdfBytes);
  log.captures.push(await screenshot('02-print-panel.png'));

  console.log(JSON.stringify({
    captures: log.captures.map((c) => path.basename(c)),
    pdfPages: log.states.pdfPages,
    boardReady: log.states.boardReady,
  }, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
