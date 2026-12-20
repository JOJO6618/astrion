import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import { requireExternal } from './self-protection.js';
import { fail, check } from './platform.js';

export const reads = new Set([
  'status',
  'list',
  'list_displays',
  'connect',
  'snapshot',
  'find',
  'take_screenshot',
  'wait_for',
  'clipboard_read',
  'get_cursor_position'
]);
export const actions = new Set([
  ...reads,
  'launch_app',
  'quit_app',
  'force_quit_app',
  'control_window',
  'set_window_frame',
  'virtual_display',
  'move_pointer',
  'click',
  'drag',
  'scroll',
  'type',
  'press_key',
  'set_value',
  'invoke_menu',
  'clipboard_write',
  'select_text',
  'paste',
  'perform_action',
  'run_steps',
  'run_script'
]);
export const token = (prefix) => prefix + randomUUID().replaceAll('-', '').slice(0, 12);
export function identity({ workspace, conversation }) {
  if (
    ![workspace, conversation].every(
      (v) => typeof v === 'string' && v.length > 0 && v.length <= 512
    )
  )
    fail('invalid_identity');
  return JSON.stringify([workspace, conversation]);
}
// A move has no implicit click. Only the user setting controls the travel time.
export function hoverDelay(args) {
  const dwell = args.hover_ms === undefined ? 500 : args.hover_ms;
  if (!Number.isInteger(dwell) || dwell < 0 || dwell > 5000) fail('invalid_hover_ms');
  const options = [
    'motion_ms',
    'duration_ms',
    'animation',
    'smooth',
    'steps',
    'button',
    'count',
    'modifiers'
  ];
  if (options.some((key) => Object.hasOwn(args, key))) fail('invalid_hover_option');
  return dwell;
}
export function request(row, nested = false) {
  if (
    !row ||
    !actions.has(row.action) ||
    !row.arguments ||
    Object.getPrototypeOf(row.arguments) !== Object.prototype ||
    Object.keys(row).some((k) => !['action', 'arguments', 'delivery', 'intent'].includes(k)) ||
    (row.delivery !== undefined && !['background', 'foreground'].includes(row.delivery))
  )
    fail('invalid_action');
  if (nested && (row.delivery !== undefined || row.action.startsWith('run_')))
    fail('invalid_nested_action');
  for (const k of [
    'pid',
    'id',
    'window_id',
    'session',
    'display_id',
    'delivery',
    'delivery_mode',
    'scope',
    'owner',
    'native',
    'permission',
    'approval',
    'element_token',
    'admin_target',
    'adminSession',
    'elevated',
    'higher_integrity',
    'astrion_guard',
    'astrion_exe_cwd',
    'instance',
    'op',
    '__proto__',
    'constructor',
    'prototype'
  ]) {
    if (Object.hasOwn(row.arguments, k)) fail('reserved_argument', k);
  }
  return row;
}
export function appKey(app) {
  requireExternal(app);
  if (!app?.bundle || !app.path) fail('untrusted_application');
  if (app.aumid && /^[\w.-]+![\w.-]+$/.test(app.aumid))
    return JSON.stringify(['aumid', app.aumid.toLowerCase()]);
  if (app.argv?.length) return JSON.stringify([app.bundle, app.path, app.fingerprint]);
  return JSON.stringify([app.bundle, app.path]);
}
// Existing grants carry no elevated authority. Bind new administrator decisions
// to the native executable identity in addition to the ordinary application key.
export function adminIdentity(app) {
  if (!app.admin_target) return null;
  try {
    const stat = fs.statSync(app.path, { bigint: true });
    if (stat.isFile())
      return JSON.stringify([
        app.path,
        String(stat.dev),
        String(stat.ino),
        String(stat.size),
        String(stat.mtimeNs)
      ]);
  } catch {
    /* Unavailable image cannot be authorized. */
  }
  fail('application_changed');
}
export class Policy {
  constructor(file, ask) {
    this.file = file;
    this.ask = ask;
    this.tickets = new Map();
    this.data = {
      scope: 'full',
      animation: false,
      clickEffect: 'rays',
      defaults: [],
      grants: [],
      sessions: {},
      held: {}
    };
    if (file && fs.existsSync(file))
      Object.assign(this.data, JSON.parse(fs.readFileSync(file, 'utf8')));
    if (this.data.clickEffect !== 'ring') this.data.clickEffect = 'rays';
  }
  save() {
    if (!this.file) return;
    const tmp = this.file + '.' + randomUUID();
    fs.writeFileSync(tmp, JSON.stringify(this.data), { flag: 'wx', mode: 0o600 });
    fs.renameSync(tmp, this.file);
  }
  draft(workspace, enabled) {
    const id = randomUUID();
    this.tickets.set(id, { workspace, enabled: enabled === true });
    if (this.tickets.size > 512) this.tickets.delete(this.tickets.keys().next().value);
    return id;
  }
  probe(info) {
    const key = identity(info);
    if (!this.data.sessions[key]) {
      const ticket = this.tickets.get(info.draft);
      const created = Number.isFinite(Number(info.created))
        ? Number(info.created) * 1000
        : Date.parse(info.created);
      const enabled =
        ticket && ticket.workspace === info.workspace
          ? ticket.enabled
          : this.data.defaults.findLast((d) => d.time <= created)?.enabled === true;
      if (ticket) this.tickets.delete(info.draft);
      this.data.sessions[key] = { enabled, pip: true };
      this.save();
    }
    return this.data.sessions[key];
  }
  state(key) {
    return this.data.sessions[key] || { enabled: false, pip: true };
  }
  config() {
    const { scope, animation, clickEffect, defaults, grants } = this.data;
    return {
      scope,
      animation,
      clickEffect,
      enabled: defaults.at(-1)?.enabled === true,
      grants: grants.map(({ id, name, bundle, owner, kind, displayNumber }) => ({
        id,
        name,
        bundle,
        owner,
        ...(kind && { kind }),
        ...(displayNumber && { displayNumber })
      }))
    };
  }
  update({ scope, enabled, animation, clickEffect, revoke }) {
    if (['full', 'limited'].includes(scope)) this.data.scope = scope;
    if (clickEffect === 'rays' || clickEffect === 'ring') this.data.clickEffect = clickEffect;
    if (typeof enabled === 'boolean' && enabled !== this.config().enabled)
      this.data.defaults.push({ time: Date.now(), enabled });
    if (typeof animation === 'boolean') this.data.animation = animation;
    if (typeof revoke === 'string')
      this.data.grants = this.data.grants.filter((g) => g.id !== revoke);
    this.save();
  }
  storeGrant(grant) {
    const before = this.data.grants;
    this.data.grants = [...before.filter((g) => g.id !== grant.id), grant];
    try {
      this.save();
    } catch (error) {
      this.data.grants = before;
      throw error;
    }
  }
  allowed(key, app) {
    const target = appKey(app);
    return this.data.grants.some(
      (g) =>
        g.kind !== 'desktopAccess' &&
        g.target === target &&
        (g.owner === key || g.owner === '*') &&
        (!app.admin_target || (g.kind === 'adminAccess' && g.image === adminIdentity(app)))
    );
  }
  async permit(key, app, signal) {
    check(signal);
    if (this.allowed(key, app)) return;
    const target = appKey(app);
    const image = adminIdentity(app);
    const answer = await this.ask(image ? { ...app, kind: 'adminAccess' } : app, signal, key);
    check(signal);
    if (![1, 2].includes(answer)) fail('application_denied');
    if (appKey(app) !== target || adminIdentity(app) !== image) fail('application_changed');
    const owner = answer === 2 ? '*' : key;
    const previous = this.data.grants.find((g) => g.owner === owner && g.target === target);
    this.storeGrant({
      id: previous?.id ?? randomUUID(),
      owner,
      target,
      ...(image && { kind: 'adminAccess', image }),
      name: app.name,
      bundle: app.bundle
    });
  }
  checkWindow(key, w, approved = true) {
    requireExternal(w?.app);
    if (!w?.app?.known) fail('window_changed');
    if (this.data.held[w.key]) fail('user_in_control');
    if (this.data.scope !== 'full' && w.owner !== key) fail('window_out_of_scope');
    if (approved && !this.allowed(key, w.app)) fail('application_not_authorized');
  }
}
export function intersect(a, b) {
  const axis = (k, l) => Math.max(0, Math.min(a[k] + a[l], b[k] + b[l]) - Math.max(a[k], b[k]));
  return axis('x', 'width') * axis('y', 'height');
}
export function layout(screens, frame) {
  return screens
    .map((s) => [s, intersect(s.bounds, frame)])
    .filter(([, n]) => n > 0)
    .sort((a, b) => b[1] - a[1])
    .map(([s]) => s);
}
export function fit(f, r) {
  const width = Math.min(f.width, r.width),
    height = Math.min(f.height, r.height);
  return {
    width,
    height,
    x: Math.max(r.x, Math.min(r.x + r.width - width, f.x)),
    y: Math.max(r.y, Math.min(r.y + r.height - height, f.y))
  };
}
export function frameKey(w, screens) {
  return JSON.stringify([
    w.key,
    ...['x', 'y', 'width', 'height'].map((k) => w.bounds[k]),
    ...screens.map((s) => [s.uuid, s.scale, s.bounds.x, s.bounds.y, s.pixel_width, s.pixel_height])
  ]);
}
export function point(w, c, x, y) {
  if (
    !c ||
    c.version !== w.version ||
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    x < 0 ||
    y < 0 ||
    x >= c.width ||
    y >= c.height
  )
    fail('stale_or_invalid_capture');
  const fx = (x + c.x) / c.fullWidth,
    fy = (y + c.y) / c.fullHeight;
  return {
    fx,
    fy,
    x: x + c.x,
    y: y + c.y,
    globalX: w.bounds.x + fx * w.bounds.width,
    globalY: w.bounds.y + fy * w.bounds.height
  };
}
