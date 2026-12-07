import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import { useUiStore } from '../../static/src/stores/ui';
import { installI18n } from '../../static/src/locales';
import RemoteEnvironmentSettings from '../../static/src/components/input/RemoteEnvironmentSettings.vue';
import '../../static/src/styles/index.scss';
import './sandbox-panel.css';
const app = createApp({ render: () => h('div', { class: 'permission-switcher__menu permission-switcher__menu--split' }, [
  h('div', { class: 'permission-switcher__group' }, [
    h('div', { class: 'permission-switcher__group-title' }, '权限'),
    h('button', { class: 'permission-switcher__item', id: 'local-reference' }, [
      h('span', { class: 'permission-switcher__item-label' }, '自动审核'),
      h('span', { class: 'permission-switcher__item-desc' }, '按任务权限执行')
    ])
  ]),
  h(RemoteEnvironmentSettings, { workspace: 'ws', conversation: 'conv', locked: false })
]) });
const pinia = createPinia();
app.use(pinia); installI18n(app); app.mount('#app');
window.fixtureUi = useUiStore(pinia);
