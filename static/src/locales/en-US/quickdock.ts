// English mirror of zh-CN/quickdock.ts — keys must stay identical (type-enforced by en-US.ts).
// 规范见 doc/frontend/i18n_spec.md。
export default {
  // —— Window titles ——
  subAgent: 'Sub-agent',
  backgroundCommand: 'Background command',
  agentNamed: 'Sub-agent {id}',
  more: 'More',
  fileWindowTitle: 'Files',
  todoWindowTitle: 'To-dos',
  // Mobile quick dock overlay empty hint (mobile revamp 2026-09-24)
  emptyHint: 'Nothing here yet. Content appears when tasks run or files are created.',

  // —— QuickDock global ⋯ menu ——
  menuForceStop: 'Force stop',
  menuStop: 'Stop',
  menuRevealInManager: 'Reveal in file manager',
  menuCopyPath: 'Copy path',
  killForceStopFailed: 'Failed to force stop',
  stopFailed: 'Failed to stop',
  revealDetectAppsFailed: 'Failed to detect available apps',
  revealNoAppsFound: 'No available apps found',
  revealOpenFileFailed: 'Failed to open file',
  copiedRelativePath: 'Relative path copied',

  // —— Runner detail panel ——
  noProgress: 'No progress yet',
  noOutput: 'No output yet',
  statusIdle: 'Idle',
  statusCompleted: 'Completed',
  statusFailed: 'Failed',
  statusTimeout: 'Timed out',
  statusTerminated: 'Terminated',
  statusEnded: 'Ended',
  contextTokensTitle: 'Context {tokens} tokens',

  // —— Tool timeline ——
  toolReadFile: 'Read file',
  toolSearchFile: 'Search file',
  toolExtractFile: 'Extract file segments',
  toolWriteFile: 'Write file',
  toolAppendFile: 'Append to file',
  toolReadSkill: 'Read skill',
  toolSearchSkills: 'Search skills',
  toolSearch: 'Search web',
  toolExtract: 'Extract webpage',
  toolSaveWebpage: 'Save webpage',
  toolRunCommand: 'Run command',
  toolEditFile: 'Edit file',
  toolReadMedia: 'Read media',
  toolRecallMemory: 'Read memory',
  toolSearchMemory: 'Search memory',
  toolTodoCreate: 'Create todo',
  toolTodoUpdate: 'Update todo',
  toolAskMaster: 'Ask main agent',
  toolAskOther: 'Ask sub-agent',
  toolAnswerOther: 'Answer sub-agent',
  toolSubAgentStatus: 'Check sub-agent status',

  // —— Sub-agent detail panel: context compression notice ——
  contextCompressed: 'Context compressed (round {round})',

  // —— File preview panel ——
  resizeWidthHint: 'Drag to resize width',
  previewTypeUnsupported: 'This file type cannot be previewed',
  loadFailedHttp: 'Failed to load (HTTP {status})',

  // —— Preview panel (PreviewWindow / PreviewPanel) ——
  previewWindowTitle: 'Preview',
  previewRemove: 'Remove from list',
  previewRefresh: 'Refresh preview',
  previewOpenExternal: 'Open in external browser',

  // —— Workflow window ——
  reviewing: 'Reviewing',
  roundsLabel: 'Round {n}',
  workflowEndRow: 'Complete',

  // —— Effort slider ——
  swarm: 'Swarm',
  ultraPullEnter: 'Pull down to enter Swarm',
  ultraReleaseEnter: 'Release to Swarm',
  ultraPullExit: 'Pull down to exit Swarm',
  ultraReleaseExit: 'Release to exit Swarm',
  effortTitle: 'Reasoning effort',
  effortDefault: 'Default',
  effortNone: 'None',
  effortThinking: 'On',
  effortMoreEfficient: 'More efficient',
  effortMoreIntelligent: 'Smarter',

  // —— File-at reference menu ——
  atMenuAria: 'File reference',
  atMenuPicker: 'Select in file manager',
  atMenuPickerDesc: 'Choose a local file',
  atMenuNoMatch: 'No matching files',
  atMenuSearching: 'Searching...',

  // —— Quick menu ——
  uploading: 'Uploading...',
  uploadFile: 'Attach file',
  conversationReview: 'Review conversation',
  sendImage: 'Send image',
  sendVideo: 'Send video',
  tools: 'Tools',
  goalMode: 'Goal mode',
  browserTools: 'Browser',
  browserPending: 'Applies after this turn',
  goalDone: 'Done',
  goalArmed: 'Ready',
  settingsMenu: 'Settings',
  toolSettingsSyncing: 'Syncing tool settings...',
  noControllableTools: 'No controllable tools',
  toolLocked: 'Locked',
  realtimeTerminal: 'Live terminal',
  usageStats: 'Usage stats',
  compressing: 'Compressing...',
  compressConversation: 'Compress conversation',
  approvalPanel: 'Approval panel',
  pathAuthorization: 'Path authorization',
  commandBlocking: 'Command blocking'
} as const;
