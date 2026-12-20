// Run with Electron, without starting the Astrion backend or requesting permissions.
const { app, BrowserWindow, ipcMain, protocol } = require('electron');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { mkdtempSync } = require('node:fs');
const desktop = path.resolve(__dirname, '../../desktop-electron');
app.setPath('userData', mkdtempSync(path.join(desktop, '.cache/speech-test-')));
app.setActivationPolicy('accessory');
protocol.registerSchemesAsPrivileged([{ scheme: 'astrion-quick', privileges: { secure: true, standard: true } }]);
const timeout = setTimeout(() => app.exit(2), 20000);
app.whenReady().then(async () => {
  const { registerSpeech } = await import(pathToFileURL(path.join(desktop, 'src/speech/controller.js')).href);
  const create = preload => new BrowserWindow({ show: false, webPreferences: {
    sandbox: true, contextIsolation: true, preload: path.join(desktop, 'src', preload)
  } });
  const main = create('preload-view.cjs'), quick = create('quick/preload.cjs');
  const origin = 'http://127.0.0.1:7987', quickURL = 'astrion-quick://app/quick';
  const html = () => new Response('<!doctype html><title>Speech IPC test</title>', {headers:{'Content-Type':'text/html'}});
  protocol.handle('http', html);
  protocol.handle('astrion-quick', html);
  ipcMain.on('shell:theme-get', event => { event.returnValue = 'classic'; });
  registerSpeech({ origin, quickURL, quick: quick.webContents, isManagedView: wc => wc === main.webContents });
  await Promise.all([main.loadURL(origin + '/settings/voice'), quick.loadURL(quickURL)]);
  const inspect = (win, script) => win.webContents.executeJavaScript(script);
  const info = await inspect(main, `window.astrionSpeech.request('info')`);
  assert.equal(info.error, undefined);
  assert.ok(info.languages.includes('zh-CN') && info.languages.includes(info.system));
  assert.equal(info.preferences.local, true);
  assert.equal((await inspect(quick, `window.astrionSpeech.request('preferences')`)).preferences.shortcut, 'Fn');
  await inspect(quick, `window.eventSeen = null; window.unsubscribe = window.astrionSpeech.listen(e => window.eventSeen = e); true`);
  const updated = await inspect(main, `window.astrionSpeech.request('configure', {language:'zh-CN', shortcut:'AltRight'})`);
  assert.equal(updated.preferences.language, 'zh-CN');
  assert.equal(await inspect(quick, `window.eventSeen.preferences.shortcut`), 'AltRight');
  await inspect(quick, `window.unsubscribe()`);
  await main.loadURL(origin + '/chat/new');
  assert.equal(await inspect(main, `window.astrionSpeech.request('preferences').then(r => r.preferences.language)`), 'zh-CN');
  await main.loadURL(origin + '/untrusted-test-page');
  await assert.rejects(inspect(main, `window.astrionSpeech.request('preferences')`), /Untrusted speech sender/);
  console.info(JSON.stringify({ preloads: 2, languages: info.languages.length, localChinese: updated.local, preferencesBroadcast: true, routeIsolation: true }));
  main.destroy(); quick.destroy(); clearTimeout(timeout); app.quit();
}).catch(error => { console.error(error); app.exit(1); });
