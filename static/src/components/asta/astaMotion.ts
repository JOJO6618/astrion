import type { Directive } from 'vue';

export const ASTA_EASE_OUT = 'cubic-bezier(.2, .8, .2, 1)';
const ENTRANCE_WINDOW_MS = 350;

export interface AstaArrival {
  at: number;
  played: Set<string>;
}

export function motionEnabled() {
  return !document.hidden && !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

export function freshArrival(arrival?: AstaArrival) {
  return !!arrival && performance.now() - arrival.at < ENTRANCE_WINDOW_MS && motionEnabled();
}

const pendingEntrances = new WeakMap<HTMLElement, () => void>();

export const vAstaEnter: Directive<HTMLElement, { arrival?: AstaArrival; part: string }> = {
  mounted(element, { value: { arrival, part } }) {
    if (!arrival || !freshArrival(arrival) || arrival.played.has(part)) return;
    const viewport = element.closest('.asta-scroll');
    if (!viewport) return;

    const image = element.querySelector<HTMLImageElement>('.asta-message-image img');
    let waitingForImage = false;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry) return;
        if (image && !image.complete) {
          if (entry.isIntersecting && freshArrival(arrival)) waitingForImage = true;
          return;
        }
        if (
          !entry.isIntersecting ||
          !entry.intersectionRect.width ||
          !entry.intersectionRect.height
        ) {
          if (waitingForImage) stop();
          return;
        }
        stop();
        const animate = waitingForImage ? motionEnabled() : freshArrival(arrival);
        if (!animate || arrival.played.has(part) || (image && !image.naturalWidth)) return;
        arrival.played.add(part);
        element.classList.add('asta-entering');
      },
      { root: viewport }
    );
    const timeout = window.setTimeout(
      () => {
        if (!waitingForImage) stop();
      },
      Math.max(0, ENTRANCE_WINDOW_MS - (performance.now() - arrival.at))
    );
    function recheckImage() {
      // A lazy image can intersect as a zero-height box before its dimensions are known.
      observer.unobserve(element);
      observer.observe(element);
    }
    function stop() {
      observer.disconnect();
      window.clearTimeout(timeout);
      image?.removeEventListener('load', recheckImage);
      image?.removeEventListener('error', stop);
      pendingEntrances.delete(element);
    }
    image?.addEventListener('load', recheckImage, { once: true });
    image?.addEventListener('error', stop, { once: true });
    pendingEntrances.set(element, stop);
    observer.observe(element);
  },
  beforeUnmount(element) {
    pendingEntrances.get(element)?.();
  }
};
