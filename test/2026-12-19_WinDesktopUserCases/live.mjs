// Interactive Windows test. The test app alone is visible to the controller.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { setTimeout as wait } from 'node:timers/promises';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { buildCatalog } from '../../desktop-electron/src/computer-use/windows-apps.js';

const tmp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-overlay-test-')));
const launcher = path.join(tmp, 'Wrapper.exe');
const child = path.join(tmp, 'Surface.exe');
const p = new Platform(
  path.resolve('output/windows-electron/build/win-unpacked/resources/computer-use')
);
const info = { workspace: 'lab', conversation: 'overlay', readonly: false };
const key = identity(info);
const asked = [];
const sameFile = (a, b) => a.toLowerCase() === b.toLowerCase();
const policy = new Policy(path.join(tmp, 'permissions.json'), async (app) => {
  if (['desktopAccess'].includes(app.kind)) {
    asked.push(app.kind);
    return 1;
  }
  return [launcher, child].some((file) => sameFile(file, app.path)) ? 1 : 0;
});
policy.data.sessions[key] = { enabled: true };
const d = new Controller(p, policy, {
  update() {},
  pointer() {},
  crop(bytes, { x, y, width, height }) {
    return execFileSync(
      'python',
      [
        '-B',
        '-c',
        `from PIL import Image;import sys,io;im=Image.open(io.BytesIO(sys.stdin.buffer.read()));sys.stdout.buffer.write(im.crop((${x},${y},${x + width},${y + height})).tobytes())`
      ],
      { input: bytes, windowsHide: true }
    ).toString('base64');
  }
});
const s = d.get(key);
const inventory = d.inventory.bind(d);
d.inventory = async (...args) => {
  const inv = await inventory(...args);
  inv.apps = inv.apps.filter((app) => sameFile(app.path, child));
  inv.windows = inv.windows.filter((w) => inv.apps.includes(w.app));
  return inv;
};
let seq = 0;
async function call(action, args, delivery) {
  const r = await d.call({
    ...info,
    id: String(++seq),
    request: { action, arguments: args, delivery }
  });
  assert.ok(r.success, `${action} ${r.code}`);
  return r;
}
try {
  const compiler = 'C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe';
  const wrapper = path.join(tmp, 'Wrapper.cs');
  fs.writeFileSync(
    wrapper,
    'class Entry { static void Main() { System.Diagnostics.Process.Start(System.IO.Path.Combine(System.AppDomain.CurrentDomain.BaseDirectory,"Surface.exe")); } }'
  );
  for (const [output, src] of [
    [launcher, wrapper],
    [child, path.join(import.meta.dirname, 'Overlay.cs')]
  ])
    execFileSync(compiler, [
      '/nologo',
      '/target:winexe',
      '/r:System.Windows.Forms.dll',
      '/r:System.Drawing.dll',
      '/out:' + output,
      src
    ]);
  const rows = buildCatalog([{ name: 'Lab', launch_path: launcher }], {}, { apps: [] });
  assert.ok(rows[0]?.launchable);
  s.catalog = { rows, until: Date.now() + 60000 };
  const result = await call('launch_app', { launch_ref: rows[0].launch_ref });
  assert.equal(result.reason, 'possible_handoff');
  const candidate = result.candidates.find((w) => w.title === 'Astrion overlay test');
  assert.ok(candidate && !candidate.owned && !candidate.input_blocked);
  console.log(
    'handoff confirmed as observation only, Cua receipt matches child:',
    s.pendingLaunch.pid === (await d.inventory(s)).apps[0].pid
  );
  const { window_ref, display_ref } = candidate;
  // Cua can restore the prior foreground after a launch. Activate only the fixture.
  const active = await call('control_window', { window_ref, operation: 'activate' }, 'foreground');
  assert.equal(active.verified, true);
  async function capture() {
    const inv = await d.inventory(s);
    const target = inv.windows.find((w) => w.ref === window_ref);
    assert.ok(target?.foreground, 'fixture not foreground');
    assert.ok(target.screen.primary && target.bounds.height > 840, 'fixture geometry');
    const r = await call('take_screenshot', { display_ref });
    assert.ok(
      r.windows.findIndex((w) => w.window_ref === window_ref) >= 2,
      'two overlays must be above the target'
    );
    return r.image.capture_ref;
  }
  await capture();
  await call('connect', { window_ref });
  const capture_ref = await capture();
  const driver = p.drivers.get(key);
  const rpc = driver.rpc.bind(driver);
  driver.rpc = async (...args) => {
    const reply = await rpc(...args);
    if (reply.isError)
      console.log(
        'fixture driver failure',
        reply.structuredContent?.code,
        reply.content?.[0]?.text?.match(
          /SendInput inserted fewer|foreground_unavailable|desktop_[a-z_]+|pointer_changed|user_in_control|unknown argument/g
        )
      );
    return reply;
  };
  const click = await call('click', {
    display_ref,
    window_ref,
    capture_ref,
    x: 37,
    y: 815,
    count: 2
  });
  assert.equal(click.dispatch, 'dispatched_unverified');
  assert.deepEqual(asked, ['desktopAccess']);
  const proof = path.join(tmp, 'double.txt');
  for (let i = 0; i < 16 && !fs.existsSync(proof); i++) await wait(50);
  assert.equal(fs.readFileSync(proof, 'utf8'), '1');
  assert.equal(fs.readFileSync(path.join(tmp, 'received.txt'), 'utf8').trim(), '37,815 37,815');
  console.log('two layered overlays, one desktop consent, one real double-click received');
} finally {
  const received = path.join(tmp, 'received.txt');
  if (fs.existsSync(received))
    console.log('fixture button downs', fs.readFileSync(received, 'utf8'));
  p.close(key);
  fs.writeFileSync(path.join(tmp, 'stop'), '');
  for (let i = 0; i < 40 && (await d.inventory(s)).apps.length; i++) await wait(50);
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
}
