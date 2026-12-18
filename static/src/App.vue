<template>
  <AppShell :download-file="downloadFile" :download-folder="downloadFolder">
    <!-- 拖拽上传提示层 -->
    <transition name="drag-overlay-fade">
      <div v-if="dragOverActive" class="drag-upload-overlay">
        <div class="drag-upload-content">
          <div class="drag-upload-icon">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
              <polyline points="17 8 12 3 7 8" />
              <line x1="12" y1="3" x2="12" y2="15" />
            </svg>
          </div>
          <div class="drag-upload-text">{{ $t('appCore.dragUploadText') }}</div>
          <div class="drag-upload-hint">{{ $t('appCore.dragUploadHint') }}</div>
        </div>
      </div>
    </transition>

    <ProjectMemoryMigrationDialog />
    <ConversationStorageMigrationDialog
      :check-on-mount="!persistentDesktopSidebar"
      @migrated="refreshAfterConversationMigration"
    />
    <!-- store 驱动的跨路由弹窗：必须挂在路由分支之外，
         否则设置页等独立视图（v-if settingsRoute 等）下组件不渲染，点按钮无反应。 -->
    <SandboxSetupDialog />
    <CommandBlockingDialog />
    <ImageLightbox />
    <SettingsShell v-if="settingsRoute" @close="closeSettingsPage" />
    <AstaShell v-else-if="astaRoute" @navigate="navigateFromAsta" />
    <SchedulesShell v-else-if="schedulesRoute" @close="closeSettingsPage" />
    <GitShell v-else-if="gitRoute" :workspace-id="currentHostWorkspaceId" @close="closeGitPage" />
    <WorkflowDemoShell v-else-if="workflowDemoRoute" :route-path="workflowDemoRoute" />

    <template v-else-if="!isConversationIndependentRoute()">
      <ComputerSurface
        v-if="desktopShell"
        :workspace="currentHostWorkspaceId"
        :conversation="currentConversationId"
        :remote="!!projectGitSummary?.remote"
      />
      <div
        class="main-container"
        :class="{ 'main-container--opening': conversationOpeningVisible }"
      >
        <ConversationSidebar
          v-if="!persistentDesktopSidebar && !isMobileViewport"
          :icon-style="iconStyle"
          :format-time="formatTime"
          :running-tasks="runningWorkspaceTasks"
          :current-task-in-progress="taskInProgress"
          :current-conversation-id="migration.blockedAgent?.id || currentConversationId"
          :current-workspace-id="currentHostWorkspaceId"
          :default-workspace-id="defaultHostWorkspaceId"
          :workspaces="hostWorkspaces"
          :workspace-kind="'workspace'"
          :host-workspace-enabled="true"
          :workspace-busy="hostWorkspaceSwitching || hostWorkspaceManageSubmitting"
          :workspace-create-submitting="hostWorkspaceCreateSubmitting"
          :workspace-error="hostWorkspaceCreateError"
          :group-by-workspace="personalizationStore?.form?.group_sidebar_by_workspace"
          :versioning-host-mode="versioningHostMode"
          @toggle="toggleSidebar"
          @create="createNewConversation"
          @search="handleSidebarSearchInput"
          @search-submit="handleSidebarSearchSubmit"
          @search-more="loadMoreSearchResults"
          @select-running-task="openRunningWorkspaceTask"
          @load-more="loadMoreConversations"
          @delete="deleteConversation"
          @duplicate="duplicateConversation"
          @switch-workspace="handleHostWorkspaceSwitch"
          @create-workspace="submitHostWorkspaceCreateFromManage"
          @delete-workspace="handleDeleteWorkspaceFromSwitcher"
          @set-default-workspace="setDefaultHostWorkspace"
          @select-workspace-conversation="handleSelectWorkspaceConversation"
          @create-workspace-conversation="createWorkspaceConversation"
          @reveal-workspace="revealHostWorkspace"
          @rename-workspace="handleRenameWorkspaceFromSidebar"
          @pin-workspace="handlePinWorkspaceFromSidebar"
          @open-workflows="openWorkflowsPage"
          @open-schedules="openSchedulesPage"
          @open-asta="openAstaPage"
          @open-git="openGitPage"
        />

        <main
          v-desktop-conversation-layout
          class="chat-container"
          :class="{
            'chat-container--mobile': isMobileViewport,
            'chat-container--monitor': chatDisplayMode === 'monitor',
            'has-title-ribbon': titleRibbonVisible
          }"
          :style="chatContainerStyle"
        >
          <TokenDrawer
            :visible="Boolean(currentConversationId) && !conversationOpeningVisible"
            :conversation-id="currentConversationId"
            :collapsed="tokenPanelCollapsed"
            @toggle="handleTokenPanelToggleClick"
            :current-conversation-tokens="currentConversationTokens"
            :current-context-tokens="currentContextTokens"
            :format-token-count="formatTokenCount"
          />

          <div
            v-if="titleRibbonVisible"
            ref="titleRibbon"
            class="conversation-ribbon"
            :inert="conversationOpeningVisible"
          >
            <ConversationModelHeader
              :header-menu-open="headerMenuOpen"
              :is-connected="isConnected && !migration.blockedAgent"
              :current-model-label="currentModelLabel"
              :header-effort-label="headerEffortLabel"
              :conversation-identity="
                currentConversationId ? `${currentHostWorkspaceId}:${currentConversationId}` : ''
              "
              :current-conversation-title="currentConversationTitle"
              :title-wait-until="currentConversationId ? conversationTitleWaitUntil : 0"
              :filtered-grouped-model-options="filteredGroupedModelOptions"
              :is-model-group-collapsed="isModelGroupCollapsed"
              :toggle-model-group="toggleModelGroup"
              :current-model-key="currentModelKey"
              :streaming-message="streamingMessage"
              :toggle-header-menu="toggleHeaderMenu"
              :handle-header-model-select="handleHeaderModelSelect"
              :has-any-models="hasAnyModels"
              :open-settings-providers="openSettingsProviders"
              :open-manage-models="openManageModels"
              :reasoning="headerReasoning"
              :thinking="resolvedRunMode === 'thinking'"
              :reasoning-effort="reasoningEffort"
              :set-reasoning="setHeaderReasoning"
              :is-chatgpt-model="isChatgptModel"
              :supports-chatgpt-fast-mode="supportsChatgptFastMode"
              :chatgpt-fast-mode="chatgptFastMode"
              :chatgpt-fast-mode-saving="chatgptFastModeSaving"
              :ultra-selected="ultraSelected"
              :toggle-ultra="toggleUltra"
              :toggle-chatgpt-fast-mode="toggleChatgptFastMode"
              v-model:model-menu-search-query="modelMenuSearchQuery"
            />
          </div>

          <ConversationMigrationRequired v-if="migration.blockedAgent" />
          <ConversationOpening
            v-else-if="conversationOpeningVisible"
            :failed="conversationOpeningFailed"
          />
          <ChatArea
            v-show="!migration.blockedAgent && chatDisplayMode === 'chat'"
            ref="messagesArea"
            :messages="messages"
            :icon-style="iconStyle"
            :expanded-blocks="expandedBlocks"
            :collapsing-blocks="collapsingBlocks"
            :render-markdown="renderMarkdown"
            :toggle-block="toggleBlock"
            :handle-thinking-scroll="handleThinkingScroll"
            :streaming-message="streamingMessage"
            :get-tool-icon="getToolIcon"
            :get-tool-status-text="getToolStatusText"
            :get-tool-animation-class="getToolAnimationClass"
            :get-tool-description="getToolDescription"
            :format-search-topic="formatSearchTopic"
            :format-search-time="formatSearchTime"
            :format-search-domains="formatSearchDomains"
            :history-loading="Boolean(historyLoadingFor || conversationOpeningFailed)"
            @stick-state-change="handleStickStateChange"
            @user-scroll-intent="handleUserScrollIntent"
          />
          <VirtualMonitorSurface v-if="!migration.blockedAgent && chatDisplayMode === 'monitor'" />

          <div
            v-if="
              !migration.blockedAgent &&
              !historyLoadingFor &&
              !conversationOpeningFailed &&
              blankHeroActive
            "
            class="blank-hero-overlay"
          >
            <StatusAvatar v-if="showStatusAvatar" mode="idle" :size="58" tracking />
            <p class="blank-hero-text">{{ blankWelcomeText }}</p>
          </div>

          <transition name="scroll-to-bottom-fade">
            <div
              v-if="!migration.blockedAgent && showScrollToBottomButton"
              class="scroll-lock-toggle"
            >
              <button @click="toggleScrollLock" class="scroll-lock-btn">
                <svg
                  viewBox="0 0 24 24"
                  aria-hidden="true"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M12 5v12" />
                  <path d="M7 13l5 5 5-5" />
                </svg>
              </button>
            </div>
          </transition>

          <div
            v-show="!migration.blockedAgent"
            class="composer-container"
            :inert="conversationOpeningVisible"
            :class="{
              'blank-hero-mode':
                composerHeroActive && !historyLoadingFor && !conversationOpeningFailed
            }"
          >
            <InputComposer
              ref="inputComposer"
              :input-message="inputMessage"
              :input-is-multiline="inputIsMultiline"
              :input-is-focused="inputIsFocused"
              :is-connected="isConnected"
              :streaming-message="streamingUi"
              :input-locked="
                !!migration.blockedAgent ||
                !!historyLoadingFor ||
                conversationOpeningFailed ||
                displayLockEngaged
              "
              :uploading="uploading"
              :media-uploading="mediaUploading"
              :thinking-mode="thinkingMode"
              :run-mode="resolvedRunMode"
              :model-menu-open="modelMenuOpen"
              :model-options="modelOptions"
              :current-model-key="currentModelKey"
              :quick-menu-open="quickMenuOpen"
              :tool-menu-open="toolMenuOpen"
              :mode-menu-open="modeMenuOpen"
              :tool-settings="toolSettings"
              :tool-settings-loading="toolSettingsLoading"
              :settings-open="settingsOpen"
              :compressing="compressionActiveForCurrentConversation"
              :current-conversation-id="currentConversationId"
              :compress-limit-readonly="!mainChatIdle"
              :icon-style="iconStyle"
              :tool-category-icon="toolCategoryIcon"
              :selected-images="selectedImages"
              :selected-videos="selectedVideos"
              :selected-files="selectedFiles"
              :block-upload="policyUiBlocks.block_upload"
              :block-tool-toggle="policyUiBlocks.block_tool_toggle"
              :block-realtime-terminal="policyUiBlocks.block_realtime_terminal"
              :terminal-count="terminalSessions ? Object.keys(terminalSessions).length : 0"
              :block-focus-panel="policyUiBlocks.block_focus_panel"
              :block-token-panel="policyUiBlocks.block_token_panel"
              :block-compress-conversation="policyUiBlocks.block_compress_conversation"
              :block-conversation-review="policyUiBlocks.block_conversation_review"
              :current-permission-mode="currentPermissionMode"
              :permission-menu-open="permissionMenuOpen"
              :permission-options="permissionModeOptions"
              :execution-mode-enabled="executionModeEnabled"
              :current-execution-mode="currentExecutionMode"
              :execution-mode-options="executionModeOptions"
              :network-permission-enabled="networkPermissionEnabled"
              :current-network-permission="currentNetworkPermission"
              :network-permission-options="networkPermissionOptions"
              :current-context-tokens="currentContextTokens"
              :versioning-enabled="versioningEnabled"
              :project-git-summary="projectGitSummary"
              @worktree-changed="refreshProjectGitSummary"
              :user-question-minimized="userQuestionMinimized"
              :pending-user-question-count="pendingUserQuestions.length"
              :plan-approval-minimized="planApprovalMinimized"
              :pending-plan-approval-count="pendingPlanApprovals.length"
              :tool-approvals="pendingToolApprovals"
              :deciding-approval-ids="decidingApprovalIds"
              :approval-panel-collapsed="approvalPanelCollapsed"
              :approval-review-records="approvalReviewRecords"
              :goal-mode-armed="goalModeArmed"
              :goal-running="goalRunning"
              :goal-progress="goalProgress"
              :current-work-mode="currentWorkMode"
              :work-mode-menu-open="workModeMenuOpen"
              :work-mode-options="workModeOptions"
              :host-workspaces="hostWorkspaces"
              :current-host-workspace-id="currentHostWorkspaceId"
              :host-workspace-switching="hostWorkspaceSwitching"
              :workspace-kind="'workspace'"
              :main-chat-idle="mainChatIdle"
              :sub-agent-count="subAgentCount"
              :avatar-status="showStatusAvatar && messages.length > 0 ? avatarStatus : null"
              @restore-user-question="restoreUserQuestionDialog"
              @restore-plan-approval="restorePlanApprovalDialog"
              @show-sub-agents="handleShowSubAgents"
              @update:input-message="inputSetMessage"
              @input-change="handleInputChange"
              @input-focus="handleInputFocus"
              @input-blur="handleInputBlur"
              @toggle-quick-menu="toggleQuickMenu"
              @send-message="sendMessage"
              @send-or-stop="handleSendOrStop"
              @quick-upload="handleQuickUpload"
              @toggle-tool-menu="toggleToolMenu"
              @toggle-mode-menu="toggleModeMenu"
              @toggle-model-menu="toggleModelMenu"
              @select-run-mode="handleModeSelect"
              @select-model="handleModelSelect"
              @toggle-settings="toggleSettings"
              @update-tool-category="updateToolCategory"
              @realtime-terminal="handleRealtimeTerminalClick"
              @toggle-focus-panel="handleFocusPanelToggleClick"
              @toggle-token-panel="(val) => handleTokenPanelToggleClick(val)"
              @compress-conversation="handleCompressConversationClick"
              @toggle-approval-panel="handleApprovalPanelToggleClick"
              @restore-tool-approval="restoreToolApprovalPanel"
              @collapse-tool-approval="collapseToolApprovalPanel"
              @approve-tool-approval="approveToolApproval"
              @reject-tool-approval="rejectToolApproval"
              @file-selected="handleFileSelected"
              @host-files-selected="handleHostAttachmentPaths"
              @paste-files="handlePastedFiles"
              @pick-images="pickLocalImages"
              @pick-video="pickLocalVideo"
              @remove-image="handleRemoveImage"
              @remove-video="handleRemoveVideo"
              @remove-file="handleRemoveFile"
              @open-review="openReviewDialog"
              @toggle-permission-menu="togglePermissionMenu"
              @change-permission-mode="changePermissionMode"
              @change-execution-mode="changeExecutionMode"
              @change-network-permission="changeNetworkPermission"
              @open-path-authorization="openPathAuthorizationDialog"
              @open-command-blocking="openCommandBlockingDialog"
              @open-versioning-dialog="openVersioningDialog"
              @composer-height-change="handleComposerHeightChange"
              @toggle-goal-mode="handleToggleGoalMode"
              @workflow-activated="handleWorkflowActivated"
              @toggle-work-mode-menu="toggleWorkModeMenu"
              @close-work-mode-menu="closeWorkModeMenu"
              @change-work-mode="changeWorkMode"
              @new-conversation="createNewConversation"
              @switch-host-workspace="handleHostWorkspaceSwitch"
              @fetch-host-workspaces="fetchHostWorkspaces"
              @open-goal-dialog="goalDialogOpen = true"
              @open-git-changes-panel="openGitChangesPanel"
              @disconnect-remote="disconnectRemoteWorkspace"
            />
          </div>
        </main>
        <QuickDock
          v-if="!isMobileViewport"
          ref="quickDock"
          :host-mode="versioningHostMode"
          :task-busy="taskInProgress || streamingMessage"
          @continue-goal="handleContinueGoal()"
          @close-goal="handleCloseGoal"
          @pause-goal="handlePauseGoal"
        />
        <!-- 快捷窗口展开/收起按钮：零宽锚点始终贴在 QuickDock 右缘，
             按钮绝对定位悬浮在原处，不随面板挤压移动；
             无内容时也常显（不随 qdHasContent 隐藏），避免按钮时隐时现 -->
        <div v-if="!isMobileViewport" class="qd-toggle-anchor">
          <button
            type="button"
            class="qd-toggle"
            :aria-label="
              qdExpanded ? $t('appCore.collapseQuickDock') : $t('appCore.expandQuickDock')
            "
            :aria-pressed="qdExpanded"
            @click="toggleQuickDock"
          >
            <svg viewBox="0 0 18 18" width="16" height="16" aria-hidden="true">
              <line x1="2" y1="3.5" x2="16" y2="3.5" />
              <line x1="2" y1="7.5" x2="10" y2="7.5" />
              <line x1="2" y1="11.5" x2="14" y2="11.5" />
              <line x1="2" y1="15.5" x2="7" y2="15.5" />
            </svg>
          </button>
        </div>
        <!-- 文件预览面板：桌面端挤压式占位列；移动端由 CSS 改为叠加悬浮层，
             常驻挂载（内部由 previewPath 驱动显隐），保证移动端悬浮层之上可再叠加预览 -->
        <FilePreviewPanel />
        <!-- 预览面板（预览窗口的展开视图）：服务器 / HTML 文件的内嵌 iframe 预览。
             workspace-id 用于同源回退 URL 与运行时补拉，不能依赖 session 选中工作区。
             桌面端已停用预览窗口（网页链接改走内置浏览器），不再挂载该面板。 -->
        <PreviewPanel
          v-if="!desktopShell"
          :host-mode="versioningHostMode"
          :workspace-id="currentHostWorkspaceId"
        />
        <CitationPopover />
        <div
          v-if="!isMobileViewport && (terminalPanelOpen || gitChangesPanelOpen)"
          class="resize-handle resize-handle--right-panels"
          @mousedown="startResize('right', $event)"
        ></div>
        <transition name="right-panels-slide">
          <div
            v-if="!isMobileViewport && (terminalPanelOpen || gitChangesPanelOpen)"
            class="right-panels"
            :style="rightPanelsStyle"
          >
            <div class="right-panels__slot">
              <TerminalPanel
                :width="Math.min(rightWidth || 420, 600)"
                :workspace-id="currentHostWorkspaceId"
                :conversation-id="currentConversationId"
                @close="closeTerminalPanel"
              />
            </div>
            <div
              v-if="terminalPanelOpen && gitChangesPanelOpen"
              class="right-panels__split-handle"
              @mousedown="startRightSplitResize"
            ></div>
            <div class="right-panels__slot">
              <GitChangesPanel
                :width="Math.min(rightWidth || 420, 600)"
                :loading="gitChangesLoading"
                :error="gitChangesError"
                :diff="gitChangesDiff"
                :fold-contexts="gitChangesFoldContexts"
                :host-mode="versioningHostMode"
                @close="closeGitChangesPanel"
                @expand-context="expandGitChangesContext"
                @reset-context="resetGitChangesContext"
              />
            </div>
          </div>
        </transition>
      </div>
      <PathAuthorizationDialog
        :open="pathAuthorizationDialogOpen"
        :value="pathAuthorizationDraft"
        :mode="pathAuthorizationMode"
        :scope="pathAuthorizationScope"
        :workspace-path="pathAuthorizationWorkspacePath"
        :saving="pathAuthorizationSaving"
        @update:value="(v) => (pathAuthorizationDraft = v)"
        @update:mode="setPathAuthorizationMode"
        @update:scope="setPathAuthorizationScope"
        @close="closePathAuthorizationDialog"
        @save="savePathAuthorization"
      />

      <transition name="overlay-fade">
        <ConversationReviewDialog
          v-if="reviewDialogOpen"
          :open="reviewDialogOpen"
          :conversations="reviewConversations"
          :current-conversation-id="currentConversationId"
          :selected-id="reviewSelectedConversationId"
          :loading="reviewListLoading"
          :loading-more="reviewListLoadingMore"
          :has-more="reviewListHasMore"
          :submitting="reviewSubmitting"
          :preview="reviewPreviewLines"
          :preview-loading="reviewPreviewLoading"
          :preview-error="reviewPreviewError"
          :preview-limit="reviewPreviewLimit"
          :send-to-model="reviewSendToModel"
          :content-mode="reviewContentMode"
          :generated-path="reviewGeneratedPath"
          :icon-style="iconStyle"
          @close="reviewDialogOpen = false"
          @select="handleReviewSelect"
          @load-more="loadMoreReviewConversations"
          @toggle-send="reviewSendToModel = $event"
          @toggle-content-mode="toggleReviewContentMode"
          @confirm="handleConfirmReview"
        />
      </transition>
      <SubAgentActivityDialog />
      <BackgroundCommandDialog />
      <GoalProgressDialog
        :open="goalDialogOpen"
        :progress="goalProgress"
        :task-busy="taskInProgress || streamingMessage"
        :submitting="goalSubmitting"
        @update="handleUpdateGoal"
        @close="goalDialogOpen = false"
        @start="handleStartGoal"
        @continue="handleContinueGoal"
        @close-goal="handleCloseGoal"
        @pause="handlePauseGoal"
      />
      <UserQuestionDialog
        :visible="
          userQuestionDialogVisible && !userQuestionMinimized && pendingUserQuestions.length > 0
        "
        :questions="pendingUserQuestions"
        :active-index="userQuestionActiveIndex"
        :submitting-ids="answeringUserQuestionIds"
        @minimize="minimizeUserQuestionDialog"
        @update:active-index="userQuestionActiveIndex = $event"
        @submit="submitUserQuestionAnswers"
        @dismiss="dismissUserQuestions"
      />
      <PlanApprovalDialog
        :visible="pendingPlanApprovals.length > 0 && !planApprovalMinimized"
        :approvals="pendingPlanApprovals"
        :submitting-ids="answeringPlanApprovalIds"
        @submit="submitPlanApproval"
        @minimize="minimizePlanApprovalDialog"
      />
      <VersioningDialog
        :open="versioningDialogOpen"
        :has-conversation="!!currentConversationId"
        :actors="versioningActors"
        :actor-id="versioningActorId"
        :list-loading="versioningListLoading"
        :restore-available="versioningRestoreAvailable"
        :result="versioningRestoreResult"
        :enabled="versioningEnabled"
        :tracking-mode="versioningTrackingMode"
        :loading="versioningLoading"
        :items="versioningCheckpoints"
        :selected-seq="versioningSelectedSeq"
        :detail="versioningSelectedDetail"
        :detail-loading="versioningDetailLoading"
        :restoring="versioningRestoring"
        :restore-mode="versioningRestoreMode"
        @close="closeVersioningDialog"
        @close-result="closeVersioningRestoreResult"
        @select-actor="selectVersioningActor"
        @refresh="refreshVersioningDialog"
        @toggle-enabled="toggleConversationVersioning"
        @select="selectVersioningCheckpoint"
        @update:restore-mode="versioningRestoreMode = $event"
        @update:tracking-mode="versioningTrackingMode = $event"
        @confirm="confirmVersioningRestore"
      />
      <TutorialOverlay v-if="tutorialStore.running" />
      <NewUserTutorialPrompt
        :visible="tutorialPromptVisible"
        :username="tutorialPromptUsername"
        :loading="tutorialPromptLoading"
        @start="handleNewUserTutorialStart"
        @skip="handleNewUserTutorialSkip"
      />

      <div
        v-if="isMobileViewport"
        class="mobile-panel-trigger"
        :class="{ 'is-hidden': Boolean(activeMobileOverlay) }"
        ref="mobilePanelTrigger"
      >
        <div class="mobile-panel-topbar">
          <div class="mobile-panel-topbar__blur" aria-hidden="true"></div>
          <button
            type="button"
            class="mobile-panel-fab"
            :aria-label="$t('appCore.conversationHistory')"
            @click="openMobileOverlay('conversation')"
          >
            <span class="icon" :style="mobilePanelIconStyle" aria-hidden="true"></span>
          </button>
          <button
            type="button"
            class="mobile-topbar-selector"
            data-tutorial="header-model-selector-mobile"
            data-model-picker-trigger
            aria-haspopup="dialog"
            :aria-expanded="headerMenuOpen"
            :class="{ open: headerMenuOpen }"
            @click.stop="toggleHeaderMenu"
            :disabled="!isConnected"
          >
            <span class="mobile-selector-label">
              <span class="mobile-selector-model">{{ currentModelLabel }}</span>
              <span v-if="headerEffortLabel" class="mobile-selector-mode">{{
                headerEffortLabel
              }}</span>
            </span>
          </button>
          <ConversationTitle
            mobile
            :identity="
              currentConversationId ? `${currentHostWorkspaceId}:${currentConversationId}` : ''
            "
            :title="currentConversationTitle"
            :wait-until="currentConversationId ? conversationTitleWaitUntil : 0"
          />
          <button
            type="button"
            class="mobile-panel-fab mobile-topbar-quickdock"
            :aria-label="$t('appCore.expandQuickDock')"
            :aria-pressed="activeMobileOverlay === 'quickdock'"
            @click="openMobileOverlay('quickdock')"
          >
            <svg viewBox="0 0 18 18" width="16" height="16" aria-hidden="true">
              <line x1="2" y1="3.5" x2="16" y2="3.5" />
              <line x1="2" y1="7.5" x2="10" y2="7.5" />
              <line x1="2" y1="11.5" x2="14" y2="11.5" />
              <line x1="2" y1="15.5" x2="7" y2="15.5" />
            </svg>
          </button>
        </div>
        <transition name="header-menu">
          <div
            v-if="headerMenuOpen && isMobileViewport"
            class="model-mode-dropdown model-mode-dropdown--mobile"
            role="dialog"
            :aria-label="currentModelLabel"
            ref="headerMenu"
          >
            <ModelEffortPanel
              mobile
              :is-connected="isConnected"
              :streaming-message="streamingMessage"
              v-model:model-menu-search-query="modelMenuSearchQuery"
              :filtered-grouped-model-options="filteredGroupedModelOptions"
              :is-model-group-collapsed="isModelGroupCollapsed"
              :toggle-model-group="toggleModelGroup"
              :current-model-key="currentModelKey"
              :handle-header-model-select="handleHeaderModelSelect"
              :has-any-models="hasAnyModels"
              :open-settings-providers="openSettingsProviders"
              :open-manage-models="openManageModels"
              :reasoning="headerReasoning"
              :thinking="resolvedRunMode === 'thinking'"
              :reasoning-effort="reasoningEffort"
              :set-reasoning="setHeaderReasoning"
              :is-chatgpt-model="isChatgptModel"
              :supports-chatgpt-fast-mode="supportsChatgptFastMode"
              :chatgpt-fast-mode="chatgptFastMode"
              :chatgpt-fast-mode-saving="chatgptFastModeSaving"
              :ultra-selected="ultraSelected"
              :toggle-ultra="toggleUltra"
              :toggle-chatgpt-fast-mode="toggleChatgptFastMode"
            />
          </div>
        </transition>
      </div>

      <transition name="mobile-panel-overlay">
        <div
          v-if="isMobileViewport && activeMobileOverlay === 'conversation'"
          class="mobile-panel-overlay mobile-panel-overlay--left"
          @click.self="closeMobileOverlay"
        >
          <div class="mobile-panel-sheet mobile-panel-sheet--conversation">
            <ConversationSidebar
              class="mobile-overlay-content"
              :collapsed="false"
              :icon-style="iconStyle"
              :format-time="formatTime"
              :running-tasks="runningWorkspaceTasks"
              :current-task-in-progress="taskInProgress"
              :current-conversation-id="migration.blockedAgent?.id || currentConversationId"
              :current-workspace-id="currentHostWorkspaceId"
              :default-workspace-id="defaultHostWorkspaceId"
              :workspaces="hostWorkspaces"
              :workspace-kind="'workspace'"
              :host-workspace-enabled="true"
              :workspace-busy="hostWorkspaceSwitching || hostWorkspaceManageSubmitting"
              :workspace-create-submitting="hostWorkspaceCreateSubmitting"
              :workspace-error="hostWorkspaceCreateError"
              :group-by-workspace="personalizationStore?.form?.group_sidebar_by_workspace"
              :versioning-host-mode="versioningHostMode"
              :show-collapse-button="true"
              collapse-button-variant="close"
              @toggle="closeMobileOverlay"
              @refresh="refreshCurrentPage"
              @create="createNewConversation"
              @search="handleSidebarSearchInput"
              @search-submit="handleSidebarSearchSubmit"
              @search-more="loadMoreSearchResults"
              @select-running-task="openRunningWorkspaceTask"
              @load-more="loadMoreConversations"
              @delete="deleteConversation"
              @duplicate="duplicateConversation"
              @switch-workspace="handleHostWorkspaceSwitch"
              @create-workspace="submitHostWorkspaceCreateFromManage"
              @delete-workspace="handleDeleteWorkspaceFromSwitcher"
              @set-default-workspace="setDefaultHostWorkspace"
              @select-workspace-conversation="handleMobileOverlaySelect"
              @create-workspace-conversation="createWorkspaceConversation"
              @reveal-workspace="revealHostWorkspace"
              @rename-workspace="handleRenameWorkspaceFromSidebar"
              @pin-workspace="handlePinWorkspaceFromSidebar"
              @open-workflows="openWorkflowsPage"
              @open-schedules="openSchedulesPage"
          @open-asta="openAstaPage"
              @open-git="openGitPage"
            />
          </div>
        </div>
      </transition>

      <!-- 快捷窗口悬浮层：QuickDock 常驻挂载（v-show 控显隐），轮询与状态与桌面端一致；
           关闭悬浮层时由 closeMobileOverlay 负责清掉瞬态面板（详情/预览/菜单） -->
      <transition name="mobile-panel-overlay">
        <div
          v-if="isMobileViewport"
          v-show="activeMobileOverlay === 'quickdock'"
          class="mobile-panel-overlay mobile-panel-overlay--right mobile-quickdock-overlay"
          @click.self="closeMobileOverlay('backdrop-click')"
        >
          <div class="mobile-panel-sheet mobile-panel-sheet--quickdock">
            <!-- 顶部关闭按钮：与桌面端 qd-toggle 同款图标与位置（quickdock.css），
                 点击关闭悬浮层；点遮罩空白处同样关闭 -->
            <button
              type="button"
              class="qd-toggle mobile-quickdock-close"
              :aria-label="$t('appCore.collapseQuickDock')"
              @click="closeMobileOverlay('quickdock-close-btn')"
            >
              <svg viewBox="0 0 18 18" width="16" height="16" aria-hidden="true">
                <line x1="2" y1="3.5" x2="16" y2="3.5" />
                <line x1="2" y1="7.5" x2="10" y2="7.5" />
                <line x1="2" y1="11.5" x2="14" y2="11.5" />
                <line x1="2" y1="15.5" x2="7" y2="15.5" />
              </svg>
            </button>
            <QuickDock
              ref="quickDock"
              :host-mode="versioningHostMode"
              :task-busy="taskInProgress || streamingMessage"
              @continue-goal="handleContinueGoal()"
              @close-goal="handleCloseGoal"
              @pause-goal="handlePauseGoal"
            />
            <div v-if="!qdHasContent" class="mobile-quickdock-empty">
              {{ $t('quickdock.emptyHint') }}
            </div>
          </div>
        </div>
      </transition>
    </template>
  </AppShell>
