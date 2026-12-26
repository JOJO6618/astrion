import { test } from 'node:test';
import assert from 'node:assert/strict';
import { BrowserAI } from '../../desktop-electron/src/browser/ai/controller.js';
import { TabDriver } from '../../desktop-electron/src/browser/ai/driver.js';

const tab = () => ({
  profile: {},
  view: {
    webContents: { getURL: () => 'https://example.com/login', isDestroyed: () => false },
    getVisible: () => false
  }
});

test('Linux credential callback must use the checked fill function', async () => {
  let expression = '',
    secret = '';
  const driver = {
    world: async (value) => {
      expression = value;
      return { ok: true };
    },
    rememberSecret: (value) => {
      secret = value;
    }
  };
  const ai = new BrowserAI({
    credentials: {
      async fillSavedLogin({ fill }) {
        await fill({ username: 'alice', password: 'secret' });
        return { username: 'alice' };
      }
    }
  });
  const result = await ai.fillSavedLogin(
    tab(),
    driver,
    { password_target: 'e1', username_target: 'e2' },
    (value) => value,
    async (x) => x,
    { identity: {} }
  );
  assert.match(expression, /^fillLogin\(/);
  assert.equal(secret, 'secret');
  assert.match(result.notes[0], /alice/);
  ai.manager.credentials.fillSavedLogin = async () => ({ username: 'alice' });
  await assert.rejects(
    ai.fillSavedLogin(
      tab(),
      driver,
      { password_target: 'e1' },
      (value) => value,
      async (x) => x,
      { identity: {} }
    ),
    { code: 'no_saved_login' }
  );
});

test('asynchronous vault matches are awaited', async () => {
  const driver = { world: async () => ({ ok: true }), rememberSecret() {} };
  const ai = new BrowserAI({
    credentials: {
      vault: () => ({ matches: async () => [{ username: 'alice', password: 'secret' }] })
    }
  });
  const result = await ai.fillSavedLogin(
    tab(),
    driver,
    { password_target: 'e1' },
    (x) => x,
    async (x) => x,
    { identity: {} }
  );
  assert.match(result.notes[0], /alice/);
});

test('pending dialog skips viewport evaluation', async () => {
  const driver = new TabDriver(tab());
  driver.dialog = { type: 'alert' };
  driver.cdp = () => {
    throw new Error('must not evaluate while dialog open');
  };
  await driver.fixViewport(null);
});

test('network hides deferred request data and response echoes', async () => {
  const driver = new TabDriver(tab());
  let calls = 0;
  driver.cdp = async () => {
    calls++;
    return { body: 'secret password' };
  };
  driver.onEvent('Network.requestWillBeSent', {
    requestId: '1',
    loaderId: 'l',
    type: 'XHR',
    request: { method: 'POST', url: 'https://example.com', headers: {}, hasPostData: true }
  });
  driver.onEvent('Network.responseReceived', {
    requestId: '1',
    type: 'XHR',
    response: { status: 200, headers: {} }
  });
  const result = await driver.networkDetail(1);
  assert.equal(result.postData, '[已隐藏]');
  assert.equal(result.body, '');
  assert.equal(calls, 0);
});

test('dialog opening during viewport evaluation unblocks the driver', async () => {
  const driver = new TabDriver(tab());
  driver.cdp = () => new Promise(() => {});
  const pending = driver.fixViewport(null);
  driver.onEvent('Page.javascriptDialogOpening', { type: 'confirm', message: 'continue?' });
  await pending;
});

test('known password is masked from a retrieved GET response', async () => {
  const driver = new TabDriver(tab());
  driver.rememberSecret('s3cret');
  driver.cdp = async () => ({ body: 'echo s3cret' });
  driver.onEvent('Network.requestWillBeSent', {
    requestId: '1',
    loaderId: 'l',
    type: 'XHR',
    request: { method: 'GET', url: 'https://example.com', headers: {} }
  });
  driver.onEvent('Network.responseReceived', {
    requestId: '1',
    type: 'XHR',
    response: { status: 200, headers: {} }
  });
  assert.equal((await driver.networkDetail(1)).body, 'echo [已隐藏]');
});
