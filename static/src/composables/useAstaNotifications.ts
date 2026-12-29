import { onBeforeUnmount, onMounted } from 'vue';
import { astaApi } from '@/stores/asta';
import { useUiStore } from '@/stores/ui';

export function useAstaNotifications() {
  const ui = useUiStore();
  let retired = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function poll() {
    try {
      if (!(window as any).__ASTRION_DESKTOP__ && document.visibilityState === 'visible') {
        const result = await astaApi('/notifications/claim', { method: 'POST' });
        if (retired) return;
        for (const row of result.data) {
          if (retired) return;
          // Asta's visible page already has the exact message; other pages get a toast.
          if (!/^\/asta\/?$/.test(window.location.pathname))
            ui.pushToast({ title: row.title, message: row.body, type: 'info' });
          try {
            await astaApi(`/notifications/${encodeURIComponent(row.id)}/ack`, {
              method: 'POST',
              body: JSON.stringify({ token: row.token })
            });
          } catch {
            /* This delivery retains its lease; acknowledge the remaining rows. */
          }
        }
      }
    } catch {
      /* Offline or session startup: the outbox retains delivery. */
    }
    if (!retired) timer = setTimeout(poll, 5000);
  }
  onMounted(() => {
    void poll();
  });
  onBeforeUnmount(() => {
    retired = true;
    clearTimeout(timer);
  });
}
