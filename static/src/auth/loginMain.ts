import { createPinia } from 'pinia';
import { installI18n } from '@/locales';
import { createApp } from 'vue';
import LoginApp from './LoginApp.vue';
import './auth.scss';

const app = createApp(LoginApp);
app.use(createPinia());
installI18n(app);
app.mount('#auth-app');
