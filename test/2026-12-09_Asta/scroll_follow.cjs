// Asta follow: whole bubbles/cards arrive at once, so a reader sitting at (or a few px
// from) the bottom must be followed again, and large arrivals slide instead of snapping.
const test = require('node:test');
const assert = require('node:assert/strict');
const { Element, Observer, flush, conversationFollow } = require('../2026-10-30_流式思考与审批滚动/helpers.cjs');

let clock = 1_000_000;
let frames = [];
Date.now = () => clock;
global.performance = { now: () => clock };
global.requestAnimationFrame = (callback) => { frames.push(callback); return frames.length; };
global.cancelAnimationFrame = (id) => { frames[id - 1] = null; };
function runFrames(ms = 16, limit = 60) {
  for (let i = 0; i < limit && frames.some(Boolean); i++) {
    clock += ms;
    const current = frames; frames = [];
    current.forEach((callback) => callback && callback());
  }
}

function setup() {
  frames = [];
  const el = new Element();
  el.scrollHeight = 1000; el.clientHeight = 200; el.scrollTop = 800;
  const content = new Element(el.ownerDocument);
  const state = { locked: true };
  const follower = conversationFollow.createConversationScrollFollow(el, {
    content, isLocked: () => state.locked, setLocked: (value) => { state.locked = value; },
    isCurrent: () => true, spacerHeight: () => 0
  });
  const observer = Observer.instances.at(-1);
  const userScroll = (top) => { el.scrollTop = top; el.fire('scroll'); };
  return { el, state, follower, observer, userScroll };
}

test('content growth after a small accidental escape follows again', async () => {
  const { el, state, observer, userScroll } = setup();
  el.fire('wheel', { deltaY: -30 });
  assert.equal(state.locked, false);
  userScroll(770);
  clock += 1000;
  el.scrollHeight = 1600; observer.notify(); await flush();
  assert.equal(state.locked, true);
  assert.equal(el.scrollTop, 1400);
});

test('a history reader far from the bottom is left alone', async () => {
  const { el, state, observer, userScroll } = setup();
  el.fire('wheel', { deltaY: -400 });
  userScroll(400);
  clock += 1000;
  el.scrollHeight = 1600; observer.notify(); await flush();
  assert.equal(state.locked, false);
  assert.equal(el.scrollTop, 400);
});

test('growth during active upward scrolling does not steal the gesture', async () => {
  const { el, state, observer, userScroll } = setup();
  el.fire('wheel', { deltaY: -30 });
  userScroll(770);
  clock += 100;
  el.scrollHeight = 1600; observer.notify(); await flush();
  assert.equal(state.locked, false);
  assert.equal(el.scrollTop, 770);
});

test('a new row read before render sticks near-bottom readers and slides a large jump', async () => {
  const { el, state, follower, userScroll } = setup();
  el.fire('wheel', { deltaY: -20 });
  userScroll(780);
  clock += 1000;
  follower.arrive();               // pre-render: distance is still 20px
  assert.equal(state.locked, true);
  el.scrollHeight = 1600;          // the bubble/card renders
  await flush();
  assert.ok(el.scrollTop < 1400, 'large arrival should not snap in one write');
  runFrames();
  assert.equal(el.scrollTop, 1400);
});

test('upward wheel during the arrival slide cancels it', async () => {
  const { el, state, follower } = setup();
  follower.arrive();
  el.scrollHeight = 1600;
  await flush();
  runFrames(16, 2);
  const top = el.scrollTop;
  el.fire('wheel', { deltaY: -10 });
  runFrames();
  assert.equal(state.locked, false);
  assert.equal(el.scrollTop, top);
});
