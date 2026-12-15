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
import { remoteFetch } from './utils/remoteResponse';
import { restoreRemoteConversation } from './utils/remoteBrowser';
import { browserLocation } from './utils/browserLocation';
import { hasDesktopSidebar } from './components/chrome/desktopSidebarBridge';
import { desktopConversationLayout } from './components/chrome/desktopConversationLayout';

// Select before importing/mounting Agent lifecycle or workspace resources.
const remote = window.__ASTRION_REMOTE_NAVIGATION__;
if (remote) window.fetch = remoteFetch(window.fetch.bind(window), new URL(remote.href).origin);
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
app.directive('desktop-conversation-layout', desktopConversationLayout);
document.documentElement.classList.toggle('desktop-workspace', hasDesktopSidebar());
app.mount('#app');
