// Experimental discovery index. Never execute strings from the index.
import { randomUUID } from 'node:crypto';
import { win32 } from 'node:path';

const norm = (s) => (s ?? '').normalize('NFKC').trim().toLowerCase();
const valid = /^[\w.-]+![\w.-]+$/;
const packaged = /^shell:appsfolder\\([\w.-]+![\w.-]+)$/i;
const localExe = /^[a-z]:\\[^:"\r\n]+\.exe$/i;
const maintenance = /卸载|修复|帮助|文档|unins\w*|repair|help|manual/i;
export function packagedId(row) {
  const id = packaged.exec(row.launch_path)?.[1];
  return id && norm(id.split('!')[0]) === norm(row.bundle_id) ? norm(id) : null;
}

export function catalog(raw, sys) {
  const entries = new Map();
  const manifests = new Map(sys.manifest.map((m) => [norm(m.id), m.exe]));
  function add(key, source, name, kind, eligible, aliases = []) {
    const row = entries.get(key) ?? { ref: randomUUID(), sources: new Set(), names: new Set(), kind, eligible: false };
    row.sources.add(source);
    row.eligible ||= eligible;
    for (const s of [name, ...aliases]) if (s) row.names.add(norm(s));
    entries.set(key, row);
  }
  function addId(id, source, name) {
    const key = norm(id);
    const registered = source !== 'cua' && manifests.has(key);
    const exe = manifests.get(key);
    add(key, source, name, 'package', registered, [key, exe, exe && win32.parse(exe).name]);
  }
  for (const source of ['start', 'folder']) {
    for (const { name, id } of sys[source]) {
      if (valid.test(id)) addId(id, source, name);
    }
  }
  for (const app of raw) {
    const id = packagedId(app);
    if (id) addId(id, 'cua', app.name);
  }
  for (const l of sys.links) {
    if (!localExe.test(l.path)) continue;
    const exe = win32.basename(l.path);
    const kind = maintenance.test(`${l.name} ${exe} ${l.args}`) ? 'maintenance' : 'shortcut';
    add('link:' + norm(l.link), l.source, l.name, kind, l.exists && kind === 'shortcut', [exe, win32.parse(exe).name]);
  }
  return entries;
}

export function search(entries, query, offset = 0, limit = 20) {
  const q = norm(query);
  const matches = Array.from(entries.values()).filter((e) => [...e.names].some((s) => s.includes(q)));
  const rank = (e) => 4 * Number(e.kind === 'maintenance') + 2 * Number(!e.eligible) + Number(!e.names.has(q));
  matches.sort((a,b) => rank(a) - rank(b));
  const page = matches.slice(offset, offset + limit).map(({ref, kind, eligible, sources}) =>
    ({ref, kind, eligible, sources: [...sources]}));
  return { page, total: matches.length, next: offset + limit < matches.length ? offset + limit : null };
}

// Reject changes made after approval, including changed arguments and working directory.
export function stillMatches(a, b) {
  return Boolean(a && b && a.exists && b.exists && localExe.test(b.path) &&
    ['link','path','args','cwd','source','fileId','targetId'].every((k) => typeof a[k] === 'string' && a[k] === b[k]) &&
    a.fileId && a.targetId);
}
