// Run with the desktop Electron binary after npm run build. No Astrion backend or account needed.
const { app, BrowserWindow, protocol } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const dist = path.resolve(process.env.ASTA_TEST_DIST || path.join(__dirname, '../../static/dist'));
const manifest = require(path.join(dist, '.vite/manifest.json'));
const { compile } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const shaders = compile('static/src/components/asta/actor/shaders.ts');
const { ASTA_POSES } = compile('static/src/components/asta/actor/poses.ts', {
  './shaders': shaders
});
const worker = Object.keys(manifest).find(
  (key) =>
    /^assets\/worker-.*\.js$/.test(key) &&
    fs.readFileSync(path.join(dist, key), 'utf8').includes('uProp')
);
const source = fs.readFileSync(path.join(dist, worker), 'utf8');
app.setPath('userData', fs.mkdtempSync(path.join(os.tmpdir(), 'asta-gpu-')));

async function exercise(states) {
  const frame = {
    width: 156,
    height: 100,
    rect: { left: 0, top: 0, width: 156, height: 100 },
    pointer: null,
    state: 'idle',
    poke: 0,
    portrait: false,
    appearance: { palette: 0, material: 0, blush: true, seam: true }
  };
  const canvas = new OffscreenCanvas(frame.width, frame.height);
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  const connect = async (url) => {
    const worker = new SharedWorker(url, { type: 'module' });
    const port = worker.port;
    const connectedAt = performance.now();
    function receive() {
      return new Promise((resolve, reject) => {
        const timeout = setTimeout(() => reject(Error('Worker reply timed out')), 25000);
        worker.onerror = () => reject(Error('Worker failed'));
        port.onmessage = ({ data }) => {
          clearTimeout(timeout);
          if (data.type === 'unavailable')
            reject(
              Error(
                `Unavailable during ${frame.state} after ${Math.round(performance.now() - connectedAt)}ms`
              )
            );
          else resolve(data);
        };
      });
    }
    if ((await receive()).type !== 'ready') throw Error('Missing ready');
    return {
      close() {
        port.postMessage({ type: 'close' });
        port.close();
      },
      async loseContext() {
        const reply = receive();
        port.postMessage({ type: 'lose' });
        if ((await reply).type !== 'lost') throw Error('Context loss injection failed');
      },
      async draw(overrides = {}) {
        const response = receive();
        port.postMessage({ type: 'render', frame: { ...frame, ...overrides } });
        const { bitmap } = await response;
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        ctx.drawImage(bitmap, 0, 0);
        bitmap.close();
        const pixels = ctx.getImageData(0, 0, frame.width, frame.height).data;
        if (!pixels.some((v, i) => i % 4 === 3 && v > 200)) throw Error(`Empty ${frame.state}`);
        return pixels;
      }
    };
  };
  const start = performance.now();
  const actor = await connect('/worker.js');
  await actor.draw();
  const firstMs = Math.round(performance.now() - start);
  const other = await connect('/worker.js');
  await Promise.all([actor.draw(), other.draw({ portrait: true })]);
  other.close();
  const timings = {};
  for (const state of states) {
    frame.state = state;
    await actor.draw();
    // Let the actual 420ms pose transition complete before sampling the destination prop.
    await new Promise((resolve) => setTimeout(resolve, 460));
    const before = performance.now();
    await actor.draw();
    timings[state] = Math.round(performance.now() - before);
  }
  for (const material of [1, 2, 3]) {
    await actor.draw({ state: 'idle', appearance: { ...frame.appearance, material } });
  }
  actor.close();
  // Control only time and randomness for pixel comparison. The production worker above is unmodified.
  frame.state = 'idle';
  const actors = await Promise.all([0, 1, 2].map(() => connect('/clock.js')));
  await Promise.all(actors.map((a, i) => a.draw({ poke: i === 2 ? 1 : 0 })));
  const [a, b, c] = await Promise.all(
    actors.map((actor, i) => actor.draw({ poke: i === 2 ? 1 : 0 }))
  );
  const differences = a.reduce((n, v, i) => n + (v !== c[i]), 0);
  const control = a.reduce((n, v, i) => n + (v !== b[i]), 0);
  if (control || !differences)
    throw Error(`Poke isolation failed (control ${control}, poke ${differences})`);
  await actors[0].loseContext();
  const fresh = await connect('/clock.js');
  await fresh.draw();
  await actors[1].draw().then(
    () => {
      throw Error('Old renderer survived loss');
    },
    (error) => {
      if (!error.message.includes('Unavailable')) throw error;
    }
  );
  await fresh.draw();
  fresh.close();
  actors.forEach((actor) => actor.close());
  const gl = new OffscreenCanvas(8, 8).getContext('webgl2');
  const ext = gl.getExtension('WEBGL_debug_renderer_info');
  return {
    gpu: gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER),
    firstMs,
    timings,
    differences
  };
}

app
  .whenReady()
  .then(async () => {
    const clock = `let frames = 0; Math.random = () => 0.5;
    const realNow = performance.now.bind(performance);
    let origin = 0, context;
    const original = OffscreenCanvas.prototype.getContext;
    OffscreenCanvas.prototype.getContext = function (...args) {
      return context = original.apply(this, args);
    };
    self.addEventListener('connect', e => e.ports[0].addEventListener('message', event => {
      if (event.data.type === 'render') { frames++; origin = realNow(); }
      if (event.data.type === 'lose') {
        event.stopImmediatePropagation();
        context.getExtension('WEBGL_lose_context').loseContext();
        e.ports[0].postMessage({ type: context.isContextLost() ? 'lost' : 'failed' });
      }
    }));
    performance.now = () => frames ? 500 + Math.floor((frames - 1) / 3) * 150 + Math.floor((realNow() - origin) / 1000) * 1000 : realNow();`;
    protocol.handle('https', (request) => {
      const url = new URL(request.url);
      if (url.host !== 'asta.test') return new Response(null, { status: 404 });
      if (url.pathname === '/')
        return new Response('<!doctype html><title>Asta GPU test</title>', {
          headers: { 'Content-Type': 'text/html' }
        });
      return new Response(url.pathname === '/clock.js' ? clock + '\n' + source : source, {
        headers: { 'Content-Type': 'text/javascript' }
      });
    });
    const win = new BrowserWindow({ show: false, webPreferences: { backgroundThrottling: false } });
    await win.loadURL('https://asta.test/');
    const states = Object.keys(ASTA_POSES.STATE_FN);
    const result = await win.webContents.executeJavaScript(
      `(${exercise})(${JSON.stringify(states)})`
    );
    console.log(JSON.stringify({ electron: process.versions.electron, worker, ...result }));
    app.exit(0);
  })
  .catch((error) => {
    console.error(error);
    app.exit(1);
  });
