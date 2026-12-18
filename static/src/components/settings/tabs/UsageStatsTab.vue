<script setup lang="ts">
import UiErrorIndicator from '@/components/ui/UiErrorIndicator.vue';
import { computed } from 'vue';
import UiSelect from '@/components/ui/UiSelect.vue';
import { t } from '@/locales';
import UsageActivity from './usage/UsageActivity.vue';
import UsageCacheChart from './usage/UsageCacheChart.vue';
import UsageComposition from './usage/UsageComposition.vue';
import UsageModelTable from './usage/UsageModelTable.vue';
import UsagePunchCard from './usage/UsagePunchCard.vue';
import {
  formatDate,
  formatMoney,
  formatPercent,
  formatTokens,
  parseDay,
  sourceLabel
} from './usage/format';
import { useUsageStats } from './usage/useUsageStats';
import type { UsageGranularity, UsageMetric, UsageModelGroup, UsageRange } from './usage/types';

defineOptions({ name: 'UsageStatsTab' });

const {
  report,
  sources,
  loading,
  error,
  updatedAt,
  source,
  granularity,
  metric,
  range,
  modelGroup,
  currency,
  rate,
  load
} = useUsageStats();

const GRANULARITIES: { id: UsageGranularity; key: string }[] = [
  { id: 'day', key: 'usageStats.granDay' },
  { id: 'week', key: 'usageStats.granWeek' },
  { id: 'cum', key: 'usageStats.granCum' }
];
const METRICS: { id: UsageMetric; key: string }[] = [
  { id: 'tokens', key: 'usageStats.metricTokens' },
  { id: 'work', key: 'usageStats.metricWork' },
  { id: 'cost', key: 'usageStats.metricCost' },
  { id: 'requests', key: 'usageStats.metricRequests' }
];
const RANGES: { id: UsageRange; key: string }[] = [
  { id: '7', key: 'usageStats.range7' },
  { id: '30', key: 'usageStats.range30' },
  { id: 'all', key: 'usageStats.rangeAll' }
];
const MODEL_GROUPS: { id: UsageModelGroup; key: string }[] = [
  { id: 'name', key: 'usageStats.modelGroupName' },
  { id: 'provider', key: 'usageStats.modelGroupProvider' }
];

/** 下拉只显示名称：单行模板不塞次文字（工作区名 + 类型两行会挤压行高） */
const sourceItems = computed(() => {
  const list = sources.value;
  return [
    { value: 'all', label: t('usageStats.allSources') },
    ...list.map((item) => ({ value: item.id, label: sourceLabel(item) }))
  ];
});

function pickSource(id: string) {
  source.value = id;
}

const activityTitle = computed(() =>
  metric.value === 'cost'
    ? t('usageStats.activityCost')
    : metric.value === 'requests'
      ? t('usageStats.activityRequests')
      : t('usageStats.activityTokens')
);

const overviewItems = computed(() => {
  const data = report.value;
  if (!data) return [];
  const ov = data.overview;
  return [
    {
      key: 'total',
      label: t('usageStats.ovTotal'),
      value: formatTokens(ov.total_tokens),
      sub: t('usageStats.ovCacheHit', { pct: formatPercent(ov.cached_tokens, ov.input_tokens) }),
      note: false
    },
    {
      key: 'cost',
      label: t('usageStats.ovCost'),
      value: formatMoney(ov.cost_usd, currency.value, rate.value),
      // 只在确有未计价请求时提示；全部已计价时留空，不额外占用注意力
      sub: ov.unpriced_requests
        ? t('usageStats.ovUnpriced', { tokens: formatTokens(ov.unpriced_tokens) })
        : '',
      note: ov.unpriced_requests > 0
    },
    {
      key: 'active',
      label: t('usageStats.ovActive'),
      value: t('usageStats.days', { n: ov.active_days }),
      sub: data.first_date
        ? t('usageStats.ovFirstDate', { date: formatDate(parseDay(data.first_date)) })
        : '—',
      note: false
    },
    {
      key: 'streak',
      label: t('usageStats.ovStreak'),
      value: t('usageStats.days', { n: ov.current_streak }),
      sub: t('usageStats.ovLongest', { n: ov.longest_streak }),
      note: false
    },
    {
      key: 'best',
      label: t('usageStats.ovBest'),
      value: ov.best_day ? formatTokens(ov.best_day.tokens) : '—',
      sub: ov.best_day ? formatDate(parseDay(ov.best_day.date)) : '—',
      note: false
    }
  ];
});