</template>

<script setup lang="ts">
import { defineAsyncComponent, onBeforeUnmount, onMounted } from 'vue';
import { browserLocation } from '@/utils/browserLocation';
import appOptions from './app';
import ConversationModelHeader from './components/chat/ConversationModelHeader.vue';
import ConversationTitle from './components/chat/ConversationTitle.vue';
import ModelEffortPanel from './components/chat/ModelEffortPanel.vue';
import ImageLightbox from './components/overlay/ImageLightbox.vue';
import ProjectMemoryMigrationDialog from './components/overlay/ProjectMemoryMigrationDialog.vue';
import ConversationStorageMigrationDialog from './components/overlay/ConversationStorageMigrationDialog.vue';
import ConversationMigrationRequired from './components/chat/ConversationMigrationRequired.vue';
import ConversationOpening from './components/chat/ConversationOpening.vue';
import { useConversationStorageMigrationStore } from './stores/conversationStorageMigration';
import QuickDock from './components/chat/quickdock/QuickDock.vue';
import ComputerSurface from './components/computer-use/ComputerSurface.vue';
import FilePreviewPanel from './components/chat/quickdock/FilePreviewPanel.vue';
import PreviewPanel from './components/chat/quickdock/PreviewPanel.vue';
import CitationPopover from './components/chat/CitationPopover.vue';
import { useTutorialStore } from './stores/tutorial';
import { usePersonalizationStore } from './stores/personalization';
import { useNativeBrowserStore, nativeBrowserAvailable } from './stores/nativeBrowser';
import { useConversationTabsStore } from './stores/conversationTabs';
import { useAstaStore } from './stores/asta';
import { browserScopeForNavigation } from './components/browser/browserScope';
import { browserBridge } from './components/browser/types';
import { openExternal } from './utils/openExternal';
import { iconSrcStyle } from './utils/icons';
import { isDesktopShell } from './utils/desktopPlatform';
import { hasDesktopSidebar } from './components/chrome/desktopSidebarBridge';
import { useDesktopUpdateStore } from './stores/desktopUpdate';
import { useCommandBlockingStore } from './stores/commandBlocking';

