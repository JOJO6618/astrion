import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { register } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { computerUseSupported } from '../../desktop-electron/src/platform.js';
import { localElectronConfig, macTarget } from '../../desktop-electron/scripts/mac_target.mjs';

const preload = readFileSync(
  new URL('../../desktop-electron/src/preload-view.cjs', import.meta.url),
  'utf8'
);
const platforms = [
  ['darwin', 'arm64', true],
  ['darwin', 'x64', true],
  ['darwin', 'ia32', false],
  ['win32', 'x64', true],
  ['win32', 'arm64', false],
  ['linux', 'x64', false]
];

function expose(platform, arch, isMainFrame) {
  const world = {};
  const ipcRenderer = Object.assign(new EventEmitter(), {
    invoke: async (...args) => args,
    sendSync: () => ''
  });
  runInNewContext(preload, {
    process: { platform, arch, isMainFrame },
    require(name) {
      assert.equal(name, 'electron');
      return {
        contextBridge: {
          exposeInMainWorld: (key, value) => {
            world[key] = value;
          }
        },
        ipcRenderer,
        webUtils: {}
      };
    }
  });
  return { world, ipcRenderer };
}

for (const [platform, arch, supported] of platforms) {
  test(`${platform}/${arch} management and preload agree, subframes stay isolated`, async () => {
    assert.equal(computerUseSupported(platform, arch), supported);
    const { world, ipcRenderer } = expose(platform, arch, true);
    assert.equal(Boolean(world.astrionComputer), supported);
    assert.equal(Boolean(world.astrionSpeech), platform === 'darwin');
    assert.equal(expose(platform, arch, false).world.astrionComputer, undefined);
    if (!supported) return;
    const args = { workspace: 'ws' };
    assert.deepEqual(await world.astrionComputer.manage('default', args), [
      'computer:manage',
      'default',
      args
    ]);
    const received = [];
    const stop = world.astrionComputer.listen((event) => received.push(event));
    ipcRenderer.emit('computer:event', {}, 'first');
    stop();
    ipcRenderer.emit('computer:event', {}, 'second');
    assert.deepEqual(received, ['first']);
  });
}

test('Intel registers the actual management handler and retains trust and driver checks', async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'astrion-intel-ipc-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const shell = `data:text/javascript,${encodeURIComponent(`
    export const app = { isPackaged: true, getPath: () => process.resourcesPath, once() {} };
    export const ipcMain = { handle(name, callback) { this[name] = callback; } };
    export const globalShortcut = {}, shell = {}, BrowserWindow = {}, nativeImage = {}, screen = {};
  `)}`;
  // The test runner isolates this file in its own process. Node 22.14 supports async loaders.
  register(`data:text/javascript,${encodeURIComponent(`
    export async function resolve(name, context, next) {
      if (name === 'electron' && context.parentURL?.includes('/src/computer-use/'))
        return { shortCircuit: true, url: ${JSON.stringify(shell)} };
      return next(name, context);
    }
  `)}`);
  const { ipcMain } = await import(shell);
  const { registerComputer, handleComputer } =
    await import('../../desktop-electron/src/computer-use/index.js');
  const original = Object.getOwnPropertyDescriptors(process);
  t.after(() => {
    for (const key of ['arch', 'platform', 'resourcesPath']) {
      if (original[key]) Object.defineProperty(process, key, original[key]);
      else Reflect.deleteProperty(process, key);
    }
  });
  Object.defineProperty(process, 'arch', { value: 'x64' });
  Object.defineProperty(process, 'platform', { value: 'linux' });
  registerComputer(
    () => true,
    () => true
  );
  assert.equal(ipcMain['computer:manage'], undefined);
  assert.equal((await handleComputer('probe', {})).code, 'unsupported_platform');
  Object.defineProperty(process, 'platform', { value: 'darwin' });
  Object.defineProperty(process, 'resourcesPath', { configurable: true, value: root });
  registerComputer(
    (event) => event.trusted,
    () => false
  );
  const manage = ipcMain['computer:manage'];
  assert.equal((await manage({}, 'default')).code, 'untrusted_view');
  assert.equal((await manage({ trusted: true }, 'default')).code, 'computer_driver_missing');
  mkdirSync(join(root, 'computer-use'));
  writeFileSync(join(root, 'computer-use/host'), 'not executable');
  assert.deepEqual(await manage({ trusted: true }, 'default'), { enabled: false });
  assert.equal((await manage({ trusted: true }, 'permissions')).code, 'settings_required');
  const session = { workspace: 'ws', conversation: 'test' };
  assert.deepEqual(await handleComputer('probe', session), { enabled: false });
  const blocked = await handleComputer('call', {
    ...session,
    id: 'disabled-fixture',
    request: { action: 'status', arguments: {} }
  });
  assert.equal(blocked.code, 'computer_disabled');
  assert.equal(blocked.dispatch, 'not_dispatched');
});

test('macOS builds match Electron, clang, Swift and Rust targets and separate cross builds', () => {
  const intel = macTarget('x64');
  const arm = macTarget('arm64');
  assert.deepEqual(
    [intel.cpu, intel.rustTarget, intel.appDir],
    ['x86_64', 'x86_64-apple-darwin', 'mac']
  );
  assert.deepEqual(
    [arm.cpu, arm.rustTarget, arm.appDir],
    ['arm64', 'aarch64-apple-darwin', 'mac-arm64']
  );
  assert.notEqual(arm.stage, intel.stage);
  const other = process.arch === 'arm64' ? intel : arm;
  assert.deepEqual(localElectronConfig('wrong-architecture', other), {});
  assert.throws(() => macTarget('ia32'), /Unsupported macOS architecture/);
});