const breakdown = computed(() => report.value?.ranges[range.value]);
const updatedText = computed(() =>
  updatedAt.value
    ? t('usageStats.updatedAt', {
        time: updatedAt.value.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
      })
    : ''
);
</script>

<template>
  <section class="stg-page usage-page">
    <div class="stg-section-divider">
      <span class="stg-section-divider__label">{{ $t('settings.cardUsageScope') }}</span>
    </div>
    <!-- 统计范围（下拉）与刷新（状态 + 按钮）拆成两行，每行右侧一个控件 -->
    <div class="stg-card">
      <div class="stg-select-row">
        <span class="stg-row-copy">
          <span class="stg-row-title">{{ $t('usageStats.sourceTitle') }}</span>
          <span class="stg-row-desc">{{ $t('usageStats.sourceDesc') }}</span>
        </span>
        <UiSelect
          :model-value="source"
          :options="sourceItems"
          :label="$t('usageStats.sourceAria')"
          align-end
          @update:model-value="pickSource"
        />
      </div>
      <div class="stg-action-row">
        <span class="stg-row-copy">
          <span class="stg-row-title"
            >{{ $t('usageStats.updatedTitle')
            }}<UiErrorIndicator :message="report ? error : ''" :retry="load" :busy="loading"
          /></span>
          <span class="stg-row-desc">
            <template v-if="report"
              >{{ updatedText }} {{ $t('usageStats.timezone', { tz: report.timezone }) }}</template
            >
          </span>
        </span>
        <button
          type="button"
          class="stg-secondary-button"
          :disabled="loading"
          :aria-busy="loading"
          @click="load"
        >
          {{ $t('usageStats.refresh') }}
        </button>
      </div>
    </div>

    <p v-if="error && !report" class="usage-error">{{ error }}</p>
    <p v-if="!report && loading" class="usage-placeholder">{{ $t('usageStats.loading') }}</p>

    <template v-if="report">
      <p v-if="!report.first_date" class="usage-placeholder">{{ $t('usageStats.empty') }}</p>

      <!-- 概览 -->
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ $t('settings.cardUsageOverview') }}</span>
      </div>
      <div class="stg-card usage-overview">
        <div v-for="item in overviewItems" :key="item.key" class="usage-stat">
          <span class="usage-stat-label">{{ item.label }}</span>
          <span class="usage-stat-value">{{ item.value }}</span>
          <span class="usage-stat-sub" :class="{ 'is-note': item.note }">{{ item.sub }}</span>
        </div>
      </div>

      <!-- 活动 -->
      <div class="stg-section-divider">
        <span class="stg-section-divider__label">{{ activityTitle }}</span>
      </div>
      <div class="stg-card usage-block">
        <div class="usage-block-head">
          <div class="usage-tabs" role="tablist" :aria-label="$t('usageStats.granAria')">
            <button
              v-for="item in GRANULARITIES"
              :key="item.id"
              type="button"
              role="tab"
              class="usage-tab"
              :aria-selected="granularity === item.id"
              @click="granularity = item.id"
            >
              {{ $t(item.key) }}
            </button>
          </div>
        </div>
        <div class="usage-chips" role="group" :aria-label="$t('usageStats.metricAria')">
          <button
            v-for="item in METRICS"
            :key="item.id"
            type="button"
            class="usage-chip"
            :aria-pressed="metric === item.id"
            @click="metric = item.id"
          >
            {{ $t(item.key) }}
          </button>
        </div>
        <UsageActivity
          :report="report"
          :metric="metric"
          :granularity="granularity"
          :currency="currency"
          :rate="rate"
        />
      </div>

      <!-- 明细 -->
      <div class="usage-details-head">
        <div>
          <h3>{{ $t('usageStats.detailsTitle') }}</h3>
        </div>
        <div class="usage-tabs" role="tablist" :aria-label="$t('usageStats.rangeAria')">
          <button
            v-for="item in RANGES"
            :key="item.id"
            type="button"
            role="tab"
            class="usage-tab"
            :aria-selected="range === item.id"
            @click="range = item.id"
          >
            {{ $t(item.key) }}
          </button>
        </div>
      </div>

      <template v-if="breakdown">
        <div class="stg-section-divider">
          <span class="stg-section-divider__label">{{ $t('usageStats.modelsTitle') }}</span>
        </div>
        <div class="stg-card usage-block">
          <div class="usage-block-head">
            <div class="usage-tabs" role="tablist" :aria-label="$t('usageStats.modelGroupAria')">
              <button
                v-for="item in MODEL_GROUPS"
                :key="item.id"
                type="button"
                role="tab"
                class="usage-tab"
                :aria-selected="modelGroup === item.id"
                @click="modelGroup = item.id"
              >
                {{ $t(item.key) }}
              </button>
            </div>
          </div>
          <UsageModelTable :models="breakdown.models" :currency="currency" :rate="rate" />
        </div>

        <div class="usage-columns">
          <div class="usage-column">
            <div class="stg-section-divider">
              <span class="stg-section-divider__label">{{ $t('usageStats.compTitle') }}</span>
            </div>
            <div class="stg-card usage-block">
              <UsageComposition
                :breakdown="breakdown"
                :sources="report.sources"
                :show-sources="source === 'all'"
              />
            </div>
          </div>
          <div class="usage-column">
            <div class="stg-section-divider">
              <span class="stg-section-divider__label">{{ $t('usageStats.cacheTitle') }}</span>
            </div>
            <div class="stg-card usage-block">
              <UsageCacheChart :report="report" :range="range" />
            </div>
          </div>
        </div>

        <div class="stg-section-divider">
          <span class="stg-section-divider__label">{{ $t('usageStats.punchTitle') }}</span>
        </div>
        <div class="stg-card usage-block">
          <UsagePunchCard :punch="breakdown.punch" :timezone="report.timezone" />
        </div>
      </template>
    </template>
  </section>
