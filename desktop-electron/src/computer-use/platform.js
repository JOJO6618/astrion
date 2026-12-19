import { spawn } from 'node:child_process';
import { randomUUID, randomInt } from 'node:crypto';
import { createInterface } from 'node:readline';
import { once } from 'node:events';
import path from 'node:path';
import { captureStream } from './capture-stream.js';
import { focusKey, menuFailure } from './menu-focus.js';

export function fail(code, message = code, extra = {}) {
  throw Object.assign(new Error(message), { code, extra });
}
export function check(signal) {
  if (signal?.aborted) fail('cancelled');
}
// Track only helpers spawned by this Electron instance. Do not retain an
// exited PID, which may later belong to an unrelated process.
const helpers = new Set();
function start(file, args = [], hostPids) {
  const child = spawn(file, args, {
    stdio: ['pipe', 'pipe', 'ignore'],
    env: {
      ...(hostPids ? { ASTRION_CU_HOST_PIDS: hostPids.join(',') } : {}),
      PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
      HOME: process.env.HOME,
      TMPDIR: process.env.TMPDIR,
      LANG: process.env.LANG || 'en_US.UTF-8',
      CUA_DRIVER_RS_TELEMETRY_ENABLED: 'false',
      DO_NOT_TRACK: '1',
      CUA_TELEMETRY: '0',
      CUA_DRIVER_EMBEDDED: '1'
    }
  });
  if (child.pid) {
    helpers.add(child);
    child.once('exit', () => helpers.delete(child));
  }
  child.stdin.on('error', () => {});
  child.on('error', () => child.stdout.destroy());
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity })[
    Symbol.asyncIterator
  ]();
  const stop = () => {
    child.stdin.end();
    if (child.exitCode === null) child.kill();
  };
  return {
    child,
    stop,
    send: (data) => child.stdin.write(JSON.stringify(data) + '\n'),
    async read(signal, ms = 15000) {
      check(signal);
      const timeout = ms && setTimeout(stop, ms);
      signal?.addEventListener('abort', stop, { once: true });
      try {
        const line = await lines.next();
        check(signal);
        if (line.done || line.value.length > 38 * 1024 * 1024) fail('driver_disconnected');
        const row = JSON.parse(line.value);
        if (typeof row.error === 'string') fail(row.error);
        return row;
      } finally {
        clearTimeout(timeout);
        signal?.removeEventListener('abort', stop);
      }
    }
  };
}
class Driver {
  constructor(file) {
    this.io = start(file, ['mcp', '--direct', '--embedded']);
    this.label = 'astrion-' + randomUUID();
    this.seq = 0;
  }
  async rpc(method, params, signal, onPress) {
    check(signal);
    const id = ++this.seq;
    const notify = onPress && method === 'tools/call' && params.name === 'click';
    if (notify) params._meta = { ...params._meta, 'astrion/click-v1': id };
    let lastTap = 0;
    this.io.send({ jsonrpc: '2.0', id, method, params });
    for (let n = 0; n < 32; n++) {
      const row = await this.io.read(signal);
      if (row.method && row.id != null) fail('driver_interaction_required');
      if (notify && row.method === 'notifications/astrion/click') {
        const { requestId, tap, startedAt } = row.params ?? {};
        if (
          requestId === id &&
          tap === lastTap + 1 &&
          tap <= (params.arguments.count ?? 1) &&
          Number.isSafeInteger(startedAt) &&
          startedAt > 0 &&
          !signal?.aborted
        ) {
          lastTap = tap;
          onPress(tap, startedAt);
        }
        continue;
      }
      if (row.id !== id) continue;
      if (row.error) fail('driver_error', String(row.error.message).slice(0, 400));
      return row.result;
    }
    fail('driver_out_of_sync');
  }
  async call(name, args, signal, before, onPress) {
    if (!this.seq) {
      const res = await this.rpc(
        'initialize',
        {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'Astrion', version: '1' }
        },
        signal
      );
      if (
        res?.serverInfo?.version !== '0.76.3' ||
        res.serverInfo.astrionMenuFocus !== 1 ||
        res.serverInfo.astrionClick !== 1
      )
        fail('driver_version', '电脑操作驱动与桌面端版本不匹配，请重新构建或更新桌面端。');
      this.io.send({ jsonrpc: '2.0', method: 'notifications/initialized', params: {} });
    }
    const binding = before?.();
    const params = { name, arguments: { ...args, session: this.label } };
    if (binding) params._meta = { [focusKey]: { ...binding, session: this.label } };
    const result = await this.rpc('tools/call', params, signal, onPress);
    const data = result.structuredContent || {};
    const text = result.content?.find((i) => i.type === 'text')?.text || '';
    if (result.isError || data.refusal || data.ok === false) {
      const extra = menuFailure(name, data);
      const hint = extra?.reobserve_required
        ? '菜单可能已经打开。请先重新观察目标窗口，不要重发点击或沿用旧坐标。 '
        : '';
      fail('driver_refused', hint + (text.slice(0, 420) || 'driver_refused'), extra);
    }
    return {
      data,
      png: result.content?.find((i) => i.type === 'image')?.data,
      text,
      focus: result._meta?.[focusKey]
    };
  }
}
export class Platform {
  constructor(dir, electronPids = () => []) {
    this.dir = dir;
    this.host = path.join(dir, 'host');
    this.electronPids = electronPids;
    this.drivers = new Map();
  }
  startHost() {
    const pids = [
      process.pid,
      ...this.electronPids(),
      ...Array.from(helpers, (child) => child.pid)
    ];
    return start(
      this.host,
      [],
      [...new Set(pids.filter((id) => Number.isSafeInteger(id) && id > 1))]
    );
  }
  async cua(key, name, args, signal, before, onPress) {
    let driver = this.drivers.get(key);
    if (!driver) {
      driver = new Driver(path.join(this.dir, 'CuaDriver.app/Contents/MacOS/cua-driver'));
      this.drivers.set(key, driver);
      driver.io.child.once('exit', () => {
        if (this.drivers.get(key) === driver) this.drivers.delete(key);
      });
    }
    clearTimeout(driver.idle);
    try {
      return await driver.call(name, args, signal, before, onPress);
    } catch (e) {
      if (e.code !== 'driver_refused') this.close(key);
      throw e;
    } finally {
      driver.idle = setTimeout(() => {
        if (this.drivers.get(key) === driver) this.close(key);
      }, 900000);
      driver.idle.unref();
    }
  }
  close(key) {
    const d = this.drivers.get(key);
    this.drivers.delete(key);
    if (d) {
      clearTimeout(d.idle);
      d.io.stop();
    }
  }
  async native(op, args = {}, signal) {
    check(signal);
    const io = this.startHost();
    try {
      io.send({ ...args, op });
      io.child.stdin.end();
      return await io.read(signal);
    } finally {
      io.stop();
    }
  }
  permissionPanel() {
    return start(this.host, ['permission-panel']);
  }
  async display(width, height, scale, name, signal) {
    const serial = randomInt(1, 0x7fffffff);
    const io = start(
      path.join(this.dir, 'display'),
      [width, height, scale, serial, name].map(String)
    );
    try {
      const { id } = await io.read(signal, 6500);
      if (!id) fail('display_unavailable');
      return {
        id,
        serial,
        child: io.child,
        close: async () => {
          if (io.child.exitCode !== null || io.child.signalCode) return;
          const done = once(io.child, 'exit');
          io.child.stdin.end();
          const timer = setTimeout(io.stop, 1000);
          await done;
          clearTimeout(timer);
        }
      };
    } catch (e) {
      io.stop();
      throw e;
    }
  }
  stream(args, emit) {
    return captureStream(this, () => this.startHost(), args, emit);
  }
  async drag(args, signal, progress, verify) {
    check(signal);
    const io = this.startHost();
    io.send({ ...args, op: 'drag' });
    const release = () => io.child.stdin.end();
    signal.addEventListener('abort', release, { once: true });
    try {
      for (;;) {
        const message = await io.read(null, 3000);
        check(signal);
        if (!message.ready) {
          progress(message.progress);
          if (message.progress === 1) return message;
          await new Promise((r) => setTimeout(r, args.duration / 24));
        }
        verify();
        io.child.stdin.write('next\n');
      }
    } finally {
      release();
      signal.removeEventListener('abort', release);
    }
  }
  async script(source, signal, step) {
    if (typeof source !== 'string' || !source || source.length > 65536) fail('invalid_script');
    const io = start(this.host, ['script']);
    try {
      io.send({ script: source });
      for (;;) {
        const row = await io.read(signal, 120000);
        if (row.done) {
          if (row.done.error) fail('script_failed', row.done.error);
          return row.done.value;
        }
        if (!row.step) fail('invalid_script_step');
        io.send(await step(row.step));
      }
    } finally {
      io.stop();
    }
  }
}
