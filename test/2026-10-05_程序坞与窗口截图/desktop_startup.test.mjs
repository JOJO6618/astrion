import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { build } from 'esbuild';

function deferred() {
  let resolve;
  const promise = new Promise(done => { resolve = done; });
  return { promise, resolve };
}
const ready = deferred(), backend = deferred();
const app = new EventEmitter();
const calls = [];
Object.assign(app, {
  requestSingleInstanceLock: () => true,
  setName: name => calls.push(['name', name]),
  whenReady: () => ready.promise,
  setActivationPolicy: policy => calls.push(['activation', policy]),
  quit() { calls.push(['quit']); }, exit(code) { calls.push(['exit', code]); },
  getPath: () => '/test', setPath() {}
});
globalThis.__desktopStartup = { app, calls, backend };
const mocks = {
  electron: 'export const app = globalThis.__desktopStartup.app; export const protocol = {registerSchemesAsPrivileged() {}};',
  './lifecycle.js': 'export const startBackendAndCreateWindow = async () => { globalThis.__desktopStartup.calls.push(["backend-start"]); await globalThis.__desktopStartup.backend.promise; }; export const shutdownBackend = () => globalThis.__desktopStartup.calls.push(["stop"]);',
  './menu.js': 'export const installAppMenu = () => {};',
  './notification-permissions.js': 'export const setWindowsNotificationIdentity = () => {};',
  './update-policy-window.js': 'export const focusUpdatePolicyWindow = () => false; export const updatePolicyTransitioning = () => false;',
  './rust-backend.js': 'export const resolveDesktopBackend = () => ({ experimental: false });',
  './window.js': 'export const focusMainWindow = () => globalThis.__desktopStartup.calls.push(["focus-intent"]);',
  './quick/controller.js': 'export const showQuickEntry = () => {}; export const startQuickEntry = async () => {};'
};
const bundled = await build({ entryPoints: ['desktop-electron/src/main.js'], bundle: true, write: false, format: 'esm', platform: 'node',
  plugins: [{ name: 'isolated-startup', setup(builder) {
    builder.onResolve({ filter: /^electron$|^\.\// }, args =>
      Object.hasOwn(mocks, args.path) ? { path: args.path, namespace: 'mock' } : undefined);
    builder.onLoad({ filter: /.*/, namespace: 'mock' }, args => ({ contents: mocks[args.path] }));
  } }]
});
await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);

test('Dock activation before app readiness retains a main-window intent', () => {
  app.emit('activate');
  assert.equal(calls.filter(item => item[0] === 'focus-intent').length, 1);
});

test('Dock activation during backend startup is not discarded', async () => {
  ready.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.ok(calls.some(item => item[0] === 'backend-start'));
  const before = calls.filter(item => item[0] === 'focus-intent').length;
  app.emit('activate');
  assert.equal(calls.filter(item => item[0] === 'focus-intent').length, before + 1);
});

test('a second launch requests the main window while the backend is starting', () => {
  const before = calls.filter(item => item[0] === 'focus-intent').length;
  app.emit('second-instance');
  assert.equal(calls.filter(item => item[0] === 'focus-intent').length, before + 1);
});

test('normal startup keeps the application identity and stays resident until explicit quit', async () => {
  assert.deepEqual(calls.filter(item => item[0] === 'name'), [['name', 'Astrion']]);
  if (process.platform === 'darwin') assert.ok(calls.some(item => item[0] === 'activation' && item[1] === 'regular'));
  const start = calls.length;
  assert.equal(app.emit('window-all-closed'), true);
  backend.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(app.emit('window-all-closed'), true);
  assert.deepEqual(calls.slice(start), []);
  app.emit('will-quit', { preventDefault: () => calls.push(['defer']) });
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.slice(start), [['defer'], ['stop'], ['exit', 0]]);
});
