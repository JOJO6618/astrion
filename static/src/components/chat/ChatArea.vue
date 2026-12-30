<template>
  <div class="chat-area-shell" ref="shellRef" :inert="renderPending">
    <div
      class="messages-area messages-area--stick"
      :class="{ 'messages-area--render-pending': renderPending }"
      ref="scrollRef"
    >
      <div class="messages-flow" ref="contentRef">
        <!-- 窗口化渲染：virtua 只挂载可视区+buffer 的消息块，未挂载项按实测高度缓存占位 -->
        <Virtualizer
          ref="virtualizerRef"
          class="chat-message-list"
          v-if="stickScrollElement"
          :data="filteredMessages || []"
          :scroll-ref="stickScrollElement"
          :buffer-size="imageBuffer"
          :keep-mounted="keepMountedIndexes"
        >
          <template #default="{ item: msg, index }">
            <div
              :key="getMessageKey(msg, index)"
              class="message-block"
              :class="{
                'message-block--compact-user': getMessageVisibility(msg) === 'compact',
                'message-block--sub-agent-notice': isSubAgentNoticeOnlyMessage(msg),
                'message-block--before-sub-agent-notice': isFollowedBySubAgentNotice(index),
                'message-block--multi-agent': isMultiAgentMessage(msg),
                'message-block--chat-actions': chatMode && tappedChatMessageId === msg.messageId,
                'message-block--first': index === 0,
                'message-block--last': index === (filteredMessages || []).length - 1
              }"
              @click="chatMode && (tappedChatMessageId = msg.messageId)"
            >
              <CompressionSummary
                v-if="compactMessageDisplay !== 'full' && isCompressionMessage(msg)"
                :key="msg.id"
                :message="msg"
                :readers="compressionReaders"
                @toggle="anchorCompression"
              />
              <slot
                v-else-if="
                  msg.role === 'user' && editingMessageId && editingMessageId === msg.messageId
                "
                name="message-editor"
                :message="msg"
              />
              <div
                v-else-if="msg.role === 'user'"
                class="user-message"
                :class="{
                  'user-message--multi-agent': isMultiAgentMessage(msg),
                  'user-message--compact': getMessageVisibility(msg) === 'compact',
                  'user-message--brief': isBriefCompactMessage(msg)
                }"
              >
                <div v-if="isBriefCompactMessage(msg)" class="compact-brief-line" role="separator">
                  <span class="compact-brief-text">{{ compactBriefLabel(msg) }}</span>
                </div>
                <template v-else>
                  <div
                    class="message-header icon-label"
                    :class="{
                      'message-header--multi-agent': isMultiAgentMessage(msg),
                      'message-header--hidden':
                        isMultiAgentMessage(msg) && isContinuousMultiAgentMessage(msg, index)
                    }"
                  >
                    <template v-if="isMultiAgentMessage(msg)">
                      <span>{{ multiAgentHeaderLabel(msg) }}</span>
                    </template>
                    <template v-else>
                      <span
                        class="icon icon-sm"
                        :style="iconStyleSafe(userHeaderIconKey(msg))"
                        aria-hidden="true"
                      ></span>
                      <span>{{ userHeaderLabel(msg) }}</span>
                    </template>
                  </div>
                  <div
                    class="message-text user-bubble-text"
                    :class="{
                      'is-collapsed': isUserBubbleCollapsed(msg, index),
                      'is-expandable': isUserBubbleExpandable(msg, index),
                      'is-history-loading': props.historyLoading || userBubbleTransitionSuppressed
                    }"
                  >
                    <div
                      v-if="userBubbleContent(msg)"
                      class="bubble-text"
                      :class="{
                        'is-expanded': isUserBubbleExpanded(msg, index),
                        'bubble-text--markdown': userBubbleUsesMarkdown(msg)
                      }"
                      :style="getUserBubbleStyle(msg, index)"
                      :ref="(el) => registerUserBubbleRef(msg, index, el)"
                    >
                      <MarkdownRenderer
                        v-if="userBubbleUsesMarkdown(msg)"
                        :content="userBubbleContent(msg)"
                        :enable-ui="isMultiAgentMessage(msg)"
                      />
                      <span v-else v-html="renderUserMessageContent(userBubbleContent(msg))"></span>
                    </div>
                    <div
                      v-if="(msg.images && msg.images.length) || messageFiles(msg).length"
                      class="image-inline-row"
                    >
                      <div
                        class="image-thumbnail-wrapper"
                        v-for="(img, imgIndex) in msg.images"
                        :key="mediaPreviewKey(msg, img, imgIndex)"
                        @click.stop="previewMessageImage(msg, img)"
                      >
                        <img
                          :src="getPreviewUrl(msg, img, 'image')"
                          :alt="formatImageName(img)"
                          class="image-thumbnail"
                        />
                      </div>
                      <FileChips v-if="messageFiles(msg).length" :files="messageFiles(msg)" />
                    </div>
                    <div
                      v-if="msg.videos && msg.videos.length"
                      class="image-inline-row video-inline-row"
                    >
                      <div
                        class="image-thumbnail-wrapper"
                        v-for="(video, videoIndex) in msg.videos"
                        :key="mediaPreviewKey(msg, video, videoIndex)"
                      >
                        <img
                          :src="getPreviewUrl(msg, video, 'video')"
                          :alt="formatImageName(video)"
                          class="image-thumbnail"
                        />
                      </div>
                    </div>
                    <div v-if="isUserBubbleExpandable(msg, index)" class="user-bubble-expand-row">
                      <button
                        class="user-bubble-action-btn user-bubble-expand-btn"
                        :class="{ expanded: isUserBubbleExpanded(msg, index) }"
                        :title="
                          isUserBubbleExpanded(msg, index) ? $t('chat.collapse') : $t('chat.expand')
                        "
                        :aria-label="
                          isUserBubbleExpanded(msg, index) ? $t('chat.collapse') : $t('chat.expand')
                        "
                        @click.stop="toggleUserBubble(msg, index)"
                      ></button>
                    </div>
                  </div>
                  <div
                    v-if="msg.deliveryState && typeof msg.retryDelivery === 'function'"
                    class="user-bubble-delivery"
                    role="status"
                  >
                    <template
                      v-if="msg.deliveryState === 'sending' || msg.deliveryState === 'syncing'"
                    >
                      <span class="user-bubble-delivery-spinner" aria-hidden="true"></span>
                      {{
                        $t(
                          msg.deliveryState === 'sending'
                            ? 'appMessages.firstMessageSending'
                            : 'appMessages.firstMessageSyncing'
                        )
                      }}
                    </template>
                    <template v-else>
                      {{
                        $t(
                          msg.deliveryState === 'failed'
                            ? 'appMessages.sendFailedTitle'
                            : msg.deliveryState === 'unconfirmed'
                              ? 'appMessages.firstMessageUnconfirmed'
                              : 'appMessages.firstMessageSyncFailed'
                        )
                      }}
                      <button type="button" @click.stop="msg.retryDelivery()">
                        {{ $t('common.retry') }}
                      </button>
                      <button
                        v-if="msg.deliveryState === 'failed'"
                        type="button"
                        @click.stop="msg.dismissFailedDelivery()"
                      >
                        {{ $t('appMessages.dismissFailedMessage') }}
                      </button>
                    </template>
                  </div>
                  <div
                    v-else-if="!isMultiAgentMessage(msg) && getMessageVisibility(msg) !== 'compact'"
                    class="user-bubble-actions"
                  >
                    <slot name="user-actions" :message="msg">
                      <button
                        class="user-bubble-action-btn copy"
                        :class="{ copied: isUserBubbleCopied(msg, index) }"
                        :title="
                          isUserBubbleCopied(msg, index) ? $t('common.copied') : $t('common.copy')
                        "
                        :aria-label="
                          isUserBubbleCopied(msg, index) ? $t('common.copied') : $t('common.copy')
                        "
                        @click="copyUserMessage(msg, index)"
                      ></button>
                      <button
                        class="user-bubble-action-btn branch"
                        :title="$t('chat.branch')"
                        :aria-label="$t('chat.branch')"
                        @click="branchUserMessage(msg)"
                      ></button>
                      <span class="user-bubble-time">{{ formatUserMessageTime(msg) }}</span>
                    </slot>
                  </div>
                </template>
              </div>
              <div v-else-if="msg.role === 'assistant'" class="assistant-message">
                <!-- 在 assistant 消息前显示 Astrion 头部 -->
                <!-- 只有当前一条消息是 user 且当前消息有内容时才显示 -->
                <div
                  v-if="
                    shouldShowAssistantHeader(index) &&
                    (hasRenderableAssistantActions(msg.actions || []) || msg.awaitingFirstContent)
                  "
                  class="message-header icon-label"
                >
                  <span>{{ aiAssistantName }}</span>
                  <span v-if="assistantWorkLabel(index)" class="assistant-work-status">{{
                    assistantWorkLabel(index)
                  }}</span>
                </div>
                <div
                  v-if="msg.awaitingFirstContent"
                  class="action-item streaming-content immediate-show assistant-generating-block"
                >
                  <div class="text-output">
                    <div
                      class="text-content assistant-generating-placeholder"
                      role="status"
                      aria-live="polite"
                    >
                      <span
                        v-for="(letter, letterIndex) in getGeneratingLetters(msg)"
                        :key="letterIndex"
                        class="assistant-generating-letter"
                        :style="{ animationDelay: `${letterIndex * 0.08}s` }"
                      >
                        {{ letter }}
                      </span>
                    </div>
                  </div>
                </div>
                <template v-if="blockDisplayMode === 'minimal'">
                  <MinimalBlocks
                    v-if="hasRenderableAssistantActions(msg.actions || [])"
                    :actions="msg.actions || []"
                    :editing-message-id="editingMessageId"
                    :citations="citationsForMessage(msg)"
                    :citations-final="citationsFinalForMessage(msg)"
                    enable-citations
                    :conversation-running="streamingMessage"
                    :is-latest-message="index === latestMessageIndex"
                    :icon-style="iconStyleSafe"
                    :get-tool-icon="getToolIcon"
                    :get-tool-status-text="getToolStatusText"
                    :get-tool-description="getToolDescription"
                    :format-search-topic="formatSearchTopic"
                    :format-search-time="formatSearchTime"
                    :format-search-domains="formatSearchDomains"
                    :register-thinking-ref="registerThinkingRef"
                    :handle-thinking-scroll="props.handleThinkingScroll"
                    @group-toggle="handleMinimalGroupToggle"
                    @group-collapse-finished="handleMinimalGroupCollapseFinished"
                  >
                    <template #text-editor="{ action }">
                      <slot name="text-editor" :message="msg" :action="action" />
                    </template>
                    <template #text-actions="{ action }"
                      ><slot name="text-actions" :message="msg" :action="action"
                    /></template>
                  </MinimalBlocks>
                </template>
                <template v-else-if="stackedBlocksEnabled">
                  <template
                    v-for="group in splitActionGroups(msg.actions || [], index)"
                    :key="group.key"
                  >
                    <StackedBlocks
                      v-if="group.kind === 'stack'"
                      class="stacked-blocks-wrapper"
                      :actions="group.actions"
                      :expanded-blocks="expandedBlocks"
                      :collapsing-blocks="collapsingBlocks"
                      :conversation-running="streamingMessage"
                      :is-latest-message="index === latestMessageIndex"
                      :icon-style="iconStyleSafe"
                      :toggle-block="toggleBlock"
                      :register-thinking-ref="registerThinkingRef"
                      :handle-thinking-scroll="handleThinkingScroll"
                      :get-tool-animation-class="getToolAnimationClass"
                      :get-tool-icon="getToolIcon"
                      :get-tool-status-text="getToolStatusText"
                      :get-tool-description="getToolDescription"
                      :format-search-topic="formatSearchTopic"
                      :format-search-time="formatSearchTime"
                      :format-search-domains="formatSearchDomains"
                      @more-toggle="handleStackedMoreToggle"
                    />
                    <div
                      v-else-if="isActionVisible(group.action)"
                      class="action-item"
                      :key="group.action?.id || `${index}-${group.actionIndex}`"
                      :class="{
                        'streaming-content': group.action?.streaming,
                        'completed-tool': group.action?.type === 'tool' && !group.action?.streaming,
                        'immediate-show':
                          group.action?.streaming ||
                          group.action?.type === 'text' ||
                          group.action?.type === 'thinking',
                        'thinking-finished':
                          group.action?.type === 'thinking' && !group.action?.streaming,
                        'no-entry-animation': !streamingMessage || index !== latestMessageIndex
                      }"
                    >
                      <div
                        v-if="group.action?.type === 'thinking'"
                        class="collapsible-block thinking-block"
                        :class="{
                          expanded: expandedBlocks?.has(
                            group.action.blockId || `${index}-thinking-${group.actionIndex}`
                          ),
                          collapsing: collapsingBlocks?.has(
                            group.action.blockId || `${index}-thinking-${group.actionIndex}`
                          )
                        }"
                        :data-block-id="
                          group.action.blockId || `${index}-thinking-${group.actionIndex}`
                        "
                      >
                        <div
                          class="collapsible-header"
                          @click="
                            toggleBlock(
                              group.action.blockId || `${index}-thinking-${group.actionIndex}`
                            )
                          "
                        >
                          <div class="arrow"></div>
                          <div class="status-icon">
                            <span
                              class="thinking-icon"
                              :class="{ 'thinking-animation': group.action.streaming }"
                            >
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('brain')"
                                aria-hidden="true"
                              ></span>
                            </span>
                          </div>
                          <span class="status-text">{{
                            group.action.streaming
                              ? $t('chat.thinkingRunning')
                              : $t('chat.thinking')
                          }}</span>
                        </div>
                        <div
                          class="collapsible-content"
                          :ref="
                            (el) =>
                              registerCollapseContent(
                                group.action.blockId || `${index}-thinking-${group.actionIndex}`,
                                el
                              )
                          "
                        >
                          <div
                            class="content-inner thinking-content"
                            :ref="
                              (el) =>
                                registerThinkingRef(
                                  group.action.blockId || `${index}-thinking-${group.actionIndex}`,
                                  el
                                )
                            "
                            @scroll="
                              handleThinkingScroll(
                                group.action.blockId || `${index}-thinking-${group.actionIndex}`,
                                $event
                              )
                            "
                            style="max-height: 240px; overflow-y: auto"
                          >
                            {{ group.action.content }}
                          </div>
                        </div>
                      </div>

                      <div v-else-if="group.action?.type === 'text'" class="text-output">
                        <slot
                          v-if="editingMessageId && editingMessageId === group.action.responseMessageId"
                          name="text-editor"
                          :message="msg"
                          :action="group.action"
                        />
                        <div
                          v-else
                          class="text-content"
                          :class="{ 'streaming-text': group.action.streaming }"
                        >
                          <MarkdownRenderer
                            defer-images
                            :file-origin="group.action.fileOrigin"
                            :content="group.action.content || ''"
                            :is-streaming="group.action.streaming"
                            :citations="citationsForMessage(msg)"
                            :citations-final="citationsFinalForMessage(msg)"
                            enable-citations
                          />
                        </div>
                        <slot name="text-actions" :message="msg" :action="group.action" />
                      </div>

                      <div
                        v-else-if="
                          group.action?.type === 'system' &&
                          getSubAgentSystemNoticeLabel(group.action)
                        "
                        class="sub-agent-system-summary-line"
                      >
                        {{ getSubAgentSystemNoticeLabel(group.action) }}
                      </div>

                      <div
                        v-else-if="group.action?.type === 'append_payload'"
                        class="append-placeholder"
                        :class="{ 'append-error': group.action.append?.success === false }"
                      >
                        <div class="append-placeholder-content">
                          <template v-if="group.action.append?.success !== false">
                            <div class="icon-label append-status">
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('pencil')"
                                aria-hidden="true"
                              ></span>
                              <span>{{
                                $t('chat.appendSuccess', {
                                  path: group.action.append?.path || $t('chat.targetFile')
                                })
                              }}</span>
                            </div>
                          </template>
                          <template v-else>
                            <div class="icon-label append-status append-error-text">
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('x')"
                                aria-hidden="true"
                              ></span>
                              <span>{{
                                $t('chat.appendFailed', {
                                  path: group.action.append?.path || $t('chat.targetFile')
                                })
                              }}</span>
                            </div>
                          </template>
                          <div class="append-meta" v-if="group.action.append">
                            <span
                              v-if="
                                group.action.append.lines !== null &&
                                group.action.append.lines !== undefined
                              "
                            >
                              {{ $t('chat.linesCount', { n: group.action.append.lines }) }}
                            </span>
                            <span
                              v-if="
                                group.action.append.bytes !== null &&
                                group.action.append.bytes !== undefined
                              "
                            >
                              {{ $t('chat.bytesCount', { n: group.action.append.bytes }) }}
                            </span>
                          </div>
                          <div class="append-warning icon-label" v-if="group.action.append?.forced">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('triangleAlert')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ $t('chat.appendWarning') }}</span>
                          </div>
                        </div>
                      </div>

                      <div
                        v-else-if="group.action?.type === 'append'"
                        class="append-placeholder"
                        :class="{ 'append-error': group.action.append?.success === false }"
                      >
                        <div class="append-placeholder-content">
                          <div class="icon-label append-status">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('pencil')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ group.action.append?.summary || $t('chat.appendDone') }}</span>
                          </div>
                          <div class="append-meta" v-if="group.action.append">
                            <UiFileName :name="group.action.append.path || $t('chat.targetFile')" />
                            <span v-if="group.action.append.lines">{{
                              $t('chat.linesCount', { n: group.action.append.lines })
                            }}</span>
                            <span v-if="group.action.append.bytes">{{
                              $t('chat.bytesCount', { n: group.action.append.bytes })
                            }}</span>
                          </div>
                          <div class="append-warning icon-label" v-if="group.action.append?.forced">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('triangleAlert')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ $t('chat.appendWarningFollow') }}</span>
                          </div>
                        </div>
                      </div>

                      <ToolAction
                        v-else-if="group.action?.type === 'tool'"
                        :action="group.action"
                        :expanded="
                          expandedBlocks?.has(
                            group.action.blockId || `${index}-tool-${group.actionIndex}`
                          )
                        "
                        :collapsing="
                          collapsingBlocks?.has(
                            group.action.blockId || `${index}-tool-${group.actionIndex}`
                          )
                        "
                        :icon-style="iconStyleSafe"
                        :get-tool-animation-class="getToolAnimationClass"
                        :get-tool-icon="getToolIcon"
                        :get-tool-status-text="getToolStatusText"
                        :get-tool-description="getToolDescription"
                        :format-search-topic="formatSearchTopic"
                        :format-search-time="formatSearchTime"
                        :format-search-domains="formatSearchDomains"
                        :streaming-message="streamingMessage"
                        :register-collapse-content="registerCollapseContent"
                        :collapse-key="group.action.blockId || `${index}-tool-${group.actionIndex}`"
                        :block-id="group.action.blockId || `${index}-tool-${group.actionIndex}`"
                        @toggle="
                          toggleBlock(group.action.blockId || `${index}-tool-${group.actionIndex}`)
                        "
                      />
                    </div>
                  </template>
                </template>

                <template v-else>
                  <template
                    v-for="(action, actionIndex) in msg.actions || []"
                    :key="action.id || `${index}-${actionIndex}`"
                  >
                    <div
                      v-if="isActionVisible(action)"
                      class="action-item"
                      :class="{
                        'streaming-content': action.streaming,
                        'completed-tool': action.type === 'tool' && !action.streaming,
                        'immediate-show':
                          action.streaming || action.type === 'text' || action.type === 'thinking',
                        'thinking-finished': action.type === 'thinking' && !action.streaming,
                        'no-entry-animation': !streamingMessage || index !== latestMessageIndex
                      }"
                    >
                      <div
                        v-if="action.type === 'thinking'"
                        class="collapsible-block thinking-block"
                        :class="{
                          expanded: expandedBlocks?.has(
                            action.blockId || `${index}-thinking-${actionIndex}`
                          ),
                          collapsing: collapsingBlocks?.has(
                            action.blockId || `${index}-thinking-${actionIndex}`
                          )
                        }"
                        :data-block-id="action.blockId || `${index}-thinking-${actionIndex}`"
                      >
                        <div
                          class="collapsible-header"
                          @click="toggleBlock(action.blockId || `${index}-thinking-${actionIndex}`)"
                        >
                          <div class="arrow"></div>
                          <div class="status-icon">
                            <span
                              class="thinking-icon"
                              :class="{ 'thinking-animation': action.streaming }"
                            >
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('brain')"
                                aria-hidden="true"
                              ></span>
                            </span>
                          </div>
                          <span class="status-text">{{
                            action.streaming ? $t('chat.thinkingRunning') : $t('chat.thinking')
                          }}</span>
                        </div>
                        <div
                          class="collapsible-content"
                          :ref="
                            (el) =>
                              registerCollapseContent(
                                action.blockId || `${index}-thinking-${actionIndex}`,
                                el
                              )
                          "
                        >
                          <div
                            class="content-inner thinking-content"
                            :ref="
                              (el) =>
                                registerThinkingRef(
                                  action.blockId || `${index}-thinking-${actionIndex}`,
                                  el
                                )
                            "
                            @scroll="
                              handleThinkingScroll(
                                action.blockId || `${index}-thinking-${actionIndex}`,
                                $event
                              )
                            "
                            style="max-height: 240px; overflow-y: auto"
                          >
                            {{ action.content }}
                          </div>
                        </div>
                      </div>

                      <div v-else-if="action.type === 'text'" class="text-output">
                        <slot
                          v-if="editingMessageId && editingMessageId === action.responseMessageId"
                          name="text-editor"
                          :message="msg"
                          :action="action"
                        />
                        <div v-else class="text-content" :class="{ 'streaming-text': action.streaming }">
                          <MarkdownRenderer
                            defer-images
                            :file-origin="action.fileOrigin"
                            :content="action.content || ''"
                            :is-streaming="action.streaming"
                            :citations="citationsForMessage(msg)"
                            :citations-final="citationsFinalForMessage(msg)"
                            enable-citations
                          />
                        </div>
                        <slot name="text-actions" :message="msg" :action="action" />
                      </div>

                      <div
                        v-else-if="action.type === 'system' && getSubAgentSystemNoticeLabel(action)"
                        class="sub-agent-system-summary-line"
                      >
                        {{ getSubAgentSystemNoticeLabel(action) }}
                      </div>

                      <div
                        v-else-if="action.type === 'append_payload'"
                        class="append-placeholder"
                        :class="{ 'append-error': action.append?.success === false }"
                      >
                        <div class="append-placeholder-content">
                          <template v-if="action.append?.success !== false">
                            <div class="icon-label append-status">
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('pencil')"
                                aria-hidden="true"
                              ></span>
                              <span>{{
                                $t('chat.appendSuccess', {
                                  path: action.append?.path || $t('chat.targetFile')
                                })
                              }}</span>
                            </div>
                          </template>
                          <template v-else>
                            <div class="icon-label append-status append-error-text">
                              <span
                                class="icon icon-sm"
                                :style="iconStyleSafe('x')"
                                aria-hidden="true"
                              ></span>
                              <span>{{
                                $t('chat.appendFailed', {
                                  path: action.append?.path || $t('chat.targetFile')
                                })
                              }}</span>
                            </div>
                          </template>
                          <div class="append-meta" v-if="action.append">
                            <span
                              v-if="
                                action.append.lines !== null && action.append.lines !== undefined
                              "
                            >
                              {{ $t('chat.linesCount', { n: action.append.lines }) }}
                            </span>
                            <span
                              v-if="
                                action.append.bytes !== null && action.append.bytes !== undefined
                              "
                            >
                              {{ $t('chat.bytesCount', { n: action.append.bytes }) }}
                            </span>
                          </div>
                          <div class="append-warning icon-label" v-if="action.append?.forced">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('triangleAlert')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ $t('chat.appendWarning') }}</span>
                          </div>
                        </div>
                      </div>

                      <div
                        v-else-if="action.type === 'append'"
                        class="append-placeholder"
                        :class="{ 'append-error': action.append?.success === false }"
                      >
                        <div class="append-placeholder-content">
                          <div class="icon-label append-status">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('pencil')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ action.append?.summary || $t('chat.appendDone') }}</span>
                          </div>
                          <div class="append-meta" v-if="action.append">
                            <UiFileName :name="action.append.path || $t('chat.targetFile')" />
                            <span v-if="action.append.lines">{{
                              $t('chat.linesCount', { n: action.append.lines })
                            }}</span>
                            <span v-if="action.append.bytes">{{
                              $t('chat.bytesCount', { n: action.append.bytes })
                            }}</span>
                          </div>
                          <div class="append-warning icon-label" v-if="action.append?.forced">
                            <span
                              class="icon icon-sm"
                              :style="iconStyleSafe('triangleAlert')"
                              aria-hidden="true"
                            ></span>
                            <span>{{ $t('chat.appendWarningFollow') }}</span>
                          </div>
                        </div>
                      </div>

                      <ToolAction
                        v-else-if="action.type === 'tool'"
                        :action="action"
                        :expanded="
                          expandedBlocks?.has(action.blockId || `${index}-tool-${actionIndex}`)
                        "
                        :collapsing="
                          collapsingBlocks?.has(action.blockId || `${index}-tool-${actionIndex}`)
                        "
                        :icon-style="iconStyleSafe"
                        :get-tool-animation-class="getToolAnimationClass"
                        :get-tool-icon="getToolIcon"
                        :get-tool-status-text="getToolStatusText"
                        :get-tool-description="getToolDescription"
                        :format-search-topic="formatSearchTopic"
                        :format-search-time="formatSearchTime"
                        :format-search-domains="formatSearchDomains"
                        :streaming-message="streamingMessage"
                        :register-collapse-content="registerCollapseContent"
                        :collapse-key="action.blockId || `${index}-tool-${actionIndex}`"
                        :block-id="action.blockId || `${index}-tool-${actionIndex}`"
                        @toggle="toggleBlock(action.blockId || `${index}-tool-${actionIndex}`)"
                      />
                    </div>
                  </template>
                </template>

                <!-- 本次工作编辑摘要：仅在该工作段最后一条 assistant 末尾渲染 -->
                <EditSummaryCard
                  v-if="editSummarySegmentEnds.has(index)"
                  :summary="editSummarySegmentEnds.get(index)"
                  :icon-style="iconStyleSafe"
                />

                <slot
                  name="assistant-actions"
                  :message="msg"
                  :token-speed="
                    formatTokenSpeed(
                      msg.metadata?.token_speed === undefined
                        ? assistantTokenSpeedEnds.get(index)
                        : msg.metadata.token_speed
                    )
                  "
                  :copy="() => copyAssistantPlainText(msg, index)"
                  :copied="isTokenSpeedCopied(msg, index)"
                >
                  <!-- 本段主智能体 tokens/s：段真正结束后常驻，左侧复制、右侧速度值 -->
                  <MessageActions
                    v-if="assistantTokenSpeedEnds.has(index)"
                    :token-speed="formatTokenSpeed(assistantTokenSpeedEnds.get(index))"
                  >
                    <MessageActionButton
                      :icon="isTokenSpeedCopied(msg, index) ? ICONS.check : ICONS.copy"
                      :copied="isTokenSpeedCopied(msg, index)"
                      :label="
                        isTokenSpeedCopied(msg, index) ? $t('common.copied') : $t('common.copy')
                      "
                      @click="copyAssistantPlainText(msg, index)"
                    />
                  </MessageActions>
                </slot>
              </div>
              <div v-else class="system-message">
                <div
                  class="collapsible-block system-block"
                  :class="{
                    expanded: expandedBlocks?.has(`system-${index}`),
                    collapsing: collapsingBlocks?.has(`system-${index}`)
                  }"
                  :data-block-id="`system-${index}`"
                >
                  <div class="collapsible-header" @click="toggleBlock(`system-${index}`)">
                    <div class="arrow"></div>
                    <div class="status-icon">
                      <span
                        class="tool-icon icon icon-md"
                        :style="iconStyleSafe('info')"
                        aria-hidden="true"
                      ></span>
                    </div>
                    <span class="status-text">{{
                      $t('chat.systemMessage', { role: msg.role })
                    }}</span>
                  </div>
                  <div
                    class="collapsible-content"
                    :ref="(el) => registerCollapseContent(`system-${index}`, el)"
                  >
                    <div class="content-inner">
                      {{ msg.content }}
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </template>
        </Virtualizer>
        <slot name="after-messages" />
      </div>
      <div ref="bottomSpacerRef" class="messages-bottom-spacer" aria-hidden="true"></div>
    </div>
    <!-- 左侧用户输入快捷跳转导航：每个真实用户输入一根横线，hover 波浪 + 预览，点击跳转 -->
    <nav
      v-if="!renderPending && quickNavItems.length > 0 && quickNavMode !== 'hidden'"
      class="chat-quick-nav"
      :class="{ 'chat-quick-nav--center': quickNavMode === 'center' }"
      :style="quickNavNavStyle"
      :aria-label="$t('chat.quickNavAria')"
      @mousemove="onQuickNavMouseMove"
      @mouseleave="onQuickNavMouseLeave"
    >
      <div
        v-for="(item, i) in quickNavItems"
        :key="item.msgIndex"
        class="qn-line"
        :class="{ 'is-hot': quickNavActiveIndex === i, 'is-current': quickNavCurrentIndex === i }"
        :style="{ width: quickNavLineWidth(i) + 'px' }"
        :ref="(el) => registerQuickNavLine(i, el)"
        @click="onQuickNavLineClick(item)"
      ></div>
    </nav>
    <div
      v-show="!renderPending"
      class="quick-nav-preview"
      :class="{ 'is-visible': quickNavActiveIndex >= 0 }"
      :style="quickNavPreviewStyle"
    >
      <div class="quick-nav-preview-user">{{ quickNavPreviewUser }}</div>
      <div class="quick-nav-preview-ai">
        <MarkdownRenderer
          :key="quickNavOrigin"
          :file-origin="quickNavOrigin"
          :content="quickNavPreviewAi"
          :is-streaming="false"
        />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import UiFileName from '@/components/ui/UiFileName.vue';
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue';
import { Virtualizer } from 'virtua/vue';
import { decideConversationScroll, conversationFollowTarget, conversationRelockTop, RELOCK_ANIMATION_MS } from '@/composables/conversationScrollFollow';
import { useBlockExpansionAnchor } from '@/composables/useBlockExpansionAnchor';
import { useChatImages } from '@/composables/useChatImages';
import { useVirtualListLayoutCommit } from '@/composables/useVirtualListLayoutCommit';
import { disposeThinkingScrollFollow } from '@/composables/useScrollControl';
import ToolAction from '@/components/chat/actions/ToolAction.vue';
import StackedBlocks from './StackedBlocks.vue';
import MinimalBlocks from './MinimalBlocks.vue';
import MarkdownRenderer from './MarkdownRenderer.vue';
import MessageActions from './MessageActions.vue';
import MessageActionButton from './MessageActionButton.vue';
import { ICONS } from '@/utils/icons';
import { conversationFontFamily, conversationFontSize } from '@/utils/conversationFontSize';
import { mergeAssistantDisplayRuns } from './assistantDisplayRuns';
import { collectConversationCitations, type CitationAnnotation } from './citationChips';
import EditSummaryCard from './EditSummaryCard.vue';
import CompressionSummary from './CompressionSummary.vue';
import {
  isCompressionMessage,
  withCompressionRows,
  type CompressionPreview,
  type CompressionReader,
  type chatArchiveRows
} from './compressionDisplay';
import { usePersonalizationStore } from '@/stores/personalization';
import { useUiStore } from '@/stores/ui';
import FileChips from '@/components/chat/FileChips.vue';
import { getMessageVisibility, messageStartsWork } from '@/utils/messageVisibility';
import { withWorkspaceScope } from '@/app/methods/workspaceRequestScope';
import { t, currentLocale } from '@/locales';

