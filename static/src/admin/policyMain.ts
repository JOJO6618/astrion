import { createApp } from 'vue';
import { installI18n } from '@/locales';
import { installFontPreferences } from '@/utils/conversationFontSize';
import '@/styles/base/_conversation-font.scss';
import PolicyApp from './PolicyApp.vue';

const app = createApp(PolicyApp);
installI18n(app);
installFontPreferences();
app.mount('#admin-policy-app');
