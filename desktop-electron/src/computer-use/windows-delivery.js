import { setTimeout as delay } from 'node:timers/promises';
import { bindHover, hoverResult } from './windows-hover.js';
import { check, fail } from './platform.js';
import { driverTarget, nativeTarget } from './windows.js';

const mayRetry = new Set([
  'move_cursor',
  'click',
  'type_text',
  'press_key',
  'hotkey',
  'scroll',
  'drag'
]);
const sameBounds = (a, b) => ['x', 'y', 'width', 'height'].every((k) => a?.[k] === b[k]);

// The driver may return a proposed next_call. Never adopt its arguments or target.
export async function deliverWindows(d, c, w, name, args, options = {}) {
  const { signal, s } = c;
  const { p, end, applicationWide, board, showClick } = options;
  const target = nativeTarget(w);
  const call = (operation, params, before) =>
    w.app.admin_target
      ? d.platform.adminCua(s.key, target, operation, params, signal, async () => {
          c.verify(w);
          await before();
          c.verify(w);
        })
      : d.platform.cua(s.key, operation, params, signal, before);
  async function inspect(point) {
    const pos = point ? { x: Math.floor(point.globalX), y: Math.floor(point.globalY) } : {};
    const state = await d.platform.native('check_target', { ...target, ...pos }, signal);
    c.verify(w);
    if (!state.unlocked) fail('session_locked');
    if (state.minimized || !sameBounds(state.bounds, w.bounds)) fail('window_changed');
    return state;
  }
  async function fresh() {
    c.verify(w);
    const inv = await d.inventory(s, signal);
    if (inv.ready === false) fail('desktop_unavailable');
    const now = d.window(s, inv, w.ref);
    if (
      now.version !== w.version ||
      now.key !== w.key ||
      now.app.admin_target !== w.app.admin_target
    )
      fail('window_changed');
    c.verify(now);
    if (applicationWide) {
      const allowed = d.checkApp(c, inv, now.app);
      await d.platform.native('check_app', { ...target, allowed }, signal);
    }
    if (
      board &&
      (await d.platform.native('pasteboard', {}, signal)).changeCount !== board.changeCount
    )
      fail('clipboard_changed');
    return inv;
  }
  async function restore(previous) {
    if (!previous || previous.key === w.key || signal.aborted) return;
    const inv = await fresh();
    const old = inv.windows.find((t) => t.key === previous.key && t.version === previous.version);
    if (!old || old.minimized || d.policy.data.held[old.key]) return;
    if (old.app.admin_target) return;
    await d.platform.cua(s.key, 'bring_to_front', driverTarget(old), signal, async () => {
      await d.platform.native('check_target', nativeTarget(old), signal);
      if (!(await inspect()).foreground) fail('focus_changed');
    });
  }
  async function once(mode) {
    const hover = name === 'move_cursor';
    const guardPoint =
      mode === 'foreground' && ['move_cursor', 'scroll', 'drag', 'click'].includes(name) && p;
    let previous;
    try {
      if (guardPoint) {
        const inv = await fresh();
        const state = await inspect(p);
        if (!state.foreground || !state.hit) {
          previous = inv.windows.find((t) => t.foreground);
          await call('bring_to_front', driverTarget(w), async () => {
            await inspect();
          });
          for (let i = 0; i < 8; i++) {
            const hit = await inspect(p);
            if (hit.foreground && hit.hit) break;
            await delay(45);
          }
        }
      }
      const params = { ...args, delivery_mode: mode };
      const { data } = await call(name, params, async () => {
        const current = await fresh();
        for (const point of end ? [end, p] : [p]) {
          const state = await inspect(point);
          if (guardPoint && (!state.foreground || !state.hit)) fail('no_verified_hit');
          if (hover) {
            const binding = { root: w.id, pid: w.pid, ticks: w.app.instance.split(':')[1] };
            params.astrion_guard = {
              ...binding,
              points: [{ ...binding, x: params.x, y: params.y, hit: state.hit_id }]
            };
            bindHover(d, c, w, p, params, current.cursor, options.dwell);
          }
        }
        c.guard(w);
        if (name === 'drag') d.view.drag(s, w, p, end, 1, args.duration_ms);
      });
      if (name === 'select_text') {
        const { location, length } = data;
        if (
          data.verified !== true ||
          (args.location !== undefined && (args.location !== location || args.length !== length)) ||
          (args.text !== undefined && args.text.length !== length) ||
          (args.all === true && location !== 0) ||
          ![location, length].every((n) => Number.isSafeInteger(n) && n >= 0)
        )
          fail('selection_unverified', '未能验证文本选区，请重新观察目标。', {
            reobserve_required: true
          });
        return { delivery: mode, verified: true, location, length };
      }
      if (hover) return { delivery: mode, ...hoverResult(params) };
      if (name === 'click') showClick?.(1, Date.now(), args.button, args.count);
      return {
        delivery: data.route === 'global_input' ? 'foreground' : mode,
        route: data.route,
        effect: data.effect ?? 'unverifiable',
        verified: data.effect === 'confirmed',
        ...(data.effect !== 'confirmed' && { reobserve_required: true })
      };
    } finally {
      if (previous && !hover) await restore(previous).catch(() => {});
    }
  }
  try {
    return await once(c.delivery);
  } catch (e) {
    if (e.code !== 'driver_refused' || !e.extra?.refused) throw e;
    c.sent = false;
    if (
      c.explicitDelivery ||
      c.delivery !== 'background' ||
      !mayRetry.has(name) ||
      !e.extra.retryForeground
    )
      throw e;
    check(signal);
    return once('foreground');
  }
}

export async function observeWindows(d, c, w, params) {
  const { s, signal } = c;
  const read = async (query) => {
    // Observation alone must never cause UAC. Use a live elevated session only
    // for an already authorized target and a writable, in-scope conversation.
    const admin =
      w.app.admin_target &&
      !c.readonly &&
      d.platform.adminDriver &&
      d.policy.allowed(s.key, w.app) &&
      !d.desktopHeld &&
      !d.policy.data.held[w.key] &&
      (d.policy.data.scope === 'full' || w.owner === s.key);
    const before = async () => {
      const state = await d.platform.native('check_target', nativeTarget(w), signal);
      if (state.minimized || !sameBounds(state.bounds, w.bounds)) fail('window_changed');
      if (!state.unlocked) fail('session_locked');
      if (!d.policy.state(s.key).enabled) fail('computer_disabled');
      if (admin) c.verify(w);
    };
    const reply = admin
      ? await d.platform.adminCua(s.key, nativeTarget(w), 'get_window_state', query, signal, before)
      : await d.platform.cua(s.key, 'get_window_state', query, signal, before);
    if (admin) reply.adminSession = d.platform.adminSession(s.key);
    if (reply.data.pid !== w.pid || reply.data.window_id !== w.id)
      fail('snapshot_identity_mismatch');
    return reply;
  };
  const first = await read(params);
  const { data } = first;
  const incomplete = data.degraded && data.elements_complete === false && !data.elements?.length;
  const cold =
    w.class?.startsWith('Chrome_WidgetWin_') && !data.elements?.some((e) => e.in_web_content);
  if (!cold && !incomplete) return first;
  if (cold) await delay(300);
  return read({ ...params, timeout_ms: incomplete ? 7500 : 2500 });
}
