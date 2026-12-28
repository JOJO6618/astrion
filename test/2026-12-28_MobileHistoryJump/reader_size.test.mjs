import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const reader = readFileSync(new URL('../../mobile/assets/reader/app.js', import.meta.url), 'utf8');

// Execute the packaged parent against a message port. No reply scripts or
// native WebViews are needed to check which measurements cross the bridge.
function shell(options) {
  const frame = { style: {} };
  const document = { querySelector: () => frame };
  const port = {};
  const window = {};
  const config = { id: 1, nonce: 'probe', ...options };
  runInNewContext(reader.replace('/*REPLY_DATA*/', JSON.stringify(config)), {
    window,
    document,
    innerWidth: 0,
    innerHeight: 0,
    MessageChannel: class { port1 = port; },
    addEventListener() {},
    atob,
    TextDecoder,
  });
  return {
    frame,
    document,
    send: (data) => port.onmessage({ data }),
    update: (next) => window.astrionUpdate(Buffer.from(JSON.stringify({ ...config, ...next })).toString('base64')),
  };
}

test('zero-width and stale layouts never reach the native reader', () => {
  const { frame, document, send, update } = shell({ width: 386 });
  assert.equal(frame.style.width, '386px');
  const originalDocument = frame.srcdoc;
  for (const width of [undefined, 0, -1, 230, 600, Infinity, NaN]) {
    send({ id: 1, width, height: 1325 });
    assert.equal(document.title, undefined);
  }
  send({ id: 1, width: 386, height: 483.7 });
  assert.equal(document.title, 'astrion-1-484');
  update({ id: 2, width: 332.5 });
  assert.equal(frame.style.width, '332.5px');
  assert.equal(frame.srcdoc, originalDocument);
  send({ id: 1, width: 333, height: 900 });
  send({ id: 2, width: 386, height: 900 });
  send({ id: 2, width: 333, height: NaN });
  assert.equal(document.title, 'astrion-1-484');
  send({ id: 2, width: 333, height: 589 });
  assert.equal(document.title, 'astrion-2-589');
  send({ id: 2, width: 333, height: 8200 });
  assert.equal(document.title, 'astrion-2-4096');
});

test('fixed canvas retains its own 620-wide layout and title format', () => {
  const { document, frame, send } = shell({ ratio: 16 / 9 });
  assert.equal(frame.style.width, '620px');
  send({ id: 1, width: 620, height: 348.75 });
  assert.equal(document.title, 'astrion-1-349');
});
