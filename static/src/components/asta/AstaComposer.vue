<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import UiIcon from '@/components/ui/UiIcon.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import HostFilePicker from '@/components/input/HostFilePicker.vue';
import FileChips from '@/components/chat/FileChips.vue';
import { useAstaStore, uploadAstaMedia } from '@/stores/asta';
import { useUiStore } from '@/stores/ui';
import { usePersonalizationStore } from '@/stores/personalization';
import { resolveEnterIntent } from '@/utils/sendShortcut';
import { t } from '@/locales';
const emit = defineEmits<{ resize: [] }>();
const asta = useAstaStore(); const ui = useUiStore(); const personal = usePersonalizationStore();
const root = ref<HTMLElement>(); const editor = ref<HTMLTextAreaElement>(); const attach = ref<HTMLElement>();
const probe = ref<HTMLElement>();
const uploader = ref<HTMLInputElement>(); const menu = ref(false); const picker = ref(false); const uploading = ref(false); const multiline = ref(false);
const ready = computed(() => !asta.resetBusy && !!asta.snapshot?.settings.enabled && !uploading.value && !asta.sending && (!!asta.draft.text.trim() || !!asta.draft.media.length || !!asta.draft.files.length));
let observer: ResizeObserver | undefined;
let disposed = false;
const mediaUrl = (id: string) => `/api/asta/media/${encodeURIComponent(id)}`;
async function measure() {
  const el = editor.value; const lineProbe = probe.value;
  if (!el || !lineProbe || !root.value?.clientWidth || disposed) return;
  // The probe stays in column two at the compact width in either layout.
  // Measuring the expanded textarea would toggle soft-wrapped text back and forth.
  lineProbe.textContent = `${asta.draft.text}\u200b`;
  const line = parseFloat(getComputedStyle(el).lineHeight);
  multiline.value = asta.draft.text.includes('\n') || lineProbe.scrollHeight > line + 1;
  await nextTick();
  if (disposed) return;
  const scroll = el.scrollTop;
  el.style.height = '0px';
  el.style.height = `${Math.max(line, el.scrollHeight)}px`;
  el.scrollTop = scroll;
  emit('resize');
}
function edited() { asta.saveDraft(); void nextTick(measure); }
function removeMedia(id: string) { asta.draft.media = asta.draft.media.filter(row => row.media_id !== id); edited(); }
function removeFile(path: string) { asta.draft.files = asta.draft.files.filter(row => row !== path); edited(); }
function selectFiles(paths: string[]) { asta.draft.files = [...new Set([...asta.draft.files, ...paths])]; picker.value = false; edited(); }
async function upload(files: FileList | File[]) {
  if (uploading.value || asta.resetBusy) return; uploading.value = true;
  try {
    for (const file of Array.from(files)) {
      if (!/^(image|video)\//.test(file.type)) continue;
      if (file.size > (file.type.startsWith('video/') ? 100 : 50) * 1024 * 1024) throw new Error(t('asta.uploadTooLarge'));
      const media = await uploadAstaMedia(file);
      if (disposed) return;
      asta.draft.media.push(media); edited();
    }
  } catch (error) { if (!disposed) asta.error = (error as Error).message; }
  finally { uploading.value = false; if (uploader.value) uploader.value.value = ''; }
}
function onKey(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (resolveEnterIntent(event, personal.form.send_shortcut) === 'send') { event.preventDefault(); if (ready.value) void asta.send(); }
}
function choose(value: string) { menu.value = false; if (value === 'upload') uploader.value?.click(); else picker.value = true; }
function pasted(event: ClipboardEvent) { const files = event.clipboardData?.files; if (files?.length) { event.preventDefault(); void upload(files); } }
watch(() => asta.draft.text, () => nextTick(measure));
onMounted(() => {
  let width = 0;
  observer = new ResizeObserver(([entry]) => {
    if (entry.contentRect.width === width) return;
    width = entry.contentRect.width;
    void measure();
  });
  if (root.value) observer.observe(root.value);
  void nextTick(measure);
  void document.fonts.ready.then(() => measure());
});
onBeforeUnmount(() => { disposed = true; observer?.disconnect(); });
</script>
<template>
  <div ref="root" class="asta-compose stadium-input-wrapper" :class="{ 'is-multiline': multiline }" @dragover.prevent @drop.prevent="event => event.dataTransfer?.files && upload(event.dataTransfer.files)">
    <div class="stadium-shell asta-compose-shell" :class="{ 'is-multiline': multiline }">
    <div v-if="asta.draft.media.length || asta.draft.files.length" class="asta-compose-attachments">
      <div v-for="media in asta.draft.media" :key="media.media_id" class="asta-attachment">
        <button v-if="media.kind === 'image'" type="button" class="asta-thumbnail" @click="ui.openImagePreview({ url: mediaUrl(media.media_id) })"><img :src="mediaUrl(media.media_id)" alt="" /></button>
        <video v-else :src="mediaUrl(media.media_id)" class="asta-thumbnail" preload="metadata" />
        <button type="button" class="asta-remove" :aria-label="$t('asta.remove')" @click="removeMedia(media.media_id)"><UiIcon name="x" /></button>
      </div>
      <FileChips :files="asta.draft.files" removable :previewable="false" @remove="removeFile" />
    </div>
    <button ref="attach" type="button" class="stadium-btn asta-attach" :aria-label="$t('asta.attach')" :disabled="!asta.snapshot?.settings.enabled || asta.resetBusy || uploading" @click="menu = !menu"><UiIcon name="plus" /></button>
    <textarea ref="editor" v-model="asta.draft.text" class="stadium-input asta-compose-text" rows="1" :placeholder="$t('asta.placeholder')" :aria-label="$t('asta.placeholder')" :disabled="!asta.snapshot?.settings.enabled || asta.resetBusy" @input="edited" @keydown="onKey" @paste="pasted" />
    <div ref="probe" class="stadium-input asta-line-probe" aria-hidden="true" />
    <button type="button" class="stadium-btn send-btn asta-send" :disabled="!ready" :aria-label="$t('asta.send')" @click="asta.send()"><span class="send-icon" aria-hidden="true" /></button>
    </div>
    <UiMenu :open="menu" :anchor="attach" :items="[{ value: 'upload', label: $t('asta.upload') }, { value: 'local', label: $t('asta.localFiles'), disabled: !asta.snapshot?.file_workspace_id }]" @select="choose" @close="menu = false" />
    <input ref="uploader" type="file" multiple accept="image/*,video/*" hidden @change="event => (event.target as HTMLInputElement).files && upload((event.target as HTMLInputElement).files!)" />
    <HostFilePicker :open="picker" :workspace-id="asta.snapshot?.file_workspace_id || ''" :attached="asta.draft.files" @close="picker = false" @select="selectFiles" />
  </div>
</template>
