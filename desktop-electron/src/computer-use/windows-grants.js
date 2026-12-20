import { createHash, randomUUID } from 'node:crypto';
import { appKey } from './policy.js';
import { check, fail } from './platform.js';

const digest = (value) => createHash('sha256').update(JSON.stringify(value)).digest('hex');
const desktopApp = (w) => digest(appKey(w.app));

export function displayNumber(device, index) {
  const match = /^(?:\\\\\.\\)?DISPLAY(\d+)$/i.exec(device ?? '');
  return match ? Number(match[1]) : index + 1;
}

// Display IDs and references are transient. Include the physical interfaces and
// layout in the persistent key. With no interface, also require the same handle.
export function desktopKey(screen, screens) {
  const identity = (d) => [d.uuid, d.interfaces?.length ? d.interfaces : d.id, d.bounds, d.scale];
  return (
    'desktop:' + digest([identity(screen), screens.map((d) => JSON.stringify(identity(d))).sort()])
  );
}

export async function shareDesktop(d, c, inv, screen, candidates, refresh) {
  const { s, signal } = c;
  const target = desktopKey(screen, inv.screens);
  const grants = d.policy.data.grants.filter(
    (g) =>
      g.kind === 'desktopAccess' && g.target === target && (g.owner === s.key || g.owner === '*')
  );
  const apps = new Set(grants.flatMap((g) => g.apps));
  const covered = (w) => apps.has(desktopApp(w)) || d.policy.allowed(s.key, w.app);
  if (!grants.length || (refresh && candidates.some((w) => !covered(w)))) {
    const names = [...new Set(candidates.map((w) => w.app.name))];
    const prompt = {
      kind: 'desktopAccess',
      displayNumber: screen.number,
      name: screen.name,
      bundle: `${screen.bounds.width} × ${screen.bounds.height}`,
      path: names.join('\n')
    };
    const choice = await d.policy.ask(prompt, signal, s.key);
    check(signal);
    if (![1, 2].includes(choice) || !d.policy.state(s.key).enabled) fail('desktop_denied');
    const owner = choice === 2 ? '*' : s.key;
    // An expansion for one conversation must never extend a global grant.
    const previous = grants.find((g) => g.owner === owner);
    const grant = {
      id: previous?.id ?? randomUUID(),
      kind: prompt.kind,
      target,
      owner,
      name: prompt.name,
      bundle: prompt.bundle,
      displayNumber: screen.number,
      apps: [...new Set([...(previous?.apps ?? []), ...candidates.map(desktopApp)])]
    };
    d.policy.storeGrant(grant);
    for (const id of grant.apps) apps.add(id);
  }
  return { target, instances: new Set(candidates.filter(covered).map((w) => w.app.instance)) };
}

export function revokeDesktop(d, s) {
  if (!s.share) return;
  const target = s.share.target;
  d.policy.data.grants = d.policy.data.grants.filter(
    (g) =>
      g.kind !== 'desktopAccess' || g.target !== target || (g.owner !== s.key && g.owner !== '*')
  );
  d.policy.save();
}
