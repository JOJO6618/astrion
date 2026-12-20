// Windows only. Only the temporary form is visible to Controller. No raw clicks, typing, clipboard or elevation.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';

const temp = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-selection-')));
const exe = path.join(temp, 'Selection.exe');
const dir = path.resolve(process.argv[2] || 'desktop-electron/.cache/computer-use');
const p = new Platform(dir);
const meta = { workspace: 'selection-test', conversation: 'lab', readonly: false };
const key = identity(meta);
let child,
  seq = 0,
  grants = 0;
const matches = (a) =>
  a.pid === child.pid && a.path.toLowerCase() === exe.toLowerCase() && !a.admin_target;
const policy = new Policy(null, async (a) => {
  assert.ok(matches(a));
  grants++;
  return 1;
});
policy.data.sessions[key] = { enabled: true };
const d = new Controller(p, policy, { update() {} });
const inventory = d.inventory.bind(d);
d.inventory = async (...args) => {
  const inv = await inventory(...args);
  inv.apps = inv.apps.filter(matches);
  inv.windows = inv.windows.filter((w) => inv.apps.includes(w.app));
  return inv;
};
const call = (action, args) =>
  d.call({ ...meta, id: String(++seq), request: { action, arguments: args } });
const ok = async (action, args) => {
  const r = await call(action, args);
  assert.ok(r.success, `${action} ${r.code} ${r.driver_code || ''} ${r.error || ''}`);
  return r;
};
try {
  execFileSync('C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe', [
    '/nologo',
    '/target:winexe',
    '/r:System.Windows.Forms.dll',
    '/r:System.Drawing.dll',
    '/lib:C:/Windows/Microsoft.NET/Framework64/v4.0.30319/WPF',
    '/r:WindowsBase.dll,WindowsFormsIntegration.dll,PresentationCore.dll,PresentationFramework.dll',
    '/r:System.Xaml.dll',
    '/out:' + exe,
    path.join(import.meta.dirname, 'Selection.cs')
  ]);
  child = spawn(exe, [], { stdio: ['pipe', 'pipe', 'inherit'] });
  const io = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const ready = await io.next();
  assert.ok(!ready.done, 'fixture closed before Windows granted foreground');
  const hwnd = Number(ready.value);
  assert.ok(Number.isSafeInteger(hwnd) && hwnd > 0, 'invalid fixture window');
  const check = async (op, start, len) => {
    child.stdin.write(op + '\n');
    assert.deepEqual(
      String((await io.next()).value)
        .split(' ')
        .map(Number),
      [start, len, 1]
    );
  };
  const win = (await d.inventory(d.get(key))).windows.find(
    (w) => w.pid === child.pid && w.id === hwnd
  );
  assert.ok(win, 'missing test window');
  const window_ref = win.ref;
  assert.ok(win.foreground && window_ref && matches(win.app), 'fixture must own foreground');
  p.ensureAdmin = p.adminCua = () => assert.fail('No elevation in the test');
  const dispatch = d.dispatch.bind(d);
  d.dispatch = async (context, action, args) => {
    assert.ok(['snapshot', 'select_text'].includes(action));
    assert.equal(args.window_ref, window_ref);
    const now = (await d.inventory(context.s)).windows.find((w) => w.ref === window_ref);
    assert.ok(
      now?.foreground && now.id === hwnd && now.pid === child.pid && matches(now.app),
      'fixture lost foreground'
    );
    return dispatch(context, action, args);
  };
  {
    const focused = await ok('select_text', { window_ref, text: 'test' });
    assert.equal(focused.verified, true);
    await check('plain', 4, 4);
    console.log('focused field chosen among multiple controls');
  }
  const snapshot = await ok('snapshot', { window_ref });
  const driver = p.drivers.get(key);
  const rpc = driver.rpc.bind(driver);
  driver.rpc = async (...args) => {
    const result = await rpc(...args);
    if (args[1]?.name === 'select_text' && result.isError)
      console.log(
        'fixture selection diagnostic',
        result.structuredContent?.code,
        result.content?.[0]?.text?.slice(0, 230)
      );
    return result;
  };
  const edits = snapshot.elements.filter((e) => ['Edit', 'Document'].includes(e.role));
  console.log(
    'fixture elements',
    edits.map((e) => [e.role, e.automation_id, e.label, Boolean(e.element_ref)])
  );
  const plain = edits.find((e) => e.automation_id === 'plain' || e.label === 'Fixture Plain');
  const rich = edits.find((e) => e.automation_id === 'rich' || e.label === 'Fixture Rich');
  const secret = edits.find((e) => e.is_password);
  const wpf = edits.find((e) => e.automation_id === 'wpf' || e.label === 'Fixture WPF');
  const multi = edits.find((e) => e.automation_id === 'multi' || e.label === 'Fixture Lines');
  assert.ok([plain, rich, secret, wpf, multi].every((e) => e?.element_ref));
  const select = async (el, params, location, length, op) => {
    const r = await ok('select_text', { window_ref, element_ref: el.element_ref, ...params });
    assert.equal(r.verified, true);
    assert.deepEqual([r.location, r.length], [location, length]);
    await check(op, location, length);
  };
  const fields = [
    [wpf, 'wpf'],
    [plain, 'plain'],
    [rich, 'rich']
  ];
  // Shorter repeat run when foreground was lost after WPF and plain passed.
  const richOnly = process.argv[3] === '--rich-script';
  for (const [el, op] of fields) {
    if (richOnly && op !== 'rich') continue;
    await select(el, { text: 'test', occurrence: 2 }, 9, 4, op);
    await select(el, { text: '中🚀' }, 0, 3, op);
    await select(el, { location: 1, length: 2 }, 1, 2, op);
    await select(el, { location: 3, length: 0 }, 3, 0, op);
    await select(el, { all: true }, 0, 13, op);
    for (const [params, code] of [
      [{ text: 'not found' }, 'text_not_found'],
      [{ location: 2, length: 1 }, 'invalid_text_range']
    ]) {
      const error = await call('select_text', {
        window_ref,
        element_ref: el.element_ref,
        ...params
      });
      assert.equal(error.code, code);
      assert.equal(error.dispatch, 'not_dispatched');
      assert.equal(p.drivers.get(key), driver, 'selection refusal must preserve snapshot tokens');
      await check(op, 0, 13);
    }
    console.log(
      op,
      'exact selection readback, caret, missing text, UTF-16 and unchanged content passed'
    );
  }
  await select(multi, { text: 'test', occurrence: 2 }, 13, 4, 'multi');
  await select(multi, { all: true }, 0, 17, 'multi');
  console.log('multiline RichEdit verified');
  assert.equal(
    (await call('select_text', { window_ref, element_ref: secret.element_ref, all: true })).code,
    'protected_text_field'
  );
  const script = `const window_ref=${JSON.stringify(window_ref)};
 const state=desktop('snapshot',{window_ref});
 const edit=state.elements.find(e=>e.automation_id==='plain'||e.label==='Fixture Plain');
 if(!edit)throw Error('no editor');
 const results=[];
 for(const occurrence of [1,2])results.push(desktop('select_text',{window_ref,element_ref:edit.element_ref,text:'test',occurrence}).location);
 return results;`;
  const r = await ok('run_script', { script });
  assert.deepEqual(r.value, [4, 9]);
  assert.equal(r.completed.length, 3);
  assert.equal(grants, 1);
  await check('plain', 9, 4);
  console.log('real QuickJS, snapshot, two selections, one app approval, no text change');
} finally {
  p.close(key);
  if (child?.exitCode === null) {
    const done = once(child, 'exit');
    child.stdin.end('quit\n');
    await done;
  }
  fs.rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
