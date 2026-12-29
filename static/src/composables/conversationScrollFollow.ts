import { nextTick } from 'vue';

// ChatArea's scroll policy. Both conversation surfaces use these same decisions.
export const RELOCK_BOTTOM_THRESHOLD_PX = 100;
export const ESCAPE_LEAVE_BOTTOM_PX = 8;
export const RELOCK_ANIMATION_MS = 200;
// Asta receives whole bubbles/cards instead of a growing stream. A reader who was
// this close to the bottom before content grew is treated as following again.
export const ARRIVAL_STICK_PX = 80;
// Only treat the stick as intentional once the user's own scrolling has settled.
const ARRIVAL_STICK_QUIET_MS = 600;
// Large arrival jumps slide instead of snapping; late growth (image/card details)
// inside this window still slides, afterwards follow writes stay instant.
const ARRIVAL_ANIMATION_MS = 240;
const ARRIVAL_SMOOTH_WINDOW_MS = 400;
const ARRIVAL_SMOOTH_MIN_PX = 120;

// Same switches as ChatArea's scroll trace: window.__SCROLL_BOUNCE_TRACE__ = true
// or localStorage.scrollBounceTrace = '1'.
function traceEnabled() {
  try {
    const explicit = (window as any).__SCROLL_BOUNCE_TRACE__;
    if (explicit === true || explicit === '1') return true;
    if (explicit === false || explicit === '0') return false;
    const flag = window.localStorage?.getItem('scrollBounceTrace');
    return flag === '1' || flag === 'true';
  } catch {
    return false;
  }
}

type ScrollSample = {
  trusted: boolean;
  delta: number;
  heightDelta: number;
  clientHeightDelta: number;
  spacerHeightDelta: number;
  remain: number;
  now: number;
  lastProgrammaticHintTs: number;
  lastUserScrollInputTs: number;
};

export function decideConversationScroll(sample: ScrollSample) {
  const closeToProgrammaticHint = sample.now - sample.lastProgrammaticHintTs <= 140;
  const userScrollEvidence =
    sample.trusted &&
    sample.delta !== 0 &&
    sample.heightDelta === 0 &&
    sample.clientHeightDelta === 0 &&
    sample.spacerHeightDelta === 0 &&
    !closeToProgrammaticHint;
  return {
    closeToProgrammaticHint,
    userScrollEvidence,
    escape: sample.delta < -2 && sample.remain > ESCAPE_LEAVE_BOTTOM_PX && userScrollEvidence,
    relock:
      !closeToProgrammaticHint &&
      sample.delta > 0 &&
      sample.remain <= RELOCK_BOTTOM_THRESHOLD_PX &&
      (userScrollEvidence || sample.now - sample.lastUserScrollInputTs <= 600)
  };
}

export function conversationFollowTarget(element: HTMLElement) {
  const target = Math.max(0, element.scrollHeight - element.clientHeight);
  return target - element.scrollTop > 1 ? target : null;
}

export function conversationRelockTop(start: number, target: number, progress: number) {
  return progress >= 1 ? target : start + (target - start) * (1 - Math.pow(1 - progress, 3));
}

type ConversationFollowOptions = {
  content: HTMLElement;
  isLocked: () => boolean;
  setLocked: (locked: boolean) => void;
  isCurrent: () => boolean;
  spacerHeight: () => number;
};

