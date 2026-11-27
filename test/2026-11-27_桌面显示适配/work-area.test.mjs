import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import test from 'node:test';
import {
  initialMainWindowBounds,
  watchMainWindowWorkArea
} from '../../desktop-electron/src/views/work-area.js';

const primary = { id: 1, workArea: { x: 0, y: 28, width: 1920, height: 1012 } };
const external = { id: 2, workArea: { x: -1280, y: 0, width: 1248, height: 693 } };
const tiny = { id: 3, workArea: { x: 0, y: 0, width: 560, height: 540 } };

function fixture() {
  const screen = new EventEmitter();
  screen.display = primary;
  screen.getDisplayMatching = () => screen.display;
  const window = new EventEmitter();
  Object.assign(window, {
    bounds: { x: 320, y: 134, width: 1280, height: 800 },
    minimum: [600, 600],
    geometryChanges: 0,
    state: 'normal',
    isDestroyed() { return this.state === 'closed'; },
    isFullScreen() { return this.state === 'full-screen'; },
    isMaximized() { return this.state === 'maximized'; },
    isMinimized() { return this.state === 'minimized'; },
    getBounds() { return this.bounds; },
    getMinimumSize() { return this.minimum; },
    setMinimumSize(width, height) { this.minimum = [width, height]; },
    setBounds(bounds) {
      this.bounds = bounds;
      this.geometryChanges += 1;
      this.emit('moved');
    }
  });
  watchMainWindowWorkArea(window, screen);
  return { window, screen };
}

test('centers the usual size on the selected display and fits a smaller work area', () => {
  assert.deepEqual(initialMainWindowBounds(primary.workArea), {
    x: 320, y: 134, width: 1280, height: 800, minWidth: 600, minHeight: 600
  });
  assert.deepEqual(initialMainWindowBounds(external.workArea), {
    ...external.workArea, minWidth: 600, minHeight: 600
  });
  assert.deepEqual(initialMainWindowBounds(tiny.workArea), {
    ...tiny.workArea, minWidth: 560, minHeight: 540
  });
});

test('fits the new display on a cross-screen move and brings the window back on unplug', () => {
  const { window, screen } = fixture();
  window.bounds = { ...window.bounds, x: -1100 };
  window.emit('moved');
  assert.equal(window.geometryChanges, 0, 'ordinary moves on the same display do not snap');
  screen.display = external;
  window.emit('moved');
  assert.deepEqual(window.bounds, external.workArea);
  assert.equal(window.geometryChanges, 1);
  screen.display = primary;
  screen.emit('display-removed', {}, external);
  assert.deepEqual(window.bounds, { x: 0, y: 28, width: 1248, height: 693 });
  screen.emit('display-metrics-changed', {}, primary, ['scaleFactor']);
  assert.equal(window.geometryChanges, 2, 'geometry already in bounds is left alone');
});

test('adjusts minimum size as the available area shrinks and restores the normal minimum when it grows', () => {
  const { window, screen } = fixture();
  screen.display = { ...tiny, id: primary.id };
  screen.emit('display-metrics-changed', {}, screen.display, ['bounds', 'workArea', 'scaleFactor']);
  assert.deepEqual(window.bounds, tiny.workArea);
  assert.deepEqual(window.minimum, [560, 540]);
  screen.display = primary;
  screen.emit('display-metrics-changed', {}, primary, ['workArea']);
  assert.deepEqual(window.bounds, { x: 0, y: 28, width: 600, height: 600 });
  assert.deepEqual(window.minimum, [600, 600]);
});

for (const [state, event] of [
  ['minimized', 'restore'], ['maximized', 'unmaximize'], ['full-screen', 'leave-full-screen']
]) {
  test(`keeps ${state} windows under native control until ${event}`, () => {
    const { window, screen } = fixture();
    window.state = state;
    screen.display = tiny;
    screen.emit('display-metrics-changed', {}, tiny, ['workArea']);
    assert.equal(window.geometryChanges, 0);
    assert.deepEqual(window.minimum, [600, 600]);
    window.state = 'normal';
    window.emit(event);
    assert.deepEqual(window.bounds, tiny.workArea);
  });
}

test('removes screen listeners when the main window closes', () => {
  const { window, screen } = fixture();
  window.state = 'closed';
  window.emit('closed');
  assert.equal(screen.listenerCount('display-removed'), 0);
  assert.equal(screen.listenerCount('display-metrics-changed'), 0);
});
