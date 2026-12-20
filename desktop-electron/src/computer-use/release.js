import { manage } from './management.js';
import { fail } from './platform.js';

// Automatic cleanup has less authority than the user's explicit Settings action.
// Use one inventory for selection and preflight, then recheck at each driver write.
async function returnOwnedWindows(d, s, lease) {
  const inv = await d.inventory(s);
  const display = inv.screens.find((t) => t.owner === s.key && t.uuid === lease.uuid);
  if (!display || d.virtual.get(display.id) !== lease) return;
  const guard = (w) => {
    if (d.virtual.get(display.id) !== lease) fail('display_changed');
    if (!w) return;
    if (d.policy.data.held[w.key]) fail('user_in_control');
    if (d.owners.get(w.key) !== s.key && d.original.get(w.key)?.movedBy !== s.key)
      fail('window_out_of_scope');
  };
  const context = { s, guard, authorize: guard, signal: new AbortController().signal };
  await d.virtualDisplay(context, inv, { operation: 'remove', display_ref: display.ref });
  d.invalidate();
}

// Called only after the authoritative store deletes an idle conversation.
// Never close user applications. If an unrecognised window is on a display,
// leave the lease available to the local user under Settings for recovery.
export async function release(d, key) {
  const s = d.sessions.get(key);
  if (d.desktopHeld===key) d.desktopHeld=null;
  d.interrupt(key);
  const data = d.policy.data;
  delete data.sessions[key];
  data.grants = data.grants.filter((row) => row.owner !== key);
  d.policy.save();
  if (s) {
    d.view.update(s);
    for (const [sender, sub] of d.view.watchers) if (sub.s === s) d.view.unwatch(sender);
    for (const lease of d.virtual.values()) {
      if (lease.owner !== key) continue;
      d.view.closeDisplay(lease);
      lease.detached = true;
      try {
        await d.enqueue(() => returnOwnedWindows(d, s, lease));
      } catch {
        /* The lease remains available to the user. */
      }
    }
  }
  for (const [id, owner] of d.owners) if (owner === key) d.owners.delete(id);
  for (const [id, owner] of d.instances) if (owner === key) d.instances.delete(id);
  d.platform.close(key);
  d.sessions.delete(key);
  return { success: true };
}

export async function detachedDisplays(d) {
  const result = [];
  for (const lease of d.virtual.values()) {
    if (!lease.detached) continue;
    const s = d.get(lease.owner);
    const inv = await d.inventory(s);
    const display = inv.screens.find((t) => t.owner === lease.owner && t.uuid === lease.uuid);
    if (!display) continue;
    result.push({
      id: lease.uuid,
      name: display.name,
      count: (await d.displayWindows(s, inv, display)).length
    });
  }
  return result;
}
export async function recover(d, id) {
  const lease = [...d.virtual.values()].find((t) => t.detached && t.uuid === id);
  if (!lease) throw Error('display_changed');
  const s = d.get(lease.owner);
  const inv = await d.inventory(s);
  const display = inv.screens.find((t) => t.owner === lease.owner && t.uuid === lease.uuid);
  if (!display) throw Error('display_changed');
  await manage(d, s, 'remove', { ref: display.ref });
  d.platform.close(lease.owner);
  d.sessions.delete(lease.owner);
}
