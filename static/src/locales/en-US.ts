// en-US 聚合器（zh-CN 的镜像）
// DeepString<typeof zhCN> 强制 key 结构与 zh-CN 完全一致：en-US 缺 key / 多 key 都会 tsc 报错。
import type zhCN from './zh-CN';
import common from './en-US/common';
import schedules from './en-US/schedules';
import personalization from './en-US/personalization';
import settings from './en-US/settings';
import chatMode from './en-US/chatMode';
import toolResults from './en-US/toolResults';
import input from './en-US/input';
import tutorial from './en-US/tutorial';
import monitor from './en-US/monitor';
import workflow from './en-US/workflow';
import adminPolicy from './en-US/adminPolicy';
import adminApi from './en-US/adminApi';
import appMessages from './en-US/appMessages';
import appTasks from './en-US/appTasks';
import appUi from './en-US/appUi';
import appCore from './en-US/appCore';
import chat from './en-US/chat';
import chatActions from './en-US/chatActions';
import computer from './en-US/computer';
import quickdock from './en-US/quickdock';
import stores from './en-US/stores';
import overlay from './en-US/overlay';
import shell from './en-US/shell';
import sidebar from './en-US/sidebar';
import auth from './en-US/auth';
import utils from './en-US/utils';
import sandbox from './en-US/sandbox';
import update from './en-US/update';
import commandBlocking from './en-US/commandBlocking';
import quickEntry from './en-US/quickEntry';
import speech from './en-US/speech';
import git from './en-US/git';

import goal from './en-US/goal';
import usageStats from './en-US/usageStats';
import storageStats from './en-US/storageStats';
import browser from './en-US/browser';
import asta from './en-US/asta';
import dream from './en-US/dream';

type DeepString<T> = { [K in keyof T]: T[K] extends string ? string : DeepString<T[K]> };

const enUS: DeepString<typeof zhCN> = {
  asta,
  dream,
  browser,
  goal,
  usageStats,
  storageStats,
  git,
  quickEntry,
  speech,
  common,
  personalization,
  settings,
  chatMode,
  toolResults,
  input,
  tutorial,
  monitor,
  workflow,
  adminPolicy,
  adminApi,
  appMessages,
  schedules,
  appTasks,
  appUi,
  appCore,
  chat,
  chatActions,
  computer,
  quickdock,
  stores,
  overlay,
  shell,
  sidebar,
  auth,
  utils,
  sandbox,
  update,
  commandBlocking
};

export default enUS;
