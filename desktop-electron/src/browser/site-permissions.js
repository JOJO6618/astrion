import { randomUUID } from 'node:crypto';
import { DEFAULTS, changePolicy, permissionKeys, readPolicy, siteOrigin } from './site-policy.js';

function currentOrigin(tab) {
  const wc = tab?.view?.webContents;
  return wc && !wc.isDestroyed() && !tab.pendingURL && !tab.error ? siteOrigin(wc.getURL()) : '';
}

export class SitePermissions {
  constructor(manager, profile) {
    this.manager = manager;
    this.profile = profile;
    this.pending = new Map();
    this.policy = readPolicy(profile.data.sitePolicy);
    const ses = profile.session;
    ses.setPermissionCheckHandler((wc, permission, origin, details) => {
      const tab = manager.byContents(wc);
      const keys = permissionKeys(permission, details);
      const source = siteOrigin(details?.requestingUrl || origin);
      if (!source || !keys.length || tab?.profile !== profile || tab.remote || source !== currentOrigin(tab)) return false;
      if (origin && !source.startsWith('file:') && siteOrigin(origin) !== source) return false;
      return keys.every(key => this.rule(source, key) === 'allow' &&
        (key !== 'pointerLock' || this.canLock(tab)));
    });
    ses.setPermissionRequestHandler((wc, permission, callback, details) => {
      const tab = manager.byContents(wc);
      const source = siteOrigin(details?.requestingUrl || (details?.isMainFrame === false ? '' : wc.getURL()));
      if (!source || source !== currentOrigin(tab) || tab?.profile !== profile || tab.remote ||
          (permission === 'pointerLock' && !this.canLock(tab))) return callback(false);
      this.request(tab, permissionKeys(permission, details), callback);
    });
  }

  rule(origin, key) {
    return this.policy.sites[origin]?.[key] ?? this.policy.defaults[key];
  }

  settings() {
    const { sites, defaults } = this.policy;
    return { sites, canResetDefaults: Object.keys(DEFAULTS).some(key => defaults[key] !== DEFAULTS[key]) };
  }

  update(changes) {
    const next = changes.reduce(changePolicy, this.policy);
    const previous = this.profile.data.sitePolicy;
    this.profile.data.sitePolicy = next;
    try { this.profile.flush(true); }
    catch (error) { this.profile.data.sitePolicy = previous; throw error; }
    this.policy = next;
    for (const tab of this.manager.tabs.values()) {
      if (tab.profile === this.profile) this.syncAudio(tab);
    }
    // A burst can contain several files. An explicit permanent download grant
    // also releases the other valid transfers already queued for this site.
    for (const row of this.pending.values()) {
      if (!changes.some(({ origin, key }) => (!origin || origin === row.origin) &&
          (key === '*' || row.keys.includes(key)))) continue;
      const approved = row.ask.includes('multipleDownloads') && this.valid(row) && changes.some(change =>
        change.origin === row.origin && change.key === 'multipleDownloads' && change.value === 'allow');
      this.finish(row, approved);
    }
    this.manager.publish();
  }

  editTab(host, tab, change) {
    if (!host.presented || host.detached || !host.window.isFocused() || !host.lease || tab.remote ||
        tab.owner !== host.owner || tab.profile !== this.profile || !change) throw new Error('stale_browser_view');
    // Internal pages hide the native web surface. The active, owned management tab
    // is the only place that can edit defaults or another site's saved rules.
    if (tab.section === 'permissions') {
      if (host.active() !== tab || (change.origin !== null && !Object.hasOwn(this.policy.sites, change.origin))) {
        throw new Error('stale_browser_view');
      }
    } else if (!host.visible || !change.origin || currentOrigin(tab) !== change.origin ||
        (host.active() !== tab && change.key !== 'sound')) throw new Error('stale_browser_view');
    this.update([change]);
  }

