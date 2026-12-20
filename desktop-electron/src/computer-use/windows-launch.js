import path from 'node:path';
import { check } from './platform.js';
import { isHostProcess } from './self-protection.js';
import { matchesWindows, presenceTarget } from './windows-apps.js';

// A Cua launch receipt may already identify a descendant, not the original exe.
// Keep correlation strictly separate from grants, window ownership and launch refs.
export function rememberLaunch(s, entry, receipt, before, started) {
  s.pendingLaunch = {
    entry,
    pid: receipt.pid,
    ids: new Set((receipt.windows ?? []).map((w) => w.window_id)),
    existing: new Set(before.apps.map((app) => app.instance)),
    started,
    expires: Date.now() + 120000,
    related: new Set(),
    observed: new Set()
  };
}

function plausibleLocation(entry, app) {
  if (entry.aumid || !entry.path || !app.path) return false;
  const dir = path.win32.dirname(entry.path);
  if (dir === path.win32.parse(dir).root) return false;
  const relative = path.win32.relative(dir, app.path);
  return !path.win32.isAbsolute(relative) && !relative.startsWith('..');
}

export async function launchCandidates(d, s, inv, signal) {
  const launch = s.pendingLaunch;
  if (!launch) return [];
  if (Date.now() > launch.expires) {
    s.pendingLaunch = null;
    return [];
  }
  if (!inv.ready) return [];
  const { entry, pid, started, existing, ids, related, observed } = launch;
  const fresh = inv.windows.filter(
    ({ app, onScreen, minimized }) =>
      onScreen &&
      !minimized &&
      !isHostProcess(app) &&
      app.known &&
      app.started_ms >= started &&
      !existing.has(app.instance) &&
      !matchesWindows(app, entry)
  );
  const receipt = fresh.filter((w) => w.pid === pid && (!ids.size || ids.has(w.id)));
  if (receipt.length) return receipt;

  // A wrapper can spawn its child after Cua's last lookup. Query the existing
  // native presence adapter only when new visible process identities appear.
  if (pid > 0 && fresh.some((w) => !observed.has(w.app.instance))) {
    const evidence = await d.platform
      .native(
        'presence',
        {
          targets: [presenceTarget(entry)],
          parent: pid,
          since: started
        },
        signal
      )
      .catch(() => null);
    check(signal);
    if (s.pendingLaunch !== launch) return [];
    if (evidence) {
      for (const w of fresh) observed.add(w.app.instance);
      for (const instance of evidence.related ?? []) related.add(instance);
    }
  }
  const children = fresh.filter((w) => related.has(w.app.instance));
  if (children.length) return children;
  // UAC can break the parent link. Same install tree is a hint only, never proof.
  return fresh.filter((w) => w.title && plausibleLocation(entry, w.app));
}

export async function pendingLaunchResult(d, s, inv, signal) {
  const candidates = await launchCandidates(d, s, inv, signal);
  if (!candidates.length) return null;
  return {
    verified: false,
    reason: 'possible_handoff',
    candidates: candidates.slice(0, 12).map((w) => d.row(s, w)),
    reobserve_required: true
  };
}