const props = defineProps<{
  chatMode?: boolean;
  imageScope?: string;
  editingMessageId?: string;
  compressionPreview?: CompressionPreview | null;
  compressionArchives?: ReturnType<typeof chatArchiveRows>;
  messages: Array<any>;
  iconStyle: (key: string, size?: string) => Record<string, string>;
  expandedBlocks: Set<string>;
  collapsingBlocks?: Set<string>;
  streamingMessage: boolean;
  toggleBlock: (blockId: string) => void;
  handleThinkingScroll: (blockId: string, event: Event) => void;
  renderMarkdown: (content: string, isStreaming: boolean) => string;
  getToolIcon: (tool: any) => string;
  getToolStatusText: (tool: any) => string;
  getToolAnimationClass: (tool: any) => string | Record<string, unknown>;
  getToolDescription: (tool: any) => string;
  formatSearchTopic: (filters: Record<string, any>) => string;
  formatSearchTime: (filters: Record<string, any>) => string;
  formatSearchDomains: (filters: Record<string, any>) => string;
  historyLoading?: boolean;
}>();
const emit = defineEmits<{
  (
    event: 'stick-state-change',
    payload: {
      isAtBottom: boolean;
      isNearBottom: boolean;
      escapedFromLock: boolean;
      followState: 'locked' | 'escaped';
    }
  ): void;
  (event: 'user-scroll-intent', payload: { ts: number; delta: number; top: number }): void;
}>();

