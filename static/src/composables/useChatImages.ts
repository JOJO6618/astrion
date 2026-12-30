import { nextTick, ref, watch, type Ref } from 'vue';
import { cachedImageSize, imageSizeKey, rememberImageSize } from '@/utils/chatImageSizes';

const selector = 'img[data-chat-image-src]';
interface ImageLayoutOptions {
  scope: () => string;
  canAnchor: () => boolean;
  markScroll: () => void;
}

// The list owns the offsets of whole messages. Anchor one visible row, adding
// only the height gained above the reading line *inside* that row. The residual
// measured after virtua's commit excludes any jump it already compensated.
function revealBatch(root: HTMLElement, images: HTMLImageElement[], options: ImageLayoutOptions) {
  function reveal(img: HTMLImageElement) {
    img.removeAttribute('data-chat-image-src');
    img.style.removeProperty('--image-width');
    img.style.removeProperty('--image-ratio');
    img.style.removeProperty('--image-height');
    if (!img.naturalWidth) img.dispatchEvent(new Event('chat-image-error'));
  }
  if (!options.canAnchor() || !root.clientHeight) {
    images.forEach(reveal);
    return;
  }

  const rect = root.getBoundingClientRect();
  const middle = rect.top + root.clientHeight / 2;
  const above = images.filter((img) => {
    const box = img.getBoundingClientRect();
    return (box.top + box.bottom) / 2 < middle;
  });
  // A row may span many screens. Its bottom can move even when its top and
  // the virtual list's scroll offset do not. Split simultaneous loads once.
  const rows = root.querySelectorAll<HTMLElement>('.chat-message-list .message-block');
  let anchor: HTMLElement | undefined;
  let distance = Infinity;
  for (const row of rows) {
    const box = row.getBoundingClientRect();
    if (!box.height || box.bottom <= rect.top || box.top >= rect.bottom) continue;
    const d = Math.max(0, box.top - middle, middle - box.bottom);
    if (d < distance) {
      anchor = row;
      distance = d;
    }
    if (!d) break;
  }
  if (!anchor) {
    images.forEach(reveal);
    return;
  }
  const before = anchor.getBoundingClientRect();
  const previousScroll = root.scrollTop;
  above.forEach(reveal);
  const inside = above.some((img) => anchor.contains(img))
    ? anchor.getBoundingClientRect().height - before.height
    : 0;
  for (const img of images) {
    if (img.hasAttribute('data-chat-image-src')) reveal(img);
  }

  // Created in rAF after the virtualizer's own resize observer. Its initial
  // delivery is a one-shot layout barrier before paint, not a scroll loop.
  const scope = options.scope();
  const observer = new ResizeObserver(() => {
    observer.disconnect();
    void nextTick(() => {
      if (
        !root.isConnected ||
        !root.contains(anchor) ||
        scope !== options.scope() ||
        !options.canAnchor()
      )
        return;
      const shift = anchor.getBoundingClientRect().top - before.top + inside;
      // Also tag a correction fully handled by virtua so it cannot trigger
      // the near-bottom relock heuristic after a recent wheel event.
      if (Math.abs(shift) >= 0.5 || root.scrollTop !== previousScroll) options.markScroll();
      if (Math.abs(shift) >= 0.5) root.scrollTop += shift;
    });
  });
  observer.observe(root);
  return observer;
}

