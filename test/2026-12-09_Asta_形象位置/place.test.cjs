const test = require('node:test');
const assert = require('node:assert/strict');
const { compile } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

const { chooseActorPlace } = compile('static/src/components/asta/actorDock.ts', {}, {});

test('docks above the composer only with room and no browser panel', () => {
  assert.equal(chooseActorPlace(null, { width: 1280, height: 900 }, false), 'dock');
  assert.equal(chooseActorPlace(null, { width: 1280, height: 900 }, true), 'top');
  assert.equal(chooseActorPlace(null, { width: 700, height: 900 }, false), 'top');
  assert.equal(chooseActorPlace(null, { width: 1280, height: 620 }, false), 'top');
});

test('leaves later than it enters, so a window edge near the limit does not flip it', () => {
  // Between the two thresholds the current place holds.
  assert.equal(chooseActorPlace('dock', { width: 700, height: 620 }, false), 'dock');
  assert.equal(chooseActorPlace('top', { width: 700, height: 620 }, false), 'top');
  assert.equal(chooseActorPlace('dock', { width: 689, height: 900 }, false), 'top');
  assert.equal(chooseActorPlace('dock', { width: 900, height: 609 }, false), 'top');
  assert.equal(chooseActorPlace('top', { width: 720, height: 640 }, false), 'dock');
});
