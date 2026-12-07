// Production Electron request hook against a synthetic capability endpoint; no real profile.
import { app, BaseWindow, WebContentsView } from 'electron';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { NativeBrowser, setBrowserDataRoot } from '../../desktop-electron/src/browser/index.js';
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-file-resources-'));
app.setPath('userData', path.join(temp, 'profile'));
app.setPath('sessionData', path.join(temp, 'profile'));
app.commandLine.appendSwitch('disable-background-networking');
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const checks = [];
const check = (name, value) => { checks.push({ name, ok: !!value }); if (!value) throw new Error(name); console.log('PASS ' + name); };
app.whenReady().then(async () => {
  const workspace = path.join(temp, 'workspace');
  const nested = path.join(workspace, '中文 assets', 'nested');
  fs.mkdirSync(nested, { recursive: true });
  const page = path.join(workspace, 'index.html');
  const url = pathToFileURL(page).href;
  fs.writeFileSync(page, `<link rel="stylesheet" href="中文 assets/style.css?fixture=1"><p id="js">pending</p><p id="css">CSS</p><p id="module">pending</p><p id="delayed">pending</p><script src="中文 assets/main.js"></script><script type="module" src="中文 assets/module.js"></script>`);
  fs.writeFileSync(path.join(workspace, '中文 assets/style.css'), "@import './nested/import.css'; #css { color: rgb(12,34,56) }");
  fs.writeFileSync(path.join(nested, 'import.css'), '#css { border-top: 7px solid; background-image: url("./pixel.svg") }');
  fs.writeFileSync(path.join(nested, 'pixel.svg'), '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
  fs.writeFileSync(path.join(workspace, '中文 assets/main.js'), "document.querySelector('#js').textContent='External JS ready'; setTimeout(()=>{const s=document.createElement('script');s.src='中文 assets/nested/delayed.js';document.head.append(s)},4500)");
  fs.writeFileSync(path.join(nested, 'delayed.js'), "document.querySelector('#delayed').textContent='Delayed JS ready'");
  fs.writeFileSync(path.join(workspace, '中文 assets/module.js'), "import {value} from './nested/value.js';document.querySelector('#module').textContent=value");
  fs.writeFileSync(path.join(nested, 'value.js'), "export const value='Module ready'");
  const frameScript = path.join(nested, 'frame-probe.js');
  fs.writeFileSync(frameScript, "parent.postMessage('asset-loaded','*')");
  const prefix = '/' + 'a'.repeat(32) + '/';
  const delivered = [];
  const server = http.createServer((req, res) => {
    try {
      if (req.url === '/web') { res.setHeader('Content-Type', 'text/html'); res.end('<h1>HTTP page</h1>'); return; }
      if (req.url.startsWith('/frame?')) {
        const asset = new URL(req.url, 'http://fixture').searchParams.get('asset');
        res.setHeader('Content-Type', 'text/html');
        res.end(`<script src="${asset}" onerror="parent.postMessage('asset-blocked','*')"></script>`); return;
      }
      if (!req.url.startsWith(prefix)) { res.writeHead(404).end(); return; }
      const file = fileURLToPath(new URL('file:///' + req.url.slice(prefix.length).split('?')[0]));
      if (!file.startsWith(workspace + path.sep)) { res.writeHead(403).end(); return; }
      delivered.push(file);
      res.setHeader('Content-Type', ({ '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml' })[path.extname(file)] || 'text/plain');
      res.setHeader('Access-Control-Allow-Origin', 'null');
      res.setHeader('Cache-Control', 'no-store');
      res.end(fs.readFileSync(file));
    } catch { res.writeHead(403).end(); }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  const base = origin + prefix;
  setBrowserDataRoot(path.join(temp, 'data'));
  const win = new BaseWindow({ show: false, width: 1200, height: 800 });
  const view = new WebContentsView(); win.contentView.addChildView(view);
  const browser = new NativeBrowser(win, origin); browser.addViewHost(view);
  const identity = { username: 'host', workspace_id: 'fixture', conversation_id: 'resources', remote: true };
  let seq = 0;
  const call = (op, args, extra = {}) => browser.ai.call({ call_id: `resource-${++seq}`, identity, op, args, file_urls: [url], file_resource_base: base, allowed_sites: [url], ...extra });
  try {
    const result = await call('navigate', { url });
    console.log('NAV ' + JSON.stringify(result));
    check('external classic JS', result.snapshot?.text.includes('External JS ready'));
    const tab = [...browser.tabs.values()][0];
    tab.view.webContents.on('console-message', (_e, ...args) => console.log('PAGE ' + args.join(' ')));
    const style = await tab.view.webContents.executeJavaScript("JSON.stringify([getComputedStyle(document.querySelector('#css')).color,getComputedStyle(document.querySelector('#css')).borderTopWidth])");
    check('CSS and relative import', style === '["rgb(12, 34, 56)","7px"]');
    check('CSS relative image', delivered.some(file => file.endsWith('pixel.svg')));
    check('module relative import', result.snapshot?.text.includes('Module ready'));
    await wait(4800);
    const delayed = await call('snapshot', {});
    check('delayed script after tool return', delayed.snapshot.text.includes('Delayed JS ready'));
    const frameAsset = base + new URL(pathToFileURL(frameScript)).pathname.slice(1);
    await tab.view.webContents.executeJavaScript(`addEventListener('message', e => globalThis.frameResult = e.data); const f=document.createElement('iframe'); f.src=${JSON.stringify(origin + '/frame?asset=' + encodeURIComponent(frameAsset))}; document.body.append(f);`);
    await wait(1200);
    check('HTTP iframe cannot inherit file access', await tab.view.webContents.executeJavaScript('globalThis.frameResult === "asset-blocked"') && !delivered.includes(frameScript));
    await call('navigate', { url: origin + '/web' });
    const count = delivered.length;
    const blocked = await tab.view.webContents.executeJavaScript(`fetch(${JSON.stringify(base + new URL(url).pathname.slice(1))}).then(r=>r.text()).then(()=>false,()=>true)`);
    check('HTTP page cannot use local capability', blocked && delivered.length === count);
  } finally {
    browser.dispose(); win.destroy(); server.close();
    fs.writeFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), 'electron-results.json'), JSON.stringify(checks, null, 2));
  }
  app.exit(0);
}).catch(error => { console.error(error.stack); app.exit(1); });
