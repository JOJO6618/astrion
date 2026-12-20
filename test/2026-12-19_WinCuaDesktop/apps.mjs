import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { windowsApps } from '../../desktop-electron/src/computer-use/windows-apps.js';
import { catalog, packagedId, search } from './catalog.mjs';

const here = import.meta.dirname;
function pipe(file, args) {
  try {
    const out = execFileSync(file, args, {cwd: here, windowsHide: true, timeout: 45000,
      maxBuffer: 16 * 1024 * 1024, encoding: 'utf8', stdio: ['ignore','pipe','pipe']});
    return JSON.parse(out.replace(/^\uFEFF/, ''));
  } catch (e) {
    throw new Error(`${file} inventory failed (${e.status ?? e.code ?? 'invalid JSON'})`);
  }
}
const sys = pipe('powershell.exe', ['-NoProfile','-NonInteractive','-File','catalog.ps1','-InventoryPipe']);
const p = new Platform(path.resolve(here, '../../output/windows-electron/build/win-unpacked/resources/computer-use'));
const inv = await p.native('inventory');
const start = performance.now();
const raw = pipe('python', ['-B','-X','utf8','-c', `from client import DesktopClient, Path, tempfile, json
with tempfile.TemporaryDirectory() as tmp, DesktopClient(Path(tmp), installed=True) as c:
    c.init()
    print(json.dumps(c.request('list_apps')['structuredContent']['apps']))`]);
const elapsed = Math.round(performance.now()-start);
const platform = {cua: async () => ({data: {apps: raw}})};
const current = await windowsApps(platform, {}, inv);
const empty = await windowsApps(platform, {}, {apps: []});
const index = catalog(raw, sys);
const rows = [...index.values()];
const ids = (list) => new Set(list.map((s) => s?.toLowerCase()).filter((s) => s && /^[\w.-]+![\w.-]+$/.test(s)));
const packaged = ids(raw.map(packagedId));
const old = ids(current.map((a) => a.aumid));
const manifests = ids(sys.manifest.map((a) => a.id));
const names = (s) => s.normalize('NFKC').toLowerCase();
const coverage = {};
for (const source of ['start','folder']) {
  const keys = ids(sys[source].map((a) => a.id));
  const count = (set) => [...keys].filter((k) => set.has(k)).length;
  const desktop = sys[source].filter((a) => a.id && !a.id.includes('!'));
  const links = new Set(sys.links.filter((a) => a.exists).map((a) => names(a.name)));
  coverage[source] = {rows: sys[source].length, packaged: keys.size, inCua: count(packaged),
    current: count(old), confirmedByManifest: count(manifests), nonPackage: desktop.length,
    nonPackageWithSameNameLink: desktop.filter((a) => links.has(names(a.name))).length};
}
const samples = {};
for (const query of ['记事本','notepad','notepad.exe','原神','米哈游启动器','计算器','画图','winword.exe']) {
  const matches = (a) => names(`${a.name} ${a.bundle ?? a.bundle_id}`).includes(query);
  const result = search(index, query);
  samples[query] = {raw: raw.filter(matches).length, current: current.filter(matches).length,
    simulatedNoWindows: empty.filter(matches).length, candidate: result.total,
    top: result.page.slice(0,3).map(({kind,eligible,sources}) => ({kind,eligible,sources}))};
}
const pairs = new Map();
for (const l of sys.links.filter((a) => a.exists)) {
  const key = names(l.path);
  if (!pairs.has(key)) pairs.set(key, new Set());
  pairs.get(key).add(l.args);
}
const report = {sourceErrors: sys.failed, ms: {...sys.timing, cuaWithStartup:elapsed},
  raw: {rows:raw.length, uwp:raw.filter((a) => a.kind === 'uwp').length, packageIds:packaged.size,
    noVisibleInstance:raw.filter((a) => a.running && !inv.apps.some((b) => b.pid === a.pid)).length,
    quotedWithArgs:raw.filter((a) => /^"[^"]+\.exe"\s+./i.test(a.launch_path)).length},
  current: {rows:current.length, packageIds:old.size, notepadInInventory:inv.apps.some((a) => /notepad/i.test(a.path))},
  coverage, manifestIds:manifests.size, multiEntryFamilies: [...new Set([...manifests].map((k) => k.split('!')[0]))]
    .filter((f) => [...manifests].filter((k) => k.startsWith(f+'!')).length > 1).length,
  links: {rows:sys.links.length, localExeExists:sys.links.filter((a) => a.exists).length,
    withArgs:sys.links.filter((a) => a.exists && a.args).length, multipleArgSets:[...pairs.values()].filter((v) => v.size>1).length,
    gameAndLauncherSharedExe:sys.links.some((a) => a.name === '原神' && a.exists && sys.links.some((b) =>
      b.name === '米哈游启动器' && b.exists && names(a.path) === names(b.path)))},
  candidate: {rows:rows.length, eligiblePackages:rows.filter((e) => e.kind === 'package' && e.eligible).length,
    eligibleLinks:rows.filter((e) => e.kind === 'shortcut' && e.eligible).length,
    maintenance:rows.filter((e) => e.kind === 'maintenance').length}, samples};
console.log(JSON.stringify(report));
writeFileSync(path.join(here, 'apps-results.json'), JSON.stringify(report,null,2)+'\n');