const personalization = usePersonalizationStore();
const tappedChatMessageId = ref('');
const renderPending = computed(() => !!props.historyLoading);

// 行内引用：对话级来源收集（扫描所有消息的工具结果 result.citations）。
// 工具完成先于模型输出 marker，chip 在输出瞬间即可解析渲染，不等任务完成。
const collectedCitations = computed<CitationAnnotation[]>(() =>
  collectConversationCitations(props.messages || [])
);
/** 该消息可用的引用来源：权威（metadata.citations，后端裁决富化）优先，否则用收集表 */
function citationsForMessage(msg: any): CitationAnnotation[] | undefined {
  if (Array.isArray(msg?.displaySourceMessages)) {
    const citations = new Map<string, CitationAnnotation>();
    msg.displaySourceMessages.forEach((source: any) => {
      (citationsForMessage(source) || []).forEach((citation) => {
        citations.set(`${citation.type}:${citation.id}`, citation);
      });
    });
    return [...citations.values()];
  }
  const meta = msg?.metadata?.citations;
  if (Array.isArray(meta)) return meta;
  return collectedCitations.value.length ? collectedCitations.value : undefined;
}
/** metadata.citations 到达即为权威裁决（含空数组=全部无效），触发无效 chip 移除与富化 */
function citationsFinalForMessage(msg: any): boolean {
  if (Array.isArray(msg?.displaySourceMessages)) {
    return msg.displaySourceMessages.every(citationsFinalForMessage);
  }
  return Array.isArray(msg?.metadata?.citations);
}
const blockDisplayMode = computed(() => {
  return personalization.experiments.blockDisplayMode || 'stacked';
});
const compactMessageDisplay = computed(() => {
  return (
    personalization.form.compact_message_display ||
    personalization.experiments.compactMessageDisplay ||
    'hide_all'
  );
});
const stackedBlocksEnabled = computed(() => {
  // 堆叠模式和极简模式都使用堆叠布局
  return blockDisplayMode.value === 'stacked' || blockDisplayMode.value === 'minimal';
});
const aiAssistantName = computed(() => {
  if (!personalization.form.use_custom_names) {
    return 'Astrion';
  }
  return personalization.form.self_identify || 'Astrion';
});
const userName = computed(() => {
  void currentLocale.value;
  if (!personalization.form.use_custom_names) {
    return t('chat.userDefaultName');
  }
  return personalization.form.user_name || t('chat.userDefaultName');
});

// 用户输入气泡折叠相关状态与逻辑
interface UserBubbleFoldState {
  needsFold: boolean;
  expanded: boolean;
  foldHeight: number;
  fullHeight: number;
}

const USER_BUBBLE_FOLD_LINES = 10;
const userBubbleRefs = new Map<string, HTMLElement>();
const userBubbleFoldStates = ref<Record<string, UserBubbleFoldState>>({});
const copiedBubbleKeys = ref<Set<string>>(new Set());
// tokens/s 行的复制状态（与用户气泡分开，避免 key 空间互相影响）
const copiedTokenSpeedKeys = ref<Set<string>>(new Set());
const userBubbleTransitionSuppressed = ref(false);
let userBubbleResizeObserver: ResizeObserver | null = null;
let copiedBubbleTimeouts = new Map<string, number>();
let copiedTokenSpeedTimeouts = new Map<string, number>();
let userBubbleTransitionSeq = 0;
const userBubbleMountFrames = new Map<HTMLElement, number>();

const getUserBubbleKey = (msg: any, index: number) => msg?.id || `user-bubble-${index}`;

const getUserBubbleStyle = (msg: any, index: number): Record<string, string> => {
  const state = userBubbleFoldStates.value[getUserBubbleKey(msg, index)];
  return {
    // Restore cached dimensions during render, before virtua observes a new DOM node.
    // An unmeasured expanded bubble must never fall back to the 9999px cap.
    '--bubble-full-height': state?.fullHeight ? `${state.fullHeight}px` : 'none',
    '--bubble-fold-height': state?.foldHeight
      ? `${state.foldHeight}px`
      : `${USER_BUBBLE_FOLD_LINES}lh`
  };
};

const releaseUserBubbleMount = (key: string, el: HTMLElement) => {
  const release = () => {
    userBubbleMountFrames.delete(el);
    if (userBubbleRefs.get(key) === el && el.isConnected) {
      el.style.removeProperty('transition');
    }
  };
  // Keep initialization static through Vue's class/style update and virtua's first RO.
  userBubbleMountFrames.set(
    el,
    requestAnimationFrame(() => {
      userBubbleMountFrames.set(el, requestAnimationFrame(release));
    })
  );
};

const registerUserBubbleRef = (msg: any, index: number, el: Element | null) => {
  const key = getUserBubbleKey(msg, index);
  const previous = userBubbleRefs.get(key);
  if (el === previous) return;
  if (previous) {
    userBubbleResizeObserver?.unobserve(previous);
    const frame = userBubbleMountFrames.get(previous);
    if (frame !== undefined) cancelAnimationFrame(frame);
    userBubbleMountFrames.delete(previous);
  }
  if (el instanceof HTMLElement) {
    userBubbleRefs.set(key, el);
    // A remount is not a user expansion. Measure synchronously, without replaying
    // max-height animation or letting virtua cache an intermediate item height.
    el.style.transition = 'none';
    measureUserBubble(el, key);
    userBubbleResizeObserver?.observe(el);
    releaseUserBubbleMount(key, el);
  } else {
    userBubbleRefs.delete(key);
  }
};

const estimateUserBubbleNeedsFold = (msg: any): boolean => {
  const content = userBubbleContent(msg);
  if (!content) return false;
  // 按常见桌面端气泡宽度和字号估算：每行约 48 个字符。
  // 预留余量，避免短气泡被误判为需要折叠而出现“先折叠后展开”的跳变。
  const APPROX_CHARS_PER_LINE = 48;
  const foldChars = APPROX_CHARS_PER_LINE * (USER_BUBBLE_FOLD_LINES + 2);
  const newlineCount = (content.match(/\n/g) || []).length;
  return content.length > foldChars || newlineCount >= USER_BUBBLE_FOLD_LINES + 2;
};

const preMeasureUserBubbles = () => {
  // 在 DOM 测量前，先根据文本内容同步估算是否需要折叠，
  // 避免长气泡先完整渲染再被收起。
  // 只给尚未有状态记录的气泡做首次估算，避免切换对话时旧消息反复重算导致动画。
  (Array.isArray(filteredMessages.value) ? filteredMessages.value : []).forEach((msg, index) => {
    if (!msg || msg.role !== 'user') return;
    const key = getUserBubbleKey(msg, index);
    if (userBubbleFoldStates.value[key]) return;
    const needsFold = estimateUserBubbleNeedsFold(msg);
    userBubbleFoldStates.value[key] = {
      needsFold,
      expanded: false,
      foldHeight: 0,
      fullHeight: 0
    };
  });
};

const isSingleLineMarkdownBubble = (el: HTMLElement): boolean => {
  const block = el.querySelector<HTMLElement>(
    ':scope > .markdown-renderer > .markdown-text-segment:only-child > .md-html-chunk:only-child > :only-child'
  );
  if (!block) return false;

  const textBlock = block.matches('p, h1, h2, h3, h4, h5, h6')
    ? block
    : block.querySelector<HTMLElement>(
        ':scope:is(blockquote) > p:only-child, :scope:is(ul, ol) > li:only-child'
      );
  if (!textBlock || textBlock.querySelector('img, video, audio, show-file, .show-file-card-root')) {
    return false;
  }

  // Measure the text itself so a heading's line height or a quote's padding does not skew the result.
  const height = textBlock.scrollHeight;
  const lineHeight = parseFloat(window.getComputedStyle(textBlock).lineHeight);
  return height > 0 && height <= Math.ceil(lineHeight);
};

const measureUserBubble = (el: HTMLElement, key: string) => {
  if (!el.isConnected) return;
  const computed = window.getComputedStyle(el);
  const rawLineHeight = parseFloat(computed.lineHeight);
  const lineHeight = Number.isFinite(rawLineHeight) ? rawLineHeight : 24;
  const foldHeight = Math.round(lineHeight * USER_BUBBLE_FOLD_LINES);
  const fullHeight = Math.ceil(el.scrollHeight);
  const needsFold = fullHeight > foldHeight + 1;
  const isSingleLine = el.classList.contains('bubble-text--markdown')
    ? isSingleLineMarkdownBubble(el)
    : fullHeight > 0 && fullHeight <= Math.ceil(lineHeight);
  el.toggleAttribute('data-single-line', isSingleLine);
  const existing = userBubbleFoldStates.value[key];
  if (
    existing?.needsFold !== needsFold ||
    existing?.foldHeight !== foldHeight ||
    existing?.fullHeight !== fullHeight
  ) {
    userBubbleFoldStates.value[key] = {
      needsFold,
      expanded: existing?.expanded ?? false,
      foldHeight,
      fullHeight
    };
  }
  el.style.setProperty('--bubble-fold-height', `${foldHeight}px`);
  el.style.setProperty('--bubble-full-height', `${fullHeight}px`);
};

const measureUserBubbles = () => {
  userBubbleRefs.forEach((el, key) => {
    if (!el.isConnected) {
      userBubbleRefs.delete(key);
      return;
    }
    measureUserBubble(el, key);
  });
};

watch([conversationFontSize, conversationFontFamily], measureUserBubbles, { flush: 'post' });

const isUserBubbleExpandable = (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  return !!userBubbleFoldStates.value[key]?.needsFold;
};

const isUserBubbleExpanded = (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  return !!userBubbleFoldStates.value[key]?.expanded;
};

const isUserBubbleCollapsed = (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  const state = userBubbleFoldStates.value[key];
  return !!state?.needsFold && !state?.expanded;
};

const toggleUserBubble = (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  const state = userBubbleFoldStates.value[key];
  if (!state || !state.needsFold) return;
  userBubbleFoldStates.value[key] = { ...state, expanded: !state.expanded };
};

const formatUserMessageTime = (msg: any): string => {
  void currentLocale.value;
  const createdAt = msg?.created_at;
  if (!createdAt) return '';
  const date = new Date(createdAt);
  const now = new Date();
  const diffMs = Math.max(0, now.getTime() - date.getTime());
  const diffSec = Math.floor(diffMs / 1000);
  const diffMin = Math.floor(diffSec / 60);
  const diffHour = Math.floor(diffMin / 60);
  const diffDay = Math.floor(diffHour / 24);

  if (diffDay >= 1) {
    const month = date.getMonth() + 1;
    const day = date.getDate();
    const hour = String(date.getHours()).padStart(2, '0');
    const minute = String(date.getMinutes()).padStart(2, '0');
    return t('common.timeDate', { month, day, hour, minute });
  }
  if (diffHour > 0) return t('common.hoursAgo', { n: diffHour });
  if (diffMin > 0) return t('common.minutesAgo', { n: diffMin });
  if (diffSec > 0) return t('common.secondsAgo', { n: diffSec });
  return t('common.justNow');
};

const isUserBubbleCopied = (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  return copiedBubbleKeys.value.has(key);
};

const copyUserMessage = async (msg: any, index: number) => {
  const key = getUserBubbleKey(msg, index);
  const text = typeof msg?.content === 'string' ? msg.content : '';
  if (!text || copiedBubbleKeys.value.has(key)) return;
  try {
    await navigator.clipboard.writeText(text);
    copiedBubbleKeys.value.add(key);
    const existing = copiedBubbleTimeouts.get(key);
    if (existing) window.clearTimeout(existing);
    const timeout = window.setTimeout(() => {
      copiedBubbleKeys.value.delete(key);
      copiedBubbleTimeouts.delete(key);
    }, 5000);
    copiedBubbleTimeouts.set(key, timeout);
  } catch (err) {
    console.warn('复制用户消息失败:', err);
  }
};

const getTokenSpeedKey = (msg: any, index: number) => msg?.id || `assistant-speed-${index}`;

const isTokenSpeedCopied = (msg: any, index: number) =>
  copiedTokenSpeedKeys.value.has(getTokenSpeedKey(msg, index));

/** 复制该条回答的模型文字输出：拼接全部 text action，不含思考与工具块。 */
const copyAssistantPlainText = async (msg: any, index: number) => {
  const key = getTokenSpeedKey(msg, index);
  const text = extractAssistantPlainText(msg);
  if (!text || copiedTokenSpeedKeys.value.has(key)) return;
  try {
    await navigator.clipboard.writeText(text);
    copiedTokenSpeedKeys.value.add(key);
    const existing = copiedTokenSpeedTimeouts.get(key);
    if (existing) window.clearTimeout(existing);
    const timeout = window.setTimeout(() => {
      copiedTokenSpeedKeys.value.delete(key);
      copiedTokenSpeedTimeouts.delete(key);
    }, 5000);
    copiedTokenSpeedTimeouts.set(key, timeout);
  } catch (err) {
    console.warn('复制模型输出失败:', err);
  }
};

const branchUserMessage = (_msg: any) => {
  // TODO: 分支功能占位
  void _msg;
};

const observeUserBubbles = () => {
  if (!userBubbleResizeObserver) return;
  userBubbleResizeObserver.disconnect();
  userBubbleRefs.forEach((el) => {
    if (el.isConnected) userBubbleResizeObserver!.observe(el);
  });
};

const releaseUserBubbleTransitionAfterLayout = () => {
  const seq = ++userBubbleTransitionSeq;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      if (seq === userBubbleTransitionSeq) {
        userBubbleTransitionSuppressed.value = false;
      }
    });
  });
};

// ---------- 多智能体消息渲染 ----------

interface MultiAgentMessageInfo {
  displayName: string;
  subtype: string;
  content: string;
}

// 后端多智能体消息格式匹配（须与后端 modules/i18n.py 的 zh/en 两种产出一致；\u 转义仅为通过 i18n 审计）
const MULTI_AGENT_MESSAGE_ZH_RE =
  /^\u6765\u81ea\s+(.+?)\s+\u7684(.+?)\nid:\s*(\S+)\n\n<(.+?)>\n<(\w+)([^>]*)>\n([\s\S]*?)\n<\/\5>\n<\/\4>$/;
// en: From {name}[ to {target}]: {label}（与 zh 组索引平行，解析逻辑共用）
const MULTI_AGENT_MESSAGE_EN_RE =
  /^From\s+(.+?)(?:\s+to\s+.+?)?\s*:\s*(.+?)\nid:\s*(\S+)\n\n<(.+?)>\n<(\w+)([^>]*)>\n([\s\S]*?)\n<\/\5>\n<\/\4>$/;

function parseMultiAgentMessage(content: string): MultiAgentMessageInfo | null {
  const text = String(content || '');
  const m = text.match(MULTI_AGENT_MESSAGE_ZH_RE) || text.match(MULTI_AGENT_MESSAGE_EN_RE);
  if (!m) {
    return null;
  }
  const attrs = m[6] || '';
  const subtypeMatch = attrs.match(/subtype="([^"]+)"/);
  return {
    displayName: m[1].trim(),
    subtype: subtypeMatch ? subtypeMatch[1] : '',
    content: m[7]
  };
}

function isMultiAgentMessage(message: any): boolean {
  if (!message || message.role !== 'user') {
    return false;
  }
  const meta = message.metadata || {};
  const autoType = String(meta.auto_message_type || message.auto_message_type || '');
  return autoType.startsWith('multi_agent_');
}

function multiAgentHeaderLabel(message: any): string {
  void currentLocale.value;
  const displayName =
    message?.metadata?.multi_agent_display_name || message?.multi_agent_display_name;
  if (displayName) {
    return displayName;
  }
  const parsed = parseMultiAgentMessage(message?.content || '');
  return parsed?.displayName || t('chat.subAgentName');
}

function isContinuousMultiAgentMessage(message: any, index: number): boolean {
  if (!isMultiAgentMessage(message)) {
    return false;
  }
  const messages = getFilteredMessagesSafe();
  const prev = messages[index - 1];
  if (!prev || !isMultiAgentMessage(prev)) {
    return false;
  }
  return multiAgentHeaderLabel(message) === multiAgentHeaderLabel(prev);
}

