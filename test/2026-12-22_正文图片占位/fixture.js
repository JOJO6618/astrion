import { createApp, h, ref } from 'vue';
import { createPinia } from 'pinia';
import { i18n } from '@/locales';
import { setupShowImageObserver } from '@/app/bootstrap';
import ChatArea from '@/components/chat/ChatArea.vue';
import '@/styles/components/chat/_chat-area.scss';

const area = ref(null);
const scope = ref('test:conversation');
const messages = ref([]);
const noop = () => '';
const app = createApp({
  render: () =>
    h(ChatArea, {
      ref: area,
      imageScope: scope.value,
      messages: messages.value,
      iconStyle: () => ({}),
      expandedBlocks: new Set(),
      streamingMessage: false,
      toggleBlock: noop,
      handleThinkingScroll: noop,
      renderMarkdown: noop,
      getToolIcon: noop,
      getToolStatusText: noop,
      getToolAnimationClass: noop,
      getToolDescription: noop,
      formatSearchTopic: noop,
      formatSearchTime: noop,
      formatSearchDomains: noop
    })
});
app.use(createPinia()).use(i18n).mount('#app');
setupShowImageObserver();

const frames = async (n = 5) => {
  for (let i = 0; i < n; i++) await new Promise(requestAnimationFrame);
};
const lines = (n) => Array.from({ length: n }, (_, i) => `line ${i}`).join('\n\n');
const card = '<show_image src="https://fixture.test/card.svg" alt="test" />';
const ordinary = '![ordinary](https://fixture.test/ordinary.svg)';
const row = (content, i) => ({
  id: `message-${i}`,
  role: 'assistant',
  actions: [{ type: 'text', id: `text-${i}`, content }]
});
const root = () => area.value.rootEl;
const marker = () => document.querySelector('.text-content strong');
const y = () => marker().getBoundingClientRect().top;
window.fixture = {
  frames,
  async mount([mode, identity]) {
    scope.value = identity || 'test:conversation';
    const parts = [lines(55), card, '**reading**', ordinary, lines(80)];
    if (mode === 'virtual') {
      area.value.stopStickScroll();
      messages.value = [
        row(lines(8), 0),
        { role: 'user', id: 'u1', content: 'separator' },
        row([card, '**reading**'].join('\n\n'), 1),
        { role: 'user', id: 'u2', content: 'tail' },
        row(lines(160), 2)
      ];
    } else if (mode === 'rows') {
      messages.value = [
        row([lines(55), card].join('\n\n'), 0),
        { role: 'user', id: 'user', content: 'separator' },
        row(['**reading**', lines(25)].join('\n\n'), 1)
      ];
    } else {
      messages.value = [
        row(
          mode === 'bottom' ? [lines(50), card, '**reading**'].join('\n\n') : parts.join('\n\n'),
          0
        )
      ];
    }
    await frames(10);
    if (mode !== 'bottom' && mode !== 'far') {
      area.value.stopStickScroll();
      if (!marker())
        throw new Error(
          `Missing reading marker ${JSON.stringify(this.read())} ${root().innerText.slice(0, 120)}`
        );
      root().scrollTop += y() - (mode === 'rows' ? -75 : 190);
      await frames();
    }
    return this.read();
  },
  trace() {
    const ys = [];
    let running = true;
    const tick = () => {
      ys.push(y());
      if (running) requestAnimationFrame(tick);
    };
    tick();
    this.stopTrace = () => {
      running = false;
      return ys;
    };
  },
  read() {
    const el = root();
    return {
      y: marker() ? y() : null,
      top: el.scrollTop,
      remain: el.scrollHeight - el.clientHeight - el.scrollTop,
      state: area.value.getStickState(),
      images: [...document.querySelectorAll('.text-content img')].map((img) => ({
        src: img.getAttribute('src'),
        pending: img.hasAttribute('data-chat-image-src'),
        height: img.getBoundingClientRect().height,
        width: img.getBoundingClientRect().width
      }))
    };
  },
  async move(px) {
    area.value.stopStickScroll();
    root().scrollTop += px;
    await frames();
    return this.read();
  }
};
