// 内嵌图标变量（--svg-*）须在任何组件渲染前注入，见 utils/icons.ts
import './utils/icons';
import { createApp } from 'vue';
import QuickEntry from './quick/QuickEntry.vue';
import { installI18n } from './locales';
import { installTheme } from './utils/theme';
import {
  receiveConversationFontFamily,
  receiveConversationFontSize
} from './utils/conversationFontSize';
import 'katex/dist/katex.min.css';
import './quick/style.scss';
const app = createApp(QuickEntry);
installI18n(app);
installTheme();
window.astrionQuick?.onConversationFontSizeChange?.(receiveConversationFontSize);
window.astrionQuick?.onConversationFontFamilyChange?.(receiveConversationFontFamily);
app.mount('#quick-app');
