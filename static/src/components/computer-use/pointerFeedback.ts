import type { EventPacket } from '@/stores/computerUse';

const leftAngles = [-189, -142, -94, -47];
const rightAngles = [-120, -74, -27, 13];
const ringDuration = 280;
const rayDuration = 232;
const rayStagger = 3;

function part(layer: HTMLElement, name: string) {
  const el = document.createElement('span');
  el.className = name;
  layer.append(el);
  return el;
}

function ring(layer: HTMLElement, age: number) {
  return part(layer, 'cu-click-ring').animate(
    [
      { transform: 'scale(.12)', opacity: 0 },
      { transform: 'scale(.33)', opacity: 0.96, offset: 0.22 },
      { transform: 'scale(.7)', opacity: 0.62, offset: 0.66 },
      { transform: 'scale(1)', opacity: 0 }
    ],
    { duration: ringDuration, delay: -age, easing: 'cubic-bezier(.22,.5,.3,1)' }
  );
}

function rays(layer: HTMLElement, age: number, right: boolean) {
  return (right ? rightAngles : leftAngles).map((angle, i) => {
    const frame = (radius: number, length: number) =>
      `rotate(${angle}deg) translateX(${radius}em) scaleX(${length})`;
    return part(layer, 'cu-click-ray').animate(
      [
        { transform: frame(0.095, 0.15), opacity: 0 },
        { transform: frame(0.25, i % 2 ? 1.08 : 0.79), opacity: 1, offset: 0.26 },
        { transform: frame(0.53, 0.68), opacity: 0.93, offset: 0.56 },
        { transform: frame(0.9, 0.1), opacity: 0 }
      ],
      { duration: rayDuration, delay: i * rayStagger - age, easing: 'cubic-bezier(.21,.45,.35,1)' }
    );
  });
}

// The pointer can travel on while earlier bursts finish at their own tips.
export class PointerFeedback {
  private press?: Animation;
  private bursts = new Map<HTMLElement, Animation[]>();

  releasePointer() {
    this.press?.cancel();
    this.press = undefined;
  }

  clear() {
    this.releasePointer();
    for (const [layer, parts] of this.bursts) {
      for (const motion of parts) motion.cancel();
      layer.remove();
    }
    this.bursts.clear();
  }

  // One native down edge per call. The requested count only changes recoil,
  // never the number or timing of visible presses.
  play(node: HTMLElement, packet: EventPacket) {
    const shape = node.querySelector('svg');
    if (!shape || !packet.startedAt || matchMedia('(prefers-reduced-motion: reduce)').matches)
      return;
    const age = Math.max(0, Date.now() - packet.startedAt);
    const useRing = packet.clickEffect === 'ring';
    const lifetime = useRing ? ringDuration : rayDuration + rayStagger * (leftAngles.length - 1);
    if (age >= lifetime) return;
    const right = packet.button === 'right';
    const duration = (packet.count ?? 1) > 1 ? 155 : 230;
    this.releasePointer();
    if (age < duration) {
      const strength = packet.tap === 1 ? 1 : 0.78;
      const angle = (packet.button === 'middle' ? 0 : right ? -11 : 11) * strength;
      const press = shape.animate(
        [
          { transform: 'rotate(0) scale(1)', easing: 'ease-out' },
          {
            transform: `rotate(${angle}deg) scale(${1 - 0.14 * strength})`,
            offset: 0.25,
            easing: 'cubic-bezier(.18,.8,.38,1)'
          },
          {
            transform: `rotate(${-angle * 0.28}deg) scale(1.055)`,
            offset: 0.64,
            easing: 'ease-in-out'
          },
          { transform: 'rotate(0) scale(1)' }
        ],
        { duration, delay: -age }
      );
      this.press = press;
      const done = () => {
        if (this.press === press) this.press = undefined;
      };
      void press.finished.then(done, done);
    }
    const layer = document.createElement('span');
    layer.className = 'cu-click';
    layer.setAttribute('aria-hidden', 'true');
    layer.style.left = node.style.left;
    layer.style.top = node.style.top;
    node.before(layer);
    const parts = useRing ? [ring(layer, age)] : rays(layer, age, right);
    this.bursts.set(layer, parts);
    void Promise.allSettled(parts.map((motion) => motion.finished)).then(() => {
      this.bursts.delete(layer);
      layer.remove();
    });
  }
}
