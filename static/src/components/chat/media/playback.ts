let active: HTMLMediaElement | undefined;
export function activate(player: HTMLMediaElement) {
  if (active !== player) active?.pause();
  active = player;
}
export function release(player: HTMLMediaElement) {
  if (active === player) active = undefined;
  player.pause();
  player.removeAttribute('src');
  player.load();
}

// Decode short, bounded previews only. Streaming or opaque sources keep a plain seek bar.
export async function envelope(url: string, signal: AbortSignal) {
  const response = await fetch(url, { signal, referrerPolicy: 'no-referrer' });
  const length = Number(response.headers.get('content-length'));
  if (!response.ok || !length || length > 8 * 1024 * 1024) {
    await response.body?.cancel();
    return [];
  }
  const context = new OfflineAudioContext(1, 1, 8000);
  const buffer = await context.decodeAudioData(await response.arrayBuffer());
  if (signal.aborted) return [];
  const samples = buffer.getChannelData(0);
  const width = samples.length / 80;
  return Array.from({ length: 80 }, (_, i) => {
    let peak = 0;
    for (let n = Math.floor(i * width); n < (i + 1) * width; n++)
      peak = Math.max(peak, Math.abs(samples[n]));
    return Math.max(4, Math.sqrt(peak) * 100);
  });
}
