import { computed, onBeforeUnmount, onMounted, shallowRef, watch } from 'vue';
import { t } from '@/locales';
import type { AstaActivity, AstaSnapshot } from '@/stores/asta';

interface ActivityFrame {
  task_id: string | null;
  activity: AstaActivity | null;
}

const TOOL_HOLD_MS = 2000;

function toolAnimation(tool: string, activity: string | null) {
  if (tool === 'run_command') {
    return activity === 'read' || activity === 'write' || activity === 'search' ? activity : 'command';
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

export function useAstaActivity(snapshot: () => AstaSnapshot | null) {
  const displayed = shallowRef<AstaActivity | null>(null);
  let source: EventSource | undefined;
  let connected = false;
  let taskId: string | null = null;
  let incomingState: AstaActivity['state'] | null = null;
  let hold: ReturnType<typeof setTimeout> | undefined;

  function receive(frame: ActivityFrame) {
    const activity = frame.activity;
    const state = activity?.state ?? null;
    if (frame.task_id === taskId && frame.task_id && displayed.value?.state === 'tool'
      && (state === 'wait' || state === null)) {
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

  watch(snapshot, value => {
    if (connected) return;
    receive({ task_id: value?.task_id ?? null, activity: value?.activity ?? null });
  }, { immediate: true });

  onMounted(() => {
    source = new EventSource('/api/asta/activity');
    source.onmessage = (event: MessageEvent<string>) => {
      const frame = JSON.parse(event.data) as ActivityFrame;
      connected = true;
      receive(frame);
    };
    source.onerror = () => { connected = false; };
  });
  onBeforeUnmount(() => {
    clearTimeout(hold);
    source?.close();
  });

  const animation = computed(() => {
    const activity = displayed.value;
    if (!activity) return 'idle';
    return activity.state === 'tool' ? toolAnimation(activity.tool, activity.activity) : activity.state;
  });
  const label = computed(() => {
    const activity = displayed.value;
    if (!activity) return '';
    if (activity.state === 'tool' && activity.intent) return activity.intent;
    return t(`asta.activity.${animation.value}`);
  });
  return { animation, label };
}
