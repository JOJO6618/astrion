<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import SlashMenuList from '@/components/input/SlashMenuList.vue';
import { slashToken, type SlashToken } from '@/components/input/slashToken';
import { astaApi, useAstaStore, type AstaSkill, type AstaWorkspace } from '@/stores/asta';
import { nativeBrowserAvailable, useNativeBrowserStore } from '@/stores/nativeBrowser';
import { usePersonalizationStore } from '@/stores/personalization';
import { useUiStore } from '@/stores/ui';
import { t } from '@/locales';

type Mode = 'root' | 'skills' | 'workspaces' | 'tasks' | 'theme';
type Command = {
  id: string;
  label: string;
  description: string;
  disabled?: boolean;
  mode?: Mode;
  run?: () => void;
};
type Task = {
  id: string;
  title: string;
  workspace: string;
  workspace_id: string;
  conversation_id: string;
  created_at: number;
  status: 'running' | 'question' | 'approval' | 'stopping';
};
const props = defineProps<{ editor?: HTMLTextAreaElement }>();
const emit = defineEmits<{
  pick: [type: string];
  panel: [name: 'appearance' | 'context' | 'clear'];
  navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }];
}>();
const asta = useAstaStore();
const ui = useUiStore();
const personal = usePersonalizationStore();
const browser = useNativeBrowserStore();
const token = ref<SlashToken | null>(null);
const mode = ref<Mode>('root');
const active = ref(0);
const view = ref<InstanceType<typeof SlashMenuList>>();
const highlight = ref<{ top?: string; display?: string }>({});
const loading = ref(false);
const failure = ref('');
const skills = ref<AstaSkill[]>([]);
const workspaces = ref<AstaWorkspace[]>([]);
const tasks = ref<Task[]>([]);
const requesting = ref(false);
let disposed = false;
let parentIndex = 0;
let autoSkills = false;
let observedCompression: number | undefined;
const route = (path: string) => () => emit('navigate', { route: path });

async function compress() {
  const owner = asta.snapshot?.conversation_id;
  if (!owner || requesting.value || asta.snapshot?.compression_pending) return;
  requesting.value = true;
  observedCompression = asta.snapshot?.compression_index ?? 0;
  try {
    await astaApi('/compress', {
      method: 'POST',
      body: JSON.stringify({ conversation_id: owner })
    });
    if (disposed || owner !== asta.snapshot?.conversation_id) return;
    ui.pushToast({
      message: t(asta.snapshot.running ? 'asta.slash.queued' : 'asta.slash.compressing')
    });
    await asta.load();
  } catch (error) {
    observedCompression = undefined;
    if (!disposed && owner === asta.snapshot?.conversation_id)
      ui.pushToast({ type: 'error', message: (error as Error).message });
  } finally {
    requesting.value = false;
  }
}
watch(
  () => asta.snapshot?.compression_index,
  (value) => {
    if (observedCompression !== undefined && value !== undefined && value > observedCompression) {
      observedCompression = undefined;
      ui.pushToast({ type: 'success', message: t('asta.slash.compressed') });
    }
  }
);
watch(
  () => [asta.snapshot?.context_reset_at, asta.snapshot?.error, asta.resetBusy] as const,
  ([reset, error, resetting], [priorReset]) => {
    if (reset !== priorReset || error || resetting) observedCompression = undefined;
    if (resetting) close();
  }
);
const root = computed<Command[]>(() => {
  const busy = requesting.value || asta.snapshot?.compression_pending;
  const empty = !asta.snapshot?.running && !asta.snapshot?.context_tokens;
  const commands: Command[] = [
    {
      id: 'dispatch',
      label: t('asta.slash.dispatch'),
      description: t('asta.slash.dispatchDesc'),
      mode: 'workspaces'
    },
    {
      id: 'tasks',
      label: t('asta.slash.tasks'),
      description: t('asta.slash.tasksDesc'),
      mode: 'tasks'
    },
    {
      id: 'skills',
      label: t('input.selectAgentSkill'),
      description: t('input.selectAgentSkillDesc'),
      mode: 'skills'
    },
    {
      id: 'upload',
      label: t('input.uploadFile'),
      description: t('input.selectFileDesc'),
      disabled: asta.uploading,
      run: () => emit('pick', 'files')
    },
    {
      id: 'image',
      label: t('input.sendImage'),
      description: t('input.sendImageDesc'),
      disabled: asta.uploading,
      run: () => emit('pick', 'images')
    },
    {
      id: 'video',
      label: t('input.sendVideo'),
      description: t('input.sendVideoDesc'),
      disabled: asta.uploading,
      run: () => emit('pick', 'videos')
    },
    {
      id: 'compress',
      label: t('input.compressConversation'),
      description: t(
        busy ? 'input.compressingDesc' : empty ? 'asta.slash.noContext' : 'input.compressDesc'
      ),
      disabled: busy || empty,
      run: compress
    },
    {
      id: 'tokens context',
      label: t('asta.contextUsage'),
      description: t('asta.slash.contextDesc'),
      run: () => emit('panel', 'context')
    },
    {
      id: 'schedules',
      label: t('asta.scheduleTitle'),
      description: t('asta.slash.scheduleDesc'),
      run: route('/schedules')
    },
    {
      id: 'appearance',
      label: t('asta.appearance'),
      description: t('asta.editAvatar'),
      run: () => emit('panel', 'appearance')
    },
    {
      id: 'settings',
      label: t('asta.slash.settings'),
      description: t('asta.personalizationSubtitle'),
      run: route('/settings/asta')
    },
    {
      id: 'personalization',
      label: t('input.personalSettings'),
      description: t('input.personalSettingsDesc'),
      run: route('/settings/general?focus=personalization')
    },
    {
      id: 'theme',
      label: t('input.switchTheme'),
      description: t('input.switchThemeDesc'),
      mode: 'theme'
    }
  ];
  if (nativeBrowserAvailable())
    commands.push({
      id: 'browser',
      label: t('asta.browser'),
      description: t('asta.slash.browserDesc'),
      run: () => {
        browser.open = true;
      }
    });
  commands.push({
    id: 'clear',
    label: t('asta.clearContext'),
    description: t('asta.clearContextConfirm'),
    disabled: asta.saving,
    run: () => emit('panel', 'clear')
  });
  return commands;
});

