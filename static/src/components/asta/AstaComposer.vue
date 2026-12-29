<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import VoiceControls from '@/components/input/voice/VoiceControls.vue';
import VoicePreview from '@/components/input/voice/VoicePreview.vue';
import { useVoiceInput } from '@/composables/useVoiceInput';
import { textareaTarget } from '@/composables/speechBridge';
import { conversationFontFamily } from '@/utils/conversationFontSize';
import UiIcon from '@/components/ui/UiIcon.vue';
import VideoAttachment from '@/components/ui/VideoAttachment.vue';
import AstaSlashMenu from './AstaSlashMenu.vue';
import UiMenu from '@/components/ui/UiMenu.vue';
import FileChips from '@/components/chat/FileChips.vue';
import ComposerApprovalDock from '@/components/input/ComposerApprovalDock.vue';
import ApprovalChevron from '@/components/input/ApprovalChevron.vue';
import { useComputerApproval } from '@/components/computer-use/useComputerApproval';
import { useComputerStore } from '@/stores/computerUse';
import { useAstaStore } from '@/stores/asta';
import { useUiStore } from '@/stores/ui';
import { usePersonalizationStore } from '@/stores/personalization';
import { resolveEnterIntent } from '@/utils/sendShortcut';
import { t } from '@/locales';
const emit = defineEmits<{
  resize: [];
  panel: [name: 'appearance' | 'context' | 'clear'];
  navigate: [target: { route?: string; workspaceId?: string; conversationId?: string }];
}>();
const slash = ref<InstanceType<typeof AstaSlashMenu>>();
const videos = ref<HTMLInputElement>();
const asta = useAstaStore();
const ui = useUiStore();
const personal = usePersonalizationStore();
const root = ref<HTMLElement>();
const editor = ref<HTMLTextAreaElement>();
const attach = ref<HTMLElement>();
const probe = ref<HTMLElement>();
const images = ref<HTMLInputElement>();
const documents = ref<HTMLInputElement>();
const menu = ref(false);
const multiline = ref(false);
const voice = useVoiceInput({
  identity: () => JSON.stringify([asta.snapshot?.conversation_id, asta.snapshot?.context_reset_at]),
  blocked: () => !asta.snapshot?.settings.enabled || asta.resetBusy || asta.sending,
  editor: () => editor.value,
  notify: (title) => ui.pushToast({ title, type: 'error' }),
  capture() {
    menu.value = false;
    slash.value?.close();
    return textareaTarget(
      editor.value,
      () => asta.draft.text,
      (text) => {
        asta.draft.text = text;
        edited();
      }
    );
  }
});
watch(
  () => voice.active,
  (active) => {
    if (!active) void nextTick(measure);
  }
);
const uploading = computed(() => asta.uploading);
const ready = computed(
  () =>
    !asta.resetBusy &&
    !!asta.snapshot?.settings.enabled &&
    !uploading.value &&
    !asta.sending &&
    (!!asta.draft.text.trim() ||
      (!asta.draft.dispatch && !!(asta.draft.media.length || asta.draft.files.length)))
);
const placeholder = computed(() =>
  t(asta.draft.dispatch ? 'asta.slash.taskPlaceholder' : 'asta.placeholder')
);
function removeSelection(path?: string) {
  if (path) asta.draft.skills = asta.draft.skills.filter((skill) => skill.path !== path);
  else asta.draft.dispatch = null;
  edited();
  editor.value?.focus();
}
function onInput(event: Event) {
  if ((event as InputEvent).isComposing) return;
  edited();
  slash.value?.refresh();
}
function onCaret(event: KeyboardEvent) {
  if (!event.isComposing && ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key))
    slash.value?.refresh();
}
const computer = useComputerStore();
const appPermission = useComputerApproval(() => ({
  workspace: asta.snapshot?.workspace_id,
  conversation: asta.snapshot?.conversation_id
}));
const { application, collapsed } = appPermission;
const approvalVisible = computed(() => !!application.value && !menu.value && !slash.value?.open);
const menuItems = computed(() => [
  ...(computer.available
    ? [
        {
          value: 'computer',
          label: t(computer.info.enabled ? 'computer.disable' : 'computer.enable'),
          icon: 'computer-use'
        }
      ]
    : []),
  { value: 'images', label: t('asta.sendImage'), icon: 'camera' },
  { value: 'files', label: t('asta.chooseFiles'), icon: 'file' }
]);
let observer: ResizeObserver | undefined;
let disposed = false;
const mediaUrl = (id: string) => `/api/asta/media/${encodeURIComponent(id)}`;
async function measure() {
  const el = editor.value;
  const lineProbe = probe.value;
  if (!el || !lineProbe || !root.value?.clientWidth || disposed) return;
  // The probe shares the textarea's width and metrics, so it wraps exactly the same way.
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
function edited() {
  asta.saveDraft();
  void nextTick(measure);
}
function removeMedia(id: string) {
  asta.draft.media = asta.draft.media.filter((row) => row.media_id !== id);
  edited();
}
function removeFile(path: string) {
  asta.draft.files = asta.draft.files.filter((row) => row !== path);
  edited();
}
function choose(value: string) {
  menu.value = false;
  if (value === 'computer') {
    void computer.toggle();
    return;
  }
  if (value === 'images') images.value?.click();
  else if (value === 'videos') videos.value?.click();
  else documents.value?.click();
}
function picked(event: Event) {
  const input = event.target as HTMLInputElement;
  const files = input.files;
  if (files?.length) void asta.attachFiles(Array.from(files));
  input.value = '';
}
function onKey(event: KeyboardEvent) {
  if (voice.active) return;
  if (event.isComposing || slash.value?.keydown(event)) return;
  if (resolveEnterIntent(event, personal.form.send_shortcut) === 'send') {
    event.preventDefault();
    if (ready.value) void asta.send();
  }
}
function pasted(event: ClipboardEvent) {
  const files = event.clipboardData?.files;
  if (files?.length) {
    event.preventDefault();
    void asta.attachFiles(Array.from(files));
  }
}
watch([() => asta.draft.text, conversationFontFamily], () => nextTick(measure));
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
onBeforeUnmount(() => {
  disposed = true;
  observer?.disconnect();
});
</script>
<template>
  <div ref="root" class="asta-compose stadium-input-wrapper" :class="{ 'is-multiline': multiline }">
    <ComposerApprovalDock
      :visible="approvalVisible"
      :collapsed="collapsed"
      :application="application"
      :approvals="[]"
      @collapse="appPermission.collapse"
      @decide-application="appPermission.decide"
      @layout-change="emit('resize')"
    />
    <Transition name="asta-approval-restore">
      <button
        v-if="approvalVisible && collapsed"
        type="button"
        class="asta-approval-restore"
        :aria-label="$t('shell.restoreApprovalPanel')"
        @mousedown.prevent
        @click.stop="appPermission.restore"
      >
        {{ $t('shell.pendingApproval') }}
        <ApprovalChevron up />
      </button>
    </Transition>
    <AstaSlashMenu
      ref="slash"
      :editor="editor"
      @pick="choose"
      @panel="emit('panel', $event)"
      @navigate="emit('navigate', $event)"
    />
    <div class="stadium-shell asta-compose-shell" :class="{ 'is-multiline': multiline }">
      <div v-if="asta.draft.dispatch || asta.draft.skills.length" class="asta-selections">
        <span v-if="asta.draft.dispatch" class="asta-selection">
          <UiIcon name="folder-open" />
          <span>{{ $t('asta.slash.target', { name: asta.draft.dispatch.name }) }}</span>
          <button
            type="button"
            :aria-label="$t('asta.slash.remove', { name: asta.draft.dispatch.name })"
            @click="removeSelection()"
          >
            <UiIcon name="x" />
          </button>
        </span>
        <span v-for="skill in asta.draft.skills" :key="skill.path" class="asta-selection">
          <span>{{ skill.name }}</span>
          <button
            type="button"
            :aria-label="$t('asta.slash.remove', { name: skill.name })"
            @click="removeSelection(skill.path)"
          >
            <UiIcon name="x" />
          </button>
        </span>
      </div>
      <div
        v-if="asta.draft.media.length || asta.draft.files.length"
        class="asta-compose-attachments"
      >
        <div v-for="media in asta.draft.media" :key="media.media_id" class="asta-attachment">
          <button
            v-if="media.kind === 'image'"
            type="button"
            class="asta-thumbnail"
            @click="ui.openImagePreview({ url: mediaUrl(media.media_id) })"
          >
            <img :src="mediaUrl(media.media_id)" alt="" />
          </button>
          <div v-else class="asta-thumbnail">
            <VideoAttachment :src="mediaUrl(media.media_id)" />
          </div>
          <button
            type="button"
            class="asta-remove"
            :aria-label="$t('asta.remove')"
            @click="removeMedia(media.media_id)"
          >
            <UiIcon name="x" />
          </button>
        </div>
        <FileChips
          :files="asta.draft.files"
          removable
          variant="composer"
          :previewable="false"
          @remove="removeFile"
        />
      </div>
      <div class="asta-compose-input">
        <VoicePreview v-if="voice.active" class="stadium-input" :voice="voice" />
        <textarea
          v-show="!voice.active"
          ref="editor"
          v-model="asta.draft.text"
          class="stadium-input asta-compose-text"
          rows="1"
          :placeholder="placeholder"
          :aria-label="placeholder"
          :disabled="!asta.snapshot?.settings.enabled || asta.resetBusy"
          @input="onInput"
          @keydown="onKey"
          @keyup="onCaret"
          @click="slash?.refresh()"
          @blur="slash?.close()"
          @paste="pasted"
        />
        <div ref="probe" class="stadium-input asta-line-probe" aria-hidden="true" />
      </div>
      <VoiceControls v-if="voice.active" bar :voice="voice" />
      <div v-else class="input-actions">
        <div class="input-actions-left">
          <button
            ref="attach"
            type="button"
            class="stadium-btn add-btn asta-attach"
            :aria-label="$t('asta.attach')"
            :disabled="!asta.snapshot?.settings.enabled || asta.resetBusy || uploading"
            @click.stop="menu = !menu"
          >
            <UiIcon name="plus" />
          </button>
        </div>
        <div class="input-actions-right">
          <VoiceControls :voice="voice" />
          <button
            type="button"
            class="stadium-btn send-btn asta-send"
            :disabled="!ready"
            :aria-label="$t('asta.send')"
            @click="asta.send()"
          >
            <span class="send-icon" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>
    <UiMenu
      :open="menu"
      :anchor="attach"
      :above="root"
      :items="menuItems"
      actions
      :min-width="224"
      @select="choose"
      @close="
        (restore) => {
          menu = false;
          if (restore) attach?.focus({ preventScroll: true });
        }
      "
    />
    <input ref="images" type="file" accept="image/*" multiple hidden @change="picked" />
    <input ref="videos" type="file" accept="video/*" multiple hidden @change="picked" />
    <input ref="documents" type="file" multiple hidden @change="picked" />
  </div>
</template>
