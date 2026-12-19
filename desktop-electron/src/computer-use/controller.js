import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { realpathSync } from 'node:fs';
import { check, fail } from './platform.js';
import { isHostProcess, requireExternal } from './self-protection.js';
import { identity, reads, request, layout } from './policy.js';
import { Windows, nativeTarget, screenRow } from './windows.js';
import { observe, snapshot } from './observe.js';
import { input, clipboard, localFile } from './input.js';

function errorResult(error, ctx) {
  const aborted = ctx?.signal.aborted;
  const code = aborted ? 'cancelled' : error.code || 'computer_error';
  return {
    success: false,
    code,
    error: aborted ? 'cancelled' : String(error.message || code).slice(0, 500),
    dispatch: ctx?.sent ? 'dispatched_unverified' : 'not_dispatched',
    ...error.extra
  };
}
function session(key) {
  return {
    key,
    refs: new Map(),
    elements: new Map(),
    captures: new Map(),
    marks: new Map(),
    current: null,
    touched: new Set()
  };
}
export class Controller extends Windows {
  sessions = new Map();
  calls = new Map();
  cancelled = new Set();
  tail = Promise.resolve();
  get(key) {
    if (!this.sessions.has(key)) this.sessions.set(key, session(key));
    return this.sessions.get(key);
  }
  enqueue(fn) {
    const result = this.tail.then(fn, fn);
    this.tail = result.catch(() => {});
    return result;
  }
  cancel(id) {
    const call = this.calls.get(id);
    call?.abort();
    if (!call) {
      this.cancelled.add(id);
      setTimeout(() => this.cancelled.delete(id), 10000).unref();
    }
    return { cancelled: !!call };
  }
  interrupt(key) {
    for (const call of this.calls.values()) if (!key || call.key === key) call.abort();
  }
  invalidate(key) {
    for (const s of this.sessions.values()) {
      for (const [id, cap] of s.captures) if (!key || cap.window === key) s.captures.delete(id);
      if (!key || s.target?.key === key) {
        s.elements.clear();
        s.capture = null;
        s.tree = null;
      }
    }
  }
  context(s, signal, info) {
    const c = {
      s,
      signal,
      root: info.root,
      delivery: info.request.delivery ?? 'background',
      readonly: info.readonly !== false,
      verify: (w) => {
        check(signal);
        if (!this.policy.state(s.key).enabled) fail('computer_disabled');
        if (c.readonly) fail('readonly_denied');
        if (w) this.policy.checkWindow(s.key, w);
      },
      guard: (w) => {
        c.verify(w);
        c.sent = true;
      },
      authorize: async (w) => {
        c.verify();
        this.policy.checkWindow(s.key, w, false);
        await this.policy.permit(s.key, w.app, signal);
        c.verify(w);
      }
    };
    return c;
  }
  async call(info) {
    const key = identity(info);
    if (this.cancelled.delete(info.id) || this.calls.has(info.id)) fail('cancelled');
    if (!this.policy.state(key).enabled) fail('computer_disabled');
    const row = request(info.request);
    const abort = new AbortController();
    abort.key = key;
    this.calls.set(info.id, abort);
    const batch = row.action === 'run_steps',
      script = row.action === 'run_script';
    const deadline = Number(row.arguments.timeout_ms);
    const timeout = batch
      ? 60000
      : script
        ? Math.min(120000, Math.max(1, deadline || 30000))
        : 280000;
    const timer = setTimeout(() => abort.abort(), timeout);
    const s = this.get(key),
      c = this.context(s, abort.signal, info);
    try {
      return await this.enqueue(async () => {
        check(c.signal);
        if (script || batch) return this.sequence(c, row.arguments, script);
        return this.step(c, row);
      });
    } catch (e) {
      return errorResult(e, c);
    } finally {
      clearTimeout(timer);
      this.calls.delete(info.id);
      this.view.update(s);
    }
  }
  async sequence(c, a, script) {
    const completed = [];
    let png,
      calls = 0;
    const max = script ? Math.min(500, Math.max(1, Number(a.max_calls) || 100)) : 64;
    const run = async (row) => {
      c.sent = false;
      if (++calls > max) fail('step_limit');
      const result = await this.step(c, request(row, true));
      if (result.png) {
        png = result.png;
        delete result.png;
      }
      completed.push({
        action: row.action,
        dispatch: result.dispatch,
        condition: result.condition
      });
      if (row.action === 'wait_for' && result.condition !== 'satisfied') fail('condition_not_met');
      return result;
    };
    const expect = async (arg) => {
      if (!arg || typeof arg !== 'object') fail('invalid_assertion');
      const result = await this.step(c, { action: 'wait_for', arguments: arg });
      if (result.condition !== 'satisfied') fail('condition_not_met');
    };
    let index = 0,
      value;
    try {
      if (script) value = await this.platform.script(a.script, c.signal, run);
      else {
        if (!Array.isArray(a.steps) || !a.steps.length || a.steps.length > 64)
          fail('invalid_steps');
        for (const step of a.steps) {
          const { wait_for, expect: post, ...row } = step;
          if (wait_for) await expect(wait_for);
          if (post && (!Array.isArray(post) || post.length > 4)) fail('invalid_assertion');
          value = await run(row);
          index++;
          for (const assertion of post ?? []) await expect(assertion);
        }
      }
      if (a.observe) {
        const last = await this.step(c, {
          action: 'snapshot',
          arguments: a.observe === true ? {} : a.observe
        });
        if (last.png) {
          png = last.png;
          delete last.png;
        }
        return { success: true, completed, value, observation: last, png };
      }
      return { success: true, completed, value, png };
    } catch (e) {
      return {
        ...errorResult(e, c),
        completed,
        remaining: script ? undefined : a.steps?.length - index
      };
    }
  }
  async step(c, row) {
    const { action, arguments: a } = row;
    const { s, signal } = c;
    check(signal);
    c.sent = false;
    if (!this.policy.state(s.key).enabled) fail('computer_disabled');
    const read = reads.has(action);
    if (!read) c.verify();
    const out = await this.dispatch(c, action, a);
    if (out.png && s.capture && !a.display_ref) {
      const { png, ...mapping } = s.capture;
      s.captures.set(mapping.capture_ref, { ...mapping, window: s.target?.key });
      if (s.captures.size > 8) s.captures.delete(s.captures.keys().next().value);
    }
    return {
      success: true,
      action,
      delivery: c.delivery,
      dispatch:
        read || out.verified ? 'verified' : c.sent ? 'dispatched_unverified' : 'not_dispatched',
      ...out
    };
  }
  checkApp(c, inv, app, approved = true) {
    requireExternal(app);
    const live = inv.apps.find((item) => item.instance === app.instance);
    requireExternal(live);
    const affected = inv.windows.filter((w) => w.app.instance === app.instance);
    if (
      !affected.length &&
      this.policy.data.scope !== 'full' &&
      this.instances.get(app.instance) !== c.s.key
    )
      fail('application_out_of_scope');
    for (const w of affected) this.policy.checkWindow(c.s.key, w, approved);
    if (approved && !this.policy.allowed(c.s.key, app)) fail('application_not_authorized');
    return affected.map((w) => w.id);
  }
  connect(s, w) {
    requireExternal(w.app);
    if (s.current !== w.ref) {
      s.elements.clear();
      s.tree = null;
    }
    s.current = w.ref;
    s.target = w;
    s.touched.add(w.key);
    this.view.update(s);
  }
  async launch(c, a) {
    const { s, signal } = c;
    if (typeof a.bundle_id !== 'string' || !a.bundle_id) fail('bundle_id_required');
    const resolved = await this.platform.native('resolve', { bundle: a.bundle_id }, signal);
    requireExternal(resolved);
    const files = (a.files ?? []).map((file) => localFile(c.root, file));
    const checkRunning = async () => {
      const inv = await this.inventory(s, signal);
      for (const app of inv.apps.filter((app) => app.bundle === resolved.bundle))
        this.checkApp(c, inv, app, false);
      return inv;
    };
    await checkRunning();
    await this.policy.permit(s.key, resolved, signal);
    const before = await checkRunning();
    const args = {
      bundle_id: resolved.bundle,
      creates_new_application_instance: a.new_instance !== false
    };
    if (files.length) args.urls = files;
    const { data } = await this.platform.cua(s.key, 'launch_app', args, signal, () => {
      if (!this.policy.allowed(s.key, resolved)) fail('application_not_authorized');
      c.guard();
    });
    for (let i = 0; i < 16; i++) {
      await delay(180);
      const inv = await this.inventory(s, signal);
      const app = inv.apps.find(
        (t) => t.pid === data.pid && t.bundle === resolved.bundle && t.path === resolved.path
      );
      if (!app) continue;
      requireExternal(app);
      const created = app.known && !before.apps.some((t) => t.instance === app.instance);
      const ax = await this.platform
        .native('window_ids', { pid: app.pid, instance: app.instance }, signal)
        .catch(() => null);
      if (!ax?.windows.length && i < 15) continue;
      const targets = inv.windows.filter((w) => {
        if (w.app !== app) return false;
        const native = ax?.windows.find((v) => v.id === w.id);
        if (native) w.minimized = native.minimized;
        if (ax && !native && !w.onScreen && !w.title) {
          (this.auxiliary ??= new Set()).add(w.key);
          return false;
        }
        return true;
      });
      if (!targets.length && i < 15) continue;
      if (created) {
        this.instances.set(app.instance, s.key);
        // A restored document set has ambiguous ownership. Never claim it wholesale.
        const proof = ax?.windows.find((v) => targets.length === 1 && v.id === targets[0].id);
        let matches = !files.length && !proof?.document;
        if (files.length === 1 && proof?.document) {
          try {
            const file = proof.document.startsWith('file:')
              ? fileURLToPath(proof.document)
              : proof.document;
            matches = realpathSync(file) === files[0];
          } catch {
            matches = false;
          }
        }
        if (proof && matches && ax.windows.length === 1) {
          const w = targets[0];
          w.owner = s.key;
          this.owners.set(w.key, s.key);
          this.connect(s, w);
        }
      }
      return {
        verified: true,
        app_ref: app.ref,
        created,
        windows: targets.map((w) => this.row(s, w))
      };
    }
    return { verified: false, reason: 'relist_application' };
  }
  async dispatch(c, action, a) {
    const { s, signal } = c;
    if (action === 'status')
      return {
        ...(await this.platform.native('status', {}, signal)),
        scope: this.policy.data.scope,
        readonly: c.readonly,
        connected: isHostProcess(s.target?.app) ? null : s.current
      };
    if (action === 'clipboard_read' || action === 'clipboard_write')
      return clipboard(this, c, a, action === 'clipboard_write');
    if (action === 'launch_app') return this.launch(c, a);
    const inv = await this.inventory(s, signal);
    if (action === 'list') return this.list(s, inv, a, signal);
    if (action === 'list_displays')
      return { displays: inv.screens.map((d) => screenRow(d, s.key)) };
    if (action === 'get_cursor_position')
      return {
        ...inv.cursor,
        display_ref: layout(inv.screens, { ...inv.cursor, width: 1, height: 1 })[0]?.ref
      };
    if (action === 'virtual_display') return this.virtualDisplay(c, inv, a);
    if (action === 'quit_app' || action === 'force_quit_app') {
      const app = a.app_ref
        ? inv.apps.find((v) => v.ref === a.app_ref)
        : this.window(s, inv, a.window_ref).app;
      if (!app?.known) fail('application_changed');
      this.checkApp(c, inv, app, false);
      await this.policy.permit(s.key, app, signal);
      const fresh = await this.inventory(s, signal);
      const allowed = this.checkApp(c, fresh, app);
      c.guard();
      await this.platform.native(action, { pid: app.pid, instance: app.instance, allowed }, signal);
      for (let i = 0; i < 10; i++) {
        await delay(140);
        if (!(await this.inventory(s, signal)).apps.some((t) => t.instance === app.instance))
          return { verified: true, exited: true };
      }
      return { verified: false, exited: false, reason: 'still_running_check_save_dialog' };
    }
    if (
      (action === 'take_screenshot' && a.display_ref) ||
      (action === 'find' && a.capture_ref) ||
      (action === 'wait_for' && !a.window_ref && (a.app || a.title))
    )
      return observe(this, c, null, action, a);
    const w = this.window(s, inv, a.window_ref);
    if (action === 'connect') {
      this.connect(s, w);
      const info = await this.platform.native('inspect', nativeTarget(w), signal).catch(() => ({}));
      w.minimized = info.minimized;
      return a.snapshot ? snapshot(this, c, w, a) : { window: this.row(s, w) };
    }
    if (reads.has(action)) {
      this.connect(s, w);
      return observe(this, c, w, action, a);
    }
    const wide =
      action === 'invoke_menu' ||
      (action === 'press_key' && (a.keys?.length > 1 || String(a.key).includes('+')));
    if (wide) this.checkApp(c, inv, w.app, false);
    this.policy.checkWindow(s.key, w, false);
    this.connect(s, w);
    await c.authorize(w);
    const fresh = await this.inventory(s, signal),
      now = this.window(s, fresh, w.ref);
    if (now.version !== w.version) fail('window_changed');
    c.verify(now);
    if (
      action === 'set_window_frame' ||
      (action === 'control_window' && ['move_to_display', 'maximize'].includes(a.operation))
    ) {
      const result = await this.move(
        c,
        fresh,
        now,
        action === 'set_window_frame' ? { ...a, operation: 'frame' } : a
      );
      this.invalidate(w.key);
      return result;
    }
    if (action === 'control_window') {
      const op = a.operation;
      if (['delivered', 'continue'].includes(op)) {
        s.marks.set(w.key, op);
        return { verified: true, marked: op };
      }
      if (
        !['activate', 'minimize', 'restore', 'fullscreen', 'exit_fullscreen', 'close'].includes(op)
      )
        fail('invalid_window_operation');
      if (op === 'activate' && c.delivery !== 'foreground') fail('foreground_required');
      c.guard(now);
      await this.platform.native(op, nativeTarget(now), signal);
      this.invalidate(w.key);
      await delay(230);
      const after = (await this.inventory(s, signal)).windows.find((t) => t.key === w.key);
      if (!after) return { verified: op === 'close', closed: true };
      const info = await this.platform.native('inspect', nativeTarget(after), signal);
      return {
        verified: {
          activate: after.app.front,
          minimize: info.minimized,
          restore: !info.minimized,
          fullscreen: info.fullscreen,
          exit_fullscreen: !info.fullscreen,
          close: false
        }[op],
        window: this.row(s, { ...after, minimized: info.minimized }),
        fullscreen: info.fullscreen
      };
    }
    return input(this, c, fresh, now, action, a);
  }
}
export { errorResult };
