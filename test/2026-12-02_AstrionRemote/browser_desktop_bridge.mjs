// Start a real Rust Host with the production Electron browser controller and an isolated profile.
import { app, BaseWindow, WebContentsView } from 'electron';
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { NativeBrowser, setBrowserDataRoot } from '../../desktop-electron/src/browser/index.js';
import { handleBrowserRequest, setActiveBrowser, setBrowserToken } from '../../desktop-electron/src/browser/ai/endpoint.js';

const data = process.env.DATA_DIR;
const token = randomBytes(32).toString('hex');
const isolatedProfile = path.join(data, 'electron-browser-fixture');
fs.mkdirSync(isolatedProfile, { recursive: true });
app.setPath('userData', isolatedProfile);
app.setPath('sessionData', isolatedProfile);
app.commandLine.appendSwitch('password-store', 'basic');
app.commandLine.appendSwitch('disable-background-networking');
setBrowserDataRoot(path.join(data, 'browser-fixture'));
app.whenReady().then(async () => {
const win = new BaseWindow({ show: false, width: 1100, height: 660 });
const view = new WebContentsView();
win.contentView.addChildView(view);
view.setBounds({ x: 0, y: 0, width: 1100, height: 660 });
let browser;
const server = http.createServer(async (request, response) => {
  if (request.url === '/download') {
    const body = Buffer.from('Remote HTTP download\n');
    response.writeHead(200, { 'Content-Type': 'text/plain',
      'Content-Disposition': 'attachment; filename="remote-http.txt"', 'Content-Length': body.length });
    response.end(body);
    return;
  }
  if (request.url === '/fixture') {
    response.setHeader('Content-Type', 'text/html; charset=utf-8');
    response.end(`<!doctype html><title>Remote Desktop Browser Fixture</title>
      <h1>Browser on target B</h1><p id="size"></p><p id="result">Waiting for click</p><p id="session"></p><p id="host-session"></p>
      <button onclick="document.cookie='remote_probe=present'; document.querySelector('#result').textContent='Target button clicked'; cookieState()">Target fixture button</button>
      <label>Fixture username <input autocomplete="username"></label>
      <label>Fixture password <input type="password" autocomplete="current-password"></label>
      <p id="login-state">Password empty</p>
      <script>document.querySelector('input[type=password]').addEventListener('input', event => {
        document.querySelector('#login-state').textContent = event.target.value.length ? 'Password filled' : 'Password empty';
      });</script>
      <button onclick="if (confirm('Target confirmation')) document.querySelector('#result').textContent='Target confirmation accepted'">Target fixture dialog</button>
      <script>const cookieState = () => { document.querySelector('#session').textContent = document.cookie.includes('remote_probe=present') ? 'Session cookie present' : 'Session cookie absent'; }; cookieState(); document.querySelector('#host-session').textContent = document.cookie.includes('host_fixture=present') ? 'Target host cookie present' : 'Target host cookie absent'; const report = () => {document.querySelector('#size').textContent = 'Viewport ' + innerWidth + ' × ' + innerHeight;}; addEventListener('resize', report); report();</script>`);
    return;
  }
  if (!request.url?.startsWith('/browser/')) {
    response.writeHead(404).end();
    return;
  }
  try {
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const payload = JSON.parse(Buffer.concat(chunks));
    const [status, value] = await handleBrowserRequest(request.url, request.headers, payload);
    if (request.url === '/browser/release' && status === 200 && value.success) {
      fs.writeFileSync(path.join(data, 'browser-fixture-released'), String(browser.tabs.size));
    }
    response.writeHead(status, { 'Content-Type': 'application/json' }).end(JSON.stringify(value));
  } catch (error) {
    response.writeHead(500).end(String(error.message));
  }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const port = server.address().port;
const origin = `http://127.0.0.1:${port}`;
const entry = process.argv.indexOf(fileURLToPath(import.meta.url));
if (entry < 0) throw new Error('Missing Electron fixture entry in argv');
const [binary, ...args] = process.argv.slice(entry + 1);
const hostPort = args[args.indexOf('--port') + 1];
browser = new NativeBrowser(win, `http://127.0.0.1:${hostPort}`);
browser.addViewHost(view);
browser.credentials.vault = () => ({ matches: requested => requested === origin
  ? [{ username: 'remote-fixture-account', password: 'SyntheticFixtureSecret', origin }] : [] });
await browser.ensureProfile('host').session.cookies.set({ url: origin, name: 'host_fixture', value: 'present' });
setActiveBrowser(browser);
setBrowserToken(token);
fs.writeFileSync(path.join(data, 'browser-fixture-url'), `${origin}/fixture`);
const host = spawn(binary, args, {
  env: { ...process.env, ASTRION_DESKTOP_VERSION: 'fixture', ASTRION_DESKTOP_BROWSER_TOKEN_FD: '3', ASTRION_DESKTOP_BRIDGE_PORT: String(port) },
  stdio: ['pipe', 'inherit', 'inherit', 'pipe']
});
host.stdio[3].end(`${token}\n`);
process.stdin.on('end', () => host.stdin.end());
process.stdin.resume();
process.on('SIGTERM', () => host.kill());
host.on('exit', code => {
  browser.dispose();
  server.close();
  app.exit(code ?? 1);
});
host.on('error', error => { console.error(error.message); app.exit(1); });
}).catch(error => { console.error(error); app.exit(1); });
