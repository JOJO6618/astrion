// Run: node test/2026-12-26_LinuxBrowserRuntime/actions.mjs /absolute/path/to/chromium
// Real Chromium, loopback fixture only. Password vault / saved login are tested separately.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import readline from 'node:readline';

const chrome = process.argv[2];
if (!chrome || !path.isAbsolute(chrome))
  throw new Error('Pass the absolute Chromium executable path as argv[2]');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const tmp = await mkdtemp(path.join(tmpdir(), 'astrion-linux-browser-test-'));
const downloadDir = path.join(tmp, 'downloads');
await mkdir(downloadDir);
const upload = path.join(tmp, 'upload.txt');
await writeFile(upload, 'fixture upload');
const html = `<!doctype html><html><head><title>Fixture Alpha</title></head><body>
<h1>Fixture Alpha</h1><label>Text field <input id="text"></label>
<label>Batch field <input id="batch"></label><label>Check field <input id="check" type="checkbox"></label>
<label>Choice field <select id="choice"><option value="a">Alpha choice</option><option value="b">Beta choice</option></select></label>
<label>Upload field <input id="upload" type="file"></label>
<button id="click">Click action</button><button id="hover">Hover action</button>
<button id="dialog">Dialog action</button><button id="fetch">Fetch action</button>
<div id="drag" draggable="true" role="button" aria-label="Drag source">Drag source</div>
<div id="drop" role="button" aria-label="Drop target" style="height:80px;width:200px;border:1px solid">Drop target</div>
<a href="/download" download>Download file</a><a href="/second">Second page</a>
<div id="status" aria-live="polite">Ready state</div><div style="height:1800px">Scroll region</div>
<script>
const status=document.querySelector('#status');
document.querySelector('#click').onclick=()=>status.textContent='Clicked fixture';
document.querySelector('#hover').onmouseover=()=>status.textContent='Hovered fixture';
document.querySelector('#dialog').onclick=()=>{status.textContent='Dialog answer '+prompt('Fixture prompt','default')};
document.querySelector('#fetch').onclick=()=>fetch('/api/data').then(r=>r.text()).then(t=>status.textContent=t);
document.querySelector('#drag').ondragstart=e=>e.dataTransfer.setData('text/plain','drag fixture');
document.querySelector('#drop').ondragover=e=>e.preventDefault();
document.querySelector('#drop').ondrop=e=>{e.preventDefault();status.textContent='Dropped '+e.dataTransfer.getData('text/plain')};
document.querySelector('#upload').onchange=e=>status.textContent='Uploaded '+e.target.files[0]?.name;
console.log('fixture console message');
</script></body></html>`;
const server = createServer((req, res) => {
  if (req.url === '/download') {
    res.writeHead(200, {
      'Content-Type': 'text/plain',
      'Content-Disposition': 'attachment; filename="fixture.txt"'
    });
    res.end('fixture download');
  } else if (req.url === '/api/data') {
    res.writeHead(200, { 'Content-Type': 'text/plain' });
    res.end('fixture network response');
  } else {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(req.url === '/second' ? '<title>Fixture Second</title><h1>Fixture Second</h1>' : html);
  }
});
await new Promise((resolve, reject) => {
  server.once('error', reject);
  server.listen(0, '127.0.0.1', resolve);
});
const url = `http://127.0.0.1:${server.address().port}/`;
// Reserve a different local host port to exercise the runtime's host-port protection.
const host = createServer((_req, res) => res.end('must not load'));
await new Promise((resolve, reject) => {
  host.once('error', reject);
  host.listen(0, '127.0.0.1', resolve);
});
const child = spawn(
  process.execPath,
  [
    path.join(root, 'browser-runtime/linux/main.mjs'),
    chrome,
    path.join(tmp, 'profile'),
    path.join(tmp, 'missing-vault.sock'),
    String(host.address().port)
  ],
  { stdio: ['pipe', 'pipe', 'pipe'] }
);
let stderr = '',
  serial = 0,
  exited = false;
