<template>
  <div ref="containerRef" class="markdown-renderer" :class="{ 'thinking-markdown': thinking }">
    <template v-for="segment in segments" :key="segment.key">
      <!-- 文本段按顶层块分片渲染：流式期间只有末尾块字符串变化，
           已完成的前缀块 v-html 字符串不变、DOM 不被重设，
           保护 show_file 卡片/表格/KaTeX/图片等已增强内容不被反复重建 -->
      <div v-if="segment.type === 'text'" class="markdown-text-segment">
        <div
          v-for="chunk in chunksForSegment(segment)"
          :key="chunk.key"
          class="md-html-chunk"
          v-html="chunk.html"
        ></div>
      </div>
      <InlineUiRenderer
        v-else-if="segment.type === 'ui'"
        :source="segment.content"
        :js="segment.js || 'off'"
        :closed="segment.closed"
        :streaming="!!isStreaming"
      />
      <CodeBlock
        v-else
        :content="segment.content"
        :language="segment.language"
        :is-streaming="!!isStreaming && !segment.closed"
      />
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, onUpdated, ref, watch } from 'vue';
import CodeBlock from './CodeBlock.vue';
import InlineUiRenderer from './InlineUiRenderer.vue';
import {
  parseMarkdownSegments,
  renderMarkdownText,
  renderMathBlocks,
  type MarkdownSegment
} from '@/composables/useMarkdownRenderer';
import { chunkRenderedHtml, type HtmlChunk } from '@/utils/htmlChunks';
import { createStreamReveal } from '@/utils/streamReveal';
import { classifyMarkdownTables, observeMarkdownTables } from '@/utils/tableLayout';
import { markdownDebugConversationId, markdownStreamDebugEnabled, markdownStreamDebugLog } from '@/utils/markdownStreamDebug';
import { enhanceCitationChips, type CitationAnnotation } from './citationChips';

defineOptions({ name: 'MarkdownRenderer' });

const props = withDefaults(defineProps<{
  content: string;
  isStreaming?: boolean;
  thinking?: boolean;
  citations?: CitationAnnotation[];
  /** citations 是否为后端裁决后的权威版本（message.metadata.citations 已到达） */
  citationsFinal?: boolean;
  enableCitations?: boolean;
  enableUi?: boolean;
  debugBlockId?: string;
  debugResponseId?: string;
}>(), { enableUi: true });

const containerRef = ref<HTMLElement | null>(null);
const onMathRendered = inject<() => void>('mathRenderedCallback', () => {});
const enableCards = computed(() => !props.thinking && props.enableUi);

const segments = computed(() =>
  parseMarkdownSegments(props.content || '', props.isStreaming, enableCards.value)
);

let debugWasStreaming = false;
let debugFrame: number | undefined;
const debugIdentity = () => ({
  conversationId: markdownDebugConversationId(),
  blockId: props.debugBlockId,
  responseId: props.debugResponseId
});

function traceRenderedMarkdown() {
  if (!markdownStreamDebugEnabled || !props.debugBlockId) return;
  const streaming = !!props.isStreaming;
  if (!streaming && !debugWasStreaming) return;
  debugWasStreaming = streaming;
  const identity = debugIdentity();
  const content = props.content;
  const parsed = segments.value;
  const segmentTypes = parsed.slice(0, 24).map(({ type, closed }) =>
    type === 'code' && !closed ? 'code-open' : type
  );
  const parsedShape = segmentTypes.join(',');
  markdownStreamDebugLog('markdown_parsed', identity, content, streaming, {
    segmentCount: parsed.length,
    segmentTypes
  }, parsedShape);

  if (debugFrame !== undefined) cancelAnimationFrame(debugFrame);
  const committedAt = performance.now();
  debugFrame = requestAnimationFrame(() => {
    debugFrame = undefined;
    const root = containerRef.value;
    if (!root?.isConnected) return;
    const codeFrames = root.querySelectorAll('[data-md-code-block]').length;
    const preBlocks = root.querySelectorAll('pre').length;
    const quoteBlocks = root.querySelectorAll('blockquote').length;
    const highlighted = !!root.querySelector('pre code .token');
    const visible = root.parentElement?.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true });
    markdownStreamDebugLog('markdown_dom', identity, content, streaming, {
      codeFrames,
      preBlocks,
      quoteBlocks,
      highlighted,
      visible,
      frameDelayMs: Math.round(performance.now() - committedAt)
    }, `${codeFrames}:${preBlocks}:${quoteBlocks}:${highlighted}:${visible}`);
  });
}

onMounted(traceRenderedMarkdown);
onUpdated(traceRenderedMarkdown);
onBeforeUnmount(() => {
  if (debugFrame !== undefined) cancelAnimationFrame(debugFrame);
  if (debugWasStreaming) markdownStreamDebugLog('markdown_unmount', debugIdentity(), props.content, !!props.isStreaming);
});

