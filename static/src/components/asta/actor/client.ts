import type { ActorFrame, ActorReply, ActorRequest } from './protocol';

function connect() {
  if (typeof SharedWorker !== 'function' || typeof OffscreenCanvas !== 'function') return null;
  try {
    return new SharedWorker(new URL('./worker.ts', import.meta.url), {
      name: 'asta-actor',
      type: 'module'
    });
  } catch {
    return null;
  }
}

function close(worker: SharedWorker) {
  worker.port.postMessage({ type: 'close' } satisfies ActorRequest);
  worker.port.close();
}

/** The desktop chrome keeps the compiled program available across Asta tabs. */
export function prewarmAstaActor() {
  const worker = connect();
  if (!worker) return;
  worker.port.start();
  return () => close(worker);
}

export function connectAstaActor(
  canvas: HTMLCanvasElement,
  readFrame: () => ActorFrame,
  onFrame: () => void,
  onUnavailable: () => void,
  portrait: boolean
) {
  const context = canvas.getContext('bitmaprenderer');
  if (!context) return;
  const connection = connect();
  if (!connection) return;
  const worker = connection;
  let ready = false;
  let visible = false;
  let pending = false;
  let disposed = false;
  let scheduled = 0;
  let lastTick = -1;
  // Both warmup and the first frame of a new prop can include a 20s shader link.
  const responseTimeoutMs = 25_000;
  let timeout = window.setTimeout(unavailable, responseTimeoutMs);

  const observer = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    schedule();
  });

  function dispose() {
    if (disposed) return;
    disposed = true;
    clearTimeout(timeout);
    cancelAnimationFrame(scheduled);
    observer.disconnect();
    document.removeEventListener('visibilitychange', schedule);
    worker.removeEventListener('error', unavailable);
    close(worker);
  }

  function unavailable() {
    if (disposed) return;
    dispose();
    onUnavailable();
  }

  function schedule() {
    if (!disposed && ready && visible && !document.hidden && !pending && !scheduled) {
      scheduled = requestAnimationFrame(render);
    }
  }

  function render(now: number) {
    scheduled = 0;
    if (!visible || document.hidden || disposed) return;
    const tick = Math.floor(((now + 0.5) * 60) / 1000);
    if (tick === lastTick) {
      schedule();
      return;
    }
    lastTick = tick;
    const frame = readFrame();
    pending = true;
    timeout = window.setTimeout(unavailable, responseTimeoutMs);
    worker.port.postMessage({ type: 'render', frame } satisfies ActorRequest);
  }

  worker.addEventListener('error', unavailable);
  worker.port.onmessageerror = unavailable;
  worker.port.onmessage = ({ data }: MessageEvent<ActorReply>) => {
    clearTimeout(timeout);
    if (data.type === 'unavailable') {
      unavailable();
      return;
    }
    if (data.type === 'ready') {
      ready = true;
      schedule();
      return;
    }
    if (data.type !== 'frame') return;
    const { bitmap } = data;
    if (disposed) {
      bitmap.close();
      return;
    }
    if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
    }
    try {
      context.transferFromImageBitmap(bitmap);
    } catch {
      bitmap.close();
      unavailable();
      return;
    }
    pending = false;
    onFrame();
    if (portrait) dispose();
    else schedule();
  };
  document.addEventListener('visibilitychange', schedule);
  observer.observe(canvas);
  return dispose;
}
