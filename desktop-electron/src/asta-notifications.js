// The main process consumes Asta's durable outbox even with no content view open.
import { app, Notification, session } from 'electron';

export function startAstaNotifications(port, { openMain, focusedWindow }) {
  const origin = `http://127.0.0.1:${port}`;
  let stopped = false, timer;
  const live = new Map();
  async function post(route, body = {}) {
    const csrf = await session.defaultSession.fetch(`${origin}/api/csrf-token`, { signal: AbortSignal.timeout(10000) });
    const { token } = await csrf.json();
    const response = await session.defaultSession.fetch(`${origin}/api/asta${route}`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': token }, body: JSON.stringify(body), signal: AbortSignal.timeout(10000) });
    const result = await response.json();
    if (!response.ok || !result.success) throw new Error(result.error || `HTTP ${response.status}`);
    return result;
  }
  async function deliver(row) {
    const ack = error => post(`/notifications/${encodeURIComponent(row.id)}/ack`, { token: row.token, ...(error ? { error } : {}) }).catch(error => console.warn('[astrion-asta] notification acknowledgment:', error.message));
    // The application already presents the real message while it is foreground.
    if (focusedWindow()?.kind !== 'external') { await ack(); return; }
    if (!Notification.isSupported()) { await ack('Native notifications unavailable'); return; }
    const notice = new Notification({ title: row.title, body: row.body, silent: false });
    live.set(row.id, notice);
    notice.once('show', () => { void ack(); });
    notice.once('failed', (_event, error) => { live.delete(row.id); void ack(String(error || 'Native notification failed')); });
    notice.once('close', () => live.delete(row.id));
    notice.once('click', () => { live.delete(row.id); openMain('/asta'); });
    try { notice.show(); } catch (error) { live.delete(row.id); await ack(error.message); }
  }
  async function poll() {
    try {
      const result = await post('/notifications/claim');
      if (result.enabled === false) { for (const notice of live.values()) notice.close(); live.clear(); }
      if (!stopped) for (const row of result.data) await deliver(row);
    } catch (error) { if (!stopped) console.warn('[astrion-asta] notification poll:', error.message); }
    if (!stopped) timer = setTimeout(poll, 5000);
  }
  const stop = () => { stopped = true; clearTimeout(timer); for (const notice of live.values()) notice.close(); live.clear(); };
  app.once('before-quit', stop);
  void poll();
  return stop;
}
