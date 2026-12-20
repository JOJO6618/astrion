import { defineStore } from 'pinia';
import { t } from '@/locales';
import { isViewVisible } from '@/app/methods/ui/viewVisibility';

type Params = Record<string, unknown>;
export interface ManagedWindow {
  window_ref: string;
  title: string;
  app: string;
  taken: boolean;
  display_kind: string;
  display_ref: string;
  bounds: { width: number; height: number };
}
export interface Display {
  display_ref: string;
  name: string;
  scale: number;
  bounds: { width: number; height: number };
}
export interface EventPacket {
  type: 'change' | 'motion' | 'frame' | 'click';
  clickEffect?: 'rays' | 'ring';
  button?: 'left' | 'right' | 'middle';
  count?: 1 | 2 | 3;
  tap?: 1 | 2 | 3;
  key: string;
  ref?: string;
  frame?: string;
  x?: number;
  y?: number;
  fromX?: number;
  fromY?: number;
  startedAt?: number;
  seq?: number;
  retrying?: boolean;
  id?: string;
  ms?: number;
  error?: string;
}
interface Summary {
  desktop?: boolean;
  displayNumber?: number;
  desktopGranted?: boolean;
  desktopBusy?: boolean;
  desktopHeld?: boolean;
  approval?: {
    kind?: 'desktopAccess' | 'adminAccess';
    displayNumber?: number;
    id: string;
    name: string;
    path: string;
    bundle: string;
  };
  enabled: boolean;
  pip: boolean;
  windows: ManagedWindow[];
  displays: Display[];
  current?: string;
}
declare global {
  interface Window {
    astrionComputer?: {
      manage(op: string, args: Params): Promise<Record<string, unknown>>;
      listen(fn: (packet: EventPacket) => void): () => void;
    };
  }
}
export async function computerRequest<T>(op: string, args: Params = {}): Promise<T> {
  const data = await window.astrionComputer?.manage(op, args);
  if (!data) throw new Error(t('computer.missing'));
  if (data.success === false) {
    const message =
      data.code === 'return_incomplete'
        ? t('computer.releaseFailed')
        : String(data.error || t('computer.error'));
    throw new Error(data.taken ? t('computer.takenError', { message }) : message);
  }
  return data as T;
}
const empty = (): Summary => ({ enabled: false, pip: true, windows: [], displays: [] });
export const useComputerStore = defineStore('computerUse', {
  state: () => ({
    workspace: '',
    conversation: '',
    key: '',
    remote: false,
    draft: '',
    info: empty(),
    hasSummary: false,
    refreshing: false,
    summaryError: '',
    busy: false,
    error: '',
    epoch: 0,
    seq: 0
  }),
  getters: {
    available: (state) =>
      typeof window !== 'undefined' &&
      !!window.astrionComputer &&
      !!state.workspace &&
      !state.remote,
    // Hiding the PiP does not invalidate its target. Keep its restore switch reachable.
    canPreview(): boolean {
      return this.available && !!this.conversation && this.info.enabled && !!this.target;
    },
    showDockCard(): boolean {
      return (
        this.canPreview || (this.available && !!this.conversation && this.info.displays.length > 0)
      );
    },
    // Manual controls and observation must remain available before the first target.
    showPanel(): boolean {
      return (
        this.available &&
        !!this.conversation &&
        (this.info.enabled ||
          !!this.info.displays.length ||
          this.info.windows.some((w) => w.taken || w.display_kind === 'virtual'))
      );
    },
    target: (state) => state.info.windows.find((w) => w.window_ref === state.info.current)
  },
  actions: {
    args() {
      return { workspace: this.workspace, conversation: this.conversation };
    },
    async bind(workspace: string, conversation: string, remote: boolean) {
      const epoch = ++this.epoch;
      this.workspace = workspace;
      this.conversation = conversation;
      this.remote = remote;
      this.key = JSON.stringify([workspace, conversation]);
      this.info = empty();
      this.hasSummary = false;
      this.refreshing = false;
      this.summaryError = '';
      this.error = '';
      this.busy = false;
      this.draft = '';
      if (!window.astrionComputer) return;
      try {
        await computerRequest('unwatch');
        if (epoch !== this.epoch || !this.available) return;
        if (!conversation) {
          const config = await computerRequest<{ enabled: boolean }>('default');
          if (epoch === this.epoch && !this.draft) this.info.enabled = config.enabled;
          return;
        }
        await computerRequest('watch', {
          ...this.args(),
          visible: isViewVisible() && !document.hidden
        });
        if (epoch === this.epoch) await this.refresh();
      } catch (e) {
        if (epoch === this.epoch) this.error = String(e);
      }
    },
    async refresh() {
      if (!this.available || !this.conversation) return;
      const epoch = this.epoch,
        n = ++this.seq;
      this.refreshing = true;
      try {
        const info = await computerRequest<Summary>('summary', this.args());
        if (!Array.isArray(info.windows) || !Array.isArray(info.displays))
          throw new Error(t('computer.error'));
        if (epoch === this.epoch && n === this.seq) {
          this.info = info;
          this.hasSummary = true;
          this.summaryError = '';
        }
      } catch (e) {
        if (epoch === this.epoch && n === this.seq)
          this.summaryError = e instanceof Error ? e.message : String(e);
      } finally {
        if (epoch === this.epoch && n === this.seq) this.refreshing = false;
      }
    },
    async act(op: string, args: Params = {}) {
      if (!this.available || (this.busy && !['decide', 'takeover', 'enabled'].includes(op))) return;
      this.busy = true;
      this.error = '';
      const epoch = this.epoch;
      try {
        if (!this.conversation && op === 'enabled') {
          const { ticket } = await computerRequest<{ ticket: string }>('draft', {
            ...this.args(),
            ...args
          });
          if (epoch === this.epoch) {
            this.draft = ticket;
            this.info.enabled = args.value === true;
          }
        } else await computerRequest(op, { ...this.args(), ...args });
      } catch (e) {
        if (epoch === this.epoch) this.error = e instanceof Error ? e.message : String(e);
      } finally {
        if (epoch === this.epoch) {
          this.busy = false;
          await this.refresh();
        }
      }
    },
    toggle() {
      return this.act('enabled', { value: !this.info.enabled });
    }
  }
});
