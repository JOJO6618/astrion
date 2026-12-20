import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { Windows } from '../../desktop-electron/src/computer-use/windows.js';
import { manage } from '../../desktop-electron/src/computer-use/management.js';
import { Policy } from '../../desktop-electron/src/computer-use/policy.js';

async function displayFixture() {
  const s = { key: 'session', refs: new Map(), marks: new Map(), touched: new Set() };
  const screen = (id, x) => ({
    id,
    uuid: `screen-${id}`,
    serial: id + 10,
    scale: 1,
    builtin: id === 1,
    primary: id === 1,
    bounds: { x, y: 0, width: 1280, height: 800 }
  });
  const window = (id, x) => ({
    pid: 1234,
    id,
    title: '',
    onScreen: false,
    bounds: { x, y: 42, width: 400, height: 200 }
  });
  const data = {
    apps: [{ pid: 1234, instance: 'test', known: true }],
    screens: [screen(1, 0)],
    windows: [window(1, 3000), window(2, 50)]
  };
  const state = { ids: [2], queries: 0, closed: false };
  const child = new EventEmitter();
  const policy = new Policy(null, async () => 1);
  const platform = {
    async native(op, args) {
      if (op === 'inventory') return structuredClone(data);
      assert.equal(op, 'window_membership');
      assert.deepEqual(args, { pid: 1234, instance: 'test' });
      state.queries++;
      if (state.unavailable) throw Error('ax_windows_unavailable');
      return { ids: state.ids };
    },
    async display() {
      data.screens.push(screen(2, 1280));
      for (const w of data.windows) w.bounds.x = 1300;
      data.windows.push(window(3, 1400));
      return {
        id: 2,
        serial: 12,
        child,
        close: async () => {
          state.closed = true;
          data.screens.pop();
          child.emit('exit');
        }
      };
    }
  };
  const d = new Windows(platform, policy, { closeDisplay() {}, update() {} });
  const c = {
    s,
    guard() {},
    authorize() {
      throw Error('unexpected move');
    }
  };
  const { display } = await d.virtualDisplay(c, await d.inventory(s), {
    operation: 'create',
    width: 1280,
    height: 800,
    scale: 1
  });
  const list = async () => {
    const inv = await d.inventory(s);
    return d.displayWindows(s, inv, inv.screens[1]);
  };
  return {
    s,
    d,
    data,
    state,
    list,
    policy,
    remove: async () =>
      d.virtualDisplay(c, await d.inventory(s), {
        operation: 'remove',
        display_ref: display.display_ref
      })
  };
}

test('parked and AX-absent surfaces do not turn an empty display into a move request', async () => {
  const { s, d, list, state, remove } = await displayFixture();
  const initial = await list();
  assert.deepEqual(
    initial.map((w) => w.id),
    [2]
  );
  assert.equal(state.queries, 1);
  const summary = await manage(d, s, 'summary', {});
  assert.deepEqual(
    summary.windows.map((w) => w.window_ref),
    [initial[0].ref]
  );
  assert.equal(
    (await d.inventory(s)).windows.length,
    3,
    'the global coordinate inventory stays intact'
  );
  await assert.rejects(remove(), /unexpected move/);
  assert(!state.closed);
  state.ids = [];
  assert((await remove()).verified);
  assert(state.closed);
});

test('unknown or partial membership never suppresses a possible real window', async () => {
  const { list, state, remove } = await displayFixture();
  state.ids = [0];
  assert.deepEqual(
    (await list()).map((w) => w.id),
    [2, 3]
  );
  state.unavailable = true;
  assert.deepEqual(
    (await list()).map((w) => w.id),
    [2, 3]
  );
  await assert.rejects(remove(), /unexpected move/);
  assert(!state.closed);
});

test('visibility, takeover and saved positions end a surface exemption', async () => {
  const { s, d, list, data, state, policy } = await displayFixture();
  const { windows } = await d.inventory(s);
  data.windows[0].onScreen = true;
  assert((await list()).some((w) => w.id === 1));
  data.windows[0].onScreen = false;
  state.ids = [1];
  assert.deepEqual(
    (await list()).map((w) => w.id),
    [1]
  );
  policy.data.held[windows[1].key] = s.key;
  d.original.set(windows[2].key, { movedBy: s.key });
  assert.deepEqual(
    (await list()).map((w) => w.id),
    [1, 2, 3]
  );
  d.virtual.get(2).owner = 'another-session';
  await assert.rejects(list(), { code: 'display_changed' });
});
