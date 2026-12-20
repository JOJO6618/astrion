// Experimental adapter for the unmodified Windows Cua 0.76.3 stdio runtime.
// The host owns scope, target and cancellation. No PID or delivery value from an error is replayed.
const possible = new Set(['click', 'type_text', 'press_key', 'hotkey', 'scroll', 'drag']);
const refusal = new Set(['background_unavailable', 'background_occluded']);

export function needsForeground(result) {
  const data = result?.structuredContent;
  return !!(result?.isError === true && data?.effect === 'refused' &&
    refusal.has(data.code) && data.escalation?.recommended === 'foreground');
}

export async function deliver(host, operation, params, delivery) {
  if (delivery !== undefined && !['foreground','background'].includes(delivery)) throw Error('invalid_delivery');
  const target = Object.freeze({...params});
  const once = async mode => {
    await host.check(target, mode);
    return host.call(operation, {...target, delivery_mode: mode});
  };
  const first = delivery ?? 'background';
  const result = await once(first);
  if (delivery !== undefined || !possible.has(operation) || !needsForeground(result)) {
    return {result, delivery: first};
  }
  // Only an explicit refusal before dispatch qualifies. A timeout or an
  // unconfirmed effect must go to observation, never to a second click.
  const next = await once('foreground');
  return {result: next, delivery: 'foreground', reason: result.structuredContent.code};
}

export async function observe(host, args, chromium) {
  const {screenshot_format: unused, ...params} = args;
  const read = async query => {
    await host.check(params, 'read');
    const reply = await host.call('get_window_state', query);
    const d = reply.structuredContent;
    if (reply.isError || d?.pid !== params.pid || d?.window_id !== params.window_id) throw Error('invalid_snapshot');
    return reply;
  };
  const first = await read(params);
  const data = first.structuredContent;
  const truncated = data.degraded && !data.elements_complete && data.elements?.length === 0;
  const cold = chromium && !data.elements?.some(e => e.in_web_content === true);
  if (!truncated && !cold) return first;
  if (cold) await host.delay(300);
  return read({...params, timeout_ms: truncated ? 7500 : 2500});
}
