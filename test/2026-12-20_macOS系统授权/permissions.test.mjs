import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { test } from 'node:test';
import { mkdtempSync, mkdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createPermissionPanel } from '../../desktop-electron/src/permission-panel.js';
import { createSpeechPermissions } from '../../desktop-electron/src/speech/permissions.js';

for (const service of ['speech', 'microphone']) {
  test(`one explicit ${service} request, no recording, ignore unrelated replies`, async () => {
    const calls = [];
    const p = createSpeechPermissions(packet => { calls.push(packet); return {}; });
    const pending = p.request(service);
    assert.equal(p.busy, true);
    assert.deepEqual(await p.request(service), { error: 'busy' });
    p.complete('obsolete');
    assert.equal(p.busy, true);
    const { id } = calls[0];
    assert.deepEqual(calls, [{ service, id, type: 'authorize' }]);
    p.complete(id);
    assert.deepEqual(await pending, {});
    assert.equal(p.busy, false);
  });
}
test('invalid services and native failures never leave a pending request', async () => {
  const p = createSpeechPermissions(() => ({ error: 'usage' }));
  await assert.rejects(p.request('camera'));
  assert.deepEqual(await p.request('microphone'), { error: 'usage' });
  assert.equal(p.busy, false);
  const broken = createSpeechPermissions(() => { throw new Error('native failed'); });
  await assert.rejects(broken.request('speech'), /native failed/);
  assert.equal(broken.busy, false);
});

const options = { title: 'Input Monitoring', instruction: 'Drag this app', theme: 'dark' };
function fixture(t) {
  const dir = mkdtempSync(path.join(tmpdir(), 'panel-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const app = path.join(dir, 'Sample.app');
  mkdirSync(app);
  const sender = Object.assign(new EventEmitter(), { isDestroyed: () => false });
  const urls = [];
  const panel = createPermissionPanel('helper', url => urls.push(url), path.join(app, 'Contents/MacOS/Sample'),
    () => Object.assign(new EventEmitter(), { stdin: new PassThrough(), stdout: new PassThrough() }));
  const reply = (application = app) => panel.snapshot().child.stdout.write(JSON.stringify({ ready: true, application }) + '\n');
  return { panel, sender, urls, reply, dir };
}
test('only the running bundle can open its pane, renderer paths are ignored', async t => {
  const { panel, sender, urls, reply, dir } = fixture(t);
  await assert.rejects(panel.open(sender, 'microphone', options));
  const pending = panel.open(sender, 'inputPermission', { ...options, application: dir });
  assert.deepEqual(JSON.parse(panel.snapshot().child.stdin.read().toString()), options);
  reply(dir);
  await assert.rejects(pending, /running app/);
  assert.deepEqual(urls, []);
  assert.equal(panel.snapshot(), undefined);
});
test('a stale permission check cannot dismiss a new panel, closing the page releases the helper', async t => {
  const { panel, sender, urls, reply } = fixture(t);
  const first = panel.open(sender, 'screenPermission', options);
  const old = panel.snapshot();
  reply(); await first;
  const second = panel.open(sender, 'inputPermission', options);
  const current = panel.snapshot();
  reply(); await second;
  assert.equal(old.child.stdin.writableEnded, true);
  assert.deepEqual(urls.map(url => url.split('?')[1]), ['Privacy_ScreenCapture', 'Privacy_ListenEvent']);
  panel.checked(old, { screenPermission: 'granted' });
  panel.checked(current, { inputPermission: 'denied' });
  assert.equal(panel.snapshot(), current);
  panel.checked(current, { inputPermission: 'granted' });
  assert.equal(panel.snapshot(), undefined);
  const third = panel.open(sender, 'screenPermission', options);
  sender.emit('destroyed');
  await assert.rejects(third, /closed/);
  assert.equal(panel.snapshot(), undefined);
});