function renderText(text: string) {
  // 透传流式标志：show_html 卡片在流式期间需要 partial 渲染（实时渲染/渲染中占位）
  // enableCitations：仅 assistant 正文开启引用渲染，其他场景【cite:】按原文显示
  return renderMarkdownText(text, props.isStreaming, props.enableCitations, enableCards.value);
}

const reveal = createStreamReveal('[data-md-code-block]');
function revealText() {
  nextTick(() => {
    if (containerRef.value) reveal.update(containerRef.value, !!props.isStreaming);
  });
}
onMounted(revealText);
onUpdated(revealText);
onBeforeUnmount(reveal.dispose);

// 分段级分块缓存：segments 每个 token 都是新对象，按 key 缓存避免对
// 已完成分段重复做 HTML 解析/分块；内容变化时才重新分块。
const segmentChunkCache = new Map<string, { content: string; chunks: HtmlChunk[] }>();
const SEGMENT_CHUNK_CACHE_LIMIT = 40;
watch(enableCards, () => segmentChunkCache.clear());

function chunksForSegment(segment: MarkdownSegment): HtmlChunk[] {
  const cached = segmentChunkCache.get(segment.key);
  if (cached && cached.content === segment.content) {
    return cached.chunks;
  }
  const chunks = chunkRenderedHtml(renderText(segment.content));
  segmentChunkCache.set(segment.key, { content: segment.content, chunks });
  if (segmentChunkCache.size > SEGMENT_CHUNK_CACHE_LIMIT) {
    const firstKey = segmentChunkCache.keys().next().value;
    if (firstKey !== undefined) {
      segmentChunkCache.delete(firstKey);
    }
  }
  return chunks;
}

function renderMath() {
  nextTick(() => {
    if (containerRef.value) {
      renderMathBlocks(containerRef.value);
      onMathRendered();
    }
  });
}

onMounted(renderMath);
onUpdated(renderMath);
watch(() => props.content, renderMath, { immediate: true });

// 行内引用：渲染后扫描 chip 占位 span，填充内容并接管交互。
// chip 在输出瞬间即解析（工具结果查表 / file token 自解析）；
// citationsFinal 到达时做权威裁决（移除无效 chip）与富化。
function enhanceCitations() {
  if (!props.enableCitations) return;
  nextTick(() => {
    if (containerRef.value) {
      enhanceCitationChips(containerRef.value, props.citations, { final: props.citationsFinal });
    }
  });
}

onMounted(enhanceCitations);
onUpdated(enhanceCitations);
watch(() => [props.citations, props.citationsFinal], enhanceCitations);

// 表格布局模式（换行/横向滚动）：渲染后按内容自然宽度判定，并监听容器宽度变化重判
let stopTableObserver: (() => void) | null = null;

function classifyTables() {
  nextTick(() => {
    const el = containerRef.value;
    if (!el) return;
    classifyMarkdownTables(el);
    stopTableObserver?.();
    stopTableObserver = observeMarkdownTables(el);
  });
}

onMounted(classifyTables);
onUpdated(classifyTables);
watch(() => props.content, classifyTables);
onBeforeUnmount(() => {
  stopTableObserver?.();
  stopTableObserver = null;
});
</script>

<style scoped>
.markdown-renderer {
  display: contents;
}

.markdown-text-segment {
  display: block;
}

.thinking-markdown .markdown-text-segment {
  font-size: inherit;
  line-height: inherit;
  color: inherit;
  white-space: normal;
}

.thinking-markdown .markdown-text-segment :deep(p) {
  font-size: inherit;
  line-height: inherit;
  color: inherit;
  margin-top: 0;
  margin-bottom: 8px;
}

.thinking-markdown .markdown-text-segment :deep(p:last-child) {
  margin-bottom: 0;
}

/* 分块容器只作 v-html 载体，不产生任何布局盒，
   保证分块不改变原有排版（内外边距/相邻选择器表现与单 v-html 一致） */
.md-html-chunk {
  display: contents;
}

.markdown-text-segment > *:first-child {
  margin-top: 0;
}

.markdown-text-segment > *:last-child {
  margin-bottom: 0;
}

/* 列表基础样式（渲染器自有，不依赖外部容器类名）：
   全局 reset 清掉了 ul/ol 默认 padding，此处置回标准缩进，
   保证 MarkdownRenderer 在任何容器内（聊天/批准弹窗/预览等）表现一致：
   标记在左、文字缩进靠右 */
.markdown-text-segment :deep(ul),
.markdown-text-segment :deep(ol) {
  padding-left: 24px;
  margin-bottom: 12px;
}

.markdown-text-segment :deep(ul) {
  list-style-type: disc;
}

.markdown-text-segment :deep(ul ul) {
  list-style-type: circle;
  margin-top: 6px;
}

.markdown-text-segment :deep(ol) {
  list-style-type: decimal;
}

.markdown-text-segment :deep(li) {
  margin-bottom: 6px;
  line-height: 1.6;
}
</style>
