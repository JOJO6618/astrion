import { randomUUID } from 'node:crypto';

// The sheet belongs to macOS. Do not ask again or start dictation while it is up.
export function createSpeechPermissions(command) {
  let pending;
  function complete(id, result = {}) {
    if (!pending || pending.id !== id) return;
    const { resolve } = pending;
    pending = undefined;
    resolve(result);
  }
  return {
    get busy() { return !!pending; },
    complete,
    async request(service) {
      if (service !== 'microphone' && service !== 'speech') throw new Error('Invalid speech permission');
      if (pending) return { error: 'busy' };
      const id = randomUUID();
      const result = new Promise(resolve => { pending = { id, resolve }; });
      try {
        const response = command({ type: 'authorize', service, id });
        if (response.error) complete(id, response);
      } catch (error) {
        complete(id);
        throw error;
      }
      return result;
    }
  };
}
