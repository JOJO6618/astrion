<template>
  <div v-if="mobile" class="mobile-topbar-title" :title="text ?? $t('overlay.unnamedConversation')">
    {{ text ?? $t('overlay.unnamedConversation') }}
  </div>
  <span v-else class="conversation-ribbon__text">{{ text }}</span>
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { useConversationTitle } from '@/composables/useConversationTitle';

const props = defineProps<{
  mobile?: boolean;
  identity: string;
  title: string;
  waitUntil: number;
  animateOnCreation?: boolean;
}>();
const { t } = useI18n();
const text = useConversationTitle(() => ({
  identity: props.identity,
  title: props.title,
  waitUntil: props.waitUntil,
  animateOnCreation: props.animateOnCreation,
  newConversation: t('common.newConversation')
}));
</script>
