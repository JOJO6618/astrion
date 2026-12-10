// 内嵌图标变量（--svg-*）须在任何组件渲染前注入，见 utils/icons.ts
import './utils/icons';
import { createApp, defineAsyncComponent } from 'vue';
import { createPinia } from 'pinia';
import 'katex/dist/katex.min.css';
import 'prismjs/themes/prism.css';
import './styles/index.scss';
import { installTheme } from './utils/theme';
import { installConversationFontSize } from './utils/conversationFontSize';
import { installI18n } from './locales';
import { restoreRemoteConversation } from './utils/remoteBrowser';
import { browserLocation } from './utils/browserLocation';

// Select before importing/mounting Agent lifecycle or workspace resources.
restoreRemoteConversation();
const root = /^\/chat(?:\/|$)/.test(browserLocation.pathname)
  ? defineAsyncComponent(() => import('./components/chat-mode/ChatShell.vue'))
  : defineAsyncComponent(() => import('./App.vue'));
const app = createApp(root);
const pinia = createPinia();

app.use(pinia);
installI18n(app);
installTheme();
installConversationFontSize();
app.mount('#app');
