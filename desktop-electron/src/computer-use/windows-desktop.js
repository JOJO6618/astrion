import { bindHover, hoverResult } from './windows-hover.js';
import { shareDesktop } from './windows-grants.js';
import { check, fail, requireInputIntegrity } from './platform.js';
import { nativeTarget } from './windows.js';
import { isHostProcess } from './self-protection.js';
import { keys } from './input.js';
import { remember } from './observe.js';

const browser = /^(chrome|msedge|firefox|brave|opera|vivaldi|iexplore)\.exe$/i;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const inside = ([l, t, r, b], x, y) => x >= l && x < r && y >= t && y < b;
const topology = (inv) =>
  JSON.stringify(inv.screens.map((v) => [v.ref, v.interfaces, v.bounds, v.scale]));

export function stopDesktop(d, s) {
  d.interrupt(s.key);
  if (d.desktopHeld === s.key) d.desktopHeld = null;
  s.share = null;
  s.desktopFrame = null;
  if (s.previewDesktop) {
    s.previewDesktop = null;
    s.capture = s.tree = s.target = s.current = null;
    s.elements.clear();
    s.captures.clear();
  }
  d.view.update(s);
}

export async function snapshotDesktop(d, c, inv, a) {
  const { s, signal } = c;
  s.desktopFrame = null;
  if (s.previewDesktop) s.capture = null;
  const screen = inv.screens.find((v) => v.ref === a.display_ref);
  if (!screen || !inv.ready) fail(screen ? 'desktop_unavailable' : 'display_changed');
  if (d.desktopHeld) fail('user_in_control');
  if (a.window_ref || a.capture_ref) fail('ambiguous_target');
  const version = topology(inv);
  const candidates = inv.windows.filter(
    (w) =>
      w.onScreen &&
      w.app.known &&
      w.on.includes(screen) &&
      !isHostProcess(w.app) &&
      !browser.test(w.app.bundle) &&
      !d.policy.data.held[w.key]
  );
  const sameDisplay = s.share?.version === version && s.share.ref === screen.ref;
  if (!sameDisplay || a.refresh === true) {
    const scope = await shareDesktop(d, c, inv, screen, candidates, a.refresh === true);
    check(signal);
    s.share = { ...scope, ref: screen.ref, version };
  }
  const share = s.share;
  const allowed = candidates.filter(
    (w) => share.instances.has(w.app.instance) || d.policy.allowed(s.key, w.app)
  );
  const params = {
    screen: screen.id,
    uuid: screen.uuid,
    bounds: screen.bounds,
    allowed: allowed.map(nativeTarget)
  };
  const { png, scene } = await d.platform.native('capture', params, signal);
  check(signal);
  if (s.share !== share || !scene || !d.policy.state(s.key).enabled) fail('desktop_changed');
  const result = remember(s, png, version, a.region, d.view.crop);
  const cap = s.capture;
  if (cap.fullWidth !== screen.bounds.width || cap.fullHeight !== screen.bounds.height)
    fail('display_changed');
  const visible = scene.visible
    .map(({ id, rect }) => ({ w: allowed.find((w) => w.id === id), rect }))
    .filter(({ w }) => w);
  s.captures.clear();
  s.elements.clear();
  s.tree = s.target = null;
  s.current = screen.ref;
  const source = {
    key: screen.ref,
    ref: screen.ref,
    bounds: screen.bounds,
    screen,
    desktop: { params, version: JSON.stringify(params.allowed) }
  };
  s.previewDesktop = source;
  s.desktopFrame = { cap, params, scene, visible, share, source, expires: Date.now() + 45000 };
  d.view.update(s);
  return {
    ...result,
    display_ref: screen.ref,
    masked: scene.masks.length > 0,
    windows: visible.map(({ w, rect }) => ({
      window_ref: w.ref,
      app: w.app.name,
      ...(w.app.admin_target
        ? { administrator: true }
        : w.app.higher_integrity && { input_blocked: 'elevation_required' }),
      rect,
      foreground: w.id === scene.foreground
    })),
    units: 'display_pixels',
    shared: true
  };
}

