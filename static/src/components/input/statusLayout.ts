import type { ObjectDirective } from 'vue';
import { statusWidths, type StatusPriority } from './statusWidths';

function observeStatusBar(bar: HTMLElement) {
  let labels: HTMLElement[] = [];
  let available = 0;
  const observer = new ResizeObserver((entries) => {
    for (const entry of entries) {
      if (entry.target === bar) available = entry.contentRect.width;
    }
    if (!available || !labels.length) return;

    // Observe uncompressed labels, never the controls whose widths we are about to set.
    const slots = labels.map((label) => label.closest<HTMLElement>('[data-status]')!);
    const items = labels.map((label, index) => ({
      width: label.offsetWidth,
      priority: slots[index].dataset.status as StatusPriority
    }));
    const groups = new Set(slots.map((slot) => slot.parentElement));
    const gap = Math.min(6, available / (4 * labels.length));
    const gaps = labels.length - 1 + (groups.size - 1);
    const widths = statusWidths(items, available - gap * gaps);
    bar.style.setProperty('--status-gap', `${gap}px`);
    slots.forEach((slot, index) => {
      slot.style.width = `${widths[index]}px`;
    });
  });
  observer.observe(bar);
  function sync() {
    const next = Array.from(bar.querySelectorAll<HTMLElement>('.floating-project-status__label'));
    if (next.length === labels.length && next.every((label, index) => labels[index] === label))
      return;
    labels.forEach((label) => observer.unobserve(label));
    labels = next;
    labels.forEach((label) => observer.observe(label));
  }
  sync();
  return { sync, disconnect: () => observer.disconnect() };
}

const layouts = new WeakMap<HTMLElement, ReturnType<typeof observeStatusBar>>();
export const vStatusLayout: ObjectDirective<HTMLElement> = {
  mounted(bar) {
    layouts.set(bar, observeStatusBar(bar));
  },
  updated(bar) {
    layouts.get(bar)?.sync();
  },
  beforeUnmount(bar) {
    layouts.get(bar)?.disconnect();
    layouts.delete(bar);
  }
};
