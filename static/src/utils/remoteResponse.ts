const manifestType = 'application/vnd.astrion.parts+json';
const limit = 256 * 1024 * 1024;

export async function responseJson(response: Response) {
  try {
    return await response.json();
  } catch (error) {
    if ((error as Error)?.name === 'AbortError') throw error;
    const { t } = await import('@/locales');
    throw new Error(t('appMessages.invalidResponse', { status: response.status }));
  }
}

// Relay transparently forwards the request marker and the response content type.
// Continuations read the original snapshot, never re-run an application request.
export function remoteFetch(fetcher: typeof fetch, origin: string): typeof fetch {
  return async (input, init) => {
    const request = input instanceof Request ? input : undefined;
    const url = new URL(request?.url ?? String(input), origin);
    const method = (init?.method ?? request?.method ?? 'GET').toUpperCase();
    if (method !== 'GET' || url.origin !== origin || !url.pathname.startsWith('/api/')) {
      return fetcher(input, init);
    }
    const headers = new Headers(init?.headers ?? request?.headers);
    if (headers.has('X-Requested-With')) return fetcher(input, init);
    headers.set('X-Requested-With', 'Astrion-Parts-1');
    const response = await fetcher(input, { ...init, headers });
    if (!response.ok || response.headers.get('content-type') !== manifestType) return response;

    const manifest = await responseJson(response);
    const { key, size, part, mime } = manifest ?? {};
    const { t } = await import('@/locales');
    const invalid = () => new Error(t('appMessages.invalidRemotePart'));
    if (
      typeof key !== 'string' ||
      !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(key) ||
      !Number.isSafeInteger(size) ||
      size <= 0 ||
      size > limit ||
      part !== 4 * 1024 * 1024 ||
      mime !== 'application/json'
    )
      throw invalid();
    const path = `/api/remote-response/${key}/`;
    const signal = init?.signal ?? request?.signal;
    try {
      const buffer = new Uint8Array(size);
      for (let offset = 0; offset < size; offset += part) {
        signal?.throwIfAborted();
        const next = await fetcher(path + offset, { signal, cache: 'no-store' });
        if (!next.ok) {
          const failure = await responseJson(next);
          throw new Error(failure?.error || t('appMessages.invalidRemotePart'));
        }
        if (next.headers.get('content-type') !== 'application/octet-stream') throw invalid();
        const bytes = new Uint8Array(await next.arrayBuffer());
        if (bytes.length !== Math.min(size - offset, part)) throw invalid();
        buffer.set(bytes, offset);
      }
      signal?.throwIfAborted();
      const combined = new Response(buffer, { headers: { 'Content-Type': mime } });
      Object.defineProperty(combined, 'url', { value: response.url });
      return combined;
    } catch (error) {
      void fetcher(path + 'cancel', { cache: 'no-store' }).catch(() => {});
      throw error;
    }
  };
}
