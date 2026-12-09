<script setup lang="ts">
import { computed } from 'vue';
import { renderMarkdownText } from '@/composables/useMarkdownRenderer';
import { useUiStore } from '@/stores/ui';
import { astaApi, type AstaMessage } from '@/stores/asta';
import AstaCard from './AstaCard.vue';
import FileChips from '@/components/chat/FileChips.vue';
const props = defineProps<{ message: AstaMessage; stamp?: string }>();
const emit = defineEmits<{ customize: []; navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }]; loaded: [] }>();
const ui = useUiStore();
const html = computed(() => renderMarkdownText(props.message.text || '', props.message.status === 'streaming', props.message.role === 'assistant', false));
const media = computed(() => [...(props.message.images || []), ...(props.message.videos || []), ...(props.message.attachments || []).flatMap(file => file.media_ref ? [file.media_ref] : [])]);
const files = computed(() => props.message.role === 'user' ? (props.message.files || []).map(path => ({ path, name: path.split(/[\\/]/).pop() || path })) : (props.message.attachments || []).filter(file => !file.media_ref));
const url = (id: string) => `/api/asta/media/${encodeURIComponent(id)}`;
async function open(index: number) {
  try { await astaApi(`/messages/${encodeURIComponent(props.message.id)}/files/${index}/open`, { method: 'POST' }); }
  catch (failure) { ui.pushToast({ message: (failure as Error).message, type: 'error' }); }
}
</script>
<template>
  <div v-if="message.type === 'context_reset'" class="asta-context-reset" :data-message-id="message.id">{{ $t('asta.contextCleared') }}</div>
  <div v-else class="asta-message-row" :class="{ 'is-user': message.role === 'user' }" :data-message-id="message.id">
    <time v-if="stamp" class="asta-stamp" :datetime="new Date(message.created_at * 1000).toISOString()">{{ stamp }}</time>
    <div v-if="message.text" class="asta-bubble message-text" v-html="html" />
    <AstaCard v-if="message.card" :message="message" @customize="emit('customize')" @navigate="emit('navigate', $event)" />
    <div v-for="item in media" :key="item.media_id" class="asta-media-row">
      <button v-if="item.kind === 'image'" type="button" class="asta-message-image" @click="ui.openImagePreview({ url: url(item.media_id) })"><img :src="url(item.media_id)" alt="" loading="lazy" @load="emit('loaded')" /></button>
      <video v-else :src="url(item.media_id)" controls preload="metadata" @loadedmetadata="emit('loaded')" />
    </div>
    <div v-if="files.length" class="asta-file-row"><FileChips :files="files" :open-file="path => open(files.findIndex(file => file.path === path))" /></div>
    <span v-if="message.status === 'failed' || message.status === 'interrupted'" class="asta-message-status">{{ message.status === 'failed' ? $t('asta.failed') : $t('asta.interrupted') }}</span>
  </div>
</template>
