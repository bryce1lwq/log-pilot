<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  ref,
  watch,
} from "vue";
import {
  Search,
  Loader2,
  X,
  Copy,
  Check,
  Sparkles,
  ChevronUp,
  ChevronDown,
  AlertCircle,
  FileSearch,
  ArrowUp,
  ArrowDown,
} from "lucide-vue-next";
import { readLogContext, searchLogKeywords } from "../api/tauri";
import type { LogContextResult, LogSearchResult } from "../types";

interface TextSegment {
  text: string;
  highlight: boolean;
}

const props = defineProps<{
  filePath: string | null;
  rawText: string | null;
  fileName: string | null;
}>();

const emit = defineEmits<{
  (
    e: "diagnose-snippet",
    payload: { snippetText: string; targetLine: number; keyword: string }
  ): void;
}>();

const query = ref("");
const caseSensitive = ref(false);
const useRegex = ref(false);

const searching = ref(false);
const searchError = ref<string | null>(null);
const searchResult = ref<LogSearchResult | null>(null);

const selectedMatchIdx = ref<number>(-1);
const contextLoading = ref(false);
const contextError = ref<string | null>(null);
const contextResult = ref<LogContextResult | null>(null);
const beforeLines = ref(30);
const afterLines = ref(50);

const copiedContext = ref(false);
const splitPercent = ref(38);
const draggingSplit = ref(false);

const splitContainerRef = ref<HTMLElement | null>(null);
const contextScrollRef = ref<HTMLElement | null>(null);
const matchListRef = ref<HTMLElement | null>(null);

const hasLogSource = computed(
  () => Boolean(props.filePath?.trim()) || Boolean(props.rawText?.length)
);

const activeMatch = computed(() => {
  if (
    !searchResult.value ||
    selectedMatchIdx.value < 0 ||
    selectedMatchIdx.value >= searchResult.value.matches.length
  ) {
    return null;
  }
  return searchResult.value.matches[selectedMatchIdx.value];
});

watch(
  () => [props.filePath, props.rawText],
  () => {
    searchResult.value = null;
    searchError.value = null;
    selectedMatchIdx.value = -1;
    contextResult.value = null;
    contextError.value = null;
  }
);

function buildSegments(
  content: string,
  ranges: [number, number][]
): TextSegment[] {
  if (!ranges || ranges.length === 0) {
    return [{ text: content, highlight: false }];
  }
  const segments: TextSegment[] = [];
  let cursor = 0;
  for (const [start, end] of ranges) {
    const safeStart = Math.max(cursor, Math.min(start, content.length));
    const safeEnd = Math.max(safeStart, Math.min(end, content.length));
    if (safeStart > cursor) {
      segments.push({ text: content.slice(cursor, safeStart), highlight: false });
    }
    if (safeEnd > safeStart) {
      segments.push({ text: content.slice(safeStart, safeEnd), highlight: true });
    }
    cursor = safeEnd;
  }
  if (cursor < content.length) {
    segments.push({ text: content.slice(cursor), highlight: false });
  }
  return segments;
}

async function handleSearch() {
  const q = query.value;
  if (!q.trim()) {
    searchError.value = "请输入要查询的关键字";
    return;
  }
  if (!hasLogSource.value) {
    searchError.value = "请先在左侧拖入日志文件、粘贴堆栈或加载演示样例";
    return;
  }

  searching.value = true;
  searchError.value = null;
  contextError.value = null;

  try {
    const res = await searchLogKeywords({
      filePath: props.filePath,
      rawText: props.rawText,
      query: q,
      caseSensitive: caseSensitive.value,
      useRegex: useRegex.value,
      maxResults: 500,
    });
    searchResult.value = res;
    if (res.matches.length > 0) {
      await selectMatch(0);
    } else {
      selectedMatchIdx.value = -1;
      contextResult.value = null;
    }
  } catch (err) {
    searchError.value = String(err);
    searchResult.value = null;
    selectedMatchIdx.value = -1;
    contextResult.value = null;
  } finally {
    searching.value = false;
  }
}

async function selectMatch(idx: number) {
  if (!searchResult.value) return;
  if (idx < 0 || idx >= searchResult.value.matches.length) return;
  selectedMatchIdx.value = idx;
  beforeLines.value = 30;
  afterLines.value = 50;

  nextTick(() => {
    const list = matchListRef.value;
    const row = list?.querySelector<HTMLElement>(`[data-match-idx="${idx}"]`);
    row?.scrollIntoView({ block: "nearest" });
  });

  await loadContext(searchResult.value.matches[idx].lineNumber, true);
}

