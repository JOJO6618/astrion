import { stopDesktop } from './windows-desktop.js';
import { app, ipcMain, shell, globalShortcut } from 'electron';
import { randomUUID } from 'node:crypto';
import path from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { computerUseSupported } from '../platform.js';
import { Platform, fail } from './platform.js';
import { Policy, identity } from './policy.js';
import { Controller, errorResult } from './controller.js';
import { Previews } from './previews.js';
import { ComputerPermissions } from './permissions.js';
import { release, recover, detachedDisplays } from './release.js';
import { manage } from './management.js';

let service;
// Never block the main thread or the takeover controls with a modal alert.
// Bind consent to a live request, not a bundle ID supplied by a renderer.
const prompts = new Map();
async function consent(target, signal, key) {
  const s = service.get(key);
  if (signal.aborted || prompts.has(key)) return 0;
  return new Promise((resolve) => {
    const data = {
      id: randomUUID(),
      kind: ['desktopAccess', 'adminAccess'].includes(target.kind) ? target.kind : undefined,
      displayNumber: target.displayNumber,
      name: target.name,
      path: target.path,
      bundle: target.bundle
    };
    const finish = (choice) => {
      if (prompts.get(key)?.data !== data) return;
      signal.removeEventListener('abort', abort);
      prompts.delete(key);
      resolve(choice);
      service.view.update(s);
    };
    const abort = () => finish(0);
    signal.addEventListener('abort', abort, { once: true });
    prompts.set(key, { data, finish });
    service.view.update(s);
  });
}
function get() {
  if (service) return service;
  if (!computerUseSupported()) fail('unsupported_platform');
  const dir = app.isPackaged
    ? path.join(process.resourcesPath, 'computer-use')
    : fileURLToPath(new URL('../../.cache/computer-use/', import.meta.url));
  const platform = new Platform(dir, () => app.getAppMetrics().map(({ pid }) => pid));
  if (!fs.existsSync(platform.host) || (platform.windows && !fs.existsSync(platform.executor)))
    fail('computer_driver_missing');
  const policy = new Policy(path.join(app.getPath('userData'), 'computer-use.json'), consent);
  const view = new Previews(platform, policy);
  service = new Controller(platform, policy, view);
  if (platform.windows)
    view.armStop = (stop) => {
      if (!globalShortcut.register('Escape', stop)) fail('desktop_stop_unavailable');
      return () => globalShortcut.unregister('Escape');
    };
  service.permissions = new ComputerPermissions(platform, (url) => shell.openExternal(url));
  app.once('before-quit', () => {
    service.interrupt();
    platform.shutdownAdmin();
    service.permissions.close();
    view.dispose();
    for (const key of platform.drivers.keys()) platform.close(key);
    for (const lease of service.virtual.values()) lease.child.stdin.end();
  });
  return service;
}
export async function handleComputer(op, payload) {
  try {
    const d = get();
    switch (op) {
      case 'probe': {
        const key = identity(payload),
          first = !d.policy.data.sessions[key];
        const result = d.policy.probe(payload);
        if (first && d.sessions.has(key)) d.view.update(d.sessions.get(key));
        return { enabled: result.enabled };
      }
      case 'call':
        return await d.call(payload);
      case 'cancel':
        return d.cancel(payload.id);
      case 'release':
        return await release(d, identity(payload));
      default:
        fail('unknown_endpoint');
    }
  } catch (error) {
    return errorResult(error);
  }
}
export function registerComputer(fromContent, fromSettings) {
  if (!computerUseSupported()) return;
  ipcMain.handle('computer:manage', async (event, op, args = {}) => {
    try {
      if (!fromContent(event)) fail('untrusted_view');
      const d = get();
      if (['configure', 'settings', 'permissions', 'privacy', 'recover'].includes(op)) {
        if (!fromSettings(event)) fail('settings_required');
        if (d.platform.windows && ['permissions', 'privacy', 'recover'].includes(op))
          fail('unsupported_action');
        if (op === 'permissions') return await d.permissions.check();
        if (op === 'privacy') return await d.permissions.open(event.sender, args);
        if (op === 'recover') await recover(d, args.id);
        if (op === 'configure') {
          if (args.scope || args.revoke) {
            d.interrupt();
            if (d.platform.windows)
              for (const s of d.sessions.values()) if (s.share) stopDesktop(d, s);
          }
          d.policy.update(args);
        }
        return {
          ...d.policy.config(),
          detached: d.platform.windows ? [] : await detachedDisplays(d)
        };
      }
      if (op === 'default') return { enabled: d.policy.config().enabled };
      if (op === 'draft') return { ticket: d.policy.draft(args.workspace, args.value) };
      if (op === 'unwatch') {
        d.view.unwatch(event.sender);
        return {};
      }
      if (op === 'ack') {
        d.view.ack(event.sender, args.id);
        return {};
      }
      const s = d.get(identity(args));
      if (op === 'watch') {
        d.view.watch(event.sender, s, args.visible === true);
        return {};
      }
      if (d.view.watchers.get(event.sender)?.s !== s) fail('detached_view');
      if (op === 'decide') {
        const pending = prompts.get(s.key);
        if (
          !pending ||
          pending.data.id !== args.id ||
          ![0, 1, 2].includes(args.choice) ||
          !d.view.watchers.get(event.sender)?.visible
        )
          fail('expired_permission');
        pending.finish(args.choice);
        return { ok: true };
      }
      if (op === 'summary') {
        const summary = await manage(d, s, op, args);
        return { ...summary, approval: prompts.get(s.key)?.data };
      }
      return await manage(d, s, op, args);
    } catch (error) {
      return errorResult(error);
    }
  });
}
