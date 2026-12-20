import { fail } from './platform.js';
import { driverTarget } from './windows.js';
import { observeWindows } from './windows-delivery.js';

// Selectors are mutually exclusive. All offsets count UTF-16 code units.
export function selectionRequest(a) {
  // Only an omitted control permits auto-selection. A null reference is stale.
  for (const key of ['element_ref', 'target']) {
    if (Object.hasOwn(a, key) && (typeof a[key] !== 'string' || !a[key])) fail('stale_element');
  }
  if (
    (a.element_ref !== undefined && a.target !== undefined) ||
    ['x', 'y', 'capture_ref', 'display_ref'].some((key) => Object.hasOwn(a, key))
  )
    fail('ambiguous_target');
  const modes = [
    a.all === true,
    a.text !== undefined,
    a.location !== undefined || a.length !== undefined
  ];
  if (modes.filter(Boolean).length !== 1 || (a.all !== undefined && typeof a.all !== 'boolean'))
    fail('invalid_text_range');
  if (a.text !== undefined) {
    const occurrence = a.occurrence === undefined ? 1 : a.occurrence;
    if (
      typeof a.text !== 'string' ||
      !a.text.length ||
      a.text.length > 65536 ||
      !Number.isInteger(occurrence) ||
      occurrence < 1 ||
      occurrence > 10000
    )
      fail('invalid_text_range');
    return { text: a.text, occurrence };
  }
  if (a.occurrence !== undefined) fail('invalid_text_range');
  if (a.all) return { all: true };
  if (
    ![a.location, a.length].every((n) => Number.isSafeInteger(n) && n >= 0) ||
    !Number.isSafeInteger(a.location + a.length)
  )
    fail('invalid_text_range');
  return { location: a.location, length: a.length };
}

export async function selectionArgs(d, c, w, a, el) {
  const request = selectionRequest(a);
  const isTextField = (e) => e.role === 'Edit' || e.role === 'Document';
  if (!el) {
    // Never guess among multiple controls, including password fields. Cua then
    // requires an actual focused text control belonging to this exact window.
    const { data } = await observeWindows(d, c, w, {
      ...driverTarget(w),
      include_accessibility_tree: true,
      include_screenshot: false,
      tree_format: 'elements',
      max_elements: 1200
    });
    const candidates = (data.elements ?? []).filter(isTextField);
    if (
      candidates.length === 1 &&
      !data.truncated &&
      !data.degraded &&
      data.elements_complete !== false
    )
      el = candidates[0];
  }
  if (el?.is_password) fail('protected_text_field');
  if (el && (!isTextField(el) || el.enabled === false)) fail('unsupported_text_field');
  const token = el?.token ?? el?.element_token;
  if (el && !token) fail('stale_element');
  return {
    ...driverTarget(w),
    ...request,
    ...(token && { element_token: token }),
    astrion_guard: { root: w.id, pid: w.pid, ticks: w.app.instance.split(':')[1] }
  };
}
