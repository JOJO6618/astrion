import type { ObjectDirective } from 'vue';
import './overflowTip.scss';

// Only measure on hover or keyboard focus. A long file list needs no per-row observers.
export const vOverflowTip: ObjectDirective<HTMLElement, string | undefined> = {
  mounted(el, binding) {
    const listeners = new AbortController();
    const { signal } = listeners;
    let timer: number | undefined;
    let tip: HTMLElement | undefined;
    function hide() {
      window.clearTimeout(timer);
      tip?.remove();
      tip = undefined;
      window.removeEventListener('scroll', hide, true);
      window.removeEventListener('resize', hide);
    }
    function show() {
      hide();
      timer = window.setTimeout(() => {
        if (!el.isConnected) return;
        const clipped = [
          el,
          ...el.querySelectorAll<HTMLElement>(
            '.ui-file-head, .ui-file-stem, .ui-file-context, .floating-project-status__label'
          )
        ].some((part) => part.scrollWidth > part.clientWidth);
        const text =
          el.dataset.fullLabel ||
          (el.dataset.status === 'stats' ? el.getAttribute('aria-label') : el.textContent?.trim());
        if (!text || (!clipped && !el.dataset.fullLabel)) return;
        const rect = el.getBoundingClientRect();
        tip = document.createElement('div');
        tip.className = 'ui-overflow-tip';
        tip.setAttribute('role', 'tooltip');
        tip.textContent = text;
        document.body.append(tip);
        tip.style.left = `${Math.max(8, Math.min(rect.left, window.innerWidth - tip.offsetWidth - 8))}px`;
        tip.style.top = `${rect.top >= tip.offsetHeight + 14 ? rect.top - tip.offsetHeight - 6 : rect.bottom + 6}px`;
        window.addEventListener('scroll', hide, true);
        window.addEventListener('resize', hide);
      }, 400);
    }
    if (binding.value) el.dataset.fullLabel = binding.value;
    el.addEventListener('mouseenter', show, { signal });
    el.addEventListener('focus', show, { signal });
    el.addEventListener('mouseleave', hide, { signal });
    el.addEventListener('blur', hide, { signal });
    el.addEventListener('keydown', hide, { signal });
    dispose.set(el, () => {
      hide();
      listeners.abort();
    });
  },
  updated(el, { value }) {
    if (value) el.dataset.fullLabel = value;
    else if (el.dataset.fullLabel) delete el.dataset.fullLabel;
  },
  beforeUnmount(el) {
    dispose.get(el)?.();
    dispose.delete(el);
  }
};

const dispose = new WeakMap<HTMLElement, () => void>();
