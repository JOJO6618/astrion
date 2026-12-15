const test = require('node:test');
const assert = require('node:assert/strict');
const { compile, deferred, noop } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const base = 'static/src/components/asta/actor/';
const shaders = compile(base + 'shaders.ts');
const poses = compile(base + 'poses.ts', { './shaders': shaders });

function fixture() {
  const env = { now: 0, mode: 'ok', contexts: [], warnings: [], timers: [] };
  const globals = {
    performance: { now: () => env.now },
    setTimeout: (callback) => env.timers.push(callback)
  };
  const programs = compile(base + 'programs.ts', { './shaders': shaders }, globals);
  const renderer = compile(
    base + 'renderer.ts',
    { './programs': programs, './poses': poses },
    globals
  );
  class Canvas {
    getContext() {
      const gl = {
        VERTEX_SHADER: 1,
        FRAGMENT_SHADER: 2,
        LINK_STATUS: 3,
        linked: [],
        deleted: [],
        bitmaps: [],
        lost: false,
        isContextLost: () => gl.lost,
        getExtension: () => (env.mode === 'sync' ? null : { COMPLETION_STATUS_KHR: 4 }),
        createBuffer: () => ({}),
        createProgram: () => ({}),
        createShader: (type) => ({ type }),
        shaderSource(shader, source) {
          shader.source = source;
        },
        attachShader(program, shader) {
          if (shader.type !== gl.FRAGMENT_SHADER) return;
          const match = shader.source.match(/const int uProp = (\d+);/);
          assert.ok(match, 'prop must be constant before linking');
          program.prop = Number(match[1]);
        },
        linkProgram(program) {
          gl.linked.push(program.prop);
        },
        getProgramParameter: (_, key) => (key === 4 ? env.mode !== 'pending' : env.mode !== 'fail'),
        getProgramInfoLog: () => 'link diagnostics',
        getShaderInfoLog: () => 'compiler diagnostics',
        deleteProgram(program) {
          program.deleted = true;
          gl.deleted.push(program.prop);
        },
        getUniformLocation: (program, name) => ({ program, name }),
        useProgram(program) {
          assert.ok(!program.deleted);
          gl.active = program;
        },
        drawArrays() {
          assert.ok(gl.active);
        },
        bindBuffer: noop,
        bufferData: noop,
        enableVertexAttribArray: noop,
        vertexAttribPointer: noop,
        compileShader: noop,
        bindAttribLocation: noop,
        deleteShader: noop,
        clearColor: noop,
        clear: noop,
        viewport: noop
      };
      for (const type of ['1f', '1i', '3f', '3fv', '4f', '4fv', 'Matrix3fv']) {
        gl[`uniform${type}`] = (location) => assert.equal(location.program, gl.active);
      }
      env.contexts.push(gl);
      this.gl = gl;
      return gl;
    }
    transferToImageBitmap() {
      const bitmap = {
        prop: this.gl.active.prop,
        width: this.width,
        close() {
          this.closed = true;
        }
      };
      this.gl.bitmaps.push(bitmap);
      return bitmap;
    }
  }
  let connect;
  compile(
    base + 'worker.ts',
    { './renderer': renderer },
    {
      self: {
        addEventListener: (_, callback) => {
          connect = callback;
        }
      },
      OffscreenCanvas: Canvas,
      console: { warn: (...args) => env.warnings.push(args.join(' ')) }
    }
  );
  env.open = async () => {
    const port = {
      replies: [],
      close: noop,
      postMessage(reply) {
        this.replies.push(reply);
      }
    };
    await connect({ ports: [port] });
    const last = () => port.replies.at(-1);
    return {
      last,
      disconnect: () => port.onmessage({ data: { type: 'close' } }),
      async draw(state = 'idle', width = 156) {
        const frame = {
          state,
          width,
          height: 100,
          poke: 0,
          pointer: null,
          appearance: { material: 0, palette: 0 }
        };
        await port.onmessage({ data: { type: 'render', frame } });
        return last().bitmap;
      }
    };
  };
  return env;
}

