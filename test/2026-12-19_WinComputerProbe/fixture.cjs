const { app, BrowserWindow } = require('electron');
const path = require('node:path');
const fs = require('node:fs');
const dir = process.env.PROBE_DATA;
if (!dir || !path.isAbsolute(dir)) throw Error('isolated data required');
app.setPath('userData', dir);
app.setPath('sessionData', dir);
app.commandLine.appendSwitch('disable-background-networking');
const save = (name, result) => fs.writeFileSync(path.join(dir, name), JSON.stringify(result));
const timer = setTimeout(() => app.quit(), 35000);
app.whenReady().then(async () => {
  const win = new BrowserWindow({ width: 540, height: 360, x: 110, y: 130, show: false,
    autoHideMenuBar: true, webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false } });
  await win.loadFile(path.join(__dirname, 'index.html'));
  win.showInactive();
  const state = () => win.webContents.executeJavaScript(`({
    exact:document.querySelector('#edit').value==='UIA-中文',
    inserted:document.querySelector('#edit').value.replace('UIA-中文','')==='seed' && document.querySelector('#edit').value.includes('UIA-中文'),
    index:document.querySelector('#edit').value.indexOf('UIA-中文'),
    original:document.querySelector('#edit').value==='seed',
    length:document.querySelector('#edit').value.length,
    selected:document.querySelector('#edit').selectionEnd-document.querySelector('#edit').selectionStart,
    clicks: Number(document.querySelector('output').textContent),
    rect:document.querySelector('button').getBoundingClientRect().toJSON(),
    dpr:devicePixelRatio
  })`);
  const pending = ['enable', 'check', 'protect', 'quit'];
  const poll = setInterval(async () => {
    if (fs.existsSync(path.join(dir, 'do-audit'))) {
      fs.unlinkSync(path.join(dir, 'do-audit'));
      save('audit', await state());
      return;
    }
    if (!pending.length || !fs.existsSync(path.join(dir, 'do-' + pending[0]))) return;
    const op = pending.shift();
    if (op === 'quit') { clearInterval(poll); clearTimeout(timer); app.quit(); return; }
    if (op === 'enable') app.setAccessibilitySupportEnabled(true);
    if (op === 'protect') win.setContentProtection(true);
    if (['enable','protect','check'].includes(op)) save(op, await state());
  }, 35);
  save('ready', { h: win.getNativeWindowHandle().readUInt32LE(), pid:process.pid, version:process.versions.electron,
    a11y:app.isAccessibilitySupportEnabled(), ...await state() });
});
