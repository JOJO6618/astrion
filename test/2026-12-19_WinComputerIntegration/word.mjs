import assert from 'node:assert/strict';
import path from 'node:path';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';

const [pid, hwnd, marker] = process.argv.slice(2);
assert.match(marker, /^Astrion[0-9a-f]{10}$/);
const platform = new Platform(path.resolve('desktop-electron/.cache/computer-use'));
const info = { workspace: 'temporary', conversation: marker, readonly: false };
const key = identity(info);
const policy = new Policy(null, async app => app.pid === +pid && app.bundle === 'winword.exe' ? 1 : 0);
policy.data.sessions[key] = { enabled: true };
const d = new Controller(platform, policy, { update() {}, pointer() {} });
const s = d.get(key);
async function run(action, args) {
  const reply = await d.call({ ...info, id: action, request: { action, arguments: args, delivery: 'background' } });
  assert.ok(reply.success, `${action} ${reply.code}`);
  return reply;
}
try {
  const verify = async () => {
    const inv = await d.inventory(s);
    const w = inv.windows.find(t => t.pid === +pid && t.id === +hwnd);
    assert.ok(w?.title.includes(marker) && w.app.bundle === 'winword.exe');
    return w.ref;
  };
  const window_ref = await verify();
  const snapshot = await run('snapshot', { window_ref, limit: 800 });
  const bold = snapshot.elements.filter(e => e.automation_id === 'Bold' && e.element_ref);
  assert.equal(bold.length, 1);
  assert.equal(await verify(), window_ref);
  const result = await run('click', { window_ref, element_ref: bold[0].element_ref });
  console.log('Word', snapshot.elements.length, result.delivery, result.dispatch);
} finally {
  platform.close(key);
}
