import { createApp, h, nextTick, reactive } from 'vue';
import { createPinia } from 'pinia';
import { i18n } from '@/locales';
import { setupShowImageObserver } from '@/app/bootstrap';
import MarkdownRenderer from '@/components/chat/MarkdownRenderer.vue';
import ProvidersTab from '@/components/settings/tabs/ProvidersTab.vue';
import { useProvidersStore } from '@/stores/providers';
import AstaBubble from '@/components/asta/AstaBubble.vue';
import { renderMarkdownText } from '@/composables/useMarkdownRenderer';
import { summary, summaryRows } from '@/components/chat/actions/toolResultHtml';
import { fileLabel } from '@/utils/fileOrigin';

const state = reactive({ content: '', streaming: true, asta: false });
const app = createApp({
  render() {
    return state.asta
      ? h(AstaBubble, {
          html: renderMarkdownText(state.content, state.streaming, false, false),
          streaming: state.streaming
        })
      : h(MarkdownRenderer, {
          content: state.content,
          isStreaming: state.streaming,
          enableCitations: true
        });
  }
});
app.use(createPinia()).use(i18n).mount('#fixture');
setupShowImageObserver();
window.fixture = {
  summary,
  summaryRows,
  fileLabel,
  mountProviders() {
    const pinia = createPinia();
    const providers = useProvidersStore(pinia);
    providers.loaded = true;
    providers.catalog = [
      {
        id: 'fixture',
        name: 'Example',
        auth: 'api_key',
        entry_kind: 'connection',
        connected: true,
        models_count: 34,
        base_url: 'https://example.test/api'
      }
    ];
    const target = document.createElement('section');
    document.body.appendChild(target);
    createApp(ProvidersTab).use(pinia).use(i18n).mount(target);
  },
  async update(content, streaming = true, asta = false) {
    document.querySelector('#fixture').classList.toggle('streaming-text', streaming);
    Object.assign(state, { content, streaming, asta });
    await nextTick();
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }
};