</template>

<style scoped>
/* 扁平布局：区块之间用分隔线与留白区分，不套卡片 */
.usage-page {
  display: flex;
  flex-direction: column;
}

.usage-source-button {
  max-width: 240px;
}

.usage-ellipsis {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.usage-error {
  margin: 0 0 12px;
  font-size: 13px;
  color: var(--state-danger);
}

.usage-placeholder {
  margin: 0 0 16px;
  font-size: 13px;
  color: var(--text-tertiary);
}

.usage-overview {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
}

.usage-stat {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  padding: 14px 14px 14px 0;
}

.usage-stat + .usage-stat {
  padding-left: 14px;
}

.usage-stat-label,
.usage-stat-sub {
  height: 18px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-tertiary);
}

.usage-stat-sub.is-note {
  color: var(--text-secondary);
}

.usage-stat-value {
  height: 30px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 21px;
  font-weight: 600;
  line-height: 30px;
  font-variant-numeric: tabular-nums;
}

/* 图表卡片：四周统一 16 */
.usage-block {
  min-width: 0;
  padding: 16px;
}

.usage-block-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  margin-bottom: 12px;
}

.usage-block-head h3,
.usage-details-head h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}

.usage-details-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding: 28px 16px 8px;
}

.usage-tabs {
  display: flex;
  gap: 2px;
}

.usage-tab {
  height: 28px;
  padding: 0 9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-tertiary);
  font-size: 14px;
  white-space: nowrap;
  cursor: pointer;
}

.usage-tab:hover {
  background: var(--hover-bg);
  color: var(--text-secondary);
}

.usage-tab[aria-selected='true'] {
  color: var(--text-primary);
  font-weight: 600;
}

.usage-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 14px;
}

.usage-chip {
  height: 26px;
  padding: 0 10px;
  border: 1px solid var(--border-default);
  border-radius: 999px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  white-space: nowrap;
  cursor: pointer;
}

.usage-chip:hover {
  background: var(--hover-bg);
}

.usage-chip[aria-pressed='true'] {
  border-color: var(--text-primary);
  color: var(--text-primary);
  font-weight: 600;
}

.usage-columns {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 12px;
  margin: 12px 0;
}

.usage-column {
  min-width: 0;
}

@media (max-width: 900px) {
  .usage-overview {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .usage-stat,
  .usage-stat + .usage-stat {
    padding: 12px 12px 12px 0;
  }

  .usage-stat:nth-child(even) {
    padding-left: 14px;
  }

  .usage-columns {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
