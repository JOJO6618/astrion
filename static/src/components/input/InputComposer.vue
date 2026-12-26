<template>
  <div class="input-area compact-input-area" ref="inputAreaRoot">
    <div
      class="stadium-input-wrapper"
      :class="{ 'composer-locked': inputLocked }"
      ref="stadiumShellOuter"
    >
      <ComposerApprovalDock
        v-if="!chatMode"
        :visible="approvalDockVisible || passwordDockVisible"
        :collapsed="passwordDockVisible ? false : dockCollapsed"
        :password-prompt="passwordDockVisible ? vaultPrompt : null"
        :password-busy="vaultBusy"
        @password-decision="decideVaultPrompt"
        :application="application"
        :approvals="toolApprovals || []"
        :deciding-approval-ids="decidingApprovalIds"
        :review-records="approvalReviewRecords"
        @layout-change="emitComposerHeight"
        @transitioning="approvalPanelTransitioning = $event"
        @collapse="application ? appPermission.collapse() : $emit('collapse-tool-approval')"
        @decide-application="appPermission.decide"
        @approve="(id, remember) => $emit('approve-tool-approval', id, remember)"
        @reject="$emit('reject-tool-approval', $event)"
      />
      <transition
        name="skill-slash-menu-motion"
        @before-enter="handleSlashMenuTransitionStart"
        @before-leave="handleSlashMenuTransitionStart"
        @after-enter="handleSlashMenuAfterEnter"
        @after-leave="handleSlashMenuAfterLeave"
      >
        <SlashMenuList
          v-if="skillSlashMenuOpen"
          :key="slashMenuMode"
          ref="slashMenuView"
          :label="slashMenuAriaLabel"
          :items="activeSlashMenuItems"
          :empty="slashMenuEmptyText"
          :active="skillSlashActiveIndex"
          :highlight="slashHighlightStyle"
          @scroll="onSlashScroll"
          @select="selectSlashMenuItem"
        />
      </transition>
      <FileAtMenu
        ref="fileAtMenuRef"
        :visible="fileAtOpen"
        :items="fileAtItems"
        :active-index="fileAtActiveIndex"
        :loading="fileAtLoading"
        :menu-style="fileAtMenuStyle"
        @transitioning="fileAtTransitioning = $event"
        @select="selectFileAtItemByIndex"
        @hover="fileAtActiveIndex = $event"
      />
      <transition name="floating-status-motion">
        <div v-if="showComposerAvatar" class="composer-avatar" @click.stop="handleAvatarPoke">
          <StatusAvatar
            :mode="props.avatarStatus.mode"
            :tool-keys="props.avatarStatus.toolKeys || []"
            :tracking="props.avatarStatus.tracking !== false"
            :size="45"
            hex-background
          />
          <Transition name="composer-avatar-text-fade" mode="out-in">
            <span
              v-if="avatarPokeText"
              :key="`poke-${avatarPokeText}`"
              class="composer-avatar__text"
              :class="{
                'composer-avatar__text--right': !floatingStatusVisible,
                'composer-avatar__text--top': floatingStatusVisible
              }"
            >
              {{ avatarPokeText }}
            </span>
            <span
              v-else-if="composerAvatarText"
              :key="composerAvatarTextKey"
              class="composer-avatar__text"
              :class="{
                'composer-avatar__text--right': !floatingStatusVisible,
                'composer-avatar__text--top': floatingStatusVisible
              }"
            >
              {{ composerAvatarText }}
            </span>
          </Transition>
        </div>
      </transition>
      <transition name="floating-status-motion">
        <div v-if="floatingStatusVisible" class="floating-status-row" @click.stop>
          <div v-status-layout class="floating-project-status" @click.stop>
            <span
              v-if="projectGitSummaryForRender || remoteTarget"
              class="floating-project-status__left"
            >
              <span class="floating-project-status__menu-wrap" data-status="other">
                <button
                  type="button"
                  v-overflow-tip
                  class="floating-project-status__button floating-project-status__button--project"
                  :class="{
                    'floating-project-status__button--active': projectGitMenuOpen === 'project'
                  }"
                  @click.stop="toggleProjectGitMenu('project')"
                >
                  <span class="floating-project-status__label">{{
                    remoteTarget
                      ? `${remoteTarget.device} / ${remoteTarget.workspace}`
                      : projectGitSummaryForRender?.projectName
                  }}</span>
                </button>
                <transition name="composer-pop-down">
                  <div
                    v-if="projectGitMenuOpen === 'project'"
                    class="floating-project-status__submenu floating-project-status__submenu--project"
                    role="menu"
                    @click.stop
                  >
                    <button
                      v-if="remoteTarget"
                      type="button"
                      role="menuitem"
                      @click.stop="disconnectRemote"
                    >
                      {{ $t('input.remoteDisconnect') }}
                    </button>
                    <button
                      v-else
                      type="button"
                      role="menuitem"
                      @click.stop="openProjectInFileManager"
                    >
                      {{ $t('input.openInFileManager') }}
                    </button>
                    <button
                      v-if="!remoteTarget"
                      type="button"
                      role="menuitem"
                      @click.stop="copyProjectPath"
                    >
                      {{ $t('input.copyPath') }}
                    </button>
                  </div>
                </transition>
              </span>
              <span
                v-if="projectGitSummaryForRender"
                class="floating-project-status__menu-wrap"
                data-status="branch"
              >
                <button
                  type="button"
                  v-overflow-tip
                  class="floating-project-status__button floating-project-status__button--branch"
                  :class="{
                    'floating-project-status__button--active': projectGitMenuOpen === 'branch'
                  }"
                  @click.stop="toggleProjectGitMenu('branch')"
                >
                  <span class="floating-project-status__label">{{
                    projectGitSummaryForRender.branch
                  }}</span>
                </button>
                <transition name="composer-pop-down">
                  <div
                    v-if="projectGitMenuOpen === 'branch'"
                    class="floating-project-status__submenu floating-project-status__submenu--branch"
                    role="menu"
                    @click.stop
                  >
                    <button type="button" role="menuitem" @click.stop="copyProjectBranch">
                      {{ $t('input.copyBranchName') }}
                    </button>
                    <WorktreeMenu
                      :busy="streamingMessage || compressing"
                      @open="openWorktreeDialog"
                    />
                  </div>
                </transition>
              </span>
            </span>
            <span v-else-if="statusWorkspaceLabel" class="floating-project-status__left">
              <span v-overflow-tip class="floating-project-status__workspace" data-status="other">
                <span class="floating-project-status__label">{{ statusWorkspaceLabel }}</span>
              </span>
            </span>
            <span class="floating-project-status__right">
              <span
                v-if="goalRunning"
                v-overflow-tip
                class="floating-project-status__notice"
                data-status="other"
              >
                <span class="floating-project-status__label">{{
                  $t('input.goalModeRunning')
                }}</span>
              </span>

              <button
                v-if="(pendingUserQuestionCount || 0) > 0"
                v-overflow-tip
                data-status="other"
                type="button"
                class="floating-project-status__notice floating-project-status__notice--button"
                @click.stop="$emit('restore-user-question')"
              >
                <span class="floating-project-status__label">{{
                  $t('input.waitingForQuestion')
                }}</span>
              </button>
              <button
                v-if="planApprovalMinimized && (pendingPlanApprovalCount || 0) > 0"
                v-overflow-tip
                data-status="approval"
                type="button"
                class="floating-project-status__notice floating-project-status__notice--button"
                @click.stop="$emit('restore-plan-approval')"
              >
                <span class="floating-project-status__label">{{
                  $t('input.planApprovalPending')
                }}</span>
              </button>
              <button
                v-if="(subAgentCount || 0) > 0"
                v-overflow-tip
                data-status="other"
                type="button"
                class="floating-project-status__notice floating-project-status__notice--button"
                @click.stop="$emit('show-sub-agents')"
              >
                <span class="floating-project-status__label">{{
                  $t('input.subAgentCount', { n: subAgentCount })
                }}</span>
              </button>
              <button
                v-if="(terminalCount || 0) > 0"
                v-overflow-tip
                data-status="other"
                type="button"
                class="floating-project-status__terminal"
                @click.stop="$emit('realtime-terminal')"
              >
                <span class="floating-project-status__label">{{
                  $t('input.terminalsRunning', { n: terminalCount })
                }}</span>
              </button>
              <button
                v-if="approvalRestoreVisible"
                v-overflow-tip
                data-status="approval"
                type="button"
                class="floating-project-status__notice floating-project-status__notice--button"
                :aria-label="$t('shell.restoreApprovalPanel')"
                @click.stop="application ? appPermission.restore() : $emit('restore-tool-approval')"
              >
                <span class="floating-project-status__label">{{
                  $t('shell.pendingApproval')
                }}</span>
              </button>
              <button
                v-if="projectGitSummaryForRender && !props.projectGitSummary?.binding_error"
                type="button"
                v-overflow-tip
                :aria-label="`+${projectGitSummaryForRender.additions} −${projectGitSummaryForRender.deletions}`"
                data-status="stats"
                class="floating-project-status__stats"
                @click.stop="$emit('open-git-changes-panel')"
              >
                <span class="floating-project-status__label">
                  <span class="floating-project-status__add"
                    >+<RollingNumber :value="projectGitSummaryForRender.additions"
                  /></span>
                  <span class="floating-project-status__del"
                    >-<RollingNumber :value="projectGitSummaryForRender.deletions"
                  /></span>
                </span>
              </button>
            </span>
          </div>
        </div>
      </transition>
      <div
        class="stadium-shell"
        ref="compactInputShell"
        :class="{
          'is-multiline': inputIsMultiline,
          'is-focused': inputIsFocused,
          'has-text': (inputMessage || '').trim().length > 0
        }"
      >
        <input
          type="file"
          ref="fileUploadInput"
          class="file-input-hidden"
          multiple
          :accept="
            chatMode
              ? 'image/png,image/jpeg,image/webp,image/gif,image/bmp,video/mp4,video/webm,video/quicktime'
              : undefined
          "
          @change="onFileChange"
        />
        <div class="input-stack">
          <div
            v-if="
              (selectedImages && selectedImages.length) || (selectedFiles && selectedFiles.length)
            "
            class="image-inline-row"
          >
            <div
              class="image-thumbnail-wrapper"
              v-for="img in selectedImages"
              :key="img"
              @click.stop="previewImage(img)"
            >
              <img :src="getPreviewUrl(img)" :alt="formatImageName(img)" class="image-thumbnail" />
              <button
                type="button"
                class="image-remove-btn-hover"
                @click.stop="$emit('remove-image', img)"
              >
                <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                  <path
                    d="M2.5 2.5l5 5M7.5 2.5l-5 5"
                    stroke="currentColor"
                    stroke-width="1.5"
                    stroke-linecap="round"
                  />
                </svg>
              </button>
            </div>
            <FileChips
              v-if="selectedFiles && selectedFiles.length"
              :files="selectedFiles"
              removable
              variant="composer"
              @remove="$emit('remove-file', $event)"
            />
          </div>
          <div
            v-if="selectedVideos && selectedVideos.length"
            class="image-inline-row video-inline-row"
          >
            <div class="image-thumbnail-wrapper" v-for="video in selectedVideos" :key="video">
              <video
                v-if="chatMode"
                :src="getPreviewUrl(video)"
                class="image-thumbnail"
                preload="metadata"
                muted
                playsinline
              />
              <img
                v-else
                :src="getPreviewUrl(video)"
                :alt="formatImageName(video)"
                class="image-thumbnail"
              />
              <button
                type="button"
                class="image-remove-btn-hover"
                @click.stop="$emit('remove-video', video)"
              >
                <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                  <path
                    d="M2.5 2.5l5 5M7.5 2.5l-5 5"
                    stroke="currentColor"
                    stroke-width="1.5"
                    stroke-linecap="round"
                  />
                </svg>
              </button>
            </div>
          </div>
          <div class="input-row">
            <div class="stadium-input-rich">
              <VoicePreview v-if="voice.active" class="stadium-input" :voice="voice" />
              <EditorContent
                v-show="!voice.active"
                :editor="editor"
                class="stadium-input stadium-input-tiptap"
                :class="{ 'is-disabled': !isConnected || inputLocked }"
                @focusin="$emit('input-focus')"
                @focusout="onInputBlur"
              />
            </div>
          </div>
          <VoiceControls v-if="voice.active" bar :voice="voice" />
          <div v-else class="input-actions">
            <div class="input-actions-left">
              <button
                type="button"
                class="stadium-btn add-btn"
                @click.stop="$emit('toggle-quick-menu')"
                :disabled="!isConnected"
                :aria-label="$t('input.quickMenuAriaLabel')"
              >
                <svg
                  xmlns="http://www.w3.org/2000/svg"
                  viewBox="0 0 24 24"
                  width="16"
                  height="16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M5 12h14" />
                  <path d="M12 5v14" />
                </svg>
              </button>

              <div v-if="chatMode" class="agent-type-switcher work-mode-switcher">
                <button
                  type="button"
                  class="agent-type-switcher__btn"
                  :aria-pressed="networkEnabled"
                  :disabled="!isConnected"
                  @click.stop="$emit('toggle-chat-network')"
                >
                  <span>{{ networkEnabled ? $t('chatMode.online') : $t('chatMode.offline') }}</span>
                </button>
              </div>
              <div
                v-else
                class="agent-type-switcher work-mode-switcher"
                :class="{ 'is-disabled': workModeLocked }"
              >
                <button
                  ref="workModeTriggerEl"
                  type="button"
                  class="agent-type-switcher__btn"
                  @click.stop="$emit('toggle-work-mode-menu')"
                  :disabled="!isConnected || workModeLocked"
                  :aria-expanded="workModeMenuOpen"
                  aria-haspopup="true"
                  :title="
                    workModeLocked ? $t('input.workModeLockedTitle') : $t('input.workModeTitle')
                  "
                >
                  <span>{{ workModeLabel }}</span>
                  <svg
                    class="agent-type-switcher__caret"
                    :class="{ open: workModeMenuOpen }"
                    viewBox="0 0 10 10"
                    aria-hidden="true"
                  >
                    <path
                      d="M2.75 3.75L5 6.25L7.25 3.75"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    />
                  </svg>
                </button>
                <UiMenu
                  :open="!!workModeMenuOpen && !workModeLocked"
                  :anchor="workModeTriggerEl"
                  :items="workModeMenuItems"
                  :value="currentWorkMode"
                  :label="$t('input.workModeTitle')"
                  @select="$emit('change-work-mode', $event)"
                  @close="$emit('close-work-mode-menu')"
                />
              </div>
            </div>
            <div class="input-actions-right">
              <VoiceControls :voice="voice" />
              <button
                type="button"
                class="stadium-btn send-btn"
                :title="sendButtonTitle"
                :aria-label="sendButtonTitle"
                @click="requestSendOrStop"
                :disabled="sendButtonDisabled"
              >
                <span v-if="showStopIcon" class="stop-icon"></span>
                <span v-else class="send-icon"></span>
              </button>
            </div>
          </div>
        </div>
      </div>
      <QuickMenu
        v-if="!chatMode"
        :open="quickMenuOpen"
        :is-connected="isConnected"
        :uploading="uploading"
        :streaming-message="streamingMessage"
        :model-options="modelOptions"
        :current-model-key="currentModelKey"
        :tool-menu-open="toolMenuOpen"
        :tool-settings="toolSettings"
        :tool-settings-loading="toolSettingsLoading"
        :settings-open="settingsOpen"
        :compressing="compressing"
        :current-conversation-id="currentConversationId"
        :icon-style="iconStyle"
        :tool-category-icon="toolCategoryIcon"
        :block-tool-toggle="blockToolToggle"
        :execution-mode-enabled="executionModeEnabled"
        :goal-running="goalRunning"
        :goal-progress="goalProgress"
        @quick-upload="triggerQuickUpload"
        @pick-images="$emit('pick-images')"
        @pick-video="$emit('pick-video')"
        @toggle-tool-menu="$emit('toggle-tool-menu')"
        @toggle-settings="$emit('toggle-settings')"
        @update-tool-category="(id, enabled) => $emit('update-tool-category', id, enabled)"
        @realtime-terminal="$emit('realtime-terminal')"
        @toggle-token-panel="(val) => $emit('toggle-token-panel', val)"
        @compress-conversation="$emit('compress-conversation')"
        @toggle-approval-panel="toggleApprovalPanel"
        @open-review="$emit('open-review')"
        @open-path-authorization="$emit('open-path-authorization')"
        @open-command-blocking="$emit('open-command-blocking')"
        @toggle-goal-mode="$emit('toggle-goal-mode')"
      />
      <div v-if="!chatMode" class="permission-switcher" @click.stop>
        <button
          type="button"
          class="permission-switcher__btn"
          :disabled="!isConnected || streamingMessage"
          @click="$emit('open-versioning-dialog')"
        >
          <span>{{ $t('input.versionControl') }}</span>
        </button>
        <div ref="permissionBlockEl" class="permission-switcher__block">
          <button
            type="button"
            class="permission-switcher__btn"
            :disabled="!isConnected"
            aria-haspopup="true"
            :aria-expanded="permissionMenuOpen"
            :title="
              permissionLockedByPlan
                ? $t('input.permissionLockedByPlanTitle')
                : executionLockedByRestricted
                  ? $t('input.executionLockedRestrictedTitle')
                  : ''
            "
            @click="$emit('toggle-permission-menu')"
          >
            <svg
              v-if="permissionLockedByPlan || executionLockedByRestricted"
              class="permission-switcher__lock"
              xmlns="http://www.w3.org/2000/svg"
              viewBox="0 0 24 24"
              width="12"
              height="12"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <rect width="18" height="11" x="3" y="11" rx="2" ry="2" />
              <path d="M7 11V7a5 5 0 0 1 10 0v4" />
            </svg>
            <span>{{ currentPermissionLabel }}</span>
            <span
              v-if="executionModeEnabled"
              class="permission-switcher__exec"
              :class="{ 'permission-switcher__exec--warn': currentExecutionMode === 'direct' }"
              >{{ currentExecutionShortLabel }}</span
            >
            <svg
              class="permission-switcher__caret"
              :class="{ open: permissionMenuOpen }"
              viewBox="0 0 10 10"
              aria-hidden="true"
            >
              <path
                d="M2.75 3.75L5 6.25L7.25 3.75"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>
          <transition name="composer-pop-up">
            <div
              v-if="permissionMenuOpen"
              ref="permissionMenuEl"
              class="permission-switcher__menu"
              :class="{
                'permission-switcher__menu--split': executionModeEnabled,
                'permission-switcher__menu--centered': permissionMenuCentered
              }"
              :style="
                permissionMenuCentered
                  ? { left: permissionMenuCenteredLeft, right: 'auto' }
                  : undefined
              "
            >
              <div
                class="permission-switcher__group"
                :class="{ 'permission-switcher__group--disabled': permissionLockedByPlan }"
              >
                <div class="permission-switcher__group-title">
                  {{ $t('input.permissionGroup')
                  }}<span v-if="permissionLockedByPlan" class="permission-switcher__group-lock">{{
                    $t('input.planModeLocked')
                  }}</span>
                </div>
                <button
                  v-for="option in permissionOptions"
                  :key="`permission-${option.value}`"
                  type="button"
                  class="permission-switcher__item"
                  :class="{ active: option.value === currentPermissionMode }"
                  :disabled="permissionLockedByPlan"
                  @click="$emit('change-permission-mode', option.value)"
                >
                  <span class="permission-switcher__item-label">{{ $t(option.labelKey) }}</span>
                  <span class="permission-switcher__item-desc">{{
                    $t(option.descriptionKey)
                  }}</span>
                  <UiIcon
                    v-if="option.value === currentPermissionMode"
                    name="check"
                    class="permission-switcher__item-check"
                  />
                </button>
              </div>
              <div
                v-if="executionModeEnabled"
                class="permission-switcher__group"
                :class="{ 'permission-switcher__group--disabled': executionModeLocked }"
              >
                <div class="permission-switcher__group-title">
                  {{ $t('input.executionEnv') }}
                  <span v-if="permissionLockedByPlan" class="permission-switcher__group-lock">{{
                    $t('input.planModeLocked')
                  }}</span>
                  <span
                    v-else-if="executionLockedByRestricted"
                    class="permission-switcher__group-lock"
                    >{{ $t('input.restrictedModeLocked') }}</span
                  >
                </div>
                <button
                  v-for="option in executionModeOptions"
                  :key="`execution-${option.value}`"
                  type="button"
                  class="permission-switcher__item"
                  :class="{ active: option.value === currentExecutionMode }"
                  :disabled="executionModeLocked"
                  @click="$emit('change-execution-mode', option.value)"
                >
                  <span
                    class="permission-switcher__item-label"
                    :class="{ 'permission-switcher__item-label--warn': option.value === 'direct' }"
                    >{{ $t(option.labelKey) }}</span
                  >
                  <span class="permission-switcher__item-desc">{{
                    $t(option.descriptionKey)
                  }}</span>
                  <UiIcon
                    v-if="option.value === currentExecutionMode"
                    name="check"
                    class="permission-switcher__item-check"
                  />
                </button>
              </div>
              <div
                v-if="networkPermissionEnabled"
                class="permission-switcher__group"
                :class="{
                  'permission-switcher__group--disabled': currentExecutionMode === 'direct'
                }"
              >
                <div class="permission-switcher__group-title">
                  {{ $t('input.networkPermission') }}
                </div>
                <button
                  v-for="option in networkPermissionOptions"
                  :key="`network-${option.value}`"
                  type="button"
                  class="permission-switcher__item"
                  :class="{ active: option.value === currentNetworkPermission }"
                  :disabled="currentExecutionMode === 'direct'"
                  @click="$emit('change-network-permission', option.value)"
                >
                  <span
                    class="permission-switcher__item-label"
                    :class="{ 'permission-switcher__item-label--warn': option.value === 'full' }"
                    >{{ $t(option.labelKey) }}</span
                  >
                  <span class="permission-switcher__item-desc">{{
                    $t(option.descriptionKey)
                  }}</span>
                  <UiIcon
                    v-if="option.value === currentNetworkPermission"
                    name="check"
                    class="permission-switcher__item-check"
                  />
                </button>
              </div>
              <RemoteEnvironmentSettings
                v-if="currentHostWorkspaceId && currentConversationId && !chatMode"
                :workspace="currentHostWorkspaceId"
                :conversation="currentConversationId"
                :locked="executionModeLocked"
                @resize="updatePermissionMenuPosition"
              />
            </div>
          </transition>
        </div>
      </div>
      <div
        ref="quotaSwitcherEl"
        class="context-usage-switcher"
        :class="{ 'context-usage-switcher--quota-open': quotaCardOpen && quotaVisible }"
        @click.stop
        @pointerenter="handleQuotaPointerEnter"
        @pointerleave="handleQuotaPointerLeave"
        @focusin="handleQuotaFocusIn"
        @focusout="handleQuotaFocusOut"
        @keydown.esc.stop="closeQuotaCard()"
      >
        <button
          type="button"
          class="context-usage-switcher__btn"
          :disabled="!isConnected"
          :aria-haspopup="quotaVisible ? 'dialog' : undefined"
          :aria-expanded="quotaVisible ? quotaCardOpen : undefined"
          :aria-label="quotaVisible ? quotaTitle : undefined"
          @click="handleQuotaTriggerClick"
        >
          <span
            class="context-usage-ring"
            :style="{
              '--context-progress': `${contextUsagePercent}%`,
              '--context-ring-color': contextUsageColor
            }"
            aria-hidden="true"
          >
            <span class="context-usage-ring__inner"></span>
          </span>
        </button>
        <div
          v-if="quotaVisible && quotaCardOpen"
          class="context-usage-switcher__quota-popover"
          :class="{ 'context-usage-switcher__quota-popover--pinned': quotaCardPinned }"
        >
          <SubscriptionQuotaCard
            :title="quotaTitle"
            :account-label="quotaAccountLabel"
            :windows="quotaWindows"
            :loading="quotaLoading"
            :error="quotaError"
            :context-percent-label="contextUsagePercentLabel"
            :context-text="contextUsageCompactText"
            :show-bars="quotaCardPinned"
            :context-editable="compressLimitEditable"
            @edit-context="openCompressLimitDialog"
          />
        </div>
        <button
          v-if="!quotaVisible"
          type="button"
          class="context-usage-switcher__tooltip"
          :class="{ 'context-usage-switcher__tooltip--editable': compressLimitEditable }"
          :aria-label="$t('input.compressLimitEdit')"
          @click.stop="openCompressLimitDialog"
        >
          <span>{{ $t('input.usedPercent', { n: contextUsagePercentLabel }) }}</span>
          <span class="context-usage-switcher__limit">{{ contextUsageCompactText }}</span>
        </button>
        <CompressLimitDialog
          :open="compressLimitDialogOpen"
          :value="deepCompressLimit"
          :saving="compressLimitSaving"
          :error="compressLimitError"
          @close="closeCompressLimitDialog"
          @save="saveCompressLimit"
        />
      </div>
    </div>
    <HostFilePicker
      v-if="!chatMode"
      :open="hostFilePickerOpen"
      :workspace-id="currentHostWorkspaceId || ''"
      :attached="selectedFiles || []"
      @close="hostFilePickerOpen = false"
      @select="selectHostFiles"
    />
    <WorktreeDialog
      v-if="!chatMode"
      :open="worktreeDialogOpen"
      :remote-binding-id="remoteTarget?.id"
      :conversation-id="currentConversationId"
      :workspace-id="currentHostWorkspaceId || ''"
      :busy="streamingMessage || compressing"
      @close="closeWorktreeDialog"
      @changed="emit('worktree-changed')"
    />
  </div>