function bindImages(root: HTMLElement, options: ImageLayoutOptions, buffer: Ref<number>) {
  const scope = options.scope();
  const tracked = new Map<HTMLImageElement, string>();
  const distant = new WeakSet<HTMLImageElement>();
  const ready = new Set<HTMLImageElement>();
  let frame = 0;
  let barrier: ResizeObserver | undefined;
  let viewport: IntersectionObserver | undefined;

  function onResult(event: Event) {
    const img = event.target;
    if (img instanceof HTMLImageElement && tracked.has(img) && img.hasAttribute('src')) queue(img);
  }

  function queue(img: HTMLImageElement) {
    ready.add(img);
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const images = [...ready].filter((image) => root.contains(image) && image.matches(selector));
      ready.clear();
      if (!images.length || scope !== options.scope()) return;
      for (const image of images) {
        const key = tracked.get(image);
        if (key) rememberImageSize(key, image.naturalWidth, image.naturalHeight);
        if (!image.naturalWidth) forget(image);
      }
      barrier?.disconnect();
      barrier = revealBatch(root, images, options);
      // A slow request may have finished after the reader passed the image.
      for (const image of images) {
        if (distant.has(image)) setNear(image, false);
      }
    });
  }

  function reserve(img: HTMLImageElement, width: number, height: number) {
    img.style.setProperty('--image-width', `${width}px`);
    img.style.setProperty('--image-ratio', String(width / height));
    img.style.setProperty('--image-height', 'auto');
  }

  function setNear(img: HTMLImageElement, near: boolean) {
    if (!tracked.has(img) || !root.contains(img) || scope !== options.scope()) return;
    if (near) distant.delete(img);
    else distant.add(img);
    if (near && img.dataset.chatImageSrc && !img.hasAttribute('src')) {
      img.loading = 'eager';
      img.src = img.dataset.chatImageSrc;
    } else if (!near && !img.matches(selector) && img.naturalWidth && img.naturalHeight) {
      // A long message may stay mounted for many screens. Release the resource
      // without removing the node or changing its responsive layout.
      reserve(img, img.naturalWidth, img.naturalHeight);
      img.dataset.chatImageSrc = img.src;
      img.removeAttribute('src');
    }
  }

  function forget(img: HTMLImageElement) {
    viewport?.unobserve(img);
    tracked.delete(img);
    ready.delete(img);
  }

  function resize() {
    const margin = Math.max(400, Math.ceil(root.clientHeight * 1.5));
    if (viewport && margin === buffer.value) return;
    buffer.value = margin;
    viewport?.disconnect();
    viewport = new IntersectionObserver(
      (entries, owner) => {
        if (viewport !== owner) return;
        for (const entry of entries) {
          setNear(entry.target as HTMLImageElement, entry.isIntersecting);
        }
      },
      { root, rootMargin: `${margin}px 0px` }
    );
    for (const img of tracked.keys()) viewport.observe(img);
  }

  function register(img: HTMLImageElement) {
    const src = img.dataset.chatImageSrc;
    if (tracked.has(img) || !src || !root.contains(img) || !img.closest('.text-content')) return;
    let url: string;
    try {
      url = new URL(src, document.baseURI).href;
    } catch {
      // Invalid URLs should still reach the normal error display.
      url = src;
    }
    const key = imageSizeKey(scope, url);
    tracked.set(img, key);
    const size = cachedImageSize(key);
    if (size) reserve(img, ...size);
    viewport?.observe(img);
    if (img.hasAttribute('src') && img.complete) queue(img);
  }

  function scan(node: Node) {
    if (!(node instanceof Element)) return;
    if (node.matches(selector)) register(node as HTMLImageElement);
    else node.querySelectorAll<HTMLImageElement>(selector).forEach(register);
  }
  const mutations = new MutationObserver((records) => {
    for (const record of records) record.addedNodes.forEach(scan);
    if (records.some((record) => record.removedNodes.length)) {
      for (const img of tracked.keys()) {
        if (!root.contains(img)) forget(img);
      }
    }
  });
  const sizeObserver = new ResizeObserver(resize);
  sizeObserver.observe(root);
  resize();
  root.addEventListener('load', onResult, true);
  root.addEventListener('error', onResult, true);
  mutations.observe(root, { childList: true, subtree: true });
  scan(root);
  return () => {
    root.removeEventListener('load', onResult, true);
    root.removeEventListener('error', onResult, true);
    mutations.disconnect();
    viewport?.disconnect();
    viewport = undefined;
    sizeObserver.disconnect();
    barrier?.disconnect();
    tracked.clear();
    cancelAnimationFrame(frame);
  };
}

export function useChatImages(scroll: Ref<HTMLElement | null>, options: ImageLayoutOptions) {
  const buffer = ref(400);
  watch(
    [scroll, options.scope],
    ([root], _, onCleanup) => {
      if (root) onCleanup(bindImages(root, options, buffer));
    },
    { flush: 'post', immediate: true }
  );
  return buffer;
}
