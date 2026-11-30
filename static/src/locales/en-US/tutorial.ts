// Locale namespace: tutorial (en-US mirror, keys must match zh-CN/tutorial.ts exactly).
export default {
  // Welcome
  welcomeTitle: 'Welcome to Astrion',
  welcomeDesc: "Let's take 2-3 minutes to explore the core features.",

  // Sidebar (desktop)
  sidebarConversationsOpenTitle: 'Expand conversation history',
  sidebarConversationsOpenDesc: 'The next step will auto-expand the conversation history.',
  sidebarConversationsCloseTitle: 'Collapse conversation history',
  sidebarConversationsCloseDesc: 'The next step will auto-collapse the conversation history panel.',
  newChatTitle: 'Start a new chat',
  sidebarNewChatDesc: 'The next step will start and open a new chat.',
  sidebarWorkspaceToggleTitle: 'Workspace toggle',
  sidebarWorkspaceToggleDesc: 'Show or hide the left workspace panel.',
  sidebarMonitorToggleTitle: 'Virtual monitor',
  sidebarMonitorToggleDesc: 'Switch to the virtual monitor view.',
  workspacePanelSwitchTitle: 'Workspace panel switcher',
  workspacePanelSwitchDesc: 'The next step will open the panel switcher menu.',
  workspacePanelOptionsTitle: 'Quad panel',
  workspacePanelOptionsDesc:
    'Switch between Files, To-dos, Sub-agents, and Background Commands here.',
  workspaceModeIndicatorTitle: 'Thinking mode',
  workspaceModeIndicatorDesc: 'Click to toggle Quick / Thinking.',
  workspaceConnectionIndicatorTitle: 'Connection indicator',
  workspaceConnectionIndicatorDesc:
    'Green means connected; red means disconnected from the backend.',
  headerModelSelectorTitle: 'Model & reasoning effort',
  headerModelSelectorDesc: 'The next step will open the model and reasoning effort popup.',
  modelListTitle: 'Model list',
  headerModelOptionsDesc: 'Here are the available models.',
  headerRunmodeOptionsTitle: 'Reasoning effort',
  headerRunmodeOptionsDesc:
    'Drag to set reasoning effort; None on the far left skips thinking for faster replies.',
  headerMenuCloseTitle: 'Close model menu',
  headerMenuCloseDesc: 'The next step will click outside to close the menu.',

  // Sidebar (mobile)
  openMenuTitle: 'Open the menu',
  mobileMenuOpenConversationDesc: 'The next step will open the top-left menu.',
  mobileMenuConversationTitle: 'Conversation history',
  mobileMenuConversationDesc: 'The next step will open the conversation history.',
  mobileConversationCloseTitle: 'Close conversation history',
  mobileConversationCloseDesc: 'The next step will close the conversation history panel.',
  openMenuAgainTitle: 'Open the menu again',
  mobileMenuOpenWorkspaceDesc: 'The next step will open the menu.',
  mobileMenuWorkspaceTitle: 'Workspace files',
  mobileMenuWorkspaceDesc: 'The next step will open the workspace files.',
  mobileWorkspacePanelSwitchDesc: 'The next step will open the switcher popup.',
  mobileWorkspacePanelOptionsTitle: 'Switcher options',
  mobileWorkspacePanelOptionsDesc:
    'Switch between Files, To-dos, Sub-agents, and Background Commands here.',
  mobileWorkspaceCloseTitle: 'Close workspace files',
  mobileWorkspaceCloseDesc: 'The next step will close the workspace files panel.',
  mobileMenuOpenNewchatDesc: 'The next step will open the menu.',
  mobileMenuNewChatDesc: 'The next step will start a new chat.',
  mobileModelSelectorOpenTitle: 'Model & reasoning effort',
  mobileModelSelectorOpenDesc:
    'The next step will open the mobile model and reasoning effort picker.',
  mobileModelOptionsDesc: 'Here are the available models on mobile.',
  mobileRunmodeOptionsTitle: 'Reasoning effort',
  mobileRunmodeOptionsDesc:
    'Drag to set reasoning effort; None on the far left skips thinking for faster replies.',
  mobileModelSelectorCloseTitle: 'Close the picker',
  mobileModelSelectorCloseDesc: 'The next step will click outside to close the menu.',

  // Quick menu
  openQuickMenuTitle: 'Open the + menu',
  openQuickMenuDesc: 'The quick menu will open for you.',
  quickUploadTitle: 'Upload files',
  quickUploadDesc: 'Upload local files to the current workspace.',
  quickReviewTitle: 'Conversation review',
  quickReviewDesc: 'Review and compress the context.',
  quickSendImageTitle: 'Send an image',
  quickSendImageDesc: 'Send images to the AI for analysis when the model supports it.',
  quickSendVideoTitle: 'Send a video',
  quickSendVideoDesc: 'Send videos to the AI for analysis when the model supports it.',
  quickToolDisableTitle: 'Tools',
  quickToolDisableDesc: 'Temporarily disable tool categories to control model behavior.',
  quickSettingsTitle: 'Settings menu',
  quickSettingsDesc: 'Quick access to frequently used features.',
  openSettingsSubmenuTitle: 'Open the settings submenu',
  openSettingsSubmenuDesc: 'The next step will expand the settings submenu.',
  openTokenPanelTitle: 'Open usage stats',
  openTokenPanelDesc: 'The next step will open the usage stats panel.',
  tokenPanelTitle: 'Token stats panel',
  tokenPanelDesc: 'View context, quota, and resource stats here.',
  closeTokenPanelTitle: 'Close stats panel',
  closeTokenPanelDesc: 'The next step will close the stats panel.',

  // Done
  doneTitle: 'Tour complete!',
  doneDesc: 'You’ve explored the main features.'
} as const;