</template>

<script setup lang="ts">
import { vOverflowTip } from '@/components/ui/overflowTip';
import { vStatusLayout } from './statusLayout';
import { fileNameParts } from '@/utils/fileNameParts';
import { onMounted, onBeforeUnmount, ref, watch, nextTick, computed } from 'vue';
import { browserLocation } from '@/utils/browserLocation';
import VoiceControls from './voice/VoiceControls.vue';
import VoicePreview from './voice/VoicePreview.vue';
import { richTextTarget } from './voice/richTextTarget';
import { useVoiceInput } from '@/composables/useVoiceInput';
import { EditorContent, useEditor, type JSONContent } from '@tiptap/vue-3';
import StarterKit from '@tiptap/starter-kit';
import Mention from '@tiptap/extension-mention';
import Placeholder from '@tiptap/extension-placeholder';
import { TextSelection } from 'prosemirror-state';
import QuickMenu from '@/components/input/QuickMenu.vue';
import SlashMenuList from './SlashMenuList.vue';
import { slashToken } from './slashToken';
import ComposerApprovalDock from '@/components/input/ComposerApprovalDock.vue';
import { useComputerApproval } from '@/components/computer-use/useComputerApproval';
import WorktreeMenu from '@/components/input/WorktreeMenu.vue';
import WorktreeDialog from '@/components/input/WorktreeDialog.vue';
import HostFilePicker from '@/components/input/HostFilePicker.vue';
import { useGitWorktreeStore } from '@/stores/gitWorktree';
import RemoteEnvironmentSettings from '@/components/input/RemoteEnvironmentSettings.vue';
import CompressLimitDialog from '@/components/input/CompressLimitDialog.vue';
import {
  needsHumanDecision,
  type ToolApproval,
  type ApprovalReviewRecord
} from '@/components/input/approvalModel';
import FileAtMenu, { type FileAtItem } from '@/components/input/FileAtMenu.vue';
import UiMenu, { type UiMenuItem } from '@/components/ui/UiMenu.vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import FileChips from '@/components/chat/FileChips.vue';
import RollingNumber from '@/components/input/RollingNumber.vue';
import StatusAvatar from '@/components/avatar/StatusAvatar.vue';
import SubscriptionQuotaCard from '@/components/token/SubscriptionQuotaCard.vue';
import { useSubscriptionQuota } from '@/components/token/useSubscriptionQuota';
import type { ModelOption } from '@/stores/model';
import { useConversationTabsStore } from '@/stores/conversationTabs';
import { navigationId } from '@/stores/desktopNavigationTransport';
import { useInputStore } from '@/stores/input';
import { usePersonalizationStore } from '@/stores/personalization';
import { useResourceStore } from '@/stores/resource';
import { useUiStore } from '@/stores/ui';
import { useWorkflowStore } from '@/stores/workflow';
import { withWorkspaceScope, workspaceScopedFetch } from '@/app/methods/workspaceRequestScope';
import { beginAuxiliaryStoreRequest } from '@/app/methods/auxiliaryOwnership';
import { t, currentLocale } from '@/locales';
import { pickComposerPlaceholderKey } from '@/utils/composerPlaceholders';
import { modelInputCapacity } from '@/utils/modelLimits';
import {
  hasEnterModifier,
  modEnterLabel,
  normalizeSendShortcut,
  resolveEnterIntent
} from '@/utils/sendShortcut';

defineOptions({ name: 'InputComposer' });

const emit = defineEmits([
  'update:input-message',
  'compress-limit-updated',
  'toggle-chat-network',
  'input-change',
  'input-focus',
  'input-blur',
  'toggle-quick-menu',
  'send-message',
  'send-or-stop',
  'quick-upload',
  'pick-images',
  'pick-video',
  'toggle-tool-menu',
  'toggle-mode-menu',
  'toggle-model-menu',
  'select-run-mode',
  'select-model',
  'toggle-settings',
  'update-tool-category',
  'realtime-terminal',
  'toggle-token-panel',
  'compress-conversation',
  'toggle-approval-panel',
  'restore-tool-approval',
  'collapse-tool-approval',
  'approve-tool-approval',
  'reject-tool-approval',
  'file-selected',
  'host-files-selected',
  'paste-files',
  'remove-image',
  'remove-video',
  'remove-file',
  'open-review',
  'open-path-authorization',
  'open-command-blocking',
  'toggle-permission-menu',
  'change-permission-mode',
  'change-execution-mode',
  'change-network-permission',
  'open-versioning-dialog',
  'composer-height-change',
  'restore-user-question',
  'restore-plan-approval',
  'toggle-goal-mode',
  'open-goal-dialog',
  'workflow-activated',
  'open-git-changes-panel',
  'disconnect-remote',
  'toggle-work-mode-menu',
  'close-work-mode-menu',
  'change-work-mode',
  'new-conversation',
  'switch-host-workspace',
  'fetch-host-workspaces',
  'show-sub-agents',
  'worktree-changed'
]);

const props = defineProps<{
  chatMode?: boolean;
  networkEnabled?: boolean;
  mediaPreviewUrl?: (path: string) => string;
  inputMessage: string;
  inputIsMultiline: boolean;
  inputIsFocused: boolean;
  isConnected: boolean;
  streamingMessage: boolean;
  inputLocked: boolean;
  uploading: boolean;
  thinkingMode: boolean;
  runMode: 'fast' | 'thinking';
  quickMenuOpen: boolean;
  toolMenuOpen: boolean;
  modeMenuOpen: boolean;
  modelMenuOpen: boolean;
  toolSettings: Array<{ id: string; label: string; enabled: boolean }>;
  toolSettingsLoading: boolean;
  settingsOpen: boolean;
  compressing: boolean;
  currentConversationId: string | null;
  iconStyle: (key: string) => Record<string, string>;
  toolCategoryIcon: (categoryId: string) => string;
  modelOptions: Array<{
    key: string;
    label: string;
    description: string;
    disabled?: boolean;
    supportsImage?: boolean;
    supportsVideo?: boolean;
    contextWindow?: number | null;
    maxInputTokens?: number | null;
    /** ChatGPT 订阅模型标记（额度卡片只对精确命中的模型显示） */
    isChatgptModel?: boolean;
    /** 提供商/账号标识；codex 模型此处为 OAuth 账号 id */
    providerId?: string | null;
  }>;
  currentModelKey: string;
  selectedImages?: string[];
  selectedFiles?: string[];
  selectedVideos?: string[];
  mediaUploading?: boolean;
  blockUpload?: boolean;
  blockToolToggle?: boolean;
  blockRealtimeTerminal?: boolean;
  blockTokenPanel?: boolean;
  blockCompressConversation?: boolean;
  blockConversationReview?: boolean;
  currentPermissionMode: 'readonly' | 'approval' | 'auto_approval' | 'unrestricted';
  permissionMenuOpen: boolean;
  permissionOptions: Array<{
    value: string;
    labelKey: string;
    descriptionKey: string;
    descriptionKeyProject?: string;
  }>;
  executionModeEnabled?: boolean;
  currentExecutionMode?: 'sandbox' | 'direct';
  executionModeOptions?: Array<{ value: string; labelKey: string; descriptionKey: string }>;
  networkPermissionEnabled?: boolean;
  currentNetworkPermission?: 'restricted' | 'full';
  networkPermissionOptions?: Array<{ value: string; labelKey: string; descriptionKey: string }>;
  currentContextTokens: number;
  contextTokenLimit?: number;
  versioningEnabled?: boolean;
  projectGitSummary?: {
    has_git?: boolean;
    project_name?: string;
    project_path?: string;
    branch?: string;
    additions?: number;
    deletions?: number;
    binding_error?: string;
    remote?: { id: string; device: string; workspace: string };
  } | null;
  userQuestionMinimized?: boolean;
  pendingUserQuestionCount?: number;
  planApprovalMinimized?: boolean;
  pendingPlanApprovalCount?: number;
  toolApprovals?: ToolApproval[];
  decidingApprovalIds?: string[];
  approvalPanelCollapsed?: boolean;
  approvalReviewRecords?: ApprovalReviewRecord[];
  goalModeArmed?: boolean;
  goalRunning?: boolean;
  goalProgress?: Record<string, any> | null;
  /** 当前运行模式（plan/ask/execute） */
  currentWorkMode?: 'plan' | 'ask' | 'execute';
  /** 运行模式菜单是否展开 */
  workModeMenuOpen?: boolean;
  /** 运行模式选项 */
  workModeOptions?: Array<{ value: string; labelKey: string; descriptionKey: string }>;
  /** Host 工作区列表（/菜单「切换工作区」数据源） */
  hostWorkspaces?: Array<{
    workspace_id: string;
    label: string;
    path?: string;
    is_current?: boolean;
    running_task_count?: number;
  }>;
  /** 当前工作区 id */
  currentHostWorkspaceId?: string;
  /** 工作区切换进行中 */
  hostWorkspaceSwitching?: boolean;
  /** 工作区文案类型：workspace=显示工作区切换项；null=不显示 */
  workspaceKind?: 'workspace' | null;
  /**
   * 主对话是否空闲（composerBusy 可能是 true，但只是因为后台子智能体在跑）。
   * 多智能体模式下，若主对话空闲，输入栏应处于“正常发送”状态，不是“停止”状态。
   */
  mainChatIdle?: boolean;
  /** 未终结子实例数量；点击状态栏按钮展开快捷窗口中的子智能体卡片。 */
  subAgentCount?: number;
  terminalCount?: number;
  avatarStatus?: {
    mode: string;
    toolKeys?: string[];
    toolTexts?: string[];
    text: string;
    tracking?: boolean;
    /** true 时表示当前文案是「等待 API 响应…」。 */
    apiWaiting?: boolean;
  } | null;
  /** 对话级深压缩阈值（Chat 模式由 ChatShell 传入；Agent 读 resource store） */
  compressLimit?: number;
  /** 任务运行中不可编辑（后端也会拒绝写入） */
  compressLimitReadonly?: boolean;
}>();

