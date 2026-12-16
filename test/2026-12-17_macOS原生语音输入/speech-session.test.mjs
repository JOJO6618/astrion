import test from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { randomUUID } from 'node:crypto';
import { createSpeechSession, speechPreferences } from '../../desktop-electron/src/speech/session.js';

function fixture() {
  const owner = new EventEmitter(), other = new EventEmitter(), client = randomUUID();
  const commands = [], events = [];
  const session = createSpeechSession(packet => { commands.push(packet); return {}; },
    (sender, event) => events.push({ sender, event }));
  const start = () => session.handle(owner, 'start', client, speechPreferences());
  assert.equal(start(), undefined);
  return { session, owner, other, client, start, commands, events };
}

test('only explicit false permits automatic recognition', () => {
  assert.deepEqual(speechPreferences(), { enabled: true, language: '', local: true, shortcut: 'Fn' });
  for (const local of [null, 'false', 0, [], undefined]) assert.ok(speechPreferences({ local }).local);
  assert.equal(speechPreferences({ local: false }).local, false);
  for (const shortcut of ['F20', 'AltRight', 'Ctrl+Shift+KeyA']) assert.equal(speechPreferences({ shortcut }).shortcut, shortcut);
  for (const shortcut of ['KeyA', 'Space', 'F21']) assert.equal(speechPreferences({ shortcut }).shortcut, 'Fn');
});

test('both the page and its recording must own a command', () => {
  const { session, owner, other, client, commands, events } = fixture();
  assert.equal(session.handle(other, 'start', client, speechPreferences()), 'busy');
  assert.equal(session.handle(other, 'stop', client), 'cancelled');
  assert.equal(session.handle(owner, 'cancel', randomUUID()), 'cancelled');
  session.cancel(other);
  assert.equal(commands.length, 1);
  session.handle(owner, 'stop', client);
  assert.equal(commands[1].id, commands[0].id);
  session.receive({ type: 'final', id: commands[0].id, text: 'hello' });
  assert.deepEqual(events, [{ sender: owner, event: { type: 'final', id: client, text: 'hello' } }]);
  assert.deepEqual(owner.eventNames(), []);
});

for (const reason of ['destroyed', 'render-process-gone', 'did-start-navigation', 'cancel']) {
  test(`${reason} releases once and late results cannot reach the next session`, () => {
    const { session, owner, client, start, commands, events } = fixture();
    owner.emit('did-start-navigation', {}, '', false, false);
    owner.emit('did-start-navigation', {}, '', true, true);
    assert.equal(commands.length, 1);
    if (reason === 'cancel') session.handle(owner, 'cancel', client);
    else owner.emit(reason, {}, '', false, true);
    session.cancel();
    assert.deepEqual(owner.eventNames(), []);
    assert.equal(commands[1].type, 'cancel');
    assert.equal(start(), undefined);
    assert.notEqual(commands[0].id, commands[2].id);
    for (const type of ['partial', 'final']) session.receive({ id: commands[0].id, type });
    assert.equal(events.length, 1);
    session.receive({ id: commands[2].id, type: 'error', code: 'offline' });
    assert.equal(events[1].event.code, 'offline');
    assert.equal(start(), undefined);
  });
}
