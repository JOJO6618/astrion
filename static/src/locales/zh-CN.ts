// zh-CN 聚合器（源语言，MessageSchema 的类型来源）
// 新增命名空间：在 zh-CN/ 与 en-US/ 下各建同名文件后，在此与 en-US.ts 同步注册。
import common from './zh-CN/common';
import schedules from './zh-CN/schedules';
import personalization from './zh-CN/personalization';
import settings from './zh-CN/settings';
import chatMode from './zh-CN/chatMode';
import toolResults from './zh-CN/toolResults';
import input from './zh-CN/input';
import tutorial from './zh-CN/tutorial';
import monitor from './zh-CN/monitor';
import workflow from './zh-CN/workflow';
import adminPolicy from './zh-CN/adminPolicy';
import adminApi from './zh-CN/adminApi';
import appMessages from './zh-CN/appMessages';
import appTasks from './zh-CN/appTasks';
import appUi from './zh-CN/appUi';
import appCore from './zh-CN/appCore';
import chat from './zh-CN/chat';
import chatActions from './zh-CN/chatActions';
import computer from './zh-CN/computer';
import quickdock from './zh-CN/quickdock';
import stores from './zh-CN/stores';
import overlay from './zh-CN/overlay';
import shell from './zh-CN/shell';
import sidebar from './zh-CN/sidebar';
import auth from './zh-CN/auth';
import utils from './zh-CN/utils';
import sandbox from './zh-CN/sandbox';
import update from './zh-CN/update';
import commandBlocking from './zh-CN/commandBlocking';
import quickEntry from './zh-CN/quickEntry';
import speech from './zh-CN/speech';
import git from './zh-CN/git';

import goal from './zh-CN/goal';
import usageStats from './zh-CN/usageStats';
import storageStats from './zh-CN/storageStats';
import browser from './zh-CN/browser';
import asta from './zh-CN/asta';
import dream from './zh-CN/dream';

export default {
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
} as const;
