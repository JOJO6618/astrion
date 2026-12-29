import type { Directive } from 'vue';
import { desktopSidebarBridge, hasDesktopSidebar } from './desktopSidebarBridge';

const stopObserving = new WeakMap<HTMLElement, () => void>();

export const desktopConversationLayout: Directive<HTMLElement> = {
  mounted(element) {
    const bridge = desktopSidebarBridge();
    const report = bridge?.reportConversationLayout;
    if (!report || !hasDesktopSidebar()) return;
    let previous = '';
    function measure() {
      const width = element.getBoundingClientRect().width;
      if (width <= 0) return;
      const fullWidth = parseFloat(
        getComputedStyle(element).getPropertyValue('--conversation-full-width')
      );
      if (!(fullWidth > 0)) return;
      const viewport = window.innerWidth;
      const scale = window.devicePixelRatio;
      const signature = `${width}:${viewport}:${fullWidth}:${scale}`;
      if (signature === previous) return;
      previous = signature;
      report?.({ width, viewport, fullWidth });
    }

    const resize = new ResizeObserver(measure);
    resize.observe(element);
    window.addEventListener('resize', measure);
    const stopVisibility = bridge.onVisibility?.(({ visible }) => {
      if (!visible) return;
      previous = '';
      measure();
    });
    stopObserving.set(element, () => {
      resize.disconnect();
      window.removeEventListener('resize', measure);
      stopVisibility?.();
      report(null);
    });
    measure();
  },
  beforeUnmount(element) {
    stopObserving.get(element)?.();
    stopObserving.delete(element);
  }
};
