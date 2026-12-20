import {
  beginAuxiliaryStoreRequest,
  invalidateAuxiliaryRequest
} from '../app/methods/auxiliaryOwnership';
import { defineStore } from 'pinia';
import { useConversationStore } from './conversation';
import { workspaceScopedFetch as fetch } from '../app/methods/workspaceRequestScope';

interface TodoTask {
  index: number;
  title: string;
  status: string;
}

interface TodoList {
  instruction?: string;
  tasks?: TodoTask[];
}

interface FileState {
  todoList: TodoList | null;
  /** true = 来自任务期实时事件（播动画）；false = 来自加载/fetch（静态呈现） */
  todoListLive: boolean;
  /** 待办同步序号：fetchTodoList 成功 / setTodoList 调用时 +1。
   *  快捷窗口无过渡窗口通过比较序号识别「新一轮待办已回填」 */
  todoSyncSeq: number;
}

export const useFileStore = defineStore('file', {
  state: (): FileState => ({
    todoList: null,
    todoListLive: false,
    todoSyncSeq: 0
  }),
  actions: {
    async fetchTodoList() {
      const owns = beginAuxiliaryStoreRequest(this, 'todo');
      // /new 等无对话场景：待办是对话级数据，直接清空不发请求。
      // 不带 id 时后端返回工作区级服务 terminal——它可能被 /new 首条消息的
      // 任务污染而持有最近对话的待办，会导致 /new 页面残留老待办。
      const convId = useConversationStore().currentConversationId;
      if (!convId) {
        this.setTodoList(null);
        return;
      }
      try {
        const url = `/api/todo-list?conversation_id=${encodeURIComponent(convId)}`;
        const response = await fetch(url);
        const data = await response.json();
        if (!owns()) return;
        if (data && data.success) {
          // 顺序同 setTodoList：先写 live 标记（REST 拉取一律静态），再写数据
          this.todoListLive = false;
          this.todoList = data.data || null;
          this.todoSyncSeq += 1;
        }
      } catch (error) {
        if (!owns()) return;
        console.error('获取待办列表失败:', error);
      }
    },
    setTodoList(payload: TodoList | null, live = false) {
      invalidateAuxiliaryRequest(this, 'todo');
      // 必须先写 live 标记再写数据：TodoWindow 的 watch 是 flush:'sync'，
      // todoList 一赋值就同步触发并读取 todoListLive；顺序颠倒会让 watch
      // 读到上一次调用残留的旧值，动画路径（划线/圆点弹跳）永远走不到。
      this.todoListLive = live;
      this.todoList = payload;
      this.todoSyncSeq += 1;
    }
  }
});