const inputStore = useInputStore();
const personalizationStore = usePersonalizationStore();
const resourceStore = useResourceStore();

const inputAreaRoot = ref<HTMLElement | null>(null);
const stadiumShellOuter = ref<HTMLElement | null>(null);
const compactInputShell = ref<HTMLElement | null>(null);
const stadiumInput = ref<HTMLTextAreaElement | null>(null);
const fileUploadInput = ref<HTMLInputElement | null>(null);
const hostFilePickerOpen = ref(false);
function openFileAttachmentPicker() {
  fileAtPickerActive.value = false;
  if (window.astrionFileAttachments || props.chatMode) {
    fileUploadInput.value?.click();
  } else if (props.currentHostWorkspaceId) {
    hostFilePickerOpen.value = true;
  }
}
function selectHostFiles(paths: string[]) {
  if (!hostFilePickerOpen.value) return;
  hostFilePickerOpen.value = false;
  emit('host-files-selected', paths);
}
watch(
  () => [props.currentHostWorkspaceId, props.currentConversationId],
  () => {
    hostFilePickerOpen.value = false;
  }
);
const baselineComposerVisualHeight = ref<number>(0);
type SkillItem = { name: string; description: string; path: string };
type SlashMenuMode =
  | 'root'
  | 'skills'
  | 'workflows'
  | 'theme'
  | 'permission'
  | 'execution'
  | 'model'
  | 'run-mode'
  | 'network'
  | 'work-mode'
  | 'workspace';
type SlashMenuItem = {
  current?: boolean;
  id: string;
  label: string;
  description: string;
  disabled?: boolean;
  action?: () => void;
  mode?: SlashMenuMode;
  skill?: SkillItem;
};
type WorkflowItem = {
  name: string;
  description: string;
  source: string;
  updatedAt: string;
  nodeCount: number;
};
const availableSkills = ref<SkillItem[]>([]);
const selectedSkillRefs = ref<SkillItem[]>([]);
const skillsLoaded = ref(false);
const skillsLoading = ref(false);
const skillSlashOpen = ref(false);
const skillSlashQuery = ref('');
const skillSlashActiveIndex = ref(0);
const slashMenuView = ref<InstanceType<typeof SlashMenuList>>();
const skillSlashList = computed(() => slashMenuView.value?.list);
const slashMenuMode = ref<SlashMenuMode>('root');
const slashMenuParentIndex = ref(0);
const slashMenuTransitioning = ref(false);
const slashHighlightTop = ref(4);
/** 手动滚动后切到鼠标 hover 模式，隐藏 JS 高亮条 */
const slashManualScrolled = ref(false);
/** skills 子菜单进入来源：typed=键入 // 直达（跟随斜杠数退回 root）；menu=root 菜单点入（不跟随） */
const slashSkillsEntrySource = ref<'typed' | 'menu' | null>(null);
/** Escape 从 // 直达的 skills 退回 root 后，抑制本次 token 存续期间的自动重进 */
const slashDoubleSlashSuppressed = ref(false);
const workflowStore = useWorkflowStore();
const availableWorkflows = ref<WorkflowItem[]>([]);
const workflowsLoaded = ref(false);
const workflowsLoading = ref(false);
const workflowActionPending = ref(false);
let slashAnimId: number | null = null;
/** 动画真正进行中（比 animId 更可靠，可覆盖 rAF 结束后的延迟 scroll 事件） */
let slashAnimating = false;
/** 记录最近一次动画的目标 scrollTop 和结束时间，用于过滤动画后的延迟 scroll 事件 */
let lastSlashAnimatedScroll: number | null = null;
let lastSlashAnimationEndTime = 0;

const fileAtMenuRef = ref<InstanceType<typeof FileAtMenu> | null>(null);
const fileAtOpen = ref(false);
const fileAtTransitioning = ref(false);
const fileAtQuery = ref<string | null>(null);
const fileAtActiveIndex = ref(0);
const fileAtItems = ref<FileAtItem[]>([]);
const fileAtLoading = ref(false);
const fileAtMenuStyle = ref<Record<string, string>>({});
const fileAtPickerActive = ref(false);
let fileAtSearchTimer: number | null = null;

const avatarPokeText = ref('');
let avatarPokeTimer: number | null = null;
/** 戳头像随机文案（响应式：随语言切换刷新） */
const avatarPokeTexts = computed(() => {
  void currentLocale.value;
  return [
    t('input.pokeStop'),
    t('input.pokeHalt'),
    t('input.pokeDontPoke'),
    t('input.pokeOops'),
    t('input.pokeYouPokedMe'),
    t('input.pokeGentle'),
    t('input.pokeNotButton'),
    t('input.pokeNoClicking'),
    t('input.pokeWhimper'),
    t('input.pokeHexagonHurt'),
    t('input.pokeDeform'),
    t('input.pokeNervous'),
    t('input.pokePretendCalm'),
    t('input.pokeTokensFell'),
    t('input.pokeContextMessy'),
    t('input.pokeAntiPokeFailed'),
    t('input.pokeSystemHint'),
    t('input.pokeWarning'),
    t('input.pokeRemembered'),
    t('input.pokePokeBack')
  ];
});

const slashHighlightStyle = computed(() => {
  if (slashManualScrolled.value) return { display: 'none' };
  const isFirst = skillSlashActiveIndex.value === 0 && skillSlashList.value?.scrollTop === 0;
  return {
    top: `${slashHighlightTop.value}px`,
    ...(isFirst
      ? {
          borderTopLeftRadius: 'calc(var(--skill-slash-radius) - var(--skill-slash-gap))',
          borderTopRightRadius: 'calc(var(--skill-slash-radius) - var(--skill-slash-gap))'
        }
      : {})
  };
});

const animateSlash = (element: HTMLElement, targetScroll: number) => {
  const interrupted = slashAnimId !== null;
  if (interrupted) {
    cancelAnimationFrame(slashAnimId);
  }
  slashAnimating = true;
  lastSlashAnimatedScroll = targetScroll;
  const startScroll = element.scrollTop;
  const startHighlight = slashHighlightTop.value;
  const distScroll = targetScroll - startScroll;
  const targetHighlight = 4 + skillSlashActiveIndex.value * 31 - targetScroll;
  const distHighlight = targetHighlight - startHighlight;
  const duration = interrupted ? 60 : 180;
  const startTime = performance.now();

  const step = (now: number) => {
    // rAF 第一帧的 now 偶尔会早于 startTime，导致 progress 为负、scrollTop 反向抖动
    const elapsed = Math.max(0, now - startTime);
    const progress = Math.min(elapsed / duration, 1);
    const eased = 1 - Math.pow(1 - progress, 3);
    element.scrollTop = startScroll + distScroll * eased;
    slashHighlightTop.value = startHighlight + distHighlight * eased;
    if (progress < 1) {
      slashAnimId = requestAnimationFrame(step);
    } else {
      slashAnimId = null;
      slashAnimating = false;
      lastSlashAnimationEndTime = performance.now();
    }
  };
  slashAnimId = requestAnimationFrame(step);
};

/** 手动滚动时切到鼠标 hover 模式，不再跟踪键盘选中 */
const onSlashScroll = () => {
  if (slashAnimating || slashAnimId !== null) return;
  const list = skillSlashList.value;
  if (!list) return;
  const now = performance.now();
  // 动画结束后的延迟 scroll 事件：scrollTop 与动画目标一致，说明是动画尾声，忽略
  if (
    lastSlashAnimatedScroll !== null &&
    now - lastSlashAnimationEndTime < 150 &&
    Math.abs(list.scrollTop - lastSlashAnimatedScroll) < 1
  ) {
    return;
  }
  slashManualScrolled.value = true;
};

let composerResizeObserver: ResizeObserver | null = null;
let syncingEditorFromProps = false;

const formatImageName = (path: string): string => {
  if (!path) return '';
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
};

const previewImage = (path: string) => {
  const url = getPreviewUrl(path);
  if (!url) return;
  useUiStore().openImagePreview({ url, name: formatImageName(path) });
};

const getPreviewUrl = (path: string): string => {
  if (!path) return '';
  if (props.chatMode) return props.mediaPreviewUrl?.(path) || '';
  return withWorkspaceScope(`/api/gui/files/download?path=${encodeURIComponent(path)}`);
};

const applyLineMetrics = (lines: number, multiline: boolean) => {
  inputStore.setInputLineCount(lines);
  inputStore.setInputMultiline(multiline);
};

const gitWorktreeStore = useGitWorktreeStore();
// 状态栏常驻，不再受个人设置开关控制：有 git 时展示项目/分支/改动，没有 git 时只展示工作区名。
const remoteTarget = computed(() => props.projectGitSummary?.remote);
function disconnectRemote() {
  const id = remoteTarget.value?.id;
  if (id) emit('disconnect-remote', id);
  closeProjectGitMenu();
}
const projectGitSummaryForRender = computed(() => {
  const summary = props.projectGitSummary;
  if (!summary?.has_git) {
    return null;
  }
  const projectName = String(summary.project_name || '').trim();
  const branch = String(summary.branch || '').trim();
  if (!projectName || !branch) {
    return null;
  }
  const result = {
    projectName,
    projectPath: String(summary.project_path || '').trim(),
    // detached 工作树没有分支名，必须显式显示 HEAD，不能回退成主仓库分支。
    branch:
      !remoteTarget.value &&
      gitWorktreeStore.enabled &&
      (gitWorktreeStore.branch || gitWorktreeStore.head)
        ? gitWorktreeStore.branch || `detached @ ${String(gitWorktreeStore.head).slice(0, 7)}`
        : branch,
    additions: Math.max(0, Number(summary.additions || 0)),
    deletions: Math.max(0, Number(summary.deletions || 0))
  };
  return result;
});

// Keep an open manual tool decision in place. An application prompt takes
// precedence over read-only history and automatically reviewed requests.
const appPermission = useComputerApproval(() => {
  if (props.chatMode || props.projectGitSummary?.remote) return null;
  if (!props.approvalPanelCollapsed && props.toolApprovals?.some(needsHumanDecision)) return null;
  return { workspace: props.currentHostWorkspaceId, conversation: props.currentConversationId };
});
const { application } = appPermission;
const dockCollapsed = computed(() =>
  application.value ? appPermission.collapsed.value : !!props.approvalPanelCollapsed
);
function toggleApprovalPanel() {
  if (!application.value) emit('toggle-approval-panel');
  else if (dockCollapsed.value) appPermission.restore();
  else appPermission.collapse();
}

// A generation belongs to one visible conversation, including repeated visits to the same id.
const vaultPrompt = ref<{ id: string; origin: string; username: string; update: boolean } | null>(
  null
);
const vaultBusy = ref(false);
let vaultGeneration = 0;
const vaultRequestOwner = {};
let ownsVaultPrompt: () => boolean = () => false;
let vaultTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  [
    () => props.chatMode,
    () => props.currentConversationId,
    () => props.currentHostWorkspaceId,
    () => props.projectGitSummary?.remote
  ],
  ([chat, conversation, , remote], _old, onCleanup) => {
    const generation = ++vaultGeneration;
    vaultPrompt.value = null;
    ownsVaultPrompt = () => false;
    vaultBusy.value = false;
    if (vaultTimer) clearTimeout(vaultTimer);
    if (chat || !conversation || remote || (window as any).astrionBrowser) return;
    let active = true;
    const poll = async () => {
      if (vaultBusy.value || document.hidden) {
        if (active && generation === vaultGeneration) vaultTimer = setTimeout(poll, 2000);
        return;
      }
      if (!ownsVaultPrompt()) vaultPrompt.value = null;
      const ownsView = beginAuxiliaryStoreRequest(vaultRequestOwner, 'vault-prompt', conversation);
      try {
        const response = await workspaceScopedFetch(
          `/api/browser-vault?conversation_id=${encodeURIComponent(conversation)}`,
          { cache: 'no-store' }
        );
        const data = await response.json();
        if (active && generation === vaultGeneration && ownsView() && data?.success) {
          if (!data.linux || !data.available) {
            vaultPrompt.value = null;
            return;
          }
          vaultPrompt.value = data.vaultAvailable !== false ? data.prompt || null : null;
          ownsVaultPrompt = ownsView;
        }
      } catch {
        /* Retry on the next poll. */
      }
      if (active && generation === vaultGeneration) vaultTimer = setTimeout(poll, 2000);
    };
    void poll();
    onCleanup(() => {
      active = false;
      if (vaultTimer) clearTimeout(vaultTimer);
    });
  },
  { immediate: true, flush: 'sync' }
);
const passwordDockVisible = computed(
  () =>
    !!vaultPrompt.value &&
    !application.value &&
    !(props.toolApprovals || []).length &&
    !skillSlashMenuOpen.value &&
    !fileAtOpen.value &&
    !props.quickMenuOpen
);
async function decideVaultPrompt(action: 'accept' | 'dismiss') {
  const prompt = vaultPrompt.value;
  const conversation = props.currentConversationId;
  const generation = vaultGeneration;
  if (!prompt || !conversation || vaultBusy.value || !ownsVaultPrompt()) return;
  const ownsDecision = ownsVaultPrompt;
  vaultBusy.value = true;
  try {
    const response = await workspaceScopedFetch('/api/browser-vault', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ action, conversation_id: conversation, id: prompt.id })
    });
    const data = await response.json();
    if (generation !== vaultGeneration || !ownsDecision() || vaultPrompt.value?.id !== prompt.id)
      return;
    if (!response.ok || !data?.success) throw new Error('vault decision failed');
    vaultPrompt.value = null;
  } catch {
    if (generation === vaultGeneration && ownsDecision()) {
      useUiStore().pushToast({ title: t('browser.vaultError'), type: 'error' });
    }
  } finally {
    if (generation === vaultGeneration) vaultBusy.value = false;
  }
}
onBeforeUnmount(() => {
  vaultGeneration++;
  if (vaultTimer) clearTimeout(vaultTimer);
});

// Typed / and @ menus temporarily own the composer slot. Requests remain pending.
const approvalPanelTransitioning = ref(false);
const approvalDockVisible = computed(
  () =>
    !props.chatMode &&
    !skillSlashMenuOpen.value &&
    !fileAtOpen.value &&
    !props.quickMenuOpen &&
    (!!application.value || !props.approvalPanelCollapsed || !!props.toolApprovals?.length)
);
const approvalExpanded = computed(
  () => (approvalDockVisible.value && !dockCollapsed.value) || passwordDockVisible.value
);
// 审批面板收起且仍有待人工决定的请求：按钮内嵌在状态栏里，状态栏因此单独出现（无 git 时也一样）。
// AI 审核中、人工已批准等待自动审核、自动单闸等无需人工的条目不再常驻入口。
const approvalRestoreVisible = computed(
  () =>
    !props.chatMode &&
    dockCollapsed.value &&
    (!!application.value || (props.toolApprovals || []).some(needsHumanDecision))
);

// 无 git 时状态栏左侧只显示当前工作区名。
const statusWorkspaceLabel = computed(() => {
  const workspaceId = String(props.currentHostWorkspaceId || '').trim();
  if (!workspaceId) return '';
  const list = Array.isArray(props.hostWorkspaces) ? props.hostWorkspaces : [];
  const current = list.find((ws) => String(ws.workspace_id || '') === workspaceId);
  return String(current?.label || '').trim();
});

// 状态栏常驻（Agent 模式）：有无 git 都在，属于输入栏的一部分，首帧与输入栏同时出现，
// 不会再出现「输入栏先渲染、状态栏随后补一段进场动画」的错位。
// 只有主动呼出的临时层（/ 菜单、@ 菜单、快捷菜单、审批面板展开）会让位，让位与恢复沿用原有动画。
const floatingStatusVisible = computed(() => {
  if (props.chatMode) return false;
  if (
    skillSlashMenuOpen.value ||
    fileAtOpen.value ||
    props.quickMenuOpen ||
    approvalExpanded.value
  ) {
    return false;
  }
  return true;
});

const showComposerAvatar = computed(() => {
  if (skillSlashMenuOpen.value || fileAtOpen.value || props.quickMenuOpen || approvalExpanded.value)
    return false;
  return !!props.avatarStatus;
});

