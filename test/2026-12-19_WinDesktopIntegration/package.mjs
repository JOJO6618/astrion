// Windows x64. No launch or input. Do not print titles, file names, or arguments from the inventory.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { verifyPackage } from '../../desktop-electron/src/computer-use/windows-apps.js';
import { verifyWindowsDriver } from '../../desktop-electron/scripts/build_computer_windows.mjs';

const root = path.resolve('output/windows-electron/build/win-unpacked/resources');
const asar = createRequire(path.resolve('desktop-electron/package.json'))('@electron/asar');
const dir = path.join(root, 'computer-use');
verifyWindowsDriver(dir);
const helper = fs.readFileSync(path.join(root, 'astrion-windows-helper.exe'));
for (const name of ['cua-driver.exe', 'cua-driver-uia.exe']) {
  const digest = createHash('sha256').update(fs.readFileSync(path.join(dir, name))).digest('hex');
  assert.ok(helper.includes(digest), `missing pinned digest for ${name}`);
}
console.log('Cua and UIA digests matched the native helper');
const files = fs.readdirSync('desktop-electron/src/computer-use');
for (const f of files) {
  const name = path.join('src/computer-use', f);
  assert.ok(
    asar
      .extractFile(path.join(root, 'app.asar'), name)
      .equals(fs.readFileSync(path.join('desktop-electron', name))),
    name
  );
}
for (const [file, original] of [
  ['astrion-windows-helper.exe', 'desktop-electron/.cache/astrion-windows-helper.exe'],
  ['computer-use/cua-driver.exe', 'desktop-electron/.cache/computer-use/cua-driver.exe'],
  ['runtime/rust/agentskills/computer-use/SKILL.md', 'agentskills/computer-use/SKILL.md'],
  ['runtime/rust/static/dist/.vite/manifest.json', 'static/dist/.vite/manifest.json'],
  [
    'runtime/rust/astrion-headless.exe',
    'desktop-electron/.cache/windows-rust-target/x86_64-pc-windows-msvc/release/astrion-headless.exe'
  ]
])
  assert.ok(fs.readFileSync(path.join(root, file)).equals(fs.readFileSync(original)), file);
console.log('ASAR, manifest and executables matched', files.length);
if (process.argv.includes('--files-only')) process.exit(0);
const p = new Platform(dir);
const info = { workspace: 'fixture', conversation: 'package', readonly: true };
const key = identity(info);
const policy = new Policy(null, async () => 0);
policy.data.sessions[key] = { enabled: true };
const d = new Controller(p, policy, { update() {} });
try {
  const status = await p.native('status');
  assert.ok(status.window_capture && status.display_capture && status.desktop_ready);
  const inv = await p.native('inventory');
  const bar = inv.windows.find(
    (w) =>
      w.class === 'Shell_TrayWnd' &&
      inv.apps.some(
        (a) =>
          a.pid === w.pid &&
          a.path.toLowerCase() === path.join(process.env.SystemRoot, 'explorer.exe').toLowerCase()
      )
  );
  assert.ok(bar);
  const list = await p.cua(key, 'list_windows', { pid: bar.pid });
  assert.ok(list.data.windows.some((t) => t.window_id === bar.id));
  const tree = await p.cua(key, 'get_window_state', {
    pid: bar.pid,
    window_id: bar.id,
    tree_format: 'elements',
    include_accessibility_tree: true,
    include_screenshot: false,
    max_elements: 500
  });
  assert.ok(tree.data.elements.length > 0 && !tree.png);
  console.log(
    'taskbar UIA',
    tree.data.elements.length,
    'buttons',
    tree.data.elements.filter((e) => e.role === 'Button').length
  );
  const overlay=execFileSync('python',['-B','-c',`import win32gui as g,win32process as p,sys
H=[]
g.EnumWindows(lambda h,_: H.append(h) if g.GetClassName(h)=='Cua.AgentCursorOverlay' and p.GetWindowThreadProcessId(h)[1]==int(sys.argv[1]) else None,None)
print(len(H))`,String(p.drivers.get(key).io.child.pid)],{encoding:'utf8',windowsHide:true});
  assert.equal(overlay.trim(),'0');
  console.log('no Cua cursor window');
  if (process.argv.includes('--local-catalog')) {
    let ref;
    for (const app of ['记事本', 'notepad.exe', '原神', '米哈游启动器']) {
      const r = await d.call({
        ...info,
        id: app,
        request: { action: 'list', arguments: { app, include_installed: true } }
      });
      assert.ok(r.success && r.installed[0]?.launch_ref, app);
      assert.ok(r.installed.every((row) => row.kind !== 'maintenance' || !row.launch_ref));
      if (app === '记事本') ref = r.installed[0].launch_ref;
      if (app === 'notepad.exe') assert.equal(r.installed[0].launch_ref, ref);
      console.log(app, r.installed.filter((v) => v.launchable).length, r.errors);
    }
    await verifyPackage(d.get(key).catalog.rows.find((row) => row.launch_ref === ref));
    console.log('registered package reverified');
  }
} finally {
  p.close(key);
}
