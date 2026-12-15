// quickdock 文案包（第二波迁移新增命名空间，组G：快捷窗口/运行详情 + input 快速菜单族）
// 规范见 doc/frontend/i18n_spec.md。zh-CN 与 en-US 的 key 结构必须完全一致（tsc 强校验）。
//
// TODO(common): 候选公共词（语义通用、可能在多个命名空间复用，由主任务归并到 common）：
//   - more「更多」（chat 已有同义候选）
//   - default「默认」/ settings「设置」
//   - uploading「上传中...」/ compressing「压缩中...」/ searching「搜索中...」（进行中状态族）
//   - reviewing「审核中」/ enable「启用」/ disable「禁用」
//   - subAgent「子智能体」（与 chat.subAgentName 语义重复，待归并去重）
export default {
  // —— 窗口标题 ——
  subAgent: '子智能体',
  backgroundCommand: '后台指令',
  agentNamed: '子智能体 {id}',
  more: '更多',
  fileWindowTitle: '文件',
  todoWindowTitle: '待办事项',
  // 移动端快捷窗口悬浮层空态提示（2026-09-24 移动端改造）
  emptyHint: '暂无内容，运行任务或产生文件后会显示在这里',

  // —— QuickDock 全局 ⋯ 菜单 ——
  menuForceStop: '强制关闭',
  menuStop: '停止',
  menuRevealInManager: '在文件管理器中打开',
  menuCopyPath: '复制路径',
  killForceStopFailed: '强制关闭失败',
  stopFailed: '停止失败',
  revealDetectAppsFailed: '检测可用应用失败',
  revealNoAppsFound: '未找到可用应用',
  revealOpenFileFailed: '打开文件失败',
  copiedRelativePath: '已复制相对路径',

  // —— 运行详情面板（RunnerDetailPanel） ——
  noProgress: '暂无进度',
  noOutput: '暂无输出',
  statusIdle: '空闲',
  statusCompleted: '已完成',
  statusFailed: '已失败',
  statusTimeout: '已超时',
  statusTerminated: '已终止',
  statusEnded: '已结束',
  contextTokensTitle: '上下文 {tokens} tokens',

  // —— 工具时间线（动作 + 关键参数，见 subAgentToolText.ts） ——
  toolReadFile: '读取文件',
  toolSearchFile: '搜索文件',
  toolExtractFile: '提取文件片段',
  toolWriteFile: '写入文件',
  toolAppendFile: '追加文件',
  toolReadSkill: '读取技能',
  toolSearchSkills: '检索技能',
  toolSearch: '搜索网页',
  toolExtract: '提取网页',
  toolSaveWebpage: '保存网页',
  toolRunCommand: '运行指令',
  toolEditFile: '编辑文件',
  toolReadMedia: '读取媒体',
  toolRecallMemory: '读取记忆',
  toolSearchMemory: '搜索记忆',
  toolTodoCreate: '创建待办',
  toolTodoUpdate: '更新待办',
  toolAskMaster: '询问主智能体',
  toolAskOther: '询问子智能体',
  toolAnswerOther: '回答子智能体',
  toolSubAgentStatus: '查询子智能体状态',

  // —— 子智能体详情面板：上下文压缩提示 ——
  contextCompressed: '上下文已压缩（第 {round} 轮）',

  // —— 文件预览面板（FilePreviewPanel） ——
  resizeWidthHint: '拖拽调整宽度',
  previewTypeUnsupported: '该文件类型不支持预览',
  loadFailedHttp: '加载失败（HTTP {status}）',

  // —— 预览面板（PreviewWindow / PreviewPanel） ——
  previewWindowTitle: '预览',
  previewRemove: '从列表移除',
  previewRefresh: '刷新预览',
  previewOpenExternal: '在外部浏览器打开',

  // —— 工作流窗口（WorkflowWindow） ——
  reviewing: '审核中',
  roundsLabel: '{n} 轮',
  workflowEndRow: '结束',

  // —— 推理强度滑块（EffortSlider） ——
  swarm: 'Swarm',
  ultraPullEnter: '下拉进入 Swarm',
  ultraReleaseEnter: '松手进入 Swarm',
  ultraPullExit: '下拉退出 Swarm',
  ultraReleaseExit: '松手退出 Swarm',
  effortTitle: '推理强度',
  effortDefault: '默认',
  effortNone: '无',
  effortThinking: '思考',
  effortMoreEfficient: '更高效',
  effortMoreIntelligent: '更智能',

  // —— 文件引用菜单（FileAtMenu） ——
  atMenuAria: '文件引用',
  atMenuPicker: '在文件管理器中选中',
  atMenuPickerDesc: '选择本地文件',
  atMenuNoMatch: '没有匹配的文件',
  atMenuSearching: '搜索中...',

  // —— 快速菜单（QuickMenu） ——
  uploading: '上传中...',
  uploadFile: '附加文件',
  conversationReview: '对话回顾',
  sendImage: '发送图片',
  sendVideo: '发送视频',
  tools: '工具',
  goalMode: '目标模式',
  browserTools: '浏览器',
  browserPending: '本轮结束后生效',
  goalDone: '完成',
  goalArmed: '已就绪',
  settingsMenu: '设置',
  toolSettingsSyncing: '正在同步工具状态...',
  noControllableTools: '暂无可控工具',
  toolLocked: '已锁定',
  realtimeTerminal: '实时终端',
  usageStats: '用量统计',
  compressing: '压缩中...',
  compressConversation: '压缩对话',
  approvalPanel: '审批面板',
  pathAuthorization: '路径授权',
  commandBlocking: '指令拦截'
} as const;
