import { check, fail } from './platform.js';

// A move has no implicit click. Only the user setting controls the travel time.
export function hoverDelay(args) {
  const dwell = args.hover_ms === undefined ? 500 : args.hover_ms;
  if (!Number.isInteger(dwell) || dwell < 0 || dwell > 5000) fail('invalid_hover_ms');
  if (
    [
      'motion_ms',
      'duration_ms',
      'animation',
      'smooth',
      'steps',
      'button',
      'count',
      'modifiers'
    ].some((key) => Object.hasOwn(args, key))
  )
    fail('invalid_hover_option');
  return dwell;
}

// Called only from the final dispatch callback, after native target checks. A
// desktop probe supplies the exact child HWND; a window probe supplies hit_id.
export function bindHover(d, c, source, p, args, cursor, dwell) {
  check(c.signal);
  if (!Number.isInteger(cursor?.x) || !Number.isInteger(cursor?.y)) fail('cursor_unavailable');
  const { x, y, width, height } = source.bounds;
  const clip = [x, y, x + width, y + height];
  const real = args.delivery_mode === 'foreground';
  const g = args.astrion_guard;
  const point = g.points[0];
  if (
    point?.x !== args.x ||
    point?.y !== args.y ||
    point?.root !== g.root ||
    point?.pid !== g.pid ||
    (real && !point.hit)
  )
    fail('desktop_hit_changed');
  const ms = d.policy.data.animation ? 175 : 0;
  const previous = d.view.motion?.get(c.s);
  const from = real
    ? cursor
    : {
        x: x + Math.floor(width * (previous?.ref === source.ref ? previous.x : 0.5)),
        y: y + Math.floor(height * (previous?.ref === source.ref ? previous.y : 0.5))
      };
  Object.assign(g, { cursor, from, clip, motion_ms: ms, hover_ms: dwell });
  d.view.hover?.(c.s, source, p, from, ms);
}

export function hoverResult(args) {
  return {
    real_pointer: args.delivery_mode === 'foreground',
    hover_ms: args.astrion_guard.hover_ms,
    motion_ms: args.astrion_guard.motion_ms,
    verified: false,
    effect: 'unverifiable',
    reobserve_required: true
  };
}