const entries = computed<Command[]>(() => {
  switch (mode.value) {
    case 'workspaces':
      return workspaces.value.map(({ id, name, path }) => ({
        id,
        label: name,
        description: path,
        run: () => {
          asta.draft.dispatch = { id, name };
        }
      }));
    case 'skills':
      return skills.value.map(({ name, path, description }) => ({
        id: path,
        label: name,
        description,
        run: () => {
          if (asta.draft.skills.some((item) => item.path === path)) return;
          if (asta.draft.skills.length >= 10) {
            ui.pushToast({ type: 'warning', message: t('asta.slash.skillLimit') });
            return;
          }
          asta.draft.skills.push({ name, path });
        }
      }));
    case 'tasks':
      return tasks.value.map((task) => {
        const seconds = Math.max(0, Math.floor(Date.now() / 1000 - task.created_at));
        const time =
          seconds < 60
            ? t('asta.slash.seconds', { n: seconds })
            : t('asta.slash.minutes', { n: Math.floor(seconds / 60) });
        const status = t(
          task.status === 'running' ? 'asta.task_running' : `asta.slash.${task.status}`
        );
        return {
          id: task.id,
          label: task.title,
          description: t('asta.slash.taskLine', { workspace: task.workspace, time, status }),
          run: () =>
            emit('navigate', {
              workspaceId: task.workspace_id,
              conversationId: task.conversation_id
            })
        };
      });
    case 'theme':
      return (['classic', 'light', 'dark'] as const).map((theme) => {
        const key = `input.theme${theme[0].toUpperCase()}${theme.slice(1)}`;
        return {
          id: theme,
          label: t(key),
          description: t(`${key}Desc`),
          run: () => {
            personal.applyTheme(theme);
            personal.updateField({ key: 'theme', value: theme });
            void personal.flushAutoSave();
          }
        };
      });
    default:
      return root.value;
  }
});
const items = computed(() => {
  const query = token.value?.query.toLowerCase();
  return query
    ? entries.value.filter((item) =>
        `${item.id} ${item.label} ${item.description}`.toLowerCase().includes(query)
      )
    : entries.value;
});
const emptyText = computed(() => {
  if (failure.value) return failure.value;
  if (loading.value) return t('asta.loading');
  if (entries.value.length) return t('input.commandEmpty');
  if (mode.value === 'tasks') return t('asta.slash.emptyTasks');
  if (mode.value === 'workspaces') return t('asta.slash.emptyWorkspaces');
  return t('input.skillsEmpty');
});
const label = computed(
  () => root.value.find((entry) => entry.mode === mode.value)?.label || t('input.slashRootAria')
);

