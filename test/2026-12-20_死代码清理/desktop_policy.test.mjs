import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { registerHooks } from 'node:module';
import test from 'node:test';

// Exercise the real gate with an in-memory window. No Electron process, bridge or network.
const windows = new EventEmitter();
let quitCount = 0;
let listener;
let required = true;
class Window extends EventEmitter {
  webContents = Object.assign(new EventEmitter(), { setWindowOpenHandler() {} });
  isDestroyed() { return false; }
  async loadURL() {}
  show() { windows.emit('shown', this); }
  close() { this.emit('closed'); }
}
const mocks = {
  electron: { app: { quit() { quitCount++; } }, BrowserWindow: Window },
  './update-policy.js': {
    checkUpdatePolicy: async () => ({ required }),
    onUpdatePolicyChange(callback) {
      listener = callback;
      return () => { listener = undefined; };
    }
  }
};
const source = new URL('../../desktop-electron/src/update-policy-window.js', import.meta.url);
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (source.href !== context.parentURL || !Object.hasOwn(mocks, specifier)) {
      return next(specifier, context);
    }
    const names = Object.keys(mocks[specifier]).join(', ');
    const code = `export const { ${names} } = globalThis.astrionPolicyFixture[${JSON.stringify(specifier)}]`;
    return { shortCircuit: true, url: `data:text/javascript,${encodeURIComponent(code)}` };
  }
});
globalThis.astrionPolicyFixture = mocks;
let enforce;
try {
  ({ enforceStartupUpdatePolicy: enforce } = await import(source));
} finally {
  hooks.deregister();
  delete globalThis.astrionPolicyFixture;
}

test('a policy release continues startup, while manual closure quits the app', async () => {
  const shown = once(windows, 'shown');
  const released = enforce(8080);
  await shown;
  listener({ required: true });
  assert.equal(typeof listener, 'function');
  listener({ required: false });
  assert.equal(await released, true);
  assert.equal(quitCount, 0);
  assert.equal(listener, undefined);

  const reopened = once(windows, 'shown');
  const rejected = enforce(8080);
  const [window] = await reopened;
  window.close();
  assert.equal(await rejected, false);
  assert.equal(quitCount, 1);
  assert.equal(listener, undefined);

  required = false;
  assert.equal(await enforce(null), true);
  assert.equal(quitCount, 1);
});
