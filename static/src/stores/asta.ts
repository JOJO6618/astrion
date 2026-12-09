import { defineStore } from 'pinia';
import type { MediaRef } from '@/chat/types';

export interface AstaAppearance { material: string; palette: string; blush: boolean; seams: boolean }
export interface AstaSettings {
  enabled: boolean; model: string; notifications: boolean;
  idle_compression_tokens: number; hard_compression_tokens: number;
  appearance: AstaAppearance; sub_agent_model_low: string; sub_agent_model_medium: string; sub_agent_model_high: string;
}
export interface AstaMessage {
  id: string; sequence?: number; role: string; type: string; text?: string; created_at: number; status: string;
  images?: MediaRef[]; videos?: MediaRef[]; files?: string[];
  attachments?: Array<{ name: string; path: string; media_ref?: MediaRef }>;
  card?: { type: string; question?: string; options?: string[]; schedule_id?: string; revision?: number; workspace_id?: string; conversation_id?: string; section?: string };
  answer?: number;
  expired?: boolean;
}
export type AstaResetKind = 'context' | 'full';
export type AstaActivity = { state: 'wait' | 'think' | 'reply' }
  | { state: 'tool'; tool: string; activity: string | null; intent: string | null };
export interface AstaSnapshot {
  settings: AstaSettings; name: string; workspace_id: string; file_workspace_id: string | null; conversation_id: string;
  resetting: boolean; context_reset_at: number;
  running: boolean; welcomed: boolean; task_id: string | null; error: string | null; revision: number;
  activity: AstaActivity | null;
}
export async function astaApi<T = any>(path = '', options: RequestInit = {}): Promise<T> {
  const globals = window as typeof window & { ensureCsrfToken?: () => Promise<unknown> };
  if (options.method && options.method !== 'GET') await globals.ensureCsrfToken?.();
  const headers = new Headers(options.headers);
  if (typeof options.body === 'string') headers.set('Content-Type', 'application/json');
  const response = await fetch(`/api/asta${path}`, { ...options, headers, credentials: 'same-origin' });
  const value = await response.json();
  if (!response.ok || value.success === false) throw new Error(value.error || response.statusText);
  return value;
}
export async function uploadAstaMedia(file: File): Promise<MediaRef> {
  const data = new FormData();
  data.append('media', file);
  return (await astaApi<{ data: MediaRef }>('/media', { method: 'POST', body: data })).data;
}
const astaDraftKey = 'astrion:asta:composer';
export const astaResetKey = 'astrion:asta:reset';
const loads = new WeakMap<object, Promise<boolean>>();
const configurations = new WeakMap<object, Promise<boolean>>();
function emptyDraft(owner = '') {
  return { owner, text: '', media: [] as MediaRef[], files: [] as string[], pendingId: '' };
}
function readDraft(): ReturnType<typeof emptyDraft> {
  try { return { ...emptyDraft(), ...JSON.parse(localStorage.getItem(astaDraftKey) || '{}') }; }
  catch { return emptyDraft(); }
}
export const useAstaStore = defineStore('asta', {
  state: () => ({ snapshot: null as AstaSnapshot | null, messages: [] as AstaMessage[], cursor: null as number | null,
    revision: 0, more: false, historyReady: false, loadingHistory: false, loadingChanges: false, loading: false, saving: false, sending: false, error: '',
    generation: 0, timelineGeneration: 0, rowVersions: {} as Record<string, number>, draft: readDraft(), draftRevision: 0, resetting: false }),
  getters: { resetBusy: state => state.resetting || !!state.snapshot?.resetting },
  actions: {
    saveDraft() {
      this.draftRevision++;
      this.draft.pendingId = '';
      this.draft.owner = this.snapshot?.conversation_id || this.draft.owner;
      localStorage.setItem(astaDraftKey, JSON.stringify(this.draft));
    },
    applySnapshot(snapshot: AstaSnapshot) {
      const previous = this.snapshot?.conversation_id || this.draft.owner;
      this.snapshot = snapshot;
      if (previous && previous !== snapshot.conversation_id) {
        this.invalidateTimeline();
        this.messages = [];
        this.rowVersions = {};
        this.cursor = null;
        this.more = false;
        this.historyReady = false;
        this.revision = 0;
        this.draft = emptyDraft(snapshot.conversation_id);
        this.saveDraft();
        localStorage.setItem(astaResetKey, snapshot.conversation_id);
      }
    },
    async reset(kind: AstaResetKind) {
      if (!this.snapshot || this.resetBusy || this.saving) return;
      const conversation_id = this.snapshot.conversation_id;
      this.resetting = true;
      this.generation++;
      this.error = '';
      try {
        this.applySnapshot(await astaApi<AstaSnapshot>('/reset', { method: 'POST', body: JSON.stringify({ kind, conversation_id }) }));
      } finally {
        this.resetting = false;
      }
    },
    invalidateTimeline() { this.timelineGeneration++; this.loadingHistory = false; this.loadingChanges = false; },
    merge(rows: AstaMessage[], observedRevision?: number) {
      const messages = new Map(this.messages.map(row => [row.id, row]));
      for (const row of rows) {
        if (observedRevision !== undefined && (this.rowVersions[row.id] ?? -1) > observedRevision) continue;
        messages.set(row.id, { ...messages.get(row.id), ...row });
        if (observedRevision !== undefined) this.rowVersions[row.id] = observedRevision;
      }
      this.messages = [...messages.values()].sort((a, b) => (a.sequence ?? Number.MAX_SAFE_INTEGER) - (b.sequence ?? Number.MAX_SAFE_INTEGER) || a.created_at - b.created_at);
    },
    async load(): Promise<boolean> {
      if (this.saving || this.resetting) return false;
      const existing = loads.get(this); if (existing) return existing;
      this.loading = true; const generation = this.generation;
      const request = (async () => {
        try {
          const snapshot = await astaApi<AstaSnapshot>();
          if (generation !== this.generation || this.saving) return false;
          this.applySnapshot(snapshot); this.error = ''; return true;
        } catch (error) { if (generation === this.generation) this.error = (error as Error).message; return false; }
        finally { this.loading = false; loads.delete(this); }
      })();
      loads.set(this, request); return request;
    },
    async history(older = false) {
      if (this.loadingHistory || older && !this.historyReady) return;
      const owner = this.timelineGeneration;
      this.loadingHistory = true;
      try {
        const page = await astaApi<{ messages: AstaMessage[]; before: number | null; has_more: boolean; revision: number }>(`/messages?limit=24${older && this.cursor ? `&before=${this.cursor}` : ''}`);
        if (owner !== this.timelineGeneration) return;
        this.merge(page.messages, page.revision); this.cursor = page.before; this.more = page.has_more;
        if (!older) { this.revision = Math.max(this.revision, page.revision); this.historyReady = true; }
      } finally { if (owner === this.timelineGeneration) this.loadingHistory = false; }
    },
    async changes() {
      if (!this.historyReady) { await this.history(); return; }
      if (this.loadingChanges || this.loadingHistory) return;
      const owner = this.timelineGeneration;
      this.loadingChanges = true;
      try {
        const page = await astaApi<{ messages: AstaMessage[]; revision: number }>(`/changes?after=${this.revision}`);
        if (owner !== this.timelineGeneration) return;
        this.merge(page.messages, page.revision); this.revision = Math.max(this.revision, page.revision);
      } finally { if (owner === this.timelineGeneration) this.loadingChanges = false; }
    },
    async configure(patch: Partial<AstaSettings>): Promise<boolean> {
      if (this.resetBusy) return false;
      const body = JSON.stringify(patch);
      const previous = configurations.get(this);
      this.saving = true; this.generation++;
      const request: Promise<boolean> = (previous || Promise.resolve()).then(async () => {
        this.error = '';
        try { this.applySnapshot(await astaApi<AstaSnapshot>('', { method: 'PATCH', body })); return true; }
        catch (error) { this.error = (error as Error).message; return false; }
        finally { if (configurations.get(this) === request) { this.saving = false; configurations.delete(this); } }
      });
      configurations.set(this, request); return request;
    },
    async send() {
      if (this.sending || this.resetBusy || (!this.draft.text.trim() && !this.draft.media.length && !this.draft.files.length)) return;
      const revision = this.draftRevision;
      const owner = this.snapshot?.conversation_id;
      const id = this.draft.pendingId || crypto.randomUUID(); this.draft.pendingId = id;
      this.draft.owner = owner || this.draft.owner;
      localStorage.setItem(astaDraftKey, JSON.stringify(this.draft));
      const payload = { message_id: id, message: this.draft.text, images: this.draft.media.filter(media => media.kind === 'image'),
        videos: this.draft.media.filter(media => media.kind === 'video'), files: [...this.draft.files], host_files: [...this.draft.files] };
      this.merge([{ id, role: 'user', type: 'text', text: payload.message, created_at: Date.now() / 1000, status: 'sending', images: payload.images, videos: payload.videos, files: payload.files }]);
      this.sending = true; this.error = '';
      try {
        const result = await astaApi('/messages', { method: 'POST', body: JSON.stringify(payload) });
        if (owner !== this.snapshot?.conversation_id) return;
        this.merge([result.message]);
        if (revision === this.draftRevision) { this.draft = emptyDraft(owner); this.saveDraft(); }
      } catch (error) {
        if (owner !== this.snapshot?.conversation_id) return;
        this.error = (error as Error).message;
        const row = this.messages.find(row => row.id === id);
        if (row && row.sequence === undefined) this.merge([{ ...row, status: 'failed' }]);
      }
      finally { this.sending = false; }
    },
    async answer(id: string, option: number) {
      const owner = this.snapshot?.conversation_id;
      const result = await astaApi(`/cards/${encodeURIComponent(id)}/answer`, { method: 'POST', body: JSON.stringify({ option }) });
      if (owner !== this.snapshot?.conversation_id) return;
      this.merge([result.message, result.card_message]);
      try { await this.changes(); } catch { /* The answer is already durable; timeline polling retries. */ }
    }
  }
});