const pending = new Map();
child.stderr.on('data', (data) => {
  stderr = (stderr + data.toString()).slice(-4000);
});
child.on('error', (error) => {
  for (const { reject, timer } of pending.values()) {
    clearTimeout(timer);
    reject(error);
  }
  pending.clear();
});
child.on('exit', (code, signal) => {
  exited = true;
  for (const { reject, timer } of pending.values()) {
    clearTimeout(timer);
    reject(new Error(`runtime exited (${code ?? signal})`));
  }
  pending.clear();
});
readline.createInterface({ input: child.stdout }).on('line', (line) => {
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  const entry = pending.get(String(message.id));
  if (!entry) return;
  pending.delete(String(message.id));
  clearTimeout(entry.timer);
  entry.resolve(message.result);
});
function send(operation, payload) {
  const id = String(++serial);
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error(`${operation} response timed out`));
    }, 45000);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ id, operation, payload }) + '\n', (error) => {
      if (error) {
        clearTimeout(timer);
        pending.delete(id);
        reject(error);
      }
    });
  });
}
const identity = { username: 'host', workspace_id: 'demo', conversation_id: 'conv_demo' };
const other = { ...identity, conversation_id: 'conv_other' };
let callSerial = 0;
function call(op, args = {}, extra = {}, who = identity, id = `call-${++callSerial}`) {
  return send('call', {
    call_id: id,
    identity: who,
    op,
    args,
    any_site: true,
    epoch: 1,
    allow_downloads: true,
    download_dir: downloadDir,
    readable_paths: [upload],
    ...extra
  });
}
async function ok(op, args = {}, extra = {}, who = identity) {
  const result = await call(op, args, extra, who);
  assert.equal(result?.success, true, `${op}: ${result?.code || ''} ${result?.error || ''}`);
  return result;
}
async function ref(label) {
  const result = await ok('snapshot');
  const text = result.snapshot?.text || result.snapshot?.content || '';
  const line = text
    .split('\n')
    .find((line) => line.includes(label) && /\[ref=(?:f\d+)?e\d+\]/.test(line));
  assert.ok(line, `snapshot missing ref for ${label}: ${text.slice(0, 1500)}`);
  return line.match(/\[ref=((?:f\d+)?e\d+)\]/)[1];
}
async function element(label) {
  return { target: await ref(label), element: label };
}
async function value(fn) {
  return (await ok('evaluate', { function: fn })).result;
}
const results = [];
async function test(name, fn) {
  try {
    await fn();
    results.push([name, true]);
    console.log(`PASS ${name}`);
  } catch (error) {
    results.push([name, false]);
    console.error(`FAIL ${name}: ${error.message}`);
  }
}
try {
  await test('navigate + snapshot + find + site', async () => {
    await ok('navigate', { url });
    const r = await ok('snapshot');
    assert.match(JSON.stringify(r.snapshot), /Fixture Alpha/);
    const found = await ok('find', { text: 'Fixture Alpha' });
    assert.ok(found.total > 0);
    const site = await ok('site');
    assert.equal(site.url, url);
    assert.ok(site.site);
  });
  await test('type + press_key + fill_form + select_option', async () => {
    await ok('type', { ...(await element('Text field')), text: 'hello' });
    await ok('press_key', { key: 'End' });
    await ok('fill_form', {
      fields: [
        { ...(await element('Batch field')), type: 'textbox', value: 'batch' },
        { ...(await element('Check field')), type: 'checkbox', value: 'true' }
      ]
    });
    await ok('select_option', { ...(await element('Choice field')), values: ['b'] });
    const state = await value(
      "() => JSON.stringify([document.querySelector('#text').value,document.querySelector('#batch').value,document.querySelector('#check').checked,document.querySelector('#choice').value])"
    );
    assert.deepEqual(JSON.parse(state), ['hello', 'batch', true, 'b']);
  });
  await test('click + hover', async () => {
    await ok('click', await element('Click action'));
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Clicked fixture/
    );
    await ok('hover', await element('Hover action'));
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Hovered fixture/
    );
  });
  await test('drag + drop', async () => {
    await ok('drag', {
      start_target: await ref('Drag source'),
      start_element: 'Drag source',
      end_target: await ref('Drop target'),
      end_element: 'Drop target'
    });
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Dropped drag fixture/
    );
    await ok('drop', {
      ...(await element('Drop target')),
      data: { 'text/plain': 'synthetic fixture' }
    });
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Dropped synthetic fixture/
    );
  });
  await test('file_upload', async () => {
    await ok('file_upload', { target: await ref('Upload field'), paths: [upload] });
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Uploaded upload.txt/
    );
    const denied = await call(
      'file_upload',
      { target: await ref('Upload field'), paths: [upload] },
      { readable_paths: [] }
    );
    assert.equal(denied.success, false);
    assert.equal(denied.code, 'path_not_allowed');
  });
  await test('dialog', async () => {
    const clicked = await ok('click', await element('Dialog action'));
    assert.equal(clicked.dialog?.type, 'prompt');
    await ok('handle_dialog', { accept: true, prompt_text: 'fixture answer' });
    assert.match(
      await value("() => document.querySelector('#status').textContent"),
      /Dialog answer fixture answer/
    );
  });
  await test('wait_for + scroll + screenshot + emulate_media', async () => {
    await ok('wait_for', { text: 'Dialog answer fixture answer', timeout: 3 });
    await ok('scroll', { direction: 'down', amount: 500 });
    assert.ok(Number(await value('() => window.scrollY')) > 0);
    const shot = await ok('take_screenshot');
    assert.ok(
      Buffer.from(shot.image_base64, 'base64')
        .subarray(0, 8)
        .equals(Buffer.from('89504e470d0a1a0a', 'hex'))
    );
    await ok('emulate_media', { color_scheme: 'dark', media: 'print' });
    assert.equal(
      await value(
        "() => String(matchMedia('(prefers-color-scheme: dark)').matches && matchMedia('print').matches)"
      ),
      'true'
    );
    await ok('emulate_media', {});
    await ok('scroll', { direction: 'up', amount: 5000 });
  });
  await test('console + network', async () => {
    await ok('evaluate', { function: "() => { console.warn('fixture-warning'); return true }" });
    const logs = await ok('console_messages', { level: 'warning' });
    assert.match(JSON.stringify(logs.messages), /fixture-warning/);
    await ok('click', await element('Fetch action'));
    await ok('wait_for', { text: 'fixture network response', timeout: 5 });
    const list = await ok('network_requests');
    const row = list.requests.find((x) => x.url.includes('/api/data'));
    assert.ok(row);
    const detail = await ok('network_request', { id: row.id });
    assert.match(JSON.stringify(detail.request), /api\/data/);
  });
  await test('download + downloads', async () => {
    await ok('click', await element('Download file'));
    let row;
    for (let i = 0; i < 30; i++) {
      const r = await ok('downloads');
      row = r.downloads.find((x) => x.name === 'fixture.txt');
      if (row && row.state !== 'progressing') break;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    assert.equal(row?.state, 'completed');
    assert.equal(await readFile(row.path, 'utf8'), 'fixture download');
    assert.equal((await ok('downloads', { download_id: row.id })).downloads.length, 1);
    assert.equal((await ok('downloads', {}, {}, other)).downloads.length, 0);
  });
  await test('tabs + history + owner isolation', async () => {
    const first = (await ok('tabs', { action: 'list' })).tabs[0].id;
    const created = await ok('tabs', { action: 'new', url: url + 'second' });
    const second = created.tab.id;
    assert.notEqual(first, second);
    assert.equal((await ok('tabs', { action: 'list' })).tabs.length, 2);
    await ok('tabs', { action: 'select', tab_id: first });
    await ok('navigate', { url: url + 'second' });
    await ok('navigate', { action: 'back' });
    assert.match(JSON.stringify((await ok('snapshot')).snapshot), /Fixture Alpha/);
    await ok('navigate', { action: 'forward' });
    await ok('navigate', { action: 'reload' });
    await ok('tabs', { action: 'close', tab_id: second });
    assert.equal((await ok('tabs', { action: 'list' }, {}, other)).tabs.length, 0);
    await ok('navigate', { url }, {}, other);
    assert.equal((await ok('tabs', { action: 'list' }, {}, other)).tabs.length, 1);
    await ok('navigate', { url });
  });
  await test('site authorization and host port', async () => {
    const target = await ref('Click action');
    const rejected = await call(
      'click',
      { target, element: 'Click action' },
      { any_site: false, allowed_sites: ['https://not-approved.invalid'] }
    );
    assert.equal(rejected.success, false);
    assert.equal(rejected.code, 'site_not_approved');
    const site = await ok('site');
    await ok(
      'click',
      { target: await ref('Click action'), element: 'Click action' },
      { any_site: false, allowed_sites: [site.site] }
    );
    const blocked = await call('navigate', { url: `http://127.0.0.1:${host.address().port}/` });
    assert.equal(blocked.success, false);
  });
  await test('concurrent owners and cancel waiting call', async () => {
    await ok('navigate', { url });
    const waitId = `wait-${++callSerial}`;
    const waiting = call(
      'wait_for',
      { text: 'never-present-fixture', timeout: 30 },
      {},
      identity,
      waitId
    );
    // An operation on the other owner must complete while the first owner waits.
    await ok('snapshot', {}, {}, other);
    const cancelled = await send('cancel', { call_id: waitId });
    assert.equal(cancelled.success, true);
    assert.equal(cancelled.cancelled, true);
    const result = await waiting;
    assert.equal(result.success, false);
    assert.equal(result.code, 'cancelled');
    await ok('snapshot');
    await ok('snapshot', {}, {}, other);
  });
  await test('release owner', async () => {
    const released = await send('release', { identity });
    assert.equal(released.success, true);
    assert.equal((await ok('tabs', { action: 'list' })).tabs.length, 0);
    assert.equal((await ok('tabs', { action: 'list' }, {}, other)).tabs.length, 1);
    assert.equal((await send('release', { identity: other })).success, true);
  });
} finally {
  child.stdin.end();
  if (!exited) {
    child.kill('SIGTERM');
    await Promise.race([
      new Promise((resolve) => child.once('exit', resolve)),
      new Promise((resolve) => setTimeout(resolve, 3000))
    ]);
    if (!exited) child.kill('SIGKILL');
  }
  await Promise.all([
    new Promise((resolve) => server.close(resolve)),
    new Promise((resolve) => host.close(resolve))
  ]);
  await rm(tmp, { recursive: true, force: true });
}
const passed = results.filter(([, pass]) => pass).length;
console.log(`Results: ${passed}/${results.length} groups passed. Saved login/vault excluded.`);
if (passed !== results.length) {
  if (stderr) console.error(`Runtime stderr (last 4000 chars):\n${stderr}`);
  process.exitCode = 1;
}
