import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { spawn, spawnSync } from 'node:child_process';
import { generateKeyPairSync, randomUUID, sign as signData } from 'node:crypto';
import { tmpdir } from 'node:os';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(repo, 'target', 'n5-evidence');
mkdirSync(outDir, { recursive: true });

const oidcPort = 3991;
const apiPort = 3100;
const webPort = 5174;
const issuer = `http://127.0.0.1:${oidcPort}`;
const apiBase = `http://127.0.0.1:${apiPort}`;
const webBase = `http://127.0.0.1:${webPort}`;
const audience = 'daisy-evidence-api';
const clientId = 'daisy-evidence-client';
const adminSubject = 'admin-subject';
const authorSubject = 'author-subject';
const secondSubject = 'second-subject';

const databaseUrl = process.env.DAISY_EVIDENCE_DATABASE_URL
  ?? 'postgres://daisy:daisy_dev_password@127.0.0.1:55432/daisy_n5_evidence';

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function base64urlJson(value) {
  return Buffer.from(JSON.stringify(value)).toString('base64url');
}

const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
const publicJwk = publicKey.export({ format: 'jwk' });
publicJwk.kid = 'n5-evidence-key';
publicJwk.use = 'sig';
publicJwk.alg = 'RS256';

function signJwt(payload) {
  const header = base64urlJson({ alg: 'RS256', typ: 'JWT', kid: publicJwk.kid });
  const body = base64urlJson(payload);
  const input = `${header}.${body}`;
  const signature = signData('sha256', Buffer.from(input), privateKey).toString('base64url');
  return `${input}.${signature}`;
}

function accessToken(subject) {
  const now = Math.floor(Date.now() / 1000);
  return signJwt({
    iss: issuer,
    sub: subject,
    aud: audience,
    scope: 'openid profile email',
    iat: now,
    exp: now + 3600,
  });
}

async function readBody(request) {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  return Buffer.concat(chunks).toString('utf8');
}

function sendJson(response, status, value, extraHeaders = {}) {
  response.writeHead(status, {
    'content-type': 'application/json',
    'access-control-allow-origin': webBase,
    'access-control-allow-headers': 'authorization, content-type',
    'access-control-allow-methods': 'GET, POST, OPTIONS',
    ...extraHeaders,
  });
  response.end(JSON.stringify(value));
}

