// Load the actual built Quick Chat document and its sandboxed preload. Only the
// backend and recognition events are simulated. No microphone API is invoked.
const { app, protocol, BrowserWindow, ipcMain } = require('electron');
const { mkdtempSync } = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const assert = require('node:assert/strict');
const desktop = path.resolve(__dirname, '../../desktop-electron');
const resources = path.join(desktop, 'dist-rust', process.arch === 'arm64' ? 'mac-arm64' : 'mac', 'Astrion.app/Contents/Resources');
app.setPath('userData', mkdtempSync(path.join(desktop, '.cache/speech-quick-')));
app.setActivationPolicy('accessory');
protocol.registerSchemesAsPrivileged([{scheme:'astrion-quick', privileges:{standard:true, secure:true, supportFetchAPI:true, corsEnabled:true}}]);
setTimeout(() => app.exit(2), 15000);
app.whenReady().then(async () => {
  const { startQuickAssets } = await import(pathToFileURL(path.join(desktop, 'src/quick/assets.js')).href);
  const assets = await startQuickAssets(path.join(resources, 'runtime/rust/static'));
  const win = new BrowserWindow({ show:false, webPreferences:{ sandbox:true, contextIsolation:true,
    backgroundThrottling:false, preload:path.join(resources,'app.asar/src/quick/preload.cjs') } });
  const wc = win.webContents;
  const run = expression => wc.executeJavaScript(expression);
  const wait = async expression => {
    for (let i=0; i<100; i++) {
      if (await run(expression)) return;
      await new Promise(resolve => setTimeout(resolve, 25));
    }
    throw new Error('Not ready: ' + expression);
  };
  const commands = [], errors = [];
  let hidden = false, posted = false;
  wc.on('console-message', event => { if (event.level === 'error') errors.push(event.message.slice(0,150)); });
  ipcMain.on('quick:hide', () => { hidden = true; });
  ipcMain.handle('quick:info', () => ({ enabled:true, workspace:'', model:'' }));
  ipcMain.handle('quick:request', (_, request) => { if (request.method === 'POST') posted = true; return {}; });
  ipcMain.handle('speech:request', (_, type, id) => {
    if (type === 'preferences') return {preferences:{enabled:true, shortcut:'Fn'}};
    commands.push(type);
    const emit = (type, text) => wc.send('speech:event', {type, id, text});
    if (type === 'start') { emit('listening'); emit('partial','temporary'); }
    if (type === 'stop') emit('final', 'corrected');
    return {};
  });
  await win.loadURL(assets.url);
  await wait(`!!document.querySelector('.voice-mic')`);
  wc.send('quick:show');
  await wait(`document.querySelector('.voice-mic')?.disabled === false`);
  await run(`window.input = document.querySelector('.quick-prompt textarea'); input.value='A.old.B'; input.dispatchEvent(new Event('input',{bubbles:true})); true`);
  const start = async () => {
    await run(`input.setSelectionRange(2,5); document.querySelector('.voice-mic').click()`);
    await wait(`document.querySelector('.voice-preview .interim')?.textContent === 'temporary'`);
    assert.equal(await run('input.value'),'A.old.B');
    assert.equal(await run(`!!document.querySelector('.send-button')`),false);
  };
  await start();
  await run(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape', bubbles:true,cancelable:true}))`);
  await wait(`!!document.querySelector('.voice-mic')`);
  assert.deepEqual(await run('[input.value,input.selectionStart,input.selectionEnd]'),['A.old.B',2,5]);
  await start();
  await run(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter', bubbles:true,cancelable:true}))`);
  await wait(`input.value === 'A.corrected.B'`);
  assert.deepEqual(commands, ['start','cancel','start','stop']);
  assert.equal(hidden || posted, false);
  assert.deepEqual(errors, []);
  console.info('Packaged Quick Chat: preview, cancel, selection, final and no send passed');
  win.destroy(); assets.close(); app.quit();
}).catch(error => { console.error(error); app.exit(1); });
