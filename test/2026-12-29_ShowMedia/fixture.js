import { createApp, h, reactive, nextTick } from 'vue';
import { createPinia } from 'pinia';
import { i18n } from '@/locales';
import MarkdownRenderer from '@/components/chat/MarkdownRenderer.vue';
import ImageLightbox from '@/components/overlay/ImageLightbox.vue';
import { setMediaLayout } from '@/utils/mediaLayout';
import { mediaUrl, parseMedia } from '@/components/chat/media/media';
import { setupShowImageObserver } from '@/app/bootstrap';
const state = reactive({ content: '', isStreaming: true });
const app = createApp({ render: () => [h(MarkdownRenderer, { ...state }), h(ImageLightbox)] });
app.use(createPinia()).use(i18n).mount('#fixture');
setupShowImageObserver();
window.fixture = {
  mediaUrl,
  parseMedia,
  setMediaLayout,
  async update(content, isStreaming = true) {
    Object.assign(state, { content, isStreaming });
    await nextTick();
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }
};
