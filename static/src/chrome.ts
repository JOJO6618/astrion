// static/src/chrome.ts - 桌面壳顶部对话标签条（chrome 独立 webview）入口
//
// Electron 将本页装配为独立的 WebContentsView，与内容视图同源，复用登录态和 CSRF。
// 标签唯一写者在 backend-rust/src/navigation/，各视图均提交幂等命令，
// 并消费 GET /api/conversation-tabs 的版本快照。本页不修改结构或执行主页面 JS。
// 主页面协调器收到目标后，复用既有 bootstrap 并确认提交显示。

// 内嵌图标变量（--svg-*）须在任何组件渲染前注入，见 utils/icons.ts
import './utils/icons';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import ChromeApp from './components/chrome/ChromeApp.vue';
import ConversationNotificationStack from './components/chrome/ConversationNotificationStack.vue';
import type { ConversationNotificationsBridge } from './components/chrome/conversationNotificationBridge';
import './styles/chrome.scss';
import { installTheme } from './utils/theme';
import { installFontPreferences } from './utils/conversationFontSize';
import { installI18n } from './locales';

const notifications = (
  window as Window & {
    astrionConversationNotifications?: ConversationNotificationsBridge;
  }
).astrionConversationNotifications;
if (notifications) document.documentElement.classList.add('conversation-notification-window');

const app = notifications
  ? createApp(ConversationNotificationStack, { bridge: notifications })
  : createApp(ChromeApp).use(createPinia());
installI18n(app);
installTheme();
installFontPreferences();
app.mount('#chrome-app');