const composerAvatarText = computed(() => {
  if (!props.avatarStatus) return '';
  // 头像旁边显示 tool 模式的 intent 文案以及 think 模式的提示
  if (props.avatarStatus.mode === 'tool' || props.avatarStatus.mode === 'think') {
    return props.avatarStatus.text || '';
  }
  // API 等待是当前真实状态；工具间隙不保留上一次的 intent。
  // 后台计数/随机等待文案仍由消息区展示。
  if (props.avatarStatus.mode === 'work' && props.avatarStatus.apiWaiting) {
    return props.avatarStatus.text || '';
  }
  return '';
});

// 当前状态的文字改变时播放过渡。
const composerAvatarTextKey = computed(() => `avatar-text-${composerAvatarText.value}`);

const projectGitMenuOpen = ref<null | 'project' | 'branch'>(null);

const worktreeDialogOpen = ref(false);
const worktreeMenuRef = ref<{ focus: () => void } | null>(null);

/** 弹窗常驻挂在输入栏根节点，不跟随项目/分支弹出菜单的存活。 */
const openWorktreeDialog = () => {
  worktreeDialogOpen.value = true;
};

const closeWorktreeDialog = () => {
  worktreeDialogOpen.value = false;
  nextTick(() => worktreeMenuRef.value?.focus());
};

watch(
  () => remoteTarget.value?.id,
  () => {
    worktreeDialogOpen.value = false;
  }
);

const closeProjectGitMenu = () => {
  projectGitMenuOpen.value = null;
};

const toggleProjectGitMenu = (menu: 'project' | 'branch') => {
  projectGitMenuOpen.value = projectGitMenuOpen.value === menu ? null : menu;
};

const copyTextToClipboard = async (text: string) => {
  const value = String(text || '').trim();
  if (!value || typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
    return;
  }
  await navigator.clipboard.writeText(value);
  closeProjectGitMenu();
};

const copyProjectPath = () => {
  copyTextToClipboard(projectGitSummaryForRender.value?.projectPath || '');
};

const copyProjectBranch = () => {
  copyTextToClipboard(projectGitSummaryForRender.value?.branch || '');
};

const openProjectInFileManager = async () => {
  try {
    await fetch('/api/project/open-in-file-manager', { method: 'POST' });
  } catch (error) {
    console.warn('打开项目文件管理器失败:', error);
  } finally {
    closeProjectGitMenu();
  }
};

const findSlashToken = () => {
  const instance = editor.value;
  if (!instance) return null;
  const { state } = instance;
  const { $from } = state.selection;
  const beforeInLine = $from.parent.textBetween(0, $from.parentOffset, '\n', '\n');
  return slashToken(beforeInLine, $from.pos);
};

const findAtToken = () => {
  const instance = editor.value;
  if (!instance) return null;
  const { state } = instance;
  const { $from } = state.selection;
  const beforeInLine = $from.parent.textBetween(0, $from.parentOffset, '\n', '\n');
  const match = /(^|[ \n])@([^\s@]*)$/.exec(beforeInLine);
  if (!match) return null;
  const query = match[2] || '';
  const start = $from.pos - query.length - 1;
  const end = $from.pos;
  return {
    start,
    end,
    query,
    charStart: start
  };
};

const closeSlashMenu = () => {
  if (slashAnimId !== null) {
    cancelAnimationFrame(slashAnimId);
    slashAnimId = null;
  }
  slashAnimating = false;
  lastSlashAnimatedScroll = null;
  lastSlashAnimationEndTime = 0;
  skillSlashOpen.value = false;
  skillSlashQuery.value = '';
  skillSlashActiveIndex.value = 0;
  slashMenuMode.value = 'root';
  slashMenuParentIndex.value = 0;
  slashHighlightTop.value = 4;
  slashManualScrolled.value = false;
  slashSkillsEntrySource.value = null;
  slashDoubleSlashSuppressed.value = false;
};

const closeFileAtMenu = () => {
  fileAtOpen.value = false;
  fileAtQuery.value = null;
  fileAtActiveIndex.value = 0;
  fileAtItems.value = [];
  fileAtLoading.value = false;
  // 不清空定位：退出动画期间菜单仍需停在原位收回（下次打开会重新计算）
  if (fileAtSearchTimer !== null) {
    window.clearTimeout(fileAtSearchTimer);
    fileAtSearchTimer = null;
  }
};

const clearAvatarPokeText = () => {
  if (avatarPokeTimer !== null) {
    window.clearTimeout(avatarPokeTimer);
    avatarPokeTimer = null;
  }
  avatarPokeText.value = '';
};

const handleAvatarPoke = () => {
  if (!props.avatarStatus || props.avatarStatus.mode !== 'idle') return;
  const texts = avatarPokeTexts.value;
  avatarPokeText.value = texts[Math.floor(Math.random() * texts.length)] || t('input.pokeStop');
  if (avatarPokeTimer !== null) window.clearTimeout(avatarPokeTimer);
  avatarPokeTimer = window.setTimeout(() => {
    avatarPokeText.value = '';
    avatarPokeTimer = null;
  }, 1800);
};

const updateFileAtMenuPosition = (tokenEnd: number) => {
  nextTick(() => {
    const instance = editor.value;
    if (!instance) return;
    try {
      const coords = instance.view.coordsAtPos(tokenEnd);
      const viewportWidth = window.innerWidth;
      const viewportHeight = window.innerHeight;
      // 弹层基座数值（DESIGN.md §6.3）：距光标 5px、离视口 12px，最大高度 min(320, 65dvh)
      const menuWidth = Math.min(320, viewportWidth - 24);
      const gap = 5;
      const edge = 12;
      const preferredHeight = Math.min(320, viewportHeight * 0.65);
      const left = Math.min(Math.max(edge, coords.right), viewportWidth - menuWidth - edge);
      const above = coords.top - edge - gap;
      const below = viewportHeight - coords.bottom - edge - gap;
      // 输入栏在底部，默认向上展开；上方放不下且下方更宽裕时才翻到下方
      const up = above >= Math.min(preferredHeight, 160) || above >= below;
      const maxHeight = Math.max(64, Math.min(preferredHeight, up ? above : below));
      const originX = Math.min(menuWidth, Math.max(0, coords.right - left));
      fileAtMenuStyle.value = {
        left: `${left}px`,
        width: `${menuWidth}px`,
        maxHeight: `${maxHeight}px`,
        ...(up
          ? { bottom: `${viewportHeight - coords.top + gap}px` }
          : { top: `${coords.bottom + gap}px` }),
        // 定位与动画共用同一方向结果：向上展开时从下方 4px 升起，向下时反之（§6.10）
        '--file-at-offset': up ? '4px' : '-4px',
        transformOrigin: `${originX}px ${up ? 'bottom' : 'top'}`
      };
    } catch {
      fileAtMenuStyle.value = {};
    }
  });
};

const fetchProjectFileSearch = async (query: string) => {
  fileAtLoading.value = true;
  try {
    const url = `/api/project/files/search?q=${encodeURIComponent(query)}&limit=50`;
    const response = await fetch(url);
    const data = await response.json().catch(() => ({}));
    if (!response.ok || !data?.success) {
      fileAtItems.value = [];
      return;
    }
    fileAtItems.value = Array.isArray(data?.data?.items) ? data.data.items : [];
  } catch (error) {
    console.warn('[FileAt] 搜索文件失败:', error);
    fileAtItems.value = [];
  } finally {
    fileAtLoading.value = false;
  }
};

const scheduleFileAtSearch = (query: string) => {
  if (fileAtSearchTimer !== null) {
    window.clearTimeout(fileAtSearchTimer);
  }
  fileAtSearchTimer = window.setTimeout(() => {
    void fetchProjectFileSearch(query);
  }, 120);
};

const refreshFileAtState = () => {
  const token = props.chatMode ? null : findAtToken();
  if (!token || !props.isConnected || props.inputLocked) {
    closeFileAtMenu();
    return;
  }
  closeProjectGitMenu();
  const queryChanged = fileAtQuery.value !== token.query;
  fileAtOpen.value = true;
  if (queryChanged || fileAtItems.value.length === 0) {
    fileAtActiveIndex.value = 0;
    fileAtQuery.value = token.query;
    scheduleFileAtSearch(token.query);
  }
  updateFileAtMenuPosition(token.end);
};

const insertFileAtMention = (item: FileAtItem) => {
  const token = findAtToken();
  const instance = editor.value;
  if (!token || !instance) return;
  const { state, view, schema } = instance;
  const mentionType = schema.nodes.mention;
  if (!mentionType) return;
  const mentionNode = mentionType.create({
    id: `file://${item.path}`,
    label: item.name
  });
  let tr = state.tr.delete(token.start, token.end);
  tr = tr.insert(token.start, mentionNode);
  const afterMention = token.start + mentionNode.nodeSize;
  tr = tr.insertText(' ', afterMention);
  tr = tr.setSelection(TextSelection.near(tr.doc.resolve(afterMention + 1)));
  view.dispatch(tr);
  view.focus();
  closeFileAtMenu();
  nextTick(() => {
    adjustTextareaSize();
  });
};

const openFilePickerAndReference = () => {
  closeFileAtMenu();
  fileAtPickerActive.value = true;
  fileUploadInput.value?.click();
};

const selectFileAtItemByIndex = (index: number) => {
  const hasPicker = true;
  if (hasPicker && index === 0) {
    void openFilePickerAndReference();
    return;
  }
  const fileIndex = hasPicker ? index - 1 : index;
  const item = fileAtItems.value[fileIndex];
  if (!item) return;
  // 图片与其它文件一样插入引用；工作区图片选择窗口已移除（发送图片只走本机选择）
  insertFileAtMention(item);
};

const handleFileAtKeydown = (event: KeyboardEvent): boolean => {
  if (!fileAtOpen.value) return false;
  const hasPicker = true;
  const total = (hasPicker ? 1 : 0) + fileAtItems.value.length;
  if (total <= 0) return false;

  if (event.key === 'ArrowDown') {
    event.preventDefault();
    fileAtMenuRef.value?.setManualScroll(false);
    fileAtActiveIndex.value = (fileAtActiveIndex.value + 1) % total;
    fileAtMenuRef.value?.focusActive();
    return true;
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    fileAtMenuRef.value?.setManualScroll(false);
    fileAtActiveIndex.value = (fileAtActiveIndex.value - 1 + total) % total;
    fileAtMenuRef.value?.focusActive();
    return true;
  }
  if (event.key === 'Enter') {
    event.preventDefault();
    selectFileAtItemByIndex(fileAtActiveIndex.value);
    return true;
  }
  if (event.key === 'Escape') {
    event.preventDefault();
    closeFileAtMenu();
    return true;
  }
  return false;
};

const deleteSlashToken = () => {
  const token = findSlashToken();
  const instance = editor.value;
  if (!token || !instance) {
    return;
  }
  const { state, view } = instance;
  let tr = state.tr.delete(token.start, token.end);
  tr = tr.setSelection(TextSelection.near(tr.doc.resolve(Math.max(0, token.start))));
  view.dispatch(tr);
  view.focus();
  nextTick(() => {
    adjustTextareaSize();
  });
};

const scrollSkillSlashSelectionIntoMiddle = () => {
  nextTick(() => {
    const list = skillSlashList.value;
    if (!list) return;
    const styles = getComputedStyle(list);
    const cssRowHeight = parseFloat(styles.getPropertyValue('--skill-slash-row-height'));
    const cssGap = parseFloat(styles.getPropertyValue('--skill-slash-gap'));
    const rowHeight =
      (Number.isFinite(cssRowHeight) ? cssRowHeight : 38) + (Number.isFinite(cssGap) ? cssGap : 5);
    const visibleRows = Math.max(1, Math.floor(list.clientHeight / rowHeight) || 5);
    const middleOffset = Math.floor(visibleRows / 2);
    const maxScroll = Math.max(0, list.scrollHeight - list.clientHeight);
    const target = Math.max(
      0,
      Math.min(maxScroll, (skillSlashActiveIndex.value - middleOffset) * rowHeight)
    );
    animateSlash(list, target);
  });
};

const filteredSkills = computed(() => {
  const query = skillSlashQuery.value.trim().toLowerCase();
  const list = Array.isArray(availableSkills.value) ? availableSkills.value : [];
  const filtered = query
    ? list.filter((skill) =>
        String(skill.name || '')
          .toLowerCase()
          .includes(query)
      )
    : list;
  return filtered.slice(0, 100);
});

const currentModelSupportsImage = computed(() => {
  const found = props.modelOptions?.find((m) => m.key === props.currentModelKey) as any;
  return !!found?.supportsImage;
});

const currentModelSupportsVideo = computed(() => {
  const found = props.modelOptions?.find((m) => m.key === props.currentModelKey) as any;
  return !!found?.supportsVideo;
});

const applySlashTheme = async (theme: 'classic' | 'light' | 'dark') => {
  personalizationStore.applyTheme(theme);
  personalizationStore.updateField({ key: 'theme', value: theme });
  await personalizationStore.flushAutoSave();
};

const executeSlashAction = (action: () => void) => {
  deleteSlashToken();
  closeSlashMenu();
  action();
};

const rootSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const items: SlashMenuItem[] = [
    {
      id: 'new',
      label: t('common.newConversation'),
      description: t('input.newConversationDesc'),
      disabled: !props.isConnected,
      action: () => emit('new-conversation')
    },
    {
      id: 'upload',
      label: t('input.uploadFile'),
      description: props.uploading ? t('input.uploadingDesc') : t('input.selectFileDesc'),
      disabled: !props.isConnected || props.uploading || props.blockUpload,
      action: () => emit('quick-upload')
    },
    {
      id: 'image',
      label: t('input.sendImage'),
      description:
        props.streamingMessage || currentModelSupportsImage.value
          ? t('input.sendImageDesc')
          : t('input.imageNotSupported'),
      disabled: !props.isConnected || (!props.streamingMessage && !currentModelSupportsImage.value),
      action: () => emit('pick-images')
    },
    {
      id: 'video',
      label: t('input.sendVideo'),
      description: currentModelSupportsVideo.value
        ? t('input.sendVideoDesc')
        : t('input.videoNotSupported'),
      disabled: !props.isConnected || props.streamingMessage || !currentModelSupportsVideo.value,
      action: () => emit('pick-video')
    },
    {
      id: 'compress',
      label: t('input.compressConversation'),
      description: props.compressing ? t('input.compressingDesc') : t('input.compressDesc'),
      disabled: !props.isConnected || props.compressing || props.blockCompressConversation,
      action: () => emit('compress-conversation')
    },
    {
      id: 'skills',
      label: t('input.selectAgentSkill'),
      description: t('input.selectAgentSkillDesc'),
      mode: 'skills'
    },
    {
      id: 'workflows',
      label: t('input.workflows'),
      description: workflowStore.isActive
        ? t('input.workflowRunningDesc', { name: workflowStore.snapshot.name })
        : t('input.workflowActivateDesc'),
      disabled: !props.isConnected,
      mode: 'workflows'
    },
    {
      id: 'work-mode',
      label: t('input.switchWorkMode'),
      description: t('input.switchWorkModeDesc'),
      disabled: !props.isConnected || props.streamingMessage,
      mode: 'work-mode'
    },
    {
      id: 'theme',
      label: t('input.switchTheme'),
      description: t('input.switchThemeDesc'),
      mode: 'theme'
    },
    {
      id: 'review',
      label: t('input.conversationReview'),
      description: t('input.conversationReviewDesc'),
      disabled: !props.isConnected || props.streamingMessage || props.blockConversationReview,
      action: () => emit('open-review')
    },
    {
      id: 'tokens',
      label: t('input.usageStats'),
      description: t('input.usageStatsDesc'),
      disabled: !props.currentConversationId || props.blockTokenPanel,
      action: () => emit('toggle-token-panel', true)
    },
    {
      id: 'goal',
      label: t('input.goalMode'),
      description: ['paused', 'blocked'].includes(props.goalProgress?.status)
        ? t('goal.resume')
        : props.goalRunning
          ? t('input.goalModeRunning')
          : t('input.goalModeToggleDesc'),
      disabled: !props.isConnected,
      action: () => emit('toggle-goal-mode')
    },
    {
      id: 'personalization',
      label: t('input.personalSettings'),
      description: t('input.personalSettingsDesc'),
      action: () => {
        const route = '/settings/personalization';
        const tabs = useConversationTabsStore();
        if (tabs.enabled) {
          void tabs.openPage(`${route}?focus_request=${navigationId()}`).catch(() => {});
          return;
        }
        browserLocation.assign(props.chatMode ? `${route}?from=chat` : route);
      }
    },
    {
      id: 'terminal',
      label: t('input.realtimeTerminal'),
      description: t('input.realtimeTerminalDesc'),
      disabled: !props.isConnected || props.blockRealtimeTerminal,
      action: () => emit('realtime-terminal')
    },
    {
      id: 'model',
      label: t('input.switchModel'),
      description: t('input.switchModelDesc'),
      disabled: !props.isConnected || props.streamingMessage,
      mode: 'model'
    },
    {
      id: 'run-mode',
      label: t('input.thinkingMode'),
      description: t('input.thinkingModeDesc'),
      disabled: !props.isConnected || props.streamingMessage,
      mode: 'run-mode'
    },
    {
      id: 'permission',
      label: t('input.permissionMode'),
      description: t('input.permissionModeDesc'),
      disabled: !props.isConnected || props.streamingMessage,
      mode: 'permission'
    },
    {
      id: 'network',
      label: t('input.networkPermission'),
      description: props.networkPermissionEnabled
        ? t('input.networkPermissionDesc')
        : t('input.networkUnsupportedDesc'),
      disabled: !props.isConnected || props.streamingMessage || !props.networkPermissionEnabled,
      mode: 'network'
    },
    ...(props.executionModeEnabled
      ? [
          {
            id: 'execution',
            label: t('input.executionEnv'),
            description: t('input.executionEnvDesc'),
            disabled: !props.isConnected || props.streamingMessage,
            mode: 'execution'
          } as SlashMenuItem
        ]
      : []),
    ...(props.workspaceKind
      ? [
          {
            id: 'workspace',
            label: t('input.switchWorkspace'),
            description: t('input.workspaceDesc'),
            disabled: !props.isConnected || props.streamingMessage,
            mode: 'workspace'
          } as SlashMenuItem
        ]
      : []),
    {
      id: 'versioning',
      label: t('input.versionControl'),
      description: props.versioningEnabled ? t('input.versioningOn') : t('input.versioningOff'),
      disabled: !props.isConnected || props.streamingMessage,
      action: () => emit('open-versioning-dialog')
    },
    {
      id: 'path-auth',
      label: t('input.pathAuth'),
      description: t('input.pathAuthDesc'),
      disabled: !props.isConnected,
      action: () => emit('open-path-authorization')
    },
    {
      id: 'approval',
      label: t('input.approvalPanel'),
      description: t('input.approvalPanelDesc'),
      disabled: !props.isConnected,
      action: toggleApprovalPanel
    }
  ];
  const query = skillSlashQuery.value.trim().toLowerCase();
  if (!query) {
    return items;
  }
  return items.filter((item) => {
    const haystack = `${item.label} ${item.description} ${item.id}`.toLowerCase();
    return haystack.includes(query);
  });
});

const themeSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const themes: Array<SlashMenuItem & { theme: 'classic' | 'light' | 'dark' }> = [
    {
      id: 'theme-classic',
      label: t('input.themeClassic'),
      description: t('input.themeClassicDesc'),
      theme: 'classic'
    },
    {
      id: 'theme-light',
      label: t('input.themeLight'),
      description: t('input.themeLightDesc'),
      theme: 'light'
    },
    {
      id: 'theme-dark',
      label: t('input.themeDark'),
      description: t('input.themeDarkDesc'),
      theme: 'dark'
    }
  ];
  return themes.map((item) => ({
    ...item,
    action: () => {
      void applySlashTheme(item.theme);
    }
  }));
});

const permissionSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const options = props.permissionOptions || [];
  const current = String(props.currentPermissionMode || '');
  const lockedByPlan = props.currentWorkMode === 'plan';
  return options.map((opt) => ({
    id: `perm:${opt.value}`,
    label: t(opt.labelKey),
    description: lockedByPlan ? t('input.permissionLockedReadonlyDesc') : t(opt.descriptionKey),
    current: opt.value === current,
    disabled: lockedByPlan,
    action: () => emit('change-permission-mode', opt.value)
  }));
});

const executionSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const options = props.executionModeOptions || [];
  const current = String(props.currentExecutionMode || '');
  const lockedByPlan = props.currentWorkMode === 'plan';
  return options.map((opt) => ({
    id: `exec:${opt.value}`,
    label: t(opt.labelKey),
    description: lockedByPlan ? t('input.executionLockedSandboxDesc') : t(opt.descriptionKey),
    current: opt.value === current,
    disabled: lockedByPlan,
    action: () => emit('change-execution-mode', opt.value)
  }));
});

const modelSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const list = Array.isArray(props.modelOptions) ? props.modelOptions : [];
  const current = String(props.currentModelKey || '');
  return list.map((model) => ({
    id: `model:${model.key}`,
    label: model.label,
    current: model.key === current,
    description: model.description || '',
    disabled: !!model.disabled,
    action: () => emit('select-model', model.key)
  }));
});

const runModeSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const modes: Array<{ value: string; label: string }> = [
    { value: 'fast', label: t('input.runModeFast') },
    { value: 'thinking', label: t('input.runModeThinking') }
  ];
  const current = String(props.runMode || '');
  return modes.map((mode) => ({
    id: `runmode:${mode.value}`,
    label: mode.label,
    description: mode.value === current ? t('input.currentMark') : '',
    action: () => emit('select-run-mode', mode.value)
  }));
});

const networkSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const options = props.networkPermissionOptions || [];
  const current = String(props.currentNetworkPermission || '');
  return options.map((opt) => ({
    id: `network:${opt.value}`,
    label: t(opt.labelKey),
    current: opt.value === current,
    description: t(opt.descriptionKey),
    action: () => emit('change-network-permission', opt.value)
  }));
});

const workModeSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const options = props.workModeOptions || [];
  const current = String(props.currentWorkMode || '');
  return options.map((opt) => ({
    id: `workmode:${opt.value}`,
    label: t(opt.labelKey),
    current: opt.value === current,
    description: t(opt.descriptionKey),
    action: () => emit('change-work-mode', opt.value)
  }));
});

const workspaceSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const list = Array.isArray(props.hostWorkspaces) ? props.hostWorkspaces : [];
  const current = String(props.currentHostWorkspaceId || '');
  const switching = !!props.hostWorkspaceSwitching;
  return list.map((ws) => ({
    id: `workspace:${ws.workspace_id}`,
    label: ws.label,
    current: ws.workspace_id === current,
    description: ws.path || '',
    disabled: switching || ws.workspace_id === current,
    action: () => emit('switch-host-workspace', ws.workspace_id)
  }));
});

const skillSlashMenuItems = computed<SlashMenuItem[]>(() =>
  filteredSkills.value.map((skill) => ({
    id: `skill:${skill.path}`,
    label: skill.name,
    description: skill.description,
    skill
  }))
);

const activeSlashMenuItems = computed<SlashMenuItem[]>(() => {
  if (slashMenuMode.value === 'skills') {
    return skillSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'workflows') {
    return workflowSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'theme') {
    return themeSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'permission') {
    return permissionSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'execution') {
    return executionSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'model') {
    return modelSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'run-mode') {
    return runModeSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'network') {
    return networkSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'work-mode') {
    return workModeSlashMenuItems.value;
  }
  if (slashMenuMode.value === 'workspace') {
    return workspaceSlashMenuItems.value;
  }
  return rootSlashMenuItems.value;
});

const slashMenuAriaLabel = computed(() => {
  void currentLocale.value;
  if (slashMenuMode.value === 'skills') return t('input.slashSkillsAria');
  if (slashMenuMode.value === 'workflows') return t('input.slashWorkflowsAria');
  if (slashMenuMode.value === 'theme') return t('input.slashThemeAria');
  if (slashMenuMode.value === 'permission') return t('input.slashPermissionAria');
  if (slashMenuMode.value === 'execution') return t('input.slashExecutionAria');
  if (slashMenuMode.value === 'model') return t('input.slashModelAria');
  if (slashMenuMode.value === 'run-mode') return t('input.slashRunModeAria');
  if (slashMenuMode.value === 'network') return t('input.slashNetworkAria');
  if (slashMenuMode.value === 'work-mode') return t('input.slashWorkModeAria');
  if (slashMenuMode.value === 'workspace') return t('input.slashWorkspaceAria');
  return t('input.slashRootAria');
});

const slashMenuEmptyText = computed(() => {
  void currentLocale.value;
  if (slashMenuMode.value === 'skills')
    return skillsLoading.value ? t('input.skillsLoadingEmpty') : t('input.skillsEmpty');
  if (slashMenuMode.value === 'workflows')
    return workflowsLoading.value ? t('input.workflowsLoadingEmpty') : t('input.workflowsEmpty');
  if (slashMenuMode.value === 'permission') return t('input.permissionEmpty');
  if (slashMenuMode.value === 'execution') return t('input.executionEmpty');
  if (slashMenuMode.value === 'model') return t('input.modelEmpty');
  if (slashMenuMode.value === 'network') return t('input.networkEmpty');
  if (slashMenuMode.value === 'work-mode') return t('input.workModeEmpty');
  if (slashMenuMode.value === 'workspace') return t('input.workspaceEmpty');
  return t('input.commandEmpty');
});

const skillSlashMenuOpen = computed(
  () => skillSlashOpen.value && (skillsLoading.value || activeSlashMenuItems.value.length >= 0)
);

const loadSkills = async () => {
  if (skillsLoaded.value || skillsLoading.value) {
    return;
  }
  skillsLoading.value = true;
  try {
    const response = await fetch('/api/skills');
    const data = await response.json().catch(() => ({}));
    if (!response.ok || !data?.success) {
      throw new Error(data?.error || t('input.loadSkillsFailed'));
    }
    availableSkills.value = Array.isArray(data.skills)
      ? data.skills
          .filter((item: any) => item && item.name && item.path)
          .map((item: any) => ({
            name: String(item.name || ''),
            description: String(item.description || ''),
            path: String(item.path || '')
          }))
      : [];
    skillsLoaded.value = true;
  } catch (error) {
    availableSkills.value = [];
    skillsLoaded.value = false;
    console.warn('[SkillSlash] 加载 skills 失败:', error);
  } finally {
    skillsLoading.value = false;
  }
};

const loadWorkflows = async (force = false) => {
  if ((workflowsLoaded.value && !force) || workflowsLoading.value) {
    return;
  }
  workflowsLoading.value = true;
  try {
    const response = await fetch('/api/workflows');
    const data = await response.json().catch(() => ({}));
    if (!response.ok) {
      throw new Error(data?.error || t('input.loadWorkflowsFailed'));
    }
    availableWorkflows.value = Array.isArray(data.workflows)
      ? data.workflows
          .filter((item: any) => item && item.name)
          .map((item: any) => ({
            name: String(item.name || ''),
            description: String(item.description || ''),
            source: String(item.source || ''),
            updatedAt: String(item.updatedAt || ''),
            nodeCount: Number(item.nodeCount ?? 0)
          }))
      : [];
    workflowsLoaded.value = true;
  } catch (error) {
    availableWorkflows.value = [];
    workflowsLoaded.value = false;
    console.warn('[WorkflowSlash] 加载工作流列表失败:', error);
  } finally {
    workflowsLoading.value = false;
  }
};

const activateWorkflow = async (name: string) => {
  if (workflowActionPending.value) return;
  // 空对话也允许激活（定稿：条件是「智能体空闲」而非「对话非空」）——
  // 后端会自动创建对话并返回新 conversation_id，前端随后进入该对话。
  const conversationId = String(props.currentConversationId || '').trim();
  workflowActionPending.value = true;
  try {
    const body: Record<string, any> = { name };
    if (conversationId) {
      body.conversation_id = conversationId;
    }
    const response = await fetch('/api/workflow/activate', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body)
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok || !data?.success) {
      throw new Error(data?.error || t('input.activateWorkflowFailed'));
    }
    // 快照随响应返回：立即写入 store（socketio 广播在轮询架构下不可靠，
    // 任务事件流的首个进度事件要等模型首次汇报才发出）
    if (data?.snapshot) {
      workflowStore.setWorkflow(data.snapshot, true);
    }
    useUiStore().pushToast({ title: t('input.workflowActivated', { name }), type: 'success' });
    const newCid = String(data?.conversation_id || '').trim();
    if (newCid && newCid !== conversationId) {
      emit('workflow-activated', newCid);
    }
  } catch (error: any) {
    useUiStore().pushToast({
      title: t('input.activateWorkflowFailed'),
      message: String(error?.message || error || ''),
      type: 'error'
    });
  } finally {
    workflowActionPending.value = false;
  }
};

const deactivateWorkflow = async () => {
  if (workflowActionPending.value) return;
  const conversationId = String(props.currentConversationId || '').trim();
  if (!conversationId) {
    return;
  }
  workflowActionPending.value = true;
  try {
    const response = await fetch('/api/workflow/deactivate', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ conversation_id: conversationId })
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok || !data?.success) {
      throw new Error(data?.error || t('input.exitWorkflowFailed'));
    }
    // 摘牌成功：写 live=true 的空快照，触发窗口退出动画（与出现对称），而非瞬间卸载
    workflowStore.setWorkflow(null, true);
    useUiStore().pushToast({
      title: t('input.workflowExited', { name: data?.workflow_name || '' }),
      type: 'success'
    });
  } catch (error: any) {
    useUiStore().pushToast({
      title: t('input.exitWorkflowFailed'),
      message: String(error?.message || error || ''),
      type: 'error'
    });
  } finally {
    workflowActionPending.value = false;
  }
};

/** 工作流子菜单项：激活中首项为「退出当前工作流」，其后为可激活列表。 */
const workflowSlashMenuItems = computed<SlashMenuItem[]>(() => {
  void currentLocale.value;
  const items: SlashMenuItem[] = [];
  const activeName = workflowStore.isActive ? String(workflowStore.snapshot.name || '') : '';
  if (activeName) {
    items.push({
      id: 'workflow-deactivate',
      label: t('input.exitCurrentWorkflow'),
      description: t('input.workflowRunningExitDesc', { name: activeName }),
      disabled: workflowActionPending.value,
      action: () => {
        void deactivateWorkflow();
      }
    });
  }
  // 激活仅智能体空闲可用（streaming / 审批等待 / 已有激活工作流时禁用）；
  // 空对话允许激活（后端自动创建对话）。
  const activateDisabled =
    !props.isConnected || props.streamingMessage || workflowActionPending.value || !!activeName;
  for (const wf of availableWorkflows.value) {
    const isCurrent = activeName && wf.name === activeName;
    items.push({
      id: `workflow-activate-${wf.name}`,
      label: wf.name,
      description: isCurrent
        ? t('input.workflowCurrentActive')
        : t('input.workflowItemDesc', {
            desc: wf.description || t('input.workflowNoDesc'),
            builtinSuffix: wf.source === 'builtin' ? t('input.workflowBuiltinSuffix') : ''
          }),
      disabled: activateDisabled || !!isCurrent,
      action: () => {
        void activateWorkflow(wf.name);
      }
    });
  }
  return items;
});

const refreshSkillSlashState = () => {
  const token = props.chatMode ? null : findSlashToken();
  if (!token || !props.isConnected || props.inputLocked) {
    closeSlashMenu();
    return;
  }
  closeProjectGitMenu();
  skillSlashOpen.value = true;
  if (skillSlashQuery.value !== token.query) {
    skillSlashActiveIndex.value = 0;
  }
  skillSlashQuery.value = token.query;
  // 「//」直达 skills 子菜单；仅键入来源跟随斜杠数量变化（菜单点入不受影响）
  if (token.doubleSlash && slashMenuMode.value === 'root' && !slashDoubleSlashSuppressed.value) {
    slashMenuMode.value = 'skills';
    slashSkillsEntrySource.value = 'typed';
    skillSlashActiveIndex.value = 0;
  } else if (
    !token.doubleSlash &&
    slashMenuMode.value === 'skills' &&
    slashSkillsEntrySource.value === 'typed'
  ) {
    slashMenuMode.value = 'root';
    slashSkillsEntrySource.value = null;
    skillSlashActiveIndex.value = 0;
  }
  if (slashMenuMode.value === 'skills') {
    void loadSkills();
  }
  skillSlashActiveIndex.value = Math.min(
    skillSlashActiveIndex.value,
    Math.max(0, activeSlashMenuItems.value.length - 1)
  );
  scrollSkillSlashSelectionIntoMiddle();
};

const selectSkillSlashItem = (index = skillSlashActiveIndex.value) => {
  const token = findSlashToken();
  const skill = filteredSkills.value[index];
  const instance = editor.value;
  if (!token || !skill || !instance) {
    return;
  }
  selectedSkillRefs.value = [
    ...selectedSkillRefs.value.filter((item) => item.path !== skill.path),
    skill
  ];
  const { state, view, schema } = instance;
  const mentionType = schema.nodes.mention;
  if (!mentionType) {
    return;
  }
  const mentionNode = mentionType.create({
    id: skill.path,
    label: skill.name,
    path: skill.path,
    description: skill.description || '',
    mentionSuggestionChar: ''
  });
  let tr = state.tr.delete(token.start, token.end);
  tr = tr.insert(token.start, mentionNode);
  const afterMention = token.start + mentionNode.nodeSize;
  tr = tr.insertText(' ', afterMention);
  tr = tr.setSelection(TextSelection.near(tr.doc.resolve(afterMention + 1)));
  view.dispatch(tr);
  view.focus();
  closeSlashMenu();
  nextTick(() => {
    adjustTextareaSize();
  });
};

const selectSlashMenuItem = (index = skillSlashActiveIndex.value) => {
  const item = activeSlashMenuItems.value[index];
  if (!item || item.disabled) {
    return;
  }
  if (item.mode) {
    slashMenuParentIndex.value = index;
    slashMenuMode.value = item.mode;
    skillSlashActiveIndex.value = 0;
    slashSkillsEntrySource.value = item.mode === 'skills' ? 'menu' : null;
    if (item.mode === 'skills') {
      void loadSkills();
    }
    if (item.mode === 'workflows') {
      void loadWorkflows();
    }
    if (item.mode === 'workspace') {
      emit('fetch-host-workspaces');
    }
    scrollSkillSlashSelectionIntoMiddle();
    return;
  }
  if (item.skill) {
    const skillIndex = filteredSkills.value.findIndex((skill) => skill.path === item.skill?.path);
    selectSkillSlashItem(skillIndex >= 0 ? skillIndex : index);
    return;
  }
  if (item.action) {
    executeSlashAction(item.action);
  }
};