const VirtualMonitorSurface = defineAsyncComponent(
  () => import('./components/chat/VirtualMonitorSurface.vue')
);
const PathAuthorizationDialog = defineAsyncComponent(
  () => import('./components/overlay/PathAuthorizationDialog.vue')
);
const CommandBlockingDialog = defineAsyncComponent(
  () => import('./components/overlay/CommandBlockingDialog.vue')
);

// 个人级指令拦截：QuickMenu → InputComposer 一路冒泡到此处，统一走 store 打开窗口
const commandBlockingStore = useCommandBlockingStore();
const openCommandBlockingDialog = () => commandBlockingStore.openDialog();

const tutorialStore = useTutorialStore();
const personalizationStore = usePersonalizationStore();

const mobilePanelIconStyle = iconSrcStyle('alignLeft');

// 桌面端：正文里的网页链接统一交给 Astrion 内置浏览器打开（预览面板已在桌面端停用）。
// 同源（后端自身端口）链接是应用内部导航，必须放行；内置浏览器不可用时退回系统浏览器。
const desktopShell = isDesktopShell();
const persistentDesktopSidebar = hasDesktopSidebar();

const waitForBrowserLease = async (timeoutMs = 3500): Promise<boolean> => {
  const browser = useNativeBrowserStore();
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    if (browser.snapshot?.lease) return true;
    if (browser.error) return false;
    await new Promise((resolve) => window.setTimeout(resolve, 60));
  }
  return false;
};

