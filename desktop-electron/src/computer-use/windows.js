import { displayNumber } from './windows-grants.js';
import { installedWindows, matchesWindows } from './windows-apps.js';
import { installedMac, matchesMacQuery } from './mac-apps.js';
import { setTimeout as delay } from 'node:timers/promises';
import { fail, check } from './platform.js';
import { token, layout, fit, frameKey } from './policy.js';
import { isHostProcess, requireExternal } from './self-protection.js';

export function nativeTarget(w) {
  requireExternal(w.app);
  return { id: w.id, pid: w.pid, instance: w.app.instance };
}
export function driverTarget(w) {
  requireExternal(w.app);
  return { window_id: w.id, pid: w.pid };
}
export const match = (s, q) =>
  !q ||
  String(s ?? '')
    .toLocaleLowerCase()
    .includes(String(q).toLocaleLowerCase());
// Application search is discovery only. Never use aliases or titles for authorization.
export function matchesWindowsQuery(s, app, query, title) {
  if (!query) return true;
  if ([app.name, app.bundle, app.aumid, title].some((value) => match(value, query))) return true;
  return (
    !!s.catalog &&
    s.catalog.until > Date.now() &&
    s.catalog.rows.some(
      (row) => matchesWindows(app, row) && [...row.aliases].some((alias) => match(alias, query))
    )
  );
}
function ref(map, key, type) {
  if (!map.has(key)) map.set(key, token(type));
  return map.get(key);
}
export function screenRow(s, key) {
  return {
    display_ref: s.ref,
    name: s.name,
    display_kind: s.kind,
    is_primary: s.primary,
    bounds: s.bounds,
    work_area: s.work,
    pixel_width: s.pixel_width,
    pixel_height: s.pixel_height,
    scale: s.scale,
    owner: s.owner ? (s.owner === key ? 'this_session' : 'other_session') : 'unknown'
  };
}
export class Windows {
  constructor(platform, policy, view) {
    this.platform = platform;
    this.policy = policy;
    this.view = view;
    this.owners = new Map();
    this.virtual = new Map();
    this.original = new Map();
    this.instances = new Map();
  }
  untrackedSurface(s, w) {
    return (
      w.app.known &&
      !w.onScreen &&
      !w.title &&
      !w.owner &&
      !this.original.has(w.key) &&
      !this.policy.data.held[w.key] &&
      s.current !== w.ref &&
      !s.touched?.has(w.key)
    );
  }
  // WindowServer can relocate hidden, untitled surfaces from outside the
  // desktop as soon as a screen appears. That does not put a user window
  // under this lease's management. Keep all geometry and input checks intact.
  async displayWindows(s, inv, display, signal) {
    const lease = this.virtual.get(display.id);
    if (
      !lease ||
      lease.uuid !== display.uuid ||
      lease.owner !== s.key ||
      !inv.screens.some((d) => d.uuid === lease.uuid && d.owner === s.key)
    )
      fail('display_changed');
    const candidates = inv.windows.filter(
      (w) => w.on.some((t) => t.uuid === lease.uuid) && !lease.parked?.has(w.key)
    );
    // Newly created backing surfaces can intersect a display too. Only an
    // unambiguous AX enumeration may exclude one. Never discard a minimized
    // window, a known target, or an unknown application on a failed query.
    const membership = new Map();
    const result = [];
    for (const w of candidates) {
      if (!isHostProcess(w.app) && this.untrackedSurface(s, w)) {
        if (!membership.has(w.app.instance)) {
          const query = { pid: w.pid, instance: w.app.instance };
          const row = await this.platform
            .native('window_membership', query, signal)
            .catch(() => null);
          check(signal);
          membership.set(w.app.instance, row?.ids);
        }
        const ids = membership.get(w.app.instance);
        if (
          Array.isArray(ids) &&
          ids.every((id) => Number.isInteger(id) && id > 0) &&
          !ids.includes(w.id)
        )
          continue;
      }
      result.push(w);
    }
    if (this.virtual.get(display.id) !== lease) fail('display_changed');
    return result;
  }
  async inventory(s, signal) {
    const details = !this.platform.windows && s.pendingLaunch?.expires > Date.now();
    const query = details ? { launchEvidence: true, launchPID: s.pendingLaunch.pid } : {};
    const raw = await this.platform.native('inventory', query, signal);
    const screens = raw.screens.map((d, index) => {
      const lease = this.virtual.get(d.id);
      const ours = lease && lease.serial === d.serial && (!lease.uuid || lease.uuid === d.uuid);
      const kind = ours
        ? 'virtual'
        : this.platform.windows ||
            d.builtin ||
            (d.vendor && d.vendor !== 0x4153 && d.vendor !== 0xf0f0 && d.vendor !== 0xffff)
          ? 'physical'
          : 'unknown';
      const number = displayNumber(d.name, index);
      return {
        ...d,
        ...(this.platform.windows && { number, name: `Display ${number}` }),
        kind,
        owner: ours ? lease.owner : null,
        ref: ref(s.refs, `d:${d.uuid}:${ours ? lease.serial : d.id}`, 'd')
      };
    });
    const apps = raw.apps.map((app) => ({ ...app, ref: ref(s.refs, 'a:' + app.instance, 'a') }));
    const windows = [];
    for (const row of raw.windows) {
      const app = apps.find((a) => a.pid === row.pid);
      if (!app) continue;
      const key = JSON.stringify([app.instance, row.id]);
      // Exclude only a non-visible backing surface confirmed absent from AXWindows.
      if (this.auxiliary?.has(key) && !row.onScreen && !row.title) continue;
      if (row.onScreen || row.title) this.auxiliary?.delete(key);
      const on = layout(screens, row.bounds);
      const w = {
        ...row,
        app,
        key,
        ref: ref(s.refs, 'w:' + key, 'w'),
        owner: this.owners.get(key),
        screen: on[0],
        on
      };
      w.version = frameKey(w, screens);
      windows.push(w);
    }
    if (this.platform.windows) {
      const byId = new Map(windows.map((w) => [w.id, w]));
      for (const w of windows) w.ownerRef = byId.get(w.owner_id)?.ref;
    }
    const live = new Set(windows.map((w) => w.key));
    if (this.platform.windows && s.target && !live.has(s.target.key)) {
      s.current = s.target = s.capture = s.tree = null;
      s.elements.clear();
      this.view.update(s);
    }
    for (const [id, cap] of s.captures ?? []) {
      if (cap.window && !live.has(cap.window)) s.captures.delete(id);
    }
    // Refreshes can discover a protected owner for a cached target. Drop its
    // preview and OCR/input state before returning any observable result.
    for (const w of windows) {
      if (!isHostProcess(w.app)) continue;
      for (const [id, capture] of s.captures ?? []) {
        if (capture.window !== w.key) continue;
        s.captures.delete(id);
        if (s.capture?.capture_ref === id) s.capture = null;
      }
      if (s.current === w.ref || s.target?.key === w.key) {
        s.current = s.target = s.capture = s.tree = null;
        s.elements.clear();
        this.view.update(s);
      }
    }
    for (const lease of this.virtual.values()) {
      if (!lease.parked?.size) continue;
      for (const key of lease.parked) if (!live.has(key)) lease.parked.delete(key);
      for (const w of windows) {
        if (lease.parked.has(w.key) && !this.untrackedSurface(s, w)) lease.parked.delete(w.key);
      }
    }
    for (const k of this.owners.keys()) if (!live.has(k)) this.owners.delete(k);
    for (const k of this.instances.keys())
      if (!apps.some((a) => a.instance === k)) this.instances.delete(k);
    for (const [k] of s.refs) if (k.startsWith('w:') && !live.has(k.slice(2))) s.refs.delete(k);
    return { apps, windows, screens, cursor: raw.cursor, ready: raw.desktop_ready };
  }
  window(s, inv, ref = s.current) {
    const w = inv.windows.find((t) => t.ref === ref);
    if (!w) fail('window_changed', '请重新 list 并连接目标窗口。');
    requireExternal(w.app);
    return w;
  }
  row(s, w) {
    requireExternal(w.app);
    return {
      window_ref: w.ref,
      app_ref: w.app.ref,
      app: w.app.name,
      title: w.title,
      ...(this.platform.windows && w.app.admin_target
        ? { administrator: true }
        : this.platform.windows &&
          w.app.higher_integrity && { input_blocked: 'elevation_required' }),
      ...(this.platform.windows && { window_class: w.class, owner_window_ref: w.ownerRef }),
      bounds: w.bounds,
      display_ref: w.screen?.ref ?? null,
      display_kind: w.screen?.kind || 'unknown',
      intersects: w.on.map((d) => d.ref),
      is_on_screen: w.onScreen,
      hidden: w.app.hidden,
      minimized: w.minimized ?? null,
      on_current_space: w.onScreen ? true : null,
      owned: w.owner === s.key,
      in_control_scope:
        w.app.known &&
        (this.policy.data.scope === 'full' || w.owner === s.key) &&
        !this.policy.data.held[w.key],
      taken: !!this.policy.data.held[w.key],
      marked: s.marks.get(w.key) || null
    };
  }
  async list(s, inv, a, signal) {
    const extra = !a.include_installed
      ? {}
      : this.platform.windows
        ? await installedWindows(this.platform, s, inv, a, signal)
        : await installedMac(this.platform, s, inv, a, signal);
    const matches = this.platform.windows ? matchesWindowsQuery : matchesMacQuery;
    const windowsQuery = (w) =>
      match(w.title, a.title) &&
      (!a.visible_only || w.onScreen) &&
      matches(s, w.app, a.app, w.title);
    const apps = inv.apps
      .filter((app) => {
        if (isHostProcess(app)) return match(app.name + ' ' + app.bundle, a.app);
        if ((!this.platform.windows || (!a.title && !a.visible_only)) && matches(s, app, a.app))
          return true;
        return inv.windows.some((w) => w.app === app && windowsQuery(w));
      })
      .map((app) =>
        isHostProcess(app)
          ? {
              name: app.name,
              bundle_id: app.bundle,
              windows: []
            }
          : {
              app_ref: app.ref,
              bundle_id: app.bundle,
              name: app.name,
              frontmost: app.front,
              hidden: app.hidden,
              windows: inv.windows
                .filter((w) => w.app === app && windowsQuery(w))
                .map((w) => this.row(s, w))
            }
      );
    return {
      apps,
      displays: inv.screens.map((d) => screenRow(d, s.key)),
      connected: isHostProcess(s.target?.app) ? null : s.current,
      ...extra
    };
  }
  destination(s, inv, w, target) {
    if (target === 'physical') {
      const saved = this.original.get(w.key);
      const screens = inv.screens.filter((d) => d.kind === 'physical');
      return (
        screens.find((d) => d.uuid === saved?.uuid) ||
        screens.find((d) => d.primary) ||
        screens[0] ||
        fail('physical_display_missing')
      );
    }
    if (target === 'virtual') {
      const mine = inv.screens.filter((d) => d.owner === s.key);
      if (mine.length !== 1) fail('select_virtual_display');
      return mine[0];
    }
    const d = inv.screens.find((d) => d.ref === target);
    if (!d || d.kind === 'unknown' || (d.owner && d.owner !== s.key)) fail('display_unavailable');
    return d;
  }
  async move(c, inv, w, a) {
    requireExternal(w.app);
    const { s, signal } = c;
    const saved = this.original.get(w.key);
    let frame, d;
    if (a.operation === 'move_to_display' || a.operation === 'maximize') {
      d = this.destination(
        s,
        inv,
        w,
        a.operation === 'maximize' ? w.screen?.ref : a.target_display
      );
      frame = fit(
        a.operation === 'maximize'
          ? d.work
          : saved?.uuid === d.uuid
            ? saved.bounds
            : { ...w.bounds, x: d.work.x + 32, y: d.work.y + 32 },
        d.work
      );
    } else {
      frame = Object.fromEntries(
        ['x', 'y', 'width', 'height'].map((k) => [k, a[k] ?? w.bounds[k]])
      );
      if (
        !Object.values(frame).every((x) => Number.isFinite(x) && Math.abs(x) < 100000) ||
        frame.width < 1 ||
        frame.height < 1
      )
        fail('invalid_frame');
      const on = layout(inv.screens, frame);
      d = on[0];
      if (!d || on.some((screen) => screen.owner && screen.owner !== s.key))
        fail('invalid_destination');
    }
    const info = await this.platform.native('inspect', nativeTarget(w), signal);
    if (info.fullscreen) fail('exit_fullscreen_first');
    await this.platform.cua(
      s.key,
      'set_window_frame',
      { ...driverTarget(w), ...frame },
      signal,
      () => c.guard(w)
    );
    await delay(100);
    const fresh = await this.inventory(s, signal);
    const moved = this.window(s, fresh, w.ref);
    const actual = await this.platform.native('inspect', nativeTarget(moved), signal);
    moved.minimized = actual.minimized;
    s.elements.clear();
    s.capture = null;
    const result = this.row(s, moved);
    if (moved.screen?.uuid !== d.uuid)
      fail('move_unverified', '窗口没有到达目标屏幕。', { window: result });
    // Only a verified transfer can justify automatic return on deletion.
    if (d.kind === 'virtual' && w.screen?.kind === 'physical') {
      this.original.set(w.key, {
        movedBy: s.key,
        uuid: w.screen.uuid,
        bounds: w.bounds,
        minimized: info.minimized
      });
    }
    if (d.kind === 'physical') this.original.delete(w.key);
    return {
      window: result,
      verified: Object.keys(frame).every((k) => Math.abs(frame[k] - moved.bounds[k]) <= 2),
      display_verified: true
    };
  }
  async virtualDisplay(c, inv, a) {
    const { s, signal } = c;
    if (a.operation === 'create') {
      const { width = 1920, height = 1080, scale = 2 } = a;
      if (
        ![width, height, scale].every(Number.isInteger) ||
        width < 800 ||
        width > 3840 ||
        height < 600 ||
        height > 2160 ||
        ![1, 2].includes(scale) ||
        width * height * scale * scale > 17000000
      )
        fail('invalid_display_mode');
      c.guard();
      const lease = await this.platform.display(
        width,
        height,
        scale,
        String(a.name || 'Agent Desktop').slice(0, 60),
        signal
      );
      lease.owner = s.key;
      try {
        if (inv.screens.some((d) => d.id === lease.id) || this.virtual.has(lease.id))
          fail('display_identity_collision');
        lease.parked = new Set(
          inv.windows.filter((w) => !w.on.length && this.untrackedSurface(s, w)).map((w) => w.key)
        );
        this.virtual.set(lease.id, lease);
        lease.child.once('exit', () => {
          if (this.virtual.get(lease.id) === lease) this.virtual.delete(lease.id);
          this.view.closeDisplay(lease);
        });
        const d = (await this.inventory(s, signal)).screens.find(
          (d) => d.id === lease.id && d.owner === s.key
        );
        if (
          !d ||
          !d.uuid ||
          d.scale !== scale ||
          d.bounds.width !== width ||
          d.bounds.height !== height
        )
          fail('display_mode_mismatch');
        lease.uuid = d.uuid;
        return { display: screenRow(d, s.key), verified: true };
      } catch (e) {
        await lease.close();
        throw e;
      }
    }
    if (a.operation !== 'remove') fail('invalid_display_operation');
    const d = inv.screens.find((d) => d.ref === a.display_ref && d.owner === s.key);
    if (!d) fail('display_not_owned');
    const lease = this.virtual.get(d.id);
    if (!lease || lease.uuid !== d.uuid || lease.owner !== s.key) fail('display_changed');
    const targets = await this.displayWindows(s, inv, d, signal);
    // Protected windows still occupy the display. Never move them as a
    // side effect of removing a screen or cleaning up an old session.
    for (const w of targets) requireExternal(w.app);
    for (const w of targets) await c.authorize(w);
    for (const target of targets) {
      const fresh = await this.inventory(s, signal);
      const w = fresh.windows.find(
        (w) => w.key === target.key && w.on.some((t) => t.uuid === lease.uuid && t.owner === s.key)
      );
      if (w)
        await this.move(c, fresh, w, { operation: 'move_to_display', target_display: 'physical' });
    }
    const left = await this.displayWindows(s, await this.inventory(s, signal), d, signal);
    for (const w of left) requireExternal(w.app);
    if (left.length)
      fail('return_incomplete', '仍有窗口未归还，保留虚拟屏。', {
        windows: left.map((w) => w.ref)
      });
    check(signal);
    c.guard();
    await lease.close();
    for (let i = 0; i < 12; i++) {
      await delay(100);
      if (!(await this.inventory(s, signal)).screens.some((t) => t.uuid === lease.uuid))
        return { removed: d.ref, verified: true };
    }
    fail('display_removal_unverified');
  }
}