const handleSlashMenuKeydown = (event: KeyboardEvent): boolean => {
  if (event.ctrlKey && event.key === 'Enter') {
    return false;
  }
  if (skillSlashOpen.value) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      slashManualScrolled.value = false;
      const count = activeSlashMenuItems.value.length;
      if (count > 0) {
        skillSlashActiveIndex.value = (skillSlashActiveIndex.value + 1) % count;
        scrollSkillSlashSelectionIntoMiddle();
      }
      return true;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      slashManualScrolled.value = false;
      const count = activeSlashMenuItems.value.length;
      if (count > 0) {
        skillSlashActiveIndex.value = (skillSlashActiveIndex.value - 1 + count) % count;
        scrollSkillSlashSelectionIntoMiddle();
      }
      return true;
    }
    if (event.key === 'Enter') {
      const count = activeSlashMenuItems.value.length;
      if (count > 0) {
        event.preventDefault();
        selectSlashMenuItem(skillSlashActiveIndex.value);
      }
      return true;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      if (slashMenuMode.value !== 'root') {
        // 从 // 直达的 skills 退回 root 时，抑制本次 token 的自动重进（否则下一帧又跳回 skills）
        if (slashMenuMode.value === 'skills' && slashSkillsEntrySource.value === 'typed') {
          slashDoubleSlashSuppressed.value = true;
        }
        slashSkillsEntrySource.value = null;
        slashMenuMode.value = 'root';
        skillSlashActiveIndex.value = Math.min(
          slashMenuParentIndex.value,
          Math.max(0, activeSlashMenuItems.value.length - 1)
        );
        scrollSkillSlashSelectionIntoMiddle();
      } else {
        closeSlashMenu();
      }
      return true;
    }
  }
  return false;
};

const onKeydown = (event: KeyboardEvent): boolean => {
  if (handleFileAtKeydown(event)) {
    return true;
  }
  if (handleSlashMenuKeydown(event)) {
    return true;
  }
  requestAnimationFrame(() => {
    refreshSkillSlashState();
    refreshFileAtState();
  });
  return false;
};

const onInputBlur = () => {
  emit('input-blur');
  window.setTimeout(() => {
    closeSlashMenu();
    closeFileAtMenu();
  }, 120);
};

const collectClipboardFiles = (event: ClipboardEvent): File[] => {
  const data = event.clipboardData;
  if (!data) return [];
  const files: File[] = [];
  if (data.items && data.items.length) {
    for (const item of Array.from(data.items)) {
      if (item.kind !== 'file') continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
  }
  if (!files.length && data.files && data.files.length) {
    files.push(...Array.from(data.files));
  }
  return files;
};

const textToTiptapContent = (text = ''): JSONContent => {
  const lines = String(text || '').split('\n');
  return {
    type: 'doc',
    content: (lines.length ? lines : ['']).map((line) => ({
      type: 'paragraph',
      content: line ? [{ type: 'text', text: line }] : undefined
    }))
  };
};

const getEditorPlainText = () => {
  const instance = editor.value;
  if (!instance) return props.inputMessage || '';
  return instance.getText({ blockSeparator: '\n' } as any);
};

const editorJsonToMessage = (json?: JSONContent | null) => {
  const skillRefs: Array<{ name: string; path: string }> = [];
  const readInline = (node?: JSONContent): string => {
    if (!node) return '';
    if (node.type === 'text') return node.text || '';
    if (node.type === 'mention') {
      const attrs = node.attrs || {};
      const id = String(attrs.id || '');
      const label = String(attrs.label || id).trim();
      const isFile = id.startsWith('file://');
      if (isFile) {
        const filePath = id.slice(7);
        return label && filePath ? `[${label}](file://${filePath})` : label;
      }
      const name = label;
      const path = String(attrs.path || id).trim();
      if (name && path && !skillRefs.some((item) => item.path === path)) {
        skillRefs.push({ name, path });
      }
      return name && path ? `[$${name}](${path})` : name;
    }
    if (node.type === 'hardBreak') return '\n';
    return Array.isArray(node.content) ? node.content.map(readInline).join('') : '';
  };
  const blocks = Array.isArray(json?.content) ? json.content : [];
  const message = blocks
    .map((block) => readInline(block))
    .join('\n')
    .trim();
  return { message, skillRefs };
};

/* ═══════════════════ 占位文案与发送快捷键 ═══════════════════ */

const sendShortcut = computed(() => normalizeSendShortcut(personalizationStore.form.send_shortcut));
const placeholderKey = ref(pickComposerPlaceholderKey());
/** 已建对话固定提示语；只有空页面（尚未创建对话）才随机抽取 */
const placeholderText = computed(() =>
  props.currentConversationId ? t('input.placeholderAskAstrion') : t(placeholderKey.value)
);
// 发送后等输入框被清空再换一句；手动删空不换，避免边打边删时文字跳动
let placeholderRefreshPending = false;

const sendButtonTitle = computed(() => {
  void currentLocale.value;
  if (showStopIcon.value) return t('input.stopButtonTitle');
  const shortcut = sendShortcut.value === 'enter' ? 'Enter' : modEnterLabel();
  return t('input.sendButtonTitle', { shortcut });
});

const requestSendOrStop = () => {
  if (voice.active) return;
  if (!showStopIcon.value) placeholderRefreshPending = true;
  emit('send-or-stop');
};

const refreshPlaceholder = () => {
  const instance = editor.value;
  if (!instance || instance.isDestroyed) return;
  // 空事务触发 Placeholder 装饰重算
  instance.view.dispatch(instance.state.tr);
};

const repickPlaceholder = () => {
  placeholderKey.value = pickComposerPlaceholderKey(placeholderKey.value);
  refreshPlaceholder();
};

const editor = useEditor({
  content: textToTiptapContent(props.inputMessage || ''),
  editable: props.isConnected && !props.inputLocked,
  extensions: [
    StarterKit.configure({
      codeBlock: false,
      heading: false,
      blockquote: false,
      bulletList: false,
      orderedList: false,
      listItem: false,
      horizontalRule: false
    }),
    Placeholder.configure({
      // 函数形式：每次装饰重算时求值，配合 refreshPlaceholder 支持换句与切换语言
      placeholder: () => placeholderText.value
    }),
    Mention.configure({
      HTMLAttributes: {
        class: 'skill-md-link'
      },
      deleteTriggerWithBackspace: true,
      renderText({ node }) {
        return String(node.attrs.label || node.attrs.id || '');
      },
      renderHTML({ node, HTMLAttributes }) {
        const attrs = HTMLAttributes || {};
        const id = String(node.attrs.id || '');
        const isFile = id.startsWith('file://');
        const label = String(node.attrs.label || node.attrs.id || '');
        if (isFile) {
          const { head, tail, extension } = fileNameParts(label);
          return [
            'span',
            {
              ...attrs,
              class: `${attrs.class || ''} file-md-link ui-file-name`.trim(),
              'data-file-path': id.slice(7)
            },
            [
              'span',
              { class: 'ui-file-stem' },
              ['span', { class: 'ui-file-head' }, head],
              ['span', { class: 'ui-file-tail' }, tail]
            ],
            ['span', { class: 'ui-file-extension' }, extension]
          ];
        }
        return [
          'span',
          {
            ...attrs,
            class: `${attrs.class || ''} skill-md-link`.trim(),
            'data-skill-path': node.attrs.path || id
          },
          label
        ];
      },
      suggestion: {
        char: '\u0000'
      } as any
    })
  ],
  editorProps: {
    attributes: {
      class: 'stadium-input-editor'
    },
    handleKeyDown(_view, event) {
      if (voice.active) return true;
      const intent = resolveEnterIntent(event, sendShortcut.value);
      const modified = hasEnterModifier(event);
      // 带修饰键的发送（Ctrl/⌘+Enter）优先于斜杠 / @ 菜单，保持原行为
      if (intent === 'send' && modified) {
        event.preventDefault();
        requestSendOrStop();
        return true;
      }
      // 菜单打开时 Enter 先用于选中条目
      if (onKeydown(event)) return true;
      if (intent === 'send') {
        event.preventDefault();
        requestSendOrStop();
        return true;
      }
      // 带修饰键的换行统一插入软换行（Mac 上 Ctrl+Enter 没有编辑器默认绑定）
      if (intent === 'newline' && modified) {
        event.preventDefault();
        editor.value?.commands.setHardBreak();
        return true;
      }
      return false;
    },
    handlePaste(_view, event) {
      if (voice.active) return true;
      // 剪贴板包含文件（截图/复制的图片等）时接管粘贴，走上传流程；
      // 纯文本粘贴返回 false，保持默认行为
      const files = collectClipboardFiles(event);
      if (!files.length) return false;
      event.preventDefault();
      emit('paste-files', files);
      return true;
    }
  },
  onUpdate() {
    if (syncingEditorFromProps) return;
    emit('update:input-message', getEditorPlainText());
    emit('input-change');
    nextTick(() => {
      adjustTextareaSize();
      refreshSkillSlashState();
      refreshFileAtState();
    });
  },
  onFocus() {
    emit('input-focus');
  }
});

const voice = useVoiceInput({
  identity: () =>
    JSON.stringify([props.chatMode, props.currentHostWorkspaceId, props.currentConversationId]),
  blocked: () => !props.isConnected || props.inputLocked,
  editor: () => (editor.value && !editor.value.isDestroyed ? editor.value.view.dom : null),
  notify: (title) => useUiStore().pushToast({ title, type: 'error' }),
  capture() {
    const instance = editor.value;
    if (!instance || instance.isDestroyed || !instance.isEditable) return null;
    closeSlashMenu();
    closeFileAtMenu();
    return richTextTarget(instance, () => {
      if (instance.isDestroyed || voice.active || editor.value !== instance) return;
      instance.view.focus();
      adjustTextareaSize();
    });
  }
});

const hasComposerContent = computed(() => {
  const hasText = !!(props.inputMessage || '').trim();
  const hasImages = Array.isArray(props.selectedImages) && props.selectedImages.length > 0;
  const hasVideos = Array.isArray(props.selectedVideos) && props.selectedVideos.length > 0;
  const hasFiles = Array.isArray(props.selectedFiles) && props.selectedFiles.length > 0;
  return hasText || hasImages || hasVideos || (props.streamingMessage && hasFiles);
});

const showStopIcon = computed(() => {
  // 停止按钮只看主对话是否在 streaming。后台任务（子智能体/后台指令）的停止
  // 有独立的“x 个子智能体运行中”按钮和快捷窗口里的后台指令停止入口，不再集成在停止按钮上。
  return !!props.streamingMessage && !hasComposerContent.value;
});

const sendButtonDisabled = computed(() => {
  if (!props.isConnected) {
    return true;
  }
  // 主对话 streaming 时，有内容则可点击（走 stopTask）；无内容也显示停止按钮
  if (props.streamingMessage) {
    return false;
  }
  // 主对话空闲时输入栏正常可用，与是否后台任务在跑无关。
  if (props.inputLocked) {
    return true;
  }
  if (props.mediaUploading) {
    return true;
  }
  return !hasComposerContent.value;
});

const hasRuntimeLayoutExpansion = computed(() => {
  const hasImages = Array.isArray(props.selectedImages) && props.selectedImages.length > 0;
  const hasVideos = Array.isArray(props.selectedVideos) && props.selectedVideos.length > 0;
  const hasFiles = Array.isArray(props.selectedFiles) && props.selectedFiles.length > 0;
  return (
    approvalDockVisible.value ||
    approvalPanelTransitioning.value ||
    floatingStatusVisible.value ||
    showComposerAvatar.value ||
    skillSlashOpen.value ||
    slashMenuTransitioning.value ||
    fileAtOpen.value ||
    fileAtTransitioning.value ||
    hasImages ||
    hasVideos ||
    hasFiles ||
    !!props.inputIsMultiline ||
    !!props.goalModeArmed ||
    !!props.goalRunning ||
    goalCompleted.value
  );
});

const goalCompleted = computed(
  () => String(props.goalProgress?.status || '').toLowerCase() === 'done'
);

const handleSlashMenuTransitionStart = () => {
  slashMenuTransitioning.value = true;
};

const handleSlashMenuAfterEnter = () => {
  slashMenuTransitioning.value = false;
  emitComposerHeight();
};

const handleSlashMenuAfterLeave = () => {
  slashMenuTransitioning.value = false;
  emitComposerHeight();
};

// 当消息队列非空或 skill 选择菜单展开时，把目标横幅收起为仅圆点，
// 让队列/菜单紧贴输入框，不再被横幅顶高。队列清空且无 skill 选择时自动恢复。
const goalBannerCollapsed = computed(
  () =>
    skillSlashMenuOpen.value ||
    fileAtOpen.value ||
    fileAtTransitioning.value ||
    approvalExpanded.value ||
    slashMenuTransitioning.value
);

const collectComposerVisualHeight = () => {
  const root = inputAreaRoot.value;
  const shell = compactInputShell.value;
  if (!root || !shell) {
    return 0;
  }
  // 用 offset 布局坐标（offsetTop/offsetHeight）计算可视高度，而非 getBoundingClientRect。
  // 后者会把进入/离开动画的 transform 一起算进去：状态栏进场时还停在 translateY(44px) 的低位，
  // 测得的增长量≈0，要等 260ms 动画结束才量到真实高度、再迟一拍下降——表现为「先挡住、完全出现后才下降」。
  // offset 系列只反映静止布局、不受 transform 影响，状态栏一挂载就按最终高度上报，
  // 输入栏下降与状态栏出现动画得以同时发生。这些浮层与 shell 同为 .stadium-input-wrapper 的直接子节点，
  // 其 offsetParent 一致，offsetTop 可直接比较。
  let top = shell.offsetTop;
  let bottom = shell.offsetTop + shell.offsetHeight;
  const approvalDock = root.querySelector('.composer-approval-dock');
  if (approvalDock instanceof HTMLElement && approvalExpanded.value) {
    return Math.max(0, bottom - Math.min(top, approvalDock.offsetTop));
  }
  const slashMenu = root.querySelector('.skill-slash-menu-wrapper');
  if (slashMenu instanceof HTMLElement && skillSlashMenuOpen.value) {
    const sTop = slashMenu.offsetTop;
    const sBottom = slashMenu.offsetTop + slashMenu.offsetHeight;
    return Math.max(0, Math.max(bottom, sBottom) - Math.min(top, sTop));
  }
  // 收起态横幅是脱离流、浮在角上的小圆点，不应计入为聊天区预留的高度，
  // 否则会把消息区可滚动范围顶高。故排除 .goal-mode-banner--collapsed。
  const nodes = root.querySelectorAll(
    '.floating-status-row, .composer-avatar, .composer-approval-restore-dock'
  );
  nodes.forEach((node) => {
    if (!(node instanceof HTMLElement)) return;
    // 离开态：floatingStatusVisible / showComposerAvatar 已翻 false 但元素仍在 DOM 中做退场动画。
    // 此时不再计入它的高度，让输入栏立即回升、与浮层的退场动画同步。
    if (node.classList.contains('floating-status-row') && !floatingStatusVisible.value) return;
    if (node.classList.contains('composer-avatar') && !showComposerAvatar.value) return;
    if (
      node.classList.contains('composer-approval-restore-dock') &&
      (!approvalDockVisible.value || !dockCollapsed.value)
    )
      return;
    top = Math.min(top, node.offsetTop);
    bottom = Math.max(bottom, node.offsetTop + node.offsetHeight);
  });
  return Math.max(0, bottom - top);
};

const collectComposerShellHeight = () => {
  const shell = compactInputShell.value;
  if (!shell) {
    return 0;
  }
  return Math.max(0, shell.getBoundingClientRect().height);
};

const emitComposerHeight = () => {
  const visualHeight = collectComposerVisualHeight();
  if (!visualHeight) {
    return;
  }
  const shellHeight = collectComposerShellHeight();
  if (!hasRuntimeLayoutExpansion.value) {
    baselineComposerVisualHeight.value = visualHeight;
  } else if (baselineComposerVisualHeight.value <= 0 && shellHeight > 0) {
    baselineComposerVisualHeight.value = shellHeight;
  } else if (baselineComposerVisualHeight.value > 0 && shellHeight > 0) {
    baselineComposerVisualHeight.value = Math.min(baselineComposerVisualHeight.value, shellHeight);
  } else if (baselineComposerVisualHeight.value <= 0) {
    baselineComposerVisualHeight.value = visualHeight;
  }
  const baseline = baselineComposerVisualHeight.value || visualHeight;
  const growth = Math.max(0, visualHeight - baseline);
  const baseReservedHeight = 123;
  const reservedHeight = Math.ceil(baseReservedHeight + growth);
  emit('composer-height-change', {
    reservedHeight,
    visualHeight,
    growth
  });
};

const adjustTextareaSize = () => {
  const root = inputAreaRoot.value?.querySelector('.stadium-input-editor') as HTMLElement | null;
  if (!root) {
    return;
  }
  const target = root;
  const previousScrollTop = target.scrollTop;
  const selectionShouldStayVisible =
    document.activeElement === target || target.contains(document.activeElement);
  target.style.height = 'auto';
  const computedStyle = window.getComputedStyle(target);
  const lineHeight = parseFloat(computedStyle.lineHeight || '20') || 20;
  // 输入框最大高度：10 行（超出后内部滚动）
  const maxHeight = lineHeight * 10;
  const targetHeight = Math.min(target.scrollHeight, maxHeight);
  const lines = Math.max(1, Math.round(targetHeight / lineHeight));
  const multiline = targetHeight > lineHeight * 1.4;
  applyLineMetrics(lines, multiline);
  target.style.height = `${targetHeight}px`;
  keepEditorSelectionVisible(target, {
    previousScrollTop,
    selectionShouldStayVisible,
    padding: Math.max(4, lineHeight * 0.3)
  });
  nextTick(() => {
    emitComposerHeight();
  });
};

const keepEditorSelectionVisible = (
  target: HTMLElement,
  options: { previousScrollTop: number; selectionShouldStayVisible: boolean; padding: number }
) => {
  const maxScrollTop = Math.max(0, target.scrollHeight - target.clientHeight);
  if (maxScrollTop <= 0) {
    target.scrollTop = 0;
    return;
  }

  if (!options.selectionShouldStayVisible) {
    target.scrollTop = Math.min(maxScrollTop, Math.max(0, options.previousScrollTop));
    return;
  }

  requestAnimationFrame(() => {
    const instance = editor.value;
    if (!instance) {
      target.scrollTop = Math.min(maxScrollTop, Math.max(0, options.previousScrollTop));
      return;
    }

    try {
      const caretRect = instance.view.coordsAtPos(instance.state.selection.head);
      const targetRect = target.getBoundingClientRect();
      const padding = options.padding;
      const currentMaxScrollTop = Math.max(0, target.scrollHeight - target.clientHeight);
      let nextScrollTop = target.scrollTop;

      if (caretRect.bottom > targetRect.bottom - padding) {
        nextScrollTop += caretRect.bottom - targetRect.bottom + padding;
      } else if (caretRect.top < targetRect.top + padding) {
        nextScrollTop -= targetRect.top + padding - caretRect.top;
      }

      target.scrollTop = Math.min(currentMaxScrollTop, Math.max(0, nextScrollTop));
    } catch {
      target.scrollTop = Math.min(maxScrollTop, Math.max(0, options.previousScrollTop));
    }
  });
};

const insertFileAtMentionByPath = (path: string, name: string) => {
  const token = findAtToken();
  const instance = editor.value;
  if (!instance || !token) return;
  const mentionType = instance.schema.nodes.mention;
  if (!mentionType) return;
  const mentionNode = mentionType.create({
    id: `file://${path}`,
    label: name
  });
  const { state, view } = instance;
  let tr = state.tr.delete(token.start, token.end);
  tr = tr.insert(token.start, mentionNode);
  const afterMention = token.start + mentionNode.nodeSize;
  tr = tr.insertText(' ', afterMention);
  tr = tr.setSelection(TextSelection.near(tr.doc.resolve(afterMention + 1)));
  view.dispatch(tr);
  view.focus();
  closeFileAtMenu();
  nextTick(() => {
    adjustTextareaSize();
  });
};

const onFileChange = async (event: Event) => {
  const target = event.target as HTMLInputElement;
  const files = target?.files || null;

  if (!props.chatMode && fileAtPickerActive.value && files && files.length > 0) {
    fileAtPickerActive.value = false;
    const file = files[0];
    try {
      const response = await fetch(
        `/api/project/files/search?q=${encodeURIComponent(file.name)}&limit=10`
      );
      const data = await response.json().catch(() => ({}));
      const items = Array.isArray(data?.data?.items) ? data.data.items : [];
      const match = items.find((item: FileAtItem) => item.name === file.name) || items[0];
      if (match) {
        insertFileAtMention(match);
      } else {
        insertFileAtMentionByPath(file.name, file.name);
      }
    } catch (error) {
      console.warn('[FileAt] 通过文件选择器查找路径失败:', error);
      insertFileAtMentionByPath(file.name, file.name);
    }
    if (target) target.value = '';
    return;
  }

  emit('file-selected', files);
  if (target) {
    target.value = '';
  }
};

const prepareMessageForSend = () => editorJsonToMessage(editor.value?.getJSON() as JSONContent);

const getComposerDraftMeta = () => ({
  editor_json: editor.value?.getJSON() || null,
  skill_refs: editorJsonToMessage(editor.value?.getJSON() as JSONContent).skillRefs
});

const restoreComposerDraftMeta = (
  meta?: { content?: string; editor_json?: JSONContent | null } | null
) => {
  const instance = editor.value;
  const editorDocument = meta?.content === '' ? textToTiptapContent() : meta?.editor_json;
  if (!instance || !editorDocument || typeof editorDocument !== 'object') return;
  syncingEditorFromProps = true;
  instance.commands.setContent(editorDocument);
  syncingEditorFromProps = false;
  emit('update:input-message', getEditorPlainText());
  nextTick(adjustTextareaSize);
};

const triggerQuickUpload = () => {
  if (!props.isConnected || props.uploading) {
    return;
  }
  emit('quick-upload');
};

const currentPermissionLabel = computed(() => {
  void currentLocale.value;
  const matched = (props.permissionOptions || []).find(
    (item) => item.value === props.currentPermissionMode
  );
  return matched ? t(matched.labelKey) : props.currentPermissionMode;
});

/** 对话类型选择器：选项定义（响应式：随语言切换刷新） */
/** 运行模式：对话运行中不可切换（后端也会 409 拒绝，UI 侧先锁定避免误点） */
const workModeLocked = computed(() => !!props.streamingMessage);

/** 运行模式按钮文案 */
const workModeLabel = computed(() => {
  void currentLocale.value;
  const matched = (props.workModeOptions || []).find(
    (item) => item.value === props.currentWorkMode
  );
  return matched ? t(matched.labelKey) : props.currentWorkMode || t('input.workModePlanFallback');
});

/** 运行模式菜单：设置项下拉模板（主文字 + 下方次文字 + 选中勾，DESIGN.md §6.4） */
const workModeTriggerEl = ref<HTMLElement | null>(null);
const workModeMenuItems = computed<UiMenuItem[]>(() => {
  void currentLocale.value;
  return (props.workModeOptions || []).map((option) => ({
    value: option.value,
    label: t(option.labelKey),
    description: t(option.descriptionKey)
  }));
});

/** 计划模式下权限被锁定为只读（UI 禁用 + 后端强制） */
const permissionLockedByPlan = computed(() => props.currentWorkMode === 'plan');

/** 只读权限依赖沙箱强制；审批和自动审核允许完全访问。 */
const executionLockedByRestricted = computed(() => props.currentPermissionMode === 'readonly');

/** 执行环境组禁用条件：计划模式或只读权限。 */
const executionModeLocked = computed(
  () => permissionLockedByPlan.value || executionLockedByRestricted.value
);

/**
 * 手机端权限菜单防溢出定位：优先右对齐锚点（right: 0），若菜单左缘会溢出屏幕
 * （锚点在输入栏左下而菜单较宽时典型发生）则改为相对屏幕水平居中，垂直方向
 * 保持锚点上方不变（inline left 为相对锚点容器的偏移换算）。仅 ≤768px 断点启用。
 */
const permissionBlockEl = ref<HTMLElement | null>(null);
const permissionMenuEl = ref<HTMLElement | null>(null);
const permissionMenuCentered = ref(false);
const permissionMenuCenteredLeft = ref('0px');

async function updatePermissionMenuPosition() {
  permissionMenuCentered.value = false;
  if (!props.permissionMenuOpen) return;
  await nextTick();
  const block = permissionBlockEl.value;
  const menu = permissionMenuEl.value;
  if (!block || !menu) return;
  const anchorRect = block.getBoundingClientRect();
  const menuWidth = menu.offsetWidth;
  const safeMargin = 8;
  if (!window.matchMedia('(max-width: 768px)').matches) {
    const overflow = anchorRect.left + menuWidth + safeMargin - window.innerWidth;
    if (overflow > 0) {
      permissionMenuCenteredLeft.value = `${Math.max(safeMargin - anchorRect.left, -overflow)}px`;
      permissionMenuCentered.value = true;
    }
  } else if (anchorRect.right - menuWidth < safeMargin) {
    const centeredLeft = (window.innerWidth - menuWidth) / 2 - anchorRect.left;
    permissionMenuCenteredLeft.value = `${Math.round(centeredLeft)}px`;
    permissionMenuCentered.value = true;
  }
}

function onWindowResizeRepositionMenu() {
  if (props.permissionMenuOpen) void updatePermissionMenuPosition();
}

watch(
  () => props.permissionMenuOpen,
  (open) => {
    if (open) void updatePermissionMenuPosition();
  }
);

const currentExecutionShortLabel = computed(() => {
  void currentLocale.value;
  const mode = String(props.currentExecutionMode || '');
  if (mode === 'direct') return t('input.executionFullAccess');
  if (mode === 'sandbox') return t('input.executionSandbox');
  return mode;
});

const modelInputTokenLimit = computed(() => modelInputCapacity(currentComposerModel.value));

const autoDeepCompressEnabled = computed(() => {
  return !!personalizationStore?.form?.auto_deep_compress_enabled;
});

const compressLimitDialogOpen = ref(false);
const compressLimitSaving = ref(false);
const compressLimitError = ref('');

/** 对话级阈值：Chat 由父组件传入，Agent 读 resource store（bootstrap 下发）。 */
const conversationCompressLimit = computed(() => {
  const explicit = Number(props.compressLimit || 0);
  if (explicit > 0) return explicit;
  const stored = Number(resourceStore.compressLimitTokens || 0);
  return stored > 0 ? stored : 0;
});

const compressLimitEditable = computed(() => {
  if (props.compressLimitReadonly) return false;
  return !!props.currentConversationId;
});

const openCompressLimitDialog = () => {
  if (!compressLimitEditable.value) return;
  compressLimitError.value = '';
  compressLimitDialogOpen.value = true;
};

const closeCompressLimitDialog = () => {
  if (compressLimitSaving.value) return;
  compressLimitDialogOpen.value = false;
};

const saveCompressLimit = async (tokens: number) => {
  const conversationId = String(props.currentConversationId || '');
  if (!conversationId || compressLimitSaving.value) return;
  compressLimitSaving.value = true;
  compressLimitError.value = '';
  try {
    await (window as any).ensureCsrfToken?.();
    const url = props.chatMode
      ? `/api/chat/conversations/${encodeURIComponent(conversationId)}/compress-limit`
      : '/api/conversation/compress-limit';
    const payload = props.chatMode ? { tokens } : { conversation_id: conversationId, tokens };
    const response = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      credentials: 'same-origin',
      body: JSON.stringify(payload)
    });
    const result = await response.json();
    if (!response.ok || !result?.success) throw new Error(String(result?.error || ''));
    const next = Number(result?.data?.compress_limit_tokens || tokens);
    resourceStore.setCompressLimit(next, String(result?.data?.compress_limit_source || 'custom'));
    emit('compress-limit-updated', next);
    compressLimitDialogOpen.value = false;
  } catch (error) {
    const message = String((error as Error)?.message || '');
    compressLimitError.value = message.includes('after the current task finishes')
      ? t('input.compressLimitRunning')
      : t('input.compressLimitFailed');
  } finally {
    compressLimitSaving.value = false;
  }
};