function isSubAgentReply(message: any, source: string): boolean {
  return source === 'sub_agent' || source === 'multi_agent_notice' || isMultiAgentMessage(message);
}

function userBubbleUsesMarkdown(message: any): boolean {
  const source = userHeaderSource(message);
  return source === 'compression' || source === 'compression_handoff' || isSubAgentReply(message, source);
}

function userBubbleContent(message: any): string {
  const content = typeof message?.content === 'string' ? message.content : '';
  const source = userHeaderSource(message);
  if (source === 'guidance' && typeof message?.metadata?.runtime_guidance_original === 'string') {
    return message.metadata.runtime_guidance_original;
  }
  const body = ['user', 'presend', 'schedule'].includes(source)
    ? content
    : content.replace(/^\[\u7cfb\u7edf\u901a\u77e5\|[a-z_]+\](?:\r?\n|$)/, '');
  if (isSubAgentReply(message, source)) {
    const parsed = parseMultiAgentMessage(body);
    if (parsed) return parsed.content;
  }
  return body;
}

const escapeUserHtml = (value: string): string =>
  String(value || '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

// 兼容 Windows 反斜杠路径：skills 目录与 SKILL.md 前的分隔符同时接受 / 和 \
// 路径前缀可选：后端自 cedef87d 起返回相对工作区路径（.astrion/skills/...），历史消息仍可能是绝对路径
const USER_SKILL_LINK_RE =
  /\[\$([^\]\n]+)\]\(((?:[^)\n]*[\\/])?\.astrion[\\/]skills[\\/][^)\n]+[\\/]SKILL\.md)\)/g;
const USER_FILE_LINK_RE = /\[([^\]\n]+)\]\(file:\/\/([^)\n]+)\)/g;
// 前端自身生成的完成标签识别（chat.subAgentDoneLabel / appUi.backgroundRunCommandDone 的 zh/en 两种产出）
const SUB_AGENT_DONE_LABEL_RE =
  /^(?:\u5b50\u667a\u80fd\u4f53\d+\s*\u4efb\u52a1\u5b8c\u6210|Sub-agent\s*\d+\s*complete)$/;
// 后端子智能体摘要前缀（modules/i18n.py sub_agent.summary_*，双语）
const SUB_AGENT_DONE_PREFIX_RE =
  /^(?:✅\s*)?(?:\u5b50\u667a\u80fd\u4f53|Sub-agent)\s*#?\s*(\d+)\s*(?:\u4efb\u52a1\u6458\u8981|task summary)[:：]/;
const BG_RUN_COMMAND_DONE_LABEL_RE =
  /^(?:\[)?(?:\u540e\u53f0\s*run_command\s*\u5b8c\u6210|Background\s*run_command\s*finished)(?:\])?$/;
const RENDERABLE_ACTION_TYPES = new Set([
  'thinking',
  'text',
  'tool',
  'append',
  'append_payload',
  'system'
]);

function renderUserMessageContent(content: string): string {
  const source = String(content || '');
  const combinedRe = new RegExp(
    `(?:${USER_SKILL_LINK_RE.source})|(?:${USER_FILE_LINK_RE.source})`,
    'g'
  );
  let html = '';
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = combinedRe.exec(source))) {
    html += escapeUserHtml(source.slice(cursor, match.index));
    if (match[1] !== undefined) {
      html += ` <span class="user-skill-link">${escapeUserHtml(match[1] || '')}</span> `;
    } else if (match[3] !== undefined) {
      html += ` <span class="user-file-link">${escapeUserHtml(match[3] || '')}</span> `;
    }
    cursor = match.index + match[0].length;
  }
  html += escapeUserHtml(source.slice(cursor));
  return html;
}
const isHiddenUserMessage = (message: any) => {
  if (!message || message.role !== 'user') {
    return false;
  }
  if (getMessageVisibility(message) === 'hidden') {
    return true;
  }
  const source = userHeaderSource(message);
  if (source === 'compression' || source === 'compression_handoff') return false;
  if (compactMessageDisplay.value === 'hide_all') {
    return isMultiAgentMessage(message) || !['user', 'presend', 'guidance'].includes(source);
  }
  if (compactMessageDisplay.value !== 'hidden' || isMultiAgentMessage(message)) {
    return false;
  }
  // 引导消息等同用户消息：即使选了「不显示」系统消息也保留。
  return (
    getMessageVisibility(message) === 'compact' || !['user', 'presend', 'guidance'].includes(source)
  );
};
const isEmptyAssistantMessage = (message: any) => {
  if (!message || message.role !== 'assistant') {
    return false;
  }
  const actions = Array.isArray(message.actions) ? message.actions : [];
  const hasRenderable = actions.some((action) => isActionVisible(action));
  if (hasRenderable) {
    return false;
  }
  if (message.awaitingFirstContent) {
    return false;
  }
  // 无可渲染 action 且不在等待首包、也不在流式中的 assistant 视为“空壳”并过滤。
  const streaming = !!(
    message.streaming ||
    message.currentStreamingType ||
    message.streamingText ||
    message.streamingThinking
  );
  return !streaming;
};

const compressionReaders = new Map<string, CompressionReader>();
function anchorCompression(element: HTMLElement, id: string, open: boolean) {
  if (decideExpansionScroll() === 'anchor') {
    anchorBlockElement(element, `compression-${id}`, {
      direction: 'down',
      duration: 220,
      phase: open ? 'expand' : 'collapse'
    });
  }
}
const filteredMessages = computed(() => {
  const messages = props.messages || [];
  const source =
    compactMessageDisplay.value !== 'full' &&
    (props.compressionPreview || props.compressionArchives?.size)
      ? withCompressionRows(messages, props.compressionPreview, props.compressionArchives)
      : messages;
  const result = source.filter((m) => {
    if (m && m.metadata && m.metadata.system_injected_image) {
      return false;
    }
    if (m?.role === 'system') {
      return false;
    }
    if (isHiddenUserMessage(m)) {
      // 全部隐藏时，隐藏的工作锚点也不能切断连续摘要；旧选项保留原有分段。
      return compactMessageDisplay.value !== 'hide_all' && messageStartsWork(m);
    }
    if (isEmptyAssistantMessage(m)) {
      userMDebug('ChatArea.filteredMessages:drop-empty-assistant', {
        actions: Array.isArray(m?.actions) ? m.actions.map((a: any) => a?.type) : [],
        awaitingFirstContent: !!m?.awaitingFirstContent
      });
      return false;
    }
    return true;
  });
  if (source.length !== result.length) {
    userMDebug('ChatArea.filteredMessages:dropped', {
      sourceLength: source.length,
      resultLength: result.length,
      dropped: source.length - result.length
    });
  }
  const grouped =
    props.chatMode || ['hidden', 'hide_all'].includes(compactMessageDisplay.value)
      ? mergeAssistantDisplayRuns(result)
      : result;
  return grouped.filter((message) => !isHiddenUserMessage(message));
});
const getFilteredMessagesSafe = () =>
  Array.isArray(filteredMessages.value) ? filteredMessages.value : [];
// 编辑摘要卡片挂载点映射：工作段最后一条 assistant 的下标 → 该段编辑摘要。
// 数据存于发起工作的 user 消息 metadata.edit_summary（后端实时写入并广播），
// 老对话无此 metadata 自然不渲染；工作进行中随消息推进实时挂在段尾。
const editSummarySegmentEnds = computed<Map<number, any>>(() => {
  const map = new Map<number, any>();
  const messages = getFilteredMessagesSafe();
  // 显示时机（个人空间「编辑摘要实时显示」，默认关闭）：
  // 关闭时仅在锚 user 消息的工作计时完成后显示卡片；开启后运行期间实时显示。
  const liveDisplay = !!personalization.form.edit_summary_live_display;
  let currentWork = -1;
  if (!liveDisplay && props.streamingMessage) {
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      if (messages[i]?.role === 'user' && messageStartsWork(messages[i])) {
        currentWork = i;
        break;
      }
    }
  }
  for (let i = 0; i < messages.length; i += 1) {
    const msg = messages[i];
    if (!msg || msg.role !== 'user' || !messageStartsWork(msg)) continue;
    const summary = msg.metadata?.edit_summary;
    if (!summary || !Array.isArray(summary.files) || summary.files.length === 0) continue;
    if (!liveDisplay) {
      // Rust writes the summary before the turn finishes. Honor the display switch
      // without relying on a timer; after a crash the last saved summary is still readable.
      if (summary.in_progress === true && i === currentWork) continue;
      const timerStatus = msg.metadata?.work_timer?.status;
      // 工作进行中（working）不显示；无 timer 视为已完成（防御）
      if (timerStatus && timerStatus !== 'completed') continue;
    }
    let lastAssistant = -1;
    for (let j = i + 1; j < messages.length; j += 1) {
      const next = messages[j];
      if (next?.role === 'user' && messageStartsWork(next)) break;
      if (next?.role === 'assistant') lastAssistant = j;
    }
    if (lastAssistant >= 0) {
      map.set(lastAssistant, summary);
    }
  }
  return map;
});
// 工作段边界来自原始消息，目标审核消息隐藏时也能找到各段最后一条可见回复。
const assistantTokenSpeedEnds = computed<Map<number, any>>(() => {
  const map = new Map<number, any>();
  const assistantIndexes = new Map<any, number>();
  getFilteredMessagesSafe().forEach((message, index) => {
    if (message?.role !== 'assistant') return;
    for (const source of message.displaySourceMessages || [message]) {
      assistantIndexes.set(source, index);
    }
  });
  let speed: any;
  let lastTextAssistant: number | undefined;
  for (const message of props.messages || []) {
    if (message?.role === 'user' && messageStartsWork(message)) {
      if (lastTextAssistant !== undefined) map.set(lastTextAssistant, speed);
      speed = message.metadata?.token_speed;
      lastTextAssistant = undefined;
    } else if (
      Number(speed?.avg_tps) > 0 &&
      assistantIndexes.has(message) &&
      extractAssistantPlainText(message)
    ) {
      lastTextAssistant = assistantIndexes.get(message);
    }
  }
  if (lastTextAssistant !== undefined) map.set(lastTextAssistant, speed);
  return map;
});
const latestMessageIndex = computed(() => getFilteredMessagesSafe().length - 1);
const nowMs = ref(Date.now());
let timerHandle: number | null = null;
const debugLoggedSystemActionKeys = new Set<string>();
const debugLoggedUnknownActionKeys = new Set<string>();
const CHAT_DEBUG_LOGS = false;
const userMDebug = (...args: any[]) => {
  if (!CHAT_DEBUG_LOGS) {
    return;
  }
  console.log('[USERMDEBUG]', ...args);
};
// —— 手写滚动跟随引擎（2026-09-28 替代 vue-stick-to-bottom）——
// 旧架构的病根是「双状态对账」：库的 escapedFromLock/isAtBottom 与我们的 followState
// 互相猜测，配平代码（噪声 escape 复核 / rearm 包装）本身成为 bug 源——库一旦噪声
// escape 且 watch 边沿错过，追底能力永久停摆（插入消息/展开块全部锁不住）。
// 新架构：followState 是唯一状态权威；跟随引擎是唯一追底写入者，事件驱动
// （内容/视口 ResizeObserver + 显式调用），单向写入——只在内容增长导致 remain>1
// 时向下写 scrollTop；shrink 帧交给浏览器 clamp（同向不打架，无抖动源）。
// 脱锁（escaped）期间引擎完全停写，「触底即可信」因此成立。
const scrollRef = ref<HTMLElement | null>(null);
const contentRef = ref<HTMLElement | null>(null);
const bottomSpacerRef = ref<HTMLElement | null>(null);

type FollowState = 'locked' | 'escaped';
const followState = ref<FollowState>('locked');
// 历史追底被脱锁打断后，即使再次回锁也不能恢复旧流程。
let scrollEscapeVersion = 0;
// 最近一次可信用户滚动输入时间（wheel / touch / scroll 推断），用于回锁判定
let lastUserScrollInputTs = 0;
// 用户输入驱动的滚动进入底部区域（距底 <= 该值）即允许回锁。
// 8px「精确触底」过严：触控板/滚轮很难停在个位数像素，表现为「要使劲滚一下
// 才能锁上」；100px 配合证据门控（只认用户输入驱动的下滚）不会误伤高位浏览——
// 在 2000px 外微滚向下，remain 仍远大于阈值，不会触发回锁。
// Thresholds and evidence gates are shared with Asta in conversationScrollFollow.
// 脱锁必须真正「离开底部」：内容 shrink 时浏览器 clamp 会把 scrollTop 向下收
// （delta<0 但 remain≈0），这不是用户上滚。


// —— 回锁补间（2026-09-29 新增）——
// 用户滚动进入底部阈值区触发回锁时，最多 100px 的剩余距离瞬跳有明显「吸底」感，
// 改为 200ms easeOutCubic 平滑到位。设计要点：
// - 每帧重算目标 maxTop：流式增长时目标自然延伸，不会定格在旧位置；
// - 补间期间压制跟随引擎（requestFollowWrite 判 relockAnimRaf），否则引擎瞬时写底
//   会顶掉动画——补间本身就是这 200ms 内的临时写入者；
// - 可被用户输入即时打断：escapeFollowLock 统一取消（wheel-up / 触摸下拉 / 证据推断
//   都走该入口），不与用户抢滚动。

let relockAnimRaf: number | null = null;

function cancelRelockAnimation() {
  if (relockAnimRaf !== null) {
    cancelAnimationFrame(relockAnimRaf);
    relockAnimRaf = null;
  }
}

// 几何派生态：仅用于对外展示（回底按钮显隐 / trace / getStickState 契约），
// 不参与锁定裁决
const isAtBottom = ref(true);
const isNearBottom = ref(true);
// 兼容旧契约：escapedFromLock 现在是 followState 的纯镜像，不再是第二套状态
const escapedFromLock = computed(() => followState.value === 'escaped');

function syncStickState() {
  const el = scrollRef.value;
  if (!el) return;
  const remain = el.scrollHeight - el.scrollTop - el.clientHeight;
  isAtBottom.value = remain <= 2;
  isNearBottom.value = remain <= 70;
}

// virtua 在 ResizeObserver 中测量条目，再由 Vue 更新占位并补偿 scrollTop。
// 同批观测中直接读取 scrollHeight 会读到「条目新高度 + 旧偏移/占位」的混合布局，
// 先追过头再 clamp 回来。合并请求，在 Vue 本批布局与补偿提交后、绘制前追底。
let followWriteQueued = false;
let followWriteSource = '';
const pendingMinimalCollapses = new Map<string, symbol>();

function tryRelockAfterMinimalCollapse() {
  if (followState.value !== 'escaped' || quickNavJumpActive || pendingMinimalCollapses.size === 0)
    return;
  const el = scrollRef.value;
  if (!el || !el.isConnected || renderPending.value) return;
  for (const id of pendingMinimalCollapses.keys()) {
    if (!el.querySelector(`[data-group-id="${escapeBlockSelector(id)}"]`)) {
      pendingMinimalCollapses.delete(id);
    }
  }
  // 收缩 clamp 真正触底时恢复锁定；不使用用户下滚的 100px 吸底阈值。
  const remain = el.scrollHeight - el.scrollTop - el.clientHeight;
  if (pendingMinimalCollapses.size > 0 && remain <= 2) {
    relockFollow('minimal-collapse-at-bottom');
  }
}

function requestFollowWrite(source: string) {
  if (quickNavJumpActive || relockAnimRaf !== null) return;
  if (followState.value !== 'locked' && pendingMinimalCollapses.size === 0) return;
  followWriteSource = source;
  if (followWriteQueued) return;
  followWriteQueued = true;
  // 先退出整批 RO 回调，再等待 Vue flush；即使我们的 RO 先于 virtua 触发，
  // nextTick 也能等到它随后排入的列表更新，而不是挂到一个已完成的 Promise。
  queueMicrotask(() => {
    void nextTick(() => {
      followWriteQueued = false;
      tryRelockAfterMinimalCollapse();
      if (followState.value !== 'locked' || quickNavJumpActive || relockAnimRaf !== null) return;
      const el = scrollRef.value;
      if (!el || !el.isConnected) return;
      const maxTop = conversationFollowTarget(el);
      // 收缩交给浏览器 clamp，不新增与它相反的逐帧写入者。
      if (maxTop !== null) {
        markProgrammaticHint(`ChatArea.follow:${followWriteSource}`);
        el.scrollTop = maxTop;
      }
      syncStickState();
    });
  });
}

