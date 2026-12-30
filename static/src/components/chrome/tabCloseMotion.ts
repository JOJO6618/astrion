import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';

const CLOSE_IDLE_MS = 850;
const CLOSE_MOTION = { duration: 150, easing: 'cubic-bezier(.2,.8,.2,1)' };

function reduceMotion() {
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

// Only the contents slide. The next tab and its close button are clickable at their
// final coordinates as soon as Vue removes the previous tab, even mid-animation.
function animateClose(strip: HTMLElement, target: HTMLElement) {
  const faces = Array.from(strip.querySelectorAll<HTMLElement>('.tab:not(.closing) > .tab-face'));
  const positions = faces.map((face) => face.getBoundingClientRect().left);
  const rect = target.getBoundingClientRect();
  // A second click can arrive while the title is still sliding into its hit area.
  const offset =
    (target.querySelector('.tab-face') ?? target).getBoundingClientRect().left - rect.left;
  const ghost = target.cloneNode(true) as HTMLElement;
  ghost.inert = true;
  ghost.setAttribute('aria-hidden', 'true');
  ghost.classList.add('closing');
  ghost.removeAttribute('data-key');
  ghost.style.left = `${rect.left - strip.getBoundingClientRect().left + strip.scrollLeft}px`;
  ghost.style.width = `${rect.width}px`;
  ghost.classList.toggle('closing-hover', target.matches(':hover'));
  strip.append(ghost);

  return () => {
    for (const face of faces) face.getAnimations().forEach((animation) => animation.cancel());
    const shifts = faces.map((face, index) => positions[index] - face.getBoundingClientRect().left);

    // Start the crop and slides in the same frame, without scaling the text or icons.
    const exit = ghost.animate(
      [
        { clipPath: 'inset(0 0% 0 0)', transform: `translateX(${offset}px)` },
        { clipPath: 'inset(0 100% 0 0)', transform: 'none' }
      ],
      { ...CLOSE_MOTION, fill: 'forwards' }
    );
    // A throttled chrome view may stop producing animation frames before finish.
    const cleanup = window.setTimeout(() => ghost.remove(), CLOSE_MOTION.duration + 40);
    exit.onfinish = exit.oncancel = () => {
      window.clearTimeout(cleanup);
      ghost.remove();
    };

    faces.forEach((face, index) => {
      if (!face.isConnected) return;
      const icon = face.parentElement?.querySelector('.tab-close svg');
      icon?.getAnimations().forEach((animation) => animation.cancel());
      const dx = shifts[index];
      if (!dx) return;
      const frames = [{ transform: `translateX(${dx}px)` }, { transform: 'none' }];
      face.animate(frames, CLOSE_MOTION);
      icon?.animate(frames, CLOSE_MOTION);
    });
  };
}

export function useTabCloseMotion(revealActive: () => void) {
  const tabsEl = ref<HTMLElement | null>(null);
  const spacer = ref<HTMLElement | null>(null);
  let timer: number | undefined;
  let deferredReveal = false;

  function release() {
    if (timer === undefined) return;
    window.clearTimeout(timer);
    timer = undefined;
    tabsEl.value?.classList.remove('holding-space');
    if (spacer.value) spacer.value.style.width = '0px';
    if (deferredReveal) revealActive();
    deferredReveal = false;
  }

  function activeChanged() {
    if (timer !== undefined) deferredReveal = true;
    else revealActive();
  }

  function close(key: string, hold: boolean, remove: () => void) {
    const strip = tabsEl.value;
    const space = spacer.value;
    const target = Array.from(strip?.querySelectorAll<HTMLElement>('.tab[data-key]') ?? []).find(
      (tab) => tab.dataset.key === key
    );
    if (!strip || !space || !target) return remove();
    const slide = reduceMotion() ? null : animateClose(strip, target);
    if (hold) {
      // Transfer the exact flex slot to the trailing spacer. This also preserves
      // scrollWidth at the right edge, including when interrupting a resize.
      const width = space.getBoundingClientRect().width + target.getBoundingClientRect().width;
      strip.classList.add('holding-space');
      space.style.width = `${width}px`;
      window.clearTimeout(timer);
      timer = window.setTimeout(release, CLOSE_IDLE_MS);
    } else release();
    remove();
    if (slide) void nextTick(slide);
  }

  onMounted(() => window.addEventListener('resize', release));
  onBeforeUnmount(() => {
    window.clearTimeout(timer);
    window.removeEventListener('resize', release);
  });
  return { tabsEl, spacer, close, release, activeChanged };
}