const adaptiveCompressEnabled = computed(() => {
  return !!personalizationStore?.form?.adaptive_compress_enabled;
});

const deepCompressLimit = computed(() => {
  if (conversationCompressLimit.value > 0) return conversationCompressLimit.value;
  const custom = Number(personalizationStore?.form?.deep_compress_trigger_tokens || 0);
  if (custom > 0) return custom;
  return 250000;
});

const contextBaselineTokens = computed(() => {
  // 对话固定开销基线（提示词/工具等）：只对 Agent、自动深度压缩与自适应阈值都开启时计入分母。
  if (props.chatMode || !autoDeepCompressEnabled.value || !adaptiveCompressEnabled.value) return 0;
  const value = Number(resourceStore.contextBaselineTokens || 0);
  return value > 0 ? value : 0;
});

const contextUsageLimit = computed(() => {
  if (props.chatMode) {
    return Number(props.contextTokenLimit) || deepCompressLimit.value;
  }
  if (autoDeepCompressEnabled.value) {
    // 阈值 + 固定开销：让配置的 250k 真正留给对话内容
    return deepCompressLimit.value + contextBaselineTokens.value;
  }
  return modelInputTokenLimit.value;
});

const contextUsagePercent = computed(() => {
  const limit = Number(contextUsageLimit.value || 0);
  if (limit <= 0) return 0;
  const current = Math.max(0, Number(props.currentContextTokens || 0));
  return Math.max(0, Math.min(100, (current / limit) * 100));
});

const contextUsagePercentLabel = computed(() => `${Math.round(contextUsagePercent.value)}%`);

const contextUsageColor = computed(() => {
  const percent = contextUsagePercent.value;
  if (percent < 40) return 'var(--state-success)';
  if (percent <= 80) return 'var(--state-warning)';
  return 'var(--state-danger)';
});

const formatCompactTokens = (value: number) => {
  const num = Math.max(0, Number(value || 0));
  if (num >= 1000) {
    const raw = num / 1000;
    const text = raw >= 100 ? Math.round(raw).toString() : raw.toFixed(1).replace(/\.0$/, '');
    return `${text}k`;
  }
  return `${Math.round(num)}`;
};

const contextUsageCompactText = computed(() => {
  const current = formatCompactTokens(props.currentContextTokens || 0);
  const limit = Number(contextUsageLimit.value || 0);
  if (limit <= 0) return `${current}/--`;
  return `${current}/${formatCompactTokens(limit)}`;
});

/**
 * Token 圆环的订阅额度卡（OpenCode Go / ChatGPT，来源由设置决定）。
 *
 * - 模型只从 props.modelOptions 里按 currentModelKey 精确查找，不用 store 的
 *   currentModel fallback：模型列表未加载完时不能误落到第一个模型上。
 * - 来源与账号归属由 useSubscriptionQuota 统一决定：自动模式跟随当前模型所属
 *   提供商，固定选择时始终显示该家额度（不可用时卡片内直接写不可用）。
 * - visible 为 false（开关关闭、或自动模式判定不出供应商）时回落到原来的
 *   Token 上下文悬浮卡。
 * - active 只在卡片真正展开（hover / 键盘焦点 / 手机点击）时为 true，
 *   收起后 composable 立即停掉轮询。
 * - 手机没有 hover，用点击开关 + 外部点击关闭补齐；桌面保留圆环原有的
 *   点击展开用量抽屉行为。
 */
const quotaSwitcherEl = ref<HTMLElement | null>(null);
const quotaCardOpen = ref(false);
const quotaCardPinned = ref(false);
let quotaHideTimer: ReturnType<typeof setTimeout> | null = null;

const currentComposerModel = computed<ModelOption | null>(() => {
  const list = Array.isArray(props.modelOptions) ? props.modelOptions : [];
  const key = String(props.currentModelKey || '');
  if (!key) return null;
  return (list.find((item) => item.key === key) as ModelOption | undefined) || null;
});

const {
  visible: quotaVisible,
  title: quotaTitle,
  accountLabel: quotaAccountLabel,
  windows: quotaWindows,
  loading: quotaLoading,
  error: quotaError
} = useSubscriptionQuota(
  () => currentComposerModel.value,
  () => quotaCardOpen.value
);

function isCoarsePointer() {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(hover: none), (pointer: coarse)').matches
  );
}

function clearQuotaHideTimer() {
  if (quotaHideTimer) {
    clearTimeout(quotaHideTimer);
    quotaHideTimer = null;
  }
}

function openQuotaCard(pin = false) {
  if (!quotaVisible.value) return;
  clearQuotaHideTimer();
  quotaCardOpen.value = true;
  if (pin) quotaCardPinned.value = true;
}

function closeQuotaCard() {
  clearQuotaHideTimer();
  quotaCardPinned.value = false;
  quotaCardOpen.value = false;
}

function scheduleQuotaCardClose() {
  if (!quotaVisible.value || quotaCardPinned.value) return;
  // 键盘焦点仍在圆环上时不要因为鼠标移开就收走卡片。
  const focused = document.activeElement;
  if (focused && quotaSwitcherEl.value?.contains(focused)) return;
  clearQuotaHideTimer();
  quotaHideTimer = setTimeout(() => {
    quotaCardOpen.value = false;
  }, 160);
}

function handleQuotaPointerEnter(event: PointerEvent) {
  if (event.pointerType && event.pointerType !== 'mouse') return;
  openQuotaCard();
}

function handleQuotaPointerLeave(event: PointerEvent) {
  if (event.pointerType && event.pointerType !== 'mouse') return;
  scheduleQuotaCardClose();
}

function handleQuotaFocusIn() {
  openQuotaCard();
}

function handleQuotaFocusOut(event: FocusEvent) {
  const next = event.relatedTarget as Node | null;
  if (next && quotaSwitcherEl.value?.contains(next)) return;
  closeQuotaCard();
}

function handleQuotaTriggerClick() {
  if (quotaVisible.value && isCoarsePointer()) {
    if (quotaCardOpen.value && quotaCardPinned.value) {
      closeQuotaCard();
    } else {
      openQuotaCard(true);
    }
    return;
  }
  if (!props.chatMode) {
    closeQuotaCard();
    emit('toggle-token-panel');
  }
}

