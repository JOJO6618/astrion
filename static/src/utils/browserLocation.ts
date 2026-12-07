// Opaque Remote frames keep their URL in the authenticated viewer's history.
// Native Location cannot be replaced, so application routing reads this shared facade.
type RemoteNavigation = { href: string; navigate: (url: string, replace: boolean) => void };
declare global {
  interface Window {
    __ASTRION_REMOTE_NAVIGATION__?: RemoteNavigation;
  }
}
const current = () => new URL(window.__ASTRION_REMOTE_NAVIGATION__?.href || window.location.href);
export const browserLocation = {
  get pathname() {
    return current().pathname;
  },
  get search() {
    return current().search;
  },
  get hash() {
    return current().hash;
  },
  set hash(value: string) {
    const bridge = window.__ASTRION_REMOTE_NAVIGATION__;
    if (!bridge) {
      window.location.hash = value;
      return;
    }
    const before = current().href;
    const after = current();
    after.hash = value;
    history.pushState(history.state, '', after.href);
    window.dispatchEvent(new HashChangeEvent('hashchange', { oldURL: before, newURL: after.href }));
  },
  get origin() {
    return current().origin;
  },
  get href() {
    return current().href;
  },
  set href(value: string) {
    this.assign(value);
  },
  assign(value: string | URL) {
    const bridge = window.__ASTRION_REMOTE_NAVIGATION__;
    if (bridge) bridge.navigate(String(value), false);
    else window.location.assign(value);
  },
  replace(value: string | URL) {
    const bridge = window.__ASTRION_REMOTE_NAVIGATION__;
    if (bridge) bridge.navigate(String(value), true);
    else window.location.replace(value);
  },
  reload() {
    const bridge = window.__ASTRION_REMOTE_NAVIGATION__;
    if (bridge) bridge.navigate(bridge.href, true);
    else window.location.reload();
  }
};
