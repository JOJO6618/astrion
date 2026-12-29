import { defineStore } from 'pinia';

export const t = (key) => key;
export const isWindowsDesktopShell = () => false;
export const iconSrcStyle = () => ({});
export const useAstaStore = () => ({});
export const requests = [];
export const useConversationTabsStore = defineStore('tabs', {
  state: () => ({ tabs: [], activeKey: '' }),
  getters: { mainTabs: (state) => state.tabs },
  actions: {
    closeTab(key) {
      return new Promise((resolve, reject) => {
        requests.push({
          key,
          reject,
          accept: () => {
            const index = this.tabs.findIndex((tab) => tab.key === key);
            this.tabs.splice(index, 1);
            if (this.activeKey === key) this.activeKey = (this.tabs[index] ?? this.tabs.at(-1))?.key;
            resolve();
          }
        });
      });
    }
  }
});