  tabState(tab) {
    const origin = currentOrigin(tab);
    if (!origin || tab.remote) return {};
    return { site: { origin, rules: this.policy.sites[origin] || {} },
      audible: !!tab.audible, muted: this.rule(origin, 'sound') !== 'allow' };
  }

  syncAudio(tab) {
    const wc = tab.view?.webContents;
    if (!wc || wc.isDestroyed()) return;
    const origin = currentOrigin(tab);
    const muted = tab.remote || !origin || this.rule(origin, 'sound') !== 'allow';
    if (wc.isAudioMuted() !== muted) wc.setAudioMuted(muted);
  }

  foreground(tab) {
    const host = this.manager.hostFor(tab.owner);
    return !!host?.lease && host.presented && host.visible && host.window.isFocused() && host.active() === tab;
  }

  canLock(tab) {
    return this.foreground(tab) && !tab.automating && tab.gestureUntil > Date.now();
  }

  popupAllowed(tab) {
    const origin = currentOrigin(tab);
    if (!origin) return false;
    if (this.rule(origin, 'popups') === 'allow') return true;
    // One direct link click may open a new tab. Block unsolicited windows.
    if (!(tab.popupUntil > Date.now())) return false;
    tab.popupUntil = 0;
    return true;
  }

  request(tab, keys, callback) {
    const origin = currentOrigin(tab);
    if (!origin || !keys.length || tab.remote || tab.profile !== this.profile || !this.manager.hostFor(tab.owner)) return callback(false);
    if (keys.some(key => this.rule(origin, key) === 'block')) return callback(false);
    const ask = keys.filter(key => this.rule(origin, key) === 'ask');
    if (!ask.length) return callback(true);
    const repeated = !ask.includes('multipleDownloads') && [...this.pending.values()].some(row =>
      row.tab === tab && row.ask.some(key => ask.includes(key)));
    if (this.pending.size >= 32 || repeated) return callback(false);
    const row = { id: randomUUID(), owner: tab.owner, tab, origin, keys, ask, callback };
    const cancel = () => {
      if (!this.pending.has(row.id)) return;
      this.finish(row, false);
      this.manager.publish();
    };
    row.timer = setTimeout(cancel, 60000);
    this.pending.set(row.id, row);
    this.manager.publish();
    return cancel;
  }

  valid(row) {
    const { tab, owner, origin } = row;
    return this.manager.tabs.get(tab.id) === tab && tab.owner === owner && !!this.manager.hostFor(owner) &&
      tab.profile === this.profile && currentOrigin(tab) === origin;
  }

  resolve(host, id, decision) {
    const row = this.pending.get(id);
    if (!row || row.owner !== host.owner || !this.foreground(row.tab) || this.manager.hostFor(row.owner) !== host ||
        !['once', 'always', 'deny', 'block'].includes(decision)) throw new Error('stale_browser_view');
    if (!this.valid(row)) { this.finish(row, false); this.manager.publish(); return; }
    this.pending.delete(id);
    clearTimeout(row.timer);
    try {
      if (decision === 'always' || decision === 'block') {
        this.update(row.ask.map(key => ({ origin: row.origin, key, value: decision === 'always' ? 'allow' : 'block' })));
      }
    } catch (error) { row.callback(false); this.manager.publish(); throw error; }
    row.callback(decision === 'once' || decision === 'always');
    this.manager.publish();
  }

  finish(row, allowed) {
    if (!this.pending.delete(row.id)) return;
    clearTimeout(row.timer);
    row.callback(allowed);
  }

  denyStale() {
    for (const row of this.pending.values()) if (!this.valid(row)) this.finish(row, false);
  }

  snapshot(owner) {
    return [...this.pending.values()].filter(row => row.owner === owner && this.valid(row))
      .map(({ id, tab, ask, origin }) => ({ id, tabId: tab.id, permissions: ask, origin }));
  }

  dispose() {
    for (const row of this.pending.values()) this.finish(row, false);
    this.profile.session.setPermissionCheckHandler(null);
    this.profile.session.setPermissionRequestHandler(null);
  }
}
