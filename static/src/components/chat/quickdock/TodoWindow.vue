<template>
  <section v-if="visible" class="qd-window" :class="{ 'qd-window-enter': windowEntering }">
    <header class="qd-window__header">
      <svg class="qd-window__icon" viewBox="0 0 16 16" fill="none">
        <path
          d="M2 4.5 3.5 6 6 3.5"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <path d="M8.5 5H14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
        <path
          d="M2 11 3.5 12.5 6 10"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
        <path d="M8.5 11.5H14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
      </svg>
      <span class="qd-window__title">{{ $t('quickdock.todoWindowTitle') }}</span>
      <span class="qd-window__counter">{{ doneCount }}/{{ rows.length }}</span>
    </header>
    <ul ref="listRef" class="qd-list">
      <li
        v-for="row in rows"
        :key="row.key"
        class="qd-todo-item"
        :class="{
          'is-done': row.done,
          'just-done': row.justDone,
          'qd-row-enter': row.entering,
          'qd-row-leave': row.leaving
        }"
        :style="rowStyle(row)"
      >
        <span class="qd-todo-dot"></span>
        <span class="qd-todo-text">{{ row.title }}</span>
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onScopeDispose, ref, watch } from 'vue';
import { useFileStore } from '@/stores/file';

/**
 * 待办事项窗口
 * 三组动画（参数与 demo 定稿一致）：
 * 1. 创建/整表替换：旧行逐行向左移出（stagger 45ms + 高度收拢）→ 新行逐行从左向右进入（stagger 60ms）
 * 2. 完成：未完全显示的行先平滑滚动露出 → 横线从左往右划过 + 文字变灰 + 状态点弹跳
 * 3. 清空：移出后隐藏窗口
 */

const ENTER_STAGGER = 60;
const LEAVE_STAGGER = 45;
const LEAVE_DURATION = 260;

interface TodoTask {
  index: number;
  title: string;
  status: string;
}

interface Row {
  key: string;
  title: string;
  done: boolean;
  entering: boolean;
  leaving: boolean;
  justDone: boolean;
  enterDelay: number;
  leaveDelay: number;
}

const fileStore = useFileStore();
const todoList = computed(() => fileStore.todoList);

const rows = ref<Row[]>([]);
const visible = ref(false);
const windowEntering = ref(false);
const listRef = ref<HTMLElement | null>(null);

let leaveTimer: ReturnType<typeof setTimeout> | undefined;
let windowEnterTimer: ReturnType<typeof setTimeout> | undefined;
// 滚动完成后，只允许最新快照更新对应行。
let gen = 0;

onScopeDispose(() => {
  gen += 1;
  clearTimeout(leaveTimer);
  clearTimeout(windowEnterTimer);
});

const doneCount = computed(() => rows.value.filter((r) => r.done).length);

function tasksOf(val: typeof todoList.value | undefined): TodoTask[] {
  return Array.isArray(val?.tasks) ? val.tasks : [];
}

function taskKey(task: TodoTask): string {
  return `${task.index}:${task.title}`;
}

function matchesTaskKeys(tasks: TodoTask[], keys: string[]): boolean {
  return tasks.length === keys.length && tasks.every((task, i) => taskKey(task) === keys[i]);
}

function isDoneStatus(status: string): boolean {
  return status === 'done' || status === 'completed';
}

function rowStyle(row: Row) {
  if (row.entering && row.enterDelay) {
    return { animationDelay: `${row.enterDelay}ms` };
  }
  if (row.leaving && row.leaveDelay) {
    return { animationDelay: `${row.leaveDelay}ms` };
  }
  return undefined;
}

function playLeave() {
  const duration = rows.value.length * LEAVE_STAGGER + LEAVE_DURATION + 20;
  rows.value.forEach((row, i) => {
    row.entering = false;
    row.leaveDelay = i * LEAVE_STAGGER;
    row.leaving = true;
  });
  leaveTimer = setTimeout(() => {
    leaveTimer = undefined;
    // 退场期间可能收到刷新或勾选，结束时按最新快照决定显示哪些行。
    const tasks = tasksOf(todoList.value);
    if (tasks.length) {
      renderEntering(tasks);
    } else {
      renderStatic(tasks);
    }
  }, duration);
}