let currentSubject = authorSubject;
const authorizationCodes = new Map();
const oidcServer = http.createServer(async (request, response) => {
  const url = new URL(request.url ?? '/', issuer);
  if (request.method === 'OPTIONS') {
    sendJson(response, 200, {});
    return;
  }
  if (url.pathname === '/.well-known/openid-configuration') {
    sendJson(response, 200, {
      issuer,
      authorization_endpoint: `${issuer}/authorize`,
      token_endpoint: `${issuer}/token`,
      userinfo_endpoint: `${issuer}/userinfo`,
      jwks_uri: `${issuer}/jwks`,
      end_session_endpoint: `${issuer}/logout`,
      response_types_supported: ['code'],
      grant_types_supported: ['authorization_code'],
      subject_types_supported: ['public'],
      scopes_supported: ['openid', 'profile', 'email'],
      id_token_signing_alg_values_supported: ['RS256'],
      token_endpoint_auth_methods_supported: ['none'],
      code_challenge_methods_supported: ['S256'],
    });
    return;
  }
  if (url.pathname === '/jwks') {
    sendJson(response, 200, { keys: [publicJwk] });
    return;
  }
  if (url.pathname === '/control/subject' && request.method === 'POST') {
    const body = JSON.parse(await readBody(request));
    if (typeof body.subject !== 'string' || !body.subject) {
      sendJson(response, 400, { error: 'subject is required' });
      return;
    }
    currentSubject = body.subject;
    sendJson(response, 200, { subject: currentSubject });
    return;
  }
  if (url.pathname === '/authorize') {
    const redirectUri = url.searchParams.get('redirect_uri');
    const state = url.searchParams.get('state');
    const client = url.searchParams.get('client_id');
    if (!redirectUri || !state || client !== clientId) {
      sendJson(response, 400, { error: 'invalid authorize request' });
      return;
    }
    const code = randomUUID();
    appendFileSync(path.join(outDir, 'oidc.log'), `authorize subject=${currentSubject}
`);
    authorizationCodes.set(code, {
      subject: currentSubject,
      nonce: url.searchParams.get('nonce'),
      clientId: client,
    });
    const target = new URL(redirectUri);
    target.searchParams.set('code', code);
    target.searchParams.set('state', state);
    response.writeHead(302, { location: target.toString() });
    response.end();
    return;
  }
  if (url.pathname === '/token' && request.method === 'POST') {
    const rawBody = await readBody(request);
    const params = new URLSearchParams(rawBody);
    const code = params.get('code');
    appendFileSync(path.join(outDir, 'oidc.log'), `token keys=${[...params.keys()].sort().join(',')} codeKnown=${code ? authorizationCodes.has(code) : false} count=${authorizationCodes.size}
`);
    const stored = authorizationCodes.get(code);
    if (!stored) {
      sendJson(response, 400, { error: 'invalid_grant' });
      return;
    }
    authorizationCodes.delete(params.get('code'));
    const now = Math.floor(Date.now() / 1000);
    const idToken = signJwt({
      iss: issuer,
      sub: stored.subject,
      aud: stored.clientId,
      nonce: stored.nonce,
      name: `${stored.subject} fixture`,
      email: `${stored.subject}@example.test`,
      iat: now,
      exp: now + 3600,
    });
    sendJson(response, 200, {
      access_token: accessToken(stored.subject),
      id_token: idToken,
      token_type: 'Bearer',
      expires_in: 3600,
    });
    return;
  }
  if (url.pathname === '/userinfo') {
    const header = request.headers.authorization ?? '';
    const token = header.replace(/^Bearer /, '');
    const payload = JSON.parse(Buffer.from(token.split('.')[1] ?? '', 'base64url').toString('utf8'));
    sendJson(response, 200, {
      sub: payload.sub,
      name: `${payload.sub} fixture`,
      email: `${payload.sub}@example.test`,
    });
    return;
  }
  if (url.pathname === '/logout') {
    const target = url.searchParams.get('post_logout_redirect_uri') ?? webBase;
    response.writeHead(302, { location: target });
    response.end();
    return;
  }
  sendJson(response, 404, { error: 'not found' });
});

async function listen(server, port) {
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', resolve);
  });
}

async function waitForHttp(url, label, timeoutMs = 30000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const response = await fetch(url);
      if (response.ok) return;
    } catch {
      // Keep waiting.
    }
    await sleep(150);
  }
  throw new Error(`timed out waiting for ${label}`);
}

