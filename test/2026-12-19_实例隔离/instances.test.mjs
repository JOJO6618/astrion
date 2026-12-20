import test from 'node:test';
import path from 'node:path';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { EventEmitter } from 'node:events';
import childProcess from 'node:child_process';
import { syncBuiltinESMExports } from 'node:module';
import { PassThrough } from 'node:stream';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { previewEnvironment } from '../../desktop-electron/src/computer-use/preview-profile.js';
import { activeRunDataSettings } from '../../desktop-electron/src/rundata.js';

for (const bundle of ['com.astrion.desktop', 'com.astrion.computeruse']) {
  test(`two running instances of ${bundle} share an app path but only the peer is controllable`, async () => {
    const info = { workspace: 'sample', conversation: 'instances', readonly: false };
    const key = identity(info);
    const grants = [],
      sends = [];
    const app = (id, helper, self) => ({
      pid: process.pid + id,
      instance: `pid-start-${id}`,
      known: true,
      name: 'Astrion',
      path: helper ? '/fixture/Astrion.app/Contents/Frameworks/Helper.app' : '/fixture/Astrion.app',
      bundle: helper ? bundle + '.helper.renderer' : bundle,
      ownedByHost: helper && self
    });
    const apps = [
      app(0, false, true),
      app(1, true, true),
      app(2, false, false),
      app(3, true, false)
    ];
    const bounds = { x: 0, y: 0, width: 600, height: 400 };
    const windows = apps.map(({ pid }, i) => ({
      pid,
      id: i + 10,
      title: i < 2 ? 'private' : `peer${i}`,
      bounds,
      onScreen: true
    }));
    const policy = new Policy(null, async (target) => {
      grants.push(target.pid);
      return 2;
    });
    policy.data.sessions[key] = { enabled: true };
    policy.update({ scope: 'full' });
    const platform = {
      async native(op, args) {
        if (op === 'inventory')
          return structuredClone({
            apps,
            windows,
            screens: [{ id: 1, uuid: 'd', scale: 1, bounds, work: bounds }]
          });
        if (op === 'resolve') return { path: apps[0].path, bundle, name: apps[0].name };
        throw Error(`unexpected native operation ${op} ${JSON.stringify(args)}`);
      },
      async cua(_, name, args, signal, before) {
        before?.();
        sends.push([name, args.pid]);
        return {
          data: { pid: args.pid, window_id: args.window_id, elements: [], effect: 'confirmed' }
        };
      }
    };
    const desktop = new Controller(platform, policy, { update() {} });
    const call = (action, args = {}) =>
      desktop.call({ ...info, id: randomUUID(), request: { action, arguments: args } });
    const inv = await desktop.inventory(desktop.get(key));
    const list = await call('list');
    assert.equal(list.apps.length, 4);
    assert.ok(!JSON.stringify(list).includes('private'));
    for (const index of [2, 3]) {
      const ref = inv.windows[index].ref;
      assert.equal(list.apps[index].windows[0].window_ref, ref);
      assert.equal((await call('snapshot', { window_ref: ref })).success, true);
      assert.equal((await call('type', { window_ref: ref, text: 'test' })).success, true);
    }
    // Prior approval for the identical app path may never be used on this host.
    for (const index of [0, 1]) {
      assert.equal(
        (await call('snapshot', { window_ref: inv.windows[index].ref })).code,
        'self_window'
      );
      assert.equal(
        (await call('type', { window_ref: inv.windows[index].ref, text: 'x' })).code,
        'self_window'
      );
      assert.equal((await call('quit_app', { app_ref: inv.apps[index].ref })).code, 'self_window');
    }
    assert.equal(
      (await call('launch_app', { bundle_id: bundle, new_instance: false })).code,
      'self_window'
    );
    assert.deepEqual(grants, [apps[2].pid, apps[3].pid]);
    assert.deepEqual(
      sends,
      [2, 3].flatMap((i) => [
        ['get_window_state', apps[i].pid],
        ['type_text', apps[i].pid]
      ])
    );
  });
}

test('fresh native launch snapshots follow metrics and drop exited helper processes', (t) => {
  const previous = childProcess.spawn;
  const snapshots = [];
  childProcess.spawn = (file, args, options) => {
    snapshots.push(options.env.ASTRION_CU_HOST_PIDS);
    const child = Object.assign(new EventEmitter(), {
      stdin: new PassThrough(),
      stdout: new PassThrough(),
      pid: process.pid + 30 + snapshots.length
    });
    return child;
  };
  syncBuiltinESMExports();
  t.after(() => {
    childProcess.spawn = previous;
    syncBuiltinESMExports();
  });
  let renderer = process.pid + 10;
  const platform = new Platform('fixture', () => [process.pid, renderer, renderer, null]);
  const first = platform.startHost();
  const second = platform.startHost();
  first.child.emit('exit');
  renderer++;
  const third = platform.startHost();
  assert.deepEqual(
    snapshots.map((s) => s.split(',').map(Number)),
    [
      [process.pid, process.pid + 10],
      [process.pid, process.pid + 10, first.child.pid],
      [process.pid, renderer, second.child.pid]
    ]
  );
  second.child.emit('exit');
  third.child.emit('exit');
});

test('an isolated preview never claims the normal profile or its settings file', () => {
  const preview = previewEnvironment(path.resolve('/fixture/preview'));
  assert.equal(activeRunDataSettings(preview), path.resolve('/fixture/preview/rundata_settings.json'));
  assert.equal(preview.ASTRION_ELECTRON_USER_DATA, path.resolve('/fixture/preview/profile'));
  assert.equal(preview.ASTRION_DATA_ROOT, path.resolve('/fixture/preview/data'));
  assert.equal(activeRunDataSettings({ ASTRION_DESKTOP_DATA_ROOT: '/fixture/custom' }), null);
});