function escapeFollowLock(reason: string) {
  scrollEscapeVersion += 1;
  // 用户在收起期间再次上滚/跳转，取消本次收起的触底回锁资格。
  pendingMinimalCollapses.clear();
  if (followState.value === 'escaped') return;
  followState.value = 'escaped';
  cancelRelockAnimation();
  bounceTraceLog('follow:escape', { reason }, 'follow:escape', 0);
}

function relockFollow(source: string) {
  if (followState.value === 'locked') return;
  pendingMinimalCollapses.clear();
  followState.value = 'locked';
  // 引擎接管滚动，进行中的锚定动画让位（锚定 tick 内也有同款自查兑底）
  stopBlockExpansionAnchors();
  const el = scrollRef.value;
  if (el) {
    const startTop = el.scrollTop;
    const distance = el.scrollHeight - el.clientHeight - startTop;
    if (distance > 2) {
      // 平滑回锁：200ms easeOutCubic。动画期间跟随引擎被压制（requestFollowWrite
      // 判 relockAnimRaf），由本补间独占写入；用户上滚经 escapeFollowLock 即时取消。
      cancelRelockAnimation();
      const startTs = performance.now();
      const tick = () => {
        relockAnimRaf = null;
        const cur = scrollRef.value;
        if (!cur) return;
        const liveTarget = cur.scrollHeight - cur.clientHeight;
        const t = Math.min(1, (performance.now() - startTs) / RELOCK_ANIMATION_MS);
        const next = conversationRelockTop(startTop, liveTarget, t);
        markProgrammaticHint('ChatArea.relock-anim');
        // 单调推进：用户同向下滚比补间快时不回拽（shrink 由浏览器 clamp 处理）
        if (next > cur.scrollTop) {
          cur.scrollTop = next;
        }
        if (t < 1) {
          relockAnimRaf = requestAnimationFrame(tick);
        }
      };
      relockAnimRaf = requestAnimationFrame(tick);
    } else {
      // 已在底部：瞬时写底即可。
      markProgrammaticHint(`ChatArea.relock:${source}`);
      el.scrollTop = el.scrollHeight - el.clientHeight;
    }
  }
  bounceTraceLog('follow:relock', { source }, 'follow:relock', 0);
}

// —— 虚拟列表支撑 ——
// 展开保持当前锁定意图；脱锁收起保持阅读锚点，仅真正触底时恢复锁定。
// 消息对象没有后端 id，这里按对象身份（WeakMap）分配稳定 key，
// 供 virtua 的逐项高度缓存与列表项复用，避免改动 store / 后端消息结构
const messageKeyCache = new WeakMap<object, string>();
let messageKeySeq = 0;
const getMessageKey = (msg: any, index: number): string => {
  // A merged display run keeps the first source's identity across stream updates.
  msg = msg?.displaySourceMessages?.[0] || msg;
  if (msg && typeof msg === 'object') {
    let key = messageKeyCache.get(msg as object);
    if (!key) {
      const rawId = (msg as any).id;
      key = rawId != null ? `msg-${String(rawId)}` : `mk-${++messageKeySeq}`;
      messageKeyCache.set(msg as object, key);
    }
    return key;
  }
  return `idx-${index}`;
};
// Virtualizer 需要显式拿到滚动容器（其直接父元素 .messages-flow 并非滚动容器），
// 等模板 ref 就绪后再挂载 Virtualizer，确保其内部滚动监听一次到位
const stickScrollElement = computed<HTMLElement | undefined>(() => scrollRef.value ?? undefined);
// 流式期间保持最后一条消息常驻，避免用户上翻时流式块反复卸载/重挂载
// 首条消息始终常驻：WebKit（桌面壳 WKWebView）下 virtua 的初始范围计算会
// 漏掉 index 0（尺寸缓存为 0、永不挂载→用户气泡消失），常驻后挂载即测量自愈。
const keepMountedIndexes = computed<number[]>(() => {
  const mounted: number[] = (filteredMessages.value || []).length > 0 ? [0] : [];
  if (!props.streamingMessage) return mounted;
  const last = latestMessageIndex.value;
  if (last > 0) mounted.push(last);
  return mounted;
});

// 公式渲染后的高度跳变走跟随引擎兜底（内容 RO 通常已覆盖，这里双保险）；
// 仅锁定态追底，浅脱锁浏览时不拽回底部
provide('mathRenderedCallback', () => {
  // 快捷导航补间进行中不追底，避免取消跳转动画
  if (quickNavJumpActive) return;
  if (followState.value === 'locked') {
    requestAnimationFrame(() => requestFollowWrite('katex'));
  }
});

const rootEl = scrollRef;
// 锚定只在脱锁态运行（锁定态跟随引擎是唯一写入者，见 decideExpansionScroll）；
// isFollowEngineActive 自查：锚定动画进行中若用户触底回锁，锚定立即让位给引擎，
// 避免两个写入者同帧打架。
const {
  anchorBlockElement,
  stopAll: stopBlockExpansionAnchors,
  isAnchoring
} = useBlockExpansionAnchor(scrollRef, {
  isFollowEngineActive: () => followState.value === 'locked',
  onBeforeScroll: () => markProgrammaticHint('ChatArea.expansion-anchor')
});

const imageBuffer = useChatImages(scrollRef, {
  scope: () => props.imageScope || '',
  canAnchor: () =>
    followState.value === 'escaped' &&
    !renderPending.value &&
    !quickNavJumpActive &&
    relockAnimRaf === null &&
    !isAnchoring(),
  markScroll: () => markProgrammaticHint('ChatArea.image-layout')
});

const thinkingRefs = new Map<string, HTMLElement | null>();
let scrollbarResizeObserver: ResizeObserver | null = null;
// 跟随引擎的内容尺寸观察：.messages-flow 高度变化（流式增长/插入消息/块过渡/
// virtua 占位回写/窗口挤压回流）都会触发，是跟随追底的主要驱动源
let contentResizeObserver: ResizeObserver | null = null;

function setupContentResizeObserver() {
  if (typeof ResizeObserver === 'undefined') return;
  if (contentResizeObserver) {
    contentResizeObserver.disconnect();
    contentResizeObserver = null;
  }
  const targets = [contentRef.value, bottomSpacerRef.value].filter(
    (element): element is HTMLElement => element !== null
  );
  if (targets.length) {
    contentResizeObserver = new ResizeObserver(() => {
      if (followState.value === 'locked') markProgrammaticHint('ChatArea.content-layout');
      requestFollowWrite('content-resize');
      syncStickState();
    });
    targets.forEach((element) => contentResizeObserver?.observe(element));
  }
}

// 视口尺寸变化（窗口拖拽/输入栏高度变化）：同样驱动跟随追底
function handleViewportResize() {
  if (followState.value === 'locked') markProgrammaticHint('ChatArea.viewport-layout');
  updateChatScrollbarWidth();
  requestFollowWrite('viewport-resize');
  syncStickState();
}

let bounceTraceCount = 0;
const BOUNCE_TRACE_MAX = 240;
const bounceTraceLastTsByKey = new Map<string, number>();
let lastObservedTop = 0;
let lastObservedHeight = 0;
let lastObservedClientHeight = 0;
let lastObservedSpacerHeight = 0;
let lastUserDownScrollTs = 0;
let lastProgrammaticHintTs = 0;
let lastProgrammaticHintSource = '';
let scrollListener: ((event: Event) => void) | null = null;
let wheelListener: ((event: WheelEvent) => void) | null = null;
let scrollbarPointerListener: ((event: PointerEvent) => void) | null = null;
let keyboardScrollListener: ((event: KeyboardEvent) => void) | null = null;
let touchStartListener: ((event: TouchEvent) => void) | null = null;
let touchMoveListener: ((event: TouchEvent) => void) | null = null;
let touchEndListener: ((event: TouchEvent) => void) | null = null;
let traceAttachLogged = false;

// —— 移动端触摸脱锁 ——
// stick 库的「用户上滚脱锁」只认 wheel 事件；移动端触摸滚动只能靠 scroll 事件推断，
// 但运行期间 resizeDifference 几乎恒非零，库内推断被跳过；同时运行期逐帧贴底锁
// 每帧都在打 programmatic 标记，scroll 意图识别也被压制。两者叠加导致移动端运行期
// 第一次上滑百分百脱不了锁、被拽回底部。这里直接监听触摸手势：手指下拉（查看更早
// 消息）超过阈值即视为脱锁意图，与桌面端 wheel-up 走同一条路径。
let touchScrollStartY = 0;
let touchEscapeFired = false;

function isNestedScrollableTarget(target: EventTarget | null): boolean {
  // 触摸发生在嵌套滚动容器（代码块/表格横向滚动壳等）内部时，不解除外层锁定
  const container = scrollRef.value;
  if (!container || !(target instanceof HTMLElement)) return false;
  let el: HTMLElement | null = target;
  while (el && el !== container) {
    if (el.scrollHeight > el.clientHeight + 2) {
      const overflowY = getComputedStyle(el).overflowY;
      if (overflowY === 'auto' || overflowY === 'scroll') {
        return true;
      }
    }
    el = el.parentElement;
  }
  return false;
}

function isScrollBounceTraceEnabled() {
  // 默认关闭滚动追踪日志（逐 scroll 事件的高频日志本身就是性能开销），
  // 排障时通过 window.__SCROLL_BOUNCE_TRACE__ = true 或 localStorage.scrollBounceTrace = '1' 显式打开
  if (typeof window === 'undefined') return false;
  try {
    const explicit = (window as any).__SCROLL_BOUNCE_TRACE__;
    if (explicit === false || explicit === '0') return false;
    if (explicit === true || explicit === '1') return true;
    const localFlag = window.localStorage?.getItem('scrollBounceTrace');
    if (localFlag === '0' || localFlag === 'false') return false;
    if (localFlag === '1' || localFlag === 'true') return true;
    return false;
  } catch {
    return false;
  }
}

function getScrollMetrics(el: HTMLElement) {
  const top = el.scrollTop;
  const height = el.scrollHeight;
  const client = el.clientHeight;
  return {
    top,
    height,
    client,
    remain: height - top - client,
    hasShowHtml: !!el.querySelector(
      'show_html, show-html, .chat-inline-html, .chat-inline-card--html'
    )
  };
}

function bounceTraceLog(
  event: string,
  payload: Record<string, any> = {},
  key = event,
  throttleMs = 120
) {
  if (!isScrollBounceTraceEnabled()) return;
  if (bounceTraceCount >= BOUNCE_TRACE_MAX) return;
  const now = Date.now();
  const last = bounceTraceLastTsByKey.get(key) || 0;
  if (throttleMs > 0 && now - last < throttleMs) return;
  bounceTraceLastTsByKey.set(key, now);
  bounceTraceCount += 1;
  if (bounceTraceCount === BOUNCE_TRACE_MAX) {
    console.warn('[SCROLL_BOUNCE_TRACE]', 'log-limit-reached', { max: BOUNCE_TRACE_MAX });
    return;
  }
  console.log('[SCROLL_BOUNCE_TRACE]', event, payload);
}

function markProgrammaticHint(source: string) {
  lastProgrammaticHintTs = Date.now();
  lastProgrammaticHintSource = source;
}

function detachBounceListener() {
  const el = scrollRef.value;
  if (el && scrollListener) {
    el.removeEventListener('scroll', scrollListener as EventListener);
  }
  if (el && wheelListener) {
    el.removeEventListener('wheel', wheelListener as EventListener, true);
  }
  if (el && scrollbarPointerListener) {
    el.removeEventListener('pointerdown', scrollbarPointerListener);
  }
  if (el && keyboardScrollListener) {
    el.ownerDocument.removeEventListener('keydown', keyboardScrollListener);
  }
  if (el && touchStartListener) {
    el.removeEventListener('touchstart', touchStartListener as EventListener, true);
  }
  if (el && touchMoveListener) {
    el.removeEventListener('touchmove', touchMoveListener as EventListener, true);
  }
  if (el && touchEndListener) {
    el.removeEventListener('touchend', touchEndListener as EventListener, true);
    el.removeEventListener('touchcancel', touchEndListener as EventListener, true);
  }
  scrollListener = null;
  wheelListener = null;
  scrollbarPointerListener = null;
  keyboardScrollListener = null;
  touchStartListener = null;
  touchMoveListener = null;
  touchEndListener = null;
}