async function loadContext(targetLine: number, scrollToTarget: boolean) {
  contextLoading.value = true;
  contextError.value = null;
  try {
    const res = await readLogContext({
      filePath: props.filePath,
      rawText: props.rawText,
      targetLine,
      beforeLines: beforeLines.value,
      afterLines: afterLines.value,
      query: searchResult.value?.query ?? query.value,
      caseSensitive: caseSensitive.value,
      useRegex: useRegex.value,
    });
    contextResult.value = res;
    if (scrollToTarget) {
      await nextTick();
      const container = contextScrollRef.value;
      const targetEl = container?.querySelector<HTMLElement>(
        "[data-target-line='true']"
      );
      if (targetEl) {
        targetEl.scrollIntoView({ block: "center" });
      }
    }
  } catch (err) {
    contextError.value = String(err);
  } finally {
    contextLoading.value = false;
  }
}

async function loadMoreBefore() {
  if (!activeMatch.value) return;
  beforeLines.value += 60;
  await loadContext(activeMatch.value.lineNumber, false);
}

async function loadMoreAfter() {
  if (!activeMatch.value) return;
  afterLines.value += 60;
  await loadContext(activeMatch.value.lineNumber, false);
}

function stepMatch(delta: number) {
  if (!searchResult.value || searchResult.value.matches.length === 0) return;
  const total = searchResult.value.matches.length;
  const next =
    selectedMatchIdx.value < 0
      ? 0
      : (selectedMatchIdx.value + delta + total) % total;
  selectMatch(next);
}

function handleListKeydown(e: KeyboardEvent) {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    stepMatch(1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    stepMatch(-1);
  }
}

async function handleCopyContext() {
  if (!contextResult.value || contextResult.value.lines.length === 0) return;
  const text = contextResult.value.lines.map((l) => l.content).join("\n");
  try {
    await navigator.clipboard.writeText(text);
    copiedContext.value = true;
    setTimeout(() => {
      copiedContext.value = false;
    }, 1500);
  } catch (err) {
    console.error("copy failed:", err);
  }
}

function handleDiagnoseContext() {
  if (!contextResult.value || contextResult.value.lines.length === 0) return;
  const snippetText = contextResult.value.lines
    .map((l) => l.content)
    .join("\n");
  emit("diagnose-snippet", {
    snippetText,
    targetLine: contextResult.value.targetLine,
    keyword: searchResult.value?.query ?? query.value,
  });
}

function startDragSplit(e: MouseEvent) {
  e.preventDefault();
  draggingSplit.value = true;
  document.addEventListener("mousemove", onDragSplit);
  document.addEventListener("mouseup", stopDragSplit);
}

function onDragSplit(e: MouseEvent) {
  const container = splitContainerRef.value;
  if (!container) return;
  const rect = container.getBoundingClientRect();
  if (rect.height <= 0) return;
  const pct = ((e.clientY - rect.top) / rect.height) * 100;
  splitPercent.value = Math.max(18, Math.min(75, pct));
}

function stopDragSplit() {
  draggingSplit.value = false;
  document.removeEventListener("mousemove", onDragSplit);
  document.removeEventListener("mouseup", stopDragSplit);
}

onBeforeUnmount(() => {
  stopDragSplit();
});
</script>

