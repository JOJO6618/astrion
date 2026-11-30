<script setup lang="ts">
import { computed, inject, unref } from 'vue';
import UiSwitch from '@/components/ui/UiSwitch.vue';

defineOptions({ name: 'ToolsTab' });

/**
 * 共享上下文由 usePersonalizationContext（PersonalizationDrawer / SettingsShell 各自 provide 同一份）注入。
 * 解构出的名称与主文件 script 顶层绑定一致，模板可直接引用。
 */
const ctx = inject<Record<string, any>>('personalizationDrawer')!;
const {
  form,
  personalization,
  skillsCatalog,
  toggleCategory,
  toolCategories: allToolCategories,
  toolLoadingRegistry
} = ctx;

const toolCategories = computed(() =>
  (unref(allToolCategories) as { id: string; label: string }[]).filter(
    ({ id }) => id !== 'mcp' && !id.startsWith('mcp_server__')
  )
);

/**
 * 当前勾选为延迟加载的工具名列表。
 * 注意：form 是 Drawer 经 storeToRefs + provide 传入的 Ref，脚本侧必须 unref 后再取属性
 * （模板里会自动解包，脚本里直接 form.xxx 会得到 undefined）。
 */
const deferredToolNames = (): string[] => {
  const f: any = unref(form);
  return Array.isArray(f?.tool_loading_deferred) ? f.tool_loading_deferred : [];
};

/** 类目内工具是否全部被勾选为延迟加载 */
const isCategoryFullyDeferred = (cat: { tools: string[] }) =>
  Array.isArray(cat.tools) &&
  cat.tools.length > 0 &&
  cat.tools.every((name: string) => deferredToolNames().includes(name));

/** 勾选/取消单个延迟工具 */
const toggleDeferredTool = (name: string, checked: boolean) => {
  const current = [...deferredToolNames()];
  const idx = current.indexOf(name);
  if (checked && idx === -1) {
    current.push(name);
  } else if (!checked && idx !== -1) {
    current.splice(idx, 1);
  }
  personalization.updateField({ key: 'tool_loading_deferred', value: current });
};

/** 勾选/取消整个类目（幂等，不动其他类目） */
const toggleDeferredCategory = (cat: { tools: string[] }, checked: boolean) => {
  const current = new Set<string>(deferredToolNames());
  for (const name of cat.tools || []) {
    if (checked) {
      current.add(name);
    } else {
      current.delete(name);
    }
  }
  personalization.updateField({ key: 'tool_loading_deferred', value: Array.from(current) });
};
</script>

