<template>
  <div class="wf-shell">
    <WorkflowEditorView
      v-if="view === 'editor' && currentWorkflow"
      :workflow="currentWorkflow"
      @back="backToLibrary"
      @save="onSaved"
    />
    <WorkflowLibraryView
      v-else-if="view === 'library' && listLoaded"
      :workflows="workflows"
      @open="openEditor"
      @create="createWorkflow"
      @duplicate="duplicateWorkflow"
      @delete="deleteWorkflowByName"
      @exit="exitDemo"
    />
    <div v-else class="wf-shell__loading">{{ $t('common.loading') }}</div>
  </div>
</template>

<script setup lang="ts">
import { browserLocation } from '@/utils/browserLocation';
import { computed, onMounted, ref } from 'vue';
import { t } from '@/locales';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { useUiStore } from '@/stores/ui';
import WorkflowLibraryView from './WorkflowLibraryView.vue';
import WorkflowEditorView from './WorkflowEditorView.vue';
import { createEmptyWorkflow, type WorkflowDef } from './workflowModel';
import {
  deleteWorkflow,
  listWorkflows,
  loadWorkflow,
  saveWorkflow,
  type WorkflowListItem
} from './api';

/**
 * 工作流编辑器外壳：全屏覆盖层，在工作流库 / 编辑器间切换。
 * 数据通过 /api/workflows 落盘（WORKFLOW.md），列表页只持元信息，
 * 进入编辑器时按需加载完整定义。
 * 导航通过本地状态 + history.replaceState 同步地址栏，不触发整页刷新。
 */

const props = defineProps<{
  routePath: string;
}>();

// 路由解析：'workflows' → 库；'workflow/<name>' 或 'workflow/<name>/edit' → 编辑器
function parseEditingName(path: string): string {
  if (!path.startsWith('workflow/')) return '';
  const rest = path.slice('workflow/'.length).replace(/\/+$/, '');
  return rest.endsWith('/edit') ? rest.slice(0, -'/edit'.length) : rest;
}

const workflows = ref<WorkflowListItem[]>([]);
const listLoaded = ref(false);
const editingName = ref(parseEditingName(props.routePath));
const currentWorkflow = ref<WorkflowDef | null>(null);
const ui = useUiStore();

const view = computed<'library' | 'editor'>(() => (editingName.value ? 'editor' : 'library'));

function showError(err: unknown, fallback: string) {
  ui.pushToast({ type: 'error', message: err instanceof Error ? err.message : fallback });
}

async function refreshList() {
  try {
    workflows.value = await listWorkflows();
  } catch (err) {
    showError(err, t('workflow.loadListFailed'));
  } finally {
    listLoaded.value = true;
  }
}

async function openEditor(name: string) {
  try {
    currentWorkflow.value = await loadWorkflow(name);
    editingName.value = name;
    history.replaceState({}, '', `/workflow/${name}`);
  } catch (err) {
    showError(err, t('workflow.loadFailed'));
  }
}

function backToLibrary() {
  editingName.value = '';
  currentWorkflow.value = null;
  history.replaceState({}, '', '/workflows');
  void refreshList();
}

function uniqueName(base: string): string {
  const existing = new Set(workflows.value.map((w) => w.name));
  if (!existing.has(base)) return base;
  let n = 2;
  while (existing.has(`${base}-${n}`)) n += 1;
  return `${base}-${n}`;
}

async function createWorkflow() {
  const def = createEmptyWorkflow(uniqueName(`new-workflow-${Date.now().toString(36)}`));
  try {
    await saveWorkflow(def);
    await refreshList();
    await openEditor(def.name);
  } catch (err) {
    showError(err, t('workflow.createFailed'));
  }
}

async function duplicateWorkflow(name: string) {
  try {
    const source = await loadWorkflow(name);
    const copy: WorkflowDef = JSON.parse(JSON.stringify(source));
    copy.name = uniqueName(`${name}-copy`);
    copy.source = 'user';
    await saveWorkflow(copy);
    await refreshList();
  } catch (err) {
    showError(err, t('workflow.duplicateFailed'));
  }
}

async function deleteWorkflowByName(name: string) {
  try {
    await deleteWorkflow(name);
    if (editingName.value === name) {
      backToLibrary();
      return;
    }
    await refreshList();
  } catch (err) {
    showError(err, t('workflow.deleteFailed'));
  }
}

async function onSaved(wf: WorkflowDef) {
  // 改名 = 另存新名 + 删除旧文件（内置示例不可删，降级为保留原件）
  if (wf.name !== editingName.value) {
    const oldName = editingName.value;
    editingName.value = wf.name;
    history.replaceState({}, '', `/workflow/${wf.name}`);
    try {
      await deleteWorkflow(oldName);
    } catch {
      // 旧文件删除失败（如内置示例）不阻断保存结果
    }
  }
  void refreshList();
}

function exitDemo() {
  const tabs = useConversationTabsStore();
  if (tabs.enabled) {
    void tabs.leavePage().catch((error) => showError(error, t('workflow.loadFailed')));
    return;
  }
  browserLocation.assign('/new');
}

onMounted(async () => {
  await refreshList();
  // 直接以 /workflow/<name> 进入时加载目标工作流；失败退回库页
  if (editingName.value) {
    try {
      currentWorkflow.value = await loadWorkflow(editingName.value);
    } catch (err) {
      showError(err, t('workflow.loadFailed'));
      backToLibrary();
    }
  }
});
</script>

<style scoped lang="scss">
.wf-shell {
  position: fixed;
  inset: 0;
  z-index: 200;
  background: var(--surface-base);
  display: flex;
  flex-direction: column;

  &__loading {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    font-size: 13px;
  }
}
</style>