<template>
  <div class="flex h-full flex-col overflow-hidden">
    <!-- Top Search Toolbar -->
    <div
      class="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/80 px-4 py-3 space-y-2"
    >
      <div class="flex flex-wrap items-center gap-2">
        <div
          class="flex flex-1 min-w-[240px] items-center gap-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-3 py-1.5 focus-within:border-sky-500 focus-within:ring-1 focus-within:ring-sky-500/30"
        >
          <Search class="h-4 w-4 shrink-0 text-slate-400 dark:text-slate-500" />
          <input
            v-model="query"
            type="text"
            placeholder="输入关键字、业务单号、TraceId 或正则表达式，回车立即检索百 MB 大日志..."
            class="w-full min-w-0 bg-transparent text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleSearch"
          />
          <button
            v-if="query"
            type="button"
            class="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
            @click="query = ''"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>

        <button
          type="button"
          title="区分大小写"
          class="rounded-lg border px-2.5 py-1.5 font-mono text-xs font-medium transition"
          :class="
            caseSensitive
              ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
              : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
          "
          @click="caseSensitive = !caseSensitive"
        >
          Aa
        </button>

        <button
          type="button"
          title="启用正则表达式"
          class="rounded-lg border px-2.5 py-1.5 font-mono text-xs font-medium transition"
          :class="
            useRegex
              ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
              : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
          "
          @click="useRegex = !useRegex"
        >
          .*
        </button>

        <button
          type="button"
          :disabled="searching || !hasLogSource"
          class="flex items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
          @click="handleSearch"
        >
          <Loader2 v-if="searching" class="h-3.5 w-3.5 animate-spin" />
          <Search v-else class="h-3.5 w-3.5" />
          {{ searching ? "检索中..." : "查找全部" }}
        </button>
      </div>

      <!-- Status / Stats Strip -->
      <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <div class="flex flex-wrap items-center gap-2 text-slate-500 dark:text-slate-400">
          <span v-if="!hasLogSource">
            请先在左侧选择日志文件、粘贴堆栈或点击「一键演示样例」
          </span>
          <span v-else-if="searchResult">
            在
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              fileName || "当前日志"
            }}</span>
            中共命中
            <strong class="text-amber-600 dark:text-amber-300">{{
              searchResult.totalMatches
            }}</strong>
            处（{{ searchResult.matchedLines }} 行）·
            <span class="font-mono">{{ searchResult.elapsedMs }} ms</span>
            <span
              v-if="searchResult.truncated"
              class="ml-1.5 rounded bg-amber-100 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-700 dark:text-amber-300"
            >
              仅展示前 {{ searchResult.matches.length }} 行
            </span>
          </span>
          <span v-else>
            当前日志源：
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              fileName || "粘贴日志文本"
            }}</span>
            · 支持百 MB 大文件流式检索
          </span>
        </div>

        <div
          v-if="searchResult && searchResult.matches.length > 0"
          class="flex items-center gap-1.5"
        >
          <span class="font-mono text-slate-500">
            {{ selectedMatchIdx + 1 }} / {{ searchResult.matches.length }}
          </span>
          <button
            type="button"
            title="上一条命中 (↑)"
            class="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="stepMatch(-1)"
          >
            <ChevronUp class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            title="下一条命中 (↓)"
            class="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="stepMatch(1)"
          >
            <ChevronDown class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div
        v-if="searchError"
        class="flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-50 dark:bg-rose-500/10 px-3 py-1.5 text-xs text-rose-700 dark:text-rose-200"
      >
        <AlertCircle class="h-3.5 w-3.5 shrink-0" />
        <span>{{ searchError }}</span>
      </div>
    </div>

    <!-- Empty State -->
    <div
      v-if="!searchResult"
      class="flex flex-1 flex-col items-center justify-center p-8 text-center text-slate-500"
    >
      <FileSearch class="mb-3 h-10 w-10 text-slate-300 dark:text-slate-700" />
      <p class="text-sm font-medium text-slate-700 dark:text-slate-300">
        大日志关键字全文检索与上下文联动
      </p>
      <p class="mt-1.5 max-w-md text-xs text-slate-500">
        在上方输入业务报错文案、单据号、TraceId 或正则并回车。上半区展示全部命中行，点击任意一行即可在下半区展开完整前后文堆栈，并支持一键送入 AI 诊断。
      </p>
    </div>

    <!-- No Matches -->
    <div
      v-else-if="searchResult.matches.length === 0"
      class="flex flex-1 flex-col items-center justify-center p-8 text-center text-xs text-slate-500"
    >
      <p class="text-sm font-medium text-slate-700 dark:text-slate-300">
        未找到包含「{{ searchResult.query }}」的日志行
      </p>
      <p class="mt-1">可尝试关闭大小写敏感、缩短关键字或切换正则表达式</p>
    </div>

    <!-- Split View: Top Matches + Bottom Context Viewer -->
    <div
      v-else
      ref="splitContainerRef"
      class="flex flex-1 flex-col overflow-hidden"
      :class="draggingSplit ? 'select-none' : ''"
    >
      <!-- Upper Pane: Matched Lines List -->
      <div
        ref="matchListRef"
        tabindex="0"
        :style="{ height: `${splitPercent}%` }"
        class="shrink-0 overflow-auto bg-white dark:bg-slate-950 focus:outline-none"
        @keydown="handleListKeydown"
      >
        <div class="min-w-max divide-y divide-slate-100 dark:divide-slate-900">
          <div
            v-for="(item, idx) in searchResult.matches"
            :key="item.lineNumber"
            :data-match-idx="idx"
            role="button"
            class="flex cursor-pointer items-baseline gap-2 px-3 py-1 font-mono text-[11px] leading-5 transition-colors whitespace-nowrap"
            :class="
              idx === selectedMatchIdx
                ? 'bg-sky-100/90 text-slate-950 dark:bg-sky-500/20 dark:text-slate-100'
                : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-900'
            "
            @click="selectMatch(idx)"
          >
            <span
              class="w-20 shrink-0 select-none text-right font-semibold"
              :class="
                idx === selectedMatchIdx
                  ? 'text-sky-700 dark:text-sky-300'
                  : 'text-slate-400 dark:text-slate-500'
              "
            >
              Line {{ item.lineNumber }}:
            </span>
            <span>
              <template
                v-for="(seg, sIdx) in buildSegments(item.content, item.ranges)"
                :key="sIdx"
              >
                <mark
                  v-if="seg.highlight"
                  class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/85 dark:text-slate-950"
                  >{{ seg.text }}</mark
                >
                <template v-else>{{ seg.text }}</template>
              </template>
            </span>
          </div>
        </div>
      </div>

      <!-- Resizable Horizontal Split Divider -->
      <div
        title="上下拖拽调整区域高度"
        class="group flex h-2 shrink-0 cursor-row-resize items-center justify-center border-y border-slate-200 dark:border-slate-800 bg-slate-100 dark:bg-slate-900 hover:bg-sky-500/20"
        @mousedown="startDragSplit"
      >
        <div
          class="h-0.5 w-12 rounded-full bg-slate-300 dark:bg-slate-700 group-hover:bg-sky-500"
        />
      </div>

      <!-- Lower Pane: Line-Numbered Log Context Viewer -->
      <div class="flex flex-1 flex-col overflow-hidden bg-slate-50 dark:bg-slate-950">
        <!-- Context Toolbar -->
        <div
          class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/80 px-4 py-2 text-[11px]"
        >
          <div class="flex items-center gap-2 text-slate-600 dark:text-slate-300">
            <span v-if="contextResult" class="font-mono">
              上下文：第 {{ contextResult.startLine }} ~
              {{ contextResult.endLine }} 行
              <span class="ml-1.5 text-rose-600 dark:text-rose-400 font-semibold">
                (定位第 {{ contextResult.targetLine }} 行)
              </span>
            </span>
            <Loader2
              v-if="contextLoading"
              class="h-3.5 w-3.5 animate-spin text-sky-500"
            />
          </div>

          <div
            v-if="contextResult && contextResult.lines.length > 0"
            class="flex items-center gap-2"
          >
            <button
              type="button"
              class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2.5 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
              @click="handleCopyContext"
            >
              <Check
                v-if="copiedContext"
                class="h-3 w-3 text-emerald-500"
              />
              <Copy v-else class="h-3 w-3" />
              {{ copiedContext ? "已复制" : "复制上下文" }}
            </button>
            <button
              type="button"
              class="flex items-center gap-1 rounded-md bg-sky-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-sky-500"
              @click="handleDiagnoseContext"
            >
              <Sparkles class="h-3 w-3" />
              送入 AI 诊断
            </button>
          </div>
        </div>

        <div
          v-if="contextError"
          class="p-4 text-xs text-rose-600 dark:text-rose-300"
        >
          {{ contextError }}
        </div>

        <!-- Context Code Lines -->
        <div
          v-else-if="contextResult"
          ref="contextScrollRef"
          class="flex-1 overflow-auto font-mono text-[11px] leading-5"
        >
          <div
            v-if="contextResult.hasMoreBefore"
            class="border-b border-slate-200 dark:border-slate-800 bg-slate-100/70 dark:bg-slate-900/60 px-4 py-1 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:underline disabled:opacity-50"
              @click="loadMoreBefore"
            >
              <ArrowUp class="h-3 w-3" />
              向上加载更多 60 行
            </button>
          </div>

          <div class="min-w-max py-1">
            <div
              v-for="line in contextResult.lines"
              :key="line.lineNumber"
              :data-target-line="line.isTarget ? 'true' : undefined"
              class="flex items-baseline whitespace-pre px-2 py-0.5"
              :class="
                line.isTarget
                  ? 'border-l-2 border-rose-500 bg-rose-500/15 text-slate-950 dark:bg-rose-500/20 dark:text-white'
                  : 'text-slate-700 dark:text-slate-300 hover:bg-slate-200/40 dark:hover:bg-slate-900/70'
              "
            >
              <span
                class="mr-3 w-14 shrink-0 select-none border-r border-slate-200 dark:border-slate-800 pr-2.5 text-right"
                :class="
                  line.isTarget
                    ? 'font-bold text-rose-600 dark:text-rose-400'
                    : 'text-slate-400 dark:text-slate-600'
                "
              >
                {{ line.lineNumber }}
              </span>
              <span class="select-text">
                <template
                  v-for="(seg, sIdx) in buildSegments(line.content, line.ranges)"
                  :key="sIdx"
                >
                  <mark
                    v-if="seg.highlight"
                    class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/85 dark:text-slate-950"
                    >{{ seg.text }}</mark
                  >
                  <template v-else>{{ seg.text }}</template>
                </template>
              </span>
            </div>
          </div>

          <div
            v-if="contextResult.hasMoreAfter"
            class="border-t border-slate-200 dark:border-slate-800 bg-slate-100/70 dark:bg-slate-900/60 px-4 py-1 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:underline disabled:opacity-50"
              @click="loadMoreAfter"
            >
              <ArrowDown class="h-3 w-3" />
              向下加载更多 60 行
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