test('all blended poses select their own prop, including synchronous WebGL drivers', async () => {
  const env = fixture();
  env.mode = 'sync';
  const actor = await env.open();
  let previous = 0;
  const states = Object.keys(poses.ASTA_POSES.STATE_FN);
  assert.equal(states.length, 21);
  for (const key of states) {
    assert.equal((await actor.draw(key)).prop, previous, key);
    env.now += 500;
    previous = (await actor.draw(key)).prop;
    assert.equal(previous, shaders.ASTA_SHADERS.PROP[key === 'wait' ? 'signal' : key] ?? 0, key);
  }
  const [gl] = env.contexts;
  assert.equal(new Set(gl.linked).size, 16);
  assert.equal(gl.linked.length - gl.deleted.length, 4);
});

test('parallel actor requests share one cold link while cached actors still render', async () => {
  const env = fixture();
  const [a, b, idle] = await Promise.all([env.open(), env.open(), env.open()]);
  assert.equal(env.contexts.length, 1);
  await Promise.all([a.draw('read'), b.draw('read')]);
  env.now += 500;
  env.mode = 'pending';
  const first = a.draw('read', 160);
  const second = b.draw('read', 180);
  assert.equal((await idle.draw('idle', 100)).width, 100);
  assert.deepEqual(env.contexts[0].linked, [0, 2]);
  env.mode = 'ok';
  env.timers.shift()();
  assert.equal((await first).width, 160);
  assert.equal((await second).width, 180);
});

test('timeout and failed link do not poison warmup and preserve diagnostics', async () => {
  const env = fixture();
  env.mode = 'pending';
  const pending = env.open();
  env.now += 20000;
  env.timers.shift()();
  assert.equal((await pending).last().type, 'unavailable');
  assert.match(env.warnings[0], /timed out/);
  assert.deepEqual(env.contexts[0].deleted, [0]);
  env.mode = 'fail';
  assert.equal((await env.open()).last().type, 'unavailable');
  assert.match(env.warnings[1], /compiler diagnostics/);
  env.mode = 'ok';
  assert.equal((await env.open()).last().type, 'ready');
});

test('late failures from a lost context cannot discard the new renderer', async () => {
  const env = fixture();
  const old = await env.open();
  env.contexts[0].lost = true;
  const current = await env.open();
  await old.draw();
  assert.equal(old.last().type, 'unavailable');
  assert.equal((await current.draw()).prop, 0);
  assert.equal((await env.open()).last().type, 'ready');
  assert.equal(env.contexts.length, 2);
});

test('disconnect during linking releases the late bitmap without sending it', async () => {
  const env = fixture();
  const actor = await env.open();
  await actor.draw('write');
  const previous = actor.last();
  env.now += 500;
  env.mode = 'pending';
  const draw = actor.draw('write');
  actor.disconnect();
  env.mode = 'ok';
  env.timers.shift()();
  await draw;
  assert.equal(actor.last(), previous);
  assert.equal(env.contexts[0].bitmaps.at(-1).closed, true);
});

test('a late warmup rejection cannot poison a replacement already in use', async () => {
  const env = fixture();
  env.mode = 'pending';
  const wake = deferred();
  env.timers.push = (callback) => wake.promise.then(callback);
  const old = env.open();
  env.contexts[0].lost = true;
  env.mode = 'ok';
  const current = await env.open();
  wake.resolve();
  assert.equal((await old).last().type, 'unavailable');
  assert.equal((await current.draw()).prop, 0);
  assert.equal((await env.open()).last().type, 'ready');
  assert.equal(env.contexts.length, 2);
});

test('a failed prop can link again without discarding a healthy shared context', async () => {
  const env = fixture();
  const [a, b] = await Promise.all([env.open(), env.open()]);
  await Promise.all([a.draw('think'), b.draw('think')]);
  env.now += 500;
  env.mode = 'fail';
  await a.draw('think');
  assert.equal(a.last().type, 'unavailable');
  env.mode = 'ok';
  assert.equal((await b.draw('think')).prop, 1);
  assert.equal(env.contexts.length, 1);
  assert.deepEqual(env.contexts[0].linked, [0, 1, 1]);
});
