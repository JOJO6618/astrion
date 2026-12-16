// One native microphone for every content view and Quick Chat. Renderer IDs are
// returned only to their sender. Native IDs are never accepted from a renderer.
import { randomUUID } from 'node:crypto';

export function speechPreferences(data = {}) {
  const shortcut = typeof data?.shortcut === 'string' ? data.shortcut : '';
  return {
    enabled: data?.enabled !== false,
    local: data?.local !== false,
    language: typeof data?.language === 'string' && /^[a-zA-Z0-9-]{1,48}$/.test(data.language) ? data.language : '',
    shortcut: /^(?:Fn|(?:Alt|Control|Shift|Meta)(?:Left|Right)|F(?:[1-9]|1[0-9]|20)|(?:Ctrl\+)?(?:Alt\+)?(?:Shift\+)?(?:Meta\+)?(?:Key[A-Z]|Digit\d|Space))$/.test(shortcut) &&
      !/^(?:Key|Digit|Space)/.test(shortcut) ? shortcut : 'Fn'
  };
}

export function createSpeechSession(command, deliver) {
  let active;
  function clear() {
    const current = active;
    active = undefined;
    current?.dispose();
    return current;
  }
  function cancel(sender) {
    if (!active || (sender && active.sender !== sender)) return;
    const previous = clear();
    command({ type: 'cancel', id: previous.id });
    deliver(previous.sender, { type: 'cancelled', id: previous.client });
  }
  function handle(sender, type, client, preferences) {
    if (!/^[\da-f-]{36}$/.test(client)) return 'unavailable';
    if (type === 'start') {
      if (active) return 'busy';
      if (!preferences.enabled) return 'unavailable';
      const id = randomUUID();
      const release = () => cancel(sender);
      const navigate = (_event, _url, inPlace, mainFrame) => { if (mainFrame && !inPlace) release(); };
      sender.once('destroyed', release);
      sender.once('render-process-gone', release);
      sender.on('did-start-navigation', navigate);
      active = { sender, client, id, dispose() {
        sender.off('destroyed', release);
        sender.off('render-process-gone', release);
        sender.off('did-start-navigation', navigate);
      } };
      try {
        const { error } = command({ type, id, language: preferences.language, local: preferences.local });
        if (error) clear();
        return error;
      } catch (error) { clear(); throw error; }
    }
    if (!active || sender !== active.sender || active.client !== client) return 'cancelled';
    if (type === 'cancel') cancel(sender);
    else if (type === 'stop') command({ type, id: active.id });
    else return 'unavailable';
  }
  function receive(packet) {
    if (!active || packet.id !== active.id) return;
    const { sender, client } = active;
    if (['cancelled', 'final', 'error'].includes(packet.type)) clear();
    deliver(sender, { ...packet, id: client });
  }
  return { handle, cancel, receive };
}
