// #34 fabric-rendering browser evidence capture. Drives the real client in
// headless Chrome through CDP: fast-preview fallback honesty, accurate-mode
// procedural weave in two families, family switching without re-drape
// (live cache-separation evidence), and the solid-color fallback. Synthetic
// fixture data only. Requires the dev server on http://localhost:5173.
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
    : process.platform === 'darwin'
      ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
      : 'google-chrome'
);
if (!existsSync(chromePath) && process.platform === 'win32') {
  throw new Error(`Chrome not found at ${chromePath}; set CHROME_PATH`);
}

const port = 9337;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-n34-chrome-'));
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
// NOTE: no --disable-gpu here — the weave shader evidence should exercise a
// real rasterizer path; headless SwiftShader still supports WebGL2 fully.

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
  void version;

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

  const log = { captures: [], states: [] };
  const recordState = async (label) => {
    const status = await evaluate(`document.querySelector('.preview3d-status')?.textContent ?? ''`);
    log.states.push({ label, status, at: new Date().toISOString() });
  };

  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`location.href.includes('5173') && document.readyState === 'complete'`, 'first navigation');
  await waitFor(`!!document.querySelector('canvas')`, 'first board render', 30000);
  await evaluate(`localStorage.clear()`);
  await page.send('Page.navigate', { url: 'http://localhost:5173/' });
  await waitFor(`!!document.querySelector('canvas') && document.body.textContent.includes('Measurements')`, 'rendered board');
  await sleep(600);

  // Fast preview: weave enabled by default, but the geometric preview has no
  // UVs — the status line must declare the solid-color fallback honestly.
  await clickButton('3D Preview');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Approximate geometric preview')`, 'fast preview ready');
  await waitFor(`!!document.querySelector('.viewer3d-host canvas')`, 'viewer canvas');
  await sleep(1200);
  const fastStatus = await evaluate(`document.querySelector('.preview3d-status')?.textContent ?? ''`);
  log.fastPreviewFallbackDeclared = fastStatus.includes('solid color');
  await recordState('fast-preview-weave-fallback');
  log.captures.push(await screenshot('01-fast-preview-solid-fallback.png'));

  // Accurate drape with default plain weave.
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Accurate drape complete')`, 'accurate complete', 300000);
  await sleep(1200);
  await recordState('accurate-plain-weave');
  log.captures.push(await screenshot('02-accurate-plain-weave.png'));

  // Zoom in before the family comparisons: real-scale thread structure only
  // resolves at close zoom (exactly like fabric photography), so the weave
  // family evidence is captured where the pattern is resolvable.
  const zoomRect = await evaluate(`(() => {
    const canvas = document.querySelector('.viewer3d-host canvas');
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  if (zoomRect) {
    for (let i = 0; i < 34; i++) {
      await page.send('Input.dispatchMouseEvent', {
        type: 'mouseWheel', x: zoomRect.x, y: zoomRect.y, deltaX: 0, deltaY: -120,
      });
      await sleep(60);
    }
    await sleep(800);
  }
  log.captures.push(await screenshot('02b-plain-weave-closeup.png'));

  // Family switch to twill: visual-only, so no re-drape happens — the status
  // line keeps showing the completed result. This is live cache-separation
  // evidence: the physics cache is untouched by visual settings.
  await evaluate(`(() => {
    const select = document.querySelector('select[aria-label="Weave family"]');
    if (!select) throw new Error('weave family select missing');
    const setter = Object.getOwnPropertyDescriptor(window.HTMLSelectElement.prototype, 'value').set;
    setter.call(select, 'twill');
    select.dispatchEvent(new Event('change', { bubbles: true }));
    return select.value;
  })()`);
  await sleep(900);
  const statusAfterTwill = await evaluate(`document.querySelector('.preview3d-status')?.textContent ?? ''`);
  log.twillSwitchKeepsAccurateResult = statusAfterTwill.includes('Accurate drape complete');
  await recordState('accurate-twill-weave-no-redrape');
  log.captures.push(await screenshot('03-accurate-twill-weave.png'));

  // Satin family for the third weave visual.
  await evaluate(`(() => {
    const select = document.querySelector('select[aria-label="Weave family"]');
    const setter = Object.getOwnPropertyDescriptor(window.HTMLSelectElement.prototype, 'value').set;
    setter.call(select, 'satin');
    select.dispatchEvent(new Event('change', { bubbles: true }));
    return select.value;
  })()`);
  await sleep(900);
  log.captures.push(await screenshot('04-accurate-satin-weave.png'));

  log.captures.push(await screenshot('05-satin-weave-closeup.png'));

  // Fallback case on the accurate mesh: disabling weave detail renders solid
  // color with no shader dependency at all.
  await clickElement(`[...document.querySelectorAll('input[type="checkbox"]')].find((input) => input.parentElement?.textContent?.includes('Weave detail'))`, 'weave detail checkbox');
  await sleep(900);
  await recordState('accurate-weave-disabled-fallback');
  log.captures.push(await screenshot('06-accurate-weave-disabled-solid.png'));

  writeFileSync(path.join(outDir, 'capture-log.json'), JSON.stringify(log, null, 2));
  console.log(JSON.stringify({
    captures: log.captures.length,
    fastFallbackDeclared: log.fastPreviewFallbackDeclared,
    twillSwitchKeepsAccurateResult: log.twillSwitchKeepsAccurateResult,
  }, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  chrome.kill();
});
