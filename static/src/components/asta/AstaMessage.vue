<script setup lang="ts">
import { computed } from 'vue';
import { renderMarkdownText } from '@/composables/useMarkdownRenderer';
import { useUiStore } from '@/stores/ui';
import { astaApi, type AstaMessage } from '@/stores/asta';
import { isAbsoluteHostFilePath } from '@/utils/openExternal';
import AstaBubble from './AstaBubble.vue';
import VideoAttachment from '@/components/ui/VideoAttachment.vue';
import AstaCard from './AstaCard.vue';
import FileChips from '@/components/chat/FileChips.vue';
import { vAstaEnter, type AstaArrival } from './astaMotion';
const props = defineProps<{
  message?: AstaMessage;
  createdAt: number;
  stamp?: string;
  activity?: string;
  arrival?: AstaArrival;
}>();
const emit = defineEmits<{
  customize: [];
  navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }];
  loaded: [];
}>();
const ui = useUiStore();
const streaming = computed(() => props.message?.status === 'streaming');
const html = computed(() =>
  props.message?.text
    ? renderMarkdownText(
        props.message.text,
        streaming.value,
        props.message.role === 'assistant',
        false
      )
    : ''
);
const media = computed(() => [
  ...(props.message?.images || []),
  ...(props.message?.videos || []),
  ...(props.message?.attachments || []).flatMap((file) => (file.media_ref ? [file.media_ref] : []))
]);
const files = computed(() =>
  props.message?.role === 'user'
    ? (props.message.files || []).map((path) => ({ path, name: path.split(/[\\/]/).pop() || path }))
    : (props.message?.attachments || []).filter((file) => !file.media_ref)
);
const url = (id: string) => `/api/asta/media/${encodeURIComponent(id)}`;
async function open(index: number) {
  if (!props.message) return;
  try {
    await astaApi(`/messages/${encodeURIComponent(props.message.id)}/files/${index}/open`, {
      method: 'POST'
    });
  } catch (failure) {
    ui.pushToast({ message: (failure as Error).message, type: 'error' });
  }
}

async function openFileLink(event: MouseEvent) {
  if (!(event.target instanceof Element)) return;
  const link = event.target.closest('.asta-bubble-content a[data-download="1"]');
  const path = link?.getAttribute('data-path');
  if (!path || !isAbsoluteHostFilePath(path)) return;
  event.preventDefault();
  event.stopPropagation();
  try {
    await astaApi('/open-file', { method: 'POST', body: JSON.stringify({ path }) });
  } catch (failure) {
    ui.pushToast({ message: (failure as Error).message, type: 'error' });
  }
}
</script>
<template>
  <div
    v-if="message?.type === 'context_reset'"
    class="asta-context-reset"
    :data-message-id="message.id"
  >
    {{ $t('asta.contextCleared') }}
  </div>
  <div
    v-else
    class="asta-message-row"
    :class="{ 'is-user': message?.role === 'user' }"
    :data-message-id="message?.id"
    @click.capture="openFileLink"
  >
    <time v-if="stamp" class="asta-stamp" :datetime="new Date(createdAt * 1000).toISOString()">{{
      stamp
    }}</time>
    <AstaBubble
      v-if="activity || message?.text"
      :html="html"
      :activity="activity"
      :streaming="streaming"
      :arrival="arrival"
    />
    <AstaCard
      v-if="message?.card"
      v-asta-enter="{ arrival, part: 'card' }"
      :message="message"
      @customize="emit('customize')"
      @navigate="emit('navigate', $event)"
    />
    <div
      v-for="item in media"
      :key="item.media_id"
      v-asta-enter="{ arrival, part: `media:${item.media_id}` }"
      class="asta-media-row"
    >
      <button
        v-if="item.kind === 'image'"
        type="button"
        class="asta-message-image"
        @click="ui.openImagePreview({ url: url(item.media_id) })"
      >
        <img :src="url(item.media_id)" alt="" loading="lazy" @load="emit('loaded')" />
      </button>
      <div v-else class="asta-video">
        <VideoAttachment :src="url(item.media_id)" @loaded="emit('loaded')" />
      </div>
    </div>
    <div v-if="files.length" class="asta-file-row">
      <FileChips
        :files="files"
        variant="bubble"
        :open-file="(path) => open(files.findIndex((file) => file.path === path))"
      />
    </div>
    <span
      v-if="message?.status === 'failed' || message?.status === 'interrupted'"
      class="asta-message-status"
      >{{ message.status === 'failed' ? $t('asta.failed') : $t('asta.interrupted') }}</span
    >
  </div>
</template>