<template>
  <section class="stg-page">
    <div class="stg-section-divider">
      <span class="stg-section-divider__label">{{ $t('settings.toolsTitle') }}</span>
    </div>
    <div class="stg-card">
      <label class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.readBeforeEditTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.readBeforeEditDesc') }}</span>
        </span>
        <input
          type="checkbox"
          :checked="form.require_read_before_edit"
          @change="
            personalization.updateField({
              key: 'require_read_before_edit',
              value: $event.target.checked
            })
          "
        />
        <UiSwitch decorative :checked="form.require_read_before_edit" />
      </label>
      <label class="stg-toggle-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('personalization.omitDisabledToolsTitle') }}</span>
          <span class="stg-row-desc">{{ $t('personalization.omitDisabledToolsDesc') }}</span>
        </span>
        <input
          type="checkbox"
          :checked="form.omit_disabled_tools"
          @change="
            personalization.updateField({
              key: 'omit_disabled_tools',
              value: $event.target.checked
            })
          "
        />
        <UiSwitch decorative :checked="form.omit_disabled_tools" />
      </label>
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.toolIntentTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.toolIntentDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.tool_intent_enabled"
          @change="
            personalization.updateField({
              key: 'tool_intent_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.tool_intent_enabled"
      /></label>
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.skillHintsTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.skillHintsDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.skill_hints_enabled"
          @change="
            personalization.updateField({
              key: 'skill_hints_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.skill_hints_enabled"
      /></label>
    </div>
    <div class="stg-section-divider">
      <span class="stg-section-divider__label">{{ $t('personalization.strictSkillTitle') }}</span>
    </div>
    <div class="stg-card">
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.terminalToolsTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.terminalToolsDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.skill_strict_terminal_enabled"
          @change="
            personalization.updateField({
              key: 'skill_strict_terminal_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.skill_strict_terminal_enabled"
      /></label>
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.subAgentToolsTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.subAgentToolsDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.skill_strict_sub_agent_enabled"
          @change="
            personalization.updateField({
              key: 'skill_strict_sub_agent_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.skill_strict_sub_agent_enabled"
      /></label>
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.runCommandFgTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.runCommandFgDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.skill_strict_run_command_foreground_enabled"
          @change="
            personalization.updateField({
              key: 'skill_strict_run_command_foreground_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.skill_strict_run_command_foreground_enabled"
      /></label>
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.runCommandBgTitle') }}</span
          ><span class="stg-row-desc">{{ $t('personalization.runCommandBgDesc') }}</span></span
        ><input
          type="checkbox"
          :checked="form.skill_strict_run_command_background_enabled"
          @change="
            personalization.updateField({
              key: 'skill_strict_run_command_background_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.skill_strict_run_command_background_enabled"
      /></label>
    </div>
    <div v-if="skillsCatalog.length" class="stg-section-divider">
      <span class="stg-section-divider__label">
        {{ $t('personalization.availableSkillsTitle') }}
      </span>
    </div>
    <div class="stg-card" v-if="skillsCatalog.length">
      <div class="stg-check-grid">
        <label v-for="skill in skillsCatalog" :key="skill.id" class="stg-toggle-row"
          ><span class="stg-row-title">{{ skill.label }}</span
          ><input
            type="checkbox"
            :checked="form.enabled_skills.includes(skill.id)"
            @change="personalization.toggleSkill(skill.id)" /><UiSwitch
            decorative
            :checked="form.enabled_skills.includes(skill.id)"
        /></label>
      </div>
    </div>
    <div v-if="toolCategories.length" class="stg-section-divider">
      <span class="stg-section-divider__label">
        {{ $t('personalization.disabledToolCategoriesTitle') }}
      </span>
    </div>
    <div class="stg-card" v-if="toolCategories.length">
      <div class="stg-check-grid">
        <label v-for="category in toolCategories" :key="category.id" class="stg-toggle-row"
          ><span class="stg-row-title">{{ category.label }}</span
          ><input
            type="checkbox"
            :checked="form.disabled_tool_categories.includes(category.id)"
            @change="toggleCategory(category.id)" /><UiSwitch
            decorative
            :checked="form.disabled_tool_categories.includes(category.id)"
        /></label>
      </div>
    </div>
    <div v-if="toolLoadingRegistry.length" class="stg-section-divider">
      <span class="stg-section-divider__label">
        {{ $t('personalization.toolLoadingTitle') }}
      </span>
    </div>
    <div class="stg-card" v-if="toolLoadingRegistry.length">
      <label class="stg-toggle-row"
        ><span class="stg-row-copy"
          ><span class="stg-row-title">{{ $t('personalization.toolLoadingEnabledTitle') }}</span
          ><span class="stg-row-desc">{{
            $t('personalization.toolLoadingEnabledDesc')
          }}</span></span
        ><input
          type="checkbox"
          :checked="form.tool_loading_enabled"
          @change="
            personalization.updateField({
              key: 'tool_loading_enabled',
              value: $event.target.checked
            })
          " /><UiSwitch decorative :checked="form.tool_loading_enabled"
      /></label>
      <template v-if="form.tool_loading_enabled">
        <div v-for="cat in toolLoadingRegistry" :key="cat.key">
          <label class="stg-toggle-row"
            ><span class="stg-row-title">{{ $t(`personalization.toolLoadingCat.${cat.key}`) }}</span
            ><input
              type="checkbox"
              :checked="isCategoryFullyDeferred(cat)"
              @change="toggleDeferredCategory(cat, $event.target.checked)" /><UiSwitch
              decorative
              :checked="isCategoryFullyDeferred(cat)"
          /></label>
          <div class="stg-check-grid">
            <label v-for="name in cat.tools" :key="name" class="stg-toggle-row"
              ><span class="stg-row-title">{{ name }}</span
              ><input
                type="checkbox"
                :checked="form.tool_loading_deferred.includes(name)"
                @change="toggleDeferredTool(name, $event.target.checked)" /><UiSwitch
                decorative
                :checked="form.tool_loading_deferred.includes(name)"
            /></label>
          </div>
        </div>
      </template>
    </div>
  </section>
</template>
