import { ref, watch } from 'vue';

const TITLE_WAIT_MS = 60_000;
const TITLE_FRAME_MS = 32;

export function conversationTitleDeadline(timestamp: unknown): number {
  const startedAt =
    typeof timestamp === 'number'
      ? timestamp < 100_000_000_000
        ? timestamp * 1000
        : timestamp
      : typeof timestamp === 'string'
        ? Date.parse(timestamp)
        : NaN;
  return Number.isFinite(startedAt) && startedAt > 0 ? startedAt + TITLE_WAIT_MS : 0;
}

export function firstMessageTitle(message: string): string {
  const firstLine = message.split(/\r?\n/, 1)[0];
  return Array.from(firstLine).slice(0, 80).join('').trim();
}

export function useConversationTitle(
  source: () => {
    identity: string;
    title: string;
    waitUntil: number;
    newConversation: string;
    animateOnCreation?: boolean;
  }
) {
  const text = ref<string | null>(null);
  watch(
    source,
    (current, previous, onCleanup) => {
      const { identity, title, waitUntil, newConversation, animateOnCreation } = current;
      const target = title.trim();
      const now = Date.now();
      if (waitUntil > now) {
        text.value = newConversation;
        const timer = window.setTimeout(() => {
          text.value = target || newConversation;
        }, waitUntil - now);
        onCleanup(() => window.clearTimeout(timer));
        return;
      }

      const generatedWhileWaiting =
        previous?.identity === identity && previous.waitUntil > now && !waitUntil;
      const generatedBeforeFirstDisplay = animateOnCreation && previous && !previous.identity;
      const animate =
        target &&
        target !== newConversation &&
        (generatedWhileWaiting || generatedBeforeFirstDisplay) &&
        !document.hidden &&
        !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      if (!animate) {
        text.value = target || (waitUntil ? newConversation : null);
        return;
      }

      const before = Array.from(newConversation);
      const after = Array.from(target);
      let frame = 0;
      text.value = newConversation;
      const timer = window.setInterval(() => {
        frame++;
        if (document.hidden || frame >= before.length + after.length) {
          window.clearInterval(timer);
          text.value = target;
          return;
        }
        text.value =
          frame <= before.length
            ? before.slice(0, before.length - frame).join('')
            : after.slice(0, frame - before.length).join('');
      }, TITLE_FRAME_MS);
      onCleanup(() => window.clearInterval(timer));
    },
    { immediate: true }
  );
  return text;
}