function location(frame, x, y) {
  const { cap, scene, source } = frame;
  if (![x, y].every(Number.isInteger) || x < 0 || y < 0 || x >= cap.width || y >= cap.height)
    fail('invalid_point');
  const u = x + cap.x,
    v = y + cap.y;
  if (scene.masks.some((r) => inside(r, u, v))) fail('protected_point');
  // Rectangles only bound eligible targets. Layered windows may pass input through.
  const candidates = frame.visible.filter(({ rect }) => inside(rect, u, v));
  if (!candidates.length) fail('desktop_hit_changed');
  return {
    x: u + source.bounds.x,
    y: v + source.bounds.y,
    fx: u / cap.fullWidth,
    fy: v / cap.fullHeight,
    candidates,
    w: candidates.length === 1 ? candidates[0].w : null
  };
}

function gesture(frame, a, action) {
  const args = { scope: 'desktop', delivery_mode: 'foreground' };
  const points = [];
  let name = action;
  if (action === 'type' || action === 'press_key') {
    if (action === 'type') {
      if (typeof a.text !== 'string' || !a.text || a.text.length > 4096) fail('invalid_text');
      name = 'type_text';
      Object.assign(args, { text: a.text, literal: true });
    } else {
      const { key, mods } = keys(a, true);
      Object.assign(args, { key, modifiers: mods });
    }
  } else if (action === 'drag') {
    const first = location(frame, a.from_x, a.from_y),
      last = location(frame, a.to_x, a.to_y);
    const steps = 32;
    const round = (x) => Math.sign(x) * Math.round(Math.abs(x));
    for (let i = 0; i <= steps; i++)
      points.push(
        location(
          frame,
          a.from_x + round((a.to_x - a.from_x) * (i / steps)),
          a.from_y + round((a.to_y - a.from_y) * (i / steps))
        )
      );
    Object.assign(args, {
      from_x: first.x,
      from_y: first.y,
      to_x: last.x,
      to_y: last.y,
      steps,
      duration_ms: Math.max(100, Math.min(1500, Math.round(Number(a.duration_ms) || 420)))
    });
  } else {
    const p = location(frame, a.x, a.y);
    points.push(p);
    Object.assign(args, { x: p.x, y: p.y });
    if (action === 'move_pointer') name = 'move_cursor';
    else if (action === 'click') {
      args.count = a.count ?? 1;
      args.button = a.button ?? 'left';
      if (
        ![1, 2, 3].includes(args.count) ||
        !['left', 'right', 'middle'].includes(args.button) ||
        a.modifiers
      )
        fail('invalid_click');
    } else if (action === 'scroll') {
      args.direction = a.direction;
      args.amount = a.amount ?? 3;
      if (
        !['up', 'down', 'left', 'right'].includes(a.direction) ||
        !Number.isInteger(args.amount) ||
        args.amount < 1 ||
        args.amount > 50
      )
        fail('invalid_scroll');
    } else fail('unsupported_action');
  }
  return { name, points, args };
}

async function probePoints(d, frame, points, signal) {
  const probe = await d.platform.native(
    'desktop_probe',
    { ...frame.params, points: points.map(({ x, y }) => ({ x, y })) },
    signal
  );
  check(signal);
  if (
    !same(probe.scene.visible, frame.scene.visible) ||
    !same(probe.scene.masks, frame.scene.masks) ||
    probe.points.length !== points.length
  )
    fail('desktop_hit_changed');
  return probe;
}

