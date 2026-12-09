// The Relay marks only the tab opened with a device ticket. The view identifier
// selects a bookmark. Authentication stays in HttpOnly cookies on both servers.
import { browserLocation } from './browserLocation';
const viewKey = 'astrion.remote.view';
const resumeKey = 'astrion.remote.resume';
const validId = /^conv_(?:\d{8}_\d{6}_\d{3}|(?:import|asta_dispatch)_[a-f0-9]{32})$/;

type Bookmark = { id: string; mode: 'agent' | 'chat'; workspace: string };
function bookmarkKey(): string | undefined {
  const view = sessionStorage.getItem(viewKey);
  if (view && /^[A-Za-z0-9_-]{43}$/.test(view)) return `astrion.remote.last.${view}`;
}

export function rememberRemoteConversation(
  mode: Bookmark['mode'],
  id: string | null,
  workspace = ''
) {
  if (!id || !validId.test(id)) return;
  try {
    const key = bookmarkKey();
    if (key) localStorage.setItem(key, JSON.stringify({ mode, id, workspace }));
  } catch {
    /* A user can disable persistent browser storage. */
  }
}

export function restoreRemoteConversation() {
  try {
    const key = bookmarkKey();
    if (!key || sessionStorage.getItem(resumeKey) !== '1') return;
    sessionStorage.removeItem(resumeKey);
    if (!['/', '/new'].includes(browserLocation.pathname)) return;
    const value: Bookmark | null = JSON.parse(localStorage.getItem(key) || 'null');
    if (!value || !validId.test(value.id) || !['agent', 'chat'].includes(value.mode)) return;
    const path = `${value.mode === 'chat' ? '/chat/' : '/'}${value.id.slice(5)}`;
    const query =
      value.mode === 'agent' && typeof value.workspace === 'string' && value.workspace
        ? `?workspace_id=${encodeURIComponent(value.workspace)}`
        : '';
    history.replaceState(
      { conversationId: value.id, workspaceId: value.workspace },
      '',
      path + query
    );
  } catch {
    /* Start at the normal Host landing page if the bookmark is unavailable. */
  }
}
