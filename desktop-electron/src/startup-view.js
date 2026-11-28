import path from 'node:path';
import { WebContentsView } from 'electron';

export function createStartupView(window, staticRoot, theme, surfaceColor) {
  const view = new WebContentsView({
    webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false }
  });
  view.setBackgroundColor(surfaceColor);
  view.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  view.webContents.on('will-navigate', event => event.preventDefault());
  window.contentView.addChildView(view);
  const startup = {
    loaded: false,
    layout() {
      const { width, height } = window.getContentBounds();
      view.setBounds({ x: 0, y: 0, width, height });
    },
    raise() {
      if (window.contentView.children.at(-1) !== view) window.contentView.addChildView(view);
    },
    dispose() {
      if (!window.isDestroyed()) window.contentView.removeChildView(view);
      if (!view.webContents.isDestroyed()) view.webContents.close();
    },
    ready: view.webContents.loadFile(path.join(staticRoot, 'dist/startup/index.html'), { query: { theme } })
  };
  startup.layout();
  return startup;
}