const openInNativeBrowser = async (url: string) => {
  if (!nativeBrowserAvailable()) {
    void openExternal(url);
    return;
  }
  const browser = useNativeBrowserStore();
  const navigation = useConversationTabsStore();
  const asta = useAstaStore();
  const currentScope = () =>
    browserScopeForNavigation(navigation, browserLocation.pathname, asta.snapshot);
  const scope = currentScope();
  const stillCurrent = () => {
    const next = currentScope();
    if (!scope || !next) return false;
    if (scope.key) return next.key === scope.key;
    return (
      next.mode === scope.mode &&
      next.workspace === scope.workspace &&
      next.conversation === scope.conversation
    );
  };
  // 非对话页（设置/Git/工作流）没有浏览器作用域，退回系统浏览器
  if (!scope) {
    void openExternal(url);
    return;
  }
  // 独立窗口由主进程按发送方对话查找，内嵌面板收起时也能直接导航。
  const openedInPopout = await browserBridge()
    ?.openConversationLink?.(url)
    .catch(() => false);
  if (openedInPopout || !stillCurrent()) return;
  // 展开面板后由 NativeBrowserHost 建立连接，拿到 lease 才能下发导航
  browser.open = true;
  const connected = await waitForBrowserLease();
  if (!stillCurrent() || !browser.open) return;
  if (connected) {
    browser.menu = false;
    await browser.command('conversation-link', url);
  } else void openExternal(url);
};

const onDesktopExternalLinkClick = (event: MouseEvent) => {
  if (event.defaultPrevented || event.button !== 0) return;
  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  const anchor = (event.target as HTMLElement | null)?.closest?.('a[href]');
  if (!anchor) return;
  const raw = anchor.getAttribute('href') || '';
  if (!/^(?:https?:)?\/\//i.test(raw)) return;
  let url: URL;
  try {
    url = new URL(raw.startsWith('//') ? `https:${raw}` : raw);
    if (url.host === window.location.host) return;
  } catch {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  void openInNativeBrowser(url.href);
};

onMounted(() => {
  if ((window as any).__ASTRION_DESKTOP__) {
    document.addEventListener('click', onDesktopExternalLinkClick, true);
    // 旧壳与 legacy 页面仍由本视图显示软件更新入口。
    if (!persistentDesktopSidebar) useDesktopUpdateStore().checkStartupUpdate();
  }
});
onBeforeUnmount(() => {
  document.removeEventListener('click', onDesktopExternalLinkClick, true);
});

defineOptions(appOptions);
const migration = useConversationStorageMigrationStore();
</script>