function attachBounceListener() {
  const el = scrollRef.value;
  if (!el) return;
  if (scrollListener) {
    el.removeEventListener('scroll', scrollListener as EventListener);
  }
  if (wheelListener) {
    el.removeEventListener('wheel', wheelListener as EventListener, true);
  }
  if (scrollbarPointerListener) {
    el.removeEventListener('pointerdown', scrollbarPointerListener);
  }
  if (keyboardScrollListener) {
    el.ownerDocument.removeEventListener('keydown', keyboardScrollListener);
  }
  if (touchStartListener) {
    el.removeEventListener('touchstart', touchStartListener as EventListener, true);
  }
  if (touchMoveListener) {
    el.removeEventListener('touchmove', touchMoveListener as EventListener, true);
  }
  if (touchEndListener) {
    el.removeEventListener('touchend', touchEndListener as EventListener, true);
    el.removeEventListener('touchcancel', touchEndListener as EventListener, true);
  }
  lastObservedTop = el.scrollTop || 0;
  lastObservedHeight = el.scrollHeight || 0;
  lastObservedClientHeight = el.clientHeight;
  lastObservedSpacerHeight = bottomSpacerRef.value?.offsetHeight || 0;
  scrollbarPointerListener = (event: PointerEvent) => {
    if (!event.isTrusted || event.target !== el || event.button !== 0) return;
    const gutter = el.offsetWidth - el.clientWidth;
    if (gutter <= 0 || event.clientX < el.getBoundingClientRect().right - gutter) return;
    lastUserScrollInputTs = Date.now();
    lastProgrammaticHintTs = 0;
    lastProgrammaticHintSource = '';
    escapeFollowLock('scrollbar-pointer');
    stopBlockExpansionAnchors();
    cancelQuickNavJump();
  };
  el.addEventListener('pointerdown', scrollbarPointerListener);
  keyboardScrollListener = (event: KeyboardEvent) => {
    if (!event.isTrusted || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey)
      return;
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    if (target !== el.ownerDocument.body && !el.contains(target)) return;
    if (target.closest('input, textarea, button, [contenteditable="true"]') ||
      isNestedScrollableTarget(target)) return;
    const upward = ['ArrowUp', 'PageUp', 'Home'].includes(event.key) ||
      (event.key === ' ' && event.shiftKey);
    const downward = ['ArrowDown', 'PageDown', 'End'].includes(event.key) ||
      (event.key === ' ' && !event.shiftKey);
    if (!upward && !downward) return;
    lastUserScrollInputTs = Date.now();
    if (!upward) return;
    escapeFollowLock('keyboard-up');
    stopBlockExpansionAnchors();
    cancelQuickNavJump();
    emit('user-scroll-intent', { ts: lastUserScrollInputTs, delta: -1, top: el.scrollTop });
  };
  el.ownerDocument.addEventListener('keydown', keyboardScrollListener);
  touchScrollStartY = 0;
  touchEscapeFired = false;
  touchStartListener = (event: TouchEvent) => {
    if (event.touches.length !== 1) {
      touchScrollStartY = 0;
      touchEscapeFired = false;
      return;
    }
    touchScrollStartY = event.touches[0].clientY;
    touchEscapeFired = false;
  };
  touchMoveListener = (event: TouchEvent) => {
    if (isNestedScrollableTarget(event.target)) return;
    // 任意单指滑动都记为用户输入证据（回锁判定用）
    if (event.touches.length === 1) {
      lastUserScrollInputTs = Date.now();
    }
    if (touchEscapeFired || !touchScrollStartY || event.touches.length !== 1) return;
    const target = scrollRef.value;
    if (!target) return;
    // 手指下拉 = 内容跟随下移 = scrollTop 减小 = 查看更早消息 = 脱锁意图
    const deltaY = event.touches[0].clientY - touchScrollStartY;
    if (deltaY <= 8) return;
    const now = Date.now();
    touchEscapeFired = true;
    escapeFollowLock('touch-drag');
    stopBlockExpansionAnchors();
    cancelQuickNavJump();
    emit('user-scroll-intent', {
      ts: now,
      delta: -deltaY,
      top: target.scrollTop || 0
    });
    bounceTraceLog(
      'user-scroll-intent:touch-drag',
      { deltaY, top: target.scrollTop || 0, ...getScrollMetrics(target) },
      'user-scroll-intent:touch-drag',
      80
    );
  };
  touchEndListener = () => {
    touchScrollStartY = 0;
    touchEscapeFired = false;
  };
  el.addEventListener('touchstart', touchStartListener, { passive: true, capture: true });
  el.addEventListener('touchmove', touchMoveListener, { passive: true, capture: true });
  el.addEventListener('touchend', touchEndListener, { passive: true, capture: true });
  el.addEventListener('touchcancel', touchEndListener, { passive: true, capture: true });
  wheelListener = (event: WheelEvent) => {
    const target = scrollRef.value;
    if (!target) return;
    const trusted = (event as any).isTrusted === true;
    if (!trusted || isNestedScrollableTarget(event.target)) return;
    const deltaY = Number(event.deltaY || 0);
    const now = Date.now();
    // 任意方向的真实滚轮都记为用户输入证据（回锁判定用）
    lastUserScrollInputTs = now;
    if (!(deltaY < -1)) {
      return;
    }
    escapeFollowLock('wheel-up');
    stopBlockExpansionAnchors();
    cancelQuickNavJump();
    emit('user-scroll-intent', {
      ts: now,
      delta: deltaY,
      top: target.scrollTop || 0
    });
    bounceTraceLog(
      'user-scroll-intent:wheel-up',
      { deltaY, top: target.scrollTop || 0, ...getScrollMetrics(target) },
      'user-scroll-intent:wheel-up',
      80
    );
  };
  el.addEventListener('wheel', wheelListener, { passive: true, capture: true });
  scrollListener = (event: Event) => {
    const target = event.target as HTMLElement | null;
    if (!target) return;
    const trusted = (event as any).isTrusted === true;
    const top = target.scrollTop;
    const delta = top - lastObservedTop;
    const height = target.scrollHeight || 0;
    const heightDelta = height - lastObservedHeight;
    const clientHeightDelta = target.clientHeight - lastObservedClientHeight;
    const spacerHeight = bottomSpacerRef.value?.offsetHeight || 0;
    const spacerHeightDelta = spacerHeight - lastObservedSpacerHeight;
    lastObservedTop = top;
    lastObservedHeight = height;
    lastObservedClientHeight = target.clientHeight;
    lastObservedSpacerHeight = spacerHeight;

    // 左侧快捷导航：滚动位置同步（直接 DOM 监听，用户滚动与程序平滑滚动都会触发）
    updateQuickNavCurrent(top);

    if (heightDelta !== 0) {
      bounceTraceLog(
        'height-change',
        {
          heightDelta,
          scrollHeight: height,
          top,
          delta,
          escapedFromLock: escapedFromLock.value,
          isAtBottom: isAtBottom.value,
          isNearBottom: isNearBottom.value
        },
        'height-change',
        120
      );
    }

    // 几何派生态同步（回底按钮显隐 / trace）——高度变化与用户滚动都走这里
    syncStickState();

    const now = Date.now();
    const decision = decideConversationScroll({
      trusted, delta, heightDelta, clientHeightDelta, spacerHeightDelta,
      remain: height - top - target.clientHeight, now, lastProgrammaticHintTs, lastUserScrollInputTs
    });
    const closeToProgrammaticHint = decision.closeToProgrammaticHint;
    // 用户滚动证据：scroll 事件本身无法区分用户/程序触发（isTrusted 恒为 true），
    // 但「纯位置变化」型事件（同事件内 scrollHeight 未变、且近期无程序滚动标记）
    // 基本只能来自用户拖拽/惯性/键盘。布局驱动（高度变化伴随）与程序滚动都排除。
    const userScrollEvidence = decision.userScrollEvidence;
    if (userScrollEvidence) {
      lastUserScrollInputTs = now;
    }
    // 大幅位移也必须有用户证据；virtua 补偿、面板占位收缩和视口变化
    // 都可能产生向上的 scroll，不能绕过布局/程序写入检查。
    // 滚轮、触摸直接表达脱锁意图；滚动条拖动在 pointerdown 时停写。
    if (followState.value === 'locked' && decision.escape) {
      escapeFollowLock('scroll-up');
      stopBlockExpansionAnchors();
      cancelQuickNavJump();
      lastUserDownScrollTs = now;
      emit('user-scroll-intent', {
        ts: now,
        delta,
        top
      });
      bounceTraceLog(
        'user-scroll-intent',
        {
          delta,
          top,
          ts: now,
          closeToProgrammaticHint,
          userScrollEvidence,
          clientHeightDelta,
          spacerHeightDelta,
          ...getScrollMetrics(target)
        },
        'user-scroll-intent',
        120
      );
    }
    // 回锁：escaped 期间，用户输入驱动的滚动真正触底才恢复跟随。
    // 惯性滚动期间 scrollHeight 可能随流式增长而变化（证据法失效），故允许
    // 「近期有用户输入」作为兼容，但不能把随后发生的锚定补偿当作用户下滚。
    // 锚定写入已有程序标记；即使仍在最近一次 wheel 的 600ms 窗口内也不回锁。
    if (followState.value === 'escaped' && decision.relock) {
      relockFollow('scroll-to-bottom');
    }
    if (delta < -8) {
      const reboundWindow = now - lastUserDownScrollTs <= 1400;
      if (reboundWindow) {
        const byProgrammatic = now - lastProgrammaticHintTs <= 1200;
        bounceTraceLog(
          'rebound:detected',
          {
            delta,
            trusted,
            likelySource: byProgrammatic
              ? lastProgrammaticHintSource || 'programmatic-unknown'
              : 'unknown(internal-stick/browser-anchor)',
            msSinceUserDown: now - lastUserDownScrollTs,
            msSinceProgrammatic: now - lastProgrammaticHintTs,
            ...getScrollMetrics(target),
            stickState: {
              isAtBottom: !!isAtBottom.value,
              isNearBottom: !!isNearBottom.value,
              escapedFromLock: !!escapedFromLock.value
            }
          },
          'rebound:detected',
          0
        );
      }
    } else {
      bounceTraceLog(
        'scroll:event',
        {
          delta,
          trusted,
          ...getScrollMetrics(target),
          stickState: {
            isAtBottom: !!isAtBottom.value,
            isNearBottom: !!isNearBottom.value,
            escapedFromLock: !!escapedFromLock.value
          }
        },
        'scroll:event',
        180
      );
    }
    // virtua 的尺寸补偿也会写 scrollTop；锁定时在本批更新结束后收敛到真实底部。
    requestFollowWrite('scroll-settle');
  };
  el.addEventListener('scroll', scrollListener, { passive: true });
  if (!traceAttachLogged && isScrollBounceTraceEnabled()) {
    traceAttachLogged = true;
    console.warn('[SCROLL_BOUNCE_TRACE]', 'listener-attached', {
      hasElement: !!el,
      className: el.className || ''
    });
  }
}

function updateChatScrollbarWidth() {
  const el = scrollRef.value;
  if (!el) return;
  const scrollbarWidth = Math.max(0, el.offsetWidth - el.clientWidth);
  el.style.setProperty('--chat-scrollbar-width', `${scrollbarWidth}px`);
}

watch(
  [isAtBottom, isNearBottom, escapedFromLock, followState],
  ([atBottom, nearBottom, escaped]) => {
    emit('stick-state-change', {
      isAtBottom: !!atBottom,
      isNearBottom: !!nearBottom,
      escapedFromLock: !!escaped,
      followState: followState.value
    });
  },
  { immediate: true }
);

function escapeBlockSelector(value: string) {
  if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
    return CSS.escape(value);
  }
  return value.replace(/["\\]/g, '\\$&');
}

const prevExpandedBlocks = ref(new Set<string>());

type ExpansionScrollDecision = 'engine' | 'anchor';

// 用户已脱锁就保持阅读锚点，不因块靠近底部而临时追底或自动回锁。
// 锁定态和快捷导航期间，块锚定让位给对应的滚动执行者。
function decideExpansionScroll(): ExpansionScrollDecision {
  if (quickNavJumpActive || followState.value === 'locked') return 'engine';
  return 'anchor';
}

watch(
  () => props.expandedBlocks,
  (newSet, oldSet) => {
    const prev = oldSet ?? prevExpandedBlocks.value;
    const all = new Set([...Array.from(newSet), ...Array.from(prev)]);
    const changed = new Set<string>();
    for (const id of all) {
      if (newSet.has(id) !== prev.has(id)) {
        changed.add(id);
      }
    }
    prevExpandedBlocks.value = new Set(newSet);

    if (changed.size === 0) return;

    const container = scrollRef.value;
    if (!container) return;

    for (const id of changed) {
      const el = container.querySelector(
        `[data-block-id="${escapeBlockSelector(id)}"]`
      ) as HTMLElement | null;
      const decision = decideExpansionScroll();
      if (decision === 'engine') continue;
      if (el) {
        anchorBlockElement(el, id, {
          direction: 'auto',
          duration: 260,
          phase: newSet.has(id) ? 'expand' : 'collapse'
        });
      }
    }
  },
  { flush: 'post' }
);

function handleStackedMoreToggle(payload: {
  element: HTMLElement;
  expanded: boolean;
  stackKey: string;
}) {
  const decision = decideExpansionScroll();
  if (decision === 'engine') return;

  anchorBlockElement(payload.element, `more-${payload.stackKey}`, {
    direction: 'auto',
    duration: 260,
    phase: expanded ? 'expand' : 'collapse'
  });
}

function handleMinimalGroupToggle(payload: { groupId: string; expanded: boolean }) {
  const { groupId, expanded } = payload;
  if (expanded) {
    pendingMinimalCollapses.delete(groupId);
  } else if (followState.value === 'escaped' && !quickNavJumpActive) {
    pendingMinimalCollapses.set(groupId, Symbol(groupId));
  }
  const container = scrollRef.value;
  if (!container) return;
  const el = container.querySelector(
    `[data-group-id="${escapeBlockSelector(groupId)}"]`
  ) as HTMLElement | null;
  const decision = decideExpansionScroll();
  if (decision === 'engine') return;
  if (el) {
    anchorBlockElement(el, groupId, {
      // 此元素是固定高度的摘要标题；脱锁后保持标题，而非移动整段阅读位置。
      direction: 'down',
      duration: 300,
      phase: expanded ? 'expand' : 'collapse'
    });
  }
}

function handleMinimalGroupCollapseFinished(payload: { groupId: string }) {
  const { groupId } = payload;
  const token = pendingMinimalCollapses.get(groupId);
  if (!token) return;
  // 最后一帧的条目测量/占位更新可能晚于 transitionend；跨过完整布局帧再复核。
  // 这两帧只检查位置，不创建新的滚动补间或强制追底。
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      void nextTick(() => {
        if (pendingMinimalCollapses.get(groupId) !== token) return;
        tryRelockAfterMinimalCollapse();
        pendingMinimalCollapses.delete(groupId);
      });
    });
  });
}

// 折叠内容的展开高度：观察 content-inner 的真实高度（图片等后加载内容撑高时同步更新），
// 用 getBoundingClientRect 向上取整，避免 scrollHeight/offsetHeight 取整偏小导致
// 外层出现不到 1px 的隐形滚动。工具块不封顶：其内部各段自带限高与滚动，外层只做裁切
// （见 _chat-area.scss 的 .tool-block 规则），保证同一块内只有一层滚动。
const COLLAPSE_MAX_HEIGHT = 600;
const collapseEntries = new Map<string, HTMLElement>();
const collapseInnerOwner = new WeakMap<Element, HTMLElement>();

const applyCollapseHeight = (el: HTMLElement) => {
  const inner = el.firstElementChild as HTMLElement | null;
  const h = Math.ceil((inner || el).getBoundingClientRect().height);
  // 折叠态 content-visibility:hidden 下测得 0，保留上次的展开高度
  if (h <= 0) return;
  const capped = el.closest('.tool-block') ? h : Math.min(h, COLLAPSE_MAX_HEIGHT);
  el.style.setProperty('--collapse-max', `${capped}px`);
};

const collapseResizeObserver =
  typeof ResizeObserver !== 'undefined'
    ? new ResizeObserver((entries) => {
        entries.forEach((entry) => {
          const owner = collapseInnerOwner.get(entry.target);
          if (owner) applyCollapseHeight(owner);
        });
      })
    : null;

const releaseCollapseEntry = (key: string) => {
  const previous = collapseEntries.get(key);
  if (!previous) return;
  const inner = previous.firstElementChild;
  if (inner) collapseResizeObserver?.unobserve(inner);
  collapseEntries.delete(key);
};

const registerCollapseContent = (key: string, el: Element | null) => {
  if (!(el instanceof HTMLElement)) {
    // 内联函数 ref 每次更新都会先传 null 再传同一元素；只有元素真正卸载后才释放观察
    queueMicrotask(() => {
      const current = collapseEntries.get(key);
      if (current && !current.isConnected) releaseCollapseEntry(key);
    });
    return;
  }
  const previous = collapseEntries.get(key);
  if (previous !== el) {
    if (previous) releaseCollapseEntry(key);
    collapseEntries.set(key, el);
    const inner = el.firstElementChild;
    if (inner && collapseResizeObserver) {
      collapseInnerOwner.set(inner, el);
      collapseResizeObserver.observe(inner);
    }
  }
  requestAnimationFrame(() => {
    if (el.isConnected) applyCollapseHeight(el);
  });
};

function registerThinkingRef(key: string, el: Element | null) {
  const previous = thinkingRefs.get(key);
  if (previous && previous !== el) disposeThinkingScrollFollow(previous);
  if (el instanceof HTMLElement) {
    thinkingRefs.set(key, el);
  } else {
    thinkingRefs.delete(key);
  }
}

function getThinkingRef(key: string) {
  return thinkingRefs.get(key) || null;
}

async function stickScrollToBottom(
  options: {
    behavior?: ScrollBehavior;
    force?: boolean;
    preserveScrollPosition?: boolean;
  } = {}
) {
  const el = scrollRef.value;
  if (el) {
    bounceTraceLog(
      'programmatic:scrollToBottom:before',
      {
        source: 'ChatArea.stickScrollToBottom',
        behavior: options.behavior || 'auto',
        force: !!options.force,
        preserveScrollPosition: !!options.preserveScrollPosition,
        ...getScrollMetrics(el)
      },
      'programmatic:scrollToBottom:before',
      80
    );
  }
  markProgrammaticHint('ChatArea.stickScrollToBottom');
  // 强制滚动到底 = 明确回锁意图（发送消息 / 点击回底按钮 / 历史加载落定）
  if (options.force) {
    followState.value = 'locked';
  }
  // 瞬时写底前取消可能进行中的回锁补间，避免两个写入者叠写
  cancelRelockAnimation();
  // 非强制且已脱锁：拒绝（双保险，App 层已按 followState 阻断）
  if (followState.value !== 'locked' || !el) {
    return false;
  }
  // 决策（2026-09-28）：回底按钮/发送消息一律 instant，不做 smooth 补间——
  // 补间是一个无法被用户输入即时打断的临时写入者，与常驻跟随引擎必然打架。
  // 瞬时写底后，后续内容增长由 RO 驱动的跟随引擎接管。
  el.scrollTop = el.scrollHeight - el.clientHeight;
  syncStickState();
  return true;
}

async function stickConditionalScrollToBottom(options: { force?: boolean } = {}) {
  const el = scrollRef.value;
  if (el) {
    bounceTraceLog(
      'programmatic:conditional:before',
      {
        source: 'ChatArea.stickConditionalScrollToBottom',
        force: !!options.force,
        ...getScrollMetrics(el)
      },
      'programmatic:conditional:before',
      100
    );
  }
  // 脱锁期间非强制追底一律拒绝（双保险：App 层已按 followState 阻断）
  if (!options.force && followState.value === 'escaped') {
    return false;
  }
  if (options.force) {
    return await stickScrollToBottom({ force: true });
  }
  return await stickScrollToBottom({});
}

function getStickState() {
  return {
    isAtBottom: !!isAtBottom.value,
    isNearBottom: !!isNearBottom.value,
    escapedFromLock: !!escapedFromLock.value,
    followState: followState.value,
    scrollEscapeVersion
  };
}

function iconStyleSafe(key: string, size?: string) {
  if (typeof props.iconStyle === 'function') {
    return props.iconStyle(key, size);
  }
  return {};
}

function normalizeMediaPath(input: any): string {
  if (!input) return '';
  if (typeof input === 'string') {
    return input;
  }
  if (typeof input?.path === 'string') {
    return input.path;
  }
  if (typeof input?.source_path === 'string') {
    return input.source_path;
  }
  return '';
}

