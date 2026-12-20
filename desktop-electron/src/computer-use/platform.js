import fs from 'node:fs';
import { tmpdir } from 'node:os';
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
const elevationMessage =
  '目标窗口的 Windows 权限高于当前驱动，切到前台也无法解决。请用户操作此窗口，不要重复发送。';
export function requireInputIntegrity(w) {
  if (w.app.higher_integrity === true && !w.app.admin_target)
    fail('elevation_required', elevationMessage, {
      integrity_mismatch: true,
      retryForeground: false
    });
}

// A refused range leaves the driver's snapshot tokens valid for the next request.
const selectionRefusals = new Set([
  'invalid_text_range',
  'text_not_found',
  'ambiguous_text_field',
  'protected_text_field',
  'unsupported_text_field',
  'text_too_large',
  'text_changed'
]);

// Only forward known diagnostics. Native text can contain HWNDs, PIDs or user data.
export function windowsDriverFailure(isError, data, text) {
  if (isError && /\b(?:pointer_changed|user_in_control|button_down)\b/.test(text))
    fail('user_in_control', '鼠标已被接管，请重新观察。', { reobserve_required: true });
  const refused = isError === true && data.effect === 'refused';
  const code = data.code;
  if (code === 'background_uipi_blocked' || /\bUIPI:\s*target hwnd\b/i.test(text)) {
    fail('elevation_required', elevationMessage, {
      integrity_mismatch: true,
      driver_code: code === 'background_uipi_blocked' ? code : 'uipi_blocked',
      refused,
      retryForeground: false,
      ...(refused && { dispatch: 'not_dispatched' })
    });
  }
  const retryForeground =
    refused &&
    ['background_occluded', 'background_unavailable'].includes(code) &&
    data.escalation?.recommended === 'foreground';
  const known = [
    'background_occluded',
    'background_unavailable',
    'target_occluded',
    'capture_not_found',
    'capture_target_mismatch',
    'tool_invocation_failed',
    'user_busy',
    'desktop_hit_changed'
  ];
  fail('driver_refused', 'Windows 操作未确认，请重新观察目标窗口。', {
    ...(known.includes(code) && { driver_code: code }),
    refused,
    retryForeground
  });
}
export function check(signal) {
  if (signal?.aborted) fail('cancelled');
}
// Track only helpers spawned by this Electron instance. Do not retain an
// exited PID, which may later belong to an unrelated process.
const helpers = new Set();
function start(file, args = [], hostPids, macLease) {
  const windows = process.platform === 'win32';
  const runtime = [
    'SystemRoot',
    'WINDIR',
    'SystemDrive',
    'USERPROFILE',
    'TEMP',
    'TMP',
    'LOCALAPPDATA',
    'APPDATA',
    'ProgramFiles',
    'ProgramFiles(x86)',
    'ProgramData'
  ];
  const root = process.env.SystemRoot;
  const child = spawn(file, args, {
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'ignore'],
    env: {
      ...(macLease ? { ASTRION_CU_INPUT_LEASE: macLease } : {}),
      ...(windows && !hostPids ? { ASTRION_INPUT_TMP: tmpdir() } : {}),
      ...(hostPids ? { ASTRION_CU_HOST_PIDS: hostPids.join(',') } : {}),
      ...(windows ? Object.fromEntries(runtime.map((k) => [k, process.env[k]])) : {}),
      PATH: windows ? `${root}\\System32;${root}` : '/usr/bin:/bin:/usr/sbin:/sbin',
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
    send: (data) =>
      child.stdin.write(
        JSON.stringify(windows && hostPids ? { ...data, protected_pids: hostPids } : data) + '\n'
      ),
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
  constructor(file, io) {
    const args = ['mcp', '--direct', '--embedded'];
    if (process.platform === 'win32') args.push('--no-overlay');
    if (!io && process.platform === 'darwin') {
      // One directory per driver, never shared or re-created after cancellation.
      const lease = fs.mkdtempSync(path.join(tmpdir(), 'astrion-mac-input-'));
      this.retire = () => {
        try {
          fs.rmdirSync(lease);
        } catch (error) {
          if (error.code !== 'ENOENT') this.io?.stop();
        }
      };
      try {
        this.io = start(file, args, undefined, lease);
        this.io.child.once('exit', this.retire);
        this.io.child.once('error', this.retire);
      } catch (error) {
        this.retire();
        throw error;
      }
    } else this.io = io ?? start(file, args);
    this.label = 'astrion-' + randomUUID();
    this.seq = 0;
  }
  async rpc(method, params, signal, onPress) {
    check(signal);
    const id = ++this.seq;
    const notify = onPress && method === 'tools/call' && params.name === 'click';
    if (notify) params._meta = { ...params._meta, 'astrion/click-v1': id };
    let lastTap = 0;
    this.io.send({
      jsonrpc: '2.0',
      id,
      method,
      params,
      ...(this.target && method === 'tools/call' && { target: this.target })
    });
    for (let n = 0; n < 32; n++) {
      const row = await this.io.read(this.revoke ? null : signal);
      // A late mouse-down notification is not the reply that ends a Mac input
      // pair. Drain it without firing feedback or terminating before mouse-up.
      if (this.retire && this.revoke && signal?.aborted && row.id !== id) continue;
      check(signal);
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
  async macInput(params, signal, onPress) {
    // Allow a down/up pair to finish, but decline the next pair immediately.
    // A revoked worker is discarded, including when a reply races cancellation.
    let timer;
    const revoke = () => {
      if (timer) return;
      this.retire();
      timer = setTimeout(this.io.stop, 1500);
      timer.unref();
    };
    this.revoke = revoke;
    signal?.addEventListener('abort', revoke, { once: true });
    try {
      return await this.rpc('tools/call', params, signal, onPress);
    } finally {
      signal?.removeEventListener('abort', revoke);
      this.revoke = null;
      clearTimeout(timer);
      if (timer || this.closing) this.io.stop();
    }
  }
  // Abort cooperatively. Killing a worker while its mouse button is down can
  // leave the entire interactive session dragging until the user intervenes.
  async guardedInput(params, signal) {
    const lease = randomUUID().replaceAll('-', '');
    const dir = path.join(tmpdir(), `astrion-input-${lease}`);
    fs.mkdirSync(dir, { mode: 0o700 });
    params.arguments.astrion_guard.lease = lease;
    let closed = false;
    const revoke = () => {
      if (closed) return;
      try {
        fs.rmdirSync(dir);
        closed = true;
      } catch (error) {
        if (error.code !== 'ENOENT') this.io.stop();
      }
    };
    this.revoke = revoke;
    signal?.addEventListener('abort', revoke, { once: true });
    try {
      check(signal);
      const result = await this.rpc('tools/call', params);
      check(signal);
      return result;
    } finally {
      signal?.removeEventListener('abort', revoke);
      revoke();
      this.revoke = null;
      if (this.closing) this.io.stop();
    }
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
        (process.platform === 'win32'
          ? res.serverInfo.name !== 'cua-driver' ||
            res.serverInfo.astrionWindows !== 5 ||
            res.serverInfo.astrionInputLease !== 1
          : res.serverInfo.astrionMenuFocus !== 1 ||
            res.serverInfo.astrionClick !== 1 ||
            res.serverInfo.astrionMacInput !== 1)
      )
        fail('driver_version', '电脑操作驱动与桌面端版本不匹配，请重新构建或更新桌面端。');
      this.io.send({ jsonrpc: '2.0', method: 'notifications/initialized', params: {} });
      if (process.platform === 'win32') {
        const { tools } = await this.rpc('tools/list', {}, signal);
        const names = new Set(tools.map((t) => t.name));
        if (
          ![
            'select_text',
            'move_cursor',
            'click',
            'scroll',
            'drag',
            'type_text',
            'press_key'
          ].every(
            (name) => tools.find((t) => t.name === name)?.inputSchema?.properties?.astrion_guard
          )
        )
          fail('driver_version');
        if (
          !['get_window_state', 'click', 'scroll', 'bring_to_front', 'type_text', 'hotkey'].every(
            (k) => names.has(k)
          )
        )
          fail('driver_version');
      }
    }
    const binding = process.platform === 'win32' ? await before?.() : before?.();
    check(signal);
    const params = { name, arguments: { ...args, session: this.label } };
    if (binding) params._meta = { [focusKey]: { ...binding, session: this.label } };
    const result =
      process.platform === 'win32' && args.astrion_guard
        ? await this.guardedInput(params, signal)
        : this.retire && args.delivery_mode === 'foreground'
          ? await this.macInput(params, signal, onPress)
          : await this.rpc('tools/call', params, signal, onPress);
    const data = result.structuredContent || {};
    const text = result.content?.find((i) => i.type === 'text')?.text || '';
    if (result.isError || data.refusal || data.ok === false) {
      if (process.platform === 'win32' && name === 'select_text') {
        const code = [
          'permission_denied',
          'stale_element',
          ...selectionRefusals,
          'window_changed',
          'user_in_control'
        ].find((v) => data.code === v || text === v);
        if (
          code &&
          (code === 'permission_denied' || code === 'stale_element' || data.effect === 'refused')
        )
          fail(code, code, { dispatch: 'not_dispatched' });
        fail('selection_unverified', '未能验证文本选区，请重新观察目标。', {
          reobserve_required: true
        });
      }
      if (process.platform === 'win32') windowsDriverFailure(result.isError, data, text);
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
    this.windows = process.platform === 'win32';
    this.host = path.join(dir, this.windows ? '../astrion-windows-helper.exe' : 'host');
    this.executor = path.join(
      dir,
      this.windows ? 'cua-driver.exe' : 'CuaDriver.app/Contents/MacOS/cua-driver'
    );
    this.electronPids = electronPids;
    this.drivers = new Map();
  }
  startHost() {
    const pids = [
      process.pid,
      ...this.electronPids(),
      ...(this.adminDriver?.pids ?? []),
      ...Array.from(helpers, (child) => child.pid)
    ];
    return start(this.host, this.windows ? ['computer-use'] : [], [
      ...new Set(pids.filter((id) => Number.isSafeInteger(id) && id > 1))
    ]);
  }
  // Computer actions run in the controller's serial queue. One process belongs
  // to this shell, with a separate Cua session per workspace and conversation.
  async ensureAdmin(signal) {
    check(signal);
    if (this.adminDriver) return false;
    if (!this.windows || this.quitting) fail('elevation_unavailable');
    const io = start(this.host, ['computer-use-elevate', randomUUID().replaceAll('-', '')]);
    this.startingAdmin = io;
    try {
      const hello = await io.read(signal, 120000);
      check(signal);
      if (
        this.quitting ||
        !hello.ready ||
        ![hello.driver, hello.worker].every((v) => Number.isSafeInteger(v) && v > 1)
      )
        fail('elevation_unavailable');
      const driver = new Driver(null, io);
      driver.pids = [hello.worker, hello.driver];
      driver.sessions = new Map();
      this.adminDriver = driver;
      io.child.once('exit', () => {
        if (this.adminDriver === driver) this.adminDriver = null;
      });
      return true;
    } catch (e) {
      io.stop();
      check(signal);
      if (e.code === 'uac_cancelled') fail('uac_cancelled', '已取消系统授权，本次操作未发送。');
      fail('elevation_unavailable', '管理员操作组件启动失败，请检查安装和系统权限。');
    } finally {
      this.startingAdmin = null;
    }
  }
  adminSession(key) {
    const driver = this.adminDriver;
    if (!driver) return null;
    if (!driver.sessions.has(key)) driver.sessions.set(key, 'astrion-' + randomUUID());
    return driver.sessions.get(key);
  }
  async adminCua(key, target, name, args, signal, before) {
    const driver = this.adminDriver;
    if (!driver || this.quitting || !target || !before || driver.target)
      fail('elevation_unavailable');
    driver.label = this.adminSession(key);
    driver.target = target;
    try {
      return await driver.call(name, args, signal, before);
    } catch (e) {
      if (
        ['driver_disconnected', 'driver_out_of_sync', 'driver_version', 'driver_error'].includes(
          e.code
        )
      ) {
        driver.io.stop();
        if (this.adminDriver === driver) this.adminDriver = null;
      }
      throw e;
    } finally {
      driver.target = null;
    }
  }
  shutdownAdmin() {
    this.quitting = true;
    this.startingAdmin?.stop();
    const driver = this.adminDriver;
    this.adminDriver = null;
    if (driver?.revoke) {
      driver.closing = true;
      driver.revoke();
    } else driver?.io.stop();
  }
  async cua(key, name, args, signal, before, onPress) {
    let driver = this.drivers.get(key);
    if (!driver) {
      driver = new Driver(this.executor);
      this.drivers.set(key, driver);
      driver.io.child.once('exit', () => {
        if (this.drivers.get(key) === driver) this.drivers.delete(key);
      });
    }
    clearTimeout(driver.idle);
    try {
      return await driver.call(name, args, signal, before, onPress);
    } catch (e) {
      const refusedSelection =
        this.windows &&
        name === 'select_text' &&
        e.extra?.dispatch === 'not_dispatched' &&
        selectionRefusals.has(e.code);
      if (!refusedSelection && !['driver_refused', 'elevation_required'].includes(e.code))
        this.close(key);
      throw e;
    } finally {
      driver.idle = setTimeout(() => {
        if (this.drivers.get(key) === driver) this.close(key);
      }, 900000);
      driver.idle.unref();
    }
  }
  close(key) {
    this.adminDriver?.sessions.delete(key);
    const d = this.drivers.get(key);
    this.drivers.delete(key);
    if (d) {
      clearTimeout(d.idle);
      if (d.revoke) {
        d.closing = true;
        d.revoke();
      } else {
        d.retire?.();
        d.io.stop();
      }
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
  async movePointer(args, signal, begin) {
    check(signal);
    const io = this.startHost();
    try {
      io.send({ ...args, op: 'move_pointer' });
      if (!(await io.read(signal)).ready) fail('pointer_unavailable');
      begin();
      check(signal);
      io.child.stdin.end('next\n');
      return await io.read(signal);
    } finally {
      io.stop();
    }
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
    if (typeof source !== 'string' || !source || Buffer.byteLength(source, 'utf8') > 65536)
      fail('invalid_script');
    // Keep the host process separate from both MCP sessions. Only our step
    // callback can execute an action, including when a target needs elevation.
    check(signal);
    if (this.windows && (await this.native('status', {}, signal)).run_script !== true)
      fail('script_requires_standard_user', '请使用普通权限启动 Astrion 后再运行脚本。');
    check(signal);
    const io = this.windows
      ? start(this.executor, ['--astrion-script'])
      : start(this.host, ['script']);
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
