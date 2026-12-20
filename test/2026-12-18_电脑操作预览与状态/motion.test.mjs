import { test } from 'node:test';
import { setImmediate as settle } from 'node:timers/promises';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';
import { nextTick, reactive, ref, shallowRef, watch } from 'vue';

const src = new URL('../../static/src/components/computer-use/usePreview.ts', import.meta.url);
const { outputText } = ts.transpileModule(readFileSync(src, 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
});

function setup() {
  const store = reactive({
    epoch: 1,
    key: 'A',
    conversation: 'A',
    available: true,
    info: { current: 'one' },
    refresh() {},
    args() {
      return { conversation: this.conversation };
    }
  });
  const clock = { now: 10000, active: true, reduced: false };
  const document = Object.assign(new EventTarget(), { hidden: false });
  const events = Object.assign(new EventTarget(), { setInterval: () => 1 });
  const animations = [],
    acknowledgements = [],
    frames = new Map();
  let receive, unmount, change;
  events.astrionComputer = {
    listen(handler) {
      receive = handler;
      return () => {
        receive = null;
      };
    }
  };
  const modules = {
    vue: {
      nextTick,
      ref,
      watch,
      onMounted: (f) => f(),
      onBeforeUnmount: (f) => {
        unmount = f;
      }
    },
    '@/app/methods/ui/viewVisibility': {
      isViewVisible: () => clock.active,
      onViewVisibilityChange: (f) => {
        change = f;
        return () => {
          change = null;
        };
      }
    },
    '@/stores/computerUse': {
      useComputerStore: () => store,
      computerRequest: async (op, args) => {
        if (op === 'ack') acknowledgements.push(args.id);
      }
    }
  };
  const exports = {};
  runInNewContext(
    outputText,
    {
      exports,
      require: (name) => modules[name],
      document,
      window: events,
      clearInterval() {},
      Date: { now: () => clock.now },
      matchMedia: () => ({ matches: clock.reduced }),
      Image: class {
        decode() {
          return new Promise((resolve) => frames.set(this.src.split(',')[1], resolve));
        }
      }
    },
    { filename: src.pathname }
  );
  function element() {
    return {
      style: {},
      animate(path, options) {
        const animation = {
          path,
          options,
          currentTime: 0,
          cancel() {
            this.cancelled = true;
          }
        };
        animation.finished = new Promise((done) => {
          animation.finish = done;
        });
        animations.push(animation);
        return animation;
      }
    };
  }
  const pointer = shallowRef(element());
  const preview = exports.usePreview(pointer);
  const motion = (seq, age, args = {}) =>
    receive({
      key: 'A',
      type: 'motion',
      ref: 'one',
      seq,
      startedAt: clock.now - age,
      ms: 175,
      x: 0.8,
      y: 0.25,
      fromX: 0.1,
      fromY: 0.2,
      id: `m${seq}`,
      ...args
    });
  const frame = (id, args = {}) =>
    receive({ key: store.key, ref: 'one', type: 'frame', id, frame: id, ...args });
  return {
    preview,
    store,
    pointer,
    animations,
    acknowledgements,
    clock,
    motion,
    frame,
    frames,
    element,
    focus: () => events.dispatchEvent(new Event('focus')),
    visible(value) {
      clock.active = value;
      change();
    },
    hidden(value) {
      document.hidden = value;
      document.dispatchEvent(new Event('visibilitychange'));
    },
    dispose() {
      unmount();
      assert.equal(receive, null);
      assert.equal(change, null);
    }
  };
}

test('a delayed motion resumes at elapsed time, stale sequences and expired replays never animate', async () => {
  const f = setup();
  f.motion(10, 80);
  const [a] = f.animations;
  assert.equal(a.currentTime, 80);
  assert.equal(a.options.duration, 175);
  assert.equal(a.path[0].left, '10%');
  f.motion(9, 0, { x: 0.2 });
  assert.equal(f.animations.length, 1);
  f.clock.now += 120;
  f.focus();
  assert(a.cancelled);
  assert.equal(f.animations.length, 1);
  assert.deepEqual(f.acknowledgements, ['m10']);
  f.motion(11, 5000, { x: 0.7 });
  a.finish();
  await nextTick();
  assert.equal(f.pointer.value.style.left, '70%');
  assert.deepEqual(f.acknowledgements, ['m10', 'm11']);
  f.dispose();
});

test('both document occlusion and hidden tabs drop elapsed motions and only restore the latest one', () => {
  const f = setup();
  f.hidden(true);
  f.visible(false);
  for (let i = 1; i <= 100; i++) f.motion(i, 0, { x: i / 100 });
  f.clock.now += 1000;
  f.hidden(false);
  assert.equal(f.animations.length, 0);
  f.visible(true);
  assert.equal(f.animations.length, 0);
  assert.equal(f.pointer.value.style.left, '100%');
  assert.deepEqual(f.acknowledgements, ['m100']);
  f.visible(false);
  f.motion(101, 10);
  f.clock.now += 50;
  f.visible(true);
  assert.equal(f.animations[0].currentTime, 60);
  f.dispose();
});

test('new window, reduced motion and an epoch change cannot resurrect the previous pointer', async () => {
  const f = setup();
  f.motion(1, 0);
  f.frame(null, { ref: 'two' });
  f.store.info.current = 'two';
  f.pointer.value = f.element();
  await nextTick();
  f.focus();
  assert.equal(f.pointer.value.style.left, undefined);
  f.clock.reduced = true;
  f.motion(2, 10, { ref: 'two' });
  assert.equal(f.animations.length, 1);
  assert.equal(f.pointer.value.style.left, '80%');
  f.store.epoch++;
  f.store.key = 'B';
  f.motion(3, 0, { ref: 'two' });
  f.animations[0].finish();
  await nextTick();
  assert.equal(f.pointer.value.style.visibility, 'hidden');
  assert.deepEqual(f.acknowledgements, ['m2']);
  f.dispose();
});

test('same-source retry preserves pixels, late decodes and permanent stops cannot restore them', async () => {
  const f = setup();
  f.frame('first');
  f.frames.get('first')();
  // Image.decode resolves across VM realms, independently of Vue's flush.
  await settle();
  f.frame(null, { retrying: true, error: 'stream_stopped_-3821' });
  assert(f.preview.frame.value.endsWith(',first'));
  f.frame('obsolete');
  f.store.epoch++;
  f.store.key = 'B';
  f.frame('new', { ref: 'two' });
  f.frames.get('new')();
  await settle();
  f.frames.get('obsolete')();
  await settle();
  assert(f.preview.frame.value.endsWith(',new'));
  assert.equal(f.preview.source.value, 'two');
  assert.deepEqual(f.acknowledgements, ['first', 'new', 'obsolete']);
  f.frame('inflight', { ref: 'two' });
  f.frame(null, { ref: 'two', error: 'screen_recording_required' });
  f.frames.get('inflight')();
  await settle();
  assert.equal(f.preview.frame.value, '');
  assert(f.preview.stopped.value);
  f.dispose();
});