/** ChatArea's user-input gates, layout exclusions, one-way writes and relock tween. */
export function createConversationScrollFollow(
  element: HTMLElement,
  options: ConversationFollowOptions
) {
  let disposed = false;
  let queued = false;
  let animation: number | null = null;
  let lastUserScrollInputTs = 0;
  let lastProgrammaticHintTs = 0;
  let lastTop = element.scrollTop;
  let lastHeight = element.scrollHeight;
  let lastClientHeight = element.clientHeight;
  let lastSpacerHeight = options.spacerHeight();
  let touchStartY = 0;
  let touchEscapeFired = false;
  // Distance from the bottom at the last scroll position the user actually saw.
  // Bottom growth fires no scroll event, so this keeps the pre-growth distance.
  let settledRemain = 0;
  let smoothUntil = 0;
  const trace = (event: string, data: Record<string, unknown> = {}) => {
    if (!traceEnabled()) return;
    console.warn('[ASTA_SCROLL_TRACE]', event, {
      ...data,
      locked: options.isLocked(),
      top: Math.round(element.scrollTop),
      height: element.scrollHeight,
      client: element.clientHeight,
      remain: Math.round(element.scrollHeight - element.scrollTop - element.clientHeight)
    });
  };
  const current = () => !disposed && element.isConnected && options.isCurrent();
  const markProgrammatic = () => {
    lastProgrammaticHintTs = Date.now();
  };
  const snapshot = () => {
    lastTop = element.scrollTop;
    lastHeight = element.scrollHeight;
    lastClientHeight = element.clientHeight;
    lastSpacerHeight = options.spacerHeight();
    settledRemain = Math.max(0, lastHeight - lastTop - lastClientHeight);
  };
  snapshot();
  const cancelAnimation = () => {
    if (animation !== null) cancelAnimationFrame(animation);
    animation = null;
  };
  function escape(reason = 'external') {
    if (options.isLocked()) trace('escape', { reason });
    options.setLocked(false);
    cancelAnimation();
  }
  /** Tween to the live bottom; each frame re-reads the target, so growth during the slide is absorbed. */
  function slideToBottom(duration: number) {
    cancelAnimation();
    const start = element.scrollTop;
    const started = performance.now();
    const tick = () => {
      animation = null;
      if (!current() || !options.isLocked()) return;
      const progress = Math.min(1, (performance.now() - started) / duration);
      const top = conversationRelockTop(
        start,
        element.scrollHeight - element.clientHeight,
        progress
      );
      markProgrammatic();
      if (top > element.scrollTop) element.scrollTop = top;
      if (progress < 1) animation = requestAnimationFrame(tick);
    };
    animation = requestAnimationFrame(tick);
  }
  /** Content grew while the reader sat at (or within a few px of) the bottom: follow again. */
  function stickIfNearBottom(remain: number, source: string) {
    if (options.isLocked() || !current() || animation !== null) return;
    if (remain > ARRIVAL_STICK_PX || Date.now() - lastUserScrollInputTs <= ARRIVAL_STICK_QUIET_MS)
      return;
    options.setLocked(true);
    trace('stick', { source, settledRemain: Math.round(remain) });
  }
  function requestFollow() {
    if (!current() || !options.isLocked() || queued || animation !== null) return;
    queued = true;
    // Exit the whole ResizeObserver batch, then let virtua commit its layout.
    queueMicrotask(() => {
      void nextTick(() => {
        queued = false;
        if (!current() || !options.isLocked() || animation !== null) return;
        const target = conversationFollowTarget(element);
        if (target === null) return;
        if (Date.now() <= smoothUntil && target - element.scrollTop > ARRIVAL_SMOOTH_MIN_PX) {
          trace('follow:slide', { distance: Math.round(target - element.scrollTop) });
          slideToBottom(ARRIVAL_ANIMATION_MS);
          return;
        }
        markProgrammatic();
        element.scrollTop = target;
      });
    });
  }
  function relock() {
    if (options.isLocked()) return;
    options.setLocked(true);
    trace('relock');
    if (element.scrollHeight - element.clientHeight - element.scrollTop <= 2) {
      markProgrammatic();
      element.scrollTop = element.scrollHeight - element.clientHeight;
      return;
    }
    slideToBottom(RELOCK_ANIMATION_MS);
  }
  /**
   * New timeline rows are about to render. Call before the DOM update (a `pre`
   * watcher) so the distance read here is the one the user was looking at.
   */
  function arrive() {
    if (!current()) return;
    stickIfNearBottom(
      Math.min(settledRemain, element.scrollHeight - element.scrollTop - element.clientHeight),
      'arrival'
    );
    if (!options.isLocked()) return;
    smoothUntil = Date.now() + ARRIVAL_SMOOTH_WINDOW_MS;
    requestFollow();
  }
  const nested = (target: EventTarget | null) => {
    if (!(target instanceof HTMLElement)) return false;
    let node: HTMLElement | null = target;
    while (node && node !== element) {
      if (node.scrollHeight > node.clientHeight + 2) {
        const overflow = getComputedStyle(node).overflowY;
        if (overflow === 'auto' || overflow === 'scroll') return true;
      }
      node = node.parentElement;
    }
    return false;
  };
  const onWheel = (event: WheelEvent) => {
    if (!current() || !event.isTrusted || nested(event.target)) return;
    lastUserScrollInputTs = Date.now();
    if (event.deltaY < -1) escape('wheel-up');
  };
  const onPointerDown = (event: PointerEvent) => {
    if (!current() || !event.isTrusted || event.target !== element || event.button !== 0) return;
    const gutter = element.offsetWidth - element.clientWidth;
    if (gutter <= 0 || event.clientX < element.getBoundingClientRect().right - gutter) return;
    lastUserScrollInputTs = Date.now();
    lastProgrammaticHintTs = 0;
    escape('scrollbar-pointer');
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (
      !current() ||
      !event.isTrusted ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    const target = event.target;
    if (
      !(target instanceof HTMLElement) ||
      (target !== element.ownerDocument.body && !element.contains(target))
    )
      return;
    if (target.closest('input, textarea, button, [contenteditable="true"]') || nested(target))
      return;
    const up =
      ['ArrowUp', 'PageUp', 'Home'].includes(event.key) || (event.key === ' ' && event.shiftKey);
    const down =
      ['ArrowDown', 'PageDown', 'End'].includes(event.key) ||
      (event.key === ' ' && !event.shiftKey);
    if (!up && !down) return;
    lastUserScrollInputTs = Date.now();
    if (up) escape('keyboard-up');
  };
  const onTouchStart = (event: TouchEvent) => {
    touchStartY = event.touches.length === 1 ? event.touches[0].clientY : 0;
    touchEscapeFired = false;
  };
  const onTouchMove = (event: TouchEvent) => {
    if (!current() || nested(event.target)) return;
    if (event.touches.length === 1) lastUserScrollInputTs = Date.now();
    if (touchEscapeFired || !touchStartY || event.touches.length !== 1) return;
    if (event.touches[0].clientY - touchStartY <= 8) return;
    touchEscapeFired = true;
    escape('touch-drag');
  };
  const onTouchEnd = () => {
    touchStartY = 0;
    touchEscapeFired = false;
  };
  const onScroll = (event: Event) => {
    if (!current()) {
      snapshot();
      return;
    }
    const now = Date.now();
    const decision = decideConversationScroll({
      trusted: event.isTrusted,
      delta: element.scrollTop - lastTop,
      heightDelta: element.scrollHeight - lastHeight,
      clientHeightDelta: element.clientHeight - lastClientHeight,
      spacerHeightDelta: options.spacerHeight() - lastSpacerHeight,
      remain: element.scrollHeight - element.scrollTop - element.clientHeight,
      now,
      lastProgrammaticHintTs,
      lastUserScrollInputTs
    });
    snapshot();
    if (decision.userScrollEvidence) lastUserScrollInputTs = now;
    if (options.isLocked() && decision.escape) escape('scroll-up');
    if (!options.isLocked() && decision.relock) relock();
    requestFollow();
  };
  const layoutChanged = () => {
    stickIfNearBottom(settledRemain, 'layout');
    if (options.isLocked()) markProgrammatic();
    requestFollow();
  };
  const observer = new ResizeObserver(layoutChanged);
  observer.observe(element);
  observer.observe(options.content);
  element.addEventListener('wheel', onWheel, { passive: true, capture: true });
  element.addEventListener('pointerdown', onPointerDown);
  element.ownerDocument.addEventListener('keydown', onKeyDown);
  element.addEventListener('touchstart', onTouchStart, { passive: true, capture: true });
  element.addEventListener('touchmove', onTouchMove, { passive: true, capture: true });
  element.addEventListener('touchend', onTouchEnd, { passive: true, capture: true });
  element.addEventListener('touchcancel', onTouchEnd, { passive: true, capture: true });
  element.addEventListener('scroll', onScroll, { passive: true });
  return {
    requestFollow,
    layoutChanged,
    markProgrammatic,
    escape,
    arrive,
    reset() {
      cancelAnimation();
      options.setLocked(true);
      lastUserScrollInputTs = 0;
      requestFollow();
    },
    dispose() {
      disposed = true;
      cancelAnimation();
      observer.disconnect();
      element.removeEventListener('wheel', onWheel, true);
      element.removeEventListener('pointerdown', onPointerDown);
      element.ownerDocument.removeEventListener('keydown', onKeyDown);
      element.removeEventListener('touchstart', onTouchStart, true);
      element.removeEventListener('touchmove', onTouchMove, true);
      element.removeEventListener('touchend', onTouchEnd, true);
      element.removeEventListener('touchcancel', onTouchEnd, true);
      element.removeEventListener('scroll', onScroll);
    }
  };
}

export type ConversationScrollFollow = ReturnType<typeof createConversationScrollFollow>;
