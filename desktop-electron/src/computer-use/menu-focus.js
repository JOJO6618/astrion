// Private protocol between Electron and its per-conversation embedded driver.
// No display identity is accepted from a computer_use argument.
export const focusKey = 'astrion/menu-focus-v1';
const menuActions = new Set(['click', 'press_key', 'hotkey', 'invoke_menu', 'set_value']);
const ambiguous = new Set(['target_occluded', 'tool_invocation_failed']);
const preflight = new Set([
  'popup_menu_would_raise_window',
  'context_menu_would_raise_window',
  'select_menu_would_raise_window',
  'user_busy'
]);
const id = (n) => Number.isSafeInteger(n) && n > 0 && n <= 0xffffffff;
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

// Read the lease again immediately before the actual MCP write. The driver
// independently checks geometry, key owner and WindowServer identity.
export function menuBinding(desktop, c, window, name) {
  if (c.delivery !== 'background' || !menuActions.has(name)) return;
  const screen = window.screen;
  const key = c.s.key;
  if (
    !window.onScreen ||
    !window.app?.known ||
    window.app.hidden ||
    window.app.front ||
    !id(window.pid) ||
    window.pid !== window.app.pid ||
    !id(window.id) ||
    window.on?.length !== 1 ||
    window.on[0]?.id !== screen?.id ||
    screen?.kind !== 'virtual' ||
    screen.owner !== key ||
    screen.primary ||
    screen.builtin ||
    screen.vendor !== 0x4153 ||
    !id(screen.id) ||
    !id(screen.serial) ||
    !uuid.test(screen.uuid)
  )
    return;
  const lease = desktop.virtual.get(screen.id);
  if (
    !lease ||
    lease.owner !== key ||
    lease.id !== screen.id ||
    lease.serial !== screen.serial ||
    lease.uuid !== screen.uuid ||
    !lease.child ||
    lease.child.exitCode !== null ||
    lease.child.signalCode ||
    lease.child.killed ||
    !lease.child.stdin ||
    lease.child.stdin.destroyed ||
    lease.child.stdin.writableEnded
  )
    return;
  const frame = window.bounds;
  const area = screen.bounds;
  if (
    !(
      frame.width > 0 &&
      frame.height > 0 &&
      frame.x >= area.x &&
      frame.y >= area.y &&
      frame.x + frame.width <= area.x + area.width &&
      frame.y + frame.height <= area.y + area.height
    )
  )
    return;
  return {
    pid: window.pid,
    window: window.id,
    display: screen.id,
    serial: screen.serial,
    uuid: screen.uuid
  };
}

export function menuFailure(name, data) {
  if (!menuActions.has(name)) return;
  const codes = [data.reason, data.refusal?.code, data.code];
  const refused = codes.find((code) => preflight.has(code));
  if (refused) return { driver_code: refused, dispatch: 'not_dispatched' };
  const code = codes.find((value) => ambiguous.has(value));
  if (name === 'click' && code) {
    return {
      driver_code: code,
      dispatch: 'dispatched_unverified',
      menu_may_be_open: true,
      reobserve_required: true
    };
  }
}

export async function sendInput(desktop, c, inventory, window, name, args, onPress) {
  const live = desktop.window(c.s, inventory, window.ref);
  const before = () => {
    // Never intercept an Escape explicitly addressed to the target application.
    if (
      args.delivery_mode === 'foreground' &&
      !(name === 'press_key' && /^(esc|escape)$/i.test(args.key))
    )
      c.armInput(live);
    c.guard(live);
    return menuBinding(desktop, c, live, name);
  };
  try {
    return await desktop.platform.cua(c.s.key, name, args, c.signal, before, onPress);
  } catch (error) {
    if (error.extra?.reobserve_required) desktop.invalidate(live.key);
    throw error;
  }
}
