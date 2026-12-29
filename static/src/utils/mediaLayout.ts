import { ref } from 'vue';

const key = 'astrion_media_layout';
export const mediaLayout = ref<'gallery' | 'pages'>('gallery');
function refresh() {
  try {
    mediaLayout.value = localStorage.getItem(key) === 'pages' ? 'pages' : 'gallery';
  } catch {
    /* Keep the current setting in private browsing. */
  }
}
export function setMediaLayout(value: unknown) {
  mediaLayout.value = value === 'pages' ? 'pages' : 'gallery';
  try {
    localStorage.setItem(key, mediaLayout.value);
  } catch {
    /* Session only. */
  }
}
if (typeof window !== 'undefined') {
  refresh();
  window.addEventListener('storage', (event) => {
    if (event.key === key || event.key === null) refresh();
  });
  window.addEventListener('pageshow', refresh);
}
