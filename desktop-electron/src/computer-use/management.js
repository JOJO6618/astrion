import { fail } from './platform.js';
import { isHostProcess } from './self-protection.js';
import { nativeTarget, screenRow } from './windows.js';

// The only entry point for user-only state transitions. Never pass requests
// from the agent bridge here, even if the payload claims a user identity.
export async function manage(d, s, op, args) {
  const prefs = d.policy.state(s.key);
  if (op === 'enabled' || op === 'pip') {
    if (typeof args.value !== 'boolean') fail('invalid_switch');
    d.policy.data.sessions[s.key] = { ...prefs, [op]: args.value };
    d.policy.save();
    if (op === 'enabled' && !args.value) {
      d.interrupt(s.key);
      d.platform.close(s.key);
      s.elements.clear();
      s.capture = null;
      s.captures.clear();
      s.tree = null;
    }
    d.view.update(s);
    return { ok: true };
  }
  const held = d.policy.data.held;
  if (op === 'summary') {
    const active = !!(
      s.target ||
      [...d.virtual.values()].some((l) => l.owner === s.key) ||
      Object.values(held).includes(s.key)
    );
    if (!active) return { ...prefs, windows: [], displays: [] };
    const inv = await d.inventory(s);
    const target = inv.windows.find((w) => w.ref === s.current && !isHostProcess(w.app));
    if (target?.key !== s.target?.key || target?.version !== s.target?.version) {
      s.target = target;
      s.current = target?.ref ?? null;
      d.view.update(s);
    }
    const screens = inv.screens.filter(
      (t) => t.owner === s.key && d.virtual.get(t.id)?.uuid === t.uuid
    );
    const managed = new Set();
    for (const screen of screens) {
      for (const w of await d.displayWindows(s, inv, screen))
        if (w.screen === screen) managed.add(w);
    }
    return {
      ...prefs,
      windows: inv.windows
        .filter((w) => !isHostProcess(w.app))
        .filter((w) => w === target || held[w.key] === s.key || managed.has(w))
        .map((w) => d.row(s, w)),
      current: s.current,
      displays: screens.map((t) => screenRow(t, s.key))
    };
  }
  if (op === 'takeover' || op === 'return' || op === 'giveBack') {
    const saved = [...s.refs].find(([k, v]) => k.startsWith('w:') && v === args.ref)?.[0]?.slice(2);
    if (!saved) fail('window_changed');
    // Set the fence synchronously, including while the dispatcher waits for consent.
    if (op === 'takeover') {
      held[saved] = s.key;
      d.policy.save();
    }
    d.invalidate(saved);
    for (const other of d.sessions.values())
      if (other.touched.has(saved) || other.key === s.key) d.interrupt(other.key);
    if (op === 'giveBack') {
      delete held[saved];
      d.policy.save();
      d.view.update(s);
      return { ok: true };
    }
  }
  if (op === 'remove') d.interrupt(s.key);
  return d.enqueue(async () => {
    const c = { s, guard() {}, async authorize() {}, signal: new AbortController().signal };
    const inv = await d.inventory(s);
    if (op === 'open') {
      const screen = inv.screens.find((t) => t.ref === args.ref && t.owner === s.key);
      const lease = d.virtual.get(screen?.id);
      if (!lease || lease.owner !== s.key || lease.uuid !== screen.uuid) fail('display_changed');
      await d.view.openDisplay(lease, screen, inv.screens);
      return { ok: true };
    }
    if (op === 'create' || op === 'remove') {
      if (op === 'create' && !d.policy.state(s.key).enabled) fail('computer_disabled');
      const out = await d.virtualDisplay(c, inv, {
        operation: op,
        scale: args.scale,
        width: args.width,
        height: args.height,
        display_ref: args.ref
      });
      d.invalidate();
      d.view.update(s);
      return out;
    }
    if (op !== 'takeover' && op !== 'return') fail('invalid_user_operation');
    const w = d.window(s, inv, args.ref);
    if (w.pid === process.pid) fail('self_window');
    const report = {
      taken: !!held[w.key],
      returned: w.screen?.kind === 'physical',
      activated: false
    };
    try {
      if (!report.returned) {
        await d.move(c, inv, w, { operation: 'move_to_display', target_display: 'physical' });
        report.returned = true;
      }
      if (op === 'takeover') {
        await d.platform.native('activate', nativeTarget(w));
        report.activated = true;
      }
      return report;
    } catch (error) {
      fail(error.code || 'return_failed', error.message, report);
    } finally {
      d.view.update(s);
    }
  });
}
