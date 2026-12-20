import test, { after } from 'node:test';
import { mkdirSync, mkdtempSync, rmdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { join, resolve, sep } from 'node:path';
import { ComputerPermissions } from '../../desktop-electron/src/computer-use/permissions.js';
import {
  previewEnvironment,
  previewName,
  previewBundle
} from '../../desktop-electron/src/computer-use/preview-profile.js';
import { request } from '../../desktop-electron/src/computer-use/policy.js';

const root = mkdtempSync(join(tmpdir(), 'cu-permissions-'));
const bundle = join(root, 'AstrionBenchTarget.app');
mkdirSync(bundle);
after(() => {
  rmdirSync(bundle);
  rmdirSync(root);
});
const fixture = (kind) => ({ kind, title: 'permission', instruction: 'drag', theme: 'dark' });
function createPanel() {
  const opened = [],
    children = [];
  const sender = new EventEmitter();
  const platform = {
    async native(name) {
      assert.equal(name, 'status');
      return { accessibility: true, screen_recording: false };
    },
    permissionPanel() {
      const child = new EventEmitter();
      const item = {
        child,
        send(message) {
          item.message = message;
        },
        async read() {
          return { ready: true, application: bundle };
        },
        stop() {
          item.stopped = true;
          child.emit('exit');
        }
      };
      children.push(item);
      return item;
    }
  };
  const manager = new ComputerPermissions(
    platform,
    (url) => opened.push(url),
    join(bundle, 'Contents/MacOS/AstrionBenchTarget')
  );
  return { sender, opened, children, manager, platform };
}

test('preview uses separate names and all writable paths are rooted under the selected profile', () => {
  const root = resolve('preview-sample');
  const env = previewEnvironment(root);
  assert.notEqual(previewName, 'Astrion');
  assert.notEqual(previewBundle, 'com.astrion.desktop');
  assert(Object.values(env).every((p) => p.startsWith(root + sep)));
  assert.notEqual(env.ASTRION_ELECTRON_USER_DATA, env.ASTRION_DESKTOP_DATA_ROOT);
  assert.throws(() => previewEnvironment('relative'));
});
test('the model cannot request privacy management and unrecognised settings panes never open', async () => {
  const { manager, sender, children, opened } = createPanel();
  for (const action of ['privacy', 'permissions', 'configure'])
    assert.throws(() => request({ action, arguments: {} }));
  await assert.rejects(manager.open(sender, fixture('other')), /invalid_permission/);
  assert.deepEqual([children.length, opened.length], [0, 0]);
});
test('check never opens a panel; a matching grant or destroyed view clears only the current panel', async () => {
  const { manager, sender, children, opened } = createPanel();
  await manager.check();
  assert.deepEqual(opened, []);
  await manager.open(sender, { ...fixture('screen'), application: '/not-a-real-app.app' });
  assert.equal(children[0].message.application, undefined);
  await manager.check();
  assert(!children[0].stopped);
  await manager.open(sender, fixture('ax'));
  assert(children[0].stopped);
  assert.equal(sender.listenerCount('destroyed'), 1);
  await manager.check();
  assert(children[1].stopped);
  assert.equal(sender.listenerCount('destroyed'), 0);
  await manager.open(sender, fixture('screen'));
  sender.emit('destroyed');
  assert(children[2].stopped);
  assert.deepEqual(
    opened.map((url) => url.split('Privacy_').pop()),
    ['ScreenCapture', 'Accessibility', 'ScreenCapture']
  );
});
test('an old permission result cannot close a more recent guide; wrong executable fails closed', async () => {
  const { manager, sender, children, opened, platform } = createPanel();
  const pending = Promise.withResolvers();
  platform.native = () => pending.promise;
  await manager.open(sender, fixture('ax'));
  const check = manager.check();
  await manager.open(sender, fixture('screen'));
  pending.resolve({ accessibility: true, screen_recording: true });
  await check;
  assert(!children[1].stopped);
  manager.application = resolve('.');
  await assert.rejects(manager.open(sender, fixture('ax')), /permission_application_unavailable/);
  assert.equal(opened.length, 2);
  assert(children[1].stopped && children[2].stopped);
});
