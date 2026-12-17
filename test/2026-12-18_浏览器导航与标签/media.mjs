// Run with desktop-electron/node_modules/.bin/electron. The default run uses loopback only.
import { app, BaseWindow, session } from 'electron';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createServer } from 'node:http';
import { setTimeout as delay } from 'node:timers/promises';
import { BrowserTabs } from '../../desktop-electron/src/browser/tabs.js';

const root = mkdtempSync(join(tmpdir(), 'astrion-media-'));
app.setPath('userData', root);
app.setPath('sessionData', root);
const samples = new Map();
const wav = Buffer.alloc(8044);
wav.write('RIFF'); wav.writeUInt32LE(wav.length - 8, 4); wav.write('WAVEfmt ', 8);
wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22);
wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28); wav.writeUInt16LE(2, 32);
wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40);
samples.set('/audio.wav', ['audio/wav', wav]);
if (process.env.ASTRION_TEST_FFMPEG) {
  for (const [path, type, encoder] of [
    ['/movie.mp4', 'video/mp4', '-c:v libx264 -preset ultrafast -movflags frag_keyframe+empty_moov -f mp4'],
    ['/movie.webm', 'video/webm', '-c:v libvpx-vp9 -deadline realtime -f webm'],
    ['/audio.mp3', 'audio/mpeg', '-c:a libmp3lame -f mp3'],
    ['/audio.ogg', 'audio/ogg', '-c:a libopus -f ogg'],
    ['/audio.flac', 'audio/flac', '-c:a flac -f flac'],
    ['/audio.m4a', 'audio/mp4', '-c:a aac -movflags frag_keyframe+empty_moov -f mp4']
  ]) {
    const input = type.startsWith('video/') ? 'testsrc2=s=160x90:r=12:d=1' : 'anullsrc=r=44100:cl=mono:d=1';
    samples.set(path, [type, execFileSync('ffmpeg', ['-nostdin', '-v', 'error', '-f', 'lavfi', '-i', input, ...encoder.split(' '), 'pipe:1'])]);
  }
}
samples.set('/stream', samples.get('/movie.mp4') || samples.get('/audio.wav'));
const server = createServer((req, res) => {
  const { pathname } = new URL(req.url, 'http://localhost');
  if (pathname === '/disconnect') return req.socket.destroy();
  if (pathname === '/redirect') { res.writeHead(302, { Location: '/stream' }); return res.end(); }
  if (!samples.has(pathname)) {
    res.writeHead(200, { 'Content-Type': 'text/html' });
    return res.end('<!doctype html><title>Ordinary HTML</title><video controls></video>');
  }
  const [type, bytes] = samples.get(pathname);
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range || '');
  const start = Number(range?.[1] || 0), end = Math.min(Number(range?.[2] || bytes.length - 1), bytes.length - 1);
  if (start > end) { res.writeHead(416); return res.end(); }
  const headers = { 'Content-Type': type, 'Accept-Ranges': 'bytes', 'Content-Length': end - start + 1 };
  if (range) headers['Content-Range'] = `bytes ${start}-${end}/${bytes.length}`;
  res.writeHead(range ? 206 : 200, headers);
  res.end(bytes.subarray(start, end + 1));
});

async function run() {
  await app.whenReady();
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  const win = new BaseWindow({ show: false, width: 640, height: 480 });
  const profile = { session: session.fromPartition('media-test'), data: { history: [], owners: {} }, save() {}, record() {}, searchEngine: () => 'google' };
  const rect = { x: 0, y: 0, width: 640, height: 480 };
  const host = { owner: 'test', profile, window: win, presented: true, visible: true, geometry: rect,
    view: { getBounds: () => rect, webContents: { getZoomFactor: () => 1 } },
    active: () => manager.tabs.get(manager.selected.get('test')), stacking: { apply() {} } };
  const manager = { window: win, tabs: new Map(), selected: new Map(), main: host, hosts: () => [host], hostFor: () => host,
    boundsFor: () => rect, attach(tab) { if (!win.contentView.children.includes(tab.view)) win.contentView.addChildView(tab.view); },
    detach() {}, retention: { visit() {}, residencyChanged() {} }, profileFeatures: () => ({ denyStale() {} }),
    layout: () => manager.registry.layout(), publish() {}, contextMenu: { closeStale() {} } };
  manager.registry = new BrowserTabs(manager);
  const tab = manager.registry.create();
  const wc = tab.view.webContents;
  wc.setAudioMuted(true);
  const events = [], failures = [];
  for (const event of ['did-start-navigation', 'did-navigate', 'did-fail-load', 'did-finish-load', 'did-stop-loading', 'dom-ready']) {
    wc.on(event, () => events.push(event));
  }
  async function visit(path, expected) {
    const destination = new URL(path, origin).href;
    events.length = 0;
    const stopped = new Promise(resolve => wc.once('did-stop-loading', resolve));
    manager.registry.load(tab, destination);
    await Promise.race([stopped, delay(18000, null, { ref: false }).then(() => { throw Error('navigation timeout'); })]);
    const deadline = Date.now() + 5000;
    while (tab.loadRequest && Date.now() < deadline) await delay(10);
    assert.ok(!tab.loadRequest, 'loadURL outcome was not settled');
    const read = () => wc.executeJavaScript(`(() => { const player = document.querySelector('video,audio'); return {type:document.contentType, controls:player?.controls, ready:player?.readyState, error:player?.error?.code, width:player?.videoWidth, frames:player?.webkitDecodedFrameCount}; })()`);
    let result;
    if (expected !== 'failure') {
      const until = Date.now() + 7000;
      do {
        result = await read();
        if (expected === 'text/html' || (result.ready >= 2 && (!expected.startsWith('video/') || result.frames > 0)) || result.error) break;
        await delay(40);
      } while (Date.now() < until);
    }
    console.log(JSON.stringify({ path, events, result, visible: tab.view.getVisible(), error: tab.error }));
    if (expected === 'failure') {
      assert.ok(tab.error); assert.equal(tab.view.getVisible(), false); return;
    }
    assert.equal(tab.error, ''); assert.equal(tab.pendingURL, ''); assert.equal(tab.view.getVisible(), true);
    assert.equal(result.type, expected);
    if (expected !== 'text/html') {
      assert.ok(result.controls && result.ready >= 2 && !result.error);
      if (expected.startsWith('video/')) assert.ok(result.width > 0 && result.frames > 0);
    }
  }
  const cases = [...Array.from(samples, ([path, [type]]) => [path, type]), ['/redirect', samples.get('/stream')[0]],
    ['/html.mp4', 'text/html'], ['/disconnect', 'failure'], ['/after-error', 'text/html']];
  if (process.env.ASTRION_TEST_ONLINE) cases.push(['https://assets.awwwards.com/awards/element/2026/11/6b0dff36d2b48405429402.mp4','video/mp4']);
  try {
    for (const [path, type] of cases) {
      try { await visit(path, type); } catch (error) { failures.push(`${path} ${error.message}`); }
    }
    assert.deepEqual(failures, []);
    console.log(`Verified ${cases.length} native navigations`);
  } finally {
    manager.disposed = true;
    wc.close({ waitForBeforeUnload: false }); win.destroy();
  }
}
run().then(() => app.exit(0), error => { console.error(error); app.exit(1); });
