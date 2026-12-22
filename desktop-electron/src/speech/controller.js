import { app, ipcMain, shell, webContents } from 'electron';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { readFileSync, writeFileSync, renameSync } from 'node:fs';
import path from 'node:path';
import { createSpeechSession, speechPreferences } from './session.js';
import { createSpeechPermissions } from './permissions.js';

let session;
export function cancelSpeech(sender) { if (sender) session?.cancel(sender); }

export function registerSpeech({ origin, quick, quickURL, isManagedView }) {
  if (process.platform !== 'darwin' || session) return;
  const settingsPath = path.join(app.getPath('userData'), 'speech.json');
  let prefs = speechPreferences();
  try { prefs = speechPreferences(JSON.parse(readFileSync(settingsPath, 'utf8'))); }
  catch (error) { if (error.code !== 'ENOENT') console.warn('[speech] Cannot read preferences'); }
  function trusted(wc) {
    if (!wc || wc.isDestroyed()) return false;
    if (wc === quick) return wc.getURL() === quickURL;
    if (!isManagedView?.(wc) || !wc.getURL().startsWith(origin + '/')) return false;
    const route = new URL(wc.getURL()).pathname;
    return /^\/(?:asta|chat|settings(?:\/.*)?)$/.test(route) ||
      /^\/(?:chat\/)?(?:new|(?:conv_)?(?:\d{8}_\d{6}_\d{3}|(?:import|asta_dispatch)_[a-f0-9]{32}))$/.test(route);
  }
  function deliver(wc, packet) {
    if (trusted(wc)) wc.send('speech:event', packet);
  }
  let native, fnOwner;
  function receive(json) {
    const packet = JSON.parse(json);
    if (packet.type === 'permission-result') return permissions.complete(packet.id);
    if (packet.type.startsWith('fn-')) {
      if (packet.type === 'fn-down') {
        fnOwner = webContents.getFocusedWebContents();
        if (!trusted(fnOwner)) { fnOwner = null; return; }
      }
      deliver(fnOwner, packet);
      if (packet.type !== 'fn-down') fnOwner = null;
    } else session.receive(packet);
  }
  const command = packet => JSON.parse(native.command(JSON.stringify(packet), receive));
  const permissions = createSpeechPermissions(command);
  session = createSpeechSession(command, deliver);
  try {
    const folder = app.isPackaged ? process.resourcesPath : fileURLToPath(new URL('../../.cache/', import.meta.url));
    native = createRequire(import.meta.url)(path.join(folder, 'speech.node'));
    command({ type: 'init' });
  } catch (error) {
    console.warn('[speech] Failed to load the macOS speech module:', error.message);
    native = null;
  }
  app.on('browser-window-blur', () => {
    if (!fnOwner) return;
    deliver(fnOwner, { type: 'fn-interrupt' });
    fnOwner = null;
    command({ type: 'blur' });
  });
  app.once('before-quit', () => session.cancel());
  ipcMain.handle('speech:request', (event, type, value) => {
    const wc = event.sender;
    if (!trusted(wc) || event.senderFrame !== wc.mainFrame) throw new Error('Untrusted speech sender');
    const settings = wc !== quick && /^\/settings(?:\/|$)/.test(new URL(wc.getURL()).pathname);
    if (type === 'preferences') return { preferences: prefs };
    if (!native) return { error: 'unavailable' };
    if (type === 'info' && settings) return { preferences: prefs, ...command({ type, language: prefs.language }) };
    if (type === 'authorize' && settings && wc.isFocused()) return permissions.request(value);
    if (type === 'privacy' && settings && ['microphone', 'speech'].includes(value)) {
      const pane = value === 'speech' ? 'SpeechRecognition' : 'Microphone';
      return shell.openExternal(`x-apple.systempreferences:com.apple.preference.security?Privacy_${pane}`);
    }
    if (type === 'configure' && settings) {
      const next = speechPreferences({ ...prefs, ...value });
      const info = command({ type: 'info', language: next.language });
      if (next.language && !info.languages.includes(next.language)) return { error: 'language' };
      const tmp = `${settingsPath}.${process.pid}.tmp`;
      writeFileSync(tmp, JSON.stringify(next), { mode: 0o600 });
      renameSync(tmp, settingsPath);
      prefs = next;
      session.cancel();
      for (const target of webContents.getAllWebContents()) deliver(target, { type: 'preferences', preferences: prefs });
      return { ...info, preferences: prefs };
    }
    if (settings || !['start', 'stop', 'cancel'].includes(type)) throw new Error('Invalid speech command');
    if (type === 'start' && !wc.isFocused()) return { error: 'cancelled' };
    if (type === 'start' && permissions.busy) return { error: 'busy' };
    return { error: session.handle(wc, type, value, prefs) };
  });
}
