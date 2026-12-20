import { BrowserWindow, nativeImage, screen } from 'electron';
import { fileURLToPath } from 'node:url';
import { fail } from './platform.js';
import { FloatingPreview } from './floating-preview.js';

const file = (name) => fileURLToPath(new URL(name, import.meta.url));

export class Previews extends FloatingPreview {
  previews = new Map();
  crop(bytes, bounds) {
    return nativeImage.createFromBuffer(bytes).crop(bounds).toPNG().toString('base64');
  }
  closeDisplay(lease) {
    this.previews.get(lease)?.win.destroy();
  }
  async openDisplay(lease, d, all) {
    const old = this.previews.get(lease);
    if (old && !old.win.isDestroyed()) {
      if (old.win.isMinimized()) old.win.restore();
      old.win.show();
      old.win.focus();
      old.stop?.ensure();
      return;
    }
    const physical =
      all.find((t) => t.primary && t.kind === 'physical') || all.find((t) => t.kind === 'physical');
    if (!physical) fail('physical_display_missing');
    const r = physical.work,
      width = Math.floor(Math.min(r.width * 0.78, 1120)),
      height = Math.floor(
        Math.min(r.height * 0.83, (width * d.bounds.height) / d.bounds.width + 32)
      );
    const bounds = {
      width,
      height,
      x: Math.round(r.x + (r.width - width) / 2),
      y: Math.round(r.y + (r.height - height) / 2)
    };
    const win = new BrowserWindow({
      ...bounds,
      show: false,
      title: d.name,
      autoHideMenuBar: true,
      webPreferences: {
        contextIsolation: true,
        sandbox: true,
        nodeIntegration: false,
        preload: file('display.cjs')
      }
    });
    const preview = { win, stop: null };
    const current = () => this.previews.get(lease) === preview && !win.isDestroyed();
    this.previews.set(lease, preview);
    win.on('closed', () => {
      preview.stop?.();
      if (this.previews.get(lease) === preview) this.previews.delete(lease);
    });
    win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    win.webContents.on('will-navigate', (e) => e.preventDefault());
    win.webContents.on('will-attach-webview', (e) => e.preventDefault());
    win.on('moved', () => {
      if (current() && screen.getDisplayMatching(win.getBounds()).id === d.id)
        win.setBounds(bounds);
    });
    try {
      await win.loadFile(file('display.html'));
      if (!current()) return;
      win.show();
      preview.stop = this.platform.stream(
        { screen: d.id, uuid: d.uuid },
        (frame, error, retrying) => {
          if (current()) win.webContents.send('computer:screen', { frame, error, retrying });
        }
      );
    } catch (e) {
      if (current()) win.destroy();
      throw e;
    }
  }
  dispose() {
    for (const sender of this.watchers.keys()) this.unwatch(sender);
    for (const { win } of this.previews.values()) win.destroy();
  }
}
