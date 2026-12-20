import { setTimeout as delay } from 'node:timers/promises';
import { check } from './platform.js';
import { isHostProcess } from './self-protection.js';

// A wrapper can exit before the launch RPC returns. Sample short-lived parent
// links while that RPC runs, independently of the slower UI/AX observations.
export function beginMacLaunch(s, entry, before, platform, signal) {
  const started = Date.now();
  const launch = {
    entry,
    started,
    expires: started + 120000,
    previous: new Set(before.apps.map((a) => a.instance)),
    windows: new Map(before.windows.map((w) => [w.key, { title: w.title, visible: w.onScreen }])),
    parents: new Map(),
    ids: new Set()
  };
  s.pendingLaunch = launch;
  const stop = new AbortController();
  const watch = AbortSignal.any([signal, stop.signal]);
  const collect = async () => {
    while (!watch.aborted && Date.now() - started < 5000) {
      await delay(120, undefined, { signal: watch });
      const rows = await platform.native('launch_evidence', { since: started }, watch);
      if (watch.aborted || s.pendingLaunch !== launch) return;
      for (const row of rows.processes) rememberParents(launch, row);
    }
  };
  // A missed sample cannot grant control. Later inventory is still authoritative.
  collect().catch(() => {});
  return (receipt) => {
    stop.abort();
    if (s.pendingLaunch !== launch || !receipt) return;
    launch.pid = receipt.pid;
    launch.ids = new Set((receipt.windows ?? []).map((w) => w.window_id));
  };
}

function rememberParents(launch, app) {
  if (!app.known || isHostProcess(app) || app.started_ms < launch.started || !app.ancestors?.length)
    return;
  if (!launch.parents.has(app.instance)) launch.parents.set(app.instance, app.ancestors);
}

function sameEntry(app, entry) {
  return app.bundle === entry.bundle && app.path === entry.path;
}

// Only a visible AX window of the exact receipt process can pass the ordinary
// launch/ownership path. Give splash windows a chance to be replaced.
export function stableMacWindow(launch, app, targets, ax, now = Date.now()) {
  if (!launch) return false;
  if (!app.known || app.pid !== launch.pid || !sameEntry(app, launch.entry)) {
    launch.stable = null;
    return false;
  }
  const live = targets.filter((w) => {
    const item = ax?.windows.find((v) => v.id === w.id);
    if (!item || item.minimized || !w.onScreen) return false;
    if (item.subrole && item.subrole !== 'AXStandardWindow') return false;
    if (/^(splash( screen)?|loading[. …]*|正在启动[. …]*|加载中[. …]*)$/i.test(w.title?.trim()))
      return false;
    const previous = launch.windows.get(w.key);
    return !previous || !previous.visible || previous.title !== w.title;
  });
  if (!live.length) {
    launch.stable = null;
    return false;
  }
  const key = JSON.stringify(live.map((w) => [w.key, w.title]).sort());
  if (launch.stable?.key !== key) launch.stable = { key, since: now };
  return now - launch.stable.since >= 450;
}

function relationship(launch, w) {
  const app = w.app;
  const old = launch.windows.get(w.key);
  if (old && old.visible && old.title === w.title) return;
  const previous = launch.previous.has(app.instance);
  if (app.pid === launch.pid && (!launch.ids.size || launch.ids.has(w.id)))
    return sameEntry(app, launch.entry) ? 'receipt_window' : 'receipt_process';
  if (sameEntry(app, launch.entry)) return previous ? 'existing_instance' : 'matching_bundle';
  if (
    !previous &&
    launch.parents
      .get(app.instance)
      ?.some(
        (p) =>
          p.pid === launch.pid && p.started_ms >= launch.started && p.started_ms <= app.started_ms
      )
  )
    return 'descendant';
  // LaunchServices and single-instance apps may transfer a request without a
  // surviving parent link. Never treat timing, a title or activation as proof.
  if (Date.now() - launch.started > 15000 && !launch.hints?.has(w.key)) return;
  if (previous && (!old || !old.visible || app.front)) return 'existing_app_changed';
  if (app.started_ms >= launch.started && !previous) return 'new_app_window';
}

export function pendingMacLaunch(d, s, inv, signal) {
  check(signal);
  const launch = s.pendingLaunch;
  if (!launch) return null;
  if (Date.now() >= launch.expires) {
    s.pendingLaunch = null;
    return null;
  }
  for (const app of inv.apps) rememberParents(launch, app);
  const windows = inv.windows.filter(
    (w) =>
      w.onScreen &&
      !w.minimized &&
      w.app.known &&
      !isHostProcess(w.app) &&
      !d.policy.data.held[w.key]
  );
  const ranks = [
    'receipt_process',
    'descendant',
    'receipt_window',
    'matching_bundle',
    'existing_instance',
    'existing_app_changed',
    'new_app_window'
  ];
  const candidates = windows
    .map((w) => ({ w, evidence: relationship(launch, w) }))
    .filter(({ evidence }) => evidence)
    .sort((a, b) => ranks.indexOf(a.evidence) - ranks.indexOf(b.evidence));
  launch.hints = new Set(candidates.map(({ w }) => w.key));
  const direct = inv.apps.find(
    (app) => !isHostProcess(app) && sameEntry(app, launch.entry) && app.pid === launch.pid
  );
  const handoff = candidates.some(({ evidence }) =>
    ['receipt_process', 'descendant', 'existing_app_changed', 'new_app_window'].includes(evidence)
  );
  return {
    verified: false,
    reason: handoff
      ? 'possible_handoff'
      : candidates.length
        ? 'window_unconfirmed'
        : direct
          ? 'instance_without_confirmed_window'
          : 'relist_application',
    app_ref: direct?.ref,
    running: Boolean(direct),
    candidates: candidates.slice(0, 12).map(({ w, evidence }) => ({ ...d.row(s, w), evidence })),
    reobserve_required: true
  };
}
