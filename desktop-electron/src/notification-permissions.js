import { app, Notification, shell } from 'electron';
import { execFile } from 'node:child_process';
import { createRequire } from 'node:module';
import { release } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { windowsHelper } from './windows/native-helper.js';

const runHelper = promisify(execFile);
const require = createRequire(import.meta.url);
const desktop = fileURLToPath(new URL('../', import.meta.url));
const states = new Set(['authorized', 'denied', 'notDetermined']);
let windowsAppId;

export function setWindowsNotificationIdentity(experimental) {
  if (process.platform !== 'win32') return;
  // Match the AppUserModelID installed on the application's Start menu shortcut.
  windowsAppId = experimental ? 'com.astrion.desktop.rust-experiment' : 'com.astrion.desktop';
  app.setAppUserModelId(windowsAppId);
}

function settingsUrl() {
  if (process.platform === 'win32') return 'ms-settings:notifications';
  if (process.platform !== 'darwin') return null;
  const modern = Number.parseInt(release(), 10) >= 22;
  return modern
    ? 'x-apple.systempreferences:com.apple.Notifications-Settings.extension'
    : 'x-apple.systempreferences:com.apple.preference.notifications';
}

export async function notificationPermission() {
  const canOpenSettings = settingsUrl() !== null;
  if (!canOpenSettings || !Notification.isSupported()) {
    return { status: 'unsupported', canOpenSettings: false };
  }
  try {
    let status;
    if (process.platform === 'darwin') {
      const directory = app.isPackaged ? process.resourcesPath : path.join(desktop, '.cache');
      const addon = require(path.join(directory, 'notification-permission.node'));
      status = await addon.getPermission();
    } else if (windowsAppId) {
      const { stdout } = await runHelper(windowsHelper(), ['notification-permission', windowsAppId], {
        windowsHide: true, timeout: 5000, encoding: 'utf8',
      });
      status = stdout.trim();
    }
    return { status: states.has(status) ? status : 'unknown', canOpenSettings };
  } catch {
    return { status: 'unknown', canOpenSettings };
  }
}

export async function openSystemNotificationSettings() {
  const url = settingsUrl();
  if (!url) throw new Error('System notification settings are unavailable');
  await shell.openExternal(url);
}