async function apiRequest(method, pathName, subject, body = undefined) {
  const response = await fetch(`${apiBase}${pathName}`, {
    method,
    headers: {
      authorization: `Bearer ${accessToken(subject)}`,
      ...(body === undefined ? {} : { 'content-type': 'application/json' }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) throw new Error(`${method} ${pathName} returned ${response.status}: ${await response.text()}`);
  return response.status === 204 ? null : response.json();
}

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

async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url} returned ${response.status}`);
  return response.json();
}

const processes = [];
let chrome = null;
let chromeProfile = null;

function spawnLogged(command, args, options, logName) {
  const child = spawn(command, args, { ...options, stdio: ['ignore', 'pipe', 'pipe'] });
  const logPath = path.join(outDir, logName);
  child.stdout.on('data', (chunk) => appendFileSync(logPath, chunk));
  child.stderr.on('data', (chunk) => appendFileSync(logPath, chunk));
  processes.push(child);
  return child;
}

function stopProcesses(includeChrome = false) {
  for (const child of processes.splice(0)) {
    if (!child.killed) child.kill('SIGTERM');
  }
  if (includeChrome && chrome && !chrome.killed) chrome.kill('SIGTERM');
}

async function main() {
  await listen(oidcServer, oidcPort);

  const build = spawnSync('cargo', ['build', '-p', 'daisy-server'], { cwd: repo, stdio: 'inherit' });
  if (build.status !== 0) throw new Error('cargo build -p daisy-server failed');
  const serverExe = path.join(repo, 'target', 'debug', process.platform === 'win32' ? 'daisy-server.exe' : 'daisy-server');
  spawnLogged(serverExe, [], {
    cwd: repo,
    env: {
      ...process.env,
      DAISY_DATABASE_URL: databaseUrl,
      DAISY_BIND_ADDR: `127.0.0.1:${apiPort}`,
      DAISY_OIDC_ISSUER: issuer,
      DAISY_OIDC_AUDIENCE: audience,
      DAISY_OIDC_JWKS_URL: `${issuer}/jwks`,
      DAISY_ADMIN_IDENTITIES: `${issuer}|${adminSubject}`,
      DAISY_CORS_ORIGINS: webBase,
      RUST_LOG: 'info',
    },
  }, 'backend.log');
  await waitForHttp(`${apiBase}/health`, 'Daisy backend');

  for (const script of ['scripts/build-kernel.mjs', 'scripts/sync-patterns.mjs']) {
    const result = spawnSync(process.execPath, [script], { cwd: root, stdio: 'inherit' });
    if (result.status !== 0) throw new Error(`${script} failed`);
  }
  spawnLogged(process.execPath, [
    path.join(root, 'node_modules', 'vite', 'bin', 'vite.js'),
    '--host', '127.0.0.1',
    '--port', String(webPort),
  ], {
    cwd: root,
    env: {
      ...process.env,
      VITE_API_BASE_URL: apiBase,
      VITE_OIDC_ISSUER: issuer,
      VITE_OIDC_CLIENT_ID: clientId,
      VITE_OIDC_AUDIENCE: audience,
      VITE_OIDC_SCOPE: 'openid profile email',
    },
  }, 'vite.log');
  await waitForHttp(webBase, 'Vite dev server');

  chromeProfile = mkdtempSync(path.join(tmpdir(), 'daisy-n5-chrome-'));
  chrome = spawn(chromePath, [
    '--headless=new',
    '--disable-gpu',
    '--no-first-run',
    '--no-default-browser-check',
    '--remote-debugging-port=9230',
    '--remote-allow-origins=*',
    `--user-data-dir=${chromeProfile}`,
    '--window-size=1440,1000',
    'about:blank',
  ], { stdio: 'ignore' });

  await waitForHttp('http://127.0.0.1:9230/json/version', 'Chrome DevTools endpoint');
  const version = await fetchJson('http://127.0.0.1:9230/json/version');
  const browser = await connect(version.webSocketDebuggerUrl);
  await browser.send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: outDir, eventsEnabled: true });
  const targets = await fetchJson('http://127.0.0.1:9230/json/list');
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
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.text ?? 'evaluation failed');
    return result.result?.value;
  };
  const waitFor = async (expression, label, timeoutMs = 20000) => {
    const start = Date.now();
    while (Date.now() - start < timeoutMs) {
      if (await evaluate(expression)) return;
      await sleep(120);
    }
    const url = await evaluate(`window.location.href`).catch(() => 'unavailable');
    const body = await evaluate(`document.body ? document.body.innerText.slice(0, 1200) : ''`).catch(() => '');
    throw new Error(`timed out waiting for ${label}; url=${url}; body=${body}`);
  };
  const navigate = async () => {
    await page.send('Page.navigate', { url: webBase });
    await waitFor(`document.readyState === 'complete'`, 'document load');
  };
  const screenshot = async (name) => {
    const result = await page.send('Page.captureScreenshot', { format: 'png' });
    const file = path.join(outDir, name);
    writeFileSync(file, Buffer.from(result.data, 'base64'));
    return file;
  };
  const scrollSelectorIntoView = async (selector) => {
    await evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      if (!element) return false;
      element.scrollIntoView({ block: 'center', inline: 'nearest' });
      return true;
    })()`);
    await sleep(250);
  };
  const clickAt = async (x, y) => {
    await page.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    await page.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await page.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
  };
  const buttonExpression = (text) => {
    const encoded = JSON.stringify(text);
    return `[...document.querySelectorAll('button')].find((button) => button.textContent.trim() === ${encoded})`;
  };
  const clickElement = async (expression, label) => {
    const rect = await evaluate(`(() => {
      const element = ${expression};
      if (!element) return null;
      element.scrollIntoView({ block: 'center', inline: 'center' });
      const rect = element.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    if (!rect) throw new Error(`${label} not found`);
    await clickAt(rect.x, rect.y);
  };
  const clickButton = async (text) => {
    await waitFor(`(() => {
      const button = ${buttonExpression(text)};
      return !!button && !button.disabled;
    })()`, `${text} button enabled`);
    await clickElement(buttonExpression(text), `${text} button`);
  };
  const itemButtonExpression = (itemSelector, itemText, buttonText) => `(() => {
    const item = [...document.querySelectorAll(${JSON.stringify(itemSelector)})]
      .find((candidate) => candidate.textContent.includes(${JSON.stringify(itemText)}));
    if (!item) return null;
    return [...item.querySelectorAll('button')]
      .find((button) => button.textContent.trim() === ${JSON.stringify(buttonText)}) ?? null;
  })()`;
  const clickItemButton = async (itemSelector, itemText, buttonText) => {
    const expression = itemButtonExpression(itemSelector, itemText, buttonText);
    await waitFor(`(() => {
      const button = ${expression};
      return !!button && !button.disabled;
    })()`, `${itemText} ${buttonText} button enabled`);
    await clickElement(expression, `${itemText} ${buttonText} button`);
  };
  const setInput = async (selector, value) => {
    await evaluate(`(() => {
      const input = document.querySelector(${JSON.stringify(selector)});
      if (!input) throw new Error('input not found');
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      setter.call(input, ${JSON.stringify(value)});
      input.dispatchEvent(new Event('input', { bubbles: true }));
      return true;
    })()`);
  };
  const clearBrowserStorage = async () => {
    await evaluate(`localStorage.clear(); sessionStorage.clear(); true`);
  };
  const setSubject = async (subject) => {
    const response = await fetch(`${issuer}/control/subject`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ subject }),
    });
    if (!response.ok) throw new Error(`subject control returned ${response.status}`);
  };
  const signInAs = async (subject) => {
    await setSubject(subject);
    await clearBrowserStorage();
    await navigate();
    await waitFor(`document.body.textContent.includes('Sign in')`, 'signed-out library');
    await clickButton('Sign in');
    try {
      await waitFor(`document.body.textContent.includes('Sign out')`, `${subject} sign-in`, 30000);
    } catch (error) {
      const url = await evaluate(`window.location.href`);
      const body = await evaluate(`document.body.innerText.slice(0, 1200)`);
      throw new Error(`${error.message}; url=${url}; body=${body}`);
    }
    await waitFor(`document.body.textContent.includes('Library')`, 'library after sign-in');
    await sleep(500);
  };
  const setViewport = async (width, height, mobile = false) => {
    await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile });
    await sleep(250);
  };

  const evidence = [];
  await setViewport(1440, 1000);
  await navigate();
  await signInAs(authorSubject);
  await clickButton('Save private copy');
  await waitFor(`document.body.textContent.includes('Private copy saved')`, 'private copy save');
  await clickItemButton('.library-item', 'Basic skirt block', 'Submit');
  await waitFor(`document.body.textContent.includes('Submitted for administrator review')`, 'submission pending state');
  await scrollSelectorIntoView('.library-list');
  evidence.push(await screenshot('01-author-submission-pending.png'));

  await signInAs(adminSubject);
  await waitFor(`document.body.textContent.includes('Administrator review')`, 'administrator review queue');
  await scrollSelectorIntoView('.admin-queues');
  evidence.push(await screenshot('02-admin-submission-queue.png'));
  await clickItemButton('.review-item', 'Basic skirt block', 'Approve');
  await waitFor(`document.body.textContent.includes('Submission approved into the canonical library')`, 'submission approval');
  await waitFor(`document.body.textContent.includes('Canonical library')`, 'canonical library after approval');
  await scrollSelectorIntoView('.library-list');
  evidence.push(await screenshot('03-approved-canonical-library.png'));

  const patterns = await apiRequest('GET', '/patterns', authorSubject);
  const canonical = patterns.find((pattern) => pattern.ownerUserId === null && pattern.status === 'approved');
  if (!canonical) throw new Error('approved canonical pattern not found through the API');
  await apiRequest('PUT', `/patterns/${canonical.id}/delta`, secondSubject, {
    pointDeltas: { 'CB Waist': { x: 12, y: 8 } },
  });

  await signInAs(secondSubject);
  await waitFor(`document.body.textContent.includes('Canonical library')`, 'second-user canonical browsing');
  await clickItemButton('.library-item', 'Basic skirt block', 'Open');
  await waitFor(`document.body.textContent.includes('1 altered point')`, 'canonical overlay applied');
  await waitFor(`document.body.textContent.includes('overlay saved')`, 'saved overlay state');
  await scrollSelectorIntoView('.canonical-workflow');
  evidence.push(await screenshot('04-second-user-canonical-overlay.png'));

  await setInput('input.project-name-input', 'Community fit skirt');
  await sleep(400);
  await clickButton('Propose construction edit');
  await waitFor(`document.body.textContent.includes('Edit proposal sent for administrator review')`, 'proposal creation');
  await scrollSelectorIntoView('.canonical-workflow');
  evidence.push(await screenshot('05-edit-proposal-created.png'));

  await signInAs(adminSubject);
  await waitFor(`document.body.textContent.includes('Edit proposals')`, 'proposal queue');
  await waitFor(`document.body.textContent.includes('Community fit skirt')`, 'queued proposal payload');
  await scrollSelectorIntoView('.admin-queues');
  evidence.push(await screenshot('06-admin-proposal-review.png'));
  await clickItemButton('.review-item', 'Community fit skirt', 'Approve');
  await waitFor(`document.body.textContent.includes('Edit proposal applied verbatim')`, 'proposal approval');

  await signInAs(secondSubject);
  await clickItemButton('.library-item', 'Community fit skirt', 'Open');
  await waitFor(`document.body.textContent.includes('canonical pattern changed')`, 'stale overlay warning');
  await scrollSelectorIntoView('.canonical-workflow');
  evidence.push(await screenshot('07-stale-overlay-warning.png'));
  await clickButton('Rebase alterations');
  await waitFor(`document.body.textContent.includes('Alterations rebased onto the current canonical pattern')`, 'explicit overlay rebase');
  await scrollSelectorIntoView('.canonical-workflow');
  evidence.push(await screenshot('08-overlay-rebased.png'));

  await setViewport(390, 844, true);
  await navigate();
  await waitFor(`document.body.textContent.includes('Sign out')`, 'mobile signed-in reload');
  await clickButton('Details');
  await sleep(400);
  evidence.push(await screenshot('09-sharing-mobile-layout.png'));

  await setViewport(1440, 1000);
  await waitFor(`document.body.textContent.includes('Canonical library')`, 'desktop canonical library before controlled error');
  await clickItemButton('.library-item', 'Community fit skirt', 'Open');
  await waitFor(`document.body.textContent.includes('overlay saved')`, 'canonical workflow restored before controlled error');
  stopProcesses();
  await sleep(500);
  await clickButton('Save alteration overlay');
  await waitFor(`document.body.textContent.includes('Failed to fetch') || document.body.textContent.includes('Network') || document.body.textContent.includes('fetch')`, 'controlled backend error');
  await scrollSelectorIntoView('.error-text');
  evidence.push(await screenshot('10-controlled-error-state.png'));

  const summary = {
    capturedAt: new Date().toISOString(),
    syntheticUsers: [authorSubject, adminSubject, secondSubject],
    canonicalPatternId: canonical.id,
    screenshots: evidence.map((file) => ({ file: path.relative(repo, file), bytes: statSync(file).size })),
  };
  writeFileSync(path.join(outDir, 'capture-summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify(summary, null, 2));
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => {
  stopProcesses(true);
  oidcServer.close();
  if (chromeProfile) {
    try {
      rmSync(chromeProfile, { recursive: true, force: true, maxRetries: 8, retryDelay: 150 });
    } catch {
      // Chrome can hold profile locks briefly on Windows.
    }
  }
});
