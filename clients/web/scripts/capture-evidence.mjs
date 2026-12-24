import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { mkdtempSync, readdirSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { PDFDocument } from 'pdf-lib';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'target', 'n4-evidence');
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

const port = 9229;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-evidence-chrome-'));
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
    const result = await page.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (result.exceptionDetails) {
      throw new Error(result.exceptionDetails.text ?? 'evaluation failed');
    }
    return result.result?.value;
  };
  const waitFor = async (expression, label, timeoutMs = 15000) => {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      if (await evaluate(expression)) return;
      await sleep(100);
    }
    throw new Error(`timed out waiting for ${label}`);
  };
  const navigate = async (url = 'http://127.0.0.1:5173/') => {
    await page.send('Page.navigate', { url });
    await waitFor(`document.readyState === 'complete'`, 'document load');
  };
  const waitForBoard = async () => {
    await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'rendered board');
    await sleep(500);
  };
  const screenshot = async (name) => {
    const result = await page.send('Page.captureScreenshot', { format: 'png' });
    const file = path.join(outDir, name);
    writeFileSync(file, Buffer.from(result.data, 'base64'));
    return file;
  };
  const setViewport = async (width, height, mobile = false) => {
    await page.send('Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor: 1,
      mobile,
    });
    await sleep(150);
  };
  const clickAt = async (x, y) => {
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
  };
  const clickElement = async (expression, label) => {
    const rect = await evaluate(`(() => {
      const element = ${expression};
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    if (!rect) throw new Error(`${label} not found`);
    await clickAt(rect.x, rect.y);
  };
  const clickButton = async (text) => {
    const encoded = JSON.stringify(text);
    await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.trim() === ${encoded})`, `${text} button`);
  };
  const clearStorage = async () => evaluate(`localStorage.clear()`);
  const seedProject = async (mutate = null) => {
    const pattern = JSON.parse(readFileSync(path.join(repo, 'data', 'patterns', 'skirt.json'), 'utf8'));
    if (mutate) mutate(pattern);
    const envelope = {
      kind: 'daisy-project',
      version: 1,
      pattern,
      pointDeltas: { 'CB Waist': { x: 12, y: 8 } },
      activeProfileId: 'profile-default',
      units: 'metric',
      serverPatternId: null,
      updatedAt: new Date().toISOString(),
    };
    await evaluate(`localStorage.setItem('daisy:project-autosave:v1', ${JSON.stringify(JSON.stringify(envelope))})`);
  };

  // Signed-out library, drafting board, measurements, layers, and print panel.
  await setViewport(1440, 1000);
  await navigate();
  await clearStorage();
  await navigate();
  await waitForBoard();
  const evidence = [];
  evidence.push(await screenshot('01-board-library-signed-out.png'));

  // Measurement editing through the real form. Metric input remains display-only;
  // the profile and kernel continue to use canonical millimetres.
  await clickElement(`document.querySelector('input[aria-label="waist measurement"]')`, 'waist measurement input');
  await evaluate(`(() => {
    const input = document.querySelector('input[aria-label="waist measurement"]');
    input.value = '70 cm';
    input.blur();
  })()`);
  await sleep(600);
  const waistValue = await evaluate(`document.querySelector('input[aria-label="waist measurement"]')?.value`);
  if (waistValue !== '70.0 cm') throw new Error(`waist edit did not apply; saw ${waistValue}`);
  evidence.push(await screenshot('02-measurement-editing.png'));

  // Print export through the browser download path.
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
  evidence.push(await screenshot('03-print-export.png'));
  if (!pdfPath) throw new Error('browser did not download the exported PDF');
  const pdfBytes = readFileSync(pdfPath);
  if (pdfBytes.subarray(0, 5).toString('latin1') !== '%PDF-') throw new Error('downloaded file is not a PDF');
  const pdf = await PDFDocument.load(pdfBytes);
  if (pdf.getPageCount() !== 21) throw new Error(`expected 21 A4 tiles, got ${pdf.getPageCount()}`);

  // Alteration overlay restored through autosave, with alteration mode enabled.
  await clearStorage();
  await seedProject();
  await navigate();
  await waitForBoard();
  await clickElement(`[...document.querySelectorAll('label')].find((label) => label.textContent.includes('Alterations'))`, 'alterations toggle');
  await sleep(300);
  evidence.push(await screenshot('04-alteration-mode.png'));

  // Mobile-width layout with the setup drawer opened.
  await clearStorage();
  await setViewport(390, 844, true);
  await navigate();
  await waitForBoard();
  await clickButton('Setup');
  await sleep(300);
  evidence.push(await screenshot('05-mobile-layout.png'));

  // Controlled boot/error surface for malformed persisted pattern data.
  await setViewport(1440, 1000);
  await seedProject((pattern) => {
    const first = Object.keys(pattern.points)[0];
    pattern.points[first].x = 'unknownMeasurement +';
  });
  await navigate();
  await waitFor(`document.body.textContent.includes('Daisy could not start')`, 'boot error state');
  evidence.push(await screenshot('06-error-state.png'));
  await clearStorage();

  const summary = {
    capturedAt: new Date().toISOString(),
    screenshots: evidence.map((file) => ({ file: path.relative(repo, file), bytes: statSync(file).size })),
    browserDownloadedPdf: {
      file: path.relative(repo, pdfPath),
      bytes: pdfBytes.length,
      pages: pdf.getPageCount(),
    },
  };
  writeFileSync(path.join(outDir, 'capture-summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify(summary, null, 2));

  chrome.kill('SIGTERM');
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 8, retryDelay: 150 });
  } catch {
    // Chrome can hold profile locks briefly on Windows; evidence output is complete.
  }
}

main().catch((error) => {
  chrome.kill('SIGTERM');
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 8, retryDelay: 150 });
  } catch {
    // Best-effort cleanup only.
  }
  console.error(error);
  process.exit(1);
});
