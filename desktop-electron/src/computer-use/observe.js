import { setTimeout as delay } from 'node:timers/promises';
import { fail, check } from './platform.js';
import { observeWindows } from './windows-delivery.js';
import { token } from './policy.js';
import { isHostProcess } from './self-protection.js';
import { driverTarget, match, matchesWindowsQuery } from './windows.js';
import { pendingLaunchResult } from './windows-launch.js';
import { matchesMacQuery } from './mac-apps.js';
import { pendingMacLaunch } from './mac-launch.js';

export function remember(s, png, version, region, crop, driverCapture) {
  if (!png) fail('capture_unavailable');
  const bytes = Buffer.from(png, 'base64');
  if (bytes.length < 24 || bytes.readUInt32BE(0) !== 0x89504e47) fail('invalid_png');
  const fullWidth = bytes.readUInt32BE(16),
    fullHeight = bytes.readUInt32BE(20);
  const { x, y, width, height } = region ?? { x: 0, y: 0, width: fullWidth, height: fullHeight };
  if (
    ![x, y, width, height].every(Number.isInteger) ||
    x < 0 ||
    y < 0 ||
    width < 1 ||
    height < 1 ||
    x + width > fullWidth ||
    y + height > fullHeight
  )
    fail('invalid_crop');
  const capture_ref = token('c');
  s.capture = {
    capture_ref,
    driverCapture,
    version,
    x,
    y,
    width,
    height,
    fullWidth,
    fullHeight,
    png: region ? crop(bytes, { x, y, width, height }) : png
  };
  return {
    image: {
      capture_ref,
      width,
      height,
      origin: [x, y],
      full_size: [fullWidth, fullHeight],
      units: 'image_pixels'
    },
    png: s.capture.png
  };
}
function clean(e) {
  const obj = {};
  for (const k of [
    'role',
    'subrole',
    'title',
    'label',
    'name',
    'value',
    'text',
    'description',
    'enabled',
    'focused',
    'selected',
    'frame',
    'actions',
    'identifier',
    'is_password',
    'automation_id',
    'screenshot_frame',
    'role_description',
    'help'
  ]) {
    if (e.is_password && ['value', 'text', 'description', 'help'].includes(k)) continue;
    if (e[k] !== undefined) obj[k] = typeof e[k] === 'string' ? e[k].slice(0, 8192) : e[k];
  }
  return obj;
}
export async function snapshot(desktop, c, w, a) {
  const { s, signal } = c;
  const image = a.include_screenshot === true;
  const params = {
    ...driverTarget(w),
    include_accessibility_tree: true,
    include_screenshot: image,
    tree_format: 'elements',
    max_elements: Math.min(1200, Math.max(1, Number(a.limit) || 400))
  };
  const { data, png, adminSession } = desktop.platform.windows
    ? await observeWindows(desktop, c, w, params)
    : await desktop.platform.cua(
        s.key,
        'get_window_state',
        { ...params, screenshot_format: 'png' },
        signal
      );
  if (data.pid && (data.pid !== w.pid || data.window_id !== w.id))
    fail('snapshot_identity_mismatch');
  s.elements.clear();
  const elements = (data.elements || []).map((e) => {
    const item = clean(e);
    if (e.element_token) {
      item.element_ref = token('e');
      s.elements.set(item.element_ref, {
        ...item,
        version: w.version,
        token: e.element_token,
        adminSession,
        revision: data.ui_tree_revision
      });
    }
    return item;
  });
  const observations = (data.observations || []).map((e) =>
    typeof e === 'string' ? { text: e } : clean(e)
  );
  const fresh = desktop.window(s, await desktop.inventory(s, signal), w.ref);
  if (fresh.version !== w.version) {
    s.elements.clear();
    fail('window_changed');
  }
  const revision = token('t');
  const signature = JSON.stringify([elements.map(({ element_ref, ...e }) => e), observations]);
  const changed = s.tree?.version === w.version ? s.tree.signature !== signature : null;
  const screenshot = image
    ? remember(s, png, w.version, a.region, desktop.view.crop, data.capture_id)
    : {};
  if (image && adminSession) s.capture.adminSession = adminSession;
  s.tree = { version: w.version, revision, signature, adminSession };
  return {
    window: desktop.row(s, w),
    revision,
    changed,
    elements,
    observations,
    truncated: data.truncated,
    degraded: data.degraded,
    ...screenshot
  };
}
export async function observe(desktop, c, w, action, a) {
  const { s, signal } = c;
  if (action === 'take_screenshot' && a.display_ref) {
    const inv = await desktop.inventory(s, signal);
    const d = inv.screens.find((d) => d.ref === a.display_ref);
    if (!d?.uuid) fail('display_changed');
    const { png } = await desktop.platform.native(
      'capture',
      { screen: d.id, uuid: d.uuid },
      signal
    );
    return {
      display_ref: d.ref,
      ...remember(s, png, `display:${d.uuid}`, a.region, desktop.view.crop)
    };
  }
  if (action === 'find' && a.capture_ref) {
    const cap = s.capture;
    if (!cap || cap.capture_ref !== a.capture_ref) fail('expired_capture');
    const { regions } = await desktop.platform.native('recognize', { png: cap.png }, signal);
    return {
      capture_ref: a.capture_ref,
      regions: regions.filter((r) => match(r.text, a.text) && (!a.kind || r.kind === a.kind))
    };
  }
  if (action === 'snapshot' || action === 'take_screenshot')
    return snapshot(desktop, c, w, {
      ...a,
      include_screenshot: action === 'take_screenshot' || a.include_screenshot === true
    });
  if (a.timeout_ms != null && !Number.isFinite(a.timeout_ms)) fail('invalid_timeout');
  const stop = Date.now() + Math.max(0, Math.min(30000, Number(a.timeout_ms ?? 3000)));
  for (;;) {
    check(signal);
    const inv = await desktop.inventory(s, signal);
    const current = inv.windows.find(
      (t) =>
        !isHostProcess(t.app) &&
        (t.ref === w?.ref ||
          (!w &&
            match(t.title, a.title) &&
            (desktop.platform.windows
              ? matchesWindowsQuery(s, t.app, a.app, t.title)
              : matchesMacQuery(s, t.app, a.app, t.title))))
    );
    let matches = [],
      unknown = false;
    if (current && (action === 'find' || a.text || a.role || a.name || a.enabled !== undefined)) {
      const snap = await snapshot(desktop, c, current, {});
      matches = [...snap.elements, ...snap.observations].filter(
        (e) =>
          match(e.role, a.role) &&
          match(e.label || e.title || e.name, a.name) &&
          match([e.label, e.title, e.name, e.value, e.text, e.description].join(' '), a.text) &&
          (a.enabled === undefined || e.enabled === a.enabled)
      );
      unknown = !!snap.degraded || !!snap.truncated;
    } else if (current) matches = [desktop.row(s, current)];
    const satisfied = a.exists === false ? !matches.length && !unknown : !!matches.length;
    if (action === 'find' || satisfied || Date.now() >= stop) {
      const pending =
        !w && s.pendingLaunch
          ? desktop.platform.windows
            ? !current && (await pendingLaunchResult(desktop, s, inv, signal))
            : pendingMacLaunch(desktop, s, inv, signal)
          : null;
      return {
        ...(pending && { pending_launch: pending }),
        matches: matches.slice(0, 120),
        condition: satisfied ? 'satisfied' : unknown ? 'unknown' : 'not_satisfied'
      };
    }
    await delay(150);
  }
}
