// Windows-only, isolated Electron comparison. See README for the native sampler.
const { app, BrowserWindow } = require('electron');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const ts = require('typescript');

const root = path.resolve(__dirname, '../..');
const file = 'static/src/app/methods/ui/socket.ts';
const profile = fs.mkdtempSync(path.join(__dirname, 'profile-'));
app.setPath('userData', profile);
app.setPath('sessionData', profile);
const cases = {
  before: execFileSync('git', ['show', `fc4eacd4:${file}`], { cwd: root, encoding: 'utf8' }),
  after: fs.readFileSync(path.join(root, file), 'utf8')
};
const helper = fs.readFileSync(path.join(root, 'static/src/utils/discardResponseBody.ts'), 'utf8');
const results = {};
const windows = [];
const server = http.createServer((req, res) => {
  res.setHeader('Cache-Control', 'no-store');
  res.setHeader('Content-Security-Policy', "default-src 'none'; connect-src 'self'");
  if (req.url === '/') return res.writeHead(200, { 'Content-Type': 'text/html' }).end('<!doctype html><title>Test</title>');
  const row = results[req.headers['x-probe']];
  if (!row || req.url !== '/api/health' || !req.headers['x-connection-heartbeat']) return res.writeHead(404).end();
  const index = ++row.requests;
  const status = index >= 68 && index <= 71 ? 503 : 200;
  const body = JSON.stringify({ success: status === 200, backend: 'rust', server_time_ms: Date.now() });
  res.writeHead(status, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(body) }).end(body);
});

function count(pid) {
  const text = execFileSync('python', ['-B', path.join(__dirname, 'sample.py'), String(pid)], {
    windowsHide: true, encoding: 'utf8', timeout: 5000
  });
  const { processes: [row], limit, commit, available } = JSON.parse(text);
  assert(limit - commit > 4 && available > 2, 'Insufficient memory for comparison');
  assert(Number.isInteger(row.count2MiB) && row.skipped === 0, 'Incomplete section sample');
  return row.count2MiB;
}

// Compile the production modules unchanged. Supply only dependencies used by the heartbeat.
function compile(source) {
  return ts.transpileModule(source, { compilerOptions: {
    target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS
  } }).outputText;
}
async function measure([name, source]) {
  const win = new BrowserWindow({ show: false, paintWhenInitiallyHidden: false,
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false, partition: name } });
  windows.push(win);
  await win.loadURL(`http://127.0.0.1:${server.address().port}/`);
  const wc = win.webContents;
  const pid = wc.getOSProcessId();
  const row = results[name] = { requests: 0, start: count(pid) };
  await wc.executeJavaScript(`(() => {
    const helper = {}, exports = {};
    ((exports) => { ${compile(helper)} })(helper);
    const require = key => key === '@/utils/discardResponseBody' ? helper :
      key === './shared' ? { isConnectionDiagEnabled: () => false, connectionDiag() {} } : {};
    const fetch = (url, init) => window.fetch(url, { ...init, headers: { ...init.headers, 'X-Probe': '${name}' } });
    ${compile(source)}
    const host = { ...exports.socketMethods, isConnected: true };
    window.burst = async () => {
      for (let i = 0; i < 64; i++) {
        await host.checkConnectionHealth();
        if (host.connectionHeartbeatLastError) throw Error(host.connectionHeartbeatLastError);
      }
    };
    window.cadence = () => new Promise(resolve => {
      const check = host.checkConnectionHealth.bind(host), states = [];
      host.checkConnectionHealth = async () => {
        await check();
        states.push([host.connectionHeartbeatLastStatusCode, host.isConnected]);
        if (states.length === 9) { host.stopConnectionHeartbeat(); resolve({visibility: document.visibilityState, states}); }
      };
      host.startConnectionHeartbeat();
    });
  })()`);
  await wc.executeJavaScript('window.burst()');
  await delay(400);
  assert.equal(row.requests, 64);
  row.burst = count(pid);
  wc.debugger.attach('1.3');
  await wc.debugger.sendCommand('HeapProfiler.collectGarbage');
  wc.debugger.detach();
  await delay(450);
  row.afterGC = count(pid);
  Object.assign(row, await wc.executeJavaScript('window.cadence()'));
  await delay(450);
  row.final = count(pid);
}

async function run() {
  await app.whenReady();
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  await Promise.all(Object.entries(cases).map(measure));
  console.log(JSON.stringify({ electron: process.versions.electron, ...results }));
  for (const [name, row] of Object.entries(results)) {
    assert.equal(row.visibility, 'hidden');
    assert.equal(row.requests, 73);
    assert.deepEqual(row.states, [[200,true],[200,true],[200,true],[503,true],[503,true],[503,false],[503,false],[200,true],[200,true]]);
    assert.equal(row.burst - row.start, name === 'before' ? 64 : 0);
    assert.equal(row.afterGC, row.burst);
    assert.equal(row.final - row.afterGC, name === 'before' ? 9 : 0);
  }
}
setTimeout(() => app.exit(2), 100000);
run().then(() => { server.close(); app.exit(0); }, error => { console.error(error.stack); app.exit(1); });
