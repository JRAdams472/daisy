import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'docs', 'evidence', 'n10-client');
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

const port = 9333;
const profile = mkdtempSync(path.join(tmpdir(), 'daisy-n10-chrome-'));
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
  const statusText = () => evaluate(`document.querySelector('.preview3d-status')?.textContent ?? ''`);

  const log = { captures: [], states: [] };
  const recordState = async (label) => {
    const status = await statusText();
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

  // 2D board regression: unchanged drafting surface with the view toggle.
  await clickButton('2D Board');
  await sleep(300);
  log.captures.push(await screenshot('01-board-2d-regression.png'));

  // Fast geometric preview.
  await clickButton('3D Preview');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Approximate geometric preview')`, 'fast preview ready');
  await waitFor(`!!document.querySelector('.viewer3d-host canvas')`, 'viewer canvas');
  await sleep(1200);
  await recordState('fast-preview');
  log.captures.push(await screenshot('02-fast-preview.png'));

  // Accurate drape: explicit action, progress, then completion.
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('in progress')`, 'accurate started');
  // Capture mid-run during the settle stage.
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').match(/step (2[4-9][0-9]|[3-9][0-9][0-9]) of/)`, 'mid-run progress', 30000);
  await recordState('accurate-progress');
  log.captures.push(await screenshot('03-accurate-in-progress.png'));

  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Accurate drape complete')`, 'accurate complete', 120000);
  await sleep(1000);
  await recordState('accurate-complete');
  log.captures.push(await screenshot('04-accurate-complete-diagnostics.png'));

  // Diagnostics content evidence.
  log.diagnostics = await evaluate(`document.querySelector('.preview3d-diagnostics')?.textContent ?? ''`);

  // Cache hit: repeating the action completes instantly with the cached label.
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('cached result')`, 'cache hit', 10000);
  await recordState('accurate-cache-hit');
  log.captures.push(await screenshot('05-accurate-cache-hit.png'));

  // Stale invalidation: editing the pattern discards the accurate result.
  await evaluate(`(() => {
    const input = document.querySelector('.project-name-input');
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
    setter.call(input, 'Basic skirt block staleness probe');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
  await sleep(700);
  await recordState('after-edit-stale-invalidation');
  log.captures.push(await screenshot('06-stale-invalidation.png'));

  // Cancellation: fresh job, cancel mid-run.
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('in progress')`, 'second run started');
  await sleep(2500);
  await clickButton('Cancel');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('cancelled')`, 'cancellation', 10000);
  await recordState('accurate-cancelled');
  log.captures.push(await screenshot('07-accurate-cancelled.png'));

  // Self-collision control evidence (#65): the toggle states the
  // thickness-envelope caveat, and the accurate run with self-collision
  // enabled surfaces activation/crossing diagnostics. Captured on the skirt
  // at size12 — the configuration validated end-to-end in the kernel.
  await clickElement(
    `[...document.querySelectorAll('.preview3d-toolbar label')].find((label) => label.textContent.trim() === 'Self-collision')?.querySelector('input')`,
    'Self-collision toggle',
  );
  await waitFor(`document.body.textContent.includes('viable envelope')`, 'thickness-envelope caveat', 10000);
  await recordState('sc-toggle-caveat');
  log.captures.push(await screenshot('11-sc-toggle-caveat.png'));

  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('in progress')`, 'sc accurate started');
  await waitFor(
    `(document.querySelector('.preview3d-status')?.textContent ?? '').match(/Accurate drape (complete|did not reach equilibrium|failed)/)`,
    'sc accurate terminal state',
    300000,
  );
  await sleep(1200);
  await recordState('sc-accurate-terminal');
  log.captures.push(await screenshot('12-sc-accurate-diagnostics.png'));
  log.scDiagnostics = await evaluate(`document.querySelector('.preview3d-diagnostics')?.textContent ?? ''`);

  // Restore the default-off state: the bodice accurate evidence below is the
  // non-self-collision contract, and the toggle is part of job identity.
  await clickElement(
    `[...document.querySelectorAll('.preview3d-toolbar label')].find((label) => label.textContent.trim() === 'Self-collision')?.querySelector('input')`,
    'Self-collision toggle',
  );
  await waitFor(`!document.body.textContent.includes('viable envelope')`, 'caveat hidden after toggle off', 10000);

  // Bodice fast preview through the starter-pattern flow, captured before any
  // measurement edits so the shared profile still holds size12 defaults.
  // Gate on the pattern name: the fast-preview status text is identical
  // across patterns and cannot witness the regeneration.
  await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.includes('Bodice block'))`, 'bodice starter');
  await waitFor(`(document.querySelector('input[aria-label="Pattern name"]')?.value ?? '').includes('bodice')`, 'bodice pattern loaded', 15000);
  await sleep(4000);
  log.captures.push(await screenshot('09-fast-preview-bodice.png'));

  // Accurate-mode evidence for the bodice (acceptance bullet 9 asks for
  // fast and accurate modes covering at least one bodice and one skirt).
  await clickButton('Run accurate drape');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('in progress')`, 'bodice accurate started');
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Accurate drape complete')`, 'bodice accurate complete', 180000);
  // Diagnostics render in an always-open disclosure; no interaction needed.
  await sleep(1200);
  log.captures.push(await screenshot('10-accurate-complete-bodice.png'));
  // Return to the skirt for the large24 measurement evidence.
  await clickElement(`[...document.querySelectorAll('button')].find((button) => button.textContent.includes('Skirt block'))`, 'skirt starter');
  await waitFor(`(document.querySelector('input[aria-label="Pattern name"]')?.value ?? '').includes('skirt')`, 'skirt pattern reloaded', 15000);
  await sleep(2000);

  // large24 fast preview: measurement-profile changes regenerate the fast
  // preview through the real profile-editing flow (synthetic fixture values
  // matching the kernel test fixtures).
  const setMeasurement = async (key, valueCm) => {
    await evaluate(`(() => {
      const input = document.querySelector('input[aria-label="${key} measurement"]');
      if (!input) return false;
      const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
      setter.call(input, ${JSON.stringify('')});
      setter.call(input, '${valueCm} cm');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      input.blur();
      return true;
    })()`);
  };
  void setMeasurement;
  const setMeasurementNative = async (key, valueCm) => {
    const ok = await evaluate(`(() => {
      const input = document.querySelector('input[aria-label="${key} measurement"]');
      if (!input) return false;
      // Uncontrolled inputs commit on Enter/blur: set the text, then focus
      // and blur for real so React's onBlur handler applies the value.
      input.focus();
      const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
      setter.call(input, '${valueCm} cm');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      input.blur();
      return true;
    })()`);
    if (!ok) throw new Error(`measurement input for ${key} not found`);
    await sleep(350);
  };
  await setMeasurementNative('waist', 112);
  await setMeasurementNative('hip', 134);
  await setMeasurementNative('hipDepth', 22);
  await setMeasurementNative('skirtLength', 62);
  await sleep(1500);
  await waitFor(`(document.querySelector('.preview3d-status')?.textContent ?? '').includes('Approximate geometric preview')`, 'large24 fast preview');
  await sleep(900);
  log.captures.push(await screenshot('08-fast-preview-skirt-large24.png'));

  // Keyboard accessibility evidence: tab order reaches all preview controls.
  log.keyboardContracts = await evaluate(`(() => {
    const buttons = [...document.querySelectorAll('.preview3d-toolbar button')].map((b) => ({
      label: b.textContent.trim(),
      focusable: b.tabIndex >= 0,
    }));
    const canvas = document.querySelector('.viewer3d-host canvas');
    return {
      toolbarButtons: buttons,
      canvasTabIndex: canvas ? canvas.tabIndex : null,
      statusLiveRegion: !!document.querySelector('.preview3d-status[role="status"]'),
      progressbar: !!document.querySelector('progress'),
    };
  })()`);

  writeFileSync(path.join(outDir, 'capture-log.json'), JSON.stringify(log, null, 2));
  console.log('N10 evidence captures written to', outDir);
  console.log(JSON.stringify(log.states, null, 2));
}

main()
  .catch((error) => {
    console.error(error);
    process.exitCode = 1;
  })
  .finally(() => {
    chrome.kill();
  });
