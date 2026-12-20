import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { resolve } from 'node:path';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
const p = new Platform(resolve('desktop-electron/.cache/computer-use'));
const screens = async () => (await p.native('inventory')).screens;
const before = (await screens()).map((d) => d.id);
console.log('TCC', await p.native('status'));
let d;
try {
  d = await p.display(1280, 800, 2, 'Astrion Test Desktop');
  const r = (await screens()).find((t) => t.id === d.id);
  console.log('Test display', r?.id, r?.scale, r?.serial === d.serial, r?.pixel_width, !!r?.uuid);
  assert(
    !before.includes(d.id) &&
      r.uuid &&
      r.scale === 2 &&
      r.pixel_width === 2560 &&
      r.serial === d.serial
  );
  const inv = await p.native('inventory');
  const b = r.bounds;
  for (const row of inv.windows) {
    const w = row.bounds;
    if (
      w.x >= b.x + b.width ||
      w.y >= b.y + b.height ||
      w.x + w.width <= b.x ||
      w.y + w.height <= b.y
    )
      continue;
    const app = inv.apps.find((a) => a.pid === row.pid);
    const system = [
      'com.apple.dock',
      'com.apple.finder',
      'com.apple.WindowManager',
      'com.apple.wallpaper.agent',
      'com.astrion.desktop'
    ];
    console.log(
      'intersection',
      system.includes(app?.bundle) ? app.bundle : 'other',
      Boolean(app?.bundle),
      row.onScreen,
      app?.hidden,
      w.x,
      w.y,
      w.width,
      w.height
    );
  }
  await p.cua('test', 'check_permissions', { prompt: false });
  console.log('MCP connected');
} finally {
  p.close('test');
  await d?.close();
  await delay(600);
  assert.deepEqual(
    (await screens()).map((d) => d.id),
    before
  );
  console.log('Original screens restored');
}