function formatImageName(input: any): string {
  const path = normalizeMediaPath(input);
  if (!path) {
    if (typeof input?.name === 'string' && input.name) {
      return input.name;
    }
    if (typeof input?.title === 'string' && input.title) {
      return input.title;
    }
    if (typeof input?.media_id === 'string' && input.media_id) {
      return input.media_id;
    }
    return '';
  }
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

// 用户消息附带的文件列表（记录在消息 metadata.files，历史恢复后同样可用）
function messageFiles(message: any): any[] {
  const raw = message?.metadata?.files;
  if (!Array.isArray(raw)) return [];
  return raw
    .filter(
      (item: any) =>
        (typeof item === 'string' && item) || (item && typeof item.path === 'string' && item.path)
    )
    .slice(0, 9);
}

function previewMessageImage(message: any, input: any) {
  const url = getPreviewUrl(message, input, 'image');
  if (!url) return;
  useUiStore().openImagePreview({ url, name: formatImageName(input) });
}

function resolveMessageMediaRef(message: any, input: any, kind: 'image' | 'video'): any | null {
  const refs = message?.media_refs || message?.metadata?.media_refs || [];
  if (!Array.isArray(refs) || !refs.length) {
    return null;
  }
  const mediaId = typeof input?.media_id === 'string' ? input.media_id : '';
  if (mediaId) {
    const matched = refs.find((item: any) => item?.media_id === mediaId);
    if (matched) return matched;
  }
  const sourcePath = normalizeMediaPath(input);
  if (sourcePath) {
    const matched = refs.find(
      (item: any) =>
        item &&
        item.kind === kind &&
        typeof item.source_path === 'string' &&
        item.source_path === sourcePath
    );
    if (matched) return matched;
  }
  const firstSameKind = refs.find((item: any) => item && item.kind === kind);
  return firstSameKind || null;
}

function getPreviewUrl(message: any, input: any, kind: 'image' | 'video'): string {
  if (props.chatMode) {
    const id = typeof input === 'string' ? input : input?.media_id;
    return id ? withWorkspaceScope(`/api/chat/media/${encodeURIComponent(id)}`) : '';
  }
  const mediaRef = resolveMessageMediaRef(message, input, kind);
  const mediaId = typeof mediaRef?.media_id === 'string' ? mediaRef.media_id : '';
  if (mediaId) {
    return withWorkspaceScope(`/api/conversations/media/${encodeURIComponent(mediaId)}`);
  }
  const path = normalizeMediaPath(input);
  if (!path) return '';
  return withWorkspaceScope(`/api/gui/files/download?path=${encodeURIComponent(path)}`);
}

function mediaPreviewKey(message: any, input: any, index: number): string {
  const mediaRef =
    resolveMessageMediaRef(message, input, 'image') ||
    resolveMessageMediaRef(message, input, 'video');
  if (typeof mediaRef?.media_id === 'string' && mediaRef.media_id) {
    return `${mediaRef.media_id}-${index}`;
  }
  const path = normalizeMediaPath(input);
  if (path) return `${path}-${index}`;
  return `media-${index}`;
}

function formatDurationMs(durationMs: number): string {
  const totalSeconds = Math.max(0, Math.floor((durationMs || 0) / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return `${String(hours).padStart(2, '0')}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
  }
  return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

function getSubAgentSystemNoticeLabel(action: any): string | null {
  void currentLocale.value;
  if (!action || action.type !== 'system') {
    return null;
  }
  const content = typeof action.content === 'string' ? action.content.trim() : '';
  const key = action?.id || `no-id-${content.slice(0, 32)}`;
  if (!content) {
    if (!debugLoggedSystemActionKeys.has(`${key}-empty`)) {
      debugLoggedSystemActionKeys.add(`${key}-empty`);
    }
    return null;
  }
  if (
    action.variant === 'sub_agent_done' &&
    (SUB_AGENT_DONE_LABEL_RE.test(content) || BG_RUN_COMMAND_DONE_LABEL_RE.test(content))
  ) {
    if (!debugLoggedSystemActionKeys.has(`${key}-variant-pass`)) {
      debugLoggedSystemActionKeys.add(`${key}-variant-pass`);
    }
    return content;
  }
  const m = content.match(SUB_AGENT_DONE_PREFIX_RE);
  // 完成判定双语：zh /已完成/，en /Completed./（后端 modules/i18n.py sub_agent.summary_completed）
  if (m && /(?:\u5df2\u5b8c\u6210|Completed\.)/.test(content)) {
    if (!debugLoggedSystemActionKeys.has(`${key}-regex-pass`)) {
      debugLoggedSystemActionKeys.add(`${key}-regex-pass`);
    }
    return t('chat.subAgentDoneLabel', { n: m[1] });
  }
  if (!debugLoggedSystemActionKeys.has(`${key}-blocked`)) {
    debugLoggedSystemActionKeys.add(`${key}-blocked`);
  }
  return null;
}

function isActionVisible(action: any): boolean {
  if (!action) {
    return false;
  }
  const actionType = action.type;
  if (!RENDERABLE_ACTION_TYPES.has(actionType)) {
    const key = action?.id || `unknown-${actionType || 'none'}`;
    if (!debugLoggedUnknownActionKeys.has(key)) {
      debugLoggedUnknownActionKeys.add(key);
    }
    return false;
  }
  if (action.type === 'tool') {
    const tool = action?.tool || {};
    const hasName = typeof tool.name === 'string' && tool.name.trim().length > 0;
    const hasMessage = typeof tool.message === 'string' && tool.message.trim().length > 0;
    const hasResult = tool.result !== null && tool.result !== undefined;
    const hasArgs =
      tool.arguments &&
      typeof tool.arguments === 'object' &&
      Object.keys(tool.arguments).length > 0;
    const visible = hasName || hasMessage || hasResult || hasArgs;
    return visible;
  }
  if (action.type !== 'system') {
    return true;
  }
  return !!getSubAgentSystemNoticeLabel(action);
}

function hasRenderableAssistantActions(actions: any[] = []): boolean {
  return (actions || []).some((action) => isActionVisible(action));
}

function isSubAgentNoticeOnlyMessage(msg: any): boolean {
  if (!msg || msg.role !== 'assistant') {
    return false;
  }
  const visibleActions = (msg.actions || []).filter((action: any) => isActionVisible(action));
  if (visibleActions.length !== 1) {
    return false;
  }
  const onlyAction = visibleActions[0];
  const yes = onlyAction?.type === 'system' && !!getSubAgentSystemNoticeLabel(onlyAction);
  if (yes) {
    userMDebug('ChatArea.isSubAgentNoticeOnlyMessage:hit', {
      actionId: onlyAction?.id,
      content: onlyAction?.content
    });
  }
  return yes;
}

function isFollowedBySubAgentNotice(index: number): boolean {
  const messages = getFilteredMessagesSafe();
  const next = messages[index + 1];
  const yes = !!next && isSubAgentNoticeOnlyMessage(next);
  if (yes) {
    userMDebug('ChatArea.isFollowedBySubAgentNotice:hit', {
      index,
      currentRole: messages[index]?.role,
      nextRole: next?.role
    });
  }
  return yes;
}

function assistantWorkLabel(index: number): string {
  void currentLocale.value;
  if (index <= 0) {
    return '';
  }
  const workUser = findAssistantHeaderAnchorUser(index);
  const timer = workUser?.metadata?.work_timer;
  if (!timer || !timer.started_at) {
    return '';
  }
  const startMs = Date.parse(timer.started_at);
  if (!Number.isFinite(startMs)) {
    return '';
  }
  const status = timer.status || 'working';
  if (status === 'working') {
    return t('chat.workInProgress', { duration: formatDurationMs(nowMs.value - startMs) });
  }
  const durationMs =
    typeof timer.duration_ms === 'number'
      ? timer.duration_ms
      : Math.max(
          0,
          (Number.isFinite(Date.parse(timer.finished_at || ''))
            ? Date.parse(timer.finished_at)
            : nowMs.value) - startMs
        );
  return t('chat.workCompleted', { duration: formatDurationMs(durationMs) });
}

function shouldShowAssistantHeader(index: number): boolean {
  return !!findAssistantHeaderAnchorUser(index);
}

function findAssistantHeaderAnchorUser(index: number): any | null {
  if (index <= 0) {
    return null;
  }
  const messages = getFilteredMessagesSafe();
  const prev = messages[index - 1];
  if (!prev || prev.role !== 'user') {
    return null;
  }
  // assistant 头部属于“紧挨着它上方的一组连续 user-side 消息”。
  // 只有 starts_work=true 的消息才会开启新 work segment；运行期 guidance
  // 只是当前 segment 内的补充，不会重置头部与计时器。
  for (let i = index - 1; i >= 0; i -= 1) {
    const item = messages[i];
    if (!item || item.role !== 'user') {
      break;
    }
    if (messageStartsWork(item)) {
      return item;
    }
  }
  return null;
}

function userHeaderSource(msg: any): string {
  const meta = msg?.metadata;
  return String(meta?.message_source || meta?.source || msg?.message_source || msg?.source || 'user')
    .trim()
    .toLowerCase();
}

function userHeaderLabel(msg: any): string {
  void currentLocale.value;
  const source = userHeaderSource(msg);
  // 引导（guidance）按普通用户消息渲染：头部显示用户名，不再标注「引导」。
  if (source === 'goal') {
    return t('chat.userHeaderGoal');
  }
  if (source === 'goal_review') {
    return t('chat.userHeaderReview');
  }
  if (source === 'compression' || source === 'compression_handoff') {
    return t('chat.userHeaderCompression');
  }
  if (source === 'notify' || source === 'sub_agent' || source === 'background_command') {
    return t('chat.userHeaderNotify');
  }
  return userName.value;
}

function userHeaderIconKey(msg: any): string {
  const source = userHeaderSource(msg);
  if (source === 'goal') {
    return 'flag';
  }
  if (source === 'goal_review') {
    return 'circleAlert';
  }
  if (source === 'compression' || source === 'compression_handoff') {
    return 'layers';
  }
  if (source === 'notify' || source === 'sub_agent' || source === 'background_command') {
    return 'bell';
  }
  return 'user';
}

// ---- 简略信息渲染（compact 消息可选显示形式）----
// 命中条件：当前消息为 compact 可见性，且用户在个人空间选择了“简略信息”。
function isBriefCompactMessage(msg: any): boolean {
  if (!msg || msg.role !== 'user') {
    return false;
  }
  if (compactMessageDisplay.value !== 'brief') {
    return false;
  }
  return getMessageVisibility(msg) === 'compact';
}

// 简略信息只展示一行概要标签（不显示原始内容），按来源给出固定文案。
function compactBriefLabel(msg: any): string {
  void currentLocale.value;
  const source = userHeaderSource(msg);
  switch (source) {
    case 'goal_review':
      return t('chat.briefGoalReview');
    case 'sub_agent':
      return t('chat.briefSubAgent');
    case 'background_command':
      return t('chat.briefBackgroundCommand');
    case 'compression':
    case 'compression_handoff':
      return t('chat.briefCompression');
    case 'goal':
      return t('chat.briefGoal');
    case 'guidance':
      return t('chat.briefGuidance');
    case 'notify':
      return t('chat.briefNotify');
    default:
      return t('chat.briefSystem');
  }
}

watch(
  () => getFilteredMessagesSafe().map((m) => m?.id ?? m?.content?.slice(0, 80)),
  () => {
    userBubbleTransitionSuppressed.value = true;
    // 先同步估算折叠状态，再异步精确测量，避免长气泡先展开后收起
    preMeasureUserBubbles();
    nextTick(() => {
      requestAnimationFrame(() => {
        measureUserBubbles();
        observeUserBubbles();
        releaseUserBubbleTransitionAfterLayout();
      });
    });
  },
  { immediate: true }
);

onMounted(() => {
  attachBounceListener();
  updateChatScrollbarWidth();
  setupContentResizeObserver();
  if (typeof ResizeObserver !== 'undefined' && scrollRef.value) {
    scrollbarResizeObserver = new ResizeObserver(handleViewportResize);
    scrollbarResizeObserver.observe(scrollRef.value);
  }
  // 初始落定：历史/首屏内容在 RO 接入前的增长兑底
  requestAnimationFrame(() => {
    requestFollowWrite('mount');
    syncStickState();
  });
  if (typeof ResizeObserver !== 'undefined') {
    userBubbleResizeObserver = new ResizeObserver(() => {
      requestAnimationFrame(measureUserBubbles);
    });
    nextTick(() => observeUserBubbles());
  }
  if (isScrollBounceTraceEnabled()) {
    console.warn('[SCROLL_BOUNCE_TRACE]', 'mounted', {
      hasScrollRef: !!scrollRef.value
    });
  }
  timerHandle = window.setInterval(() => {
    nowMs.value = Date.now();
  }, 1000);
  setupQuickNavLayoutObserver();
});

watch(scrollRef, () => {
  attachBounceListener();
  updateChatScrollbarWidth();
  if (scrollbarResizeObserver) {
    scrollbarResizeObserver.disconnect();
    scrollbarResizeObserver = null;
  }
  if (typeof ResizeObserver !== 'undefined' && scrollRef.value) {
    scrollbarResizeObserver = new ResizeObserver(handleViewportResize);
    scrollbarResizeObserver.observe(scrollRef.value);
  }
});

watch([contentRef, bottomSpacerRef], () => {
  setupContentResizeObserver();
});

onBeforeUnmount(() => {
  thinkingRefs.forEach((element) => {
    if (element) disposeThinkingScrollFollow(element);
  });
  thinkingRefs.clear();
  collapseResizeObserver?.disconnect();
  collapseEntries.clear();
  pendingMinimalCollapses.clear();
  detachBounceListener();
  stopBlockExpansionAnchors();
  cancelQuickNavJump();
  cancelRelockAnimation();
  if (contentResizeObserver) {
    contentResizeObserver.disconnect();
    contentResizeObserver = null;
  }
  if (scrollbarResizeObserver) {
    scrollbarResizeObserver.disconnect();
    scrollbarResizeObserver = null;
  }
  if (userBubbleResizeObserver) {
    userBubbleResizeObserver.disconnect();
    userBubbleResizeObserver = null;
  }
  userBubbleMountFrames.forEach((frame) => cancelAnimationFrame(frame));
  userBubbleMountFrames.clear();
  userBubbleRefs.clear();
  copiedBubbleTimeouts.forEach((t) => window.clearTimeout(t));
  copiedBubbleTimeouts.clear();
  copiedTokenSpeedTimeouts.forEach((t) => window.clearTimeout(t));
  copiedTokenSpeedTimeouts.clear();
  if (timerHandle !== null) {
    clearInterval(timerHandle);
    timerHandle = null;
  }
  teardownQuickNavLayoutObserver();
});

const isStackable = (action: any) =>
  action && (action.type === 'thinking' || action.type === 'tool');
const isEmptyTextAction = (action: any) => {
  if (!action || action.type !== 'text') {
    return false;
  }
  const content = typeof action.content === 'string' ? action.content : '';
  return !content.trim();
};
const splitActionGroups = (actions: any[] = [], messageIndex = 0) => {
  const result: Array<
    | { kind: 'stack'; actions: any[]; key: string }
    | { kind: 'single'; action: any; actionIndex: number; key: string }
  > = [];
  let buffer: any[] = [];

  const flushBuffer = () => {
    // 单个可堆叠块(thinking/tool)也走 stack 路径，避免 1↔2 块时在 single/stack
    // 两套渲染路径之间整体切换导致 StackedBlocks 重新挂载(表现为外框瞬间塌成最扁再展开)。
    // 单块时 StackedBlocks 内部 moreVisible=false，不显示「更多」头，外观由 CSS 对齐 single。
    if (buffer.length >= 1) {
      result.push({
        kind: 'stack',
        actions: buffer.slice(),
        key: `stack-${messageIndex}-${result.length}`
      });
    }
    buffer = [];
  };

  actions.forEach((action, idx) => {
    if (isEmptyTextAction(action)) {
      return;
    }
    if (isStackable(action)) {
      buffer.push(action);
    } else {
      flushBuffer();
      result.push({
        kind: 'single',
        action,
        actionIndex: idx,
        key: action.id || `single-${messageIndex}-${idx}`
      });
    }
  });
  flushBuffer();

  return result;
};

function getGeneratingLetters(message: any) {
  void currentLocale.value;
  const label =
    typeof message?.generatingLabel === 'string' && message.generatingLabel.trim()
      ? message.generatingLabel.trim()
      : t('chat.generating');
  return Array.from(label);
}

// ===== 左侧用户输入快捷跳转导航 =====
// 口径：用户亲手输入 = metadata.message_source 为 'user'（直接发送）或 'presend'（提前输入排队后转正），
// 字段缺失的老消息视为 'user'；guidance（手动引导）/notify/compression 等运行期注入消息不计入。
// 与深度压缩 _collect_user_texts（server/deep_compression.py）口径保持一致。
const shellRef = ref<HTMLElement | null>(null);
const virtualizerRef = ref<any>(null);
useVirtualListLayoutCommit(contentRef, virtualizerRef, () => {
  requestFollowWrite('virtual-layout-commit');
});
const quickNavActiveIndex = ref(-1);
const quickNavLineEls = new Map<number, HTMLElement>();

const isRealUserNavMessage = (msg: any): boolean => {
  if (!msg || msg.role !== 'user') {
    return false;
  }
  const source = String(msg?.metadata?.message_source || 'user')
    .trim()
    .toLowerCase();
  return source === 'user' || source === 'presend';
};

function extractUserFirstLine(msg: any): string {
  void currentLocale.value;
  const content = msg?.content;
  let text = '';
  if (typeof content === 'string') {
    text = content;
  } else if (Array.isArray(content)) {
    text = content
      .filter((it: any) => it && it.type === 'text' && typeof it.text === 'string')
      .map((it: any) => it.text)
      .join('\n');
  } else if (content != null) {
    text = String(content);
  }
  const lines = text
    .split('\n')
    .map((l: string) => l.trim())
    // '\u7cfb\u7edf\u901a\u77e5|' = '[系统通知|'（后端注入消息前缀，\u 转义仅过审计）
    .filter((l: string) => l && !l.startsWith('[\u7cfb\u7edf\u901a\u77e5|'));
  return lines[0] || t('chat.emptyInput');
}

function extractAssistantLastText(msg: any): { text: string; fileOrigin?: string } {
  const actions = Array.isArray(msg?.actions) ? msg.actions : [];
  for (let i = actions.length - 1; i >= 0; i -= 1) {
    const action = actions[i];
    if (action?.type === 'text' && typeof action?.content === 'string' && action.content.trim()) {
      return { text: action.content.trim(), fileOrigin: action.fileOrigin };
    }
  }
  const content = msg?.content;
  return { text: typeof content === 'string' ? content.trim() : '' };
}

function extractAssistantPlainText(msg: any): string {
  const actions = Array.isArray(msg?.actions) ? msg.actions : [];
  const parts = actions
    .filter((action: any) => action?.type === 'text' && typeof action?.content === 'string')
    .map((action: any) => {
      const text = action.content.trim();
      return text;
    })
    .filter((text: string) => !!text);
  if (parts.length) {
    return parts.join('\n\n');
  }
  const content = msg?.content;
  return typeof content === 'string' ? content.trim() : '';
}

function formatTokenSpeed(speed: any): string | null {
  const value = Number(speed?.avg_tps);
  return Number.isFinite(value) && value > 0 ? value.toFixed(1) : null;
}

const quickNavItems = computed(() => {
  void currentLocale.value;
  const msgs = getFilteredMessagesSafe();
  const userIndexes: number[] = [];
  for (let i = 0; i < msgs.length; i += 1) {
    if (isRealUserNavMessage(msgs[i])) {
      userIndexes.push(i);
    }
  }
  return userIndexes.map((msgIndex, k) => {
    // 该输入所产生的最后一次输出：下一条真实用户输入之前、最后一条 assistant 消息的最终文本
    const end = k + 1 < userIndexes.length ? userIndexes[k + 1] : msgs.length;
    let aiText = '';
    let fileOrigin: string | undefined;
    for (let i = end - 1; i > msgIndex; i -= 1) {
      const m = msgs[i];
      if (!m || m.role !== 'assistant') {
        continue;
      }
      const reply = extractAssistantLastText(m);
      if (reply.text) {
        aiText = reply.text;
        fileOrigin = reply.fileOrigin;
        break;
      }
    }
    return {
      msgIndex,
      userText: extractUserFirstLine(msgs[msgIndex]),
      fileOrigin,
      aiText: aiText || t('chat.noReply')
    };
  });
});

const QUICK_NAV_LINE_WIDTHS = [34, 25, 17, 12];
const QUICK_NAV_LINE_BASE_WIDTH = 8;

function quickNavLineWidth(index: number): number {
  const active = quickNavActiveIndex.value;
  if (active < 0) {
    return QUICK_NAV_LINE_BASE_WIDTH;
  }
  const dist = Math.abs(index - active);
  const raw = QUICK_NAV_LINE_WIDTHS[dist] ?? QUICK_NAV_LINE_BASE_WIDTH;
  if (raw === QUICK_NAV_LINE_BASE_WIDTH) {
    return raw;
  }
  // 接近内容轨/边界时按比例压缩波浪宽度，避免盖到消息
  const scale = quickNavWaveScale.value;
  return Math.max(QUICK_NAV_LINE_BASE_WIDTH, Math.round(raw * scale));
}

// ===== 滚动位置同步：高亮当前阅读轮次对应的横线 =====
// 触发源：attachBounceListener 里已有的 DOM scroll 监听（virtua 的 onScroll 事件转发在该版本不触发）
const quickNavCurrentIndex = ref(-1);

function updateQuickNavCurrent(offset?: number) {
  const items = quickNavItems.value;
  if (!items.length) {
    quickNavCurrentIndex.value = -1;
    return;
  }
  const v = virtualizerRef.value;
  if (!v) {
    return;
  }
  const scrollOffset = typeof offset === 'number' ? offset : Number(v.scrollOffset) || 0;
  const viewport = Number(v.viewportSize) || shellRef.value?.clientHeight || 0;
  // 视口 25% 位置作为「正在阅读」的判定线
  const mark = scrollOffset + viewport * 0.25;
  const itemIdx = v.findItemIndex(mark);
  // 找 ≤ itemIdx 的最近真实用户输入对应的导航项下标（msgIndex 递增）
  let k = -1;
  for (let i = 0; i < items.length; i += 1) {
    if (items[i].msgIndex <= itemIdx) {
      k = i;
    } else {
      break;
    }
  }
  quickNavCurrentIndex.value = k < 0 ? 0 : k;
}

watch(quickNavItems, () => {
  updateQuickNavCurrent();
});

// ===== 横线位置自适应：钉死（向右延伸）/ 居中（两侧延伸）/ 隐藏 =====
// 与 _chat-area.scss 轨宽公式对应：rail = min(900px, 100% - 57px)，流式区间空白固定 ≈ 48.7px。
// 判定：空白达到最小值 ⇔ 内容轨已低于上限（轨宽满 → 钉死；轨宽未满 → 空白正中）；空白太短 → 隐藏。
const QUICK_NAV_RAIL_MAX = 900;
const QUICK_NAV_GAP_HIDE = 36; // 空白 < 36px 时隐藏（移动端轨宽 100% 时自然命中）
// 临界固定空白 = 滚动区 padding 24 + rail 公式固定余量 (57-7.52)/2 + 实测滚动条宽/2
// （57/7.52 见 _chat-area.scss 的 --chat-rail-fluid / --chat-message-rail-width）。
// 钉死线中心 = 临界空白的一半：钉死→居中切换瞬间线中心重合，无瞬移。
// 注意不能写死：macOS 经典滚动条（接鼠标）会让空白多 4px，写死会右跳 2px。
const QUICK_NAV_GAP_CRITICAL_BASE = 48.74;
const QUICK_NAV_LINE_MAX_WIDTH = 34;

const quickNavGap = ref(100); // 初始给足，挂载后由 ResizeObserver 校准
const quickNavRailAtMax = ref(true);
const quickNavPinCenter = ref(QUICK_NAV_GAP_CRITICAL_BASE / 2);

const quickNavMode = computed<'pinned' | 'center' | 'hidden'>(() => {
  if (quickNavGap.value < QUICK_NAV_GAP_HIDE) {
    return 'hidden';
  }
  return quickNavRailAtMax.value ? 'pinned' : 'center';
});

const quickNavWaveScale = computed(() => {
  const gap = quickNavGap.value;
  if (quickNavMode.value === 'pinned') {
    const pinLeft = quickNavPinCenter.value - QUICK_NAV_LINE_BASE_WIDTH / 2;
    return Math.max(0, Math.min(1, (gap - pinLeft - 6) / QUICK_NAV_LINE_MAX_WIDTH));
  }
  if (quickNavMode.value === 'center') {
    return Math.max(0, Math.min(1, (gap - 6) / QUICK_NAV_LINE_MAX_WIDTH));
  }
  return 1;
});

const quickNavNavStyle = computed<Record<string, string>>(() => {
  const base: Record<string, string> = { '--qn-count': String(quickNavItems.value.length) };
  if (quickNavMode.value === 'center') {
    // 空白内居中：切换瞬间空白 = 临界值，线中心与钉死位置重合，无瞬移
    return { ...base, left: '0px', width: `${quickNavGap.value}px` };
  }
  // 钉死：位置与窗口宽度无关，左不动右变长
  const pinLeft = quickNavPinCenter.value - QUICK_NAV_LINE_BASE_WIDTH / 2;
  return { ...base, left: `${pinLeft}px`, width: `${QUICK_NAV_LINE_MAX_WIDTH}px` };
});

function updateQuickNavLayout() {
  const shell = shellRef.value;
  const rail = contentRef.value;
  if (!shell || !rail) {
    return;
  }
  const shellRect = shell.getBoundingClientRect();
  const railRect = rail.getBoundingClientRect();
  // 实测滚动条宽度（与 updateChatScrollbarWidth 同口径）：经典滚动条会增大临界空白，
  // 钉死位置必须随之调整，否则钉死/居中切换瞬间线中心不重合
  const scroller = scrollRef.value;
  const sb = scroller ? Math.max(0, scroller.offsetWidth - scroller.clientWidth) : 0;
  quickNavPinCenter.value = (QUICK_NAV_GAP_CRITICAL_BASE + sb / 2) / 2;
  quickNavGap.value = railRect.left - shellRect.left;
  quickNavRailAtMax.value = railRect.width >= QUICK_NAV_RAIL_MAX - 0.5;
}

let quickNavLayoutObserver: ResizeObserver | null = null;

function registerQuickNavLine(index: number, el: any) {
  if (el) {
    quickNavLineEls.set(index, el as HTMLElement);
  } else {
    quickNavLineEls.delete(index);
  }
}

function onQuickNavMouseMove(event: MouseEvent) {
  let best = -1;
  let bestDist = Infinity;
  quickNavLineEls.forEach((el, i) => {
    const rect = el.getBoundingClientRect();
    const d = Math.abs(event.clientY - (rect.top + rect.height / 2));
    if (d < bestDist) {
      bestDist = d;
      best = i;
    }
  });
  quickNavActiveIndex.value = best;
}

function onQuickNavMouseLeave() {
  quickNavActiveIndex.value = -1;
}

function setupQuickNavLayoutObserver() {
  if (typeof ResizeObserver === 'undefined' || !shellRef.value) {
    return;
  }
  quickNavLayoutObserver = new ResizeObserver(() => {
    updateQuickNavLayout();
  });
  quickNavLayoutObserver.observe(shellRef.value);
  // 轨宽随滚动条出现/消失也会变化（不改变 shell 尺寸），需要一并观察
  if (contentRef.value) {
    quickNavLayoutObserver.observe(contentRef.value);
  }
  updateQuickNavLayout();
}

function teardownQuickNavLayoutObserver() {
  if (quickNavLayoutObserver) {
    quickNavLayoutObserver.disconnect();
    quickNavLayoutObserver = null;
  }
}

// ===== 快捷导航跳转（自驱 rAF 补间）=====
// 不用 virtua scrollToIndex 的 smooth：其内部是原生 scrollTo({behavior:'smooth'})，
// 会被任何一帧外部 scrollTop 覆写（跟随引擎追底/块过渡锚定/KaTeX 回调）取消，
// 且平滑滚动前等待未测量条目仅有 150ms 引信，超时静默放弃（运行期表现为
// 「点第一下不动、第二下才跳」）。这里改为每帧自写 scrollTop 的补间：
// 目标偏移每帧经 getItemOffset 重新解析（随条目测量/流式增长自我校正），
// 外部覆写最多抢走一帧、下一帧即被补间夺回，保证平滑且必达。
let quickNavJumpRaf: number | null = null;
let quickNavJumpActive = false;

function cancelQuickNavJump() {
  if (quickNavJumpRaf !== null) {
    cancelAnimationFrame(quickNavJumpRaf);
    quickNavJumpRaf = null;
  }
  quickNavJumpActive = false;
}

function startQuickNavJump(msgIndex: number) {
  const el = scrollRef.value;
  const v: any = virtualizerRef.value;
  if (!el || !v || typeof v.getItemOffset !== 'function') {
    // 兜底：拿不到偏移解析能力时退回 virtua 自带跳转
    v?.scrollToIndex?.(msgIndex, { align: 'start', smooth: true });
    return;
  }
  cancelQuickNavJump();
  quickNavJumpActive = true;
  const startTop = el.scrollTop;
  const startTs = performance.now();
  const duration = 380;
  const tick = () => {
    quickNavJumpRaf = null;
    if (!quickNavJumpActive) return;
    const maxTop = Math.max(0, el.scrollHeight - el.clientHeight);
    const targetTop = Math.max(0, Math.min(Number(v.getItemOffset(msgIndex)) || 0, maxTop));
    const t = Math.min(1, (performance.now() - startTs) / duration);
    const eased = 1 - Math.pow(1 - t, 3); // easeOutCubic
    markProgrammaticHint('ChatArea.quickNavJump');
    el.scrollTop = startTop + (targetTop - startTop) * eased;
    if (t < 1) {
      quickNavJumpRaf = requestAnimationFrame(tick);
    } else {
      // 末帧精确落定，避免测量精化残留误差
      markProgrammaticHint('ChatArea.quickNavJump');
      el.scrollTop = targetTop;
      quickNavJumpActive = false;
    }
  };
  quickNavJumpRaf = requestAnimationFrame(tick);
}

function onQuickNavLineClick(item: any) {
  // 点击横线跳转 = 用户主动脱离底部锁定，与 wheel-up / 触摸下拉同路径：
  // 先脱锁（跟随引擎随之停写），再同步 emit 用户滚动意图让父级抑制自动追底，
  // 最后由自驱补间平滑滚动到目标轮次。
  const target = scrollRef.value;
  const now = Date.now();
  escapeFollowLock('quicknav-click');
  stopBlockExpansionAnchors();
  emit('user-scroll-intent', {
    ts: now,
    delta: -1,
    top: target ? target.scrollTop || 0 : 0
  });
  startQuickNavJump(item.msgIndex);
}

// ===== 悬浮预览卡 =====
const QUICK_NAV_PREVIEW_HEIGHT = 116;
const quickNavPreviewUser = ref('');
const quickNavPreviewAi = ref('');
const quickNavOrigin = ref<string>();
const quickNavPreviewStyle = ref<Record<string, string>>({});

watch(quickNavActiveIndex, (idx) => {
  if (idx < 0) {
    return;
  }
  const item = quickNavItems.value[idx];
  if (!item) {
    return;
  }
  quickNavPreviewUser.value = item.userText;
  quickNavPreviewAi.value = item.aiText;
  quickNavOrigin.value = item.fileOrigin;
  const shell = shellRef.value;
  const lineEl = quickNavLineEls.get(idx);
  if (!shell || !lineEl) {
    return;
  }
  const shellRect = shell.getBoundingClientRect();
  const lineRect = lineEl.getBoundingClientRect();
  const centerY = lineRect.top - shellRect.top + lineRect.height / 2;
  let top = centerY - QUICK_NAV_PREVIEW_HEIGHT / 2;
  top = Math.max(8, Math.min(top, shellRect.height - QUICK_NAV_PREVIEW_HEIGHT - 8));
  const left = lineRect.right - shellRect.left + 14;
  quickNavPreviewStyle.value = { top: `${top}px`, left: `${left}px` };
});

defineExpose({
  rootEl,
  getThinkingRef,
  isUsingStickToBottom: () => true,
  getStickState,
  stopStickScroll: () => {
    // 外部强制脱锁入口（App 层 user-scroll-intent 转发 / 历史加载前的动画中断）
    escapeFollowLock('external-stop');
  },
  scrollToBottom: stickScrollToBottom,
  conditionalStickToBottom: stickConditionalScrollToBottom
});
</script>
