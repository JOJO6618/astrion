import fs from 'node:fs';
import path from 'node:path';
import { randomUUID, createHash } from 'node:crypto';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { check, fail } from './platform.js';
import { isHostProcess } from './self-protection.js';

const norm = (s) =>
  String(s ?? '')
    .normalize('NFKC')
    .trim()
    .toLowerCase();
const local = /^[a-z]:\\[^"\r\n:]+\.exe$/i;
const packaged = /^[\w.-]+![\w.-]+$/;
const maintenance = /卸载|修复|帮助|文档|unins\w*|repair|\bhelp\b|manual/i;
const restricted =
  /^(?:cmd|powershell(?:_ise)?|pwsh|wscript|cscript|mshta|rundll32|regsvr32|msiexec|explorer|conhost|wt|reg|schtasks|mmc|control|wsl|bash|pythonw?\d*|node|javaw?|chrome|msedge|firefox|brave|opera|vivaldi)\.exe$/i;
const id = () => randomUUID().replaceAll('-', '');
let cached;

async function readDirectory(verify = '') {
  const dir = path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0');
  const script = fs.readFileSync(new URL('./windows-catalog.ps1', import.meta.url), 'utf8');
  const { stdout } = await promisify(execFile)(
    path.join(dir, 'powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', script],
    {
      windowsHide: true,
      timeout: 25000,
      maxBuffer: 12 * 1024 * 1024,
      env: {
        ...Object.fromEntries(
          [
            'SystemRoot',
            'WINDIR',
            'SystemDrive',
            'USERPROFILE',
            'TEMP',
            'TMP',
            'LOCALAPPDATA',
            'APPDATA',
            'ProgramData',
            'ProgramFiles',
            'ProgramFiles(x86)',
            'CommonProgramFiles',
            'CommonProgramFiles(x86)',
            'COMSPEC',
            'PATHEXT',
            'PUBLIC',
            'HOMEDRIVE',
            'HOMEPATH',
            'ProgramW6432',
            'PROCESSOR_ARCHITECTURE'
          ].map((k) => [k, process.env[k]])
        ),
        PATH: `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}`,
        ASTRION_VERIFY_APP: verify,
        PSModulePath: path.join(dir, 'Modules')
      }
    }
  );
  return JSON.parse(stdout.replace(/^\uFEFF/, ''));
}
function directory(refresh) {
  if (!cached || refresh || cached.until < Date.now()) {
    const entry = { until: Date.now() + 90000 };
    entry.pending = readDirectory().catch(() => {
      if (cached === entry) cached = null;
      return { failed: { system: 1 } };
    });
    cached = entry;
  }
  return cached.pending;
}
function stamp(file) {
  const st = fs.statSync(file, { bigint: true });
  if (!st.isFile()) throw Error('invalid_file');
  return [st.dev, st.ino, st.size, st.mtimeNs, st.ctimeNs].join('/');
}
function fingerprint(row) {
  const files = row.aumid ? [] : [stamp(row.path)];
  if (
    row.link &&
    (fs.lstatSync(row.link).isSymbolicLink() || fs.statSync(row.link).size > 1024 * 1024)
  )
    fail('invalid_link');
  if (row.link)
    files.push(
      stamp(row.link),
      createHash('sha256').update(fs.readFileSync(row.link)).digest('hex')
    );
  return createHash('sha256')
    .update(JSON.stringify([row.path, row.link, row.argv, row.cwd, files]))
    .digest('hex');
}
export function verifyEntry(entry) {
  try {
    if (entry.fingerprint === fingerprint(entry)) return;
  } catch {
    /* Removed or replaced while consent was open. */
  }
  fail('launch_entry_changed');
}

export function buildCatalog(raw, sys, inv) {
  const rows = new Map();
  const manifest = new Map((sys.manifest ?? []).map((m) => [norm(m.id), m.exe]));
  const registered = new Set();
  const add = (key, row, source, aliases = []) => {
    const old = rows.get(key);
    const item = old ?? { ...row, aliases: new Set(), sources: new Set(), launch_ref: 'l' + id() };
    item.sources.add(source);
    for (const alias of [row.name, row.bundle, ...aliases])
      if (alias) item.aliases.add(norm(alias));
    if (!old) rows.set(key, item);
  };
  function app(name, aumid, source) {
    const key = norm(aumid);
    if (!packaged.test(aumid)) return;
    const exe = manifest.get(key);
    add(
      key,
      {
        name,
        bundle: aumid,
        exe,
        aumid,
        path: `shell:AppsFolder\\${aumid}`,
        kind: 'package',
        launchable: registered.has(key) && manifest.has(key) && !restricted.test(exe)
      },
      source,
      [exe]
    );
  }
  for (const source of ['start', 'folder']) {
    for (const row of sys[source] ?? []) {
      if (!row.name || !packaged.test(row.id)) continue;
      registered.add(norm(row.id));
      app(row.name, row.id, source);
    }
  }
  function desktop(name, file, source, link) {
    if (!name || !local.test(file)) return;
    try {
      const exe = fs.realpathSync.native(file);
      if (!local.test(exe) || !fs.statSync(exe).isFile()) return;
      const bundle = path.win32.basename(exe).toLowerCase();
      const args = link?.args?.trim() || '';
      const cwd = link?.cwd || '';
      const argv = args ? args.split(/ +/) : [];
      const safe =
        argv.length <= 12 &&
        argv.every((a) => /^--?[\w.-]+(?:=[\w.-]+)?$/.test(a)) &&
        !/debug|inspect|script|command|extension|plugin|load|profile|runas|elevat/i.test(args);
      const kind = maintenance.test(`${name} ${bundle} ${args}`) ? 'maintenance' : 'application';
      const allowed =
        kind === 'application' &&
        !restricted.test(bundle) &&
        safe &&
        (!cwd ||
          (/^[a-z]:\\/i.test(cwd) &&
            norm(path.win32.resolve(cwd)) === norm(path.win32.dirname(exe))));
      const key = JSON.stringify([exe.toLowerCase(), argv, norm(cwd), kind]);
      add(
        key,
        { name, path: exe, bundle, argv, cwd, link: link?.link, kind, launchable: allowed },
        source
      );
    } catch {
      /* Stale or inaccessible shortcut. */
    }
  }
  for (const link of sys.links ?? [])
    if (link.exists) desktop(link.name, link.path, link.source, link);
  for (const row of raw) {
    const aumid = /^shell:appsfolder\\([\w.-]+![\w.-]+)$/i.exec(row.launch_path)?.[1];
    if (aumid && norm(aumid.split('!')[0]) === norm(row.bundle_id)) app(row.name, aumid, 'cua');
    else if (row.kind !== 'uwp' && row.launch_path && !row.running)
      desktop(row.name, row.launch_path.replace(/^"([^"]+)"$/, '$1'), 'cua');
  }
  for (const row of inv.apps) {
    if (isHostProcess(row)) continue;
    if (row.aumid) app(row.name, row.aumid, 'running');
    else desktop(row.name, row.path, 'running');
  }
  // Preserve discovery when a Shell registration has no verified launch target.
  const seenNames = new Set([...rows.values()].flatMap((row) => [...row.aliases]));
  for (const source of ['start', 'folder']) {
    for (const entry of sys[source] ?? []) {
      if (!entry.name || !entry.id || packaged.test(entry.id) || seenNames.has(norm(entry.name)))
        continue;
      add(
        'shell:' + norm(entry.id),
        {
          name: entry.name,
          kind: maintenance.test(entry.name) ? 'maintenance' : 'shell',
          launchable: false
        },
        source
      );
    }
  }
  for (const row of rows.values()) {
    if (!row.aumid && norm(row.path) === norm(process.execPath)) row.launchable = false;
    if (row.launchable) {
      try {
        row.fingerprint = fingerprint(row);
      } catch {
        row.launchable = false;
      }
    }
  }
  return [...rows.values()];
}

export async function windowsApps(platform, s, inv, signal, refresh = false) {
  const [sys, result] = await Promise.all([
    directory(refresh),
    platform.cua(s.key, 'list_apps', {}, signal).catch(() => null)
  ]);
  check(signal);
  const raw = result?.data?.apps;
  const errors = Object.keys(sys.failed ?? {}).filter((k) => sys.failed[k]);
  if (!Array.isArray(raw)) errors.push('cua');
  const rows = buildCatalog(raw ?? [], sys, inv);
  s.catalog = { rows, errors, until: Date.now() + 90000, cursors: new Map() };
  return rows;
}
export async function installedWindows(platform, s, inv, a, signal) {
  const query = norm(a.app);
  let offset = 0;
  if (a.cursor !== undefined) {
    const saved = s.catalog?.cursors.get(a.cursor);
    if (!saved || saved.query !== query || s.catalog.until < Date.now()) fail('expired_cursor');
    offset = saved.offset;
  } else if (!s.catalog || s.catalog.until < Date.now() || a.refresh === true) {
    await windowsApps(platform, s, inv, signal, a.refresh === true);
  }
  const { rows, errors, cursors } = s.catalog;
  const rank = (r) =>
    Number(!r.launchable) * 4 +
    Number(r.kind === 'maintenance') * 2 +
    Number(!r.aliases.has(query));
  const matches = rows
    .filter((r) => [...r.aliases].some((v) => v.includes(query)))
    .sort((a, b) => rank(a) - rank(b));
  const limit = Number.isInteger(a.limit) ? Math.min(100, Math.max(1, a.limit)) : 60;
  const page = matches.slice(offset, offset + limit);
  const presence =
    page.length && platform.native
      ? await platform
          .native('presence', { targets: page.map(presenceTarget) }, signal)
          .catch(() => null)
      : null;
  check(signal);
  const installed = page.map((r, i) => ({
    name: r.name,
    bundle_id: r.bundle,
    kind: r.kind,
    launchable: r.launchable,
    launch_ref: r.launchable ? r.launch_ref : undefined,
    sources: [...r.sources],
    running:
      inv.apps.some((v) => matchesWindows(v, r)) ||
      presence?.running[i] ||
      (presence && (r.exe || !r.aumid) ? false : null),
    has_window: inv.windows.some((w) => matchesWindows(w.app, r))
  }));
  const next_cursor = offset + limit < matches.length ? id() : null;
  if (next_cursor) cursors.set(next_cursor, { query, offset: offset + limit });
  return {
    installed,
    query,
    total: matches.length,
    complete: !errors.length,
    errors,
    truncated: !!next_cursor,
    next_cursor
  };
}
export async function resolveWindows(d, c, bundle, ref) {
  const { s, signal } = c;
  if (ref && (!s.catalog || s.catalog.until < Date.now())) fail('expired_launch_ref');
  const rows =
    s.catalog?.until > Date.now()
      ? s.catalog.rows
      : await windowsApps(d.platform, s, await d.inventory(s, signal), signal);
  if (
    !ref &&
    rows.some((r) => !r.launchable && r.aliases.has(norm(bundle))) &&
    !rows.some((r) => r.launchable && r.aliases.has(norm(bundle)))
  )
    fail('application_not_launchable');
  const matches = rows.filter(
    (r) => r.launchable && (ref ? r.launch_ref === ref : r.aliases.has(norm(bundle)))
  );
  if (matches.length !== 1) fail(matches.length ? 'ambiguous_application' : 'unknown_application');
  const row = matches[0];
  if (bundle && !row.aliases.has(norm(bundle))) fail('launch_entry_changed');
  verifyEntry(row);
  return row;
}
export function matchesWindows(app, target) {
  if (!target.path) return false;
  return target.aumid
    ? norm(app.aumid) === norm(target.aumid)
    : norm(app.path) === norm(target.path);
}

export function presenceTarget(row) {
  return row.aumid ? { exe: row.exe, aumid: row.aumid } : { exe: row.bundle, path: row.path };
}

export async function verifyPackage(row, signal) {
  const result = await readDirectory(row.aumid).catch(() => null);
  check(signal);
  if (
    !result ||
    !result.manifest?.some(
      (m) => norm(m.id) === norm(row.aumid) && norm(m.exe) === norm(row.exe)
    ) ||
    ![...result.start, ...result.folder].some((m) => norm(m.id) === norm(row.aumid))
  )
    fail('launch_entry_changed');
}
