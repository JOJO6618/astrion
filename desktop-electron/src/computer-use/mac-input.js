import { check, fail } from './platform.js';
import { nativeTarget } from './windows.js';

// This callback is bound to the exact dispatched window, never the current
// selection at the time Escape happens. Do not interrupt unrelated queued work.
export function armMacInput(desktop, c, w) {
  if (desktop.platform.windows || c.delivery !== 'foreground' || c.disarmInput) return;
  c.verify(w);
  if (!desktop.view.armStop) fail('desktop_stop_unavailable');
  let active = true;
  const release = desktop.view.armStop(() => {
    if (!active || c.signal.aborted) return;
    c.taken = true;
    desktop.policy.data.held[w.key] = c.s.key;
    desktop.invalidate(w.key);
    c.stopInput();
    try {
      desktop.policy.save();
    } catch {
      // The in-memory fence must survive even when saving the policy fails.
      c.takeoverSaveFailed = true;
    }
    for (const session of desktop.sessions.values()) {
      if (session === c.s || session.target?.key === w.key) desktop.view.update(session);
    }
  });
  const disarm = () => {
    if (!active) return;
    active = false;
    c.signal.removeEventListener('abort', disarm);
    release();
  };
  c.disarmInput = disarm;
  c.signal.addEventListener('abort', disarm, { once: true });
}

export async function moveMacPointer(desktop, c, w, point, cursor, dwell) {
  const real = c.delivery === 'foreground';
  const { x, y, width, height } = w.bounds;
  const previous = desktop.view.motion?.get(c.s);
  const from = real
    ? cursor
    : {
        x: x + width * (previous?.ref === w.ref ? previous.x : 0.5),
        y: y + height * (previous?.ref === w.ref ? previous.y : 0.5)
      };
  if (![from?.x, from?.y, point.globalX, point.globalY].every(Number.isFinite))
    fail('cursor_unavailable');
  const ms = desktop.policy.data.animation ? 175 : 0;
  const result = await desktop.platform.movePointer(
    {
      ...nativeTarget(w),
      real,
      bounds: w.bounds,
      from,
      x: point.globalX,
      y: point.globalY,
      motion_ms: ms,
      hover_ms: dwell
    },
    c.signal,
    () => {
      c.verify(w);
      if (real) armMacInput(desktop, c, w);
      c.guard(w);
      desktop.view.hover?.(c.s, w, point, from, ms);
    }
  );
  check(c.signal);
  return {
    real_pointer: real,
    motion_ms: ms,
    hover_ms: dwell,
    pointer_arrived: result.arrived === true,
    verified: false,
    effect: 'unverifiable',
    reobserve_required: true
  };
}
