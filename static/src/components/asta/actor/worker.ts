import { createActorRenderer } from './renderer';
import type { ActorReply, ActorRequest } from './protocol';

function prepareRenderer() {
  const renderer = createActorRenderer(new OffscreenCanvas(156, 100));
  const ready = renderer
    .createActor()({
      width: 156,
      height: 100,
      rect: { left: 0, top: 0, width: 156, height: 100 },
      pointer: null,
      appearance: { material: 0, palette: 0, blush: true, seam: true },
      state: 'idle',
      poke: 0,
      portrait: true
    })
    .then((bitmap) => bitmap.close());
  return { renderer, ready };
}

let shared: ReturnType<typeof prepareRenderer> | undefined;
async function acquireRenderer() {
  if (shared?.renderer.isContextLost()) shared = undefined;
  const session = (shared ??= prepareRenderer());
  try {
    await session.ready;
    if (session.renderer.isContextLost()) throw new Error('Asta WebGL context lost during warmup');
    return session.renderer;
  } catch (error) {
    // An older warmup can finish after a replacement context was created.
    if (shared === session) shared = undefined;
    throw error;
  }
}

const worker: EventTarget = self;
worker.addEventListener('connect', async (event) => {
  const [port] = (event as MessageEvent).ports;
  let closed = false;
  function send(reply: ActorReply, transfer: Transferable[] = []) {
    port.postMessage(reply, transfer);
  }
  function close() {
    closed = true;
    port.onmessage = null;
    port.close();
  }
  function fail(stage: string, error: unknown) {
    console.warn(`[Asta] ${stage} failed`, error);
    if (closed) return;
    send({ type: 'unavailable' });
    close();
  }

  port.onmessage = ({ data }: MessageEvent<ActorRequest>) => {
    if (data.type === 'close') close();
  };
  try {
    const renderer = await acquireRenderer();
    if (closed) return;
    const render = renderer.createActor();
    port.onmessage = async ({ data }: MessageEvent<ActorRequest>) => {
      if (data.type === 'close') {
        close();
        return;
      }
      let bitmap: ImageBitmap | undefined;
      try {
        bitmap = await render(data.frame);
        if (closed) {
          bitmap.close();
          return;
        }
        send({ type: 'frame', bitmap }, [bitmap]);
      } catch (error) {
        bitmap?.close();
        if (shared?.renderer === renderer && renderer.isContextLost()) shared = undefined;
        fail('render', error);
      }
    };
    send({ type: 'ready' });
  } catch (error) {
    fail('initialization', error);
  }
});
