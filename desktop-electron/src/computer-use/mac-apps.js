import fs from 'node:fs';
import path from 'node:path';
import { check, fail } from './platform.js';
import { token } from './policy.js';
import { isHostProcess, requireExternal } from './self-protection.js';

const normalize = (text) =>
  String(text || '')
    .normalize('NFKC')
    .toLowerCase()
    .trim();
const same = (app, entry) => app.bundle === entry.bundle && app.path === entry.path;
const live = (s) => s.catalog && s.catalog.until > Date.now();

export function matchesMacQuery(s, app, query, title) {
  if (!query) return true;
  const needle = normalize(query);
  if ([app.name, app.bundle, title].some((v) => normalize(v).includes(needle))) return true;
  const entry = live(s) && s.catalog.byPath.get(app.path);
  return !!entry && same(app, entry) && entry.names.some((v) => v.includes(needle));
}

async function discover(platform, s, signal) {
  const result = await platform.native('installed', {}, signal);
  check(signal);
  const byPath = new Map();
  for (const entry of result.installed) {
    if (isHostProcess(entry) || !entry.bundle || !entry.path || byPath.has(entry.path)) continue;
    const names = new Set([entry.name, entry.bundle, ...(entry.aliases || [])].map(normalize));
    byPath.set(entry.path, { ...entry, names: [...names], ref: token('l') });
  }
  s.catalog = {
    byPath,
    errors: result.errors ?? [],
    until: Date.now() + 90000,
    cursors: new Map()
  };
}

export async function installedMac(platform, s, inv, a, signal) {
  const query = normalize(a.app);
  let offset = 0;
  if (a.cursor !== undefined) {
    const page = live(s) && s.catalog.cursors.get(a.cursor);
    if (!page || page.query !== query || a.refresh) fail('expired_cursor');
    offset = page.offset;
  } else if (!live(s) || a.refresh === true) await discover(platform, s, signal);
  const { byPath, errors, cursors } = s.catalog;
  const rows = [...byPath.values()]
    .filter((r) => r.names.some((v) => v.includes(query)))
    .sort(
      (a, b) =>
        Number(b.names.includes(query)) - Number(a.names.includes(query)) ||
        a.name.localeCompare(b.name) ||
        a.path.localeCompare(b.path)
    );
  const limit = Number.isInteger(a.limit) ? Math.min(100, Math.max(1, a.limit)) : 60;
  const installed = rows.slice(offset, offset + limit).map((row) => ({
    name: row.name,
    bundle_id: row.bundle,
    version: row.version,
    path: row.path,
    launch_ref: row.ref,
    launchable: true,
    sources: row.sources,
    running: inv.apps.some((app) => !isHostProcess(app) && same(app, row)),
    has_window: inv.windows.some((w) => !isHostProcess(w.app) && same(w.app, row))
  }));
  const next = offset + limit < rows.length ? token('p') : null;
  if (next) cursors.set(next, { query, offset: offset + limit });
  return {
    installed,
    query,
    total: rows.length,
    complete: !errors.length,
    errors,
    truncated: !!next,
    next_cursor: next
  };
}

export async function resolveMac(platform, c, args) {
  const { s, signal } = c;
  const ref = args.launch_ref;
  const bundle = args.bundle_id;
  const matches = live(s)
    ? [...s.catalog.byPath.values()].filter((item) =>
        ref === undefined ? item.bundle === bundle : item.ref === ref
      )
    : [];
  if (ref !== undefined && !matches.length) fail('expired_launch_ref');
  if (matches.length > 1) fail('ambiguous_application');
  const item = matches[0];
  if (item && bundle !== undefined && item.bundle !== bundle) fail('launch_entry_changed');
  const resolved = await platform.native(
    'resolve',
    item
      ? {
          bundle: item.bundle,
          path: item.path,
          file_id: item.file_id,
          exe_id: item.exe_id
        }
      : { bundle },
    signal
  );
  check(signal);
  requireExternal(resolved);
  if (
    item &&
    (!same(resolved, item) || resolved.file_id !== item.file_id || resolved.exe_id !== item.exe_id)
  )
    fail('launch_entry_changed');
  return resolved;
}

// Recheck the exact bundle and executable after consent and driver startup.
// The driver only receives a canonical native path, never a caller-supplied path.
export function verifyMacEntry(entry) {
  requireExternal(entry);
  const stable = (file, id, directory) => {
    if (!id || !path.isAbsolute(file) || fs.realpathSync.native(file) !== file) return false;
    const stat = fs.statSync(file, { bigint: true });
    return (directory ? stat.isDirectory() : stat.isFile()) && `${stat.dev}:${stat.ino}` === id;
  };
  try {
    if (
      entry.path.endsWith('.app') &&
      entry.executable.startsWith(entry.path + '/') &&
      stable(entry.path, entry.file_id, true) &&
      stable(entry.executable, entry.exe_id, false)
    )
      return;
  } catch {
    /* A moved or removed entry must be rediscovered. */
  }
  fail('launch_entry_changed');
}