watch(
  mode,
  (current, _, cleanup) => {
    skills.value = [];
    workspaces.value = [];
    tasks.value = [];
    loading.value = false;
    failure.value = '';
    if (current === 'root' || current === 'theme') return;
    const controller = new AbortController();
    const { signal } = controller;
    const owner = asta.snapshot?.conversation_id;
    let timer: ReturnType<typeof setTimeout> | undefined;
    cleanup(() => {
      controller.abort();
      clearTimeout(timer);
    });
    async function load() {
      if (signal.aborted || owner !== asta.snapshot?.conversation_id) return;
      try {
        const result = await astaApi(`/${current}`, { signal });
        if (signal.aborted || owner !== asta.snapshot?.conversation_id) return;
        failure.value = '';
        if (current === 'skills') skills.value = result.skills;
        if (current === 'workspaces') workspaces.value = result.workspaces;
        if (current === 'tasks' && result.conversation_id === owner) {
          const selected = items.value[active.value]?.id;
          tasks.value = result.tasks;
          active.value = Math.max(
            0,
            items.value.findIndex((item) => item.id === selected)
          );
        }
      } catch (error) {
        if (signal.aborted || owner !== asta.snapshot?.conversation_id) return;
        failure.value = (error as Error).message;
        tasks.value = [];
      } finally {
        if (!signal.aborted && owner === asta.snapshot?.conversation_id) {
          loading.value = false;
          if (current === 'tasks') timer = setTimeout(load, 2500);
        }
      }
    }
    loading.value = true;
    void load();
  },
  { flush: 'sync' }
);

function position() {
  const list = view.value?.list;
  const row = list?.children[active.value] as HTMLElement | undefined;
  if (!list || !row || !items.value.length) {
    highlight.value = { display: 'none' };
    return;
  }
  if (
    row.offsetTop < list.scrollTop ||
    row.offsetTop + row.offsetHeight > list.scrollTop + list.clientHeight
  ) {
    list.scrollTop = row.offsetTop - (list.clientHeight - row.offsetHeight) / 2;
  }
  highlight.value = { top: `${row.offsetTop - list.scrollTop}px` };
}
watch([active, mode, () => token.value?.query, () => items.value.length], position, {
  flush: 'post'
});
function onScroll() {
  const list = view.value?.list;
  const row = list?.children[active.value] as HTMLElement | undefined;
  if (!list || !row || highlight.value.top !== `${row.offsetTop - list.scrollTop}px`)
    highlight.value = { display: 'none' };
}
function close() {
  token.value = null;
  mode.value = 'root';
  active.value = 0;
  autoSkills = false;
}
function refresh() {
  const el = props.editor;
  if (!el || el.selectionStart !== el.selectionEnd || asta.resetBusy) return close();
  const match = slashToken(el.value.slice(0, el.selectionStart));
  if (!match) return close();
  if (match.start !== token.value?.start) close();
  if (match.doubleSlash && mode.value === 'root') {
    mode.value = 'skills';
    autoSkills = true;
    parentIndex = root.value.findIndex((item) => item.mode === 'skills');
  } else if (!match.doubleSlash && autoSkills) {
    mode.value = 'root';
    autoSkills = false;
  }
  token.value = match;
  active.value = 0;
}
function replaceToken(replacement: string) {
  const el = props.editor;
  const current = token.value;
  if (
    !el ||
    !current ||
    el.selectionStart !== current.end ||
    el.selectionEnd !== current.end ||
    el.value !== asta.draft.text
  ) {
    close();
    return false;
  }
  el.setRangeText(replacement, current.start, current.end, 'end');
  asta.draft.text = el.value;
  token.value = replacement ? slashToken(el.value.slice(0, el.selectionStart)) : null;
  return true;
}
function select(index: number) {
  const item = items.value[index];
  if (!item || item.disabled || !token.value) return;
  if (item.mode) {
    if (!replaceToken('/')) return;
    parentIndex = root.value.indexOf(item);
    mode.value = item.mode;
    active.value = 0;
    asta.saveDraft();
    return;
  }
  if (!replaceToken('')) return;
  const selectingTag = mode.value === 'workspaces' || mode.value === 'skills';
  close();
  // Store the edited draft before navigation can unload this page.
  if (selectingTag) item.run?.();
  asta.saveDraft();
  if (!selectingTag) item.run?.();
}
function keydown(event: KeyboardEvent) {
  if (!token.value || event.isComposing) return false;
  if (event.key === 'Tab') {
    close();
    return false;
  }
  if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
    const count = items.value.length;
    if (count) active.value = (active.value + (event.key === 'ArrowDown' ? 1 : -1) + count) % count;
    void nextTick(position);
  } else if (event.key === 'Enter' && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
    select(active.value);
  } else if (event.key === 'Escape') {
    if (mode.value === 'root') close();
    else if (replaceToken('/')) {
      mode.value = 'root';
      autoSkills = false;
      active.value = Math.max(0, parentIndex);
      asta.saveDraft();
    }
  } else return false;
  event.preventDefault();
  event.stopPropagation();
  return true;
}
onBeforeUnmount(() => {
  disposed = true;
});
defineExpose({ refresh, keydown, close, open: computed(() => !!token.value) });
</script>

<template>
  <Transition name="skill-slash-menu-motion">
    <SlashMenuList
      v-if="token"
      :key="mode"
      ref="view"
      class="asta-slash"
      :items="items"
      :active="active"
      :highlight="highlight"
      :label="label"
      :empty="emptyText"
      @scroll="onScroll"
      @select="select"
    />
  </Transition>
</template>
