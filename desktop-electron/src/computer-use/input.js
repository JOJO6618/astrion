import fs from 'node:fs';
import path from 'node:path';
import { fail } from './platform.js';
import { point } from './policy.js';
import { driverTarget, nativeTarget } from './windows.js';
import { deliverWindows } from './windows-delivery.js';
import { selectionArgs } from './windows-selection.js';
import { sendInput } from './menu-focus.js';

export function localFile(root, value) {
  if (typeof value !== 'string' || !value || !root) fail('invalid_path');
  const base = fs.realpathSync(root),
    file = fs.realpathSync(path.resolve(base, value));
  const relative = path.relative(base, file);
  if (
    relative.split(path.sep).some((k) => k === '..' || k === '.git' || /^\.env($|\.)/.test(k)) ||
    path.isAbsolute(relative)
  )
    fail('path_not_allowed');
  const stat = fs.statSync(file);
  if (!stat.isFile() && !stat.isDirectory()) fail('invalid_path');
  return file;
}
export async function clipboard(desktop, c, a, write) {
  const { s, signal } = c;
  if (!write) {
    if (a.include_text !== true)
      return { clipboard: await desktop.platform.native('pasteboard', {}, signal) };
    const { data, text } = await desktop.platform.cua(
      s.key,
      'clipboard_read',
      { include_text: true },
      signal
    );
    return { clipboard: Object.keys(data).length ? data : text };
  }
  const keys = ['text', 'image_path', 'file_path'].filter((k) => typeof a[k] === 'string');
  if (keys.length !== 1) fail('provide_one_clipboard_source');
  const k = keys[0],
    payload = { [k]: k === 'text' ? a.text : localFile(c.root, a[k]) };
  const before = await desktop.platform.native('pasteboard', {}, signal);
  if (!Number.isSafeInteger(before.changeCount)) fail('clipboard_unavailable');
  await desktop.platform.cua(s.key, 'clipboard_write', payload, signal, () => c.guard());
  const after = await desktop.platform.native('pasteboard', {}, signal);
  // A successful driver RPC alone must never allow a subsequent paste of old data.
  if (!Number.isSafeInteger(after.changeCount) || after.changeCount === before.changeCount)
    fail('clipboard_write_unverified');
  return { changeCount: after.changeCount, verified: true };
}
const arrayOfStrings = (v) =>
  Array.isArray(v) &&
  v.length > 0 &&
  v.length <= 16 &&
  v.every((x) => typeof x === 'string' && !!x && x.length <= 200);
const keyName = (k) =>
  ({ command: 'cmd', meta: 'cmd', control: 'ctrl', option: 'alt' })[k.toLowerCase()] ||
  k.toLowerCase();
