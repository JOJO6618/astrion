import { computed, shallowReactive, shallowRef, watch } from 'vue';
import type { AstaMessage, useAstaStore } from '@/stores/asta';
import { freshArrival, motionEnabled, type AstaArrival } from './astaMotion';
import type { TimelineActivity } from './useAstaActivity';

interface PendingActivity {
  key: string;
  taskId: string;
  createdAt: number;
  label: string;
  messageId?: string;
  arrival?: AstaArrival;
}

interface TimelineRow {
  key: string;
  createdAt: number;
  message?: AstaMessage;
  activity?: string;
  arrival?: AstaArrival;
}

export function useAstaTimeline(
  asta: ReturnType<typeof useAstaStore>,
  activity: () => TimelineActivity,
  live: () => boolean
) {
  const pending = shallowRef<PendingActivity>();
  const replyKeys = shallowReactive(new Map<string, string>());
  const arrivals = new Map<string, AstaArrival>();
  let nextKey = 0;
  let deferred: TimelineActivity | undefined;
  let reconcile: { key: string; finished: boolean } | undefined;

  function newArrival(): AstaArrival | undefined {
    if (live() && motionEnabled()) return { at: performance.now(), played: new Set() };
  }

  function receive(frame: TimelineActivity) {
    let slot = pending.value;
    if (!frame.taskId) {
      // Messages are persisted before the terminal frame, but polling can see them later.
      if (slot && !reconcile?.finished) reconcile = { key: slot.key, finished: true };
      deferred = undefined;
      return;
    }
    if (slot && slot.taskId !== frame.taskId) {
      pending.value = slot = undefined;
      deferred = reconcile = undefined;
    }
    if (!frame.label) {
      // The model wait and gaps between events preserve the previous visible wording.
      if (slot?.messageId && !reconcile) reconcile = { key: slot.key, finished: false };
      return;
    }
    if (frame.messageId && asta.messages.some((row) => row.id === frame.messageId)) return;
    if (slot?.messageId && slot.messageId !== frame.messageId) {
      // The first output owns the current bubble until its row arrives.
      deferred = frame;
      reconcile ??= { key: slot.key, finished: false };
      return;
    }
    reconcile = undefined;
    deferred = undefined;
    const label = frame.keepLabel && slot ? slot.label : frame.label;
    if (slot?.label === label && slot.messageId === frame.messageId) return;
    pending.value = {
      key: slot?.key ?? `activity-${++nextKey}`,
      taskId: frame.taskId,
      createdAt: slot?.createdAt ?? Date.now() / 1000,
      label,
      messageId: frame.messageId,
      arrival: slot ? slot.arrival : newArrival()
    };
  }

  watch(
    () => asta.snapshot?.conversation_id,
    (id, previous) => {
      if (!previous || id === previous) return;
      pending.value = undefined;
      deferred = reconcile = undefined;
      replyKeys.clear();
      arrivals.clear();
    },
    { flush: 'sync' }
  );

  watch(activity, receive, { immediate: true, flush: 'sync' });
  watch(
    () => asta.messages,
    (rows, previous) => {
      const previousIds = new Set(previous.map((row) => row.id));
      const added = rows.filter((row) => !previousIds.has(row.id));
      for (const [id, arrival] of arrivals) {
        if (!freshArrival(arrival)) arrivals.delete(id);
      }
      for (const row of added) {
        const arrival = newArrival();
        if (arrival) arrivals.set(row.id, arrival);
      }

      const slot = pending.value;
      if (!slot) return;
      const matching = added.find(
        (row) =>
          row.role === 'assistant' &&
          (slot.messageId ? row.id === slot.messageId : row.task_id === slot.taskId)
      );
      if (!matching) return;
      if (matching.text) replyKeys.set(matching.id, slot.key);
      pending.value = undefined;
      const next = reconcile?.finished ? undefined : deferred;
      deferred = reconcile = undefined;
      if (next) receive(next);
    },
    { flush: 'sync' }
  );

  const messageRows = computed<TimelineRow[]>(() =>
    asta.messages.map((message) => ({
      key: replyKeys.get(message.id) ?? message.id,
      createdAt: message.created_at,
      message,
      arrival: arrivals.get(message.id)
    }))
  );
  const rows = computed<TimelineRow[]>(() => {
    const slot = pending.value;
    if (!slot) return messageRows.value;
    return [
      ...messageRows.value,
      { key: slot.key, createdAt: slot.createdAt, activity: slot.label, arrival: slot.arrival }
    ];
  });

  async function refresh() {
    const request = reconcile;
    if (
      !(await asta.changes()) ||
      !request ||
      request !== reconcile ||
      pending.value?.key !== request.key
    )
      return;
    reconcile = undefined;
    const next = deferred;
    deferred = undefined;
    if (request.finished) pending.value = undefined;
    else {
      // A send can fail without creating a row. Keep the last label available for the next activity.
      pending.value = { ...pending.value, messageId: undefined };
      if (next) receive(next);
    }
  }

  return { rows, refresh };
}
