const { app, BrowserWindow } = require('electron');
const path = require('node:path');
const profile = app.commandLine.getSwitchValue('user-data-dir');
if (!path.isAbsolute(profile)) throw Error('Isolated profile required');
app.setPath('userData', profile);
app.setPath('sessionData', profile);
app.whenReady().then(async () => {
  const win = new BrowserWindow({ width: 900, height: 640, autoHideMenuBar: true,
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false } });
  await win.loadFile(process.argv.at(-1));
});
setTimeout(() => app.quit(), 60000).unref();
app.on('window-all-closed', () => app.quit());
