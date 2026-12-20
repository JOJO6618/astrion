import { nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';
import { isViewVisible, onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { computerRequest, useComputerStore, type EventPacket } from '@/stores/computerUse';
import { PointerFeedback } from './pointerFeedback';

const visible = () => isViewVisible() && !document.hidden;
const acknowledge = (id?: string) => {
  if (id) void computerRequest('ack', { id }).catch(() => undefined);
};

// Frames and pointer motion use separate acknowledgements. A slow image
// decode must not queue animations or authorize a pending pointer action.
export function usePreview(pointer: Ref<HTMLElement | undefined>) {
  const store = useComputerStore();
  const frame = ref('');
  const source = ref('');
  const stopped = ref(false);
  let imageGeneration = 0;
  let last: EventPacket | undefined;
  const pendingClicks: EventPacket[] = [];
  let lastTap = 0;
  let feedback: PointerFeedback | undefined;
  let animation: Animation | undefined;
  let timer: number | undefined;
  let unlisten: (() => void) | undefined;
  let unwatchVisibility: (() => void) | undefined;

  function clear() {
    imageGeneration++;
    frame.value = '';
    source.value = '';
    stopped.value = false;
    animation?.cancel();
    animation = undefined;
    last = undefined;
    pendingClicks.length = 0;
    feedback?.clear();
    if (pointer.value) pointer.value.style.visibility = 'hidden';
  }

  async function receiveFrame(packet: EventPacket) {
    if (packet.retrying) return;
    const generation = ++imageGeneration;
    if (!packet.frame) {
      clear();
      source.value = packet.ref || '';
      stopped.value = !!packet.error;
      return;
    }
    try {
      const image = new Image();
      image.src = 'data:image/png;base64,' + packet.frame;
      await image.decode();
      if (generation !== imageGeneration || packet.key !== store.key) return;
      frame.value = image.src;
      source.value = packet.ref || '';
      stopped.value = false;
      if (pendingClicks.length) void nextTick(playClicks);
    } catch {
      if (generation === imageGeneration && (!frame.value || source.value !== packet.ref)) {
        clear();
        source.value = packet.ref || '';
        stopped.value = true;
      }
    } finally {
      acknowledge(packet.id);
    }
  }

  function draw() {
    const packet = last;
    const node = pointer.value;
    if (
      !packet ||
      !node ||
      !visible() ||
      packet.key !== store.key ||
      packet.ref !== store.info.current
    )
      return;
    animation?.cancel();
    animation = undefined;
    const to = { left: `${(packet.x ?? 0) * 100}%`, top: `${(packet.y ?? 0) * 100}%` };
    Object.assign(node.style, to, { visibility: 'visible' });
    const duration = packet.ms ?? 0;
    const age = Math.max(0, Date.now() - (packet.startedAt ?? 0));
    if (!duration || age >= duration || matchMedia('(prefers-reduced-motion: reduce)').matches) {
      if (duration) acknowledge(packet.id);
      return;
    }
    const from = {
      left: `${(packet.fromX ?? 0.5) * 100}%`,
      top: `${(packet.fromY ?? 0.5) * 100}%`
    };
    const current = node.animate([from, to], { duration, easing: 'ease-in-out' });
    current.currentTime = age;
    animation = current;
    void current.finished.then(
      () => {
        if (animation !== current || packet !== last) return;
        animation = undefined;
        acknowledge(packet.id);
      },
      () => undefined
    );
  }

  // A cold preview may still be mounting or decoding its first frame. Only
  // the current position can consume a click, never the arrival ACK path.
  function playClicks() {
    const packet = pendingClicks[0];
    const node = pointer.value;
    if (
      !packet ||
      !node ||
      !visible() ||
      !frame.value ||
      packet.key !== store.key ||
      packet.ref !== store.info.current ||
      packet.ref !== source.value ||
      packet.seq !== last?.seq
    )
      return;
    feedback ??= new PointerFeedback();
    for (const press of pendingClicks.splice(0)) feedback.play(node, press);
  }

  function receive(packet: EventPacket) {
    if (packet.key !== store.key || !store.available) return;
    if (packet.type === 'change') return void store.refresh();
    if (packet.type === 'frame') return void receiveFrame(packet);
    if (packet.type === 'click') {
      if (
        !packet.seq ||
        packet.seq !== last?.seq ||
        packet.ref !== last.ref ||
        !packet.tap ||
        packet.tap <= lastTap ||
        packet.tap > (packet.count ?? 1)
      )
        return;
      lastTap = packet.tap;
      if (!visible() || stopped.value) return;
      pendingClicks.push(packet);
      playClicks();
      return;
    }
    if (packet.type !== 'motion' || !packet.seq || (last?.seq ?? 0) >= packet.seq) return;
    lastTap = 0;
    pendingClicks.length = 0;
    feedback?.releasePointer();
    last = packet;
    if (packet.ref !== store.info.current) void store.refresh();
    draw();
  }

  function visibility() {
    if (!store.available || !store.conversation) return;
    const active = visible();
    if (!active) {
      pendingClicks.length = 0;
      feedback?.clear();
      animation?.cancel();
    } else draw();
    const epoch = store.epoch;
    void computerRequest('watch', { ...store.args(), visible: active })
      .then(() => {
        if (active && epoch === store.epoch) void store.refresh();
      })
      .catch(() => undefined);
  }

  watch(() => store.epoch, clear, { flush: 'sync' });
  watch(pointer, () => {
    feedback?.clear();
    void nextTick(() => {
      draw();
      playClicks();
    });
  });
  onMounted(() => {
    if (!window.astrionComputer) return;
    unlisten = window.astrionComputer.listen(receive);
    unwatchVisibility = onViewVisibilityChange(visibility);
    document.addEventListener('visibilitychange', visibility);
    window.addEventListener('focus', draw);
    timer = window.setInterval(() => {
      if (visible() && store.showPanel) void store.refresh();
    }, 2200);
  });
  onBeforeUnmount(() => {
    clear();
    unlisten?.();
    unwatchVisibility?.();
    clearInterval(timer);
    document.removeEventListener('visibilitychange', visibility);
    window.removeEventListener('focus', draw);
  });
  return { frame, source, stopped };
}