export function keys(a, windows) {
  const parts = a.keys ?? (typeof a.key === 'string' ? a.key.split('+') : []);
  if (!arrayOfStrings(parts)) fail('invalid_key');
  const mods = parts.slice(0, -1).map(keyName),
    key = parts.at(-1).toLowerCase();
  if (windows) {
    if (
      mods.some((m) => !['shift', 'alt', 'ctrl'].includes(m)) ||
      !/^[a-z0-9]+$|^[^a-z0-9\s]$/i.test(key) ||
      /^(?:l|r)?(?:cmd|meta|win|windows|super|apps|printscreen|snapshot)$/i.test(key) ||
      (mods.includes('alt') && ['tab', 'esc', 'escape', 'space'].includes(key)) ||
      (mods.includes('ctrl') && ['esc', 'escape', 'delete', 'del'].includes(key))
    )
      fail('unsupported_global_shortcut');
    return { mods, key };
  }
  if (
    mods.some((m) => !['cmd', 'shift', 'alt', 'ctrl', 'fn'].includes(m)) ||
    (mods.includes('cmd') && ['tab', 'space', '`', 'h', 'l'].includes(key)) ||
    (mods.includes('ctrl') && ['left', 'right', 'up', 'down', 'space'].includes(key))
  )
    fail('unsupported_global_shortcut');
  return { mods, key };
}
export async function input(desktop, c, inv, w, action, a) {
  const { s, signal, delivery } = c;
  const ref = a.element_ref ?? a.target;
  const el = s.elements.get(ref);
  if (ref !== undefined && (!el || el.version !== w.version || el.enabled === false))
    fail('stale_element');
  const adminSession = w.app.admin_target ? desktop.platform.adminSession(s.key) : undefined;
  // Key presses and text may carry neither a capture nor an element reference.
  if (
    w.app.admin_target &&
    (!adminSession || s.tree?.adminSession !== adminSession || s.tree.version !== w.version)
  )
    fail('admin_ready_reobserve', '请先重新观察当前管理员窗口，再操作。', {
      reobserve_required: true
    });
  if (el && el.adminSession !== adminSession) fail('stale_element');
  if (desktop.platform.windows && action === 'select_text') {
    const args = await selectionArgs(desktop, c, w, a, el);
    return deliverWindows(desktop, c, w, action, args);
  }
  const coordinate = (x, y, window = w, id = a.capture_ref) => {
    const cap = s.captures.get(id);
    if (!cap || window.key !== cap.window || cap.adminSession !== adminSession)
      fail('expired_capture');
    return point(window, cap, x, y);
  };
  let p,
    end,
    dest = w;
  if (action === 'drag') {
    p = coordinate(a.from_x, a.from_y);
    if (a.to_window_ref && a.to_window_ref !== w.ref) {
      if (desktop.platform.windows) fail('cross_window_drag_unsupported');
      if (delivery !== 'foreground') fail('background_unavailable');
      dest = desktop.window(s, inv, a.to_window_ref);
      await c.authorize(dest);
    }
    end = coordinate(a.to_x, a.to_y, dest, a.to_capture_ref ?? a.capture_ref);
  } else if (a.x !== undefined || a.y !== undefined) {
    if (el) fail('ambiguous_target');
    p = coordinate(a.x, a.y);
  } else if (el?.frame) {
    const f = el.frame,
      globalX = f.x + (f.w ?? f.width) / 2,
      globalY = f.y + (f.h ?? f.height) / 2;
    p = {
      globalX,
      globalY,
      fx: (globalX - w.bounds.x) / w.bounds.width,
      fy: (globalY - w.bounds.y) / w.bounds.height
    };
  }
  const args = { ...driverTarget(w), delivery_mode: delivery };
  if (el) args.element_token = el.token;
  else if (p && action !== 'drag') {
    args.x = Math.floor(p.x);
    args.y = Math.floor(p.y);
  }
  let name = action,
    applicationWide = false,
    board;
  switch (action) {
    case 'perform_action': {
      const list = el?.actions ?? [];
      const norm = (v) => String(v).replace(/^AX/, '').replaceAll('_', '').toLowerCase();
      const actual = list.find((k) => norm(k) === norm(a.action));
      if (!actual) fail('action_not_published');
      args.action = actual.startsWith('AX')
        ? actual
            .slice(2)
            .replace(/([a-z])([A-Z])/g, '$1_$2')
            .toLowerCase()
        : actual;
      name = 'click';
      break;
    }
    case 'click':
      if (!el && !p) fail('target_required');
      args.count = a.count ?? 1;
      args.button = a.button ?? 'left';
      if (![1, 2, 3].includes(args.count) || !['left', 'right', 'middle'].includes(args.button))
        fail('invalid_click');
      if (a.modifiers) {
        if (!arrayOfStrings(a.modifiers)) fail('invalid_modifiers');
        args.modifier = a.modifiers.map(keyName);
      }
      break;
    case 'scroll':
      if (!['up', 'down', 'left', 'right'].includes(a.direction)) fail('invalid_direction');
      Object.assign(args, { direction: a.direction, amount: a.amount ?? 3, by: a.by ?? 'line' });
      break;
    case 'drag':
      Object.assign(args, {
        from_x: Math.floor(p.x),
        from_y: Math.floor(p.y),
        to_x: Math.floor(end.x),
        to_y: Math.floor(end.y),
        duration_ms: Math.max(100, Math.min(2000, Number(a.duration_ms) || 420)),
        button: a.button || 'left'
      });
      break;
    case 'move_pointer':
      if (!p || p.fx < 0 || p.fy < 0 || p.fx >= 1 || p.fy >= 1) fail('invalid_point');
      if (a.real && delivery !== 'foreground') fail('foreground_required');
      if (desktop.platform.windows) {
        if (![p.globalX, p.globalY].every(Number.isFinite)) fail('invalid_point');
        name = 'move_cursor';
        delete args.element_token;
        args.x = Math.floor(p.globalX);
        args.y = Math.floor(p.globalY);
      }
      break;
    case 'type':
      if (typeof a.text !== 'string') fail('missing_text');
      name = 'type_text';
      args.text = a.text;
      args.literal = true;
      break;
    case 'press_key': {
      const { mods, key } = keys(a, desktop.platform.windows);
      if (mods.length) {
        name = 'hotkey';
        args.keys = [...mods, key];
        applicationWide = mods.some((k) => k !== 'shift');
      } else args.key = key;
      break;
    }
    case 'paste':
      if (a.text !== undefined || a.file_path !== undefined || a.image_path !== undefined)
        board = await clipboard(desktop, c, a, true);
      else board = await desktop.platform.native('pasteboard', {}, signal);
      name = 'hotkey';
      args.keys = [desktop.platform.windows ? 'ctrl' : 'cmd', 'v'];
      if (desktop.platform.windows) applicationWide = true;
      break;
    case 'set_value':
      if (!el || !['number', 'boolean', 'string'].includes(typeof a.value))
        fail('set_value_requires_element');
      args.value = String(a.value);
      delete args.delivery_mode;
      break;
    case 'invoke_menu':
      if (!arrayOfStrings(a.path)) fail('invalid_menu');
      args.path = a.path;
      applicationWide = true;
      break;
    case 'select_text':
      break;
    default:
      fail('unsupported_action');
  }
  if (el?.role?.startsWith('AXMenu')) applicationWide = true;
  if (applicationWide) desktop.checkApp(c, inv, w.app);
  const showClick =
    p && name !== 'move_cursor' ? await desktop.view.pointer(s, w, p, signal) : undefined;
  const fresh = await desktop.inventory(s, signal);
  for (const t of new Set([w, dest])) {
    const now = desktop.window(s, fresh, t.ref);
    if (now.version !== t.version) fail('window_changed');
    c.verify(now);
  }
  if (applicationWide) {
    const allowed = desktop.checkApp(c, fresh, w.app);
    await desktop.platform.native('check_app', { ...nativeTarget(w), allowed }, signal);
  }
  if (
    board &&
    (!Number.isSafeInteger(board.changeCount) ||
      (await desktop.platform.native('pasteboard', {}, signal)).changeCount !== board.changeCount)
  )
    fail('clipboard_changed');
  if (desktop.platform.windows) {
    if (name === 'drag') {
      if (!['left', 'right', 'middle'].includes(args.button)) fail('invalid_button');
      if (c.explicitDelivery && delivery === 'background') fail('background_unavailable');
      args.steps = 24;
    }
    if (name === 'scroll' && !p) fail('target_required');
    if (args.modifier?.some((m) => !['ctrl', 'alt', 'shift'].includes(m)))
      fail('unsupported_global_shortcut');
    if (name === 'click' && !el && p) args.capture_id = s.captures.get(a.capture_ref).driverCapture;
    return deliverWindows(desktop, c, w, name, args, {
      p,
      end,
      applicationWide,
      board,
      showClick,
      dwell: a.hover_ms ?? 500
    });
  }
  if (action === 'select_text') {
    c.guard(w);
    return desktop.platform.native(
      'select_text',
      {
        ...nativeTarget(w),
        text: a.text,
        occurrence: a.occurrence,
        all: a.all,
        location: a.location,
        length: a.length
      },
      signal
    );
  }
  if (action === 'move_pointer') {
    c.guard(w);
    return desktop.platform.native(
      'move_pointer',
      { ...nativeTarget(w), x: p.globalX, y: p.globalY, real: a.real === true },
      signal
    );
  }
  if (action === 'drag') {
    if (!['left', 'right', 'middle'].includes(args.button)) fail('invalid_button');
    if (delivery === 'background') {
      // Cua uses a linear 24-segment path. Start the local indicator on
      // the actual MCP write, never enqueue a playback after the call.
      try {
        const { data } = await desktop.platform.cua(
          s.key,
          'drag',
          { ...args, steps: 24 },
          signal,
          () => {
            c.guard(w);
            desktop.view.drag(s, w, p, end, 1, args.duration_ms);
          }
        );
        return {
          effect: data.effect ?? 'unverifiable',
          route: data.route,
          verified: data.effect === 'confirmed'
        };
      } catch (error) {
        if (c.sent && (signal.aborted || error.code === 'driver_disconnected')) {
          await desktop.platform
            .native('end_drag', {
              ...nativeTarget(w),
              button: args.button,
              x: p.globalX,
              y: p.globalY
            })
            .catch(() => {});
        }
        throw error;
      }
    }
    c.verify(dest);
    return desktop.platform.drag(
      {
        ...nativeTarget(w),
        real: delivery === 'foreground',
        button: args.button,
        duration: args.duration_ms,
        targetPid: dest.pid,
        targetInstance: dest.app.instance,
        x: p.globalX,
        y: p.globalY,
        tx: end.globalX,
        ty: end.globalY,
        target: dest.id
      },
      signal,
      (ratio) => desktop.view.drag(s, w, p, end, ratio),
      () => {
        c.verify(dest);
        c.guard(w);
      }
    );
  }
  const pressing = action === 'click' || (action === 'perform_action' && args.action === 'press');
  const onPress =
    pressing && showClick
      ? (tap, startedAt) => showClick(tap, startedAt, args.button, args.count)
      : undefined;
  const { data } = await sendInput(desktop, c, fresh, w, name, args, onPress);
  return {
    effect: data.effect ?? 'unverifiable',
    route: data.route,
    verified: data.effect === 'confirmed'
  };
}
