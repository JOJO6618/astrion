const { app, BrowserWindow } = require('electron')
const path = require('node:path')
app.setPath('userData', process.argv[2])
app.dock?.hide()
let win
app.whenReady().then(async () => {
  win = new BrowserWindow({ width: 820, height: 630, show: false,
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false } })
  win.webContents.setWindowOpenHandler(() => ({action:'deny'}))
  await win.loadFile(path.join(__dirname, 'index.html'))
  win.showInactive()
})
app.on('window-all-closed', () => app.quit())
