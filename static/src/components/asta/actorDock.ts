// Where Asta stands on its page. With room, the actor sits 50% larger above the right end
// of the composer. A narrow or short page, or an open browser panel, returns it to the
// top. Leave thresholds sit below enter thresholds so dragging a window edge near the
// limit does not flip it back and forth.
export const ACTOR_DOCK_ENTER = { width: 720, height: 640 };
export const ACTOR_DOCK_LEAVE = { width: 690, height: 610 };

export type ActorPlace = 'top' | 'dock';

export function chooseActorPlace(
  current: ActorPlace | null,
  size: { width: number; height: number },
  browserOpen: boolean
): ActorPlace {
  if (browserOpen) return 'top';
  const limit = current === 'dock' ? ACTOR_DOCK_LEAVE : ACTOR_DOCK_ENTER;
  return size.width >= limit.width && size.height >= limit.height ? 'dock' : 'top';
}

type ActorDockOptions = {
  shell: HTMLElement;
  person: HTMLElement;
  browserOpen: () => boolean;
};

/**
 * Writes `data-actor-place` on the shell. CSS owns both placements; this only decides
 * and animates the move (FLIP: jump to the destination, draw the actor back at its start
 * with a transform, then let the CSS transition slide it home).
 */
export function createActorDock({ shell, person, browserOpen }: ActorDockOptions) {
  let place: ActorPlace | null = null;
  let held: DOMRect | null = null;
  const still = window.matchMedia('(prefers-reduced-motion: reduce)');

  function update() {
    const from = held;
    held = null;
    const width = shell.clientWidth;
    if (!width) return; // Detached or hidden. Decide again when it is laid out.
    // The top activity line is centered on the page, wider than the actor itself.
    shell.style.setProperty('--asta-shell-width', `${width}px`);
    const next = chooseActorPlace(place, { width, height: shell.clientHeight }, browserOpen());
    if (next === place) return;
    if (place === null || still.matches) {
      // First placement on mount: no slide, header fold or spacer growth.
      place = next;
      shell.classList.add('asta-place-instant');
      shell.dataset.actorPlace = next;
      void shell.offsetWidth;
      shell.classList.remove('asta-place-instant');
      return;
    }
    // A slide still running reports its current on-screen place here.
    const start = from ?? person.getBoundingClientRect();
    place = next;
    person.style.transition = 'none';
    person.style.transform = '';
    shell.dataset.actorPlace = next;
    const end = person.getBoundingClientRect();
    if (!end.width || !end.height) {
      person.style.transition = '';
      return;
    }
    person.style.transform =
      `translate(${start.left - end.left}px, ${start.top - end.top}px) ` +
      `scale(${start.width / end.width}, ${start.height / end.height})`;
    void person.offsetWidth;
    person.style.transition = '';
    person.style.transform = '';
  }

  const observer = new ResizeObserver(() => update());
  observer.observe(shell);
  update();
  return {
    update,
    /** Call before the layout moves under the actor (opening the browser panel), so the
     *  slide starts where the user last saw it. */
    hold() {
      if (place !== null && shell.clientWidth) held ??= person.getBoundingClientRect();
    },
    dispose() {
      observer.disconnect();
    }
  };
}