function renderEntering(tasks: TodoTask[], baseDelay = 0) {
  rows.value = tasks.map((t, i) => ({
    key: taskKey(t),
    title: t.title,
    done: isDoneStatus(t.status),
    entering: true,
    leaving: false,
    justDone: false,
    // baseDelay：空→有场景让窗口进入动画先播完，条目再依次进入（顺序而非同时）
    enterDelay: baseDelay + i * ENTER_STAGGER,
    leaveDelay: 0
  }));
  // 用 setTimeout 而非 animationend：动画事件会冒泡造成干扰
  const total = baseDelay + tasks.length * ENTER_STAGGER + 340 + 30;
  const enteringRows = rows.value;
  setTimeout(() => {
    if (rows.value !== enteringRows) {
      return;
    }
    enteringRows.forEach((row) => {
      row.entering = false;
      row.enterDelay = 0;
    });
  }, total);
}

/** 若目标行未完全显示，先平滑滚动到可见位置 */
function scrollRowIntoView(index: number): Promise<void> {
  return new Promise((resolve) => {
    nextTick(() => {
      const listEl = listRef.value;
      const li = listEl?.children[index] as HTMLElement | undefined;
      if (!listEl || !li) {
        resolve();
        return;
      }
      const listRect = listEl.getBoundingClientRect();
      const liRect = li.getBoundingClientRect();
      const fullyVisible = liRect.top >= listRect.top && liRect.bottom <= listRect.bottom;
      if (fullyVisible) {
        resolve();
        return;
      }
      let done = false;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const finish = () => {
        if (done) {
          return;
        }
        done = true;
        if (timer) {
          clearTimeout(timer);
        }
        listEl.removeEventListener('scroll', onScroll);
        resolve();
      };
      const onScroll = () => {
        if (timer) {
          clearTimeout(timer);
        }
        timer = setTimeout(finish, 90); // 滚动停止 90ms 后认为到位
      };
      listEl.addEventListener('scroll', onScroll);
      li.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
      timer = setTimeout(finish, 800); // 兜底
    });
  });
}

function renderStatic(tasks: TodoTask[]) {
  clearTimeout(windowEnterTimer);
  windowEntering.value = false;
  visible.value = tasks.length > 0;
  rows.value = tasks.map((t) => ({
    key: taskKey(t),
    title: t.title,
    done: isDoneStatus(t.status),
    entering: false,
    leaving: false,
    justDone: false,
    enterDelay: 0,
    leaveDelay: 0
  }));
}

watch(
  todoList,
  async (newVal, oldVal) => {
    const myGen = ++gen;
    const newTasks = tasksOf(newVal);
    // 重挂时直接呈现快照，挂载后的实时更新才播动画。
    const live = oldVal !== undefined && fileStore.todoListLive;

    if (leaveTimer !== undefined) {
      // 同一列表的静态回填和连续实时更新交给已经排定的退场回调。
      if (live || matchesTaskKeys(newTasks, tasksOf(oldVal).map(taskKey))) {
        return;
      }
      clearTimeout(leaveTimer);
      leaveTimer = undefined;
      renderStatic(newTasks);
      return;
    }

    if (!rows.value.length) {
      if (live && newTasks.length) {
        visible.value = true;
        windowEntering.value = true;
        windowEnterTimer = setTimeout(() => {
          windowEntering.value = false;
        }, 320);
        // 窗口进入动画 0.3s 播完后条目再逐个进入（顺序播放）
        renderEntering(newTasks, 300);
      } else {
        renderStatic(newTasks);
      }
      return;
    }

    // 用实际渲染的行判断能否原地同步勾选状态。
    const renderedKeys = rows.value.map((row) => row.key);
    if (matchesTaskKeys(newTasks, renderedKeys)) {
      // 加载来源：静态同步状态，不播划线动画
      if (!live) {
        newTasks.forEach((t, i) => {
          const row = rows.value[i];
          if (row) {
            row.done = isDoneStatus(t.status);
          }
        });
        return;
      }
      for (let i = 0; i < newTasks.length; i += 1) {
        const row = rows.value[i];
        const done = isDoneStatus(newTasks[i].status);
        if (row.done === done) {
          continue;
        }
        if (done) {
          await scrollRowIntoView(i); // 区域外先滚动露出
          if (myGen !== gen) {
            return;
          }
        }
        row.done = done;
        if (done) {
          row.justDone = true;
          const target = row;
          setTimeout(() => {
            target.justDone = false;
          }, 400);
        }
      }
      return;
    }

    // 整表替换或清空：实时事件先退场，加载来源直接静态呈现。
    if (live) {
      playLeave();
    } else {
      renderStatic(newTasks);
    }
  },
  // immediate 必须存在：窗口随移动端↔桌面端切换卸载重挂时，
  // store 中 todoList 数据未变化不会触发 watch，需要立即按现有数据初始化，
  // 否则窗口会被“吞掉”（与 RunnerWindow/FileWindow 的 immediate: true 对齐）
  { flush: 'sync', immediate: true }
);
</script>