function handleQuotaDocumentPointerDown(event: PointerEvent) {
  const target = event.target as Node | null;
  if (target && quotaSwitcherEl.value?.contains(target)) return;
  closeQuotaCard();
}

watch(quotaCardOpen, (open) => {
  if (open) {
    document.addEventListener('pointerdown', handleQuotaDocumentPointerDown, true);
  } else {
    document.removeEventListener('pointerdown', handleQuotaDocumentPointerDown, true);
  }
});

watch(quotaVisible, (visible) => {
  if (!visible) closeQuotaCard();
});

onBeforeUnmount(() => {
  clearQuotaHideTimer();
  document.removeEventListener('pointerdown', handleQuotaDocumentPointerDown, true);
});

defineExpose({
  inputAreaRoot,
  stadiumShellOuter,
  compactInputShell,
  stadiumInput,
  openFileAttachmentPicker,
  emitComposerHeight,
  prepareMessageForSend,
  getComposerDraftMeta,
  restoreComposerDraftMeta
});

watch(
  () => props.inputMessage,
  async (message) => {
    if (placeholderRefreshPending && !(message || '').trim()) {
      placeholderRefreshPending = false;
      repickPlaceholder();
    }
    const instance = editor.value;
    if (
      instance &&
      !syncingEditorFromProps &&
      getEditorPlainText() !== (props.inputMessage || '')
    ) {
      syncingEditorFromProps = true;
      instance.commands.setContent(textToTiptapContent(props.inputMessage || ''));
      syncingEditorFromProps = false;
    }
    await nextTick();
    adjustTextareaSize();
    refreshSkillSlashState();
  }
);

watch(currentLocale, refreshPlaceholder);

watch(
  () => props.isConnected,
  async (connected) => {
    editor.value?.setEditable(!!connected && !props.inputLocked);
    if (!connected) {
      editor.value?.commands.blur();
    }
    await nextTick();
    adjustTextareaSize();
  }
);

watch(
  () => props.inputLocked,
  (locked) => {
    editor.value?.setEditable(props.isConnected && !locked);
  }
);

watch(
  () => props.currentConversationId,
  async () => {
    placeholderRefreshPending = false;
    repickPlaceholder();
    baselineComposerVisualHeight.value = 0;
    await nextTick();
    emitComposerHeight();
  }
);

watch(
  () => props.projectGitSummary,
  async () => {
    if (!projectGitSummaryForRender.value && !remoteTarget.value) {
      closeProjectGitMenu();
    }
    await nextTick();
    emitComposerHeight();
  },
  { deep: true }
);

watch([approvalDockVisible, approvalExpanded, fileAtOpen], async () => {
  await nextTick();
  emitComposerHeight();
});

watch(floatingStatusVisible, async () => {
  await nextTick();
  emitComposerHeight();
  window.setTimeout(() => {
    emitComposerHeight();
  }, 280);
});

watch(showComposerAvatar, async () => {
  await nextTick();
  emitComposerHeight();
  window.setTimeout(() => {
    emitComposerHeight();
  }, 280);
});

watch(
  () => props.avatarStatus?.mode,
  () => {
    if (props.avatarStatus?.mode !== 'idle') clearAvatarPokeText();
  }
);

watch(
  () => [props.selectedImages?.length || 0, props.selectedVideos?.length || 0],
  async () => {
    await nextTick();
    emitComposerHeight();
  }
);

// skill 菜单开关会切换目标横幅收起/展开态，需重新上报高度，
// 否则展开回来时聊天区预留高度不会同步恢复。
watch(goalBannerCollapsed, async () => {
  await nextTick();
  emitComposerHeight();
});

onMounted(() => {
  document.addEventListener('click', closeProjectGitMenu);
  window.addEventListener('resize', onWindowResizeRepositionMenu);
  adjustTextareaSize();
  nextTick(() => {
    emitComposerHeight();
    if (typeof ResizeObserver !== 'undefined') {
      composerResizeObserver = new ResizeObserver(() => {
        emitComposerHeight();
      });
      if (inputAreaRoot.value) {
        composerResizeObserver.observe(inputAreaRoot.value);
      }
      if (stadiumShellOuter.value) {
        composerResizeObserver.observe(stadiumShellOuter.value);
      }
      if (compactInputShell.value) {
        composerResizeObserver.observe(compactInputShell.value);
      }
    }
  });
});

onBeforeUnmount(() => {
  document.removeEventListener('click', closeProjectGitMenu);
  window.removeEventListener('resize', onWindowResizeRepositionMenu);
  editor.value?.destroy();
  if (composerResizeObserver) {
    composerResizeObserver.disconnect();
    composerResizeObserver = null;
  }
  clearAvatarPokeText();
});
</script>

<style scoped>
.composer-avatar {
  position: absolute;
  left: 0;
  right: auto;
  bottom: calc(100% + 6px);
  z-index: auto;
  display: flex;
  align-items: flex-end;
  justify-content: flex-start;
  width: 45px;
  height: 45px;
  pointer-events: auto;
  color: var(--text-primary);
}

.floating-status-row {
  position: absolute;
  left: 49px;
  right: 49px;
  bottom: calc(100% + 6px);
  z-index: auto;
  height: 34px;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  pointer-events: none;
}

.floating-project-status {
  --status-control-height: 26px;
  --status-control-radius: 10px;

  position: relative;
  left: auto;
  right: auto;
  bottom: auto;
  flex: 1 1 auto;
  width: 100%;
  min-width: 0;
  max-width: 100%;
  height: 34px;
  display: flex;
  align-items: center;
  --status-gap: 6px;
  gap: calc(2 * var(--status-gap));
  padding: 3px;
  border: 1px solid var(--border-default);
  border-radius: 14px;
  background: var(--surface-soft);
  box-shadow: none;
  pointer-events: auto;
}

.composer-avatar .status-avatar {
  display: block;
  flex-shrink: 0;
  margin-bottom: -5px;
}

.composer-avatar__text {
  position: absolute;
  white-space: nowrap;
  font-size: 14px;
  font-weight: 500;
  line-height: 16px;
  color: var(--text-secondary);
  background: var(--chat-surface-color);
  padding: 2px 8px;
  border-radius: 9999px;
  pointer-events: none;
  z-index: 1;
}

.composer-avatar__text--right {
  left: calc(100% + 4px);
  right: auto;
  top: auto;
  bottom: 0;
  transform: none;
}

.composer-avatar__text--top {
  left: -8px;
  bottom: 40px;
  transform: none;
}

.composer-avatar-text-fade-enter-active,
.composer-avatar-text-fade-leave-active {
  transition: opacity 0.18s ease;
}

.composer-avatar-text-fade-enter-from,
.composer-avatar-text-fade-leave-to {
  opacity: 0;
}

.composer-avatar-text-fade-enter-to,
.composer-avatar-text-fade-leave-from {
  opacity: 1;
}

.floating-project-status__left,
.floating-project-status__right {
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: var(--status-gap);
  flex: 0 1 auto;
}

.floating-project-status__right:empty {
  display: none;
}

.floating-project-status__right {
  margin-left: auto;
}

/* 无 git：左侧只显示工作区名，不可点击、不加悬浮底色。 */
.floating-project-status__workspace {
  display: flex;
  min-width: 0;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
  color: var(--text-primary);
  overflow: hidden;
  white-space: nowrap;
}

.floating-project-status__menu-wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
  min-width: 0;
  height: var(--status-control-height);
}

.floating-project-status__button,
.floating-project-status__notice,
.floating-project-status__stats,
.floating-project-status__terminal {
  height: var(--status-control-height);
  display: inline-flex;
  align-items: center;
  min-width: 0;
  padding: 0;
  overflow: hidden;
  justify-content: flex-start;
  border: none;
  border-radius: var(--status-control-radius);
  background: transparent;
  color: var(--text-primary);
  font: inherit;
  font-size: 12px;
  line-height: 1.2;
  white-space: nowrap;
  transition:
    background 140ms ease,
    color 140ms ease;
}

.floating-project-status__label {
  display: inline-flex;
  align-items: center;
  flex: none;
  width: max-content;
  padding: 0 8px;
  box-sizing: border-box;
}

.floating-project-status__workspace .floating-project-status__label,
.floating-project-status__button .floating-project-status__label {
  padding: 0 9px;
}

.floating-project-status__workspace .floating-project-status__label,
.floating-project-status__button--project .floating-project-status__label {
  max-width: min(260px, 36vw);
  overflow: hidden;
}

.floating-project-status__button {
  width: 100%;
  cursor: pointer;
}

.floating-project-status__button:hover,
.floating-project-status__button--active,
.floating-project-status__notice--button:hover,
.floating-project-status__stats:hover,
.floating-project-status__terminal:hover {
  background: var(--hover-bg);
}

.floating-project-status__button--project {
  font-weight: 600;
}

.floating-project-status__button--branch {
  color: var(--text-secondary);
}

.floating-project-status__notice {
  color: var(--text-secondary);
}

.floating-project-status__notice--button {
  cursor: pointer;
}

.floating-project-status__stats .floating-project-status__label {
  gap: 8px;
}

.floating-project-status__stats {
  font-variant-numeric: tabular-nums;
  cursor: pointer;
}

.floating-project-status__add {
  display: inline-flex;
  align-items: center;
  color: var(--git-diff-add-text);
}

.floating-project-status__del {
  display: inline-flex;
  align-items: center;
  color: var(--git-diff-del-text);
}

.floating-project-status__terminal {
  color: var(--text-secondary);
  cursor: pointer;
}

.floating-project-status__terminal:hover {
  color: var(--text-primary);
}

/* 项目／分支菜单：浮层基座与操作菜单数值（DESIGN.md §6.3／§6.4），从状态行向下展开 */
.floating-project-status__submenu {
  position: absolute;
  top: calc(100% + 5px);
  left: 0;
  z-index: 46;
  width: max-content;
  min-width: 165px;
  max-width: min(260px, 72vw);
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 4px;
  border: 1px solid var(--popover-border);
  border-radius: 12px;
  background: var(--popover-surface);
  box-shadow: var(--popover-shadow);
  overflow: hidden;
  transform-origin: 24px top;
}

.floating-project-status__submenu button {
  width: 100%;
  height: 32px;
  flex: none;
  padding: 0 8px;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text-primary);
  font: inherit;
  font-size: 13px;
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: pointer;
  transition: background 120ms ease;
}

.floating-project-status__submenu button:hover:not(:disabled),
.floating-project-status__submenu button:focus-visible {
  outline: none;
  background: var(--hover-bg);
}

.floating-project-status__submenu button:disabled {
  opacity: 0.4;
  cursor: default;
}

:global(html[data-theme='dark'] .floating-project-status),
:global(body[data-theme='dark'] .floating-project-status) {
  background: var(--badge-bg);
  border-color: var(--border-card-strong);
}

/* 经典主题：git 状态栏与输入栏壳体使用同一 --surface-raised。 */
:global(html[data-theme='classic'] .floating-project-status),
:global(body[data-theme='classic'] .floating-project-status) {
  background: var(--surface-raised);
}

/* 出现：从触发按钮下方展开；消失：沿原路收回（DESIGN.md §6.10） */
.composer-pop-down-enter-active {
  transition:
    opacity 140ms cubic-bezier(0.2, 0.8, 0.2, 1),
    transform 140ms cubic-bezier(0.2, 0.8, 0.2, 1);
}

.composer-pop-down-leave-active {
  transition:
    opacity 100ms cubic-bezier(0.4, 0, 1, 1),
    transform 100ms cubic-bezier(0.4, 0, 1, 1);
  pointer-events: none;
}

.composer-pop-down-enter-from,
.composer-pop-down-leave-to {
  opacity: 0;
  transform: translateY(-4px) scale(0.98);
}

@media (prefers-reduced-motion: reduce) {
  .composer-pop-down-enter-active,
  .composer-pop-down-leave-active {
    transition: none;
  }
}

.floating-status-motion-enter-active,
.floating-status-motion-leave-active {
  transition:
    opacity 180ms ease,
    transform 260ms cubic-bezier(0.25, 0.8, 0.25, 1);
  transform-origin: bottom center;
  will-change: transform, opacity;
  /* 状态栏本体永远在最底层：输入栏 shell(z-index:2) > / 菜单(z-index:1) > 状态栏(auto)。
     不在这里设置 z-index，避免创建低层 stacking context 后把二级菜单也压在输入栏下。 */
  z-index: auto;
}

.floating-status-motion-enter-from,
.floating-status-motion-leave-to {
  opacity: 0;
  transform: translateY(44px);
}

.floating-status-motion-enter-to,
.floating-status-motion-leave-from {
  opacity: 1;
  transform: translateY(0);
}

/* 目标模式横幅：与 + 按钮左对齐，置于输入框上方 */
.goal-mode-banner {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0 0 6px 4px;
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 12px;
  line-height: 1.4;
  color: var(--text-secondary);
  background: color-mix(in srgb, var(--theme-surface-soft) 92%, var(--text-tertiary) 8%);
  border: 1px solid var(--theme-chip-border);
  user-select: none;
  transition:
    gap 0.2s ease,
    padding 0.2s ease;
}
/* 收起态：仅保留圆点与外圈，文字消失、右侧收拢，圆点位置（左侧 padding）不变。
   关键：切到 absolute 脱离文档流，避免横幅占用一行流高度把队列/skill 菜单顶起来；
   锚定在输入框上方 6px、左 4px，与展开时的视觉位置一致，圆点位置不变。 */
.goal-mode-banner--collapsed {
  position: absolute;
  left: 4px;
  bottom: calc(100% + 6px);
  z-index: 2;
  margin: 0;
  gap: 0;
  padding-right: 10px;
}
.goal-mode-banner__text {
  overflow: hidden;
  white-space: nowrap;
  max-width: 200px;
  opacity: 1;
  transition:
    max-width 0.2s ease,
    opacity 0.18s ease;
}
.goal-mode-banner--collapsed .goal-mode-banner__text {
  max-width: 0;
  opacity: 0;
}
.goal-mode-banner--running {
  color: var(--accent);
  border-color: var(--accent);
  background: color-mix(in srgb, var(--theme-surface-soft) 82%, var(--accent) 18%);
}
.goal-mode-banner--done {
  color: var(--state-success);
  border-color: var(--state-success);
  background: color-mix(in srgb, var(--theme-surface-soft) 82%, var(--state-success) 18%);
}
:root[data-theme='dark'] .goal-mode-banner,
body[data-theme='dark'] .goal-mode-banner {
  color: var(--text-secondary);
  background: color-mix(in srgb, var(--theme-surface-muted) 82%, var(--text-tertiary) 18%);
  border-color: var(--theme-control-border-strong);
}
:root[data-theme='dark'] .goal-mode-banner--running,
body[data-theme='dark'] .goal-mode-banner--running {
  color: var(--text-primary);
  background: color-mix(in srgb, var(--theme-surface-muted) 72%, var(--accent) 28%);
  border-color: color-mix(in srgb, var(--accent) 70%, white 30%);
}
:root[data-theme='dark'] .goal-mode-banner--done,
body[data-theme='dark'] .goal-mode-banner--done {
  color: color-mix(in srgb, var(--state-success) 30%, white);
  background: color-mix(in srgb, var(--theme-surface-muted) 72%, var(--state-success) 28%);
  border-color: color-mix(in srgb, var(--state-success) 70%, white 30%);
}
.goal-mode-banner--clickable {
  cursor: pointer;
}
.goal-mode-banner__dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-tertiary);
}
.goal-mode-banner--running .goal-mode-banner__dot {
  background: var(--accent);
  animation: goal-banner-pulse 1.4s ease-in-out infinite;
}
.goal-mode-banner--done .goal-mode-banner__dot {
  background: var(--state-success);
}
@keyframes goal-banner-pulse {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.35;
  }
}
.goal-banner-fade-enter-active,
.goal-banner-fade-leave-active {
  transition:
    opacity 0.18s ease,
    transform 0.18s ease;
}
.goal-banner-fade-enter-from,
.goal-banner-fade-leave-to {
  opacity: 0;
  transform: translateY(4px);
}

.image-inline-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding: 4px 10px 2px;
  line-height: 1.4;
}

.image-thumbnail-wrapper {
  position: relative;
  width: 60px;
  height: 60px;
  border-radius: 6px;
  cursor: pointer;
  border: 1px solid var(--border-default);
}

/* 圆角裁切下移到 img 自身，wrapper 不再 overflow:hidden，
   以便删除按钮可以半外凸（与文件块统一） */
.image-thumbnail {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  border-radius: 5px;
}

/* 与 FileChips 的 .file-chip-remove 保持一致 */
.image-remove-btn-hover {
  position: absolute;
  top: -7px;
  right: -7px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--surface-base);
  border: 1px solid var(--border-default);
  color: var(--text-secondary);
  cursor: pointer;
  display: none;
  align-items: center;
  justify-content: center;
  padding: 0;
  transition: color 0.15s ease;
}

.image-thumbnail-wrapper:hover .image-remove-btn-hover {
  display: flex;
}

.image-remove-btn-hover:hover {
  color: var(--state-danger);
}

body[data-theme='dark'] .image-thumbnail-wrapper {
  border-color: var(--border-strong);
}

body[data-theme='dark'] .image-remove-btn-hover {
  background: color-mix(in srgb, var(--chip-bg) 88%, white);
  border-color: var(--border-strong);
}
</style>
