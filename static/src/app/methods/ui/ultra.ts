import { t } from '@/locales';
import { beginAuxiliaryRequest } from '../auxiliaryOwnership';
import { workspaceScopedFetch as fetch } from '../workspaceRequestScope';

type UltraHost = {
  currentHostWorkspaceId: string;
  currentConversationId: string | null;
  ultraSelected: boolean;
  uiPushToast: (toast: { message: string; type: 'error' }) => void;
};

// Keep rapid menu writes in gesture order. Each send carries its own snapshot.
const pending = new Map<string, Promise<boolean>>();
export function saveUltra(host: UltraHost, previous: boolean) {
  const id = host.currentConversationId;
  if (!id) return;
  const workspace = host.currentHostWorkspaceId;
  const key = JSON.stringify([workspace, id]);
  const selected = host.ultraSelected;
  const owns = beginAuxiliaryRequest(host, 'ultra');
  const write = (pending.get(key) ?? Promise.resolve(previous)).then(async (confirmed) => {
    try {
      const response = await fetch(`/api/conversations/${encodeURIComponent(id)}/ultra`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json', 'X-Astrion-Workspace-Id': workspace },
        body: JSON.stringify({ ultra_selected: selected })
      });
      if (!response.ok) throw new Error(t('appUi.settingFailed'));
      return selected;
    } catch {
      if (owns()) {
        host.ultraSelected = confirmed;
        host.uiPushToast({ message: t('appUi.settingFailed'), type: 'error' });
      }
      return confirmed;
    }
  });
  pending.set(key, write);
  void write.finally(() => {
    if (pending.get(key) === write) pending.delete(key);
  });
}

export const ultraMethods = {
  toggleUltra(this: UltraHost) {
    const previous = this.ultraSelected;
    this.ultraSelected = !previous;
    saveUltra(this, previous);
  }
};
