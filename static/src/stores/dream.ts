import { defineStore } from 'pinia';

export interface DreamSettings {
  enabled: boolean;
  initialized: boolean;
  initial_lookback_days: number;
  enabled_at: number;
  nightly_time: string;
  excluded_sources: string[];
  group_model: string;
  summary_model: string;
}

interface DreamSnapshot {
  settings: DreamSettings;
  sources: Array<{ id: string; label: string }>;
  progress: {
    completed_days: number;
    running: boolean;
    batch_id: string | null;
    groups_total: number | null;
    groups_completed: number | null;
    last_night: string | null;
    retry_batches: number;
    error: string | null;
  };
}

export const useDreamStore = defineStore('dream', {
  state: () => ({
    snapshot: null as DreamSnapshot | null,
    loading: false,
    saving: false,
    generation: 0,
    error: ''
  }),
  actions: {
    async load() {
      if (this.loading || this.saving) return;
      this.loading = true;
      const generation = this.generation;
      try {
        const response = await fetch('/api/dream');
        const value = await response.json();
        if (!response.ok || !value.success) throw new Error(value.error || response.statusText);
        if (!this.saving && generation === this.generation) {
          this.snapshot = value;
          this.error = '';
        }
      } catch (error) {
        if (!this.saving && generation === this.generation) {
          this.error = String(error instanceof Error ? error.message : error);
        }
      } finally {
        this.loading = false;
      }
    },
    async configure(patch: Partial<DreamSettings>) {
      if (this.saving) return false;
      this.saving = true;
      this.generation += 1;
      this.error = '';
      try {
        const response = await fetch('/api/dream', {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(patch)
        });
        const value = await response.json();
        if (!response.ok || !value.success) throw new Error(value.error || response.statusText);
        this.snapshot = value;
        return true;
      } catch (error) {
        this.error = String(error instanceof Error ? error.message : error);
        return false;
      } finally {
        this.saving = false;
      }
    }
  }
});
