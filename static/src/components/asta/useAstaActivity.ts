import { computed, onBeforeUnmount, onMounted, shallowRef, watch } from 'vue';
import { t } from '@/locales';
import type { AstaActivity, AstaSnapshot } from '@/stores/asta';

interface ActivityFrame {
  task_id: string | null;
  activity: AstaActivity | null;
}

export interface TimelineActivity {
  taskId: string | null;
  label: string;
  messageId?: string;
  keepLabel?: boolean;
}

const TOOL_HOLD_MS = 2000;
const SENT_REPLY_SETTLE_MS = 450;

function toolAnimation(tool: string, activity: string | null) {
  if (tool === 'run_command') {
    return activity === 'read' || activity === 'write' || activity === 'search'
      ? activity
      : 'command';
  }
  if (tool === 'send_message_to_user') return 'reply';
  if (tool.startsWith('browser_')) return 'browser';
  if (tool.includes('sub_agent')) return 'subagent';
  if (tool.includes('conversation') || tool === 'list_workspaces') return 'conversations';
  if (tool.includes('schedule')) return 'schedule';
  if (tool.includes('dream') || tool.includes('personalization')) return 'settings';
  if (tool.includes('memory')) return 'memory';
  if (/media|image/.test(tool)) return 'vision';
  if (/read|skill/.test(tool)) return 'read';
  if (/write|edit_file/.test(tool)) return 'write';
  if (tool === 'extract_webpage') return 'web';
  if (tool.includes('search')) return 'search';
  if (tool.startsWith('todo_')) return 'todo';
  if (tool === 'ask_user') return 'ask';
  if (tool === 'sleep') return 'sleep';
  return 'command';
}

function replyMessageId(activity: AstaActivity | null) {
  if (activity?.state === 'reply') return activity.message_id;
  if (activity?.state === 'tool' && activity.tool === 'send_message_to_user')
    return activity.message_id;
}

export function useAstaActivity(
  snapshot: () => AstaSnapshot | null,
  isMessageSent: (id: string) => boolean
) {
  const current = shallowRef<ActivityFrame>({ task_id: null, activity: null });
  const displayed = shallowRef<AstaActivity | null>(null);
  const lastReplyId = shallowRef<string>();
  const settledReplyId = shallowRef<string>();
  let source: EventSource | undefined;
  let connected = false;
  let taskId: string | null = null;
  let incomingState: AstaActivity['state'] | null = null;
  let hold: ReturnType<typeof setTimeout> | undefined;

  function receive(frame: ActivityFrame) {
    current.value = frame;
    const activity = frame.activity;
    const state = activity?.state ?? null;
    if (frame.task_id !== taskId || (state && state !== 'wait')) {
      lastReplyId.value = replyMessageId(activity);
    }
    if (frame.task_id && !activity) {
      // An active task may briefly emit no activity between thinking, tool calls and replies.
      clearTimeout(hold);
      hold = undefined;
      if (frame.task_id !== taskId) displayed.value = null;
    } else if (
      frame.task_id === taskId &&
      frame.task_id &&
      displayed.value?.state === 'tool' &&
      state === 'wait'
    ) {
      // Bridge the gap after a tool returns, then defer the actual API wait.
      if (hold === undefined || state !== incomingState) {
        clearTimeout(hold);
        hold = setTimeout(() => {
          displayed.value = activity;
          hold = undefined;
        }, TOOL_HOLD_MS);
      }
    } else {
      clearTimeout(hold);
      hold = undefined;
      displayed.value = activity;
    }
    taskId = frame.task_id;
    incomingState = state;
  }

  watch(
    snapshot,
    (value) => {
      if (connected) return;
      receive({ task_id: value?.task_id ?? null, activity: value?.activity ?? null });
    },
    { immediate: true }
  );

  onMounted(() => {
    source = new EventSource('/api/asta/activity');
    source.onmessage = (event: MessageEvent<string>) => {
      const frame = JSON.parse(event.data) as ActivityFrame;
      connected = true;
      receive(frame);
    };
    source.onerror = () => {
      connected = false;
    };
  });
  onBeforeUnmount(() => {
    clearTimeout(hold);
    source?.close();
  });

  const sentReplyInGap = computed(() => {
    const { task_id, activity } = current.value;
    const id = lastReplyId.value;
    const waiting = !activity || activity.state === 'wait' || replyMessageId(activity) === id;
    if (task_id && id && waiting && isMessageSent(id)) return id;
    return undefined;
  });
  watch(
    sentReplyInGap,
    (id, _, onCleanup) => {
      settledReplyId.value = undefined;
      if (!id) return;
      // Give the next visible activity a chance to arrive before dropping the reply pose.
      const timer = setTimeout(() => {
        settledReplyId.value = id;
      }, SENT_REPLY_SETTLE_MS);
      onCleanup(() => clearTimeout(timer));
    },
    { flush: 'sync' }
  );

  const animation = computed(() => {
    if (settledReplyId.value && settledReplyId.value === sentReplyInGap.value) return 'idle';
    const activity = displayed.value;
    if (!activity) return current.value.task_id ? 'wait' : 'idle';
    return activity.state === 'tool'
      ? toolAnimation(activity.tool, activity.activity)
      : activity.state;
  });
  const timelineActivity = computed<TimelineActivity>(() => {
    const { task_id: taskId, activity } = current.value;
    if (!activity || activity.state === 'wait') return { taskId, label: '' };
    if (activity.state === 'tool') {
      return {
        taskId,
        label:
          activity.intent || t(`asta.activity.${toolAnimation(activity.tool, activity.activity)}`),
        messageId: activity.message_id
      };
    }
    if (activity.state === 'reply') {
      return {
        taskId,
        label: t('asta.activity.reply'),
        messageId: activity.message_id,
        keepLabel: true
      };
    }
    return { taskId, label: t('asta.activity.think') };
  });
  return { animation, timelineActivity };
}