export async function desktopInput(d, c, inv, action, a) {
  const { s, signal } = c;
  if (c.explicitDelivery && c.delivery === 'background') fail('background_unavailable');
  const f = s.desktopFrame;
  if (
    !f ||
    s.capture !== f.cap ||
    f.cap.capture_ref !== a.capture_ref ||
    f.share !== s.share ||
    a.display_ref !== s.share.ref ||
    f.expires < Date.now() ||
    topology(inv) !== s.share.version
  )
    fail('expired_capture');
  s.desktopFrame = null;
  if (!inv.ready || d.desktopHeld) fail('user_in_control');
  if (a.element_ref || a.target || a.to_capture_ref || a.to_display_ref) fail('ambiguous_target');
  const { name, points, args } = gesture(f, a, action);
  // Resolve overlaps using the same WindowFromPoint / GA_ROOT semantics as Cua.
  // Bind the child HWND too, so an approval cannot retarget an overlapping hit.
  let initialHits;
  if (points.some((p) => !p.w)) {
    initialHits = (await probePoints(d, f, points, signal)).points;
    for (const [i, p] of points.entries()) {
      p.w = p.candidates.find(({ w }) => w.id === initialHits[i].root)?.w;
      if (!p.w) fail('desktop_hit_changed');
    }
  }
  const first = points[0],
    last = points.at(-1);
  const target = first?.w ?? f.visible.find(({ w }) => w.id === f.scene.foreground)?.w;
  if (!target || target.ref !== a.window_ref || (!first && !f.scene.focus))
    fail('desktop_target_changed');
  if (action === 'drag' && last.w.ref !== (a.to_window_ref ?? target.ref))
    fail('desktop_endpoint_changed');
  const required = new Set([target, last?.w ?? target]);
  if (points.some((p) => !required.has(p.w))) fail('desktop_path_changed');
  for (const w of required) {
    d.policy.checkWindow(s.key, w, false);
    requireInputIntegrity(w);
  }
  if (required.size > 1 && [...required].some((w) => w.app.admin_target)) fail('admin_drag_scope');
  for (const w of required) await c.authorize(w);
  const show =
    first && name !== 'move_cursor' && (await d.view.pointer(s, f.source, first, signal));
  const checkFrame = () => {
    c.verify(target);
    if (d.desktopHeld || s.share !== f.share || f.expires < Date.now()) fail('expired_capture');
  };
  checkFrame();
  const releaseStop = d.view.armStop?.(() => {
    d.desktopHeld = s.key;
    d.interrupt();
    for (const other of d.sessions.values()) {
      other.desktopFrame = null;
      d.view.update(other);
    }
  });
  s.desktopBusy = true;
  d.view.update(s);
  try {
    const before = async () => {
      const current = await d.inventory(s, signal);
      if (!current.ready || topology(current) !== f.share.version) fail('desktop_changed');
      for (const w of required) {
        const now = d.window(s, current, w.ref);
        if (
          now.version !== w.version ||
          now.key !== w.key ||
          now.app.admin_target !== w.app.admin_target
        )
          fail('window_changed');
        c.verify(now);
        requireInputIntegrity(now);
        if (args.modifiers?.length) d.checkApp(c, current, now.app);
      }
      // Observe locally again before dispatch. Never use a preview frame as a capability.
      if (first) {
        const fresh = await d.platform.native('capture', f.params, signal);
        const previous = Buffer.from(f.cap.png, 'base64'),
          next = Buffer.from(fresh.png, 'base64');
        for (const p of new Set([first, last])) {
          const x = p.x - f.source.bounds.x,
            y = p.y - f.source.bounds.y;
          const rect = { x: Math.max(f.cap.x, x - 12), y: Math.max(f.cap.y, y - 12) };
          rect.width = Math.min(25, f.cap.x + f.cap.width - rect.x);
          rect.height = Math.min(25, f.cap.y + f.cap.height - rect.y);
          if (
            d.view.crop(next, rect) !==
            d.view.crop(previous, { ...rect, x: rect.x - f.cap.x, y: rect.y - f.cap.y })
          )
            fail('desktop_pixels_changed');
        }
      }
      const probe = await probePoints(d, f, points, signal);
      if (
        (initialHits && !same(initialHits, probe.points)) ||
        points.some((p, i) => probe.points[i].root !== p.w.id)
      )
        fail('desktop_hit_changed');
      if (!first && (probe.scene.foreground !== target.id || f.scene.focus !== probe.scene.focus))
        fail('desktop_focus_changed');
      args.astrion_guard = {
        root: target.id,
        pid: target.pid,
        ticks: target.app.instance.split(':')[1],
        focus: f.scene.focus,
        points: probe.points
      };
      checkFrame();
      if (name === 'move_cursor')
        bindHover(d, c, f.source, first, args, current.cursor, a.hover_ms ?? 500);
      c.guard(target);
      if (action === 'drag') d.view.drag(s, f.source, first, last, 1, args.duration_ms);
    };
    if (target.app.admin_target)
      await d.platform.adminCua(s.key, nativeTarget(target), name, args, signal, before);
    else await d.platform.cua(s.key, name, args, signal, before);
    if (name === 'move_cursor') return { delivery: 'foreground', ...hoverResult(args) };
    if (action === 'click') show?.(1, Date.now(), args.button, args.count);
    return {
      delivery: 'foreground',
      verified: false,
      effect: 'unverifiable',
      reobserve_required: true
    };
  } finally {
    releaseStop?.();
    s.desktopBusy = false;
    s.capture = null;
    d.view.update(s);
  }
}
